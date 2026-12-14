//! Writes the full set of fabrication files from a [`Board`] (DESIGN.md, "Fabrication output").
//!
//! # Why this has to live here
//!
//! A design that **cannot be output never becomes a board**. If the set were assembled on the window's side,
//! the window and the command line would each have their own implementation, and they would drift apart,
//! with only one of them forgetting to output a layer.
//!
//! # What is output
//!
//! Copper (one file per layer of the board's stackup), board outline, drill, solder mask, paste,
//! silkscreen (component outlines and reference designators), PnP, BOM and gbrjob.
//!
//! # One coordinate system
//!
//! **Every file of the set is written in the board's [`OutputFrame`].** The layers are
//! assembled in board coordinates and moved to the frame in the one place they are
//! written ([`package`]); the placement rows are moved by the same frame. A fab lays the
//! placement file over the Gerbers, so the two must not each have their own origin.

use std::collections::BTreeMap;
use std::path::Path;

use copperweft_geom::Point;
use copperweft_model::{Board, CopperLayer, Stackup};
use copperweft_units::Nm;

use crate::assembly::{BomOptions, PnpOptions, rows_from_board, write_bom, write_pnp};
use crate::excellon::{DrillFile, DrillHole, ExcellonOptions, write_drill};
use crate::frame::OutputFrame;
use crate::gerber::{
    Aperture, FileFunction, GerberLayer, GerberOptions, Polarity, Primitive, write_layer,
};
use crate::job::{JobFile, write_job};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    /// How far the solder mask opening extends beyond the pad.
    pub mask_expansion: Nm,
    pub arc_tolerance: Nm,
    /// The height and line width of silkscreen text. If 0, no text is output.
    pub silk_height: Nm,
    pub silk_width: Nm,
    /// The date, so that the output is reproducible.
    pub creation_date: Option<String>,
    pub title: String,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            mask_expansion: Nm::new(50_000),
            arc_tolerance: Nm::new(1_000),
            silk_height: Nm::new(800_000),
            silk_width: Nm::new(120_000),
            creation_date: None,
            title: "Copperweft".into(),
        }
    }
}

/// The copper layers of this stackup and the file each is written to, named after
/// where the layer sits: `copper_top_l1.gbr`, `copper_inner_l2.gbr`, …,
/// `copper_bottom_l<n>.gbr`.
///
/// **The list of files follows the board**, so a two-layer board writes two
/// copper files and an eight-layer one eight.
pub fn copper_files(stackup: &Stackup) -> Vec<(CopperLayer, String)> {
    let bottom = stackup.bottom();
    stackup
        .copper_layers()
        .map(|layer| {
            let place = if layer == CopperLayer::TOP {
                "top"
            } else if layer == bottom {
                "bottom"
            } else {
                "inner"
            };
            (
                layer,
                format!("copper_{place}_l{}.gbr", u16::from(layer.0) + 1),
            )
        })
        .collect()
}

/// What was written. File name → contents.
///
/// **Returned as strings.** They can be checked before being written to disk,
/// or read straight back in a test.
pub type Package = BTreeMap<String, String>;

/// Places one reference designator on top of a component.
///
/// **Without reference designators nobody knows which component goes where.**
/// Even with all the copper in place, the board cannot be assembled.
///
/// `over` is the area the component's pads occupy (board coordinates). The text is centred directly above it.
fn label(
    sheet: &mut GerberLayer,
    text: &str,
    over: copperweft_geom::Aabb,
    options: &ExportOptions,
) {
    if options.silk_height <= Nm::ZERO || over == copperweft_geom::Aabb::EMPTY || text.is_empty() {
        return;
    }
    let width = crate::text::width(text, options.silk_height);
    let origin = Point::new(
        (over.min().x + over.max().x) / 2 - width / 2,
        over.max().y + options.silk_height / 2,
    );
    for line in crate::text::strokes(text, origin, options.silk_height) {
        if line.len() >= 2 {
            sheet.push(Primitive::Draw {
                aperture: Aperture::circle(options.silk_width),
                points: line,
                polarity: Polarity::Dark,
            });
        }
    }
}

