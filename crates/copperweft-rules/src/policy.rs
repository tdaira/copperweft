//! **The layer that derives design rules from roles.**
//!
//! A [`copperweft_model::NetRole`] carries only a fact such as "this is a high-impedance
//! sense line". This module turns it into a [`NetClass`] and into [`Rule`] conditions.
//!
//! ```text
//!   net role               this layer         design rule
//!   ─────────────          ───────            ─────────────────────────────
//!   ANT  = rf         →   RoleProfile   →   net_class "RF_50R" (L1 only)
//!   LX   = switch     →   RoleSeparation →  clearance 0.5mm
//!   SENSE = sense                           (condition "A.NetRole == 'power_switch_node'
//!                                            && B.NetRole == 'analog_sense' || …")
//! ```
//!
//! # Why there are two stages
//!
//! Net classes alone **cannot express a rule that only means something for a pair**.
//!
//! A class holds only its own values, so the clearance becomes «the stricter of the two».
//! Expressing "keep the switch node 0.5mm from sense lines, but 0.2mm is enough between
//! power nets" with classes leaves no option but to write 0.5mm on the switch node's
//! class, and then **power-to-power also widens to 0.5mm and the board no longer fits.**
//!
//! A condition can name the pair. Roles are the vocabulary for naming it.
//!
//! # Generated rules are appended at the end
//!
//! In a [`RuleSet`] **the rule written first wins**. So that generated rules do not crush
//! exceptions the person wrote, [`RolePolicy::apply`] appends **after** the existing rules.
//! If there are hand-written rules, **put them in first** and then call `apply`.

use std::collections::{BTreeMap, BTreeSet};

use copperweft_model::{CopperLayer, NetRole, Netlist};
use copperweft_units::Nm;

use crate::constraint::{Bounds, Constraint, ItemKind, LayerScope, Severity};
use crate::expr::{CompareOp, Expr, Predicate, Property, Subject, Value};
use crate::netclass::{DEFAULT_CLASS, NetClass};
use crate::ruleset::{Rule, RuleSet};
use serde::{Deserialize, Serialize};

/// Written in micrometres. Harder to misread than writing 0.3mm as `300_000`.
const fn um(micrometres: i64) -> Nm {
    Nm::new(micrometres * 1_000)
}

/// The dimensions given to one role.
///
/// A field left unwritten is inherited from [`DEFAULT_CLASS`].
/// **Do not fill in everything.** Filling it in would stop the per-board defaults
/// (the values the person edits on screen) from taking effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoleProfile {
    pub role: NetRole,
    /// The name of the net class to generate.
    pub class: String,
    pub clearance: Option<Nm>,
    pub track_width: Option<Nm>,
    pub via_diameter: Option<Nm>,
    pub via_drill: Option<Nm>,
    /// The copper layers routing is allowed on. `None` means every layer.
    ///
    /// **Both the router and the DRC read this.** The router reads it as the class's
    /// [`crate::ResolvedNetClass::allowed_layers`]; the DRC reads it as the generated
    /// "do not place on the other layers" rule.
    pub allowed_layers: Option<Vec<CopperLayer>>,
    /// The severity when there is copper on a layer that is not allowed.
    pub layer_severity: Severity,
    /// The routing order. **Smaller is routed earlier.**
    ///
    /// On a crowded board, whatever is routed first gets the good paths.
    /// Leaving RF and sense lines for later makes them detour, and the performance is lost.
    pub priority: u8,
}

impl RoleProfile {
    pub fn new(role: NetRole, class: impl Into<String>) -> Self {
        Self {
            role,
            class: class.into(),
            clearance: None,
            track_width: None,
            via_diameter: None,
            via_drill: None,
            allowed_layers: None,
            layer_severity: Severity::Warning,
            priority: 5,
        }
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

    pub fn on_layers(mut self, layers: Vec<CopperLayer>, severity: Severity) -> Self {
        self.allowed_layers = Some(layers);
        self.layer_severity = severity;
        self
    }

    pub fn with_priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }

