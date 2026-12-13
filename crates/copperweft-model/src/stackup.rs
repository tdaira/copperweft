//! The layer stack (stackup).
//!
//! How many layers there are, in what order they are stacked, and the thickness and
//! permittivity of each. The layer scope of DRC, the layer span of vias, impedance
//! calculation (DESIGN.md, "Design rules"), the Gerber output layers and the extrusion
//! depth of the 3D view all depend on this.

use serde::{Deserialize, Serialize};

use copperweft_units::Nm;

/// The position of a copper layer. Counted from the top, starting at 0.
///
/// For a 4-layer board: L1(top)=0, L2=1, L3=2, L4(bottom)=3.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(transparent)]
pub struct CopperLayer(pub u8);

impl CopperLayer {
    pub const TOP: Self = Self(0);

    pub const fn index(self) -> u8 {
        self.0
    }
}

impl core::fmt::Display for CopperLayer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "L{}", self.0 + 1)
    }
}

/// A side of the board. Used for the mounting side of components and the orientation of silkscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Top,
    Bottom,
}

impl Side {
    pub const fn flipped(self) -> Self {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

/// The definition of one copper layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopperLayerDef {
    pub name: String,
    /// The finished copper thickness. 1 oz ≈ 35 µm.
    pub thickness: Nm,
}

/// The definition of one dielectric layer. It sits between two copper layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DielectricDef {
    pub name: String,
    pub thickness: Nm,
    /// The relative permittivity. Used for impedance calculation.
    pub epsilon_r: f64,
    /// The loss tangent. Used to estimate loss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss_tangent: Option<f64>,
}

/// The surface finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceFinish {
    #[default]
    Hasl,
    LeadFreeHasl,
    Enig,
    Osp,
    ImmersionSilver,
    ImmersionTin,
}

/// The stackup. From top to bottom, copper and dielectric alternate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stackup {
    /// In order from top to bottom.
    pub copper: Vec<CopperLayerDef>,
    /// The dielectric layers between the copper layers. There are `copper.len() - 1` of them.
    pub dielectrics: Vec<DielectricDef>,
    pub finish: SurfaceFinish,
}

impl Default for Stackup {
    /// The standard four-layer build: what a board has until its stackup is set.
    fn default() -> Self {
        Self::standard(4)
    }
}

impl Stackup {
    /// The most copper layers a stackup may have.
    pub const MAX_LAYERS: u8 = 32;

    /// A typical build with `layers` copper layers (clamped to 1 ..=
    /// [`Stackup::MAX_LAYERS`]), about 1.6 mm thick.
    ///
    /// 35 um copper; prepreg and core alternate from the outside in, as in a
    /// foil build, with 0.21 mm prepreg and the cores sharing what is left of
    /// 1.6 mm (in steps of 0.005 mm, never thinner than 0.1 mm, so a board with
    /// many layers comes out thicker). The numbers are a
    /// starting point for the fabrication notes, not a controlled-impedance
    /// design: the program computes nothing from the thicknesses.
    pub fn standard(layers: u8) -> Self {
        const COPPER: i64 = 35_000;
        const PREPREG: i64 = 210_000;
        const TOTAL: i64 = 1_600_000;
        const STEP: i64 = 5_000;
        const THINNEST: i64 = 100_000;
        let layers = layers.clamp(1, Self::MAX_LAYERS);
        let count = i64::from(layers);
        // Between n copper layers there are n - 1 dielectrics; a single layer
        // still sits on one.
        let gaps = (count - 1).max(1);
        // A two-layer (or one-layer) board is one core. Otherwise the
        // outermost gaps are prepreg and they alternate inwards.
        let is_core = |gap: i64| gaps == 1 || gap % 2 == 1;
        let cores = (0..gaps).filter(|gap| is_core(*gap)).count() as i64;
        let prepregs = gaps - cores;
        let left = TOTAL - count * COPPER - prepregs * PREPREG;
        let core = if cores == 0 {
            0
        } else {
            ((left / cores) / STEP * STEP).max(THINNEST)
        };
        Self {
            copper: (1..=layers)
                .map(|number| CopperLayerDef {
                    name: format!("L{number}"),
                    thickness: Nm::new(COPPER),
                })
                .collect(),
            dielectrics: (0..gaps)
                .map(|gap| {
                    let (name, thickness) = if is_core(gap) {
                        ("Core", core)
                    } else {
                        ("Prepreg", PREPREG)
                    };
                    DielectricDef {
                        name: name.into(),
                        thickness: Nm::new(thickness),
                        epsilon_r: 4.2,
                        loss_tangent: None,
                    }
                })
                .collect(),
            finish: SurfaceFinish::default(),
        }
    }

