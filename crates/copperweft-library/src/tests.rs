use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use copperweft_geom::Point;
use copperweft_model::{PadKind, PadShape, PinRole, Side, SymbolPin};
use copperweft_units::{Nm, mm};

use super::*;

/// A directory per test. **It is removed at the end** (also when the test leaves by failing).
#[derive(Debug)]
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Use a name that collides neither with tests running in parallel nor with leftovers of an earlier run.
        let path = std::env::temp_dir().join(format!(
            "copperweft-library-{}-{}-{label}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mmv(text: &str) -> Nm {
    mm(text).expect("literal")
}

/// A two-pad chip resistor as a KiCad footprint file. Written by hand for these tests.
const KICAD_FOOTPRINT: &str = r#"(footprint "R_Chip_Hand"
  (layer "F.Cu")
  (pad "1" smd rect (at -0.5 0) (size 0.6 0.55) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "2" smd rect (at 0.5 0) (size 0.6 0.55) (layers "F.Cu" "F.Paste" "F.Mask"))
  (fp_line (start -1 -0.5) (end 1 -0.5) (layer "F.CrtYd"))
  (fp_line (start 1 0.5) (end -1 0.5) (layer "F.CrtYd"))
)
"#;

/// A symbol library with the one resistor that goes with [`KICAD_FOOTPRINT`].
const KICAD_SYMBOLS: &str = r#"(kicad_symbol_lib (version 20211014) (generator kicad_symbol_editor)
  (symbol "R_HAND" (in_bom yes) (on_board yes)
    (property "Reference" "R" (id 0) (at 0 2.54 0))
    (property "Value" "R_HAND" (id 1) (at 0 -2.54 0))
    (property "Footprint" "R_Chip_Hand" (id 2) (at 0 0 0))
    (symbol "R_HAND_0_1"
      (rectangle (start -2.54 1.016) (end 2.54 -1.016) (stroke (width 0.254)) (fill (type none)))
      (pin passive line (at -5.08 0 0) (length 2.54)
        (name "A") (number "1"))
      (pin passive line (at 5.08 0 180) (length 2.54)
        (name "B") (number "2")))))
"#;

/// Writes the two KiCad files into `dir`, as a manufacturer's download would hold them.
/// Returns (symbol library, footprint).
fn kicad_files(dir: &Path) -> (PathBuf, PathBuf) {
    std::fs::create_dir_all(dir).expect("writable");
    let symbols = dir.join("hand.kicad_sym");
    let footprint = dir.join("R_Chip_Hand.kicad_mod");
    std::fs::write(&symbols, KICAD_SYMBOLS).expect("writable");
    std::fs::write(&footprint, KICAD_FOOTPRINT).expect("writable");
    (symbols, footprint)
}

/// A QFN as if copied from a datasheet. It is given as JSON, the same way the AI writes it.
const QFN_SPEC: &str = r#"{
    "kind": "qfn",
    "pins": 8,
    "pitch": "0.5mm",
    "body": ["2mm", "2mm"],
    "pad_width": "0.25mm",
    "pad_length": "0.6mm",
    "row_spacing": "1.9mm",
    "exposed_pad": ["0.9mm", "0.9mm"]
}"#;

const SYMBOL_SPEC: &str = r#"{
    "name": "ACME1234",
    "reference_prefix": "U",
    "value": "ACME1234",
    "datasheet": "https://example.com/acme1234.pdf",
    "footprint": "QFN8_ACME",
    "pins": [
        {"number": "1", "name": "VDD", "role": "power_in"},
        {"number": "2", "name": "EN", "role": "input"},
        {"number": "3", "name": "SCL", "role": "input"},
        {"number": "4", "name": "SDA", "role": "bidirectional"},
        {"number": "5", "name": "INT", "role": "open_collector"},
        {"number": "6", "name": "OUT", "role": "output"},
        {"number": "7", "name": "NC", "role": "no_connect"},
        {"number": "8", "name": "VSS", "role": "power_in"},
        {"number": "9", "name": "VSS", "role": "power_in"}
    ]
}"#;

fn qfn() -> Footprint {
    let spec: FootprintSpec = serde_json::from_str(QFN_SPEC).expect("cannot read the spec");
    build_footprint("QFN8_ACME", &spec).expect("cannot build")
}

fn chip_symbol() -> Symbol {
    let spec: SymbolSpec = serde_json::from_str(SYMBOL_SPEC).expect("cannot read the spec");
    build_symbol(&spec)
}

fn acme() -> Part {
    Part {
        mpn: "ACME1234-QFN".into(),
        manufacturer: "Acme".into(),
        description: "I2C widget".into(),
        category: "sensor".into(),
        symbol: "ACME1234".into(),
        footprint: "QFN8_ACME".into(),
        datasheet: Some("https://example.com/acme1234.pdf".into()),
        origin: Origin::Authored {
            by: "claude".into(),
        },
        evidence: vec![
            Evidence {
                page: Some(42),
                note: "Figure 12: QFN8 land pattern".into(),
            },
            Evidence {
                page: Some(7),
                note: "Table 3: pin description".into(),
            },
        ],
    }
}

/// A library holding the ACME part.
fn stocked(scratch: &Scratch) -> Library {
    let mut library = Library::create(scratch.path()).expect("cannot create");
    library.put_footprint(&qfn()).expect("cannot write");
    library.put_symbol(&chip_symbol()).expect("cannot write");
    library.put_part(acme()).expect("cannot register");
    library
}

#[test]
fn opening_a_missing_library_creates_nothing() {
    let scratch = Scratch::new("missing");
    let library = Library::open(scratch.path()).expect("cannot open");
    assert!(library.parts().is_empty());
    assert_eq!(library.root(), scratch.path());
    assert!(library.symbol_names().expect("list").is_empty());
    assert!(library.footprint_names().expect("list").is_empty());
    assert!(
        !scratch.path().exists(),
        "merely opening created the directory"
    );
}

#[test]
fn creating_lays_out_a_kicad_library() {
    let scratch = Scratch::new("create");
    Library::create(scratch.path()).expect("cannot create");
    assert!(scratch.path().join("parts.json").is_file());
    assert!(scratch.path().join("symbols").is_dir());
    assert!(scratch.path().join("footprints.pretty").is_dir());
}

