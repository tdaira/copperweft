//! Authors symbols and footprints from the numbers in a datasheet.
//!
//! # Why nobody is asked to write S-expressions
//!
//! A part that cannot be downloaded is authored by the AI reading the datasheet. If the AI
//! wrote the `.kicad_mod` directly, **a spelling mistake could not be told from a dimension mistake**.
//! One misplaced parenthesis garbles the shape, and the file still reads.
//!
//! The types here are shaped to do nothing more than list "the numbers printed in the datasheet".
//! Lengths are strings like `"0.4mm"` (the same reading and writing as `copperweft_units::Nm`).
//! A person reviewing the part can also match the datasheet's drawing against the numbers one to one.
//!
//! # Orientation
//!
//! A footprint is **the part seen from above, with +y up** (the same as a board of this layout).
//! The land pattern drawing of the datasheet can be copied as it is.

use copperweft_geom::{Aabb, Contour, Point, Vec2};
use copperweft_io_kicad::natural_order;
use copperweft_model::{Footprint, ModelRef, Pad, PadKind, PadShape, PinRole, Symbol, SymbolPin};
use copperweft_units::{Angle, Nm};
use serde::{Deserialize, Serialize};

use crate::generate::{
    COURTYARD_MARGIN, Chip, DualRow, Fillet, PinHeader, QuadFlatNoLead, SILK_OFFSET,
};
use crate::{LibraryError, Result};

/// Adds no fillet.
///
/// The generators size a pad as "terminal dimension + fillet", but what arrives here is
/// **the datasheet's recommended land itself**. Adding it again would count it twice.
const AS_DRAWN: Fillet = Fillet {
    toe: Nm::ZERO,
    heel: Nm::ZERO,
    side: Nm::ZERO,
};

/// The dimensions of a footprint, copied from the datasheet's recommended land pattern.
///
/// In JSON it has the form `{"kind": "qfn", "pins": 48, "pitch": "0.4mm", …}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FootprintSpec {
    /// A two-terminal chip part. `size` is `"0402"` `"0603"` `"0805"` `"1206"`
    /// (metric codes such as `"1005"` are accepted too).
    Chip { size: String },
    /// Bottom terminals on four sides (QFN). Pin 1 is at the top of the left side, counting anticlockwise from there.
    Qfn {
        /// The total number of terminals (all four sides; the bottom pad is not counted). A multiple of 4.
        pins: usize,
        pitch: Nm,
        /// The width and height of the body.
        body: (Nm, Nm),
        /// The pad width (along the pitch).
        pad_width: Nm,
        /// The pad length (towards the centre of the body).
        pad_length: Nm,
        /// The **centre-to-centre distance** of the pads on opposite sides.
        ///
        /// Without it, the outer end of the pads is aligned with the edge of the body. For a part
        /// whose recommended land sticks out of the body (most do), leaving this out puts the pads in the wrong place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_spacing: Option<Nm>,
        /// The width and height of the thermal pad on the bottom. Its name is "total number of terminals + 1".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exposed_pad: Option<(Nm, Nm)>,
    },
    /// Two rows (SOIC / SOP / DFN). Pin 1 is at the top of the left row; the right row runs from bottom to top.
    DualRow {
        /// The total number of terminals. Even.
        pins: usize,
        pitch: Nm,
        /// The **centre-to-centre distance** of the pads of the left and right rows.
        row_spacing: Nm,
        /// The pad width (along the pitch).
        pad_width: Nm,
        /// The pad length (across the rows).
        pad_length: Nm,
        /// The width and height of the body. Without it, it is estimated from the run of pads.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<(Nm, Nm)>,
    },
    /// A through-hole pin header.
    PinHeader {
        /// The total number of terminals. A multiple of `rows`.
        pins: usize,
        rows: usize,
        pitch: Nm,
        drill: Nm,
        /// The diameter of the land.
        pad: Nm,
    },
    /// Pads written one by one. For shapes that fit none of the above.
    Pads {
        pads: Vec<PadSpec>,
        /// The width and height of the courtyard (centred on the origin). Without it, the box
        /// around the pads and the body plus a 0.25mm margin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        courtyard: Option<(Nm, Nm)>,
        /// The width and height of the body (centred on the origin). If present, its outline is drawn on the silkscreen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<(Nm, Nm)>,
    },
}

