//! **Derives the schematic from the netlist.** Deriving the wires, and
//! auto-placement of the symbols.
//!
//! # The picture cannot disagree with the circuit
//!
//! All a [`Schematic`] holds is where the symbols are placed. Which pin
//! connects to where is built from the [`Netlist`] by [`derive()`] every time
//! it is drawn. **The wires are not saved, so there is no room for the
//! picture and the circuit to say different things.**
//!
//! # Only the wires that can be drawn are drawn
//!
//! Joining every net with wires fills the paper with power and GND wires
//! until it cannot be read. This follows the same convention as schematics
//! drawn by people.
//!
//! | Net | How it is drawn |
//! |--------|--------|
//! | A signal of 2 to 3 pins, inside one block | Wire |
//! | Power, GND | A power symbol on each pin |
//! | Anything else (many pins, crosses blocks) | A net name label on each pin |
//!
//! The path of a wire first tries "straight → L shape → Z shape". If none
//! gets through, it **searches for a path that goes around the components and
//! the other pins** ([`Router::detour`]). Pins that do not face each other
//! still become a wire if they are inside the same block: a connection a
//! person made has to be visible as a wire. Only when even going around does not
//! get through (the way out of the pin is blocked) does it become a label.
//!
//! **Every pin always has one of: a wire, a label, or an unconnected mark.**
//! A pin with nothing on it only looks like "forgot to connect", so none is
//! made.
//!
//! # Auto-placement only has to be readable
//!
//! [`auto_layout`] does not search for the best placement. It puts the IC in
//! the middle and puts the small components **next to the pin they connect
//! to, facing that pin**. What a person looks for when reading a schematic is
//! "what is attached to this pin", so having it next to the pin is enough.
//! Where the result is not to their liking, the person moves things — what
//! was moved ([`Placed::Human`]) does not move in the next auto-placement.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use copperweft_geom::{Aabb, Point};
use copperweft_i18n::tr;
use copperweft_model::{
    Net, NetRole, Netlist, PinRef, PinRole, Placed, Schematic, Symbol, SymbolInstance, SymbolPin,
};
use copperweft_units::{Angle, Nm};

/// The length of the first step when a wire or a label leaves a pin.
///
/// **Do not bend right at the end of the pin.** The wire would overlap the
/// neighbouring pin's and it could not be told which pin's wire it is.
pub const STUB: Nm = Nm::new(2_540_000);

/// Where components that went into no block are put.
pub const OTHER_BLOCK: &str = "Other";

/// The width a wire keeps clear of a component body.
const BODY_CLEARANCE: Nm = Nm::new(635_000);

/// How far from its contents the frame of a block is drawn.
const FRAME_PAD: Nm = Nm::new(5_080_000);

// ── The derived picture ────────────────────────────────

/// One wire. A polyline of **vertical and horizontal segments only**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wire {
    pub net: String,
    pub points: Vec<Point>,
}

/// The kind of label. Power and GND are drawn as symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LabelKind {
    Signal,
    Power,
    Ground,
}

/// One net name label (or power symbol).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetLabel {
    pub net: String,
    /// The point the label is placed at.
    pub at: Point,
    /// The direction the label extends in. The side away from the pin.
    pub direction: (i8, i8),
    pub kind: LabelKind,
    /// The root (the end of the pin) of the short line drawn to the label. For
    /// a label placed on a wire it is the same as [`Self::at`].
    pub anchor: Point,
    /// Which pin the label belongs to. `None` for a label placed on a wire.
    pub pin: Option<PinRef>,
}

/// A pin that is in no net. Drawn as a small ×.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinMark {
    pub reference: String,
    pub pin: String,
    pub at: Point,
}

/// Everything drawing needs. Sheet coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drawing {
    pub wires: Vec<Wire>,
    /// The points where wires branch. **A crossing with no dot is not connected.**
    pub junctions: Vec<Point>,
    pub labels: Vec<NetLabel>,
    pub unconnected: Vec<PinMark>,
    /// The reference designators of components whose symbol name could not be resolved.
    pub missing: Vec<String>,
    /// Pins that are in the netlist but **could not be drawn** (the sheet has
    /// no such component, or the symbol has no pin with that number). They
    /// are put here instead of being dropped silently.
    pub orphans: Vec<PinRef>,
}

impl Drawing {
    /// Whether this net has a wire or a label.
    pub fn shows(&self, net: &str) -> bool {
        self.wires.iter().any(|wire| wire.net == net)
            || self.labels.iter().any(|label| label.net == net)
    }
}

// ── Small geometry helpers ───────────────────────────────

fn stepped(from: Point, direction: (i8, i8), length: Nm) -> Point {
    Point::new(
        from.x + length * i64::from(direction.0),
        from.y + length * i64::from(direction.1),
    )
}

/// A vertical or horizontal segment is its own bounding rectangle. **So a
/// crossing test is just a rectangle-against-rectangle test.**
fn span(a: Point, b: Point) -> Aabb {
    Aabb::from_corners(a, b)
}

fn overlap(a: Aabb, b: Aabb) -> Option<Aabb> {
    a.intersects(b).then(|| {
        Aabb::from_corners(
            Point::new(a.min().x.max(b.min().x), a.min().y.max(b.min().y)),
            Point::new(a.max().x.min(b.max().x), a.max().y.min(b.max().y)),
        )
    })
}

fn length_of(points: &[Point]) -> i64 {
    points
        .windows(2)
        .map(|pair| pair[0].manhattan_distance(pair[1]).as_nm())
        .sum()
}

/// Drops repeated points and points in the middle of a straight line.
fn simplified(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        if out.last() == Some(&point) {
            continue;
        }
        if let [.., before, last] = out[..] {
            let straight = (before.x == last.x
                && last.x == point.x
                && between(before.y, last.y, point.y))
                || (before.y == last.y && last.y == point.y && between(before.x, last.x, point.x));
            if straight {
                out.pop();
            }
        }
        out.push(point);
    }
    out
}

fn between(a: Nm, middle: Nm, b: Nm) -> bool {
    (a <= middle && middle <= b) || (b <= middle && middle <= a)
}

// ── Deriving the wires ─────────────────────────────────

/// One pin that can be drawn.
#[derive(Debug, Clone)]
struct End {
    pin: PinRef,
    at: Point,
    direction: (i8, i8),
    /// The pin itself (from its body end to its tip).
    shaft: Aabb,
    /// The pin and the one step beyond it. **Wires of other nets do not touch
    /// this** — if one does, it looks connected to the pin.
    zone: Aabb,
    block: Option<String>,
}

impl End {
    fn obstacle(&self, own: &[&End], strict: bool) -> Option<Aabb> {
        if own.iter().any(|end| end.pin == self.pin) {
            strict.then_some(self.shaft)
        } else {
            Some(self.zone)
        }
    }

    fn out(&self) -> Point {
        stepped(self.at, self.direction, STUB)
    }
}

/// Remembers the wires already drawn so that the next wire is not confused with them.
#[derive(Debug)]
struct Router {
    bodies: Vec<Aabb>,
    ends: Vec<End>,
    /// The segments drawn, and both ends of each.
    drawn: Vec<(Aabb, Point, Point)>,
}

impl Router {
    /// Whether this segment may be drawn.
    ///
    /// `strict` keeps it off its own pins too (other than the first step out
    /// of a pin).
    fn clear(&self, a: Point, b: Point, own: &[&End], strict: bool) -> bool {
        let line = span(a, b);
        if !self.open(line, own, strict) {
            return false;
        }
        // A wire of another net is allowed **only when the two cross in a
        // clean cross**. Overlapping, or touching at a corner or an end, looks
        // connected.
        self.drawn.iter().all(|(other, p, q)| {
            let Some(shared) = overlap(line, *other) else {
                return true;
            };
            let at = shared.min();
            shared.min() == shared.max() && at != a && at != b && at != *p && at != *q
        })
    }

    /// Whether it stays off the component bodies and the pins (drawn wires are not looked at).
    fn open(&self, line: Aabb, own: &[&End], strict: bool) -> bool {
        if self.bodies.iter().any(|body| body.intersects(line)) {
            return false;
        }
        !self
            .ends
            .iter()
            .filter_map(|end| end.obstacle(own, strict))
            .any(|area| area.intersects(line))
    }