    /// Turns it into a net class.
    pub fn to_net_class(&self) -> NetClass {
        NetClass {
            name: self.class.clone(),
            extends: Some(DEFAULT_CLASS.to_owned()),
            clearance: self.clearance,
            track_width: self.track_width,
            via_diameter: self.via_diameter,
            via_drill: self.via_drill,
            allowed_layers: self.allowed_layers.clone(),
        }
    }
}

/// How "the other side" is specified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleScope {
    /// Exactly this role.
    Is(NetRole),
    /// Everything **except** this role.
    ///
    /// Used for one-against-all rules such as "keep crystal tracks away from everything that is not the crystal".
    Not(NetRole),
}

impl RoleScope {
    fn condition(self, subject: Subject) -> Expr {
        let (role, op) = match self {
            RoleScope::Is(role) => (role, CompareOp::Eq),
            RoleScope::Not(role) => (role, CompareOp::Ne),
        };
        Expr::Compare {
            left: Value::Property {
                subject,
                name: Property::NetRole,
            },
            op,
            right: Value::Text(role.name().to_owned()),
        }
    }

    fn role(self) -> NetRole {
        match self {
            RoleScope::Is(role) | RoleScope::Not(role) => role,
        }
    }

    fn label(self) -> String {
        match self {
            RoleScope::Is(role) => role.name().to_owned(),
            RoleScope::Not(role) => format!("!{}", role.name()),
        }
    }

    /// Whether this is "one against all". **Decides the order the rules are listed in.**
    fn is_catch_all(self) -> bool {
        matches!(self, RoleScope::Not(_))
    }
}

/// The distance a pair of roles needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoleSeparation {
    pub a: NetRole,
    pub b: RoleScope,
    pub clearance: Nm,
    pub severity: Severity,
    /// Why they are kept apart. **Shown on screen and in explanations.**
    pub why: String,
}

impl RoleSeparation {
    pub fn new(a: NetRole, b: RoleScope, clearance: Nm, why: impl Into<String>) -> Self {
        Self {
            a,
            b,
            clearance,
            severity: Severity::Error,
            why: why.into(),
        }
    }

    pub fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    fn name(&self) -> String {
        format!("role:sep:{}<>{}", self.a.name(), self.b.label())
    }

    /// Builds the condition in its **symmetric form**.
    ///
    /// The DRC passes a pair in one order only. Unless the form with `A` and `B`
    /// swapped is listed as well, the same combination would match or not match
    /// depending on the direction of the check.
    fn condition(&self) -> Expr {
        let is_a = |subject| Expr::Compare {
            left: Value::Property {
                subject,
                name: Property::NetRole,
            },
            op: CompareOp::Eq,
            right: Value::Text(self.a.name().to_owned()),
        };
        let forward = Expr::And(
            Box::new(is_a(Subject::A)),
            Box::new(self.b.condition(Subject::B)),
        );
        let backward = Expr::And(
            Box::new(is_a(Subject::B)),
            Box::new(self.b.condition(Subject::A)),
        );
        // **Not applied between two pads.** Pad spacing is decided by how components
        // are placed and by the footprint; routing rules cannot move it. A matching
        // network of 0201s packed as a reference layout recommends breaks "0.4mm from RF" just by
        // being placed. Pad to pad is checked against the fab's minimum spacing (the
        // default class).
        let is_pad = |subject| Expr::Compare {
            left: Value::Property {
                subject,
                name: Property::Type,
            },
            op: CompareOp::Eq,
            right: Value::Text(ItemKind::Pad.name().to_owned()),
        };
        let both_pads = Expr::And(Box::new(is_pad(Subject::A)), Box::new(is_pad(Subject::B)));
        Expr::And(
            Box::new(Expr::Or(Box::new(forward), Box::new(backward))),
            Box::new(Expr::Not(Box::new(both_pads))),
        )
    }
}

