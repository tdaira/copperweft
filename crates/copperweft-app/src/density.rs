use crate::{App, theme};
use copperweft_i18n::tr;
use copperweft_rules::JlcDensity;
use eframe::egui;
pub(crate) struct Density(pub(crate) JlcDensity);
impl App {
    pub(crate) fn reset_stack_approval(&mut self) {
        let fab = &mut self.rules.fab;
        fab.clear_via_approval();
        if let Some(d) = fab.jlc_density {
            if d.supports(&self.board.stackup) {
                let base = d.profile();
                fab.microvia_aspect_milli = base.microvia_aspect_milli;
                fab.partial_aspect_milli = base.partial_aspect_milli;
            } else {
                fab.jlc_density = None;
                fab.name = crate::Rules::CUSTOM_FAB.into();
                fab.auto_via_spans.clear();
                fab.microvia_drill = None;
            }
            self.rules.name_fab();
        }
    }
    pub(crate) fn apply_density(&mut self, d: JlcDensity) -> Result<(), Vec<String>> {
        if !d.supports(&self.board.stackup) {
            return Err(vec![
                tr!("Unsupported layer count or copper thickness").to_owned(),
            ]);
        }
        let profile = d.profile();
        if profile != self.rules.fab {
            self.rules.fab = profile;
            self.sync_rule_fields();
            self.refill_zones();
            self.invalidate_drc();
            self.proposal = None;
            self.extra_edits += 1;
        }
        Ok(())
    }
}
impl Density {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("JLCPCB limits"));
        ui.label(format!(
            "FR-4 · ≤ 1 oz · {} L",
            app.board.stackup.copper_count()
        ));
        ui.horizontal_wrapped(|ui| {
            for (d, name) in JlcDensity::ALL.into_iter().zip([
                tr!("Conservative"),
                tr!("Standard density"),
                tr!("High density"),
                "HDI",
            ]) {
                ui.selectable_value(&mut self.0, d, name);
            }
        });
        let mut f = self.0.profile();
        egui::Grid::new("dimensions").striped(true).show(ui, |ui| {
            for (label, v) in [
                (tr!("Minimum track width"), f.min_track_width),
                (tr!("Minimum clearance"), f.min_clearance),
                (tr!("Minimum drill"), f.min_drill),
                (tr!("Minimum annular ring"), f.min_annular_ring),
                (tr!("Hole-to-hole spacing"), f.min_hole_to_hole),
                (tr!("Via drill to track"), f.min_via_to_track),
                (tr!("Edge clearance"), f.min_edge_clearance),
                (tr!("ENIG for round pads ≤"), f.enig_up_to),
            ] {
                ui.label(label);
                ui.label(v.to_string());
                ui.end_row();
            }
            if let Some(drill) = f.microvia_drill {
                ui.label(tr!("Microvia drill"));
                ui.label(format!("{drill} · ≤ 1:1"));
                ui.end_row();
            }
        });
        ui.add_enabled(
            false,
            egui::Checkbox::new(
                &mut f.filled_capped_vias,
                tr!("Filled and copper-capped vias (via-in-pad)"),
            ),
        );
        ui.colored_label(theme::WARN,tr!("Replaces fab settings and resets via approvals. Routing dimensions and existing copper stay unchanged."));
        let ok = self.0.supports(&app.board.stackup);
        if !ok {
            ui.colored_label(
                theme::DANGER,
                tr!("Unsupported layer count or copper thickness"),
            );
        }
        ui.horizontal(|ui| {
            if (ui
                .add_enabled(ok, theme::primary(tr!("Apply limits")))
                .clicked()
                && app.apply_density(self.0).is_ok())
                || ui.button(tr!("Cancel")).clicked()
            {
                ui.close_kind(egui::UiKind::Modal);
            }
            ui.hyperlink_to(
                "JLCPCB ↗",
                if self.0 == JlcDensity::Hdi {
                    "https://jlcpcb.com/help/article/hdi-pcb-capabilities-faq"
                } else {
                    "https://jlcpcb.com/capabilities/pcb-capabilities"
                },
            );
        });
    }
}
