//! Link a flat KiCad sheet to the board netlist. Wires are derived by
//! Copperweft, so no second source of electrical connectivity is stored.
use super::{Node, point_of, property, read_symbol};
use copperweft_geom::Contour;
use copperweft_model::{Board, Placed, Schematic, Symbol, SymbolInstance};
use copperweft_units::Angle;
use std::collections::{BTreeMap, BTreeSet};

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
    if !root.is("kicad_sch") || !matches!(value(&root, "version"), Some("20250114" | "20260306")) {
        return Err("expected KiCad 9 (20250114) or 10 (20260306) schematic format".into());
    }
    if root.get("sheet").is_some() {
        return Err(
            "hierarchical schematic: select the PCB or project for board-only import".into(),
        );
    }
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
    let mut groups = BTreeMap::<String, Vec<_>>::new();
    for n in root.all("symbol") {
        let reference = property(n, "Reference").ok_or("missing symbol reference")?;
        if reference.starts_with('#') || value(n, "on_board") == Some("no") {
            continue;
        }
        if board.component_by_reference(&reference).is_none() {
            return Err(format!("no matching board component for {reference}"));
        }
        groups.entry(reference).or_default().push(n);
    }
    if groups.is_empty() {
        return Err("no board symbols in schematic".into());
    }
    let mut symbols = Vec::new();
    let mut sheet = Schematic::new();
    for (reference, parts) in groups {
        let first = parts[0];
        let id = value(first, "lib_name")
            .or_else(|| value(first, "lib_id"))
            .ok_or("missing lib_id")?;
        let lib = libs
            .get(id)
            .ok_or_else(|| format!("missing embedded symbol {id}"))?;
        let name = format!("kicad-{}-{}", reference, id);
        let mut placed = placement(first, &reference, &name)?;
        let mut symbol = Symbol::new(&name);
        let mut units = BTreeSet::new();
        for n in &parts {
            if value(n, "lib_name").or_else(|| value(n, "lib_id")) != Some(id) {
                return Err(format!("conflicting symbol definitions for {reference}"));
            }
            let unit = value(n, "unit")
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
            let part = unit_symbol(lib, unit, style)?;
            if parts.len() == 1 {
                symbol = part;
            } else {
                let mut pose = placement(n, &reference, &name)?;
                pose.at.x -= placed.at.x;
                pose.at.y -= placed.at.y;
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
