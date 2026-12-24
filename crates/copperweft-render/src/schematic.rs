//! Builds the schematic for the screen.
//!
//! # What it receives and what it decides
//!
//! Positions come from the [`Schematic`], connections from the [`Drawing`]
//! (what `copperweft-circuit` derived from the netlist).
//! This module decides only **what to draw in which colour, and where**. It
//! does not think the connections over again for itself — if the drawing code
//! drew wires of its own, the picture would disagree with the circuit.
//!
//! Pins are drawn the same way as in [the view of a single symbol](crate::symbol).
//!
//! # Hit testing lives here too
//!
//! [`pick`] and [`pick_net`] answer in **sheet coordinates**. They are not in
//! screen coordinates so that they can be tested without knowing the camera
//! (the window turns the screen point back with [`Camera::to_world`] and
//! passes it in).

use copperweft_circuit::schematic::{Drawing, LabelKind, NetLabel, block_frames};
use copperweft_geom::{Aabb, Point};
use copperweft_model::{PinRole, Schematic, Symbol, SymbolInstance};
use copperweft_units::Nm;
use copperweft_view::{Camera, Screen, Viewport};

use crate::symbol::{
    LabelAlign, PinStyle, SymbolLabel, SymbolScene, TextSizes, push_body, push_pin,
};
use crate::{Color, Item, Shape};

/// The built result. Lines and dots are in `scene`, text in `labels` (the window draws it).
pub type SchematicScene = SymbolScene;

/// The margin left around the sheet. **A tight fit cuts off the labels at the edge.**
const FIT_MARGIN: Nm = Nm::new(12_700_000);

/// Colours. They go on a dark background.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SchematicPalette {
    pub body: Color,
    pub pin: Color,
    /// Power pins. **If they cannot be told apart, a forgotten connection goes unnoticed.**
    pub power_pin: Color,
    pub no_connect: Color,
    pub pin_name: Color,
    pub pin_number: Color,
    /// Reference designator (`U1`) and value (`100n`).
    pub reference: Color,
    pub value: Color,
    pub wire: Color,
    pub junction: Color,
    /// Net name labels.
    pub label: Color,
    pub power_label: Color,
    pub ground_label: Color,
    pub block_frame: Color,
    pub block_title: Color,
    pub selection: Color,
    /// The × on a pin that is connected to nothing.
    pub unconnected: Color,
    /// The highlighted net.
    pub highlight: Color,
}

impl Default for SchematicPalette {
    fn default() -> Self {
        Self {
            body: Color::rgb(0xc9, 0x6a, 0x6a),
            pin: Color::rgb(0xd0, 0x5a, 0x5a),
            power_pin: Color::rgb(0xe0, 0x8f, 0x3a),
            no_connect: Color::rgb(0x8a, 0x8a, 0x8a),
            pin_name: Color::rgb(0x6f, 0xa8, 0xdc),
            pin_number: Color::rgb(0x8b, 0x94, 0x9e),
            reference: Color::rgb(0xb6, 0xc2, 0xcf),
            value: Color::rgb(0x8f, 0xa3, 0xb8),
            wire: Color::rgb(0x5f, 0xc9, 0x7a),
            junction: Color::rgb(0x5f, 0xc9, 0x7a),
            label: Color::rgb(0xc9, 0xd1, 0xd9),
            power_label: Color::rgb(0xe0, 0x8f, 0x3a),
            ground_label: Color::rgb(0x8f, 0xa3, 0xb8),
            block_frame: Color::rgb(0x3a, 0x44, 0x52),
            block_title: Color::rgb(0x8b, 0x94, 0x9e),
            // The same as the selection colour of the board. **A different
            // selection colour per window is confusing.**
            selection: Color::rgb(0xff, 0xd8, 0x4d),
            unconnected: Color::rgb(0xe5, 0x53, 0x4b),
            highlight: Color::rgb(0x4d, 0xd0, 0xe1),
        }
    }
}

/// The state of the moment that affects how things look.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SchematicStyle<'a> {
    pub palette: SchematicPalette,
    /// Preserve all detail for static captures.
    pub full_detail: bool,
    /// The reference designators of the selected components.
    pub selected: &'a [String],
    /// The name of the net to highlight.
    pub highlight_net: Option<&'a str>,
}

/// The view in which the whole sheet fits on the screen.
pub fn fitting<'a>(
    schematic: &Schematic,
    symbol_of: impl Fn(&str) -> Option<&'a Symbol>,
    view: Viewport,
) -> Camera {
    let mut bounds = Aabb::EMPTY;
    for instance in &schematic.symbols {
        if let Some(symbol) = symbol_of(&instance.symbol) {
            bounds = bounds.union(instance.bounds(symbol));
        }
    }
    if bounds == Aabb::EMPTY {
        return Camera::default();
    }
    Camera::fitting(bounds.inflated(FIT_MARGIN), view)
}

