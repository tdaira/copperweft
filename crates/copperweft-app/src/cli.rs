//! The tools (commands) that advance a design without opening the window. **This is how the AI works on a design.**
//!
//! ```sh
//! copperweft-app lib  [--library DIR] <command…>            # the part library
//! copperweft-app do <project.cwft> [--library DIR] <command…>  # the design
//! ```
//!
//! # Conventions
//!
//! - **The reply is one JSON value** (standard output). If `ok` is false,
//!   `problems` lists the reasons. The AI reads the reply to decide its next
//!   step, so it gets structure, not prose written for a person
//! - **One command opens, changes and saves.** No intermediate state is carried
//!   over. The window shows the same thing once it reopens the saved project
//! - **It takes the same path as the window.** A command calls the same operation
//!   on [`App`]. A design made with the tools can never fail to open in the window

use std::path::{Path, PathBuf};

use copperweft_library::{Library, Part};
use copperweft_units::{Angle, Nm};
use serde_json::{Value, json};

use crate::App;
use crate::design::Page;

/// The commands under `do <project> board`. **The one list**: the usage of `do`
/// and of `board` both say it.
const BOARD_COMMANDS: &str = "board commands: outline / layers / stackup / rules / place / placement / compact / autoplace / spread / \
     antenna / antenna show / antenna tune / antenna apply / fdtd / fdtd grid / keepout / keepouts / zone / zone add / zone remove / zones / tie / untie / \
     jlcpcb / ties / lock / unlock / connect / route / unroute / population / mechanical / signal / impedance / fanout / via / track / remove / copper / \
     tidy / stock <mouser|digikey|both> [boards | part <manufacturer> <mpn> [quantity]] / check [--all] / png / png3d";

/// The result of a command. `Err` is the list of reasons it could not be done.
type Outcome = Result<Value, Vec<String>>;

fn fail<T>(why: impl Into<String>) -> Result<T, Vec<String>> {
    Err(vec![why.into()])
}

/// Takes `--name value` out of the arguments.
fn take_option(args: &mut Vec<String>, name: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == name)?;
    if at + 1 >= args.len() {
        return None;
    }
    args.remove(at);
    Some(args.remove(at))
}

/// Where the library is kept. In order: `--library`, `COPPERWEFT_LIBRARY`,
/// `library/` beside the project, `library/` in the current directory.
fn library_root(explicit: Option<String>, project: Option<&Path>) -> PathBuf {
    if let Some(root) = explicit {
        return PathBuf::from(root);
    }
    if let Some(root) = std::env::var_os("COPPERWEFT_LIBRARY") {
        return PathBuf::from(root);
    }
    if let Some(beside) = project
        .and_then(Path::parent)
        .map(|parent| parent.join("library"))
        && beside.is_dir()
    {
        return beside;
    }
    PathBuf::from("library")
}

fn open_library(root: &Path) -> Result<Library, Vec<String>> {
    Library::open(root).map_err(|why| vec![format!("library {}: {why}", root.display())])
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, Vec<String>> {
    let text = std::fs::read_to_string(path).map_err(|why| vec![format!("{path}: {why}")])?;
    serde_json::from_str(&text).map_err(|why| vec![format!("{path}: {why}")])
}

fn length(text: &str) -> Result<Nm, Vec<String>> {
    let text = if text.ends_with("mm") {
        text.to_owned()
    } else {
        format!("{text}mm")
    };
    serde_json::from_value(Value::String(text.clone()))
        .map_err(|why| vec![format!("length {text}: {why}")])
}

fn part_json(part: &Part) -> Value {
    serde_json::to_value(part).unwrap_or(Value::Null)
}

/// The guide, or one of the descriptions it names (`guide zone`).
fn guide(topic: Option<&str>) -> Result<&'static str, String> {
    let Some(topic) = topic else {
        return Ok(crate::ai::GUIDE);
    };
    crate::ai::TOPICS
        .iter()
        .find(|(name, _)| *name == topic)
        .map(|(_, text)| *text)
        .ok_or_else(|| {
            let names: Vec<&str> = crate::ai::TOPICS.iter().map(|(name, _)| *name).collect();
            format!(
                "there is no guide on `{topic}`. `guide` alone is the whole guide; the topics are: {}",
                names.join(" ")
            )
        })
}

/// The entry point. Returns the exit code.
pub(crate) fn run(mut args: Vec<String>) -> i32 {
    if args.first().map(String::as_str) == Some("guide") {
        // The guide is printed as it is (wrapped in JSON, the reader would have to restore the line breaks)
        return match guide(args.get(1).map(String::as_str)) {
            Ok(text) => {
                println!("{text}");
                0
            }
            Err(why) => {
                eprintln!("{why}");
                1
            }
        };
    }
    let outcome = dispatch(&mut args);
    let (code, value) = match outcome {
        Ok(mut value)
            if value.get("can_import") == Some(&Value::Bool(false))
                && args.first().is_some_and(|s| s == "import-kicad") =>
        {
            value["ok"] = Value::Bool(false);
            (1, value)
        }
        Ok(mut value) => {
            if let Some(map) = value.as_object_mut() {
                map.insert("ok".into(), Value::Bool(true));
            }
            (0, value)
        }
        Err(problems) => (1, json!({ "ok": false, "problems": problems })),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
    );
    code
}