#[test]
fn an_authored_part_comes_back_equal_after_reopening() {
    let scratch = Scratch::new("reopen");
    let written = stocked(&scratch);

    let library = Library::open(scratch.path()).expect("cannot open");
    assert_eq!(library, written);
    assert_eq!(library.parts(), [acme()]);
    assert_eq!(library.symbol("ACME1234").expect("symbol"), chip_symbol());
    assert_eq!(library.footprint("QFN8_ACME").expect("footprint"), qfn());
    assert_eq!(library.symbol_names().expect("list"), ["ACME1234"]);
    assert_eq!(library.footprint_names().expect("list"), ["QFN8_ACME"]);
    // The layout is one that KiCad can open as a library.
    assert!(scratch.path().join("symbols/ACME1234.kicad_sym").is_file());
    assert!(
        scratch
            .path()
            .join("footprints.pretty/QFN8_ACME.kicad_mod")
            .is_file()
    );
    assert_eq!(library.verify("acme1234-qfn").expect("verify"), []);
}

#[test]
fn creating_over_an_existing_library_keeps_its_parts() {
    let scratch = Scratch::new("recreate");
    stocked(&scratch);
    let again = Library::create(scratch.path()).expect("cannot create");
    assert_eq!(again.parts(), [acme()]);
}

#[test]
fn parts_are_found_without_regard_to_case() {
    let scratch = Scratch::new("find");
    let library = stocked(&scratch);
    assert_eq!(library.find("acme1234-qfn"), Some(&acme()));
    assert_eq!(library.find(" ACME1234-QFN "), Some(&acme()));
    assert_eq!(library.find("ACME"), None);

    assert_eq!(library.search("WIDGET"), [&acme()]); // description
    assert_eq!(library.search("sens"), [&acme()]); // category
    assert_eq!(library.search("acme"), [&acme()]); // manufacturer and part number
    assert!(library.search("flash").is_empty());
    assert_eq!(library.search("").len(), 1);
}

#[test]
fn putting_the_same_mpn_again_replaces_the_part() {
    let scratch = Scratch::new("replace");
    let mut library = stocked(&scratch);
    let mut revised = acme();
    revised.mpn = "acme1234-qfn".into(); // differs only in case
    revised.description = "revised".into();
    library.put_part(revised.clone()).expect("cannot register");
    assert_eq!(library.parts(), [revised]);
}

#[test]
fn a_part_needs_its_symbol_and_footprint_in_the_library_first() {
    let scratch = Scratch::new("needs");
    let mut library = Library::create(scratch.path()).expect("cannot create");
    assert!(matches!(
        library.put_part(acme()),
        Err(LibraryError::PartNeedsSymbol { symbol, .. }) if symbol == "ACME1234"
    ));
    library.put_symbol(&chip_symbol()).expect("cannot write");
    assert!(matches!(
        library.put_part(acme()),
        Err(LibraryError::PartNeedsFootprint { footprint, .. }) if footprint == "QFN8_ACME"
    ));
    assert!(library.parts().is_empty());

    let nameless = Part {
        mpn: "  ".into(),
        ..acme()
    };
    assert!(matches!(
        library.put_part(nameless),
        Err(LibraryError::EmptyMpn)
    ));
}

#[test]
fn the_index_is_byte_stable() {
    let other = |mpn: &str| Part {
        mpn: mpn.into(),
        origin: Origin::Imported {
            source: "https://example.com/acme.kicad_sym".into(),
        },
        evidence: Vec::new(),
        datasheet: None,
        ..acme()
    };
    let index =
        |scratch: &Scratch| std::fs::read(scratch.path().join("parts.json")).expect("index");

    // A different insertion order still gives the same file.
    let first = Scratch::new("stable-a");
    let mut library = stocked(&first);
    library.put_part(other("zeta")).expect("register");
    library.put_part(other("Beta")).expect("register");

    let second = Scratch::new("stable-b");
    let mut reversed = Library::create(second.path()).expect("cannot create");
    reversed.put_footprint(&qfn()).expect("cannot write");
    reversed.put_symbol(&chip_symbol()).expect("cannot write");
    reversed.put_part(other("Beta")).expect("register");
    reversed.put_part(other("zeta")).expect("register");
    reversed.put_part(acme()).expect("register");
    assert_eq!(index(&first), index(&second));

    // Writing the same thing once more does not change a single byte.
    let before = index(&first);
    library.put_part(acme()).expect("register");
    assert_eq!(index(&first), before);
    let mut reopened = Library::open(first.path()).expect("cannot open");
    reopened.put_part(other("zeta")).expect("register");
    assert_eq!(index(&first), before);

    let names: Vec<&str> = library
        .parts()
        .iter()
        .map(|part| part.mpn.as_str())
        .collect();
    assert_eq!(names, ["ACME1234-QFN", "Beta", "zeta"]);
}

#[test]
fn symbol_and_footprint_files_are_byte_stable_too() {
    let scratch = Scratch::new("stable-files");
    let library = stocked(&scratch);
    let files = [
        scratch.path().join("symbols/ACME1234.kicad_sym"),
        scratch.path().join("footprints.pretty/QFN8_ACME.kicad_mod"),
    ];
    let before: Vec<Vec<u8>> = files
        .iter()
        .map(|path| std::fs::read(path).expect("readable"))
        .collect();
    // Write back exactly what was read.
    library
        .put_symbol(&library.symbol("ACME1234").expect("symbol"))
        .expect("cannot write");
    library
        .put_footprint(&library.footprint("QFN8_ACME").expect("footprint"))
        .expect("cannot write");
    let after: Vec<Vec<u8>> = files
        .iter()
        .map(|path| std::fs::read(path).expect("readable"))
        .collect();
    assert_eq!(after, before);
}

#[test]
fn names_that_point_outside_the_library_are_refused() {
    let scratch = Scratch::new("escape");
    let library = Library::create(scratch.path().join("lib")).expect("cannot create");
    for name in [
        "../evil",
        "..",
        "a/../../evil",
        "/tmp/evil",
        "..\\evil",
        "",
        " ",
        ".",
    ] {
        let mut symbol = chip_symbol();
        symbol.name = name.into();
        assert!(
            matches!(
                library.put_symbol(&symbol),
                Err(LibraryError::UnsafeName { .. })
            ),
            "symbol {name:?} was accepted"
        );
        let mut footprint = qfn();
        footprint.name = name.into();
        assert!(
            matches!(
                library.put_footprint(&footprint),
                Err(LibraryError::UnsafeName { .. })
            ),
            "footprint {name:?} was accepted"
        );
        assert!(matches!(
            library.symbol(name),
            Err(LibraryError::UnsafeName { .. })
        ));
        assert!(matches!(
            library.footprint(name),
            Err(LibraryError::UnsafeName { .. })
        ));
    }
    // Nothing was created outside the library.
    let outside: Vec<_> = std::fs::read_dir(scratch.path())
        .expect("readable")
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(outside, ["lib"]);
    assert!(library.symbol_names().expect("list").is_empty());
    assert!(library.footprint_names().expect("list").is_empty());
}

