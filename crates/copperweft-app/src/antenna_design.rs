//! Edit a generated antenna as one operation. Trials never touch the open project.
use crate::{
    App, Rules,
    antenna::{self, AntennaSpec, Edge, Pattern},
    layout::ANTENNA_MARK,
    theme,
};
use copperweft_edit::{Change, ChangeSet};
use copperweft_geom::Point;
use copperweft_i18n::tr;
use copperweft_model::{Author, Board, TrackId};
use copperweft_rules::NetTie;
use copperweft_units::{Nm, Unit};
use eframe::egui::{self, Ui};

pub(crate) struct Designer {
    spec: AntennaSpec,
    error: Option<String>,
    tuning: bool,
    tuner: crate::fdtd::tune::Tuner,
}

fn mm(v: i64) -> Nm {
    Nm::new(v * 1_000_000)
}

pub(crate) fn existing(app: &App) -> Option<AntennaSpec> {
    let b = &app.board;
    let bounds = app.board_box()?;
    let strip = b
        .keepouts
        .values()
        .find(|k| k.provenance.is_made_with(ANTENNA_MARK))?
        .aabb();
    let edge = if strip.max().x < bounds.max().x {
        Edge::Left
    } else if strip.min().x > bounds.min().x {
        Edge::Right
    } else if strip.max().y < bounds.max().y {
        Edge::Bottom
    } else {
        Edge::Top
    };
    let vertical = matches!(edge, Edge::Left | Edge::Right);
    let along = |p: Point| if vertical { p.y } else { p.x };
    let rad = antenna::part(b, "radiating element")?;
    let arm = antenna::part(b, "feed arm")?;
    let line = antenna::part(b, "feed line")?;
    let short = antenna::part(b, "short");
    let root = *rad.points.first()?;
    let height = match edge {
        Edge::Left => strip.max().x - root.x,
        Edge::Right => root.x - strip.min().x,
        Edge::Bottom => strip.max().y - root.y,
        Edge::Top => root.y - strip.min().y,
    };
    let last = *line.points.last()?;
    let pin = b
        .netlist
        .get(line.net?)?
        .pins
        .iter()
        .map(|p| format!("{}.{}", p.pin.reference, p.pin.pad))
        .find(|pin| app.pad_of(pin).is_ok_and(|(pt, _, _)| pt == last))?;
    let ground = short.and_then(|s| b.netlist.get(s.net?)).or_else(|| {
        b.netlist
            .nets()
            .find(|n| n.role == copperweft_model::NetRole::Ground)
    });
    let branch = antenna::part(b, "secondary arm");
    Some(AntennaSpec {
        branch_length: branch
            .and_then(|t| Some(t.points.first()?.distance(*t.points.last()?)))
            .unwrap_or(mm(7)),
        pattern: if short.is_some() {
            Pattern::InvertedF
        } else if branch.is_some() {
            Pattern::BranchedMonopole
        } else if rad.points.len() == 6 {
            Pattern::Meander
        } else if rad.points.len() > 2 {
            Pattern::FoldedMonopole
        } else {
            Pattern::InvertedL
        },
        edge,
        short_at: along(root),
        toward_positive: along(*rad.points.get(1)?) > along(root),
        strip: if vertical {
            strip.width()
        } else {
            strip.height()
        },
        height,
        length: rad
            .points
            .windows(2)
            .fold(Nm::ZERO, |n, p| n + p[0].distance(p[1])),
        feed_gap: if short.is_some() {
            (along(*arm.points.first()?) - along(root)).abs()
        } else {
            let gap = app.antenna_clearance(
                &b.netlist.get(line.net?)?.name,
                ground.map_or("GND", |n| n.name.as_str()),
            );
            (rad.width * 2).max(rad.width + gap)
        },
        width: rad.width,
        feed_width: line.width,
        feed_to: pin,
        ground_vias: if short.is_some() {
            b.vias
                .values()
                .filter(|v| v.provenance.is_made_with(ANTENNA_MARK))
                .count()
        } else {
            2
        },
        ground_net: ground.map_or_else(|| "GND".into(), |n| n.name.clone()),
        source: "Copperweft antenna editor".into(),
    })
}