fn line(points: Vec<Screen>, closed: bool, color: Color) -> Item {
    Item {
        shape: Shape::Line { points, closed },
        color,
        source: None,
    }
}

/// The direction on the screen. **Screen y points down**, so up is negative.
fn on_screen(direction: (i8, i8)) -> (f64, f64) {
    (f64::from(direction.0), -f64::from(direction.1))
}

/// The position and alignment of text placed `offset` away from `at` in
/// `direction`.
fn text_past(at: Screen, direction: (i8, i8), offset: f64, size: f64) -> (Screen, LabelAlign) {
    let (dx, dy) = on_screen(direction);
    if direction.0 > 0 {
        (Screen::new(at.x + offset, at.y), LabelAlign::Left)
    } else if direction.0 < 0 {
        (Screen::new(at.x - offset, at.y), LabelAlign::Right)
    } else {
        // Text cannot be rotated. Vertically it is centred, and moved away by
        // half the text height more.
        (
            Screen::new(at.x + dx * offset, at.y + dy * (offset + size * 0.5)),
            LabelAlign::Center,
        )
    }
}

/// Builds the schematic.
///
/// `symbol_of` looks up the symbol itself from the **symbol name**, and
/// `value_of` the value (`100n`) from the **reference designator**. The value
/// is held by the component on the board, so it is not known here.
///
/// The nearer something is, the later it comes: frames → wires → components →
/// junctions → labels → marks → selection frames.
pub fn build<'a>(
    schematic: &Schematic,
    drawing: &Drawing,
    symbol_of: impl Fn(&str) -> Option<&'a Symbol>,
    value_of: impl Fn(&str) -> Option<String>,
    camera: &Camera,
    view: Viewport,
    style: &SchematicStyle<'_>,
) -> SchematicScene {
    let mut out = SchematicScene::default();
    let palette = &style.palette;
    let to = |at: Point| camera.to_screen(at, view);
    let scale = crate::symbol::px_per_mm(camera, view);
    let sizes = TextSizes::at(camera, view);
    // At overview scale the minimum font is wider than a typical IC pin pitch.
    // Keep electrical geometry and hit testing intact. Reveal details on zoom.
    let mut priorities = Vec::new();
    let overview = !style.full_detail && scale < 3.0 && schematic.symbols.len() >= 40;
    let net_color = |net: &str, normal: Color| {
        if style.highlight_net == Some(net) {
            palette.highlight
        } else {
            normal
        }
    };
    let rectangle =
        |bounds: Aabb| -> Vec<Screen> { bounds.corners().into_iter().map(to).collect() };

    // Block frames and titles
    for (title, frame) in block_frames(schematic, &symbol_of) {
        out.scene
            .items
            .push(line(rectangle(frame), true, palette.block_frame));
        let corner = to(Point::new(frame.min().x, frame.max().y));
        out.labels.push(SymbolLabel {
            text: title,
            at: Screen::new(
                corner.x + sizes.name * 0.4,
                corner.y - if overview { 7.0 } else { sizes.name * 0.7 },
            ),
            size_px: if overview { 10.0 } else { sizes.name },
            align: LabelAlign::Left,
            color: palette.block_title,
        });
    }

    if overview {
        priorities.resize(out.labels.len(), Priority::Title);
    }
    // Wires. **Drawn before the components** — so that the pin dots do not
    // hide the ends of the wires.
    for wire in &drawing.wires {
        let highlighted = style.highlight_net == Some(wire.net.as_str());
        out.scene.items.push(Item {
            shape: Shape::Stroke {
                points: wire.points.iter().map(|at| to(*at)).collect(),
                // when zoomed in, it thickens up to the same thickness as the symbol lines
                width_px: if overview && !highlighted {
                    1.0
                } else {
                    sizes.line.max(1.4) + if highlighted { 1.2 } else { 0.0 }
                },
            },
            color: net_color(&wire.net, palette.wire),
            source: None,
        });
    }

    // Components. What cannot be seen is not emitted.
    let visible = camera.visible(view).inflated(FIT_MARGIN);
    let mut selection_boxes: Vec<Aabb> = Vec::new();
    for instance in &schematic.symbols {
        let Some(symbol) = symbol_of(&instance.symbol) else {
            continue;
        };
        let bounds = instance.bounds(symbol);
        if !visible.intersects(bounds) {
            continue;
        }
        let selected = style.selected.contains(&instance.reference);
        if selected {
            selection_boxes.push(bounds);
        }
        let first_label = out.labels.len();
        push_instance(&mut out, instance, symbol, &to, palette, sizes, selected);
        if overview {
            out.labels.truncate(first_label);
        }
        push_reference(
            &mut out,
            instance,
            symbol,
            if overview {
                None
            } else {
                value_of(&instance.reference)
            },
            &to,
            palette,
            sizes,
        );
        if overview {
            priorities.resize(
                out.labels.len(),
                if selected {
                    Priority::Selected
                } else {
                    Priority::Reference
                },
            );
        }
    }

    // Junctions. **A crossing with no dot is not connected**, so they are drawn
    // after the wires, clearly.
    for joint in &drawing.junctions {
        // which net the junction belongs to is taken from the wire through that point
        let net = drawing
            .wires
            .iter()
            .find(|wire| wire.points.last() == Some(joint))
            .map(|wire| wire.net.as_str());
        out.scene.items.push(Item {
            shape: Shape::Disc {
                at: to(*joint),
                radius_px: (scale * 0.45).clamp(2.5, 6.0),
            },
            color: net.map_or(palette.junction, |net| net_color(net, palette.junction)),
            source: None,
        });
    }

    for label in &drawing.labels {
        push_net_label(&mut out, label, &to, palette, style, scale, sizes);
        if overview {
            priorities.resize(
                out.labels.len(),
                if style.highlight_net == Some(label.net.as_str()) {
                    Priority::Highlight
                } else {
                    Priority::Net
                },
            );
        }
    }

    // The × of unconnected pins
    let arm = (scale * 0.6).clamp(3.0, 8.0);
    for mark in &drawing.unconnected {
        let at = to(mark.at);
        for sign in [1.0, -1.0] {
            out.scene.items.push(line(
                vec![
                    Screen::new(at.x - arm, at.y - arm * sign),
                    Screen::new(at.x + arm, at.y + arm * sign),
                ],
                false,
                palette.unconnected,
            ));
        }
    }

    if overview {
        overview_labels(&mut out.labels, priorities);
    } else {
        drop_stacked_labels(&mut out.labels);
    }

    // Selection frames are nearest of all
    for bounds in selection_boxes {
        out.scene.items.push(line(
            rectangle(bounds.inflated(Nm::new(635_000))),
            true,
            palette.selection,
        ));
    }
    out
}

