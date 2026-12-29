use super::{
    Board, Config, Error, Grid, PML, STOP, Unit, auto_port,
    solver::{self, ResultSet, norm},
};
use crate::theme;
use copperweft_i18n::tr;
use copperweft_solid::Camera;
use eframe::egui::{self, Color32, Ui, pos2, vec2};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Panel(Option<Box<Analysis>>);
#[derive(Default)]
struct Analysis {
    overlay: bool,
    pattern: PatternView,
    hidden: bool,
    stamp: (u64, u64),
    board: Arc<Board>,
    cfg: Config,
    picking: bool,
    job: Option<Job>,
    error: Option<Error>,
    result: Option<ResultSet>,
    player: Player,
}
#[derive(Default)]
struct PatternView {
    cut: usize,
    rotation: egui::Vec2,
    polarization: solver::radiation::Polarization,
    scale: Radius,
}

#[derive(Clone, Copy, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Radius {
    #[default]
    Power,
    Field,
    Db10,
    Db20,
    Db30,
}
impl Radius {
    pub(super) fn ratio(self, db: f64) -> f64 {
        match self {
            Self::Power => 10f64.powf(db / 10.),
            Self::Field => 10f64.powf(db / 20.),
            Self::Db10 => 1. + db / 10.,
            Self::Db20 => 1. + db / 20.,
            Self::Db30 => 1. + db / 30.,
        }
        .clamp(0., 1.)
    }
    fn legend(self) -> &'static str {
        match self {
            Self::Power | Self::Field => "0 / 25 / 50 / 75 / 100 %",
            Self::Db10 => "−10 / −7.5 / −5 / −2.5 / 0 dB",
            Self::Db20 => "−20 / −15 / −10 / −5 / 0 dB",
            Self::Db30 => "−30 / −22.5 / −15 / −7.5 / 0 dB",
        }
    }
}
#[test]
fn radii_are_normalized_to_the_same_peak() {
    use Radius::*;
    for s in [Power, Field, Db10, Db20, Db30] {
        assert_eq!(s.ratio(0.), 1.);
        assert!(s.ratio(-100.) < 0.0001);
    }
    assert!((Power.ratio(-10.) - 0.1).abs() < 1e-8);
    assert!((Field.ratio(-20.) - 0.1).abs() < 1e-8);
    assert_eq!(Db10.ratio(-11.), 0.);
    assert_eq!(Db20.ratio(-10.), 0.5);
    assert_eq!(Db30.ratio(-15.), 0.5);
}

