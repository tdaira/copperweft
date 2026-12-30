//! The files the commands read, and what the commands say back about them.
//!
//! A file is written by an assistant from the guide, so a mistake in it must be
//! refused aloud: a field the command does not know (a misspelt one is otherwise
//! dropped without a word), and a reply handed back where a file was expected.
//! What a command answers must be the state of the board, in the names the other
//! commands take.

use super::example::*;
use super::*;
use crate::antenna::AntennaSpec;
use crate::board_tools::{OutlineSpec, SHAPED, ZoneSpec};
use crate::circuit::CircuitSpec;
use crate::keepouts::KeepoutsSpec;
use crate::layout::{PlacementSpec, RulesSpec};
use copperweft_geom::{Aabb, Contour};
use copperweft_library::{FootprintSheet, Part, PartSpec, SymbolSpec};
use copperweft_model::{CopperLayer, Provenance, Zone};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

fn text_of(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|why| panic!("{}: {why}", path.display()))
}

fn reads<T: serde::de::DeserializeOwned>(path: &Path) {
    serde_json::from_str::<T>(&text_of(path))
        .unwrap_or_else(|why| panic!("{}: {why}", path.display()));
}

fn each_json(dir: &Path, mut check: impl FnMut(&Path)) -> usize {
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap_or_else(|why| panic!("{}: {why}", dir.display())) {
        let path = entry.expect("an entry").path();
        if path.extension().is_some_and(|ext| ext == "json") {
            check(&path);
            seen += 1;
        }
    }
    seen
}

/// Writes `value` beside the project and returns where.
fn written(project: &Path, name: &str, value: &Value) -> String {
    let path = project.with_file_name(name);
    std::fs::write(&path, value.to_string()).expect("it writes");
    path.display().to_string()
}

/// ★ Every file of every example is read by the command it is for, with
/// nothing in it the command does not know.
#[test]
fn the_files_of_the_examples_hold_only_known_fields() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for name in ["nrf54l15-flash-ifa", "loop-logger", "pattern-player"] {
        let root = examples.join(name);
        CircuitSpec::read(&text_of(&root.join("circuit.json")))
            .unwrap_or_else(|why| panic!("{name}/circuit.json: {why}"));
        reads::<PlacementSpec>(&root.join("placement.json"));
        reads::<RulesSpec>(&root.join("rules.json"));
        if root.join("antenna.json").exists() {
            reads::<AntennaSpec>(&root.join("antenna.json"));
        }
        let sources = root.join("library-src");
        let footprints = each_json(&sources.join("footprints"), reads::<FootprintSheet>);
        let symbols = each_json(&sources.join("symbols"), reads::<SymbolSpec>);
        let parts = each_json(&sources.join("parts"), reads::<PartSpec>);
        assert!(
            footprints > 0 && symbols > 0 && parts > 0,
            "{name}: nothing was read"
        );
    }
}

/// ★ Every JSON example in the guide is read by the command it describes.
#[test]
fn the_examples_in_the_guide_hold_only_known_fields() {
    let mut kinds = BTreeSet::new();
    let texts = std::iter::once(crate::ai::GUIDE).chain(crate::ai::TOPICS.iter().map(|one| one.1));
    for text in texts {
        // The odd pieces are inside a ```json fence
        for block in text
            .split("```")
            .skip(1)
            .step_by(2)
            .filter_map(|block| block.strip_prefix("json"))
        {
            for value in serde_json::Deserializer::from_str(block).into_iter::<Value>() {
                let value = value.unwrap_or_else(|why| panic!("{why}:\n{block}"));
                let has = |key: &str| value.get(key).is_some();
                let read = |kind: &'static str, read: Result<(), String>| {
                    read.unwrap_or_else(|why| panic!("{kind}: {why}:\n{value}"));
                    kind
                };
                fn strict<T: serde::de::DeserializeOwned>(value: &Value) -> Result<(), String> {
                    serde_json::from_value::<T>(value.clone())
                        .map(|_| ())
                        .map_err(|why| why.to_string())
                }
                let kind = if has("kind") {
                    read("footprint", strict::<FootprintSheet>(&value))
                } else if has("reference_prefix") {
                    read("symbol", strict::<SymbolSpec>(&value))
                } else if has("mpn") {
                    read("part", strict::<PartSpec>(&value))
                } else if has("keepouts") {
                    read("keepouts", strict::<KeepoutsSpec>(&value))
                } else if has("edge") {
                    read("antenna", strict::<AntennaSpec>(&value))
                } else if has("net") {
                    read("zone", strict::<ZoneSpec>(&value))
                } else if has("clearance") {
                    read("rules", strict::<RulesSpec>(&value))
                } else if value["parts"][0].get("x").is_some() {
                    read("placement", strict::<PlacementSpec>(&value))
                } else if has("parts") {
                    read("circuit", CircuitSpec::read(&value.to_string()).map(|_| ()))
                } else if has("width") || has("points") {
                    read("outline", strict::<OutlineSpec>(&value))
                } else {
                    panic!("an example no command reads:\n{value}")
                };
                kinds.insert(kind);
            }
        }
    }
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        [
            "antenna",
            "circuit",
            "footprint",
            "keepouts",
            "outline",
            "part",
            "placement",
            "rules",
            "symbol",
            "zone"
        ],
        "an example is missing from the guide, or was not recognised"
    );
}

