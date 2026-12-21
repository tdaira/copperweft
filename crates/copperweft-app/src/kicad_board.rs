//! File selection and persistence shared by the window and CLI.
use copperweft_i18n::tr;
use copperweft_project::{self as project, Project};
use serde_json::{Value, json};
use std::path::Path;

fn warning() -> String {
    tr!("Board only. A project imports net class dimensions and exact assignments. Other rules and stackup use defaults. Drawings, copper text, teardrops, sourcing and BOM/placement exclusions are omitted. Check cached fills and connectivity before fabrication.").to_string()
}

// Only explicit net names are unambiguous across KiCad and Copperweft.
// Refuse compound patterns rather than treating them as literal net names.
fn settings(input: &Path) -> Result<project::Settings, String> {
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
    if let Some(rules) = document.pointer("/board/design_settings/rules") {
        use copperweft_rules::{Bounds, Constraint, Rule, StoredRule};
        for key in ["min_track_width", "min_via_diameter"] {
            let Some(raw) = rules.get(key) else { continue };
            let value =
                copperweft_units::mm(&raw.to_string()).map_err(|_| format!("invalid {key}"))?;
            if value.as_nm() < 0 {
                return Err(format!("negative {key}"));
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
        if name == DEFAULT_CLASS {
            settings.rules.default_class = class.clone()
        }
        classes.add(class);
    }
    for name in classes.names() {
        let class = classes.resolve(name).map_err(|e| e.to_string())?;
        if class.via_drill >= class.via_diameter {
            return Err(format!("invalid via in class {name}"));
        }
    }
    if let Some(patterns) = net.get("netclass_patterns").filter(|v| !v.is_null()) {
        for assignment in patterns.as_array().ok_or("invalid netclass_patterns")? {
            let pattern = assignment["pattern"]
                .as_str()
                .ok_or("missing net pattern")?;
            let name = assignment["netclass"].as_str().ok_or("missing net class")?;
            if pattern.contains(['*', '?', '[', ']'])
                || pattern.is_empty()
                || classes.assigned_class(pattern).is_some()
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
    settings.rules.net_classes = Some(classes);
    Ok(settings)
}

pub(crate) fn import(input: &Path, output: &Path) -> Result<Value, String> {
    if output.extension().and_then(|e| e.to_str()) != Some("cwft") {
        return Err("choose a new .cwft directory".into());
    }
    let source = match input.extension().and_then(|e| e.to_str()) {
        Some("kicad_pro") if input.is_file() => input.with_extension("kicad_pcb"),
        Some("kicad_pcb") => input.to_owned(),
        _ => return Err("expected an existing .kicad_pcb or .kicad_pro file".into()),
    };
    let text =
        std::fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let mut board = copperweft_io_kicad::read_board(&text)?;
    let settings = settings(input)?;
    project::adopt(&mut board);
    save_new(output, || {
        let save = Project {
            board: &board,
            symbols: &[],
            schematic: &Default::default(),
            settings: &settings,
        };
        project::write(output, &save).map_err(|e| e.to_string())?;
        let loaded = project::read(output).map_err(|e| e.to_string())?;
        if loaded.board != board || loaded.settings != settings {
            return Err("saved board differs from import".into());
        }
        Ok(())
    })?;
    Ok(
        json!({"project": output,"net_classes":settings.rules.net_classes.as_ref().map_or(0,|c|c.len()),"filled_zones":board.zones.values().filter(|z|z.filled.as_ref().is_some_and(|p|!p.is_empty())).count(),"components":board.components.len(),"nets":board.netlist.len(),
        "tracks":board.tracks.len(),"vias":board.vias.len(),"zones":board.zones.len(),"warning":warning()}),
    )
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
            .add_filter("KiCad", &["kicad_pcb", "kicad_pro"])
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
