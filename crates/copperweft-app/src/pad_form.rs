use crate::{App, review_panel::Panel, theme};
use copperweft_edit::{Change, ChangeSet};
use copperweft_i18n::tr;
use copperweft_model::{Author, FootprintId, Pad};
use copperweft_units::{Nm, Unit};
use eframe::egui;

pub(crate) struct Pads {
    fp: FootprintId,
    index: usize,
    mask: bool,
    paste: bool,
    mm: [String; 2],
    error: String,
}
impl App {
    pub(crate) fn open_pads(&mut self) {
        if let Some(c) = self.selected_part()
            && let Some(p) = self.board.footprint_of(c).and_then(|fp| fp.pads.first())
        {
            self.review_panel = Some(Panel::Pads(Pads::new(c.footprint, 0, p)));
        }
    }
}
impl Pads {
    fn new(fp: FootprintId, index: usize, p: &Pad) -> Self {
        Self {
            fp,
            index,
            mask: !p.no_mask,
            paste: !p.no_paste,
            mm: [p.mask_expansion, p.paste_expansion]
                .map(|x| x.map(crate::millimetres).unwrap_or_default()),
            error: String::new(),
        }
    }
    fn margin(&self, i: usize, p: &Pad, enabled: bool) -> Result<Option<Nm>, String> {
        if self.mm[i].trim().is_empty() {
            return Ok(None);
        }
        let invalid = || tr!("Invalid margin or empty opening").to_owned();
        if self.mm[i].contains(',') {
            return Err(invalid());
        }
        let m = Nm::parse(self.mm[i].trim(), Unit::Mm).map_err(|_| invalid())?;
        if m.as_nm().unsigned_abs() > 1_000_000 {
            return Err(invalid());
        }
        if enabled
            && m < Nm::ZERO
            && copperweft_geom::offset(
                &[copperweft_geom::Polygon::new(if i == 1 {
                    p.paste_outline(copperweft_geom::Transform::IDENTITY, Nm::new(2000))
                } else {
                    p.shape.outline(Nm::new(2000))
                })],
                m,
                copperweft_geom::JoinStyle::CLEARANCE,
            )
            .is_empty()
        {
            return Err(invalid());
        }
        Ok(Some(m))
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let Some(fp) = app.board.footprints.get(self.fp) else {
            ui.close();
            return;
        };
        let refs = app
            .board
            .components
            .values()
            .filter(|c| c.footprint == self.fp)
            .map(|c| c.reference.as_str())
            .collect::<Vec<_>>();
        ui.heading(tr!("Pad openings"));
        ui.label(format!("{} · {}", tr!("Shared footprint"), fp.name));
        egui::ScrollArea::vertical().max_height(56.).show(ui, |ui| {
            ui.label(refs.join(", "));
        });
        let Some(p) = fp.pads.get(self.index) else {
            ui.close();
            return;
        };
        let label =
            |i: usize, p: &Pad| format!("#{}   {}   ({}, {})", i + 1, p.name, p.at.x, p.at.y);
        let initial = Self::new(self.fp, self.index, p);
        let dirty =
            self.mask != initial.mask || self.paste != initial.paste || self.mm != initial.mm;
        ui.add_enabled_ui(!dirty, |ui| {
            egui::ComboBox::from_id_salt("pad")
                .selected_text(label(self.index, p))
                .show_ui(ui, |ui| {
                    for (i, p) in fp.pads.iter().enumerate() {
                        if ui.selectable_label(i == self.index, label(i, p)).clicked() {
                            *self = Self::new(self.fp, i, p);
                        }
                    }
                });
        });
        if dirty {
            ui.label(tr!("Apply or cancel before switching pads"));
        }
        let p = fp.pads[self.index].clone();
        let smd = p.kind.drill().is_none();
        ui.separator();
        ui.label(tr!("Margin in mm (blank for default)"));
        egui::Grid::new("openings")
            .min_col_width(145.)
            .show(ui, |ui| {
                ui.checkbox(&mut self.mask, tr!("Mask opening"));
                ui.add_enabled(
                    self.mask,
                    egui::TextEdit::singleline(&mut self.mm[0])
                        .hint_text("± mm")
                        .desired_width(140.),
                );
                ui.end_row();
                if smd {
                    let mut label = tr!("Paste opening").to_string();
                    if let Some(ratio) = p.paste_ratio_ppm {
                        label.push_str(&format!(" ({:+}%)", f64::from(ratio) / 10_000.0));
                    }
                    ui.checkbox(&mut self.paste, label);
                    ui.add_enabled(
                        self.paste,
                        egui::TextEdit::singleline(&mut self.mm[1])
                            .hint_text("± mm")
                            .desired_width(140.),
                    );
                    ui.end_row();
                }
            });
        ui.colored_label(theme::DANGER, &self.error);
        ui.horizontal(|ui| {
            if ui.add(theme::primary(tr!("Apply openings"))).clicked() {
                let change = || -> Result<_, String> {
                    Ok(Change::SetOpenings {
                        footprint: self.fp,
                        index: self.index,
                        mask: self.margin(0, &p, self.mask)?,
                        paste: if smd {
                            self.margin(1, &p, self.paste)?
                        } else {
                            p.paste_expansion
                        },
                        local_openings: true,
                        no_mask: !self.mask,
                        no_paste: !self.paste,
                    })
                };
                match change().and_then(|change| {
                    app.editor
                        .apply_changes(
                            &mut app.board,
                            &ChangeSet::new(tr!("Pad openings"), Author::Human).with(change),
                        )
                        .map_err(|e| e.to_string())
                }) {
                    Ok(()) => {
                        app.invalidate_drc();
                        app.proposal = None;
                        ui.close_kind(egui::UiKind::Modal);
                    }
                    Err(e) => self.error = e,
                }
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
        });
    }
}