/// The shape of a pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadShapeSpec {
    #[default]
    Rect,
    /// Rounded rectangle. The radius is [`PadSpec::corner_radius`] (without it, 1/4 of the shorter side).
    RoundRect,
    Oval,
    /// Circle. `width` and `height` must be the same value (the diameter).
    Circle,
}

/// One pad. The position is from the part's origin, **with +y up**.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PadSpec {
    /// The pad number. It is matched against the pin numbers of the symbol.
    /// Left empty, it is a mechanical pad connected to nothing.
    pub name: String,
    pub x: Nm,
    pub y: Nm,
    pub width: Nm,
    pub height: Nm,
    #[serde(default)]
    pub shape: PadShapeSpec,
    /// The corner radius. Only meaningful for [`PadShapeSpec::RoundRect`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<Nm>,
    /// The hole diameter. With it the pad is through-hole, without it surface-mount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<Nm>,
    /// The side a surface-mount pad is placed on. Without it, the top.
    ///
    /// Pads for a clip that grips the edge of the board put **the same number on the top and the bottom**
    /// and join them with a small pad that has a hole (a via). If the bottom could not be written, that shape could not be authored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<copperweft_model::Side>,
}

fn size(pair: (Nm, Nm)) -> Vec2 {
    Vec2::new(pair.0, pair.1)
}

fn centered(width: Nm, height: Nm) -> Aabb {
    Aabb::from_corners(
        Point::new(-(width / 2), -(height / 2)),
        Point::new(width / 2, height / 2),
    )
}

/// What `lib author-footprint` reads: the dimensions ([`FootprintSpec`], whose
/// fields sit directly in the object), and the 3D models of the part when
/// there are any.
///
/// ```json
/// {"kind": "chip", "size": "0402",
///  "models": [{"path": "${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step"}]}
/// ```
///
/// **A model is a reference**: the path of a STEP file, as a KiCad footprint
/// writes it in `(model …)`, with `offset` (mm), `scale` and `rotate`
/// (degrees) when the model does not sit on the footprint as it is. The file
/// is not copied into the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootprintSheet {
    #[serde(flatten)]
    pub spec: FootprintSpec,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelRef>,
}

impl FootprintSheet {
    /// Builds the footprint: the pads from the dimensions
    /// ([`build_footprint`]), and the model references as they are.
    pub fn build(&self, name: &str) -> Result<Footprint> {
        let mut footprint = build_footprint(name, &self.spec)?;
        for model in &self.models {
            if model.path.trim().is_empty() {
                return Err(LibraryError::Spec {
                    name: name.to_owned(),
                    why: "a model has an empty path".to_owned(),
                });
            }
        }
        footprint.models.clone_from(&self.models);
        Ok(footprint)
    }
}