/// ★ A field the command does not know is refused by name, not dropped: a
/// misspelt `rotation` would otherwise place the part unrotated without a word.
#[test]
fn a_field_no_command_knows_is_refused() {
    fn refused<T: serde::de::DeserializeOwned>(right: Value, at: &str, wrong: &str) {
        serde_json::from_value::<T>(right.clone())
            .unwrap_or_else(|why| panic!("the file as it should be: {why}: {right}"));
        let mut file = right;
        let inside = if at.is_empty() {
            &mut file
        } else {
            file.pointer_mut(at).expect("the place")
        };
        inside[wrong] = json!(1);
        let why = serde_json::from_value::<T>(file.clone())
            .err()
            .unwrap_or_else(|| panic!("`{wrong}` was accepted: {file}"))
            .to_string();
        assert!(
            why.contains("unknown field") && why.contains(wrong),
            "{why}"
        );
    }

    let circuit = json!({
        "parts": [{ "ref": "R1", "part": "R-10K" }],
        "nets": [{ "name": "N1", "pins": ["R1.1"] }],
    });
    refused::<CircuitSpec>(circuit.clone(), "", "net");
    refused::<CircuitSpec>(circuit.clone(), "/parts/0", "val");
    refused::<CircuitSpec>(circuit, "/nets/0", "byhand");

    let placement = json!({ "parts": [{ "ref": "R1", "x": "1mm", "y": "2mm", "rotation": 90 }] });
    refused::<PlacementSpec>(placement.clone(), "", "part");
    refused::<PlacementSpec>(placement, "/parts/0", "rotate");

    refused::<RulesSpec>(json!({ "clearance": "0.2mm" }), "", "track");

    refused::<OutlineSpec>(json!({ "width": "40mm", "height": "30mm" }), "", "radius");
    let zone = json!({ "net": "GND", "layers": [1], "x": "0mm", "y": "0mm",
                       "width": "4mm", "height": "4mm" });
    refused::<ZoneSpec>(zone, "", "layer");
    let keepouts = json!({ "keepouts": [{ "name": "K", "x": "0mm", "y": "0mm", "width": "4mm",
                                          "height": "4mm", "forbid": ["via"] }] });
    refused::<KeepoutsSpec>(keepouts.clone(), "", "keepout");
    refused::<KeepoutsSpec>(keepouts, "/keepouts/0", "layer");

    let antenna = json!({
        "edge": "left", "strip": "7mm", "short_at": "-6mm", "height": "5mm", "length": "20mm",
        "feed_gap": "2mm", "width": "1mm", "feed_to": "C1.1", "feed_width": "0.3mm",
        "source": "a table",
    });
    refused::<AntennaSpec>(antenna, "", "vias");

    refused::<FootprintSheet>(json!({ "kind": "chip", "size": "0402" }), "", "model");
    let pads = json!({ "kind": "pads", "pads": [
        { "name": "1", "x": "0mm", "y": "0mm", "width": "1mm", "height": "1mm" } ] });
    refused::<FootprintSheet>(pads.clone(), "", "courtyards");
    refused::<FootprintSheet>(pads, "/pads/0", "hole");
    // The models written beside the dimensions are still read
    let with_models: FootprintSheet = serde_json::from_value(
        json!({ "kind": "chip", "size": "0402", "models": [{ "path": "a.step" }] }),
    )
    .expect("the models");
    assert_eq!(with_models.models.len(), 1);

    let symbol = json!({ "name": "S", "reference_prefix": "U",
                         "pins": [{ "number": "1", "name": "A" }] });
    refused::<SymbolSpec>(symbol.clone(), "", "prefix");
    refused::<SymbolSpec>(symbol, "/pins/0", "kind");

    let part = json!({
        "mpn": "R-10K", "symbol": "R", "footprint": "R_0402",
        "origin": { "kind": "authored", "by": "a person" },
        "evidence": [{ "page": 3, "note": "land pattern" }],
    });
    refused::<PartSpec>(part.clone(), "", "datashet");
    refused::<PartSpec>(part.clone(), "/origin", "from");
    refused::<PartSpec>(part.clone(), "/evidence/0", "figure");
    // The ledger is read as before: what a newer program added does not stop
    // an older one from opening the library
    let mut kept = part;
    kept["added_later"] = json!(1);
    serde_json::from_value::<Part>(kept).expect("the ledger's part");
}

