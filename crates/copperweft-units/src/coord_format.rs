//! The fixed-point coordinate formats of Gerber / Excellon.
//!
//! Both formats encode a coordinate as the combination "integer digits, decimal digits, unit, zero suppression".
//! The terminology of zero suppression is confusing for historical reasons, so here the names say
//! "**which zeros are omitted**", and a conversion table absorbs the spellings the standards use.
//!
//! - Gerber `%FSLAX34Y34*%` … `L` = leading zeros omitted, `X34` = 3 integer digits + 4 decimal digits
//! - Excellon `METRIC,TZ,000.000` … `TZ` = **trailing** zeros kept = leading zeros omitted

use crate::decimal::{DecimalError, div_round_half_away, pow10};
use crate::length::{Nm, Unit};

/// Which zeros are omitted in a coordinate string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZeroMode {
    /// Leading zeros are omitted. `012700` → `12700`.
    /// Corresponds to Gerber's `L` and Excellon's `TZ` (trailing zeros kept).
    #[default]
    OmitLeading,
    /// Trailing zeros are omitted. `127000` → `127`.
    /// Corresponds to Gerber's `T` and Excellon's `LZ` (leading zeros kept).
    OmitTrailing,
    /// Nothing is omitted. All digits are always written.
    Explicit,
}

/// A fixed-point coordinate format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoordFormat {
    /// Number of digits above the decimal point.
    pub int_digits: u8,
    /// Number of digits below the decimal point.
    pub dec_digits: u8,
    /// The unit of the coordinate values.
    pub unit: Unit,
    /// How zero suppression is handled.
    pub zero_mode: ZeroMode,
}

/// Why encoding or decoding a coordinate failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoordError {
    #[error(
        "invalid digit counts in the coordinate format ({int_digits} integer / {dec_digits} decimal)"
    )]
    BadDigits { int_digits: u8, dec_digits: u8 },
    #[error("the coordinate {value} does not fit in an integer part of {int_digits} digits")]
    Overflow { value: String, int_digits: u8 },
    #[error("cannot read the coordinate string {raw:?}")]
    Malformed { raw: String },
    #[error(transparent)]
    Decimal(#[from] DecimalError),
}

impl CoordFormat {
    /// `%FSLAX34Y34*%` + `%MOMM*%`: millimetres with 3 integer and 4 decimal digits.
    /// 1 LSB = 0.1 µm = 100 nm.
    pub const GERBER_MM_3_4: Self = Self {
        int_digits: 3,
        dec_digits: 4,
        unit: Unit::Mm,
        zero_mode: ZeroMode::OmitLeading,
    };

    /// 4.6, common with Gerber X2 in recent years (1 LSB = 1 nm).
    pub const GERBER_MM_4_6: Self = Self {
        int_digits: 4,
        dec_digits: 6,
        unit: Unit::Mm,
        zero_mode: ZeroMode::OmitLeading,
    };

    /// `METRIC,TZ,000.000`, a common format for metric drill files. 1 LSB = 1 µm.
    pub const EXCELLON_MM_3_3: Self = Self {
        int_digits: 3,
        dec_digits: 3,
        unit: Unit::Mm,
        zero_mode: ZeroMode::OmitLeading,
    };

    pub const fn total_digits(self) -> u8 {
        self.int_digits + self.dec_digits
    }

    /// How many nanometres 1 LSB corresponds to.
    ///
    /// `None` when there are so many decimal digits that 1 LSB is smaller than 1 nm.
    pub fn lsb_nm(self) -> Option<i64> {
        let divisor = pow10(u32::from(self.dec_digits)).ok()?;
        let nm = i128::from(self.unit.nm_per_unit()) / divisor;
        if nm == 0 {
            None
        } else {
            i64::try_from(nm).ok()
        }
    }

    fn validate(self) -> Result<(), CoordError> {
        if self.int_digits == 0 || self.total_digits() > 18 {
            return Err(CoordError::BadDigits {
                int_digits: self.int_digits,
                dec_digits: self.dec_digits,
            });
        }
        Ok(())
    }

