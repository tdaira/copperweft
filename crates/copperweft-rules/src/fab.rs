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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jlc_density: Option<JlcDensity>,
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
    /// One-based spans qualified for production, independent of the router.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approved_via_spans: Vec<[u8; 2]>,
    /// Manufacturer limits for the approved partial drill spans, expressed
    /// as maximum depth / drill diameter in thousandths (800 means 0.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microvia_aspect_milli: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_aspect_milli: Option<u32>,
}

fn default_mask_gap() -> Nm {
    Nm::new(50_000)
}

impl FabProfile {
    /// Additional land floor independent of the mechanical annular ring.
    pub fn via_land_floor(&self) -> Option<Nm> {
        (self.jlc_density == Some(JlcDensity::Economy)).then_some(Nm::new(450_000))
    }

    pub fn mechanical_land(&self, drill: Nm) -> Nm {
        (drill + self.min_annular_ring * 2).max(self.via_land_floor().unwrap_or_default())
    }

    /// One-based, ordered layer pair. Only an outer layer and its neighbour
    /// qualify. Two-layer boards, buried and through holes are excluded.
    pub fn blind_microvia_drill(&self, pair: [u8; 2], count: u8) -> Option<Nm> {
        if !self.auto_via_spans.contains(&pair) {
            return None;
        }
        self.process_microvia_drill(pair, count)
    }
    /// Dimensions allowed by DRC for both manual and routed copper.
    pub fn allowed_microvia_drill(&self, pair: [u8; 2], count: u8) -> Option<Nm> {
        if self.approved_via_spans.contains(&pair) {
            self.process_microvia_drill(pair, count)
        } else {
            self.blind_microvia_drill(pair, count)
        }
    }

    pub fn clear_via_approval(&mut self) {
        self.approved_via_spans.clear();
        self.microvia_aspect_milli = None;
        self.partial_aspect_milli = None;
    }
    fn process_microvia_drill(&self, pair: [u8; 2], count: u8) -> Option<Nm> {
        if count < 3 || !(pair == [1, 2] || pair == [count - 1, count]) {
            return None;
        }
        self.microvia_drill.filter(|d| *d > Nm::ZERO)
    }

    /// Check a finished via independently of how it was routed. Measure
    /// dielectric plus intervening foils, excluding the two landing foils.
    pub fn via_process_issue(
        &self,
        stack: &copperweft_model::Stackup,
        via: &copperweft_model::Via,
    ) -> Option<&'static str> {
        let lo = usize::from(via.from.min(via.to).0);
        let hi = usize::from(via.from.max(via.to).0);
        if (lo == hi && stack.copper.len() != 1)
            || hi >= stack.copper.len()
            || via.drill <= Nm::ZERO
        {
            return Some("invalid_via_span");
        }
        if let Some(d) = self.jlc_density {
            let full = lo == 0 && hi + 1 == stack.copper.len();
            let outside = lo == 0 || hi + 1 == stack.copper.len();
            let drill = via.drill.as_nm();
            if !full && d != JlcDensity::Hdi {
                return Some("hdi_required");
            }
            if !full && outside && hi == lo + 1 {
                if self.microvia_drill != Some(via.drill) {
                    return Some("select_matching_laser_drill");
                }
                let Some(gap) = stack.dielectrics.get(lo) else {
                    return Some("invalid_stackup");
                };
                if !(75000..=125000).contains(&drill) || via.diameter - via.drill < Nm::new(150000)
                {
                    return Some("laser_drill_or_land");
                }
                if !(50000..=127000).contains(&gap.thickness.as_nm()) || gap.thickness >= via.drill
                {
                    return Some("laser_dielectric");
                }
            } else {
                // Treat a supplier-approved skip as a composite mechanical span.
                // Its split into stages must be specified in the CAM approval.
                if !full && (via.diameter - via.drill < Nm::new(150000)) {
                    return Some("partial_annular_ring");
                }
                if drill < 150000 || ((!full || self.filled_capped_vias) && drill > 550000) {
                    return Some("mechanical_drill");
                }
                if d == JlcDensity::Hdi
                    && full
                    && i128::from(stack.total_thickness().as_nm()) > 16 * i128::from(drill)
                {
                    return Some("through_via_aspect");
                }
            }
        }
        if lo == 0 && hi + 1 == stack.copper.len() {
            return None;
        }
        let pair = [via.from.min(via.to).0 + 1, via.from.max(via.to).0 + 1];
        if !self.approved_via_spans.contains(&pair) {
            return Some("unapproved_via_span");
        }
        let Some(gaps) = stack.dielectrics.get(lo..hi) else {
            return Some("invalid_stackup");
        };
        let mut depth = 0i128;
        for t in gaps
            .iter()
            .map(|d| d.thickness)
            .chain(stack.copper[lo + 1..hi].iter().map(|c| c.thickness))
        {
            if t <= Nm::ZERO {
                return Some("invalid_stackup");
            }
            depth += i128::from(t.as_nm());
        }
        if self.jlc_density == Some(JlcDensity::Hdi)
            && ((lo > 0 && hi + 1 < stack.copper.len() && depth < 300000)
                || depth > 16 * i128::from(via.drill.as_nm()))
        {
            return Some("buried_via_depth");
        }
        let micro = self
            .process_microvia_drill(pair, stack.copper_count())
            .is_some_and(|d| via.drill <= d);
        if !micro && via.drill < self.min_drill {
            return Some("missing_via_process");
        }
        let limit = if micro {
            self.microvia_aspect_milli
        } else {
            self.partial_aspect_milli
        };
        match limit {
            None | Some(0) => Some(if micro {
                "microvia_limit_missing"
            } else {
                "partial_via_limit_missing"
            }),
            Some(n) if depth * 1000 > i128::from(n) * i128::from(via.drill.as_nm()) => {
                Some(if micro {
                    "microvia_aspect"
                } else {
                    "partial_via_aspect"
                })
            }
            _ => None,
        }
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
            jlc_density: None,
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
            approved_via_spans: Vec::new(),
            microvia_drill: None,
            microvia_aspect_milli: None,
            partial_aspect_milli: None,
        }
    }
}

