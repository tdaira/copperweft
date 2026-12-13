//! Changing the circuit on the schematic page: wiring pins, merging nets,
//! deleting, adding parts from the library, moving symbols.

use super::example::*;
use super::*;
use crate::sheet_edit::{SheetTool, pins_by_net};
use copperweft_geom::Point;
use copperweft_model::PinRef;
use std::collections::BTreeSet;
use std::path::Path;

/// Where the tip of a pin is on the screen.
fn pin_on_screen(app: &App, pin: &PinRef) -> egui::Pos2 {
    let at = app.pin_tip(pin).expect("a pin that is on the schematic");
    let view = copperweft_view::Viewport::new(
        f64::from(app.canvas_rect.width()),
        f64::from(app.canvas_rect.height()),
    );
    let screen = app.sheet.camera.to_screen(at, view);
    #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
    egui::pos2(
        app.canvas_rect.min.x + screen.x as f32,
        app.canvas_rect.min.y + screen.y as f32,
    )
}

/// ★ On the schematic, choosing the wire tool (W) and pressing two pins puts
/// those two in the same net.
///
/// No wire is drawn — wires are derived from the netlist. So "connect" means
/// "put in the same net".
#[test]
fn the_wire_tool_puts_two_pins_in_one_net() {
    let project = with_circuit("sheet-wire");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let before = pins_by_net(&app);
    let free = free_pins(&app);
    assert!(free.len() >= 3, "not enough free pins: {free:?}");

    window.key(&mut app, egui::Key::W, egui::Modifiers::NONE);
    assert_eq!(app.sheet.tool, SheetTool::Wire, "{}", app.status);
    window.settle(&mut app);
    assert!(
        window.texts().join(" ").contains("Tool: Wire"),
        "the tool is not shown in the bottom bar"
    );

    // Pressing two free pins creates a new net and puts both in it
    {
        let spot = pin_on_screen(&app, &free[0]);
        window.click(&mut app, spot);
    }
    assert_eq!(app.sheet.wire_from, Some(free[0].clone()), "{}", app.status);
    {
        let spot = pin_on_screen(&app, &free[1]);
        window.click(&mut app, spot);
    }
    let made = net_name(&app, &free[0]).unwrap_or_else(|| panic!("{}", app.status));
    assert_eq!(net_name(&app, &free[1]), Some(made.clone()));
    assert!(
        !before.contains_key(&made),
        "it went into a net that already existed: {made}"
    );
    assert!(
        app.sheet.wire_from.is_none(),
        "a half-drawn wire is left over"
    );
    assert!(app.is_modified());

    // Pressing a free pin and a GND pin puts it in GND
    let ground = pin(before["GND"].iter().next().expect("a GND pin"));
    {
        let spot = pin_on_screen(&app, &free[2]);
        window.click(&mut app, spot);
    }
    {
        let spot = pin_on_screen(&app, &ground);
        window.click(&mut app, spot);
    }
    assert_eq!(
        net_name(&app, &free[2]),
        Some("GND".to_owned()),
        "{}",
        app.status
    );

    // **With the wire tool, grabbing does not move a component** (meaning to
    // press a pin, you would shift the component)
    let was = sheet_at(&app, "U1");
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(80.0, 40.0));
    assert_eq!(sheet_at(&app, "U1"), was, "the wire tool moved a component");

    // A half-drawn wire can be abandoned with Esc
    {
        let spot = pin_on_screen(&app, &free[0]);
        window.click(&mut app, spot);
    }
    assert!(app.sheet.wire_from.is_some());
    window.key(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.sheet.wire_from.is_none());

    // Still there after saving and reopening
    app.save();
    let reopened = App::open(Some(project.clone()), false);
    assert_eq!(pins_by_net(&reopened), pins_by_net(&app));

    // Undo is one step per operation. It goes back together with the new net
    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert!(app.status.contains("Undid"), "{}", app.status);
    assert_eq!(net_name(&app, &free[2]), None);
    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(pins_by_net(&app), before, "{}", app.status);
    // Redo connects it again
    window.key(
        &mut app,
        egui::Key::Z,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    assert_eq!(net_name(&app, &free[1]), Some(made));
    assert!(window.broken_shapes().is_empty());
    if std::env::var_os("CW_SHOT").is_some() {
        println!("{}", window.save("sheet-wire").display());
    }
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Connecting pins of separate nets merges the two nets into one, and undoing
/// brings back the original two.
#[test]
fn joining_pins_of_two_nets_merges_the_nets() {
    let project = with_circuit("sheet-merge");
    let mut app = App::open(Some(project.clone()), false);
    let before = pins_by_net(&app);
    let mut names = before.keys().filter(|name| *name != "GND");
    let (first, second) = (
        names.next().expect("a net").clone(),
        names.next().expect("a net").clone(),
    );
    let from = pin(before[&first].iter().next().expect("a pin"));
    let to = pin(before[&second].iter().next().expect("a pin"));
    app.connect_pins_on_sheet(&from, &to);
    let after = pins_by_net(&app);
    assert_eq!(after.len(), before.len() - 1, "{}", app.status);
    let kept = net_name(&app, &from).expect("it is connected");
    assert_eq!(net_name(&app, &to), Some(kept.clone()));
    let both: BTreeSet<String> = before[&first].union(&before[&second]).cloned().collect();
    assert_eq!(after[&kept], both);
    // Connecting once more changes nothing
    app.connect_pins_on_sheet(&from, &to);
    assert!(app.status.contains("Already connected"), "{}", app.status);

    app.undo_told();
    assert_eq!(pins_by_net(&app), before);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ If both nets have a person's copper on the board (here, zones), they are
/// not merged.
///
/// Pressing GND and VDD by mistake and making them one net would put the board's
/// two zones on the same net.
#[test]
fn nets_that_both_hold_copper_on_the_board_are_not_merged() {
    let project = with_board("sheet-refuse");
    let mut app = App::open(Some(project.clone()), false);
    let before = pins_by_net(&app);
    let ground = pin(before["GND"].iter().next().expect("GND"));
    let supply = pin(before["VDD"].iter().next().expect("VDD"));
    app.connect_pins_on_sheet(&ground, &supply);
    assert!(app.status.contains("Cannot merge"), "{}", app.status);
    assert_eq!(pins_by_net(&app), before);
    assert!(!app.is_modified());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ A machine track somebody locked (`board lock`) counts as copper that is kept:
/// taking a pin off its net discards only the unlocked machine track, and two
/// nets that both hold a locked track are not merged.
#[test]
fn locked_machine_copper_survives_a_net_edit_on_the_sheet() {
    use copperweft_model::{Author, CopperLayer, Provenance, Track};
    let real = |millimetres: i64| copperweft_units::Nm::new(millimetres * 1_000_000);
    let project = with_circuit("sheet-locked");
    let mut app = App::open(Some(project.clone()), false);
    let before = pins_by_net(&app);
    let mut names = before.keys().filter(|name| *name != "GND");
    let (first, second) = (
        names.next().expect("a net").clone(),
        names.next().expect("a net").clone(),
    );
    let machine = Provenance::generated(Author::AutoRoute);
    let add = |app: &mut App, name: &str, y: i64, provenance: Provenance| {
        let (net, _) = app.board.netlist.find_by_name(name).expect("a net");
        app.board.tracks.insert(
            Track::segment(
                Point::new(real(0), real(y)),
                Point::new(real(2), real(y)),
                copperweft_units::Nm::new(200_000),
                CopperLayer(0),
            )
            .with_net(net)
            .with_provenance(provenance),
        )
    };
    let locked = add(&mut app, &first, 0, machine.clone().locked());
    let loose = add(&mut app, &first, 1, machine.clone());
    add(&mut app, &second, 2, machine.locked());

    let from = pin(before[&first].iter().next().expect("a pin"));
    let to = pin(before[&second].iter().next().expect("a pin"));
    app.connect_pins_on_sheet(&from, &to);
    assert!(app.status.contains("Cannot merge"), "{}", app.status);
    assert_eq!(pins_by_net(&app), before);

    app.disconnect_pin(&from);
    assert_eq!(net_name(&app, &from), None, "{}", app.status);
    assert!(
        app.board.tracks.get(loose).is_none(),
        "the loose track stayed"
    );
    let kept = app.board.tracks.get(locked).expect("the locked track went");
    assert!(kept.net.is_some());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Pressing a pin and Del takes it off its net; pressing a component and Del
/// takes it out of the circuit. Undoing puts the component back at its original
/// place on the schematic.
#[test]
fn delete_takes_a_pin_off_its_net_and_a_part_out_of_the_circuit() {
    let project = with_circuit("sheet-delete");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let before = pins_by_net(&app);

    // Pressing a pin selects it, and what it connects to is shown in the bottom bar
    let held = pin(before["GND"]
        .iter()
        .find(|name| name.starts_with("C1."))
        .expect("the GND side of C1"));
    {
        let spot = pin_on_screen(&app, &held);
        window.click(&mut app, spot);
    }
    assert_eq!(app.sheet.pin, Some(held.clone()), "{}", app.status);
    assert!(app.status.contains("GND"), "{}", app.status);
    window.key(&mut app, egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(net_name(&app, &held), None, "{}", app.status);
    assert_eq!(pins_by_net(&app)["GND"].len(), before["GND"].len() - 1);
    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(pins_by_net(&app), before);

    // Press a component and Del
    let place = sheet_at(&app, "R1");
    {
        let spot = on_screen(&app, "R1");
        window.click(&mut app, spot);
    }
    assert_eq!(app.sheet.selected, ["R1"], "{}", app.status);
    assert!(app.sheet.pin.is_none());
    window.key(&mut app, egui::Key::Delete, egui::Modifiers::NONE);
    assert!(
        app.board.component_by_reference("R1").is_none(),
        "{}",
        app.status
    );
    assert!(
        app.schematic.get("R1").is_none(),
        "the symbol is still there"
    );
    assert!(
        pins_by_net(&app)
            .values()
            .flatten()
            .all(|name| !name.starts_with("R1.")),
        "pins of the removed component are still in nets"
    );
    window.settle(&mut app);
    assert!(window.broken_shapes().is_empty());

    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert!(app.board.component_by_reference("R1").is_some());
    assert_eq!(
        sheet_at(&app, "R1"),
        place,
        "it did not go back to its original place"
    );
    assert_eq!(pins_by_net(&app), before);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("the copy destination");
    for entry in std::fs::read_dir(from).expect("the copy source") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("the file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("it copies");
        }
    }
}

/// ★ In the schematic's "Components" tab, a part from the library can be chosen
/// and added to the circuit. The added component appears on the schematic, is
/// lined up outside the board on the layout, and is still there after saving and
/// reopening.
#[test]
fn a_part_from_the_library_is_added_on_the_sheet() {
    let project = with_board("sheet-add");
    tool(&project, &["page", "go", "schematic"]);
    copy_tree(
        &example().join("library"),
        &project.parent().expect("the parent").join("library"),
    );
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let parts = app.board.components.len();

    assert!(window.click_text(&mut app, "Components"));
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(
        texts.contains("Add to the circuit from the library"),
        "{texts}"
    );
    let mpn = app
        .sheet
        .shelf
        .first()
        .expect("a part in the library")
        .mpn
        .clone();
    assert!(
        window.click_text(&mut app, &mpn),
        "{mpn} is not in the list"
    );
    assert!(window.click_text(&mut app, "Add to the schematic"));
    assert_eq!(app.board.components.len(), parts + 1, "{}", app.status);
    let added = app
        .sheet
        .selected
        .first()
        .expect("the added component is selected")
        .clone();
    assert!(
        app.schematic.get(&added).is_some(),
        "it is not shown on the schematic"
    );
    let on_board = |app: &App| {
        app.board
            .component_by_reference(&added)
            .map(|(_, component)| component.at)
    };
    let parked = on_board(&app).expect("it is on the board");
    assert_ne!(
        parked,
        Point::ORIGIN,
        "it was placed on the board (at the origin)"
    );
    window.settle(&mut app);
    assert!(window.broken_shapes().is_empty());

    // The added component's pins can be connected with the wire tool
    let loose = free_pins(&app)
        .into_iter()
        .find(|pin| pin.reference == added)
        .expect("a pin of the added component");
    let ground = pin(pins_by_net(&app)["GND"].iter().next().expect("GND"));
    app.connect_pins_on_sheet(&loose, &ground);
    assert_eq!(
        net_name(&app, &loose),
        Some("GND".to_owned()),
        "{}",
        app.status
    );

    app.save();
    let reopened = App::open(Some(project.clone()), false);
    assert!(reopened.board.component_by_reference(&added).is_some());
    assert!(reopened.schematic.get(&added).is_some());
    assert_eq!(net_name(&reopened, &loose), Some("GND".to_owned()));

    // Undoing removes it from the schematic too, and redoing puts it back in the
    // same place (both on the schematic and outside the board)
    let place = sheet_at(&app, &added);
    app.undo_told();
    app.undo_told();
    assert!(app.schematic.get(&added).is_none(), "{}", app.status);
    assert!(on_board(&app).is_none());
    app.redo_told();
    assert_eq!(sheet_at(&app, &added), place);
    assert_eq!(on_board(&app), Some(parked));
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ While looking at the schematic, only schematic things are shown at the side
/// and at the bottom.
///
/// If the board's tabs (Rules, Auto), the board check (DRC) or the grid toggle
/// were shown, pressing them would do nothing to the schematic.
#[test]
fn the_sheet_shows_only_what_works_on_the_sheet() {
    let project = with_board("sheet-chrome");
    tool(&project, &["page", "go", "schematic"]);
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let texts = window.texts();
    for gone in ["Rules", "Auto", "Snap", "Grid"] {
        assert!(
            !texts.iter().any(|text| text == gone),
            "{gone} is shown on the schematic"
        );
    }
    assert!(texts.join(" ").contains("Tool: Select"), "{texts:?}");

    // The Checks tab has only ERC. The tabs that do not fit on the row are
    // inside "…"; the board's tabs are not in there either
    assert!(window.click_text(&mut app, "…"), "{texts:?}");
    window.settle(&mut app);
    let texts = window.texts();
    for gone in ["Rules", "Auto"] {
        assert!(
            !texts.iter().any(|text| text.starts_with(gone)),
            "{gone} is shown on the schematic"
        );
    }
    assert!(window.click_text(&mut app, "Checks"), "{texts:?}");
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(texts.contains("ERC (circuit check)"), "{texts}");
    assert!(!texts.contains("DRC (copper check)"), "{texts}");

    // Pressing a component lets its value be changed in the "Selection" tab
    assert!(window.click_text(&mut app, "Selection"));
    {
        let spot = on_screen(&app, "R1");
        window.click(&mut app, spot);
    }
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(texts.contains("Component R1"), "{texts}");
    assert!(texts.contains("Remove from circuit"), "{texts}");
    app.set_part_value("R1", "4.7k");
    assert_eq!(
        app.board.component_by_reference("R1").expect("R1").1.value,
        "4.7k"
    );
    app.undo_told();
    assert_ne!(
        app.board.component_by_reference("R1").expect("R1").1.value,
        "4.7k"
    );

    // Going to the layout brings the board's tabs back
    window.key(&mut app, egui::Key::X, egui::Modifiers::NONE);
    window.settle(&mut app);
    let texts = window.texts();
    // "Rules" and "Auto" are inside the "…" if they do not fit
    assert!(window.click_text(&mut app, "…"), "{texts:?}");
    window.settle(&mut app);
    let texts = window.texts();
    assert!(
        texts.iter().any(|text| text == "Rules"),
        "Rules did not come back"
    );
    assert!(
        texts.iter().any(|text| text.starts_with("Auto")),
        "Auto did not come back"
    );
    assert!(window.broken_shapes().is_empty());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ When a connected net is not drawn as a wire, the status says that it is
/// connected and why it does not become a wire. When it is drawn as a wire,
/// nothing is added. **What is said and what is drawn do not disagree.**
#[test]
fn connecting_pins_says_why_no_wire_is_drawn() {
    let project = with_circuit("sheet-why");
    let mut app = App::open(Some(project.clone()), false);
    let free = free_pins(&app);
    app.connect_pins_on_sheet(&free[0], &free[1]);
    let name = net_name(&app, &free[0]).expect("it is connected");
    let drawing = app.drawing().clone();
    let wired = drawing.wires.iter().any(|wire| wire.net == name);
    let labelled = drawing.labels.iter().any(|label| label.net == name);
    assert!(wired || labelled, "neither a wire nor a label");
    assert_eq!(
        app.status.contains("no wire is drawn"),
        labelled,
        "{}",
        app.status
    );

    // Connecting to GND gives a symbol, not a wire. The status says why
    let ground = pins_by_net(&app)["GND"]
        .iter()
        .next()
        .map(|text| pin(text))
        .expect("GND");
    app.connect_pins_on_sheet(&free[2], &ground);
    assert!(app.status.contains("Power and GND are"), "{}", app.status);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ While the AI is working, neither wiring on the schematic, nor removing, nor
/// undoing has any effect.
#[test]
fn the_sheet_cannot_be_rewired_while_the_ai_works() {
    let project = with_circuit("sheet-lock");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let free = free_pins(&app);
    // One move before the lock (so that there is something to undo)
    app.connect_pins_on_sheet(&free[0], &free[1]);
    app.save();
    let before = pins_by_net(&app);

    app.ai.command_override = Some(fake_ai("exec sleep 60"));
    app.ai.instruction = "Tidy the schematic".to_owned();
    app.ai_start();
    assert!(app.locked(), "{}", app.status);
    app.sheet.tool = SheetTool::Wire;
    {
        let spot = pin_on_screen(&app, &free[2]);
        window.click(&mut app, spot);
    }
    {
        let spot = pin_on_screen(&app, &free[0]);
        window.click(&mut app, spot);
    }
    app.connect_pins_on_sheet(&free[2], &free[0]);
    app.disconnect_pin(&free[0]);
    app.remove_parts_from_circuit(&["R1".to_owned()]);
    app.undo_told();
    assert_eq!(
        pins_by_net(&app),
        before,
        "the circuit changed during the lock"
    );
    assert!(!app.is_modified(), "{}", app.status);

    app.ai_stop();
    app.ai_wait();
    assert!(!app.locked());
    app.connect_pins_on_sheet(&free[2], &free[0]);
    assert_eq!(net_name(&app, &free[2]), net_name(&app, &free[0]));
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Components added one after another are placed where they do not overlap.
///
/// If the place were fixed at the centre of the view, the second would sit right
/// on top of the first and hide it.
#[test]
fn parts_added_one_after_another_do_not_pile_up() {
    let project = with_circuit("sheet-spots");
    copy_tree(
        &example().join("library"),
        &project.parent().expect("the parent").join("library"),
    );
    let mut app = App::open(Some(project.clone()), false);
    let centre = sheet_at(&app, "U1");
    let mpn = app
        .open_library()
        .expect("the library")
        .parts()
        .first()
        .expect("a part")
        .mpn
        .clone();
    let first = app.add_part_to_circuit(&mpn, centre).expect("the first");
    let second = app.add_part_to_circuit(&mpn, centre).expect("the second");
    let spots = [centre, sheet_at(&app, &first), sheet_at(&app, &second)];
    for (index, spot) in spots.iter().enumerate() {
        for other in &spots[index + 1..] {
            let apart = (spot.x - other.x)
                .as_nm()
                .abs()
                .max((spot.y - other.y).as_nm().abs());
            assert!(apart >= 2_540_000, "they overlap: {spots:?}");
        }
    }
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ On the schematic too, "Selection" holds only what is selected, and things
/// about the whole schematic are under "Overview".
#[test]
fn the_sheet_selection_tab_shows_only_the_selection() {
    let project = with_circuit("sheet-tabs");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1440.0, 923.0);
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Selection"));
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(texts.contains("Nothing selected"), "{texts}");
    assert!(!texts.contains("Rearrange the schematic"), "{texts}");
    assert!(window.click_text(&mut app, "Overview"));
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(texts.contains("Rearrange the schematic"), "{texts}");
    assert!(texts.contains("What the circuit contains"), "{texts}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Moving or rotating a component on the schematic is undone with Cmd+Z and
/// redone with Cmd+Shift+Z.
///
/// The positions live outside the board, so they were not in the board's history
/// (a move could not be undone).
#[test]
fn moving_a_symbol_can_be_undone_and_redone() {
    let project = with_circuit("sheet-move-undo");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let undo = |window: &mut shot::Window, app: &mut App| {
        window.key(app, egui::Key::Z, egui::Modifiers::COMMAND);
    };
    let redo = |window: &mut shot::Window, app: &mut App| {
        window.key(
            app,
            egui::Key::Z,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        );
    };
    let turn = |app: &App| app.schematic.get("U1").expect("U1").rotation;

    // Grab and move → undo gives the original place, redo gives where it was moved to
    let home = sheet_at(&app, "U1");
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(120.0, 60.0));
    let moved = sheet_at(&app, "U1");
    assert_ne!(moved, home, "{}", app.status);
    assert_eq!(
        app.sheet.moves.len(),
        1,
        "from grabbing to letting go is one step"
    );
    undo(&mut window, &mut app);
    assert_eq!(sheet_at(&app, "U1"), home, "{}", app.status);
    assert!(app.status.contains("moving U1"), "{}", app.status);
    redo(&mut window, &mut app);
    assert_eq!(sheet_at(&app, "U1"), moved, "{}", app.status);

    // Rotating is one step too
    let upright = turn(&app);
    window.key(&mut app, egui::Key::R, egui::Modifiers::NONE);
    assert_ne!(turn(&app), upright);
    undo(&mut window, &mut app);
    assert_eq!(turn(&app), upright, "{}", app.status);
    assert_eq!(
        sheet_at(&app, "U1"),
        moved,
        "undoing the rotation also undid the position"
    );

    // Mixed with circuit edits, things are undone in the order they were done:
    // move → connect → move
    let free = free_pins(&app);
    let nets = app.board.netlist.len();
    undo(&mut window, &mut app); // undo the first move as well, to start clean
    assert_eq!(sheet_at(&app, "U1"), home);
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(80.0, 0.0));
    let first = sheet_at(&app, "U1");
    app.connect_pins_on_sheet(&free[0], &free[1]);
    assert_eq!(app.board.netlist.len(), nets + 1, "{}", app.status);
    window.settle(&mut app);
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(0.0, 80.0));
    let second = sheet_at(&app, "U1");
    assert_ne!(second, first);

    undo(&mut window, &mut app);
    assert_eq!(
        sheet_at(&app, "U1"),
        first,
        "the second move is undone first"
    );
    assert_eq!(app.board.netlist.len(), nets + 1);
    undo(&mut window, &mut app);
    assert_eq!(
        app.board.netlist.len(),
        nets,
        "next, the connection is undone"
    );
    assert_eq!(sheet_at(&app, "U1"), first);
    undo(&mut window, &mut app);
    assert_eq!(sheet_at(&app, "U1"), home, "last, the first move is undone");
    // Redo follows the order things were done in, too
    redo(&mut window, &mut app);
    assert_eq!(sheet_at(&app, "U1"), first);
    assert_eq!(app.board.netlist.len(), nets);
    redo(&mut window, &mut app);
    assert_eq!(app.board.netlist.len(), nets + 1);
    redo(&mut window, &mut app);
    assert_eq!(sheet_at(&app, "U1"), second);

    // After undoing, a new move means what was undone can no longer be redone
    undo(&mut window, &mut app);
    undo(&mut window, &mut app);
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(-60.0, 0.0));
    let third = sheet_at(&app, "U1");
    redo(&mut window, &mut app);
    assert_eq!(sheet_at(&app, "U1"), third, "{}", app.status);
    assert_eq!(
        app.board.netlist.len(),
        nets,
        "the \"connect\" that should have been discarded came back"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}
