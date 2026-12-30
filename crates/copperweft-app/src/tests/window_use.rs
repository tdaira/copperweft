//! Operates the window **in the order a person presses things** and pins down
//! that nothing is out of reach and nothing takes effect by mistake.
//!
//! These guard against defects of the kind "each part works on its own, but put
//! together as a window it cannot be used", which tests that call methods
//! directly do not catch.
//!
//! The tests look for text on the screen and press it ([`Window::find`]), so
//! they also run on a machine with no glyphs — what is searched is the string
//! that was laid out, not the picture that was drawn.

use super::shot::Window;
use super::*;

fn opened(width: f32, height: f32) -> (Window, App) {
    let mut window = Window::new(width, height);
    let mut app = App::open(None, true);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);
    (window, app)
}

fn press(window: &mut Window, app: &mut App, text: &str) {
    assert!(window.click_text(app, text), "\"{text}\" is not on screen");
    window.settle(app);
}

/// **What is always needed is visible even in a small window.**
///
/// At a height of 800px the save and fabrication buttons and the status line are
/// inside the window, where they can be pressed and read.
#[test]
fn save_export_and_status_are_always_on_screen() {
    for (width, height) in [(1440.0, 900.0), (960.0, 600.0)] {
        let (window, app) = opened(width, height);
        for text in ["Save", "Fabrication files"] {
            let at = window
                .find(text)
                .unwrap_or_else(|| panic!("\"{text}\" is not visible at {width}×{height}"));
            assert!(
                at.y < height && at.x < width,
                "\"{text}\" is outside the window: {at:?}"
            );
        }
        let status = window
            .find(&app.status)
            .expect("the status line is not visible");
        assert!(
            status.y < height,
            "the status line is outside the window: {status:?}"
        );
    }
}

/// **Every tab opens and shows its contents.** Reachable whatever the window's height.
#[test]
fn every_tab_opens_in_a_small_window() {
    let (mut window, mut app) = opened(960.0, 600.0);
    for (tab, shows) in [
        ("Components", "Build from the library"),
        ("Nets", "New net"),
        ("Rules", "Clearance"),
        ("Checks", "Run ERC"),
        ("Auto", "Route the rest"),
        ("Overview", "Make it this rectangle"),
        ("Selection", "Nothing selected"),
    ] {
        press(&mut window, &mut app, tab);
        if tab == "Checks" {
            capture(&window, "08-small");
        }
        assert!(
            window.find(shows).is_some(),
            "opening \"{tab}\" does not show \"{shows}\""
        );
    }
}

/// **Characters typed into a field do not act as tool keys.**
///
/// Typing "w" into a net name does not switch to the route tool, and Backspace
/// inside a field does not delete the selected track.
#[test]
fn typing_in_a_field_does_not_fire_tool_shortcuts() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);

    // Draw one track and select it
    window.key(&mut app, egui::Key::W, none);
    for (x, y) in [("-3.25", "3"), ("2", "3")] {
        let at = app.screen_of(pt(x, y));
        window.click(&mut app, at);
    }
    window.key(&mut app, egui::Key::Enter, none);
    window.key(&mut app, egui::Key::S, none);
    let on_track = app.screen_of(pt("0", "3"));
    window.click(&mut app, on_track);
    assert_eq!(app.board.tracks.len(), 1);
    assert_eq!(
        app.editor.selection().len(),
        1,
        "the track was not selected"
    );

    press(&mut window, &mut app, "Nets");
    let field = window.find("Name (e.g. GND)").expect("the net name field");
    window.click(&mut app, field);
    // W, Z, R, B and 1 are all tool or layer keys
    window.type_text(&mut app, "wzrb1x");
    window.key(&mut app, egui::Key::Backspace, none);

    assert_eq!(app.new_net, "wzrb1", "the text did not go into the field");
    assert_eq!(
        app.editor.tool(),
        Tool::Select,
        "a typed character changed the tool"
    );
    assert_eq!(
        app.editor.active_layer(),
        CopperLayer(0),
        "a typed character changed the layer"
    );
    assert_eq!(app.board.tracks.len(), 1, "Backspace deleted the track");
}

/// **Selecting a net shows the field for setting its role.**
///
/// The field is there on every frame while the net is selected, so a role can be
/// set from the window.
#[test]
fn a_net_role_can_be_set_from_the_window() {
    let (mut window, mut app) = opened(1440.0, 900.0);
    press(&mut window, &mut app, "Nets");
    let field = window.find("Name (e.g. GND)").expect("the net name field");
    window.click(&mut app, field);
    window.type_text(&mut app, "VBUS");
    press(&mut window, &mut app, "Create");
    let id = app.zone_net.expect("the created net is not selected");

    // Still there however many frames pass
    window.settle(&mut app);
    assert!(
        window.find("Set role").is_some(),
        "the role field is not shown"
    );

    app.role_choice = copperweft_model::NetRole::ALL
        .into_iter()
        .find(|role| *role != app.board.netlist.get(id).expect("the net").role)
        .expect("a different role");
    press(&mut window, &mut app, "Set role");
    assert_eq!(
        app.board.netlist.get(id).expect("the net").role,
        app.role_choice
    );
}

/// **Press a pad and connect it to a net with one button. The button says which pad.**
#[test]
fn a_pad_is_assigned_to_a_net_through_the_window() {
    let (mut window, mut app) = opened(1440.0, 900.0);
    let net = app.editor.add_net(&mut app.board, "SIG").expect("SIG");
    app.zone_net = Some(net);
    press(&mut window, &mut app, "Nets");

    let pad = app.screen_of(pt("-3.25", "3"));
    window.click(&mut app, pad);
    window.settle(&mut app);
    press(&mut window, &mut app, "Connect R1.2 to this net");
    let pins = &app.board.netlist.get(net).expect("SIG").pins;
    assert_eq!(pins.len(), 1, "not connected");
    assert_eq!(app.status, "Connected to SIG");
}

/// **Reference designators do not collide.** If the opened board has `U1`, the next is `U2`.
///
/// Adding to an existing board never produces a duplicate designator.
#[test]
fn a_placed_part_gets_an_unused_reference_and_is_selected() {
    let (mut window, mut app) = opened(1440.0, 900.0);
    // Give the board a U1 first
    let footprint = *app.board.footprints.iter().next().expect("a footprint").0;
    app.board
        .components
        .insert(copperweft_model::Component::new(
            "U1",
            footprint,
            pt("0", "6"),
        ));

    press(&mut window, &mut app, "Components");
    press(&mut window, &mut app, "SOIC-8");
    press(
        &mut window,
        &mut app,
        "Build and place at the centre of the view",
    );

    let references: Vec<&str> = app
        .board
        .components
        .values()
        .map(|component| component.reference.as_str())
        .collect();
    assert_eq!(
        references.iter().filter(|r| **r == "U1").count(),
        1,
        "U1 is duplicated: {references:?}"
    );
    assert!(references.contains(&"U2"), "{references:?}");
    // What was placed is selected and can be moved straight away
    let chosen = app
        .selected_part()
        .expect("the placed component is not selected");
    assert_eq!(chosen.reference, "U2");
    assert_eq!(app.editor.tool(), Tool::Select);
}

/// **The selected component's value and part number go into the fields.** Correcting
/// them does not mean retyping everything.
#[test]
fn selecting_a_part_loads_its_value_and_part_number() {
    let (mut window, mut app) = opened(1440.0, 900.0);
    let r1 = app.screen_of(pt("-4.75", "3"));
    window.click(&mut app, r1);
    app.part_value = "10k".into();
    app.part_mpn = "RC0603FR-0710KL".into();
    app.apply_part_info();

    // Selecting another component switches the fields to that component's
    // (empty) values; going back restores the original values
    let r2 = app.screen_of(pt("-4.75", "0"));
    window.click(&mut app, r2);
    window.settle(&mut app);
    assert_eq!(
        app.part_value, "",
        "the previous component's value is still there"
    );
    window.click(&mut app, r1);
    window.settle(&mut app);
    assert_eq!(app.part_value, "10k");
    assert_eq!(app.part_mpn, "RC0603FR-0710KL");
}

/// **A violation's reason can be read, and pressing it goes there.**
///
/// A red circle alone does not say what the violation is.
#[test]
fn drc_violations_are_listed_and_clicking_one_looks_at_it() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    // Run from R2.1 across R3.2's pad (copper with no net touches copper with no net)
    window.key(&mut app, egui::Key::W, none);
    for (x, y) in [("-4.75", "0"), ("-3.25", "-3"), ("-1", "-3")] {
        let at = app.screen_of(pt(x, y));
        window.click(&mut app, at);
    }
    window.key(&mut app, egui::Key::Enter, none);
    window.settle(&mut app);
    assert!(!app.drc.marks.is_empty(), "no violation was reported");

    // The chip in the top bar shows the count, and pressing it opens the Checks tab
    let chip = format!("DRC {}", app.drc.marks.len());
    press(&mut window, &mut app, &chip);
    assert_eq!(app.tab, crate::inspector::Tab::Checks);
    let (at, message) = app.drc.marks[0].clone();
    press(&mut window, &mut app, &message);
    assert_eq!(
        app.camera.center(),
        at,
        "the view did not move to the violation"
    );
}

