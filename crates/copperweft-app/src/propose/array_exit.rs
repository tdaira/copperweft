//! The way out of an area array (a BGA), decided before the grid is searched.
//!
//! # Why the grid cannot do this
//!
//! Under a ball grid array the only places a track or a via fits are fixed by the
//! balls: a via in the middle of four balls, a track along the line between two rows
//! of balls or two rows of vias. Those places repeat at the ball pitch, and the grid
//! repeats at `width + clearance`; the two do not line up, so most of the channels
//! hold no grid point at all. Left to the search, a ball inside the array gets out
//! only by dropping a via on its own land — a hole in a solder land, which draws the
//! solder away from the ball.
//!
//! So the way out is drawn here, from the geometry of the array, and the search is
//! handed the far end of it, outside the array:
//!
//! - a ball on the outer row leaves straight out on its own layer;
//! - a ball one row in leaves between two lands of the outer row;
//! - a ball further in is taken to a via in the middle of four balls (a dog-bone)
//!   and leaves on another layer, along the line of its own column or row — between
//!   two rows of vias, which has room for one track.
//!
//! A ball of a net that has a plane gets the dog-bone alone.
//!
//! Every candidate is checked against the copper already there, and the first that
//! fits is taken; the balls are visited from the outer row inwards, so a channel on
//! a layer goes to the outermost ball that needs it and the balls further in move to
//! the next layer. A ball left with no way out is handed to the search as it is,
//! and with no via allowed on a land of the array, is reported as not routed: the
//! board needs another signal layer, a smaller via or a narrower track.

use std::collections::{BTreeMap, BTreeSet};

use copperweft_edit::{Author, Change};
use copperweft_geom::{Aabb, Point, Polygon};
use copperweft_model::{Board, CopperLayer, NetId, PadKind};
use copperweft_units::Nm;

use super::{
    Context, Copper, Emit, Group, Kind, RouteSpec, disc, holes_apart, key, machine_track,
    path_is_clear, span, stroke,
};

/// The fewest lands, and the fewest rows and columns, that make an area array. A
/// two-row connector and the rim of a QFN are not one.
const FEWEST_PADS: usize = 16;
const FEWEST_ROWS: usize = 4;

/// How far a land may be from its place on the lattice.
const ON_LATTICE: i64 = 2_000;

/// Where one ball of an area array sits in it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ball {
    /// The centre-to-centre distance of the balls.
    pitch: Nm,
    /// The way out of the array from this ball: towards the nearest side.
    out: (i64, i64),
    /// How many rows in from that side (0 is the outer row).
    depth: i64,
    /// The extent of the array (of the centres of its balls).
    array: Aabb,
}

/// What was decided for one ball.
#[derive(Debug, Clone)]
pub(super) enum Exit {
    /// A track that ends outside the array. The search goes on from `tip` on `layer`.
    Signal {
        tip: Point,
        layer: CopperLayer,
        /// The copper of the way out on `layer`.
        shape: Vec<Polygon>,
    },
    /// A via beside the ball, on the ball's net: the plane takes it from there.
    Plane { via: Point, diameter: Nm },
    /// A via beside the ball and no more: the search goes on from the via, on
    /// whichever layer it finds a way. Also what a supply ball gets where its plane
    /// is not under it (the next supply's part of a split plane).
    Via { via: Point, diameter: Nm },
}

/// The area arrays of a board, and the way out of each of their balls.
#[derive(Debug, Default)]
pub(super) struct Arrays {
    /// Land position → its place in the array.
    balls: BTreeMap<(i64, i64), Ball>,
    exits: BTreeMap<(i64, i64), Exit>,
}

impl Arrays {
    pub(super) fn is_ball(&self, at: Point) -> bool {
        self.balls.contains_key(&key(at))
    }

    pub(super) fn exit(&self, at: Point) -> Option<&Exit> {
        self.exits.get(&key(at))
    }
}

