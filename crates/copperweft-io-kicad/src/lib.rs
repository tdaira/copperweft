//! Reads and writes KiCad footprints and symbols (DESIGN.md, "Crates",
//! `copperweft-io-kicad`).
//!
//! # Why the libraries are not bundled
//!
//! KiCad's official libraries are CC-BY-SA. **Using them in a design is no
//! problem**, but distributing the libraries themselves comes with
//! conditions.
//! So **they are not bundled; the files a person points at are read**.
//!
//! # What is read
//!
//! **Footprints** (`.kicad_mod`): pads (shape, hole, solder-mask and
//! solder-paste expansion), courtyard, silkscreen and the references to 3D
//! models (`(model …)`: the path and its offset, scale and rotation; the
//! model file itself is not opened).
//!
//! **Symbols** (`.kicad_sym`): pins (pad number, function name, electrical
//! type), properties (reference designator prefix, default footprint,
//! datasheet) and graphics.
//! Pins are needed because the function name is the evidence for inferring a
//! net's role, and the electrical type is the foundation of ERC
//! (`copperweft_model::Symbol`).
//!
//! # The writing side
//!
//! [`write_footprint`] and [`write_symbol_library`] are the inverse of the
//! reading side.
//! The only specification is that **read, write, read gives the same value**
//! (so that the part library can stay in KiCad's own format; see the notes in
//! the `write` module).
//!
//! # What could not be read is not silently dropped
//!
//! Whatever is skipped results in **a footprint with a different shape**.
//! Returning that silently means placing the wrong thing on the board as if
//! it were the right one, and nobody notices until they look at the finished
//! board. [`read_footprint`] returns a list of [`Unsupported`] together with
//! what it could read.
//!
//! What cannot be represented: slot drills (`(drill oval …)`),
//! custom shapes split into detached islands, per-pad overrides of the zone
//! connection, and attributes such as `castellated`.
//!
//! # Coordinates are read as decimals
//!
//! This design holds coordinates as integer nanometres and keeps floating
//! point out of the internal representation (determinism depends on it;
//! DESIGN.md, "Units and coordinates"). A KiCad file holds mm as a **decimal
//! string**, so [`Node::length`] reads the string as it is.
//! Only the intermediate points of an arc turned into a polyline, and
//! dimensions written as ratios, go through f64.
//!
//! # Upside down
//!
//! **KiCad's y points down; ours points up.** Forgetting to convert places
//! the component mirrored top to bottom — it shows up as the pad positions
//! being right but pin 1 alone being on the opposite side.

mod board;
pub use board::read_board;
mod sexpr;
mod write;

use std::path::Path;

use copperweft_geom::{Aabb, Contour, Point, Polygon};
use copperweft_i18n::tr;
use copperweft_model::{
    Footprint, GraphicStyle, ModelRef, Pad, PadKind, PadShape, PinRole, Side, Symbol, SymbolFill,
    SymbolPin, SymbolText,
};
use copperweft_units::Nm;

pub use sexpr::{Node, parse};
pub use write::{write_footprint, write_symbol_library};

/// A real number of mm to Nm. **Use it only for intermediate points** — end
/// points are read exactly from the decimal string.
#[allow(
    clippy::cast_possible_truncation,
    reason = "mm → nm. Only for the intermediate points of an arc; this is the one place that rounds"
)]
fn from_mm(value: f64) -> Nm {
    Nm::new((value * 1_000_000.0).round() as i64)
}

/// Multiplies a length by a ratio. Used for **dimensions written as a
/// ratio**, such as the radius of a rounded corner.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a length multiplied by a ratio; this is the one place that rounds"
)]
fn scale(value: Nm, ratio: f64) -> Nm {
    Nm::new((value.to_f64(copperweft_units::Unit::Nm) * ratio).round() as i64)
}

/// The tolerance when turning an arc into a polyline. **The end points are
/// exact; only what lies between is approximated.**
const ARC_TOLERANCE: Nm = copperweft_model::DEFAULT_ARC_TOLERANCE;

/// A KiCad point in our orientation. **y is flipped.**
///
/// Lengths are read exactly from the decimal string ([`Node::length`]).
fn point_of(node: &Node, key: &str) -> Option<Point> {
    let at = node.get(key)?;
    Some(Point::new(at.length(1)?, -at.length(2)?))
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KicadError {
    #[error("cannot be read: {0}")]
    Malformed(String),
    #[error("not a footprint")]
    NotAFootprint,
    #[error("not a symbol library (.kicad_sym)")]
    NotASymbolLibrary,
}

/// Orders pad numbers the way a person expects.
///
/// **In plain string order `10` comes before `2`.** A person follows the
/// order of the pins by eye, so numerals are compared as numbers. A number
/// that is not numeric, such as `GND1`, goes after them in string order.
///
/// The pins [`read_symbol_library`] returns are in this order. **If code
/// that builds a symbol itself also sorts with this**, the order does not
/// change when the symbol is saved and read back.
pub fn natural_order(a: &str, b: &str) -> core::cmp::Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => core::cmp::Ordering::Less,
        (Err(_), Ok(_)) => core::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

/// Something this model could not represent.
///
/// # Why it is not silently dropped
///
/// Whatever is skipped results in **a footprint with a different shape**.
/// Returning that silently means placing the wrong thing on the board as if
/// it were the right one, and nobody notices until they look at the finished
/// board.
/// What can be read is read, and what could not be read is returned by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsupported {
    /// A slot drill. [`PadKind`] can hold only a round hole.
    ///
    /// Approximated as a round hole, either the narrow direction gets cut
    /// away or the wide direction is left with slack.
    /// Both change the manufactured board, so it is reported **without
    /// drilling** a hole.
    SlotDrill { pad: String, size: (Nm, Nm) },
    /// A custom-shaped pad did not come out as one contour (there are
    /// detached islands).
    DisjointCustomPad { pad: String, pieces: usize },
    /// A per-pad override of the zone connection. The model holds it only on
    /// the zone side.
    PadZoneConnection { pad: String, setting: String },
    /// A special attribute (`castellated`, `heatsink` and so on).
    PadAttribute { pad: String, attribute: String },
}

impl core::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Unsupported::SlotDrill { pad, size: (w, h) } => f.write_str(&tr!(
                "Cannot represent the slot drill {width}×{height} of pad {pad}",
                pad = pad,
                width = w,
                height = h
            )),
            Unsupported::DisjointCustomPad { pad, pieces } => f.write_str(&tr!(
                "The custom shape of pad {pad} is split into {pieces} islands",
                pad = pad,
                pieces = pieces
            )),
            Unsupported::PadZoneConnection { pad, setting } => f.write_str(&tr!(
                "Cannot represent the zone connection setting {setting} of pad {pad}",
                pad = pad,
                setting = format!("{setting:?}")
            )),
            Unsupported::PadAttribute { pad, attribute } => f.write_str(&tr!(
                "Cannot represent the attribute {attribute} of pad {pad}",
                pad = pad,
                attribute = format!("{attribute:?}")
            )),
        }
    }
}

/// A footprint that was read, and what could not be represented.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadFootprint {
    pub footprint: Footprint,
    /// If it is not empty, show it to the person.
    pub unsupported: Vec<Unsupported>,
}

/// Turns the contents of a `.kicad_mod` into a footprint.
pub fn read_footprint(text: &str) -> Result<ReadFootprint, KicadError> {
    let root = parse(text).map_err(KicadError::Malformed)?;
    if !root.is("footprint") && !root.is("module") {
        return Err(KicadError::NotAFootprint);
    }
    Ok(footprint_from_node(&root, false))
}

fn zone_connection(
    node: &Node,
    name: &str,
    unsupported: &mut Vec<Unsupported>,
) -> Option<copperweft_model::PadConnection> {
    let entry = node.get("zone_connect")?;
    use copperweft_model::PadConnection;
    match entry.items().get(1).and_then(Node::word) {
        Some("0") => Some(PadConnection::None),
        Some("1") => Some(PadConnection::Thermal),
        Some("2") => Some(PadConnection::Solid),
        _ => {
            unsupported.push(Unsupported::PadZoneConnection {
                pad: name.to_string(),
                setting: entry.to_string(),
            });
            None
        }
    }
}

