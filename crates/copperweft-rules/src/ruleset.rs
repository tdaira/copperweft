//! The set of rules and how it is resolved.
//!
//! Answers "what clearance is required between these two objects?".
//!
//! # Resolution order
//!
//! **The rule written first wins.** This is the same convention as KiCad's custom
//! rules, and it is easy to predict. If no rule matches, the net class settings apply.
//!
//! "The stricter one wins" was not chosen because the person must be able to
//! set everything in detail. If an exception someone wrote gets overridden by another
//! rule, the person who set it can no longer predict the result.

use std::collections::BTreeMap;

use copperweft_model::{CopperLayer, NetRole};
use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

use crate::constraint::{Bounds, Constraint, LayerScope, Severity};
use crate::expr::{EvalContext, Expr, ItemContext};
use crate::fab::FabProfile;
use crate::netclass::{NetClass, NetClasses, ResolvedNetClass};

/// One rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub name: String,
    pub constraint: Constraint,
    /// The condition for it to apply. `Expr::Always` means unconditional.
    pub condition: Expr,
    pub layers: LayerScope,
    pub severity: Severity,
}

impl Rule {
    pub fn new(name: impl Into<String>, constraint: Constraint) -> Self {
        Self {
            name: name.into(),
            constraint,
            condition: Expr::Always,
            layers: LayerScope::All,
            severity: Severity::Error,
        }
    }

    pub fn when(mut self, condition: Expr) -> Self {
        self.condition = condition;
        self
    }

    pub fn on_layers(mut self, layers: LayerScope) -> Self {
        self.layers = layers;
        self
    }

    pub fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// Whether this rule applies to the subject.
    pub fn applies(
        &self,
        context: &EvalContext,
        layer: Option<CopperLayer>,
        layer_count: u8,
    ) -> bool {
        if self.severity == Severity::Ignore {
            return false;
        }
        if let Some(layer) = layer
            && !self.layers.matches(layer, layer_count)
        {
            return false;
        }
        self.condition.eval(context)
    }
}

/// A resolved constraint value and where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved<T> {
    pub value: T,
    /// Where the value came from. Shown in violation messages.
    pub source: String,
    pub severity: Severity,
}

impl<T> Resolved<T> {
    fn from_rule(value: T, rule: &Rule) -> Self {
        Self {
            value,
            source: format!("rule '{}'", rule.name),
            severity: rule.severity,
        }
    }

    fn from_class(value: T, class: &str) -> Self {
        Self {
            value,
            source: format!("net class '{class}'"),
            severity: Severity::Error,
        }
    }
}

/// Two nets that **may be joined** (a net tie).
///
/// Copper of different nets is sometimes made to touch on purpose, as in the shorting
/// stub of an inverted-F antenna. The connection does not appear in the netlist, so
/// the clearance check calls it a short. Only the pairs written here are exempt from
/// the clearance between each other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct NetTie {
    pub a: String,
    pub b: String,
    /// Where they may be joined. `None`: anywhere.
    ///
    /// **A join that is meant is meant in one place** — analogue ground to
    /// ground at a single point. Without a place the pair is exempt over the
    /// whole board, and a second, accidental touch somewhere else passes the
    /// check too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<TiePlace>,
}

/// The circle two tied nets may touch in.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct TiePlace {
    pub x: Nm,
    pub y: Nm,
    pub radius: Nm,
}

impl NetTie {
    pub fn new(a: impl Into<String>, b: impl Into<String>) -> Self {
        Self {
            a: a.into(),
            b: b.into(),
            place: None,
        }
    }

    /// Limits the join to a circle.
    pub fn at(mut self, place: TiePlace) -> Self {
        self.place = Some(place);
        self
    }

    /// Whether this is the pair of these two nets (in either order).
    pub fn joins(&self, a: &str, b: &str) -> bool {
        (self.a == a && self.b == b) || (self.a == b && self.b == a)
    }
}

