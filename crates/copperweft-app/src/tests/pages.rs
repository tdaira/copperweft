//! The schematic page and the layout page of one window: walking between them,
//! what comes along (the selection, the log), and what each page shows around
//! the canvas.

use super::example::*;
use super::*;
use crate::design::Page;

/// The log is saved. It does not disappear even when a tool changes the page
/// shown first.
#[test]
fn the_log_survives_saving_and_the_tools() {
    let project = with_circuit("workflow");
    let mut app = App::open(Some(project.clone()), false);
    app.workflow.note("human", "fix the value");
    app.extra_edits += 1;
    app.save();
    tool(&project, &["page", "go", "layout"]);

    let reopened = App::open(Some(project), false);
    assert_eq!(reopened.workflow.page, Page::Layout);
    assert!(
        reopened
            .workflow
            .log
            .iter()
            .any(|entry| entry.who == "human" && entry.text == "fix the value"),
        "{:?}",
        reopened.workflow.log
    );
}

/// A log written before the window's own notes had a kind still loads: its
/// lines are plain text, and are shown as they were written.
#[test]
fn a_log_from_before_notes_still_loads() {
    let project = with_circuit("workflow-old");
    std::fs::write(
        project.join("workflow.json"),
        r#"{"page": "layout", "log": [
            {"page": "schematic", "who": "human", "text": "fix the value"},
            {"page": "layout", "who": "tool", "text": "an old sentence"}
        ]}"#,
    )
    .expect("the old log");
    let app = App::open(Some(project), false);
    assert_eq!(app.workflow.page, Page::Layout);
    assert_eq!(app.workflow.log.len(), 2);
    assert_eq!(app.workflow.log[1].note, None);
    assert_eq!(app.workflow.log[1].shown(), "an old sentence");
}

