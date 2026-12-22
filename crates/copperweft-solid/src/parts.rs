//! A body for each component: the 3D model its footprint refers to when
//! there is one to read, and otherwise one **guessed from what the footprint
//! does say**.
//!
//! # The model the footprint refers to
//!
//! A footprint can name 3D model files ([`ModelRef`](copperweft_model::ModelRef),
//! KiCad's `(model …)`). When the files can be found and read
//! ([`Shapes`]), the part is drawn from them, and nothing is guessed.
//!
//! # Why a guess otherwise
//!
//! A footprint drawn up from a datasheet holds pads, a courtyard and a
//! silkscreen outline: no height and no picture of the part. And a model that
//! is referred to may not be on this machine — the reference is a path into
//! a library, not the file. Leaving such components out would make the
//! preview a bare board, which hides exactly what a person opens it to see:
//! what stands where, and how crowded it is. So each such component gets a
//! block (or a few) of roughly the right size and colour, derived from:
//!
//! - the **pads**: a two-pad part lies between its pads; a leadless package
//!   covers them; a leaded one sits between its rows of pads. A hole inside a
//!   surface-mount pad of the same name is a thermal via, not a pin;
//! - the **reference designator's letters**: `C` is a ceramic capacitor, `R`
//!   a resistor, `Y` a crystal, and so on;
//! - the **footprint's name**: `SOIC`, `QFP`, `SOT` have leads; `TestPad`,
//!   `EdgeClip` and the like are copper only and get no body.
//!
//! The heights are typical values for the kind of part, not this part's. The
//! preview must not be used to check clearance under an enclosure.
//!
//! Everything here is in the footprint's own coordinates, in millimetres,
//! with heights measured from the face the component is mounted on. A
//! negative height is inside or beyond the board (the tail of a through-hole
//! pin).

use copperweft_geom::{Aabb, Point, Transform};
use copperweft_model::{Board, Component, Footprint, Pad, PadKind, Side};

use crate::mesh::{Material, Model, mm};
use crate::shapes::Shapes;

const TIN: Material = Material::metal(0xc8, 0xc8, 0xc4);
const GOLD_PIN: Material = Material::metal(0xd4, 0xad, 0x4a);
const PACKAGE: Material = Material::matt(0x24, 0x24, 0x27);
const PACKAGE_MARK: Material = Material::matt(0x5c, 0x5c, 0x62);
const CERAMIC: Material = Material::matt(0xb5, 0x97, 0x6a);
const RESISTOR: Material = Material::matt(0x1c, 0x1c, 0x1f);
const FERRITE: Material = Material::matt(0x46, 0x46, 0x4b);
const LED: Material = Material::matt(0xec, 0xe4, 0xb4);
const CRYSTAL_BASE: Material = Material::matt(0x7d, 0x6b, 0x52);
const CRYSTAL_LID: Material = Material::metal(0xbc, 0xbe, 0xc2);
const HEADER: Material = Material::matt(0x1e, 0x1e, 0x20);
const TERMINAL: Material = Material::matt(0x2c, 0x5f, 0xa8);

/// How far a through-hole pin sticks out of the far side of the board.
const PIN_TAIL: f64 = 1.5;

/// An axis-aligned rectangle in the footprint's coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl Rect {
    fn of(bounds: Aabb) -> Self {
        Self {
            min: [mm(bounds.min().x), mm(bounds.min().y)],
            max: [mm(bounds.max().x), mm(bounds.max().y)],
        }
    }

    fn around(center: [f64; 2], half: [f64; 2]) -> Self {
        Self {
            min: [center[0] - half[0], center[1] - half[1]],
            max: [center[0] + half[0], center[1] + half[1]],
        }
    }

    pub fn size(self) -> [f64; 2] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1]]
    }

    pub fn center(self) -> [f64; 2] {
        [
            (self.min[0] + self.max[0]) / 2.0,
            (self.min[1] + self.max[1]) / 2.0,
        ]
    }

    fn short_side(self) -> f64 {
        self.size()[0].min(self.size()[1])
    }

    fn union(self, other: Rect) -> Rect {
        Rect {
            min: [self.min[0].min(other.min[0]), self.min[1].min(other.min[1])],
            max: [self.max[0].max(other.max[0]), self.max[1].max(other.max[1])],
        }
    }

    fn inflated(self, by: f64) -> Rect {
        Rect {
            min: [self.min[0] - by, self.min[1] - by],
            max: [self.max[0] + by, self.max[1] + by],
        }
    }

    fn is_solid(self) -> bool {
        self.size()[0] > 1e-6 && self.size()[1] > 1e-6
    }
}

