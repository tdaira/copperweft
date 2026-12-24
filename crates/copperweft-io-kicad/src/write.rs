//! Writes the KiCad formats (`.kicad_mod` / `.kicad_sym`).
//!
//! # Why we write
//!
//! To keep the part library on disk **in KiCad's own format**.
//! With a format of our own, nobody could open it in KiCad to check it, nor
//! mix in a downloaded KiCad library as it is.
//!
//! # The rule: read, write, read gives the same value
//!
//! The only specification is **to be the inverse of
//! [`read_footprint`](crate::read_footprint) and
//! [`read_symbol_library`](crate::read_symbol_library)**. The spelling does
//! not have to match what KiCad emits letter for letter, but if reading what
//! we wrote ourselves changes a value, a part mutates a little with every
//! save.
//!
//! # Coordinates are written as decimals
//!
//! For the same reason as on the reading side (DESIGN.md, "Units and
//! coordinates"). Integer nanometres are only rewritten as a decimal string in mm;
//! nothing goes through f64. The one thing that does is the rounded-corner
//! ratio (a field that is written as a ratio in the first place).

use core::fmt::Write as _;

use copperweft_geom::{Aabb, Contour, Point, Polygon};
use copperweft_model::{Footprint, GraphicStyle, Pad, PadKind, PadShape, Side, Symbol, SymbolFill};
use copperweft_units::{Angle, Nm};

use crate::sexpr::quoted;

/// The version of the format we write. It is the first version of KiCad 6,
/// and anything from 6 onwards can open it.
const FORMAT_VERSION: &str = "20211014";

/// A length as a decimal string in mm. **It does not go through f64**, so it
/// does not move by even 1nm.
fn mm_text(value: Nm) -> String {
    let text = value.to_string();
    text.strip_suffix("mm").unwrap_or(&text).to_owned()
}

/// An angle as a decimal string in degrees. Exact to a thousandth of a degree.
fn degrees_text(angle: Angle) -> String {
    let mdeg = i64::from(angle.as_mdeg());
    let sign = if mdeg < 0 { "-" } else { "" };
    let (whole, part) = (mdeg.abs() / 1_000, mdeg.abs() % 1_000);
    if part == 0 {
        format!("{sign}{whole}")
    } else {
        let digits = format!("{part:03}");
        format!("{sign}{whole}.{}", digits.trim_end_matches('0'))
    }
}

/// A point of a footprint. **It is returned with y flipped** (KiCad's y points down).
fn flipped(at: Point) -> String {
    format!("{} {}", mm_text(at.x), mm_text(-at.y))
}

/// Whether it is exactly its own bounding rectangle. If so, it can be written
/// as a rectangle.
fn is_plain_rectangle(contour: &Contour) -> bool {
    let bounds = contour.aabb();
    bounds.width() > Nm::ZERO
        && bounds.height() > Nm::ZERO
        && *contour == Contour::from_aabb(bounds)
}

fn write_filled(out: &mut String, points: &[Point], side: Side, layer: &str) {
    let face = if side == Side::Top { "F" } else { "B" };
    out.push_str("  (fp_poly (pts");
    for &point in points {
        let _ = write!(out, " (xy {})", flipped(point));
    }
    let _ = writeln!(out, " ) (layer \"{face}.{layer}\") (width 0) (fill solid))");
}