#[derive(Default)]
struct Player {
    field: usize,
    plane: usize,
    index: usize,
    playing: bool,
    last: f64,
}
struct Job {
    progress: Arc<AtomicUsize>,
    rx: mpsc::Receiver<Result<ResultSet, Error>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.store(STOP, Ordering::Relaxed);
    }
}
impl Panel {
    pub(crate) fn pause(&mut self) {
        if let Some(s) = &mut self.0 {
            s.job = None;
            s.player.playing = false;
            s.picking = false;
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.0.as_ref().is_some_and(|s| !s.hidden)
    }
    pub(crate) fn busy(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.job.is_some())
    }
    pub(crate) fn hide(&mut self) {
        if let Some(s) = &mut self.0 {
            s.hidden = true;
            s.player.playing = false;
            s.picking = false;
        }
    }
    pub(crate) fn sync_board(&mut self, b: &Board, stamp: (u64, u64)) {
        if let Some(s) = &mut self.0 {
            if *s.board == *b {
                s.stamp = stamp;
            } else {
                self.0 = None;
            }
        }
    }
    pub(crate) fn side(
        &mut self,
        ui: &mut Ui,
        b: &Board,
        stamp: (u64, u64),
        air_mm: &mut Option<f64>,
    ) -> bool {
        if self.0.as_ref().is_some_and(|s| s.stamp != stamp) {
            self.sync_board(b, stamp);
        }
        if self.0.is_none() {
            let at = auto_port(b)
                .or_else(|| b.boundary().map(|p| super::xy(p.aabb().min())))
                .unwrap_or_default();
            self.0 = Some(Box::new(Analysis {
                stamp,
                board: Arc::new(b.clone()),
                cfg: Config {
                    at,
                    air_mm: *air_mm,
                    ..Default::default()
                },
                ..Default::default()
            }));
        }
        if let Some(s) = &mut self.0 {
            s.hidden = false;
            if s.cfg.air_mm != *air_mm {
                s.cfg.air_mm = *air_mm;
                s.error = None;
            }
            egui::ScrollArea::vertical()
                .id_salt("fdtd")
                .show(ui, |ui| s.controls(ui, b));
            *air_mm = s.cfg.air_mm;
        }
        true
    }
    pub(crate) fn paint(
        &mut self,
        p: &egui::Painter,
        r: &egui::Response,
        cam: Camera,
        [w, h]: [usize; 2],
        board: &Board,
    ) {
        if !self.is_open() {
            return;
        }
        let Some(s) = &mut self.0 else {
            return;
        };
        let rect = r.rect;
        let top = board.stackup.total_thickness().to_f64(Unit::Mm);
        if s.picking
            && r.clicked()
            && let Some(pos) = r.interact_pointer_pos()
        {
            let a = pos - rect.min;
            if let Some(at) = cam.on_plane(
                [
                    f64::from(a.x / rect.width()) * w as f64,
                    f64::from(a.y / rect.height()) * h as f64,
                ],
                w,
                h,
                top,
            ) {
                s.cfg.at = at;
                s.picking = false;
                s.error = None;
            }
        }
        let project = |q| {
            let [x, y] = cam.project(q, w, h)?;
            let v = rect.min
                + vec2(
                    (x / w as f64) as f32 * rect.width(),
                    (y / h as f64) as f32 * rect.height(),
                );
            rect.expand(3000.).contains(v).then_some(v)
        };
        if let Some(result) = &s.result {
            if s.overlay
                && let Some(report) = &result.radiation
                && let Some(frame) = overlay_frame(&s.board, result.grid.cfg.at)
            {
                let eye = cam.eye();
                let towards_eye = [0, 1, 2].map(|i| (eye[i] - cam.target[i]) / cam.distance);
                let projected = |v: [f32; 3]| {
                    let point =
                        [0, 1, 2].map(|i| frame.centre_mm[i] + f64::from(v[i]) * frame.radius_mm);
                    let depth = (0..3)
                        .map(|i| f64::from(v[i]) * towards_eye[i])
                        .sum::<f64>();
                    Some((project(point)?, depth as f32))
                };
                surface(
                    p,
                    report.pattern(s.pattern.polarization),
                    s.pattern.scale,
                    true,
                    projected,
                );
                if let Some(centre) = project(frame.centre_mm) {
                    for (i, name) in ["+X", "+Y", "+Z"].iter().enumerate() {
                        let mut v = [0.; 3];
                        v[i] = 1.06;
                        if let Some((end, _)) = projected(v) {
                            p.line_segment([centre, end], (1., Color32::from_white_alpha(160)));
                            p.text(
                                end,
                                egui::Align2::CENTER_CENTER,
                                *name,
                                egui::FontId::monospace(13.),
                                Color32::WHITE,
                            );
                        }
                    }
                    p.circle_filled(centre, 6., theme::BASE);
                    p.circle_stroke(centre, 6., (2., CYAN));
                    p.circle_filled(centre, 2., CYAN);
                }
                // Keep the port marker for an edit, but avoid two competing markers on a result.
                if !s.picking && s.cfg.at == result.grid.cfg.at {
                    return;
                }
            } else {
                s.player.overlay(p, result, &project);
            }
        }
        let [x, y] = s.cfg.at;
        if let Some(pos) = project([x, y, top]) {
            p.circle_stroke(pos, 7., (4., theme::BASE));
            p.circle_stroke(pos, 7., (2., theme::WARN));
            p.circle_filled(pos, 2., Color32::WHITE);
        }
    }
}
impl Analysis {
    fn controls(&mut self, ui: &mut Ui, b: &Board) {
        if let Some(job) = &self.job {
            let pct = job.progress.load(Ordering::Relaxed);
            ui.add(egui::ProgressBar::new(pct.min(100) as f32 / 100.).show_percentage());
            if ui.button(tr!("Cancel")).clicked() {
                job.progress.store(STOP, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            match job.rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                res => {
                    if job.progress.load(Ordering::Relaxed) != STOP {
                        match res.unwrap_or(Err(Error::Unstable)) {
                            Ok(data) => {
                                self.player = Player {
                                    index: ((4. * data.grid.tau / data.grid.dt)
                                        * data.frames.len() as f64
                                        / data.grid.steps as f64)
                                        as usize,
                                    ..Default::default()
                                };
                                self.result = Some(data);
                            }
                            Err(Error::Stopped) => (),
                            Err(e) => self.error = Some(e),
                        }
                    }
                    self.job = None;
                }
            }
        }
        if let Some(data) = &self.result {
            let c = data.grid.cfg;
            ui.small(format!(
                "X {:.2}   Y {:.2} mm   ·   {} Ω   ·   {} mm",
                c.at[0], c.at[1], c.resistance, c.pitch
            ));
            air_summary(ui, &data.grid);
            graph(ui, data);
            if data.radiation.is_some() {
                ui.checkbox(&mut self.overlay, tr!("Overlay pattern on board"));
            }
            if self.overlay && data.radiation.is_some() {
                self.player.playing = false;
                let [x, y] = pattern_origin(&self.board, c.at);
                ui.colored_label(
                    CYAN,
                    format!("{} · X {x:.2}  Y {y:.2} mm", tr!("Pattern origin")),
                );
                ui.small(tr!("Relative strength · radius is not distance"));
            } else {
                self.player.controls(ui, data);
            }
            if let Some(r) = &data.radiation {
                radiation_plot(ui, r, &mut self.pattern);
            } else if c.radiation_ghz.is_some() {
                ui.colored_label(
                    theme::WARN,
                    tr!("Insufficient accepted power for a pattern."),
                );
            }
            if ui.button(tr!("Edit simulation")).clicked() {
                self.result = None;
            }
        } else {
            self.settings(ui, b);
        }
        ui.separator();
        ui.colored_label(
            theme::WARN,
            tr!("Narrow copper and thermal spokes may disconnect. Use a finer grid."),
        );
        ui.small(tr!("Estimate only. Outer copper and through holes, uniform dielectric. Internal layers and components omitted. Fine gaps may close. Compare finer grids."));
    }
    fn settings(&mut self, ui: &mut Ui, b: &Board) {
        let old = self.cfg;
        let c = &mut self.cfg;
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut self.picking, tr!("Pick feed"));
            if let Some(at) = auto_port(b)
                && ui.button(tr!("Auto")).clicked()
            {
                self.picking = false;
                c.at = at;
            }
        });
        ui.small(tr!(
            "Feed on top copper, return directly below on bottom copper."
        ));
        for (pair, labels, unit, speed) in [
            (&mut c.at, ["X ", "Y "], " mm", 0.05),
            (&mut c.band, ["f₁ ", "f₂ "], " GHz", 0.01),
        ] {
            ui.horizontal_wrapped(|ui| {
                for (v, label) in pair.iter_mut().zip(labels) {
                    ui.add(
                        egui::DragValue::new(v)
                            .speed(speed)
                            .prefix(label)
                            .suffix(unit)
                            .min_decimals(2),
                    );
                }
            });
        }
        if ui.button("BLE   ·   2.2–2.7 GHz").clicked() {
            c.band = [2.2, 2.7];
        }
        ui.add(
            egui::DragValue::new(&mut c.resistance)
                .prefix("Z₀ ")
                .suffix(" Ω")
                .range(1.0..=1000.0),
        );
        ui.separator();
        ui.label(tr!("Grid pitch"));
        ui.horizontal_wrapped(|ui| {
            for pitch in [1.5, 1., 0.65] {
                ui.selectable_value(&mut c.pitch, pitch, format!("{pitch} mm"));
            }
            ui.add(
                egui::DragValue::new(&mut c.pitch)
                    .range(0.25..=4.)
                    .speed(0.05)
                    .suffix(" mm"),
            );
        });
        ui.checkbox(&mut c.graded, tr!("Coarsen outer air grid"));
        air_setting(ui, &mut c.air_mm);
        ui.checkbox(&mut c.long, tr!("Double decay time"));
        ui.checkbox(
            &mut c.extended,
            tr!("Large grids (up to 400 MB, several minutes)"),
        );
        if c.extended {
            ui.horizontal_wrapped(|ui| {
                ui.label("T");
                for n in [1, 2, 4] {
                    ui.selectable_value(&mut c.duration, n, format!("×{n}"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for pitch in [0.5, 0.4, 0.3, 0.25] {
                    ui.selectable_value(&mut c.pitch, pitch, format!("{pitch} mm"));
                }
            });
        }
        let mut enabled = c.radiation_ghz.is_some();
        if ui
            .checkbox(&mut enabled, tr!("Radiation pattern"))
            .changed()
        {
            c.radiation_ghz = enabled.then_some((c.band[0] + c.band[1]) * 0.5);
            c.loss_tangent = 0.;
        }
        if let Some(f) = &mut c.radiation_ghz {
            let [lo, hi] = c.band;
            if old.band != c.band && lo < hi && !(lo..=hi).contains(f) {
                *f = (lo + hi) * 0.5;
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::DragValue::new(f)
                        .range(0.1..=12.)
                        .min_decimals(3)
                        .speed(0.005)
                        .suffix(" GHz"),
                );
                ui.add(
                    egui::DragValue::new(&mut c.loss_tangent)
                        .range(0.0..=0.2)
                        .speed(0.001)
                        .min_decimals(3)
                        .prefix("tan δ "),
                );
            });
            ui.small(tr!(
                "Ideal copper. Set substrate tan δ at this frequency. Zero assumes no losses."
            ));
        }
        if old != *c {
            self.error = None;
        }
        let grid = Grid::new(b, *c);
        if let Ok(g) = grid {
            air_summary(ui, &g);
            if g.reduced_padding {
                ui.colored_label(
                    theme::WARN,
                    tr!("Air gap reduced to fit budget. Check low frequencies separately."),
                );
            }
            let [x, y, z] = g.n;
            ui.small(format!(
                "{x} × {y} × {z}   ·   {} Δt   ·   εᵣ {:.2}   ·   T = {:.2} ns",
                g.steps,
                g.er,
                g.steps as f64 * g.dt
            ));
            if ui
                .add_enabled(!self.picking, egui::Button::new(tr!("Run FDTD")))
                .clicked()
            {
                // Use the same live board used to size and validate this grid.
                self.board = Arc::new(b.clone());
                let board = self.board.clone();
                let (tx, rx) = mpsc::channel();
                let progress = Arc::new(AtomicUsize::new(0));
                let task = progress.clone();
                self.error = None;
                std::thread::spawn(move || {
                    let _ = tx.send(solver::run(&board, g, &task));
                });
                self.job = Some(Job { progress, rx });
            }
        }
        if let Some(e) = grid.err().or(self.error) {
            ui.colored_label(theme::WARN, error_message(e));
        }
    }
}

