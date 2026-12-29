//! Pins the promises of the project format.
//!
//! The most important one is "**writing and then reading gives the same thing**".
//! If that breaks, a person can no longer be sure that what was saved comes back,
//! and stops trusting the tool.

use super::*;
use copperweft_geom::{Aabb, Contour};
use copperweft_model::{
    Author, ConnectivityOwnership, CopperLayer, Net, NetPin, NetRole, Pad, PadShape, PinRef,
    Provenance, Side, Sourcing,
};
use copperweft_units::{Angle, Nm, mm};

fn mmv(s: &str) -> Nm {
    mm(s).expect("literal")
}

fn p(x: &str, y: &str) -> Point {
    Point::new(mmv(x), mmv(y))
}

/// A temporary directory. Each test uses a different name.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("copperweft-project-test-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Saves a board with default settings and nothing else.
fn save(dir: &Path, board: &Board) {
    save_all(dir, board, &Settings::default(), &Schematic::default());
}

fn save_all(dir: &Path, board: &Board, settings: &Settings, schematic: &Schematic) {
    write(
        dir,
        &Project {
            board,
            symbols: &[],
            schematic,
            settings,
        },
    )
    .expect("writable");
}

/// The form a board has after saving: footprints with no origin belong to this project's library.
fn adopted(board: &Board) -> Board {
    let mut board = board.clone();
    adopt(&mut board);
    board
}

/// A board with two footprints, three components, hand-drawn and autorouted tracks, and a zone.
///
/// **Every aspect of the format goes through one board.** With a separate board per aspect,
/// nobody would notice something that breaks only in combination.
fn a_board() -> Board {
    let mut board = Board::new();
    board.outline.push(Contour::from_aabb(Aabb::from_corners(
        p("0", "0"),
        p("20", "10"),
    )));
    board.origin_mode = OriginMode::Auxiliary;
    board.auxiliary_origin = Some(p("1", "1"));

    // A footprint that came from a library
    let chip = board.footprints.insert(
        Footprint::new("C0201")
            .with_pads([
                Pad::smd(
                    "1",
                    PadShape::Rect {
                        width: mmv("0.4"),
                        height: mmv("0.5"),
                    },
                    p("-0.3", "0"),
                ),
                Pad::smd(
                    "2",
                    PadShape::Rect {
                        width: mmv("0.4"),
                        height: mmv("0.5"),
                    },
                    p("0.3", "0"),
                ),
            ])
            .from_library(FootprintRef::new("kicad", "C_0201_0603Metric")),
    );
    // A footprint authored from dimensions (belongs to no library)
    let pad_only = board
        .footprints
        .insert(Footprint::new("TESTPAD").with_pads([Pad::smd(
            "1",
            PadShape::Circle { diameter: mmv("1") },
            p("0", "0"),
        )]));

    let mut c1 = Component::new("C1", chip, p("5", "5"));
    c1.silk_offset = Some(copperweft_model::silk::SilkOffset {
        delta: p("-1.25", "2").to_vec(),
        compact: true,
        vertical: true,
    });
    c1.value = "0.3pF".into();
    c1.rotation = Angle::from_deg(90);
    c1.sourcing = Some(Sourcing {
        mpn: Some("GJM0335C1HR30WB01D".into()),
        manufacturer: Some("Murata".into()),
        catalog: Some("mouser".into()),
        description: None,
        stock: Some(1200),
    });
    c1.provenance = Provenance::human();
    board.components.insert(c1);

    let mut c2 = Component::new("C2", chip, p("9", "5"));
    c2.side = Side::Bottom;
    c2.dnp = true;
    board.components.insert(c2);

    board
        .components
        .insert(Component::new("TP1", pad_only, p("15", "5")));

    board
        .netlist
        .add(Net::new("GND").with_role(NetRole::Ground).with_pins([
            NetPin::new(PinRef::new("C1", "1")),
            NetPin::new(PinRef::new("C2", "1")).manually_connected(),
        ]));
    board.netlist.add(
        Net::new("RF")
            .with_role(NetRole::Rf)
            .with_pins([NetPin::new(PinRef::new("C1", "2")).with_function("ANT")]),
    );

    // A track a person drew (protected)
    let mut human = Track::segment(p("2", "2"), p("8", "2"), mmv("0.2"), CopperLayer(0));
    human.provenance = Provenance::human();
    board.tracks.insert(human);
    // A track the machine drew (may be regenerated)
    let mut machine = Track::segment(p("2", "4"), p("8", "4"), mmv("0.15"), CopperLayer(1));
    machine.provenance.author = Author::AutoRoute;
    board.tracks.insert(machine);
    // A track the machine drew but a person locked → on the protected side
    let mut pinned = Track::segment(p("2", "6"), p("8", "6"), mmv("0.15"), CopperLayer(0));
    pinned.provenance.author = Author::AutoRoute;
    pinned.provenance.locked = true;
    board.tracks.insert(pinned);

    let mut via = Via::new(
        p("8", "2"),
        mmv("0.6"),
        mmv("0.3"),
        CopperLayer(0),
        CopperLayer(3),
    );
    via.provenance.author = Author::AutoRoute;
    board.vias.insert(via);

    let mut pour = Zone::new(
        Contour::from_aabb(Aabb::from_corners(p("0", "7"), p("20", "10"))),
        vec![CopperLayer(3)],
        mmv("0.2"),
        mmv("0.2"),
    );
    pour.provenance = Provenance::human();
    board.zones.insert(pour);

    board
}

