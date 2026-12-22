//! Nothing a person did is lost, and nothing they did not choose is set, without a word.

use super::shot::Window;
use super::*;
use copperweft_i18n::tr;

fn opened() -> (Window, App) {
    let mut window = Window::new(1440.0, 900.0);
    let mut app = App::open(None, true);
    window.settle(&mut app);
    (window, app)
}

fn press(window: &mut Window, app: &mut App, text: &str) {
    assert!(window.click_text(app, text), "\"{text}\" is not on screen");
    window.settle(app);
}

/// One frame in which the operating system asks the window to close. Returns
/// whether the window refused.
fn asked_to_close(app: &mut App) -> bool {
    use eframe::App as _;
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    let out = egui::Context::default().run_ui(input, |ui| {
        let mut shell = eframe::Frame::_new_kittest();
        app.ui(ui, &mut shell);
    });
    out.viewport_output
        .values()
        .flat_map(|viewport| &viewport.commands)
        .any(|command| *command == egui::ViewportCommand::CancelClose)
}

fn select(app: &mut App, object: copperweft_edit::ObjectRef) {
    app.editor.selection_mut().set(object);
}

fn part(app: &App, reference: &str) -> copperweft_model::ComponentId {
    app.board.component_by_reference(reference).expect("part").0
}

fn zone_on(app: &mut App, net: Option<copperweft_model::NetId>) -> copperweft_model::ZoneId {
    let mut zone = copperweft_model::Zone::new(
        copperweft_geom::Contour::from_aabb(copperweft_geom::Aabb::from_corners(
            pt("0", "0"),
            pt("2", "2"),
        )),
        vec![CopperLayer(0)],
        mmv("0.2"),
        mmv("0.2"),
    );
    zone.net = net;
    app.board.zones.insert(zone)
}

#[test]
fn closing_asks_only_when_there_is_something_to_lose() {
    let (mut window, mut app) = opened();
    assert!(!asked_to_close(&mut app), "nothing to lose, and it asked");

    app.outline_mm = ["22".into(), "10".into()];
    app.rect_outline_typed();
    assert!(asked_to_close(&mut app), "closed without asking");
    window.settle(&mut app);
    press(&mut window, &mut app, "Cancel");
    assert!(!app.confirm_close && !app.close_allowed);

    assert!(asked_to_close(&mut app));
    window.settle(&mut app);
    press(&mut window, &mut app, "Discard and close");
    assert!(!asked_to_close(&mut app), "asked again after the answer");
}

/// Cmd+Q does not close the window: the system asks whether the application may quit.
#[test]
fn quitting_asks_the_same_question_as_closing() {
    let (mut window, mut app) = opened();
    assert!(app.quit.may_quit(), "nothing to lose, and it refused");
    window.settle(&mut app);
    assert!(!app.asking());

    // Also after "New", which replaces the whole design: the system still asks the same one
    let system = std::sync::Arc::clone(&app.quit);
    app.new_board();
    app.outline_mm = ["22".into(), "10".into()];
    app.rect_outline_typed();
    window.settle(&mut app);
    assert!(!system.may_quit(), "quit with unsaved changes");
    window.settle(&mut app);
    assert!(app.confirm_close, "refused, and did not ask");
    press(&mut window, &mut app, "Cancel");
    assert!(!app.asking() && !app.close_allowed && app.is_modified());

    assert!(!system.may_quit());
    window.settle(&mut app);
    press(&mut window, &mut app, "Discard and close");
    window.settle(&mut app);
    assert!(app.close_allowed && system.may_quit(), "still refuses");
}

#[test]
fn a_zone_shows_the_net_it_is_on() {
    let (mut window, mut app) = opened();
    let a = app.editor.add_net(&mut app.board, "ZA").expect("ZA");
    let b = app.editor.add_net(&mut app.board, "ZB").expect("ZB");
    let first = zone_on(&mut app, Some(a));
    let second = zone_on(&mut app, Some(b));
    // The net chosen in the "Nets" tab is another matter
    app.zone_net = Some(b);

    select(&mut app, copperweft_edit::ObjectRef::Zone(first));
    window.settle(&mut app);
    press(&mut window, &mut app, "Connect to this net and refill");
    assert_eq!(app.board.zones.get(first).expect("the zone").net, Some(a));
    assert_eq!(app.zone_net, Some(b));

    // Zones on two nets: no net is offered until one is chosen
    app.editor
        .selection_mut()
        .extend([copperweft_edit::ObjectRef::Zone(second)]);
    window.settle(&mut app);
    assert!(app.zone_mixed);
    window.click_text(&mut app, "Connect to this net and refill");
    assert_eq!(app.board.zones.get(second).expect("the zone").net, Some(b));
}

