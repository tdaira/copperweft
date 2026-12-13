//! Line segments.
//!
//! One track, one edge of the board outline and one edge of a pad contour are all represented by this.
//!
//! The main job in DRC is the test "is the distance between the centre lines of two tracks at least the clearance",
//! and the distance itself is not needed. So **the API that compares exactly without taking a square root is the main one**,
//! and distance values, which involve rounding, are kept separate as being for display.

use core::cmp::Ordering;

use copperweft_units::Nm;

use crate::point::{Aabb, Point, Vec2};
use crate::predicates::{Orientation, is_on_segment, isqrt_i128, orient2d};

/// A directed line segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Segment {
    pub start: Point,
    pub end: Point,
}

impl Segment {
    pub const fn new(start: Point, end: Point) -> Self {
        Self { start, end }
    }

    /// The displacement from the start point to the end point.
    pub fn delta(self) -> Vec2 {
        self.end - self.start
    }

    /// The squared length. **Exact.**
    pub fn length_sq(self) -> i128 {
        self.delta().length_sq()
    }

    /// The length. It is an integer square root, so it is truncated. **For display and totals.**
    pub fn length(self) -> Nm {
        self.delta().length()
    }

    pub fn reversed(self) -> Self {
        Self::new(self.end, self.start)
    }

    pub fn midpoint(self) -> Point {
        self.start.midpoint(self.end)
    }

    pub fn aabb(self) -> Aabb {
        Aabb::from_corners(self.start, self.end)
    }

    /// The point on the segment closest to `p`. Its coordinates are rounded to nanometres.
    pub fn closest_point(self, p: Point) -> Point {
        let d = self.delta();
        let den = d.length_sq();
        if den == 0 {
            return self.start;
        }
        let num = (p - self.start).dot(d);
        if num <= 0 {
            return self.start;
        }
        if num >= den {
            return self.end;
        }
        // Round start + (num/den) * d and return it
        let dx = mul_div_round(i128::from(d.x.as_nm()), num, den);
        let dy = mul_div_round(i128::from(d.y.as_nm()), num, den);
        Point::new(
            self.start.x + Nm::new(i64::try_from(dx).expect("offset in range")),
            self.start.y + Nm::new(i64::try_from(dy).expect("offset in range")),
        )
    }

    /// Compares the squared distance to `p` with the square of `radius`, **exactly**.
    ///
    /// Neither a square root nor a division is involved, so a case exactly on the boundary correctly comes out as `Equal`.
    /// Clearance checks must use this.
    pub fn distance_cmp(self, p: Point, radius: Nm) -> Ordering {
        let r = i128::from(radius.as_nm());
        debug_assert!(r >= 0, "radius must be non-negative");
        let r_sq = r * r;

        let d = self.delta();
        let den = d.length_sq();
        let w = p - self.start;

        if den == 0 {
            return w.length_sq().cmp(&r_sq);
        }
        let num = w.dot(d);
        if num <= 0 {
            return w.length_sq().cmp(&r_sq);
        }
        if num >= den {
            return (p - self.end).length_sq().cmp(&r_sq);
        }
        // The foot of the perpendicular is inside the segment. distance^2 = |w|^2 - num^2/den.
        // Multiply both sides by den to remove the fraction (den > 0, so the direction of the inequality does not change).
        let lhs = w.length_sq() * den - num * num;
        let rhs = r_sq * den;
        lhs.cmp(&rhs)
    }

    /// The squared distance to `p`. Rounded to an integer. **For display and heuristics.**
    pub fn distance_sq_to_point(self, p: Point) -> i128 {
        let closest = self.closest_point(p);
        closest.distance_sq(p)
    }

    /// The distance to `p`. **For display.**
    pub fn distance_to_point(self, p: Point) -> Nm {
        let root = isqrt_i128(self.distance_sq_to_point(p));
        Nm::new(i64::try_from(root).expect("distance fits in i64"))
    }