/// Reserves an area for a role.
///
/// An antenna area (DESIGN.md, "The antenna that is not in the netlist") is this.
/// **It forbids all copper other than RF over the whole area, inner layers included.**
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaReservation {
    /// The name of the area. Tied to the keepout on the board by the same name.
    pub area: String,
    /// The role that may enter here.
    pub allowed: NetRole,
    pub items: Vec<ItemKind>,
    pub severity: Severity,
    pub why: String,
}

impl AreaReservation {
    fn name(&self) -> String {
        format!("role:area:{}", self.area)
    }

    fn condition(&self) -> Expr {
        Expr::And(
            Box::new(Expr::Predicate {
                subject: Subject::A,
                call: Predicate::InsideArea(self.area.clone()),
            }),
            Box::new(Expr::Compare {
                left: Value::Property {
                    subject: Subject::A,
                    name: Property::NetRole,
                },
                op: CompareOp::Ne,
                right: Value::Text(self.allowed.name().to_owned()),
            }),
        )
    }
}

/// The rules themselves for turning roles into design rules.
///
/// **This is what gets edited.** What the person touches is this, not dimensions.
/// "We keep sense lines further apart" means changing [`Self::separations`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RolePolicy {
    pub profiles: Vec<RoleProfile>,
    pub separations: Vec<RoleSeparation>,
    pub areas: Vec<AreaReservation>,
}

impl Default for RolePolicy {
    /// The default for a board of the 0.13mm/0.15mm class (DESIGN.md, "Design rules").
    ///
    /// **It does not know how many layers the board has**: a layer restriction is
    /// generated as "every layer but these" ([`LayerScope::Except`]) and meets the
    /// stackup's layer count only when a rule is evaluated.
    fn default() -> Self {
        use NetRole::*;
        use RoleScope::{Is, Not};

        let profiles = vec![
            // Unclassified nets stay in the default class. **Never made stricter on our own.**
            RoleProfile::new(Unknown, DEFAULT_CLASS).with_priority(9),
            // The reference plane. Routing it with thin tracks raises the resistance of the return current.
            RoleProfile::new(Ground, "Ground")
                .with_track_width(um(300))
                .with_priority(8),
            RoleProfile::new(Power, "Power")
                .with_clearance(um(200))
                .with_track_width(um(400))
                .with_priority(5),
            // The switch node. Confined to the top layer to keep its area small.
            // Dropping it to an inner layer through a via radiates by as much as the area grows.
            RoleProfile::new(PowerSwitchNode, "PowerSwitch")
                .with_clearance(um(300))
                .with_track_width(um(400))
                .on_layers(vec![CopperLayer(0)], Severity::Warning)
                .with_priority(1),
            RoleProfile::new(AnalogReference, "AnalogRef")
                .with_clearance(um(250))
                .with_track_width(um(200))
                .with_priority(3),
            RoleProfile::new(AnalogSense, "Analog")
                .with_clearance(um(250))
                .with_priority(4),
            RoleProfile::new(Digital, "Digital").with_priority(7),
            RoleProfile::new(Bus, "Bus").with_priority(6),
            RoleProfile::new(Clock, "Clock")
                .with_clearance(um(300))
                .with_track_width(um(200))
                .with_priority(2),
            // RF. Top layer only. The name matches DESIGN.md, "Design rules".
            RoleProfile::new(Rf, "RF_50R")
                .with_clearance(um(300))
                .on_layers(vec![CopperLayer(0)], Severity::Error)
                .with_priority(0),
            RoleProfile::new(Debug, "Debug").with_priority(8),
        ];

        // **Specific pairs are listed first, one-against-all after.**
        // The rule written first wins, so the order decides the value.
        let separations = vec![
            RoleSeparation::new(
                PowerSwitchNode,
                Is(Rf),
                um(600),
                "Switching harmonics land in the receive band. Sensitivity drops and no check shows it",
            ),
            RoleSeparation::new(
                PowerSwitchNode,
                Is(AnalogReference),
                um(500),
                "If the reference shifts, every measurement taken against it shifts",
            ),
            RoleSeparation::new(
                PowerSwitchNode,
                Is(AnalogSense),
                um(500),
                "A high-impedance sense line picks up dV/dt through even a small coupling capacitance",
            ),
            RoleSeparation::new(
                PowerSwitchNode,
                Is(Clock),
                um(400),
                "Injected into the oscillator, it becomes jitter",
            ),
            RoleSeparation::new(
                Clock,
                Is(AnalogSense),
                um(350),
                "The crystal swing couples into sense lines",
            ),
            RoleSeparation::new(
                Clock,
                Is(AnalogReference),
                um(350),
                "The same, and it disturbs the reference",
            ),
            RoleSeparation::new(
                Bus,
                Is(AnalogSense),
                um(300),
                "A shared bus toggles for as long as it talks. Too close, and it couples into every conversion",
            ),
            RoleSeparation::new(
                Bus,
                Is(AnalogReference),
                um(300),
                "The same, into the reference",
            ),
            RoleSeparation::new(Digital, Is(AnalogSense), um(300), "Switching noise"),
            RoleSeparation::new(Digital, Is(AnalogReference), um(300), "Switching noise"),
            // One-against-all from here on. These lose to the specific pairs above.
            RoleSeparation::new(
                Rf,
                Not(Rf),
                um(400),
                "Stray capacitance on the matching network detunes it. Keep clear, including zones on the same layer",
            ),
            RoleSeparation::new(
                Clock,
                Not(Clock),
                um(300),
                "Keep crystal tracks away from everything else",
            ),
            RoleSeparation::new(
                PowerSwitchNode,
                Not(PowerSwitchNode),
                um(300),
                "The switching node is the aggressor",
            ),
        ];

        let areas = vec![AreaReservation {
            area: "ANTENNA_KEEPOUT".to_owned(),
            allowed: Rf,
            items: vec![ItemKind::Track, ItemKind::Via, ItemKind::Zone],
            severity: Severity::Error,
            why: "No copper under or around the antenna, on any layer".to_owned(),
        }];

        Self {
            profiles,
            separations,
            areas,
        }
    }
}

