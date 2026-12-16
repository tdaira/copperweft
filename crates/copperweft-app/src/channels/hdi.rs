//! Incremental routing of dense, one-sided HDI assemblies. Each layer has
//! separate clearance maps for traces, microvias and full-size drills.
use super::{
    App, Author, CopperLayer, NetId, Nm, Point, Provenance, Result, Track, Via, code, mark,
};
use copperweft_model::Net;
use copperweft_rules::{ItemContext, ItemKind, ResolvedNetClass, RuleSet, Severity};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
// A complete pass with HARD prices forbids inter-net overlap. Earlier
// passes can cross competing paths and accumulate a local history cost.
const HARD: u32 = 1_500_000;
const P: i64 = 50_000;
const WALL: u16 = u16::MAX;
// Dimensions in micrometres: radius, clearance, drill radius.
const TYPES: [(i64, i64, i64); 12] = [
    (50, 100, 0),
    (100, 100, 0),
    (50, 120, 0),
    (125, 200, 0),
    (250, 200, 0),
    (50, 200, 0),
    (150, 100, 50),
    (200, 100, 100),
    (150, 120, 50),
    (200, 120, 100),
    (150, 200, 50),
    (200, 200, 100),
];
fn um(x: i64) -> Nm {
    Nm::new(x * 1000)
}
#[derive(Clone, Copy)]
struct Job {
    a: usize,
    b: usize,
    id: u16,
    kind: usize,
    len: i64,
}
#[derive(Clone, Copy)]
struct Jump {
    to: usize,
    lo: usize,
    hi: usize,
    small: bool,
}
impl Jump {
    fn mask(self, kind: usize) -> usize {
        let base = match kind {
            0 | 1 => 6,
            2 => 8,
            _ => 10,
        };
        base + usize::from(!self.small)
    }
}
struct LayerRoutes {
    tracks: bool,
    jumps: Vec<Jump>,
}

// Geometry selects a clearance mask. Net and layer rules determine whether
// a track or drill may use that mask. Warning-only preferences remain soft.
fn layer_routes(
    rules: &RuleSet,
    net: &Net,
    class: &ResolvedNetClass,
    n: usize,
) -> Vec<LayerRoutes> {
    let count = layer(n).0;
    let item = |z: usize, kind| ItemContext {
        layer: Some(layer(z).to_string()),
        ..ItemContext::default()
            .with_net(&net.name)
            .with_role(net.role)
            .with_kind(kind)
    };
    let mut routes: Vec<_> = (0..n)
        .map(|z| {
            let tracks = match rules.disallowed(&item(z, ItemKind::Track), Some(layer(z)), count) {
                Some(rule) => rule.severity != Severity::Error,
                None => class.permits_layer(layer(z)),
            };
            LayerRoutes {
                tracks,
                jumps: Vec::new(),
            }
        })
        .collect();
    for a in 0..n {
        for b in a + 1..n {
            if !routes[a].tracks || !routes[b].tracks {
                continue;
            }
            let pair = [layer(a).0 + 1, layer(b).0 + 1];
            let (lo, hi) = if rules.fab.auto_via_spans.contains(&pair) {
                (a, b)
            } else {
                (0, n - 1)
            };
            let via = item(lo, ItemKind::Via);
            if rules
                .disallowed(&via, Some(layer(lo)), count)
                .is_some_and(|r| r.severity == Severity::Error)
            {
                continue;
            }
            // HDI has two fixed masks. Fall back to a regular drill when
            // the requested microvia cannot fit the smaller one.
            let small =
                rules.routing_microvia(net, [layer(lo), layer(hi)], count, (um(300), um(100)))
                    == Some((um(300), um(100)));
            if !small
                && rules
                    .bounds_for("via_diameter", &via, Some(layer(lo)), count)
                    .is_some_and(|b| !b.value.contains(um(400)))
            {
                continue;
            }
            routes[a].jumps.push(Jump {
                lo,
                hi,
                small,
                to: b,
            });
            routes[b].jumps.push(Jump {
                lo,
                hi,
                small,
                to: a,
            });
        }
    }
    routes
}
#[derive(Clone, Copy, Default)]
struct CellCost {
    history: u16,
    nearby: u16,
}
impl CellCost {
    fn for_net(self, id: u16) -> u32 {
        // Unlike negotiation history, proximity matters only to other nets.
        u32::from(self.history) + if free(self.nearby, id) { 0 } else { 10 }
    }
}
struct Map {
    w: usize,
    plane: usize,
    origin: Point,
    layers: usize,
    busy: Vec<[u16; 12]>,
    costs: Vec<CellCost>,
    sensitive: BTreeSet<u16>,
    price: u32,
    pattern: Vec<Vec<(isize, usize)>>,
    blocked: Vec<[u16; 12]>,
    holes: Vec<[bool; 2]>,
    dist: Vec<u32>,
    prev: Vec<u32>,
    goal: Vec<bool>,
    touched: Vec<usize>,
    routes: BTreeMap<u16, Vec<LayerRoutes>>,
}
fn free(v: u16, id: u16) -> bool {
    v == 0 || v == id
}
fn stencils(w: usize) -> Vec<Vec<(isize, usize)>> {
    TYPES
        .iter()
        .map(|&(r, g, h)| {
            let mut pattern = Vec::new();
            for y in -15i64..=15 {
                for x in -15i64..=15 {
                    let sq = (x * x + y * y) * 2500;
                    for (k, &(a, b, c)) in TYPES.iter().enumerate() {
                        let mut d = r + a + g.max(b) + 3;
                        if h > 0 && c > 0 {
                            d = d.max(h + c + 300)
                        }
                        if sq < d * d {
                            pattern.push((
                                isize::try_from(y * i64::try_from(w).unwrap() + x).unwrap(),
                                k,
                            ))
                        }
                    }
                }
            }
            pattern
        })
        .collect()
}
impl Map {
    fn new(w: usize, plane: usize, n: usize, origin: Point) -> Self {
        let size = n * plane;
        Self {
            w,
            plane,
            origin,
            layers: n,
            busy: vec![[0; 12]; size],
            costs: vec![CellCost::default(); size],
            sensitive: Default::default(),
            price: 0,
            pattern: stencils(w),
            blocked: vec![[0; 12]; size],
            holes: vec![[false; 2]; plane],
            dist: vec![u32::MAX; size],
            prev: vec![0; size],
            goal: vec![false; size],
            touched: vec![],
            routes: BTreeMap::new(),
        }
    }

