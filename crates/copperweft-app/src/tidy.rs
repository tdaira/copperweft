//! Removes unneeded bends from autorouted tracks.
//!
//! The router searches for a path on a grid and turns the path it finds straight into a track. So:
//!
//! - **A 45° bend comes right after a 90° bend** (vertical → horizontal → diagonal). Going straight from vertical into the diagonal would do
//! - **A jog of less than 0.1mm** (90°, 90°) that moves from the pad centre onto the grid is left behind
//!
//! which are shapes a person would not draw.
//!
//! One more thing is left behind: **copper that contributes nothing to connectivity**. The router first runs a short track
//! from a pad out to a grid point outside it, and then joins those grid points. But when the main track comes from under the
//! component and passes through the pad, everything outside the pad (the whole short track, and the end of the main track) is a stub that connects to nothing:
//! the track goes outward, and the connection is made underneath without using it.
//!
//! # How
//!
//! First, remove the unneeded copper ([`App::prune_dead_copper`]):
//!
//! - Tracks and vias whose removal does not add unrouted connections are removed (for a loop, starting from the longer track)
//! - The end of a track is trimmed back to where it connects (a pad, a via, the end of another track)
//! - Removing and trimming happen only when things stay connected even with the tracks thinned to a hair (so that no
//!   connection that merely grazes an edge is created)
//!
//! Tracks that join end to end are merged into one ([`App::merge_chains`]). The router draws "from the pad to the grid
//! point" and "from the grid point onward" as separate tracks, so without merging, bends cannot be removed across the joint.
//!
//! Next, remove the bends. Pick 2 points on the track and rejoin the stretch between them as "straight + one 45°". Only rejoins that reduce the bends (or, for the same number,
//! shorten the track) are candidates, and **only those that do not make the checks worse are taken**:
//!
//! - DRC errors and warnings do not increase (clearance, board edge, keepout)
//! - Unrouted connections do not increase (this catches another track or via having been connected at a point in between)
//!
//! Both ends of a track stay where they are. Only tracks the machine routed are touched (for tracks placed by name, antennas and
//! a person's tracks, the path itself means something).

use std::collections::BTreeMap;

use copperweft_geom::{Aabb, Point};
use copperweft_model::{Author, Track};
use copperweft_units::Nm;
use serde_json::{Value, json};

use crate::App;
use crate::antenna::octilinear;

/// The range rejoined at one time (in points). The wider it is the bigger the fixes, but the more there is to try.
const SPAN: usize = 6;

/// The check counts (errors, unrouted, warnings). **Zones are not counted**: when a track moves the zone avoids it
/// on refill, so comparing against the old fill means nothing. The whole board is checked at the end, after a refill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Score {
    errors: usize,
    unrouted: usize,
    warnings: usize,
}

impl Score {
    fn no_worse_than(self, before: Score) -> bool {
        self.errors <= before.errors
            && self.unrouted <= before.unrouted
            && self.warnings <= before.warnings
    }
}

/// Removes repeated points and intermediate points along a straight run.
fn straightened(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        if out.last() == Some(point) {
            continue;
        }
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            let (ux, uy) = (
                i128::from((b.x - a.x).as_nm()),
                i128::from((b.y - a.y).as_nm()),
            );
            let (vx, vy) = (
                i128::from((point.x - b.x).as_nm()),
                i128::from((point.y - b.y).as_nm()),
            );
            // Straight on in the same direction (cross product 0, dot product positive). A reversal is kept
            if ux * vy - uy * vx == 0 && ux * vx + uy * vy > 0 {
                out.pop();
            } else {
                break;
            }
        }
        out.push(*point);
    }
    out
}

fn length(points: &[Point]) -> Nm {
    points
        .windows(2)
        .fold(Nm::ZERO, |sum, pair| sum + pair[0].distance(pair[1]))
}

