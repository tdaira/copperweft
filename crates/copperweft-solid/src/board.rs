//! `Board` → [`Model`].
//!
//! # The two faces are a partition, not a stack
//!
//! Seen from outside, every point of a face of the board is exactly one of
//! four things:
//!
//! | | under the mask | in a mask opening |
//! |---|---|---|
//! | **copper** | mask over copper (the lighter green) | the finish: what solder wets |
//! | **no copper** | mask over laminate (the darker green) | bare laminate |
//!
//! So the face is cut into those four sets with boolean operations and each is
//! laid at the same height. Stacking sheets a few micrometres apart instead
//! would leave it to the depth buffer to decide, at a glancing angle, which of
//! two nearly coincident sheets is in front — and copper would flicker through
//! the mask.
//!
//! # The shapes are the fab's
//!
//! Copper is collected the way the copper Gerbers are (filled zones, tracks,
//! pads, vias), the openings are the pad outlines grown by the export's mask
//! expansion, and the legend is [`copperweft_fab::export::silkscreen`] itself.
//! A preview that drew its own idea of the mask could look right while the
//! files were wrong.
//!
//! Inner layers are not built: nothing of them can be seen.

use copperweft_fab::export::ExportOptions;
use copperweft_fab::gerber::Primitive;
use copperweft_geom::{CapStyle, Contour, Point, Polygon};
use copperweft_model::{Board, CopperLayer, PadKind, Side, SurfaceFinish, Via, circle_contour};
use copperweft_units::Nm;

use crate::mesh::{Material, Model, mm};
use crate::shapes::Shapes;

/// Curves are cut into straight pieces no further than this from the true
/// curve. Coarser than the fabrication output (1 um): at this size a via is a
/// ten-sided hole, which is round on a screen.
const ARC_TOLERANCE: Nm = Nm::new(5_000);

/// How far the legend is laid above the face. It is ink on top of the mask.
const LEGEND_LIFT: f64 = 0.012;

/// Used when a stackup says the board has no thickness.
const FALLBACK_THICKNESS: f64 = 1.6;

const MASK: Material = Material::matt(0x12, 0x56, 0x30);
const MASK_OVER_COPPER: Material = Material::matt(0x1f, 0x7c, 0x45);
const LAMINATE: Material = Material::matt(0x8e, 0x7d, 0x4a);
const EDGE: Material = Material::matt(0xa8, 0x96, 0x5c);
const LEGEND: Material = Material::matt(0xee, 0xee, 0xe8);

/// The colour of copper that is not under the mask.
fn finish(finish: SurfaceFinish) -> Material {
    match finish {
        SurfaceFinish::Enig => Material::metal(0xd8, 0xb0, 0x4c),
        SurfaceFinish::Osp => Material::metal(0xc8, 0x7e, 0x4a),
        SurfaceFinish::Hasl
        | SurfaceFinish::LeadFreeHasl
        | SurfaceFinish::ImmersionSilver
        | SurfaceFinish::ImmersionTin => Material::metal(0xb6, 0xba, 0xbe),
    }
}

/// A drilled hole, and which faces of the board it opens on.
struct Hole {
    slot: Option<Contour>,
    at: Point,
    drill: Nm,
    plated: bool,
    top: bool,
    bottom: bool,
}

impl Hole {
    fn contour(&self) -> Contour {
        self.slot
            .clone()
            .unwrap_or_else(|| circle_contour(self.at, self.drill / 2, ARC_TOLERANCE))
    }
}

