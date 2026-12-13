//! The core of the editing environment (DESIGN.md, "Rendering" and "The window").
//!
//! # Why this is separate from the GUI
//!
//! "What gets selected on a click", "where the cursor snaps" and "can it be
//! undone" are **all plain computation**; they need neither a window nor a
//! mouse. Put here, they can be tested.
//!
//! The GUI side (`copperweft-app`) only
//!
//! - turns input into method calls on [`Editor`]
//! - draws the state [`Editor`] returns
//!
//! The part that cannot be understood without a person trying it by hand is
//! kept thin on purpose.
//!
//! # Contents
//!
//! | Part | Role |
//! |----|------|
//! | [`Camera`] | Going between the world (nm) and the screen (px) |
//! | [`pick`] | Decides what is under the cursor from the actual copper |
//! | [`Selection`] | What is selected now |
//! | [`Editor`] | The state machine of the tools. Turns a person's actions into a [`copperweft_edit::ChangeSet`] |

mod camera;
mod editor;
mod pick;
mod select;
mod snap;

pub use camera::{Camera, Screen, Viewport};
pub use editor::{Editor, KeepoutOptions, Modifiers, Tool, ToolState, TrackGhost};
pub use pick::{Hit, PadRef, PickFilter, pick, pick_one};
pub use select::Selection;
pub use snap::{SNAP_PIXELS, Snap, SnapKind, SnapSettings, snap};
