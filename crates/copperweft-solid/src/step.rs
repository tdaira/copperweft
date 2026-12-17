//! Reads a STEP file — the format KiCad's part models come in — into
//! coloured triangles.
//!
//! A STEP model is not triangles. It is solids: faces that are pieces of
//! planes, cylinders, spheres and spline surfaces, bounded by lines, arcs
//! and spline curves. Showing one means cutting every face into triangles,
//! which is what this module is for.
//!
//! # What is read
//!
//! - Solids, shells and faces (`MANIFOLD_SOLID_BREP`, `BREP_WITH_VOIDS`,
//!   `SHELL_BASED_SURFACE_MODEL`, `ADVANCED_FACE`).
//! - Faces on planes, cylinders, cones, spheres, tori, spline surfaces
//!   (rational too), and surfaces made by pushing or turning a curve.
//! - Edges on lines, circles, ellipses and spline curves.
//! - The colour of a face or of a solid (`STYLED_ITEM`).
//! - Parts put together from other parts
//!   (`REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION`, `MAPPED_ITEM`).
//! - The unit of length: millimetres, metres or inches.
//!
//! # What is not
//!
//! **A face on a kind of surface that is not in the list is drawn flat**,
//! between its edges, and an edge on a kind of curve that is not in the list
//! is drawn straight. The model is then not exact there, but nothing is
//! missing from it. Across the models KiCad 10 ships (7245 of them), fewer
//! than one face in ten thousand is of such a kind.
//!
//! The file is taken to be well formed where it matters: a face whose edges
//! do not close is cut wrongly, not reported.

mod face;
mod file;
mod shape;

use std::collections::HashMap;
use std::rc::Rc;

use file::{File, Value};
use shape::{Curve, Frame, Knots, Patch, Spline, Surface, scaled, sub, unit_or};

use crate::mesh::{Material, Model, V3};

/// Why a STEP file gave no model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    /// The text is not a STEP file, or is cut short.
    Malformed(String),
    /// It was read, and there is no solid in it.
    Empty,
}

impl core::fmt::Display for StepError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            StepError::Malformed(why) => write!(f, "not a STEP file that can be read: {why}"),
            StepError::Empty => f.write_str("there is no solid in the file"),
        }
    }
}

impl std::error::Error for StepError {}

/// A model with no colour of its own is this grey.
const PLAIN: [f64; 3] = [0.55, 0.55, 0.53];

/// How deep parts may be nested inside parts. A file that goes deeper than
/// this refers to itself.
const DEPTH: usize = 24;

/// The triangles of a STEP file, in millimetres, in the file's own
/// coordinates.
pub fn read(text: &str) -> Result<Model, StepError> {
    read_with_status(text).map(|(model, _)| model)
}

/// Preserve a partial mesh for rendering, while flagging lost geometry
/// for consumers that depend on its extent.
pub(crate) fn read_with_status(text: &str) -> Result<(Model, bool), StepError> {
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with("ISO-10303-21") {
        return Err(StepError::Malformed(
            "it does not begin with ISO-10303-21".into(),
        ));
    }
    let file = File::parse(text).map_err(StepError::Malformed)?;
    let mut reader = Reader {
        unit: length_unit(&file),
        angle: angle_unit(&file),
        colours: colours(&file),
        file: &file,
        edges: HashMap::new(),
        faces: HashMap::new(),
        complete: std::cell::Cell::new(true),
    };
    let mut model = Model::default();
    reader.assembled(&mut model);
    if model.is_empty() {
        // Nothing hangs from a representation: take every solid as it is.
        for id in file.ids() {
            if matches!(
                file.kind(id),
                "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" | "SHELL_BASED_SURFACE_MODEL"
            ) {
                reader.item(id, &Frame::WORLD, None, 0, &mut model);
            }
        }
    }
    if model.is_empty() {
        return Err(StepError::Empty);
    }
    Ok((model, reader.complete.get()))
}

/// The millimetres in one unit of length of the file.
fn length_unit(file: &File) -> f64 {
    units(file, "LENGTH_UNIT")
        .into_iter()
        .find_map(|unit| {
            if let Some(si) = file.part(unit, "SI_UNIT") {
                let metre = si.get(1).and_then(Value::word) == Some("METRE");
                let prefix = match si.first().and_then(Value::word) {
                    None => 1000.0,
                    Some("MILLI") => 1.0,
                    Some("CENTI") => 10.0,
                    Some("DECI") => 100.0,
                    Some("MICRO") => 1e-3,
                    Some("KILO") => 1e6,
                    Some(_) => return None,
                };
                return metre.then_some(prefix);
            }
            let named = file.part(unit, "CONVERSION_BASED_UNIT")?;
            match named.first()?.text()?.to_ascii_uppercase().as_str() {
                "INCH" => Some(25.4),
                "FOOT" => Some(304.8),
                "MILLIMETRE" | "MILLIMETER" => Some(1.0),
                _ => None,
            }
        })
        .unwrap_or(1.0)
}

