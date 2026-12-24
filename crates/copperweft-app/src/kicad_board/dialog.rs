use super::preflight::{Level, Preview};
use crate::{App, theme};
use copperweft_i18n::{lookup, tr};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) enum Dialog {
    Running(Receiver<Preview>),
    Review(Box<Preview>, bool),
    Opening(std::path::PathBuf, Receiver<Box<App>>),
}

impl App {
    pub(crate) fn ask_import_kicad(&mut self) {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("KiCad", &["kicad_pcb", "kicad_pro", "kicad_sch"])
            .pick_file()
        else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.kicad_dialog = Some(Dialog::Running(rx));
        std::thread::spawn(move || {
            let _ = tx.send(Preview::read(&input));
        });
    }

    // Deriving the linked schematic can take seconds for a dense design.
    // Populate its normal drawing cache without blocking the window thread.
    pub(super) fn open_import(&mut self, output: std::path::PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.kicad_dialog = Some(Dialog::Opening(output.clone(), rx));
        std::thread::spawn(move || {
            let mut next = Box::new(Self::open(Some(output), false));
            if !next.schematic.is_empty() {
                next.sync_sheet();
                next.drawing();
            }
            let _ = tx.send(next);
        });
    }

    pub(crate) fn show_kicad_dialog(&mut self, ctx: &egui::Context) {
        if self.locked() {
            return;
        }
        let Some(mut dialog) = self.kicad_dialog.take() else {
            return;
        };
        if let Dialog::Opening(path, rx) = &dialog {
            match rx.try_recv() {
                Ok(next) => {
                    if next.open_failed {
                        self.status = next.status;
                    } else {
                        self.replace_with(*next);
                        ctx.request_discard("KiCad import replaced the open document");
                        self.status = tr!("Import report saved in kicad-import.json").into();
                    }
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => {
                    egui::Modal::new("kicad-opening".into()).show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr!("Opening the imported project…"));
                        });
                    });
                    self.kicad_dialog = Some(dialog);
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = format!(
                        "{} · {}",
                        tr!("Saved to {path}", path = path.display()),
                        tr!("Could not open {path}", path = path.display())
                    );
                    ctx.request_repaint();
                }
            }
            return;
        }
        if let Dialog::Running(rx) = &dialog {
            match rx.try_recv() {
                Ok(p) => {
                    dialog = Dialog::Review(Box::new(p), false);
                    // Measure the report before presenting it. The spinner's
                    // previous dimensions are too small for the findings.
                    ctx.request_discard("KiCad report replaces progress indicator");
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60))
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = tr!("Check interrupted").into();
                    return;
                }
            }
        }
        let mut import = false;
        let response = egui::Modal::new("kicad-preflight".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 58.).clamp(190., 680.));
            ui.heading(tr!("KiCad compatibility check"));
            match &mut dialog {
                Dialog::Running(_) | Dialog::Opening(_, _) => {
                    ui.spinner();
                }
                Dialog::Review(preview, approved) => {
                    ui.label(preview.input.display().to_string());
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 240.).max(100.))
                        .show(ui, |ui| {
                            show_report(ui, preview);
                        });
                    ui.separator();
                    if preview.blocked() {
                        ui.colored_label(theme::DANGER, tr!("Resolve errors before importing."));
                    } else if preview.needs_approval() {
                        ui.checkbox(approved, tr!("I accept the listed omissions."));
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!("Cancel")).clicked() {
                    ui.close();
                }
                if let Dialog::Review(p, approved) = &dialog {
                    if ui.button(tr!("Copy report")).clicked() {
                        ctx.copy_text(serde_json::to_string_pretty(&p.json()).unwrap_or_default());
                    }
                    import = ui
                        .add_enabled(
                            !p.blocked() && (!p.needs_approval() || *approved),
                            egui::Button::new(tr!("Import KiCad project")),
                        )
                        .clicked();
                }
            });
        });
        if response.should_close() {
            return;
        }
        if import && let Dialog::Review(p, approved) = &dialog {
            // The native picker blocks this frame after the old project has
            // already been painted. Redraw on return, even if the mouse is idle.
            let name = p.input.with_extension("cwft");
            if let Some(mut output) = rfd::FileDialog::new()
                .set_file_name(name.file_name().unwrap_or_default().to_string_lossy())
                .save_file()
            {
                if output.extension().is_none() {
                    output.set_extension("cwft");
                }
                match p.save(&output, *approved) {
                    Ok(_) => {
                        self.open_import(output);
                        ctx.request_discard("KiCad project saved");
                        ctx.request_repaint();
                        return;
                    }
                    Err(e) => {
                        rfd::MessageDialog::new()
                            .set_level(rfd::MessageLevel::Error)
                            .set_title("KiCad")
                            .set_description(e)
                            .show();
                    }
                }
            }
        }
        self.kicad_dialog = Some(dialog);
    }
}