    /// Whether `layer` is one of this stackup's copper layers.
    pub fn has(&self, layer: CopperLayer) -> bool {
        layer.0 < self.copper_count()
    }

    /// Where `layer` of this stackup is in `other`, a stackup with a different
    /// number of layers: **the bottom stays the bottom**, and every other layer
    /// keeps its number. `None` if `other` has no such layer.
    ///
    /// Going from four layers to two, L4 becomes L2 and L2/L3 have nowhere to
    /// go; going from two to four, L2 becomes L4 and L2/L3 appear empty between
    /// them. The mapping from A to B undoes the mapping from B to A for every
    /// layer that has somewhere to go.
    pub fn layer_in(&self, layer: CopperLayer, other: &Stackup) -> Option<CopperLayer> {
        if !self.has(layer) {
            return None;
        }
        if layer == self.bottom() {
            return Some(other.bottom());
        }
        (layer.0 < other.bottom().0).then_some(layer)
    }

    /// The number of copper layers.
    pub fn copper_count(&self) -> u8 {
        u8::try_from(self.copper.len()).unwrap_or(u8::MAX)
    }

    pub fn top(&self) -> CopperLayer {
        CopperLayer::TOP
    }

    pub fn bottom(&self) -> CopperLayer {
        CopperLayer(self.copper_count().saturating_sub(1))
    }

    /// Returns the copper layers in order from top to bottom.
    pub fn copper_layers(&self) -> impl Iterator<Item = CopperLayer> + use<> {
        (0..self.copper_count()).map(CopperLayer)
    }

    pub fn is_outer(&self, layer: CopperLayer) -> bool {
        layer == CopperLayer::TOP || layer == self.bottom()
    }

    /// The side the copper layer belongs to. `None` for an inner layer.
    pub fn side_of(&self, layer: CopperLayer) -> Option<Side> {
        if layer == CopperLayer::TOP {
            Some(Side::Top)
        } else if layer == self.bottom() {
            Some(Side::Bottom)
        } else {
            None
        }
    }

    /// The copper layer that corresponds to a mounting side.
    pub fn copper_for_side(&self, side: Side) -> CopperLayer {
        match side {
            Side::Top => CopperLayer::TOP,
            Side::Bottom => self.bottom(),
        }
    }

