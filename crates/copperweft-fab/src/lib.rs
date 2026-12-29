//! Generates the fabrication files for a board (DESIGN.md, "Fabrication output").
//!
//! Writes Gerber, Excellon, PnP, BOM and the job file. The Gerber and Excellon files it writes
//! can also be read back, to **verify our own output** (the round trip in DESIGN.md, "Fabrication output").

pub mod gerber;

pub mod assembly;
pub mod excellon;
pub mod export;
pub mod frame;
pub mod job;
mod publish;
pub use copperweft_model::silk as text;
