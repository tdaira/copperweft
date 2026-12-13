//! The loop logger (`examples/loop-logger`): the fixture for boards of more than
//! four layers, built on two, four and six layers.
//!
//! It is a circuit of this project's own, and has no radio: a cabinet module that
//! measures four 4-20 mA current loops and answers on an RS-485 field bus. A 24 V
//! input with a fuse and a reverse-polarity diode, a step-down regulator to 5 V, a
//! linear regulator to 3.3 V, a quiet rail for the converter behind a ferrite bead,
//! a 48-pin controller with its crystal and debug header, a four-channel SPI
//! converter with a shunt reference, four shunt-and-filter inputs, a bus
//! transceiver with termination and bias, an I2C memory, two alarm outputs and
//! three lamps: 75 parts and 48 nets, with five supply nets and a GND, and
//! through-hole terminals on three edges.
//!
//! # What it is for
//!
//! **Checking that a board with more than four layers is routed correctly.**
//! The same circuit and placement are built three ways (see `build.sh`):
//!
//! | layers | inner layers | what the router has to do |
//! |---|---|---|
//! | 6 | GND, +3V3, +5V, GND | drop every pin of the two rails to its own plane |
//! | 4 | GND, +3V3 | route +5V as tracks |
//! | 2 | none | route every rail as tracks |
//!
//! # How "correctly" is decided
//!
//! Not by the router's own word, and not by DRC alone: by reading the fabrication
//! files back ([`super::fab_check`]).
//!
//! # Running the heavy tests
//!
//! Routing and tidying this board takes minutes per layer count in a release
//! build, so the tests that route are ignored by default:
//!
//! ```sh
//! cargo test -p copperweft-app --release loop_logger -- --ignored --nocapture
//! # one layer count, keeping the project to open in the window:
//! CW_LOGGER_OUT=~/programs/others/copperweft-check \
//!   cargo test -p copperweft-app --release loop_logger::the_logger_routes_on_six_layers \
//!   -- --ignored --nocapture
//! cargo run --release -p copperweft-app -- ~/programs/others/copperweft-check/logger-6.cwft
//! ```

use super::fab_check::{check_routed_copper, fab_connectivity, ties};
use super::*;
use copperweft_geom::Point;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/loop-logger")
}

fn file(name: &str) -> String {
    example().join(name).display().to_string()
}

/// A working place (a project) for each test. What the previous run left is removed.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("copperweft-logger-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a working place");
    dir.join("board.cwft")
}

fn tool(project: &Path, words: &[&str]) -> Value {
    let mut args = vec![
        "do".to_owned(),
        project.display().to_string(),
        "--library".to_owned(),
        file("library"),
    ];
    args.extend(words.iter().map(|word| (*word).to_owned()));
    crate::cli::call(args).unwrap_or_else(|why| panic!("{words:?}: {why:?}"))
}

fn count(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} is not a number: {value}"))
}

/// The zones of each build: (net, layers as the `board zone` command takes them).
fn zones(layers: u8) -> &'static [(&'static str, &'static str)] {
    match layers {
        6 => &[
            ("GND", "2"),
            ("+3V3", "3"),
            ("+5V", "4"),
            ("GND", "5"),
            ("GND", "1,6"),
        ],
        4 => &[("GND", "2"), ("+3V3", "3"), ("GND", "1,4")],
        2 => &[("GND", "1,2")],
        other => panic!("the logger is built on 2, 4 or 6 layers, not {other}"),
    }
}

/// Builds the logger up to just before routing, **in the same order as `build.sh`**:
/// circuit → outline → layers → rules → placement → zones.
fn built(name: &str, layers: u8) -> PathBuf {
    let project = scratch(name);
    tool(&project, &["circuit", "apply", &file("circuit.json")]);
    tool(&project, &["page", "go", "layout"]);
    tool(&project, &["board", "outline", "64", "46"]);
    tool(&project, &["board", "layers", &layers.to_string()]);
    tool(&project, &["board", "rules", &file("rules.json")]);
    tool(&project, &["board", "place", &file("placement.json")]);
    for (net, on) in zones(layers) {
        tool(&project, &["board", "zone", net, on]);
    }
    project
}