/// The whole set of rules.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleSet {
    pub net_classes: NetClasses,
    /// Hard lower bounds shared by DRC, escapes and the routing grid.
    pub load_widths: BTreeMap<String, Nm>,
    /// Role → net class name. Filled in by [`crate::RolePolicy::apply`].
    ///
    /// **The fallback behind the assignment by net name.** There are cases where
    /// the net a piece of copper is on is unknown but its role is known (tracks in a
    /// proposal; copper just after import whose net name disagrees with the board's).
    /// With this, such copper still gets the dimensions its role calls for.
    pub role_classes: BTreeMap<NetRole, String>,
    pub rules: Vec<Rule>,
    pub fab: FabProfile,
    /// The length over which a track may be narrowed as a **neck-down**.
    ///
    /// A track that leaves a pad of the same net and is shorter than this may go
    /// below the net class's track width, down to the fabrication minimum. Routing
    /// at 0.2mm out of a 0.5mm-pitch component is only possible by narrowing the
    /// stretch that passes between the pads. Allowing long stretches too would let a
    /// power track that is too thin go unnoticed.
    pub neckdown_length: Nm,
    /// The pairs of nets that may be joined.
    pub net_ties: Vec<NetTie>,
}

impl Default for RuleSet {
    fn default() -> Self {
        Self {
            net_classes: NetClasses::default(),
            load_widths: BTreeMap::new(),
            role_classes: BTreeMap::new(),
            rules: Vec::new(),
            fab: FabProfile::default(),
            neckdown_length: Nm::new(2_000_000),
            net_ties: Vec::new(),
        }
    }
}