/// Turns a footprint into the text of a `.kicad_mod`.
///
/// Reading it back with [`read_footprint`](crate::read_footprint) gives the
/// same value.
///
/// # What is not written, and what does not come back
///
/// **What the model does not hold is not written.** What the reading side
/// cannot take does not come back. Rather than let things mutate silently,
/// all of them are listed here.
///
/// - `origin` ([`FootprintRef`](copperweft_model::FootprintRef)) has no place
///   in a KiCad file. Read back, it is `None`.
/// - The `side` of through-hole and non-plated-hole pads. A hole goes through
///   every layer, so KiCad makes no distinction between top and bottom. Read
///   back, it is the top.
/// - A courtyard that is not a rectangle is written as a polygon, but the
///   reading side turns it into its bounding rectangle (because it is used
///   only for collision checks).
/// - A silkscreen contour with fewer than 2 points does not make a line, so
///   it is not written.
/// - For a custom-shaped pad, because of KiCad's rule that the base
///   (`anchor`) sits at the origin, **a shape whose origin is outside the
///   contour** is reported as a detached island when read back.
/// - The outline on the Fab layer and the positions of the component's text
///   are not in the model. Only the `reference` / `value` texts that KiCad
///   requires are written, at default positions.
/// - A 3D model is written as the reference it is (`(model …)`): the path
///   and where it sits. A model that was marked hidden in the file that was
///   read is not in the model, so it does not come back.
pub fn write_footprint(footprint: &Footprint) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "(footprint {} (version {FORMAT_VERSION}) (generator copperweft)",
        quoted(&footprint.name)
    );
    out.push_str("  (layer \"F.Cu\")\n");
    if let Some(description) = footprint
        .description
        .as_deref()
        .filter(|text| !text.is_empty())
    {
        let _ = writeln!(out, "  (descr {})", quoted(description));
    }
    // If there is even one piece of copper with a hole, it is a through-hole
    // component. This classification is handed to the assembly machine, so it
    // must not lie.
    let through_hole = footprint
        .pads
        .iter()
        .any(|pad| matches!(pad.kind, PadKind::ThroughHole { .. }));
    let _ = writeln!(
        out,
        "  (attr {})",
        if through_hole { "through_hole" } else { "smd" }
    );

    // KiCad steps in to repair a footprint that has no reference and value
    // text. They go above and below the courtyard (or the pads, if there is
    // none).
    let frame = footprint
        .courtyard
        .as_ref()
        .map_or_else(|| footprint.pad_bounds(), Contour::aabb);
    let (top, bottom) = if frame == Aabb::EMPTY {
        (Nm::ZERO, Nm::ZERO)
    } else {
        (frame.max().y, frame.min().y)
    };
    let text_gap = Nm::new(1_000_000);
    let _ = writeln!(
        out,
        "  (fp_text reference \"REF**\" (at {}) (layer \"F.SilkS\")\n    (effects (font (size 1 1) (thickness 0.15))))",
        flipped(Point::new(Nm::ZERO, top + text_gap)),
    );
    let _ = writeln!(
        out,
        "  (fp_text value {} (at {}) (layer \"F.Fab\")\n    (effects (font (size 1 1) (thickness 0.15))))",
        quoted(&footprint.name),
        flipped(Point::new(Nm::ZERO, bottom - text_gap)),
    );

    for contour in &footprint.silkscreen {
        write_drawing(&mut out, contour, "F.SilkS", "0.12");
    }
    if let Some(courtyard) = &footprint.courtyard {
        if is_plain_rectangle(courtyard) {
            let bounds = courtyard.aabb();
            let _ = writeln!(
                out,
                "  (fp_rect (start {}) (end {}) (layer \"F.CrtYd\") (width 0.05) (fill none))",
                flipped(bounds.min()),
                flipped(bounds.max()),
            );
        } else {
            write_drawing(&mut out, courtyard, "F.CrtYd", "0.05");
        }
    }
    for opening in &footprint.openings {
        let layer = if opening.paste { "Paste" } else { "Mask" };
        if opening.polygon.holes().is_empty() {
            write_filled(
                &mut out,
                opening.polygon.outer().points(),
                opening.side,
                layer,
            );
        } else {
            for triangle in copperweft_geom::triangulate(&opening.polygon) {
                write_filled(&mut out, &triangle, opening.side, layer);
            }
        }
    }
    for pad in &footprint.pads {
        if pad.name.is_empty()
            && pad.no_mask
            && pad.no_paste
            && matches!(pad.kind, PadKind::Smd)
            && let PadShape::Custom { outline } = &pad.shape
        {
            write_filled(
                &mut out,
                outline.transformed(pad.local_transform()).points(),
                pad.side,
                "Cu",
            );
            continue;
        }
        write_pad(&mut out, pad);
    }
    for model in &footprint.models {
        let xyz = |[x, y, z]: [f64; 3]| format!("(xyz {x} {y} {z})");
        let _ = writeln!(
            out,
            "  (model {}\n    (offset {})\n    (scale {})\n    (rotate {})\n  )",
            quoted(&model.path),
            xyz(model.offset),
            xyz(model.scale),
            xyz(model.rotate),
        );
    }
    out.push_str(")\n");
    out
}

