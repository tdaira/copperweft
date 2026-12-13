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
  (pad "2" thru_hole oval (at 3 0) (size 2 1) (drill oval 1.6 0.8) (layers "*.Cu")))"#,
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