/// ★ Switching pages does not change the design (it does not become unsaved).
#[test]
fn switching_pages_is_not_an_edit() {
    let project = with_circuit("switch");
    let mut app = App::open(Some(project.clone()), false);
    app.go_to_page(Page::Layout);
    app.go_to_page(Page::Schematic);
    assert!(!app.is_modified(), "{}", app.status);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// A board with no schematic (one that was only imported) opens on the layout page.
#[test]
fn a_board_without_a_sheet_opens_on_the_board() {
    let app = App::with(Board::new(), None, String::new());
    assert_eq!(app.workflow.page, Page::Layout);
}

/// ★ You can go back and forth between the schematic and the layout, and the
/// selected component is still selected on the page you move to.
///
/// On the schematic, pressing a component selects it, and the number of board
/// violations (DRC) is not shown — it would look like an error in the circuit.
/// The tabs carry no counts: the 3D tab stays where it is whatever is left to
/// do on the board.
#[test]
fn the_two_pages_are_walked_between_and_the_selection_comes_along() {
    let project = with_board("window");
    tool(&project, &["page", "go", "schematic"]);
    let mut app = App::open(Some(project), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(texts.contains("Schematic"), "{texts}");
    assert!(
        !texts.contains("DRC "),
        "the schematic page shows the board's violations"
    );
    // This board has work left on it, and the tabs still say nothing of it
    let left = app.work_left();
    assert!(left.to_place > 0 || left.to_route.unwrap_or(0) > 0);
    for count in ["Unplaced ", "Unrouted "] {
        assert!(!texts.contains(count), "a count beside the tabs: {texts}");
    }

    // Pressing the middle of U1's body selects it
    let instance = app.schematic.get("U1").expect("U1").clone();
    let view = copperweft_view::Viewport::new(
        f64::from(app.canvas_rect.width()),
        f64::from(app.canvas_rect.height()),
    );
    let at = app.sheet.camera.to_screen(instance.at, view);
    let spot = egui::pos2(
        app.canvas_rect.min.x + narrow(at.x),
        app.canvas_rect.min.y + narrow(at.y),
    );
    window.click(&mut app, spot);
    assert_eq!(app.sheet.selected, vec!["U1".to_owned()], "{}", app.status);

    // To the layout by its tab. The board checks appear, and U1 is selected
    assert!(window.click_text(&mut app, "Layout"));
    assert_eq!(app.workflow.page, Page::Layout, "{}", app.status);
    window.settle(&mut app);
    assert!(window.texts().join(" ").contains("DRC "));
    assert_eq!(
        app.selected_part().map(|part| part.reference.clone()),
        Some("U1".to_owned())
    );
    let turned = app.selected_part().expect("U1").rotation;

    // Select another component on the board and go back to the schematic with
    // X: that one is selected
    let (id, _) = app.board.component_by_reference("U2").expect("U2");
    app.editor
        .selection_mut()
        .set(copperweft_edit::ObjectRef::Component(id));
    window.key(&mut app, egui::Key::X, egui::Modifiers::NONE);
    assert_eq!(app.workflow.page, Page::Schematic);
    assert_eq!(app.sheet.selected, vec!["U2".to_owned()]);

    // **While looking at the schematic, the board tools' keys do not act on the
    // board** (a component you cannot see would rotate). Del is a schematic key —
    // it removes the selected component from the circuit (checked in another test)
    window.key(&mut app, egui::Key::R, egui::Modifiers::NONE);
    let (_, on_board) = app
        .board
        .component_by_reference("U2")
        .expect("U2 disappeared");
    assert_eq!(
        on_board.rotation,
        App::open(app.path.clone(), false)
            .board
            .component_by_reference("U2")
            .expect("U2")
            .1
            .rotation
    );
    let (_, u1) = app.board.component_by_reference("U1").expect("U1");
    assert_eq!(u1.rotation, turned);
    assert!(window.broken_shapes().is_empty());
    if std::env::var_os("CW_SHOT").is_some() {
        println!("{}", window.save("pages").display());
    }
}

/// ★ Neither selecting a component nor opening the "Components" tab widens the
/// right panel.
///
/// When a row of fields and buttons overflows, the panel grows a little every
/// frame until it reaches its maximum width, and the drawing shifts by that
/// much. A few frames are not enough to notice, so this runs for a long time
/// and compares the widths.
#[test]
fn the_side_panel_does_not_creep_wider() {
    let project = with_circuit("panel-width");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1440.0, 923.0);
    window.settle(&mut app);
    let width = app.canvas_rect.width();
    let settle_long = |window: &mut shot::Window, app: &mut App| {
        for _ in 0..40 {
            window.settle(app);
        }
    };

    assert!(window.click_text(&mut app, "Selection"));
    {
        let spot = on_screen(&app, "R2");
        window.click(&mut app, spot);
    }
    assert_eq!(app.sheet.selected, ["R2"], "{}", app.status);
    settle_long(&mut window, &mut app);
    assert!(window.texts().join(" ").contains("Change value"));
    assert_eq!(
        app.canvas_rect.width(),
        width,
        "selecting a component widened the panel"
    );

    assert!(window.click_text(&mut app, "Components"));
    settle_long(&mut window, &mut app);
    assert!(window.texts().join(" ").contains("Import a KiCad part"));
    assert_eq!(
        app.canvas_rect.width(),
        width,
        "the Components tab widened the panel"
    );

    // On the layout the tab carries the number of violations (the components are
    // piled on the origin, so there are several hundred). Even when the row does
    // not fit, the tabs go behind "…" and the panel does not widen
    window.key(&mut app, egui::Key::X, egui::Modifiers::NONE);
    assert_eq!(app.workflow.page, Page::Layout);
    settle_long(&mut window, &mut app);
    assert!(
        app.drc.marks.len() >= 100,
        "too few violations for this to be a test: {}",
        app.drc.marks.len()
    );
    assert_eq!(
        app.canvas_rect.width(),
        width,
        "the layout page widened the panel"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Switching pages brings along the component shown in the right panel.
///
/// What the destination page had selected does not survive: after reselecting on
/// one side and switching pages, the right panel shows the new selection, not the
/// pin or component selected there before.
#[test]
fn the_selected_part_follows_across_pages() {
    let project = with_circuit("select-follows");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1440.0, 923.0);
    app.tab = crate::inspector::Tab::Design;
    let shown = |window: &mut shot::Window, app: &mut App| {
        window.settle(app);
        window.texts().join(" ")
    };
    let component = |app: &App, reference: &str| {
        let id = app
            .board
            .component_by_reference(reference)
            .map(|(id, _)| id)
            .expect("a component");
        copperweft_edit::ObjectRef::Component(id)
    };

    // R1 and one of its pins are selected on the schematic → R1 on the board too
    app.sheet.selected = vec!["R1".to_owned()];
    app.sheet.pin = Some(pin("R1.1"));
    app.go_to_page(Page::Layout);
    assert!(app.editor.selection().contains(component(&app, "R1")));
    assert!(shown(&mut window, &mut app).contains("Component R1"));

    // Reselect U1 on the board → U1 on the schematic too. The earlier pin is not shown
    let u1 = component(&app, "U1");
    app.editor.selection_mut().set(u1);
    app.go_to_page(Page::Schematic);
    assert_eq!(app.sheet.selected, ["U1"]);
    assert_eq!(app.sheet.pin, None);
    let texts = shown(&mut window, &mut app);
    assert!(texts.contains("Component U1"), "{texts}");
    assert!(!texts.contains("Pin R1.1"), "{texts}");

    // Clear the selection on the board → cleared on the schematic too
    app.go_to_page(Page::Layout);
    app.editor.selection_mut().clear();
    app.go_to_page(Page::Schematic);
    assert!(app.sheet.selected.is_empty());
    assert!(shown(&mut window, &mut app).contains("Nothing selected"));

    // Select only a pin on the schematic → on the board, that pin's component
    app.sheet.pin = Some(pin("R2.1"));
    app.go_to_page(Page::Layout);
    assert!(app.editor.selection().contains(component(&app, "R2")));
    // Going back, the pin of the same component is still selected
    app.go_to_page(Page::Schematic);
    assert_eq!(app.sheet.pin, Some(pin("R2.1")));
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ The right panel's tabs fit on one row, and the ones that do not fit can be
/// chosen from "…".
///
/// A board before the components are placed has several hundred violations, and
/// with a count attached, as in "Checks 875", the row of tabs becomes longer
/// than the panel. Wrapping would drop just the last tab to a second row.
#[test]
fn inspector_tabs_stay_on_one_row_and_the_rest_hide_behind_more() {
    let project = with_circuit("tabs-one-row");
    let mut app = App::open(Some(project.clone()), false);
    app.go_to_page(Page::Layout);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let row = |window: &shot::Window, text: &str| window.find(text).map(|at| at.y);
    let first = row(&window, "Selection").expect("Selection");
    assert!(
        window.find("Auto").is_none(),
        "everything is lined up although it is narrow"
    );
    // The centre of a label's visible glyphs depends on its letters (a "p"
    // reaches below the line), so labels on one row differ by a pixel or two.
    // Another row would be a whole line height away
    for name in ["Overview", "Components"] {
        let y = row(&window, name).expect(name);
        assert!((y - first).abs() < 4.0, "{name} is on another row");
    }
    assert!(window.click_text(&mut app, "…"));
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Auto"));
    window.settle(&mut app);
    assert_eq!(app.tab, crate::inspector::Tab::Auto);
    let y = row(&window, "Auto").expect("the selected tab is not shown in the row");
    assert!((y - first).abs() < 4.0);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ What is left to place is counted in the top bar's corner on the layout
/// page, beside what is left to route — and not beside the tabs, where a
/// count that comes and goes would move the 3D tab.
#[test]
fn the_unplaced_count_is_in_the_corner_of_the_layout_page() {
    let project = with_circuit("unplaced-count");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let unplaced = app.work_left().to_place;
    assert!(unplaced > 0, "the fixture has nothing left to place");

    // The schematic page says nothing about the board
    assert_eq!(app.workflow.page, Page::Schematic);
    let texts = window.texts().join(" | ");
    assert!(!texts.contains("Unplaced "), "{texts}");

    assert!(window.click_text(&mut app, "Layout"));
    window.settle(&mut app);
    let texts = window.texts();
    let wanted = format!("Unplaced {unplaced}");
    assert!(texts.contains(&wanted), "{wanted} is not shown: {texts:?}");
    // The chip is in the corner: right of the middle, and above the tabs
    let chip = window.find(&wanted).expect("the chip");
    let tab = window.find("3D").expect("the 3D tab");
    assert!(chip.x > 800.0 && chip.y < tab.y, "{chip:?} / {tab:?}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}