/// One block of a body: `area`, from height `from` to height `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub area: Rect,
    pub from: f64,
    pub to: f64,
    pub material: Material,
}

/// The dot that marks pin 1 on top of a package.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub at: [f64; 2],
    pub radius: f64,
    pub height: f64,
}

/// What stands on a footprint. Empty for copper-only footprints.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    pub blocks: Vec<Block>,
    pub mark: Option<Mark>,
}

/// The letters a reference designator starts with, in upper case (`C12` → `C`).
fn letters(reference: &str) -> String {
    reference
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .map(|letter| letter.to_ascii_uppercase())
        .collect()
}

/// A declared model takes precedence over the fallback naming convention.
pub fn copper_only(component: &Component, footprint: &Footprint) -> bool {
    footprint.models.is_empty()
        && is_copper_only(
            &letters(&component.reference),
            &footprint.name.to_ascii_uppercase(),
        )
}

/// Footprints that are copper and nothing else.
fn is_copper_only(letters: &str, name: &str) -> bool {
    matches!(letters, "TP" | "FID" | "H" | "MH" | "ANT" | "AE")
        || [
            "TESTPAD",
            "TESTPOINT",
            "TEST_PAD",
            "EDGECLIP",
            "EDGE_CLIP",
            "FIDUCIAL",
            "MOUNTINGHOLE",
            "MOUNTING_HOLE",
            "ANTENNA",
        ]
        .iter()
        .any(|word| name.contains(word))
}

/// Packages whose pads are the feet of leads that come out of the sides.
fn has_leads(name: &str) -> bool {
    ["SOIC", "SOP", "QFP", "SOT", "SO-", "SC70", "DPAK"]
        .iter()
        .any(|word| name.contains(word))
}

/// A hole that carries heat (or current) away from a surface-mount pad, such as those under a
/// QFN: footprints hold them as through-hole pads with the name of the pad they are in. **No pin
/// goes through it.** Taken for one, it made the package a pin header.
fn is_thermal_via(hole: &Pad, footprint: &Footprint) -> bool {
    footprint.pads.iter().any(|pad| {
        matches!(pad.kind, PadKind::Smd)
            && pad.name == hole.name
            && pad.bounds_in_board(Transform::IDENTITY).contains(hole.at)
    })
}

/// The body of a component: `thickness` is the board's, which a through-hole
/// pin has to cross.
pub fn body(component: &Component, footprint: &Footprint, thickness: f64) -> Body {
    let letters = letters(&component.reference);
    let name = footprint.name.to_ascii_uppercase();
    if component.dnp || is_copper_only(&letters, &name) {
        return Body::default();
    }
    let local = |pad: &Pad| Rect::of(pad.bounds_in_board(Transform::IDENTITY));
    let through: Vec<&Pad> = footprint
        .pads
        .iter()
        .filter(|pad| matches!(pad.kind, PadKind::ThroughHole { .. }))
        .filter(|pad| !is_thermal_via(pad, footprint))
        .collect();
    if !through.is_empty() {
        return pinned(&through, &name, thickness);
    }
    // The pads on the face the body stands on.
    let pads: Vec<(&Pad, Rect)> = footprint
        .pads
        .iter()
        .filter(|pad| matches!(pad.kind, PadKind::Smd) && pad.side == Side::Top)
        .map(|pad| (pad, local(pad)))
        .collect();
    let Some(bounds) = pads.iter().map(|(_, area)| *area).reduce(Rect::union) else {
        return Body::default();
    };
    let two_pad = matches!(letters.as_str(), "C" | "R" | "L" | "FB" | "D" | "F" | "LED");
    if two_pad && pads.len() == 2 {
        return Body {
            blocks: chip(&letters, pads[0].1, pads[1].1),
            mark: None,
        };
    }
    if matches!(letters.as_str(), "Y" | "X" | "XTAL") || name.contains("CRYSTAL") {
        return crystal(bounds);
    }
    package(&pads, bounds, has_leads(&name))
}

