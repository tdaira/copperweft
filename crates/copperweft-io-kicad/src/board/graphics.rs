//! Fabrication geometry belonging to an individual footprint.
use super::*;
use crate::{element_points, has_copper, read_pad_geometry};
use copperweft_geom::{CapStyle, JoinStyle, Polygon, offset, stroke_open};
use copperweft_model::{Footprint, Opening, Pad, PadShape};

pub(super) fn margins(setup: Option<&Node>, fp: &Node, source: &Node, pad: &mut Pad) -> Result<()> {
    let inherited = |key: &str| source.get(key).or_else(|| fp.get(key));
    let margin = |key: &str, global: &str| {
        inherited(key)
            .or_else(|| setup.and_then(|n| n.get(global)))
            .map(|v| v.length(1).ok_or_else(|| format!("invalid {key}")))
            .transpose()
    };
    pad.mask_expansion = margin("solder_mask_margin", "pad_to_mask_clearance")?;
    pad.paste_expansion = margin("solder_paste_margin", "pad_to_paste_clearance")?;
    if let Some(v) = [source, fp]
        .into_iter()
        .find_map(|n| {
            n.get("solder_paste_margin_ratio")
                .or_else(|| n.get("solder_paste_ratio"))
        })
        .or_else(|| setup.and_then(|n| n.get("pad_to_paste_clearance_ratio")))
    {
        // The decimal ratio uses the same six-place scale as millimetres to nm.
        let ppm = v
            .length(1)
            .and_then(|v| i32::try_from(v.as_nm()).ok())
            .filter(|v| (-499_999..=1_000_000).contains(v))
            .ok_or("invalid solder paste ratio")?;
        if ppm != 0 && !pad.no_paste {
            if matches!(pad.shape, PadShape::Custom { .. }) {
                return Err("unsupported paste ratio on custom pad".into());
            }
            pad.paste_ratio_ppm = Some(ppm);
        }
    }
    for paste in [true, false] {
        let delta = if paste {
            pad.paste_expansion
        } else {
            pad.mask_expansion
        };
        if let Some(d) = delta.filter(|d| *d < Nm::ZERO) {
            let outline = if paste {
                pad.paste_outline(Transform::IDENTITY, crate::ARC_TOLERANCE)
            } else {
                pad.shape.outline(crate::ARC_TOLERANCE)
            };
            if offset(&[Polygon::new(outline)], d, JoinStyle::CLEARANCE).is_empty() {
                return Err(format!("margin removes aperture on pad {}", pad.name));
            }
        }
    }
    Ok(())
}

fn draw(n: &Node) -> Result<Vec<Polygon>> {
    let closed = match word(n, 0) {
        Some("fp_line" | "fp_arc") => false,
        Some("fp_circle" | "fp_poly" | "fp_rect") => true,
        _ => return Err(format!("unsupported fabrication graphic {:?}", word(n, 0))),
    };
    if n.get("radius")
        .is_some_and(|v| v.length(1) != Some(Nm::ZERO))
    {
        return Err("unsupported rounded graphic".into());
    }
    let stroke = n.get("stroke").unwrap_or(n);
    if stroke
        .get("type")
        .and_then(|v| word(v, 1))
        .is_some_and(|s| !matches!(s, "solid" | "default"))
    {
        return Err("unsupported dashed fabrication graphic".into());
    }
    let width = field(stroke, "width")?
        .length(1)
        .filter(|v| *v >= Nm::ZERO)
        .ok_or("invalid stroke width")?;
    let mut points = if n.is("fp_poly") {
        polygon(n)?.points().to_vec()
    } else {
        element_points(n)
    };
    if points.len() < if closed { 3 } else { 2 } {
        return Err("invalid footprint drawing".into());
    }
    let fill = n.get("fill").and_then(|v| word(v, 1));
    if closed && matches!(fill, Some("yes" | "solid")) {
        let outline = Contour::new(points);
        validate_loops(std::slice::from_ref(&outline))?;
        return Ok(offset(
            &[Polygon::new(outline)],
            width / 2,
            JoinStyle::CLEARANCE,
        ));
    }
    if width == Nm::ZERO || !matches!(fill, None | Some("no" | "none")) {
        return Err("unsupported fabrication fill".into());
    }
    if closed {
        points.push(points[0]);
    }
    Ok(stroke_open(&points, width, CapStyle::Round))
}