    /// Whether two segments intersect. **Exact.** Touching endpoints and overlaps count as intersecting too.
    pub fn intersects(self, other: Segment) -> bool {
        let (p1, p2, p3, p4) = (self.start, self.end, other.start, other.end);
        let d1 = orient2d(p3, p4, p1);
        let d2 = orient2d(p3, p4, p2);
        let d3 = orient2d(p1, p2, p3);
        let d4 = orient2d(p1, p2, p4);

        // They intersect if each straddles the other
        if straddles(d1, d2) && straddles(d3, d4) {
            return true;
        }
        // The degenerate case where an endpoint lies on the other segment
        is_on_segment(p3, p4, p1)
            || is_on_segment(p3, p4, p2)
            || is_on_segment(p1, p2, p3)
            || is_on_segment(p1, p2, p4)
    }

    /// Compares the shortest distance between two segments with `radius`, **exactly**.
    ///
    /// The core of the clearance check between tracks.
    /// When they intersect the distance is 0, so with `radius >= 0` the result is `Less` or `Equal`.
    pub fn distance_cmp_segment(self, other: Segment, radius: Nm) -> Ordering {
        if self.intersects(other) {
            return if radius.is_zero() {
                Ordering::Equal
            } else {
                Ordering::Less
            };
        }
        // When they do not intersect, the shortest distance is always attained at one of the endpoints.
        [
            self.distance_cmp(other.start, radius),
            self.distance_cmp(other.end, radius),
            other.distance_cmp(self.start, radius),
            other.distance_cmp(self.end, radius),
        ]
        .into_iter()
        .min()
        .expect("array is non-empty")
    }

    /// Whether the distance between centre lines is **below** `required`. **Exact.**
    ///
    /// This is the DRC clearance check. A distance of exactly `required` is not a violation.
    /// Pass "the clearance + half the track width of each" as `required`.
    pub fn violates_clearance(self, other: Segment, required: Nm) -> bool {
        self.distance_cmp_segment(other, required) == Ordering::Less
    }

    /// The intersection point. Its coordinates are rounded to nanometres.
    ///
    /// `None` when parallel or overlapping. **For an exact intersection test, use [`Segment::intersects`].**
    pub fn intersection(self, other: Segment) -> Option<Point> {
        let r = self.delta();
        let s = other.delta();
        let den = r.cross(s);
        if den == 0 {
            return None; // parallel or collinear
        }
        let qp = other.start - self.start;
        let t_num = qp.cross(s);
        let u_num = qp.cross(r);
        // Whether t and u are both in [0,1] (clear the denominator, taking the sign of den into account)
        let (lo, hi) = if den > 0 { (0, den) } else { (den, 0) };
        if t_num < lo || t_num > hi || u_num < lo || u_num > hi {
            return None;
        }
        let dx = mul_div_round(i128::from(r.x.as_nm()), t_num, den);
        let dy = mul_div_round(i128::from(r.y.as_nm()), t_num, den);
        Some(Point::new(
            self.start.x + Nm::new(i64::try_from(dx).expect("x in range")),
            self.start.y + Nm::new(i64::try_from(dy).expect("y in range")),
        ))
    }
}

/// Whether `d1` and `d2` are on opposite sides of the segment (when either is collinear, it does not count as straddling).
fn straddles(d1: Orientation, d2: Orientation) -> bool {
    matches!(
        (d1, d2),
        (Orientation::CounterClockwise, Orientation::Clockwise)
            | (Orientation::Clockwise, Orientation::CounterClockwise)
    )
}

