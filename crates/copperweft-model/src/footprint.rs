//! Footprints, and their placement on a board (components).

use copperweft_geom::{Aabb, Contour, Mirror, Point, Transform};
use copperweft_units::Angle;
use serde::{Deserialize, Serialize};

use crate::id::Id;
use crate::pad::Pad;
use crate::provenance::Provenance;
use crate::stackup::{CopperLayer, Side, Stackup};

/// The identifier of a footprint.
pub type FootprintId = Id<Footprint>;
/// The identifier of a component.
pub type ComponentId = Id<Component>;

/// A reference to a footprint in an external library.
///
/// # Why it is held by reference
///
/// A footprint is **not part of the board's design**. Other boards use the same one,
/// and a fix should be made in one place. Embedding the footprint itself in each board
/// inevitably leads to the shape of the same part differing slightly from board to board.
/// Parts and footprints are kept by the part library (`copperweft-library`). This is the seam.
///
/// # A reference alone cannot reproduce the board
///
/// A reference points at something mutable outside, so holding only the reference means
/// **the meaning of past boards changes the moment the library changes**.
/// So the project format saves three things: "the reference + a copy of the footprint as
/// it was when resolved + [`Self::digest`]". Loading uses the copy, so it always gives
/// the same thing. If the library side has changed, the digest mismatch makes it
/// **noticeable** (it does not change silently).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FootprintRef {
    /// The name of the library the footprint was resolved from.
    pub library: String,
    /// The name within the library.
    pub name: String,
    /// The digest of the footprint as it was when resolved. **Held only so that a mismatch is noticed.**
    ///
    /// It detects mix-ups and accidents, not tampering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

impl FootprintRef {
    pub fn new(library: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            library: library.into(),
            name: name.into(),
            digest: None,
        }
    }

    pub fn with_digest(mut self, digest: impl Into<String>) -> Self {
        self.digest = Some(digest.into());
        self
    }
}

impl core::fmt::Display for FootprintRef {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}:{}", self.library, self.name)
    }
}

/// A mask or stencil opening independent of the electrical pads.
/// Coordinates and the face are local to the footprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub side: Side,
    pub paste: bool,
    pub polygon: copperweft_geom::Polygon,
}

/// The outline definition of a part. It holds pads and a courtyard.
///
/// The `Package` column of a BOM (`C_0402_1005Metric` and the like) corresponds to this name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footprint {
    pub name: String,
    pub pads: Vec<Pad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Opening>,
    /// The courtyard (the area where components must not interfere with each other). A hard constraint for auto-placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub courtyard: Option<Contour>,
    /// The silkscreen lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub silkscreen: Vec<Contour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Which library it came from. **`None` for one drawn up from dimensions in this program.**
    ///
    /// The project format looks at this, copies the footprint itself into `library/`,
    /// and the placement side holds only the reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<FootprintRef>,
    /// The 3D models of the part: KiCad's `(model …)`. **A reference, not the
    /// shape** — the file stays where the library keeps it.
    ///
    /// With none, or when the file cannot be found, the 3D preview draws a
    /// body guessed from the pads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelRef>,
}

/// A reference to a 3D model file, and how it sits on the footprint.
///
/// The three numbers of each field are x, y, z **as KiCad's 3D viewer counts
/// them**: +y up as seen from the top (the same as a footprint here), +z away
/// from the board. They are kept as written, so a footprint goes out to KiCad
/// with the values it came in with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRef {
    /// The path as the library wrote it. It may begin with a variable, such
    /// as `${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step`.
    pub path: String,
    /// Where the model's origin goes, in millimetres.
    #[serde(default, skip_serializing_if = "ModelRef::is_zero")]
    pub offset: [f64; 3],
    /// How much the model is stretched along each axis. 1 leaves it as it is.
    #[serde(default = "ModelRef::one", skip_serializing_if = "ModelRef::is_one")]
    pub scale: [f64; 3],
    /// The turn about each axis, in degrees.
    #[serde(default, skip_serializing_if = "ModelRef::is_zero")]
    pub rotate: [f64; 3],
}

impl ModelRef {
    /// The model as it is: not moved, stretched or turned.
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            offset: [0.0; 3],
            scale: Self::one(),
            rotate: [0.0; 3],
        }
    }

    const fn one() -> [f64; 3] {
        [1.0; 3]
    }

    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde hands the field over by reference"
    )]
    fn is_zero(value: &[f64; 3]) -> bool {
        value.iter().all(|part| *part == 0.0)
    }

    #[allow(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde hands the field over by reference"
    )]
    fn is_one(value: &[f64; 3]) -> bool {
        value.iter().all(|part| (*part - 1.0).abs() == 0.0)
    }
}

