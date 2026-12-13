//! The **role** of a net.
//!
//! A net name is only a label for people to read. Looking at `N1` and `N2` does not
//! tell you that they are a 50Ω matching network. **A role puts that in a form a machine can read.**
//!
//! # Why a role and not a class
//!
//! A net class ([`copperweft_rules::NetClass`]) holds **an answer**: "track width 0.4mm, clearance 0.2mm".
//! A role holds **a fact**: "this is a high-impedance sense line".
//!
//! Getting the order backwards breaks the design. A person first knows "what this line is",
//! and decides the dimensions from that. Starting from the dimensions,
//!
//! - when the board goes from 2 layers to 4, the numbers of every class have to be redone by hand
//! - nobody knows any more "why keep 0.5mm away", and whoever wants to tighten it just does
//! - **rules that only mean something for a pair cannot be written.** Keeping a switch node away
//!   from a sense line is needed only when the two run side by side. A class holds only its own values, so it cannot express this
//!
//! With roles, classes and condition expressions can both be **derived from the role**. The derivation
//! is the job of [`copperweft_rules::RolePolicy`]. All that is held here is the facts.
//!
//! # Who assigns it
//!
//! 1. The circuit-design AI embeds it in its output (the strongest. It is the design intent itself)
//! 2. A person corrects it in the window
//! 3. [`Netlist::infer_roles`] infers it (for a netlist that was merely imported)
//!
//! Inference takes the pin function names from the datasheet (`ANT`, `XC1`, `AIN6`, `DECRF`) as its evidence.
//! **Pin function names, not net names, are the main source** because even when the name is `N1`
//! the function name says `ANT`. A person names what inference leaves undecided.

use std::collections::BTreeMap;

use copperweft_i18n::tr;
use serde::{Deserialize, Serialize};

use crate::net::{Net, NetId, Netlist, PinRef};

/// The role a net plays in the circuit.
///
/// **Divided by electrical nature.** Dividing by use, such as "for the sensor" or "for the motor",
/// mixes fast and slow signals in the same use, and rules can no longer be written.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum NetRole {
    /// Not decided yet. This is where a net is right after import.
    #[default]
    Unknown,
    /// The reference plane. The path of the return current, and the reference for every other signal.
    Ground,
    /// A DC power rail. It carries current, so it needs track width.
    Power,
    /// The switch node of an inductor. **dV/dt is large, and it is a source of radiation.**
    ///
    /// Keep its area small and keep it away from weak signals. The `SW` of a buck converter
    /// and the `DCC` of an SoC's built-in DC/DC are this.
    PowerSwitchNode,
    /// A reference voltage. If this shifts, every measurement referenced to it shifts.
    AnalogReference,
    /// A high-impedance analog sense line. **The weakest.**
    ///
    /// The output of a voltage divider or thermistor. With an output impedance of tens of kΩ to MΩ,
    /// even a slight coupling capacitance puts noise on it.
    AnalogSense,
    /// An ordinary digital signal. GPIO, interrupt, enable.
    Digital,
    /// A shared bus. Like SPI / I2C it **toggles all the time**, so it is also an aggressor.
    Bus,
    /// Crystal oscillators and clocks. If disturbed, the time base of the whole system goes wrong.
    Clock,
    /// RF. Matching networks and feed lines. **Parasitic capacitance alone is enough to break the match.**
    Rf,
    /// Debug and programming. Quiet during operation, but development stops if it is not connected.
    Debug,
}

impl NetRole {
    /// Every role. Used for lists in the UI and for checking that rules are exhaustive.
    pub const ALL: [NetRole; 11] = [
        NetRole::Unknown,
        NetRole::Ground,
        NetRole::Power,
        NetRole::PowerSwitchNode,
        NetRole::AnalogReference,
        NetRole::AnalogSense,
        NetRole::Digital,
        NetRole::Bus,
        NetRole::Clock,
        NetRole::Rf,
        NetRole::Debug,
    ];

