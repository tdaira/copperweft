//! The same project is written by the window (a person) and by the tools (the AI). **Never at the same time.**
//!
//! # The rules
//!
//! The AI rewrites the project's files as a separate process, through the tools ([`crate::cli`]).
//!
//! - **While the AI is working, the window locks editing.** The person only looks (pan the view,
//!   zoom, select to check, write the next instruction, stop). Only the AI writes, so
//!   there is no need to think about whose change survives
//! - **The window loads each move of the AI as it happens.** The person watches the progress, and if it is
//!   not going well, can stop it midway ([`crate::App::ai_stop`])
//!
//! The alternative — both editing, writing in turn after each move — needs an intricate ordering (make the AI wait
//! while the person is dragging, undo a move made on a stale board, …), and the person can no longer tell
//! "will my move go through right now". So the window locks.
//!
//! # The 2 guards that remain all the same
//!
//! There are those who run tools from outside the window (a person at a terminal, the last move of an AI still
//! running just after being stopped), so writing itself is guarded.
//!
//! - **The pen.** Held only while writing or reading (`<project>.pen`). Nobody else reads a
//!   half-written file
//! - **The revision.** Advanced by 1 on every write (`revision.json`). **A tool writes only if the revision is still
//!   the one it read**: if someone wrote while it was thinking, its answer to the old board
//!   would erase that
//!
//! # If someone crashes while holding the pen
//!
//! A pen older than [`STALE`] is treated as having no holder and is taken away.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use copperweft_i18n::tr;
use copperweft_project::REVISION_FILE;
use serde::{Deserialize, Serialize};

/// A pen whose beat is older than this is treated as one whose holder has crashed.
pub(crate) const STALE: Duration = Duration::from_secs(15);

const BEAT_FILE: &str = "beat";

/// The project's revision. Advances by 1 on every write.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Stamp {
    pub(crate) revision: u64,
    /// Who wrote last, and what they did (`window`, `board route 8` and so on).
    /// The window uses it to show the person "what changed".
    #[serde(default)]
    pub(crate) by: String,
}

