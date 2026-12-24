//! Link KiCad sheets to the board netlist. Wires are derived by
//! Copperweft, so no second source of electrical connectivity is stored.
use super::{Node, point_of, property, read_symbol};
use copperweft_geom::{Contour, Point};
use copperweft_model::{Board, Placed, Schematic, Symbol, SymbolInstance};
use copperweft_units::{Angle, Nm};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn value<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    node.get(key)?.items().get(1)?.word()
}

fn placement(n: &Node, reference: &str, id: &str) -> Result<SymbolInstance, String> {
    let at = point_of(n, "at").ok_or("missing symbol position")?;
    let mut placed = SymbolInstance::new(reference, id, at).placed_by(Placed::Human);
    let angle = n
        .get("at")
        .and_then(|a| a.items().get(3))
        .and_then(Node::word)
        .unwrap_or("0");
    let angle = Angle::parse_deg(angle).map_err(|_| "invalid symbol angle")?;
    if !angle.is_orthogonal() {
        return Err("non-orthogonal schematic symbol".into());
    }
    // KiCad mirrors the rotated drawing. Copperweft mirrors first.
    placed.mirrored = n.get("mirror").is_some();
    placed.rotation = match value(n, "mirror") {
        None if !placed.mirrored => angle,
        Some("y") => -angle,
        Some("x") => Angle::DEG_180 - angle,
        _ => return Err("unknown schematic mirror".into()),
    }
    .normalized();
    Ok(placed)
}

fn unit_symbol(lib: &Node, unit: u32, style: u32) -> Result<Symbol, String> {
    let mut children = Vec::new();
    for child in lib.items() {
        if child.is("symbol") {
            let mut suffix = child
                .items()
                .get(1)
                .and_then(Node::word)
                .ok_or("missing symbol name")?
                .rsplit('_');
            let mut number = || {
                suffix
                    .next()
                    .and_then(|s| s.parse::<u32>().ok())
                    .ok_or("invalid unit suffix")
            };
            let draw = number()?;
            let part = number()?;
            if (draw != 0 && draw != style) || (part != 0 && part != unit) {
                continue;
            }
        }
        children.push(child.clone());
    }
    let selected = Node::List(children);
    let symbol = read_symbol(&selected);
    if symbol.pins.len()
        != selected
            .all("symbol")
            .map(|s| s.all("pin").count())
            .sum::<usize>()
    {
        return Err("unreadable symbol pin".into());
    }
    if symbol
        .pins
        .iter()
        .any(|p| p.number.starts_with('[') && p.number.ends_with(']'))
    {
        return Err("unsupported stacked schematic pin range".into());
    }
    Ok(symbol)
}

// One Copperweft placement per reference. For a multi-unit part store
// each gate relative to the first gate's origin, retaining its sheet pose.
fn append_gate(symbol: &mut Symbol, mut part: Symbol, pose: &SymbolInstance) {
    for mut pin in std::mem::take(&mut part.pins) {
        pin.at = pose.transform(pin.at);
        pin.rotation = (pose.rotation
            + if pose.mirrored {
                Angle::DEG_180 - pin.rotation
            } else {
                pin.rotation
            })
        .normalized();
        if symbol.pin(&pin.number).is_none() {
            symbol.pins.push(pin);
        }
    }
    for (i, c) in part.graphics.iter().enumerate() {
        symbol.graphics.push(Contour::new(
            c.points()
                .iter()
                .map(|p| pose.transform(*p))
                .collect::<Vec<_>>(),
        ));
        symbol.styles.push(part.style(i));
    }
    for mut text in part.texts {
        text.at = pose.transform(text.at);
        symbol.texts.push(text);
    }
}

/// Import symbol definitions and placements for a matching physical board.
pub fn read_linked_sheet(text: &str, board: &Board) -> Result<(Vec<Symbol>, Schematic), String> {
    let root = super::sexpr::parse_document(text, true)?;
    if root.get("sheet").is_some() {
        return Err("hierarchical schematic needs a project path".into());
    }
    link(&[(root, String::new(), String::new())], board)
}

