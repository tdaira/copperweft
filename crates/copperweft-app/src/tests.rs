//! Pins down the window's behaviour without a window.
//!
//! **egui only takes raw input and builds the UI**, so the same path can be
//! driven without a window (`Context::run_ui`).
//! What gets drawn belongs to `copperweft-render` and the decisions belong to
//! `copperweft-view`, so what is checked here is **the seam between the window and its contents**.

use eframe::egui;

// Every test gets its entry points through `use super::*`. Bundling them here means
// only one line has to change when the window's internals move.
pub(crate) use crate::library::*;
pub(crate) use crate::propose::*;
pub(crate) use crate::*;
pub(crate) use copperweft_edit::Author;

/// Design rules including roles. The default policy (`RolePolicy`) applies as is.
pub(crate) fn ruleset_for(netlist: &copperweft_model::Netlist) -> copperweft_rules::RuleSet {
    Rules::default().ruleset(netlist)
}

/// A string in mm → a length. Every value in the tests is well formed, so an unreadable one is 0.
pub(crate) fn mmv(v: &str) -> Nm {
    mm(v).unwrap_or(Nm::ZERO)
}

pub(crate) fn pt(x: &str, y: &str) -> copperweft_geom::Point {
    copperweft_geom::Point::new(mmv(x), mmv(y))
}

/// The errors found by checking along the same path as the window (`App::drc_report`).
pub(crate) fn drc_errors(app: &App) -> Vec<copperweft_drc::Violation> {
    app.drc_report().1.errors().cloned().collect()
}

/// Only the messages of clearance violations.
pub(crate) fn clearance_messages(app: &App) -> Vec<String> {
    drc_errors(app)
        .into_iter()
        .filter(|v| v.constraint == "clearance")
        .map(|v| v.message)
        .collect()
}

/// **Runs one frame in the same order as the window** (keys → DRC → panels → canvas).
pub(crate) fn window_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
    use eframe::App as _;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1000.0, 800.0),
        )),
        events,
        ..Default::default()
    };
    let _ = ctx.run_ui(input, |ui| {
        let mut shell = eframe::Frame::_new_kittest();
        app.ui(ui, &mut shell);
    });
}

/// The input for pressing a key once.
pub(crate) fn key_press(key: egui::Key) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    }]
}

/// The library of a fixture that belongs to this repository (`examples/loop-logger`).
pub(crate) fn fixture_library() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/loop-logger/library")
}

/// One symbol of [`fixture_library`], by name.
fn fixture_symbol(name: &str) -> copperweft_model::Symbol {
    copperweft_io_kicad::symbols_under(&fixture_library())
        .into_iter()
        .find(|symbol| symbol.name == name)
        .unwrap_or_else(|| panic!("the fixture library has no symbol {name}"))
}

/// **A board with enough on it to stand in for a real one**, made here.
///
/// A grid of chip parts, each joined to the next of its row by a track, each row
/// starting on a via down to a ground plane on the bottom: over a thousand
/// pieces of copper. Every part has a value (`R` or `C`, which are also the names of
/// symbols in [`fixture_library`]).
pub(crate) fn dense_board() -> Board {
    use copperweft_geom::{Aabb, Contour, Point};
    use copperweft_model::{Component, Net, NetPin, PinRef, Track, Via, Zone};

    const COLUMNS: i64 = 24;
    const ROWS: i64 = 16;
    let step_x = mmv("3");
    let step_y = mmv("2.5");

    // The grid is centred on the origin, and so is the outline around it
    let corner = Point::new(
        Nm::ZERO - step_x * (COLUMNS - 1) / 2,
        Nm::ZERO - step_y * (ROWS - 1) / 2,
    );
    let edge = Point::new(corner.x - mmv("3"), corner.y - mmv("3"));
    let inset = Point::new(edge.x + mmv("0.5"), edge.y + mmv("0.5"));
    let mirrored = |at: Point| Point::new(Nm::ZERO - at.x, Nm::ZERO - at.y);

    let mut board = Board::new();
    board
        .outline
        .push(Contour::from_aabb(Aabb::from_corners(edge, mirrored(edge))));
    let chip = catalogue()
        .into_iter()
        .find(|(name, _)| *name == "Chip 0603")
        .map(|(_, footprint)| footprint)
        .expect("0603");
    let pads: Vec<(String, Point)> = chip
        .pads
        .iter()
        .map(|pad| (pad.name.clone(), pad.at))
        .collect();
    let (first, last) = (pads[0].clone(), pads[pads.len() - 1].clone());
    let chip = board.footprints.insert(chip);

    let mut netlist = copperweft_model::Netlist::new();
    let mut ground: Vec<NetPin> = Vec::new();
    let mut drops: Vec<Point> = Vec::new();
    let mut links: Vec<(Point, Point, copperweft_model::NetId)> = Vec::new();
    let mut number = 0;
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            number += 1;
            let reference = format!("R{number}");
            let at = Point::new(corner.x + step_x * column, corner.y + step_y * row);
            let mut component = Component::new(reference.clone(), chip, at);
            component.value = if column % 2 == 0 { "R" } else { "C" }.into();
            board.components.insert(component);
            let here = |pad: &(String, Point)| Point::new(at.x + pad.1.x, at.y + pad.1.y);
            if column == 0 {
                ground.push(NetPin::new(PinRef::new(reference.clone(), first.0.clone())));
                drops.push(here(&first));
            }
            if column + 1 < COLUMNS {
                let next = format!("R{}", number + 1);
                let net = netlist.add(Net::new(format!("N{number}")).with_pins([
                    NetPin::new(PinRef::new(reference, last.0.clone())),
                    NetPin::new(PinRef::new(next, first.0.clone())),
                ]));
                let to = Point::new(at.x + step_x + first.1.x, at.y + first.1.y);
                links.push((here(&last), to, net));
            }
        }
    }
    let gnd = netlist.add(Net::new("GND").with_pins(ground));
    board.netlist = netlist;

    for (from, to, net) in links {
        board
            .tracks
            .insert(Track::segment(from, to, mmv("0.2"), CopperLayer(0)).with_net(net));
    }
    for pad in drops {
        let via = Point::new(pad.x - mmv("1.2"), pad.y);
        board
            .tracks
            .insert(Track::segment(pad, via, mmv("0.2"), CopperLayer(0)).with_net(gnd));
        board
            .vias
            .insert(Via::through(via, mmv("0.45"), mmv("0.2"), &board.stackup).with_net(gnd));
    }
    let bottom = CopperLayer(board.stackup.copper_count() - 1);
    let mut plane = Zone::new(
        Contour::from_aabb(Aabb::from_corners(inset, mirrored(inset))),
        vec![bottom],
        mmv("0.2"),
        mmv("0.2"),
    );
    plane.net = Some(gnd);
    board.zones.insert(plane);
    let mut app = App::with(board, None, String::new());
    app.refill_zones();
    app.board
}

/// [`dense_board`] in a window.
pub(crate) fn dense_app() -> App {
    App::with(dense_board(), None, String::new())
}

/// **A fabrication package written by Copperweft itself**: the files of
/// [`dense_board`], laid out the way a package is usually handed over, with the
/// Gerber files one level below the place returned (in `fab/`).
///
/// Each test names its own place, and what the previous run left is removed.
pub(crate) fn fab_package(name: &str) -> std::path::PathBuf {
    let board = dense_board();
    let files =
        copperweft_fab::export::package(&board, &copperweft_fab::export::ExportOptions::default())
            .expect("the fabrication files");
    let dir = std::env::temp_dir().join(format!("copperweft-app-package-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    let below = dir.join("fab");
    std::fs::create_dir_all(&below).expect("a place for the package");
    for (file, text) in &files {
        std::fs::write(below.join(file), text).expect("a fabrication file");
    }
    dir
}

mod command_line {
    use super::*;
    use crate::{Start, start};

    /// ★ An option before the verb (`--library <dir> do …`) is refused, not
    /// taken for a project to open in the window: a script would wait for ever.
    #[test]
    fn an_unknown_option_is_not_a_project_to_open() {
        assert_eq!(
            start(Some("--library")),
            Start::Refused("--library".to_owned())
        );
        assert_eq!(start(Some("--help")), Start::Help);
        assert_eq!(start(Some("-h")), Start::Help);
        assert_eq!(
            start(Some("--demo")),
            Start::Window {
                path: None,
                demo: true
            }
        );
        assert_eq!(
            start(Some("board.cwft")),
            Start::Window {
                path: Some(PathBuf::from("board.cwft")),
                demo: false
            }
        );
        assert_eq!(
            start(None),
            Start::Window {
                path: None,
                demo: false
            }
        );
    }
}

mod board_files {
    use super::*;
    use copperweft_view::ToolState;

    /// **The design survives being saved and reopened.**
    ///
    /// In a manual environment, if this breaks, the person loses their work.
    /// It is the only round trip that can be checked without opening a window, so it is pinned
    /// down here.
    #[test]
    fn a_board_survives_being_saved_and_reopened() {
        let mut board = demo_board();
        let mut editor = Editor::new(CopperLayer(0), Nm::new(200_000));
        editor.set_tool(Tool::Route);
        // From R1's right pad to pin 1 of J1, going round the back on the way
        editor.click(
            &mut board,
            copperweft_geom::Point::new(mm("-3.25").unwrap(), mm("3").unwrap()),
            Modifiers::default(),
        );
        editor.click(
            &mut board,
            copperweft_geom::Point::new(mm("0").unwrap(), mm("3").unwrap()),
            Modifiers::default(),
        );
        editor.set_layer(&mut board, CopperLayer(3));
        editor.click(
            &mut board,
            copperweft_geom::Point::new(mm("6").unwrap(), mm("1.905").unwrap()),
            Modifiers::default(),
        );
        editor.finish(&mut board);

        let before = (
            board.tracks.len(),
            board.vias.len(),
            board.components.len(),
            board.outline.len(),
        );
        assert!(
            before.0 >= 1 && before.1 == 1,
            "no track or no via was made"
        );

        let text = serde_json::to_string(&board).expect("write out");
        let again: Board = serde_json::from_str(&text).expect("read back");
        assert_eq!(
            (
                again.tracks.len(),
                again.vias.len(),
                again.components.len(),
                again.outline.len()
            ),
            before,
            "the contents changed in the round trip"
        );
        let mine: Vec<_> = board.tracks.iter().map(|(_, t)| t.points.clone()).collect();
        let theirs: Vec<_> = again.tracks.iter().map(|(_, t)| t.points.clone()).collect();
        assert_eq!(
            mine, theirs,
            "the track coordinates changed in the round trip"
        );
    }

    /// The demo board starts in a state you can work on. Without pads not a single track can be
    /// routed.
    #[test]
    fn the_demo_board_has_something_to_route_between() {
        let board = demo_board();
        let pads: usize = board
            .components
            .iter()
            .filter_map(|(_, component)| board.footprints.get(component.footprint))
            .map(|footprint| footprint.pads.len())
            .sum();
        assert!(pads >= 8, "there are only {pads} pads");
        assert!(
            !board.outline.is_empty(),
            "without a board outline it does not look like a board"
        );
    }

    /// A view of size 0 does not panic (this happens right after startup).
    #[test]
    fn a_zero_sized_view_does_not_panic() {
        let app = App::with(demo_board(), None, String::new());
        let scene = copperweft_render::build(
            &app.board,
            &app.camera,
            Viewport::new(0.0, 0.0),
            app.editor.selection(),
            &ToolState::Idle,
            None,
            &app.render,
        );
        let _ = scene.len();
    }
}

mod live_drc {
    use super::*;

    /// **Live DRC actually finds violations.**
    ///
    /// If violations are not visible while routing, the person does not notice until the end.
    /// Place two tracks deliberately close together and check that they get marked.
    #[test]
    fn two_nets_too_close_are_marked() {
        use copperweft_model::{Net, NetPin, PinRef, Track};

        let mut app = App::with(Board::new(), None, String::new());
        app.drc.on = true;

        let mut netlist = copperweft_model::Netlist::new();
        let a = netlist.add(Net::new("A").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let b = netlist.add(Net::new("B").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;

        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        app.rules.track_width = mmv("0.15");
        for (net, y) in [(a, "0"), (b, "0.16")] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv("0"), mmv(y)),
                copperweft_geom::Point::new(mmv("5"), mmv(y)),
                mmv("0.15"),
                CopperLayer(0),
            );
            track.net = Some(net);
            app.board.tracks.insert(track);
        }

        app.invalidate_drc();
        app.refresh_drc();
        assert!(
            !app.drc.marks.is_empty(),
            "two tracks that are too close are not marked"
        );
    }

    /// **Turn it off and on again, and the violations show again**, without waiting for the
    /// next edit: turning it off clears "already checked" along with the marks.
    #[test]
    fn turning_it_back_on_shows_the_violations_again() {
        use copperweft_model::{Net, NetPin, PinRef, Track};

        let mut app = App::with(Board::new(), None, String::new());
        let mut netlist = copperweft_model::Netlist::new();
        let a = netlist.add(Net::new("A").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let b = netlist.add(Net::new("B").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        for (net, y) in [(a, "0"), (b, "0.16")] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv("0"), mmv(y)),
                copperweft_geom::Point::new(mmv("5"), mmv(y)),
                mmv("0.15"),
                CopperLayer(0),
            );
            track.net = Some(net);
            app.board.tracks.insert(track);
        }
        app.drc.on = true;
        app.refresh_drc();
        let marks = app.drc.marks.len();
        assert!(marks > 0);

        app.drc.on = false;
        app.refresh_drc();
        app.drc.on = true;
        app.refresh_drc();
        assert_eq!(
            app.drc.marks.len(),
            marks,
            "the violations vanished after turning it back on"
        );
    }

    /// **A check run in the background delivers the same result without stalling a frame.**
    ///
    /// Waiting for the check on the first frame would keep the window of a large project
    /// from appearing. In the window the check goes to another thread, and the result that
    /// arrives is picked up on a later frame.
    #[test]
    fn a_background_check_arrives_without_blocking_the_frame() {
        use copperweft_model::{Net, NetPin, PinRef, Track};

        let mut app = App::with(Board::new(), None, String::new());
        let mut netlist = copperweft_model::Netlist::new();
        let a = netlist.add(Net::new("A").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let b = netlist.add(Net::new("B").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        for (net, y) in [(a, "0"), (b, "0.16")] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv("0"), mmv(y)),
                copperweft_geom::Point::new(mmv("5"), mmv(y)),
                mmv("0.15"),
                CopperLayer(0),
            );
            track.net = Some(net);
            app.board.tracks.insert(track);
        }
        app.drc.on = true;
        let expected = drc_outcome(&app.board, &app.rules);
        assert!(!expected.0.is_empty());

        app.drc.background = true;
        let ctx = egui::Context::default();
        app.refresh_drc_for_frame(&ctx);
        assert!(app.drc_running(), "the check has not started");
        // Run frames until it arrives. One frame does not wait, so cut off by time, not by count.
        let started = std::time::Instant::now();
        while app.drc_running() {
            assert!(
                started.elapsed().as_secs() < 30,
                "the result does not arrive"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
            app.refresh_drc_for_frame(&ctx);
        }
        assert_eq!((app.drc.marks.clone(), app.drc.rats.clone()), expected);
        assert_eq!(app.drc.checked, Some(app.editor.edits()));

        // If nothing changed, do not run it again.
        app.refresh_drc_for_frame(&ctx);
        assert!(!app.drc_running(), "checking the same board again");
    }

    /// With enough separation the marks go away.
    #[test]
    fn well_separated_copper_is_not_marked() {
        use copperweft_model::{Net, NetPin, PinRef, Track};

        let mut app = App::with(Board::new(), None, String::new());
        app.drc.on = true;
        let mut netlist = copperweft_model::Netlist::new();
        let a = netlist.add(Net::new("A").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let b = netlist.add(Net::new("B").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;

        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        app.rules.track_width = mmv("0.15");
        for (net, y) in [(a, "0"), (b, "3")] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv("0"), mmv(y)),
                copperweft_geom::Point::new(mmv("5"), mmv(y)),
                mmv("0.15"),
                CopperLayer(0),
            );
            track.net = Some(net);
            app.board.tracks.insert(track);
        }
        app.invalidate_drc();
        app.refresh_drc();
        assert!(app.drc.marks.is_empty(), "{:?}", app.drc.marks);
    }

    /// **Not run while it is off.** A heavy check must not run every frame.
    #[test]
    fn turning_it_off_clears_the_marks() {
        let mut app = App::with(demo_board(), None, String::new());
        app.drc.on = true;
        app.refresh_drc();
        app.drc.on = false;
        app.refresh_drc();
        assert!(app.drc.marks.is_empty());
    }
}

mod ratsnest_view {
    use super::*;
    use copperweft_model::{Net, NetPin, PinRef, Track};

    fn two_islands() -> (Board, copperweft_model::Netlist) {
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let mut board = Board::new();
        let mut netlist = copperweft_model::Netlist::new();
        let net = netlist.add(Net::new("N1").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        for x in ["0", "5"] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv(x), Nm::ZERO),
                copperweft_geom::Point::new(mmv(x) + mmv("1"), Nm::ZERO),
                mmv("0.2"),
                CopperLayer(0),
            );
            track.net = Some(net);
            board.tracks.insert(track);
        }
        (board, netlist)
    }

    /// **Unrouted connections show as lines.** A count alone gives the person nothing to act on.
    #[test]
    fn an_unfinished_net_shows_a_line() {
        let (board, netlist) = two_islands();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.drc.on = true;
        app.invalidate_drc();
        app.refresh_drc();
        assert_eq!(app.drc.rats.len(), 1, "no line for the unrouted connection");
    }

    /// **Connect it and the line goes away.** Progress is visible as it happens.
    #[test]
    fn finishing_the_net_clears_the_line() {
        let (board, netlist) = two_islands();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.drc.on = true;
        app.invalidate_drc();
        app.refresh_drc();
        assert_eq!(app.drc.rats.len(), 1);

        // Draw by hand the one track that joins the islands
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let net = app.board.tracks.iter().next().unwrap().1.net;
        let mut bridge = Track::segment(
            copperweft_geom::Point::new(mmv("0.5"), Nm::ZERO),
            copperweft_geom::Point::new(mmv("5.5"), Nm::ZERO),
            mmv("0.2"),
            CopperLayer(0),
        );
        bridge.net = net;
        app.board.tracks.insert(bridge);
        app.invalidate_drc();
        app.refresh_drc();
        assert!(app.drc.rats.is_empty(), "connected, but the line remains");
    }
}

mod zones {
    use super::*;
    use copperweft_geom::{Aabb, Contour, Point};
    use copperweft_model::{Net, NetPin, PinRef, Track, Zone};

    /// **The machine fills inside the shape the person drew.**
    #[test]
    fn a_hand_drawn_zone_gets_filled() {
        let mut app = App::with(Board::new(), None, String::new());
        app.board
            .outline
            .push(Contour::from_aabb(Aabb::from_corners(
                pt("-10", "-10"),
                pt("10", "10"),
            )));
        app.board.zones.insert(Zone::new(
            Contour::from_aabb(Aabb::from_corners(pt("-5", "-5"), pt("5", "5"))),
            vec![CopperLayer(0)],
            mmv("0.2"),
            mmv("0.2"),
        ));
        assert_eq!(app.refill_zones(), 1);
        let zone = app.board.zones.iter().next().unwrap().1;
        let filled = zone.filled.as_ref().expect("not filled");
        assert!(!filled.is_empty(), "the fill result is empty");
    }

    /// **It backs away from copper of other nets.** Otherwise it shorts.
    #[test]
    fn a_fill_backs_away_from_other_nets() {
        let mut app = App::with(Board::new(), None, String::new());
        let mut netlist = copperweft_model::Netlist::new();
        let other = netlist.add(Net::new("X").with_pins([NetPin::new(PinRef::new("A", "1"))]));
        app.board.netlist = netlist;

        app.board
            .outline
            .push(Contour::from_aabb(Aabb::from_corners(
                pt("-10", "-10"),
                pt("10", "10"),
            )));
        let mut track = Track::segment(pt("-5", "0"), pt("5", "0"), mmv("0.5"), CopperLayer(0));
        track.net = Some(other);
        app.board.tracks.insert(track);
        app.board.zones.insert(Zone::new(
            Contour::from_aabb(Aabb::from_corners(pt("-5", "-5"), pt("5", "5"))),
            vec![CopperLayer(0)],
            mmv("0.3"),
            mmv("0.2"),
        ));
        app.refill_zones();

        let zone = app.board.zones.iter().next().unwrap().1;
        let filled = zone.filled.as_ref().expect("not filled");
        // No copper comes right on top of the track
        let on_the_track = filled.iter().any(|polygon| {
            polygon.contains_point(pt("0", "0")) != copperweft_geom::Containment::Outside
        });
        assert!(!on_the_track, "filling over a track of another net");
        // Places away from the track are filled
        let away = filled.iter().any(|polygon| {
            polygon.contains_point(pt("0", "3")) != copperweft_geom::Containment::Outside
        });
        assert!(away, "places away from the track are not filled either");
    }

