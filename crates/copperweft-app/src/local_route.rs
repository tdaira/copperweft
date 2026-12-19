//! One bounded repair. Only whole nets contained in the window can be ripped up.
//! Keep every other object on the board as an obstacle. Refill and check globally.
use crate::{App, autoplace::propose_placement, layout::droppable, propose::Pass};
use copperweft_edit::Change;
use copperweft_geom::Aabb;
use copperweft_model::{Board, NetId, NetRole};
use copperweft_units::Nm;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Region {
    pub area: Aabb,
    pub nets: BTreeSet<NetId>,
}

pub(crate) struct Check {
    opens: BTreeMap<String, usize>,
    bounds: BTreeMap<String, Aabb>,
    defects: Vec<copperweft_drc::Violation>,
    cost: (usize, usize, usize, i128),
    errors: usize,
}

impl Check {
    pub(crate) fn of(app: &App) -> Self {
        let (items, report) = app.drc_report();
        let mut bounds = BTreeMap::new();
        let mut roots: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        for (i, root) in copperweft_drc::islands(&items) {
            let item = &items[i];
            if item.connectivity.report_unconnected_as_error()
                && let Some(name) = &item.net
            {
                let extent = bounds.entry(name.clone()).or_insert(Aabb::EMPTY);
                *extent = extent.union(item.aabb());
                roots.entry(name.clone()).or_default().insert(root);
            }
        }
        let opens: BTreeMap<_, _> = roots
            .into_iter()
            .filter(|(_, r)| r.len() > 1)
            .map(|(n, r)| (n, r.len() - 1))
            .collect();
        let length = app
            .board
            .tracks
            .values()
            .map(|t| i128::from(t.length().as_nm()))
            .sum();
        Self {
            cost: (
                opens.values().sum(),
                report.warnings().count(),
                app.board.vias.len(),
                length,
            ),
            opens,
            bounds,
            errors: report.errors().count(),
            defects: report
                .errors()
                .filter(|v| v.constraint != "unconnected")
                .cloned()
                .collect(),
        }
    }
    // Like the global router, distinguish advisory warnings from errors.
    // For equal connectivity prefer fewer warnings before length or via count.
    fn improves(&self, old: &Self) -> bool {
        self.cost < old.cost && self.preserves(old)
    }

    pub(crate) fn preserves(&self, old: &Self) -> bool {
        self.errors <= old.errors
            && self
                .opens
                .iter()
                .all(|(name, n)| old.opens.get(name).is_some_and(|before| n <= before))
            && self.defects.iter().all(|v| old.defects.contains(v))
    }
}

impl Region {
    fn find(board: &Board, check: &Check, refs: &[&str]) -> Option<Self> {
        // Score a window centred on each open connection bundle. Planes and
        // long interconnects need a global route, never a cut at a window edge.
        let fixed: BTreeSet<_> = board
            .zones
            .values()
            .filter_map(|z| z.net)
            .chain(
                board
                    .tracks
                    .values()
                    .filter(|t| !droppable(&t.provenance))
                    .filter_map(|t| t.net),
            )
            .chain(
                board
                    .vias
                    .values()
                    .filter(|v| !droppable(&v.provenance))
                    .filter_map(|v| v.net),
            )
            .collect();
        let mut targets = BTreeSet::new();
        let mut bounds = BTreeMap::new();
        for (id, net) in board.netlist.iter() {
            if fixed.contains(&id)
                || !check.opens.contains_key(&net.name)
                || net.role == NetRole::Rf
                || net.manually_connected_pins().next().is_some()
                || net.pins.len() < 2
            {
                continue;
            }
            if net
                .pins
                .iter()
                .any(|p| refs.contains(&p.pin.reference.as_str()))
            {
                targets.insert(id);
            }
            bounds.insert(id, check.bounds[&net.name]);
        }
        let target_box = targets
            .iter()
            .filter_map(|id| bounds.get(id))
            .copied()
            .fold(Aabb::EMPTY, Aabb::union);
        bounds
            .values()
            .chain((!target_box.is_empty()).then_some(&target_box))
            .map(|bb| {
                let area = Aabb::from_point(bb.center()).inflated(Nm::new(8_000_000));
                let nets = bounds
                    .iter()
                    .filter_map(|(id, b)| area.contains_aabb(*b).then_some(*id))
                    .collect();
                Self { area, nets }
            })
            .filter(|r| !r.nets.is_empty() && (refs.is_empty() || !r.nets.is_disjoint(&targets)))
            .max_by_key(|r| {
                (
                    r.nets.intersection(&targets).count(),
                    !target_box.is_empty() && r.area.center() == target_box.center(),
                    r.nets.len(),
                )
            })
    }
}

impl App {
    /// Compatibility with fast [refs...]: compare only local alternatives,
    /// then make one global sweep for anything left.
    pub(crate) fn route_with_placement(
        &mut self,
        rounds: usize,
        refs: &[&str],
    ) -> Result<Value, Vec<String>> {
        if rounds == 0 {
            return Ok(self.route_all(0, true));
        }
        let started = std::time::Instant::now();
        let local = self.route_local(refs)?;
        if local["unrouted"] == 0 {
            return Ok(local);
        }
        let mut report = self.route_all(rounds, true);
        report["moved"] = local["moved"].clone();
        report["placement_trial_accepted"] = local["placement_trial_accepted"].clone();
        report["seconds"] = json!(started.elapsed().as_secs_f64());
        Ok(report)
    }