/// ★ `lib put-part` refuses a file with a misspelt field, and files nothing.
#[test]
fn put_part_refuses_a_field_it_does_not_know() {
    let dir = scratch("put-part-strict")
        .parent()
        .expect("the folder")
        .to_owned();
    let library = dir.join("library").display().to_string();
    let lib = |file: &Path| {
        crate::cli::call(
            ["lib", "--library", &library, "put-part"]
                .into_iter()
                .map(str::to_owned)
                .chain([file.display().to_string()])
                .collect(),
        )
    };
    let wrong = dir.join("wrong.json");
    std::fs::write(
        &wrong,
        r#"{"mpn": "R-10K", "symbol": "R", "footprint": "R_0402", "datashet": "https://example.com/r.pdf",
            "origin": {"kind": "authored", "by": "a person"}}"#,
    )
    .expect("the file");
    let why = lib(&wrong).expect_err("refused");
    assert!(
        why[0].contains("unknown field") && why[0].contains("datashet"),
        "{why:?}"
    );
    let listed = crate::cli::call(
        ["lib", "--library", &library, "list"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    )
    .expect("the list");
    assert_eq!(
        listed["parts"],
        json!([]),
        "the part was filed all the same"
    );
}

/// ★ The reply of `circuit show` holds the circuit under `circuit`. Applied as
/// it is, it is refused and **the circuit stays**; the object inside applies and
/// changes nothing.
#[test]
fn the_reply_of_circuit_show_is_not_applied_as_a_circuit() {
    let project = with_circuit("show-apply");
    let shown = tool(&project, &["circuit", "show"]);
    assert!(shown["circuit"]["parts"].is_array(), "{shown}");

    let reply = written(&project, "shown.json", &shown);
    let why = try_tool(&project, &["circuit", "apply", &reply]).expect_err("it is not a circuit");
    assert!(why.join(" ").contains("under `circuit`"), "{why:?}");
    let nothing = written(&project, "nothing.json", &json!({ "nets": [] }));
    let why = try_tool(&project, &["circuit", "apply", &nothing]).expect_err("no parts");
    assert!(why.join(" ").contains("no `parts`"), "{why:?}");
    let app = App::open(Some(project.clone()), false);
    assert_eq!(app.board.components.len(), 28, "the circuit was deleted");
    assert_eq!(app.board.netlist.nets().count(), 24);

    let inside = written(&project, "inside.json", &shown["circuit"]);
    let result = tool(&project, &["circuit", "apply", &inside]);
    assert_eq!(count(&result, "parts"), 28, "{result}");
    assert_eq!(result["removed_parts"], json!([]), "{result}");
}

/// ★ Drawing the antenna reshapes the planes and nothing else: a zone of its
/// own shape, one a person drew and a locked one keep their outline.
#[test]
fn the_antenna_reshapes_only_the_planes() {
    let project = with_board("antenna-zones");
    let mut app = App::open(Some(project), false);
    let spec: AntennaSpec = serde_json::from_str(&text_of(&example().join("antenna.json")))
        .expect("the antenna of the example");
    let small = Contour::from_aabb(Aabb::from_corners(pt("2", "-7"), pt("10", "-1")));

    let island: ZoneSpec = serde_json::from_value(json!({
        "net": "VDD", "layers": [2], "x": "6mm", "y": "-4mm", "width": "8mm", "height": "6mm",
    }))
    .expect("the island");
    app.add_shaped_zone(&island).expect("the island");
    let ground = app.net_named("GND").expect("GND");
    let drawn = app.board.zones.insert(
        Zone::new(
            small.clone(),
            vec![CopperLayer(0)],
            Nm::new(200_000),
            Nm::new(150_000),
        )
        .with_net(ground)
        .with_provenance(Provenance::human()),
    );
    // The plane of layer 3 is cut down and locked; the plane of layer 4 is only cut down
    let plane_on = |app: &App, layer: u8| {
        app.board
            .zones
            .iter()
            .find(|(_, zone)| {
                zone.layers == [CopperLayer(layer - 1)]
                    && !zone.provenance.is_made_with(SHAPED)
                    && zone.provenance.author != Author::Human
            })
            .map(|(id, _)| *id)
            .expect("the plane")
    };
    let (kept, cut) = (plane_on(&app, 3), plane_on(&app, 4));
    let outline = |app: &App, id| app.board.zones.get(id).expect("the zone").outline.clone();
    let whole = outline(&app, plane_on(&app, 2));
    for (id, locked) in [(kept, true), (cut, false)] {
        let zone = app.board.zones.get_mut(id).expect("the plane");
        zone.outline = small.clone();
        zone.provenance.locked = locked;
    }

    app.draw_antenna(&spec).expect("the antenna again");
    let shaped = app
        .board
        .zones
        .values()
        .find(|zone| zone.provenance.is_made_with(SHAPED))
        .expect("the island");
    assert_eq!(
        shaped.outline.aabb(),
        small.aabb(),
        "the island became a plane"
    );
    assert_eq!(
        outline(&app, drawn),
        small,
        "the person's zone was reshaped"
    );
    assert_eq!(outline(&app, kept), small, "the locked plane was reshaped");
    assert_eq!(outline(&app, cut), whole, "the plane was not put back");
}

