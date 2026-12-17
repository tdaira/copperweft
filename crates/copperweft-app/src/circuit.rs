//! Builds the circuit from "what was written".
//!
//! # Why it is taken as a declaration
//!
//! The AI thinks of a circuit not as one operation at a time (add a component, connect a pin)
//! but as **the whole circuit**. Taking the whole in one file and letting the tool work out the
//! difference from the current design leaves no half-finished circuit behind when something
//! stops midway. To fix it, the same file is edited and applied again.
//!
//! # A person's work is not erased
//!
//! When applied again, **the components that remain keep their positions** (on the schematic and on the board).
//! Nets carry over by name, so the nets of tracks already routed do not change either.
//!
//! # Changing the circuit when the board already exists
//!
//! The schematic and the layout are moved between freely ([`crate::design`]). Fixing the circuit
//! after routing the board is ordinary, so the result is handed back **in a state where only the changed part of the board needs redoing**:
//!
//! - Added components are lined up outside the board, to its right. Placed at the origin they
//!   overlap the components and tracks there, "which one is new" cannot be seen, and unrelated violations pile up
//! - For a net that lost a pin, or a net connected to a component whose shape changed, **only the tracks the machine routed** are discarded.
//!   Left in place, a track would still reach a pin that is no longer connected (a short). Tracks a person routed and
//!   antennas are kept: whether they may be deleted is for a person to decide. The checks show them as violations
//! - For a net that only gained pins, the routed tracks are kept as they are (only what is missing needs routing)
//! - Copper of a net that no longer exists: the machine's tracks are discarded, and a person's copper is kept with no net

use std::collections::{BTreeMap, BTreeSet};

use copperweft_library::Library;
use copperweft_model::{Component, Net, NetPin, NetRole, PinRef, Placed, Sourcing, SymbolInstance};
use serde::{Deserialize, Serialize};

use crate::App;

/// The whole circuit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct CircuitSpec {
    /// **Must be written**, even when empty: a file without it is not a circuit,
    /// and read as "no parts" it would delete the whole design.
    pub(crate) parts: Vec<PartSpec>,
    #[serde(default)]
    pub(crate) nets: Vec<NetSpec>,
}

impl CircuitSpec {
    /// Reads a circuit file. **A file without `parts` is refused**: the reply of
    /// `circuit show` holds the circuit under `circuit`, and applied as it is it
    /// would otherwise be read as an empty circuit.
    pub(crate) fn read(text: &str) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|why| why.to_string())?;
        if value.get("parts").is_none() {
            return Err(if value.get("circuit").is_some() {
                "this is the reply of `circuit show`, not a circuit: write the object found \
                 under `circuit` (the one with `parts` and `nets`) to the file and apply that"
                    .into()
            } else {
                "a circuit has `parts` (and `nets`) at the top level; this file has no `parts`. \
                 Nothing was changed"
                    .into()
            });
        }
        serde_json::from_str(text).map_err(|why| why.to_string())
    }
}

/// One part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartSpec {
    /// Reference designator (`U1`).
    #[serde(rename = "ref")]
    pub(crate) reference: String,
    /// The part in the library (the `mpn` in `parts.json`).
    pub(crate) part: String,
    /// Value (`100nF`). May be empty for an IC (the part number is shown).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) value: String,
    /// The functional block it is grouped into on the schematic (`Power`, `RF`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) block: Option<String>,
    /// Not populated (only the lands are provided).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) dnp: Option<bool>,
    /// Why this part and this value (which part of the datasheet it rests on). **A lead for a person to check.**
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) why: String,
}

/// One net.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NetSpec {
    pub(crate) name: String,
    /// Role. If not written, it is inferred from the pins' function names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) role: Option<NetRole>,
    /// In the form `U1.10`.
    pub(crate) pins: Vec<String>,
    /// Pins that are not left to autorouting; a person (or a dedicated generator) connects them. An antenna's feed point, for example.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) by_hand: Vec<String>,
}

fn pin_of(text: &str) -> Option<PinRef> {
    let (reference, pad) = text.rsplit_once('.')?;
    (!reference.is_empty() && !pad.is_empty()).then(|| PinRef::new(reference, pad))
}

