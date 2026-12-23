//! What the AI is doing, **as it does it**.
//!
//! A run takes minutes. With only a spinner and a clock, a person cannot tell
//! an AI that is reading a datasheet from one that is going round in circles,
//! and has nothing to decide "stop it" on. So the AI's output is read line by
//! line while it works, and each line that says something becomes a [`Step`]
//! the window shows.
//!
//! # Two kinds of output
//!
//! - **`claude`'s stream** (`--output-format stream-json`): one JSON object
//!   per line. What it says, each tool it calls (the command, the file, the
//!   search), each tool that failed, and at the end the report.
//! - **Anything else** (`COPPERWEFT_AI_COMMAND`): plain text. Each line is a
//!   step, and everything printed is the report.
//!
//! Which one it is is read off the output itself, so a replacement command
//! that prints `claude`'s stream is shown the same way.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::Value;

use crate::ai_program::written;

/// Steps kept for one run. Past this the oldest are dropped: a run that long
/// is not read from its beginning.
const MOST_STEPS: usize = 1000;
/// Characters kept of one step.
const MOST_CHARS: usize = 2000;

/// What a step was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Did {
    /// Something the AI said.
    Said,
    /// A command it ran.
    Ran,
    /// A file it read.
    Read,
    /// A file it wrote or changed.
    Wrote,
    /// A search of the web.
    Searched,
    /// A page it opened.
    Opened,
    /// Another tool, by its name.
    Used(String),
    /// A tool that answered with an error.
    Failed,
}

/// One thing the AI did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    /// Seconds since the run started.
    pub(crate) at: u64,
    pub(crate) did: Did,
    pub(crate) text: String,
}

/// The steps of a run, shared between the thread that reads the AI's output
/// and the window.
pub(crate) type Steps = Arc<Mutex<Vec<Step>>>;

/// Reads the AI's output a line at a time.
pub(crate) struct Listener {
    steps: Steps,
    started: Instant,
    /// The long paths every command repeats, and what to show in their place.
    names: Vec<(String, String)>,
    /// A line of `claude`'s stream has been seen.
    stream: bool,
    /// Everything printed.
    plain: String,
    /// The report at the end of the stream.
    result: Option<String>,
    /// The last thing said in the stream.
    said: Option<String>,
}

impl Listener {
    pub(crate) fn new(steps: Steps, project: &Path, library: &Path, tool: &Path) -> Self {
        let mut names = vec![
            // The library is the same in every command: not worth a line
            (format!(" --library {}", library.display()), String::new()),
            (format!(" --library {}", written(library)), String::new()),
            (tool.display().to_string(), "copperweft-app".to_owned()),
        ];
        if let Some(name) = project.file_name() {
            for long in [project.display().to_string(), written(project)] {
                names.push((long, name.to_string_lossy().into_owned()));
            }
        }
        if let Some(folder) = project.parent() {
            // On Windows both kinds of slash turn up, one per tool
            let folder = folder.display().to_string();
            for long in [folder.replace('\\', "/"), folder.clone()] {
                names.push((format!("{long}/"), String::new()));
            }
            if cfg!(windows) {
                names.push((format!("{folder}\\"), String::new()));
            }
        }
        // An empty pattern would match between every two characters
        names.retain(|(long, _)| !long.trim().is_empty() && long != "/");
        Self {
            steps,
            started: Instant::now(),
            names,
            stream: false,
            plain: String::new(),
            result: None,
            said: None,
        }
    }

    /// One line of the AI's output.
    pub(crate) fn hear(&mut self, line: &str) {
        // The line comes with the newline that ended it
        if !self.stream {
            self.plain.push_str(line.trim_end_matches(['\n', '\r']));
            self.plain.push('\n');
        }
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        let event = serde_json::from_str::<Value>(line)
            .ok()
            .filter(|event| event.is_object());
        let kind = event
            .as_ref()
            .and_then(|event| event.get("type"))
            .and_then(Value::as_str);
        match (event.as_ref(), kind) {
            (Some(event), Some("item.started" | "item.completed")) => {
                self.stream = true;
                let item = &event["item"];
                match (item["type"].as_str(), kind == Some("item.completed")) {
                    (Some("command_execution"), false) => {
                        self.push(Did::Ran, item["command"].as_str().unwrap_or_default())
                    }
                    (Some("command_execution"), true) if item["status"] == "failed" => self.push(
                        Did::Failed,
                        item["aggregated_output"].as_str().unwrap_or_default(),
                    ),
                    (Some("agent_message"), true) => {
                        if let Some(text) = item["text"].as_str() {
                            self.push(Did::Said, text);
                            self.said = Some(text.to_owned());
                        }
                    }
                    (Some("file_change"), true) => {
                        for change in item["changes"].as_array().into_iter().flatten() {
                            self.push(Did::Wrote, change["path"].as_str().unwrap_or_default());
                        }
                    }
                    _ => {}
                }
            }
            (Some(event), Some("turn.failed" | "error")) => {
                self.stream = true;
                let message = event["error"]["message"]
                    .as_str()
                    .or_else(|| event["message"].as_str())
                    .unwrap_or("Codex failed");
                self.push(Did::Failed, message);
                if kind == Some("turn.failed") {
                    self.result = Some(message.to_owned());
                }
            }
            (
                Some(_),
                Some("thread.started" | "turn.started" | "turn.completed" | "item.updated"),
            ) => self.stream = true,
            (Some(event), Some("assistant")) => {
                self.stream = true;
                for part in parts(event) {
                    self.assistant(part);
                }
            }
            (Some(event), Some("user")) => {
                self.stream = true;
                for part in parts(event) {
                    let failed = part.get("is_error").and_then(Value::as_bool) == Some(true);
                    if part.get("type").and_then(Value::as_str) == Some("tool_result") && failed {
                        let why = text_of(part.get("content"));
                        self.push(Did::Failed, &why);
                    }
                }
            }
            (Some(event), Some("result")) => {
                self.stream = true;
                self.result = event
                    .get("result")
                    .and_then(Value::as_str)
                    .map(|text| text.trim().to_owned())
                    .filter(|text| !text.is_empty());
            }
            // The stream's own bookkeeping
            (Some(_), Some("system" | "rate_limit_event" | "stream_event")) => self.stream = true,
            _ => self.push(Did::Said, line),
        }
    }