impl Designer {
    pub(crate) fn pause(&mut self) {
        self.tuner.cancel();
    }

    fn new(app: &App) -> Self {
        let spec = existing(app).unwrap_or_else(|| AntennaSpec {
            pattern: Pattern::InvertedF,
            branch_length: mm(7),
            edge: Edge::Left,
            strip: mm(7),
            height: mm(5),
            length: mm(19),
            width: mm(1),
            short_at: app.board_box().map_or(Nm::ZERO, |b| b.min().y + mm(3)),
            toward_positive: true,
            feed_width: Nm::new(300_000),
            feed_gap: mm(2),
            ground_net: "GND".into(),
            ground_vias: 2,
            source: "Copperweft antenna editor".into(),
            feed_to: String::new(),
        });
        Self {
            spec,
            error: None,
            tuning: false,
            tuner: Default::default(),
        }
    }
    fn form(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let old = self.spec.clone();
        let s = &mut self.spec;
        ui.horizontal_wrapped(|ui| {
            for (pattern, label) in [
                (Pattern::InvertedF, tr!("Inverted F")),
                (Pattern::InvertedL, tr!("Inverted L")),
                (Pattern::FoldedMonopole, tr!("Folded monopole")),
                (Pattern::BranchedMonopole, tr!("Branched monopole")),
                (Pattern::Meander, tr!("Meander")),
            ] {
                if ui.selectable_label(s.pattern == pattern, label).clicked() {
                    let dir = if s.toward_positive { 1 } else { -1 };
                    if s.pattern == Pattern::InvertedF {
                        s.length -= s.feed_gap;
                        s.short_at += s.feed_gap * dir;
                    }
                    if pattern == Pattern::InvertedF {
                        s.length += s.feed_gap;
                        s.short_at -= s.feed_gap * dir;
                    }
                    s.pattern = pattern;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr!("Feed pin"));
            ui.add(
                egui::TextEdit::singleline(&mut s.feed_to)
                    .hint_text("J1.1")
                    .desired_width(86.),
            );
            ui.label("GND");
            ui.add(egui::TextEdit::singleline(&mut s.ground_net).desired_width(64.));
        });
        if !self.tuning {
            ui.horizontal_wrapped(|ui| {
                for (edge, label) in [
                    (Edge::Left, "←"),
                    (Edge::Right, "→"),
                    (Edge::Top, "↑"),
                    (Edge::Bottom, "↓"),
                ] {
                    ui.selectable_value(&mut s.edge, edge, label);
                }
                ui.checkbox(&mut s.toward_positive, tr!("Positive direction"));
            });
        }
        dimensions(ui, s, self.tuning);
        preview(ui, app, s);
        if *s != old {
            self.tuner.reset_results();
        }
        let busy = self.tuning && self.tuner.show(ui, app, s);
        if *s != old {
            self.error = None;
        }
        if let Some([a, b]) = app.antenna_global_tie() {
            ui.colored_label(
                theme::WARN,
                format!(
                    "{} · {a} ↔ {b}",
                    tr!("Global net tie will remain. Check the rules.")
                ),
            );
        }
        ui.small(tr!("Replaces the generated antenna, updates its ground tie and refills zones. Other routes stay in place."));
        if ui
            .add_enabled(
                !busy && !app.locked(),
                egui::Button::new(tr!("Apply antenna")),
            )
            .clicked()
        {
            match app.apply_antenna(s) {
                Ok(()) => return true,
                Err(msg) => self.error = Some(msg),
            }
        }
        if let Some(msg) = &self.error {
            ui.colored_label(theme::WARN, msg);
        }
        false
    }
}

fn dimensions(ui: &mut Ui, s: &mut AntennaSpec, tuning: bool) {
    egui::Grid::new("antenna dimensions")
        .num_columns(2)
        .show(ui, |ui| {
            let mut field = |label: &str, v: &mut Nm, range: std::ops::RangeInclusive<f64>| {
                ui.label(label);
                let mut value = v.to_f64(Unit::Mm);
                if ui
                    .add(
                        egui::DragValue::new(&mut value)
                            .speed(0.05)
                            .range(range)
                            .suffix(" mm")
                            .min_decimals(2),
                    )
                    .changed()
                    && let Ok(n) = Nm::parse(&format!("{value:.6}"), Unit::Mm)
                {
                    *v = n;
                }
                ui.end_row();
            };
            field(tr!("Element length"), &mut s.length, 0.1..=1000.);
            if s.pattern == Pattern::BranchedMonopole {
                field(tr!("Branch length"), &mut s.branch_length, 0.1..=1000.);
            }
            if tuning {
                return;
            }
            field(tr!("Strip width"), &mut s.strip, 0.1..=1000.);
            field(tr!("Antenna height"), &mut s.height, 0.1..=1000.);
            field(tr!("Root coordinate"), &mut s.short_at, -10000.0..=10000.);
            field(tr!("Element width"), &mut s.width, 0.01..=100.);
            field(tr!("Feed width"), &mut s.feed_width, 0.01..=100.);
            if s.pattern == Pattern::InvertedF {
                field(tr!("Feed gap"), &mut s.feed_gap, 0.01..=100.);
                ui.label(tr!("Ground vias"));
                ui.add(egui::DragValue::new(&mut s.ground_vias).range(1..=128));
                ui.end_row();
            }
        });
}
#[allow(
    clippy::cast_possible_truncation,
    reason = "Millimetres to preview pixels"
)]
fn preview(ui: &mut Ui, app: &App, s: &AntennaSpec) {
    let Some(bounds) = app.board_box() else {
        return;
    };
    let pad = app.pad_of(&s.feed_to).map_or(bounds.center(), |p| p.0);
    let plan = match antenna::plan(s, bounds, pad) {
        Ok(plan) => plan,
        Err(err) => {
            ui.colored_label(theme::WARN, err.join("\n"));
            return;
        }
    };
    let (r, p) = ui.allocate_painter(egui::vec2(ui.available_width(), 118.), egui::Sense::hover());
    let rect = r.rect.shrink(8.);
    p.rect_filled(r.rect, 5., theme::BASE);
    let paths = [
        &plan.element,
        &plan.feed_arm,
        &plan.short,
        &plan.feed_line,
        &plan.branch,
    ];
    let area = copperweft_geom::Aabb::from_points(paths.iter().flat_map(|v| v.iter().copied()));
    let scale = (rect.width() / area.width().to_f64(Unit::Mm) as f32)
        .min(rect.height() / area.height().to_f64(Unit::Mm) as f32);
    let pos = |pt: Point| {
        rect.center()
            + egui::vec2(
                (pt.x - area.center().x).to_f64(Unit::Mm) as f32,
                (area.center().y - pt.y).to_f64(Unit::Mm) as f32,
            ) * scale
    };
    for (i, path) in paths.iter().enumerate() {
        let w = if i == 3 { s.feed_width } else { s.width };
        let color = if i == 2 { theme::OK } else { theme::WARN };
        for pair in path.windows(2) {
            p.line_segment(
                [pos(pair[0]), pos(pair[1])],
                ((w.to_f64(Unit::Mm) as f32 * scale).clamp(1., 10.), color),
            );
        }
    }
    for v in plan.vias {
        p.circle_filled(pos(v), 2., theme::TEXT);
    }
    p.circle_stroke(pos(pad), 4., (1.5, theme::TEXT));
}

