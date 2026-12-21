//! "What is under the cursor now?"
//!
//! # Why the actual copper decides
//!
//! Picking by bounding box **selects things that are not touched**, at the
//! corners of a round pad or beside a diagonal track. The person believes
//! they "clicked what they can see", so this is an error that bites on every
//! action. The DRC and the router both measure the actual copper; there is no
//! reason for selection alone to use rectangles.
//!
//! # What is picked when things overlap
//!
//! Thin things take priority. When a thin track sits on a wide zone, what the
//! person wants to grab is almost always the track. A zone is large, so
//! moving the cursor a little grabs it alone. **The harder one to grab takes
//! priority.**

use copperweft_edit::ObjectRef;
use copperweft_geom::{Containment, Point, Segment};
use copperweft_model::{Board, ComponentId, CopperLayer};
use copperweft_units::Nm;

/// What was hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub object: ObjectRef,
    /// When a component was hit, which pad. It becomes the start point of a track.
    pub pad: Option<PadRef>,
    /// **How hard it is to grab.** The smaller, the higher its priority.
    ///
    /// In practice it is "how thin the thing is": the width for a track, the
    /// diameter for a via, the short side for a pad, the maximum value for a zone.
    grip: Nm,
}

/// Which pad in the footprint, by position.
///
/// Pads have no ID of their own (they sit in an array in the footprint), so
/// "which pad was grabbed" is given by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PadRef {
    pub component: ComponentId,
    pub index: usize,
}

/// What to pick. Narrowing the layers keeps copper on the other side from being grabbed by mistake.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PickFilter {
    /// Empty means every layer.
    pub layers: Vec<CopperLayer>,
    /// Whether to pick components (pads).
    pub components: bool,
    pub tracks: bool,
    pub vias: bool,
    pub zones: bool,
}

impl PickFilter {
    /// Everything that has to do with copper.
    pub fn everything() -> Self {
        Self {
            layers: Vec::new(),
            components: true,
            tracks: true,
            vias: true,
            zones: true,
        }
    }

    pub fn on_layers(mut self, layers: impl IntoIterator<Item = CopperLayer>) -> Self {
        self.layers = layers.into_iter().collect();
        self
    }

    fn allows(&self, layer: CopperLayer) -> bool {
        self.layers.is_empty() || self.layers.contains(&layer)
    }

    fn allows_any(&self, layers: &[CopperLayer]) -> bool {
        self.layers.is_empty() || layers.iter().any(|layer| self.layers.contains(layer))
    }
}

/// The distance from the centre line of a polyline to a point.
fn distance_to_polyline(points: &[Point], at: Point) -> Option<Nm> {
    if points.len() < 2 {
        return points.first().map(|only| only.distance(at));
    }
    points
        .windows(2)
        .map(|pair| Segment::new(pair[0], pair[1]).distance_to_point(at))
        .min()
}

