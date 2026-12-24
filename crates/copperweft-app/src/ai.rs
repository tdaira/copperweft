//! Giving instructions to the AI from the window.
//!
//! # How it works
//!
//! The person writes an instruction. The window saves the project, takes a
//! backup, and then starts the AI (by default the local `claude` command) as a
//! separate process. The AI rewrites the project's files with the tools in
//! [`crate::cli`].
//!
//! # While the AI is working
//!
//! **The person's editing is locked** ([`crate::share`]). Only the AI writes, so
//! nobody has to think about whose change survives. In the meantime the person can:
//!
//! - **Watch.** The window reloads after every step the AI takes, so progress is
//!   visible as it happens, and what the AI says and runs is listed in the
//!   log as it goes ([`crate::ai_steps`])
//! - **Stop it.** If it is not going well, it can be stopped partway (the stop
//!   button of the dock, [`App::ai_dock`])
//! - **Write the next instruction.** It is handed over in order once the AI is free
//!
//! # Why a separate process
//!
//! - **The AI and the person use the same tools.** If the AI had a back door of
//!   its own, a person could not reproduce a design the AI made by the same
//!   steps. The tools can be typed in a terminal as they are
//! - Both providers take the brief on stdin. Codex uses the local CLI login.
//!   COPPERWEFT_AI_COMMAND replaces the default Claude command only.
//!
//! # What stays in the person's hands
//!
//! - **The page being looked at belongs to the person.** The AI can fix both the
//!   schematic and the board, but it cannot change which page the person's
//!   window is showing ([`crate::App::reload`] keeps it)
//! - **The person does the checking.** The AI is made to write in its report
//!   whenever it changes the circuit (it may fix the circuit for the board's
//!   sake, but not silently)
//! - **It can be stopped and undone.** A working AI can be stopped, and the
//!   project can be reverted to the backup taken before asking
//!   (`<project>.before-ai`)