/// The area arrays of the board.
///
/// A footprint is an area array when its surface-mount lands sit on one square
/// lattice of at least [`FEWEST_ROWS`] rows and columns and fill a third of it.
pub(super) fn find(board: &Board) -> Arrays {
    let mut arrays = Arrays::default();
    for component in board.components.values() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        let pads: Vec<(Point, Aabb)> = footprint
            .pads
            .iter()
            .filter(|pad| pad.kind == PadKind::Smd)
            .map(|pad| (placement.apply(pad.at), pad.bounds_in_board(placement)))
            .collect();
        if pads.len() < FEWEST_PADS || pads.len() != footprint.pads.len() {
            continue;
        }
        // The pitch is the smallest distance between two lands in a row or a column
        let mut pitch = i64::MAX;
        for (index, (a, _)) in pads.iter().enumerate() {
            for (b, _) in &pads[index + 1..] {
                let (dx, dy) = ((a.x - b.x).as_nm().abs(), (a.y - b.y).as_nm().abs());
                let apart = dx.max(dy);
                if dx.min(dy) <= ON_LATTICE && apart > ON_LATTICE {
                    pitch = pitch.min(apart);
                }
            }
        }
        if pitch == i64::MAX {
            continue;
        }
        let origin = pads[0].0;
        let place = |value: Nm, base: Nm| -> Option<i64> {
            let offset = (value - base).as_nm();
            let index = (offset + pitch / 2).div_euclid(pitch);
            ((offset - index * pitch).abs() <= ON_LATTICE).then_some(index)
        };
        let Some(places) = pads
            .iter()
            .map(|(at, _)| Some((place(at.x, origin.x)?, place(at.y, origin.y)?)))
            .collect::<Option<Vec<(i64, i64)>>>()
        else {
            continue;
        };
        let (mut low, mut high) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
        for (col, row) in &places {
            low = (low.0.min(*col), low.1.min(*row));
            high = (high.0.max(*col), high.1.max(*row));
        }
        let (cols, rows) = (high.0 - low.0 + 1, high.1 - low.1 + 1);
        let fewest = i64::try_from(FEWEST_ROWS).unwrap_or(4);
        let count = i64::try_from(pads.len()).unwrap_or(i64::MAX);
        if cols < fewest || rows < fewest || count * 3 < cols * rows {
            continue;
        }
        let array = pads
            .iter()
            .fold(Aabb::EMPTY, |all, (at, _)| all.extended(*at));
        for ((at, _), (col, row)) in pads.iter().zip(&places) {
            // The nearest side. Ties go to the first of left, right, down, up, so the
            // four sectors do not depend on the order of the lands.
            let sides = [
                (col - low.0, (-1, 0)),
                (high.0 - col, (1, 0)),
                (row - low.1, (0, -1)),
                (high.1 - row, (0, 1)),
            ];
            let (depth, out) = sides
                .into_iter()
                .min_by_key(|(depth, _)| *depth)
                .unwrap_or((0, (1, 0)));
            arrays.balls.insert(
                key(*at),
                Ball {
                    pitch: Nm::new(pitch),
                    out,
                    depth,
                    array,
                },
            );
        }
    }
    arrays
}

/// Whether a via of `diameter` at `at` keeps its distance from the copper of other
/// nets on every layer, and stays off every area where no via may go.
fn via_is_clear(
    ctx: &Context<'_>,
    copper: &[Copper],
    at: Point,
    (diameter, drill): (Nm, Nm),
    net: NetId,
) -> bool {
    let radius = diameter / 2;
    if !holes_apart(ctx, copper, at, drill) {
        return false;
    }
    let own = ctx.clearance_of.get(&net).copied().unwrap_or(Nm::ZERO) + crate::POLYGON_SLACK;
    copper
        .iter()
        .filter(|item| item.net != Some(net) && item.kind != Kind::NoTrack)
        .all(|item| {
            // **A place where no via may go is not copper**: the via must stay out of
            // it, and owes it no clearance
            let keep = if item.kind == Kind::NoVia {
                radius
            } else {
                let theirs = item
                    .net
                    .and_then(|other| ctx.clearance_of.get(&other))
                    .map_or(Nm::ZERO, |theirs| *theirs + crate::POLYGON_SLACK);
                radius + own.max(theirs)
            };
            let near = item
                .shapes
                .iter()
                .fold(Aabb::EMPTY, |all, shape| all.union(shape.aabb()));
            !near.inflated(keep).contains(at)
                || !copperweft_geom::offset(
                    &item.shapes,
                    keep,
                    copperweft_geom::JoinStyle::CLEARANCE,
                )
                .iter()
                .any(|shape| shape.contains_point(at) != copperweft_geom::Containment::Outside)
        })
}

