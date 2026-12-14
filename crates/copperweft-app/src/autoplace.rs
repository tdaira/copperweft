//! Auto-placement, as a proposal (DESIGN.md, "Placement").
//!
//! # What the machine may move
//!
//! By default, **only the components that are not placed yet**: those still piled on one
//! another, and those waiting outside the outline. A component on the board is
//! where somebody put it, and the board does not record whether that somebody
//! was a person, so everything on the board is treated as fixed. The placer
//! sees the fixed components as obstacles and as the other ends of the nets.
//! The CLI can opt specific unwired parts into a competing placement trial.
//!
//! # Only the placer's own geometry is trusted
//!
//! The placer works on boxes and pin offsets, turned in quarter turns and
//! mirrored for the back side by its own rule. The board has its own rule for
//! the same things. Rather than assume the two agree, each component is handed
//! over **as it lies now** (already turned and mirrored), and the turn the
//! placer answers with is translated back by checking which component rotation
//! puts the pads where the placer put the pins.

use std::collections::BTreeSet;

use copperweft_edit::{Change, ChangeSet};
use copperweft_geom::{Aabb, Contour, Point, Vec2};
use copperweft_i18n::tr;
use copperweft_model::{Author, Board, ComponentId, PinRef, Side};
use copperweft_place::{Orientation, Part, Pin, PlaceOptions, PlaceRequest, Placement};
use copperweft_units::{Angle, Nm, Unit};
use serde_json::{Value, json};

use crate::{App, Proposal};

/// The room given around a component that has no courtyard.
const BODY_MARGIN: Nm = Nm::new(250_000);

/// How far a pad may be from where the placer put its pin and still count as
/// the same place (the centre of a box is rounded to a whole nanometre).
const SAME_PLACE: i64 = 4;

fn centre(bounds: Aabb) -> Point {
    Point::new(
        Nm::new((bounds.min().x.as_nm() + bounds.max().x.as_nm()) / 2),
        Nm::new((bounds.min().y.as_nm() + bounds.max().y.as_nm()) / 2),
    )
}

/// `v` as the placer must be given it so that its own mirroring of a
/// back-side component gives `v` back.
fn handed(v: Vec2, side: Side) -> Vec2 {
    match side {
        Side::Top => v,
        Side::Bottom => Vec2::new(Nm::new(-v.x.as_nm()), v.y),
    }
}

/// One component as handed to the placer, and what is needed to read the answer.
struct Handed {
    id: ComponentId,
    /// The centre of every pad, as an offset from the component's position.
    pads: Vec<Vec2>,
}

/// What the placer answered.
pub(crate) struct Placed {
    /// The moves, as a change set made by the machine.
    pub(crate) set: ChangeSet,
    /// How many of the moved components still overlap another component or
    /// leave the board.
    ///
    /// Counted here and not taken from the placer's report: the report also
    /// counts components that were never the placer's to move (an edge
    /// connector that overhangs the outline on purpose), and a person asked to
    /// "check before accepting" needs to hear about the proposal only.
    pub(crate) troubled: usize,
    /// The placer's estimate of the wire length (half-perimeter) afterwards.
    pub(crate) wire_length: Nm,
}

/// Asks the placer where the components in `movable` should go.
///
fn corners(area: Aabb) -> [Point; 4] {
    let (min, max) = (area.min(), area.max());
    [min, Point::new(max.x, min.y), max, Point::new(min.x, max.y)]
}

/// How many cells the longer side of the board is cut into when the part of
/// its bounding rectangle outside the outline is looked for.
const OUTLINE_CELLS: i64 = 64;