/// Engineering presets for routed FR-4 with up to 1 oz copper. See docs/JLCPCB.md.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JlcDensity {
    Conservative,
    Economy,
    Standard,
    Dense,
    Hdi,
}
impl JlcDensity {
    pub const ALL: [Self; 5] = [
        Self::Conservative,
        Self::Economy,
        Self::Standard,
        Self::Dense,
        Self::Hdi,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Conservative => "conservative",
            Self::Economy => "economy",
            Self::Standard => "standard",
            Self::Dense => "dense",
            Self::Hdi => "hdi",
        }
    }
    pub fn supports(self, stack: &copperweft_model::Stackup) -> bool {
        let n = stack.copper_count();
        (if self == Self::Hdi {
            (4..=24).contains(&n)
        } else if matches!(self, Self::Dense | Self::Economy) {
            (4..=32).contains(&n)
        } else {
            (2..=32).contains(&n)
        }) && n.is_multiple_of(2)
            && stack
                .copper
                .iter()
                .all(|c| c.thickness > Nm::ZERO && c.thickness <= Nm::new(35000))
    }
    pub fn profile(self) -> FabProfile {
        let mut f = FabProfile::jlcpcb();
        f.jlc_density = Some(self);
        f.name = format!("JLCPCB / {}", self.key());
        let w = match self {
            Self::Conservative => 127000,
            Self::Standard | Self::Economy => 100000,
            Self::Dense => 90000,
            Self::Hdi => 76200,
        };
        f.min_track_width = Nm::new(w);
        f.min_clearance = Nm::new(w);
        if self != Self::Conservative {
            f.min_annular_ring = Nm::new(75000);
            f.min_hole_to_hole = Nm::new(200000);
        }
        if matches!(self, Self::Dense | Self::Hdi) {
            f.min_drill = Nm::new(150000);
            f.filled_capped_vias = true;
        }
        if self == Self::Hdi {
            f.min_hole_to_hole = Nm::new(240000);
            f.min_via_to_track = Nm::new(150000);
            f.microvia_drill = Some(Nm::new(100000));
            f.microvia_aspect_milli = Some(1000);
            f.partial_aspect_milli = Some(16000);
        }
        f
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
    fn laser_selection_and_composite_approval_are_explicit() {
        use copperweft_model::{CopperLayer, Stackup, Via};
        let mut stack = Stackup::standard(6);
        stack.dielectrics[0].thickness = Nm::new(90000);
        let mut fab = JlcDensity::Hdi.profile();
        fab.approved_via_spans.push([1, 2]);
        let mut v = Via::new(
            Default::default(),
            Nm::new(300000),
            Nm::new(125000),
            CopperLayer(0),
            CopperLayer(1),
        );
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("select_matching_laser_drill")
        );
        fab.microvia_drill = Some(v.drill);
        assert_eq!(fab.via_process_issue(&stack, &v), None);
        v.to = CopperLayer(2);
        v.drill = Nm::new(150000);
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("unapproved_via_span")
        );
        fab.approved_via_spans.push([1, 3]);
        assert_eq!(fab.via_process_issue(&stack, &v), None);
    }
    #[test]
    fn via_depth_uses_the_actual_stack_and_the_approved_process() {
        use copperweft_model::{CopperLayer, Stackup, Via};
        let mut stack = Stackup::standard(6);
        let mut fab = FabProfile::default();
        let mut v = Via::new(
            Default::default(),
            Nm::new(300000),
            Nm::new(100000),
            CopperLayer(1),
            CopperLayer(0),
        );
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("unapproved_via_span")
        );
        fab.auto_via_spans = vec![[1, 2], [1, 3]];
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("unapproved_via_span")
        );
        fab.approved_via_spans = fab.auto_via_spans.clone();
        fab.auto_via_spans.clear();
        fab.min_drill = Nm::new(150000);
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("missing_via_process")
        );
        fab.microvia_drill = Some(Nm::new(125000));
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("microvia_limit_missing")
        );
        let mut single = v.clone();
        single.from = single.to;
        assert_eq!(fab.via_process_issue(&Stackup::standard(1), &single), None);
        fab.microvia_drill = Some(v.drill);
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("microvia_limit_missing")
        );
        fab.microvia_aspect_milli = Some(800);
        stack.dielectrics[0].thickness = Nm::new(80000);
        assert_eq!(fab.via_process_issue(&stack, &v), None);
        stack.dielectrics[0].thickness = Nm::new(80001);
        assert_eq!(fab.via_process_issue(&stack, &v), Some("microvia_aspect"));
        v.from = CopperLayer(2);
        v.drill = Nm::new(200000);
        fab.partial_aspect_milli = Some(1000);
        stack.dielectrics[1].thickness = Nm::new(100000);
        assert_eq!(
            fab.via_process_issue(&stack, &v),
            Some("partial_via_aspect")
        );
        v.from = CopperLayer(5);
        assert_eq!(fab.via_process_issue(&stack, &v), None);
    }

    #[test]
    fn profiles_round_trip_through_json() {
        let profile = FabProfile::jlcpcb();
        let json = serde_json::to_string(&profile).expect("serialize");
        let back: FabProfile = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, profile);
    }
}