/// ★ A board without an outline is refused by `fab`, so `board check` names the
/// missing outline in `fab_blocked_by`: an empty list means the files can be written.
#[test]
fn a_missing_outline_is_named_among_what_blocks_the_files() {
    let project = scratch("fab-no-outline");
    tool(&project, &["page", "go", "layout"]);
    let blocked = |project: &Path| tool(project, &["board", "check"])["fab_blocked_by"].clone();
    assert_eq!(
        blocked(&project),
        json!([{ "rule": "outline", "count": 1 }])
    );
    let out = project.with_file_name("fab");
    let why = try_tool(&project, &["fab", &out.display().to_string()]).expect_err("no outline");
    assert!(why.join(" ").contains("no outline"), "{why:?}");
    assert!(!out.exists(), "something was written");

    tool(&project, &["board", "outline", "30", "30"]);
    assert_eq!(blocked(&project), json!([]));
    tool(&project, &["fab", &out.display().to_string()]);
}

/// ★ `fine_pitch` not written leaves the per-role rules as they are, `false`
/// puts the defaults back, and the reply says what is in force — not what the
/// file said.
#[test]
fn fine_pitch_is_left_alone_unless_written_and_can_be_undone() {
    let project = with_circuit("fine-pitch-rules");
    tool(&project, &["page", "go", "layout"]);
    let rules = |value: Value| {
        let path = written(&project, "rules.json", &value);
        tool(&project, &["board", "rules", &path])
    };
    let roles = || App::open(Some(project.clone()), false).rules.roles;
    let defaults = copperweft_rules::RolePolicy::default();

    assert_eq!(rules(json!({ "clearance": "0.2mm" }))["fine_pitch"], false);
    assert_eq!(roles(), defaults);

    assert_eq!(rules(json!({ "fine_pitch": true }))["fine_pitch"], true);
    let fine = roles();
    assert_ne!(fine, defaults);

    let reply = rules(json!({ "track_width": "0.2mm" }));
    assert_eq!(reply["fine_pitch"], true, "{reply}");
    assert_eq!(
        roles(),
        fine,
        "a file without it changed the per-role rules"
    );

    assert_eq!(rules(json!({ "fine_pitch": false }))["fine_pitch"], false);
    assert_eq!(roles(), defaults);
}

/// ★ With fine pitch in force, a new `clearance` reaches the per-role rules
/// without `"fine_pitch": true` being written again: they are capped at the
/// clearance, so they follow it. Without fine pitch they stay the defaults.
#[test]
fn the_fine_pitch_caps_follow_a_new_clearance() {
    use copperweft_model::NetRole;

    let project = with_circuit("fine-pitch-clearance");
    tool(&project, &["page", "go", "layout"]);
    let rules = |value: Value| {
        let path = written(&project, "rules.json", &value);
        tool(&project, &["board", "rules", &path])
    };
    let power = || {
        App::open(Some(project.clone()), false)
            .rules
            .roles
            .profile(NetRole::Power)
            .and_then(|profile| profile.clearance)
    };
    let default = power();

    rules(json!({ "clearance": "0.1mm" }));
    assert_eq!(power(), default, "the defaults moved without fine pitch");

    rules(json!({ "clearance": "0.15mm", "fine_pitch": true }));
    assert_eq!(power(), Some(mmv("0.15")));

    let reply = rules(json!({ "clearance": "0.1mm" }));
    assert_eq!(reply["fine_pitch"], true, "{reply}");
    assert_eq!(power(), Some(mmv("0.1")), "the caps kept the old clearance");
    assert_eq!(
        App::open(Some(project.clone()), false).rules.roles,
        crate::layout::fine_pitch_policy(mmv("0.1")),
    );

    // Wider again, up to what the role asks for by default and no further
    rules(json!({ "clearance": "0.5mm" }));
    assert_eq!(power(), default);
}

