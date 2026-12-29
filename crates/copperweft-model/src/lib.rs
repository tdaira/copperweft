//! The Copperweft document model.
//!
//! Holds the board data itself and who made each piece of it (provenance).
//!
//! # The core of the design: a person's edit always outranks generated work
//!
//! However many times auto-placement, autorouting and zone fill are run, they do not
//! break anything a person has touched. This is expressed on two **independent axes**.
//! Confusing them breaks a hand-drawn antenna (DESIGN.md, "The antenna that is not in the netlist").
//!
//! | Axis | Type | Meaning |
//! |----|----|------|
//! | May it be changed? | [`Provenance::is_protected`] | **Do not change or delete what exists** |
//! | May anything be added? | [`ConnectivityOwnership::Manual`] | **Do not add new tracks** |
//!
//! The shorting stub of a hand-drawn inverted-F antenna connects to the GND plane, so
//! `J1.FEED` of the coaxial connector is electrically merged into the GND net. With a
//! lock alone, the router sees "an unconnected GND pin", **adds** a track, and destroys
//! the antenna. Only marking the pin `Manual` protects it: the router passes over every
//! pin whose [`Net::connectivity_of`] is `Manual`, and the unconnected check of the DRC
//! asks [`ConnectivityOwnership::report_unconnected_as_error`] before reporting one.
//!
//! ```
//! use copperweft_model::{ConnectivityOwnership, Net, NetPin, PinRef};
//!
//! let gnd = Net::new("GND").with_pins([
//!     NetPin::new(PinRef::new("U1", "9")),
//!     NetPin::new(PinRef::new("J1", "GND1")),
//!     // Connected to GND through the antenna's shorting stub. A person drew the copper.
//!     NetPin::new(PinRef::new("J1", "FEED")).manually_connected(),
//! ]);
//!
//! // Electrically, all three pins still belong to GND
//! assert_eq!(gnd.pins.len(), 3);
//!
//! // But one of them is the person's to connect, not the router's
//! let manual: Vec<_> = gnd.manually_connected_pins().map(|p| p.pin.to_string()).collect();
//! assert_eq!(manual, ["J1.FEED"]);
//! let feed = gnd.find_pin(&PinRef::new("J1", "FEED")).unwrap();
//! assert_eq!(gnd.connectivity_of(feed), ConnectivityOwnership::Manual);
//! assert!(!gnd.connectivity_of(feed).report_unconnected_as_error());
//! ```
//!
//! # A net knows what it is
//!
//! [`Net::role`] holds what the net is within the circuit ([`NetRole::Rf`],
//! [`NetRole::AnalogSense`], [`NetRole::PowerSwitchNode`] …).
//! It holds **a fact, not a dimension**, so design rules can be derived from it
//! (`copperweft_rules::RolePolicy`). The reverse is not possible: looking at a track
//! width of 0.4mm does not tell you whether it is a power rail or a high-current signal.
//!
//! ```
//! use copperweft_model::{Net, NetRole, NetPin, Netlist, PinRef};
//!
//! let mut netlist = Netlist::new();
//! netlist.add(Net::new("N1").with_pins([
//!     NetPin::new(PinRef::new("U1", "21")).with_function("ANT"),
//!     NetPin::new(PinRef::new("L1", "1")).with_function("1"),
//! ]));
//!
//! // The net is named `N1`, but the pin function name from the datasheet says it is RF
//! netlist.apply_inferred_roles();
//! assert_eq!(netlist.find_by_name("N1").unwrap().1.role, NetRole::Rf);
//! ```
//!
//! # Determinism
//!
//! [`Store`] iterates in ascending ID order. With a hash map the iteration order changes
//! from run to run, the Gerber output order and the router's search order become
//! non-deterministic, and regression tests in CI stop working.

mod board;
mod footprint;
mod id;
mod net;
mod pad;
mod provenance;
mod role;
mod routing;
mod schematic;
pub mod silk;
mod stackup;
mod symbol;
mod zone;

pub use board::{Board, OriginMode};
pub use footprint::{
    Component, ComponentId, Footprint, FootprintId, FootprintRef, ModelRef, Opening, Sourcing,
};
pub use id::{Id, Store};
pub use net::{Net, NetId, NetPin, Netlist, NetlistError, PinRef};
pub use pad::{DEFAULT_ARC_TOLERANCE, Pad, PadKind, PadShape, circle_contour};
pub use provenance::{Author, ConnectivityOwnership, Provenance};
pub use role::{NetRole, RoleEvidence, RoleGuess, infer_role};
pub use routing::{Track, TrackId, Via, ViaId};
pub use schematic::{Placed, Schematic, SymbolInstance};
pub use stackup::{CopperLayer, CopperLayerDef, DielectricDef, Side, Stackup, SurfaceFinish};
pub use symbol::{GraphicStyle, PinRole, Symbol, SymbolFill, SymbolPin, SymbolText};
pub use zone::{
    Keepout, KeepoutId, KeepoutRules, KeepoutScope, PadConnection, ThermalSettings, Zone, ZoneId,
};
