//! serde support (when the `serde` feature is enabled).
//!
//! # Why a string and not a raw integer
//!
//! Project files are saved as text and diffed with git (DESIGN.md, "Project format").
//! With `"thickness": 35000` nobody can tell how many millimetres that is, and a person cannot edit it directly either.
//! `"thickness": "0.035mm"` can be both read and written.
//!
//! The value stays **exact** even though it goes through a string. Display is decimal notation with trailing zeros dropped,
//! and reading is integer arithmetic through [`crate::Decimal`], so nothing passes through floating point.
//!
//! A bare number is refused on reading: it does not say its unit.

use core::fmt;

use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

use crate::angle::Angle;
use crate::length::{Nm, Unit};

impl Serialize for Nm {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Display is mm notation (trailing zeros dropped). It looks like "1.27mm".
        serializer.collect_str(self)
    }
}

struct NmVisitor;

impl Visitor<'_> for NmVisitor {
    type Value = Nm;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a length as a string such as \"1.27mm\"")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Nm, E> {
        Nm::parse(value, Unit::Mm).map_err(E::custom)
    }
}

impl<'de> Deserialize<'de> for Nm {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(NmVisitor)
    }
}

impl Serialize for Angle {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Display adds the degree sign, as in "90°", but we want a round trip, so write it without the sign.
        serializer.collect_str(&format_args!("{}", DegreesOnly(*self)))
    }
}

/// Displays an angle without the degree sign, in a form `Angle::parse_deg` can read as it is.
struct DegreesOnly(Angle);

impl fmt::Display for DegreesOnly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self.0.to_string();
        f.write_str(text.trim_end_matches('\u{b0}'))
    }
}

struct AngleVisitor;

impl Visitor<'_> for AngleVisitor {
    type Value = Angle;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an angle as a string of degrees such as \"90\"")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Angle, E> {
        Angle::parse_deg(value.trim_end_matches('\u{b0}')).map_err(E::custom)
    }
}

impl<'de> Deserialize<'de> for Angle {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(AngleVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::length::mm;

    #[test]
    fn length_serialises_as_readable_millimetres() {
        assert_eq!(
            serde_json::to_string(&mm("1.27").unwrap()).unwrap(),
            r#""1.27mm""#
        );
        assert_eq!(
            serde_json::to_string(&mm("-7.625").unwrap()).unwrap(),
            r#""-7.625mm""#
        );
        assert_eq!(serde_json::to_string(&Nm::ZERO).unwrap(), r#""0mm""#);
    }

    #[test]
    fn length_round_trips_exactly() {
        for text in ["0.055", "0.125063", "11.25", "-9.75", "0.45", "-7.62", "0"] {
            let value = mm(text).unwrap();
            let json = serde_json::to_string(&value).unwrap();
            let back: Nm = serde_json::from_str(&json).unwrap();
            assert_eq!(back, value, "{text} does not round-trip (json={json})");
        }
    }

    #[test]
    fn length_round_trips_at_nanometre_resolution() {
        // Not even 1 nm is lost
        let value = Nm::new(1);
        let json = serde_json::to_string(&value).unwrap();
        assert_eq!(json, r#""0.000001mm""#);
        assert_eq!(serde_json::from_str::<Nm>(&json).unwrap(), value);
    }

    #[test]
    fn length_accepts_other_units_but_not_a_bare_number() {
        assert_eq!(
            serde_json::from_str::<Nm>(r#""50mil""#).unwrap(),
            mm("1.27").unwrap()
        );
        assert!(
            serde_json::from_str::<Nm>("1270000").is_err(),
            "a bare number does not say its unit"
        );
        assert_eq!(
            serde_json::from_str::<Nm>(r#""1.27""#).unwrap(),
            mm("1.27").unwrap(),
            "an omitted unit means mm"
        );
    }

    #[test]
    fn length_rejects_malformed_input() {
        assert!(serde_json::from_str::<Nm>(r#""1.27furlong""#).is_err());
        assert!(serde_json::from_str::<Nm>(r#""abc""#).is_err());
    }

    #[test]
    fn angle_serialises_without_the_degree_sign() {
        assert_eq!(serde_json::to_string(&Angle::DEG_90).unwrap(), r#""90""#);
        assert_eq!(
            serde_json::to_string(&Angle::from_mdeg(22_500)).unwrap(),
            r#""22.5""#
        );
        assert_eq!(serde_json::to_string(&Angle::ZERO).unwrap(), r#""0""#);
    }

    #[test]
    fn angle_round_trips_exactly() {
        for value in [
            Angle::ZERO,
            Angle::DEG_90,
            Angle::DEG_180,
            Angle::DEG_270,
            Angle::from_mdeg(22_500),
            Angle::from_deg(-45),
        ] {
            let json = serde_json::to_string(&value).unwrap();
            let back: Angle = serde_json::from_str(&json).unwrap();
            assert_eq!(back, value, "{value} does not round-trip (json={json})");
        }
    }

    #[test]
    fn angle_accepts_the_degree_sign_but_not_a_bare_number() {
        assert_eq!(
            serde_json::from_str::<Angle>(r#""90°""#).unwrap(),
            Angle::DEG_90
        );
        assert!(
            serde_json::from_str::<Angle>("90").is_err(),
            "a bare number does not say its unit"
        );
    }

    #[test]
    fn placement_values_round_trip() {
        // Placements in the form a pick-and-place file holds them
        for (x, y, rot) in [
            ("11.25", "-9.75", 0),
            ("-6.5", "-3.2", 270),
            ("0.15", "8.4", 90),
        ] {
            let point = (mm(x).unwrap(), mm(y).unwrap(), Angle::from_deg(rot));
            let json = serde_json::to_string(&point).unwrap();
            let back: (Nm, Nm, Angle) = serde_json::from_str(&json).unwrap();
            assert_eq!(back, point);
        }
    }
}
