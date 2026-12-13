//! Makes the tracks connected to something that moved follow it.
//!
//! When a person drags one segment of a track or moves a component, the shapes are
//! repaired with the connections kept.
//! **This only computes shapes and returns [`Change`]s**; it does not touch the board.
//! Committing (and undoing) is done by the caller, gathered into one
//! [`crate::ChangeSet`] -- the one step that moved something and the tracks that
//! followed come back with the same single undo. What is shown before release (where the
//! tracks will go) comes from the same computation.
//!
//! # What counts as "connected"
//!
//! Things on the same net and the same layer whose **copper overlaps**:
//!
//! - the end of another track is inside this track's copper (end to end, or a T onto the middle of the track)
//! - the copper of a via lies over this track's centre line
//! - a point of the track is inside the copper of a pad
//!
//! The centre lines are not required to coincide exactly. The tidying after autorouting
//! only looks at "the checks do not get worse", so T junctions whose end is slightly
//! off the centre line do exist.
//!
//! # Dragging a segment ([`slide_segment`])
//!
//! - The segment moves **parallel to itself**. Its direction does not change (a 45° track stays 45°)
//! - The segments on either side **stretch and shrink, keeping their direction**. This is
//!   the same whether the neighbour is a segment of the same track or a segment of another
//!   track joined at the end (whether it was drawn as one track is not visible to a person)
//! - **Pads, vias and junctions of three or more tracks are not moved.** An end connected
//!   to one stays at its original point, and a short segment is added to reach the moved segment
//! - Another track joined by a T part-way along the segment follows by stretching or shrinking its end
//! - When the move goes beyond the length of the neighbouring segment, **the neighbouring
//!   segment is folded away and the addition starts from its root.** Autorouted tracks
//!   often have an invisible segment of about 0.03mm that pulls them to the centre of a
//!   pad. If that could not be passed, grabbing a long segment would only ever say "cannot
//!   be moved"
//! - If another track joins part-way along the neighbouring segment, the folding stops
//!   there. **A move that would pass a connection and cut it, or that would flip the
//!   dragged segment itself over, is refused**
//!
//! # Following a component ([`follow_components`])
//!
//! - Track points and vias inside a pad that moved move together with the pad
//! - For the rest of the track, **only the one or two segments at the end** are repaired. Tried in order:
//!   1. Keep the direction of both segments and shift only the position of the bend (the direction of entry into the pad does not change)
//!   2. From the point two back, leave in the same direction as before and join with "straight + one 45°"
//!   3. Rejoin only the last segment with "straight + one 45°" (one more bend)
//! - The range that is rejoined **stops at a point where another track, a via or a pad
//!   that does not move is connected.** Beyond it (the side far from the component) not a single point moves
//! - **Locked tracks and vias follow too** (the count is returned and the caller tells the
//!   person). The lock is a mark for "the machine does not change it on its own, and a
//!   person does not grab and change it directly", not a mark for cutting the connection
//!   when a person moves a component. Leaving behind the tracks routed by name (which
//!   are locked) would break the connection whenever their component moves
//!
//! # What it does not do
//!
//! It does not look at clearance (it does not shove). If the move makes things collide,
//! the checks report it as a violation.
//! Following is responsible only for "keeping the connections".

use std::collections::{BTreeMap, BTreeSet};

use copperweft_geom::{Containment, Contour, Point, Segment, Transform, Vec2};
use copperweft_i18n::tr;
use copperweft_model::{
    Author, Board, ComponentId, CopperLayer, NetId, PadKind, PinRef, Provenance, Side, Track,
    TrackId, ViaId,
};
use copperweft_units::{Angle, Nm};

use crate::Change;

/// The distance treated as "the same point". Absorbs rounding jitter.
const TOUCH: Nm = Nm::new(1_000);

/// Why a segment could not be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideRefusal {
    /// There is no such track or segment.
    Missing,
    /// A locked track.
    Locked,
    /// It would pass a connection part-way along the neighbouring segment. Or the dragged segment itself would flip over.
    TooFar,
}

impl SlideRefusal {
    /// The reason shown to the person.
    pub fn reason(self) -> &'static str {
        match self {
            SlideRefusal::Missing => tr!("The segment to move was not found"),
            SlideRefusal::Locked => tr!("A locked track cannot be moved (unlock it first)"),
            SlideRefusal::TooFar => tr!(
                "It cannot be moved that far (it would pass a connection on the way, or the segment would flip over)"
            ),
        }
    }
}

