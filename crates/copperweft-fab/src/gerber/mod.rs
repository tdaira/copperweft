//! Reading and writing Gerber.

mod model;
mod reader;
mod writer;

pub use model::{Aperture, FileFunction, GerberLayer, Polarity, Primitive};
pub use reader::{GerberReadError, read_layer};
pub use writer::{GerberOptions, GerberWriteError, write_layer};
