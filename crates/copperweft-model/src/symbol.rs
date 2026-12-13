//! The electrical form of a part (the symbol).
//!
//! # Division of work with the footprint
//!
//! | | What it holds |
//! |---|---|
//! | [`Footprint`](crate::Footprint) | **What shape it is**. Pad positions and sizes, courtyard, silkscreen |
//! | [`Symbol`] | **What pins it has**. Pad number, function name, electrical type |
//!
//! Neither is part of the board's design; both come from an outside library
//! (the same position as [`FootprintRef`](crate::FootprintRef)).
//!
//! # What it is used for in this design
//!
//! **Not for a person to draw a schematic.** The AI designs the circuit, and the
//! intermediate representation is the [`Netlist`]. It is used for these three things.
//!
//! 1. **The mapping pad number ↔ function name.** It fills in [`NetPin::function`](crate::NetPin::function).
//!    Inferring a net's role ([`crate::infer_role`]) takes this function name as its evidence.
//!    A circuit applied by commands names only reference and pad, so
//!    **without the symbol there is no function name**.
//! 2. **The electrical type of a pin** ([`PinRole`]). The foundation of ERC.
//!    "Two `power_out` pins are on the same net" cannot be said without the type.
//!
//! 3. **A drawing for a person to verify the circuit.** The graphics ([`Symbol::graphics`]) and the pin positions
//!    are placed on a schematic sheet ([`Schematic`](crate::Schematic)) and shown.
//!    A person does not draw the wires; they are derived from the netlist.

use serde::{Deserialize, Serialize};

use crate::net::Netlist;
use copperweft_geom::{Aabb, Contour, Point};
use copperweft_units::{Angle, Nm};

/// The electrical type of a pin. Corresponds to the type of a KiCad `pin`.
///
/// **ERC looks at this to find contradictions.** From the name alone,
/// "outputs are driving against each other" cannot be said.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum PinRole {
    Input,
    Output,
    Bidirectional,
    TriState,
    /// Passive. A pin of a resistor or capacitor.
    Passive,
    /// May be connected in any way.
    Free,
    /// The type is not stated. **This is the default** —
    /// treating an unknown type as an input or an output without grounds would make ERC lie.
    #[default]
    Unspecified,
    /// The receiving side of power.
    PowerIn,
    /// The supplying side of power. A regulator output and the like.
    PowerOut,
    OpenCollector,
    OpenEmitter,
    /// A pin that must not be connected.
    NoConnect,
}

impl PinRole {
    pub const ALL: [PinRole; 12] = [
        PinRole::Input,
        PinRole::Output,
        PinRole::Bidirectional,
        PinRole::TriState,
        PinRole::Passive,
        PinRole::Free,
        PinRole::Unspecified,
        PinRole::PowerIn,
        PinRole::PowerOut,
        PinRole::OpenCollector,
        PinRole::OpenEmitter,
        PinRole::NoConnect,
    ];

    /// The KiCad spelling. **Round-trips with [`Self::parse`].**
    pub const fn name(self) -> &'static str {
        match self {
            PinRole::Input => "input",
            PinRole::Output => "output",
            PinRole::Bidirectional => "bidirectional",
            PinRole::TriState => "tri_state",
            PinRole::Passive => "passive",
            PinRole::Free => "free",
            PinRole::Unspecified => "unspecified",
            PinRole::PowerIn => "power_in",
            PinRole::PowerOut => "power_out",
            PinRole::OpenCollector => "open_collector",
            PinRole::OpenEmitter => "open_emitter",
            PinRole::NoConnect => "no_connect",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        PinRole::ALL.into_iter().find(|role| role.name() == name)
    }

    /// Whether the pin handles power.
    pub const fn is_power(self) -> bool {
        matches!(self, PinRole::PowerIn | PinRole::PowerOut)
    }

    /// Whether it actively drives its net. **Used to look for conflicts between outputs.**
    pub const fn drives(self) -> bool {
        matches!(self, PinRole::Output | PinRole::PowerOut)
    }
}