impl Footprint {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            pads: Vec::new(),
            courtyard: None,
            silkscreen: Vec::new(),
            openings: Vec::new(),
            description: None,
            origin: None,
            models: Vec::new(),
        }
    }

    /// Adds a 3D model.
    pub fn with_model(mut self, model: ModelRef) -> Self {
        self.models.push(model);
        self
    }

    /// Records which library it came from.
    pub fn from_library(mut self, origin: FootprintRef) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn with_pads(mut self, pads: impl IntoIterator<Item = Pad>) -> Self {
        self.pads.extend(pads);
        self
    }

    pub fn with_courtyard(mut self, courtyard: Contour) -> Self {
        self.courtyard = Some(courtyard);
        self
    }

    pub fn pad(&self, name: &str) -> Option<&Pad> {
        self.pads.iter().find(|p| p.name == name)
    }

    /// The bounding rectangle of all pads in local coordinates.
    pub fn pad_bounds(&self) -> Aabb {
        self.pads.iter().fold(Aabb::EMPTY, |bb, pad| {
            bb.union(pad.bounds_in_board(Transform::IDENTITY))
        })
    }
}

/// A component placed on the board. A placement instance of a footprint.
///
/// One line of a pick-and-place file and one entry of a BOM correspond to this.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    /// The reference designator. `C3`, `U1`, `J2`. Corresponds to [`crate::PinRef::reference`] in the netlist.
    pub reference: String,
    /// The value. `100nF`, `10k`, or a part number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    pub footprint: FootprintId,
    /// The position on the board.
    pub at: Point,
    #[serde(default, skip_serializing_if = "is_zero_angle")]
    pub rotation: Angle,
    #[serde(default)]
    pub side: Side,
    /// Sourcing information. Used for BOM output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sourcing: Option<Sourcing>,
    /// A component that is not populated (Do Not Populate). Excluded from the BOM and PnP.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dnp: bool,
    /// Centre of the reference relative to the component origin, along board axes.
    /// None keeps automatic positioning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silk_offset: Option<crate::silk::SilkOffset>,
    #[serde(default)]
    pub provenance: Provenance,
}

fn is_zero_angle(a: &Angle) -> bool {
    *a == Angle::ZERO
}
fn is_false(v: &bool) -> bool {
    !*v
}

/// Sourcing information for the BOM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Sourcing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mpn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A snapshot of the stock at the time of ordering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock: Option<u32>,
    /// Which catalogue the part number belongs to. `"mouser"` and the like.
    ///
    /// Paired with `mpn`, it is the key for resolving the part. A part taken from the part
    /// library has `"library"` here.
    /// `manufacturer` and the fields after it are only **a copy from the time of ordering**; the catalogue is authoritative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
}

impl Component {
    pub fn new(reference: impl Into<String>, footprint: FootprintId, at: Point) -> Self {
        Self {
            reference: reference.into(),
            value: String::new(),
            footprint,
            at,
            rotation: Angle::ZERO,
            side: Side::Top,
            sourcing: None,
            dnp: false,
            silk_offset: None,
            provenance: Provenance::default(),
        }
    }

    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn with_rotation(mut self, rotation: Angle) -> Self {
        self.rotation = rotation;
        self
    }

    pub fn on_side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// The transform that maps the footprint's local coordinates to board coordinates.
    ///
    /// Bottom-side mounting is expressed as a mirror about the X axis (corresponding to flipping the board over).
    pub fn transform(&self) -> Transform {
        let mirror = match self.side {
            Side::Top => Mirror::None,
            Side::Bottom => Mirror::AcrossX,
        };
        Transform::placement(self.at, self.rotation, mirror)
    }

    /// The courtyard in board coordinates. Used for auto-placement's interference test.
    pub fn courtyard_in_board(&self, footprint: &Footprint) -> Option<Contour> {
        footprint
            .courtyard
            .as_ref()
            .map(|c| c.transformed(self.transform()))
    }

    /// The union of the pad bounding rectangles in board coordinates.
    pub fn bounds_in_board(&self, footprint: &Footprint) -> Aabb {
        let t = self.transform();
        footprint
            .pads
            .iter()
            .fold(Aabb::EMPTY, |bb, pad| bb.union(pad.bounds_in_board(t)))
    }

