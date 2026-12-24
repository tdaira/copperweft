//! Importing parts from KiCad symbol and footprint files, in the window and with
//! the tool.

use super::example::*;
use super::*;
use crate::sheet_edit::pins_by_net;
use copperweft_model::PinRef;

/// A small KiCad symbol library that includes a derived symbol (`extends`).
const KICAD_SYMBOLS: &str = r#"(kicad_symbol_lib (version 20241209) (generator "test")
  (symbol "BASE" (in_bom yes) (on_board yes)
    (property "Reference" "R" (at 0 0 0))
    (property "Value" "BASE" (at 0 0 0))
    (property "Footprint" "Resistor_SMD:R_0201_0603Metric" (at 0 0 0))
    (property "Datasheet" "https://example.com/base.pdf" (at 0 0 0))
    (symbol "BASE_0_1" (rectangle (start -1.016 2.54) (end 1.016 -2.54)))
    (symbol "BASE_1_1"
      (pin passive line (at 0 3.81 270) (length 1.27) (name "A") (number "1"))
      (pin passive line (at 0 -3.81 90) (length 1.27) (name "B") (number "2"))))
  (symbol "CHILD" (extends "BASE")
    (property "Reference" "R" (at 0 0 0))
    (property "Value" "CHILD" (at 0 0 0))
    (property "Footprint" "Resistor_SMD:R_0201_0603Metric" (at 0 0 0))))"#;