/// The radians in one unit of angle of the file.
fn angle_unit(file: &File) -> f64 {
    units(file, "PLANE_ANGLE_UNIT")
        .into_iter()
        .find_map(|unit| {
            if file.part(unit, "SI_UNIT").is_some() {
                return Some(1.0);
            }
            let named = file.part(unit, "CONVERSION_BASED_UNIT")?;
            named
                .first()?
                .text()?
                .eq_ignore_ascii_case("DEGREE")
                .then_some(core::f64::consts::PI / 180.0)
        })
        .unwrap_or(1.0)
}

/// The units of the first context that assigns any, that have a part named
/// `kind`.
fn units(file: &File, kind: &str) -> Vec<u32> {
    file.ids()
        .into_iter()
        .find_map(|id| file.part(id, "GLOBAL_UNIT_ASSIGNED_CONTEXT"))
        .and_then(|context| context.first())
        .map(Value::ids)
        .unwrap_or_default()
        .into_iter()
        .filter(|unit| file.part(*unit, kind).is_some())
        .collect()
}

/// The colour each styled thing (a face, a solid) is given.
fn colours(file: &File) -> HashMap<u32, [f64; 3]> {
    let mut found = HashMap::new();
    for id in file.ids() {
        for (kind, arguments) in file.parts(id) {
            if kind != "STYLED_ITEM" && kind != "OVER_RIDING_STYLED_ITEM" {
                continue;
            }
            let (Some(styles), Some(item)) = (arguments.get(1), arguments.get(2)) else {
                continue;
            };
            let colour = styles
                .ids()
                .into_iter()
                .find_map(|style| surface_colour(file, style, 0));
            if let (Some(colour), Some(item)) = (colour, item.id()) {
                // A style that overrides another comes later in the file.
                found.insert(item, colour);
            }
        }
    }
    found
}

/// The colour a style gives to surfaces. **The colour it gives to curves is
/// passed over**: that is the black of the edges.
fn surface_colour(file: &File, id: u32, depth: usize) -> Option<[f64; 3]> {
    if depth > 8 {
        return None;
    }
    for (kind, arguments) in file.parts(id) {
        match kind.as_str() {
            "CURVE_STYLE" | "POINT_STYLE" => return None,
            "FILL_AREA_STYLE_COLOUR"
            | "SURFACE_STYLE_RENDERING"
            | "SURFACE_STYLE_RENDERING_WITH_PROPERTIES" => {
                return arguments
                    .get(1)
                    .and_then(Value::id)
                    .and_then(|c| colour(file, c));
            }
            _ => {}
        }
    }
    file.parts(id)
        .iter()
        .flat_map(|(_, arguments)| arguments)
        .flat_map(|value| match value {
            Value::Ref(id) => vec![*id],
            other => other.ids(),
        })
        .find_map(|inner| surface_colour(file, inner, depth + 1))
}

fn colour(file: &File, id: u32) -> Option<[f64; 3]> {
    if let Some(rgb) = file.part(id, "COLOUR_RGB") {
        return Some([
            rgb.get(1)?.number()?,
            rgb.get(2)?.number()?,
            rgb.get(3)?.number()?,
        ]);
    }
    let named = file.part(id, "DRAUGHTING_PRE_DEFINED_COLOUR")?;
    Some(match named.first()?.text()? {
        "black" => [0.0, 0.0, 0.0],
        "white" => [1.0, 1.0, 1.0],
        "red" => [1.0, 0.0, 0.0],
        "green" => [0.0, 1.0, 0.0],
        "blue" => [0.0, 0.0, 1.0],
        "yellow" => [1.0, 1.0, 0.0],
        "magenta" => [1.0, 0.0, 1.0],
        "cyan" => [0.0, 1.0, 1.0],
        _ => return None,
    })
}

/// A colour as a material. **A STEP file says what colour a face is, not
/// what it is made of**, so metal is told by its colour: the greys of tin
/// and the yellow of gold. A white housing is brighter than tin and stays
/// matt.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Clamped to 0..=255 before the conversion"
)]
fn material([r, g, b]: [f64; 3]) -> Material {
    let byte = |part: f64| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    let brightest = r.max(g).max(b);
    let spread = brightest - r.min(g).min(b);
    let tin = spread < 0.1 && (0.6..0.87).contains(&brightest);
    let gold = r > 0.7 && g > 0.5 && b < 0.55 && r > g && g > b && spread > 0.2;
    Material {
        color: [byte(r), byte(g), byte(b)],
        metal: tin || gold,
    }
}

/// One way a part sits inside another.
struct Link {
    child: u32,
    parent: u32,
    /// Carries a point of the child into the parent.
    placed: Frame,
}

struct Reader<'a> {
    file: &'a File,
    complete: std::cell::Cell<bool>,
    unit: f64,
    angle: f64,
    colours: HashMap<u32, [f64; 3]>,
    /// The points along each edge, from its first end to its second.
    edges: HashMap<u32, Rc<Vec<V3>>>,
    /// The triangles of each face, in the file's units.
    faces: HashMap<u32, Rc<Vec<[V3; 3]>>>,
}