/// ★ The fabrication limits belong to the project: `board rules` sets the ones
/// it writes and leaves the rest, they are saved and read back, and they —
/// not a fixed profile — decide what stops `fab`.
#[test]
fn the_fab_limits_are_set_saved_and_decide_what_stops_the_files() {
    let project = scratch("fab-limits");
    tool(&project, &["page", "go", "layout"]);
    tool(&project, &["board", "outline", "30", "30"]);
    // A thin track alone on the board, drawn as in the window
    let mut drawn = App::open(Some(project.clone()), false);
    drawn.board.tracks.insert(copperweft_model::Track::new(
        vec![pt("5", "5"), pt("10", "5")],
        mmv("0.1"),
        CopperLayer(0),
    ));
    drawn.save();
    assert!(!drawn.save_failed, "{}", drawn.status);
    let rules = |value: Value| {
        let path = written(&project, "rules.json", &value);
        tool(&project, &["board", "rules", &path])
    };
    let check = || tool(&project, &["board", "check"]);
    let out = project.with_file_name("fab");
    let fab = || try_tool(&project, &["fab", &out.display().to_string()]);

    // The standard limits: a 0.1mm track cannot be made
    let before = check();
    assert_eq!(before["fab"]["min_track_width"], "0.127mm", "{before}");
    assert_eq!(
        before["fab_blocked_by"],
        json!([{ "rule": "fab_track_width", "count": 1 }])
    );
    let why = fab().expect_err("below the standard minimum");
    assert!(why[0].contains("fab_track_width violations"), "{why:?}");

    // A board house that makes 0.09mm: only what is written changes
    let standard = copperweft_rules::FabProfile::default();
    let reply = rules(json!({ "fab": { "min_track_width": "0.09mm" } }));
    assert_eq!(reply["fab"]["min_track_width"], "0.09mm", "{reply}");
    assert_eq!(
        reply["fab"]["min_clearance"],
        standard.min_clearance.to_string()
    );
    assert_eq!(
        reply["fab"]["name"], "Custom",
        "limits that are not the standard ones still carry its name"
    );

    // Saved, and read back by the window and by the next command
    let reopened = App::open(Some(project.clone()), false);
    assert_eq!(reopened.rules.fab.min_track_width, mmv("0.09"));
    assert_eq!(reopened.rules.fab.min_drill, standard.min_drill);
    assert_eq!(reopened.fab_text[0], "0.09");
    let after = check();
    assert_eq!(after["fab"]["min_track_width"], "0.09mm", "{after}");
    assert_eq!(after["preview_blocked_by"], json!([]));
    assert_eq!(after["fab_blocked_by"][0]["rule"], "track_width");
    assert!(fab().is_err());
    tool(&project, &["fab", "--preview", &out.display().to_string()]);

    // A file that does not write `fab` leaves the limits as they are
    let reply = rules(json!({ "track_width": "0.2mm" }));
    assert_eq!(reply["fab"]["min_track_width"], "0.09mm", "{reply}");

    // A name of one's own is kept; a length is a string with its unit
    let reply = rules(json!({ "fab": { "name": "Thin-line service", "min_drill": "0.15mm" } }));
    assert_eq!(reply["fab"]["name"], "Thin-line service", "{reply}");
    assert_eq!(reply["fab"]["min_drill"], "0.15mm", "{reply}");
    let path = written(
        &project,
        "rules.json",
        &json!({ "fab": { "min_track_width": 0.09 } }),
    );
    try_tool(&project, &["board", "rules", &path]).expect_err("a bare number has no unit");
    let path = written(
        &project,
        "rules.json",
        &json!({ "fab": { "min_trace": "0.09mm" } }),
    );
    let why = try_tool(&project, &["board", "rules", &path]).expect_err("an unknown limit");
    assert!(why.join(" ").contains("min_trace"), "{why:?}");
}

/// ★ A role's own dimensions can be written one role at a time; they survive
/// a new clearance under fine pitch, and writing `fine_pitch` starts every
/// role over.
#[test]
fn a_roles_own_dimensions_survive_a_new_clearance() {
    use copperweft_model::NetRole;

    let project = with_circuit("role-dimensions");
    tool(&project, &["page", "go", "layout"]);
    let rules = |value: Value| {
        let path = written(&project, "rules.json", &value);
        tool(&project, &["board", "rules", &path])
    };
    let of = |reply: &Value, role: &str| {
        reply["roles"]
            .as_array()
            .and_then(|roles| roles.iter().find(|one| one["role"] == role))
            .cloned()
            .unwrap_or_else(|| panic!("no {role} in {reply}"))
    };

    let reply = rules(json!({
        "clearance": "0.15mm", "fine_pitch": true,
        "roles": [{ "role": "power", "clearance": "0.18mm", "track_width": "0.5mm" }]
    }));
    assert_eq!(of(&reply, "power")["clearance"], "0.18mm", "{reply}");
    assert_eq!(of(&reply, "power")["track_width"], "0.5mm", "{reply}");
    // (A role that writes none is told with the default dimension it takes)
    assert_eq!(of(&reply, "clock")["clearance"], "0.15mm", "{reply}");

    let reply = rules(json!({ "clearance": "0.1mm" }));
    assert_eq!(reply["fine_pitch"], true, "{reply}");
    assert_eq!(
        of(&reply, "power")["clearance"],
        "0.18mm",
        "the value set by hand was replaced"
    );
    assert_eq!(of(&reply, "clock")["clearance"], "0.1mm", "{reply}");
    let saved = App::open(Some(project.clone()), false).rules;
    assert!(saved.fine_pitch);
    assert_eq!(saved.role_dimensions(NetRole::Power).1, mmv("0.5"));

    let reply = rules(json!({ "fine_pitch": true }));
    assert_eq!(of(&reply, "power")["clearance"], "0.1mm", "{reply}");
    assert_eq!(
        App::open(Some(project.clone()), false).rules.roles,
        crate::layout::fine_pitch_policy(mmv("0.1")),
    );
}

/// ★ Rules saved before the fabrication limits and the fine-pitch flag were
/// written still load: the limits are the standard ones, and fine pitch is
/// read once from the per-role rules the file holds, as it used to be.
#[test]
fn rules_saved_without_the_newer_fields_still_load() {
    let old = |rules: &crate::Rules| {
        let mut saved = serde_json::to_value(rules.stored()).expect("it serializes");
        let fields = saved.as_object_mut().expect("an object");
        assert!(fields.remove("fine_pitch").is_some(), "{fields:?}");
        assert!(fields.remove("fab").is_some(), "{fields:?}");
        let stored: copperweft_rules::StoredRules =
            serde_json::from_value(saved).expect("the old form is read");
        crate::Rules::from_stored(&stored)
    };

    let mut rules = crate::Rules::default();
    rules.set_clearance(mmv("0.2"));
    rules.fab.min_track_width = mmv("0.09");
    let opened = old(&rules);
    assert_eq!(opened.fab, copperweft_rules::FabProfile::default());
    assert!(!opened.fine_pitch);
    assert_eq!(opened.clearance, mmv("0.2"));

    rules.set_fine_pitch(true);
    let mut opened = old(&rules);
    assert!(opened.fine_pitch, "not read from the per-role rules");
    // …and from there on the caps follow the clearance as before
    opened.set_clearance(mmv("0.1"));
    assert_eq!(opened.roles, crate::layout::fine_pitch_policy(mmv("0.1")));

    // What is written now reads back as it was
    assert_eq!(crate::Rules::from_stored(&rules.stored()), rules);
}