/// Builds the silkscreen for one side, in board coordinates (to write it beside the other
/// files, move it with the board's [`OutputFrame`] as [`package`] does).
///
/// # Why this is separate
///
/// **Without reference designators nobody knows which component goes where.**
/// Even with all the copper of the board in place, it cannot be assembled.
///
/// It is needed not only by [`package`], which outputs the full set, but also by the 3D
/// preview, which prints the same legend on its model, so it stands on its own.
/// If each drew its own, **the preview and the files of the same design would not agree**.
pub fn silkscreen(
    board: &Board,
    side: copperweft_model::Side,
    options: &ExportOptions,
) -> GerberLayer {
    let mut sheet = GerberLayer::new(FileFunction::Legend {
        top: side == copperweft_model::Side::Top,
    });
    if options.silk_height <= Nm::ZERO {
        return sheet;
    }
    for (_, component) in board.components.iter() {
        if component.side != side {
            continue;
        }
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        // The component's outline (the footprint's silkscreen)
        for contour in &footprint.silkscreen {
            let mut points: Vec<Point> = contour.transformed(placement).points().to_vec();
            if points.first() != points.last()
                && let Some(first) = points.first().copied()
            {
                points.push(first);
            }
            if points.len() >= 2 {
                sheet.push(Primitive::Draw {
                    aperture: Aperture::circle(options.silk_width),
                    points,
                    polarity: Polarity::Dark,
                });
            }
        }
        // The reference designator. Centred on top of the component.
        let bounds = footprint
            .pads
            .iter()
            .fold(copperweft_geom::Aabb::EMPTY, |all, pad| {
                all.union(pad.bounds_in_board(placement))
            });
        if bounds == copperweft_geom::Aabb::EMPTY {
            continue;
        }
        label(&mut sheet, &component.reference, bounds, options);
    }
    sheet
}

