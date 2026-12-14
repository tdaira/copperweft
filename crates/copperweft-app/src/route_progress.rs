//! The routing command runs in another process. Publish counters only, never
//! provisional copper. Missing, stale or unreadable progress cannot affect a design.
use copperweft_i18n::tr;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Stage {
    Check,
    Search(usize),
    Prune,
    Trim,
    Vias,
    Bends,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pass: usize,
    round: usize,
    checked: Option<(usize, usize)>,
    stage: Stage,
    index: usize,
    total: usize,
}

fn path(project: &Path) -> PathBuf {
    let mut name = project.file_name().unwrap_or_default().to_owned();
    name.push(".route.json");
    project.with_file_name("ai-work").join(name)
}

#[derive(Default)]
pub(crate) struct Reporter {
    file: Option<PathBuf>,
    last: Cell<Option<(Instant, Stage)>>,
    pass: usize,
    round: usize,
    checked: Option<(usize, usize)>,
}

impl Reporter {
    pub(crate) fn start(&mut self, project: &Path) {
        let file = path(project);
        if file.parent().is_some_and(Path::is_dir) {
            self.file = Some(file);
            self.step(Stage::Check, 0, 0);
        }
    }

    pub(crate) fn round(&mut self, pass: usize, round: usize) {
        self.pass = pass;
        self.round = round;
        self.step(Stage::Check, 0, 0);
    }

    pub(crate) fn checked(&mut self, unrouted: usize, errors: usize) {
        self.checked = Some((unrouted, errors));
    }

    pub(crate) fn step(&self, stage: Stage, index: usize, total: usize) {
        let Some(file) = &self.file else { return };
        if self.last.get().is_some_and(|(t, previous)| {
            previous == stage && t.elapsed() < Duration::from_millis(500)
        }) {
            return;
        }
        self.last.set(Some((Instant::now(), stage)));
        let state = Snapshot {
            pass: self.pass,
            round: self.round,
            checked: self.checked,
            stage,
            index,
            total,
        };
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        if let Ok(bytes) = serde_json::to_vec(&state)
            && fs::write(&tmp, bytes)
                .and_then(|()| fs::rename(&tmp, file))
                .is_err()
        {
            let _ = fs::remove_file(tmp);
        }
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        if let Some(file) = &self.file {
            let _ = fs::remove_file(file);
        }
    }
}

impl Snapshot {
    pub(crate) fn read(project: &Path) -> Option<Self> {
        let file = path(project);
        let info = fs::metadata(&file).ok()?;
        if info.len() > 4096 || info.modified().ok()?.elapsed().ok()? > Duration::from_secs(60) {
            return None;
        }
        serde_json::from_slice(&fs::read(file).ok()?).ok()
    }

    #[allow(clippy::cast_precision_loss)] // Only bar width uses floats. Counts stay exact.
    pub(crate) fn show(self, ui: &mut egui::Ui) {
        let stage = match self.stage {
            Stage::Check => "DRC".to_owned(),
            Stage::Search(iteration) => format!("{} · {iteration}", tr!("Autorouting")),
            Stage::Prune => tr!("Checking redundant tracks").to_owned(),
            Stage::Trim => tr!("Trimming tracks").to_owned(),
            Stage::Vias => tr!("Checking vias").to_owned(),
            Stage::Bends => tr!("Reducing bends").to_owned(),
        };
        ui.horizontal_wrapped(|ui| {
            if self.pass > 0 {
                ui.strong(tr!(
                    "Pass {pass} · Round {round}",
                    pass = self.pass,
                    round = self.round
                ));
            }
            ui.label(stage);
            if self.total > 0 {
                ui.add(
                    egui::ProgressBar::new(self.index as f32 / self.total as f32)
                        .desired_width(132.0)
                        .text(format!("{} / {}", self.index, self.total)),
                );
            }
            if let Some((unrouted, errors)) = self.checked {
                ui.weak(tr!(
                    "Last check · {left} unrouted · {errors} DRC errors",
                    left = unrouted,
                    errors = errors
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, headless::Window, tests::example::with_circuit};

    #[test]
    fn the_dock_shows_updates_without_writing_the_design() {
        let project = with_circuit("routing-progress");
        fs::create_dir_all(project.with_file_name("ai-work")).unwrap();
        let mut app = App::open(Some(project.clone()), false);
        let revision = app.revision;
        let mut window = Window::new(1400.0, 900.0);
        let mut reporter = Reporter::default();
        reporter.start(&project);
        reporter.round(2, 1);
        reporter.checked(37, 4);
        reporter.step(Stage::Bends, 320, 1003);
        app.share_begin(&window.ctx);
        window.settle(&mut app);
        let text = window.texts().join(" ");
        for label in [
            "Pass 2",
            "Reducing bends",
            "320 / 1003",
            "37 unrouted",
            "4 DRC errors",
        ] {
            assert!(text.contains(label), "{label} missing: {text}");
        }
        if std::env::var_os("CW_SHOT").is_some() {
            window.save("route-progress");
        }
        assert!(Snapshot::read(&project.with_file_name("other.cwft")).is_none());
        reporter.step(Stage::Vias, 4, 5);
        app.stamp_checked = None;
        app.share_begin(&window.ctx);
        assert_eq!(app.route_snapshot.unwrap().stage, Stage::Vias);
        drop(reporter);
        app.stamp_checked = None;
        app.share_begin(&window.ctx);
        assert!(app.route_snapshot.is_none());
        assert_eq!(crate::share::Stamp::read(&project).revision, revision);
        assert!(!app.is_modified());
    }

    #[test]
    fn interrupted_or_invalid_progress_is_ignored() {
        let dir = std::env::temp_dir().join(format!("cw-expired-{}", std::process::id()));
        fs::create_dir_all(dir.join("ai-work")).unwrap();
        let project = dir.join("test.cwft");
        let mut reporter = Reporter::default();
        reporter.start(&project);
        assert!(Snapshot::read(&project).is_some());
        fs::File::options()
            .write(true)
            .open(path(&project))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(90))
            .unwrap();
        assert!(Snapshot::read(&project).is_none());
        fs::write(path(&project), "{").unwrap();
        assert!(Snapshot::read(&project).is_none());
    }
}