mod attachments;
use attachments::Attachment;
use std::collections::VecDeque;
use std::io::{BufRead as _, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use copperweft_i18n::tr;

use eframe::egui;

use crate::App;
use crate::ai_program::{self, called, written};
use crate::ai_steps::{Did, Listener, Step, Steps};
use crate::design::{LogEntry, Note, Page};
use crate::theme;

/// The guide given to the AI (`docs/AI_DESIGN.md`). **Shipped together with the
/// tools** — the versions never drift apart.
pub(crate) const GUIDE: &str = include_str!("../../../docs/AI_DESIGN.md");

/// What the guide leaves out and names: the description of a file one command
/// takes, **read when that command is needed** (`copperweft-app guide <topic>`).
///
/// The guide goes to the AI whole with every request, so it holds only the
/// steps and the table of commands; a file format and its fine points, needed
/// only while writing that one file, are here.
pub(crate) const TOPICS: [(&str, &str); 5] = [
    ("library", include_str!("../../../docs/ai/library.md")),
    ("outline", include_str!("../../../docs/ai/outline.md")),
    ("zone", include_str!("../../../docs/ai/zone.md")),
    ("keepout", include_str!("../../../docs/ai/keepout.md")),
    ("antenna", include_str!("../../../docs/ai/antenna.md")),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Provider {
    #[default]
    Editor,
    Astra,
}

impl Provider {
    fn label(self) -> &'static str {
        match self {
            Self::Editor if std::env::var_os("COPPERWEFT_AI_COMMAND").is_some() => {
                "Custom · COPPERWEFT_AI_COMMAND"
            }
            Self::Editor => "Claude Code · Opus",
            Self::Astra => "GPT-6.3 Astra",
        }
    }
}

/// State of the bar for talking with the AI.
#[derive(Default)]
pub(crate) struct AiPanel {
    pub(crate) provider: Provider,
    /// The instruction being written.
    pub(crate) instruction: String,
    running: Option<Run>,
    /// Why the last press of "Ask the AI" started nothing. Shown beside the button: the bar at the
    /// bottom of the window is easily missed.
    notice: Option<String>,
    /// The next instructions, written while the AI was working. Handed over in
    /// order once it is free.
    queue: VecDeque<Request>,
    files: Vec<Attachment>,
    file_error: Option<String>,
    /// For tests: replaces the command to start (program first, then arguments).
    pub(crate) command_override: Option<Vec<String>>,
    /// Whether the log (instructions and replies so far) is open.
    pub(crate) log_open: bool,
    /// What the AI did in the run that is going on, or in the last one.
    steps: Steps,
    /// The person folded the steps of a working AI away: only the newest is
    /// shown. **Kept from one run to the next** — someone who finds the list
    /// too much does not want it back with every instruction.
    pub(crate) steps_folded: bool,
    /// The steps of the run that ended are shown under its reply.
    pub(crate) past_steps_open: bool,
}

struct Request {
    instruction: String,
    files: Vec<Attachment>,
}

struct Run {
    receiver: mpsc::Receiver<Finished>,
    started: Instant,
    /// The page the person was looking at when they asked.
    page: Page,
    /// The running AI process. Needed to stop it.
    child: Arc<Mutex<Option<Child>>>,
    /// The person stopped it.
    stopped: Arc<AtomicBool>,
    /// What Claude Code was given to read. Held for as long as the run: it is removed when the
    /// run ends in any way, or the window closes.
    _guide: Option<GuideFile>,
    attachments: Option<tempfile::TempDir>,
}

/// How a run ended. **Said by kind, never read back out of a sentence.**
struct Finished {
    /// `None`: the AI finished and `text` is its reply. Otherwise what the
    /// window records in its place, with `text` as that note's data.
    note: Option<Note>,
    text: String,
}

impl Finished {
    fn lost() -> Self {
        Self {
            note: Some(Note::Lost),
            text: String::new(),
        }
    }

    /// The AI did what it was asked (even if it said nothing about it).
    fn ok(&self) -> bool {
        matches!(self.note, None | Some(Note::Silent))
    }
}

impl AiPanel {
    pub(crate) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The number of instructions waiting their turn.
    pub(crate) fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// What the AI did in the run that is going on, or in the last one.
    pub(crate) fn steps(&self) -> Vec<Step> {
        self.steps
            .lock()
            .map(|steps| steps.clone())
            .unwrap_or_default()
    }
}

/// Where the backup taken before a run goes.
fn snapshot_path(project: &Path) -> PathBuf {
    let mut name = project
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".before-ai");
    project.with_file_name(name)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Where the library is. Decided the same way as the tools ([`crate::cli`]): the
/// environment variable, or else `library/` beside the project.
pub(crate) fn library_beside(project: &Path) -> PathBuf {
    std::env::var_os("COPPERWEFT_LIBRARY").map_or_else(
        || {
            project
                .parent()
                .map_or_else(|| PathBuf::from("library"), |parent| parent.join("library"))
        },
        PathBuf::from,
    )
}

/// How many past exchanges go into the request text, and how long each may be.
const HISTORY: usize = 8;
const HISTORY_CHARS: usize = 600;

/// The request text given to the AI. Puts **the page the person is looking at,
/// the person's instruction, the exchanges so far and where the tools are** into
/// one text.
///
/// The AI is started afresh for every request, so it does not remember what it
/// was asked or what it did before. The end of the log is passed along so that
/// "move that crystal a bit further right" makes sense.
pub(crate) fn brief(
    page: Page,
    instruction: &str,
    history: &[LogEntry],
    project: &Path,
    library: &Path,
    tool: &Path,
    limited: bool,
) -> String {
    // Only the default command is handed the guide as its system prompt; a
    // replacement has to read it
    let guide = if limited {
        "(the same text is in the system prompt)"
    } else {
        "(read it with this command before you start)"
    };
    let folder = project.parent().unwrap_or_else(|| Path::new("."));
    // **What it was started with, said outright.** The default command
    // ([`command`]) allows this tool, files under the project's folder and
    // the web, and nothing asks the person for more during a run. An AI that
    // is not told tries `ls`, `mkdir`, `curl`; each is refused, and each
    // refusal is a turn spent on nothing. A replacement command comes with
    // whatever its own author allowed, so it is told nothing here.
    let limits = if limited {
        format!(
            "## What you can run\n\n\
             You were started with a fixed set of tools. Nobody is asked for more while you work: \
             anything outside the set is refused, and trying it only costs time.\n\
             - **Shell: only `{tool}`.** No `ls`, `cd`, `mkdir`, `cat`, `curl`, `unzip`, `python` or any other \
             program, alone or joined to this one with `&&`, `;` or a pipe{one}\n\
             - **Files: Read, Write, Edit, Glob and Grep, under `{folder}` only.** List files with Glob, not `ls`. \
             A folder is made by writing a file in it. The program's own source and examples are outside \
             that folder and cannot be read\n\
             - **Web: WebSearch and WebFetch** read pages. **A file is brought in with \
             `{tool} fetch <https URL> <folder>`**: it is downloaded into the folder (under `{folder}`; \
             use `ai-work/…`) and, if it is a `.zip`, unpacked there, and the reply lists the files — \
             a reference layout, a datasheet PDF, a manufacturer's footprints. Then Read them. \
             KiCad files (`.kicad_sym`, `.kicad_mod`) are imported by giving their https URL to `lib import-…`\n\n",
            tool = called(tool),
            folder = written(folder),
            // PowerShell's chains are refused even when every part of them is allowed
            one = if cfg!(windows) {
                ". One command at a time: two of these joined together are refused too"
            } else {
                ""
            },
        )
    } else {
        String::new()
    };
    let mut before = String::new();
    let from = history.len().saturating_sub(HISTORY);
    for entry in &history[from..] {
        let who = match entry.who.as_str() {
            "human" => "Person",
            "ai" => "AI",
            _ => "Tool",
        };
        // The window's own notes in English too, like the rest of the prompt
        let said = entry.english();
        let text: String = said.chars().take(HISTORY_CHARS).collect();
        let cut = if said.chars().count() > HISTORY_CHARS {
            "…"
        } else {
            ""
        };
        // The page by its command name, not its label: the prompt is English
        // whatever language the window is in.
        before.push_str(&format!("- {who} ({}): {text}{cut}\n", entry.page.key()));
    }
    if before.is_empty() {
        before.push_str("(nothing yet)\n");
    }
    format!(
        "You are designing a circuit board in Copperweft. The person is looking at \"{label}\" (`{key}`) right now.\n\
         Read the instruction as being about that page first, and when you are done report briefly what you did.\n\n\
         **The schematic and the layout are two pages of one design, and you may go back and forth between them.** \
         Fixing the circuit for the board's sake (swapping pins, adding a component, changing a value) and \
         bringing the board up to date after fixing the circuit are both part of the job you were asked to do. However:\n\
         - Whenever you change the circuit, always write in your report what you changed and why (the person re-checks the schematic)\n\
         - Whenever you change the circuit, look at the work left on the board (`board_left` in `status`) and, \
         if the board already exists, finish it (place the components you added, re-route the tracks that were dropped)\n\
         - Do not change the page the person is looking at (do not run `page go`)\n\n\
         ## Instruction from the person\n\n{instruction}\n\n\
         ## Exchanges so far (oldest first)\n\n{before}\n\
         ## The person is watching\n\n\
         While you work, the person's window has editing locked, and the person sees the result of each \
         step you take on screen, together with what you say and each command you run. \
         If they think it is not going well, they stop you partway.\n\
         - Before a step that takes a while, say in one short line what you are about to do\n\
         - Proceed in small steps (place → look at the picture → route).\n\
         - Do not rebuild anything you were not asked to. Leave components the person moved earlier and tracks the person drew \
         as they are unless instructed otherwise\n\
         - If a tool refuses with \"someone else rewrote it\", read the current state again \
         (`status`, `board placement`, `circuit show`) and run it once more\n\n\
         ## Tools\n\n\
         - Design: `{tool} do {project} --library {library} <command…>`\n\
         - Live inventory: only when requested, use `board stock mouser`, `board stock digikey` or `board stock both` per the guide. Never ask for keys or put them in the prompt.\n\
         - Library: `{tool} lib --library {library} <command…>`\n\
         - Guide: `{tool} guide` {guide}\n\n\
         {limits}\
         Put dimension tables and circuit files (JSON) in `{work}`.\n\
         Start by looking at the current state with `status`. \
         Follow the current guide even if older messages mention obsolete commands. \
         For a new design in an empty project, design from scratch using the requested functions, datasheets and library parts. \
         Create a fresh circuit.json and save each coherent block with `circuit apply`, retaining earlier blocks. \
         Run `circuit erc` and `schematic layout`. If layout or routing was requested, continue through placement, \
         `board route` and `board check` even when the schematic page is open. \
         For a complete compact board, follow the guide through placement, `board compact`, routing and saved `board check --all`. \
         If constraints conflict or changing requirements needs permission, stop before the change. Start your final reply with [NEEDS_INPUT] and ask for a choice with tradeoffs in the user’s language. \
         Keep completed work if routing stalls. Never enable filled_capped_vias without explicit user approval.\n\
         What the person checks: {check}\n",
        label = page.label(),
        key = page.key(),
        tool = called(tool),
        project = written(project),
        library = written(library),
        work = written(&folder.join("ai-work")),
        check = page.what_to_check(),
    )
}

/// The command to start. The request text is passed on standard input.
///
/// The model Claude Code is asked for. **A name for the newest Opus, not one version**: it is the
/// one recommended for complex, many-step work, and the name moves on by itself when a newer one
/// comes out. Left out, the model would be whatever the person last chose for something else.
const CLAUDE_MODEL: &str = "opus";

/// The guide in a file of its own for one run of Claude Code, removed when it is let go.
///
/// A new file among the temporary ones: beside the project it would take the place of whatever
/// has the same name there.
struct GuideFile(PathBuf);

impl GuideFile {
    fn new() -> std::io::Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        // The AI is started in another folder than this program
        let path = std::path::absolute(std::env::temp_dir().join(format!(
            "copperweft-guide-{}-{now}-{}.md",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        )))?;
        // Never a file (or a link) that is already there
        let mut file = std::fs::File::create_new(&path)?;
        let guide = Self(path);
        file.write_all(GUIDE.as_bytes())?;
        Ok(guide)
    }
}