    /// A board with one component placed inside a zone. Pad 1 is `GND`, pad 2 is `SIG`.
    fn chip_under_a_plane(layer: CopperLayer) -> (App, copperweft_model::NetId) {
        use copperweft_model::{Component, Footprint, Pad, PadShape};
        let mut app = App::with(Board::new(), None, String::new());
        app.board
            .outline
            .push(Contour::from_aabb(Aabb::from_corners(
                pt("-10", "-10"),
                pt("10", "10"),
            )));
        let mut chip = Footprint::new("R");
        for (name, x) in [("1", "-1"), ("2", "1")] {
            chip.pads.push(Pad::smd(
                name,
                PadShape::Rect {
                    width: mmv("0.8"),
                    height: mmv("0.8"),
                },
                pt(x, "0"),
            ));
        }
        let chip = app.board.footprints.insert(chip);
        app.board
            .components
            .insert(Component::new("R1", chip, pt("0", "0")));
        let mut netlist = copperweft_model::Netlist::new();
        let gnd = netlist.add(Net::new("GND").with_pins([NetPin::new(PinRef::new("R1", "1"))]));
        netlist.add(Net::new("SIG").with_pins([NetPin::new(PinRef::new("R1", "2"))]));
        app.board.netlist = netlist;
        let mut zone = Zone::new(
            Contour::from_aabb(Aabb::from_corners(pt("-5", "-5"), pt("5", "5"))),
            vec![layer],
            mmv("0.3"),
            mmv("0.2"),
        );
        zone.net = Some(gnd);
        app.board.zones.insert(zone);
        app.refill_zones();
        (app, gnd)
    }

    fn filled_at(app: &App, at: Point) -> bool {
        app.board.zones.iter().any(|(_, zone)| {
            zone.filled.as_ref().is_some_and(|polygons| {
                polygons
                    .iter()
                    .any(|p| p.contains_point(at) != copperweft_geom::Containment::Outside)
            })
        })
    }

    /// **It backs away from pads of other nets too.** Otherwise the GND zone covers
    /// the signal pins and everything shorts.
    #[test]
    fn a_fill_backs_away_from_pads_of_other_nets() {
        let (app, _) = chip_under_a_plane(CopperLayer(0));
        assert!(!filled_at(&app, pt("1", "0")), "filling over the SIG pad");
        assert!(
            filled_at(&app, pt("0", "3")),
            "a place away from the pads is not filled"
        );
        let clearance = clearance_messages(&app);
        assert!(
            clearance.is_empty(),
            "pad and zone are too close: {clearance:?}"
        );
    }

    /// It joins pads of its own net. **Otherwise the GND pads float.**
    #[test]
    fn a_fill_joins_pads_of_its_own_net() {
        let (app, _) = chip_under_a_plane(CopperLayer(0));
        let items = copperweft_drc::items(
            &app.board,
            &app.board.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let rats = copperweft_drc::ratsnest(&items);
        let pad = pt("-1", "0");
        assert!(
            rats.iter().all(|(a, b)| *a != pad && *b != pad),
            "the GND pad is not connected to the zone: {rats:?}"
        );
    }

    /// **A surface SMD pad does not get in the way of an inner-layer zone.** Avoiding pads
    /// without looking at the layer leaves the inner GND plane full of component-shaped holes.
    #[test]
    fn an_inner_plane_ignores_surface_pads() {
        let (app, _) = chip_under_a_plane(CopperLayer(1));
        assert!(
            filled_at(&app, pt("1", "0")),
            "even the inner layer under a surface pad is cut out"
        );
    }

    /// Refilling also reruns DRC. **Never show a stale verdict.**
    #[test]
    fn refilling_invalidates_the_drc_result() {
        let mut app = App::with(demo_board(), None, String::new());
        app.drc.on = true;
        app.invalidate_drc();
        app.refresh_drc();
        let before = app.drc.checked;
        app.refill_zones();
        assert_ne!(app.drc.checked, before, "the check is still the old one");
    }
}

mod proposals {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape, PinRef};

