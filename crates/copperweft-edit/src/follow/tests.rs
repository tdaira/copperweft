use copperweft_model::{Component, Footprint, Net, NetPin, Pad, PadShape, Via};
use copperweft_units::mm;

use super::*;
use crate::{ChangeSet, apply};

const TOP: CopperLayer = CopperLayer(0);
const BOTTOM: CopperLayer = CopperLayer(3);

fn p(x: &str, y: &str) -> Point {
    Point::new(mm(x).expect("x"), mm(y).expect("y"))
}

fn by(x: &str, y: &str) -> Vec2 {
    Vec2::new(mm(x).expect("x"), mm(y).expect("y"))
}

/// R1 (pad 1 at (5,5), pad 2 at (7,5)) and R2 (pad 1 at (12,8)).
/// R1.2 and R2.1 are on net A, R1.1 is on net B.
struct Fixture {
    board: Board,
    a: NetId,
    b: NetId,
    r1: ComponentId,
}

fn fixture() -> Fixture {
    let mut board = Board::new();
    let mut footprint = Footprint::new("P");
    for (name, at) in [("1", p("0", "0")), ("2", p("2", "0"))] {
        footprint.pads.push(Pad::smd(
            name,
            PadShape::Rect {
                width: mm("0.6").expect("w"),
                height: mm("0.6").expect("h"),
            },
            at,
        ));
    }
    let fp = board.footprints.insert(footprint);
    let r1 = board
        .components
        .insert(Component::new("R1", fp, p("5", "5")));
    board
        .components
        .insert(Component::new("R2", fp, p("12", "8")));
    let a = board.netlist.add(Net::new("A").with_pins([
        NetPin::new(PinRef::new("R1", "2")),
        NetPin::new(PinRef::new("R2", "1")),
    ]));
    let b = board
        .netlist
        .add(Net::new("B").with_pins([NetPin::new(PinRef::new("R1", "1"))]));
    Fixture { board, a, b, r1 }
}

fn add(board: &mut Board, net: Option<NetId>, layer: CopperLayer, points: &[Point]) -> TrackId {
    let mut track = Track::new(points.to_vec(), mm("0.2").expect("w"), layer);
    track.net = net;
    track.provenance = Provenance::generated(Author::AutoRoute);
    board.tracks.insert(track)
}

fn shape(board: &Board, id: TrackId) -> Vec<Point> {
    board.tracks.get(id).expect("track").points.clone()
}

fn done(board: &mut Board, changes: Vec<Change>) -> crate::Undo {
    let mut set = ChangeSet::new("test", Author::Human);
    for change in changes {
        set.push(change);
    }
    apply(board, &set).expect("a person's operation goes through")
}

/// Whether every segment is vertical, horizontal or 45°.
fn octilinear(points: &[Point]) -> bool {
    points.windows(2).all(|pair| {
        let d = pair[1] - pair[0];
        d.x == Nm::ZERO || d.y == Nm::ZERO || d.x.abs() == d.y.abs()
    })
}

/// Dragging a middle segment moves it parallel to itself, and its neighbours stretch and shrink keeping their direction. The moved track becomes the person's track.
#[test]
fn a_dragged_segment_moves_parallel_and_its_neighbours_stretch() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        None,
        TOP,
        &[p("0", "0"), p("0", "2"), p("4", "2"), p("4", "5")],
    );
    // A horizontal segment moves only vertically (the sideways part of the drag is thrown away)
    let changes = slide_segment(&f.board, id, 1, by("0.3", "1"), None).expect("moves");
    let undo = done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, id),
        vec![p("0", "0"), p("0", "3"), p("4", "3"), p("4", "5")]
    );
    assert_eq!(
        f.board.tracks.get(id).expect("track").provenance.author,
        Author::Human
    );
    // Undo puts back both the shape and the owner
    undo.revert(&mut f.board).expect("reverts");
    assert_eq!(
        shape(&f.board, id),
        vec![p("0", "0"), p("0", "2"), p("4", "2"), p("4", "5")]
    );
    assert_eq!(
        f.board.tracks.get(id).expect("track").provenance.author,
        Author::AutoRoute
    );
}