// ── Library and circuit ─────────────────────────────────

/// ★ The committed KiCad footprints are the same as those rebuilt from the
/// dimension tables, and every part's pins match its pads.
#[test]
fn the_library_matches_its_sources() {
    let library = copperweft_library::Library::open(example().join("library")).expect("it opens");
    let sources = example().join("library-src/footprints");
    let mut checked = 0;
    for entry in std::fs::read_dir(&sources).expect("the dimension tables") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a name")
            .to_owned();
        let text = std::fs::read_to_string(&path).expect("it reads");
        let sheet: copperweft_library::FootprintSheet =
            serde_json::from_str(&text).unwrap_or_else(|why| panic!("{name}: {why}"));
        let built = copperweft_library::build_footprint(&name, &sheet.spec).expect("it builds");
        let held = library
            .footprint(&name)
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        let places = |footprint: &copperweft_model::Footprint| -> Vec<(String, Point)> {
            footprint
                .pads
                .iter()
                .map(|pad| (pad.name.clone(), pad.at))
                .collect()
        };
        assert_eq!(places(&built), places(&held), "the pads of {name} are off");
        checked += 1;
    }
    assert_eq!(checked, 21, "the number of dimension tables changed");

    assert_eq!(library.parts().len(), 23);
    for part in library.parts() {
        // The parts are generic ones written for this fixture, so there is no one
        // datasheet to point at. Nothing else may be amiss: every pin has its pad
        let mismatches = library.verify(&part.mpn).expect("it can be checked");
        assert!(
            mismatches
                .iter()
                .all(|mismatch| *mismatch == copperweft_library::Mismatch::MissingDatasheet),
            "{}: {:?}",
            part.mpn,
            mismatches
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        );
        assert!(!part.evidence.is_empty(), "{} has no evidence", part.mpn);
    }
}