/// Returns what is under the cursor, easiest to grab first.
///
/// `tolerance` is a few screen pixels expressed as a length in the world.
/// **A thin track may be drawn narrower than 1 px**, so deciding by the
/// copper width alone would make it impossible to grab without zooming in.
pub fn pick(board: &Board, at: Point, tolerance: Nm, filter: &PickFilter) -> Vec<Hit> {
    let mut hits: Vec<Hit> = Vec::new();

    if filter.tracks {
        for (id, track) in board.tracks.iter() {
            if !filter.allows(track.layer) {
                continue;
            }
            let Some(distance) = distance_to_polyline(&track.points, at) else {
                continue;
            };
            if distance <= track.width / 2 + tolerance {
                hits.push(Hit {
                    object: ObjectRef::Track(*id),
                    pad: None,
                    grip: track.width,
                });
            }
        }
    }

    if filter.vias {
        for (id, via) in board.vias.iter() {
            // A via goes through layers, so pick it if any part of its span is visible
            if !filter.layers.is_empty()
                && !filter
                    .layers
                    .iter()
                    .any(|layer| *layer >= via.from.min(via.to) && *layer <= via.from.max(via.to))
            {
                continue;
            }
            if via.at.distance(at) <= via.diameter / 2 + tolerance {
                hits.push(Hit {
                    object: ObjectRef::Via(*id),
                    pad: None,
                    grip: via.diameter,
                });
            }
        }
    }

    if filter.components {
        for (id, component) in board.components.iter() {
            let Some(footprint) = board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            for (index, pad) in footprint.pads.iter().enumerate() {
                let outline = pad.outline_in_board(placement, tolerance.max(Nm::new(1_000)));
                // Inside the copper, or within the tolerance of its edge.
                // The distance to the edge is the minimum distance to the sides (not measured on the bounding box).
                let inside = outline.contains_point(at) != Containment::Outside;
                let near_edge = outline
                    .edges()
                    .map(|edge| edge.distance_to_point(at))
                    .min()
                    .is_some_and(|distance| distance <= tolerance);
                if !inside && !near_edge {
                    continue;
                }
                let bounds = pad.bounds_in_board(placement);
                hits.push(Hit {
                    object: ObjectRef::Component(*id),
                    pad: Some(PadRef {
                        component: *id,
                        index,
                    }),
                    grip: bounds.width().min(bounds.height()),
                });
            }
        }
    }

    // Even when the pads are missed, **the component can be grabbed on its body**.
    //
    // On a two-pin part such as an 0603, the gap between the pads is in the
    // middle of the component. If pressing there does nothing, the person
    // takes it as "cannot be grabbed". The courtyard (the area the component
    // occupies) is the last catch-all.
    if filter.components {
        for (id, component) in board.components.iter() {
            let object = ObjectRef::Component(*id);
            if hits.iter().any(|hit| hit.object == object) {
                continue;
            }
            let Some(footprint) = board.footprints.get(component.footprint) else {
                continue;
            };
            // **Without a courtyard, the box around the pads catches it.**
            // A component built from dimensions may have no courtyard, and
            // although its frame was drawn on the screen, pressing inside it
            // did not grab the component.
            let bounds = match component.courtyard_in_board(footprint) {
                Some(courtyard) => {
                    if courtyard.contains_point(at) == Containment::Outside {
                        continue;
                    }
                    courtyard.aabb()
                }
                None => {
                    let bounds = component.bounds_in_board(footprint);
                    if bounds == copperweft_geom::Aabb::EMPTY || !bounds.contains(at) {
                        continue;
                    }
                    bounds
                }
            };
            hits.push(Hit {
                object,
                pad: None,
                // **Treated as the hardest to grab.** Yields to the tracks and pads on top of it.
                grip: bounds.width().max(bounds.height()),
            });
        }
    }

    if filter.zones {
        for (id, zone) in board.zones.iter() {
            if !filter.allows_any(&zone.layers) {
                continue;
            }
            if zone.outline.contains_point(at) == Containment::Outside
                || zone
                    .holes
                    .iter()
                    .any(|h| h.contains_point(at) == Containment::Inside)
            {
                continue;
            }
            hits.push(Hit {
                object: ObjectRef::Zone(*id),
                pad: None,
                // A zone is treated as the hardest to grab. Yields to the tracks on top of it.
                grip: Nm::new(i64::MAX),
            });
        }
    }

    // Thin things first. Ties go in ID order, so that **the same input gives the same answer**.
    hits.sort_by_key(|hit| (hit.grip, hit.object));
    hits
}