const CYAN: Color32 = Color32::from_rgb(78, 216, 249);
fn graph(ui: &mut Ui, data: &ResultSet) {
    ui.strong(format!("{}   /   dB     ·     GHz", tr!("Return Loss")));
    let (r, p) = ui.allocate_painter(vec2(ui.available_width(), 158.), egui::Sense::hover());
    let area = egui::Rect::from_min_max(r.rect.min + vec2(30., 12.), r.rect.max - vec2(18., 24.));
    p.rect_filled(r.rect, 5., theme::BASE);
    let [lo, hi] = data.grid.cfg.band;
    if lo <= 2.402 && hi >= 2.480 {
        let a = area.left() + area.width() * ((2.402 - lo) / (hi - lo)) as f32;
        let b = area.left() + area.width() * ((2.480 - lo) / (hi - lo)) as f32;
        p.rect_filled(
            egui::Rect::from_min_max(pos2(a, area.top()), pos2(b, area.bottom())),
            0.,
            theme::ACCENT_SOFT,
        );
        if b - a > 22. {
            p.text(
                pos2((a + b) / 2., area.top() + 2.),
                egui::Align2::CENTER_TOP,
                "BLE",
                egui::FontId::monospace(10.),
                theme::TEXT,
            );
        }
    }
    let min = data.curve.iter().map(|q| q.point[1]).fold(0., f64::min);
    let low = (min / 5.).floor() * 5.;
    let high = (data.curve.iter().map(|q| q.point[1]).fold(15., f64::max) / 5.).ceil() * 5.;
    let point = |[x, y]: [f64; 2]| {
        pos2(
            area.left() + area.width() * ((x - lo) / (hi - lo)) as f32,
            area.bottom() - area.height() * ((y - low) / (high - low)) as f32,
        )
    };
    let label = |pos, text: String| {
        p.text(
            pos,
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::monospace(10.),
            theme::TEXT_DIM,
        );
    };
    for y in [low, 0., 10., high] {
        p.line_segment(
            [point([lo, y]), point([hi, y])],
            (1., if y == 10. { theme::WARN } else { theme::BORDER }),
        );
        label(point([lo, y]) - vec2(15., 0.), format!("{y:.0}"));
    }
    for x in [lo, (lo + hi) / 2., hi] {
        label(point([x, low]) + vec2(0., 12.), format!("{x:.2}"));
    }
    p.add(egui::Shape::line(
        data.curve.iter().map(|b| point(b.point)).collect(),
        (1.8, CYAN),
    ));
    if let Some(pos) = r.hover_pos() {
        let idx = (((pos.x - area.left()) / area.width()).clamp(0., 1.)
            * (data.curve.len() - 1) as f32)
            .round() as usize;
        let q = data.curve[idx].point;
        p.circle_filled(point(q), 4., Color32::WHITE);
        let x = data.curve[idx]
            .reactance
            .map_or_else(|| "—".to_owned(), |x| format!("{x:.2} Ω"));
        r.on_hover_text(format!("{:.4} GHz   {:.2} dB   X = {x}", q[0], q[1]));
    }
    if let Some(q) = data.best() {
        p.circle_filled(point(q), 3., theme::WARN);
        ui.label(format!(
            "{}   {:.3} GHz   {:.1} dB",
            tr!("Match peak"),
            q[0],
            q[1]
        ));
    } else {
        ui.label(tr!("No clear peak in band."));
    }
    let mut candidates = Vec::new();
    for q in solver::crossings(&data.curve) {
        p.circle_stroke(point(q), 5., (1.5, theme::OK));
        candidates.push(format!("{:.3}", q[0]));
    }
    if !candidates.is_empty() {
        ui.colored_label(
            theme::OK,
            format!("X ≈ 0 Ω   ·   {} GHz", candidates.join(", ")),
        );
    }
    if data.residual > 0.02 || min < -0.1 {
        ui.colored_label(
            theme::WARN,
            tr!("Residual or negative dB. Check longer runs and finer grids."),
        );
    }
}
fn heat(t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    let stops = [
        [28., 48., 207., 0.],
        [30., 123., 255., 96.],
        [35., 239., 244., 161.],
        [255., 216., 53., 202.],
        [255., 56., 42., 235.],
    ];
    let i = ((t * 4.) as usize).min(3);
    let [r, g, b, a] =
        [0, 1, 2, 3].map(|k| egui::lerp(stops[i][k]..=stops[i + 1][k], t * 4. - i as f32) as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
impl Player {
    fn controls(&mut self, ui: &mut Ui, d: &ResultSet) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.field, 0, tr!("Electric field"));
            ui.selectable_value(&mut self.field, 1, tr!("Magnetic field"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Δz");
            for (i, h) in d.heights.iter().enumerate() {
                ui.selectable_value(&mut self.plane, i, format!("{:.2} mm", d.grid.height(*h)));
            }
        });
        let now = ui.input(|i| i.time);
        ui.horizontal(|ui| {
            if ui
                .button(if self.playing {
                    tr!("Pause")
                } else {
                    tr!("Play")
                })
                .clicked()
            {
                self.playing = !self.playing;
                self.last = now;
            }
            if ui
                .add(egui::Slider::new(&mut self.index, 0..=d.frames.len() - 1).show_value(false))
                .changed()
            {
                self.playing = false;
            }
        });
        if self.playing {
            let frames = ((now - self.last) * 24.) as usize;
            self.index = (self.index + frames) % d.frames.len();
            self.last += frames as f64 / 24.;
            ui.ctx().request_repaint_after(Duration::from_millis(25));
        }
        let time = d.frames[self.index].time - if self.field == 1 { d.grid.dt * 0.5 } else { 0. };
        ui.label(format!(
            "t = {time:.4} ns     {}/{}",
            self.index + 1,
            d.frames.len()
        ));
        let (r, p) = ui.allocate_painter(vec2(ui.available_width(), 8.), egui::Sense::hover());
        for i in 0..100 {
            let x = |k| r.rect.left() + r.rect.width() * k as f32 / 100.;
            p.rect_filled(
                egui::Rect::from_min_max(pos2(x(i), r.rect.top()), pos2(x(i + 1), r.rect.bottom())),
                0.,
                heat(i as f32 / 99.),
            );
        }
        ui.small(format!(
            "−55 dB     →     0 dB = {:.3} {}",
            d.peaks[self.field],
            ["V/m", "A/m"][self.field]
        ));
    }
    fn overlay(
        &self,
        p: &egui::Painter,
        d: &ResultSet,
        project: &impl Fn([f64; 3]) -> Option<egui::Pos2>,
    ) {
        let g = d.grid;
        let cols = (g.n[0] - 2 * PML).div_ceil(d.stride);
        let frame = &d.frames[self.index];
        let count = frame.samples.len() / 3;
        let mut mesh = egui::Mesh::default();
        let mut valid = vec![false; count];
        let mut arrows = vec![];
        let z = g.top() + g.height(d.heights[self.plane]);
        let pitch = g.cfg.pitch;
        for (i, (x, y)) in d.locations().enumerate() {
            let q = [g.coord(0, x), g.coord(1, y), z];
            let Some(pos) = project(q) else {
                mesh.colored_vertex(egui::Pos2::ZERO, Color32::TRANSPARENT);
                continue;
            };
            let s = frame.samples[self.plane * count + i];
            let v = [s.e, s.h][self.field];
            let mag = norm(v);
            let t = 1. + 20. / 55. * (mag / d.peaks[self.field].max(1e-20)).log10();
            mesh.colored_vertex(pos, heat(t));
            valid[i] = true;
            if i >= cols && i % cols != 0 && valid[i - 1] && valid[i - cols] && valid[i - cols - 1]
            {
                let j = i as u32;
                let k = (i - cols) as u32;
                mesh.add_triangle(k - 1, k, j);
                mesh.add_triangle(k - 1, j, j - 1);
            }
            if t > 0.34 && (i % cols).is_multiple_of(3) && (i / cols).is_multiple_of(3) {
                let len = 1.45 * d.stride as f64 * pitch / f64::from(mag);
                if let Some(to) = project([0, 1, 2].map(|a| q[a] + f64::from(v[a]) * len))
                    && (4.0..100.).contains(&pos.distance(to))
                {
                    arrows.push((pos, to - pos));
                }
            }
        }
        p.add(mesh);
        for (pos, v) in arrows {
            p.arrow(pos, v, (1.2, Color32::from_white_alpha(210)));
        }
    }
}

