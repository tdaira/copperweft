//! **A walk through the window for behaviour that only shows there**: what the
//! route tool's via is, what stops the fabrication files, what the window says
//! in another language, and what counts as unplaced.
//!
//! Like [`super::shot`], it feeds raw input to the window and writes pictures;
//! unlike it, each step also asserts what the board holds afterwards.
//!
//! ```sh
//! cargo test -p copperweft-app shot_walk -- --ignored --nocapture
//! ```

use super::shot::Window;
use super::*;
use copperweft_model::Author;

fn at(app: &App, x: &str, y: &str) -> egui::Pos2 {
    app.screen_of(pt(x, y))
}

/// Opens a tab of the right panel, wherever it is ("…" holds what does not fit).
fn tab(window: &mut Window, app: &mut App, name: &str) {
    if !window.click_text(app, name) {
        assert!(window.click_text(app, "…"), "no tab {name}");
        window.settle(app);
        assert!(window.click_text(app, name), "no tab {name}");
    }
    window.settle(app);
}

/// Replaces what a text field shows: press it, select all, type.
fn retype(window: &mut Window, app: &mut App, shown: &str, text: &str) {
    let field = window
        .find(shown)
        .unwrap_or_else(|| panic!("no field showing {shown}"));
    window.click(app, field);
    window.key(app, egui::Key::A, egui::Modifiers::COMMAND);
    window.type_text(app, text);
    window.settle(app);
}

fn wheel(window: &mut Window, app: &mut App, notches: usize) {
    let centre = app.canvas_rect.center();
    for _ in 0..notches {
        window.frame(
            app,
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
    window.settle(app);
}

fn demo(window: &mut Window) -> App {
    let mut app = App::open(None, true);
    window.settle(&mut app);
    app.fit();
    window.settle(&mut app);
    app
}

#[test]
#[ignore = "writes out pictures. A tool for people to look with"]
fn shot_walk() {
    let none = egui::Modifiers::default();
    let mut window = Window::new(1440.0, 900.0);

    // --- 1. The via the route tool drops: the size typed in "Rules", through
    // the whole board, and — like the track — recorded as the person's
    let mut app = demo(&mut window);
    tab(&mut window, &mut app, "Rules");
    retype(&mut window, &mut app, "0.6", "0.8");
    assert_eq!(app.rules.via_diameter, mmv("0.8"), "the field was not read");
    // Keys go to the field while it has the focus: press the board first
    let empty = at(&app, "0", "6");
    window.click(&mut app, empty);
    window.key(&mut app, egui::Key::W, none);
    for (x, y) in [("-8", "-6"), ("-2", "-6")] {
        let point = at(&app, x, y);
        window.click(&mut app, point);
    }
    window.key(&mut app, egui::Key::Num4, none);
    let end = at(&app, "3", "-6");
    window.click(&mut app, end);
    window.key(&mut app, egui::Key::Enter, none);
    window.settle(&mut app);
    window.save("50-via-from-rules");
    // A track begun on bare board and its own via are one conductor
    assert_eq!(
        drc_errors(&app)
            .iter()
            .map(|violation| violation.message.clone())
            .collect::<Vec<_>>(),
        [""; 0]
    );
    let vias: Vec<_> = app.board.vias.iter().map(|(_, via)| via.clone()).collect();
    assert_eq!(vias.len(), 1, "one layer change, one via");
    assert_eq!(vias[0].diameter, mmv("0.8"));
    assert_eq!(vias[0].from, app.board.stackup.top());
    assert_eq!(vias[0].to, app.board.stackup.bottom());
    assert_eq!(vias[0].provenance.author, Author::Human);
    assert_eq!(app.board.tracks.len(), 2, "a track on each side of the via");
    assert!(
        app.board
            .tracks
            .iter()
            .all(|(_, track)| track.provenance.author == Author::Human)
    );

    // --- 2. How near "near" is follows the zoom
    let before = app.editor.snap_settings().radius;
    wheel(&mut window, &mut app, 6);
    let after = app.editor.snap_settings().radius;
    assert!(after < before, "zoomed in, the reach is {after:?}");
    println!("  snap reach: {before:?} → {after:?} after six notches");

    // --- 3. A track thinner than the fab can make stops the fabrication files
    let mut app = demo(&mut window);
    window.key(&mut app, egui::Key::W, none);
    window.settle(&mut app);
    retype(&mut window, &mut app, "0.2", "0.05");
    for (x, y) in [("-8", "-6"), ("3", "-6")] {
        let point = at(&app, x, y);
        window.click(&mut app, point);
    }
    window.key(&mut app, egui::Key::Enter, none);
    window.settle(&mut app);
    assert_eq!(app.board.tracks.len(), 1);
    assert!(window.click_text(&mut app, "Fabrication files"));
    window.settle(&mut app);
    window.save("51-fab-refused");
    println!("  status: {}", app.status);
    assert!(
        app.status.contains("Fab minimum track width violations: 1"),
        "{}",
        app.status
    );
    tab(&mut window, &mut app, "Checks");
    window.save("52-fab-minimum-in-checks");

    // --- 4. The same in Japanese, chosen from the top bar; and the window's own
    // notes in the AI log, which the project file holds as kinds, not sentences
    assert!(window.click_text(&mut app, "en"));
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "日本語"));
    window.settle(&mut app);
    app.workflow
        .note("human", "move the crystal closer to the SoC");
    app.workflow
        .note_own("ai", design::Note::Stopped, "Reading the datasheet");
    app.workflow.note_own("human", design::Note::Reverted, "");
    app.ai.log_open = true;
    assert!(window.click_text(&mut app, tr!("Fabrication files")));
    window.settle(&mut app);
    window.save("53-japanese");
    println!("  status: {}", app.status);
    let english_left = window
        .texts()
        .into_iter()
        .filter(|text| text.contains("You stopped") || text.contains("violations"))
        .collect::<Vec<_>>();
    copperweft_i18n::set_language(copperweft_i18n::Lang::En);
    assert!(english_left.is_empty(), "{english_left:?}");
    assert!(!app.status.contains("violations"), "{}", app.status);

    // --- 5. An empty schematic says where to begin, and the AI bar is below it
    let mut app = App::open(None, false);
    window.settle(&mut app);
    window.key(&mut app, egui::Key::X, none);
    window.settle(&mut app);
    window.save("54-empty-schematic");
    assert!(
        window.find("Give an instruction in \"AI\" below").is_some(),
        "{:?}",
        window.texts()
    );

    // --- 6. An outline with a corner cut away: what stands in the corner is
    // not placed yet
    let mut app = demo(&mut window);
    assert!(window.find("Unplaced 0").is_some());
    window.key(&mut app, egui::Key::O, none);
    for (x, y) in [
        ("-8", "-6"),
        ("9", "-6"),
        ("9", "0"),
        ("2", "0"),
        ("2", "6"),
        ("-8", "6"),
        ("-8", "-6"),
    ] {
        let corner = at(&app, x, y);
        window.click(&mut app, corner);
    }
    window.key(&mut app, egui::Key::S, none);
    window.settle(&mut app);
    window.save("55-corner-cut-away");
    assert!(window.find("Unplaced 1").is_some(), "{:?}", window.texts());

    // --- 7. A project whose footprint is no longer what the library holds
    if let Some(path) = std::env::var_os("COPPERWEFT_OPEN") {
        let mut app = App::open(Some(std::path::PathBuf::from(path)), false);
        window.settle(&mut app);
        window.save("56-footprint-differs");
        println!("  status: {}", app.status);
        assert!(
            app.status.contains("differ from the library"),
            "{}",
            app.status
        );
    }
}