#[test]
fn unsafe_characters_in_a_name_are_replaced_in_the_file_name_only() {
    let scratch = Scratch::new("characters");
    let library = Library::create(scratch.path()).expect("cannot create");
    let mut symbol = chip_symbol();
    symbol.name = "Package_SO:SOIC-8 A/B".into();
    library.put_symbol(&symbol).expect("cannot write");
    assert!(
        scratch
            .path()
            .join("symbols/Package_SO_SOIC-8 A_B.kicad_sym")
            .is_file()
    );
    // It can still be looked up by its original name.
    assert_eq!(
        library.symbol("Package_SO:SOIC-8 A/B").expect("symbol"),
        symbol
    );
    assert_eq!(
        library.symbol_names().expect("list"),
        ["Package_SO:SOIC-8 A/B"]
    );

    // A different name that gives the same file name is refused, not overwritten.
    let mut other = chip_symbol();
    other.name = "Package_SO_SOIC-8 A_B".into();
    assert!(matches!(
        library.put_symbol(&other),
        Err(LibraryError::NameCollision { existing, .. }) if existing == "Package_SO:SOIC-8 A/B"
    ));
    assert!(matches!(
        library.symbol("Package_SO_SOIC-8 A_B"),
        Err(LibraryError::MissingSymbol { .. })
    ));

    let mut footprint = qfn();
    footprint.name = "QFN:8".into();
    library.put_footprint(&footprint).expect("cannot write");
    let mut clash = qfn();
    clash.name = "QFN_8".into();
    assert!(matches!(
        library.put_footprint(&clash),
        Err(LibraryError::NameCollision { .. })
    ));
    assert!(matches!(
        library.footprint("QFN_8"),
        Err(LibraryError::MissingFootprint { .. })
    ));
}

#[test]
fn kicad_files_import_unchanged() {
    let scratch = Scratch::new("import");
    let mut library = Library::create(scratch.path().join("lib")).expect("cannot create");
    let (symbol_file, footprint_file) = kicad_files(&scratch.path().join("vendor"));

    let original = copperweft_io_kicad::read_symbol_file(&symbol_file).expect("readable");
    let names = library
        .import_symbols(&symbol_file, &[])
        .expect("cannot import");
    assert_eq!(names, ["R_HAND"]);
    for symbol in &original {
        // Reading what was imported gives the same value as reading the original file.
        assert_eq!(&library.symbol(&symbol.name).expect("symbol"), symbol);
    }

    let mut read = copperweft_io_kicad::read_footprint_file(&footprint_file).expect("readable");
    let name = library
        .import_footprint(&footprint_file)
        .expect("cannot import");
    // The name is the file name. Density variants of one footprint carry the same name inside,
    // so trusting the inside would collapse them into one.
    assert_eq!(name, "R_Chip_Hand");
    read.footprint.name.clone_from(&name);
    assert_eq!(library.footprint_reporting(&name).expect("footprint"), read);
    // Not a single byte of the contents changes.
    let stored = scratch
        .path()
        .join(format!("lib/footprints.pretty/{name}.kicad_mod"));
    assert_eq!(
        std::fs::read(stored).expect("readable"),
        std::fs::read(&footprint_file).expect("readable")
    );
    assert_eq!(library.footprint_names().expect("list"), [name]);
    assert_eq!(library.symbol_names().expect("list"), names);

    // A part can be registered with the footprint an imported symbol points at, and the pins and pads fit.
    for symbol in &original {
        let footprint = symbol.footprint.clone().expect("default footprint");
        library
            .put_part(Part {
                mpn: symbol.name.clone(),
                manufacturer: String::new(),
                description: String::new(),
                category: String::new(),
                symbol: symbol.name.clone(),
                footprint,
                datasheet: Some("https://example.com/ds.pdf".into()),
                origin: Origin::Imported {
                    source: "vendor download".into(),
                },
                evidence: Vec::new(),
            })
            .expect("cannot register");
        assert_eq!(
            library.verify(&symbol.name).expect("verify"),
            [],
            "{}",
            symbol.name
        );
    }
}

#[test]
fn importing_twice_is_harmless_and_garbage_is_refused() {
    let scratch = Scratch::new("import-again");
    let library = Library::create(scratch.path().join("lib")).expect("cannot create");
    let (symbols, footprint) = kicad_files(&scratch.path().join("vendor"));
    let first = library
        .import_symbols(&symbols, &[])
        .expect("cannot import");
    assert_eq!(
        library
            .import_symbols(&symbols, &[])
            .expect("cannot import"),
        first
    );

    // Try to add a footprint as a symbol and a symbol as a footprint.
    assert!(matches!(
        library.import_symbols(&footprint, &[]),
        Err(LibraryError::Kicad { path, .. }) if path == footprint
    ));
    assert!(matches!(
        library.import_footprint(&symbols),
        Err(LibraryError::Kicad { path, .. }) if path == symbols
    ));
    let absent = scratch.path().join("absent.kicad_mod");
    assert!(matches!(
        library.import_footprint(&absent),
        Err(LibraryError::Io { path, .. }) if path == absent
    ));
    let empty = scratch.path().join("empty.kicad_sym");
    std::fs::write(&empty, "(kicad_symbol_lib (version 20211014))").expect("writable");
    assert!(matches!(
        library.import_symbols(&empty, &[]),
        Err(LibraryError::NoSymbols { .. })
    ));
}

#[test]
fn verify_reports_every_kind_of_mismatch() {
    let scratch = Scratch::new("verify");
    let mut library = stocked(&scratch);

    // Remove the pin of pad 9 (the thermal pad) and add a pin 10 that has no pad.
    let mut symbol = chip_symbol();
    symbol.pins.retain(|pin| pin.number != "9");
    symbol
        .pins
        .push(SymbolPin::new("10", "GHOST", PinRole::Input));
    symbol.pins.push(SymbolPin::new("11", "", PinRole::Input));
    library.put_symbol(&symbol).expect("cannot write");

    let mut part = acme();
    part.datasheet = Some("  ".into());
    part.evidence = vec![Evidence {
        page: None,
        note: String::new(),
    }];
    library.put_part(part).expect("cannot register");

    let found = library.verify("ACME1234-QFN").expect("verify");
    assert_eq!(
        found,
        [
            Mismatch::PadWithoutPin { pad: "9".into() },
            Mismatch::PinWithoutPad {
                pin: "10".into(),
                name: "GHOST".into()
            },
            Mismatch::PinWithoutPad {
                pin: "11".into(),
                name: String::new()
            },
            Mismatch::MissingDatasheet,
            Mismatch::AuthoredWithoutEvidence {
                by: "claude".into()
            },
        ]
    );
    // The text shown to a person says what it is about (tests see the English source text).
    let lines: Vec<String> = found.iter().map(ToString::to_string).collect();
    assert_eq!(lines[0], "Pad 9 has no matching pin in the symbol");
    assert_eq!(
        lines[1],
        "Pin 10 (GHOST) has no matching pad in the footprint"
    );
    assert_eq!(lines[2], "Pin 11 has no matching pad in the footprint");
    assert_eq!(lines[3], "There is no datasheet URL");
    assert!(lines[4].contains("claude") && lines[4].contains("evidence"));

    assert!(matches!(
        library.verify("nobody"),
        Err(LibraryError::UnknownPart { mpn }) if mpn == "nobody"
    ));
}

