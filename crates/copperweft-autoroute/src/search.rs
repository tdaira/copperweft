//! A\* search on the grid.
//!
//! # The state includes the direction of travel
//!
//! Bends are to carry a cost, so the state is not the cell alone but **cell × direction of entry**.
//! Keyed on the cell alone, whether the path "came straight" or "came round a bend" is lost,
//! and the bend-cost calculation breaks optimality. There are 9 directions: the 8 neighbours
//! plus "just after a via / at the start".
//!
//! # The shape of the cost
//!
//! PathFinder's (McMurchie & Ebeling, 1995)
//! `cost(n) = (b(n) + h(n)) * p(n)` is used as it is.
//!
//! - `b(n)` … the cost of the move itself (straight, diagonal, via, bend, preferred direction)
//! - `h(n)` … the memory of congestion in past iterations. **It grows with every round**
//! - `p(n)` … how many nets are contending for this cell right now
//!
//! Congested places are made "expensive" so that each net avoids them of its own accord.
//! Unlike routing in order and deciding first come, first served,
//! **the result does not depend on the order in which the nets are processed**.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use copperweft_units::Nm;

use crate::grid::{RouteGrid, STEPS, favoured};

/// The area that may be searched (closed intervals of columns and rows).
///
/// # Why the area is cut down
///
/// A path joining two terminals almost never detours to the far side of the board.
/// Even so, A\* spreads outwards every time it hits a dead end.
/// **Looking only around the terminals** cuts the cells searched by orders of magnitude.
/// When nothing is found the limit is removed and the net is routed again, so no solution is missed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Window {
    pub min_col: usize,
    pub min_row: usize,
    pub max_col: usize,
    pub max_row: usize,
}

impl Window {
    /// The whole board.
    pub(crate) const UNBOUNDED: Self = Self {
        min_col: 0,
        min_row: 0,
        max_col: usize::MAX,
        max_row: usize::MAX,
    };

    pub(crate) const fn holds(&self, col: usize, row: usize) -> bool {
        col >= self.min_col && col <= self.max_col && row >= self.min_row && row <= self.max_row
    }

    /// The area enclosing the terminals, widened by the given amount.
    pub(crate) fn around(cells: impl IntoIterator<Item = (usize, usize)>, margin: usize) -> Self {
        let mut window = Self {
            min_col: usize::MAX,
            min_row: usize::MAX,
            max_col: 0,
            max_row: 0,
        };
        for (col, row) in cells {
            window.min_col = window.min_col.min(col);
            window.min_row = window.min_row.min(row);
            window.max_col = window.max_col.max(col);
            window.max_row = window.max_row.max(row);
        }
        Self {
            min_col: window.min_col.saturating_sub(margin),
            min_row: window.min_row.saturating_sub(margin),
            max_col: window.max_col.saturating_add(margin),
            max_row: window.max_row.saturating_add(margin),
        }
    }
}

/// The number of directions of entry: the 8 neighbours plus "no direction".
pub(crate) const DIRS: usize = 9;
/// The start, or just after passing through a via. The next step carries no bend cost.
pub(crate) const NO_DIR: usize = 8;

/// The cost weights. All integers (bringing in floating point would make the results irreproducible).
///
/// They correspond to the settings of existing CAD programs (DESIGN.md, "Routing").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteCost {
    /// One cell straight. Every other cost is thought of as a ratio to this.
    pub straight: u32,
    /// One cell diagonally. √2 times is geometrically correct.
    pub diagonal: u32,
    /// The extra per cell for going against the preferred direction.
    pub against_preferred: u32,
    /// The extra for every 45° of bend. 90° costs twice as much.
    pub bend: u32,
    /// One via. **It affects both the manufacturing cost of the board and the signal quality**,
    /// so by default it is set high, at 20 cells straight.
    pub via: u32,
    /// The initial multiplier of the penalty on congested cells. It is increased on every iteration.
    pub congestion: u32,
    /// The weight of the history added on every iteration.
    pub history: u32,
    /// The multiplier applied to the heuristic (per mille). 1000 guarantees the shortest path; larger is faster.
    ///
    /// The move cost has bends, preferred direction and congestion on top, so the plain
    /// octile distance is **far below the real cost**. To that extent A\* approaches
    /// Dijkstra and sweeps the whole board. The multiplier pulls the search towards the
    /// destination. The deviation from the shortest path is at most this multiplier.
    pub heuristic_weight: u32,
}

impl Default for RouteCost {
    fn default() -> Self {
        Self {
            straight: 1_000,
            // √2 ≈ 1.41421356
            diagonal: 1_414,
            against_preferred: 800,
            bend: 300,
            via: 20_000,
            congestion: 2,
            history: 1_000,
            // 1.6 times. The search expands far fewer cells, and the path lengths hardly
            // change.
            heuristic_weight: 1_600,
        }
    }
}