/// Runs a tool from a test. Returns the reply without printing it.
#[cfg(test)]
pub(crate) fn call(mut args: Vec<String>) -> Outcome {
    dispatch(&mut args)
}

fn dispatch(args: &mut Vec<String>) -> Outcome {
    let library = take_option(args, "--library");
    match args.first().map(String::as_str) {
        Some("import-kicad") => crate::kicad_board::command(&args[1..]),
        Some("lib") => {
            let root = library_root(library, None);
            lib(&root, &args[1..])
        }
        Some("do") => {
            let Some(project) = args.get(1).cloned() else {
                return fail("`do` must be followed by the location of a project (.cwft)");
            };
            let project = PathBuf::from(project);
            let root = library_root(library, Some(&project));
            design(&project, &root, &args[2..])
        }
        // Not a command on the design: a file from the web, for whoever is
        // designing to read ([`crate::fetch`])
        Some("fetch") => {
            let [_, url, folder] = args.as_slice() else {
                return fail(
                    "fetch <https URL> <folder>: downloads the file into the folder (which must \
                     be under the current one) and unpacks it there if it is a .zip",
                );
            };
            let under = std::env::current_dir()
                .map_err(|why| vec![format!("the current folder cannot be found: {why}")])?;
            crate::fetch::fetch(url, folder, &under).map_err(|why| vec![why])
        }
        _ => fail("start with lib / do / fetch / guide"),
    }
}