    /// A path from `start` around the components and the other pins to one of
    /// `goals`.
    ///
    /// The fallback for when "straight, L shape, Z shape" do not get through.
    /// On a grid (half the pin spacing) it searches for a **short path with
    /// few bends**. The rules are the same as [`Self::clear`]:
    ///
    /// - it does not touch component bodies, or other pins and the one step
    ///   beyond them
    /// - it meets wires of other nets only in a clean cross (and does not
    ///   bend at the crossing point)
    /// - it touches `trunk` (the trunk of the same net) only at the goal point
    ///
    /// `heading` is the direction it sets out in (from the end of the pin,
    /// never back into the pin). The direction given with each goal means
    /// "must not arrive heading this way" (it does not come around and arrive
    /// from the side of the other pin).
    fn detour(
        &self,
        start: Point,
        heading: (i8, i8),
        goals: &[(Point, Option<(i8, i8)>)],
        own: &[&End],
        trunk: &[Point],
    ) -> Option<Vec<Point>> {
        if goals.is_empty() {
            return None;
        }
        const WAYS: [(i8, i8); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
        let grid = STUB / 2;
        let first = WAYS.iter().position(|way| *way == heading)?;
        // Search area: the box around the start and the goals, widened enough to go around
        let reach = goals
            .iter()
            .fold(Aabb::from_point(start), |area, (goal, _)| {
                area.extended(*goal)
            })
            .inflated(STUB * 8);
        let lines = |from: Nm, low: Nm, high: Nm, extra: Vec<Nm>| -> Vec<Nm> {
            let mut out: BTreeSet<Nm> = extra.into_iter().collect();
            let mut at = from;
            while at >= low {
                out.insert(at);
                at -= grid;
            }
            let mut at = from;
            while at <= high {
                out.insert(at);
                at += grid;
            }
            out.into_iter().collect()
        };
        let xs = lines(
            start.x,
            reach.min().x,
            reach.max().x,
            goals.iter().map(|(goal, _)| goal.x).collect(),
        );
        let ys = lines(
            start.y,
            reach.min().y,
            reach.max().y,
            goals.iter().map(|(goal, _)| goal.y).collect(),
        );
        let point = |ix: usize, iy: usize| Point::new(xs[ix], ys[iy]);
        let index_of = |at: Point| -> Option<(usize, usize)> {
            Some((xs.binary_search(&at.x).ok()?, ys.binary_search(&at.y).ok()?))
        };
        let goal_at = |at: Point| goals.iter().find(|(goal, _)| *goal == at);
        // Every step stays inside reach. Resolve pin ownership once per search
        // and keep only obstacles and wires that a step could possibly hit.
        let obstacles: Vec<_> = self
            .bodies
            .iter()
            .copied()
            .chain(self.ends.iter().filter_map(|end| end.obstacle(own, true)))
            .filter(|area| area.intersects(reach))
            .collect();
        let wires: Vec<_> = self
            .drawn
            .iter()
            .copied()
            .filter(|(area, _, _)| area.intersects(reach))
            .collect();
        // Whether it is on a wire of another net (a start or a goal here would look connected)
        let on_wire = |at: Point| wires.iter().any(|(other, _, _)| other.contains(at));
        let trunk_spans: Vec<Aabb> = trunk
            .windows(2)
            .map(|pair| span(pair[0], pair[1]))
            .collect();
        if on_wire(start) {
            return None;
        }
        // Whether one step `from` → `to` can be taken. If so, returns how many other wires it crossed
        let step = |from: Point, to: Point| -> Option<i64> {
            let line = span(from, to);
            if obstacles.iter().any(|area| area.intersects(line)) {
                return None;
            }
            let goal = goal_at(to).is_some();
            for other in &trunk_spans {
                if let Some(shared) = overlap(line, *other)
                    && !(goal && shared.min() == to && shared.max() == to)
                {
                    return None;
                }
            }
            let mut crossings = 0;
            for (other, p, q) in &wires {
                let Some(shared) = overlap(line, *other) else {
                    continue;
                };
                let at = shared.min();
                // Overlapping, touching the end of a wire, or a goal on a wire all look connected
                if shared.max() != at || at == *p || at == *q || (at == to && goal) {
                    return None;
                }
                if at != from {
                    crossings += 1;
                }
            }
            Some(crossings)
        };

        // It avoids one bend even at the cost of 2 steps of wire, and one crossing at the cost of 1 step
        let bend = (STUB * 2).as_nm();
        let cross = STUB.as_nm();
        type Node = (usize, usize, usize);
        let (sx, sy) = index_of(start)?;
        // A* with a lower bound on remaining wire length. The closest point
        // of the goals' bounding box cannot be farther than any actual goal.
        let bounds = goals.iter().fold(Aabb::EMPTY, |b, (p, _)| b.extended(*p));
        let estimate = |p: Point| {
            p.manhattan_distance(Point::new(
                p.x.clamp(bounds.min().x, bounds.max().x),
                p.y.clamp(bounds.min().y, bounds.max().y),
            ))
            .as_nm()
        };
        // Use the old distance-first ordering for ties. All edges have
        // positive length, so every optimal parent is processed before its
        // child, even when their estimated totals are equal.
        type Parent = (i64, Node);
        let mut best: BTreeMap<Node, (i64, Option<Parent>)> = BTreeMap::new();
        let mut queue = BinaryHeap::new();
        best.insert((sx, sy, first), (0, None));
        queue.push(Reverse((estimate(start), 0, (sx, sy, first))));
        let mut found: Option<Node> = None;
        while let Some(Reverse((_, cost, node))) = queue.pop() {
            if best.get(&node).is_some_and(|(known, _)| *known < cost) {
                continue;
            }
            let (ix, iy, way) = node;
            let here = point(ix, iy);
            if goal_at(here).is_some() && here != start {
                found = Some(node);
                break;
            }
            // While crossing another wire, pass straight through without bending
            let crossing = on_wire(here);
            for (next_way, (dx, dy)) in WAYS.iter().enumerate() {
                if (next_way + 2) % 4 == way || (crossing && next_way != way) {
                    continue;
                }
                let next_x = match dx {
                    1 => ix + 1,
                    -1 => match ix.checked_sub(1) {
                        Some(x) => x,
                        None => continue,
                    },
                    _ => ix,
                };
                let next_y = match dy {
                    1 => iy + 1,
                    -1 => match iy.checked_sub(1) {
                        Some(y) => y,
                        None => continue,
                    },
                    _ => iy,
                };
                if next_x >= xs.len() || next_y >= ys.len() {
                    continue;
                }
                let to = point(next_x, next_y);
                // A direction it must not arrive in
                if goal_at(to).is_some_and(|(_, banned)| *banned == Some((*dx, *dy))) {
                    continue;
                }
                let Some(crossings) = step(here, to) else {
                    continue;
                };
                let turned = i64::from(next_way != way);
                let next_cost =
                    cost + here.manhattan_distance(to).as_nm() + turned * bend + crossings * cross;
                let next = (next_x, next_y, next_way);
                let candidate = (next_cost, Some((cost, node)));
                if let Some(known) = best.get_mut(&next) {
                    if next_cost == known.0 {
                        // Keep the parent Dijkstra would have visited first.
                        *known = candidate.min(*known);
                        continue;
                    }
                    if next_cost > known.0 {
                        continue;
                    }
                }
                best.insert(next, candidate);
                queue.push(Reverse((
                    next_cost.saturating_add(estimate(to)),
                    next_cost,
                    next,
                )));
            }
        }
        let mut points = Vec::new();
        let mut at = found;
        while let Some(node) = at {
            points.push(point(node.0, node.1));
            at = best
                .get(&node)
                .and_then(|(_, before)| before.map(|(_, parent)| parent));
        }
        points.reverse();
        Some(simplified(points))
    }

    fn path_clear(&self, points: &[Point], own: &[&End]) -> bool {
        points
            .windows(2)
            .all(|pair| self.clear(pair[0], pair[1], own, true))
    }

    /// A path joining 2 pins. `None` if there is none.
    ///
    /// If `around` is true, it goes around when there is no plain path
    /// (straight, L shape, Z shape).
    fn connect(&self, a: &End, b: &End, around: bool) -> Option<Vec<Point>> {
        let own = [a, b];
        // If they face each other, join them straight. That reads best.
        let facing = a.direction.0 == -b.direction.0
            && a.direction.1 == -b.direction.1
            && stepped(a.at, a.direction, a.at.manhattan_distance(b.at)) == b.at;
        if facing {
            return self
                .clear(a.at, b.at, &own, false)
                .then(|| vec![a.at, b.at]);
        }

        let (start, goal) = (a.out(), b.out());
        if !self.clear(a.at, start, &own, false) || !self.clear(b.at, goal, &own, false) {
            return None;
        }
        middles(start, goal)
            .into_iter()
            .find(|middle| self.path_clear(middle, &own))
            // **If there is no plain path, go around.** Pins that do not face
            // each other become a wire as well
            .or_else(|| {
                if !around {
                    return None;
                }
                self.detour(start, a.direction, &[(goal, Some(b.direction))], &own, &[])
                    .filter(|middle| self.path_clear(middle, &own))
            })
            .map(|middle| {
                let mut points = vec![a.at];
                points.extend(middle);
                points.push(b.at);
                simplified(points)
            })
    }

    /// The branch that connects a third pin to the trunk already drawn. Returns
    /// the branch and the junction that sits on the trunk.
    fn branch(
        &self,
        c: &End,
        trunk: &[Point],
        own: &[&End],
        around: bool,
    ) -> Option<(Vec<Point>, Point)> {
        let start = c.out();
        if !self.clear(c.at, start, own, false) {
            return None;
        }
        let touches_trunk = |a: Point, b: Point, allowed: Option<Point>| {
            trunk.windows(2).any(|pair| {
                overlap(span(a, b), span(pair[0], pair[1])).is_some_and(|shared| {
                    Some(shared.min()) != allowed || shared.max() != shared.min()
                })
            })
        };

        let mut candidates: Vec<Vec<Point>> = Vec::new();
        for pair in trunk.windows(2) {
            let on = span(pair[0], pair[1]);
            // The foot of the perpendicular dropped onto the trunk
            let foot = Point::new(
                start.x.max(on.min().x).min(on.max().x),
                start.y.max(on.min().y).min(on.max().y),
            );
            if foot.x == start.x || foot.y == start.y {
                candidates.push(vec![start, foot]);
            }
        }
        for vertex in trunk {
            candidates.push(vec![start, Point::new(vertex.x, start.y), *vertex]);
            candidates.push(vec![start, Point::new(start.x, vertex.y), *vertex]);
        }
        // Shortest first. For equal length, in the order they were made (deterministic).
        candidates.sort_by_key(|points| length_of(points));

        let checked = |middle: Vec<Point>| {
            let middle = simplified(middle);
            let joint = *middle.last()?;
            let mut path = vec![c.at];
            path.extend(middle.iter().copied());
            let path = simplified(path);
            let last = path.len().checked_sub(2)?;
            let fine = path.windows(2).enumerate().all(|(index, pair)| {
                // Only the first step out of the pin may touch its own pin
                let strict = index != 0;
                self.clear(pair[0], pair[1], own, strict)
                    && !touches_trunk(pair[0], pair[1], (index == last).then_some(joint))
            });
            // For a path that extends the first step without bending, make sure it
            // does not go back along the pin
            let leaves = path.get(1).is_some_and(|next| {
                let ahead = stepped(c.at, c.direction, c.at.manhattan_distance(*next));
                ahead == *next
            });
            (fine && leaves).then_some((path, joint))
        };
        candidates.into_iter().find_map(checked).or_else(|| {
            if !around {
                return None;
            }
            // If there is no plain branch, go around to somewhere on the trunk.
            // Both ends of the trunk (the one step beyond a pin) are avoided
            let grid = STUB / 2;
            let (head, tail) = (*trunk.first()?, *trunk.last()?);
            let mut goals: Vec<(Point, Option<(i8, i8)>)> = Vec::new();
            for pair in trunk.windows(2) {
                let steps = pair[0].manhattan_distance(pair[1]).as_nm() / grid.as_nm();
                let way = (
                    (pair[1].x - pair[0].x).as_nm().signum(),
                    (pair[1].y - pair[0].y).as_nm().signum(),
                );
                for step in 0..=steps {
                    let on = Point::new(
                        pair[0].x + grid * (way.0 * step),
                        pair[0].y + grid * (way.1 * step),
                    );
                    let far_from_pins =
                        on.manhattan_distance(head) >= STUB && on.manhattan_distance(tail) >= STUB;
                    if far_from_pins && !goals.iter().any(|(goal, _)| *goal == on) {
                        goals.push((on, None));
                    }
                }
            }
            if goals.is_empty() {
                return None;
            }
            self.detour(start, c.direction, &goals, own, trunk)
                .and_then(checked)
        })
    }

    fn commit(&mut self, points: &[Point]) {
        for pair in points.windows(2) {
            self.drawn.push((span(pair[0], pair[1]), pair[0], pair[1]));
        }
    }
}

/// Candidate paths between 2 points. In the order straight → L shape → Z shape.
fn middles(start: Point, goal: Point) -> Vec<Vec<Point>> {
    if start == goal {
        return vec![vec![start]];
    }
    let mut out = Vec::new();
    if start.x == goal.x || start.y == goal.y {
        out.push(vec![start, goal]);
    }
    out.push(vec![start, Point::new(goal.x, start.y), goal]);
    out.push(vec![start, Point::new(start.x, goal.y), goal]);
    // Z shape. Try the turning position shifted little by little from the middle.
    let grid = STUB / 2;
    let mid_x = ((start.x + goal.x) / 2).snap_to(grid);
    let mid_y = ((start.y + goal.y) / 2).snap_to(grid);
    for offset in [0_i64, 1, -1, 2, -2, 3, -3] {
        let x = mid_x + STUB * offset;
        out.push(vec![
            start,
            Point::new(x, start.y),
            Point::new(x, goal.y),
            goal,
        ]);
        let y = mid_y + STUB * offset;
        out.push(vec![
            start,
            Point::new(start.x, y),
            Point::new(goal.x, y),
            goal,
        ]);
    }
    out.into_iter().map(simplified).collect()
}

fn kind_of(net: &Net) -> LabelKind {
    match net.role {
        NetRole::Ground => LabelKind::Ground,
        NetRole::Power => LabelKind::Power,
        _ => LabelKind::Signal,
    }
}

fn label_for(net: &Net, end: &End) -> NetLabel {
    NetLabel {
        net: net.name.clone(),
        at: end.out(),
        direction: end.direction,
        kind: kind_of(net),
        anchor: end.at,
        pin: Some(end.pin.clone()),
    }
}

/// A label placed on a wire. **So that it can be seen that the pins joined by
/// the wire and the pins shown by labels are the same net.**
fn label_on(net: &Net, wire: &[Point]) -> Option<NetLabel> {
    let longest = wire
        .windows(2)
        .max_by_key(|pair| pair[0].manhattan_distance(pair[1]))?;
    let at = longest[0].midpoint(longest[1]);
    Some(NetLabel {
        net: net.name.clone(),
        at,
        // up for a horizontal segment, right for a vertical one
        direction: if longest[0].y == longest[1].y {
            (0, 1)
        } else {
            (1, 0)
        },
        kind: LabelKind::Signal,
        anchor: at,
        pin: None,
    })
}

/// Derives what to draw from the sheet and the netlist.
///
/// `symbol_of` looks up the symbol itself from the **symbol name**
/// ([`SymbolInstance::symbol`]).
///
/// # Determinism
///
/// The same input gives the same picture. Nets are processed in ID order,
/// pins in sheet order.
pub fn derive<'a>(
    schematic: &Schematic,
    netlist: &Netlist,
    symbol_of: impl Fn(&str) -> Option<&'a Symbol>,
) -> Drawing {
    let mut out = Drawing::default();
    let mut router = Router {
        bodies: Vec::new(),
        ends: Vec::new(),
        drawn: Vec::new(),
    };
    let mut index: BTreeMap<PinRef, usize> = BTreeMap::new();
    let mut roles: Vec<PinRole> = Vec::new();

    for instance in &schematic.symbols {
        let Some(symbol) = symbol_of(&instance.symbol) else {
            out.missing.push(instance.reference.clone());
            continue;
        };
        // The body is fattened a little. **A wire that grazes the edge of
        // the body looks like a pin.**
        router
            .bodies
            .push(instance.body_bounds(symbol).inflated(BODY_CLEARANCE));
        for pin in &symbol.pins {
            let key = PinRef::new(instance.reference.clone(), pin.number.clone());
            if index.contains_key(&key) {
                continue;
            }
            let at = instance.pin_position(pin);
            let direction = instance.pin_direction(pin);
            let body_end = instance.pin_body_end(pin);
            index.insert(key.clone(), router.ends.len());
            roles.push(pin.role);
            router.ends.push(End {
                pin: key,
                at,
                direction,
                shaft: span(body_end, at),
                zone: span(body_end, stepped(at, direction, STUB)),
                block: instance.block.clone(),
            });
        }
    }

    let mut connected: BTreeSet<usize> = BTreeSet::new();
    for net in netlist.nets() {
        let mut ends: Vec<End> = Vec::new();
        for pin in &net.pins {
            match index.get(&pin.pin) {
                Some(found) if connected.insert(*found) => ends.push(router.ends[*found].clone()),
                // if the same pin comes up twice, it is not drawn twice
                Some(_) => {}
                None => out.orphans.push(pin.pin.clone()),
            }
        }

        let wireable = kind_of(net) == LabelKind::Signal
            && (2..=3).contains(&net.pins.len())
            && ends.len() == net.pins.len()
            && ends.iter().all(|end| end.block == ends[0].block);
        let routed = wireable && route_net(&mut router, &mut out, net, &ends);
        if !routed {
            out.labels
                .extend(ends.iter().map(|end| label_for(net, end)));
        }
    }

    for (end, role) in router.ends.iter().zip(&roles) {
        let wired = index.get(&end.pin).is_some_and(|i| connected.contains(i));
        if !wired && *role != PinRole::NoConnect {
            out.unconnected.push(PinMark {
                reference: end.pin.reference.clone(),
                pin: end.pin.pad.clone(),
                at: end.at,
            });
        }
    }
    out
}

