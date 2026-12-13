//! Rigid transforms (mirror → rotate → translate).
//!
//! The transform that moves a footprint's local coordinates into board coordinates. The order of application is fixed as
//!
//! ```text
//! basis(p) = translation + rotate(mirror(p))
//! ```
//!
//! Mounting on the back side corresponds to the mirror, the component's orientation to the rotation, and the placement coordinates to the translation.
//!
//! # Rotations in 90° steps are exact
//!
//! Components are almost always placed at 0/90/180/270°.
//! An orthogonal rotation is only a swap of coordinates and a sign flip, so it **can be computed exactly in integers**,
//! and transforming back and forth does not move a coordinate by even 1 nm. This is
//! the precondition for "redoing placement does not break a person's corrections" (DESIGN.md, "Placement").
//!
//! Diagonal rotations such as 45° involve irrational numbers, so rounding comes in. [`Transform::is_exact`] tells them apart.

use copperweft_units::{Angle, Nm};

use crate::point::{Aabb, Point, Vec2};

/// The mirror axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Mirror {
    #[default]
    None,
    /// Flips across the X axis (`y → -y`). Corresponds to turning the board over.
    AcrossX,
    /// Flips across the Y axis (`x → -x`).
    AcrossY,
}

impl Mirror {
    pub fn apply(self, v: Vec2) -> Vec2 {
        match self {
            Mirror::None => v,
            Mirror::AcrossX => Vec2::new(v.x, -v.y),
            Mirror::AcrossY => Vec2::new(-v.x, v.y),
        }
    }

    /// A mirror is its own inverse.
    pub const fn inverse(self) -> Self {
        self
    }

    pub const fn is_mirrored(self) -> bool {
        !matches!(self, Mirror::None)
    }
}

/// A composition of mirror, rotation and translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Transform {
    pub mirror: Mirror,
    pub rotation: Angle,
    pub translation: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        mirror: Mirror::None,
        rotation: Angle::ZERO,
        translation: Vec2::ZERO,
    };

    /// Translation only.
    pub const fn translate(translation: Vec2) -> Self {
        Self {
            mirror: Mirror::None,
            rotation: Angle::ZERO,
            translation,
        }
    }

    /// Rotation about the origin only.
    pub const fn rotate(rotation: Angle) -> Self {
        Self {
            mirror: Mirror::None,
            rotation,
            translation: Vec2::ZERO,
        }
    }

    /// A component placement. One line of a pick-and-place file corresponds to this directly.
    pub const fn placement(at: Point, rotation: Angle, mirror: Mirror) -> Self {
        Self {
            mirror,
            rotation,
            translation: at.to_vec(),
        }
    }

    /// Whether this transform involves no rounding. True when the rotation is a multiple of 90°.
    pub fn is_exact(self) -> bool {
        self.rotation.is_orthogonal()
    }

    /// Applies to a displacement (translation has no effect).
    pub fn apply_vec(self, v: Vec2) -> Vec2 {
        rotate_vec(self.mirror.apply(v), self.rotation)
    }

    /// Applies to a position.
    pub fn apply(self, p: Point) -> Point {
        (self.apply_vec(p.to_vec()) + self.translation).to_point()
    }

    /// The inverse transform.
    ///
    /// The inverse of `basis(p) = R(M(p)) + t` is `p = M(R⁻¹(q - t))`,
    /// which does not fit the form "mirror → rotate → translate" as it stands.
    /// When there is a mirror, flipping the sign of the rotation angle brings it back to the same form.
    pub fn inverse(self) -> Self {
        // The inverse of R(M(p)) is M⁻¹(R⁻¹(q)). Swapping M and R flips the sign of the rotation angle:
        //   M(R⁻¹(q)) = R(M(q))  (when M is an axis mirror)
        // Therefore M⁻¹R⁻¹ = M R⁻¹ = R M.
        let rotation = if self.mirror.is_mirrored() {
            self.rotation
        } else {
            -self.rotation
        };
        let inv = Self {
            mirror: self.mirror.inverse(),
            rotation,
            translation: Vec2::ZERO,
        };
        Self {
            mirror: inv.mirror,
            rotation: inv.rotation,
            translation: -inv.apply_vec(self.translation),
        }
    }

    /// Returns the transform that applies `self` and then `next`.
    ///
    /// To avoid rounding, the composition is re-expressed through "the image of a reference point" and not through matrices.
    /// When both rotations are orthogonal, the result is exact too.
    pub fn then(self, next: Transform) -> Transform {
        let (mirror, rotation) = match (self.mirror.is_mirrored(), next.mirror.is_mirrored()) {
            // An even number of mirrors cancels out. An odd number leaves one.
            (false, false) => (Mirror::None, self.rotation + next.rotation),
            (true, false) => (self.mirror, self.rotation + next.rotation),
            (false, true) => (next.mirror, next.rotation - self.rotation),
            (true, true) => (Mirror::None, next.rotation - self.rotation),
        };
        Transform {
            mirror,
            rotation,
            translation: next.apply_vec(self.translation) + next.translation,
        }
    }

    /// The smallest axis-aligned rectangle that contains the image of the rectangle.
    pub fn apply_aabb(self, bb: Aabb) -> Aabb {
        if bb.is_empty() {
            return bb;
        }
        Aabb::from_points(bb.corners().map(|c| self.apply(c)))
    }
}