/// The result of following components.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Followed {
    /// The changes that reshape tracks and move vias.
    pub changes: Vec<Change>,
    /// Of the tracks and vias made to follow, how many are locked.
    pub locked: usize,
}

// ---- Computing shapes -----------------------------------------------------

/// Whether they point the same way (parallel, and not opposite).
fn same_way(u: Vec2, w: Vec2) -> bool {
    u.cross(w) == 0 && u.dot(w) > 0
}

fn is_zero(u: Vec2) -> bool {
    u.x == Nm::ZERO && u.y == Nm::ZERO
}

/// Division that rounds to nearest.
fn div_round(n: i128, d: i128) -> i128 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    if n >= 0 {
        (n + d / 2) / d
    } else {
        -((-n + d / 2) / d)
    }
}

fn nm(value: i128) -> Nm {
    Nm::new(i64::try_from(value).expect("a coordinate inside the board"))
}

/// The intersection of the line `p + t·d` and the line `q + u·e`. `None` if they are parallel.
fn meet(p: Point, d: Vec2, q: Point, e: Vec2) -> Option<Point> {
    let den = d.cross(e);
    if den == 0 {
        return None;
    }
    let t = (q - p).cross(e);
    Some(Point::new(
        p.x + nm(div_round(i128::from(d.x.as_nm()) * t, den)),
        p.y + nm(div_round(i128::from(d.y.as_nm()) * t, den)),
    ))
}

/// Removes coincident points, points part-way along a straight run, and stretches that double back over themselves.
pub fn simplified(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for &point in points {
        if out.last() == Some(&point) {
            continue;
        }
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            if (b - a).cross(point - b) != 0 {
                break;
            }
            // On the same line. If it continues straight the point in between is not needed.
            // If it doubles back, the part that went out and came back only traces the same
            // copper twice, so it is removed
            out.pop();
        }
        if out.last() != Some(&point) {
            out.push(point);
        }
    }
    out
}

/// The two ways of joining two points with "straight + one 45°" (straight first, or 45° first).
fn joins(from: Point, to: Point) -> Vec<Vec<Point>> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let run = dx.abs().min(dy.abs());
    let step = Vec2::new(run * dx.signum(), run * dy.signum());
    let mut found: Vec<Vec<Point>> = Vec::new();
    for corner in [to - step, from + step] {
        let mut points = vec![from];
        if corner != from && corner != to {
            points.push(corner);
        }
        if to != from {
            points.push(to);
        }
        if !found.contains(&points) {
            found.push(points);
        }
    }
    found
}

/// The index of the segment nearest to a point (`points[n]` to `points[n + 1]`).
pub fn nearest_segment(points: &[Point], at: Point) -> Option<usize> {
    points
        .windows(2)
        .enumerate()
        .min_by_key(|(_, pair)| Segment::new(pair[0], pair[1]).distance_sq_to_point(at))
        .map(|(index, _)| index)
}

// ---- Reading the connections ----------------------------------------------

/// What is connected to a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The end of another track (the far end if `last`).
    TrackEnd {
        id: TrackId,
        last: bool,
    },
    /// An end of this track sits on the middle of another track (the side of a T that sits on the other).
    TrackBody,
    Via(ViaId),
    Pad(ComponentId),
}

/// A place on a track where something is connected.
#[derive(Debug, Clone, Copy)]
struct Hold {
    /// The position of the other thing (the end of another track, the centre of a via, a track point inside a pad).
    at: Point,
    /// Within this distance it is treated as "connected to this point".
    reach: Nm,
    by: Held,
}

impl Hold {
    fn near(&self, point: Point) -> bool {
        self.at.distance(point) <= self.reach
    }

    fn on(&self, segment: Segment) -> bool {
        segment.distance_to_point(self.at) <= self.reach
    }
}

/// Whether the pad has copper on the layer. **Read the same way as the checks (`copperweft-drc`)**: the front is layer 1, the back is layer 4.
fn pad_is_on(
    pad: &copperweft_model::Pad,
    side: Side,
    layer: CopperLayer,
    bottom: CopperLayer,
) -> bool {
    match pad.kind {
        PadKind::ThroughHole { .. } => true,
        PadKind::NonPlated { .. } => false,
        PadKind::Smd => {
            let face = if side == Side::Bottom {
                pad.side.flipped()
            } else {
                pad.side
            };
            match face {
                Side::Top => layer == CopperLayer::TOP,
                Side::Bottom => layer == bottom,
            }
        }
    }
}

