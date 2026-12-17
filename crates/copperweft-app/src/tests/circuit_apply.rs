//! Applying a circuit: it becomes the components, the nets and the schematic.
//! Applying it again keeps a person's work, and changing it after the board
//! exists makes the board redo only what was changed.

use super::example::*;
use super::*;
use crate::design::Page;
use copperweft_geom::Point;
use serde_json::Value;
use std::path::Path;

/// ★ Applying the circuit produces the components, the nets and the schematic,
/// with no ERC errors.
#[test]
fn a_circuit_from_the_library_becomes_parts_nets_and_a_sheet() {
    let project = scratch("circuit");
    let result = tool(&project, &["circuit", "apply", &file("circuit.json")]);
    assert_eq!(count(&result, "parts"), 28, "{result}");
    assert_eq!(count(&result, "nets"), 24, "{result}");
    assert_eq!(result["erc"]["errors"], serde_json::json!([]), "{result}");

    let app = App::open(Some(project), false);
    assert_eq!(app.workflow.page, Page::Schematic);
    assert_eq!(app.board.components.len(), 28);
    assert_eq!(
        app.schematic.symbols.len(),
        28,
        "not everything was placed on the schematic"
    );
    // The components are tied to the library by part number
    let (_, soc) = app.board.component_by_reference("U1").expect("U1");
    assert_eq!(
        soc.sourcing.as_ref().and_then(|s| s.mpn.as_deref()),
        Some("NRF54L15-QFAA-R")
    );
    // The schematic drawing can be derived (no component whose symbol cannot be drawn)
    let mut app = app;
    assert!(app.drawing().missing.is_empty());
}

/// Applying again does not move a symbol a person moved.
#[test]
fn applying_the_circuit_again_keeps_what_a_person_moved() {
    let project = with_circuit("reapply");
    tool(&project, &["board", "population", "dnp", "U2"]);
    tool(
        &project,
        &["schematic", "move", "U2", "101.6", "50.8", "90"],
    );
    let moved = App::open(Some(project.clone()), false)
        .schematic
        .get("U2")
        .expect("U2")
        .clone();
    assert_eq!(moved.placed_by, copperweft_model::Placed::Human);

    tool(&project, &["circuit", "apply", &file("circuit.json")]);
    tool(&project, &["schematic", "layout"]);
    let after = App::open(Some(project), false);
    assert!(after.board.component_by_reference("U2").unwrap().1.dnp);
    assert_eq!(after.schematic.get("U2"), Some(&moved));
}

/// ★ With even one error, nothing in the circuit changes (no half-applied
/// circuit is left behind).
#[test]
fn one_wrong_pin_refuses_the_whole_circuit() {
    let project = scratch("refuse");
    let text = std::fs::read_to_string(example().join("circuit.json")).expect("it reads");
    let broken = project.with_file_name("broken.json");
    std::fs::write(&broken, text.replace("\"U2.8\"", "\"U2.80\"")).expect("it writes");
    let why = try_tool(
        &project,
        &["circuit", "apply", &broken.display().to_string()],
    )
    .expect_err("this must not pass");
    assert!(
        why.iter()
            .any(|line| line.contains("U2") && line.contains("80")),
        "{why:?}"
    );
    assert!(
        !project.exists(),
        "a project was created from a wrong circuit"
    );
}

/// An unknown part number is refused together with what to do about it (search
/// for it, or build it).
#[test]
fn a_part_missing_from_the_library_says_what_to_do() {
    let project = scratch("missing");
    let spec = project.with_file_name("one.json");
    std::fs::write(
        &spec,
        r#"{"parts":[{"ref":"U9","part":"NO-SUCH-PART"}],"nets":[]}"#,
    )
    .expect("it writes");
    let why = try_tool(&project, &["circuit", "apply", &spec.display().to_string()])
        .expect_err("this must not pass");
    assert!(why[0].contains("lib put-part"), "{why:?}");
}

/// Applies the circuit again, changed a little from its current form.
fn reapply(project: &Path, change: impl FnOnce(&mut crate::circuit::CircuitSpec)) -> Value {
    let mut spec = App::open(Some(project.to_path_buf()), false).circuit_spec();
    change(&mut spec);
    let path = project.with_extension("changed.json");
    std::fs::write(&path, serde_json::to_string(&spec).expect("it writes")).expect("it writes");
    tool(project, &["circuit", "apply", &path.display().to_string()])
}