    /// A board where two pads belong to one net. They are not yet connected by copper.
    fn two_pads() -> (Board, copperweft_model::Netlist) {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-10", "-10"),
            pt("10", "10"),
        )));
        let mut footprint = Footprint::new("PAD");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("A", fp, pt("-5", "0")));
        board
            .components
            .insert(Component::new("B", fp, pt("5", "0")));

        let mut netlist = copperweft_model::Netlist::new();
        netlist.add(Net::new("N1").with_pins([
            NetPin::new(PinRef::new("A", "1")),
            NetPin::new(PinRef::new("B", "1")),
        ]));
        (board, netlist)
    }

    /// The board with B moved to (5, 3). A straight connection would be at a 31° slant.
    fn two_pads_askew() -> (Board, copperweft_model::Netlist) {
        let (mut board, netlist) = two_pads();
        for component in board.components.values_mut() {
            if component.reference == "B" {
                component.at = pt("5", "3");
            }
        }
        (board, netlist)
    }

    /// The number of segments that are at none of 0°, 45° or 90°.
    fn odd_angles(tracks: &[copperweft_model::Track]) -> usize {
        tracks
            .iter()
            .flat_map(|track| track.points.windows(2))
            .filter(|pair| {
                let (dx, dy) = (pair[1].x - pair[0].x, pair[1].y - pair[0].y);
                !(dx == Nm::ZERO || dy == Nm::ZERO || dx.abs() == dy.abs())
            })
            .count()
    }

    /// ★ Surplus bends are merged at the end. Track angles are only 0°, 45° and 90°.
    ///
    /// From (-5, 0) to (5, 3) the path on the grid can be a fine staircase.
    /// With nothing around, connect with two segments, "a 45° diagonal and a horizontal".
    /// Never a single segment at an odd angle.
    #[test]
    fn a_route_with_nothing_in_the_way_is_one_bend_at_45_degrees() {
        let (board, netlist) = two_pads_askew();
        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert_eq!(failed, 0);
        let tracks = proposed_tracks(&set);
        assert_eq!(tracks.len(), 1, "{tracks:?}");
        assert_eq!(
            tracks[0].points.len(),
            3,
            "there should be one bend: {:?}",
            tracks[0].points
        );
        assert_eq!(odd_angles(&tracks), 0, "{:?}", tracks[0].points);
    }

    /// ★ Even when straightening, the distance to other copper is kept.
    ///
    /// Put a pad of another net in the middle of the straight connection. The route keeps a
    /// bend to avoid it, and accepting it produces no DRC violation.
    #[test]
    fn straightening_does_not_cut_through_other_copper() {
        let (mut board, mut netlist) = two_pads_askew();
        let fp = *board.footprints.iter().next().expect("footprint").0;
        board
            .components
            .insert(Component::new("X", fp, pt("0", "1.5")));
        netlist.add(Net::new("OTHER").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.drc.on = true;
        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        let tracks = proposed_tracks(&proposal.set);
        assert!(
            tracks.iter().map(|t| t.points.len()).sum::<usize>() > 2,
            "cut through the obstacle with a single segment: {tracks:?}"
        );
        app.accept_proposal();
        let errors: Vec<String> = drc_errors(&app).into_iter().map(|v| v.message).collect();
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// ★ Branch points are not moved. If three pads are one net, they are still connected after
    /// straightening.
    #[test]
    fn straightening_keeps_branches_connected() {
        let (mut board, mut netlist) = two_pads_askew();
        let fp = *board.footprints.iter().next().expect("footprint").0;
        board
            .components
            .insert(Component::new("C", fp, pt("1", "-6")));
        if let Some(net) = netlist.find_by_name_mut("N1") {
            net.pins.push(NetPin::new(PinRef::new("C", "1")));
        }
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.drc.on = true;
        app.propose();
        app.accept_proposal();
        let errors: Vec<String> = drc_errors(&app).into_iter().map(|v| v.message).collect();
        assert!(errors.is_empty(), "{errors:?}");
        app.refresh_drc();
        assert!(app.drc.rats.is_empty(), "the connection was broken");
    }

    /// **The machine's output is a proposal first.** It does not go into the board yet.
    #[test]
    fn a_proposal_does_not_touch_the_board() {
        let (board, netlist) = two_pads();
        let before = board.tracks.len();
        let (set, _) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert!(!set.is_empty(), "nothing was proposed");
        assert_eq!(
            board.tracks.len(),
            before,
            "the board changed at proposal time"
        );
    }

    /// **Whatever layer is selected, it routes on the outer layers where the pads are**: pressed
    /// right after drawing a zone (L4 selected), it still reaches the SMD pads on the top.
    #[test]
    fn the_router_uses_the_outer_layers_whatever_is_selected() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.set_layer(CopperLayer(3));
        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        let layers: Vec<CopperLayer> = proposal
            .set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::AddTrack { track, .. } => Some(track.layer),
                _ => None,
            })
            .collect();
        assert!(
            layers.contains(&CopperLayer(0)),
            "the top-side SMD pads are not connected on the top: {layers:?}"
        );
    }

    /// The diff carries "what will be added" as numbers. Nobody is made to accept without looking.
    #[test]
    fn the_diff_says_what_would_change() {
        let (board, netlist) = two_pads();
        let (set, _) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        let diff = copperweft_edit::diff(&board, &set);
        assert!(diff.added_tracks >= 1, "{diff:?}");
        assert!(diff.added_length > Nm::ZERO, "the total length is 0");
        assert_eq!(diff.touched_nets.len(), 1);
    }

    /// **After accepting, a single undo restores the original.**
    #[test]
    fn accepting_is_one_undo() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        let before = app.board.tracks.len();
        let (set, failed) = propose_routes(
            &app.board,
            &app.board.netlist,
            &ruleset_for(&app.board.netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        app.proposal = Some(Proposal::new(&app.board, set, failed));
        app.accept_proposal();
        assert!(
            app.board.tracks.len() > before,
            "accepted, but no copper was added"
        );
        app.editor.undo(&mut app.board);
        assert_eq!(
            app.board.tracks.len(),
            before,
            "one undo does not restore it"
        );
    }

    /// **Autorouted vias follow the "via diameter" and "drill diameter" on screen**: changing
    /// the settings changes the autorouter's vias.
    #[test]
    fn autorouted_vias_follow_the_via_rule() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        // A wall (another net) blocking the top layer vertically. The only way is round the back
        let wall = app
            .board
            .netlist
            .add(Net::new("WALL").with_pins([NetPin::new(PinRef::new("Q", "1"))]));
        let mut track = copperweft_model::Track::segment(
            pt("0", "-9.5"),
            pt("0", "9.5"),
            mmv("1"),
            CopperLayer(0),
        );
        track.net = Some(wall);
        app.board.tracks.insert(track);
        app.rules.via_diameter = mmv("0.8");
        app.rules.via_drill = mmv("0.4");
        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        let vias: Vec<(Nm, Nm)> = proposal
            .set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::AddVia { via, .. } => Some((via.diameter, via.drill)),
                _ => None,
            })
            .collect();
        assert!(!vias.is_empty(), "no via was used");
        assert!(
            vias.iter().all(|v| *v == (mmv("0.8"), mmv("0.4"))),
            "{vias:?}"
        );
    }

    /// **So do the vias a person places** by changing layer while routing by hand, and
    /// they go through the whole board as the autorouter's do. **What was drawn by hand
    /// is the person's**: `board remove` leaves it.
    #[test]
    fn hand_placed_vias_follow_the_via_rule() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.rules.via_diameter = mmv("0.8");
        app.rules.via_drill = mmv("0.4");
        app.editor.set_tool(Tool::Route);
        for at in [pt("0", "8"), pt("2", "8")] {
            app.editor.click(&mut app.board, at, Modifiers::default());
        }
        app.set_layer(CopperLayer(1));
        app.editor.finish(&mut app.board);
        let via = app.board.vias.values().next().expect(&app.status);
        assert_eq!((via.diameter, via.drill), (mmv("0.8"), mmv("0.4")));
        assert_eq!(
            (via.from, via.to),
            (app.board.stackup.top(), app.board.stackup.bottom())
        );
        let (track, via) = (
            *app.board.tracks.iter().next().expect("a track").0,
            *app.board.vias.iter().next().expect("a via").0,
        );
        let names = [format!("track#{track}"), format!("via#{via}")];
        let why = app
            .remove_copper(&[&names[0], &names[1]])
            .expect_err("removed a person's copper");
        assert_eq!(why.len(), 2, "{why:?}");
        assert_eq!((app.board.tracks.len(), app.board.vias.len()), (1, 1));
    }

    /// **Existing copper of the same net is not an obstacle.** As with an antenna feed line,
    /// the machine connects to a pad right beside a track the person has routed part of the
    /// way: the surroundings of the pad are not closed off by its own net's track.
    #[test]
    fn the_router_can_reach_past_copper_of_its_own_net() {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-5", "-5"),
            pt("5", "8"),
        )));
        let mut chip = Footprint::new("C");
        for (name, x) in [("1", "-0.5"), ("2", "0.5")] {
            chip.pads.push(Pad::smd(
                name,
                PadShape::Rect {
                    width: mmv("0.5"),
                    height: mmv("0.6"),
                },
                pt(x, "0"),
            ));
        }
        let chip = board.footprints.insert(chip);
        // Put two chips 2 mm apart and make A.2 and B.1 the same net
        board
            .components
            .insert(Component::new("A", chip, pt("-1", "0")));
        board
            .components
            .insert(Component::new("B", chip, pt("1.2", "0")));
        let mut netlist = copperweft_model::Netlist::new();
        let net = netlist.add(Net::new("N").with_pins([
            NetPin::new(PinRef::new("A", "2")),
            NetPin::new(PinRef::new("B", "1")),
        ]));
        // A thick track the person drew straight up from A.2 (locked)
        let mut feed = copperweft_model::Track::segment(
            pt("-0.5", "0"),
            pt("-0.5", "6"),
            mmv("0.5"),
            CopperLayer(0),
        );
        feed.net = Some(net);
        feed.provenance.locked = true;
        board.tracks.insert(feed);

        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert_eq!(
            failed,
            0,
            "blocked by its own track ({} changes)",
            set.len()
        );

        let mut after = board.clone();
        after.netlist = netlist.clone();
        copperweft_edit::apply(&mut after, &set).expect("apply");
        let items = copperweft_drc::items(
            &after,
            &after.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        assert!(copperweft_drc::ratsnest(&items).is_empty(), "not connected");
        let report = copperweft_drc::check(&copperweft_drc::DrcInput::new(
            &items,
            &ruleset_for(&after.netlist),
            4,
        ));
        let errors: Vec<String> = report.errors().map(|v| v.message.clone()).collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }

    /// **Accepting refills the zones.** With the old fill left in place, tracks the machine
    /// routed would overlap zones of other nets and the fabrication files could not be produced.
    #[test]
    fn accepting_refills_the_planes() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        let gnd = app
            .board
            .netlist
            .add(Net::new("GND").with_pins([NetPin::new(PinRef::new("Z", "1"))]));
        let mut zone = copperweft_model::Zone::new(
            Contour::from_aabb(Aabb::from_corners(pt("-9", "-9"), pt("9", "9"))),
            vec![CopperLayer(0), CopperLayer(3)],
            mmv("0.2"),
            mmv("0.2"),
        );
        zone.net = Some(gnd);
        app.board.zones.insert(zone);
        app.refill_zones();
        app.propose();
        assert!(app.proposal.is_some(), "{}", app.status);
        app.accept_proposal();

        let clearance = clearance_messages(&app);
        assert!(
            clearance.is_empty(),
            "overlapped the old fill: {clearance:?}"
        );
    }

    /// **A net that is already connected is not rerouted.** The person's work is not erased.
    #[test]
    fn a_finished_net_is_left_alone() {
        let (mut board, netlist) = two_pads();
        let net = netlist.iter().next().map(|(id, _)| id);
        let mut bridge = copperweft_model::Track::segment(
            pt("-5", "0"),
            pt("5", "0"),
            mmv("0.2"),
            CopperLayer(0),
        );
        bridge.net = net;
        board.tracks.insert(bridge);

        let (set, _) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert!(set.is_empty(), "tried to reroute although it is connected");
    }

    /// Discarding leaves nothing behind.
    #[test]
    fn discarding_a_proposal_changes_nothing() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        let before = app.board.tracks.len();
        let (set, failed) = propose_routes(
            &app.board,
            &app.board.netlist,
            &ruleset_for(&app.board.netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        app.proposal = Some(Proposal::new(&app.board, set, failed));
        app.proposal = None;
        assert_eq!(app.board.tracks.len(), before);
        assert!(!app.editor.can_undo());
    }

    /// **Not a choice between taking everything and discarding everything.** A single change can
    /// be left out.
    #[test]
    fn a_single_change_can_be_left_out() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        let (set, failed) = propose_routes(
            &app.board,
            &app.board.netlist,
            &ruleset_for(&app.board.netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        let mut proposal = Proposal::new(&app.board, set, failed);
        let total = proposal.keep.len();
        assert!(total >= 1);
        proposal.keep[0] = false;
        assert_eq!(proposal.accepted().len(), total - 1);
    }

    /// Routes the same board with only the role of the net changed.
    fn propose_with_role(role: copperweft_model::NetRole) -> (ChangeSet, usize) {
        let (board, mut netlist) = two_pads();
        netlist.find_by_name_mut("N1").expect("N1").role = role;
        let rules = ruleset_for(&netlist);
        propose_routes(
            &board,
            &netlist,
            &rules,
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal")
    }

    fn proposed_tracks(set: &ChangeSet) -> Vec<copperweft_model::Track> {
        set.changes
            .iter()
            .filter_map(|change| match change {
                Change::AddTrack { track, .. } => Some((**track).clone()),
                _ => None,
            })
            .collect()
    }

    /// ★ The role sets the track width. **It is decided by what the net is, not by the pen width
    /// on screen.**
    #[test]
    fn the_role_of_a_net_sets_the_width_the_router_uses() {
        let (plain, _) = propose_with_role(copperweft_model::NetRole::Unknown);
        let plain_tracks = proposed_tracks(&plain);
        assert!(!plain_tracks.is_empty(), "nothing was proposed");
        assert!(
            plain_tracks.iter().all(|t| t.width == mmv("0.2")),
            "an unclassified net keeps the width chosen on screen"
        );

        let (power, _) = propose_with_role(copperweft_model::NetRole::Power);
        let power_tracks = proposed_tracks(&power);
        assert!(!power_tracks.is_empty(), "the power net was not routed");
        assert!(
            power_tracks.iter().all(|t| t.width == mmv("0.4")),
            "the power track width does not come from the role: {:?}",
            power_tracks.iter().map(|t| t.width).collect::<Vec<_>>()
        );
    }

    /// ★ RF never leaves the top layer. **The moment it drops to an inner layer the matching
    /// is lost.**
    #[test]
    fn an_rf_net_never_leaves_the_top_layer() {
        let (rf, _) = propose_with_role(copperweft_model::NetRole::Rf);
        let tracks = proposed_tracks(&rf);
        assert!(!tracks.is_empty(), "the RF net was not routed");
        assert!(
            tracks.iter().all(|t| t.layer == CopperLayer(0)),
            "went to an inner layer: {:?}",
            tracks.iter().map(|t| t.layer).collect::<Vec<_>>()
        );
        assert_eq!(
            rf.changes
                .iter()
                .filter(|change| matches!(change, Change::AddVia { .. }))
                .count(),
            0,
            "a via was placed on the RF net"
        );
    }

    /// Fragile nets are routed first. After congestion no good path is left.
    #[test]
    fn the_fragile_roles_are_routed_first() {
        let policy = copperweft_rules::RolePolicy::default();
        assert!(
            policy.priority_of(copperweft_model::NetRole::Rf)
                < policy.priority_of(copperweft_model::NetRole::Ground)
        );
        assert!(
            policy.priority_of(copperweft_model::NetRole::AnalogSense)
                < policy.priority_of(copperweft_model::NetRole::Digital)
        );
    }

    /// Selecting nothing puts nothing in.
    #[test]
    fn accepting_nothing_changes_nothing() {
        let (board, netlist) = two_pads();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        let before = app.board.tracks.len();
        let (set, failed) = propose_routes(
            &app.board,
            &app.board.netlist,
            &ruleset_for(&app.board.netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        let mut proposal = Proposal::new(&app.board, set, failed);
        proposal.keep.iter_mut().for_each(|keep| *keep = false);
        app.proposal = Some(proposal);
        app.accept_proposal();
        assert_eq!(app.board.tracks.len(), before);
    }
}

mod from_scratch {
    use super::*;

    /// **A board can be started from nothing.**
    ///
    /// Part library → place components → route tracks → DRC passes, driven
    /// only through the same entry points as the window.
    #[test]
    fn a_person_can_start_a_board_from_nothing() {
        let mut app = App::with(Board::new(), None, String::new());
        assert_eq!(app.board.components.len(), 0);

        // Create two from the library and place them
        let mut placed: Vec<copperweft_geom::Point> = Vec::new();
        for (index, at) in [("-4", "0"), ("4", "0")].iter().enumerate() {
            let (_, footprint) = catalogue()
                .into_iter()
                .find(|(name, _)| *name == "Chip 0603")
                .expect("0603");
            let id = match app
                .board
                .footprints
                .iter()
                .find(|(_, have)| have.name == footprint.name)
                .map(|(id, _)| *id)
            {
                Some(id) => id,
                None => app.board.footprints.insert(footprint),
            };
            let point = copperweft_geom::Point::new(
                mm(at.0).unwrap_or(Nm::ZERO),
                mm(at.1).unwrap_or(Nm::ZERO),
            );
            app.editor
                .place_component(&mut app.board, id, format!("R{}", index + 1), point);
            placed.push(point);
        }
        assert_eq!(app.board.components.len(), 2);

        // Connect the facing pads by hand
        let footprint = app.board.footprints.iter().next().unwrap().1.clone();
        let right = footprint
            .pads
            .iter()
            .find(|pad| pad.name == "2")
            .expect("pad 2")
            .at;
        let left = footprint
            .pads
            .iter()
            .find(|pad| pad.name == "1")
            .expect("pad 1")
            .at;
        let from = copperweft_geom::Point::new(placed[0].x + right.x, placed[0].y + right.y);
        let to = copperweft_geom::Point::new(placed[1].x + left.x, placed[1].y + left.y);

        app.editor.set_tool(Tool::Route);
        app.editor.click(&mut app.board, from, Modifiers::default());
        app.editor.click(&mut app.board, to, Modifiers::default());
        app.editor.finish(&mut app.board);
        assert_eq!(app.board.tracks.len(), 1, "the track was not routed");

        let track = app.board.tracks.iter().next().unwrap().1;
        assert_eq!(
            track.points.first(),
            Some(&from),
            "does not start at the pad"
        );
        assert_eq!(track.points.last(), Some(&to), "does not end at the pad");

        // Undoing everything returns to a blank board
        while app.editor.can_undo() {
            app.editor.undo(&mut app.board);
        }
        assert_eq!(
            app.board.components.len(),
            0,
            "does not return to a blank board"
        );
        assert_eq!(app.board.tracks.len(), 0);
    }

    /// **The same footprint is kept only once.** Adding one per press bloats the board.
    #[test]
    fn the_same_footprint_is_kept_once() {
        let mut app = App::with(Board::new(), None, String::new());
        let (_, footprint) = catalogue()
            .into_iter()
            .find(|(name, _)| *name == "Chip 0603")
            .expect("0603");
        let id = app.board.footprints.insert(footprint.clone());
        for index in 0..3 {
            let existing = app
                .board
                .footprints
                .iter()
                .find(|(_, have)| have.name == footprint.name)
                .map(|(id, _)| *id);
            assert_eq!(existing, Some(id), "it grew on pass {index}");
        }
        assert_eq!(app.board.footprints.len(), 1);
    }

    /// Everything in the library has a shape that can be placed.
    #[test]
    fn every_catalogue_entry_is_usable() {
        for (label, footprint) in catalogue() {
            assert!(!footprint.pads.is_empty(), "{label} has no pads");
            assert!(footprint.courtyard.is_some(), "{label} has no courtyard");
        }
    }
}

mod fab_output {
    use super::*;

    /// **From design to fabrication files, all in one window.**
    ///
    /// Create components from nothing, place them, route, draw the board outline, and
    /// produce the full set of fabrication files.
    #[test]
    fn a_board_designed_from_nothing_can_be_exported() {
        let mut app = App::with(Board::new(), None, String::new());
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let pt = |x: &str, y: &str| copperweft_geom::Point::new(mmv(x), mmv(y));

        app.board.outline.push(copperweft_geom::Contour::from_aabb(
            copperweft_geom::Aabb::from_corners(pt("-10", "-10"), pt("10", "10")),
        ));

        let (_, footprint) = catalogue()
            .into_iter()
            .find(|(name, _)| *name == "Chip 0603")
            .expect("0603");
        let id = app.board.footprints.insert(footprint);
        app.editor
            .place_component(&mut app.board, id, "R1", pt("-4", "0"));
        app.editor
            .place_component(&mut app.board, id, "R2", pt("4", "0"));

        app.editor.set_tool(Tool::Route);
        app.editor
            .click(&mut app.board, pt("-3", "0"), Modifiers::default());
        app.editor
            .click(&mut app.board, pt("3", "0"), Modifiers::default());
        app.editor.finish(&mut app.board);
        assert_eq!(app.board.tracks.len(), 1);

        let files = copperweft_fab::export::package(
            &app.board,
            &copperweft_fab::export::ExportOptions::default(),
        )
        .expect("export");

        // Copper for four layers + board outline + solder mask top and bottom + paste top and
        // bottom
        for name in [
            "copper_top_l1.gbr",
            "copper_inner_l2.gbr",
            "copper_inner_l3.gbr",
            "copper_bottom_l4.gbr",
            "profile.gbr",
            "soldermask_top.gbr",
            "soldermask_bottom.gbr",
            "solderpaste_top.gbr",
            "solderpaste_bottom.gbr",
            "silkscreen_top.gbr",
            "PnP.txt",
            "BOM.csv",
            "board.gbrjob",
        ] {
            assert!(files.contains_key(name), "{name} was not produced");
        }
        // **What was written can be read back.**
        for (name, text) in &files {
            if name.ends_with(".gbr") {
                copperweft_fab::gerber::read_layer(text)
                    .unwrap_or_else(|why| panic!("{name}: {why}"));
            }
        }
        // The routed track is on the top copper
        let top = copperweft_fab::gerber::read_layer(&files["copper_top_l1.gbr"]).expect("L1");
        assert!(
            top.primitives.iter().any(|primitive| matches!(
                primitive,
                copperweft_fab::gerber::Primitive::Draw { .. }
            )),
            "the track was not output"
        );
    }

    /// **Nothing is exported while there is a clearance violation.** Otherwise you only notice
    /// once the boards arrive.
    #[test]
    fn a_board_with_a_short_is_not_exported() {
        use copperweft_model::{Net, NetPin, PinRef, Track};

        let mut app = App::with(Board::new(), None, String::new());
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let mut netlist = copperweft_model::Netlist::new();
        let a = netlist.add(Net::new("A").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let b = netlist.add(Net::new("B").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;
        for (net, y) in [(a, "0"), (b, "0.16")] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv("0"), mmv(y)),
                copperweft_geom::Point::new(mmv("5"), mmv(y)),
                mmv("0.15"),
                CopperLayer(0),
            );
            track.net = Some(net);
            app.board.tracks.insert(track);
        }
        app.fab_chosen = Some(std::env::temp_dir().join("copperweft-app-short-fab"));
        app.export();
        assert!(
            app.status.contains("Clearance violations"),
            "tried to export despite the violation: {}",
            app.status
        );
    }

    /// **The window's button and the `fab` command refuse the same boards**: a board
    /// with no outline is written by neither.
    #[test]
    fn a_board_without_an_outline_is_not_exported() {
        let mut app = App::with(Board::new(), None, String::new());
        let dir = std::env::temp_dir().join("copperweft-app-no-outline-fab");
        let _ = std::fs::remove_dir_all(&dir);
        app.fab_chosen = Some(dir.clone());
        app.export();
        assert!(
            app.status.contains("Draw the board outline first"),
            "{}",
            app.status
        );
        assert!(app.write_fab(&dir).is_err());
        assert!(!dir.exists(), "something was written");
    }
}

mod nets_on_hand_drawn_copper {
    use super::*;
    use copperweft_model::{Net, NetPin, PinRef};

    /// **Pressing a pad finds its net.** The person does not have to specify anything.
    #[test]
    fn the_net_under_a_pad_is_found() {
        let mut app = App::with(Board::new(), None, String::new());
        let (_, footprint) = catalogue()
            .into_iter()
            .find(|(name, _)| *name == "Chip 0603")
            .expect("0603");
        let id = app.board.footprints.insert(footprint);
        app.editor.place_component(
            &mut app.board,
            id,
            "R1",
            copperweft_geom::Point::new(Nm::ZERO, Nm::ZERO),
        );

        let mut netlist = copperweft_model::Netlist::new();
        let net = netlist.add(Net::new("N1").with_pins([NetPin::new(PinRef::new("R1", "1"))]));
        app.board.netlist = netlist;

        let pad = app
            .board
            .footprints
            .get(id)
            .expect("footprint")
            .pads
            .iter()
            .find(|pad| pad.name == "1")
            .expect("pad 1")
            .at;
        assert_eq!(app.net_under(pad), Some(net));
        // Nothing at a place far away
        assert_eq!(
            app.net_under(copperweft_geom::Point::new(
                mm("20").unwrap_or(Nm::ZERO),
                Nm::ZERO
            )),
            None
        );
    }

    /// Copper with a net **takes part in the ratsnest**.
    #[test]
    fn hand_drawn_copper_joins_the_ratsnest() {
        let mut app = App::with(Board::new(), None, String::new());
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let mut netlist = copperweft_model::Netlist::new();
        let net = netlist.add(Net::new("N1").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        app.board.netlist = netlist;
        app.drc.on = true;

        app.editor.set_active_net(Some(net));
        app.editor.set_tool(Tool::Route);
        for (a, b) in [(("0", "0"), ("1", "0")), (("5", "0"), ("6", "0"))] {
            app.editor.click(
                &mut app.board,
                copperweft_geom::Point::new(mmv(a.0), mmv(a.1)),
                Modifiers::default(),
            );
            app.editor.click(
                &mut app.board,
                copperweft_geom::Point::new(mmv(b.0), mmv(b.1)),
                Modifiers::default(),
            );
            app.editor.finish(&mut app.board);
        }
        app.refresh_drc();
        assert_eq!(
            app.drc.rats.len(),
            1,
            "hand-drawn copper does not show up as unrouted"
        );
    }
}

mod making_nets {
    use super::*;

    fn app_with_two_parts() -> (App, Vec<copperweft_geom::Point>) {
        let mut app = App::with(Board::new(), None, String::new());
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let (_, footprint) = catalogue()
            .into_iter()
            .find(|(name, _)| *name == "Chip 0603")
            .expect("0603");
        let id = app.board.footprints.insert(footprint);
        let mut spots = Vec::new();
        for (index, x) in ["-4", "4"].iter().enumerate() {
            let at = copperweft_geom::Point::new(mmv(x), Nm::ZERO);
            app.editor
                .place_component(&mut app.board, id, format!("R{}", index + 1), at);
            spots.push(at);
        }
        (app, spots)
    }

    /// **Even a board started from zero can have connections.**
    ///
    /// Create a net and put pads into it, and the connectivity check, the ratsnest
    /// and autorouting all start to work.
    #[test]
    fn a_new_board_can_be_given_nets() {
        let (mut app, spots) = app_with_two_parts();
        let net = app.board.netlist.add(copperweft_model::Net::new("N1"));
        app.zone_net = Some(net);

        let footprint = app.board.footprints.iter().next().unwrap().1.clone();
        let right = footprint
            .pads
            .iter()
            .find(|pad| pad.name == "2")
            .unwrap()
            .at;
        let left = footprint
            .pads
            .iter()
            .find(|pad| pad.name == "1")
            .unwrap()
            .at;
        let from = copperweft_geom::Point::new(spots[0].x + right.x, spots[0].y + right.y);
        let to = copperweft_geom::Point::new(spots[1].x + left.x, spots[1].y + left.y);

        for at in [from, to] {
            app.editor.click(&mut app.board, at, Modifiers::default());
            assert!(
                app.editor
                    .assign_last_pad(&mut app.board, app.zone_net)
                    .is_some(),
                "cannot connect {at}"
            );
        }
        assert_eq!(
            app.board.netlist.get(net).map(|net| net.pins.len()),
            Some(2),
            "the pins were not added"
        );

        // The ratsnest says "not connected yet"
        app.drc.on = true;
        app.refresh_drc();
        assert_eq!(app.drc.rats.len(), 1, "does not show up as unrouted");

        // Route it and it goes away
        app.editor.set_active_net(Some(net));
        app.editor.set_tool(Tool::Route);
        app.editor.click(&mut app.board, from, Modifiers::default());
        app.editor.click(&mut app.board, to, Modifiers::default());
        app.editor.finish(&mut app.board);
        app.refresh_drc();
        assert!(
            app.drc.rats.is_empty(),
            "routed, but still shown as unrouted"
        );
    }

    /// **The same pin is never in two nets.** If it were, the checks would contradict each other.
    #[test]
    fn a_pin_belongs_to_one_net_only() {
        let (mut app, spots) = app_with_two_parts();
        let a = app.board.netlist.add(copperweft_model::Net::new("A"));
        let b = app.board.netlist.add(copperweft_model::Net::new("B"));

        let footprint = app.board.footprints.iter().next().unwrap().1.clone();
        let pad = footprint
            .pads
            .iter()
            .find(|pad| pad.name == "1")
            .unwrap()
            .at;
        let at = copperweft_geom::Point::new(spots[0].x + pad.x, spots[0].y + pad.y);

        app.editor.click(&mut app.board, at, Modifiers::default());
        app.zone_net = Some(a);
        app.editor
            .assign_last_pad(&mut app.board, app.zone_net)
            .expect("to A");
        app.zone_net = Some(b);
        app.editor
            .assign_last_pad(&mut app.board, app.zone_net)
            .expect("to B");

        assert_eq!(app.board.netlist.get(a).map(|net| net.pins.len()), Some(0));
        assert_eq!(app.board.netlist.get(b).map(|net| net.pins.len()), Some(1));
    }

    /// Does nothing unless both a pad and a net are selected.
    #[test]
    fn assigning_needs_both_a_pad_and_a_net() {
        let (mut app, _) = app_with_two_parts();
        assert!(
            app.editor
                .assign_last_pad(&mut app.board, app.zone_net)
                .is_none()
        );
        app.zone_net = Some(app.board.netlist.add(copperweft_model::Net::new("N1")));
        assert!(
            app.editor
                .assign_last_pad(&mut app.board, app.zone_net)
                .is_none(),
            "connected without a pad"
        );
    }
}

mod design_rules {
    use super::*;
    use copperweft_model::{Net, NetPin, PinRef, Track};

    fn two_tracks(gap: &str) -> App {
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let mut app = App::with(Board::new(), None, String::new());
        let mut netlist = copperweft_model::Netlist::new();
        let a = netlist.add(Net::new("A").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let b = netlist.add(Net::new("B").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;
        app.drc.on = true;
        // Use the same minimum track width as the tracks being drawn. If they differ, size
        // violations get mixed in.
        app.rules.track_width = mmv("0.15");
        for (net, y) in [(a, "0"), (b, gap)] {
            let mut track = Track::segment(
                copperweft_geom::Point::new(mmv("0"), mmv(y)),
                copperweft_geom::Point::new(mmv("5"), mmv(y)),
                mmv("0.15"),
                CopperLayer(0),
            );
            track.net = Some(net);
            app.board.tracks.insert(track);
        }
        app
    }

    /// **A rule changed on screen takes effect in the check.** Otherwise the setting is pointless.
    #[test]
    fn tightening_the_rule_creates_violations() {
        // 0.3 mm centre to centre, 0.15 mm wide → the copper gap is 0.15 mm
        let mut app = two_tracks("0.3");
        app.rules.clearance = mm("0.1").unwrap_or(Nm::ZERO);
        app.invalidate_drc();
        app.refresh_drc();
        assert!(app.drc.marks.is_empty(), "0.1 mm should pass");

        app.rules.clearance = mm("0.25").unwrap_or(Nm::ZERO);
        app.invalidate_drc();
        app.refresh_drc();
        assert!(!app.drc.marks.is_empty(), "0.25 mm should fail");
    }

    /// **When a rule changes, the result changes too.** Never show a stale verdict.
    #[test]
    fn changing_a_rule_changes_the_result() {
        let mut app = two_tracks("0.3");
        app.rules.clearance = mm("0.1").unwrap_or(Nm::ZERO);
        app.invalidate_drc();
        app.refresh_drc();
        let before = app.drc.marks.len();
        app.rules.clearance = mm("0.5").unwrap_or(Nm::ZERO);
        app.invalidate_drc();
        app.refresh_drc();
        assert_ne!(app.drc.marks.len(), before, "tightening it changes nothing");
    }

    /// **Export is also checked against the current rules.** Keeping two copies lets one go stale.
    #[test]
    fn the_export_gate_uses_the_same_rules() {
        let mut app = two_tracks("0.3");
        app.fab_chosen = Some(std::env::temp_dir().join("copperweft-app-gate-fab"));
        app.rules.clearance = mm("0.25").unwrap_or(Nm::ZERO);
        app.export();
        assert!(
            app.status.contains("Clearance violations"),
            "export is not looking at the rules: {}",
            app.status
        );
        app.rules.clearance = mm("0.1").unwrap_or(Nm::ZERO);
        app.export();
        assert!(
            !app.status.contains("Clearance violations"),
            "still blocked after loosening: {}",
            app.status
        );
    }

    /// The default class is complete. **If anything is missing, it fails deep inside DRC.**
    #[test]
    fn the_default_class_resolves() {
        let rules = Rules::default().ruleset(&copperweft_model::Netlist::new());
        assert!(
            rules
                .net_classes
                .resolve(copperweft_rules::DEFAULT_CLASS)
                .is_ok()
        );
    }
}

mod interaction {
    use super::*;

    /// Runs one frame without a screen.
    ///
    /// **No window is opened, but the wiring from input to edit can be checked.**
    /// `egui` only takes raw input and builds the UI, so
    /// the same path can be driven without a window.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| app.canvas(ui));
    }

    fn press(at: egui::Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            },
        ]
    }

    /// **A track appears where you press.** Input is connected through to editing.
    #[test]
    fn clicking_the_canvas_draws_a_track() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        app.editor.set_tool(Tool::Route);

        // The first frame settles the size of the screen
        frame(&mut app, &ctx, Vec::new());
        assert!(app.view.width > 0.0, "the screen size was not picked up");

        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        let on_screen = |app: &App, x: &str, y: &str| {
            let at = app
                .camera
                .to_screen(copperweft_geom::Point::new(mmv(x), mmv(y)), app.view);
            #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
            egui::pos2(at.x as f32, at.y as f32)
        };

        let from = on_screen(&app, "-4.75", "3");
        let to = on_screen(&app, "-3.25", "3");
        frame(&mut app, &ctx, press(from));
        frame(&mut app, &ctx, press(to));
        frame(&mut app, &ctx, Vec::new());
        app.editor.finish(&mut app.board);

        assert_eq!(app.board.tracks.len(), 1, "pressed, but no track appears");
    }

    /// **The wheel zooms.** What is under the cursor does not move.
    #[test]
    fn the_wheel_zooms_the_view() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        frame(&mut app, &ctx, Vec::new());
        let before = app.camera.nm_per_px();

        let cursor = egui::pos2(500.0, 400.0);
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(cursor),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 50.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
        assert!(
            app.camera.nm_per_px() < before,
            "did not zoom in: {before} → {}",
            app.camera.nm_per_px()
        );
    }

    /// Advances the time and runs one frame. **In the real window time advances every frame**,
    /// so egui's smooth scrolling arrives spread over several frames.
    fn timed_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1000.0, 800.0),
            )),
            events,
            time: Some(ctx.input(|i| i.time) + 1.0 / 60.0),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| app.canvas(ui));
    }

    fn wheel(dy: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::default(),
        }
    }

    fn zoom_steps(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> usize {
        let cursor = egui::pos2(500.0, 400.0);
        timed_frame(app, ctx, vec![egui::Event::PointerMoved(cursor)]);
        let mut last = app.camera.nm_per_px();
        let mut steps = 0usize;
        let mut first = Some(events);
        for _ in 0..60 {
            let mut input = vec![egui::Event::PointerMoved(cursor)];
            input.extend(first.take().unwrap_or_default());
            timed_frame(app, ctx, input);
            if app.camera.nm_per_px() != last {
                steps += 1;
                last = app.camera.nm_per_px();
            }
        }
        steps
    }

    /// **One wheel notch is one step.** Counting one step per frame while smooth scrolling
    /// arrived spread over frames made one notch jump 11 steps (about 11×).
    #[test]
    fn one_wheel_notch_is_one_zoom_step() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        assert_eq!(zoom_steps(&mut app, &ctx, vec![wheel(40.0)]), 1);
        assert_eq!(zoom_steps(&mut app, &ctx, vec![wheel(-40.0)]), 1);
    }

    /// Small trackpad amounts take effect **after accumulating**.
    #[test]
    fn small_scrolls_add_up() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        let cursor = egui::pos2(500.0, 400.0);
        timed_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(cursor)]);
        let before = app.camera.nm_per_px();
        // 10 pt per frame for 8 frames = 2 notches
        for _ in 0..8 {
            timed_frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerMoved(cursor), wheel(10.0)],
            );
        }
        for _ in 0..30 {
            timed_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(cursor)]);
        }
        let two = before * 16 / 25; // 0.8 × 0.8
        assert!(
            (app.camera.nm_per_px() - two).abs() <= 1,
            "not two steps: {before} → {} (expected {two})",
            app.camera.nm_per_px()
        );
    }

    /// **The cursor coordinates are shown in mm.** Without visible coordinates, the only way to
    /// check where on the board a component has been placed is to count grid squares.
    #[test]
    fn the_cursor_position_is_shown_in_mm() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        frame(&mut app, &ctx, Vec::new());
        assert_eq!(app.cursor_text(), "X —  Y — mm");

        // A place away from the components (a point on the 0.05 mm grid)
        let at = app.camera.to_screen(pt("2.5", "-6"), app.view);
        #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
        let screen = egui::pos2(at.x as f32, at.y as f32);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(screen)]);
        assert_eq!(app.cursor, Some(pt("2.5", "-6")));
        assert_eq!(app.cursor_text(), "X 2.500  Y -6.000 mm");
    }

    /// **The board does not change on a frame where nothing happens.** Drawing alone breaks
    /// nothing.
    #[test]
    fn drawing_a_frame_changes_nothing() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        let before = (app.board.tracks.len(), app.board.components.len());
        for _ in 0..5 {
            frame(&mut app, &ctx, Vec::new());
        }
        assert_eq!((app.board.tracks.len(), app.board.components.len()), before);
    }
}

