//! Builds a symbol for the screen.
//!
//! # Why it is separate from the board
//!
//! The board draws **the shape of the copper**. A symbol draws **the
//! arrangement of the pins**. Scale and colour mean different things, so it
//! does not go through the same [`build`](crate::build).
//!
//! # Text is not drawn here
//!
//! A [`Scene`] holds only lines and fills. For the pin names of a schematic,
//! **being readable** is everything, so they are left to the window's text
//! drawing instead of glyphs written with lines.
//!
//! But **what goes where, aligned how** is decided here ([`SymbolLabel`]).
//! The window only puts it at the position it receives — no decisions are
//! placed in the window (DESIGN.md, "The window").
//!
//! # How a pin is taken
//!
//! [`SymbolPin::at`] is **the side a wire connects to**, and
//! [`SymbolPin::body_end`] the side that touches the body. The name goes on
//! the body side, the number on the line.
//! **A name written on the connecting side overlaps the connected wire and
//! cannot be read.**

use copperweft_geom::{Aabb, Point};
use copperweft_model::{PinRole, Symbol, SymbolFill, SymbolPin};
use copperweft_view::{Camera, Screen, Viewport};

use crate::{Color, Item, Scene, Shape};

/// The alignment of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelAlign {
    /// The position is the left edge of the text.
    Left,
    /// The position is the right edge of the text.
    Right,
    /// The position is the centre of the text.
    Center,
}

/// One piece of text placed on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolLabel {
    pub text: String,
    pub at: Screen,
    pub size_px: f64,
    pub align: LabelAlign,
    pub color: Color,
}

/// The built result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SymbolScene {
    /// Lines and dots.
    pub scene: Scene,
    /// Text. **The window draws it.**
    pub labels: Vec<SymbolLabel>,
}

impl SymbolScene {
    pub fn is_empty(&self) -> bool {
        self.scene.is_empty() && self.labels.is_empty()
    }
}

/// Colours. **They differ by role** — if power and a plain signal cannot be
/// told apart, a forgotten power connection is not found by eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SymbolPalette {
    pub body: Color,
    pub pin: Color,
    pub power_pin: Color,
    /// A pin that must not be connected.
    pub no_connect: Color,
    pub pin_name: Color,
    pub pin_number: Color,
}

impl Default for SymbolPalette {
    fn default() -> Self {
        Self {
            body: Color::rgb(0x7a, 0x3b, 0x3b),
            pin: Color::rgb(0x9e, 0x2b, 0x2b),
            power_pin: Color::rgb(0xd9, 0x7b, 0x1f),
            no_connect: Color::rgb(0x8a, 0x8a, 0x8a),
            pin_name: Color::rgb(0x1f, 0x4f, 0x8a),
            pin_number: Color::rgb(0x5a, 0x5a, 0x5a),
        }
    }
}

/// The colour of this pin.
fn pin_color(role: PinRole, palette: &SymbolPalette) -> Color {
    match role {
        PinRole::PowerIn | PinRole::PowerOut => palette.power_pin,
        PinRole::NoConnect => palette.no_connect,
        _ => palette.pin,
    }
}

/// The view in which the symbol fits on the screen.
pub fn fitting(symbol: &Symbol, view: Viewport) -> Camera {
    let bounds = symbol.bounds();
    if bounds == Aabb::EMPTY {
        return Camera::default();
    }
    // Leave a little margin. **A tight fit cuts off the pin names.**
    Camera::fitting(
        bounds.inflated(bounds.width().max(bounds.height()) / 6),
        view,
    )
}

/// How many pixels 1mm is on the screen.
pub(crate) fn px_per_mm(camera: &Camera, view: Viewport) -> f64 {
    let a = camera.to_screen(copperweft_geom::Point::ORIGIN, view);
    let b = camera.to_screen(
        copperweft_geom::Point::new(
            copperweft_units::Nm::new(1_000_000),
            copperweft_units::Nm::ZERO,
        ),
        view,
    );
    (b.x - a.x).abs()
}

/// Text sizes. **They follow the scale** — fixed, the text becomes tiny when
/// zoomed in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextSizes {
    pub(crate) name: f64,
    pub(crate) number: f64,
    /// How many pixels 1mm is. Decides the thickness of the lines of the
    /// graphics and the size of the text inside.
    pub(crate) scale: f64,
    /// The thickness of a line with no thickness given.
    pub(crate) line: f64,
}

/// The thickness (mm) of a line with no thickness given. The default of
/// KiCad schematics (6 mil).
const DEFAULT_LINE_MM: f64 = 0.1524;