/// Load each occurrence of a child sheet with its full instance path.
/// Only project-local schematic files can be referenced from an imported file.
pub fn read_hierarchy(
    path: &Path,
    root: Node,
    board: &Board,
) -> Result<(Vec<Symbol>, Schematic), String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let base = path.parent().ok_or("missing project directory")?;
    let id = format!(
        "/{}",
        value(&root, "uuid").ok_or("missing root sheet UUID")?
    );
    let title = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut sheets = vec![(root, id, title)];
    let mut paths = vec![path.clone()];
    let mut total = 0;
    let mut index = 0;
    while index < sheets.len() {
        let (parent, id, title) = &sheets[index];
        let mut children = Vec::new();
        for child in parent.all("sheet") {
            if value(child, "on_board") == Some("no") {
                continue;
            }
            let file = property(child, "Sheetfile").ok_or("missing Sheetfile")?;
            let full = paths[index]
                .parent()
                .ok_or("missing sheet directory")?
                .join(&file)
                .canonicalize()
                .map_err(|e| format!("{file}: {e}"))?;
            if !full.starts_with(base)
                || full.extension().is_none_or(|e| e != "kicad_sch")
                || !full.is_file()
            {
                return Err(format!("invalid project sheet {file}"));
            }
            let instance = format!("{id}/{}", value(child, "uuid").ok_or("missing child UUID")?);
            if sheets.len() + children.len() >= 256
                || instance.matches('/').count() > 32
                || paths.iter().zip(&sheets).any(|(p, (_, ancestor, _))| {
                    p == &full && (ancestor == id || id.starts_with(&format!("{ancestor}/")))
                })
            {
                return Err(format!("cyclic or excessive hierarchy at {file}"));
            }
            total += full.metadata().map_err(|e| e.to_string())?.len();
            if total > 64 * 1024 * 1024 {
                return Err("schematic hierarchy exceeds 64 MiB".into());
            }
            let text = std::fs::read_to_string(&full).map_err(|e| e.to_string())?;
            let label = property(child, "Sheetname")
                .unwrap_or_else(|| format!("{} ({})", file, children.len() + 1));
            children.push((
                super::sexpr::parse_document(&text, true)?,
                instance,
                format!("{title}/{label}"),
            ));
            paths.push(full);
        }
        sheets.extend(children);
        index += 1;
    }
    link(&sheets, board)
}

struct Gate<'a> {
    node: &'a Node,
    lib: &'a Node,
    instance: Option<&'a Node>,
    offset: Point,
    block: &'a str,
}

