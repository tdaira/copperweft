//! Decimal parsing that never goes through floating point.
//!
//! In a CAD kernel, reading `"0.125063mm"` through `f64` can be off by 1 nm for some values.
//! Board data ends up as files with integer coordinates (Gerber / Excellon),
//! so it matters that no error is introduced at the point of entry.
//!
//! Here a decimal notation is held exactly as the rational `mantissa / 10^scale`,
//! and everything up to unit conversion is done in integer arithmetic alone.

use core::fmt;

/// A value that represents a decimal notation exactly. `value == mantissa / 10^scale`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    mantissa: i128,
    scale: u32,
}

/// Why parsing a decimal number failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecimalError {
    #[error("the number is empty")]
    Empty,
    #[error("the number contains the character {ch:?}, which cannot be read as part of a number")]
    InvalidChar { ch: char },
    #[error("the number has more than one decimal point")]
    MultipleDots,
    #[error("the number has too many digits")]
    Overflow,
}

impl Decimal {
    /// Builds `mantissa / 10^scale` directly.
    pub const fn new(mantissa: i128, scale: u32) -> Self {
        Self { mantissa, scale }
    }

    pub const fn mantissa(self) -> i128 {
        self.mantissa
    }

    pub const fn scale(self) -> u32 {
        self.scale
    }

    /// Reads a decimal notation such as `"-1.27"` exactly. Exponent notation is not accepted.
    ///
    /// The caller must strip leading and trailing whitespace first.
    pub fn parse(s: &str) -> Result<Self, DecimalError> {
        let bytes = s.as_bytes();
        if bytes.is_empty() {
            return Err(DecimalError::Empty);
        }

        let mut idx = 0;
        let negative = match bytes[0] {
            b'-' => {
                idx = 1;
                true
            }
            b'+' => {
                idx = 1;
                false
            }
            _ => false,
        };

        let mut mantissa: i128 = 0;
        let mut scale: u32 = 0;
        let mut seen_dot = false;
        let mut seen_digit = false;

        while idx < bytes.len() {
            match bytes[idx] {
                b'0'..=b'9' => {
                    let digit = i128::from(bytes[idx] - b'0');
                    mantissa = mantissa
                        .checked_mul(10)
                        .and_then(|m| m.checked_add(digit))
                        .ok_or(DecimalError::Overflow)?;
                    if seen_dot {
                        scale = scale.checked_add(1).ok_or(DecimalError::Overflow)?;
                    }
                    seen_digit = true;
                }
                b'.' => {
                    if seen_dot {
                        return Err(DecimalError::MultipleDots);
                    }
                    seen_dot = true;
                }
                // Skip digit separators. Accepts "1_000" and "1,000".
                b'_' | b',' => {}
                _ => {
                    let ch = s[idx..].chars().next().unwrap_or('?');
                    return Err(DecimalError::InvalidChar { ch });
                }
            }
            idx += 1;
        }

        if !seen_digit {
            return Err(DecimalError::Empty);
        }

        Ok(Self {
            mantissa: if negative { -mantissa } else { mantissa },
            scale,
        })
    }

    /// Computes `self * numerator` in integer arithmetic and returns it rounded (half away from zero).
    ///
    /// Used for unit conversion. For mm → nm, for example, `numerator = 1_000_000`.
    /// `0.125063 mm` is `mantissa=125063, scale=6`, so
    /// `125063 * 1_000_000 / 10^6 = 125_063 nm` comes out exactly.
    pub fn scale_by(self, numerator: i128) -> Result<i128, DecimalError> {
        let product = self
            .mantissa
            .checked_mul(numerator)
            .ok_or(DecimalError::Overflow)?;
        let divisor = pow10(self.scale)?;
        Ok(div_round_half_away(product, divisor))
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.scale == 0 {
            return write!(f, "{}", self.mantissa);
        }
        let divisor = pow10(self.scale).map_err(|_| fmt::Error)?;
        let sign = if self.mantissa < 0 { "-" } else { "" };
        let abs = self.mantissa.unsigned_abs();
        let int_part = abs / divisor.unsigned_abs();
        let frac_part = abs % divisor.unsigned_abs();
        write!(
            f,
            "{sign}{int_part}.{frac_part:0width$}",
            width = self.scale as usize
        )
    }
}

/// Computes `10^exp` as an i128.
pub(crate) fn pow10(exp: u32) -> Result<i128, DecimalError> {
    // The largest power of 10 that fits in an i128 is 10^38.
    if exp > 38 {
        return Err(DecimalError::Overflow);
    }
    Ok(10i128.pow(exp))
}