    fn apply(&mut self, d: &Drawing, add: bool) {
        let delta = if add { 1 } else { u16::MAX };
        for &(i, t) in &d.cells {
            for &(offset, k) in &self.pattern[t] {
                let Some(cell) = self.busy.get_mut(i.wrapping_add_signed(offset)) else {
                    continue;
                };
                let value = &mut cell[k];
                *value = value.wrapping_add(delta);
            }
        }
    }
    fn conflicts(&mut self, d: &Drawing, penalize: bool) -> usize {
        let mut count = 0;
        for &(i, t) in &d.cells {
            if self.busy[i][t] > 0 {
                count += 1;
                if penalize {
                    self.costs[i].history =
                        self.costs[i]
                            .history
                            .saturating_add(if t < 6 { 24 } else { 80 });
                }
            }
        }
        count
    }

    fn xy(&self, p: Point) -> usize {
        let x = ((p.x - self.origin.x).as_nm() + P / 2) / P;
        let y = ((p.y - self.origin.y).as_nm() + P / 2) / P;
        usize::try_from(y).unwrap() * self.w + usize::try_from(x).unwrap()
    }
    fn at(&self, i: usize) -> Point {
        Point::new(
            self.origin.x + Nm::new(P * i64::try_from(i % self.w).unwrap()),
            self.origin.y + Nm::new(P * i64::try_from(i % self.plane / self.w).unwrap()),
        )
    }
    fn stamp(&mut self, i: usize, id: u16, kind: usize) {
        let (r, g, h) = TYPES[kind];
        self.shape(self.at(i), i / self.plane, id, (r, g, h), 0, 0);
    }
    // Record only newly blocked drill sizes so ripping up a branch never
    // clears holes permanently reserved by the board's pads.
    fn reserve_holes(
        &mut self,
        cell: usize,
        radius: i64,
        distance_sq: i64,
        mut record: impl FnMut(usize),
    ) {
        for (k, blocked) in self.holes[cell].iter_mut().enumerate() {
            let other_radius = TYPES[6 + k].2;
            if !*blocked && distance_sq < (radius + 300 + other_radius).pow(2) {
                *blocked = true;
                record(k);
            }
        }
    }
    fn shape(&mut self, p: Point, l: usize, id: u16, (r, g, h): (i64, i64, i64), dx: i64, dy: i64) {
        let i = self.xy(p);
        let base = self.at(i);
        let ox = (base.x - p.x).as_nm() / 1000;
        let oy = (base.y - p.y).as_nm() / 1000;
        let range = |d: i64| (d + r + 500) / 50 + 2;
        for y in -range(dy)..=range(dy) {
            let b = ((oy + 50 * y).abs() - dy).max(0);
            for x in -range(dx)..=range(dx) {
                let a = ((ox + 50 * x).abs() - dx).max(0);
                let sq = a * a + b * b;
                if sq > (r + 460).pow(2) {
                    continue;
                }
                let j = i.wrapping_add_signed(
                    isize::try_from(y * i64::try_from(self.w).unwrap() + x).unwrap(),
                );
                if j >= self.plane {
                    continue;
                }
                if h > 0 {
                    self.reserve_holes(j, h, sq, |_| {});
                }
                // Discourage new runs alongside noise-sensitive or switching copper.
                if sq < (r + 450).pow(2) && self.sensitive.contains(&id) {
                    mark(&mut self.costs[l * self.plane + j].nearby, id);
                }
                let cell = &mut self.blocked[l * self.plane + j];
                for (k, &(radius, gap, _)) in TYPES.iter().enumerate() {
                    let d = r + radius + g.max(gap) + if dx > 0 || dy > 0 { 3 } else { 0 };
                    if sq < (d + 3) * (d + 3) {
                        mark(&mut cell[k], id);
                    }
                }
            }
        }
    }
    /// Keep existing copper fixed across negotiation passes. Each electrically
    /// connected island becomes one terminal with multiple possible tap points.
    fn seed(
        &mut self,
        board: &copperweft_model::Board,
        area: super::Aabb,
        pads: &[super::Pad],
        kinds: &BTreeMap<u16, usize>,
        roots: &mut [usize],
        members: &mut [Vec<usize>],
    ) -> Result<BTreeSet<usize>> {
        let mut wired = BTreeSet::new();
        let (w, plane, n) = (self.w, self.plane, self.layers);
        let inside = |p| {
            area.contains(p) && self.xy(p) < plane && self.xy(p) % w >= 2 && self.xy(p) % w + 2 < w
        };
        let valid = board
            .tracks
            .values()
            .all(|t| t.points.iter().copied().all(inside))
            && board.vias.values().all(|v| inside(v.at));
        if !valid {
            return Err(vec!["Existing tracks or vias lie outside the current board outline or too close to the HDI grid edge. Check the proposed dimensions.".into()]);
        }
        let items = copperweft_drc::items(board, &board.netlist, &Default::default());
        let islands = copperweft_drc::islands(&items);
        let mut anchor = BTreeMap::new();
        for (i, p) in pads.iter().enumerate() {
            // DRC enumerates pads in component and footprint order, before tracks and vias.
            if !matches!(
                items.get(i).map(|item| &item.reference),
                Some(copperweft_drc::ItemRef::Pad { .. })
            ) {
                return Err(vec!["Cannot match HDI pads to DRC items".into()]);
            }
            if p.net.is_some() && islands.contains_key(&i) {
                let root = *anchor.entry(islands[&i]).or_insert(i);
                roots[i] = root;
            }
        }
        for (i, item) in items.iter().enumerate().skip(pads.len()) {
            let Some(&root) = islands.get(&i).and_then(|isle| anchor.get(isle)) else {
                return Err(vec![format!(
                    "Cannot retain copper without a connected pad: {}",
                    item.reference
                )]);
            };
            wired.insert(root);
            let id = code(pads[root].net.unwrap());
            let gap = TYPES[kinds[&id]].1;
            match item.reference {
                copperweft_drc::ItemRef::Track(t) => {
                    let tr = board.tracks.get(copperweft_model::Id::from_raw(t)).unwrap();
                    let z = usize::from(tr.layer.0);
                    if z >= n || tr.points.len() < 2 {
                        return Err(vec!["Invalid HDI track span or location".into()]);
                    }
                    // Sample more finely than the 50 µm grid and expose tap points.
                    for ends in tr.points.windows(2) {
                        let a = ends[0];
                        let b = ends[1];
                        let dx = (b.x - a.x).as_nm();
                        let dy = (b.y - a.y).as_nm();
                        let steps = 1 + dx.abs().max(dy.abs()) / 30_000;
                        for j in 0..=steps {
                            let p = Point::new(
                                a.x + Nm::new(dx * j / steps),
                                a.y + Nm::new(dy * j / steps),
                            );
                            self.shape(p, z, id, (tr.width.as_nm() / 2000, gap, 0), 0, 0);
                            let c = self.xy(p) + z * plane;
                            if members[root].last() != Some(&c) {
                                members[root].push(c);
                            }
                        }
                    }
                }
                copperweft_drc::ItemRef::Via(v) => {
                    let v = board.vias.get(copperweft_model::Id::from_raw(v)).unwrap();
                    if usize::from(v.from.0.max(v.to.0)) >= n {
                        return Err(vec!["Invalid HDI via layer span".into()]);
                    }
                    for layer in v.layers() {
                        let z = usize::from(layer.0);
                        self.shape(
                            v.at,
                            z,
                            id,
                            (v.diameter.as_nm() / 2000, gap, v.drill.as_nm() / 2000),
                            0,
                            0,
                        );
                        members[root].push(self.xy(v.at) + z * plane);
                    }
                }
                _ => {}
            }
        }
        Ok(wired)
    }

