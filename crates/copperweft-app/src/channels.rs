//! Single-sided dense assemblies: escape the surface, then connect the
//! resulting terminals on internal channels.
use crate::{App, route_progress::Stage};
use copperweft_geom::{Aabb, Contour, Point, Segment};
use copperweft_model::{Author, CopperLayer, NetId, NetRole, PadShape, Provenance, Track, Via};
use copperweft_units::Nm;
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

mod hdi;
type Result<T> = std::result::Result<T, Vec<String>>;

const STEP: i64 = 25_000;
const SLACK: Nm = Nm::new(1_000);
#[derive(Clone, Copy)]
struct Pad {
    at: Point,
    center: Point,
    dx: Nm,
    dy: Nm,
    radius: Nm,
    net: Option<NetId>,
    hole: Option<Nm>,
    mask: Option<Nm>,
    count: usize,
    pitch: Nm,
}
impl Pad {
    fn gap(self, p: Point) -> Nm {
        let x = ((p.x - self.at.x).abs() - self.dx).max(Nm::ZERO);
        let y = ((p.y - self.at.y).abs() - self.dy).max(Nm::ZERO);
        Point::new(x, y).distance(Point::ORIGIN) - self.radius
    }
    fn candidates(self, via_radius: Nm, gap: Nm, filled: bool) -> Vec<Point> {
        let mut points = Vec::new();
        let mut push = |x: Nm, y: Nm| {
            points.push(Point::new(self.at.x + x, self.at.y + y).snap_to(Nm::new(STEP)));
        };
        // A via fits at an array interstice if the diagonal separation
        // clears the pad and land. Check the actual neighbours after snapping.
        let d = self.pitch / 2;
        let margin = via_radius + gap + SLACK;
        if self.radius > Nm::ZERO
            && Point::new(d, d).distance(Point::ORIGIN) >= self.radius + margin
        {
            for x in [d, -d] {
                for y in [d, -d] {
                    push(x, y);
                }
            }
        }
        if self.count > 40 && self.dx != self.dy {
            let horizontal = self.dx > self.dy;
            let s = if horizontal {
                self.at.x - self.center.x
            } else {
                self.at.y - self.center.y
            };
            // Try staggered rows along the long axis of a peripheral pad.
            let step = Nm::new((margin.as_nm() / STEP + 2) * STEP);
            let first = self.dx.max(self.dy) + step;
            for size in [
                first,
                first + step,
                -first + Nm::new(STEP),
                first + step * 3 / 2,
                first + step * 2,
            ] {
                let d = if s > Nm::ZERO { size } else { -size };
                if horizontal {
                    push(d, Nm::ZERO)
                } else {
                    push(Nm::ZERO, d)
                }
            }
        }
        for k in 0..5 {
            for (x, y) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ] {
                let d = if x == 0 {
                    self.dy
                } else if y == 0 {
                    self.dx
                } else {
                    self.dx.min(self.dy)
                };
                let r = d + self.radius + Nm::new(300000 + k * 125000);
                push(r * x, r * y);
            }
        }
        if filled {
            push(Nm::ZERO, Nm::ZERO);
        }
        for d in [
            150000, 250000, 350000, 450000, 550000, 650000, 750000, 1000000,
        ] {
            for x in [-1, 0, 1] {
                for y in [-1, 0, 1] {
                    if x == 0 && y == 0 {
                        continue;
                    }
                    push(Nm::new(d * x), Nm::new(d * y));
                }
            }
        }
        points
    }
}

impl App {
    fn pads_for_channels(&self, sorted: bool) -> Vec<Pad> {
        let mut pads = Vec::new();
        let pins = self.board.netlist.pin_index();
        for c in self.board.components.values() {
            let Some(fp) = self.board.footprint_of(c) else {
                continue;
            };
            let tr = c.transform();
            for p in &fp.pads {
                let at = p.copper_center(tr);
                let rect = p.bounds_in_board(tr);
                let radius = if let PadShape::Circle { diameter } = p.shape {
                    diameter / 2
                } else {
                    Nm::ZERO
                };
                let pitch = if radius > Nm::ZERO && p.kind.drill().is_none() {
                    fp.pads
                        .iter()
                        .filter(|q| q.at != p.at)
                        .map(|q| q.at.distance(p.at))
                        .min()
                        .unwrap_or_default()
                } else {
                    Nm::ZERO
                };
                pads.push(Pad {
                    at,
                    center: c.at,
                    dx: rect.width() / 2 - radius,
                    dy: rect.height() / 2 - radius,
                    radius,
                    net: pins
                        .get(&copperweft_model::PinRef::new(&c.reference, &p.name))
                        .copied(),
                    hole: p.kind.drill(),
                    mask: p.mask_margin(),
                    count: fp.pads.len(),
                    pitch,
                });
            }
        }
        if sorted {
            pads.sort_by_key(|p| (p.count <= 40, p.radius > Nm::ZERO, Reverse(p.count)));
        }
        pads
    }
}