/// Decides the way out of every ball that still has to be connected, and adds its
/// copper to `copper` and to the proposal.
pub(super) fn plan(
    ctx: &Context<'_>,
    groups: &[Group<'_>],
    mut arrays: Arrays,
    copper: &mut Vec<Copper>,
    emitted: &mut Vec<Emit>,
) -> Arrays {
    if arrays.balls.is_empty() {
        return arrays;
    }
    // (depth, plane net last, position) → the ball and the conditions of its net
    struct Job<'a> {
        at: Point,
        bounds: Aabb,
        ball: Ball,
        spec: &'a RouteSpec,
        grid: Nm,
        on: CopperLayer,
        plane: bool,
    }
    let mut jobs: Vec<Job<'_>> = Vec::new();
    for group in groups {
        for spec in &group.members {
            let Some(pads) = ctx.scene.pads.get(&spec.name) else {
                continue;
            };
            let plane = ctx.plane_nets.contains(&spec.id);
            let plane_roots: BTreeSet<usize> = ctx
                .scene
                .planes
                .get(&spec.name)
                .into_iter()
                .flatten()
                .map(|(root, _)| *root)
                .collect();
            for (at, bounds) in pads {
                let Some(ball) = arrays.balls.get(&key(*at)).copied() else {
                    continue;
                };
                let Some(on) = ctx
                    .scene
                    .around
                    .get(&key(*at))
                    .and_then(|around| around.layers.iter().find(|l| group.layers.contains(l)))
                    .copied()
                else {
                    continue;
                };
                // Already on the plane: nothing to add
                if plane
                    && ctx
                        .scene
                        .island
                        .get(&key(*at))
                        .is_some_and(|root| plane_roots.contains(root))
                {
                    continue;
                }
                jobs.push(Job {
                    at: *at,
                    bounds: *bounds,
                    ball,
                    spec,
                    grid: group.pitch,
                    on,
                    plane,
                });
            }
        }
    }
    // From the outer row inwards: a channel goes to the outermost ball that needs
    // it. **In a row, the balls that need a via to their plane come first.** A via is
    // all they can use, and the signals of the row have other ways out; taken last,
    // the four places around a supply ball of the outer rows are already crossed by
    // the tracks of its neighbours.
    jobs.sort_by_key(|job| (job.ball.depth, !job.plane, job.at.x, job.at.y));

    for job in &jobs {
        let (spec, at, ball) = (job.spec, job.at, job.ball);
        let clearance = spec.clearance + crate::POLYGON_SLACK;
        let half = ball.pitch / 2;
        let (out, across) = (ball.out, (-ball.out.1, ball.out.0));
        let step = |from: Point, along: i64, sideways: i64| -> Point {
            Point::new(
                from.x + half * (out.0 * along + across.0 * sideways),
                from.y + half * (out.1 * along + across.1 * sideways),
            )
        };
        let fits = |copper: &[Copper], path: &[Point], layer: CopperLayer| {
            path_is_clear(
                copper,
                path,
                spec.width,
                clearance,
                Some((&ctx.clearance_of, crate::POLYGON_SLACK)),
                spec.id,
                layer,
                false,
            )
        };
        // A way out that the board already has (routing again after accepting): the
        // track that leaves the land, and beyond a via at its end, the track that
        // leaves the via.
        let in_plane = |via: Point, diameter: Nm| {
            job.plane
                && ctx
                    .plane_room(spec, diameter / 2)
                    .iter()
                    .any(|shape| shape.contains_point(via) != copperweft_geom::Containment::Outside)
        };
        if let Some(exit) = existing(ctx.board, spec.id, at, job.on, &in_plane) {
            arrays.exits.insert(key(at), exit);
            continue;
        }
        let (diameter, drill) = spec.via;
        let via_at = |end: Point| {
            let mut via = copperweft_model::Via::new(
                end,
                diameter,
                drill,
                CopperLayer::TOP,
                ctx.scene.bottom,
            );
            via.net = Some(spec.id);
            via.provenance.author = Author::AutoRoute;
            via
        };
        let lay = |copper: &mut Vec<Copper>,
                   emitted: &mut Vec<Emit>,
                   path: Vec<Point>,
                   layer: CopperLayer| {
            let shapes = stroke(&path, spec.width);
            copper.push(Copper {
                kind: Kind::Track,
                hole: None,
                layers: vec![layer],
                shapes: shapes.clone(),
                net: Some(spec.id),
            });
            emitted.push(Emit::Now(Change::add_track(machine_track(
                path, spec.width, layer, spec.id,
            ))));
            shapes
        };
        // The four places for a via: outward first
        let sites = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
        // A via of this net that already stands at one of them, and that a track
        // from the ball reaches
        let shared = |copper: &[Copper], at: Point| -> Option<Point> {
            sites
                .iter()
                .map(|(along, sideways)| step(at, *along, *sideways))
                .find(|site| {
                    copper.iter().any(|item| {
                        item.kind == Kind::Via
                            && item.net == Some(spec.id)
                            && item
                                .hole
                                .is_some_and(|(centre, _)| key(centre) == key(*site))
                    }) && fits(copper, &[at, *site], job.on)
                })
        };
        if job.plane {
            // **Inside the fill of the net's plane**: a via outside it (the next
            // supply's part of a split plane) reaches nothing
            let room = ctx.plane_room(spec, diameter / 2);
            let places: Vec<Point> = sites
                .iter()
                .map(|(along, sideways)| step(at, *along, *sideways))
                .chain(free_places(&arrays, at, &ball))
                .collect();
            for site in places {
                let on_plane = room.iter().any(|shape| {
                    shape.contains_point(site) != copperweft_geom::Containment::Outside
                });
                if on_plane
                    && via_is_clear(ctx, copper, site, spec.via, spec.id)
                    && fits(copper, &[at, site], job.on)
                {
                    lay(copper, emitted, vec![at, site], job.on);
                    let via = via_at(site);
                    copper.push(Copper {
                        kind: Kind::Via,
                        hole: Some((site, drill)),
                        layers: span(via.from, via.to),
                        shapes: vec![disc(site, diameter)],
                        net: Some(spec.id),
                    });
                    emitted.push(Emit::Now(Change::add_via(via)));
                    arrays.exits.insert(
                        key(at),
                        Exit::Plane {
                            via: site,
                            diameter,
                        },
                    );
                    break;
                }
            }
            // **Or the via of a neighbour on the same net**: each place between four
            // balls is wanted by all four, and taken in order, the places around a
            // ball deep in the array are sometimes all gone. Two balls of a supply on
            // one via is what a person does there too.
            if !arrays.exits.contains_key(&key(at))
                && let Some(site) = shared(copper, at)
                && room.iter().any(|shape| {
                    shape.contains_point(site) != copperweft_geom::Containment::Outside
                })
            {
                lay(copper, emitted, vec![at, site], job.on);
                arrays.exits.insert(
                    key(at),
                    Exit::Plane {
                        via: site,
                        diameter,
                    },
                );
            }
            // **With no place in its plane, it is led out as a signal is**: the plane
            // is not under this ball, and a track has to take it there
            if arrays.exits.contains_key(&key(at)) {
                continue;
            }
        }
        // Where a line along `out` through `through` ends: one pitch past the outer
        // row — past the vias that the supply balls of that row have outside it, whose
        // lands would otherwise stand beside the end and close the grid around it —
        // and then by a land, a clearance, a track and one step of the grid
        let reach = ball.pitch * (ball.depth + 1)
            + job.bounds.width().max(job.bounds.height()) / 2
            + spec.clearance
            + spec.width
            + job.grid;
        let end_of = |through: Point| -> Point {
            if out.0 != 0 {
                Point::new(at.x + reach * out.0, through.y)
            } else {
                Point::new(through.x, at.y + reach * out.1)
            }
        };
        // 1. Straight out on the land's own layer (the outer row)
        let direct = vec![at, end_of(at)];
        if fits(copper, &direct, job.on) {
            let tip = direct[1];
            let mut shape = lay(copper, emitted, direct, job.on);
            shape.push(Polygon::new(copperweft_geom::Contour::from_aabb(
                job.bounds,
            )));
            arrays.exits.insert(
                key(at),
                Exit::Signal {
                    tip,
                    layer: job.on,
                    shape,
                },
            );
            continue;
        }
        // 2. Between two lands of the rows outside it, on the land's own layer
        let mut done = false;
        for sideways in [1, -1] {
            let turn = step(at, 1, sideways);
            let path = vec![at, turn, end_of(turn)];
            if fits(copper, &path, job.on) {
                let tip = path[2];
                let mut shape = lay(copper, emitted, path, job.on);
                shape.push(Polygon::new(copperweft_geom::Contour::from_aabb(
                    job.bounds,
                )));
                arrays.exits.insert(
                    key(at),
                    Exit::Signal {
                        tip,
                        layer: job.on,
                        shape,
                    },
                );
                done = true;
                break;
            }
        }
        if done {
            continue;
        }
        // 3. A via in the middle of four balls, and out on another layer along a
        //    column (or row) of balls
        'sites: for (along, sideways) in sites {
            let site = step(at, along, sideways);
            if !via_is_clear(ctx, copper, site, spec.via, spec.id)
                || !fits(copper, &[at, site], job.on)
            {
                continue;
            }
            for layer in spec.layers.iter().copied().filter(|layer| *layer != job.on) {
                for back in [-1, 1] {
                    let turn = step(site, 1, sideways * back);
                    let path = vec![site, turn, end_of(turn)];
                    if !fits(copper, &path, layer) {
                        continue;
                    }
                    lay(copper, emitted, vec![at, site], job.on);
                    let via = via_at(site);
                    copper.push(Copper {
                        kind: Kind::Via,
                        hole: Some((site, drill)),
                        layers: span(via.from, via.to),
                        shapes: vec![disc(site, diameter)],
                        net: Some(spec.id),
                    });
                    emitted.push(Emit::Now(Change::add_via(via)));
                    let tip = path[2];
                    let shape = lay(copper, emitted, path, layer);
                    arrays
                        .exits
                        .insert(key(at), Exit::Signal { tip, layer, shape });
                    break 'sites;
                }
            }
        }
        if arrays.exits.contains_key(&key(at)) {
            continue;
        }
        // 4. A via and no more: where the array has a place with no ball beside this
        //    one (the empty middle of a memory, the rows left out of a processor's
        //    array), and failing that between four balls. The search leaves the via
        //    on whichever layer it finds a way; between the vias of a full array it
        //    seldom does, in the open middle of a sparse one it does.
        let places: Vec<Point> = free_places(&arrays, at, &ball)
            .into_iter()
            .chain(
                sites
                    .iter()
                    .map(|(along, sideways)| step(at, *along, *sideways)),
            )
            .collect();
        for site in places {
            if !via_is_clear(ctx, copper, site, spec.via, spec.id)
                || !fits(copper, &[at, site], job.on)
            {
                continue;
            }
            lay(copper, emitted, vec![at, site], job.on);
            let via = via_at(site);
            copper.push(Copper {
                kind: Kind::Via,
                hole: Some((site, drill)),
                layers: span(via.from, via.to),
                shapes: vec![disc(site, diameter)],
                net: Some(spec.id),
            });
            emitted.push(Emit::Now(Change::add_via(via)));
            arrays.exits.insert(
                key(at),
                Exit::Via {
                    via: site,
                    diameter,
                },
            );
            break;
        }
        // Or the via a neighbour of the same net was given
        if !arrays.exits.contains_key(&key(at))
            && let Some(site) = shared(copper, at)
        {
            lay(copper, emitted, vec![at, site], job.on);
            arrays.exits.insert(
                key(at),
                Exit::Via {
                    via: site,
                    diameter,
                },
            );
        }
    }
    arrays
}