/// Writes a contour as one graphic element: a line for 2 points, a polygon
/// for 3 or more.
///
/// **The sequence of points is written as it is.** The reading side turns
/// the sequence into a contour as it is, so normalising the start point or
/// the direction would change the value that is read back.
fn write_drawing(out: &mut String, contour: &Contour, layer: &str, width: &str) {
    match contour.points() {
        [] | [_] => {}
        [start, end] => {
            let _ = writeln!(
                out,
                "  (fp_line (start {}) (end {}) (layer {}) (width {width}))",
                flipped(*start),
                flipped(*end),
                quoted(layer),
            );
        }
        points => {
            out.push_str("  (fp_poly (pts");
            for at in points {
                let _ = write!(out, " (xy {})", flipped(*at));
            }
            let _ = writeln!(
                out,
                ") (layer {}) (width {width}) (fill none))",
                quoted(layer)
            );
        }
    }
}

/// Candidate side lengths for the square used as the base of a custom-shaped
/// pad, largest first.
///
/// A KiCad custom pad is "the base ∪ the added shapes", and the base is
/// always placed at the origin. **If the base sticks out of the contour the
/// shape changes**, so the largest one that fits inside the contour is chosen
/// (a larger one is easier to grab in KiCad as the place to connect a track).
const ANCHOR_SIDES: [Nm; 5] = [
    Nm::new(200_000),
    Nm::new(100_000),
    Nm::new(50_000),
    Nm::new(10_000),
    Nm::new(1_000),
];

/// The side of the base that fits inside the contour. If none fits, the
/// smallest one.
///
/// "Fits" is checked by **the area not growing when the union is taken**.
/// Having all 4 corners inside is not enough: with a concave contour that
/// would be false.
fn anchor_side(outline: &Contour) -> Nm {
    let body = Polygon::new(outline.clone());
    let area = body.area_2x();
    ANCHOR_SIDES
        .into_iter()
        .find(|side| {
            let half = *side / 2;
            let anchor = Polygon::new(Contour::from_aabb(Aabb::from_corners(
                Point::new(-half, -half),
                Point::new(half, half),
            )));
            let merged = copperweft_geom::union_all(&[anchor, body.clone()]);
            merged.len() == 1 && merged[0].area_2x() == area
        })
        .unwrap_or(ANCHOR_SIDES[ANCHOR_SIDES.len() - 1])
}

fn write_pad(out: &mut String, pad: &Pad) {
    let kind = match pad.kind {
        PadKind::Smd => "smd",
        PadKind::ThroughHole { .. } => "thru_hole",
        PadKind::NonPlated { .. } => "np_thru_hole",
    };
    let (shape, width, height) = match &pad.shape {
        PadShape::Circle { diameter } => ("circle", *diameter, *diameter),
        PadShape::Rect { width, height } => ("rect", *width, *height),
        PadShape::RoundRect { width, height, .. } => ("roundrect", *width, *height),
        PadShape::Oval { width, height } => ("oval", *width, *height),
        PadShape::Custom { outline } => {
            let side = anchor_side(outline);
            ("custom", side, side)
        }
    };
    let _ = write!(
        out,
        "  (pad {} {kind} {shape} (at {}",
        quoted(&pad.name),
        flipped(pad.at)
    );
    // KiCad and Copperweft both use positive counterclockwise pad angles.
    if pad.rotation.as_mdeg() != 0 {
        let _ = write!(out, " {}", degrees_text(pad.rotation));
    }
    let _ = write!(out, ") (size {} {})", mm_text(width), mm_text(height));
    if pad.kind.drill().is_some() || pad.shape_offset.is_some() {
        out.push_str(" (drill");
        if let Some((w, h)) = pad.slot {
            let _ = write!(out, " oval {} {}", mm_text(w), mm_text(h));
        } else if let Some(drill) = pad.kind.drill() {
            let _ = write!(out, " {}", mm_text(drill));
        }
        if let Some(delta) = pad.shape_offset {
            let _ = write!(out, " (offset {})", flipped(delta));
        }
        out.push(')');
    }
    let smd = matches!(pad.kind, PadKind::Smd);
    let side = if !smd {
        "*"
    } else if pad.side == Side::Top {
        "F"
    } else {
        "B"
    };
    let _ = write!(out, " (layers \"{side}.Cu\"");
    if smd && !pad.no_paste {
        let _ = write!(out, " \"{side}.Paste\"");
    }
    if !pad.no_mask {
        let _ = write!(out, " \"{side}.Mask\"");
    }
    out.push(')');
    if let PadShape::RoundRect {
        width,
        height,
        radius,
    } = &pad.shape
    {
        // KiCad holds the corner rounding as **a ratio to the shorter side**.
        // Written in the shortest f64 notation, it returns to the original
        // integer when the reading side multiplies by the same ratio and rounds.
        let short = (*width).min(*height);
        let ratio = if short.is_zero() {
            0.0
        } else {
            radius.to_f64(copperweft_units::Unit::Nm) / short.to_f64(copperweft_units::Unit::Nm)
        };
        let _ = write!(out, " (roundrect_rratio {ratio})");
    }
    if let Some(value) = pad.clearance {
        let _ = write!(out, " (clearance {})", mm_text(value));
    }
    if let Some(mode) = pad.zone_connection {
        use copperweft_model::PadConnection;
        let code = match mode {
            PadConnection::None => 0,
            PadConnection::Thermal => 1,
            PadConnection::Solid => 2,
        };
        let _ = write!(out, " (zone_connect {code})");
    }
    if let Some(margin) = pad.mask_expansion {
        let _ = write!(out, " (solder_mask_margin {})", mm_text(margin));
    }
    if let Some(ratio) = pad.paste_ratio_ppm {
        let _ = write!(
            out,
            " (solder_paste_margin_ratio {})",
            f64::from(ratio) / 1_000_000.0
        );
    }
    if let Some(margin) = pad.paste_expansion {
        let _ = write!(out, " (solder_paste_margin {})", mm_text(margin));
    }
    if let PadShape::Custom { outline } = &pad.shape {
        out.push_str(
            "\n    (options (clearance outline) (anchor rect))\n    (primitives (gr_poly (pts",
        );
        for at in outline.points() {
            let _ = write!(out, " (xy {})", flipped(*at));
        }
        out.push_str(") (width 0) (fill yes)))");
    }
    out.push_str(")\n");
}

