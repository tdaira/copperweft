//! The base unit system of Copperweft.
//!
//! Every coordinate and dimension of board data is held as integer nanometres [`Nm`], and every angle as integer millidegrees [`Angle`]
//! (DESIGN.md, "Units and coordinates"). Removing floating point from the internal representation means:
//!
//! - equality, comparison and hashing are deterministic (reproducible autorouting = the precondition for regression tests in CI)
//! - writing to Gerber (0.1 µm) / Excellon (1 µm) involves no rounding error
//! - accumulated error in geometric operations cannot occur in principle
//!
//! Conversion to `f64` is limited to immediately before drawing and trigonometric functions.
//!
//! ```
//! use copperweft_units::{Angle, CoordFormat, Nm, Unit, mm};
//!
//! // Read exactly from decimal notation (without going through f64)
//! let width = mm("0.125063")?;
//! assert_eq!(width.as_nm(), 125_063);
//!
//! // Round-trip a Gerber fixed-point coordinate
//! let fmt = CoordFormat::GERBER_MM_3_4;
//! assert_eq!(fmt.decode("-152400")?, mm("-15.2400")?);
//!
//! // Exact across units too
//! assert_eq!(Nm::parse("50mil", Unit::Mm)?, mm("1.27")?);
//!
//! // Four 90° turns are exactly one full turn
//! assert_eq!(Angle::DEG_90 + Angle::DEG_270, Angle::FULL_TURN);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod angle;
mod coord_format;
mod decimal;
mod length;
#[cfg(feature = "serde")]
mod serde_impl;

pub use angle::{Angle, AngleError, FULL_TURN_MDEG, MDEG_PER_DEG};
pub use coord_format::{CoordError, CoordFormat, ZeroMode};
pub use decimal::{Decimal, DecimalError};
pub use length::{LengthError, NM_PER_INCH, NM_PER_MIL, NM_PER_MM, NM_PER_UM, Nm, Unit, mil, mm};