pub(super) fn error_message(e: Error) -> &'static str {
    match e {
        Error::Radiation => tr!("Select a frequency inside the band and tan δ from 0 to 0.2."),
        Error::Air => tr!("Air gap must be between 1 and 100 mm."),
        Error::Board => tr!("Check outline and dielectric stackup."),
        Error::Band => tr!("Use 0.1–12 GHz in ascending order, span ≥ 0.01 GHz."),
        Error::Size => tr!("Budget exceeded. Increase grid pitch or shorten decay."),
        Error::Unresolved => {
            tr!("Cannot resolve the feed or return. Reduce grid pitch or move the feed.")
        }
        Error::Port => tr!("Select top copper inside the board."),
        Error::Return => {
            tr!("No bottom return here. Move the feed or refine the grid.")
        }
        Error::Short => tr!("Via at feed. Move the feed or refine the grid."),
        Error::Unstable => tr!("Simulation failed. Change the grid or band."),
        Error::Stopped => tr!("Cancel"),
    }
}

pub(super) fn air_setting(ui: &mut Ui, air: &mut Option<f64>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr!("Air gap (1–100 mm)"));
        let mut auto = air.is_none();
        if ui.checkbox(&mut auto, tr!("Auto air gap")).changed() {
            *air = if auto { None } else { Some(15.) };
        }
        if let Some(v) = air {
            ui.add(
                egui::DragValue::new(v)
                    .range(1.0..=100.)
                    .speed(0.25)
                    .suffix(" mm"),
            );
        }
    });
    if air.is_some() {
        ui.small(tr!(
            "Minimum to PML, rounded up to at least 4 cells. No automatic reduction."
        ));
    }
}
fn air_summary(ui: &mut Ui, g: &Grid) {
    let [x, y, z] = g.air_min_mm;
    ui.small(format!(
        "{} · X {x:.2} / Y {y:.2} / Z {z:.2} mm",
        tr!("Air to PML")
    ));
}