// ── The most important promise ────────────────────────────

/// ★ Writing and then reading gives the same thing.
#[test]
fn a_board_survives_being_written_and_read() {
    let dir = scratch("round-trip");
    let board = a_board();
    save(&dir, &board);
    let loaded = read(&dir).expect("readable");

    // `write` adopts footprints with no origin into this project's library.
    assert_eq!(loaded.board, adopted(&board));
    assert!(loaded.drifted.is_empty(), "{:?}", loaded.drifted);
}

/// ★ However many round trips are made, nothing is added or removed.
#[test]
fn writing_what_was_read_gives_the_same_files() {
    let dir = scratch("idempotent");
    save(&dir, &a_board());
    let first = read(&dir).expect("readable").board;

    let again = scratch("idempotent-2");
    save(&again, &first);
    let second = read(&again).expect("readable").board;
    assert_eq!(first, second);

    // Even the file contents match
    for name in [
        PROJECT,
        PLACEMENT,
        NETLIST,
        LIBRARY_MANIFEST,
        ROUTING_LOCKED,
        ROUTING_AUTO,
    ] {
        let a = std::fs::read_to_string(dir.join(name)).expect(name);
        let b = std::fs::read_to_string(again.join(name)).expect(name);
        assert_eq!(a, b, "{name} differs");
    }
}

/// ★ IDs do not change. **If they did, undo would delete something else.**
#[test]
fn identifiers_come_back_unchanged() {
    let dir = scratch("ids");
    let board = a_board();
    let track_ids: Vec<u64> = board.tracks.ids().map(|id| id.raw()).collect();
    let component_ids: Vec<u64> = board.components.ids().map(|id| id.raw()).collect();

    save(&dir, &board);
    let loaded = read(&dir).expect("readable").board;

    assert_eq!(
        loaded.tracks.ids().map(|id| id.raw()).collect::<Vec<_>>(),
        track_ids
    );
    assert_eq!(
        loaded
            .components
            .ids()
            .map(|id| id.raw())
            .collect::<Vec<_>>(),
        component_ids
    );
}

/// ★ The allocation counter comes back even after a deletion.
///
/// If the counter were levelled, **an ID that comes back through undo would collide with a newly added one.**
#[test]
fn the_id_counter_survives_a_deletion() {
    let dir = scratch("counter");
    let mut board = a_board();
    let ids: Vec<_> = board.tracks.ids().collect();
    let before = board.tracks.next_raw();
    board.tracks.remove(*ids.last().expect("there is a track"));
    assert_eq!(
        board.tracks.next_raw(),
        before,
        "a deletion does not wind the counter back"
    );

    save(&dir, &board);
    let loaded = read(&dir).expect("readable").board;
    assert_eq!(loaded.tracks.next_raw(), before);

    // The next thing added does not reuse the ID of the removed one
    let mut fresh = loaded;
    let id = fresh.tracks.insert(Track::segment(
        p("0", "0"),
        p("1", "0"),
        mmv("0.2"),
        CopperLayer(0),
    ));
    assert!(!ids.contains(&id), "a removed ID was reused: {id}");
}

// ── Footprints are held by reference ──────────────────

/// ★ Placement does not hold the shape of a footprint. **Only a reference.**
#[test]
fn placement_refers_to_footprints_instead_of_embedding_them() {
    let dir = scratch("by-reference");
    save(&dir, &a_board());

    let placement = std::fs::read_to_string(dir.join(PLACEMENT)).expect("placement");
    assert!(placement.contains("\"library\": \"kicad\""), "{placement}");
    assert!(placement.contains("\"name\": \"C_0201_0603Metric\""));
    // The pad shapes do not appear on the placement side
    assert!(
        !placement.contains("pads"),
        "the footprint itself is embedded in the placement"
    );

    // The footprints themselves are under library/
    assert!(dir.join("library/kicad/C_0201_0603Metric.json").is_file());
    assert!(dir.join("library/local/TESTPAD.json").is_file());
}

