//! Turns a board into **a list of shapes in screen coordinates** (DESIGN.md,
//! "Rendering").
//!
//! # Why the cut is made just before drawing
//!
//! "What colour, in what order, at what thickness to draw" is a decision that
//! belongs to the meaning of the board, and depends on neither the GPU nor
//! egui. Cutting here means
//!
//! - what gets drawn can be pinned down by tests (without opening a window)
//! - swapping the drawing implementation (egui's painter / our own wgpu pass)
//!   does not change what is drawn
//!
//! # The decisions that matter
//!
//! - **What cannot be seen is not emitted.** One board becomes tens of
//!   thousands of shapes. Just dropping what is off screen every frame
//!   changes the order of magnitude.
//! - **A line that is too thin is fattened to 1px.** Draw a 0.09mm track and
//!   zoom out, and its width becomes 0.09px and it disappears. A person reads
//!   that as "there is no track".
//! - **The layer being edited is drawn last.** Hidden underneath, it cannot
//!   be grabbed.

pub mod schematic;
pub mod symbol;

pub use schematic::{SchematicPalette, SchematicScene, SchematicStyle};
pub use symbol::{LabelAlign, SymbolLabel, SymbolPalette, SymbolScene};

use copperweft_edit::ObjectRef;
use copperweft_geom::{Aabb, Point};
use copperweft_model::{Board, CopperLayer};
use copperweft_view::{Camera, Screen, Selection, ToolState, Viewport};

/// A colour. A plain value that can be converted to both `egui` and `wgpu`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Dims it. Used to sink the layers that are not being edited.
    /// Makes the brightness `percent` % (the opacity stays as it is).
    pub fn shaded(self, percent: u8) -> Self {
        let percent = u16::from(percent.min(100));
        let scale = |c: u8| u8::try_from(u16::from(c) * percent / 100).unwrap_or(u8::MAX);
        Self {
            r: scale(self.r),
            g: scale(self.g),
            b: scale(self.b),
            a: self.a,
        }
    }

    pub const fn faded(self, a: u8) -> Self {
        Self { a, ..self }
    }
}

/// One thing to draw.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A polyline with thickness. A track.
    Stroke { points: Vec<Screen>, width_px: f64 },
    /// A fill. **Already split into triangles.**
    ///
    /// The outline of a zone dents in deeply to avoid pads and tracks.
    /// Both egui and wgpu **can only fill convex faces**, so handing it over as
    /// convex fills straight across the dents, and **the zone looks as if it
    /// covers the tracks**.
    Fill { triangles: Vec<[Screen; 3]> },
    /// A circle. Vias and holes.
    Disc { at: Screen, radius_px: f64 },
    /// A thin line. Board outline, selection frame, ratsnest.
    Line { points: Vec<Screen>, closed: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub shape: Shape,
    pub color: Color,
    /// What this is a drawing of. Not used for hit testing (that is the job of
    /// `copperweft-view`). Used for how the selection looks and for tooltips.
    pub source: Option<ObjectRef>,
}

/// One frame's worth. The nearer something is, the later it comes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    pub items: Vec<Item>,
    /// Text. **The window draws it** (only the window has the glyphs), but what
    /// goes where is decided here.
    pub labels: Vec<SymbolLabel>,
}

impl Scene {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// The colour of each layer. Kept close to the common convention of board editors
/// (front = reds, back = blues).
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub background: Color,
    pub outline: Color,
    pub pad: Color,
    pub via: Color,
    pub layers: Vec<Color>,
    pub selection: Color,
    /// A track that is being drawn.
    pub in_progress: Color,
    /// The outline of a keepout (an area where no copper is placed).
    pub keepout: Color,
    /// The face of the board. A little brighter than the background, to show
    /// **how far the board extends** as a face.
    pub board: Color,
    /// The thin grid lines, and the thick line every 10.
    pub grid_minor: Color,
    pub grid_major: Color,
    /// The outline of a component (silkscreen, courtyard) and its reference designator.
    pub body: Color,
    pub reference: Color,
    /// The text put on top of a pad (number and net name).
    pub pad_text: Color,
    /// Holes.
    pub hole: Color,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            background: Color::rgb(0x0e, 0x11, 0x16),
            outline: Color::rgb(0x8f, 0xa3, 0xb8),
            pad: Color::rgb(0xd4, 0xa8, 0x4b),
            via: Color::rgb(0xc9, 0xcf, 0xd6),
            layers: vec![
                Color::rgb(0xe5, 0x53, 0x4b),
                Color::rgb(0x3f, 0xb9, 0x7a),
                Color::rgb(0xd2, 0x99, 0x22),
                Color::rgb(0x4c, 0x8d, 0xf6),
            ],
            selection: Color::rgb(0xff, 0xd8, 0x4d),
            in_progress: Color::rgb(0xff, 0xff, 0xff),
            keepout: Color::rgb(0xd0, 0x4c, 0xc8),
            board: Color::rgb(0x16, 0x1b, 0x22),
            grid_minor: Color::rgb(0x1e, 0x24, 0x2c),
            grid_major: Color::rgb(0x2a, 0x32, 0x3c),
            body: Color::rgb(0x6e, 0x7b, 0x8b),
            reference: Color::rgb(0xb6, 0xc2, 0xcf),
            pad_text: Color::rgb(0x1b, 0x16, 0x08),
            hole: Color::rgb(0x0e, 0x11, 0x16),
        }
    }
}

impl Palette {
    /// The colour of a copper layer on a board whose last layer is `bottom`.
    ///
    /// **The top and the bottom keep their colour whatever the number of
    /// layers** (the first and the last of [`Palette::layers`]): a person who
    /// knows red as the component side must find it red on a two-layer board
    /// and on an eight-layer one. The inner layers take the colours in between,
    /// and when those run out, a further list, and then round again.
    pub fn layer(&self, layer: CopperLayer, bottom: CopperLayer) -> Color {
        let grey = Color::rgb(0x80, 0x80, 0x80);
        let Some((&top, rest)) = self.layers.split_first() else {
            return grey;
        };
        if layer == CopperLayer::TOP {
            return top;
        }
        let Some((&last, between)) = rest.split_last() else {
            return top;
        };
        if layer == bottom {
            return last;
        }
        if layer > bottom {
            return grey;
        }
        let inner = usize::from(layer.0) - 1;
        let count = between.len() + MORE_INNER.len();
        match inner % count {
            index if index < between.len() => between[index],
            index => MORE_INNER[index - between.len()],
        }
    }
}

/// The inner-layer colours used after the ones in [`Palette::layers`]. Chosen
/// apart from the top's red, the bottom's blue, the pads' gold and the
/// keepouts' magenta.
const MORE_INNER: [Color; 6] = [
    Color::rgb(0x2a, 0xb7, 0xca),
    Color::rgb(0xa3, 0x7a, 0xf0),
    Color::rgb(0x9c, 0xc2, 0x3c),
    Color::rgb(0xe0, 0x7b, 0x39),
    Color::rgb(0x5f, 0xa8, 0x9a),
    Color::rgb(0xc7, 0x8f, 0xb5),
];

