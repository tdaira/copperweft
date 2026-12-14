//! The A64 handset (`examples/a64-handset`): a board the size of a phone's.
//!
//! An application processor in a 396-ball array at 0.65mm, two DDR3L memories, an
//! eMMC at 0.5mm, a 68-pin regulator at 0.4mm and an LTE module: 183 parts and 245
//! nets (1151 pins) on eight layers. The pin tables of the five large parts are
//! taken from their datasheets (`pins/`); the circuit around them is this
//! project's own and nobody has built it.
//!
//! # What it is for
//!
//! **Finding out what a board of this size asks of the program.** The other
//! examples route completely and are tested for that. This one does not yet
//! (`README.md` says what is left and why), and what is tested here is what holds
//! today: the library, the circuit, the board before routing — and, by hand, that
//! routing it does not get worse.
//!
//! ```sh
//! CW_ROUTE_PROGRESS=1 cargo test -p copperweft-app --release a64_handset -- --ignored --nocapture
//! ```

use super::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/a64-handset")
}

fn file(name: &str) -> String {
    example().join(name).display().to_string()
}

/// A working place (a project) for each test. What the previous run left is removed.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("copperweft-handset-{name}"));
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

/// The board as `build.sh` makes it, up to the planes: everything but the routing.
fn built(name: &str) -> PathBuf {
    let project = scratch(name);
    tool(&project, &["circuit", "apply", &file("circuit.json")]);
    tool(&project, &["page", "go", "layout"]);
    tool(&project, &["board", "outline", "86", "124"]);
    tool(&project, &["board", "layers", "8"]);
    tool(&project, &["board", "rules", &file("rules.json")]);
    tool(&project, &["board", "place", &file("placement.json")]);
    let mut zones: Vec<PathBuf> = std::fs::read_dir(example().join("zones"))
        .expect("the zones")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    zones.sort();
    for zone in zones {
        tool(
            &project,
            &["board", "zone", "add", &zone.display().to_string()],
        );
    }
    project
}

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
        assert_eq!(built.pads.len(), held.pads.len(), "the pads of {name}");
        for (ours, theirs) in built.pads.iter().zip(&held.pads) {
            assert_eq!((&ours.name, ours.at), (&theirs.name, theirs.at), "{name}");
        }
        checked += 1;
    }
    assert_eq!(checked, 24, "the number of dimension tables changed");

    assert_eq!(library.parts().len(), 28);
    for part in library.parts() {
        // The generic parts have no one datasheet to point at. Nothing else may be
        // amiss: every pin has its pad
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
    // The five parts whose pins come from a datasheet say which
    for mpn in ["A64", "W634GU6NB", "EMMC16G-MW28", "AXP803", "EG25-G"] {
        let part = library
            .parts()
            .iter()
            .find(|part| part.mpn == mpn)
            .unwrap_or_else(|| panic!("{mpn} is not in the library"));
        assert!(part.datasheet.is_some(), "{mpn} names no datasheet");
    }
    // The processor's array: 396 balls on a lattice of 23 × 23 at 0.65mm
    let array = library.footprint("FBGA396_15x15_P0.65").expect("the array");
    assert_eq!(array.pads.len(), 396);
}

/// ★ The circuit applies with no ERC errors and is the size it is meant to be.
#[test]
fn the_circuit_applies() {
    let project = scratch("circuit");
    let result = tool(&project, &["circuit", "apply", &file("circuit.json")]);
    assert_eq!(count(&result, "parts"), 183, "{result}");
    assert_eq!(count(&result, "nets"), 245, "{result}");
    assert_eq!(result["erc"]["errors"], serde_json::json!([]), "{result}");

    let app = App::open(Some(project), false);
    let pins: BTreeMap<&str, usize> = app
        .board
        .netlist
        .iter()
        .map(|(_, net)| (net.name.as_str(), net.pins.len()))
        .collect();
    // 32 data lines, each from the processor to one memory
    for bit in 0..32 {
        assert_eq!(
            pins.get(format!("DDR_DQ{bit}").as_str()),
            Some(&2),
            "DQ{bit}"
        );
    }
    // 15 address lines, each to both memories
    for bit in 0..15 {
        assert_eq!(pins.get(format!("DDR_A{bit}").as_str()), Some(&3), "A{bit}");
    }
    // The clock pair: the processor, both memories and the resistor across it
    assert_eq!(pins.get("DDR_CK_P"), Some(&4));
    assert_eq!(pins.get("DDR_CK_N"), Some(&4));
    // The ground and the supplies with a plane are the large nets
    assert!(pins["GND"] > 300, "{}", pins["GND"]);
    assert!(pins["VCC_DRAM"] > 60, "{}", pins["VCC_DRAM"]);
    let total: usize = pins.values().sum();
    assert_eq!(total, 1151, "the number of connected pins changed");
}

/// ★ Before routing: every part is on the board and none overlaps another, the
/// board has two plane layers and six for signals, and nothing but the open
/// connections is wrong with it.
#[test]
fn the_board_is_ready_to_route() {
    let project = built("ready");
    let app = App::open(Some(project.clone()), false);
    assert_eq!(app.board.stackup.copper_count(), 8);
    let planes: std::collections::BTreeSet<u8> = app
        .board
        .zones
        .values()
        .flat_map(|zone| zone.layers.iter().map(|layer| layer.0 + 1))
        .collect();
    assert_eq!(planes.into_iter().collect::<Vec<_>>(), [2, 5]);

    let check = tool(&project, &["board", "check"]);
    let placement = &check["placement"];
    assert_eq!(placement["unplaced"], serde_json::json!([]), "{placement}");
    assert_eq!(
        placement["overlapping"],
        serde_json::json!([]),
        "{placement}"
    );
    assert_eq!(
        placement["outside_board"],
        serde_json::json!([]),
        "{placement}"
    );
    let by_rule = check["drc_errors_by_rule"].as_object().expect("a table");
    assert!(
        by_rule.keys().all(|rule| rule == "unconnected"),
        "the board has errors before it is routed: {by_rule:?}"
    );
}

/// The board is routed as `build.sh` routes it. **It does not route completely**
/// (README.md, "What is left"): the test holds the line at what it does today.
#[test]
#[ignore = "heavy because it runs the router. Run by hand with --release (half an hour)"]
fn routing_the_handset_leaves_no_more_than_it_did() {
    let project = built("route");
    let result = tool(&project, &["board", "route", "2"]);
    let open = count(&result, "unrouted");
    assert!(
        open <= UNROUTED_AT_MOST,
        "{open} connections are open: {}",
        result["unrouted_pairs"]
    );
    // Nothing the router laid is closer to other copper than the rules allow
    let check = tool(&project, &["board", "check", "--all"]);
    let by_rule = check["drc_errors_by_rule"].as_object().expect("a table");
    assert!(
        by_rule.keys().all(|rule| rule == "unconnected"),
        "{by_rule:?}"
    );
    if let Some(keep) = std::env::var_os("CW_HANDSET_OUT") {
        let to = PathBuf::from(keep).join("handset.cwft");
        let _ = std::fs::remove_dir_all(&to);
        copy_tree(&project, &to);
        eprintln!("kept at {}", to.display());
    }
}

/// How many of the 931 connections `board route 2` may leave open.
const UNROUTED_AT_MOST: u64 = 6;

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a place to copy to");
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