#[test]
fn verify_does_not_ask_for_evidence_from_imported_parts() {
    let scratch = Scratch::new("verify-origin");
    let mut library = stocked(&scratch);
    library
        .put_part(Part {
            origin: Origin::Imported {
                source: "https://example.com/acme.kicad_sym".into(),
            },
            evidence: Vec::new(),
            ..acme()
        })
        .expect("cannot register");
    assert_eq!(library.verify("ACME1234-QFN").expect("verify"), []);
}

#[test]
fn verify_accepts_split_pads_and_ignores_mechanical_ones() {
    let scratch = Scratch::new("verify-pads");
    let mut library = stocked(&scratch);
    let mut footprint = qfn();
    // One more thermal pad (same name), an unnamed reinforcement pad, and an unplated locating hole.
    let mut twin = footprint.pad("9").expect("thermal pad").clone();
    twin.at.x = mmv("5");
    let mut brace = twin.clone();
    brace.name = String::new();
    brace.at.x = mmv("-5");
    let mut peg = twin.clone();
    peg.name = "PEG".into();
    peg.kind = PadKind::NonPlated { drill: mmv("0.5") };
    peg.at.y = mmv("5");
    footprint.pads.extend([twin, brace, peg]);
    library.put_footprint(&footprint).expect("cannot write");
    library.put_part(acme()).expect("cannot register");
    assert_eq!(library.verify("ACME1234-QFN").expect("verify"), []);
}

#[test]
fn verify_passes_on_what_the_footprint_reader_could_not_represent() {
    let scratch = Scratch::new("verify-unsupported");
    let mut library = stocked(&scratch);
    // The model has no slotted holes. The footprint can be imported, but it must be reported that its shape differs from the real thing.
    let source = scratch.path().join("Slotted.kicad_mod");
    std::fs::write(
        &source,
        r#"(footprint "Slotted" (layer "F.Cu")
  (pad "1" thru_hole oval (at 0 0) (size 2 3) (drill oval 1 2) (layers "*.Cu" "*.Mask")))"#,
    )
    .expect("writable");
    assert_eq!(
        library.import_footprint(&source).expect("cannot import"),
        "Slotted"
    );
    library
        .put_symbol(&single_pin("Slotted_Pin"))
        .expect("cannot write");
    library
        .put_part(Part {
            mpn: "SLOT-1".into(),
            symbol: "Slotted_Pin".into(),
            footprint: "Slotted".into(),
            origin: Origin::Imported {
                source: source.display().to_string(),
            },
            evidence: Vec::new(),
            ..acme()
        })
        .expect("cannot register");
    let found = library.verify("SLOT-1").expect("verify");
    assert!(
        matches!(found.as_slice(), [Mismatch::FootprintNotFullyRead { detail }] if detail.contains("slot drill")),
        "{found:?}"
    );
    assert!(
        found[0]
            .to_string()
            .contains("could not be read completely")
    );
}

#[test]
fn a_broken_index_names_the_file() {
    let scratch = Scratch::new("broken");
    Library::create(scratch.path()).expect("cannot create");
    let index = scratch.path().join("parts.json");
    std::fs::write(&index, "{ not json").expect("writable");
    assert!(matches!(
        Library::open(scratch.path()),
        Err(LibraryError::Index { path, .. }) if path == index
    ));
    std::fs::write(&index, r#"{"version": 99, "parts": []}"#).expect("writable");
    let refused = Library::open(scratch.path()).expect_err("read a newer version");
    assert!(refused.to_string().contains("99"), "{refused}");
}

// ── Authoring from dimensions ──────────────────────────────

#[test]
fn a_qfn_spec_places_pads_counter_clockwise_from_the_top_left() {
    let footprint = qfn();
    assert_eq!(footprint.name, "QFN8_ACME");
    assert_eq!(footprint.pads.len(), 9);
    let at = |name: &str| footprint.pad(name).expect("pad").at;
    // The left side from top to bottom, the bottom side from left to right, the right side from bottom to top, the top side from right to left.
    assert_eq!(at("1"), Point::new(mmv("-0.95"), mmv("0.25")));
    assert_eq!(at("2"), Point::new(mmv("-0.95"), mmv("-0.25")));
    assert_eq!(at("3"), Point::new(mmv("-0.25"), mmv("-0.95")));
    assert_eq!(at("5"), Point::new(mmv("0.95"), mmv("-0.25")));
    assert_eq!(at("8"), Point::new(mmv("-0.25"), mmv("0.95")));
    // The pads are exactly the dimensions written (the fillet is not added twice). The longer side points outwards.
    assert_eq!(
        footprint.pad("1").expect("pad").shape,
        PadShape::Rect {
            width: mmv("0.6"),
            height: mmv("0.25")
        }
    );
    assert_eq!(
        footprint.pad("3").expect("pad").shape,
        PadShape::Rect {
            width: mmv("0.25"),
            height: mmv("0.6")
        }
    );
    assert_eq!(
        footprint.pad("9").expect("thermal pad").shape,
        PadShape::Rect {
            width: mmv("0.9"),
            height: mmv("0.9")
        }
    );
    // The courtyard is 0.25mm around everything, including the pads that stick out of the body.
    let courtyard = footprint.courtyard.as_ref().expect("courtyard").aabb();
    assert_eq!(courtyard.width(), mmv("3"));
    assert_eq!(courtyard.height(), mmv("3"));
    // The silkscreen comes from the real body, not the stand-in dimensions.
    assert_eq!(footprint.silkscreen[0].aabb().width(), mmv("2.2"));
}

#[test]
fn a_qfn_spec_with_row_spacing_numbers_anticlockwise_from_the_top_left() {
    let spec = FootprintSpec::Qfn {
        pins: 48,
        pitch: mmv("0.4"),
        body: (mmv("6"), mmv("6")),
        pad_width: mmv("0.2"),
        pad_length: mmv("0.65"),
        row_spacing: Some(mmv("6.05")),
        exposed_pad: Some((mmv("4.7"), mmv("4.7"))),
    };
    let built = build_footprint("nRF54L15_QFN48", &spec).expect("cannot build");
    assert_eq!(built.pads.len(), 49);
    let at = |name: &str| built.pad(name).expect("pad").at;
    // The ends of the sides: down the left, along the bottom, up the right, back along the top.
    assert_eq!(at("1"), Point::new(mmv("-3.025"), mmv("2.2")));
    assert_eq!(at("12"), Point::new(mmv("-3.025"), mmv("-2.2")));
    assert_eq!(at("13"), Point::new(mmv("-2.2"), mmv("-3.025")));
    assert_eq!(at("25"), Point::new(mmv("3.025"), mmv("-2.2")));
    assert_eq!(at("37"), Point::new(mmv("2.2"), mmv("3.025")));
    assert_eq!(
        built.pad("1").expect("pad").shape,
        PadShape::Rect {
            width: mmv("0.65"),
            height: mmv("0.2")
        }
    );
    assert_eq!(
        built.pad("13").expect("pad").shape,
        PadShape::Rect {
            width: mmv("0.2"),
            height: mmv("0.65")
        }
    );
    let exposed = built.pad("49").expect("the exposed pad");
    assert_eq!(exposed.at, Point::new(Nm::ZERO, Nm::ZERO));
    assert_eq!(
        exposed.shape,
        PadShape::Rect {
            width: mmv("4.7"),
            height: mmv("4.7")
        }
    );
}

#[test]
fn a_qfn_without_row_spacing_keeps_its_pads_flush_with_the_body() {
    let spec: FootprintSpec = serde_json::from_str(
        r#"{"kind":"qfn","pins":4,"pitch":"0.5mm","body":["2mm","2mm"],
            "pad_width":"0.25mm","pad_length":"0.6mm"}"#,
    )
    .expect("cannot read the spec");
    let footprint = build_footprint("Q", &spec).expect("cannot build");
    assert_eq!(footprint.pads.len(), 4);
    assert_eq!(footprint.pad("1").expect("pad").at.x, mmv("-0.7"));
}