/// ★ The circuit applies with no ERC errors, is the size it is meant to be, and
/// has nothing of a radio in it.
#[test]
fn the_circuit_applies() {
    let project = scratch("circuit");
    let result = tool(&project, &["circuit", "apply", &file("circuit.json")]);
    assert_eq!(count(&result, "parts"), 75, "{result}");
    assert_eq!(count(&result, "nets"), 48, "{result}");
    assert_eq!(result["erc"]["errors"], serde_json::json!([]), "{result}");
    // The only pins left open are the controller's spare ports
    let open: Vec<&str> = result["erc"]["unconnected_pins"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(open.len(), 17, "{open:?}");
    assert!(open.iter().all(|pin| pin.starts_with("U3.")), "{open:?}");

    let app = App::open(Some(project), false);
    let names: BTreeSet<&str> = app
        .board
        .netlist
        .iter()
        .map(|(_, net)| net.name.as_str())
        .collect();
    // Five supply nets and the ground: what the extra layers are for
    for rail in ["GND", "VIN_RAW", "VIN_F", "+24V", "+5V", "+3V3", "+3V3A"] {
        assert!(names.contains(rail), "there is no {rail}");
    }
    assert!(
        app.board
            .netlist
            .iter()
            .all(|(_, net)| net.role != copperweft_model::NetRole::Rf),
        "the fixture has no radio"
    );
}

// ── The board before routing ────────────────────────────

/// What must hold of a logger built on `layers` layers before the router runs.
fn check_before_routing(layers: u8) {
    let project = built(&format!("built-{layers}"), layers);
    let check = tool(&project, &["board", "check"]);
    let placement = &check["placement"];
    for key in ["unplaced", "outside_board", "overlapping"] {
        assert_eq!(placement[key], serde_json::json!([]), "{key}: {placement}");
    }
    let kinds: BTreeSet<&str> = check["drc_error_list"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|error| error["rule"].as_str())
        .collect();
    assert_eq!(
        kinds,
        BTreeSet::from(["unconnected"]),
        "{layers} layers: there are violations before routing: {}",
        check["drc_error_list"]
    );

    // The number of layers is the project's: it is still there after reopening
    let app = App::open(Some(project), false);
    assert_eq!(app.board.stackup.copper_count(), layers);
    let bottom = app.board.stackup.bottom();
    // One zone per layer named in `zones`, each filled, each on a layer the board has
    let wanted: usize = zones(layers)
        .iter()
        .map(|(_, on)| on.split(',').count())
        .sum();
    assert_eq!(app.board.zones.len(), wanted, "{layers} layers");
    for zone in app.board.zones.values() {
        assert!(zone.filled.is_some(), "there is an unfilled zone");
        assert!(zone.layers.iter().all(|layer| *layer <= bottom));
    }
    // The through-hole terminals have copper on every layer: 2 + 8 + 3 + 4 + 5 holes
    let mut holes = 0;
    for reference in ["J1", "J2", "J3", "J4", "J6"] {
        let (_, terminal) = app
            .board
            .component_by_reference(reference)
            .expect(reference);
        let footprint = app
            .board
            .footprints
            .get(terminal.footprint)
            .expect("its footprint");
        for pad in &footprint.pads {
            assert_eq!(
                pad.copper_layers(&app.board.stackup, terminal.side).len(),
                usize::from(layers),
                "{reference}.{} is not on every layer",
                pad.name
            );
            holes += 1;
        }
    }
    assert_eq!(holes, 22);
    let read = fab_connectivity(&app.board, &ties(&app));
    assert!(
        read.missing.is_empty(),
        "{layers} layers: {:?}",
        read.missing
    );
    // Nothing is routed yet, so nets are open — but nothing may be shorted, on any layer
    assert!(read.shorts.is_empty(), "{layers} layers: {:?}", read.shorts);
    assert!(!read.opens.is_empty());
    // 22 holes on every layer, and each of the 221 surface-mount pads once
    assert_eq!(
        read.looked_at,
        22 * usize::from(layers) + 221,
        "{layers} layers"
    );
}

/// ★ Six layers: placed, poured on six layers, nothing shorted, ready to route.
#[test]
fn the_logger_is_ready_to_route_on_six_layers() {
    check_before_routing(6);
}

/// The same board on four and on two layers.
#[test]
fn the_logger_is_ready_to_route_on_four_and_two_layers() {
    check_before_routing(4);
    check_before_routing(2);
}

// ── Routing ─────────────────────────────────────────────

/// What a routed logger looks like, for the report a test prints.
struct Routed {
    project: PathBuf,
    unrouted: u64,
    drc_errors: u64,
    result: Value,
}

/// Builds and autoroutes the logger. With `CW_LOGGER_OUT` set to a directory, the
/// project is kept there as `logger-<layers>.cwft`, to open in the window.
fn routed(layers: u8) -> Routed {
    let project = built(&format!("routed-{layers}"), layers);
    let result = tool(&project, &["board", "route", "8"]);
    if let Ok(keep) = std::env::var("CW_LOGGER_OUT") {
        let to = Path::new(&keep).join(format!("logger-{layers}.cwft"));
        let _ = std::fs::remove_dir_all(&to);
        copy_tree(&project, &to);
        println!("kept {}", to.display());
    }
    println!(
        "{layers} layers: {} unrouted, {} DRC errors, {} tracks, {} vias, {} s",
        result["unrouted"],
        result["drc_errors"],
        result["tracks"],
        result["vias"],
        result["seconds"]
    );
    Routed {
        project,
        unrouted: count(&result, "unrouted"),
        drc_errors: count(&result, "drc_errors"),
        result,
    }
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a directory");
    for entry in std::fs::read_dir(from).expect("it lists") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("it copies");
        }
    }
}