/// ★ Changing the circuit after the board has been routed makes the board redo
/// only what was changed.
///
/// - An added component is lined up outside the board (placed at the origin, it
///   would overlap the components and tracks there and could not be seen)
/// - For a net that lost a pin, only the tracks the machine routed are discarded
///   (keeping them would leave a track still reaching a pin that is no longer
///   connected). A person's tracks stay
/// - The tracks of a net that only gained pins stay
#[test]
fn changing_the_circuit_after_the_board_exists_redoes_only_what_changed() {
    use copperweft_model::{Author, CopperLayer, Provenance, Track};
    // Lengths on the board, in whole millimetres
    let real = |millimetres: i64| copperweft_units::Nm::new(millimetres * 1_000_000);
    let project = with_board("follow");
    // Put one machine track on the net that will lose a pin (FLASH_CS) and one on
    // the net that only gains pins (VDD)
    let mut app = App::open(Some(project.clone()), false);
    let human_tracks = app.board.tracks.len();
    let machine = Provenance {
        author: Author::AutoRoute,
        ..Provenance::default()
    };
    for (name, y) in [("FLASH_CS", 11), ("VDD", 12)] {
        let (net, _) = app.board.netlist.find_by_name(name).expect(name);
        app.board.tracks.insert(
            Track::segment(
                Point::new(real(-12), real(y)),
                Point::new(real(-10), real(y)),
                copperweft_units::Nm::new(150_000),
                CopperLayer(3),
            )
            .with_net(net)
            .with_provenance(machine.clone()),
        );
    }
    app.extra_edits += 1;
    app.save();
    assert!(!app.is_modified(), "{}", app.status);

    let result = reapply(&project, |spec| {
        // Remove the flash-side pin from FLASH_CS
        let cs = spec
            .nets
            .iter_mut()
            .find(|net| net.name == "FLASH_CS")
            .expect("FLASH_CS");
        let dropped = cs
            .pins
            .iter()
            .position(|pin| pin.starts_with("U2."))
            .expect("a pin of U2");
        cs.pins.remove(dropped);
        // Add one decoupling capacitor (VDD and GND each gain a pin)
        let mut extra = spec
            .parts
            .iter()
            .find(|part| part.reference == "C14")
            .expect("C14")
            .clone();
        extra.reference = "C99".to_owned();
        spec.parts.push(extra);
        for (name, pin) in [("VDD", "C99.1"), ("GND", "C99.2")] {
            spec.nets
                .iter_mut()
                .find(|net| net.name == name)
                .expect(name)
                .pins
                .push(pin.to_owned());
        }
    });
    let board = &result["board"];
    assert_eq!(
        board["parked_outside"],
        serde_json::json!(["C99"]),
        "{result}"
    );
    assert_eq!(
        board["nets_to_route_again"],
        serde_json::json!(["FLASH_CS"]),
        "{result}"
    );
    assert_eq!(count(board, "dropped_machine_copper"), 1, "{result}");

    let after = App::open(Some(project.clone()), false);
    let nets_of_machine: Vec<&str> = after
        .board
        .tracks
        .values()
        .filter(|track| track.provenance.author == Author::AutoRoute)
        .filter_map(|track| after.board.netlist.get(track.net?))
        .map(|net| net.name.as_str())
        .collect();
    assert_eq!(
        nets_of_machine,
        vec!["VDD"],
        "the tracks of a net that only gained pins stay"
    );
    assert_eq!(
        after.board.tracks.len(),
        human_tracks + 1,
        "a person's tracks (the named connections, the antenna) disappeared"
    );
    // The added component is outside the board (30×30mm), to the right. The other
    // components have not moved
    let (_, parked) = after.board.component_by_reference("C99").expect("C99");
    assert!(parked.at.x > real(15), "{:?}", parked.at);
    let (_, kept) = after.board.component_by_reference("U1").expect("U1");
    let (_, was) = app.board.component_by_reference("U1").expect("U1");
    assert_eq!(kept.at, was.at);

    // It is counted as work left to do. Placing it makes it go away
    let status = tool(&project, &["status"]);
    assert_eq!(count(&status["board_left"], "to_place"), 1, "{status}");
    assert!(count(&status["board_left"], "to_route") >= 1, "{status}");
    let placing = project.with_extension("place.json");
    std::fs::write(
        &placing,
        r#"{"parts":[{"ref":"C99","x":"-12mm","y":"12mm","rotation":0}]}"#,
    )
    .expect("it writes");
    tool(
        &project,
        &["board", "place", &placing.display().to_string()],
    );
    let status = tool(&project, &["status"]);
    assert_eq!(count(&status["board_left"], "to_place"), 0, "{status}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ A machine track somebody locked (`board lock`) is kept when its net loses a
/// pin, as a person's track is. Only the unlocked one beside it is discarded.
#[test]
fn changing_the_circuit_keeps_locked_machine_copper() {
    use copperweft_model::{Author, CopperLayer, Provenance, Track};
    let real = |millimetres: i64| copperweft_units::Nm::new(millimetres * 1_000_000);
    let project = with_circuit("follow-locked");
    let mut app = App::open(Some(project.clone()), false);
    let (net, _) = app.board.netlist.find_by_name("FLASH_CS").expect("a net");
    let machine = Provenance::generated(Author::AutoRoute);
    for (y, provenance) in [(11, machine.clone().locked()), (12, machine)] {
        app.board.tracks.insert(
            Track::segment(
                Point::new(real(-12), real(y)),
                Point::new(real(-10), real(y)),
                copperweft_units::Nm::new(150_000),
                CopperLayer(3),
            )
            .with_net(net)
            .with_provenance(provenance),
        );
    }
    app.extra_edits += 1;
    app.save();
    assert!(!app.is_modified(), "{}", app.status);

    let result = reapply(&project, |spec| {
        let cs = spec
            .nets
            .iter_mut()
            .find(|net| net.name == "FLASH_CS")
            .expect("FLASH_CS");
        let dropped = cs
            .pins
            .iter()
            .position(|pin| pin.starts_with("U2."))
            .expect("a pin of U2");
        cs.pins.remove(dropped);
    });
    assert_eq!(
        count(&result["board"], "dropped_machine_copper"),
        1,
        "{result}"
    );
    let after = App::open(Some(project.clone()), false);
    let kept: Vec<&Track> = after.board.tracks.values().collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].provenance.locked, "the locked track went");
    let (net, _) = after.board.netlist.find_by_name("FLASH_CS").expect("a net");
    assert_eq!(kept[0].net, Some(net), "the locked track lost its net");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// If the board has not been started yet, added components are not lined up
/// outside (everything is a pile at the origin, and that itself is the mark of
/// "unplaced").
#[test]
fn before_the_board_is_started_every_part_counts_as_unplaced() {
    let project = with_circuit("not-started");
    let status = tool(&project, &["status"]);
    assert_eq!(
        count(&status["board_left"], "to_place"),
        count(&status, "parts"),
        "{status}"
    );
    let result = reapply(&project, |spec| {
        spec.parts.retain(|part| part.reference != "C14");
        for net in &mut spec.nets {
            net.pins.retain(|pin| !pin.starts_with("C14."));
        }
    });
    assert_eq!(
        result["board"]["parked_outside"],
        serde_json::json!([]),
        "{result}"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ A footprint the part library holds in another shape than the project's copy is
/// named when the project is opened and in the reply of `status`. The board keeps its
/// copy, and a footprint that is no longer in the library is not a difference.
#[test]
fn a_footprint_changed_in_the_part_library_is_named_on_open_and_in_status() {
    let project = with_circuit("library-drift");
    let dir = project.parent().expect("the parent").to_owned();
    // The library beside the project, where the window looks for it
    let library = dir.join("library");
    let pretty = library.join("footprints.pretty");
    std::fs::create_dir_all(&pretty).expect("a folder");
    std::fs::copy(
        example().join("library/parts.json"),
        library.join("parts.json"),
    )
    .expect("the index");
    for entry in std::fs::read_dir(example().join("library/footprints.pretty"))
        .expect("the footprints")
        .flatten()
    {
        std::fs::copy(entry.path(), pretty.join(entry.file_name())).expect("it copies");
    }
    let status = |library: &Path| {
        crate::cli::call(vec![
            "do".to_owned(),
            project.display().to_string(),
            "--library".to_owned(),
            library.display().to_string(),
            "status".to_owned(),
        ])
        .expect("status")
    };
    // As copied, nothing differs
    let app = App::open(Some(project.clone()), false);
    assert!(!app.status.contains("differ"), "{}", app.status);
    let none = serde_json::json!([]);
    assert_eq!(status(&library)["footprints_differ_from_library"], none);

    // The library's resistor is replaced by the shape of its capacitor, and the test
    // pad is taken out of the library
    std::fs::copy(
        pretty.join("C_0201_Murata.kicad_mod"),
        pretty.join("R_0201.kicad_mod"),
    )
    .expect("it copies");
    std::fs::remove_file(pretty.join("TestPad_1.27x2.54.kicad_mod")).expect("it is removed");
    let before = app.board.footprints.clone();
    let app = App::open(Some(project.clone()), false);
    assert!(!app.open_failed, "{}", app.status);
    assert!(
        app.status
            .ends_with("(1 footprints differ from the library): R_0201"),
        "{}",
        app.status
    );
    assert_eq!(app.board.footprints, before, "the copy was changed");
    let reply = status(&library);
    assert_eq!(
        reply["footprints_differ_from_library"],
        serde_json::json!(["R_0201"]),
        "{reply}"
    );
    // Against the library it was made from, and against none, nothing differs
    assert_eq!(
        status(&example().join("library"))["footprints_differ_from_library"],
        none
    );
    assert_eq!(
        status(&dir.join("absent"))["footprints_differ_from_library"],
        none
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn renamed_rail_reports_both_budget_problems() {
    let project = with_circuit("budget-rename");
    let mut app = App::open(Some(project.clone()), false);
    app.rules.loads.insert(
        "VDD".into(),
        serde_json::from_value(serde_json::json!({"milliamps":1200,"rise_c":10})).unwrap(),
    );
    app.extra_edits += 1;
    app.save();
    let result = reapply(&project, |spec| {
        let rail = spec.nets.iter_mut().find(|n| n.name == "VDD").unwrap();
        rail.name = "VDD_3V3".into();
        rail.role = Some(copperweft_model::NetRole::Power);
    });
    let rows = result["power"].as_array().unwrap();
    for (net, issue) in [("VDD", "unknown_net"), ("VDD_3V3", "missing_load")] {
        assert!(rows.iter().any(|r| r["net"] == net && r["issue"] == issue));
    }
}