/// **A person designs a four-layer board by hand, to the end.**
///
/// Using only the same entry points the window calls, starting from nothing,
///
/// 1. create components and place them
/// 2. create nets and connect pads
/// 3. route by hand on the top and the bottom (with a via crossing layers)
/// 4. draw and fill a GND plane on L2 and a power plane on L3
/// 5. lock the copper the person routed, let the machine fill in the rest, and decide what to
///    accept
/// 6. pass DRC and produce the full set of fabrication files
///
/// are driven all the way through. **It is no substitute for a person checking the window by
/// hand**, but it does pin down that "this sequence of operations yields a correct board".
mod four_layer_by_hand {
    use super::*;
    use copperweft_geom::{Aabb, Contour, Point};

    const L1: CopperLayer = CopperLayer(0);
    const L2: CopperLayer = CopperLayer(1);
    const L3: CopperLayer = CopperLayer(2);
    const L4: CopperLayer = CopperLayer(3);

    /// Keeps just one copy of a footprint and creates any number of components from it.
    fn footprint_of(app: &mut App, label: &str) -> copperweft_model::FootprintId {
        let (_, footprint) = catalogue()
            .into_iter()
            .find(|(name, _)| *name == label)
            .unwrap_or_else(|| panic!("{label} is not in the library"));
        match app
            .board
            .footprints
            .iter()
            .find(|(_, have)| have.name == footprint.name)
            .map(|(id, _)| *id)
        {
            Some(id) => id,
            None => app.board.footprints.insert(footprint),
        }
    }

    /// Where a pad is on the board.
    fn pad_at(app: &App, reference: &str, name: &str) -> Point {
        let (_, component) = app
            .board
            .components
            .iter()
            .find(|(_, have)| have.reference == reference)
            .unwrap_or_else(|| panic!("no {reference}"));
        let footprint = app
            .board
            .footprints
            .get(component.footprint)
            .expect("footprint");
        let pad = footprint
            .pads
            .iter()
            .find(|pad| pad.name == name)
            .unwrap_or_else(|| panic!("no {reference}.{name}"));
        component.transform().apply(pad.at)
    }

    /// Selects a pad and puts it into a net.
    fn join(app: &mut App, reference: &str, pad: &str, net: copperweft_model::NetId) {
        let at = pad_at(app, reference, pad);
        app.editor.set_tool(Tool::Select);
        app.editor.click(&mut app.board, at, Modifiers::default());
        assert!(
            app.editor
                .assign_last_pad(&mut app.board, Some(net))
                .is_some(),
            "cannot connect {reference}.{pad}"
        );
    }

    /// Routes one track by hand. Presses the bend points in order and commits.
    fn route(app: &mut App, net: copperweft_model::NetId, layer: CopperLayer, points: &[Point]) {
        app.set_layer(layer);
        app.editor.set_active_net(Some(net));
        app.editor.set_tool(Tool::Route);
        for at in points {
            app.editor.click(&mut app.board, *at, Modifiers::default());
        }
        app.editor.finish(&mut app.board);
    }

    /// Draws a zone, gives it a net, and fills it.
    fn plane(app: &mut App, layer: CopperLayer, net: copperweft_model::NetId, area: Aabb) {
        app.set_layer(layer);
        app.editor.set_tool(Tool::Zone);
        for at in Contour::from_aabb(area).points() {
            app.editor.click(&mut app.board, *at, Modifiers::default());
        }
        app.editor.finish(&mut app.board);
        // Select the zone that was just drawn and give it a net
        let id = *app.board.zones.iter().next_back().expect("zone").0;
        app.editor.set_tool(Tool::Select);
        app.editor
            .selection_mut()
            .set(copperweft_edit::ObjectRef::Zone(id));
        app.editor.set_zone_net(&mut app.board, Some(net));
    }

    #[test]
    fn a_four_layer_board_is_designed_and_exported() {
        let mut app = App::with(Board::new(), None, String::new());
        app.rules.clearance = mmv("0.15");
        app.rules.track_width = mmv("0.2");

        // ---- 1. Board outline and components ----
        let board_area = Aabb::from_corners(pt("-12", "-9"), pt("12", "9"));
        app.board.outline.push(Contour::from_aabb(board_area));

        let chip = footprint_of(&mut app, "Chip 0603");
        let header = footprint_of(&mut app, "Pin header 1x4");
        app.editor
            .place_component(&mut app.board, chip, "R1", pt("-6", "4"));
        app.editor
            .place_component(&mut app.board, chip, "R2", pt("0", "4"));
        app.editor
            .place_component(&mut app.board, chip, "C1", pt("-6", "-4"));
        app.editor
            .place_component(&mut app.board, header, "J1", pt("8", "0"));
        assert_eq!(app.board.components.len(), 4);

        // ---- 2. Nets ----
        let gnd = app.editor.add_net(&mut app.board, "GND").expect("GND");
        let vdd = app.editor.add_net(&mut app.board, "VDD").expect("VDD");
        let sig = app.editor.add_net(&mut app.board, "SIG").expect("SIG");
        join(&mut app, "R1", "2", sig);
        join(&mut app, "R2", "1", sig);
        join(&mut app, "R1", "1", vdd);
        join(&mut app, "J1", "1", vdd);
        join(&mut app, "C1", "1", gnd);
        join(&mut app, "J1", "4", gnd);

        // ---- 3. Route by hand (top → via → bottom → via → top) ----
        let from = pad_at(&app, "R1", "2");
        let to = pad_at(&app, "R2", "1");
        route(&mut app, sig, L1, &[from, to]);
        assert_eq!(app.board.tracks.len(), 1, "the signal was not routed");

        // Power goes through the bottom. Changing layer drops a via.
        let vdd_from = pad_at(&app, "R1", "1");
        let vdd_to = pad_at(&app, "J1", "1");
        app.set_layer(L1);
        app.editor.set_active_net(Some(vdd));
        app.editor.set_tool(Tool::Route);
        app.editor
            .click(&mut app.board, vdd_from, Modifiers::default());
        app.editor
            .click(&mut app.board, pt("-6", "0"), Modifiers::default());
        app.set_layer(L4);
        app.editor
            .click(&mut app.board, pt("4", "0"), Modifiers::default());
        app.set_layer(L1);
        app.editor
            .click(&mut app.board, vdd_to, Modifiers::default());
        app.editor.finish(&mut app.board);
        assert_eq!(
            app.board.vias.len(),
            2,
            "no vias were dropped for the layer changes"
        );
        let layers: Vec<CopperLayer> = app.board.tracks.iter().map(|(_, t)| t.layer).collect();
        assert!(layers.contains(&L1) && layers.contains(&L4), "{layers:?}");

        // ---- 4. Inner-layer planes ----
        let inner = Aabb::from_corners(pt("-11", "-8"), pt("11", "8"));
        plane(&mut app, L2, gnd, inner);
        plane(&mut app, L3, vdd, inner);
        assert_eq!(app.board.zones.len(), 2);
        assert_eq!(app.refill_zones(), 2, "the planes were not filled");
        for (_, zone) in app.board.zones.iter() {
            assert!(
                zone.filled.as_ref().is_some_and(|fill| !fill.is_empty()),
                "{:?} is empty",
                zone.layers
            );
        }

        // ---- 5. Lock the person's copper and leave the rest to the machine ----
        app.editor.set_tool(Tool::Select);
        app.editor.selection_mut().extend(
            app.board
                .tracks
                .iter()
                .map(|(id, _)| copperweft_edit::ObjectRef::Track(*id))
                .collect::<Vec<_>>(),
        );
        app.editor.set_locked(&mut app.board, true);
        assert!(
            app.board.tracks.iter().all(|(_, t)| t.provenance.locked),
            "could not lock"
        );
        let human = app.board.tracks.len();

        let (set, _) = propose_routes(
            &app.board,
            &app.board.netlist,
            &app.rules.ruleset(&app.board.netlist),
            &app.rules.roles,
            app.rules.track_width,
            app.rules.clearance,
        )
        .expect("proposal");
        if !set.is_empty() {
            let proposal = Proposal::new(&app.board, set, 0);
            app.proposal = Some(proposal);
            app.accept_proposal();
        }
        // **Not a single track the person routed disappears.**
        assert!(
            app.board
                .tracks
                .iter()
                .filter(|(_, t)| t.provenance.locked)
                .count()
                == human,
            "the person's copper decreased"
        );

        // ---- 6. Check and export ----
        let items = copperweft_drc::items(
            &app.board,
            &app.board.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let rules = app.rules.ruleset(&app.board.netlist);
        let report = copperweft_drc::check(&copperweft_drc::DrcInput::new(&items, &rules, 4));
        let clearance: Vec<String> = report
            .errors()
            .filter(|violation| violation.constraint == "clearance")
            .map(ToString::to_string)
            .collect();
        assert!(clearance.is_empty(), "clearance violations: {clearance:#?}");

        let files = copperweft_fab::export::package(
            &app.board,
            &copperweft_fab::export::ExportOptions::default(),
        )
        .expect("export");
        for name in [
            "copper_top_l1.gbr",
            "copper_inner_l2.gbr",
            "copper_inner_l3.gbr",
            "copper_bottom_l4.gbr",
            "profile.gbr",
            "soldermask_top.gbr",
            "soldermask_bottom.gbr",
            "solderpaste_top.gbr",
            "solderpaste_bottom.gbr",
            "silkscreen_top.gbr",
            "silkscreen_bottom.gbr",
            "PnP.txt",
            "BOM.csv",
            "board.gbrjob",
        ] {
            assert!(files.contains_key(name), "{name} was not produced");
        }
        // **All four layers have copper.** If even one sheet is empty it is not a board.
        for name in [
            "copper_top_l1.gbr",
            "copper_inner_l2.gbr",
            "copper_inner_l3.gbr",
            "copper_bottom_l4.gbr",
        ] {
            let sheet = copperweft_fab::gerber::read_layer(&files[name]).expect(name);
            assert!(!sheet.primitives.is_empty(), "{name} has no copper");
        }
        // Everything that was produced can be read back
        for (name, text) in &files {
            if name.ends_with(".gbr") {
                copperweft_fab::gerber::read_layer(text)
                    .unwrap_or_else(|why| panic!("{name}: {why}"));
            }
        }
    }
}

mod panel {
    use super::*;

    /// Draws the side panel for one frame. **Not panicking is itself the check.**
    ///
    /// The panel builds its lists from the contents of the board (footprints, nets, the items
    /// of a proposal). With an empty board, an imported board, a proposal, or a selection, it is
    /// prone to panic on an index out of range or an empty list.
    fn draw_panel(app: &mut App) {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(300.0, 900.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| app.side_panel(ui));
    }

    #[test]
    fn the_panel_survives_an_empty_board() {
        let mut app = App::with(Board::new(), None, String::new());
        draw_panel(&mut app);
    }

    /// The proposal's items are listed one per change. **Neither empty nor a single item panics.**
    #[test]
    fn the_panel_survives_a_pending_proposal() {
        let mut app = App::with(demo_board(), None, String::new());
        let empty = ChangeSet::new("empty", Author::AutoRoute);
        app.proposal = Some(Proposal::new(&app.board, empty, 0));
        draw_panel(&mut app);

        let mut one = ChangeSet::new("one change", Author::AutoRoute);
        one.push(Change::add_track(copperweft_model::Track::segment(
            copperweft_geom::Point::new(Nm::ZERO, Nm::ZERO),
            copperweft_geom::Point::new(Nm::new(1_000_000), Nm::ZERO),
            Nm::new(200_000),
            CopperLayer(0),
        )));
        app.proposal = Some(Proposal::new(&app.board, one, 2));
        draw_panel(&mut app);
    }

    /// Does not panic with a selection or with nets either.
    #[test]
    fn the_panel_survives_a_selection() {
        let mut app = App::with(demo_board(), None, String::new());
        let net = app.editor.add_net(&mut app.board, "GND").expect("GND");
        app.zone_net = Some(net);
        let id = *app.board.components.iter().next().expect("component").0;
        app.editor
            .selection_mut()
            .set(copperweft_edit::ObjectRef::Component(id));
        app.footprint = app.board.footprints.iter().next().map(|(id, _)| *id);
        app.from_library = Some("Chip 0603".into());
        draw_panel(&mut app);
    }

    /// However many times it is drawn, the board does not change. **Drawing alone breaks nothing.**
    #[test]
    fn drawing_the_panel_changes_nothing() {
        let mut app = App::with(demo_board(), None, String::new());
        let before = (
            app.board.components.len(),
            app.board.tracks.len(),
            app.board.zones.len(),
            app.board.netlist.len(),
        );
        for _ in 0..5 {
            draw_panel(&mut app);
        }
        assert_eq!(
            (
                app.board.components.len(),
                app.board.tracks.len(),
                app.board.zones.len(),
                app.board.netlist.len()
            ),
            before
        );
    }
}

mod stale_results {
    use super::*;

    /// **Moving a component reruns the check too.**
    ///
    /// Back when "has it changed" was judged by the number of objects, moving something did
    /// not change the count and the stale verdict remained. Judging by the number of edits
    /// always catches it.
    #[test]
    fn moving_a_part_re_runs_the_check() {
        let mut app = App::with(demo_board(), None, String::new());
        app.drc.on = true;
        app.invalidate_drc();
        app.refresh_drc();
        let before = app.drc.checked;

        // **A component's origin is between its pads**, so it would not be hit. Grab a pad.
        let at = {
            let (_, component) = app.board.components.iter().next().expect("component");
            let footprint = app
                .board
                .footprints
                .get(component.footprint)
                .expect("footprint");
            component.transform().apply(footprint.pads[0].at)
        };
        app.editor.click(&mut app.board, at, Modifiers::default());
        assert!(!app.editor.selection().is_empty(), "could not grab the pad");
        app.editor.begin_drag(&app.board, at);
        app.editor.end_drag(
            &mut app.board,
            copperweft_geom::Point::new(at.x + mm("2").unwrap_or(Nm::ZERO), at.y),
        );

        app.refresh_drc();
        assert_ne!(
            app.drc.checked, before,
            "moved, but the check is still the old one"
        );
    }

    /// Undo runs the check too. **What it goes back to may be a violation.**
    #[test]
    fn undo_re_runs_the_check() {
        let mut app = App::with(demo_board(), None, String::new());
        app.drc.on = true;
        app.editor.set_tool(Tool::Route);
        let mmv = |v: &str| mm(v).unwrap_or(Nm::ZERO);
        app.editor.click(
            &mut app.board,
            copperweft_geom::Point::new(mmv("0"), mmv("0")),
            Modifiers::default(),
        );
        app.editor.click(
            &mut app.board,
            copperweft_geom::Point::new(mmv("3"), mmv("0")),
            Modifiers::default(),
        );
        app.editor.finish(&mut app.board);
        app.refresh_drc();
        let before = app.drc.checked;

        app.editor.undo(&mut app.board);
        app.refresh_drc();
        assert_ne!(
            app.drc.checked, before,
            "undone, but the check is still the old one"
        );
    }

    /// Not run on a frame where nothing changes. **No check every frame.**
    #[test]
    fn an_idle_frame_does_not_re_check() {
        let mut app = App::with(demo_board(), None, String::new());
        app.drc.on = true;
        app.refresh_drc();
        let before = app.drc.checked;
        for _ in 0..10 {
            app.refresh_drc();
        }
        assert_eq!(app.drc.checked, before);
    }
}

/// Speed checks. **Measured only with `--release`.**
///
/// The thresholds (16 ms / 1 second) come from how the window feels when a person uses it.
/// A debug build is unoptimised, so the measurements are several times larger and it
/// **always fails**. Nobody looks at a check that keeps failing, so it is skipped in debug and
/// measured only under `cargo test --release`. **Skipped, not deleted**:
/// deleting it would remove the very means of noticing that things got slower.
mod responsiveness {
    use super::*;

    fn dense() -> App {
        let mut app = dense_app();
        app.view = Viewport::new(1600.0, 1000.0);
        app.fit();
        app
    }

