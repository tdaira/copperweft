//! Points, vectors and axis-aligned bounding rectangles.
//!
//! Points and vectors are distinguished by type. `Point - Point = Vec2`, `Point + Vec2 = Point`,
//! and `Point + Point` is not defined. Bugs of the kind that confuse a coordinate with a displacement
//! really do happen in footprint placement and coordinate-system conversion, so preventing them by type is worth it.

use core::fmt;
use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use copperweft_units::Nm;

use crate::predicates::isqrt_i128;

/// A position in the plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Point {
    pub x: Nm,
    pub y: Nm,
}

/// A displacement in the plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Vec2 {
    pub x: Nm,
    pub y: Nm,
}

impl Point {
    pub const ORIGIN: Self = Self {
        x: Nm::ZERO,
        y: Nm::ZERO,
    };

    pub const fn new(x: Nm, y: Nm) -> Self {
        Self { x, y }
    }

    /// Builds directly from nanometre values. For tests and constant definitions.
    pub const fn from_nm(x: i64, y: i64) -> Self {
        Self {
            x: Nm::new(x),
            y: Nm::new(y),
        }
    }

    /// Viewed as a displacement from the origin.
    pub const fn to_vec(self) -> Vec2 {
        Vec2 {
            x: self.x,
            y: self.y,
        }
    }

    /// The squared distance between two points. **Exact.**
    ///
    /// Clearance checks must compare these values with each other, not distances.
    /// No square root is involved, so no rounding comes in.
    pub fn distance_sq(self, other: Point) -> i128 {
        (other - self).length_sq()
    }

    /// The distance between two points. Truncated by the integer square root. **For display.**
    pub fn distance(self, other: Point) -> Nm {
        (other - self).length()
    }

    /// Manhattan distance. Used for the approximate length of the ratsnest and for heuristics.
    pub fn manhattan_distance(self, other: Point) -> Nm {
        (other.x - self.x).abs() + (other.y - self.y).abs()
    }

    /// Chebyshev distance (corresponds to the fewest moves on an 8-neighbour grid).
    pub fn chebyshev_distance(self, other: Point) -> Nm {
        (other.x - self.x).abs().max((other.y - self.y).abs())
    }

    /// The midpoint. A difference of an odd number of nanometres is rounded away from zero.
    pub fn midpoint(self, other: Point) -> Point {
        Point::new((self.x + other.x) / 2, (self.y + other.y) / 2)
    }

    /// Snaps each axis to the grid.
    pub fn snap_to(self, grid: Nm) -> Point {
        Point::new(self.x.snap_to(grid), self.y.snap_to(grid))
    }
}

impl Vec2 {
    pub const ZERO: Self = Self {
        x: Nm::ZERO,
        y: Nm::ZERO,
    };

    pub const fn new(x: Nm, y: Nm) -> Self {
        Self { x, y }
    }

    pub const fn from_nm(x: i64, y: i64) -> Self {
        Self {
            x: Nm::new(x),
            y: Nm::new(y),
        }
    }

    /// Viewed as a position from the origin.
    pub const fn to_point(self) -> Point {
        Point {
            x: self.x,
            y: self.y,
        }
    }

    /// Dot product. **Exact.** Computed in i128, so it does not overflow at board scale.
    pub fn dot(self, other: Vec2) -> i128 {
        i128::from(self.x.as_nm()) * i128::from(other.x.as_nm())
            + i128::from(self.y.as_nm()) * i128::from(other.y.as_nm())
    }

    /// The z component of the cross product. **Exact.** The sign corresponds to the left/right test and the absolute value to the area of the parallelogram.
    pub fn cross(self, other: Vec2) -> i128 {
        i128::from(self.x.as_nm()) * i128::from(other.y.as_nm())
            - i128::from(self.y.as_nm()) * i128::from(other.x.as_nm())
    }

    /// The squared length. **Exact.**
    pub fn length_sq(self) -> i128 {
        self.dot(self)
    }

    /// The length. It is an integer square root, so it is truncated. **For display.**
    pub fn length(self) -> Nm {
        let root = isqrt_i128(self.length_sq());
        Nm::new(i64::try_from(root).expect("length fits in i64"))
    }

    /// Rotates 90° counter-clockwise. **Exact.**
    pub const fn perp_ccw(self) -> Vec2 {
        Vec2 {
            x: Nm::new(-self.y.as_nm()),
            y: self.x,
        }
    }

    /// Rotates 90° clockwise. **Exact.**
    pub const fn perp_cw(self) -> Vec2 {
        Vec2 {
            x: self.y,
            y: Nm::new(-self.x.as_nm()),
        }
    }

    pub const fn is_zero(self) -> bool {
        self.x.is_zero() && self.y.is_zero()
    }
}