/// A 45° segment moves and stays 45°. The bend points are on the grid.
#[test]
fn a_diagonal_segment_stays_diagonal() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        None,
        TOP,
        &[p("0", "0"), p("2", "0"), p("4", "2"), p("6", "2")],
    );
    let changes = slide_segment(
        &f.board,
        id,
        1,
        by("0.93", "0"),
        Some(mm("0.5").expect("grid")),
    )
    .expect("moves");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, id),
        vec![p("0", "0"), p("3", "0"), p("5", "2"), p("6", "2")]
    );
}

/// An end connected to a pad is not moved. A short segment is added up to the moved segment.
#[test]
fn an_end_on_a_pad_stays_and_a_short_segment_joins_it() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        Some(f.b),
        TOP,
        &[p("5", "5"), p("5", "8"), p("9", "8")],
    );
    let changes = slide_segment(&f.board, id, 0, by("1", "0.4"), None).expect("moves");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, id),
        vec![p("5", "5"), p("6", "5"), p("6", "8"), p("9", "8")]
    );
}

/// When the end of a 45° segment is on a pad, the addition does not double back at an acute angle.
#[test]
fn a_join_on_a_diagonal_does_not_fold_back() {
    let mut f = fixture();
    let id = add(&mut f.board, Some(f.b), TOP, &[p("5", "5"), p("8", "8")]);
    let changes = slide_segment(&f.board, id, 0, by("1", "0"), None).expect("moves");
    done(&mut f.board, changes);
    let made = shape(&f.board, id);
    assert_eq!(
        made.first(),
        Some(&p("5", "5")),
        "the end on the pad does not move"
    );
    assert!(octilinear(&made), "{made:?}");
    for corner in made.windows(3) {
        assert!(
            (corner[1] - corner[0]).dot(corner[2] - corner[1]) >= 0,
            "doubled back at an acute angle: {made:?}"
        );
    }
}

/// Another track joined at the end stretches and shrinks just like a neighbouring segment of the same track. Its owner does not change.
#[test]
fn a_track_joined_at_the_end_follows() {
    let mut f = fixture();
    let dragged = add(
        &mut f.board,
        None,
        TOP,
        &[p("0", "0"), p("0", "2"), p("4", "2")],
    );
    let joined = add(&mut f.board, None, TOP, &[p("4", "2"), p("4", "5")]);
    let changes = slide_segment(&f.board, dragged, 1, by("0", "1"), None).expect("moves");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, dragged),
        vec![p("0", "0"), p("0", "3"), p("4", "3")]
    );
    assert_eq!(shape(&f.board, joined), vec![p("4", "3"), p("4", "5")]);
    assert_eq!(
        f.board.tracks.get(joined).expect("track").provenance.author,
        Author::AutoRoute,
        "a track that merely followed stays the machine's track"
    );
}

/// A track joined by a T part-way along the segment follows by stretching or shrinking its end.
#[test]
fn a_track_teed_onto_the_segment_follows() {
    let mut f = fixture();
    let dragged = add(&mut f.board, None, TOP, &[p("0", "2"), p("6", "2")]);
    let teed = add(&mut f.board, None, TOP, &[p("3", "5"), p("3", "2")]);
    let changes = slide_segment(&f.board, dragged, 0, by("0", "-1"), None).expect("moves");
    done(&mut f.board, changes);
    assert_eq!(shape(&f.board, dragged), vec![p("0", "1"), p("6", "1")]);
    assert_eq!(shape(&f.board, teed), vec![p("3", "5"), p("3", "1")]);
}

/// An end sitting on the middle of another track (the side of a T that sits on the other) is not moved; a segment is added.
#[test]
fn an_end_resting_on_another_track_stays() {
    let mut f = fixture();
    add(&mut f.board, None, TOP, &[p("0", "0"), p("6", "0")]);
    let dragged = add(
        &mut f.board,
        None,
        TOP,
        &[p("3", "0"), p("3", "4"), p("6", "4")],
    );
    let changes = slide_segment(&f.board, dragged, 0, by("1", "0"), None).expect("moves");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, dragged),
        vec![p("3", "0"), p("4", "0"), p("4", "4"), p("6", "4")]
    );
}

