//! The 3D preview, operated **in the order a person presses things**.
//!
//! What the model is made of and how it is drawn is pinned down in
//! `copperweft-solid`. Here it is the seam with the window: that the tab
//! opens it, that the picture really is on the screen (the frame is turned
//! into pixels and the pixels are looked at), that the mouse turns the board
//! and never edits it, and that the picture follows the board.

use super::shot::Window;
use super::*;

fn opened() -> (Window, App) {
    let mut window = Window::new(1440.0, 900.0);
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

/// The colour of the pixel at a point of the window.
fn pixel(picture: &(usize, usize, Vec<u8>), at: egui::Pos2) -> [u8; 3] {
    let (width, _, rgb) = picture;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a point inside the window"
    )]
    let index = (at.y as usize * width + at.x as usize) * 3;
    [rgb[index], rgb[index + 1], rgb[index + 2]]
}

/// Solder mask: clearly more green than red or blue.
fn is_mask(color: [u8; 3]) -> bool {
    let [r, g, b] = color.map(i32::from);
    g > r + 30 && g > b + 20
}

/// How many pixels of the canvas satisfy `wanted`, out of how many.
fn share_of_canvas(window: &Window, app: &App, wanted: impl Fn([u8; 3]) -> bool) -> f64 {
    let picture = window.rasterize();
    let canvas = app.canvas_rect.shrink(2.0);
    let (mut hits, mut all) = (0u32, 0u32);
    let mut y = canvas.min.y;
    while y < canvas.max.y {
        let mut x = canvas.min.x;
        while x < canvas.max.x {
            all += 1;
            hits += u32::from(wanted(pixel(&picture, egui::pos2(x, y))));
            x += 2.0;
        }
        y += 2.0;
    }
    f64::from(hits) / f64::from(all.max(1))
}

fn command(key: egui::Key) -> (egui::Key, egui::Modifiers) {
    (key, egui::Modifiers::COMMAND)
}

/// ★ Pressing "3D" puts the board on the screen as an object: the middle of
/// the canvas is solder mask, and the corner is the space around the board.
#[test]
fn pressing_3d_shows_the_board_and_pressing_layout_goes_back() {
    let (mut window, mut app) = opened();
    press(&mut window, &mut app, "3D");
    assert!(app.view3d.on);
    assert_eq!(app.workflow.page, crate::design::Page::Layout);
    assert!(app.view3d.triangles() > 100, "the model is empty");
    assert_eq!(app.status, "Page: 3D");

    let picture = window.rasterize();
    let canvas = app.canvas_rect;
    let middle = pixel(&picture, canvas.center());
    assert!(is_mask(middle), "the middle of the canvas is {middle:?}");
    let corner = pixel(&picture, canvas.right_bottom() - egui::vec2(30.0, 60.0));
    assert_eq!(corner, crate::view3d::BACKGROUND);
    let board = share_of_canvas(&window, &app, is_mask);
    assert!(
        (0.05..0.6).contains(&board),
        "the board covers {board} of the canvas"
    );

    press(&mut window, &mut app, "Layout");
    assert!(!app.view3d.on);
    assert_eq!(app.status, "Page: Layout");
    // The layout's canvas is back: no solder mask anywhere
    assert!(share_of_canvas(&window, &app, is_mask) < 0.01);
}

/// ★ The mouse moves the camera. It does not move, select or draw anything.
#[test]
fn turning_the_board_changes_the_view_and_not_the_design() {
    let (mut window, mut app) = opened();
    press(&mut window, &mut app, "3D");
    let before = app.board.clone();
    let edits = app.editor.edits();
    let first = app.view3d.camera().expect("a camera");
    let middle = app.canvas_rect.center();

    window.drag(&mut app, middle, middle + egui::vec2(120.0, -60.0));
    window.settle(&mut app);
    let turned = app.view3d.camera().expect("a camera");
    assert!(
        turned.yaw < first.yaw,
        "dragging right did not turn the board"
    );
    assert!(turned.pitch < first.pitch, "dragging up did not tilt it");
    assert_eq!(turned.distance, first.distance);

    // Neither does a press on its own, with either button
    window.click(&mut app, middle);
    window.right_click(&mut app, middle);
    window.settle(&mut app);

    assert_eq!(app.board, before, "the design changed");
    assert_eq!(app.editor.edits(), edits);
    assert!(app.editor.selection().is_empty());

    // The buttons over the picture jump to the two faces
    press(&mut window, &mut app, "Bottom");
    let below = app.view3d.camera().expect("a camera");
    assert!((below.pitch + core::f64::consts::FRAC_PI_2).abs() < 1e-9);
    // Seen from below, what is seen is still the board
    assert!(share_of_canvas(&window, &app, is_mask) > 0.05);
    press(&mut window, &mut app, "Top");
    let above = app.view3d.camera().expect("a camera");
    assert!((above.pitch - core::f64::consts::FRAC_PI_2).abs() < 1e-9);
}