#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    pub palette: Palette,
    /// The layer being edited. Drawn last, without fading.
    pub active_layer: CopperLayer,
    /// The layers to draw. Empty means all.
    pub visible_layers: Vec<CopperLayer>,
    /// The opacity of the layers that are not being edited.
    pub inactive_alpha: u8,
    /// How strong the keepout fill is. Enough for the copper underneath to show through.
    pub keepout_alpha: u8,
    /// **Nothing is drawn thinner than this.** So that tracks do not disappear when zoomed out.
    pub min_stroke_px: f64,
    /// The tolerance when turning an arc into a polyline.
    pub arc_tolerance: copperweft_units::Nm,
    /// The brightness of a zone (% of the layer colour).
    ///
    /// **Filled in the same colour as the tracks, the tracks of the same layer
    /// melt into the zone and cannot be seen** (only the outline of the
    /// clearance around a track showed, and there seemed to be far fewer tracks).
    pub zone_shade: u8,
    /// The grid spacing. `None` means it is not drawn.
    ///
    /// **If where things snap to cannot be seen, a person cannot place by
    /// aiming.** When zooming out packs the lines together, they are thinned
    /// by 10 times at a time ([`grid_step`]).
    pub grid: Option<copperweft_units::Nm>,
    /// Whether to draw the board face, component outlines, holes and text.
    ///
    /// Held as one switch so that checks (and tests) that want to count only
    /// copper can turn it off.
    pub furniture: bool,
    /// Pin (reference designator, pad name) → net name. Shown under the number
    /// when the pad is large enough.
    pub pin_nets: std::collections::BTreeMap<(String, String), String>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            palette: Palette::default(),
            active_layer: CopperLayer(0),
            visible_layers: Vec::new(),
            inactive_alpha: 90,
            keepout_alpha: 70,
            min_stroke_px: 1.0,
            arc_tolerance: copperweft_units::Nm::new(2_000),
            zone_shade: 55,
            grid: None,
            furniture: true,
            pin_nets: std::collections::BTreeMap::new(),
        }
    }
}

impl RenderOptions {
    fn shows(&self, layer: CopperLayer) -> bool {
        self.visible_layers.is_empty() || self.visible_layers.contains(&layer)
    }

    fn tint(&self, layer: CopperLayer, bottom: CopperLayer) -> Color {
        let color = self.palette.layer(layer, bottom);
        if layer == self.active_layer {
            color
        } else {
            color.faded(self.inactive_alpha)
        }
    }
}

/// The drawing order. **The layer being edited comes last.**
fn draw_order(board: &Board, options: &RenderOptions) -> Vec<CopperLayer> {
    let mut layers: Vec<CopperLayer> = board
        .tracks
        .iter()
        .map(|(_, track)| track.layer)
        .chain(board.zones.iter().flat_map(|(_, zone)| zone.layers.clone()))
        .filter(|layer| options.shows(*layer))
        .collect();
    layers.sort_unstable();
    layers.dedup();
    // The layer being edited goes to the end. If it is absent it is not added
    // (with nothing on that layer there is nothing to draw).
    layers.sort_by_key(|layer| *layer == options.active_layer);
    layers
}

/// Whether a surface-mount pad has copper on the layer being looked at (if the
/// component is placed on the back, the face is flipped).
fn copper_is_here(
    pad: &copperweft_model::Pad,
    placed_on: copperweft_model::Side,
    bottom: CopperLayer,
    options: &RenderOptions,
) -> bool {
    let face = match placed_on {
        copperweft_model::Side::Top => pad.side,
        copperweft_model::Side::Bottom => pad.side.flipped(),
    };
    let layer = match face {
        copperweft_model::Side::Top => CopperLayer(0),
        copperweft_model::Side::Bottom => bottom,
    };
    layer == options.active_layer
}

/// Whether it overlaps the visible area at all.
fn on_screen(area: Aabb, seen: Aabb) -> bool {
    area != Aabb::EMPTY && area.intersects(seen)
}

fn polyline_bounds(points: &[Point], margin: copperweft_units::Nm) -> Aabb {
    points
        .iter()
        .fold(Aabb::EMPTY, |all, point| all.extended(*point))
        .inflated(margin)
}

/// How many nm apart to draw the grid. **When the lines get closer than
/// `min_px`, they are thinned by 10 times at a time.**
///
/// Drawing every line of a 0.05mm grid at a zoom where the whole board is
/// visible fills the screen with lines. Snapping stays fine; only the lines
/// shown get coarser.
pub fn grid_step(grid: copperweft_units::Nm, nm_per_px: i64, min_px: i64) -> Option<i64> {
    let mut step = grid.as_nm();
    if step <= 0 || nm_per_px <= 0 {
        return None;
    }
    while step / nm_per_px < min_px {
        step = step.checked_mul(10)?;
    }
    Some(step)
}

/// The grid lines across the screen. Thin lines first, the thick line every 10 after.
fn grid_items(
    seen: Aabb,
    step: i64,
    camera: &Camera,
    view: Viewport,
    palette: &Palette,
) -> Vec<Item> {
    let mut minor = Vec::new();
    let mut major = Vec::new();
    let mut line = |from: Point, to: Point, index: i64| {
        let strong = index % 10 == 0;
        let item = Item {
            shape: Shape::Line {
                points: vec![camera.to_screen(from, view), camera.to_screen(to, view)],
                closed: false,
            },
            color: if strong {
                palette.grid_major
            } else {
                palette.grid_minor
            },
            source: None,
        };
        if strong {
            major.push(item);
        } else {
            minor.push(item);
        }
    };
    let (min, max) = (seen.min(), seen.max());
    for index in min.x.as_nm().div_euclid(step)..=max.x.as_nm().div_euclid(step) + 1 {
        let x = copperweft_units::Nm::new(index * step);
        line(Point::new(x, min.y), Point::new(x, max.y), index);
    }
    for index in min.y.as_nm().div_euclid(step)..=max.y.as_nm().div_euclid(step) + 1 {
        let y = copperweft_units::Nm::new(index * step);
        line(Point::new(min.x, y), Point::new(max.x, y), index);
    }
    minor.extend(major);
    minor
}

/// A box on the screen (rearranged into top left and bottom right).
fn screen_box(area: Aabb, camera: &Camera, view: Viewport) -> (Screen, Screen) {
    let a = camera.to_screen(area.min(), view);
    let b = camera.to_screen(area.max(), view);
    (
        Screen::new(a.x.min(b.x), a.y.min(b.y)),
        Screen::new(a.x.max(b.x), a.y.max(b.y)),
    )
}

