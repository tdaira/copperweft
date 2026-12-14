//! Closed polygons and sets of them.
//!
//! The board outline, zone fill regions, keepouts, custom pads and Gerber `G36`/`G37` regions
//! are all represented by this. A filled plane written as Gerber has the structure
//! "one outer contour (`%LPD%`) + its cut-outs (`%LPC%`)",
//! which corresponds directly to the outer contour + holes of a [`Polygon`].

use copperweft_units::Nm;

use crate::point::{Aabb, Point};
use crate::predicates::{Orientation, is_on_segment, orient2d};
use crate::segment::Segment;
use crate::transform::Transform;

/// Where a point is relative to a polygon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Containment {
    Inside,
    /// On an edge or a vertex.
    Boundary,
    Outside,
}

impl Containment {
    /// Whether the boundary counts as inside.
    pub const fn is_inside_or_boundary(self) -> bool {
        matches!(self, Containment::Inside | Containment::Boundary)
    }
}

/// The contour of a closed simple polygon.
///
/// The vertex sequence is treated as closed (the last vertex connects to the first automatically).
/// There is no need to repeat the same point at the end.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Contour {
    points: Vec<Point>,
}

impl Contour {
    pub fn new(points: Vec<Point>) -> Self {
        let mut c = Self { points };
        c.remove_closing_duplicate();
        c
    }

    pub fn from_points(points: impl IntoIterator<Item = Point>) -> Self {
        Self::new(points.into_iter().collect())
    }

    /// The contour of an axis-aligned rectangle (counter-clockwise).
    pub fn from_aabb(bb: Aabb) -> Self {
        Self {
            points: bb.corners().to_vec(),
        }
    }

    /// Drops the last point when it equals the first. Contours that come from Gerber or KiCad can carry a closing point.
    fn remove_closing_duplicate(&mut self) {
        while self.points.len() >= 2 && self.points.first() == self.points.last() {
            self.points.pop();
        }
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Whether it can have area (whether there are 3 or more vertices).
    pub fn is_valid(&self) -> bool {
        self.points.len() >= 3
    }

    /// Returns the edges in order. The last edge goes from the last vertex back to the first.
    pub fn edges(&self) -> impl Iterator<Item = Segment> + '_ {
        let n = self.points.len();
        (0..n).map(move |i| Segment::new(self.points[i], self.points[(i + 1) % n]))
    }

    /// Twice the signed area. **Exact.** Positive when counter-clockwise.
    ///
    /// It is returned still doubled so that it stays exact as an integer.
    pub fn signed_area_2x(&self) -> i128 {
        let n = self.points.len();
        if n < 3 {
            return 0;
        }
        // The shoelace formula. Shift the origin to vertex[0] to keep the range of values small.
        let origin = self.points[0];
        let mut acc: i128 = 0;
        for i in 1..n - 1 {
            acc += (self.points[i] - origin).cross(self.points[i + 1] - origin);
        }
        acc
    }

    /// Whether it is counter-clockwise.
    pub fn is_ccw(&self) -> bool {
        self.signed_area_2x() > 0
    }

    /// Returns the contour made counter-clockwise.
    pub fn oriented_ccw(&self) -> Contour {
        if self.is_ccw() {
            self.clone()
        } else {
            self.reversed()
        }
    }

    pub fn reversed(&self) -> Contour {
        let mut points = self.points.clone();
        points.reverse();
        Contour { points }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_points(self.points.iter().copied())
    }

    /// The perimeter. An integer square root is taken per edge, so truncation error is included. **For display and totals.**
    pub fn perimeter(&self) -> Nm {
        self.edges().map(|e| e.length()).sum()
    }

    /// The inside/outside test for a point. **Exact.**
    ///
    /// The crossing-number method, done in integer arithmetic alone. Degenerate cases such as a horizontal line through a vertex
    /// are also handled consistently by the rule "the lower end of an edge is included and the upper end is not".
    pub fn contains_point(&self, p: Point) -> Containment {
        if !self.is_valid() {
            return Containment::Outside;
        }
        let n = self.points.len();
        let mut inside = false;

        for i in 0..n {
            let a = self.points[i];
            let b = self.points[(i + 1) % n];

            if is_on_segment(a, b, p) {
                return Containment::Boundary;
            }

            // Whether the edge spans the horizontal line through p. Excluding the upper end prevents counting a vertex twice.
            let crosses = (a.y > p.y) != (b.y > p.y);
            if !crosses {
                continue;
            }
            // Whether the intersection is to the right of p. Decided by the sign of the cross product, according to the edge's direction.
            let upward = b.y > a.y;
            let side = orient2d(a, b, p);
            let right_of_p = if upward {
                side == Orientation::CounterClockwise
            } else {
                side == Orientation::Clockwise
            };
            if right_of_p {
                inside = !inside;
            }
        }

        if inside {
            Containment::Inside
        } else {
            Containment::Outside
        }
    }

