//! File selection and persistence shared by the window and CLI.
use copperweft_i18n::tr;
use copperweft_project::{self as project, Project};
use serde_json::{Value, json};
use std::path::Path;

fn warning() -> String {
    tr!("Select .kicad_sch to link a flat sheet to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.").to_string()
}

fn literal(pattern: &str) -> bool {
    !pattern.is_empty()
        && !pattern.contains([
            '*', '?', '[', ']', '(', ')', '{', '}', '.', '+', '^', '$', '|', '\\',
        ])
}

// Only explicit net names are unambiguous across KiCad and Copperweft.
// Refuse compound patterns rather than treating them as literal net names.
fn settings(
    input: &Path,
    board: &mut copperweft_model::Board,
) -> Result<project::Settings, String> {
    use copperweft_rules::{DEFAULT_CLASS, NetClass, NetClasses};
    let mut settings = project::Settings::default();
    if input.extension().and_then(|v| v.to_str()) != Some("kicad_pro") {
        return Ok(settings);
    }
    let bytes = std::fs::read(input).map_err(|e| e.to_string())?;
    let document: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("invalid project JSON: {e}"))?;
    // Class dimensions select routing defaults. Explicit board minima take
    // precedence in DRC, just as hand-written Copperweft rules do.
    let mut minimum_clearance = copperweft_units::Nm::ZERO;
    if let Some(rules) = document.pointer("/board/design_settings/rules") {
        use copperweft_rules::{Bounds, Constraint, Rule, StoredRule};
        // Retain the manufacturer's floors even if the design is more permissive.
        let fab = &mut settings.rules.fab;
        let mut tightened = false;
        for (key, limit) in [
            ("min_copper_edge_clearance", &mut fab.min_edge_clearance),
            ("min_hole_to_hole", &mut fab.min_hole_to_hole),
            ("min_through_hole_diameter", &mut fab.min_drill),
            ("min_via_annular_width", &mut fab.min_annular_ring),
        ] {
            let Some(raw) = rules.get(key) else {
                continue;
            };
            let v = copperweft_units::mm(&raw.to_string()).map_err(|_| format!("invalid {key}"))?;
            if v < copperweft_units::Nm::ZERO {
                return Err(format!("negative {key}"));
            }
            if v > *limit {
                *limit = v;
                tightened = true;
            }
        }
        if tightened {
            fab.name.push_str(" + KiCad");
            fab.jlc_density = None;
        }
        for key in ["min_track_width", "min_via_diameter", "min_clearance"] {
            let Some(raw) = rules.get(key) else { continue };
            let value =
                copperweft_units::mm(&raw.to_string()).map_err(|_| format!("invalid {key}"))?;
            if value.as_nm() < 0 {
                return Err(format!("negative {key}"));
            }
            if value.is_zero() {
                continue;
            }
            if key == "min_clearance" {
                minimum_clearance = value;
                continue;
            }
            let bounds = Bounds::min(value);
            let constraint = if key == "min_track_width" {
                Constraint::TrackWidth(bounds)
            } else {
                Constraint::ViaDiameter(bounds)
            };
            settings.rules.rules.push(StoredRule::from_rule(&Rule::new(
                format!("KiCad {key}"),
                constraint,
            )));
        }
    }
    if let Some(value) = &mut settings.rules.default_class.clearance {
        *value = (*value).max(minimum_clearance);
    }
    let Some(net) = document.get("net_settings") else {
        return Ok(settings);
    };
    let mut classes = NetClasses::new();
    let mut names = std::collections::BTreeSet::new();
    for source in net["classes"]
        .as_array()
        .ok_or("expected net_settings.classes")?
    {
        let name = source["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing net class name")?;
        if !names.insert(name) {
            return Err(format!("duplicate net class {name}"));
        }
        let mut class = if name == DEFAULT_CLASS {
            NetClass::default_class()
        } else {
            NetClass::new(name)
        };
        for (key, slot) in [
            ("clearance", &mut class.clearance),
            ("track_width", &mut class.track_width),
            ("via_diameter", &mut class.via_diameter),
            ("via_drill", &mut class.via_drill),
        ] {
            if let Some(value) = source.get(key).filter(|v| !v.is_null()) {
                let v = copperweft_units::mm(&value.to_string())
                    .map_err(|_| format!("invalid {name} {key}"))?;
                if v.as_nm() <= 0 {
                    return Err(format!("non-positive {name} {key}"));
                }
                *slot = Some(v);
            }
        }
        if let Some(v) = &mut class.clearance {
            *v = (*v).max(minimum_clearance);
        }
        if name == DEFAULT_CLASS {
            settings.rules.default_class = class.clone()
        }
        classes.add(class);
    }
    if !names.contains(DEFAULT_CLASS) {
        return Err("missing Default net class".into());
    }
    for name in classes.names() {
        let class = classes.resolve(name).map_err(|e| e.to_string())?;
        if class.via_drill >= class.via_diameter {
            return Err(format!("invalid via in class {name}"));
        }
    }
    if let Some(explicit) = net.get("netclass_assignments").filter(|v| !v.is_null()) {
        for (net_name, assignment) in explicit.as_object().ok_or("invalid netclass_assignments")? {
            let name = match assignment {
                Value::String(name) => Some(name.as_str()),
                Value::Array(items) if items.len() == 1 => items[0].as_str(),
                _ => None,
            }
            .ok_or_else(|| format!("expected a single net class for {net_name}"))?;
            if classes.get(name).is_none() {
                return Err(format!("unknown net class {name}"));
            }
            classes.assign(net_name, name);
        }
    }
    if let Some(patterns) = net.get("netclass_patterns").filter(|v| !v.is_null()) {
        for assignment in patterns.as_array().ok_or("invalid netclass_patterns")? {
            let pattern = assignment["pattern"]
                .as_str()
                .ok_or("missing net pattern")?;
            let name = assignment["netclass"].as_str().ok_or("missing net class")?;
            // KiCad also tries an anchored regex. Leading + makes that
            // regex invalid, leaving only the literal wildcard matcher.
            // A single embedded + can repeat the preceding character.
            // Check the anchored match without running arbitrary regexes.
            let ambiguous = if !pattern.starts_with('+')
                && let Some((head, tail)) = pattern.split_once('+')
            {
                !literal(head)
                    || (!tail.is_empty() && !literal(tail))
                    || board.netlist.nets().any(|n| {
                        let Some(extra) =
                            n.name.strip_prefix(head).and_then(|s| s.strip_suffix(tail))
                        else {
                            return false;
                        };
                        let repeated = head.chars().next_back();
                        extra.chars().all(|c| Some(c) == repeated)
                    })
            } else if pattern.starts_with('+') {
                pattern.contains(['*', '?', '[', ']', '\\'])
            } else {
                !literal(pattern)
            };
            if ambiguous
                || classes
                    .assigned_class(pattern)
                    .is_some_and(|old| old != name)
            {
                return Err(format!(
                    "unsupported or ambiguous net pattern {pattern}; open the .kicad_pcb directly to use default rules"
                ));
            }
            if classes.get(name).is_none() {
                return Err(format!("unknown net class {name}"));
            }
            classes.assign(pattern, name);
        }
    }
    // Keep the imported class authoritative even after role inference.
    // Avoid overwriting e.g. a user-defined Power class with a role profile.
    settings.rules.roles.avoid_class_collisions(&classes);
    settings.rules.fine_pitch = Some(false);
    for pin_net in board.netlist.nets_mut() {
        pin_net.class = classes.assigned_class(&pin_net.name).map(str::to_owned);
    }
    settings.rules.net_classes = Some(classes);
    Ok(settings)
}

