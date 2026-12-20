//! Compare radiating path lengths on independent board copies. No field movies
//! are retained during the sweep. Only the explicit Apply action edits copper.
use super::{Board, Config, Grid, STOP, auto_port, panel, solver};
use crate::{App, antenna::AntennaSpec, antenna_design::trial, theme};
use copperweft_i18n::tr;
use copperweft_units::{Nm, Unit};
use eframe::egui::{self, Ui};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};

#[derive(Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Setup {
    bands_ghz: Vec<[f64; 2]>,
    tune_branch: bool,
    #[serde(rename = "target_ghz")]
    target: f64,
    air_mm: Option<f64>,
    #[serde(rename = "pitch_mm")]
    pitch: f64,
    #[serde(rename = "step_mm")]
    step: f64,
    extended: bool,
    graded: bool,
    duration: usize,
}
impl Default for Setup {
    fn default() -> Self {
        Self {
            bands_ghz: vec![],
            tune_branch: false,
            air_mm: None,
            target: 2.44,
            pitch: 1.,
            step: 1.,
            extended: false,
            graded: false,
            duration: 1,
        }
    }
}
#[derive(Debug)]
struct Estimate {
    bands: Vec<BandResult>,
    crossing: Option<f64>,
    rl: f64,
    provisional: bool,
    air_min_mm: [f64; 3],
    reduced: bool,
}
#[derive(Debug, serde::Serialize)]
struct BandResult {
    ghz: [f64; 2],
    min_rl_db: f64,
    crossing_ghz: Option<f64>,
    provisional: bool,
    air_min_mm: [f64; 3],
}
impl Setup {
    fn valid_bands(&self) -> bool {
        let bands = &self.bands_ghz;
        bands.is_empty()
            || ((2..=4).contains(&bands.len())
                && bands
                    .iter()
                    .all(|[l, h]| *l >= 0.1 && *h <= 12. && *h >= *l + 0.01)
                && bands.windows(2).all(|w| w[0][1] < w[1][0]))
    }
    fn dimension<'a>(&self, s: &'a mut AntennaSpec) -> &'a mut Nm {
        if self.tune_branch {
            &mut s.branch_length
        } else {
            &mut s.length
        }
    }
}
#[derive(Debug)]
struct Row {
    length: Nm,
    estimate: Result<Estimate, String>,
}
fn best(rows: &[Row], target: f64) -> Option<Nm> {
    rows.iter()
        .filter_map(|row| {
            let e = row.estimate.as_ref().ok()?;
            Some((
                row.length,
                e.provisional,
                if e.bands.is_empty() {
                    (e.crossing? - target).abs()
                } else {
                    0.
                },
                e.rl,
            ))
        })
        .min_by(|a, b| {
            a.1.cmp(&b.1)
                .then(a.2.total_cmp(&b.2))
                .then(b.3.total_cmp(&a.3))
        })
        .map(|a| a.0)
}
fn estimate(b: &Board, setup: &Setup, progress: &AtomicUsize) -> Result<Estimate, String> {
    let mut bands = setup.bands_ghz.iter().copied();
    let Some(first) = bands.next() else {
        return one_band(b, setup, progress, [setup.target * 0.8, setup.target * 1.2]);
    };
    let mut combined = one_band(b, setup, progress, first)?;
    for ghz in bands {
        if progress.swap(0, Ordering::Relaxed) == STOP {
            return Err("Cancelled".into());
        }
        let e = one_band(b, setup, progress, ghz)?;
        combined.rl = combined.rl.min(e.rl);
        combined.provisional |= e.provisional;
        combined.reduced |= e.reduced;
        for (min, gap) in combined.air_min_mm.iter_mut().zip(e.air_min_mm) {
            *min = min.min(gap);
        }
        combined.bands.extend(e.bands);
    }
    combined.crossing = None;
    Ok(combined)
}
fn one_band(
    b: &Board,
    setup: &Setup,
    progress: &AtomicUsize,
    band: [f64; 2],
) -> Result<Estimate, String> {
    let cfg = Config {
        at: auto_port(b).ok_or("Missing feed")?,
        band,
        air_mm: setup.air_mm,
        pitch: setup.pitch,
        long: true,
        extended: setup.extended,
        graded: setup.graded,
        duration: setup.duration,
        ..Config::default()
    };
    let result = Grid::new(b, cfg)
        .and_then(|grid| solver::simulate(b, grid, progress, false))
        .map_err(|e| panel::error_message(e).to_owned())?;
    let distance = |p: [f64; 2]| (p[0] - (band[0] + band[1]) * 0.5).abs();
    let crossing = solver::crossings(&result.curve)
        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
        .map(|p| p[0]);
    let rl = if setup.bands_ghz.is_empty() {
        result.curve[result.curve.len() / 2].point[1]
    } else {
        result
            .curve
            .iter()
            .map(|b| b.point[1])
            .fold(f64::INFINITY, f64::min)
    };
    let provisional = result.provisional();
    Ok(Estimate {
        bands: if setup.bands_ghz.is_empty() {
            vec![]
        } else {
            vec![BandResult {
                ghz: band,
                min_rl_db: rl,
                crossing_ghz: crossing,
                provisional,
                air_min_mm: result.grid.air_min_mm,
            }]
        },
        air_min_mm: result.grid.air_min_mm,
        reduced: result.grid.reduced_padding,
        crossing,
        rl,
        provisional,
    })
}
struct Job {
    progress: Arc<AtomicUsize>,
    rx: mpsc::Receiver<Row>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.store(STOP, Ordering::Relaxed);
    }
}
const OFFSETS: [i64; 5] = [0, -1, 1, -2, 2];
fn sweep(
    board: &Board,
    rules: &crate::Rules,
    mut spec: AntennaSpec,
    setup: &Setup,
    task: &AtomicUsize,
    mut emit: impl FnMut(Row) -> bool,
) {
    let base = *setup.dimension(&mut spec);
    let step = Nm::new((setup.step * 1e6).round() as i64);
    for offset in OFFSETS {
        if task.swap(0, Ordering::Relaxed) == STOP {
            break;
        }
        let length = base + step * offset;
        *setup.dimension(&mut spec) = length;
        let estimate = trial(board, rules, &spec).and_then(|(b, _)| estimate(&b, setup, task));
        if !emit(Row { length, estimate }) {
            break;
        }
    }
}
pub(crate) fn compare(
    app: &App,
    settings: &str,
    draft: Option<&str>,
) -> Result<serde_json::Value, Vec<String>> {
    use crate::cli::read_json;
    use serde_json::json;
    let setup: Setup = read_json(settings)?;
    super::commands::check_duration(setup.extended, setup.duration)?;
    if !(0.125..=10.).contains(&setup.target)
        || !(0.01..=100.).contains(&setup.step)
        || !(0.25..=4.).contains(&setup.pitch)
        || setup.air_mm.is_some_and(|a| !(1.0..=100.).contains(&a))
    {
        return Err(vec![
            "Expected target_ghz 0.125..10, step_mm 0.01..100, pitch_mm 0.25..4, air_mm 1..100"
                .into(),
        ]);
    }
    let spec = if let Some(path) = draft {
        read_json(path)?
    } else {
        crate::antenna_design::existing(app).ok_or_else(|| {
            vec!["Supply an antenna JSON file or create an antenna first".to_owned()]
        })?
    };
    if !setup.valid_bands() {
        return Err(vec!["bands_ghz requires 2–4 ordered, disjoint bands within 0.1–12 GHz, each at least 0.01 GHz wide".into()]);
    }
    if setup.tune_branch && spec.pattern != crate::antenna::Pattern::BranchedMonopole {
        return Err(vec!["tune_branch requires branched_monopole".into()]);
    }
    let mut rows = Vec::new();
    sweep(
        &app.board,
        &app.rules,
        spec.clone(),
        &setup,
        &AtomicUsize::new(0),
        |row| {
            rows.push(row);
            true
        },
    );
    let suggested = best(&rows, setup.target).map(|length| {
        let mut s = spec;
        *setup.dimension(&mut s) = length;
        s
    });
    let values:Vec<_>=rows.iter().map(|r|match &r.estimate{
        Ok(e)=>json!({"length":r.length,"bands":e.bands,"crossing_ghz":e.crossing,"rl_db":e.rl,"provisional":e.provisional,"air_min_mm":e.air_min_mm,"reduced_padding":e.reduced}),
        Err(msg)=>json!({"length":r.length,"error":msg})
    }).collect();
    Ok(
        json!({"target_ghz":setup.bands_ghz.is_empty().then_some(setup.target),"tune_branch":setup.tune_branch,"rows":values,"suggested":suggested}),
    )
}
impl Job {
    fn start(app: &App, spec: AntennaSpec, setup: Setup) -> Self {
        let (tx, rx) = mpsc::channel();
        let board = app.board.clone();
        let rules = app.rules.clone();
        let progress = Arc::new(AtomicUsize::new(0));
        let task = progress.clone();
        std::thread::spawn(move || {
            sweep(&board, &rules, spec, &setup, &task, |row| {
                tx.send(row).is_ok()
            });
        });
        Self { progress, rx }
    }
}
#[derive(Default)]
pub(crate) struct Tuner {
    setup: Setup,
    job: Option<Job>,
    rows: Vec<Row>,
    stamp: (u64, u64),
    failed: bool,
}
impl Tuner {
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub(crate) fn reset_results(&mut self) {
        self.job = None;
        self.rows.clear();
        self.failed = false;
    }