/// The parts of `area` (the outline's bounding rectangle) that are outside the
/// outline, as rectangles. Empty for a rectangular board.
///
/// The rectangle is cut into cells; a cell with a corner outside the outline is
/// outside (so a component is never put across the edge), runs of such cells
/// along a row become one rectangle, and equal runs in the rows above join it.
/// An L-shaped board gives one rectangle; a rounded corner a few small ones.
pub(crate) fn outside_outline(edge: &Contour, area: Aabb) -> Vec<Aabb> {
    if *edge == Contour::from_aabb(area) || area.width() <= Nm::ZERO || area.height() <= Nm::ZERO {
        return Vec::new();
    }
    let cell = (area.width().max(area.height()).as_nm() / OUTLINE_CELLS).max(1);
    let (columns, rows) = (
        (area.width().as_nm() + cell - 1) / cell,
        (area.height().as_nm() + cell - 1) / cell,
    );
    let x = |column: i64| Nm::new((area.min().x.as_nm() + column * cell).min(area.max().x.as_nm()));
    let y = |row: i64| Nm::new((area.min().y.as_nm() + row * cell).min(area.max().y.as_nm()));
    // The grid points once, then each cell asks its four
    let inside: Vec<Vec<bool>> = (0..=rows)
        .map(|row| {
            (0..=columns)
                .map(|column| {
                    edge.contains_point(Point::new(x(column), y(row)))
                        .is_inside_or_boundary()
                })
                .collect()
        })
        .collect();
    let at = |row: i64, column: i64| -> bool {
        usize::try_from(row)
            .ok()
            .zip(usize::try_from(column).ok())
            .is_some_and(|(row, column)| inside[row][column])
    };
    let out = |row: i64, column: i64| {
        !(at(row, column) && at(row, column + 1) && at(row + 1, column) && at(row + 1, column + 1))
    };
    // (first column, end column, first row, end row), open while the same run repeats
    let mut open: Vec<(i64, i64, i64, i64)> = Vec::new();
    let mut found: Vec<(i64, i64, i64, i64)> = Vec::new();
    for row in 0..rows {
        let mut runs = Vec::new();
        let mut column = 0;
        while column < columns {
            if out(row, column) {
                let start = column;
                while column < columns && out(row, column) {
                    column += 1;
                }
                runs.push((start, column));
            } else {
                column += 1;
            }
        }
        let mut next = Vec::new();
        for (start, end) in runs {
            match open.iter().position(|run| (run.0, run.1) == (start, end)) {
                Some(index) => {
                    let mut run = open.swap_remove(index);
                    run.3 = row + 1;
                    next.push(run);
                }
                None => next.push((start, end, row, row + 1)),
            }
        }
        found.append(&mut open);
        open = next;
    }
    found.append(&mut open);
    found
        .into_iter()
        .map(|(start, end, low, high)| {
            Aabb::from_corners(Point::new(x(start), y(low)), Point::new(x(end), y(high)))
        })
        .collect()
}

