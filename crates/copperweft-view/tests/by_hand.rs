//! **Can a person design a board entirely by hand?**
//!
//! Using only the same entry point the GUI calls ([`Editor`]), this routes a
//! four-layer board and runs the DRC on the resulting copper. It needs neither
//! a window nor a mouse, so a machine can catch "it should be operable, but in
//! fact it falls apart".
//!
//! Passing here does not mean there is a GUI.
//! The check runs the other way: **if this fails, building a GUI will not make design possible**.

use copperweft_drc::{DrcInput, DrcItem, ItemRef, check};
use copperweft_geom::{CapStyle, Point, stroke_open};
use copperweft_model::{Board, Component, CopperLayer, Footprint, Pad, PadShape, circle_contour};
use copperweft_rules::{DEFAULT_CLASS, ItemKind, NetClass, RuleSet};
use copperweft_units::{Nm, mm};
use copperweft_view::{Editor, Modifiers, Tool, ToolState};

fn p(x: &str, y: &str) -> Point {
    Point::new(mm(x).unwrap(), mm(y).unwrap())
}

const L1: CopperLayer = CopperLayer(0);
const L4: CopperLayer = CopperLayer(3);

fn mmv(v: &str) -> Nm {
    mm(v).unwrap()
}

/// A board with two two-pin components placed on it.
fn two_parts() -> (Board, Point, Point) {
    let mut board = Board::new();
    let mut footprint = Footprint::new("R0603");
    for (name, at) in [("1", p("-0.75", "0")), ("2", p("0.75", "0"))] {
        footprint.pads.push(Pad::smd(
            name,
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.9"),
            },
            at,
        ));
    }
    let fp = board.footprints.insert(footprint);
    board
        .components
        .insert(Component::new("R1", fp, p("0", "0")));
    board
        .components
        .insert(Component::new("R2", fp, p("10", "6")));
    // Connect pad 2 of R1 and pad 1 of R2
    (board, p("0.75", "0"), p("9.25", "6"))
}

/// Runs the DRC on the resulting copper.
fn violations(board: &Board, clearance: Nm, width: Nm) -> Vec<String> {
    let (_, from, to) = two_parts();
    let mut items: Vec<DrcItem> = Vec::new();
    for (id, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for (index, pad) in footprint.pads.iter().enumerate() {
            let at = placement.apply(pad.at);
            // **Only the two to be connected share a net.** With all of them the same,
            // the pads that were not routed would correctly be reported as unconnected.
            let net = if at == from || at == to {
                "N1".to_string()
            } else {
                format!("X{id:?}{index}")
            };
            items.push(
                DrcItem::new(
                    ItemRef::Pad {
                        component: format!("{id:?}"),
                        pad: format!("{index}"),
                    },
                    ItemKind::Pad,
                    vec![L1],
                )
                .with_shape(vec![copperweft_geom::Polygon::new(
                    pad.outline_in_board(placement, mmv("0.001")),
                )])
                .with_net(net, "Default"),
            );
        }
    }
    let mut serial = 0u64;
    for (_, track) in board.tracks.iter() {
        serial += 1;
        items.push(
            DrcItem::new(ItemRef::Track(serial), ItemKind::Track, vec![track.layer])
                .with_shape(stroke_open(&track.points, track.width, CapStyle::Round))
                .with_width(track.width)
                .with_net("N1", "Default"),
        );
    }
    for (_, via) in board.vias.iter() {
        serial += 1;
        items.push(
            DrcItem::new(
                ItemRef::Via(serial),
                ItemKind::Via,
                vec![L1, CopperLayer(1), CopperLayer(2), L4],
            )
            .with_shape(vec![copperweft_geom::Polygon::new(circle_contour(
                via.at,
                via.diameter / 2,
                mmv("0.001"),
            ))])
            .with_net("N1", "Default"),
        );
    }
    let mut rules = RuleSet::new();
    rules.net_classes.add(
        NetClass::new(DEFAULT_CLASS)
            .with_clearance(clearance)
            .with_track_width(width)
            .with_via(mmv("0.6"), mmv("0.3")),
    );
    check(&DrcInput::new(&items, &rules, 4))
        .errors()
        .map(ToString::to_string)
        .collect()
}

/// **One track is drawn by hand, and it passes the DRC.**
#[test]
fn a_person_can_draw_a_track_that_passes_drc() {
    let (mut board, from, to) = two_parts();
    let width = mmv("0.2");
    let mut editor = Editor::new(L1, width);
    editor.set_tool(Tool::Route);

    // Aim at the centre of the pad and press a little off (a person cannot press exactly)
    editor.click(
        &mut board,
        Point::new(from.x + mmv("0.02"), from.y - mmv("0.013")),
        Modifiers::default(),
    );
    editor.click(&mut board, p("5", "0"), Modifiers::default());
    editor.click(&mut board, p("8.25", "3.25"), Modifiers::default());
    editor.click(
        &mut board,
        Point::new(to.x - mmv("0.017"), to.y + mmv("0.008")),
        Modifiers::default(),
    );
    editor.finish(&mut board);

    assert_eq!(board.tracks.len(), 1, "did not come out as one track");
    let track = board.tracks.iter().next().unwrap().1;
    assert_eq!(
        track.points.first(),
        Some(&from),
        "the start point is not on the pad"
    );
    assert_eq!(
        track.points.last(),
        Some(&to),
        "the end point is not on the pad"
    );

    let found = violations(&board, mmv("0.15"), width);
    assert!(
        found.is_empty(),
        "the track drawn by hand failed the DRC: {found:#?}"
    );
}

