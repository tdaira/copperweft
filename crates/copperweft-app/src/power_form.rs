use crate::{App, theme};
use copperweft_i18n::tr;
use eframe::egui;
use serde_json::Value;

pub(crate) struct Power(pub(crate) Vec<Value>);
impl Power {
    pub(crate) fn show(&self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Power rails"));
        theme::hint(ui, tr!("Set loads under Auto → Signal & power."));
        ui.label(tr!(
            "Track widths only. Copper zones and vias are excluded."
        ));
        if self.0.is_empty() {
            ui.label(tr!("No power nets or loads"));
        }
        let mut target = None;
        egui::ScrollArea::both()
            .max_height(ui.ctx().content_rect().height() * 0.53)
            .show(ui, |ui| {
                egui::Grid::new("power-report")
                    .striped(true)
                    .show(ui, |ui| {
                        for title in [
                            "Net",
                            "mA",
                            "Δ °C",
                            tr!("Required width"),
                            tr!("Measured minimum"),
                            "",
                        ] {
                            ui.strong(title);
                        }
                        ui.end_row();
                        for row in &self.0 {
                            ui.label(row["net"].as_str().unwrap_or_default());
                            for k in ["milliamps", "rise_c"] {
                                ui.label(
                                    row["load"][k]
                                        .as_u64()
                                        .map_or_else(|| "—".to_string(), |v| v.to_string()),
                                );
                            }
                            for k in ["required", "minimum_track"] {
                                ui.label(row[k].as_str().unwrap_or("—"));
                            }
                            if let Some(ids) = row["narrow_tracks"]
                                .as_array()
                                .filter(|ids| !ids.is_empty())
                            {
                                ui.menu_button(
                                    format!("{} × {}", tr!("Locate"), ids.len()),
                                    |ui| {
                                        egui::ScrollArea::vertical()
                                            .max_height(ui.ctx().content_rect().height() * 0.35)
                                            .show(ui, |ui| {
                                                for name in ids.iter().filter_map(Value::as_str) {
                                                    if ui.button(name).clicked() {
                                                        target = Some(name);
                                                        ui.close();
                                                    }
                                                }
                                            });
                                    },
                                );
                            } else if let Some(issue) = row["issue"].as_str() {
                                ui.colored_label(theme::WARN, issue.replace('_', " "));
                            } else {
                                ui.colored_label(theme::OK, "OK");
                            }
                            ui.end_row();
                        }
                    });
            });
        let jump = target.and_then(|name| {
            app.board
                .tracks
                .iter()
                .find(|(id, _)| format!("track#{id}") == name)
                .and_then(|(_, t)| Some((name, t.start()?, t.layer)))
        });
        if let Some((name, at, layer)) = jump {
            app.locate_check(at, Some(layer));
            app.status = name.to_owned();
            ui.close_kind(egui::UiKind::Modal);
        }
        if ui.button(tr!("Close report")).clicked() {
            ui.close_kind(egui::UiKind::Modal);
        }
    }
}
