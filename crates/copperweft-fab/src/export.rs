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
    pub jlc_assembly: Option<std::collections::BTreeMap<String, String>>,
    pub preview: bool,
    /// How far the solder mask opening extends beyond the pad.
    pub mask_expansion: Nm,
    pub arc_tolerance: Nm,
    /// The height and line width of silkscreen text. If 0, no text is output.
    pub silk_height: Nm,
    pub silk_width: Nm,
    /// The date, so that the output is reproducible.
    pub creation_date: Option<String>,
    pub title: String,
    pub filled_capped_vias: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            jlc_assembly: None,
            preview: false,
            mask_expansion: copperweft_model::Pad::DEFAULT_MASK_EXPANSION,
            arc_tolerance: Nm::new(1_000),
            silk_height: Nm::new(800_000),
            silk_width: Nm::new(120_000),
            creation_date: None,
            title: "Copperweft".into(),
            filled_capped_vias: false,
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

fn draw_label(sheet: &mut GerberLayer, text: &str, origin: Point, height: Nm, width: Nm) {
    for line in crate::text::strokes(text, origin, height) {
        if line.len() >= 2 {
            sheet.push(Primitive::Draw {
                aperture: Aperture::circle(width),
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
    legend(board, side, options, &mut String::new())
}

fn legend(
    board: &Board,
    side: copperweft_model::Side,
    options: &ExportOptions,
    omitted: &mut String,
) -> GerberLayer {
    use copperweft_geom::Aabb;
    let mut sheet = GerberLayer::new(FileFunction::Legend {
        top: side == copperweft_model::Side::Top,
    });
    if options.silk_height <= Nm::ZERO || options.silk_width <= Nm::ZERO {
        return sheet;
    }
    let jlc = options.jlc_assembly.is_some();
    let height = if jlc {
        options.silk_height.max(Nm::new(1_000_000))
    } else {
        options.silk_height
    };
    let width = if jlc {
        options.silk_width.max(Nm::new(150_000))
    } else {
        options.silk_width
    };
    let mut obstacles = Vec::new();
    let gap = Nm::new(150_000);
    if jlc {
        let layer = if side == copperweft_model::Side::Top {
            CopperLayer::TOP
        } else {
            board.stackup.bottom()
        };
        for (_, via) in board.vias.iter() {
            if via.from == layer || via.to == layer {
                obstacles.push(Aabb::from_point(via.at).inflated(via.drill / 2 + gap));
            }
        }
        for (_, c) in board.components.iter() {
            if let Some(fp) = board.footprints.get(c.footprint) {
                for opening in &fp.openings {
                    if !opening.paste
                        && (opening.side == c.side) == (side == copperweft_model::Side::Top)
                    {
                        obstacles.push(
                            opening
                                .polygon
                                .transformed(c.transform())
                                .aabb()
                                .inflated(gap),
                        );
                    }
                }
                for pad in &fp.pads {
                    if pad.kind.drill().is_some()
                        || (!pad.no_mask
                            && (c.side == pad.side) == (side == copperweft_model::Side::Top))
                    {
                        let margin = pad
                            .mask_expansion
                            .unwrap_or(options.mask_expansion)
                            .max(Nm::ZERO);
                        obstacles.push(pad.bounds_in_board(c.transform()).inflated(margin + gap));
                    }
                }
            }
        }
    }
    let mut automatic = Vec::new();
    let mut outlines = Vec::new();
    for (_, component) in board.components.iter() {
        if component.side != side {
            continue;
        }
        let Some(fp) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for contour in &fp.silkscreen {
            let mut points = contour.transformed(placement).points().to_vec();
            if points.first() != points.last()
                && let Some(first) = points.first().copied()
            {
                points.push(first);
            }
            if points.len() < 2 {
                continue;
            }
            if jlc {
                outlines.push((component.reference.as_str(), points));
            } else {
                sheet.push(Primitive::Draw {
                    aperture: Aperture::circle(width),
                    points,
                    polarity: Polarity::Dark,
                });
            }
        }
        let over = fp.pads.iter().fold(Aabb::EMPTY, |all, pad| {
            all.union(pad.bounds_in_board(placement))
        });
        let text = &component.reference;
        if over == Aabb::EMPTY || text.is_empty() {
            continue;
        }
        let span = crate::text::width(text, height);
        let x = (over.min().x + over.max().x) / 2 - span / 2;
        let y = (over.min().y + over.max().y) / 2 - height / 2;
        let above = Point::new(x, over.max().y + height / 2);
        if let Some(offset) = component.silk_offset {
            let h = if offset.compact && !jlc {
                height.min(crate::text::SilkOffset::COMPACT_HEIGHT)
            } else {
                height
            };
            let mut candidate = GerberLayer::new(sheet.function.clone());
            for points in offset.lines(text, component.at, h) {
                candidate.push(Primitive::Draw {
                    aperture: Aperture::circle(width),
                    points,
                    polarity: Polarity::Dark,
                });
            }
            let bounds = candidate.bounds();
            if !jlc || (bounds != Aabb::EMPTY && fits(board, bounds, &obstacles)) {
                if jlc {
                    obstacles.push(bounds.inflated(gap));
                }
                sheet.primitives.extend(candidate.primitives);
                continue;
            }
        }
        if !jlc {
            draw_label(&mut sheet, text, above, height, width);
            continue;
        }
        let origins = [
            above,
            Point::new(x, over.min().y - height - height / 2),
            Point::new(over.max().x + height / 2, y),
            Point::new(over.min().x - span - height / 2, y),
        ];
        automatic.push((text, origins));
    }
    // Reserve every valid manual position before trying automatic candidates.
    for (text, origins) in automatic {
        let mut placed = false;
        for origin in origins {
            let mut candidate = GerberLayer::new(sheet.function.clone());
            draw_label(&mut candidate, text, origin, height, width);
            let bounds = candidate.bounds();
            if bounds != Aabb::EMPTY && fits(board, bounds, &obstacles) {
                obstacles.push(bounds.inflated(gap));
                sheet.primitives.extend(candidate.primitives);
                placed = true;
                break;
            }
        }
        if !placed {
            omitted.push_str(&format!("{side:?} {text} reference\n"));
        }
    }
    // Text takes priority. Never print fragments of a reference.
    for (reference, points) in outlines {
        let mut skipped = 0;
        for pair in points.windows(2) {
            let line = Primitive::Draw {
                aperture: Aperture::circle(width),
                points: pair.to_vec(),
                polarity: Polarity::Dark,
            };
            if stroke_fits(
                board,
                copperweft_geom::Segment::new(pair[0], pair[1]),
                width / 2,
                &obstacles,
            ) {
                sheet.push(line);
            } else {
                skipped += 1;
            }
        }
        if skipped > 0 {
            omitted.push_str(&format!(
                "{side:?} {reference} outline segments omitted: {skipped}\n"
            ));
        }
    }
    sheet
}

fn stroke_fits(
    board: &Board,
    line: copperweft_geom::Segment,
    radius: Nm,
    obstacles: &[copperweft_geom::Aabb],
) -> bool {
    use copperweft_geom::{Containment, Contour};
    let bounds = line.aabb().inflated(radius);
    if obstacles.iter().any(|o| {
        o.intersects(bounds)
            && (o.contains(line.start)
                || Contour::from_aabb(*o)
                    .edges()
                    .any(|edge| !line.distance_cmp_segment(edge, radius).is_gt()))
    }) {
        return false;
    }
    !board.outline.is_empty()
        && board.outline.iter().enumerate().all(|(i, c)| {
            let expected = if i == 0 {
                Containment::Inside
            } else {
                Containment::Outside
            };
            c.contains_point(line.start) == expected
                && c.edges().all(|edge| {
                    line.distance_cmp_segment(edge, radius + Nm::new(200_000))
                        .is_gt()
                })
        })
}

fn fits(board: &Board, ink: copperweft_geom::Aabb, obstacles: &[copperweft_geom::Aabb]) -> bool {
    use copperweft_geom::{Containment, Contour};
    if obstacles.iter().any(|o| o.intersects(ink)) {
        return false;
    }
    let area = ink.inflated(Nm::new(200_000));
    let rect = Contour::from_aabb(area);
    !board.outline.is_empty()
        && board.outline.iter().enumerate().all(|(i, c)| {
            let expected = if i == 0 {
                Containment::Inside
            } else {
                Containment::Outside
            };
            c.contains_point(area.min()) == expected
                && !c
                    .edges()
                    .any(|e| area.contains(e.start) || rect.intersects_segment(e))
        })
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
                if !pad.copper_layers(stackup, component.side).contains(layer) {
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
        for opening in &footprint.openings {
            if opening.paste && component.dnp {
                continue;
            }
            let layer = match (opening.paste, opening.side == component.side) {
                (true, true) => &mut paste_top,
                (true, false) => &mut paste_bottom,
                (false, true) => &mut mask_top,
                (false, false) => &mut mask_bottom,
            };
            layer.push(Primitive::Region {
                polygon: opening.polygon.transformed(placement),
                polarity: Polarity::Dark,
            });
        }
        for pad in &footprint.pads {
            let copper = copperweft_geom::Polygon::new(
                pad.outline_in_board(placement, options.arc_tolerance),
            );
            let opening = copperweft_geom::offset(
                std::slice::from_ref(&copper),
                pad.mask_expansion.unwrap_or(options.mask_expansion),
                copperweft_geom::JoinStyle::CLEARANCE,
            );
            let on_top = component.side == pad.side;
            let through = pad.kind.drill().is_some();
            // **A through-hole pad is open on both sides.** It has copper on both, and it
            // is soldered from the side opposite the component: with the opening on the
            // component's side only, the mask would cover the pads a header is soldered to.
            for (mask, here) in [(&mut mask_top, on_top), (&mut mask_bottom, !on_top)] {
                if !pad.no_mask && (here || through) {
                    for polygon in &opening {
                        mask.push(Primitive::Region {
                            polygon: polygon.clone(),
                            polarity: Polarity::Dark,
                        });
                    }
                }
            }
            // **No paste on through holes.** The solder would fall into the hole.
            if !through && !component.dnp && !pad.no_paste {
                let paste = if on_top {
                    &mut paste_top
                } else {
                    &mut paste_bottom
                };
                let apertures = copperweft_geom::offset(
                    &[copperweft_geom::Polygon::new(
                        pad.paste_outline(placement, options.arc_tolerance),
                    )],
                    pad.paste_expansion.unwrap_or(Nm::ZERO),
                    copperweft_geom::JoinStyle::CLEARANCE,
                );
                if apertures.is_empty() {
                    return Err(format!(
                        "{}.{}: paste margin removes the entire aperture; use no_paste to omit it explicitly",
                        component.reference, pad.name
                    ));
                }
                for polygon in apertures {
                    paste.push(Primitive::Region {
                        polygon,
                        polarity: Polarity::Dark,
                    });
                }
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
    let mut omitted = String::new();
    let silk_top = legend(board, copperweft_model::Side::Top, options, &mut omitted);
    let silk_bottom = legend(board, copperweft_model::Side::Bottom, options, &mut omitted);
    if !omitted.is_empty() {
        out.insert("JLCPCB-legend.txt".into(), omitted);
    }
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
    let mut npth = DrillFile::new(false);
    npth.layer_span = drill.layer_span;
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
            end: None,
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
            if let Some(size) = pad.kind.drill() {
                let file = if pad.kind.is_connectable() {
                    &mut drill
                } else {
                    &mut npth
                };
                file.holes.push(DrillHole {
                    end: pad.slot_axis(placement).map(|s| s.end),
                    at: pad
                        .slot_axis(placement)
                        .map_or_else(|| placement.apply(pad.at), |s| s.start),
                    diameter: size,
                });
            }
        }
    }
    let drill_options = ExcellonOptions {
        creation_date: options.creation_date.clone(),
        ..ExcellonOptions::default()
    };
    for file in core::iter::once(&drill)
        .chain(partial.values())
        .chain((!npth.is_empty()).then_some(&npth))
    {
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

    if let Some(codes) = &options.jlc_assembly {
        let bom = BomOptions {
            format: crate::assembly::BomFormat::Jlcpcb,
            ..Default::default()
        };
        out.insert(
            "JLCPCB-BOM.csv".into(),
            crate::assembly::write_bom_with_codes(&rows, &bom, codes),
        );
        out.insert(
            "JLCPCB-CPL.csv".into(),
            write_pnp(&rows, &PnpOptions::jlcpcb()),
        );
    }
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

    if options.filled_capped_vias {
        out.insert("copperweft-via-process.txt".into(), "REQUIRED: Fill and copper-cap all vias, including via-in-pad. Confirm this process with the fabricator before production.\n".into());
    }
    if options.preview {
        out.insert(
            crate::publish::PREVIEW.into(),
            "INCOMPLETE DESIGN - FOR INSPECTION ONLY. DO NOT MANUFACTURE.\n".into(),
        );
    }
    Ok(out)
}

/// Writes the full set to a directory. Only a complete, unchanged prior
/// export can be replaced. The local ownership record is excluded from
/// the returned list of files intended for manufacturing.
pub fn write_package(
    board: &Board,
    options: &ExportOptions,
    dir: &Path,
) -> Result<Vec<String>, String> {
    write_package_report(board, options, dir).map(|report| report.files)
}

/// A successful publication can still leave staging files to clean up.
#[derive(Debug)]
pub struct ExportReport {
    pub files: Vec<String>,
    pub legend_omissions: Vec<String>,
    pub cleanup_warning: Option<String>,
}

/// Same as write_package, including any non-fatal cleanup warning.
pub fn write_package_report(
    board: &Board,
    options: &ExportOptions,
    dir: &Path,
) -> Result<ExportReport, String> {
    let files = package(board, options)?;
    let names = files.keys().cloned().collect();
    let legend_omissions = files
        .get("JLCPCB-legend.txt")
        .map(|s| s.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    let cleanup_warning = crate::publish::write(dir, files)?;
    Ok(ExportReport {
        legend_omissions,
        files: names,
        cleanup_warning,
    })
}

fn err(why: impl std::fmt::Display) -> String {
    why.to_string()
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
    fn legend_avoids_surface_drills_and_tests_diagonal_strokes() {
        let mut board = a_board();
        let s = copperweft_geom::Segment::new(p("-5", "-5"), p("5", "5"));
        assert!(stroke_fits(
            &board,
            s,
            mmv("0.075"),
            &[Aabb::from_corners(p("-4", "2"), p("-3", "3"))]
        ));
        assert!(!stroke_fits(
            &board,
            s,
            mmv("0.075"),
            &[Aabb::from_corners(p("-1", "-1"), p("1", "1"))]
        ));
        board.vias.insert(Via::new(
            p("0", "1.6"),
            mmv("0.6"),
            mmv("0.3"),
            CopperLayer(0),
            CopperLayer(3),
        ));
        let opts = ExportOptions {
            jlc_assembly: Some(Default::default()),
            ..Default::default()
        };
        assert!(
            silkscreen(&board, copperweft_model::Side::Top, &opts)
                .bounds()
                .max()
                .y
                < Nm::ZERO
        );
    }

    #[test]
    fn manual_position_wins_over_an_earlier_automatic_label() {
        let mut board = a_board();
        let mut second = board.components.values().next().unwrap().clone();
        second.at = p("6", "0");
        second.reference = "R2".into();
        second.silk_offset = Some(p("-5.85", "1.7").to_vec().into());
        board.components.insert(second);
        let opts = ExportOptions {
            jlc_assembly: Some(Default::default()),
            ..Default::default()
        };
        let sheet = silkscreen(&board, copperweft_model::Side::Top, &opts);
        // R2 occupies the requested spot above R1, so R1 goes below its pads.
        assert!(sheet.bounds().min().y < Nm::ZERO);
        assert!(sheet.bounds().max().x < mmv("2"));
    }

    #[test]
    fn process_legend_respects_cutouts_and_reports_unplaceable_labels() {
        let mut board = a_board();
        let opts = ExportOptions {
            jlc_assembly: Some(Default::default()),
            ..Default::default()
        };
        let top = copperweft_model::Side::Top;
        let first = silkscreen(&board, top, &opts);
        assert!(first.bounds().min().y > Nm::ZERO);
        assert_eq!(first.apertures(), vec![Aperture::circle(mmv("0.15"))]);
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            p("-0.1", "1.5"),
            p("0.1", "1.6"),
        )));
        assert!(silkscreen(&board, top, &opts).bounds().max().y < Nm::ZERO);
        board.outline = vec![Contour::from_aabb(Aabb::from_corners(
            p("-1.6", "-1"),
            p("1.6", "1"),
        ))];
        assert!(package(&board, &opts).unwrap()["JLCPCB-legend.txt"].contains("R1 reference"));
        assert!(
            !silkscreen(&board, top, &ExportOptions::default())
                .primitives
                .is_empty()
        );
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

    fn output_dir(case: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("copperweft-fab-{case}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn six_layers(dir: &Path) {
        let mut board = a_board();
        board.stackup = Stackup::standard(6);
        for via in board.vias.values_mut() {
            via.to = board.stackup.bottom();
        }
        for c in board.components.values_mut() {
            c.side = copperweft_model::Side::Bottom;
        }
        write_package(
            &board,
            &ExportOptions {
                filled_capped_vias: true,
                ..Default::default()
            },
            dir,
        )
        .unwrap();
    }

    #[test]
    fn only_unchanged_files_from_the_previous_export_are_retired() {
        let dir = output_dir("stale");
        let unrelated = ["copper_supplier.gbr", "drill_backup.xln", "notes.txt"];
        for name in unrelated {
            std::fs::write(dir.join(name), "keep me").unwrap();
        }
        six_layers(&dir);
        let stale = [
            "copper_bottom_l6.gbr",
            "copper_inner_l5.gbr",
            "drill_1_6.xln",
            "PnP_bottom.txt",
            "copperweft-via-process.txt",
        ];
        for name in stale {
            assert!(dir.join(name).is_file(), "{name}");
        }
        let files = write_package(&a_board(), &ExportOptions::default(), &dir).unwrap();
        for name in stale {
            assert!(!dir.join(name).exists(), "{name}");
        }
        for name in unrelated {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), "keep me");
        }
        assert!(files.contains(&"copper_bottom_l4.gbr".to_owned()));
        assert_eq!(
            files,
            write_package(&a_board(), &ExportOptions::default(), &dir).unwrap()
        );
        assert_eq!(
            files.len(),
            package(&a_board(), &ExportOptions::default())
                .unwrap()
                .len()
        );
    }

    #[test]
    fn modified_outputs_and_invalid_records_stop_the_entire_export() {
        for name in ["BOM.csv", "drill_1_6.xln", ".copperweft-fab"] {
            let dir = output_dir(name);
            six_layers(&dir);
            std::fs::write(dir.join(name), "edited").unwrap();
            let before = std::fs::read(dir.join("board.gbrjob")).unwrap();
            let why = write_package(&a_board(), &ExportOptions::default(), &dir).unwrap_err();
            assert!(why.contains("new folder"), "{why}");
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"edited");
            assert_eq!(std::fs::read(dir.join("board.gbrjob")).unwrap(), before);
            assert!(dir.join("copper_bottom_l6.gbr").exists());
            assert!(!dir.join("copper_bottom_l4.gbr").exists());
        }
    }

    #[test]
    fn an_archived_export_can_be_recreated_with_the_record_left_behind() {
        let dir = output_dir("archived");
        let export = || write_package(&a_board(), &ExportOptions::default(), &dir).unwrap();
        let files = export();
        for name in &files {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        assert_eq!(export(), files);
    }

    #[test]
    fn missing_files_are_named_even_if_the_new_board_no_longer_needs_them() {
        let dir = output_dir("missing");
        six_layers(&dir);
        for name in ["BOM.csv", "drill_1_6.xln"] {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        let why = write_package(&a_board(), &ExportOptions::default(), &dir).unwrap_err();
        assert!(
            why.contains("BOM.csv") && why.contains("drill_1_6.xln"),
            "{why}"
        );
        assert!(!dir.join("BOM.csv").exists());
        assert!(dir.join("copper_bottom_l6.gbr").exists());
    }

    #[test]
    fn untracked_layer_files_are_ignored_until_they_would_be_overwritten() {
        let dir = output_dir("extra-layers");
        let export = || write_package(&a_board(), &ExportOptions::default(), &dir);
        export().unwrap();
        let foreign = ["drill_1_2.xln", "copper_inner_l5.gbr"];
        for name in foreign {
            std::fs::write(dir.join(name), "supplier").unwrap();
        }
        export().unwrap();
        let mut board = a_board();
        board.stackup = Stackup::standard(6);
        let why = write_package(&board, &ExportOptions::default(), &dir).unwrap_err();
        assert!(why.contains("copper_inner_l5.gbr"), "{why}");
        for name in foreign {
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"supplier");
        }
        assert!(dir.join("copper_bottom_l4.gbr").exists());
    }

    #[test]
    fn preview_is_marked_and_cannot_replace_production() {
        let dir = output_dir("production");
        let options = ExportOptions {
            preview: true,
            ..Default::default()
        };
        write_package(&a_board(), &ExportOptions::default(), &dir).unwrap();
        assert!(write_package(&a_board(), &options, &dir).is_err());
        assert!(!dir.join(crate::publish::PREVIEW).exists());
        let dir = output_dir("preview");
        write_package(&a_board(), &options, &dir).unwrap();
        assert!(dir.join(crate::publish::PREVIEW).exists());
        write_package(&a_board(), &options, &dir).unwrap();
    }

    #[test]
    fn failed_write_restores_the_previous_set_and_its_record() {
        let dir = output_dir("rollback");
        six_layers(&dir);
        let before = || {
            std::fs::read_dir(&dir)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    (entry.file_name(), std::fs::read(entry.path()).unwrap())
                })
                .collect::<BTreeMap<_, _>>()
        };
        let original = before();
        let mut files = package(&a_board(), &ExportOptions::default()).unwrap();
        // Force create_new to fail after all real outputs have been written.
        files.insert("z\0".into(), String::new());
        assert!(crate::publish::write(&dir, files).is_err());
        assert_eq!(before(), original);
        write_package(&a_board(), &ExportOptions::default(), &dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_an_output_name_is_never_followed() {
        let dir = output_dir("link");
        std::fs::write(dir.join("supplier"), "original").unwrap();
        std::os::unix::fs::symlink("supplier", dir.join("BOM.csv")).unwrap();
        assert!(write_package(&a_board(), &ExportOptions::default(), &dir).is_err());
        assert!(dir.join("BOM.csv").is_symlink());
        assert_eq!(std::fs::read(dir.join("supplier")).unwrap(), b"original");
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

    #[test]
    fn stencil_and_mask_are_independent_of_copper_and_population() {
        let mut board = a_board();
        let export = |b: &Board| package(b, &ExportOptions::default()).unwrap();
        let before = export(&board);
        board.components.values_mut().next().unwrap().dnp = true;
        let dnp = export(&board);
        for name in ["soldermask_top.gbr", "copper_top_l1.gbr"] {
            assert_eq!(before[name], dnp[name]);
        }
        assert!(
            crate::gerber::read_layer(&dnp["solderpaste_top.gbr"])
                .unwrap()
                .primitives
                .is_empty()
        );
        assert!(dnp["PnP.txt"].is_empty());
        board.components.values_mut().next().unwrap().dnp = false;
        board.footprints.values_mut().next().unwrap().pads[0].no_paste = true;
        let contact = export(&board);
        assert_eq!(contact["solderpaste_top.gbr"], dnp["solderpaste_top.gbr"]);
        assert_eq!(contact["BOM.csv"], before["BOM.csv"]);
        let pad = &mut board.footprints.values_mut().next().unwrap().pads[0];
        pad.no_paste = false;
        pad.no_mask = true;
        pad.paste_expansion = Some(mmv("-0.1"));
        let shrunk = export(&board);
        let layer = crate::gerber::read_layer(&shrunk["solderpaste_top.gbr"]).unwrap();
        let Primitive::Region { polygon, .. } = &layer.primitives[0] else {
            panic!("expected paste region")
        };
        assert_eq!(polygon.outer().aabb().width(), mmv("0.6"));
        assert_eq!(shrunk["copper_top_l1.gbr"], before["copper_top_l1.gbr"]);
        assert_eq!(
            crate::gerber::read_layer(&shrunk["soldermask_top.gbr"])
                .unwrap()
                .primitives
                .len(),
            1
        );
    }

    #[test]
    fn mechanical_holes_are_drilled_separately_without_paste_or_copper() {
        let mut board = a_board();
        let before = package(&board, &ExportOptions::default()).unwrap();
        let mut fp = Footprint::new("Mount");
        fp.pads.push(Pad {
            kind: copperweft_model::PadKind::NonPlated { drill: mmv("2.75") },
            ..Pad::smd(
                "",
                PadShape::Circle {
                    diameter: mmv("2.75"),
                },
                Point::ORIGIN,
            )
        });
        let id = board.footprints.insert(fp);
        board
            .components
            .insert(Component::new("H1", id, p("2", "3")));
        let files = package(&board, &ExportOptions::default()).unwrap();
        let holes = crate::excellon::read_drill(&files["drill_npth_1_4.xln"]).unwrap();
        assert!(!holes.plated);
        assert_eq!(holes.holes.len(), 1);
        assert_eq!(holes.holes[0].diameter, mmv("2.75"));
        for (name, data) in before {
            if name.starts_with("copper_") || name.contains("paste") || name.ends_with(".xln") {
                assert_eq!(files[&name], data, "{name}");
            }
        }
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
        let board = a_board();
        let over = Aabb::from_corners(p("-1.15", "-0.7"), p("1.45", "0.7"));
        let sheet = silkscreen(
            &board,
            copperweft_model::Side::Top,
            &ExportOptions::default(),
        );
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

    #[test]
    fn manual_silk_follows_the_part_and_leaves_the_pads_in_place() {
        let mut board = a_board();
        let part = board.components.values_mut().next().unwrap();
        part.at = p("1", "2");
        part.silk_offset = Some(p("2", "-5").to_vec().into());
        let sheet = silkscreen(
            &board,
            copperweft_model::Side::Top,
            &ExportOptions::default(),
        );
        // R1 has a 1.12 mm advance box. The last glyph has a narrower ink width.
        let mut expected = GerberLayer::new(sheet.function.clone());
        draw_label(
            &mut expected,
            "R1",
            p("2.44", "-3.4"),
            mmv("0.8"),
            mmv("0.12"),
        );
        assert_eq!(sheet.primitives, expected.primitives);
    }

    #[test]
    fn compact_vertical_silk_has_a_half_mm_stroke_span() {
        let mut board = a_board();
        board.components.values_mut().next().unwrap().silk_offset = Some(crate::text::SilkOffset {
            delta: p("3", "2").to_vec(),
            compact: true,
            vertical: true,
        });
        let bounds = silkscreen(
            &board,
            copperweft_model::Side::Top,
            &ExportOptions::default(),
        )
        .bounds();
        assert_eq!(bounds.min().x, mmv("2.69"));
        assert_eq!(bounds.max().x, mmv("3.31"));
        assert!(bounds.height() > bounds.width());
        let smaller = ExportOptions {
            silk_height: mmv("0.4"),
            ..Default::default()
        };
        let sheet = silkscreen(&board, copperweft_model::Side::Top, &smaller);
        assert_eq!(sheet.bounds().width(), mmv("0.52"));
    }

    /// If the height is 0, no text is output. **It can be turned off in the settings.**
    #[test]
    fn no_silk_height_means_no_strokes() {
        let options = ExportOptions {
            silk_height: Nm::ZERO,
            ..ExportOptions::default()
        };
        let sheet = silkscreen(&a_board(), copperweft_model::Side::Top, &options);
        assert!(sheet.primitives.is_empty());
    }
}
