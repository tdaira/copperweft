//! Import the physical design independently of the schematic and rules.
use std::collections::{BTreeMap, BTreeSet};

use copperweft_geom::{Aabb, Contour, Mirror, Point, Transform};
use copperweft_model::{
    Board, Component, CopperLayer, Net, NetId, NetPin, PadConnection, PinRef, Side, Stackup, Track,
    Via, Zone,
};
use copperweft_units::{Angle, Nm};

use super::{Node, footprint_from_node, parse, point_of, property};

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

fn locked(n: &Node) -> bool {
    n.get("locked").is_some_and(|l| word(l, 1) != Some("no"))
        || n.items().iter().any(|v| v.word() == Some("locked"))
}

fn layer(n: &Node, stack: &Stackup) -> Result<CopperLayer> {
    match word(field(n, "layer")?, 1) {
        Some("F.Cu") => Ok(stack.top()),
        Some("B.Cu") => Ok(stack.bottom()),
        l => Err(format!("unsupported copper layer {l:?}")),
    }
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
    let points = field(n, "pts")?
        .all("xy")
        .map(|xy| {
            Ok(Point::new(
                xy.length(1).ok_or("invalid x")?,
                -xy.length(2).ok_or("invalid y")?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let c = Contour::new(points);
    if !c.is_valid() || c.signed_area_2x() == 0 {
        return Err("degenerate polygon".into());
    }
    Ok(c)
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
        if !item.is("gr_text")
            && l.ends_with(".Cu")
            && word(item, 0).is_some_and(|s| s.starts_with("gr_"))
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
    Ok(closed.remove(0))
}

fn component(board: &mut Board, n: &Node, nets: &Nets, reference: &str) -> Result<()> {
    let bottom = layer(n, &board.stackup)? == board.stackup.bottom();
    let rotation = angle(n)?;
    for item in n.items() {
        if item.is("zone")
            || item
                .get("layer")
                .and_then(|l| word(l, 1))
                .is_some_and(|l| l == "Edge.Cuts" || l.ends_with(".Cu"))
        {
            return Err("footprint contains a zone, board edge or copper graphic".into());
        }
    }
    let read = footprint_from_node(n);
    if let Some(problem) = read.unsupported.first() {
        return Err(problem.to_string());
    }
    let mut fp = read.footprint;
    if fp.pads.len() != n.all("pad").count() {
        return Err("unreadable pad".into());
    }
    let mut pins = BTreeMap::new();
    for (source, pad) in n.all("pad").zip(&mut fp.pads) {
        if !matches!(
            word(source, 3),
            Some("circle" | "oval" | "rect" | "roundrect")
        ) || source
            .get("drill")
            .is_some_and(|d| d.get("offset").is_some())
            || source.get("chamfer").is_some()
            || source.get("padstack").is_some()
        {
            return Err(format!("unsupported geometry on pad {}", pad.name));
        }
        match word(source, 2) {
            Some("thru_hole" | "np_thru_hole") => {
                length(source, "drill")?;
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
        // KiCad stores the centre locally but the pad angle in board space.
        // Undo the bottom flip here, since Component::transform applies it.
        pad.rotation = angle(source)? - rotation;
        if bottom {
            pad.at.y = -pad.at.y;
            pad.rotation = -pad.rotation;
            pad.side = pad.side.flipped();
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

// Preserve the editable boundary, never treat KiCad's cached fill as
// verified Copperweft copper. The caller must tell the user to refill.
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
    zone.net = net(n, nets)?;
    zone.pad_connection = match word(connect, 1) {
        Some("yes") => PadConnection::Solid,
        Some("no") => PadConnection::None,
        None => PadConnection::Thermal,
        _ => return Err("unsupported zone connection".into()),
    };
    if let Some(fill) = n.get("fill") {
        if fill.get("mode").is_some() {
            return Err("unsupported zone fill mode".into());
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

/// Read a two-layer KiCad PCB. Only the physical board is imported.
/// Zone fills, drawing annotations, project rules and schematic are absent.
pub fn read_board(text: &str) -> Result<Board> {
    let root = parse(text)?;
    if !root.is("kicad_pcb") {
        return Err("expected kicad_pcb".into());
    }
    let layers = field(&root, "layers")?
        .items()
        .iter()
        .filter_map(|l| word(l, 1))
        .filter(|l| l.ends_with(".Cu"))
        .collect::<Vec<_>>();
    if layers != ["F.Cu", "B.Cu"] {
        return Err("expected two copper layers".into());
    }
    let mut board = Board {
        outline: vec![outline(&root)?],
        stackup: Stackup::standard(2),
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
                    return Err(format!("duplicate reference {reference}"));
                }
                component(&mut board, n, &nets, &reference)
                    .map_err(|e| format!("{reference}: {e}"))?;
            }
            Some("segment") => {
                let mut track = Track::segment(
                    point(n, "start")?,
                    point(n, "end")?,
                    length(n, "width")?,
                    layer(n, &board.stackup)?,
                );
                track.net = net(n, &nets)?;
                track.provenance.locked = locked(n);
                board.add_track(track);
            }
            Some("via") => {
                let l = field(n, "layers")?;
                if word(n, 1).is_some() || word(l, 1) != Some("F.Cu") || word(l, 2) != Some("B.Cu")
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
                board.add_zone(zone(n, &board.stackup, &nets)?);
            }
            Some("arc" | "module" | "gr_curve" | "embedded_files") => {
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
