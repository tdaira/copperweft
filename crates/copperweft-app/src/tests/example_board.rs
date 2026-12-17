//! The board tools take the example all the way: outline → placement → antenna →
//! zones → routing → fabrication files. Also the commands that place, list and
//! remove single pieces of copper.

use super::example::*;
use super::*;
use copperweft_geom::Point;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// ★ Built up through outline, placement, antenna and zones, the only errors
/// left are "not connected yet".
#[test]
fn the_board_is_built_up_to_routing_with_only_open_nets_left() {
    let project = with_board("board");
    let check = tool(&project, &["board", "check"]);
    let placement = &check["placement"];
    for key in [
        "unplaced",
        "outside_board",
        "in_antenna_strip",
        "overlapping",
    ] {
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
        "there are violations before routing: {}",
        check["drc_error_list"]
    );

    let app = App::open(Some(project), false);
    // The antenna: four tracks (the element, the feed arm, the feed line, the
    // shorting stub) and the shorting stub's two vias. Protected as a person's copper
    let antenna: Vec<&copperweft_model::Track> = app
        .board
        .tracks
        .values()
        .filter(|track| track.provenance.is_made_with("antenna"))
        .collect();
    assert_eq!(antenna.len(), 4);
    assert!(antenna.iter().all(|track| track.provenance.is_protected()));
    assert_eq!(app.board.vias.len(), 2);
    // The feed-side net and GND remain in the rules as an intended connection
    assert!(
        app.rules
            .net_ties
            .iter()
            .any(|tie| tie.joins("RF_OUT", "GND")),
        "{:?}",
        app.rules.net_ties
    );
    // No copper in the strip (inner layers and back; top)
    let names: BTreeSet<&str> = app
        .board
        .keepouts
        .values()
        .filter_map(|keepout| keepout.name.as_deref())
        .collect();
    assert_eq!(names, BTreeSet::from(["ANTENNA", "ANTENNA_TOP"]));
    // The zones are filled on all four layers and do not enter the strip
    assert_eq!(app.board.zones.len(), 4);
    // The outline is 30 mm wide and the antenna is on the left edge
    let antenna: crate::antenna::AntennaSpec = serde_json::from_str(
        &std::fs::read_to_string(file("antenna.json")).expect("the example's antenna"),
    )
    .expect("readable");
    let strip_edge = mmv("-15") + antenna.strip;
    for zone in app.board.zones.values() {
        assert!(zone.filled.is_some(), "there is an unfilled zone");
        assert!(
            zone.outline.aabb().min().x >= strip_edge,
            "a zone enters the strip"
        );
    }
}