    fn assistant(&mut self, part: &Value) {
        let field = |name: &str| {
            part.get("input")
                .and_then(|input| input.get(name))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match part.get("type").and_then(Value::as_str) {
            Some("text") => {
                let text = part
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                if !text.is_empty() {
                    self.push(Did::Said, &text);
                    self.said = Some(text);
                }
            }
            Some("tool_use") => {
                let name = part.get("name").and_then(Value::as_str).unwrap_or("?");
                let (did, text) = match name {
                    "Bash" | "PowerShell" => (Did::Ran, field("command")),
                    "Read" => (Did::Read, field("file_path")),
                    "Write" | "Edit" | "NotebookEdit" => (Did::Wrote, field("file_path")),
                    "WebSearch" => (Did::Searched, field("query")),
                    "WebFetch" => (Did::Opened, field("url")),
                    "Glob" | "Grep" => (Did::Used(name.to_owned()), field("pattern")),
                    _ => (Did::Used(name.to_owned()), String::new()),
                };
                self.push(did, &text);
            }
            _ => {}
        }
    }

    fn push(&self, did: Did, text: &str) {
        let mut text = text.trim().to_owned();
        for (long, short) in &self.names {
            text = text.replace(long, short);
        }
        if text.chars().count() > MOST_CHARS {
            text = text.chars().take(MOST_CHARS).collect::<String>() + "…";
        }
        if let Ok(mut steps) = self.steps.lock() {
            if steps.len() >= MOST_STEPS {
                steps.remove(0);
            }
            steps.push(Step {
                at: self.started.elapsed().as_secs(),
                did,
                text,
            });
        }
    }

    /// What the AI said in the end: the report of `claude`'s stream (or, if it
    /// was cut short, the last thing it said), or everything a plain command
    /// printed.
    pub(crate) fn report(self) -> String {
        if self.stream {
            self.result.or(self.said).unwrap_or_default()
        } else {
            self.plain.trim().to_owned()
        }
    }
}

/// The parts of a message in `claude`'s stream.
fn parts(event: &Value) -> impl Iterator<Item = &Value> {
    event
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The text of a tool's answer: a string, or a list of parts with text.
fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listener() -> (Steps, Listener) {
        let steps = Steps::default();
        let listener = Listener::new(
            Arc::clone(&steps),
            Path::new("/work/ble.cwft"),
            Path::new("/work/library"),
            Path::new("/bin/copperweft-app"),
        );
        (steps, listener)
    }

    fn heard(steps: &Steps) -> Vec<(Did, String)> {
        steps
            .lock()
            .expect("the steps")
            .iter()
            .map(|step| (step.did.clone(), step.text.clone()))
            .collect()
    }

    /// ★ `claude`'s stream: what it says, what it runs, reads, writes and
    /// looks up, and what failed, each as a step; the report is the last line.
    #[test]
    fn a_stream_becomes_steps_and_the_report_is_its_result() {
        let (steps, mut listener) = listener();
        for line in [
            r#"{"type":"system","subtype":"init","cwd":"/work"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Looking at the board first."},{"type":"tool_use","id":"a","name":"Bash","input":{"command":"/bin/copperweft-app do /work/ble.cwft --library /work/library status"}}]}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"{\"ok\":true}","is_error":false}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"Read","input":{"file_path":"/work/ai-work/place.json"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":[{"type":"text","text":"File does not exist."}],"is_error":true}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"c","name":"Write","input":{"file_path":"/work/ai-work/place.json","content":"{}"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"d","name":"WebSearch","input":{"query":"MX25R512F datasheet"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"e","name":"WebFetch","input":{"url":"https://example.com/ds.pdf","prompt":"pins"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"f","name":"Grep","input":{"pattern":"CS#"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Moved Y1."}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Moved Y1 0.5 mm closer to U1."}"#,
        ] {
            listener.hear(line);
        }
        assert_eq!(
            heard(&steps),
            [
                (Did::Said, "Looking at the board first.".to_owned()),
                // The paths every command repeats are not shown
                (Did::Ran, "copperweft-app do ble.cwft status".to_owned()),
                (Did::Read, "ai-work/place.json".to_owned()),
                (Did::Failed, "File does not exist.".to_owned()),
                (Did::Wrote, "ai-work/place.json".to_owned()),
                (Did::Searched, "MX25R512F datasheet".to_owned()),
                (Did::Opened, "https://example.com/ds.pdf".to_owned()),
                (Did::Used("Grep".to_owned()), "CS#".to_owned()),
                (Did::Said, "Moved Y1.".to_owned()),
            ]
        );
        assert_eq!(listener.report(), "Moved Y1 0.5 mm closer to U1.");
    }

    /// On Windows the commands run in PowerShell; they are shown like Bash's, and the project's
    /// folder is left out of a path whichever way its slashes go.
    #[test]
    fn a_powershell_command_is_shown_as_a_command() {
        let (steps, mut listener) = listener();
        listener.hear(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"PowerShell","input":{"command":"copperweft-app do /work/ble.cwft --library /work/library status"}}]}}"#);
        assert_eq!(
            heard(&steps),
            [(Did::Ran, "copperweft-app do ble.cwft status".to_owned())]
        );
        #[cfg(windows)]
        {
            let steps = Steps::default();
            let mut listener = Listener::new(
                steps.clone(),
                Path::new(r"C:\my boards\led.cwft"),
                Path::new(r"C:\my boards\library"),
                Path::new(r"C:\bin\copperweft-app.exe"),
            );
            for line in [
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Read","input":{"file_path":"C:\\my boards\\ai-work\\a.json"}}]}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"PowerShell","input":{"command":"copperweft-app do \"C:/my boards/led.cwft\" --library \"C:/my boards/library\" circuit apply \"C:/my boards/ai-work/a.json\""}}]}}"#,
            ] {
                listener.hear(line);
            }
            assert_eq!(
                heard(&steps),
                [
                    (Did::Read, r"ai-work\a.json".to_owned()),
                    (
                        Did::Ran,
                        r#"copperweft-app do led.cwft circuit apply "ai-work/a.json""#.to_owned()
                    ),
                ]
            );
        }
    }

    /// A stream that was cut short (the AI was stopped) reports the last
    /// thing it said, not the JSON.
    #[test]
    fn a_stream_cut_short_reports_the_last_thing_said() {
        let (_, mut listener) = listener();
        listener.hear(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Placing the capacitors."}]}}"#);
        listener.hear(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"x"}}]}}"#);
        assert_eq!(listener.report(), "Placing the capacitors.");
    }

    /// Another command's output is plain text: every line is a step, and all
    /// of it is the report — a line of JSON that is not the stream's included.
    #[test]
    fn plain_lines_are_steps_and_all_of_them_are_the_report() {
        let (steps, mut listener) = listener();
        for line in ["reading the circuit", "", r#"{"placed": 3}"#, "  done  "] {
            listener.hear(line);
        }
        assert_eq!(
            heard(&steps),
            [
                (Did::Said, "reading the circuit".to_owned()),
                (Did::Said, r#"{"placed": 3}"#.to_owned()),
                (Did::Said, "done".to_owned()),
            ]
        );
        assert_eq!(
            listener.report(),
            "reading the circuit\n\n{\"placed\": 3}\n  done"
        );
    }

    /// A run that never ends does not keep every step it ever took.
    #[test]
    fn the_oldest_steps_are_dropped_from_a_very_long_run() {
        let (steps, mut listener) = listener();
        for index in 0..MOST_STEPS + 5 {
            listener.hear(&format!("line {index}"));
        }
        let steps = steps.lock().expect("the steps");
        assert_eq!(steps.len(), MOST_STEPS);
        assert_eq!(steps[0].text, "line 5");
    }
    #[test]
    fn codex_reports_commands_and_the_last_message_without_raw_events() {
        let (steps, mut listener) = listener();
        for line in [
            r#"{"type":"thread.started","thread_id":"123"}"#,
            r#"{"type":"item.started","item":{"type":"command_execution","command":"check"}}"#,
            r#"{"type":"item.completed","item":{"type":"command_execution","status":"failed","aggregated_output":"missing component"}}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Added C1."}}"#,
            r#"{"type":"turn.completed"}"#,
        ] {
            listener.hear(line);
        }
        assert_eq!(listener.report(), "Added C1.");
        assert_eq!(
            heard(&steps),
            vec![
                (Did::Ran, "check".into()),
                (Did::Failed, "missing component".into()),
                (Did::Said, "Added C1.".into())
            ]
        );
    }
}