/// Even when two components use the same footprint, it is stored once.
#[test]
fn same_named_stencil_variants_survive_two_saves() {
    let dir = scratch("variants");
    let mut b = a_board();
    let mut variant = b.footprints.values().next().unwrap().clone();
    variant.pads[0].no_paste = true;
    let id = b.add_footprint(variant);
    b.add_component(Component::new("XX1", id, Point::ORIGIN));
    for _ in 0..2 {
        save(&dir, &b);
    }
    let loaded = read(&dir).unwrap().board;
    assert_eq!(loaded.footprints.len(), 3);
    assert!(
        loaded
            .footprint_of(loaded.component_by_reference("XX1").unwrap().1)
            .unwrap()
            .pads[0]
            .no_paste
    );
}

#[test]
fn one_footprint_is_stored_once_however_many_components_use_it() {
    let dir = scratch("shared");
    save(&dir, &a_board());
    let files: Vec<_> = std::fs::read_dir(dir.join("library/kicad"))
        .expect("kicad library")
        .filter_map(Result::ok)
        .collect();
    assert_eq!(files.len(), 1);

    let loaded = read(&dir).expect("readable").board;
    assert_eq!(
        loaded.footprints.len(),
        2,
        "one from kicad and one from local"
    );
    // C1 and C2 point at the same footprint
    let ids: Vec<_> = loaded
        .components
        .values()
        .filter(|c| c.reference.starts_with('C'))
        .map(|c| c.footprint)
        .collect();
    assert_eq!(ids[0], ids[1]);
}

/// The reference round-trips. **It does not turn into a different library on the next save.**
#[test]
fn the_reference_itself_round_trips() {
    let dir = scratch("ref-round-trip");
    save(&dir, &a_board());
    let loaded = read(&dir).expect("readable").board;

    let from_library = loaded
        .footprints
        .values()
        .find(|f| f.name == "C0201")
        .expect("present");
    assert_eq!(
        from_library.origin,
        Some(FootprintRef::new("kicad", "C_0201_0603Metric")),
        "the reference changed"
    );

    // One authored from dimensions goes into the project's own library
    let local = loaded
        .footprints
        .values()
        .find(|f| f.name == "TESTPAD")
        .expect("present");
    assert_eq!(
        local.origin,
        Some(FootprintRef::new(LOCAL_LIBRARY, "TESTPAD")),
        "saving adopts it into this project's library"
    );
}

/// ★ A change on the library side is noticed. **But loading does not stop.**
#[test]
fn a_footprint_changed_in_the_library_is_reported_but_still_loads() {
    let dir = scratch("drift");
    save(&dir, &a_board());

    // Swap out only the footprint in the library (remove one pad)
    let path = dir.join("library/kicad/C_0201_0603Metric.json");
    let mut footprint: Footprint =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("parses");
    footprint.pads.pop();
    let text = serde_json::to_string_pretty(&footprint).expect("writable") + "\n";
    std::fs::write(&path, &text).expect("writable");
    // Bring the digest in project.json in line as well (otherwise it is rejected as a corrupted file)
    let project_path = dir.join(PROJECT);
    let mut project: ProjectFile =
        serde_json::from_str(&std::fs::read_to_string(&project_path).expect("readable"))
            .expect("parses");
    project.digests.insert(
        "library/kicad/C_0201_0603Metric.json".into(),
        digest_of(&text),
    );
    std::fs::write(
        &project_path,
        serde_json::to_string_pretty(&project).expect("writable") + "\n",
    )
    .expect("writable");

    let loaded = read(&dir).expect("readable despite the drift");
    assert_eq!(loaded.drifted.len(), 1, "the drift was missed");
    assert_eq!(loaded.drifted[0].reference.library, "kicad");
    assert!(loaded.drifted[0].to_string().contains("record"));
    // What was read has the shape from after the swap
    let footprint = loaded
        .board
        .footprints
        .values()
        .find(|f| f.name == "C0201")
        .expect("present");
    assert_eq!(footprint.pads.len(), 1);
}

#[test]
fn a_missing_footprint_names_the_component_that_wanted_it() {
    let dir = scratch("missing-footprint");
    save(&dir, &a_board());
    std::fs::remove_file(dir.join("library/kicad/C_0201_0603Metric.json")).expect("removable");

    let error = read(&dir).expect_err("must not be readable");
    let text = error.to_string();
    assert!(text.contains("kicad:C_0201_0603Metric"), "{text}");
    assert!(text.contains("C1") || text.contains("C2"), "{text}");
}

