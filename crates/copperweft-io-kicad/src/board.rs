//! Import the physical design independently of the schematic and rules.
use std::collections::{BTreeMap, BTreeSet};

use copperweft_geom::{Aabb, Contour, Mirror, Point, Transform};
use copperweft_model::{
    Board, Component, CopperLayer, Net, NetId, NetPin, PadConnection, PinRef, Side, Stackup, Track,
    Via, Zone,
};
use copperweft_units::{Angle, Nm};

use super::{Node, footprint_from_node, point_of, property};

mod stackup;

type Result<T> = std::result::Result<T, String>;
type Nets = BTreeMap<u32, NetId>;

fn word(n: &Node, i: usize) -> Option<&str> {
    n.items().get(i)?.word()
}

fn field<'a>(n: &'a Node, key: &str) -> Result<&'a Node> {
    n.get(key)
        .ok_or_else(|| format!("missing {key} in {:?}", word(n, 0)))
}

fn length(n: &Node, key: &str) -> Result<Nm> {
    field(n, key)?
        .length(1)
        .filter(|x| x.as_nm() > 0)
        .ok_or_else(|| format!("invalid {key}"))
}

fn point(n: &Node, key: &str) -> Result<Point> {
    point_of(n, key).ok_or_else(|| format!("invalid {key}"))
}

fn angle(n: &Node) -> Result<Angle> {
    Angle::parse_deg(word(field(n, "at")?, 3).unwrap_or("0"))
        .map_err(|_| "invalid rotation".to_string())
}

pub(super) fn removes_layers(n: &Node, two_layers: bool) -> bool {
    let enabled = |key| n.get(key).is_some_and(|v| word(v, 1) != Some("no"));
    enabled("remove_unused_layers") && !(two_layers && enabled("keep_end_layers"))
}

fn locked(n: &Node) -> bool {
    n.get("locked").is_some_and(|l| word(l, 1) != Some("no"))
        || n.items().iter().any(|v| v.word() == Some("locked"))
}

fn layer(n: &Node, stack: &Stackup) -> Result<CopperLayer> {
    let name = word(field(n, "layer")?, 1).ok_or("missing copper layer")?;
    stack
        .copper
        .iter()
        .position(|l| l.name == name)
        .and_then(|i| u8::try_from(i).ok())
        .map(CopperLayer)
        .ok_or_else(|| format!("unsupported copper layer {name}"))
}

fn number(n: &Node) -> Result<u32> {
    word(n, 1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "invalid net code".into())
}

fn net(n: &Node, nets: &Nets) -> Result<Option<NetId>> {
    let Some(entry) = n.get("net") else {
        return Ok(None);
    };
    match number(entry)? {
        0 => Ok(None),
        id => nets
            .get(&id)
            .copied()
            .map(Some)
            .ok_or_else(|| format!("unknown net {id}")),
    }
}