fn lib(root: &Path, args: &[String]) -> Outcome {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["list"] => {
            let library = open_library(root)?;
            Ok(json!({
                "library": root.display().to_string(),
                "parts": library.parts().iter().map(|part| json!({
                    "mpn": part.mpn,
                    "category": part.category,
                    "description": part.description,
                    "symbol": part.symbol,
                    "footprint": part.footprint,
                })).collect::<Vec<_>>(),
            }))
        }
        ["search", needle] => {
            let library = open_library(root)?;
            Ok(json!({
                "parts": library.search(needle).into_iter().map(part_json).collect::<Vec<_>>(),
            }))
        }
        ["show", mpn] => {
            let library = open_library(root)?;
            let Some(part) = library.find(mpn) else {
                return fail(format!("part {mpn} is not in the library"));
            };
            let symbol = library
                .symbol(&part.symbol)
                .map_err(|why| vec![why.to_string()])?;
            let footprint = library
                .footprint(&part.footprint)
                .map_err(|why| vec![why.to_string()])?;
            Ok(json!({
                "part": part_json(part),
                "pins": symbol.pins.iter().map(|pin| json!({
                    "number": pin.number,
                    "name": pin.name,
                    "role": pin.role,
                })).collect::<Vec<_>>(),
                "pads": footprint.pads.iter().map(|pad| pad.name.clone()).collect::<Vec<_>>(),
                "size": {
                    "width": footprint.pad_bounds().width().to_string(),
                    "height": footprint.pad_bounds().height().to_string(),
                },
            }))
        }
        // The location is a file or an https URL ([`crate::kicad_part`]). If names follow, only those are imported
        ["import-symbols", source, only @ ..] => {
            let library = Library::create(root).map_err(|why| vec![why.to_string()])?;
            let path = crate::kicad_part::local_symbols(source).map_err(|why| vec![why])?;
            let only: Vec<String> = only.iter().map(|name| (*name).to_owned()).collect();
            let names = library
                .import_symbols(&path, &only)
                .map_err(|why| vec![why.to_string()])?;
            let footprints: serde_json::Map<String, Value> = names
                .iter()
                .filter_map(|name| {
                    let named = library.symbol(name).ok()?.footprint?;
                    Some((name.clone(), Value::String(named)))
                })
                .collect();
            Ok(json!({ "symbols": names, "source": source, "footprint_named_by": footprints }))
        }
        ["import-footprint", source] => {
            let library = Library::create(root).map_err(|why| vec![why.to_string()])?;
            let path = crate::kicad_part::local_footprint(source).map_err(|why| vec![why])?;
            let name = library
                .import_footprint(&path)
                .map_err(|why| vec![why.to_string()])?;
            // What the file has and the model cannot hold (a malformed drill, a special pad
            // attribute …). The shape that was read differs from the file by these.
            let not_read: Vec<String> = library
                .footprint_reporting(&name)
                .map_err(|why| vec![why.to_string()])?
                .unsupported
                .iter()
                .map(ToString::to_string)
                .collect();
            Ok(json!({ "footprint": name, "source": source, "not_read": not_read }))
        }
        ["author-footprint", name, spec] => {
            let library = Library::create(root).map_err(|why| vec![why.to_string()])?;
            let sheet: copperweft_library::FootprintSheet = read_json(spec)?;
            let footprint = sheet.build(name).map_err(|why| vec![why.to_string()])?;
            library
                .put_footprint(&footprint)
                .map_err(|why| vec![why.to_string()])?;
            Ok(json!({
                "footprint": footprint.name,
                "pads": footprint.pads.len(),
                "width": footprint.pad_bounds().width().to_string(),
                "height": footprint.pad_bounds().height().to_string(),
                "models": footprint
                    .models
                    .iter()
                    .map(|model| model.path.as_str())
                    .collect::<Vec<_>>(),
            }))
        }
        ["author-symbol", spec] => {
            let library = Library::create(root).map_err(|why| vec![why.to_string()])?;
            let spec: copperweft_library::SymbolSpec = read_json(spec)?;
            let symbol = copperweft_library::build_symbol(&spec);
            library
                .put_symbol(&symbol)
                .map_err(|why| vec![why.to_string()])?;
            Ok(json!({ "symbol": symbol.name, "pins": symbol.pins.len() }))
        }
        ["basic-symbol", kind, name] => {
            let library = Library::create(root).map_err(|why| vec![why.to_string()])?;
            let symbol = if *kind == "single_pin" {
                copperweft_library::single_pin(name)
            } else {
                let kind: copperweft_library::TwoTerminal =
                    serde_json::from_value(Value::String((*kind).to_owned())).map_err(|_| {
                        vec![format!(
                            "there is no {kind} (resistor / capacitor / inductor / crystal / led / diode / ferrite / single_pin)"
                        )]
                    })?;
                copperweft_library::two_terminal(kind, name)
            };
            library
                .put_symbol(&symbol)
                .map_err(|why| vec![why.to_string()])?;
            Ok(json!({ "symbol": symbol.name, "pins": symbol.pins.len() }))
        }
        ["put-part", path] => {
            let mut library = Library::create(root).map_err(|why| vec![why.to_string()])?;
            // Read strictly: a field the ledger does not have is refused by name
            let part = Part::from(read_json::<copperweft_library::PartSpec>(path)?);
            let mpn = part.mpn.clone();
            library
                .put_part(part)
                .map_err(|why| vec![why.to_string()])?;
            let mismatches = library.verify(&mpn).map_err(|why| vec![why.to_string()])?;
            Ok(json!({
                "part": mpn,
                "mismatches": mismatches.iter().map(ToString::to_string).collect::<Vec<_>>(),
            }))
        }
        ["verify", mpn] => {
            let library = open_library(root)?;
            let mismatches = library.verify(mpn).map_err(|why| vec![why.to_string()])?;
            Ok(json!({
                "part": mpn,
                "mismatches": mismatches.iter().map(ToString::to_string).collect::<Vec<_>>(),
            }))
        }
        ["verify"] => {
            let library = open_library(root)?;
            let mut all = serde_json::Map::new();
            for part in library.parts() {
                let mismatches = library
                    .verify(&part.mpn)
                    .map_err(|why| vec![why.to_string()])?;
                if !mismatches.is_empty() {
                    all.insert(
                        part.mpn.clone(),
                        json!(
                            mismatches
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                        ),
                    );
                }
            }
            Ok(json!({ "parts": library.parts().len(), "mismatches": all }))
        }
        _ => fail(
            "lib commands: list / search <word> / show <part number> / import-symbols <.kicad_sym> / \
             import-footprint <.kicad_mod> / author-footprint <name> <spec.json> / \
             author-symbol <spec.json> / basic-symbol <kind> <name> / put-part <part.json> / \
             verify [part number]",
        ),
    }
}

/// Opens the project. If there is none, starts empty (it is created by the first save).
fn open(project: &Path) -> Result<App, Vec<String>> {
    if project.exists() && !copperweft_project::is_project(project) {
        return fail(format!("{} is not a Copperweft project", project.display()));
    }
    // **Hold the pen while reading too.** Do not read files someone else is in the middle of writing
    let pen = match crate::share::Pen::try_take(project, std::time::Duration::from_secs(10)) {
        Ok(pen) => pen,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !project.exists() => None,
        Err(e) => return fail(format!("Cannot lock {}: {e}", project.display())),
    };
    if pen.is_none() && project.exists() {
        return fail(
            "someone else is in the middle of writing, and the turn to read has not come. Wait a little and try again",
        );
    }
    let mut app = App::open(Some(project.to_path_buf()), false);
    drop(pen);
    if app.open_failed {
        return fail(app.status);
    }
    // Write as a tool: do not save unless the revision is still the one that was read
    app.writer = Some(LABEL.with(|label| label.borrow().clone()));
    Ok(app)
}