/// Why this net is **not drawn as wires**. `None` if every pin is connected
/// by wires.
///
/// Connecting 2 pins with the wiring tool can give labels of the same name
/// instead of a wire (the rules of [`derive`]). **Unless the reason is given,
/// there is no telling whether they were connected.**
pub fn why_not_wired(drawing: &Drawing, schematic: &Schematic, net: &Net) -> Option<&'static str> {
    let wired = drawing.wires.iter().any(|wire| wire.net == net.name);
    let labelled = drawing.labels.iter().any(|label| label.net == net.name);
    if wired && !labelled {
        return None;
    }
    if kind_of(net) != LabelKind::Signal {
        return Some(tr!(
            "Power and GND are drawn as a symbol on each pin, not as wires"
        ));
    }
    if net.pins.len() > 3 {
        return Some(tr!(
            "A net with 4 or more pins is drawn with name labels, not wires"
        ));
    }
    if wired {
        return Some(tr!(
            "No branch can reach the third pin (the way out of the pin is blocked; clear it and the wire appears)"
        ));
    }
    let block_of = |pin: &PinRef| {
        schematic
            .symbols
            .iter()
            .find(|instance| instance.reference == pin.reference)
            .map(|instance| instance.block.clone())
    };
    let blocks: Vec<_> = net.pins.iter().map(|pin| block_of(&pin.pin)).collect();
    if blocks.iter().any(Option::is_none) {
        return Some(tr!(
            "The net has a pin of a component that is not on the sheet"
        ));
    }
    if blocks.windows(2).any(|pair| pair[0] != pair[1]) {
        return Some(tr!(
            "A connection across blocks (frames) is drawn with name labels, not wires"
        ));
    }
    Some(tr!(
        "The way out of a pin is blocked, so no wire can pass (clear the way out of the pin and the wire appears)"
    ))
}

