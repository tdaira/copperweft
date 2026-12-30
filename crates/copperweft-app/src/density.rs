pub(crate) mod presets;
use crate::layout::StackSpec;
use crate::{App, theme};
use copperweft_i18n::tr;
use copperweft_model::Stackup;
use copperweft_rules::FabProfile;
use copperweft_rules::JlcDensity;
use copperweft_units::Nm;
use eframe::egui;
pub(crate) struct Density {
    stack: Stackup,
    fab: FabProfile,
    route: bool,
    place: bool,
    ai: bool,
    pub(crate) library: presets::Library,
    tab: usize,
    error: String,
}
impl App {
    pub(crate) fn reset_stack_approval(&mut self) {
        reset_for_stack(&mut self.rules.fab, &self.board.stackup);
        self.rules.name_fab();
    }
    pub(crate) fn apply_density(&mut self, d: JlcDensity) -> Result<(), Vec<String>> {
        if !d.supports(&self.board.stackup) {
            return Err(vec![
                tr!("Unsupported layer count or copper thickness").to_owned(),
            ]);
        }
        let mut rules = self.rules.clone();
        rules.fab = d.profile();
        self.install_rules(rules);
        Ok(())
    }
    fn install_rules(&mut self, rules: crate::Rules) {
        if rules != self.rules {
            self.rules = rules;
            self.rules.name_fab();
            self.sync_rule_fields();
            self.refill_zones();
            self.invalidate_drc();
            self.proposal = None;
            self.extra_edits += 1;
        }
    }
}
impl Density {
    pub(crate) fn new(app: &App) -> Self {
        Self {
            stack: app.board.stackup.clone(),
            fab: app.rules.fab.clone(),
            route: false,
            place: app.rules.place_to_fab,
            ai: app.rules.ai_use_fab,
            library: presets::Library::local(),
            tab: 0,
            error: String::new(),
        }
    }
    fn apply(&mut self, app: &mut App) -> Result<(), Vec<String>> {
        let mut fab = self.fab.clone();
        if self.stack != app.board.stackup {
            reset_for_stack(&mut fab, &self.stack);
        } else if fab != app.rules.fab {
            fab.approved_via_spans.clear();
        }
        let mut rules = app.rules.clone();
        rules.fab = fab;
        rules.place_to_fab = self.place;
        rules.ai_use_fab = self.ai;
        if self.route {
            rules.route_to_fab()?;
        }
        app.apply_stack(self.stack.clone()).map_err(|e| e.lines())?;
        app.install_rules(rules);
        Ok(())
    }
    fn limits(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("JLCPCB limits"));
        ui.horizontal_wrapped(|ui| {
            for (d, name) in JlcDensity::ALL.into_iter().zip([
                tr!("Conservative"),
                tr!("Economy (4+ layers)"),
                tr!("Standard density"),
                tr!("High density"),
                "HDI",
            ]) {
                if ui
                    .selectable_label(self.fab.jlc_density == Some(d), name)
                    .clicked()
                {
                    self.fab = d.profile();
                }
            }
            if ui
                .selectable_label(self.fab.jlc_density.is_none(), tr!("Custom process"))
                .clicked()
            {
                self.fab.jlc_density = None;
                self.fab.name = crate::Rules::CUSTOM_FAB.into();
            }
        });
        ui.separator();
        if let Some(limit) = self.fab.via_land_floor() {
            ui.label(format!("{} ≥ {limit}", tr!("Via diameter")));
        }
        egui::Grid::new("dimensions").striped(true).show(ui, |ui| {
            for (label, value) in crate::inspector::limit_names()
                .into_iter()
                .zip(crate::Rules::fab_limits(&mut self.fab))
            {
                ui.label(label);
                let mut mm = value.to_f64(copperweft_units::Unit::Mm);
                if ui
                    .add(
                        egui::DragValue::new(&mut mm)
                            .range(0.0..=100.0)
                            .max_decimals(6)
                            .speed(0.001)
                            .suffix(" mm"),
                    )
                    .changed()
                    && let Ok(n) = Nm::parse(&format!("{mm:.6}"), copperweft_units::Unit::Mm)
                {
                    *value = n;
                }
                ui.end_row();
            }
        });
        ui.checkbox(
            &mut self.fab.filled_capped_vias,
            tr!("Filled and copper-capped vias (via-in-pad)"),
        );
    }
    fn stack_fields(&mut self, ui: &mut egui::Ui) {
        let mut n = self.stack.copper_count();
        ui.horizontal(|ui| {
            ui.label(tr!("Layers"));
            if ui
                .add(egui::DragValue::new(&mut n).range(1..=Stackup::MAX_LAYERS))
                .changed()
            {
                self.stack = App::resized_stack(&self.stack, n);
                self.fab.auto_via_spans.clear();
                self.fab.approved_via_spans.clear();
            }
        });
        let mut draft = StackSpec::from(&self.stack);
        crate::dense::stack_fields(ui, &mut draft);
        if draft != StackSpec::from(&self.stack)
            && let Ok(stack) = App::stack_from(self.stack.clone(), draft)
        {
            self.stack = stack;
        }
    }
    fn automation(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.route, tr!("Set routing defaults on apply"));
        let f = &self.fab;
        egui::Grid::new("route_dimensions").show(ui, |ui| {
            for (label, n) in [
                (tr!("Track width"), f.min_track_width),
                (tr!("Clearance"), f.min_clearance),
                (tr!("Drill diameter"), f.min_drill),
                (tr!("Via diameter"), f.mechanical_land(f.min_drill)),
            ] {
                ui.label(label);
                ui.label(n.to_string());
                ui.end_row();
            }
        });
        theme::hint(ui, tr!("Larger manual role overrides are preserved."));
        ui.separator();
        ui.checkbox(
            &mut self.place,
            tr!("Respect pad margins in automatic placement"),
        );
        ui.label(format!(
            "{} · {}",
            tr!("Edge clearance"),
            placement_margin(f)
        ));
        ui.checkbox(
            &mut self.ai,
            tr!("Include manufacturing rules in AI requests"),
        );
    }
    fn vias(&mut self, ui: &mut egui::Ui) {
        let n = self.stack.copper_count();
        crate::via_form::process(ui, &mut self.fab);
        ui.strong(tr!("Router"));
        for a in 1..n {
            ui.horizontal_wrapped(|ui| {
                for b in a + 1..=n {
                    if a == 1 && b == n {
                        continue;
                    }
                    let kind = if a == 1 || b == n {
                        tr!("Blind")
                    } else {
                        tr!("Buried")
                    };
                    crate::via_form::toggle(
                        ui,
                        &mut self.fab.auto_via_spans,
                        [a, b],
                        format!("{kind} L{a}–L{b}"),
                    );
                }
            });
        }
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Manufacturing"));
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                tr!("Fabrication limits (mm)"),
                tr!("Layer stack"),
                tr!("Automation"),
                tr!("Automatic via spans"),
                tr!("My presets"),
            ]
            .into_iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.tab, i, label);
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(self.tab)
            .max_height(ui.ctx().content_rect().height() * 0.50)
            .show(ui, |ui| match self.tab {
                0 => self.limits(ui),
                1 => self.stack_fields(ui),
                2 => self.automation(ui),
                3 => self.vias(ui),
                _ => self.presets(ui),
            });
        ui.separator();
        ui.strong(format!(
            "{} · {} L · {} · {:?}",
            self.fab.name,
            self.stack.copper_count(),
            self.stack.total_thickness(),
            self.stack.finish
        ));
        ui.colored_label(
            theme::WARN,
            tr!("Approval resets on changes. Existing tracks are not rerouted."),
        );
        let ok = self.fab.jlc_density.is_none_or(|d| d.supports(&self.stack));
        if !ok {
            ui.colored_label(
                theme::DANGER,
                tr!("Unsupported layer count or copper thickness"),
            );
        }
        if !self.error.is_empty() {
            ui.colored_label(theme::DANGER, &self.error);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ok, theme::primary(tr!("Apply limits")))
                .clicked()
            {
                match self.apply(app) {
                    Ok(()) => ui.close_kind(egui::UiKind::Modal),
                    Err(e) => self.error = e.join(", "),
                }
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
            if let Some(d) = self.fab.jlc_density {
                ui.hyperlink_to(
                    "JLCPCB ↗",
                    if d == JlcDensity::Hdi {
                        "https://jlcpcb.com/help/article/hdi-pcb-capabilities-faq"
                    } else {
                        "https://jlcpcb.com/capabilities/pcb-capabilities"
                    },
                );
            }
        });
    }
}

