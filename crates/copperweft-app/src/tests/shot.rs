//! **Takes pictures of the screen** without opening a window.
//!
//! How the window looks can be checked without a person opening it and looking: egui
//! only turns input into a list of triangles, so painting those ourselves needs neither a
//! window nor a GPU. Raw input (mouse, keys, text) is fed in to operate it, and the screen at
//! each point is turned into an image.
//!
//! ```sh
//! cargo test -p copperweft-app shots -- --ignored --nocapture
//! ```
//!
//! The pictures are written as BMP to `target/shots/` (changeable with `COPPERWEFT_SHOTS`).
//! The images are not compared: glyphs differ between operating systems. **A tool for people
//! (and the AI) to look with.**

use std::path::PathBuf;

use super::*;
pub(crate) use crate::headless::Window;
use crate::headless::bmp;

impl Window {
    pub(crate) fn move_to(&mut self, app: &mut App, at: egui::Pos2) {
        self.pointer = at;
        self.frame(app, vec![egui::Event::PointerMoved(at)]);
    }

    fn button(&mut self, app: &mut App, button: egui::PointerButton, pressed: bool) {
        self.frame(
            app,
            vec![egui::Event::PointerButton {
                pos: self.pointer,
                button,
                pressed,
                modifiers: egui::Modifiers::default(),
            }],
        );
    }

    pub(crate) fn click(&mut self, app: &mut App, at: egui::Pos2) {
        self.move_to(app, at);
        self.button(app, egui::PointerButton::Primary, true);
        self.button(app, egui::PointerButton::Primary, false);
        self.frame(app, Vec::new());
    }

    /// Right click.
    pub(crate) fn right_click(&mut self, app: &mut App, at: egui::Pos2) {
        self.move_to(app, at);
        self.button(app, egui::PointerButton::Secondary, true);
        self.button(app, egui::PointerButton::Secondary, false);
        self.frame(app, Vec::new());
    }

    /// Presses, slides by `slip`, then releases. A click by a human hand.
    pub(crate) fn slipping_click(&mut self, app: &mut App, at: egui::Pos2, slip: egui::Vec2) {
        self.move_to(app, at);
        self.button(app, egui::PointerButton::Primary, true);
        self.move_to(app, at + slip * 0.5);
        self.move_to(app, at + slip);
        self.button(app, egui::PointerButton::Primary, false);
        self.frame(app, Vec::new());
    }

    pub(crate) fn drag(&mut self, app: &mut App, from: egui::Pos2, to: egui::Pos2) {
        self.move_to(app, from);
        self.button(app, egui::PointerButton::Primary, true);
        for step in 1..=8 {
            #[allow(clippy::cast_precision_loss, reason = "interpolation in 8 steps")]
            let t = step as f32 / 8.0;
            self.move_to(app, from + (to - from) * t);
        }
        self.button(app, egui::PointerButton::Primary, false);
        self.frame(app, Vec::new());
    }