#[test]
fn a_dual_row_spec_numbers_down_the_left_and_up_the_right() {
    let spec: FootprintSpec = serde_json::from_str(
        r#"{"kind":"dual_row","pins":8,"pitch":"1.27mm","row_spacing":"5.4mm",
            "pad_width":"0.6mm","pad_length":"1.55mm"}"#,
    )
    .expect("cannot read the spec");
    let footprint = build_footprint("SOIC-8", &spec).expect("cannot build");
    let at = |name: &str| footprint.pad(name).expect("pad").at;
    assert_eq!(at("1"), Point::new(mmv("-2.7"), mmv("1.905")));
    assert_eq!(at("4"), Point::new(mmv("-2.7"), mmv("-1.905")));
    assert_eq!(at("5"), Point::new(mmv("2.7"), mmv("-1.905")));
    assert_eq!(at("8"), Point::new(mmv("2.7"), mmv("1.905")));
    assert_eq!(
        footprint.pad("1").expect("pad").shape,
        PadShape::Rect {
            width: mmv("1.55"),
            height: mmv("0.6")
        }
    );
    assert!(footprint.courtyard.is_some());
}

#[test]
fn chip_and_pin_header_specs_use_the_generators() {
    let chip: FootprintSpec =
        serde_json::from_str(r#"{"kind":"chip","size":"0402"}"#).expect("cannot read the spec");
    assert_eq!(
        build_footprint("C_0402", &chip).expect("cannot build"),
        crate::generate::Chip::metric("0402")
            .expect("0402")
            .build("C_0402")
    );

    let header: FootprintSpec = serde_json::from_str(
        r#"{"kind":"pin_header","pins":6,"rows":2,"pitch":"2.54mm","drill":"1mm","pad":"1.7mm"}"#,
    )
    .expect("cannot read the spec");
    let footprint = build_footprint("H_2x3", &header).expect("cannot build");
    assert_eq!(footprint.pads.len(), 6);
    assert!(
        footprint
            .pads
            .iter()
            .all(|pad| pad.kind == PadKind::ThroughHole { drill: mmv("1") })
    );
}

#[test]
fn a_pads_spec_builds_exactly_what_is_written() {
    let spec: FootprintSpec = serde_json::from_str(
        r#"{"kind":"pads","body":["2.5mm","2.5mm"],"pads":[
            {"name":"IN","x":"0mm","y":"1.16mm","width":"0.5mm","height":"0.58mm"},
            {"name":"G","x":"-1.025mm","y":"-0.95mm","width":"0.75mm","height":"0.8mm",
             "shape":"round_rect"},
            {"name":"G","x":"1.025mm","y":"-0.95mm","width":"0.75mm","height":"0.8mm",
             "shape":"round_rect","corner_radius":"0.1mm"},
            {"name":"T","x":"0mm","y":"0mm","width":"1mm","height":"0.6mm","shape":"oval"},
            {"name":"H","x":"3mm","y":"0mm","width":"1.7mm","height":"1.7mm","shape":"circle",
             "drill":"1mm"}
        ]}"#,
    )
    .expect("cannot read the spec");
    let footprint = build_footprint("Custom", &spec).expect("cannot build");
    let pads = &footprint.pads;
    assert_eq!(pads.len(), 5);
    assert_eq!(pads[0].at, Point::new(Nm::ZERO, mmv("1.16"))); // +y is up
    assert_eq!(pads[0].side, Side::Top);
    assert_eq!(pads[0].kind, PadKind::Smd);
    assert_eq!(
        pads[1].shape,
        PadShape::RoundRect {
            width: mmv("0.75"),
            height: mmv("0.8"),
            radius: mmv("0.1875")
        }
    );
    assert_eq!(
        pads[2].shape,
        PadShape::RoundRect {
            width: mmv("0.75"),
            height: mmv("0.8"),
            radius: mmv("0.1")
        }
    );
    assert_eq!(
        pads[3].shape,
        PadShape::Oval {
            width: mmv("1"),
            height: mmv("0.6")
        }
    );
    assert_eq!(
        pads[4].shape,
        PadShape::Circle {
            diameter: mmv("1.7")
        }
    );
    assert_eq!(pads[4].kind, PadKind::ThroughHole { drill: mmv("1") });
    // The frame surrounds the body and the pads. It reaches the through-hole on the right (x = 3 ± 0.85).
    let courtyard = footprint.courtyard.as_ref().expect("courtyard").aabb();
    assert_eq!(courtyard.max().x, mmv("4.1"));
    assert_eq!(courtyard.min().x, mmv("-1.65"));
    assert_eq!(footprint.silkscreen.len(), 1);

    // A courtyard that is written is used as it is. Without a body no silkscreen is drawn.
    let fixed: FootprintSpec = serde_json::from_str(
        r#"{"kind":"pads","courtyard":["4mm","2mm"],"pads":[
            {"name":"1","x":"0mm","y":"0mm","width":"1mm","height":"1mm"}]}"#,
    )
    .expect("cannot read the spec");
    let footprint = build_footprint("One", &fixed).expect("cannot build");
    let courtyard = footprint.courtyard.as_ref().expect("courtyard").aabb();
    assert_eq!(
        (courtyard.width(), courtyard.height()),
        (mmv("4"), mmv("2"))
    );
    assert!(footprint.silkscreen.is_empty());
}