fn via_spans(via: &copperweft_model::Via, layer: CopperLayer) -> bool {
    layer >= via.from.min(via.to) && layer <= via.from.max(via.to)
}

fn inside(outline: &Contour, point: Point) -> bool {
    outline.contains_point(point) != Containment::Outside
}

/// Everything connected to track `id`.
fn holds(board: &Board, id: TrackId, track: &Track) -> Vec<Hold> {
    let mut found = Vec::new();
    let near = |point: Point, reach: Nm| {
        track
            .points
            .windows(2)
            .any(|pair| Segment::new(pair[0], pair[1]).distance_to_point(point) <= reach)
    };
    for (other_id, other) in board.tracks.iter() {
        if *other_id == id || other.layer != track.layer || other.net != track.net {
            continue;
        }
        let reach = (track.width.max(other.width) / 2).max(TOUCH);
        let ends = [(other.points.first(), false), (other.points.last(), true)];
        for (end, last) in ends {
            if let Some(end) = end
                && near(*end, reach)
            {
                found.push(Hold {
                    at: *end,
                    reach,
                    by: Held::TrackEnd {
                        id: *other_id,
                        last,
                    },
                });
            }
        }
        // An end of this track sits on the middle of the other (not coinciding with the other's end)
        for own in [track.points.first(), track.points.last()]
            .into_iter()
            .flatten()
        {
            let on_body = other
                .points
                .windows(2)
                .any(|pair| Segment::new(pair[0], pair[1]).distance_to_point(*own) <= reach);
            let at_end = ends
                .iter()
                .any(|(end, _)| end.is_some_and(|end| end.distance(*own) <= reach));
            if on_body && !at_end {
                found.push(Hold {
                    at: *own,
                    reach,
                    by: Held::TrackBody,
                });
            }
        }
    }
    for (via_id, via) in board.vias.iter() {
        let reach = (via.diameter / 2).max(TOUCH);
        if via.net == track.net && via_spans(via, track.layer) && near(via.at, reach) {
            found.push(Hold {
                at: via.at,
                reach,
                by: Held::Via(*via_id),
            });
        }
    }
    let pins = board.netlist.pin_index();
    for (component_id, component) in board.components.iter() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            let net = pins
                .get(&PinRef::new(component.reference.clone(), pad.name.clone()))
                .copied();
            if net != track.net
                || !pad_is_on(pad, component.side, track.layer, board.stackup.bottom())
            {
                continue;
            }
            if !track
                .points
                .iter()
                .any(|point| pad.bounds_in_board(placement).contains(*point))
            {
                continue;
            }
            let outline = pad.outline_in_board(placement, TOUCH);
            for point in &track.points {
                if inside(&outline, *point) {
                    found.push(Hold {
                        at: *point,
                        reach: TOUCH,
                        by: Held::Pad(*component_id),
                    });
                }
            }
        }
    }
    found
}

/// Whether the far end of the segment going from `far` to `old` may be replaced with
/// `new`. It must **not flip over and not pass `stops`**. Going as far as exactly
/// coinciding (length 0) is allowed.
fn reaches(far: Point, old: Point, new: Point, stops: &[Point]) -> bool {
    let along = old - far;
    let segment = Segment::new(far, old);
    (new - far).dot(along) >= 0
        && stops
            .iter()
            .all(|stop| (new - segment.closest_point(*stop)).dot(along) >= 0)
}

// ---- Dragging a segment ---------------------------------------------------

