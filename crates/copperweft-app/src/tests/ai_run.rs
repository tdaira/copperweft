//! A run of the AI from the window's dock: the instruction is logged and the
//! result read back, the window is locked while the AI works, a person's edits
//! and a tool's writes do not overwrite each other, and a run can be stopped.

use super::example::*;
use super::*;
use crate::design::Page;
use std::path::Path;

/// ★ The instruction to the AI and its reply stay in the log. The AI cannot
/// switch the page the person is looking at.
#[test]
fn an_ai_run_is_logged_and_cannot_change_the_page_a_person_looks_at() {
    let project = with_circuit("ai-run");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai(
        r#"printf '{"page":"layout"}' > "$COPPERWEFT_PROJECT/workflow.json"; echo reviewed the circuit"#,
    ));
    app.ai.instruction = "Please review the circuit".to_owned();
    app.ai_start();
    assert!(app.ai.is_running(), "{}", app.status);
    app.ai_wait();

    assert_eq!(
        app.workflow.page,
        Page::Schematic,
        "the AI switched the person's page"
    );
    let said: Vec<(&str, &str)> = app
        .workflow
        .log
        .iter()
        .map(|entry| (entry.who.as_str(), entry.text.as_str()))
        .collect();
    assert!(said.contains(&("ai", "reviewed the circuit")), "{said:?}");
    assert!(
        !app.is_modified(),
        "still unsaved after reading the result back"
    );
    assert!(app.status.contains("The AI finished"), "{}", app.status);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Even if the AI breaks something, it can be put back to before the run. The
