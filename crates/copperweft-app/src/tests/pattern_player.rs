//! The pattern player (`examples/pattern-player`): the board that needs six layers.
//!
//! A circuit of this project's own, with no radio in it: a module for a test rack
//! that plays a stored pattern out of 32 digital outputs. A 100-pin controller with
//! an external memory bus, a static memory and a flash memory that share all of its
//! 19 address and 16 data lines, four eight-bit output latches on the same data bus,
//! 32 series resistors and two 2 x 20 pod connectors: 82 parts and 130 nets.
//!
//! # What it is for
//!
//! **Checking that the router uses the inner layers of a board for signals, on a
//! board that cannot do without them.** The memory bus leaves the controller where
//! its ports are — low address lines on the left, low data byte at the bottom, the
//! rest on the right — and has to reach a memory above it, a memory below it and the
//! latches on both sides. Every one of those 35 lines goes round the controller, and
//! they cross each other on the way.
//!
//! | layers | signal layers | planes | the result |
//! |---|---|---|---|
//! | 6 | L1, L3, L4, L6 | L2 GND, L5 +3V3 | routes completely |
//! | 4 | L1, L4 | L2 GND, L3 +3V3 | does not: nets are left unrouted |
//!
//! The loop logger (`super::loop_logger`) routes on two layers; its six-layer build
//! checks the planes and the through-hole pads, and never puts a signal on an inner
//! layer. This board is the one that does.
//!
//! # Running the heavy tests
//!
//! Routing this board takes four minutes on six layers and a quarter of an hour on
//! four in a release build, so the tests that route are ignored by default:
//!
//! ```sh
//! CW_ROUTE_PROGRESS=1 cargo test -p copperweft-app --release pattern_player -- --ignored --nocapture
//! # keeping the project to open in the window:
//! CW_PLAYER_OUT=~/programs/others/copperweft-check \
//!   cargo test -p copperweft-app --release pattern_player::the_player_routes_on_six_layers \
//!   -- --ignored --nocapture
//! cargo run --release -p copperweft-app -- ~/programs/others/copperweft-check/player-6.cwft
//! ```

use super::fab_check::{check_routed_copper, fab_connectivity, ties};
use super::*;
use copperweft_geom::Point;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pattern-player")
}

fn file(name: &str) -> String {
    example().join(name).display().to_string()
}

/// A working place (a project) for each test. What the previous run left is removed.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("copperweft-player-{name}"));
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
/// **The inner layers not named here are the signal layers.**
fn zones(layers: u8) -> &'static [(&'static str, &'static str)] {
    match layers {
        6 => &[("GND", "2"), ("+3V3", "5"), ("GND", "1,6")],
        4 => &[("GND", "2"), ("+3V3", "3"), ("GND", "1,4")],
        other => panic!("the player is built on 6 or 4 layers, not {other}"),
    }
}

/// The layers left for signals in each build, counted from 0.
fn signal_layers(layers: u8) -> Vec<CopperLayer> {
    match layers {
        6 => vec![
            CopperLayer(0),
            CopperLayer(2),
            CopperLayer(3),
            CopperLayer(5),
        ],
        _ => vec![CopperLayer(0), CopperLayer(layers - 1)],
    }
}

