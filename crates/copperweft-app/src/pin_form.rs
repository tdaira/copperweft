use crate::{App, theme};
use copperweft_i18n::tr;
use copperweft_rules::{PinExpectation, PinTable};
use eframe::egui;
use std::collections::BTreeSet;

pub(crate) struct Tables {
    rows: Vec<PinTable>,
    current: usize,
    input: String,
    error: String,
}

fn normalize(rows: &mut [PinTable]) {
    for t in rows {
        for s in [&mut t.reference, &mut t.mpn, &mut t.source, &mut t.page] {
            *s = s.trim().into();
        }
        for p in &mut t.pins {
            p.pad = p.pad.trim().into();
            p.function = p.function.trim().into();
            let value = p.connection.trim();
            p.connection = match value.strip_prefix("net:") {
                Some(name) => format!("net:{}", name.trim()),
                None => value.into(),
            };
        }
    }
}
fn invalid(rows: &[PinTable]) -> Option<usize> {
    let mut refs = BTreeSet::new();
    rows.iter().position(|t| {
        let mut pads = BTreeSet::new();
        !refs.insert(&t.reference)
            || [&t.reference, &t.mpn, &t.source, &t.page]
                .iter()
                .any(|s| s.trim().is_empty())
            || t.pins.is_empty()
            || t.pins.iter().any(|p| {
                p.pad.trim().is_empty()
                    || !pads.insert(&p.pad)
                    || !(p.connection == "unconnected"
                        || p.connection
                            .strip_prefix("net:")
                            .is_some_and(|s| !s.trim().is_empty()))
            })
    })
}
fn field(ui: &mut egui::Ui, s: &mut String, hint: &str, width: f32) {
    ui.add(
        egui::TextEdit::singleline(s)
            .hint_text(hint)
            .desired_width(width),
    );
}
impl Tables {
    pub(crate) fn new(rows: Vec<PinTable>) -> Self {
        Self {
            rows,
            current: 0,
            input: String::new(),
            error: String::new(),
        }
    }
    pub(crate) fn dirty(&self, app: &App) -> bool {
        !self.input.is_empty() || self.rows != app.rules.pin_tables
    }
    fn import(&mut self) -> Result<(), String> {
        let input = self.input.trim();
        let mut rows: Vec<PinTable> = if input.starts_with('[') {
            serde_json::from_str(input).map_err(|e| e.to_string())?
        } else {
            vec![serde_json::from_str(input).map_err(|e| e.to_string())?]
        };
        normalize(&mut rows);
        if rows.is_empty()
            || invalid(&rows).is_some()
            || rows
                .iter()
                .any(|r| self.rows.iter().any(|t| t.reference == r.reference))
        {
            return Err(tr!("Missing field, duplicate or invalid connection").into());
        }
        self.current = self.rows.len();
        self.rows.extend(rows);
        self.input.clear();
        Ok(())
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Datasheet pin checks"));
        ui.horizontal(|ui| {
            egui::ScrollArea::vertical()
                .id_salt("pin-import")
                .max_height(82.)
                .max_width(385.)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.input)
                            .hint_text("JSON · PinTable / [PinTable]")
                            .desired_rows(2)
                            .desired_width(360.),
                    );
                });
            if ui.button(tr!("Import JSON")).clicked() {
                self.error = self.import().err().unwrap_or_default();
            }
        });
        ui.horizontal(|ui| {
            if let Some(t) = self.rows.get(self.current) {
                egui::ComboBox::from_id_salt("table")
                    .selected_text(format!("#{} {}", self.current + 1, t.reference))
                    .show_ui(ui, |ui| {
                        for (i, t) in self.rows.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.current,
                                i,
                                format!("#{} {}", i + 1, t.reference),
                            );
                        }
                    });
                if ui.button(tr!("Delete")).clicked() {
                    self.rows.remove(self.current);
                    self.current = self.current.saturating_sub(1);
                }
            }
            if ui.button(tr!("New table")).clicked() {
                self.current = self.rows.len();
                self.rows.push(PinTable {
                    reference: String::new(),
                    mpn: String::new(),
                    source: String::new(),
                    page: String::new(),
                    pins: vec![],
                });
            }
        });
        if let Some(t) = self.rows.get_mut(self.current) {
            ui.push_id(self.current, |ui| {
                ui.label("reference · mpn · source · page");
                ui.horizontal(|ui| {
                    field(ui, &mut t.reference, "Ref", 70.);
                    field(ui, &mut t.mpn, "MPN", 140.);
                    field(ui, &mut t.source, "PDF / URL", 210.);
                    field(ui, &mut t.page, "p.", 60.);
                });
                ui.label("pad · function · connection (net:NAME / unconnected)");
                let mut remove = None;
                egui::ScrollArea::vertical()
                    .max_height(ui.ctx().content_rect().height() * 0.32)
                    .show(ui, |ui| {
                        for (i, p) in t.pins.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                field(ui, &mut p.pad, "pad", 70.);
                                field(ui, &mut p.function, "function", 140.);
                                field(ui, &mut p.connection, "net:…", 210.);
                                if ui.button("−").clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                    });
                if let Some(i) = remove {
                    t.pins.remove(i);
                }
                if ui.button(tr!("Add pin row")).clicked() {
                    t.pins.push(PinExpectation {
                        pad: String::new(),
                        function: String::new(),
                        connection: String::new(),
                    });
                }
            });
        }
        if !self.error.is_empty() {
            ui.colored_label(theme::DANGER, &self.error);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.input.trim().is_empty(),
                    theme::primary(tr!("Save tables")),
                )
                .clicked()
            {
                normalize(&mut self.rows);
                if let Some(i) = invalid(&self.rows) {
                    self.current = i;
                    self.error = tr!("Missing field, duplicate or invalid connection").into();
                } else {
                    if self.rows != app.rules.pin_tables {
                        app.rules.pin_tables.clone_from(&self.rows);
                        app.extra_edits += 1;
                        app.invalidate_drc();
                        app.status = format!(
                            "{} · {}",
                            tr!("Datasheet pin checks"),
                            app.pin_issues().len()
                        );
                    }
                    ui.close_kind(egui::UiKind::Modal);
                }
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
        });
    }
}