impl RouteCost {
    /// The defaults adjusted to the grid pitch.
    ///
    /// # Why it changes with the pitch
    ///
    /// All the costs are expressed **per cell**. The via alone is a physical part, so it is
    /// decided by "how many mm of detour is preferable to adding one via".
    /// When the pitch changes, the same number means a different distance.
    ///
    /// On a pitch of 0.18mm the default of 20000 is the equivalent of 3.6mm of detour:
    /// too reluctant to use vias, so contested cells stay contested. The cost is set to
    /// the equivalent of 1.5mm whatever the pitch.
    pub fn for_pitch(pitch: Nm) -> Self {
        // The detour tolerated to avoid a via. In practice it is about this much.
        let detour = Nm::new(1_500_000);
        let steps = detour.as_nm() / pitch.as_nm().max(1);
        let base = Self::default();
        Self {
            via: u32::try_from(i64::from(base.straight) * steps).unwrap_or(base.via),
            ..base
        }
    }

    /// The cost of the move itself.
    fn step(&self, grid: &RouteGrid, layer: usize, step: usize) -> u32 {
        let (dx, dy) = STEPS[step];
        let mut cost = if dx != 0 && dy != 0 {
            self.diagonal
        } else {
            self.straight
        };
        if !favoured(grid.preferred(layer), step) {
            cost += self.against_preferred;
        }
        cost
    }

    /// The bend cost, in units of 45°.
    fn turn(&self, from: usize, to: usize) -> u32 {
        if from == NO_DIR || to == NO_DIR {
            return 0;
        }
        let raw = from.abs_diff(to);
        let eighths = raw.min(8 - raw);
        self.bend * u32::try_from(eighths).unwrap_or(0)
    }
}

/// How crowded each cell is.
///
/// # The via land area carries a running total
///
/// A via takes its surroundings, by the size of its land, so unless that congestion goes
/// into the cost, two nets put their vias in the same place and do not negotiate.
/// But **sweeping the land area (5×5×layers ≈ 100 cells) every time a node is expanded
/// is by itself heavier than the search**.
///
/// So a total is kept per `(column, row)` and updated by the difference only when the
/// congestion changes. An update costs the length of the path × the size of the land area,
/// and the search side makes just one lookup.
#[derive(Debug, Clone)]
pub(crate) struct Congestion {
    /// The number of nets using this cell now. The capacity is 1.
    pub occupancy: Vec<u16>,
    /// The memory of past overflows.
    pub history: Vec<u32>,
    /// The total congestion of the cells inside the land area. The index is `(row × columns + column)`.
    land_occupancy: Vec<u32>,
    /// The total history of the cells inside the land area.
    land_history: Vec<u32>,
    cols: usize,
    rows: usize,
    plane: usize,
    /// The cells of a via's land area (offsets). [`RouteGrid::via_footprint`].
    land: Vec<(isize, isize)>,
}

impl Congestion {
    pub(crate) fn new(grid: &RouteGrid, land: Vec<(isize, isize)>) -> Self {
        let nodes = grid.node_count();
        Self {
            occupancy: vec![0; nodes],
            history: vec![0; nodes],
            land_occupancy: vec![0; grid.plane()],
            land_history: vec![0; grid.plane()],
            cols: grid.cols(),
            rows: grid.rows(),
            plane: grid.plane(),
            land,
        }
    }

    pub(crate) fn overused(&self) -> usize {
        self.occupancy.iter().filter(|count| **count > 1).count()
    }