/// Computes `value * num / den`, rounded (half away from zero).
fn mul_div_round(value: i128, num: i128, den: i128) -> i128 {
    debug_assert!(den != 0);
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let product = value * num;
    let negative = product < 0;
    let abs = product.unsigned_abs();
    let d = den.unsigned_abs();
    let rounded = i128::try_from((abs + d / 2) / d).expect("quotient in range");
    if negative { -rounded } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn seg(x1: &str, y1: &str, x2: &str, y2: &str) -> Segment {
        Segment::new(p(x1, y1), p(x2, y2))
    }

    #[test]
    fn axis_aligned_lengths_are_exact() {
        // The arms of an inverted-F antenna: the vertical radiating element
        let s = seg("-12", "-5.25", "-12", "8.125");
        assert_eq!(s.length(), mm("13.375").unwrap());
        // The shorting stub
        let stub = seg("-12", "-5.25", "-7.5", "-5.25");
        assert_eq!(stub.length(), mm("4.5").unwrap());
        // The feed arm
        let feed = seg("-12", "-2.5", "-8.75", "-2.5");
        assert_eq!(feed.length(), mm("3.25").unwrap());
    }

    #[test]
    fn diagonal_arm_is_45_degrees() {
        // A chamfered corner. When dx == dy it is exactly 45°.
        let s = seg("-12", "8.125", "-9", "11.125");
        let d = s.delta();
        assert_eq!(d.x, d.y, "at 45°, dx == dy");
    }

    #[test]
    fn closest_point_clamps_to_endpoints() {
        let s = seg("0", "0", "10", "0");
        assert_eq!(s.closest_point(p("5", "3")), p("5", "0"));
        assert_eq!(
            s.closest_point(p("-5", "3")),
            p("0", "0"),
            "clamped to the start point"
        );
        assert_eq!(
            s.closest_point(p("15", "3")),
            p("10", "0"),
            "clamped to the end point"
        );
    }

    #[test]
    fn closest_point_on_degenerate_segment_is_the_point() {
        let s = seg("1", "1", "1", "1");
        assert_eq!(s.closest_point(p("5", "5")), p("1", "1"));
        assert_eq!(s.distance_to_point(p("1", "5")), mm("4").unwrap());
    }

    #[test]
    fn distance_comparison_is_exact_at_the_boundary() {
        let s = seg("0", "0", "10", "0");
        let probe = p("5", "0.13");
        // Exactly 0.13mm apart → Equal
        assert_eq!(s.distance_cmp(probe, mm("0.13").unwrap()), Ordering::Equal);
        // Even 1nm narrower gives Greater
        assert_eq!(
            s.distance_cmp(probe, Nm::new(mm("0.13").unwrap().as_nm() - 1)),
            Ordering::Greater
        );
        assert_eq!(
            s.distance_cmp(probe, Nm::new(mm("0.13").unwrap().as_nm() + 1)),
            Ordering::Less
        );
    }

    #[test]
    fn distance_comparison_is_exact_for_oblique_segments() {
        // The case where the foot of the perpendicular is inside the segment and the distance is irrational.
        // The distance between the segment (0,0)-(1,1) and the point (1,0) is 1/√2 mm.
        let s = seg("0", "0", "1", "1");
        let probe = p("1", "0");
        // (1/√2)^2 = 0.5 mm^2. With r = 0.7mm, r^2 = 0.49 < 0.5 → the distance is the larger
        assert_eq!(s.distance_cmp(probe, mm("0.7").unwrap()), Ordering::Greater);
        // With r = 0.71mm, r^2 = 0.5041 > 0.5 → the distance is the smaller
        assert_eq!(s.distance_cmp(probe, mm("0.71").unwrap()), Ordering::Less);
    }

    #[test]
    fn segments_intersect_when_crossing() {
        assert!(seg("0", "0", "10", "10").intersects(seg("0", "10", "10", "0")));
        assert!(!seg("0", "0", "10", "10").intersects(seg("0", "1", "10", "11")));
    }

    #[test]
    fn touching_endpoints_count_as_intersecting() {
        // Common at T junctions and at the bends of a track. Missing it makes DRC too lenient.
        assert!(seg("0", "0", "10", "0").intersects(seg("10", "0", "10", "10")));
        assert!(seg("0", "0", "10", "0").intersects(seg("5", "0", "5", "10")));
    }

    #[test]
    fn collinear_overlap_counts_as_intersecting() {
        assert!(seg("0", "0", "10", "0").intersects(seg("5", "0", "15", "0")));
        assert!(seg("0", "0", "10", "0").intersects(seg("2", "0", "3", "0")));
        // Collinear but apart
        assert!(!seg("0", "0", "10", "0").intersects(seg("11", "0", "15", "0")));
    }

    #[test]
    fn parallel_segments_never_intersect() {
        assert!(!seg("0", "0", "10", "0").intersects(seg("0", "1", "10", "1")));
    }

    #[test]
    fn segment_to_segment_clearance() {
        // The situation where the centre lines of two parallel tracks are 0.28mm apart.
        // For two tracks of width 0.15mm, the required centre-to-centre distance is 0.13 + 0.075 + 0.075 = 0.28mm.
        let a = seg("0", "0", "10", "0");
        let b = seg("0", "0.28", "10", "0.28");
        let required = mm("0.28").unwrap();
        assert_eq!(a.distance_cmp_segment(b, required), Ordering::Equal);
        assert!(
            !a.violates_clearance(b, required),
            "a distance of exactly required is not a violation"
        );
        // Moving the centre lines 1nm closer makes it a violation
        let c = seg("0", "0.279999", "10", "0.279999");
        assert_eq!(a.distance_cmp_segment(c, required), Ordering::Less);
        assert!(a.violates_clearance(c, required));
    }

    #[test]
    fn crossing_segments_have_zero_distance() {
        let a = seg("0", "0", "10", "10");
        let b = seg("0", "10", "10", "0");
        assert_eq!(a.distance_cmp_segment(b, mm("1").unwrap()), Ordering::Less);
        assert_eq!(a.distance_cmp_segment(b, Nm::ZERO), Ordering::Equal);
    }

    #[test]
    fn perpendicular_non_touching_segments() {
        // A ┬ shape, 1mm apart. The shortest distance is attained at an endpoint of b.
        let a = seg("0", "0", "10", "0");
        let b = seg("5", "1", "5", "10");
        assert_eq!(a.distance_cmp_segment(b, mm("1").unwrap()), Ordering::Equal);
        // Actual distance 1mm > required 0.9mm → Greater (there is margin)
        assert_eq!(
            a.distance_cmp_segment(b, mm("0.9").unwrap()),
            Ordering::Greater
        );
        assert!(!a.violates_clearance(b, mm("0.9").unwrap()));
        // Actual distance 1mm < required 1.1mm → Less (a violation)
        assert_eq!(
            a.distance_cmp_segment(b, mm("1.1").unwrap()),
            Ordering::Less
        );
        assert!(a.violates_clearance(b, mm("1.1").unwrap()));
    }

    #[test]
    fn intersection_point_of_crossing_segments() {
        let a = seg("0", "0", "10", "10");
        let b = seg("0", "10", "10", "0");
        assert_eq!(a.intersection(b), Some(p("5", "5")));
    }

    #[test]
    fn intersection_returns_none_for_parallel_and_disjoint() {
        assert_eq!(
            seg("0", "0", "10", "0").intersection(seg("0", "1", "10", "1")),
            None
        );
        assert_eq!(
            seg("0", "0", "1", "0").intersection(seg("5", "-5", "5", "5")),
            None
        );
        // A collinear overlap has no unique intersection point, so None
        assert_eq!(
            seg("0", "0", "10", "0").intersection(seg("5", "0", "15", "0")),
            None
        );
    }

    #[test]
    fn intersection_at_endpoint() {
        let a = seg("0", "0", "10", "0");
        let b = seg("10", "0", "10", "10");
        assert_eq!(a.intersection(b), Some(p("10", "0")));
    }

    #[test]
    fn aabb_and_midpoint() {
        let s = seg("2", "5", "8", "1");
        assert_eq!(s.aabb(), Aabb::from_corners(p("2", "1"), p("8", "5")));
        assert_eq!(s.midpoint(), p("5", "3"));
        assert_eq!(s.reversed().midpoint(), s.midpoint());
    }

    #[test]
    fn reversal_does_not_change_geometry() {
        let a = seg("1", "2", "9", "7");
        let b = seg("0", "0", "3", "9");
        assert_eq!(a.length_sq(), a.reversed().length_sq());
        assert_eq!(a.intersects(b), a.reversed().intersects(b));
        assert_eq!(a.intersects(b), a.intersects(b.reversed()));
        let probe = p("4", "4");
        assert_eq!(
            a.distance_cmp(probe, mm("1").unwrap()),
            a.reversed().distance_cmp(probe, mm("1").unwrap())
        );
    }
}