impl RuleSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Smallest routable width. Applies equally to normal traces and short fanouts.
    pub fn routing_width(&self, net: &str, requested: Nm) -> Nm {
        requested
            .max(self.fab.min_track_width)
            .max(self.load_widths.get(net).copied().unwrap_or_default())
    }

    pub fn with_fab(mut self, fab: FabProfile) -> Self {
        self.fab = fab;
        self
    }

    /// Whether these two nets may be joined (somewhere: see [`Self::tie_places`]).
    pub fn tied(&self, a: &str, b: &str) -> bool {
        self.net_ties.iter().any(|tie| tie.joins(a, b))
    }

    /// Where these two nets may be joined: `None` if they are not tied,
    /// an empty list if anywhere, otherwise the circles.
    pub fn tie_places(&self, a: &str, b: &str) -> Option<Vec<TiePlace>> {
        let mut ties = self
            .net_ties
            .iter()
            .filter(|tie| tie.joins(a, b))
            .peekable();
        ties.peek()?;
        let mut places = Vec::new();
        for tie in ties {
            match tie.place {
                Some(place) => places.push(place),
                None => return Some(Vec::new()),
            }
        }
        Some(places)
    }

    pub fn add_rule(&mut self, rule: Rule) {
        self.rules.push(rule);
    }

    /// Returns the constraint of the first rule that matches.
    fn first_matching<'a>(
        &'a self,
        wanted: &str,
        context: &EvalContext,
        layer: Option<CopperLayer>,
        layer_count: u8,
    ) -> Option<(&'a Rule, Bounds)> {
        self.rules.iter().find_map(|rule| {
            if rule.constraint.name() != wanted {
                return None;
            }
            if !rule.applies(context, layer, layer_count) {
                return None;
            }
            rule.constraint.bounds().map(|bounds| (rule, bounds))
        })
    }

    /// The clearance required between two objects.
    ///
    /// If no rule matches, the **larger** of the two net classes' values is taken.
    /// Clearance is "the separation both sides demand", so the stricter one has to be met.
    pub fn clearance_between(
        &self,
        a: &ItemContext,
        b: &ItemContext,
        layer: Option<CopperLayer>,
        layer_count: u8,
    ) -> Resolved<Nm> {
        let context = EvalContext::pair(a.clone(), b.clone());
        if let Some((rule, bounds)) = self.first_matching("clearance", &context, layer, layer_count)
            && let Some(min) = bounds.min
        {
            return Resolved::from_rule(min, rule);
        }

        self.class_clearance_between(a, b)
    }

    /// The clearance the two objects' net classes demand: the **larger** of the two.
    ///
    /// This is the floor under every rule. A rule may ask for more — a role's
    /// recommended clearance, reported as a warning — but **what a rule recommends
    /// does not replace what the classes require**: copper closer than this is an
    /// error whichever rule matched first.
    pub fn class_clearance_between(&self, a: &ItemContext, b: &ItemContext) -> Resolved<Nm> {
        let class_a = self.resolve_item_class(a);
        let class_b = self.resolve_item_class(b);
        if class_a.clearance >= class_b.clearance {
            Resolved::from_class(class_a.clearance, &class_a.name)
        } else {
            Resolved::from_class(class_b.clearance, &class_b.name)
        }
    }

    /// Resolve the land on the first layer of the barrel, as in DRC.
    /// A router may only shrink its existing clearance and drill reservation.
    pub fn routing_microvia(
        &self,
        net: &copperweft_model::Net,
        [from, to]: [CopperLayer; 2],
        count: u8,
        (diameter, drill): (Nm, Nm),
    ) -> Option<(Nm, Nm)> {
        let micro = self
            .fab
            .blind_microvia_drill([from.0 + 1, to.0 + 1], count)?;
        let ring = self.fab.min_annular_ring;
        if micro > drill || ring <= Nm::ZERO {
            return None;
        }
        let item = ItemContext {
            layer: Some(from.to_string()),
            ..ItemContext::default()
                .with_net(&net.name)
                .with_role(net.role)
                .with_kind(crate::ItemKind::Via)
        };
        let bounds = self
            .microvia_land_bounds(&item, Some(from), count, micro)
            .value;
        let land = (micro + ring * 2).max(bounds.min.unwrap_or(Nm::ZERO));
        (land <= diameter && bounds.contains(land)).then_some((land, micro))
    }

    /// Keep explicit via rules ahead of the HDI process. The ordinary net
    /// class land is for conventional drills, not an approved microvia.
    pub fn microvia_land_bounds(
        &self,
        item: &ItemContext,
        layer: Option<CopperLayer>,
        layer_count: u8,
        drill: Nm,
    ) -> Resolved<Bounds> {
        let context = EvalContext::single(item.clone());
        if let Some((rule, bounds)) =
            self.first_matching("via_diameter", &context, layer, layer_count)
        {
            return Resolved::from_rule(bounds, rule);
        }
        Resolved {
            value: Bounds::min(drill + self.fab.min_annular_ring * 2),
            source: format!("microvia '{}'", self.fab.name),
            severity: Severity::Error,
        }
    }

    /// A constraint on a single object (track width and the like).
    pub fn bounds_for(
        &self,
        constraint: &str,
        item: &ItemContext,
        layer: Option<CopperLayer>,
        layer_count: u8,
    ) -> Option<Resolved<Bounds>> {
        let context = EvalContext::single(item.clone());
        if let Some((rule, bounds)) = self.first_matching(constraint, &context, layer, layer_count)
        {
            return Some(Resolved::from_rule(bounds, rule));
        }

        // Constraints that can be derived from the net class are filled in here
        let class = self.resolve_item_class(item);
        let bounds = match constraint {
            "track_width" => Bounds::min(class.track_width),
            "via_diameter" => Bounds::min(class.via_diameter),
            "via_drill" => Bounds::min(class.via_drill),
            _ => return None,
        };
        Some(Resolved::from_class(bounds, &class.name))
    }

    /// Whether placing this object is forbidden.
    pub fn disallowed(
        &self,
        item: &ItemContext,
        layer: Option<CopperLayer>,
        layer_count: u8,
    ) -> Option<&Rule> {
        let context = EvalContext::single(item.clone());
        self.rules.iter().find(|rule| {
            let Constraint::Disallow { items } = &rule.constraint else {
                return false;
            };
            if !rule.applies(&context, layer, layer_count) {
                return false;
            }
            item.kind.is_some_and(|kind| items.contains(&kind))
        })
    }

    /// The net class that applies to this object.
    ///
    /// **Checked from the top down.** Direct setting → assignment by net name → role → default.
    /// Even with a net name, it falls through to the role when there is no assignment.
    /// Jumping to the default here would check copper whose role is known against the
    /// default dimensions.
    fn resolve_item_class(&self, item: &ItemContext) -> ResolvedNetClass {
        let name = item
            .net_class
            .clone()
            .or_else(|| {
                item.net_name
                    .as_ref()
                    .and_then(|n| self.net_classes.assigned_class(n))
                    .map(str::to_owned)
            })
            .or_else(|| {
                item.net_role
                    .and_then(|role| self.role_classes.get(&role).cloned())
            })
            .unwrap_or_else(|| crate::DEFAULT_CLASS.to_owned());
        self.net_classes.resolve(&name).unwrap_or_else(|_| {
            self.net_classes
                .resolve(crate::DEFAULT_CLASS)
                .expect("the default always resolves")
        })
    }

    /// Collects every area name the conditions refer to.
    ///
    /// The DRC reads this and precomputes inside/outside tests for only the areas it needs.
    pub fn referenced_areas(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self
            .rules
            .iter()
            .flat_map(|rule| rule.condition.referenced_areas())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// The persisted form of a rule. The condition is kept as a string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredRule {
    pub name: String,
    pub constraint: Constraint,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub condition: String,
    #[serde(default)]
    pub layers: LayerScope,
    #[serde(default)]
    pub severity: Severity,
}