fn pattern_projection(
    rotation: egui::Vec2,
    centre: egui::Pos2,
    radius: f32,
) -> impl Fn([f32; 3]) -> (egui::Pos2, f32) {
    let (sy, cy) = (rotation.x + 0.48).sin_cos();
    let (sp, cp) = (rotation.y + 0.47).sin_cos();
    move |[x, y, z]| {
        let v = x * sy + y * cy;
        // Right × up points towards the viewer. Screen Y increases downwards.
        (
            centre + radius * vec2(y * sy - x * cy, v * sp - z * cp),
            v * cp + z * sp,
        )
    }
}

#[test]
fn pattern_axes_are_right_handed_after_rotation() {
    for rotation in [egui::Vec2::ZERO, vec2(1.8, -0.9), vec2(-3.5, 1.7)] {
        let project = pattern_projection(rotation, egui::Pos2::ZERO, 1.);
        let [(x, dx), (y, dy), (z, dz)] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(project);
        let det = (x.y * y.x - x.x * y.y) * dz
            + (y.y * z.x - y.x * z.y) * dx
            + (z.y * x.x - z.x * x.y) * dy;
        assert!((det - 1.).abs() < 1e-5);
    }
}

fn radiation_plot(ui: &mut Ui, r: &solver::radiation::Report, view: &mut PatternView) {
    use std::f32::consts::PI;
    ui.separator();
    let PatternView {
        cut,
        rotation,
        polarization,
        scale: mode,
    } = view;
    ui.strong(format!("{} · {:.3} GHz", tr!("Radiation pattern"), r.ghz));
    ui.label(format!(
        "{}  {:.1}%   ·   {}  {:.1}%",
        tr!("Radiation efficiency"),
        100. * r.radiation_efficiency,
        tr!("Total efficiency"),
        100. * r.total_efficiency
    ));
    ui.small(format!(
        "tan δ {:.3}  ·  ΔP {:.1}%  ·  ΔΦ {:.1}%  ·  ΔP(t) {:.1}%",
        r.loss_tangent,
        100. * r.power_balance_error,
        100. * r.flux_error,
        100. * r.power_drift
    ));
    ui.label(format!("{} · dBi", tr!("Combined peaks")));
    egui::Grid::new("radiation gains")
        .num_columns(2)
        .show(ui, |ui| {
            for (name, value) in [
                (tr!("Directivity"), r.directivity_dbi),
                (tr!("Gain"), r.gain_dbi),
                (tr!("Realized gain"), r.realized_gain_dbi),
            ] {
                ui.label(name);
                ui.monospace(format!("{value:.2}"));
                ui.end_row();
            }
        });
    ui.small(tr!(
        "Gain includes substrate loss. Realized gain also includes reflection."
    ));
    if r.loss_tangent == 0. {
        ui.small(tr!(
            "Ideal copper. Set substrate tan δ at this frequency. Zero assumes no losses."
        ));
    }
    if r.provisional {
        ui.colored_label(
            theme::WARN,
            tr!("Provisional. Check decay, grid and power balance."),
        );
    }
    use solver::radiation::Polarization;
    ui.horizontal(|ui| {
        ui.selectable_value(polarization, Polarization::Total, tr!("Combined"));
        ui.selectable_value(polarization, Polarization::Theta, "Eθ");
        ui.selectable_value(polarization, Polarization::Phi, "Eφ");
    });
    ui.small(tr!("Both components use the combined peak."));
    let db = r.pattern(*polarization);
    ui.horizontal_wrapped(|ui| {
        for (value, name) in [
            (Radius::Power, tr!("Linear power")),
            (Radius::Field, tr!("Linear field")),
            (Radius::Db10, "−10 dB"),
            (Radius::Db20, "−20 dB"),
            (Radius::Db30, "−30 dB"),
        ] {
            ui.selectable_value(mode, value, name);
        }
    });
    ui.horizontal(|ui| {
        for (i, label) in ["3D ↻", "XY", "XZ", "YZ"].iter().enumerate() {
            ui.selectable_value(cut, i, *label);
        }
    });
    let (response, p) = ui.allocate_painter(vec2(ui.available_width(), 220.), egui::Sense::drag());
    let rect = response.rect;
    let centre = rect.center();
    let radius = 0.405 * rect.height().min(rect.width());
    p.rect_filled(rect, 6., theme::BASE);
    let scale = |db: f64| mode.ratio(db) as f32;
    let label = |pos, text: &str| {
        p.text(
            pos,
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::monospace(11.),
            theme::TEXT,
        );
    };
    if *cut == 0 {
        if response.dragged() {
            *rotation += response.drag_delta() * 0.012;
        }
        let project = pattern_projection(*rotation, centre, radius);
        surface(&p, db, *mode, false, |v| Some(project(v)));
        for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
            let mut v = [0.; 3];
            v[i] = 1.1;
            let end = project(v).0;
            p.line_segment([centre, end], (0.8, Color32::from_white_alpha(135)));
            label(end, axis);
        }
    } else {
        for i in 1..=4 {
            p.circle_stroke(centre, radius * i as f32 / 4., (1., Color32::from_gray(80)));
        }
        for axis in [egui::Vec2::X, egui::Vec2::Y] {
            p.line_segment(
                [centre - radius * axis, centre + radius * axis],
                (1., Color32::from_gray(100)),
            );
        }
        label(
            centre + vec2(radius + 11., 0.),
            if *cut == 3 { "+Y" } else { "+X" },
        );
        label(
            centre - vec2(0., radius + 10.),
            if *cut == 1 { "+Y" } else { "+Z" },
        );
        let points = (0usize..=36)
            .map(|j| {
                let (sn, cs) = (j as f32 * PI / 18.).sin_cos();
                let (t, a, dir) = if *cut == 1 {
                    (9, j % 36, vec2(cs, -sn))
                } else {
                    (
                        j.min(36 - j),
                        usize::from(*cut == 3) * 9 + usize::from(j > 18) * 18,
                        vec2(sn, -cs),
                    )
                };
                centre + radius * scale(db[t][a]) * dir
            })
            .collect();
        p.add(egui::Shape::line(points, (2., CYAN)));
    }
    ui.small(mode.legend());
}

