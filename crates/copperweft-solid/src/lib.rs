//! Turns a board into **a 3D model**, and the model into a picture (DESIGN.md,
//! "The 3D preview").
//!
//! # What it is for
//!
//! The layout page shows copper layer by layer, in the colours of an editor.
//! What it cannot show is the thing that comes back from the fab: where the
//! mask opens, whether the silkscreen runs over a pad, how tall the parts
//! stand beside each other, what the bottom looks like when the board is
//! turned over. This crate builds that object so it can be looked at before
//! it is ordered.
//!
//! # Two steps, cut where they can be tested
//!
//! - [`build`]: `Board` → [`Model`], a list of coloured triangles in
//!   millimetres. The surfaces are computed from the same shapes the
//!   fabrication files are written from (`copperweft-fab`): the mask opening
//!   of a pad here is the opening in `soldermask_top.gbr`.
//!   Given a [`Shapes`], each part is drawn from the 3D model its footprint
//!   refers to: [`Shapes`] finds the file and [`step`] reads it.
//! - [`render`]: [`Model`] + [`Camera`] → [`Image`]. A depth-buffered
//!   rasteriser on the CPU.
//!
//! # Why the picture is made on the CPU
//!
//! The window can be driven without a display: tests and the command-line
//! tools turn every frame into an image with no GPU (DESIGN.md,
//! "Rendering"). A view drawn by the GPU would be a hole in every one of
//! those pictures — the one page nobody could check without opening the
//! window. A board is tens of thousands of triangles, which a CPU fills in a
//! few milliseconds, so nothing is given up for it.
//!
//! # What is not known, and is guessed
//!
//! A footprint says where the pads are. It does not say how tall the part is
//! or what it looks like. The bodies are **derived from the pads, the
//! reference designator and the footprint's name** ([`parts`]): a block of
//! about the right size and colour. They show where parts are and roughly how
//! much room they take; they are not the manufacturer's model.

mod board;
mod mesh;
pub mod parts;
mod raster;
mod shapes;
pub mod step;

pub use board::{build, build_highlighted, build_with_options, copper_on};
pub use mesh::{Material, Model, Triangle, V3};
pub use raster::{Camera, Image, render};
pub use shapes::{Problem, Shapes, Tally};