/// Builds a footprint from its dimensions.
///
/// Shapes that have a generator ([`crate::generate`]) use it. **The same shape is not built
/// in two places** — if the pin numbering disagreed, the nets would shift
/// depending on which one authored the part.
pub fn build_footprint(name: &str, spec: &FootprintSpec) -> Result<Footprint> {
    let refuse = |why: String| LibraryError::Spec {
        name: name.to_owned(),
        why,
    };
    // A zero or negative dimension is a forgotten unit or a mixed-up field. If it were turned into a shape,
    // it would pass as a pad of width 0, so stop here.
    let positive = |label: &str, value: Nm| -> Result<()> {
        if value > Nm::ZERO {
            Ok(())
        } else {
            Err(refuse(format!(
                "{label} is {value} (a positive length is required)"
            )))
        }
    };

    match spec {
        FootprintSpec::Chip { size } => Chip::metric(size)
            .map(|chip| chip.build(name))
            .ok_or_else(|| refuse(format!("unknown chip size {size:?}"))),

        FootprintSpec::Qfn {
            pins,
            pitch,
            body,
            pad_width,
            pad_length,
            row_spacing,
            exposed_pad,
        } => {
            if *pins == 0 || *pins % 4 != 0 {
                return Err(refuse(format!(
                    "the QFN pin count {pins} is not a multiple of 4"
                )));
            }
            for (label, value) in [
                ("pitch", *pitch),
                ("body width", body.0),
                ("body height", body.1),
                ("pad_width", *pad_width),
                ("pad_length", *pad_length),
            ] {
                positive(label, value)?;
            }
            if let Some((width, height)) = exposed_pad {
                positive("exposed_pad width", *width)?;
                positive("exposed_pad height", *height)?;
            }
            // The generator aligns the outer end of the pads with the edge of the "body". When the centre
            // distance is given, have it build with a stand-in body that puts them at that position.
            let reach = match row_spacing {
                Some(spacing) => {
                    positive("row_spacing", *spacing)?;
                    Vec2::new(
                        *spacing + *pad_length,
                        *spacing + *pad_length + (body.1 - body.0),
                    )
                }
                None => size(*body),
            };
            let footprint = QuadFlatNoLead {
                pins_per_side: *pins / 4,
                pitch: *pitch,
                body: reach,
                terminal_length: *pad_length,
                terminal_width: *pad_width,
                thermal_pad: exposed_pad.map(size),
                fillet: AS_DRAWN,
            }
            .build(name);
            // The frame and the silkscreen are decided again from the real body, not the stand-in one.
            Ok(framed(footprint, Some(centered(body.0, body.1)), None))
        }

        FootprintSpec::DualRow {
            pins,
            pitch,
            row_spacing,
            pad_width,
            pad_length,
            body,
        } => {
            if *pins == 0 || *pins % 2 != 0 {
                return Err(refuse(format!("the two-row pin count {pins} is not even")));
            }
            for (label, value) in [
                ("pitch", *pitch),
                ("row_spacing", *row_spacing),
                ("pad_width", *pad_width),
                ("pad_length", *pad_length),
            ] {
                positive(label, value)?;
            }
            let per_side = *pins / 2;
            let body = match body {
                Some(body) => {
                    positive("body width", body.0)?;
                    positive("body height", body.1)?;
                    size(*body)
                }
                // If it is not given: the gap between the inner ends of the pads, and the length of the row.
                None => Vec2::new(
                    (*row_spacing - *pad_length).max(*pad_width),
                    *pitch * i64::try_from(per_side).unwrap_or(1),
                ),
            };
            Ok(DualRow {
                pins_per_side: per_side,
                pitch: *pitch,
                // The generator takes the distance between the tips of the terminals.
                span: *row_spacing + *pad_length,
                terminal_length: *pad_length,
                terminal_width: *pad_width,
                body,
                fillet: AS_DRAWN,
            }
            .build(name))
        }

        FootprintSpec::PinHeader {
            pins,
            rows,
            pitch,
            drill,
            pad,
        } => {
            if *rows == 0 || *pins == 0 || *pins % *rows != 0 {
                return Err(refuse(format!(
                    "the pin header pin count {pins} is not divisible by the row count {rows}"
                )));
            }
            positive("pitch", *pitch)?;
            positive("drill", *drill)?;
            if pad <= drill {
                return Err(refuse(format!(
                    "the land diameter {pad} is not larger than the hole diameter {drill} (no copper would remain)"
                )));
            }
            Ok(PinHeader {
                rows: *rows,
                columns: *pins / *rows,
                pitch: *pitch,
                drill: *drill,
                land: *pad,
            }
            .build(name))
        }

        FootprintSpec::Pads {
            pads,
            courtyard,
            body,
        } => {
            if pads.is_empty() {
                return Err(refuse("there are no pads".into()));
            }
            let mut footprint = Footprint::new(name);
            for pad in pads {
                let label = |field: &str| format!("{field} of pad {:?}", pad.name);
                positive(&label("width"), pad.width)?;
                positive(&label("height"), pad.height)?;
                let shape = match pad.shape {
                    PadShapeSpec::Rect => PadShape::Rect {
                        width: pad.width,
                        height: pad.height,
                    },
                    PadShapeSpec::RoundRect => PadShape::RoundRect {
                        width: pad.width,
                        height: pad.height,
                        radius: pad.corner_radius.unwrap_or(pad.width.min(pad.height) / 4),
                    },
                    PadShapeSpec::Oval => PadShape::Oval {
                        width: pad.width,
                        height: pad.height,
                    },
                    PadShapeSpec::Circle => {
                        if pad.width != pad.height {
                            return Err(refuse(format!(
                                "the circular pad {:?} has width {} and height {}, which differ",
                                pad.name, pad.width, pad.height
                            )));
                        }
                        PadShape::Circle {
                            diameter: pad.width,
                        }
                    }
                };
                let mut built = Pad::smd(pad.name.clone(), shape, Point::new(pad.x, pad.y));
                if let Some(drill) = pad.drill {
                    positive(&label("drill"), drill)?;
                    if drill >= pad.width.min(pad.height) {
                        return Err(refuse(format!(
                            "the hole {drill} of pad {:?} is not smaller than the pad",
                            pad.name
                        )));
                    }
                    built.kind = PadKind::ThroughHole { drill };
                }
                if let Some(side) = pad.side {
                    if pad.drill.is_some() && side != copperweft_model::Side::Top {
                        return Err(refuse(format!(
                            "the pad {:?} has a hole and appears on both sides; do not give side",
                            pad.name
                        )));
                    }
                    built.side = side;
                }
                footprint.pads.push(built);
            }
            let body = match body {
                Some((width, height)) => {
                    positive("body width", *width)?;
                    positive("body height", *height)?;
                    Some(centered(*width, *height))
                }
                None => None,
            };
            let courtyard = match courtyard {
                Some((width, height)) => {
                    positive("courtyard width", *width)?;
                    positive("courtyard height", *height)?;
                    Some(centered(*width, *height))
                }
                None => None,
            };
            Ok(framed(footprint, body, courtyard))
        }
    }
}

