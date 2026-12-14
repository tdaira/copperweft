//! Polygon boolean operations and offsetting.
//!
//! A thin wrapper around the pure Rust port (`clipper2-rust`, BSL-1.0) of [Clipper2](https://www.angusj.com/clipper2/).
//! Clipper2's coordinates are `i64`, so they correspond directly to [`Nm`] and conversion introduces no error.
//!
//! # Uses in a PCB
//!
//! | Operation | Use |
//! |------|------|
//! | [`difference`] | Zone fill: subtract pads, keepouts and clearance from the outer contour |
//! | [`union`] | Merging several zone regions, combining clearance regions |
//! | [`intersection`] | Autorouting restricted to a region, the valid region of each layer |
//! | [`offset`] | Clearance inflation, shrinking a zone, thermal relief |
//! | [`stroke_open`] | Track centre line → copper polygon (capsule shape) |
//!
//! # Restoring the hierarchy of the output
//!
//! Clipper2 returns a flat list of paths, so the parent-child relation between outer contours and holes is assembled on this side.
//! The test uses this crate's exact predicate ([`Contour::contains_point`]),
//! so no mix-up caused by floating point can happen.

use clipper2_rust as c2;
use copperweft_units::Nm;

use crate::contour::{Containment, Contour, Polygon};
use crate::point::{Aabb, Point};
use crate::segment::Segment;

/// The fill rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    /// Alternating. Lets a self-intersecting contour express a "hole" in the plain way.
    EvenOdd,
    /// Fill when the winding number is not 0. The default for input whose directions are consistent.
    #[default]
    NonZero,
    Positive,
    Negative,
}

impl From<FillRule> for c2::FillRule {
    fn from(v: FillRule) -> Self {
        match v {
            FillRule::EvenOdd => c2::FillRule::EvenOdd,
            FillRule::NonZero => c2::FillRule::NonZero,
            FillRule::Positive => c2::FillRule::Positive,
            FillRule::Negative => c2::FillRule::Negative,
        }
    }
}

/// How corners are handled when offsetting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JoinStyle {
    /// Sharp corners. Acute angles beyond `limit` are chamfered. Suits the outer contour of a zone.
    Miter {
        limit: f64,
    },
    /// Rounded corners. `tolerance` is the maximum deviation of the arc.
    /// **Clearance inflation uses this** (the distance from the actual copper is constant in every direction).
    Round {
        tolerance: Nm,
    },
    /// Corners cut off with a straight line.
    Square,
    Bevel,
}

impl JoinStyle {
    /// The default for clearance inflation. Keeps the arc deviation within 1 µm.
    pub const CLEARANCE: Self = Self::Round {
        tolerance: Nm::new(1_000),
    };

    /// The default for the outer contour of a zone.
    pub const POUR: Self = Self::Miter { limit: 2.0 };

    fn to_c2(self) -> (c2::JoinType, f64, f64) {
        match self {
            JoinStyle::Miter { limit } => (c2::JoinType::Miter, limit, 0.0),
            JoinStyle::Round { tolerance } =>
            {
                #[allow(clippy::cast_precision_loss)]
                (c2::JoinType::Round, 2.0, tolerance.as_nm() as f64)
            }
            JoinStyle::Square => (c2::JoinType::Square, 2.0, 0.0),
            JoinStyle::Bevel => (c2::JoinType::Bevel, 2.0, 0.0),
        }
    }
}

/// How the ends of an open path are handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapStyle {
    /// Closed with a semicircle. **The default for tracks** (matches Gerber's circular aperture).
    Round,
    /// Cut square at the endpoint.
    Butt,
    /// A square that extends half the width past the endpoint.
    Square,
}

impl CapStyle {
    const fn to_c2(self) -> c2::EndType {
        match self {
            CapStyle::Round => c2::EndType::Round,
            CapStyle::Butt => c2::EndType::Butt,
            CapStyle::Square => c2::EndType::Square,
        }
    }
}

fn contour_to_path(c: &Contour) -> c2::Path64 {
    c.points()
        .iter()
        .map(|p| c2::Point64::new(p.x.as_nm(), p.y.as_nm()))
        .collect()
}

fn path_to_contour(path: &c2::Path64) -> Contour {
    Contour::from_points(path.iter().map(|p| Point::from_nm(p.x, p.y)))
}

fn polygons_to_paths(polys: &[Polygon]) -> c2::Paths64 {
    let mut paths = c2::Paths64::new();
    for poly in polys {
        paths.push(contour_to_path(poly.outer()));
        for hole in poly.holes() {
            paths.push(contour_to_path(hole));
        }
    }
    paths
}