    pub(crate) fn key(&mut self, app: &mut App, key: egui::Key, modifiers: egui::Modifiers) {
        self.frame(
            app,
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
        );
        self.frame(
            app,
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            }],
        );
    }

    /// Types text. **As in the real window, both the key and the character arrive.**
    pub(crate) fn type_text(&mut self, app: &mut App, text: &str) {
        for ch in text.chars() {
            let mut events = Vec::new();
            if let Some(key) = egui::Key::from_name(&ch.to_ascii_uppercase().to_string()) {
                events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                });
            }
            events.push(egui::Event::Text(ch.to_string()));
            self.frame(app, events);
        }
    }

    /// Searches the text shown on screen and returns the centre of the match.
    ///
    /// So that "press this button" is not hard-coded as coordinates.
    ///
    /// **Exactly matching text is looked for first.** So that pressing the tab called
    /// "Selection" does not hit a display reading "Selection 0". If there is none, text that
    /// contains it is looked for.
    pub(crate) fn find(&self, text: &str) -> Option<egui::Pos2> {
        let found = self.find_all(text);
        found
            .iter()
            .find(|(_, exact)| *exact)
            .or(found.first())
            .map(|(at, _)| *at)
    }

    /// The text containing `shown` on the row of `label`, to its right: the field beside a
    /// name.
    ///
    /// **Two fields can show the same value** (both fabrication minimums are 0.127mm), and
    /// [`Self::find`] would give the first whichever was meant.
    pub(crate) fn find_beside(&self, label: &str, shown: &str) -> Option<egui::Pos2> {
        let name = self.find(label)?;
        self.find_all(shown)
            .into_iter()
            .map(|(at, _)| at)
            .filter(|at| (at.y - name.y).abs() < 8.0 && at.x > name.x)
            .min_by(|a, b| a.x.total_cmp(&b.x))
    }

    /// The centre of everything that contains the text, and whether it matches exactly. In
    /// drawing order.
    fn find_all(&self, text: &str) -> Vec<(egui::Pos2, bool)> {
        fn walk(
            shape: &egui::Shape,
            clip: egui::Rect,
            text: &str,
            out: &mut Vec<(egui::Pos2, bool)>,
        ) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, clip, text, out);
                    }
                }
                egui::Shape::Text(shape) => {
                    let rect = shape.visual_bounding_rect();
                    let shown = shape.galley.text();
                    if shown.contains(text) && clip.contains(rect.center()) {
                        out.push((rect.center(), shown == text));
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &self.shapes {
            walk(&clipped.shape, clipped.clip_rect, text, &mut out);
        }
        out
    }

    /// Finds the text and presses it. `false` if it is not there.
    pub(crate) fn click_text(&mut self, app: &mut App, text: &str) -> bool {
        match self.find(text) {
            Some(at) => {
                self.click(app, at);
                true
            }
            None => false,
        }
    }

    /// Examines one by one, and returns, the shapes whose coordinates stop being numbers once
    /// turned into triangles.
    pub(crate) fn broken_shapes(&self) -> Vec<String> {
        fn flatten(
            shape: &egui::Shape,
            clip: egui::Rect,
            out: &mut Vec<egui::epaint::ClippedShape>,
        ) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, clip, out)),
                other => out.push(egui::epaint::ClippedShape {
                    clip_rect: clip,
                    shape: other.clone(),
                }),
            }
        }
        let mut singles = Vec::new();
        for clipped in &self.shapes {
            flatten(&clipped.shape, clipped.clip_rect, &mut singles);
        }
        let mut out = Vec::new();
        for single in singles {
            let text = format!("{:?}", single.shape);
            let bad = self
                .ctx
                .tessellate(vec![single], self.pixels_per_point)
                .iter()
                .any(|piece| match &piece.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => mesh
                        .vertices
                        .iter()
                        .any(|v| !v.pos.x.is_finite() || !v.pos.y.is_finite()),
                    egui::epaint::Primitive::Callback(_) => false,
                });
            if bad {
                out.push(text.chars().take(700).collect());
            }
        }
        out
    }

    /// All the text currently on screen.
    pub(crate) fn texts(&self) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
                egui::Shape::Text(shape) => out.push(shape.galley.text().to_string()),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &self.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    /// Turns the last frame into a picture and writes it out.
    pub(crate) fn save(&self, name: &str) -> PathBuf {
        let dir = std::env::var_os("COPPERWEFT_SHOTS").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/shots"),
            PathBuf::from,
        );
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{name}.bmp"));
        let (w, h, rgb) = self.rasterize();
        let _ = std::fs::write(&path, bmp(w, h, &rgb));
        println!("  picture: {}", path.display());
        path
    }
}

/// A point on the board → its position in the window.
fn at(app: &App, x: &str, y: &str) -> egui::Pos2 {
    app.screen_of(pt(x, y))
}