    /// The copper layers the given pad exists on.
    pub fn pad_layers(
        &self,
        footprint: &Footprint,
        pad_name: &str,
        stackup: &Stackup,
    ) -> Vec<CopperLayer> {
        footprint
            .pad(pad_name)
            .map(|pad| pad.copper_layers(stackup, self.side))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::{PadKind, PadShape};
    use crate::stackup::{CopperLayerDef, DielectricDef, SurfaceFinish};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn four_layer() -> Stackup {
        Stackup {
            copper: (1..=4)
                .map(|i| CopperLayerDef {
                    name: format!("L{i}"),
                    thickness: mm("0.035").unwrap(),
                })
                .collect(),
            dielectrics: (0..3)
                .map(|_| DielectricDef {
                    name: "FR4".into(),
                    thickness: mm("0.2").unwrap(),
                    epsilon_r: 4.4,
                    loss_tangent: None,
                })
                .collect(),
            finish: SurfaceFinish::Enig,
        }
    }

    /// A two-pad chip component: 0.5 x 0.6mm pads 1mm apart, courtyard 1.8 x 0.9mm.
    fn chip() -> Footprint {
        let pad = |name: &str, x: &str| {
            Pad::smd(
                name,
                PadShape::Rect {
                    width: mm("0.5").unwrap(),
                    height: mm("0.6").unwrap(),
                },
                p(x, "0"),
            )
        };
        Footprint::new("C_0402")
            .with_pads([pad("1", "-0.5"), pad("2", "0.5")])
            .with_courtyard(Contour::from_aabb(Aabb::from_corners(
                p("-0.9", "-0.45"),
                p("0.9", "0.45"),
            )))
    }

    /// The bounding rectangle of one pad of a placed component, in board coordinates.
    fn pad_bounds(component: &Component, footprint: &Footprint, pad: &str) -> Aabb {
        footprint
            .pad(pad)
            .expect("the pad exists")
            .bounds_in_board(component.transform())
    }

    fn footprint_id() -> FootprintId {
        FootprintId::from_raw(1)
    }

    #[test]
    fn footprint_finds_pads_by_name() {
        let fp = chip();
        assert!(fp.pad("1").is_some());
        assert!(fp.pad("2").is_some());
        assert!(fp.pad("3").is_none());
    }

    #[test]
    fn rotation_moves_the_pads_around_the_component_origin() {
        let fp = chip();
        let c = Component::new("C3", footprint_id(), p("2.5", "-4")).with_rotation(Angle::DEG_90);

        // The 90° rotation moves pad 1 to the lower side of the component
        let bb = pad_bounds(&c, &fp, "1");
        assert_eq!(bb.center(), p("2.5", "-4.5"));
        // Width and height swap
        assert_eq!(bb.width(), mm("0.6").unwrap());
        assert_eq!(bb.height(), mm("0.5").unwrap());
    }

    #[test]
    fn unrotated_component_keeps_pad_geometry() {
        let fp = chip();
        let c = Component::new("C1", footprint_id(), p("0", "0"));
        let bb = pad_bounds(&c, &fp, "2");
        assert_eq!(bb.center(), p("0.5", "0"));
        assert_eq!(bb.width(), mm("0.5").unwrap());
    }

    #[test]
    fn bottom_side_placement_mirrors_the_footprint() {
        let fp = chip();
        let top = Component::new("C1", footprint_id(), p("0", "1"));
        let bottom = top.clone().on_side(Side::Bottom);

        let top_pad = pad_bounds(&top, &fp, "1");
        let bottom_pad = pad_bounds(&bottom, &fp, "1");

        // X stays as it is; Y is flipped about the component origin
        assert_eq!(top_pad.center().x, bottom_pad.center().x);
        assert_eq!(top_pad.center(), p("-0.5", "1"));
        assert_eq!(bottom_pad.center(), p("-0.5", "1"));
        // The pad ends up on the bottom copper layer
        assert_eq!(
            bottom.pad_layers(&fp, "1", &four_layer()),
            vec![CopperLayer(3)]
        );
        assert_eq!(
            top.pad_layers(&fp, "1", &four_layer()),
            vec![CopperLayer(0)]
        );
    }

    #[test]
    fn bottom_side_mirroring_is_visible_for_asymmetric_footprints() {
        // Mirroring is only visible with an asymmetric footprint
        let fp = Footprint::new("ASYM").with_pads([Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.4").unwrap(),
                height: mm("0.4").unwrap(),
            },
            p("0", "1"),
        )]);
        let top = Component::new("U1", footprint_id(), Point::ORIGIN);
        let bottom = top.clone().on_side(Side::Bottom);

