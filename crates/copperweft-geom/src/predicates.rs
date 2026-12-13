//! Exact geometric predicates.
//!
//! The coordinates are integers, so orientation and intersection tests are **decided exactly by i128 integer arithmetic alone**.
//! The logically contradictory results that floating-point predicates produce, such as
//! "b is to the left seen from a, and a is also to the left seen from b", cannot occur in principle.
//!
//! This is the foundation of autorouting, DRC and zone fill. When predicates contradict each other,
//! polygon operations break, and the result is a bug whose cause is extremely hard to pin down.

use crate::point::Point;

/// The orientation of a sequence of three points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Counter-clockwise (a left turn).
    CounterClockwise,
    /// Clockwise (a right turn).
    Clockwise,
    /// On one straight line.
    Collinear,
}

impl Orientation {
    pub const fn is_collinear(self) -> bool {
        matches!(self, Orientation::Collinear)
    }
}

/// Decides exactly the orientation when going `a → b → c`.
///
/// It is the sign of `(b-a) × (c-a)` itself.
pub fn orient2d(a: Point, b: Point, c: Point) -> Orientation {
    match (b - a).cross(c - a) {
        v if v > 0 => Orientation::CounterClockwise,
        v if v < 0 => Orientation::Clockwise,
        _ => Orientation::Collinear,
    }
}

/// The cross product of `a → b → c` itself. Equal to twice the signed area.
pub fn cross_at(a: Point, b: Point, c: Point) -> i128 {
    (b - a).cross(c - a)
}

/// Whether `c` is on the segment `ab` (endpoints included). Does not assume that the three points are collinear.
pub fn is_on_segment(a: Point, b: Point, c: Point) -> bool {
    if !orient2d(a, b, c).is_collinear() {
        return false;
    }
    // If they are collinear, what remains is whether c is within the interval spanned by a and b.
    c.x >= a.x.min(b.x) && c.x <= a.x.max(b.x) && c.y >= a.y.min(b.y) && c.y <= a.y.max(b.y)
}

/// The square root of a non-negative integer (truncated).
///
/// For displaying distances. For tests, compare the squares as they are.
pub fn isqrt_i128(value: i128) -> i128 {
    assert!(value >= 0, "isqrt of negative value");
    #[allow(clippy::cast_sign_loss)]
    let root = (value as u128).isqrt();
    i128::try_from(root).expect("isqrt result fits in i128")
}

/// The square root of `value`, rounded up. Used to evaluate clearance on the safe side.
pub fn isqrt_ceil_i128(value: i128) -> i128 {
    let root = isqrt_i128(value);
    if root * root == value { root } else { root + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    #[test]
    fn orientation_matches_intuition() {
        let a = p("0", "0");
        let b = p("1", "0");
        assert_eq!(orient2d(a, b, p("1", "1")), Orientation::CounterClockwise);
        assert_eq!(orient2d(a, b, p("1", "-1")), Orientation::Clockwise);
        assert_eq!(orient2d(a, b, p("2", "0")), Orientation::Collinear);
    }

    #[test]
    fn orientation_is_antisymmetric() {
        // With floating-point predicates this symmetry can break. With integers it always holds.
        let pts = [
            p("0", "0"),
            p("1", "0"),
            p("1", "1"),
            p("-3.5", "2.25"),
            p("11.25", "-9.75"),
        ];
        for &a in &pts {
            for &b in &pts {
                for &c in &pts {
                    let abc = orient2d(a, b, c);
                    let acb = orient2d(a, c, b);
                    match abc {
                        Orientation::CounterClockwise => {
                            assert_eq!(acb, Orientation::Clockwise);
                        }
                        Orientation::Clockwise => {
                            assert_eq!(acb, Orientation::CounterClockwise);
                        }
                        Orientation::Collinear => assert_eq!(acb, Orientation::Collinear),
                    }
                }
            }
        }
    }

    #[test]
    fn nearly_collinear_points_are_decided_exactly() {
        // A point that is off by just 1nm is reliably distinguished, however far away it is.
        let a = Point::from_nm(0, 0);
        let b = Point::from_nm(1_000_000_000, 1_000_000_000);
        assert_eq!(
            orient2d(a, b, Point::from_nm(500_000_000, 500_000_000)),
            Orientation::Collinear
        );
        assert_eq!(
            orient2d(a, b, Point::from_nm(500_000_000, 500_000_001)),
            Orientation::CounterClockwise
        );
        assert_eq!(
            orient2d(a, b, Point::from_nm(500_000_001, 500_000_000)),
            Orientation::Clockwise
        );
    }

    #[test]
    fn on_segment_includes_endpoints_and_excludes_extensions() {
        let a = p("0", "0");
        let b = p("4", "4");
        assert!(is_on_segment(a, b, a));
        assert!(is_on_segment(a, b, b));
        assert!(is_on_segment(a, b, p("2", "2")));
        // On the extension of the line (collinear but outside the interval)
        assert!(!is_on_segment(a, b, p("5", "5")));
        assert!(!is_on_segment(a, b, p("-1", "-1")));
        // Not even collinear
        assert!(!is_on_segment(a, b, p("2", "3")));
    }

    #[test]
    fn on_segment_handles_axis_aligned_cases() {
        // Horizontal and vertical are common at zone fill and keepout boundaries
        let a = p("-15", "-10.125");
        let b = p("15", "-10.125");
        assert!(is_on_segment(a, b, p("0", "-10.125")));
        assert!(!is_on_segment(a, b, p("0", "-10.124")));
    }

    #[test]
    fn integer_sqrt_truncates_and_ceils() {
        assert_eq!(isqrt_i128(0), 0);
        assert_eq!(isqrt_i128(1), 1);
        assert_eq!(isqrt_i128(2), 1);
        assert_eq!(isqrt_i128(3), 1);
        assert_eq!(isqrt_i128(4), 2);
        assert_eq!(isqrt_i128(25_000_000_000_000), 5_000_000);

        assert_eq!(isqrt_ceil_i128(4), 2, "a perfect square is unchanged");
        assert_eq!(isqrt_ceil_i128(2), 2);
        assert_eq!(isqrt_ceil_i128(5), 3);
    }

    #[test]
    fn ceil_sqrt_is_safe_for_clearance() {
        // When deciding whether a clearance of 0.13mm is met, rounding up gives no false negatives
        let clearance = mm("0.13").unwrap().as_nm();
        let dist_sq = i128::from(clearance) * i128::from(clearance) - 1; // just barely short
        assert!(isqrt_ceil_i128(dist_sq) <= i128::from(clearance));
        assert!(isqrt_i128(dist_sq) < i128::from(clearance));
    }
}