fn insert(fp: &mut Footprint, layer: &str, polys: Vec<Polygon>, bottom: bool) -> Result<()> {
    let mut side = match layer {
        "F.Cu" | "F.Mask" | "F.Paste" => Side::Top,
        "B.Cu" | "B.Mask" | "B.Paste" => Side::Bottom,
        _ => return Err(format!("unsupported footprint layer {layer}")),
    };
    if bottom {
        side = side.flipped();
    }
    if polys.is_empty() {
        return Err("empty fabrication graphic".into());
    }
    for mut polygon in polys {
        if bottom {
            polygon = polygon.transformed(Transform::placement(
                Point::ORIGIN,
                Angle::ZERO,
                Mirror::AcrossX,
            ));
        }
        if layer.ends_with(".Cu") {
            if !polygon.holes().is_empty() {
                return Err("unsupported copper graphic with holes".into());
            }
            // Unnumbered isolated copper participates in DRC, fills and routing.
            let mut pad = Pad::smd(
                "",
                PadShape::Custom {
                    outline: polygon.outer().clone(),
                },
                Point::ORIGIN,
            );
            pad.side = side;
            pad.no_mask = true;
            pad.no_paste = true;
            fp.pads.push(pad);
        } else {
            fp.openings.push(Opening {
                side,
                paste: layer.ends_with(".Paste"),
                polygon,
            });
        }
    }
    Ok(())
}

pub(super) fn import(n: &Node, fp: &mut Footprint, bottom: bool, rotation: Angle) -> Result<()> {
    for item in n.items() {
        if item.is("pad") && !has_copper(item) {
            if word(item, 1) != Some("")
                || word(item, 2) != Some("smd")
                || !matches!(
                    word(item, 3),
                    Some("circle" | "oval" | "rect" | "roundrect")
                )
            {
                return Err("unsupported standalone aperture pad".into());
            }
            reject(item, &["net", "drill", "chamfer", "padstack"])?;
            let mut issues = Vec::new();
            let mut pad = read_pad_geometry(item, &mut issues).ok_or("invalid aperture")?;
            if !issues.is_empty() {
                return Err(issues[0].to_string());
            }
            pad.rotation = angle(item)? - rotation;
            // KiCad plots a standalone aperture at its drawn size, even
            // when the file has local or inherited pad allowances.
            let layers = field(item, "layers")?;
            if layers.items().len() < 2
                || [1, 2].iter().any(|&i| {
                    item.get("size")
                        .and_then(|s| s.length(i))
                        .is_none_or(|n| n <= Nm::ZERO)
                })
            {
                return Err("invalid aperture size or layers".into());
            }
            let outline = pad.outline_in_board(Transform::IDENTITY, crate::ARC_TOLERANCE);
            for entry in &layers.items()[1..] {
                let layer = entry.word().ok_or("invalid aperture layer")?;
                insert(fp, layer, vec![Polygon::new(outline.clone())], bottom)?;
            }
        } else if !item.is("pad") {
            let layers = item
                .all("layer")
                .chain(item.all("layers"))
                .flat_map(|n| &n.items()[1..])
                .filter_map(Node::word);
            for layer in layers {
                if layer == "Edge.Cuts" {
                    return Err("footprint contains a board edge".into());
                }
                if ![".Cu", ".Mask", ".Paste"]
                    .iter()
                    .any(|s| layer.ends_with(s))
                {
                    continue;
                }
                let mut polys = draw(item)?;
                if layer.ends_with(".Mask")
                    && let Some(margin) = item.get("solder_mask_margin")
                {
                    let delta = margin.length(1).ok_or("invalid graphic mask margin")?;
                    polys = offset(&polys, delta, JoinStyle::CLEARANCE);
                }
                insert(fp, layer, polys, bottom)?;
            }
        }
    }
    Ok(())
}