    /// The total thickness of copper and dielectric together.
    pub fn total_thickness(&self) -> Nm {
        let copper: Nm = self.copper.iter().map(|c| c.thickness).sum();
        let dielectric: Nm = self.dielectrics.iter().map(|d| d.thickness).sum();
        copper + dielectric
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_standard_four_layer_build() {
        let stackup = Stackup::default();
        assert_eq!(stackup.copper_count(), 4);
        let thick: Vec<i64> = stackup
            .dielectrics
            .iter()
            .map(|d| d.thickness.as_nm())
            .collect();
        assert_eq!(thick, vec![210_000, 1_040_000, 210_000]);
        assert_eq!(stackup.total_thickness().as_nm(), 1_600_000);
    }

    #[test]
    fn a_standard_build_exists_for_any_number_of_layers() {
        for layers in 1..=Stackup::MAX_LAYERS {
            let stackup = Stackup::standard(layers);
            assert_eq!(stackup.copper_count(), layers);
            assert_eq!(
                stackup.dielectrics.len(),
                usize::from(layers.saturating_sub(1).max(1))
            );
            assert!(
                stackup
                    .dielectrics
                    .iter()
                    .all(|d| d.thickness.as_nm() >= 100_000),
                "{layers} layers: {stackup:?}"
            );
            assert_eq!(stackup.bottom(), CopperLayer(layers - 1));
        }
        // The common counts come out at the usual 1.6 mm
        for layers in [1u8, 2, 4, 6, 8] {
            assert_eq!(
                Stackup::standard(layers).total_thickness().as_nm(),
                1_600_000,
                "{layers} layers"
            );
        }
        assert_eq!(Stackup::standard(0).copper_count(), 1);
        assert_eq!(Stackup::standard(200).copper_count(), Stackup::MAX_LAYERS);
        // Two layers are one core; six are prepreg-core-prepreg-core-prepreg.
        assert_eq!(Stackup::standard(2).dielectrics[0].name, "Core");
        let six: Vec<String> = Stackup::standard(6)
            .dielectrics
            .iter()
            .map(|d| d.name.clone())
            .collect();
        assert_eq!(six, ["Prepreg", "Core", "Prepreg", "Core", "Prepreg"]);
    }

    #[test]
    fn changing_the_number_of_layers_keeps_the_bottom_at_the_bottom() {
        let (two, four, six) = (
            Stackup::standard(2),
            Stackup::standard(4),
            Stackup::standard(6),
        );
        assert_eq!(four.layer_in(CopperLayer(0), &two), Some(CopperLayer(0)));
        assert_eq!(four.layer_in(CopperLayer(3), &two), Some(CopperLayer(1)));
        assert_eq!(four.layer_in(CopperLayer(1), &two), None);
        assert_eq!(four.layer_in(CopperLayer(2), &two), None);
        assert_eq!(two.layer_in(CopperLayer(1), &four), Some(CopperLayer(3)));
        assert_eq!(four.layer_in(CopperLayer(2), &six), Some(CopperLayer(2)));
        assert_eq!(four.layer_in(CopperLayer(3), &six), Some(CopperLayer(5)));
        assert_eq!(
            four.layer_in(CopperLayer(4), &six),
            None,
            "not a layer of the four"
        );
        // There and back, for every layer that has somewhere to go.
        for layer in six.copper_layers() {
            if let Some(there) = six.layer_in(layer, &four) {
                assert_eq!(four.layer_in(there, &six), Some(layer));
            }
        }
        // One layer: top and bottom are the same layer.
        let one = Stackup::standard(1);
        assert_eq!(four.layer_in(CopperLayer(0), &one), None);
        assert_eq!(four.layer_in(CopperLayer(3), &one), Some(CopperLayer(0)));
    }
    use copperweft_units::mm;

    fn copper(name: &str, thickness: &str) -> CopperLayerDef {
        CopperLayerDef {
            name: name.into(),
            thickness: mm(thickness).unwrap(),
        }
    }

    fn dielectric(name: &str, thickness: &str, epsilon_r: f64) -> DielectricDef {
        DielectricDef {
            name: name.into(),
            thickness: mm(thickness).unwrap(),
            epsilon_r,
            loss_tangent: None,
        }
    }

    /// A thin 4-layer stackup, 0.906mm in total.
    fn four_layer() -> Stackup {
        Stackup {
            copper: vec![
                copper("L1", "0.0350"),
                copper("L2", "0.018"),
                copper("L3", "0.018"),
                copper("L4", "0.0350"),
            ],
            dielectrics: vec![
                dielectric("Prepreg", "0.2", 4.2),
                dielectric("Core", "0.4", 4.4),
                dielectric("Prepreg", "0.2", 4.2),
            ],
            finish: SurfaceFinish::Enig,
        }
    }

    #[test]
    fn layer_names_are_one_based() {
        assert_eq!(CopperLayer::TOP.to_string(), "L1");
        assert_eq!(CopperLayer(3).to_string(), "L4");
    }

    #[test]
    fn four_layer_stackup_is_well_formed() {
        let s = four_layer();
        assert_eq!(s.copper_count(), 4);
        assert_eq!(s.top(), CopperLayer(0));
        assert_eq!(s.bottom(), CopperLayer(3));
    }

    #[test]
    fn total_thickness_is_the_sum_of_every_layer() {
        assert_eq!(four_layer().total_thickness(), mm("0.906").unwrap());
    }

    #[test]
    fn outer_layers_are_told_apart_from_inner_ones() {
        let s = four_layer();
        assert!(s.is_outer(CopperLayer(0)));
        assert!(s.is_outer(CopperLayer(3)));
        assert!(!s.is_outer(CopperLayer(1)));
    }

    #[test]
    fn sides_map_to_outer_copper_layers() {
        let s = four_layer();
        assert_eq!(s.side_of(CopperLayer(0)), Some(Side::Top));
        assert_eq!(s.side_of(CopperLayer(3)), Some(Side::Bottom));
        assert_eq!(
            s.side_of(CopperLayer(1)),
            None,
            "an inner layer has no side"
        );
        assert_eq!(s.copper_for_side(Side::Bottom), CopperLayer(3));
        assert_eq!(Side::Top.flipped(), Side::Bottom);
    }

    #[test]
    fn a_two_layer_board_is_all_outer_layers() {
        let s = Stackup {
            copper: vec![copper("F.Cu", "0.035"), copper("B.Cu", "0.035")],
            dielectrics: vec![dielectric("FR4", "1.53", 4.5)],
            finish: SurfaceFinish::Hasl,
        };
        assert!(s.copper_layers().all(|layer| s.is_outer(layer)));
        assert_eq!(s.total_thickness(), mm("1.6").unwrap());
    }

    #[test]
    fn stackup_round_trips_through_json() {
        let s = four_layer();
        let json = serde_json::to_string(&s).expect("serialize");
        let back: Stackup = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, s);
    }
}