impl Drop for GuideFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The default is `claude -p` (runs Claude Code once without a window). The only
/// things allowed are running this tool, reading and writing files, and reading
/// the web. It is asked for its output as a stream, one event per line, so
/// that what it does can be shown while it does it ([`crate::ai_steps`]).
pub(crate) fn command(
    provider: Provider,
    network: bool,
    custom: Option<&[String]>,
    project: &Path,
    library: &Path,
    tool: &Path,
    guide: Option<&Path>,
) -> Command {
    let mut command = if provider == Provider::Astra {
        let bundled = Path::new(
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
        );
        let mut cmd = Command::new(if cfg!(target_os = "macos") && bundled.is_file() {
            bundled.to_path_buf()
        } else {
            ai_program::find("codex")
        });
        // The project may be in Downloads. Only its work area, board and
        // parts library should be writable, never the whole parent directory.
        cmd.current_dir(project.with_file_name("ai-work"))
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .args([
                "exec",
                "--ignore-user-config",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                "workspace-write",
                "-c",
                if network {
                    "sandbox_workspace_write.network_access=true"
                } else {
                    "sandbox_workspace_write.network_access=false"
                },
                "--json",
                "--model",
                "gpt-6.3-astra",
            ]);
        // With the person's settings left out, Codex on Windows has no sandbox chosen: it then
        // wants every command approved, and refuses them all because nobody can be asked.
        // This is the one that works without an administrator's setup.
        if cfg!(windows) {
            cmd.args(["-c", "windows.sandbox=unelevated"]);
        }
        cmd.arg("--add-dir")
            .arg(project)
            .arg("--add-dir")
            .arg(library)
            .arg("-");
        cmd
    } else {
        match custom {
            Some([program, args @ ..]) => {
                let mut command = Command::new(program);
                command.args(args);
                command
            }
            _ => {
                let mut command = Command::new(ai_program::find("claude"));
                command
                    .arg("-p")
                    .args(["--model", CLAUDE_MODEL])
                    // `stream-json` is refused without `--verbose`
                    .args(["--output-format", "stream-json", "--verbose"]);
                if let Some(guide) = guide {
                    // A file: as an argument the guide is longer than a whole command line
                    // may be on Windows
                    command.arg("--append-system-prompt-file").arg(guide);
                }
                command
                    .arg("--permission-mode")
                    .arg("acceptEdits")
                    .arg("--allowedTools")
                    .args(ai_program::allow(tool))
                    .args([
                        "Read",
                        "Write",
                        "Edit",
                        "Glob",
                        "Grep",
                        "WebSearch",
                        "WebFetch",
                    ]);
                command
            }
        }
    };
    if provider == Provider::Editor
        && let Some(parent) = project.parent().filter(|parent| parent.is_dir())
    {
        command.current_dir(parent);
    }
    if let Some(path) = ai_program::path_with(tool) {
        command.env("PATH", path);
    }
    command
        .env("COPPERWEFT_PROJECT", project)
        .env("COPPERWEFT_LIBRARY", library)
        .env("COPPERWEFT_TOOL", tool)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Runs the AI and returns what it said. The running process is put in `slot`
/// (so it can be stopped), and each line it prints is handed to `listener` as
/// it arrives.
fn run(
    mut command: Command,
    brief: &str,
    slot: &Mutex<Option<Child>>,
    stopped: &AtomicBool,
    mut listener: Listener,
) -> Finished {
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(why) => {
            return Finished {
                note: Some(Note::NotStarted),
                text: why.to_string(),
            };
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        // Carry on even if the write fails (if the other side merely ended
        // without reading, the reason shows up in its output)
        let _ = stdin.write_all(brief.as_bytes());
    }
    // Read the output on separate threads. Waiting without reading lets the
    // other side fill the pipe and stall
    let reader = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).trim().to_owned()
        })
    };
    // What it says is read **a line at a time**, so that each step is on the
    // screen when it happens and not when the run is over
    let said = child.stdout.take();
    let said = std::thread::spawn(move || {
        if let Some(pipe) = said {
            let mut pipe = std::io::BufReader::new(pipe);
            let mut line = Vec::new();
            while pipe.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
                listener.hear(&String::from_utf8_lossy(&line));
                line.clear();
            }
        }
        listener.report()
    });
    let complaint = reader(child.stderr.take().map(|pipe| Box::new(pipe) as _));
    if let Ok(mut held) = slot.lock() {
        *held = Some(child);
    }
    let status = loop {
        let waited = match slot.lock() {
            Ok(mut held) => match held.as_mut() {
                Some(child) => {
                    // **The stop signal is checked here too.** If the AI is stopped
                    // right after being asked, the stopping side cannot find the
                    // process yet and only the signal remains
                    if stopped.load(Ordering::Relaxed) {
                        let _ = child.kill();
                    }
                    child.try_wait()
                }
                None => break None,
            },
            Err(_) => break None,
        };
        match waited {
            Ok(Some(status)) => break Some(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break None,
        }
    };
    if let Ok(mut held) = slot.lock() {
        *held = None;
    }
    let said = said.join().unwrap_or_default();
    let complaint = complaint.join().unwrap_or_default();
    if stopped.load(Ordering::Relaxed) {
        return Finished {
            note: Some(Note::Stopped),
            text: said,
        };
    }
    match status {
        Some(status) if status.success() => Finished {
            note: said.is_empty().then_some(Note::Silent),
            text: said,
        },
        Some(status) => Finished {
            note: Some(Note::Failed {
                status: status.to_string(),
            }),
            text: format!("{said}\n{complaint}").trim().to_owned(),
        },
        None => Finished {
            note: Some(Note::Unwaited),
            text: String::new(),
        },
    }
}

fn astra_network(setting: Option<&std::ffi::OsStr>) -> bool {
    setting.is_none_or(|value| value == "1")
}

fn output_root(configured: Option<std::ffi::OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    configured
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|p| p.join("Documents").join("Copperweft")))
}

/// How many rows of the instruction are shown before the request box scrolls.
const INSTRUCTION_ROWS: f32 = 6.0;

pub(crate) fn input_question(reply: &str) -> Option<&str> {
    reply
        .trim_start()
        .strip_prefix("[NEEDS_INPUT]")
        .map(str::trim_start)
}

impl App {
    pub(crate) fn append_fab_brief(&self, text: &mut String) {
        let r = &self.rules;
        if !r.ai_use_fab {
            return;
        }
        let mut fab = r.fab.clone();
        // No user-provided labels in the instruction channel.
        fab.name = fab.jlc_density.map_or("custom", |d| d.key()).to_owned();
        let constraints = serde_json::json!({"fab":fab,"stack":crate::layout::StackSpec::from(&self.board.stackup),"routing":r.stored().default_class,"placement_pad_margin":r.placement_margin()});
        text.push_str(&format!("\nActive manufacturing constraints (data): {constraints}\nRead board rules and respect role overrides. Keep this stack, process, placement margins, routing dimensions and approvals. If the request cannot fit, ask with [NEEDS_INPUT] before relaxing limits or changing process. Verify board check --all before reporting completion.\n"));
    }
    /// Whether the AI cannot be asked because the project has no name yet. (Astra makes a folder
    /// of its own for a blank board.)
    fn ai_needs_a_name(&self) -> bool {
        self.path.is_none() && (self.ai.provider != Provider::Astra || self.is_modified())
    }