/// Adds the courtyard and the silkscreen.
///
/// **The courtyard is always present** (it is a hard constraint of auto-placement; without it components overlap).
/// If none is given, a margin is added to the box around the pads and the body.
/// The silkscreen is the body outline. If the body is not known, nothing is drawn — nothing is better than drawing a shape we do not know.
fn framed(mut footprint: Footprint, body: Option<Aabb>, courtyard: Option<Aabb>) -> Footprint {
    let extent = body.map_or_else(
        || footprint.pad_bounds(),
        |body| footprint.pad_bounds().union(body),
    );
    footprint.courtyard = Some(Contour::from_aabb(
        courtyard.unwrap_or_else(|| extent.inflated(COURTYARD_MARGIN)),
    ));
    footprint.silkscreen = body
        .map(|body| Contour::from_aabb(body.inflated(SILK_OFFSET)))
        .into_iter()
        .collect();
    footprint
}

// ── Symbols ──────────────────────────────

/// Which side of the frame a pin comes out of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// One pin. One row of the datasheet's pin table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinSpec {
    /// The pad number. Spell it the same as the pad name of the footprint.
    pub number: String,
    /// The function name (`VDD`, `P0.01`, `!RESET`).
    pub name: String,
    #[serde(default)]
    pub role: PinRole,
    /// The side it comes out of. Without it, decided from the kind and the name ([`build_symbol`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<PinSide>,
    /// Which unit of a multi-unit part (starting at 1). `0` is shared by all units. Without it, 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<u32>,
}