pub(crate) struct TieStep {
    depth: usize,
    track: TrackId,
    before: Vec<NetTie>,
    after: Vec<NetTie>,
}

impl App {
    pub(crate) fn antenna_global_tie(&self) -> Option<[String; 2]> {
        let old = antenna::generated_tie(&self.board)?;
        self.rules
            .net_ties
            .iter()
            .any(|t| t.place.is_none() && t.joins(&old.a, &old.b))
            .then_some([old.a, old.b])
    }
    pub(crate) fn antenna_panel(&mut self, ui: &mut Ui) -> bool {
        let analysis = self.view3d.fdtd.is_open();
        let tab = self.view3d.designer.as_ref().map(|p| p.tuning);
        let busy = self.view3d.fdtd.busy()
            || self
                .view3d
                .designer
                .as_ref()
                .is_some_and(|d| d.tuner.busy());
        let mut open = analysis;
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if busy {
                ui.disable();
            }
            for (tuning, label) in [
                (false, tr!("Antenna design")),
                (true, tr!("Length tuning · FDTD")),
            ] {
                if ui
                    .selectable_label(!analysis && tab == Some(tuning), label)
                    .clicked()
                {
                    self.view3d.fdtd.hide();
                    open = false;
                    if self.view3d.designer.is_none() {
                        self.view3d.designer = Some(Box::new(Designer::new(self)));
                    }
                    if let Some(p) = &mut self.view3d.designer {
                        p.tuning = tuning;
                    }
                }
            }
            if ui
                .selectable_label(analysis, tr!("Antenna · FDTD"))
                .clicked()
            {
                open = true;
            }
            if analysis || tab.is_some() {
                close = ui.button("×").clicked();
            }
        });
        if close {
            self.view3d.fdtd = Default::default();
            self.view3d.designer = None;
            return true;
        }
        if open {
            if self.view3d.designer.is_some() {
                ui.small(tr!(
                    "FDTD uses the applied board. Draft changes are excluded."
                ));
            }
            return self.view3d.fdtd.side(
                ui,
                &self.board,
                (self.editor.edits(), self.extra_edits),
                &mut self.view3d.air_mm,
            );
        }
        if self.view3d.designer.is_none() {
            return false;
        }
        if let Some(mut panel) = self.view3d.designer.take() {
            let close = egui::ScrollArea::vertical()
                .id_salt(("antenna_design", panel.tuning))
                .show(ui, |ui| panel.form(self, ui))
                .inner;
            if !close {
                self.view3d.designer = Some(panel);
            }
        }
        true
    }

    pub(crate) fn antenna_transition(&self, redo: bool) -> Option<TrackId> {
        let depth = self.editor.undo_depth() + usize::from(redo);
        self.antenna_steps
            .iter()
            .find(|s| s.depth == depth && self.board.tracks.contains(s.track) != redo)
            .map(|s| s.track)
    }
    pub(crate) fn antenna_history(&mut self, redo: bool, track: TrackId) {
        let depth = self.editor.undo_depth() + usize::from(!redo);
        if let Some(step) = self.antenna_steps.iter().find(|step| {
            step.track == track
                && step.depth == depth
                && self.board.tracks.contains(step.track) == redo
        }) {
            let (from, to) = if redo {
                (&step.before, &step.after)
            } else {
                (&step.after, &step.before)
            };
            // Do not replace rules the user has changed independently.
            for t in from.iter().filter(|t| !to.contains(t)) {
                self.rules.net_ties.retain(|x| x != t);
            }
            for t in to.iter().filter(|t| !from.contains(t)) {
                if !self.rules.net_ties.contains(t) {
                    self.rules.net_ties.push(t.clone());
                }
            }
        }
    }
    fn apply_antenna(&mut self, spec: &AntennaSpec) -> Result<(), String> {
        let (candidate, after) = trial(&self.board, &self.rules, spec)?;
        let mut set = ChangeSet::new(tr!("Apply antenna"), Author::Human);
        for id in self
            .board
            .tracks
            .ids()
            .filter(|id| !candidate.tracks.contains(*id))
        {
            set.push(Change::RemoveTrack { id });
        }
        for id in self
            .board
            .vias
            .ids()
            .filter(|id| !candidate.vias.contains(*id))
        {
            set.push(Change::RemoveVia { id });
        }
        for id in self
            .board
            .keepouts
            .ids()
            .filter(|id| !candidate.keepouts.contains(*id))
        {
            set.push(Change::RemoveKeepout { id });
        }
        let mut marker = None;
        for (&id, t) in candidate
            .tracks
            .iter()
            .filter(|(id, _)| !self.board.tracks.contains(**id))
        {
            marker = Some(id);
            set.push(Change::AddTrack {
                id: Some(id),
                track: Box::new(t.clone()),
            });
        }
        for (&id, v) in candidate
            .vias
            .iter()
            .filter(|(id, _)| !self.board.vias.contains(**id))
        {
            set.push(Change::AddVia {
                id: Some(id),
                via: Box::new(v.clone()),
            });
        }
        for (&id, k) in candidate
            .keepouts
            .iter()
            .filter(|(id, _)| !self.board.keepouts.contains(**id))
        {
            set.push(Change::AddKeepout {
                id: Some(id),
                keepout: Box::new(k.clone()),
            });
        }
        for (&id, z) in candidate.zones.iter() {
            if self.board.zones.get(id) != Some(z) {
                set.push(Change::RemoveZone { id });
                set.push(Change::AddZone {
                    id: Some(id),
                    zone: Box::new(z.clone()),
                });
            }
        }
        for (id, net) in candidate.netlist.iter() {
            if self
                .board
                .netlist
                .get(id)
                .is_some_and(|n| n.role != net.role)
            {
                set.push(Change::SetNetRole { id, role: net.role });
            }
        }
        let track = marker.ok_or("missing generated antenna")?;
        self.editor
            .apply_changes(&mut self.board, &set)
            .map_err(|e| e.to_string())?;
        let depth = self.editor.undo_depth();
        self.antenna_steps.retain(|step| step.depth < depth);
        self.antenna_steps.push(TieStep {
            depth,
            track,
            before: std::mem::replace(&mut self.rules.net_ties, after),
            after: self.rules.net_ties.clone(),
        });
        self.proposal = None;
        self.invalidate_drc();
        self.view3d.forget();
        self.status = tr!("Apply antenna").into();
        Ok(())
    }
}
pub(crate) fn trial(
    board: &Board,
    rules: &Rules,
    spec: &AntennaSpec,
) -> Result<(Board, Vec<NetTie>), String> {
    let mut app = App::with(board.clone(), None, String::new());
    app.rules = rules.clone();
    app.build_antenna(spec, false).map_err(|e| e.join("\n"))?;
    let (_, old) = crate::run_drc(board, rules);
    let (_, new) = crate::run_drc(&app.board, &app.rules);
    // Refill can move a zone violation. Match each prior error at most once.
    // Regeneration assigns new track IDs, so identify those tracks by their
    // generated part on the same net. Never excuse unrelated coincident errors.
    let same_item = |a: &copperweft_drc::ItemRef, b: &copperweft_drc::ItemRef| {
        use copperweft_drc::ItemRef;
        use copperweft_model::Id;
        if a == b {
            return true;
        }
        if let (ItemRef::Via(i), ItemRef::Via(j)) = (a, b)
            && let Some(left) = board.vias.get(Id::from_raw(*i))
            && let Some(right) = app.board.vias.get(Id::from_raw(*j))
        {
            return left.at == right.at
                && left.net == right.net
                && left.diameter == right.diameter
                && left.drill == right.drill
                && left.from == right.from
                && left.to == right.to
                && left.provenance.is_made_with(ANTENNA_MARK)
                && right.provenance.is_made_with(ANTENNA_MARK);
        }
        if let (ItemRef::Track(i), ItemRef::Track(j)) = (a, b)
            && let Some(left) = board.tracks.get(Id::from_raw(*i))
            && let Some(right) = app.board.tracks.get(Id::from_raw(*j))
            && left.net == right.net
            && left.provenance.is_made_with(ANTENNA_MARK)
            && right.provenance.is_made_with(ANTENNA_MARK)
            && let Some(l) = left.provenance.rationale.as_deref()
            && let Some(r) = right.provenance.rationale.as_deref()
        {
            return l.split(" (").next() == r.split(" (").next();
        }
        false
    };
    let mut baseline: Vec<_> = old.errors().collect();
    for err in new.errors().filter(|e| e.constraint != "unconnected") {
        let matched = baseline.iter().position(|v| {
            v.constraint == err.constraint
                && v.layer == err.layer
                && v.source == err.source
                && v.location.distance(err.location) <= Nm::new(1_000)
                && v.items.len() == err.items.len()
                && v.items
                    .iter()
                    .all(|a| err.items.iter().any(|b| same_item(a, b)))
        });
        if let Some(i) = matched {
            baseline.swap_remove(i);
        } else {
            return Err(format!("DRC · {}", err.message));
        }
    }
    Ok((app.board, app.rules.net_ties))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_an_extra_global_tie_and_check_the_feed_clearance() {
        let mut app = App::open(
            Some(crate::tests::example::with_board("antenna-extra")),
            false,
        );
        let mut s = existing(&app).unwrap();
        let mut global = antenna::generated_tie(&app.board).unwrap();
        global.place = None;
        app.rules.net_ties.push(global.clone());
        app.rules.clearance = Nm::new(500_000);
        s.feed_gap = s.width + Nm::new(250_000);
        assert!(
            app.build_antenna(&s, false)
                .unwrap_err()
                .join(" ")
                .contains("clearance")
        );
        app.rules.net_ties.retain(|t| t.place.is_none());
        assert!(app.antenna_global_tie().is_some());
        s.pattern = Pattern::InvertedL;
        app.build_antenna(&s, false).unwrap();
        assert!(app.rules.net_ties.contains(&global));
    }
    #[test]
    fn antenna_new_patterns_round_trip() {
        let mut app = App::open(
            Some(crate::tests::example::with_board("antenna-arms")),
            false,
        );
        let mut s = existing(&app).unwrap();
        s.short_at += s.feed_gap;
        s.length -= s.feed_gap;
        for kind in [Pattern::Meander, Pattern::BranchedMonopole] {
            s.pattern = kind;
            s.branch_length = mm(8);
            app.apply_antenna(&s).unwrap();
            let read = existing(&app).unwrap();
            assert_eq!(read.pattern, kind);
            assert_eq!(read.length, s.length);
            if kind == Pattern::BranchedMonopole {
                assert_eq!(read.branch_length, s.branch_length);
            }
        }
        s.branch_length = mm(30);
        assert!(app.apply_antenna(&s).is_err());
    }
    #[test]
    fn antenna_ground_clearance_applies_to_the_fold_and_short() {
        let mut app = App::open(
            Some(crate::tests::example::with_board("antenna-clearance")),
            false,
        );
        let mut s = existing(&app).unwrap();
        app.rules.clearance = Nm::new(600_000);
        app.rules.roles.separations.clear();
        for p in &mut app.rules.roles.profiles {
            p.clearance = Some(app.rules.clearance);
        }
        s.width = Nm::new(200_000);
        app.build_antenna(&s, false).unwrap();
        let tie = antenna::generated_tie(&app.board).unwrap();
        assert!(tie.place.as_ref().unwrap().radius >= Nm::new(800_000));
        s.pattern = Pattern::FoldedMonopole;
        s.height = Nm::new(1_200_000);
        assert!(
            app.build_antenna(&s, false)
                .unwrap_err()
                .join(" ")
                .contains("ground edge")
        );
        app.rules.clearance = Nm::new(200_000);
        s.height = mm(5);
        app.build_antenna(&s, false).unwrap();
        assert!(!app.rules.net_ties.contains(&tie));
    }
    #[test]
    fn antenna_length_edit_recognizes_existing_via_errors() {
        let mut app = App::open(
            Some(crate::tests::example::with_board("antenna-via")),
            false,
        );
        let mut s = existing(&app).unwrap();
        app.rules.fab.min_drill = mm(1);
        let (_, old) = crate::run_drc(&app.board, &app.rules);
        assert!(old.errors().any(|e| {
            e.items
                .iter()
                .any(|item| matches!(item, copperweft_drc::ItemRef::Via(_)))
        }));
        s.length -= mm(1);
        app.apply_antenna(&s).unwrap();
        s.short_at += mm(1);
        assert!(app.apply_antenna(&s).is_err());
    }
    #[test]
    fn antenna_tie_follows_geometry_and_invalid_edits_are_atomic() {
        let mut app = App::open(
            Some(crate::tests::example::with_board("antenna-history")),
            false,
        );
        let before = app.rules.net_ties.clone();
        let mut s = existing(&app).unwrap();
        let len = s.length;
        s.length = mm(100);
        assert!(app.apply_antenna(&s).is_err());
        assert_eq!(existing(&app).unwrap().length, len);
        assert_eq!(app.rules.net_ties, before);
        s.pattern = Pattern::FoldedMonopole;
        s.length = len - s.feed_gap;
        s.short_at += s.feed_gap;
        app.apply_antenna(&s).unwrap();
        assert_eq!(existing(&app).unwrap().pattern, s.pattern);
        assert!(app.rules.net_ties.len() < before.len());
        app.undo_told();
        assert_eq!(app.rules.net_ties, before);
        app.redo_told();
        assert!(app.rules.net_ties.len() < before.len());
    }
}