/// Builds the solid board: laminate, both faces, holes, and a body for each
/// component.
///
/// With `shapes`, each part is drawn from the 3D model its footprint refers to
/// (`(model …)` in a KiCad footprint), read through `shapes`. A part whose
/// footprint has no model, or whose model file is not on this machine, gets a
/// body **guessed from its pads** ([`crate::parts`]). Afterwards `shapes` says
/// how many parts went each way ([`Shapes::tally`]) and which references could
/// not be shown ([`Shapes::problems`]).
///
/// Without `shapes`, every body is guessed. That is the board as the design
/// alone describes it: it reads no file and gives the same model on every
/// machine.
///
/// **A board with no outline gives an empty model.** There is no laminate to
/// stand anything on, and copper floating in the air would be a picture of
/// something that cannot be made.
pub fn build(board: &Board, shapes: Option<&mut Shapes>) -> Model {
    build_highlighted(board, shapes, &[])
}
/// As build, tinting selected component bodies for mechanical review.
pub fn build_highlighted(board: &Board, shapes: Option<&mut Shapes>, selected: &[String]) -> Model {
    build_with_options(board, shapes, selected, &ExportOptions::default())
}
pub fn build_with_options(
    board: &Board,
    mut shapes: Option<&mut Shapes>,
    selected: &[String],
    options: &ExportOptions,
) -> Model {
    if let Some(shapes) = shapes.as_deref_mut() {
        shapes.begin();
    }
    let mut model = Model::default();
    let Some(boundary) = board.boundary() else {
        return model;
    };
    let body = vec![Polygon::with_holes(
        boundary.clone(),
        board.outline.iter().skip(1).cloned(),
    )];
    let thickness = match mm(board.stackup.total_thickness()) {
        thickness if thickness > 0.0 => thickness,
        _ => FALLBACK_THICKNESS,
    };

    let metal = finish(board.stackup.finish);
    let holes = holes(board);

    for contour in &board.outline {
        model.wall(contour, 0.0, thickness, EDGE);
    }
    for hole in &holes {
        let wall = if hole.plated { metal } else { EDGE };
        // A hole that does not go through ends in the middle of the board.
        let (low, high) = match (hole.bottom, hole.top) {
            (true, true) => (0.0, thickness),
            (false, true) => (thickness / 2.0, thickness),
            (true, false) => (0.0, thickness / 2.0),
            (false, false) => continue,
        };
        model.wall(&hole.contour(), low, high, wall);
        if !(hole.top && hole.bottom) {
            model.sheet(&[Polygon::new(hole.contour())], thickness / 2.0, LAMINATE);
        }
    }

    let single_sided = board.stackup.copper_count() < 2;
    for side in [Side::Top, Side::Bottom] {
        let (z, outward) = match side {
            Side::Top => (thickness, 1.0),
            Side::Bottom => (0.0, -1.0),
        };
        let drilled: Vec<Polygon> = holes
            .iter()
            .filter(|hole| match side {
                Side::Top => hole.top,
                Side::Bottom => hole.bottom,
            })
            .map(|hole| Polygon::new(hole.contour()))
            .collect();
        let face = copperweft_geom::difference(&body, &drilled);
        // A one-layer board has copper on the top only.
        let copper = if single_sided && side == Side::Bottom {
            Vec::new()
        } else {
            copper_on(board, board.stackup.copper_for_side(side))
        };
        let copper = copperweft_geom::intersection(&copperweft_geom::union_all(&copper), &face);
        let open = copperweft_geom::union_all(&openings(board, side, options));

        let laminate = copperweft_geom::difference(&face, &copper);
        model.sheet(&copperweft_geom::difference(&laminate, &open), z, MASK);
        model.sheet(
            &copperweft_geom::intersection(&laminate, &open),
            z,
            LAMINATE,
        );
        model.sheet(
            &copperweft_geom::difference(&copper, &open),
            z,
            MASK_OVER_COPPER,
        );
        model.sheet(&copperweft_geom::intersection(&copper, &open), z, metal);

        // **The legend is not printed into the openings**: a fab clips it
        // there, so a designator drawn across a pad shows as cut.
        let legend = copperweft_geom::difference(&legend(board, side, options), &open);
        model.sheet(
            &copperweft_geom::intersection(&legend, &face),
            z + outward * LEGEND_LIFT,
            LEGEND,
        );
    }

    crate::parts::place(board, thickness, shapes, &mut model, selected);
    model
}

/// Every drilled hole of the board.
fn holes(board: &Board) -> Vec<Hole> {
    let (top, bottom) = (board.stackup.top(), board.stackup.bottom());
    let reaches = |via: &Via, layer: CopperLayer| {
        via.from.min(via.to) <= layer && layer <= via.from.max(via.to)
    };
    let mut holes: Vec<Hole> = board
        .vias
        .values()
        .filter(|via| via.drill > Nm::ZERO)
        .map(|via| Hole {
            slot: None,
            at: via.at,
            drill: via.drill,
            plated: true,
            top: reaches(via, top),
            bottom: reaches(via, bottom),
        })
        .collect();
    for component in board.components.values() {
        let Some(footprint) = board.footprint_of(component) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            let Some(drill) = pad.kind.drill().filter(|drill| *drill > Nm::ZERO) else {
                continue;
            };
            holes.push(Hole {
                slot: pad.slot_outline(placement, ARC_TOLERANCE),
                at: placement.apply(pad.at),
                drill,
                plated: matches!(pad.kind, PadKind::ThroughHole { .. }),
                top: true,
                bottom: true,
            });
        }
    }
    holes
}