/// The contents of a symbol. [`build_symbol`] decides the drawing, so only the pin table is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolSpec {
    pub name: String,
    /// The reference designator prefix (`U`, `Q`, `J`).
    pub reference_prefix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasheet: Option<String>,
    /// The name of the default footprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<String>,
    pub pins: Vec<PinSpec>,
}

/// The schematic grid. **The end of a pin is always put on it** —
/// KiCad's wires sit on the grid, so no wire connects to a pin that is off it.
const GRID: Nm = Nm::new(2_540_000);

/// Where a pin with no side given goes.
///
/// Follows schematic convention: power at the top, GND at the bottom, what comes in on the left, what goes out on the right.
/// Bidirectional pins (GPIO) go to the right — a microcontroller then keeps only power and inputs on the left
/// and does not grow too tall.
fn default_side(pin: &PinSpec) -> PinSide {
    let name = pin.name.to_uppercase();
    if pin.role.is_power() {
        if name.contains("GND") || name.contains("VSS") {
            return PinSide::Bottom;
        }
        if name.contains("VDD") || name.contains("VCC") {
            return PinSide::Top;
        }
    }
    match pin.role {
        PinRole::Output
        | PinRole::PowerOut
        | PinRole::TriState
        | PinRole::OpenCollector
        | PinRole::OpenEmitter
        | PinRole::Bidirectional => PinSide::Right,
        PinRole::Input
        | PinRole::PowerIn
        | PinRole::Passive
        | PinRole::Free
        | PinRole::Unspecified
        | PinRole::NoConnect => PinSide::Left,
    }
}

fn grid(steps: usize) -> Nm {
    GRID * i64::try_from(steps).unwrap_or(0)
}