/// Draws one net as wires. `true` if it could be drawn.
fn route_net(router: &mut Router, out: &mut Drawing, net: &Net, ends: &[End]) -> bool {
    let wire = |points: Vec<Point>| Wire {
        net: net.name.clone(),
        points,
    };
    if let [a, b] = ends {
        let Some(points) = router.connect(a, b, true) else {
            return false;
        };
        router.commit(&points);
        out.wires.push(wire(points));
        return true;
    }
    let [_, _, _] = ends else {
        return false;
    };

    // 3 pins. Join 2 with a trunk and connect the remaining one with a branch.
    // Which 2 make the trunk is tried in turn.
    //
    // **First try everything with plain paths only, and if that fails, once
    // more with going around allowed.** Mixing going around in from the start
    // changes the shape even of nets that drew plainly, because the detour of
    // a pair tried earlier gets chosen, and wires pass over labels and
    // ground symbols that the plain path stays clear of.
    let own: Vec<&End> = ends.iter().collect();
    let mut first_trunk: Option<(usize, Vec<Point>)> = None;
    for around in [false, true] {
        let trunks: Vec<(usize, Vec<Point>)> = [2_usize, 1, 0]
            .into_iter()
            .filter_map(|third| {
                let (a, b) = match third {
                    2 => (&ends[0], &ends[1]),
                    1 => (&ends[0], &ends[2]),
                    _ => (&ends[1], &ends[2]),
                };
                router.connect(a, b, around).map(|trunk| (third, trunk))
            })
            .collect();
        for (third, trunk) in &trunks {
            if let Some((branch, joint)) = router.branch(&ends[*third], trunk, &own, around) {
                router.commit(trunk);
                router.commit(&branch);
                out.wires.push(wire(trunk.clone()));
                out.wires.push(wire(branch));
                out.junctions.push(joint);
                return true;
            }
        }
        if first_trunk.is_none() {
            first_trunk = trunks.into_iter().next();
        }
    }
    // The branch cannot be drawn. **The 2 pins that could be joined stay a
    // wire**, and the remaining one becomes a label. The wire gets a label of
    // the same name too, so it reads that the 3 pins are the same net.
    let Some((third, trunk)) = first_trunk else {
        return false;
    };
    router.commit(&trunk);
    out.labels.extend(label_on(net, &trunk));
    out.labels.push(label_for(net, &ends[third]));
    out.wires.push(wire(trunk));
    true
}

/// The frame of each block. For drawing with a title. In name order.
pub fn block_frames<'a>(
    schematic: &Schematic,
    symbol_of: impl Fn(&str) -> Option<&'a Symbol>,
) -> Vec<(String, Aabb)> {
    let mut frames: BTreeMap<String, Aabb> = BTreeMap::new();
    for instance in &schematic.symbols {
        let (Some(block), Some(symbol)) = (&instance.block, symbol_of(&instance.symbol)) else {
            continue;
        };
        let frame = frames.entry(block.clone()).or_insert(Aabb::EMPTY);
        *frame = frame.union(instance.bounds(symbol));
    }
    frames
        .into_iter()
        .map(|(name, bounds)| (name, bounds.inflated(FRAME_PAD)))
        .collect()
}

// ── Auto-placement ─────────────────────────────────

/// The dimensions of auto-placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutOptions {
    /// The grid positions are rounded to. Components are lined up at twice
    /// this step.
    pub grid: Nm,
    /// The width kept clear around a block. **Room for labels and reference designators.**
    pub margin: Nm,
    /// Past this, it wraps to the next row.
    pub sheet_width: Nm,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            // KiCad symbols have their pins on a 1.27mm grid
            grid: Nm::new(1_270_000),
            margin: Nm::new(7_620_000),
            // A3 landscape
            sheet_width: Nm::new(420_000_000),
        }
    }
}

/// With more pins than this it counts as an IC. **The IC becomes the core of
/// a block.**
const IC_PINS: usize = 4;

struct Part<'a> {
    reference: String,
    symbol: &'a Symbol,
    explicit_block: Option<String>,
}

impl Part<'_> {
    fn is_ic(&self) -> bool {
        self.symbol.pins.len() > IC_PINS
    }
}

