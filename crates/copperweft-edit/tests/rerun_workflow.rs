//! Runs the standard workflow of DESIGN.md, "Routing", on a small board with a hand-drawn antenna.
//!
//! ```text
//! 1. Design the GND/power planes               ← person
//! 2. Route the RF and the antenna by hand      ← person
//! 3. Lock everything so far                    ← person
//! 4. Autoroute the rest                        ← machine
//! 5. Fix what you do not like, Lock, go to 4   ← person
//! ```
//!
//! That **the person's work is never once broken** in the 4 → 5 loop is what
//! "routing and GND are led by a person" amounts to in practice.

use copperweft_edit::{Author, Change, ChangeSet, ObjectRef, apply, diff, plan_lock};
use copperweft_geom::{Aabb, Contour, Point};
use copperweft_model::{Board, CopperLayer, NetId, Provenance, Track, Zone};
use copperweft_units::{Nm, mm};

fn p(x: &str, y: &str) -> Point {
    Point::new(mm(x).expect("literal"), mm(y).expect("literal"))
}

fn mmv(s: &str) -> Nm {
    mm(s).expect("literal")
}

fn rect(x0: &str, y0: &str, x1: &str, y1: &str) -> Contour {
    Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1)))
}

const GND: NetId = NetId::from_raw(1);
const RF: NetId = NetId::from_raw(2);

/// The initial state: a small four-layer board.
///
/// - The IFA antenna drawn by a person (left edge; DESIGN.md, "The antenna that is not in the netlist")
/// - The inner-layer GND plane drawn by a person
/// - 20 autorouted signal tracks
fn board_after_first_autoroute() -> Board {
    let mut board = Board::new();
    board.outline.push(rect("-15", "-10", "15", "10"));

    // 1. The GND plane drawn by a person (its left edge is stopped at -9 to suit the antenna)
    board.add_zone(
        Zone::new(
            rect("-9", "-10", "15", "10"),
            vec![CopperLayer(1), CopperLayer(2)],
            mmv("0.2"),
            mmv("0.15"),
        )
        .with_net(GND)
        .with_provenance(
            Provenance::human().with_rationale("already adjusted to suit the antenna"),
        ),
    );

    // 2. The IFA antenna routed by a person
    for points in [
        vec![p("-14", "-6"), p("-14", "6"), p("-11", "9")],
        vec![p("-14", "-3.5"), p("-9.5", "-3.5")],
        vec![p("-14", "-6"), p("-8.5", "-6")],
    ] {
        board.add_track(
            Track::new(points, mmv("1.2"), CopperLayer(0))
                .with_net(RF)
                .with_provenance(Provenance::human().with_rationale("IFA antenna")),
        );
    }

    // 3. The autorouted signal tracks (one at each height of the board)
    for index in 0..20 {
        let y = Nm::new(-10_000_000 + i64::from(index) * 1_000_000);
        board.add_track(
            Track::segment(
                Point::new(mmv("1"), y),
                Point::new(mmv("12"), y),
                mmv("0.15"),
                CopperLayer(0),
            )
            .with_provenance(Provenance::generated(Author::AutoRoute)),
        );
    }

    board
}

#[test]
fn the_initial_board_has_the_expected_mix() {
    let board = board_after_first_autoroute();
    assert_eq!(board.tracks.len(), 23, "3 by a person + 20 automatic");
    assert_eq!(board.protected_tracks().count(), 3);
    assert_eq!(board.regenerable_tracks().count(), 20);
}

/// ★ A proposal can be accepted in part after looking at the diff.
#[test]
fn a_proposal_can_be_partially_accepted_and_undone() {
    let mut board = board_after_first_autoroute();
    let before = board.clone();

    // The machine proposes 5 tracks
    let mut proposal = ChangeSet::new("autoroute proposal", Author::AutoRoute);
    for index in 0..5 {
        let y = Nm::new(11_000_000 + i64::from(index) * 200_000);
        proposal.push(Change::add_track(
            Track::new(
                vec![Point::new(mmv("0"), y), Point::new(mmv("5"), y)],
                mmv("0.15"),
                CopperLayer(0),
            )
            .with_provenance(Provenance::generated(Author::AutoRoute)),
        ));
    }

    // Look at the diff
    let summary = diff(&board, &proposal);
    assert_eq!(summary.added_tracks, 5);
    assert_eq!(summary.added_length, mmv("25"));

    // Accept only the 2 that are liked
    let accepted = proposal.accepting([1, 3]);
    let undo = apply(&mut board, &accepted).expect("apply");
    assert_eq!(board.tracks.len(), 25, "23 + 2");

    // Undo puts it back as it was
    undo.revert(&mut board).expect("undo");
    assert_eq!(board, before, "undo does not put it back");
}

/// Automatic processing can move imported components but cannot remove them.
#[test]
fn imported_components_can_be_placed_but_not_deleted() {
    use copperweft_model::{Component, Footprint};

    let mut board = Board::new();
    let footprint = board.add_footprint(Footprint::new("C0402"));
    let id = board.add_component(Component::new("C1", footprint, p("0", "0")));
    // The state after importing from the netlist
    assert_eq!(
        board.components.get(id).unwrap().provenance.author,
        Author::Import
    );

    // Auto-placement can move it
    let place = ChangeSet::new("auto-placement", Author::AutoPlace).with(Change::MoveComponent {
        id,
        at: p("3", "2"),
        rotation: copperweft_units::Angle::DEG_180,
    });
    apply(&mut board, &place).expect("auto-placement cannot move an imported component");
    assert_eq!(board.components.get(id).unwrap().at, p("3", "2"));

    // Once a person locks it, it can no longer be moved
    let lock = plan_lock(&board, [ObjectRef::Component(id)], true);
    apply(&mut board, &lock).expect("lock");
    let move_again =
        ChangeSet::new("auto-placement", Author::AutoPlace).with(Change::MoveComponent {
            id,
            at: p("0", "0"),
            rotation: copperweft_units::Angle::ZERO,
        });
    assert!(
        apply(&mut board, &move_again).is_err(),
        "the lock has no effect"
    );
}