/// The longest track of a net, and how many vias it has.
fn copper_of(app: &App, name: &str) -> (Nm, usize) {
    let net = app
        .board
        .netlist
        .iter()
        .find(|(_, net)| net.name == name)
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("there is no {name}"));
    let longest = app
        .board
        .tracks
        .values()
        .filter(|track| track.net == Some(net))
        .map(|track| {
            track
                .points
                .windows(2)
                .fold(Nm::ZERO, |sum, pair| sum + pair[0].distance(pair[1]))
        })
        .max()
        .unwrap_or(Nm::ZERO);
    let vias = app
        .board
        .vias
        .values()
        .filter(|via| via.net == Some(net))
        .count();
    (longest, vias)
}

/// ★ Six layers: the whole logger routes — 0 unrouted, 0 DRC errors — and the
/// fabrication files connect exactly what the netlist says, **with the 5 V rail
/// reaching its pins through its own plane on L4**.
#[test]
#[ignore = "heavy because it runs the router. Run by hand with --release (minutes)"]
fn the_logger_routes_on_six_layers() {
    let run = routed(6);
    assert_eq!(run.unrouted, 0, "{}", run.result["unrouted_pairs"]);
    assert_eq!(run.drc_errors, 0, "{}", run.result["drc_error_list"]);
    let app = App::open(Some(run.project), false);
    let read = check_routed_copper(&app, 6);
    assert!(read.opens.is_empty(), "{:?}", read.opens);

    // The planes carry their rails. The 5 V rail's pins are spread over the whole
    // board (regulator at the top, transceiver at the bottom left, a lamp at the top
    // right): joined by tracks, one of them would cross the board
    for rail in ["+5V", "+3V3"] {
        let (longest, vias) = copper_of(&app, rail);
        assert!(
            longest < mmv("12"),
            "{rail} is routed as a {longest} track instead of through its plane"
        );
        assert!(vias >= 3, "{rail} has only {vias} vias to its plane");
    }
}

/// ★ Four layers: the same circuit routes completely, with the 5 V rail as tracks.
#[test]
#[ignore = "heavy because it runs the router. Run by hand with --release (minutes)"]
fn the_logger_routes_on_four_layers() {
    let run = routed(4);
    assert_eq!(run.unrouted, 0, "{}", run.result["unrouted_pairs"]);
    assert_eq!(run.drc_errors, 0, "{}", run.result["drc_error_list"]);
    let app = App::open(Some(run.project), false);
    let read = check_routed_copper(&app, 4);
    assert!(read.opens.is_empty(), "{:?}", read.opens);
}

/// Two layers: every rail has to be routed as tracks, with no plane to drop to.
/// Finishing is not what is promised here. **What the router lays must be right**:
/// nothing shorted, nothing closer than the rules allow, and every connection it
/// reports as made is made in the fabrication files.
#[test]
#[ignore = "heavy because it runs the router. Run by hand with --release (minutes)"]
fn what_is_routed_on_two_layers_is_routed_correctly() {
    let run = routed(2);
    println!(
        "two layers: {} unrouted, {} DRC errors",
        run.unrouted, run.drc_errors
    );
    // The only errors allowed are connections not made yet
    let other: Vec<&Value> = run.result["drc_error_list"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(|error| error["rule"] != "unconnected")
        .collect();
    assert!(other.is_empty(), "{other:?}");
    let app = App::open(Some(run.project), false);
    let read = check_routed_copper(&app, 2);
    // The nets the fabrication files leave open are nets the router said it left open
    let unrouted: BTreeSet<String> = run.result["unrouted_pairs"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|pair| pair["net"].as_str().map(str::to_owned))
        .collect();
    for open in &read.opens {
        let net = open.split(':').next().unwrap_or_default();
        assert!(
            unrouted.contains(net),
            "{net} is open in the fabrication files but was reported as routed ({open})"
        );
    }
}