/// One line. **A 1px hairline while thin, a line with thickness when zoomed
/// in.**
///
/// Always using a line with thickness makes lines under 1px patchy when the
/// whole thing is fitted.
pub(crate) fn stroke_item(
    mut points: Vec<Screen>,
    closed: bool,
    width_px: f64,
    color: Color,
) -> Item {
    let shape = if width_px < 1.5 {
        Shape::Line { points, closed }
    } else {
        if closed
            && points.len() >= 3
            && let Some(first) = points.first().copied()
        {
            points.push(first);
        }
        Shape::Stroke { points, width_px }
    };
    Item {
        shape,
        color,
        source: None,
    }
}

/// The body of a symbol: fills, lines, and the text inside. `to` goes from
/// symbol coordinates to the screen.
///
/// The view of a single symbol and the schematic **draw it the same way**
/// (for the same reason as the pins).
pub(crate) fn push_body(
    out: &mut SymbolScene,
    symbol: &Symbol,
    to: &impl Fn(Point) -> Screen,
    sizes: TextSizes,
    color: Color,
) {
    // **Fills first, lines after.** Drawn in order, the fill of a box that
    // comes later hides the lines before it
    for (index, contour) in symbol.graphics.iter().enumerate() {
        let style = symbol.style(index);
        if style.fill == SymbolFill::None || style.open || contour.len() < 3 {
            continue;
        }
        let triangles: Vec<[Screen; 3]> =
            copperweft_geom::triangulate(&copperweft_geom::Polygon::new(contour.clone()))
                .into_iter()
                .map(|triangle| triangle.map(to))
                .collect();
        if triangles.is_empty() {
            continue;
        }
        out.scene.items.push(Item {
            shape: Shape::Fill { triangles },
            color: match style.fill {
                SymbolFill::Outline => color,
                // A fill in the background colour. Made **faint enough to read
                // the lines and text on top of it**
                _ => color.faded(34),
            },
            source: None,
        });
    }
    for (index, contour) in symbol.graphics.iter().enumerate() {
        let points: Vec<Screen> = contour.points().iter().map(|at| to(*at)).collect();
        if points.len() < 2 {
            continue;
        }
        let style = symbol.style(index);
        let width = if style.width.is_zero() {
            sizes.line
        } else {
            (style.width.to_f64(copperweft_units::Unit::Mm) * sizes.scale).max(1.0)
        };
        out.scene
            .items
            .push(stroke_item(points, !style.open, width, color));
    }
    for text in &symbol.texts {
        out.labels.push(SymbolLabel {
            text: text.text.clone(),
            at: to(text.at),
            size_px: (text.size.to_f64(copperweft_units::Unit::Mm) * sizes.scale).clamp(4.0, 40.0),
            align: LabelAlign::Center,
            color,
        });
    }
}

impl TextSizes {
    pub(crate) fn at(camera: &Camera, view: Viewport) -> Self {
        let scale = px_per_mm(camera, view);
        Self {
            // **The lower bound leans towards "squashed but not overlapping".**
            // Keeping the text at a readable size on a schematic fitted whole
            // makes it overlap the neighbouring text and it cannot be read
            // anyway. Zoomed in, it can be read.
            name: (scale * 1.5).clamp(4.5, 22.0),
            number: (scale * 1.1).clamp(4.0, 16.0),
            scale,
            line: (scale * DEFAULT_LINE_MM).max(1.0),
        }
    }
}

/// How one pin is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PinStyle {
    pub(crate) line: Color,
    pub(crate) name: Color,
    pub(crate) number: Color,
    /// Whether to write the number. Some numbers, like the `1` `2` of a
    /// resistor, do not help the reader even when written.
    pub(crate) show_number: bool,
    /// Whether to write the name. Not written if the symbol says to hide it.
    pub(crate) show_name: bool,
}