// ── The person's work and the machine's work are split ────────────────

/// ★ What is protected and what may be regenerated go into separate files.
#[test]
fn human_work_and_machine_work_land_in_separate_files() {
    let dir = scratch("split");
    save(&dir, &a_board());

    let locked: RoutingFile =
        serde_json::from_str(&std::fs::read_to_string(dir.join(ROUTING_LOCKED)).expect("readable"))
            .expect("parses");
    let auto: RoutingFile =
        serde_json::from_str(&std::fs::read_to_string(dir.join(ROUTING_AUTO)).expect("readable"))
            .expect("parses");

    assert_eq!(
        locked.tracks.len(),
        2,
        "one a person drew + one that was locked"
    );
    assert_eq!(auto.tracks.len(), 1);
    assert_eq!(auto.vias.len(), 1, "the machine's via is on the auto side");
    assert!(locked.vias.is_empty());

    // The locked machine track is not mixed into auto
    assert!(
        locked
            .tracks
            .iter()
            .any(|e| e.value.provenance.locked && e.value.provenance.author == Author::AutoRoute),
        "the locked machine copper is not on the locked side"
    );
}

/// Discarding `auto` leaves only the person's work.
#[test]
fn dropping_the_auto_files_leaves_exactly_the_human_work() {
    let dir = scratch("drop-auto");
    save(&dir, &a_board());
    for name in [ROUTING_AUTO, ZONES_AUTO] {
        std::fs::remove_file(dir.join(name)).expect("removable");
    }
    // The digest record remains, but with no file there is nothing to check it against
    let loaded = read(&dir).expect("readable").board;
    assert_eq!(
        loaded.tracks.len(),
        2,
        "only the copper a person drew remains"
    );
    assert!(loaded.vias.is_empty());
    assert!(
        loaded
            .tracks
            .values()
            .all(|t| !t.provenance.is_regenerable()),
        "copper that may be regenerated is still there"
    );
    // The netlist and the placement are untouched
    assert_eq!(loaded.components.len(), 3);
    assert_eq!(loaded.netlist.len(), 2);
}

// ── A broken file is never read silently ──────────────

/// ★ A file edited by hand is noticed.
#[test]
fn a_hand_edited_file_is_refused_with_its_name() {
    let dir = scratch("tampered");
    save(&dir, &a_board());
    let path = dir.join(NETLIST);
    let text = std::fs::read_to_string(&path).expect("readable");
    std::fs::write(&path, text.replace("GND", "GNDX")).expect("writable");

    let error = read(&dir).expect_err("must not be readable");
    let message = error.to_string();
    assert!(message.contains(NETLIST), "{message}");
    assert!(
        message.contains("differs from when it was saved"),
        "{message}"
    );
}

#[test]
fn a_newer_format_version_is_refused_instead_of_half_read() {
    let dir = scratch("future");
    save(&dir, &a_board());
    let path = dir.join(PROJECT);
    let text = std::fs::read_to_string(&path).expect("readable");
    std::fs::write(
        &path,
        text.replace("\"format_version\": 1", "\"format_version\": 99"),
    )
    .expect("writable");

    let error = read(&dir).expect_err("must not be readable");
    assert!(matches!(
        error,
        ProjectError::UnsupportedVersion { found: 99 }
    ));
}

#[test]
fn a_directory_that_is_not_a_project_is_not_mistaken_for_one() {
    let dir = scratch("not-a-project");
    std::fs::create_dir_all(&dir).expect("creatable");
    assert!(!is_project(&dir));
    save(&dir, &a_board());
    assert!(is_project(&dir));
}

/// A file `project.json` holds no digest for is refused by name, not read unchecked.
#[test]
fn a_file_without_a_digest_record_is_refused() {
    let dir = scratch("unrecorded");
    save(&dir, &a_board());
    let path = dir.join(PROJECT);
    let mut project: ProjectFile =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("parses");
    assert!(project.digests.remove(RULES).is_some());
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&project).expect("writable") + "\n",
    )
    .expect("writable");

    let error = read(&dir).expect_err("must not be readable");
    assert!(
        matches!(&error, ProjectError::Unrecorded { path } if path == RULES),
        "{error}"
    );
}

/// The settings files are part of the format: a project without one is incomplete.
#[test]
fn a_project_missing_a_settings_file_is_refused() {
    for name in [RULES, CHECKS] {
        let dir = scratch(&format!("missing-{name}"));
        save(&dir, &a_board());
        std::fs::remove_file(dir.join(name)).expect("removable");
        let error = read(&dir).expect_err("must not be readable");
        assert!(error.to_string().contains(name), "{error}");
    }
}