/// A two-terminal chip: a body between two metal ends.
fn chip(letters: &str, a: Rect, b: Rect) -> Vec<Block> {
    let (from, to) = (a.center(), b.center());
    let along = usize::from((from[0] - to[0]).abs() < (from[1] - to[1]).abs());
    let across = 1 - along;
    let pad_length = a.size()[along].max(b.size()[along]);
    let pad_width = a.size()[across].min(b.size()[across]);
    // The terminals reach a little past the pad centres; the body is a little
    // narrower than the pads it is soldered to.
    let length = (from[along] - to[along]).abs() + 0.35 * pad_length;
    let width = 0.9 * pad_width;
    let (material, height) = match letters {
        "C" => (CERAMIC, width.min(1.25)),
        "R" => (RESISTOR, (0.45 * width).clamp(0.2, 0.6)),
        "L" | "FB" => (FERRITE, (0.8 * width).min(1.0)),
        "LED" => (LED, (0.6 * width).min(0.8)),
        _ => (PACKAGE, (0.6 * width).min(1.0)),
    };
    let start = (from[along] + to[along]) / 2.0 - length / 2.0;
    let middle = (from[across] + to[across]) / 2.0;
    let cap = 0.22 * length;
    let piece = |low: f64, high: f64, material: Material| {
        let mut area = Rect {
            min: [0.0; 2],
            max: [0.0; 2],
        };
        area.min[along] = start + low;
        area.max[along] = start + high;
        area.min[across] = middle - width / 2.0;
        area.max[across] = middle + width / 2.0;
        Block {
            area,
            from: 0.0,
            to: height,
            material,
        }
    };
    vec![
        piece(0.0, cap, TIN),
        piece(cap, length - cap, material),
        piece(length - cap, length, TIN),
    ]
}

/// A crystal: a ceramic base with a metal lid.
fn crystal(bounds: Rect) -> Body {
    let height = (0.35 * bounds.short_side()).clamp(0.45, 1.0);
    let base = 0.4 * height;
    let lid = bounds.inflated(-0.08 * bounds.short_side());
    let mut blocks = vec![Block {
        area: bounds,
        from: 0.0,
        to: base,
        material: CRYSTAL_BASE,
    }];
    if lid.is_solid() {
        blocks.push(Block {
            area: lid,
            from: base,
            to: height,
            material: CRYSTAL_LID,
        });
    }
    Body { blocks, mark: None }
}

/// An integrated circuit, or anything else with pads on one face.
fn package(pads: &[(&Pad, Rect)], bounds: Rect, leaded: bool) -> Body {
    let mut blocks = Vec::new();
    let mut area = bounds;
    let mut standoff = 0.02;
    if leaded {
        // The body sits between the rows of pads: on the axis a pad is long
        // in, it stops where the pads begin.
        let mut shrink = [0.0f64; 2];
        for (_, pad) in pads {
            let [width, height] = pad.size();
            if width > 1.15 * height {
                shrink[0] = shrink[0].max(0.95 * width);
            } else if height > 1.15 * width {
                shrink[1] = shrink[1].max(0.95 * height);
            }
        }
        let mut between = bounds;
        for axis in 0..2 {
            if shrink[axis] > 0.0 {
                between.min[axis] += shrink[axis];
                between.max[axis] -= shrink[axis];
            } else {
                // No row on this axis: the body overhangs the end pads a little.
                between.min[axis] -= 0.3;
                between.max[axis] += 0.3;
            }
        }
        if between.size()[0] > 0.4 && between.size()[1] > 0.4 {
            area = between;
            standoff = 0.1;
            blocks.extend(pads.iter().map(|(_, pad)| Block {
                area: *pad,
                from: 0.0,
                to: 0.2,
                material: TIN,
            }));
        }
    }
    let height = match (leaded, area.short_side()) {
        (true, short) if short < 2.2 => 1.1,
        (true, _) => 1.5,
        (false, short) if short < 3.5 => 0.55,
        (false, _) => 0.85,
    };
    blocks.push(Block {
        area,
        from: standoff,
        to: height,
        material: PACKAGE,
    });
    // Pin 1: a dot in the corner of the body nearest to it.
    let first = pads
        .iter()
        .find(|(pad, _)| matches!(pad.name.as_str(), "1" | "A1"))
        .or(pads.first());
    let mark = first.map(|(_, pad)| {
        let short = area.short_side();
        let inset = (0.14 * short).max(0.3).min(short / 3.0);
        let near = pad.center();
        let middle = area.center();
        let corner = |axis: usize| {
            if near[axis] < middle[axis] {
                area.min[axis] + inset
            } else {
                area.max[axis] - inset
            }
        };
        Mark {
            at: [corner(0), corner(1)],
            radius: (0.07 * short).clamp(0.08, 0.3).min(inset * 0.8),
            height,
        }
    });
    Body { blocks, mark }
}