/// The displacement, from the ends of the segment, to (a point on) the line the segment lies on after the move.
///
/// For a vertical, horizontal or 45° segment it is rounded so that **the intercept of
/// the line changes by a multiple of the grid** (the bend points do not leave the grid).
/// A segment at an odd angle is moved as is, in the perpendicular direction.
/// Returns `(displacement of the start end, displacement of the finish end)`. For a 45°
/// segment the two differ -- when an end is extended, the side that does not double back
/// at an acute angle is chosen.
fn shift_of(direction: Vec2, drag: Vec2, grid: Option<Nm>) -> (Vec2, Vec2) {
    let snap = |value: Nm| -> Nm {
        match grid {
            Some(grid) if grid > Nm::ZERO => {
                let grid = grid.as_nm();
                Nm::new((value.as_nm() + grid / 2).div_euclid(grid) * grid)
            }
            _ => value,
        }
    };
    if direction.x == Nm::ZERO {
        let shift = Vec2::new(snap(drag.x), Nm::ZERO);
        return (shift, shift);
    }
    if direction.y == Nm::ZERO {
        let shift = Vec2::new(Nm::ZERO, snap(drag.y));
        return (shift, shift);
    }
    if direction.x.abs() == direction.y.abs() {
        // How much the c of the line x ∓ y = c changes. (k, 0) and (0, ∓k) move it to the same line
        let rising = direction.x.signum() == direction.y.signum();
        let amount = snap(if rising {
            drag.x - drag.y
        } else {
            drag.x + drag.y
        });
        let across = Vec2::new(amount, Nm::ZERO);
        let up = Vec2::new(Nm::ZERO, if rising { -amount } else { amount });
        // Shift the start end in the direction of the segment and the finish end against it (the addition makes an obtuse angle)
        return if across.dot(direction) >= 0 {
            (across, up)
        } else {
            (up, across)
        };
    }
    let normal = Vec2::new(-direction.y, direction.x);
    let (along, whole) = (drag.dot(normal), normal.dot(normal));
    let shift = Vec2::new(
        nm(div_round(i128::from(normal.x.as_nm()) * along, whole)),
        nm(div_round(i128::from(normal.y.as_nm()) * along, whole)),
    );
    (shift, shift)
}

/// What to do with one end of the segment.
struct EndPlan {
    /// The points of the moved track at this end (in path order; two points if a segment is added).
    own: Vec<Point>,
    /// Another track that follows, and its new shape.
    follower: Option<(TrackId, Vec<Point>)>,
}