impl RolePolicy {
    /// Reserve existing project class names when creating role profiles.
    pub fn avoid_class_collisions(&mut self, classes: &crate::NetClasses) {
        for profile in &mut self.profiles {
            if profile.class != DEFAULT_CLASS {
                while classes.get(&profile.class).is_some() {
                    profile.class.insert_str(0, "role:");
                }
            }
        }
    }

    /// A policy with no rules at all. For building one yourself.
    pub fn empty() -> Self {
        Self {
            profiles: Vec::new(),
            separations: Vec::new(),
            areas: Vec::new(),
        }
    }

    pub fn profile(&self, role: NetRole) -> Option<&RoleProfile> {
        self.profiles.iter().find(|profile| profile.role == role)
    }

    /// The name of the class nets of this role go into. The default class if the policy has none.
    pub fn class_of(&self, role: NetRole) -> &str {
        self.profile(role)
            .map_or(DEFAULT_CLASS, |profile| profile.class.as_str())
    }

    /// The routing order. Smaller is earlier. Last of all if the policy has none.
    pub fn priority_of(&self, role: NetRole) -> u8 {
        self.profile(role)
            .map_or(u8::MAX, |profile| profile.priority)
    }

    /// The mapping from net name to class name.
    ///
    /// If a net names its own class ([`copperweft_model::Net::class`]),
    /// **that one wins.** What is derived from the role is only a default.
    pub fn assignments(&self, netlist: &Netlist) -> BTreeMap<String, String> {
        netlist
            .nets()
            .map(|net| {
                let class = net
                    .class
                    .clone()
                    .unwrap_or_else(|| self.class_of(net.role).to_owned());
                (net.name.clone(), class)
            })
            .collect()
    }

    /// The roles actually present on this board. **No rules are made for absent ones.**
    ///
    /// It is better for the list of generated rules to describe that board.
    fn roles_in(netlist: &Netlist) -> BTreeSet<NetRole> {
        netlist.nets().map(|net| net.role).collect()
    }

