//! Logical connections (the netlist).
//!
//! A pin is identified by the pair of a component reference (`U1`, `C3`) and a pad name (`12`, `IN`).
//! This is the stage before physical footprints are resolved, so a circuit applied by
//! commands and one read back from a project are handled in the same form.
//!
//! [`ConnectivityOwnership`] is set here, per net and per pin.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::id::{Id, Store};
use crate::provenance::{ConnectivityOwnership, Provenance};
use crate::role::NetRole;

/// The identifier of a net.
pub type NetId = Id<Net>;

/// A reference to a pin of a component.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PinRef {
    /// The component's reference designator. `U1`, `C3`, `J2` and the like.
    pub reference: String,
    /// The pad name. It can be a number or a name such as `IN` / `GND1`.
    pub pad: String,
}

impl PinRef {
    pub fn new(reference: impl Into<String>, pad: impl Into<String>) -> Self {
        Self {
            reference: reference.into(),
            pad: pad.into(),
        }
    }
}

impl core::fmt::Display for PinRef {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}.{}", self.reference, self.pad)
    }
}

/// One pin that belongs to a net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetPin {
    pub pin: PinRef,
    /// The function name in the datasheet. `VDD`, `ANT`, `!RESET` and the like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
    /// Overrides the connectivity ownership for this pin only. `None` follows the net's setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connectivity: Option<ConnectivityOwnership>,
}

impl NetPin {
    pub fn new(pin: PinRef) -> Self {
        Self {
            pin,
            function: None,
            connectivity: None,
        }
    }

    pub fn with_function(mut self, function: impl Into<String>) -> Self {
        self.function = Some(function.into());
        self
    }

    /// Marks this pin as "already connected with copper by a person".
    ///
    /// Used for pins that connect to hand-drawn RF structures (DESIGN.md, "The antenna that is not in the netlist").
    pub fn manually_connected(mut self) -> Self {
        self.connectivity = Some(ConnectivityOwnership::Manual);
        self
    }
}

/// One net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Net {
    pub name: String,
    /// The role it plays in the circuit. **The design rules are decided from this** (`copperweft_rules::RolePolicy`).
    ///
    /// Unlike a class, it holds "a fact", not "an answer". See [`NetRole`] for details.
    #[serde(default, skip_serializing_if = "is_unknown_role")]
    pub role: NetRole,
    /// The name of the net class it belongs to. Used to resolve rules.
    ///
    /// **Normally leave it empty.** It can be derived from the role, so it is written
    /// here only as an override: "treat just this one net differently".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    pub pins: Vec<NetPin>,
    /// The default connectivity ownership for the whole net. A per-pin setting takes priority.
    #[serde(default, skip_serializing_if = "is_auto")]
    pub connectivity: ConnectivityOwnership,
    #[serde(default)]
    pub provenance: Provenance,
}

fn is_auto(v: &ConnectivityOwnership) -> bool {
    *v == ConnectivityOwnership::Auto
}

fn is_unknown_role(v: &NetRole) -> bool {
    *v == NetRole::Unknown
}

impl Net {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            role: NetRole::Unknown,
            class: None,
            pins: Vec::new(),
            connectivity: ConnectivityOwnership::Auto,
            provenance: Provenance::default(),
        }
    }

    pub fn with_pins(mut self, pins: impl IntoIterator<Item = NetPin>) -> Self {
        self.pins.extend(pins);
        self
    }

    pub fn with_class(mut self, class: impl Into<String>) -> Self {
        self.class = Some(class.into());
        self
    }

    pub fn with_role(mut self, role: NetRole) -> Self {
        self.role = role;
        self
    }

    /// The connectivity ownership that effectively applies to this pin.
    ///
    /// The per-pin setting if there is one, otherwise the net's setting.
    pub fn connectivity_of(&self, pin: &NetPin) -> ConnectivityOwnership {
        pin.connectivity.unwrap_or(self.connectivity)
    }

    /// The pins that are taken to have been connected by hand by a person.
    pub fn manually_connected_pins(&self) -> impl Iterator<Item = &NetPin> {
        self.pins
            .iter()
            .filter(|p| self.connectivity_of(p) == ConnectivityOwnership::Manual)
    }

    pub fn find_pin(&self, pin: &PinRef) -> Option<&NetPin> {
        self.pins.iter().find(|p| &p.pin == pin)
    }
}