#[test]
fn fanout_is_saved_once_or_not_at_all() {
    let project = with_board("fanout-batch");
    let first = json!({"pin":"U1.10","via":["12mm","12mm"]});
    let bad = written(
        &project,
        "bad.json",
        &json!({"escapes":[first,first],"tracks":[]}),
    );
    let before = tool(&project, &["status"]);
    assert!(try_tool(&project, &["board", "fanout", &bad]).is_err());
    assert_eq!(before, tool(&project, &["status"]));
    let good = written(
        &project,
        "good.json",
        &json!({"escapes":[first],"tracks":[]}),
    );
    let result = tool(&project, &["board", "fanout", &good]);
    assert_eq!(result["vias"], 1);
    assert_eq!(
        count(&tool(&project, &["status"]), "tracks"),
        count(&before, "tracks") + 1
    );
}

#[test]
fn load_and_fabrication_rules_survive_reopening() {
    let project = with_board("load-rules");
    let spec = json!({"loads":{"VDD":{"milliamps":1200,"rise_c":10}},
        "fab":{"auto_via_spans":[[1,2],[2,3]],"microvia_drill":"0.10mm","min_via_to_track":"0.21mm","filled_capped_vias":true,"min_via_to_mask":"0.12mm","enig_up_to":"0.25mm"}});
    let path = written(&project, "loads.json", &spec);
    tool(&project, &["board", "rules", &path]);
    let app = App::open(Some(project.clone()), false);
    assert_eq!(app.rules.fab.microvia_drill, Some(mmv("0.1")));
    assert_eq!(app.rules.fab.auto_via_spans, [[1, 2], [2, 3]]);
    assert_eq!(app.rules.fab.min_via_to_track, mmv("0.21"));
    assert_eq!(app.rules.fab.min_via_to_mask, mmv("0.12"));
    assert!(app.rules.fab.filled_capped_vias);
    assert_eq!(app.rules.loads["VDD"].milliamps.get(), 1200);
    for bad in [
        json!({"fab":{"min_via_to_mask":"-0.01mm"}}),
        json!({"fab":{"auto_via_spans":[[1,99]]}}),
        json!({"fab":{"microvia_drill":"-0.1mm"}}),
        json!({"loads":{"DOES_NOT_EXIST":{"milliamps":1,"rise_c":10}}}),
    ] {
        let invalid = written(&project, "invalid.json", &bad);
        assert!(try_tool(&project, &["board", "rules", &invalid]).is_err());
    }
    let before = tool(&project, &["status"]);
    let _ = tool(&project, &["board", "signal", "1", "VDD"]);
    let _ = tool(&project, &["board", "impedance", "1", "0.12", "0.1"]);
    assert_eq!(before, tool(&project, &["status"]));
}

#[test]
fn changing_layer_count_retains_finish_and_custom_outer_layers() {
    let project = with_board("preserve-stack");
    let spec = json!({"copper":["0.07mm","0.018mm","0.018mm","0.05mm"],"dielectrics":["0.1mm","0.6mm","0.12mm"],"epsilon_r":[3.2,4.1,3.8],"finish":"enig"});
    let path = written(&project, "stack.json", &spec);
    tool(&project, &["board", "stackup", &path]);
    let original = tool(&project, &["board", "layers"]);
    tool(&project, &["board", "layers", "6"]);
    let expanded = tool(&project, &["board", "layers"]);
    assert_eq!(expanded["finish"], "enig");
    assert_eq!(expanded["copper"][0]["thickness"], "0.07mm");
    assert_eq!(expanded["copper"][5]["thickness"], "0.05mm");
    assert_eq!(expanded["dielectrics"][4]["epsilon_r"], 3.8);
    assert_eq!(expanded["dielectrics"][0]["thickness"], "0.1mm");
    tool(&project, &["board", "layers", "4"]);
    assert_eq!(tool(&project, &["board", "layers"]), original);
}

#[test]
fn a_thin_stack_keeps_layer_count_and_rejects_bad_thicknesses() {
    let project = with_board("thin-board");
    let mut spec = json!({"copper":["0.035mm","0.018mm","0.018mm","0.035mm"],"dielectrics":["0.1mm","0.6mm","0.1mm"],"finish":"enig"});
    let path = written(&project, "stack.json", &spec);
    tool(&project, &["board", "stackup", &path]);
    assert_eq!(tool(&project, &["board", "layers"])["thickness"], "0.906mm");
    for bad in [json!(["0.1mm"]), json!(["0.1mm", "0mm", "0.1mm"])] {
        spec["dielectrics"] = bad;
        written(&project, "stack.json", &spec);
        assert!(try_tool(&project, &["board", "stackup", &path]).is_err());
    }
    assert_eq!(tool(&project, &["board", "layers"])["thickness"], "0.906mm");
}