    /// Derives rules from roles and adds them to an existing rule set.
    ///
    /// - makes a net class for each role
    /// - assigns nets to their role's class
    /// - turns the distances of role pairs into conditions and appends them **at the end**
    /// - turns layer restrictions and area reservations into "do not place" rules
    ///
    /// Rules already present are not touched. **The person's rules first, generated ones after.**
    pub fn apply(&self, rules: &mut RuleSet, netlist: &Netlist) {
        let present = Self::roles_in(netlist);

        for profile in &self.profiles {
            if !present.contains(&profile.role) || profile.class == DEFAULT_CLASS {
                continue;
            }
            rules.net_classes.add(profile.to_net_class());
            rules
                .role_classes
                .insert(profile.role, profile.class.clone());
        }

        for (net, class) in self.assignments(netlist) {
            if class != DEFAULT_CLASS {
                rules.net_classes.assign(net, class);
            }
        }

        for rule in self.generated_rules(&present) {
            rules.add_rule(rule);
        }
    }

    /// Rebuilds from the default class into a rule set holding only the role rules.
    pub fn lower(&self, netlist: &Netlist) -> RuleSet {
        let mut rules = RuleSet::new();
        self.apply(&mut rules, netlist);
        rules
    }

    /// The generated rules. **The order matters** (specific pairs → one-against-all → forbidden).
    fn generated_rules(&self, present: &BTreeSet<NetRole>) -> Vec<Rule> {
        let mut out = Vec::new();

        let mut separations: Vec<&RoleSeparation> = self
            .separations
            .iter()
            .filter(|separation| {
                present.contains(&separation.a)
                    && (separation.b.is_catch_all() || present.contains(&separation.b.role()))
            })
            .collect();
        // A stable sort. Within the same kind, the written order is kept.
        separations.sort_by_key(|separation| separation.b.is_catch_all());

        for separation in separations {
            out.push(
                Rule::new(
                    separation.name(),
                    Constraint::Clearance(Bounds::min(separation.clearance)),
                )
                .when(separation.condition())
                .with_severity(separation.severity),
            );
        }

        for profile in &self.profiles {
            let Some(allowed) = &profile.allowed_layers else {
                continue;
            };
            if !present.contains(&profile.role) {
                continue;
            }
            out.push(
                Rule::new(
                    format!("role:layers:{}", profile.role.name()),
                    Constraint::Disallow {
                        items: vec![ItemKind::Track, ItemKind::Via, ItemKind::Zone],
                    },
                )
                .when(Expr::Compare {
                    left: Value::Property {
                        subject: Subject::A,
                        name: Property::NetRole,
                    },
                    op: CompareOp::Eq,
                    right: Value::Text(profile.role.name().to_owned()),
                })
                // "Every layer but the allowed ones": the layer count is the
                // stackup's, given when the rule is evaluated, not a number kept here
                .on_layers(LayerScope::Except {
                    layers: allowed.clone(),
                })
                .with_severity(profile.layer_severity),
            );
        }

        for area in &self.areas {
            if !present.contains(&area.allowed) {
                continue;
            }
            out.push(
                Rule::new(
                    area.name(),
                    Constraint::Disallow {
                        items: area.items.clone(),
                    },
                )
                .when(area.condition())
                .with_severity(area.severity),
            );
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{EvalContext, ItemContext};
    use copperweft_model::Net;
    use copperweft_units::mm;

    fn netlist_with(roles: &[(&str, NetRole)]) -> Netlist {
        let mut netlist = Netlist::new();
        for (name, role) in roles {
            netlist.add(Net::new(*name).with_role(*role));
        }
        netlist
    }

    /// One net of each of the roles a small radio board has.
    fn one_net_per_role() -> Netlist {
        netlist_with(&[
            ("GND", NetRole::Ground),
            ("VBAT", NetRole::Power),
            ("LX", NetRole::PowerSwitchNode),
            ("AREF", NetRole::AnalogReference),
            ("SENSE", NetRole::AnalogSense),
            ("LED_EN", NetRole::Digital),
            ("SDA", NetRole::Bus),
            ("XTAL1", NetRole::Clock),
            ("ANT", NetRole::Rf),
            ("SWDIO", NetRole::Debug),
        ])
    }

    fn item(role: NetRole) -> ItemContext {
        ItemContext::default()
            .with_role(role)
            .with_kind(ItemKind::Track)
    }

    #[test]
    fn every_role_has_a_profile_in_the_default_policy() {
        let policy = RolePolicy::default();
        for role in NetRole::ALL {
            assert!(policy.profile(role).is_some(), "{role} has no profile");
        }
    }

    #[test]
    fn roles_become_net_classes() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let rf = rules.net_classes.resolve("RF_50R").expect("RF_50R");
        assert_eq!(rf.clearance, mm("0.3").unwrap());
        assert_eq!(rf.allowed_layers, Some(vec![CopperLayer(0)]));
        // Values left unwritten come from the default class
        assert_eq!(rf.via_drill, mm("0.2").unwrap());
    }

    #[test]
    fn nets_are_assigned_to_the_class_of_their_role() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        assert_eq!(rules.net_classes.class_of("ANT"), "RF_50R");
        assert_eq!(rules.net_classes.class_of("GND"), "Ground");
        assert_eq!(rules.net_classes.class_of("LX"), "PowerSwitch");
        assert_eq!(
            rules.net_classes.class_of("N1"),
            DEFAULT_CLASS,
            "an unknown net is in the default"
        );
    }

