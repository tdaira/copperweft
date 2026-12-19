//! Trial compaction privately so a failed placement or route leaves the open board intact.
use crate::App;
use copperweft_geom::{Aabb, Contour, Point};
use copperweft_units::Nm;
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn require_clean(check: &Value) -> Result<(), Vec<String>> {
    if check["unrouted"] != 0
        || check["signal_issues"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        || check["drc_errors"] != 0
        || !check["preview_blocked_by"]
            .as_array()
            .is_some_and(Vec::is_empty)
    {
        return Err(vec![format!(
            "Trial discarded: {} opens, {} DRC errors, fabrication blockers {}, signal issues {}. Try another placement or size within approved limits.",
            check["unrouted"],
            check["drc_errors"],
            check["preview_blocked_by"],
            check["signal_issues"]
        )]);
    }
    Ok(())
}

impl App {
    pub(crate) fn compact(
        &mut self,
        width: Nm,
        height: Nm,
        refs: &[&str],
    ) -> Result<Value, Vec<String>> {
        let mut trial = Self::with(self.board.clone(), None, String::new());
        trial.rules = self.rules.clone();
        trial.settings = self.settings.clone();
        trial.symbols = self.symbols.clone();
        trial.schematic = self.schematic.clone();
        let result = trial.try_compact(width, height, refs)?;
        self.board = trial.board;
        self.invalidate_drc();
        Ok(result)
    }

    fn try_compact(&mut self, width: Nm, height: Nm, refs: &[&str]) -> Result<Value, Vec<String>> {
        let old = self
            .board_box()
            .ok_or_else(|| vec!["Missing board outline".to_owned()])?;
        if self.board.outline.len() != 1
            || self.board.outline[0].len() != 4
            || self.board.outline[0].signed_area_2x().abs()
                != Contour::from_aabb(old).signed_area_2x().abs()
            || !self.board.keepouts.is_empty()
            || !self.board.zones.is_empty()
        {
            return Err(vec!["Compact requires a rectangle before zones and keepouts. Review mechanical and plane constraints before changing these.".into()]);
        }
        if width <= Nm::ZERO
            || height <= Nm::ZERO
            || width > old.width()
            || height > old.height()
            || (width == old.width() && height == old.height())
        {
            return Err(vec![
                "Specify positive dimensions that shrink at least one side and enlarge neither"
                    .into(),
            ]);
        }
        let mut movable = BTreeSet::new();
        for name in refs {
            let (id, c) = self
                .board
                .component_by_reference(name)
                .ok_or_else(|| vec![format!("Unknown component {name}")])?;
            if c.provenance.is_modification_protected() {
                return Err(vec![format!("Cannot move protected component {name}")]);
            }
            movable.insert(id);
        }
        let center = old.center();
        let min = Point::new(center.x - width / 2, center.y - height / 2);
        let area = Aabb::from_corners(min, Point::new(min.x + width, min.y + height));
        self.board.outline = vec![Contour::from_aabb(area)];
        if !movable.is_empty() {
            let placed = crate::autoplace::place_trials(
                &self.board,
                &movable,
                area,
                32,
                Default::default(),
                self.rules.placement_margin(),
            )
            .ok_or_else(|| vec!["No movable parts".to_owned()])?;
            let nets: BTreeSet<_> = self
                .board
                .netlist
                .iter()
                .filter(|(_, net)| {
                    net.pins
                        .iter()
                        .any(|pin| refs.contains(&pin.pin.reference.as_str()))
                })
                .map(|(id, _)| id)
                .collect();
            self.drop_machine_routing_on(&nets);
            if self
                .board
                .tracks
                .values()
                .any(|t| t.net.is_some_and(|n| nets.contains(&n)))
                || self
                    .board
                    .vias
                    .values()
                    .any(|v| v.net.is_some_and(|n| nets.contains(&n)))
            {
                return Err(vec!["A requested part has protected routing. Keep its position or review the route first.".into()]);
            }
            copperweft_edit::apply(&mut self.board, &placed.set)
                .map_err(|e| vec![e.to_string()])?;
        }
        let placement = self.placement_report();
        if placement
            .as_object()
            .unwrap()
            .values()
            .any(|v| v.as_array().is_some_and(|a| !a.is_empty()))
        {
            return Err(vec![format!("Trial discarded: {placement}")]);
        }
        let mut check = self.board_check_listing(true);
        if check["unrouted"] != 0 {
            if matches!(self.board.stackup.copper_count(), 4 | 6)
                && self.rules.board_rules(&self.board).fab.filled_capped_vias
                && self
                    .board
                    .components
                    .values()
                    .all(|c| c.side == copperweft_model::Side::Top)
            {
                check = self.route_hdi(64, true)?;
            } else {
                self.route_passes(4, true, None);
                check = self.board_check_listing(true);
            }
        }
        require_clean(&check)?;
        check["placement"] = placement;
        Ok(check)
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::example::{scratch, tool, try_tool, with_circuit};

    #[test]
    fn failed_compaction_does_not_save_the_trial_outline() {
        let project = with_circuit("compact-fail");
        tool(&project, &["board", "outline", "30", "30"]);
        let before = std::fs::read(project.join("project.json")).unwrap();
        assert!(try_tool(&project, &["board", "compact", "1", "1", "U1"]).is_err());
        assert_eq!(before, std::fs::read(project.join("project.json")).unwrap());
        assert!(try_tool(&project, &["board", "compact", "30", "31"]).is_err());
        assert!(try_tool(&project, &["board", "compact", "20", "20", "missing"]).is_err());
    }

    #[test]
    fn a_clean_trim_keeps_the_center_and_exact_dimensions() {
        let project = scratch("compact-trim");
        tool(&project, &["board", "outline", "30", "30"]);
        let center = crate::App::open(Some(project.clone()), false)
            .board_box()
            .unwrap()
            .center();
        let check = tool(&project, &["board", "compact", "20", "19"]);
        assert_eq!(check["unrouted"], 0);
        let area = crate::App::open(Some(project), false).board_box().unwrap();
        assert_eq!(area.width(), copperweft_units::mm("20").unwrap());
        assert_eq!(area.height(), copperweft_units::mm("19").unwrap());
        assert_eq!(area.center(), center);
    }

    fn three_pads(name: &str) -> std::path::PathBuf {
        let project = scratch(name);
        let dir = project.parent().unwrap();
        let circuit = dir.join("test.json");
        std::fs::write(&circuit,r#"{
            "parts":[{"ref":"C1","part":"GRM155R60J106ME15J"},{"ref":"C2","part":"GRM155R60J106ME15J"},{"ref":"C3","part":"GRM155R60J106ME15J"}],
            "nets":[{"name":"TEST","role":"digital","pins":["C1.1","C2.1","C3.1"]}]
        }"#).unwrap();
        tool(&project, &["circuit", "apply", circuit.to_str().unwrap()]);
        tool(&project, &["board", "outline", "20", "20"]);
        std::fs::write(&circuit,r#"{"track_width":"0.1mm","clearance":"0.1mm","fab":{"min_track_width":"0.1mm","min_clearance":"0.1mm","filled_capped_vias":true}}"#).unwrap();
        tool(&project, &["board", "rules", circuit.to_str().unwrap()]);
        std::fs::write(&circuit,r#"{"parts":[{"ref":"C1","x":"0mm","y":"-4mm"},{"ref":"C2","x":"0mm","y":"0mm"},{"ref":"C3","x":"0mm","y":"4mm"}]}"#).unwrap();
        tool(&project, &["board", "place", circuit.to_str().unwrap()]);
        project
    }

    #[test]
    fn failed_trial_keeps_the_open_board_and_its_routes() {
        let project = three_pads("compact-rollback");
        tool(&project, &["board", "route", "hdi"]);
        let mut app = crate::App::open(Some(project), false);
        assert!(!app.board.tracks.is_empty());
        let before = app.board.clone();
        let tiny = copperweft_units::mm("1").unwrap();
        assert!(app.compact(tiny, tiny, &["C2"]).is_err());
        assert_eq!(app.board, before);
    }

    #[test]
    fn a_reversed_via_only_suppresses_the_neck_on_its_own_island() {
        use copperweft_model::{CopperLayer, PadShape, Via};
        use copperweft_units::mm;
        let mut app = crate::App::open(Some(three_pads("repair-neck")), false);
        app.rules.track_width = mm("0.5").unwrap();
        app.rules.clearance = mm("0.2").unwrap();
        let narrow = mm("0.1").unwrap();
        for fp in app.board.footprints.values_mut() {
            fp.pads[0].shape = PadShape::Rect {
                width: mm("0.6").unwrap(),
                height: mm("0.2").unwrap(),
            };
        }
        let net = app.board.netlist.iter().next().unwrap().0;
        let (_, c) = app.board.component_by_reference("C1").unwrap();
        let at = c
            .transform()
            .apply(app.board.footprint_of(c).unwrap().pads[0].at);
        app.board.add_via(
            Via::new(
                at,
                mm("0.4").unwrap(),
                mm("0.2").unwrap(),
                CopperLayer(3),
                CopperLayer(0),
            )
            .with_net(net),
        );
        app.route_hdi(4, true).unwrap();
        let necks = app
            .board
            .tracks
            .values()
            .filter(|t| t.width == narrow)
            .collect::<Vec<_>>();
        assert_eq!(necks.len(), 2);
        assert!(necks.iter().all(|t| !t.points.contains(&at)));
    }

    #[test]
    fn compaction_routes_only_after_placing_the_requested_parts() {
        let project = three_pads("compact-move");
        let before = tool(&project, &["board", "placement"]);
        let result = tool(&project, &["board", "compact", "12", "12", "C1", "C3"]);
        assert_eq!(result["unrouted"], 0);
        assert_eq!(result["drc_errors"], 0);
        let after = tool(&project, &["board", "placement"]);
        assert_eq!(before["parts"][1], after["parts"][1]);
        assert_ne!(before["parts"], after["parts"]);
    }

    #[test]
    fn repair_preserves_the_connected_branch_and_routes_the_remaining_pad() {
        let project = three_pads("hdi-repair");
        tool(&project, &["board", "connect", "C1.1", "C2.1", "0.1"]);
        let locked = project.join("routing.locked.json");
        let before = std::fs::read(&locked).unwrap();
        assert_eq!(tool(&project, &["board", "check"])["unrouted"], 1);
        assert!(try_tool(&project, &["board", "route", "hdi"]).is_err());
        let check = tool(&project, &["board", "route", "hdi", "repair"]);
        assert_eq!(check["unrouted"], 0);
        assert_eq!(std::fs::read(locked).unwrap(), before);
    }
}