    fn search(
        &mut self,
        src: &[usize],
        dst: &[usize],
        job: Job,
        target: usize,
    ) -> Option<Vec<usize>> {
        let Job { id, kind: k, .. } = job;
        for i in self.touched.drain(..) {
            self.dist[i] = u32::MAX;
        }
        for &i in dst {
            self.goal[i] = true
        }
        let mut q = BinaryHeap::new();
        let w = self.w;
        let n = self.plane;
        let heuristic = |i: usize| {
            let a = (i % w).abs_diff(target % w);
            let b = (i % n / w).abs_diff(target % n / w);
            u32::try_from(20 * a.max(b) + 9 * a.min(b)).unwrap()
        };
        let routes = &self.routes[&id];
        for &i in src {
            if routes[i / n].tracks
                && free(self.blocked[i][k], id)
                && (self.busy[i][k] == 0 || self.price < HARD)
            {
                self.dist[i] = 0;
                self.prev[i] = u32::try_from(i).unwrap();
                self.touched.push(i);
                q.push(Reverse((heuristic(i), 0u32, i)));
            }
        }
        let mut result = None;
        let steps = [1, w, w + 1, w - 1];
        while let Some(Reverse((_, cost, i))) = q.pop() {
            if self.dist[i] != cost {
                continue;
            }
            if self.goal[i] {
                let mut path = vec![i];
                let mut cur = i;
                while self.prev[cur] as usize != cur {
                    cur = self.prev[cur] as usize;
                    path.push(cur)
                }
                result = Some(path);
                break;
            }
            if self.touched.len() > if self.price >= HARD { 1000000 } else { 200000 } {
                break;
            }
            let l = i / n;
            let pos = i % n;
            let prev = self.prev[i] as usize;
            let recent = if prev != i {
                let mut c = i;
                let mut last = None;
                for _ in 0..11 {
                    let parent = self.prev[c] as usize;
                    if c == parent {
                        break;
                    }
                    if parent / n != l {
                        last = Some(c);
                        break;
                    }
                    c = parent;
                }
                last
            } else {
                None
            };
            let mut relax = |b: usize, d: u32| {
                let nc = cost
                    + d
                    + self.costs[b].for_net(id)
                    + if self.busy[b][k] != 0 { self.price } else { 0 };
                if nc < self.dist[b] && nc < HARD {
                    if self.dist[b] == u32::MAX {
                        self.touched.push(b)
                    }
                    self.dist[b] = nc;
                    self.prev[b] = u32::try_from(i).unwrap();
                    q.push(Reverse((nc + heuristic(b), nc, b)));
                }
            };
            for (ax, &step) in steps.iter().enumerate() {
                for b in [i - step, i + step] {
                    if free(self.blocked[b][k], id) {
                        let bend = if prev == i || prev + b == 2 * i {
                            0
                        } else {
                            14
                        };
                        let base = 10;
                        relax(b, if ax < 2 { base } else { base * 14 / 10 } + bend);
                    }
                }
            }
            if recent.is_some_and(|c| {
                (c % w).abs_diff(i % w).pow(2) + (c / w).abs_diff(i / w).pow(2) < 100
            }) || (prev != i && prev / n != l)
            {
                continue;
            }
            for &j in &routes[l].jumps {
                let t = j.to;
                let b = t * n + pos;
                let price = if j.small {
                    85
                } else if j.lo == 0 && j.hi + 1 == self.layers {
                    145
                } else {
                    110
                };
                let size = usize::from(!j.small);
                let typ = j.mask(k);
                // Both trace ends must fit even when the via is narrower.
                if free(self.blocked[i][k], id)
                    && free(self.blocked[b][k], id)
                    && !self.holes[pos][size]
                    && (j.lo..=j.hi).all(|z| free(self.blocked[z * n + pos][typ], id))
                {
                    let tax = (j.lo..=j.hi)
                        .map(|z| {
                            let c = z * n + pos;
                            self.costs[c].for_net(id)
                                + if self.busy[c][typ] > 0 {
                                    self.price * 3
                                } else {
                                    0
                                }
                        })
                        .sum::<u32>();
                    relax(b, price + tax);
                }
            }
        }
        for &i in dst {
            self.goal[i] = false
        }
        result
    }
    fn connect(
        &mut self,
        src: &[usize],
        dst: &[usize],
        job: Job,
        from: usize,
        to: usize,
    ) -> Option<Vec<usize>> {
        let path = self
            .search(src, dst, job, to)
            .or_else(|| self.search(dst, src, job, from));
        if path.is_some() || self.price >= HARD {
            return path;
        }
        // Keep a difficult path in the negotiation so its neighbors can move.
        let price = std::mem::replace(&mut self.price, 6);
        let retry = self.search(src, dst, job, to);
        self.price = price;
        retry
    }