impl core::fmt::Display for PinRole {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

/// One pin of a symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolPin {
    /// The pad number. Matched against [`crate::PinRef::pad`].
    ///
    /// **Not necessarily a number.** It can be `GND1` or `ANODE`.
    pub number: String,
    /// The function name in the datasheet. `VDD`, `ANT`, `!RESET`.
    pub name: String,
    pub role: PinRole,
    /// Which unit of a multi-unit part it is. Starts at 1.
    ///
    /// **One part can be split into several on the schematic**, as with a quad op-amp.
    /// It is split only for the sake of the drawing; in reality it is one part with one footprint.
    /// So this is only held as a number, and [`crate::Component`] is not split.
    ///
    /// `0` means "common to every unit" (power pins and the like).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub unit: u32,
    /// The end on **the side a wire connects to**.
    ///
    /// The pin extends from `at` in the direction of [`Self::rotation`] by [`Self::length`],
    /// and its far end touches the body (the outline box). The same convention as KiCad.
    ///
    /// Coordinates are **up-positive** (the schematic convention; the opposite of footprints).
    #[serde(default, skip_serializing_if = "is_origin")]
    pub at: Point,
    /// The direction the pin extends in. 0 degrees is +x.
    #[serde(default, skip_serializing_if = "is_zero_angle")]
    pub rotation: Angle,
    /// The length of the pin.
    #[serde(default, skip_serializing_if = "is_zero_length")]
    pub length: Nm,
    /// Do not draw the name and number (KiCad's per-pin `hide`).
    ///
    /// **The line is drawn.** A hidden pin is usually the second of a power or GND pin stacked in the same place,
    /// where only the text would overlap and become unreadable. The connection is not removed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

fn is_origin(at: &Point) -> bool {
    *at == Point::ORIGIN
}
fn is_zero_length(length: &Nm) -> bool {
    length.is_zero()
}
fn is_zero_angle(angle: &Angle) -> bool {
    angle.as_mdeg() == 0
}

fn one() -> u32 {
    1
}
fn is_one(value: &u32) -> bool {
    *value == 1
}

impl SymbolPin {
    pub fn new(number: impl Into<String>, name: impl Into<String>, role: PinRole) -> Self {
        Self {
            number: number.into(),
            name: name.into(),
            role,
            unit: 1,
            at: Point::ORIGIN,
            rotation: Angle::ZERO,
            length: Nm::ZERO,
            hidden: false,
        }
    }

    pub fn in_unit(mut self, unit: u32) -> Self {
        self.unit = unit;
        self
    }

    /// Gives the position and direction.
    pub fn at(mut self, at: Point, rotation: Angle, length: Nm) -> Self {
        self.at = at;
        self.rotation = rotation;
        self.length = length;
        self
    }

    /// The end on the side that touches the body (the outline box).
    ///
    /// **The pin's name is written here.** Written on the side a wire connects to, it would overlap the connected wire.
    pub fn body_end(&self) -> Point {
        let radians = self.rotation.to_radians();
        let length = self.length.to_f64(copperweft_units::Unit::Nm);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "where the pin extends to. This is the only place that rounds"
        )]
        Point::new(
            self.at.x + Nm::new((length * radians.cos()).round() as i64),
            self.at.y + Nm::new((length * radians.sin()).round() as i64),
        )
    }
}

/// The fill of a graphic. The same three kinds as KiCad's `fill`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolFill {
    #[default]
    None,
    /// Filled solid in the same colour as the line (a diode's triangle, a junction dot).
    Outline,
    /// Filled lightly in the body's background colour (an IC's box).
    Background,
}

impl SymbolFill {
    fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// How one graphic is drawn. **The default is "a closed thin line, not filled".**
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GraphicStyle {
    /// Not closed (arcs, Béziers, open polylines). Drawn closed, an arc would get a chord.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// The line width. 0 means "the default width of that drawing" (the same convention as KiCad).
    #[serde(default, skip_serializing_if = "is_zero_length")]
    pub width: Nm,
    #[serde(default, skip_serializing_if = "SymbolFill::is_none")]
    pub fill: SymbolFill,
}

/// Text written inside a symbol (`+` `−`, or the name of a block).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolText {
    pub text: String,
    /// The centre of the text.
    pub at: Point,
    /// The height of the text.
    pub size: Nm,
}