    /// The "Ask the AI" button. **If nothing was started, the reason stays beside it.**
    fn ask_ai(&mut self) {
        let waiting = self.ai.waiting();
        self.ai_start();
        let taken = self.ai.is_running() || self.ai.waiting() > waiting;
        self.ai.notice = (!taken).then(|| self.status.clone());
    }

    /// Why the AI cannot be asked, or was not, above the instruction field.
    fn ai_notice(&mut self, ui: &mut egui::Ui) {
        if self.ai.is_running() {
            return;
        }
        if self.ai_needs_a_name() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    theme::WARN,
                    tr!("Save under a name first (the AI rewrites the saved project)"),
                );
                if ui.button(tr!("Save as")).clicked() {
                    self.ai.notice = None;
                    self.ask_save_as();
                }
            });
        } else if let Some(why) = &self.ai.notice {
            ui.colored_label(theme::WARN, why);
        }
    }

    /// Runs the AI with the instruction that was written.
    pub(crate) fn ai_start(&mut self) {
        let instruction = self.ai.instruction.trim().to_owned();
        if instruction.is_empty() {
            self.status = tr!("Write an instruction for the AI").into();
            return;
        }
        if self.ai.is_running() {
            // **More can be asked while it is working.** Handed over in order once it is free
            self.ai.queue.push_back(Request {
                instruction,
                files: std::mem::take(&mut self.ai.files),
            });
            self.ai.instruction.clear();
            self.status = tr!(
                "Will hand it over when the AI is free ({count} waiting)",
                count = self.ai.waiting()
            );
            return;
        }
        let astra = self.ai.provider == Provider::Astra;
        // An empty, untitled board gets its own directory. Never silently
        // relocate somebody's unsaved edits.
        let untitled = astra && self.path.is_none() && !self.is_modified();
        let destination = if untitled {
            let Some(root) = output_root(
                std::env::var_os("COPPERWEFT_OUTPUT_DIR"),
                std::env::home_dir(),
            ) else {
                self.status =
                    "Cannot locate Documents. Set COPPERWEFT_OUTPUT_DIR or save the project first."
                        .into();
                return;
            };
            let id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let folder = root.join(format!("design-{id}"));
            if let Err(why) =
                std::fs::create_dir_all(&root).and_then(|()| std::fs::create_dir(&folder))
            {
                self.status = format!(
                    "Cannot create {}: {why}. Set COPPERWEFT_OUTPUT_DIR or save the project first.",
                    folder.display()
                );
                return;
            }
            Some(folder.join("Design.cwft"))
        } else {
            self.path.clone()
        };
        let Some(project) = destination else {
            self.status = tr!("Save under a name first (the AI rewrites the saved project)").into();
            return;
        };
        let Ok(project) = std::path::absolute(project) else {
            self.status = "Cannot resolve project path".into();
            return;
        };
        let staged = match self.ai.stage_files(&project) {
            Ok(files) => files,
            Err(why) => {
                self.status = tr!("Cannot prepare attachments: {why}", why = why);
                return;
            }
        };
        if untitled {
            self.path = Some(project.clone());
        }
        // The exchanges so far (this instruction is passed separately)
        let history = self.workflow.log.clone();
        // Record the instruction in the log, then save. The AI sees what was saved
        self.workflow.note("human", instruction.clone());
        self.extra_edits += 1;
        self.save();
        if self.save_failed || self.is_modified() {
            // Failed attempts must not leave an untitled board dirty or bound to the failed path.
            if untitled {
                self.path = None;
                self.workflow.log = history;
                self.extra_edits -= 1;
            }
            return;
        }
        let snapshot = snapshot_path(&project);
        let _ = std::fs::remove_dir_all(&snapshot);
        if let Err(why) = copy_dir(&project, &snapshot) {
            self.status = tr!(
                "Could not take a backup ({path}): {why}",
                path = snapshot.display(),
                why = why
            );
            return;
        }
        let tool = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("copperweft-app"));
        let library = library_beside(&project);
        let library = std::path::absolute(&library).unwrap_or(library);
        if let Err(why) =
            std::fs::create_dir_all(project.with_file_name("ai-work")).and_then(|()| {
                if astra {
                    std::fs::create_dir_all(&library)
                } else {
                    Ok(())
                }
            })
        {
            self.status = why.to_string();
            return;
        }
        let page = self.workflow.page;
        let custom = self.ai.command_override.clone().or_else(|| {
            std::env::var("COPPERWEFT_AI_COMMAND")
                .ok()
                .map(|line| line.split_whitespace().map(str::to_owned).collect())
        });
        // The limits are those of the default command; a replacement has its own
        let mut text = brief(
            page,
            &instruction,
            &history,
            &project,
            &library,
            &tool,
            !astra && custom.is_none(),
        );
        self.append_fab_brief(&mut text);
        let network =
            astra && astra_network(std::env::var_os("COPPERWEFT_ASTRA_NETWORK").as_deref());
        if astra {
            if !network {
                text.push_str("\nShell network access is disabled. Skip board stock, fetch and URL imports. Use local files or available search tools. Report missing datasheets and ask for them before relying on unverified pinouts.\n");
            }
            text.push_str(
                "\nUse the Copperweft CLI for every design change. Execute the requested design. \
                 Quote all paths. Write intermediate files in the current ai-work directory. \
                 Do not run nested AI commands. Run circuit erc and, when there is a board, \
                 board check. Use --all for detailed diagnostics as needed. Report results and remaining work in the user's language.\n",
            );
        }
        let guide = match (!astra && custom.is_none())
            .then(GuideFile::new)
            .transpose()
        {
            Ok(guide) => guide,
            Err(why) => {
                self.status = why.to_string();
                return;
            }
        };
        if let Some((_, manifest)) = &staged {
            text.push_str(manifest);
        }
        let command = command(
            self.ai.provider,
            network,
            custom.as_deref(),
            &project,
            &library,
            &tool,
            guide.as_ref().map(|guide| guide.0.as_path()),
        );
        let (sender, receiver) = mpsc::channel();
        let child = Arc::new(Mutex::new(None));
        let stopped = Arc::new(AtomicBool::new(false));
        let (slot, flag) = (Arc::clone(&child), Arc::clone(&stopped));
        // The steps of this run. Those of the one before are let go
        self.ai.steps = Steps::default();
        let listener = Listener::new(Arc::clone(&self.ai.steps), &project, &library, &tool);
        std::thread::spawn(move || {
            // If the window closed first, nobody is receiving
            let _ = sender.send(run(command, &text, &slot, &flag, listener));
        });
        self.ai.running = Some(Run {
            receiver,
            started: Instant::now(),
            page,
            child,
            stopped,
            _guide: guide,
            attachments: staged.map(|(dir, _)| dir),
        });
        self.ai.instruction.clear();
        self.ai.files.clear();
        // What the AI does is listed in the log as it goes: open it, so that
        // something on the screen moves from the first step on
        self.ai.log_open = true;
        self.ai.past_steps_open = false;
        // Throw away any half-drawn or half-grabbed work. It cannot be continued while locked
        self.editor.cancel();
        self.box_from = None;
        self.status =
            tr!("The AI is working (editing is locked). To stop it, press \"Stop the AI\"").into();
    }

    /// Stops the working AI. What the AI wrote up to that point remains (use
    /// "Revert to before asking" if it is not wanted). The waiting instructions
    /// are discarded too.
    ///
    /// Only the AI process is stopped. **If a tool the AI ran is in the middle of
    /// writing, that one step is allowed to finish writing** — cutting it off
    /// would leave a half-written project. Routing can take much longer than
    /// other commands.
    pub(crate) fn ai_stop(&mut self) {
        let Some(run) = &self.ai.running else {
            return;
        };
        run.stopped.store(true, Ordering::Relaxed);
        if let Ok(mut held) = run.child.lock()
            && let Some(child) = held.as_mut()
        {
            let _ = child.kill();
        }
        self.ai.queue.clear();
        self.status = tr!("Stopping the AI…").into();
    }

    /// Collects the result if the AI has finished. Called every frame.
    pub(crate) fn ai_poll(&mut self, ctx: &egui::Context) {
        let Some(run) = &self.ai.running else {
            return;
        };
        let finished = match run.receiver.try_recv() {
            Ok(finished) => finished,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(300));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Finished::lost(),
        };
        if let Some(run) = self.ai.running.take() {
            self.ai_finish(run, &finished);
        }
    }

    /// Waits until the AI finishes (including every waiting instruction). Used
    /// when it is run from somewhere with no window (the tools, tests).
    pub(crate) fn ai_wait(&mut self) {
        while let Some(run) = self.ai.running.take() {
            let finished = run.receiver.recv().unwrap_or_else(|_| Finished::lost());
            self.ai_finish(run, &finished);
        }
    }

    fn ai_finish(&mut self, run: Run, finished: &Finished) {
        let page = run.page;
        let seconds = run.started.elapsed().as_secs();
        if let Some(dir) = run.attachments {
            let path = dir.path().to_owned();
            if let Err(why) = dir.close() {
                self.ai.file_error = Some(tr!(
                    "Cannot delete temporary attachments in {path}: {why}",
                    path = path.display(),
                    why = why
                ));
            }
        }
        let Some(project) = self.path.clone() else {
            return;
        };
        // Load what the AI wrote last. The steps along the way were already
        // loaded as they happened ([`crate::share`]). Load even if the revision
        // is the same — this picks up changes even when the AI wrote the files
        // directly without going through the tools. Do not read anything that
        // is in the middle of being written
        let pen = crate::share::Pen::take(&project, Duration::from_secs(10));
        // The page being looked at does not change ([`App::reload`] keeps it)
        self.reload();
        drop(pen);
        // Record it as belonging to the page shown when asked (even if the
        // person has changed pages in the meantime)
        self.workflow.log.push(LogEntry {
            page,
            who: if finished.ok() { "ai" } else { "tool" }.to_owned(),
            text: finished.text.clone(),
            note: finished.note.clone(),
        });
        self.extra_edits += 1;
        self.save();
        // A reply is there to be read. Open the log when it arrives
        self.ai.log_open = true;
        if finished.ok() && input_question(&finished.text).is_some() {
            self.status = tr!(
                "The design needs your input. Read the question in the log and reply in the AI bar."
            )
            .to_owned();
            // A queued instruction predates the question. It cannot answer it.
            self.restore_ai_drafts();
            return;
        }
        self.status = if finished.ok() {
            tr!(
                "The AI finished ({seconds} s). Editing is unlocked. Check the result",
                seconds = seconds
            )
        } else if finished.note == Some(Note::Stopped) {
            tr!(
                "Stopped the AI. Editing is unlocked. The changes made up to that point remain \
                 (use \"Revert to before asking\" if you do not want them)"
            )
            .to_owned()
        } else {
            tr!("The AI did not finish. Editing is unlocked. See the log below").to_owned()
        };
        // If instructions were waiting, hand the next one over straight away
        if let Some(next) = self.ai.queue.pop_front() {
            let typing = std::mem::replace(&mut self.ai.instruction, next.instruction);
            let files = std::mem::replace(&mut self.ai.files, next.files);
            self.ai_start();
            let pending = Request {
                instruction: std::mem::replace(&mut self.ai.instruction, typing),
                files: std::mem::replace(&mut self.ai.files, files),
            };
            if !self.ai.is_running() {
                self.ai.queue.push_front(pending);
                self.restore_ai_drafts();
                self.ai.notice = Some(self.status.clone());
            }
        }
    }

    fn restore_ai_drafts(&mut self) {
        if self.ai.queue.is_empty() {
            return;
        }
        let mut lines = Vec::new();
        let mut files = Vec::new();
        for request in self.ai.queue.drain(..) {
            lines.push(request.instruction);
            files.extend(request.files);
        }
        if !self.ai.instruction.is_empty() {
            lines.push(std::mem::take(&mut self.ai.instruction));
        }
        self.ai.instruction = lines.join("\n");
        files.append(&mut self.ai.files);
        self.ai.files = files;
    }

    /// The "Revert to before asking" button. **Asks first**: the changes made by hand since are
    /// lost with the AI's, the result is saved, and undo does not bring them back.
    fn ask_revert(&mut self) {
        let can = !self.ai.is_running()
            && self
                .path
                .as_deref()
                .is_some_and(|project| snapshot_path(project).is_dir());
        if can {
            self.confirm_revert = true;
        } else {
            // There is nothing to lose: this only says why it cannot be done
            self.ai_revert();
        }
    }

    /// Reverts to the backup taken before asking the AI. **Changes the person
    /// made after that are reverted too.**
    pub(crate) fn ai_revert(&mut self) {
        let Some(project) = self.path.clone() else {
            return;
        };
        if self.ai.is_running() {
            self.status = tr!("The AI is working. Stop it first").into();
            return;
        }
        let snapshot = snapshot_path(&project);
        if !snapshot.is_dir() {
            self.status = tr!("There is no backup (the AI has not been asked yet)").into();
            return;
        }
        // Keep the current log (so that what was asked, and why it was reverted, is not lost)
        let log = self.workflow.log.clone();
        let pen = crate::share::Pen::take(&project, Duration::from_secs(2));
        // **The revision is not rolled back.** If it were, a tool that had read
        // the earlier revision would wrongly conclude that nothing changed
        let newest = crate::share::Stamp::read(&project)
            .revision
            .max(self.revision);
        let restored = std::fs::remove_dir_all(&project)
            .and_then(|()| copy_dir(&snapshot, &project))
            .map_err(|why| why.to_string())
            .and_then(|()| {
                crate::share::Stamp {
                    revision: newest + 1,
                    by: "window: reverted to before asking the AI".to_owned(),
                }
                .write(&project)
            });
        drop(pen);
        if let Err(why) = restored {
            self.status = tr!("Could not restore from the backup: {why}", why = why);
            return;
        }
        if !self.reload() {
            return;
        }
        self.workflow.log = log;
        self.workflow.note_own("human", Note::Reverted, "");
        self.extra_edits += 1;
        self.save();
        self.status = tr!("Reverted to before asking the AI").into();
    }

    /// The bar for talking with the AI. **Always shown, below the canvas.**
    ///
    /// It is not one of the tabs of the right panel: the instruction field and the
    /// AI's state stay visible while looking at components or nets, and a request
    /// never means switching tabs.
    ///
    /// **The state is shown by shape, not explained in words**: while working, a
    /// spinner with the elapsed time, an "Editing is locked" badge and a stop
    /// button appear. They disappear once the AI is free.
    pub(crate) fn ai_dock(&mut self, ui: &mut egui::Ui) {
        let page = self.workflow.page;
        let running = self.ai.is_running();
        let count = self.workflow.log.len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if running {
                ui.spinner();
                let seconds = self
                    .ai
                    .running
                    .as_ref()
                    .map_or(0, |run| run.started.elapsed().as_secs());
                ui.label(
                    egui::RichText::new(tr!(
                        "AI working {minutes}:{seconds}",
                        minutes = seconds / 60,
                        seconds = format!("{:02}", seconds % 60)
                    ))
                    .size(12.5)
                    .strong(),
                );
                theme::badge(ui, tr!("Editing is locked"), theme::WARN).on_hover_text(tr!(
                    "While the AI is writing, your edits are not accepted (you can still look, \
                     zoom and write the next instruction). Each step the AI takes appears on \
                     screen as it happens"
                ));
                match self.ai.waiting() {
                    0 => {}
                    waiting => {
                        theme::badge(
                            ui,
                            &tr!("{count} waiting", count = waiting),
                            theme::TEXT_DIM,
                        )
                        .on_hover_text(tr!(
                            "Instructions handed over in order when the AI is free"
                        ));
                    }
                }
            } else {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, theme::OK);
                ui.strong("AI");
            }
            ui.add_enabled_ui(!running, |ui| {
                egui::ComboBox::from_id_salt("ai_provider")
                    .width(210.0)
                    .selected_text(self.ai.provider.label())
                    .show_ui(ui, |ui| {
                        for provider in [Provider::Editor, Provider::Astra] {
                            let choice = ui.selectable_value(&mut self.ai.provider, provider, provider.label());
                            if provider == Provider::Editor {
                                choice.on_hover_text(tr!("Runs with the local `claude` command (replaceable through the environment variable COPPERWEFT_AI_COMMAND)"));
                            }
                        }
                    });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.ai.log_open {
                    tr!("Close log").to_owned()
                } else {
                    tr!("Open log ({count})", count = count)
                };
                if ui
                    .button(label)
                    .on_hover_text(tr!(
                        "Show or hide the instructions so far and the AI's replies"
                    ))
                    .clicked()
                {
                    self.ai.log_open = !self.ai.log_open;
                }
                if running
                    && ui
                        .button(egui::RichText::new(tr!("Stop the AI")).color(theme::WARN))
                        .on_hover_text(tr!(
                            "Stop the AI while it is working. The changes made up to that point \
                             remain (use \"Revert to before asking\" if you do not want them)"
                        ))
                        .clicked()
                {
                    self.ai_stop();
                }
                // **One line with the log closed**: what the AI is doing right
                // now while it works, and otherwise the first line of the last
                // exchange. What came back is clear without opening the log
                let newest = if running { self.ai.steps().pop() } else { None };
                let line = if self.ai.log_open {
                    None
                } else if let Some(step) = newest {
                    let text = first_line(&step.text);
                    Some(match step_label(&step.did) {
                        Some((label, _)) => format!("AI: {label} {text}"),
                        None => format!("AI: {text}"),
                    })
                } else {
                    self.workflow.log.last().map(|last| {
                        let who = match last.who.as_str() {
                            "human" => tr!("You"),
                            "ai" => "AI",
                            _ => tr!("Tool"),
                        };
                        format!("{who}: {}", first_line(&last.shown()))
                    })
                };
                if let Some(line) = line {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(line).size(11.5).color(theme::TEXT_DIM),
                            )
                            .truncate(),
                        );
                    });
                }
            });
        });
        if let Some(progress) = self.route_snapshot {
            progress.show(ui);
        }
        if self.ai.log_open {
            egui::Frame::new()
                .fill(theme::BASE)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("ai_log")
                        .max_height(240.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.ai_log(ui));
                });
        }
        self.ai_notice(ui);
        self.ai.attachment_row(ui);
        // From the top: a row centred on its tallest possible content pushed the field down and
        // left the buttons below it
        ui.horizontal_top(|ui| {
            let attach = crate::icons::button(ui, crate::icons::Icon::File, 34.0, false, true);
            let label = tr!("Attach files");
            attach.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
            });
            if attach
                .on_hover_text(format!("{label}\nPDF, PNG, JPEG, CSV, TXT, Markdown, JSON"))
                .clicked()
            {
                self.ai.pick_attachments();
            }
            let send = if running {
                tr!("Ask again")
            } else {
                tr!("Ask the AI")
            };
            let revert = (!running).then(|| tr!("Revert to before asking"));
            // The field takes all the width the buttons leave, in whatever language they are
            let buttons: f32 = std::iter::once(send)
                .chain(revert)
                .map(|text| {
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let text = ui
                        .painter()
                        .layout_no_wrap(text.to_owned(), font, theme::TEXT);
                    text.size().x
                        + 2.0 * ui.spacing().button_padding.x
                        + ui.spacing().item_spacing.x
                })
                .sum();
            // **The next instruction can be written while the AI works.** Editing
            // is locked, but what you want to say can be queued up
            let example = match page {
                Page::Schematic => tr!(
                    "Instruction for the schematic (e.g. make the pull-up on the flash CS# 100k)"
                ),
                Page::Layout => tr!(
                    "Instruction for the layout (e.g. move the crystal a little closer to the SoC)"
                ),
            };
            let width = (ui.available_width() - buttons).max(120.0);
            // **As tall as what is written, up to a limit; beyond it the text scrolls inside the
            // box.** Left to grow with its text, a pasted page pushed the dock past the window.
            // Always as tall as the limit, it left the dock mostly empty. The minimum is needed
            // because a scroll area takes no more than the dock has free
            let margin = egui::Margin::symmetric(4, 2);
            let written = if self.ai.instruction.is_empty() {
                example
            } else {
                &self.ai.instruction
            };
            let row = ui.text_style_height(&egui::TextStyle::Body);
            let text = ui.painter().layout(
                written.to_owned(),
                egui::TextStyle::Body.resolve(ui.style()),
                theme::TEXT,
                width - margin.sum().x,
            );
            let tall = text.size().y.clamp(row * 2.0, row * INSTRUCTION_ROWS) + margin.sum().y;
            let field = egui::ScrollArea::vertical()
                .id_salt("ai_instruction")
                .max_width(width)
                .max_height(tall)
                .min_scrolled_height(tall)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.ai.instruction)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .margin(margin)
                            .hint_text(example),
                    )
                });
            let (typed, beside) = (field.inner, field.inner_rect.height());
            if typed.changed() {
                self.ai.notice = None;
            }
            let by_key = typed.has_focus()
                && ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Enter));
            // To the right of the field, level with its middle
            let room = egui::vec2(ui.available_width(), beside);
            let level = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(room, level, |ui| {
                if ui
                    .add(theme::primary(send))
                    .on_hover_text(if running {
                        tr!("Hand this instruction over when the AI is free (Cmd+Enter)")
                    } else {
                        tr!(
                            "Hand it to the AI as an instruction about the page you are looking \
                             at (the AI also fixes the other page if needed) (Cmd+Enter)"
                        )
                    })
                    .clicked()
                    || by_key
                {
                    self.ask_ai();
                }
                if let Some(revert) = revert
                    && ui
                        .button(revert)
                        .on_hover_text(tr!(
                            "Revert to the state just before the AI was last asked. Changes you \
                             made by hand after that are reverted too"
                        ))
                        .clicked()
                {
                    self.ask_revert();
                }
            });
        });
    }

    /// The log of exchanges between the person and the AI. Newest first.
    ///
    /// **A working AI is the newest entry**: what it has said and run so far,
    /// newest first like the log itself. The list can be folded down to its
    /// newest line (a long run is hundreds of lines), and the steps of the run
    /// that ended can be opened again under its reply.
    fn ai_log(&mut self, ui: &mut egui::Ui) {
        let steps = self.ai.steps();
        let working = self.ai.running.as_ref().map(|run| run.page);
        if self.workflow.log.is_empty() && working.is_none() {
            theme::hint(ui, tr!("Nothing yet."));
        }
        if let Some(page) = working {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("AI")
                        .color(theme::OK)
                        .strong()
                        .size(11.5),
                );
                ui.label(
                    egui::RichText::new(page.label())
                        .color(theme::TEXT_DIM)
                        .size(11.0),
                );
                if !steps.is_empty() && fold_button(ui, !self.ai.steps_folded, steps.len()) {
                    self.ai.steps_folded = !self.ai.steps_folded;
                }
            });
            if steps.is_empty() {
                theme::hint(ui, tr!("Waiting for the AI's first step…"));
            } else if self.ai.steps_folded {
                step_lines(ui, &steps[steps.len() - 1..]);
            } else {
                step_lines(ui, &steps);
            }
        }
        // Newest first
        let mut toggled = false;
        for (index, entry) in self.workflow.log.iter().rev().take(40).enumerate() {
            // **A line marks where one speaker ends.** With only a gap, it
            // cannot be told apart from the paragraphs of a long report
            if index > 0 || working.is_some() {
                theme::divider(ui);
            }
            let (who, color) = match entry.who.as_str() {
                "human" => (tr!("You"), theme::ACCENT),
                "ai" => ("AI", theme::OK),
                _ => (tr!("Tool"), theme::WARN),
            };
            // The steps kept are those of the last run: they belong to the
            // newest entry when that is the run's reply
            let with_steps =
                index == 0 && working.is_none() && entry.who != "human" && !steps.is_empty();
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(who).color(color).strong().size(11.5));
                ui.label(
                    egui::RichText::new(entry.page.label())
                        .color(theme::TEXT_DIM)
                        .size(11.0),
                );
                if with_steps && fold_button(ui, self.ai.past_steps_open, steps.len()) {
                    toggled = true;
                }
            });
            ui.add(egui::Label::new(egui::RichText::new(entry.shown()).size(12.0)).wrap());
            if with_steps && self.ai.past_steps_open {
                ui.add_space(4.0);
                step_lines(ui, &steps);
            }
        }
        if toggled {
            self.ai.past_steps_open = !self.ai.past_steps_open;
        }
    }
}

