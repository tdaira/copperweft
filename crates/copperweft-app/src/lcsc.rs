use crate::{App, theme};
use copperweft_fab::assembly::{group_for_bom, rows_from_board};
use copperweft_i18n::tr;
use copperweft_rules::LcscPart;
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};

fn key(p: &LcscPart) -> (&str, &str, &str, &str) {
    (&p.manufacturer, &p.mpn, &p.value, &p.package)
}
pub(crate) fn validate(rows: &[LcscPart]) -> Result<(), Vec<String>> {
    let mut seen = BTreeSet::new();
    for p in rows {
        if !seen.insert(key(p))
            || !p.code.strip_prefix('C').is_some_and(|n| {
                !n.is_empty() && !n.starts_with('0') && n.bytes().all(|c| c.is_ascii_digit())
            })
        {
            return Err(vec![tr!("Duplicate part or invalid LCSC code").to_owned()]);
        }
    }
    Ok(())
}
pub(crate) struct Parts {
    rows: Vec<(Vec<String>, LcscPart)>,
    error: String,
}
impl Parts {
    pub(crate) fn new(app: &App) -> Self {
        let rows = group_for_bom(&rows_from_board(&app.board))
            .into_iter()
            .map(|g| {
                let mut p = LcscPart {
                    manufacturer: g.manufacturer.unwrap_or_default(),
                    mpn: g.mpn.unwrap_or_default(),
                    value: g.value,
                    package: g.package,
                    code: String::new(),
                };
                if let Some(old) = app.rules.lcsc.iter().find(|old| key(old) == key(&p)) {
                    p.code.clone_from(&old.code);
                }
                (g.references, p)
            })
            .collect();
        Self {
            rows,
            error: String::new(),
        }
    }
    pub(crate) fn codes(&self) -> BTreeMap<String, String> {
        self.rows
            .iter()
            .filter(|(_, p)| !p.code.is_empty())
            .flat_map(|(refs, p)| refs.iter().map(|r| (r.clone(), p.code.clone())))
            .collect()
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("JLCPCB assembly"));
        ui.label("JLCPCB-BOM.csv · JLCPCB-CPL.csv");
        ui.label(tr!(
            "Only enter verified LCSC numbers. Blanks require part matching before assembly."
        ));
        egui::ScrollArea::vertical()
            .max_height(ui.ctx().content_rect().height() * 0.45)
            .show(ui, |ui| {
                for (refs, p) in &mut self.rows {
                    ui.horizontal_top(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut p.code)
                                .desired_width(110.)
                                .hint_text("C…"),
                        );
                        ui.add(
                            egui::Label::new(format!(
                                "{} · {} {} · {}
{}",
                                p.value,
                                p.manufacturer,
                                p.mpn,
                                p.package,
                                refs.join(", ")
                            ))
                            .wrap(),
                        );
                    });
                    ui.separator();
                }
            });
        if !self.error.is_empty() {
            ui.colored_label(theme::DANGER, &self.error);
        }
        ui.horizontal(|ui| {
            if ui.button(tr!("Save part numbers")).clicked() {
                // Preserve valid mappings for absent parts, without making stale
                // entries that have no editable row block every future save.
                let mut seen = BTreeSet::new();
                let mut parts: Vec<_> = app
                    .rules
                    .lcsc
                    .iter()
                    .filter(|p| validate(std::slice::from_ref(*p)).is_ok() && seen.insert(key(p)))
                    .cloned()
                    .collect();
                for (_, p) in &self.rows {
                    parts.retain(|old| key(old) != key(p));
                    if !p.code.is_empty() {
                        parts.push(p.clone());
                    }
                }
                match validate(&parts) {
                    Ok(()) => {
                        if app.rules.lcsc != parts {
                            app.rules.lcsc = parts;
                            app.extra_edits += 1;
                        }
                        ui.close_kind(egui::UiKind::Modal);
                    }
                    Err(e) => self.error = e.join(", "),
                }
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
        });
    }
}
