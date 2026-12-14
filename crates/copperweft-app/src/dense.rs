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
    nets: [String; 2],
    spine: String,
    layer: u8,
    gap: String,
    width: String,
    ma: u32,
    rise: u16,
    result: String,
    x: String,
    y: String,
}

fn coord(s: &str) -> Result<Nm, Vec<String>> {
    Nm::parse(s.trim(), Unit::Mm).map_err(|e| vec![e.to_string()])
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
                    ui.label("εr");
                    ui.end_row();
                    for (i, layer) in draft.copper.iter_mut().enumerate() {
                        ui.label(format!("L{}", i + 1));
                        thickness(ui, layer);
                        if let Some(gap) = draft.dielectrics.get_mut(i) {
                            thickness(ui, gap);
                            if let Some(er) = draft.epsilon_r.as_mut().and_then(|v| v.get_mut(i)) {
                                ui.add(egui::DragValue::new(er).speed(0.01).range(1.0..=100.));
                            }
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

    pub(crate) fn signal_panel(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr!("Signal & power"), |ui| {
            let f = &mut self.board_tools;
            let n = self.board.stackup.copper_count();
            f.layer = f.layer.max(1).min(n);
            if f.rise == 0 {
                f.rise = 10;
                f.width = self.rules.track_width.to_string();
                f.gap = self.rules.clearance.to_string();
            }
            let mut net_changed = false;
            let mut action = None;
            egui::Grid::new("signal").show(ui, |ui| {
                let [p, mate] = &mut f.nets;
                for (i, (label, field, hint)) in [
                    (tr!("Net / P"), p, "VBAT or D+"),
                    (tr!("Mate / N"), mate, "D-"),
                ]
                .into_iter()
                .enumerate()
                {
                    ui.label(label);
                    let response = ui.add(
                        egui::TextEdit::singleline(field)
                            .hint_text(hint)
                            .desired_width(115.),
                    );
                    net_changed |= i == 0 && response.changed();
                    ui.end_row();
                }
                ui.label(tr!("Layer"));
                ui.add(egui::DragValue::new(&mut f.layer).range(1..=n));
                ui.end_row();
                for (label, text) in [
                    (tr!("Width (mm)"), &mut f.width),
                    (tr!("Gap (mm)"), &mut f.gap),
                ] {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(text).desired_width(90.));
                    ui.end_row();
                }
            });
            if ui.button(tr!("Estimate impedance")).clicked() {
                action = Some(coord(&f.width).and_then(|w| {
                    crate::signal::impedance(&self.board.stackup, f.layer, w, coord(&f.gap)?)
                }));
            }
            if net_changed {
                let load = self.rules.loads.get(f.nets[0].trim());
                f.ma = load.map_or(0, |l| l.milliamps.get());
                f.rise = load.map_or(10, |l| l.rise_c.get());
                f.result.clear();
            }
            let names = f.nets.each_ref().map(|s| s.trim().to_owned());
            let inspect = ui.button(tr!("Check lengths and GND (1 mm)")).clicked();
            let load = ui
                .collapsing(tr!("Power load"), |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut f.ma)
                                .range(0..=100000)
                                .suffix(" mA"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut f.rise)
                                .range(1..=150)
                                .suffix(" °C rise"),
                        );
                    });
                    ui.label(tr!("0 mA removes the limit"));
                    ui.button(tr!("Apply current limit")).clicked()
                })
                .body_returned
                .unwrap_or_default();
            let (ma, rise) = (f.ma, f.rise);
            ui.label(tr!("Pair centreline (x y in mm, blank for automatic)"));
            ui.add(
                egui::TextEdit::multiline(&mut f.spine)
                    .desired_rows(3)
                    .desired_width(190.),
            );
            let pair = if ui.button(tr!("Preview matched pair")).clicked() {
                Some((|| {
                    let mut spine = Vec::new();
                    for line in f.spine.lines() {
                        let xy: Vec<_> = line
                            .split_whitespace()
                            .map(coord)
                            .collect::<Result<_, _>>()?;
                        spine.push(xy.try_into().map_err(|_| vec!["expected x y".to_owned()])?);
                    }
                    Ok(crate::signal::Pair {
                        nets: names.clone(),
                        layer: f.layer,
                        spine,
                        width: coord(&f.width)?,
                        gap: coord(&f.gap)?,
                        tolerance: Some(Nm::new(1000)),
                    })
                })())
            } else {
                None
            };
            if inspect {
                let list: Vec<_> = names
                    .iter()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .collect();
                action = Some(self.signal_report(&list, Nm::new(1_000_000)));
            }
            if load {
                let name = names[0].as_str();
                action = Some(self.net_named(name).map(|_| {
                    if let Some(milliamps) = std::num::NonZeroU32::new(ma) {
                        self.rules.loads.insert(
                            name.into(),
                            copperweft_rules::Load {
                                milliamps,
                                rise_c: std::num::NonZeroU16::new(rise.max(1)).unwrap(),
                            },
                        );
                    } else {
                        self.rules.loads.remove(name);
                    }
                    self.proposal = None;
                    self.invalidate_drc();
                    let rules = self.rules.board_rules(&self.board);
                    self.extra_edits += 1;
                    serde_json::json!({"net":name,"load_width":rules.load_widths.get(name)})
                }));
            }
            if let Some(pair) = pair {
                action = Some(
                    pair.and_then(|p| self.preview_fanout(Fanout::with_pair(p)))
                        .map(|tracks| serde_json::json!({"tracks":tracks})),
                );
            }
            if let Some(result) = action {
                self.board_tools.result = match result {
                    Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                    Err(e) => e.join("\n"),
                };
            }
            if !self.board_tools.result.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("report")
                    .max_height(170.)
                    .show(ui, |ui| {
                        ui.label(&self.board_tools.result);
                    });
            }
        });
    }

    fn preview_fanout(&mut self, batch: Fanout) -> Result<usize, Vec<String>> {
        let set = self.fanout_changes(batch)?;
        let count = set.len();
        self.proposal = Some(Proposal::new(&self.board, set, 0));
        Ok(count)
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
            self.status = match batch.and_then(|b| self.preview_fanout(b)) {
                Ok(count) => tr!("Proposal: {count} changes", count = count),
                Err(why) => why.join("\n"),
            };
        });
    }
}