/// The candidate rejoins that reduce the bends (or, for the same number, shorten the track). Best reduction first.
fn candidates(points: &[Point]) -> Vec<Vec<Point>> {
    let count = points.len();
    let before = (count, length(points));
    let mut found: Vec<Vec<Point>> = Vec::new();
    for from in 0..count.saturating_sub(2) {
        for to in (from + 2..count.min(from + SPAN + 1)).rev() {
            // Both "straight → diagonal" and "diagonal → straight"
            let mut late = octilinear(points[from], points[to]);
            let mut early = octilinear(points[to], points[from]);
            early.reverse();
            for joint in [&mut late, &mut early] {
                let mut made = points[..from].to_vec();
                made.append(joint);
                made.extend_from_slice(&points[to + 1..]);
                let made = straightened(&made);
                let after = (made.len(), length(&made));
                // A difference of less than 1µm is rounding noise. It does not count as a fix
                let shorter = after.0 == before.0 && after.1 + Nm::new(1_000) < before.1;
                if (after.0 < before.0 || shorter) && !found.contains(&made) {
                    found.push(made);
                }
            }
        }
    }
    found.sort_by_key(|made| (made.len(), length(made)));
    found
}

/// The number of bends (the number of intermediate points).
fn bends(tracks: &BTreeMap<u64, Vec<Point>>) -> usize {
    tracks
        .values()
        .map(|points| points.len().saturating_sub(2))
        .sum()
}