    /// The name used in condition expressions and JSON. **Round-trips with [`Self::parse`].**
    pub const fn name(self) -> &'static str {
        match self {
            NetRole::Unknown => "unknown",
            NetRole::Ground => "ground",
            NetRole::Power => "power",
            NetRole::PowerSwitchNode => "power_switch_node",
            NetRole::AnalogReference => "analog_reference",
            NetRole::AnalogSense => "analog_sense",
            NetRole::Digital => "digital",
            NetRole::Bus => "bus",
            NetRole::Clock => "clock",
            NetRole::Rf => "rf",
            NetRole::Debug => "debug",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        NetRole::ALL.into_iter().find(|role| role.name() == name)
    }

    /// The name shown in the window.
    pub fn label(self) -> &'static str {
        match self {
            NetRole::Unknown => tr!("Unclassified"),
            NetRole::Ground => tr!("Ground"),
            NetRole::Power => tr!("Power"),
            NetRole::PowerSwitchNode => tr!("Switch node"),
            NetRole::AnalogReference => tr!("Reference voltage"),
            NetRole::AnalogSense => tr!("Analog sense"),
            NetRole::Digital => tr!("Digital"),
            NetRole::Bus => tr!("Bus"),
            NetRole::Clock => tr!("Clock"),
            NetRole::Rf => tr!("RF"),
            NetRole::Debug => tr!("Debug"),
        }
    }

    /// Whether it is decided.
    pub const fn is_known(self) -> bool {
        !matches!(self, NetRole::Unknown)
    }
}

impl core::fmt::Display for NetRole {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

// ── Inference ─────────────────────────────────────────

/// The evidence for judging the role to be what it is.
///
/// **The evidence is not thrown away.** If "why is N1 RF?" cannot be answered,
/// the person does not trust the inference and ends up reassigning everything by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleEvidence {
    /// From a pin function name in the datasheet. The strongest evidence.
    PinFunction { pin: PinRef, function: String },
    /// From the spelling of the net name.
    NetName { pattern: &'static str },
    /// Propagated from an RF net by following a series inductor.
    ///
    /// A matching network is a ladder of "series inductor + shunt capacitor",
    /// and the shunt side goes to GND. **Only inductors are followed**, so GND is not contaminated.
    RfLadder { from: String, through: String },
}

impl core::fmt::Display for RoleEvidence {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RoleEvidence::PinFunction { pin, function } => f.write_str(&tr!(
                "Function name {function} of {pin}",
                pin = pin,
                function = format!("{function:?}")
            )),
            RoleEvidence::NetName { pattern } => f.write_str(&tr!(
                "Net name contains {pattern}",
                pattern = format!("{pattern:?}")
            )),
            RoleEvidence::RfLadder { from, through } => f.write_str(&tr!(
                "Propagated from {from} through {through}",
                from = from,
                through = through
            )),
        }
    }
}

/// An inferred role and its evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleGuess {
    pub role: NetRole,
    pub evidence: RoleEvidence,
}