/// A point where three tracks meet is not moved (which track is the neighbour cannot be decided).
#[test]
fn a_junction_of_three_stays() {
    let mut f = fixture();
    let dragged = add(&mut f.board, None, TOP, &[p("0", "2"), p("4", "2")]);
    add(&mut f.board, None, TOP, &[p("4", "2"), p("4", "5")]);
    add(&mut f.board, None, TOP, &[p("4", "2"), p("7", "2")]);
    let changes = slide_segment(&f.board, dragged, 0, by("0", "1"), None).expect("moves");
    assert_eq!(changes.len(), 1, "only the dragged track is moved");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, dragged),
        vec![p("0", "3"), p("4", "3"), p("4", "2")]
    );
}

/// Moving beyond the length of the neighbouring segment folds the neighbouring segment away, and the addition starts from its root.
#[test]
fn a_segment_dragged_past_its_neighbour_is_joined_from_the_far_end() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        None,
        TOP,
        &[p("0", "0"), p("0", "2"), p("4", "2"), p("4", "5")],
    );
    let changes =
        slide_segment(&f.board, id, 1, by("0", "-2"), None).expect("exactly the length moves");
    assert_eq!(
        changes.first(),
        Some(&Change::ReshapeTrack {
            id,
            points: vec![p("0", "0"), p("4", "0"), p("4", "5")],
            provenance: Provenance {
                author: Author::Human,
                ..Provenance::generated(Author::AutoRoute)
            },
        }),
        "a neighbouring segment that became length 0 disappears"
    );
    let changes = slide_segment(&f.board, id, 1, by("0", "-3"), None).expect("moves beyond it too");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, id),
        vec![p("0", "0"), p("0", "-1"), p("4", "-1"), p("4", "5")],
        "the end (0,0) does not move"
    );
    // Even when both neighbours close in diagonally, fold and add (both ends stay put, and it stays vertical/horizontal/45°)
    let id = add(
        &mut f.board,
        None,
        TOP,
        &[p("20", "0"), p("22", "2"), p("24", "2"), p("26", "0")],
    );
    let changes = slide_segment(&f.board, id, 1, by("0", "-5"), None).expect("moves");
    done(&mut f.board, changes);
    let made = shape(&f.board, id);
    assert_eq!(made.first(), Some(&p("20", "0")), "{made:?}");
    assert_eq!(made.last(), Some(&p("26", "0")), "{made:?}");
    assert!(octilinear(&made), "{made:?}");
}

/// Even with **a segment too short to see that pulls the track to the centre of a pad**
/// next to it, the long segment can be moved (the shape that became "cannot be moved" in
/// the real window). The point inside the pad is not moved, and the addition starts from it.
#[test]
fn a_tiny_jog_next_to_the_segment_does_not_block_it() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        Some(f.b),
        TOP,
        &[p("5", "5"), p("5.03", "5.03"), p("11", "5.03")],
    );
    let changes = slide_segment(&f.board, id, 1, by("0", "-1"), None).expect("moves");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, id),
        vec![
            p("5", "5"),
            p("5.03", "5.03"),
            p("5.03", "4.03"),
            p("11", "4.03")
        ]
    );
    // A short segment outside a pad is folded away, and the addition starts from its root
    let open = add(
        &mut f.board,
        None,
        TOP,
        &[p("30", "5"), p("30.03", "5.03"), p("36", "5.03")],
    );
    let changes = slide_segment(&f.board, open, 1, by("0", "-1"), None).expect("moves");
    done(&mut f.board, changes);
    assert_eq!(
        shape(&f.board, open),
        vec![p("30", "5"), p("30", "4.03"), p("36", "4.03")]
    );
}

/// If another track joins part-way along the neighbouring segment, the move does not pass it.
#[test]
fn a_segment_cannot_pass_a_connection_on_its_neighbour() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        None,
        TOP,
        &[p("0", "0"), p("0", "4"), p("4", "4")],
    );
    add(&mut f.board, None, TOP, &[p("-3", "2"), p("0", "2")]);
    assert!(slide_segment(&f.board, id, 1, by("0", "-1"), None).is_ok());
    assert_eq!(
        slide_segment(&f.board, id, 1, by("0", "-3"), None),
        Err(SlideRefusal::TooFar)
    );
}