/// A part with pins through the board: a pin header, or a terminal block.
fn pinned(pads: &[&Pad], name: &str, thickness: f64) -> Body {
    let terminal = name.contains("TERMINAL");
    let (margin, height, material) = if terminal {
        (2.6, 10.0, TERMINAL)
    } else {
        (0.45, 2.5, HEADER)
    };
    let mut blocks = Vec::new();
    let housing = pads
        .iter()
        .map(|pad| Rect::of(pad.bounds_in_board(Transform::IDENTITY)))
        .reduce(Rect::union);
    if let Some(housing) = housing {
        blocks.push(Block {
            area: housing.inflated(margin),
            from: 0.0,
            to: height,
            material,
        });
    }
    for pad in pads {
        let drill = pad.kind.drill().map_or(1.0, mm);
        let half = (0.3 * drill).min(0.32);
        blocks.push(Block {
            area: Rect::around([mm(pad.at.x), mm(pad.at.y)], [half, half]),
            from: -(thickness + PIN_TAIL),
            // A header's pins stand above its housing; a terminal's are inside it.
            to: if terminal { height - 0.5 } else { 8.5 },
            material: if terminal { TIN } else { GOLD_PIN },
        });
    }
    Body { blocks, mark: None }
}

/// Stands every component's body on its side of the board.
pub(crate) fn place(
    board: &Board,
    thickness: f64,
    mut shapes: Option<&mut Shapes>,
    model: &mut Model,
    selected: &[String],
) {
    for component in board.components.values() {
        let Some(footprint) = board.footprint_of(component) else {
            continue;
        };
        let start = model.triangles.len();
        draw_component(
            component,
            footprint,
            thickness,
            shapes.as_deref_mut(),
            model,
        );
        if selected.contains(&component.reference) {
            for t in &mut model.triangles[start..] {
                t.material = Material::matt(255, 49, 25);
            }
        }
    }
}

/// World-space geometry using the same placement and model seating as the preview.
/// The boolean means all referenced models were read, without fallback blocks.
pub fn placed_model(
    component: &Component,
    footprint: &Footprint,
    thickness: f64,
    shapes: &mut Shapes,
) -> (Model, bool) {
    let mut model = Model::default();
    let complete = draw_component(component, footprint, thickness, Some(shapes), &mut model);
    (model, complete)
}
fn draw_component(
    component: &Component,
    footprint: &Footprint,
    thickness: f64,
    shapes: Option<&mut Shapes>,
    model: &mut Model,
) -> bool {
    let placement = component.transform();
    let on_board = |at: [f64; 2]| {
        let moved = placement.apply(Point::from_nm(nm(at[0]), nm(at[1])));
        [mm(moved.x), mm(moved.y)]
    };
    let lifted = |height: f64| match component.side {
        Side::Top => thickness + height,
        Side::Bottom => -height,
    };
    if let Some(shapes) = shapes {
        // Every model of the footprint that can be read. One that cannot
        // is noted in `shapes`; if none can, the body is guessed.
        let read: Vec<_> = footprint
            .models
            .iter()
            .filter_map(|reference| Some((reference, shapes.model_with_status(&reference.path)?)))
            .collect();
        if read.is_empty() {
            shapes.tally.guessed += 1;
        } else {
            shapes.tally.from_files += 1;
            let complete =
                read.len() == footprint.models.len() && read.iter().all(|(_, (_, ok))| *ok);
            for (reference, (shape, _)) in read {
                for triangle in &shape.triangles {
                    let corners = triangle.corners.map(|corner| {
                        let [x, y, z] = crate::shapes::seated(reference, corner);
                        let [x, y] = on_board([x, y]);
                        [x, y, lifted(z)]
                    });
                    model.push(corners, triangle.material);
                }
            }
            return complete;
        }
    }
    let body = body(component, footprint, thickness);
    for block in &body.blocks {
        let Rect { min, max } = block.area;
        let base = [
            [min[0], min[1]],
            [max[0], min[1]],
            [max[0], max[1]],
            [min[0], max[1]],
        ]
        .map(on_board);
        model.block(base, lifted(block.from), lifted(block.to), block.material);
    }
    if let Some(mark) = body.mark {
        const SIDES: u32 = 16;
        // Just clear of the top of the package, so that it is not the
        // same surface as the package.
        let z = lifted(mark.height + 0.004);
        let rim = |step: u32| {
            let angle = core::f64::consts::TAU * f64::from(step) / f64::from(SIDES);
            let [x, y] = on_board([
                mark.at[0] + mark.radius * angle.cos(),
                mark.at[1] + mark.radius * angle.sin(),
            ]);
            [x, y, z]
        };
        let [x, y] = on_board(mark.at);
        for step in 0..SIDES {
            model.push([[x, y, z], rim(step), rim(step + 1)], PACKAGE_MARK);
        }
    }
    false
}