/// ★ The layout's keys do nothing while the board on screen is the 3D one:
/// Delete does not remove a selected component nobody can see.
#[test]
fn the_layouts_keys_do_not_edit_while_the_preview_is_shown() {
    let (mut window, mut app) = opened();
    let (id, _) = app.board.component_by_reference("R1").expect("R1");
    app.editor
        .selection_mut()
        .set(copperweft_edit::ObjectRef::Component(id));
    press(&mut window, &mut app, "3D");
    let before = app.board.clone();
    for key in [
        egui::Key::Delete,
        egui::Key::Backspace,
        egui::Key::R,
        egui::Key::B,
        egui::Key::W,
        egui::Key::Z,
    ] {
        window.key(&mut app, key, egui::Modifiers::default());
    }
    assert_eq!(app.board, before);
    assert_eq!(app.editor.tool(), Tool::Select);
    assert!(app.view3d.on);
}

/// ★ The picture is of the board as it is now: undo in the preview brings
/// a deleted component back into it.
#[test]
fn the_preview_follows_the_board() {
    let (mut window, mut app) = opened();
    press(&mut window, &mut app, "3D");
    let whole = app.view3d.triangles();

    let (id, _) = app.board.component_by_reference("R1").expect("R1");
    app.editor
        .selection_mut()
        .set(copperweft_edit::ObjectRef::Component(id));
    app.delete_selected();
    window.settle(&mut app);
    let without = app.view3d.triangles();
    assert!(without < whole, "{without} triangles, {whole} before");

    let (key, modifiers) = command(egui::Key::Z);
    window.key(&mut app, key, modifiers);
    window.settle(&mut app);
    assert!(app.board.component_by_reference("R1").is_some());
    assert_eq!(app.view3d.triangles(), whole);
}

/// X goes to the other page as it does from the layout, and Escape closes
/// the preview.
#[test]
fn x_and_escape_leave_the_preview() {
    let (mut window, mut app) = opened();
    press(&mut window, &mut app, "3D");
    window.key(&mut app, egui::Key::Escape, egui::Modifiers::default());
    assert!(!app.view3d.on);
    assert_eq!(app.workflow.page, crate::design::Page::Layout);

    press(&mut window, &mut app, "3D");
    window.key(&mut app, egui::Key::X, egui::Modifiers::default());
    assert!(!app.view3d.on);
    assert_eq!(app.workflow.page, crate::design::Page::Schematic);

    // From the schematic the preview opens over the layout
    press(&mut window, &mut app, "3D");
    assert!(app.view3d.on);
    assert_eq!(app.workflow.page, crate::design::Page::Layout);
}

/// A board with no outline has nothing to stand on: the preview says what to
/// do, and does not show copper floating in the air.
#[test]
fn a_board_with_no_outline_says_what_to_draw() {
    let (mut window, mut app) = opened();
    app.board.outline.clear();
    app.view3d.forget();
    press(&mut window, &mut app, "3D");
    assert_eq!(app.view3d.triangles(), 0);
    let texts = window.texts().join(" | ");
    assert!(texts.contains("Draw the board outline"), "{texts}");
}

/// A colour no part of a board has: the box the tests stand on a footprint.
fn is_magenta(color: [u8; 3]) -> bool {
    let [r, g, b] = color.map(i32::from);
    r > g + 60 && b > g + 60
}

/// ★ A part whose footprint refers to a 3D model is drawn from that model,
/// and a reference that leads nowhere leaves the part as it was drawn before.
#[test]
fn a_part_is_drawn_from_the_model_its_footprint_refers_to() {
    use copperweft_model::ModelRef;

    let directory =
        std::env::temp_dir().join(format!("copperweft-app-3d-models-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a directory");
    // A magenta box 3 mm tall, far bigger than any part on the board
    std::fs::write(
        directory.join("box.step"),
        copperweft_solid::step::box_text([3.0, 3.0, 3.0], [1.0, 0.0, 1.0]),
    )
    .expect("the file");

    let (mut window, mut app) = opened();
    assert!(!app.board.components.is_empty(), "the board has no parts");
    press(&mut window, &mut app, "3D");
    let guessed = app.view3d.triangles();
    let (tally, problems) = app.view3d.parts();
    assert_eq!(tally.from_files, 0);
    assert_eq!(tally.guessed, app.board.components.len());
    assert!(problems.is_empty());
    assert!(share_of_canvas(&window, &app, is_magenta) < 1e-9);

    // Every footprint now refers to the box, by a path from the library
    let written = "${KICAD10_3DMODEL_DIR}/box.step";
    for (_, footprint) in app.board.footprints.iter_mut() {
        footprint.models = vec![ModelRef::new(written)];
    }
    // … which is not on this machine: the parts are drawn as before
    app.view3d.use_shapes(copperweft_solid::Shapes::new());
    window.settle(&mut app);
    assert_eq!(app.view3d.triangles(), guessed);
    let (tally, problems) = app.view3d.parts();
    assert_eq!(tally.from_files, 0);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].0, written);

    // … and now it is
    app.view3d
        .use_shapes(copperweft_solid::Shapes::new().with_library(&directory));
    window.settle(&mut app);
    let (tally, problems) = app.view3d.parts();
    assert_eq!(tally.from_files, app.board.components.len());
    assert_eq!(tally.guessed, 0);
    assert!(problems.is_empty());
    let boxes = share_of_canvas(&window, &app, is_magenta);
    assert!(boxes > 0.001, "the boxes cover {boxes} of the canvas");
    let _ = std::fs::remove_dir_all(directory);
}