fn footprint_from_node(root: &Node, two_layers: bool) -> ReadFootprint {
    let name = root
        .items()
        .get(1)
        .and_then(Node::word)
        .unwrap_or("unnamed")
        .to_string();
    let mut footprint = Footprint::new(name);
    let mut unsupported = Vec::new();

    let local_connection = zone_connection(root, "*", &mut unsupported);
    let local_clearance = root
        .get("clearance")
        .and_then(|n| n.length(1))
        .filter(|v| *v >= Nm::ZERO);
    if root.get("clearance").is_some() && local_clearance.is_none() {
        unsupported.push(Unsupported::PadAttribute {
            pad: "*".into(),
            attribute: "invalid footprint clearance".into(),
        });
    }
    for node in root.all("pad") {
        if let Some(mut pad) = read_pad(node, &mut unsupported) {
            if board::removes_layers(node, two_layers) {
                unsupported.push(Unsupported::PadAttribute {
                    pad: pad.name.clone(),
                    attribute: "layer removal".into(),
                });
            }
            pad.zone_connection = pad.zone_connection.or(local_connection);
            pad.clearance = pad.clearance.or(local_clearance);
            footprint.pads.push(pad);
        }
    }
    // The description is a one-line string. It is **where the datasheet
    // source is written**, so it is not dropped.
    footprint.description = root
        .get("descr")
        .and_then(|node| node.items().get(1))
        .and_then(Node::word)
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    footprint.courtyard = courtyard_of(root);
    footprint.silkscreen = drawings_on(root, "SilkS");
    footprint.models = root.all("model").filter_map(read_model).collect();
    ReadFootprint {
        footprint,
        unsupported,
    }
}

/// One `(model "path" (offset (xyz …)) (scale (xyz …)) (rotate (xyz …)))`.
///
/// **The numbers are not flipped.** The pads of a footprint are written with
/// +y down, but these belong to the 3D viewer, whose +y is up — the same as
/// here.
///
/// A model marked `hide` is one KiCad does not draw either, so it is not
/// taken.
fn read_model(node: &Node) -> Option<ModelRef> {
    let path = node.items().get(1).and_then(Node::word)?;
    let hide = node.items().iter().skip(2).any(|item| {
        item.word() == Some("hide")
            || (item.is("hide") && item.items().get(1).and_then(Node::word) != Some("no"))
    });
    if path.is_empty() || hide {
        return None;
    }
    let xyz = |key: &str| {
        let inner = node.get(key)?.get("xyz")?;
        Some([inner.number(1)?, inner.number(2)?, inner.number(3)?])
    };
    let mut model = ModelRef::new(path);
    if let Some(offset) = xyz("offset") {
        model.offset = offset;
    } else if let Some(inches) = xyz("at") {
        // Before KiCad 6 the offset was called `at` and counted in inches.
        model.offset = inches.map(|part| part * 25.4);
    }
    if let Some(scale) = xyz("scale") {
        model.scale = scale;
    }
    if let Some(rotate) = xyz("rotate") {
        model.rotate = rotate;
    }
    Some(model)
}

/// Reads from a file.
pub fn read_footprint_file(path: &Path) -> Result<ReadFootprint, KicadError> {
    let text = std::fs::read_to_string(path)
        .map_err(|why| KicadError::Malformed(format!("{}: {why}", path.display())))?;
    read_footprint(&text)
}

/// Whether this pad has copper.
///
/// # Why it is needed
///
/// To **divide the solder paste print** of a thermal pad, KiCad lays out
/// small squares that are on `F.Paste` only, as pads (`QFN-48-1EP` has 9 of
/// them).
/// Counting them gives 58 where there should be 48+1.
///
/// **Something with no copper is not a pad.** No net connects to it, and it
/// must not take part in shape comparison either.
fn has_copper(node: &Node) -> bool {
    let Some(layers) = node.get("layers") else {
        // No layer given is the old way of writing it. Treat it as copper.
        return true;
    };
    layers
        .items()
        .iter()
        .skip(1)
        .filter_map(Node::word)
        .any(|layer| layer.ends_with(".Cu"))
}

/// Whether there is copper on the bottom side only.
fn is_bottom_only(node: &Node) -> bool {
    let Some(layers) = node.get("layers") else {
        return false;
    };
    let copper: Vec<&str> = layers
        .items()
        .iter()
        .skip(1)
        .filter_map(Node::word)
        .filter(|layer| layer.ends_with(".Cu"))
        .collect();
    !copper.is_empty() && copper.iter().all(|layer| *layer == "B.Cu")
}

fn read_pad(node: &Node, unsupported: &mut Vec<Unsupported>) -> Option<Pad> {
    if !has_copper(node) {
        if let Some(layers) = node.get("layers") {
            for layer in layers
                .items()
                .iter()
                .filter_map(Node::word)
                .filter(|s| s.ends_with(".Mask") || s.ends_with(".Paste"))
            {
                unsupported.push(Unsupported::PadAttribute {
                    pad: node
                        .items()
                        .get(1)
                        .and_then(Node::word)
                        .unwrap_or_default()
                        .into(),
                    attribute: format!("standalone {layer} aperture omitted"),
                });
            }
        }
        return None;
    }
    let name = node.items().get(1).and_then(Node::word)?.to_string();
    let kind = node.items().get(2).and_then(Node::word)?;
    let shape = node.items().get(3).and_then(Node::word)?;
    let at = point_of(node, "at")?;
    let size = node.get("size")?;
    let (width, height) = (size.length(1)?, size.length(2)?);

    let form = match shape {
        "circle" => PadShape::Circle { diameter: width },
        "oval" => PadShape::Oval { width, height },
        "roundrect" => {
            // The corner rounding is given as a ratio to the shorter side.
            // **It is a ratio, so f64 is fine.**
            let ratio = node
                .get("roundrect_rratio")
                .and_then(|node| node.number(1))
                .unwrap_or(0.25);
            PadShape::RoundRect {
                width,
                height,
                radius: scale(width.min(height), ratio),
            }
        }
        // For a custom shape, build the real contour. **Do not substitute a
        // rectangle** — a divided thermal pad or an antenna feed would turn
        // into something else.
        "custom" => custom_shape(node, &name, width, height, unsupported),
        _ => PadShape::Rect { width, height },
    };

    let mut pad = match kind {
        "thru_hole" | "np_thru_hole" => {
            let drill = node.get("drill");
            // `(drill oval w h)` is a slot drill. Approximating it as a round hole changes the manufactured board.
            if let Some(drill) = drill
                && drill.items().get(1).and_then(Node::word) == Some("oval")
            {
                if let (Some(w), Some(h)) = (drill.length(2), drill.length(3)) {
                    unsupported.push(Unsupported::SlotDrill {
                        pad: name.clone(),
                        size: (w, h),
                    });
                }
                // Place it as copper with no hole. **Do not make up a diameter.**
                Pad::smd(name.clone(), form, at)
            } else {
                match drill.and_then(|node| node.length(1)) {
                    // **A hole with no plating does not connect.** Reading a
                    // mounting hole or a locating hole as a through-hole
                    // would turn it into copper that connects nets.
                    Some(drill) if kind == "np_thru_hole" => Pad {
                        kind: PadKind::NonPlated { drill },
                        ..Pad::smd(name.clone(), form, at)
                    },
                    Some(drill) => Pad::through_hole(name.clone(), form, at, drill),
                    // A through-hole with no diameter written cannot be read.
                    None => Pad::smd(name.clone(), form, at),
                }
            }
        }
        _ => Pad::smd(name.clone(), form, at),
    };

    // A surface-mount pad with copper on the bottom side only. **Read as
    // top, the bottom copper would land on top of the top copper for a
    // component that puts the same pin on both sides, such as pads that
    // clamp the board edge.**
    if matches!(pad.kind, PadKind::Smd) && is_bottom_only(node) {
        pad.side = Side::Bottom;
    }

    if let Some(layers) = node.get("layers") {
        let has = |suffix: &str| {
            layers
                .items()
                .iter()
                .filter_map(Node::word)
                .any(|n| n.ends_with(suffix))
        };
        pad.no_mask = !has(".Mask");
        pad.no_paste = matches!(pad.kind, PadKind::Smd) && !has(".Paste");
    }

    // The solder-mask and solder-paste expansion. **The model has a place
    // for them.** Dropping them produces a board whose openings differ from
    // the design.
    pad.mask_expansion = node
        .get("solder_mask_margin")
        .and_then(|node| node.length(1));
    pad.paste_expansion = node
        .get("solder_paste_margin")
        .and_then(|node| node.length(1));

    // KiCad PAD::ShapePos rotates this offset before adding the pad
    // position. The hole stays at the unshifted anchor.
    if let Some(drill) = node.get("drill") {
        if drill.get("offset").is_some() {
            pad.shape_offset = point_of(drill, "offset");
            if pad.shape_offset.is_none() {
                unsupported.push(Unsupported::PadAttribute {
                    pad: name.clone(),
                    attribute: "invalid copper offset".into(),
                });
            }
        }
        if matches!(kind, "smd" | "connect")
            && (pad.shape_offset.is_none() || drill.items().iter().skip(1).any(|n| !n.is("offset")))
        {
            unsupported.push(Unsupported::PadAttribute {
                pad: name.clone(),
                attribute: "unexpected SMD drill".into(),
            });
        }
    }
    if let Some(entry) = node.get("clearance") {
        pad.clearance = entry.length(1).filter(|v| *v >= Nm::ZERO);
        if pad.clearance.is_none() {
            unsupported.push(Unsupported::PadAttribute {
                pad: name.clone(),
                attribute: "invalid clearance".into(),
            });
        }
    }
    pad.zone_connection = zone_connection(node, &name, unsupported);
    // Report what cannot be represented.
    for key in [
        "thermal_width",
        "thermal_gap",
        "thermal_bridge_width",
        "thermal_bridge_angle",
    ] {
        if let Some(found) = node.get(key) {
            unsupported.push(Unsupported::PadZoneConnection {
                pad: name.clone(),
                setting: format!("{key} {}", found.number(1).unwrap_or_default()),
            });
        }
    }
    for attribute in node
        .all("property")
        .filter_map(|node| node.items().get(1).and_then(Node::word))
    {
        unsupported.push(Unsupported::PadAttribute {
            pad: name.clone(),
            attribute: attribute.to_owned(),
        });
    }

    // KiCad's RotatePoint maps (1,0) to (cos a,-sin a). Flipping Y
    // already gives our positive counterclockwise angle.
    // Angles are held in thousandths of a degree, so it is reduced to that
    // before being passed on.
    if let Some(angle) = node.get("at").and_then(|at| at.number(3))
        && angle != 0.0
    {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "degrees → millidegrees; the only place that rounds"
        )]
        let mdeg = (angle * 1_000.0).round() as i32;
        pad = pad.with_rotation(copperweft_units::Angle::from_mdeg(mdeg));
    }
    Some(pad)
}