// Keep selected nets, sheet titles and references ahead of ordinary net names.
// Never move a label away from the pin it belongs to.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Priority {
    Highlight,
    Selected,
    Title,
    Reference,
    Net,
}

fn overview_labels(labels: &mut Vec<SymbolLabel>, priorities: Vec<Priority>) {
    assert_eq!(labels.len(), priorities.len());
    let mut ranked: Vec<_> = priorities.into_iter().zip(labels.drain(..)).collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut occupied: Vec<(f64, f64, f64, f64)> = Vec::new();
    for (rank, mut label) in ranked {
        label.size_px = label.size_px.max(if rank == Priority::Highlight {
            10.0
        } else {
            7.0
        });
        let width = label
            .text
            .chars()
            .map(|c| if c.is_ascii() { 0.65 } else { 1.0 })
            .sum::<f64>()
            * label.size_px;
        let left = label.at.x
            - match label.align {
                LabelAlign::Left => 0.,
                LabelAlign::Center => width / 2.,
                LabelAlign::Right => width,
            };
        let top = label.at.y - label.size_px / 2.;
        let right = left + width;
        let bottom = top + label.size_px;
        if occupied
            .iter()
            .any(|&(x, y, r, b)| left < r && right > x && top < b && bottom > y)
        {
            continue;
        }
        occupied.push((left - 1., top - 1., right + 1., bottom + 1.));
        labels.push(label);
    }
}

/// If the same text is stacked at the same place, keeps only one.
///
/// Power pins line up 5 `VDD`s side by side. The text is longer than the pin
/// spacing, so writing all of them overlaps and cannot be read. **For the same
/// word, being able to read one is enough.**
fn drop_stacked_labels(labels: &mut Vec<SymbolLabel>) {
    let mut kept: Vec<SymbolLabel> = Vec::with_capacity(labels.len());
    for label in labels.drain(..) {
        #[allow(clippy::cast_precision_loss, reason = "the character count is small")]
        let width = label.text.chars().count() as f64 * label.size_px * 0.62;
        let stacked = kept.iter().any(|other| {
            other.text == label.text
                && other.color == label.color
                && (other.at.y - label.at.y).abs() < label.size_px * 0.8
                && (other.at.x - label.at.x).abs() < width
        });
        if !stacked {
            kept.push(label);
        }
    }
    *labels = kept;
}