/// `None` if there is nothing it may move.
pub(crate) fn propose_placement(
    board: &Board,
    movable: &BTreeSet<ComponentId>,
    area: Aabb,
) -> Option<Placed> {
    let nets = board.netlist.pin_index();
    let mut parts = Vec::new();
    let mut placements = Vec::new();
    let mut handed_over = Vec::new();
    for (id, component) in board.components.iter() {
        let id = *id;
        let Some(footprint) = board.footprint_of(component) else {
            continue;
        };
        let transform = component.transform();
        let offset = |at: Point| {
            Vec2::new(
                Nm::new(at.x.as_nm() - component.at.x.as_nm()),
                Nm::new(at.y.as_nm() - component.at.y.as_nm()),
            )
        };
        let mut pads = Vec::new();
        let mut pins = Vec::new();
        for pad in &footprint.pads {
            let at = offset(centre(pad.bounds_in_board(transform)));
            pads.push(at);
            if let Some(net) = nets.get(&PinRef::new(component.reference.clone(), pad.name.clone()))
            {
                pins.push(Pin::new(handed(at, component.side), *net));
            }
        }
        let body = match component.courtyard_in_board(footprint) {
            Some(courtyard) => courtyard.aabb(),
            None => component.bounds_in_board(footprint).inflated(BODY_MARGIN),
        };
        let (low, high) = (
            handed(offset(body.min()), component.side),
            handed(offset(body.max()), component.side),
        );
        let courtyard = Aabb::from_corners(
            Point::new(low.x.min(high.x), low.y.min(high.y)),
            Point::new(low.x.max(high.x), low.y.max(high.y)),
        );
        let may_move = movable.contains(&id) && !component.provenance.is_modification_protected();
        let placement = Placement::new(component.at, Orientation::Deg0, component.side);
        placements.push(if may_move {
            placement
        } else {
            placement.locked()
        });
        // A pin through the board takes up room on the other face too, and so
        // does a pad drawn on the far side: **that land, not the component's
        // body**, as the placement check counts it (`Faces` in `layout.rs`)
        let lands = footprint
            .pads
            .iter()
            .filter(|pad| pad.kind.drill().is_some() || pad.side == Side::Bottom)
            .map(|pad| {
                let bounds = pad.bounds_in_board(transform);
                let (low, high) = (
                    handed(offset(bounds.min()), component.side),
                    handed(offset(bounds.max()), component.side),
                );
                Aabb::from_corners(
                    Point::new(low.x.min(high.x), low.y.min(high.y)),
                    Point::new(low.x.max(high.x), low.y.max(high.y)),
                )
            });
        parts.push(Part::new(id, courtyard, pins).through_board(lands));
        handed_over.push(Handed { id, pads });
    }
    if placements.iter().all(|placement| placement.locked) {
        return None;
    }

    let keepouts = board
        .keepouts
        .values()
        .filter(|keepout| keepout.rules.no_component)
        .map(copperweft_model::Keepout::aabb);
    // **The board is its outline, not the rectangle around it.** The placer
    // knows one rectangle and rectangles to stay out of, so what the outline
    // cuts away from the rectangle (a notch, the missing arm of an L, a rounded
    // corner) is handed over as such
    let edge = board.outline.first();
    let cut_away = edge
        .map(|edge| outside_outline(edge, area))
        .unwrap_or_default();
    let request = PlaceRequest::new(parts, placements, area)
        .excluding(keepouts)
        .excluding(cut_away);
    let report = copperweft_place::place(&request, &PlaceOptions::default());

    let mut set = ChangeSet::new(tr!("Auto-placement"), Author::AutoPlace);
    for ((before, after), handed) in request
        .placements
        .iter()
        .zip(&report.placements)
        .zip(&handed_over)
    {
        if before.locked || before == after {
            continue;
        }
        let Some(component) = board.components.get(handed.id) else {
            continue;
        };
        let rotation = rotation_for(board, component, handed, after);
        set.push(Change::MoveComponent {
            id: handed.id,
            at: after.at,
            rotation,
        });
    }
    let boxes: Vec<Aabb> = request
        .parts
        .iter()
        .zip(&report.placements)
        .map(|(part, placement)| placement.courtyard_at(part.courtyard))
        .collect();
    let troubled = (0..boxes.len())
        .filter(|&index| !request.placements[index].locked)
        .filter(|&index| {
            let own = boxes[index];
            let outside = !(area.contains(own.min()) && area.contains(own.max()))
                || edge.is_some_and(|edge| {
                    corners(own)
                        .into_iter()
                        .any(|corner| !edge.contains_point(corner).is_inside_or_boundary())
                });
            outside
                || (0..boxes.len()).any(|other| {
                    other != index
                        && copperweft_place::clash(
                            (&request.parts[index], &report.placements[index]),
                            (&request.parts[other], &report.placements[other]),
                            Nm::ZERO,
                        )
                        .is_some()
                })
        })
        .count();
    Some(Placed {
        set,
        troubled,
        wire_length: report.hpwl,
    })
}

/// The component rotation that puts the pads where the placer put them.
///
/// The placer turned the component, as it lies, by some quarter turns. Whether
/// that adds to or takes from the component's own rotation depends on how each
/// side mirrors, so both are tried against the pads.
fn rotation_for(
    board: &Board,
    component: &copperweft_model::Component,
    handed: &Handed,
    after: &Placement,
) -> Angle {
    let turn = after.orientation.angle();
    if turn == Angle::ZERO {
        return component.rotation;
    }
    let Some(footprint) = board.footprint_of(component) else {
        return component.rotation;
    };
    let wanted: Vec<Point> = handed
        .pads
        .iter()
        .map(|pad| after.pin_at(&Pin::new(handed_back(*pad, component.side), NO_NET)))
        .collect();
    let fits = |rotation: Angle| {
        let mut moved = component.clone();
        moved.at = after.at;
        moved.rotation = rotation;
        let transform = moved.transform();
        footprint.pads.iter().zip(&wanted).all(|(pad, wanted)| {
            let at = centre(pad.bounds_in_board(transform));
            (at.x.as_nm() - wanted.x.as_nm()).abs() <= SAME_PLACE
                && (at.y.as_nm() - wanted.y.as_nm()).abs() <= SAME_PLACE
        })
    };
    let added = (component.rotation + turn).normalized();
    let taken = (component.rotation - turn).normalized();
    if fits(added) || !fits(taken) {
        added
    } else {
        taken
    }
}

/// The inverse of [`handed`] is itself; named for the reader.
fn handed_back(v: Vec2, side: Side) -> Vec2 {
    handed(v, side)
}

/// A pin's net does not matter when only its position is asked for.
const NO_NET: copperweft_model::NetId = copperweft_model::NetId::from_raw(0);