/// Assembles the full set. The copper files and the job file follow the board's own stackup.
pub fn package(board: &Board, options: &ExportOptions) -> Result<Package, String> {
    let gerber = GerberOptions {
        creation_date: options.creation_date.clone(),
        ..GerberOptions::default()
    };
    // **The one place a layer becomes text.** Everything below is assembled in board
    // coordinates; what is written is in the frame the placement file is written in too.
    let frame = OutputFrame::of(board);
    let write_sheet = |sheet: &GerberLayer| write_layer(&frame.layer(sheet), &gerber).map_err(err);
    let mut out: Package = BTreeMap::new();
    let stackup = &board.stackup;
    let total = stackup.copper_count();

    for (layer, name) in &copper_files(stackup) {
        let mut sheet = GerberLayer::new(FileFunction::Copper {
            index: layer.0 + 1,
            total,
        });
        // In the order zones → tracks → pads → vias. **The already-filled zones are used**, so
        // the antipads come out as they are.
        for (_, zone) in board.zones.iter() {
            if !zone.layers.contains(layer) {
                continue;
            }
            let shapes = match &zone.filled {
                Some(polygons) => polygons.clone(),
                None => continue,
            };
            for polygon in shapes {
                sheet.push(Primitive::Region {
                    polygon,
                    polarity: Polarity::Dark,
                });
            }
        }
        for (_, track) in board.tracks.iter() {
            if track.layer != *layer || track.points.len() < 2 {
                continue;
            }
            sheet.push(Primitive::Draw {
                aperture: Aperture::circle(track.width),
                points: track.points.clone(),
                polarity: Polarity::Dark,
            });
        }
        for (_, component) in board.components.iter() {
            let Some(footprint) = board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            for pad in &footprint.pads {
                if !pad_on_layer(component.side, pad, *layer, stackup) {
                    continue;
                }
                sheet.push(Primitive::Region {
                    polygon: copperweft_geom::Polygon::new(
                        pad.outline_in_board(placement, options.arc_tolerance),
                    ),
                    polarity: Polarity::Dark,
                });
            }
        }
        for (_, via) in board.vias.iter() {
            if *layer < via.from.min(via.to) || *layer > via.from.max(via.to) {
                continue;
            }
            sheet.push(Primitive::Flash {
                aperture: Aperture::circle(via.diameter),
                at: via.at,
                polarity: Polarity::Dark,
            });
        }
        out.insert(name.clone(), write_sheet(&sheet)?);
    }

    // Board outline
    let mut profile = GerberLayer::new(FileFunction::Profile);
    for contour in &board.outline {
        let mut points: Vec<Point> = contour.points().to_vec();
        if points.first() != points.last()
            && let Some(first) = points.first().copied()
        {
            points.push(first);
        }
        if points.len() >= 2 {
            profile.push(Primitive::Draw {
                aperture: Aperture::circle(Nm::new(100_000)),
                points,
                polarity: Polarity::Dark,
            });
        }
    }
    out.insert("profile.gbr".into(), write_sheet(&profile)?);

    // Solder mask and paste. **Without them the board cannot be assembled.**
    let mut mask_top = GerberLayer::new(FileFunction::SolderMask { top: true });
    let mut mask_bottom = GerberLayer::new(FileFunction::SolderMask { top: false });
    let mut paste_top = GerberLayer::new(FileFunction::SolderPaste { top: true });
    let mut paste_bottom = GerberLayer::new(FileFunction::SolderPaste { top: false });
    for (_, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            let copper = copperweft_geom::Polygon::new(
                pad.outline_in_board(placement, options.arc_tolerance),
            );
            let opening = copperweft_geom::offset(
                std::slice::from_ref(&copper),
                options.mask_expansion,
                copperweft_geom::JoinStyle::CLEARANCE,
            );
            // The side the pad is on, which is not always the component's
            let on_top = pad_on_layer(component.side, pad, CopperLayer::TOP, &board.stackup);
            let through = matches!(pad.kind, copperweft_model::PadKind::ThroughHole { .. });
            // **A through-hole pad is open on both sides.** It has copper on both, and it
            // is soldered from the side opposite the component: with the opening on the
            // component's side only, the mask would cover the pads a header is soldered to.
            for (mask, here) in [(&mut mask_top, on_top), (&mut mask_bottom, !on_top)] {
                if here || through {
                    for polygon in &opening {
                        mask.push(Primitive::Region {
                            polygon: polygon.clone(),
                            polarity: Polarity::Dark,
                        });
                    }
                }
            }
            // **No paste on through holes.** The solder would fall into the hole.
            if !through {
                let paste = if on_top {
                    &mut paste_top
                } else {
                    &mut paste_bottom
                };
                paste.push(Primitive::Region {
                    polygon: copper,
                    polarity: Polarity::Dark,
                });
            }
        }
    }
    for (name, sheet) in [
        ("soldermask_top.gbr", &mask_top),
        ("soldermask_bottom.gbr", &mask_bottom),
        ("solderpaste_top.gbr", &paste_top),
        ("solderpaste_bottom.gbr", &paste_bottom),
    ] {
        out.insert(name.into(), write_sheet(sheet)?);
    }

    // Silkscreen. **Without reference designators nobody knows which component goes where.**
    let silk_top = silkscreen(board, copperweft_model::Side::Top, options);
    let silk_bottom = silkscreen(board, copperweft_model::Side::Bottom, options);
    for (name, sheet) in [
        ("silkscreen_top.gbr", &silk_top),
        ("silkscreen_bottom.gbr", &silk_bottom),
    ] {
        out.insert(name.into(), write_sheet(sheet)?);
    }

    // Drill. The holes of vias and of leaded components.
    //
    // **One file per span of layers.** A via that does not go through the whole board
    // (blind or buried; such a board comes from an imported file) is drilled only
    // between the layers its pads are flashed on: in the through file it would come
    // back as a hole through every layer, with no pad on the others.
    let mut drill = DrillFile::new(true);
    drill.layer_span = Some((1, total));
    let mut partial: BTreeMap<(u8, u8), DrillFile> = BTreeMap::new();
    for (_, via) in board.vias.iter() {
        let span = (via.from.min(via.to).0 + 1, via.from.max(via.to).0 + 1);
        let file = if span.0 <= 1 && span.1 >= total {
            &mut drill
        } else {
            partial.entry(span).or_insert_with(|| DrillFile {
                plated: true,
                layer_span: Some(span),
                holes: Vec::new(),
            })
        };
        file.holes.push(DrillHole {
            at: via.at,
            diameter: via.drill,
        });
    }
    for (_, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            if let copperweft_model::PadKind::ThroughHole { drill: size, .. } = pad.kind {
                drill.holes.push(DrillHole {
                    at: placement.apply(pad.at),
                    diameter: size,
                });
            }
        }
    }
    let drill_options = ExcellonOptions {
        creation_date: options.creation_date.clone(),
        ..ExcellonOptions::default()
    };
    for file in core::iter::once(&drill).chain(partial.values()) {
        out.insert(
            file.suggested_file_name(),
            write_drill(&frame.drill(file), &drill_options).map_err(err)?,
        );
    }

    // Assembly. `rows_from_board` takes the same frame from the board.
    let rows = rows_from_board(board);
    // **Top and bottom go into separate files.** This format has no
    // side column, so if they were mixed the assembler could not tell which side a component is on.
    let (top, bottom): (Vec<_>, Vec<_>) = rows
        .iter()
        .cloned()
        .partition(|row| row.side == copperweft_model::Side::Top);
    out.insert("PnP.txt".into(), write_pnp(&top, &PnpOptions::default()));
    if !bottom.is_empty() {
        out.insert(
            "PnP_bottom.txt".into(),
            write_pnp(&bottom, &PnpOptions::default()),
        );
    }
    out.insert("BOM.csv".into(), write_bom(&rows, &BomOptions::default()));

    // Board specification
    let extents = board
        .outline
        .iter()
        .fold(copperweft_geom::Aabb::EMPTY, |all, contour| {
            all.union(contour.aabb())
        });
    let mut job = JobFile::new(options.title.clone(), extents, stackup.clone());
    if let Some(date) = &options.creation_date {
        job = job.with_creation_date(date);
    }
    out.insert("board.gbrjob".into(), write_job(&job));

    Ok(out)
}