impl Sub for Point {
    type Output = Vec2;
    fn sub(self, rhs: Point) -> Vec2 {
        Vec2::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Add<Vec2> for Point {
    type Output = Point;
    fn add(self, rhs: Vec2) -> Point {
        Point::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub<Vec2> for Point {
    type Output = Point;
    fn sub(self, rhs: Vec2) -> Point {
        Point::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl AddAssign<Vec2> for Point {
    fn add_assign(&mut self, rhs: Vec2) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl SubAssign<Vec2> for Point {
    fn sub_assign(&mut self, rhs: Vec2) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

impl Mul<i64> for Vec2 {
    type Output = Vec2;
    fn mul(self, rhs: i64) -> Vec2 {
        Vec2::new(self.x * rhs, self.y * rhs)
    }
}

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.x, self.y)
    }
}

impl fmt::Display for Vec2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}, {}>", self.x, self.y)
    }
}

/// An axis-aligned bounding rectangle. Can also represent the empty set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Aabb {
    min: Point,
    max: Point,
}

impl Aabb {
    /// A rectangle that contains no point. Used as the initial value for `extend`.
    pub const EMPTY: Self = Self {
        min: Point {
            x: Nm::MAX,
            y: Nm::MAX,
        },
        max: Point {
            x: Nm::MIN,
            y: Nm::MIN,
        },
    };