/// The body and pins of one component.
fn push_instance(
    out: &mut SchematicScene,
    instance: &SymbolInstance,
    symbol: &Symbol,
    to: &impl Fn(Point) -> Screen,
    palette: &SchematicPalette,
    sizes: TextSizes,
    selected: bool,
) {
    let body = if selected {
        palette.selection
    } else {
        palette.body
    };
    push_body(out, symbol, &|at| to(instance.transform(at)), sizes, body);
    // The `1` `2` of resistors and capacitors are not written. They only
    // overlap the wires and do not help the reader.
    let few = symbol.pins.len() <= 2;
    for pin in &symbol.pins {
        let unnamed = pin.name.is_empty() || pin.name == "~";
        push_pin(
            out,
            pin,
            to(instance.pin_position(pin)),
            to(instance.pin_body_end(pin)),
            &PinStyle {
                line: match pin.role {
                    PinRole::PowerIn | PinRole::PowerOut => palette.power_pin,
                    PinRole::NoConnect => palette.no_connect,
                    _ => palette.pin,
                },
                name: palette.pin_name,
                number: palette.pin_number,
                show_number: !(few && unnamed) && !symbol.hide_pin_numbers,
                show_name: !symbol.hide_pin_names,
            },
            sizes,
        );
    }
}

/// Reference designator and value. **Placed on the side with no pins** — so
/// that they do not overlap the wires.
fn push_reference(
    out: &mut SchematicScene,
    instance: &SymbolInstance,
    symbol: &Symbol,
    value: Option<String>,
    to: &impl Fn(Point) -> Screen,
    palette: &SchematicPalette,
    sizes: TextSizes,
) {
    let body = instance.body_bounds(symbol);
    let directions: Vec<(i8, i8)> = symbol
        .pins
        .iter()
        .map(|pin| instance.pin_direction(pin))
        .collect();
    let has_vertical = directions.iter().any(|d| d.1 != 0);
    let has_horizontal = directions.iter().any(|d| d.0 != 0);
    let size = sizes.name;
    let gap = size * 0.4;

    // (position of the designator, position of the value, alignment)
    let (reference_at, value_at, align) = if has_vertical && !has_horizontal {
        // Pins at top and bottom only. 2 rows on the right.
        let side = to(Point::new(body.max().x, body.center().y));
        (
            Screen::new(side.x + gap, side.y - size * 0.6),
            Screen::new(side.x + gap, side.y + size * 0.6),
            LabelAlign::Left,
        )
    } else if !has_vertical {
        // Pins at left and right only (or none). Designator above, value below.
        let top = to(Point::new(body.center().x, body.max().y));
        let bottom = to(Point::new(body.center().x, body.min().y));
        (
            Screen::new(top.x, top.y - gap - size * 0.5),
            Screen::new(bottom.x, bottom.y + gap + size * 0.5),
            LabelAlign::Center,
        )
    } else {
        // Pins on all four sides. Moved out past the top left and bottom left
        // corners, right-aligned.
        let top = to(Point::new(body.min().x, body.max().y));
        let bottom = to(Point::new(body.min().x, body.min().y));
        (
            Screen::new(top.x - gap, top.y - gap - size * 0.5),
            Screen::new(bottom.x - gap, bottom.y + gap + size * 0.5),
            LabelAlign::Right,
        )
    };
    out.labels.push(SymbolLabel {
        text: instance.reference.clone(),
        at: reference_at,
        size_px: size,
        align,
        color: palette.reference,
    });
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        out.labels.push(SymbolLabel {
            text: value,
            at: value_at,
            size_px: size,
            align,
            color: palette.value,
        });
    }
}

/// One label. GND is 3 lines, power is a horizontal bar, a signal is just the name.
fn push_net_label(
    out: &mut SchematicScene,
    label: &NetLabel,
    to: &impl Fn(Point) -> Screen,
    palette: &SchematicPalette,
    style: &SchematicStyle<'_>,
    scale: f64,
    sizes: TextSizes,
) {
    let normal = match label.kind {
        LabelKind::Signal => palette.label,
        LabelKind::Power => palette.power_label,
        LabelKind::Ground => palette.ground_label,
    };
    let color = if style.highlight_net == Some(label.net.as_str()) {
        palette.highlight
    } else {
        normal
    };
    let at = to(label.at);
    if label.anchor != label.at {
        out.scene
            .items
            .push(line(vec![to(label.anchor), at], false, color));
    }

    let (dx, dy) = on_screen(label.direction);
    // A bar at right angles to the direction
    let bar = |along: f64, half: f64| {
        let centre = Screen::new(at.x + dx * along, at.y + dy * along);
        line(
            vec![
                Screen::new(centre.x - dy * half, centre.y + dx * half),
                Screen::new(centre.x + dy * half, centre.y - dx * half),
            ],
            false,
            color,
        )
    };
    let unit = scale.max(2.0);
    let glyph = match label.kind {
        LabelKind::Signal => 0.0,
        LabelKind::Power => {
            out.scene.items.push(bar(0.0, unit * 1.3));
            0.0
        }
        LabelKind::Ground => {
            // 3 lines getting shorter. The usual GND symbol.
            for (step, half) in [(0.0, 1.5), (0.6, 1.0), (1.2, 0.5)] {
                out.scene.items.push(bar(unit * step, unit * half));
            }
            unit * 1.2
        }
    };
    // **GND is the symbol only.** The 3 lines already say GND, so writing the
    // name beside them only makes text overlap text along a row of decoupling
    // capacitors. When there are 2 kinds of GND they are told apart by name.
    if label.kind == LabelKind::Ground && label.net.eq_ignore_ascii_case("GND") {
        return;
    }
    let (text_at, align) = text_past(at, label.direction, glyph + sizes.name * 0.5, sizes.name);
    out.labels.push(SymbolLabel {
        text: label.net.clone(),
        at: text_at,
        size_px: sizes.name,
        align,
        color,
    });
}

