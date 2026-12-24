//! Inspect cached KiCad fills before the first Copperweft refill.
use copperweft_drc::{DrcItem, ItemRef};
use copperweft_model::{Board, PadConnection};
use serde_json::{Value, json};

pub(super) fn starved(board: &Board, items: &[DrcItem], minimum: usize) -> Vec<Value> {
    let mut found = vec![];
    if minimum <= 1 {
        return found;
    }
    for (id, zone) in board.zones.iter() {
        if zone.filled.is_none() {
            continue;
        }
        let islands: Vec<_> = items
            .iter()
            .filter(|i| i.reference == ItemRef::Zone(id.raw()))
            .collect();
        for pad in items
            .iter()
            .filter(|p| matches!(p.reference, ItemRef::Pad { .. }))
        {
            if pad.zone_connection.unwrap_or(zone.pad_connection) != PadConnection::Thermal {
                continue;
            }
            let mut actual = 0;
            let bounds = pad.aabb();
            for island in &islands {
                if !island.same_net_as(pad)
                    || island.shares_layer(pad).is_none()
                    || !bounds.intersects(island.aabb())
                {
                    continue;
                }
                // A spoke crosses the pad perimeter twice. Include cutouts and
                // count a shared vertex just once.
                let mut crossings = vec![];
                for shape in &island.shape {
                    for edge in std::iter::once(shape.outer())
                        .chain(shape.holes())
                        .flat_map(|r| r.edges())
                        .filter(|e| bounds.intersects(e.aabb()))
                    {
                        for p in pad.shape.iter().flat_map(|s| s.outer().edges()) {
                            if let Some(at) = edge.intersection(p)
                                && !crossings.contains(&at)
                            {
                                crossings.push(at);
                            }
                        }
                    }
                }
                actual += crossings.len() / 2;
                if actual >= minimum {
                    break;
                }
            }
            // Zero crossings also describes a solid pad, or one outside the fill.
            if actual == 0 || actual >= minimum {
                continue;
            }
            // KiCad multi-layer zones are split by the importer. A trace
            // on the other face cannot supply a missing thermal spoke.
            let inside = |at| {
                pad.shape
                    .iter()
                    .any(|s| s.contains_point(at) == copperweft_geom::Containment::Inside)
            };
            for track in items.iter().filter(|t| {
                matches!(t.reference, ItemRef::Track(_))
                    && t.same_net_as(pad)
                    && zone
                        .layers
                        .iter()
                        .any(|&l| t.on_layer(l) && pad.on_layer(l))
            }) {
                if let [start, .., end] = track.path.as_slice()
                    && inside(*start) != inside(*end)
                {
                    actual += 1;
                }
            }
            if actual < minimum {
                found.push(json!({"zone":id.raw(),"pad":pad.reference.to_string(),"at":pad.location().to_string(),"spokes":actual,"minimum":minimum}));
            }
        }
    }
    found
}
