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
            s.player.overlay(p, result, &project);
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
            self.player.controls(ui, data);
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
                ui.selectable_value(
                    &mut self.plane,
                    i,
                    format!("{:.2} mm", *h as f64 * d.grid.dz),
                );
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
        let z = g.top() + d.heights[self.plane] as f64 * g.dz;
        let pitch = g.cfg.pitch;
        for (i, (x, y)) in d.locations().enumerate() {
            let q = [
                g.origin[0] + x as f64 * pitch,
                g.origin[1] + y as f64 * pitch,
                z,
            ];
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