    /// **One frame is within 16 ms.** Beyond that the track being drawn jumps.
    ///
    /// The scene is rebuilt every frame. The board here has more than 1000 shapes, so
    /// if this is heavy the window is unusable.
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "speed checks are measured only with --release"
    )]
    fn a_frame_of_a_dense_board_is_fast() {
        let app = dense();
        // The first pass is a warm-up
        let _ = copperweft_render::build(
            &app.board,
            &app.camera,
            app.view,
            app.editor.selection(),
            app.editor.state(),
            None,
            &app.render,
        );
        let start = std::time::Instant::now();
        let rounds = 10;
        for _ in 0..rounds {
            let scene = copperweft_render::build(
                &app.board,
                &app.camera,
                app.view,
                app.editor.selection(),
                app.editor.state(),
                None,
                &app.render,
            );
            assert!(!scene.is_empty());
        }
        let each = start.elapsed() / rounds;
        println!("one frame {each:?}");
        assert!(
            each < std::time::Duration::from_millis(16),
            "one frame {each:?} (short of 60 fps)"
        );
    }

    /// **Live DRC is within 1 second.** Beyond that the window freezes on every track.
    ///
    /// The check runs only when the board changes, but if that one run is long,
    /// the window "freezes the moment a track is drawn".
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "speed checks are measured only with --release"
    )]
    fn a_live_check_of_a_dense_board_is_bearable() {
        let mut app = dense();
        app.drc.on = true;
        app.invalidate_drc();
        let start = std::time::Instant::now();
        app.refresh_drc();
        let took = start.elapsed();
        println!(
            "live DRC {took:?} ({} violations / {} unrouted)",
            app.drc.marks.len(),
            app.drc.rats.len()
        );
        assert!(
            took < std::time::Duration::from_secs(1),
            "the check takes {took:?}"
        );
    }

    /// **Picking is fast too.** Every click goes over all the copper, so
    /// if this is heavy the selection visibly lags.
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "speed checks are measured only with --release"
    )]
    fn picking_on_a_dense_board_is_fast() {
        let app = dense();
        let at = app.camera.center();
        let start = std::time::Instant::now();
        let rounds = 50;
        for _ in 0..rounds {
            let _ = copperweft_view::pick_one(
                &app.board,
                at,
                Nm::new(100_000),
                &copperweft_view::PickFilter::everything(),
            );
        }
        let each = start.elapsed() / rounds;
        assert!(
            each < std::time::Duration::from_millis(16),
            "one pick {each:?}"
        );
    }
}

mod dragging {
    use super::*;

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| app.canvas(ui));
    }

    /// **A component can be dragged in the window.**
    ///
    /// Catches the mismatch where it moves through the `Editor` API but not in the window.
    #[test]
    fn a_part_can_be_dragged_on_the_canvas() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        frame(&mut app, &ctx, Vec::new());

        let id = *app.board.components.iter().next().expect("component").0;
        let before = app.board.components.get(id).expect("component").at;
        // The pad's position in screen coordinates
        let world = {
            let component = app.board.components.get(id).expect("component");
            let footprint = app
                .board
                .footprints
                .get(component.footprint)
                .expect("footprint");
            component.transform().apply(footprint.pads[0].at)
        };
        let on = |app: &App, at: copperweft_geom::Point| {
            let screen = app.camera.to_screen(at, app.view);
            #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
            egui::pos2(screen.x as f32, screen.y as f32)
        };
        let from = on(&app, world);
        let to = egui::pos2(from.x + 60.0, from.y + 40.0);

        // Press → move → release
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(from),
                egui::Event::PointerButton {
                    pos: from,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerButton {
                pos: to,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );

        let after = app.board.components.get(id).expect("component").at;
        assert_ne!(after, before, "the component does not move in the window");
    }

    /// **One segment of a track can be dragged in the window.** The segment moves parallel to
    /// itself and both neighbours stay connected.
    #[test]
    fn a_track_segment_can_be_dragged_on_the_canvas() {
        use copperweft_units::mm;
        let at =
            |x: &str, y: &str| copperweft_geom::Point::new(mm(x).expect("x"), mm(y).expect("y"));
        let ctx = egui::Context::default();
        let mut board = demo_board();
        // One U-shaped track, away from the components
        let line = vec![
            at("60", "60"),
            at("60", "64"),
            at("70", "64"),
            at("70", "70"),
        ];
        let id = board.tracks.insert(copperweft_model::Track::new(
            line.clone(),
            mm("0.3").expect("width"),
            copperweft_model::CopperLayer(0),
        ));
        let mut app = App::with(board, None, String::new());
        app.fit();
        frame(&mut app, &ctx, Vec::new());

        let on = |app: &App, at: copperweft_geom::Point| {
            let screen = app.camera.to_screen(at, app.view);
            #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
            egui::pos2(
                app.canvas_rect.min.x + screen.x as f32,
                app.canvas_rect.min.y + screen.y as f32,
            )
        };
        // Press the middle of the horizontal segment and pull it down
        let from = on(&app, at("65", "64"));
        let to = on(&app, at("65", "67"));
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(from),
                egui::Event::PointerButton {
                    pos: from,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
        assert!(app.editor.is_dragging(), "could not grab the segment");
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerButton {
                pos: to,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );

        let made = app.board.tracks.get(id).expect("track").points.clone();
        assert_eq!(made.len(), 4, "{made:?}");
        assert_eq!(
            (made[0], made[3]),
            (line[0], line[3]),
            "the two ends do not move"
        );
        assert_eq!(made[1].x, line[1].x, "the vertical segment stays vertical");
        assert_eq!(
            made[1].y, made[2].y,
            "the horizontal segment stays horizontal"
        );
        assert!(made[1].y > line[1].y, "the segment did not move: {made:?}");
    }
}

/// Checks that the window is **actually drawing**.
///
/// # Why this is needed
///
/// A test that throws away the return value of `run_ui` checks that nothing panics, but
/// **it passes even when nothing is drawn**.
///
/// That the window opens can only be seen by a person. But **whether it is drawn** can be
/// told by a machine by counting the shapes that come out. This reduces what a person has
/// to look at.
mod painting {
    use super::*;

    fn painted(app: &mut App, size: egui::Vec2, panel: bool) -> (usize, Option<egui::Rect>) {
        let ctx = egui::Context::default();
        crate::lang::install_fonts(&ctx, copperweft_i18n::language());
        // The first frame can come out empty while glyphs are being baked, so run twice.
        let mut out = (0usize, None);
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
                ..Default::default()
            };
            let full = ctx.run_ui(input, |ui| {
                if panel {
                    app.side_panel(ui);
                } else {
                    app.canvas(ui);
                }
            });
            let meshes = ctx.tessellate(full.shapes, full.pixels_per_point);
            let mut count = 0usize;
            let mut area: Option<egui::Rect> = None;
            for piece in &meshes {
                let egui::epaint::Primitive::Mesh(mesh) = &piece.primitive else {
                    continue;
                };
                count += mesh.indices.len() / 3;
                for vertex in &mesh.vertices {
                    area = Some(match area {
                        Some(had) => had.union(egui::Rect::from_min_max(vertex.pos, vertex.pos)),
                        None => egui::Rect::from_min_max(vertex.pos, vertex.pos),
                    });
                }
            }
            out = (count, area);
        }
        out
    }

    /// **The board is drawn on the canvas.** With zero shapes only a black window opens.
    #[test]
    fn the_canvas_actually_paints_a_dense_board() {
        let mut app = dense_app();
        let size = egui::vec2(1000.0, 800.0);
        let (triangles, area) = painted(&mut app, size, false);
        assert!(
            triangles > 1_000,
            "only {triangles} triangles came out on the canvas. It is not drawn"
        );
        let area = area.expect("nothing was drawn");
        // **It takes up a good part of the window.** A single dot in a corner does not count
        // as "drawn".
        assert!(
            area.width() > size.x * 0.3 && area.height() > size.y * 0.3,
            "the drawn area is too small: {area:?}"
        );
    }

    /// **The window works even with an empty board.** Besides not panicking,
    /// at least the background comes out.
    #[test]
    fn an_empty_board_still_paints_a_canvas() {
        let mut app = App::with(Board::new(), None, String::new());
        let (triangles, _) = painted(&mut app, egui::vec2(1000.0, 800.0), false);
        assert!(triangles > 0, "nothing is drawn for an empty board");
    }

    /// **The text of the control panel comes out.** Even if shapes come out, without
    /// a single character it cannot be operated.
    #[test]
    fn the_side_panel_paints_its_text() {
        let mut app = dense_app();
        let (triangles, _) = painted(&mut app, egui::vec2(300.0, 900.0), true);
        assert!(
            triangles > 100,
            "no text came out in the panel ({triangles})"
        );
    }

    /// **Japanese does not turn into □.**
    ///
    /// With a font that lacks the glyphs it neither panics nor warns, it only shows a
    /// row of boxes, so it goes unnoticed.
    ///
    /// When the glyphs could be loaded, check that **Japanese is set wider than Latin text**.
    /// With only boxes it does not come out at full width.
    #[test]
    fn japanese_labels_are_laid_out_with_real_glyphs() {
        let ctx = egui::Context::default();
        if !crate::lang::install_fonts(&ctx, copperweft_i18n::Lang::Ja) {
            // This machine has no Japanese font. There is no way to check, so pass.
            return;
        }
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let font = egui::FontId::proportional(14.0);
        for label in ["配線", "部品", "ネット", "ベタ", "設計ルール"] {
            let width = ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(label.to_string(), font.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            });
            // A full-width character is about one font size wide. Under half means it was not
            // laid out.
            #[allow(clippy::cast_precision_loss, reason = "only a few characters")]
            let least = font.size * 0.5 * label.chars().count() as f32;
            assert!(
                width >= least,
                "{label} is only {width} wide (should be at least {least})"
            );
        }
    }
}

/// Operations that move the window: **grabbing and moving the view** and **switching layers**.
///
/// # Why
///
/// These pin down the path **from input**: the drag that moves the view, and the key
/// presses that switch layers. When a person uses the window and finds that "it does not
/// move", this makes it possible to tell whether the cause is the mechanism or the feel.
mod navigation {
    use super::*;
    use eframe::App as _;

    /// A test that draws only the canvas does not go through the key path (`keys` is called at
    /// the top of `ui`).
    use super::window_frame as frame;

    /// **The whole window is drawn.**
    ///
    /// This goes through `App::ui`, the window's entry point itself. Tests that call the
    /// canvas and the panel separately pass even **if combining the two is broken**.
    #[test]
    fn a_whole_window_frame_paints_both_panels() {
        let ctx = egui::Context::default();
        crate::lang::install_fonts(&ctx, copperweft_i18n::language());
        let mut app = dense_app();
        app.fit();

        let mut triangles = 0usize;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1200.0, 800.0),
                )),
                ..Default::default()
            };
            let full = ctx.run_ui(input, |ui| {
                let mut shell = eframe::Frame::_new_kittest();
                app.ui(ui, &mut shell);
            });
            triangles = ctx
                .tessellate(full.shapes, full.pixels_per_point)
                .iter()
                .filter_map(|piece| match &piece.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => Some(mesh.indices.len() / 3),
                    egui::epaint::Primitive::Callback(_) => None,
                })
                .sum();
        }
        // The canvas alone is over 40,000. The panel's share is added on top, so
        // anything below this means **one of them did not come out**.
        assert!(
            triangles > 10_000,
            "only {triangles} triangles in the whole window"
        );
    }

    /// **Dragging with the right button moves the view.** Otherwise a large board cannot be
    /// looked around.
    #[test]
    fn dragging_with_the_right_button_moves_the_view() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        frame(&mut app, &ctx, Vec::new());
        let before = app.camera.center();

        let from = egui::pos2(500.0, 400.0);
        let to = egui::pos2(560.0, 430.0);
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(from),
                egui::Event::PointerButton {
                    pos: from,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
        let after = app.camera.center();
        assert_ne!(before, after, "grabbing and moving does not move the view");

        // **The zoom does not change.** If moving alone changed the scale it would be unusable.
        let scale = app.camera.nm_per_px();
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(from)]);
        assert_eq!(app.camera.nm_per_px(), scale, "the scale changed on moving");
    }

    /// **The number keys change the layer.** Otherwise a multilayer board cannot be routed.
    #[test]
    fn the_number_keys_switch_the_active_layer() {
        let ctx = egui::Context::default();
        let mut app = App::with(demo_board(), None, String::new());
        app.fit();
        frame(&mut app, &ctx, Vec::new());
        let first = app.editor.active_layer();

        let key = key_press;
        frame(&mut app, &ctx, key(egui::Key::Num4));
        let fourth = app.editor.active_layer();
        assert_ne!(first, fourth, "pressing 4 does not change the layer");

        frame(&mut app, &ctx, key(egui::Key::Num1));
        assert_eq!(app.editor.active_layer(), first, "1 does not go back");

        // **The drawing side is told too.** If the layer drawn in front does not change, they
        // cannot be told apart.
        frame(&mut app, &ctx, key(egui::Key::Num4));
        assert_eq!(
            app.render.active_layer, fourth,
            "changing the layer did not reach the rendering"
        );
    }
}

/// Drives the window's entry point with the argument a person types.
mod opening_what_a_person_types {
    use super::*;

    /// ★ **Drives the window's entry point with the argument a person types.** If this does not
    /// work, it stays blank after starting.
    ///
    /// It opens **only its own format**. Pointing it at Gerber files does not open them as a
    /// design: that would mean guessing connections from drawing commands, so it has been taken
    /// off the main path.
    #[test]
    fn the_window_opens_a_project_and_has_something_to_draw() {
        let dir = std::env::temp_dir().join("copperweft-app-opens-project.cwft");
        let _ = std::fs::remove_dir_all(&dir);
        copperweft_project::write(
            &dir,
            &copperweft_project::Project {
                board: &dense_board(),
                symbols: &[],
                schematic: &copperweft_model::Schematic::default(),
                settings: &copperweft_project::Settings::default(),
            },
        )
        .expect("can be written");

        let app = App::open(Some(dir.clone()), false);
        assert!(!app.board.tracks.is_empty(), "{}", app.status);
        assert!(!app.board.components.is_empty(), "{}", app.status);
        // **It is on screen.** Even if it opens, it is invisible unless the view is framed
        // right.
        let area = app
            .board
            .outline
            .iter()
            .flat_map(copperweft_geom::Contour::points)
            .fold(copperweft_geom::Aabb::EMPTY, |all, at| all.extended(*at));
        assert_ne!(area, copperweft_geom::Aabb::EMPTY, "no board outline");
    }

    /// ★ A symbol imported from a library is assembled into lines and text.
    ///
    /// **Unless the arrangement of the pins can be checked by eye, a wrong connection goes
    /// unnoticed.**
    #[test]
    fn an_imported_symbol_builds_into_lines_and_labels() {
        let symbol = fixture_symbol("RS485_XCVR");

        let view = Viewport::new(320.0, 240.0);
        let camera = copperweft_render::symbol::fitting(&symbol, view);
        let built = copperweft_render::symbol::build(
            &symbol,
            &camera,
            view,
            &copperweft_render::SymbolPalette::default(),
        );

        assert!(!built.scene.is_empty(), "not a single line came out");
        // For each pin a line and a circle, and the text of its number, come out
        assert!(
            built.scene.items.len() >= symbol.pins.len() * 2,
            "fewer than the number of pins: {} items",
            built.scene.items.len()
        );
        let texts: Vec<&str> = built.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(
            texts.contains(&"GND"),
            "the pin names did not come out: {texts:?}"
        );
        assert!(texts.contains(&"4"), "the pin numbers did not come out");

        // They fit inside the screen
        for label in &built.labels {
            assert!(
                label.at.x > -100.0 && label.at.x < 420.0,
                "{} is off screen: {:?}",
                label.text,
                label.at
            );
        }
    }

    /// The pins of an imported symbol have positions. **Without them everything piles up at
    /// the origin.**
    #[test]
    fn the_pins_of_an_imported_symbol_have_positions() {
        let symbol = fixture_symbol("RS485_XCVR");
        let spread = symbol.bounds();
        assert!(
            spread.width() > mm("10").expect("literal"),
            "the pins are not spread out: {}",
            spread.width()
        );
        assert!(
            symbol.pins.iter().all(|pin| !pin.length.is_zero()),
            "there is a pin with no length"
        );
    }

    /// The symbol to show can be chosen. If none is chosen, it is the first.
    #[test]
    fn the_shown_symbol_can_be_chosen() {
        let mut app = App::with(demo_board(), None, String::new());
        assert!(
            app.symbol_to_show().is_none(),
            "with no symbols nothing is shown"
        );

        app.symbols = copperweft_io_kicad::symbols_under(&fixture_library());
        assert!(app.symbols.len() >= 2);
        let first = app
            .symbol_to_show()
            .expect("the first is shown")
            .name
            .clone();

        let other = app
            .symbols
            .iter()
            .map(|s| s.name.clone())
            .find(|name| name != &first)
            .expect("a second one");
        app.shown_symbol = Some(other.clone());
        assert_eq!(app.symbol_to_show().expect("the chosen one").name, other);
    }

    /// ★ ERC runs from the window. **After importing the symbols.**
    #[test]
    fn the_window_imports_symbols_and_runs_erc() {
        // Every part of this board has a value that names a symbol of the library
        let mut app = dense_app();

        // Not run while there are no symbols
        app.run_erc();
        assert!(app.erc.report.is_none(), "{}", app.status);
        assert!(app.status.contains("without symbols"), "{}", app.status);

        app.library_path = fixture_library().display().to_string();
        app.import_symbols();
        assert!(!app.symbols.is_empty(), "{}", app.status);
        assert!(app.status.contains("Imported"), "{}", app.status);

        app.run_erc();
        let report = app.erc.report.as_ref().expect("a report comes out");
        assert!(
            report.checked_nets > 0 || report.skipped_nets > 0,
            "did not look at a single net"
        );
        assert!(app.status.contains("ERC:"), "{}", app.status);
    }

    /// If the location is empty, it says what to do.
    #[test]
    fn importing_without_a_path_says_what_to_do() {
        let mut app = App::with(demo_board(), None, String::new());
        app.import_symbols();
        assert!(app.symbols.is_empty());
        assert!(
            app.status.contains("Enter where the symbols are"),
            "{}",
            app.status
        );
    }

    /// ★ Imported symbols survive a save and reopen.
    ///
    /// **Looking them up in that machine's library would make the check results differ between
    /// machines.**
    #[test]
    fn the_imported_symbols_survive_a_save_and_reopen() {
        let mut app = dense_app();
        app.library_path = fixture_library().display().to_string();
        app.import_symbols();
        let count = app.symbols.len();
        assert!(count > 0, "{}", app.status);

        let dir = std::env::temp_dir().join("copperweft-app-symbols.cwft");
        let _ = std::fs::remove_dir_all(&dir);
        app.path = Some(dir.clone());
        app.save();

        let reopened = App::open(Some(dir), false);
        assert_eq!(reopened.symbols.len(), count, "the symbols disappeared");
        assert!(
            reopened.symbol_of("R1").is_some(),
            "cannot find the symbol from the part number"
        );
    }

    /// ★ Design rules changed on screen survive a save and reopen.
    ///
    /// **If they vanish, it becomes "I fixed it, but next time I open it, it is back as it
    /// was".**
    #[test]
    fn the_design_rules_survive_a_save_and_reopen() {
        let mut app = dense_app();
        let dir = std::env::temp_dir().join("copperweft-app-rules.cwft");
        let _ = std::fs::remove_dir_all(&dir);
        app.path = Some(dir.clone());

        // The person changed the clearance and the track width on screen
        app.rules.clearance = mm("0.11").expect("literal");
        app.rules.track_width = mm("0.13").expect("literal");
        app.save();
        assert!(app.status.contains("Saved to"), "{}", app.status);

        let reopened = App::open(Some(dir), false);
        assert_eq!(reopened.rules.clearance, mm("0.11").expect("literal"));
        assert_eq!(reopened.rules.track_width, mm("0.13").expect("literal"));
        // The text in the input fields matches too (the screen does not show old values)
        assert!(
            reopened.rule_text[0].contains("0.11"),
            "{:?}",
            reopened.rule_text
        );
    }

    /// ★ Exceptions that cannot be edited on screen are not lost by saving either.
    #[test]
    fn hand_written_rules_are_not_dropped_by_a_save() {
        use copperweft_rules::{Bounds, Constraint, StoredRule};

        let mut app = dense_app();
        let dir = std::env::temp_dir().join("copperweft-app-extra-rules.cwft");
        let _ = std::fs::remove_dir_all(&dir);
        app.path = Some(dir.clone());

        app.rules.extra.push(StoredRule {
            name: "under_the_shield".into(),
            constraint: Constraint::Clearance(Bounds::min(mm("0.09").expect("literal"))),
            condition: "A.insideArea('SHIELD')".into(),
            layers: copperweft_rules::LayerScope::All,
            severity: copperweft_rules::Severity::Error,
        });
        app.save();

        let reopened = App::open(Some(dir), false);
        assert_eq!(reopened.rules.extra.len(), 1, "the exception disappeared");
        assert_eq!(reopened.rules.extra[0].name, "under_the_shield");
        // It is in the assembled rule set too
        let set = reopened.rules.ruleset(&reopened.board.netlist);
        assert!(set.rules.iter().any(|r| r.name == "under_the_shield"));
    }