/// The key that sorts `C2` before `C10`.
fn natural_key(reference: &str) -> (String, u64, String) {
    let split = reference
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(reference.len());
    let digits: String = reference[split..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (
        reference[..split].to_owned(),
        digits.parse().unwrap_or(0),
        reference.to_owned(),
    )
}

fn is_signal(net: &Net) -> bool {
    !matches!(net.role, NetRole::Ground | NetRole::Power)
}

/// Assigns the components to blocks.
///
/// 1. If the caller named a block, that one
/// 2. An IC makes its own block
/// 3. A small component joins the block of **whatever it is connected to by
///    a signal** (one after another, along the chain)
/// 4. A component that touches only power and GND (a decoupling capacitor)
///    goes to the block of an IC on the same supply
/// 5. The rest go to [`OTHER_BLOCK`]
fn assign_blocks(parts: &[Part<'_>], netlist: &Netlist) -> BTreeMap<String, String> {
    let by_reference: BTreeMap<&str, &Part<'_>> = parts
        .iter()
        .map(|part| (part.reference.as_str(), part))
        .collect();
    let mut assigned: BTreeMap<String, String> = BTreeMap::new();
    for part in parts {
        if let Some(block) = &part.explicit_block {
            assigned.insert(part.reference.clone(), block.clone());
        } else if part.is_ic() {
            assigned.insert(part.reference.clone(), part.reference.clone());
        }
    }

    // Components adjacent through a signal
    let mut neighbours: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for net in netlist.nets().filter(|net| is_signal(net)) {
        for a in &net.pins {
            for b in &net.pins {
                if a.pin.reference != b.pin.reference {
                    neighbours
                        .entry(a.pin.reference.as_str())
                        .or_default()
                        .push(b.pin.reference.as_str());
                }
            }
        }
    }

    loop {
        // Decide one whole round together. **Writing part-way through
        // would make the result depend on the order.**
        let mut joined: Vec<(String, String)> = Vec::new();
        for part in parts {
            if assigned.contains_key(&part.reference) {
                continue;
            }
            // Per block: (number of connections to an IC, number of connections)
            let mut votes: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
            for other in neighbours
                .get(part.reference.as_str())
                .into_iter()
                .flatten()
            {
                let Some(block) = assigned.get(*other) else {
                    continue;
                };
                let vote = votes.entry(block.as_str()).or_default();
                vote.1 += 1;
                if by_reference.get(other).is_some_and(|part| part.is_ic()) {
                    vote.0 += 1;
                }
            }
            // On equal votes, the earlier name (the first maximum to come up
            // in BTreeMap order)
            let mut best: Option<(&str, (usize, usize))> = None;
            for (block, vote) in votes {
                if best.is_none_or(|(_, top)| vote > top) {
                    best = Some((block, vote));
                }
            }
            if let Some((block, _)) = best {
                joined.push((part.reference.clone(), block.to_owned()));
            }
        }
        if joined.is_empty() {
            break;
        }
        assigned.extend(joined);
    }

    // Decoupling capacitors. Everything is on GND, so it is not used as a clue.
    for part in parts {
        if assigned.contains_key(&part.reference) {
            continue;
        }
        let home = netlist
            .nets()
            .filter(|net| net.role == NetRole::Power)
            .filter(|net| net.pins.iter().any(|p| p.pin.reference == part.reference))
            .find_map(|net| {
                let mut hosts: Vec<&Part<'_>> = net
                    .pins
                    .iter()
                    .filter_map(|p| by_reference.get(p.pin.reference.as_str()).copied())
                    .filter(|host| host.is_ic() && assigned.contains_key(&host.reference))
                    .collect();
                hosts.sort_by_key(|host| natural_key(&host.reference));
                hosts
                    .first()
                    .and_then(|host| assigned.get(&host.reference).cloned())
            });
        assigned.insert(
            part.reference.clone(),
            home.unwrap_or_else(|| OTHER_BLOCK.to_owned()),
        );
    }
    assigned
}

/// The rotation (of 4) that makes the pin face `direction`.
fn rotation_facing(symbol: &Symbol, pin: &SymbolPin, direction: (i8, i8)) -> Angle {
    [0, 90, 180, 270]
        .into_iter()
        .map(Angle::from_deg)
        .find(|rotation| {
            SymbolInstance::new("", symbol.name.clone(), Point::ORIGIN)
                .rotated(*rotation)
                .pin_direction(pin)
                == direction
        })
        .unwrap_or(Angle::ZERO)
}

/// The space a component takes. Its bounds plus **the one step out of each
/// pin**.
///
/// Packing by the bounds alone makes a neighbouring component's label touch
/// this component's pin and look connected.
fn room(instance: &SymbolInstance, symbol: &Symbol) -> Aabb {
    let mut out = instance.bounds(symbol);
    for pin in &symbol.pins {
        // **Beyond a pin that leaves sideways, room to write the net name is
        // taken as well.** Clearing only the end of the pin makes it overlap
        // the neighbouring component's net name and it cannot be read (`DECA`
        // and `VDD` look like one word).
        let direction = instance.pin_direction(pin);
        let reach = if direction.0 == 0 {
            STUB
        } else {
            STUB * LABEL_ROOM
        };
        out = out.extended(stepped(instance.pin_position(pin), direction, reach));
    }
    out
}

/// The width taken beyond a pin that leaves sideways (as a multiple of
/// [`STUB`]). About 6 characters of net name.
const LABEL_ROOM: i64 = 3;

/// Lays out the inside of one block. Returns coordinates with the core's
/// origin at (0, 0).
fn layout_block(
    members: &[&Part<'_>],
    netlist: &Netlist,
    block: &str,
    options: &LayoutOptions,
) -> Vec<SymbolInstance> {
    let pitch = options.grid * 2;
    let net_of: BTreeMap<PinRef, &Net> = netlist
        .nets()
        .flat_map(|net| net.pins.iter().map(move |pin| (pin.pin.clone(), net)))
        .collect();

    // The core is the component with the most pins. On a tie, the lower
    // number (members is in number order).
    let mut anchor = 0;
    for (index, member) in members.iter().enumerate() {
        if member.symbol.pins.len() > members[anchor].symbol.pins.len() {
            anchor = index;
        }
    }
    let instance = |part: &Part<'_>, at: Point, rotation: Angle| {
        SymbolInstance::new(part.reference.clone(), part.symbol.name.clone(), at)
            .rotated(rotation)
            .in_block(block)
    };

    let mut placed: Vec<(usize, SymbolInstance)> = vec![(
        anchor,
        instance(members[anchor], Point::ORIGIN, Angle::ZERO),
    )];
    let free = |candidate: &SymbolInstance, symbol: &Symbol, placed: &[(usize, SymbolInstance)]| {
        let wanted = room(candidate, symbol).inflated(options.grid);
        !placed
            .iter()
            .any(|(index, other)| room(other, members[*index].symbol).intersects(wanted))
    };

    // Put the components connected by a signal next to the pin they connect
    // to, facing that pin. Components connected in turn to a placed component
    // (the LED beyond the resistor) are picked up in the same round.
    let mut waiting: Vec<usize> = (0..members.len()).filter(|i| *i != anchor).collect();
    // Start with the components with the most connections to the core (the
    // crystal). **The near seats go to the components with many wires.**
    let links_to_anchor = |index: usize| {
        let member = members[index];
        member
            .symbol
            .pins
            .iter()
            .filter(|pin| {
                let key = PinRef::new(member.reference.clone(), pin.number.clone());
                net_of.get(&key).is_some_and(|net| {
                    is_signal(net)
                        && net
                            .pins
                            .iter()
                            .any(|p| p.pin.reference == members[anchor].reference)
                })
            })
            .count()
    };
    waiting.sort_by_key(|index| core::cmp::Reverse(links_to_anchor(*index)));
    loop {
        let mut progressed = false;
        let mut still: Vec<usize> = Vec::new();
        for index in waiting {
            let member = members[index];
            // (own pin, the tip of the other pin, the direction of the other
            // pin). Connections to the core come first.
            let mut link: Option<(&SymbolPin, Point, (i8, i8))> = None;
            'search: for anchor_only in [true, false] {
                for pin in &member.symbol.pins {
                    let key = PinRef::new(member.reference.clone(), pin.number.clone());
                    let Some(net) = net_of.get(&key).filter(|net| is_signal(net)) else {
                        continue;
                    };
                    for (other_index, other) in &placed {
                        if anchor_only && *other_index != anchor {
                            continue;
                        }
                        let other_symbol = members[*other_index].symbol;
                        let target = other_symbol.pins.iter().find(|candidate| {
                            net.pins.iter().any(|p| {
                                p.pin.reference == other.reference && p.pin.pad == candidate.number
                            })
                        });
                        if let Some(target) = target {
                            link = Some((
                                pin,
                                other.pin_position(target),
                                other.pin_direction(target),
                            ));
                            break 'search;
                        }
                    }
                }
            }
            let Some((pin, tip, direction)) = link else {
                still.push(index);
                continue;
            };
            let rotation = rotation_facing(member.symbol, pin, (-direction.0, -direction.1));
            let mut candidate = instance(member, Point::ORIGIN, rotation);
            let own_tip = candidate.pin_position(pin);
            // Facing pins are 3 steps apart. The one step of each side, plus a
            // gap in which the wire is visible.
            let want = stepped(tip, direction, pitch * 3);
            candidate.at = Point::new(want.x - own_tip.x, want.y - own_tip.y).snap_to(options.grid);
            // If it is taken, move away in the direction of the pin. **Shifting
            // sideways makes it unclear which pin the component belongs to.**
            while !free(&candidate, member.symbol, &placed) {
                candidate.at = stepped(candidate.at, direction, pitch);
            }
            placed.push((index, candidate));
            progressed = true;
        }
        waiting = still;
        if !progressed || waiting.is_empty() {
            break;
        }
    }

    // The rest (decoupling capacitors and the like) go in one row underneath.
    let mut extent = Aabb::EMPTY;
    for (index, other) in &placed {
        extent = extent.union(other.bounds(members[*index].symbol));
    }
    let row_top = extent.min().y - pitch * 3;
    let mut cursor = extent.min().x;
    for index in waiting {
        let member = members[index];
        let mut candidate = instance(member, Point::ORIGIN, Angle::ZERO);
        let bounds = candidate.bounds(member.symbol);
        candidate.at =
            Point::new(cursor - bounds.min().x, row_top - bounds.max().y).snap_to(options.grid);
        while !free(&candidate, member.symbol, &placed) {
            candidate.at = stepped(candidate.at, (1, 0), pitch);
        }
        cursor = candidate.bounds(member.symbol).max().x + pitch * 2;
        placed.push((index, candidate));
    }

    placed.into_iter().map(|(_, instance)| instance).collect()
}

/// The nearest place that is not taken. Searched in a spiral.
fn nearest_free(
    mut instance: SymbolInstance,
    symbol: &Symbol,
    taken: &[Aabb],
    step: Nm,
) -> SymbolInstance {
    let home = instance.at;
    for ring in 0_i64..400 {
        for dy in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs().max(dy.abs()) != ring {
                    continue;
                }
                instance.at = Point::new(home.x + step * dx, home.y + step * dy);
                let bounds = instance.bounds(symbol);
                if !taken.iter().any(|other| other.intersects(bounds)) {
                    return instance;
                }
            }
        }
    }
    instance.at = home;
    instance
}