impl Stamp {
    /// Revision 0 if there is none (a project nothing has written to yet).
    pub(crate) fn read(project: &Path) -> Stamp {
        std::fs::read_to_string(project.join(REVISION_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub(crate) fn write(&self, project: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|why| why.to_string())?;
        std::fs::write(project.join(REVISION_FILE), text + "\n").map_err(|why| why.to_string())
    }
}

fn pen_path(project: &Path) -> PathBuf {
    let mut name = project
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push(".pen");
    project.with_file_name(name)
}

/// The pen. While it is held, only the holder reads and writes this project.
/// Letting go (dropping it) lets the next one take it.
#[derive(Debug)]
pub(crate) struct Pen {
    path: PathBuf,
}

impl Pen {
    /// Takes the pen. If someone else holds it, waits up to `wait`; `None` if it cannot be taken.
    pub(crate) fn take(project: &Path, wait: Duration) -> Option<Pen> {
        Self::try_take(project, wait).ok().flatten()
    }

    /// A timeout means another writer still owns the pen. Filesystem errors
    /// need a different remedy and are passed on to the caller.
    pub(crate) fn try_take(project: &Path, wait: Duration) -> std::io::Result<Option<Pen>> {
        // Once the AI work area exists the sandboxed CLI can lock the
        // document there without write access to all its siblings. Wait for
        // any pre-existing writer before moving to the shared work area.
        let original = pen_path(project);
        let work = project.with_file_name("ai-work");
        let started = Instant::now();
        loop {
            let in_work = work.is_dir();
            let path = if in_work && !original.exists() {
                work.join(
                    original
                        .file_name()
                        .ok_or_else(|| std::io::Error::other("invalid lock path"))?,
                )
            } else {
                original.clone()
            };
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    let pen = Pen { path };
                    if pen.path == original && work.is_dir() {
                        drop(pen);
                        continue;
                    }
                    let _ = std::fs::write(pen.path.join(BEAT_FILE), b"");
                    return Ok(Some(pen));
                }
                Err(why) if why.kind() == std::io::ErrorKind::AlreadyExists => {
                    if is_stale(&path) {
                        // The holder has crashed. Take it away and try to take it once more
                        clear_stale(&path)?;
                        continue;
                    }
                }
                // There is no place to put it, or it cannot be written. Waiting will not help
                Err(e) => return Err(e),
            }
            if started.elapsed() >= wait {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Another waiter may clear the same abandoned pen first. That is not an
/// error: the pen is free either way, so try to take it again.
fn clear_stale(pen: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(pen) {
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn is_stale(pen: &Path) -> bool {
    let touched = std::fs::metadata(pen.join(BEAT_FILE))
        .or_else(|_| std::fs::metadata(pen))
        .and_then(|meta| meta.modified());
    match touched {
        Ok(when) => SystemTime::now()
            .duration_since(when)
            .is_ok_and(|age| age > STALE),
        // It was let go while we were looking
        Err(_) => false,
    }
}

/// How often the revision is looked at when the AI is not working.
const IDLE_CHECK: Duration = Duration::from_millis(500);

impl crate::App {
    /// Whether editing is locked. **While the AI is working, the person cannot edit.**
    pub(crate) fn locked(&self) -> bool {
        self.ai.is_running()
    }

    /// The start of a frame. Loads what others (the AI, tools run from a terminal) wrote.
    pub(crate) fn share_begin(&mut self, ctx: &eframe::egui::Context) {
        let Some(project) = self.path.clone().filter(|path| path.is_dir()) else {
            return;
        };
        if self.locked() {
            // Even if the person does nothing, go and look at what the AI wrote
            ctx.request_repaint_after(Duration::from_millis(300));
        } else if self
            .stamp_checked
            .is_some_and(|at| at.elapsed() < IDLE_CHECK)
        {
            return;
        }
        self.stamp_checked = Some(Instant::now());
        self.route_snapshot = crate::route_progress::Snapshot::read(&project);
        self.pull(&project);
    }

    /// Loads the project if its revision differs from the one in hand.
    fn pull(&mut self, project: &Path) {
        // Let the user finish or cancel the active dialog before replacing its board.
        if self.review_panel.is_some() {
            return;
        }
        let disk = Stamp::read(project);
        if disk.revision == self.revision {
            return;
        }
        if self.is_modified() {
            // There are unsaved moves (a tool was run from a terminal). **Do not silently throw them away**
            if !self.locked() && self.stale_told != disk.revision {
                self.stale_told = disk.revision;
                self.status = tr!(
                    "The project was rewritten elsewhere ({by}). \
                     Saving will overwrite it with what is here",
                    by = disk.by
                );
            }
            return;
        }
        // Do not read something that is in the middle of being written. If the pen cannot be taken, try in the next frame
        let Some(pen) = Pen::take(project, Duration::from_millis(250)) else {
            return;
        };
        let loaded = self.reload();
        drop(pen);
        if !loaded {
            return;
        }
        self.status = tr!("Loaded: {by}", by = disk.by);
    }

    /// Reads the project again and replaces only the design.
    /// **The window's stance (where it is looking, the tool, the tab, the layer visibility) is kept**: if the
    /// screen went back to the whole-board view every time the AI made a move, the progress could not be watched.
    pub(crate) fn reload(&mut self) -> bool {
        let Some(project) = self.path.clone() else {
            return false;
        };
        let fresh = Self::open(Some(project), false);
        if fresh.open_failed {
            self.status = fresh.status;
            return false;
        }
        self.review_panel = None;
        self.focus_mark = None;
        self.board = fresh.board;
        self.settings = fresh.settings;
        self.replace_rules(fresh.rules);
        self.rule_text = fresh.rule_text;
        self.fab_text = fresh.fab_text;
        self.role_text = fresh.role_text;
        self.symbols = fresh.symbols;
        self.schematic = fresh.schematic;
        // The positions themselves were replaced. Undoing an earlier move has nowhere to go back to
        self.sheet.moves.clear();
        self.sheet.unmoves.clear();
        // **The page being shown belongs to the window.** It is not replaced by the "page last shown" that
        // someone else wrote: otherwise the page the person is looking at would change every time the AI makes a move
        let page = self.workflow.page;
        self.workflow = fresh.workflow;
        self.workflow.page = page;
        self.revision = fresh.revision;
        self.antenna_steps.clear();
        self.view3d.designer = None;
        self.editor.board_replaced(&self.board);
        self.view3d.highlight(Vec::new());
        self.view3d
            .fdtd
            .sync_board(&self.board, (self.editor.edits(), self.extra_edits));
        self.saved_edits = self.editor.edits();
        self.saved_extra = self.extra_edits;
        // What was built for, or copied from, the old board is thrown away
        self.proposal = None;
        self.part_shown = None;
        self.sheet.invalidate();
        true
    }

    /// The end of a frame. **The last guard of the lock.** Every entrance on screen is blocked, but
    /// if the design changed while the AI was working, through an entrance someone forgot to block, that one move is undone.
    /// Otherwise the AI moves on while the window alone is looking at a different board.
    pub(crate) fn share_end(&mut self) {
        if !self.locked() || !self.is_modified() {
            return;
        }
        if self.reload() {
            self.status =
                tr!("Editing is locked while the AI is working. The last action was undone").into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cw-share-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("p.cwft")).expect("scratch directory");
        dir.join("p.cwft")
    }

    /// There is 1 pen. While it is held it cannot be taken; once let go, it can.
    #[test]
    fn only_one_holds_the_pen_at_a_time() {
        let project = scratch("one");
        let first = Pen::take(&project, Duration::ZERO).expect("the first take succeeds");
        assert!(Pen::take(&project, Duration::from_millis(30)).is_none());
        drop(first);
        assert!(Pen::take(&project, Duration::ZERO).is_some());
        let _ = std::fs::remove_dir_all(project.parent().expect("parent"));
    }

    /// The stamp reads back as written. Revision 0 if there is none.
    #[test]
    fn the_stamp_reads_back_and_starts_at_zero() {
        let project = scratch("stamp");
        assert_eq!(Stamp::read(&project).revision, 0);
        let stamp = Stamp {
            revision: 7,
            by: "board route 8".into(),
        };
        stamp.write(&project).expect("writable");
        assert_eq!(Stamp::read(&project), stamp);
        let _ = std::fs::remove_dir_all(project.parent().expect("parent"));
    }

    /// A pen whose holder crashed and whose beat has grown old is taken over.
    #[test]
    fn a_pen_left_by_a_dead_holder_is_taken_over() {
        let project = scratch("stale");
        let abandoned = Pen::take(&project, Duration::ZERO).expect("taken");
        let beat = abandoned.path.join(BEAT_FILE);
        std::mem::forget(abandoned);
        let old = SystemTime::now() - STALE - Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&beat)
            .and_then(|file| file.set_modified(old))
            .expect("age the beat");
        assert!(Pen::take(&project, Duration::ZERO).is_some());
        let _ = std::fs::remove_dir_all(project.parent().expect("parent"));
    }
    /// Two waiters can find the same dead pen. The one that comes second
    /// finds it already gone, and that must not fail the save.
    #[test]
    fn a_dead_pen_cleared_by_another_waiter_is_not_an_error() {
        let project = scratch("cleared");
        let pen = pen_path(&project);
        std::fs::create_dir(&pen).unwrap();
        clear_stale(&pen).expect("first waiter clears it");
        clear_stale(&pen).expect("second waiter finds it gone");
        assert!(Pen::try_take(&project, Duration::ZERO).unwrap().is_some());
        let _ = std::fs::remove_dir_all(project.parent().expect("parent"));
    }
    #[test]
    fn creating_the_ai_workspace_does_not_bypass_a_writer() {
        let project = scratch("workspace");
        let first = Pen::take(&project, Duration::ZERO).unwrap();
        let work = project.with_file_name("ai-work");
        std::fs::create_dir_all(&work).unwrap();
        assert!(Pen::take(&project, Duration::ZERO).is_none());
        drop(first);
        let second = Pen::take(&project, Duration::ZERO).unwrap();
        assert!(second.path.starts_with(&work));
        assert!(Pen::take(&project, Duration::ZERO).is_none());
    }
}