    /// ★ The check settings survive a save and reopen.
    ///
    /// **If they vanish, the person silences the same warning every time and eventually stops
    /// looking at the checks.**
    #[test]
    fn the_check_settings_survive_a_save_and_reopen() {
        use copperweft_circuit::Check;
        use copperweft_rules::Severity;

        let mut app = dense_app();
        let dir = std::env::temp_dir().join("copperweft-app-settings.cwft");
        let _ = std::fs::remove_dir_all(&dir);
        app.path = Some(dir.clone());

        // The person decided to "silence nets with a single pin"
        app.settings.erc = app
            .settings
            .erc
            .clone()
            .with(Check::DanglingNet, Severity::Ignore);
        app.save();
        assert!(app.status.contains("Saved to"), "{}", app.status);

        let reopened = App::open(Some(dir), false);
        assert_eq!(
            reopened.settings.erc.severities.get(&Check::DanglingNet),
            Some(&Severity::Ignore),
            "the decision to ignore disappeared"
        );
    }

    /// ★ A Gerber directory is not opened as a design. **It gives the reason and starts empty.**
    #[test]
    fn a_gerber_directory_is_not_opened_as_a_design() {
        let app = App::open(Some(fab_package("not-a-design")), false);
        assert!(
            app.board.tracks.is_empty(),
            "opened Gerber files as a design"
        );
        assert!(
            app.status.contains("is not a Copperweft project"),
            "the reason is not given: {}",
            app.status
        );
    }

    /// ★ Saving and reopening gives the same thing. **The format's promise is checked on the
    /// window side too.**
    #[test]
    fn saving_and_reopening_gives_the_same_board() {
        let mut app = dense_app();
        let dir = std::env::temp_dir().join("copperweft-app-save-reopen.cwft");
        let _ = std::fs::remove_dir_all(&dir);
        app.path = Some(dir.clone());
        app.save();
        assert!(app.status.contains("Saved to"), "{}", app.status);

        let reopened = App::open(Some(dir), false);
        assert_eq!(
            reopened.board, app.board,
            "saving and reopening gave something different"
        );
    }
}

/// The panel's input fields. **Only the value that was rewritten changes; the rest stays.**
mod panel_fields {
    use super::*;

    #[test]
    fn typing_a_track_width_keeps_undo_tool_and_grid() {
        let mut app = App::with(demo_board(), None, String::new());
        app.editor.snap_settings().grid = mmv("0.5");
        app.editor.set_tool(Tool::Route);
        let from = copperweft_geom::Point::new(mmv("-4.75"), mmv("3"));
        let to = copperweft_geom::Point::new(mmv("-3.25"), mmv("3"));
        app.editor.click(&mut app.board, from, Modifiers::default());
        app.editor.click(&mut app.board, to, Modifiers::default());
        app.editor.finish(&mut app.board);
        assert!(app.editor.can_undo());

        app.width_mm = "0.5".into();
        app.width_typed();

        assert_eq!(app.editor.track_width(), mmv("0.5"));
        assert!(app.editor.can_undo(), "the undo history was lost");
        assert_eq!(app.editor.tool(), Tool::Route, "the tool changed");
        assert_eq!(
            app.editor.snap_settings().grid,
            mmv("0.5"),
            "the grid was reset"
        );
    }

    /// **A layer button shows what is on that layer.** So that when switching to an inner
    /// layer shows no tracks, a bug can be told apart from there being no tracks.
    #[test]
    fn a_layer_button_says_what_is_on_it() {
        let mut app = App::with(Board::new(), None, String::new());
        let gnd = app.board.netlist.add(copperweft_model::Net::new("GND"));
        app.board.tracks.insert(copperweft_model::Track::segment(
            pt("0", "0"),
            pt("5", "0"),
            mmv("0.2"),
            CopperLayer(0),
        ));
        let mut plane = copperweft_model::Zone::new(
            copperweft_geom::Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                pt("0", "0"),
                pt("10", "10"),
            )),
            vec![CopperLayer(1)],
            mmv("0.2"),
            mmv("0.2"),
        );
        plane.net = Some(gnd);
        app.board.zones.insert(plane);
        assert_eq!(app.layer_summary(CopperLayer(0)), "L1  Tracks 1");
        assert_eq!(
            app.layer_summary(CopperLayer(1)),
            "L2  Tracks 0 / Zones GND"
        );
        assert_eq!(app.layer_summary(CopperLayer(3)), "L4  Tracks 0");
    }

    /// A half-typed value breaks nothing.
    #[test]
    fn a_half_typed_or_zero_width_is_ignored() {
        let mut app = App::with(demo_board(), None, String::new());
        let before = app.editor.track_width();
        for text in ["", "0.", "0", "-1", "abc"] {
            app.width_mm = text.into();
            app.width_typed();
            assert_eq!(
                app.editor.track_width(),
                before,
                "{text:?} changed the width"
            );
        }
    }
}

/// **A fine-pitch component can be routed out at the default width.** Routing a 0.5 mm pitch
/// QFN at 0.2 mm width, the surroundings of each pin were filled by the neighbours' clearance
/// zones so not a single step could be taken, and 8 of 9 failed.
mod fine_pitch {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{Component, Net, NetPin, PinRef};

    /// Two from each of the four sides of a QFN-24, to chips further away.
    fn qfn_fanout() -> (Board, copperweft_model::Netlist) {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-12", "-12"),
            pt("12", "12"),
        )));
        let lib = catalogue();
        let qfn = lib
            .iter()
            .find(|(name, _)| name.starts_with("QFN-24"))
            .expect("QFN")
            .1
            .clone();
        let chip = lib
            .iter()
            .find(|(name, _)| *name == "Chip 0402")
            .expect("0402")
            .1
            .clone();
        let qfn = board.footprints.insert(qfn);
        let chip = board.footprints.insert(chip);
        board
            .components
            .insert(Component::new("U1", qfn, pt("0", "0")));
        // Two per side: left (3,4) / bottom (9,10) / right (15,16) / top (21,22)
        let sides: [(&str, &str, (&str, &str)); 8] = [
            ("3", "R1", ("-8", "1")),
            ("4", "R2", ("-8", "-1")),
            ("9", "R3", ("-1", "-8")),
            ("10", "R4", ("1", "-8")),
            ("15", "R5", ("8", "-1")),
            ("16", "R6", ("8", "1")),
            ("21", "R7", ("1", "8")),
            ("22", "R8", ("-1", "8")),
        ];
        let mut netlist = copperweft_model::Netlist::new();
        for (index, (pin, reference, (x, y))) in sides.iter().enumerate() {
            board
                .components
                .insert(Component::new(*reference, chip, pt(x, y)));
            netlist.add(Net::new(format!("N{index}")).with_pins([
                NetPin::new(PinRef::new("U1", *pin)),
                NetPin::new(PinRef::new(*reference, "1")),
            ]));
        }
        (board, netlist)
    }

    /// **Even with a wide power track in the mix, thin tracks are routed on a fine grid.** With
    /// one pitch shared by all, a single power net (0.4 mm) would put even the bus tracks on a
    /// 0.6 mm grid, where they all fail.
    #[test]
    fn a_wide_power_net_does_not_coarsen_the_others() {
        let (board, mut netlist) = qfn_fanout();
        for (index, net) in netlist.nets_mut().enumerate() {
            net.name = if index == 4 {
                "VBAT".into()
            } else {
                format!("SPI_{index}")
            };
            net.role = copperweft_model::infer_role(net)
                .map_or(copperweft_model::NetRole::Unknown, |guess| guess.role);
        }
        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        // **The 0.4 mm power track itself also gets out of the fine-pitch pins**: how thin
        // its escape is does not follow from the power net's own coarse pitch.
        let vbat = netlist.find_by_name("VBAT").expect("VBAT").0;
        let power: Vec<Nm> = set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::AddTrack { track, .. } if track.net == Some(vbat) => Some(track.width),
                _ => None,
            })
            .collect();
        assert!(
            power.contains(&mmv("0.4")),
            "the power track was not routed: {power:?}"
        );
        // Against the neighbouring bus track, the centre distance is exactly the pitch
        // (0.2+0.2+0.1=0.5 mm). Grid rounding can let only one of them through, so at most one
        // may fail.
        assert!(failed <= 1, "{failed} could not be routed");

        // The routed result has no violations (the thinned escapes fit within the neck-down
        // length)
        let mut after = board.clone();
        after.netlist = netlist.clone();
        copperweft_edit::apply(&mut after, &set).expect("apply");
        let items = copperweft_drc::items(
            &after,
            &after.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let report = copperweft_drc::check(&copperweft_drc::DrcInput::new(
            &items,
            &ruleset_for(&after.netlist),
            4,
        ));
        let errors: Vec<String> = report
            .errors()
            .filter(|v| v.constraint != "unconnected")
            .map(|v| v.message.clone())
            .collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }

    /// **An enclosed thermal pad drops to the plane through a via in the pad.** The centre pad
    /// of a QFN, surrounded by pins on all four sides, has no way out on the top layer.
    #[test]
    fn an_enclosed_thermal_pad_drops_to_its_plane() {
        let (board, mut netlist) = qfn_fanout();
        let mut app = App::with(board, None, String::new());
        let gnd = netlist.add(
            Net::new("GND")
                .with_pins([
                    NetPin::new(PinRef::new("U1", "25")),
                    NetPin::new(PinRef::new("R1", "2")),
                ])
                .with_role(copperweft_model::NetRole::Ground),
        );
        app.board.netlist = netlist;
        let mut plane = copperweft_model::Zone::new(
            copperweft_geom::Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                pt("-11", "-11"),
                pt("11", "11"),
            )),
            vec![CopperLayer(1)],
            mmv("0.2"),
            mmv("0.2"),
        );
        plane.net = Some(gnd);
        app.board.zones.insert(plane);
        app.refill_zones();

        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        let in_pad = proposal.set.changes.iter().any(|change| {
            matches!(change, Change::AddVia { via, .. } if via.at == pt("0", "0") && via.net == Some(gnd))
        });
        assert!(in_pad, "no via was placed in the centre pad");
        app.accept_proposal();
        let errors: Vec<String> = drc_errors(&app)
            .into_iter()
            .filter(|v| v.constraint != "unconnected")
            .map(|v| v.message)
            .collect();
        assert!(errors.is_empty(), "{errors:#?}");
        let items = copperweft_drc::items(
            &app.board,
            &app.board.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let ep = pt("0", "0");
        let rats = copperweft_drc::ratsnest(&items);
        assert!(
            rats.iter().all(|(a, b)| *a != ep && *b != ep),
            "the centre pad is still not connected: {rats:?}"
        );
    }

    /// **No top-side track is added to pads that are connected through a zone.** A net with
    /// one pad still unconnected (the thermal pad) is "unfinished" as a whole, but the GND
    /// pads the zone's thermals already connect are not routed again: that would block the
    /// way for other signals.
    #[test]
    fn pads_already_on_their_plane_get_no_surface_routing() {
        let (board, mut netlist) = qfn_fanout();
        let mut app = App::with(board, None, String::new());
        let gnd = netlist.add(
            Net::new("GND")
                .with_pins([
                    NetPin::new(PinRef::new("U1", "25")),
                    NetPin::new(PinRef::new("R1", "2")),
                    NetPin::new(PinRef::new("R5", "2")),
                ])
                .with_role(copperweft_model::NetRole::Ground),
        );
        app.board.netlist = netlist;
        for layer in [CopperLayer(0), CopperLayer(1)] {
            let mut plane = copperweft_model::Zone::new(
                copperweft_geom::Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                    pt("-11", "-11"),
                    pt("11", "11"),
                )),
                vec![layer],
                mmv("0.2"),
                mmv("0.2"),
            );
            plane.net = Some(gnd);
            app.board.zones.insert(plane);
        }
        // The L1 zone and the L2 plane are connected by a stitching via
        let mut stitch = copperweft_model::Via::new(
            pt("-10", "-10"),
            mmv("0.6"),
            mmv("0.3"),
            CopperLayer(0),
            CopperLayer(3),
        );
        stitch.net = Some(gnd);
        app.board.vias.insert(stitch);
        app.refill_zones();

        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        // The only thing connected is the fan-out to the inner layer (up to the via just
        // outside the pad). No long track is laid between pads
        let long: Vec<Nm> = proposal
            .set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::AddTrack { track, .. } if track.net == Some(gnd) => Some(track.length()),
                _ => None,
            })
            .filter(|length| *length > mmv("2.5"))
            .collect();
        assert!(
            long.is_empty(),
            "laid a long GND track although the zone connects it: {long:?}"
        );
        assert!(
            proposal.set.changes.iter().any(|change| {
                matches!(change, Change::AddVia { via, .. } if via.at == pt("0", "0"))
            }),
            "the thermal pad was not dropped through a via"
        );
        app.accept_proposal();
        let open: Vec<String> = drc_errors(&app)
            .into_iter()
            .filter(|v| v.constraint == "unconnected" && v.message.contains("GND"))
            .map(|v| v.message)
            .collect();
        assert!(open.is_empty(), "{open:?}");
    }

    /// **A power net that has a plane drops to the plane through a via just outside the pad.**
    /// Laying a thick power tree on the top makes a wall across the way of the signals.
    #[test]
    fn power_pads_fan_out_to_their_inner_plane() {
        let (board, mut netlist) = qfn_fanout();
        let mut app = App::with(board, None, String::new());
        // Make pins 3 and 15 of the QFN and pin 2 of chip R2 VDD (plane on inner layer L3)
        let vdd = netlist.add(
            Net::new("VDD")
                .with_pins([
                    NetPin::new(PinRef::new("U1", "6")),
                    NetPin::new(PinRef::new("U1", "18")),
                    NetPin::new(PinRef::new("R2", "2")),
                ])
                .with_role(copperweft_model::NetRole::Power),
        );
        app.board.netlist = netlist;
        let mut plane = copperweft_model::Zone::new(
            copperweft_geom::Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                pt("-11", "-11"),
                pt("11", "11"),
            )),
            vec![CopperLayer(2)],
            mmv("0.2"),
            mmv("0.2"),
        );
        plane.net = Some(vdd);
        app.board.zones.insert(plane);
        app.refill_zones();

        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        let vias = proposal
            .set
            .changes
            .iter()
            .filter(|change| matches!(change, Change::AddVia { via, .. } if via.net == Some(vdd)))
            .count();
        assert_eq!(
            vias, 3,
            "the three VDD pads were not each dropped through a via"
        );
        let long: Vec<Nm> = proposal
            .set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::AddTrack { track, .. } if track.net == Some(vdd) => Some(track.length()),
                _ => None,
            })
            .filter(|length| *length > mmv("2.5"))
            .collect();
        assert!(
            long.is_empty(),
            "laid a long power track on the top: {long:?}"
        );

        app.accept_proposal();
        // It creates no violations (unrouted is separate: contention with neighbouring signals
        // is not the subject of this test)
        let errors: Vec<String> = drc_errors(&app)
            .into_iter()
            .filter(|v| v.constraint != "unconnected" || v.message.contains("VDD"))
            .map(|v| v.message)
            .collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }

    /// ★ The short tracks that leave the pins (escapes) do not enter a keepout either.
    ///
    /// Put a no-track strip just outside the right side of the QFN. Tracks routed on the grid
    /// avoid the strip; escapes are decided off the grid, and look at the strip by
    /// themselves.
    #[test]
    fn escapes_stay_out_of_a_keepout() {
        let (board, netlist) = qfn_fanout();
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app.board.keepouts.insert(copperweft_model::Keepout::new(
            Contour::from_aabb(Aabb::from_corners(pt("2.3", "-3"), pt("3.3", "3"))),
            copperweft_model::KeepoutScope::AllLayers,
            // Forbid only tracks (to check that it is avoided as a track, without relying on
            // the ban on vias or zones)
            copperweft_model::KeepoutRules {
                no_track: true,
                ..copperweft_model::KeepoutRules::default()
            },
        ));
        app.drc.on = true;
        app.propose();
        assert!(app.proposal.is_some(), "{}", app.status);
        app.accept_proposal();
        let inside: Vec<String> = drc_errors(&app)
            .into_iter()
            .filter(|v| v.constraint == "keepout")
            .map(|v| v.message)
            .collect();
        assert!(inside.is_empty(), "{inside:?}");
    }

    #[test]
    fn a_qfn_is_routed_out_at_the_default_width() {
        let (board, netlist) = qfn_fanout();
        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &ruleset_for(&netlist),
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert_eq!(
            failed,
            0,
            "{failed} could not be routed ({} changes)",
            set.len()
        );

        // The routed result has no violations
        let mut after = board.clone();
        after.netlist = netlist.clone();
        copperweft_edit::apply(&mut after, &set).expect("apply");
        let items = copperweft_drc::items(
            &after,
            &after.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let report = copperweft_drc::check(&copperweft_drc::DrcInput::new(
            &items,
            &ruleset_for(&after.netlist),
            4,
        ));
        let errors: Vec<String> = report.errors().map(|v| v.message.clone()).collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }
}

/// **An intended short (net tie).** An inverted-F antenna joins ANT and GND with copper.
/// That is not in the netlist, so unless told, DRC calls it a short and ordering stops.
mod net_ties {
    use super::*;
    use copperweft_geom::Point;
    use copperweft_model::{Net, NetPin, PinRef, Track};

    /// A board where a GND shorting track touches the ANT arm.
    fn inverted_f(path: Option<std::path::PathBuf>) -> App {
        let mut app = App::with(Board::new(), path, String::new());
        let mut netlist = copperweft_model::Netlist::new();
        let ant = netlist.add(Net::new("ANT").with_pins([NetPin::new(PinRef::new("X", "1"))]));
        let gnd = netlist.add(Net::new("GND").with_pins([NetPin::new(PinRef::new("Y", "1"))]));
        app.board.netlist = netlist;
        let at = |x: &str, y: &str| Point::new(mmv(x), mmv(y));
        let mut arm = Track::segment(at("0", "5"), at("20", "5"), mmv("0.5"), CopperLayer(0));
        arm.net = Some(ant);
        let mut short = Track::segment(at("4", "0"), at("4", "5"), mmv("0.5"), CopperLayer(0));
        short.net = Some(gnd);
        app.board.tracks.insert(arm);
        app.board.tracks.insert(short);
        app.board.outline.push(copperweft_geom::Contour::from_aabb(
            copperweft_geom::Aabb::from_corners(at("-2", "-2"), at("22", "8")),
        ));
        app.tie = [Some(ant), Some(gnd)];
        app
    }