/// The one the person most likely wants to grab.
pub fn pick_one(board: &Board, at: Point, tolerance: Nm, filter: &PickFilter) -> Option<Hit> {
    pick(board, at, tolerance, filter).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::Contour;
    use copperweft_model::{Footprint, Pad, PadShape, Track, Via, Zone};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    const L1: CopperLayer = CopperLayer(0);
    const L4: CopperLayer = CopperLayer(3);

    fn board_with_a_track() -> (Board, ObjectRef) {
        let mut board = Board::new();
        let id = board.tracks.insert(Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        (board, ObjectRef::Track(id))
    }

    #[test]
    fn a_click_on_the_copper_hits_the_track() {
        let (board, track) = board_with_a_track();
        let hit = pick_one(&board, p("5", "0.05"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(hit.map(|hit| hit.object), Some(track));
    }

    /// **Outside the copper is a miss.** With a tolerance of 0, up to half the width.
    #[test]
    fn a_click_beside_the_copper_misses() {
        let (board, _) = board_with_a_track();
        let hit = pick_one(&board, p("5", "0.2"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(hit, None);
    }

    /// A thin track is drawn narrower than 1 px. **Without a tolerance it cannot be grabbed without zooming in.**
    #[test]
    fn tolerance_makes_thin_copper_grabbable() {
        let (board, track) = board_with_a_track();
        let far = p("5", "0.5");
        assert_eq!(
            pick_one(&board, far, Nm::ZERO, &PickFilter::everything()),
            None
        );
        let hit = pick_one(&board, far, mm("0.5").unwrap(), &PickFilter::everything());
        assert_eq!(hit.map(|hit| hit.object), Some(track));
    }

    #[test]
    fn the_end_of_a_track_is_grabbable() {
        let (board, track) = board_with_a_track();
        let hit = pick_one(&board, p("10", "0"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(hit.map(|hit| hit.object), Some(track));
    }

    #[test]
    fn a_bend_is_hit_on_both_arms() {
        let mut board = Board::new();
        let id = board.tracks.insert(Track::new(
            vec![p("0", "0"), p("5", "0"), p("5", "5")],
            mm("0.2").unwrap(),
            L1,
        ));
        for at in [p("2", "0"), p("5", "3")] {
            let hit = pick_one(&board, at, Nm::ZERO, &PickFilter::everything());
            assert_eq!(
                hit.map(|hit| hit.object),
                Some(ObjectRef::Track(id)),
                "no hit at {at}"
            );
        }
    }

    #[test]
    fn a_layer_filter_ignores_the_other_side() {
        let (board, track) = board_with_a_track();
        let on_top = pick_one(
            &board,
            p("5", "0"),
            Nm::ZERO,
            &PickFilter::everything().on_layers([L1]),
        );
        assert_eq!(on_top.map(|hit| hit.object), Some(track));
        let on_bottom = pick_one(
            &board,
            p("5", "0"),
            Nm::ZERO,
            &PickFilter::everything().on_layers([L4]),
        );
        assert_eq!(
            on_bottom, None,
            "a track on the front was picked on the back layer"
        );
    }

    #[test]
    fn a_via_is_hit_inside_its_land() {
        let mut board = Board::new();
        let id = board.vias.insert(Via::new(
            p("3", "3"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            L1,
            L4,
        ));
        let inside = pick_one(&board, p("3.2", "3"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(inside.map(|hit| hit.object), Some(ObjectRef::Via(id)));
        let outside = pick_one(&board, p("3.4", "3"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(outside, None);
    }

    /// A via goes through layers. **It can be grabbed whichever layer is being viewed.**
    #[test]
    fn a_via_is_reachable_from_any_layer_it_spans() {
        let mut board = Board::new();
        board.vias.insert(Via::new(
            p("0", "0"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            L1,
            L4,
        ));
        for layer in [L1, CopperLayer(1), CopperLayer(2), L4] {
            let hit = pick_one(
                &board,
                p("0", "0"),
                Nm::ZERO,
                &PickFilter::everything().on_layers([layer]),
            );
            assert!(
                hit.is_some(),
                "the via cannot be grabbed from layer {layer:?}"
            );
        }
    }

    fn board_with_a_part() -> (Board, ComponentId) {
        let mut board = Board::new();
        let mut footprint = Footprint::new("R0402");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.5").unwrap(),
                height: mm("0.6").unwrap(),
            },
            p("-0.47", "0"),
        ));
        footprint.pads.push(Pad::smd(
            "2",
            PadShape::Rect {
                width: mm("0.5").unwrap(),
                height: mm("0.6").unwrap(),
            },
            p("0.47", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        let id = board
            .components
            .insert(copperweft_model::Component::new("R1", fp, p("10", "10")));
        (board, id)
    }

    #[test]
    fn a_click_on_a_pad_says_which_pad() {
        let (board, part) = board_with_a_part();
        let hit = pick_one(
            &board,
            p("10.47", "10"),
            Nm::ZERO,
            &PickFilter::everything(),
        )
        .expect("a hit");
        assert_eq!(hit.object, ObjectRef::Component(part));
        assert_eq!(
            hit.pad,
            Some(PadRef {
                component: part,
                index: 1
            }),
            "should be pad number 2"
        );
    }

    /// **Pressing between the pads (on the body) picks the component. But it points at no pad.**
    ///
    /// The component's frame is drawn on the screen, so pressing inside the
    /// frame and getting nothing would look like "cannot be grabbed". A
    /// component without a courtyard is picked on its body the same way as
    /// one with a courtyard.
    #[test]
    fn the_gap_between_pads_picks_the_part_but_no_pad() {
        let (board, part) = board_with_a_part();
        let hit = pick_one(&board, p("10", "10"), Nm::ZERO, &PickFilter::everything())
            .expect("the component is not picked on its body");
        assert_eq!(hit.object, ObjectRef::Component(part));
        assert_eq!(hit.pad, None, "points at a pad although this is the gap");
        // Nothing is picked outside the frame.
        let outside = pick_one(&board, p("10", "12"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(outside, None, "picked outside the component");
    }

    /// **Thin things take priority.** If a track on a zone cannot be grabbed, editing is impossible.
    #[test]
    fn a_track_wins_over_the_zone_underneath_it() {
        let mut board = Board::new();
        let track = board.tracks.insert(Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        board.zones.insert(Zone::new(
            Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                p("-5", "-5"),
                p("15", "5"),
            )),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        ));
        let hits = pick(&board, p("5", "0"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(hits.len(), 2, "both should be hit");
        assert_eq!(
            hits[0].object,
            ObjectRef::Track(track),
            "the track is not first"
        );
    }

    /// The same input gives the same answer. How ties are handled in the sort.
    #[test]
    fn picking_is_deterministic() {
        let mut board = Board::new();
        for _ in 0..5 {
            board.tracks.insert(Track::segment(
                p("0", "0"),
                p("10", "0"),
                mm("0.2").unwrap(),
                L1,
            ));
        }
        let once = pick(&board, p("5", "0"), Nm::ZERO, &PickFilter::everything());
        let twice = pick(&board, p("5", "0"), Nm::ZERO, &PickFilter::everything());
        assert_eq!(once, twice);
    }

    #[test]
    fn nothing_is_picked_on_empty_space() {
        let (board, _) = board_with_a_track();
        assert!(pick(&board, p("50", "50"), Nm::ZERO, &PickFilter::everything()).is_empty());
    }

    #[test]
    fn a_filter_can_exclude_a_kind() {
        let (board, _) = board_with_a_track();
        let filter = PickFilter {
            tracks: false,
            ..PickFilter::everything()
        };
        assert!(pick(&board, p("5", "0"), Nm::ZERO, &filter).is_empty());
    }
}