impl StoredRule {
    pub fn from_rule(rule: &Rule) -> Self {
        Self {
            name: rule.name.clone(),
            constraint: rule.constraint.clone(),
            condition: match &rule.condition {
                Expr::Always => String::new(),
                other => other.to_string(),
            },
            layers: rule.layers.clone(),
            severity: rule.severity,
        }
    }

    pub fn to_rule(&self) -> Result<Rule, crate::ExprError> {
        Ok(Rule {
            name: self.name.clone(),
            constraint: self.constraint.clone(),
            condition: crate::parse_condition(&self.condition)?,
            layers: self.layers.clone(),
            severity: self.severity,
        })
    }
}

/// The design rules as they can be saved.
///
/// # Why [`RuleSet`] is not saved as it is
///
/// [`RuleSet`] is **derived**. Most of the net classes and all of the rules follow
/// from the role policy ([`RolePolicy`]) and the netlist (DESIGN.md, "Net roles").
/// Saving the derived result would mean:
///
/// - a file can exist in which the policy was fixed but the old rules remain
/// - "why 0.5mm?" is lost (generated output carries no reason)
/// - every added net produces a diff in the rules file
///
/// **Only the inputs are saved, and the set is rebuilt on open.**
/// This is the opposite decision from saving zone fill results, but for the same
/// reason: there, the original tool's way of filling is unknown and cannot be
/// reproduced. Here, [`Self::resolve`] deterministically builds the same thing.
///
/// # Order
///
/// Rules the person wrote go in first, and what is generated from roles is appended after.
/// In a [`RuleSet`] the rule written first wins, so **the person's exceptions are not
/// crushed by generated rules**.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredRules {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signal_groups: Vec<SignalGroup>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub place_to_fab: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ai_use_fab: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_power_loads: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stock_quotes: Vec<StockQuote>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_quotes: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pin_tables: Vec<PinTable>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<Volume>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lcsc: Vec<LcscPart>,
    /// Per-net load and allowable temperature rise. Resolved against the live stack.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub loads: BTreeMap<String, Load>,
    /// The default class. **Its name must be [`crate::DEFAULT_CLASS`]**:
    /// under any other name, a net that belongs to no class could not be resolved.
    pub default_class: NetClass,
    /// The rules for turning roles into rules.
    #[serde(default)]
    pub roles: crate::RolePolicy,
    /// Whether [`Self::roles`] started from the fine-pitch dimensions and not
    /// from the defaults. `None`: a file from before this was written.
    ///
    /// The rules themselves do not read it ([`Self::roles`] is what applies).
    /// It is kept so that a role's value edited by hand is not mistaken for
    /// the starting set having changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fine_pitch: Option<bool>,
    /// Exceptions the person wrote. **Stronger than generated rules.**
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<StoredRule>,
    /// Named net classes and assignments that roles do not cover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_classes: Option<NetClasses>,
    #[serde(default)]
    pub fab: FabProfile,
    /// The pairs of nets that may be joined (net ties).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub net_ties: Vec<NetTie>,
}

