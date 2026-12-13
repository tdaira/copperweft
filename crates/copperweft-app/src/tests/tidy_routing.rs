//! `board tidy`: copper that connects nothing is removed, machine tracks that
//! meet end to end become one, and needless bends go.

use super::example::*;
use super::*;
use copperweft_geom::Point;

/// ★ Tidying removes the machine-routed copper **that contributes nothing to
/// connectivity**: a track that merely leaves a pad, the via at its end, and the
/// part that runs on past a pad. **Tracks that connect things, and named tracks,
/// stay.**
///
/// The case built here: a track runs outwards from a pin of the flash while the
/// connection is made by another track passing under the component (the outer
/// track connects to nothing).
#[test]
fn copper_that_connects_nothing_is_removed_when_tidying() {
    use copperweft_model::{Author, CopperLayer, PinRef, Provenance, Track, Via};
    let project = with_board("prune");
    let mut app = App::open(Some(project.clone()), false);
    // Nets with just two pins, nearest pads first
    let pins = app.board.netlist.pin_index();
    let mut pads: std::collections::BTreeMap<u64, Vec<Point>> = std::collections::BTreeMap::new();
    for component in app.board.components.values() {
        let footprint = app
            .board
            .footprints
            .get(component.footprint)
            .expect("a footprint");
        for pad in &footprint.pads {
            let pin = PinRef::new(component.reference.clone(), pad.name.clone());
            if let Some(net) = pins.get(&pin) {
                pads.entry(net.raw()).or_default().push(
                    pad.local_transform()
                        .then(component.transform())
                        .apply(Point::new(Nm::ZERO, Nm::ZERO)),
                );
            }
        }
    }
    let mut pairs: Vec<(u64, Point, Point)> = pads
        .into_iter()
        .filter(|(_, at)| at.len() == 2 && at[0] != at[1])
        .map(|(net, at)| (net, at[0], at[1]))
        .collect();
    pairs.sort_by_key(|(net, a, b)| (a.distance_sq(*b), *net));
    let unrouted = |app: &mut App| count(&app.board_check(), "unrouted");
    let before = unrouted(&mut app);
    let ids: std::collections::BTreeMap<u64, copperweft_model::NetId> =
        pins.values().map(|id| (id.raw(), *id)).collect();
    let line = |net: u64, author: Author, points: Vec<Point>| {
        let mut track = Track::new(points, Nm::new(127_000), CopperLayer(0))
            .with_provenance(Provenance::generated(author));
        track.net = ids.get(&net).copied();
        track
    };
    // Pick one pair that is not connected yet and join it with a straight track.
    // **The main track runs on past the destination pad**
    let mut chosen = None;
    for (net, a, b) in pairs {
        let (dx, dy) = ((b.x - a.x).as_nm(), (b.y - a.y).as_nm());
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let step = |by: i64| {
            let long = ((dx * dx + dy * dy) as f64).sqrt();
            Point::new(
                Nm::new((dx as f64 / long * by as f64) as i64),
                Nm::new((dy as f64 / long * by as f64) as i64),
            )
        };
        let past = Point::new(b.x + step(700_000).x, b.y + step(700_000).y);
        let main = app
            .board
            .tracks
            .insert(line(net, Author::AutoRoute, vec![a, past]));
        if unrouted(&mut app) + 1 == before {
            // A track that merely leaves the starting pad in the opposite
            // direction, and the via at its end
            let out = Point::new(a.x - step(800_000).x, a.y - step(800_000).y);
            chosen = Some((net, a, b, out, main));
            break;
        }
        app.board.tracks.remove(main);
    }
    let (net, a, b, out, main) = chosen.expect("an unconnected two-pin net");
    let stub = app
        .board
        .tracks
        .insert(line(net, Author::AutoRoute, vec![a, out]));
    let mut via = Via::new(
        out,
        Nm::new(450_000),
        Nm::new(200_000),
        CopperLayer(0),
        CopperLayer(3),
    );
    via.net = app.board.tracks.get(main).expect("the main track").net;
    via.provenance = Provenance::generated(Author::AutoRoute);
    let via = app.board.vias.insert(via);
    // A named track is not touched even though it, too, connects nothing
    let side = Point::new(b.x - (out.y - a.y), b.y + (out.x - a.x));
    let named = app
        .board
        .tracks
        .insert(line(net, Author::Agent, vec![b, side]));
    let errors = count(&app.board_check(), "drc_errors");

    let report = app.tidy_routing();
    assert_eq!(report["reverted"].as_bool(), Some(false), "{report}");
    assert!(
        app.board.tracks.get(stub).is_none(),
        "the track that merely leaves the pad remained"
    );
    assert!(
        app.board.vias.get(via).is_none(),
        "the via at its end remained"
    );
    let kept = app
        .board
        .tracks
        .get(main)
        .expect("the track that connects stays");
    assert_eq!(kept.points[0], a);
    // The foot is dropped onto a diagonal track, so 1nm of rounding is allowed
    let end = *kept.points.last().expect("an end");
    assert!(
        end.distance(b) <= Nm::new(10),
        "the part past the pad is trimmed back to the pad: {end:?} / {b:?}"
    );
    assert_eq!(
        app.board.tracks.get(named).expect("the named track").points,
        vec![b, side]
    );
    assert!(count(&report, "removed_tracks") >= 1, "{report}");
    assert!(count(&report, "removed_vias") >= 1, "{report}");
    assert!(count(&report, "trimmed_tracks") >= 1, "{report}");
    let after = app.board_check();
    assert_eq!(
        count(&after, "unrouted") + 1,
        before,
        "the connectivity changed"
    );
    assert!(count(&after, "drc_errors") <= errors);
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Machine tracks that connect end to end are merged into one (the router
/// routes "from the pad to the grid point" and "from the grid point onwards" as
/// separate tracks. Left separate, a bend cannot be removed across the joint).
/// **Not merged where a third track arrives, nor with a named track.**
#[test]
fn machine_tracks_that_meet_end_to_end_become_one() {
    use copperweft_model::{Author, CopperLayer, Provenance, Track};
    let project = with_board("merge");
    let mut app = App::open(Some(project.clone()), false);
    let net = |app: &App, name: &str| app.board.netlist.find_by_name(name).expect(name).0;
    let at = |x: i64, y: i64| Point::new(Nm::new(x * 1_000), Nm::new(y * 1_000));
    let line = |app: &App, name: &str, author: Author, points: Vec<Point>| {
        Track::new(points, Nm::new(127_000), CopperLayer(0))
            .with_net(net(app, name))
            .with_provenance(Provenance::generated(author))
    };
    let tracks_before = app.board.tracks.len();
    // 1. Two tracks meet at an end (one runs the other way)
    let first = app.board.tracks.insert(line(
        &app,
        "SWO",
        Author::AutoRoute,
        vec![at(-4_000, -13_500), at(-4_000, -12_500)],
    ));
    let second = app.board.tracks.insert(line(
        &app,
        "SWO",
        Author::AutoRoute,
        vec![at(-3_000, -11_500), at(-4_000, -12_500)],
    ));
    // 2. Three tracks arrive at the same point (a branch)
    for end in [at(0, -13_500), at(1_000, -12_500), at(-1_000, -12_500)] {
        app.board.tracks.insert(line(
            &app,
            "SWDIO",
            Author::AutoRoute,
            vec![at(0, -12_500), end],
        ));
    }
    // 3. One of the two is a named track
    app.board.tracks.insert(line(
        &app,
        "FLASH_SCK",
        Author::AutoRoute,
        vec![at(3_000, -13_500), at(3_000, -12_500)],
    ));
    app.board.tracks.insert(line(
        &app,
        "FLASH_SCK",
        Author::Agent,
        vec![at(3_000, -12_500), at(4_000, -11_500)],
    ));

    assert_eq!(app.merge_chains(), 1);
    assert_eq!(app.board.tracks.len(), tracks_before + 6);
    let joined: Vec<Vec<Point>> = [first, second]
        .into_iter()
        .filter_map(|id| app.board.tracks.get(id))
        .map(|track| track.points.clone())
        .collect();
    assert_eq!(joined.len(), 1, "still two, or both disappeared");
    let mut points = joined[0].clone();
    if points[0] != at(-4_000, -13_500) {
        points.reverse();
    }
    assert_eq!(
        points,
        vec![
            at(-4_000, -13_500),
            at(-4_000, -12_500),
            at(-3_000, -11_500)
        ]
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}

/// ★ Needless bends in machine tracks (a 45° right after a 90°, a small jog) are
/// rejoined as straight + one 45°. **Not fixed where it would collide. Named
/// tracks and locked tracks are not touched.**
#[test]
fn needless_bends_in_machine_routing_are_removed() {
    use copperweft_model::{Author, CopperLayer, Provenance, Track};
    let project = with_board("tidy");
    let mut app = App::open(Some(project.clone()), false);
    let net = |app: &App, name: &str| app.board.netlist.find_by_name(name).expect(name).0;
    let at = |x: i64, y: i64| Point::new(Nm::new(x * 1_000), Nm::new(y * 1_000));
    let line = |app: &App, name: &str, author: Author, points: Vec<Point>| {
        Track::new(points, Nm::new(127_000), CopperLayer(0))
            .with_net(net(app, name))
            .with_provenance(Provenance::generated(author))
    };
    // Put tracks with quirks in the empty area at the bottom of the board (the
    // components are at y ≥ -10.4mm)
    // 1. A small jog (vertical → 0.03mm horizontal → vertical)
    let jog = vec![
        at(-4_000, -13_500),
        at(-4_000, -12_800),
        at(-3_970, -12_800),
        at(-3_970, -11_800),
    ];
    // 2. A 45° right after a 90° (vertical → horizontal → diagonal). A track of
    // another net lies on the path the diagonal rejoin would take
    let blocked = vec![
        at(0, -13_500),
        at(0, -12_500),
        at(1_000, -12_500),
        at(1_500, -12_000),
    ];
    let wall = vec![at(750, -12_950), at(950, -12_950)];
    // 3. The same shape as 2, with nothing in the way
    let free = vec![
        at(-2_500, -13_500),
        at(-2_500, -12_500),
        at(-1_500, -12_500),
        at(-1_000, -12_000),
    ];
    let jog_id = app
        .board
        .tracks
        .insert(line(&app, "SWO", Author::AutoRoute, jog.clone()));
    let blocked_id =
        app.board
            .tracks
            .insert(line(&app, "SWDIO", Author::AutoRoute, blocked.clone()));
    app.board
        .tracks
        .insert(line(&app, "SWDCLK", Author::Agent, wall));
    let free_id = app
        .board
        .tracks
        .insert(line(&app, "FLASH_SCK", Author::AutoRoute, free.clone()));
    // 4. A named track is not touched even with the same quirk
    let named: Vec<Point> = free
        .iter()
        .map(|point| Point::new(point.x, point.y + Nm::new(1_500_000)))
        .collect();
    let named_id = app
        .board
        .tracks
        .insert(line(&app, "FLASH_CS", Author::Agent, named.clone()));
    // 5. Nor is a machine track somebody locked (`board lock`)
    let locked: Vec<Point> = free
        .iter()
        .map(|point| Point::new(point.x - Nm::new(4_000_000), point.y))
        .collect();
    let locked_id = app.board.tracks.insert(
        line(&app, "FLASH_SCK", Author::AutoRoute, locked.clone())
            .with_provenance(Provenance::generated(Author::AutoRoute).locked()),
    );

    let before = app.board_check();
    // Look only at the bend-removing stage (the tracks placed here connect to
    // nothing, so running the whole tidy would remove them as "copper that
    // contributes nothing to connectivity")
    let report = app.straighten_bends();
    assert_eq!(count(&report, "left_alone"), 0, "{report}");
    let points = |app: &App, id| app.board.tracks.get(id).expect("a track").points.clone();

    let tidy_jog = points(&app, jog_id);
    assert_eq!(tidy_jog.len(), 3, "the jog remained: {tidy_jog:?}");
    assert_eq!((tidy_jog[0], tidy_jog[2]), (jog[0], jog[3]), "an end moved");

    let tidy_free = points(&app, free_id);
    assert!(tidy_free.len() < free.len(), "{tidy_free:?}");
    assert_eq!(
        (tidy_free[0], *tidy_free.last().expect("an end")),
        (free[0], free[3])
    );

    assert_eq!(
        points(&app, blocked_id),
        blocked,
        "took a rejoin that collides"
    );
    assert_eq!(points(&app, named_id), named, "touched a named track");
    assert_eq!(points(&app, locked_id), locked, "touched a locked track");

    // The checks have not got worse
    let after = app.board_check();
    assert!(
        count(&after, "drc_errors") <= count(&before, "drc_errors"),
        "{after}"
    );
    assert!(
        count(&after, "unrouted") <= count(&before, "unrouted"),
        "{after}"
    );
    let _ = std::fs::remove_dir_all(project.parent().expect("the parent"));
}
