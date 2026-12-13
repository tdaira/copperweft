//! The assembly files, through the public interface.
//!
//! Assembly houses' import tools are sensitive to column order, decimal places, separators
//! and line endings, so the exact text is pinned here.

use copperweft_fab::assembly::{
    AssemblyRow, BomFormat, BomOptions, LineEnding, PnpOptions, write_bom, write_pnp,
};
use copperweft_fab::export::{ExportOptions, package};
use copperweft_fab::gerber::{Primitive, read_layer};
use copperweft_geom::{Aabb, Contour, Point};
use copperweft_model::{Board, Component, Footprint, OriginMode, Pad, PadShape, Side, Stackup};
use copperweft_units::{Angle, mm};

fn row(reference: &str, x: &str, y: &str, degrees: i32, value: &str, package: &str) -> AssemblyRow {
    AssemblyRow {
        reference: reference.into(),
        at: Point::new(mm(x).unwrap(), mm(y).unwrap()),
        rotation: Angle::from_deg(degrees),
        side: Side::Top,
        value: value.into(),
        package: package.into(),
        mpn: None,
        manufacturer: None,
        description: None,
    }
}

/// A handful of parts: two identical capacitors, a resistor, an IC, and a bare pad with no value.
fn rows() -> Vec<AssemblyRow> {
    vec![
        row("C1", "1.5", "-2.25", 90, "100nF", "C0402"),
        row("C2", "-3", "4", 0, "100nF", "C0402"),
        row("R1", "0", "0", 180, "10k", "R0402"),
        row("U1", "5.08", "2.54", 270, "MCU", "QFN32"),
        row("TP1", "7.5", "-6.25", 0, "", "PAD1,0-2,0"),
    ]
}

#[test]
fn line_ending_choice_is_the_only_difference_from_lf_output() {
    let rows = rows();
    let lf = write_pnp(&rows, &PnpOptions::default());
    let crlf = write_pnp(
        &rows,
        &PnpOptions {
            line_ending: LineEnding::Crlf,
            ..PnpOptions::default()
        },
    );
    assert_eq!(crlf.replace("\r\n", "\n"), lf);
    assert_eq!(crlf.len(), lf.len() + lf.lines().count());
}

#[test]
fn mechanical_pads_keep_an_empty_value_column() {
    let text = write_pnp(&rows(), &PnpOptions::default());
    assert!(
        text.contains("TP1\t7.50\t-6.25\t0.00\t\tPAD1,0-2,0\n"),
        "the value column of a mechanical pad is not empty:\n{text}"
    );
}

#[test]
fn jlcpcb_variants_are_produced_without_error() {
    let rows = rows();
    let cpl = write_pnp(&rows, &PnpOptions::jlcpcb());
    assert!(cpl.starts_with("Designator,Mid X,Mid Y,Layer,Rotation\n"));
    assert_eq!(cpl.lines().count(), rows.len() + 1);

    let bom = write_bom(
        &rows,
        &BomOptions {
            format: BomFormat::Jlcpcb,
            ..BomOptions::default()
        },
    );
    assert!(bom.starts_with("Comment,Designator,Footprint,LCSC Part #\n"));
}

fn at(x: &str, y: &str) -> Point {
    Point::new(mm(x).unwrap(), mm(y).unwrap())
}

/// A two-layer board whose outline is **not** centred on (0, 0), with three one-pad parts.
/// The pad sits on the part's own origin, so the pad's centre is the part's position.
///
/// | Part | Side | Pad | On the board |
/// |------|------|-----|--------------|
/// | U1 | top | surface-mount | (17.5, 26.25), turned 90° |
/// | U2 | bottom | surface-mount | (41.2, 33.4) |
/// | J1 | top | through-hole | (22, 35) |
fn off_centre_board() -> Board {
    let mut board = Board::new();
    board.stackup = Stackup::standard(2);
    board.outline.push(Contour::from_aabb(Aabb::from_corners(
        at("10", "20"),
        at("50", "40"),
    )));
    let rect = |width: &str, height: &str| PadShape::Rect {
        width: mm(width).unwrap(),
        height: mm(height).unwrap(),
    };
    let mut smd = Footprint::new("PAD-SMD");
    smd.pads
        .push(Pad::smd("1", rect("1.2", "0.6"), Point::ORIGIN));
    let smd = board.add_footprint(smd);
    let mut lead = Footprint::new("PAD-TH");
    lead.pads.push(Pad::through_hole(
        "1",
        rect("1.6", "1.6"),
        Point::ORIGIN,
        mm("0.8").unwrap(),
    ));
    let lead = board.add_footprint(lead);

    board
        .add_component(Component::new("U1", smd, at("17.5", "26.25")).with_rotation(Angle::DEG_90));
    let mut below = Component::new("U2", smd, at("41.2", "33.4"));
    below.side = Side::Bottom;
    board.add_component(below);
    board.add_component(Component::new("J1", lead, at("22", "35")));
    board
}