/// Pads for a clip that grips the edge of the board: the same number on the top and the bottom, joined by a via.
/// Written to KiCad's format and read back, the bottom pad is still on the bottom.
#[test]
fn a_pad_can_sit_on_the_bottom_and_share_its_number_with_the_top() {
    let spec: FootprintSpec = serde_json::from_str(
        r#"{"kind":"pads","pads":[
            {"name":"1","x":"0mm","y":"0mm","width":"1.9mm","height":"0.95mm","shape":"oval"},
            {"name":"1","x":"0mm","y":"0mm","width":"1.9mm","height":"0.95mm","shape":"oval","side":"bottom"},
            {"name":"1","x":"0mm","y":"0mm","width":"0.45mm","height":"0.45mm","shape":"circle","drill":"0.2mm"}]}"#,
    )
    .expect("cannot read the spec");
    let footprint = build_footprint("Clip", &spec).expect("cannot build");
    let sides: Vec<_> = footprint.pads.iter().map(|pad| pad.side).collect();
    assert_eq!(
        sides,
        [
            copperweft_model::Side::Top,
            copperweft_model::Side::Bottom,
            copperweft_model::Side::Top
        ]
    );
    let text = copperweft_io_kicad::write_footprint(&footprint);
    let back = copperweft_io_kicad::read_footprint(&text)
        .expect("cannot read back")
        .footprint;
    assert_eq!(back.pads[1].side, copperweft_model::Side::Bottom);
    assert!(matches!(
        back.pads[2].kind,
        copperweft_model::PadKind::ThroughHole { .. }
    ));

    // A pad with a hole appears on both sides, so writing "bottom" for it is not allowed
    let wrong: FootprintSpec = serde_json::from_str(
        r#"{"kind":"pads","pads":[{"name":"1","x":"0mm","y":"0mm","width":"1mm","height":"1mm",
            "drill":"0.3mm","side":"bottom"}]}"#,
    )
    .expect("cannot read the spec");
    assert!(build_footprint("Clip", &wrong).is_err());
}

#[test]
fn impossible_specs_are_refused_with_the_footprint_name() {
    let refused = |json: &str| -> String {
        let spec: FootprintSpec = serde_json::from_str(json).expect("cannot read the spec");
        match build_footprint("Bad", &spec) {
            Err(LibraryError::Spec { name, why }) => {
                assert_eq!(name, "Bad");
                why
            }
            other => panic!("it was accepted: {other:?}"),
        }
    };
    assert!(refused(r#"{"kind":"chip","size":"9999"}"#).contains("9999"));
    assert!(
        refused(
            r#"{"kind":"qfn","pins":10,"pitch":"0.5mm","body":["2mm","2mm"],
                "pad_width":"0.25mm","pad_length":"0.6mm"}"#
        )
        .contains("multiple of 4")
    );
    // Not a forgotten unit: zero itself.
    assert!(
        refused(
            r#"{"kind":"qfn","pins":8,"pitch":"0mm","body":["2mm","2mm"],
                "pad_width":"0.25mm","pad_length":"0.6mm"}"#
        )
        .contains("pitch")
    );
    assert!(
        refused(
            r#"{"kind":"dual_row","pins":7,"pitch":"1.27mm","row_spacing":"5.4mm",
                "pad_width":"0.6mm","pad_length":"1.55mm"}"#
        )
        .contains("even")
    );
    assert!(
        refused(
            r#"{"kind":"pin_header","pins":5,"rows":2,"pitch":"2.54mm","drill":"1mm","pad":"1.7mm"}"#
        )
        .contains("divisible")
    );
    assert!(
        refused(
            r#"{"kind":"pin_header","pins":4,"rows":2,"pitch":"2.54mm","drill":"1mm","pad":"1mm"}"#
        )
        .contains("land")
    );
    assert!(refused(r#"{"kind":"pads","pads":[]}"#).contains("pads"));
    assert!(
        refused(
            r#"{"kind":"pads","pads":[{"name":"1","x":"0mm","y":"0mm","width":"1mm","height":"2mm",
                "shape":"circle"}]}"#
        )
        .contains("circular")
    );
    assert!(
        refused(
            r#"{"kind":"pads","pads":[{"name":"1","x":"0mm","y":"0mm","width":"1mm","height":"1mm",
                "drill":"1mm"}]}"#
        )
        .contains("hole")
    );
}