impl App {
    /// CLI only. Compare two actual routes from the same starting copper. No
    /// intermediate placement is saved. The budget applies to each alternative.
    pub(crate) fn route_with_placement(
        &mut self,
        rounds: usize,
        refs: &[&str],
    ) -> Result<Value, Vec<String>> {
        let started = std::time::Instant::now();
        let mut allowed = BTreeSet::new();
        for name in refs {
            let Some((id, part)) = self
                .board
                .components
                .iter()
                .find(|(_, p)| p.reference == *name)
            else {
                return Err(vec![format!("unknown component {name}")]);
            };
            if part.provenance.is_modification_protected() {
                return Err(vec![format!("protected component {name}")]);
            }
            allowed.insert(*id);
        }
        // A pin already attached to fixed copper must never be pulled away.
        // Conservatively exclude every part sharing a routed or manual net.
        let wired: BTreeSet<_> = self
            .board
            .tracks
            .values()
            .filter_map(|t| t.net)
            .chain(self.board.vias.values().filter_map(|v| v.net))
            .collect();
        for (id, net) in self.board.netlist.iter() {
            if wired.contains(&id)
                || net.manually_connected_pins().next().is_some()
                || matches!(net.role, copperweft_model::NetRole::Rf)
            {
                allowed.retain(|part| {
                    self.board.components.get(*part).is_some_and(|p| {
                        !net.pins.iter().any(|pin| pin.pin.reference == p.reference)
                    })
                });
            }
        }
        let initial = self.board.clone();
        let mut fixed = self.route_all(rounds, true);
        fixed["moved"] = json!([]);
        // When the fixed layout failed, focus the placer on the endpoints of
        // those open nets. Otherwise compete on via count and track length.
        if !self.drc.rats.is_empty() {
            let open: BTreeSet<_> = self
                .drc
                .rats
                .iter()
                .flat_map(|(a, b)| [*a, *b])
                .filter_map(|at| self.net_under(at))
                .collect();
            allowed.retain(|id| {
                initial.components.get(*id).is_some_and(|p| {
                    open.iter()
                        .filter_map(|n| initial.netlist.get(*n))
                        .any(|net| net.pins.iter().any(|pin| pin.pin.reference == p.reference))
                })
            });
        }
        let Some(placed) = self
            .board_box()
            .filter(|_| !allowed.is_empty() && rounds > 0)
            .and_then(|area| propose_placement(&initial, &allowed, area))
            .filter(|p| p.troubled == 0 && !p.set.is_empty())
        else {
            return Ok(fixed);
        };
        // Compare actual rule findings, so fixing one clearance error never
        // pays for a new one elsewhere on the board.
        let defects = |app: &App| {
            let (_, report) = app.drc_report();
            report
                .violations
                .into_iter()
                .filter(|v| v.constraint != "unconnected")
                .collect::<Vec<_>>()
        };
        let previous = defects(self);
        let mut trial = initial;
        copperweft_edit::apply(&mut trial, &placed.set).map_err(|e| vec![e.to_string()])?;
        let stationary = std::mem::replace(&mut self.board, trial);
        self.invalidate_drc();
        let legal = self.placement_report().as_object().is_some_and(|report| {
            report
                .values()
                .all(|v| v.as_array().is_some_and(Vec::is_empty))
        });
        if !legal {
            self.board = stationary;
            return Ok(fixed);
        }
        self.refill_zones();
        let mut candidate = self.route_all(rounds, true);
        let cost = |board: &Board, report: &Value| {
            (
                report["unrouted"].as_u64(),
                board.vias.len(),
                board
                    .tracks
                    .values()
                    .map(|t| i128::from(t.length().as_nm()))
                    .sum::<i128>(),
            )
        };
        let count = |report: &Value, key: &str| report[key].as_u64().unwrap_or(0);
        let better = cost(&self.board, &candidate) < cost(&stationary, &fixed)
            && count(&candidate, "drc_errors") <= count(&fixed, "drc_errors")
            && count(&candidate, "drc_warnings") <= count(&fixed, "drc_warnings")
            && defects(self).iter().all(|v| previous.contains(v));
        let mut result = if better {
            candidate["moved"] =
                json!(
                allowed
                    .iter()
                    .filter_map(|id| {
                        let old = stationary.components.get(*id)?;
                        let new = self.board.components.get(*id)?;
                        if new.at == old.at && new.rotation == old.rotation { return None; }
                        Some(json!({
                            "ref":new.reference,"x":new.at.x.to_string(),"y":new.at.y.to_string(),
                            "rotation":new.rotation.as_mdeg()/1000
                        }))
                    })
                    .collect::<Vec<_>>()
            );
            candidate
        } else {
            self.board = stationary;
            self.invalidate_drc();
            self.refresh_drc();
            fixed
        };
        result["placement_trial_accepted"] = json!(better);
        result["seconds"] = json!(started.elapsed().as_secs_f64());
        Ok(result)
    }