/// Millimetres to the nearest nanometre.
#[allow(
    clippy::cast_possible_truncation,
    reason = "A length on a board, in nanometres, is far inside i64"
)]
fn nm(millimetres: f64) -> i64 {
    (millimetres * 1e6).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{FootprintId, PadShape};
    use copperweft_units::mm as length;

    fn rect(width: &str, height: &str) -> PadShape {
        PadShape::Rect {
            width: length(width).unwrap(),
            height: length(height).unwrap(),
        }
    }

    fn at(x: &str, y: &str) -> Point {
        Point::new(length(x).unwrap(), length(y).unwrap())
    }

    /// The footprint id does not matter to `body`: it is handed the footprint.
    fn part(reference: &str) -> Component {
        let mut board = Board::new();
        let id: FootprintId = board.add_footprint(Footprint::new("unused"));
        Component::new(reference, id, Point::ORIGIN)
    }

    /// A 0402: two 0.5 x 0.6 mm pads 1 mm apart.
    fn chip_0402(name: &str) -> Footprint {
        Footprint::new(name).with_pads([
            Pad::smd("1", rect("0.5", "0.6"), at("-0.5", "0")),
            Pad::smd("2", rect("0.5", "0.6"), at("0.5", "0")),
        ])
    }

    #[test]
    fn a_capacitor_is_a_ceramic_body_between_two_metal_ends() {
        let body = body(&part("C3"), &chip_0402("C_0402"), 1.6);
        let materials: Vec<Material> = body.blocks.iter().map(|block| block.material).collect();
        assert_eq!(materials, [TIN, CERAMIC, TIN]);
        // About the size of the real part (1.0 x 0.5 x 0.5 mm), lying along its pads.
        let all = body
            .blocks
            .iter()
            .map(|block| block.area)
            .reduce(Rect::union)
            .unwrap();
        let [long, wide] = all.size();
        assert!((0.9..=1.3).contains(&long), "{long} mm long");
        assert!((0.4..=0.6).contains(&wide), "{wide} mm wide");
        assert!(body.blocks.iter().all(|block| block.from == 0.0));
        assert!((0.4..=0.6).contains(&body.blocks[1].to));
        assert_eq!(body.mark, None);
    }

    #[test]
    fn a_resistor_is_lower_than_a_capacitor_on_the_same_pads() {
        let capacitor = body(&part("C1"), &chip_0402("C_0402"), 1.6);
        let resistor = body(&part("R1"), &chip_0402("R_0402"), 1.6);
        assert_eq!(resistor.blocks[1].material, RESISTOR);
        assert!(resistor.blocks[1].to < capacitor.blocks[1].to);
    }

    #[test]
    fn a_chip_placed_upright_lies_along_y() {
        let footprint = Footprint::new("C_0402").with_pads([
            Pad::smd("1", rect("0.6", "0.5"), at("0", "-0.5")),
            Pad::smd("2", rect("0.6", "0.5"), at("0", "0.5")),
        ]);
        let body = body(&part("C1"), &footprint, 1.6);
        let all = body
            .blocks
            .iter()
            .map(|block| block.area)
            .reduce(Rect::union)
            .unwrap();
        assert!(all.size()[1] > all.size()[0]);
    }

    #[test]
    fn test_pads_and_unfitted_parts_have_no_body() {
        let pads = chip_0402("TestPad_1.27x2.54");
        assert_eq!(body(&part("TP1"), &pads, 1.6), Body::default());
        assert_eq!(
            body(&part("J1"), &chip_0402("SWD_EdgeClip_1x6"), 1.6),
            Body::default()
        );
        let mut unfitted = part("C9");
        unfitted.dnp = true;
        assert_eq!(body(&unfitted, &chip_0402("C_0402"), 1.6), Body::default());
    }

    /// A leadless package covers its pads and carries a pin-1 dot in the
    /// corner pad 1 is in.
    #[test]
    fn a_leadless_package_covers_its_pads_and_marks_pin_1() {
        let footprint = Footprint::new("QFN_4x4").with_pads([
            Pad::smd("1", rect("0.8", "0.3"), at("-1.6", "1.2")),
            Pad::smd("2", rect("0.8", "0.3"), at("-1.6", "-1.2")),
            Pad::smd("3", rect("0.8", "0.3"), at("1.6", "-1.2")),
            Pad::smd("4", rect("0.8", "0.3"), at("1.6", "1.2")),
        ]);
        let body = body(&part("U1"), &footprint, 1.6);
        assert_eq!(body.blocks.len(), 1);
        let package = body.blocks[0];
        assert_eq!(package.material, PACKAGE);
        assert_eq!(package.area.min, [-2.0, -1.35]);
        assert_eq!(package.area.max, [2.0, 1.35]);
        let mark = body.mark.unwrap();
        assert!(mark.at[0] < 0.0 && mark.at[1] > 0.0);
        assert_eq!(mark.height, package.to);
    }

    /// The holes in a QFN's exposed pad are not pins: it is still a package, not a pin header.
    #[test]
    fn thermal_vias_under_a_package_are_not_pins() {
        let via = |x: &str, y: &str| {
            let land = PadShape::Circle {
                diameter: length("0.5").unwrap(),
            };
            Pad::through_hole("5", land, at(x, y), length("0.2").unwrap())
        };
        let plain = [
            Pad::smd("1", rect("0.8", "0.3"), at("-1.6", "1.2")),
            Pad::smd("2", rect("0.8", "0.3"), at("-1.6", "-1.2")),
            Pad::smd("3", rect("0.8", "0.3"), at("1.6", "-1.2")),
            Pad::smd("4", rect("0.8", "0.3"), at("1.6", "1.2")),
            Pad::smd("5", rect("2", "2"), at("0", "0")),
        ];
        let vias = [via("-0.5", "0.5"), via("0.5", "0.5"), via("0", "-0.5")];
        let without = Footprint::new("QFN_4x4").with_pads(plain.clone());
        let with = Footprint::new("QFN_4x4").with_pads(plain.into_iter().chain(vias));
        let package = body(&part("U1"), &with, 1.6);
        assert_eq!(package, body(&part("U1"), &without, 1.6));
        assert!(
            package
                .blocks
                .iter()
                .all(|block| block.material != GOLD_PIN)
        );
    }

    /// A leaded package sits between its rows of pads, and each pad carries a foot.
    #[test]
    fn a_leaded_package_sits_between_its_rows_of_pads() {
        // SOIC-8: 1.55 x 0.6 mm pads, rows 5.4 mm apart, 1.27 mm pitch.
        let pads = (0..8).map(|index: u8| {
            let (x, row) = if index < 4 {
                ("-2.7", index)
            } else {
                ("2.7", 7 - index)
            };
            let y = 1.905 - 1.27 * f64::from(row);
            Pad::smd(
                (index + 1).to_string(),
                rect("1.55", "0.6"),
                Point::new(length(x).unwrap(), length(&format!("{y:.3}")).unwrap()),
            )
        });
        let footprint = Footprint::new("SOIC8_3.9x4.9_P1.27").with_pads(pads);
        let body = body(&part("U2"), &footprint, 1.6);
        let feet = body
            .blocks
            .iter()
            .filter(|block| block.material == TIN)
            .count();
        assert_eq!(feet, 8);
        let package = body.blocks.last().unwrap();
        assert_eq!(package.material, PACKAGE);
        // The real body is 3.9 mm wide and 4.9 mm long.
        let [width, height] = package.area.size();
        assert!((3.6..=4.2).contains(&width), "{width} mm wide");
        assert!((4.6..=5.2).contains(&height), "{height} mm long");
    }

    #[test]
    fn a_header_pin_goes_through_the_board_and_out_the_other_side() {
        let footprint = Footprint::new("PinHeader_1x02_P2.54").with_pads([
            Pad::through_hole(
                "1",
                PadShape::Circle {
                    diameter: length("1.7").unwrap(),
                },
                at("0", "0"),
                length("1").unwrap(),
            ),
            Pad::through_hole(
                "2",
                PadShape::Circle {
                    diameter: length("1.7").unwrap(),
                },
                at("2.54", "0"),
                length("1").unwrap(),
            ),
        ]);
        let body = body(&part("J3"), &footprint, 1.6);
        let pins: Vec<&Block> = body
            .blocks
            .iter()
            .filter(|block| block.material == GOLD_PIN)
            .collect();
        assert_eq!(pins.len(), 2);
        assert!(pins.iter().all(|pin| pin.from < -1.6 && pin.to > 2.5));
    }
}