/// **With nowhere to save to, the window asks.** A design started from the demo
/// can be saved too.
#[test]
fn saving_without_a_path_asks_for_a_name_and_saves_there() {
    let dir = std::env::temp_dir().join(format!("cw-save-as-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a place to put it");
    let target = dir.join(format!("asked.{}", copperweft_project::EXTENSION));

    let (mut window, mut app) = opened(1440.0, 900.0);
    press(&mut window, &mut app, "Save");
    assert!(app.save_as.is_some(), "did not ask where to save");
    assert!(
        window.find("Save as").is_some(),
        "the asking dialog is not shown"
    );

    // Never write over something that exists and is not a Copperweft project
    app.save_to(&dir.display().to_string());
    assert!(
        app.path.is_none(),
        "took someone else's folder as the save location"
    );

    app.save_as = None;
    app.save_to(&target.display().to_string());
    assert!(
        copperweft_project::is_project(&target),
        "not saved: {}",
        app.status
    );
    assert!(!app.is_modified(), "still unsaved after saving");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ★ "Save as" (Ctrl+Shift+S) saves an open project somewhere else, **with everything
/// its folder holds**, and the window works on the new place from then on.
///
/// The place is chosen in the operating system's file dialog, which hands back a path;
/// what is tested here is what happens with that path. A name given without `.cwft`
/// gets it.
#[test]
fn save_as_moves_the_work_to_the_chosen_place_and_takes_everything_along() {
    let dir = std::env::temp_dir().join(format!("cw-save-elsewhere-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("other")).expect("a place to put it");
    let first = dir.join(format!("first.{}", copperweft_project::EXTENSION));

    let (mut window, mut app) = opened(1440.0, 900.0);
    app.save_to(&first.display().to_string());
    assert!(copperweft_project::is_project(&first), "{}", app.status);
    // Something a save does not write: it belongs to the project all the same
    std::fs::write(first.join("notes.txt"), "kept by hand").expect("writes");

    // Ctrl+Shift+S asks where, offering the project's own name
    let chord = egui::Modifiers {
        command: true,
        ctrl: true,
        shift: true,
        ..egui::Modifiers::default()
    };
    window.key(&mut app, egui::Key::S, chord);
    assert_eq!(
        app.save_as.as_deref(),
        Some(format!("first.{}", copperweft_project::EXTENSION).as_str()),
        "{}",
        app.status
    );
    app.save_as = None;

    // The dialog's answer, typed without the ending
    app.save_to(&dir.join("other").join("second").display().to_string());
    let second = dir
        .join("other")
        .join(format!("second.{}", copperweft_project::EXTENSION));
    assert_eq!(
        app.path.as_deref(),
        Some(second.as_path()),
        "{}",
        app.status
    );
    assert!(copperweft_project::is_project(&second), "{}", app.status);
    assert_eq!(
        std::fs::read_to_string(second.join("notes.txt")).unwrap_or_default(),
        "kept by hand"
    );
    assert!(!app.is_modified());
    // The first project is still there, as it was
    assert!(copperweft_project::is_project(&first));
    assert_eq!(
        copperweft_project::read(&first).expect("reads").board,
        copperweft_project::read(&second).expect("reads").board
    );
    // A later plain save goes to the new place
    press(&mut window, &mut app, "Save");
    assert!(
        app.status.contains(&second.display().to_string()),
        "{}",
        app.status
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **What to press next changes with the tool and with how far it has got.**
#[test]
fn the_hint_follows_the_tool_and_its_progress() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    let idle = app.next_step();
    window.key(&mut app, egui::Key::W, none);
    let ready = app.next_step();
    let start = app.screen_of(pt("-3.25", "3"));
    window.click(&mut app, start);
    let routing = app.next_step();
    assert!(
        idle != ready && ready != routing,
        "{idle} / {ready} / {routing}"
    );
    assert!(
        routing.contains("Enter"),
        "does not say how to finish: {routing}"
    );
    // It is on the screen too
    window.settle(&mut app);
    assert!(
        window
            .find("press a pad or a track end to finish")
            .is_some()
    );
    window.key(&mut app, egui::Key::Escape, none);
    assert_eq!(app.next_step(), ready);
}

/// **The board outline and keepouts have keys too** (O, K), besides the buttons
/// in the panel.
#[test]
fn outline_and_keepout_have_keys() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    window.key(&mut app, egui::Key::O, none);
    assert_eq!(app.editor.tool(), Tool::Outline);
    window.key(&mut app, egui::Key::K, none);
    assert_eq!(app.editor.tool(), Tool::Keepout);
}

/// The centre of one pad on the front layer for each component.
fn pad_centres(app: &App) -> Vec<copperweft_geom::Point> {
    let mut out = Vec::new();
    for (_, component) in app.board.components.iter() {
        let Some(footprint) = app.board.footprints.get(component.footprint) else {
            continue;
        };
        if let Some(pad) = footprint.pads.first() {
            out.push(pad.bounds_in_board(component.transform()).center());
        }
    }
    out
}

/// An empty spot outside the board (`dx`, `dy` mm from the outline's top-right corner).
fn outside(app: &App, dx: &str, dy: &str) -> copperweft_geom::Point {
    let corner = app.board.outline[0].aabb().max();
    let step = pt(dx, dy);
    copperweft_geom::Point::new(corner.x + step.x, corner.y + step.y)
}

/// Zooms out until the area outside the outline is on the screen.
fn zoomed_out(window: &mut Window, app: &mut App) {
    app.camera = app
        .camera
        .zoomed(3, copperweft_view::Screen::new(600.0, 400.0), app.view);
    window.settle(app);
    let far = app.screen_of(outside(app, "8", "6"));
    assert!(
        app.canvas_rect.contains(far),
        "the outside point is not on the screen"
    );
}

/// ★ **Press a pad, press the destination pad, and there is one track.**
///
/// The line does not go on extending after the destination: ending it does not
/// take knowing about Enter or the double press.
#[test]
fn two_clicks_draw_a_track_from_pad_to_pad() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    let pads = pad_centres(&app);
    let (from, to) = (pads[0], pads[1]);
    let before = app.board.tracks.len();
    window.key(&mut app, egui::Key::W, none);
    let start = app.screen_of(from);
    window.click(&mut app, start);
    assert!(matches!(
        app.editor.state(),
        copperweft_view::ToolState::Routing { .. }
    ));
    let target = app.screen_of(to);
    window.click(&mut app, target);
    assert_eq!(
        *app.editor.state(),
        copperweft_view::ToolState::Idle,
        "pressing the destination pad does not finish: {}",
        app.status
    );
    assert_eq!(app.board.tracks.len(), before + 1);
    let track = app.board.tracks.values().last().expect("a track");
    assert_eq!(track.points.first(), Some(&from));
    assert_eq!(track.points.last(), Some(&to));
    // In between, everything is in 45° steps
    for pair in track.points.windows(2) {
        let (dx, dy) = (pair[1].x - pair[0].x, pair[1].y - pair[0].y);
        assert!(
            dx == Nm::ZERO || dy == Nm::ZERO || dx.abs() == dy.abs(),
            "odd angle: {pair:?}"
        );
    }
}

/// ★ **A point is placed even if the pointer slips a little after pressing.**
///
/// A hand moves a few pixels while pressing. Treating that as a "drag" and
/// discarding it means pressing does not start a line.
#[test]
fn a_click_that_slips_still_places_a_point() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    zoomed_out(&mut window, &mut app);
    window.key(&mut app, egui::Key::W, none);
    let at = app.screen_of(outside(&app, "2", "2"));
    window.slipping_click(&mut app, at, egui::vec2(9.0, 4.0));
    assert!(
        matches!(
            app.editor.state(),
            copperweft_view::ToolState::Routing { .. }
        ),
        "a click that slipped did not start a line"
    );
    // With the select tool a slip is a drag (on an empty spot nothing moves)
    window.key(&mut app, egui::Key::Escape, none);
    window.key(&mut app, egui::Key::S, none);
    let edits = app.editor.edits();
    window.slipping_click(&mut app, at, egui::vec2(9.0, 4.0));
    assert_eq!(app.editor.edits(), edits);
}

/// ★ **A right-click finishes what is being drawn, up to that point.**
#[test]
fn a_right_click_ends_the_track_where_it_is() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    zoomed_out(&mut window, &mut app);
    let before = app.board.tracks.len();
    window.key(&mut app, egui::Key::W, none);
    let start = app.screen_of(outside(&app, "2", "2"));
    window.click(&mut app, start);
    let corner = app.screen_of(outside(&app, "6", "2"));
    window.click(&mut app, corner);
    assert_eq!(
        app.board.tracks.len(),
        before,
        "finished at a corner by mistake"
    );
    window.right_click(&mut app, corner);
    assert_eq!(
        app.board.tracks.len(),
        before + 1,
        "a right-click does not finish"
    );
    assert_eq!(*app.editor.state(), copperweft_view::ToolState::Idle);
}

/// ★ **A keepout can be drawn in the window.** Choose the name and the scope,
/// press the corners, and close it at the start point.
#[test]
fn a_keepout_is_drawn_and_closed_in_the_window() {
    let none = egui::Modifiers::default();
    let (mut window, mut app) = opened(1440.0, 900.0);
    zoomed_out(&mut window, &mut app);
    let before = app.board.keepouts.len();
    window.key(&mut app, egui::Key::K, none);
    window.settle(&mut app);
    // The settings fields are shown
    for text in ["Name", "All layers", "All copper", "Tracks and vias"] {
        assert!(window.find(text).is_some(), "\"{text}\" is missing");
    }
    assert!(window.click_text(&mut app, "Tracks and vias"));
    app.editor.keepout_options().name = "TEST_AREA".into();
    let corners = [("2", "1"), ("7", "1"), ("7", "5"), ("2", "5")];
    for (x, y) in corners {
        let at = app.screen_of(outside(&app, x, y));
        window.click(&mut app, at);
    }
    window.settle(&mut app);
    assert!(
        window
            .find("press the start point again to close")
            .is_none()
            || app.board.keepouts.len() == before,
        "created before it was closed"
    );
    assert!(
        app.next_step()
            .contains("press the start point again to close")
    );
    let first = app.screen_of(outside(&app, "2", "1"));
    window.click(&mut app, first);
    assert_eq!(
        app.board.keepouts.len(),
        before + 1,
        "pressing the start point does not close it"
    );
    let keepout = app.board.keepouts.values().last().expect("a keepout");
    assert_eq!(keepout.name.as_deref(), Some("TEST_AREA"));
    assert!(keepout.rules.forbids_tracks() && !keepout.rules.forbids_zones());
    // It appears in the list on the right and can be undone
    window.key(&mut app, egui::Key::S, none);
    press(&mut window, &mut app, "Overview");
    assert!(window.find("TEST_AREA").is_some(), "not in the list");
    app.editor.undo(&mut app.board);
    assert_eq!(app.board.keepouts.len(), before);
}

/// ★ **Dragging from an empty spot selects what the drag encloses.**
#[test]
fn dragging_from_empty_space_selects_what_is_inside() {
    let (mut window, mut app) = opened(1440.0, 900.0);
    zoomed_out(&mut window, &mut app);
    let bounds = app.board.outline[0].aabb();
    let low = copperweft_geom::Point::new(
        bounds.min().x - pt("3", "0").x,
        bounds.min().y - pt("3", "0").x,
    );
    let (from, to) = (app.screen_of(outside(&app, "3", "3")), app.screen_of(low));
    let placed: Vec<_> = app.board.components.iter().map(|(_, c)| c.at).collect();
    window.drag(&mut app, from, to);
    assert_eq!(
        app.editor
            .selection()
            .iter()
            .filter(|object| matches!(object, copperweft_edit::ObjectRef::Component(_)))
            .count(),
        app.board.components.len(),
        "not everything was selected"
    );
    // Enclosing alone moves nothing
    let now: Vec<_> = app.board.components.iter().map(|(_, c)| c.at).collect();
    assert_eq!(placed, now);
    // Pressing an empty spot clears the selection
    window.click(&mut app, from);
    assert!(app.editor.selection().is_empty());
}

/// ★ **Retyping the outline's dimensions does not move the board's centre.**
#[test]
fn retyping_the_outline_size_keeps_the_board_where_it_is() {
    let (_window, mut app) = opened(1440.0, 900.0);
    let centre = app.board.outline[0].aabb().center();
    app.outline_mm = ["44".into(), "36".into()];
    app.rect_outline_typed();
    let bounds = app.board.outline[0].aabb();
    assert_eq!(
        (bounds.width(), bounds.height()),
        (pt("44", "36").x, pt("44", "36").y)
    );
    assert_eq!(bounds.center(), centre, "the outline shifted");
}

/// ★ **From inside the window, a new board can be started and a saved one opened.**
///
/// A board could once be opened only through the start-up argument, and starting
/// from nothing meant launching the window again.
#[test]
fn a_board_is_started_saved_and_reopened_from_the_window() {
    let (mut window, mut app) = opened(1440.0, 900.0);
    assert!(window.find("New").is_some() && window.find("Open").is_some());
    let parts = app.board.components.len();
    assert!(parts > 0);

    // With no changes, it becomes a new board without asking
    assert!(window.click_text(&mut app, "New"));
    assert_eq!(app.board.components.len(), 0);
    assert!(app.path.is_none() && !app.is_modified());

    // Enter an outline and save
    app.outline_mm = ["20".into(), "10".into()];
    app.rect_outline_typed();
    let dir = std::env::temp_dir().join(format!(
        "copperweft-window-open-{}.{}",
        std::process::id(),
        copperweft_project::EXTENSION
    ));
    let _ = std::fs::remove_dir_all(&dir);
    app.save_to(&dir.display().to_string());
    assert!(!app.is_modified(), "{}", app.status);

    // With changes, it asks whether they may be discarded
    app.outline_mm = ["22".into(), "10".into()];
    app.rect_outline_typed();
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "New"));
    window.settle(&mut app);
    assert!(!app.board.outline.is_empty(), "discarded without asking");
    assert!(window.click_text(&mut app, "Cancel"));
    window.settle(&mut app);
    assert!(!app.board.outline.is_empty());
    assert!(window.click_text(&mut app, "New"));
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Discard and start"));
    assert!(app.board.outline.is_empty());

    // Open. A path that does not exist is refused, and the current board is unchanged
    app.ask_open();
    app.open_from("no-such-board.cwft");
    assert!(
        app.status.contains("is not a Copperweft project"),
        "{}",
        app.status
    );
    assert!(app.open_as.is_some(), "the field closed");
    app.open_from(&dir.display().to_string());
    assert!(app.open_as.is_none());
    let bounds = app.board.outline[0].aabb();
    assert_eq!(
        (bounds.width(), bounds.height()),
        (pt("20", "10").x, pt("20", "10").y)
    );
    assert_eq!(app.path.as_deref(), Some(dir.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// ★ "Selection" holds only what is selected. Things about the whole board
/// (outline, zones) are under "Overview".
///
/// When the whole-board fields followed below the card of the selected thing,
/// they too looked like settings of the selected thing.
#[test]
fn the_selection_tab_shows_only_the_selection() {
    let (mut window, mut app) = opened(1280.0, 800.0);
    press(&mut window, &mut app, "Selection");
    assert!(window.find("Nothing selected").is_some());
    for text in ["Make it this rectangle", "Refill zones"] {
        assert!(window.find(text).is_none(), "\"Selection\" has \"{text}\"");
    }
    press(&mut window, &mut app, "Overview");
    for text in [
        "Outline",
        "Board contents",
        "Make it this rectangle",
        "Refill zones",
    ] {
        assert!(window.find(text).is_some(), "\"Overview\" lacks \"{text}\"");
    }
}

/// ★ The number of layers is changed in "Overview", and the layer list follows:
/// a six-layer board lists six layers, and the last one is the back.
#[test]
fn the_number_of_layers_is_changed_in_the_overview() {
    let (mut window, mut app) = opened(1280.0, 1400.0);
    press(&mut window, &mut app, "Overview");
    assert!(window.find("Number of layers").is_some());
    let shows = |window: &Window, name: &str| window.texts().iter().any(|text| text.contains(name));
    assert!(shows(&window, "L4") && !shows(&window, "L5"));

    // The number field is dragged or typed; here the value it would hold is set
    app.layers_typed = Some(6);
    window.settle(&mut app);
    press(&mut window, &mut app, "Change the number of layers");
    assert_eq!(app.board.stackup.copper_count(), 6, "{}", app.status);
    window.settle(&mut app);
    assert!(shows(&window, "L6"), "the list does not show L6");
    assert!(app.status.contains('6'), "{}", app.status);

    app.undo_told();
    assert_eq!(app.board.stackup.copper_count(), 4);
}

/// ★ The three lists in the "Components" tab are separate groups. The filter at
/// the top does not shrink the list at the bottom.
#[test]
fn filtering_footprints_does_not_filter_placed_parts() {
    let (mut window, mut app) = opened(1280.0, 1400.0);
    let reference = app
        .board
        .components
        .values()
        .next()
        .expect("a placed component")
        .reference
        .clone();
    press(&mut window, &mut app, "Components");
    for text in [
        "Build from the library",
        "Footprints on this board",
        "Placed components",
    ] {
        assert!(
            window.find(text).is_some(),
            "the heading \"{text}\" is missing"
        );
    }
    assert!(
        window.find(&reference).is_some(),
        "{reference} is not in the list"
    );
    app.part_filter = "no such name".to_owned();
    window.settle(&mut app);
    assert!(
        window.find("None yet").is_none(),
        "filtering the footprints also removed the placed components"
    );
    app.placed_filter = "no such name".to_owned();
    window.settle(&mut app);
    // The designators are drawn on the board too, so "None yet" is how we see
    // that the list became empty
    assert!(
        window.find("None yet").is_some(),
        "the placed-component filter has no effect"
    );
}

#[test]
fn ui_walk_21_tabs() {
    let (mut w, mut app) = opened(960., 600.);
    // Compare line boxes: the "y" in Layout descends below the other labels.
    let line_center = |label: &str| {
        w.shapes
            .iter()
            .find_map(|item| {
                if let egui::Shape::Text(text) = &item.shape
                    && text.galley.text() == label
                {
                    Some(text.pos.y + text.galley.rect.center().y)
                } else {
                    None
                }
            })
            .expect("page bar label")
    };
    let hints = line_center("Show hints");
    for tab in ["Schematic", "Layout", "3D"] {
        assert!((line_center(tab) - hints).abs() <= 0.5, "{tab}");
    }
    let rules = w.find("Rules").unwrap();
    let checks = w.find("Checks").unwrap();
    w.key(&mut app, egui::Key::Num4, egui::Modifiers::NONE);
    w.settle(&mut app);
    assert!(w.find("L4").is_some());
    capture(&w, "21-tabs");
    for name in [
        "Auto",
        "Nets",
        "Rules",
        "Checks",
        "Overview",
        "Components",
        "Selection",
    ] {
        press(&mut w, &mut app, name);
        if name == "Auto" {
            capture(&w, "21-auto");
        }
        // egui expands the highlighted label by a couple of pixels.
        assert!(w.find("Rules").unwrap().distance(rules) < 3.);
        assert!(w.find("Checks").unwrap().distance(checks) < 3.);
        assert_eq!(app.tab.label(), name);
    }
}

fn capture(window: &Window, name: &str) {
    if std::env::var_os("COPPERWEFT_SHOTS").is_some() {
        window.save(name);
    }
}
#[test]
fn ui_walk_18_warnings() {
    let (mut w, mut app) = opened(1280., 800.);
    let at = crate::tests::pt("1", "2");
    app.drc.warnings.push(copperweft_drc::Violation {
        constraint: "clearance",
        source: "demo".into(),
        message: "U1 near R1".into(),
        severity: copperweft_rules::Severity::Warning,
        location: at,
        layer: Some(copperweft_model::CopperLayer(1)),
        items: vec![],
    });
    w.settle(&mut app);
    press(&mut w, &mut app, "Warnings 1");
    enter_field(&mut w, &mut app, "Filter by rule, layer or item", "l2");
    capture(&w, "18-warnings");
    press(&mut w, &mut app, "Locate");
    assert_eq!(app.focus_mark, Some(at));
    assert_eq!(app.editor.active_layer().0, 1);
    app.drc.on = false;
    w.settle(&mut app);
    assert!(app.drc.warnings.is_empty());
}

#[test]
fn ui_walk_01_preflight() {
    let (mut w, mut app) = opened(1280., 800.);
    let t = copperweft_model::Track::segment(
        pt("1", "2"),
        pt("2", "2"),
        copperweft_units::Nm::new(1_000),
        copperweft_model::CopperLayer::TOP,
    );
    app.board.add_track(t);
    press(&mut w, &mut app, "Checks");
    capture(&w, "01-checks");
    press(&mut w, &mut app, "Production checks");
    for _ in 0..100 {
        if matches!(
            app.review_panel,
            Some(crate::review_panel::Panel::Report(_))
        ) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.settle(&mut app);
    }
    w.settle(&mut app);
    capture(&w, "01-report");
    assert!(app.review_panel.is_some());
    press(&mut w, &mut app, "Locate");
    capture(&w, "01-focus");
    assert!(app.review_panel.is_none());
    assert_eq!(app.focus_mark, Some(app.camera.center()));
}

#[test]
fn ui_walk_20_start() {
    let mut app = App::open(None, false);
    let mut w = Window::new(960., 600.);
    w.settle(&mut app);
    capture(&w, "20-start");
    press(&mut w, &mut app, "Start a schematic");
    assert!(app.workflow.page.is_schematic());
    press(&mut w, &mut app, "Layout");
    press(&mut w, &mut app, "Add a component");
    assert!(w.find("Build from the library").is_some());
    let rect = app.canvas_rect;
    press(&mut w, &mut app, "Draw board outline");
    assert_eq!(app.editor.tool(), copperweft_view::Tool::Outline);
    assert!(w.find("Draw board outline").is_none());
    assert_eq!(rect, app.canvas_rect);
    capture(&w, "20-outline");
}

#[test]
fn ui_walk_02_pads() {
    let (mut w, mut app) = opened(1280., 850.);
    let pos = app.screen_of(pt("-4.75", "3"));
    w.click(&mut app, pos);
    w.settle(&mut app);
    press(&mut w, &mut app, "Selection");
    capture(&w, "02-selection");
    press(&mut w, &mut app, "Pad openings");
    press(&mut w, &mut app, "Paste opening");
    let input = w.find("± mm").unwrap();
    w.click(&mut app, input);
    w.type_text(&mut app, "-0.025");
    w.settle(&mut app);
    capture(&w, "02-pads");
    let fp = app.selected_part().unwrap().footprint;
    let original = app.board.footprints.get(fp).unwrap().clone();
    press(&mut w, &mut app, "Apply openings");
    assert!(crate::sheet_edit::matches_library(
        app.board.footprints.get(fp).unwrap(),
        &original
    ));
    assert!(app.board.footprints.get(fp).unwrap().pads[0].no_paste);
    assert_eq!(
        app.board.footprints.get(fp).unwrap().pads[0].mask_expansion,
        Some(copperweft_units::Nm::new(-25000))
    );
    app.undo_told();
    assert!(!app.board.footprints.get(fp).unwrap().pads[0].no_paste);
}

#[test]
fn ui_walk_24_via_units() {
    let (mut w, mut app) = opened(1280., 800.);
    app.apply_density(copperweft_rules::JlcDensity::Hdi)
        .unwrap();
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Via spans");
    capture(&w, "24-units");
    for (label, old, new) in [
        ("Microvia drill", "100", "1,000"),
        ("Microvia drill", "100", "87,5"),
        ("Microvia depth/drill", "1", "0.85"),
        ("Other depth/drill", "16", "12.5"),
    ] {
        let at = w
            .find_beside(label, old)
            .unwrap_or_else(|| panic!("{:?}", w.texts()));
        w.click(&mut app, at);
        w.key(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
        w.type_text(&mut app, new);
        w.key(&mut app, egui::Key::Enter, egui::Modifiers::default());
        w.settle(&mut app);
    }
    capture(&w, "24-edited");
    press(&mut w, &mut app, "Apply via rules");
    assert_eq!(app.rules.fab.microvia_drill.unwrap().as_nm(), 87500);
    assert_eq!(app.rules.fab.microvia_aspect_milli, Some(850));
    assert_eq!(app.rules.fab.partial_aspect_milli, Some(12500));
}

#[test]
fn ui_walk_03_vias() {
    let (mut w, mut app) = opened(1120., 740.);
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Via spans");
    press(&mut w, &mut app, "L1–L2");
    capture(&w, "03-vias");
    press(&mut w, &mut app, "Apply via rules");
    assert_eq!(app.rules.fab.auto_via_spans, vec![[1, 2]]);
    assert!(app.rules.fab.approved_via_spans.is_empty());
    press(&mut w, &mut app, "Via spans");
    press(&mut w, &mut app, "L1–L2");
    press(&mut w, &mut app, "Cancel");
    assert_eq!(app.rules.fab.auto_via_spans, vec![[1, 2]]);
    let at = pt("2", "2");
    let mut v = copperweft_model::Via::through(
        at,
        copperweft_units::Nm::new(600000),
        copperweft_units::Nm::new(300000),
        &app.board.stackup,
    );
    v.to = copperweft_model::CopperLayer(1);
    app.board.vias.insert(v);
    press(&mut w, &mut app, "Via spans");
    capture(&w, "03-issue");
    press(&mut w, &mut app, "Locate");
    assert_eq!(app.focus_mark, Some(at));
}

fn enter_field(w: &mut Window, app: &mut App, label: &str, value: &str) {
    let input = w.find(label).unwrap_or_else(|| panic!("no field {label}"));
    w.click(app, input);
    w.key(app, egui::Key::A, egui::Modifiers::COMMAND);
    w.type_text(app, value);
    w.settle(app);
}
#[test]
fn ui_walk_04_signals() {
    let (mut w, mut app) = opened(1280., 850.);
    for name in ["DATA_P", "DATA_N", "GND"] {
        app.board.netlist.add(copperweft_model::Net::new(name));
    }
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Matched signals");
    for name in ["DATA_P", "DATA_N"] {
        press(&mut w, &mut app, name);
    }
    enter_field(&mut w, &mut app, "Δ mm", "0.125");
    press(&mut w, &mut app, "Require ground return");
    enter_field(&mut w, &mut app, "r mm", "0.9");
    capture(&w, "04-signals");
    press(&mut w, &mut app, "Save group");
    assert_eq!(app.rules.signal_groups.len(), 1);
    press(&mut w, &mut app, "Matched signals");
    app.rules.signal_groups[0].reference_ground = Some("GND".into());
    press(&mut w, &mut app, "New group");
    press(&mut w, &mut app, "#1 DATA_P, DATA_N");
    press(&mut w, &mut app, "Require ground return");

    enter_field(&mut w, &mut app, "0.125", "0.175");
    press(&mut w, &mut app, "Save group");
    assert_eq!(
        app.rules.signal_groups[0].reference_ground.as_deref(),
        Some("GND")
    );
    assert_eq!(
        app.rules.signal_groups[0].max_spread,
        copperweft_units::Nm::new(175000)
    );
}

#[test]
fn ui_walk_23_lock_banner() {
    let mut app = App::open(Some(super::example::with_board("hint-banner")), false);
    let mut w = Window::new(1280., 800.);
    w.settle(&mut app);
    app.ai.command_override = Some(super::example::fake_ai("exec sleep 60"));
    app.ai.instruction = "Tidy the schematic".into();
    app.ai_start();
    for (page, shot) in [
        ("Schematic", "23-lock-sheet"),
        ("Layout", "23-lock-layout"),
        ("3D", "23-lock-3d"),
    ] {
        press(&mut w, &mut app, page);
        assert!(app.locked());
        capture(&w, shot);
    }
    app.ai_stop();
    app.ai_wait();
}

#[test]
fn ui_walk_23_hints() {
    let (mut w, mut app) = opened(960., 600.);
    let hint = app.next_step();
    // Over the bottom of the canvas, as on the other pages, and clear of a board that was fitted
    app.fit();
    w.settle(&mut app);
    let shown = w.find(&hint).unwrap();
    assert!(shown.y > app.canvas_rect.center().y && shown.y < app.canvas_rect.bottom());
    let board = app.board.outline[0].aabb();
    let bottom = app
        .screen_of(board.min())
        .y
        .max(app.screen_of(board.max()).y);
    assert!(bottom < shown.y - 12., "the hint covers the board");
    let rect = app.canvas_rect;
    for key in [egui::Key::O, egui::Key::R, egui::Key::S] {
        w.key(&mut app, key, egui::Modifiers::NONE);
        w.settle(&mut app);
        assert_eq!(app.canvas_rect, rect);
    }
    capture(&w, "23-hints");
    press(&mut w, &mut app, "Show hints");
    assert_eq!(app.canvas_rect, rect);
    assert!(w.find(&hint).is_none());
    w.key(&mut app, egui::Key::F, egui::Modifiers::NONE);
    w.settle(&mut app);
    capture(&w, "23-hidden");
    press(&mut w, &mut app, "Show hints");
    assert!(w.find(&hint).is_some());
}

#[test]
fn ui_walk_05_rails() {
    let (mut w, mut app) = opened(1280., 850.);
    let mut rail = copperweft_model::Net::new("VCORE");
    rail.role = copperweft_model::NetRole::Power;
    let id = app.board.netlist.add(rail);
    app.rules.loads.insert(
        "VCORE".into(),
        serde_json::from_value(serde_json::json!({"milliamps":2000,"rise_c":10})).unwrap(),
    );
    let at = pt("1", "2");
    app.board.add_track(
        copperweft_model::Track::segment(
            at,
            pt("2", "2"),
            copperweft_units::Nm::new(100000),
            copperweft_model::CopperLayer::TOP,
        )
        .with_net(id),
    );
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Power rails");
    capture(&w, "05-power");
    assert!(w.find("2000").is_some());
    press(&mut w, &mut app, "Locate × 1");
    assert!(w.click_text(&mut app, "track#"));
    w.settle(&mut app);
    assert_eq!(app.focus_mark, Some(at));
    capture(&w, "05-location");
}

#[test]
fn ui_walk_06_tables() {
    let (mut w, mut app) = opened(1280., 850.);
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Edit pin tables");
    let json = r#"{"reference":"R1","mpn":"EXAMPLE","source":"example.pdf","page":"10","pins":[{"pad":"1","function":"","connection":"net: VCC "}]}"#;
    enter_field(&mut w, &mut app, "JSON · PinTable / [PinTable]", json);
    press(&mut w, &mut app, "Import JSON");
    w.click(&mut app, egui::pos2(35., 35.));
    w.settle(&mut app);
    assert!(app.review_panel.is_some());
    press(&mut w, &mut app, "Add pin row");
    enter_field(&mut w, &mut app, "net:…", "unconnected");
    capture(&w, "06-import");
    press(&mut w, &mut app, "Save tables");
    assert!(app.rules.pin_tables.is_empty());
    press(&mut w, &mut app, "Cancel");
    press(&mut w, &mut app, "Edit pin tables");
    enter_field(&mut w, &mut app, "JSON · PinTable / [PinTable]", json);
    press(&mut w, &mut app, "Import JSON");
    enter_field(&mut w, &mut app, "example.pdf", "sheet.pdf");
    press(&mut w, &mut app, "Save tables");
    assert_eq!(app.rules.pin_tables[0].pins[0].connection, "net:VCC");
    assert_eq!(app.rules.pin_tables[0].source, "sheet.pdf");
    assert!(!app.pin_issues().is_empty());
}

#[test]
fn ui_walk_22_work_left() {
    let mut app = App::open(Some(super::example::with_board("remaining")), false);
    app.go_to_page(crate::design::Page::Layout);
    let mut w = Window::new(1280., 800.);
    w.settle(&mut app);
    press(&mut w, &mut app, "Auto");
    capture(&w, "22-work");
    assert!(!app.drc.rats.is_empty());
    let (mut w, mut app) = opened(1280., 800.);
    press(&mut w, &mut app, "Auto");
    assert_eq!(app.work_left().to_route, Some(0));
    assert_eq!(app.work_left().to_place, 0);
    capture(&w, "22-done");
    let previous = app.status.clone();
    for label in ["Place the rest", "Route the rest"] {
        press(&mut w, &mut app, label);
        assert!(app.proposal.is_none());
        assert_eq!(previous, app.status);
    }
    app.drc.on = false;
    w.settle(&mut app);
    assert_eq!(app.work_left().to_route, None);
    capture(&w, "22-off");
    app.drc.on = true;
    app.drc.background = true;
    let (tx, rx) = std::sync::mpsc::channel();
    drop(tx);
    app.drc.job = Some((app.editor.edits(), rx));
    w.settle(&mut app);
    assert_eq!(app.work_left().to_route, None);
    assert!(app.drc.job.is_none() && app.drc.failed.is_some());
    capture(&w, "22-failed");
    app.drc.background = false;
    app.board.outline.clear();
    app.invalidate_drc();
    w.settle(&mut app);
    assert!(w.find("Draw the board outline first").is_some());
    capture(&w, "22-outline");
}

#[test]
fn ui_walk_07_fit() {
    let (mut w, mut app) = opened(1280., 850.);
    for (_, c) in app.board.components.iter_mut() {
        if c.reference == "R1" || c.reference == "R2" {
            c.side = copperweft_model::Side::Bottom;
            c.at = pt(if c.reference == "R1" { "-2" } else { "-0.7" }, "1");
        }
    }
    press(&mut w, &mut app, "Checks");
    press(&mut w, &mut app, "Check 3D fit");
    for _ in 0..100 {
        if w.find("3D · R1").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.settle(&mut app);
    }
    assert!(w.find("Enclosures checked · 0").is_some());
    capture(&w, "07-fit");
    let p = w.find("3D · R1").unwrap();
    w.click(&mut app, p);
    w.settle(&mut app);
    assert_eq!(app.view3d.highlighted.len(), 2);
    capture(&w, "07-highlight");
    press(&mut w, &mut app, "Clear highlight");
    assert!(app.view3d.highlighted.is_empty());
}

#[test]
fn ui_walk_19_receipt() {
    let project = super::example::scratch("receipt");
    super::example::tool(&project, &["board", "outline", "30", "30"]);
    let mut app = App::open(Some(project.clone()), false);
    let dir = project.with_file_name("fabrication-".repeat(12));
    app.fab_chosen = Some(dir.clone());
    app.drc.on = false;
    let mut w = Window::new(960., 600.);
    w.settle(&mut app);
    press(&mut w, &mut app, "Fabrication files");
    assert!(dir.is_dir(), "{}", app.status);
    assert!(w.find("DRC warnings 0").is_some());
    press(&mut w, &mut app, "Copy folder path");
    capture(&w, "19-receipt");
    press(&mut w, &mut app, "Close report");
    assert!(app.review_panel.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ui_walk_08_preview() {
    let (mut w, mut app) = opened(1280., 850.);
    let root = std::env::temp_dir().join(format!(
        "cw-preview-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let dir = root.join("preview");
    press(&mut w, &mut app, "Checks");
    press(&mut w, &mut app, "Fabrication preview");
    enter_field(
        &mut w,
        &mut app,
        "Absolute folder path",
        dir.to_str().unwrap(),
    );
    app.fab_chosen = Some(root.join("preview"));
    press(&mut w, &mut app, "Write preview");
    assert!(!dir.exists());
    assert!(w.find("Overlaps the production folder").is_some());
    capture(&w, "08-rejected");
    app.fab_chosen = None;
    press(&mut w, &mut app, "Write preview");
    capture(&w, "08-preview");
    assert!(dir.join("PREVIEW-DO-NOT-MANUFACTURE.txt").is_file());
    press(&mut w, &mut app, "Close report");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn ui_walk_09_limits() {
    let (mut w, mut app) = opened(1280., 850.);
    press(&mut w, &mut app, "Checks");
    press(&mut w, &mut app, "Mechanical limits");
    press(&mut w, &mut app, "Add keepout");
    enter_field(&mut w, &mut app, "Space name", "USB");
    enter_field(&mut w, &mut app, "Exempt part (optional)", "J1");
    for (field, value) in [
        ("X min", "-8"),
        ("Y min", "-7"),
        ("Z min", "-2"),
        ("X max", "8"),
        ("Y max", "7"),
        ("Z max", "5"),
    ] {
        enter_field(&mut w, &mut app, field, value);
    }
    capture(&w, "09-keepout");
    press(&mut w, &mut app, "Save limits");
    assert_eq!(app.rules.volumes.len(), 1);
    press(&mut w, &mut app, "Mechanical limits");
    press(&mut w, &mut app, "Enclosure");
    press(&mut w, &mut app, "Save limits");
    assert!(app.review_panel.is_some());
    capture(&w, "09-invalid");
    for (field, value) in [
        ("X min", "-5"),
        ("Y min", "-5"),
        ("Z min", "-3"),
        ("X max", "5"),
        ("Y max", "5"),
        ("Z max", "9"),
    ] {
        enter_field(&mut w, &mut app, field, value);
    }
    capture(&w, "09-enclosure");
    press(&mut w, &mut app, "Save limits");
    assert_eq!(app.rules.volumes.len(), 2);
    let dir = std::env::temp_dir().join(format!(
        "cw-volume-{}-{}.cwft",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    app.save_to(&dir.display().to_string());
    let reopened = App::open(Some(dir.clone()), false);
    let rules = reopened.rules;
    assert_eq!(rules.volumes, app.rules.volumes);
    std::fs::remove_dir_all(dir).unwrap();
    let result = app
        .mechanical(app.volume_spec(&rules.volumes).unwrap())
        .unwrap();
    assert!(
        result["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["keepout"] == "USB" && v["part"] == "R1")
    );
    press(&mut w, &mut app, "Check 3D fit");
    for _ in 0..100 {
        if w.find("Keepouts checked · 1").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.settle(&mut app);
    }
    assert!(w.find("Keepouts checked · 1").is_some());
    assert!(w.find("Outside enclosure").is_some());
    capture(&w, "09-candidates");
    press(&mut w, &mut app, "Close report");
    for (_, c) in app.board.components.iter_mut() {
        if c.reference == "J1" {
            c.dnp = true;
        }
    }
    assert!(app.volume_spec(&app.rules.volumes).is_err());
    let result = app.mechanical(app.project_limits().unwrap()).unwrap();
    assert_eq!(result["inactive_exemptions"][0], "USB · J1");
    assert_eq!(result["keepouts_checked"], 1);
    assert!(
        result["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["part"] == "R1")
    );
    press(&mut w, &mut app, "Check 3D fit");
    for _ in 0..100 {
        if w.find("Inactive exemption").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.settle(&mut app);
    }
    assert!(w.find("Inactive exemption").is_some());
    capture(&w, "09-warning");
}

#[test]
fn ui_walk_10_density() {
    use copperweft_rules::JlcDensity;
    let (mut w, mut app) = opened(1280., 850.);
    let class = app.rules.track_width;
    app.rules.fab.approved_via_spans.push([1, 2]);
    press(&mut w, &mut app, "Rules");
    for (label, d) in [
        ("High density", JlcDensity::Dense),
        ("HDI", JlcDensity::Hdi),
        ("Standard density", JlcDensity::Standard),
        ("Economy (4+ layers)", JlcDensity::Economy),
        ("Conservative", JlcDensity::Conservative),
    ] {
        press(&mut w, &mut app, "Manufacturing");
        press(&mut w, &mut app, label);
        capture(&w, &format!("10-{}", d.key()));
        press(&mut w, &mut app, "Apply limits");
        assert_eq!(app.rules.fab, d.profile());
        assert_eq!(app.rules.track_width, class);
        assert!(app.rules.fab.approved_via_spans.is_empty());
    }
    app.apply_density(JlcDensity::Hdi).unwrap();
    app.rules.fab.min_track_width = copperweft_units::Nm::new(100000);
    app.rules.name_fab();
    assert!(app.rules.fab.name.ends_with('+'));
    app.rules.fab.min_track_width = JlcDensity::Hdi.profile().min_track_width;
    app.rules.name_fab();
    assert_eq!(app.rules.fab, JlcDensity::Hdi.profile());
    app.set_layer_count_told(2);
    w.settle(&mut app);
    press(&mut w, &mut app, "Manufacturing");
    press(&mut w, &mut app, "HDI");
    assert!(app.rules.fab.jlc_density.is_none());
    capture(&w, "10-disabled");
    press(&mut w, &mut app, "Apply limits");
    assert!(app.review_panel.is_some());
    press(&mut w, &mut app, "Cancel");
}

#[test]
fn ui_walk_11_process() {
    let (mut w, mut app) = opened(1280., 850.);
    app.apply_density(copperweft_rules::JlcDensity::Hdi)
        .unwrap();
    let mut via = copperweft_model::Via::through(
        pt("0", "1"),
        copperweft_units::Nm::new(300000),
        copperweft_units::Nm::new(100000),
        &app.board.stackup,
    );
    via.to = copperweft_model::CopperLayer(1);
    app.board.vias.insert(via);
    app.rules.fab.approved_via_spans.push([1, 2]);
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Via spans");
    capture(&w, "11-dielectric");
    assert!(w.find("laser_dielectric").is_some());
    press(&mut w, &mut app, "Locate");
    assert!(app.focus_mark.is_some());
}

#[test]
fn ui_walk_12_assembly() {
    let (mut w, mut app) = opened(1280., 850.);
    app.apply_density(copperweft_rules::JlcDensity::Dense)
        .unwrap();
    w.settle(&mut app);
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "JLCPCB assembly");
    enter_field(&mut w, &mut app, "C…", "C0402");
    press(&mut w, &mut app, "Save part numbers");
    assert!(app.rules.lcsc.is_empty());
    app.rules.lcsc.push(copperweft_rules::LcscPart {
        manufacturer: String::new(),
        value: String::new(),
        mpn: "OLD".into(),
        package: String::new(),
        code: "C0123".into(),
    });
    enter_field(&mut w, &mut app, "C0402", "C123456");
    press(&mut w, &mut app, "Save part numbers");
    assert_eq!(app.rules.lcsc.len(), 1);
    press(&mut w, &mut app, "JLCPCB assembly");
    capture(&w, "12-assembly");
    press(&mut w, &mut app, "Cancel");
    let dir = std::env::temp_dir().join(format!(
        "cw-lcsc-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    app.write_fab_files(&dir, crate::board_tools::FabMode::Preview)
        .unwrap();
    assert!(
        std::fs::read_to_string(dir.join("JLCPCB-BOM.csv"))
            .unwrap()
            .contains(",C123456")
    );
    assert!(
        std::fs::read_to_string(dir.join("JLCPCB-CPL.csv"))
            .unwrap()
            .contains("Mid X,Mid Y")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ui_walk_13_legend() {
    let (mut w, mut app) = opened(1280., 850.);
    app.apply_density(copperweft_rules::JlcDensity::Dense)
        .unwrap();
    w.settle(&mut app);
    press(&mut w, &mut app, "3D");
    w.settle(&mut app);
    capture(&w, "13-legend");
    app.rules.fab.jlc_density = None;
    w.settle(&mut app);
    capture(&w, "13-off");
}

#[test]
fn ui_walk_13_warning() {
    let (mut w, mut app) = opened(1280., 850.);
    app.apply_density(copperweft_rules::JlcDensity::Dense)
        .unwrap();
    let fp = app.board.components.iter().next().unwrap().1.footprint;
    app.board
        .footprints
        .get_mut(fp)
        .unwrap()
        .silkscreen
        .push(copperweft_geom::Contour::from_aabb(
            copperweft_geom::Aabb::from_corners(
                crate::tests::pt("400", "400"),
                crate::tests::pt("401", "401"),
            ),
        ));
    let dir = std::env::temp_dir().join(format!(
        "cw-legend-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    press(&mut w, &mut app, "Checks");
    press(&mut w, &mut app, "Fabrication preview");
    enter_field(
        &mut w,
        &mut app,
        "Absolute folder path",
        dir.to_str().unwrap(),
    );
    press(&mut w, &mut app, "Write preview");
    capture(&w, "13-warning");
    assert!(dir.join("JLCPCB-legend.txt").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ui_walk_14_manufacturing() {
    let (mut w, mut app) = opened(1280., 850.);
    let initial = app.rules.fab.clone();
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Manufacturing");
    press(&mut w, &mut app, "High density");
    capture(&w, "14-limits");
    press(&mut w, &mut app, "Layer stack");
    capture(&w, "14-stack");
    press(&mut w, &mut app, "Automatic via spans");
    press(&mut w, &mut app, "Blind L1–L2");
    press(&mut w, &mut app, "Buried L2–L3");
    capture(&w, "14-vias");
    press(&mut w, &mut app, "Cancel");
    assert_eq!(app.rules.fab, initial);
    press(&mut w, &mut app, "Manufacturing");
    press(&mut w, &mut app, "High density");
    press(&mut w, &mut app, "Automatic via spans");
    press(&mut w, &mut app, "Blind L1–L2");
    press(&mut w, &mut app, "Apply limits");
    assert_eq!(app.rules.fab.auto_via_spans, vec![[1, 2]]);
    assert!(app.rules.fab.approved_via_spans.is_empty());
}

#[test]
fn ui_walk_15_automation() {
    let (mut w, mut app) = opened(1280., 850.);
    let mut text = String::new();
    app.append_fab_brief(&mut text);
    assert!(text.is_empty());
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Manufacturing");
    press(&mut w, &mut app, "High density");
    press(&mut w, &mut app, "Automation");
    for name in [
        "Set routing defaults on apply",
        "Respect pad margins in automatic placement",
        "Include manufacturing rules in AI requests",
    ] {
        press(&mut w, &mut app, name);
    }
    capture(&w, "15-auto");
    press(&mut w, &mut app, "Apply limits");
    let r = &app.rules;
    assert_eq!(r.track_width, r.fab.min_track_width);
    assert_eq!(r.clearance, r.fab.min_clearance);
    assert_eq!(r.via_diameter, r.via_drill + r.fab.min_annular_ring * 2);
    assert_eq!(r.placement_margin(), Some(r.fab.min_edge_clearance));
    let restored = crate::Rules::from_stored(&r.stored());
    assert!(restored.place_to_fab && restored.ai_use_fab);
    app.append_fab_brief(&mut text);
    assert!(text.contains("dense") && text.contains("[NEEDS_INPUT]"));
}

#[test]
fn ui_walk_16_presets() {
    let dir = std::env::temp_dir().join(format!(
        "cw-presets-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let open = |w: &mut Window, app: &mut App| {
        press(w, app, "Rules");
        press(w, app, "Manufacturing");
        let Some(crate::review_panel::Panel::Density(form)) = app.review_panel.as_mut() else {
            panic!()
        };
        form.library = crate::density::presets::Library::new(Some(dir.clone()));
    };
    let (mut w, mut app) = opened(1280., 850.);
    app.apply_density(copperweft_rules::JlcDensity::Dense)
        .unwrap();
    app.rules.fab.approved_via_spans.push([1, 2]);
    open(&mut w, &mut app);
    press(&mut w, &mut app, "My presets");
    enter_field(&mut w, &mut app, "Preset name", "Lab 4L");
    press(&mut w, &mut app, "Save preset");
    capture(&w, "16-save");
    let file = dir.join("Lab 4L.json");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("approved_via_spans"));
    enter_field(&mut w, &mut app, "Preset name", "Lab 4L");
    press(&mut w, &mut app, "Save preset");
    assert!(w.find("Use a new name without path separators.").is_some());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    press(&mut w, &mut app, "Cancel");
    let (mut w, mut app) = opened(1280., 850.);
    open(&mut w, &mut app);
    press(&mut w, &mut app, "My presets");
    press(&mut w, &mut app, "Load into dialog");
    capture(&w, "16-load");
    assert!(app.rules.fab.jlc_density.is_none());
    press(&mut w, &mut app, "Apply limits");
    assert_eq!(app.rules.fab, copperweft_rules::JlcDensity::Dense.profile());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ui_walk_47_mouser() {
    let (mut w, mut app) = opened(960., 600.);
    for (i, c) in app.board.components.values_mut().enumerate() {
        c.dnp = i > 1;
        c.sourcing = Some(copperweft_model::Sourcing {
            manufacturer: Some("Maker".into()),
            mpn: Some(if i == 1 { "XYZ456" } else { "ABC123" }.into()),
            ..Default::default()
        });
    }
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Mouser / DigiKey estimate");
    capture(&w, "47-start");
    let Some(crate::review_panel::Panel::Mouser(form)) = &mut app.review_panel else {
        panic!()
    };
    form.simulate();
    w.settle(&mut app);
    capture(&w, "47-prices");
    assert!(w.find("In stock  2").is_some());
    assert!(w.find("Short by 4").is_some());
    assert!(w.find("6 / 10").is_some());
    assert!(w.find("Unverified").is_some());
    assert!(w.find("Subtotal  USD 12.5").is_some());
    let Some(crate::review_panel::Panel::Mouser(form)) = &mut app.review_panel else {
        panic!()
    };
    form.simulate();
    w.settle(&mut app);
    w.click(&mut app, egui::pos2(12., 12.));
    w.settle(&mut app);
    w.key(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    w.settle(&mut app);
    capture(&w, "47-total");
    assert!(w.find("Out of stock  0").is_some());
    let Some(crate::review_panel::Panel::Mouser(form)) = &mut app.review_panel else {
        panic!()
    };
    form.compare_fixture();
    w.settle(&mut app);
    capture(&w, "49-both");
    assert!(w.find("Subtotal  JPY 39").is_some());

    assert!(w.find("Parts total  USD 25").is_some());
    press(&mut w, &mut app, "Close report");
}
#[test]
fn ui_walk_48_settings() {
    let (mut w, mut app) = opened(960., 600.);
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Mouser / DigiKey estimate");
    press(&mut w, &mut app, "Mouser API settings");
    enter_field(&mut w, &mut app, "Mouser Search API key", "test-token");
    capture(&w, "48-settings");
    for (action, notice) in [
        ("Save API key", "API key saved"),
        ("Delete", "API key deleted"),
    ] {
        if action == "Delete" {
            press(&mut w, &mut app, "Delete saved key");
            press(&mut w, &mut app, "Cancel");
            press(&mut w, &mut app, "Delete saved key");
            capture(&w, "48-confirm");
        }
        press(&mut w, &mut app, action);
        for _ in 0..50 {
            if w.find(notice).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            w.settle(&mut app);
        }
        assert!(w.find(notice).is_some());
    }
    press(&mut w, &mut app, "Back to estimate");
    press(&mut w, &mut app, "Mouser API settings");
    press(&mut w, &mut app, "Close report");
    assert!(app.review_panel.is_none());
}

#[test]
fn ui_walk_49_digikey() {
    let (mut w, mut app) = opened(960., 600.);
    press(&mut w, &mut app, "Rules");
    press(&mut w, &mut app, "Mouser / DigiKey estimate");
    press(&mut w, &mut app, "DigiKey API settings");
    enter_field(&mut w, &mut app, "Client ID", "test-client");
    enter_field(&mut w, &mut app, "Client Secret", "example-secret");
    enter_field(&mut w, &mut app, "Account ID", "123456");
    capture(&w, "49-settings");
    press(&mut w, &mut app, "Save API key");
    for _ in 0..50 {
        if w.find("API key saved").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        w.settle(&mut app);
    }
    assert!(w.find("API key saved").is_some());
    press(&mut w, &mut app, "Back to estimate");
    press(&mut w, &mut app, "DigiKey");
    capture(&w, "49-check");
    press(&mut w, &mut app, "Close report");
}

struct ShotLanguage(copperweft_i18n::Lang);
impl ShotLanguage {
    fn new() -> Self {
        let old = Self(copperweft_i18n::language());
        if std::env::var_os("FDTD_JA").is_some() {
            copperweft_i18n::set_language(copperweft_i18n::Lang::Ja);
        }
        old
    }
}
impl Drop for ShotLanguage {
    fn drop(&mut self) {
        copperweft_i18n::set_language(self.0);
    }
}
#[test]
#[ignore = "full antenna simulation and screenshots"]
fn ui_walk_51_fdtd() {
    let mut app = App::open(Some(super::example::with_board("fdtd-gui")), false);
    use copperweft_i18n::tr;
    let _language = ShotLanguage::new();
    let mut w = Window::new(1340., 880.);
    w.settle(&mut app);
    press(&mut w, &mut app, "3D");
    press(&mut w, &mut app, tr!("Antenna · FDTD"));
    press(
        &mut w,
        &mut app,
        tr!("Large grids (up to 400 MB, several minutes)"),
    );
    press(&mut w, &mut app, "0.25 mm");
    assert!(
        w.find(tr!(
            "Air gap reduced to fit budget. Check low frequencies separately."
        ))
        .is_some()
    );
    capture(&w, "53-limit");
    press(&mut w, &mut app, "1 mm");
    press(
        &mut w,
        &mut app,
        tr!("Large grids (up to 400 MB, several minutes)"),
    );
    capture(&w, "51-start");
    press(&mut w, &mut app, tr!("Pick feed"));
    w.click(&mut app, egui::pos2(525., 425.));
    press(&mut w, &mut app, tr!("Auto"));
    press(&mut w, &mut app, tr!("Run FDTD"));
    for _ in 0..1200 {
        if w.find(tr!("Electric field")).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
        w.settle(&mut app);
    }
    app.view3d.highlight(vec!["U1".to_owned()]);
    w.settle(&mut app);
    press(&mut w, &mut app, tr!("Clear highlight"));
    assert!(w.find(tr!("Electric field")).is_some());
    app.extra_edits += 1;
    w.settle(&mut app);
    assert!(app.reload());
    w.settle(&mut app);
    assert!(w.find(tr!("Electric field")).is_some());
    press(&mut w, &mut app, tr!("Antenna design"));
    assert!(w.find(tr!("Electric field")).is_none());
    press(&mut w, &mut app, tr!("Antenna · FDTD"));
    assert!(w.find(tr!("Electric field")).is_some());
    capture(&w, "51-e");
    press(&mut w, &mut app, tr!("Magnetic field"));
    capture(&w, "51-h");
    press(&mut w, &mut app, tr!("Play"));
    for _ in 0..8 {
        w.settle(&mut app);
    }
    capture(&w, "51-animate");
    press(&mut w, &mut app, tr!("Pause"));
    press(&mut w, &mut app, "9.60 mm");
    capture(&w, "51-slice");
    press(&mut w, &mut app, tr!("Edit simulation"));
}

#[test]
#[ignore = "high resolution controls and BLE sweep"]
fn ui_walk_52_ble() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("fdtd-ble")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1340., 880.);
    w.settle(&mut app);
    for key in [
        "3D",
        tr!("Antenna · FDTD"),
        "BLE   ·   2.2–2.7 GHz",
        tr!("Double decay time"),
        tr!("Large grids (up to 400 MB, several minutes)"),
        "0.25 mm",
    ] {
        press(&mut w, &mut app, key);
    }
    capture(&w, "52-large");
    press(&mut w, &mut app, tr!("Run FDTD"));
    press(&mut w, &mut app, tr!("Cancel"));
    for _ in 0..150 {
        if w.find("0.5 mm").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        w.settle(&mut app);
    }
    press(&mut w, &mut app, "0.5 mm");
    press(&mut w, &mut app, "×2");
    capture(&w, "52-time");
    press(&mut w, &mut app, tr!("Run FDTD"));
    for _ in 0..8000 {
        if w.find(tr!("Electric field")).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        w.settle(&mut app);
    }
    assert!(w.find(tr!("Electric field")).is_some());
    capture(&w, "52-ble");
}

#[test]
#[ignore = "interactive antenna screenshots"]
fn ui_walk_55_shapes() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("antenna-patterns")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1340., 920.);
    w.settle(&mut app);
    press(&mut w, &mut app, "3D");
    for (label, shot, points) in [
        (tr!("Inverted L"), "55-l", 2),
        (tr!("Folded monopole"), "55-fold", 4),
        (tr!("Branched monopole"), "58-branch", 2),
        (tr!("Meander"), "58-meander", 6),
    ] {
        press(&mut w, &mut app, tr!("Antenna design"));
        capture(&w, "55-start");
        press(&mut w, &mut app, label);
        capture(&w, shot);
        press(&mut w, &mut app, tr!("Apply antenna"));
        capture(&w, &format!("{shot}-board"));
        assert!(crate::antenna::part(&app.board, "short").is_none());
        assert_eq!(
            crate::antenna::part(&app.board, "radiating element")
                .unwrap()
                .points
                .len(),
            points
        );
        app.undo_told();
        w.settle(&mut app);
        assert!(crate::antenna::part(&app.board, "short").is_some());
        app.redo_told();
        w.settle(&mut app);
        assert!(crate::antenna::part(&app.board, "short").is_none());
        app.undo_told();
        w.settle(&mut app);
    }
}

#[test]
#[ignore = "FDTD length sweep and screenshots"]
fn ui_walk_56_tune() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("antenna-tune")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1450., 1330.);
    w.settle(&mut app);
    let before = app.editor.edits();
    for key in [
        "3D",
        tr!("Length tuning · FDTD"),
        tr!("Large grids (up to 400 MB, several minutes)"),
        "×4",
        tr!("Compare 5 lengths"),
        tr!("Layout"),
        "3D",
        tr!("Compare 5 lengths"),
        tr!("Cancel"),
        tr!("Compare 5 lengths"),
    ] {
        press(&mut w, &mut app, key);
    }
    capture(&w, "56-progress");
    for _ in 0..3000 {
        std::thread::sleep(std::time::Duration::from_millis(120));
        w.settle(&mut app);
        if w.find(tr!("Compare 5 lengths")).is_some() {
            break;
        }
    }
    press(&mut w, &mut app, tr!("Antenna design"));
    press(&mut w, &mut app, tr!("Length tuning · FDTD"));
    capture(&w, "56-results");
    assert_eq!(before, app.editor.edits());
    press(&mut w, &mut app, tr!("Use suggested length"));
    capture(&w, "56-selected");
    assert_eq!(before, app.editor.edits());
    press(&mut w, &mut app, tr!("Apply antenna"));
    assert!(app.editor.edits() > before);
    capture(&w, "56-applied");
}

#[test]
#[ignore = "antenna tool navigation and air gap controls"]
fn ui_walk_57_air() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("antenna-air")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1360., 1000.);
    w.settle(&mut app);
    for (label, shot) in [
        ("3D", "57-start"),
        (tr!("Antenna design"), "57-design"),
        (tr!("Length tuning · FDTD"), "57-tune"),
        (tr!("Auto air gap"), "57-manual"),
        (tr!("Antenna · FDTD"), "57-inherited"),
        (tr!("Auto air gap"), "57-auto"),
        (tr!("Auto air gap"), "57-grid"),
        (tr!("Run FDTD"), "57-run"),
        (tr!("Cancel"), "57-stop"),
        (tr!("Length tuning · FDTD"), "57-resume"),
        (tr!("Antenna · FDTD"), "57-back"),
        ("×", "57-closed"),
    ] {
        press(&mut w, &mut app, label);
        if matches!(shot, "57-manual" | "57-grid" | "57-inherited" | "57-resume") {
            assert_eq!(app.view3d.air_mm, Some(15.));
        } else if shot == "57-auto" {
            assert!(app.view3d.air_mm.is_none());
        }
        if shot == "57-stop" {
            for _ in 0..100 {
                if !app.view3d.fdtd.busy() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
                w.settle(&mut app);
            }
        }
        if shot == "57-closed" {
            assert!(!app.view3d.fdtd.is_open() && app.view3d.designer.is_none());
        }
        capture(&w, shot);
    }
}

#[test]
#[ignore = "two-band FDTD sweep"]
fn ui_rf_bands() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("rf-bands")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1470., 1500.);
    w.settle(&mut app);
    for label in [
        "3D",
        tr!("Length tuning · FDTD"),
        tr!("Branched monopole"),
        tr!("Tune branch length"),
        tr!("Multiple bands"),
        tr!("Compare 5 lengths"),
    ] {
        press(&mut w, &mut app, label);
    }
    capture(&w, "59-progress");
    for _ in 0..1500 {
        std::thread::sleep(std::time::Duration::from_millis(150));
        w.settle(&mut app);
        if w.find(tr!("Compare 5 lengths")).is_some() {
            break;
        }
    }
    capture(&w, "59-results");
    press(&mut w, &mut app, tr!("Use suggested length"));
    press(&mut w, &mut app, tr!("Apply antenna"));
    assert!(crate::antenna::part(&app.board, "secondary arm").is_some());
}

#[test]
#[ignore = "visual check of stretched grid"]
fn ui_rf_grid() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("rf-grid")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1350., 1040.);
    w.settle(&mut app);
    for key in [
        "3D",
        tr!("Length tuning · FDTD"),
        tr!("Coarsen outer air grid"),
        tr!("Antenna · FDTD"),
        tr!("Coarsen outer air grid"),
    ] {
        press(&mut w, &mut app, key);
    }
    capture(&w, "60-grid");
    press(&mut w, &mut app, tr!("Run FDTD"));
    for _ in 0..400 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        w.settle(&mut app);
        if w.find(tr!("Electric field")).is_some() {
            break;
        }
    }
    press(&mut w, &mut app, tr!("Magnetic field"));
    capture(&w, "60-map");
}

#[test]
#[ignore = "radiation and cuts"]
fn ui_rf_radiation() {
    use copperweft_i18n::tr;
    let mut app = App::open(Some(super::example::with_board("rf-radiation")), false);
    let _language = ShotLanguage::new();
    let mut w = Window::new(1450., 1510.);
    w.settle(&mut app);
    for key in [
        "3D",
        tr!("Antenna · FDTD"),
        "BLE   ·   2.2–2.7 GHz",
        tr!("Coarsen outer air grid"),
        tr!("Double decay time"),
        tr!("Large grids (up to 400 MB, several minutes)"),
        "×4",
        tr!("Radiation pattern"),
    ] {
        press(&mut w, &mut app, key);
    }
    for (key, value) in [("2.70", "2.4"), ("2.40", "2.7")] {
        press(&mut w, &mut app, key);
        w.type_text(&mut app, value);
        w.key(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
        w.settle(&mut app);
        assert!(w.find("2.300").is_some());
    }
    press(&mut w, &mut app, "2.300");
    w.type_text(&mut app, "2.45");
    w.key(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    w.settle(&mut app);
    press(&mut w, &mut app, "0.000");
    w.type_text(&mut app, "0.02");
    w.key(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    w.settle(&mut app);
    capture(&w, "61-settings");
    press(&mut w, &mut app, tr!("Run FDTD"));
    for _ in 0..1200 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        w.settle(&mut app);
        if w.find("XY").is_some() {
            break;
        }
    }
    for (key, name) in [
        (tr!("Linear field"), "field"),
        ("−10 dB", "10"),
        ("−20 dB", "20"),
        ("−30 dB", "30"),
        (tr!("Linear power"), "power"),
    ] {
        press(&mut w, &mut app, key);
        capture(&w, &format!("62-{name}"));
    }
    press(&mut w, &mut app, tr!("Overlay pattern on board"));
    for (key, name) in [("Eθ", "theta"), ("Eφ", "phi"), (tr!("Combined"), "total")] {
        press(&mut w, &mut app, key);
        capture(&w, &format!("64-{name}"));
    }
    for key in [tr!("Directivity"), tr!("Gain"), tr!("Realized gain")] {
        assert!(w.find(key).is_some());
    }
    capture(&w, "65-gain");
    assert!(w.find(tr!("Pattern origin")).is_some());
    capture(&w, "66-origin");
    capture(&w, "63-board");
    let origin = egui::pos2(490., 470.);
    w.drag(&mut app, origin, origin + egui::vec2(194., -106.));
    w.settle(&mut app);
    capture(&w, "63-turn");
    press(&mut w, &mut app, tr!("Overlay pattern on board"));
    assert!(w.find(tr!("Magnetic field")).is_some());
    capture(&w, "61-pattern");
    let pt = w.find("XY").unwrap() + egui::vec2(20., 105.);
    w.drag(&mut app, pt, pt + egui::vec2(68., 23.));
    w.settle(&mut app);
    capture(&w, "61-rotate");
    for key in ["XY", "XZ", "YZ"] {
        press(&mut w, &mut app, key);
        capture(&w, &format!("61-{key}"));
    }
    press(&mut w, &mut app, tr!("Overlay pattern on board"));
    press(&mut w, &mut app, tr!("Edit simulation"));
    assert!(w.find(tr!("Pattern origin")).is_none());
    press(&mut w, &mut app, tr!("Pick feed"));
    capture(&w, "66-edit");
}

#[test]
fn project_replacement_keeps_native_import_and_fits_once() {
    let (mut window, mut app) = opened(1080., 700.);
    app.native_dialogs = true;
    app.replace_with(App::open(None, true));
    window.settle(&mut app);
    assert!(app.native_dialogs);
    assert!(window.find("KiCad").is_some());
    let scale = app.camera.nm_per_px();
    app.fit();
    assert_eq!(app.camera.nm_per_px(), scale);
    app.camera = app.camera.panned(40., 30.);
    let panned = app.camera;
    window.settle(&mut app);
    assert_eq!(app.camera, panned);

    app.replace_with(App::open(None, true));
    app.look_at(copperweft_geom::Point::ORIGIN);
    let located = app.camera;
    window.settle(&mut app);
    assert_eq!(app.camera, located);
}

#[test]
fn silk_offset_can_be_enabled_reset_and_undone() {
    let (mut window, mut app) = opened(1280.0, 1400.0);
    let id = *app.board.components.iter().next().unwrap().0;
    app.editor
        .selection_mut()
        .set(copperweft_edit::ObjectRef::Component(id));
    press(&mut window, &mut app, "Selection");
    let label = "Silkscreen offset (mm)";
    press(&mut window, &mut app, label);
    let offset = app.board.components.get(id).unwrap().silk_offset;
    assert!(offset.is_some());
    let x = window.find("0.000").unwrap();
    let depth = app.editor.undo_depth();
    window.drag(&mut app, x, x + egui::vec2(60., 0.));
    assert_eq!(app.editor.undo_depth(), depth + 1);
    assert_ne!(app.board.components.get(id).unwrap().silk_offset, offset);
    app.undo_told();
    assert_eq!(app.board.components.get(id).unwrap().silk_offset, offset);
    window.settle(&mut app);
    press(&mut window, &mut app, label);
    assert!(app.board.components.get(id).unwrap().silk_offset.is_none());
    app.undo_told();
    assert_eq!(app.board.components.get(id).unwrap().silk_offset, offset);
}