fn placement_margin(f: &FabProfile) -> Nm {
    f.min_edge_clearance.max((f.min_clearance + Nm::new(1)) / 2)
}
impl crate::Rules {
    pub(crate) fn placement_margin(&self) -> Option<Nm> {
        self.place_to_fab.then(|| placement_margin(&self.fab))
    }
    fn route_to_fab(&mut self) -> Result<(), Vec<String>> {
        let f = &self.fab;
        if [
            f.min_track_width,
            f.min_clearance,
            f.min_drill,
            f.min_annular_ring,
        ]
        .iter()
        .any(|v| *v <= Nm::ZERO)
        {
            return Err(vec![
                tr!("Routing requires positive minima for width, clearance, drill and ring.")
                    .into(),
            ]);
        }
        self.track_width = f.min_track_width;
        self.set_clearance(f.min_clearance);
        let f = &self.fab;
        self.via_drill = f.min_drill;
        self.via_diameter = f.mechanical_land(self.via_drill);
        for p in &mut self.roles.profiles {
            for (value, min) in [
                (&mut p.track_width, self.track_width),
                (&mut p.clearance, self.clearance),
                (&mut p.via_drill, self.via_drill),
            ] {
                if let Some(n) = value {
                    *n = (*n).max(min);
                }
            }
            let min = f.mechanical_land(p.via_drill.unwrap_or(self.via_drill));
            if p.via_diameter.is_some() || min > self.via_diameter {
                p.via_diameter = Some(p.via_diameter.unwrap_or(self.via_diameter).max(min));
            }
        }
        Ok(())
    }
}