/// **Goes through the window once and takes pictures.** Tools, tabs, checks, up to autorouting,
/// in the order a person presses them.
///
/// Whatever could not be pressed (text not found) is recorded and fails together at the end.
#[test]
#[ignore = "writes out pictures. A tool for people to look with"]
fn shots() {
    let none = egui::Modifiers::default();
    let mut missing: Vec<String> = Vec::new();
    let mut window = Window::new(1440.0, 900.0);
    let mut app = App::open(None, true);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);
    window.save("01-open");

    let mut press = |window: &mut Window, app: &mut App, text: &str| {
        if !window.click_text(app, text) {
            // A tab that does not fit on the row is put away under "…".
            let opened = window.click_text(app, "…");
            window.settle(app);
            if !(opened && window.click_text(app, text)) {
                missing.push(text.to_string());
            }
        }
        window.settle(app);
    };

    // --- Create a net and connect pads
    press(&mut window, &mut app, "Nets");
    let field = window.find("Name (e.g. GND)").expect("the net name field");
    window.click(&mut app, field);
    window.type_text(&mut app, "SIG");
    assert_eq!(
        app.editor.tool(),
        Tool::Select,
        "text typed into the field changed the tool"
    );
    assert_eq!(app.new_net, "SIG");
    press(&mut window, &mut app, "Create");
    for (x, y, name) in [("-3.25", "3", "R1.2"), ("6", "3.81", "J1.1")] {
        let pad = at(&app, x, y);
        window.click(&mut app, pad);
        window.settle(&mut app);
        press(
            &mut window,
            &mut app,
            &format!("Connect {name} to this net"),
        );
    }
    assert!(
        window.find("Set role").is_some(),
        "the role field is not shown"
    );
    window.save("02-nets");

    // --- Routing: R1.2 → bend → J1.1
    window.key(&mut app, egui::Key::W, none);
    let from = at(&app, "-3.25", "3");
    window.click(&mut app, from);
    let bend = at(&app, "2", "3");
    window.click(&mut app, bend);
    let over = at(&app, "4", "3.4");
    window.move_to(&mut app, over);
    window.settle(&mut app);
    window.save("03-routing");
    let to = at(&app, "6", "3.81");
    window.click(&mut app, to);
    window.key(&mut app, egui::Key::Enter, none);
    window.settle(&mut app);
    assert_eq!(app.board.tracks.len(), 1, "the track was not routed");

    // --- Components: build from the library and place
    press(&mut window, &mut app, "Components");
    press(&mut window, &mut app, "SOIC-8");
    press(
        &mut window,
        &mut app,
        "Build and place at the centre of the view",
    );
    assert_eq!(
        app.board.components.len(),
        5,
        "the component was not placed"
    );
    // The U1 just placed is selected. Grab pad 1 and pull it to the free top right.
    let grab = app
        .selected_part()
        .expect("the placed component is not selected")
        .at;
    let grab = app.screen_of(copperweft_geom::Point::new(
        grab.x - mmv("2.7"),
        grab.y + mmv("1.905"),
    ));
    let drop = grab + egui::vec2(70.0, -330.0);
    window.move_to(&mut app, grab);
    window.frame(
        &mut app,
        vec![egui::Event::PointerButton {
            pos: grab,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: none,
        }],
    );
    for step in 1..=6u8 {
        window.move_to(&mut app, grab + (drop - grab) * (f32::from(step) / 8.0));
    }
    window.settle(&mut app);
    // Before releasing: the frame for the destination is shown
    window.save("04-dragging");
    window.drag(&mut app, grab + (drop - grab) * 0.75, drop);
    window.settle(&mut app);
    window.save("04-parts");

    // --- Selection tab: value and part number
    press(&mut window, &mut app, "Selection");
    window.save("05-selected");

    // --- Zone: enclose it and connect it to a net
    window.key(&mut app, egui::Key::Z, none);
    for (x, y) in [("-9", "-7"), ("9", "-7"), ("9", "-4.5"), ("-9", "-4.5")] {
        let corner = at(&app, x, y);
        window.click(&mut app, corner);
    }
    window.settle(&mut app);
    window.save("06-zone-drawing");
    window.key(&mut app, egui::Key::Enter, none);
    window.settle(&mut app);
    assert_eq!(app.board.zones.len(), 1, "the zone was not made");

    // --- Checks: make a violation on purpose (from R2.1 over the pad of R3.2)
    window.key(&mut app, egui::Key::W, none);
    let a = at(&app, "-4.75", "0");
    window.click(&mut app, a);
    let b = at(&app, "-3.25", "-3");
    window.click(&mut app, b);
    let c = at(&app, "-1", "-3");
    window.click(&mut app, c);
    window.key(&mut app, egui::Key::Enter, none);
    window.key(&mut app, egui::Key::S, none);
    window.settle(&mut app);
    press(&mut window, &mut app, "Checks");
    // Putting the cursor on a mark shows the reason
    if let Some((mark, _)) = app.drc.marks.first().cloned() {
        let on = app.screen_of(mark);
        window.move_to(&mut app, on);
        window.settle(&mut app);
    }
    window.save("07-checks");

    // --- Rules
    press(&mut window, &mut app, "Rules");
    window.save("08-rules");

    // --- Autorouting proposal
    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    press(&mut window, &mut app, "Auto");
    press(&mut window, &mut app, "Route the rest");
    window.save("09-auto");

    // --- Asks where to save
    press(&mut window, &mut app, "Save");
    window.save("09b-save-as");
    press(&mut window, &mut app, "Cancel");

    // --- Asks what to open
    press(&mut window, &mut app, "Open");
    window.save("09c-open");
    press(&mut window, &mut app, "Cancel");

    // --- A track in progress that reaches the destination with "straight + 45°"
    let none = egui::Modifiers::default();
    window.key(&mut app, egui::Key::W, none);
    let canvas = app.canvas_rect;
    let from = canvas.center() + egui::vec2(-260.0, 150.0);
    window.click(&mut app, from);
    window.move_to(&mut app, from + egui::vec2(210.0, -90.0));
    window.settle(&mut app);
    window.save("11-route-bend");
    window.key(&mut app, egui::Key::Escape, none);

    // --- Draw a keepout (the settings bar and the guidance on how to close it)
    window.key(&mut app, egui::Key::K, none);
    for step in [(-300.0, 120.0), (-180.0, 120.0), (-180.0, 200.0)] {
        window.click(&mut app, canvas.center() + egui::vec2(step.0, step.1));
    }
    window.move_to(&mut app, canvas.center() + egui::vec2(-300.0, 200.0));
    window.settle(&mut app);
    window.save("12-keepout");
    window.key(&mut app, egui::Key::Escape, none);

    // --- The box for selecting by enclosing
    window.key(&mut app, egui::Key::S, none);
    let corner = canvas.min + egui::vec2(30.0, 80.0);
    window.move_to(&mut app, corner);
    window.button(&mut app, egui::PointerButton::Primary, true);
    window.move_to(&mut app, corner + egui::vec2(120.0, 90.0));
    window.move_to(&mut app, corner + egui::vec2(420.0, 330.0));
    window.save("13-box-select");
    window.button(&mut app, egui::PointerButton::Primary, false);
    window.settle(&mut app);

    // --- Save, the status and the tabs are reachable even in a small window
    let mut small = Window::new(960.0, 600.0);
    small.settle(&mut app);
    for text in ["Save", "Fabrication files", "Selection", "Auto"] {
        assert!(
            small.find(text).is_some(),
            "\"{text}\" is not visible in the small window"
        );
    }
    assert!(
        small.find(&app.status).is_some(),
        "the status text is not visible in the small window: {}",
        app.status
    );
    small.save("10-small");

    assert!(missing.is_empty(), "could not be pressed: {missing:?}");
}