/// Drags segment `segment` (`points[segment]` to `points[segment + 1]`) of track `id` by `drag`.
///
/// Returns the changes to the shape of the moved track and of the tracks that follow.
/// The moved track **becomes the person's track** (the next autoroute must not throw
/// away a track whose shape a person decided). The owner of a track that merely follows
/// is not changed. Empty if nothing changes.
pub fn slide_segment(
    board: &Board,
    id: TrackId,
    segment: usize,
    drag: Vec2,
    grid: Option<Nm>,
) -> Result<Vec<Change>, SlideRefusal> {
    let track = board.tracks.get(id).ok_or(SlideRefusal::Missing)?;
    if segment + 1 >= track.points.len() {
        return Err(SlideRefusal::Missing);
    }
    if track.provenance.locked {
        return Err(SlideRefusal::Locked);
    }
    let points = &track.points;
    let (a, b) = (points[segment], points[segment + 1]);
    let direction = b - a;
    if is_zero(direction) {
        return Err(SlideRefusal::Missing);
    }
    let (shift_a, shift_b) = shift_of(direction, drag, grid);
    if is_zero(shift_a) {
        return Ok(Vec::new());
    }
    let origin = a + shift_a;
    let held = holds(board, id, track);
    // The foot dropped from a point onto the line after the move. For a vertical or
    // horizontal segment it is the perpendicular. For a 45° segment it is whichever of
    // vertical and horizontal makes the addition an obtuse angle (`forward`: whether going
    // from the point to the foot is in the direction of the segment)
    let foot = |point: Point, forward: bool| -> Point {
        let unit = |x: i64, y: i64| Vec2::new(Nm::new(x), Nm::new(y));
        let diagonal = direction.x.abs() == direction.y.abs();
        let ways = if diagonal {
            vec![unit(1, 0), unit(0, 1)]
        } else {
            vec![Vec2::new(-direction.y, direction.x)]
        };
        let feet: Vec<Point> = ways
            .into_iter()
            .filter_map(|way| meet(point, way, origin, direction))
            .collect();
        feet.iter()
            .copied()
            .find(|foot| {
                let along = (*foot - point).dot(direction);
                if forward { along >= 0 } else { along <= 0 }
            })
            .or_else(|| feet.first().copied())
            .unwrap_or(point)
    };

    // `shapes` is the current shape of the tracks that follow (both ends can connect to the same track, so it is read as it accumulates)
    let plan = |shapes: &mut BTreeMap<TrackId, Vec<Point>>,
                own_index: usize,
                inner: Option<usize>,
                stub: Point,
                start: bool| {
        let at = points[own_index];
        let here: Vec<&Hold> = held.iter().filter(|hold| hold.near(at)).collect();
        // Keep the original point and add a segment up to the moved segment
        let kept = || EndPlan {
            own: if start {
                vec![at, stub]
            } else {
                vec![stub, at]
            },
            follower: None,
        };
        if let Some(inner) = inner {
            // There is a neighbouring segment within the same track
            if !here.is_empty() {
                return Ok(kept());
            }
            let far = points[inner];
            let Some(new) = meet(far, at - far, origin, direction) else {
                return Ok(kept());
            };
            let neighbour = Segment::new(far, at);
            let stops: Vec<Point> = held
                .iter()
                .filter(|hold| hold.on(neighbour))
                .map(|hold| hold.at)
                .collect();
            if !reaches(far, at, new, &stops) {
                // **Beyond the length of the neighbouring segment.** Fold the neighbouring
                // segment away and add from its root (or from a connection part-way along,
                // if there is one) up to the moved segment
                let limit = stops
                    .iter()
                    .map(|stop| neighbour.closest_point(*stop))
                    .min_by_key(|stop| stop.distance_sq(at))
                    .unwrap_or(far);
                let dropped = foot(limit, start);
                if limit == far {
                    return Ok(EndPlan {
                        own: vec![dropped],
                        follower: None,
                    });
                }
                // If the addition goes back along the neighbouring segment, it passes the connection point. Refuse instead of cutting
                let back = dropped - limit;
                if back.cross(at - far) == 0 && back.dot(at - far) < 0 {
                    return Err(SlideRefusal::TooFar);
                }
                return Ok(EndPlan {
                    own: if start {
                        vec![limit, dropped]
                    } else {
                        vec![dropped, limit]
                    },
                    follower: None,
                });
            }
            return Ok(EndPlan {
                own: vec![new],
                follower: None,
            });
        }
        match here.as_slice() {
            // An end connected to nothing simply moves
            [] => Ok(EndPlan {
                own: vec![stub],
                follower: None,
            }),
            // **Connected at the end to exactly one other track.** Treat the end segment of that track as the neighbouring segment
            [
                Hold {
                    by: Held::TrackEnd { id: other_id, last },
                    ..
                },
            ] => {
                let Some(other) = board.tracks.get(*other_id) else {
                    return Ok(kept());
                };
                let shape = shapes
                    .get(other_id)
                    .cloned()
                    .unwrap_or_else(|| other.points.clone());
                if other.provenance.locked || shape.len() < 2 {
                    return Ok(kept());
                }
                let (end, far) = if *last {
                    (shape[shape.len() - 1], shape[shape.len() - 2])
                } else {
                    (shape[0], shape[1])
                };
                // If the end is on the middle of the other track (a T), the other is not moved
                let Some(new) = meet(far, end - far, origin, direction) else {
                    return Ok(kept());
                };
                let neighbour = Segment::new(far, end);
                let stops: Vec<Point> = holds(board, *other_id, other)
                    .iter()
                    .filter(|hold| hold.on(neighbour) && !hold.near(end))
                    .map(|hold| hold.at)
                    .collect();
                // If it goes beyond the length of the other's segment, add a segment without moving the other
                if !reaches(far, end, new, &stops) {
                    return Ok(kept());
                }
                let mut moved = shape;
                if *last {
                    let index = moved.len() - 1;
                    moved[index] = new;
                } else {
                    moved[0] = new;
                }
                shapes.insert(*other_id, moved.clone());
                Ok(EndPlan {
                    own: vec![new],
                    follower: Some((*other_id, moved)),
                })
            }
            // A pad, a via or a junction
            _ => Ok(kept()),
        }
    };

    let attempt = |stub_a: Point, stub_b: Point| -> Result<(EndPlan, EndPlan), SlideRefusal> {
        let mut shapes = BTreeMap::new();
        let start = plan(&mut shapes, segment, segment.checked_sub(1), stub_a, true)?;
        let end = plan(
            &mut shapes,
            segment + 1,
            (segment + 2 < points.len()).then_some(segment + 2),
            stub_b,
            false,
        )?;
        // Do not go past where the neighbours close in and the moved segment itself vanishes or flips over
        let (from, to) = (
            *start.own.last().expect("at least one point"),
            *end.own.first().expect("at least one point"),
        );
        if (to - from).dot(direction) <= 0 {
            return Err(SlideRefusal::TooFar);
        }
        Ok((start, end))
    };
    // When both ends of a 45° segment are extended, choosing the obtuse side at each end
    // makes the ends cross and flip over on a short segment. In that case shift both ends the same way
    let (start, end) = attempt(a + shift_a, b + shift_b)
        .or_else(|_| attempt(a + shift_a, b + shift_a))
        .or_else(|_| attempt(a + shift_b, b + shift_b))?;

    let mut made = points[..segment].to_vec();
    made.extend(&start.own);
    made.extend(&end.own);
    made.extend(&points[segment + 2..]);
    let made = simplified(&made);
    if made.len() < 2 {
        return Err(SlideRefusal::TooFar);
    }
    let mut followers: BTreeMap<TrackId, Vec<Point>> = BTreeMap::new();
    for (other_id, shape) in [start.follower, end.follower].into_iter().flatten() {
        followers.insert(other_id, shape);
    }

    // Tracks joined by a T part-way along the segment. Stretch or shrink the end, in its own direction, to the new line
    let dragged = Segment::new(a, b);
    for hold in &held {
        let Held::TrackEnd { id: other_id, last } = hold.by else {
            continue;
        };
        if !hold.on(dragged) || hold.near(a) || hold.near(b) || followers.contains_key(&other_id) {
            continue;
        }
        let Some(other) = board.tracks.get(other_id) else {
            continue;
        };
        if other.points.len() < 2 {
            continue;
        }
        let mut shape = other.points.clone();
        let (end, far) = if last {
            (shape[shape.len() - 1], shape[shape.len() - 2])
        } else {
            (shape[0], shape[1])
        };
        let neighbour = Segment::new(far, end);
        let stops: Vec<Point> = holds(board, other_id, other)
            .iter()
            .filter(|stop| stop.on(neighbour) && !stop.near(end))
            .map(|stop| stop.at)
            .collect();
        match meet(far, end - far, origin, direction) {
            Some(new) if reaches(far, end, new, &stops) => {
                if last {
                    let index = shape.len() - 1;
                    shape[index] = new;
                } else {
                    shape[0] = new;
                }
            }
            // Stretching or shrinking does not reach (it lies parallel, or shrinking would
            // pass its own connection). Keep the end and add a segment up to the moved segment
            _ => {
                let dropped = foot(end, true);
                if last {
                    shape.push(dropped);
                } else {
                    shape.insert(0, dropped);
                }
            }
        }
        followers.insert(other_id, shape);
    }

    let mut changes = Vec::new();
    if made != *points {
        changes.push(Change::ReshapeTrack {
            id,
            points: made,
            provenance: Provenance {
                author: Author::Human,
                ..track.provenance.clone()
            },
        });
    }
    for (other_id, shape) in followers {
        let Some(other) = board.tracks.get(other_id) else {
            continue;
        };
        let shape = simplified(&shape);
        if shape.len() >= 2 && shape != other.points {
            changes.push(Change::ReshapeTrack {
                id: other_id,
                points: shape,
                provenance: other.provenance.clone(),
            });
        }
    }
    Ok(changes)
}