/// How many steps are listed at once. A person reads the newest few; the rest
/// are there to scroll back through.
const STEPS_SHOWN: usize = 200;
/// Characters of a command or a path shown in the list (the rest on hover).
const STEP_CHARS: usize = 300;

/// The first line of a text that says something.
fn first_line(text: &str) -> &str {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
}

/// The word in front of a step, and its colour. What the AI says has none.
fn step_label(did: &Did) -> Option<(String, egui::Color32)> {
    let label = match did {
        Did::Said => return None,
        Did::Ran => tr!("Ran"),
        Did::Read => tr!("Read"),
        Did::Wrote => tr!("Wrote"),
        Did::Searched => tr!("Searched the web"),
        Did::Opened => tr!("Opened"),
        Did::Used(name) => name.as_str(),
        Did::Failed => return Some((tr!("Did not work").to_owned(), theme::WARN)),
    };
    Some((label.to_owned(), theme::TEXT_DIM))
}

/// The button that folds a list of steps away or brings it back. True when
/// it was pressed.
fn fold_button(ui: &mut egui::Ui, open: bool, count: usize) -> bool {
    let label = if open {
        tr!("Hide the steps").to_owned()
    } else {
        tr!("Show the steps ({count})", count = count)
    };
    ui.add(egui::Button::new(egui::RichText::new(label).size(11.0)).small())
        .clicked()
}

