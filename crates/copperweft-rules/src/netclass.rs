//! Net classes.
//!
//! Setting every net individually is not practical, so settings are grouped into classes.
//! Corresponds to `(net_class ...)` in DESIGN.md, "Design rules".

use std::collections::BTreeMap;

use copperweft_model::CopperLayer;
use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

/// The name of the default net class. A net that belongs to no class falls into it.
pub const DEFAULT_CLASS: &str = "Default";

/// A net class.
///
/// A field left out is inherited from the parent named in `extends`, and in the end from [`DEFAULT_CLASS`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NetClass {
    pub name: String,
    /// The name of the class this one inherits from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_width: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_diameter: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_drill: Option<Nm>,

    /// The layers this class may be routed on. `None` means every layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_layers: Option<Vec<CopperLayer>>,
}

impl NetClass {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// The class [`DEFAULT_CLASS`] with the values a new design starts from.
    pub fn default_class() -> Self {
        Self::new(DEFAULT_CLASS)
            .with_clearance(Nm::new(130_000))
            .with_track_width(Nm::new(150_000))
            .with_via(Nm::new(450_000), Nm::new(200_000))
    }

    pub fn with_clearance(mut self, value: Nm) -> Self {
        self.clearance = Some(value);
        self
    }

    pub fn with_track_width(mut self, value: Nm) -> Self {
        self.track_width = Some(value);
        self
    }

    pub fn with_via(mut self, diameter: Nm, drill: Nm) -> Self {
        self.via_diameter = Some(diameter);
        self.via_drill = Some(drill);
        self
    }

    pub fn on_layers(mut self, layers: Vec<CopperLayer>) -> Self {
        self.allowed_layers = Some(layers);
        self
    }

    /// Whether routing on the given layer is allowed.
    pub fn permits_layer(&self, layer: CopperLayer) -> bool {
        self.allowed_layers
            .as_ref()
            .is_none_or(|layers| layers.contains(&layer))
    }
}

/// A net class's settings after inheritance is resolved. Every value is fixed.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedNetClass {
    pub name: String,
    pub clearance: Nm,
    pub track_width: Nm,
    pub via_diameter: Nm,
    pub via_drill: Nm,
    pub allowed_layers: Option<Vec<CopperLayer>>,
}

impl ResolvedNetClass {
    pub fn permits_layer(&self, layer: CopperLayer) -> bool {
        self.allowed_layers
            .as_ref()
            .is_none_or(|layers| layers.contains(&layer))
    }
}

/// What can be wrong with net classes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetClassError {
    #[error("net class {name:?} extends {parent:?}, which does not exist")]
    UnknownParent { name: String, parent: String },
    #[error("net class inheritance is circular: {chain}")]
    CircularInheritance { chain: String },
    #[error("the default net class {DEFAULT_CLASS:?} has no {field} set")]
    IncompleteDefault { field: &'static str },
}

/// The set of net classes, and the assignment of nets to classes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetClasses {
    classes: Vec<NetClass>,
    /// Net name → class name. A net not listed here is in [`DEFAULT_CLASS`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    assignment: BTreeMap<String, String>,
}

impl Default for NetClasses {
    fn default() -> Self {
        Self {
            classes: vec![NetClass::default_class()],
            assignment: BTreeMap::new(),
        }
    }
}