/// Drawing the antenna again leaves nothing of the previous antenna.
/// ★ The example board is shown in 3D, by the window and by the tool.
///
/// The model has the board's size and the parts standing on it, and the
/// picture has what a person looks for: solder mask over most of the canvas,
/// the white of the legend and the tinned pads, and the black of the packages.
#[test]
fn the_example_board_is_shown_in_3d() {
    let project = with_board("3d");

    let mut app = App::open(Some(project.clone()), false);
    let model = copperweft_solid::build(&app.board, None);
    let (min, max) = model.bounds().expect("a model");
    assert!((max[0] - min[0] - 30.0).abs() < 1e-6 && (max[1] - min[1] - 30.0).abs() < 1e-6);
    // 1.6 mm of board, and nothing on this board is taller than a millimetre
    assert!(
        min[2].abs() < 1e-9,
        "something hangs below the board: {min:?}"
    );
    assert!((1.9..2.7).contains(&max[2]), "the top is at {} mm", max[2]);

    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "3D"), "there is no 3D tab");
    window.settle(&mut app);
    assert!(app.view3d.on);
    assert!(window.broken_shapes().is_empty());
    let (width, _, rgb) = window.rasterize();
    let canvas = app.canvas_rect.shrink(2.0);
    let (mut mask, mut white, mut black, mut all) = (0u32, 0u32, 0u32, 0u32);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a point inside the window"
    )]
    for y in (canvas.min.y as usize)..(canvas.max.y as usize) {
        for x in (canvas.min.x as usize)..(canvas.max.x as usize) {
            let at = (y * width + x) * 3;
            let [r, g, b] = [rgb[at], rgb[at + 1], rgb[at + 2]].map(i32::from);
            all += 1;
            mask += u32::from(g > r + 30 && g > b + 20);
            white += u32::from(r > 170 && g > 170 && b > 165);
            black += u32::from(r < 50 && g < 50 && b < 50 && (r - b).abs() < 8);
        }
    }
    let share = |count: u32| f64::from(count) / f64::from(all);
    assert!(
        share(mask) > 0.1,
        "solder mask on {} of the canvas",
        share(mask)
    );
    assert!(share(white) > 0.002, "legend and pads on {}", share(white));
    assert!(share(black) > 0.004, "packages on {}", share(black));

    // The tool writes the same window as a picture, from where it is told to look
    let out = project.with_file_name("board3d.png");
    let out_text = out.display().to_string();
    let reply = tool(
        &project,
        &[
            "board", "png3d", &out_text, "--turn", "0", "-90", "--closer", "1.5",
        ],
    );
    assert!(count(&reply, "triangles") > 10_000, "{reply}");
    let bytes = std::fs::read(&out).expect("the picture");
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
    );
    for wrong in [
        vec!["board", "png3d", &out_text, "--closer", "0"],
        vec!["board", "png3d", &out_text, "--turn", "sideways", "0"],
        vec!["board", "png3d", &out_text, "--from", "above"],
    ] {
        assert!(
            try_tool(&project, &wrong).is_err(),
            "{wrong:?} was accepted"
        );
    }
    // Before there is an outline there is no board to show
    let bare = with_circuit("3d-bare");
    let why = try_tool(&bare, &["board", "png3d", &out_text]).expect_err("no outline");
    assert!(why.join(" ").contains("no outline"), "{why:?}");
}

#[test]
fn drawing_the_antenna_again_replaces_the_old_one() {
    let project = with_board("antenna-again");
    let before = App::open(Some(project.clone()), false);
    tool(&project, &["board", "antenna", &file("antenna.json")]);
    let after = App::open(Some(project), false);
    assert_eq!(after.board.keepouts.len(), before.board.keepouts.len());
    assert_eq!(after.board.vias.len(), before.board.vias.len());
    assert_eq!(after.board.tracks.len(), before.board.tracks.len());
    assert_eq!(after.rules.net_ties.len(), before.rules.net_ties.len());
}

/// Asked to connect the feed line to a GND pin, it refuses (the root of the
/// antenna would be shorted to GND).
#[test]
fn an_antenna_fed_from_a_ground_pin_is_refused() {
    let project = with_board("antenna-gnd");
    let text = std::fs::read_to_string(example().join("antenna.json")).expect("it reads");
    let wrong = project.with_file_name("antenna.json");
    std::fs::write(&wrong, text.replace("\"L4.2\"", "\"C11.2\"")).expect("it writes");
    let why = try_tool(
        &project,
        &["board", "antenna", &wrong.display().to_string()],
    )
    .expect_err("this must not pass");
    assert!(why[0].contains("GND"), "{why:?}");
}