/// Builds the player up to just before routing, **in the same order as `build.sh`**:
/// circuit → outline → layers → rules → placement → zones.
fn built(name: &str, layers: u8) -> PathBuf {
    let project = scratch(name);
    tool(&project, &["circuit", "apply", &file("circuit.json")]);
    tool(&project, &["page", "go", "layout"]);
    tool(&project, &["board", "outline", "71", "58"]);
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
    assert_eq!(checked, 14, "the number of dimension tables changed");

    assert_eq!(library.parts().len(), 14);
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

/// ★ The circuit applies with no ERC errors and is the size it is meant to be: a
/// memory bus of 35 lines shared by the controller and both memories, with the data
/// lines going on to the latches.
#[test]
fn the_circuit_applies() {
    let project = scratch("circuit");
    let result = tool(&project, &["circuit", "apply", &file("circuit.json")]);
    assert_eq!(count(&result, "parts"), 82, "{result}");
    assert_eq!(count(&result, "nets"), 130, "{result}");
    assert_eq!(result["erc"]["errors"], serde_json::json!([]), "{result}");
    // The pins left open are spare ports of the controller, the unused pins of the pod
    // connectors and the memories' pins that have no function
    let open: Vec<&str> = result["erc"]["unconnected_pins"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        open.iter().all(|pin| {
            pin.starts_with("U1.")
                || pin.starts_with("J2.")
                || pin.starts_with("U2.")
                || pin.starts_with("U3.")
        }),
        "{open:?}"
    );

    let app = App::open(Some(project), false);
    let pins: BTreeMap<&str, usize> = app
        .board
        .netlist
        .iter()
        .map(|(_, net)| (net.name.as_str(), net.pins.len()))
        .collect();
    // Address: the controller and both memories (A18 reaches the flash memory only)
    for bit in 0..18 {
        assert_eq!(pins.get(format!("A{bit}").as_str()), Some(&3), "A{bit}");
    }
    assert_eq!(pins.get("A18"), Some(&2));
    // Data: the controller, both memories and the two latches of that byte
    for bit in 0..16 {
        assert_eq!(pins.get(format!("D{bit}").as_str()), Some(&5), "D{bit}");
    }
    // 32 outputs, each through its resistor to its pin
    for output in 0..32 {
        assert_eq!(pins.get(format!("Q{output}").as_str()), Some(&2));
        assert_eq!(pins.get(format!("OUT{output}").as_str()), Some(&2));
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

/// What must hold of a player built on `layers` layers before the router runs.
fn check_before_routing(layers: u8) {
    let project = built(&format!("built-{layers}"), layers);
    let check = tool(&project, &["board", "check"]);
    let placement = &check["placement"];
    for key in ["unplaced", "outside_board", "overlapping"] {
        assert_eq!(placement[key], serde_json::json!([]), "{key}: {placement}");
    }
    assert_eq!(count(&check, "unrouted"), 272, "{layers} layers");

    let mut app = App::open(Some(project), false);
    assert_eq!(app.board.stackup.copper_count(), layers);
    // Every violation before routing is a connection not made yet. All of them are
    // looked at, not only the first forty the command lists
    app.drc.on = true;
    app.invalidate_drc();
    app.refresh_drc();
    let other: Vec<&String> = app
        .drc
        .marks
        .iter()
        .map(|(_, message)| message)
        .filter(|message| !message.contains("is not connected"))
        .collect();
    assert!(other.is_empty(), "{layers} layers: {other:?}");

    // **The layers with nothing poured on them are where the signals go**
    let poured: BTreeSet<CopperLayer> = app
        .board
        .zones
        .values()
        .flat_map(|zone| zone.layers.iter().copied())
        .collect();
    let bottom = app.board.stackup.bottom();
    let free: Vec<CopperLayer> = app
        .board
        .stackup
        .copper_layers()
        .filter(|layer| *layer == CopperLayer(0) || *layer == bottom || !poured.contains(layer))
        .collect();
    assert_eq!(free, signal_layers(layers), "{layers} layers");

    // The through-hole connectors have copper on every layer: 40 + 40 + 2 + 5 + 4 holes
    let mut holes = 0;
    for reference in ["J1", "J2", "J3", "J4", "J5"] {
        let (_, connector) = app
            .board
            .component_by_reference(reference)
            .expect(reference);
        let footprint = app
            .board
            .footprints
            .get(connector.footprint)
            .expect("its footprint");
        for pad in &footprint.pads {
            assert_eq!(
                pad.copper_layers(&app.board.stackup, connector.side).len(),
                usize::from(layers),
                "{reference}.{} is not on every layer",
                pad.name
            );
            holes += 1;
        }
    }
    assert_eq!(holes, 91);
    let read = fab_connectivity(&app.board, &ties(&app));
    assert!(
        read.missing.is_empty(),
        "{layers} layers: {:?}",
        read.missing
    );
    // Nothing is routed yet, so nets are open — but nothing may be shorted, on any layer
    assert!(read.shorts.is_empty(), "{layers} layers: {:?}", read.shorts);
    // 91 holes on every layer, and each of the 416 surface-mount pads once
    assert_eq!(
        read.looked_at,
        91 * usize::from(layers) + 416,
        "{layers} layers"
    );
}

/// ★ Six layers: placed, planes on L2 and L5, **L3 and L4 left for signals**,
/// nothing shorted, ready to route.
#[test]
fn the_player_is_ready_to_route_on_six_layers() {
    check_before_routing(6);
}

/// The same board on four layers: the two inner layers are both planes.
#[test]
fn the_player_is_ready_to_route_on_four_layers() {
    check_before_routing(4);
}

// ── Routing ─────────────────────────────────────────────

struct Routed {
    project: PathBuf,
    unrouted: u64,
    drc_errors: u64,
    result: Value,
}

/// Builds and autoroutes the player. With `CW_PLAYER_OUT` set to a directory, the
/// project is kept there as `player-<layers>.cwft`, to open in the window.
fn routed(layers: u8) -> Routed {
    let project = built(&format!("routed-{layers}"), layers);
    let result = tool(&project, &["board", "route", "8"]);
    if let Ok(keep) = std::env::var("CW_PLAYER_OUT") {
        let to = Path::new(&keep).join(format!("player-{layers}.cwft"));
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

/// How many of the router's tracks are on each layer.
fn tracks_by_layer(app: &App) -> BTreeMap<CopperLayer, usize> {
    let mut tracks = BTreeMap::new();
    for track in app.board.tracks.values() {
        *tracks.entry(track.layer).or_default() += 1;
    }
    tracks
}

/// ★ Six layers: the whole player routes — 0 unrouted, 0 DRC errors — **with signals
/// on both inner signal layers and none on the planes**, and the fabrication files
/// connect exactly what the netlist says.
#[test]
#[ignore = "heavy because it runs the router. Run by hand with --release (four minutes)"]
fn the_player_routes_on_six_layers() {
    let run = routed(6);
    assert_eq!(run.unrouted, 0, "{}", run.result["unrouted_pairs"]);
    assert_eq!(run.drc_errors, 0, "{}", run.result["drc_error_list"]);
    let app = App::open(Some(run.project), false);
    // No track on a plane, every via through the whole board, nothing shorted
    let read = check_routed_copper(&app, 6);
    assert!(read.opens.is_empty(), "{:?}", read.opens);

    let tracks = tracks_by_layer(&app);
    println!("six layers, tracks by layer: {tracks:?}");
    // **The inner signal layers are used, and not for a token track or two.** That is
    // what this board is for: on four layers the same nets do not all fit
    for inner in [CopperLayer(2), CopperLayer(3)] {
        let on = tracks.get(&inner).copied().unwrap_or(0);
        assert!(on >= 20, "only {on} tracks on L{}: {tracks:?}", inner.0 + 1);
    }
    for plane in [CopperLayer(1), CopperLayer(4)] {
        assert_eq!(tracks.get(&plane), None, "a track on a plane: {tracks:?}");
    }
}

/// ★ Four layers: **the same board does not route.** With both inner layers taken by
/// the planes there are two signal layers, and they do not hold the memory bus. What
/// the router does lay must still be right: nothing shorted, nothing closer than the
/// rules allow, and every connection it reports as made is made in the fabrication
/// files.
///
/// If this test fails because the board *did* route, the router has got better at
/// two-layer routing than this fixture is hard: the fixture needs to be made harder
/// (see the README of the example), not the test loosened.
#[test]
#[ignore = "heavy because it runs the router. Run by hand with --release (a quarter of an hour)"]
fn the_player_does_not_fit_on_four_layers() {
    let run = routed(4);
    assert!(
        run.unrouted > 0,
        "the board routed completely on four layers: it no longer needs six"
    );
    // The only errors allowed are connections not made
    let other: Vec<&Value> = run.result["drc_error_list"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(|error| error["rule"] != "unconnected")
        .collect();
    assert!(other.is_empty(), "{other:?}");
    let app = App::open(Some(run.project), false);
    let read = check_routed_copper(&app, 4);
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