    /// Encodes a length as a coordinate string.
    ///
    /// Precision that cannot be represented is rounded (half away from zero).
    /// When the integer part exceeds the digit count this is an error (the value is never silently corrupted).
    pub fn encode(self, value: Nm) -> Result<String, CoordError> {
        self.validate()?;

        // nm → this format's LSB units.
        // value[nm] * 10^dec / nm_per_unit
        let scaled = i128::from(value.as_nm())
            .checked_mul(pow10(u32::from(self.dec_digits))?)
            .ok_or_else(|| CoordError::Overflow {
                value: value.to_string(),
                int_digits: self.int_digits,
            })?;
        let ticks = div_round_half_away(scaled, i128::from(self.unit.nm_per_unit()));

        let negative = ticks < 0;
        let abs = ticks.unsigned_abs();
        let limit = pow10(u32::from(self.total_digits()))?.unsigned_abs();
        if abs >= limit {
            return Err(CoordError::Overflow {
                value: value.to_string(),
                int_digits: self.int_digits,
            });
        }

        let width = usize::from(self.total_digits());
        let digits = format!("{abs:0width$}");
        let body = match self.zero_mode {
            ZeroMode::OmitLeading => {
                let trimmed = digits.trim_start_matches('0');
                if trimmed.is_empty() { "0" } else { trimmed }
            }
            ZeroMode::OmitTrailing => {
                let trimmed = digits.trim_end_matches('0');
                if trimmed.is_empty() { "0" } else { trimmed }
            }
            ZeroMode::Explicit => &digits,
        };

        Ok(if negative {
            format!("-{body}")
        } else {
            body.to_owned()
        })
    }

    /// Decodes a coordinate string into a length. The inverse of `encode`.
    pub fn decode(self, raw: &str) -> Result<Nm, CoordError> {
        self.validate()?;
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(CoordError::Malformed {
                raw: raw.to_owned(),
            });
        }

