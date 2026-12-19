//! On-demand snapshots of the same checks used for fabrication.
use crate::{App, theme};
use copperweft_geom::Point;
use copperweft_i18n::tr;
use copperweft_model::CopperLayer;
use eframe::egui;

pub(crate) enum Panel {
    Pads(crate::pad_form::Pads),
    Spans(crate::via_form::Spans),
    Signals(crate::signal_form::Signals),
    Power(crate::power_form::Power),
    Tables(crate::pin_form::Tables),
    Fit(crate::mechanical::Fit),
    Receipt(Receipt),
    Preview(crate::review_panel::Preview),
    Volumes(crate::mechanical::Volumes),
    Density(Box<crate::density::Density>),
    Lcsc(crate::lcsc::Parts),
    Mouser(crate::mouser::Estimate),
    Report(Report),
    Running(std::sync::mpsc::Receiver<Report>),
}

pub(crate) type Finding = (String, Option<Point>, Option<CopperLayer>);
#[derive(Default)]
pub(crate) struct Report {
    warnings: usize,
    warnings_only: bool,
    filter: String,
    summary: Vec<String>,
    rows: Vec<Finding>,
}
impl Report {
    fn add_warnings<'a>(
        &mut self,
        warnings: impl IntoIterator<Item = &'a copperweft_drc::Violation>,
    ) {
        for v in warnings {
            let layer = v
                .layer
                .map_or_else(String::new, |l| format!("L{} · ", l.0 + 1));
            self.rows.push((
                format!("⚠ {} · {layer}{}", v.constraint, v.message),
                Some(v.location),
                v.layer,
            ));
            self.warnings += 1;
        }
    }
    fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        if self.warnings_only {
            ui.heading("DRC");
        } else {
            ui.heading(tr!("Production checks"));
            if self.summary.is_empty() {
                ui.colored_label(theme::OK, tr!("No production blockers"));
            } else {
                ui.colored_label(theme::DANGER, self.summary.join("  ·  "));
            }
        }
        if self.warnings > 0 {
            ui.colored_label(theme::WARN, tr!("Warnings {count}", count = self.warnings));
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text(tr!("Filter by rule, layer or item"))
                    .desired_width(330.),
            );
        }
        let query = self.filter.trim().to_lowercase();
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(ui.ctx().content_rect().height() * 0.48)
            .show(ui, |ui| {
                for (i, (line, at, layer)) in self.rows.iter().enumerate() {
                    if !query.is_empty() && !line.to_lowercase().contains(&query) {
                        continue;
                    }
                    ui.push_id(i, |ui| {
                        ui.horizontal_top(|ui| {
                            if let Some(at) = at
                                && ui.button(tr!("Locate")).clicked()
                            {
                                app.locate_check(*at, *layer);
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
    pub(crate) fn show_warnings(&mut self) {
        let mut report = Report {
            warnings_only: true,
            ..Default::default()
        };
        report.add_warnings(&self.drc.warnings);
        self.review_panel = Some(Panel::Report(report));
    }
    pub(crate) fn locate_check(&mut self, at: Point, layer: Option<CopperLayer>) {
        self.view3d.on = false;
        if let Some(layer) = layer
            && self.board.stackup.has(layer)
        {
            self.editor.move_to_layer(layer);
            self.hidden_layers.retain(|l| *l != layer);
        }
        self.focus_mark = Some(at);
        self.look_at(at);
    }
    pub(crate) fn show_review_panel(&mut self, ctx: &egui::Context) {
        let Some(mut panel) = self.review_panel.take() else {
            return;
        };
        if self.locked() {
            return;
        }
        if let Panel::Running(rx) = &panel {
            match rx.try_recv() {
                Ok(report) => panel = Panel::Report(report),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
                Err(_) => {
                    self.status = tr!("Check interrupted").into();
                    return;
                }
            }
        }
        let response = egui::Modal::new("board-review".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 62.).clamp(180., 610.));
            match &mut panel {
                Panel::Running(_) => {
                    ui.heading(tr!("Production checks"));
                    ui.spinner();
                    if ui.button(tr!("Close report")).clicked() {
                        ui.close();
                    }
                }
                Panel::Pads(form) => form.show(self, ui),
                Panel::Spans(form) => form.show(self, ui),
                Panel::Signals(form) => form.show(self, ui),
                Panel::Power(form) => form.show(self, ui),
                Panel::Tables(form) => form.show(self, ui),
                Panel::Fit(form) => form.show(self, ui),
                Panel::Receipt(receipt) => receipt.show(ui),
                Panel::Preview(form) => form.show(self, ui),
                Panel::Volumes(form) => form.show(self, ui),
                Panel::Density(form) => form.show(self, ui),
                Panel::Lcsc(form) => form.show(self, ui),
                Panel::Mouser(form) => form.show(self, ui),
                Panel::Report(report) => report.show(self, ui),
            }
        });
        if !response.should_close()
            || (!response.response.should_close()
                && (matches!(&panel,Panel::Tables(t) if t.dirty(self))
                    || matches!(
                        &panel,
                        Panel::Volumes(_) | Panel::Lcsc(_) | Panel::Mouser(_)
                    )))
        {
            self.review_panel = Some(panel);
        }
    }

    pub(crate) fn open_production_checks(&mut self) {
        let (board, rules, settings, symbols, schematic) = (
            self.board.clone(),
            self.rules.clone(),
            self.settings.clone(),
            self.symbols.clone(),
            self.schematic.clone(),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut trial = Self::with(board, None, String::new());
            trial.rules = rules;
            trial.settings = settings;
            trial.symbols = symbols;
            trial.schematic = schematic;
            let _ = tx.send(trial.production_report());
        });
        self.review_panel = Some(Panel::Running(rx));
    }
    fn production_report(&mut self) -> Report {
        self.refill_zones();
        let (items, drc) = self.drc_report();
        let opens = copperweft_drc::named_ratsnest(&items);
        let mut counts = std::collections::BTreeMap::new();
        let mut out = Report::default();
        if self.board.outline.is_empty() {
            counts.insert("no_outline", 1);
        }
        if !opens.is_empty() {
            counts.insert("unrouted", opens.len());
        }
        for v in drc.errors() {
            if v.constraint == "unconnected" && !opens.is_empty() {
                continue;
            }
            *counts.entry(v.constraint).or_default() += 1;
            out.rows
                .push((v.message.clone(), Some(v.location), v.layer));
        }
        for (name, a, b) in opens {
            out.rows.push((
                format!("{name}  ({}, {}) → ({}, {})", a.x, a.y, b.x, b.y),
                Some(a),
                None,
            ));
        }
        for (rule, row) in self.production_details() {
            *counts.entry(rule).or_default() += 1;
            out.rows.push(row);
        }
        out.add_warnings(drc.warnings());
        out.summary = counts
            .into_iter()
            .map(|(rule, n)| format!("{} × {n}", rule.replace('_', " ")))
            .collect();
        out
    }
    pub(crate) fn production_details(&self) -> Vec<(&'static str, Finding)> {
        let mut rows = vec![];
        let mut add = |key: &'static str, row: Finding| rows.push((key, row));
        let part = |r: &str| self.board.component_by_reference(r).map(|(_, c)| c.at);
        if let Some(d) = self.rules.fab.jlc_density {
            let stack = &self.board.stackup;
            if !d.supports(stack) {
                add(
                    "jlc_stack",
                    (
                        tr!("Unsupported layer count or copper thickness").into(),
                        None,
                        None,
                    ),
                );
            }
            if d == copperweft_rules::JlcDensity::Hdi
                && !(if stack.copper_count() == 4 {
                    500000
                } else {
                    600000
                }..=3000000)
                    .contains(&stack.total_thickness().as_nm())
            {
                add(
                    "hdi_thickness",
                    (format!("HDI · {}", stack.total_thickness()), None, None),
                );
            }
        }
        let placement = self.placement_checks(true);
        for rule in [
            "unplaced",
            "outside_board",
            "overlapping",
            "in_antenna_strip",
        ] {
            for r in placement[rule]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
            {
                add(
                    rule,
                    (
                        format!("{rule} · {r}"),
                        part(r.split(" and ").next().unwrap_or(r)),
                        None,
                    ),
                );
            }
        }
        for (id, v) in self.board.vias.iter() {
            if let Some(reason) = self.rules.fab.via_process_issue(&self.board.stackup, v) {
                add(
                    reason,
                    (
                        format!(
                            "via#{id} · {reason} · L{}–L{} · Ø {}",
                            u16::from(v.from.0) + 1,
                            u16::from(v.to.0) + 1,
                            v.drill
                        ),
                        Some(v.at),
                        Some(v.from),
                    ),
                );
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
                add(
                    "erc",
                    (
                        v.to_string(),
                        v.pins.iter().find_map(|p| self.pin_position(p)),
                        None,
                    ),
                );
            }
        }
        let mut missing = std::collections::BTreeSet::new();
        for n in self.board.netlist.nets() {
            for p in &n.pins {
                let r = &p.pin.reference;
                if circuit && self.symbol_of(r).is_none() && missing.insert(r) {
                    add(
                        "missing_symbol",
                        (format!("missing symbol · {r}"), part(r), None),
                    );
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
                    add(
                        "missing_pad",
                        (format!("missing pad · {}", p.pin), part(r), None),
                    );
                }
            }
        }
        for p in self.pin_issues() {
            let r = p["reference"].as_str().unwrap_or_default();
            add(
                "datasheet",
                (
                    format!("{}.{} · {}", r, p["pad"], p["error"]),
                    part(r),
                    None,
                ),
            );
        }
        if self.rules.require_quotes {
            for b in self.bom_issues() {
                add(
                    "bom",
                    (
                        format!("BOM · {} · {}", b["references"], b["errors"]),
                        b["references"][0].as_str().and_then(part),
                        None,
                    ),
                );
            }
        }
        for row in self.power_report() {
            if matches!(
                row["issue"].as_str(),
                Some("unknown_net" | "no_routing_width")
            ) || (self.rules.require_power_loads && row["issue"] == "missing_load")
            {
                add(
                    if row["issue"] == "missing_load" {
                        "missing_power_load"
                    } else {
                        "invalid_power_load"
                    },
                    (format!("{} · {}", row["net"], row["issue"]), None, None),
                );
            }
        }
        for row in self.signal_issues() {
            add(
                "signal_group",
                (
                    format!("{} · {}", row["group"]["nets"], row["errors"]),
                    None,
                    None,
                ),
            );
        }
        rows
    }
}

pub(crate) struct Preview {
    path: String,
    result: Option<(bool, String)>,
}
impl Preview {
    pub(crate) fn new(app: &App) -> Self {
        let path = app
            .path
            .as_ref()
            .and_then(|p| {
                p.file_stem()
                    .and_then(|n| n.to_str())
                    .map(|n| p.with_file_name(format!("{n}-preview")))
            })
            .and_then(|p| std::path::absolute(p).ok())
            .and_then(|p| p.into_os_string().into_string().ok())
            .unwrap_or_default();
        Self { path, result: None }
    }
    fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Fabrication preview"));
        ui.colored_label(
            theme::WARN,
            tr!("Preview only. Do not manufacture. Use a separate folder."),
        );
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.path)
                    .desired_width(f32::INFINITY)
                    .hint_text(tr!("Absolute folder path")),
            )
            .changed()
        {
            self.result = None;
        }
        let dir = std::path::Path::new(&self.path);
        if ui.button(tr!("Write preview")).clicked() {
            self.result = Some(match preview_target(app, dir) {
                Ok(()) => app.export_status(dir, crate::board_tools::FabMode::Preview),
                Err(e) => (false, e),
            });
        }
        if let Some((ok, s)) = &self.result {
            ui.colored_label(if *ok { theme::OK } else { theme::DANGER }, s);
        }
        if ui.button(tr!("Close report")).clicked() {
            ui.close_kind(egui::UiKind::Modal);
        }
    }
}