/// The table from pin function name to role. **Entries higher up are stronger.**
///
/// The order matters. A function name such as `PA3/AIN2` reads as both a GPIO and an
/// analog input. Analog is looked at first, so it becomes a sense line.
/// The other way round, every ADC input would become plain digital.
const FUNCTION_TABLE: &[(NetRole, &[&str])] = &[
    // `AVSS` / `DVSS` are spellings symbol libraries use. Symbols are a source of
    // function names, so they **arrive in that spelling**.
    (
        NetRole::Ground,
        &[
            "GND", "GNDA", "AGND", "DGND", "PGND", "VSS", "VSSA", "AVSS", "DVSS", "VSSD", "GNDD",
        ],
    ),
    (
        NetRole::Rf,
        &["ANT", "ANT1", "ANT2", "RF", "RFIO", "RFIN", "RFOUT"],
    ),
    (
        NetRole::Clock,
        &[
            "XC1", "XC2", "XL1", "XL2", "XIN", "XOUT", "XTAL1", "XTAL2", "OSCIN", "OSCOUT",
        ],
    ),
    (
        NetRole::PowerSwitchNode,
        &["SW", "SW1", "LX", "DCC", "PHASE", "BOOT", "VLX"],
    ),
    (
        NetRole::AnalogReference,
        &["VREF", "VREFP", "VREFH", "AREF", "REF"],
    ),
    (
        NetRole::AnalogSense,
        &[
            "AIN", "AIN0", "AIN1", "AIN2", "AIN3", "AIN4", "AIN5", "AIN6", "AIN7", "ADC", "NTC",
            "ICHG", "ISET", "IREF", "VSENSE", "ISENSE", "TEMP", "THERM",
        ],
    ),
    (
        NetRole::Power,
        &[
            "VDD", "VDDA", "VDDH", "VDDIO", "VDDCORE", "VCORE", "VCC", "VCCIO", "AVDD", "DVDD",
            "VBAT", "VBUS", "VSYS", "VIN", "VIN1", "VIN2", "VOUT", "VOUTA", "VOUTB", "VTG", "VREG",
            "DEC", "DECA", "DECD", "DECRF",
        ],
    ),
    (
        NetRole::Debug,
        &[
            "SWDIO", "SWDCLK", "SWCLK", "SWO", "TCK", "TMS", "TDI", "TDO", "RESET", "NRST", "RST",
        ],
    ),
    (
        NetRole::Bus,
        &[
            "SCL", "SCLK", "SCK", "SDA", "SDO", "SDI", "SI", "SO", "MISO", "MOSI", "CS", "NCS",
            "SS", "SIO0", "SIO1", "SIO2", "SIO3", "SA0",
        ],
    ),
];

/// Net name → role. The second choice when the pin function names did not decide it.
///
/// **Substring match.** `ADC_CH2` contains `ADC`, so it becomes a sense line.
const NAME_TABLE: &[(NetRole, &[&str])] = &[
    // **Control-line suffixes are looked at first.** `VSYS_MON_EN` is not a line that measures the
    // rail voltage but the GPIO that connects the divider used to measure it. If `_MON` pulled it
    // into being a sense line, a mere enable signal would get the strict rules for high impedance.
    (
        NetRole::Digital,
        &["_EN", "_ENABLE", "_INT", "_IRQ", "_RDY", "_STAT"],
    ),
    (NetRole::Ground, &["GND", "AGND", "DGND", "VSS"]),
    (NetRole::Rf, &["ANT", "_RF", "RF_"]),
    (NetRole::Clock, &["XTAL", "OSC", "32K"]),
    (NetRole::AnalogReference, &["VREF", "AREF"]),
    (
        NetRole::AnalogSense,
        &["ADC", "AIN", "SENSE", "_MON", "NTC", "TEMP", "THERM"],
    ),
    (
        NetRole::Debug,
        &["SWD", "SWCLK", "JTAG", "RESET", "NRST", "RST"],
    ),
    (NetRole::Bus, &["SPI", "I2C", "MISO", "MOSI", "SCL", "SDA"]),
    (
        NetRole::Power,
        &["VDD", "VCC", "VBAT", "VBUS", "VSYS", "VOUT", "PWR", "_PW"],
    ),
];

/// Normalises a pin function name into a form that can be compared.
///
/// `P1.13/RADIO(4)/AIN6` → `["P1.13", "RADIO", "AIN6"]`, `!RESET` → `["RESET"]`.
/// **Looked up by exact match.** With a substring match `DECRF` would turn into `RF`,
/// and the SoC's power decoupling would become an RF net.
fn tokens(function: &str) -> Vec<String> {
    function
        .split('/')
        .map(|part| {
            let part = part.trim().trim_start_matches('!').trim_start_matches('~');
            // Drop the parentheses of `RADIO(4)`
            let part = part.split('(').next().unwrap_or(part);
            part.to_ascii_uppercase()
        })
        .filter(|part| !part.is_empty())
        .collect()
}