/// The real contour of a custom-shaped pad.
///
/// A KiCad custom pad is the **union** of "the base shape (`size` and
/// `anchor`)" and "the added shapes (`primitives`)".
/// The boolean union of `copperweft-geom` merges them into one.
///
/// If it splits into detached islands, one [`Contour`] cannot represent it.
/// **The largest island is taken and the split is reported** — taking a
/// smaller one would lose copper, and using the bounding rectangle would
/// raise false DRC violations.
fn custom_shape(
    node: &Node,
    name: &str,
    width: Nm,
    height: Nm,
    unsupported: &mut Vec<Unsupported>,
) -> PadShape {
    let anchor = match node
        .get("options")
        .and_then(|options| options.get("anchor"))
        .and_then(|anchor| anchor.items().get(1))
        .and_then(Node::word)
    {
        Some("circle") => PadShape::Circle { diameter: width },
        _ => PadShape::Rect { width, height },
    };
    let mut pieces: Vec<Polygon> = vec![Polygon::new(anchor.outline(ARC_TOLERANCE))];
    if let Some(primitives) = node.get("primitives") {
        pieces.extend(primitive_polygons(primitives));
    }

    let merged = copperweft_geom::union_all(&pieces);
    let mut ordered = merged;
    // Largest area first. The largest island is the body.
    ordered.sort_by_key(|poly| core::cmp::Reverse(poly.area_2x()));
    if ordered.is_empty() {
        return anchor;
    }
    if ordered.len() > 1 {
        unsupported.push(Unsupported::DisjointCustomPad {
            pad: name.to_owned(),
            pieces: ordered.len(),
        });
    }
    let largest = ordered.swap_remove(0);
    // If exactly one polygon was added and taking the union does not change
    // the area, **that polygon is the whole shape** (the base fits inside
    // it).
    // The result of a union has a different start point and direction, so
    // the sequence as written is taken instead — otherwise every write and
    // read would give a different representation of the same shape.
    let outline = match lone_filled_polygon(node) {
        Some(drawn)
            if largest.holes().is_empty()
                && Polygon::new(drawn.clone()).area_2x() == largest.area_2x() =>
        {
            drawn
        }
        _ => largest.outer().clone(),
    };
    PadShape::Custom { outline }
}

/// If the added shapes are just "one filled polygon", its contour.
fn lone_filled_polygon(node: &Node) -> Option<Contour> {
    let primitives = node.get("primitives")?;
    let mut drawings = primitives.items().iter().filter(|item| {
        ["gr_poly", "gr_line", "gr_rect", "gr_circle", "gr_arc"]
            .iter()
            .any(|name| item.is(name))
    });
    let only = drawings.next()?;
    if drawings.next().is_some() || !only.is("gr_poly") {
        return None;
    }
    let width = only.get("width").and_then(|width| width.length(1));
    if width.is_some_and(|width| width != Nm::ZERO) {
        return None;
    }
    let points: Vec<Point> = only
        .get("pts")?
        .all("xy")
        .filter_map(|xy| Some(Point::new(xy.length(1)?, -xy.length(2)?)))
        .collect();
    (points.len() >= 3).then(|| Contour::from_points(points))
}

/// Turns the contents of `(primitives …)` into polygons.
fn primitive_polygons(primitives: &Node) -> Vec<Polygon> {
    let mut out = Vec::new();
    let stroke = |node: &Node| -> Nm {
        node.get("width")
            .and_then(|w| w.length(1))
            .unwrap_or(Nm::ZERO)
    };

    for node in primitives.items() {
        let points: Vec<Point> = match node {
            _ if node.is("gr_poly") => node
                .get("pts")
                .map(|pts| {
                    pts.all("xy")
                        .filter_map(|xy| Some(Point::new(xy.length(1)?, -xy.length(2)?)))
                        .collect()
                })
                .unwrap_or_default(),
            _ if node.is("gr_line") => match (point_of(node, "start"), point_of(node, "end")) {
                (Some(a), Some(b)) => vec![a, b],
                _ => Vec::new(),
            },
            _ if node.is("gr_rect") => match (point_of(node, "start"), point_of(node, "end")) {
                (Some(a), Some(b)) => Contour::from_aabb(Aabb::from_corners(a, b))
                    .points()
                    .to_vec(),
                _ => Vec::new(),
            },
            _ if node.is("gr_circle") => match (point_of(node, "center"), point_of(node, "end")) {
                (Some(center), Some(edge)) => {
                    copperweft_model::circle_contour(center, center.distance(edge), ARC_TOLERANCE)
                        .points()
                        .to_vec()
                }
                _ => Vec::new(),
            },
            _ if node.is("gr_arc") => arc_points(node),
            _ => Vec::new(),
        };
        if points.len() < 2 {
            continue;
        }
        let width = stroke(node);
        if points.len() >= 3 && width == Nm::ZERO {
            // A filled shape
            out.push(Polygon::new(Contour::from_points(points)));
        } else {
            // A line is inflated by its width
            out.extend(copperweft_geom::stroke_open(
                &points,
                width.max(Nm::new(1_000)),
                copperweft_geom::CapStyle::Round,
            ));
        }
    }
    out
}