/// Restores the parent-child relation between outer contours and holes from the flat list of paths that Clipper2 returns.
///
/// A path with positive area is an outer contour; negative is a hole. Each hole belongs to **the smallest outer contour that contains it**.
/// With this rule, an "island inside a hole" is also correctly separated as its own polygon.
fn assemble(paths: &c2::Paths64) -> Vec<Polygon> {
    let mut outers: Vec<(Contour, i128)> = Vec::new();
    let mut holes: Vec<Contour> = Vec::new();

    for path in paths {
        let contour = path_to_contour(path);
        if !contour.is_valid() {
            continue; // discard debris that has no area
        }
        let area = contour.signed_area_2x();
        if area > 0 {
            outers.push((contour, area));
        } else if area < 0 {
            holes.push(contour);
        }
    }

    let mut result: Vec<Polygon> = outers
        .iter()
        .map(|(c, _)| Polygon::new(c.clone()))
        .collect();

    for hole in holes {
        if let Some(idx) = parent_of(&hole, &outers) {
            result[idx].add_hole(hole);
        }
        // A hole with no outer contour containing it has no meaning as the result of an operation, so discard it.
    }

    result
}

/// Finds the smallest outer contour that contains the hole.
///
/// **The test uses a vertex of the hole, not a point in its interior.**
/// A point in the interior of the hole can also be inside an "island inside the hole", so testing with an interior point
/// mistakes the island for the parent (this really happens with the arrangement outer contour ⊃ hole ⊃ island).
/// A vertex of the hole is on the boundary of the void, and the parent outer contour always contains it,
/// whereas an island inside the hole does not.
fn parent_of(hole: &Contour, outers: &[(Contour, i128)]) -> Option<usize> {
    let probe = *hole.points().first()?;
    // Prefer an outer contour that contains it strictly inside; when none is found, allow boundary contact too
    // (the case where the hole touches its parent's outer contour). On a tie, the one with the smaller area is the parent.
    let mut strict: Option<(usize, i128)> = None;
    let mut touching: Option<(usize, i128)> = None;

    for (idx, (outer, area)) in outers.iter().enumerate() {
        let slot = match outer.contains_point(probe) {
            Containment::Inside => &mut strict,
            Containment::Boundary => &mut touching,
            Containment::Outside => continue,
        };
        if slot.is_none_or(|(_, best)| *area < best) {
            *slot = Some((idx, *area));
        }
    }

    strict.or(touching).map(|(idx, _)| idx)
}

fn boolean(
    op: c2::ClipType,
    subjects: &[Polygon],
    clips: &[Polygon],
    fill: FillRule,
) -> Vec<Polygon> {
    let s = polygons_to_paths(subjects);
    let c = polygons_to_paths(clips);
    assemble(&c2::boolean_op_64(op, fill.into(), &s, &c))
}

/// Union. `subjects ∪ clips`.
pub fn union(subjects: &[Polygon], clips: &[Polygon]) -> Vec<Polygon> {
    boolean(c2::ClipType::Union, subjects, clips, FillRule::NonZero)
}

/// The union of all the given polygons. Can also be used to resolve overlaps and normalise.
pub fn union_all(polys: &[Polygon]) -> Vec<Polygon> {
    assemble(&c2::union_subjects_64(
        &polygons_to_paths(polys),
        c2::FillRule::NonZero,
    ))
}

/// Intersection. `subjects ∩ clips`.
pub fn intersection(subjects: &[Polygon], clips: &[Polygon]) -> Vec<Polygon> {
    boolean(
        c2::ClipType::Intersection,
        subjects,
        clips,
        FillRule::NonZero,
    )
}

/// Difference. `subjects − clips`. **The core of zone fill.**
pub fn difference(subjects: &[Polygon], clips: &[Polygon]) -> Vec<Polygon> {
    boolean(c2::ClipType::Difference, subjects, clips, FillRule::NonZero)
}

/// Exclusive or.
pub fn xor(subjects: &[Polygon], clips: &[Polygon]) -> Vec<Polygon> {
    boolean(c2::ClipType::Xor, subjects, clips, FillRule::NonZero)
}

/// Inflates a polygon by `delta` (deflates it when negative).
///
/// Use [`JoinStyle::CLEARANCE`] to generate clearance regions.
/// Rounding the corners makes the distance from the copper constant in every direction.
pub fn offset(polys: &[Polygon], delta: Nm, join: JoinStyle) -> Vec<Polygon> {
    if delta.is_zero() {
        return polys.to_vec();
    }
    let (jt, miter_limit, arc_tolerance) = join.to_c2();
    #[allow(clippy::cast_precision_loss)]
    let d = delta.as_nm() as f64;
    let inflated = c2::inflate_paths_64(
        &polygons_to_paths(polys),
        d,
        jt,
        c2::EndType::Polygon,
        miter_limit,
        arc_tolerance,
    );
    assemble(&inflated)
}