impl App {
    /// The check counts without the zones.
    fn tidy_score(&self) -> Score {
        let mut items = copperweft_drc::items(
            &self.board,
            &self.board.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        items.retain(|item| item.kind != copperweft_rules::ItemKind::Zone);
        let rules = self.rules.ruleset(&self.board.netlist);
        let outline = copperweft_drc::BoardOutline::new(self.board.outline.clone());
        let report = copperweft_drc::check(
            &copperweft_drc::DrcInput::new(&items, &rules, self.board.stackup.copper_count())
                .with_outline(&outline),
        );
        Score {
            errors: report.errors().count(),
            unrouted: copperweft_drc::ratsnest_of_all_copper(&items).len(),
            warnings: report.warnings().count(),
        }
    }

    /// [`Self::tidy_score`] of what moving one track can change: the copper within reach of
    /// `area` (where the track is and where it would be), and all of the track's own net.
    ///
    /// **The same counts go up or down as on the whole board.** A track moved comes too
    /// close only to what is beside it, and breaks only its own net's connection; every
    /// other violation and every other open connection is there before and after. Checking
    /// the whole board for each candidate shape is the number of bends times the size of
    /// the board, which does not finish on a board of a hundred nets.
    fn tidy_score_near(&self, net: copperweft_model::NetId, area: Aabb) -> Score {
        let Some(name) = self.board.netlist.get(net).map(|net| net.name.as_str()) else {
            return self.tidy_score();
        };
        let mut items = copperweft_drc::items(
            &self.board,
            &self.board.netlist,
            &copperweft_drc::BoardItems::default()
                .of_net(name)
                .and_within(area),
        );
        items.retain(|item| item.kind != copperweft_rules::ItemKind::Zone);
        let rules = self.rules.ruleset(&self.board.netlist);
        let outline = copperweft_drc::BoardOutline::new(self.board.outline.clone());
        let report = copperweft_drc::check(
            &copperweft_drc::DrcInput::new(&items, &rules, self.board.stackup.copper_count())
                .with_outline(&outline),
        );
        Score {
            errors: report.errors().count(),
            unrouted: copperweft_drc::ratsnest_of_all_copper(&items).len(),
            warnings: report.warnings().count(),
        }
    }

    /// The copper of one net as the checks see it, zones included.
    fn items_of(&self, net: Option<copperweft_model::NetId>) -> Vec<copperweft_drc::DrcItem> {
        let Some(name) = net
            .and_then(|id| self.board.netlist.get(id))
            .map(|net| net.name.as_str())
        else {
            return Vec::new();
        };
        copperweft_drc::items(
            &self.board,
            &self.board.netlist,
            &copperweft_drc::BoardItems::default().of_net(name),
        )
    }

    /// The check counts of one net, including the zones (unrouted, unconnected errors). **Whether something
    /// may be removed is decided with connections through zones in view too**: a via dropping to a zone looks
    /// "connected to nothing" unless zones are counted.
    ///
    /// **Only the net the copper belongs to is looked at.** Removing or shortening copper cannot bring
    /// two things closer, so the only thing it can make worse is whether its own net stays in one piece.
    /// Running every check on the whole board for each candidate (as this once did) took minutes on a small
    /// board. The whole board is still checked once at the end, and everything put back if it got worse.
    fn prune_score(&self, net: Option<copperweft_model::NetId>) -> (usize, usize) {
        let items = self.items_of(net);
        (
            copperweft_drc::ratsnest_of_all_copper(&items).len(),
            copperweft_drc::unconnected(&items).len(),
        )
    }

    /// [`Self::prune_score`] and [`Self::firm_unrouted`] together: what a removal must not make worse.
    fn prune_standing(&mut self, net: Option<copperweft_model::NetId>) -> (usize, usize, usize) {
        let (unrouted, errors) = self.prune_score(net);
        (unrouted, errors, self.firm_unrouted(net))
    }

    /// The number of unrouted connections of one net when the machine's tracks are thinned to a hair.
    ///
    /// **"The copper touches" alone is a weak connection.** A track's end is round and sticks out by half its
    /// width, so even when two ends are 0.05mm apart, or one stops just outside a pad's edge,
    /// the checks see a connection. Trimming tracks on the strength of that produces joints whose ends do not meet,
    /// and connections that merely graze an edge.
    /// If things stay connected when thin, the centre line reaches the other copper.
    ///
    /// **The machine's vias are thinned too.** A via whose rim reaches the edge of a pad and no
    /// further touches it, and the checks see a connection; the short track from the pad to the
    /// via's centre then looks like copper lying on copper. Trimmed away, it would leave a net
    /// that reads back from its own fabrication files as open, on a board reported as finished
    /// (the two-layer build of `examples/loop-logger` guards this). Thinned, a via is joined to what its
    /// centre is on: a track that ends there, a pad or a plane around it.
    fn firm_unrouted(&mut self, net: Option<copperweft_model::NetId>) -> usize {
        let hair = Nm::new(2_000);
        let widths: Vec<(copperweft_model::TrackId, Nm)> = self
            .board
            .tracks
            .iter()
            .filter(|(_, track)| track.net == net && track.provenance.author == Author::AutoRoute)
            .map(|(id, track)| (*id, track.width))
            .collect();
        for (id, _) in &widths {
            if let Some(track) = self.board.tracks.get_mut(*id) {
                track.width = hair;
            }
        }
        let lands: Vec<(copperweft_model::ViaId, Nm)> = self
            .board
            .vias
            .iter()
            .filter(|(_, via)| via.net == net && via.provenance.author == Author::AutoRoute)
            .map(|(id, via)| (*id, via.diameter))
            .collect();
        for (id, _) in &lands {
            if let Some(via) = self.board.vias.get_mut(*id) {
                via.diameter = hair;
            }
        }
        let unrouted = copperweft_drc::ratsnest_of_all_copper(&self.items_of(net)).len();
        for (id, width) in widths {
            if let Some(track) = self.board.tracks.get_mut(id) {
                track.width = width;
            }
        }
        for (id, diameter) in lands {
            if let Some(via) = self.board.vias.get_mut(id) {
                via.diameter = diameter;
            }
        }
        unrouted
    }

    /// Whether `net`, after a removal or a trim, is no worse than `before` (unrouted, errors,
    /// unrouted when thinned). If it is no worse, returns the new counts.
    fn prunes(
        &mut self,
        net: Option<copperweft_model::NetId>,
        before: (usize, usize, usize),
    ) -> Option<(usize, usize, usize)> {
        let after = self.prune_score(net);
        if after.0 > before.0 || after.1 > before.1 {
            return None;
        }
        let firm = self.firm_unrouted(net);
        (firm <= before.2).then_some((after.0, after.1, firm))
    }

    /// Removes, from the copper the machine routed, **what contributes nothing to connectivity**.
    ///
    /// The checks run after every removal and trim, and only those that increase neither unrouted connections nor errors are taken.
    /// Only the machine's tracks and vias are touched. At the end the zones are refilled and the whole board checked; if it got worse,
    /// everything is put back.
    pub(crate) fn prune_dead_copper(&mut self) -> Value {
        let started = std::time::Instant::now();
        let overall = |app: &mut App| {
            let check = app.board_check();
            (
                check["unrouted"].as_u64().unwrap_or(0),
                check["drc_errors"].as_u64().unwrap_or(0),
            )
        };
        let whole_before = overall(self);
        let tracks_before = self.board.tracks.clone();
        let vias_before = self.board.vias.clone();
        let machine = |track: &Track| {
            track.provenance.author == Author::AutoRoute && !track.provenance.locked
        };
        // The candidates to trim back to: pad centres, vias, track ends (per net)
        let pins = self.board.netlist.pin_index();
        let mut anchors: Vec<(Option<copperweft_model::NetId>, Point)> = Vec::new();
        for component in self.board.components.values() {
            let Some(footprint) = self.board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            for pad in &footprint.pads {
                let net = pins
                    .get(&copperweft_model::PinRef::new(
                        component.reference.clone(),
                        pad.name.clone(),
                    ))
                    .copied();
                anchors.push((
                    net,
                    pad.local_transform()
                        .then(placement)
                        .apply(Point::new(Nm::ZERO, Nm::ZERO)),
                ));
            }
        }

        // **A pin's drop to its plane is not a candidate.** The short track from a pad
        // to a via beside it, on a net that has a zone, and that via: taking either
        // away cuts the pin off its plane, so the answer is known, and asking costs a
        // check of the whole net against its plane — for each of the hundreds of
        // supply pins under a ball grid array, minutes in all.
        let plane_nets: std::collections::BTreeSet<copperweft_model::NetId> = self
            .board
            .zones
            .values()
            .filter_map(|zone| zone.net)
            .collect();
        let same = |a: Point, b: Point| a == b;
        let mut drop_tracks: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
        let mut drop_vias: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
        for (id, track) in self.board.tracks.iter() {
            let Some(net) = track.net.filter(|net| plane_nets.contains(net)) else {
                continue;
            };
            if !machine(track) || track.points.len() != 2 {
                continue;
            }
            let (first, last) = (track.points[0], track.points[1]);
            let on_pad = |at: Point| {
                anchors
                    .iter()
                    .any(|(of, pad)| *of == Some(net) && same(*pad, at))
            };
            let via_at = |at: Point| {
                self.board
                    .vias
                    .iter()
                    .find(|(_, via)| via.net == Some(net) && same(via.at, at))
                    .map(|(id, _)| id.raw())
            };
            let via = match (on_pad(first), on_pad(last)) {
                (true, false) => via_at(last),
                (false, true) => via_at(first),
                _ => None,
            };
            if let Some(via) = via {
                drop_tracks.insert(id.raw());
                drop_vias.insert(via);
            }
        }

        // Where each net stands, measured the first time one of its tracks or vias is tried
        let mut standing: BTreeMap<Option<copperweft_model::NetId>, (usize, usize, usize)> =
            BTreeMap::new();
        let (mut removed_tracks, mut removed_vias, mut trimmed) = (0usize, 0usize, 0usize);
        let mut trimmed_ids: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
        loop {
            let mut changed = false;
            // 1. Tracks whose removal does not change connectivity. **Longest first** (of a loop, the shorter one stays)
            let mut ids: Vec<(Nm, copperweft_model::TrackId)> = self
                .board
                .tracks
                .iter()
                .filter(|(id, track)| machine(track) && !drop_tracks.contains(&id.raw()))
                .map(|(id, track)| (length(&track.points), *id))
                .collect();
            ids.sort_by_key(|(long, id)| (std::cmp::Reverse(*long), id.raw()));
            for (_, id) in &ids {
                let Some(net) = self.board.tracks.get(*id).map(|track| track.net) else {
                    continue;
                };
                let before = match standing.get(&net) {
                    Some(before) => *before,
                    None => self.prune_standing(net),
                };
                standing.insert(net, before);
                let Some(track) = self.board.tracks.remove(*id) else {
                    continue;
                };
                if let Some(kept) = self.prunes(net, before) {
                    standing.insert(net, kept);
                    removed_tracks += 1;
                    trimmed_ids.remove(&id.raw());
                    changed = true;
                } else {
                    self.board.tracks.insert_with_id(*id, track);
                }
            }
            // 2. Trim the end of a track back to where it connects
            let ids: Vec<copperweft_model::TrackId> = self
                .board
                .tracks
                .iter()
                .filter(|(id, track)| machine(track) && !drop_tracks.contains(&id.raw()))
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                for from_start in [false, true] {
                    while let Some(track) = self.board.tracks.get(id) {
                        let net = track.net;
                        let mut points = track.points.clone();
                        if from_start {
                            points.reverse();
                        }
                        let last = points.len() - 1;
                        if last == 0 {
                            break;
                        }
                        let (inner, end) = (points[last - 1], points[last]);
                        let leg = copperweft_geom::Segment::new(inner, end);
                        // The connection targets on the last segment (their feet on it). Try the nearer ones first
                        let mut stops: Vec<Point> = anchors
                            .iter()
                            .filter(|(net, _)| *net == track.net)
                            .map(|(_, at)| *at)
                            .chain(
                                self.board
                                    .vias
                                    .values()
                                    .filter(|via| via.net == track.net)
                                    .map(|via| via.at),
                            )
                            .chain(
                                self.board
                                    .tracks
                                    .iter()
                                    .filter(|(other, held)| {
                                        **other != id
                                            && held.net == track.net
                                            && held.layer == track.layer
                                    })
                                    .flat_map(|(_, held)| {
                                        [held.points.first(), held.points.last()]
                                            .into_iter()
                                            .flatten()
                                            .copied()
                                    }),
                            )
                            .filter(|at| leg.distance_to_point(*at) <= Nm::new(1_000_000))
                            .map(|at| leg.closest_point(at))
                            .filter(|at| *at != end && *at != inner)
                            .collect();
                        stops.sort_by_key(|at| at.distance_sq(inner));
                        stops.dedup();
                        // The shortest result is dropping the whole last segment
                        let mut shapes: Vec<Vec<Point>> = Vec::new();
                        if last >= 2 {
                            shapes.push(points[..last].to_vec());
                        }
                        for stop in stops {
                            let mut shape = points[..last].to_vec();
                            shape.push(stop);
                            shapes.push(shape);
                        }
                        let mut cut = false;
                        let before = match standing.get(&net) {
                            Some(before) => *before,
                            None => self.prune_standing(net),
                        };
                        standing.insert(net, before);
                        for mut shape in shapes {
                            if from_start {
                                shape.reverse();
                            }
                            let old = self
                                .board
                                .tracks
                                .get_mut(id)
                                .map(|track| std::mem::replace(&mut track.points, shape));
                            let firmly = self.prunes(net, before);
                            if let Some(kept) = firmly {
                                standing.insert(net, kept);
                                cut = true;
                                break;
                            }
                            if let (Some(old), Some(track)) = (old, self.board.tracks.get_mut(id)) {
                                track.points = old;
                            }
                        }
                        if !cut {
                            break;
                        }
                        trimmed_ids.insert(id.raw());
                        changed = true;
                    }
                }
            }
            // 3. Vias whose removal does not change connectivity
            let ids: Vec<copperweft_model::ViaId> = self
                .board
                .vias
                .iter()
                .filter(|(id, via)| {
                    via.provenance.author == Author::AutoRoute
                        && !via.provenance.locked
                        && !drop_vias.contains(&id.raw())
                })
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                let Some(net) = self.board.vias.get(id).map(|via| via.net) else {
                    continue;
                };
                let before = match standing.get(&net) {
                    Some(before) => *before,
                    None => self.prune_standing(net),
                };
                standing.insert(net, before);
                let Some(via) = self.board.vias.remove(id) else {
                    continue;
                };
                if let Some(kept) = self.prunes(net, before) {
                    standing.insert(net, kept);
                    removed_vias += 1;
                    changed = true;
                } else {
                    self.board.vias.insert_with_id(id, via);
                }
            }
            if !changed {
                break;
            }
        }
        trimmed += trimmed_ids.len();