/// A locked track cannot be moved. An amount that moves nothing changes nothing.
#[test]
fn a_locked_track_is_refused_and_no_move_changes_nothing() {
    let mut f = fixture();
    let id = add(&mut f.board, None, TOP, &[p("0", "0"), p("4", "0")]);
    assert_eq!(
        slide_segment(&f.board, id, 0, by("3", "0"), None),
        Ok(Vec::new()),
        "a move along the segment is not a move"
    );
    f.board.tracks.get_mut(id).expect("track").provenance.locked = true;
    assert_eq!(
        slide_segment(&f.board, id, 0, by("0", "1"), None),
        Err(SlideRefusal::Locked)
    );
    assert_eq!(
        slide_segment(&f.board, id, 3, by("0", "1"), None),
        Err(SlideRefusal::Missing)
    );
}

/// Moving a component keeps the direction of the segment entering the pad and of the segment arriving there; only the position of the bend shifts.
#[test]
fn a_track_follows_a_moved_part_by_sliding_its_knee() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        Some(f.a),
        TOP,
        &[p("7", "5"), p("7", "8"), p("12", "8")],
    );
    let followed = follow_components(&f.board, &[(f.r1, p("6", "5"), Angle::ZERO)]);
    assert_eq!(followed.locked, 0);
    done(&mut f.board, followed.changes);
    assert_eq!(
        shape(&f.board, id),
        vec![p("8", "5"), p("8", "8"), p("12", "8")]
    );
    assert_eq!(
        f.board.tracks.get(id).expect("track").provenance.author,
        Author::AutoRoute,
        "a track that followed stays the machine's track"
    );
}

/// Even when moved to where shifting the bend alone cannot reach, the end stays connected and is rejoined with a 45° track.
#[test]
fn a_track_is_rejoined_when_the_knee_cannot_slide() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        Some(f.a),
        TOP,
        &[p("7", "5"), p("7", "8"), p("12", "8")],
    );
    let followed = follow_components(&f.board, &[(f.r1, p("11", "5"), Angle::ZERO)]);
    done(&mut f.board, followed.changes);
    let made = shape(&f.board, id);
    assert_eq!(made.first(), Some(&p("13", "5")), "{made:?}");
    assert_eq!(made.last(), Some(&p("12", "8")), "{made:?}");
    assert!(octilinear(&made), "{made:?}");
    assert!(made.len() <= 3, "too many bends were added: {made:?}");
}

/// Beyond a point where another track is connected (the side far from the component) nothing moves.
#[test]
fn a_followed_track_keeps_the_point_another_track_joins() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        Some(f.a),
        TOP,
        &[p("7", "5"), p("7", "8"), p("12", "8")],
    );
    let branch = add(&mut f.board, Some(f.a), TOP, &[p("9", "11"), p("9", "8")]);
    // If the bend shifted to (10,8) it would pass the branch at (9,8)
    let followed = follow_components(&f.board, &[(f.r1, p("8", "5"), Angle::ZERO)]);
    done(&mut f.board, followed.changes);
    let made = shape(&f.board, id);
    assert_eq!(made.first(), Some(&p("10", "5")), "{made:?}");
    assert_eq!(made.last(), Some(&p("12", "8")), "{made:?}");
    assert!(
        made.windows(2)
            .any(|pair| Segment::new(pair[0], pair[1]).distance_to_point(p("9", "8")) == Nm::ZERO),
        "the track left the branch point: {made:?}"
    );
    assert_eq!(shape(&f.board, branch), vec![p("9", "11"), p("9", "8")]);
}

/// A track of a single segment is rejoined with straight + one 45°.
#[test]
fn a_single_segment_is_rejoined_with_one_bend() {
    let mut f = fixture();
    let id = add(&mut f.board, Some(f.a), TOP, &[p("7", "5"), p("7", "12")]);
    let followed = follow_components(&f.board, &[(f.r1, p("6", "5"), Angle::ZERO)]);
    done(&mut f.board, followed.changes);
    let made = shape(&f.board, id);
    assert_eq!(made.first(), Some(&p("8", "5")));
    assert_eq!(made.last(), Some(&p("7", "12")));
    assert!(octilinear(&made) && made.len() == 3, "{made:?}");
}