/// ★ Routes the example completely from the start. 0 unrouted, 0 DRC errors, and
/// **the fabrication files connect what the netlist says and nothing else**.
///
/// The last is checked by reading the Gerbers and the drill file back
/// ([`super::fab_check::fab_connectivity`]), not by asking the checks again: "0 DRC
/// errors" alone would pass a board whose overlap the clearance check reports only as
/// "closer than recommended".
///
/// It runs the router, so it is slow without optimisation. Run it by hand:
///
/// ```sh
/// cargo test -p copperweft-app --release example_board::the_example_routes_completely -- --ignored
/// ```
#[test]
#[ignore = "heavy because it runs the router. Run by hand (under ten seconds with --release)"]
fn the_example_routes_completely() {
    let project = with_board("route");
    let result = tool(&project, &["board", "route", "8"]);
    assert_eq!(
        count(&result, "unrouted"),
        0,
        "{}",
        result["unrouted_pairs"]
    );
    assert_eq!(
        count(&result, "drc_errors"),
        0,
        "{}",
        result["drc_error_list"]
    );
    // The routed tracks have been tidied: running it once more leaves nothing to fix
    let tidied = &result["tidied"];
    assert!(
        count(tidied, "bends_after") < count(tidied, "bends_before"),
        "{tidied}"
    );
    let again = tool(&project, &["board", "tidy"]);
    assert_eq!(count(&again, "changed"), 0, "{again}");
    // What a fabricator would make is the circuit: no opens, no shorts
    let app = App::open(Some(project.clone()), false);
    let read = super::fab_check::check_routed_copper(&app, 4);
    assert!(read.opens.is_empty(), "{:?}", read.opens);
    // A picture can be produced too (the AI checks by looking at pictures)
    let picture = project.with_file_name("board.png");
    tool(&project, &["board", "png", &picture.display().to_string()]);
    let bytes = std::fs::read(&picture).expect("a picture");
    assert_eq!(&bytes[1..4], b"PNG");
}

#[test]
fn incomplete_boards_need_an_explicit_preview() {
    let project = with_board("production-gate");
    let dir = project.with_file_name("fab");
    let folder = dir.to_str().unwrap();
    let mut app = App::open(Some(project.clone()), false);
    app.export_to(&dir);
    assert!(app.status.contains("unrouted"), "{}", app.status);
    assert!(try_tool(&project, &["fab", folder]).is_err());
    assert!(!dir.exists());
    let result = tool(&project, &["fab", "--preview", folder]);
    assert_eq!(result["preview"], true);
    assert!(count(&result, "unrouted") > 0);
    assert_eq!(
        result["fab_blocked_by"],
        tool(&project, &["board", "check"])["fab_blocked_by"]
    );
    assert!(dir.join("board.gbrjob").exists());
}

fn outlined(name: &str) -> std::path::PathBuf {
    let project = scratch(name);
    tool(&project, &["board", "outline", "30", "30"]);
    project
}

/// ★ "Fabrication files" writes into the project's own folder, `<name>-fab` beside it,
/// and what is there afterwards is this board and nothing of another.
///
/// A four-layer and a six-layer project kept side by side do not write into the same
/// folder, and a folder never holds the copper and drill files of two boards.
#[test]
fn the_fabrication_files_go_to_the_projects_own_folder() {
    let project = outlined("export");
    let mut app = App::open(Some(project.clone()), false);
    let dir = app.fab_dir();
    let stem = project.file_stem().expect("a name").to_string_lossy();
    assert_eq!(dir, project.with_file_name(format!("{stem}-fab")));
    // Another project in the same folder goes elsewhere
    let mut other = App::open(Some(project.clone()), false);
    other.path = Some(project.with_file_name("other.cwft"));
    assert_ne!(other.fab_dir(), dir);

    std::fs::create_dir_all(&dir).expect("a folder");
    std::fs::write(dir.join("copper_bottom_l6.gbr"), "another board").expect("writes");
    // The old layer file has no ownership record. Neither remove it nor
    // silently mix two boards in the same output directory.
    app.export();
    assert!(app.status.contains("new folder"), "{}", app.status);
    assert_eq!(
        std::fs::read(dir.join("copper_bottom_l6.gbr")).unwrap(),
        b"another board"
    );
    assert!(!dir.join("board.gbrjob").exists());
    std::fs::remove_file(dir.join("copper_bottom_l6.gbr")).unwrap();
    app.export();
    assert!(
        app.status.contains(&dir.display().to_string()),
        "{}",
        app.status
    );
    let names: BTreeSet<String> = std::fs::read_dir(&dir)
        .expect("the folder")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    for name in [
        "copper_top_l1.gbr",
        "copper_inner_l2.gbr",
        "copper_inner_l3.gbr",
        "copper_bottom_l4.gbr",
        "drill_1_4.xln",
        "soldermask_top.gbr",
        "soldermask_bottom.gbr",
        "profile.gbr",
        "PnP.txt",
        "BOM.csv",
        "board.gbrjob",
    ] {
        assert!(names.contains(name), "{name} is missing: {names:?}");
    }
    assert!(!names.contains("copper_bottom_l6.gbr"), "{names:?}");
}

