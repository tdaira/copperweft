//! Lengths in integer nanometres.
//!
//! Throughout the board, every coordinate and dimension is held as [`Nm`] (DESIGN.md, "Units and coordinates").
//! Because no `f64` is used, comparison, hashing and equality are deterministic,
//! and writing to Gerber (0.1 µm) or Excellon (1 µm) involves no rounding error.

use core::fmt;
use core::iter::Sum;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Rem, Sub, SubAssign};

use crate::decimal::{Decimal, DecimalError, div_round_half_away};

/// Nanometres per mm.
pub const NM_PER_MM: i64 = 1_000_000;
/// Nanometres per µm.
pub const NM_PER_UM: i64 = 1_000;
/// Nanometres per mil (1/1000 inch).
pub const NM_PER_MIL: i64 = 25_400;
/// Nanometres per inch.
pub const NM_PER_INCH: i64 = 25_400_000;

/// A unit of length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Unit {
    #[default]
    Mm,
    Um,
    Mil,
    Inch,
    Nm,
}

impl Unit {
    /// Nanometres per one of this unit.
    pub const fn nm_per_unit(self) -> i64 {
        match self {
            Unit::Mm => NM_PER_MM,
            Unit::Um => NM_PER_UM,
            Unit::Mil => NM_PER_MIL,
            Unit::Inch => NM_PER_INCH,
            Unit::Nm => 1,
        }
    }

    /// The suffix used for display and for writing out.
    pub const fn suffix(self) -> &'static str {
        match self {
            Unit::Mm => "mm",
            Unit::Um => "um",
            Unit::Mil => "mil",
            Unit::Inch => "in",
            Unit::Nm => "nm",
        }
    }

    /// Looks up a unit from its suffix. Case-insensitive.
    pub fn from_suffix(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "mm" => Some(Unit::Mm),
            "um" | "µm" => Some(Unit::Um),
            "mil" | "th" | "thou" => Some(Unit::Mil),
            "in" | "inch" | "\"" => Some(Unit::Inch),
            "nm" => Some(Unit::Nm),
            _ => None,
        }
    }
}

/// A length. The internal representation is integer nanometres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Nm(i64);

/// Why parsing a length failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LengthError {
    #[error("cannot read the numeric part: {0}")]
    Decimal(#[from] DecimalError),
    #[error("unrecognised unit {unit:?}")]
    UnknownUnit { unit: String },
    #[error("the value is outside the range that nanometres can represent")]
    OutOfRange,
}

impl Nm {
    pub const ZERO: Self = Self(0);
    pub const MIN: Self = Self(i64::MIN);
    pub const MAX: Self = Self(i64::MAX);

    /// Builds directly from a nanometre value.
    pub const fn new(nm: i64) -> Self {
        Self(nm)
    }

    /// The internal nanometre value.
    pub const fn as_nm(self) -> i64 {
        self.0
    }

    pub const fn abs(self) -> Self {
        Self(self.0.abs())
    }

    pub const fn signum(self) -> i64 {
        self.0.signum()
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub const fn min(self, other: Self) -> Self {
        if self.0 <= other.0 { self } else { other }
    }

    pub const fn max(self, other: Self) -> Self {
        if self.0 >= other.0 { self } else { other }
    }

    /// Builds exactly from a decimal notation and a unit. Does not go through floating point.
    pub fn from_decimal(value: Decimal, unit: Unit) -> Result<Self, LengthError> {
        let nm = value.scale_by(i128::from(unit.nm_per_unit()))?;
        i64::try_from(nm)
            .map(Self)
            .map_err(|_| LengthError::OutOfRange)
    }

    /// Reads a string such as `"1.27mm"`, `"50 mil"` or `"0.15"`.
    ///
    /// When the unit is omitted, `default_unit` is used.
    pub fn parse(s: &str, default_unit: Unit) -> Result<Self, LengthError> {
        let s = s.trim();
        // Find the boundary between the numeric part and the unit part. Only characters that can appear in the numeric part are consumed as the number.
        let split = s
            .find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+' | '_' | ','))
            .unwrap_or(s.len());
        let (number, suffix) = s.split_at(split);
        let suffix = suffix.trim();

        let unit = if suffix.is_empty() {
            default_unit
        } else {
            Unit::from_suffix(suffix).ok_or_else(|| LengthError::UnknownUnit {
                unit: suffix.to_owned(),
            })?
        };

        Self::from_decimal(Decimal::parse(number.trim())?, unit)
    }

    /// Returns the value in the given unit as an `f64`. **For display and drawing only.**
    ///
    /// Do not use it for geometric operations: it introduces rounding error.
    pub fn to_f64(self, unit: Unit) -> f64 {
        // i64 → f64 loses precision beyond 2^53 nm (about 9007 km),
        // but board dimensions can never reach that.
        #[allow(clippy::cast_precision_loss)]
        {
            self.0 as f64 / unit.nm_per_unit() as f64
        }
    }

    /// Returns the integer value rounded to the given unit (half away from zero).
    ///
    /// Used to write Gerber / Excellon coordinates.
    pub fn to_unit_rounded(self, unit: Unit) -> i64 {
        let rounded = div_round_half_away(i128::from(self.0), i128::from(unit.nm_per_unit()));
        i64::try_from(rounded).expect("value in range")
    }

    /// Rounds to a multiple of `grid` (half away from zero).
    pub fn snap_to(self, grid: Nm) -> Self {
        if grid.0 <= 0 {
            return self;
        }
        let n = div_round_half_away(i128::from(self.0), i128::from(grid.0));
        Self(i64::try_from(n * i128::from(grid.0)).expect("snapped value in range"))
    }
}

/// Turns a decimal literal such as `1.27` into an `Nm`, read as mm.
///
/// Where a compile-time constant is wanted, use [`Nm::new`] directly.
pub fn mm(value: &str) -> Result<Nm, LengthError> {
    Nm::from_decimal(Decimal::parse(value)?, Unit::Mm)
}

/// Turns a decimal literal such as `50` into an `Nm`, read as mil.
pub fn mil(value: &str) -> Result<Nm, LengthError> {
    Nm::from_decimal(Decimal::parse(value)?, Unit::Mil)
}

impl fmt::Display for Nm {
    /// mm notation by default. `{:#}` gives the raw nanometre value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            return write!(f, "{}nm", self.0);
        }
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let nm_per_mm = NM_PER_MM.unsigned_abs();
        let int_part = abs / nm_per_mm;
        let frac_part = abs % nm_per_mm;
        // Drop trailing zeros to make it easier to read. 1_270_000nm → "1.27mm"
        let frac = format!("{frac_part:06}");
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() {
            write!(f, "{sign}{int_part}mm")
        } else {
            write!(f, "{sign}{int_part}.{frac}mm")
        }
    }
}