    #[test]
    fn tying_the_antenna_to_ground_lets_the_board_out() {
        let dir = std::env::temp_dir().join(format!("cw-tie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = inverted_f(Some(dir.join("ifa.cwft")));
        assert!(
            !clearance_messages(&app).is_empty(),
            "the shorting track is not a violation"
        );
        app.export();
        assert!(
            app.status.contains("Fix them before exporting"),
            "{}",
            app.status
        );

        app.tie_selected_nets();
        assert_eq!(
            clearance_messages(&app).len(),
            0,
            "violations remain after tying"
        );
        app.export();
        assert!(app.status.contains("files to"), "{}", app.status);

        // Still tied after saving and reopening
        app.save();
        let again = App::open(Some(dir.join("ifa.cwft")), false);
        assert_eq!(again.rules.net_ties, app.rules.net_ties);
        assert_eq!(clearance_messages(&again).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tie_needs_two_different_nets_and_is_kept_once() {
        let mut app = inverted_f(None);
        app.tie_selected_nets();
        app.tie.reverse();
        app.tie_selected_nets();
        assert_eq!(app.rules.net_ties.len(), 1, "added the same pair twice");
        app.tie[1] = app.tie[0];
        app.tie_selected_nets();
        assert_eq!(app.rules.net_ties.len(), 1, "tied a net to itself");
    }
}

/// **Giving a part number to a component placed in the window brings in its symbol and ERC.**
/// There was no field for a part number or a value, so ERC could not be run on a board made
/// in the window alone.
mod part_numbers {
    use super::*;

    fn app_with_a_qfn(path: Option<std::path::PathBuf>) -> App {
        let mut app = App::with(Board::new(), path, String::new());
        let (_, qfn) = catalogue()
            .into_iter()
            .find(|(name, _)| name.starts_with("QFN-24"))
            .expect("QFN");
        let fp = app.board.footprints.insert(qfn);
        app.editor.place_component(
            &mut app.board,
            fp,
            "U1",
            copperweft_geom::Point::new(Nm::ZERO, Nm::ZERO),
        );
        let id = *app.board.components.iter().next().expect("component").0;
        app.editor
            .selection_mut()
            .set(copperweft_edit::ObjectRef::Component(id));
        app
    }

    #[test]
    fn a_part_number_brings_in_its_symbol_and_erc() {
        let mut app = app_with_a_qfn(None);
        app.library_path = fixture_library().display().to_string();
        app.import_symbols();
        assert!(
            app.symbols.is_empty(),
            "imported although there is no part number"
        );

        app.part_value = "transceiver".into();
        app.part_mpn = "RS485_XCVR".into();
        app.apply_part_info();
        assert!(app.status.contains("Set value"), "{}", app.status);

        app.import_symbols();
        assert_eq!(app.symbols.len(), 1, "{}", app.status);
        app.run_erc();
        assert!(app.erc.report.is_some(), "{}", app.status);

        // One undo restores it
        app.editor.undo(&mut app.board);
        assert!(app.selected_part().is_some_and(|p| p.sourcing.is_none()));
    }

    #[test]
    fn a_part_number_is_saved() {
        let dir = std::env::temp_dir().join(format!("cw-mpn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("p.cwft");
        let mut app = app_with_a_qfn(Some(path.clone()));
        app.part_value = "transceiver".into();
        app.part_mpn = "RS485_XCVR".into();
        app.apply_part_info();
        app.save();
        let again = App::open(Some(path), false);
        let part = again.board.components.iter().next().expect("component").1;
        assert_eq!(part.value, "transceiver");
        assert_eq!(
            part.sourcing.as_ref().and_then(|s| s.mpn.as_deref()),
            Some("RS485_XCVR")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_selected_says_so() {
        let mut app = app_with_a_qfn(None);
        app.editor.selection_mut().clear();
        app.part_mpn = "X".into();
        app.apply_part_info();
        assert_eq!(app.status, "No component is selected");
    }
}

/// **Setting a net's role from the window makes the design rules follow it.**
/// A net made in the window starts "unclassified"; given the RF role, the rules for RF apply.
mod net_roles {
    use super::*;
    use copperweft_model::NetRole;

    fn class_of(app: &App, net: &str) -> String {
        app.rules
            .ruleset(&app.board.netlist)
            .net_classes
            .assigned_class(net)
            .unwrap_or(copperweft_rules::DEFAULT_CLASS)
            .to_string()
    }

    #[test]
    fn a_role_set_in_the_window_drives_the_rules_and_is_saved() {
        let dir = std::env::temp_dir().join(format!("cw-role-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("r.cwft");
        let mut app = App::with(Board::new(), Some(path.clone()), String::new());

        // Inferred from the name
        let ant = app.editor.add_net(&mut app.board, "ANT").expect("ANT");
        assert_eq!(app.board.netlist.get(ant).unwrap().role, NetRole::Rf);
        // A name that cannot be inferred is unclassified → the person sets it
        let feed = app.editor.add_net(&mut app.board, "FEED").expect("FEED");
        let before = class_of(&app, "FEED");
        app.zone_net = Some(feed);
        app.role_choice = NetRole::Rf;
        app.apply_net_role();
        assert_eq!(app.board.netlist.get(feed).unwrap().role, NetRole::Rf);
        assert_ne!(
            class_of(&app, "FEED"),
            before,
            "setting the role does not change the rules"
        );
        assert_eq!(class_of(&app, "FEED"), class_of(&app, "ANT"));

        app.save();
        let again = App::open(Some(path), false);
        let (_, net) = again.board.netlist.find_by_name("FEED").expect("FEED");
        assert_eq!(net.role, NetRole::Rf, "the role is not saved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_net_selected_says_so() {
        let mut app = App::with(Board::new(), None, String::new());
        app.apply_net_role();
        assert_eq!(app.status, "No net is selected");
    }
}

/// **The board outline and keepouts are made in the window.** There was no tool for drawing
/// the board outline, and a new board started without one. Keepouts could not be drawn, and
/// nothing respected them.
mod outline_and_keepouts {
    use super::*;
    use copperweft_geom::Contour;

    fn keepout_count(app: &App) -> usize {
        drc_errors(app)
            .iter()
            .filter(|v| v.constraint == "keepout")
            .count()
    }

    /// A board with a 30×30 outline whose top strip (y 24 to 30) is a keepout.
    fn board_with_antenna_strip(path: Option<std::path::PathBuf>) -> App {
        let mut app = App::with(Board::new(), path, String::new());
        app.outline_mm = ["30".into(), "30".into()];
        app.rect_outline_typed();
        app.editor.set_tool(Tool::Keepout);
        for at in [pt("0", "24"), pt("30", "24"), pt("30", "30"), pt("0", "30")] {
            app.editor.click(&mut app.board, at, Modifiers::default());
        }
        app.editor.finish(&mut app.board);
        app
    }

    #[test]
    fn a_typed_outline_is_saved() {
        let dir = std::env::temp_dir().join(format!("cw-outline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("o.cwft");
        let mut app = board_with_antenna_strip(Some(path.clone()));
        assert!(app.status.contains("30 × 30"), "{}", app.status);
        app.save();
        let again = App::open(Some(path), false);
        assert_eq!(again.board.outline, app.board.outline);
        assert_eq!(again.board.keepouts.len(), 1, "the keepout is not saved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_size_is_refused() {
        let mut app = App::with(Board::new(), None, String::new());
        app.outline_mm = ["0".into(), "30".into()];
        app.rect_outline_typed();
        assert!(app.board.outline.is_empty());
        app.outline_mm = ["abc".into(), "30".into()];
        app.rect_outline_typed();
        assert!(app.board.outline.is_empty());
    }

    /// A zone does not fill inside a keepout.
    #[test]
    fn a_plane_stays_out_of_the_keepout() {
        let mut app = board_with_antenna_strip(None);
        app.board.zones.insert(copperweft_model::Zone::new(
            Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                pt("0", "0"),
                pt("30", "30"),
            )),
            vec![CopperLayer(1)],
            mmv("0.2"),
            mmv("0.2"),
        ));
        app.refill_zones();
        let zone = app.board.zones.values().next().expect("zone");
        let fill = zone.filled.as_ref().expect("fill");
        assert!(!fill.is_empty(), "everything disappeared");
        let top = fill
            .iter()
            .flat_map(|p| p.outer().points().iter().map(|q| q.y))
            .max()
            .expect("points");
        assert!(top <= mmv("24"), "filled into the keepout: y = {top:?}");
        assert_eq!(keepout_count(&app), 0);
    }

    /// Autorouting does not pass through a keepout. Even for two points across the strip, it
    /// goes round outside the strip.
    #[test]
    fn the_router_goes_around_the_keepout() {
        use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape, PinRef};
        let mut app = board_with_antenna_strip(None);
        let mut fp = Footprint::new("P");
        fp.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0", "0"),
        ));
        let fp = app.board.footprints.insert(fp);
        app.board
            .components
            .insert(Component::new("A", fp, pt("3", "22")));
        app.board
            .components
            .insert(Component::new("B", fp, pt("27", "22")));
        app.board.netlist.add(Net::new("N").with_pins([
            NetPin::new(PinRef::new("A", "1")),
            NetPin::new(PinRef::new("B", "1")),
        ]));
        app.propose();
        assert!(app.proposal.is_some(), "{}", app.status);
        app.accept_proposal();
        assert_eq!(keepout_count(&app), 0, "went through the keepout");
    }

    /// A track placed in a keepout stops the fabrication files. Remove it and they can be
    /// exported.
    #[test]
    fn copper_in_the_keepout_stops_the_export() {
        let dir = std::env::temp_dir().join(format!("cw-keepout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = board_with_antenna_strip(Some(dir.join("k.cwft")));
        app.board.tracks.insert(copperweft_model::Track::segment(
            pt("5", "26"),
            pt("10", "26"),
            mmv("0.2"),
            CopperLayer(0),
        ));
        assert_eq!(keepout_count(&app), 1);
        app.export();
        assert!(
            app.status.contains("Fix them before exporting"),
            "{}",
            app.status
        );

        let id = *app.board.keepouts.iter().next().expect("keepout").0;
        app.editor.remove_keepout(&mut app.board, id);
        assert_eq!(keepout_count(&app), 0);
        app.export();
        assert!(app.status.contains("files to"), "{}", app.status);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// **Components can be rotated and flipped.** A component on the bottom is connected by
/// bottom copper and appears in the PnP file as bottom too.
mod rotate_and_flip {
    use super::*;
    use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape, PinRef, Side};

    fn two_parts() -> App {
        let mut app = App::with(Board::new(), None, String::new());
        app.outline_mm = ["20".into(), "10".into()];
        app.rect_outline_typed();
        let mut fp = Footprint::new("P");
        fp.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0.5", "0"),
        ));
        let fp = app.board.footprints.insert(fp);
        for (reference, x) in [("A", "4"), ("B", "16")] {
            app.board
                .components
                .insert(Component::new(reference, fp, pt(x, "5")));
        }
        app.board.netlist.add(Net::new("N").with_pins([
            NetPin::new(PinRef::new("A", "1")),
            NetPin::new(PinRef::new("B", "1")),
        ]));
        app
    }

    fn select_all(app: &mut App) {
        app.editor.selection_mut().clear();
        let ids: Vec<_> = app.board.components.iter().map(|(id, _)| *id).collect();
        for id in ids {
            app.editor
                .selection_mut()
                .add(copperweft_edit::ObjectRef::Component(id));
        }
    }

    #[test]
    fn r_rotates_and_b_flips_the_selected_parts() {
        let ctx = egui::Context::default();
        let mut app = two_parts();
        select_all(&mut app);
        window_frame(&mut app, &ctx, key_press(egui::Key::R));
        assert!(
            app.board
                .components
                .values()
                .all(|c| c.rotation == copperweft_units::Angle::from_deg(90)),
            "R does not rotate"
        );
        window_frame(&mut app, &ctx, key_press(egui::Key::B));
        assert!(
            app.board
                .components
                .values()
                .all(|c| c.side == Side::Bottom),
            "B does not flip"
        );
    }

    /// Components on the bottom are connected on the bottom (L4). Waiting on the top never
    /// reaches them.
    #[test]
    fn parts_on_the_bottom_are_routed_on_the_bottom() {
        let mut app = two_parts();
        select_all(&mut app);
        app.editor.flip_components(&mut app.board);
        app.propose();
        let proposal = app.proposal.as_ref().expect(&app.status);
        assert_eq!(proposal.failed, 0, "{}", app.status);
        let layers: Vec<CopperLayer> = proposal
            .set
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::AddTrack { track, .. } => Some(track.layer),
                _ => None,
            })
            .collect();
        assert!(layers.contains(&CopperLayer(3)), "{layers:?}");
        app.accept_proposal();
        let errors: Vec<String> = drc_errors(&app).into_iter().map(|v| v.message).collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }

    #[test]
    fn a_flipped_part_is_placed_on_the_bottom_in_the_pnp() {
        let dir = std::env::temp_dir().join(format!("cw-flip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = two_parts();
        app.path = Some(dir.join("f.cwft"));
        app.editor
            .selection_mut()
            .set(copperweft_edit::ObjectRef::Component(
                *app.board.components.iter().next().expect("component").0,
            ));
        app.editor.flip_components(&mut app.board);
        app.export();
        assert!(app.status.contains("files to"), "{}", app.status);
        let flipped = app
            .board
            .components
            .values()
            .find(|c| c.side == Side::Bottom)
            .map(|c| c.reference.clone())
            .expect("the component on the bottom");
        let bottom = std::fs::read_to_string(dir.join("f-fab/PnP_bottom.txt")).unwrap_or_default();
        let top = std::fs::read_to_string(dir.join("f-fab/PnP.txt")).unwrap_or_default();
        let has = |text: &str| text.lines().any(|l| l.starts_with(&format!("{flipped}\t")));
        assert!(has(&bottom), "not in the bottom PnP file:\n{bottom}");
        assert!(!has(&top), "mixed into the top PnP file:\n{top}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
mod fab_check;

mod a64_handset;
mod loop_logger;
mod pattern_player;

pub(crate) mod shot;
mod shot_walk;

/// The board owns its stackup, so the window follows whatever number of layers it has.
mod layer_counts {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{
        Component, Footprint, Net, NetPin, Pad, PadShape, PinRef, Stackup, Track,
    };

    /// Two pads of one net, 10 mm apart, with a wall of another net's copper on the top
    /// between them: the only way across is through the other side.
    fn walled(layers: u8) -> App {
        let mut board = Board::new();
        board.stackup = Stackup::standard(layers);
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-10", "-10"),
            pt("10", "10"),
        )));
        let mut footprint = Footprint::new("PAD");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        for (name, x) in [("A", "-5"), ("B", "5")] {
            board
                .components
                .insert(Component::new(name, fp, pt(x, "0")));
        }
        let mut netlist = copperweft_model::Netlist::new();
        netlist.add(Net::new("N1").with_pins([
            NetPin::new(PinRef::new("A", "1")),
            NetPin::new(PinRef::new("B", "1")),
        ]));
        let other = netlist.add(Net::new("WALL"));
        board.tracks.insert(
            Track::segment(pt("0", "-9.5"), pt("0", "9.5"), mmv("0.5"), CopperLayer(0))
                .with_net(other),
        );
        let mut app = App::with(board, None, String::new());
        app.board.netlist = netlist;
        app
    }

    fn routed_layers(app: &App) -> (Vec<CopperLayer>, Vec<(CopperLayer, CopperLayer)>) {
        let net = app
            .board
            .netlist
            .iter()
            .find(|(_, net)| net.name == "N1")
            .map(|(id, _)| id);
        let mut tracks: Vec<CopperLayer> = app
            .board
            .tracks
            .values()
            .filter(|track| track.net == net)
            .map(|track| track.layer)
            .collect();
        tracks.sort();
        tracks.dedup();
        let vias = app
            .board
            .vias
            .values()
            .map(|via| (via.from.min(via.to), via.from.max(via.to)))
            .collect();
        (tracks, vias)
    }

    /// **The router crosses on another layer of any board, and its vias go all the
    /// way.** On a two-layer board the other layer is L2; on a six-layer one it is any
    /// layer down to L6.
    #[test]
    fn the_router_crosses_on_another_layer_of_any_board() {
        for layers in [2u8, 6] {
            let mut app = walled(layers);
            let bottom = CopperLayer(layers - 1);
            app.propose();
            assert!(app.proposal.is_some(), "{layers} layers: {}", app.status);
            app.accept_proposal();
            let (tracks, vias) = routed_layers(&app);
            assert!(
                tracks.iter().any(|layer| *layer != CopperLayer(0)),
                "{layers} layers: nothing off the top: {tracks:?} ({})",
                app.status
            );
            assert!(
                tracks.iter().all(|layer| *layer <= bottom),
                "{layers} layers: {tracks:?}"
            );
            assert!(!vias.is_empty(), "{layers} layers: no via");
            assert!(
                vias.iter().all(|span| *span == (CopperLayer(0), bottom)),
                "{layers} layers: {vias:?}"
            );
            app.drc.on = true;
            app.invalidate_drc();
            app.refresh_drc();
            assert!(
                app.drc.marks.is_empty(),
                "{layers} layers: {:?}",
                app.drc.marks
            );
        }
    }

    /// The wall of [`walled`] again on the bottom: both outer layers are closed.
    fn walled_on_both_sides() -> App {
        let mut app = walled(6);
        let wall = app
            .board
            .netlist
            .iter()
            .find(|(_, net)| net.name == "WALL")
            .map(|(id, _)| id)
            .expect("the wall's net");
        app.board.tracks.insert(
            Track::segment(pt("0", "-9.5"), pt("0", "9.5"), mmv("0.5"), CopperLayer(5))
                .with_net(wall),
        );
        app
    }

    /// ★ **An inner layer with nothing poured on it is a signal layer.** With a wall on
    /// the top and on the bottom, and planes on L2 and L5, the only way across is L3 or
    /// L4 — and that is where the router goes, through one via at each end that is
    /// drilled through the whole board.
    #[test]
    fn the_router_crosses_on_an_inner_layer_when_the_outer_ones_are_closed() {
        let mut app = walled_on_both_sides();
        app.add_zone("WALL", &[2, 5]).expect("the planes");
        app.propose();
        assert!(app.proposal.is_some(), "{}", app.status);
        app.accept_proposal();
        let (tracks, vias) = routed_layers(&app);
        assert!(
            tracks
                .iter()
                .any(|layer| *layer == CopperLayer(2) || *layer == CopperLayer(3)),
            "nothing on L3 or L4: {tracks:?} ({})",
            app.status
        );
        assert!(
            tracks
                .iter()
                .all(|layer| *layer != CopperLayer(1) && *layer != CopperLayer(4)),
            "a track on a plane: {tracks:?}"
        );
        assert_eq!(vias.len(), 2, "one via down and one up: {vias:?}");
        assert!(
            vias.iter()
                .all(|span| *span == (CopperLayer(0), CopperLayer(5))),
            "{vias:?}"
        );
        app.drc.on = true;
        app.invalidate_drc();
        app.refresh_drc();
        // The two walls and the planes are one net that nothing joins: that is the
        // fixture's doing. Nothing else may be amiss
        let other: Vec<_> = app
            .drc
            .marks
            .iter()
            .filter(|(_, message)| !message.contains("of net 'WALL'"))
            .collect();
        assert!(other.is_empty(), "{other:?}");
    }

    /// **A layer with a zone on it is a plane, and no track is laid across it.** With
    /// every inner layer poured and both outer layers closed, the net is left unrouted
    /// instead of cutting a plane.
    #[test]
    fn the_router_does_not_cut_a_plane_to_get_across() {
        let mut app = walled_on_both_sides();
        app.add_zone("WALL", &[2, 3, 4, 5]).expect("the planes");
        app.propose();
        if app.proposal.is_some() {
            app.accept_proposal();
        }
        let (tracks, _) = routed_layers(&app);
        assert!(
            tracks
                .iter()
                .all(|layer| *layer == CopperLayer(0) || *layer == CopperLayer(5)),
            "a track on a plane: {tracks:?}"
        );
    }

    /// A one-layer board has no other side: the walled net is left unrouted instead of
    /// being given a via to nowhere.
    #[test]
    fn a_one_layer_board_is_routed_on_its_only_layer() {
        let mut app = walled(1);
        app.propose();
        if app.proposal.is_some() {
            app.accept_proposal();
        }
        assert!(app.board.vias.is_empty(), "a via on a one-layer board");
        assert!(
            app.board
                .tracks
                .values()
                .all(|track| track.layer == CopperLayer(0))
        );
    }

    /// Changing the number of layers from the window: the back stays the back, the active
    /// layer follows it, and one undo puts everything back.
    #[test]
    fn the_number_of_layers_changes_and_comes_back() {
        let mut app = walled(4);
        app.board.tracks.insert(Track::segment(
            pt("-8", "8"),
            pt("8", "8"),
            mmv("0.2"),
            CopperLayer(3),
        ));
        app.set_layer(CopperLayer(3));
        app.hidden_layers.push(CopperLayer(2));

        app.set_layer_count_told(6);
        assert_eq!(app.board.stackup.copper_count(), 6, "{}", app.status);
        assert!(
            app.board
                .tracks
                .values()
                .any(|track| track.layer == CopperLayer(5))
        );
        assert_eq!(app.editor.active_layer(), CopperLayer(5));
        assert_eq!(app.render.active_layer, CopperLayer(5));

        app.set_layer_count_told(2);
        assert_eq!(app.board.stackup.copper_count(), 2, "{}", app.status);
        assert_eq!(app.editor.active_layer(), CopperLayer(1));
        assert!(
            app.hidden_layers.is_empty(),
            "a layer that is gone stays hidden: {:?}",
            app.hidden_layers
        );

        app.undo_told();
        app.undo_told();
        assert_eq!(app.board.stackup.copper_count(), 4, "{}", app.status);
        assert!(
            app.board
                .tracks
                .values()
                .any(|track| track.layer == CopperLayer(3))
        );
        assert!(app.board.stackup.has(app.editor.active_layer()));
    }

    /// **Copper is not thrown away to make the change possible.** With a track on L2, going
    /// to two layers is refused and the bottom bar names the layer.
    #[test]
    fn layers_with_copper_are_not_removed() {
        let mut app = walled(4);
        app.board.tracks.insert(Track::segment(
            pt("-8", "8"),
            pt("8", "8"),
            mmv("0.2"),
            CopperLayer(1),
        ));
        let before = app.board.clone();
        app.set_layer_count_told(2);
        assert_eq!(app.board, before);
        assert!(app.status.contains("L2"), "{}", app.status);
        assert!(app.set_layer_count(2).is_err());
        assert!(app.set_layer_count(0).is_err());
        assert!(app.set_layer_count(33).is_err());
    }

    /// The layer list, the digit keys and the export all follow the board.
    #[test]
    fn a_two_layer_board_exports_two_copper_files() {
        let mut app = walled(2);
        let dir = std::env::temp_dir().join(format!("copperweft-two-layer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files = copperweft_fab::export::write_package(
            &app.board,
            &copperweft_fab::export::ExportOptions::default(),
            &dir,
        )
        .expect("export");
        let copper: Vec<&String> = files
            .iter()
            .filter(|name| name.starts_with("copper_"))
            .collect();
        assert_eq!(copper, ["copper_bottom_l2.gbr", "copper_top_l1.gbr"]);
        let _ = std::fs::remove_dir_all(&dir);

        // A layer the board does not have cannot be chosen
        app.set_layer(CopperLayer(1));
        assert_eq!(app.editor.active_layer(), CopperLayer(1));
        assert!(
            app.add_track("N1", 3, mmv("0.2"), vec![pt("0", "5"), pt("1", "5")])
                .is_err()
        );
        assert!(app.add_zone("N1", &[3]).is_err());
        assert!(app.add_zone("N1", &[2]).is_ok());
    }

    /// **"RF on the top layer only" follows the stackup.** On six layers an RF track
    /// on L5 or L6 is stopped just as one on L2; the rule does not stop at L4.
    #[test]
    fn rf_is_kept_to_the_top_of_a_six_layer_board() {
        let mut app = walled(4);
        let rf = app
            .board
            .netlist
            .add(Net::new("ANT").with_role(copperweft_model::NetRole::Rf));
        app.set_layer_count_told(6);
        assert_eq!(app.board.stackup.copper_count(), 6, "{}", app.status);
        let stopped = |app: &App| -> Vec<Option<CopperLayer>> {
            app.drc_report()
                .1
                .violations
                .iter()
                .filter(|v| v.source.contains("role:layers:rf"))
                .map(|v| v.layer)
                .collect()
        };
        for layer in 0..6 {
            let id = app.board.tracks.insert(
                Track::segment(pt("-8", "8"), pt("8", "8"), mmv("0.3"), CopperLayer(layer))
                    .with_net(rf),
            );
            let found = stopped(&app);
            if layer == 0 {
                assert!(found.is_empty(), "stopped on the top: {found:?}");
            } else {
                assert_eq!(found, [Some(CopperLayer(layer))], "L{}", layer + 1);
            }
            app.board.tracks.remove(id);
        }
    }

    /// **Zone fill asks the stackup which layers are outer.** On two layers the
    /// bottom is L2: a clearance rule for outer layers holds there too.
    #[test]
    fn a_fill_on_the_bottom_of_two_layers_keeps_an_outer_layer_clearance() {
        use copperweft_rules::{Bounds, Constraint, StoredRule};

        let mut app = walled(2);
        app.rules.extra.push(StoredRule {
            name: "outer_layers_wide".into(),
            constraint: Constraint::Clearance(Bounds::min(mmv("1"))),
            condition: String::new(),
            layers: copperweft_rules::LayerScope::Outer,
            severity: copperweft_rules::Severity::Error,
        });
        let other = app
            .board
            .netlist
            .iter()
            .find(|(_, net)| net.name == "WALL")
            .map(|(id, _)| id);
        let mut track = Track::segment(pt("-8", "5"), pt("8", "5"), mmv("0.2"), CopperLayer(1));
        track.net = other;
        app.board.tracks.insert(track);
        app.add_zone("N1", &[2]).expect("a zone on the bottom");
        app.refill_zones();
        let filled = |at: copperweft_geom::Point| {
            app.board.zones.iter().any(|(_, zone)| {
                zone.filled.as_ref().is_some_and(|polygons| {
                    polygons
                        .iter()
                        .any(|p| p.contains_point(at) != copperweft_geom::Containment::Outside)
                })
            })
        };
        // The track's edge is at y = 5.1 mm: 0.6 mm away is inside the 1 mm the rule asks for
        assert!(!filled(pt("0", "5.7")), "filled 0.6 mm from the track");
        assert!(filled(pt("0", "7")), "not filled well away from the track");
    }
}

/// **A component on the back lies under the ones on the front.** The placement
/// check and the spread before routing look at each face of the board by
/// itself; only pins that go through the board are in the way on both.
mod both_faces {
    use super::*;
    use copperweft_model::{Component, Footprint, Pad, PadShape, Side};

    fn square(size: &str) -> PadShape {
        PadShape::Rect {
            width: mmv(size),
            height: mmv(size),
        }
    }

    /// A footprint with one pad at each end, `reach` millimetres from the middle.
    fn two_pads(name: &str, reach: &str, drill: Option<&str>) -> Footprint {
        let mut footprint = Footprint::new(name);
        for (pad, sign) in [("1", "-"), ("2", "")] {
            let at = pt(&format!("{sign}{reach}"), "0");
            footprint.pads.push(match drill {
                Some(drill) => Pad::through_hole(pad, square("1.6"), at, mmv(drill)),
                None => Pad::smd(pad, square("1"), at),
            });
        }
        footprint
    }

    /// A 40 mm board: a battery holder (pads 20 mm apart) in the middle of the
    /// back, and on the front, over it, an IC with a capacitor too close to it.
    fn beacon() -> App {
        let mut app = App::with(Board::new(), None, String::new());
        app.outline_mm = ["40".into(), "40".into()];
        app.rect_outline_typed();
        let centre = app.board_box().expect("an outline").center();
        let at = |dx: &str, dy: &str| {
            copperweft_geom::Point::new(centre.x + mmv(dx), centre.y + mmv(dy))
        };
        let holder = app.board.footprints.insert(two_pads("HOLDER", "10", None));
        let chip = app.board.footprints.insert(two_pads("CHIP", "3", None));
        let small = app.board.footprints.insert(two_pads("C0402", "0.5", None));
        app.board
            .components
            .insert(Component::new("BT1", holder, at("0", "0")).on_side(Side::Bottom));
        app.board
            .components
            .insert(Component::new("U1", chip, at("0", "0")));
        // Its pad is 0.1 mm from U1's
        app.board
            .components
            .insert(Component::new("C1", small, at("4.6", "0")));
        app
    }

    fn where_is(app: &App, reference: &str) -> copperweft_geom::Point {
        app.board
            .components
            .values()
            .find(|component| component.reference == reference)
            .expect("the component")
            .at
    }

    fn overlapping(app: &App) -> Vec<String> {
        app.placement_report()["overlapping"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|pair| pair.as_str().expect("a pair").to_owned())
            .collect()
    }

    /// ★ The holder on the back is not "overlapping" the circuit on the front,
    /// and spreading the front apart leaves it in the middle of the board.
    #[test]
    fn a_part_on_the_back_stays_under_the_parts_on_the_front() {
        let mut app = beacon();
        assert_eq!(overlapping(&app), Vec::<String>::new());
        // Exactly under U1, and still a component that has been placed
        assert_eq!(where_is(&app, "BT1"), where_is(&app, "U1"));
        assert!(app.unplaced_parts().is_empty());
        assert_eq!(app.placement_report()["unplaced"], serde_json::json!([]));
        assert_eq!(app.work_left().to_place, 0);
        let (holder, chip, capacitor) = (
            where_is(&app, "BT1"),
            where_is(&app, "U1"),
            where_is(&app, "C1"),
        );

        let reply = app.spread_parts(mmv("1"), mmv("0.5"));
        assert_eq!(reply["still_too_close"], 0, "{reply}");
        assert_eq!(where_is(&app, "BT1"), holder, "the holder was pushed away");
        // The two on the front were too close, and are moved apart as before
        assert!(
            where_is(&app, "U1") != chip || where_is(&app, "C1") != capacitor,
            "nothing on the front moved: {reply}"
        );
        assert_eq!(overlapping(&app), Vec::<String>::new());
    }

    /// The same two components on the same face are in each other's way.
    #[test]
    fn the_same_parts_on_one_face_overlap() {
        let mut app = beacon();
        for (_, component) in app.board.components.iter_mut() {
            component.side = Side::Top;
            // Not at the very same point: that is a pile nobody has placed yet
            if component.reference == "U1" {
                component.at.x -= mmv("0.5");
            }
        }
        assert_eq!(overlapping(&app), ["BT1 and U1", "BT1 and C1"]);
        let holder = where_is(&app, "BT1");
        app.spread_parts(mmv("1"), mmv("0.5"));
        assert!(
            where_is(&app, "BT1") != holder || overlapping(&app).is_empty(),
            "nothing was done about the overlap"
        );
    }

    /// Pins through the board come out on the other face: a component there
    /// may lie between them, and not on them.
    #[test]
    fn pins_through_the_board_are_in_the_way_on_the_other_face() {
        let mut app = beacon();
        // Beside the middle: at the very point where U1 is it would be a pile
        let mut centre = where_is(&app, "BT1");
        centre.x += mmv("0.25");
        let header = app
            .board
            .footprints
            .insert(two_pads("HEADER", "6", Some("1")));
        // Its pins straddle U1 on the front, and stand inside the holder's
        // outline on the back, clear of the holder's pads
        let id = app
            .board
            .components
            .insert(Component::new("J1", header, centre));
        let pairs = overlapping(&app);
        assert!(pairs.contains(&"BT1 and J1".to_owned()), "{pairs:?}");
        assert!(pairs.contains(&"U1 and J1".to_owned()), "{pairs:?}");

        // Turned a quarter, its pins are above and below the row of pads on
        // the back: on the back there is free board between them
        app.board.components.get_mut(id).expect("J1").rotation =
            copperweft_units::Angle::from_deg(90);
        let pairs = overlapping(&app);
        assert!(!pairs.contains(&"BT1 and J1".to_owned()), "{pairs:?}");
    }
}

mod preview_3d;

mod ai_run;
mod circuit_apply;
mod example;
mod example_board;
mod example_library;
mod input_files;
mod kicad_import;
mod area_arrays {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape, PinRef};

    /// A 6 × 6 ball grid array at 1.27mm, every ball on a net of its own that ends
    /// on a pad of a ring of 36 pads around it (the pad that lies in the ball's
    /// direction, so that the nets need not cross).
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "angles of positions a few millimetres from the origin"
    )]
    fn an_array_and_its_pads() -> (Board, copperweft_model::Netlist) {
        an_array_with(false)
    }

    /// [`an_array_and_its_pads`]; with `supply`, the four balls in the middle are one
    /// net, `VCC`, with a pad at the top edge of the board and a plane on the back
    /// that lies along that edge only — not under the array.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "angles of positions a few millimetres from the origin"
    )]
    fn an_array_with(supply: bool) -> (Board, copperweft_model::Netlist) {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-20", "-20"),
            pt("20", "20"),
        )));
        let pitch = mmv("1.27");
        let mut array = Footprint::new("BGA36");
        let mut balls: Vec<(String, f64)> = Vec::new();
        for (row, letter) in (0..6i64).zip(["A", "B", "C", "D", "E", "F"]) {
            for col in 0..6i64 {
                let name = format!("{letter}{}", col + 1);
                // Half a pitch off the centre: an even number of rows and columns
                let at = copperweft_geom::Point::new(
                    pitch * (2 * col - 5) / 2,
                    pitch * (5 - 2 * row) / 2,
                );
                array.pads.push(Pad::smd(
                    name.clone(),
                    PadShape::Circle {
                        diameter: mmv("0.5"),
                    },
                    at,
                ));
                balls.push((name, (at.y.as_nm() as f64).atan2(at.x.as_nm() as f64)));
            }
        }
        let array = board.footprints.insert(array);
        board
            .components
            .insert(Component::new("U1", array, pt("0", "0")));
        let mut land = Footprint::new("LAND");
        land.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0", "0"),
        ));
        let land = board.footprints.insert(land);
        balls.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut netlist = copperweft_model::Netlist::new();
        for (index, (ball, _)) in balls.iter().enumerate() {
            // 36 pads on a circle of radius 15mm, at the middle of each ball's share
            let angle = -std::f64::consts::PI + (index as f64 + 0.5) * std::f64::consts::TAU / 36.0;
            let at = copperweft_geom::Point::new(
                Nm::new((15_000_000.0 * angle.cos()) as i64),
                Nm::new((15_000_000.0 * angle.sin()) as i64),
            );
            let reference = format!("P{index}");
            if supply && ["C3", "C4", "D3", "D4"].contains(&ball.as_str()) {
                continue;
            }
            board
                .components
                .insert(Component::new(reference.clone(), land, at));
            netlist.add(Net::new(format!("S_{ball}")).with_pins([
                NetPin::new(PinRef::new("U1", ball.as_str())),
                NetPin::new(PinRef::new(reference, "1")),
            ]));
        }
        if supply {
            board
                .components
                .insert(Component::new("PV", land, pt("0", "18")));
            let vcc = netlist.add(
                Net::new("VCC").with_pins(
                    ["C3", "C4", "D3", "D4"]
                        .into_iter()
                        .map(|ball| NetPin::new(PinRef::new("U1", ball)))
                        .chain([NetPin::new(PinRef::new("PV", "1"))]),
                ),
            );
            let mut plane = copperweft_model::Zone::new(
                Contour::from_aabb(Aabb::from_corners(pt("-19", "16.5"), pt("19", "19.5"))),
                vec![CopperLayer(1)],
                mmv("0.2"),
                mmv("0.2"),
            );
            plane.net = Some(vcc);
            board.zones.insert(plane);
            board.netlist = netlist.clone();
            let mut app = App::with(board, None, String::new());
            app.refill_zones();
            board = app.board;
        }
        (board, netlist)
    }

    /// **A supply ball with no plane under it is led to the plane by a track.** The
    /// plane of a split layer ends short of some of the balls it feeds; a via beside
    /// such a ball reaches nothing by itself, and the search goes on from it.
    #[test]
    fn a_supply_ball_off_its_plane_is_led_to_it() {
        let (board, netlist) = an_array_with(true);
        let rules = ruleset_for(&netlist);
        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &rules,
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert_eq!(failed, 0, "{failed} nets were not routed");
        let mut after = board.clone();
        after.netlist = netlist.clone();
        copperweft_edit::apply(&mut after, &set).expect("apply");
        let items = copperweft_drc::items(
            &after,
            &after.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let open = copperweft_drc::ratsnest(&items);
        assert!(open.is_empty(), "{} pairs are not connected", open.len());
        // The pad at the edge has its via in the plane, beside it
        assert!(
            after
                .vias
                .values()
                .any(|via| via.at.y > mmv("16.5") && via.at.x.abs() < mmv("2")),
            "no via beside the pad over the plane"
        );
    }

    /// **Every ball of an array is led out, the inner ones through a via beside the
    /// ball, and none through a via in its own land.** The grid alone gets a ball
    /// inside the array out only by drilling its land.
    #[test]
    fn the_balls_of_an_array_are_led_out_without_a_via_in_a_land() {
        let (board, netlist) = an_array_and_its_pads();
        let rules = ruleset_for(&netlist);
        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &rules,
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.15"),
        )
        .expect("proposal");
        assert_eq!(failed, 0, "{failed} of 36 nets were not routed");

        let mut after = board.clone();
        after.netlist = netlist.clone();
        copperweft_edit::apply(&mut after, &set).expect("apply");
        let items = copperweft_drc::items(
            &after,
            &after.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        assert!(copperweft_drc::ratsnest(&items).is_empty(), "not connected");
        let report = copperweft_drc::check(&copperweft_drc::DrcInput::new(&items, &rules, 4));
        let errors: Vec<String> = report.errors().map(|v| v.message.clone()).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        // The four balls in the middle have two rows around them: no track reaches
        // them on the top, so each has a via, and it stands between the balls
        let beside: Vec<_> = after
            .vias
            .values()
            .filter(|via| via.at.x.abs() < mmv("1.3") && via.at.y.abs() < mmv("1.3"))
            .collect();
        assert!(beside.len() >= 4, "{} vias under the array", beside.len());
    }
}

mod pads_of_one_name {
    use super::*;
    use copperweft_geom::{Aabb, Contour};
    use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape, PinRef};

    /// **A pin with several pads has every one of them joined.** The shell of a
    /// connector is four lands of one name, and the circuit knows them as one pin;
    /// the router used to join the first and leave the rest open.
    #[test]
    fn every_pad_of_a_pin_is_joined() {
        let mut board = Board::new();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-10", "-10"),
            pt("10", "10"),
        )));
        let square = PadShape::Rect {
            width: mmv("1"),
            height: mmv("1"),
        };
        let mut shell = Footprint::new("SHELL");
        for (x, y) in [("-4", "-3"), ("4", "-3"), ("-4", "3"), ("4", "3")] {
            shell.pads.push(Pad::smd("SH", square.clone(), pt(x, y)));
        }
        let shell = board.footprints.insert(shell);
        board
            .components
            .insert(Component::new("J1", shell, pt("0", "0")));
        let mut land = Footprint::new("LAND");
        land.pads.push(Pad::smd("1", square, pt("0", "0")));
        let land = board.footprints.insert(land);
        board
            .components
            .insert(Component::new("TP1", land, pt("0", "7")));
        let mut netlist = copperweft_model::Netlist::new();
        netlist.add(Net::new("SHIELD").with_pins([
            NetPin::new(PinRef::new("J1", "SH")),
            NetPin::new(PinRef::new("TP1", "1")),
        ]));
        let rules = ruleset_for(&netlist);
        let (set, failed) = propose_routes(
            &board,
            &netlist,
            &rules,
            &copperweft_rules::RolePolicy::default(),
            mmv("0.2"),
            mmv("0.2"),
        )
        .expect("proposal");
        assert_eq!(failed, 0);
        let mut after = board.clone();
        after.netlist = netlist.clone();
        copperweft_edit::apply(&mut after, &set).expect("apply");
        let items = copperweft_drc::items(
            &after,
            &after.netlist,
            &copperweft_drc::BoardItems::default(),
        );
        let open = copperweft_drc::ratsnest(&items);
        assert!(
            open.is_empty(),
            "{} pads of the shell are left open",
            open.len()
        );
    }
}