// ---- Following a component ------------------------------------------------

/// A pad that moves.
struct MovingPad {
    outline: Contour,
    bounds: copperweft_geom::Aabb,
    net: Option<NetId>,
    /// From the position before the move to the position after it.
    motion: Transform,
    owner: ComponentId,
    side: Side,
    pad: copperweft_model::Pad,
}

/// A via that moves together with a pad.
struct MovingVia {
    at: Point,
    reach: Nm,
    lo: CopperLayer,
    hi: CopperLayer,
    net: Option<NetId>,
    motion: Transform,
    owner: ComponentId,
}

/// Moves the end of the track end `piece` to `new_end` and rejoins the one or two segments at the end.
///
/// `stops` are the points where something else is connected to this track. **Nothing before them moves.**
fn rejoin_end(piece: &[Point], new_end: Point, stops: &[Hold]) -> Vec<Point> {
    let last = piece.len() - 1;
    if last == 0 {
        return vec![new_end];
    }
    let (knee, end) = (piece[last - 1], piece[last]);
    // Of the two ways of rejoining, pick the one that leaves in the same direction as `leaving`
    let leaving_like = |from: Point, leaving: Vec2| -> Option<Vec<Point>> {
        joins(from, new_end)
            .into_iter()
            .find(|made| made.len() >= 2 && same_way(made[1] - made[0], leaving))
    };
    let final_leg = Segment::new(knee, end);
    // If something is connected to the last segment, rejoin only from there on
    let stop = stops
        .iter()
        .filter(|hold| hold.on(final_leg) && !hold.near(end))
        .map(|hold| final_leg.closest_point(hold.at))
        .min_by_key(|at| at.distance_sq(end));
    let (base, kept, incoming) = match stop {
        Some(stop) => (stop, &piece[..last], Some(stop - knee)),
        None => {
            if last >= 2 {
                let before = Segment::new(piece[last - 2], knee);
                let held: Vec<Point> = stops
                    .iter()
                    .filter(|hold| hold.on(before))
                    .map(|hold| before.closest_point(hold.at))
                    .collect();
                // **First, keep the direction of both segments and shift only the position
                // of the bend.** Neither the direction of entry into the pad nor the direction
                // of arrival there changes. Unusable if the earlier segment flips over or
                // passes a connection
                if let Some(slid) =
                    meet(piece[last - 2], knee - piece[last - 2], new_end, end - knee)
                    && reaches(piece[last - 2], knee, slid, &held)
                    && (slid == new_end || same_way(new_end - slid, end - knee))
                {
                    let mut out = piece[..last - 1].to_vec();
                    out.extend([slid, new_end]);
                    return simplified(&out);
                }
                // Next, from the point two back (or a point connected to that segment), leave
                // in the same direction as before and join with "straight + one 45°". The
                // number of bends does not grow
                let far = held
                    .iter()
                    .copied()
                    .min_by_key(|at| at.distance_sq(knee))
                    .unwrap_or(piece[last - 2]);
                if far != knee
                    && let Some(made) = leaving_like(far, knee - far)
                {
                    let mut out = piece[..last - 1].to_vec();
                    out.push(far);
                    out.extend(made);
                    return simplified(&out);
                }
            }
            (
                knee,
                &piece[..last],
                (last >= 2).then(|| knee - piece[last - 2]),
            )
        }
    };
    // Rejoin only the last segment. The one that leaves in the same direction as before; failing that, one that does not double back the way it came
    let options = joins(base, new_end);
    let made = leaving_like(base, end - base)
        .or_else(|| {
            options
                .iter()
                .find(|made| {
                    made.len() >= 2
                        && incoming.is_none_or(|incoming| {
                            is_zero(incoming) || (made[1] - made[0]).dot(incoming) >= 0
                        })
                })
                .cloned()
        })
        .or_else(|| options.first().cloned())
        .unwrap_or_else(|| vec![base, new_end]);
    let mut out = kept.to_vec();
    out.push(base);
    out.extend(made);
    simplified(&out)
}