/// The X/Y of one part, read from a tab-separated placement file.
fn placed(text: &str, reference: &str) -> Point {
    let line = text
        .lines()
        .find(|line| line.split('\t').next() == Some(reference))
        .unwrap_or_else(|| panic!("{reference} is not in the placement file:\n{text}"));
    let fields: Vec<&str> = line.split('\t').collect();
    at(fields[1], fields[2])
}

/// The centres of the pads on one copper file (pads are written as filled regions).
fn pad_centres(gerber: &str) -> Vec<Point> {
    read_layer(gerber)
        .expect("the copper reads back")
        .primitives
        .iter()
        .filter(|primitive| matches!(primitive, Primitive::Region { .. }))
        .map(|primitive| primitive.bounds().center())
        .collect()
}

/// ★ **A part's position in the placement file is on its own pad in the Gerbers.**
///
/// A fab lays the placement file over the copper, so both are measured from the same
/// origin: also on a board whose outline is not centred on (0, 0), and with an auxiliary
/// origin.
///
/// Checked from the files alone, for every origin the board can ask for, on both sides.
#[test]
fn a_part_in_the_placement_file_lies_on_its_pad_in_the_gerbers() {
    for (mode, auxiliary) in [
        (OriginMode::BoardCenter, None),
        (OriginMode::Auxiliary, Some(at("7", "-3"))),
        (OriginMode::Absolute, None),
    ] {
        let mut board = off_centre_board();
        board.origin_mode = mode;
        board.auxiliary_origin = auxiliary;
        let files = package(&board, &ExportOptions::default()).expect("the fabrication files");

        let top = pad_centres(&files["copper_top_l1.gbr"]);
        let bottom = pad_centres(&files["copper_bottom_l2.gbr"]);
        assert_eq!(top.len(), 2, "{mode:?}: U1 and J1 are on the top");
        assert_eq!(bottom.len(), 2, "{mode:?}: U2 and J1 are on the bottom");

        let u1 = placed(&files["PnP.txt"], "U1");
        let j1 = placed(&files["PnP.txt"], "J1");
        let u2 = placed(&files["PnP_bottom.txt"], "U2");
        assert!(top.contains(&u1), "{mode:?}: U1 at {u1}, pads at {top:?}");
        assert!(top.contains(&j1), "{mode:?}: J1 at {j1}, pads at {top:?}");
        // **The bottom is not mirrored**, in the copper or in the placement file.
        assert!(
            bottom.contains(&u2),
            "{mode:?}: U2 at {u2}, pads at {bottom:?}"
        );
        assert!(
            bottom.contains(&j1),
            "{mode:?}: J1 at {j1}, pads at {bottom:?}"
        );

        // The hole of the leaded part is under it too
        let drill = files
            .iter()
            .find(|(name, _)| name.ends_with(".xln"))
            .map(|(_, text)| copperweft_fab::excellon::read_drill(text).expect("the drill reads"))
            .expect("a drill file");
        let holes: Vec<Point> = drill.holes.iter().map(|hole| hole.at).collect();
        assert_eq!(holes, [j1], "{mode:?}: the hole is not under J1");

        // And all of them are measured from the origin the board asks for: it is (0, 0)
        // in the files, here seen on the outline.
        let profile = read_layer(&files["profile.gbr"]).expect("the outline reads back");
        let corner = profile
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::Draw { points, .. } => points.iter().copied().min_by_key(|p| (p.x, p.y)),
                _ => None,
            })
            .next()
            .expect("an outline");
        let origin = board.origin();
        assert_eq!(
            corner,
            at("10", "20") - origin.to_vec(),
            "{mode:?}: the outline is not measured from {origin}"
        );
    }
}