/// **A track across layers is drawn by hand, vias drop, and it passes the DRC.**
#[test]
fn a_person_can_route_across_layers() {
    let (mut board, from, to) = two_parts();
    let width = mmv("0.2");
    let mut editor = Editor::new(L1, width);
    editor.set_tool(Tool::Route);

    editor.click(&mut board, from, Modifiers::default());
    editor.click(&mut board, p("5", "0"), Modifiers::default());
    editor.set_layer(&mut board, L4);
    editor.click(&mut board, p("8.25", "3.25"), Modifiers::default());
    // **The destination pad is on the front.** Ending on the back would not connect,
    // so the person goes back to the front before connecting. Going back drops a via too.
    editor.set_layer(&mut board, L1);
    editor.click(&mut board, to, Modifiers::default());
    editor.finish(&mut board);

    assert_eq!(
        board.vias.len(),
        2,
        "should be 2 vias, one going and one coming back"
    );
    let layers: Vec<CopperLayer> = board.tracks.iter().map(|(_, t)| t.layer).collect();
    assert!(layers.contains(&L1), "no copper on the front: {layers:?}");
    assert!(layers.contains(&L4), "no copper on the back: {layers:?}");

    let found = violations(&board, mmv("0.15"), width);
    assert!(
        found.is_empty(),
        "the track across layers failed the DRC: {found:#?}"
    );
}

/// **Draw, delete, undo and redo all work.**
///
/// The whole point of an environment for manual work is "being able to go
/// back after a mistake". If there is no way back, people are afraid to touch it.
#[test]
fn a_person_can_take_every_step_back() {
    let (mut board, from, to) = two_parts();
    let mut editor = Editor::new(L1, mmv("0.2"));

    editor.set_tool(Tool::Route);
    editor.click(&mut board, from, Modifiers::default());
    editor.click(&mut board, p("5", "0"), Modifiers::default());
    editor.set_layer(&mut board, L4);
    editor.click(&mut board, to, Modifiers::default());
    editor.finish(&mut board);
    assert_eq!((board.tracks.len(), board.vias.len()), (2, 1));

    // Delete
    editor.set_tool(Tool::Select);
    editor.set_layer(&mut board, L4);
    // The track on the back goes straight up from (5,0), bends to 45° at (5,1.75) and enters the pad
    editor.click(&mut board, p("7", "3.75"), Modifiers::default());
    assert_eq!(
        editor.selection().len(),
        1,
        "the track on the back cannot be selected"
    );
    editor.delete_selection(&mut board);
    assert_eq!(board.tracks.len(), 1);

    // Undo everything
    while editor.can_undo() {
        editor.undo(&mut board);
    }
    assert_eq!(
        (board.tracks.len(), board.vias.len()),
        (0, 0),
        "does not go back to a blank board"
    );

    // Redo everything
    while editor.can_redo() {
        editor.redo(&mut board);
    }
    assert_eq!(board.tracks.len(), 1, "redo does not restore it");
}

/// **Abandoning leaves no copper.**
#[test]
fn abandoning_a_route_leaves_the_board_untouched() {
    let (mut board, from, _) = two_parts();
    let before = board.tracks.len();
    let mut editor = Editor::new(L1, mmv("0.2"));
    editor.set_tool(Tool::Route);
    editor.click(&mut board, from, Modifiers::default());
    editor.click(&mut board, p("5", "0"), Modifiers::default());
    editor.cancel();
    assert_eq!(board.tracks.len(), before);
    assert_eq!(*editor.state(), ToolState::Idle);
}

/// **Locked copper stays, and the person can unlock it at any time.**
#[test]
fn a_person_can_lock_and_unlock_their_own_copper() {
    let (mut board, from, to) = two_parts();
    let mut editor = Editor::new(L1, mmv("0.2"));
    editor.set_tool(Tool::Route);
    editor.click(&mut board, from, Modifiers::default());
    editor.click(&mut board, to, Modifiers::default());
    editor.finish(&mut board);

    editor.set_tool(Tool::Select);
    // The track goes right, bends to 45° at (3.25,0) and enters the pad
    editor.click(&mut board, p("6.25", "3"), Modifiers::default());
    assert_eq!(editor.selection().len(), 1);
    editor.set_locked(&mut board, true);
    assert!(board.tracks.iter().all(|(_, t)| t.provenance.locked));
    editor.set_locked(&mut board, false);
    assert!(board.tracks.iter().all(|(_, t)| !t.provenance.locked));
}