/// Gives an open polyline a width and turns it into a copper polygon.
///
/// The operation that gets the actual copper shape from a track (centre line + track width).
/// Used for Gerber region output, the clearance computation of zone fill, and area evaluation in DRC.
pub fn stroke_open(polyline: &[Point], width: Nm, cap: CapStyle) -> Vec<Polygon> {
    if polyline.len() < 2 || width.is_zero() {
        return Vec::new();
    }
    let path: c2::Path64 = polyline
        .iter()
        .map(|p| c2::Point64::new(p.x.as_nm(), p.y.as_nm()))
        .collect();
    let (jt, miter_limit, arc_tolerance) = JoinStyle::CLEARANCE.to_c2();
    #[allow(clippy::cast_precision_loss)]
    let half = (width.as_nm() as f64) / 2.0;
    assemble(&c2::inflate_paths_64(
        &vec![path],
        half,
        jt,
        cap.to_c2(),
        miter_limit,
        arc_tolerance,
    ))
}

/// Turns one segment into a copper polygon.
pub fn stroke_segment(seg: Segment, width: Nm, cap: CapStyle) -> Vec<Polygon> {
    stroke_open(&[seg.start, seg.end], width, cap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::point::Aabb;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn rect(x0: &str, y0: &str, x1: &str, y1: &str) -> Polygon {
        Polygon::new(Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1))))
    }

    /// Area in mm² (an approximation for comparison). At board scale f64 represents it well enough.
    fn area_mm2(polys: &[Polygon]) -> f64 {
        polys.iter().map(poly_area_mm2).sum()
    }

    fn poly_area_mm2(poly: &Polygon) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        {
            poly.area_2x() as f64 / 2.0 / 1e12
        }
    }

    #[test]
    fn union_of_overlapping_rectangles() {
        let a = rect("0", "0", "10", "10");
        let b = rect("5", "5", "15", "15");
        let out = union(&[a], &[b]);
        assert_eq!(out.len(), 1);
        // 100 + 100 - 25 = 175
        assert!((area_mm2(&out) - 175.0).abs() < 1e-6);
        assert!(out[0].holes().is_empty());
    }

    #[test]
    fn union_of_disjoint_rectangles_stays_separate() {
        let out = union(&[rect("0", "0", "1", "1")], &[rect("5", "5", "6", "6")]);
        assert_eq!(out.len(), 2);
        assert!((area_mm2(&out) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn intersection_of_overlapping_rectangles() {
        let out = intersection(&[rect("0", "0", "10", "10")], &[rect("5", "5", "15", "15")]);
        assert_eq!(out.len(), 1);
        assert!((area_mm2(&out) - 25.0).abs() < 1e-6);
        assert_eq!(
            out[0].aabb(),
            Aabb::from_corners(p("5", "5"), p("10", "10"))
        );
    }

    #[test]
    fn difference_creates_a_hole_when_fully_enclosed() {
        // The basic form of zone fill: cut an inner rectangle out of the outer contour
        let out = difference(&[rect("0", "0", "10", "10")], &[rect("4", "4", "6", "6")]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].holes().len(), 1, "the inner cut-out becomes a hole");
        assert!((area_mm2(&out) - 96.0).abs() < 1e-6);
        // Inside the hole is judged as outside
        assert_eq!(out[0].contains_point(p("5", "5")), Containment::Outside);
        assert_eq!(out[0].contains_point(p("1", "1")), Containment::Inside);
    }

    #[test]
    fn difference_can_split_a_polygon_in_two() {
        // Cut in two with a strip. A case that informs island handling.
        let out = difference(&[rect("0", "0", "10", "10")], &[rect("4", "-1", "6", "11")]);
        assert_eq!(out.len(), 2, "the zone is split into 2");
        assert!((area_mm2(&out) - 80.0).abs() < 1e-6);
    }

    #[test]
    fn island_inside_a_hole_becomes_its_own_polygon() {
        // Outer contour → a large cut-out → an island inside it. Checks that the hierarchy is restored correctly.
        let outer = rect("0", "0", "20", "20");
        let big_hole = rect("5", "5", "15", "15");
        let ring = difference(&[outer], &[big_hole]);
        let island = rect("8", "8", "12", "12");
        let out = union(&ring, &[island]);

        assert_eq!(out.len(), 2, "2 polygons: the ring itself and the island");

        // The hole's parent is the 20x20 outer contour, not the island inside the hole.
        // Looking for the parent with "a point in the interior" of the hole mistakes the island for the parent (a bug we actually hit).
        let ring_poly = out
            .iter()
            .find(|poly| poly.aabb() == Aabb::from_corners(p("0", "0"), p("20", "20")))
            .expect("the 20x20 outer contour");
        assert_eq!(ring_poly.holes().len(), 1, "the hole attaches to the ring");
        assert!((poly_area_mm2(ring_poly) - 300.0).abs() < 1e-6);

        let island_poly = out
            .iter()
            .find(|poly| poly.aabb() == Aabb::from_corners(p("8", "8"), p("12", "12")))
            .expect("the island");
        assert!(island_poly.holes().is_empty(), "the island has no hole");
        assert!((poly_area_mm2(island_poly) - 16.0).abs() < 1e-6);

        // The total copper area is ring(400-100=300) + island(16) = 316
        assert!((area_mm2(&out) - 316.0).abs() < 1e-6);
    }

    #[test]
    fn deeply_nested_hierarchy_attaches_holes_to_the_innermost_parent() {
        // Four levels: outer contour ⊃ hole ⊃ island ⊃ hole 2. Does each hole attach to the right parent?
        let ring = difference(&[rect("0", "0", "40", "40")], &[rect("5", "5", "35", "35")]);
        let island_with_hole = difference(
            &[rect("10", "10", "30", "30")],
            &[rect("15", "15", "25", "25")],
        );
        let out = union(&ring, &island_with_hole);

        assert_eq!(out.len(), 2);
        let outer = out
            .iter()
            .find(|poly| poly.aabb() == Aabb::from_corners(p("0", "0"), p("40", "40")))
            .expect("the outermost contour");
        assert_eq!(outer.holes().len(), 1);
        assert_eq!(
            outer.holes()[0].aabb(),
            Aabb::from_corners(p("5", "5"), p("35", "35")),
            "the hole that attaches to the outermost contour is 5..35"
        );

        let island = out
            .iter()
            .find(|poly| poly.aabb() == Aabb::from_corners(p("10", "10"), p("30", "30")))
            .expect("the island");
        assert_eq!(island.holes().len(), 1);
        assert_eq!(
            island.holes()[0].aabb(),
            Aabb::from_corners(p("15", "15"), p("25", "25")),
            "the hole that attaches to the island is 15..25"
        );

        // (1600-900) + (400-100) = 1000
        assert!((area_mm2(&out) - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn xor_removes_the_overlap() {
        let out = xor(&[rect("0", "0", "10", "10")], &[rect("5", "5", "15", "15")]);
        // 175 - 25 = 150
        assert!((area_mm2(&out) - 150.0).abs() < 1e-6);
    }

    #[test]
    fn offset_outward_grows_the_shape() {
        let out = offset(
            &[rect("0", "0", "10", "10")],
            mm("1").unwrap(),
            JoinStyle::POUR,
        );
        assert_eq!(out.len(), 1);
        // It is Miter, so the corners are sharp and the result is a 12x12 square
        assert_eq!(
            out[0].aabb(),
            Aabb::from_corners(p("-1", "-1"), p("11", "11"))
        );
        assert!((area_mm2(&out) - 144.0).abs() < 1e-6);
    }

    #[test]
    fn offset_inward_shrinks_and_can_vanish() {
        let r = rect("0", "0", "10", "10");
        let shrunk = offset(std::slice::from_ref(&r), -mm("1").unwrap(), JoinStyle::POUR);
        assert_eq!(
            shrunk[0].aabb(),
            Aabb::from_corners(p("1", "1"), p("9", "9"))
        );
        // Shrinking by more than half makes it vanish (the basis of the minimum-width check for zones)
        let gone = offset(&[r], -mm("6").unwrap(), JoinStyle::POUR);
        assert!(gone.is_empty(), "a zone shrunk too far vanishes");
    }

    #[test]
    fn round_offset_approximates_a_circle_at_corners() {
        // Clearance inflation has round corners. The area falls between Miter (144) and the square (100),
        // and should approach 100 + 4*10*1 + π*1² = 143.14.
        let out = offset(
            &[rect("0", "0", "10", "10")],
            mm("1").unwrap(),
            JoinStyle::CLEARANCE,
        );
        let a = area_mm2(&out);
        let expected = 100.0 + 40.0 + core::f64::consts::PI;
        assert!(
            (a - expected).abs() < 0.05,
            "area {a} is not close to {expected}"
        );
    }

    #[test]
    fn zero_offset_is_identity() {
        let r = rect("0", "0", "10", "10");
        let out = offset(std::slice::from_ref(&r), Nm::ZERO, JoinStyle::POUR);
        assert_eq!(out, vec![r]);
    }

    #[test]
    fn stroke_of_a_segment_is_a_capsule() {
        // A track of length 10mm and width 0.15mm. The area is 10*0.15 + π*(0.075)².
        let seg = Segment::new(p("0", "0"), p("10", "0"));
        let out = stroke_segment(seg, mm("0.15").unwrap(), CapStyle::Round);
        assert_eq!(out.len(), 1);
        let a = area_mm2(&out);
        let expected = 10.0 * 0.15 + core::f64::consts::PI * 0.075 * 0.075;
        assert!((a - expected).abs() < 0.001, "area {a} vs {expected}");
        // The spread across the width is ±0.075mm
        assert_eq!(out[0].aabb().height(), mm("0.15").unwrap());
    }

    #[test]
    fn butt_cap_does_not_extend_past_the_endpoints() {
        let seg = Segment::new(p("0", "0"), p("10", "0"));
        let out = stroke_segment(seg, mm("0.15").unwrap(), CapStyle::Butt);
        assert_eq!(out[0].aabb().width(), mm("10").unwrap());

        // Round extends by a semicircle. But the arc is a polygon approximation, so
        // the outermost point comes arc_tolerance inside the true circle.
        let round = stroke_segment(seg, mm("0.15").unwrap(), CapStyle::Round);
        let ideal = mm("10.15").unwrap();
        let tolerance = Nm::new(1_000); // the arc tolerance of JoinStyle::CLEARANCE
        let actual = round[0].aabb().width();
        assert!(
            actual <= ideal,
            "the approximation does not exceed the true circle: {actual} vs {ideal}"
        );
        assert!(
            ideal - actual <= tolerance,
            "the approximation error {} exceeded the tolerance {tolerance}",
            ideal - actual
        );
    }

    #[test]
    fn stroke_of_a_polyline_joins_corners() {
        let out = stroke_open(
            &[p("0", "0"), p("10", "0"), p("10", "10")],
            mm("0.2").unwrap(),
            CapStyle::Round,
        );
        assert_eq!(out.len(), 1, "the L shape is one connected piece of copper");
        assert!(out[0].holes().is_empty());
    }

    #[test]
    fn degenerate_stroke_inputs_produce_nothing() {
        assert!(stroke_open(&[p("0", "0")], mm("0.15").unwrap(), CapStyle::Round).is_empty());
        assert!(stroke_open(&[], mm("0.15").unwrap(), CapStyle::Round).is_empty());
        assert!(stroke_open(&[p("0", "0"), p("1", "0")], Nm::ZERO, CapStyle::Round).is_empty());
    }

    #[test]
    fn zone_fill_pipeline_produces_expected_clearances() {
        // Run the real zone fill procedure in its smallest form:
        //   1. Prepare the outer contour of the zone
        //   2. Turn another net's track into a copper polygon
        //   3. Inflate it by the clearance
        //   4. Subtract it from the outer contour
        let pour = rect("0", "0", "20", "20");
        let track = stroke_segment(
            Segment::new(p("5", "10"), p("15", "10")),
            mm("0.15").unwrap(),
            CapStyle::Round,
        );
        let clearance = offset(&track, mm("0.13").unwrap(), JoinStyle::CLEARANCE);
        let filled = difference(&[pour], &clearance);

        assert_eq!(
            filled.len(),
            1,
            "the track does not go all the way through, so the zone is 1 piece"
        );
        assert_eq!(
            filled[0].holes().len(),
            1,
            "the area around the track is cut out as a hole"
        );

        // The track centre is cut out
        assert_eq!(
            filled[0].contains_point(p("10", "10")),
            Containment::Outside
        );
        // Copper remains outside the clearance boundary.
        // The cut-out half-width is half the track width (0.075) + clearance (0.13) = 0.205mm
        assert_eq!(
            filled[0].contains_point(p("10", "10.3")),
            Containment::Inside
        );
        assert_eq!(
            filled[0].contains_point(p("10", "10.1")),
            Containment::Outside
        );
    }

    #[test]
    fn empty_inputs_are_handled() {
        assert!(union(&[], &[]).is_empty());
        assert!(difference(&[], &[rect("0", "0", "1", "1")]).is_empty());
        assert!(intersection(&[rect("0", "0", "1", "1")], &[]).is_empty());
        assert!(offset(&[], mm("1").unwrap(), JoinStyle::POUR).is_empty());
        let same = difference(&[rect("0", "0", "1", "1")], &[]);
        assert_eq!(same.len(), 1);
    }

    #[test]
    fn union_all_normalises_self_overlap() {
        let parts = [
            rect("0", "0", "10", "10"),
            rect("5", "5", "15", "15"),
            rect("12", "12", "20", "20"),
        ];
        let out = union_all(&parts);
        assert_eq!(out.len(), 1, "they chain together, so 1 piece");
        // 100 + 100 - 25 + 64 - 9 = 230
        assert!((area_mm2(&out) - 230.0).abs() < 1e-6);
    }

    #[test]
    fn results_keep_canonical_winding() {
        let out = difference(&[rect("0", "0", "10", "10")], &[rect("4", "4", "6", "6")]);
        assert!(
            out[0].outer().is_ccw(),
            "the outer contour is counter-clockwise"
        );
        assert!(!out[0].holes()[0].is_ccw(), "the hole is clockwise");
    }

    #[test]
    fn coordinates_survive_the_round_trip_exactly() {
        // Clipper2 is i64, so coordinates are preserved to the nanometre through the operation.
        let odd = Polygon::new(Contour::from_points([
            Point::from_nm(1, 2),
            Point::from_nm(10_000_001, 3),
            Point::from_nm(10_000_001, 7_000_009),
            Point::from_nm(1, 7_000_009),
        ]));
        let out = union_all(std::slice::from_ref(&odd));
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].aabb(),
            odd.aabb(),
            "the boundary does not move by even 1nm"
        );
    }
}

/// Whether two polygons touch (boundary contact counts).
///
/// # Why this cannot be decided by "distance 0"
///
/// The clearance check is "distance < required value", so with a required value of 0 it is always false.
/// Seeing "touching = the same copper" needs a dedicated predicate.
///
/// # Why it lives in one place
///
/// If the definition of "the copper touches" differs from place to place,
/// **the side that reconstructs nets and the side that checks them give different answers**.
/// Reconstruction being lenient by just 1nm fuses two nets into one,
/// and the checking side reports that as "not connected" (745 cases, measured).
pub fn polygons_touch(a: &Polygon, b: &Polygon) -> bool {
    touch(
        (a, a.aabb(), &a.hole_bounds()),
        (b, b.aabb(), &b.hole_bounds()),
    )
}

/// Shapes with their bounds worked out, **for testing one against many**
/// ([`Prepared::touches`], which answers as [`shapes_touch`] does).
///
/// Finding what is connected to what compares each piece of a net's copper with the
/// others near it. The bounds of a plane's fill are a walk over all its vertices,
/// and so is finding out which of its holes a point is in; done again for every via
/// of the net, the two were nearly all of the time the check of a large board took.
#[derive(Debug, Clone)]
pub struct Prepared<'a> {
    polygons: &'a [Polygon],
    bounds: Vec<Aabb>,
    holes: Vec<Vec<Aabb>>,
    all: Aabb,
}

impl<'a> Prepared<'a> {
    pub fn new(polygons: &'a [Polygon]) -> Self {
        let bounds: Vec<Aabb> = polygons.iter().map(Polygon::aabb).collect();
        Self {
            polygons,
            holes: polygons.iter().map(Polygon::hole_bounds).collect(),
            all: bounds
                .iter()
                .fold(Aabb::EMPTY, |all, bounds| all.union(*bounds)),
            bounds,
        }
    }

    /// The bounds of all the polygons together.
    pub fn bounds(&self) -> Aabb {
        self.all
    }

    /// Whether any polygon of one touches any of the other.
    pub fn touches(&self, other: &Prepared<'_>) -> bool {
        if !self.all.intersects(other.all) {
            return false;
        }
        (0..self.polygons.len()).any(|left| {
            (0..other.polygons.len()).any(|right| {
                touch(
                    (&self.polygons[left], self.bounds[left], &self.holes[left]),
                    (
                        &other.polygons[right],
                        other.bounds[right],
                        &other.holes[right],
                    ),
                )
            })
        })
    }
}

/// [`polygons_touch`], each polygon with its bounds and the bounds of its holes.
fn touch(
    (a, a_bounds, a_holes): (&Polygon, Aabb, &[Aabb]),
    (b, b_bounds, b_holes): (&Polygon, Aabb, &[Aabb]),
) -> bool {
    if !a_bounds.intersects(b_bounds) {
        return false;
    }
    // **The cheap answers first.** The result is "the contours intersect, or a point of one
    // is inside the other", so the order of the three tests does not change it. A via in a
    // plane or a pad in a zone is settled by the point test, which walks each contour once;
    // comparing every edge with every edge first made the connectivity check of a board
    // with full planes take seconds (a plane's fill has thousands of edges).
    if let Some(point) = a.outer().points().first()
        && b.contains_point_knowing(*point, b_holes)
            .is_inside_or_boundary()
    {
        return true;
    }
    if let Some(point) = b.outer().points().first()
        && a.contains_point_knowing(*point, a_holes)
            .is_inside_or_boundary()
    {
        return true;
    }
    // Only the edges that reach the other polygon's bounds can intersect it
    let edges_near = |polygon: &Polygon, other: Aabb| -> Vec<Segment> {
        polygon
            .outer()
            .edges()
            .chain(polygon.holes().iter().flat_map(Contour::edges))
            .filter(|edge| Aabb::from_corners(edge.start, edge.end).intersects(other))
            .collect()
    };
    let edges_a = edges_near(a, b_bounds);
    if edges_a.is_empty() {
        return false;
    }
    let edges_b = edges_near(b, a_bounds);
    // Few edges: compare them all
    if edges_a.len().saturating_mul(edges_b.len()) <= 4_096 {
        return edges_a
            .iter()
            .any(|edge_a| edges_b.iter().any(|edge_b| edge_a.intersects(*edge_b)));
    }
    // **Many edges on both sides: only those in the same strip are compared.** Two pieces
    // of one pour on a crowded layer lie in each other's bounds with thousands of edges
    // each (every track the pour was cut around is an edge of it), and neither test above
    // lets them go. Every edge against every edge, exactly, was most of the time a net
    // with a pour took to be checked for being in one piece. The strips run across x; an
    // edge is in every strip it reaches, so two edges that intersect share at least one.
    let (bounds_a, bounds_b) = (a_bounds, b_bounds);
    let low = bounds_a.min().x.as_nm().max(bounds_b.min().x.as_nm());
    let high = bounds_a.max().x.as_nm().min(bounds_b.max().x.as_nm());
    const STRIPS: i64 = 256;
    let width = ((high - low) / STRIPS).max(1);
    let strips_of = |edge: &Segment| -> (usize, usize) {
        let strip = |x: i64| -> usize {
            usize::try_from(((x - low) / width).clamp(0, STRIPS - 1)).unwrap_or(0)
        };
        let (x0, x1) = (edge.start.x.as_nm(), edge.end.x.as_nm());
        (strip(x0.min(x1)), strip(x0.max(x1)))
    };
    let mut strips: Vec<Vec<usize>> = vec![Vec::new(); usize::try_from(STRIPS).unwrap_or(1)];
    for (index, edge) in edges_b.iter().enumerate() {
        let (first, last) = strips_of(edge);
        for strip in &mut strips[first..=last] {
            strip.push(index);
        }
    }
    edges_a.iter().any(|edge_a| {
        let (first, last) = strips_of(edge_a);
        let bounds = Aabb::from_corners(edge_a.start, edge_a.end);
        strips[first..=last].iter().any(|strip| {
            strip.iter().any(|&index| {
                let edge_b = edges_b[index];
                bounds.intersects(Aabb::from_corners(edge_b.start, edge_b.end))
                    && edge_a.intersects(edge_b)
            })
        })
    })
}

/// Whether two collections of polygons touch.
pub fn shapes_touch(a: &[Polygon], b: &[Polygon]) -> bool {
    a.iter()
        .any(|left| b.iter().any(|right| polygons_touch(left, right)))
}

#[cfg(test)]
mod touch_tests {
    use super::*;
    use crate::Aabb;
    use copperweft_units::{Nm, mm};

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn box_at(x0: &str, y0: &str, x1: &str, y1: &str) -> Polygon {
        Polygon::new(Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1))))
    }

    /// A plate with a grid of square holes, as the fill of a plane under a ball
    /// grid array is.
    fn perforated() -> Polygon {
        let mut plate = box_at("0", "0", "10", "10");
        for row in 0..9 {
            for col in 0..9 {
                let (x, y) = (
                    Nm::new(1_000_000 * (col + 1)),
                    Nm::new(1_000_000 * (row + 1)),
                );
                let half = Nm::new(200_000);
                plate.add_hole(Contour::from_aabb(Aabb::from_corners(
                    Point::new(x - half, y - half),
                    Point::new(x + half, y + half),
                )));
            }
        }
        plate
    }

    /// **Knowing the bounds of the holes changes no answer**: in a hole, on its
    /// edge, on its corner, between holes, outside.
    #[test]
    fn a_point_test_that_knows_the_holes_answers_the_same() {
        let plate = perforated();
        let bounds = plate.hole_bounds();
        for x in (-2..=102).map(|step| Nm::new(100_000 * step)) {
            for y in (-2..=102).map(|step| Nm::new(100_000 * step)) {
                let point = Point::new(x, y);
                assert_eq!(
                    plate.contains_point_knowing(point, &bounds),
                    plate.contains_point(point),
                    "at {point:?}"
                );
            }
        }
    }

    /// **Prepared shapes touch exactly when the shapes do**: a piece in a hole (no),
    /// one that reaches from a hole into the plate (yes), one on the plate (yes),
    /// one beside it (no).
    #[test]
    fn prepared_shapes_touch_as_the_shapes_do() {
        let plate = [perforated()];
        let pieces = [
            box_at("0.9", "0.9", "1.1", "1.1"),
            box_at("0.9", "0.9", "1.5", "1.1"),
            box_at("1.4", "1.4", "1.6", "1.6"),
            box_at("10.5", "1", "11", "2"),
            box_at("9.9", "4", "12", "5"),
        ];
        let expected = [false, true, true, false, true];
        let prepared = Prepared::new(&plate);
        for (piece, expected) in pieces.iter().zip(expected) {
            let piece = std::slice::from_ref(piece);
            assert_eq!(shapes_touch(&plate, piece), expected, "{piece:?}");
            assert_eq!(
                prepared.touches(&Prepared::new(piece)),
                expected,
                "{piece:?}"
            );
            assert_eq!(
                Prepared::new(piece).touches(&prepared),
                expected,
                "{piece:?}"
            );
        }
    }

    #[test]
    fn overlapping_shapes_touch() {
        assert!(polygons_touch(
            &box_at("0", "0", "2", "2"),
            &box_at("1", "1", "3", "3")
        ));
    }

    #[test]
    fn shapes_that_share_an_edge_touch() {
        assert!(polygons_touch(
            &box_at("0", "0", "2", "2"),
            &box_at("2", "0", "4", "2")
        ));
    }

    #[test]
    fn shapes_that_share_only_a_corner_touch() {
        assert!(polygons_touch(
            &box_at("0", "0", "2", "2"),
            &box_at("2", "2", "4", "4")
        ));
    }

    #[test]
    fn separated_shapes_do_not_touch() {
        assert!(!polygons_touch(
            &box_at("0", "0", "2", "2"),
            &box_at("2.001", "0", "4", "2")
        ));
    }

    /// A comb: a spine along the bottom with `teeth` teeth standing on it, each 0.8 mm wide
    /// with 1.2 mm between, `height` tall. Its teeth point up; `flipped` hangs them from a
    /// spine at `top` instead.
    fn comb(teeth: i64, x0: i64, top: i64, height: i64, flipped: bool) -> Polygon {
        let at = |x: i64, y: i64| Point::new(Nm::new(x * 100_000), Nm::new(y * 100_000));
        let mut points = Vec::new();
        let (spine, tip) = if flipped {
            (top, top - height)
        } else {
            (top - height, top)
        };
        let back = if flipped { spine + 10 } else { spine - 10 };
        points.push(at(x0, back));
        for tooth in 0..teeth {
            let x = x0 + tooth * 20;
            points.push(at(x, spine));
            points.push(at(x, tip));
            points.push(at(x + 8, tip));
            points.push(at(x + 8, spine));
        }
        points.push(at(x0 + teeth * 20 - 10, back));
        Polygon::new(Contour::new(points))
    }

    /// **Two shapes with many edges, lying in each other's bounds, are still judged
    /// exactly**: the pieces of one pour on a crowded layer are like this. Two combs with
    /// their teeth between each other's do not touch however close they come; moved so
    /// that one tooth of each crosses, they do.
    #[test]
    fn large_interleaved_shapes_are_judged_by_their_edges() {
        // 100 teeth each: 400 edges a comb, far more than the pairs compared directly
        let lower = comb(100, 0, 100, 100, false);
        // Teeth hanging into the gaps of the lower comb, 0.2 mm clear of them on both sides
        let upper = comb(100, 10, 110, 100, true);
        assert!(lower.aabb().intersects(upper.aabb()));
        assert!(!polygons_touch(&lower, &upper), "the teeth pass between");
        assert!(!polygons_touch(&upper, &lower));
        // Half a tooth sideways: every tooth now lies across one of the other comb's
        let across = comb(100, 5, 110, 100, true);
        assert!(polygons_touch(&lower, &across));
        assert!(polygons_touch(&across, &lower));
        // Only the last tooth reaches the other comb
        let one = comb(1, 1985, 110, 100, true);
        assert!(polygons_touch(&lower, &one));
        let none = comb(1, 1990, 110, 100, true);
        assert!(!polygons_touch(&lower, &none));
    }

    #[test]
    fn a_contained_shape_touches() {
        assert!(polygons_touch(
            &box_at("0", "0", "10", "10"),
            &box_at("4", "4", "6", "6")
        ));
        assert!(polygons_touch(
            &box_at("4", "4", "6", "6"),
            &box_at("0", "0", "10", "10")
        ));
    }

    /// A plane with a clearance hole, as a zone fill has around a via of another net.
    fn plane_with_hole() -> Polygon {
        Polygon::with_holes(
            Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10"))),
            [Contour::from_aabb(Aabb::from_corners(
                p("4", "4"),
                p("6", "6"),
            ))],
        )
    }

    /// ★ Copper standing in a plane's clearance hole does not touch the plane, from
    /// whichever side it is asked. (The point test comes first now; it must still see
    /// the hole.)
    #[test]
    fn a_shape_inside_a_hole_does_not_touch() {
        let via = box_at("4.5", "4.5", "5.5", "5.5");
        assert!(!polygons_touch(&plane_with_hole(), &via));
        assert!(!polygons_touch(&via, &plane_with_hole()));
    }

    #[test]
    fn a_shape_that_crosses_the_edge_of_a_hole_touches() {
        // Starts inside the hole and reaches the copper beyond it
        let track = box_at("5", "4.9", "8", "5.1");
        assert!(polygons_touch(&plane_with_hole(), &track));
        assert!(polygons_touch(&track, &plane_with_hole()));
    }

    /// ★ Two bars that cross have no corner inside each other: only the edges that reach
    /// the other shape's bounds are compared, and those must be enough.
    #[test]
    fn crossing_bars_touch_without_a_corner_inside() {
        let across = box_at("0", "4", "10", "5");
        let down = box_at("4", "0", "5", "10");
        assert!(polygons_touch(&across, &down));
        assert!(polygons_touch(&down, &across));
        // Bounds that overlap, shapes that do not: an L and a box in its corner
        let corner = Polygon::new(Contour::new(vec![
            p("0", "0"),
            p("10", "0"),
            p("10", "1"),
            p("1", "1"),
            p("1", "10"),
            p("0", "10"),
        ]));
        assert!(!polygons_touch(&corner, &box_at("5", "5", "6", "6")));
        assert!(!polygons_touch(&box_at("5", "5", "6", "6"), &corner));
    }

    #[test]
    fn empty_sets_do_not_touch() {
        assert!(!shapes_touch(&[], &[box_at("0", "0", "1", "1")]));
        assert!(!shapes_touch(&[box_at("0", "0", "1", "1")], &[]));
    }
}