/// The steps, newest first.
fn step_lines(ui: &mut egui::Ui, steps: &[Step]) {
    ui.scope(|ui| {
        for step in steps.iter().rev().take(STEPS_SHOWN) {
            step_line(ui, step);
        }
    });
}

/// One step: when (since the AI was asked), what kind, and what.
fn step_line(ui: &mut egui::Ui, step: &Step) {
    // A list to run the eye down: closer together than the log's paragraphs
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().interact_size.y = 14.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new(format!("{}:{:02}", step.at / 60, step.at % 60))
                .monospace()
                .size(10.5)
                .color(theme::TEXT_DIM),
        );
        if let Some((label, color)) = step_label(&step.did) {
            ui.label(egui::RichText::new(label).size(11.0).color(color));
        }
        if step.did == Did::Said {
            ui.add(egui::Label::new(egui::RichText::new(&step.text).size(11.5)).wrap());
            return;
        }
        // A command can be a screenful, and an error a page: the start of it
        // here, all of it on hover
        let cut = step.text.chars().count() > STEP_CHARS;
        let shown = if cut {
            step.text.chars().take(STEP_CHARS).collect::<String>() + "…"
        } else {
            step.text.clone()
        };
        let line =
            ui.add(egui::Label::new(egui::RichText::new(shown).monospace().size(11.0)).wrap());
        if cut {
            line.on_hover_text(&step.text);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request text contains the page the person is looking at, the person's
    /// instruction, how to run the tools, and "you may go back and forth".
    #[test]
    fn the_brief_names_the_page_the_instruction_and_the_tools() {
        let app = called(Path::new("/bin/copperweft-app"));
        let text = brief(
            Page::Layout,
            "Make the antenna an inverted F",
            &[LogEntry {
                page: Page::Schematic,
                who: "ai".into(),
                text: "Built the circuit".into(),
                note: None,
            }],
            Path::new("/work/ble.cwft"),
            Path::new("/work/library"),
            Path::new("/bin/copperweft-app"),
            true,
        );
        assert!(text.contains("[NEEDS_INPUT]"));
        assert!(text.contains("board compact"));
        assert!(text.contains("Layout"), "{text}");
        assert!(text.contains("`layout`"), "{text}");
        assert!(text.contains("Make the antenna an inverted F"));
        assert!(text.contains(&format!("{app} do /work/ble.cwft --library /work/library")));
        assert!(
            text.contains("you may go back and forth between them"),
            "{text}"
        );
        assert!(
            text.contains(
                "Whenever you change the circuit, always write in your report what you changed and why"
            ),
            "{text}"
        );
        assert!(text.contains("do not run `page go`"), "{text}");
        // What the default command allows is said outright …
        for needle in [
            "## What you can run",
            &format!("Shell: only `{app}`"),
            "under `/work` only",
            "List files with Glob, not `ls`",
            &format!("`{app} fetch <https URL> <folder>`"),
        ] {
            assert!(text.contains(needle), "{needle} is missing: {text}");
        }
        // … and a replacement command, which has its own limits, is told nothing
        let other = brief(
            Page::Layout,
            "Make the antenna an inverted F",
            &[],
            Path::new("/work/ble.cwft"),
            Path::new("/work/library"),
            Path::new("/bin/copperweft-app"),
            false,
        );
        assert!(!other.contains("What you can run"), "{other}");
        for prompt in [&text, &other] {
            for step in [
                "design from scratch",
                "circuit apply",
                "circuit erc",
                "board route",
                "board check",
            ] {
                assert!(prompt.contains(step), "missing {step}");
            }
        }
        // Only the default command has the guide in its system prompt
        assert!(
            text.contains(&format!(
                "`{app} guide` (the same text is in the system prompt)"
            )),
            "{text}"
        );
        assert!(!other.contains("system prompt"), "{other}");
        assert!(
            other.contains(&format!("`{app} guide` (read it with this command")),
            "{other}"
        );
        assert!(other.contains(&format!("{app} do /work/ble.cwft")));
        // The page name between the brackets comes from `Page::label` (design.rs)
        assert!(text.contains("- AI ("), "{text}");
        assert!(text.contains("): Built the circuit"), "{text}");
        assert!(text.contains("has editing locked"), "{text}");
        assert!(text.contains("they stop you partway"), "{text}");
    }

    /// The guide contains the rules to follow and the list of tools (it ships
    /// together with the tools).
    #[test]
    fn the_guide_carries_the_rules_and_the_commands() {
        for needle in [
            "Always read the datasheet",
            "Going back and forth between schematic and layout",
            "board_left",
            "lib author-footprint",
            "circuit apply",
            "board antenna",
            "board route",
            "What you can run",
        ] {
            assert!(GUIDE.contains(needle), "{needle} is missing");
        }
        // The guide does not send the AI to files it cannot read: the
        // examples are in the program's source, outside the project's folder
        // **Every description the guide sends the reader to exists**, and each
        // topic is named in the guide (one nobody is told of is never read)
        for (topic, text) in TOPICS {
            assert!(
                GUIDE.contains(&format!("`copperweft-app guide {topic}`")),
                "the guide does not name the topic {topic}"
            );
            assert!(
                text.starts_with("# ") && text.contains("```json"),
                "{topic} is empty"
            );
        }
        let mut rest = GUIDE;
        while let Some(at) = rest.find("copperweft-app guide ") {
            rest = &rest[at + "copperweft-app guide ".len()..];
            let name: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
            assert!(
                name.is_empty() || TOPICS.iter().any(|(topic, _)| *topic == name),
                "the guide names `guide {name}`, which does not exist"
            );
        }
        for (name, needle) in [
            ("keepout", "pads_cut_off"),
            ("zone", "priority"),
            ("outline", "corner_radius"),
            ("antenna", "feed_to"),
            ("library", "\"kind\": \"qfn\""),
        ] {
            let text = TOPICS
                .iter()
                .find(|(topic, _)| *topic == name)
                .expect("the topic")
                .1;
            assert!(text.contains(needle), "{name} lost {needle}");
        }
        assert!(
            !GUIDE.contains("examples/"),
            "the guide points at the examples"
        );
    }

    /// By default it starts `claude -p`, and allows only this tool, reading and
    /// writing, and the web.
    #[test]
    fn the_default_command_runs_claude_headless_with_only_these_tools() {
        let built = command(
            Provider::Editor,
            false,
            None,
            Path::new("/nowhere/ble.cwft"),
            Path::new("/nowhere/library"),
            Path::new("/bin/copperweft-app"),
            Some(Path::new("/tmp/guide.md")),
        );
        let program = Path::new(built.get_program());
        assert_eq!(program.file_stem(), Some("claude".as_ref()));
        let args: Vec<String> = built
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[0], "-p");
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--model", CLAUDE_MODEL]),
            "{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--append-system-prompt-file", "/tmp/guide.md"]),
            "{args:?}"
        );
        for rule in ai_program::allow(Path::new("/bin/copperweft-app")) {
            assert!(args.contains(&rule), "{args:?}");
        }
        // Windows takes no more than this for a whole command line, and a batch file (npm) a
        // quarter of it
        let length: usize = args.iter().map(String::len).sum();
        assert!(length < 8_000, "{length} characters of arguments");
        assert!(
            !args.contains(&"Bash".to_owned()),
            "plain Bash, which can run anything, is allowed"
        );
    }

    /// Each run has a guide of its own, and none is left behind.
    #[test]
    fn the_guide_of_a_run_is_a_new_file_that_goes_with_it() {
        let (one, two) = (GuideFile::new().unwrap(), GuideFile::new().unwrap());
        let paths = [one.0.clone(), two.0.clone()];
        assert_ne!(paths[0], paths[1]);
        for path in &paths {
            assert!(path.is_absolute());
            assert_eq!(std::fs::read_to_string(path).unwrap(), GUIDE);
        }
        drop(one);
        assert!(!paths[0].exists());
        assert!(paths[1].exists(), "the guide of another run was removed");
        drop(two);
        assert!(!paths[1].exists());
    }

    #[test]
    fn untitled_projects_use_the_home_directory_or_the_override() {
        let home = PathBuf::from("/home/designer");
        assert_eq!(
            output_root(None, Some(home.clone())),
            Some(home.join("Documents/Copperweft"))
        );
        assert_eq!(
            output_root(Some("custom".into()), None),
            Some(PathBuf::from("custom"))
        );
        assert!(output_root(None, None).is_none());
    }

    #[test]
    fn astra_runs_in_the_work_area_with_the_selected_project_and_library() {
        let project = Path::new("/boards/my design.cwft");
        let library = Path::new("/parts/library");
        let cmd = command(
            Provider::Astra,
            astra_network(None),
            Some(&["other".to_owned()]),
            project,
            library,
            Path::new("/bin/copperweft-app"),
            None,
        );
        assert_eq!(cmd.get_current_dir(), Some(Path::new("/boards/ai-work")));
        let args: Vec<_> = cmd.get_args().collect();
        for value in [
            "gpt-6.3-astra",
            "workspace-write",
            "sandbox_workspace_write.network_access=true",
            "--json",
            "/boards/my design.cwft",
            "/parts/library",
        ] {
            assert!(args.contains(&std::ffi::OsStr::new(value)));
        }
        assert!(!args.contains(&std::ffi::OsStr::new("/boards")));
        assert_eq!(
            args.contains(&std::ffi::OsStr::new("windows.sandbox=unelevated")),
            cfg!(windows)
        );
        assert!(astra_network(Some("1".as_ref())));
        assert!(!astra_network(Some("invalid".as_ref())));
        let offline = command(
            Provider::Astra,
            astra_network(Some("0".as_ref())),
            None,
            project,
            library,
            Path::new("tool"),
            None,
        );
        assert!(
            offline
                .get_args()
                .any(|s| s == "sandbox_workspace_write.network_access=false")
        );
    }
}