impl Add for Nm {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl Sub for Nm {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl Neg for Nm {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Mul<i64> for Nm {
    type Output = Self;
    fn mul(self, rhs: i64) -> Self {
        Self(self.0 * rhs)
    }
}

impl Mul<Nm> for i64 {
    type Output = Nm;
    fn mul(self, rhs: Nm) -> Nm {
        Nm(self * rhs.0)
    }
}

impl Div<i64> for Nm {
    type Output = Self;
    /// Rounding is half away from zero, so that midpoints are not systematically truncated.
    fn div(self, rhs: i64) -> Self {
        assert!(rhs != 0, "division by zero");
        let n = div_round_half_away(
            i128::from(self.0) * rhs.signum() as i128,
            i128::from(rhs.abs()),
        );
        Self(i64::try_from(n).expect("quotient in range"))
    }
}

/// Dividing a length by a length returns a dimensionless ratio.
impl Div<Nm> for Nm {
    type Output = f64;
    fn div(self, rhs: Nm) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        {
            self.0 as f64 / rhs.0 as f64
        }
    }
}

impl Rem for Nm {
    type Output = Self;
    fn rem(self, rhs: Self) -> Self {
        Self(self.0 % rhs.0)
    }
}

impl AddAssign for Nm {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}

impl SubAssign for Nm {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 -= rhs.0;
    }
}

impl Sum for Nm {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Nm::ZERO, |a, b| a + b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversion_factors_are_exact() {
        assert_eq!(Unit::Inch.nm_per_unit(), Unit::Mil.nm_per_unit() * 1000);
        assert_eq!(Unit::Mm.nm_per_unit(), Unit::Um.nm_per_unit() * 1000);
        // 1 inch = exactly 25.4 mm
        assert_eq!(NM_PER_INCH, NM_PER_MM * 254 / 10);
    }

    #[test]
    fn parses_with_explicit_units() {
        assert_eq!(Nm::parse("1.27mm", Unit::Mm).unwrap(), Nm::new(1_270_000));
        assert_eq!(Nm::parse("50mil", Unit::Mm).unwrap(), Nm::new(1_270_000));
        assert_eq!(Nm::parse("0.05in", Unit::Mm).unwrap(), Nm::new(1_270_000));
        assert_eq!(
            Nm::parse("1270000nm", Unit::Mm).unwrap(),
            Nm::new(1_270_000)
        );
        // Check 50mil == 1.27mm by a different route
        assert_eq!(
            Nm::parse("50mil", Unit::Mm).unwrap(),
            Nm::parse("1.27mm", Unit::Mm).unwrap()
        );
    }

    #[test]
    fn parses_with_whitespace_and_case() {
        assert_eq!(
            Nm::parse(" 1.27 mm ", Unit::Mm).unwrap(),
            Nm::new(1_270_000)
        );
        assert_eq!(Nm::parse("50 MIL", Unit::Mm).unwrap(), Nm::new(1_270_000));
        assert_eq!(Nm::parse("1.27MM", Unit::Mm).unwrap(), Nm::new(1_270_000));
    }

    #[test]
    fn falls_back_to_default_unit() {
        assert_eq!(Nm::parse("1.27", Unit::Mm).unwrap(), Nm::new(1_270_000));
        assert_eq!(Nm::parse("50", Unit::Mil).unwrap(), Nm::new(1_270_000));
    }