/// Whether it is a GPIO pin name. Picks up `P0.02` / `P1.13` / `PA5` / `GPIO12`.
///
/// **The weakest evidence.** Used only when nothing else matched.
fn is_gpio(token: &str) -> bool {
    if let Some(rest) = token.strip_prefix("GPIO") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    let mut chars = token.chars();
    if chars.next() != Some('P') {
        return false;
    }
    let rest: String = chars.collect();
    if rest.is_empty() {
        return false;
    }
    // "Port number + pin number" such as `P0.02`
    let numeric = rest.chars().all(|c| c.is_ascii_digit() || c == '.')
        && rest.chars().any(|c| c.is_ascii_digit());
    // "Port name + number" such as `PA5`. **Port names are limited to A–K.**
    // Allowing any single letter would make plain function names such as `PR1`
    // (the priority setting pin of a power multiplexer) look like GPIO too.
    let lettered = rest.len() >= 2
        && rest.starts_with(|c: char| c.is_ascii_uppercase() && c <= 'K')
        && rest[1..].chars().all(|c| c.is_ascii_digit());
    numeric || lettered
}

/// Infers the role by looking at one net alone.
///
/// **It does not look at other nets.** Things that "cannot be known without looking next door",
/// such as an RF matching network, are filled in afterwards by [`Netlist::infer_roles`].
pub fn infer_role(net: &Net) -> Option<RoleGuess> {
    // 1. Pin function names. The strongest, because it is what the datasheet says.
    for (role, names) in FUNCTION_TABLE {
        for pin in &net.pins {
            let Some(function) = &pin.function else {
                continue;
            };
            for token in tokens(function) {
                if names.contains(&token.as_str()) {
                    return Some(RoleGuess {
                        role: *role,
                        evidence: RoleEvidence::PinFunction {
                            pin: pin.pin.clone(),
                            function: function.clone(),
                        },
                    });
                }
            }
        }
    }

    // 2. The net name.
    let upper = net.name.to_ascii_uppercase();
    for (role, patterns) in NAME_TABLE {
        for pattern in *patterns {
            if upper.contains(pattern) {
                return Some(RoleGuess {
                    role: *role,
                    evidence: RoleEvidence::NetName { pattern },
                });
            }
        }
    }

    // 3. If it is only connected to a GPIO, it is an ordinary digital signal.
    for pin in &net.pins {
        let Some(function) = &pin.function else {
            continue;
        };
        if tokens(function).iter().any(|t| is_gpio(t)) {
            return Some(RoleGuess {
                role: NetRole::Digital,
                evidence: RoleEvidence::PinFunction {
                    pin: pin.pin.clone(),
                    function: function.clone(),
                },
            });
        }
    }

    None
}

/// Whether the reference designator is a series inductor of the form "`L` + digits".
///
/// Only digits are accepted, to reject `LED1`. Used to follow the ladder of a matching network.
fn is_inductor(reference: &str) -> bool {
    let Some(rest) = reference.strip_prefix('L') else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}