/// Turns an arc given by 3 points into a polyline.
///
/// KiCad holds an arc as the 3 points `start` / `mid` / `end`.
///
/// **The end points are kept exactly, and only the points between are
/// approximated within the tolerance** (the same approach as
/// `copperweft_model::circle_contour`).
/// If the 3 points are in a straight line it is not an arc, so they are
/// returned as line segments as they are.
///
/// # Why the calculation is in mm
///
/// The centre of the circumscribed circle comes from a formula that contains
/// the squares of the coordinates of the 3 points. Calculated in f64 while
/// still in nanometres, that reaches the order of 10^18 and **exceeds the
/// significant digits of f64 (about 9×10^15)**.
/// Reduced to mm it is around 10^3, so no digits are lost.
fn arc_points(node: &Node) -> Vec<Point> {
    let (Some(start), Some(mid), Some(end)) = (
        point_of(node, "start"),
        point_of(node, "mid"),
        point_of(node, "end"),
    ) else {
        return Vec::new();
    };
    arc_through(start, mid, end)
}

/// Turns the arc through 3 points into a polyline. It does not depend on the
/// orientation of the coordinate system.
fn arc_through(start: Point, mid: Point, end: Point) -> Vec<Point> {
    let mm = |at: Point| -> (f64, f64) {
        (
            at.x.to_f64(copperweft_units::Unit::Mm),
            at.y.to_f64(copperweft_units::Unit::Mm),
        )
    };
    let ((ax, ay), (bx, by), (cx, cy)) = (mm(start), mm(mid), mm(end));

    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-9 {
        return vec![start, mid, end]; // a straight line
    }
    let (sa, sb, sc) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    let ux = (sa * (by - cy) + sb * (cy - ay) + sc * (ay - by)) / d;
    let uy = (sa * (cx - bx) + sb * (ax - cx) + sc * (bx - ax)) / d;
    let radius = (ax - ux).hypot(ay - uy);
    if radius <= 0.0 {
        return vec![start, end];
    }

    let angle = |x: f64, y: f64| -> f64 { (y - uy).atan2(x - ux) };
    let (t0, t1, t2) = (angle(ax, ay), angle(bx, by), angle(cx, cy));
    // Which way round start → end goes is decided by which side mid falls on.
    let normalize = |mut d: f64| -> f64 {
        while d < 0.0 {
            d += core::f64::consts::TAU;
        }
        d
    };
    let ccw = normalize(t1 - t0) <= normalize(t2 - t0);
    let sweep = if ccw {
        normalize(t2 - t0)
    } else {
        -normalize(t0 - t2)
    };

    // The step at which the deviation at the middle of the chord (the sagitta) is within the tolerance.
    let tolerance = ARC_TOLERANCE.to_f64(copperweft_units::Unit::Mm);
    let step = if tolerance >= radius {
        core::f64::consts::FRAC_PI_2
    } else {
        2.0 * (1.0 - tolerance / radius).clamp(-1.0, 1.0).acos()
    };
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a segment count; the step is positive, and it is capped by the upper limit"
    )]
    let segments = ((sweep.abs() / step.max(1e-6)).ceil() as u32).clamp(1, 256);

    let mut out = Vec::with_capacity(segments as usize + 1);
    out.push(start); // the end point is exact
    for i in 1..segments {
        #[allow(
            clippy::cast_precision_loss,
            reason = "the segment count is at most 256"
        )]
        let t = t0 + sweep * f64::from(i) / f64::from(segments);
        out.push(Point::new(
            from_mm(ux + radius * t.cos()),
            from_mm(uy + radius * t.sin()),
        ));
    }
    out.push(end); // the end point is exact
    out
}

/// Returns the graphics drawn on the given layer as they are, as a sequence
/// of contours.
///
/// # Why they are not reduced to a bounding rectangle
///
/// For silkscreen, **the actual drawing** carries the meaning. Flattening a
/// polarity mark or a pin 1 marker into its bounding rectangle would make
/// the print a different thing.
/// That is why [`Footprint::silkscreen`] is a `Vec<Contour>`.
fn drawings_on(root: &Node, layer: &str) -> Vec<Contour> {
    let mut out = Vec::new();
    for node in root.items() {
        if !on_layer(node, layer) {
            continue;
        }
        let points = element_points(node);
        if points.len() >= 2 {
            out.push(Contour::from_points(points));
        }
    }
    out
}

/// The courtyard is used only for collision checks, so **its bounding
/// rectangle is enough**.
///
/// Arcs and circles are counted, though. **Without them the box comes out
/// smaller than it really is** — with a round-cornered courtyard,
/// auto-placement would decide that components may overlap.
fn courtyard_of(root: &Node) -> Option<Contour> {
    let mut bounds = Aabb::EMPTY;
    for node in root.items() {
        if !on_layer(node, "CrtYd") {
            continue;
        }
        for at in element_points(node) {
            bounds = bounds.extended(at);
        }
    }
    (bounds != Aabb::EMPTY).then(|| Contour::from_aabb(bounds))
}

fn on_layer(node: &Node, layer: &str) -> bool {
    const DRAWINGS: [&str; 5] = ["fp_line", "fp_rect", "fp_poly", "fp_circle", "fp_arc"];
    if !DRAWINGS.iter().any(|name| node.is(name)) {
        return false;
    }
    node.get("layer")
        .and_then(|node| node.items().get(1))
        .and_then(Node::word)
        .is_some_and(|name| name.ends_with(layer))
}

/// Turns one graphic element into a sequence of points.
fn element_points(node: &Node) -> Vec<Point> {
    if node.is("fp_arc") {
        return arc_points(node);
    }
    if node.is("fp_circle") {
        if let (Some(center), Some(edge)) = (point_of(node, "center"), point_of(node, "end")) {
            return copperweft_model::circle_contour(center, center.distance(edge), ARC_TOLERANCE)
                .points()
                .to_vec();
        }
        return Vec::new();
    }
    if node.is("fp_rect") {
        if let (Some(a), Some(b)) = (point_of(node, "start"), point_of(node, "end")) {
            return Contour::from_aabb(Aabb::from_corners(a, b))
                .points()
                .to_vec();
        }
        return Vec::new();
    }
    if node.is("fp_poly") {
        return node
            .get("pts")
            .map(|pts| {
                pts.all("xy")
                    .filter_map(|xy| Some(Point::new(xy.length(1)?, -xy.length(2)?)))
                    .collect()
            })
            .unwrap_or_default();
    }
    // fp_line
    match (point_of(node, "start"), point_of(node, "end")) {
        (Some(a), Some(b)) => vec![a, b],
        _ => Vec::new(),
    }
}

// ── Symbols (`.kicad_sym`) ──────────────────────

/// In symbol coordinates **up is positive**. The opposite of footprints.
///
/// # Why they are opposite
///
/// KiCad holds footprints (`.kicad_mod`) with y pointing down and symbols
/// (`.kicad_sym`) with y pointing up: a `Reference` drawn above `Value`
/// has the larger y.
///
/// **Treating them the same flips the graphics upside down.** That is why
/// this is separate from [`point_of`] on the footprint side.
fn symbol_point(node: &Node, key: &str) -> Option<Point> {
    let at = node.get(key)?;
    Some(Point::new(at.length(1)?, at.length(2)?))
}

/// The value of `(property "name" "value" …)`.
fn property(symbol: &Node, name: &str) -> Option<String> {
    symbol
        .all("property")
        .find(|node| node.items().get(1).and_then(Node::word) == Some(name))
        .and_then(|node| node.items().get(2))
        .and_then(Node::word)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
}

/// Takes the unit number from `NAME_<unit>_<style>`.
///
/// `0` means "common to every unit". If it cannot be read it is taken as 1 —
/// throwing a pin away because its number cannot be read would make the
/// part's pins disappear.
fn unit_of(inner: &Node, outer_name: &str) -> u32 {
    inner
        .items()
        .get(1)
        .and_then(Node::word)
        .and_then(|name| name.strip_prefix(outer_name))
        .and_then(|rest| rest.strip_prefix('_'))
        .and_then(|rest| rest.split('_').next())
        .and_then(|digits| digits.parse().ok())
        .unwrap_or(1)
}