fn reset_for_stack(fab: &mut FabProfile, stack: &Stackup) {
    fab.clear_via_approval();
    if let Some(d) = fab.jlc_density {
        if d.supports(stack) {
            let base = d.profile();
            fab.microvia_aspect_milli = base.microvia_aspect_milli;
            fab.partial_aspect_milli = base.partial_aspect_milli;
        } else {
            fab.jlc_density = None;
            fab.name = crate::Rules::CUSTOM_FAB.into();
            fab.auto_via_spans.clear();
            fab.microvia_drill = None;
        }
    }
}

#[test]
fn applying_new_stack_drops_old_process_approvals() {
    let mut app = App::open(None, true);
    app.rules.fab.jlc_density = None;
    app.rules.fab.microvia_aspect_milli = Some(1200);
    app.rules.fab.approved_via_spans.push([1, 2]);
    let mut draft = Density::new(&app);
    draft.stack.dielectrics[0].thickness = Nm::new(90000);
    draft.apply(&mut app).unwrap();
    assert_eq!(app.rules.fab.microvia_aspect_milli, None);
    assert!(app.rules.fab.approved_via_spans.is_empty());
    app.apply_density(JlcDensity::Hdi).unwrap();
    let mut draft = Density::new(&app);
    draft.fab.partial_aspect_milli = Some(99999);
    draft.stack.dielectrics[0].thickness = Nm::new(80000);
    draft.apply(&mut app).unwrap();
    assert_eq!(
        app.rules.fab.partial_aspect_milli,
        JlcDensity::Hdi.profile().partial_aspect_milli
    );
}

#[test]
fn routing_follows_fine_pitch_caps_but_keeps_manual_margins() {
    let mut rules = crate::Rules::default();
    rules.set_clearance(Nm::new(150_000));
    rules.set_fine_pitch(true);
    rules.fab = JlcDensity::Dense.profile();
    let target = rules.fab.min_clearance;
    let old = rules.roles.clone();
    let expected = crate::layout::fine_pitch_policy(target);
    let idx = old
        .profiles
        .iter()
        .position(|p| {
            p.clearance == Some(rules.clearance)
                && expected.profile(p.role).unwrap().clearance == Some(target)
        })
        .unwrap();
    let mut custom = rules.clone();
    custom.roles.profiles[idx].clearance = Some(Nm::new(300_000));
    rules.route_to_fab().unwrap();
    custom.route_to_fab().unwrap();
    assert_eq!(rules.roles.profiles[idx].clearance, Some(target));
    assert_eq!(custom.roles.profiles[idx].clearance, Some(Nm::new(300_000)));
    rules.set_clearance(Nm::new(150_000));
    assert_eq!(
        rules.roles.profiles[idx].clearance,
        old.profiles[idx].clearance
    );
}

#[test]
fn economy_routing_respects_land_floor_and_larger_drills() {
    let mut rules = crate::Rules::default();
    assert!(!JlcDensity::Economy.supports(&Stackup::standard(2)));
    assert!(JlcDensity::Economy.supports(&Stackup::standard(4)));
    rules.fab = JlcDensity::Economy.profile();
    let role = &mut rules.roles.profiles[0];
    role.via_drill = Some(Nm::new(350_000));
    role.via_diameter = Some(Nm::new(400_000));
    rules.route_to_fab().unwrap();
    assert_eq!(rules.via_drill, Nm::new(200_000));
    assert_eq!(rules.via_diameter, Nm::new(450_000));
    assert_eq!(rules.roles.profiles[0].via_diameter, Some(Nm::new(500_000)));
    assert_eq!(crate::Rules::from_stored(&rules.stored()).fab, rules.fab);
}
