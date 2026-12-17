//! Fabrication profiles (DESIGN.md, "Design rules").
//!
//! A profile describes what a fab can manufacture. Choosing one sets the lower
//! limits of the rules, and **a setting below those limits is never overwritten
//! on its own**: the requirement is that the person can set everything in detail,
//! so values must not be rewritten silently. What it lets through is reported
//! instead — the DRC holds every track, gap, hole and annular ring to the profile
//! as an error under the fab's name, whatever the net class or a rule allows.

use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

/// What a fab can manufacture.
///
/// # About the numbers in the bundled presets
///
/// They are **defaults** based on each company's published specifications;
/// always compare them with the latest specification sheet before ordering.
/// Capability tables get revised, and they change with the options ordered.
/// The numbers can be overridden per project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FabProfile {
    pub name: String,
    /// Minimum trace width.
    pub min_track_width: Nm,
    /// Minimum clearance (copper to copper).
    pub min_clearance: Nm,
    /// Minimum drill diameter.
    pub min_drill: Nm,
    /// Minimum annular ring (one side).
    pub min_annular_ring: Nm,
    /// Minimum distance between copper and the board edge.
    pub min_edge_clearance: Nm,
    /// Minimum distance between holes.
    pub min_hole_to_hole: Nm,
    /// Edge of the drill to foreign tracks (independent of the land).
    #[serde(default)]
    pub min_via_to_track: Nm,
    /// Drill edge to an SMD solder mask opening. A project margin, not a fab guarantee.
    #[serde(default = "default_mask_gap")]
    pub min_via_to_mask: Nm,
    /// Explicit fabrication process for all vias. Absent in legacy projects.
    #[serde(default)]
    pub filled_capped_vias: bool,
    /// Largest circular SMD pad requiring ENIG. Zero disables the check.
    #[serde(default)]
    pub enig_up_to: Nm,
    /// One-based drill spans explicitly available for automatic layer changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_via_spans: Vec<[u8; 2]>,
    /// Exact drill for approved blind transitions between adjacent layers.
    /// Other holes retain the ordinary fabrication minimum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microvia_drill: Option<Nm>,
}

fn default_mask_gap() -> Nm {
    Nm::new(50_000)
}

impl FabProfile {
    /// One-based, ordered layer pair. Only an outer layer and its neighbour
    /// qualify. Two-layer boards, buried and through holes are excluded.
    pub fn blind_microvia_drill(&self, pair: [u8; 2], count: u8) -> Option<Nm> {
        if count < 3
            || !(pair == [1, 2] || pair == [count - 1, count])
            || !self.auto_via_spans.contains(&pair)
        {
            return None;
        }
        self.microvia_drill.filter(|d| *d > Nm::ZERO)
    }

    /// Minimum centre distance between two drills, regardless of net or via fill.
    pub fn drill_spacing(&self, a: Nm, b: Nm) -> Nm {
        (a + b) / 2 + self.min_hole_to_hole
    }

    /// Minimum distance from an open via centre to the copper pad.
    /// A smaller mask opening never permits drilling the pad itself.
    pub fn via_pad_margin(&self, drill: Nm, expansion: Option<Nm>) -> Nm {
        let Some(expansion) = expansion else {
            return drill / 2;
        };
        drill / 2 + (expansion + self.min_via_to_mask.max(Nm::ZERO)).max(Nm::ZERO)
    }

    /// JLCPCB's standard capability (2 to 6 layers, 1 oz).
    pub fn jlcpcb() -> Self {
        Self {
            name: "JLCPCB (standard)".into(),
            min_track_width: Nm::new(127_000), // 5 mil
            min_clearance: Nm::new(127_000),   // 5 mil
            min_drill: Nm::new(200_000),       // 0.2mm
            // The value the standard via (0.45mm land / 0.2mm drill) just passes
            min_annular_ring: Nm::new(125_000),
            min_edge_clearance: Nm::new(200_000),
            min_hole_to_hole: Nm::new(500_000),
            min_via_to_track: Nm::new(200_000),
            min_via_to_mask: default_mask_gap(),
            filled_capped_vias: false,
            enig_up_to: Nm::new(250_000),
            auto_via_spans: Vec::new(),
            microvia_drill: None,
        }
    }
}

impl Default for FabProfile {
    fn default() -> Self {
        Self::jlcpcb()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_round_trip_through_json() {
        let profile = FabProfile::jlcpcb();
        let json = serde_json::to_string(&profile).expect("serialize");
        let back: FabProfile = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, profile);
    }
}