impl App {
    /// Returns the current circuit in the written form.
    pub(crate) fn circuit_spec(&self) -> CircuitSpec {
        let parts = self
            .board
            .components
            .values()
            .map(|component| PartSpec {
                reference: component.reference.clone(),
                part: component
                    .sourcing
                    .as_ref()
                    .and_then(|sourcing| sourcing.mpn.clone())
                    .unwrap_or_default(),
                value: component.value.clone(),
                block: self
                    .schematic
                    .get(&component.reference)
                    .and_then(|instance| instance.block.clone()),
                dnp: Some(component.dnp),
                why: component
                    .sourcing
                    .as_ref()
                    .and_then(|sourcing| sourcing.description.clone())
                    .unwrap_or_default(),
            })
            .collect();
        let nets = self
            .board
            .netlist
            .nets()
            .map(|net| NetSpec {
                name: net.name.clone(),
                role: net.role.is_known().then_some(net.role),
                pins: net
                    .pins
                    .iter()
                    .map(|pin| format!("{}.{}", pin.pin.reference, pin.pin.pad))
                    .collect(),
                by_hand: net
                    .manually_connected_pins()
                    .map(|pin| format!("{}.{}", pin.pin.reference, pin.pin.pad))
                    .collect(),
            })
            .collect();
        CircuitSpec { parts, nets }
    }