fn polygon(n: &Node) -> Result<Contour> {
    let vertices = field(n, "pts")?;
    if vertices.items().iter().skip(1).any(|v| !v.is("xy")) {
        return Err("unsupported polygon vertex".into());
    }
    let mut points = vertices
        .all("xy")
        .map(|xy| {
            Ok(Point::new(
                xy.length(1).ok_or("invalid x")?,
                -xy.length(2).ok_or("invalid y")?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    if points.first() == points.last() {
        points.pop();
    }
    let c = Contour::new(points);
    if !c.is_valid() || c.signed_area_2x() == 0 {
        return Err("degenerate polygon".into());
    }
    Ok(c.oriented_ccw())
}

// Lines can be in any order and run in either direction. Do not invent a
// closing edge or silently turn a second, separate board into a cutout.
fn outline(root: &Node) -> Result<Contour> {
    let mut lines = Vec::new();
    let mut closed = Vec::new();
    for item in root.items() {
        let Some(l) = item.get("layer").and_then(|l| word(l, 1)) else {
            continue;
        };
        if l.ends_with(".Mask") || l.ends_with(".Paste") {
            return Err(format!("unsupported graphic on {l}"));
        }
        if !item.is("gr_text")
            && l.ends_with(".Cu")
            && word(item, 0)
                .is_some_and(|s| s.starts_with("gr_") || matches!(s, "dimension" | "target"))
        {
            return Err(format!("unsupported graphic on {l}"));
        }
        if l != "Edge.Cuts" {
            continue;
        }
        match word(item, 0) {
            Some("gr_rect") => closed.push(Contour::from_aabb(Aabb::from_corners(
                point(item, "start")?,
                point(item, "end")?,
            ))),
            Some("gr_poly") => closed.push(polygon(item)?),
            Some("gr_arc") => {
                let points = super::arc_points(item);
                if points.len() < 2 {
                    return Err("invalid edge arc".into());
                }
                lines.extend(points.windows(2).map(|p| (p[0], p[1])));
            }
            Some("gr_line") => lines.push((point(item, "start")?, point(item, "end")?)),
            kind => return Err(format!("unsupported Edge.Cuts item {kind:?}")),
        }
    }
    if let Some((start, mut end)) = lines.pop() {
        let mut points = vec![start];
        while start != end {
            if points.contains(&end) {
                return Err("branched outline".into());
            }
            points.push(end);
            let i = lines
                .iter()
                .position(|&(a, b)| a == end || b == end)
                .ok_or("open Edge.Cuts outline")?;
            let (a, b) = lines.swap_remove(i);
            end = if a == end { b } else { a };
        }
        closed.push(Contour::new(points));
    }
    if !lines.is_empty()
        || closed.len() != 1
        || !closed[0].is_valid()
        || closed[0].signed_area_2x() == 0
    {
        return Err("expected one closed, non-degenerate outline without cutouts".into());
    }
    let boundary = closed.remove(0);
    let edges = boundary.edges().collect::<Vec<_>>();
    for (i, edge) in edges.iter().enumerate() {
        if edge.start == edge.end
            || edges
                .iter()
                .enumerate()
                .skip(i + 2)
                .any(|(j, other)| !(i == 0 && j == edges.len() - 1) && edge.intersects(*other))
        {
            return Err("self-intersecting or degenerate outline".into());
        }
    }
    Ok(boundary.oriented_ccw())
}

fn reject(n: &Node, keys: &[&str]) -> Result<()> {
    if let Some(key) = keys.iter().find(|key| n.get(key).is_some()) {
        return Err(format!(
            "unsupported {} setting {key}",
            word(n, 0).unwrap_or("item")
        ));
    }
    Ok(())
}

fn component(board: &mut Board, n: &Node, nets: &Nets, reference: &str) -> Result<()> {
    reject(
        n,
        &[
            "solder_mask_margin",
            "solder_paste_margin",
            "solder_paste_ratio",
            "solder_paste_margin_ratio",
            "thermal_bridge_angle",
            "thermal_width",
            "thermal_gap",
            "thermal_bridge_width",
            "net_tie_pad_groups",
        ],
    )?;
    let side = layer(n, &board.stackup)?;
    let bottom = side == board.stackup.bottom();
    if !bottom && side != board.stackup.top() {
        return Err("footprint on internal layer".into());
    }
    let rotation = angle(n)?;
    for item in n.items() {
        if item.is("zone")
            || item.get("layer").and_then(|l| word(l, 1)).is_some_and(|l| {
                l == "Edge.Cuts"
                    || l.ends_with(".Cu")
                    || l.ends_with(".Mask")
                    || l.ends_with(".Paste")
            })
        {
            return Err(
                "footprint contains a zone, board edge or copper/mask/paste graphic".into(),
            );
        }
    }
    let read = footprint_from_node(n, board.stackup.copper_count() == 2);
    if let Some(problem) = read.unsupported.first() {
        return Err(problem.to_string());
    }
    let mut fp = read.footprint;
    if fp.pads.len() != n.all("pad").count() {
        return Err("unreadable pad".into());
    }
    let mut pins = BTreeMap::new();
    for (source, pad) in n.all("pad").zip(&mut fp.pads) {
        reject(
            source,
            &[
                "solder_paste_margin_ratio",
                "solder_paste_ratio",
                "zone_layer_connections",
                "tenting",
            ],
        )?;
        if !matches!(
            word(source, 3),
            Some("circle" | "oval" | "rect" | "roundrect" | "custom")
        ) || source.get("chamfer").is_some()
            || source.get("padstack").is_some()
        {
            return Err(format!("unsupported geometry on pad {}", pad.name));
        }
        let size = field(source, "size")?;
        if [1, 2]
            .iter()
            .any(|&i| size.length(i).is_none_or(|v| v.as_nm() <= 0))
        {
            return Err(format!("invalid size on pad {}", pad.name));
        }
        match word(source, 2) {
            Some("np_thru_hole") => {
                // A mechanical hole has no plated annulus on any layer.
                length(source, "drill")?;
            }
            Some("thru_hole") => {
                length(source, "drill")?;
                let layers = field(source, "layers")?
                    .items()
                    .iter()
                    .filter_map(Node::word)
                    .filter(|s| s.ends_with(".Cu"))
                    .collect::<BTreeSet<_>>();
                let outer_only =
                    board.stackup.copper_count() == 2 && layers == BTreeSet::from(["F&B.Cu"]);
                if !outer_only
                    && layers != BTreeSet::from(["*.Cu"])
                    && layers
                        != board
                            .stackup
                            .copper
                            .iter()
                            .map(|l| l.name.as_str())
                            .collect()
                {
                    return Err("expected through pad on all copper layers".into());
                }
            }
            Some("smd" | "connect") => {
                let layers = field(source, "layers")?
                    .items()
                    .iter()
                    .filter_map(Node::word)
                    .filter(|s| s.ends_with(".Cu"))
                    .collect::<Vec<_>>();
                if !matches!(layers.as_slice(), ["F.Cu"] | ["B.Cu"]) {
                    return Err("unsupported SMD layers".into());
                }
            }
            _ => return Err("unsupported pad type".into()),
        }
        if word(source, 3) == Some("custom") {
            // Only one solid, zero-width polygon plus an anchor. Reject
            // unknown primitives rather than silently simplifying the pad.
            let options = field(source, "options")?;
            if !matches!(
                options.get("clearance").and_then(|n| word(n, 1)),
                None | Some("outline")
            ) || !matches!(word(field(options, "anchor")?, 1), Some("circle" | "rect"))
            {
                return Err("unsupported custom pad options".into());
            }
            let primitives = field(source, "primitives")?;
            let poly = field(primitives, "gr_poly")?;
            if primitives.items().len() != 2
                || poly.get("width").and_then(|v| v.length(1)) != Some(Nm::ZERO)
                || word(field(poly, "fill")?, 1) != Some("yes")
            {
                return Err(format!("unsupported custom pad {}", pad.name));
            }
            let drawn = polygon(poly)?;
            if let copperweft_model::PadShape::Custom { outline } = &pad.shape {
                if drawn.signed_area_2x() != outline.signed_area_2x().abs() {
                    return Err("custom anchor extends beyond polygon".into());
                }
            } else {
                return Err("invalid custom pad".into());
            }
        }
        // KiCad stores the centre locally but the pad angle in board space.
        // Undo the bottom flip here, since Component::transform applies it.
        pad.rotation = angle(source)? - rotation;
        if bottom {
            pad.at.y = -pad.at.y;
            pad.rotation = -pad.rotation;
            pad.side = pad.side.flipped();
            if let Some(offset) = &mut pad.shape_offset {
                offset.y = -offset.y;
            }
            if let copperweft_model::PadShape::Custom { outline } = &mut pad.shape {
                *outline = outline
                    .transformed(Transform::placement(
                        Point::ORIGIN,
                        Angle::ZERO,
                        Mirror::AcrossX,
                    ))
                    .oriented_ccw();
            }
        }
        let id = net(source, nets)?;
        if pad.name.is_empty() && id.is_none() {
            continue;
        }
        if let Some(old) = pins.insert(pad.name.clone(), id) {
            if old != id {
                return Err(format!("conflicting nets for pad {}", pad.name));
            }
            continue;
        }
        if let Some(id) = id {
            if pad.name.is_empty() || !pad.kind.is_connectable() {
                return Err("net on unnamed or mechanical pad".into());
            }
            let target = board.netlist.get_mut(id).ok_or("missing net")?;
            if let Some(name) = source.get("net").and_then(|x| word(x, 2))
                && name != target.name
            {
                return Err(format!("net name mismatch on pad {}", pad.name));
            }
            target
                .pins
                .push(NetPin::new(PinRef::new(reference, &pad.name)));
        }
    }
    if bottom {
        let flip = Transform::placement(Point::ORIGIN, Angle::ZERO, Mirror::AcrossX);
        fp.courtyard = fp.courtyard.map(|c| c.transformed(flip));
        for c in &mut fp.silkscreen {
            *c = c.transformed(flip)
        }
    }
    // Never use an external library ID as a filename. Two instances of
    // the same footprint may have different local edits.
    fp.name = format!("kicad-{}", board.footprints.len() + 1);
    let mut part = Component::new(reference, board.add_footprint(fp), point(n, "at")?)
        .with_rotation(rotation)
        .with_value(property(n, "Value").unwrap_or_default());
    if bottom {
        part.side = Side::Bottom
    }
    part.dnp = n
        .get("attr")
        .is_some_and(|a| a.items().iter().any(|i| i.word() == Some("dnp")));
    part.provenance.locked = locked(n);
    board.add_component(part);
    Ok(())
}

// Filled polygons use doubled edges to connect holes to the outer
// contour. Resolve these bridges into explicit holes with non-zero union.
fn zone(n: &Node, stack: &Stackup, nets: &Nets) -> Result<Zone> {
    if n.get("keepout").is_some() || n.all("polygon").count() != 1 || n.get("layers").is_some() {
        return Err("unsupported keepout or complex zone".into());
    }
    let connect = field(n, "connect_pads")?;
    let mut zone = Zone::new(
        polygon(field(n, "polygon")?)?,
        vec![layer(n, stack)?],
        field(connect, "clearance")?
            .length(1)
            .ok_or("invalid clearance")?,
        length(n, "min_thickness")?,
    );
    let mut pieces = Vec::new();
    for fill in n.all("filled_polygon") {
        if layer(fill, stack)? != zone.layers[0] {
            return Err("zone fill on wrong layer".into());
        }
        pieces.push(copperweft_geom::Polygon::new(polygon(fill)?));
    }
    // An explicit empty fill avoids treating the entire outline as copper.
    let filled = copperweft_geom::union_all(&pieces);
    if !pieces.is_empty() && filled.is_empty() {
        return Err("invalid zone fill".into());
    }
    zone.filled = Some(filled);
    zone.net = net(n, nets)?;
    zone.pad_connection = match word(connect, 1) {
        Some("yes") => PadConnection::Solid,
        Some("no") => PadConnection::None,
        None => PadConnection::Thermal,
        _ => return Err("unsupported zone connection".into()),
    };
    if let Some(fill) = n.get("fill") {
        reject(fill, &["mode", "smoothing", "radius"])?;
        if let Some(mode) = fill.get("island_removal_mode") {
            zone.remove_islands = match word(mode, 1) {
                Some("0") => true,
                Some("1") => false,
                _ => return Err("unsupported zone island removal mode".into()),
            }
        }
        if fill.get("thermal_gap").is_some() {
            zone.thermal.gap = length(fill, "thermal_gap")?
        }
        if fill.get("thermal_bridge_width").is_some() {
            zone.thermal.spoke_width = length(fill, "thermal_bridge_width")?
        }
    }
    if let Some(p) = n.get("priority") {
        zone.priority = word(p, 1)
            .and_then(|v| v.parse().ok())
            .ok_or("invalid zone priority")?
    }
    zone.provenance.locked = locked(n);
    Ok(zone)
}

/// Read a KiCad PCB. Only the physical board is imported.
/// Drawing annotations, project rules and schematic are absent.
pub fn read_board(text: &str) -> Result<Board> {
    let root = super::sexpr::parse_document(text, true)?;
    if !root.is("kicad_pcb") {
        return Err("expected kicad_pcb".into());
    }
    if word(field(&root, "version")?, 1) != Some("20241229") {
        return Err("expected KiCad 9 board format 20241229".into());
    }
    let mut board = Board {
        outline: vec![outline(&root)?],
        stackup: stackup::read(&root)?,
        ..Board::new()
    };
    let mut nets = Nets::new();
    let mut names = BTreeSet::new();
    for entry in root.all("net") {
        let code = number(entry)?;
        let name = word(entry, 2).ok_or("missing net name")?;
        if code == 0 && name.is_empty() {
            continue;
        }
        if code == 0
            || name.is_empty()
            || !names.insert(name)
            || nets
                .insert(code, board.netlist.add(Net::new(name)))
                .is_some()
        {
            return Err(format!("invalid or duplicate net {code} {name}"));
        }
    }
    let mut references = BTreeSet::new();
    for n in root.items() {
        match word(n, 0) {
            Some("footprint") => {
                let reference = property(n, "Reference").ok_or("missing footprint reference")?;
                if !references.insert(reference.clone()) {
                    return Err(format!(
                        "duplicate reference {reference}; assign unique references in KiCad"
                    ));
                }
                component(&mut board, n, &nets, &reference)
                    .map_err(|e| format!("{reference}: {e}"))?;
            }
            Some("segment" | "arc") => {
                let points = if n.is("arc") {
                    let points = super::arc_points(n);
                    if points.len() < 2 {
                        return Err("invalid track arc".into());
                    }
                    points
                } else {
                    vec![point(n, "start")?, point(n, "end")?]
                };
                let mut track = Track::new(points, length(n, "width")?, layer(n, &board.stackup)?);
                track.net = net(n, &nets)?;
                track.provenance.locked = locked(n);
                board.add_track(track);
            }
            Some("via") => {
                reject(n, &["padstack", "tenting", "zone_layer_connections"])?;
                if removes_layers(n, board.stackup.copper_count() == 2) {
                    return Err("unsupported via layer removal".into());
                }
                let l = field(n, "layers")?;
                if l.items().len() != 3
                    || word(n, 1).is_some()
                    || word(l, 1) != Some("F.Cu")
                    || word(l, 2) != Some("B.Cu")
                {
                    return Err("expected a through via".into());
                }
                let mut via = Via::through(
                    point(n, "at")?,
                    length(n, "size")?,
                    length(n, "drill")?,
                    &board.stackup,
                );
                if via.drill >= via.diameter {
                    return Err("invalid via drill".into());
                }
                via.net = net(n, &nets)?;
                via.provenance.locked = locked(n);
                board.add_via(via);
            }
            Some("zone") => {
                let z = zone(n, &board.stackup, &nets)?;
                if let Some(name) = n.get("net_name").and_then(|v| word(v, 1))
                    && name
                        != z.net
                            .and_then(|id| board.netlist.get(id))
                            .map_or("", |v| v.name.as_str())
                {
                    return Err(format!("zone net name mismatch: {name}"));
                }
                // Teardrops are generated from tracks, not standalone copper.
                // Keeping these as imported zones would leave stale copper after edits.
                if !n.get("attr").is_some_and(|a| a.get("teardrop").is_some()) {
                    board.add_zone(z);
                }
            }
            Some("module" | "gr_curve" | "embedded_files") => {
                return Err(format!("unsupported board item {:?}", word(n, 0)));
            }
            _ => {}
        }
    }
    board
        .netlist
        .validate()
        .map_err(|e| format!("invalid netlist: {e:?}"))?;
    Ok(board)
}