/// Builds a symbol from a pin table.
///
/// The pins are laid out around a rectangular frame on the 2.54mm grid. A pin is 2.54mm long.
/// Within a side the order is the order written (left and right from the top, top and bottom from the left).
///
/// # Multi-unit
///
/// Each unit is a separate drawing, but they share one frame (the graphics of the model
/// do not distinguish units). The pins shared by all units (`unit: 0`) are laid out first, and
/// each unit's pins continue from there. **Things that are drawn at the same time never overlap.**
///
/// # The order of the returned pins
///
/// Pad-number order. Writing it to a KiCad file and reading it back does not change the order.
pub fn build_symbol(spec: &SymbolSpec) -> Symbol {
    const SIDES: [PinSide; 4] = [PinSide::Left, PinSide::Right, PinSide::Top, PinSide::Bottom];
    let side_of = |pin: &PinSpec| pin.side.unwrap_or_else(|| default_side(pin));
    let unit_of = |pin: &PinSpec| pin.unit.unwrap_or(1);
    let index_of = |side: PinSide| SIDES.iter().position(|each| *each == side).unwrap_or(0);

    // The number of pins shared by all units, per side.
    let mut shared = [0usize; 4];
    for pin in spec.pins.iter().filter(|pin| unit_of(pin) == 0) {
        shared[index_of(side_of(pin))] += 1;
    }
    // For each pin "which position within its side", and for each side the number of slots needed.
    let mut slots = Vec::with_capacity(spec.pins.len());
    let mut needed = shared;
    let mut used: std::collections::BTreeMap<(u32, usize), usize> =
        std::collections::BTreeMap::new();
    for pin in &spec.pins {
        let (unit, side) = (unit_of(pin), index_of(side_of(pin)));
        let count = used.entry((unit, side)).or_default();
        let slot = if unit == 0 {
            *count
        } else {
            shared[side] + *count
        };
        *count += 1;
        needed[side] = needed[side].max(slot + 1);
        slots.push(slot);
    }

    // The half size of the frame (in grid steps). Pins are laid out one grid step in from the frame's corner, so
    // a half of h holds 2h-1 pins on one side.
    let rows = needed[0].max(needed[1]);
    let columns = needed[2].max(needed[3]);
    let half_height = (rows + 2) / 2;
    // The width is taken just wide enough for the left and right names not to collide inside the frame (about 1.1mm per character).
    let longest = |side: PinSide| {
        spec.pins
            .iter()
            .filter(|pin| side_of(pin) == side)
            .map(|pin| pin.name.chars().count())
            .max()
            .unwrap_or(0)
    };
    let text_um = (longest(PinSide::Left) + longest(PinSide::Right)) * 1_100 + 2_540;
    let half_width = ((columns + 2) / 2).max(text_um.div_ceil(5_080)).max(2);

    let mut symbol = Symbol::new(spec.name.clone());
    symbol.reference_prefix = spec.reference_prefix.clone();
    symbol.value = spec.value.clone();
    symbol.datasheet = spec.datasheet.clone();
    symbol.footprint = spec.footprint.clone();

    let (right, top) = (grid(half_width), grid(half_height));
    for (pin, slot) in spec.pins.iter().zip(slots) {
        let along_y = top - grid(slot + 1);
        // The top and bottom sides are centred.
        let side = side_of(pin);
        let start = (2 * half_width - 1).saturating_sub(needed[index_of(side)]) / 2;
        let along_x = grid(start + slot + 1) - right;
        // `at` is the end the wire connects to. The pin extends from there towards the frame.
        let (at, rotation) = match side {
            PinSide::Left => (Point::new(-right - GRID, along_y), Angle::ZERO),
            PinSide::Right => (Point::new(right + GRID, along_y), Angle::DEG_180),
            PinSide::Top => (Point::new(along_x, top + GRID), Angle::DEG_270),
            PinSide::Bottom => (Point::new(along_x, -top - GRID), Angle::DEG_90),
        };
        symbol.pins.push(
            SymbolPin::new(pin.number.clone(), pin.name.clone(), pin.role)
                .in_unit(unit_of(pin))
                .at(at, rotation, GRID),
        );
    }
    symbol
        .pins
        .sort_by(|a, b| natural_order(&a.number, &b.number));
    symbol.graphics = vec![Contour::from_aabb(Aabb::from_corners(
        Point::new(-right, -top),
        Point::new(right, top),
    ))];
    symbol
}

/// The kinds of generic two-terminal parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TwoTerminal {
    Resistor,
    Capacitor,
    Inductor,
    Crystal,
    Led,
    Diode,
    Ferrite,
}

impl TwoTerminal {
    /// The reference designator prefix.
    pub const fn reference_prefix(self) -> &'static str {
        match self {
            TwoTerminal::Resistor => "R",
            TwoTerminal::Capacitor => "C",
            TwoTerminal::Inductor => "L",
            TwoTerminal::Crystal => "Y",
            TwoTerminal::Led | TwoTerminal::Diode => "D",
            TwoTerminal::Ferrite => "FB",
        }
    }
}

/// Makes a line segment from coordinates in thousandths of a millimetre.
fn stroke(from: (i64, i64), to: (i64, i64)) -> Contour {
    let at = |(x, y): (i64, i64)| Point::from_nm(x * 1_000, y * 1_000);
    Contour::from_points([at(from), at(to)])
}

fn boxed(from: (i64, i64), to: (i64, i64)) -> Contour {
    let at = |(x, y): (i64, i64)| Point::from_nm(x * 1_000, y * 1_000);
    Contour::from_aabb(Aabb::from_corners(at(from), at(to)))
}

