//! File selection and persistence shared by the window and CLI.
use copperweft_i18n::tr;
use copperweft_project::{self as project, Project};
use serde_json::{Value, json};
use std::path::Path;

fn warning() -> String {
    tr!("Board only. Default rules and stackup. Drawings, copper text, teardrops, zone fills, sourcing and BOM/placement exclusions are omitted. Refill zones and check connectivity before fabrication.").to_string()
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
    project::adopt(&mut board);
    save_new(output, || {
        let save = Project {
            board: &board,
            symbols: &[],
            schematic: &Default::default(),
            settings: &Default::default(),
        };
        project::write(output, &save).map_err(|e| e.to_string())?;
        let loaded = project::read(output).map_err(|e| e.to_string())?;
        if loaded.board != board {
            return Err("saved board differs from import".into());
        }
        Ok(())
    })?;
    Ok(
        json!({"project": output,"components":board.components.len(),"nets":board.netlist.len(),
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