// ── Hit testing ───────────────────────────────

/// The reference designator of the component at this point. `at` is in sheet
/// coordinates.
///
/// If components overlap, it returns the **smaller one**. This keeps a
/// resistor that got inside the bounds of a large IC from becoming impossible
/// to grab. For the same size, the one placed later (the nearer one).
pub fn pick<'a>(
    schematic: &Schematic,
    symbol_of: impl Fn(&str) -> Option<&'a Symbol>,
    at: Point,
    slop: Nm,
) -> Option<String> {
    let mut best: Option<(i128, &SymbolInstance)> = None;
    for instance in &schematic.symbols {
        let Some(symbol) = symbol_of(&instance.symbol) else {
            continue;
        };
        let bounds = instance.bounds(symbol);
        if !bounds.inflated(slop).contains(at) {
            continue;
        }
        let area = i128::from(bounds.width().as_nm()) * i128::from(bounds.height().as_nm());
        if best.is_none_or(|(smallest, _)| area <= smallest) {
            best = Some((area, instance));
        }
    }
    best.map(|(_, instance)| instance.reference.clone())
}

/// The distance to a vertical or horizontal segment (or the extent of a
/// label). `None` if farther than `slop`.
fn reach(span: Aabb, at: Point, slop: Nm) -> Option<Nm> {
    let dx = (span.min().x - at.x).max(at.x - span.max().x).max(Nm::ZERO);
    let dy = (span.min().y - at.y).max(at.y - span.max().y).max(Nm::ZERO);
    (dx <= slop && dy <= slop).then_some(dx + dy)
}

/// The name of the net at this point. Looks at wires and labels. The nearest one.
pub fn pick_net(drawing: &Drawing, at: Point, slop: Nm) -> Option<String> {
    let mut hits: Vec<(Nm, &str)> = Vec::new();
    for wire in &drawing.wires {
        let spans = wire
            .points
            .windows(2)
            .map(|pair| Aabb::from_corners(pair[0], pair[1]))
            // a wire between pins that touch each other has only 1 point
            .chain(wire.points.first().map(|only| Aabb::from_point(*only)));
        hits.extend(
            spans
                .filter_map(|span| reach(span, at, slop))
                .map(|distance| (distance, wire.net.as_str())),
        );
    }
    for label in &drawing.labels {
        // from the root to about where the label's symbol and the start of its text are
        let reach_to = Point::new(
            label.at.x + LABEL_REACH * i64::from(label.direction.0),
            label.at.y + LABEL_REACH * i64::from(label.direction.1),
        );
        hits.extend(
            reach(Aabb::from_corners(label.anchor, reach_to), at, slop)
                .map(|distance| (distance, label.net.as_str())),
        );
    }
    // For the same distance, the one that came first (wires before labels).
    // **Deterministic.**
    hits.into_iter()
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, net)| net.to_owned())
}

