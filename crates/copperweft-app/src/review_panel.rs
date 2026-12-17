//! On-demand snapshots of the same checks used for fabrication.
use crate::{App, theme};
use copperweft_geom::Point;
use copperweft_i18n::tr;
use copperweft_model::CopperLayer;
use eframe::egui;

pub(crate) enum Panel {
    Report(Report),
}

#[derive(Default)]
pub(crate) struct Report {
    summary: Vec<String>,
    rows: Vec<(String, Option<Point>, Option<CopperLayer>)>,
}
impl Report {
    fn show(&self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Production checks"));
        if self.summary.is_empty() {
            ui.colored_label(theme::OK, tr!("No production blockers"));
        } else {
            ui.colored_label(theme::DANGER, self.summary.join("  ·  "));
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(ui.ctx().content_rect().height() * 0.48)
            .show(ui, |ui| {
                for (i, (line, at, layer)) in self.rows.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal_top(|ui| {
                            if let Some(at) = at
                                && ui.button(tr!("Locate")).clicked()
                            {
                                app.view3d.on = false;
                                if let Some(layer) = layer
                                    && app.board.stackup.has(*layer)
                                {
                                    app.editor.move_to_layer(*layer);
                                    app.hidden_layers.retain(|l| l != layer);
                                }
                                app.focus_mark = Some(*at);
                                app.look_at(*at);
                                app.status = line.clone();
                                ui.close_kind(egui::UiKind::Modal);
                            }
                            ui.add(egui::Label::new(line).wrap());
                        });
                    });
                }
            });
        if ui.button(tr!("Close report")).clicked() {
            ui.close_kind(egui::UiKind::Modal);
        }
    }
}

impl App {
    pub(crate) fn show_review_panel(&mut self, ctx: &egui::Context) {
        let Some(mut panel) = self.review_panel.take() else {
            return;
        };
        if self.locked() {
            return;
        }
        let response = egui::Modal::new("board-review".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 62.).clamp(180., 610.));
            match &mut panel {
                Panel::Report(report) => report.show(self, ui),
            }
        });
        if !response.should_close() {
            self.review_panel = Some(panel);
        }
    }

    pub(crate) fn open_production_checks(&mut self) {
        self.refill_zones();
        let (items, drc) = self.drc_report();
        let opens = copperweft_drc::ratsnest(&items);
        let blockers =
            self.fab_blockers(&drc, opens.len(), crate::board_tools::FabMode::Production);
        let mut out = Report::default();
        let part = |r: &str| self.board.component_by_reference(r).map(|(_, c)| c.at);
        let placement = self.placement_checks(true);
        for entry in blockers {
            let rule = entry["rule"].as_str().unwrap_or_default();
            let title = format!("{} × {}", rule.replace('_', " "), entry["count"]);
            out.summary.push(title.clone());
            if let Some(parts) = placement[rule].as_array() {
                for r in parts.iter().filter_map(|v| v.as_str()) {
                    out.rows.push((
                        format!("{rule} · {r}"),
                        part(r.split(" and ").next().unwrap_or(r)),
                        None,
                    ));
                }
            }
        }
        for v in drc.errors() {
            if v.constraint == "unconnected" && !opens.is_empty() {
                continue;
            }
            out.rows
                .push((v.message.clone(), Some(v.location), v.layer));
        }
        for (a, b) in opens {
            let name = self
                .net_under(a)
                .and_then(|id| self.board.netlist.get(id))
                .map_or("", |n| &n.name);
            out.rows.push((
                format!("{name}  ({}, {}) → ({}, {})", a.x, a.y, b.x, b.y),
                Some(a),
                None,
            ));
        }
        for (id, v) in self.board.vias.iter() {
            if let Some(reason) = self.rules.fab.via_process_issue(&self.board.stackup, v) {
                out.rows.push((
                    format!(
                        "via#{id} · {reason} · L{}–L{} · Ø {}",
                        u16::from(v.from.0) + 1,
                        u16::from(v.to.0) + 1,
                        v.drill
                    ),
                    Some(v.at),
                    Some(v.from),
                ));
            }
        }
        let circuit = !self.symbols.is_empty() || !self.schematic.is_empty();
        if circuit {
            let erc = copperweft_circuit::check(
                &self.board.netlist,
                |r| self.symbol_of(r),
                &self.settings.erc,
            );
            for v in erc.errors() {
                out.rows.push((
                    v.to_string(),
                    v.pins.iter().find_map(|p| self.pin_position(p)),
                    None,
                ));
            }
        }
        let mut missing = std::collections::BTreeSet::new();
        for n in self.board.netlist.nets() {
            for p in &n.pins {
                let r = &p.pin.reference;
                if circuit && self.symbol_of(r).is_none() && missing.insert(r) {
                    out.rows
                        .push((format!("missing symbol · {r}"), part(r), None));
                }
                if !self
                    .board
                    .component_by_reference(r)
                    .and_then(|(_, c)| self.board.footprint_of(c))
                    .is_some_and(|fp| {
                        fp.pads
                            .iter()
                            .any(|pad| pad.kind.is_connectable() && pad.name == p.pin.pad)
                    })
                {
                    out.rows
                        .push((format!("missing pad · {}", p.pin), part(r), None));
                }
            }
        }
        for p in self.pin_issues() {
            let r = p["reference"].as_str().unwrap_or_default();
            out.rows.push((
                format!("{}.{} · {}", r, p["pad"], p["error"]),
                part(r),
                None,
            ));
        }
        if self.rules.require_quotes {
            for b in self.bom_issues() {
                out.rows.push((
                    format!("BOM · {} · {}", b["references"], b["errors"]),
                    b["references"][0].as_str().and_then(part),
                    None,
                ));
            }
        }
        for row in self.power_report() {
            if matches!(
                row["issue"].as_str(),
                Some("unknown_net" | "no_routing_width")
            ) || (self.rules.require_power_loads && row["issue"] == "missing_load")
            {
                out.rows
                    .push((format!("{} · {}", row["net"], row["issue"]), None, None));
            }
        }
        for row in self.signal_issues() {
            out.rows.push((
                format!("{} · {}", row["group"]["nets"], row["errors"]),
                None,
                None,
            ));
        }
        self.review_panel = Some(Panel::Report(out));
    }
}