    pub(crate) fn cancel(&mut self) {
        if self.job.take().is_some() {
            self.rows.clear();
        }
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, app: &mut App, s: &mut AntennaSpec) -> bool {
        let stamp = (app.editor.edits(), app.extra_edits);
        let old = self.setup.clone();
        self.setup.air_mm = app.view3d.air_mm;
        ui.separator();

        if s.pattern == crate::antenna::Pattern::BranchedMonopole {
            ui.checkbox(&mut self.setup.tune_branch, tr!("Tune branch length"));
        } else {
            self.setup.tune_branch = false;
        }
        let mut multi = !self.setup.bands_ghz.is_empty();
        if ui.checkbox(&mut multi, tr!("Multiple bands")).changed() {
            self.setup.bands_ghz = if multi {
                vec![[2.4, 2.484], [5.15, 5.85]]
            } else {
                vec![]
            };
        }
        if multi {
            let bands = &mut self.setup.bands_ghz;
            for band in &mut *bands {
                ui.horizontal(|ui| {
                    for f in band {
                        ui.add(
                            egui::DragValue::new(f)
                                .speed(0.005)
                                .range(0.1..=12.)
                                .min_decimals(3)
                                .suffix(" GHz"),
                        );
                    }
                });
            }
            ui.horizontal(|ui| {
                if bands.len() < 4 && ui.button("+").clicked() {
                    let lo = bands.last().unwrap()[1] + 0.1;
                    bands.push([lo.min(11.9), (lo + 0.5).min(12.)]);
                }
                if bands.len() > 2 && ui.button("−").clicked() {
                    bands.pop();
                }
            });
            if !self.setup.valid_bands() {
                ui.colored_label(
                    theme::WARN,
                    tr!("Use increasing, separate bands ≥ 10 MHz wide."),
                );
            }
        }
        egui::Grid::new("tune").show(ui, |ui| {
            for (idx, (label, v, range, unit)) in [
                (
                    tr!("Target frequency"),
                    &mut self.setup.target,
                    0.125..=10.,
                    " GHz",
                ),
                (tr!("Length step"), &mut self.setup.step, 0.01..=100., " mm"),
                (tr!("Grid pitch"), &mut self.setup.pitch, 0.25..=4., " mm"),
            ]
            .into_iter()
            .enumerate()
            {
                if multi && idx == 0 {
                    continue;
                }
                ui.label(label);
                ui.add(
                    egui::DragValue::new(v)
                        .range(range)
                        .speed(0.01)
                        .min_decimals(3)
                        .suffix(unit),
                );
                ui.end_row();
            }
        });
        ui.checkbox(&mut self.setup.graded, tr!("Coarsen outer air grid"));
        panel::air_setting(ui, &mut self.setup.air_mm);
        app.view3d.air_mm = self.setup.air_mm;
        ui.checkbox(
            &mut self.setup.extended,
            tr!("Large grids (up to 400 MB, several minutes)"),
        );
        if self.setup.extended {
            ui.horizontal_wrapped(|ui| {
                ui.label("T");
                for n in [1, 2, 4] {
                    ui.selectable_value(&mut self.setup.duration, n, format!("×{n}"));
                }
            });
        }
        if self.stamp != stamp || old != self.setup {
            self.stamp = stamp;
            self.reset_results();
        }
        if let Some(job) = &self.job {
            let disconnected = loop {
                match job.rx.try_recv() {
                    Ok(row) => self.rows.push(row),
                    Err(mpsc::TryRecvError::Empty) => break false,
                    Err(mpsc::TryRecvError::Disconnected) => break true,
                }
            };
            let pct = job.progress.load(Ordering::Relaxed).min(100);
            if self.rows.len() == OFFSETS.len() {
                self.job = None;
            } else if disconnected {
                self.failed = true;
                self.job = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{}/{} · {pct}%",
                        self.rows.len() + 1,
                        OFFSETS.len()
                    ));
                    if ui.button(tr!("Cancel")).clicked() {
                        self.job = None;
                        self.rows.clear();
                    }
                });
            }
        } else if ui
            .add_enabled(
                !s.feed_to.is_empty() && !app.locked() && self.setup.valid_bands(),
                egui::Button::new(tr!("Compare 5 lengths")),
            )
            .clicked()
        {
            self.rows.clear();
            self.failed = false;
            self.job = Some(Job::start(app, s.clone(), self.setup.clone()));
        }
        if self.failed {
            ui.colored_label(
                theme::WARN,
                tr!("Simulation failed. Change the grid or band."),
            );
        }
        if !self.rows.is_empty() {
            let mut estimates = self.rows.iter().filter_map(|r| r.estimate.as_ref().ok());
            if let Some(mut gaps) = estimates.next().map(|e| e.air_min_mm) {
                for estimate in estimates {
                    for (min, gap) in gaps.iter_mut().zip(estimate.air_min_mm) {
                        *min = min.min(gap);
                    }
                }
                let [x, y, z] = gaps;
                ui.small(format!(
                    "{} · min X {x:.2} / Y {y:.2} / Z {z:.2} mm",
                    tr!("Air to PML")
                ));
            }
            if self
                .rows
                .iter()
                .any(|row| row.estimate.as_ref().is_ok_and(|e| e.reduced))
            {
                ui.colored_label(
                    theme::WARN,
                    tr!("Air gap reduced to fit budget. Check low frequencies separately."),
                );
            }
            egui::Grid::new("tune results").show(ui, |ui| {
                ui.label("mm");
                ui.label(if multi { "GHz" } else { "X≈0 GHz" });
                ui.label(if multi { "min RL dB" } else { "RL dB @50 Ω" });
                ui.end_row();
                for row in &self.rows {
                    ui.label(format!("{:.3}", row.length.to_f64(Unit::Mm)));
                    match &row.estimate {
                        Ok(e) if multi => {
                            for (i, b) in e.bands.iter().enumerate() {
                                if i > 0 {
                                    ui.end_row();
                                    ui.label("");
                                }
                                ui.label(format!("{:.3}–{:.3}", b.ghz[0], b.ghz[1]))
                                    .on_hover_text(format!(
                                        "X≈0 GHz: {:?} · PML mm: {:.2?}",
                                        b.crossing_ghz, b.air_min_mm
                                    ));
                                ui.label(format!(
                                    "{:.2}{}",
                                    b.min_rl_db,
                                    if b.provisional { " *" } else { "" }
                                ));
                            }
                        }
                        Ok(e) => {
                            ui.label(e.crossing.map_or_else(|| "—".into(), |x| format!("{x:.4}")));
                            ui.label(format!(
                                "{:.2}{}",
                                e.rl,
                                if e.provisional { " *" } else { "" }
                            ));
                        }
                        Err(msg) => {
                            ui.colored_label(theme::WARN, "⚠ DRC / FDTD")
                                .on_hover_text(msg);
                            ui.label("—");
                        }
                    }
                    ui.end_row();
                }
            });
            ui.small(if multi {
                tr!("Maximize worst RL across bands. * Uncertain")
            } else {
                tr!("RL at target · * uncertain · — no crossing or invalid")
            });
            if self.job.is_none()
                && !self.failed
                && let Some(length) = best(&self.rows, self.setup.target)
            {
                ui.horizontal(|ui| {
                    if ui.button(tr!("Use suggested length")).clicked() {
                        *self.setup.dimension(s) = length;
                    }
                    ui.label(format!("{:.3} mm", length.to_f64(Unit::Mm)));
                });
            }
        }
        self.job.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn band_bounds() {
        let mut cfg = Setup {
            bands_ghz: vec![[0.7, 0.8], [2.4, 2.484]],
            ..Setup::default()
        };
        assert!(cfg.valid_bands());
        cfg.bands_ghz[1][0] = 0.75;
        assert!(!cfg.valid_bands());
    }
    #[test]
    fn recommendation_requires_a_crossing_and_prefers_reliable_results() {
        let row = |n, crossing, rl, provisional| Row {
            length: Nm::new(n),
            estimate: Ok(Estimate {
                bands: vec![],
                air_min_mm: [0.; 3],
                reduced: false,
                crossing,
                rl,
                provisional,
            }),
        };
        let mut rows = vec![
            row(1, None, 45., false),
            Row {
                length: Nm::new(0),
                estimate: Err(String::new()),
            },
        ];
        assert_eq!(best(&rows, 2.44), None);
        rows.extend([
            row(2, Some(2.44), 15., true),
            row(3, Some(2.5), 25., false),
            row(4, Some(2.45), 2., false),
            row(5, Some(2.45), 10., false),
        ]);
        assert_eq!(best(&rows, 2.44), Some(Nm::new(5)));
    }

    #[test]
    #[ignore = "Fine-grid check on the example board, run with --profile ci"]
    fn fine_length_check() {
        let app = App::open(Some(crate::tests::example::with_board("fine-tune")), false);
        let mut spec = crate::antenna_design::existing(&app).unwrap();
        let cfg = Setup {
            target: 2.44,
            pitch: 0.65,
            extended: true,
            duration: 4,
            ..Setup::default()
        };
        for length in [18, 19, 17, 20] {
            spec.length = Nm::new(length * 1_000_000);
            let (board, _) = trial(&app.board, &app.rules, &spec).unwrap();
            let e = estimate(&board, &cfg, &AtomicUsize::new(0)).unwrap();
            eprintln!("{length} mm {e:?}");
            assert!(e.rl.is_finite());
        }
    }
}