impl Default for StoredRules {
    fn default() -> Self {
        Self {
            signal_groups: Default::default(),
            place_to_fab: Default::default(),
            ai_use_fab: Default::default(),
            require_power_loads: Default::default(),
            stock_quotes: Default::default(),
            require_quotes: Default::default(),
            pin_tables: Default::default(),
            volumes: Default::default(),
            lcsc: Default::default(),
            loads: BTreeMap::new(),
            default_class: NetClass::default_class(),
            roles: crate::RolePolicy::default(),
            fine_pitch: None,
            rules: Vec::new(),
            net_classes: None,
            fab: FabProfile::default(),
            net_ties: Vec::new(),
        }
    }
}

/// A pair or bus with explicit planar skew and optional return-path checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalGroup {
    pub nets: Vec<String>,
    pub max_spread: Nm,
    pub stitch_radius: Nm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_ground: Option<String>,
    pub require_ground: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockQuote {
    pub manufacturer: String,
    pub mpn: String,
    pub supplier: String,
    pub checked_on: String,
    pub available: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinExpectation {
    pub pad: String,
    pub function: String,
    pub connection: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinTable {
    pub reference: String,
    pub mpn: String,
    pub source: String,
    pub page: String,
    pub pins: Vec<PinExpectation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    /// None denotes the inside of the enclosure, named spaces are keepouts.
    pub name: Option<String>,
    pub owner: Option<String>,
    pub min: [Nm; 3],
    pub max: [Nm; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LcscPart {
    pub manufacturer: String,
    pub mpn: String,
    pub value: String,
    pub package: String,
    pub code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Load {
    pub milliamps: std::num::NonZeroU32,
    pub rise_c: std::num::NonZeroU16,
}

impl Load {
    /// IPC-2221 screening estimate, cross-section in square mils. One
    /// routing width must cover every permitted layer in the group.
    fn width(self, stack: &copperweft_model::Stackup, layer: CopperLayer) -> Nm {
        let k = if stack.is_outer(layer) { 0.048 } else { 0.024 };
        let amps = f64::from(self.milliamps.get()) / 1000.;
        let area = (amps / (k * f64::from(self.rise_c.get()).powf(0.44))).powf(1. / 0.725);
        let copper = stack.copper[usize::from(layer.0)].thickness.as_nm().max(1);
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        Nm::new((area * 25_400.0_f64.powi(2) / copper as f64).ceil() as i64)
    }
}

impl StoredRules {
    pub fn for_board(&self, board: &copperweft_model::Board) -> Result<RuleSet, crate::ExprError> {
        let mut rules = self.resolve(&board.netlist)?;
        for (net, load) in &self.loads {
            let classes = &rules.net_classes;
            let Ok(class) = classes.resolve(classes.class_of(net)) else {
                continue;
            };
            let width = board
                .stackup
                .copper_layers()
                .filter(|&l| class.permits_layer(l))
                .map(|l| load.width(&board.stackup, l))
                .max()
                .unwrap_or_default();
            rules.load_widths.insert(net.clone(), width);
        }
        Ok(rules)
    }

    /// Builds a [`RuleSet`] by applying this to a netlist.
    ///
    /// Returns an error if a condition cannot be read. **A rule set that only half
    /// took effect is never returned**: checking without knowing which rule was
    /// dropped would make a pass guarantee nothing.
    pub fn resolve(
        &self,
        netlist: &copperweft_model::Netlist,
    ) -> Result<RuleSet, crate::ExprError> {
        let mut set = RuleSet::new().with_fab(self.fab.clone());
        if let Some(classes) = &self.net_classes {
            set.net_classes = classes.clone();
        }
        set.net_classes.add(self.default_class.clone());
        // The person's rules go first. Whatever is added later loses.
        for stored in &self.rules {
            set.add_rule(stored.to_rule()?);
        }
        self.roles.apply(&mut set, netlist);
        set.net_ties.clone_from(&self.net_ties);
        Ok(set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constraint::ItemKind;
    use crate::netclass::{DEFAULT_CLASS, NetClass};
    use crate::parse_condition;
    use copperweft_units::mm;

    /// **A net tie still works after being saved and read back.** Order does not matter.
    #[test]
    fn net_ties_survive_storage_and_ignore_order() {
        let stored = StoredRules {
            net_ties: vec![NetTie::new("ANT", "GND")],
            ..StoredRules::default()
        };
        let text = serde_json::to_string(&stored).expect("can be written");
        let back: StoredRules = serde_json::from_str(&text).expect("can be read");
        let set = back
            .resolve(&copperweft_model::Netlist::new())
            .expect("can be built");
        assert!(set.tied("GND", "ANT"));
        assert!(!set.tied("GND", "VDD"));
        // A rules file that writes none reads back empty
        let old: StoredRules =
            serde_json::from_str(&serde_json::to_string(&StoredRules::default()).unwrap()).unwrap();
        assert!(old.net_ties.is_empty());
    }

    /// Builds the example from DESIGN.md, "Design rules", as written.
    fn design_document_rules() -> RuleSet {
        let mut set = RuleSet::new().with_fab(FabProfile::jlcpcb());
        set.net_classes.add(
            NetClass::new(DEFAULT_CLASS)
                .with_clearance(mm("0.13").unwrap())
                .with_track_width(mm("0.15").unwrap())
                .with_via(mm("0.45").unwrap(), mm("0.2").unwrap()),
        );
        set.net_classes.add(
            NetClass {
                extends: Some(DEFAULT_CLASS.to_owned()),
                ..NetClass::new("Power")
            }
            .with_clearance(mm("0.2").unwrap())
            .with_track_width(mm("0.4").unwrap()),
        );
        set.net_classes.add(
            NetClass::new("RF_50R")
                .with_clearance(mm("0.3").unwrap())
                .on_layers(vec![CopperLayer(0)]),
        );

        set.add_rule(
            Rule::new(
                "no_copper_under_antenna",
                Constraint::Disallow {
                    items: vec![ItemKind::Track, ItemKind::Via, ItemKind::Zone],
                },
            )
            .when(
                parse_condition("A.insideArea('ANTENNA_KEEPOUT') && A.NetClass != 'RF_50R'")
                    .expect("condition"),
            ),
        );
        set
    }

    fn item(class: &str, kind: ItemKind) -> ItemContext {
        ItemContext::default().with_net_class(class).with_kind(kind)
    }

    #[test]
    fn routing_microvia_observes_explicit_land_limits_and_reservation() {
        let mut set = RuleSet::new();
        let small = mm("0.10").unwrap();
        set.fab.min_annular_ring = small;
        set.fab.microvia_drill = Some(small);
        set.fab.auto_via_spans = vec![[1, 2], [3, 4]];
        let net = copperweft_model::Net::new("VCC");
        let required = mm("0.45").unwrap();
        set.add_rule(
            Rule::new("power land", Constraint::ViaDiameter(Bounds::min(required)))
                .when(parse_condition("A.NetName == 'VCC'").unwrap())
                .on_layers(LayerScope::Layers {
                    layers: vec![CopperLayer(0)],
                }),
        );
        let via = |a, diameter| {
            set.routing_microvia(
                &net,
                [CopperLayer(a), CopperLayer(a + 1)],
                4,
                (diameter, mm("0.20").unwrap()),
            )
        };
        assert_eq!(via(0, required), Some((required, small)));
        assert_eq!(via(0, mm("0.40").unwrap()), None);
        assert_eq!(via(2, required), Some((mm("0.30").unwrap(), small)));
        assert_eq!(via(1, required), None);
    }

    #[test]
    fn clearance_falls_back_to_the_net_class() {
        let set = design_document_rules();
        let resolved = set.clearance_between(
            &item(DEFAULT_CLASS, ItemKind::Track),
            &item(DEFAULT_CLASS, ItemKind::Track),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(resolved.value, mm("0.13").unwrap());
        assert!(resolved.source.contains("Default"), "{}", resolved.source);
    }

    #[test]
    fn clearance_between_classes_takes_the_larger_requirement() {
        let set = design_document_rules();
        // Default (0.13) and RF_50R (0.3) → 0.3 has to be met
        let resolved = set.clearance_between(
            &item(DEFAULT_CLASS, ItemKind::Track),
            &item("RF_50R", ItemKind::Track),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(resolved.value, mm("0.3").unwrap());
        assert!(resolved.source.contains("RF_50R"));
    }

    #[test]
    fn an_explicit_rule_wins_over_net_classes() {
        let mut set = design_document_rules();
        set.rules.insert(
            0,
            Rule::new(
                "tight_under_bga",
                Constraint::Clearance(Bounds::min(mm("0.09").unwrap())),
            )
            .when(parse_condition("A.enclosedByArea('U1_COURTYARD')").expect("condition")),
        );

        let inside = ItemContext::default()
            .with_net_class("RF_50R")
            .with_kind(ItemKind::Track)
            .inside("U1_COURTYARD", true);
        let resolved = set.clearance_between(
            &inside,
            &item(DEFAULT_CLASS, ItemKind::Track),
            Some(CopperLayer(0)),
            4,
        );
        assert_eq!(
            resolved.value,
            mm("0.09").unwrap(),
            "the rule takes priority"
        );
        assert!(resolved.source.contains("tight_under_bga"));
    }

    #[test]
    fn the_first_matching_rule_wins() {
        let mut set = RuleSet::new();
        set.add_rule(Rule::new(
            "first",
            Constraint::Clearance(Bounds::min(mm("0.5").unwrap())),
        ));
        set.add_rule(Rule::new(
            "second",
            Constraint::Clearance(Bounds::min(mm("0.1").unwrap())),
        ));
        let resolved =
            set.clearance_between(&ItemContext::default(), &ItemContext::default(), None, 4);
        assert_eq!(resolved.value, mm("0.5").unwrap());
        assert!(resolved.source.contains("first"));
    }

    #[test]
    fn layer_scope_limits_where_a_rule_applies() {
        let mut set = design_document_rules();
        set.rules.insert(
            0,
            Rule::new(
                "inner_layers_only",
                Constraint::Clearance(Bounds::min(mm("0.5").unwrap())),
            )
            .on_layers(LayerScope::Inner),
        );

        let a = item(DEFAULT_CLASS, ItemKind::Track);
        let b = item(DEFAULT_CLASS, ItemKind::Track);
        assert_eq!(
            set.clearance_between(&a, &b, Some(CopperLayer(1)), 4).value,
            mm("0.5").unwrap(),
            "applies on inner layers"
        );
        assert_eq!(
            set.clearance_between(&a, &b, Some(CopperLayer(0)), 4).value,
            mm("0.13").unwrap(),
            "does not apply on outer layers"
        );
    }

    #[test]
    fn ignored_rules_do_not_apply() {
        let mut set = RuleSet::new();
        set.add_rule(
            Rule::new("off", Constraint::Clearance(Bounds::min(mm("5").unwrap())))
                .with_severity(Severity::Ignore),
        );
        let resolved =
            set.clearance_between(&ItemContext::default(), &ItemContext::default(), None, 4);
        assert!(
            resolved.value < mm("1").unwrap(),
            "falls back to the default"
        );
    }

    /// ★ Whether the rule forbidding copper in the antenna area really takes effect.
    #[test]
    fn antenna_keepout_disallows_ordinary_copper_but_lets_rf_through() {
        let set = design_document_rules();

        let ordinary = ItemContext::default()
            .with_net_class(DEFAULT_CLASS)
            .with_kind(ItemKind::Track)
            .inside("ANTENNA_KEEPOUT", true);
        let blocked = set.disallowed(&ordinary, Some(CopperLayer(1)), 4);
        assert!(
            blocked.is_some(),
            "an ordinary track inside the area is forbidden"
        );
        assert_eq!(blocked.unwrap().name, "no_copper_under_antenna");

        let rf = ItemContext::default()
            .with_net_class("RF_50R")
            .with_kind(ItemKind::Track)
            .inside("ANTENNA_KEEPOUT", true);
        assert!(
            set.disallowed(&rf, Some(CopperLayer(0)), 4).is_none(),
            "RF is let through"
        );

        let outside = ItemContext::default()
            .with_net_class(DEFAULT_CLASS)
            .with_kind(ItemKind::Track);
        assert!(set.disallowed(&outside, Some(CopperLayer(1)), 4).is_none());
    }

    #[test]
    fn disallow_only_matches_the_listed_item_kinds() {
        let set = design_document_rules();
        // Text is not among the forbidden kinds
        let text = ItemContext::default()
            .with_net_class(DEFAULT_CLASS)
            .with_kind(ItemKind::Text)
            .inside("ANTENNA_KEEPOUT", true);
        assert!(set.disallowed(&text, Some(CopperLayer(0)), 4).is_none());
    }

    #[test]
    fn track_width_comes_from_the_net_class() {
        let set = design_document_rules();
        let resolved = set
            .bounds_for("track_width", &item("Power", ItemKind::Track), None, 4)
            .expect("resolves");
        assert_eq!(resolved.value.min, Some(mm("0.4").unwrap()));
    }

    #[test]
    fn net_name_resolves_through_the_assignment_table() {
        let mut set = design_document_rules();
        set.net_classes.assign("RF", "RF_50R");
        let by_net = ItemContext::default()
            .with_net("RF")
            .with_kind(ItemKind::Track);
        let resolved = set.clearance_between(&by_net, &by_net, Some(CopperLayer(0)), 4);
        assert_eq!(resolved.value, mm("0.3").unwrap());
    }

    #[test]
    fn unknown_constraints_resolve_to_nothing() {
        let set = design_document_rules();
        assert!(
            set.bounds_for("no_such_constraint", &ItemContext::default(), None, 4)
                .is_none()
        );
    }

    #[test]
    fn referenced_areas_are_collected_across_rules() {
        let mut set = design_document_rules();
        set.add_rule(
            Rule::new(
                "shielded",
                Constraint::Clearance(Bounds::min(mm("1").unwrap())),
            )
            .when(parse_condition("A.intersectsArea('SHIELD_CAN')").expect("condition")),
        );
        assert_eq!(set.referenced_areas(), ["ANTENNA_KEEPOUT", "SHIELD_CAN"]);
    }

    #[test]
    fn rules_round_trip_through_their_stored_form() {
        for rule in design_document_rules().rules {
            let stored = StoredRule::from_rule(&rule);
            let json = serde_json::to_string(&stored).expect("serialize");
            let back: StoredRule = serde_json::from_str(&json).expect("deserialize");
            let restored = back.to_rule().expect("the condition can be read back");
            assert_eq!(restored, rule);
        }
    }

    #[test]
    fn unconditional_rules_store_an_empty_condition() {
        let rule = Rule::new(
            "plain",
            Constraint::Clearance(Bounds::min(mm("0.2").unwrap())),
        );
        let stored = StoredRule::from_rule(&rule);
        assert!(stored.condition.is_empty());
        assert_eq!(stored.to_rule().unwrap().condition, Expr::Always);
    }
}