// ── Check settings ────────────────────────────

/// ★ The decision to ignore a check is still there after saving and reading back.
///
/// **If it were lost, the person would dismiss the same warning every time and would eventually stop looking at the checks.**
#[test]
fn the_check_settings_survive_the_round_trip() {
    use copperweft_circuit::Check;
    use copperweft_rules::Severity;

    let dir = scratch("settings");
    let settings = Settings {
        erc: copperweft_circuit::ErcOptions::default()
            .with(Check::DanglingNet, Severity::Ignore)
            .with(Check::UndrivenInput, Severity::Error),
        ..Settings::default()
    };
    save_all(&dir, &a_board(), &settings, &Schematic::default());

    let loaded = read(&dir).expect("readable");
    assert_eq!(loaded.settings, settings);
    // The spelling is the name of the check itself. **A person can read and edit it.**
    let text = std::fs::read_to_string(dir.join(CHECKS)).expect("checks.json");
    assert!(text.contains("dangling_net"), "{text}");
    assert!(text.contains("ignore"), "{text}");
}

/// Without settings written, the defaults.
#[test]
fn writing_without_settings_stores_the_defaults() {
    let dir = scratch("settings-default");
    save(&dir, &a_board());
    assert_eq!(read(&dir).expect("readable").settings, Settings::default());
}

/// The settings file is protected by a digest too.
#[test]
fn a_hand_edited_settings_file_is_refused() {
    let dir = scratch("settings-tampered");
    save(&dir, &a_board());
    let path = dir.join(CHECKS);
    let text = std::fs::read_to_string(&path).expect("readable");
    std::fs::write(&path, text.replace("warning", "ignore")).expect("writable");

    let error = read(&dir).expect_err("must not be readable");
    assert!(error.to_string().contains(CHECKS), "{error}");
}

/// ★ The design rules are still there after saving and reading back.
///
/// **If they were not saved, a clearance fixed on screen would be lost on restart.**
#[test]
fn the_design_rules_survive_the_round_trip() {
    use copperweft_rules::{Bounds, Constraint, NetClass, StoredRule, StoredRules};

    let dir = scratch("rules");
    let mut rules = StoredRules {
        default_class: NetClass::new(copperweft_rules::DEFAULT_CLASS)
            .with_clearance(mmv("0.11"))
            .with_track_width(mmv("0.13"))
            .with_via(mmv("0.4"), mmv("0.2")),
        ..StoredRules::default()
    };
    // The exceptions a person wrote are carried along as well
    rules.rules.push(StoredRule {
        name: "under_the_shield".into(),
        constraint: Constraint::Clearance(Bounds::min(mmv("0.09"))),
        condition: "A.insideArea('SHIELD')".into(),
        layers: copperweft_rules::LayerScope::All,
        severity: copperweft_rules::Severity::Error,
    });

    let settings = Settings {
        rules: rules.clone(),
        ..Settings::default()
    };
    save_all(&dir, &a_board(), &settings, &Schematic::default());
    let loaded = read(&dir).expect("readable");
    assert_eq!(loaded.settings.rules, rules);

    // It is stored in a form a person can read and edit
    let text = std::fs::read_to_string(dir.join(RULES)).expect("rules.json");
    assert!(text.contains("0.11mm"), "{text}");
    assert!(text.contains("A.insideArea('SHIELD')"), "{text}");
}

/// ★ The same rule set can be rebuilt from the saved inputs.
///
/// **The derived result is not saved, so if this breaks the settings are lost.**
#[test]
fn the_stored_rules_rebuild_the_same_rule_set() {
    use copperweft_model::NetRole;
    use copperweft_rules::StoredRules;

    let dir = scratch("rules-resolve");
    let mut netlist = a_board().netlist.clone();
    netlist.add(copperweft_model::Net::new("ANT").with_role(NetRole::Rf));

    let stored = StoredRules::default();
    let before = stored.resolve(&netlist).expect("can be built");

    save_all(
        &dir,
        &a_board(),
        &Settings {
            rules: stored,
            ..Settings::default()
        },
        &Schematic::default(),
    );
    let after = read(&dir)
        .expect("readable")
        .settings
        .rules
        .resolve(&netlist)
        .expect("can be built");

    assert_eq!(after, before);
    // The class derived from the role is back
    assert_eq!(after.net_classes.class_of("ANT"), "RF_50R");
}