#[derive(Clone, Copy)]
struct Port {
    net: NetId,
    at: Point,
    via: Point,
    width: Nm,
    gap: Nm,
}

fn escape(
    pads: &[Pad],
    p: Pad,
    port: Port,
    limits: Aabb,
    ports: &[Port],
    rules: &crate::Rules,
) -> Option<Point> {
    let radius = rules.via_diameter / 2;
    let min_gap = rules.fab.min_via_to_track + rules.via_drill / 2;
    let nearby: Vec<_> = pads
        .iter()
        .filter(|q| {
            q.gap(p.at) < Nm::new(5_000_000) + rules.fab.via_pad_margin(rules.via_drill, q.mask)
        })
        .collect();
    let placed: Vec<_> = ports
        .iter()
        .filter(|q| q.at.distance(p.at) < Nm::new(7_000_000))
        .collect();
    p.candidates(radius, port.gap, rules.fab.filled_capped_vias)
        .into_iter()
        .find(|&b| {
            if !limits.contains(b) || p.at.distance(b) > Nm::new(2_000_000) {
                return false;
            }
            let s = Segment::new(p.at, b);
            for q in &placed {
                let gap = port.gap.max(q.gap) + SLACK;
                if b.distance(q.via)
                    < rules.fab.drill_spacing(rules.via_drill, rules.via_drill) + SLACK
                {
                    return false;
                }
                if q.net == port.net {
                    continue;
                }
                let other = Segment::new(q.at, q.via);
                if b.distance(q.via) < rules.via_diameter + gap
                    || s.distance_to_point(q.via)
                        < (radius + gap).max(min_gap + SLACK) + port.width / 2
                    || other.distance_to_point(b)
                        < (radius + gap).max(min_gap + SLACK) + q.width / 2
                    || s.violates_clearance(other, gap + (port.width + q.width) / 2)
                {
                    return false;
                }
            }
            let gap = port.gap + SLACK;
            let steps = (s.length().as_nm() / STEP + 1).max(1);
            for q in &nearby {
                if q.hole
                    .is_some_and(|d| q.at.distance(b) < rules.fab.drill_spacing(d, rules.via_drill))
                {
                    return false;
                }
                if !rules.fab.filled_capped_vias
                    && q.gap(b) < rules.fab.via_pad_margin(rules.via_drill, q.mask)
                {
                    return false;
                }
                if q.net == p.net {
                    continue;
                }
                if q.gap(b) < radius + gap {
                    return false;
                }
                if q.gap(p.at) > s.length() + gap + port.width / 2 {
                    continue;
                }
                for i in 0..=steps {
                    let interp = |a: Nm, b: Nm| a + Nm::new((b - a).as_nm() * i / steps);
                    if q.gap(Point::new(interp(p.at.x, b.x), interp(p.at.y, b.y)))
                        < gap + port.width / 2
                    {
                        return false;
                    }
                }
            }
            true
        })
}

#[derive(Clone, Copy)]
struct Edge {
    a: Port,
    b: Point,
    rank: usize,
}

// Prim's algorithm. Keep each pending pin's best parent and update it
// only against the newest pin. This takes quadratic time and linear space.
// The second key breaks ties between parents. Equal edges to different
// pending pins retain their current order.
fn spanning_tree<T: Copy, K: Ord>(pins: &[T], key: impl Fn(T, T) -> K) -> Vec<(T, T)> {
    let Some((&root, rest)) = pins.split_first() else {
        return Vec::new();
    };
    let mut pending: Vec<_> = rest
        .iter()
        .map(|&pin| (pin, root, key(root, pin)))
        .collect();
    let mut edges = Vec::with_capacity(rest.len());
    while let Some((index, _)) = pending.iter().enumerate().min_by_key(|(_, entry)| &entry.2) {
        let (child, parent, _) = pending.swap_remove(index);
        edges.push((parent, child));
        for (pin, best, cost) in &mut pending {
            let candidate = key(child, *pin);
            if candidate < *cost {
                *best = child;
                *cost = candidate;
            }
        }
    }
    edges
}