/// The symbol of one kind of part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Symbol {
    pub name: String,
    /// The reference designator prefix. `U`, `C`, `R`. **Numbering starts from this.**
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reference_prefix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasheet: Option<String>,
    /// The default footprint. **Holds the library's raw spelling as it is**
    /// (`"Package_SO:SOIC-8"` or `"USON-8L"`).
    ///
    /// It is not turned into a [`FootprintRef`](crate::FootprintRef) because
    /// deciding which library a bare name belongs to is the job of the resolution layer.
    /// Making up a library name here would fix a wrong reference in place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<String>,
    /// The footprints that may be used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footprint_filters: Vec<String>,
    pub pins: Vec<SymbolPin>,
    /// The graphics drawn on the schematic.
    ///
    /// Coordinates are **up-positive** (the opposite of footprints. See the note in `copperweft-io-kicad`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graphics: Vec<Contour>,
    /// How the graphics are drawn. **In the same order as [`Self::graphics`].** If empty, all are the default
    /// (look one up with [`Self::style`]).
    ///
    /// It is not merged into one type with the graphics because bounds, hit testing and rearranging look only at the contours.
    /// Only the place that draws wants to know how to draw.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<GraphicStyle>,
    /// The text written inside.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<SymbolText>,
    /// Do not draw the pin names (KiCad's `pin_names hide`).
    ///
    /// **Follows what the person who drew the symbol specified.** A connector's `Pin_1` or an inductor's `1` `2` are
    /// drawn on the assumption that they are hidden, and showing them overlaps the graphics or the name of the opposite pin.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_pin_names: bool,
    /// Do not draw the pin numbers (KiCad's `pin_numbers hide`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_pin_numbers: bool,
}

impl Symbol {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn with_pins(mut self, pins: impl IntoIterator<Item = SymbolPin>) -> Self {
        self.pins.extend(pins);
        self
    }

    /// How the `index`-th graphic is drawn.
    pub fn style(&self, index: usize) -> GraphicStyle {
        self.styles.get(index).copied().unwrap_or_default()
    }

    /// Looks up a pin by pad number.
    pub fn pin(&self, number: &str) -> Option<&SymbolPin> {
        self.pins.iter().find(|pin| pin.number == number)
    }

    /// The box that encloses the graphics and pins. **Needed to fit the view to it.**
    pub fn bounds(&self) -> Aabb {
        let mut out = Aabb::EMPTY;
        for contour in &self.graphics {
            out = out.union(contour.aabb());
        }
        for pin in &self.pins {
            out = out.extended(pin.at).extended(pin.body_end());
        }
        out
    }

    /// The number of units. 1 unless it is multi-unit.
    pub fn unit_count(&self) -> u32 {
        self.pins
            .iter()
            .map(|pin| pin.unit)
            .max()
            .unwrap_or(1)
            .max(1)
    }
}