/// The design rules and the check settings are separate files. **Editing one produces no diff in the other.**
#[test]
fn the_rules_and_the_check_settings_live_in_separate_files() {
    use copperweft_rules::{NetClass, StoredRules};

    let base = scratch("split-a");
    let tuned = scratch("split-b");
    save(&base, &a_board());
    save_all(
        &tuned,
        &a_board(),
        &Settings {
            rules: StoredRules {
                default_class: NetClass::new(copperweft_rules::DEFAULT_CLASS)
                    .with_clearance(mmv("0.2"))
                    .with_track_width(mmv("0.2"))
                    .with_via(mmv("0.5"), mmv("0.3")),
                ..StoredRules::default()
            },
            ..Settings::default()
        },
        &Schematic::default(),
    );

    assert_ne!(
        std::fs::read_to_string(base.join(RULES)).expect(RULES),
        std::fs::read_to_string(tuned.join(RULES)).expect(RULES),
        "the rules did not change"
    );
    assert_eq!(
        std::fs::read_to_string(base.join(CHECKS)).expect(CHECKS),
        std::fs::read_to_string(tuned.join(CHECKS)).expect(CHECKS),
        "editing the rules produced a diff in the ERC settings"
    );
}

/// Changing a setting does not move the contents of the design data. **No diffs get mixed in.**
#[test]
fn changing_a_setting_leaves_the_design_files_alone() {
    use copperweft_circuit::Check;
    use copperweft_rules::Severity;

    let plain = scratch("settings-diff-a");
    let tuned = scratch("settings-diff-b");
    save(&plain, &a_board());
    save_all(
        &tuned,
        &a_board(),
        &Settings {
            erc: copperweft_circuit::ErcOptions::default()
                .with(Check::DanglingNet, Severity::Ignore),
            ..Settings::default()
        },
        &Schematic::default(),
    );

    for name in [
        PLACEMENT,
        NETLIST,
        ROUTING_LOCKED,
        ZONES_LOCKED,
        LIBRARY_MANIFEST,
    ] {
        let a = std::fs::read_to_string(plain.join(name)).expect(name);
        let b = std::fs::read_to_string(tuned.join(name)).expect(name);
        assert_eq!(a, b, "{name} moved when a setting changed");
    }
    // Only the settings file changes, and project.json, which holds its fingerprint
    assert_ne!(
        std::fs::read_to_string(plain.join(CHECKS)).expect(CHECKS),
        std::fs::read_to_string(tuned.join(CHECKS)).expect(CHECKS)
    );
}

#[test]
fn an_empty_board_round_trips() {
    let dir = scratch("empty");
    let board = Board::new();
    save(&dir, &board);
    assert_eq!(read(&dir).expect("readable").board, board);
}

/// ★ Even the zone fills come back.
///
/// **The zones of an imported board cannot be regenerated** (how the original tool filled them is unknown).
/// Dropping this would make "reading gives the same thing" untrue.
#[test]
fn the_zone_fill_comes_back() {
    let dir = scratch("fill");
    let mut board = a_board();
    let poured = vec![copperweft_geom::Polygon::new(Contour::from_aabb(
        Aabb::from_corners(p("1", "8"), p("19", "9")),
    ))];
    for (_, zone) in board.zones.iter_mut() {
        zone.filled = Some(poured.clone());
    }
    save(&dir, &board);
    let loaded = read(&dir).expect("readable").board;
    assert!(
        loaded
            .zones
            .values()
            .all(|z| z.filled.as_ref() == Some(&poured)),
        "the fill was dropped"
    );
    assert_eq!(
        loaded,
        adopted(&board),
        "everything comes back, zones included"
    );
}

/// Connectivity ownership is saved. **Dropping it would make the router grow tracks onto a hand-drawn antenna.**
#[test]
fn the_connectivity_ownership_survives() {
    let dir = scratch("ownership");
    save(&dir, &a_board());
    let loaded = read(&dir).expect("readable").board;
    let (_, gnd) = loaded.netlist.find_by_name("GND").expect("GND");
    assert_eq!(gnd.manually_connected_pins().count(), 1);
    assert_eq!(
        gnd.connectivity_of(gnd.find_pin(&PinRef::new("C2", "1")).expect("C2.1")),
        ConnectivityOwnership::Manual
    );
}

/// Provenance is saved too. **Dropping it would make automatic generation regenerate the person's copper.**
#[test]
fn provenance_survives() {
    let dir = scratch("provenance");
    save(&dir, &a_board());
    let loaded = read(&dir).expect("readable").board;
    assert_eq!(
        loaded
            .tracks
            .values()
            .filter(|t| t.provenance.is_protected())
            .count(),
        2
    );
    assert_eq!(
        loaded
            .components
            .values()
            .filter(|c| c.provenance.author == Author::Human)
            .count(),
        1
    );
}