/// ★ Drop KiCad symbol and footprint files on the window, choose a symbol and
/// press "Import into the library": it becomes a part and can be added to the
/// schematic straight away.
#[test]
fn a_kicad_part_is_imported_in_the_window_and_added_on_the_sheet() {
    let project = with_circuit("kicad-import");
    let dir = project.parent().expect("the parent").to_owned();
    let symbols = dir.join("Vendor.kicad_sym");
    std::fs::write(&symbols, KICAD_SYMBOLS).expect("it writes");
    let footprint = example().join("library/footprints.pretty/R_0201.kicad_mod");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);

    // Dropping opens the "Components" tab and lists the symbols in the file
    app.offer_files(&[symbols.clone(), footprint.clone()]);
    assert_eq!(app.tab, crate::inspector::Tab::Parts, "{}", app.status);
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    for needle in [
        "Import a KiCad part",
        "BASE",
        "CHILD",
        "Import into the library",
    ] {
        assert!(texts.contains(needle), "{needle} is not shown: {texts}");
    }
    assert_eq!(
        app.sheet.kicad.footprint_source,
        footprint.display().to_string()
    );

    assert!(window.click_text(&mut app, "CHILD"));
    assert_eq!(app.sheet.kicad.pick.as_deref(), Some("CHILD"));
    assert_eq!(
        app.sheet.kicad.mpn, "CHILD",
        "the initial part number was not filled in"
    );
    app.sheet.kicad.mpn = "VENDOR-123".to_owned();
    assert!(window.click_text(&mut app, "Import into the library"));
    assert!(app.status.contains("Imported"), "{}", app.status);
    assert!(
        app.sheet.kicad.report.is_empty(),
        "{:?}",
        app.sheet.kicad.report
    );

    // It is in the library beside the project, together with where it came from
    let library = app.open_library().expect("the library");
    let part = library.find("VENDOR-123").expect("the part").clone();
    assert_eq!(
        (part.symbol.as_str(), part.footprint.as_str()),
        ("CHILD", "R_0201")
    );
    assert!(
        matches!(&part.origin, copperweft_library::Origin::Imported { source }
            if source.contains("Vendor.kicad_sym") && source.contains("R_0201.kicad_mod")),
        "{:?}",
        part.origin
    );
    // The derived symbol brought its parent's pins and datasheet along
    assert_eq!(library.symbol("CHILD").expect("the symbol").pins.len(), 2);
    assert_eq!(
        part.datasheet.as_deref(),
        Some("https://example.com/base.pdf")
    );
    assert_eq!(
        library.symbol_names().expect("the names"),
        ["CHILD"],
        "symbols that are not used went in as well"
    );

    // The imported part is selected in the list and can be added to the
    // schematic straight away
    assert_eq!(app.sheet.shelf_pick.as_deref(), Some("VENDOR-123"));
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Add to the schematic"));
    let added = app
        .sheet
        .selected
        .first()
        .unwrap_or_else(|| panic!("{}", app.status))
        .clone();
    assert!(added.starts_with('R'), "{added}");
    let loose: Vec<PinRef> = free_pins(&app)
        .into_iter()
        .filter(|pin| pin.reference == added)
        .collect();
    assert_eq!(loose.len(), 2);
    let ground = pin(pins_by_net(&app)["GND"].iter().next().expect("GND"));
    app.connect_pins_on_sheet(&loose[0], &ground);
    assert_eq!(net_name(&app, &loose[0]), Some("GND".to_owned()));
    window.settle(&mut app);
    assert!(window.broken_shapes().is_empty());
    if std::env::var_os("CW_SHOT").is_some() {
        println!("{}", window.save("kicad-import").display());
    }

    app.save();
    let reopened = App::open(Some(project.clone()), false);
    assert!(reopened.board.component_by_reference(&added).is_some());
    assert!(reopened.schematic.get(&added).is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// ★ When an import cannot be done, it says what is missing and adds nothing to
/// the library.
#[test]
fn a_kicad_import_that_cannot_finish_says_why() {
    let project = with_circuit("kicad-refuse");
    let dir = project.parent().expect("the parent").to_owned();
    let symbols = dir.join("Vendor.kicad_sym");
    std::fs::write(&symbols, KICAD_SYMBOLS).expect("it writes");
    let mut app = App::open(Some(project.clone()), false);

    // Before reading
    assert!(app.kicad_import().is_none());
    assert!(
        app.status.contains("First read the symbol file"),
        "{}",
        app.status
    );
    // Something that is not a symbol file
    app.sheet.kicad.symbol_source = example()
        .join("library/footprints.pretty/R_0201.kicad_mod")
        .display()
        .to_string();
    app.kicad_read_symbols();
    assert!(app.status.contains(".kicad_sym"), "{}", app.status);
    assert!(app.sheet.kicad.offered.is_empty());

    app.offer_files(std::slice::from_ref(&symbols));
    app.kicad_pick("CHILD");
    // The footprint's location is wrong / not https
    for (source, needle) in [
        ("/nonexistent/X.kicad_mod", "does not exist"),
        ("http://example.com/X.kicad_mod", "https://"),
        ("https://example.com/install.sh", ".kicad_mod"),
    ] {
        app.sheet.kicad.footprint_source = source.to_owned();
        assert!(app.kicad_import().is_none(), "{source}");
        assert!(app.status.contains(needle), "{source}: {}", app.status);
    }
    let library = app.open_library().expect("the library");
    assert!(library.parts().is_empty());
    assert!(
        library.symbol_names().expect("the names").is_empty(),
        "something went in half-way"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// ★ The tool (the AI) uses the same entrance: `lib import-symbols <location> [name…]`.
#[test]
fn the_tool_imports_only_the_named_kicad_symbols() {
    let project = scratch("kicad-tool");
    let dir = project.parent().expect("the parent").to_owned();
    let symbols = dir.join("Vendor.kicad_sym");
    std::fs::write(&symbols, KICAD_SYMBOLS).expect("it writes");
    let library = dir.join("library").display().to_string();
    let lib = |words: &[&str]| {
        let mut args = vec!["lib".to_owned(), "--library".to_owned(), library.clone()];
        args.extend(words.iter().map(|word| (*word).to_owned()));
        crate::cli::call(args)
    };
    let symbols = symbols.display().to_string();
    let answer = lib(&["import-symbols", &symbols, "CHILD"]).expect("could not import");
    assert_eq!(answer["symbols"], serde_json::json!(["CHILD"]));
    assert_eq!(
        answer["footprint_named_by"]["CHILD"],
        "Resistor_SMD:R_0201_0603Metric"
    );
    let why = lib(&["import-symbols", &symbols, "ABSENT"])
        .expect_err("a name that does not exist passed");
    assert!(why.join(" ").contains("ABSENT"), "{why:?}");
    let why = lib(&["import-footprint", "http://example.com/X.kicad_mod"])
        .expect_err("something that is not https passed");
    assert!(why.join(" ").contains("https://"), "{why:?}");

    // ★ The reply lists what the file has and the model cannot hold; it is empty when
    // everything was read
    let plain = dir.join("PLAIN.kicad_mod");
    std::fs::write(
        &plain,
        r#"(footprint "PLAIN" (layer "F.Cu")
  (pad "1" smd rect (at -1 0) (size 0.5 0.5) (layers "F.Cu"))
  (pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu")))"#,
    )
    .expect("it writes");
    let answer = lib(&["import-footprint", &plain.display().to_string()]).expect("imports");
    assert_eq!(answer["footprint"], "PLAIN");
    assert_eq!(answer["not_read"], serde_json::json!([]), "{answer}");
    let slotted = dir.join("SLOTTED.kicad_mod");
    std::fs::write(
        &slotted,
        r#"(footprint "SLOTTED" (layer "F.Cu")
  (pad "1" smd rect (at -1 0) (size 0.5 0.5) (layers "F.Cu"))
  (pad "2" thru_hole oval (at 3 0) (size 2 1) (drill oval 1.6 0) (layers "*.Cu")))"#,
    )
    .expect("it writes");
    let answer = lib(&["import-footprint", &slotted.display().to_string()]).expect("imports");
    assert_eq!(answer["footprint"], "SLOTTED");
    let not_read = answer["not_read"].as_array().expect("a list");
    assert_eq!(not_read.len(), 1, "{answer}");
    let item = not_read[0].as_str().expect("text");
    assert!(item.contains("slot drill") && item.contains('2'), "{item}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Imports from the real official KiCad library by operating the window (it uses
/// the network, so it is not normally run).
///
/// `cargo test -p copperweft-app official_kicad -- --ignored --nocapture`
#[test]
#[ignore = "uses the network. For checking that the official KiCad library has not moved"]
fn official_kicad_parts_are_imported_over_the_network() {
    let project = with_circuit("kicad-official");
    let dir = project.parent().expect("the parent").to_owned();
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    app.tab = crate::inspector::Tab::Parts;
    window.settle(&mut app);

    // A derived symbol (its parent W25Q32JVSS is in the file beside it)
    app.sheet.kicad.symbol_source =
        "https://gitlab.com/kicad/libraries/kicad-symbols/-/blob/master/\
                                     Memory_Flash.kicad_symdir/W25Q128JVS.kicad_sym"
            .to_owned();
    assert!(window.click_text(&mut app, "Read"));
    assert_eq!(
        app.sheet.kicad.pick.as_deref(),
        Some("W25Q128JVS"),
        "{}",
        app.status
    );
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Use the official KiCad one the symbol points to"));
    assert!(
        app.sheet.kicad.footprint_source.ends_with(".kicad_mod"),
        "{}",
        app.sheet.kicad.footprint_source
    );
    app.sheet.kicad.mpn = "W25Q128JVSIQ".to_owned();
    assert!(window.click_text(&mut app, "Import into the library"));
    println!("{}\n{:?}", app.status, app.sheet.kicad.report);
    let library = app.open_library().expect("the library");
    assert_eq!(
        library.symbol("W25Q128JVS").expect("the symbol").pins.len(),
        8
    );
    assert!(
        !app.sheet.kicad.report.iter().any(
            |line| line.contains("has no matching pad") || line.contains("has no matching pin")
        ),
        "the pins and the pads disagree: {:?}",
        app.sheet.kicad.report
    );
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Add to the schematic"));
    let added = app
        .sheet
        .selected
        .first()
        .expect("the added component")
        .clone();
    assert_eq!(
        free_pins(&app)
            .iter()
            .filter(|pin| pin.reference == added)
            .count(),
        8
    );
    window.settle(&mut app);
    assert!(window.broken_shapes().is_empty());
    println!("{}", window.save("kicad-official").display());
    let _ = std::fs::remove_dir_all(dir);
}

const PCB: &str = r#"(kicad_pcb (version 20241229)
 (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
 (gr_line (start 0 0) (end 0 20) (layer "Edge.Cuts"))
 (gr_line (start 20 0) (end 20 20) (layer "Edge.Cuts"))
 (gr_line (start 20 0) (end 0 0) (layer "Edge.Cuts"))
 (gr_line (start 20 20) (end 0 20) (layer "Edge.Cuts"))
 (net 0 "") (net 42 "SIG")
 (footprint "../bad" (layer "B.Cu") (at 10 10 90)
  (property "Reference" "U1") (property "Value" "IC")
  (pad "1" smd rect (at 2 3 135) (size 1 2) (layers "B.Cu") (net 42 "SIG"))
  (pad "1" smd rect (at 2 5 135) (size 1 2) (layers "B.Cu") (net 42 "SIG"))
  (pad "2" smd circle (at 0 0) (size 1 1) (layers "B.Cu")))
 (segment (start 13 8) (end 16 8) (width 0.2) (layer "B.Cu") (net 42) (locked yes))
 (via (at 16 8) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 42))
 (zone (net 42) (layer "F.Cu") (connect_pads yes (clearance 0.2)) (min_thickness 0.1)
  (polygon (pts (xy 1 1) (xy 5 1) (xy 5 5) (xy 1 5))))
)"#;

// Saved with KiCad 10.0.5 from the small board and sheet used in this module.
#[test]
fn kicad_10_saved_board_and_sheet() {
    use copperweft_io_kicad::{read_board, read_linked_sheet};
    use copperweft_model::CopperLayer;
    let pcb = include_str!("fixtures/kicad10/demo.kicad_pcb");
    let sch = include_str!("fixtures/kicad10/demo.kicad_sch");
    let board = read_board(pcb).unwrap();
    let (sig, _) = board.netlist.find_by_name("SIG").unwrap();
    assert_eq!(board.vias.len(), 2);
    assert!(
        board
            .vias
            .values()
            .any(|v| (v.from, v.to, v.net) == (CopperLayer(1), CopperLayer(2), Some(sig)))
    );
    assert_eq!(board.zones.values().next().unwrap().net, Some(sig));
    read_linked_sheet(sch, &board).unwrap();
    let alternate = sch
        .replace("Gate_1_1", "Gate_1_2")
        .replace("body_style 1", "body_style 2");
    read_linked_sheet(&alternate, &board).unwrap();
    let stacked = sch.replace(r#"(number "1""#, r#"(number "[1-4]""#);
    assert!(
        read_linked_sheet(&stacked, &board)
            .unwrap_err()
            .contains("stacked")
    );
    for (before, after) in [
        ("(via buried", "(via buried (backdrill (size 1))"),
        ("(via buried", "(via buried (capping yes)"),
        (
            "(pad \"1\" smd rect",
            "(pad \"1\" smd rect (front_post_machining (size 1))",
        ),
        ("(setup", "(setup (plugging (front yes))"),
        ("(via buried", "(barcode (layer F.Cu)) (via buried"),
        (
            "(via buried",
            "(gr_rect (start 3 3) (end 5 5) (radius 0.2) (layer Edge.Cuts)) (via buried",
        ),
        (
            "(layers \"In1.Cu\" \"In2.Cu\")",
            "(layers \"F.Cu\" \"In2.Cu\")",
        ),
    ] {
        assert!(
            read_board(&pcb.replacen(before, after, 1)).is_err(),
            "{after}"
        );
    }
}

fn pcb10() -> String {
    PCB.replace("20241229", "20260206")
        .replace(r#"(net 0 "") (net 42 "SIG")"#, "")
        .replace(r#"(net 42 "SIG")"#, r#"(net "SIG")"#)
        .replace("(net 42)", r#"(net "SIG")"#)
}

#[test]
fn kicad_10_resolves_names_without_a_net_table() {
    use copperweft_io_kicad::read_board;
    let text = pcb10()
        .replace("SIG", "0")
        .replace(r#"(net "0") (locked yes)"#, r#"(net "") (locked yes)"#)
        .replace(r#"(zone (net "0")"#, r#"(zone (net "/A (B)+")"#);
    let board = read_board(&text).unwrap();
    let (id, net) = board.netlist.find_by_name("0").unwrap();
    assert_eq!(net.pins.len(), 1);
    assert_eq!(board.vias.values().next().unwrap().net, Some(id));
    assert_eq!(board.tracks.values().next().unwrap().net, None);
    let (zone_id, _) = board.netlist.find_by_name("/A (B)+").unwrap();
    assert_ne!(id, zone_id);
    assert_eq!(board.zones.values().next().unwrap().net, Some(zone_id));
    for bad in [
        r#"(net 42)"#,
        r#"(net 42 "SIG")"#,
        r#"(net "SIG") (net "X")"#,
    ] {
        assert!(read_board(&pcb10().replacen(r#"(net "SIG")"#, bad, 1)).is_err());
    }
    assert!(read_board(&PCB.replace("20241229", "20260206")).is_err());
}

#[test]
fn kicad_board_round_trip() {
    check_board_round_trip(PCB, "kicad-board");
    check_board_round_trip(&pcb10(), "kicad-board-10");
}

fn check_board_round_trip(pcb: &str, label: &str) {
    use copperweft_model::{Author, Side};
    let dest = scratch(label);
    let input = dest.with_extension("kicad_pro");
    std::fs::write(&input, r#"{"net_settings":{"classes":[{"name":"Default","clearance":0.21,"via_diameter":0.8,"via_drill":0.4},{"name":"Power","track_width":0.33}],"netclass_patterns":[{"pattern":"SIG","netclass":"Power"}]}}"#).unwrap();
    std::fs::write(input.with_extension("kicad_pcb"), pcb).unwrap();
    let run = || {
        crate::cli::call(vec![
            "import-kicad".into(),
            input.display().to_string(),
            dest.display().to_string(),
        ])
    };
    assert_eq!(run().unwrap()["components"], 1);
    assert!(run().is_err(), "must not replace an existing project");
    let app = App::open(Some(dest.clone()), false);
    let board = &app.board;
    let stored = app.rules.stored();
    let mut inferred = board.netlist.clone();
    let signal = inferred.find_by_name_mut("SIG").unwrap();
    assert_eq!(signal.class.as_deref(), Some("Power"));
    signal.role = copperweft_model::NetRole::Ground;
    inferred.add(copperweft_model::Net::new("VCC").with_role(copperweft_model::NetRole::Power));
    let mut toggled = app.rules.clone();
    for mode in [true, false] {
        toggled.set_fine_pitch(mode);
        let classes = toggled.stored().resolve(&inferred).unwrap().net_classes;
        assert_ne!(classes.class_of("VCC"), "Power");
        assert_eq!(
            classes.resolve("Power").unwrap().track_width.as_nm(),
            330_000
        );
    }
    let classes = stored.resolve(&inferred).unwrap().net_classes;
    assert_ne!(classes.class_of("VCC"), "Power");
    assert_eq!(classes.class_of("SIG"), "Power");
    let resolved = classes.resolve("Power").unwrap();
    assert_eq!(resolved.clearance.as_nm(), 210_000);
    assert_eq!(resolved.track_width.as_nm(), 330_000);
    assert_eq!(resolved.via_diameter.as_nm(), 800_000);
    assert_eq!(resolved.via_drill.as_nm(), 400_000);
    let (_, part) = board.component_by_reference("U1").unwrap();
    assert_eq!(part.side, Side::Bottom);
    let fp = board.footprint_of(part).unwrap();
    assert_eq!(fp.name, "kicad-1");
    let pad = &fp.pads[0];
    let track = board.tracks.values().next().unwrap();
    assert_eq!(part.transform().apply(pad.at), track.points[0]);
    assert_eq!(pad.rotation, copperweft_units::Angle::from_deg(-45));
    assert_eq!(
        pad.copper_layers(&board.stackup, part.side),
        [board.stackup.bottom()]
    );
    assert_eq!(track.layer, board.stackup.bottom());
    assert!(track.provenance.locked);
    assert_eq!(track.provenance.author, Author::Import);
    let (id, net) = board.netlist.find_by_name("SIG").unwrap();
    assert_eq!(net.pins.len(), 1);
    assert_eq!(track.net, Some(id));
    let via = board.vias.values().next().unwrap();
    assert_eq!(via.net, Some(id));
    assert_eq!(via.at, track.points[1]);
    assert_eq!(via.drill.as_nm(), 300_000);
    assert_eq!(board.zones.values().next().unwrap().net, Some(id));
    assert_eq!(
        board.zones.values().next().unwrap().filled,
        Some(Vec::new())
    );
    assert_eq!(board.regenerable_tracks().count(), 0);
}

#[test]
fn kicad_board_rejects_lossy_geometry_and_broken_connectivity() {
    for (before, after) in [
        ("(net 42)", "(net 99)"),
        ("(end 0 20)", "(end 0 19)"),
        ("(segment", "(arc"),
        ("20241229", "20260101"),
        ("(pts", "(pts (arc (start 0 0) (mid 1 1) (end 2 0))"),
        ("(property", "(solder_mask_margin invalid) (property"),
        ("(size 1 2)", "(size 1 2) (clearance -0.15)"),
        ("(via", "(via (padstack (mode custom))"),
        ("(via", "(via (tenting front))"),
        ("(via", "(via (remove_unused_layers yes)"),
        ("(size 1 2)", "(size 1 2) (remove_unused_layers yes)"),
        ("(size 1 2)", "(size 1 2) (thermal_bridge_angle 90)"),
        ("(segment", "(target plus (layer F.Cu)) (segment"),
        ("(segment", "(dimension (layer B.Cu)) (segment"),
        ("(zone", "(zone (net_name \"OTHER\")"),
        ("(zone", "(zone (fill yes (smoothing fillet))"),
        ("(zone", "(zone (fill yes (island_removal_mode 2))"),
        ("(segment", "(gr_text \"mask\" (layer \"F.Mask\")) (segment"),
        ("(zone", "(zone (keepout)"),
        ("(at 2 3 135)", "(at 2 3 135) (drill 1 (offset 0 0.4))"),
        ("(at 2 5 135)", "(at 2 5 135) (zone_connect 3)"),
        ("(net 42 \"SIG\"))\n  (pad \"2\"", ")\n  (pad \"2\""),
    ] {
        let bad = PCB.replacen(before, after, 1);
        assert_ne!(bad, PCB);
        assert!(copperweft_io_kicad::read_board(&bad).is_err(), "{after}");
    }
}

#[test]
fn kicad_board_outline_and_zone_policy() {
    use copperweft_io_kicad::read_board;
    let start = PCB.find("(gr_line").unwrap();
    let end = PCB.find("(net 0").unwrap();
    for shape in [
        r#"(gr_rect (start 0 0) (end 20 20) (layer "Edge.Cuts"))"#,
        r#"(gr_poly (pts (xy 0 0) (xy 20 0) (xy 20 20) (xy 0 20)) (layer "Edge.Cuts"))"#,
    ] {
        let mut text = PCB.replace("(zone", "(zone (fill yes (island_removal_mode 1))");
        text.replace_range(start..end, shape);
        let board = read_board(&text).unwrap();
        assert!(board.outline[0].is_ccw());
        let zone = board.zones.values().next().unwrap();
        assert!(zone.outline.is_ccw());
        assert!(!zone.remove_islands);
    }
    let text = PCB.replace("(zone", "(zone (attr (teardrop (type padvia)))");
    assert!(read_board(&text).unwrap().zones.is_empty());
}

#[test]
fn kicad_board_and_library_agree_on_tilted_pads() {
    use copperweft_io_kicad::{read_board, read_footprint, write_footprint};
    let fp = r#"(footprint "test" (layer "F.Cu") (at 0 0)
      (property "Reference" "R1")
      (pad "1" smd rect (at 0 0 30) (size 4 2) (layers "F.Cu")))"#;
    let board = read_board(&PCB.replace("(segment", &format!("{fp} (segment"))).unwrap();
    let (_, part) = board.component_by_reference("R1").unwrap();
    let pad = &board.footprint_of(part).unwrap().pads[0];
    let library = read_footprint(fp).unwrap().footprint;
    assert_eq!(pad.rotation, library.pads[0].rotation);
    assert!(write_footprint(&library).contains("(at 0 0 30)"));
    // KiCad RotatePoint on (+/-2, +/-1) mm at 30 degrees, then negate Y.
    let contour = pad.outline_in_board(part.transform(), copperweft_units::Nm::new(1000));
    for (x, y) in [
        (1232051, 1866025),
        (2232051, 133975),
        (-1232051, -1866025),
        (-2232051, -133975),
    ] {
        assert!(
            contour
                .points()
                .iter()
                .any(|p| p.x.as_nm() == x && p.y.as_nm() == y),
            "{contour:?}"
        );
    }
}

#[test]
fn kicad_board_copper_cache_preserves_holes_and_islands() {
    let text = PCB.replace(
        "(polygon",
        r#"
    (filled_polygon (layer "F.Cu") (pts (xy 1 1) (xy 4 1) (xy 4 4) (xy 1 4)
     (xy 1 2) (xy 2 2) (xy 2 3) (xy 3 3) (xy 3 2) (xy 2 2) (xy 1 2)))
    (filled_polygon (layer "F.Cu") (pts (xy 4.5 4) (xy 5 4) (xy 5 5) (xy 4.5 5)))
    (polygon"#,
    );
    let board = copperweft_io_kicad::read_board(&text).unwrap();
    let fill = board
        .zones
        .values()
        .next()
        .unwrap()
        .filled
        .as_ref()
        .unwrap();
    assert_eq!(fill.len(), 2);
    assert_eq!(fill.iter().map(|p| p.holes().len()).sum::<usize>(), 1);
    assert_eq!(
        fill.iter().map(|p| p.area_2x()).sum::<i128>(),
        17_000_000_000_000
    );
    assert!(
        copperweft_io_kicad::read_board(&text.replacen(
            "filled_polygon (layer \"F.Cu\"",
            "filled_polygon (layer \"B.Cu\"",
            1
        ))
        .is_err()
    );
}

#[test]
fn kicad_board_keeps_drill_anchor_and_mirrors_local_shapes_once() {
    let text=PCB.replace("(segment",r#"
    (footprint "offset" (at 10 10) (layer "B.Cu") (clearance 0.25)
     (property "Reference" "Q1")
     (pad "1" thru_hole rect (at 0 0 90) (size 2 3) (drill 0.6 (offset 0 0.4)) (layers "*.Cu"))
     (pad "2" smd custom (at 0 0) (size 0.2 0.2) (layers "B.Cu") (zone_connect 2) (clearance 0.35)
      (options (anchor rect)) (primitives (gr_poly (pts (xy -1 -1) (xy 1 -1) (xy 1 2) (xy -1 2)) (width 0) (fill yes)))))
    (segment"#);
    let board = copperweft_io_kicad::read_board(&text).unwrap();
    let (_, part) = board.component_by_reference("Q1").unwrap();
    let pads = &board.footprint_of(part).unwrap().pads;
    let transform = part.transform();
    assert_eq!(transform.apply(pads[0].at), part.at);
    assert_eq!(pads[0].copper_center(transform).x.as_nm(), 10_400_000);
    assert_eq!(
        pads[0].bounds_in_board(transform).center().x.as_nm(),
        10_400_000
    );
    assert_eq!(pads[0].clearance.unwrap().as_nm(), 250_000);
    assert_eq!(pads[1].clearance.unwrap().as_nm(), 350_000);
    assert_eq!(
        pads[1].zone_connection,
        Some(copperweft_model::PadConnection::Solid)
    );
    assert_eq!(
        pads[1].bounds_in_board(transform).center().y.as_nm(),
        -10_500_000
    );
}

#[test]
fn kicad_board_arcs_keep_endpoints_and_net() {
    let text = PCB
        .replace("(segment", "(arc (mid 14.5 6.5)")
        .replace("(gr_line (start 0 0)", "(gr_arc (mid -10 10) (start 0 0)");
    let board = copperweft_io_kicad::read_board(&text).unwrap();
    assert!(board.outline[0].len() > 10);
    let track = board.tracks.values().next().unwrap();
    assert!(track.points.len() > 10);
    assert_eq!(track.points[0].x.as_nm(), 13_000_000);
    assert_eq!(track.points.last().unwrap().x.as_nm(), 16_000_000);
    assert_eq!(
        track.net,
        Some(board.netlist.find_by_name("SIG").unwrap().0)
    );
}

#[test]
fn kicad_board_refill_honours_retained_copper_islands() {
    // Split the pour with an unrelated track. Only its left half
    // connects to SIG. Mode 1 must still keep the right half.
    let text = PCB
        .replace(
            "(zone",
            r#"(segment (start 3 0) (end 3 6) (width 0.2) (layer "F.Cu") (net 0))
      (zone (fill yes (island_removal_mode 1))"#,
        )
        .replace("(via (at 16 8)", "(via (at 2 3)");
    let board = copperweft_io_kicad::read_board(&text).unwrap();
    let mut app = App::with(board, None, String::new());
    app.refill_zones();
    let zone = app.board.zones.values_mut().next().unwrap();
    assert_eq!(zone.filled.as_ref().unwrap().len(), 2);
    zone.remove_islands = true;
    app.refill_zones();
    assert_eq!(
        app.board
            .zones
            .values()
            .next()
            .unwrap()
            .filled
            .as_ref()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn kicad_board_minimum_width_is_distinct_from_routing_default() {
    let dest = scratch("kicad-project-minima");
    let input = dest.with_extension("kicad_pro");
    std::fs::write(input.with_extension("kicad_pcb"), PCB).unwrap();
    let text = r#"{"board":{"design_settings":{"rules":{"min_track_width":0.2,"min_via_diameter":0.5}}},
        "net_settings":{"classes":[{"name":"Default","track_width":0.4}],"netclass_patterns":[{"pattern":"SIG*","netclass":"Default"}]}}"#;
    std::fs::write(&input, text).unwrap();
    assert!(crate::kicad_board::import(&input, &dest).is_err());
    assert!(!dest.exists());
    for pattern in ["S.G", "SI+G", "(SIG)", "S|G"] {
        std::fs::write(&input, text.replace("SIG*", pattern)).unwrap();
        assert!(crate::kicad_board::import(&input, &dest).is_err());
    }
    std::fs::write(&input, text.replace("SIG*", "/USB_D+")).unwrap();
    std::fs::write(
        input.with_extension("kicad_pcb"),
        PCB.replace("SIG", "/USB_DD"),
    )
    .unwrap();
    assert!(crate::kicad_board::import(&input, &dest).is_err());
    std::fs::write(
        input.with_extension("kicad_pcb"),
        PCB.replace("(net 0", r#"(net 55 "/USB_D+") (net 0"#),
    )
    .unwrap();
    crate::kicad_board::import(&input, &dest).unwrap();
    let app = App::open(Some(dest), false);
    let rules = app.rules.board_rules(&app.board);
    let item = copperweft_rules::ItemContext::default().with_net("SIG");
    assert_eq!(
        rules
            .net_classes
            .resolve("Default")
            .unwrap()
            .track_width
            .as_nm(),
        400_000
    );
    for (field, expected) in [("track_width", 200_000), ("via_diameter", 500_000)] {
        let limits = rules.bounds_for(field, &item, None, 2).unwrap();
        assert_eq!(limits.value.min.unwrap().as_nm(), expected);
    }
}

#[test]
fn kicad_board_explicit_classes_and_clearance_floor() {
    let dest = scratch("kicad-explicit");
    let input = dest.with_extension("kicad_pro");
    std::fs::write(input.with_extension("kicad_pcb"), PCB).unwrap();
    let text = r#"{"board":{"design_settings":{"rules":{"min_track_width":0,"min_clearance":0.23}}},
        "net_settings":{"classes":[{"name":"Default"},{"name":"Fast","clearance":0.2}],"netclass_assignments":{"SIG":["Fast"]}}}"#;
    std::fs::write(&input, text.replace("[\"Fast\"]", "[\"Fast\",\"Default\"]")).unwrap();
    assert!(crate::kicad_board::import(&input, &dest).is_err());
    std::fs::write(&input, text).unwrap();
    crate::kicad_board::import(&input, &dest).unwrap();
    let loaded = copperweft_project::read(&dest).unwrap();
    assert!(loaded.settings.rules.rules.is_empty());
    let classes = loaded.settings.rules.net_classes.unwrap();
    assert_eq!(classes.class_of("SIG"), "Fast");
    assert_eq!(classes.resolve("Fast").unwrap().clearance.as_nm(), 230_000);
    assert_eq!(
        classes.resolve("Default").unwrap().clearance.as_nm(),
        230_000
    );
}

#[test]
fn kicad_board_and_library_preserve_copper_offsets_on_export() {
    use copperweft_io_kicad::{read_footprint, write_footprint};
    let text = r#"(footprint "test" (clearance 0.25)
       (pad "1" thru_hole rect (at 1 2) (size 2 3) (drill 0.5 (offset 0 0.4)) (layers "*.Cu" "*.Mask"))
       (pad "2" smd rect (at 3 4) (size 1 1) (drill (offset 0.1 0)) (layers "F.Cu" "F.Mask") (zone_connect 2)))"#;
    let read = read_footprint(text).unwrap();
    assert!(read.unsupported.is_empty());
    let fp = read.footprint;
    assert_eq!(fp.pads[0].clearance.unwrap().as_nm(), 250_000);
    assert_eq!(fp.pads[0].shape_offset.unwrap().y.as_nm(), -400_000);
    assert_eq!(fp.pads[1].shape_offset.unwrap().x.as_nm(), 100_000);
    let saved = write_footprint(&fp);
    assert!(saved.contains("(drill 0.5 (offset 0 0.4))"));
    assert_eq!(read_footprint(&saved).unwrap().footprint.pads, fp.pads);
}

#[test]
fn kicad_board_zone_connection_inherits_unless_overridden() {
    use copperweft_model::PadConnection;
    let text = PCB
        .replace(
            "(property \"Value\"",
            "(zone_connect 2) (property \"Value\"",
        )
        .replace("(size 1 1)", "(zone_connect 0) (size 1 1)");
    let b = copperweft_io_kicad::read_board(&text).unwrap();
    let pads = &b.footprints.values().next().unwrap().pads;
    assert_eq!(pads[0].zone_connection, Some(PadConnection::Solid));
    assert_eq!(pads[2].zone_connection, Some(PadConnection::None));
}

fn multilayer_board(count: u8) -> String {
    let inner = (1..count - 1)
        .map(|i| format!("({} In{i}.Cu power) ", 2 * i + 2))
        .collect::<String>();
    PCB.replace("(2 \"B.Cu\"", &format!("{inner}(2 \"B.Cu\""))
        .replace("(layer \"B.Cu\") (net 42)", "(layer In1.Cu) (net 42)")
        .replace(
            "(layer \"F.Cu\") (connect_pads",
            "(layer In2.Cu) (connect_pads",
        )
}

#[test]
fn kicad_board_inner_layers_and_via_span() {
    use copperweft_model::CopperLayer;
    for count in [4, 6, 8, 32] {
        let b = copperweft_io_kicad::read_board(&multilayer_board(count)).unwrap();
        assert_eq!(b.stackup.copper_count(), count);
        assert_eq!(b.tracks.values().next().unwrap().layer, CopperLayer(1));
        assert_eq!(b.zones.values().next().unwrap().layers, [CopperLayer(2)]);
        let via = b.vias.values().next().unwrap();
        assert_eq!((via.from, via.to), (CopperLayer(0), CopperLayer(count - 1)));
    }
    let text = multilayer_board(4);
    for bad in [
        multilayer_board(5),
        multilayer_board(34),
        text.replace("In2.Cu", "In1.Cu"),
        text.replace("(layer In1.Cu)", "(layer In3.Cu)"),
        text.replace("(layer \"B.Cu\") (at 10", "(layer In1.Cu) (at 10"),
        text.replace(
            "smd circle (at 0 0)",
            "thru_hole circle (at 0 0) (drill 0.5)",
        ),
    ] {
        assert!(copperweft_io_kicad::read_board(&bad).is_err(), "{bad}");
    }
}

#[test]
fn kicad_board_physical_stackup() {
    let spec = r#"(setup (stackup
        (layer "F.Mask" (type "Top Solder Mask") (thickness 0.01))
        (layer F.Cu (type copper) (thickness 0.035))
        (layer "dielectric 1" (type prepreg) (thickness 0.2) (material FR4) (epsilon_r 4.5) (loss_tangent 0.02))
        (layer In1.Cu (type copper) (thickness 0.018))
        (layer "dielectric 2" (type core) (thickness 1.074001))
        (layer In2.Cu (type copper) (thickness 0.018))
        (layer "dielectric 3" (type prepreg) (thickness 0.2))
        (layer B.Cu (type copper) (thickness 0.035))
        (copper_finish "HAL lead-free")))"#;
    let board = |s: &str| {
        copperweft_io_kicad::read_board(
            &multilayer_board(4).replace("(net 0", &format!("{s} (net 0")),
        )
    };
    let stack = board(spec).unwrap().stackup;
    assert_eq!(stack.total_thickness().as_nm(), 1_580_001);
    assert_eq!(stack.finish, copperweft_model::SurfaceFinish::LeadFreeHasl);
    assert_eq!(stack.dielectrics[0].epsilon_r, 4.5);
    assert_eq!(stack.dielectrics[0].loss_tangent, Some(0.02));
    assert_eq!(stack.dielectrics[0].name, "prepreg FR4");
    for (a, b) in [
        ("In1.Cu", "In2.Cu"),
        ("0.018", "0"),
        ("4.5", "NaN"),
        ("0.02", "-1"),
        ("(type core)", "(type prepreg) addsublayer"),
        ("HAL lead-free", "unknown"),
        ("(layer B.Cu (type copper) (thickness 0.035))", ""),
    ] {
        assert!(board(&spec.replace(a, b)).is_err(), "{a}");
    }
}

#[test]
fn kicad_board_outer_only_holes_and_annular_rings() {
    use copperweft_io_kicad::read_board;
    let hole = |board: &str, kind: &str| {
        board.replace("(pad \"2\"", &format!(r#"(pad "" {kind} circle (at 0 0) (size 3 3) (drill 2) (layers "F&B.Cu" "*.Mask")) (pad "2""#))
    };
    let four = multilayer_board(4);
    read_board(&hole(PCB, "thru_hole")).unwrap();
    read_board(&hole(&four, "np_thru_hole")).unwrap();
    assert!(read_board(&hole(&four, "thru_hole")).is_err());
    for key in ["(via", "(size 1 2)"] {
        let both = format!("{key} (remove_unused_layers yes) (keep_end_layers yes)");
        read_board(&PCB.replace(key, &both)).unwrap();
        assert!(read_board(&four.replace(key, &both)).is_err());
        read_board(&four.replace(key, &format!("{key} (keep_end_layers yes)"))).unwrap();
    }
}

#[test]
fn kicad_board_slot_cutouts_and_keepouts_round_trip() {
    let dest = scratch("kicad-slots");
    let input = dest.with_extension("kicad_pcb");
    let text=PCB.replace("(segment",r#"
      (gr_circle (center 7 7) (end 8 7) (layer Edge.Cuts))
      (gr_rect (start 2 3) (end 3 4) (layer Edge.Cuts))
      (zone (name "RF") (layers F.Cu B.Cu)
       (keepout (tracks not_allowed) (vias allowed) (copperpour not_allowed) (pads not_allowed) (footprints allowed))
       (polygon (pts (xy 2 2) (xy 3 2) (xy 3 3))))
      (segment"#)
      .replace(r#"(pad "2" smd circle (at 0 0) (size 1 1) (layers "B.Cu"))"#,
        r#"(pad "2" thru_hole oval (at 0 0 90) (size 2 1) (drill oval 1.6 0.8) (layers "*.Cu"))"#);
    std::fs::write(&input, &text).unwrap();
    let summary = crate::kicad_board::import(&input, &dest).unwrap();
    assert_eq!(summary["cutouts"], 2);
    assert_eq!(summary["slots"], 1);
    let board = copperweft_project::read(&dest).unwrap().board;
    let area = board.keepouts.values().next().unwrap();
    assert!(area.rules.no_pad && area.rules.no_track && area.rules.no_zone && !area.rules.no_via);
    let (_, c) = board.component_by_reference("U1").unwrap();
    let fp = board.footprint_of(c).unwrap();
    let axis = fp.pads[2].slot_axis(c.transform()).unwrap();
    assert_eq!(axis.start.x, axis.end.x);
    assert_eq!(axis.length().as_nm(), 800_000);
    assert!(copperweft_io_kicad::write_footprint(fp).contains("(drill oval 1.6 0.8)"));
    for p in ["0 3", "-4 3", "2 7"] {
        let invalid = text
            .replace("(start 2 3)", &format!("(start {p})"))
            .replace("(end 3 4)", "(end 7 8)");
        assert!(copperweft_io_kicad::read_board(&invalid).is_err());
    }
}

#[test]
fn kicad_board_partial_vias_and_separate_zone_caches() {
    use copperweft_model::CopperLayer;
    let text = multilayer_board(4)
        .replace("(via ", "(via blind ")
        .replace(r#"(layers "F.Cu" "B.Cu")"#, "(layers In1.Cu In2.Cu)")
        .replace(
            "(layer In2.Cu) (connect_pads",
            "(layers In1.Cu In2.Cu) (connect_pads",
        )
        .replace(
            "(polygon (pts (xy 1 1)",
            r#"(filled_polygon (layer In2.Cu) (pts (xy 1 1) (xy 2 1) (xy 2 2)))
    (polygon (pts (xy 1 1)"#,
        )
        .replace(
            "(xy 1 5))))",
            "(xy 1 5))) (polygon (pts (xy 3 3) (xy 4 3) (xy 4 4))))",
        );
    let board = copperweft_io_kicad::read_board(&text).unwrap();
    let via = board.vias.values().next().unwrap();
    assert_eq!((via.from, via.to), (CopperLayer(1), CopperLayer(2)));
    assert_eq!(board.zones.len(), 2);
    for z in board.zones.values() {
        assert_eq!(z.holes.len(), 1);
        assert_eq!(
            z.filled.as_ref().unwrap().is_empty(),
            z.layers == [CopperLayer(1)]
        );
    }
    let blind = text.replace("(layers In1.Cu In2.Cu) (net", "(layers F.Cu In2.Cu) (net");
    assert_eq!(
        copperweft_io_kicad::read_board(&blind)
            .unwrap()
            .vias
            .values()
            .next()
            .unwrap()
            .from,
        CopperLayer(0)
    );
    for bad in [
        text.replace("via blind", "via micro"),
        text.replace("via blind", "via"),
        text.replace("(layer In2.Cu) (pts", "(layer B.Cu) (pts"),
    ] {
        assert!(copperweft_io_kicad::read_board(&bad).is_err());
    }
}

#[test]
fn kicad_board_homogeneous_plies_and_rule_floors() {
    let text=PCB.replace("(net 0",r#"(setup (stackup
        (layer F.Cu (type copper) (thickness 0.035))
        (layer "dielectric 1" (type prepreg) (thickness 0.3) (epsilon_r 4.2) addsublayer (thickness 0.42) (epsilon_r 4.2))
        (layer B.Cu (type copper) (thickness 0.035)))) (net 0"#);
    let dest = scratch("kicad-plies");
    let input = dest.with_extension("kicad_pro");
    std::fs::write(&input,r#"{"board":{"design_settings":{"rules":{"min_hole_to_hole":0.7,"min_copper_edge_clearance":0.01}}}}"#).unwrap();
    std::fs::write(input.with_extension("kicad_pcb"), &text).unwrap();
    crate::kicad_board::import(&input, &dest).unwrap();
    let loaded = copperweft_project::read(&dest).unwrap();
    assert_eq!(
        loaded.board.stackup.dielectrics[0].thickness.as_nm(),
        720_000
    );
    assert_eq!(loaded.settings.rules.fab.min_hole_to_hole.as_nm(), 700_000);
    assert!(loaded.settings.rules.fab.min_edge_clearance.as_nm() > 10_000);
    assert!(copperweft_io_kicad::read_board(&text.replacen("4.2", "4.1", 1)).is_err());
}

#[test]
fn kicad_board_links_sheet_by_reference_and_pin() {
    let text = r#"(kicad_sch (version 20250114)
    (lib_symbols (symbol "Demo:Gate" (symbol "Gate_1_1" (pin passive line (at 1 2 0) (length 1) (name "SIG_IN") (number "1")))))
    (symbol (lib_id "Demo:Gate") (property "Reference" "U1") (unit 1) (at 10 20 90) (mirror y)))"#;
    check_sheet_link(text, PCB, "kicad-link");
    check_sheet_link(
        &text.replace("20250114", "20260306"),
        &pcb10(),
        "kicad-link-10",
    );
}

fn check_sheet_link(text: &str, pcb: &str, label: &str) {
    let dest = scratch(label);
    let input = dest.with_extension("kicad_sch");
    std::fs::write(input.with_extension("kicad_pcb"), pcb).unwrap();
    for bad in [
        text.replace("(version 20", "(version 21"),
        text.replace("U1", "U2"),
        text.replace("(lib_symbols", "(sheet) (lib_symbols"),
        text.replace("number \"1\"", "number \"3\""),
    ] {
        std::fs::write(&input, bad).unwrap();
        assert!(crate::kicad_board::import(&input, &dest).is_err());
        assert!(!dest.exists());
    }
    std::fs::write(&input, text).unwrap();
    crate::kicad_board::import(&input, &dest).unwrap();
    let loaded = copperweft_project::read(&dest).unwrap();
    let instance = loaded.schematic.get("U1").unwrap();
    let pin = instance.pin_position(&loaded.symbols[0].pins[0]);
    assert_eq!((pin.x.as_nm(), pin.y.as_nm()), (12_000_000, -19_000_000));
    assert_eq!(
        loaded.board.netlist.find_by_name("SIG").unwrap().1.pins[0]
            .function
            .as_deref(),
        Some("SIG_IN")
    );
}

#[test]
fn kicad_board_refill_excludes_board_and_zone_cutouts() {
    let text = PCB
        .replace(
            "(zone",
            r#"
        (gr_rect (start 1.5 1.5) (end 2 2) (layer Edge.Cuts))
        (zone (fill yes (island_removal_mode 1))"#,
        )
        .replace(
            "(xy 1 5))))",
            "(xy 1 5))) (polygon (pts (xy 3 3) (xy 4 3) (xy 4 4) (xy 3 4))))",
        );
    let board = copperweft_io_kicad::read_board(&text).unwrap();
    let mut app = App::with(board, None, String::new());
    app.refill_zones();
    let z = app.board.zones.values().next().unwrap();
    let contains = |v| {
        let p = copperweft_geom::Point::new(
            copperweft_units::Nm::new(v),
            copperweft_units::Nm::new(-v),
        );
        z.filled
            .as_ref()
            .unwrap()
            .iter()
            .any(|s| s.contains_point(p).is_inside_or_boundary())
    };
    assert!(!contains(1_750_000));
    assert!(!contains(2_100_000));
    assert!(contains(2_500_000));
    assert!(!contains(3_500_000));
}

#[test]
fn kicad_board_cutout_alone_requires_v3() {
    let dest = scratch("kicad-cutout");
    let input = dest.with_extension("kicad_pcb");
    std::fs::write(
        &input,
        PCB.replace(
            "(segment",
            "(gr_rect (start 8 8) (end 12 12) (layer Edge.Cuts)) (segment",
        ),
    )
    .unwrap();
    crate::kicad_board::import(&input, &dest).unwrap();
    let project: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dest.join("project.json")).unwrap()).unwrap();
    assert_eq!(project["format_version"], 3);
    let app = App::open(Some(dest), false);
    let (_, c) = app.board.component_by_reference("U1").unwrap();
    assert_eq!(
        app.board.substrate().unwrap().contains_point(c.at),
        copperweft_geom::Containment::Outside
    );
    assert!(!app.unplaced_parts().is_empty());
}

#[test]
fn kicad_board_priority_preserves_copper_in_openings() {
    let text=PCB.replace("(zone", r#"(net 43 "GND")
        (zone (net 43) (layer F.Cu) (priority 1) (connect_pads yes (clearance 0.2)) (min_thickness 0.1)
          (fill yes (island_removal_mode 1))
          (polygon (pts (xy 1 1) (xy 5 1) (xy 5 5) (xy 1 5)))
          (polygon (pts (xy 2 2) (xy 4 2) (xy 4 4) (xy 2 4))))
        (zone (fill yes (island_removal_mode 1))"#);
    let mut app = App::with(
        copperweft_io_kicad::read_board(&text).unwrap(),
        None,
        String::new(),
    );
    app.refill_zones();
    for z in app.board.zones.values() {
        let middle = copperweft_geom::Point::new(
            copperweft_units::Nm::new(3_000_000),
            copperweft_units::Nm::new(-3_000_000),
        );
        let copper = z
            .filled
            .as_ref()
            .unwrap()
            .iter()
            .any(|p| p.contains_point(middle).is_inside_or_boundary());
        assert_eq!(copper, z.priority == 0);
    }
}

#[test]
fn kicad_board_preflight_collects_blockers_across_files() {
    let dest = scratch("kicad-preflight-errors");
    let input = dest.with_extension("kicad_sch");
    std::fs::write(&input, "(kicad_sch (sheet) (sheet))").unwrap();
    std::fs::write(input.with_extension("kicad_pro"), "[]").unwrap();
    std::fs::write(
        input.with_extension("kicad_pcb"),
        PCB.replace("(via ", "(via micro ")
            .replace("(size 1 2)", "(size 1 2) (padstack)")
            .replace(
                "(property \"Value\"",
                "(fp_line (layer \"Edge.Cuts\")) (property \"Value\"",
            ),
    )
    .unwrap();
    let name = input.display().to_string();
    let report =
        crate::cli::call(vec!["import-kicad".into(), "--check".into(), name.clone()]).unwrap();
    assert_eq!(report["can_import"], false);
    let rows = report["findings"].as_array().unwrap();
    for (msg, n) in [
        ("microvia", 1),
        ("padstack", 2),
        ("Edge.Cuts", 1),
        ("JSON object", 1),
    ] {
        assert!(
            rows.iter().any(|r| r["level"] == "error"
                && r["message"].as_str().unwrap().contains(msg)
                && r["count"] == n),
            "{report}"
        );
    }
    assert!(
        rows.iter()
            .any(|r| r["code"] == "hierarchy" && r["count"] == 2)
    );
    assert!(
        crate::cli::call(vec![
            "import-kicad".into(),
            "--allow-loss".into(),
            name,
            dest.display().to_string()
        ])
        .is_err()
    );
    assert!(!dest.exists());
}

#[test]
fn kicad_board_preflight_requires_consent_and_persists_report() {
    let dest = scratch("kicad-preflight-consent");
    let input = dest.with_extension("kicad_pcb");
    std::fs::write(&input, PCB).unwrap();
    let name = input.display().to_string();
    let check =
        || crate::cli::call(vec!["import-kicad".into(), "--check".into(), name.clone()]).unwrap();
    let clean = check();
    assert_eq!(clean["requires_approval"], false);
    assert_eq!(clean["summary"]["components"], 1);
    std::fs::write(
        input.with_extension("kicad_dru"),
        "(version 1)\n# comment\n(rule A) (rule B)",
    )
    .unwrap();
    let mut report = check();
    assert_eq!(report["requires_approval"], true);
    assert_eq!(report["can_import"], true);
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["code"] == "custom_rule" && r["count"] == 2)
    );
    assert!(!dest.exists());
    assert!(
        crate::cli::call(vec![
            "import-kicad".into(),
            name.clone(),
            dest.display().to_string()
        ])
        .is_err()
    );
    assert!(!dest.exists());
    let result = crate::cli::call(vec![
        "import-kicad".into(),
        "--allow-loss".into(),
        name,
        dest.display().to_string(),
    ])
    .unwrap();
    report["loss_accepted"] = true.into();
    assert_eq!(result["report"], report);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(
            &std::fs::read(dest.join("kicad-import.json")).unwrap()
        )
        .unwrap(),
        report
    );
}

#[test]
fn kicad_board_preflight_distinguishes_rejections_from_omissions() {
    let input = scratch("kicad-preflight-layer").with_extension("kicad_pcb");
    let check = |text: &str| {
        std::fs::write(&input, text).unwrap();
        crate::cli::call(vec![
            "import-kicad".into(),
            "--check".into(),
            input.display().to_string(),
        ])
        .unwrap()
    };
    let described = PCB.replace(
        "(property \"Value\"",
        r#"(descr "chip") (property "Description" "chip") (property "Value""#,
    );
    assert_eq!(check(&described)["requires_approval"], false);
    let result=check(&described.replace("(net 0",r#"(gr_rect (layer "F.Mask")) (gr_text_box (layer "B.Cu")) (gr_line (layer "F.Paste")) (net 0"#));
    assert_eq!(result["requires_approval"], false);
    let errors: Vec<_> = result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["level"] == "error")
        .collect();
    assert_eq!(errors.len(), 3);
    for layer in ["F.Mask", "B.Cu", "F.Paste"] {
        assert!(
            errors
                .iter()
                .any(|r| r["locations"][0].as_str().unwrap().contains(layer))
        );
    }
    for broken in [
        PCB.replace(
            "(net 42 \"SIG\")\n (footprint",
            "(net 42 \"\")\n (footprint",
        ),
        PCB.replace("(2 \"B.Cu\" signal)", "")
            .replace("(layer \"B.Cu\")", "(layer \"In1.Cu\")"),
    ] {
        let report = check(&broken);
        assert_eq!(
            report["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["level"] == "error")
                .count(),
            1,
            "{report}"
        );
    }
}

#[test]
fn kicad_10_footprint_layers_survive_save_and_gerber_export() {
    use copperweft_fab::{
        export::{ExportOptions, package},
        gerber::{Primitive, read_layer},
    };
    let features = r#"
        (solder_mask_margin 0.02)
        (solder_paste_margin -0.01)
        (solder_paste_margin_ratio -0.1)
        (fp_rect (start 2 0) (end 3 1) (stroke (width 0)(type default))(fill yes)(layer "B.Mask"))
        (fp_line (start -3 0) (end -2 1) (stroke (width 0.1)(type solid))(layer "F.Paste"))
        (fp_poly (pts (xy -3 -3)(xy -2 -3)(xy -2 -2)) (stroke (width 0)(type solid))(fill yes)(layers "B.Cu" "B.Mask")(solder_mask_margin 0.05))
        (pad "" smd rect (at -1 2 90) (size 1 2) (layers "B.Paste") (solder_paste_margin -0.13))
        (property"#;
    let text = pcb10()
        .replace(r#"(layers "B.Cu")"#, r#"(layers "B.Cu" "B.Paste")"#)
        .replacen("(property", features, 1)
        .replacen(
            "(at 2 3 135)",
            "(at 2 3 135) (solder_mask_margin 0.04) (solder_paste_margin_ratio 0)",
            1,
        );
    let dest = scratch("kicad-openings");
    let input = dest.with_extension("kicad_pcb");
    std::fs::write(&input, text).unwrap();
    crate::kicad_board::import(&input, &dest).unwrap();
    let board = copperweft_project::read(&dest).unwrap().board;
    let fp = board.footprints.values().next().unwrap();
    assert_eq!(fp.pads.len(), 4);
    assert_eq!(fp.openings.len(), 4);
    // Offset corners are polygonised with the geometry engine's arc tolerance.
    assert!((fp.openings[2].polygon.aabb().width().as_nm() - 1_100_000).abs() <= 1000);
    let module = copperweft_io_kicad::write_footprint(fp);
    assert_eq!(module.matches("(fp_poly").count(), 5);
    assert!(module.contains("B.Paste"));
    assert_eq!(fp.pads[0].mask_expansion.unwrap().as_nm(), 40_000);
    assert_eq!(fp.pads[1].mask_expansion.unwrap().as_nm(), 20_000);
    assert_eq!(fp.pads[0].paste_ratio_ppm, None);
    assert_eq!(fp.pads[1].paste_ratio_ppm, Some(-100_000));
    assert_eq!(fp.openings[0].polygon.aabb().min().x.as_nm(), 2_000_000);
    assert!(fp.pads[3].no_mask && fp.pads[3].no_paste);
    assert_eq!(board.netlist.find_by_name("SIG").unwrap().1.pins.len(), 1);
    let files = package(&board, &ExportOptions::default()).unwrap();
    let regions = |key: &str| read_layer(&files[key]).unwrap().primitives;
    let bottom = regions("solderpaste_bottom.gbr");
    assert_eq!(bottom.len(), 4);
    let Primitive::Region { polygon, .. } = &bottom[0] else {
        panic!()
    };
    assert_eq!(polygon.aabb().width().as_nm(), 2_000_000);
    assert_eq!(polygon.aabb().height().as_nm(), 1_000_000);
    let Primitive::Region {
        polygon: circle, ..
    } = &bottom[3]
    else {
        panic!()
    };
    assert!((circle.aabb().width().as_nm() - 780_000).abs() <= 2000);
    assert_eq!(regions("solderpaste_top.gbr").len(), 1);
    assert_eq!(regions("soldermask_bottom.gbr").len(), 2);
}

#[test]
fn kicad_10_reused_child_sheets_follow_instance_paths() {
    let dest = scratch("hierarchy-instance");
    let root = dest.with_extension("kicad_sch");
    let child = dest.with_extension("child.kicad_sch");
    let path = child.file_name().unwrap().to_str().unwrap();
    let text = format!(
        r#"(kicad_sch (version 20260306)(uuid "r")(lib_symbols)
      (sheet (uuid "a")(property "Sheetfile" "{path}"))
      (sheet (uuid "b")(property "Sheetfile" "{path}")))"#
    );
    let pcb = pcb10();
    let fp = &pcb[pcb.find("(footprint").unwrap()..pcb.find("(segment").unwrap()];
    std::fs::write(
        root.with_extension("kicad_pcb"),
        pcb.replace(
            "(segment",
            &format!(
                "{}(segment",
                fp.replace("U1", "U2").replace("10 10 90", "5 5 90")
            ),
        ),
    )
    .unwrap();
    std::fs::write(&root, &text).unwrap();
    std::fs::write(&child, &text).unwrap();
    assert!(crate::kicad_board::import(&root, &dest).is_err());
    let sub = r#"(kicad_sch (version 20260306)(lib_symbols (symbol "Demo:G" (symbol "G_1_1" (pin passive line (at 1 2 0) (length 1) (name "SIG_IN")(number "1")))))
    (symbol (lib_id "Demo:G")(at 1 1 0)(property "Reference" "U?")
    (instances(project "demo"(path "/r/a"(reference "U1")(unit 1))(path "/r/b"(reference "U2")(unit 1))))))"#;
    std::fs::write(&child, sub).unwrap();
    crate::kicad_board::command(&[
        "--allow-loss".into(),
        root.display().to_string(),
        dest.display().to_string(),
    ])
    .unwrap();
    let loaded = copperweft_project::read(&dest).unwrap();
    assert_ne!(
        loaded.schematic.get("U1").unwrap().at,
        loaded.schematic.get("U2").unwrap().at
    );
    assert_eq!(
        loaded
            .board
            .netlist
            .find_by_name("SIG")
            .unwrap()
            .1
            .pins
            .len(),
        2
    );
}

#[test]
fn kicad_limits_explain_extra_errors_without_weakening_fabrication_checks() {
    let dest = scratch("kicad-limit-comparison");
    let path = dest.with_extension("kicad_pro");
    let pcb = PCB.replace("(size 0.6) (drill 0.3)", "(size 0.5) (drill 0.3)");
    std::fs::write(path.with_extension("kicad_pcb"), pcb).unwrap();
    let check = |minimum: &str| {
        std::fs::write(
            &path,
            r#"{"board":{"design_settings":{"rules":{"min_via_annular_width":LIMIT}}}}"#
                .replace("LIMIT", minimum),
        )
        .unwrap();
        crate::cli::call(vec![
            "import-kicad".into(),
            "--check".into(),
            path.display().to_string(),
        ])
        .unwrap()
    };
    let loose = check("0.05");
    let row = &loose["summary"]["limit_comparison"][0];
    assert_eq!(row["constraint"], "annular_width");
    assert_eq!(row["fabrication_only"], 1);
    assert_eq!(row["at_project_limit"], 0);
    assert_eq!(loose["kicad_drc_compared"], false);
    let strict = check("0.11");
    assert_eq!(
        strict["summary"]["limit_comparison"][0]["fabrication_only"],
        0
    );
    assert_eq!(
        strict["summary"]["drc_errors"],
        loose["summary"]["drc_errors"]
    );
    crate::kicad_board::import(&path, &dest).unwrap();
    let loaded = copperweft_project::read(&dest).unwrap();
    assert_eq!(loaded.settings.rules.fab.min_annular_ring.as_nm(), 125_000);
}

#[test]
fn kicad_cached_thermal_counts_spokes_across_islands() {
    let path = scratch("kicad-thermal").with_extension("kicad_pro");
    std::fs::write(
        &path,
        r#"{"board":{"design_settings":{"rules":{"min_resolved_spokes":2.0}}}}"#,
    )
    .unwrap();
    let check = |extra: &str, track: &str| {
        let text=PCB.replace("(zone (net 42)",&format!("{track} (zone (net 42)")).replace("(zone (net 42)",r#"(footprint "test" (layer "F.Cu") (at 3 3)
        (property "Reference" "J1") (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu") (net 42 "SIG")))
        (zone (net 42)"#).replace("connect_pads yes","connect_pads").replace("(polygon",&format!(r#"
        (filled_polygon (layer "F.Cu") (pts (xy 1 2.8) (xy 2.5 2.8) (xy 2.5 3.2) (xy 1 3.2)))
        {extra} (polygon"#));
        std::fs::write(path.with_extension("kicad_pcb"), text).unwrap();
        crate::cli::call(vec![
            "import-kicad".into(),
            "--check".into(),
            path.display().to_string(),
        ])
        .unwrap()
    };
    let one = check("", "");
    assert_eq!(one["summary"]["starved_thermal"][0]["pad"], "J1.1", "{one}");
    let connected = check(
        "",
        r#"(segment (start 3 3)(end 5 3)(width 0.2)(layer "F.Cu")(net 42))"#,
    );
    assert_eq!(connected["can_import"], true);
    assert!(connected["summary"]["starved_thermal"].is_null());
    let two = check(
        r#"(filled_polygon (layer "F.Cu") (pts (xy 3.5 2.8) (xy 5 2.8) (xy 5 3.2) (xy 3.5 3.2)))"#,
        "",
    );
    assert_eq!(two["can_import"], true);
    assert!(two["summary"]["starved_thermal"].is_null());
}

#[test]
fn kicad_estimate_honours_severities_and_does_not_block_import() {
    let path = scratch("kicad-rule-severity").with_extension("kicad_pro");
    std::fs::write(path.with_extension("kicad_pcb"), PCB).unwrap();
    let check = |severity: &str, hole: &str| {
        let doc = serde_json::json!({"board":{"design_settings":{
            "rules":{"min_through_hole_diameter":0.4,"min_track_width":0.21,"min_via_diameter":0.61,
                "min_hole_clearance":serde_json::from_str::<serde_json::Value>(hole).unwrap()},
            "rule_severities":{"drill_out_of_range":severity,"track_width":severity}}}});
        std::fs::write(&path, doc.to_string()).unwrap();
        crate::cli::call(vec![
            "import-kicad".into(),
            "--check".into(),
            path.display().to_string(),
        ])
        .unwrap()
    };
    let strict = check("error", "0");
    let rules = &strict["summary"]["project_errors_by_rule"];
    assert_eq!(rules["hole_size"], 1, "{strict}");
    assert_eq!(rules["track_width"], 1);
    assert_eq!(rules["via_diameter"], 1);
    for severity in ["ignore", "warning"] {
        let relaxed = check(severity, "0");
        assert!(relaxed["summary"]["project_errors_by_rule"]["hole_size"].is_null());
        assert!(relaxed["summary"]["project_errors_by_rule"]["track_width"].is_null());
        assert_eq!(
            relaxed["summary"]["drc_errors"],
            strict["summary"]["drc_errors"]
        );
    }
    let invalid = check("error", "-1");
    assert_eq!(invalid["can_import"], true);
    assert!(invalid["summary"]["project_drc_errors"].is_null());
    assert_eq!(
        invalid["summary"]["project_estimate_unavailable"][0],
        "min_hole_clearance"
    );
}