    /// The contour with the transform applied.
    pub fn transformed(&self, t: Transform) -> Contour {
        Contour {
            points: self.points.iter().map(|&p| t.apply(p)).collect(),
        }
    }

    /// Whether any edge intersects the segment. **Exact.**
    pub fn intersects_segment(&self, s: Segment) -> bool {
        self.edges().any(|e| e.intersects(s))
    }
}

/// A polygon made of an outer contour and holes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Polygon {
    outer: Contour,
    holes: Vec<Contour>,
}

impl Polygon {
    /// A polygon with an outer contour only.
    pub fn new(outer: Contour) -> Self {
        Self {
            outer: outer.oriented_ccw(),
            holes: Vec::new(),
        }
    }

    /// An outer contour and holes. Directions are fixed up automatically (outer contour counter-clockwise, holes clockwise).
    pub fn with_holes(outer: Contour, holes: impl IntoIterator<Item = Contour>) -> Self {
        Self {
            outer: outer.oriented_ccw(),
            holes: holes
                .into_iter()
                .map(|h| if h.is_ccw() { h.reversed() } else { h })
                .collect(),
        }
    }

    pub fn outer(&self) -> &Contour {
        &self.outer
    }

    pub fn holes(&self) -> &[Contour] {
        &self.holes
    }

    pub fn add_hole(&mut self, hole: Contour) {
        self.holes
            .push(if hole.is_ccw() { hole.reversed() } else { hole });
    }

    pub fn aabb(&self) -> Aabb {
        self.outer.aabb()
    }

    /// Twice the area with the holes subtracted. **Exact.** Positive when the outer contour is counter-clockwise.
    pub fn area_2x(&self) -> i128 {
        self.outer.signed_area_2x() + self.holes.iter().map(|h| h.signed_area_2x()).sum::<i128>()
    }

    /// The inside/outside test for a point. Inside a hole counts as outside. **Exact.**
    pub fn contains_point(&self, p: Point) -> Containment {
        match self.outer.contains_point(p) {
            Containment::Outside => Containment::Outside,
            Containment::Boundary => Containment::Boundary,
            Containment::Inside => {
                for hole in &self.holes {
                    match hole.contains_point(p) {
                        Containment::Inside => return Containment::Outside,
                        Containment::Boundary => return Containment::Boundary,
                        Containment::Outside => {}
                    }
                }
                Containment::Inside
            }
        }
    }

    /// The bounds of each hole, in the order of [`Polygon::holes`]: what
    /// [`Polygon::contains_point_knowing`] wants.
    pub fn hole_bounds(&self) -> Vec<Aabb> {
        self.holes.iter().map(Contour::aabb).collect()
    }

    /// [`Polygon::contains_point`], given the bounds of the holes
    /// ([`Polygon::hole_bounds`]). **The same answer, exactly**: a hole whose bounds
    /// the point is outside of cannot hold it, and is not walked.
    ///
    /// The fill of a plane under a ball grid array has a hole for every via, a
    /// thousand and more, and asking where a point is walked them all: for each of
    /// the net's vias in turn, that was most of what checking a board of that size
    /// took.
    pub fn contains_point_knowing(&self, p: Point, hole_bounds: &[Aabb]) -> Containment {
        debug_assert_eq!(hole_bounds.len(), self.holes.len());
        match self.outer.contains_point(p) {
            Containment::Outside => Containment::Outside,
            Containment::Boundary => Containment::Boundary,
            Containment::Inside => {
                for (hole, bounds) in self.holes.iter().zip(hole_bounds) {
                    if !bounds.contains(p) {
                        continue;
                    }
                    match hole.contains_point(p) {
                        Containment::Inside => return Containment::Outside,
                        Containment::Boundary => return Containment::Boundary,
                        Containment::Outside => {}
                    }
                }
                Containment::Inside
            }
        }
    }