    /// If a net names its own class, that one is honoured.
    #[test]
    fn an_explicit_class_on_the_net_beats_the_role() {
        let mut netlist = Netlist::new();
        netlist.add(
            Net::new("ANT")
                .with_role(NetRole::Rf)
                .with_class("RF_100R_DIFF"),
        );
        let rules = RolePolicy::default().lower(&netlist);
        assert_eq!(rules.net_classes.class_of("ANT"), "RF_100R_DIFF");
    }

    /// ★ A pair of roles decides the clearance. **A rule that classes cannot express.**
    #[test]
    fn a_pair_of_roles_sets_the_clearance_between_them() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let resolved = rules.clearance_between(
            &item(NetRole::PowerSwitchNode),
            &item(NetRole::AnalogSense),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(resolved.value, mm("0.5").unwrap());
        assert!(
            resolved.source.contains("power_switch_node"),
            "{}",
            resolved.source
        );
    }

    /// ★ The pair separation is not applied between two pads. **Pad spacing is decided by how components are placed.**
    ///
    /// An RF matching network of 0201s packed as a reference layout recommends breaks
    /// "0.4mm from RF" just by being placed. Between a track and a pad the rule applies.
    #[test]
    fn a_pair_rule_does_not_apply_between_two_pads() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let pad = |role| item(role).with_kind(ItemKind::Pad);
        let pads = rules.clearance_between(
            &pad(NetRole::Rf),
            &pad(NetRole::Power),
            Some(CopperLayer(0)),
            4,
        );
        assert!(
            pads.value < mm("0.4").unwrap(),
            "the pair separation was applied between two pads: {} ({})",
            pads.value,
            pads.source
        );
        let track_to_pad = rules.clearance_between(
            &item(NetRole::Power),
            &pad(NetRole::Rf),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(
            track_to_pad.value,
            mm("0.4").unwrap(),
            "{}",
            track_to_pad.source
        );
    }

    /// The same pair seen in the reverse order gives the same value. **With one direction only, the check has gaps.**
    #[test]
    fn the_pair_rule_is_symmetric() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let forward = rules.clearance_between(
            &item(NetRole::PowerSwitchNode),
            &item(NetRole::AnalogSense),
            Some(CopperLayer(0)),
            4,
        );
        let backward = rules.clearance_between(
            &item(NetRole::AnalogSense),
            &item(NetRole::PowerSwitchNode),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(forward.value, backward.value);
        assert_eq!(forward.source, backward.source);
    }