mod lengths {
    use super::*;
    use copperweft_model::{Net, Track};

    /// `board lengths` adds up the tracks of each net asked for, and sets the two
    /// halves of a pair side by side.
    #[test]
    fn the_lengths_of_a_pair_and_their_skew_are_reported() {
        let mut board = Board::new();
        let mut netlist = copperweft_model::Netlist::new();
        let positive = netlist.add(Net::new("CK_P"));
        let negative = netlist.add(Net::new("CK_N"));
        let other = netlist.add(Net::new("RESET"));
        board.netlist = netlist;
        let mut lay = |net, from: (&str, &str), to: (&str, &str)| {
            board.tracks.insert(
                Track::segment(
                    pt(from.0, from.1),
                    pt(to.0, to.1),
                    mmv("0.1"),
                    CopperLayer(0),
                )
                .with_net(net),
            );
        };
        lay(positive, ("0", "0"), ("10", "0"));
        lay(positive, ("10", "0"), ("10", "2"));
        lay(negative, ("0", "1"), ("9", "1"));
        lay(other, ("0", "5"), ("30", "5"));
        let app = App::with(board, None, String::new());

        let told = app.net_lengths(&["CK_"]);
        assert_eq!(told["nets"].as_array().map(Vec::len), Some(2), "{told}");
        assert_eq!(told["longest"], "12mm");
        assert_eq!(told["spread"], "3mm");
        assert_eq!(told["pairs"][0]["pair"], "CK");
        assert_eq!(told["pairs"][0]["skew"], "3mm");
        // With no prefix, every net that has a track
        assert_eq!(
            app.net_lengths(&[])["nets"].as_array().map(Vec::len),
            Some(3)
        );
    }
}

mod pages;
mod sheet_editing;
mod tidy_routing;

mod window_use;