/// The screen with a board of over a thousand pieces of copper open. How a dense board looks.
#[test]
#[ignore = "writes out pictures. A tool for people to look with"]
fn shots_dense() {
    let mut app = App::with(dense_board(), None, "Opened a dense board".into());
    app.drc.on = true;
    let mut window = Window::new(1440.0, 900.0);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);
    window.save("20-dense");
    // Zoom in
    let centre = app.canvas_rect.center();
    for _ in 0..6 {
        window.frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(centre),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, 1.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
    }
    window.settle(&mut app);
    window.save("21-dense-zoom");
    let _ = window.texts();
}

/// The screen with a saved project open. **What to open is passed in `COPPERWEFT_OPEN`.**
///
/// ```sh
/// COPPERWEFT_OPEN=path/to/board.cwft cargo test -p copperweft-app shots_project -- --ignored --nocapture
/// ```
#[test]
#[ignore = "writes out pictures. A tool for people to look with"]
fn shots_project() {
    let Some(path) = std::env::var_os("COPPERWEFT_OPEN") else {
        println!("COPPERWEFT_OPEN is not set. Pass the path of the project to open");
        return;
    };
    let mut app = App::open(Some(std::path::PathBuf::from(path)), false);
    println!("{}", app.status);
    let mut window = Window::new(1440.0, 900.0);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);
    window.save("30-project");
    // **No shape has coordinates that break when turned into triangles.** If one does, the GPU
    // silently drops it and tracks go missing.
    let broken = window.broken_shapes();
    assert!(
        broken.is_empty(),
        "shapes whose coordinates break: {broken:#?}"
    );
    println!(
        "components {} / tracks {} / vias {} / zones {} / nets {} / violations {} / unrouted {}",
        app.board.components.len(),
        app.board.tracks.len(),
        app.board.vias.len(),
        app.board.zones.len(),
        app.board.netlist.len(),
        app.drc.marks.len(),
        app.drc.rats.len()
    );
    // Layer by layer
    for (index, key) in [egui::Key::Num2, egui::Key::Num3, egui::Key::Num4]
        .into_iter()
        .enumerate()
    {
        window.key(&mut app, key, egui::Modifiers::default());
        window.settle(&mut app);
        window.save(&format!("31-project-l{}", index + 2));
    }
    window.key(&mut app, egui::Key::Num1, egui::Modifiers::default());
    // Zoom in
    let centre = app.canvas_rect.center();
    for _ in 0..5 {
        window.frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(centre),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, 1.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
    }
    window.settle(&mut app);
    window.save("32-project-zoom");

    // Zoom in on the places to look at. List "x,y" (mm) in `COPPERWEFT_LOOK`, separated by ";"
    if let Ok(spots) = std::env::var("COPPERWEFT_LOOK") {
        for (index, spot) in spots.split(';').enumerate() {
            let Some((x, y)) = spot.split_once(',') else {
                continue;
            };
            let (Ok(x), Ok(y)) = (mm(x.trim()), mm(y.trim())) else {
                continue;
            };
            app.look_at(copperweft_geom::Point::new(x, y));
            let centre = app.canvas_rect.center();
            for _ in 0..3 {
                window.frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(centre),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, 1.0),
                            phase: egui::TouchPhase::Move,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                );
            }
            window.settle(&mut app);
            window.save(&format!("33-look-{index}"));
        }
    }
}