// ── Symbols ──────────────────────────────

/// A point of a symbol. **y is not flipped** (in `.kicad_sym`, up is positive).
fn upright(at: Point) -> String {
    format!("{} {}", mm_text(at.x), mm_text(at.y))
}

const FONT: &str = "(effects (font (size 1.27 1.27)))";
const HIDDEN_FONT: &str = "(effects (font (size 1.27 1.27)) hide)";

/// Turns a sequence of symbols into the text of a `.kicad_sym`.
///
/// Reading it back with [`read_symbol_library`](crate::read_symbol_library)
/// gives the same value.
///
/// # What is not written, and what does not come back
///
/// - **Pins come back in pad-number order.** The reading side sorts them (to
///   keep diffs stable). If a sequence that is not in number order is passed
///   in, the sequence read back differs from the original.
/// - Graphics carry no unit distinction, so they are written as common to all
///   units (`_0_1`).
/// - A contour becomes a polyline with **its sequence of points as it is**.
///   Only one that is exactly its bounding rectangle is written as a
///   rectangle. Circles and arcs are not in the model (they have become
///   polylines by the time they are read).
/// - An empty-string `value` / `datasheet` / `footprint` comes back as
///   "none". KiCad always has the 4 properties, so a missing one is written
///   empty.
/// - Text positions and fonts, and pin decorations (the inversion circle and
///   so on), are not in the model. Every pin's shape is `line`.
pub fn write_symbol_library(symbols: &[Symbol]) -> String {
    let mut out = format!("(kicad_symbol_lib (version {FORMAT_VERSION}) (generator copperweft)\n");
    for symbol in symbols {
        write_symbol(&mut out, symbol);
    }
    out.push_str(")\n");
    out
}