#[test]
fn specs_survive_a_json_round_trip() {
    let spec: FootprintSpec = serde_json::from_str(QFN_SPEC).expect("cannot read the spec");
    let text = serde_json::to_string(&spec).expect("writable");
    assert!(text.contains(r#""pitch":"0.5mm""#), "{text}");
    assert_eq!(
        serde_json::from_str::<FootprintSpec>(&text).expect("readable"),
        spec
    );

    let symbol: SymbolSpec = serde_json::from_str(SYMBOL_SPEC).expect("cannot read the spec");
    let text = serde_json::to_string(&symbol).expect("writable");
    assert_eq!(
        serde_json::from_str::<SymbolSpec>(&text).expect("readable"),
        symbol
    );
}

#[test]
fn symbol_pins_go_to_the_side_their_role_suggests() {
    let symbol = chip_symbol();
    assert_eq!(symbol.name, "ACME1234");
    assert_eq!(symbol.reference_prefix, "U");
    assert_eq!(symbol.footprint.as_deref(), Some("QFN8_ACME"));
    let body = symbol.graphics[0].aabb();
    assert_eq!(symbol.graphics.len(), 1);

    let side = |number: &str| {
        let pin = symbol.pin(number).expect("pin");
        // A pin is 2.54mm long and its tip touches the frame.
        assert_eq!(pin.length, mmv("2.54"));
        let tip = pin.body_end();
        match pin.rotation.as_mdeg() {
            0 if tip.x == body.min().x => "left",
            180_000 if tip.x == body.max().x => "right",
            270_000 if tip.y == body.max().y => "top",
            90_000 if tip.y == body.min().y => "bottom",
            other => panic!("pin {number} does not touch the frame: {other} {tip:?}"),
        }
    };
    assert_eq!(side("1"), "top"); // VDD
    assert_eq!(side("2"), "left"); // input
    assert_eq!(side("3"), "left");
    assert_eq!(side("4"), "right"); // bidirectional
    assert_eq!(side("5"), "right"); // open collector
    assert_eq!(side("6"), "right"); // output
    assert_eq!(side("7"), "left"); // NC
    assert_eq!(side("8"), "bottom"); // VSS
    assert_eq!(side("9"), "bottom");

    // They are laid out from the top in the order written.
    let y = |number: &str| symbol.pin(number).expect("pin").at.y;
    assert!(y("2") > y("3") && y("3") > y("7"));
}

#[test]
fn symbol_pins_sit_on_the_grid_without_sharing_a_spot() {
    // A part with many pins. Mixes given sides, several units and shared pins.
    let mut pins = Vec::new();
    for index in 1..=40u32 {
        pins.push(PinSpec {
            number: index.to_string(),
            name: format!("P{index}"),
            role: PinRole::ALL[index as usize % PinRole::ALL.len()],
            side: match index % 7 {
                0 => Some(PinSide::Top),
                1 => Some(PinSide::Bottom),
                2 => Some(PinSide::Left),
                3 => Some(PinSide::Right),
                _ => None,
            },
            unit: match index % 5 {
                0 => Some(0),
                1 => Some(2),
                2 => Some(3),
                _ => None,
            },
        });
    }
    let symbol = build_symbol(&SymbolSpec {
        name: "Many".into(),
        reference_prefix: "U".into(),
        value: None,
        datasheet: None,
        footprint: None,
        pins,
    });
    assert_eq!(symbol.pins.len(), 40);
    assert_eq!(symbol.unit_count(), 3);
    let grid = mmv("2.54");
    let body = symbol.graphics[0].aabb();
    for pin in &symbol.pins {
        assert_eq!(
            pin.at.x % grid,
            Nm::ZERO,
            "pin {} is off the grid",
            pin.number
        );
        assert_eq!(
            pin.at.y % grid,
            Nm::ZERO,
            "pin {} is off the grid",
            pin.number
        );
        // The end the wire connects to is outside the frame; the other end is on a side of the frame (not on a corner).
        assert!(
            !body.contains(pin.at),
            "the end of pin {} is inside the frame",
            pin.number
        );
        let tip = pin.body_end();
        assert!(
            body.contains(tip),
            "pin {} does not reach the frame",
            pin.number
        );
        let on_corner = (tip.x == body.min().x || tip.x == body.max().x)
            && (tip.y == body.min().y || tip.y == body.max().y);
        assert!(!on_corner, "pin {} is on a corner of the frame", pin.number);
    }
    // Pins that are drawn at the same time (same unit, or shared) never land on the same spot.
    for (index, a) in symbol.pins.iter().enumerate() {
        for b in &symbol.pins[index + 1..] {
            let together = a.unit == b.unit || a.unit == 0 || b.unit == 0;
            assert!(
                !together || a.at != b.at,
                "pins {} and {} overlap",
                a.number,
                b.number
            );
        }
    }
    // Going through KiCad's format changes nothing (the pins are returned in number order).
    let text = copperweft_io_kicad::write_symbol_library(core::slice::from_ref(&symbol));
    assert_eq!(
        copperweft_io_kicad::read_symbol_library(&text).expect("readable"),
        [symbol]
    );
}

#[test]
fn generic_symbols_have_pins_one_and_two_and_survive_the_kicad_format() {
    let kinds = [
        (TwoTerminal::Resistor, "R"),
        (TwoTerminal::Capacitor, "C"),
        (TwoTerminal::Inductor, "L"),
        (TwoTerminal::Crystal, "Y"),
        (TwoTerminal::Led, "D"),
        (TwoTerminal::Diode, "D"),
        (TwoTerminal::Ferrite, "FB"),
    ];
    let scratch = Scratch::new("generic");
    let library = Library::create(scratch.path()).expect("cannot create");
    for (kind, prefix) in kinds {
        let name = format!("Generic_{kind:?}");
        let symbol = two_terminal(kind, &name);
        assert_eq!(symbol.reference_prefix, prefix);
        let numbers: Vec<&str> = symbol.pins.iter().map(|pin| pin.number.as_str()).collect();
        assert_eq!(numbers, ["1", "2"]);
        assert!(symbol.pins.iter().all(|pin| pin.role == PinRole::Passive));
        assert!(!symbol.graphics.is_empty());
        // The drawing fits between the pin ends (horizontally).
        let (left, right) = (symbol.pins[0].body_end().x, symbol.pins[1].body_end().x);
        for contour in &symbol.graphics {
            let bounds = contour.aabb();
            assert!(bounds.min().x >= left && bounds.max().x <= right, "{name}");
        }
        library.put_symbol(&symbol).expect("cannot write");
        assert_eq!(library.symbol(&name).expect("symbol"), symbol);
    }
    // For the polarised ones, 1 is the cathode.
    let led = two_terminal(TwoTerminal::Led, "LED");
    assert_eq!(
        (led.pins[0].name.as_str(), led.pins[1].name.as_str()),
        ("K", "A")
    );

    let pad = single_pin("TestPad");
    assert_eq!(pad.pins.len(), 1);
    assert_eq!(pad.pins[0].number, "1");
    library.put_symbol(&pad).expect("cannot write");
    assert_eq!(library.symbol("TestPad").expect("symbol"), pad);
}

fn derived_library() -> &'static str {
    r#"(kicad_symbol_lib (version 20241209) (generator "test")
  (symbol "BASE" (in_bom yes) (on_board yes)
    (property "Reference" "U" (at 0 0 0))
    (property "Value" "BASE" (at 0 0 0))
    (property "Footprint" "Pkg:BASE_FP" (at 0 0 0))
    (property "Datasheet" "https://example.com/base.pdf" (at 0 0 0))
    (symbol "BASE_0_1" (rectangle (start -5.08 5.08) (end 5.08 -5.08)))
    (symbol "BASE_1_1"
      (pin input line (at -7.62 2.54 0) (length 2.54) (name "IN") (number "1"))
      (pin output line (at 7.62 2.54 180) (length 2.54) (name "OUT") (number "2"))))
  (symbol "CHILD" (extends "BASE")
    (property "Reference" "U" (at 0 0 0))
    (property "Value" "CHILD" (at 0 0 0))
    (property "Footprint" "Pkg:CHILD_FP" (at 0 0 0))
    (property "ki_keywords" "child only" (at 0 0 0)))
  (symbol "OTHER" (in_bom yes)
    (property "Reference" "R" (at 0 0 0))
    (symbol "OTHER_1_1"
      (pin passive line (at 0 2.54 270) (length 1.27) (name "~") (number "1")))))"#
}