/// Places one pin. `tip` is the side a wire connects to, `body` the side that
/// touches the body (both in screen coordinates).
///
/// The view of a single symbol and the schematic **draw it the same way**.
/// Written separately, how a pin looks would drift between the part picker
/// and the schematic.
pub(crate) fn push_pin(
    out: &mut SymbolScene,
    pin: &SymbolPin,
    tip: Screen,
    body: Screen,
    style: &PinStyle,
    sizes: TextSizes,
) {
    out.scene
        .items
        .push(stroke_item(vec![tip, body], false, sizes.line, style.line));
    // A dot on the connecting side. **It shows where the wire comes.**
    out.scene.items.push(Item {
        shape: Shape::Disc {
            at: tip,
            radius_px: 2.0,
        },
        color: style.line,
        source: None,
    });

    // A hidden pin is the line only. Neither name nor number is written
    let named = style.show_name && !pin.hidden && !pin.name.is_empty() && pin.name != "~";
    let numbered = style.show_number && !pin.hidden;
    let gap = sizes.name * 0.4;
    // Text cannot be rotated. For a vertical pin, the name is placed centred
    // past the body end.
    let vertical = (body.y - tip.y).abs() > (body.x - tip.x).abs();
    if vertical {
        let inwards = if body.y >= tip.y { 1.0 } else { -1.0 };
        if named {
            out.labels.push(SymbolLabel {
                text: pin.name.clone(),
                at: Screen::new(body.x, body.y + inwards * (gap + sizes.name * 0.5)),
                size_px: sizes.name,
                align: LabelAlign::Center,
                color: style.name,
            });
        }
        if numbered {
            // The number goes left of the line. Written on the line it
            // overlaps the line.
            out.labels.push(SymbolLabel {
                text: pin.number.clone(),
                at: Screen::new(tip.x - sizes.number * 0.4, f64::midpoint(tip.y, body.y)),
                size_px: sizes.number,
                align: LabelAlign::Right,
                color: style.number,
            });
        }
        return;
    }

    // The name is on the body side. If the line extends right the text goes
    // further right, if left then left.
    let rightwards = body.x >= tip.x;
    if named {
        out.labels.push(SymbolLabel {
            text: pin.name.clone(),
            at: Screen::new(
                if rightwards {
                    body.x + gap
                } else {
                    body.x - gap
                },
                body.y,
            ),
            size_px: sizes.name,
            align: if rightwards {
                LabelAlign::Left
            } else {
                LabelAlign::Right
            },
            color: style.name,
        });
    }
    if numbered {
        // The number goes above the line, in the middle.
        out.labels.push(SymbolLabel {
            text: pin.number.clone(),
            at: Screen::new(
                f64::midpoint(tip.x, body.x),
                f64::midpoint(tip.y, body.y) - sizes.number * 0.6,
            ),
            size_px: sizes.number,
            align: LabelAlign::Center,
            color: style.number,
        });
    }
}

