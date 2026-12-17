use crate::{App, theme};
use copperweft_i18n::tr;
use copperweft_rules::FabProfile;
use copperweft_units::Nm;
use eframe::egui;

pub(crate) struct Spans(pub(crate) FabProfile);
fn toggle(ui: &mut egui::Ui, list: &mut Vec<[u8; 2]>, pair: [u8; 2], label: String) {
    let mut enabled = list.contains(&pair);
    if ui.checkbox(&mut enabled, label).changed() {
        if enabled {
            list.push(pair);
        } else {
            list.retain(|p| *p != pair);
        }
    }
}
impl Spans {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Via spans"));
        let count = app.board.stackup.copper_count();
        let fab = &mut self.0;
        theme::hint(
            ui,
            tr!("Zero clears a limit. Confirm the stack with the fabricator."),
        );
        let mut drill = fab.microvia_drill.unwrap_or_default().as_nm();
        egui::Grid::new("process").show(ui, |ui| {
            ui.label(tr!("Microvia drill"));
            if ui
                .add(
                    egui::DragValue::new(&mut drill)
                        .range(0..=100_000_000)
                        .speed(1000)
                        .suffix(" nm"),
                )
                .changed()
            {
                fab.microvia_drill = (drill > 0).then_some(Nm::new(drill));
            }
            ui.end_row();
            for (label, limit) in [
                (
                    tr!("Microvia depth/drill ×1000"),
                    &mut fab.microvia_aspect_milli,
                ),
                (
                    tr!("Other depth/drill ×1000"),
                    &mut fab.partial_aspect_milli,
                ),
            ] {
                ui.label(label);
                let mut n = limit.unwrap_or_default();
                if ui.add(egui::DragValue::new(&mut n)).changed() {
                    *limit = (n > 0).then_some(n);
                }
                ui.end_row();
            }
        });
        ui.separator();
        let mut locate = None;
        egui::ScrollArea::vertical()
            .max_height(ui.ctx().content_rect().height() * 0.37)
            .show(ui, |ui| {
                egui::Grid::new("via-spans").striped(true).show(ui, |ui| {
                    ui.strong(tr!("Router"));
                    ui.strong(tr!("Approved by fabricator"));
                    ui.end_row();
                    for a in 1..count {
                        for b in a + 1..=count {
                            if a == 1 && b == count {
                                continue;
                            }
                            toggle(ui, &mut fab.auto_via_spans, [a, b], format!("L{a}–L{b}"));
                            toggle(
                                ui,
                                &mut fab.approved_via_spans,
                                [a, b],
                                format!("L{a}–L{b}"),
                            );
                            ui.end_row();
                        }
                    }
                });
                for (id, v) in app.board.vias.iter() {
                    if let Some(reason) = fab.via_process_issue(&app.board.stackup, v) {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    app.rules.fab == *fab,
                                    egui::Button::new(tr!("Locate")),
                                )
                                .clicked()
                            {
                                locate = Some((v.at, v.from));
                            }
                            ui.label(format!(
                                "via#{id} ({}, {})  L{}–L{}  Ø {}  ·  {reason}",
                                v.at.x,
                                v.at.y,
                                u16::from(v.from.0) + 1,
                                u16::from(v.to.0) + 1,
                                v.drill
                            ));
                        });
                    }
                }
            });
        if let Some((at, layer)) = locate {
            app.locate_check(at, Some(layer));
            ui.close_kind(egui::UiKind::Modal);
        }
        ui.horizontal(|ui| {
            if ui.add(theme::primary(tr!("Apply via rules"))).clicked() {
                if app.rules.fab != *fab {
                    app.rules.fab.clone_from(fab);
                    app.rules.name_fab();
                    app.extra_edits += 1;
                    app.invalidate_drc();
                    app.proposal = None;
                }
                ui.close_kind(egui::UiKind::Modal);
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
        });
    }
}