#[test]
fn the_window_edits_the_stack_and_previews_fanout_before_one_undoable_change() {
    use crate::inspector::Tab;
    let project = with_board("stack-and-fanout");
    let mut app = App::open(Some(project), false);
    let mut window = shot::Window::new(1440.0, 1550.0);
    app.tab = Tab::Overview;
    window.settle(&mut app);
    for label in ["Layer stack", "HASL", "ENIG", "Apply stack"] {
        assert!(
            window.click_text(&mut app, label),
            "{label}: {:?}",
            window.texts()
        );
        window.settle(&mut app);
    }
    assert_eq!(
        app.board.stackup.finish,
        copperweft_model::SurfaceFinish::Enig
    );
    app.editor.undo(&mut app.board);
    assert_eq!(
        app.board.stackup.finish,
        copperweft_model::SurfaceFinish::Hasl
    );
    app.tab = Tab::Auto;
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Fanout"));
    window.settle(&mut app);
    for (hint, text) in [("U1.A1", "U1.10"), ("Y (mm)", "12"), ("X (mm)", "12")] {
        assert!(
            window.click_text(&mut app, hint),
            "{hint}: {:?}",
            window.texts()
        );
        window.type_text(&mut app, text);
        window.settle(&mut app);
    }
    let counts = |app: &App| (app.board.tracks.len(), app.board.vias.len());
    let before = counts(&app);
    assert!(window.click_text(&mut app, "Preview fanout"));
    window.settle(&mut app);
    assert_eq!(counts(&app), before);
    assert!(app.proposal.is_some(), "{}", app.status);
    assert!(window.click_text(&mut app, "Accept"));
    assert_eq!(counts(&app), (before.0 + 1, before.1 + 1));
    app.editor.undo(&mut app.board);
    assert_eq!(counts(&app), before);
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Signal & power"));
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Estimate impedance"));
    window.settle(&mut app);
    assert!(
        window
            .texts()
            .iter()
            .any(|s| s.contains("differential_ohms"))
    );
    assert_eq!(counts(&app), before);
}

