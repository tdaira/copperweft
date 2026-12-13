//! The kinds of constraint and what they apply to.
//!
//! Corresponds to the parameter list in DESIGN.md, "Design rules".
//! **What is listed here is the whole set of "parameters the person can set in
//! detail"**, and the UI exposes them 1:1 as they are.

use copperweft_i18n::tr;
use copperweft_model::CopperLayer;
use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

/// How serious a violation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Ignore it. Used to switch a rule off temporarily.
    Ignore,
    /// For information.
    Info,
    /// A caution. Output is still possible.
    Warning,
    /// A manufacturing defect. Should be resolved before output.
    #[default]
    Error,
}

impl Severity {
    /// Whether this should stop output.
    pub const fn blocks_output(self) -> bool {
        matches!(self, Severity::Error)
    }

    pub const fn is_reported(self) -> bool {
        !matches!(self, Severity::Ignore)
    }
}

/// The kind of an object on the board. A rule's condition can refer to it as `A.Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Track,
    Via,
    Pad,
    Zone,
    Hole,
    Text,
    /// The board outline.
    Edge,
    Courtyard,
    Keepout,
}

impl ItemKind {
    pub const fn name(self) -> &'static str {
        match self {
            ItemKind::Track => "track",
            ItemKind::Via => "via",
            ItemKind::Pad => "pad",
            ItemKind::Zone => "zone",
            ItemKind::Hole => "hole",
            ItemKind::Text => "text",
            ItemKind::Edge => "edge",
            ItemKind::Courtyard => "courtyard",
            ItemKind::Keepout => "keepout",
        }
    }

    /// Whether this is treated as copper. Copper is subject to clearance checks.
    pub const fn is_copper(self) -> bool {
        matches!(
            self,
            ItemKind::Track | ItemKind::Via | ItemKind::Pad | ItemKind::Zone
        )
    }
}

/// The range of layers a rule applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum LayerScope {
    /// Every layer.
    #[default]
    All,
    /// Outer layers (top and bottom) only.
    Outer,
    /// Inner layers only.
    Inner,
    /// The listed copper layers only.
    Layers { layers: Vec<CopperLayer> },
    /// Every copper layer but the listed ones, **however many layers the board has**.
    Except { layers: Vec<CopperLayer> },
}

impl LayerScope {
    pub fn matches(&self, layer: CopperLayer, layer_count: u8) -> bool {
        let is_outer = layer.index() == 0 || layer.index() + 1 == layer_count;
        match self {
            LayerScope::All => true,
            LayerScope::Outer => is_outer,
            LayerScope::Inner => !is_outer,
            LayerScope::Layers { layers } => layers.contains(&layer),
            LayerScope::Except { layers } => !layers.contains(&layer),
        }
    }
}

/// A lower and an upper limit for a value. Either side may be given alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Bounds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<Nm>,
}

impl Bounds {
    pub const fn min(value: Nm) -> Self {
        Self {
            min: Some(value),
            max: None,
        }
    }

    pub const fn max(value: Nm) -> Self {
        Self {
            min: None,
            max: Some(value),
        }
    }

    pub const fn range(min: Nm, max: Nm) -> Self {
        Self {
            min: Some(min),
            max: Some(max),
        }
    }

    /// Whether the value is within the range.
    pub fn contains(&self, value: Nm) -> bool {
        self.min.is_none_or(|m| value >= m) && self.max.is_none_or(|m| value <= m)
    }

    /// How far the value is out of range. `None` if it is within the range.
    pub fn violation(&self, value: Nm) -> Option<BoundsViolation> {
        if let Some(min) = self.min
            && value < min
        {
            return Some(BoundsViolation::TooSmall {
                actual: value,
                limit: min,
            });
        }
        if let Some(max) = self.max
            && value > max
        {
            return Some(BoundsViolation::TooLarge {
                actual: value,
                limit: max,
            });
        }
        None
    }
}

/// The details of an out-of-range value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundsViolation {
    TooSmall { actual: Nm, limit: Nm },
    TooLarge { actual: Nm, limit: Nm },
}

impl BoundsViolation {
    pub const fn actual(self) -> Nm {
        match self {
            BoundsViolation::TooSmall { actual, .. } | BoundsViolation::TooLarge { actual, .. } => {
                actual
            }
        }
    }

    pub const fn limit(self) -> Nm {
        match self {
            BoundsViolation::TooSmall { limit, .. } | BoundsViolation::TooLarge { limit, .. } => {
                limit
            }
        }
    }
}

impl core::fmt::Display for BoundsViolation {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            BoundsViolation::TooSmall { actual, limit } => {
                let text = tr!(
                    "{actual} is below the minimum {limit}",
                    actual = actual,
                    limit = limit
                );
                write!(f, "{text}")
            }
            BoundsViolation::TooLarge { actual, limit } => {
                let text = tr!(
                    "{actual} is above the maximum {limit}",
                    actual = actual,
                    limit = limit
                );
                write!(f, "{text}")
            }
        }
    }
}

/// The kinds of constraint. Corresponds to the categories in DESIGN.md, "Design rules".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "constraint", rename_all = "snake_case")]
pub enum Constraint {
    /// Distance between copper and copper.
    Clearance(Bounds),
    /// Distance between holes.
    HoleToHole(Bounds),
    /// Distance between copper and the board edge.
    EdgeClearance(Bounds),

    /// Track width.
    TrackWidth(Bounds),
    /// Via land diameter.
    ViaDiameter(Bounds),
    /// Annular ring width (one side).
    AnnularWidth(Bounds),
    /// Hole diameter.
    HoleSize(Bounds),