    /// **This is why there are two stages.** Power nets may sit close to each other.
    #[test]
    fn power_to_power_stays_tight_even_though_switch_to_sense_is_wide() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let power = rules.clearance_between(
            &item(NetRole::Power),
            &item(NetRole::Power),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(
            power.value,
            mm("0.2").unwrap(),
            "power to power uses the class value"
        );
        let sensitive = rules.clearance_between(
            &item(NetRole::PowerSwitchNode),
            &item(NetRole::AnalogSense),
            Some(CopperLayer(0)),
            4,
        );
        assert!(sensitive.value > power.value * 2);
    }

    /// A specific pair matches before one-against-all.
    #[test]
    fn the_specific_pair_wins_over_the_catch_all() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        // rf against everything else = 0.4mm, switch against rf = 0.6mm
        let with_switch = rules.clearance_between(
            &item(NetRole::Rf),
            &item(NetRole::PowerSwitchNode),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(with_switch.value, mm("0.6").unwrap());

        let with_digital = rules.clearance_between(
            &item(NetRole::Rf),
            &item(NetRole::Digital),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(with_digital.value, mm("0.4").unwrap());
    }

    #[test]
    fn two_nets_of_the_same_sensitive_role_use_the_class_value() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        // rf against rf does not match "other than rf", so the class's 0.3mm
        let resolved = rules.clearance_between(
            &item(NetRole::Rf),
            &item(NetRole::Rf),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(resolved.value, mm("0.3").unwrap());
    }

    /// ★ RF cannot leave the top layer.
    #[test]
    fn rf_copper_is_forbidden_on_the_inner_layers() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let rf = item(NetRole::Rf);
        assert!(
            rules.disallowed(&rf, Some(CopperLayer(0)), 4).is_none(),
            "the top layer is let through"
        );
        for layer in [1, 2, 3] {
            let blocked = rules.disallowed(&rf, Some(CopperLayer(layer)), 4);
            assert!(blocked.is_some(), "not stopped on L{}", layer + 1);
            assert_eq!(blocked.unwrap().name, "role:layers:rf");
        }
    }

    /// ★ The antenna area is reserved by RF. Straight from DESIGN.md, "The antenna that is not in the netlist".
    #[test]
    fn the_antenna_area_is_reserved_for_rf() {
        let rules = RolePolicy::default().lower(&one_net_per_role());

        let ordinary = item(NetRole::Digital).inside("ANTENNA_KEEPOUT", true);
        let blocked = rules.disallowed(&ordinary, Some(CopperLayer(1)), 4);
        assert_eq!(
            blocked.expect("should be stopped").name,
            "role:area:ANTENNA_KEEPOUT"
        );

        let ground = item(NetRole::Ground).inside("ANTENNA_KEEPOUT", true);
        assert!(
            rules.disallowed(&ground, Some(CopperLayer(1)), 4).is_some(),
            "zones are kept out too. Letting them through here kills the antenna"
        );

        let rf = item(NetRole::Rf).inside("ANTENNA_KEEPOUT", true);
        assert!(
            rules.disallowed(&rf, Some(CopperLayer(0)), 4).is_none(),
            "the feed line is let through"
        );
    }

    /// No rules are made for absent roles. **The list describes that board.**
    #[test]
    fn rules_are_only_made_for_roles_on_this_board() {
        let quiet = netlist_with(&[("GND", NetRole::Ground), ("VDD", NetRole::Power)]);
        let rules = RolePolicy::default().lower(&quiet);
        assert!(
            rules.rules.is_empty(),
            "a board with no RF and no crystal needs no RF rules: {:?}",
            rules.rules.iter().map(|r| &r.name).collect::<Vec<_>>()
        );
        assert!(rules.net_classes.get("RF_50R").is_none());
        assert!(rules.net_classes.get("Ground").is_some());
    }