fn show_report(ui: &mut egui::Ui, p: &Preview) {
    let s = &p.summary;
    if s.get("components").is_some() {
        ui.colored_label(
            theme::OK,
            tr!(
                "Components {parts} · Nets {nets} · Tracks {tracks} · Vias {vias}",
                parts = s["components"],
                nets = s["nets"],
                tracks = s["tracks"],
                vias = s["vias"]
            ),
        );
    }
    if let Some(fields) = s["project_estimate_unavailable"].as_array() {
        ui.colored_label(
            theme::WARN,
            format!(
                "{} · {}",
                tr!("Project estimate unavailable"),
                fields
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    if let Some(errors) = s["project_drc_errors"].as_u64() {
        ui.label(tr!(
            "Project rules (estimate) {errors} · Copperweft DRC {total} · Unrouted {open}",
            errors = errors,
            total = s["drc_errors"],
            open = s["unrouted"]
        ));
        if let Some(rows) = s["starved_thermal"].as_array() {
            for row in rows {
                ui.colored_label(
                    theme::WARN,
                    format!(
                        "starved_thermal · {} · {} / {}",
                        row["pad"].as_str().unwrap_or_default(),
                        row["spokes"],
                        row["minimum"]
                    ),
                );
            }
        }
    }
    if let Some(rows) = s["limit_comparison"].as_array() {
        for row in rows {
            ui.colored_label(
                theme::WARN,
                format!(
                    "{}   ·   KiCad {} → Copperweft {}   ·   +{}",
                    row["constraint"].as_str().unwrap_or_default(),
                    row["project_limit"].as_str().unwrap_or_default(),
                    row["fabrication_limit"].as_str().unwrap_or_default(),
                    row["fabrication_only"]
                ),
            );
        }
    }
    for (level, color, title) in [
        (Level::Error, theme::DANGER, tr!("Blocking errors")),
        (Level::Loss, theme::WARN, tr!("Omitted data")),
        (
            Level::Change,
            theme::ACCENT,
            tr!("Conversions and defaults"),
        ),
        (Level::Check, theme::WARN, tr!("Copperweft DRC")),
    ] {
        let rows = || p.findings.iter().filter(|r| r.level == level);
        let count: usize = rows().map(|r| r.count).sum();
        if count == 0 {
            continue;
        }
        ui.add_space(7.);
        ui.colored_label(
            color,
            egui::RichText::new(format!("{title}  ·  {count}")).strong(),
        );
        for (index, row) in rows().enumerate() {
            ui.label(format!(
                "{} × {}   ·   {}",
                lookup(&row.message),
                row.count,
                row.source
            ));
            if !row.locations.is_empty() {
                ui.small(
                    row.locations
                        .iter()
                        .take(5)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("  ·  "),
                );
                if row.locations.len() > 5 {
                    egui::CollapsingHeader::new(format!(
                        "{} (+{})",
                        row.code,
                        row.locations.len() - 5
                    ))
                    .id_salt((row.source.as_str(), row.code, index))
                    .show(ui, |ui| {
                        ui.label(row.locations[5..].join("  ·  "));
                    });
                }
            }
        }
    }
    if s.get("drc_errors").is_some() {
        ui.add_space(8.);
        ui.small(tr!(
            "Copperweft DRC errors {errors} · Unrouted {open}. KiCad DRC was not run.",
            errors = s["drc_errors"],
            open = s["unrouted"]
        ));
    }
}