fn tree(ports: &[Port], planes: &BTreeMap<NetId, CopperLayer>) -> Vec<Edge> {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for p in ports {
        groups.entry(p.net).or_default().push(*p);
    }
    let mut edges = Vec::new();
    for (net, pins) in groups {
        if planes.contains_key(&net) {
            continue;
        }
        for (parent, a) in spanning_tree(&pins, |p, q| p.via.distance_sq(q.via)) {
            edges.push(Edge {
                a,
                b: parent.via,
                rank: 0,
            });
        }
    }

    edges
}

// Each cell records a net, zero for free or MAX for overlapping exclusions.
// All layers share the through-via masks. Search scratch is reused per edge.
struct Grid {
    origin: Point,
    w: usize,
    h: usize,
    blocked: Vec<u16>,
    wide: Vec<u16>,
    lanes: Vec<Vec<u16>>,
    dist: Vec<i32>,
    prev: Vec<usize>,
    touched: Vec<usize>,
}
fn mark(cell: &mut u16, id: u16) {
    if *cell == 0 {
        *cell = id
    } else if *cell != id {
        *cell = u16::MAX
    }
}
fn code(net: NetId) -> u16 {
    u16::try_from(net.raw()).unwrap_or(u16::MAX)
}
impl Grid {
    fn new(area: Aabb, n: usize) -> Result<Self> {
        let dim = |x: Nm| usize::try_from(x.as_nm() / STEP + 1).unwrap_or_default();
        let (w, h) = (dim(area.width()), dim(area.height()));
        let size = w.saturating_mul(h);
        if size.saturating_mul(n + 8) > 120_000_000 || size == 0 {
            return Err(vec!["channel grid too large or empty".into()]);
        }
        Ok(Self {
            origin: area.min().snap_to(Nm::new(STEP)),
            w,
            h,
            blocked: vec![0; size],
            wide: vec![0; size],
            lanes: vec![vec![0; size]; n],
            dist: vec![i32::MAX; size],
            prev: vec![0; size],
            touched: vec![],
        })
    }
    fn cell(&self, p: Point) -> usize {
        let d = p - self.origin;
        let pos = |x: Nm| usize::try_from((x.as_nm() + STEP / 2) / STEP).unwrap_or_default();
        pos(d.x).min(self.w - 1) + self.w * pos(d.y).min(self.h - 1)
    }
    fn point(&self, i: usize) -> Point {
        self.origin
            + copperweft_geom::Vec2::from_nm(
                i64::try_from(i % self.w).unwrap() * STEP,
                i64::try_from(i / self.w).unwrap() * STEP,
            )
    }
    fn disk(&mut self, p: Point, r: Nm, wide: Nm, id: u16) {
        let lo = self.cell(Point::new(p.x - wide, p.y - wide));
        let hi = self.cell(Point::new(p.x + wide, p.y + wide));
        for y in lo / self.w..=hi / self.w {
            for x in lo % self.w..=hi % self.w {
                let i = y * self.w + x;
                let d = self.point(i).distance(p);
                if d < r {
                    mark(&mut self.blocked[i], id)
                }
                if d < wide {
                    mark(&mut self.wide[i], id)
                }
            }
        }
    }
    fn path(&mut self, e: Edge, l: usize, wide: bool, budget: usize) -> Option<Vec<usize>> {
        let src = self.cell(e.a.via);
        let dst = self.cell(e.b);
        let id = code(e.a.net);
        let mask = if wide { &self.wide } else { &self.blocked };
        let lane = &self.lanes[l];
        let free = |i: usize| (mask[i] == 0 || mask[i] == id) && (lane[i] == 0 || lane[i] == id);
        if !free(src) || !free(dst) {
            return None;
        }
        for i in self.touched.drain(..) {
            self.dist[i] = i32::MAX
        }
        let w = self.w;
        let heuristic = |i: usize| {
            let dx = (i % w).abs_diff(dst % w);
            let dy = (i / w).abs_diff(dst / w);
            i32::try_from(16 * dx.max(dy) + 6 * dx.min(dy)).unwrap()
        };
        let mut heap = BinaryHeap::new();
        self.dist[src] = 0;
        self.prev[src] = src;
        self.touched.push(src);
        heap.push((Reverse(heuristic(src)), 0, src));
        while let Some((_, g, i)) = heap.pop() {
            if self.dist[i] != g {
                continue;
            }
            if i == dst {
                let mut path = vec![i];
                let mut at = i;
                while at != src {
                    at = self.prev[at];
                    path.push(at);
                }
                return Some(path);
            }
            if self.touched.len() > budget {
                break;
            }
            self.dist[i] = -1;
            let x = i % w;
            if x == 0 || x + 1 == w || i < w || i + w >= mask.len() {
                continue;
            }
            for next in [
                i + 1,
                i - 1,
                i + w,
                i - w,
                i + w + 1,
                i + w - 1,
                i - w + 1,
                i - w - 1,
            ] {
                if !free(next) {
                    continue;
                }
                let step = if next.abs_diff(i) == 1 || next.abs_diff(i) == w {
                    10
                } else {
                    14
                };
                let bend = if i == src || i.wrapping_sub(self.prev[i]) == next.wrapping_sub(i) {
                    0
                } else {
                    30
                };
                let cost = g + step + bend;
                if cost >= self.dist[next] {
                    continue;
                }
                if self.dist[next] == i32::MAX {
                    self.touched.push(next)
                }
                self.dist[next] = cost;
                self.prev[next] = i;
                heap.push((Reverse(cost + heuristic(next)), cost, next));
            }
        }
        None
    }
    fn draw(
        &mut self,
        e: Edge,
        layers: &[CopperLayer],
        width: Nm,
        preferred: Option<CopperLayer>,
    ) -> Option<Track> {
        let vertical = (e.a.via.y - e.b.y).abs() > (e.a.via.x - e.b.x).abs() * 2;
        let split = layers.len().div_ceil(2);
        let mut order: Vec<_> = (0..layers.len()).collect();
        order.sort_by_key(|&l| {
            (
                Some(layers[l]) != preferred,
                l >= layers.len() - 2,
                if vertical { l < split } else { l >= split },
                (l + usize::from(code(e.a.net))) % split,
            )
        });
        let (l, path) = [20000, 350000].into_iter().find_map(|cap| {
            order
                .iter()
                .find_map(|&l| self.path(e, l, e.a.width > width, cap).map(|p| (l, p)))
        })?;
        self.occupy(&path, l, e);
        let points = path
            .iter()
            .enumerate()
            .filter(|&(j, &p)| j == 0 || j + 1 == path.len() || path[j - 1] + path[j + 1] != 2 * p)
            .map(|(_, &p)| self.point(p))
            .collect();
        Some(
            Track::new(points, e.a.width, layers[l])
                .with_net(e.a.net)
                .with_provenance(Provenance::generated(Author::AutoRoute)),
        )
    }