    #[test]
    fn rejects_unknown_units() {
        let err = Nm::parse("1.27furlong", Unit::Mm).unwrap_err();
        assert!(matches!(err, LengthError::UnknownUnit { .. }));
    }

    #[test]
    fn reads_values_as_fabrication_files_write_them() {
        // A Gerber aperture definition such as %ADD10C,0.055000*%
        assert_eq!(mm("0.055000").unwrap(), Nm::new(55_000));
        // A width given down to the nanometre
        assert_eq!(mm("0.125063").unwrap(), Nm::new(125_063));
        // Pick-and-place coordinates, two decimal places
        assert_eq!(mm("11.25").unwrap(), Nm::new(11_250_000));
        assert_eq!(mm("-9.75").unwrap(), Nm::new(-9_750_000));
        // An Excellon tool diameter such as T1C0.450
        assert_eq!(mm("0.450").unwrap(), Nm::new(450_000));
        // A coordinate on the 0.1 inch grid
        assert_eq!(mm("-7.62").unwrap(), Nm::new(-7_620_000));
    }

    #[test]
    fn rounds_to_output_units_without_drift() {
        // Gerber %FSLAX34Y34% + %MOMM% has a step of 0.1 µm = 100 nm
        let x = mm("-15.2400").unwrap();
        assert_eq!(x.as_nm(), -15_240_000);
        assert_eq!(x.to_unit_rounded(Unit::Nm) / 100, -152_400);
        // Excellon METRIC,TZ,000.000 has a step of 1 µm
        let x = mm("12.700").unwrap();
        assert_eq!(x.to_unit_rounded(Unit::Um), 12_700);
    }

    #[test]
    fn arithmetic_is_exact() {
        let a = mm("1.5").unwrap();
        let b = mm("0.75").unwrap();
        assert_eq!(a + b, mm("2.25").unwrap());
        assert_eq!(a - b, mm("0.75").unwrap());
        assert_eq!(a * 2, mm("3").unwrap());
        assert_eq!(2 * a, mm("3").unwrap());
        assert_eq!(a / 2, mm("0.75").unwrap());
        assert_eq!(-a, mm("-1.5").unwrap());
        assert!((a / b - 2.0).abs() < 1e-12);
    }

    #[test]
    fn division_rounds_symmetrically() {
        // 3 nm divided by 2 is 1.5 → 2 (away from zero)
        assert_eq!(Nm::new(3) / 2, Nm::new(2));
        assert_eq!(Nm::new(-3) / 2, Nm::new(-2));
        assert_eq!(Nm::new(3) / -2, Nm::new(-2));
        assert_eq!(Nm::new(-3) / -2, Nm::new(2));
    }

    #[test]
    fn sums_and_orders() {
        let lengths = [mm("1").unwrap(), mm("2").unwrap(), mm("0.5").unwrap()];
        assert_eq!(lengths.iter().copied().sum::<Nm>(), mm("3.5").unwrap());
        assert_eq!(lengths.iter().copied().max().unwrap(), mm("2").unwrap());
        assert_eq!(lengths.iter().copied().min().unwrap(), mm("0.5").unwrap());
    }

    #[test]
    fn snaps_to_grid() {
        let grid = mm("0.1").unwrap();
        assert_eq!(mm("1.24").unwrap().snap_to(grid), mm("1.2").unwrap());
        assert_eq!(mm("1.26").unwrap().snap_to(grid), mm("1.3").unwrap());
        assert_eq!(mm("-1.26").unwrap().snap_to(grid), mm("-1.3").unwrap());
        // A grid of 0 or less passes the value through unchanged
        assert_eq!(mm("1.24").unwrap().snap_to(Nm::ZERO), mm("1.24").unwrap());
    }

    #[test]
    fn displays_readably() {
        assert_eq!(mm("1.27").unwrap().to_string(), "1.27mm");
        assert_eq!(mm("-1.27").unwrap().to_string(), "-1.27mm");
        assert_eq!(mm("3").unwrap().to_string(), "3mm");
        assert_eq!(Nm::ZERO.to_string(), "0mm");
        assert_eq!(mm("0.125063").unwrap().to_string(), "0.125063mm");
        assert_eq!(format!("{:#}", mm("1.27").unwrap()), "1270000nm");
    }

    #[test]
    fn display_round_trips_through_parse() {
        for s in ["0.055", "0.125063", "11.25", "-9.75", "0.45", "-7.62"] {
            let v = mm(s).unwrap();
            assert_eq!(Nm::parse(&v.to_string(), Unit::Mm).unwrap(), v, "{s}");
        }
    }

    #[test]
    fn board_extents_fit_comfortably() {
        // A small board is 30 x 20 mm. i64 nm can represent up to ±9.2e9 m.
        let w = mm("30").unwrap();
        let h = mm("20").unwrap();
        assert_eq!(w.as_nm(), 30_000_000);
        assert_eq!(h.as_nm(), 20_000_000);
        assert!(Nm::MAX.as_nm() / NM_PER_MM > 1_000_000_000);
    }
}