/// Turns one board into a scene. `snap` is where the cursor snapped, if it did:
/// its mark is part of the scene.
///
/// **If where it snapped cannot be seen, a person cannot draw by aiming.**
/// Whether it stuck to the centre of a pad or just fell on the grid changes
/// the copper that results.
pub fn build(
    board: &Board,
    camera: &Camera,
    view: Viewport,
    selection: &Selection,
    tool: &ToolState,
    hover: Option<copperweft_view::Snap>,
    options: &RenderOptions,
) -> Scene {
    let seen = camera.visible(view);
    let bottom = board.stackup.bottom();
    let mut items: Vec<Item> = Vec::new();
    let to_screen = |at: Point| camera.to_screen(at, view);
    // **World length → screen pixels.** A lower bound keeps things from
    // disappearing when zoomed out.
    //
    // nm fits in the mantissa of an f64 (52 bits) (even once around the Earth
    // is 4×10^16 nm), so the loss of precision here is never more than a
    // difference of under 1px.
    #[allow(
        clippy::cast_precision_loss,
        reason = "the screen does not distinguish below 1px. The range of nm fits in the mantissa of an f64"
    )]
    let width_px = |width: copperweft_units::Nm| -> f64 {
        let per_px = camera.tolerance(1.0).as_nm().max(1) as f64;
        (width.as_nm() as f64 / per_px).max(options.min_stroke_px)
    };

    let mut labels: Vec<SymbolLabel> = Vec::new();

    // The face of the board. **Inside or outside is shown as a face** — with a
    // single thin frame, zooming in leaves the frame off screen and there is
    // no telling whether you are over the board.
    if options.furniture
        && let Some((outer, holes)) = board.outline.split_first()
        && on_screen(outer.aabb(), seen)
    {
        let face = copperweft_geom::Polygon::with_holes(outer.clone(), holes.iter().cloned());
        items.push(Item {
            shape: Shape::Fill {
                triangles: copperweft_geom::triangulate(&face)
                    .into_iter()
                    .map(|t| t.map(to_screen))
                    .collect(),
            },
            color: options.palette.board,
            source: None,
        });
    }
    if let Some(grid) = options.grid
        && let Some(step) = grid_step(grid, camera.nm_per_px(), 12)
    {
        items.extend(grid_items(seen, step, camera, view, &options.palette));
    }

    // The board outline goes under the copper. Nothing can be read without
    // knowing what is inside the board and what is outside.
    for contour in &board.outline {
        if !on_screen(contour.aabb(), seen) {
            continue;
        }
        items.push(Item {
            shape: Shape::Line {
                points: contour.points().iter().copied().map(to_screen).collect(),
                closed: true,
            },
            color: options.palette.outline,
            source: None,
        });
    }

    // **The zones of every layer first, the tracks of every layer after.** In
    // each, the layer being edited comes last (on top).
    //
    // Drawn "zone → tracks" layer by layer, the opaque zone of the layer
    // being edited (a full plane on an inner layer, say) would hide all the
    // tracks of the other layers drawn before it: looking at an inner layer
    // would show not a single track.
    let order = draw_order(board, options);
    for &layer in &order {
        for (id, zone) in board.zones.iter() {
            if !zone.layers.contains(&layer) || !on_screen(zone.outline.aabb(), seen) {
                continue;
            }
            // Draw the fill if there is one, the outline if not.
            // **The fill takes priority.** Drawing only the outline hides the
            // antipad openings.
            match &zone.filled {
                Some(polygons) => {
                    for polygon in polygons {
                        if !on_screen(polygon.aabb(), seen) {
                            continue;
                        }
                        items.push(Item {
                            shape: Shape::Fill {
                                triangles: copperweft_geom::triangulate(polygon)
                                    .into_iter()
                                    .map(|t| [to_screen(t[0]), to_screen(t[1]), to_screen(t[2])])
                                    .collect(),
                            },
                            color: options.tint(layer, bottom).shaded(options.zone_shade),
                            source: Some(ObjectRef::Zone(*id)),
                        });
                    }
                }
                None => {
                    for c in std::iter::once(&zone.outline).chain(&zone.holes) {
                        items.push(Item {
                            shape: Shape::Line {
                                points: c.points().iter().copied().map(to_screen).collect(),
                                closed: true,
                            },
                            color: options.tint(layer, bottom),
                            source: Some(ObjectRef::Zone(*id)),
                        });
                    }
                }
            }
        }
    }
    for &layer in &order {
        for (id, track) in board.tracks.iter() {
            if track.layer != layer {
                continue;
            }
            if !on_screen(polyline_bounds(&track.points, track.width / 2), seen) {
                continue;
            }
            let object = ObjectRef::Track(*id);
            items.push(Item {
                shape: Shape::Stroke {
                    points: track.points.iter().copied().map(to_screen).collect(),
                    width_px: width_px(track.width),
                },
                color: if selection.contains(object) {
                    options.palette.selection
                } else {
                    options.tint(layer, bottom)
                },
                source: Some(object),
            });
        }
    }

    // Pads and vias span layers, so they are drawn last, outside the layer
    // loop. Hidden underneath, they cannot be grabbed.
    for (id, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            if !on_screen(pad.bounds_in_board(placement), seen) {
                continue;
            }
            let outline = pad.outline_in_board(placement, options.arc_tolerance);
            let object = ObjectRef::Component(*id);
            // **A pad with no copper on the layer being edited is drawn faint.**
            // A front-only SMD drawn crisply while looking at the back would
            // leave no telling which copper belongs to that layer.
            let here = match pad.kind {
                copperweft_model::PadKind::Smd => {
                    copper_is_here(pad, component.side, bottom, options)
                }
                _ => true,
            };
            items.push(Item {
                shape: Shape::Fill {
                    triangles: copperweft_geom::triangulate(&copperweft_geom::Polygon::new(
                        outline,
                    ))
                    .into_iter()
                    .map(|t| [to_screen(t[0]), to_screen(t[1]), to_screen(t[2])])
                    .collect(),
                },
                color: if selection.contains(object) {
                    options.palette.selection
                } else if here {
                    options.palette.pad
                } else {
                    options.palette.pad.faded(options.inactive_alpha)
                },
                source: Some(object),
            });
            if !options.furniture {
                continue;
            }
            let at = to_screen(if pad.kind.drill().is_some() {
                placement.apply(pad.at)
            } else {
                pad.copper_center(placement)
            });
            // **Punch the hole out.** Through-hole and surface-mount components
            // can be told apart at a glance.
            if let Some(drill) = pad.kind.drill() {
                items.push(Item {
                    shape: if let Some(c) =
                        pad.slot_outline(placement, copperweft_units::Nm::new(1000))
                    {
                        Shape::Fill {
                            triangles: copperweft_geom::triangulate(
                                &copperweft_geom::Polygon::new(c),
                            )
                            .into_iter()
                            .map(|t| t.map(to_screen))
                            .collect(),
                        }
                    } else {
                        Shape::Disc {
                            at,
                            radius_px: width_px(drill) / 2.0,
                        }
                    },
                    color: options.palette.hole,
                    source: Some(object),
                });
            }
            // **The pad number and net name.** Which leg is which net can be
            // read without clicking. Not shown while small (squashed text is
            // nothing but noise).
            let (low, high) = screen_box(pad.bounds_in_board(placement), camera, view);
            let (wide, tall) = (high.x - low.x, high.y - low.y);
            let small = wide.min(tall);
            // **A footprint with pads at the same place on the front and back
            // (a clip-on connector for the board edge) is written on one side
            // only.** Written on both, the 2 numbers and net names overlap and
            // cannot be read. The side with copper on the layer being looked
            // at, or if neither has any (looking at an inner layer) the front.
            let hidden_by_twin = !here
                && footprint.pads.iter().any(|twin| {
                    twin.at == pad.at
                        && twin.side != pad.side
                        && matches!(twin.kind, copperweft_model::PadKind::Smd)
                        && (pad.side != copperweft_model::Side::Top
                            || copper_is_here(twin, component.side, bottom, options))
                });
            if small >= 13.0 && pad.kind.drill().is_none() && !hidden_by_twin {
                let net = options
                    .pin_nets
                    .get(&(component.reference.clone(), pad.name.clone()))
                    .filter(|_| small >= 26.0 && wide >= 30.0);
                let size = (small * 0.42).clamp(8.0, 13.0);
                labels.push(SymbolLabel {
                    text: pad.name.clone(),
                    at: Screen::new(
                        at.x,
                        if net.is_some() {
                            at.y - size * 0.55
                        } else {
                            at.y
                        },
                    ),
                    size_px: size,
                    align: LabelAlign::Center,
                    color: options.palette.pad_text,
                });
                if let Some(net) = net {
                    labels.push(SymbolLabel {
                        text: net.clone(),
                        at: Screen::new(at.x, at.y + size * 0.6),
                        size_px: (size * 0.8).max(8.0),
                        align: LabelAlign::Center,
                        color: options.palette.pad_text,
                    });
                }
            }
        }

        if !options.furniture {
            continue;
        }
        // **The component's outline and reference designator.** With only pads
        // lined up, there is no telling which ones make up one component, or
        // whether it is R1 or J1 (it really did look that way in use).
        let bounds = component.bounds_in_board(footprint);
        if !on_screen(bounds, seen) && component.silk_offset.is_none() {
            continue;
        }
        let object = ObjectRef::Component(*id);
        let chosen = selection.contains(object);
        let color = if chosen {
            options.palette.selection
        } else {
            options.palette.body
        };
        let mut body = bounds;
        for contour in &footprint.silkscreen {
            let points: Vec<Point> = contour
                .points()
                .iter()
                .map(|point| placement.apply(*point))
                .collect();
            for point in &points {
                body = body.extended(*point);
            }
            // **A 2-point drawing is a segment. It is not closed.** Silkscreen
            // is sometimes held one segment at a time, and handing that over
            // as a closed line makes a line that "goes and comes back", which
            // the drawing side fills in across the board.
            let closed = points.len() >= 3;
            items.push(Item {
                shape: Shape::Line {
                    points: points.into_iter().map(to_screen).collect(),
                    closed,
                },
                color,
                source: Some(object),
            });
        }
        // A component with no drawing (one built from dimensions) and a selected
        // component get a frame.
        if footprint.silkscreen.is_empty() || chosen {
            let frame = body.inflated(copperweft_units::Nm::new(150_000));
            let (low, high) = screen_box(frame, camera, view);
            items.push(Item {
                shape: Shape::Line {
                    points: vec![
                        low,
                        Screen::new(high.x, low.y),
                        high,
                        Screen::new(low.x, high.y),
                    ],
                    closed: true,
                },
                color,
                source: Some(object),
            });
        }
        if let Some(offset) = component.silk_offset {
            let height = if offset.compact {
                copperweft_model::silk::SilkOffset::COMPACT_HEIGHT
            } else {
                copperweft_units::Nm::new(800_000)
            };
            for line in offset.lines(&component.reference, component.at, height) {
                let ink = line
                    .iter()
                    .fold(Aabb::EMPTY, |b, point| b.extended(*point))
                    .inflated(copperweft_units::Nm::new(60_000));
                if !on_screen(ink, seen) {
                    continue;
                }
                items.push(Item {
                    shape: Shape::Stroke {
                        points: line.into_iter().map(to_screen).collect(),
                        width_px: width_px(copperweft_units::Nm::new(120_000)),
                    },
                    color: if chosen {
                        options.palette.selection
                    } else {
                        options.palette.reference
                    },
                    source: Some(object),
                });
            }
            continue;
        }
        let (low, high) = screen_box(body, camera, view);
        if high.x - low.x >= 14.0 || high.y - low.y >= 14.0 {
            labels.push(SymbolLabel {
                text: component.reference.clone(),
                at: Screen::new(f64::midpoint(low.x, high.x), low.y - 11.0),
                size_px: 11.0,
                align: LabelAlign::Center,
                color: if chosen {
                    options.palette.selection
                } else {
                    options.palette.reference
                },
            });
        }
    }

    for (id, via) in board.vias.iter() {
        let bounds = Aabb::from_corners(
            Point::new(via.at.x - via.diameter, via.at.y - via.diameter),
            Point::new(via.at.x + via.diameter, via.at.y + via.diameter),
        );
        if !on_screen(bounds, seen) {
            continue;
        }
        let object = ObjectRef::Via(*id);
        items.push(Item {
            shape: Shape::Disc {
                at: to_screen(via.at),
                radius_px: (width_px(via.diameter) / 2.0).max(options.min_stroke_px),
            },
            color: if selection.contains(object) {
                options.palette.selection
            } else {
                options.palette.via
            },
            source: Some(object),
        });
        if options.furniture {
            items.push(Item {
                shape: Shape::Disc {
                    at: to_screen(via.at),
                    radius_px: width_px(via.drill) / 2.0,
                },
                color: options.palette.hole,
                source: Some(object),
            });
        }
    }

    // Keepouts go on top of the copper. So that **no copper goes here** can be
    // seen at a glance.
    //
    // Under the copper a zone would hide them. The ones that apply to the
    // layer being looked at are filled semi-transparently, and the ones that
    // do not get only a faint frame, so the layer a keepout applies to can be
    // told as well.
    for (_, keepout) in board.keepouts.iter() {
        if !on_screen(keepout.outline.aabb(), seen) {
            continue;
        }
        let here = keepout.scope.applies_to(options.active_layer);
        if here {
            items.push(Item {
                shape: Shape::Fill {
                    triangles: copperweft_geom::triangulate(&copperweft_geom::Polygon::new(
                        keepout.outline.clone(),
                    ))
                    .into_iter()
                    .map(|triangle| triangle.map(to_screen))
                    .collect(),
                },
                color: options.palette.keepout.faded(options.keepout_alpha),
                source: None,
            });
        }
        items.push(Item {
            shape: Shape::Line {
                points: keepout
                    .outline
                    .points()
                    .iter()
                    .copied()
                    .map(to_screen)
                    .collect(),
                closed: true,
            },
            color: if here {
                options.palette.keepout
            } else {
                options.palette.keepout.faded(options.inactive_alpha)
            },
            source: None,
        });
    }

    // The outline of a zone being drawn. **Shown as a closed shape** —
    // if it looks like an open line, a person cannot read how much has been
    // enclosed.
    if let ToolState::Outlining {
        points, preview, ..
    } = tool
    {
        let mut line: Vec<Screen> = points.iter().copied().map(to_screen).collect();
        if points.last() != Some(preview) {
            line.push(to_screen(*preview));
        }
        if line.len() >= 2 {
            items.push(Item {
                shape: Shape::Line {
                    points: line,
                    closed: true,
                },
                color: options.palette.in_progress,
                source: None,
            });
        }
    }

    // A track being drawn is nearest of all. **What is being done right now is
    // visible above everything else.**
    if let ToolState::Routing {
        points,
        preview,
        bend,
        width,
        ..
    } = tool
    {
        let mut line: Vec<Screen> = points.iter().copied().map(to_screen).collect();
        if points.last() != Some(preview) {
            // The corner when the way to the destination is joined in 2 segments
            line.extend(bend.iter().copied().map(to_screen));
            line.push(to_screen(*preview));
        }
        if line.len() >= 2 {
            items.push(Item {
                shape: Shape::Stroke {
                    points: line,
                    width_px: width_px(*width),
                },
                color: options.palette.in_progress,
                source: None,
            });
        }
    }

    // The snap mark is nearest of all. **The shape changes with the kind** —
    // a point that connects (pad, end of a track, via) is a square, the grid
    // is a small cross.
    if let Some(snap) = hover
        && snap.kind != copperweft_view::SnapKind::Free
    {
        let at = to_screen(snap.at);
        let size = 6.0;
        let colour = match snap.kind {
            copperweft_view::SnapKind::Grid => options.palette.outline,
            _ => options.palette.selection,
        };
        let points = if snap.kind == copperweft_view::SnapKind::Grid {
            vec![
                Screen::new(at.x - size, at.y),
                Screen::new(at.x + size, at.y),
            ]
        } else {
            vec![
                Screen::new(at.x - size, at.y - size),
                Screen::new(at.x + size, at.y - size),
                Screen::new(at.x + size, at.y + size),
                Screen::new(at.x - size, at.y + size),
            ]
        };
        items.push(Item {
            shape: Shape::Line {
                points,
                closed: snap.kind != copperweft_view::SnapKind::Grid,
            },
            color: colour,
            source: None,
        });
        if snap.kind == copperweft_view::SnapKind::Grid {
            items.push(Item {
                shape: Shape::Line {
                    points: vec![
                        Screen::new(at.x, at.y - size),
                        Screen::new(at.x, at.y + size),
                    ],
                    closed: false,
                },
                color: colour,
                source: None,
            });
        }
    }

    Scene { items, labels }
}