fn write_symbol(out: &mut String, symbol: &Symbol) {
    // The hide settings are written back. Dropping them would make the text overlap the drawing when read again
    let _ = writeln!(
        out,
        "  (symbol {}{} (pin_names (offset 0.254){}) (in_bom yes) (on_board yes)",
        quoted(&symbol.name),
        if symbol.hide_pin_numbers {
            " (pin_numbers (hide yes))"
        } else {
            ""
        },
        if symbol.hide_pin_names {
            " (hide yes)"
        } else {
            ""
        },
    );

    // The reference designator and the value go above and below the body. Overlapped, they cannot be read in KiCad.
    let bounds = symbol.bounds();
    let (left, top, bottom) = if bounds == Aabb::EMPTY {
        (Nm::ZERO, Nm::ZERO, Nm::ZERO)
    } else {
        (bounds.min().x, bounds.max().y, bounds.min().y)
    };
    let line = Nm::new(1_270_000);
    let filters = symbol.footprint_filters.join(" ");
    let mut properties = vec![
        (
            "Reference",
            symbol.reference_prefix.as_str(),
            Point::new(left, top + line),
            FONT,
        ),
        (
            "Value",
            symbol.value.as_deref().unwrap_or_default(),
            Point::new(left, bottom - line),
            FONT,
        ),
        (
            "Footprint",
            symbol.footprint.as_deref().unwrap_or_default(),
            Point::ORIGIN,
            HIDDEN_FONT,
        ),
        (
            "Datasheet",
            symbol.datasheet.as_deref().unwrap_or_default(),
            Point::ORIGIN,
            HIDDEN_FONT,
        ),
    ];
    if !filters.is_empty() {
        properties.push(("ki_fp_filters", &filters, Point::ORIGIN, HIDDEN_FONT));
    }
    for (id, (name, value, at, effects)) in properties.into_iter().enumerate() {
        let _ = writeln!(
            out,
            "    (property {} {} (id {id}) (at {} 0)\n      {effects}\n    )",
            quoted(name),
            quoted(value),
            upright(at),
        );
    }

    // Pins and graphics go into the inner `NAME_<unit>_<style>`.
    // 0 means "common to all units". The graphics go there.
    let mut units: Vec<u32> = symbol.pins.iter().map(|pin| pin.unit).collect();
    if !symbol.graphics.is_empty() {
        units.push(0);
    }
    units.sort_unstable();
    units.dedup();
    for unit in units {
        let _ = writeln!(
            out,
            "    (symbol {}",
            quoted(&format!("{}_{unit}_1", symbol.name))
        );
        if unit == 0 {
            for (index, contour) in symbol.graphics.iter().enumerate() {
                write_symbol_graphic(out, contour, symbol.style(index));
            }
            for text in &symbol.texts {
                let _ = writeln!(
                    out,
                    "      (text {} (at {} 0)\n        (effects (font (size {size} {size})))\n      )",
                    quoted(&text.text),
                    upright(text.at),
                    size = mm_text(text.size),
                );
            }
        }
        for pin in symbol.pins.iter().filter(|pin| pin.unit == unit) {
            // KiCad writes an empty name as `~`. The reading side turns it back into empty.
            let name = if pin.name.is_empty() { "~" } else { &pin.name };
            let _ = writeln!(
                out,
                "      (pin {} line (at {} {}) (length {}){}\n        (name {} {FONT})\n        (number {} {FONT})\n      )",
                pin.role.name(),
                upright(pin.at),
                degrees_text(pin.rotation),
                mm_text(pin.length),
                if pin.hidden { " (hide yes)" } else { "" },
                quoted(name),
                quoted(&pin.number),
            );
        }
        out.push_str("    )\n");
    }
    out.push_str("  )\n");
}