thread_local! {
    /// The command being run now. Left in the project's revision as "who did what".
    static LABEL: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn save(app: &mut App) -> Result<(), Vec<String>> {
    app.save();
    if app.save_failed {
        return fail(app.status.clone());
    }
    Ok(())
}

fn design(project: &Path, library_root: &Path, args: &[String]) -> Outcome {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    LABEL.with(|label| *label.borrow_mut() = words.join(" "));
    match words.as_slice() {
        ["status"] => {
            let mut app = open(project)?;
            let mut reply = status(&mut app);
            // Not fatal, and nothing is updated: the names are for the reader to act on
            reply["footprints_differ_from_library"] = json!(
                crate::sheet_edit::footprints_differing_from_library(&app.board, library_root)
            );
            Ok(reply)
        }
        ["page"] | ["page", "show"] => {
            let app = open(project)?;
            Ok(json!({
                "page": app.workflow.page.key(),
                "check": app.workflow.page.what_to_check(),
            }))
        }
        // **The only thing that changes is "the page shown first the next time a window opens".** An open window
        // keeps the page it is looking at. Every command can be run whichever page is being looked at
        ["page", "go", key] => {
            let Some(page) = Page::from_key(key) else {
                return fail(format!("there is no page {key} (schematic / layout)"));
            };
            let mut app = open(project)?;
            app.go_to_page(page);
            save(&mut app)?;
            Ok(json!({ "page": page.key() }))
        }
        ["circuit", "show"] => {
            let app = open(project)?;
            Ok(json!({ "circuit": app.circuit_spec() }))
        }
        ["circuit", "apply", path] => {
            let text =
                std::fs::read_to_string(path).map_err(|why| vec![format!("{path}: {why}")])?;
            let spec = crate::circuit::CircuitSpec::read(&text)
                .map_err(|why| vec![format!("{path}: {why}")])?;
            let library = open_library(library_root)?;
            let mut app = open(project)?;
            let mut result = app.apply_circuit(&spec, &library)?;
            let erc = app.erc_summary();
            save(&mut app)?;
            if let Some(map) = result.as_object_mut() {
                map.insert("erc".into(), erc);
            }
            Ok(result)
        }
        ["circuit", "erc"] => {
            let mut app = open(project)?;
            Ok(json!({ "erc": app.erc_summary() }))
        }
        ["schematic", "layout"] => {
            let mut app = open(project)?;
            app.layout_schematic();
            save(&mut app)?;
            Ok(json!({ "symbols": app.schematic.symbols.len() }))
        }
        ["schematic", "move", reference, x, y, rest @ ..] => {
            let mut app = open(project)?;
            let at = copperweft_geom::Point::new(length(x)?, length(y)?);
            let rotation = match rest {
                [] => None,
                [degrees] => Some(
                    Angle::parse_deg(degrees)
                        .map_err(|why| vec![format!("angle {degrees}: {why}")])?,
                ),
                _ => return fail("schematic move <reference designator> <x> <y> [angle]"),
            };
            if !app.move_symbol(reference, at, rotation) {
                return fail(format!("{reference} is not on the schematic"));
            }
            save(&mut app)?;
            Ok(json!({ "moved": reference }))
        }
        ["schematic", "png", out, rest @ ..] => {
            let mut app = open(project)?;
            app.sheet.full_detail = true;
            for pair in rest.chunks(2) {
                match pair {
                    ["--detail", "overview"] => app.sheet.full_detail = false,
                    ["--net", net] => app.sheet.net = Some((*net).to_owned()),
                    ["--block", block] => app.sheet.focus = Some((*block).to_owned()),
                    ["--tab", tab] => show_tab(&mut app, tab)?,
                    ["--select", reference] => app.sheet.selected = vec![(*reference).to_owned()],
                    _ => {
                        return fail(
                            "schematic png <out.png> [--detail overview] [--net name] [--block block or reference designator] \
                             [--tab right-hand tab] [--select reference designator]",
                        );
                    }
                }
            }
            if !app.workflow.page.is_schematic() {
                app.workflow.page = Page::Schematic;
            }
            picture(&mut app, out, None)
        }
        ["ai", instruction] => {
            // The same path as the window's AI dock: save → backup → AI → reload → log
            let mut app = open(project)?;
            if app.path.as_ref().is_none_or(|path| !path.exists()) {
                save(&mut app)?;
            }
            // Legacy terminal syntax stays out of the window's prompt field.
            use crate::ai::Provider;
            let text = instruction.trim();
            let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
            if command == "/astra" {
                app.ai.provider = Provider::Astra;
                app.ai.instruction = rest.trim().to_owned();
            } else {
                app.ai.instruction = text.to_owned();
            }
            app.ai_start();
            if !app.ai.is_running() {
                return fail(app.status);
            }
            app.ai_wait();
            let last = app.workflow.log.last();
            if app.ai.provider == Provider::Astra
                && let Some(entry) = last
                && entry.who == "tool"
            {
                return fail(entry.english());
            }
            Ok(json!({
                "page": app.workflow.page.key(),
                "who": last.map(|entry| entry.who.clone()),
                "needs_input": last.is_some_and(|entry| entry.who == "ai" && crate::ai::input_question(&entry.text).is_some()),
                "said": last.map(crate::design::LogEntry::english),
                "status": app.status,
            }))
        }
        ["board", rest @ ..] => board(project, rest),
        // The files a board house is sent. Refused while a short or a keepout violation remains
        ["fab", "--preview", folder] => {
            open(project)?.export_report(Path::new(folder), crate::board_tools::FabMode::Preview)
        }
        ["fab", folder] if *folder != "--preview" => {
            let mut app = open(project)?;
            app.write_fab(Path::new(folder))
        }
        _ => fail(format!(
            "do commands: status / ai <instruction> / page [show|go <page>] / circuit show|apply <circuit.json>|erc / \
             schematic layout|move <reference designator> <x> <y> [angle]|png <out.png> [--net name] [--block block] / \
             board <command> / fab [--preview] <folder>. {BOARD_COMMANDS}"
        )),
    }
}

/// The right-hand tab to have open when taking a picture (`Selection` `Overview` `Components` …).
fn show_tab(app: &mut App, name: &str) -> Result<(), Vec<String>> {
    let tab = crate::inspector::Tab::ALL
        .into_iter()
        .find(|tab| tab.label() == name)
        .ok_or_else(|| {
            let all: Vec<&str> = crate::inspector::Tab::ALL
                .iter()
                .map(|tab| tab.label())
                .collect();
            vec![format!("the tab must be one of {}", all.join(" / "))]
        })?;
    app.tab = tab;
    Ok(())
}

/// The board commands.
fn board(project: &Path, words: &[&str]) -> Outcome {
    let mut app = open(project)?;
    let result = match words {
        ["stock", args @ ..] => return crate::mouser::stock(&app, args),
        ["compact", w, h, refs @ ..] => app.compact(length(w)?, length(h)?, refs)?,
        ["outline", width, height] => app.set_outline(length(width)?, length(height)?)?,
        ["outline", path] => {
            let spec: crate::board_tools::OutlineSpec = read_json(path)?;
            app.set_outline_shape(&spec)?
        }
        ["zones"] => return Ok(app.list_zones()),
        ["zone", "add", path] => {
            let spec: crate::board_tools::ZoneSpec = read_json(path)?;
            app.add_shaped_zone(&spec)?
        }
        ["zone", "remove", names @ ..] => app.remove_zones(names)?,
        ["ties"] => return Ok(app.list_ties()),
        ["tie", a, b] => app.tie_nets(a, b, None).map_err(|why| why.lines())?,
        ["tie", a, b, x, y, rest @ ..] => {
            let radius = match rest {
                [] => "1",
                [radius] => *radius,
                _ => return fail("board tie <net> <net> [<x> <y> [radius]]"),
            };
            let place = copperweft_rules::TiePlace {
                x: length(x)?,
                y: length(y)?,
                radius: length(radius)?,
            };
            app.tie_nets(a, b, Some(place)).map_err(|why| why.lines())?
        }
        ["untie", a, b] => app.untie_nets(a, b)?,
        ["lock", names @ ..] => app.set_locked(names, true)?,
        ["unlock", names @ ..] => app.set_locked(names, false)?,
        ["layers"] => {
            return Ok(json!({
                "layers": app.board.stackup.copper_count(),
                "finish":app.board.stackup.finish,
                "thickness": app.board.stackup.total_thickness().to_string(),
                "copper": app
                    .board
                    .stackup
                    .copper
                    .iter()
                    .map(|layer| json!({
                        "name": layer.name,
                        "thickness": layer.thickness.to_string(),
                    }))
                    .collect::<Vec<_>>(),
                "dielectrics": app
                    .board
                    .stackup
                    .dielectrics
                    .iter()
                    .map(|layer| json!({
                        "name": layer.name,
                        "thickness": layer.thickness.to_string(),
                        "epsilon_r": layer.epsilon_r,
                    }))
                    .collect::<Vec<_>>(),
            }));
        }
        ["layers", count] => {
            let count = count
                .parse::<u8>()
                .map_err(|_| vec![format!("`{count}` is not a number of layers")])?;
            app.set_layer_count(count).map_err(|why| why.lines())?
        }
        ["stackup", path] => {
            let spec: crate::layout::StackSpec = read_json(path)?;
            app.set_stack_spec(spec)?
        }
        ["jlcpcb", key] => {
            let d = copperweft_rules::JlcDensity::ALL
                .into_iter()
                .find(|d| d.key() == *key)
                .ok_or_else(|| {
                    vec!["board jlcpcb conservative|economy|standard|dense|hdi".to_owned()]
                })?;
            app.apply_density(d)?;
            json!({"fab":app.rules.fab})
        }
        ["rules", path] => app.set_rules(&read_json(path)?)?,
        ["place", path] => {
            let spec: crate::layout::PlacementSpec = read_json(path)?;
            app.place_parts(&spec)?
        }
        ["placement"] => return Ok(placement(&app)),
        ["autoplace"] => app.place_rest(),
        ["autoplace", "multi"] => app.multi_place(40_000)?,
        ["autoplace", "multi", steps] => {
            let Some(n) = steps
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=20_000_000).contains(n))
            else {
                return fail("expected 1..20000000 annealing steps per start");
            };
            app.multi_place(n)?
        }
        ["spread", rest @ ..] => {
            let (ring, gap) = match rest {
                [] => ("1.3", "0.5"),
                [ring] => (*ring, "0.5"),
                [ring, gap] => (*ring, *gap),
                _ => {
                    return fail(
                        "board spread [room to leave in front of an IC's pins] [gap between components]",
                    );
                }
            };
            app.spread_parts(length(ring)?, length(gap)?)
        }
        ["fdtd", path] => return crate::fdtd::commands::run(&app.board, path, false),
        ["fdtd", "grid", path] => return crate::fdtd::commands::run(&app.board, path, true),
        ["antenna", "show"] => {
            return Ok(
                json!({"antenna":crate::antenna_design::existing(&app),"global_tie":app.antenna_global_tie()}),
            );
        }
        ["antenna", "tune", settings] => return crate::fdtd::tune::compare(&app, settings, None),
        ["antenna", "tune", settings, path] => {
            return crate::fdtd::tune::compare(&app, settings, Some(path));
        }
        ["antenna", "apply", path] => {
            let spec = read_json(path)?;
            let global = app.antenna_global_tie();
            // CLI edits use the agent-generated geometry and the usual revision
            // guard on save. Only the GUI needs a human undo step.
            (app.board, app.rules.net_ties) =
                crate::antenna_design::trial(&app.board, &app.rules, &spec).map_err(|e| vec![e])?;
            json!({"antenna":spec,"retained_global_tie":global,"dropped_tracks":0})
        }
        ["antenna", path] => {
            let spec: crate::antenna::AntennaSpec = read_json(path)?;
            app.draw_antenna(&spec)?
        }
        ["keepouts"] => return Ok(app.list_keepouts()),
        ["keepout", "remove", names @ ..] => app.remove_keepouts(names)?,
        ["keepout", path] => {
            let spec: crate::keepouts::KeepoutsSpec = read_json(path)?;
            app.set_keepouts(&spec)?
        }
        ["zone", net, layers] => {
            let layers: Vec<u8> = layers
                .split(',')
                .map(|layer| layer.trim().parse::<u8>())
                .collect::<Result<_, _>>()
                .map_err(|why| vec![format!("layer {layers}: {why}")])?;
            app.add_zone(net, &layers)?
        }
        ["connect", from, to, rest @ ..] => {
            let width = match rest {
                [] => app.rules.track_width,
                [width] => length(width)?,
                _ => return fail("board connect <pin> <pin> [width]"),
            };
            app.connect_pins(from, to, width)?
        }
        ["route", "negotiate", iterations, pours @ ..] => {
            let Some(limit) = iterations
                .parse::<usize>()
                .ok()
                .filter(|n| (2..=2000).contains(n))
            else {
                return fail("board route negotiate <2..2000 iterations> [net per layer...]");
            };
            let count = app.board.stackup.copper_count();
            if !pours.is_empty()
                && (pours.len() != usize::from(count) || !app.board.zones.is_empty())
            {
                return fail(
                    "for final pours, start without zones and name one net per copper layer",
                );
            }
            for net in pours {
                app.net_named(net)?;
            }
            app.route_reporter.start(project);
            let routing = app.route_passes(1, true, Some(limit));
            for (layer, net) in (1..=count).zip(pours) {
                app.add_zone(net, &[layer])?;
            }
            let mut checked = app.board_check();
            checked["before_pour"] =
                json!({"unrouted":routing["unrouted"],"rounds":routing["rounds"]});
            checked
        }
        ["route", "hdi", rest @ ..] => {
            let repair = rest.first() == Some(&"repair");
            let rest = rest.strip_prefix(&["repair"]).unwrap_or(rest);
            let passes = match rest {
                [] => 64,
                [n] => n.parse::<usize>().unwrap_or(0),
                _ => 0,
            };
            if !(1..=64).contains(&passes) {
                return fail("board route hdi [repair] [1..64]");
            }
            let check = app.route_hdi(passes, repair)?;
            if repair {
                crate::compact::require_clean(&check)?;
            }
            check
        }
        ["route", "channels"] => {
            app.route_reporter.start(project);
            app.route_channels()?
        }
        ["route", "local", refs @ ..] => {
            app.route_reporter.start(project);
            let reply = app.route_local(refs)?;
            if reply["accepted"] != true {
                return Ok(reply);
            }
            reply
        }
        ["route", rest @ ..] => {
            let (budget, fast, movable) = match rest {
                [] => (None, false, &[][..]),
                ["fast", refs @ ..] => (None, true, refs),
                [n, "fast", refs @ ..] => (Some(n), true, refs),
                [n] => (Some(n), false, &[][..]),
                _ => return fail("board route [rounds] [fast [refs...]]"),
            };
            let rounds = budget
                .map(|n| {
                    n.parse::<usize>()
                        .map_err(|why| vec![format!("rounds {n}: {why}")])
                })
                .transpose()?
                .unwrap_or(if fast { 2 } else { 8 });
            app.route_reporter.start(project);
            if movable.is_empty() {
                app.route_all(rounds, fast)
            } else {
                app.route_with_placement(rounds, movable)?
            }
        }
        ["population", mode @ ("fit" | "dnp"), refs @ ..] if !refs.is_empty() => {
            for reference in refs {
                if !app
                    .board
                    .components
                    .values()
                    .any(|c| c.reference == *reference)
                {
                    return fail(format!("unknown component {reference}"));
                }
            }
            for c in app.board.components.values_mut() {
                if refs.contains(&c.reference.as_str()) {
                    c.dnp = *mode == "dnp";
                }
            }
            json!({"dnp":*mode=="dnp","references":refs})
        }
        ["unroute"] => json!({ "dropped_tracks": app.drop_machine_routing() }),
        ["unroute", nets @ ..] => app.unroute_nets(nets)?,
        ["mechanical"] => return app.mechanical(app.project_limits()?),
        ["mechanical", path] => return app.mechanical(read_json(path)?),
        ["signal", radius, names @ ..] => return app.signal_report(names, length(radius)?),
        ["impedance", layer, width, gap] => {
            return crate::signal::impedance(
                &app.board.stackup,
                layer
                    .parse()
                    .map_err(|_| vec!["invalid layer".to_owned()])?,
                length(width)?,
                length(gap)?,
            );
        }
        ["fanout", path] => {
            let set = app.fanout_changes(read_json(path)?)?;
            let diff = copperweft_edit::diff(&app.board, &set);
            app.editor
                .apply_changes(&mut app.board, &set)
                .map_err(|why| vec![why.to_string()])?;
            app.refill_zones();
            json!({"vias": diff.added_vias, "tracks": diff.added_tracks,"changes":set.len()})
        }
        ["via", x, y, net] => {
            app.add_via(copperweft_geom::Point::new(length(x)?, length(y)?), net)?
        }
        ["track", net, layer, width, coords @ ..] => {
            if coords.len() < 4 || coords.len() % 2 != 0 {
                return fail("board track <net> <layer> <width> <x1> <y1> <x2> <y2> [<x> <y>…]");
            }
            let layer = layer
                .parse::<u8>()
                .map_err(|why| vec![format!("layer {layer}: {why}")])?;
            let mut points = Vec::new();
            for pair in coords.chunks(2) {
                points.push(copperweft_geom::Point::new(
                    length(pair[0])?,
                    length(pair[1])?,
                ));
            }
            app.add_track(net, layer, length(width)?, points)?
        }
        ["remove", names @ ..] if !names.is_empty() => app.remove_copper(names)?,
        ["copper", net] => return app.copper_of(net),
        ["tidy"] => {
            app.route_reporter.start(project);
            app.tidy_routing()
        }
        ["check"] | ["check", "--all"] => {
            let mut report = app.board_check_listing(words.len() == 2);
            if let Some(map) = report.as_object_mut() {
                map.insert("placement".into(), app.placement_report());
            }
            return Ok(report);
        }
        ["png", out, rest @ ..] => {
            let mut around = None;
            let mut rest: &[&str] = rest;
            loop {
                match rest {
                    [] => break,
                    ["--no-overlays", tail @ ..] => {
                        app.drc.hide_overlays = true;
                        rest = tail;
                    }
                    ["--layer", layer, tail @ ..] => {
                        let count = app.board.stackup.copper_count();
                        let layer = layer
                            .parse::<u8>()
                            .ok()
                            .filter(|layer| (1..=count).contains(layer))
                            .ok_or_else(|| vec![format!("the layer must be 1-{count}")])?;
                        app.set_layer(copperweft_model::CopperLayer(layer - 1));
                        rest = tail;
                    }
                    ["--around", x, y, span, tail @ ..] => {
                        let (x, y, half) = (length(x)?, length(y)?, length(span)? / 2);
                        around = Some(copperweft_geom::Aabb::from_corners(
                            copperweft_geom::Point::new(x - half, y - half),
                            copperweft_geom::Point::new(x + half, y + half),
                        ));
                        rest = tail;
                    }
                    ["--tab", tab, tail @ ..] => {
                        show_tab(&mut app, tab)?;
                        rest = tail;
                    }
                    ["--select", reference, tail @ ..] => {
                        let id = app
                            .board
                            .component_by_reference(reference)
                            .map(|(id, _)| id)
                            .ok_or_else(|| vec![format!("{reference} is not on the board")])?;
                        app.editor
                            .selection_mut()
                            .set(copperweft_edit::ObjectRef::Component(id));
                        rest = tail;
                    }
                    _ => {
                        return fail(
                            "board png <out.png> [--no-overlays] [--layer layer] [--around <x> <y> <view width>] \
                             [--tab right-hand tab] [--select reference designator]",
                        );
                    }
                }
            }
            if app.workflow.page.is_schematic() {
                app.workflow.page = Page::Layout;
            }
            app.drc.on = true;
            return picture(&mut app, out, around);
        }
        // The window with the 3D preview open: the board as the object that will be made
        ["png3d", out, rest @ ..] => {
            let usage = "board png3d <out.png> [--turn <yaw degrees> <pitch degrees>] [--closer <times>] \
                         (pitch 90 is the top view, -90 the bottom; without --turn the board is \
                         seen from the front left. --closer 2 is twice as close as the whole board)";
            let number = |text: &str, what: &str| {
                text.parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| vec![format!("{text} is not {what}")])
            };
            let (mut yaw, mut pitch, mut closer) = (
                copperweft_solid::Camera::DEFAULT_YAW.to_degrees(),
                copperweft_solid::Camera::DEFAULT_PITCH.to_degrees(),
                1.0,
            );
            let mut rest: &[&str] = rest;
            loop {
                match rest {
                    [] => break,
                    ["--turn", to_yaw, to_pitch, tail @ ..] => {
                        yaw = number(to_yaw, "an angle in degrees")?;
                        pitch = number(to_pitch, "an angle in degrees")?;
                        rest = tail;
                    }
                    ["--closer", times, tail @ ..] => {
                        closer = number(times, "a number of times")?;
                        if closer <= 0.0 {
                            return fail("--closer takes a number above 0");
                        }
                        rest = tail;
                    }
                    _ => return fail(usage),
                }
            }
            app.view3d.look_from(yaw, pitch, closer);
            if app.board.outline.is_empty() {
                return fail("the board has no outline yet, so there is nothing to show in 3D");
            }
            app.show_3d();
            let mut report = picture(&mut app, out, None)?;
            if let Some(map) = report.as_object_mut() {
                map.insert("triangles".into(), json!(app.view3d.triangles()));
                // How each part was drawn: from the 3D model its footprint
                // refers to, or as a body guessed from its pads; and the
                // references that could not be shown, with the reason.
                let (tally, problems) = app.view3d.parts();
                map.insert(
                    "parts".into(),
                    json!({ "from_models": tally.from_files, "guessed": tally.guessed }),
                );
                if !problems.is_empty() {
                    map.insert(
                        "models_not_shown".into(),
                        problems
                            .iter()
                            .map(|(path, why)| json!({ "model": path, "why": why }))
                            .collect(),
                    );
                }
            }
            return Ok(report);
        }
        _ => {
            return fail(BOARD_COMMANDS);
        }
    };
    save(&mut app)?;
    Ok(result)
}