/// Turns the contents of a `.kicad_sym` into a sequence of symbols.
///
/// One file holds several symbols (for KiCad, one file = one library).
pub fn read_symbol_library(text: &str) -> Result<Vec<Symbol>, KicadError> {
    let root = parse(text).map_err(KicadError::Malformed)?;
    if !root.is("kicad_symbol_lib") {
        return Err(KicadError::NotASymbolLibrary);
    }
    Ok(root.all("symbol").map(read_symbol).collect())
}

/// Reads from a file.
pub fn read_symbol_file(path: &Path) -> Result<Vec<Symbol>, KicadError> {
    let text = std::fs::read_to_string(path)
        .map_err(|why| KicadError::Malformed(format!("{}: {why}", path.display())))?;
    read_symbol_library(&text)
}

fn read_symbol(node: &Node) -> Symbol {
    let name = node
        .items()
        .get(1)
        .and_then(Node::word)
        .unwrap_or("unnamed")
        .to_owned();

    let mut symbol = Symbol {
        reference_prefix: property(node, "Reference").unwrap_or_default(),
        value: property(node, "Value"),
        datasheet: property(node, "Datasheet"),
        footprint: property(node, "Footprint"),
        footprint_filters: property(node, "ki_fp_filters")
            .map(|list| list.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default(),
        hide_pin_names: hidden(node, "pin_names"),
        hide_pin_numbers: hidden(node, "pin_numbers"),
        ..Symbol::new(name.clone())
    };

    // Pins and graphics are inside the inner `NAME_<unit>_<style>`.
    let mut styles = Vec::new();
    for inner in node.all("symbol") {
        let unit = unit_of(inner, &name);
        for pin in inner.all("pin") {
            if let Some(read) = read_pin(pin, unit) {
                symbol.pins.push(read);
            }
        }
        for (contour, style) in symbol_graphics(inner) {
            symbol.graphics.push(contour);
            styles.push(style);
        }
        symbol.texts.extend(symbol_texts(inner));
    }
    // If all of them are the default, none are kept. **That gives the same value as a symbol with no drawing styles**
    if styles.iter().any(|style| *style != GraphicStyle::default()) {
        symbol.styles = styles;
    }
    // Pins go in pad-number order. **If the order changed from run to run, diffs would be unreadable.**
    symbol
        .pins
        .sort_by(|a, b| natural_order(&a.number, &b.number));
    symbol
}

/// Whether it is `(pin_names … hide)` (the old way of writing it) or
/// `(pin_names … (hide yes))`.
fn hidden(symbol: &Node, key: &str) -> bool {
    symbol.get(key).is_some_and(says_hide)
}

/// Whether `hide` (the old way of writing it) or `(hide yes)` is directly below.
fn says_hide(node: &Node) -> bool {
    node.items().iter().skip(1).any(|item| {
        item.word() == Some("hide")
            || (item.is("hide") && item.items().get(1).and_then(Node::word) != Some("no"))
    })
}

fn read_pin(node: &Node, unit: u32) -> Option<SymbolPin> {
    // `(pin power_in line (at …) (name "VDD" …) (number "1" …))`
    let role = node
        .items()
        .get(1)
        .and_then(Node::word)
        .and_then(PinRole::parse)
        .unwrap_or_default();
    let name = node
        .get("name")
        .and_then(|node| node.items().get(1))
        .and_then(Node::word)
        // KiCad writes a pin with no name as `~`. **Do not carry it in as a
        // character** — with `~` in the function-name field, role inference
        // would rest on a meaningless name.
        .filter(|name| *name != "~")
        .unwrap_or_default()
        .to_owned();
    let number = node
        .get("number")
        .and_then(|node| node.items().get(1))
        .and_then(Node::word)?
        .to_owned();
    // The geometry of a pin. **`at` is the end a wire connects to**; the
    // point `length` away from it in the direction `rotation` touches the
    // body.
    let at = symbol_point(node, "at").unwrap_or(Point::ORIGIN);
    let rotation = node.get("at").and_then(|at| at.number(3)).map_or(
        copperweft_units::Angle::ZERO,
        |degrees| {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "degrees → millidegrees; the only place that rounds"
            )]
            copperweft_units::Angle::from_mdeg((degrees * 1_000.0).round() as i32)
        },
    );
    let length = node
        .get("length")
        .and_then(|node| node.length(1))
        .unwrap_or(Nm::ZERO);
    Some(SymbolPin {
        number,
        name,
        role,
        unit,
        at,
        rotation,
        length,
        hidden: says_hide(node),
    })
}

/// The graphics drawn on the schematic, and how they are drawn (width, fill,
/// whether closed).
fn symbol_graphics(inner: &Node) -> Vec<(Contour, GraphicStyle)> {
    let mut out = Vec::new();
    for node in inner.items() {
        let listed = |node: &Node| -> Vec<Point> {
            node.get("pts")
                .map(|pts| {
                    pts.all("xy")
                        .filter_map(|xy| Some(Point::new(xy.length(1)?, xy.length(2)?)))
                        .collect()
                })
                .unwrap_or_default()
        };
        // (points, whether left open)
        let (points, open): (Vec<Point>, bool) = if node.is("polyline") {
            let points = listed(node);
            // If it comes back to the start point it is a closed shape. Otherwise an open line.
            // A 2-point line is the same drawing when closed, so it is left at the default (closed)
            let open = points.len() >= 3 && points.first() != points.last();
            (points, open)
        } else if node.is("rectangle") {
            match (symbol_point(node, "start"), symbol_point(node, "end")) {
                (Some(a), Some(b)) => (
                    Contour::from_aabb(Aabb::from_corners(a, b))
                        .points()
                        .to_vec(),
                    false,
                ),
                _ => (Vec::new(), false),
            }
        } else if node.is("circle") {
            match (
                symbol_point(node, "center"),
                node.get("radius").and_then(|node| node.length(1)),
            ) {
                (Some(center), Some(radius)) => (
                    copperweft_model::circle_contour(center, radius, ARC_TOLERANCE)
                        .points()
                        .to_vec(),
                    false,
                ),
                _ => (Vec::new(), false),
            }
        } else if node.is("arc") {
            (symbol_arc_points(node), true)
        } else if node.is("bezier") {
            (bezier_points(&listed(node)), true)
        } else {
            (Vec::new(), false)
        };
        if points.len() >= 2 {
            let fill = match node
                .get("fill")
                .and_then(|fill| fill.get("type"))
                .and_then(|kind| kind.items().get(1))
                .and_then(Node::word)
            {
                Some("outline") => SymbolFill::Outline,
                // A fill with a colour given is treated as a fill in the background colour (no colour is kept)
                Some("background" | "color") => SymbolFill::Background,
                _ => SymbolFill::None,
            };
            let width = node
                .get("stroke")
                .and_then(|stroke| stroke.get("width"))
                .and_then(|width| width.length(1))
                .unwrap_or(Nm::ZERO);
            out.push((
                Contour::from_points(points),
                GraphicStyle { open, width, fill },
            ));
        }
    }
    out
}

/// Turns a cubic Bézier (4 control points) into a polyline. If there are not
/// 4 points they are returned as they are.
fn bezier_points(control: &[Point]) -> Vec<Point> {
    const STEPS: u32 = 16;
    let [p0, p1, p2, p3] = control else {
        return control.to_vec();
    };
    let nm = |at: &Point| {
        (
            at.x.to_f64(copperweft_units::Unit::Nm),
            at.y.to_f64(copperweft_units::Unit::Nm),
        )
    };
    let ((x0, y0), (x1, y1), (x2, y2), (x3, y3)) = (nm(p0), nm(p1), nm(p2), nm(p3));
    (0..=STEPS)
        .map(|step| {
            // The ends are the control points themselves. **If rounding moved an end, it would look detached from the neighbouring line**
            if step == 0 {
                return *p0;
            }
            if step == STEPS {
                return *p3;
            }
            let t = f64::from(step) / f64::from(STEPS);
            let u = 1.0 - t;
            let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let x = weights[0] * x0 + weights[1] * x1 + weights[2] * x2 + weights[3] * x3;
            let y = weights[0] * y0 + weights[1] * y1 + weights[2] * y2 + weights[3] * y3;
            #[allow(
                clippy::cast_possible_truncation,
                reason = "an intermediate point of a curve; the only place that rounds"
            )]
            Point::new(Nm::new(x.round() as i64), Nm::new(y.round() as i64))
        })
        .collect()
}