#[cfg(test)]
mod layer_colours {
    use super::*;

    /// ★ Top and bottom keep their colours on any number of layers, and no two
    /// layers of a board up to eight layers share one.
    #[test]
    fn the_outer_layers_keep_their_colours_and_inner_ones_differ() {
        let palette = Palette::default();
        let (red, blue) = (palette.layers[0], palette.layers[3]);
        for count in 1..=16u8 {
            let bottom = CopperLayer(count - 1);
            let colours: Vec<Color> = (0..count)
                .map(|layer| palette.layer(CopperLayer(layer), bottom))
                .collect();
            assert_eq!(colours[0], red, "{count} layers");
            if count > 1 {
                assert_eq!(colours[usize::from(count) - 1], blue, "{count} layers");
            }
            if count <= 8 {
                let mut distinct = colours.clone();
                distinct.sort_by_key(|c| (c.r, c.g, c.b));
                distinct.dedup();
                assert_eq!(distinct.len(), colours.len(), "{count} layers: {colours:?}");
            }
        }
        // Four layers are exactly the four colours the palette lists.
        let four: Vec<Color> = (0..4)
            .map(|layer| palette.layer(CopperLayer(layer), CopperLayer(3)))
            .collect();
        assert_eq!(four, palette.layers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Contour, Polygon};
    use copperweft_model::{Component, Footprint, Pad, PadShape, Track, Via, Zone};
    use copperweft_units::mm;
    use copperweft_view::Selection;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    const L1: CopperLayer = CopperLayer(0);
    const L4: CopperLayer = CopperLayer(3);
    const VIEW: Viewport = Viewport::new(800.0, 600.0);

    fn camera() -> Camera {
        // 1px = 10µm. 800px shows 8mm.
        Camera::new(p("0", "0"), 10_000)
    }

    fn scene(board: &Board, options: &RenderOptions) -> Scene {
        build(
            board,
            &camera(),
            VIEW,
            &Selection::new(),
            &ToolState::Idle,
            None,
            options,
        )
    }

    fn board_with_a_track_on(layer: CopperLayer) -> Board {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("-2", "0"),
            p("2", "0"),
            mm("0.2").unwrap(),
            layer,
        ));
        board
    }

    #[test]
    fn a_track_becomes_a_stroke_in_screen_space() {
        let board = board_with_a_track_on(L1);
        let scene = scene(&board, &RenderOptions::default());
        assert_eq!(scene.len(), 1);
        match &scene.items[0].shape {
            Shape::Stroke { points, width_px } => {
                assert_eq!(points.len(), 2);
                // -2mm is 200px left of centre
                assert!((points[0].x - 200.0).abs() < 0.5, "{points:?}");
                assert!((points[0].y - 300.0).abs() < 0.5, "{points:?}");
                // 0.2mm / 10µm = 20px
                assert!((width_px - 20.0).abs() < 0.01, "{width_px}");
            }
            other => panic!("not a stroke: {other:?}"),
        }
    }

    /// **What cannot be seen is not emitted.** Without this, one frame draws tens of thousands.
    #[test]
    fn what_is_off_screen_is_not_emitted() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("100", "100"),
            p("110", "100"),
            mm("0.2").unwrap(),
            L1,
        ));
        assert!(scene(&board, &RenderOptions::default()).is_empty());
    }

    #[test]
    fn something_partly_visible_is_still_emitted() {
        let mut board = Board::new();
        // reaches from the left edge into the screen
        board.tracks.insert(Track::segment(
            p("-50", "0"),
            p("1", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        assert_eq!(scene(&board, &RenderOptions::default()).len(), 1);
    }

    /// **A line that is too thin is fattened to 1px.** Otherwise tracks disappear
    /// when zoomed out.
    #[test]
    fn a_hairline_track_is_still_visible_when_zoomed_out() {
        let board = board_with_a_track_on(L1);
        // 1px = 1mm. A 0.2mm track is 0.2px.
        let far = Camera::new(p("0", "0"), 1_000_000);
        let scene = build(
            &board,
            &far,
            VIEW,
            &Selection::new(),
            &ToolState::Idle,
            None,
            &RenderOptions::default(),
        );
        match &scene.items[0].shape {
            Shape::Stroke { width_px, .. } => {
                assert!(*width_px >= 1.0, "trying to draw at {width_px}px");
            }
            other => panic!("{other:?}"),
        }
    }

    /// **The layer being edited is last (= nearest).** Hidden underneath, it
    /// cannot be grabbed.
    #[test]
    fn the_active_layer_is_drawn_last() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("-2", "1"),
            p("2", "1"),
            mm("0.2").unwrap(),
            L1,
        ));
        board.tracks.insert(Track::segment(
            p("-2", "-1"),
            p("2", "-1"),
            mm("0.2").unwrap(),
            L4,
        ));
        let options = RenderOptions {
            active_layer: L4,
            ..RenderOptions::default()
        };
        let scene = scene(&board, &options);
        assert_eq!(scene.len(), 2);
        // the last one is the L4 track
        let last = scene.items.last().unwrap();
        assert_eq!(last.color, options.palette.layer(L4, L4));
    }

    /// The layers that are not being edited are sunk.
    #[test]
    fn the_inactive_layer_is_faded() {
        let board = board_with_a_track_on(L4);
        let options = RenderOptions {
            active_layer: L1,
            ..RenderOptions::default()
        };
        let scene = scene(&board, &options);
        assert_eq!(scene.items[0].color.a, options.inactive_alpha);
    }

    #[test]
    fn a_hidden_layer_is_not_drawn_at_all() {
        let board = board_with_a_track_on(L4);
        let options = RenderOptions {
            visible_layers: vec![L1],
            ..RenderOptions::default()
        };
        assert!(scene(&board, &options).is_empty());
    }

    #[test]
    fn the_selected_object_gets_the_selection_colour() {
        let board = board_with_a_track_on(L1);
        let id = *board.tracks.iter().next().unwrap().0;
        let mut selection = Selection::new();
        selection.add(ObjectRef::Track(id));
        let options = RenderOptions::default();
        let scene = build(
            &board,
            &camera(),
            VIEW,
            &selection,
            &ToolState::Idle,
            None,
            &options,
        );
        assert_eq!(scene.items[0].color, options.palette.selection);
    }

    #[test]
    fn a_pad_becomes_a_filled_outline() {
        let mut board = Board::new();
        let mut footprint = Footprint::new("R");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.8").unwrap(),
                height: mm("0.9").unwrap(),
            },
            p("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("R1", fp, p("0", "0")));
        // Count only the copper. Outlines and text are looked at in other tests.
        let copper_only = RenderOptions {
            furniture: false,
            ..RenderOptions::default()
        };
        let scene = scene(&board, &copper_only);
        assert_eq!(scene.len(), 1);
        assert!(matches!(scene.items[0].shape, Shape::Fill { .. }));
    }

    fn one_resistor() -> Board {
        let mut board = Board::new();
        let mut footprint = Footprint::new("R");
        for (name, x) in [("1", "-0.75"), ("2", "0.75")] {
            footprint.pads.push(Pad::smd(
                name,
                PadShape::Rect {
                    width: mm("0.8").unwrap(),
                    height: mm("0.9").unwrap(),
                },
                p(x, "0"),
            ));
        }
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("R1", fp, p("0", "0")));
        board
    }

    #[test]
    fn manual_label_can_reach_inside_the_view_from_an_offscreen_part() {
        let mut board = one_resistor();
        let part = board.components.values_mut().next().unwrap();
        part.at = p("9", "0");
        part.silk_offset = Some(p("-4.8", "0").to_vec().into());
        let scene = scene(&board, &RenderOptions::default());
        assert!(scene.items.iter().any(|item| matches!(&item.shape,
            Shape::Stroke { points,.. } if points.iter().any(|p| p.x < 800.0))));
    }

    /// **A component has an outline and a reference designator.** With only pads
    /// lined up, there is no telling which ones make up one component, or what
    /// its designator is.
    #[test]
    fn a_component_gets_a_frame_and_its_reference() {
        let board = one_resistor();
        let options = RenderOptions::default();
        let scene = scene(&board, &options);
        assert!(
            scene
                .items
                .iter()
                .any(|item| item.color == options.palette.body
                    && matches!(item.shape, Shape::Line { closed: true, .. })),
            "no component frame"
        );
        let reference = scene
            .labels
            .iter()
            .find(|label| label.text == "R1")
            .expect("no reference designator");
        // The designator goes above the pads (up on the screen = the smaller y
        // side). It does not overlap the pad text.
        let pad_top = camera().to_screen(p("0", "0.45"), VIEW).y;
        assert!(reference.at.y < pad_top, "the designator overlaps a pad");
    }

    /// **Pad numbers and net names only when they are large enough to read.**
    #[test]
    fn pad_names_and_nets_appear_only_when_large_enough() {
        let board = one_resistor();
        let mut options = RenderOptions::default();
        options
            .pin_nets
            .insert(("R1".into(), "1".into()), "GND".into());
        // 1px = 10µm: a pad is 80×90px. Both the number and the net name show.
        let near = scene(&board, &options);
        let texts: Vec<&str> = near.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"1") && texts.contains(&"2"), "{texts:?}");
        assert!(
            texts.contains(&"GND"),
            "the net name is not shown: {texts:?}"
        );

        // 1px = 0.2mm: a pad is 4px. No text is shown (not the reference
        // designator either, because it would be squashed).
        let far = build(
            &board,
            &Camera::new(p("0", "0"), 200_000),
            VIEW,
            &Selection::new(),
            &ToolState::Idle,
            None,
            &options,
        );
        assert!(far.labels.is_empty(), "{:?}", far.labels);
    }

    /// **A footprint with pads at the same place on the front and back has its
    /// numbers written on one side only.**
    ///
    /// A clip-on connector for the board edge (SOICbite) has pads 8 to 5
    /// directly behind pads 1 to 4 on the front. Written on both, "4" and "5"
    /// overlapped and neither could be read.
    #[test]
    fn pads_stacked_on_both_sides_are_labelled_once() {
        let mut board = one_resistor();
        let (_, footprint) = board.footprints.iter_mut().next().expect("footprint");
        let mut back = footprint.pads[0].clone();
        back.name = "8".into();
        back.side = copperweft_model::Side::Bottom;
        footprint.pads.push(back);
        let texts = |options: &RenderOptions| -> Vec<String> {
            scene(&board, options)
                .labels
                .iter()
                .map(|label| label.text.clone())
                .collect()
        };
        let mut options = RenderOptions::default();
        // Looking at the front: only pad 1 on the front
        let top = texts(&options);
        assert!(
            top.contains(&"1".to_owned()) && !top.contains(&"8".to_owned()),
            "{top:?}"
        );
        // Looking at the back: only pad 8 directly behind. Pad 2, which has no
        // partner on the back, stays
        options.active_layer = L4;
        let bottom = texts(&options);
        assert!(
            bottom.contains(&"8".to_owned()) && !bottom.contains(&"1".to_owned()),
            "{bottom:?}"
        );
        assert!(bottom.contains(&"2".to_owned()), "{bottom:?}");
        // Looking at an inner layer: neither has copper. The front one is written
        options.active_layer = CopperLayer(1);
        let inner = texts(&options);
        assert!(
            inner.contains(&"1".to_owned()) && !inner.contains(&"8".to_owned()),
            "{inner:?}"
        );
    }

    /// **Silkscreen of a single segment is emitted as an open line.**
    ///
    /// Emitted as a closed line it becomes a line that "goes and comes back",
    /// the direction of the corner is undefined on the drawing side, and the
    /// coordinates stop being numbers.
    #[test]
    fn a_two_point_silkscreen_stroke_is_not_closed() {
        let mut board = one_resistor();
        let fp = *board.footprints.iter().next().unwrap().0;
        let footprint = board.footprints.get_mut(fp).unwrap();
        footprint
            .silkscreen
            .push(Contour::new(vec![p("-1", "0.8"), p("1", "0.8")]));
        footprint.silkscreen.push(Contour::new(vec![
            p("-1", "-0.8"),
            p("1", "-0.8"),
            p("1", "-0.6"),
        ]));
        let options = RenderOptions::default();
        let scene = scene(&board, &options);
        let silk: Vec<(usize, bool)> = scene
            .items
            .iter()
            .filter(|item| item.color == options.palette.body)
            .filter_map(|item| match &item.shape {
                Shape::Line { points, closed } => Some((points.len(), *closed)),
                _ => None,
            })
            .collect();
        assert_eq!(silk, vec![(2, false), (3, true)]);
    }

    /// **The hole of a through-hole component is punched out.** It can be told
    /// apart from surface-mount.
    #[test]
    fn a_through_hole_pad_shows_its_hole() {
        let mut board = Board::new();
        let mut footprint = Footprint::new("J");
        footprint.pads.push(Pad::through_hole(
            "1",
            PadShape::Circle {
                diameter: mm("1.4").unwrap(),
            },
            p("0", "0"),
            mm("0.8").unwrap(),
        ));
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("J1", fp, p("0", "0")));
        let options = RenderOptions::default();
        let scene = scene(&board, &options);
        let hole = scene
            .items
            .iter()
            .find(|item| item.color == options.palette.hole)
            .expect("no hole");
        // a 0.8mm hole has a radius of 40px at 1px=10µm
        assert!(
            matches!(hole.shape, Shape::Disc { radius_px, .. } if (radius_px - 40.0).abs() < 0.5)
        );
    }

    /// **The grid is thinned when its lines get packed.** Snapping stays fine;
    /// only the lines shown get coarser.
    #[test]
    fn the_grid_is_thinned_until_it_is_readable() {
        let grid = mm("0.05").unwrap();
        // 1px = 10µm: 0.05mm is 5px. That is packed, so it goes to 0.5mm (50px).
        assert_eq!(grid_step(grid, 10_000, 12), Some(500_000));
        // 1px = 1µm: 0.05mm is 50px. As it is.
        assert_eq!(grid_step(grid, 1_000, 12), Some(50_000));
        // A broken value does not hang it.
        assert_eq!(grid_step(copperweft_units::Nm::ZERO, 10_000, 12), None);

        let board = Board::new();
        let options = RenderOptions {
            grid: Some(grid),
            ..RenderOptions::default()
        };
        let scene = scene(&board, &options);
        // 800×600px, every 0.5mm: 16 to 18 vertical and 12 to 14 horizontal
        // lines. Not hundreds.
        assert!(
            (20..60).contains(&scene.len()),
            "{} grid lines",
            scene.len()
        );
        assert!(
            scene
                .items
                .iter()
                .any(|item| item.color == options.palette.grid_major),
            "no thick line every 10"
        );
    }

    /// **The holes of a zone are not thrown away.** Thrown away, it looks as if
    /// it covers tracks and pads.
    #[test]
    fn a_zone_keeps_its_antipads() {
        let mut board = Board::new();
        let outer = Contour::from_aabb(Aabb::from_corners(p("-3", "-3"), p("3", "3")));
        let hole = Contour::from_aabb(Aabb::from_corners(p("-1", "-1"), p("1", "1")));
        let mut zone = Zone::new(
            outer.clone(),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        );
        zone.filled = Some(vec![Polygon::with_holes(outer, [hole])]);
        board.zones.insert(zone);
        let scene = scene(&board, &RenderOptions::default());
        match &scene.items[0].shape {
            // if the hole is cut out, there are more triangles than for the outline alone
            Shape::Fill { triangles } => assert!(triangles.len() > 2, "the hole disappeared"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_via_becomes_a_disc() {
        let mut board = Board::new();
        board.vias.insert(Via::new(
            p("0", "0"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            L1,
            L4,
        ));
        let scene = scene(&board, &RenderOptions::default());
        match &scene.items[0].shape {
            // 0.6mm / 10µm = 60px diameter → 30px radius
            Shape::Disc { radius_px, .. } => assert!((radius_px - 30.0).abs() < 0.01),
            other => panic!("{other:?}"),
        }
    }

    /// Pads and vias span layers. **They are drawn nearer than the tracks.**
    #[test]
    fn pads_and_vias_are_drawn_above_the_copper() {
        let mut board = board_with_a_track_on(L1);
        board.vias.insert(Via::new(
            p("0", "0"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            L1,
            L4,
        ));
        let scene = scene(&board, &RenderOptions::default());
        assert!(matches!(
            scene.items.last().unwrap().shape,
            Shape::Disc { .. }
        ));
    }

    /// If there is a fill, that is drawn. With only the outline the antipads
    /// cannot be seen.
    #[test]
    fn a_filled_zone_shows_its_fill_not_its_outline() {
        let mut board = Board::new();
        let mut zone = Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("-3", "-3"), p("3", "3"))),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        );
        zone.filled = Some(vec![Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("-2", "-2"),
            p("2", "2"),
        )))]);
        board.zones.insert(zone);
        let scene = scene(&board, &RenderOptions::default());
        assert!(matches!(scene.items[0].shape, Shape::Fill { .. }));
    }

    #[test]
    fn an_unfilled_zone_shows_its_outline() {
        let mut board = Board::new();
        board.zones.insert(Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("-3", "-3"), p("3", "3"))),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        ));
        let scene = scene(&board, &RenderOptions::default());
        assert!(matches!(
            scene.items[0].shape,
            Shape::Line { closed: true, .. }
        ));
    }

    /// **What is being drawn is nearest of all.** What is being done right now
    /// comes first.
    #[test]
    fn the_half_drawn_track_is_on_top() {
        let board = board_with_a_track_on(L1);
        let tool = ToolState::Routing {
            points: vec![p("0", "0")],
            preview: p("2", "2"),
            bend: None,
            layer: L1,
            width: mm("0.2").unwrap(),
        };
        let options = RenderOptions::default();
        let scene = build(
            &board,
            &camera(),
            VIEW,
            &Selection::new(),
            &tool,
            None,
            &options,
        );
        let last = scene.items.last().unwrap();
        assert_eq!(last.color, options.palette.in_progress);
        assert_eq!(
            last.source, None,
            "what is being drawn is not an object of the board"
        );
    }

    /// With only one point clicked, it is not a line yet.
    #[test]
    fn a_route_with_no_length_draws_nothing_extra() {
        let board = Board::new();
        let tool = ToolState::Routing {
            points: vec![p("0", "0")],
            preview: p("0", "0"),
            bend: None,
            layer: L1,
            width: mm("0.2").unwrap(),
        };
        let scene = build(
            &board,
            &camera(),
            VIEW,
            &Selection::new(),
            &tool,
            None,
            &RenderOptions::default(),
        );
        assert!(scene.is_empty());
    }

    /// **A track of the same layer can be told apart even on top of a zone.**
    /// They were filled in the same colour, so a track showed only as the
    /// outline of the zone's clearance around it.
    #[test]
    fn a_track_stands_out_on_a_plane_of_its_own_layer() {
        let mut board = Board::new();
        let mut zone = copperweft_model::Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10"))),
            vec![CopperLayer(0)],
            copperweft_units::mm("0.2").unwrap(),
            copperweft_units::mm("0.2").unwrap(),
        );
        zone.filled = Some(vec![copperweft_geom::Polygon::new(Contour::from_aabb(
            Aabb::from_corners(p("0", "0"), p("10", "10")),
        ))]);
        board.zones.insert(zone);
        board.tracks.insert(copperweft_model::Track::segment(
            p("1", "5"),
            p("9", "5"),
            copperweft_units::mm("0.2").unwrap(),
            CopperLayer(0),
        ));
        let options = RenderOptions::default();
        let view = Viewport::new(800.0, 600.0);
        let camera = Camera::fitting(Aabb::from_corners(p("-1", "-1"), p("11", "11")), view);
        let scene = build(
            &board,
            &camera,
            view,
            &Selection::new(),
            &ToolState::Idle,
            None,
            &options,
        );
        let fill = scene
            .items
            .iter()
            .find(|item| matches!(item.shape, Shape::Fill { .. }))
            .expect("zone")
            .color;
        let track = scene
            .items
            .iter()
            .find(|item| matches!(item.shape, Shape::Stroke { .. }))
            .expect("track")
            .color;
        assert_ne!(fill, track, "the track is the same colour as the zone");
    }

    /// **Even while an inner layer is being edited, the tracks of the other
    /// layers are not hidden by the plane.** Drawn "zone → tracks" layer by
    /// layer, the full plane of the inner layer being edited would cover all
    /// the tracks on the front.
    #[test]
    fn tracks_of_other_layers_show_above_the_active_plane() {
        let mut board = Board::new();
        let mut plane = copperweft_model::Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10"))),
            vec![CopperLayer(1)],
            copperweft_units::mm("0.2").unwrap(),
            copperweft_units::mm("0.2").unwrap(),
        );
        plane.filled = Some(vec![copperweft_geom::Polygon::new(Contour::from_aabb(
            Aabb::from_corners(p("0", "0"), p("10", "10")),
        ))]);
        board.zones.insert(plane);
        board.tracks.insert(copperweft_model::Track::segment(
            p("1", "5"),
            p("9", "5"),
            copperweft_units::mm("0.2").unwrap(),
            CopperLayer(0),
        ));
        let options = RenderOptions {
            active_layer: CopperLayer(1),
            ..RenderOptions::default()
        };
        let view = Viewport::new(800.0, 600.0);
        let camera = Camera::fitting(Aabb::from_corners(p("-1", "-1"), p("11", "11")), view);
        let scene = build(
            &board,
            &camera,
            view,
            &Selection::new(),
            &ToolState::Idle,
            None,
            &options,
        );
        let fill = scene
            .items
            .iter()
            .position(|item| matches!(item.shape, Shape::Fill { .. }))
            .expect("plane");
        let track = scene
            .items
            .iter()
            .position(|item| matches!(item.shape, Shape::Stroke { .. }))
            .expect("track");
        assert!(
            track > fill,
            "the front track was drawn under the inner-layer plane"
        );
    }

    /// **A pad with no copper on the layer being edited is drawn faint.** A
    /// through-hole pad is crisp on every layer.
    #[test]
    fn pads_off_the_active_layer_are_faded() {
        use copperweft_model::{Component, Footprint, Pad, PadShape};
        let mut board = Board::new();
        let mut fp = Footprint::new("P");
        fp.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: copperweft_units::mm("1").unwrap(),
                height: copperweft_units::mm("1").unwrap(),
            },
            p("0", "0"),
        ));
        fp.pads.push(Pad::through_hole(
            "2",
            PadShape::Circle {
                diameter: copperweft_units::mm("1.4").unwrap(),
            },
            p("3", "0"),
            copperweft_units::mm("0.8").unwrap(),
        ));
        let fp = board.footprints.insert(fp);
        board
            .components
            .insert(Component::new("J1", fp, p("0", "0")));
        let view = Viewport::new(800.0, 600.0);
        let camera = Camera::fitting(Aabb::from_corners(p("-2", "-2"), p("5", "2")), view);
        let pads = |layer: u8| -> Vec<Color> {
            let options = RenderOptions {
                active_layer: CopperLayer(layer),
                ..RenderOptions::default()
            };
            build(
                &board,
                &camera,
                view,
                &Selection::new(),
                &ToolState::Idle,
                None,
                &options,
            )
            .items
            .iter()
            .filter(|item| matches!(item.source, Some(ObjectRef::Component(_))))
            // Only the copper of the pads. Holes and the component frame are not looked at.
            .filter(|item| matches!(item.shape, Shape::Fill { .. }))
            .map(|item| item.color)
            .collect()
        };
        let options = RenderOptions::default();
        assert_eq!(pads(0), vec![options.palette.pad, options.palette.pad]);
        assert_eq!(
            pads(3),
            vec![
                options.palette.pad.faded(options.inactive_alpha),
                options.palette.pad
            ],
            "the front SMD is crisp while looking at the back"
        );
    }

    #[test]
    fn a_keepout_is_drawn_in_its_own_colour() {
        let mut board = Board::new();
        board.keepouts.insert(copperweft_model::Keepout::antenna(
            "ANT",
            Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("5", "2"))),
        ));
        let options = RenderOptions::default();
        let camera = Camera::fitting(
            Aabb::from_corners(p("-1", "-1"), p("6", "3")),
            Viewport::new(800.0, 600.0),
        );
        let scene = build(
            &board,
            &camera,
            Viewport::new(800.0, 600.0),
            &Selection::new(),
            &ToolState::Idle,
            None,
            &options,
        );
        assert!(
            scene
                .items
                .iter()
                .any(|item| item.color == options.palette.keepout),
            "the keepout is not drawn"
        );
    }

    /// ★ A keepout is drawn **on top of the copper**. Hidden under a zone, there
    /// is no telling whether it applies. Only the ones that apply to the layer
    /// being looked at are filled.
    #[test]
    fn a_keepout_is_drawn_over_the_copper_of_its_layer() {
        let mut board = board_with_a_track_on(L1);
        board.keepouts.insert(copperweft_model::Keepout::new(
            Contour::from_aabb(Aabb::from_corners(p("-1", "-1"), p("1", "1"))),
            copperweft_model::KeepoutScope::Layers { layers: vec![L1] },
            copperweft_model::KeepoutRules::COPPER_FREE,
        ));
        let fills = |layer: CopperLayer| {
            let options = RenderOptions {
                active_layer: layer,
                ..RenderOptions::default()
            };
            let scene = scene(&board, &options);
            let fill = options.palette.keepout.faded(options.keepout_alpha);
            let copper = scene
                .items
                .iter()
                .rposition(|item| item.color == options.palette.layer(L1, L4));
            let keepout = scene.items.iter().position(|item| item.color == fill);
            (copper, keepout)
        };
        let (copper, keepout) = fills(L1);
        assert!(keepout.is_some(), "not filled on a layer it applies to");
        assert!(copper < keepout, "the keepout is under the copper");
        assert_eq!(fills(L4).1, None, "filled on a layer it does not apply to");
    }

    #[test]
    fn the_board_outline_is_drawn_first() {
        let mut board = board_with_a_track_on(L1);
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            p("-3", "-3"),
            p("3", "3"),
        )));
        let options = RenderOptions::default();
        let scene = scene(&board, &options);
        // Face → frame → copper. The face shows "how far the board extends", and
        // the frame is drawn on top of it.
        assert_eq!(scene.items[0].color, options.palette.board);
        assert_eq!(scene.items[1].color, options.palette.outline);
    }

    /// The same input gives the same scene. The drawing does not flicker.
    #[test]
    fn building_the_same_board_twice_gives_the_same_scene() {
        let mut board = board_with_a_track_on(L1);
        board.vias.insert(Via::new(
            p("1", "1"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            L1,
            L4,
        ));
        let options = RenderOptions::default();
        assert_eq!(scene(&board, &options), scene(&board, &options));
    }

    #[test]
    fn an_empty_board_renders_nothing() {
        assert!(scene(&Board::new(), &RenderOptions::default()).is_empty());
    }

    #[test]
    fn zero_pitch_does_not_divide_by_zero() {
        let board = board_with_a_track_on(L1);
        let closest = Camera::new(p("0", "0"), 1);
        let scene = build(
            &board,
            &closest,
            VIEW,
            &Selection::new(),
            &ToolState::Idle,
            None,
            &RenderOptions::default(),
        );
        assert_eq!(scene.len(), 1);
    }

    /// A zone being drawn is shown as a **closed shape**. Open, the enclosed
    /// area cannot be read.
    #[test]
    fn the_half_drawn_zone_outline_is_closed() {
        let board = Board::new();
        let tool = ToolState::Outlining {
            points: vec![p("0", "0"), p("3", "0")],
            preview: p("3", "3"),
            layer: L1,
        };
        let options = RenderOptions::default();
        let scene = build(
            &board,
            &camera(),
            VIEW,
            &Selection::new(),
            &tool,
            None,
            &options,
        );
        match &scene.items.last().unwrap().shape {
            Shape::Line { points, closed } => {
                assert!(*closed, "it is an open line");
                assert_eq!(points.len(), 3, "the preview point is not included");
            }
            other => panic!("{other:?}"),
        }
    }

    /// **Where it snapped can be seen.** If it cannot, a person cannot draw by
    /// aiming.
    #[test]
    fn the_snap_point_is_marked() {
        let board = Board::new();
        let options = RenderOptions::default();
        let snap = copperweft_view::Snap {
            at: p("1", "1"),
            kind: copperweft_view::SnapKind::PadCenter,
        };
        let scene = build(
            &board,
            &camera(),
            VIEW,
            &Selection::new(),
            &ToolState::Idle,
            Some(snap),
            &options,
        );
        assert_eq!(scene.len(), 1, "no mark is emitted");
        assert_eq!(scene.items[0].color, options.palette.selection);
    }

    /// **The shape differs between a point that connects and the grid.** Which
    /// one it stuck to changes the result.
    #[test]
    fn a_grid_snap_looks_different_from_a_pad_snap() {
        let board = Board::new();
        let options = RenderOptions::default();
        let of = |kind| {
            build(
                &board,
                &camera(),
                VIEW,
                &Selection::new(),
                &ToolState::Idle,
                Some(copperweft_view::Snap {
                    at: p("1", "1"),
                    kind,
                }),
                &options,
            )
        };
        let pad = of(copperweft_view::SnapKind::PadCenter);
        let grid = of(copperweft_view::SnapKind::Grid);
        assert_ne!(pad.items[0].color, grid.items[0].color, "same colour");
        assert_ne!(pad.len(), grid.len(), "same shape");
    }

    /// When it has snapped to nothing, no mark is emitted.
    #[test]
    fn a_free_cursor_has_no_mark() {
        let scene = build(
            &Board::new(),
            &camera(),
            VIEW,
            &Selection::new(),
            &ToolState::Idle,
            Some(copperweft_view::Snap {
                at: p("1", "1"),
                kind: copperweft_view::SnapKind::Free,
            }),
            &RenderOptions::default(),
        );
        assert!(scene.is_empty());
    }
}
