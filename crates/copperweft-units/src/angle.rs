//! Angles in millidegrees.
//!
//! In practice a component's rotation is almost always 0/90/180/270°, and most pad rotations
//! inside a footprint are in 45° steps. Held as integer millidegrees, `90° * 4 == 360°` holds exactly,
//! and rotating back and forth never shifts the angle.

use core::fmt;
use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use crate::decimal::{Decimal, DecimalError, div_round_half_away};

/// Millidegrees per degree.
pub const MDEG_PER_DEG: i32 = 1_000;
/// Millidegrees in a full turn.
pub const FULL_TURN_MDEG: i32 = 360 * MDEG_PER_DEG;

/// An angle. The internal representation is integer millidegrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Angle(i32);

/// Why parsing an angle failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AngleError {
    #[error("cannot read the angle: {0}")]
    Decimal(#[from] DecimalError),
    #[error("the angle is outside the range that millidegrees can represent")]
    OutOfRange,
}

impl Angle {
    pub const ZERO: Self = Self(0);
    pub const DEG_45: Self = Self(45 * MDEG_PER_DEG);
    pub const DEG_90: Self = Self(90 * MDEG_PER_DEG);
    pub const DEG_180: Self = Self(180 * MDEG_PER_DEG);
    pub const DEG_270: Self = Self(270 * MDEG_PER_DEG);
    pub const FULL_TURN: Self = Self(FULL_TURN_MDEG);

    /// Builds directly from millidegrees.
    pub const fn from_mdeg(mdeg: i32) -> Self {
        Self(mdeg)
    }

    /// Builds from integer degrees.
    pub const fn from_deg(deg: i32) -> Self {
        Self(deg * MDEG_PER_DEG)
    }

    pub const fn as_mdeg(self) -> i32 {
        self.0
    }

    /// Returns degrees as an `f64`. **For display and drawing only.**
    pub fn to_deg_f64(self) -> f64 {
        f64::from(self.0) / f64::from(MDEG_PER_DEG)
    }

    /// Returns radians. Use only immediately before a trigonometric function.
    pub fn to_radians(self) -> f64 {
        self.to_deg_f64().to_radians()
    }

    /// Reads a decimal notation such as `"90"` or `"22.5"` as degrees.
    pub fn parse_deg(s: &str) -> Result<Self, AngleError> {
        let value = Decimal::parse(s.trim())?;
        let mdeg = value.scale_by(i128::from(MDEG_PER_DEG))?;
        i32::try_from(mdeg)
            .map(Self)
            .map_err(|_| AngleError::OutOfRange)
    }

    /// Normalises to `[0, 360)`.
    pub const fn normalized(self) -> Self {
        let m = self.0 % FULL_TURN_MDEG;
        Self(if m < 0 { m + FULL_TURN_MDEG } else { m })
    }

    /// Normalises to `(-180, 180]`. Used to represent a difference between angles.
    pub const fn normalized_signed(self) -> Self {
        let m = self.normalized().0;
        Self(if m > FULL_TURN_MDEG / 2 {
            m - FULL_TURN_MDEG
        } else {
            m
        })
    }

    /// Whether this is a multiple of 90°. Used to validate footprint placement.
    pub const fn is_orthogonal(self) -> bool {
        self.normalized().0 % Self::DEG_90.0 == 0
    }

    /// Whether this is a multiple of 45°.
    pub const fn is_octilinear(self) -> bool {
        self.normalized().0 % Self::DEG_45.0 == 0
    }

    /// Rounds to a multiple of `step` (half away from zero).
    pub fn snap_to(self, step: Angle) -> Self {
        if step.0 <= 0 {
            return self;
        }
        let n = div_round_half_away(i128::from(self.0), i128::from(step.0));
        let snapped = n * i128::from(step.0);
        Self(i32::try_from(snapped).expect("snapped angle in range")).normalized()
    }
}

impl fmt::Display for Angle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let mdeg_per_deg = MDEG_PER_DEG.unsigned_abs();
        let int_part = abs / mdeg_per_deg;
        let frac_part = abs % mdeg_per_deg;
        let frac = format!("{frac_part:03}");
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() {
            write!(f, "{sign}{int_part}\u{b0}")
        } else {
            write!(f, "{sign}{int_part}.{frac}\u{b0}")
        }
    }
}