    /// The cells where contention is occurring.
    pub(crate) fn overused_nodes(&self) -> impl Iterator<Item = usize> + '_ {
        self.occupancy
            .iter()
            .enumerate()
            .filter(|(_, count)| **count > 1)
            .map(|(node, _)| node)
    }

    /// Distributes a difference to the area totals.
    ///
    /// There are two areas. **The via land area** goes through the layers, so it is totalled
    /// on a single sheet across the layers. **The track area** is per layer: it does not
    /// collide with a track passing on the neighbouring layer.
    fn spread(&mut self, node: usize, occupancy: i64, history: i64) {
        let site = node % self.plane;
        let (col, row) = (site % self.cols, site / self.cols);
        let delta = i32::try_from(occupancy).unwrap_or(0);
        let memory = i32::try_from(history).unwrap_or(0);

        for &(dx, dy) in &self.land {
            let (Some(near_col), Some(near_row)) =
                (col.checked_add_signed(dx), row.checked_add_signed(dy))
            else {
                continue;
            };
            if near_col >= self.cols || near_row >= self.rows {
                continue;
            }
            let index = near_row * self.cols + near_col;
            self.land_occupancy[index] = self.land_occupancy[index].saturating_add_signed(delta);
            self.land_history[index] = self.land_history[index].saturating_add_signed(memory);
        }
    }

    /// A net started / stopped using a cell.
    pub(crate) fn occupy(&mut self, node: usize, taken: bool) {
        if taken {
            self.occupancy[node] = self.occupancy[node].saturating_add(1);
            self.spread(node, 1, 0);
        } else {
            if self.occupancy[node] == 0 {
                return;
            }
            self.occupancy[node] -= 1;
            self.spread(node, -1, 0);
        }
    }

    /// Adds history to an overflowing cell.
    pub(crate) fn remember(&mut self, node: usize, amount: u32) {
        self.history[node] = self.history[node].saturating_add(amount);
        self.spread(node, 0, i64::from(amount));
    }

    /// The congestion dragged in when a track is run through this cell.
    /// The congestion dragged in when a track is run through this cell.
    ///
    /// The congestion is a **total**. The more the areas overlap the harder it should push
    /// back, so the number of overlapping nets is the penalty multiplier as it is.
    ///
    /// The history is an **average**. An area has 9 cells or more, so totalled, the move
    /// cost would jump by orders of magnitude merely for being "near a slightly congested
    /// place", and a detour would look cheaper.
    fn near_pressure(&self, node: usize) -> (u32, u32) {
        (u32::from(self.occupancy[node]), self.history[node])
    }

    /// The congestion dragged in when a via is placed at this position.
    ///
    /// # Returned as "does it collide", not as a total
    ///
    /// The land area can exceed 100 cells. When other nets' tracks pass through it the
    /// total exceeds 10, and **the cost of the via swells tenfold**.
    /// Meanwhile the cost of crossing on the same layer looks like one cell's worth only,
    /// so crossing ends up cheaper (a crossing is a short circuit, so it is out of the question).
    ///
    /// **The history must not be totalled either.** Adding up the history of every cell in
    /// the area makes the cost of a via jump by orders of magnitude merely for being near a
    /// slightly congested place. A crossing (= a short circuit) then looks cheaper
    /// and not a single via is placed.
    ///
    /// The strength of the penalty is decided by "does it collide" alone.
    /// The history of the via's own cell is added by the caller.
    fn land_conflicts(&self, site: usize) -> bool {
        self.land_occupancy[site] > 0
    }

    /// The history accumulated in the land area. **It works as the steering that avoids congested places.**
    ///
    /// Without it fewer nets are completed.
    /// The total is not used for the strength of the penalty (a multiplication), but it does
    /// work for the history (an addition).
    ///
    /// However, **left as a total the orders of magnitude do not match**. The land area
    /// exceeds 300 cells, so merely being near a congested place puts a via in the same
    /// order of magnitude as a crossing (= a short circuit).
    /// It is averaged per cell, putting it on the same scale as the other steps.
    fn land_memory(&self, site: usize) -> u32 {
        let cells = self.land.len().max(1);
        self.land_history[site] / u32::try_from(cells).unwrap_or(1)
    }
}

/// The working storage of the search. Reused, not reallocated for every net.
///
/// One board is searched hundreds of times, so creating `vec![u32::MAX; n]` each time
/// would by itself dominate. A generation stamp distinguishes "the leftovers of last time".
#[derive(Debug)]
pub(crate) struct Search {
    /// The cost of the path. **Held as u64.**
    ///
    /// The cost of a congested cell is "(move cost + history) × penalty", and after repeated
    /// iterations it exceeds a billion for one cell. A u32 saturates within a few cells, and
    /// **every path gets the same value, so A\* can no longer choose**.
    /// On a fine grid the paths are longer, so this matters all the more.
    dist: Vec<u64>,
    came: Vec<u32>,
    stamp: Vec<u32>,
    target: Vec<u32>,
    /// Whether a via of this net has room at a place, once it has been asked in this
    /// search (`room_stamp` says whether it has). **Asked once per place, not once per
    /// state**: the answer walks the via's footprint on every layer, and a place is come
    /// to from nine directions on each layer. On a crowded board that walk was most of
    /// the time a search took.
    room: Vec<bool>,
    room_stamp: Vec<u32>,
    /// The holes the net being routed already has, each with the least distance
    /// from its centre to the centre of another hole ([`Search::keep_from_holes`]).
    holes: Vec<(copperweft_geom::Point, Nm)>,
    generation: u32,
    heap: BinaryHeap<Reverse<(u64, u32)>>,
}

impl Search {
    pub(crate) fn new(nodes: usize) -> Self {
        Self {
            dist: vec![0; nodes * DIRS],
            came: vec![u32::MAX; nodes * DIRS],
            stamp: vec![0; nodes * DIRS],
            target: vec![0; nodes],
            room: vec![false; nodes],
            room_stamp: vec![0; nodes],
            holes: Vec::new(),
            generation: 0,
            heap: BinaryHeap::new(),
        }
    }

    fn seen(&self, state: usize) -> bool {
        self.stamp[state] == self.generation
    }

