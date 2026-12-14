//! Human controls for the same stack and escape data accepted by the CLI.
use crate::{
    App, Proposal,
    layout::{Fanout, StackSpec},
};
use copperweft_i18n::tr;
use copperweft_model::SurfaceFinish;
use copperweft_units::{Nm, Unit};
use eframe::egui;

#[derive(Default)]
pub(crate) struct BoardTools {
    stack: Option<(StackSpec, StackSpec)>,
    pin: String,
    x: String,
    y: String,
}

fn thickness(ui: &mut egui::Ui, value: &mut Nm) {
    let mut um = value.to_f64(Unit::Um);
    if ui
        .add(
            egui::DragValue::new(&mut um)
                .speed(1.0)
                .max_decimals(3)
                .range(0.001..=100_000.0)
                .suffix(" µm"),
        )
        .changed()
        && let Ok(nm) = Nm::parse(&format!("{um:.3}"), Unit::Um)
    {
        *value = nm;
    }
}

impl App {
    pub(crate) fn stackup_panel(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr!("Layer stack"), |ui| {
            use SurfaceFinish::{Enig, Hasl, ImmersionSilver, ImmersionTin, LeadFreeHasl, Osp};
            let current = StackSpec::from(&self.board.stackup);
            let (base, draft) = self
                .board_tools
                .stack
                .get_or_insert_with(|| (current.clone(), current.clone()));
            if *base != current {
                *base = current.clone();
                *draft = current;
            }
            egui::Grid::new("stack_thickness")
                .striped(true)
                .show(ui, |ui| {
                    ui.label("");
                    ui.label(tr!("Copper"));
                    ui.label(tr!("Dielectric"));
                    ui.end_row();
                    for (i, layer) in draft.copper.iter_mut().enumerate() {
                        ui.label(format!("L{}", i + 1));
                        thickness(ui, layer);
                        if let Some(gap) = draft.dielectrics.get_mut(i) {
                            thickness(ui, gap);
                        }
                        ui.end_row();
                    }
                });
            let choices = [
                (Hasl, "HASL"),
                (LeadFreeHasl, "Pb-free HASL"),
                (Enig, "ENIG"),
                (Osp, "OSP"),
                (ImmersionSilver, "Immersion Ag"),
                (ImmersionTin, "Immersion Sn"),
            ];
            let selected = choices
                .iter()
                .find(|(f, _)| *f == draft.finish)
                .map_or("", |(_, label)| *label);
            egui::ComboBox::from_id_salt("finish")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (finish, label) in choices {
                        ui.selectable_value(&mut draft.finish, finish, label);
                    }
                });
            let total: f64 = draft
                .copper
                .iter()
                .chain(&draft.dielectrics)
                .map(|t| t.to_f64(Unit::Mm))
                .sum();
            ui.label(format!("{total:.4} mm"));
            ui.horizontal(|ui| {
                if ui.button(tr!("Reset stack")).clicked() {
                    draft.clone_from(base);
                }
            });
            if ui
                .add_enabled(*draft != *base, crate::theme::primary(tr!("Apply stack")))
                .clicked()
            {
                let spec = draft.clone();
                self.status = match self.set_stack_spec(spec) {
                    Ok(_) => format!(
                        "{} · {}",
                        tr!("Layer stack"),
                        self.board.stackup.total_thickness()
                    ),
                    Err(why) => why.join("\n"),
                };
            }
        });
    }

    pub(crate) fn fanout_panel(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr!("Fanout"), |ui| {
            let fields = &mut self.board_tools;
            egui::Grid::new("escape").show(ui, |ui| {
                for (label, value, hint) in [
                    (tr!("SMD pin"), &mut fields.pin, "U1.A1"),
                    ("Via X", &mut fields.x, "0.325 mm"),
                    ("Via Y", &mut fields.y, "-0.325 mm"),
                ] {
                    ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .desired_width(118.0)
                            .hint_text(hint),
                    );
                    ui.end_row();
                }
            });
            let batch = if ui.button(tr!("Preview fanout")).clicked() {
                let coord =
                    |s: &str| Nm::parse(s.trim(), Unit::Mm).map_err(|e| vec![e.to_string()]);
                coord(&fields.x).and_then(|x| {
                    coord(&fields.y).map(|y| Fanout::single(fields.pin.trim().into(), [x, y]))
                })
            } else if ui.button(tr!("Import fanout JSON")).clicked() {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                else {
                    return;
                };
                crate::cli::read_json(&path.to_string_lossy())
            } else {
                return;
            };
            match batch.and_then(|b| self.fanout_changes(b)) {
                Ok(set) => {
                    self.status = tr!("Proposal: {count} changes", count = set.len());
                    self.proposal = Some(Proposal::new(&self.board, set, 0));
                }
                Err(why) => self.status = why.join("\n"),
            }
        });
    }
}