/// The places of the array next to `at` that hold no ball: straight neighbours
/// first, then the diagonal ones. A via stands there with a whole pitch to each of
/// the balls around, where between four balls it has 0.7 of one — on a pitch of
/// 0.5mm the only place a drilled via fits at all.
fn free_places(arrays: &Arrays, at: Point, ball: &Ball) -> Vec<Point> {
    [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ]
    .into_iter()
    .map(|(dx, dy)| Point::new(at.x + ball.pitch * dx, at.y + ball.pitch * dy))
    .filter(|place| ball.array.contains(*place) && !arrays.is_ball(*place))
    .collect()
}

/// The way out a ball already has on the board.
fn existing(
    board: &Board,
    net: NetId,
    at: Point,
    on: CopperLayer,
    in_plane: &dyn Fn(Point, Nm) -> bool,
) -> Option<Exit> {
    let same = |a: Point, b: Point| key(a) == key(b);
    // The far end of a track of this net that starts at `from` on `layer`
    let leaves = |from: Point, layer: Option<CopperLayer>| {
        board.tracks.values().find_map(|track| {
            if track.net != Some(net) || layer.is_some_and(|layer| track.layer != layer) {
                return None;
            }
            let (first, last) = (*track.points.first()?, *track.points.last()?);
            if same(first, from) {
                Some((last, track))
            } else if same(last, from) {
                Some((first, track))
            } else {
                None
            }
        })
    };
    let (end, stub) = leaves(at, Some(on))?;
    let via = board
        .vias
        .values()
        .find(|via| via.net == Some(net) && same(via.at, end));
    match via {
        None => Some(Exit::Signal {
            tip: end,
            layer: on,
            shape: stroke(&stub.points, stub.width),
        }),
        Some(via) => {
            let beyond = board.tracks.values().find_map(|track| {
                if track.net != Some(net) || track.layer == on {
                    return None;
                }
                let (first, last) = (*track.points.first()?, *track.points.last()?);
                if same(first, via.at) {
                    Some((last, track))
                } else if same(last, via.at) {
                    Some((first, track))
                } else {
                    None
                }
            });
            match beyond {
                Some((tip, track)) => Some(Exit::Signal {
                    tip,
                    layer: track.layer,
                    shape: stroke(&track.points, track.width),
                }),
                None if in_plane(via.at, via.diameter) => Some(Exit::Plane {
                    via: via.at,
                    diameter: via.diameter,
                }),
                None => Some(Exit::Via {
                    via: via.at,
                    diameter: via.diameter,
                }),
            }
        }
    }
}