    /// The shortest path from the set of sources to the set of targets. Returns the sequence of cells.
    ///
    /// Both the sources and the targets are **sets**, in order to handle nets with several terminals.
    /// With the whole tree built so far as the sources, the next terminal connects to the nearest branch.
    /// The holes of the net the next searches are for.
    ///
    /// **A via is kept the fab's distance from the holes of its own net too.** Other
    /// nets' holes are far enough by the clearance of their lands; two vias of one net
    /// may stand land to land, and the web between their holes then breaks in the
    /// drill. A via exactly on one of these holes is that hole used again, and is
    /// allowed.
    pub(crate) fn keep_from_holes(&mut self, holes: Vec<(copperweft_geom::Point, Nm)>) {
        self.holes = holes;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn find(
        &mut self,
        grid: &RouteGrid,
        cost: &RouteCost,
        congestion: &Congestion,
        net: u32,
        sources: &[usize],
        targets: &[usize],
        via_sites: &[bool],
        via_keepout: Nm,
        window: Window,
        penalty: u32,
        limit: usize,
    ) -> Option<Vec<usize>> {
        if sources.is_empty() || targets.is_empty() {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            // It wrapped around. Clear all the stamps and start afresh.
            self.stamp.fill(0);
            self.room_stamp.fill(0);
            self.generation = 1;
        }
        self.heap.clear();

        // The target marks, and the bounding box for the heuristic.
        let generation = self.generation;
        let (mut min_col, mut min_row) = (usize::MAX, usize::MAX);
        let (mut max_col, mut max_row) = (0usize, 0usize);
        let mut min_layer = usize::MAX;
        let mut max_layer = 0usize;
        let mut any_target = false;
        for &node in targets {
            if !grid.is_passable(node, net) {
                continue;
            }
            self.target[node] = generation;
            let (col, row, layer) = grid.split(node);
            min_col = min_col.min(col);
            min_row = min_row.min(row);
            max_col = max_col.max(col);
            max_row = max_row.max(row);
            min_layer = min_layer.min(layer);
            max_layer = max_layer.max(layer);
            any_target = true;
        }
        if !any_target {
            return None;
        }

        let weight = cost.heuristic_weight.max(1_000);
        let heuristic = |node: usize| -> u64 {
            let (col, row, layer) = grid.split(node);
            let dx = u32::try_from(col.saturating_sub(max_col).max(min_col.saturating_sub(col)))
                .unwrap_or(0);
            let dy = u32::try_from(row.saturating_sub(max_row).max(min_row.saturating_sub(row)))
                .unwrap_or(0);
            // The octile distance in 8 directions. Subtract the amount by which a diagonal is cheaper than two straight steps.
            let diagonal_steps = dx.min(dy);
            let plane = cost.straight * (dx + dy)
                - (2 * cost.straight - cost.diagonal).min(cost.straight) * diagonal_steps;
            // **If the path has to change layers, that many vias are certain to be paid for.**
            // Without this all 4 layers get the same estimate and the search swells fourfold.
            let gap = u32::try_from(
                layer
                    .saturating_sub(max_layer)
                    .max(min_layer.saturating_sub(layer)),
            )
            .unwrap_or(0);
            // **The multiplier is applied to the planar term only.**
            //
            // The via term is what is "certain to be paid when changing layers", and as a
            // lower bound it is exact. Applying the multiplier here makes a layer-changing
            // step look more expensive than its real cost, and
            // **the decision to change layers in order to avoid congestion can no longer be made**.
            // Two crossing nets then stay overlapping without using a single via.
            //
            // **One via, however many layers lie between**: a via goes through the whole
            // board, so it reaches any layer from any other for the price of one.
            let stretched = u64::from(plane) * u64::from(weight) / 1_000;
            stretched + u64::from(cost.via) * u64::from(gap.min(1))
        };

        for &node in sources {
            if !grid.is_passable(node, net) {
                continue;
            }
            let state = node * DIRS + NO_DIR;
            if self.seen(state) {
                continue;
            }
            self.stamp[state] = generation;
            self.dist[state] = 0;
            self.came[state] = u32::MAX;
            let f = heuristic(node);
            self.heap
                .push(Reverse((f, u32::try_from(state).unwrap_or(u32::MAX))));
        }

        let plane = grid.plane();
        let layer_count = grid.layers().len();
        // The cells a via takes around it: the same for every place, so worked out once
        let footprint = grid.via_footprint(via_keepout);
        let mut expanded = 0usize;
        // Reused working storage. Allocating it for every step would by itself be heavier than the search.
        let mut extra: Vec<usize> = Vec::with_capacity(2);

        while let Some(Reverse((_, packed))) = self.heap.pop() {
            let state = packed as usize;
            let node = state / DIRS;
            let dir = state % DIRS;
            // If the f at the time of popping and the current dist differ, the state was already processed by a shorter path.
            if !self.seen(state) {
                continue;
            }
            let here = self.dist[state];
            if self.target[node] == generation {
                return Some(self.unwind(state));
            }
            expanded += 1;
            if expanded > limit {
                return None;
            }

            let (col, row, layer) = grid.split(node);

            // The 8 neighbours in the plane.
            for (step, (dx, dy)) in STEPS.iter().enumerate() {
                let Some(next_col) = col.checked_add_signed(*dx as isize) else {
                    continue;
                };
                let Some(next_row) = row.checked_add_signed(*dy as isize) else {
                    continue;
                };
                if !window.holds(next_col, next_row) {
                    continue;
                }
                let Some(next) = grid.node(next_col, next_row, layer) else {
                    continue;
                };
                if !grid.is_passable(next, net) {
                    continue;
                }
                let base = cost.step(grid, layer, step) + cost.turn(dir, step);
                // A diagonal step also takes the two cells touching the corner.
                let shoulders = if *dx != 0 && *dy != 0 {
                    [
                        grid.node(next_col, row, layer),
                        grid.node(col, next_row, layer),
                    ]
                } else {
                    [None, None]
                };
                // **The cells taken must be passable.**
                //
                // Looking only at the destination lets a diagonal step go straight past the
                // shoulders. When a shoulder is another net's clearance area, there is no
                // collision on the grid yet a pad-to-track violation on the board. The finer
                // the pitch the more diagonals there are, so the finer the grid the worse it gets.
                if shoulders
                    .iter()
                    .flatten()
                    .any(|shoulder| !grid.is_passable(*shoulder, net))
                {
                    continue;
                }
                // **Unless that congestion goes into the cost too, the search cannot notice that the shoulders are crowded.**
                extra.clear();
                extra.extend(shoulders.iter().flatten().copied());
                self.relax(
                    state, here, next, step, base, congestion, penalty, &extra, &heuristic,
                );
            }

            // To any other layer (a via). It cannot be placed where the land does not fit.
            //
            // **Every other layer, not only the one above or below.** A via is drilled through
            // the whole board, so it joins L1 to L4 as it joins L1 to L2. Stepping one layer
            // at a time charged a via for each layer passed and gave back a stack of vias at
            // one point; the inner layers of a six-layer board were then never worth reaching.
            let site = row * grid.cols() + col;
            // A via takes its surroundings, by the size of its land. Whether it collides is already totalled.
            let land = congestion.land_conflicts(site);
            let land_memory = congestion.land_memory(site);
            // In a free place this is just a table lookup. Even where it is blocked,
            // **the via can be placed if the only thing in the way is the net's own pad** (dog-bone).
            let can_via = if self.holes.is_empty() {
                via_sites.get(site).copied().unwrap_or(false) || {
                    if self.room_stamp[site] != generation {
                        self.room_stamp[site] = generation;
                        self.room[site] = grid.via_room_in(node, net, &footprint);
                    }
                    self.room[site]
                }
            } else {
                // With holes to keep away from, the whole answer is worked out once
                // per place
                if self.room_stamp[site] != generation {
                    self.room_stamp[site] = generation;
                    let at = grid.position(node);
                    self.room[site] = (via_sites.get(site).copied().unwrap_or(false)
                        || grid.via_room_in(node, net, &footprint))
                        && self.holes.iter().all(|(hole, least)| {
                            let apart = at.distance(*hole);
                            apart >= *least || apart == Nm::ZERO
                        });
                }
                self.room[site]
            };
            for next_layer in 0..layer_count {
                if !can_via {
                    break;
                }
                if next_layer == layer {
                    continue;
                }
                let next = next_layer * plane + row * grid.cols() + col;
                if !grid.is_passable(next, net) {
                    continue;
                }
                self.relax_via(
                    state,
                    here,
                    next,
                    cost.via,
                    land,
                    congestion.history[next].saturating_add(land_memory),
                    penalty,
                    &heuristic,
                );
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn relax(
        &mut self,
        from: usize,
        here: u64,
        next: usize,
        next_dir: usize,
        base: u32,
        congestion: &Congestion,
        penalty: u32,
        also_occupied: &[usize],
        heuristic: &impl Fn(usize) -> u64,
    ) {
        // PathFinder: (move cost + history) × (1 + penalty × overuse)
        //
        // This step takes more than the destination cell (the shoulders of a diagonal, the
        // track area, the via land). Unless the congestion of every cell taken is looked at,
        // the search cannot notice that it is colliding.
        let (mut overuse, mut history) = congestion.near_pressure(next);
        for cell in also_occupied {
            overuse = overuse.max(u32::from(congestion.occupancy[*cell]));
            history = history.saturating_add(congestion.history[*cell]);
        }
        let scale = u64::from(1 + penalty.saturating_mul(overuse));
        let step = (u64::from(base) + u64::from(history)) * scale;
        self.push(from, next, next_dir, here.saturating_add(step), heuristic);
    }

    /// A via step. The congestion of the land area is taken from the totals.
    #[allow(clippy::too_many_arguments)]
    fn relax_via(
        &mut self,
        from: usize,
        here: u64,
        next: usize,
        base: u32,
        conflicts: bool,
        history: u32,
        penalty: u32,
        heuristic: &impl Fn(usize) -> u64,
    ) {
        let scale = u64::from(1 + penalty * u32::from(conflicts));
        let step = (u64::from(base) + u64::from(history)) * scale;
        self.push(from, next, NO_DIR, here.saturating_add(step), heuristic);
    }

    /// Updates the state and puts it in the queue.
    fn push(
        &mut self,
        from: usize,
        next: usize,
        next_dir: usize,
        candidate: u64,
        heuristic: &impl Fn(usize) -> u64,
    ) {
        let state = next * DIRS + next_dir;
        if self.seen(state) && self.dist[state] <= candidate {
            return;
        }
        self.stamp[state] = self.generation;
        self.dist[state] = candidate;
        self.came[state] = u32::try_from(from).unwrap_or(u32::MAX);
        let f = candidate.saturating_add(heuristic(next));
        self.heap
            .push(Reverse((f, u32::try_from(state).unwrap_or(u32::MAX))));
    }

    /// Walks back from the target state to the source and turns it into a sequence of cells.
    fn unwind(&self, state: usize) -> Vec<usize> {
        let mut nodes = vec![state / DIRS];
        let mut current = state;
        while self.came[current] != u32::MAX {
            current = self.came[current] as usize;
            nodes.push(current / DIRS);
        }
        nodes.reverse();
        nodes.dedup();
        nodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{LayerPlan, Preferred};
    use copperweft_geom::{Aabb, Point};
    use copperweft_model::CopperLayer;
    use copperweft_units::mm;

    /// A square land area with a radius of `radius` cells (for tests).
    fn square(radius: isize) -> Vec<(isize, isize)> {
        (-radius..=radius)
            .flat_map(|dy| (-radius..=radius).map(move |dx| (dx, dy)))
            .collect()
    }

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    /// A table that allows a via anywhere. The cost experiments do not care about the land.
    fn anywhere(grid: &RouteGrid) -> Vec<bool> {
        vec![true; grid.cols() * grid.rows()]
    }

    fn grid(preferred: Preferred) -> RouteGrid {
        RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("10", "10")),
            mm("0.5").unwrap(),
            vec![
                LayerPlan::new(CopperLayer(0), preferred),
                LayerPlan::new(CopperLayer(3), preferred),
            ],
        )
        .expect("grid")
    }

    fn run(grid: &RouteGrid, cost: &RouteCost, from: usize, to: usize) -> Option<Vec<usize>> {
        let congestion = Congestion::new(grid, square(2));
        Search::new(grid.node_count()).find(
            grid,
            cost,
            &congestion,
            0,
            &[from],
            &[to],
            &anywhere(grid),
            mm("0.45").unwrap(),
            Window::UNBOUNDED,
            cost.congestion,
            1_000_000,
        )
    }

    #[test]
    fn an_open_grid_routes_straight() {
        let grid = grid(Preferred::Any);
        let from = grid.node(2, 5, 0).unwrap();
        let to = grid.node(12, 5, 0).unwrap();
        let path = run(&grid, &RouteCost::default(), from, to).expect("path");
        assert_eq!(path.len(), 11);
        assert!(path.iter().all(|&node| grid.split(node).1 == 5));
    }

    #[test]
    fn the_bend_cost_prefers_one_turn_over_a_staircase() {
        let grid = grid(Preferred::Any);
        let from = grid.node(2, 2, 0).unwrap();
        let to = grid.node(10, 6, 0).unwrap();
        let path = run(&grid, &RouteCost::default(), from, to).expect("path");

        let turns = path
            .windows(3)
            .filter(|w| {
                let a = grid.split(w[0]);
                let b = grid.split(w[1]);
                let c = grid.split(w[2]);
                let d1 = (b.0 as isize - a.0 as isize, b.1 as isize - a.1 as isize);
                let d2 = (c.0 as isize - b.0 as isize, c.1 as isize - b.1 as isize);
                d1 != d2
            })
            .count();
        assert!(turns <= 2, "it is a staircase: {turns} bends");
    }

    #[test]
    fn a_wall_is_routed_around() {
        let mut grid = grid(Preferred::Any);
        for row in 0..18 {
            let node = grid.node(10, row, 0).unwrap();
            grid.block_node(node);
        }
        let from = grid.node(5, 5, 0).unwrap();
        let to = grid.node(15, 5, 0).unwrap();
        let path = run(&grid, &RouteCost::default(), from, to).expect("path");
        assert!(path.iter().all(|&node| !grid.is_blocked(node)));
        // It goes around above the top of the wall (row 18).
        assert!(path.iter().any(|&node| grid.split(node).1 >= 18));
    }

    #[test]
    fn a_sealed_target_is_unreachable() {
        let mut grid = grid(Preferred::Any);
        for col in 9..12 {
            for row in 9..12 {
                if col != 10 || row != 10 {
                    grid.block_node(grid.node(col, row, 0).unwrap());
                }
            }
        }
        // Block the via destination too, so that it cannot escape to the layer above or below.
        grid.block_node(grid.node(10, 10, 1).unwrap());
        let from = grid.node(2, 2, 0).unwrap();
        let to = grid.node(10, 10, 0).unwrap();
        assert_eq!(run(&grid, &RouteCost::default(), from, to), None);
    }

    #[test]
    fn a_wall_can_be_crossed_by_a_via_when_that_is_cheaper() {
        let mut grid = grid(Preferred::Any);
        // Split layer 0 completely, top to bottom.
        for row in 0..21 {
            grid.block_node(grid.node(10, row, 0).unwrap());
        }
        let from = grid.node(5, 10, 0).unwrap();
        let to = grid.node(15, 10, 0).unwrap();
        let path = run(&grid, &RouteCost::default(), from, to).expect("path");
        assert!(
            path.iter().any(|&node| grid.split(node).2 == 1),
            "it gets over the wall without changing layers"
        );
    }

    #[test]
    fn the_via_cost_keeps_routes_on_one_layer_when_it_can() {
        let grid = grid(Preferred::Any);
        let from = grid.node(2, 2, 0).unwrap();
        let to = grid.node(18, 18, 0).unwrap();
        let path = run(&grid, &RouteCost::default(), from, to).expect("path");
        assert!(
            path.iter().all(|&node| grid.split(node).2 == 0),
            "it contains an unnecessary via"
        );
    }

    /// The preferred direction is what makes the layers get used differently. Without it there is no point in having several layers.
    #[test]
    fn the_preferred_direction_pushes_vertical_runs_onto_the_vertical_layer() {
        let mut grid = RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("10", "10")),
            mm("0.5").unwrap(),
            vec![
                LayerPlan::new(CopperLayer(0), Preferred::Horizontal),
                LayerPlan::new(CopperLayer(3), Preferred::Vertical),
            ],
        )
        .expect("grid");
        // Leave just one column open and block the rest, so that it cannot escape diagonally.
        for col in 0..21 {
            for row in 0..21 {
                if col != 10 {
                    grid.block_node(grid.node(col, row, 0).unwrap());
                    grid.block_node(grid.node(col, row, 1).unwrap());
                }
            }
        }
        let cost = RouteCost {
            // Make the via cheap, to see only the effect of the preferred direction.
            via: 1_000,
            against_preferred: 3_000,
            ..RouteCost::default()
        };
        let from = grid.node(10, 0, 0).unwrap();
        let to = grid.node(10, 20, 0).unwrap();
        let path = run(&grid, &cost, from, to).expect("path");
        let on_vertical = path.iter().filter(|&&n| grid.split(n).2 == 1).count();
        assert!(
            on_vertical > path.len() / 2,
            "the vertical run did not move to the vertical layer: {on_vertical}/{}",
            path.len()
        );
    }

    #[test]
    fn congestion_pushes_a_route_off_an_occupied_cell() {
        let grid = grid(Preferred::Any);
        let cost = RouteCost::default();
        let mut congestion = Congestion::new(&grid, square(2));
        let open = anywhere(&grid);
        // Another net already occupies the straight path.
        for col in 3..12 {
            congestion.occupancy[grid.node(col, 5, 0).unwrap()] = 1;
            congestion.history[grid.node(col, 5, 0).unwrap()] = 50_000;
        }
        let from = grid.node(2, 5, 0).unwrap();
        let to = grid.node(12, 5, 0).unwrap();
        let path = Search::new(grid.node_count())
            .find(
                &grid,
                &cost,
                &congestion,
                0,
                &[from],
                &[to],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                8,
                1_000_000,
            )
            .expect("path");
        let on_busy = path
            .iter()
            .filter(|&&n| congestion.occupancy[n] > 0)
            .count();
        assert!(
            on_busy < 4,
            "it does not avoid the congested cells: {on_busy} cells"
        );
    }

    /// A diagonal step passes the shoulders. If a shoulder is blocked it cannot pass.
    ///
    /// Looking only at the destination, it gets through here in one step.
    /// That gives paths with no collision on the grid yet a violation on the board.
    #[test]
    fn a_diagonal_step_may_not_cut_through_a_blocked_corner() {
        let mut grid = grid(Preferred::Any);
        let from = grid.node(5, 5, 0).unwrap();
        let to = grid.node(6, 6, 0).unwrap();
        for shoulder in [grid.node(6, 5, 0).unwrap(), grid.node(5, 6, 0).unwrap()] {
            grid.block_node(shoulder);
        }
        let path = run(&grid, &RouteCost::default(), from, to).expect("path");
        assert!(
            path.len() > 2,
            "it went straight past the shoulders and through diagonally: {path:?}"
        );
    }

    /// Even in a configuration that uses the area, the penalty can move a path.
    #[test]
    fn congestion_pushes_a_route_off_a_busy_neighbourhood() {
        let grid = grid(Preferred::Any);
        let cost = RouteCost::default();
        let mut congestion = Congestion::new(&grid, square(2));
        let open = anywhere(&grid);
        for col in 3..12 {
            congestion.occupy(grid.node(col, 5, 0).unwrap(), true);
            congestion.remember(grid.node(col, 5, 0).unwrap(), 50_000);
        }
        let from = grid.node(2, 5, 0).unwrap();
        let to = grid.node(12, 5, 0).unwrap();
        let path = Search::new(grid.node_count())
            .find(
                &grid,
                &cost,
                &congestion,
                4,
                &[from],
                &[to],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                8,
                1_000_000,
            )
            .expect("path");
        let on_busy = path
            .iter()
            .filter(|&&n| congestion.occupancy[n] > 0)
            .count();
        assert!(
            on_busy < 4,
            "it does not avoid the congested area: {on_busy} cells"
        );
    }

    #[test]
    fn a_multi_source_search_attaches_to_the_nearest_branch() {
        let grid = grid(Preferred::Any);
        let congestion = Congestion::new(&grid, square(2));
        let open = anywhere(&grid);
        // The tree built so far: the vertical line (2,2)-(2,10).
        let tree: Vec<usize> = (2..11).map(|row| grid.node(2, row, 0).unwrap()).collect();
        let to = grid.node(6, 9, 0).unwrap();
        let cost = RouteCost::default();
        let path = Search::new(grid.node_count())
            .find(
                &grid,
                &cost,
                &congestion,
                0,
                &tree,
                &[to],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                2,
                1_000_000,
            )
            .expect("path");
        // It leaves from the near branch, not from the end of the tree (2,2).
        let start = grid.split(path[0]);
        assert_eq!(start.0, 2);
        assert!(start.1 >= 8, "it routes from a far branch: {start:?}");
    }

    #[test]
    fn the_expansion_limit_stops_a_hopeless_search() {
        let mut grid = grid(Preferred::Any);
        for row in 0..21 {
            grid.block_node(grid.node(10, row, 0).unwrap());
            grid.block_node(grid.node(10, row, 1).unwrap());
        }
        let from = grid.node(2, 2, 0).unwrap();
        let to = grid.node(18, 18, 0).unwrap();
        let congestion = Congestion::new(&grid, square(2));
        let open = anywhere(&grid);
        let cost = RouteCost::default();
        assert_eq!(
            Search::new(grid.node_count()).find(
                &grid,
                &cost,
                &congestion,
                0,
                &[from],
                &[to],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                2,
                50
            ),
            None
        );
    }

    #[test]
    fn searching_is_deterministic() {
        let grid = grid(Preferred::Any);
        let cost = RouteCost::default();
        let from = grid.node(1, 1, 0).unwrap();
        let to = grid.node(19, 14, 0).unwrap();
        let first = run(&grid, &cost, from, to);
        let second = run(&grid, &cost, from, to);
        assert_eq!(first, second);
    }

    #[test]
    fn the_work_buffers_survive_reuse() {
        let grid = grid(Preferred::Any);
        let cost = RouteCost::default();
        let congestion = Congestion::new(&grid, square(2));
        let open = anywhere(&grid);
        let mut search = Search::new(grid.node_count());
        let a = search
            .find(
                &grid,
                &cost,
                &congestion,
                0,
                &[grid.node(1, 1, 0).unwrap()],
                &[grid.node(19, 14, 0).unwrap()],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                2,
                1_000_000,
            )
            .expect("first run");
        // Run another search in between, then the same search once more.
        search.find(
            &grid,
            &cost,
            &congestion,
            0,
            &[grid.node(5, 5, 0).unwrap()],
            &[grid.node(7, 7, 1).unwrap()],
            &open,
            mm("0.45").unwrap(),
            Window::UNBOUNDED,
            2,
            1_000_000,
        );
        let b = search
            .find(
                &grid,
                &cost,
                &congestion,
                0,
                &[grid.node(1, 1, 0).unwrap()],
                &[grid.node(19, 14, 0).unwrap()],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                2,
                1_000_000,
            )
            .expect("second run");
        assert_eq!(a, b, "reusing the working storage changes the result");
    }

    #[test]
    fn a_reserved_cell_blocks_a_foreign_net() {
        let mut grid = grid(Preferred::Any);
        for row in 0..21 {
            if row != 10 {
                grid.block_node(grid.node(10, row, 0).unwrap());
                grid.block_node(grid.node(10, row, 1).unwrap());
            }
        }
        // Another net has reserved the only gap.
        grid.reserve_node(grid.node(10, 10, 0).unwrap(), 99);
        grid.reserve_node(grid.node(10, 10, 1).unwrap(), 99);
        let from = grid.node(2, 10, 0).unwrap();
        let to = grid.node(18, 10, 0).unwrap();
        let congestion = Congestion::new(&grid, square(2));
        let cost = RouteCost::default();
        let open = anywhere(&grid);
        let mut search = Search::new(grid.node_count());
        assert_eq!(
            search.find(
                &grid,
                &cost,
                &congestion,
                7,
                &[from],
                &[to],
                &open,
                mm("0.45").unwrap(),
                Window::UNBOUNDED,
                2,
                1_000_000
            ),
            None,
            "it passes through another net's reservation"
        );
        assert!(
            search
                .find(
                    &grid,
                    &cost,
                    &congestion,
                    99,
                    &[from],
                    &[to],
                    &open,
                    mm("0.45").unwrap(),
                    Window::UNBOUNDED,
                    2,
                    1_000_000
                )
                .is_some(),
            "the net that made the reservation cannot pass itself"
        );
    }

    /// The cost of a via changes with the pitch. **The same number means a different distance depending on the pitch.**
    #[test]
    fn the_via_cost_follows_the_grid_pitch() {
        let coarse = RouteCost::for_pitch(mm("0.5").unwrap());
        let fine = RouteCost::for_pitch(mm("0.18").unwrap());
        // The finer the grid, the more cells a "1.5mm detour" is → the via is relatively expensive.
        assert!(fine.via > coarse.via);
        // With a pitch of 0.5mm, 1.5mm = 3 cells.
        assert_eq!(coarse.via, coarse.straight * 3);
        // With a pitch of 0.18mm, 1.5mm = 8 cells (rounded down).
        assert_eq!(fine.via, fine.straight * 8);
        // The other weights do not change.
        assert_eq!(fine.bend, RouteCost::default().bend);
    }

    #[test]
    fn the_turn_cost_grows_with_the_angle() {
        let cost = RouteCost::default();
        assert_eq!(cost.turn(NO_DIR, 0), 0, "there is no bend at the start");
        assert_eq!(cost.turn(0, 0), 0);
        assert_eq!(cost.turn(0, 1), cost.bend, "45°");
        assert_eq!(cost.turn(0, 2), cost.bend * 2, "90°");
        assert_eq!(cost.turn(0, 4), cost.bend * 4, "180°");
        assert_eq!(
            cost.turn(0, 7),
            cost.bend,
            "a turn back is measured the short way round"
        );
    }
}