    fn draw(&mut self, path: &[usize], id: u16, kind: usize, out: &mut Drawing) {
        let net = NetId::from_raw(u64::from(id));
        let mut pts = Vec::new();
        let mut dir = None;
        for (t, &i) in path.iter().enumerate() {
            let z = i / self.plane;
            let next = path.get(t + 1).copied();
            let jump = next.is_some_and(|b| b / self.plane != z);
            let step = next.map(|b| i.abs_diff(b));
            if step != dir || jump || t == 0 {
                pts.push(self.at(i));
            }
            dir = step;
            out.cells.push((i, kind));
            if jump || next.is_none() {
                if pts.len() >= 2 {
                    out.tracks.push(
                        Track::new(std::mem::take(&mut pts), um(TYPES[kind].0 * 2), layer(z))
                            .with_net(net)
                            .with_provenance(Provenance::generated(Author::AutoRoute)),
                    );
                }
                pts.clear();
                dir = None;
            }
            if let Some(b) = next.filter(|_| jump) {
                let other = b / self.plane;
                let j = self.routes[&id][z]
                    .jumps
                    .iter()
                    .find(|j| j.to == other)
                    .copied()
                    .unwrap();
                let typ = j.mask(kind);
                let (r, _, h) = TYPES[typ];
                let mut via = Via::new(self.at(i), um(r * 2), um(h * 2), layer(j.lo), layer(j.hi));
                via.net = Some(net);
                via.provenance = Provenance::generated(Author::AutoRoute);
                out.vias.push(via);
                for y in -10isize..=10 {
                    for x in -10isize..=10 {
                        let j = (i % self.plane)
                            .wrapping_add_signed(x + y * isize::try_from(self.w).unwrap());
                        let sq = i64::try_from((x * x + y * y) * 2500).unwrap();
                        self.reserve_holes(j, h, sq, |k| out.drills.push((j, k)));
                    }
                }
                for l in j.lo..=j.hi {
                    let v = l * self.plane + i % self.plane;
                    out.cells.push((v, typ));
                }
            }
        }
    }
}
fn layer(l: usize) -> CopperLayer {
    CopperLayer(u8::try_from(l).unwrap())
}
#[derive(Default)]
struct Drawing {
    cells: Vec<(usize, usize)>,
    misses: usize,
    drills: Vec<(usize, usize)>,
    tracks: Vec<Track>,
    vias: Vec<Via>,
}