/// Integer division with rounding (half away from zero).
///
/// Rust's `/` truncates toward zero, so as it stands 0.5 nm disappears.
/// So that coordinate conversion does not shrink values systematically, round the absolute value and then restore the sign.
pub(crate) fn div_round_half_away(numerator: i128, denominator: i128) -> i128 {
    debug_assert!(denominator > 0, "denominator must be positive");
    let negative = numerator < 0;
    let abs = numerator.unsigned_abs();
    let den = denominator.unsigned_abs();
    let rounded = (abs + den / 2) / den;
    let rounded = i128::try_from(rounded).expect("rounded value fits in i128");
    if negative { -rounded } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_integers() {
        assert_eq!(Decimal::parse("42").unwrap(), Decimal::new(42, 0));
        assert_eq!(Decimal::parse("-42").unwrap(), Decimal::new(-42, 0));
        assert_eq!(Decimal::parse("+42").unwrap(), Decimal::new(42, 0));
        assert_eq!(Decimal::parse("0").unwrap(), Decimal::new(0, 0));
    }

    #[test]
    fn parses_fractions_exactly() {
        assert_eq!(Decimal::parse("1.27").unwrap(), Decimal::new(127, 2));
        assert_eq!(
            Decimal::parse("0.125063").unwrap(),
            Decimal::new(125_063, 6)
        );
        // Trailing zeros are kept as digits. A different scale does not change the conversion result, but it does change the display.
        assert_eq!(Decimal::parse("0.055000").unwrap(), Decimal::new(55_000, 6));
        assert_eq!(Decimal::parse("-0.5").unwrap(), Decimal::new(-5, 1));
    }

    #[test]
    fn accepts_forms_without_leading_or_trailing_digit() {
        assert_eq!(Decimal::parse(".5").unwrap(), Decimal::new(5, 1));
        assert_eq!(Decimal::parse("5.").unwrap(), Decimal::new(5, 0));
    }

    #[test]
    fn ignores_digit_separators() {
        assert_eq!(Decimal::parse("1_000").unwrap(), Decimal::new(1000, 0));
        assert_eq!(Decimal::parse("1,000.5").unwrap(), Decimal::new(10_005, 1));
    }

    #[test]
    fn rejects_malformed_input() {
        assert_eq!(Decimal::parse(""), Err(DecimalError::Empty));
        assert_eq!(Decimal::parse("-"), Err(DecimalError::Empty));
        assert_eq!(Decimal::parse("1.2.3"), Err(DecimalError::MultipleDots));
        assert_eq!(
            Decimal::parse("1e5"),
            Err(DecimalError::InvalidChar { ch: 'e' })
        );
        assert_eq!(
            Decimal::parse("12mm"),
            Err(DecimalError::InvalidChar { ch: 'm' })
        );
    }

    #[test]
    fn scales_without_floating_point_error() {
        // A value that can become 125063.00000000001 through f64. Integer arithmetic is exact.
        let d = Decimal::parse("0.125063").unwrap();
        assert_eq!(d.scale_by(1_000_000).unwrap(), 125_063);

        // A negative coordinate with a trailing zero, as a Gerber file writes it
        let d = Decimal::parse("-15.2400").unwrap();
        assert_eq!(d.scale_by(1_000_000).unwrap(), -15_240_000);
    }

    #[test]
    fn scaling_rounds_half_away_from_zero() {
        // 0.0001 mil = 2.54 nm → 3 nm (0.5 and above rounds away from zero)
        let d = Decimal::parse("0.0001").unwrap();
        assert_eq!(d.scale_by(25_400).unwrap(), 3);
        let d = Decimal::parse("-0.0001").unwrap();
        assert_eq!(d.scale_by(25_400).unwrap(), -3);

        // Exactly 0.5 nm rounds toward the larger absolute value (keeps symmetry)
        let d = Decimal::parse("0.5").unwrap();
        assert_eq!(d.scale_by(1).unwrap(), 1);
        let d = Decimal::parse("-0.5").unwrap();
        assert_eq!(d.scale_by(1).unwrap(), -1);
    }

    #[test]
    fn displays_round_trip() {
        for s in ["0", "42", "-42", "1.27", "0.125063", "0.055000", "-0.5"] {
            assert_eq!(
                Decimal::parse(s).unwrap().to_string(),
                s.trim_start_matches('+')
            );
        }
    }

    #[test]
    fn div_round_half_away_is_symmetric() {
        assert_eq!(div_round_half_away(5, 10), 1);
        assert_eq!(div_round_half_away(-5, 10), -1);
        assert_eq!(div_round_half_away(4, 10), 0);
        assert_eq!(div_round_half_away(-4, 10), 0);
        assert_eq!(div_round_half_away(15, 10), 2);
        assert_eq!(div_round_half_away(-15, 10), -2);
    }
}
