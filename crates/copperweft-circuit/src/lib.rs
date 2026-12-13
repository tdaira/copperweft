//! Verification of the circuit itself (DESIGN.md, "Checks").
//!
//! # Why it is separate from the "board"
//!
//! `copperweft-drc` looks at the **copper** — is it too close, is it
//! connected. This crate looks at the **circuit** — are outputs colliding,
//! is there an input nobody drives.
//!
//! They are separate because one passing does not mean the other passes.
//! A perfectly routed board still does not work if it shorts two outputs.
//!
//! # Why it is needed
//!
//! The claim behind this architecture is that "**the correctness of a circuit
//! can be verified deterministically, so an AI can be made to run a
//! generate → verify → repair loop and converge without a person stepping
//! in**" (DESIGN.md, "Who does what"). This crate becomes the AI's fitness
//! function. Without a verifier, generating does not lead to convergence.
//!
//! The verification here is [`erc`], the electrical rule check: it reads the
//! netlist and the pin types of the symbols, nothing else.
//!
//! # A picture for a person to check the circuit
//!
//! Even if the verifier passes it, **a board cannot be built unless a person
//! can look at the circuit and be convinced.** [`schematic`] derives a
//! schematic from the netlist. The wires are not saved but derived every
//! time, so the picture cannot disagree with the circuit.

pub mod erc;
pub mod schematic;

pub use erc::{Check, ErcOptions, ErcReport, ErcViolation, check};
pub use schematic::{
    Drawing, LabelKind, LayoutOptions, NetLabel, PinMark, Wire, auto_layout, block_frames, derive,
    why_not_wired,
};
