//! File selection and persistence shared by the window and CLI.
use copperweft_i18n::tr;
use copperweft_project::{self as project, Project};
use serde_json::Value;
use std::path::Path;
mod dialog;
mod preflight;
mod thermal;
pub(super) use dialog::Dialog;
use preflight::Preview;

fn warning() -> String {
    tr!("Select .kicad_sch to link a schematic to its matching PCB. Connections come from the PCB. Sheet placement rules are omitted. Project files import class dimensions, exact assignments and selected minima. Other rules and missing stackup values use defaults. Verify layer thicknesses and finish. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Cached fills use KiCad rules. Check clearances and connectivity before fabrication.").to_string()
}

fn literal(pattern: &str) -> bool {
    !pattern.is_empty()
        && !pattern.contains([
            '*', '?', '[', ']', '(', ')', '{', '}', '.', '+', '^', '$', '|', '\\',
        ])
}

#[derive(Default)]
struct ProjectLimits {
    differences: Vec<LimitDifference>,
    hole_gap: Option<copperweft_units::Nm>,
    min_spokes: usize,
    unavailable: Vec<&'static str>,
    non_errors: std::collections::BTreeSet<String>,
    clearance: copperweft_units::Nm,
    track_width: copperweft_units::Nm,
    via_diameter: copperweft_units::Nm,
}
struct LimitDifference {
    constraint: &'static str,
    project: copperweft_units::Nm,
    fabrication: copperweft_units::Nm,
    field: fn(&mut copperweft_rules::FabProfile) -> &mut copperweft_units::Nm,
}