impl NetClasses {
    /// An empty set holding only the default class.
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, class: NetClass) {
        if let Some(existing) = self.classes.iter_mut().find(|c| c.name == class.name) {
            *existing = class;
        } else {
            self.classes.push(class);
        }
    }

    pub fn get(&self, name: &str) -> Option<&NetClass> {
        self.classes.iter().find(|c| c.name == name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.classes.iter().map(|c| c.name.as_str())
    }

    pub fn len(&self) -> usize {
        self.classes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    /// Assigns a net to a class.
    pub fn assign(&mut self, net: impl Into<String>, class: impl Into<String>) {
        self.assignment.insert(net.into(), class.into());
    }

    /// The name of the class the net belongs to. [`DEFAULT_CLASS`] if it has no assignment.
    pub fn class_of(&self, net: &str) -> &str {
        self.assignment
            .get(net)
            .map_or(DEFAULT_CLASS, String::as_str)
    }

    /// The class the net is explicitly assigned to. **This can be told apart from "fell to the default".**
    ///
    /// Needed to decide whether to fall through to resolution by role (`RuleSet::resolve_item_class`).
    pub fn assigned_class(&self, net: &str) -> Option<&str> {
        self.assignment.get(net).map(String::as_str)
    }

    /// Resolves inheritance and returns the fixed values.
    pub fn resolve(&self, name: &str) -> Result<ResolvedNetClass, NetClassError> {
        // Follow the inheritance chain. Stop if it is circular.
        let mut chain: Vec<&NetClass> = Vec::new();
        let mut current = self.get(name).or_else(|| self.get(DEFAULT_CLASS));

        while let Some(class) = current {
            if chain.iter().any(|c| c.name == class.name) {
                let mut names: Vec<&str> = chain.iter().map(|c| c.name.as_str()).collect();
                names.push(&class.name);
                return Err(NetClassError::CircularInheritance {
                    chain: names.join(" -> "),
                });
            }
            chain.push(class);
            current = match &class.extends {
                Some(parent) => {
                    Some(
                        self.get(parent)
                            .ok_or_else(|| NetClassError::UnknownParent {
                                name: class.name.clone(),
                                parent: parent.clone(),
                            })?,
                    )
                }
                None if class.name != DEFAULT_CLASS => self.get(DEFAULT_CLASS),
                None => None,
            };
        }

        // The value nearer the front (the more specific class) wins
        let pick = |get: fn(&NetClass) -> Option<Nm>| chain.iter().find_map(|c| get(c));
        let missing = |field: &'static str| NetClassError::IncompleteDefault { field };

        Ok(ResolvedNetClass {
            name: chain
                .first()
                .map_or_else(|| DEFAULT_CLASS.to_owned(), |c| c.name.clone()),
            clearance: pick(|c| c.clearance).ok_or_else(|| missing("clearance"))?,
            track_width: pick(|c| c.track_width).ok_or_else(|| missing("track_width"))?,
            via_diameter: pick(|c| c.via_diameter).ok_or_else(|| missing("via_diameter"))?,
            via_drill: pick(|c| c.via_drill).ok_or_else(|| missing("via_drill"))?,
            allowed_layers: chain.iter().find_map(|c| c.allowed_layers.clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    /// Builds the example from DESIGN.md, "Design rules", as written.
    /// `class` with its `extends` field naming `parent`, as a rules file writes it.
    fn extending(mut class: NetClass, parent: &str) -> NetClass {
        class.extends = Some(parent.to_owned());
        class
    }

    fn design_document_classes() -> NetClasses {
        let mut classes = NetClasses::new();
        classes.add(
            NetClass::new(DEFAULT_CLASS)
                .with_clearance(mm("0.13").unwrap())
                .with_track_width(mm("0.15").unwrap())
                .with_via(mm("0.45").unwrap(), mm("0.2").unwrap()),
        );
        classes.add(
            extending(NetClass::new("Power"), DEFAULT_CLASS)
                .with_clearance(mm("0.2").unwrap())
                .with_track_width(mm("0.4").unwrap()),
        );
        classes.add(
            NetClass::new("RF_50R")
                .with_clearance(mm("0.3").unwrap())
                .on_layers(vec![CopperLayer(0)]),
        );
        classes
    }

    #[test]
    fn default_class_provides_every_value() {
        let resolved = NetClasses::new().resolve(DEFAULT_CLASS).expect("resolve");
        assert_eq!(resolved.name, DEFAULT_CLASS);
        assert!(resolved.clearance.as_nm() > 0);
        assert!(resolved.track_width.as_nm() > 0);
    }

    #[test]
    fn explicit_values_win_over_inherited_ones() {
        let classes = design_document_classes();
        let power = classes.resolve("Power").expect("Power");
        assert_eq!(power.clearance, mm("0.2").unwrap(), "its own value");
        assert_eq!(power.track_width, mm("0.4").unwrap(), "its own value");
        assert_eq!(
            power.via_diameter,
            mm("0.45").unwrap(),
            "inherited from Default"
        );
        assert_eq!(
            power.via_drill,
            mm("0.2").unwrap(),
            "inherited from Default"
        );
    }

    #[test]
    fn classes_without_extends_still_fall_back_to_default() {
        // RF_50R does not write extends, but its track_width comes from Default
        let classes = design_document_classes();
        let rf = classes.resolve("RF_50R").expect("RF_50R");
        assert_eq!(rf.clearance, mm("0.3").unwrap());
        assert_eq!(
            rf.track_width,
            mm("0.15").unwrap(),
            "inherited from Default"
        );
    }

    #[test]
    fn multi_level_inheritance_resolves_in_order() {
        let mut classes = design_document_classes();
        classes.add(
            extending(NetClass::new("HighCurrent"), "Power").with_track_width(mm("1.0").unwrap()),
        );
        let resolved = classes.resolve("HighCurrent").expect("HighCurrent");
        assert_eq!(resolved.track_width, mm("1.0").unwrap(), "its own");
        assert_eq!(resolved.clearance, mm("0.2").unwrap(), "from Power");
        assert_eq!(resolved.via_diameter, mm("0.45").unwrap(), "from Default");
    }

    #[test]
    fn unknown_class_falls_back_to_default() {
        let classes = design_document_classes();
        let resolved = classes
            .resolve("NoSuchClass")
            .expect("falls back to the default");
        assert_eq!(resolved.name, DEFAULT_CLASS);
    }

    #[test]
    fn unknown_parent_is_an_error() {
        let mut classes = NetClasses::new();
        classes.add(extending(NetClass::new("Orphan"), "Missing"));
        assert!(matches!(
            classes.resolve("Orphan"),
            Err(NetClassError::UnknownParent { .. })
        ));
    }

    #[test]
    fn circular_inheritance_is_detected_instead_of_hanging() {
        let mut classes = NetClasses::new();
        classes.add(extending(NetClass::new("A"), "B"));
        classes.add(extending(NetClass::new("B"), "A"));
        let error = classes.resolve("A").expect_err("should detect the cycle");
        assert!(matches!(error, NetClassError::CircularInheritance { .. }));
    }

    #[test]
    fn nets_map_to_classes_with_a_default() {
        let mut classes = design_document_classes();
        classes.assign("ANT", "RF_50R");
        classes.assign("VBAT", "Power");

        assert_eq!(classes.class_of("ANT"), "RF_50R");
        assert_eq!(classes.class_of("VBAT"), "Power");
        assert_eq!(
            classes.class_of("SDA"),
            DEFAULT_CLASS,
            "an unassigned net is in the default"
        );

        let rf = classes.resolve(classes.class_of("ANT")).expect("ANT");
        assert_eq!(rf.clearance, mm("0.3").unwrap());
    }

    /// An RF net is restricted to the top layer.
    #[test]
    fn layer_restrictions_are_honoured() {
        let classes = design_document_classes();
        let rf = classes.resolve("RF_50R").expect("RF_50R");
        assert!(rf.permits_layer(CopperLayer(0)), "L1 is allowed");
        assert!(
            !rf.permits_layer(CopperLayer(1)),
            "inner layers are forbidden"
        );

        let default = classes.resolve(DEFAULT_CLASS).expect("Default");
        assert!(
            default.permits_layer(CopperLayer(2)),
            "every layer is allowed when there is no restriction"
        );
    }

    #[test]
    fn adding_a_class_twice_replaces_it() {
        let mut classes = NetClasses::new();
        classes.add(NetClass::new("X").with_clearance(mm("0.1").unwrap()));
        classes.add(NetClass::new("X").with_clearance(mm("0.5").unwrap()));
        assert_eq!(classes.len(), 2, "Default + X");
        assert_eq!(
            classes.resolve("X").unwrap().clearance,
            mm("0.5").unwrap(),
            "the later one wins"
        );
    }

    #[test]
    fn net_classes_round_trip_through_json() {
        let mut classes = design_document_classes();
        classes.assign("ANT", "RF_50R");
        let json = serde_json::to_string(&classes).expect("serialize");
        let back: NetClasses = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, classes);
        assert_eq!(back.class_of("ANT"), "RF_50R");
    }
}