impl App {
    pub(crate) fn route_hdi(&mut self, passes: usize, repair: bool) -> Result<Value> {
        let n = usize::from(self.board.stackup.copper_count());
        let rules = self.rules.board_rules(&self.board);
        let fab = &rules.fab;
        let seeded = !self.board.vias.is_empty() || !self.board.tracks.is_empty();
        if !self.board.keepouts.is_empty()
            || !self.board.zones.is_empty()
            || (seeded && !repair)
            || self.board.outline.len() != 1
            || !matches!(n, 4 | 6)
            || !fab.filled_capped_vias
            || self
                .board
                .components
                .values()
                .any(|c| c.side != copperweft_model::Side::Top)
        {
            return Err(vec!["HDI requires a top-side, 4 or 6 layer assembly with filled vias and no zones or keepouts. Use hdi repair to retain existing copper".into()]);
        }
        let area = self
            .board_box()
            .ok_or_else(|| vec!["Missing board outline".to_owned()])?;
        let w = usize::try_from(area.width().as_nm() / P + 1).unwrap();
        let h = usize::try_from(area.height().as_nm() / P + 1).unwrap();
        if w.saturating_mul(h) > 5_000_000 || w < 50 || h < 50 {
            return Err(vec!["HDI grid size out of range".into()]);
        }
        let plane = w * h;
        let mut m = Map::new(w, plane, n, area.min());
        let pads = self.pads_for_channels(!seeded);
        let mut by_net: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
        let mut kinds = BTreeMap::new();
        for (i, p) in pads.iter().enumerate() {
            if !area.contains(p.at)
                || m.xy(p.at) >= plane
                || m.xy(p.at) % w < 2
                || m.xy(p.at) % w + 2 >= w
            {
                return Err(vec!["Place all parts first".into()]);
            }
            if let Some(id) = p.net {
                let net = self.board.netlist.get(id).unwrap();
                let class = rules
                    .net_classes
                    .resolve(rules.net_classes.class_of(&net.name))
                    .map_err(|e| vec![e.to_string()])?;
                let width = rules.routing_width(&net.name, class.track_width);
                let kind = TYPES[..5]
                    .iter()
                    .position(|&(r, g, _)| um(r * 2) == width && um(g) == class.clearance)
                    .ok_or_else(|| {
                        vec![format!(
                            "unsupported HDI class for {} {} {}",
                            net.name, width, class.clearance
                        )]
                    })?;
                if matches!(code(id), 0 | WALL) {
                    return Err(vec!["HDI net id out of range".into()]);
                }
                m.routes
                    .entry(code(id))
                    .or_insert_with(|| layer_routes(&rules, net, &class, n));
                if matches!(
                    net.role,
                    copperweft_model::NetRole::Clock
                        | copperweft_model::NetRole::AnalogReference
                        | copperweft_model::NetRole::PowerSwitchNode
                ) {
                    m.sensitive.insert(code(id));
                }
                kinds.insert(code(id), kind);
                by_net.entry(code(id)).or_default().push(i);
            }
        }
        // Prim edges give a deterministic connection order. Each search may
        // terminate anywhere on the growing tree, including via barrels.
        let mut jobs = Vec::new();
        for (&id, list) in &by_net {
            for (a, b) in super::spanning_tree(list, |a, b| (pads[a].at.distance_sq(pads[b].at), a))
            {
                jobs.push(Job {
                    a,
                    b,
                    id,
                    kind: kinds[&id],
                    len: pads[a].at.distance(pads[b].at).as_nm(),
                });
            }
        }

        let outline = &self.board.outline[0];
        let mut inside = vec![false; plane];
        for y in 0..h {
            let mut xs = vec![];
            let v = m.at(y * w).y.as_nm();
            let points = outline.points();
            for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
                if (a.y.as_nm() > v) != (b.y.as_nm() > v) {
                    let x = i128::from(a.x.as_nm() - area.min().x.as_nm())
                        + i128::from((b.x - a.x).as_nm()) * i128::from(v - a.y.as_nm())
                            / i128::from((b.y - a.y).as_nm());
                    xs.push(usize::try_from(x / i128::from(P)).unwrap());
                }
            }
            xs.sort();
            for pair in xs.as_chunks::<2>().0 {
                inside[y * w + pair[0]..y * w + pair[1]].fill(true);
            }
        }
        let mut rim = vec![];
        for i in 0..plane {
            if !inside[i]
                || i < w
                || i + w >= plane
                || !inside[i - 1]
                || !inside[i + 1]
                || !inside[i - w]
                || !inside[i + w]
            {
                rim.push(i);
            }
        }
        let mut out = Drawing::default();
        for &i in &rim {
            for dy in -12isize..=12 {
                for dx in -12isize..=12 {
                    if (dx * dx + dy * dy) > 144 {
                        continue;
                    }
                    let v = i.wrapping_add_signed(dy * isize::try_from(w).unwrap() + dx);
                    if v < plane {
                        m.blocked[v] = [WALL; 12]
                    }
                }
            }
        }
        for z in 1..n {
            m.blocked.copy_within(0..plane, z * plane);
        }
        for p in &pads {
            let owner = p.net.map_or(WALL, code);
            let gap = TYPES[*kinds.get(&owner).unwrap_or(&0)].1;
            for z in 0..if p.hole.is_some() { n } else { 1 } {
                m.shape(
                    p.at,
                    z,
                    owner,
                    (
                        p.radius.as_nm() / 1000,
                        gap,
                        p.hole.unwrap_or(Nm::ZERO).as_nm() / 2000,
                    ),
                    p.dx.as_nm() / 1000,
                    p.dy.as_nm() / 1000,
                );
            }
        }
        let mut roots: Vec<_> = (0..pads.len()).collect();
        let mut members = Vec::new();
        for p in &pads {
            let i = m.xy(p.at);
            let mut group = vec![i];
            let d = i64::min(20, (p.dx.max(p.dy) + p.radius).as_nm() / P);
            for x in -d..=d {
                for y in -d..=d {
                    if (x != 0 || y != 0) && (d < 6 || x % 3 == 0 && y % 3 == 0) {
                        let b = i.wrapping_add_signed(
                            isize::try_from(x + y * i64::try_from(w).unwrap()).unwrap(),
                        );
                        if b < plane && p.gap(m.at(b)) <= -um(20) {
                            group.push(b);
                        }
                    }
                }
            }
            members.push(group);
        }
        // Reserve all retained tracks and holes before trying a neck. A route
        // elsewhere on the board must not suppress an isolated pad's escape.
        let wired = if seeded {
            m.seed(&self.board, area, &pads, &kinds, &mut roots, &mut members)?
        } else {
            BTreeSet::new()
        };
        for (index, p) in pads.iter().enumerate() {
            let root = roots[index];
            if !wired.contains(&root)
                && let Some(net) = p.net
            {
                let group = &mut members[index];
                let i = m.xy(p.at);
                let id = code(net);
                let k = kinds[&id];
                if m.routes[&id][0].tracks
                    && (k == 4 || k == 1 && !group.iter().any(|&v| free(m.blocked[v][k], id)))
                    && p.dx.min(p.dy) <= um(150)
                    && p.radius == Nm::ZERO
                {
                    // Escape a fine-pitch power pad with a short neck, then
                    // resume the net width. The switch exits outward.
                    let narrow = if k == 4 { 5 } else { 0 };
                    let (x, y) = if p.dx > p.dy {
                        (if p.at.x > p.center.x { 1 } else { -1 }, 0)
                    } else {
                        (0, if p.at.y > p.center.y { 1 } else { -1 })
                    };
                    let step = (x + y * isize::try_from(w).unwrap()) * if k == 1 { -1 } else { 1 };
                    let mut path = vec![i];
                    for d in 1..=28 {
                        let next = i.wrapping_add_signed(d * step);
                        if next >= plane || !free(m.blocked[next][narrow], id) {
                            break;
                        }
                        path.push(next);
                        if free(m.blocked[next][k], id) && (k != 1 || d >= 14) {
                            for &c in &path {
                                m.stamp(c, id, narrow);
                            }
                            m.draw(&path, id, narrow, &mut out);
                            *group = vec![next];
                            break;
                        }
                    }
                }
            }
            if index != root {
                let cells = std::mem::take(&mut members[index]);
                members[root].extend(cells);
            }
        }
        let base_roots = roots.clone();
        let starts = members;
        let mut sets: BTreeMap<u16, Vec<Job>> = BTreeMap::new();
        jobs.sort_by_key(|e| e.len);
        for job in jobs {
            sets.entry(job.id).or_default().push(job);
        }
        let mut order = sets.keys().copied().collect::<Vec<_>>();
        order.sort_by_key(|id| (Reverse(kinds[id] >= 3), sets[id][0].len, *id));
        let mut drawings: BTreeMap<u16, Drawing> = BTreeMap::new();
        for pass in 0..passes {
            let mut conflicts = 0;
            let mut changed = 0;
            m.price = if pass + 1 == passes {
                HARD
            } else {
                40 + u32::try_from(pass).unwrap().min(10) * 9
            };
            for &id in &order {
                if let Some(last) = drawings.get(&id) {
                    m.apply(last, false);
                    let count = m.conflicts(last, true);
                    if count == 0 && last.misses == 0 {
                        m.apply(last, true);
                        continue;
                    }
                }
                changed += 1;
                let mut out = Drawing::default();
                let mut members = vec![Vec::new(); pads.len()];
                for &i in &by_net[&id] {
                    roots[i] = base_roots[i];
                    members[i].clone_from(&starts[i]);
                }
                for job in &sets[&id] {
                    let mut a = roots[job.a];
                    let mut b = roots[job.b];
                    if a == b {
                        continue;
                    }
                    let mut from = m.xy(pads[job.a].at);
                    let mut to = m.xy(pads[job.b].at);
                    if members[a].len() > members[b].len() {
                        std::mem::swap(&mut a, &mut b);
                        std::mem::swap(&mut from, &mut to);
                    }
                    if let Some(path) = m.connect(&members[a], &members[b], *job, from, to) {
                        let first = out.cells.len();
                        m.draw(&path, id, job.kind, &mut out);
                        let take = std::mem::take(&mut members[a]);
                        members[b].extend(take);
                        members[b].extend(out.cells[first..].iter().map(|&(cell, _)| cell));
                        for &pad in &by_net[&id] {
                            if roots[pad] == a {
                                roots[pad] = b;
                            }
                        }
                    } else {
                        out.misses += 1;
                        if std::env::var_os("CW_ROUTE_WHY").is_some() {
                            eprintln!(
                                "visited={} miss {} {} {:?} {:?}",
                                m.touched.len(),
                                self.board
                                    .netlist
                                    .get(NetId::from_raw(job.id.into()))
                                    .unwrap()
                                    .name,
                                job.kind,
                                pads[job.a].at,
                                pads[job.b].at
                            );
                        }
                    }
                }
                for (j, k) in out.drills.drain(..) {
                    m.holes[j][k] = false;
                }
                conflicts += m.conflicts(&out, true);
                m.apply(&out, true);
                drawings.insert(id, out);
            }
            let missed: usize = drawings.values().map(|d| d.misses).sum();
            eprintln!(
                "HDI pass {}: {} missed, {} contests, {} nets redrawn",
                pass + 1,
                missed,
                conflicts,
                changed
            );
            if conflicts == 0 && missed == 0 {
                break;
            }
            order.reverse();
        }
        for (id, d) in drawings {
            m.apply(&d, false);
            if m.conflicts(&d, false) > 0 {
                return Err(vec![format!("Residual HDI conflict on net {id}")]);
            }
            m.apply(&d, true);
            out.tracks.extend(d.tracks);
            out.vias.extend(d.vias);
        }
        for t in out.tracks {
            self.board.add_track(t);
        }
        for v in out.vias {
            self.board.add_via(v);
        }
        Ok(self.board_check_listing(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_clearance_cost_skips_its_owner_and_preserves_history() {
        let mut m = Map::new(32, 32 * 32, 4, Point::ORIGIN);
        let i = 16 * 32 + 16;
        m.costs[i].history = 24;
        m.sensitive.extend([1, 2]);
        m.stamp(i, 1, 0);
        m.stamp(i, 1, 0);
        assert_eq!(m.costs[i].for_net(1), 24);
        assert_eq!(m.costs[i].for_net(2), 34);
        m.stamp(i, 2, 0);
        assert_eq!(m.costs[i].for_net(1), 34);
    }

    // Force a single transition. Both pads accept a via, but a wide
    // track can independently be blocked at either end.
    fn jump_fixture(allowed: Option<Vec<CopperLayer>>) -> (Map, Job, usize, usize) {
        let mut rules = RuleSet::new();
        rules.fab.auto_via_spans = vec![[1, 2]];
        rules.fab.microvia_drill = Some(um(100));
        rules.fab.min_annular_ring = um(100);
        let mut class = rules
            .net_classes
            .resolve(copperweft_rules::DEFAULT_CLASS)
            .unwrap();
        class.allowed_layers = allowed;
        let mut m = Map::new(32, 32 * 32, 4, Point::ORIGIN);
        m.routes
            .insert(1, layer_routes(&rules, &Net::new("N"), &class, 4));
        m.blocked.fill([WALL; 12]);
        let a = 16 * 32 + 16;
        let b = a + m.plane;
        m.blocked[a] = [0; 12];
        m.blocked[b] = [0; 12];
        m.price = HARD;
        (
            m,
            Job {
                a: 0,
                b: 1,
                id: 1,
                kind: 4,
                len: 0,
            },
            a,
            b,
        )
    }

    #[test]
    fn wide_trace_must_fit_both_ends_of_a_jump() {
        let (mut m, job, a, b) = jump_fixture(None);
        assert!(m.search(&[a], &[b], job, b).is_some());
        for blocked in [b, a] {
            m.blocked[blocked][job.kind] = 2;
            assert!(m.search(&[a], &[b], job, b).is_none());
            m.blocked[blocked][job.kind] = 0;
        }
    }

    #[test]
    fn quarter_mm_trace_can_change_layer_unless_restricted() {
        let (mut m, mut job, a, b) = jump_fixture(None);
        job.kind = 3;
        assert!(m.search(&[a], &[b], job, b).is_some());
        let (mut m, _, a, b) = jump_fixture(Some(vec![CopperLayer::TOP]));
        assert!(m.search(&[a], &[b], job, b).is_none());
    }

    #[test]
    fn clearance_masks_are_symmetric_and_enforce_drill_spacing() {
        let masks = stencils(100);
        for (t, mask) in masks.iter().enumerate() {
            for &(delta, k) in mask {
                assert!(masks[k].contains(&(-delta, t)));
            }
        }
        // The 3 µm copper margin also blocks exact 0.40 and 0.45 mm pitches.
        assert!(masks[6].contains(&(7, 6)));
        assert!(masks[6].contains(&(8, 6)));
        assert!(!masks[6].contains(&(9, 6)));
        assert!(masks[6].contains(&(8, 7)));
        assert!(masks[6].contains(&(9, 7)));
        assert!(!masks[6].contains(&(10, 7)));
    }
}