    /// Applies the written circuit. **If there is even one mistake, nothing changes** (all mistakes are returned together).
    ///
    /// Returns the numbers of parts and nets added and removed.
    pub(crate) fn apply_circuit(
        &mut self,
        spec: &CircuitSpec,
        library: &Library,
    ) -> Result<serde_json::Value, Vec<String>> {
        let mut problems: Vec<String> = Vec::new();

        // 1. Look the parts up in the library
        let mut resolved = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for part in &spec.parts {
            if !seen.insert(part.reference.as_str()) {
                problems.push(format!(
                    "reference designator {} appears twice",
                    part.reference
                ));
                continue;
            }
            let Some(entry) = library.find(&part.part) else {
                problems.push(format!(
                    "{}: part {} is not in the library (search with `lib search`, \
                     or create it from the datasheet and add it with `lib put-part`)",
                    part.reference, part.part
                ));
                continue;
            };
            let symbol = match library.symbol(&entry.symbol) {
                Ok(symbol) => symbol,
                Err(why) => {
                    problems.push(format!("{}: {why}", part.reference));
                    continue;
                }
            };
            let footprint = match library.footprint(&entry.footprint) {
                Ok(footprint) => footprint,
                Err(why) => {
                    problems.push(format!("{}: {why}", part.reference));
                    continue;
                }
            };
            resolved.push((part, entry.clone(), symbol, footprint));
        }

        // 2. Check the pins of the nets
        let pins_of: BTreeMap<&str, BTreeSet<&str>> = resolved
            .iter()
            .map(|(part, _, symbol, _)| {
                (
                    part.reference.as_str(),
                    symbol.pins.iter().map(|pin| pin.number.as_str()).collect(),
                )
            })
            .collect();
        let mut used: BTreeMap<PinRef, &str> = BTreeMap::new();
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for net in &spec.nets {
            if !names.insert(net.name.as_str()) {
                problems.push(format!("net {} appears twice", net.name));
            }
            for text in net.pins.iter().chain(&net.by_hand) {
                let Some(pin) = pin_of(text) else {
                    problems.push(format!(
                        "net {}: pin {text} is not in the form `reference designator.pin number`",
                        net.name
                    ));
                    continue;
                };
                match pins_of.get(pin.reference.as_str()) {
                    None => {
                        // A part missing from the library has already been reported above
                        if !spec
                            .parts
                            .iter()
                            .any(|part| part.reference == pin.reference)
                        {
                            problems.push(format!(
                                "net {}: part {} is not in parts",
                                net.name, pin.reference
                            ));
                        }
                    }
                    Some(known) if !known.contains(pin.pad.as_str()) => problems.push(format!(
                        "net {}: {} has no pin {} (it has {})",
                        net.name,
                        pin.reference,
                        pin.pad,
                        known.iter().copied().collect::<Vec<_>>().join(" ")
                    )),
                    Some(_) => {}
                }
            }
            for text in &net.by_hand {
                if !net.pins.contains(text) {
                    problems.push(format!(
                        "net {}: {text} in by_hand is not in pins",
                        net.name
                    ));
                }
            }
            for text in &net.pins {
                if let Some(pin) = pin_of(text)
                    && let Some(other) = used.insert(pin, net.name.as_str())
                    && other != net.name
                {
                    problems.push(format!(
                        "pin {text} is in both net {other} and net {}",
                        net.name
                    ));
                }
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }

        // The record that lets the board catch up: the pins of each net before applying
        let pins_before: BTreeMap<String, BTreeSet<String>> = self
            .board
            .netlist
            .nets()
            .map(|net| {
                (
                    net.name.clone(),
                    net.pins
                        .iter()
                        .map(|pin| format!("{}.{}", pin.pin.reference, pin.pin.pad))
                        .collect(),
                )
            })
            .collect();
        // Components whose footprint was replaced (the pad positions change, so the connected tracks no longer fit)
        let mut reshaped: BTreeSet<String> = BTreeSet::new();

        // 3. Bring the components in line. Components that remain keep their positions
        let wanted: BTreeSet<&str> = spec
            .parts
            .iter()
            .map(|part| part.reference.as_str())
            .collect();
        let before: BTreeSet<String> = self
            .board
            .components
            .values()
            .map(|component| component.reference.clone())
            .collect();
        let removed: Vec<String> = before
            .iter()
            .filter(|reference| !wanted.contains(reference.as_str()))
            .cloned()
            .collect();
        self.board
            .components
            .retain(|_, component| wanted.contains(component.reference.as_str()));
        let mut added: Vec<String> = Vec::new();
        for (part, entry, symbol, footprint) in resolved {
            // A footprint with the same name and the same shape is reused
            let existing = self
                .board
                .footprints
                .iter()
                .find(|(_, held)| held.name == footprint.name && held.pads == footprint.pads)
                .map(|(id, _)| *id);
            let footprint_id = existing.unwrap_or_else(|| self.board.footprints.insert(footprint));
            let sourcing = Sourcing {
                mpn: Some(entry.mpn.clone()),
                manufacturer: (!entry.manufacturer.is_empty()).then(|| entry.manufacturer.clone()),
                description: (!part.why.is_empty()).then(|| part.why.clone()),
                stock: None,
                catalog: Some("library".into()),
            };
            let value = if part.value.is_empty() {
                entry.mpn.clone()
            } else {
                part.value.clone()
            };
            match self
                .board
                .components
                .values_mut()
                .find(|component| component.reference == part.reference)
            {
                Some(component) => {
                    if component.footprint != footprint_id
                        && !self
                            .board
                            .footprints
                            .get(component.footprint)
                            .zip(self.board.footprints.get(footprint_id))
                            .is_some_and(|(a, b)| {
                                a.name == b.name
                                    && a.pads.len() == b.pads.len()
                                    && a.pads.iter().zip(&b.pads).all(|(a, b)| a.same_copper(b))
                            })
                    {
                        reshaped.insert(part.reference.clone());
                    }
                    component.footprint = footprint_id;
                    component.value = value;
                    component.sourcing = Some(sourcing);
                    if let Some(dnp) = part.dnp {
                        component.dnp = dnp;
                    }
                }
                None => {
                    let mut component = Component::new(
                        part.reference.clone(),
                        footprint_id,
                        copperweft_geom::Point::ORIGIN,
                    )
                    .with_value(value);
                    component.sourcing = Some(sourcing);
                    component.dnp = part.dnp.unwrap_or_default();
                    component.provenance.author = copperweft_edit::Author::Agent;
                    self.board.components.insert(component);
                    added.push(part.reference.clone());
                }
            }
            // The project carries the symbols (one with the same name is replaced)
            match self
                .symbols
                .iter_mut()
                .find(|held| held.name == symbol.name)
            {
                Some(held) => *held = symbol.clone(),
                None => self.symbols.push(symbol.clone()),
            }
            // How it appears on the schematic. A new component is placed provisionally and left to the rearrangement right after
            match self.schematic.get_mut(&part.reference) {
                Some(instance) => {
                    instance.symbol = symbol.name.clone();
                    instance.block = part.block.clone();
                }
                None => {
                    let mut instance = SymbolInstance::new(
                        part.reference.clone(),
                        symbol.name.clone(),
                        copperweft_geom::Point::ORIGIN,
                    )
                    .placed_by(Placed::Auto);
                    instance.block = part.block.clone();
                    self.schematic.symbols.push(instance);
                }
            }
        }
        self.schematic
            .symbols
            .retain(|instance| wanted.contains(instance.reference.as_str()));

        // 4. Bring the nets in line. **They carry over by name** (the nets of routed copper do not change)
        let wanted_nets: BTreeSet<&str> = spec.nets.iter().map(|net| net.name.as_str()).collect();
        let gone: Vec<_> = self
            .board
            .netlist
            .iter()
            .filter(|(_, net)| !wanted_nets.contains(net.name.as_str()))
            .map(|(id, _)| id)
            .collect();
        let dropped_nets = gone.len();
        for id in &gone {
            self.board.netlist.remove(*id);
        }
        let mut new_nets = 0usize;
        for net in &spec.nets {
            let pins: Vec<NetPin> = net
                .pins
                .iter()
                .filter_map(|text| {
                    let pin = NetPin::new(pin_of(text)?);
                    Some(if net.by_hand.contains(text) {
                        pin.manually_connected()
                    } else {
                        pin
                    })
                })
                .collect();
            match self.board.netlist.find_by_name_mut(&net.name) {
                Some(held) => {
                    held.pins = pins;
                    if let Some(role) = net.role {
                        held.role = role;
                    }
                }
                None => {
                    let mut made = Net::new(net.name.clone()).with_pins(pins);
                    if let Some(role) = net.role {
                        made.role = role;
                    }
                    self.board.netlist.add(made);
                    new_nets += 1;
                }
            }
        }
        // Fill in the pins' function names before inferring roles (inference rests on the function names)
        let schematic = &self.schematic;
        let symbols = &self.symbols;
        self.board.netlist.apply_symbols(|reference| {
            let name = &schematic.get(reference)?.symbol;
            symbols.iter().find(|symbol| &symbol.name == name)
        });
        self.board.netlist.apply_inferred_roles();

        // 5. Let the board catch up ("Changing the circuit when the board already exists" in the module documentation)
        let stale: BTreeMap<copperweft_model::NetId, String> = self
            .board
            .netlist
            .iter()
            .filter(|(_, net)| {
                let lost_a_pin = pins_before.get(&net.name).is_some_and(|before| {
                    before.iter().any(|pin| {
                        !net.pins
                            .iter()
                            .any(|now| format!("{}.{}", now.pin.reference, now.pin.pad) == *pin)
                    })
                });
                lost_a_pin
                    || net
                        .pins
                        .iter()
                        .any(|pin| reshaped.contains(&pin.pin.reference))
            })
            .map(|(id, net)| (id, net.name.clone()))
            .collect();
        let copper_before = self.board.tracks.len() + self.board.vias.len();
        let unwanted = |net: Option<copperweft_model::NetId>| {
            net.is_some_and(|net| stale.contains_key(&net) || gone.contains(&net))
        };
        // Locked machine copper is kept like a person's (`board lock`)
        self.board.tracks.retain(|_, track| {
            !(crate::layout::droppable(&track.provenance) && unwanted(track.net))
        });
        self.board
            .vias
            .retain(|_, via| !(crate::layout::droppable(&via.provenance) && unwanted(via.net)));
        let dropped_copper = copper_before - self.board.tracks.len() - self.board.vias.len();
        // A person's copper (and locked copper) on a net that no longer exists. Kept, with no net
        let orphaned = |net: &mut Option<copperweft_model::NetId>| {
            if net.is_some_and(|net| gone.contains(&net)) {
                *net = None;
            }
        };
        self.board
            .tracks
            .values_mut()
            .for_each(|track| orphaned(&mut track.net));
        self.board
            .vias
            .values_mut()
            .for_each(|via| orphaned(&mut via.net));
        self.board
            .zones
            .values_mut()
            .for_each(|zone| orphaned(&mut zone.net));
        let parked = self.park_new_parts(&added);
        if dropped_copper > 0 || !gone.is_empty() || !parked.is_empty() {
            self.proposal = None;
            self.refill_zones();
        }

        self.layout_schematic();
        self.invalidate_drc();
        Ok(serde_json::json!({
            "parts": self.board.components.len(),
            "nets": self.board.netlist.len(),
            "added_parts": added,
            "removed_parts": removed,
            "new_nets": new_nets,
            "signal_issues":self.signal_issues(),
            "power":self.power_report(),
            "pin_issues":self.pin_issues(),
            "removed_nets": dropped_nets,
            "board": {
                "parked_outside": parked,
                "dropped_machine_copper": dropped_copper,
                "nets_to_route_again": stale.into_values().collect::<Vec<_>>(),
            },
        }))
    }

    /// Runs ERC and puts the result in the form of a tool's reply.
    pub(crate) fn erc_summary(&mut self) -> serde_json::Value {
        self.run_erc();
        let drawing = self.drawing();
        let loose: Vec<String> = drawing
            .unconnected
            .iter()
            .map(|mark| format!("{}.{}", mark.reference, mark.pin))
            .collect();
        let missing = drawing.missing.clone();
        let Some(report) = &self.erc.report else {
            return serde_json::json!({ "ran": false, "why": self.status });
        };
        let list = |items: Vec<&copperweft_circuit::ErcViolation>| -> Vec<serde_json::Value> {
            items
                .into_iter()
                .map(|violation| {
                    serde_json::json!({
                        "net": violation.net,
                        "message": violation.message,
                        "pins": violation
                            .pins
                            .iter()
                            .map(|pin| format!("{}.{}", pin.reference, pin.pad))
                            .collect::<Vec<_>>(),
                    })
                })
                .collect()
        };
        serde_json::json!({
            "ran": true,
            "errors": list(report.errors().collect()),
            "warnings": list(report.warnings().collect()),
            "checked_nets": report.checked_nets,
            "skipped_nets": report.skipped_nets,
            "unconnected_pins": loose,
            "parts_without_symbol": missing,
        })
    }
}
