//! Additional process checks for routed FR-4 and green solder mask.
use super::*;
use copperweft_geom::{JoinStyle, Polygon, offset};

fn opening(a: &DrcItem) -> Vec<Polygon> {
    match a.mask_expansion {
        None => vec![],
        Some(d) if d.is_zero() => a.shape.clone(),
        Some(d) => offset(&a.shape, d, JoinStyle::CLEARANCE),
    }
}
pub(super) fn check(input: &DrcInput<'_>, index: &SpatialIndex, report: &mut DrcReport) {
    let items = input.items;
    if let Some(limit) = input.rules.fab.via_land_floor() {
        for a in items.iter().filter(|a| a.kind == ItemKind::Via) {
            if let Some(width) = a.width
                && width < limit
            {
                report.push(Violation {
                    constraint: "fab_via_diameter",
                    severity: Severity::Error,
                    source: input.rules.fab.name.clone(),
                    message: format!("{}: via diameter {width} < {limit}", a.reference),
                    location: a.location(),
                    layer: a.layers.first().copied(),
                    items: vec![a.reference.clone()],
                });
            }
        }
    }
    let masks = items
        .iter()
        .map(|a| {
            if a.kind == ItemKind::Pad {
                opening(a)
            } else {
                vec![]
            }
        })
        .collect::<Vec<_>>();
    let extra = items
        .iter()
        .filter_map(|a| a.mask_expansion)
        .max()
        .unwrap_or_default()
        .max(Nm::ZERO);
    for (i, a) in items
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == ItemKind::Pad)
    {
        let mut emit = |rule: &'static str, b: &DrcItem, limit: Nm, layer| {
            report.push(Violation {
                constraint: rule,
                severity: Severity::Error,
                source: input.rules.fab.name.clone(),
                message: format!("{} / {} · {rule} < {limit}", a.reference, b.reference),
                location: a.location(),
                layer: Some(layer),
                items: vec![a.reference.clone(), b.reference.clone()],
            });
        };
        let reach = Nm::new(450000) + extra + extra;
        for j in index.neighbours(items, i, reach) {
            let b = &items[j];
            let Some(layer) = a.shares_layer(b) else {
                continue;
            };
            if b.kind == ItemKind::Pad && j > i {
                if a.hole.is_none()
                    && b.hole.is_none()
                    && !a.same_net_as(b)
                    && !(same_pin(a, b)
                        && matches!(&a.reference,ItemRef::Pad{pad,..} if !pad.is_empty()))
                    && violates_clearance(&a.shape, &b.shape, Nm::new(150000))
                {
                    emit("smd_spacing", b, Nm::new(150000), layer);
                }
                if !masks[i].is_empty()
                    && !masks[j].is_empty()
                    && !(same_pin(a, b)
                        && matches!(&a.reference,ItemRef::Pad{pad,..} if !pad.is_empty()))
                    && !(a.same_net_as(b)
                        && a.component.is_some()
                        && a.component == b.component
                        && masks[i] == masks[j])
                    && violates_clearance(&masks[i], &masks[j], Nm::new(100000))
                {
                    emit("mask_bridge", b, Nm::new(100000), layer);
                }
                if let (Some(h), Some(k)) = (a.hole, b.hole)
                    && h.tool_path().violates_clearance(
                        k.tool_path(),
                        (h.diameter + k.diameter) / 2 + Nm::new(450000),
                    )
                {
                    emit("pad_hole_spacing", b, Nm::new(450000), layer);
                }
            }
            if b.kind != ItemKind::Track || a.same_net_as(b) {
                continue;
            }
            if (layer.0 == 0 || layer.0 + 1 == input.layer_count)
                && !masks[i].is_empty()
                && violates_clearance(&masks[i], &b.shape, Nm::new(90000))
            {
                emit("mask_track", b, Nm::new(90000), layer);
            }
            let gap = if let Some(hole) = a.hole {
                let limit = Nm::new(if hole.plated { 280000 } else { 200000 });
                if let Some(w) = b.width
                    && b.path.windows(2).any(|p| {
                        let track = copperweft_geom::Segment::new(p[0], p[1]);
                        let radius = limit + (hole.diameter + w) / 2;
                        track.violates_clearance(hole.tool_path(), radius)
                    })
                {
                    emit("pad_hole_track", b, limit, layer);
                }
                continue;
            } else if a.round_smd.is_some() && input.layer_count >= 4 {
                Nm::new(90000)
            } else {
                Nm::new(100000)
            };
            if violates_clearance(&a.shape, &b.shape, gap) {
                emit("pad_track", b, gap, layer);
            }
        }
    }
}
