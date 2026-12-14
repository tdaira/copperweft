//! The 2D geometry kernel of Copperweft.
//!
//! Every coordinate is a [`copperweft_units::Nm`] (integer nanometres). Orientation, intersection and inside/outside tests are
//! **decided exactly by i128 integer arithmetic alone**, so the contradictions that floating-point predicates produce
//! (such as "b is to the left seen from a, and a is also to the left seen from b") cannot occur in principle.
//!
//! This is the foundation of autorouting, DRC and zone fill. When predicates contradict each other, polygon operations break,
//! and the result is a bug whose cause is extremely hard to pin down.
//!
//! # Exact APIs and rounding APIs
//!
//! Tests are exact; values are returned rounded. The names distinguish them so they are not mixed up.
//!
//! | Purpose | API | Exactness |
//! |------|-----|-------|
//! | DRC clearance violation | [`Segment::violates_clearance`] | **exact** |
//! | Comparing a distance with a threshold | [`Segment::distance_cmp`], [`Segment::distance_cmp_segment`] | **exact** |
//! | Intersection test | [`Segment::intersects`], [`Contour::intersects_segment`] | **exact** |
//! | Inside/outside test | [`Contour::contains_point`], [`Polygon::contains_point`] | **exact** |
//! | Orientation test | [`orient2d`] | **exact** |
//! | Area | [`Contour::signed_area_2x`] | **exact** (returned still doubled) |
//! | Distance value | [`Segment::distance_to_point`], [`Vec2::length`] | truncated (for display) |
//! | Intersection coordinates | [`Segment::intersection`] | rounded to the nearest nm |
//!
//! ```
//! use copperweft_geom::{Contour, Containment, Point, Segment};
//! use copperweft_units::mm;
//!
//! let a = Segment::new(Point::from_nm(0, 0), Point::from_nm(10_000_000, 0));
//! let b = Segment::new(Point::from_nm(0, 280_000), Point::from_nm(10_000_000, 280_000));
//!
//! // 0.28mm between centre lines — the test is exact and involves no square root.
//! // For two tracks of width 0.15mm, the required centre-to-centre distance is 0.13(clearance) + 0.075 + 0.075 = 0.28mm.
//! assert!(!a.violates_clearance(b, mm("0.28")?), "exactly meeting it is not a violation");
//! assert!(a.violates_clearance(b, mm("0.280001")?), "even 1nm short is a violation");
//!
//! // The inside/outside test is exact too. The boundary is distinguished from Inside.
//! let square = Contour::from_points([
//!     Point::from_nm(0, 0),
//!     Point::from_nm(2_000_000, 0),
//!     Point::from_nm(2_000_000, 2_000_000),
//!     Point::from_nm(0, 2_000_000),
//! ]);
//! assert_eq!(square.contains_point(Point::from_nm(1_000_000, 1_000_000)), Containment::Inside);
//! assert_eq!(square.contains_point(Point::from_nm(0, 0)), Containment::Boundary);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod boolean;
mod contour;
mod point;
mod predicates;
mod segment;
mod transform;
mod triangulate;

pub use boolean::{
    CapStyle, FillRule, JoinStyle, Prepared, difference, intersection, offset, polygons_touch,
    shapes_touch, stroke_open, stroke_segment, union, union_all, xor,
};
pub use contour::{Containment, Contour, Polygon};
pub use point::{Aabb, Point, Vec2};
pub use predicates::{Orientation, cross_at, is_on_segment, isqrt_ceil_i128, isqrt_i128, orient2d};
pub use segment::Segment;
pub use transform::{Mirror, Transform};
pub use triangulate::{Triangle, triangulate};