/// Errors that occur when handling a netlist.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetlistError {
    #[error("net name {name:?} is duplicated")]
    DuplicateNetName { name: String },
    #[error("pin {pin} belongs to more than one net ({first:?} and {second:?})")]
    PinInMultipleNets {
        pin: PinRef,
        first: String,
        second: String,
    },
}

/// A set of nets.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Netlist {
    nets: Store<Net>,
}

impl Netlist {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, net: Net) -> NetId {
        self.nets.insert(net)
    }

    pub fn get(&self, id: NetId) -> Option<&Net> {
        self.nets.get(id)
    }

    /// Adds a net under a given ID. **Needed so that undo can put it back under the same ID.**
    pub fn insert_with_id(&mut self, id: NetId, net: Net) {
        self.nets.insert_with_id(id, net);
    }

    pub fn remove(&mut self, id: NetId) -> Option<Net> {
        self.nets.remove(id)
    }

    pub fn get_mut(&mut self, id: NetId) -> Option<&mut Net> {
        self.nets.get_mut(id)
    }

    pub fn len(&self) -> usize {
        self.nets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nets.is_empty()
    }

    /// Iterates in ascending ID order.
    pub fn iter(&self) -> impl Iterator<Item = (NetId, &Net)> {
        self.nets.iter().map(|(&id, net)| (id, net))
    }

    pub fn nets(&self) -> impl Iterator<Item = &Net> {
        self.nets.values()
    }

    pub fn nets_mut(&mut self) -> impl Iterator<Item = &mut Net> {
        self.nets.values_mut()
    }

    pub fn find_by_name(&self, name: &str) -> Option<(NetId, &Net)> {
        self.nets
            .iter()
            .find(|(_, net)| net.name == name)
            .map(|(&id, net)| (id, net))
    }

    pub fn find_by_name_mut(&mut self, name: &str) -> Option<&mut Net> {
        self.nets.values_mut().find(|net| net.name == name)
    }

    /// Builds an index from pin to net.
    pub fn pin_index(&self) -> BTreeMap<PinRef, NetId> {
        let mut index = BTreeMap::new();
        for (id, net) in self.iter() {
            for pin in &net.pins {
                index.insert(pin.pin.clone(), id);
            }
        }
        index
    }

    /// Checks the consistency of the netlist.
    ///
    /// Finds duplicated net names and the contradiction of one pin belonging to several nets.
    pub fn validate(&self) -> Result<(), Vec<NetlistError>> {
        let mut errors = Vec::new();
        let mut seen_names: BTreeMap<&str, ()> = BTreeMap::new();
        let mut seen_pins: BTreeMap<&PinRef, &str> = BTreeMap::new();

        for net in self.nets() {
            if seen_names.insert(net.name.as_str(), ()).is_some() {
                errors.push(NetlistError::DuplicateNetName {
                    name: net.name.clone(),
                });
            }
            for pin in &net.pins {
                if let Some(first) = seen_pins.insert(&pin.pin, net.name.as_str()) {
                    errors.push(NetlistError::PinInMultipleNets {
                        pin: pin.pin.clone(),
                        first: first.to_owned(),
                        second: net.name.clone(),
                    });
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(reference: &str, pad: &str) -> NetPin {
        NetPin::new(PinRef::new(reference, pad))
    }

    #[test]
    fn pin_reference_displays_readably() {
        assert_eq!(PinRef::new("U1", "12").to_string(), "U1.12");
    }

    /// A pin a person connected with copper stays in its net and is told apart from the rest.
    #[test]
    fn a_manual_pin_stays_in_the_net_and_is_told_apart() {
        // J1.FEED reaches GND through the shorting stub of a hand-drawn antenna
        let net = Net::new("GND").with_pins([
            pin("C3", "1"),
            pin("U1", "44"),
            pin("J1", "GND1"),
            pin("J1", "FEED").manually_connected(),
        ]);

        assert_eq!(net.pins.len(), 4);
        let feed = net
            .find_pin(&PinRef::new("J1", "FEED"))
            .expect("in the net");
        assert_eq!(net.connectivity_of(feed), ConnectivityOwnership::Manual);

        let manual: Vec<_> = net
            .manually_connected_pins()
            .map(|p| p.pin.to_string())
            .collect();
        assert_eq!(manual, ["J1.FEED"]);
        assert_eq!(
            net.connectivity_of(&net.pins[0]),
            ConnectivityOwnership::Auto,
            "the other pins are left to the router"
        );
    }

    #[test]
    fn net_level_manual_covers_all_its_pins() {
        let net = Net {
            connectivity: ConnectivityOwnership::Manual,
            ..Net::new("ANT").with_pins([pin("J2", "1"), pin("L1", "2")])
        };
        assert_eq!(net.manually_connected_pins().count(), 2);
    }

    #[test]
    fn pin_level_setting_overrides_the_net_default() {
        // The net is Manual, but one pin alone is put back to Auto
        let mut net = Net {
            connectivity: ConnectivityOwnership::Manual,
            ..Net::new("MIXED").with_pins([pin("A", "1"), pin("B", "1")])
        };
        net.pins[1].connectivity = Some(ConnectivityOwnership::Auto);

        let manual: Vec<_> = net
            .manually_connected_pins()
            .map(|p| p.pin.to_string())
            .collect();
        assert_eq!(manual, ["A.1"]);
    }

    #[test]
    fn netlist_finds_nets_by_name() {
        let mut netlist = Netlist::new();
        let gnd = netlist.add(Net::new("GND").with_pins([pin("U1", "44")]));
        netlist.add(Net::new("VDD"));

        assert_eq!(netlist.find_by_name("GND").map(|(id, _)| id), Some(gnd));
        assert!(netlist.find_by_name("MISSING").is_none());
        assert_eq!(netlist.len(), 2);
    }

    #[test]
    fn pin_index_maps_pins_back_to_their_net() {
        let mut netlist = Netlist::new();
        let gnd = netlist.add(Net::new("GND").with_pins([pin("U1", "44")]));
        let vdd = netlist.add(Net::new("VDD").with_pins([pin("U1", "10")]));

        let index = netlist.pin_index();
        assert_eq!(index.get(&PinRef::new("U1", "44")), Some(&gnd));
        assert_eq!(index.get(&PinRef::new("U1", "10")), Some(&vdd));
        assert_eq!(index.get(&PinRef::new("U1", "99")), None);
    }

    #[test]
    fn validation_catches_duplicate_net_names() {
        let mut netlist = Netlist::new();
        netlist.add(Net::new("GND"));
        netlist.add(Net::new("GND"));
        let errors = netlist.validate().expect_err("should detect the duplicate");
        assert!(matches!(errors[0], NetlistError::DuplicateNetName { .. }));
    }

    #[test]
    fn validation_catches_a_pin_in_two_nets() {
        // A short circuit, plainly. It really happens through import mistakes and AI generation mistakes.
        let mut netlist = Netlist::new();
        netlist.add(Net::new("GND").with_pins([pin("U1", "44")]));
        netlist.add(Net::new("VDD").with_pins([pin("U1", "44")]));
        let errors = netlist
            .validate()
            .expect_err("should detect the short circuit");
        assert!(matches!(
            &errors[0],
            NetlistError::PinInMultipleNets { pin, .. } if pin.reference == "U1"
        ));
    }

    #[test]
    fn a_well_formed_netlist_validates() {
        let mut netlist = Netlist::new();
        netlist.add(Net::new("GND").with_pins([pin("U1", "44"), pin("C1", "1")]));
        netlist.add(Net::new("VDD").with_pins([pin("U1", "10"), pin("C1", "2")]));
        assert!(netlist.validate().is_ok());
    }

    #[test]
    fn iteration_is_deterministic() {
        let mut netlist = Netlist::new();
        for name in ["Z", "A", "M"] {
            netlist.add(Net::new(name));
        }
        // Stable in insertion order (= ID order). Not name order.
        let names: Vec<_> = netlist.nets().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Z", "A", "M"]);
    }

    #[test]
    fn netlist_round_trips_through_json() {
        let mut netlist = Netlist::new();
        netlist.add(
            Net::new("GND")
                .with_class("Power")
                .with_pins([pin("J1", "GND1"), pin("J1", "FEED").manually_connected()]),
        );
        let json = serde_json::to_string(&netlist).expect("serialize");
        let back: Netlist = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, netlist);

        // The Manual setting has been saved
        let (_, net) = back.find_by_name("GND").expect("GND");
        assert_eq!(net.manually_connected_pins().count(), 1);
    }

    #[test]
    fn json_omits_defaults_to_keep_diffs_clean() {
        let net = Net::new("SIG").with_pins([pin("U1", "1")]);
        let json = serde_json::to_string(&net).expect("serialize");
        assert!(
            !json.contains("connectivity"),
            "the default Auto is not written: {json}"
        );
        assert!(
            !json.contains("class"),
            "an unset class is not written: {json}"
        );
    }
}