#[test]
fn antenna_commands_validate_air_and_preserve_other_routes() {
    let p = with_board("antenna-commands");
    let run = |value| written(&p, "settings.json", &value);
    let before = tool(&p, &["board", "antenna", "show"])["antenna"].clone();
    assert_eq!(before["pattern"], "inverted_f");
    let grid = tool(
        &p,
        &[
            "board",
            "fdtd",
            "grid",
            &run(json!({"air_mm":16.5,"pitch_mm":1.0})),
        ],
    );
    assert_eq!(grid["reduced_padding"], false);
    assert!(
        grid["air_min_mm"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v.as_f64().unwrap() >= 16.49)
    );
    for bad in [
        json!({"air_mm":0}),
        json!({"ar_mm":12}),
        json!({"pattern_scale":"power"}),
        json!({"radiation_ghz":2.4,"pattern_scale":"log"}),
        json!({"radiation_ghz":6.0}),
        json!({"loss_tangent":0.02}),
        json!({"radiation_ghz":2.4,"loss_tangent":0.21}),
        json!({"duration":2}),
        json!({"pitch_mm":0.25,"air_mm":99,"extended":true}),
    ] {
        assert!(try_tool(&p, &["board", "fdtd", "grid", &run(bad)]).is_err());
    }
    assert!(
        try_tool(
            &p,
            &["board", "antenna", "tune", &run(json!({"step_mm":0}))]
        )
        .is_err()
    );
    assert_eq!(before, tool(&p, &["board", "antenna", "show"])["antenna"]);
    let mut spec = before;
    spec["length"] = json!("18mm");
    let req = written(&p, "apply.json", &spec);
    let board = App::open(Some(p.clone()), false).board;
    let reply = tool(&p, &["board", "antenna", "apply", &req]);
    assert_eq!(reply["dropped_tracks"], 0);
    assert_eq!(
        tool(&p, &["board", "antenna", "show"])["antenna"]["length"],
        "18mm"
    );
    let new = App::open(Some(p), false).board;
    for (id, t) in board
        .tracks
        .iter()
        .filter(|(_, t)| !t.provenance.is_made_with(crate::layout::ANTENNA_MARK))
    {
        assert_eq!(Some(t), new.tracks.get(*id));
    }
}
#[test]
#[ignore = "real CLI FDTD curve, timeline, spatial frame and tuning"]
fn cli_walk_57() {
    let p = with_board("antenna-cli-solve");
    let before = App::open(Some(p.clone()), false).board;
    let cfg = written(
        &p,
        "settings.json",
        &json!({"band_ghz":[2.2,2.7],"air_mm":12,"pitch_mm":1.0,"probe_mm":[0,0],"frame":10,"plane":1}),
    );
    let res = tool(&p, &["board", "fdtd", &cfg]);
    assert_eq!(res["curve_ghz_rl_db_x_ohm"].as_array().unwrap().len(), 201);
    assert_eq!(
        res["timeline"].as_array().unwrap().len() as u64,
        res["frames"].as_u64().unwrap()
    );
    assert_eq!(
        res["timeline"][10]["planes"][1]["e_v_m"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        res["frame"]["xy_mm"].as_array().unwrap().len(),
        res["frame"]["samples"].as_array().unwrap().len()
    );
    let sweep = written(
        &p,
        "tune.json",
        &json!({"target_ghz":2.44,"step_mm":1,"pitch_mm":1.0,"air_mm":15}),
    );
    let out = tool(&p, &["board", "antenna", "tune", &sweep]);
    eprintln!("sweep {out}");
    assert_eq!(out["rows"].as_array().unwrap().len(), 5);
    assert!(out["suggested"]["length"].is_string());
    assert_eq!(before, App::open(Some(p), false).board);
}

#[test]
#[ignore = "full antenna CAD command workflow"]
fn cli_rf_reports() {
    let p = with_board("rf-report");
    let before = App::open(Some(p.clone()), false).board;
    let path = written(
        &p,
        "settings.json",
        &json!({"band_ghz":[2.2,2.7],"graded":true,"pattern_scale":"power","polarization":"phi","radiation_ghz":2.4,"loss_tangent":0.02,"double_decay":true,"extended":true,"duration":4}),
    );
    let res = tool(&p, &["board", "fdtd", &path]);
    let r = &res["radiation"];
    assert_eq!(res["feed_mm"], json!([-3.9, -4.0]));
    assert_eq!(r["overlay"]["centre_mm"], json!([-8.75, -4.0, 1.6]));
    assert_eq!(r["overlay"]["radius_mm"], 18.0);
    let d = r["directivity_dbi"].as_f64().unwrap();
    for (key, eff) in [
        ("gain_dbi", "radiation_efficiency"),
        ("realized_gain_dbi", "total_efficiency"),
    ] {
        assert!(
            (r[key].as_f64().unwrap() - d - 10. * r[eff].as_f64().unwrap().log10()).abs() < 1e-9
        );
    }
    assert_eq!(r["polarization"], "phi");
    for i in 0..19 {
        for j in 0..36 {
            let power = |name: &str| 10f64.powf(r[name][i][j].as_f64().unwrap() / 10.);
            assert!((power("relative_db") - power("theta_db") - power("phi_db")).abs() < 1e-10);
            assert!((r["radius"][i][j].as_f64().unwrap() - power("phi_db")).abs() < 1e-10);
        }
    }
    assert_eq!(r["pattern_scale"], "power");
    assert_eq!(r["radius"].as_array().unwrap().len(), 19);
    let db = r["relative_db"].as_array().unwrap();
    assert_eq!(db.len(), 19);
    assert!(db.iter().all(|row| row.as_array().unwrap().len() == 36));
    assert!(r["power_balance_error"].as_f64().unwrap() < 0.10);
    let mut draft = tool(&p, &["board", "antenna", "show"])["antenna"].clone();
    draft["pattern"] = json!("branched_monopole");
    draft["length"] = json!("16mm");
    draft["short_at"] = json!("-4mm");
    draft["branch_length"] = json!("7mm");
    let antenna = written(&p, "draft.json", &draft);
    let cfg = written(
        &p,
        "sweep.json",
        &json!({"bands_ghz":[[2.4,2.484],[5.15,5.85]],"tune_branch":true,"graded":true}),
    );
    let out = tool(&p, &["board", "antenna", "tune", &cfg, &antenna]);
    eprintln!("sweep {out}");
    let rows = out["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert!(
        rows.iter()
            .all(|r| r["bands"].as_array().is_some_and(|b| b.len() == 2))
    );
    assert_eq!(before, App::open(Some(p), false).board);
}

#[test]
fn economy_cli_checks_stack_and_keeps_the_floor_until_leaving_the_preset() {
    let project = scratch("economy-vias");
    tool(&project, &["page", "go", "layout"]);
    let economy = ["board", "jlcpcb", "economy"];
    let fab = || tool(&project, &["board", "check"])["fab"].clone();
    tool(&project, &["board", "layers", "2"]);
    let previous = fab();
    assert!(try_tool(&project, &economy).is_err());
    assert_eq!(fab(), previous);
    tool(&project, &["board", "layers", "4"]);
    assert_eq!(tool(&project, &economy)["fab"]["jlc_density"], "economy");
    assert_eq!(fab()["min_via_land"], "0.45mm");
    let change = |value: Value| {
        let path = written(&project, "rules.json", &json!({"fab":value}));
        tool(&project, &["board", "rules", &path]);
    };
    change(json!({"min_clearance":"0.12mm"}));
    assert_eq!(fab()["name"], "JLCPCB / economy +");
    assert_eq!(fab()["min_via_land"], "0.45mm");
    change(json!({"name":"custom"}));
    assert!(fab()["min_via_land"].is_null());
    tool(&project, &economy);
    tool(&project, &["board", "jlcpcb", "standard"]);
    assert!(fab()["min_via_land"].is_null());
}