/// Rotates a vector about the origin. Multiples of 90° are exact; anything else is rounded.
fn rotate_vec(v: Vec2, angle: Angle) -> Vec2 {
    let normalized = angle.normalized();
    if normalized == Angle::ZERO {
        return v;
    }
    if normalized == Angle::DEG_90 {
        return Vec2::new(-v.y, v.x);
    }
    if normalized == Angle::DEG_180 {
        return Vec2::new(-v.x, -v.y);
    }
    if normalized == Angle::DEG_270 {
        return Vec2::new(v.y, -v.x);
    }

    // A diagonal rotation involves irrational numbers, so go through f64 and round to the nearest nanometre.
    let (sin, cos) = normalized.to_radians().sin_cos();
    let x = v.x.to_f64(copperweft_units::Unit::Nm);
    let y = v.y.to_f64(copperweft_units::Unit::Nm);
    Vec2::new(
        Nm::new(round_f64(x * cos - y * sin)),
        Nm::new(round_f64(x * sin + y * cos)),
    )
}

fn round_f64(v: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    {
        v.round() as i64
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
    fn identity_changes_nothing() {
        let pt = p("11.25", "-9.75");
        assert_eq!(Transform::IDENTITY.apply(pt), pt);
    }

    #[test]
    fn orthogonal_rotations_are_exact() {
        let pt = p("3", "1");
        assert_eq!(Transform::rotate(Angle::DEG_90).apply(pt), p("-1", "3"));
        assert_eq!(Transform::rotate(Angle::DEG_180).apply(pt), p("-3", "-1"));
        assert_eq!(Transform::rotate(Angle::DEG_270).apply(pt), p("1", "-3"));
        assert_eq!(Transform::rotate(Angle::from_deg(360)).apply(pt), pt);
    }

    #[test]
    fn four_quarter_turns_return_to_origin_exactly() {
        // With off-grid coordinates, check that not even 1nm of rounding accumulates
        let r = Transform::rotate(Angle::DEG_90);
        for pt in [
            p("11.25", "-9.75"),
            p("-6.5", "-3.2"),
            p("0.15", "8.4"),
            p("-12.001", "8.125063"),
        ] {
            assert_eq!(r.apply(r.apply(r.apply(r.apply(pt)))), pt, "{pt}");
        }
    }

    #[test]
    fn every_orthogonal_placement_round_trips_exactly() {
        // Placements as a pick-and-place file holds them. Placement → inverse transform returns the original local coordinates.
        let placements = [
            ("11.25", "-9.75", 0),
            ("7.4", "-6.35", 180),
            ("-3.3", "-5.1", 90),
            ("9.05", "-8.2", 270),
            ("-6.5", "-3.2", 270),
            ("0.15", "8.4", 90),
        ];
        let local = p("0.35", "-0.175"); // roughly the centre of an 0603 pad
        for (x, y, deg) in placements {
            let t = Transform::placement(p(x, y), Angle::from_deg(deg), Mirror::None);
            assert!(t.is_exact());
            let world = t.apply(local);
            assert_eq!(t.inverse().apply(world), local, "{x},{y} rot{deg}");
        }
    }

    #[test]
    fn mirrored_placements_round_trip_exactly() {
        let local = p("0.35", "-0.175");
        for deg in [0, 90, 180, 270] {
            for mirror in [Mirror::AcrossX, Mirror::AcrossY] {
                let t = Transform::placement(p("-6.5", "-3.2"), Angle::from_deg(deg), mirror);
                let world = t.apply(local);
                assert_eq!(t.inverse().apply(world), local, "rot{deg} {mirror:?}");
            }
        }
    }

    #[test]
    fn mirror_across_x_negates_y() {
        let t = Transform {
            mirror: Mirror::AcrossX,
            rotation: Angle::ZERO,
            translation: Vec2::ZERO,
        };
        assert_eq!(t.apply(p("3", "1")), p("3", "-1"));
    }

    #[test]
    fn mirror_then_rotate_order_matters() {
        // Pin down that the order is mirror → rotate. The opposite order gives a different result.
        let t = Transform {
            mirror: Mirror::AcrossX,
            rotation: Angle::DEG_90,
            translation: Vec2::ZERO,
        };
        // (3,1) --mirror--> (3,-1) --rot90--> (1,3)
        assert_eq!(t.apply(p("3", "1")), p("1", "3"));
    }

    #[test]
    fn translation_is_applied_last() {
        let t = Transform {
            mirror: Mirror::None,
            rotation: Angle::DEG_90,
            translation: Vec2::new(mm("10").unwrap(), mm("20").unwrap()),
        };
        // (3,1) --rot90--> (-1,3) --translate--> (9,23)
        assert_eq!(t.apply(p("3", "1")), p("9", "23"));
    }

    #[test]
    fn composition_matches_sequential_application() {
        let a = Transform::placement(p("1", "2"), Angle::DEG_90, Mirror::None);
        let b = Transform::placement(p("-3", "5"), Angle::DEG_180, Mirror::None);
        let composed = a.then(b);
        for pt in [p("0", "0"), p("3", "1"), p("-7.5", "2.25")] {
            assert_eq!(composed.apply(pt), b.apply(a.apply(pt)), "{pt}");
        }
    }

    #[test]
    fn composition_with_mirrors_matches_sequential_application() {
        for m1 in [Mirror::None, Mirror::AcrossX] {
            for m2 in [Mirror::None, Mirror::AcrossX] {
                for d1 in [0, 90, 180, 270] {
                    for d2 in [0, 90, 270] {
                        let a = Transform::placement(p("1", "2"), Angle::from_deg(d1), m1);
                        let b = Transform::placement(p("-3", "5"), Angle::from_deg(d2), m2);
                        let composed = a.then(b);
                        let pt = p("3", "1");
                        assert_eq!(
                            composed.apply(pt),
                            b.apply(a.apply(pt)),
                            "{m1:?}/{d1} then {m2:?}/{d2}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn inverse_undoes_translation_only_transforms() {
        let t = Transform::translate(Vec2::new(mm("5").unwrap(), mm("-3").unwrap()));
        let pt = p("1.5", "2.5");
        assert_eq!(t.inverse().apply(t.apply(pt)), pt);
    }

    #[test]
    fn oblique_rotation_is_flagged_inexact_but_bounded() {
        let t = Transform::rotate(Angle::DEG_45);
        assert!(!t.is_exact(), "45° is not exact");
        // Even so, the error stays at the nanometre level: eight 45° turns make one full turn
        let pt = p("10", "0");
        let mut q = pt;
        for _ in 0..8 {
            q = t.apply(q);
        }
        let drift = (q - pt).length();
        assert!(drift <= Nm::new(8), "drift {drift} should be within 8nm");
    }

    #[test]
    fn aabb_transform_covers_rotated_box() {
        let bb = Aabb::from_corners(p("0", "0"), p("4", "2"));
        let rotated = Transform::rotate(Angle::DEG_90).apply_aabb(bb);
        assert_eq!(rotated, Aabb::from_corners(p("-2", "0"), p("0", "4")));
        // Width and height swap
        assert_eq!(rotated.width(), bb.height());
        assert_eq!(rotated.height(), bb.width());
    }

    #[test]
    fn empty_aabb_survives_transform() {
        assert!(
            Transform::rotate(Angle::DEG_90)
                .apply_aabb(Aabb::EMPTY)
                .is_empty()
        );
    }
}