#[test]
fn the_role_offered_is_the_one_the_net_has() {
    let (mut window, mut app) = opened();
    let gnd = app.editor.add_net(&mut app.board, "GND").expect("GND");
    let ant = app.editor.add_net(&mut app.board, "ANT").expect("ANT");
    for net in [gnd, ant] {
        app.zone_net = Some(net);
        window.settle(&mut app);
        let role = app.board.netlist.get(net).expect("the net").role;
        assert_eq!(app.role_choice, role);
        app.apply_net_role();
        assert_eq!(app.board.netlist.get(net).expect("the net").role, role);
    }
    // A choice not applied yet is not taken back
    app.role_choice = copperweft_model::NetRole::Unknown;
    window.settle(&mut app);
    assert_eq!(app.role_choice, copperweft_model::NetRole::Unknown);
}

#[test]
fn the_width_to_draw_with_is_the_projects() {
    let dir = std::env::temp_dir().join(format!("cw-width-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("w.cwft");
    let mut app = App::with(Board::new(), Some(path.clone()), String::new());
    app.rules.track_width = mmv("0.35");
    app.save();
    let again = App::open(Some(path), false);
    assert_eq!(again.editor.track_width(), mmv("0.35"));
    assert_eq!(again.width_mm, "0.35");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dnp_tick_takes_effect_at_once() {
    let (mut window, mut app) = opened();
    let id = part(&app, "R1");
    select(&mut app, copperweft_edit::ObjectRef::Component(id));
    window.settle(&mut app);
    app.part_value = "half-typed".into();
    press(&mut window, &mut app, "DNP (no BOM, placement or paste)");
    let held = app.board.components.get(id).expect("R1");
    assert!(held.dnp, "{}", app.status);
    assert_ne!(held.value, "half-typed", "the value was applied as well");
    assert_eq!(app.part_value, "half-typed", "what was being typed is gone");
}

/// A component on the schematic goes only from the schematic page: deleted on the board, it would
/// leave its connections behind. What is selected with it is deleted all the same.
#[test]
fn a_component_on_the_schematic_is_not_deleted_on_the_board() {
    let project = super::example::with_board("held-by-schematic");
    let mut app = App::open(Some(project), false);
    app.sync_sheet();
    let reference = app.schematic.symbols[0].reference.clone();
    let object = copperweft_edit::ObjectRef::Component(part(&app, &reference));
    let nets = app.board.netlist.clone();

    select(&mut app, object);
    assert!(!app.can_delete_selected());
    app.delete_selected();
    app.delete_copper();
    assert!(app.board.component_by_reference(&reference).is_some());
    assert_eq!(app.board.netlist, nets);
    assert!(app.status.contains(&reference), "{}", app.status);

    let zone = zone_on(&mut app, None);
    app.editor
        .selection_mut()
        .extend([copperweft_edit::ObjectRef::Zone(zone)]);
    assert!(app.can_delete_selected());
    app.delete_selected();
    assert!(app.board.zones.get(zone).is_none());
    assert!(app.board.component_by_reference(&reference).is_some());
    assert!(app.editor.selection().contains(object));
}

/// A component that only the board has can be deleted nowhere else.
#[test]
fn a_component_only_the_board_has_is_deleted_by_the_button() {
    let (_, mut app) = opened();
    assert!(app.schematic.get("R1").is_none());
    let id = part(&app, "R1");
    select(&mut app, copperweft_edit::ObjectRef::Component(id));
    app.delete_selected();
    assert!(app.board.components.get(id).is_none());
}

#[test]
fn del_keeps_a_component_selected_and_says_why() {
    let (mut window, mut app) = opened();
    let id = part(&app, "R1");
    let object = copperweft_edit::ObjectRef::Component(id);
    select(&mut app, object);
    window.key(&mut app, egui::Key::Delete, egui::Modifiers::NONE);
    assert!(app.board.components.get(id).is_some());
    assert!(app.editor.selection().contains(object));
    assert!(app.status.contains("does not delete"), "{}", app.status);
}

/// Undo takes the tick back too. The box would otherwise say the opposite of the board.
#[test]
fn undoing_a_dnp_tick_clears_the_box() {
    let (mut window, mut app) = opened();
    let id = part(&app, "R1");
    select(&mut app, copperweft_edit::ObjectRef::Component(id));
    window.settle(&mut app);
    press(&mut window, &mut app, "DNP (no BOM, placement or paste)");
    assert!(app.board.components.get(id).expect("R1").dnp);
    app.undo_told();
    window.settle(&mut app);
    assert!(!app.board.components.get(id).expect("R1").dnp);
    assert!(!app.part_dnp, "the box is still ticked");
}

#[test]
fn saving_from_the_question_writes_the_project_and_lets_the_window_close() {
    let project = super::example::with_circuit("close-and-save");
    let mut window = Window::new(1440.0, 900.0);
    let mut app = App::open(Some(project.clone()), false);
    window.settle(&mut app);
    app.outline_mm = ["22".into(), "10".into()];
    app.rect_outline_typed();
    assert!(asked_to_close(&mut app), "closed without asking");
    window.settle(&mut app);

    // Esc loses nothing: the window stays, and so do the changes
    window.key(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    window.settle(&mut app);
    assert!(!app.asking() && !app.close_allowed && app.is_modified());

    assert!(asked_to_close(&mut app));
    window.settle(&mut app);
    press(&mut window, &mut app, "Save and close");
    assert!(app.close_allowed && !app.is_modified(), "{}", app.status);
    assert_eq!(
        App::open(Some(project.clone()), false).board.outline,
        app.board.outline
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// A project whose schematic the (fake) AI deleted, and in which a person then drew an outline.
fn after_the_ai(name: &str) -> (Window, App, std::path::PathBuf) {
    let project = super::example::with_circuit(name);
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(super::example::fake_ai(
        r#"rm "$COPPERWEFT_PROJECT/schematic.json"; echo deleted it"#,
    ));
    app.ai.instruction = "Delete the schematic".to_owned();
    app.ai_start();
    app.ai_wait();
    assert!(app.schematic.is_empty(), "the fake AI did nothing");
    app.outline_mm = ["22".into(), "10".into()];
    app.rect_outline_typed();
    let mut window = Window::new(1440.0, 900.0);
    window.settle(&mut app);
    (window, app, project)
}

/// "Revert to before asking" throws away what was done by hand since, and undo does not bring it
/// back: it goes ahead only on the answer that says so.
#[test]
fn reverting_to_before_the_ai_asks_first() {
    let (mut window, mut app, project) = after_the_ai("revert-asks");
    let drawn = app.board.outline.clone();

    let kept = |app: &App| {
        assert!(!app.asking(), "the question is still on screen");
        assert!(app.schematic.is_empty(), "it was reverted");
        assert_eq!(
            app.board.outline, drawn,
            "the outline drawn by hand is gone"
        );
    };

    press(&mut window, &mut app, "Revert to before asking");
    assert!(app.confirm_revert, "it did not ask: {}", app.status);
    assert!(window.find("This cannot be undone.").is_some());
    assert!(app.schematic.is_empty(), "reverted before the answer");
    // The editing keys do nothing behind the question
    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.board.outline, drawn, "undone behind the question");
    press(&mut window, &mut app, "Cancel");
    kept(&app);

    press(&mut window, &mut app, "Revert to before asking");
    window.key(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    window.settle(&mut app);
    kept(&app);

    press(&mut window, &mut app, "Revert to before asking");
    press(&mut window, &mut app, "Discard and revert");
    assert!(!app.asking());
    assert!(!app.schematic.is_empty(), "{}", app.status);
    assert_ne!(app.board.outline, drawn);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// With no backup there is nothing to lose: the button says so instead of asking.
#[test]
fn reverting_without_a_backup_does_not_ask() {
    let project = super::example::with_circuit("revert-nothing");
    let mut window = Window::new(1440.0, 900.0);
    let mut app = App::open(Some(project.clone()), false);
    window.settle(&mut app);
    press(&mut window, &mut app, "Revert to before asking");
    assert!(!app.asking());
    assert!(app.status.contains("There is no backup"), "{}", app.status);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// Types a track width into the "Rules" tab.
fn type_track_width(window: &mut Window, app: &mut App, shown: &str, text: &str) {
    let label = tr!("Track width");
    let field = window
        .find_beside(label, shown)
        .unwrap_or_else(|| panic!("no {shown} beside {label}"));
    window.click(app, field);
    window.key(app, egui::Key::A, egui::Modifiers::COMMAND);
    window.type_text(app, text);
    window.key(app, egui::Key::Enter, egui::Modifiers::NONE);
    window.settle(app);
}

#[test]
fn the_width_to_draw_with_follows_the_rule_until_set_apart() {
    let (mut window, mut app) = opened();
    press(&mut window, &mut app, "Rules");
    let shown = app.rule_text[1].clone();
    type_track_width(&mut window, &mut app, &shown, "0.4");
    assert_eq!(app.rules.track_width, mmv("0.4"));
    assert_eq!(app.editor.track_width(), mmv("0.4"));
    assert_eq!(app.width_mm, "0.4");

    // Set apart by hand in the tool's own field: the rule no longer moves it
    app.editor.set_track_width(mmv("0.8"));
    app.width_mm = "0.8".into();
    type_track_width(&mut window, &mut app, "0.4", "0.3");
    assert_eq!(app.rules.track_width, mmv("0.3"));
    assert_eq!(app.editor.track_width(), mmv("0.8"));
    assert_eq!(app.width_mm, "0.8");
}

/// The AI, or a tool in a terminal, may change the rules too: the window then reads them again.
#[test]
fn the_width_to_draw_with_follows_a_rule_changed_elsewhere() {
    let dir = std::env::temp_dir().join(format!("cw-width-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("w.cwft");
    let mut app = App::with(Board::new(), Some(path.clone()), String::new());
    app.rules.track_width = mmv("0.35");
    app.save();
    let mut app = App::open(Some(path.clone()), false);
    let elsewhere = |width: &str| {
        let mut other = App::open(Some(path.clone()), false);
        other.rules.track_width = mmv(width);
        other.save();
    };

    elsewhere("0.45");
    assert!(app.reload(), "{}", app.status);
    assert_eq!(app.rules.track_width, mmv("0.45"));
    assert_eq!(app.editor.track_width(), mmv("0.45"));
    assert_eq!(app.width_mm, "0.45");

    // Set apart by hand: it stays
    app.editor.set_track_width(mmv("0.8"));
    app.width_mm = "0.8".into();
    elsewhere("0.3");
    assert!(app.reload(), "{}", app.status);
    assert_eq!(app.rules.track_width, mmv("0.3"));
    assert_eq!(app.editor.track_width(), mmv("0.8"));
    assert_eq!(app.width_mm, "0.8");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The hint lies over the canvas, but it is not the board: a press on it places nothing, and a
/// drag from it selects nothing. Looking around (a right drag) goes on working there.
#[test]
fn a_press_on_the_hint_does_not_reach_the_board() {
    let (mut window, mut app) = opened();
    app.fit();
    app.editor.set_tool(Tool::Route);
    window.settle(&mut app);
    let idle = |app: &App| matches!(app.editor.state(), copperweft_view::ToolState::Idle);
    let on = window.find(&app.next_step()).expect("the hint");
    let above = on - egui::vec2(0.0, 90.0);

    window.click(&mut app, on);
    window.settle(&mut app);
    assert!(idle(&app), "a track was started behind the hint");
    // With a drawing tool, a press that slides counts as one, also when it slides off the hint
    window.drag(&mut app, on, above);
    window.settle(&mut app);
    assert!(idle(&app), "a track was started by a drag from the hint");
    let tracks = app.board.tracks.len();
    window.click(&mut app, above);
    window.settle(&mut app);
    assert!(!idle(&app), "a press beside the hint starts a track");
    // Nor does it end the track in progress, or add a corner to it
    window.click(&mut app, on);
    window.settle(&mut app);
    window.key(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(app.board.tracks.len(), tracks);

    app.editor.cancel();
    app.editor.set_tool(Tool::Select);
    window.settle(&mut app);
    let on = window.find(&app.next_step()).expect("the hint");
    let corner = egui::pos2(app.canvas_rect.left() + 5.0, 140.0);
    window.drag(&mut app, on, corner);
    window.settle(&mut app);
    assert!(app.editor.selection().is_empty(), "a box from the hint");

    // Switched off, there is nothing to press but the board
    app.layout_hints = false;
    app.editor.set_tool(Tool::Route);
    window.settle(&mut app);
    window.click(&mut app, on);
    window.settle(&mut app);
    assert!(!idle(&app), "the place of a hidden hint takes no press");
}

/// One press of the bin is one step to undo, whatever was selected.
#[test]
fn one_undo_brings_back_all_that_one_press_deleted() {
    let (_, mut app) = opened();
    let before = app.board.components.len();
    let zone = zone_on(&mut app, None);
    let id = part(&app, "R1");
    app.editor.selection_mut().extend([
        copperweft_edit::ObjectRef::Component(id),
        copperweft_edit::ObjectRef::Zone(zone),
    ]);
    app.delete_selected();
    assert!(app.board.components.get(id).is_none() && app.board.zones.get(zone).is_none());
    app.undo_told();
    assert_eq!(app.board.components.len(), before);
    assert!(app.board.component_by_reference("R1").is_some());
    assert_eq!(app.board.zones.len(), 1, "the zone did not come back");
    app.redo_told();
    assert!(app.board.component_by_reference("R1").is_none());
    assert!(app.board.zones.is_empty());
}

/// Where the bin is in the tool bar: the icon beside "N selected" whose explanation is about
/// deleting. **The pointer is left on it.**
fn bin(window: &mut Window, app: &mut App) -> egui::Pos2 {
    let count = app.editor.selection().len();
    let from = window
        .find(&tr!("{count} selected", count = count))
        .expect("the number selected is in the tool bar");
    for step in 1..=30u8 {
        let at = from + egui::vec2(f32::from(step) * 8.0, 0.0);
        window.move_to(app, at);
        // The explanation appears only once the pointer has rested
        for _ in 0..60 {
            window.frame(app, Vec::new());
        }
        if window
            .find(tr!(
                "Delete. Components on the schematic are removed on the schematic page"
            ))
            .is_some()
        {
            return at;
        }
    }
    panic!("no bin in the tool bar");
}

/// What goes past the edge of where it may be drawn, or is cut short with "…".
fn overflowing(window: &Window) -> Vec<String> {
    fn walk(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, out)),
            egui::Shape::Text(shape) => {
                let rect = shape.visual_bounding_rect();
                let text = shape.galley.text();
                // Scrolled out of sight is not overflowing: only the sides count
                let seen = rect.is_positive() && clip.y_range().contains(rect.center().y);
                if seen && (rect.right() > clip.right() + 1.0 || rect.left() < clip.left() - 1.0) {
                    out.push(format!("past the edge: {text:?} {rect:?} in {clip:?}"));
                }
                if seen && shape.galley.elided {
                    out.push(format!("cut short: {text:?}"));
                }
            }
            _ => {}
        }
    }
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, window.size);
    let mut out = Vec::new();
    for clipped in &window.shapes {
        walk(
            &clipped.shape,
            clipped.clip_rect.intersect(screen),
            &mut out,
        );
    }
    out
}

/// Turns the wheel over `at` to the end of what scrolls there: `step` -1 is down, 1 is up.
fn wheel(window: &mut Window, app: &mut App, at: egui::Pos2, step: f32) {
    for _ in 0..30 {
        window.frame(
            app,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, step),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    window.settle(app);
}

/// Takes the pictures of everything in this file, in Japanese (`COPPERWEFT_SHOT_EN` for English),
/// by operating the window, and lists the text that does not fit.
///
/// **Run it alone**: the language is the whole process's.
///
/// ```sh
/// cargo test -p copperweft-app shots_losing_work -- --ignored --nocapture
/// ```
#[test]
#[ignore = "writes out pictures. A tool for people to look with"]
fn shots_losing_work() {
    if std::env::var_os("COPPERWEFT_SHOT_EN").is_none() {
        copperweft_i18n::set_language(copperweft_i18n::Lang::Ja);
    }
    for (size, w, h) in [("wide", 1440.0, 900.0), ("small", 960.0, 600.0)] {
        walk_losing_work(size, w, h);
    }
    copperweft_i18n::set_language(copperweft_i18n::Lang::En);
}

fn walk_losing_work(size: &str, width: f32, height: f32) {
    let save = |window: &Window, name: &str| {
        window.save(&format!("60-{size}-{name}"));
        for line in overflowing(window) {
            println!("  !! {size} {name}: {line}");
        }
    };
    let delete = egui::Key::Delete;
    let none = egui::Modifiers::NONE;

    // --- A board without a name cannot be handed to the AI, and says so
    let mut app = App::open(None, true);
    let mut window = Window::new(width, height);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);
    save(&window, "00-needs-a-name");

    // --- Going back to before the AI
    let (_, mut app, project) = after_the_ai(&format!("shots-revert-{size}"));
    let mut window = Window::new(width, height);
    window.settle(&mut app);
    press(&mut window, &mut app, tr!("Revert to before asking"));
    assert!(app.confirm_revert);
    save(&window, "01-revert-asks");
    press(&mut window, &mut app, tr!("Discard and revert"));
    save(&window, "02-reverted");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));

    // --- The example's board
    let project = super::example::with_board(&format!("shots-losing-{size}"));
    let mut app = App::open(Some(project.clone()), false);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);

    // A zone shows its own net, not the one of the "Nets" tab
    let net = |app: &App, name: &str| {
        app.board
            .netlist
            .iter()
            .find(|(_, net)| net.name == name)
            .map(|(id, _)| id)
    };
    app.zone_net = net(&app, "GND");
    let vdd = net(&app, "VDD");
    let zone_where = |app: &App, on: bool| -> copperweft_model::ZoneId {
        let mut zones = app.board.zones.iter();
        let found = zones.find(|(_, zone)| (zone.net == vdd) == on);
        *found.expect("the example has zones on VDD and on GND").0
    };
    let (on_vdd, other) = (zone_where(&app, true), zone_where(&app, false));
    select(&mut app, copperweft_edit::ObjectRef::Zone(on_vdd));
    press(&mut window, &mut app, tr!("Selection"));
    assert!(window.find("VDD").is_some());
    save(&window, "03-zone-net");
    app.editor
        .selection_mut()
        .extend([copperweft_edit::ObjectRef::Zone(other)]);
    window.settle(&mut app);
    save(&window, "04-zones-on-two-nets");
    app.editor.selection_mut().clear();

    // The role of the net
    press(&mut window, &mut app, tr!("Nets"));
    let side = egui::pos2(width - 60.0, height - 60.0);
    for name in ["GND", "VDD"] {
        app.zone_net = net(&app, name);
        window.settle(&mut app);
        // The role is below the list of nets
        wheel(&mut window, &mut app, side, -1.0);
        assert!(window.find(tr!("Set role")).is_some());
        save(&window, &format!("05-role-{name}"));
    }
    wheel(&mut window, &mut app, side, 1.0);

    // The width to draw with follows the rule
    press(&mut window, &mut app, tr!("Rules"));
    let shown = app.rule_text[1].clone();
    type_track_width(&mut window, &mut app, &shown, "0.35");
    app.editor.set_tool(Tool::Route);
    window.settle(&mut app);
    save(&window, "06-width-follows");
    app.editor.set_tool(Tool::Select);

    // DNP
    let reference = app.schematic.symbols[0].reference.clone();
    let id = part(&app, &reference);
    let object = copperweft_edit::ObjectRef::Component(id);
    select(&mut app, object);
    press(&mut window, &mut app, tr!("Selection"));
    press(
        &mut window,
        &mut app,
        tr!("DNP (no BOM, placement or paste)"),
    );
    assert!(app.board.components.get(id).expect("the part").dnp);
    save(&window, "07-dnp");

    // Neither Del nor the bin takes a component that is on the schematic
    window.move_to(&mut app, egui::pos2(1.0, 1.0));
    window.key(&mut app, delete, none);
    window.settle(&mut app);
    assert!(app.board.components.get(id).is_some());
    save(&window, "08-del-keeps-it");
    let at = bin(&mut window, &mut app);
    save(&window, "09-bin-is-off");
    window.click(&mut app, at);
    window.settle(&mut app);
    assert!(app.board.components.get(id).is_some(), "the bin deleted it");
    app.editor
        .selection_mut()
        .extend([copperweft_edit::ObjectRef::Zone(on_vdd)]);
    window.settle(&mut app);
    let at = bin(&mut window, &mut app);
    window.click(&mut app, at);
    window.move_to(&mut app, egui::pos2(1.0, 1.0));
    window.settle(&mut app);
    assert!(
        app.board.zones.get(on_vdd).is_none(),
        "the zone is still there"
    );
    assert!(app.board.components.get(id).is_some(), "the bin deleted it");
    save(&window, "10-bin-keeps-it");

    // Closing with unsaved changes
    assert!(asked_to_close(&mut app));
    window.settle(&mut app);
    save(&window, "11-close-asks");
    press(&mut window, &mut app, tr!("Save and close"));
    assert!(app.close_allowed, "{}", app.status);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}