        // Refill the zones and check the whole board. If it got worse, act as if nothing had been changed
        let mut reverted = false;
        if removed_tracks + removed_vias + trimmed > 0 {
            self.proposal = None;
            self.refill_zones();
            let whole = overall(self);
            if whole.0 > whole_before.0 || whole.1 > whole_before.1 {
                self.board.tracks = tracks_before;
                self.board.vias = vias_before;
                self.refill_zones();
                reverted = true;
                (removed_tracks, removed_vias, trimmed) = (0, 0, 0);
            }
            self.invalidate_drc();
        }
        json!({
            "removed_tracks": removed_tracks,
            "removed_vias": removed_vias,
            "prune_seconds": started.elapsed().as_secs(),
            "trimmed_tracks": trimmed,
            "reverted": reverted,
        })
    }

    /// Merges the machine's tracks that join end to end into one polyline. Returns how many were merged.
    ///
    /// The router draws "from the pad to the grid point" and "from the grid point onward" as separate tracks. Left separate,
    /// the bend-removal stage cannot rejoin across the joint (a shape that goes past the pad and comes back remains).
    /// **The shape of the copper does not change**, so no checks are run. Where the joint has a 3rd track, a via or a pad,
    /// nothing is merged (that is a meaningful branch).
    pub(crate) fn merge_chains(&mut self) -> usize {
        let pins = self.board.netlist.pin_index();
        let mut pads: Vec<(copperweft_geom::Aabb, Option<copperweft_model::NetId>)> = Vec::new();
        for component in self.board.components.values() {
            let Some(footprint) = self.board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            for pad in &footprint.pads {
                let net = pins
                    .get(&copperweft_model::PinRef::new(
                        component.reference.clone(),
                        pad.name.clone(),
                    ))
                    .copied();
                pads.push((pad.bounds_in_board(placement), net));
            }
        }
        let mut merged = 0usize;
        loop {
            // Per end position, the tracks that end there (same layer and net)
            type Key = (i64, i64, u8, Option<u64>);
            let mut ends: BTreeMap<Key, Vec<(copperweft_model::TrackId, bool)>> = BTreeMap::new();
            for (id, track) in self.board.tracks.iter() {
                let (Some(first), Some(last)) = (track.points.first(), track.points.last()) else {
                    continue;
                };
                for (point, at_end) in [(first, false), (last, true)] {
                    ends.entry((
                        point.x.as_nm(),
                        point.y.as_nm(),
                        track.layer.0,
                        track.net.map(|net| net.raw()),
                    ))
                    .or_default()
                    .push((*id, at_end));
                }
            }
            let pair =
                ends.iter().find_map(|(key, here)| {
                    let [(a, a_end), (b, b_end)] = here.as_slice() else {
                        return None;
                    };
                    if a == b {
                        return None;
                    }
                    let (one, other) = (self.board.tracks.get(*a)?, self.board.tracks.get(*b)?);
                    let machine = |track: &Track| {
                        track.provenance.author == Author::AutoRoute && !track.provenance.locked
                    };
                    let at = Point::new(Nm::new(key.0), Nm::new(key.1));
                    let junction =
                        self.board.vias.values().any(|via| {
                            via.net == one.net && via.at.distance(at) <= via.diameter / 2
                        }) || pads
                            .iter()
                            .any(|(area, net)| *net == one.net && area.contains(at));
                    (machine(one) && machine(other) && one.width == other.width && !junction)
                        .then_some((*a, *a_end, *b, *b_end))
                });
            let Some((a, a_end, b, b_end)) = pair else {
                break;
            };
            let Some(other) = self.board.tracks.remove(b) else {
                break;
            };
            let Some(one) = self.board.tracks.get_mut(a) else {
                break;
            };
            // Join them with `one` oriented to end at the joint and `other` to start from it
            if !a_end {
                one.points.reverse();
            }
            let mut rest = other.points;
            if b_end {
                rest.reverse();
            }
            one.points.extend(rest.into_iter().skip(1));
            merged += 1;
        }
        if merged > 0 {
            self.invalidate_drc();
        }
        merged
    }

    /// Tidies the tracks the machine routed (`board tidy`). Removes the unneeded copper, merges tracks that join end to end
    /// into one, and then removes the unneeded bends.
    ///
    /// **Until a pass finds nothing more** (three passes at most). Taking a bend out
    /// can leave the end of a track with nothing to hold, and trimming that end can
    /// let two tracks be merged and the bend between them go: one pass does not
    /// always see the end of it, and tidying a tidied board must change nothing.
    pub(crate) fn tidy_routing(&mut self) -> Value {
        const PASSES: usize = 3;
        const COUNTED: [&str; 5] = [
            "removed_tracks",
            "removed_vias",
            "trimmed_tracks",
            "changed",
            "prune_seconds",
        ];
        let mut whole: Option<Value> = None;
        for _ in 0..PASSES {
            let pruned = self.prune_dead_copper();
            let merged = self.merge_chains();
            let mut report = self.straighten_bends();
            if let (Some(map), Some(pruned)) = (report.as_object_mut(), pruned.as_object()) {
                for (key, value) in pruned {
                    map.insert(key.clone(), value.clone());
                }
                map.insert("merged_tracks".into(), json!(merged));
            }
            let did = |key: &str| report[key].as_u64().unwrap_or(0);
            let nothing = merged == 0
                && did("removed_tracks")
                    + did("removed_vias")
                    + did("trimmed_tracks")
                    + did("changed")
                    == 0;
            match whole.as_mut() {
                None => whole = Some(report),
                Some(whole) => {
                    // The counts of the passes are added up; the board is described
                    // as the last pass left it, the bends as the first found them
                    let before = whole["bends_before"].clone();
                    let mut sums: Vec<(&str, u64)> = COUNTED
                        .iter()
                        .map(|key| (*key, whole[*key].as_u64().unwrap_or(0) + did(key)))
                        .collect();
                    sums.push((
                        "merged_tracks",
                        whole["merged_tracks"].as_u64().unwrap_or(0) + merged as u64,
                    ));
                    let seconds = whole["seconds"].as_u64().unwrap_or(0)
                        + report["seconds"].as_u64().unwrap_or(0);
                    let reverted = whole["reverted"].as_bool().unwrap_or(false)
                        || report["reverted"].as_bool().unwrap_or(false);
                    *whole = report;
                    if let Some(map) = whole.as_object_mut() {
                        map.insert("bends_before".into(), before);
                        for (key, sum) in sums {
                            if map.contains_key(key) {
                                map.insert(key.into(), json!(sum));
                            }
                        }
                        map.insert("seconds".into(), json!(seconds));
                        map.insert("reverted".into(), json!(reverted));
                    }
                }
            }
            if nothing {
                break;
            }
        }
        whole.unwrap_or_else(|| json!({}))
    }

    /// Removes unneeded bends from the tracks the machine routed.
    ///
    /// Returns the number of tracks fixed, and the number of bends before and after.
    pub(crate) fn straighten_bends(&mut self) -> Value {
        let started = std::time::Instant::now();
        let overall = |app: &mut App| {
            let check = app.board_check();
            (
                check["unrouted"].as_u64().unwrap_or(0),
                check["drc_errors"].as_u64().unwrap_or(0),
            )
        };
        let whole_before = overall(self);
        let original: BTreeMap<u64, Track> = self
            .board
            .tracks
            .iter()
            .filter(|(_, track)| crate::layout::droppable(&track.provenance))
            .map(|(id, track)| (id.raw(), track.clone()))
            .collect();
        let shape = |app: &App| -> BTreeMap<u64, Vec<Point>> {
            app.board
                .tracks
                .iter()
                .filter(|(id, _)| original.contains_key(&id.raw()))
                .map(|(id, track)| (id.raw(), track.points.clone()))
                .collect()
        };
        let bends_before = bends(&shape(self));

        // How far a track's neighbourhood reaches: further than any clearance a rule asks for
        let reach = Nm::new(3_000_000);
        let around = |shapes: [&[Point]; 2], width: Nm| -> Aabb {
            shapes
                .iter()
                .flat_map(|points| points.iter())
                .fold(Aabb::EMPTY, |bounds, at| {
                    bounds.union(Aabb::from_corners(*at, *at))
                })
                .inflated(reach + width / 2)
        };
        // The fixed tracks and their new shapes
        let mut tidied: BTreeMap<u64, Vec<Point>> = BTreeMap::new();
        for raw in original.keys() {
            let id = copperweft_model::Id::from_raw(*raw);
            let Some(mut now) = self.board.tracks.get(id).map(|track| track.points.clone()) else {
                continue;
            };
            let first = now.clone();
            // Intermediate points along a straight run do not change the shape, so they are removed without a check
            let plain = straightened(&now);
            if plain.len() >= 2 {
                now = plain;
            }
            let (net, width) = match self.board.tracks.get(id) {
                Some(track) => (track.net, track.width),
                None => continue,
            };
            // Until no candidate can be taken
            'again: loop {
                for made in candidates(&now) {
                    // Both shapes are judged over the same neighbourhood: the one that
                    // holds the track as it is and as it would be
                    let area = around([&now, &made], width);
                    let score_of = |app: &App| match net {
                        Some(net) => app.tidy_score_near(net, area),
                        None => app.tidy_score(),
                    };
                    if let Some(track) = self.board.tracks.get_mut(id) {
                        track.points.clone_from(&now);
                    }
                    let before = score_of(self);
                    if let Some(track) = self.board.tracks.get_mut(id) {
                        track.points.clone_from(&made);
                    }
                    if score_of(self).no_worse_than(before) {
                        now = made;
                        continue 'again;
                    }
                }
                break;
            }
            if let Some(track) = self.board.tracks.get_mut(id) {
                track.points.clone_from(&now);
            }
            if now != first {
                tidied.insert(*raw, now);
            }
        }

        // **Refill the zones and check the whole board.** Moving a track changes how the zone on the same layer is cut
        // away, and a pad that was connected through the zone can be cut off. If it got worse, narrow down the tracks that made it worse
        // by halves, and put only those back (putting everything back would throw away what was fixed too)
        let put = |app: &mut App, raws: &[u64], tidy: bool| {
            for raw in raws {
                let Some(track) = app
                    .board
                    .tracks
                    .get_mut(copperweft_model::Id::from_raw(*raw))
                else {
                    continue;
                };
                match (tidy, tidied.get(raw), original.get(raw)) {
                    (true, Some(points), _) => track.points.clone_from(points),
                    (false, _, Some(old)) => track.points.clone_from(&old.points),
                    _ => {}
                }
            }
        };
        let all: Vec<u64> = tidied.keys().copied().collect();
        put(self, &all, false);
        let mut kept = 0usize;
        let mut left = 0usize;
        let mut groups = vec![all];
        while let Some(group) = groups.pop() {
            if group.is_empty() {
                continue;
            }
            put(self, &group, true);
            self.proposal = None;
            self.refill_zones();
            let whole = overall(self);
            if whole.0 <= whole_before.0 && whole.1 <= whole_before.1 {
                kept += group.len();
                continue;
            }
            put(self, &group, false);
            if group.len() == 1 {
                left += 1;
            } else {
                let (front, back) = group.split_at(group.len() / 2);
                groups.push(back.to_vec());
                groups.push(front.to_vec());
            }
        }
        self.proposal = None;
        self.refill_zones();
        self.invalidate_drc();
        let bends_after = bends(&shape(self));
        json!({
            "tracks": original.len(),
            "changed": kept,
            // Tracks left as they were, because fixing them would cut a connection through a zone
            "left_alone": left,
            "bends_before": bends_before,
            "bends_after": bends_after,
            "seconds": started.elapsed().as_secs(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).expect("x"), mm(y).expect("y"))
    }

    /// For a track with a 45° bend right after a 90° bend, the shape that goes from straight directly into the 45° comes first among the candidates.
    #[test]
    fn a_right_angle_followed_by_a_diagonal_becomes_one_bend() {
        // Vertical → horizontal → diagonal (the shape the router leaves)
        let line = [
            p("6.284", "0.616"),
            p("6.284", "1.299"),
            p("6.792", "1.299"),
            p("7.046", "1.553"),
        ];
        let best = candidates(&line).into_iter().next().expect("a candidate");
        assert_eq!(best.len(), 3, "{best:?}");
        assert_eq!(best.first(), line.first());
        assert_eq!(best.last(), line.last(), "the ends do not move");
        assert!(length(&best) < length(&line));
    }

    /// The small jog that moves from the pad onto the grid (90°, 90°) becomes a single 45°.
    #[test]
    fn a_tiny_jog_becomes_one_bend() {
        let line = [
            p("1.3", "-0.99"),
            p("1.3", "-0.225"),
            p("1.331", "-0.225"),
            p("1.331", "0.537"),
        ];
        let best = candidates(&line).into_iter().next().expect("a candidate");
        assert_eq!(best.len(), 3, "{best:?}");
        assert_eq!((best[0], best[2]), (line[0], line[3]));
    }

    /// A straight track, or one that bends only once, has no candidates.
    #[test]
    fn a_line_that_is_already_simple_is_left_alone() {
        assert!(candidates(&[p("0", "0"), p("5", "0")]).is_empty());
        assert!(candidates(&[p("0", "0"), p("3", "0"), p("5", "2")]).is_empty());
    }

    /// Intermediate points along a straight run are removed. A reversal is not.
    #[test]
    fn points_along_a_straight_run_are_dropped() {
        let line = [
            p("0", "0"),
            p("1", "0"),
            p("1", "0"),
            p("2", "0"),
            p("2", "1"),
        ];
        assert_eq!(
            straightened(&line),
            vec![p("0", "0"), p("2", "0"), p("2", "1")]
        );
        let back = [p("0", "0"), p("2", "0"), p("1", "0")];
        assert_eq!(straightened(&back), back.to_vec());
    }
}