        let (negative, body) = match raw.as_bytes()[0] {
            b'-' => (true, &raw[1..]),
            b'+' => (false, &raw[1..]),
            _ => (false, raw),
        };
        if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
            return Err(CoordError::Malformed {
                raw: raw.to_owned(),
            });
        }

        let width = usize::from(self.total_digits());
        if body.len() > width {
            return Err(CoordError::Malformed {
                raw: raw.to_owned(),
            });
        }
        // Restore the omitted zeros to get all digits back.
        let padded = match self.zero_mode {
            ZeroMode::OmitLeading | ZeroMode::Explicit => format!("{body:0>width$}"),
            ZeroMode::OmitTrailing => format!("{body:0<width$}"),
        };

        let ticks: i128 = padded.parse().map_err(|_| CoordError::Malformed {
            raw: raw.to_owned(),
        })?;
        let nm_scaled = ticks
            .checked_mul(i128::from(self.unit.nm_per_unit()))
            .ok_or_else(|| CoordError::Malformed {
                raw: raw.to_owned(),
            })?;
        let nm = div_round_half_away(nm_scaled, pow10(u32::from(self.dec_digits))?);
        let nm = i64::try_from(nm).map_err(|_| CoordError::Malformed {
            raw: raw.to_owned(),
        })?;

        Ok(Nm::new(if negative { -nm } else { nm }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::length::mm;

    #[test]
    fn gerber_decodes_board_scale_coordinates() {
        // Coordinates of the size a board outline has (%FSLAX34Y34*% %MOMM*%)
        let f = CoordFormat::GERBER_MM_3_4;
        assert_eq!(f.decode("-152400").unwrap(), mm("-15.2400").unwrap());
        assert_eq!(f.decode("-101600").unwrap(), mm("-10.1600").unwrap());
        assert_eq!(f.decode("152400").unwrap(), mm("15.2400").unwrap());
        assert_eq!(f.decode("63500").unwrap(), mm("6.3500").unwrap());
        assert_eq!(f.decode("-76200").unwrap(), mm("-7.62").unwrap());
    }

    #[test]
    fn gerber_round_trips_board_scale_coordinates() {
        let f = CoordFormat::GERBER_MM_3_4;
        for raw in [
            "-152400", "-147320", "-101600", "152400", "63500", "114300", "-114300", "-76200", "0",
            "-58400", "-41900", "-133350", "-62230", "-38100", "112500",
        ] {
            let decoded = f.decode(raw).unwrap();
            let encoded = f.encode(decoded).unwrap();
            assert_eq!(encoded, raw, "round trip failed for {raw}");
        }
    }

    #[test]
    fn gerber_omits_leading_zeros() {
        let f = CoordFormat::GERBER_MM_3_4;
        // 0.5 mm = 5000 ticks → drop the leading zeros of "0005000" to get "5000"
        assert_eq!(f.encode(mm("0.5").unwrap()).unwrap(), "5000");
        assert_eq!(f.encode(mm("-0.5").unwrap()).unwrap(), "-5000");
        assert_eq!(f.encode(Nm::ZERO).unwrap(), "0");
    }

    #[test]
    fn excellon_decodes_drill_coordinates() {
        // METRIC,TZ,000.000
        let f = CoordFormat::EXCELLON_MM_3_3;
        assert_eq!(f.decode("11430").unwrap(), mm("11.430").unwrap());
        assert_eq!(f.decode("-4445").unwrap(), mm("-4.445").unwrap());
        assert_eq!(f.decode("635").unwrap(), mm("0.635").unwrap());
        assert_eq!(f.decode("-10160").unwrap(), mm("-10.160").unwrap());
    }

    #[test]
    fn excellon_reproduces_a_row_of_holes_at_half_pitch() {
        // 6 holes at 1.27mm pitch. The pitch and the centre come back to the micrometre.
        let f = CoordFormat::EXCELLON_MM_3_3;
        let ys: Vec<Nm> = ["-4445", "-3175", "-1905", "-635", "635", "1905"]
            .iter()
            .map(|s| f.decode(s).unwrap())
            .collect();
        for pair in ys.windows(2) {
            assert_eq!(pair[1] - pair[0], mm("1.27").unwrap(), "pitch mismatch");
        }
        let center = (ys[0] + ys[5]) / 2;
        assert_eq!(center, mm("-1.27").unwrap());
    }

    #[test]
    fn excellon_round_trips() {
        let f = CoordFormat::EXCELLON_MM_3_3;
        for raw in ["12700", "-5461", "889", "-11430", "2310", "8636", "0"] {
            assert_eq!(f.encode(f.decode(raw).unwrap()).unwrap(), raw, "{raw}");
        }
    }

    #[test]
    fn omit_trailing_mode_pads_on_the_right() {
        let f = CoordFormat {
            zero_mode: ZeroMode::OmitTrailing,
            ..CoordFormat::GERBER_MM_3_4
        };
        // 1.27 mm = 0012700 → drop the trailing zeros to get "00127"
        assert_eq!(f.encode(mm("1.27").unwrap()).unwrap(), "00127");
        assert_eq!(f.decode("00127").unwrap(), mm("1.27").unwrap());
    }

    #[test]
    fn explicit_mode_keeps_all_digits() {
        let f = CoordFormat {
            zero_mode: ZeroMode::Explicit,
            ..CoordFormat::GERBER_MM_3_4
        };
        assert_eq!(f.encode(mm("1.27").unwrap()).unwrap(), "0012700");
        assert_eq!(f.decode("0012700").unwrap(), mm("1.27").unwrap());
    }

    #[test]
    fn reports_lsb_resolution() {
        assert_eq!(CoordFormat::GERBER_MM_3_4.lsb_nm(), Some(100));
        assert_eq!(CoordFormat::GERBER_MM_4_6.lsb_nm(), Some(1));
        assert_eq!(CoordFormat::EXCELLON_MM_3_3.lsb_nm(), Some(1_000));
    }

    #[test]
    fn encoding_rounds_to_the_lsb() {
        // The 3.4 format cannot represent anything below 0.1 µm. Make it explicit that the value is rounded.
        let f = CoordFormat::GERBER_MM_3_4;
        assert_eq!(f.encode(Nm::new(125_063)).unwrap(), "1251"); // 0.125063 → 0.1251
        assert_eq!(f.encode(Nm::new(125_049)).unwrap(), "1250");
        // The 4.6 format can keep down to 1 nm
        assert_eq!(
            CoordFormat::GERBER_MM_4_6.encode(Nm::new(125_063)).unwrap(),
            "125063"
        );
    }

    #[test]
    fn a_width_given_to_the_nanometre_needs_4_6_to_survive() {
        // A width of 0.125063 mm is rounded in the 3.4 format.
        // Pin down in a test "which format loses what".
        let w = Nm::new(125_063);
        let via_3_4 = CoordFormat::GERBER_MM_3_4;
        assert_ne!(via_3_4.decode(&via_3_4.encode(w).unwrap()).unwrap(), w);
        let via_4_6 = CoordFormat::GERBER_MM_4_6;
        assert_eq!(via_4_6.decode(&via_4_6.encode(w).unwrap()).unwrap(), w);
    }

    #[test]
    fn rejects_values_that_do_not_fit() {
        let f = CoordFormat::GERBER_MM_3_4;
        // With 3 integer digits, 1000 mm cannot be represented
        let err = f.encode(mm("1000").unwrap()).unwrap_err();
        assert!(matches!(err, CoordError::Overflow { .. }));
    }

    #[test]
    fn rejects_malformed_input() {
        let f = CoordFormat::GERBER_MM_3_4;
        assert!(matches!(f.decode(""), Err(CoordError::Malformed { .. })));
        assert!(matches!(
            f.decode("12a4"),
            Err(CoordError::Malformed { .. })
        ));
        // Too many digits
        assert!(matches!(
            f.decode("12345678"),
            Err(CoordError::Malformed { .. })
        ));
    }
}