/// ★ Only the named symbols can be imported. A large official library is not taken in whole.
#[test]
fn only_the_named_symbols_are_imported() {
    let scratch = Scratch::new("import-named");
    let library = Library::create(scratch.path().join("lib")).expect("cannot create");
    let file = scratch.path().join("many.kicad_sym");
    std::fs::write(&file, derived_library()).expect("writable");

    let names = library
        .import_symbols(&file, &["OTHER".to_owned()])
        .expect("cannot import");
    assert_eq!(names, ["OTHER"]);
    assert_eq!(library.symbol_names().expect("names"), ["OTHER"]);

    // A name that is not there is refused without adding anything
    assert!(matches!(
        library.import_symbols(&file, &["BASE".to_owned(), "ABSENT".to_owned()]),
        Err(LibraryError::NoSuchSymbol { name, .. }) if name == "ABSENT"
    ));
    assert_eq!(library.symbol_names().expect("names"), ["OTHER"]);
}

/// ★ A derived symbol (`extends`) is made to stand alone by copying its parent's drawing and pins.
///
/// Split into its own file as it is, it would lose its parent and become a symbol with no pins at all.
#[test]
fn a_derived_symbol_brings_its_parents_pins() {
    let scratch = Scratch::new("import-derived");
    let library = Library::create(scratch.path().join("lib")).expect("cannot create");
    let file = scratch.path().join("many.kicad_sym");
    std::fs::write(&file, derived_library()).expect("writable");

    library
        .import_symbols(&file, &["CHILD".to_owned()])
        .expect("cannot import");
    let child = library.symbol("CHILD").expect("symbol");
    let numbers: Vec<&str> = child.pins.iter().map(|pin| pin.number.as_str()).collect();
    assert_eq!(numbers, ["1", "2"]);
    // The value and the footprint are the child's; the datasheet, which the child does not give, is the parent's
    assert_eq!(child.value.as_deref(), Some("CHILD"));
    assert_eq!(child.footprint.as_deref(), Some("Pkg:CHILD_FP"));
    assert_eq!(
        child.datasheet.as_deref(),
        Some("https://example.com/base.pdf")
    );
    assert!(
        !child.graphics.is_empty(),
        "the parent's drawing did not come along"
    );

    // Even when everything is imported, the derived one stands alone
    library.import_symbols(&file, &[]).expect("cannot import");
    assert_eq!(library.symbol("CHILD").expect("symbol").pins.len(), 2);
    assert_eq!(library.symbol("BASE").expect("symbol").pins.len(), 2);
}

/// ★ In a library with one symbol per file (KiCad's official `.kicad_symdir`),
/// the parent is looked for in the file beside it. If it is not there, the import is refused, saying what is missing.
#[test]
fn a_derived_symbol_finds_its_parent_in_the_file_beside_it() {
    let scratch = Scratch::new("import-beside");
    let library = Library::create(scratch.path().join("lib")).expect("cannot create");
    let dir = scratch.path().join("Lib.kicad_symdir");
    std::fs::create_dir_all(&dir).expect("creatable");
    let child = dir.join("CHILD.kicad_sym");
    std::fs::write(
        &child,
        r#"(kicad_symbol_lib (version 20241209)
  (symbol "CHILD" (extends "BASE") (property "Value" "CHILD" (at 0 0 0))))"#,
    )
    .expect("writable");
    assert!(matches!(
        library.import_symbols(&child, &[]),
        Err(LibraryError::MissingParent { parent, .. }) if parent == "BASE"
    ));

    std::fs::write(dir.join("BASE.kicad_sym"), derived_library()).expect("writable");
    assert_eq!(
        library.import_symbols(&child, &[]).expect("cannot import"),
        ["CHILD"]
    );
    assert_eq!(library.symbol("CHILD").expect("symbol").pins.len(), 2);
}

/// `author-footprint` takes the 3D model of the part beside the dimensions,
/// and the reference is in the `.kicad_mod` the library keeps.
#[test]
fn an_authored_footprint_carries_its_model_reference_into_the_library() {
    let sheet: FootprintSheet = serde_json::from_str(
        r#"{"kind": "pads",
            "body": ["1mm", "0.5mm"],
            "pads": [
              {"name": "1", "x": "-0.4mm", "y": "0mm", "width": "0.4mm", "height": "0.5mm"},
              {"name": "2", "x": "0.4mm", "y": "0mm", "width": "0.4mm", "height": "0.5mm"}],
            "models": [
              {"path": "${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step"},
              {"path": "models/can.step", "offset": [0, 0, 0.2], "rotate": [0, 0, 90]}]}"#,
    )
    .expect("the sheet");
    let footprint = sheet.build("C_0402_Murata").expect("the footprint");
    assert_eq!(footprint.pads.len(), 2);
    assert_eq!(footprint.models.len(), 2);
    assert_eq!(footprint.models[0].scale, [1.0; 3]);
    assert_eq!(footprint.models[1].offset, [0.0, 0.0, 0.2]);
    assert_eq!(footprint.models[1].rotate, [0.0, 0.0, 90.0]);

    let scratch = Scratch::new("models");
    let library = Library::create(scratch.path()).expect("cannot create");
    library.put_footprint(&footprint).expect("cannot write");
    let stored = library.footprint("C_0402_Murata").expect("footprint");
    assert_eq!(stored.models, footprint.models);

    // A sheet that says nothing of models is the dimensions alone, as before
    let plain: FootprintSheet =
        serde_json::from_str(r#"{"kind": "chip", "size": "0402"}"#).expect("the sheet");
    assert!(plain.build("C").expect("the footprint").models.is_empty());
    // A model with no path is a mistake in the sheet, not a model
    let empty: FootprintSheet =
        serde_json::from_str(r#"{"kind": "chip", "size": "0402", "models": [{"path": " "}]}"#)
            .expect("the sheet");
    assert!(empty.build("C").is_err());
}