    /// Has the machine place the components not placed yet, and holds the
    /// result **as a proposal** (not in the board yet).
    pub(crate) fn propose_placement(&mut self) -> Option<Placed> {
        self.proposal = None;
        let Some(area) = self.board_box() else {
            self.status = tr!("Draw the board outline first").to_owned();
            return None;
        };
        let movable = self.unplaced_parts();
        let placed =
            propose_placement(&self.board, &movable, area).filter(|placed| !placed.set.is_empty());
        let Some(placed) = placed else {
            self.status = tr!("Nothing to place").to_owned();
            return None;
        };
        let count = placed.set.len();
        self.status = if placed.troubled == 0 {
            tr!("Placement proposal: {count} components", count = count)
        } else {
            tr!(
                "Placement proposal: {count} components (some still overlap or leave the board; check before accepting)",
                count = count
            )
        };
        self.proposal = Some(Proposal::new(&self.board, placed.set.clone(), 0));
        Some(placed)
    }

    /// The tool (command): place what is not placed, and accept it.
    pub(crate) fn place_rest(&mut self) -> Value {
        let Some(placed) = self.propose_placement() else {
            return json!({ "placed": 0, "stopped": self.status });
        };
        self.accept_proposal();
        json!({
            "placed": placed.set.len(),
            "overlapping_or_off_board": placed.troubled,
            "wire_length_estimate": format!("{:.2}", placed.wire_length.to_f64(Unit::Mm)),
            "still_unplaced": self.parts_to_place(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape};
    use copperweft_units::mm;

    fn mmv(v: &str) -> Nm {
        mm(v).expect("a length")
    }

    fn pt(x: &str, y: &str) -> Point {
        Point::new(mmv(x), mmv(y))
    }

    fn outline() -> Aabb {
        Aabb::from_corners(pt("-10", "-10"), pt("10", "10"))
    }

    /// A two-pad part whose pads are not symmetric about its origin, so that a
    /// wrong turn or a wrong mirror shows.
    fn lopsided() -> Footprint {
        let mut footprint = Footprint::new("LOPSIDED");
        for (name, x, y) in [("1", "-0.5", "0"), ("2", "1.5", "0.4")] {
            footprint.pads.push(Pad::smd(
                name,
                PadShape::Rect {
                    width: mmv("0.6"),
                    height: mmv("0.6"),
                },
                pt(x, y),
            ));
        }
        footprint
    }

    /// U1 sits on the board; R1 to R3 wait in a pile outside it, each tied to U1.
    fn waiting_parts() -> Board {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(outline()));
        let footprint = board.footprints.insert(lopsided());
        board
            .components
            .insert(Component::new("U1", footprint, pt("2", "3")));
        for name in ["R1", "R2", "R3"] {
            board
                .components
                .insert(Component::new(name, footprint, pt("30", "0")));
            board.netlist.add(Net::new(format!("N_{name}")).with_pins([
                NetPin::new(PinRef::new("U1", "1")),
                NetPin::new(PinRef::new(name, "1")),
            ]));
        }
        board
    }

    fn id_of(board: &Board, reference: &str) -> ComponentId {
        board
            .components
            .iter()
            .find(|(_, component)| component.reference == reference)
            .map(|(id, _)| *id)
            .expect("the component")
    }

    fn pad_box(board: &Board, reference: &str) -> Aabb {
        let component = board.components.get(id_of(board, reference)).expect("it");
        component.bounds_in_board(board.footprint_of(component).expect("footprint"))
    }

    /// The outline with the upper right quarter cut away: an L.
    fn ell() -> Contour {
        Contour::from_points([
            pt("-10", "-10"),
            pt("10", "-10"),
            pt("10", "0"),
            pt("0", "0"),
            pt("0", "10"),
            pt("-10", "10"),
        ])
    }

    /// What an outline cuts away from its bounding rectangle: nothing for a
    /// rectangle, the missing quarter for an L.
    #[test]
    fn the_part_cut_away_from_the_rectangle_is_found() {
        assert!(outside_outline(&Contour::from_aabb(outline()), outline()).is_empty());
        let cut = outside_outline(&ell(), outline());
        assert!(!cut.is_empty());
        let holds = |at: Point| cut.iter().any(|area| area.contains(at));
        assert!(holds(pt("5", "5")) && holds(pt("9.9", "0.5")) && holds(pt("0.5", "9.9")));
        assert!(!holds(pt("-5", "5")) && !holds(pt("5", "-5")) && !holds(pt("-5", "-5")));
        // Never more than the cells beside the edge beyond the quarter itself
        let limit = Aabb::from_corners(pt("-0.5", "-0.5"), pt("10", "10"));
        for area in &cut {
            assert!(
                limit.contains(area.min()) && limit.contains(area.max()),
                "{area:?}"
            );
        }
        assert!(cut.len() <= 3, "{} rectangles for one quarter", cut.len());
    }

    /// ★ On an L-shaped board the waiting components are put on the L, not in
    /// the quarter the outline cuts away.
    #[test]
    fn nothing_is_placed_where_the_outline_is_cut_away() {
        let mut board = waiting_parts();
        board.outline = vec![ell()];
        // U1 stands at (2,3), which the L cuts away; it is not asked to move
        board
            .components
            .get_mut(id_of(&board, "U1"))
            .expect("U1")
            .at = pt("-3", "-3");
        let movable: BTreeSet<ComponentId> = ["R1", "R2", "R3"]
            .iter()
            .map(|name| id_of(&board, name))
            .collect();
        let placed = propose_placement(&board, &movable, outline()).expect("a proposal");
        assert_eq!(placed.troubled, 0);
        copperweft_edit::apply(&mut board, &placed.set).expect("applied");
        let edge = ell();
        for name in ["R1", "R2", "R3"] {
            for corner in corners(pad_box(&board, name)) {
                assert!(
                    edge.contains_point(corner).is_inside_or_boundary(),
                    "{name} reaches {corner:?}, outside the outline"
                );
            }
        }
    }

    /// ★ **The placer and the placement check agree about a through-hole part**:
    /// on the face it is not mounted on, it takes up its pins and nothing else.
    /// A holder on the back whose pins stand in the four corners leaves the
    /// front free between them, and the waiting components are put there.
    #[test]
    fn the_far_face_of_a_through_hole_part_is_free_between_its_pins() {
        let mut board = waiting_parts();
        let mut holder = Footprint::new("HOLDER");
        for (name, x, y) in [
            ("1", "-9", "-9"),
            ("2", "9", "-9"),
            ("3", "9", "9"),
            ("4", "-9", "9"),
        ] {
            holder.pads.push(Pad::through_hole(
                name,
                PadShape::Rect {
                    width: mmv("1.6"),
                    height: mmv("1.6"),
                },
                pt(x, y),
                mmv("1"),
            ));
        }
        let holder = board.footprints.insert(holder);
        board
            .components
            .insert(Component::new("BT1", holder, pt("0", "0")).on_side(Side::Bottom));
        let movable: BTreeSet<ComponentId> = ["R1", "R2", "R3"]
            .iter()
            .map(|name| id_of(&board, name))
            .collect();
        let placed = propose_placement(&board, &movable, outline()).expect("a proposal");
        assert_eq!(placed.troubled, 0, "no room was found over the holder");
        copperweft_edit::apply(&mut board, &placed.set).expect("applied");
        let area = outline();
        for name in ["R1", "R2", "R3"] {
            let own = pad_box(&board, name);
            assert!(
                area.contains(own.min()) && area.contains(own.max()),
                "{name}"
            );
        }
        // The check says the same of the result
        let app = App::with(board, None, String::new());
        assert_eq!(
            app.placement_report()["overlapping"],
            serde_json::json!([]),
            "the check does not agree with the placer"
        );
    }

    /// ★ The waiting components come onto the board without overlapping, and
    /// the component already there does not move.
    #[test]
    fn waiting_parts_are_brought_onto_the_board() {
        let mut board = waiting_parts();
        let movable: BTreeSet<ComponentId> = ["R1", "R2", "R3"]
            .iter()
            .map(|name| id_of(&board, name))
            .collect();
        let placed = propose_placement(&board, &movable, outline()).expect("a proposal");
        assert_eq!(placed.troubled, 0);
        let set = placed.set;
        assert_eq!(set.len(), 3);
        assert_eq!(set.author, Author::AutoPlace);
        copperweft_edit::apply(&mut board, &set).expect("the machine may move them");

        let area = outline();
        let boxes: Vec<Aabb> = ["U1", "R1", "R2", "R3"]
            .iter()
            .map(|name| pad_box(&board, name))
            .collect();
        for bounds in &boxes {
            assert!(
                area.contains(bounds.min()) && area.contains(bounds.max()),
                "{bounds:?} is off the board"
            );
        }
        for (index, a) in boxes.iter().enumerate() {
            for b in &boxes[index + 1..] {
                assert!(!a.intersects(*b), "{a:?} overlaps {b:?}");
            }
        }
        let fixed = board.components.get(id_of(&board, "U1")).expect("U1");
        assert_eq!(fixed.at, pt("2", "3"));
    }

    /// ★ A component that is not in the set handed over is an obstacle, not a candidate.
    #[test]
    fn only_what_was_asked_for_moves() {
        let board = waiting_parts();
        let movable: BTreeSet<ComponentId> = [id_of(&board, "R2")].into_iter().collect();
        let set = propose_placement(&board, &movable, outline())
            .expect("a proposal")
            .set;
        let moved: Vec<ComponentId> = set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::MoveComponent { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(moved, vec![id_of(&board, "R2")]);
    }

    /// ★ A locked component stays where it is even when it is waiting outside.
    #[test]
    fn a_locked_part_is_left_alone() {
        let mut board = waiting_parts();
        let locked = id_of(&board, "R1");
        board
            .components
            .get_mut(locked)
            .expect("R1")
            .provenance
            .locked = true;
        let movable: BTreeSet<ComponentId> = ["R1", "R2", "R3"]
            .iter()
            .map(|name| id_of(&board, name))
            .collect();
        let set = propose_placement(&board, &movable, outline())
            .expect("a proposal")
            .set;
        assert!(
            !set.changes
                .iter()
                .any(|change| matches!(change, Change::MoveComponent { id, .. } if *id == locked)),
            "{set:?}"
        );
        assert!(propose_placement(&board, &[locked].into_iter().collect(), outline()).is_none());
    }

    /// ★ Whatever turn the placer answers with, on either side of the board,
    /// the pads end up where the placer put the pins.
    #[test]
    fn the_placers_turn_is_read_back_on_both_sides() {
        for side in [Side::Top, Side::Bottom] {
            for start in [Angle::ZERO, Angle::DEG_90] {
                let mut board = Board::new();
                let footprint = board.footprints.insert(lopsided());
                let mut component = Component::new("R1", footprint, pt("1", "2"));
                component.side = side;
                component.rotation = start;
                let id = board.components.insert(component);
                let component = board.components.get(id).expect("R1").clone();
                let footprint = board.footprint_of(&component).expect("footprint");
                let pads: Vec<Vec2> = footprint
                    .pads
                    .iter()
                    .map(|pad| {
                        let at = centre(pad.bounds_in_board(component.transform()));
                        Vec2::new(
                            Nm::new(at.x.as_nm() - component.at.x.as_nm()),
                            Nm::new(at.y.as_nm() - component.at.y.as_nm()),
                        )
                    })
                    .collect();
                let handed = Handed { id, pads };
                for orientation in Orientation::ALL {
                    let after = Placement::new(pt("-3", "4"), orientation, side);
                    let rotation = rotation_for(&board, &component, &handed, &after);
                    let mut moved = component.clone();
                    moved.at = after.at;
                    moved.rotation = rotation;
                    for (pad, offset) in footprint.pads.iter().zip(&handed.pads) {
                        let got = centre(pad.bounds_in_board(moved.transform()));
                        let wanted = after.pin_at(&Pin::new(super::handed(*offset, side), NO_NET));
                        assert!(
                            (got.x.as_nm() - wanted.x.as_nm()).abs() <= SAME_PLACE
                                && (got.y.as_nm() - wanted.y.as_nm()).abs() <= SAME_PLACE,
                            "{side:?} from {start:?} turned {orientation:?}: pad {} at {got:?}, wanted {wanted:?}",
                            pad.name
                        );
                    }
                }
            }
        }
    }

    /// ★ In the window: the proposal is held, accepting it places the parts,
    /// and one undo takes them back off the board.
    #[test]
    fn the_window_proposes_accepts_and_undoes() {
        let mut app = App::open(None, true);
        app.board = waiting_parts();
        assert_eq!(app.parts_to_place(), 3);
        app.propose_placement();
        let proposal = app.proposal.as_ref().expect(&app.status);
        assert_eq!(proposal.diff.moved_components, 3);
        assert_eq!(
            app.parts_to_place(),
            3,
            "a proposal is not in the board yet"
        );
        app.accept_proposal();
        assert_eq!(app.parts_to_place(), 0, "{}", app.status);
        app.propose_placement();
        assert!(app.proposal.is_none());
        assert_eq!(app.status, "Nothing to place");
        app.editor.undo(&mut app.board);
        assert_eq!(app.parts_to_place(), 3);
    }

    fn trial_board() -> App {
        let mut app = App::open(None, true);
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(outline()));
        let fp = board.footprints.insert(lopsided());
        board
            .components
            .insert(Component::new("U1", fp, pt("-6", "-5")));
        board
            .components
            .insert(Component::new("R1", fp, pt("6", "6")));
        board.netlist.add(Net::new("DATA").with_pins([
            NetPin::new(PinRef::new("U1", "2")),
            NetPin::new(PinRef::new("R1", "1")),
        ]));
        app.board = board;
        app
    }

    #[test]
    fn competing_placement_shortens_a_routed_connection() {
        let mut app = trial_board();
        let anchor = id_of(&app.board, "U1");
        let result = app.route_with_placement(1, &["R1"]).unwrap();
        assert_eq!(result["placement_trial_accepted"], true, "{result}");
        assert_eq!(result["moved"][0]["ref"], "R1");
        assert_eq!(app.board.components.get(anchor).unwrap().at, pt("-6", "-5"));
        assert_eq!(result["unrouted"], 0);
        assert_eq!(result["drc_errors"], 0);
    }

    #[test]
    fn adaptive_routing_respects_locks_and_existing_tracks() {
        let mut app = trial_board();
        let id = id_of(&app.board, "R1");
        app.board.components.get_mut(id).unwrap().provenance.locked = true;
        let before = app.board.clone();
        assert!(app.route_with_placement(1, &["R1"]).is_err());
        assert_eq!(app.board, before);
        app.board.components.get_mut(id).unwrap().provenance.locked = false;
        app.route_all(1, true);
        assert!(!app.board.tracks.is_empty());
        let before = app.board.clone();
        let report = app.route_with_placement(1, &["R1"]).unwrap();
        assert_eq!(report["moved"], json!([]));
        assert_eq!(app.board, before);
    }

    /// ★ The command does the same and accepts it, and says what it did.
    #[test]
    fn the_command_places_and_reports() {
        let mut app = App::open(None, true);
        app.board = waiting_parts();
        let reply = app.place_rest();
        assert_eq!(reply["placed"], 3, "{reply}");
        assert_eq!(reply["overlapping_or_off_board"], 0, "{reply}");
        assert_eq!(reply["still_unplaced"], 0, "{reply}");
        let again = app.place_rest();
        assert_eq!(again["placed"], 0, "{again}");
    }

    /// ★ Without an outline there is no board to place onto, and the window says so.
    #[test]
    fn no_outline_no_placement() {
        let mut app = App::open(None, true);
        app.board = waiting_parts();
        app.board.outline.clear();
        app.propose_placement();
        assert!(app.proposal.is_none());
        assert_eq!(app.status, "Draw the board outline first");
    }
}

/// On a board that is already full: a dozen components taken off the board come
/// back onto it, clear of everything that stayed.
#[cfg(test)]
mod on_a_dense_board {
    use super::*;

    #[test]
    fn parts_taken_off_a_full_board_are_put_back() {
        let mut app = crate::tests::dense_app();
        let area = app.board_box().expect("the outline");
        // Nothing overhangs the outline on this board. If something did (an edge
        // connector), it would count as not placed, and a person would lock it.
        let overhanging = app.unplaced_parts();
        assert!(overhanging.is_empty(), "{overhanging:?}");

        // Every fifth component is sent to wait far outside the outline.
        let away = Point::new(
            area.max().x + Nm::new(50_000_000),
            area.max().y + Nm::new(50_000_000),
        );
        let taken: Vec<ComponentId> = app
            .board
            .components
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !overhanging.contains(id))
            .step_by(5)
            .take(12)
            .collect();
        for id in &taken {
            app.board.components.get_mut(*id).expect("it").at = away;
        }
        assert_eq!(app.parts_to_place(), overhanging.len() + taken.len());

        let started = std::time::Instant::now();
        let placed = app.propose_placement().expect(&app.status);
        let took = started.elapsed();
        println!(
            "placed {} of {} components in {took:?}; {} in trouble; wire length estimate {:.1} mm",
            taken.len(),
            app.board.components.len(),
            placed.troubled,
            placed.wire_length.to_f64(Unit::Mm)
        );
        let proposal = app.proposal.as_ref().expect("a proposal");
        assert_eq!(proposal.diff.moved_components, taken.len());
        app.accept_proposal();
        assert_eq!(app.parts_to_place(), overhanging.len(), "{}", app.status);
        assert_eq!(placed.troubled, 0);
    }
}