pub(crate) fn import(input: &Path, output: &Path) -> Result<Value, String> {
    if output.extension().and_then(|e| e.to_str()) != Some("cwft") {
        return Err("choose a new .cwft directory".into());
    }
    let source = match input.extension().and_then(|e| e.to_str()) {
        Some("kicad_pro" | "kicad_sch") if input.is_file() => input.with_extension("kicad_pcb"),
        Some("kicad_pcb") => input.to_owned(),
        _ => return Err("expected an existing .kicad_pcb, .kicad_sch or .kicad_pro file".into()),
    };
    let text =
        std::fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let mut board = copperweft_io_kicad::read_board(&text)?;
    let linked = input.extension().is_some_and(|s| s == "kicad_sch");
    let sibling = input.with_extension("kicad_pro");
    let settings = settings(
        if linked && sibling.is_file() {
            &sibling
        } else {
            input
        },
        &mut board,
    )?;
    let (symbols, schematic) = if linked {
        let sheet = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
        let (symbols, schematic) = copperweft_io_kicad::read_linked_sheet(&sheet, &board)?;
        board.netlist.apply_symbols(|reference| {
            let instance = schematic.get(reference)?;
            symbols.iter().find(|s| s.name == instance.symbol)
        });
        (symbols, schematic)
    } else {
        Default::default()
    };
    project::adopt(&mut board);
    save_new(output, || {
        let save = Project {
            board: &board,
            symbols: &symbols,
            schematic: &schematic,
            settings: &settings,
        };
        project::write(output, &save).map_err(|e| e.to_string())?;
        let loaded = project::read(output).map_err(|e| e.to_string())?;
        if loaded.settings != settings {
            return Err("saved settings differ from import".into());
        }
        if loaded.symbols != symbols || loaded.schematic != schematic {
            return Err("saved schematic differs from import".into());
        }
        if loaded.board != board {
            return Err("saved board differs from import".into());
        }
        Ok(())
    })?;
    let filled = board
        .zones
        .values()
        .filter(|z| z.filled.as_ref().is_some_and(|p| !p.is_empty()))
        .count();
    Ok(json!({
        "project": output,
        "net_classes": settings.rules.net_classes.as_ref().map_or(0, |c| c.len()),
        "filled_zones": filled,
        "copper_layers": board.stackup.copper_count(),
        "components": board.components.len(),
        "nets": board.netlist.len(),
        "tracks": board.tracks.len(),
        "vias": board.vias.len(),
        "zones": board.zones.len(),
        "cutouts":board.outline.len().saturating_sub(1),
        "keepouts":board.keepouts.len(),
        "schematic_symbols":schematic.symbols.len(),
        "slots":board.footprints.values().flat_map(|f|&f.pads).filter(|p|p.slot.is_some()).count(),
        "warning": warning()
    }))
}