/// The current positions (in the form `board place` accepts) and the placement check.
fn placement(app: &App) -> Value {
    let parts: Vec<Value> = app
        .board
        .components
        .values()
        .map(|component| {
            json!({
                "ref": component.reference,
                "x": component.at.x.to_string(),
                "y": component.at.y.to_string(),
                "rotation": component.rotation.as_mdeg() / 1000,
                "side": component.side,
                "locked": component.provenance.locked,
                "why": component.provenance.rationale.clone().unwrap_or_default(),
            })
        })
        .collect();
    json!({ "parts": parts, "report": app.placement_report() })
}

/// An outline of the design as it is now.
fn status(app: &mut App) -> Value {
    // Run the checks, to count the work left on the board
    app.drc.on = true;
    app.invalidate_drc();
    app.refresh_drc();
    let left = app.work_left();
    json!({
        "page": app.workflow.page.key(),
        "board_left": {
            "to_place": left.to_place,
            "to_route": left.to_route.unwrap_or(0),
        },
        "parts": app.board.components.len(),
        "nets": app.board.netlist.len(),
        "symbols_on_sheet": app.schematic.symbols.len(),
        "tracks": app.board.tracks.len(),
        "vias": app.board.vias.len(),
        "zones": app.board.zones.len(),
        "has_outline": !app.board.outline.is_empty(),
        "filled_capped_vias":app.rules.fab.filled_capped_vias,
    })
}

/// Builds the same screen as the window and writes it as a PNG.
///
/// `around` zooms in on this area of the board (the whole board if absent).
fn picture(app: &mut App, out: &str, around: Option<copperweft_geom::Aabb>) -> Outcome {
    let (width, height) = (1600.0, 1000.0);
    let mut window = crate::headless::Window::new(width, height);
    app.sheet.fit_pending = true;
    // Lay it out once to learn the screen size, then decide the area to fit
    window.frame(app, Vec::new());
    match around {
        Some(area) => app.camera = copperweft_view::Camera::fitting(area, app.view),
        None => app.fit(),
    }
    window.settle(app);
    let (w, h, rgb) = window.rasterize();
    std::fs::write(out, crate::headless::png(w, h, &rgb))
        .map_err(|why| vec![format!("{out}: {why}")])?;
    Ok(json!({ "picture": out, "width": w, "height": h }))
}