    /// The smallest rectangle that contains two points. Their order does not matter.
    pub fn from_corners(a: Point, b: Point) -> Self {
        Self {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// A rectangle that contains a single point only.
    pub fn from_point(p: Point) -> Self {
        Self { min: p, max: p }
    }

    /// The smallest rectangle that contains a sequence of points.
    pub fn from_points(points: impl IntoIterator<Item = Point>) -> Self {
        points.into_iter().fold(Self::EMPTY, |a, p| a.extended(p))
    }

    pub const fn is_empty(self) -> bool {
        self.min.x.as_nm() > self.max.x.as_nm() || self.min.y.as_nm() > self.max.y.as_nm()
    }

    pub const fn min(self) -> Point {
        self.min
    }

    pub const fn max(self) -> Point {
        self.max
    }

    pub fn width(self) -> Nm {
        if self.is_empty() {
            Nm::ZERO
        } else {
            self.max.x - self.min.x
        }
    }

    pub fn height(self) -> Nm {
        if self.is_empty() {
            Nm::ZERO
        } else {
            self.max.y - self.min.y
        }
    }

    pub fn center(self) -> Point {
        self.min.midpoint(self.max)
    }

    /// Grows to contain the point.
    pub fn extended(self, p: Point) -> Self {
        if self.is_empty() {
            return Self::from_point(p);
        }
        Self {
            min: Point::new(self.min.x.min(p.x), self.min.y.min(p.y)),
            max: Point::new(self.max.x.max(p.x), self.max.y.max(p.y)),
        }
    }

    /// The smallest rectangle that contains both rectangles.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            min: Point::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Point::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    /// Grows by `margin` in every direction. Used for coarse hit tests that include clearance.
    pub fn inflated(self, margin: Nm) -> Self {
        if self.is_empty() {
            return self;
        }
        Self {
            min: Point::new(self.min.x - margin, self.min.y - margin),
            max: Point::new(self.max.x + margin, self.max.y + margin),
        }
    }

    /// Whether it contains the point (the boundary counts).
    pub fn contains(self, p: Point) -> bool {
        !self.is_empty()
            && p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
    }

    /// Whether it contains the other completely.
    pub fn contains_aabb(self, other: Self) -> bool {
        other.is_empty()
            || (!self.is_empty()
                && self.min.x <= other.min.x
                && self.min.y <= other.min.y
                && self.max.x >= other.max.x
                && self.max.y >= other.max.y)
    }

    /// Whether they intersect (touching boundaries count).
    pub fn intersects(self, other: Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
    }

    /// Returns the four corners counter-clockwise from the bottom-left.
    pub fn corners(self) -> [Point; 4] {
        [
            self.min,
            Point::new(self.max.x, self.min.y),
            self.max,
            Point::new(self.min.x, self.max.y),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    #[test]
    fn point_vector_algebra_type_checks() {
        let a = p("1", "2");
        let b = p("4", "6");
        let d: Vec2 = b - a;
        assert_eq!(d, Vec2::new(mm("3").unwrap(), mm("4").unwrap()));
        assert_eq!(a + d, b);
        assert_eq!(b - d, a);
    }

    #[test]
    fn distance_is_exact_in_squared_form() {
        let a = p("0", "0");
        let b = p("3", "4");
        // A 3-4-5 triangle. The squared distance is exact.
        assert_eq!(a.distance_sq(b), 25_000_000_000_000i128);
        assert_eq!(a.distance(b), mm("5").unwrap());
    }

    #[test]
    fn distance_truncates_when_not_a_whole_nanometre() {
        // 1nm x 1nm → √2 ≈ 1.414nm → truncated to 1nm
        let a = Point::from_nm(0, 0);
        let b = Point::from_nm(1, 1);
        assert_eq!(a.distance_sq(b), 2);
        assert_eq!(a.distance(b), Nm::new(1));
    }

    #[test]
    fn manhattan_and_chebyshev() {
        let a = p("0", "0");
        let b = p("3", "4");
        assert_eq!(a.manhattan_distance(b), mm("7").unwrap());
        assert_eq!(a.chebyshev_distance(b), mm("4").unwrap());
    }

    #[test]
    fn cross_product_sign_tells_turn_direction() {
        let right = Vec2::from_nm(1, 0);
        let up = Vec2::from_nm(0, 1);
        assert!(right.cross(up) > 0, "a left turn is positive");
        assert!(up.cross(right) < 0, "a right turn is negative");
        assert_eq!(right.cross(right), 0, "parallel is zero");
    }

    #[test]
    fn perpendicular_rotations_are_exact_and_invertible() {
        let v = Vec2::from_nm(1_234_567, -7_654_321);
        assert_eq!(v.perp_ccw().perp_cw(), v);
        // Four turns return to the start
        assert_eq!(v.perp_ccw().perp_ccw().perp_ccw().perp_ccw(), v);
        // The result of a 90° turn is perpendicular
        assert_eq!(v.dot(v.perp_ccw()), 0);
    }

    #[test]
    fn cross_product_does_not_overflow_at_board_scale() {
        // Even between the diagonal vectors of a 500mm square board, i128 has plenty of room
        let a = Vec2::from_nm(500_000_000, 500_000_000);
        let b = Vec2::from_nm(-500_000_000, 500_000_000);
        assert_eq!(a.cross(b), 500_000_000_000_000_000i128);
    }

    #[test]
    fn aabb_starts_empty_and_grows() {
        let mut bb = Aabb::EMPTY;
        assert!(bb.is_empty());
        assert_eq!(bb.width(), Nm::ZERO);
        bb = bb.extended(p("1", "1"));
        assert!(!bb.is_empty());
        assert_eq!(bb.width(), Nm::ZERO);
        bb = bb.extended(p("4", "5"));
        assert_eq!(bb.width(), mm("3").unwrap());
        assert_eq!(bb.height(), mm("4").unwrap());
    }

    #[test]
    fn aabb_covers_a_board_outline() {
        // A board outline with three corners cut off diagonally
        let outline = [
            p("-15", "-9.5"),
            p("-14.5", "-10"),
            p("15", "-10"),
            p("15", "6"),
            p("11", "10"),
            p("-11", "10"),
            p("-15", "6"),
        ];
        let bb = Aabb::from_points(outline);
        assert_eq!(bb.width(), mm("30").unwrap());
        assert_eq!(bb.height(), mm("20").unwrap());
        assert_eq!(bb.center(), p("0", "0"));
    }

    #[test]
    fn aabb_containment_and_intersection() {
        let a = Aabb::from_corners(p("0", "0"), p("10", "10"));
        let inside = Aabb::from_corners(p("2", "2"), p("3", "3"));
        let overlapping = Aabb::from_corners(p("5", "5"), p("15", "15"));
        let touching = Aabb::from_corners(p("10", "0"), p("20", "10"));
        let apart = Aabb::from_corners(p("11", "0"), p("20", "10"));

        assert!(a.contains(p("5", "5")));
        assert!(a.contains(p("0", "0")), "the boundary is contained");
        assert!(!a.contains(p("11", "5")));

        assert!(a.contains_aabb(inside));
        assert!(!a.contains_aabb(overlapping));
        assert!(a.intersects(overlapping));
        assert!(a.intersects(touching), "touching counts as intersecting");
        assert!(!a.intersects(apart));
    }

    #[test]
    fn aabb_inflate_models_clearance() {
        // Add a clearance of 0.2mm to a keepout whose boundary is at x=-9
        let keepout = Aabb::from_corners(p("-15", "-10"), p("-9", "10"));
        let inflated = keepout.inflated(mm("0.2").unwrap());
        assert_eq!(inflated.max().x, mm("-8.8").unwrap());
        assert!(inflated.contains(p("-8.9", "0")));
        assert!(!keepout.contains(p("-8.9", "0")));
    }

    #[test]
    fn empty_aabb_is_neutral_for_union() {
        let a = Aabb::from_corners(p("0", "0"), p("1", "1"));
        assert_eq!(Aabb::EMPTY.union(a), a);
        assert_eq!(a.union(Aabb::EMPTY), a);
        assert!(Aabb::EMPTY.union(Aabb::EMPTY).is_empty());
        assert!(!Aabb::EMPTY.intersects(a));
    }

    #[test]
    fn corners_are_counterclockwise() {
        let bb = Aabb::from_corners(p("0", "0"), p("2", "1"));
        let c = bb.corners();
        assert_eq!(c[0], p("0", "0"));
        assert_eq!(c[1], p("2", "0"));
        assert_eq!(c[2], p("2", "1"));
        assert_eq!(c[3], p("0", "1"));
        // When counter-clockwise, the cross product of three consecutive points is positive
        assert!((c[1] - c[0]).cross(c[2] - c[1]) > 0);
    }
}