// Only explicit net names are unambiguous across KiCad and Copperweft.
// Refuse compound patterns rather than treating them as literal net names.
fn settings(
    document: &Value,
    board: &mut copperweft_model::Board,
    limits: &mut ProjectLimits,
) -> Result<project::Settings, String> {
    use copperweft_rules::{DEFAULT_CLASS, NetClass, NetClasses};
    let mut settings = project::Settings::default();
    // Class dimensions select routing defaults. Explicit board minima take
    // precedence in DRC, just as hand-written Copperweft rules do.
    if let Some(severities) = document
        .pointer("/board/design_settings/rule_severities")
        .and_then(Value::as_object)
    {
        for (key, value) in severities {
            if matches!(value.as_str(), Some("warning" | "ignore")) {
                limits.non_errors.insert(key.clone());
            }
        }
    }
    let mut minimum_clearance = copperweft_units::Nm::ZERO;
    if let Some(rules) = document.pointer("/board/design_settings/rules") {
        use copperweft_rules::{Bounds, Constraint, Rule, StoredRule};
        // Retain the manufacturer's floors even if the design is more permissive.
        if let Some(raw) = rules.get("min_resolved_spokes") {
            // Accept integer-valued JSON floats as well as integers.
            if let Some(n) = raw
                .as_f64()
                .filter(|n| n.fract() == 0.0 && (0.0..=255.0).contains(n))
            {
                limits.min_spokes = format!("{n:.0}").parse().unwrap_or_default();
            } else {
                limits.unavailable.push("min_resolved_spokes");
            }
        }
        if let Some(raw) = rules.get("min_hole_clearance") {
            limits.hole_gap = copperweft_units::mm(&raw.to_string())
                .ok()
                .filter(|g| g.as_nm() >= 0);
            if limits.hole_gap.is_none() {
                limits.unavailable.push("min_hole_clearance");
            }
        }
        let differences = &mut limits.differences;
        let fab = &mut settings.rules.fab;
        let mut tightened = false;
        type Limit = fn(&mut copperweft_rules::FabProfile) -> &mut copperweft_units::Nm;
        let fields: [(&str, &str, Limit); 4] = [
            ("min_copper_edge_clearance", "edge_clearance", |f| {
                &mut f.min_edge_clearance
            }),
            ("min_hole_to_hole", "hole_to_hole", |f| {
                &mut f.min_hole_to_hole
            }),
            ("min_through_hole_diameter", "hole_size", |f| {
                &mut f.min_drill
            }),
            ("min_via_annular_width", "annular_width", |f| {
                &mut f.min_annular_ring
            }),
        ];
        for (key, constraint, field) in fields {
            let limit = field(fab);
            let Some(raw) = rules.get(key) else {
                continue;
            };
            let v = copperweft_units::mm(&raw.to_string()).map_err(|_| format!("invalid {key}"))?;
            if v < copperweft_units::Nm::ZERO {
                return Err(format!("negative {key}"));
            }
            if v < *limit {
                differences.push(LimitDifference {
                    constraint,
                    project: v,
                    fabrication: *limit,
                    field,
                });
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
                limits.clearance = value;
                continue;
            }
            let bounds = Bounds::min(value);
            let constraint = if key == "min_track_width" {
                limits.track_width = value;
                Constraint::TrackWidth(bounds)
            } else {
                limits.via_diameter = value;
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

#[cfg(test)]
pub(crate) fn import(input: &Path, output: &Path) -> Result<Value, String> {
    Preview::read(input).save(output, false)
}

pub(crate) fn command(args: &[String]) -> Result<Value, Vec<String>> {
    let (input, output, approve) = match args {
        [flag, input] if flag == "--check" => (input, None, false),
        [input, output] if !input.starts_with("--") => (input, Some(output), false),
        [flag, input, output] if flag == "--allow-loss" => (input, Some(output), true),
        _ => {
            return Err(vec![
                "import-kicad --check <input> | import-kicad [--allow-loss] <input> <new.cwft>"
                    .into(),
            ]);
        }
    };
    let preview = Preview::read(Path::new(input));
    if let Some(output) = output {
        preview
            .save(Path::new(output), approve)
            .map_err(|e| vec![e])
    } else {
        Ok(preview.json())
    }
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

#[test]
fn kicad_board_dialog_reviews_a_snapshot() {
    use crate::{App, headless::Window};
    let dir = std::env::temp_dir().join(format!("cwft-kicad-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("demo.kicad_pcb");
    std::fs::write(
        &input,
        r#"(kicad_pcb (version 20241229)
        (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
        (gr_rect (start 0 0) (end 10 10) (layer "Edge.Cuts"))
        (gr_text "omitted" (layer "F.SilkS")))"#,
    )
    .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(Preview::read(&input)).unwrap();
    std::fs::write(&input, "invalid").unwrap();
    let mut app = App::open(None, true);
    let mut window = Window::new(960., 600.);
    app.kicad_dialog = Some(Dialog::Running(rx));
    window.settle(&mut app);
    assert!(matches!(app.kicad_dialog, Some(Dialog::Review(_, false))));
    assert!(window.click_text(&mut app, "I accept the listed omissions."));
    window.settle(&mut app);
    let Some(Dialog::Review(p, true)) = &app.kicad_dialog else {
        panic!("approval was not recorded")
    };
    let output = dir.join("checked.cwft");
    assert!(p.save(&output, false).is_err());
    p.save(&output, true).unwrap();
    assert!(window.click_text(&mut app, "Cancel"));
    window.settle(&mut app);
    assert!(app.kicad_dialog.is_none());
    app.native_dialogs = true;
    app.open_import(output.clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.kicad_dialog.is_some() {
        assert!(std::time::Instant::now() < deadline);
        window.frame(&mut app, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    window.settle(&mut app);
    assert_eq!(app.path.as_deref(), Some(output.as_path()));
    assert!(window.find("KiCad").is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn kicad_board_interrupted_open_keeps_the_previous_document() {
    let mut app = crate::App::open(None, true);
    let count = app.board.components.len();
    let mut window = crate::headless::Window::new(960., 600.);
    let (tx, rx) = std::sync::mpsc::channel();
    drop(tx);
    app.kicad_dialog = Some(Dialog::Opening("example.cwft".into(), rx));
    window.settle(&mut app);
    assert!(app.kicad_dialog.is_none());
    assert_eq!(app.board.components.len(), count);
    assert!(app.status.contains("example.cwft"));
}