/// Builds a symbol.
pub fn build(
    symbol: &Symbol,
    camera: &Camera,
    view: Viewport,
    palette: &SymbolPalette,
) -> SymbolScene {
    let mut out = SymbolScene::default();
    let to = |at| camera.to_screen(at, view);

    let sizes = TextSizes::at(camera, view);
    push_body(&mut out, symbol, &to, sizes, palette.body);
    for pin in &symbol.pins {
        push_pin(
            &mut out,
            pin,
            to(pin.at),
            to(pin.body_end()),
            &PinStyle {
                line: pin_color(pin.role, palette),
                name: palette.pin_name,
                number: palette.pin_number,
                show_number: !symbol.hide_pin_numbers,
                show_name: !symbol.hide_pin_names,
            },
            sizes,
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Contour, Point};
    use copperweft_units::{Angle, Nm, mm};

    fn mmv(text: &str) -> Nm {
        mm(text).expect("literal")
    }

    fn view() -> Viewport {
        Viewport::new(400.0, 300.0)
    }

    /// A symbol with a frame and one pin on each of the left and right.
    fn a_symbol() -> Symbol {
        Symbol {
            graphics: vec![Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                Point::new(mmv("2.54"), mmv("-5")),
                Point::new(mmv("15"), mmv("2.54")),
            ))],
            pins: vec![
                // The left pin. Extends from at towards +x and touches the frame
                SymbolPin::new("1", "VDD", PinRole::PowerIn).at(
                    Point::new(Nm::ZERO, Nm::ZERO),
                    Angle::from_deg(0),
                    mmv("2.54"),
                ),
                // The right pin. Extends from at towards -x
                SymbolPin::new("2", "OUT", PinRole::Output).at(
                    Point::new(mmv("17.54"), mmv("-2.54")),
                    Angle::from_deg(180),
                    mmv("2.54"),
                ),
            ],
            ..Symbol::new("PART")
        }
    }

    /// ★ The names and numbers of pins the symbol says to "hide" are not drawn.
    #[test]
    fn hidden_pin_names_and_numbers_are_not_drawn() {
        let camera = fitting(&a_symbol(), view());
        let texts = |symbol: &Symbol| -> Vec<String> {
            build(symbol, &camera, view(), &SymbolPalette::default())
                .labels
                .into_iter()
                .map(|label| label.text)
                .collect()
        };
        assert_eq!(texts(&a_symbol()).len(), 4, "2 names and 2 numbers");
        let quiet = Symbol {
            hide_pin_names: true,
            ..a_symbol()
        };
        assert_eq!(texts(&quiet), ["1", "2"]);
        let bare = Symbol {
            hide_pin_numbers: true,
            ..quiet
        };
        assert!(texts(&bare).is_empty());
    }

    /// ★ Fills are emitted before lines. An open line is not closed. Thickness
    /// follows the scale.
    #[test]
    fn fills_come_first_and_open_lines_stay_open() {
        use copperweft_model::{GraphicStyle, SymbolFill, SymbolText};
        let at = |x: &str, y: &str| Point::new(mmv(x), mmv(y));
        let symbol = Symbol {
            graphics: vec![
                Contour::from_points([at("0", "0"), at("4", "4"), at("8", "0")]),
                Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                    at("0", "-6"),
                    at("8", "6"),
                )),
            ],
            styles: vec![
                GraphicStyle {
                    open: true,
                    width: mmv("0.5"),
                    fill: SymbolFill::None,
                },
                GraphicStyle {
                    open: false,
                    width: Nm::ZERO,
                    fill: SymbolFill::Background,
                },
            ],
            texts: vec![SymbolText {
                text: "+".into(),
                at: at("4", "-3"),
                size: mmv("1.27"),
            }],
            ..Symbol::new("PART")
        };
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());
        let scale = px_per_mm(&camera, view());
        assert!(scale > 10.0, "premise of the test: zoomed in ({scale})");

        let shapes: Vec<&Shape> = built.scene.items.iter().map(|item| &item.shape).collect();
        assert!(matches!(shapes[0], Shape::Fill { triangles } if triangles.len() == 2));
        assert!(
            built.scene.items[0].color.a < 255,
            "the background fill is faint"
        );
        // An open line stays at 3 points (no closing point is added). The
        // thickness is 0.5mm's worth
        match shapes[1] {
            Shape::Stroke { points, width_px } => {
                assert_eq!(points.len(), 3);
                assert!((width_px - 0.5 * scale).abs() < 1e-6);
            }
            other => panic!("not a stroke: {other:?}"),
        }
        // A closed box is 5 points, returning to the start. The thickness is the default
        match shapes[2] {
            Shape::Stroke { points, width_px } => {
                assert_eq!(points.len(), 5);
                assert!((width_px - 0.1524 * scale).abs() < 1e-6);
            }
            other => panic!("not a stroke: {other:?}"),
        }
        assert_eq!(built.labels.len(), 1);
        assert_eq!(built.labels[0].text, "+");
    }

    /// ★ A hidden pin is drawn as the line only. Neither name nor number is written.
    #[test]
    fn a_hidden_pin_is_drawn_without_text() {
        let mut symbol = a_symbol();
        symbol.pins[1].hidden = true;
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());
        let texts: Vec<&str> = built.labels.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["VDD", "1"]);
        let discs = built
            .scene
            .items
            .iter()
            .filter(|item| matches!(item.shape, Shape::Disc { .. }))
            .count();
        assert_eq!(discs, 2, "the connecting dot is emitted for both");
    }

    #[test]
    fn the_body_end_of_a_pin_follows_its_direction() {
        let symbol = a_symbol();
        assert_eq!(
            symbol.pins[0].body_end(),
            Point::new(mmv("2.54"), Nm::ZERO),
            "0 degrees is +x"
        );
        assert_eq!(
            symbol.pins[1].body_end(),
            Point::new(mmv("15"), mmv("-2.54")),
            "180 degrees is -x"
        );
    }

    #[test]
    fn the_bounds_cover_the_body_and_every_pin() {
        let bounds = a_symbol().bounds();
        assert_eq!(bounds.min().x, Nm::ZERO, "out to the tip of the left pin");
        assert_eq!(
            bounds.max().x,
            mmv("17.54"),
            "out to the tip of the right pin"
        );
    }

    /// ★ The graphics and the pins come out as lines.
    #[test]
    fn the_body_and_the_pins_become_lines() {
        let symbol = a_symbol();
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());

        let lines = built
            .scene
            .items
            .iter()
            .filter(|item| matches!(item.shape, Shape::Line { .. } | Shape::Stroke { .. }))
            .count();
        assert_eq!(lines, 3, "1 frame + 2 pins");
        let discs = built
            .scene
            .items
            .iter()
            .filter(|item| matches!(item.shape, Shape::Disc { .. }))
            .count();
        assert_eq!(discs, 2, "one dot on the connecting side per pin");
    }

    /// ★ The names and numbers of the pins come out with their positions.
    #[test]
    fn every_pin_gets_a_name_and_a_number_label() {
        let symbol = a_symbol();
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());

        let texts: Vec<&str> = built.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"VDD"), "{texts:?}");
        assert!(texts.contains(&"OUT"), "{texts:?}");
        assert!(texts.contains(&"1"), "{texts:?}");
        assert!(texts.contains(&"2"), "{texts:?}");
    }

    /// ★ The name goes on the body side. **On the connecting side it overlaps
    /// the connected wire.**
    #[test]
    fn a_pin_name_sits_on_the_body_side_not_the_wire_side() {
        let symbol = a_symbol();
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());
        let to = |at| camera.to_screen(at, view());

        let vdd = built.labels.iter().find(|l| l.text == "VDD").expect("VDD");
        // The left pin extends right, so the name is right of the connecting side (x=0)
        assert!(
            vdd.at.x > to(Point::new(Nm::ZERO, Nm::ZERO)).x,
            "the name is on the wire side"
        );
        assert_eq!(vdd.align, LabelAlign::Left);

        let out = built.labels.iter().find(|l| l.text == "OUT").expect("OUT");
        // The right pin extends left, so the name is left of the connecting
        // side, and right-aligned
        assert!(out.at.x < to(Point::new(mmv("17.54"), mmv("-2.54"))).x);
        assert_eq!(out.align, LabelAlign::Right);
    }

    /// ★ Power pins get a different colour. **If they cannot be told apart, a
    /// forgotten connection goes unnoticed.**
    #[test]
    fn power_pins_are_drawn_in_their_own_colour() {
        let symbol = a_symbol();
        let camera = fitting(&symbol, view());
        let palette = SymbolPalette::default();
        let built = build(&symbol, &camera, view(), &palette);

        let colors: Vec<Color> = built
            .scene
            .items
            .iter()
            .filter(|item| matches!(item.shape, Shape::Disc { .. }))
            .map(|item| item.color)
            .collect();
        assert!(colors.contains(&palette.power_pin), "no power colour");
        assert!(colors.contains(&palette.pin), "no plain pin colour");
    }

    #[test]
    fn a_symbol_with_nothing_in_it_builds_nothing() {
        let symbol = Symbol::new("EMPTY");
        let camera = fitting(&symbol, view());
        assert!(build(&symbol, &camera, view(), &SymbolPalette::default()).is_empty());
    }

    /// No text is emitted for a pin with no name (`~`). **KiCad's way of writing
    /// "no name".**
    #[test]
    fn an_unnamed_pin_gets_no_name_label() {
        let symbol = Symbol::new("P").with_pins([SymbolPin::new("1", "~", PinRole::Passive).at(
            Point::ORIGIN,
            Angle::from_deg(0),
            mmv("2.54"),
        )]);
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());
        assert_eq!(built.labels.len(), 1, "the number only");
        assert_eq!(built.labels[0].text, "1");
    }

    /// The name of a vertical pin is centred past the body end. **With the
    /// horizontal rule it would overlap the line.**
    #[test]
    fn a_vertical_pin_puts_its_name_past_the_body_end() {
        let symbol = Symbol::new("P").with_pins([SymbolPin::new("1", "VDD", PinRole::PowerIn).at(
            Point::new(Nm::ZERO, mmv("5.08")),
            Angle::from_deg(270),
            mmv("2.54"),
        )]);
        let camera = fitting(&symbol, view());
        let built = build(&symbol, &camera, view(), &SymbolPalette::default());
        let to = |at| camera.to_screen(at, view());
        let name = built.labels.iter().find(|l| l.text == "VDD").expect("VDD");
        assert_eq!(name.align, LabelAlign::Center);
        // The pin extends from top to bottom. The name is below the body end
        // (a larger y on the screen)
        assert!(name.at.y > to(Point::new(Nm::ZERO, mmv("2.54"))).y);
        let number = built.labels.iter().find(|l| l.text == "1").expect("1");
        assert_eq!(number.align, LabelAlign::Right);
    }

    /// Text does not become tiny when zoomed in. **The size is not fixed.**
    #[test]
    fn the_label_size_follows_the_zoom() {
        let symbol = a_symbol();
        let small = build(
            &symbol,
            &fitting(&symbol, Viewport::new(120.0, 90.0)),
            Viewport::new(120.0, 90.0),
            &SymbolPalette::default(),
        );
        let large = build(
            &symbol,
            &fitting(&symbol, Viewport::new(1200.0, 900.0)),
            Viewport::new(1200.0, 900.0),
            &SymbolPalette::default(),
        );
        let size = |scene: &SymbolScene| {
            scene
                .labels
                .iter()
                .find(|l| l.text == "VDD")
                .expect("VDD")
                .size_px
        };
        assert!(
            size(&large) > size(&small),
            "zooming in does not make the text larger"
        );
    }
}