/// When components are moved to `moves` (component, new position, new rotation), returns
/// the changes that make the connected tracks and vias follow. **The changes that move
/// the components themselves are not included** (the caller puts them in the same bundle).
pub fn follow_components(board: &Board, moves: &[(ComponentId, Point, Angle)]) -> Followed {
    let pins = board.netlist.pin_index();
    let mut pads: Vec<MovingPad> = Vec::new();
    let mut movers: BTreeSet<ComponentId> = BTreeSet::new();
    for (id, at, rotation) in moves {
        let Some(component) = board.components.get(*id) else {
            continue;
        };
        if component.at == *at && component.rotation == *rotation {
            continue;
        }
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let before = component.transform();
        let mut after = component.clone();
        after.at = *at;
        after.rotation = *rotation;
        let motion = before.inverse().then(after.transform());
        movers.insert(*id);
        for pad in &footprint.pads {
            pads.push(MovingPad {
                outline: pad.outline_in_board(before, TOUCH),
                bounds: pad.bounds_in_board(before),
                net: pins
                    .get(&PinRef::new(component.reference.clone(), pad.name.clone()))
                    .copied(),
                motion,
                owner: *id,
                side: component.side,
                pad: pad.clone(),
            });
        }
    }
    let mut followed = Followed::default();
    if pads.is_empty() {
        return followed;
    }

    // A via inside a pad moves together with the pad
    let mut vias: Vec<MovingVia> = Vec::new();
    let mut moving_vias: BTreeSet<ViaId> = BTreeSet::new();
    for (id, via) in board.vias.iter() {
        let Some(pad) = pads.iter().find(|pad| {
            pad.net == via.net
                && pad.bounds.contains(via.at)
                && inside(&pad.outline, via.at)
                && (0..=via.from.max(via.to).0).map(CopperLayer).any(|layer| {
                    via_spans(via, layer)
                        && pad_is_on(&pad.pad, pad.side, layer, board.stackup.bottom())
                })
        }) else {
            continue;
        };
        if via.provenance.locked {
            followed.locked += 1;
        }
        moving_vias.insert(*id);
        vias.push(MovingVia {
            at: via.at,
            reach: (via.diameter / 2).max(TOUCH),
            lo: via.from.min(via.to),
            hi: via.from.max(via.to),
            net: via.net,
            motion: pad.motion,
            owner: pad.owner,
        });
        followed.changes.push(Change::MoveVia {
            id: *id,
            at: pad.motion.apply(via.at),
        });
    }

    // Whether a track point is inside a moving pad or via
    let carried = |track: &Track, point: Point| -> Option<(ComponentId, Transform)> {
        pads.iter()
            .find(|pad| {
                pad.net == track.net
                    && pad_is_on(&pad.pad, pad.side, track.layer, board.stackup.bottom())
                    && pad.bounds.contains(point)
                    && inside(&pad.outline, point)
            })
            .map(|pad| (pad.owner, pad.motion))
            .or_else(|| {
                vias.iter()
                    .find(|via| {
                        via.net == track.net
                            && track.layer >= via.lo
                            && track.layer <= via.hi
                            && via.at.distance(point) <= via.reach
                    })
                    .map(|via| (via.owner, via.motion))
            })
    };

    for (id, track) in board.tracks.iter() {
        let points = &track.points;
        let targets: Vec<Option<(ComponentId, Transform)>> =
            points.iter().map(|point| carried(track, *point)).collect();
        let moving: Vec<usize> = (0..points.len())
            .filter(|index| targets[*index].is_some())
            .collect();
        let (Some(&first), Some(&final_index)) = (moving.first(), moving.last()) else {
            continue;
        };
        // The points that stop it: the end of another track, a via, a pad that does not move. **Things that move along do not stop it**
        let stops: Vec<Hold> = holds(board, *id, track)
            .into_iter()
            .filter(|hold| match hold.by {
                Held::Pad(component) => !movers.contains(&component),
                Held::Via(via) => !moving_vias.contains(&via),
                Held::TrackBody => true,
                Held::TrackEnd { id: other, .. } => board
                    .tracks
                    .get(other)
                    .is_none_or(|other| carried(other, hold.at).is_none()),
            })
            .collect();
        let target = |index: usize| -> Point {
            targets[index].map_or(points[index], |(_, motion)| motion.apply(points[index]))
        };
        let mut made: Vec<Point> = Vec::new();
        // Before the moving points: the finish end moves
        if first > 0 {
            made.extend(rejoin_end(&points[..=first], target(first), &stops));
        }
        // Between moving points
        for pair in moving.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let same_part = targets[from].map(|(owner, _)| owner)
                == targets[to].map(|(owner, _)| owner)
                || targets[from].map(|(_, motion)| motion) == targets[to].map(|(_, motion)| motion);
            if same_part {
                // A track that crosses within the same component moves as a whole
                let motion = targets[from].expect("a moving point").1;
                made.extend(points[from..=to].iter().map(|point| motion.apply(*point)));
            } else {
                // Between two moving components. Rejoin both ends in turn
                let half = rejoin_end(&points[from..=to], target(to), &stops);
                let mut back: Vec<Point> = half.into_iter().rev().collect();
                back = rejoin_end(&back, target(from), &stops);
                made.extend(back.into_iter().rev());
            }
        }
        if moving.len() == 1 {
            made.push(target(first));
        }
        // After the moving points: the start end moves
        if final_index + 1 < points.len() {
            let back: Vec<Point> = points[final_index..].iter().rev().copied().collect();
            made.extend(
                rejoin_end(&back, target(final_index), &stops)
                    .into_iter()
                    .rev(),
            );
        }
        let made = simplified(&made);
        if made.len() >= 2 && made != *points {
            if track.provenance.locked {
                followed.locked += 1;
            }
            followed.changes.push(Change::ReshapeTrack {
                id: *id,
                points: made,
                provenance: track.provenance.clone(),
            });
        }
    }
    followed
}

#[cfg(test)]
mod tests;