    fn occupy(&mut self, path: &[usize], l: usize, e: Edge) {
        let r = e.a.width + e.a.gap + SLACK;
        let steps = usize::try_from(r.as_nm() / STEP + 1).unwrap();
        let id = code(e.a.net);
        for &i in path {
            let (x, y) = (i % self.w, i / self.w);
            for a in x.saturating_sub(steps)..=(x + steps).min(self.w - 1) {
                for b in y.saturating_sub(steps)..=(y + steps).min(self.h - 1) {
                    let d = x.abs_diff(a).pow(2) + y.abs_diff(b).pow(2);
                    if i64::try_from(d).unwrap() * STEP * STEP < r.as_nm().pow(2) {
                        mark(&mut self.lanes[l][a + b * self.w], id);
                    }
                }
            }
        }
    }
}

impl App {
    pub(crate) fn route_channels(&mut self) -> Result<Value> {
        if !self.board.tracks.is_empty()
            || !self.board.vias.is_empty()
            || self.board.stackup.copper_count() < 4
            || self
                .board
                .components
                .values()
                .any(|c| c.side != copperweft_model::Side::Top)
        {
            return Err(vec![
                "channels requires an unrouted top-side assembly with at least four layers".into(),
            ]);
        }
        let rules = self.rules.board_rules(&self.board);
        let area = self
            .board_box()
            .ok_or_else(|| vec!["missing outline".into()])?;
        if !self.board.keepouts.is_empty()
            || self.board.outline.as_slice() != [Contour::from_aabb(area)]
            || self.board.components.is_empty()
            || self
                .placement_report()
                .as_object()
                .unwrap()
                .values()
                .any(|v| v != &json!([]))
        {
            return Err(vec![
                "channels requires a rectangular board, complete placement and no keepouts".into(),
            ]);
        }
        let pads = self.pads_for_channels(true);
        let mut ports = Vec::new();
        let mut errors = Vec::new();
        let limits =
            area.inflated(-rules.fab.min_edge_clearance - self.rules.via_diameter / 2 - SLACK);
        for p in &pads {
            let Some(net) = p.net else { continue };
            let n = self.board.netlist.get(net).unwrap();
            let class = rules
                .net_classes
                .resolve(rules.net_classes.class_of(&n.name))
                .map_err(|e| vec![e.to_string()])?;
            let mut port = Port {
                net,
                at: p.at,
                via: p.at,
                width: rules.routing_width(&n.name, class.track_width),
                gap: class.clearance.max(rules.fab.min_clearance),
            };
            if let Some(via) = escape(&pads, *p, port, limits, &ports, &self.rules) {
                port.via = via;
                ports.push(port);
            } else {
                errors.push(format!(
                    "no escape for {} at ({}, {}) with the selected via process",
                    n.name, p.at.x, p.at.y
                ));
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        if ports.is_empty() || ports.iter().any(|p| matches!(code(p.net), 0 | u16::MAX)) {
            return Err(vec![
                "channels requires connected pads with net IDs in 1..65535".into(),
            ]);
        }
        let mut planes = BTreeMap::new();
        for z in self.board.zones.values() {
            if let (Some(net), Some(&layer)) = (z.net, z.layers.first()) {
                planes.insert(net, layer);
            }
        }
        let mut layers: Vec<_> = self.board.stackup.copper_layers().skip(1).collect();
        layers.sort_by_key(|l| {
            self.board
                .zones
                .values()
                .filter(|z| z.layers.contains(l))
                .map(|z| {
                    if z.net
                        .and_then(|n| self.board.netlist.get(n))
                        .is_some_and(|n| n.role == NetRole::Ground)
                    {
                        2
                    } else {
                        1
                    }
                })
                .max()
                .unwrap_or_default()
        });
        let mut grid = Grid::new(
            area.inflated(-rules.fab.min_edge_clearance - Nm::new(125_000)),
            layers.len(),
        )?;
        let width = self.rules.track_width;
        let widest = ports.iter().map(|p| p.width).max().unwrap_or(width);
        let clear = |p: &Port| {
            (self.rules.via_diameter / 2 + p.gap)
                .max(self.rules.via_drill / 2 + rules.fab.min_via_to_track)
                + SLACK
        };
        let machine = || Provenance::generated(Author::AutoRoute);
        for p in &ports {
            let r = clear(p);
            grid.disk(p.via, r + width / 2, r + widest / 2, code(p.net));
            self.board.add_via(
                Via::through(
                    p.via,
                    self.rules.via_diameter,
                    self.rules.via_drill,
                    &self.board.stackup,
                )
                .with_net(p.net)
                .with_provenance(machine()),
            );
            if p.at != p.via {
                self.board.add_track(
                    Track::segment(p.at, p.via, p.width, CopperLayer::TOP)
                        .with_net(p.net)
                        .with_provenance(machine()),
                );
            }
        }
        for p in pads.iter().filter(|p| p.hole.is_some()) {
            let r = p.radius + p.dx + p.dy + self.rules.clearance + SLACK;
            grid.disk(p.at, r + width / 2, r + widest / 2, u16::MAX);
        }
        let mut edges = tree(&ports, &planes);
        let mut finished = Vec::new();
        // Keep wide routes first so each occupied lane reserves at least the
        // width of later tracks. Promote blocked connections on each retry.
        for pass in 1..=12 {
            for l in &mut grid.lanes {
                l.fill(0)
            }
            edges.sort_by_key(|e| {
                (
                    Reverse(e.a.width),
                    Reverse(e.rank),
                    Reverse(e.a.via.distance_sq(e.b)),
                )
            });
            let mut failed = 0;
            finished.clear();
            let total = edges.len();
            for (i, e) in edges.iter_mut().enumerate() {
                self.route_reporter.step(Stage::Search(pass), i, total);
                if let Some(t) = grid.draw(*e, &layers, width, None) {
                    finished.push(t)
                } else {
                    e.rank += 1;
                    failed += 1;
                }
            }

            if failed == 0 {
                break;
            }
        }
        for t in finished {
            self.board.add_track(t);
        }
        let by_at: BTreeMap<_, _> = ports.iter().map(|p| (p.via, *p)).collect();
        // A successful path may split a plane. Recompute actual connectivity
        // after filling, then bridge nearby terminals on disconnected islands.
        for pass in 0..=4 {
            self.route_reporter.step(Stage::Check, pass, 4);
            self.refill_zones();
            if pass == 4 {
                break;
            }
            let items =
                copperweft_drc::items(&self.board, &self.board.netlist, &Default::default());
            let mut groups: BTreeMap<NetId, BTreeMap<usize, Vec<Port>>> = BTreeMap::new();
            for (i, root) in copperweft_drc::islands(&items) {
                if let copperweft_drc::ItemRef::Via(id) = items[i].reference {
                    let v = self
                        .board
                        .vias
                        .get(copperweft_model::Id::from_raw(id))
                        .unwrap();
                    let p = by_at[&v.at];
                    groups
                        .entry(p.net)
                        .or_default()
                        .entry(root)
                        .or_default()
                        .push(p);
                }
            }
            let mut added = 0;
            for (net, group) in groups {
                let mut sets: Vec<_> = group.into_values().collect();
                while sets.len() > 1 {
                    let mut tail = sets.pop().unwrap();
                    let mut choices = Vec::new();
                    for (j, set) in sets.iter().enumerate() {
                        for b in set {
                            for a in &tail {
                                choices.push((a.via.distance_sq(b.via), j, *a, b.via));
                            }
                        }
                    }
                    choices.sort_by_key(|t| t.0);
                    let Some((j, t)) = choices.into_iter().take(8).find_map(|(_, j, a, b)| {
                        grid.draw(
                            Edge { a, b, rank: 0 },
                            &layers,
                            width,
                            planes.get(&net).copied(),
                        )
                        .map(|t| (j, t))
                    }) else {
                        continue;
                    };
                    sets[j].append(&mut tail);
                    self.board.add_track(t);
                    added += 1;
                }
            }

            if added == 0 {
                break;
            }
        }
        let summary = self.board_check();
        if summary["unrouted"] != 0
            || summary["drc_errors"] != 0
            || summary["preview_blocked_by"] != json!([])
        {
            return Err(vec![format!(
                "routing discarded, {} open, {} DRC errors ({}), fab blockers {}",
                summary["unrouted"],
                summary["drc_errors"],
                summary["drc_errors_by_rule"],
                summary["preview_blocked_by"]
            )]);
        }
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanning_tree_breaks_ties_in_order_and_visits_each_pair_once() {
        let visits = std::cell::Cell::new(0);
        let edges = spanning_tree(&[0_i32, 2, -2, 3], |a, b| {
            visits.set(visits.get() + 1);
            a.abs_diff(b)
        });
        assert_eq!(edges, [(0, 2), (2, 3), (0, -2)]);
        assert_eq!(visits.get(), 6);
    }

    #[test]
    fn array_escape_depends_on_pitch_and_land_clearance() {
        let pad = Pad {
            at: Point::ORIGIN,
            center: Point::ORIGIN,
            dx: Nm::ZERO,
            dy: Nm::ZERO,
            radius: Nm::new(100_000),
            net: None,
            hole: None,
            mask: Some(Nm::ZERO),
            count: 16,
            pitch: Nm::new(500_000),
        };
        let gap = Nm::new(80_000);
        let between = Point::from_nm(250_000, 250_000);
        assert_eq!(pad.candidates(Nm::new(125_000), gap, false)[0], between);
        assert_ne!(pad.candidates(Nm::new(200_000), gap, false)[0], between);
    }
}