    pub(crate) fn route_local(&mut self, refs: &[&str]) -> Result<Value, Vec<String>> {
        let start = std::time::Instant::now();
        let mut allowed = BTreeSet::new();
        for name in refs {
            let Some((id, part)) = self.board.component_by_reference(name) else {
                return Err(vec![format!("unknown component {name}")]);
            };
            if part.provenance.is_modification_protected() {
                return Err(vec![format!("protected component {name}")]);
            }
            allowed.insert(id);
        }
        let mut best = Check::of(self);
        let Some(region) = Region::find(&self.board, &best, refs) else {
            let mut reply = self.board_check();
            reply["accepted"] = json!(false);
            reply["moved"] = json!([]);
            reply["stopped"] = json!("no complete open net in a local window");
            return Ok(reply);
        };
        // A part can move only if all its connected pads are being rerouted.
        allowed.retain(|id| {
            self.board.components.get(*id).is_some_and(|part| {
                self.board
                    .footprint_of(part)
                    .is_some_and(|fp| region.area.contains_aabb(part.bounds_in_board(fp)))
                    && self.board.netlist.iter().all(|(net, n)| {
                        region.nets.contains(&net)
                            || !n.pins.iter().any(|p| p.pin.reference == part.reference)
                    })
            })
        });
        let mut kept = self.board.clone();
        let before = best.cost.0;
        let dropped = self.drop_machine_routing_on(&region.nets);
        let placement = (!allowed.is_empty())
            .then(|| {
                propose_placement(
                    &self.board,
                    &allowed,
                    region.area,
                    self.rules.placement_margin(),
                )
            })
            .flatten()
            .filter(|p| p.troubled == 0 && !p.set.is_empty());
        let base = self.board.clone();
        let mut accepted = false;
        let mut moved = false;
        let mut trials = Vec::new();
        for (index, trial) in std::iter::once(None)
            .chain(placement.iter().map(Some))
            .enumerate()
        {
            self.route_reporter.round(1, index + 1);
            self.board = base.clone();
            trials.push(json!({"placement":trial.is_some(), "status":"placement rejected"}));
            if let Some(p) = trial
                && (copperweft_edit::apply(&mut self.board, &p.set).is_err()
                    || !self.placement_report().as_object().is_some_and(|r| {
                        r.values().all(|v| v.as_array().is_some_and(Vec::is_empty))
                    }))
            {
                continue;
            }
            if dropped > 0 || trial.is_some() {
                self.refill_zones();
            }
            trials[index]["status"] = json!("no path");
            let phase = crate::propose::grid_phase(&self.board);
            if self.propose_phase(Pass::Local(phase, &region)) != Ok(true) {
                continue;
            }
            let Some(proposal) = self.proposal.take() else {
                continue;
            };
            trials[index]["status"] = json!("outside window or invalid change");
            if !proposal.set.changes.iter().all(|c| match c {
                Change::AddTrack { track, .. } => region.area.contains_aabb(track.aabb()),
                Change::AddVia { via, .. } => region.area.contains_aabb(via.aabb()),
                _ => false,
            }) || copperweft_edit::apply(&mut self.board, &proposal.set).is_err()
            {
                continue;
            }
            self.refill_zones();
            let score = Check::of(self);
            trials[index] = json!({"placement":trial.is_some(),"unrouted":score.cost.0,"errors":score.errors,"warnings":score.cost.1});
            if score.improves(&best) {
                best = score;
                kept = self.board.clone();
                accepted = true;
                moved = trial.is_some();
            }
        }
        self.board = kept;
        self.invalidate_drc();
        let mut reply = self.board_check();
        let names: Vec<_> = region
            .nets
            .iter()
            .filter_map(|id| self.board.netlist.get(*id).map(|n| &n.name))
            .collect();
        reply["nets"] = json!(names);
        reply["window"] = json!([region.area.min(), region.area.max()]);
        reply["movable"] = json!(
            allowed
                .iter()
                .filter_map(|id| self.board.components.get(*id).map(|p| &p.reference))
                .collect::<Vec<_>>()
        );
        reply["accepted"] = json!(accepted);
        reply["placement_trial_accepted"] = json!(moved);
        reply["unrouted_before"] = json!(before);
        reply["trials"] = json!(trials);
        let moves: Vec<_> = allowed
            .iter()
            .filter_map(|id| {
                let old = base.components.get(*id)?;
                let new = self.board.components.get(*id)?;
                if new.at == old.at && new.rotation == old.rotation {
                    return None;
                }
                Some(json!({
                    "ref": new.reference, "x": new.at.x.to_string(), "y": new.at.y.to_string(),
                    "rotation": new.rotation.as_mdeg() / 1000
                }))
            })
            .collect();
        reply["moved"] = json!(moves);
        reply["seconds"] = json!(start.elapsed().as_secs_f64());
        Ok(reply)
    }
}