    pub fn transformed(&self, t: Transform) -> Polygon {
        Polygon {
            outer: self.outer.transformed(t),
            holes: self.holes.iter().map(|h| h.transformed(t)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::{Angle, mm};

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    /// A board outline: a 30 x 20mm rectangle with three corners cut off diagonally (a heptagon).
    fn board_outline() -> Contour {
        Contour::from_points([
            p("-15", "-9.5"),
            p("-14.5", "-10"),
            p("15", "-10"),
            p("15", "6"),
            p("11", "10"),
            p("-11", "10"),
            p("-15", "6"),
        ])
    }

    #[test]
    fn closing_duplicate_is_dropped() {
        let c = Contour::from_points([p("0", "0"), p("1", "0"), p("1", "1"), p("0", "0")]);
        assert_eq!(c.len(), 3);
        assert_eq!(c.edges().count(), 3);
    }

    #[test]
    fn square_area_and_orientation() {
        let ccw = Contour::from_points([p("0", "0"), p("2", "0"), p("2", "2"), p("0", "2")]);
        assert!(ccw.is_ccw());
        // Area 4mm² → doubled, 8mm². In nm² that is 8e12.
        assert_eq!(ccw.signed_area_2x(), 8_000_000_000_000i128);
        let cw = ccw.reversed();
        assert!(!cw.is_ccw());
        assert_eq!(cw.signed_area_2x(), -8_000_000_000_000i128);
        assert!(cw.oriented_ccw().is_ccw());
    }

    #[test]
    fn board_outline_area_matches_board_size() {
        let outline = board_outline();
        assert!(outline.is_valid());
        assert_eq!(outline.aabb().width(), mm("30").unwrap());
        assert_eq!(outline.aabb().height(), mm("20").unwrap());

        // It should be the bounding rectangle's 600mm² minus what is missing at the corners.
        let bbox_area_2x =
            2 * i128::from(mm("30").unwrap().as_nm()) * i128::from(mm("20").unwrap().as_nm());
        let area_2x = outline.signed_area_2x().abs();
        assert!(
            area_2x < bbox_area_2x,
            "the corners are cut off, so it is smaller than the bounding rectangle"
        );
        assert!(
            area_2x > bbox_area_2x * 9 / 10,
            "the missing part should be less than a tenth of the whole"
        );
    }

    #[test]
    fn orientation_does_not_change_absolute_area() {
        let c = board_outline();
        assert_eq!(c.signed_area_2x(), -c.reversed().signed_area_2x());
    }

    #[test]
    fn point_in_square() {
        let sq = Contour::from_points([p("0", "0"), p("2", "0"), p("2", "2"), p("0", "2")]);
        assert_eq!(sq.contains_point(p("1", "1")), Containment::Inside);
        assert_eq!(sq.contains_point(p("3", "1")), Containment::Outside);
        assert_eq!(sq.contains_point(p("-1", "1")), Containment::Outside);
        assert_eq!(sq.contains_point(p("1", "3")), Containment::Outside);
    }

    #[test]
    fn boundary_points_are_detected() {
        let sq = Contour::from_points([p("0", "0"), p("2", "0"), p("2", "2"), p("0", "2")]);
        assert_eq!(
            sq.contains_point(p("0", "0")),
            Containment::Boundary,
            "vertex"
        );
        assert_eq!(
            sq.contains_point(p("1", "0")),
            Containment::Boundary,
            "on an edge"
        );
        assert_eq!(sq.contains_point(p("2", "1")), Containment::Boundary);
        assert_eq!(sq.contains_point(p("0", "2")), Containment::Boundary);
    }

    #[test]
    fn horizontal_ray_through_vertices_is_counted_once() {
        // A degenerate case where the crossing-number method breaks easily: a horizontal line exactly through the vertices of a rhombus.
        let diamond = Contour::from_points([p("0", "-1"), p("1", "0"), p("0", "1"), p("-1", "0")]);
        assert_eq!(diamond.contains_point(p("0", "0")), Containment::Inside);
        // The same height as the left and right vertices
        assert_eq!(diamond.contains_point(p("-2", "0")), Containment::Outside);
        assert_eq!(diamond.contains_point(p("2", "0")), Containment::Outside);
        assert_eq!(diamond.contains_point(p("0.5", "0")), Containment::Inside);
    }

    #[test]
    fn concave_shape_is_handled() {
        // An L shape (a concave polygon). The outside of the concave part must not be misjudged as inside.
        let l = Contour::from_points([
            p("0", "0"),
            p("3", "0"),
            p("3", "1"),
            p("1", "1"),
            p("1", "3"),
            p("0", "3"),
        ]);
        assert_eq!(l.contains_point(p("0.5", "2")), Containment::Inside);
        assert_eq!(l.contains_point(p("2", "0.5")), Containment::Inside);
        assert_eq!(
            l.contains_point(p("2", "2")),
            Containment::Outside,
            "concave part"
        );
    }

    #[test]
    fn board_outline_containment() {
        let outline = board_outline();
        assert_eq!(outline.contains_point(p("0", "0")), Containment::Inside);
        // Close to the left edge
        assert_eq!(
            outline.contains_point(p("-14.2", "-3.5")),
            Containment::Inside
        );
        // Outside a cut-off corner
        assert_eq!(
            outline.contains_point(p("-14.5", "9.5")),
            Containment::Outside
        );
        assert_eq!(outline.contains_point(p("20", "0")), Containment::Outside);
    }

    #[test]
    fn degenerate_contours_contain_nothing() {
        assert_eq!(
            Contour::default().contains_point(p("0", "0")),
            Containment::Outside
        );
        let line = Contour::from_points([p("0", "0"), p("1", "1")]);
        assert!(!line.is_valid());
        assert_eq!(line.contains_point(p("0", "0")), Containment::Outside);
        assert_eq!(line.signed_area_2x(), 0);
    }

    #[test]
    fn polygon_with_hole_excludes_hole_interior() {
        // The situation where an inner-layer GND zone (the outer contour) has one clearance hole in it
        let outer = Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10")));
        let hole = Contour::from_aabb(Aabb::from_corners(p("4", "4"), p("6", "6")));
        let poly = Polygon::with_holes(outer, [hole]);

        assert_eq!(poly.contains_point(p("1", "1")), Containment::Inside);
        assert_eq!(
            poly.contains_point(p("5", "5")),
            Containment::Outside,
            "inside the hole"
        );
        assert_eq!(poly.contains_point(p("4", "5")), Containment::Boundary);
        assert_eq!(poly.contains_point(p("11", "5")), Containment::Outside);
    }

    #[test]
    fn polygon_area_subtracts_holes() {
        let outer = Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10")));
        let hole = Contour::from_aabb(Aabb::from_corners(p("4", "4"), p("6", "6")));
        let poly = Polygon::with_holes(outer, [hole]);
        // Twice (100 - 4) mm²
        let expect = 2 * 96 * i128::from(mm("1").unwrap().as_nm()).pow(2);
        assert_eq!(poly.area_2x(), expect);
    }

    #[test]
    fn polygon_normalises_winding() {
        let outer_cw =
            Contour::from_points([p("0", "0"), p("0", "10"), p("10", "10"), p("10", "0")]);
        let hole_ccw = Contour::from_aabb(Aabb::from_corners(p("4", "4"), p("6", "6")));
        let poly = Polygon::with_holes(outer_cw, [hole_ccw]);
        assert!(
            poly.outer().is_ccw(),
            "the outer contour is made counter-clockwise"
        );
        assert!(!poly.holes()[0].is_ccw(), "the hole is made clockwise");
    }

    #[test]
    fn transform_preserves_area_magnitude() {
        let c = board_outline();
        let t = Transform::placement(p("5", "-3"), Angle::DEG_90, crate::transform::Mirror::None);
        let moved = c.transformed(t);
        assert_eq!(moved.signed_area_2x(), c.signed_area_2x());
        assert_eq!(moved.aabb().width(), c.aabb().height());
    }

    #[test]
    fn mirroring_flips_winding() {
        let c = Contour::from_points([p("0", "0"), p("2", "0"), p("2", "2"), p("0", "2")]);
        assert!(c.is_ccw());
        let t = Transform {
            mirror: crate::transform::Mirror::AcrossX,
            rotation: Angle::ZERO,
            translation: crate::point::Vec2::ZERO,
        };
        assert!(
            !c.transformed(t).is_ccw(),
            "mirroring reverses the direction"
        );
    }

    #[test]
    fn segment_intersection_with_contour() {
        let sq = Contour::from_points([p("0", "0"), p("2", "0"), p("2", "2"), p("0", "2")]);
        assert!(sq.intersects_segment(Segment::new(p("-1", "1"), p("1", "1"))));
        assert!(!sq.intersects_segment(Segment::new(p("0.5", "0.5"), p("1.5", "1.5"))));
        assert!(!sq.intersects_segment(Segment::new(p("5", "5"), p("6", "6"))));
    }

    #[test]
    fn perimeter_of_unit_square() {
        let sq = Contour::from_points([p("0", "0"), p("2", "0"), p("2", "2"), p("0", "2")]);
        assert_eq!(sq.perimeter(), mm("8").unwrap());
    }
}