/// The catalogue of the sourcing information round-trips too. It becomes the key when parts are managed outside.
#[test]
fn the_part_catalog_reference_survives() {
    let dir = scratch("catalog");
    save(&dir, &a_board());
    let loaded = read(&dir).expect("readable").board;
    let c1 = loaded
        .components
        .values()
        .find(|c| c.reference == "C1")
        .expect("C1");
    let sourcing = c1.sourcing.as_ref().expect("sourcing");
    assert_eq!(sourcing.catalog.as_deref(), Some("mouser"));
    assert_eq!(sourcing.mpn.as_deref(), Some("GJM0335C1HR30WB01D"));
}

#[test]
fn every_file_is_text_that_ends_with_a_newline() {
    let dir = scratch("newline");
    save(&dir, &a_board());
    for name in [
        PROJECT,
        PLACEMENT,
        NETLIST,
        ROUTING_LOCKED,
        ROUTING_AUTO,
        ZONES_LOCKED,
        ZONES_AUTO,
        KEEPOUTS,
    ] {
        let text = std::fs::read_to_string(dir.join(name)).expect(name);
        assert!(text.ends_with('\n'), "{name} does not end with a newline");
    }
}

// ── Schematic ─────────────────────────────────

fn a_schematic() -> Schematic {
    use copperweft_model::{Placed, SymbolInstance};
    Schematic {
        symbols: vec![
            SymbolInstance::new("U1", "NRF54L15", p("50.8", "-25.4")).in_block("MCU"),
            // One a person moved and rotated. **If who placed it were lost, the next auto-placement would move it.**
            SymbolInstance::new("C1", "C", p("30.48", "-12.7"))
                .rotated(Angle::DEG_270)
                .in_block("MCU")
                .placed_by(Placed::Human),
        ],
    }
}

/// ★ Where things sit in the schematic round-trips: position, orientation, block, and who placed it.
#[test]
fn the_schematic_survives_the_round_trip() {
    let dir = scratch("schematic");
    let schematic = a_schematic();
    save_all(&dir, &a_board(), &Settings::default(), &schematic);
    let loaded = read(&dir).expect("readable");
    assert_eq!(loaded.schematic, schematic);
    assert_eq!(
        loaded.board,
        adopted(&a_board()),
        "the board does not change"
    );
    assert!(loaded.drifted.is_empty());

    let text = std::fs::read_to_string(dir.join(SCHEMATIC)).expect(SCHEMATIC);
    assert!(text.ends_with('\n'));
    // Wires are not saved. The netlist holds the connections.
    assert!(!text.contains("wire"), "{text}");
}

/// A board with no schematic drawn is a complete project: no file is written for it,
/// and it opens without a warning.
#[test]
fn a_project_with_an_empty_schematic_has_no_schematic_file() {
    let dir = scratch("no-schematic");
    save(&dir, &a_board());
    assert!(
        !dir.join(SCHEMATIC).exists(),
        "an empty schematic is not written"
    );
    let loaded = read(&dir).expect("readable");
    assert!(loaded.schematic.is_empty());
    assert!(loaded.drifted.is_empty(), "a drift warning appeared");
}

/// After saving with every component removed, the previous schematic does not come back.
#[test]
fn saving_an_empty_schematic_removes_the_old_file() {
    let dir = scratch("schematic-cleared");
    save_all(&dir, &a_board(), &Settings::default(), &a_schematic());
    assert!(dir.join(SCHEMATIC).exists());
    save_all(
        &dir,
        &a_board(),
        &Settings::default(),
        &Schematic::default(),
    );
    assert!(!dir.join(SCHEMATIC).exists());
    assert!(read(&dir).expect("readable").schematic.is_empty());
}

/// A schematic rewritten by hand is refused by name, like the other files.
#[test]
fn a_hand_edited_schematic_is_refused() {
    let dir = scratch("schematic-edited");
    save_all(&dir, &a_board(), &Settings::default(), &a_schematic());
    let path = dir.join(SCHEMATIC);
    let text = std::fs::read_to_string(&path).expect("readable");
    std::fs::write(&path, text.replace("U1", "U9")).expect("writable");

    let error = read(&dir).expect_err("must not be readable");
    assert!(error.to_string().contains(SCHEMATIC), "{error}");
}

// ── The stackup ───────────────────────────────────────────