    /// Rules the person wrote are stronger than generated ones.
    #[test]
    fn hand_written_rules_keep_priority_over_generated_ones() {
        let mut rules = RuleSet::new();
        rules.add_rule(
            Rule::new(
                "under_the_shield_can",
                Constraint::Clearance(Bounds::min(mm("0.1").unwrap())),
            )
            .when(crate::parse_condition("A.insideArea('SHIELD')").expect("condition")),
        );
        RolePolicy::default().apply(&mut rules, &one_net_per_role());

        let inside = item(NetRole::AnalogSense).inside("SHIELD", true);
        let resolved = rules.clearance_between(
            &inside,
            &item(NetRole::PowerSwitchNode),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(resolved.value, mm("0.1").unwrap());
        assert!(resolved.source.contains("under_the_shield_can"));
    }

    #[test]
    fn generated_conditions_parse_back_to_the_same_expression() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        for rule in &rules.rules {
            let printed = rule.condition.to_string();
            let reparsed =
                crate::parse_condition(&printed).unwrap_or_else(|e| panic!("{printed}: {e}"));
            assert_eq!(reparsed, rule.condition, "{}", rule.name);
        }
    }

    #[test]
    fn generated_rules_survive_the_stored_form() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        for rule in &rules.rules {
            let stored = crate::StoredRule::from_rule(rule);
            let json = serde_json::to_string(&stored).expect("serialize");
            let back: crate::StoredRule = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(&back.to_rule().expect("can be read back"), rule);
        }
    }

    #[test]
    fn the_router_order_puts_the_fragile_nets_first() {
        let policy = RolePolicy::default();
        assert!(policy.priority_of(NetRole::Rf) < policy.priority_of(NetRole::Clock));
        assert!(policy.priority_of(NetRole::Clock) < policy.priority_of(NetRole::Digital));
        assert!(policy.priority_of(NetRole::Digital) < policy.priority_of(NetRole::Ground));
        assert_eq!(policy.priority_of(NetRole::Rf), 0);
    }

    #[test]
    fn referenced_areas_reach_the_drc_preprocessing() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        assert_eq!(rules.referenced_areas(), ["ANTENNA_KEEPOUT"]);
    }

    /// **"Top layer only" holds on a board of any layer count**: every layer but
    /// the top is forbidden, not only the inner ones of a four-layer board.
    #[test]
    fn top_only_forbids_every_other_layer_whatever_the_layer_count() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        for role in [NetRole::Rf, NetRole::PowerSwitchNode] {
            let net = item(role);
            for count in [1, 2, 4, 6, 8] {
                assert!(
                    rules
                        .disallowed(&net, Some(CopperLayer(0)), count)
                        .is_none(),
                    "{role}: the top of {count} layers"
                );
                for layer in 1..count {
                    assert!(
                        rules
                            .disallowed(&net, Some(CopperLayer(layer)), count)
                            .is_some(),
                        "{role}: L{} of {count}",
                        layer + 1
                    );
                }
            }
        }
    }

    /// A policy file written when the policy still carried a layer count is read as before.
    #[test]
    fn a_policy_saved_with_a_layer_count_still_reads() {
        let mut saved = serde_json::to_value(RolePolicy::default()).expect("serialize");
        saved["layer_count"] = serde_json::json!(4);
        let back: RolePolicy = serde_json::from_value(saved).expect("deserialize");
        assert_eq!(back, RolePolicy::default());
    }

    #[test]
    fn an_empty_policy_generates_nothing() {
        let rules = RolePolicy::empty().lower(&one_net_per_role());
        assert!(rules.rules.is_empty());
        assert_eq!(rules.net_classes.len(), 1, "only the default class");
    }

    /// Copper that is on no net is outside the role rules.
    #[test]
    fn copper_without_a_net_is_not_caught_by_role_rules() {
        let rules = RolePolicy::default().lower(&one_net_per_role());
        let anonymous = ItemContext::default()
            .with_kind(ItemKind::Track)
            .inside("ANTENNA_KEEPOUT", true);
        assert!(
            rules
                .disallowed(&anonymous, Some(CopperLayer(1)), 4)
                .is_none(),
            "role rules are not applied to something whose role is unknown"
        );
        let _ = EvalContext::default();
    }
}