/// ★ The fabrication files go where the person chose. The folder comes from the operating
/// system's file dialog; what is tested here is what happens with it: a folder that does
/// not exist yet is made, and a file is never written over.
#[test]
fn the_fabrication_files_go_to_the_chosen_folder() {
    let project = outlined("export-chosen");
    let mut app = App::open(Some(project.clone()), false);
    let chosen = project.with_file_name("to the fab").join("rev A");
    app.export_to(&chosen);
    assert!(
        app.status.contains(&chosen.display().to_string()),
        "{}",
        app.status
    );
    assert!(chosen.join("copper_top_l1.gbr").is_file());
    assert!(chosen.join("board.gbrjob").is_file());
    // The project's own folder was not written to
    assert!(!app.fab_dir().exists());

    let file = project.with_file_name("a-file.txt");
    std::fs::write(&file, "someone's").expect("writes");
    app.export_to(&file);
    assert!(app.status.contains("a-file.txt"), "{}", app.status);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap_or_default(),
        "someone's"
    );
}

/// ★ Moving one component keeps the autorouting of unrelated nets. If it does
/// not move, nothing is discarded.
///
/// Discarding everything would make every small fix mean routing the whole
/// board again, with no promise that a track that got through gets through the
/// next time.
#[test]
fn placing_a_part_drops_only_the_routing_of_its_nets() {
    let project = with_board("place-keeps-others");
    let mut app = App::open(Some(project.clone()), false);
    let nets_of = |app: &App, reference: &str| -> BTreeSet<copperweft_model::NetId> {
        app.board
            .netlist
            .iter()
            .filter(|(_, net)| net.pins.iter().any(|pin| pin.pin.reference == reference))
            .map(|(id, _)| id)
            .collect()
    };
    let mine = nets_of(&app, "C5");
    let (other, _) = app
        .board
        .netlist
        .iter()
        .find(|(id, _)| !mine.contains(id))
        .expect("a net unrelated to C5");
    let machine = |net| {
        copperweft_model::Track::new(
            vec![
                Point::new(Nm::ZERO, Nm::ZERO),
                Point::new(Nm::new(1_000_000), Nm::ZERO),
            ],
            Nm::new(200_000),
            copperweft_model::CopperLayer(3),
        )
        .with_net(net)
        .with_provenance(copperweft_model::Provenance::generated(
            copperweft_model::Author::AutoRoute,
        ))
    };
    let near = app
        .board
        .tracks
        .insert(machine(*mine.iter().next().expect("a net of C5")));
    let far = app.board.tracks.insert(machine(other));
    let spot = |app: &App| {
        let (_, part) = app.board.component_by_reference("C5").expect("C5");
        crate::layout::PlaceSpec {
            reference: "C5".into(),
            x: part.at.x,
            y: part.at.y,
            rotation: part.rotation.as_mdeg() / 1000,
            side: None,
            locked: None,
            why: String::new(),
        }
    };

    // Place it again at the same position → nothing is discarded
    let same = crate::layout::PlacementSpec {
        parts: vec![spot(&app)],
    };
    let report = app.place_parts(&same).expect("it can be placed");
    assert_eq!(count(&report, "dropped_tracks"), 0, "{report}");
    assert!(app.board.tracks.get(near).is_some());

    // Move it → only the tracks of C5's nets disappear
    let mut there = spot(&app);
    there.x += Nm::new(250_000);
    let report = app
        .place_parts(&crate::layout::PlacementSpec { parts: vec![there] })
        .expect("it can be placed");
    assert_eq!(report["moved"], serde_json::json!(["C5"]), "{report}");
    assert_eq!(count(&report, "dropped_tracks"), 1, "{report}");
    assert!(
        app.board.tracks.get(near).is_none(),
        "a track of C5's net remained"
    );
    assert!(
        app.board.tracks.get(far).is_some(),
        "a track of an unrelated net disappeared too"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Vias and tracks can be placed one at a time by name, read by name and
/// removed by name. The router does not discard them.
#[test]
fn copper_can_be_placed_listed_and_removed_one_by_one() {
    let project = with_board("named-copper");
    let via = tool(&project, &["board", "via", "3", "3", "GND"]);
    let via_name = via["via"].as_str().expect("a name").to_owned();
    assert!(via_name.starts_with("via#"), "{via}");
    let track = tool(
        &project,
        &[
            "board", "track", "GND", "1", "0.2", "3", "3", "4", "3", "5", "3",
        ],
    );
    let track_name = track["track"].as_str().expect("a name").to_owned();
    assert_eq!(track["length"], "2mm", "{track}");

    let named = |listing: &Value, key: &str, name: &str| {
        listing[key]
            .as_array()
            .expect("a list")
            .iter()
            .find(|item| item["name"] == name)
            .cloned()
    };
    let listing = tool(&project, &["board", "copper", "GND"]);
    assert_eq!(
        named(&listing, "vias", &via_name).expect("the via")["by"],
        "named"
    );
    let listed = named(&listing, "tracks", &track_name).expect("the track");
    assert_eq!(listed["layer"], 1, "{listed}");
    assert_eq!(
        listed["points"].as_array().map(Vec::len),
        Some(3),
        "{listed}"
    );

    // They stay even when the autorouting is discarded
    tool(&project, &["board", "unroute"]);
    tool(&project, &["board", "unroute", "GND"]);
    let listing = tool(&project, &["board", "copper", "GND"]);
    assert!(
        named(&listing, "vias", &via_name).is_some(),
        "the named via was discarded"
    );

    // Remove by name. A name that does not exist, a net that does not exist, a
    // layer that does not exist and too few points are refused with a reason
    tool(&project, &["board", "remove", &via_name, &track_name]);
    let listing = tool(&project, &["board", "copper", "GND"]);
    assert!(named(&listing, "vias", &via_name).is_none());
    assert!(named(&listing, "tracks", &track_name).is_none());
    for bad in [
        vec!["board", "remove", "via#999999"],
        vec!["board", "remove", "pad#1"],
        vec!["board", "via", "3", "3", "NO_SUCH_NET"],
        vec!["board", "unroute", "NO_SUCH_NET"],
        vec!["board", "track", "GND", "9", "0.2", "0", "0", "1", "0"],
        vec!["board", "track", "GND", "1", "0.2", "0", "0", "0", "0"],
        vec!["board", "track", "GND", "1", "0.2", "0", "0", "1"],
    ] {
        assert!(try_tool(&project, &bad).is_err(), "{bad:?} passed");
    }
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Copper too close to the board edge shows up in the check, and **can be
/// removed directly by the name the check calls it.**
///
/// The check is given the board outline, so a via placed by name 0.1mm from the
/// edge is found, and the check calls tracks and vias by the names `board remove`
/// takes.
#[test]
fn copper_too_close_to_the_board_edge_is_reported_by_its_own_name() {
    let project = with_board("edge-clearance");
    let edge_errors = |project: &Path| -> Vec<String> {
        tool(project, &["board", "check"])["drc_error_list"]
            .as_array()
            .expect("a list")
            .iter()
            .filter(|error| error["rule"] == "edge_clearance")
            .map(|error| error["message"].as_str().expect("a message").to_owned())
            .collect()
    };
    assert!(
        edge_errors(&project).is_empty(),
        "{:?}",
        edge_errors(&project)
    );
    // The outline is 30×30 (the edge is at x = 15). Place it near the edge,
    // towards the bottom side and outside the antenna strip
    tool(&project, &["board", "via", "0", "0", "GND"]); // first, one via far from the edge
    let via = tool(&project, &["board", "via", "14.7", "-10", "GND"]);
    let name = via["via"].as_str().expect("a name").to_owned();
    let errors = edge_errors(&project);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with(&format!("{name} ")),
        "{errors:?} / {name}"
    );
    tool(&project, &["board", "remove", &name]);
    assert!(edge_errors(&project).is_empty());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}