fn link(
    sheets: &[(Node, String, String)],
    board: &Board,
) -> Result<(Vec<Symbol>, Schematic), String> {
    let mut groups = BTreeMap::<String, Vec<Gate>>::new();
    let columns = (sheets.len() - 1).isqrt() + 1;
    let mut bounds = copperweft_geom::Aabb::EMPTY;
    for (root, _, _) in sheets {
        if !root.is("kicad_sch") || !matches!(value(root, "version"), Some("20250114" | "20260306"))
        {
            return Err("expected KiCad 9 (20250114) or 10 (20260306) schematic format".into());
        }
        for at in root.all("symbol").filter_map(|s| point_of(s, "at")) {
            bounds = bounds.extended(at);
        }
    }
    for (index, (root, path, block)) in sheets.iter().enumerate() {
        let offset = Point::new(
            (bounds.width() + Nm::new(35_000_000)) * i64::try_from(index % columns).unwrap(),
            -(bounds.height() + Nm::new(35_000_000)) * i64::try_from(index / columns).unwrap(),
        );
        let mut libs = BTreeMap::new();
        for lib in root
            .get("lib_symbols")
            .ok_or("missing embedded symbols")?
            .all("symbol")
        {
            let id = lib
                .items()
                .get(1)
                .and_then(Node::word)
                .ok_or("missing library id")?;
            if libs.insert(id, lib).is_some() {
                return Err(format!("duplicate symbol definition {id}"));
            }
        }

        for n in root.all("symbol") {
            let mut paths = n
                .all("instances")
                .flat_map(|i| i.all("project"))
                .flat_map(|p| p.all("path"))
                .filter(|p| p.items().get(1).and_then(Node::word) == Some(path.as_str()));
            let instance = paths.next();
            if paths.next().is_some() {
                return Err(format!("ambiguous schematic instance {path}"));
            }
            let reference = instance
                .and_then(|p| value(p, "reference"))
                .map(str::to_owned)
                .or_else(|| property(n, "Reference"))
                .ok_or("missing symbol reference")?;
            if reference.starts_with('#') || value(n, "on_board") == Some("no") {
                continue;
            }
            if board.component_by_reference(&reference).is_none() {
                return Err(format!("no matching board component for {reference}"));
            }
            if index > 0 && instance.is_none() {
                return Err(format!("missing instance path {path} for {reference}"));
            }
            let id = value(n, "lib_name")
                .or_else(|| value(n, "lib_id"))
                .ok_or("missing lib_id")?;
            let lib = *libs
                .get(id)
                .ok_or_else(|| format!("missing embedded symbol {id}"))?;
            groups.entry(reference).or_default().push(Gate {
                node: n,
                lib,
                instance,
                offset,
                block,
            });
        }
    }
    if groups.is_empty() {
        return Err("no board symbols in schematic".into());
    }
    let mut symbols = Vec::new();
    let mut sheet = Schematic::new();
    for (reference, parts) in groups {
        let first = parts[0].node;
        let id = value(first, "lib_name")
            .or_else(|| value(first, "lib_id"))
            .ok_or("missing lib_id")?;
        let name = format!("kicad-{}-{}", reference, id);
        let mut placed = placement(first, &reference, &name)?;
        if sheets.len() > 1 && parts.iter().all(|p| p.block == parts[0].block) {
            placed.block = Some(parts[0].block.into());
        }
        placed.at.x += parts[0].offset.x;
        placed.at.y += parts[0].offset.y;
        let mut symbol = Symbol::new(&name);
        let mut units = BTreeSet::new();
        for gate in &parts {
            let n = gate.node;
            if value(n, "lib_name").or_else(|| value(n, "lib_id")) != Some(id) {
                return Err(format!("conflicting symbol definitions for {reference}"));
            }
            let unit = gate
                .instance
                .and_then(|p| value(p, "unit"))
                .or_else(|| value(n, "unit"))
                .unwrap_or("1")
                .parse::<u32>()
                .map_err(|_| "invalid unit")?;
            if unit == 0 || !units.insert(unit) {
                return Err(format!("duplicate or invalid unit of {reference}"));
            }
            let style = value(n, "body_style")
                .or_else(|| value(n, "convert"))
                .unwrap_or("1")
                .parse::<u32>()
                .map_err(|_| "invalid symbol style")?;
            let part = unit_symbol(gate.lib, unit, style)?;
            if parts.len() == 1 {
                symbol = part;
            } else {
                let mut pose = placement(n, &reference, &name)?;
                pose.at.x += gate.offset.x - placed.at.x;
                pose.at.y += gate.offset.y - placed.at.y;
                placed.rotation = Angle::ZERO;
                placed.mirrored = false;
                symbol.reference_prefix.clone_from(&part.reference_prefix);
                symbol.hide_pin_names = part.hide_pin_names;
                symbol.hide_pin_numbers = part.hide_pin_numbers;
                append_gate(&mut symbol, part, &pose);
            }
        }
        symbol.name = name;
        symbol.value = property(first, "Value");
        for pin in board
            .netlist
            .nets()
            .flat_map(|n| &n.pins)
            .filter(|p| p.pin.reference == reference)
        {
            if symbol.pin(&pin.pin.pad).is_none() {
                return Err(format!("missing schematic pin {reference}.{}", pin.pin.pad));
            }
        }
        symbols.push(symbol);
        sheet.symbols.push(placed);
    }
    symbols.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((symbols, sheet))
}