/// log of what was asked stays.
#[test]
fn what_the_ai_did_can_be_undone() {
    let project = with_circuit("ai-undo");
    let mut app = App::open(Some(project.clone()), false);
    let symbols = app.schematic.symbols.len();
    app.ai.command_override = Some(fake_ai(
        r#"rm "$COPPERWEFT_PROJECT/schematic.json"; echo deleted it"#,
    ));
    app.ai.instruction = "Delete the schematic".to_owned();
    app.ai_start();
    app.ai_wait();
    assert!(
        app.schematic.is_empty(),
        "the fake AI failed to delete the schematic"
    );

    app.ai_revert();
    assert_eq!(app.schematic.symbols.len(), symbols, "{}", app.status);
    assert!(
        app.workflow
            .log
            .iter()
            .any(|entry| entry.text == "Delete the schematic"),
        "the log of what was asked disappeared"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// If the AI cannot be started, the reason and how to fix it go into the log
/// (the window does not freeze).
#[test]
fn an_ai_that_cannot_start_says_how_to_fix_it() {
    let project = with_circuit("ai-missing");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(vec!["copperweft-no-such-ai-command".to_owned()]);
    app.ai.instruction = "something".to_owned();
    app.ai_start();
    app.ai_wait();
    let last = app.workflow.log.last().expect("a log entry");
    assert_eq!(last.who, "tool");
    assert_eq!(last.note, Some(crate::design::Note::NotStarted));
    let shown = last.shown();
    assert!(shown.contains("COPPERWEFT_AI_COMMAND"), "{shown}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// The AI is not run on a board that has not been saved (the AI rewrites the
/// saved project).
#[test]
fn an_unsaved_board_asks_to_be_saved_before_the_ai_runs() {
    let mut app = App::with(Board::new(), None, String::new());
    app.ai.instruction = "Create the schematic".to_owned();
    app.ai_start();
    assert!(!app.ai.is_running());
    assert!(
        app.status.contains("Save under a name first"),
        "{}",
        app.status
    );
}

/// ★ The conversation with the AI (the instruction field, the ask button, the
/// log) is **shown whichever tab is open.**
///
/// It stays in view while looking at components or nets. The long explanatory
/// sentences (how the lock works, the per-page "what you want changed is…") are
/// not written in the window.
#[test]
fn the_ai_dock_is_always_there_with_the_request_box_and_the_log() {
    let project = with_circuit("ai-dock");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai(
        "echo Built it as in the reference circuit. C5 is 2.2nF",
    ));
    app.ai.instruction = "Please create the schematic".to_owned();
    app.ai_start();
    app.ai_wait();
    let mut window = shot::Window::new(1600.0, 1000.0);
    for tab in [crate::inspector::Tab::Design, crate::inspector::Tab::Parts] {
        app.tab = tab;
        window.settle(&mut app);
        let texts = window.texts().join(" ");
        for needle in [
            "Ask the AI",
            "Revert to before asking",
            "Please create the schematic",
            "Built it as in the reference circuit",
        ] {
            assert!(texts.contains(needle), "{needle} is not shown: {texts}");
        }
        for gone in [
            "what you want changed",
            "locks editing",
            "COPPERWEFT_AI_COMMAND",
            "⇄",
        ] {
            assert!(!texts.contains(gone), "{gone} is still shown: {texts}");
        }
    }
    // The log can be closed. Even closed, the first line of the last reply is visible
    assert!(window.click_text(&mut app, "Close log"));
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    assert!(texts.contains("Open log"), "{texts}");
    assert!(
        texts.contains("AI: Built it as in the reference circuit"),
        "{texts}"
    );
    assert!(!texts.contains("Please create the schematic"), "{texts}");
    assert!(window.broken_shapes().is_empty());
    if std::env::var_os("CW_SHOT").is_some() {
        println!("{}", window.save("ai-dock").display());
    }
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

fn mm(value: i64) -> copperweft_units::Nm {
    copperweft_units::Nm::new(value * 1_270_000)
}

/// ★ A tool does not write if someone else wrote between its reading and its
/// writing.
///
/// There are others who run tools from outside the window (a person at a
/// terminal, the last move of an AI that is still running just after being
/// stopped). An answer to an old board must not silently erase the changes made
/// in the meantime.
#[test]
fn a_tool_does_not_write_over_what_a_person_changed_meanwhile() {
    let project = with_circuit("share-refuse");
    // The tool reads (and starts thinking from here)
    let mut slow_tool = App::open(Some(project.clone()), false);
    slow_tool.writer = Some("schematic layout".to_owned());
    // Meanwhile a person makes one move and saves
    let mut window = App::open(Some(project.clone()), false);
    let to = copperweft_geom::Point::new(mm(40), mm(40));
    assert!(window.move_symbol("R1", to, None));
    window.save();
    assert!(!window.is_modified(), "{}", window.status);

    // The tool tries to write its answer to the old board
    slow_tool.layout_schematic();
    slow_tool.save();
    assert!(
        slow_tool.status.contains("Cannot save"),
        "{}",
        slow_tool.status
    );
    assert!(
        slow_tool.status.contains("Read the current state again"),
        "{}",
        slow_tool.status
    );
    let on_disk = App::open(Some(project.clone()), false);
    assert_eq!(
        sheet_at(&on_disk, "R1"),
        to,
        "the person's move disappeared"
    );

    // A tool that has read again can write
    let mut retried = App::open(Some(project.clone()), false);
    retried.writer = Some("schematic move".to_owned());
    assert!(retried.move_symbol("C1", to, None));
    retried.save();
    assert!(
        !retried.status.contains("Cannot save"),
        "{}",
        retried.status
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ What a tool (the AI) wrote is read in by the window on the spot. The place
/// being looked at, the tab and the tool do not change.
///
/// If the view went back to showing everything each time the AI made a move, the
/// progress could not be watched.
#[test]
fn the_window_takes_in_what_a_tool_wrote_without_losing_its_place() {
    let project = with_circuit("share-pull");
    let mut window = App::open(Some(project.clone()), false);
    let ctx = egui::Context::default();
    window.share_begin(&ctx);
    window.tab = crate::inspector::Tab::Nets;
    window.sheet.fit_pending = false;
    window.sheet.selected = vec!["R1".to_owned()];
    let camera = window.sheet.camera;
    let before = sheet_at(&window, "R1");

    tool(&project, &["schematic", "move", "R1", "50.8", "50.8"]);
    // Run the next frame without waiting for the interval at which the revision
    // is checked
    window.stamp_checked = None;
    window.share_begin(&ctx);

    assert_ne!(sheet_at(&window, "R1"), before, "{}", window.status);
    assert!(
        window.status.contains("schematic move R1"),
        "{}",
        window.status
    );
    assert_eq!(window.tab, crate::inspector::Tab::Nets);
    assert_eq!(
        window.sheet.camera, camera,
        "the place being looked at moved"
    );
    assert_eq!(window.sheet.selected, ["R1"]);
    assert!(
        !window.sheet.fit_pending,
        "it is about to go back to showing everything"
    );
    assert!(!window.is_modified());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ While the AI is working, the window locks editing. A person who tries to
/// move something finds it does not move, the AI's moves come onto the screen,
/// and when the AI finishes the lock is released.
///
/// With the AI as the only writer, there is no need to think about whose change
/// stays.
#[test]
fn the_window_is_locked_while_the_ai_works_and_unlocks_when_it_ends() {
    let project = with_circuit("lock");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);

    // Before the lock: things can be grabbed and moved
    let before = sheet_at(&app, "U1");
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(120.0, 60.0));
    let moved = sheet_at(&app, "U1");
    assert_ne!(
        moved, before,
        "cannot move even before the lock: {}",
        app.status
    );
    app.save();

    // The fake AI does not finish until we stop it (so that even on a slow
    // machine it does not finish in the middle of the operations)
    app.ai.command_override = Some(fake_ai("exec sleep 60"));
    app.ai.instruction = "Tidy the schematic".to_owned();
    app.ai_start();
    assert!(app.locked(), "{}", app.status);
    window.settle(&mut app);
    let texts = window.texts().join(" ");
    for needle in ["Stop the AI", "editing is locked"] {
        assert!(texts.contains(needle), "{needle} is not shown: {texts}");
    }

    // During the lock: grabbing, rotating and deleting change nothing
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(-90.0, 40.0));
    window.click(&mut app, grip);
    window.key(&mut app, egui::Key::R, egui::Modifiers::NONE);
    window.key(&mut app, egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(sheet_at(&app, "U1"), moved, "it moved during the lock");

    // **The page can be switched** (looking only). Switching does not change the
    // design, and does not release the lock
    assert!(window.click_text(&mut app, "Layout"));
    assert_eq!(
        app.workflow.page,
        Page::Layout,
        "the page cannot be switched during the lock either"
    );
    window.key(&mut app, egui::Key::X, egui::Modifiers::NONE);
    assert_eq!(app.workflow.page, Page::Schematic);
    assert!(app.locked());
    assert!(
        !app.is_modified(),
        "the design changed during the lock: {}",
        app.status
    );
    assert_eq!(app.schematic.get("U1").expect("U1").rotation, {
        let fresh = App::open(Some(project.clone()), false);
        fresh.schematic.get("U1").expect("U1").rotation
    });

    // The AI's move comes onto the screen on the spot
    tool(&project, &["schematic", "move", "R1", "25.4", "76.2"]);
    window.settle(&mut app);
    assert_eq!(
        sheet_at(&app, "R1"),
        copperweft_geom::Point::new(mm(20), mm(60)),
        "the AI's move did not come in: {}",
        app.status
    );

    // When the AI finishes (here, is stopped) the lock is released and things
    // can be moved again
    app.ai_stop();
    app.ai_wait();
    assert!(!app.locked());
    assert!(app.status.contains("Editing is unlocked"), "{}", app.status);
    window.settle(&mut app);
    let grip = on_screen(&app, "U1");
    window.drag(&mut app, grip, grip + egui::vec2(-90.0, 40.0));
    assert_ne!(
        sheet_at(&app, "U1"),
        moved,
        "cannot move although it has finished"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// The same on the board: while the AI is working, grabbing a component,
/// rotating it, deleting it, undoing, or pressing save changes nothing. Looking
/// (zooming) still works.
#[test]
fn the_board_is_locked_too_while_the_ai_works() {
    let project = with_board("lock-board");
    let mut app = App::open(Some(project.clone()), false);
    assert_eq!(app.workflow.page, Page::Layout);
    let mut window = shot::Window::new(1600.0, 1000.0);
    window.settle(&mut app);
    let (id, at) = app
        .board
        .components
        .iter()
        .find(|(_, component)| component.reference == "U1")
        .map(|(id, component)| (*id, component.at))
        .expect("U1");
    let screen = app.camera.to_screen(at, app.view);
    #[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
    let grip = egui::pos2(
        app.canvas_rect.min.x + screen.x as f32,
        app.canvas_rect.min.y + screen.y as f32,
    );

    app.ai.command_override = Some(fake_ai("exec sleep 60"));
    app.ai.instruction = "Review the placement".to_owned();
    app.ai_start();
    window.settle(&mut app);
    let parts = app.board.components.len();
    let zoom = app.camera;

    window.drag(&mut app, grip, grip + egui::vec2(80.0, 40.0));
    window.click(&mut app, grip);
    for key in [egui::Key::R, egui::Key::B, egui::Key::Delete, egui::Key::W] {
        window.key(&mut app, key, egui::Modifiers::NONE);
    }
    window.click(&mut app, grip + egui::vec2(200.0, 0.0));
    window.key(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    window.click_text(&mut app, "Save");
    window.click_text(&mut app, "1. Schematic");

    assert_eq!(
        app.board.components.get(id).map(|part| part.at),
        Some(at),
        "a component moved during the lock"
    );
    assert_eq!(
        app.board.components.len(),
        parts,
        "a component disappeared during the lock"
    );
    assert_eq!(
        app.editor.tool(),
        Tool::Select,
        "the tool changed during the lock"
    );
    assert_eq!(app.workflow.page, Page::Layout);
    assert!(!app.is_modified(), "{}", app.status);
    assert_eq!(app.camera, zoom);
    let texts = window.texts().join(" ");
    assert!(texts.contains("editing is locked"), "{texts}");
    assert!(window.broken_shapes().is_empty());
    if std::env::var_os("CW_SHOT").is_some() {
        println!("{}", window.save("ai-lock").display());
    }

    app.ai_stop();
    app.ai_wait();
    assert!(!app.locked());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// The lock's last line of defence: even if the design changes while the AI is
/// working, through an entrance someone forgot to close, that move is undone at
/// the end of the frame (the window alone is not left looking at a different
/// board).
#[test]
fn an_edit_that_slips_past_the_lock_is_undone() {
    let project = with_circuit("lock-slip");
    let mut window = App::open(Some(project.clone()), false);
    let before = sheet_at(&window, "C1");
    window.ai.command_override = Some(fake_ai("exec sleep 60"));
    window.ai.instruction = "something".to_owned();
    window.ai_start();

    assert!(window.move_symbol("C1", copperweft_geom::Point::new(mm(60), mm(20)), None));
    window.share_end();
    assert_eq!(sheet_at(&window, "C1"), before);
    assert!(
        window
            .status
            .contains("Editing is locked while the AI is working"),
        "{}",
        window.status
    );
    assert!(!window.is_modified());

    window.ai_stop();
    window.ai_wait();
    let on_disk = App::open(Some(project.clone()), false);
    assert_eq!(
        sheet_at(&on_disk, "C1"),
        before,
        "a move made during the lock was saved"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// An instruction written while the AI is working is handed over in turn once
/// the AI is free.
#[test]
fn an_instruction_written_while_the_ai_works_is_handed_over_next() {
    let project = with_circuit("ai-queue");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai("sleep 0.2; echo done"));
    app.ai.instruction = "first".to_owned();
    app.ai_start();
    app.ai.instruction = "second".to_owned();
    app.ai_start();
    assert_eq!(app.ai.waiting(), 1, "{}", app.status);
    assert!(app.ai.instruction.is_empty());
    app.ai_wait();

    let said: Vec<(&str, &str)> = app
        .workflow
        .log
        .iter()
        .map(|entry| (entry.who.as_str(), entry.text.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("human", "first"),
            ("ai", "done"),
            ("human", "second"),
            ("ai", "done")
        ]
    );
    assert_eq!(app.ai.waiting(), 0);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ An AI that is not doing well can be stopped part-way. The changes up to
/// that point remain, the lock is released, and if they are not wanted they can
/// be reverted to before asking. The instructions that were waiting are
/// discarded.
#[test]
fn a_working_ai_can_be_stopped() {
    let project = with_circuit("ai-stop");
    let mut app = App::open(Some(project.clone()), false);
    let before = sheet_at(&app, "R1");
    app.ai.command_override = Some(fake_ai("exec sleep 30"));
    app.ai.instruction = "a long job".to_owned();
    app.ai_start();
    app.ai.instruction = "the next one".to_owned();
    app.ai_start();
    std::thread::sleep(std::time::Duration::from_millis(300));
    // Stop the AI when it has got part-way (it has written just one move)
    tool(&project, &["schematic", "move", "R1", "25.4", "76.2"]);
    let started = std::time::Instant::now();
    app.ai_stop();
    app.ai_wait();
    assert!(
        started.elapsed().as_secs() < 10,
        "was kept waiting for it to stop"
    );
    assert!(!app.locked(), "the lock remains although it was stopped");
    assert!(app.status.contains("Stopped the AI"), "{}", app.status);
    assert_ne!(
        sheet_at(&app, "R1"),
        before,
        "the changes made before stopping disappeared"
    );
    let last = app.workflow.log.last().expect("a log entry");
    assert!(last.shown().contains("stopped the AI"), "{}", last.shown());
    // **The file holds the kind, not the sentence**: the window words it when
    // it shows it, in whatever language it is in then
    assert_eq!(last.note, Some(crate::design::Note::Stopped));
    let saved = std::fs::read_to_string(project.join("workflow.json")).expect("the log");
    assert!(saved.contains(r#""note": "stopped""#), "{saved}");
    assert!(!saved.contains("stopped the AI"), "{saved}");
    assert!(
        !app.workflow
            .log
            .iter()
            .any(|entry| entry.text == "the next one"),
        "the next instruction was handed over although it was stopped"
    );
    // If the part-way changes are not wanted, they can be reverted to before asking
    app.ai_revert();
    assert_eq!(sheet_at(&app, "R1"), before, "{}", app.status);
    let last = app.workflow.log.last().expect("a log entry");
    assert_eq!(last.note, Some(crate::design::Note::Reverted));
    assert!(last.shown().contains("reverted to before asking"));
    let saved = std::fs::read_to_string(project.join("workflow.json")).expect("the log");
    assert!(saved.contains(r#""note": "reverted""#), "{saved}");
    assert!(!saved.contains("Undid"), "{saved}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// Stopping right after asking still stops it (even if the AI's process has not
/// started yet, the signal stays).
#[test]
fn stopping_right_after_asking_still_stops_the_ai() {
    let project = with_circuit("ai-stop-early");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai("exec sleep 60"));
    app.ai.instruction = "a long job".to_owned();
    let started = std::time::Instant::now();
    app.ai_start();
    app.ai_stop();
    app.ai_wait();
    assert!(
        started.elapsed().as_secs() < 20,
        "was kept waiting for it to stop"
    );
    assert!(!app.locked());
    let last = app.workflow.log.last().expect("a log entry");
    assert_eq!(last.note, Some(crate::design::Note::Stopped));
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// The request includes the conversation so far (the AI is started afresh each
/// time it is asked).
#[test]
fn the_ai_is_told_what_was_said_before() {
    let project = with_circuit("ai-history");
    let mut app = App::open(Some(project.clone()), false);
    let heard = project.parent().expect("the parent").join("heard.txt");
    app.ai.command_override = Some(vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!("cat > '{}'; echo moved it closer", heard.display()),
    ]);
    app.ai.instruction = "Move the crystal closer to the SoC".to_owned();
    app.ai_start();
    app.ai_wait();
    app.ai.instruction = "A little more to the right".to_owned();
    app.ai_start();
    app.ai_wait();
    let brief = std::fs::read_to_string(&heard).expect("the request");
    assert!(
        brief.contains("Person (schematic): Move the crystal closer to the SoC"),
        "{brief}"
    );
    assert!(brief.contains("AI (schematic): moved it closer"), "{brief}");
    assert!(brief.contains("A little more to the right"), "{brief}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ The guide is not written among the person's files, whatever is there already.
#[test]
fn asking_the_ai_leaves_the_files_beside_the_project_alone() {
    let project = with_circuit("ai-notes");
    let notes = project
        .with_file_name("ai-work")
        .join("copperweft-guide.md");
    std::fs::create_dir_all(notes.parent().expect("the folder")).expect("make it");
    std::fs::write(&notes, "local notes").expect("write it");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai("echo done"));
    app.ai.instruction = "Please review the circuit".to_owned();
    app.ai_start();
    app.ai_wait();
    assert_eq!(
        std::fs::read_to_string(&notes).expect("the notes"),
        "local notes"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// One event of `claude`'s stream: the AI saying something.
fn stream_said(text: &str) -> String {
    format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{text}"}}]}}}}"#)
}

/// A fake AI that prints `lines` as its output and then does `then`.
fn fake_ai_printing(project: &Path, lines: &[String], then: &str) -> Vec<String> {
    let script = project.parent().expect("the parent").join("ai-output.txt");
    std::fs::write(&script, lines.join("\n") + "\n").expect("the output");
    fake_ai(&format!("cat '{}'; {then}", script.display()))
}

/// ★ What the AI is doing is on the screen **while it works**, not only when
/// it has finished: each thing it says and runs is a line in the log. The
/// list can be folded down to its newest line, and after the run it can be
/// opened again under the reply.
#[test]
fn the_steps_of_a_working_ai_are_listed_and_can_be_folded_away() {
    let project = with_circuit("ai-steps");
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1440.0, 900.0);
    window.settle(&mut app);

    // Three steps, and then it keeps working until it is stopped
    app.ai.command_override = Some(fake_ai_printing(
        &project,
        &[
            stream_said("Reading the circuit first"),
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"copperweft-app do board route"}}]}}"#.to_owned(),
            stream_said("Routing the last nets"),
        ],
        "exec sleep 60",
    ));
    app.ai.instruction = "Route the board".to_owned();
    app.ai_start();
    assert!(app.locked(), "{}", app.status);
    let waited = std::time::Instant::now();
    while app.ai.steps().len() < 3 {
        assert!(waited.elapsed().as_secs() < 20, "the steps never arrived");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    // The log opened by itself, with every step in it
    window.settle(&mut app);
    assert!(app.ai.log_open);
    let texts = window.texts().join(" | ");
    for needle in [
        "Reading the circuit first",
        "Ran",
        "copperweft-app do board route",
        "Routing the last nets",
        "Hide the steps",
    ] {
        assert!(texts.contains(needle), "{needle} is not shown: {texts}");
    }

    // Folded: the newest step only, and how many there are
    assert!(window.click_text(&mut app, "Hide the steps"));
    window.settle(&mut app);
    assert!(app.ai.steps_folded);
    let texts = window.texts().join(" | ");
    assert!(texts.contains("Routing the last nets"), "{texts}");
    assert!(texts.contains("Show the steps (3)"), "{texts}");
    assert!(!texts.contains("Reading the circuit first"), "{texts}");

    // With the log closed, the bar still says what the AI is doing now
    assert!(window.click_text(&mut app, "Close log"));
    window.settle(&mut app);
    let texts = window.texts().join(" | ");
    assert!(texts.contains("AI: Routing the last nets"), "{texts}");

    // Stopped: the reply is what it said last, not the stream's JSON …
    app.ai_stop();
    app.ai_wait();
    let last = app.workflow.log.last().expect("a log entry");
    assert!(last.shown().contains("stopped the AI"), "{}", last.shown());
    assert!(last.text.contains("Routing the last nets"), "{}", last.text);
    assert!(!last.text.contains("tool_use"), "{}", last.text);
    // … and the steps of the run can be opened again under it
    window.settle(&mut app);
    let texts = window.texts().join(" | ");
    assert!(!texts.contains("Reading the circuit first"), "{texts}");
    assert!(window.click_text(&mut app, "Show the steps (3)"), "{texts}");
    window.settle(&mut app);
    let texts = window.texts().join(" | ");
    assert!(texts.contains("Reading the circuit first"), "{texts}");
    assert!(texts.contains("Hide the steps"), "{texts}");
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// The reply of a run that printed `claude`'s stream is the report at its
/// end, and the next run starts with no steps of the one before.
#[test]
fn the_reply_of_a_streamed_run_is_its_report() {
    let project = with_circuit("ai-stream-report");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai_printing(
        &project,
        &[
            r#"{"type":"system","subtype":"init"}"#.to_owned(),
            stream_said("Moving the crystal"),
            stream_said("Done"),
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Moved Y1 closer to U1."}"#.to_owned(),
        ],
        "true",
    ));
    app.ai.instruction = "Move the crystal".to_owned();
    app.ai_start();
    app.ai_wait();
    let last = app.workflow.log.last().expect("a log entry");
    assert_eq!(
        (last.who.as_str(), last.text.as_str()),
        ("ai", "Moved Y1 closer to U1.")
    );
    assert_eq!(app.ai.steps().len(), 2);

    // A plain command: each line a step, all of it the reply
    app.ai.command_override = Some(fake_ai("echo one; echo two"));
    app.ai.instruction = "Again".to_owned();
    app.ai_start();
    app.ai_wait();
    let last = app.workflow.log.last().expect("a log entry");
    assert_eq!(last.text, "one\ntwo");
    let steps: Vec<String> = app.ai.steps().into_iter().map(|step| step.text).collect();
    assert_eq!(steps, ["one", "two"]);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

#[test]
fn astra_preserves_an_unsaved_board() {
    let mut app = App::open(None, false);
    app.extra_edits += 1;
    app.ai.provider = crate::ai::Provider::Astra;
    app.ai.instruction = "Add a resistor".into();
    app.ai_start();
    assert!(!app.ai.is_running());
    assert!(app.is_modified());
    assert_eq!(app.ai.instruction, "Add a resistor");
    assert!(app.status.contains("Save under a name"));
}

/// The buttons are to the right of the field, on its level, with a short instruction and a long one.
#[test]
fn the_ask_button_is_beside_the_instruction() {
    for (width, height) in [(1440.0, 900.0), (960.0, 600.0)] {
        let mut app = App::open(None, false);
        let mut window = shot::Window::new(width, height);
        for lines in [1, 3, 30] {
            app.ai.instruction = vec!["Qq"; lines].join("\n");
            window.settle(&mut app);
            let ask = window.find("Ask the AI").expect("the ask button");
            let revert = window.find("Revert to before asking").expect("revert");
            // (one `Text` holds the whole instruction; its centre is the field's only when short)
            // (a few px apart even on one line: the centre is of the ink, and only some have a "p")
            assert!((ask.y - revert.y).abs() < 4.0, "{ask:?} {revert:?}");
            assert!(revert.x + 60.0 < app.canvas_rect.right(), "{revert:?}");
            if lines <= 3 {
                let text = window.find("Qq").expect("the instruction");
                assert!(
                    (ask.y - text.y).abs() < 12.0 && ask.x > text.x,
                    "{lines} lines: {ask:?} {text:?}"
                );
            }
        }
    }
}

/// Pressing "Ask the AI" never does nothing without a word: the reason is beside the button.
#[test]
fn why_the_ai_was_not_asked_is_shown_beside_the_button() {
    let why = "Save under a name first (the AI rewrites the saved project)";
    let mut app = App::open(None, false);
    let mut window = shot::Window::new(960.0, 600.0);
    window.settle(&mut app);
    assert!(window.find(why).is_none());
    assert!(window.find("Save as").is_none());
    app.ai.instruction = "Design a beacon".into();
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("notes.txt");
    std::fs::write(&file, "Draft").unwrap();
    app.ai.attach(&[file]);
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Ask the AI"));
    window.settle(&mut app);
    assert!(app.asking());
    assert!(window.click_text(&mut app, "Cancel"));
    window.settle(&mut app);
    assert!(!app.asking());
    assert!(window.find(why).is_none());
    assert_eq!(app.ai.instruction, "Design a beacon");
    assert!(window.find("notes.txt").is_some());
    assert!(window.click_text(&mut app, "Ask the AI"));
    window.settle(&mut app);
    assert!(!app.ai.is_running());
    assert!(window.find(why).is_some());
    if std::env::var_os("CW_SHOT").is_some() {
        window.save("ai-needs-a-name");
    }
    assert!(window.click_text(&mut app, "Save as"));
    window.settle(&mut app);
    assert!(app.save_as.is_some(), "it did not ask for a name");

    // With a name, that is gone, and an empty instruction is answered in the same place
    let project = with_circuit("ai-says-why");
    let mut app = App::open(Some(project.clone()), false);
    window.settle(&mut app);
    assert!(window.find(why).is_none());
    assert!(window.click_text(&mut app, "Ask the AI"));
    app.status.clear();
    window.settle(&mut app);
    assert!(window.find("Write an instruction for the AI").is_some());
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

#[test]
fn provider_picker_preserves_the_draft_and_selects_the_requested_backend() {
    use crate::ai::Provider;
    let mut app = App::open(None, false);
    let mut window = shot::Window::new(1200.0, 800.0);
    window.settle(&mut app);
    assert!(window.click_text(&mut app, "Claude Code · Opus"));
    window.settle(&mut app);
    if std::env::var_os("CW_SHOT").is_some() {
        window.save("provider-picker");
    }
    assert!(window.click_text(&mut app, "GPT-6.3 Astra"));
    window.settle(&mut app);
    assert_eq!(app.ai.provider, Provider::Astra);
    assert!(window.find("Use example").is_none());
    assert!(window.find("Generate board").is_none());
    assert!(window.find("Ask the AI").is_some());
    assert!(window.find("Revert to before asking").is_some());
    let draft = "Add an LED and a series resistor".to_owned();
    app.ai.instruction.clone_from(&draft);
    window.settle(&mut app);
    if std::env::var_os("CW_SHOT").is_some() {
        window.save("astra-general");
    }
    assert!(window.click_text(&mut app, "GPT-6.3 Astra"));
    window.settle(&mut app);
    assert!(window.find("Local").is_none());
    assert!(window.click_text(&mut app, "Claude Code · Opus"));
    window.settle(&mut app);
    assert_eq!(app.ai.provider, Provider::Editor);
    assert_eq!(app.ai.instruction, draft);
    assert!(window.broken_shapes().is_empty());
}

/// ★ A long instruction scrolls inside the request box. The dock keeps its
/// buttons, and the canvas above keeps its room.
///
/// **The box used to grow with its text**: a pasted page pushed the dock past
/// the window, and the field, the ask button and the canvas were gone.
#[test]
fn a_long_instruction_scrolls_inside_the_dock() {
    let project = with_circuit("ai-long-instruction");
    let pasted = (0..200)
        .map(|i| format!("Line {i} of a long pasted instruction"))
        .collect::<Vec<_>>()
        .join("\n");
    let unbroken = "A sentence without a line break that wraps. ".repeat(400);
    for (name, text) in [("ai-long-lines", pasted), ("ai-long-wrapped", unbroken)] {
        let mut app = App::open(Some(project.clone()), false);
        app.ai.instruction = text;
        let mut window = shot::Window::new(1200.0, 800.0);
        window.settle(&mut app);
        if std::env::var_os("CW_SHOT").is_some() {
            window.save(name);
        }
        for needle in ["Ask the AI", "Revert to before asking", "Open log"] {
            let at = window
                .find(needle)
                .unwrap_or_else(|| panic!("{name}: {needle} is not shown"));
            assert!(
                (400.0..800.0).contains(&at.y),
                "{name}: {needle} is at {at:?}, outside the lower half of the window"
            );
        }
        // The box still takes the keyboard
        let ask = window.find("Ask the AI").unwrap();
        window.click(&mut app, ask - egui::vec2(300.0, 0.0));
        window.type_text(&mut app, " zzz");
        assert!(app.ai.instruction.contains(" zzz"), "{name}");
    }
}

#[test]
fn a_design_question_pauses_queued_instructions() {
    let project = with_circuit("ai-question");
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai("echo '[NEEDS_INPUT] May I enlarge the board?'"));
    app.ai.instruction = "Make this smaller".into();
    app.ai_start();
    app.ai.instruction = "Export the result".into();
    app.ai_start();
    app.ai.instruction = "Check the export".into();
    app.ai_start();
    assert_eq!(app.ai.waiting(), 2);
    app.ai.instruction = "Draft".into();
    app.ai_wait();
    assert_eq!(app.ai.waiting(), 0);
    assert_eq!(
        app.ai.instruction,
        "Export the result\nCheck the export\nDraft"
    );
    assert_eq!(
        app.workflow.log.last().unwrap().shown(),
        "May I enlarge the board?"
    );
    assert!(app.status.contains("needs your input"));
    assert_eq!(
        app.workflow.log.last().unwrap().text,
        "[NEEDS_INPUT] May I enlarge the board?"
    );
    let _ = std::fs::remove_dir_all(project.parent().unwrap());
}

#[test]
fn ai_attachments_drop_remove_send_and_clean_up() {
    let project = with_circuit("ai-attachments");
    let parent = project.parent().unwrap();
    let mut app = App::open(Some(project.clone()), false);
    let mut window = shot::Window::new(1280.0, 800.0);
    window.settle(&mut app);
    assert!(window.find("Attach files").is_none());
    let source = parent.join("部品 表.CSV");
    let other = parent.join("notes.md");
    std::fs::write(&source, "C1,10nF").unwrap();
    std::fs::write(&other, "remove me").unwrap();
    let footprint = parent.join("test.kicad_mod");
    let dropped = {
        [&source, &other, &footprint]
            .into_iter()
            .map(|path| egui::DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            })
            .collect()
    };
    window.input_frame(&mut app, vec![egui::Event::PointerGone], dropped);
    window.settle(&mut app);
    assert_eq!(
        app.sheet.kicad.footprint_source,
        footprint.to_string_lossy()
    );
    assert!(window.find("Cannot attach").is_none());
    assert!(window.find("Files may be sent").is_none());
    assert!(window.find("部品 表.CSV").is_some());
    if std::env::var_os("COPPERWEFT_SHOTS").is_some() {
        window.save("ai-attachments");
    }
    assert!(window.click_text(&mut app, "notes.md"));
    window.settle(&mut app);
    assert!(window.find("notes.md").is_none());
    std::fs::write(&source, "changed").unwrap();
    app.ai.command_override = Some(vec![
        "sh".into(),
        "-c".into(),
        "cat > brief; cat ai-work/attachments-*/1.csv".into(),
    ]);
    app.ai.instruction = "Read BOM".into();
    assert!(window.click_text(&mut app, "Ask the AI"));
    app.ai_wait();
    let brief = std::fs::read_to_string(parent.join("brief")).unwrap();
    assert!(brief.contains("部品 表.CSV"));
    assert!(!brief.contains("notes.md"));
    assert!(!brief.contains(source.to_str().unwrap()));
    assert_eq!(app.workflow.log.last().unwrap().text, "C1,10nF");
    assert!(std::fs::read_dir(parent.join("ai-work")).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("attachments-")
    }));
    window.settle(&mut app);
    assert!(window.find("部品 表.CSV").is_none());
    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn ai_attachments_belong_to_one_queued_instruction() {
    let project = with_circuit("ai-attachments-queue");
    let parent = project.parent().unwrap();
    let mut app = App::open(Some(project.clone()), false);
    app.ai.command_override = Some(fake_ai("cat ai-work/attachments-*/1.txt"));
    let source = parent.join("value.txt");
    for text in ["first", "second", "draft"] {
        std::fs::write(&source, text).unwrap();
        app.ai.attach(std::slice::from_ref(&source));
        app.ai.instruction = format!("Read {text}");
        if text != "draft" {
            app.ai_start();
        }
    }
    app.ai_wait();
    assert_eq!(app.ai.instruction, "Read draft");
    app.ai_start();
    app.ai_wait();
    let replies: Vec<_> = app
        .workflow
        .log
        .iter()
        .filter(|e| e.who == "ai")
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(replies, ["first", "second", "draft"]);
    let _ = std::fs::remove_dir_all(parent);
}

#[test]
fn ai_attachments_staging_failure_preserves_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("not-yet-saved.cwft");
    let mut app = App::open(Some(project.clone()), false);
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "specification").unwrap();
    std::fs::write(dir.path().join("ai-work"), "occupied").unwrap();
    app.ai.attach(&[file]);
    app.ai.instruction = "Review this".into();
    app.ai_start();
    assert!(!app.ai.is_running());
    assert!(!project.exists());
    assert!(app.status.contains("Cannot prepare attachments"));
    assert_eq!(app.ai.instruction, "Review this");
    let mut window = shot::Window::new(1280.0, 800.0);
    window.settle(&mut app);
    assert!(window.find("note.txt").is_some());
}
