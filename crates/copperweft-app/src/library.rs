//! Seeds for parts and boards.
//!
//! Footprints are generated from dimensions (`copperweft_library::generate`). Bundling them
//! would bring the licences of glyphs and libraries with them.

use copperweft_i18n::tr;
use copperweft_model::Board;
use copperweft_units::{Nm, mm};

/// The footprints that can be generated from dimensions (`copperweft_library::generate`).
///
/// **With only what an existing board holds, a new board cannot be started from nothing.**
/// They are generated from dimensions, so no bundled library's licence is needed either.
pub(crate) fn catalogue() -> Vec<(&'static str, copperweft_model::Footprint)> {
    let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
    let mut out: Vec<(&'static str, copperweft_model::Footprint)> = Vec::new();
    for name in ["0402", "0603", "0805", "1206"] {
        if let Some(chip) = copperweft_library::generate::Chip::metric(name) {
            let label: &'static str = match name {
                "0402" => tr!("Chip 0402"),
                "0603" => tr!("Chip 0603"),
                "0805" => tr!("Chip 0805"),
                _ => tr!("Chip 1206"),
            };
            out.push((label, chip.build(format!("Chip_{name}"))));
        }
    }
    out.push((
        "SOIC-8",
        copperweft_library::generate::DualRow {
            pins_per_side: 4,
            pitch: mmv("1.27"),
            span: mmv("5.4"),
            terminal_length: mmv("0.8"),
            terminal_width: mmv("0.4"),
            body: copperweft_geom::Vec2::new(mmv("4.9"), mmv("3.9")),
            fillet: copperweft_library::generate::Fillet::GULL_WING,
        }
        .build("SOIC-8"),
    ));
    out.push((
        "QFN-24 (0.5mm)",
        copperweft_library::generate::QuadFlatNoLead {
            pins_per_side: 6,
            pitch: mmv("0.5"),
            body: copperweft_geom::Vec2::new(mmv("4"), mmv("4")),
            terminal_length: mmv("0.4"),
            terminal_width: mmv("0.25"),
            thermal_pad: Some(copperweft_geom::Vec2::new(mmv("2.7"), mmv("2.7"))),
            fillet: copperweft_library::generate::Fillet::NO_LEAD,
        }
        .build("QFN-24"),
    ));
    out.push((
        tr!("Pin header 1x4"),
        copperweft_library::generate::PinHeader::single_row(4).build("PinHeader-1x4"),
    ));
    out
}

/// What `--demo` opens: a small board to try the window on, with an outline and a
/// few components already placed, so that there is something to select, move and
/// route between without preparing a project.
pub(crate) fn demo_board() -> Board {
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{Component, Footprint, Pad, PadShape};

    let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
    let mut board = Board::new();
    board.outline.push(Contour::from_aabb(Aabb::from_corners(
        copperweft_geom::Point::new(mmv("-10"), mmv("-8")),
        copperweft_geom::Point::new(mmv("10"), mmv("8")),
    )));

    let mut chip = Footprint::new("R0603");
    for (name, x) in [("1", "-0.75"), ("2", "0.75")] {
        chip.pads.push(Pad::smd(
            name,
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.9"),
            },
            copperweft_geom::Point::new(mmv(x), Nm::ZERO),
        ));
    }
    let chip = board.footprints.insert(chip);

    let mut header = Footprint::new("PinHeader-1x4");
    for (index, name) in ["1", "2", "3", "4"].iter().enumerate() {
        // **2.54mm pitch.** The pads are 1.4mm, so anything closer would open the
        // demo with neighbours overlapping and DRC violations on show.
        let y = mmv("-2.54") * i64::try_from(index).unwrap_or(0) + mmv("3.81");
        header.pads.push(Pad::through_hole(
            *name,
            PadShape::Circle {
                diameter: mmv("1.4"),
            },
            copperweft_geom::Point::new(Nm::ZERO, y),
            mmv("0.8"),
        ));
    }
    let header = board.footprints.insert(header);

    for (reference, at) in [
        ("R1", ("-4", "3")),
        ("R2", ("-4", "0")),
        ("R3", ("-4", "-3")),
    ] {
        board.components.insert(Component::new(
            reference,
            chip,
            copperweft_geom::Point::new(mmv(at.0), mmv(at.1)),
        ));
    }
    board.components.insert(Component::new(
        "J1",
        header,
        copperweft_geom::Point::new(mmv("6"), Nm::ZERO),
    ));
    board
}