/// The copper of one layer, as the copper Gerber of that layer has it.
pub fn copper_on(board: &Board, layer: CopperLayer) -> Vec<Polygon> {
    let mut copper = Vec::new();
    for zone in board.zones.values() {
        if zone.covers(layer)
            && let Some(filled) = &zone.filled
        {
            copper.extend(filled.iter().cloned());
        }
    }
    for track in board.tracks.values() {
        if track.layer == layer {
            copper.extend(track.copper());
        }
    }
    for component in board.components.values() {
        let Some(footprint) = board.footprint_of(component) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            if pad
                .copper_layers(&board.stackup, component.side)
                .contains(&layer)
            {
                copper.push(Polygon::new(pad.outline_in_board(placement, ARC_TOLERANCE)));
            }
        }
    }
    for via in board.vias.values() {
        if via.connects(layer) {
            copper.push(Polygon::new(circle_contour(
                via.at,
                via.diameter / 2,
                ARC_TOLERANCE,
            )));
        }
    }
    copper
}

/// The solder mask openings of one side, as the mask Gerber has them: each pad
/// grown by the export's expansion, a through-hole pad on both sides. Vias
/// stay under the mask.
fn openings(board: &Board, side: Side, options: &ExportOptions) -> Vec<Polygon> {
    let mut open = Vec::new();
    for component in board.components.values() {
        let Some(footprint) = board.footprint_of(component) else {
            continue;
        };
        let placement = component.transform();
        open.extend(
            footprint
                .openings
                .iter()
                .filter(|o| !o.paste && (o.side == component.side) == (side == Side::Top))
                .map(|o| o.polygon.transformed(placement)),
        );
        for pad in &footprint.pads {
            let here = match pad.kind {
                PadKind::ThroughHole { .. } => true,
                PadKind::Smd | PadKind::NonPlated { .. } => {
                    // The pad's own side, turned over with the component.
                    let on = match component.side {
                        Side::Top => pad.side,
                        Side::Bottom => pad.side.flipped(),
                    };
                    on == side
                }
            };
            if !here || pad.no_mask {
                continue;
            }
            let outline = Polygon::new(pad.outline_in_board(placement, ARC_TOLERANCE));
            open.extend(copperweft_geom::offset(
                std::slice::from_ref(&outline),
                pad.mask_expansion.unwrap_or(options.mask_expansion),
                copperweft_geom::JoinStyle::CLEARANCE,
            ));
        }
    }
    open
}