// Reserve a fresh directory atomically. Only roll back a directory we created.
fn save_new(output: &Path, write: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    std::fs::create_dir(output).map_err(|e| format!("{}: {e}", output.display()))?;
    if let Err(e) = write() {
        std::fs::remove_dir_all(output)
            .map_err(|cleanup| format!("{e}; cleanup failed: {cleanup}"))?;
        return Err(e);
    }
    Ok(())
}

#[test]
fn failed_save_can_be_retried() {
    let dir = std::env::temp_dir().join(format!("cwft-kicad-rollback-{}.cwft", std::process::id()));
    let result = save_new(&dir, || {
        std::fs::write(dir.join("project.json"), "partial").unwrap();
        Err("failed verification".into())
    });
    assert_eq!(result.unwrap_err(), "failed verification");
    assert!(!dir.exists());
}

impl crate::App {
    pub(crate) fn ask_import_kicad(&mut self) {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("KiCad", &["kicad_pcb", "kicad_pro", "kicad_sch"])
            .pick_file()
        else {
            return;
        };
        if rfd::MessageDialog::new()
            .set_title("KiCad")
            .set_description(warning())
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            != rfd::MessageDialogResult::Ok
        {
            return;
        }
        let name = input.with_extension("cwft");
        let Some(mut output) = rfd::FileDialog::new()
            .set_file_name(name.file_name().unwrap_or_default().to_string_lossy())
            .save_file()
        else {
            return;
        };
        if output.extension().is_none() {
            output.set_extension("cwft");
        }
        match import(&input, &output) {
            Err(e) => self.status = e,
            Ok(_) => {
                self.replace_with(Self::open(Some(output), false));
                self.status = warning();
            }
        }
    }
}