/// The number of layers belongs to the project: a six-layer board is still a
/// six-layer board after being closed and opened.
#[test]
fn the_stackup_survives_the_round_trip() {
    for layers in [1u8, 2, 6, 12] {
        let dir = scratch(&format!("stackup-{layers}"));
        let mut board = a_board();
        board.stackup = copperweft_model::Stackup::standard(layers);
        save(&dir, &board);
        let loaded = read(&dir).expect("readable");
        assert_eq!(loaded.board.stackup, board.stackup, "{layers} layers");
        assert_eq!(loaded.board.stackup.copper_count(), layers);
    }
}

/// The 3D model a footprint refers to is part of the footprint: it is saved
/// with it, and the file of a footprint without one does not mention models.
#[test]
fn the_model_reference_of_a_footprint_survives_the_round_trip() {
    use copperweft_model::ModelRef;

    let dir = scratch("model-ref");
    let mut board = a_board();
    let models = vec![
        ModelRef::new("${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0201_0603Metric.step"),
        ModelRef {
            offset: [0.1, -0.2, 0.05],
            scale: [1.0, 1.0, 1.5],
            rotate: [0.0, 0.0, -90.0],
            ..ModelRef::new("models/shield.step")
        },
    ];
    for (_, footprint) in board.footprints.iter_mut() {
        if footprint.name == "C0201" {
            footprint.models.clone_from(&models);
        }
    }
    save(&dir, &board);
    let loaded = read(&dir).expect("readable").board;
    let of = |name: &str| {
        loaded
            .footprints
            .values()
            .find(|footprint| footprint.name == name)
            .expect("present")
            .models
            .clone()
    };
    assert_eq!(of("C0201"), models);
    assert!(of("TESTPAD").is_empty());
    // The file of a footprint with no model does not mention models at all
    let stored =
        std::fs::read_to_string(dir.join("library").join(LOCAL_LIBRARY).join("TESTPAD.json"))
            .expect("the footprint file");
    assert!(!stored.contains("models"), "{stored}");
}

#[test]
fn late_save_failure_restores_board_schematic_and_app_state() {
    let dir = scratch("rollback");
    let original = a_board();
    let drawing = a_schematic();
    let settings = Settings::default();
    let first = Project {
        board: &original,
        symbols: &[],
        schematic: &drawing,
        settings: &settings,
    };
    write_with_state(&dir, &first, &"before", &1).unwrap();
    let changed = Project {
        board: &Board::new(),
        schematic: &Schematic::default(),
        ..first
    };
    let note = dir.join("notes.txt");
    std::fs::write(&note, "unmanaged").unwrap();
    // A directory cannot be replaced with a file. This fails the final
    // rename, after both the optional deletion and revision update.
    let backup = dir.join(".cwft-previous.json");
    std::fs::create_dir(&backup).unwrap();
    assert!(write_with_state(&dir, &changed, &"after", &2).is_err());
    let loaded = read(&dir).unwrap();
    assert_eq!(loaded.board, adopted(&original));
    assert_eq!(loaded.schematic, drawing);
    assert_eq!(
        std::fs::read_to_string(dir.join("revision.json")).unwrap(),
        "1\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("workflow.json")).unwrap(),
        "\"before\"\n"
    );
    std::fs::remove_dir(&backup).unwrap();
    write_with_state(&dir, &changed, &"after", &2).unwrap();
    assert!(read(&dir).unwrap().schematic.is_empty());
    assert_eq!(std::fs::read_to_string(note).unwrap(), "unmanaged");
    let undo: BTreeMap<String, Option<String>> = read_json(&dir, ".cwft-previous.json").unwrap();
    assert_eq!(undo["revision.json"].as_deref(), Some("1\n"));
    assert!(undo[SCHEMATIC].is_some());
}

#[test]
fn read_only_keepouts_leave_the_previous_project_readable() {
    let dir = scratch("readonly-keepouts");
    let original = a_board();
    save(&dir, &original);
    let path = dir.join(KEEPOUTS);
    let permissions = std::fs::metadata(&path).unwrap().permissions();
    let mut locked = permissions.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&path, locked).unwrap();
    // Unchanged read-only files do not prevent updates elsewhere.
    let mut changed = Board::new();
    save(&dir, &changed);
    let before = read(&dir).unwrap().board;
    changed.keepouts.insert(copperweft_model::Keepout::antenna(
        "A",
        original.outline[0].clone(),
    ));
    changed.outline = original.outline.clone();
    let result = write(
        &dir,
        &Project {
            board: &changed,
            symbols: &[],
            schematic: &Schematic::default(),
            settings: &Settings::default(),
        },
    );
    std::fs::set_permissions(&path, permissions).unwrap();
    assert!(result.is_err());
    assert_eq!(read(&dir).unwrap().board, before);
    assert!(!dir.join(".cwft-saving").exists());
}