/// Writes the full set to a directory.
pub fn write_package(
    board: &Board,
    options: &ExportOptions,
    dir: &Path,
) -> Result<Vec<String>, String> {
    let files = package(board, options)?;
    std::fs::create_dir_all(dir).map_err(err)?;
    // **What an earlier export left and this one does not write is removed.** The names
    // of the copper and drill files carry the layer numbers, so after the number of layers
    // changes (or another board is written to the same folder) `copper_bottom_l4.gbr`
    // would stay beside `copper_bottom_l6.gbr`, and the folder would not be one board.
    // Only names this function writes are touched; anything else in the folder is left.
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = (name.starts_with("copper_") && name.ends_with(".gbr"))
                || (name.starts_with("drill_") && name.ends_with(".xln"))
                || name == "PnP_bottom.txt";
            if ours && !files.contains_key(&name) {
                std::fs::remove_file(entry.path()).map_err(err)?;
            }
        }
    }
    let mut written = Vec::new();
    for (name, text) in files {
        std::fs::write(dir.join(&name), text).map_err(err)?;
        written.push(name);
    }
    Ok(written)
}

fn err(why: impl std::fmt::Display) -> String {
    why.to_string()
}

/// Whether this pad's copper is on this layer.
///
/// **A through-hole pad is on every layer.** If it were on one side only,
/// copper that should be connected on the back would vanish from the output.
fn pad_on_layer(
    side: copperweft_model::Side,
    pad: &copperweft_model::Pad,
    layer: CopperLayer,
    stackup: &Stackup,
) -> bool {
    // **The pad's own side, seen from the component's.** A footprint may have
    // surface pads on the side opposite its body (the contacts of an edge clip are on
    // both faces): written on the component's side, they were missing from the other
    // face's copper and doubled on this one.
    pad.copper_layers(stackup, side).contains(&layer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{Component, Footprint, Pad, PadShape, Track, Via};
    use copperweft_units::mm;

    fn mmv(v: &str) -> Nm {
        mm(v).unwrap()
    }
    fn p(x: &str, y: &str) -> Point {
        Point::new(mmv(x), mmv(y))
    }

    /// A four-layer board with one part (a surface-mount pad and a through-hole pad),
    /// a track and a through via.
    fn a_board() -> Board {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            p("-10", "-10"),
            p("10", "10"),
        )));
        let mut footprint = Footprint::new("R0603");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.9"),
            },
            p("-0.75", "0"),
        ));
        footprint.pads.push(Pad::through_hole(
            "2",
            PadShape::Circle {
                diameter: mmv("1.4"),
            },
            p("0.75", "0"),
            mmv("0.8"),
        ));
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("R1", fp, p("0", "0")));
        board.tracks.insert(Track::segment(
            p("1", "0"),
            p("5", "0"),
            mmv("0.2"),
            CopperLayer(0),
        ));
        board.vias.insert(Via::new(
            p("5", "0"),
            mmv("0.6"),
            mmv("0.3"),
            CopperLayer(0),
            CopperLayer(3),
        ));
        board.stackup = Stackup::standard(4);
        board
    }

    #[test]
    fn the_package_has_every_file_a_fab_needs() {
        let board = a_board();
        let files = package(&board, &ExportOptions::default()).expect("output");
        for name in [
            "copper_top_l1.gbr",
            "copper_inner_l2.gbr",
            "copper_inner_l3.gbr",
            "copper_bottom_l4.gbr",
            "profile.gbr",
            "soldermask_top.gbr",
            "solderpaste_top.gbr",
            "silkscreen_top.gbr",
            "silkscreen_bottom.gbr",
            "PnP.txt",
            "BOM.csv",
            "board.gbrjob",
        ] {
            assert!(files.contains_key(name), "{name} was not output");
        }
        assert!(
            files.keys().any(|name| name.ends_with(".xln")),
            "the drill file was not output"
        );
    }

    /// ★ A through-hole pad is open in the solder mask on both sides, and gets no paste:
    /// the bottom mask of a board with a pin header is not empty.
    #[test]
    fn a_through_hole_pad_is_open_in_the_mask_on_both_sides() {
        let board = a_board();
        let files = package(&board, &ExportOptions::default()).expect("output");
        let openings = |name: &str| {
            crate::gerber::read_layer(&files[name])
                .expect("reads")
                .primitives
                .len()
        };
        // R1 is on the top: pad 1 is surface-mount, pad 2 is through-hole
        assert_eq!(openings("soldermask_top.gbr"), 2);
        assert_eq!(openings("soldermask_bottom.gbr"), 1);
        assert_eq!(openings("solderpaste_top.gbr"), 1);
        assert_eq!(openings("solderpaste_bottom.gbr"), 0);
    }

    /// ★ A folder written to twice holds one board: the copper and drill files an earlier
    /// export left under other layer numbers are removed, and nothing else is touched.
    #[test]
    fn an_export_removes_what_an_earlier_one_left() {
        let board = a_board();
        let dir = std::env::temp_dir().join(format!("copperweft-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        for name in [
            "copper_bottom_l6.gbr",
            "copper_inner_l5.gbr",
            "drill_1_6.xln",
            "PnP_bottom.txt",
            "notes.txt",
        ] {
            std::fs::write(dir.join(name), "left by an earlier export").expect("writes");
        }
        let written = write_package(&board, &ExportOptions::default(), &dir).expect("export");
        let mut found: Vec<String> = std::fs::read_dir(&dir)
            .expect("the folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        found.sort();
        let mut expected = written.clone();
        expected.push("notes.txt".into());
        expected.sort();
        assert_eq!(found, expected);
        assert!(found.contains(&"copper_bottom_l4.gbr".to_owned()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **Components on the bottom go into a separate file.** They are not mixed into the top file.
    #[test]
    fn bottom_parts_get_their_own_placement_file() {
        let mut board = a_board();
        let top = package(&board, &ExportOptions::default()).expect("output");
        assert!(
            !top.contains_key("PnP_bottom.txt"),
            "output although there is nothing on the bottom"
        );

        let (id, reference) = board
            .components
            .iter()
            .next()
            .map(|(id, c)| (*id, c.reference.clone()))
            .expect("component");
        if let Some(component) = board.components.get_mut(id) {
            component.side = copperweft_model::Side::Bottom;
        }
        let files = package(&board, &ExportOptions::default()).expect("output");
        let bottom = files
            .get("PnP_bottom.txt")
            .expect("the bottom PnP is missing");
        let top = files.get("PnP.txt").expect("the top PnP is missing");
        let line_of = |text: &str| {
            text.lines()
                .any(|line| line.starts_with(&format!("{reference}\t")))
        };
        assert!(
            line_of(bottom),
            "the bottom component is not in the bottom file"
        );
        assert!(
            !line_of(top),
            "the bottom component got mixed into the top file"
        );
    }

    /// **What was written can be read back.** The bare minimum for the output files not being broken.
    #[test]
    fn every_gerber_reads_back() {
        let board = a_board();
        let files = package(&board, &ExportOptions::default()).expect("output");
        for (name, text) in &files {
            if !name.ends_with(".gbr") {
                continue;
            }
            crate::gerber::read_layer(text).unwrap_or_else(|why| panic!("{name}: {why}"));
        }
    }

    /// **A through-hole pad is output on every layer.** On one side only, the connection on the back vanishes.
    #[test]
    fn a_through_hole_pad_appears_on_every_layer() {
        let board = a_board();
        let files = package(&board, &ExportOptions::default()).expect("output");
        for name in ["copper_top_l1.gbr", "copper_bottom_l4.gbr"] {
            let sheet = crate::gerber::read_layer(&files[name]).expect(name);
            assert!(!sheet.primitives.is_empty(), "{name} has no copper at all");
        }
    }

    /// **A pad on the far side of its footprint is written on that side.** The contacts
    /// of an edge clip are on both faces of the board; the ones on the back were written
    /// on the front, and a track that ended on one ended on nothing.
    #[test]
    fn a_pad_on_the_other_side_of_its_footprint_is_on_that_side() {
        let count = |board: &Board| -> Vec<usize> {
            let files = package(board, &ExportOptions::default()).expect("output");
            [
                "copper_top_l1.gbr",
                "copper_bottom_l4.gbr",
                "soldermask_top.gbr",
                "soldermask_bottom.gbr",
                "solderpaste_top.gbr",
                "solderpaste_bottom.gbr",
            ]
            .iter()
            .map(|name| {
                crate::gerber::read_layer(&files[*name])
                    .expect(name)
                    .primitives
                    .len()
            })
            .collect()
        };
        let before = count(&a_board());
        let mut board = a_board();
        let mut contact = Footprint::new("CONTACT");
        let mut pad = Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("1"),
                height: mmv("1"),
            },
            p("0", "0"),
        );
        pad.side = copperweft_model::Side::Bottom;
        contact.pads.push(pad);
        let contact = board.footprints.insert(contact);
        board
            .components
            .insert(Component::new("J1", contact, p("-5", "-5")));
        let after = count(&board);
        // One more piece on each of the bottom sheets, none on the top ones
        let more: Vec<usize> = after.iter().zip(&before).map(|(a, b)| a - b).collect();
        assert_eq!(more, [0, 1, 0, 1, 0, 1]);
    }

    /// **No paste on through holes.** The solder would fall into the hole.
    #[test]
    fn paste_skips_through_holes() {
        let board = a_board();
        let files = package(&board, &ExportOptions::default()).expect("output");
        let paste = crate::gerber::read_layer(&files["solderpaste_top.gbr"]).expect("paste");
        // There is only one SMD pad, so there is one opening
        assert_eq!(
            paste.primitives.len(),
            1,
            "paste is applied to the through hole too"
        );
    }

    /// The drill file contains both vias and leaded components.
    #[test]
    fn the_drill_file_has_both_kinds_of_hole() {
        let board = a_board();
        let files = package(&board, &ExportOptions::default()).expect("output");
        let name = files
            .keys()
            .find(|name| name.ends_with(".xln"))
            .expect("drill");
        let drill = crate::excellon::read_drill(&files[name]).expect("read back");
        assert_eq!(drill.holes.len(), 2, "should be 1 via + 1 lead");
    }

    /// ★ A via that does not go through the whole board is drilled in a file of its own
    /// span, not in the through file: there it would be made as a hole through every
    /// layer. A board of through vias only writes the one file it always did.
    #[test]
    fn a_blind_or_buried_via_is_drilled_in_a_file_of_its_span() {
        let through = package(&a_board(), &ExportOptions::default()).expect("output");
        let drills = |files: &Package| -> Vec<String> {
            files
                .keys()
                .filter(|name| name.ends_with(".xln"))
                .cloned()
                .collect()
        };
        assert_eq!(drills(&through), ["drill_1_4.xln"]);

        let mut board = a_board();
        // Blind from the top, buried in the middle (given bottom layer first), and a
        // second buried one of the same span
        for (x, from, to) in [("-5", 0, 1), ("-3", 2, 1), ("-1", 1, 2)] {
            board.vias.insert(Via::new(
                p(x, "5"),
                mmv("0.5"),
                mmv("0.25"),
                CopperLayer(from),
                CopperLayer(to),
            ));
        }
        let files = package(&board, &ExportOptions::default()).expect("output");
        assert_eq!(
            drills(&files),
            ["drill_1_2.xln", "drill_1_4.xln", "drill_2_3.xln"]
        );
        assert_eq!(
            files["drill_1_4.xln"], through["drill_1_4.xln"],
            "the through file changed"
        );
        for (name, span, holes) in [
            ("drill_1_2.xln", (1, 2), vec![p("-5", "5")]),
            ("drill_1_4.xln", (1, 4), vec![p("5", "0"), p("0.75", "0")]),
            ("drill_2_3.xln", (2, 3), vec![p("-3", "5"), p("-1", "5")]),
        ] {
            assert!(
                files[name].contains(&format!(";FileFunction,Plated,{},{}*%", span.0, span.1)),
                "{name}:\n{}",
                files[name]
            );
            let drill = crate::excellon::read_drill(&files[name]).expect("read back");
            assert!(drill.plated, "{name}");
            assert_eq!(drill.layer_span, Some(span), "{name}");
            let at: Vec<Point> = drill.holes.iter().map(|hole| hole.at).collect();
            assert_eq!(at, holes, "{name}");
        }
        // The pads are where the holes are, and nowhere else
        for (name, flashes) in [
            ("copper_top_l1.gbr", 2),
            ("copper_inner_l2.gbr", 4),
            ("copper_inner_l3.gbr", 3),
            ("copper_bottom_l4.gbr", 1),
        ] {
            assert_eq!(files[name].matches("D03*").count(), flashes, "{name}");
        }
    }

    /// The same board gives the same contents. **No diff between revisions.**
    #[test]
    fn exporting_twice_gives_the_same_bytes() {
        let board = a_board();
        let options = ExportOptions {
            creation_date: Some("2026-01-01T00:00:00Z".into()),
            ..ExportOptions::default()
        };
        assert_eq!(
            package(&board, &options).expect("1"),
            package(&board, &options).expect("2")
        );
    }

    /// The copper files follow the board's layers: two for a two-layer board,
    /// six for a six-layer one, and the last one is always the bottom.
    #[test]
    fn the_copper_files_follow_the_number_of_layers() {
        let names = |layers: u8| -> Vec<String> {
            copper_files(&Stackup::standard(layers))
                .into_iter()
                .map(|(_, name)| name)
                .collect()
        };
        assert_eq!(names(1), ["copper_top_l1.gbr"]);
        assert_eq!(names(2), ["copper_top_l1.gbr", "copper_bottom_l2.gbr"]);
        assert_eq!(
            names(6),
            [
                "copper_top_l1.gbr",
                "copper_inner_l2.gbr",
                "copper_inner_l3.gbr",
                "copper_inner_l4.gbr",
                "copper_inner_l5.gbr",
                "copper_bottom_l6.gbr",
            ]
        );
    }

    /// A through via shows on every copper file of a six-layer board, and the
    /// job file says six layers.
    #[test]
    fn a_six_layer_board_exports_six_copper_files() {
        let mut board = a_board();
        board.stackup = Stackup::standard(6);
        let bottom = board.stackup.bottom();
        for via in board.vias.values_mut() {
            via.to = bottom;
        }
        let files = package(&board, &ExportOptions::default()).expect("output");
        let copper: Vec<&String> = files
            .keys()
            .filter(|name| name.starts_with("copper_"))
            .collect();
        assert_eq!(copper.len(), 6, "{copper:?}");
        for name in copper {
            assert!(files[name].contains("D03*"), "{name} has no via flash");
        }
        assert!(files["copper_bottom_l6.gbr"].contains("Copper,L6,Bot"));
        assert!(files["board.gbrjob"].contains("\"LayerNumber\": 6"));
    }

    /// A reference designator is drawn above the area its part's pads occupy, and centred
    /// on it: over the pads the silkscreen would foul them, and pushed to one end it would
    /// run over the neighbouring component.
    #[test]
    fn a_reference_designator_becomes_strokes_above_the_part() {
        let over = Aabb::from_corners(p("1", "2"), p("3", "2.5"));
        let mut sheet = GerberLayer::new(FileFunction::Legend { top: true });
        label(&mut sheet, "U12", over, &ExportOptions::default());
        assert!(!sheet.primitives.is_empty(), "no text was output");

        let drawn = sheet.bounds();
        assert!(
            drawn.min().y >= over.max().y,
            "the reference designator overlaps the component"
        );
        let middle = (drawn.min().x + drawn.max().x) / 2;
        let want = (over.min().x + over.max().x) / 2;
        assert!(
            (middle - want).abs() <= mmv("0.1"),
            "not centred: {middle:?} and {want:?}"
        );
    }

    /// If the height is 0, no text is output. **It can be turned off in the settings.**
    #[test]
    fn no_silk_height_means_no_strokes() {
        let options = ExportOptions {
            silk_height: Nm::ZERO,
            ..ExportOptions::default()
        };
        let mut sheet = GerberLayer::new(FileFunction::Legend { top: true });
        label(
            &mut sheet,
            "R1",
            Aabb::from_corners(p("0", "0"), p("1", "1")),
            &options,
        );
        assert!(sheet.primitives.is_empty());
    }
}