    /// Forbids placing these objects at all.
    Disallow { items: Vec<ItemKind> },
}

impl Constraint {
    /// The name shown in the UI and in error messages.
    pub const fn name(&self) -> &'static str {
        match self {
            Constraint::Clearance(_) => "clearance",
            Constraint::HoleToHole(_) => "hole_to_hole",
            Constraint::EdgeClearance(_) => "edge_clearance",
            Constraint::TrackWidth(_) => "track_width",
            Constraint::ViaDiameter(_) => "via_diameter",
            Constraint::AnnularWidth(_) => "annular_width",
            Constraint::HoleSize(_) => "hole_size",
            Constraint::Disallow { .. } => "disallow",
        }
    }

    /// The range, if this constraint carries a range of lengths.
    pub const fn bounds(&self) -> Option<Bounds> {
        match self {
            Constraint::Clearance(b)
            | Constraint::HoleToHole(b)
            | Constraint::EdgeClearance(b)
            | Constraint::TrackWidth(b)
            | Constraint::ViaDiameter(b)
            | Constraint::AnnularWidth(b)
            | Constraint::HoleSize(b) => Some(*b),
            Constraint::Disallow { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    #[test]
    fn severity_order_lets_us_take_the_worst() {
        assert!(Severity::Error > Severity::Warning);
        assert!(Severity::Warning > Severity::Info);
        assert!(Severity::Info > Severity::Ignore);
        assert!(Severity::Error.blocks_output());
        assert!(!Severity::Warning.blocks_output());
        assert!(!Severity::Ignore.is_reported());
    }

    #[test]
    fn bounds_detect_violations_on_both_sides() {
        let bounds = Bounds::range(mm("0.15").unwrap(), mm("2").unwrap());
        assert!(bounds.contains(mm("0.5").unwrap()));
        assert!(
            bounds.contains(mm("0.15").unwrap()),
            "exactly on the limit passes"
        );
        assert!(bounds.contains(mm("2").unwrap()));

        assert_eq!(
            bounds.violation(mm("0.1").unwrap()),
            Some(BoundsViolation::TooSmall {
                actual: mm("0.1").unwrap(),
                limit: mm("0.15").unwrap()
            })
        );
        assert!(matches!(
            bounds.violation(mm("3").unwrap()),
            Some(BoundsViolation::TooLarge { .. })
        ));
        assert_eq!(bounds.violation(mm("1").unwrap()), None);
    }

    #[test]
    fn one_sided_bounds_only_check_that_side() {
        let min_only = Bounds::min(mm("0.13").unwrap());
        assert!(
            min_only.contains(mm("100").unwrap()),
            "passes because there is no upper limit"
        );
        assert!(!min_only.contains(mm("0.1").unwrap()));

        let max_only = Bounds::max(mm("5").unwrap());
        assert!(max_only.contains(Nm::ZERO));
        assert!(!max_only.contains(mm("6").unwrap()));
    }

    #[test]
    fn layer_scope_distinguishes_inner_and_outer() {
        let count = 4;
        assert!(LayerScope::Outer.matches(CopperLayer(0), count));
        assert!(LayerScope::Outer.matches(CopperLayer(3), count));
        assert!(!LayerScope::Outer.matches(CopperLayer(1), count));

        assert!(LayerScope::Inner.matches(CopperLayer(1), count));
        assert!(LayerScope::Inner.matches(CopperLayer(2), count));
        assert!(!LayerScope::Inner.matches(CopperLayer(0), count));

        assert!(LayerScope::All.matches(CopperLayer(2), count));
    }

    #[test]
    fn two_layer_board_has_no_inner_layers() {
        assert!(LayerScope::Outer.matches(CopperLayer(0), 2));
        assert!(LayerScope::Outer.matches(CopperLayer(1), 2));
        assert!(!LayerScope::Inner.matches(CopperLayer(0), 2));
        assert!(!LayerScope::Inner.matches(CopperLayer(1), 2));
    }

    #[test]
    fn explicit_layer_scope_matches_only_listed_layers() {
        let scope = LayerScope::Layers {
            layers: vec![CopperLayer(1)],
        };
        assert!(scope.matches(CopperLayer(1), 4));
        assert!(!scope.matches(CopperLayer(0), 4));
    }

    #[test]
    fn constraint_names_are_stable() {
        assert_eq!(Constraint::Clearance(Bounds::default()).name(), "clearance");
        assert_eq!(
            Constraint::EdgeClearance(Bounds::default()).name(),
            "edge_clearance"
        );
    }

    #[test]
    fn copper_item_kinds_are_identified() {
        assert!(ItemKind::Track.is_copper());
        assert!(ItemKind::Zone.is_copper());
        assert!(!ItemKind::Hole.is_copper());
        assert!(!ItemKind::Text.is_copper());
    }

    #[test]
    fn constraints_round_trip_through_json() {
        for constraint in [
            Constraint::Clearance(Bounds::min(mm("0.13").unwrap())),
            Constraint::TrackWidth(Bounds::range(mm("0.15").unwrap(), mm("2").unwrap())),
            Constraint::Disallow {
                items: vec![ItemKind::Track, ItemKind::Via],
            },
        ] {
            let json = serde_json::to_string(&constraint).expect("serialize");
            let back: Constraint = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(back, constraint, "{json}");
        }
    }

    #[test]
    fn bounds_json_omits_unset_sides() {
        let json = serde_json::to_string(&Bounds::min(mm("0.13").unwrap())).unwrap();
        assert_eq!(json, r#"{"min":"0.13mm"}"#);
    }
}