/// Lays the components of the netlist out on the sheet.
///
/// `symbol_of_ref` looks up, from a **reference designator** (`U1`), its
/// symbol and the name of the block it belongs to (if known).
///
/// # Promises
///
/// - **What a person placed does not move.** A [`Placed::Human`] in
///   `existing` comes back with its position and rotation as they were. The
///   other components avoid it.
/// - **A component that is not in the netlist disappears.** A component
///   removed from the circuit does not stay in the picture.
/// - **Deterministic.** The same input gives the same placement.
/// - Positions sit on [`LayoutOptions::grid`]. Component bounds do not
///   overlap.
///
/// A component whose symbol cannot be looked up cannot be placed
/// ([`derive()`] reports it as `orphans`).
pub fn auto_layout<'a>(
    netlist: &Netlist,
    symbol_of_ref: impl Fn(&str) -> Option<(&'a Symbol, Option<String>)>,
    existing: &Schematic,
    options: &LayoutOptions,
) -> Schematic {
    let references: BTreeSet<&str> = netlist
        .nets()
        .flat_map(|net| net.pins.iter().map(|pin| pin.pin.reference.as_str()))
        .collect();
    let mut parts: Vec<Part<'a>> = references
        .iter()
        .filter_map(|reference| {
            let (symbol, explicit_block) = symbol_of_ref(reference)?;
            Some(Part {
                reference: (*reference).to_owned(),
                symbol,
                explicit_block,
            })
        })
        .collect();
    parts.sort_by_key(|part| natural_key(&part.reference));
    let block_of = assign_blocks(&parts, netlist);

    // ── 1. Build the ideal arrangement, ignoring what the person placed ──
    // So that everything else is not rebuilt just because the person moved
    // one thing, **the arrangement is built the same every time, and only the
    // places that collide with the person's things are shifted afterwards.**
    let mut blocks: BTreeMap<&str, Vec<&Part<'a>>> = BTreeMap::new();
    for part in &parts {
        if let Some(block) = block_of.get(&part.reference) {
            blocks.entry(block.as_str()).or_default().push(part);
        }
    }
    // Blocks with a large IC first. On a tie, in name order (BTreeMap order).
    let mut order: Vec<(&str, Vec<&Part<'a>>)> = blocks.into_iter().collect();
    order.sort_by_key(|(_, members)| {
        core::cmp::Reverse(members.iter().map(|m| m.symbol.pins.len()).max())
    });

    let symbol_by_reference: BTreeMap<&str, &Symbol> = parts
        .iter()
        .map(|part| (part.reference.as_str(), part.symbol))
        .collect();
    let pitch = options.grid * 2;
    let mut ideal: Vec<SymbolInstance> = Vec::new();
    let (mut x, mut row_top, mut row_height) = (Nm::ZERO, Nm::ZERO, Nm::ZERO);
    for (block, members) in &order {
        let local = layout_block(members, netlist, block, options);
        let mut extent = Aabb::EMPTY;
        for instance in &local {
            if let Some(symbol) = symbol_by_reference.get(instance.reference.as_str()) {
                extent = extent.union(instance.bounds(symbol));
            }
        }
        let extent = extent.inflated(options.margin);
        if x > Nm::ZERO && x + extent.width() > options.sheet_width {
            x = Nm::ZERO;
            row_top -= row_height;
            row_height = Nm::ZERO;
        }
        // Align the top left to (x, row_top). The shift is put on the grid too.
        let shift = Point::new(x - extent.min().x, row_top - extent.max().y).snap_to(pitch);
        ideal.extend(local.into_iter().map(|mut instance| {
            instance.at = Point::new(instance.at.x + shift.x, instance.at.y + shift.y);
            instance
        }));
        x += extent.width() + pitch;
        row_height = row_height.max(extent.height() + pitch);
    }

    // ── 2. Set down what the person placed first, then the rest where it does not collide ──
    let mut placed: Vec<SymbolInstance> = Vec::new();
    let mut taken: Vec<Aabb> = Vec::new();
    for instance in &existing.symbols {
        if instance.placed_by != Placed::Human
            || !references.contains(instance.reference.as_str())
            || placed.iter().any(|p| p.reference == instance.reference)
        {
            continue;
        }
        let mut kept = instance.clone();
        if let Some(symbol) = symbol_by_reference.get(kept.reference.as_str()) {
            // Position and rotation are the person's. The symbol name and
            // the block are decided by the circuit.
            kept.symbol.clone_from(&symbol.name);
            taken.push(kept.bounds(symbol));
        }
        if kept.block.is_none() {
            kept.block = block_of.get(&kept.reference).cloned();
        }
        placed.push(kept);
    }
    for instance in ideal {
        if placed.iter().any(|p| p.reference == instance.reference) {
            continue;
        }
        let Some(symbol) = symbol_by_reference.get(instance.reference.as_str()) else {
            continue;
        };
        let settled = nearest_free(instance, symbol, &taken, pitch);
        taken.push(settled.bounds(symbol));
        placed.push(settled);
    }

    placed.sort_by_key(|instance| natural_key(&instance.reference));
    Schematic { symbols: placed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::Contour;
    use copperweft_model::{NetPin, PinRole};
    use copperweft_units::mm;

    #[test]
    fn detour_breaks_equal_cost_goal_ties_by_grid_order() {
        let mut router = Router {
            bodies: vec![Aabb::from_point(p("2.54", "0"))],
            ends: vec![],
            drawn: vec![],
        };
        let start = p("0", "0");
        let upper = p("5.08", "2.54");
        let lower = p("5.08", "-2.54");
        let goals = [(upper, None), (lower, None)];
        let route = |router: &Router| router.detour(start, (1, 0), &goals, &[], &[]);
        let path = route(&router).expect("two equally short detours");
        assert_eq!(path.last(), Some(&lower));
        // A wire with both endpoints outside the search area still blocks
        // a goal on it. Filtering by its endpoints would miss the overlap.
        router.commit(&[p("-50", "-2.54"), p("50", "-2.54")]);
        assert_eq!(route(&router).unwrap().last(), Some(&upper));
    }

    fn mmv(text: &str) -> Nm {
        mm(text).expect("literal")
    }

    fn p(x: &str, y: &str) -> Point {
        Point::new(mmv(x), mmv(y))
    }

    /// An MCU with 4 pins on each of the left and right.
    fn mcu() -> Symbol {
        let left = |number: &str, name: &str, role, y: &str| {
            SymbolPin::new(number, name, role).at(p("-10.16", y), Angle::from_deg(0), mmv("2.54"))
        };
        let right = |number: &str, name: &str, role, y: &str| {
            SymbolPin::new(number, name, role).at(p("10.16", y), Angle::from_deg(180), mmv("2.54"))
        };
        Symbol {
            reference_prefix: "U".into(),
            graphics: vec![Contour::from_aabb(Aabb::from_corners(
                p("-7.62", "-6.35"),
                p("7.62", "6.35"),
            ))],
            pins: vec![
                left("1", "XC1", PinRole::Input, "3.81"),
                left("2", "XC2", PinRole::Output, "1.27"),
                left("3", "LED", PinRole::Output, "-1.27"),
                left("4", "NC", PinRole::NoConnect, "-3.81"),
                right("5", "VDD", PinRole::PowerIn, "3.81"),
                right("6", "GND", PinRole::PowerIn, "1.27"),
                right("7", "P1", PinRole::Bidirectional, "-1.27"),
                right("8", "SWDIO", PinRole::Bidirectional, "-3.81"),
            ],
            ..Symbol::new("MCU")
        }
    }

    /// The same shape as KiCad's `Device:R`. Upright, with pins at top and bottom.
    fn two_pin(name: &str) -> Symbol {
        Symbol {
            graphics: vec![Contour::from_aabb(Aabb::from_corners(
                p("-1.016", "-2.54"),
                p("1.016", "2.54"),
            ))],
            pins: vec![
                SymbolPin::new("1", "~", PinRole::Passive).at(
                    p("0", "3.81"),
                    Angle::from_deg(270),
                    mmv("1.27"),
                ),
                SymbolPin::new("2", "~", PinRole::Passive).at(
                    p("0", "-3.81"),
                    Angle::from_deg(90),
                    mmv("1.27"),
                ),
            ],
            ..Symbol::new(name)
        }
    }

    struct Library {
        mcu: Symbol,
        c: Symbol,
        r: Symbol,
        led: Symbol,
        xtal: Symbol,
    }

    impl Library {
        fn new() -> Self {
            Self {
                mcu: mcu(),
                c: two_pin("C"),
                r: two_pin("R"),
                led: two_pin("LED"),
                xtal: two_pin("XTAL"),
            }
        }

        fn by_reference(&self, reference: &str) -> Option<(&Symbol, Option<String>)> {
            let symbol = match reference.chars().next()? {
                'U' => &self.mcu,
                'C' => &self.c,
                'R' => &self.r,
                'D' => &self.led,
                'Y' => &self.xtal,
                _ => return None,
            };
            Some((symbol, None))
        }

        fn by_name(&self, name: &str) -> Option<&Symbol> {
            [&self.mcu, &self.c, &self.r, &self.led, &self.xtal]
                .into_iter()
                .find(|symbol| symbol.name == name)
        }
    }

    fn net(name: &str, role: NetRole, pins: &[(&str, &str)]) -> Net {
        Net::new(name).with_role(role).with_pins(
            pins.iter()
                .map(|(reference, pad)| NetPin::new(PinRef::new(*reference, *pad))),
        )
    }

    /// MCU + crystal + 2 load capacitors + 3 decoupling capacitors + an LED and a resistor.
    fn a_netlist() -> Netlist {
        let mut netlist = Netlist::new();
        netlist.add(net(
            "GND",
            NetRole::Ground,
            &[
                ("U1", "6"),
                ("C1", "2"),
                ("C2", "2"),
                ("C3", "2"),
                ("C4", "2"),
                ("C5", "2"),
                ("D1", "2"),
            ],
        ));
        netlist.add(net(
            "VDD",
            NetRole::Power,
            &[("U1", "5"), ("C3", "1"), ("C4", "1"), ("C5", "1")],
        ));
        netlist.add(net(
            "XC1",
            NetRole::Clock,
            &[("U1", "1"), ("Y1", "1"), ("C1", "1")],
        ));
        netlist.add(net(
            "XC2",
            NetRole::Clock,
            &[("U1", "2"), ("Y1", "2"), ("C2", "1")],
        ));
        netlist.add(net(
            "LED_DRV",
            NetRole::Digital,
            &[("U1", "3"), ("R1", "1")],
        ));
        netlist.add(net("LED_A", NetRole::Unknown, &[("R1", "2"), ("D1", "1")]));
        netlist.add(net("SWDIO", NetRole::Debug, &[("U1", "8")]));
        netlist
    }

    fn laid_out(library: &Library, netlist: &Netlist, existing: &Schematic) -> Schematic {
        auto_layout(
            netlist,
            |reference| library.by_reference(reference),
            existing,
            &LayoutOptions::default(),
        )
    }

    fn assert_no_overlap(library: &Library, sheet: &Schematic) {
        for (index, a) in sheet.symbols.iter().enumerate() {
            for b in &sheet.symbols[index + 1..] {
                let a_bounds = a.bounds(library.by_name(&a.symbol).expect("symbol"));
                let b_bounds = b.bounds(library.by_name(&b.symbol).expect("symbol"));
                assert!(
                    !a_bounds.intersects(b_bounds),
                    "{} and {} overlap",
                    a.reference,
                    b.reference
                );
            }
        }
    }

    #[test]
    fn every_part_of_the_netlist_is_placed_once() {
        let library = Library::new();
        let sheet = laid_out(&library, &a_netlist(), &Schematic::new());
        let references: Vec<&str> = sheet.symbols.iter().map(|i| i.reference.as_str()).collect();
        assert_eq!(
            references,
            ["C1", "C2", "C3", "C4", "C5", "D1", "R1", "U1", "Y1"]
        );
    }

    /// ★ Component bounds do not overlap. **If they do, it cannot be read whose pin is whose.**
    #[test]
    fn no_two_symbols_overlap() {
        let library = Library::new();
        let sheet = laid_out(&library, &a_netlist(), &Schematic::new());
        assert_no_overlap(&library, &sheet);
    }

    /// ★ The same input gives the same placement. **If the picture changes every
    /// time it is opened, a person cannot remember where things are.**
    #[test]
    fn the_layout_is_deterministic() {
        let library = Library::new();
        let first = laid_out(&library, &a_netlist(), &Schematic::new());
        let second = laid_out(&library, &a_netlist(), &Schematic::new());
        assert_eq!(first, second);
        // feeding its own output back in changes nothing (what was placed
        // automatically is just placed again)
        assert_eq!(laid_out(&library, &a_netlist(), &first), first);
    }

    #[test]
    fn every_position_sits_on_the_grid() {
        let library = Library::new();
        let grid = LayoutOptions::default().grid;
        for instance in &laid_out(&library, &a_netlist(), &Schematic::new()).symbols {
            assert_eq!(
                instance.at,
                instance.at.snap_to(grid),
                "{}",
                instance.reference
            );
        }
    }

    /// ★ What a person placed does not move. The others avoid it.
    #[test]
    fn a_human_placed_symbol_does_not_move() {
        let library = Library::new();
        let netlist = a_netlist();
        let auto = laid_out(&library, &netlist, &Schematic::new());

        // the person moves the resistor right on top of where the MCU would be placed
        let mut edited = auto.clone();
        let mcu_at = edited.get("U1").expect("U1").at;
        let resistor = edited.get_mut("R1").expect("R1");
        resistor.at = mcu_at;
        resistor.rotation = Angle::DEG_90;
        resistor.placed_by = Placed::Human;
        let fixed = resistor.clone();

        let again = laid_out(&library, &netlist, &edited);
        let kept = again.get("R1").expect("R1");
        assert_eq!(kept.at, fixed.at);
        assert_eq!(kept.rotation, fixed.rotation);
        assert_eq!(kept.placed_by, Placed::Human);
        assert_ne!(
            again.get("U1").expect("U1").at,
            mcu_at,
            "the MCU did not get out of the way"
        );
        assert_no_overlap(&library, &again);
    }

    /// If the person moved only one thing, the other components that do not
    /// collide stay as they were.
    #[test]
    fn moving_one_symbol_leaves_the_rest_where_they_were() {
        let library = Library::new();
        let netlist = a_netlist();
        let auto = laid_out(&library, &netlist, &Schematic::new());
        let mut edited = auto.clone();
        let led = edited.get_mut("D1").expect("D1");
        led.at = Point::new(led.at.x, led.at.y + mmv("101.6"));
        led.placed_by = Placed::Human;

        let again = laid_out(&library, &netlist, &edited);
        for instance in &auto.symbols {
            if instance.reference != "D1" {
                assert_eq!(again.get(&instance.reference), Some(instance));
            }
        }
    }

    /// ★ A component removed from the circuit disappears from the picture too.
    #[test]
    fn a_part_removed_from_the_netlist_loses_its_instance() {
        let library = Library::new();
        let before = laid_out(&library, &a_netlist(), &Schematic::new());
        assert!(before.get("C5").is_some());

        let mut netlist = Netlist::new();
        for source in a_netlist().nets() {
            let mut net = source.clone();
            net.pins.retain(|pin| pin.pin.reference != "C5");
            netlist.add(net);
        }
        // even what a person placed is not kept if it is not in the circuit
        let mut edited = before.clone();
        edited.get_mut("C5").expect("C5").placed_by = Placed::Human;
        let after = laid_out(&library, &netlist, &edited);
        assert!(after.get("C5").is_none());
        assert_eq!(after.symbols.len(), before.symbols.len() - 1);
    }

    /// A small component joins the block of the IC it connects to. So do the
    /// decoupling capacitors, and the LED beyond the resistor.
    #[test]
    fn small_parts_join_the_block_of_the_ic_they_serve() {
        let library = Library::new();
        let sheet = laid_out(&library, &a_netlist(), &Schematic::new());
        for instance in &sheet.symbols {
            assert_eq!(
                instance.block.as_deref(),
                Some("U1"),
                "{}",
                instance.reference
            );
        }
        let frames = block_frames(&sheet, |name| library.by_name(name));
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].0, "U1");
        for instance in &sheet.symbols {
            let bounds = instance.bounds(library.by_name(&instance.symbol).expect("symbol"));
            assert!(frames[0].1.contains_aabb(bounds), "{}", instance.reference);
        }
    }

    /// The block the caller named wins. A component with no IC goes to
    /// "Other".
    #[test]
    fn an_explicit_block_wins_and_strays_go_to_the_other_block() {
        let library = Library::new();
        let mut netlist = a_netlist();
        netlist.add(net("LOOP", NetRole::Unknown, &[("R8", "1"), ("R9", "1")]));
        let sheet = auto_layout(
            &netlist,
            |reference| {
                let (symbol, _) = library.by_reference(reference)?;
                Some((symbol, (reference == "C3").then(|| "Power".to_owned())))
            },
            &Schematic::new(),
            &LayoutOptions::default(),
        );
        assert_eq!(sheet.get("C3").expect("C3").block.as_deref(), Some("Power"));
        assert_eq!(
            sheet.get("R8").expect("R8").block.as_deref(),
            Some(OTHER_BLOCK)
        );
        assert_no_overlap(&library, &sheet);
    }

    /// It is placed facing the pin it connects to. **If the directions match,
    /// the wire can be drawn straight.**
    #[test]
    fn a_small_part_faces_the_pin_it_connects_to() {
        let library = Library::new();
        let sheet = laid_out(&library, &a_netlist(), &Schematic::new());
        let mcu_instance = sheet.get("U1").expect("U1");
        let resistor = sheet.get("R1").expect("R1");
        let mcu_pin = library.mcu.pin("3").expect("pin");
        let resistor_pin = library.r.pin("1").expect("pin");
        let away = mcu_instance.pin_direction(mcu_pin);
        assert_eq!(
            resistor.pin_direction(resistor_pin),
            (-away.0, -away.1),
            "they do not face each other"
        );
        assert_eq!(
            resistor.pin_position(resistor_pin).y,
            mcu_instance.pin_position(mcu_pin).y,
            "not at the same height"
        );
    }

    fn drawn(library: &Library) -> (Schematic, Netlist, Drawing) {
        let netlist = a_netlist();
        let sheet = laid_out(library, &netlist, &Schematic::new());
        let drawing = derive(&sheet, &netlist, |name| library.by_name(name));
        (sheet, netlist, drawing)
    }

    /// ★ Every pin has the end of a wire or a label. **A pin with nothing on it
    /// looks like a forgotten connection.**
    #[test]
    fn every_netlist_pin_ends_a_wire_or_carries_a_label() {
        let library = Library::new();
        let (sheet, netlist, drawing) = drawn(&library);
        assert!(drawing.missing.is_empty());
        assert!(drawing.orphans.is_empty());
        for net in netlist.nets() {
            for pin in &net.pins {
                let instance = sheet.get(&pin.pin.reference).expect("instance");
                let symbol = library.by_name(&instance.symbol).expect("symbol");
                let at = instance.pin_position(symbol.pin(&pin.pin.pad).expect("pin"));
                let on_wire = drawing.wires.iter().any(|wire| {
                    wire.net == net.name
                        && (wire.points.first() == Some(&at) || wire.points.last() == Some(&at))
                });
                let labelled = drawing
                    .labels
                    .iter()
                    .any(|label| label.net == net.name && label.pin.as_ref() == Some(&pin.pin));
                assert!(on_wire || labelled, "{} has nothing on it", pin.pin);
                assert!(
                    !(on_wire && labelled),
                    "{} has both a wire and a label",
                    pin.pin
                );
            }
        }
    }

    /// ★ A 2-pin signal within one block becomes a wire.
    #[test]
    fn a_two_pin_signal_net_in_one_block_becomes_a_wire() {
        let library = Library::new();
        let (_, _, drawing) = drawn(&library);
        for name in ["LED_A", "LED_DRV"] {
            assert_eq!(
                drawing.wires.iter().filter(|w| w.net == name).count(),
                1,
                "{name}"
            );
            assert!(!drawing.labels.iter().any(|l| l.net == name), "{name}");
        }
    }

    /// ★ GND is not joined by wires. A GND symbol on each pin.
    #[test]
    fn a_ground_net_becomes_ground_labels() {
        let library = Library::new();
        let (_, netlist, drawing) = drawn(&library);
        assert!(!drawing.wires.iter().any(|wire| wire.net == "GND"));
        let (_, gnd) = netlist.find_by_name("GND").expect("GND");
        let labels: Vec<&NetLabel> = drawing.labels.iter().filter(|l| l.net == "GND").collect();
        assert_eq!(labels.len(), gnd.pins.len());
        assert!(labels.iter().all(|label| label.kind == LabelKind::Ground));
        assert!(
            drawing
                .labels
                .iter()
                .filter(|l| l.net == "VDD")
                .all(|label| label.kind == LabelKind::Power)
        );
    }

    /// ★ Wires are vertical and horizontal only, and do not pass through component bodies.
    #[test]
    fn wires_are_orthogonal_and_stay_out_of_symbol_bodies() {
        let library = Library::new();
        let (sheet, _, drawing) = drawn(&library);
        assert!(!drawing.wires.is_empty());
        for wire in &drawing.wires {
            assert!(wire.points.len() >= 2, "{}", wire.net);
            for pair in wire.points.windows(2) {
                assert!(
                    pair[0].x == pair[1].x || pair[0].y == pair[1].y,
                    "{} is diagonal",
                    wire.net
                );
                for instance in &sheet.symbols {
                    let body =
                        instance.body_bounds(library.by_name(&instance.symbol).expect("symbol"));
                    assert!(
                        !body.intersects(span(pair[0], pair[1])),
                        "{} passes through the body of {}",
                        wire.net,
                        instance.reference
                    );
                }
            }
        }
    }

    /// A 3-pin net makes a wire of the 2 pins that can be joined, and puts a
    /// label of the same name on the wire as well.
    #[test]
    fn a_three_pin_net_keeps_its_wire_and_names_it() {
        let library = Library::new();
        let (_, _, drawing) = drawn(&library);
        let wires = drawing.wires.iter().filter(|w| w.net == "XC1").count();
        assert!(wires >= 1, "no wire to the crystal");
        let joined = drawing.junctions.len();
        let named = drawing.labels.iter().filter(|l| l.net == "XC1").count();
        assert!(
            (wires == 2 && joined >= 1) || named >= 2,
            "the third pin is shown neither by a wire nor by a label"
        );
    }

    /// 3 pins that do not face each other are joined by a trunk, a branch and a junction.
    #[test]
    fn three_pins_are_joined_by_a_trunk_a_branch_and_a_junction() {
        let library = Library::new();
        let mut netlist = Netlist::new();
        netlist.add(net(
            "N",
            NetRole::Unknown,
            &[("R1", "1"), ("R2", "1"), ("R3", "2")],
        ));
        let mut sheet = Schematic::new();
        // R1 and R2 sit side by side, joined at their top pins; R3 is above them
        // and connects by its bottom pin
        sheet
            .symbols
            .push(SymbolInstance::new("R1", "R", p("0", "0")));
        sheet
            .symbols
            .push(SymbolInstance::new("R2", "R", p("20.32", "0")));
        sheet
            .symbols
            .push(SymbolInstance::new("R3", "R", p("10.16", "20.32")));
        let drawing = derive(&sheet, &netlist, |name| library.by_name(name));
        assert_eq!(drawing.wires.len(), 2, "{drawing:?}");
        assert_eq!(drawing.junctions.len(), 1);
        assert!(drawing.labels.is_empty());
        // the junction is on the trunk
        let joint = drawing.junctions[0];
        assert!(
            drawing.wires[0]
                .points
                .windows(2)
                .any(|pair| span(pair[0], pair[1]).contains(joint))
        );
        assert_eq!(drawing.wires[1].points.last(), Some(&joint));
    }

    /// ★ Pins that do not face each other still become a wire inside the same
    /// block. **In a placement where none of straight, L shape, Z shape gets
    /// through, it goes around the components.**
    #[test]
    fn pins_that_do_not_face_each_other_are_wired_around_the_parts_between() {
        let library = Library::new();
        let mut netlist = Netlist::new();
        netlist.add(net("N", NetRole::Unknown, &[("R1", "2"), ("R2", "1")]));
        let mut sheet = Schematic::new();
        // The bottom pin of R1 and the top pin of R2 directly above it. They
        // have their backs to each other
        sheet
            .symbols
            .push(SymbolInstance::new("R1", "R", p("0", "0")));
        sheet
            .symbols
            .push(SymbolInstance::new("R2", "R", p("0", "20.32")));
        // Line components up in between to block every vertical lane where a Z
        // shape could turn
        for (index, x) in ["-7.62", "-5.08", "-2.54", "2.54", "5.08", "7.62"]
            .into_iter()
            .enumerate()
        {
            sheet.symbols.push(SymbolInstance::new(
                format!("R{}", index + 3),
                "R",
                p(x, "10.16"),
            ));
        }
        let symbol_of = |name: &str| library.by_name(name);
        let drawing = derive(&sheet, &netlist, symbol_of);
        assert_eq!(drawing.wires.len(), 1, "{drawing:?}");
        assert!(drawing.labels.is_empty(), "{:?}", drawing.labels);
        let wire = &drawing.wires[0].points;
        // It ends at both pins, is vertical and horizontal only, and touches no
        // component body
        let end_of = |reference: &str, pin: &str| {
            let instance = sheet.get(reference).expect("component");
            instance.pin_position(library.r.pin(pin).expect("pin"))
        };
        assert_eq!(wire.first(), Some(&end_of("R1", "2")));
        assert_eq!(wire.last(), Some(&end_of("R2", "1")));
        for pair in wire.windows(2) {
            assert!(pair[0].x == pair[1].x || pair[0].y == pair[1].y, "{wire:?}");
            for instance in &sheet.symbols {
                assert!(
                    !instance
                        .body_bounds(&library.r)
                        .intersects(span(pair[0], pair[1])),
                    "passed through the body of {}: {wire:?}",
                    instance.reference
                );
            }
        }
        // It goes around outside the blocked lanes (a path a Z shape cannot reach)
        assert!(
            wire.iter().any(|point| point.x.abs() > mmv("7.62")),
            "{wire:?}"
        );
        // The same input gives the same path
        assert_eq!(derive(&sheet, &netlist, symbol_of), drawing);
    }

    /// When even going around does not get through (the way out of the pin is
    /// blocked by a component), it becomes a label.
    #[test]
    fn a_pin_whose_way_out_is_blocked_is_labelled() {
        let library = Library::new();
        let mut netlist = Netlist::new();
        netlist.add(net("N", NetRole::Unknown, &[("R1", "1"), ("R2", "1")]));
        let mut sheet = Schematic::new();
        sheet
            .symbols
            .push(SymbolInstance::new("R1", "R", p("0", "0")));
        sheet
            .symbols
            .push(SymbolInstance::new("R2", "R", p("20.32", "0")));
        // Butt another component's pin right up against the end of R1's top pin
        sheet
            .symbols
            .push(SymbolInstance::new("R3", "R", p("0", "10.16")));
        let drawing = derive(&sheet, &netlist, |name| library.by_name(name));
        assert!(drawing.wires.is_empty(), "{:?}", drawing.wires);
        assert_eq!(drawing.labels.len(), 2);
    }

    /// A signal across blocks is not made a wire. **A long wire cannot be followed.**
    #[test]
    fn a_net_across_blocks_is_labelled_instead_of_wired() {
        let library = Library::new();
        let (mut sheet, netlist, _) = drawn(&library);
        sheet.get_mut("D1").expect("D1").block = Some("Display".into());
        let drawing = derive(&sheet, &netlist, |name| library.by_name(name));
        assert!(!drawing.wires.iter().any(|wire| wire.net == "LED_A"));
        assert_eq!(
            drawing.labels.iter().filter(|l| l.net == "LED_A").count(),
            2
        );
    }

    /// ★ A pin that is in no net gets a mark. A pin that is not to be connected
    /// (`no_connect`) does not.
    #[test]
    fn a_pin_in_no_net_is_marked_unless_it_is_no_connect() {
        let library = Library::new();
        let (_, _, drawing) = drawn(&library);
        let marks: Vec<(&str, &str)> = drawing
            .unconnected
            .iter()
            .map(|mark| (mark.reference.as_str(), mark.pin.as_str()))
            .collect();
        assert_eq!(marks, [("U1", "7")]);
    }

    /// ★ What cannot be drawn is not dropped silently.
    #[test]
    fn unresolved_symbols_and_unplaced_pins_are_reported() {
        let library = Library::new();
        let (mut sheet, netlist, _) = drawn(&library);
        sheet.symbols.retain(|instance| instance.reference != "D1");
        sheet.get_mut("Y1").expect("Y1").symbol = "NO_SUCH".into();
        let drawing = derive(&sheet, &netlist, |name| library.by_name(name));
        assert_eq!(drawing.missing, ["Y1"]);
        assert!(drawing.orphans.contains(&PinRef::new("D1", "1")));
        assert!(drawing.orphans.contains(&PinRef::new("Y1", "2")));
        // A net whose other side cannot be drawn is not made a wire. The
        // remaining pin gets a label.
        assert!(!drawing.wires.iter().any(|wire| wire.net == "LED_A"));
        assert!(
            drawing
                .labels
                .iter()
                .any(|l| l.net == "LED_A" && l.pin == Some(PinRef::new("R1", "2")))
        );
    }

    #[test]
    fn deriving_twice_gives_the_same_drawing() {
        let library = Library::new();
        let (sheet, netlist, drawing) = drawn(&library);
        assert_eq!(
            derive(&sheet, &netlist, |name| library.by_name(name)),
            drawing
        );
        assert!(drawing.shows("GND"));
        assert!(!drawing.shows("NO_SUCH_NET"));
    }

    #[test]
    fn references_sort_by_their_number_not_their_spelling() {
        let mut references = vec!["C10", "C2", "U1", "C1"];
        references.sort_by_key(|reference| natural_key(reference));
        assert_eq!(references, ["C1", "C2", "C10", "U1"]);
    }
}