#[derive(serde::Serialize)]
pub(super) struct OverlayFrame {
    centre_mm: [f64; 3],
    radius_mm: f64,
}
// The generated line runs from the antenna feed arm to the matching pad.
// A different simulation port denotes a user-selected feed.
fn pattern_origin(board: &Board, port: [f64; 2]) -> [f64; 2] {
    if let Some(line) = crate::antenna::part(board, "feed line")
        && let [start, .., end] = line.points.as_slice()
        && super::xy(*end)
            .into_iter()
            .zip(port)
            .all(|(a, b)| (a - b).abs() < 0.5e-6)
    {
        return super::xy(*start);
    }
    port
}
pub(super) fn overlay_frame(board: &Board, port: [f64; 2]) -> Option<OverlayFrame> {
    let bounds = board.boundary()?.aabb();
    let [x, y] = super::xy(bounds.min());
    let [u, v] = super::xy(bounds.max());
    let [fx, fy] = pattern_origin(board, port);
    Some(OverlayFrame {
        centre_mm: [fx, fy, board.stackup.total_thickness().to_f64(Unit::Mm)],
        radius_mm: 0.6 * (u - x).max(v - y),
    })
}
#[test]
fn pattern_follows_the_feed_without_moving_the_port() {
    let board = crate::App::open(
        Some(crate::tests::example::with_board("pattern-origin")),
        false,
    )
    .board;
    let port = auto_port(&board).unwrap();
    let frame = overlay_frame(&board, port).unwrap();
    assert_eq!(port, [-3.9, -4.]);
    assert_eq!(
        pattern_origin(&board, [-3.9000000000000004, -4.]),
        [-8.75, -4.]
    );
    assert_eq!(pattern_origin(&board, [-3.900001, -4.]), [-3.900001, -4.]);
    assert_eq!(frame.centre_mm, [-8.75, -4., 1.6]);
    assert_eq!(
        overlay_frame(&board, [2., 3.]).unwrap().centre_mm,
        [2., 3., 1.6]
    );
}
fn surface(
    p: &egui::Painter,
    db: &[Vec<f64>],
    scale: Radius,
    overlay: bool,
    project: impl Fn([f32; 3]) -> Option<(egui::Pos2, f32)>,
) {
    use std::f32::consts::PI;
    let vertex = |i: usize, j: usize| {
        let (st, ct) = (i as f32 * PI / 18.).sin_cos();
        let (sa, ca) = (j as f32 * PI / 18.).sin_cos();
        let value = scale.ratio(db[i][j % 36]) as f32;
        let (pt, depth) = project([ca * st * value, sa * st * value, ct * value])?;
        Some((pt, depth, value))
    };
    let mut faces = Vec::new();
    for i in 0..18 {
        for j in 0..36 {
            let a = vertex(i, j);
            let b = vertex(i + 1, j);
            let c = vertex(i + 1, j + 1);
            let d = vertex(i, j + 1);
            if overlay {
                for (draw, end) in [(j % 3 == 0, b), (i % 3 == 0 && i > 0, d)] {
                    if draw && let (Some(start), Some(end)) = (a, end) {
                        p.line_segment([start.0, end.0], (0.85, Color32::from_white_alpha(90)));
                    }
                }
            }
            for tri in [[a, b, c], [a, c, d]] {
                let [Some(x), Some(y), Some(z)] = tri else {
                    continue;
                };
                let v = (x.2 + y.2 + z.2) / 3.;
                let rgb = Color32::from_rgb(
                    (245. * v.powi(4)) as u8,
                    (195. * (1. - v.powi(8)) + 47.) as u8,
                    (235. * (1. - v * v) + 15.) as u8,
                );
                faces.push((x.1 + y.1 + z.1, [x.0, y.0, z.0], rgb));
            }
        }
    }
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A single mesh avoids antialiasing seams and degenerate polygon
    // normals at the poles and along the silhouette.
    let mut mesh = egui::Mesh::default();
    for (_, points, rgb) in faces {
        let start = mesh.vertices.len() as u32;
        for point in points {
            mesh.colored_vertex(
                point,
                if overlay {
                    rgb.linear_multiply(0.26)
                } else {
                    rgb
                },
            );
        }
        mesh.add_triangle(start, start + 1, start + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}