/// How far the hit area of a label extends from the point it is placed at.
const LABEL_REACH: Nm = Nm::new(3_810_000);

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_circuit::schematic::{LayoutOptions, auto_layout, derive};
    use copperweft_geom::Contour;
    use copperweft_model::{Net, NetPin, NetRole, Netlist, PinRef, SymbolPin};
    use copperweft_units::{Angle, mm};

    #[test]
    fn overview_reserves_space_for_the_highlighted_net() {
        let style = SchematicStyle::default();
        let label = |text: &str, x, color| SymbolLabel {
            text: text.into(),
            at: Screen::new(x, 20.),
            align: LabelAlign::Right,
            size_px: 4.5,
            color,
        };
        let mut labels = vec![
            label("R12", 32., style.palette.reference),
            label("CLK", 36., style.palette.highlight),
            label("DATA", 150., style.palette.label),
        ];
        overview_labels(
            &mut labels,
            vec![Priority::Reference, Priority::Highlight, Priority::Net],
        );
        assert_eq!(
            labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["CLK", "DATA"]
        );
        assert_eq!(labels[0].at.x, 36.);
    }

    fn mmv(text: &str) -> Nm {
        mm(text).expect("literal")
    }

    fn p(x: &str, y: &str) -> Point {
        Point::new(mmv(x), mmv(y))
    }

    fn view() -> Viewport {
        Viewport::new(800.0, 600.0)
    }

    fn ic() -> Symbol {
        let left = |number: &str, name: &str, role, y: &str| {
            SymbolPin::new(number, name, role).at(p("-10.16", y), Angle::from_deg(0), mmv("2.54"))
        };
        let right = |number: &str, name: &str, role, y: &str| {
            SymbolPin::new(number, name, role).at(p("10.16", y), Angle::from_deg(180), mmv("2.54"))
        };
        Symbol {
            graphics: vec![Contour::from_aabb(Aabb::from_corners(
                p("-7.62", "-5.08"),
                p("7.62", "5.08"),
            ))],
            pins: vec![
                left("1", "LED", PinRole::Output, "2.54"),
                left("2", "IN", PinRole::Input, "0"),
                left("3", "NC", PinRole::NoConnect, "-2.54"),
                right("4", "VDD", PinRole::PowerIn, "2.54"),
                right("5", "GND", PinRole::PowerIn, "0"),
                right("6", "P1", PinRole::Bidirectional, "-2.54"),
            ],
            ..Symbol::new("MCU")
        }
    }

    fn two_pin(name: &str) -> Symbol {
        Symbol {
            graphics: vec![Contour::from_aabb(Aabb::from_corners(
                p("-1.016", "-2.54"),
                p("1.016", "2.54"),
            ))],
            pins: vec![
                SymbolPin::new("1", "~", PinRole::Passive).at(
                    p("0", "3.81"),
                    Angle::from_deg(270),
                    mmv("1.27"),
                ),
                SymbolPin::new("2", "~", PinRole::Passive).at(
                    p("0", "-3.81"),
                    Angle::from_deg(90),
                    mmv("1.27"),
                ),
            ],
            ..Symbol::new(name)
        }
    }

    /// A circuit in which an MCU lights an LED through a resistor, and its schematic.
    struct Fixture {
        symbols: Vec<Symbol>,
        schematic: Schematic,
        drawing: Drawing,
    }

    impl Fixture {
        fn new() -> Self {
            let symbols = vec![ic(), two_pin("R"), two_pin("LED"), two_pin("C")];
            let net = |name: &str, role, pins: &[(&str, &str)]| {
                Net::new(name).with_role(role).with_pins(
                    pins.iter()
                        .map(|(reference, pad)| NetPin::new(PinRef::new(*reference, *pad))),
                )
            };
            let mut netlist = Netlist::new();
            netlist.add(net(
                "GND",
                NetRole::Ground,
                &[("U1", "5"), ("D1", "2"), ("C1", "2")],
            ));
            netlist.add(net("VDD", NetRole::Power, &[("U1", "4"), ("C1", "1")]));
            netlist.add(net(
                "LED_DRV",
                NetRole::Digital,
                &[("U1", "1"), ("R1", "1")],
            ));
            netlist.add(net("LED_A", NetRole::Unknown, &[("R1", "2"), ("D1", "1")]));
            netlist.add(net("SENSE", NetRole::AnalogSense, &[("U1", "2")]));

            let of_reference = |reference: &str| {
                let name = match reference.chars().next()? {
                    'U' => "MCU",
                    'R' => "R",
                    'D' => "LED",
                    _ => "C",
                };
                symbols.iter().find(|s| s.name == name).map(|s| (s, None))
            };
            let schematic = auto_layout(
                &netlist,
                of_reference,
                &Schematic::new(),
                &LayoutOptions::default(),
            );
            let drawing = derive(&schematic, &netlist, |name| {
                symbols.iter().find(|s| s.name == name)
            });
            Self {
                symbols,
                schematic,
                drawing,
            }
        }

        fn symbol(&self, name: &str) -> Option<&Symbol> {
            self.symbols.iter().find(|symbol| symbol.name == name)
        }

        fn camera(&self) -> Camera {
            fitting(&self.schematic, |name| self.symbol(name), view())
        }

        fn build(&self, style: &SchematicStyle<'_>) -> SchematicScene {
            build(
                &self.schematic,
                &self.drawing,
                |name| self.symbol(name),
                |reference| (reference == "R1").then(|| "330".to_owned()),
                &self.camera(),
                view(),
                style,
            )
        }

        fn centre_of(&self, reference: &str) -> Point {
            let instance = self.schematic.get(reference).expect("instance");
            instance
                .bounds(self.symbol(&instance.symbol).expect("symbol"))
                .center()
        }
    }

    fn colours(scene: &SchematicScene) -> Vec<Color> {
        scene.scene.items.iter().map(|item| item.color).collect()
    }

    #[test]
    fn overview_keeps_wires_and_restores_detail_on_zoom() {
        let mut f = Fixture::new();
        for i in 0..40 {
            f.schematic
                .symbols
                .push(SymbolInstance::new(format!("X{i}"), "R", p("900", "900")));
        }
        let center = f.centre_of("R1");
        let render = |nm_per_px, full_detail| {
            build(
                &f.schematic,
                &f.drawing,
                |name| f.symbol(name),
                |_| Some("330".into()),
                &Camera::new(center, nm_per_px),
                view(),
                &SchematicStyle {
                    full_detail,
                    selected: &["R1".into()],
                    ..Default::default()
                },
            )
        };
        let overview = render(500_000, false);
        assert!(overview.labels.iter().any(|l| l.text == "R1"));
        assert!(render(500_000, true).labels.iter().any(|l| l.text == "330"));
        let zoom = render(100_000, false);
        assert!(!overview.labels.iter().any(|l| l.text == "330"));
        assert!(zoom.labels.iter().any(|l| l.text == "330"));
        let wires = |scene: &SchematicScene| {
            scene
                .scene
                .items
                .iter()
                .filter(|i| i.color == SchematicPalette::default().wire)
                .count()
        };
        assert!(wires(&overview) > 0);
        assert_eq!(wires(&overview), wires(&zoom));
    }

    #[test]
    fn the_scene_holds_bodies_wires_and_text() {
        let fixture = Fixture::new();
        let built = fixture.build(&SchematicStyle::default());
        assert!(!built.is_empty());
        let palette = SchematicPalette::default();
        let strokes = built
            .scene
            .items
            .iter()
            .filter(|item| matches!(item.shape, Shape::Stroke { .. }))
            .count();
        assert_eq!(strokes, fixture.drawing.wires.len(), "one stroke per wire");
        assert!(strokes >= 2);
        let seen = colours(&built);
        assert!(seen.contains(&palette.body));
        assert!(seen.contains(&palette.power_pin));
        assert!(seen.contains(&palette.block_frame));
        assert!(seen.contains(&palette.ground_label));
        assert!(
            seen.contains(&palette.unconnected),
            "no × for the unconnected pin"
        );
    }

    /// ★ Every reference designator comes out as text. **Without the designators
    /// it cannot be matched against the board.**
    #[test]
    fn every_reference_appears_among_the_labels() {
        let fixture = Fixture::new();
        let built = fixture.build(&SchematicStyle::default());
        let texts: Vec<&str> = built.labels.iter().map(|l| l.text.as_str()).collect();
        // the block title is "U1" too, so look at presence, not count
        for reference in ["U1", "R1", "D1", "C1"] {
            assert!(texts.contains(&reference), "{reference}: {texts:?}");
        }
        assert!(texts.contains(&"330"), "no value");
        assert!(texts.contains(&"GND"), "no GND label");
        assert!(texts.contains(&"VDD"), "no pin name");
        assert!(texts.contains(&"SENSE"), "no label for the 1-pin net");
    }

    /// Pin numbers of a resistor are not written. Pin numbers of an IC are.
    #[test]
    fn pin_numbers_of_unnamed_two_pin_parts_are_left_out() {
        let fixture = Fixture::new();
        let built = fixture.build(&SchematicStyle::default());
        let count = |text: &str| built.labels.iter().filter(|l| l.text == text).count();
        assert_eq!(count("6"), 1, "pin 6 of the IC");
        assert_eq!(
            count("1"),
            1,
            "only pin 1 of the IC. Pin 1 of the resistor or the LED is not written"
        );
    }

    /// ★ Selecting changes the colour.
    #[test]
    fn selecting_a_symbol_changes_its_colour() {
        let fixture = Fixture::new();
        let palette = SchematicPalette::default();
        let plain = fixture.build(&SchematicStyle::default());
        assert!(!colours(&plain).contains(&palette.selection));

        let selected = ["R1".to_owned()];
        let picked = fixture.build(&SchematicStyle {
            selected: &selected,
            ..SchematicStyle::default()
        });
        let count = colours(&picked)
            .into_iter()
            .filter(|color| *color == palette.selection)
            .count();
        assert_eq!(count, 2, "the body, and the selection frame");
        assert_eq!(picked.scene.len(), plain.scene.len() + 1, "one more frame");
    }

    /// ★ Highlighting a net changes the colour of only its wires and labels.
    #[test]
    fn highlighting_a_net_recolours_its_wires_and_labels() {
        let fixture = Fixture::new();
        let palette = SchematicPalette::default();
        let wired = fixture.build(&SchematicStyle {
            highlight_net: Some("LED_A"),
            ..SchematicStyle::default()
        });
        let highlighted: Vec<&Item> = wired
            .scene
            .items
            .iter()
            .filter(|item| item.color == palette.highlight)
            .collect();
        assert_eq!(highlighted.len(), 1);
        assert!(matches!(highlighted[0].shape, Shape::Stroke { .. }));

        let labelled = fixture.build(&SchematicStyle {
            highlight_net: Some("GND"),
            ..SchematicStyle::default()
        });
        // GND is the symbol only; the name is not written. The lines of the
        // symbol take the highlight colour
        assert!(
            labelled
                .labels
                .iter()
                .all(|l| !(l.text == "GND" && l.color == palette.highlight))
        );
        assert!(
            labelled
                .scene
                .items
                .iter()
                .filter(|item| item.color == palette.highlight)
                .count()
                >= 3
        );
        assert!(!colours(&labelled).contains(&palette.ground_label));
    }

    /// ★ Clicking the middle of a component gets that component. Empty space
    /// gets nothing.
    #[test]
    fn pick_finds_the_symbol_under_the_point_and_nothing_in_empty_space() {
        let fixture = Fixture::new();
        let slop = mmv("0.5");
        for reference in ["U1", "R1", "D1", "C1"] {
            assert_eq!(
                pick(
                    &fixture.schematic,
                    |name| fixture.symbol(name),
                    fixture.centre_of(reference),
                    slop
                )
                .as_deref(),
                Some(reference)
            );
        }
        assert_eq!(
            pick(
                &fixture.schematic,
                |name| fixture.symbol(name),
                p("-500", "500"),
                slop
            ),
            None
        );
    }

    /// If they overlap, the smaller one. **So that something lying under a large
    /// component can be grabbed.**
    #[test]
    fn pick_prefers_the_smaller_symbol_when_two_overlap() {
        let mut fixture = Fixture::new();
        let centre = fixture.centre_of("U1");
        fixture.schematic.get_mut("R1").expect("R1").at = centre;
        assert_eq!(
            pick(
                &fixture.schematic,
                |name| fixture.symbol(name),
                centre,
                Nm::ZERO
            )
            .as_deref(),
            Some("R1")
        );
    }

    /// ★ Clicking on a wire gets that net. A label gets it too.
    #[test]
    fn pick_net_finds_a_wire_and_a_label() {
        let fixture = Fixture::new();
        let slop = mmv("0.5");
        let wire = fixture
            .drawing
            .wires
            .iter()
            .find(|wire| wire.net == "LED_A")
            .expect("wire");
        let on_wire = wire.points[0].midpoint(wire.points[1]);
        assert_eq!(
            pick_net(&fixture.drawing, on_wire, slop).as_deref(),
            Some("LED_A")
        );

        let label = fixture
            .drawing
            .labels
            .iter()
            .find(|label| label.net == "SENSE")
            .expect("label");
        assert_eq!(
            pick_net(&fixture.drawing, label.at, slop).as_deref(),
            Some("SENSE")
        );
        assert_eq!(pick_net(&fixture.drawing, p("-500", "500"), slop), None);
    }

    #[test]
    fn an_empty_schematic_builds_nothing_and_fits_to_a_default_view() {
        let empty = Schematic::new();
        assert_eq!(fitting(&empty, |_| None, view()), Camera::default());
        let built = build(
            &empty,
            &Drawing::default(),
            |_| None,
            |_| None,
            &Camera::default(),
            view(),
            &SchematicStyle::default(),
        );
        assert!(built.is_empty());
    }

    /// The whole sheet fits on the screen.
    #[test]
    fn the_fitting_view_shows_every_symbol() {
        let fixture = Fixture::new();
        let visible = fixture.camera().visible(view());
        for instance in &fixture.schematic.symbols {
            let bounds = instance.bounds(fixture.symbol(&instance.symbol).expect("symbol"));
            assert!(visible.contains_aabb(bounds), "{}", instance.reference);
        }
    }

    /// The GND symbol is 3 bars lined up in the direction of the label.
    #[test]
    fn a_ground_label_is_drawn_as_three_bars() {
        let fixture = Fixture::new();
        let palette = SchematicPalette::default();
        let built = fixture.build(&SchematicStyle::default());
        let grounds = fixture
            .drawing
            .labels
            .iter()
            .filter(|label| label.kind == LabelKind::Ground)
            .count();
        let lines = built
            .scene
            .items
            .iter()
            .filter(|item| item.color == palette.ground_label)
            .count();
        assert_eq!(lines, grounds * 4, "1 lead line + 3 bars");
    }
}