impl Netlist {
    /// Infers the roles of the whole netlist. **Does not change the board.**
    ///
    /// After inferring net by net ([`infer_role`]), it spreads from RF nets along series
    /// inductors as far as the matching network. This is the path by which the unnamed nets of
    /// a matching ladder are decided from the one net that carries the `ANT` pin.
    ///
    /// Nets that already have a role are **left alone**. What a person or the AI specified must not lose to inference.
    pub fn infer_roles(&self) -> BTreeMap<NetId, RoleGuess> {
        let mut found: BTreeMap<NetId, RoleGuess> = BTreeMap::new();
        for (id, net) in self.iter() {
            if net.role.is_known() {
                continue;
            }
            if let Some(guess) = infer_role(net) {
                found.insert(id, guess);
            }
        }

        // The set whose role can be considered decided (existing + inferred this time)
        let role_of = |id: NetId, found: &BTreeMap<NetId, RoleGuess>| -> NetRole {
            found.get(&id).map_or_else(
                || self.get(id).map_or(NetRole::Unknown, |net| net.role),
                |guess| guess.role,
            )
        };

        // The two ends of a series inductor. Builds pairs such as `L2 → (N2, N3)`.
        let mut ladders: BTreeMap<&str, Vec<(NetId, &str)>> = BTreeMap::new();
        for (id, net) in self.iter() {
            for pin in &net.pins {
                if is_inductor(&pin.pin.reference) {
                    ladders
                        .entry(pin.pin.reference.as_str())
                        .or_default()
                        .push((id, net.name.as_str()));
                }
            }
        }

        // Follow the ladder from RF. Cross **only two-terminal inductors**.
        // Anything that looks like three or more terminals is an exceptional shape, such as
        // both ends being on the same net, and following it would change the meaning.
        loop {
            let mut grew = false;
            for (reference, ends) in &ladders {
                if ends.len() != 2 {
                    continue;
                }
                for (near, far) in [(0usize, 1usize), (1, 0)] {
                    let (from_id, from_name) = ends[near];
                    let (to_id, _) = ends[far];
                    if role_of(from_id, &found) != NetRole::Rf {
                        continue;
                    }
                    if role_of(to_id, &found).is_known() {
                        continue;
                    }
                    found.insert(
                        to_id,
                        RoleGuess {
                            role: NetRole::Rf,
                            evidence: RoleEvidence::RfLadder {
                                from: from_name.to_owned(),
                                through: (*reference).to_owned(),
                            },
                        },
                    );
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }

        found
    }

    /// Actually writes the inferred roles. Returns how many nets were written.
    ///
    /// Nets that already have a role are not overwritten.
    pub fn apply_inferred_roles(&mut self) -> usize {
        let guesses = self.infer_roles();
        let count = guesses.len();
        for (id, guess) in guesses {
            if let Some(net) = self.get_mut(id) {
                net.role = guess.role;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::NetPin;

    fn net(name: &str, pins: &[(&str, &str, &str)]) -> Net {
        Net::new(name).with_pins(pins.iter().map(|(reference, pad, function)| {
            NetPin::new(PinRef::new(*reference, *pad)).with_function(*function)
        }))
    }

    fn role_of(net: &Net) -> NetRole {
        infer_role(net).map_or(NetRole::Unknown, |guess| guess.role)
    }

    #[test]
    fn role_names_round_trip() {
        for role in NetRole::ALL {
            assert_eq!(NetRole::parse(role.name()), Some(role), "{role}");
        }
        assert_eq!(NetRole::parse("no_such_role"), None);
    }

    #[test]
    fn role_names_match_the_json_form() {
        // Keeps condition expressions writable as `A.NetRole == 'power_switch_node'`
        let json = serde_json::to_string(&NetRole::PowerSwitchNode).unwrap();
        assert_eq!(json, "\"power_switch_node\"");
        assert_eq!(NetRole::PowerSwitchNode.name(), "power_switch_node");
    }

    #[test]
    fn the_default_role_is_unknown() {
        assert_eq!(NetRole::default(), NetRole::Unknown);
        assert!(!NetRole::Unknown.is_known());
        assert_eq!(Net::new("X").role, NetRole::Unknown);
    }

    /// With the function name `ANT`, the net is known to be RF even when it is named `N1`.
    #[test]
    fn the_antenna_pin_function_names_the_role() {
        let feed = net("N1", &[("L1", "1", "1"), ("U1", "21", "ANT")]);
        assert_eq!(role_of(&feed), NetRole::Rf);
    }

    /// `DECRF` is power decoupling. **With a substring match it would turn into `RF`.**
    #[test]
    fn decoupling_pins_are_power_not_rf() {
        let supply = net("N5", &[("C7", "1", "1"), ("U1", "23", "DECRF")]);
        assert_eq!(role_of(&supply), NetRole::Power);
    }

    #[test]
    fn crystal_pins_are_clocks() {
        assert_eq!(
            role_of(&net("N6", &[("U1", "24", "XC1"), ("Y1", "1", "1")])),
            NetRole::Clock
        );
        assert_eq!(
            role_of(&net("N7", &[("U1", "2", "PA1/XL1"), ("Y2", "2", "2")])),
            NetRole::Clock
        );
    }

    /// An alternate function that "might be usable", such as `CLK16M`, does not make it a clock.
    #[test]
    fn an_alternate_clock_function_does_not_make_a_clock_net() {
        let pad = net("PULSE", &[("TP2", "1", "1"), ("U1", "8", "PA6/CLK16M")]);
        assert_eq!(role_of(&pad), NetRole::Digital, "treated as GPIO");
    }

    /// Analog inputs are looked at before GPIO. **The other way round, every ADC line would become digital.**
    #[test]
    fn analog_inputs_win_over_the_gpio_name() {
        let adc = net("N8", &[("R4", "2", "2"), ("U1", "7", "PA3/AIN2")]);
        assert_eq!(role_of(&adc), NetRole::AnalogSense);
    }

    #[test]
    fn switch_nodes_are_told_apart_from_ordinary_supplies() {
        assert_eq!(
            role_of(&net("N9", &[("L4", "1", "1"), ("U1", "30", "DCC")])),
            NetRole::PowerSwitchNode
        );
        assert_eq!(
            role_of(&net("LX", &[("L5", "2", "2"), ("U2", "3", "SW")])),
            NetRole::PowerSwitchNode
        );
        assert_eq!(
            role_of(&net("3V3", &[("U2", "5", "VOUT"), ("U1", "12", "VDD")])),
            NetRole::Power
        );
    }

    #[test]
    fn the_reset_line_is_debug_even_when_negated() {
        let reset = net("N10", &[("R6", "1", "1"), ("U1", "19", "!RESET")]);
        assert_eq!(role_of(&reset), NetRole::Debug);
    }

    #[test]
    fn shared_bus_pins_make_a_bus() {
        let bus = net("N11", &[("U1", "16", "PB2"), ("U4", "6", "SDO/SA0")]);
        assert_eq!(role_of(&bus), NetRole::Bus);
    }

    #[test]
    fn ground_wins_over_the_other_pins_on_the_net() {
        // GND also carries a pin whose function name says something else
        let gnd = net("GND", &[("J2", "2", "GND"), ("U5", "4", "SELECT")]);
        assert_eq!(role_of(&gnd), NetRole::Ground);
    }

    #[test]
    fn the_net_name_is_the_second_source() {
        // Only a resistor and a connector. The function names are just numbers
        let vref = net("VREF", &[("J4", "3", "3"), ("R7", "1", "1")]);
        assert_eq!(role_of(&vref), NetRole::AnalogReference);
        assert!(matches!(
            infer_role(&vref).unwrap().evidence,
            RoleEvidence::NetName { .. }
        ));
    }

    /// A control-line suffix is read before the words that would make it a sense line.
    #[test]
    fn an_enable_line_is_digital_whatever_it_enables() {
        let enable = net("VSYS_MON_EN", &[("Q1", "1", "1"), ("R8", "2", "2")]);
        assert_eq!(role_of(&enable), NetRole::Digital);
        let sense = net("VSYS_MON", &[("R8", "1", "1"), ("R9", "1", "1")]);
        assert_eq!(role_of(&sense), NetRole::AnalogSense);
    }

    #[test]
    fn nothing_to_go_on_means_no_guess() {
        let mystery = net("N12", &[("R7", "2", "2"), ("R8", "1", "1")]);
        assert_eq!(
            infer_role(&mystery),
            None,
            "what cannot be known stays unknown"
        );
    }

    #[test]
    fn the_evidence_says_which_pin_decided_it() {
        let feed = net("N1", &[("L1", "1", "1"), ("U1", "21", "ANT")]);
        let guess = infer_role(&feed).expect("can be inferred");
        assert_eq!(
            guess.evidence,
            RoleEvidence::PinFunction {
                pin: PinRef::new("U1", "21"),
                function: "ANT".into(),
            }
        );
        assert_eq!(guess.evidence.to_string(), "Function name \"ANT\" of U1.21");
    }

    /// RF propagates along the ladder of the matching network. Only one net has `ANT` on it.
    #[test]
    fn rf_spreads_along_the_matching_ladder_but_stops_at_ground() {
        let mut netlist = Netlist::new();
        netlist.add(net("N1", &[("L1", "1", "1"), ("U1", "21", "ANT")]));
        netlist.add(net(
            "N2",
            &[("C4", "1", "1"), ("L1", "2", "2"), ("L2", "1", "1")],
        ));
        netlist.add(net(
            "N3",
            &[("C5", "1", "1"), ("L2", "2", "2"), ("J2", "1", "1")],
        ));
        // The other end of the shunt capacitors is GND
        netlist.add(net("GND", &[("C4", "2", "2"), ("C5", "2", "2")]));

        netlist.apply_inferred_roles();
        let role = |name: &str| netlist.find_by_name(name).expect(name).1.role;
        assert_eq!(role("N1"), NetRole::Rf, "from the ANT pin");
        assert_eq!(role("N2"), NetRole::Rf, "across L1");
        assert_eq!(role("N3"), NetRole::Rf, "across L2");
        assert_eq!(
            role("GND"),
            NetRole::Ground,
            "GND must not be made RF through the shunt capacitance"
        );
    }

    /// An LED starts with `L` but is not an inductor.
    #[test]
    fn leds_are_not_treated_as_series_inductors() {
        assert!(is_inductor("L2"));
        assert!(is_inductor("L15"));
        assert!(!is_inductor("LED1"));
        assert!(!is_inductor("L"));
    }

    #[test]
    fn an_existing_role_is_never_overwritten_by_a_guess() {
        let mut netlist = Netlist::new();
        // The function name says power, but the person says "it is a switch node"
        let id =
            netlist.add(net("N4", &[("U1", "31", "DECD")]).with_role(NetRole::PowerSwitchNode));
        assert_eq!(
            netlist.apply_inferred_roles(),
            0,
            "there is nothing to infer"
        );
        assert_eq!(netlist.get(id).unwrap().role, NetRole::PowerSwitchNode);
    }

    #[test]
    fn gpio_names_are_recognised_without_swallowing_everything() {
        assert!(is_gpio("P0.02"));
        assert!(is_gpio("P1.13"));
        assert!(is_gpio("PA5"));
        assert!(is_gpio("GPIO12"));
        assert!(!is_gpio("P"), "a lone P names no port pin");
        assert!(!is_gpio("PR1"));
        assert!(!is_gpio("PGND"));
    }

    #[test]
    fn tokens_split_alternates_and_strip_negation() {
        assert_eq!(tokens("P1.13/RADIO(4)/AIN6"), ["P1.13", "RADIO", "AIN6"]);
        assert_eq!(tokens("!RESET"), ["RESET"]);
        assert_eq!(tokens("sdo/sa0"), ["SDO", "SA0"]);
    }

    #[test]
    fn a_role_survives_the_json_round_trip() {
        let net = net("N1", &[("U1", "21", "ANT")]).with_role(NetRole::Rf);
        let json = serde_json::to_string(&net).expect("serialize");
        assert!(json.contains("\"rf\""), "{json}");
        let back: Net = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.role, NetRole::Rf);
    }

    #[test]
    fn an_unknown_role_is_left_out_of_the_json() {
        let json = serde_json::to_string(&Net::new("SIG")).expect("serialize");
        assert!(!json.contains("role"), "the default is not written: {json}");
    }
}