/// `outer` after `inner`: the placement that does `inner` first.
fn after(outer: &Frame, inner: &Frame) -> Frame {
    let turn = |direction: V3| sub(outer.out(direction), outer.origin);
    Frame {
        origin: outer.out(inner.origin),
        x: turn(inner.x),
        y: turn(inner.y),
        z: turn(inner.z),
    }
}

/// The placement that undoes `frame`.
fn undone(frame: &Frame) -> Frame {
    Frame {
        origin: frame.local([0.0; 3]),
        x: [frame.x[0], frame.y[0], frame.z[0]],
        y: [frame.x[1], frame.y[1], frame.z[1]],
        z: [frame.x[2], frame.y[2], frame.z[2]],
    }
}

fn is_representation(kind: &str) -> bool {
    kind.ends_with("SHAPE_REPRESENTATION") && kind != "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION"
}

impl<'a> Reader<'a> {
    fn arguments(&self, id: u32, kind: &str) -> Option<&'a [Value]> {
        self.file.part(id, kind)
    }

    fn triple(&self, id: u32, kind: &str) -> Option<V3> {
        let numbers = self.arguments(id, kind)?.get(1)?.numbers();
        Some([
            *numbers.first()?,
            numbers.get(1).copied().unwrap_or(0.0),
            numbers.get(2).copied().unwrap_or(0.0),
        ])
    }

    fn point(&self, id: u32) -> Option<V3> {
        self.triple(id, "CARTESIAN_POINT")
    }

    fn direction(&self, id: u32) -> Option<V3> {
        self.triple(id, "DIRECTION")
    }

    fn frame(&self, id: u32) -> Option<Frame> {
        let placement = self.arguments(id, "AXIS2_PLACEMENT_3D")?;
        let along = |index: usize| {
            placement
                .get(index)
                .and_then(Value::id)
                .and_then(|id| self.direction(id))
        };
        Some(Frame::new(
            self.point(placement.get(1)?.id()?)?,
            along(2),
            along(3),
        ))
    }

    fn vertex(&self, id: u32) -> Option<V3> {
        self.point(self.arguments(id, "VERTEX_POINT")?.get(1)?.id()?)
    }

    fn curve(&self, id: u32, depth: usize) -> Curve {
        self.known_curve(id, depth).unwrap_or_else(|| {
            self.complete.set(false);
            Curve::Unknown
        })
    }

    fn known_curve(&self, id: u32, depth: usize) -> Option<Curve> {
        if depth > 8 {
            return None;
        }
        // A curve that only names the curve it lies on.
        for wrapper in ["SURFACE_CURVE", "SEAM_CURVE", "TRIMMED_CURVE"] {
            if let Some(arguments) = self.arguments(id, wrapper) {
                return self.known_curve(arguments.get(1)?.id()?, depth + 1);
            }
        }
        if let Some(line) = self.arguments(id, "LINE") {
            let vector = self.arguments(line.get(2)?.id()?, "VECTOR")?;
            let direction = unit_or(self.direction(vector.get(1)?.id()?)?, [1.0, 0.0, 0.0]);
            return Some(Curve::Line {
                point: self.point(line.get(1)?.id()?)?,
                direction: scaled(direction, vector.get(2)?.number()?),
            });
        }
        if let Some(circle) = self.arguments(id, "CIRCLE") {
            return Some(Curve::Circle {
                frame: self.frame(circle.get(1)?.id()?)?,
                radius: circle.get(2)?.number()?,
            });
        }
        if let Some(ellipse) = self.arguments(id, "ELLIPSE") {
            return Some(Curve::Ellipse {
                frame: self.frame(ellipse.get(1)?.id()?)?,
                first: ellipse.get(2)?.number()?,
                second: ellipse.get(3)?.number()?,
            });
        }
        // A spline is one record, or its parts side by side in one (which
        // is how the weights of a rational one are added).
        let (degree, points, knots) = if self.file.kind(id) == "B_SPLINE_CURVE_WITH_KNOTS" {
            let all = self.arguments(id, "B_SPLINE_CURVE_WITH_KNOTS")?;
            (all.get(1)?, all.get(2)?, (all.get(6)?, all.get(7)?))
        } else {
            let base = self.arguments(id, "B_SPLINE_CURVE")?;
            let knots = self.arguments(id, "B_SPLINE_CURVE_WITH_KNOTS")?;
            (base.first()?, base.get(1)?, (knots.first()?, knots.get(1)?))
        };
        let points: Vec<V3> = points
            .ids()
            .into_iter()
            .map(|id| self.point(id))
            .collect::<Option<_>>()?;
        let weights = self
            .arguments(id, "RATIONAL_B_SPLINE_CURVE")
            .and_then(|weights| weights.first())
            .map(Value::numbers)
            .filter(|weights| weights.len() == points.len());
        Some(Curve::Spline(Spline {
            knots: Knots::new(
                shape::count(degree.number()?),
                &knots.1.numbers(),
                &knots.0.numbers(),
                points.len(),
            )?,
            points,
            weights,
        }))
    }

    fn surface(&self, id: u32) -> Surface {
        self.known_surface(id).unwrap_or_else(|| {
            self.complete.set(false);
            Surface::Unknown
        })
    }

    fn known_surface(&self, id: u32) -> Option<Surface> {
        let placed = |arguments: &[Value]| self.frame(arguments.get(1)?.id()?);
        let number = |arguments: &[Value], index: usize| arguments.get(index)?.number();
        if let Some(plane) = self.arguments(id, "PLANE") {
            return Some(Surface::Plane(placed(plane)?));
        }
        if let Some(cylinder) = self.arguments(id, "CYLINDRICAL_SURFACE") {
            return Some(Surface::Cylinder {
                frame: placed(cylinder)?,
                radius: number(cylinder, 2)?,
            });
        }
        if let Some(cone) = self.arguments(id, "CONICAL_SURFACE") {
            return Some(Surface::Cone {
                frame: placed(cone)?,
                radius: number(cone, 2)?,
                half_angle: number(cone, 3)? * self.angle,
            });
        }
        if let Some(sphere) = self.arguments(id, "SPHERICAL_SURFACE") {
            return Some(Surface::Sphere {
                frame: placed(sphere)?,
                radius: number(sphere, 2)?,
            });
        }
        for kind in ["TOROIDAL_SURFACE", "DEGENERATE_TOROIDAL_SURFACE"] {
            if let Some(torus) = self.arguments(id, kind) {
                return Some(Surface::Torus {
                    frame: placed(torus)?,
                    major: number(torus, 2)?,
                    minor: number(torus, 3)?,
                });
            }
        }
        if let Some(pushed) = self.arguments(id, "SURFACE_OF_LINEAR_EXTRUSION") {
            let vector = self.arguments(pushed.get(2)?.id()?, "VECTOR")?;
            return Some(Surface::Extrusion {
                curve: self.known_curve(pushed.get(1)?.id()?, 0)?,
                direction: unit_or(self.direction(vector.get(1)?.id()?)?, [0.0, 0.0, 1.0]),
            });
        }
        if let Some(turned) = self.arguments(id, "SURFACE_OF_REVOLUTION") {
            let axis = self.arguments(turned.get(2)?.id()?, "AXIS1_PLACEMENT")?;
            return Some(Surface::Revolution {
                curve: self.known_curve(turned.get(1)?.id()?, 0)?,
                frame: Frame::new(
                    self.point(axis.get(1)?.id()?)?,
                    axis.get(2)
                        .and_then(Value::id)
                        .and_then(|id| self.direction(id)),
                    None,
                ),
            });
        }
        let (degrees, grid, knots) = if self.file.kind(id) == "B_SPLINE_SURFACE_WITH_KNOTS" {
            let all = self.arguments(id, "B_SPLINE_SURFACE_WITH_KNOTS")?;
            (
                (all.get(1)?, all.get(2)?),
                all.get(3)?,
                [all.get(8)?, all.get(9)?, all.get(10)?, all.get(11)?],
            )
        } else {
            let base = self.arguments(id, "B_SPLINE_SURFACE")?;
            let knots = self.arguments(id, "B_SPLINE_SURFACE_WITH_KNOTS")?;
            (
                (base.first()?, base.get(1)?),
                base.get(2)?,
                [knots.first()?, knots.get(1)?, knots.get(2)?, knots.get(3)?],
            )
        };
        let points: Vec<Vec<V3>> = grid
            .list()
            .iter()
            .map(|row| {
                row.ids()
                    .into_iter()
                    .map(|id| self.point(id))
                    .collect::<Option<Vec<V3>>>()
            })
            .collect::<Option<_>>()?;
        let across = points.first()?.len();
        if points.iter().any(|row| row.len() != across) {
            return None;
        }
        let weights = self
            .arguments(id, "RATIONAL_B_SPLINE_SURFACE")
            .and_then(|weights| weights.first())
            .map(|rows| rows.list().iter().map(Value::numbers).collect::<Vec<_>>())
            .filter(|rows| {
                rows.len() == points.len() && rows.iter().all(|row| row.len() == across)
            });
        Some(Surface::Patch(Patch {
            u: Knots::new(
                shape::count(degrees.0.number()?),
                &knots[2].numbers(),
                &knots[0].numbers(),
                points.len(),
            )?,
            v: Knots::new(
                shape::count(degrees.1.number()?),
                &knots[3].numbers(),
                &knots[1].numbers(),
                across,
            )?,
            points,
            weights,
        }))
    }

    /// The points along an `EDGE_CURVE`, from its first end to its second.
    fn edge(&mut self, id: u32) -> Option<Rc<Vec<V3>>> {
        if let Some(known) = self.edges.get(&id) {
            return Some(Rc::clone(known));
        }
        let edge = self.arguments(id, "EDGE_CURVE")?;
        let from = self.vertex(edge.get(1)?.id()?)?;
        let to = self.vertex(edge.get(2)?.id()?)?;
        let curve = self.curve(edge.get(3)?.id()?, 0);
        let forward = edge.get(4).is_none_or(Value::truth);
        let points = Rc::new(curve.between(from, to, forward, self.unit));
        self.edges.insert(id, Rc::clone(&points));
        Some(points)
    }

    /// The points round a loop of edges. The last is joined to the first.
    fn round(&mut self, id: u32) -> Option<Vec<V3>> {
        if let Some(polygon) = self.arguments(id, "POLY_LOOP") {
            return polygon
                .get(1)?
                .ids()
                .into_iter()
                .map(|id| self.point(id))
                .collect();
        }
        let edges = self.arguments(id, "EDGE_LOOP")?.get(1)?.ids();
        let mut points = Vec::new();
        for oriented in edges {
            let arguments = self.arguments(oriented, "ORIENTED_EDGE")?;
            let as_written = arguments.get(4).is_none_or(Value::truth);
            let along = self.edge(arguments.get(3)?.id()?)?;
            // The end of one edge is the start of the next.
            let upto = along.len().saturating_sub(1);
            if as_written {
                points.extend_from_slice(&along[..upto]);
            } else {
                points.extend(along.iter().rev().take(upto));
            }
        }
        Some(points)
    }

    fn face(&mut self, id: u32) -> Rc<Vec<[V3; 3]>> {
        if let Some(known) = self.faces.get(&id) {
            return Rc::clone(known);
        }
        let mut triangles = Vec::new();
        let arguments = ["ADVANCED_FACE", "FACE_SURFACE"]
            .into_iter()
            .find_map(|kind| self.arguments(id, kind));
        if let Some(arguments) = arguments
            && let Some(surface) = arguments.get(2).and_then(Value::id)
        {
            let surface = self.surface(surface);
            let mut loops = Vec::new();
            for bound in arguments.get(1).map(Value::ids).unwrap_or_default() {
                let inner = ["FACE_BOUND", "FACE_OUTER_BOUND"]
                    .into_iter()
                    .find_map(|kind| self.arguments(bound, kind))
                    .and_then(|bound| bound.get(1))
                    .and_then(Value::id);
                // A loop that is a single point (the tip of a cone) bounds
                // nothing; one that cannot be read is left out.
                if let Some(points) = inner.and_then(|inner| self.round(inner)) {
                    loops.push(points);
                } else {
                    self.complete.set(false);
                }
            }
            face::split(&surface, &loops, self.unit, &mut triangles);
        }
        if triangles.is_empty() {
            self.complete.set(false);
        }
        let triangles = Rc::new(triangles);
        self.faces.insert(id, Rc::clone(&triangles));
        triangles
    }

    /// Adds a solid, a shell or a face — whatever `id` is — placed by
    /// `placed`. `colour` is the colour of what it is part of.
    fn item(
        &mut self,
        id: u32,
        placed: &Frame,
        colour: Option<[f64; 3]>,
        depth: usize,
        model: &mut Model,
    ) {
        if depth > DEPTH {
            self.complete.set(false);
            return;
        }
        let colour = self.colours.get(&id).copied().or(colour);
        let inside: Vec<u32> = match self.file.kind(id) {
            "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" | "FACETED_BREP" => self
                .file
                .parts(id)
                .first()
                .and_then(|(_, arguments)| arguments.get(1))
                .and_then(Value::id)
                .into_iter()
                .collect(),
            "SHELL_BASED_SURFACE_MODEL"
            | "CLOSED_SHELL"
            | "OPEN_SHELL"
            | "ORIENTED_CLOSED_SHELL" => self
                .file
                .parts(id)
                .first()
                .and_then(|(_, arguments)| arguments.get(1))
                .map(|inner| match inner {
                    Value::Ref(id) => vec![*id],
                    other => other.ids(),
                })
                .unwrap_or_default(),
            "ADVANCED_FACE" | "FACE_SURFACE" => {
                let material = material(colour.unwrap_or(PLAIN));
                let unit = self.unit;
                for triangle in self.face(id).iter() {
                    model.push(
                        triangle.map(|corner| scaled(placed.out(corner), unit)),
                        material,
                    );
                }
                return;
            }
            "MAPPED_ITEM" => {
                // A copy of another representation, put where `target` is.
                let Some(copy) = self.arguments(id, "MAPPED_ITEM") else {
                    self.complete.set(false);
                    return;
                };
                let source = copy
                    .get(1)
                    .and_then(Value::id)
                    .and_then(|map| self.arguments(map, "REPRESENTATION_MAP"));
                let origin = source
                    .and_then(|map| map.first())
                    .and_then(Value::id)
                    .and_then(|id| self.frame(id));
                let target = copy
                    .get(2)
                    .and_then(Value::id)
                    .and_then(|id| self.frame(id));
                let copied = source.and_then(|map| map.get(1)).and_then(Value::id);
                if let (Some(origin), Some(target), Some(copied)) = (origin, target, copied) {
                    let here = after(placed, &after(&target, &undone(&origin)));
                    self.representation(copied, &here, colour, depth + 1, model);
                } else {
                    self.complete.set(false);
                }
                return;
            }
            "AXIS2_PLACEMENT_3D" | "AXIS2_PLACEMENT_2D" => return,
            _ => {
                self.complete.set(false);
                return;
            }
        };
        if inside.is_empty() {
            self.complete.set(false);
        }
        for inner in inside {
            self.item(inner, placed, colour, depth + 1, model);
        }
    }

    /// Adds everything a representation lists.
    fn representation(
        &mut self,
        id: u32,
        placed: &Frame,
        colour: Option<[f64; 3]>,
        depth: usize,
        model: &mut Model,
    ) {
        let items = self
            .file
            .parts(id)
            .iter()
            .find(|(kind, _)| is_representation(kind))
            .and_then(|(_, arguments)| arguments.get(1))
            .map(Value::ids)
            .unwrap_or_default();
        let colour = self.colours.get(&id).copied().or(colour);
        if items.is_empty() {
            self.complete.set(false);
        }
        for item in items {
            self.item(item, placed, colour, depth, model);
        }
    }

    /// Adds every part, each where the file puts it.
    ///
    /// A file that is one solid has one representation and nothing else to
    /// say. A file that is an assembly has a representation for each part,
    /// and records that say "this one sits in that one, here".
    fn assembled(&mut self, model: &mut Model) {
        let file = self.file;
        let representations: Vec<u32> = file
            .ids()
            .into_iter()
            .filter(|id| {
                file.parts(*id)
                    .iter()
                    .any(|(kind, _)| is_representation(kind))
            })
            .collect();
        // Representations joined without a placement are one thing said
        // twice (a part, and its shape): `same` names one for each group.
        let mut same: HashMap<u32, u32> = representations.iter().map(|id| (*id, *id)).collect();
        let mut links = Vec::new();
        for id in file.ids() {
            let plain = file.part(id, "SHAPE_REPRESENTATION_RELATIONSHIP");
            let general = file.part(id, "REPRESENTATION_RELATIONSHIP");
            let pair =
                |arguments: &[Value]| Some((arguments.get(2)?.id()?, arguments.get(3)?.id()?));
            let Some((first, second)) = general.and_then(pair).or_else(|| {
                plain
                    .filter(|arguments| arguments.len() >= 4)
                    .and_then(pair)
            }) else {
                continue;
            };
            let moved = file
                .part(id, "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")
                .and_then(|arguments| arguments.first())
                .and_then(Value::id)
                .and_then(|id| file.part(id, "ITEM_DEFINED_TRANSFORMATION"));
            if moved.is_none()
                && file
                    .part(id, "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")
                    .is_some()
            {
                self.complete.set(false);
            }
            if let Some(moved) = moved {
                // The first representation is the part, the second what it
                // sits in; the two placements are where the part's origin is
                // in each.
                let frames = (
                    moved
                        .get(2)
                        .and_then(Value::id)
                        .and_then(|id| self.frame(id)),
                    moved
                        .get(3)
                        .and_then(Value::id)
                        .and_then(|id| self.frame(id)),
                );
                if let (Some(in_child), Some(in_parent)) = frames {
                    links.push(Link {
                        child: first,
                        parent: second,
                        placed: after(&in_parent, &undone(&in_child)),
                    });
                } else {
                    self.complete.set(false);
                }
            } else if same.contains_key(&first) && same.contains_key(&second) {
                let (a, b) = (group(&same, first), group(&same, second));
                same.insert(a.max(b), a.min(b));
            }
        }
        let children: Vec<u32> = links.iter().map(|link| group(&same, link.child)).collect();
        let roots: Vec<u32> = representations
            .iter()
            .copied()
            .filter(|id| group(&same, *id) == *id && !children.contains(id))
            .collect();
        for root in roots {
            self.hang(
                root,
                &Frame::WORLD,
                &representations,
                &same,
                &links,
                0,
                model,
            );
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "The tables of the file, read once and handed down"
    )]
    fn hang(
        &mut self,
        name: u32,
        placed: &Frame,
        representations: &[u32],
        same: &HashMap<u32, u32>,
        links: &[Link],
        depth: usize,
        model: &mut Model,
    ) {
        if depth > DEPTH {
            self.complete.set(false);
            return;
        }
        for id in representations {
            if group(same, *id) == name {
                self.representation(*id, placed, None, depth, model);
            }
        }
        for link in links {
            if group(same, link.parent) == name {
                let here = after(placed, &link.placed);
                self.hang(
                    group(same, link.child),
                    &here,
                    representations,
                    same,
                    links,
                    depth + 1,
                    model,
                );
            }
        }
    }
}

