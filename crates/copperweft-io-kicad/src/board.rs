//! Import the physical design independently of the schematic and rules.
use std::collections::{BTreeMap, BTreeSet};

use copperweft_geom::{Aabb, Contour, Mirror, Point, Transform};
use copperweft_model::{
    Board, Component, CopperLayer, Net, NetId, NetPin, Netlist, PadConnection, PinRef, Side,
    Stackup, Track, Via, Zone,
};
use copperweft_units::{Angle, Nm};

use super::{Node, footprint_from_node, point_of, property};

mod stackup;

type Result<T> = std::result::Result<T, String>;

enum Nets {
    Codes(BTreeMap<u32, NetId>),
    Names(BTreeMap<String, NetId>),
}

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
    named_layer(name, stack)
}

fn named_layer(name: &str, stack: &Stackup) -> Result<CopperLayer> {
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

impl Nets {
    fn resolve(&mut self, n: &Node, list: &mut Netlist) -> Result<Option<NetId>> {
        let mut entries = n.all("net");
        let Some(entry) = entries.next() else {
            return Ok(None);
        };
        if entries.next().is_some() {
            return Err("duplicate net reference".into());
        }
        match self {
            Self::Codes(codes) => match number(entry)? {
                0 => Ok(None),
                id => codes
                    .get(&id)
                    .copied()
                    .map(Some)
                    .ok_or_else(|| format!("unknown net {id}")),
            },
            // KiCad 10 has no net table. Intern names on first use, including
            // nets that only appear on tracks, vias or zones.
            Self::Names(names) => {
                let [_, Node::Text(name)] = entry.items() else {
                    return Err("expected a quoted KiCad 10 net name".into());
                };
                if name.is_empty() {
                    return Ok(None);
                }
                if let Some(&id) = names.get(name) {
                    return Ok(Some(id));
                }
                let id = list.add(Net::new(name));
                names.insert(name.clone(), id);
                Ok(Some(id))
            }
        }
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

/// Board graphics whose omission would change fabricated geometry.
pub fn rejected_graphic_layer(item: &Node) -> Option<&str> {
    let layer = item.get("layer").and_then(|l| word(l, 1))?;
    let copper_graphic = !item.is("gr_text")
        && layer.ends_with(".Cu")
        && word(item, 0).is_some_and(|s| {
            s.starts_with("gr_") || matches!(s, "dimension" | "target" | "barcode")
        });
    (layer.ends_with(".Mask") || layer.ends_with(".Paste") || copper_graphic).then_some(layer)
}

// Lines can be in any order and run in either direction. Do not invent a
// closing edge or silently turn a second, separate board into a cutout.
fn outline(root: &Node) -> Result<Vec<Contour>> {
    let mut lines = Vec::new();
    let mut closed = Vec::new();
    for item in root.items() {
        let Some(l) = item.get("layer").and_then(|l| word(l, 1)) else {
            continue;
        };
        if l != "Edge.Cuts" {
            continue;
        }
        match word(item, 0) {
            Some("gr_circle") => {
                let center = point(item, "center")?;
                let radius = center.distance(point(item, "end")?);
                if radius <= Nm::ZERO {
                    return Err("invalid circle".into());
                }
                closed.push(copperweft_model::circle_contour(
                    center,
                    radius,
                    Nm::new(1000),
                ));
            }
            Some("gr_rect") => {
                if item.all("radius").any(|r| r.length(1) != Some(Nm::ZERO)) {
                    return Err("unsupported rounded Edge.Cuts rectangle".into());
                }
                closed.push(Contour::from_aabb(Aabb::from_corners(
                    point(item, "start")?,
                    point(item, "end")?,
                )));
            }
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
    while let Some((start, mut end)) = lines.pop() {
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
    closed.sort_by_key(|c| std::cmp::Reverse(c.signed_area_2x().abs()));
    validate_loops(&closed)?;
    Ok(closed
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            if i == 0 {
                c.oriented_ccw()
            } else {
                c.oriented_ccw().reversed()
            }
        })
        .collect())
}

// One outer loop followed by strictly contained, disjoint holes.
// Reject separate boards, touching edges and islands inside a hole.
fn validate_loops(loops: &[Contour]) -> Result<()> {
    use copperweft_geom::Containment;
    if loops.is_empty() {
        return Err("missing outline".into());
    }
    for (index, boundary) in loops.iter().enumerate() {
        if !boundary.is_valid() || boundary.signed_area_2x() == 0 {
            return Err("degenerate outline".into());
        }
        for (j, other) in loops[..index].iter().enumerate() {
            let expected = if j == 0 {
                Containment::Inside
            } else {
                Containment::Outside
            };
            if other.contains_point(boundary.points()[0]) != expected
                || (j != 0 && boundary.contains_point(other.points()[0]) != Containment::Outside)
                || boundary
                    .edges()
                    .any(|e| other.edges().any(|o| o.intersects(e)))
            {
                return Err("disjoint outline or overlapping cutouts".into());
            }
        }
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
    }
    Ok(())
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

// KiCad 10 writes disabled protection settings even on ordinary vias.
fn check_hole_settings(n: &Node) -> Result<()> {
    reject(
        n,
        &[
            "backdrill",
            "tertiary_drill",
            "front_post_machining",
            "back_post_machining",
        ],
    )?;
    for key in ["covering", "plugging", "filling", "capping"] {
        for setting in n.all(key) {
            let disabled = |node: &Node| matches!(word(node, 1), Some("no" | "none"));
            let sides = &setting.items()[1..];
            let sides_disabled = !sides.is_empty()
                && sides
                    .iter()
                    .all(|side| (side.is("front") || side.is("back")) && disabled(side));
            if !disabled(setting) && !sides_disabled {
                return Err(format!(
                    "unsupported {} setting {key}",
                    word(n, 0).unwrap_or("item")
                ));
            }
        }
    }
    Ok(())
}

fn component(board: &mut Board, n: &Node, nets: &mut Nets, reference: &str) -> Result<()> {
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
        check_hole_settings(source)?;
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
                if pad.kind.drill().is_none_or(|d| d <= Nm::ZERO) {
                    return Err("invalid drill".into());
                }
            }
            Some("thru_hole") => {
                if pad.kind.drill().is_none_or(|d| d <= Nm::ZERO) {
                    return Err("invalid drill".into());
                }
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
        let id = nets.resolve(source, &mut board.netlist)?;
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

fn zone_layers(n: &Node, stack: &Stackup) -> Result<Vec<CopperLayer>> {
    let Some(list) = n.get("layers") else {
        return Ok(vec![layer(n, stack)?]);
    };
    if n.get("layer").is_some() {
        return Err("ambiguous zone layer".into());
    }
    let mut layers = BTreeSet::new();
    for entry in &list.items()[1..] {
        match entry.word().ok_or("invalid zone layer")? {
            "*.Cu" => layers.extend(stack.copper_layers()),
            "F&B.Cu" => layers.extend([stack.top(), stack.bottom()]),
            name => {
                layers.insert(named_layer(name, stack)?);
            }
        }
    }
    if layers.is_empty() {
        return Err("empty zone layer list".into());
    }
    Ok(layers.into_iter().collect())
}

fn keepout(n: &Node, stack: &Stackup) -> Result<copperweft_model::Keepout> {
    use copperweft_model::{Keepout, KeepoutRules, KeepoutScope};
    let spec = field(n, "keepout")?;
    let forbidden = |key| match word(field(spec, key)?, 1) {
        Some("allowed") => Ok(false),
        Some("not_allowed") => Ok(true),
        _ => Err(format!("invalid keepout {key}")),
    };
    let rules = KeepoutRules {
        no_track: forbidden("tracks")?,
        no_via: forbidden("vias")?,
        no_zone: forbidden("copperpour")?,
        no_pad: forbidden("pads")?,
        no_component: forbidden("footprints")?,
        no_copper: false,
    };
    if n.all("polygon").count() != 1 || n.get("filled_polygon").is_some() {
        return Err("unsupported keepout geometry".into());
    }
    let area = polygon(field(n, "polygon")?)?;
    validate_loops(std::slice::from_ref(&area))?;
    let mut k = Keepout::new(
        area,
        KeepoutScope::Layers {
            layers: zone_layers(n, stack)?,
        },
        rules,
    );
    k.name = n.get("name").and_then(|v| word(v, 1)).map(str::to_owned);
    k.provenance.locked = locked(n);
    Ok(k)
}

// Split multilayer zones so each layer keeps its own cached copper.
fn zones(n: &Node, stack: &Stackup, net: Option<NetId>) -> Result<Vec<Zone>> {
    let layers = zone_layers(n, stack)?;
    let mut by_layer = BTreeMap::<_, Vec<_>>::new();
    for fill in n.all("filled_polygon") {
        let l = layer(fill, stack)?;
        if !layers.contains(&l) {
            return Err("zone fill on wrong layer".into());
        }
        by_layer
            .entry(l)
            .or_default()
            .push(copperweft_geom::Polygon::new(polygon(fill)?));
    }
    let mut loops = n.all("polygon").map(polygon).collect::<Result<Vec<_>>>()?;
    validate_loops(&loops)?;
    let connect = field(n, "connect_pads")?;
    let mut zone = Zone::new(
        loops.remove(0),
        vec![],
        field(connect, "clearance")?
            .length(1)
            .ok_or("invalid clearance")?,
        length(n, "min_thickness")?,
    );
    zone.holes = loops;
    zone.net = net;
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
    layers
        .into_iter()
        .map(|l| {
            let mut z = zone.clone();
            z.layers.push(l);
            let pieces = by_layer.remove(&l).unwrap_or_default();
            let filled = copperweft_geom::union_all(&pieces);
            if !pieces.is_empty() && filled.is_empty() {
                return Err("invalid zone fill".into());
            }
            z.filled = Some(filled);
            Ok(z)
        })
        .collect()
}

/// Read a KiCad PCB. Only the physical board is imported.
/// Drawing annotations, project rules and schematic are absent.
pub fn read_board(text: &str) -> Result<Board> {
    let root = super::sexpr::parse_document(text, true)?;
    inspect_board(&root).map_err(|errors| {
        errors
            .into_iter()
            .map(|(at, why)| format!("{at}: {why}"))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// Run the actual converter across independent items. Never expose the
/// partially constructed board if any item failed.
pub fn inspect_board(root: &Node) -> std::result::Result<Board, Vec<(String, String)>> {
    let mut nets = match (
        root.is("kicad_pcb"),
        root.get("version").and_then(|n| word(n, 1)),
    ) {
        (true, Some("20241229")) => Nets::Codes(BTreeMap::new()),
        (true, Some("20260206")) => Nets::Names(BTreeMap::new()),
        _ => {
            return Err(vec![(
                "version".into(),
                "expected KiCad 9 (20241229) or 10 (20260206) board format".into(),
            )]);
        }
    };
    let mut problems = Vec::new();
    let mut board = Board::new();
    match outline(root) {
        Ok(c) => board.outline = c,
        Err(e) => problems.push(("Edge.Cuts".into(), e)),
    }
    if let Some(setup) = root.get("setup")
        && let Err(e) = check_hole_settings(setup)
    {
        problems.push(("setup".into(), e));
    }
    let before_dependencies = problems.len();
    match stackup::read(root) {
        Ok(stack) => board.stackup = stack,
        Err(e) => problems.push(("stackup".into(), e)),
    }
    let mut names = BTreeSet::new();
    for (i, entry) in root.all("net").enumerate() {
        if let Err(e) = (|| -> Result<()> {
            let Nets::Codes(codes) = &mut nets else {
                return Err("unexpected net table in KiCad 10 board".into());
            };
            let code = number(entry)?;
            let name = word(entry, 2).ok_or("missing net name")?;
            if code == 0 && name.is_empty() {
                return Ok(());
            }
            if code == 0
                || name.is_empty()
                || !names.insert(name)
                || codes
                    .insert(code, board.netlist.add(Net::new(name)))
                    .is_some()
            {
                return Err(format!("invalid or duplicate net {code} {name}"));
            }
            Ok(())
        })() {
            problems.push((format!("net #{}", i + 1), e));
        }
    }
    // Layer and net lookups are meaningless if either table failed to load.
    let tables_ready = problems.len() == before_dependencies;
    let mut references = BTreeSet::new();
    for (i, n) in root.items().iter().enumerate() {
        if let Some(layer) = rejected_graphic_layer(n) {
            problems.push((
                format!("{} #{} {layer}", word(n, 0).unwrap_or("item"), i + 1),
                format!("unsupported graphic on {layer}"),
            ));
            continue;
        }
        if n.is("via") && word(n, 1) == Some("micro") {
            problems.push((format!("via #{}", i + 1), "unsupported microvia".into()));
            continue;
        }
        // Report independent unsupported features together, even on the same footprint.
        if n.is("footprint") {
            let before = problems.len();
            let reference = property(n, "Reference").unwrap_or_else(|| format!("#{}", i + 1));
            for item in n.items() {
                if item.is("pad") && item.get("padstack").is_some() {
                    problems.push((
                        format!("{reference} pad {}", word(item, 1).unwrap_or("?")),
                        "unsupported padstack".into(),
                    ));
                }
                if item.get("layer").and_then(|l| word(l, 1)) == Some("Edge.Cuts") {
                    problems.push((reference.clone(), "unsupported footprint Edge.Cuts".into()));
                }
            }
            if problems.len() != before {
                continue;
            }
        }
        if !tables_ready
            && matches!(
                word(n, 0),
                Some("segment" | "arc" | "footprint" | "via" | "zone")
            )
        {
            continue;
        }
        if let Err(e) = read_item(n, &mut board, &mut nets, &mut references) {
            let at = property(n, "Reference")
                .or_else(|| n.get("at").map(|v| v.to_string()))
                .unwrap_or_else(|| format!("#{}", i + 1));
            problems.push((format!("{} {at}", word(n, 0).unwrap_or("item")), e));
        }
    }
    if let Err(e) = board.netlist.validate() {
        problems.push(("netlist".into(), format!("invalid netlist: {e:?}")));
    }
    if problems.is_empty() {
        Ok(board)
    } else {
        Err(problems)
    }
}

fn read_item(
    n: &Node,
    board: &mut Board,
    nets: &mut Nets,
    references: &mut BTreeSet<String>,
) -> Result<()> {
    match word(n, 0) {
        Some("footprint") => {
            let reference = property(n, "Reference").ok_or("missing footprint reference")?;
            if !references.insert(reference.clone()) {
                return Err(format!(
                    "duplicate reference {reference}; assign unique references in KiCad"
                ));
            }
            component(board, n, nets, &reference)?;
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
            track.net = nets.resolve(n, &mut board.netlist)?;
            track.provenance.locked = locked(n);
            board.add_track(track);
        }
        Some("via") => {
            check_hole_settings(n)?;
            reject(n, &["padstack", "tenting", "zone_layer_connections"])?;
            if removes_layers(n, board.stackup.copper_count() == 2) {
                return Err("unsupported via layer removal".into());
            }
            let l = field(n, "layers")?;
            if l.items().len() != 3 {
                return Err("expected two via endpoints".into());
            }
            let stack = &board.stackup;
            let from = named_layer(word(l, 1).ok_or("via start")?, stack)?;
            let to = named_layer(word(l, 2).ok_or("via end")?, stack)?;
            let through = from == stack.top() && to == stack.bottom();
            let valid_span = match word(n, 1) {
                None => through,
                Some("blind") => !through,
                Some("buried") => from != stack.top() && to != stack.bottom(),
                _ => false,
            };
            if from >= to || !valid_span {
                return Err("invalid or unsupported via span".into());
            }
            let mut via = Via::new(
                point(n, "at")?,
                length(n, "size")?,
                length(n, "drill")?,
                from,
                to,
            );
            if via.drill >= via.diameter {
                return Err("invalid via drill".into());
            }
            via.net = nets.resolve(n, &mut board.netlist)?;
            via.provenance.locked = locked(n);
            board.add_via(via);
        }
        Some("zone") => {
            if n.get("keepout").is_some() {
                board.keepouts.insert(keepout(n, &board.stackup)?);
                return Ok(());
            }
            // Generated teardrops can contain degenerate geometry. They
            // are deliberately omitted, so never interpret them as zones.
            if n.get("attr").is_some_and(|a| a.get("teardrop").is_some()) {
                return Ok(());
            }
            let net = nets.resolve(n, &mut board.netlist)?;
            for z in zones(n, &board.stackup, net)? {
                if let Some(name) = n.get("net_name").and_then(|v| word(v, 1))
                    && name
                        != z.net
                            .and_then(|id| board.netlist.get(id))
                            .map_or("", |v| v.name.as_str())
                {
                    return Err(format!("zone net name mismatch: {name}"));
                }
                board.add_zone(z);
            }
        }
        Some("module" | "gr_curve" | "embedded_files") => {
            return Err(format!("unsupported board item {:?}", word(n, 0)));
        }
        _ => {}
    }
    Ok(())
}