/// The text inside a symbol. Hidden text is not read.
fn symbol_texts(inner: &Node) -> Vec<SymbolText> {
    inner
        .all("text")
        .filter_map(|node| {
            let text = node.items().get(1).and_then(Node::word)?.to_owned();
            let effects = node.get("effects");
            if text.is_empty() || effects.is_some_and(says_hide) {
                return None;
            }
            Some(SymbolText {
                text,
                at: symbol_point(node, "at")?,
                size: effects
                    .and_then(|effects| effects.get("font"))
                    .and_then(|font| font.get("size"))
                    .and_then(|size| size.length(1))
                    .unwrap_or(Nm::new(1_270_000)),
            })
        })
        .collect()
}

/// An arc of a symbol. The same calculation as [`arc_points`], without
/// flipping y.
fn symbol_arc_points(node: &Node) -> Vec<Point> {
    let (Some(start), Some(mid), Some(end)) = (
        symbol_point(node, "start"),
        symbol_point(node, "mid"),
        symbol_point(node, "end"),
    ) else {
        return Vec::new();
    };
    arc_through(start, mid, end)
}

/// How deep [`symbols_under`] looks below the directory it is given. A
/// downloaded part usually sits a few directories down in its archive.
const DEPTH: usize = 4;

/// Reads every `.kicad_sym` under `root` and collects the symbols in them,
/// in the order of the file paths.
///
/// **A file that cannot be read is skipped silently.** A directory of
/// downloads holds files of other versions and unrelated things, and one
/// unreadable file must not make the rest unusable.
pub fn symbols_under(root: &Path) -> Vec<Symbol> {
    let mut out = Vec::new();
    collect_symbol_files(root, DEPTH, &mut out);
    out
}