impl Netlist {
    /// Fills in pin function names from symbols. Returns how many were filled in.
    ///
    /// `symbol_of` looks up a symbol from a component reference (`U1`).
    /// **The caller builds the mapping.** Resolving a symbol from a part number is
    /// the job of part management, and the netlist knows nothing about it.
    ///
    /// # Function names that are already there are not overwritten
    ///
    /// A function name already on a pin was written with the circuit, and is more reliable
    /// for that board. Swapping the library for another version does not change the design's meaning.
    pub fn apply_symbols<'a>(&mut self, symbol_of: impl Fn(&str) -> Option<&'a Symbol>) -> usize {
        let mut filled = 0;
        for net in self.nets_mut() {
            for pin in &mut net.pins {
                if pin.function.is_some() {
                    continue;
                }
                let Some(symbol) = symbol_of(&pin.pin.reference) else {
                    continue;
                };
                if let Some(found) = symbol.pin(&pin.pin.pad) {
                    pin.function = Some(found.name.clone());
                    filled += 1;
                }
            }
        }
        filled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Net, NetPin, PinRef};

    fn radio() -> Symbol {
        Symbol {
            reference_prefix: "U".into(),
            footprint: Some("Package_DFN_QFN:QFN-32".into()),
            pins: vec![
                SymbolPin::new("21", "ANT", PinRole::Bidirectional),
                SymbolPin::new("9", "AVSS", PinRole::PowerIn),
                SymbolPin::new("12", "VDD", PinRole::PowerIn),
            ],
            ..Symbol::new("RADIO_SOC")
        }
    }

    #[test]
    fn pin_roles_round_trip_through_their_name() {
        for role in PinRole::ALL {
            assert_eq!(PinRole::parse(role.name()), Some(role), "{role}");
        }
        assert_eq!(PinRole::parse("no_such_role"), None);
    }

    #[test]
    fn an_unknown_role_stays_unspecified() {
        assert_eq!(PinRole::default(), PinRole::Unspecified);
        assert!(!PinRole::Unspecified.drives());
        assert!(!PinRole::Unspecified.is_power());
    }

    #[test]
    fn driving_pins_are_told_apart_from_the_rest() {
        assert!(PinRole::Output.drives());
        assert!(PinRole::PowerOut.drives());
        assert!(!PinRole::Input.drives());
        assert!(!PinRole::Passive.drives());
        assert!(PinRole::PowerIn.is_power());
    }

    #[test]
    fn a_pin_is_found_by_its_pad_number() {
        let symbol = radio();
        assert_eq!(symbol.pin("21").map(|pin| pin.name.as_str()), Some("ANT"));
        assert_eq!(symbol.pin("99"), None);
    }

    /// Symbols fill in pin function names. **A circuit that names only reference and pad does not have them.**
    #[test]
    fn symbols_fill_in_the_pin_functions() {
        let symbol = radio();
        let mut netlist = Netlist::new();
        netlist.add(Net::new("N1").with_pins([NetPin::new(PinRef::new("U1", "21"))]));
        netlist.add(Net::new("GND").with_pins([NetPin::new(PinRef::new("U1", "9"))]));

        let filled = netlist.apply_symbols(|reference| (reference == "U1").then_some(&symbol));
        assert_eq!(filled, 2);

        let (_, rf) = netlist.find_by_name("N1").expect("N1");
        assert_eq!(rf.pins[0].function.as_deref(), Some("ANT"));
        let (_, gnd) = netlist.find_by_name("GND").expect("GND");
        assert_eq!(gnd.pins[0].function.as_deref(), Some("AVSS"));
    }

    /// A function name that is already on a pin is not overwritten.
    #[test]
    fn an_existing_function_name_is_left_alone() {
        let symbol = radio();
        let mut netlist = Netlist::new();
        netlist.add(
            Net::new("N1")
                .with_pins([NetPin::new(PinRef::new("U1", "21")).with_function("ANT_ALT")]),
        );
        assert_eq!(
            netlist.apply_symbols(|_| Some(&symbol)),
            0,
            "must not be overwritten"
        );
        let (_, net) = netlist.find_by_name("N1").expect("N1");
        assert_eq!(net.pins[0].function.as_deref(), Some("ANT_ALT"));
    }

    #[test]
    fn a_pin_with_no_symbol_is_left_empty() {
        let mut netlist = Netlist::new();
        netlist.add(Net::new("X").with_pins([NetPin::new(PinRef::new("R9", "1"))]));
        assert_eq!(netlist.apply_symbols(|_| None), 0);
        let (_, net) = netlist.find_by_name("X").expect("X");
        assert!(net.pins[0].function.is_none());
    }

    #[test]
    fn a_single_unit_part_reports_one_unit() {
        assert_eq!(radio().unit_count(), 1);
    }

    /// A quad part is 4 units. **It is still one component.**
    #[test]
    fn a_multi_unit_part_counts_its_units() {
        let symbol = Symbol::new("LM324").with_pins([
            SymbolPin::new("1", "OUT", PinRole::Output).in_unit(1),
            SymbolPin::new("7", "OUT", PinRole::Output).in_unit(2),
            SymbolPin::new("14", "OUT", PinRole::Output).in_unit(4),
            SymbolPin::new("4", "V+", PinRole::PowerIn).in_unit(0),
        ]);
        assert_eq!(symbol.unit_count(), 4);
        assert_eq!(
            symbol.pin("4").map(|pin| pin.unit),
            Some(0),
            "power is common"
        );
    }

    #[test]
    fn a_symbol_round_trips_through_json() {
        let symbol = radio();
        let json = serde_json::to_string(&symbol).expect("serialize");
        let back: Symbol = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, symbol);
        // The default unit number is not written
        assert!(!json.contains("\"unit\""), "{json}");
    }
}
