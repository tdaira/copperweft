use crate::{App, theme};
use copperweft_i18n::tr;
use copperweft_rules::SignalGroup;
use copperweft_units::{Nm, Unit};
use eframe::egui;

#[derive(Default, PartialEq)]
pub(crate) struct Signals {
    index: Option<usize>,
    nets: Vec<String>,
    spread: String,
    radius: String,
    ground: bool,
    reference: Option<String>,
    error: String,
}
impl Signals {
    pub(crate) fn edit(i: usize, g: &SignalGroup) -> Self {
        Self {
            index: Some(i),
            nets: g.nets.clone(),
            spread: crate::millimetres(g.max_spread),
            radius: crate::millimetres(g.stitch_radius),
            ground: g.require_ground,
            reference: g.reference_ground.clone(),
            error: String::new(),
        }
    }
    fn group(&self, app: &App) -> Result<SignalGroup, String> {
        let parse = |s: &str| {
            if s.contains(",") {
                Err(tr!("Enter a length in mm").to_owned())
            } else {
                Nm::parse(s.trim(), Unit::Mm).map_err(|_| tr!("Enter a length in mm").to_owned())
            }
        };
        let g = SignalGroup {
            nets: self.nets.clone(),
            max_spread: parse(&self.spread)?,
            stitch_radius: if !self.ground && self.radius.is_empty() {
                Nm::new(1_000_000)
            } else {
                parse(&self.radius)?
            },
            require_ground: self.ground,
            reference_ground: self.reference.clone(),
        };
        app.check_signal_group(&g).map_err(|e| e.join(", "))?;
        Ok(g)
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Matched signals"));
        let groups = &app.rules.signal_groups;
        let mut original = self
            .index
            .map(|i| Self::edit(i, &groups[i]))
            .unwrap_or_default();
        original.error.clone_from(&self.error);
        let dirty = *self != original;
        ui.add_enabled_ui(!dirty, |ui| {
            egui::ComboBox::from_id_salt("group-index")
                .selected_text(self.index.map_or_else(
                    || tr!("New group").to_owned(),
                    |i| format!("#{} {}", i + 1, groups[i].nets.join(", ")),
                ))
                .width(290.)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.index.is_none(), tr!("New group"))
                        .clicked()
                    {
                        *self = Self::default();
                    }
                    for (i, g) in groups.iter().enumerate() {
                        if ui
                            .selectable_label(
                                self.index == Some(i),
                                format!("#{} {}", i + 1, g.nets.join(", ")),
                            )
                            .clicked()
                        {
                            *self = Self::edit(i, g);
                        }
                    }
                });
        });
        if dirty {
            ui.label(tr!("Save or cancel before switching groups"));
        }
        ui.label(tr!("Select at least two nets"));
        let mut nets = app
            .board
            .netlist
            .nets()
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>();
        nets.extend(
            self.nets
                .iter()
                .map(String::as_str)
                .filter(|n| app.board.netlist.find_by_name(n).is_none()),
        );
        let names = nets.into_iter().map(str::to_owned).collect::<Vec<_>>();
        egui::ScrollArea::vertical()
            .max_height(135.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for name in names {
                        let mut checked = self.nets.contains(&name);
                        if ui.checkbox(&mut checked, &name).changed() {
                            if checked {
                                self.nets.push(name);
                            } else {
                                self.nets.retain(|n| *n != name);
                            }
                        }
                    }
                });
            });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tr!("Max length difference (mm)"));
            ui.add(
                egui::TextEdit::singleline(&mut self.spread)
                    .hint_text("Δ mm")
                    .desired_width(96.),
            );
        });
        ui.checkbox(&mut self.ground, tr!("Require ground return"));
        {
            ui.horizontal(|ui| {
                ui.label(tr!("Stitch radius (mm)"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.radius)
                        .hint_text("r mm")
                        .desired_width(96.),
                );
            });
            egui::ComboBox::from_label(tr!("Reference ground"))
                .selected_text(self.reference.as_deref().unwrap_or(tr!("Auto")))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.reference, None, tr!("Auto"));
                    for net in app.board.netlist.nets().filter(|n| {
                        n.role == copperweft_model::NetRole::Ground
                            || n.name.eq_ignore_ascii_case("GND")
                    }) {
                        ui.selectable_value(&mut self.reference, Some(net.name.clone()), &net.name);
                    }
                });
        }
        if !self.error.is_empty() {
            ui.colored_label(theme::DANGER, &self.error);
        }
        ui.horizontal(|ui| {
            if ui.add(theme::primary(tr!("Save group"))).clicked() {
                match self.group(app) {
                    Err(e) => self.error = e,
                    Ok(g) => {
                        if let Some(i) = self.index {
                            app.rules.signal_groups[i] = g;
                        } else {
                            app.rules.signal_groups.push(g);
                        }
                        app.extra_edits += 1;
                        app.invalidate_drc();
                        ui.close_kind(egui::UiKind::Modal);
                    }
                }
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
        });
    }
}