fn collect_symbol_files(root: &Path, depth: usize, out: &mut Vec<Symbol>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort(); // determinism: the result must not depend on the order the directory is listed in
    for path in paths {
        if path.is_dir() {
            collect_symbol_files(&path, depth - 1, out);
        } else if path.extension().and_then(|name| name.to_str()) == Some("kicad_sym")
            && let Ok(symbols) = read_symbol_file(&path)
        {
            out.extend(symbols);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads while checking that nothing was unsupported.
    fn read(text: &str) -> Footprint {
        let read = read_footprint(text).expect("cannot be read");
        assert!(
            read.unsupported.is_empty(),
            "something is unsupported: {:?}",
            read.unsupported
        );
        read.footprint
    }

    fn mmv(text: &str) -> Nm {
        copperweft_units::mm(text).expect("literal")
    }

    const CHIP: &str = r#"
(footprint "C_0603_1608Metric"
  (layer "F.Cu")
  (pad "1" smd roundrect (at -0.775 0) (size 0.9 0.95) (layers "F.Cu" "F.Paste" "F.Mask")
    (roundrect_rratio 0.25))
  (pad "2" smd roundrect (at 0.775 0) (size 0.9 0.95) (layers "F.Cu" "F.Paste" "F.Mask")
    (roundrect_rratio 0.25))
  (fp_line (start -1.48 -0.73) (end 1.48 -0.73) (layer "F.CrtYd"))
  (fp_line (start 1.48 0.73) (end -1.48 0.73) (layer "F.CrtYd"))
  (fp_line (start -0.8 -0.4) (end 0.8 -0.4) (layer "F.SilkS"))
)
"#;

    #[test]
    fn a_chip_footprint_reads() {
        let footprint = read(CHIP);
        assert_eq!(footprint.name, "C_0603_1608Metric");
        assert_eq!(footprint.pads.len(), 2);
        assert_eq!(footprint.pads[0].name, "1");
    }

    /// **Upside down.** Forgetting to convert mirrors the component.
    #[test]
    fn the_y_axis_is_flipped() {
        let text = r#"(footprint "T" (pad "1" smd rect (at 1 2) (size 1 1) (layers "F.Cu")))"#;
        let footprint = read(text);
        assert_eq!(footprint.pads[0].at.y, mmv("-2"), "y is not flipped");
        assert_eq!(footprint.pads[0].at.x, mmv("1"));
    }

    #[test]
    fn a_round_rect_keeps_its_corner() {
        let footprint = read(CHIP);
        match footprint.pads[0].shape {
            PadShape::RoundRect { radius, .. } => {
                // shorter side 0.9 × 0.25
                assert_eq!(radius, mmv("0.225"));
            }
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_through_hole_keeps_its_drill() {
        let text = r#"(footprint "T"
          (pad "1" thru_hole circle (at 0 0) (size 1.7 1.7) (drill 1.0) (layers "*.Cu")))"#;
        let footprint = read(text);
        assert!(matches!(
            footprint.pads[0].kind,
            copperweft_model::PadKind::ThroughHole { drill, .. } if drill == mmv("1")
        ));
    }

    /// **A courtyard is always needed.** Without one, auto-placement overlaps
    /// components.
    #[test]
    fn the_courtyard_is_read() {
        let footprint = read(CHIP);
        let courtyard = footprint.courtyard.expect("no courtyard");
        let area = courtyard.aabb();
        assert_eq!(area.width(), mmv("2.96"));
        assert_eq!(area.height(), mmv("1.46"));
    }

    #[test]
    fn silkscreen_is_read() {
        let footprint = read(CHIP);
        assert!(!footprint.silkscreen.is_empty());
    }

    /// The 3D model is a reference: the path as written, and where it sits.
    /// **Its numbers are the 3D viewer's, so y is not flipped.**
    #[test]
    fn the_model_reference_is_read() {
        let footprint = read(
            r#"(footprint "C" (layer "F.Cu")
              (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
              (model "${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step"
                (offset (xyz 0.1 0.2 0.3)) (scale (xyz 1 1 2)) (rotate (xyz 0 0 -90)))
              (model "second.wrl" (at (xyz 0.1 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
              (model "not shown.step" (hide yes) (offset (xyz 0 0 0)))
              (model "old way.step" hide (offset (xyz 0 0 0))))"#,
        );
        assert_eq!(footprint.models.len(), 2, "a hidden model is not taken");
        let first = &footprint.models[0];
        assert_eq!(
            first.path,
            "${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step"
        );
        assert_eq!(first.offset, [0.1, 0.2, 0.3]);
        assert_eq!(first.scale, [1.0, 1.0, 2.0]);
        assert_eq!(first.rotate, [0.0, 0.0, -90.0]);
        // Before KiCad 6: `at`, in inches.
        let second = &footprint.models[1];
        assert!((second.offset[0] - 2.54).abs() < 1e-12);
        assert_eq!(second.scale, [1.0; 3]);
    }

    #[test]
    fn a_footprint_without_a_model_has_none() {
        let footprint = read(
            r#"(footprint "C" (layer "F.Cu")
              (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu")))"#,
        );
        assert!(footprint.models.is_empty());
    }

    #[test]
    fn a_non_footprint_is_refused() {
        assert_eq!(
            read_footprint("(kicad_pcb (version 1))"),
            Err(KicadError::NotAFootprint)
        );
    }

    #[test]
    fn a_broken_file_is_refused() {
        assert!(matches!(
            read_footprint("(footprint \"T\""),
            Err(KicadError::Malformed(_))
        ));
    }

    // ── Fidelity of import ────────────────────────

    /// A footprint with arcs, a custom shape, a slot drill and opening
    /// settings in its coordinates.
    const RICH: &str = r#"
(footprint "RICH"
  (layer "F.Cu")
  (pad "1" smd rect (at -1.48844 0.573829) (size 0.5 0.5) (layers "F.Cu")
    (solder_mask_margin 0.05) (solder_paste_margin -0.02))
  (pad "2" smd custom (at 2 0) (size 0.4 0.4) (layers "F.Cu")
    (options (clearance outline) (anchor rect))
    (primitives
      (gr_poly (pts (xy 0 -0.6) (xy 1.2 -0.6) (xy 1.2 0.6) (xy 0 0.6)) (width 0))))
  (pad "3" thru_hole oval (at 5 0) (size 2 1) (drill oval 1.6 0.8) (layers "*.Cu"))
  (fp_arc (start -1.48844 -0.426171) (mid -1.5835 -0.5) (end -1.48844 -0.573829)
    (layer "F.SilkS") (width 0.1524))
  (fp_arc (start 1 -1) (mid 0 -2) (end -1 -1) (layer "F.CrtYd") (width 0.05))
  (fp_line (start -1 -1) (end 1 -1) (layer "F.CrtYd"))
)
"#;

    /// ★ Coordinates come in as decimals. **Going through f64 would leave
    /// room for digits to be lost.**
    #[test]
    fn coordinates_land_exactly_on_the_nanometre() {
        let read = read_footprint(RICH).expect("cannot be read");
        let pad = &read.footprint.pads[0];
        assert_eq!(pad.at.x, Nm::new(-1_488_440));
        // y is flipped
        assert_eq!(pad.at.y, Nm::new(-573_829));
    }

    /// ★ The solder-mask and solder-paste expansion come in. Dropping them
    /// changes the openings.
    #[test]
    fn separate_apertures_are_reported() {
        let read = read_footprint(
            r#"(footprint "EP" (pad "" smd rect (at 0 0) (size 1 1) (layers "F.Paste" "F.Mask")))"#,
        )
        .unwrap();
        assert_eq!(read.unsupported.len(), 2);
    }

    #[test]
    fn the_mask_and_paste_margins_are_read() {
        let read = read_footprint(RICH).expect("cannot be read");
        let pad = &read.footprint.pads[0];
        assert_eq!(pad.mask_expansion, Some(mmv("0.05")));
        assert_eq!(pad.paste_expansion, Some(mmv("-0.02")));
    }

    /// ★ A custom shape does not turn into a rectangle.
    #[test]
    fn a_custom_pad_keeps_its_real_outline() {
        let read = read_footprint(RICH).expect("cannot be read");
        let pad = read
            .footprint
            .pads
            .iter()
            .find(|pad| pad.name == "2")
            .expect("pad 2");
        let PadShape::Custom { outline } = &pad.shape else {
            panic!("it turned into a rectangle: {:?}", pad.shape);
        };
        // It is the union of the 0.4×0.4 base and the added 1.2×1.2, so it is wider than the base
        let bounds = outline.aabb();
        assert!(
            bounds.width() > mmv("0.4"),
            "it is still just the base: {}",
            bounds.width()
        );
        assert!(bounds.height() >= mmv("1.2"), "{}", bounds.height());
    }

    /// ★ For a slot drill no diameter is made up; it is reported as
    /// unsupported.
    #[test]
    fn a_slot_drill_is_reported_instead_of_guessed() {
        let read = read_footprint(RICH).expect("cannot be read");
        let pad = read
            .footprint
            .pads
            .iter()
            .find(|pad| pad.name == "3")
            .expect("pad 3");
        assert!(
            matches!(pad.kind, copperweft_model::PadKind::Smd),
            "a made-up round hole was drilled: {:?}",
            pad.kind
        );
        let reported = read
            .unsupported
            .iter()
            .find(|item| matches!(item, Unsupported::SlotDrill { .. }))
            .expect("the slot drill was not reported");
        assert!(reported.to_string().contains("slot drill"), "{reported}");
    }

    /// ★ An arc is counted in the courtyard box.
    ///
    /// **Without it the box comes out smaller than it really is, and
    /// auto-placement overlaps components.**
    #[test]
    fn an_arc_widens_the_courtyard_instead_of_being_dropped() {
        let read = read_footprint(RICH).expect("cannot be read");
        let area = read.footprint.courtyard.expect("courtyard").aabb();
        // The arc bulges out to y = -2mm (flipped, +2mm). With the line segments alone it would stop at 1mm.
        assert!(
            area.max().y >= mmv("1.9"),
            "the arc is not counted in the box: {}",
            area.max().y
        );
    }

    /// ★ Silkscreen is not flattened into a bounding rectangle. **The print
    /// would become a different thing.**
    #[test]
    fn silkscreen_keeps_the_actual_drawing() {
        let read = read_footprint(RICH).expect("cannot be read");
        assert_eq!(
            read.footprint.silkscreen.len(),
            1,
            "wrong number of graphics"
        );
        let arc = &read.footprint.silkscreen[0];
        assert!(
            arc.points().len() > 2,
            "the arc did not become a polyline: {} points",
            arc.points().len()
        );
        // The end points are kept exactly
        assert_eq!(
            arc.points()[0],
            Point::new(mmv("-1.48844"), mmv("0.426171"))
        );
        assert_eq!(
            *arc.points().last().expect("end point"),
            Point::new(mmv("-1.48844"), mmv("0.573829"))
        );
    }

    /// 3 points in a straight line do not make an arc. **It does not crash on
    /// a division by zero.**
    #[test]
    fn three_collinear_points_are_a_straight_segment() {
        let text = r#"
(footprint "L" (layer "F.Cu")
  (fp_arc (start 0 0) (mid 1 0) (end 2 0) (layer "F.SilkS") (width 0.1)))
"#;
        let read = read_footprint(text).expect("cannot be read");
        assert_eq!(read.footprint.silkscreen.len(), 1);
        assert_eq!(read.footprint.silkscreen[0].points().len(), 3);
    }

    // ── Symbols ──────────────────────────────

    const SYM: &str = r#"
(kicad_symbol_lib (version 20211014) (generator kicad_symbol_editor)
  (symbol "REG-3V3-QFN24" (pin_names (offset 0.254)) (in_bom yes) (on_board yes)
    (property "Reference" "U" (id 0) (at 25.4 10.16 0))
    (property "Value" "REG-3V3-QFN24" (id 1) (at 25.4 7.62 0))
    (property "Footprint" "QFN24_4x4_P0.5" (id 2) (at 0 0 0))
    (property "Datasheet" "https://example.invalid/reg-3v3" (id 3) (at 0 0 0))
    (property "ki_fp_filters" "QFN24_4x4_P0.5 QFN24_4x4_P0.5-M" (id 6) (at 0 0 0))
    (symbol "REG-3V3-QFN24_0_1"
      (rectangle (start 0 0) (end 10 -20) (stroke (width 0.254)) (fill (type none)))
      (pin power_in line (at 0 0 0) (length 7.62)
        (name "VOUT") (number "1"))
      (pin bidirectional line (at 0 -2.54 0) (length 7.62)
        (name "VSET1") (number "2"))
      (pin power_in line (at 0 -7.62 0) (length 7.62)
        (name "VSS") (number "10"))
      (pin no_connect line (at 0 -10.16 0) (length 7.62)
        (name "NC") (number "3")))))
"#;

    fn one_symbol() -> Symbol {
        let mut symbols = read_symbol_library(SYM).expect("cannot be read");
        assert_eq!(symbols.len(), 1);
        symbols.swap_remove(0)
    }

    /// ★ Pins come out as "pad number, function name, electrical type".
    #[test]
    fn a_symbol_yields_its_pin_table() {
        let symbol = one_symbol();
        assert_eq!(symbol.name, "REG-3V3-QFN24");
        assert_eq!(symbol.pins.len(), 4);

        let vout = symbol.pin("1").expect("number 1");
        assert_eq!(vout.name, "VOUT");
        assert_eq!(vout.role, PinRole::PowerIn);

        assert_eq!(symbol.pin("10").map(|pin| pin.name.as_str()), Some("VSS"));
        assert_eq!(
            symbol.pin("3").map(|pin| pin.role),
            Some(PinRole::NoConnect)
        );
    }

    /// ★ The "hide pin names / numbers" settings are read. There are 2 ways
    /// of writing them, new and old.
    #[test]
    fn hidden_pin_names_and_numbers_are_read() {
        let read = |header: &str| {
            let text = format!(
                r#"(kicad_symbol_lib (symbol "L" {header} (symbol "L_1_1"
                  (pin passive line (at 0 3.81 270) (length 1.27) (name "1") (number "1")))))"#
            );
            let symbol = read_symbol_library(&text)
                .expect("cannot be read")
                .swap_remove(0);
            (symbol.hide_pin_names, symbol.hide_pin_numbers)
        };
        assert_eq!(
            read("(pin_numbers (hide yes)) (pin_names (offset 1.016) (hide yes))"),
            (true, true)
        );
        assert_eq!(
            read("(pin_numbers hide) (pin_names (offset 0) hide)"),
            (true, true)
        );
        assert_eq!(
            read("(pin_numbers (hide yes)) (pin_names (offset 0.254))"),
            (false, true)
        );
        assert_eq!(read("(pin_names (offset 0.254) (hide no))"), (false, false));
        assert!(!one_symbol().hide_pin_names);
    }

    /// ★ How graphics are drawn (width, fill, whether closed), the text
    /// inside and hidden pins are read.
    #[test]
    fn styles_texts_and_hidden_pins_are_read() {
        let text = r#"(kicad_symbol_lib (symbol "D" (symbol "D_0_1"
          (polyline (pts (xy 1.27 1.27) (xy 1.27 -1.27) (xy -1.27 0) (xy 1.27 1.27))
            (stroke (width 0.254) (type default)) (fill (type outline)))
          (polyline (pts (xy -1.27 1.27) (xy -1.27 -1.27) (xy -2 -2))
            (stroke (width 0) (type default)) (fill (type none)))
          (rectangle (start -5 5) (end 5 -5) (stroke (width 0.254)) (fill (type background)))
          (arc (start 0 -1) (mid 1 0) (end 0 1) (stroke (width 0)) (fill (type none)))
          (bezier (pts (xy 0 0) (xy 1 2) (xy 3 2) (xy 4 0)) (stroke (width 0)) (fill (type none)))
          (text "+" (at 2.54 1.27 0) (effects (font (size 1.016 1.016))))
          (text "secret" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes))))
          (symbol "D_1_1"
          (pin passive line (at -3.81 0 0) (length 2.54) (name "K") (number "1"))
          (pin passive line (at -3.81 0 0) (length 2.54) hide (name "K") (number "2"))
          (pin passive line (at 3.81 0 180) (length 2.54) (hide yes) (name "A") (number "3")))))"#;
        let symbol = read_symbol_library(text)
            .expect("cannot be read")
            .swap_remove(0);
        assert_eq!(symbol.graphics.len(), 5);
        let styles: Vec<(bool, &str, SymbolFill)> = (0..5)
            .map(|index| {
                let style = symbol.style(index);
                (
                    style.open,
                    if style.width.is_zero() {
                        "default"
                    } else {
                        "0.254"
                    },
                    style.fill,
                )
            })
            .collect();
        assert_eq!(
            styles,
            [
                (false, "0.254", SymbolFill::Outline),    // a filled triangle
                (true, "default", SymbolFill::None),      // an open polyline
                (false, "0.254", SymbolFill::Background), // a box
                (true, "default", SymbolFill::None),      // an arc
                (true, "default", SymbolFill::None),      // a Bézier
            ]
        );
        assert_eq!(
            symbol.graphics[0].len(),
            3,
            "the closing point is not held twice"
        );
        // A Bézier has the control points themselves at its ends and bulges in between
        let curve = symbol.graphics[4].points();
        assert_eq!(curve.len(), 17);
        assert_eq!(curve[0], Point::new(mmv("0"), mmv("0")));
        assert_eq!(curve[16], Point::new(mmv("4"), mmv("0")));
        assert_eq!(curve[8], Point::new(mmv("2"), mmv("1.5")));

        assert_eq!(symbol.texts.len(), 1, "hidden text is not read");
        assert_eq!(symbol.texts[0].text, "+");
        assert_eq!(symbol.texts[0].at, Point::new(mmv("2.54"), mmv("1.27")));
        assert_eq!(symbol.texts[0].size, mmv("1.016"));

        let hidden: Vec<bool> = symbol.pins.iter().map(|pin| pin.hidden).collect();
        assert_eq!(hidden, [false, true, true]);
    }

    /// ★ Numbers are ordered as numbers. **In string order 10 comes before 2.**
    #[test]
    fn pins_are_ordered_by_number_as_a_number() {
        let symbol = one_symbol();
        let numbers: Vec<&str> = symbol.pins.iter().map(|pin| pin.number.as_str()).collect();
        assert_eq!(numbers, ["1", "2", "3", "10"]);
    }

    #[test]
    fn the_properties_are_read() {
        let symbol = one_symbol();
        assert_eq!(symbol.reference_prefix, "U");
        assert_eq!(symbol.value.as_deref(), Some("REG-3V3-QFN24"));
        assert_eq!(symbol.footprint.as_deref(), Some("QFN24_4x4_P0.5"));
        assert!(symbol.datasheet.is_some());
        assert_eq!(symbol.footprint_filters.len(), 2);
    }

    /// ★ In a symbol y points up. **Treating it like a footprint flips the
    /// drawing.**
    #[test]
    fn symbol_geometry_keeps_y_pointing_up() {
        let symbol = one_symbol();
        assert_eq!(symbol.graphics.len(), 1, "one rectangle");
        let bounds = symbol.graphics[0].aabb();
        // A rectangle from (0,0) to (10,-20). If it were flipped, max.y would be +20.
        assert_eq!(bounds.max().y, mmv("0"));
        assert_eq!(bounds.min().y, mmv("-20"));
    }

    #[test]
    fn a_footprint_file_is_not_mistaken_for_a_symbol_library() {
        assert_eq!(
            read_symbol_library(CHIP),
            Err(KicadError::NotASymbolLibrary)
        );
    }

    #[test]
    fn unit_numbers_come_from_the_inner_symbol_name() {
        let text = r#"
(kicad_symbol_lib (version 1)
  (symbol "LM324"
    (symbol "LM324_0_1" (pin power_in line (at 0 0 0) (name "V+") (number "4")))
    (symbol "LM324_2_1" (pin output line (at 0 0 0) (name "OUT") (number "7")))))
"#;
        let symbols = read_symbol_library(text).expect("cannot be read");
        let symbol = &symbols[0];
        assert_eq!(symbol.pin("4").map(|pin| pin.unit), Some(0), "common");
        assert_eq!(symbol.pin("7").map(|pin| pin.unit), Some(2));
        assert_eq!(symbol.unit_count(), 2);
    }

    /// ★ Symbols fill in the pin function names of the netlist.
    ///
    /// **This is the main reason for reading symbols.** When the circuit was
    /// built by hand there are no function names anywhere, and role inference
    /// does not work.
    #[test]
    fn a_symbol_fills_in_the_netlist_functions() {
        use copperweft_model::{Net, NetPin, Netlist, PinRef};

        let regulator = one_symbol();

        // A netlist with no function names (the state when built by hand)
        let mut netlist = Netlist::new();
        netlist.add(Net::new("SET").with_pins([NetPin::new(PinRef::new("U1", "2"))]));
        netlist.add(Net::new("N1").with_pins([NetPin::new(PinRef::new("U1", "1"))]));
        assert!(netlist.nets().all(|net| net.pins[0].function.is_none()));

        let filled = netlist.apply_symbols(|reference| (reference == "U1").then_some(&regulator));
        assert_eq!(filled, 2, "the function names were not filled in");

        // The filled-in function names decide the role
        netlist.apply_inferred_roles();
        let (_, power) = netlist.find_by_name("N1").expect("N1");
        assert_eq!(
            power.role,
            copperweft_model::NetRole::Power,
            "function name {:?} was not recognised as power",
            power.pins[0].function
        );
    }
}