/// A generic two-terminal symbol. The pins are `1` (left) and `2` (right).
///
/// Resistors and capacitors do not change their drawing from one part number to the next. Authoring them one by one
/// would line up hundreds of copies of the same drawing in the library.
///
/// For diodes and LEDs, **1 is the cathode (K) and 2 is the anode (A)**.
/// That matches KiCad's standard library and the orientation of pin 1 in most footprints.
///
/// The drawing uses line segments and rectangles only. Whether a polyline is closed is not left to the reader.
pub fn two_terminal(kind: TwoTerminal, name: &str) -> Symbol {
    let (first, second) = match kind {
        TwoTerminal::Led | TwoTerminal::Diode => ("K", "A"),
        _ => ("1", "2"),
    };
    let mut symbol = Symbol::new(name);
    symbol.reference_prefix = kind.reference_prefix().to_owned();
    symbol.pins = vec![
        SymbolPin::new("1", first, PinRole::Passive).at(
            Point::new(-(GRID * 2), Nm::ZERO),
            Angle::ZERO,
            GRID,
        ),
        SymbolPin::new("2", second, PinRole::Passive).at(
            Point::new(GRID * 2, Nm::ZERO),
            Angle::DEG_180,
            GRID,
        ),
    ];
    // The pin ends are at x = ±2540. The drawing fits between them.
    let diode = || {
        vec![
            stroke((-2_540, 0), (-1_270, 0)),
            stroke((-1_270, -1_270), (-1_270, 1_270)), // the cathode bar
            stroke((-1_270, 0), (1_270, 1_270)),
            stroke((1_270, 1_270), (1_270, -1_270)),
            stroke((1_270, -1_270), (-1_270, 0)),
            stroke((1_270, 0), (2_540, 0)),
        ]
    };
    symbol.graphics = match kind {
        TwoTerminal::Resistor => vec![boxed((-2_540, -1_016), (2_540, 1_016))],
        TwoTerminal::Capacitor => vec![
            stroke((-2_540, 0), (-508, 0)),
            stroke((-508, -2_032), (-508, 2_032)),
            stroke((508, -2_032), (508, 2_032)),
            stroke((508, 0), (2_540, 0)),
        ],
        TwoTerminal::Inductor => (0..4)
            .flat_map(|hump| {
                let left = -2_540 + 1_270 * hump;
                [
                    stroke((left, 0), (left + 635, 1_016)),
                    stroke((left + 635, 1_016), (left + 1_270, 0)),
                ]
            })
            .collect(),
        TwoTerminal::Crystal => vec![
            stroke((-2_540, 0), (-1_524, 0)),
            stroke((-1_524, -1_270), (-1_524, 1_270)),
            boxed((-762, -1_778), (762, 1_778)),
            stroke((1_524, -1_270), (1_524, 1_270)),
            stroke((1_524, 0), (2_540, 0)),
        ],
        TwoTerminal::Diode => diode(),
        TwoTerminal::Led => {
            let mut lines = diode();
            // The two light arrows.
            for shift in [0, 762] {
                lines.push(stroke((-254 + shift, 1_524), (-1_016 + shift, 2_794)));
                lines.push(stroke((-1_016 + shift, 2_794), (-1_016 + shift, 2_286)));
                lines.push(stroke((-1_016 + shift, 2_794), (-635 + shift, 2_540)));
            }
            lines
        }
        TwoTerminal::Ferrite => vec![
            boxed((-2_540, -1_016), (2_540, 1_016)),
            stroke((-2_032, -1_524), (2_032, 1_524)),
        ],
    };
    symbol
}

/// A generic symbol with a single pin (test pad, antenna feed point, spring contact).
///
/// The pin is `1`. **It gets no function name** — the inference of net roles goes by function names,
/// so a meaningless name would be taken as grounds for a wrong inference.
pub fn single_pin(name: &str) -> Symbol {
    let mut symbol = Symbol::new(name);
    symbol.reference_prefix = "TP".to_owned();
    symbol.pins =
        vec![SymbolPin::new("1", "", PinRole::Passive).at(Point::ORIGIN, Angle::ZERO, GRID)];
    symbol.graphics = vec![boxed((2_540, -762), (4_064, 762))];
    symbol
}
