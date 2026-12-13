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
}

impl FabProfile {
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