fn resolved(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let path = std::path::absolute(path)?;
    for ancestor in path.ancestors() {
        if ancestor.try_exists()? {
            let real = ancestor
                .canonicalize()?
                .join(path.strip_prefix(ancestor).expect("ancestor"));
            if cfg!(any(target_os = "macos", windows))
                && let Some(s) = real.to_str()
            {
                return Ok(s.to_lowercase().into());
            }
            return Ok(real);
        }
    }
    Err(std::io::ErrorKind::NotFound.into())
}
fn preview_target(app: &App, dir: &std::path::Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err(tr!("Absolute folder path").into());
    }
    if dir
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(tr!("Remove parent steps (..)").into());
    }
    let dir = resolved(dir).map_err(|e| e.to_string())?;
    if dir.file_name().is_none() {
        return Err(tr!("Choose a folder below the root").into());
    }
    for target in std::iter::once(app.fab_dir()).chain(app.fab_chosen.clone()) {
        let p = resolved(&target).map_err(|e| e.to_string())?;
        if dir.starts_with(&p) || p.starts_with(&dir) {
            return Err(tr!("Overlaps the production folder").into());
        }
    }
    Ok(())
}

pub(crate) struct Receipt {
    pub folder: String,
    pub report: copperweft_fab::export::ExportReport,
    pub warnings: usize,
}
impl Receipt {
    fn show(&self, ui: &mut egui::Ui) {
        ui.heading(tr!("Fabrication files"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("Copy folder path")).clicked() {
                ui.ctx().copy_text(self.folder.clone());
            }
            ui.colored_label(
                if self.warnings > 0 {
                    theme::WARN
                } else {
                    theme::OK
                },
                tr!("DRC warnings {count}", count = self.warnings),
            );
        });
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 210.).max(100.))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(tr!(
                        "Wrote {count} files to {dir}",
                        dir = self.folder,
                        count = self.report.files.len()
                    ))
                    .wrap()
                    .selectable(true),
                );
                if let Some(s) = &self.report.cleanup_warning {
                    ui.colored_label(theme::WARN, s);
                }
                let omitted = &self.report.legend_omissions;
                if !omitted.is_empty() {
                    ui.separator();
                    ui.colored_label(
                        theme::WARN,
                        format!(
                            "{} ({}) · JLCPCB-legend.txt",
                            tr!("Silkscreen omissions"),
                            omitted.len()
                        ),
                    );
                    for line in omitted {
                        ui.add(egui::Label::new(line).wrap().selectable(true));
                    }
                }
            });
        if ui.button(tr!("Close report")).clicked() {
            ui.close();
        }
    }
}