/// A via inside a pad moves together with the component, and the track on the back connected to the via follows too.
#[test]
fn a_via_in_a_pad_moves_and_takes_its_tracks() {
    let mut f = fixture();
    let mut via = Via::new(
        p("7", "5"),
        mm("0.4").expect("diameter"),
        mm("0.2").expect("hole"),
        TOP,
        BOTTOM,
    );
    via.net = Some(f.a);
    let via = f.board.vias.insert(via);
    let back = add(
        &mut f.board,
        Some(f.a),
        BOTTOM,
        &[p("7", "5"), p("7", "9"), p("3", "9")],
    );
    let followed = follow_components(&f.board, &[(f.r1, p("5", "4"), Angle::ZERO)]);
    done(&mut f.board, followed.changes);
    assert_eq!(f.board.vias.get(via).expect("via").at, p("7", "4"));
    assert_eq!(
        shape(&f.board, back),
        vec![p("7", "4"), p("7", "9"), p("3", "9")]
    );
}

/// A track joining pads of the same component moves as a whole. It follows a rotation too.
#[test]
fn a_track_between_pads_of_one_part_moves_whole() {
    let mut f = fixture();
    // For the test, put the two pads of R1 on the same net
    f.board
        .netlist
        .get_mut(f.a)
        .expect("A")
        .pins
        .push(NetPin::new(PinRef::new("R1", "1")));
    f.board.netlist.get_mut(f.b).expect("B").pins.clear();
    let id = add(
        &mut f.board,
        Some(f.a),
        TOP,
        &[p("5", "5"), p("5", "6"), p("7", "6"), p("7", "5")],
    );
    let followed = follow_components(&f.board, &[(f.r1, p("6", "7"), Angle::ZERO)]);
    assert_eq!(followed.changes.len(), 1);
    done(&mut f.board, followed.changes);
    assert_eq!(
        shape(&f.board, id),
        vec![p("6", "7"), p("6", "8"), p("8", "8"), p("8", "7")]
    );
}

/// Locked tracks follow too (they are counted; the lock stays on). Tracks of another net
/// and tracks on another layer are not touched.
#[test]
fn locked_tracks_follow_and_unrelated_tracks_do_not() {
    let mut f = fixture();
    let locked = add(&mut f.board, Some(f.a), TOP, &[p("7", "5"), p("7", "8")]);
    f.board
        .tracks
        .get_mut(locked)
        .expect("track")
        .provenance
        .locked = true;
    let other_net = add(&mut f.board, Some(f.b), TOP, &[p("7", "5"), p("9", "5")]);
    let other_layer = add(&mut f.board, Some(f.a), BOTTOM, &[p("7", "5"), p("7", "2")]);
    let followed = follow_components(&f.board, &[(f.r1, p("6", "5"), Angle::ZERO)]);
    assert_eq!(followed.locked, 1);
    assert_eq!(followed.changes.len(), 1, "{:?}", followed.changes);
    done(&mut f.board, followed.changes);
    assert_eq!(shape(&f.board, locked).first(), Some(&p("8", "5")));
    assert!(f.board.tracks.get(locked).expect("track").provenance.locked);
    for id in [other_net, other_layer] {
        assert_eq!(shape(&f.board, id).first(), Some(&p("7", "5")));
    }
    // Nothing follows a component that does not move
    let still = follow_components(&f.board, &[(f.r1, p("5", "5"), Angle::ZERO)]);
    assert_eq!(still, Followed::default());
}

/// Rotating a component by 90° makes the end of the track follow the pad to where it turned.
#[test]
fn a_track_follows_a_rotated_part() {
    let mut f = fixture();
    let id = add(
        &mut f.board,
        Some(f.a),
        TOP,
        &[p("7", "5"), p("9", "5"), p("12", "8")],
    );
    let followed = follow_components(&f.board, &[(f.r1, p("5", "5"), Angle::from_deg(90))]);
    done(&mut f.board, followed.changes);
    let made = shape(&f.board, id);
    // Pad 2 turns 90° around (5,5) to (5,7)
    assert_eq!(made.first(), Some(&p("5", "7")), "{made:?}");
    assert_eq!(made.last(), Some(&p("12", "8")), "{made:?}");
    assert!(octilinear(&made), "{made:?}");
}