/// The legend of one side as filled shapes: the strokes of the silkscreen
/// Gerber given their line width.
fn legend(board: &Board, side: Side, options: &ExportOptions) -> Vec<Polygon> {
    let sheet = copperweft_fab::export::silkscreen(board, side, options);
    let mut ink = Vec::new();
    for primitive in &sheet.primitives {
        match primitive {
            Primitive::Draw {
                aperture, points, ..
            } => {
                ink.extend(copperweft_geom::stroke_open(
                    points,
                    aperture.diameter,
                    CapStyle::Round,
                ));
            }
            Primitive::Flash { aperture, at, .. } => {
                ink.push(aperture.shape_at(*at, ARC_TOLERANCE));
            }
            Primitive::Region { polygon, .. } => ink.push(polygon.clone()),
        }
    }
    copperweft_geom::union_all(&ink)
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::Aabb;
    use copperweft_model::{Component, Footprint, Pad, PadShape, Track};
    use copperweft_units::mm as length;

    fn at(x: &str, y: &str) -> Point {
        Point::new(length(x).unwrap(), length(y).unwrap())
    }

    /// A 10 x 10 mm board centred on the origin.
    fn blank() -> Board {
        let mut board = Board::new();
        board.outline = vec![Contour::from_aabb(Aabb::from_corners(
            at("-5", "-5"),
            at("5", "5"),
        ))];
        board
    }

    /// The area of everything of this material lying flat at height `z`, in mm².
    fn area_at(model: &Model, material: Material, z: f64) -> f64 {
        model
            .triangles
            .iter()
            .filter(|triangle| {
                triangle.material == material
                    && triangle
                        .corners
                        .iter()
                        .all(|corner| (corner[2] - z).abs() < 1e-9)
            })
            .map(|triangle| {
                let [a, b, c] = triangle.corners;
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum()
    }

    fn thickness(board: &Board) -> f64 {
        mm(board.stackup.total_thickness())
    }

    /// The box every corner of the triangles of this material lies in.
    fn extent(model: &Model, material: Material) -> ([f64; 3], [f64; 3]) {
        let only = Model {
            triangles: model
                .triangles
                .iter()
                .filter(|triangle| triangle.material == material)
                .copied()
                .collect(),
        };
        only.bounds().expect("nothing of that material")
    }

    fn near(found: ([f64; 3], [f64; 3]), wanted: ([f64; 3], [f64; 3])) -> bool {
        (0..3).all(|axis| {
            (found.0[axis] - wanted.0[axis]).abs() < 1e-6
                && (found.1[axis] - wanted.1[axis]).abs() < 1e-6
        })
    }

    /// A part whose footprint refers to a model is that model: standing on
    /// the top face, or hanging from the bottom one, turned over.
    #[test]
    fn a_part_is_drawn_from_the_model_its_footprint_refers_to() {
        let directory =
            std::env::temp_dir().join(format!("copperweft-solid-board-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("a directory");
        let blue = [0.2, 0.4, 0.8];
        // 1 x 0.5 x 0.4 mm, one corner at the footprint's origin.
        std::fs::write(
            directory.join("part.step"),
            crate::step::box_text([1.0, 0.5, 0.4], blue),
        )
        .expect("the file");

        let mut board = blank();
        let pad = Pad::smd(
            "1",
            PadShape::Rect {
                width: length("0.4").unwrap(),
                height: length("0.4").unwrap(),
            },
            Point::ORIGIN,
        );
        let footprint = board.add_footprint(
            Footprint::new("C_0402")
                .with_pads([pad])
                .with_model(copperweft_model::ModelRef::new("part.step")),
        );
        board.add_component(Component::new("C1", footprint, at("2", "1")));
        board.add_component(Component::new("C2", footprint, at("-2", "-1")).on_side(Side::Bottom));

        let mut shapes = Shapes::new();
        shapes.near(vec![directory.clone()]);
        let model = build(&board, Some(&mut shapes));
        assert_eq!(
            shapes.tally(),
            crate::shapes::Tally {
                from_files: 2,
                guessed: 0
            }
        );
        assert!(shapes.problems().is_empty());

        let top = thickness(&board);
        let blue = Material::matt(51, 102, 204);
        let above = Model {
            triangles: model
                .triangles
                .iter()
                .filter(|triangle| triangle.corners.iter().all(|corner| corner[2] >= top))
                .copied()
                .collect(),
        };
        assert!(near(
            extent(&above, blue),
            ([2.0, 1.0, top], [3.0, 1.5, top + 0.4])
        ));
        let below = Model {
            triangles: model
                .triangles
                .iter()
                .filter(|triangle| triangle.corners.iter().all(|corner| corner[2] <= 0.0))
                .copied()
                .collect(),
        };
        let (min, max) = extent(&below, blue);
        assert!(
            (min[2] + 0.4).abs() < 1e-6 && max[2].abs() < 1e-6,
            "{min:?} {max:?}"
        );
        // Turned over, it is still 1 x 0.5 mm with a corner on the part's origin.
        assert!((max[0] - min[0] - 1.0).abs() < 1e-6 && (max[1] - min[1] - 0.5).abs() < 1e-6);
        assert!(min[0].min(max[0] - 1.0) <= -2.0 + 1e-6 && max[0] >= -2.0 - 1e-6);

        // Without the files, the same board is the guessed bodies: none of it blue.
        let guessed = build(&board, None);
        assert!(
            guessed
                .triangles
                .iter()
                .all(|triangle| triangle.material != blue)
        );
        let _ = std::fs::remove_dir_all(directory);
    }

    /// The reference is a path into a library that may not be on this
    /// machine. The part is then drawn as if it had no model, and the
    /// reference is listed.
    #[test]
    fn a_part_whose_model_is_not_there_is_guessed() {
        let mut board = blank();
        let pads = [-1, 1].map(|side| {
            Pad::smd(
                if side < 0 { "1" } else { "2" },
                PadShape::Rect {
                    width: length("0.5").unwrap(),
                    height: length("0.6").unwrap(),
                },
                Point::new(length("0.5").unwrap() * side, length("0").unwrap()),
            )
        });
        let written = "${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/nowhere.step";
        let footprint = board.add_footprint(
            Footprint::new("C_0402")
                .with_pads(pads)
                .with_model(copperweft_model::ModelRef::new(written)),
        );
        board.add_component(Component::new("C1", footprint, Point::ORIGIN));
        let mut shapes = Shapes::new();
        let model = build(&board, Some(&mut shapes));
        assert_eq!(model, build(&board, None));
        assert_eq!(shapes.tally().guessed, 1);
        assert_eq!(
            shapes.problems().get(written),
            Some(&crate::shapes::Problem::NotFound)
        );
    }

    #[test]
    fn a_board_with_no_outline_has_no_model() {
        assert!(build(&Board::new(), None).is_empty());
    }

    #[test]
    fn a_bare_board_is_mask_on_both_faces_and_as_thick_as_its_stackup() {
        let board = blank();
        let model = build(&board, None);
        let top = thickness(&board);
        let (min, max) = model.bounds().unwrap();
        assert!((min[2] - 0.0).abs() < 1e-9 && (max[2] - top).abs() < 1e-9);
        assert!((area_at(&model, MASK, top) - 100.0).abs() < 1e-6);
        assert!((area_at(&model, MASK, 0.0) - 100.0).abs() < 1e-6);
        assert!(area_at(&model, MASK_OVER_COPPER, top) < 1e-9);
    }

    /// The four kinds of surface add up to the face: nothing is drawn twice
    /// and nothing is left out.
    #[test]
    fn a_pad_is_bare_metal_and_a_track_is_under_the_mask() {
        let mut board = blank();
        let footprint = board.add_footprint(Footprint::new("P").with_pads([Pad::smd(
            "1",
            PadShape::Rect {
                width: length("1").unwrap(),
                height: length("2").unwrap(),
            },
            Point::ORIGIN,
        )]));
        board.add_component(Component::new("TP1", footprint, at("-2", "0")));
        board.add_track(Track::segment(
            at("1", "-3"),
            at("1", "3"),
            length("0.5").unwrap(),
            CopperLayer::TOP,
        ));
        let model = build(&board, None);
        let top = thickness(&board);
        let metal = finish(board.stackup.finish);

        // The pad: 1 x 2 mm of finish, inside an opening 0.05 mm larger all round.
        assert!((area_at(&model, metal, top) - 2.0).abs() < 1e-3);
        let ring = area_at(&model, LAMINATE, top);
        assert!(ring > 0.25 && ring < 0.35, "the bare ring is {ring} mm²");
        // The track: 6 mm long, 0.5 mm wide, with round ends.
        let track = area_at(&model, MASK_OVER_COPPER, top);
        assert!((track - 3.196).abs() < 0.01, "the track is {track} mm²");
        let all = area_at(&model, MASK, top) + ring + track + area_at(&model, metal, top);
        assert!((all - 100.0).abs() < 1e-3, "the face adds up to {all} mm²");
        board.footprints.get_mut(footprint).unwrap().pads[0].no_mask = true;
        assert!(openings(&board, Side::Top, &ExportOptions::default()).is_empty());
        // Nothing of it is on the bottom.
        assert!((area_at(&model, MASK, 0.0) - 100.0).abs() < 1e-6);
    }

    #[test]
    fn a_via_is_a_hole_through_both_faces_and_stays_under_the_mask() {
        let mut board = blank();
        board.add_via(Via::through(
            Point::ORIGIN,
            length("0.6").unwrap(),
            length("0.3").unwrap(),
            &board.stackup,
        ));
        let model = build(&board, None);
        let top = thickness(&board);
        let metal = finish(board.stackup.finish);
        let hole = core::f64::consts::PI * 0.15 * 0.15;
        let ring = core::f64::consts::PI * 0.3 * 0.3 - hole;
        for z in [0.0, top] {
            assert!((area_at(&model, MASK_OVER_COPPER, z) - ring).abs() < 0.01);
            assert!((area_at(&model, MASK, z) - (100.0 - ring - hole)).abs() < 0.01);
            assert!(area_at(&model, metal, z) < 1e-9);
        }
        // The barrel: plated, from one face to the other.
        assert!(model.triangles.iter().any(|triangle| {
            triangle.material == metal
                && triangle.corners.iter().any(|corner| corner[2] == 0.0)
                && triangle.corners.iter().any(|corner| corner[2] == top)
        }));
    }

    #[test]
    fn the_designator_is_printed_on_the_side_the_component_is_on() {
        let mut board = blank();
        let footprint = board.add_footprint(Footprint::new("P").with_pads([Pad::smd(
            "1",
            PadShape::Circle {
                diameter: length("1").unwrap(),
            },
            Point::ORIGIN,
        )]));
        board.add_component(Component::new("TP1", footprint, Point::ORIGIN).on_side(Side::Bottom));
        let model = build(&board, None);
        let top = thickness(&board);
        assert!(area_at(&model, LEGEND, -LEGEND_LIFT) > 0.1);
        assert!(area_at(&model, LEGEND, top + LEGEND_LIFT) < 1e-9);
    }
}