        assert_eq!(pad_bounds(&top, &fp, "1").center(), p("0", "1"));
        assert_eq!(
            pad_bounds(&bottom, &fp, "1").center(),
            p("0", "-1"),
            "Y is flipped on the bottom side"
        );
    }

    #[test]
    fn courtyard_follows_the_placement() {
        let fp = chip();
        let c = Component::new("C1", footprint_id(), p("5", "5")).with_rotation(Angle::DEG_90);
        let courtyard = c.courtyard_in_board(&fp).expect("courtyard");
        let bb = courtyard.aabb();
        assert_eq!(bb.center(), p("5", "5"));
        // The 90° rotation turns 1.8x0.9 into 0.9x1.8
        assert_eq!(bb.width(), mm("0.9").unwrap());
        assert_eq!(bb.height(), mm("1.8").unwrap());
    }

    #[test]
    fn component_without_courtyard_reports_none() {
        let fp = Footprint::new("NO_CY");
        let c = Component::new("X1", footprint_id(), Point::ORIGIN);
        assert!(c.courtyard_in_board(&fp).is_none());
    }

    #[test]
    fn through_hole_pads_appear_on_every_layer_regardless_of_side() {
        let fp = Footprint::new("THT").with_pads([Pad::through_hole(
            "1",
            PadShape::Circle {
                diameter: mm("1.6").unwrap(),
            },
            Point::ORIGIN,
            mm("0.8").unwrap(),
        )]);
        let stackup = four_layer();
        let top = Component::new("J1", footprint_id(), Point::ORIGIN);
        let bottom = top.clone().on_side(Side::Bottom);
        assert_eq!(top.pad_layers(&fp, "1", &stackup).len(), 4);
        assert_eq!(bottom.pad_layers(&fp, "1", &stackup).len(), 4);
    }

    #[test]
    fn missing_pad_lookups_return_empty() {
        let fp = chip();
        let c = Component::new("C1", footprint_id(), Point::ORIGIN);
        assert!(fp.pad("99").is_none());
        assert!(c.pad_layers(&fp, "99", &four_layer()).is_empty());
    }

    #[test]
    fn component_bounds_cover_all_pads() {
        let fp = chip();
        let c = Component::new("C1", footprint_id(), p("2", "3"));
        let bb = c.bounds_in_board(&fp);
        // The bounds of two pads: 0.5*2 + 0.5 = 1.5 wide
        assert_eq!(bb.width(), mm("1.5").unwrap());
        assert_eq!(bb.height(), mm("0.6").unwrap());
        assert_eq!(bb.center(), p("2", "3"));
    }

    #[test]
    fn dnp_components_are_flagged() {
        let mut c = Component::new("R99", footprint_id(), Point::ORIGIN);
        assert!(!c.dnp);
        c.dnp = true;
        // The BOM / PnP output side excludes it by this flag
        assert!(c.dnp);
    }

    #[test]
    fn component_round_trips_through_json() {
        let c = Component::new("U1", footprint_id(), p("6.25", "-2.5"))
            .with_value("MCU")
            .with_rotation(Angle::DEG_180);
        let json = serde_json::to_string(&c).expect("serialize");
        let back: Component = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, c);
        assert!(
            json.contains("6.25mm"),
            "coordinates are stored in a readable form: {json}"
        );
    }

    #[test]
    fn footprint_round_trips_through_json() {
        let fp = chip();
        let json = serde_json::to_string(&fp).expect("serialize");
        let back: Footprint = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, fp);
    }

    #[test]
    fn pad_kind_survives_serialisation() {
        let fp = Footprint::new("MIX").with_pads([
            Pad::smd(
                "1",
                PadShape::Circle {
                    diameter: mm("0.5").unwrap(),
                },
                Point::ORIGIN,
            ),
            Pad::through_hole(
                "2",
                PadShape::Circle {
                    diameter: mm("1.6").unwrap(),
                },
                p("2", "0"),
                mm("0.8").unwrap(),
            ),
        ]);
        let back: Footprint = serde_json::from_str(&serde_json::to_string(&fp).unwrap()).unwrap();
        assert_eq!(back.pad("1").unwrap().kind, PadKind::Smd);
        assert_eq!(
            back.pad("2").unwrap().kind,
            PadKind::ThroughHole {
                drill: mm("0.8").unwrap()
            }
        );
    }
}