/// The name of the group a representation is in.
fn group(same: &HashMap<u32, u32>, mut id: u32) -> u32 {
    while let Some(next) = same.get(&id).copied().filter(|next| *next != id) {
        id = next;
    }
    id
}

/// A box as a STEP file, written the way a CAD kernel writes one: six plane
/// faces, twelve straight edges, one colour. One corner is at the origin and
/// `size` is the opposite one, in millimetres.
///
/// **For tests**, here and in the programs that use this crate: the models a
/// footprint really refers to belong to their library and are not copied
/// into this repository.
pub fn box_text(size: V3, colour: [f64; 3]) -> String {
    use core::fmt::Write as _;
    let mut out = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('a box'),'2;1');\nENDSEC;\nDATA;\n",
    );
    let mut next = 100u32;
    let mut put = |out: &mut String, text: String| {
        next += 1;
        let _ = writeln!(out, "#{next} = {text};");
        next
    };
    let corner = |index: usize| {
        [
            if index & 1 == 0 { 0.0 } else { size[0] },
            if index & 2 == 0 { 0.0 } else { size[1] },
            if index & 4 == 0 { 0.0 } else { size[2] },
        ]
    };
    let vertices: Vec<u32> = (0..8)
        .map(|index| {
            let [x, y, z] = corner(index);
            let point = put(&mut out, format!("CARTESIAN_POINT('',({x},{y},{z}))"));
            put(&mut out, format!("VERTEX_POINT('',#{point})"))
        })
        .collect();
    // The four corners of each face, in order round it; and the axis the
    // face looks along.
    let sides: [([usize; 4], usize, bool); 6] = [
        ([0, 2, 6, 4], 0, false),
        ([1, 3, 7, 5], 0, true),
        ([0, 1, 5, 4], 1, false),
        ([2, 3, 7, 6], 1, true),
        ([0, 1, 3, 2], 2, false),
        ([4, 5, 7, 6], 2, true),
    ];
    let mut faces = Vec::new();
    for (corners, axis, far) in sides {
        let mut edges = Vec::new();
        for step in 0..4 {
            let (from, to) = (corners[step], corners[(step + 1) % 4]);
            let [x, y, z] = corner(from);
            let way = sub(corner(to), corner(from));
            let start = put(&mut out, format!("CARTESIAN_POINT('',({x},{y},{z}))"));
            let along = put(
                &mut out,
                format!("DIRECTION('',({},{},{}))", way[0], way[1], way[2]),
            );
            let vector = put(&mut out, format!("VECTOR('',#{along},1.)"));
            let line = put(&mut out, format!("LINE('',#{start},#{vector})"));
            let edge = put(
                &mut out,
                format!(
                    "EDGE_CURVE('',#{},#{},#{line},.T.)",
                    vertices[from], vertices[to]
                ),
            );
            edges.push(put(&mut out, format!("ORIENTED_EDGE('',*,*,#{edge},.T.)")));
        }
        let list: Vec<String> = edges.iter().map(|id| format!("#{id}")).collect();
        let round = put(&mut out, format!("EDGE_LOOP('',({}))", list.join(",")));
        let bound = put(&mut out, format!("FACE_BOUND('',#{round},.T.)"));
        let mut at = [0.0; 3];
        at[axis] = if far { size[axis] } else { 0.0 };
        let mut normal = [0.0; 3];
        normal[axis] = 1.0;
        let origin = put(
            &mut out,
            format!("CARTESIAN_POINT('',({},{},{}))", at[0], at[1], at[2]),
        );
        let up = put(
            &mut out,
            format!("DIRECTION('',({},{},{}))", normal[0], normal[1], normal[2]),
        );
        let placement = put(
            &mut out,
            format!("AXIS2_PLACEMENT_3D('',#{origin},#{up},$)"),
        );
        let plane = put(&mut out, format!("PLANE('',#{placement})"));
        faces.push(put(
            &mut out,
            format!("ADVANCED_FACE('',(#{bound}),#{plane},.T.)"),
        ));
    }
    let list: Vec<String> = faces.iter().map(|id| format!("#{id}")).collect();
    let shell = put(&mut out, format!("CLOSED_SHELL('',({}))", list.join(",")));
    let solid = put(&mut out, format!("MANIFOLD_SOLID_BREP('',#{shell})"));
    let [r, g, b] = colour;
    let rgb = put(&mut out, format!("COLOUR_RGB('',{r},{g},{b})"));
    let fill = put(&mut out, format!("FILL_AREA_STYLE_COLOUR('',#{rgb})"));
    let area = put(&mut out, format!("FILL_AREA_STYLE('',(#{fill}))"));
    let surface = put(&mut out, format!("SURFACE_STYLE_FILL_AREA(#{area})"));
    let side = put(&mut out, format!("SURFACE_SIDE_STYLE('',(#{surface}))"));
    let usage = put(&mut out, format!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
    let style = put(
        &mut out,
        format!("PRESENTATION_STYLE_ASSIGNMENT((#{usage}))"),
    );
    put(
        &mut out,
        format!("STYLED_ITEM('color',(#{style}),#{solid})"),
    );
    put(
        &mut out,
        format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{solid}),$)"),
    );
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(model: &Model) -> f64 {
        model
            .triangles
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle.corners;
                shape::length(shape::cross(sub(b, a), sub(c, a))) / 2.0
            })
            .sum()
    }

    #[test]
    fn partial_assemblies_keep_readable_solids_but_warn() {
        let text = box_text([1., 2., 3.], [0.5; 3]);
        assert!(read_with_status(&text).unwrap().1);
        for entity in ["UNKNOWN_HOUSING('')", "MAPPED_ITEM('',#999998,#999999)"] {
            let mixed = text
                .replace(
                    "ADVANCED_BREP_SHAPE_REPRESENTATION('',(",
                    "ADVANCED_BREP_SHAPE_REPRESENTATION('',(#999997,",
                )
                .replace(
                    "ENDSEC;\nEND-ISO",
                    &format!("#999997 = {entity};\nENDSEC;\nEND-ISO"),
                );
            let (model, complete) = read_with_status(&mixed).unwrap();
            assert!(!model.is_empty() && !complete);
        }
    }
    #[test]
    fn a_box_is_read_with_its_size_and_its_colour() {
        let model = read(&box_text([1.0, 0.5, 0.35], [0.2, 0.4, 0.8])).expect("the box");
        assert_eq!(model.bounds(), Some(([0.0, 0.0, 0.0], [1.0, 0.5, 0.35])));
        let exact = 2.0 * (1.0 * 0.5 + 1.0 * 0.35 + 0.5 * 0.35);
        assert!((area(&model) - exact).abs() < 1e-9, "{}", area(&model));
        assert!(
            model
                .triangles
                .iter()
                .all(|triangle| triangle.material == Material::matt(51, 102, 204))
        );
    }

    /// Tin and gold are told by their colour; a white housing is not metal.
    #[test]
    fn metal_is_told_by_its_colour() {
        assert!(material([0.824, 0.82, 0.781]).metal, "pins");
        assert!(material([0.859, 0.738, 0.496]).metal, "gold");
        assert!(!material([0.895, 0.891, 0.813]).metal, "a white housing");
        assert!(!material([0.148, 0.145, 0.145]).metal, "a black package");
        assert!(!material([0.6, 0.4, 0.2]).metal, "a brown capacitor");
    }

    /// A file in inches comes out in millimetres.
    #[test]
    fn the_unit_of_the_file_is_honoured() {
        let text = box_text([1.0, 1.0, 1.0], [0.5; 3]).replace(
            "ENDSEC;\nEND-ISO",
            "#1 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );\n\
             #2 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#1);\n\
             #3 = ( CONVERSION_BASED_UNIT('INCH',#2) LENGTH_UNIT() NAMED_UNIT(#4) );\n\
             #5 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#3)) \
             REPRESENTATION_CONTEXT('','') );\nENDSEC;\nEND-ISO",
        );
        let model = read(&text).expect("the box");
        assert_eq!(model.bounds(), Some(([0.0; 3], [25.4; 3])));
    }

    /// A part that sits in another is put where the file says: here a box
    /// moved 10 along x and turned a quarter about z.
    #[test]
    fn a_part_inside_another_is_put_in_its_place() {
        let text = box_text([1.0, 2.0, 3.0], [0.5; 3]);
        let solid = text
            .lines()
            .find(|line| line.contains("ADVANCED_BREP_SHAPE_REPRESENTATION"))
            .and_then(|line| line.split(' ').next())
            .expect("the representation")
            .to_owned();
        let text = text.replace(
            "ENDSEC;\nEND-ISO",
            &format!(
                "#1 = CARTESIAN_POINT('',(0.,0.,0.));\n\
                 #2 = AXIS2_PLACEMENT_3D('',#1,$,$);\n\
                 #3 = CARTESIAN_POINT('',(10.,0.,0.));\n\
                 #4 = DIRECTION('',(0.,0.,1.));\n\
                 #5 = DIRECTION('',(0.,1.,0.));\n\
                 #6 = AXIS2_PLACEMENT_3D('',#3,#4,#5);\n\
                 #7 = SHAPE_REPRESENTATION('whole',(#2,#6),$);\n\
                 #8 = SHAPE_REPRESENTATION('part',(#2),$);\n\
                 #9 = ITEM_DEFINED_TRANSFORMATION('','',#2,#6);\n\
                 #10 = ( REPRESENTATION_RELATIONSHIP('','',#8,#7) \
                 REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#9) \
                 SHAPE_REPRESENTATION_RELATIONSHIP() );\n\
                 #11 = SHAPE_REPRESENTATION_RELATIONSHIP('','',#8,{solid});\n\
                 ENDSEC;\nEND-ISO"
            ),
        );
        let model = read(&text).expect("the assembly");
        let (min, max) = model.bounds().expect("not empty");
        // x of the part runs along y of the whole, y along −x.
        let expected = ([8.0, 0.0, 0.0], [10.0, 1.0, 3.0]);
        for axis in 0..3 {
            assert!((min[axis] - expected.0[axis]).abs() < 1e-9, "{min:?}");
            assert!((max[axis] - expected.1[axis]).abs() < 1e-9, "{max:?}");
        }
        assert_eq!(model.triangles.len(), 12, "the box is there once");
    }

    #[test]
    fn what_is_not_a_step_file_is_refused() {
        assert!(matches!(read("solid ascii"), Err(StepError::Malformed(_))));
        assert_eq!(
            read("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"),
            Err(StepError::Empty)
        );
    }
}