fn write_symbol_graphic(out: &mut String, contour: &Contour, style: GraphicStyle) {
    if contour.len() < 2 {
        return;
    }
    let look = format!(
        "(stroke (width {}) (type default))\n        (fill (type {}))",
        mm_text(style.width),
        match style.fill {
            SymbolFill::None => "none",
            SymbolFill::Outline => "outline",
            SymbolFill::Background => "background",
        }
    );
    if !style.open && is_plain_rectangle(contour) {
        let bounds = contour.aabb();
        let _ = writeln!(
            out,
            "      (rectangle (start {}) (end {})\n        {look}\n      )",
            upright(bounds.min()),
            upright(bounds.max()),
        );
        return;
    }
    out.push_str("      (polyline\n        (pts");
    for at in contour.points() {
        let _ = write!(out, " (xy {})", upright(*at));
    }
    // A closed shape has its start point written once more. **Without that it becomes an open line when read again**
    if !style.open
        && contour.len() >= 3
        && let Some(first) = contour.points().first()
    {
        let _ = write!(out, " (xy {})", upright(*first));
    }
    let _ = writeln!(out, ")\n        {look}\n      )");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read_footprint, read_symbol_library};
    use copperweft_model::{ModelRef, PinRole, SymbolPin};

    fn mmv(text: &str) -> Nm {
        copperweft_units::mm(text).expect("literal")
    }

    fn at(x: &str, y: &str) -> Point {
        Point::new(mmv(x), mmv(y))
    }

    fn rect(width: &str, height: &str) -> PadShape {
        PadShape::Rect {
            width: mmv(width),
            height: mmv(height),
        }
    }

    /// Writes and reads back. **If anything unsupported turns up, that in
    /// itself is a failed round trip.**
    fn round_trip(footprint: &Footprint) -> Footprint {
        let text = write_footprint(footprint);
        let read = read_footprint(&text).unwrap_or_else(|why| panic!("{why}\n{text}"));
        assert!(
            read.unsupported.is_empty(),
            "{}: {:?}",
            footprint.name,
            read.unsupported
        );
        read.footprint
    }

    #[test]
    fn plain_footprints_survive_a_round_trip() {
        for footprint in [chip(), header(4)] {
            assert_eq!(round_trip(&footprint), footprint, "{}", footprint.name);
        }
    }

    /// A two-pad surface-mount part with a courtyard and a body outline on the silkscreen.
    fn chip() -> Footprint {
        let mut footprint = Footprint::new("C_0402").with_pads([
            Pad::smd("1", rect("0.45", "0.6"), at("-0.475", "0")),
            Pad::smd("2", rect("0.45", "0.6"), at("0.475", "0")),
        ]);
        footprint.courtyard = Some(Contour::from_aabb(Aabb::from_corners(
            at("-0.95", "-0.55"),
            at("0.95", "0.55"),
        )));
        footprint.silkscreen = vec![Contour::from_aabb(Aabb::from_corners(
            at("-0.6", "-0.35"),
            at("0.6", "0.35"),
        ))];
        footprint
    }

    /// One row of through-hole pins at 2.54mm pitch, centred on the origin.
    fn header(pins: i64) -> Footprint {
        let first = Nm::new(-1_270_000 * (pins - 1));
        let mut footprint = Footprint::new(format!("Header_1x{pins}"));
        for index in 0..pins {
            footprint.pads.push(Pad::through_hole(
                (index + 1).to_string(),
                PadShape::Circle {
                    diameter: mmv("1.7"),
                },
                Point::new(first + Nm::new(2_540_000 * index), Nm::ZERO),
                mmv("1"),
            ));
        }
        footprint
    }

    /// Carries everything the model can hold, including the fields the
    /// generators do not use.
    fn every_feature() -> Footprint {
        let mut footprint = Footprint::new("Every \"feature\" \\ at once");
        footprint.description = Some("DS1234 Rev 5, Figure 12:\nland pattern".into());

        let mut tilted = Pad::smd(
            "1",
            PadShape::RoundRect {
                width: mmv("0.6"),
                height: mmv("0.3"),
                radius: mmv("0.0725"),
            },
            at("-1.2345", "0.777777"),
        )
        .with_rotation(Angle::from_mdeg(33_125));
        tilted.mask_expansion = Some(mmv("0.05"));
        tilted.paste_expansion = Some(mmv("-0.02"));

        let mut underside = Pad::smd(
            "2",
            PadShape::Oval {
                width: mmv("1.8"),
                height: mmv("0.9"),
            },
            at("0", "-1.27"),
        )
        .with_rotation(Angle::from_deg(-90));
        underside.side = Side::Bottom;

        let plated = Pad::through_hole(
            "3",
            PadShape::Circle {
                diameter: mmv("1.7"),
            },
            at("2.54", "0"),
            mmv("1"),
        );
        let mounting_hole = Pad {
            kind: PadKind::NonPlated { drill: mmv("2.2") },
            ..Pad::smd(
                "",
                PadShape::Circle {
                    diameter: mmv("2.2"),
                },
                at("5", "5"),
            )
        };
        // A concave shape (an L). The origin is inside. The direction is clockwise, and the start point is not at a corner either.
        let antenna = Pad::smd(
            "4",
            PadShape::Custom {
                outline: Contour::from_points([
                    at("-0.3", "0.9"),
                    at("0.3", "0.9"),
                    at("0.3", "0.3"),
                    at("1.5", "0.3"),
                    at("1.5", "-0.3"),
                    at("-0.3", "-0.3"),
                ]),
            },
            at("-4", "3"),
        );
        footprint.pads = vec![tilted, underside, plated, mounting_hole, antenna];
        footprint.courtyard = Some(Contour::from_aabb(Aabb::from_corners(
            at("-6", "-4"),
            at("7", "7"),
        )));
        footprint.silkscreen = vec![
            Contour::from_points([at("-1", "1"), at("1", "1")]),
            Contour::from_points([at("-2", "-2"), at("0", "-3.5"), at("2", "-2")]),
            Contour::from_aabb(Aabb::from_corners(at("-3", "-3"), at("3", "3"))),
        ];
        footprint.models = vec![
            ModelRef::new("${KICAD10_3DMODEL_DIR}/Package_SO.3dshapes/SOIC-8.step"),
            ModelRef {
                offset: [0.25, -1.5, 0.1],
                scale: [1.0, 1.0, 0.5],
                rotate: [0.0, -90.0, 180.0],
                ..ModelRef::new("models/a \"quoted\" name.step")
            },
        ];
        footprint
    }

    #[test]
    fn independent_mask_and_stencil_layers_round_trip() {
        for (mask, paste) in [(true, false), (false, true), (true, true)] {
            let mut f = chip();
            f.pads[0].no_mask = mask;
            f.pads[0].no_paste = paste;
            f.pads[0].side = Side::Bottom;
            assert_eq!(round_trip(&f), f);
        }
    }

    #[test]
    fn everything_the_model_holds_survives_a_round_trip() {
        let footprint = every_feature();
        assert_eq!(round_trip(&footprint), footprint);
    }

    #[test]
    fn the_y_axis_is_flipped_back_on_the_way_out() {
        let footprint =
            Footprint::new("P").with_pads([Pad::smd("1", rect("1", "1"), at("0", "2.5"))]);
        let text = write_footprint(&footprint);
        // Our up (+y) is KiCad's down (-y).
        assert!(text.contains("(at 0 -2.5)"), "{text}");
    }

    #[test]
    fn a_drilled_copper_pad_makes_the_footprint_through_hole() {
        let smd = Footprint::new("S").with_pads([Pad::smd("1", rect("1", "1"), at("0", "0"))]);
        assert!(write_footprint(&smd).contains("(attr smd)"));
        assert!(write_footprint(&header(2)).contains("(attr through_hole)"));
    }

    #[test]
    fn a_non_rectangular_courtyard_comes_back_as_its_bounding_box() {
        // The reading side's rule (a bounding rectangle is enough for collision checks). The writing side does not drop the shape.
        let triangle = Contour::from_points([at("-1", "-1"), at("1", "-1"), at("0", "2")]);
        let footprint = Footprint::new("T").with_courtyard(triangle.clone());
        let text = write_footprint(&footprint);
        assert!(text.contains("fp_poly"), "{text}");
        assert_eq!(
            round_trip(&footprint).courtyard,
            Some(Contour::from_aabb(triangle.aabb()))
        );
    }

    #[test]
    fn a_custom_pad_whose_origin_is_outside_is_reported_not_reshaped() {
        let away = Contour::from_points([at("1", "1"), at("2", "1"), at("2", "2"), at("1", "2")]);
        let footprint = Footprint::new("X").with_pads([Pad::smd(
            "1",
            PadShape::Custom {
                outline: away.clone(),
            },
            at("0", "0"),
        )]);
        let read = read_footprint(&write_footprint(&footprint)).expect("readable");
        // The shape does not change. But the base becomes a detached island, so it is reported as such.
        assert_eq!(
            read.footprint.pads[0].shape,
            PadShape::Custom { outline: away }
        );
        assert!(matches!(
            read.unsupported.as_slice(),
            [crate::Unsupported::DisjointCustomPad { .. }]
        ));
    }

    /// A symbol with all 12 kinds of pin, several units, and graphics.
    fn every_role() -> Symbol {
        let mut symbol = Symbol::new("Every_Role \"quoted\"");
        symbol.reference_prefix = "U".into();
        symbol.value = Some("EVERY-ROLE".into());
        symbol.datasheet = Some("https://example.com/ds.pdf".into());
        symbol.footprint = Some("Package_DFN_QFN:QFN-12".into());
        symbol.footprint_filters = vec!["QFN*".into(), "DFN-12*".into()];
        for (index, role) in PinRole::ALL.into_iter().enumerate() {
            let step = i64::try_from(index).expect("12 of them");
            let left = index % 2 == 0;
            let name = if index == 5 {
                String::new() // a pin with no name
            } else {
                format!("P{index}_{role}")
            };
            symbol.pins.push(
                SymbolPin::new((index + 1).to_string(), name, role)
                    // 0 is common to all units; 1 and 2 are separate drawings.
                    .in_unit(u32::try_from(index % 3).expect("small"))
                    .at(
                        Point::new(
                            mmv(if left { "-10.16" } else { "10.16" }),
                            mmv("2.54") * (6 - step),
                        ),
                        if left { Angle::ZERO } else { Angle::DEG_180 },
                        mmv("2.54"),
                    ),
            );
        }
        // A number that is not numeric sorts after the numeric ones.
        symbol
            .pins
            .push(SymbolPin::new("EP", "GND", PinRole::PowerIn).in_unit(0).at(
                at("0", "-20.32"),
                Angle::DEG_90,
                mmv("2.54"),
            ));
        symbol.graphics = vec![
            Contour::from_aabb(Aabb::from_corners(
                at("-7.62", "-17.78"),
                at("7.62", "17.78"),
            )),
            Contour::from_points([at("-2", "0"), at("2", "0")]),
            Contour::from_points([at("-1", "1"), at("0", "2.5"), at("1", "1")]),
        ];
        symbol
    }

    /// ★ The drawing style, the text inside and hidden pins do not change
    /// when written and read again.
    #[test]
    fn styles_texts_and_hidden_pins_survive_a_round_trip() {
        use copperweft_model::{GraphicStyle, SymbolFill, SymbolText};
        let at = |x: &str, y: &str| Point::new(mmv(x), mmv(y));
        let mut symbol = Symbol::new("Styled");
        symbol.graphics = vec![
            Contour::from_aabb(Aabb::from_corners(at("-5", "-5"), at("5", "5"))),
            Contour::from_points([at("-1", "1"), at("0", "2.5"), at("1", "1")]),
            Contour::from_points([at("-1", "-1"), at("0", "-2.5"), at("1", "-1")]),
        ];
        symbol.styles = vec![
            GraphicStyle {
                open: false,
                width: mmv("0.254"),
                fill: SymbolFill::Background,
            },
            GraphicStyle {
                open: true,
                width: Nm::ZERO,
                fill: SymbolFill::None,
            },
            GraphicStyle {
                open: false,
                width: mmv("0.1"),
                fill: SymbolFill::Outline,
            },
        ];
        symbol.texts = vec![SymbolText {
            text: "+".into(),
            at: at("2.54", "1.27"),
            size: mmv("1.016"),
        }];
        let mut pin = SymbolPin::new("1", "GND", PinRole::PowerIn).at(
            at("0", "-7.54"),
            Angle::from_deg(90),
            mmv("2.54"),
        );
        pin.hidden = true;
        symbol.pins = vec![pin];
        let written = write_symbol_library(std::slice::from_ref(&symbol));
        let read = read_symbol_library(&written).expect("cannot be read");
        assert_eq!(read, [symbol]);
    }

    #[test]
    fn a_symbol_with_every_pin_role_survives_a_round_trip() {
        let symbol = every_role();
        let plain = Symbol::new("Bare").with_pins([SymbolPin::new("1", "A", PinRole::Passive)]);
        let library = [symbol, plain];
        let text = write_symbol_library(&library);
        let read = read_symbol_library(&text).unwrap_or_else(|why| panic!("{why}\n{text}"));
        assert_eq!(read, library);
        assert_eq!(read[0].unit_count(), 2);
    }

    #[test]
    fn every_pin_role_is_written_with_its_kicad_spelling() {
        let text = write_symbol_library(&[every_role()]);
        for role in PinRole::ALL {
            assert!(
                text.contains(&format!("(pin {} line", role.name())),
                "{role} is missing"
            );
        }
    }

    #[test]
    fn symbol_geometry_keeps_y_pointing_up_on_the_way_out() {
        let symbol = Symbol::new("S").with_pins([SymbolPin::new("1", "A", PinRole::Input).at(
            at("-5.08", "2.54"),
            Angle::ZERO,
            mmv("2.54"),
        )]);
        let text = write_symbol_library(&[symbol]);
        assert!(text.contains("(at -5.08 2.54 0)"), "{text}");
    }

    #[test]
    fn lengths_and_angles_are_written_as_exact_decimals() {
        assert_eq!(mm_text(Nm::new(1)), "0.000001");
        assert_eq!(mm_text(Nm::new(-1_270_000)), "-1.27");
        assert_eq!(mm_text(Nm::ZERO), "0");
        assert_eq!(degrees_text(Angle::from_mdeg(-33_125)), "-33.125");
        assert_eq!(degrees_text(Angle::DEG_90), "90");
        assert_eq!(degrees_text(Angle::from_mdeg(500)), "0.5");
    }
}