impl Add for Angle {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl Sub for Angle {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl Neg for Angle {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Mul<i32> for Angle {
    type Output = Self;
    fn mul(self, rhs: i32) -> Self {
        Self(self.0 * rhs)
    }
}

impl Mul<Angle> for i32 {
    type Output = Angle;
    fn mul(self, rhs: Angle) -> Angle {
        Angle(self * rhs.0)
    }
}

impl AddAssign for Angle {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}

impl SubAssign for Angle {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 -= rhs.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_compose_exactly() {
        // An equality that is hard to guarantee with f64 degrees. With integer millidegrees it is exact.
        assert_eq!(Angle::DEG_90 + Angle::DEG_90, Angle::DEG_180);
        assert_eq!(Angle::DEG_270 + Angle::DEG_90, Angle::FULL_TURN);
        assert_eq!(Angle::DEG_90 * 4, Angle::FULL_TURN);
        assert_eq!(Angle::FULL_TURN.normalized(), Angle::ZERO);
        assert_eq!(Angle::DEG_45 + Angle::DEG_45, Angle::DEG_90);
    }

    #[test]
    fn parses_placement_rotations() {
        // Rotation values in the form a pick-and-place file writes them
        for (s, expect) in [
            ("0.00", Angle::ZERO),
            ("90.00", Angle::DEG_90),
            ("180.00", Angle::DEG_180),
            ("270.00", Angle::DEG_270),
        ] {
            assert_eq!(Angle::parse_deg(s).unwrap(), expect, "{s}");
        }
        // The 22.5° that appears in the aperture macro OC8
        assert_eq!(Angle::parse_deg("22.5").unwrap(), Angle::from_mdeg(22_500));
    }

    #[test]
    fn normalizes_into_range() {
        assert_eq!(Angle::from_deg(370).normalized(), Angle::from_deg(10));
        assert_eq!(Angle::from_deg(-10).normalized(), Angle::from_deg(350));
        assert_eq!(Angle::from_deg(-370).normalized(), Angle::from_deg(350));
        assert_eq!(Angle::from_deg(720).normalized(), Angle::ZERO);
    }

    #[test]
    fn normalizes_signed_for_deltas() {
        assert_eq!(
            Angle::from_deg(350).normalized_signed(),
            Angle::from_deg(-10)
        );
        assert_eq!(Angle::from_deg(180).normalized_signed(), Angle::DEG_180);
        assert_eq!(
            Angle::from_deg(181).normalized_signed(),
            Angle::from_deg(-179)
        );
        assert_eq!(
            Angle::from_deg(-10).normalized_signed(),
            Angle::from_deg(-10)
        );
    }

    #[test]
    fn classifies_orthogonal_and_octilinear() {
        assert!(Angle::ZERO.is_orthogonal());
        assert!(Angle::DEG_270.is_orthogonal());
        assert!(!Angle::DEG_45.is_orthogonal());
        assert!(Angle::DEG_45.is_octilinear());
        assert!(Angle::DEG_90.is_octilinear());
        assert!(!Angle::from_mdeg(22_500).is_octilinear());
    }

    #[test]
    fn snaps_to_step() {
        assert_eq!(Angle::from_deg(44).snap_to(Angle::DEG_90), Angle::ZERO);
        assert_eq!(Angle::from_deg(46).snap_to(Angle::DEG_90), Angle::DEG_90);
        assert_eq!(Angle::from_deg(44).snap_to(Angle::DEG_45), Angle::DEG_45);
        assert_eq!(Angle::from_deg(-46).snap_to(Angle::DEG_90), Angle::DEG_270);
    }

    #[test]
    fn displays_readably() {
        assert_eq!(Angle::DEG_90.to_string(), "90°");
        assert_eq!(Angle::from_mdeg(22_500).to_string(), "22.5°");
        assert_eq!(Angle::ZERO.to_string(), "0°");
        assert_eq!(Angle::from_deg(-90).to_string(), "-90°");
    }

    #[test]
    fn converts_to_radians() {
        assert!((Angle::DEG_180.to_radians() - core::f64::consts::PI).abs() < 1e-12);
        assert!((Angle::DEG_90.to_radians() - core::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }
}
