//! Autorouting for multi-layer boards (DESIGN.md, "Routing").
//!
//! # The person leads, the machine follows
//!
//! This layer fills in **only what the person did not route**. The person's tracks, GND and
//! keepouts are passed in as impassable cells of the [`RouteGrid`]; the machine only reads
//! them and cannot rewrite them. "Do not break the person's intent" is not a check added
//! afterwards: it is **guaranteed by the types and the shape of the input**.
//!
//! The output, too, is a proposal called [`RoutedNet`], not a `Track`.
//! Whether it is written to the board is the person's decision, made through
//! `copperweft-edit` (DESIGN.md, "Proposals").
//!
//! # PathFinder negotiated congestion
//!
//! Naively routing "one net at a time, in order" lets the nets routed first take the good
//! places, and later nets can no longer be routed. Changing the order sometimes fixes it,
//! but **which order is good is not known in advance**.
//!
//! PathFinder (McMurchie & Ebeling, 1995) solves this with an auction.
//!
//! 1. Route every net by the shortest path, ignoring the other nets (overlaps are allowed)
//! 2. Raise the price of the cells where nets overlap
//! 3. Rip up every net and route it again. Expensive cells are avoided
//! 4. Repeat until there are no overlaps
//!
//! The net that needs a cell the most wins the bid for it, so
//! **the result does not depend on the processing order**. The prices rise on every
//! iteration, so it always moves towards convergence.
//!
//! # Usage
//!
//! ```no_run
//! # use copperweft_autoroute::*;
//! # use copperweft_geom::{Aabb, Point};
//! # use copperweft_model::{CopperLayer, NetId};
//! # use copperweft_units::mm;
//! # fn demo(grid: RouteGrid, nets: Vec<NetToRoute>) {
//! let report = AutoRouter::new(grid, RouteCost::default()).route(&nets);
//! println!("{}/{} nets", report.routed.len(), nets.len());
//! # }
//! ```

mod forbidden;
mod grid;
mod search;

use copperweft_geom::{Aabb, Point, Polygon, Segment};
use copperweft_model::{CopperLayer, NetId};
use copperweft_units::Nm;

pub use forbidden::Forbidden;
pub use grid::{GridError, LayerPlan, Preferred, RouteGrid};
pub use search::RouteCost;

use search::{Congestion, Search, Window};

/// What a track attaches to. Corresponds to one pad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    /// The connection point. Usually the centre of the pad.
    pub at: Point,
    pub layer: CopperLayer,
    /// The copper of the pad. **These cells always belong to this net**, because the owner is unique.
    pub pad: Aabb,
    /// Copper + clearance.
    ///
    /// Another net passing through here is a clearance violation.
    /// A cell that also lies in the clearance area of a neighbouring pad is
    /// **given to neither and blocked**.
    pub access: Aabb,
    /// The actual shape of the copper. If empty, the rectangles `pad` / `access` stand in for it.
    ///
    /// # Standing in with a rectangle closes gaps that could be routed through
    ///
    /// The bounding rectangle of a round land sticks out by `(√2−1)/2 × diameter` at the corners.
    /// For a diameter of 0.6mm that is 0.124mm, one clearance's worth.
    /// DRC measures against the actual copper, so the loss takes the form of
    /// **not finding a path that could have been routed**.
    ///
    /// `shape` is the area where the track is exempt (the copper shrunk inwards by half the width);
    /// `keepout` is the area where other nets cannot put a centre line
    /// (copper + clearance + half the width).
    pub shape: Vec<Polygon>,
    pub keepout: Vec<Polygon>,
    /// Joined to the net's other `joined` terminals already, by something the grid
    /// does not show ([`Terminal::joined`]).
    pub joined: bool,
}

impl Terminal {
    /// Builds a terminal from the pad copper and the clearance.
    pub fn new(at: Point, layer: CopperLayer, pad: Aabb, clearance: Nm) -> Self {
        Self {
            at,
            layer,
            pad,
            access: pad.inflated(clearance),
            shape: Vec::new(),
            keepout: Vec::new(),
            joined: false,
        }
    }

    /// Marks the terminal as **connected already to every other terminal of the net
    /// marked so**: the vias of a supply net that stand in its plane.
    ///
    /// The search starts from all of them at once, so each terminal that is left
    /// goes to the nearest. Without the mark the pins of a supply net that found no
    /// room for a via of their own are made into one tree with one of the vias, and
    /// the tree crosses the board for a connection the plane has made already. One
    /// that cannot be reached on the grid is left out rather than failing the net:
    /// it is somewhere to arrive, not something to connect.
    #[must_use]
    pub fn joined(mut self) -> Self {
        self.joined = true;
        self
    }

    /// Supplies the actual shape of the copper.
    pub fn with_copper(mut self, shape: Vec<Polygon>, keepout: Vec<Polygon>) -> Self {
        self.shape = shape;
        self.keepout = keepout;
        self
    }

    /// A convenience version that opens a square around the centre. The clearance is not considered.
    pub fn around(at: Point, layer: CopperLayer, radius: Nm) -> Self {
        let pad = Aabb::from_corners(
            Point::new(at.x - radius, at.y - radius),
            Point::new(at.x + radius, at.y + radius),
        );
        Self::new(at, layer, pad, Nm::ZERO)
    }
}

/// A net to be routed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetToRoute {
    pub net: NetId,
    pub terminals: Vec<Terminal>,
    pub width: Nm,
    /// The distance to keep from other nets. Used to check that the grid pitch is sufficient.
    pub clearance: Nm,
    /// The holes this net already has on the board (vias, through-hole pads), each
    /// with the least distance from its centre to the centre of a new via.
    pub holes: Vec<(Point, Nm)>,
}

impl NetToRoute {
    pub fn new(net: NetId, terminals: Vec<Terminal>, width: Nm) -> Self {
        Self {
            net,
            terminals,
            width,
            clearance: Nm::new(150_000),
            holes: Vec::new(),
        }
    }

    /// The holes the net already has, and how far a new via stays from each.
    pub fn with_holes(mut self, holes: Vec<(Point, Nm)>) -> Self {
        self.holes = holes;
        self
    }

    pub fn with_clearance(mut self, clearance: Nm) -> Self {
        self.clearance = clearance;
        self
    }
}

/// A proposed track. **Not yet written to the board.**
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedTrack {
    pub points: Vec<Point>,
    pub width: Nm,
    pub layer: CopperLayer,
}

impl ProposedTrack {
    pub fn length(&self) -> Nm {
        self.points
            .windows(2)
            .map(|w| Segment::new(w[0], w[1]).length())
            .sum()
    }
}

/// A proposed via.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProposedVia {
    pub at: Point,
    pub from: CopperLayer,
    pub to: CopperLayer,
}

/// The routing result of one net.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedNet {
    pub net: NetId,
    pub tracks: Vec<ProposedTrack>,
    pub vias: Vec<ProposedVia>,
}

impl RoutedNet {
    pub fn length(&self) -> Nm {
        self.tracks.iter().map(ProposedTrack::length).sum()
    }
}

/// Why a net could not be routed. **Returned in a form that says what happened.**
///
/// "Could not route it" alone gives the person nothing to fix.
/// This says which terminal could not be reached, and why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetFailure {
    #[error("the net has one terminal or none")]
    TooFewTerminals,
    #[error(
        "the grid pitch is too fine; it must be at least width {width} + clearance {clearance}"
    )]
    PitchTooFine { width: Nm, clearance: Nm },
    #[error("the terminal's layer {0:?} is not among the layers being routed")]
    UnknownLayer(CopperLayer),
    #[error("the terminal at {at} is blocked; widen the open area of the pad")]
    TerminalBlocked { at: Point },
    #[error("cannot reach {to} from {from}")]
    Unreachable { from: Point, to: Point },
    /// The contention with other nets was not resolved even after all the iterations were used.
    /// **Returning it still overlapping would be a short circuit**, so it counts as not routed.
    #[error("could not resolve the contention with other nets ({cells} cells)")]
    Congested { cells: usize },
}

/// The result of autorouting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutoRouteReport {
    pub routed: Vec<RoutedNet>,
    pub failed: Vec<(NetId, NetFailure)>,
    /// The number of iterations actually run.
    pub iterations: usize,
    /// The number of cells still contested at the end. **If it is not 0, the routing is not complete.**
    pub overused: usize,
}

impl AutoRouteReport {
    pub fn via_count(&self) -> usize {
        self.routed.iter().map(|net| net.vias.len()).sum()
    }

    /// The fraction of nets that were routed.
    pub fn completion(&self) -> f64 {
        let total = self.routed.len() + self.failed.len();
        if total == 0 {
            return 1.0;
        }
        #[allow(clippy::cast_precision_loss)]
        {
            self.routed.len() as f64 / total as f64
        }
    }

    /// Whether there are neither overlaps nor failures.
    pub fn is_complete(&self) -> bool {
        self.failed.is_empty() && self.overused == 0
    }
}

/// Autorouting settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoRouteOptions {
    /// The upper limit on PathFinder iterations.
    pub max_iterations: usize,
    /// The free radius a via requires: **land radius + clearance + half the track width**.
    ///
    /// A via's land is larger than a cell. Placing a via after looking at one cell only
    /// makes it collide with a neighbouring pad or track.
    pub via_keepout: Nm,
    /// The least distance between the centres of two vias of one net: the drill
    /// diameter and the fab's distance between holes. Zero does not check.
    pub hole_spacing: Nm,
}

/// The number of cells one search may expand. A safeguard against persisting forever.
const EXPANSION_LIMIT: usize = 4_000_000;

/// The range searched for a point of attachment to a terminal (in cells).
///
/// When the centre of the pad has been taken by a neighbouring net, the search for a free
/// cell widens up to this far. Widening too much attaches at a place away from the pad.
const ACCESS_RINGS: usize = 3;

/// The margin when the search is narrowed to the surroundings of the terminals (in cells). **It widens on every iteration.**
///
/// It starts narrow. Most paths are settled close by, so this is faster by orders of magnitude.
/// But the **wide detours needed when congestion does not resolve cannot be found in a
/// narrow window**. So the window widens on every iteration, making room for negotiation.
/// If no path is found the net is routed again over the whole board, so **no solution is lost**.
const WINDOW_MARGIN: usize = 24;

impl Default for AutoRouteOptions {
    fn default() -> Self {
        Self {
            max_iterations: 30,
            // Half of the 0.45 land + the 0.15 clearance + half of the 0.15 track width
            via_keepout: Nm::new(450_000),
            hole_spacing: Nm::ZERO,
        }
    }
}

/// The autorouter.
#[derive(Debug)]
pub struct AutoRouter {
    grid: RouteGrid,
    cost: RouteCost,
    options: AutoRouteOptions,
}

impl AutoRouter {
    pub fn new(grid: RouteGrid, cost: RouteCost) -> Self {
        Self {
            grid,
            cost,
            options: AutoRouteOptions::default(),
        }
    }

    pub fn with_options(mut self, options: AutoRouteOptions) -> Self {
        self.options = options;
        self
    }

    pub fn grid(&self) -> &RouteGrid {
        &self.grid
    }

    /// Routes the nets. **Does not modify the board; returns a proposal.**
    pub fn route(mut self, nets: &[NetToRoute]) -> AutoRouteReport {
        let mut report = AutoRouteReport::default();

        // Open each terminal's pad for its own net only.
        // Unless this is done up front for all the nets, the search cuts through
        // "another net's pad that has not been opened yet" part-way through.
        // All the pads are secured first. There is a reason for doing it in two stages.
        //
        // 1. **The copper itself** — done terminal by terminal in sequence, the clearance
        //    area of a net that comes later takes away the pad of an earlier net.
        // 2. **The clearance area** — done inside the per-net preparation, the remaining
        //    pads of a net that fails part-way are left unprotected, and the tracks of
        //    other nets cut through them.
        //    Whether or not the net can be routed, **all the pads are protected**.
        for (index, net) in nets.iter().enumerate() {
            let id = u32::try_from(index).unwrap_or(u32::MAX);
            for terminal in &net.terminals {
                let Some(layer) = self.grid.layer_index(terminal.layer) else {
                    continue;
                };
                if terminal.shape.is_empty() {
                    self.grid
                        .own(layer, safe_inside(terminal.pad, net.width), id);
                } else {
                    self.grid
                        .own_copper(layer, &Forbidden::new(terminal.shape.clone()), id);
                }
            }
        }
        for (index, net) in nets.iter().enumerate() {
            let id = u32::try_from(index).unwrap_or(u32::MAX);
            for terminal in &net.terminals {
                let Some(layer) = self.grid.layer_index(terminal.layer) else {
                    continue;
                };
                if terminal.keepout.is_empty() {
                    self.grid.claim(layer, terminal.access, id);
                } else {
                    self.grid
                        .claim_copper(layer, &Forbidden::new(terminal.keepout.clone()), id);
                }
            }
        }

        let mut plans: Vec<Option<NetPlan>> = Vec::with_capacity(nets.len());
        for (index, net) in nets.iter().enumerate() {
            let id = u32::try_from(index).unwrap_or(u32::MAX);
            match self.prepare(net, id) {
                Ok(plan) => plans.push(Some(plan)),
                Err(failure) => {
                    report.failed.push((net.net, failure));
                    plans.push(None);
                }
            }
        }

        // Work out where vias can be placed up front. This is not determined until the pads are reserved.
        let via_sites = self.grid.via_sites(self.options.via_keepout);
        let mut congestion = Congestion::new(
            &self.grid,
            self.grid.via_footprint(self.options.via_keepout),
        );
        let mut search = Search::new(self.grid.node_count());
        // The current solution of each net. Used when ripping up.
        let mut solutions: Vec<Option<Solution>> = vec![None; nets.len()];
        let mut failures: Vec<Option<NetFailure>> = vec![None; nets.len()];
        // The best state so far. The iterations do not necessarily improve monotonically,
        // so **the best result is returned, not the last one**.
        let mut best: Option<Snapshot> = None;

        // With `CW_ROUTE_TRACE` set, how each iteration ended goes to the error stream
        let trace = std::env::var_os("CW_ROUTE_TRACE").is_some();
        // The iteration that last bettered the best state
        let mut improved_at = 0usize;
        let started = std::time::Instant::now();
        if trace {
            eprintln!(
                "  routing {} nets on {} layers, {} cells a layer",
                nets.len(),
                self.grid.layers().len(),
                self.grid.plane()
            );
        }
        for iteration in 1..=self.options.max_iterations.max(1) {
            report.iterations = iteration;
            // Strengthen the congestion penalty on every iteration. At first the "short cut"
            // has priority; as the rounds go on, "not overlapping" does.
            let penalty = self
                .cost
                .congestion
                .saturating_mul(u32::try_from(iteration).unwrap_or(1));

            // Shift the rip-up-and-reroute order on every iteration.
            //
            // PathFinder is robust to ordering, but **two nets contending for a resource of
            // fixed capacity can deadlock** (each waits for the other to back off).
            // Changing the order makes one of them yield first, and it resolves.
            // The shift is determined by the iteration number alone, so the result is reproducible.
            let count = plans.len().max(1);
            for step in 0..plans.len() {
                let index = (step + iteration) % count;
                let Some(plan) = &plans[index] else { continue };
                // **A net that could not be reached once will never be reached.**
                //
                // What decides reachability is the obstacles and the reservations (neither
                // changes between iterations). Congestion is only a cost and has no bearing
                // on whether a cell is passable. Rerouting every time means searching the
                // whole board again for a net that cannot be reached, and that dominates
                // the time of an iteration.
                if failures[index].is_some() {
                    continue;
                }
                // **Nets not involved in any contention are not moved.**
                //
                // Rerouting everything every time moves even the settled nets onto another
                // path (whenever the congestion cost changes), and where they move to they
                // create new contention. It becomes whack-a-mole: a one-cell overlap on a
                // free layer never resolves. Only the nets that currently have an overlap
                // are rerouted.
                if iteration > 1
                    && solutions[index].as_ref().is_some_and(|current| {
                        !current
                            .occupied
                            .iter()
                            .any(|&node| congestion.occupancy[node] > 1)
                    })
                {
                    continue;
                }
                // Rip up this net's own solution, then reroute. This is the heart of PathFinder.
                if let Some(previous) = solutions[index].take() {
                    for &node in &previous.occupied {
                        congestion.occupy(node, false);
                    }
                }
                match self.solve(
                    plan,
                    &mut search,
                    &congestion,
                    &via_sites,
                    penalty,
                    iteration,
                ) {
                    Ok(solution) => {
                        for &node in &solution.occupied {
                            congestion.occupy(node, true);
                        }
                        solutions[index] = Some(solution);
                        failures[index] = None;
                    }
                    Err(failure) => failures[index] = Some(failure),
                }
            }

            // "Less contention" comes first, "more nets routed" second.
            let overused = congestion.overused();
            let unrouted = solutions
                .iter()
                .filter(|entry| entry.as_ref().is_none_or(|found| found.stranded.is_some()))
                .count();
            let score = (overused, unrouted);
            if best
                .as_ref()
                .is_none_or(|(previous, _, _)| score < *previous)
            {
                best = Some((score, solutions.clone(), failures.clone()));
                improved_at = iteration;
            }
            report.overused = overused;
            if trace {
                eprintln!(
                    "  iteration {iteration}: {overused} contested, {unrouted} not routed, {:.1} s",
                    started.elapsed().as_secs_f64()
                );
            }
            if trace && iteration == 1 {
                for failure in failures.iter().flatten() {
                    eprintln!("    not routed in the first iteration: {failure:?}");
                }
            }
            if overused == 0 {
                break;
            }
            // **Stop when the negotiation has stopped getting anywhere.** Two nets that
            // want the same last cells hand them back and forth: the count of contested
            // cells falls quickly to a handful and then stays there for as long as it is
            // let run, up to the iteration limit, for a result no better than the one it
            // had when it stalled. The best state is what is returned either way, and the
            // nets still contending are routed again by the caller, around what the others
            // have by then laid down.
            if iteration - improved_at >= STALLED_AFTER {
                break;
            }
            // Add history to the overflowing cells. In the next iteration these places cost more.
            let history = self.cost.history;
            for node in 0..congestion.occupancy.len() {
                if congestion.occupancy[node] > 1 {
                    congestion.remember(node, history);
                }
            }
        }

        if trace && report.overused > 0 {
            let contested: Vec<Point> = congestion
                .overused_nodes()
                .map(|node| self.grid.position(node))
                .collect();
            eprintln!("  still contested at {contested:?}");
        }
        // If there was a better state than the last iteration, use that one.
        if let Some((score, kept, kept_failures)) = best
            && score
                < (
                    report.overused,
                    solutions.iter().filter(|e| e.is_none()).count(),
                )
        {
            report.overused = score.0;
            solutions = kept;
            failures = kept_failures;
        }

        // **Never return with contention left in.** Overlapping cells are a short circuit
        // on the manufactured board.
        // Rip up starting from the net with the most contested cells and continue until
        // no overlap is left. A net that is ripped up counts as not routed.
        let mut taken = vec![0u16; self.grid.node_count()];
        for solution in solutions.iter().flatten() {
            for &node in &solution.occupied {
                taken[node] = taken[node].saturating_add(1);
            }
        }
        loop {
            let worst = solutions
                .iter()
                .enumerate()
                .filter_map(|(index, solution)| {
                    let solution = solution.as_ref()?;
                    let clashes = solution
                        .occupied
                        .iter()
                        .filter(|node| taken[**node] > 1)
                        .count();
                    (clashes > 0).then_some((index, clashes, solution.occupied.len()))
                })
                .max_by_key(|(index, clashes, length)| (*clashes, *length, usize::MAX - index));
            let Some((index, clashes, _)) = worst else {
                break;
            };
            if let Some(solution) = solutions[index].take() {
                for &node in &solution.occupied {
                    taken[node] = taken[node].saturating_sub(1);
                }
            }
            failures[index] = Some(NetFailure::Congested { cells: clashes });
        }
        report.overused = taken.iter().filter(|count| **count > 1).count();

        for (index, net) in nets.iter().enumerate() {
            match (solutions[index].take(), failures[index].take()) {
                (Some(solution), _) => {
                    report.routed.push(self.finish(net, &solution));
                    if let Some(failure) = solution.stranded {
                        report.failed.push((net.net, failure));
                    }
                }
                (None, Some(failure)) => report.failed.push((net.net, failure)),
                (None, None) => {}
            }
        }
        report
            .failed
            .sort_by_key(|(id, _)| nets.iter().position(|net| net.net == *id).unwrap_or(0));
        report
    }

    /// Maps the terminals onto cells and opens the pads.
    fn prepare(&mut self, net: &NetToRoute, id: u32) -> Result<NetPlan, NetFailure> {
        if net.terminals.len() < 2 {
            return Err(NetFailure::TooFewTerminals);
        }
        // A neighbouring cell receives another net's track. The pitch is the centre-to-centre
        // distance itself, so on a grid finer than width + clearance there are
        // **violations even without an overlap on the grid**.
        // Rather than produce violations silently, refuse before routing.
        if self.grid.pitch() < RouteGrid::required_pitch(net.width, net.clearance) {
            return Err(NetFailure::PitchTooFine {
                width: net.width,
                clearance: net.clearance,
            });
        }
        let mut anchors = Vec::with_capacity(net.terminals.len());
        for terminal in &net.terminals {
            let layer = self
                .grid
                .layer_index(terminal.layer)
                .ok_or(NetFailure::UnknownLayer(terminal.layer))?;
            // The pad is larger than a cell, so even if the centre is blocked,
            // shifting a little finds a free cell on the net's own copper.
            let Some(node) = self.grid.access_point(terminal.at, layer, id, ACCESS_RINGS) else {
                if terminal.joined {
                    continue;
                }
                return Err(NetFailure::TerminalBlocked { at: terminal.at });
            };
            anchors.push(Anchor {
                node,
                at: terminal.at,
                joined: terminal.joined,
            });
        }
        // The first terminal is the root of the tree: one that needs connecting if
        // there is one ([`AutoRouter::solve`])
        if let Some(first) = anchors.iter().position(|anchor| !anchor.joined) {
            anchors.swap(0, first);
        }
        if anchors.is_empty() {
            return Err(NetFailure::TerminalBlocked {
                at: net.terminals.first().map_or(Point::ORIGIN, |t| t.at),
            });
        }
        Ok(NetPlan {
            id,
            anchors,
            holes: net.holes.clone(),
            parts: std::cell::RefCell::new(None),
        })
    }

    /// Routes one net as a tree.
    ///
    /// The terminals are connected one at a time to "the tree built so far". It is a
    /// multi-source search whose sources are the whole tree, so the path **naturally attaches
    /// to the nearest branch** (the same shape as Prim's algorithm).
    /// Compared with connecting the terminals pairwise the paths are shorter,
    /// and the branches take the shape of real routing.
    fn solve(
        &self,
        plan: &NetPlan,
        search: &mut Search,
        congestion: &Congestion,
        via_sites: &[bool],
        penalty: u32,
        iteration: usize,
    ) -> Result<Solution, NetFailure> {
        let first = &plan.anchors[0];
        if !self.grid.is_passable(first.node, plan.id) {
            return Err(NetFailure::TerminalBlocked { at: first.at });
        }
        // **Connect "places", not terminals.**
        //
        // Front and back terminals at the same position are already connected by the
        // through hole. Trying to connect them separately becomes a request to "route
        // from a point to the same point"; the pad's cells are reserved, no via can be
        // placed, and it always fails.
        //
        // Yet keeping only one of them as the target is also wrong. **The side that can
        // be reached may be the back.** The nodes are grouped by place, and **reaching
        // any one of them settles that place**. All the nodes of a settled place enter
        // the tree together.
        //
        // The nodes of a place not yet reached must not be put in the tree. The tree is
        // the origin of the search, and adding an unconnected node to the origins turns
        // the path grown from it into **an island cut off from the tree**.
        let place_of = |node: usize| -> (usize, usize) {
            let (col, row, _) = self.grid.split(node);
            (col, row)
        };
        let mut places: Vec<(Point, Vec<usize>, bool)> = Vec::new();
        // By position: a supply net brings a place for every via in its plane, and
        // looking through them all for each is the square of that
        let mut index = std::collections::BTreeMap::<(usize, usize), usize>::new();
        for anchor in &plan.anchors {
            match index.get(&place_of(anchor.node)) {
                Some(&place) => {
                    places[place].1.push(anchor.node);
                    places[place].2 |= anchor.joined;
                }
                None => {
                    index.insert(place_of(anchor.node), places.len());
                    places.push((anchor.at, vec![anchor.node], anchor.joined));
                }
            }
        }
        // The place of the first terminal is the root of the tree. **The places
        // joined already ([`Terminal::joined`]) are one place together**: reaching any
        // of them settles them all, and all enter the tree at once, so what is left
        // after that goes to the nearest of them.
        //
        // They are not where the search starts. The first terminal is a pin, and the
        // way out of a pin boxed in by its neighbours is found from the pin: the
        // cells around it are open to a path that begins there, not to one arriving.
        let together: Vec<usize> = places
            .iter()
            .filter(|(_, _, joined)| *joined)
            .flat_map(|(_, nodes, _)| nodes.iter().copied())
            .collect();
        let joined_at = places
            .iter()
            .find(|(_, _, joined)| *joined)
            .map(|(at, _, _)| *at);
        let mut all: Vec<(Point, Vec<usize>)> = places
            .into_iter()
            .filter(|(_, _, joined)| !*joined)
            .map(|(at, nodes, _)| (at, nodes))
            .collect();
        if all.is_empty() {
            // Nothing but places joined already: there is nothing to lay
            return Ok(Solution {
                paths: Vec::new(),
                occupied: Vec::new(),
                anchors: plan.anchors.clone(),
                stranded: None,
            });
        }
        if let Some(at) = joined_at {
            all.push((at, together));
        }
        // **Which places reach which is found once.** It is decided by the obstacles,
        // which do not change between the iterations (congestion is a cost, not a
        // wall). A place that cannot be reached is found by searching the whole
        // board; doing that again in every iteration, for every place left of every
        // net with one walled-in pin, took longer than the routing.
        let key_of = |nodes: &[usize]| place_of(nodes[0]);
        let known = plan.parts.borrow().clone();
        let queue: Vec<Vec<(Point, Vec<usize>)>> = match &known {
            Some(parts) => parts
                .iter()
                .map(|part| {
                    all.iter()
                        .filter(|(_, nodes)| part.contains(&key_of(nodes)))
                        .cloned()
                        .collect()
                })
                .collect(),
            None => vec![all],
        };
        let mut parts: Parts = Vec::new();
        let mut paths: Vec<Vec<usize>> = Vec::new();
        // Why a part of the net could not be joined to the rest, if one could not
        let mut stranded: Option<NetFailure> = queue.get(1).and_then(|part| {
            Some(NetFailure::Unreachable {
                from: first.at,
                to: part.first()?.0,
            })
        });
        // The holes of this net: those on the board, and the vias of the paths found
        // so far
        let mut holes = plan.holes.clone();
        let spacing = self.options.hole_spacing;

        for mut remaining in queue {
            if remaining.is_empty() {
                continue;
            }
            let (_, nodes) = remaining.remove(0);
            let mut part = vec![key_of(&nodes)];
            let mut tree = nodes;
            while !remaining.is_empty() {
                search.keep_from_holes(if spacing > Nm::ZERO {
                    holes.clone()
                } else {
                    Vec::new()
                });
                let targets: Vec<usize> = remaining
                    .iter()
                    .flat_map(|(_, nodes)| nodes.iter().copied())
                    .collect();
                // Search only around the terminals first. If nothing is found, route again over the whole board.
                let near = Window::around(
                    tree.iter()
                        .chain(&targets)
                        .map(|&node| {
                            let (col, row, _) = self.grid.split(node);
                            (col, row)
                        })
                        .collect::<Vec<_>>(),
                    WINDOW_MARGIN.saturating_mul(iteration),
                );
                let mut path = None;
                for window in [near, Window::UNBOUNDED] {
                    path = search.find(
                        &self.grid,
                        &self.cost,
                        congestion,
                        plan.id,
                        &tree,
                        &targets,
                        via_sites,
                        self.options.via_keepout,
                        window,
                        penalty,
                        EXPANSION_LIMIT,
                    );
                    if path.is_some() {
                        break;
                    }
                }
                if path.is_none() && std::env::var_os("CW_ROUTE_TRACE").is_some() {
                    eprintln!(
                        "    net {}: {} paths laid, tree of {} cells, left to reach: {:?}",
                        plan.id,
                        paths.len(),
                        tree.len(),
                        remaining
                            .iter()
                            .map(|(at, nodes)| (*at, nodes.len()))
                            .collect::<Vec<_>>()
                    );
                }
                let Some(path) = path else {
                    // **What was joined so far is kept.** One pin walled in by its
                    // neighbours used to cost the whole net: a supply of twenty pins was
                    // left with none of them joined, for the one that could not be.
                    //
                    // Nothing that is left can be reached from the tree. The places left
                    // may still reach each other, so the next of them starts a tree of
                    // its own; the net is reported as not routed all the same.
                    stranded.get_or_insert(NetFailure::Unreachable {
                        from: first.at,
                        to: remaining[0].0,
                    });
                    parts.push(std::mem::take(&mut part));
                    let (_, nodes) = remaining.remove(0);
                    part.push(key_of(&nodes));
                    tree = nodes;
                    continue;
                };
                let reached = *path.last().expect("the path is not empty");
                // The place that was reached is settled. Its nodes, front and back, enter the tree together.
                let done = remaining
                    .iter()
                    .position(|(_, nodes)| nodes.contains(&reached))
                    .expect("the node reached is one of the targets");
                let (_, nodes) = remaining.remove(done);
                part.push(key_of(&nodes));
                tree.extend(nodes);
                tree.extend(path.iter().copied());
                for pair in path.windows(2) {
                    if self.grid.layer_of(pair[0]) != self.grid.layer_of(pair[1]) {
                        holes.push((self.grid.position(pair[1]), spacing));
                    }
                }
                paths.push(path);
            }
            parts.push(part);
        }
        if known.is_none() {
            *plan.parts.borrow_mut() = Some(parts);
        }

        if let Some(failure) = &stranded
            && paths.is_empty()
        {
            return Err(failure.clone());
        }
        let occupied = self.occupied_cells(&paths);
        Ok(Solution {
            paths,
            occupied,
            anchors: plan.anchors.clone(),
            stranded,
        })
    }

    /// The cells a path occupies.
    ///
    /// # A diagonal step also takes the shoulder cells
    ///
    /// Counting one track per cell is not enough. A track that moves diagonally
    /// **grazes the corners** of the adjacent cells, so its distance to a track running
    /// right beside it shrinks to `pitch / √2` (0.707 times the pitch). The pitch is taken
    /// as exactly "width + clearance", so this is a clearance violation.
    ///
    /// So for a diagonal step, the two cells touching the corner it passes through
    /// (the shoulders) also count as used by this net. That way the collision surfaces as
    /// contention, and PathFinder pulls the tracks apart.
    ///
    /// # A through via takes every layer
    ///
    /// If a via is counted on one layer only, other nets think the cell is "free" and pass
    /// right over the via. The board has through holes, so in reality they cannot pass.
    fn occupied_cells(&self, paths: &[Vec<usize>]) -> Vec<usize> {
        let plane = self.grid.plane();
        let layers = self.grid.layers().len();
        let footprint = self.grid.via_footprint(self.options.via_keepout);
        let mut cells = Vec::new();
        for path in paths {
            for pair in path.windows(2) {
                let (col_a, row_a, layer_a) = self.grid.split(pair[0]);
                let (col_b, row_b, layer_b) = self.grid.split(pair[1]);
                if layer_a == layer_b && col_a != col_b && row_a != row_b {
                    // A diagonal step. The two cells touching the corner count as used too.
                    for (col, row) in [(col_b, row_a), (col_a, row_b)] {
                        if let Some(node) = self.grid.node(col, row, layer_a) {
                            cells.push(node);
                        }
                    }
                }
                if layer_a != layer_b {
                    // A via's land is larger than a cell. This net occupies the surroundings too.
                    // It is a through via, so on every layer.
                    for &(dx, dy) in &footprint {
                        let (Some(col), Some(row)) =
                            (col_a.checked_add_signed(dx), row_a.checked_add_signed(dy))
                        else {
                            continue;
                        };
                        for layer in 0..layers {
                            if let Some(node) = self.grid.node(col, row, layer) {
                                cells.push(layer * plane + node % plane);
                            }
                        }
                    }
                }
            }
            cells.extend(path.iter().copied());
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    /// Turns the sequence of cells into the shape of tracks and vias.
    fn finish(&self, net: &NetToRoute, solution: &Solution) -> RoutedNet {
        let mut tracks = Vec::new();
        let mut vias = Vec::new();
        // The points that connect a terminal's cell to the real coordinates of the pad.
        // **Ending at a point rounded to the grid makes a track that does not reach the pad.**
        let tail_at = |node: usize| -> Option<Vec<Point>> {
            let anchor = solution.anchors.iter().find(|anchor| anchor.node == node)?;
            Some(vec![anchor.at])
        };

        for path in &solution.paths {
            let mut run: Vec<Point> = Vec::new();
            let mut layer = self.grid.layer_of(path[0]);
            // Start from the real coordinates of the terminal. If there is an escape path, follow it too.
            if let Some(tail) = tail_at(path[0]) {
                run.extend(tail.into_iter().rev());
            }
            for (position, &node) in path.iter().enumerate() {
                let node_layer = self.grid.layer_of(node);
                if node_layer != layer {
                    let at = self.grid.position(node);
                    if run.len() >= 2 {
                        tracks.push(ProposedTrack {
                            points: simplify(std::mem::take(&mut run)),
                            width: net.width,
                            layer,
                        });
                    } else {
                        run.clear();
                    }
                    // **One hole, one via.** A later path of the net that changes
                    // layer where an earlier one did uses the same hole
                    if !vias.iter().any(|via: &ProposedVia| via.at == at) {
                        vias.push(ProposedVia {
                            at,
                            from: layer,
                            to: node_layer,
                        });
                    }
                    layer = node_layer;
                    run.push(at);
                    continue;
                }
                let at = self.grid.position(node);
                if position + 1 == path.len()
                    && let Some(tail) = tail_at(node)
                {
                    run.push(at);
                    run.extend(tail);
                    continue;
                }
                run.push(at);
            }
            if run.len() >= 2 {
                tracks.push(ProposedTrack {
                    points: simplify(run),
                    width: net.width,
                    layer,
                });
            }
        }

        RoutedNet {
            net: net.net,
            tracks,
            vias,
        }
    }
}

#[derive(Debug, Clone)]
struct Anchor {
    /// The cell where the search starts.
    node: usize,
    /// The real coordinates of the terminal. **Ending at a point rounded to the grid does not reach the pad.**
    at: Point,
    /// [`Terminal::joined`].
    joined: bool,
}

#[derive(Debug)]
struct NetPlan {
    id: u32,
    anchors: Vec<Anchor>,
    holes: Vec<(Point, Nm)>,
    /// The places of the net, in the parts that can be joined: learnt the first time
    /// the net is searched ([`AutoRouter::solve`]).
    parts: std::cell::RefCell<Option<Parts>>,
}

/// The places of a net (column and row of each), grouped by what can reach what.
type Parts = Vec<Vec<(usize, usize)>>;

/// How many iterations may pass without the best state getting better before the
/// negotiation is taken to have stalled ([`AutoRouter::route`]).
///
/// Generous on purpose: the count does not fall monotonically, and a board that needs
/// a hundred iterations gets its better state every few of them.
const STALLED_AFTER: usize = 50;

/// The state at one iteration. Compared by "number of contested cells, number of nets not routed".
type Snapshot = (
    (usize, usize),
    Vec<Option<Solution>>,
    Vec<Option<NetFailure>>,
);

#[derive(Debug, Clone)]
struct Solution {
    paths: Vec<Vec<usize>>,
    occupied: Vec<usize>,
    /// The attachment of each terminal. Used to connect through to the pad when writing out.
    anchors: Vec<Anchor>,
    /// Why a part of the net is not joined to the rest. **The net is not routed**,
    /// but the copper of what was joined is written out.
    stranded: Option<NetFailure>,
}

/// The area where a track of width `width` can be placed and still **not stick out of the pad copper**.
///
/// A track running over the pad copper is exempt from the clearance: copper is already
/// there, so the track adds none. But the exemption is only valid when it **does not stick out**.
/// With its centre on the edge of the pad, a track goes outside by half its width
/// and gets too close to the neighbouring pad.
///
/// When the pad is narrower than the track, it is not shrunk. Shrinking would remove the
/// exempt cells and the pad could no longer be attached to (the overhang is capped by how
/// small the pad is).
fn safe_inside(pad: Aabb, width: Nm) -> Aabb {
    let half = width / 2;
    let fits = |low: Nm, high: Nm| -> (Nm, Nm) {
        if high - low > width {
            (low + half, high - half)
        } else {
            (low, high)
        }
    };
    let (min_x, max_x) = fits(pad.min().x, pad.max().x);
    let (min_y, max_y) = fits(pad.min().y, pad.max().y);
    Aabb::from_corners(Point::new(min_x, min_y), Point::new(max_x, max_y))
}

/// Merges points that continue in the same direction.
///
/// The grid search returns a sequence of points one cell apart, which as it stands is a
/// polyline of 200 points. The straight parts are made one segment each, so that a person
/// can look at it and edit it.
fn simplify(points: Vec<Point>) -> Vec<Point> {
    if points.len() < 3 {
        return points;
    }
    let mut out = vec![points[0]];
    for window in points.windows(3) {
        if !copperweft_geom::orient2d(window[0], window[1], window[2]).is_collinear() {
            out.push(window[1]);
        }
    }
    out.push(*points.last().expect("not empty"));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Contour, Polygon};
    use copperweft_model::{Net, Netlist};

    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn nets(count: usize) -> Vec<NetId> {
        let mut netlist = Netlist::default();
        (0..count)
            .map(|index| netlist.add(Net::new(format!("N{index}"))))
            .collect()
    }

    fn two_layer_grid() -> RouteGrid {
        RouteGrid::covering(
            Aabb::from_corners(p("0", "0"), p("20", "20")),
            mm("0.25").unwrap(),
            vec![
                LayerPlan::new(CopperLayer(0), Preferred::Horizontal),
                LayerPlan::new(CopperLayer(3), Preferred::Vertical),
            ],
        )
        .expect("grid")
    }

    fn terminal(x: &str, y: &str, layer: CopperLayer) -> Terminal {
        Terminal::around(p(x, y), layer, mm("0.12").unwrap())
    }

    #[test]
    fn a_two_pin_net_is_routed() {
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.routed.len(), 1);
        assert_eq!(report.via_count(), 0, "same layer, so no via is needed");
        assert!(report.is_complete());

        let track = &report.routed[0].tracks[0];
        // It reaches from the real coordinates of one terminal to those of the other.
        assert_eq!(track.points.first(), Some(&p("2", "10")));
        assert_eq!(track.points.last(), Some(&p("18", "10")));
        assert_eq!(
            track.points.len(),
            2,
            "two points are enough for a straight line"
        );
    }

    #[test]
    fn a_net_spanning_layers_gets_a_via() {
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(3)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.via_count(), 1);
        let via = report.routed[0].vias[0];
        assert_eq!(via.from, CopperLayer(0));
        assert_eq!(via.to, CopperLayer(3));
    }

    #[test]
    fn a_three_pin_net_becomes_a_tree_not_a_chain() {
        let ids = nets(1);
        // Arranged in a T. Daisy-chaining 1→2→3 would be a detour in this arrangement.
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(0)),
                terminal("10", "18", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let length = report.routed[0].length();
        // A daisy chain (2,10)→(18,10)→(10,18) is at least 16 + 11.3 = 27.3mm.
        // A tree needs only about 16 + 8 = 24mm.
        assert!(length < mm("26").unwrap(), "it is a daisy chain: {length}");
    }

    /// **Terminals joined already are where the others arrive, not something to
    /// connect.** Two vias of a supply net 16mm apart stand in the same plane; a pin
    /// beside one of them goes to that one, and no track is laid between the two.
    #[test]
    fn a_pin_goes_to_the_nearest_of_the_terminals_joined_already() {
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)).joined(),
                terminal("18", "10", CopperLayer(0)).joined(),
                terminal("17", "12", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let length = report.routed[0].length();
        assert!(
            length < mm("3").unwrap(),
            "the joined terminals were connected to each other: {length}"
        );
    }

    /// A joined terminal the grid cannot reach is left out; the net does not fail
    /// for it.
    #[test]
    fn a_joined_terminal_that_is_walled_in_does_not_fail_the_net() {
        let mut grid = two_layer_grid();
        let wall = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("1", "9"),
            p("3", "11"),
        )));
        let forbidden = Forbidden::new(vec![wall]);
        grid.block_from(0, &forbidden);
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("17", "12", CopperLayer(0)),
                terminal("2", "10", CopperLayer(0)).joined(),
                terminal("18", "10", CopperLayer(0)).joined(),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(report.routed[0].length() < mm("3").unwrap());
    }

    /// One terminal behind a wall: the net is reported as not routed, and the
    /// terminals on this side of the wall are joined all the same.
    #[test]
    fn what_can_be_joined_is_joined_when_one_terminal_cannot_be_reached() {
        let mut grid = two_layer_grid();
        let wall = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("13", "-1"),
            p("15", "21"),
        )));
        let forbidden = Forbidden::new(vec![wall]);
        grid.block_from(0, &forbidden);
        grid.block_from(1, &forbidden);
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(0)),
                terminal("8", "10", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert!(
            matches!(report.failed[..], [(_, NetFailure::Unreachable { .. })]),
            "{:?}",
            report.failed
        );
        let length = report.routed[0].length();
        assert!(
            length >= mm("6").unwrap() && length < mm("8").unwrap(),
            "the two terminals before the wall are not joined: {length}"
        );
    }

    #[test]
    fn an_obstacle_is_routed_around() {
        let mut grid = two_layer_grid();
        let wall = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("9", "0"),
            p("11", "17"),
        )));
        let forbidden = Forbidden::new(vec![wall]);
        grid.block_from(0, &forbidden);
        grid.block_from(1, &forbidden);

        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        // It goes around above the wall, so y goes above 17.
        let top = report.routed[0]
            .tracks
            .iter()
            .flat_map(|track| track.points.iter())
            .map(|point| point.y)
            .max()
            .expect("points");
        assert!(top >= mm("17").unwrap(), "it goes through the wall: {top}");
    }

    /// **A track the person routed is only ever passed in as an obstacle.**
    ///
    /// The autorouter has no means of rewriting the board; its only input is "places that
    /// cannot be passed". That the person's intent is not broken is guaranteed by the
    /// structure, not by a check.
    #[test]
    fn human_copper_is_only_ever_an_obstacle() {
        let mut grid = two_layer_grid();
        // Suppose an RF track the person routed runs straight across.
        let human = copperweft_geom::stroke_open(
            &[p("0", "10"), p("20", "10")],
            mm("0.5").unwrap(),
            copperweft_geom::CapStyle::Round,
        );
        let forbidden = Forbidden::new(human);
        grid.block_from(0, &forbidden);
        grid.block_from(1, &forbidden);

        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("5", "5", CopperLayer(0)),
                terminal("15", "15", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        // The person's track splits the board, so it honestly reports that it cannot reach.
        // **It does not cross the person's track just because there is no way around.**
        assert!(
            report.routed.is_empty(),
            "it crosses a track the person routed: {:?}",
            report.routed
        );
        assert!(matches!(
            report.failed.as_slice(),
            [(_, NetFailure::Unreachable { .. })]
        ));
    }

    /// Puts up a wall at x=10 and opens gaps at the given heights **on layer 0 only**.
    ///
    /// Layer 1 is blocked completely. With the same gaps open on both layers, one more net
    /// could get through by changing layers with a via, and it would not be an experiment
    /// about a bottleneck (that is correct behaviour for a board, so it is the experiment
    /// that is adjusted).
    fn grid_walled_at_x10(gaps: &[&str]) -> RouteGrid {
        let mut grid = two_layer_grid();
        let solid = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("9.9", "0"),
            p("10.1", "20"),
        )));
        grid.block_from(1, &Forbidden::new(vec![solid]));

        // Open gaps of 0.3mm, which one cell (0.25mm) just fits into.
        let mut edges = vec![mm("0").unwrap()];
        for gap in gaps {
            let center = mm(gap).unwrap();
            edges.push(center - mm("0.15").unwrap());
            edges.push(center + mm("0.15").unwrap());
        }
        edges.push(mm("20").unwrap());
        let pieces: Vec<Polygon> = edges
            .chunks(2)
            .map(|pair| {
                Polygon::new(Contour::from_aabb(Aabb::from_corners(
                    Point::new(mm("9.9").unwrap(), pair[0]),
                    Point::new(mm("10.1").unwrap(), pair[1]),
                )))
            })
            .collect();
        grid.block_from(0, &Forbidden::new(pieces));
        grid
    }

    /// ★ If the gap has room for one net only, the result is **not returned overlapping**. One of the nets is reported as not routed.
    ///
    /// A solution with contention left in it once the iterations are used up is not
    /// "routed": overlapping cells are a short circuit on the manufactured board.
    #[test]
    fn nets_that_cannot_both_fit_are_not_returned_overlapping() {
        let ids = nets(2);
        let request: Vec<NetToRoute> = ids
            .iter()
            .zip(["4.5", "5.5"])
            .map(|(id, y)| {
                NetToRoute::new(
                    *id,
                    vec![
                        terminal("2", y, CopperLayer(0)),
                        terminal("18", y, CopperLayer(0)),
                    ],
                    mm("0.1").unwrap(),
                )
            })
            .collect();
        // The only gap is the one at y=5.
        let report = AutoRouter::new(grid_walled_at_x10(&["5"]), RouteCost::default())
            .with_options(AutoRouteOptions {
                max_iterations: 20,
                ..AutoRouteOptions::default()
            })
            .route(&request);
        assert_eq!(report.routed.len(), 1, "{:?}", report.failed);
        assert_eq!(report.overused, 0, "returned with contention left in");
        assert!(
            matches!(
                report.failed.as_slice(),
                [(_, NetFailure::Congested { .. })]
            ),
            "{:?}",
            report.failed
        );
    }

    /// ★ A settled net is not dragged into the contention of other nets and moved.
    ///
    /// The third net only runs along the bottom edge of the board and has nothing to do
    /// with the contention for the gap. Back when everything was rerouted every time, even
    /// unrelated nets were moved by the congestion cost, created new contention where they
    /// moved to, and it did not converge.
    #[test]
    fn a_settled_net_is_left_alone_while_others_negotiate() {
        let ids = nets(3);
        let mut request: Vec<NetToRoute> = ids[..2]
            .iter()
            .zip(["4.5", "5.5"])
            .map(|(id, y)| {
                NetToRoute::new(
                    *id,
                    vec![
                        terminal("2", y, CopperLayer(0)),
                        terminal("18", y, CopperLayer(0)),
                    ],
                    mm("0.1").unwrap(),
                )
            })
            .collect();
        request.push(NetToRoute::new(
            ids[2],
            vec![
                terminal("2", "1", CopperLayer(0)),
                terminal("8", "1", CopperLayer(0)),
            ],
            mm("0.1").unwrap(),
        ));
        let report =
            AutoRouter::new(grid_walled_at_x10(&["5", "15"]), RouteCost::default()).route(&request);
        assert!(report.is_complete(), "{:?}", report.failed);
        let bystander = report
            .routed
            .iter()
            .find(|routed| routed.net == ids[2])
            .expect("the third net");
        // 6mm straight. It was not dragged in and sent on a detour.
        assert!(
            bystander.length() < mm("6.5").unwrap(),
            "an unrelated net moved: {}",
            bystander.length()
        );
    }

    /// What PathFinder is for.
    ///
    /// For both nets the shortest way is through the gap at y=5. But it has room for one.
    /// Routed simply in order, the one that comes later **can no longer be routed**.
    /// As the price of congestion rises, one of them yields to y=15 of its own accord.
    #[test]
    fn negotiated_congestion_separates_nets_that_want_the_same_corridor() {
        let ids = nets(2);
        let request = vec![
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("5", "5", CopperLayer(0)),
                    terminal("15", "5", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
            NetToRoute::new(
                ids[1],
                vec![
                    terminal("5", "5.5", CopperLayer(0)),
                    terminal("15", "5.5", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
        ];
        let grid = grid_walled_at_x10(&["5", "15"]);
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(
            report.overused, 0,
            "it ended with the two nets still contending for the same cells"
        );
        assert!(
            report.iterations > 1,
            "if it is solved in the first iteration, the test does not show what it is meant to"
        );

        // One of them has yielded to the far gap.
        let reached_far_gap = report.routed.iter().any(|routed| {
            routed
                .tracks
                .iter()
                .flat_map(|track| track.points.iter())
                .any(|point| point.y > mm("14").unwrap())
        });
        assert!(
            reached_far_gap,
            "it claims to be solved without either net yielding"
        );
    }

    /// If there is only one gap, it **honestly reports that one net cannot be routed**.
    /// It does not force an overlap and say "done".
    #[test]
    fn a_single_corridor_shared_by_two_nets_is_reported_not_faked() {
        let grid = grid_walled_at_x10(&["5"]);
        let ids = nets(2);
        let request = vec![
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("5", "5", CopperLayer(0)),
                    terminal("15", "5", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
            NetToRoute::new(
                ids[1],
                vec![
                    terminal("5", "5.5", CopperLayer(0)),
                    terminal("15", "5.5", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
        ];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert!(
            !report.is_complete(),
            "it says complete while still overlapping"
        );
        assert!(
            report.overused > 0 || !report.failed.is_empty(),
            "the result does not show that it cannot be solved"
        );
    }

    #[test]
    fn a_blocked_net_is_reported_without_stopping_the_others() {
        let mut grid = two_layer_grid();
        let wall = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("9", "0"),
            p("11", "20"),
        )));
        let forbidden = Forbidden::new(vec![wall]);
        grid.block_from(0, &forbidden);
        grid.block_from(1, &forbidden);

        let ids = nets(2);
        let request = vec![
            // Crosses the wall, so it cannot be routed.
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("2", "10", CopperLayer(0)),
                    terminal("18", "10", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
            // Both ends on the near side of the wall. This one can be routed.
            NetToRoute::new(
                ids[1],
                vec![
                    terminal("2", "5", CopperLayer(0)),
                    terminal("2", "15", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
        ];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert_eq!(report.routed.len(), 1);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, ids[0]);
        assert!((report.completion() - 0.5).abs() < 1e-9);
        assert!(!report.is_complete());
    }

    #[test]
    fn a_one_pin_net_is_rejected_not_silently_dropped() {
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![terminal("2", "10", CopperLayer(0))],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert_eq!(report.failed, vec![(ids[0], NetFailure::TooFewTerminals)]);
    }

    #[test]
    fn a_terminal_on_a_layer_we_do_not_route_is_reported() {
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(1)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert_eq!(
            report.failed,
            vec![(ids[0], NetFailure::UnknownLayer(CopperLayer(1)))]
        );
    }

    /// A pad opens only for its own net.
    ///
    /// On a board where the only gap is occupied by another net's pad, check that the net
    /// that wants to pass through **reports that it cannot reach, without cutting through the pad**.
    #[test]
    fn a_route_never_cuts_through_another_nets_pad() {
        // The wall at x=10. The only gap is the one cell at y=5.
        let grid = grid_walled_at_x10(&["5"]);
        let ids = nets(2);
        let request = vec![
            // The net that occupies the only gap with a pad. It is prepared first, so its reservation comes first too.
            NetToRoute::new(
                ids[0],
                vec![
                    Terminal::around(p("10", "5"), CopperLayer(0), mm("0.12").unwrap()),
                    Terminal::around(p("11", "5"), CopperLayer(0), mm("0.12").unwrap()),
                ],
                mm("0.1").unwrap(),
            ),
            // The net that wants to pass through the gap.
            NetToRoute::new(
                ids[1],
                vec![
                    terminal("5", "5", CopperLayer(0)),
                    terminal("15", "5", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
        ];
        let report = AutoRouter::new(grid, RouteCost::default()).route(&request);
        assert!(
            report.failed.iter().any(|(net, failure)| *net == ids[1]
                && matches!(failure, NetFailure::Unreachable { .. })),
            "it passes through by cutting through another net's pad: {:?}",
            report.routed
        );
    }

    #[test]
    fn a_through_via_blocks_every_layer() {
        let ids = nets(2);
        let request = vec![
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("10", "5", CopperLayer(0)),
                    terminal("10", "15", CopperLayer(3)),
                ],
                mm("0.1").unwrap(),
            ),
            NetToRoute::new(
                ids[1],
                vec![
                    terminal("2", "10", CopperLayer(0)),
                    terminal("18", "10", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
        ];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.overused, 0, "another net passes right over the via");
    }

    #[test]
    fn routing_is_deterministic() {
        let ids = nets(3);
        let request = vec![
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("2", "3", CopperLayer(0)),
                    terminal("17", "8", CopperLayer(3)),
                ],
                mm("0.1").unwrap(),
            ),
            NetToRoute::new(
                ids[1],
                vec![
                    terminal("3", "12", CopperLayer(0)),
                    terminal("16", "4", CopperLayer(0)),
                    terminal("9", "18", CopperLayer(3)),
                ],
                mm("0.1").unwrap(),
            ),
            NetToRoute::new(
                ids[2],
                vec![
                    terminal("6", "6", CopperLayer(3)),
                    terminal("14", "14", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            ),
        ];
        let first = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        let second = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert_eq!(first, second);
    }

    #[test]
    fn the_result_carries_no_board_objects() {
        // Shows in the types that these are "things not yet on the board".
        // Creating a Track / Via is the person's decision, made through copperweft-edit.
        let ids = nets(1);
        let request = vec![NetToRoute::new(
            ids[0],
            vec![
                terminal("2", "10", CopperLayer(0)),
                terminal("18", "10", CopperLayer(3)),
            ],
            mm("0.1").unwrap(),
        )];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        let routed = &report.routed[0];
        assert!(routed.length() > Nm::ZERO);
        assert!(!routed.tracks.is_empty());
        assert!(!routed.vias.is_empty());
    }

    /// **The grid pitch must be at least "track width + clearance".**
    ///
    /// Adjacent cells are used by different nets, so the pitch is exactly the
    /// centre-to-centre distance of the tracks. A grid that is too fine silently mass-produces
    /// "clearance violations without any overlap".
    #[test]
    fn too_fine_a_pitch_is_refused_instead_of_producing_violations() {
        assert_eq!(
            RouteGrid::required_pitch(mm("0.1").unwrap(), mm("0.15").unwrap()),
            mm("0.25").unwrap()
        );
        let ids = nets(1);
        let request = vec![
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("2", "10", CopperLayer(0)),
                    terminal("18", "10", CopperLayer(0)),
                ],
                mm("0.15").unwrap(),
            )
            .with_clearance(mm("0.15").unwrap()),
        ];
        // A pitch of 0.25 is short of 0.15 + 0.15 = 0.30.
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(matches!(
            report.failed.as_slice(),
            [(_, NetFailure::PitchTooFine { .. })]
        ));
    }

    #[test]
    fn a_pitch_that_exactly_meets_the_requirement_is_accepted() {
        let ids = nets(1);
        let request = vec![
            NetToRoute::new(
                ids[0],
                vec![
                    terminal("2", "10", CopperLayer(0)),
                    terminal("18", "10", CopperLayer(0)),
                ],
                mm("0.1").unwrap(),
            )
            .with_clearance(mm("0.15").unwrap()),
        ];
        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// **Where no via may go, none goes, the net's own pad included.**
    #[test]
    fn no_via_is_placed_where_vias_are_forbidden() {
        let mut grid = two_layer_grid();
        let square = Polygon::new(copperweft_geom::Contour::from_aabb(Aabb::from_corners(
            p("9", "9"),
            p("11", "11"),
        )));
        grid.forbid_vias(&Forbidden::new(vec![square]));
        let sites = grid.via_sites(mm("0.45").unwrap());
        let inside = grid.nearest(p("10", "10"), 0).expect("node");
        let outside = grid.nearest(p("5", "5"), 0).expect("node");
        assert!(!sites[inside], "a via is allowed inside the forbidden area");
        assert!(sites[outside], "a via is refused on open board");
        let footprint = grid.via_footprint(mm("0.45").unwrap());
        assert!(!grid.via_room_in(inside, 0, &footprint));
    }

    /// A via's land is larger than a cell. Placing it after looking at one cell only makes it collide with its neighbour.
    #[test]
    fn a_via_needs_room_for_its_land_not_just_one_cell() {
        // A board with just one column open. The via land (0.45mm) does not fit in one column.
        let mut grid = two_layer_grid();
        for col in 0..grid.cols() {
            for row in 0..grid.rows() {
                if col != 40 {
                    for layer in 0..2 {
                        grid.block_node(grid.node(col, row, layer).expect("node"));
                    }
                }
            }
        }
        let sites = grid.via_sites(mm("0.45").unwrap());
        assert!(
            sites.iter().all(|allowed| !allowed),
            "only one column is open, yet a via is said to fit"
        );

        // With plenty of open space it can be placed.
        let open = two_layer_grid();
        let sites = open.via_sites(mm("0.45").unwrap());
        assert!(
            sites[60 * open.cols() + 40],
            "a via cannot be placed on an open board"
        );
        // At the edge the land would stick out, so it cannot be placed.
        assert!(
            !sites[0],
            "it tries to place a via at the corner of the board"
        );
    }

    /// The space between two pads whose clearance areas overlap is given to neither net.
    #[test]
    fn overlapping_pad_clearances_are_given_to_no_one() {
        let mut grid = two_layer_grid();
        let pad = |x: &str| Aabb::from_corners(p(x, "9.9"), p(x, "10.1"));
        grid.claim(0, pad("10").inflated(mm("0.3").unwrap()), 1);
        grid.claim(0, pad("10.4").inflated(mm("0.3").unwrap()), 2);
        // The position where the two clearance areas overlap.
        let node = grid.nearest(p("10.2", "10"), 0).expect("node");
        assert!(!grid.is_passable(node, 1));
        assert!(!grid.is_passable(node, 2));
        assert!(grid.is_blocked(node));
    }

    /// The pad copper itself has a unique owner. It is never contested.
    #[test]
    fn pad_copper_always_belongs_to_its_own_net() {
        let mut grid = two_layer_grid();
        let area = Aabb::from_corners(p("9.9", "9.9"), p("10.1", "10.1"));
        // Even when the clearance area of a neighbouring net covers it.
        grid.claim(0, area.inflated(mm("0.5").unwrap()), 2);
        grid.claim(0, area.inflated(mm("0.3").unwrap()), 1);
        grid.own(0, area, 1);
        let node = grid.nearest(p("10", "10"), 0).expect("node");
        assert!(grid.is_passable(node, 1), "cannot attach to its own pad");
        assert!(!grid.is_passable(node, 2));
    }

    /// **The most important promise of this layer.**
    ///
    /// If `is_complete()` is true, the tracks that come out really do satisfy the clearance.
    /// That the construction of the grid (blocking whole cells, a pitch of width + clearance,
    /// leaving room for the land of a via) works is checked **by a geometric calculation**
    /// that has nothing to do with the grid.
    #[test]
    fn a_complete_result_really_satisfies_clearance() {
        let clearance = mm("0.15").unwrap();
        let width = mm("0.1").unwrap();
        let ids = nets(6);
        // An arrangement where the nets cross each other. It cannot be solved without changing layers or going around.
        let places = [
            [("2", "2"), ("18", "18")],
            [("2", "18"), ("18", "2")],
            [("10", "1"), ("10", "19")],
            [("1", "10"), ("19", "10")],
            [("5", "6"), ("15", "14")],
            [("5", "14"), ("15", "6")],
        ];
        let layers = [CopperLayer(0), CopperLayer(3)];
        let request: Vec<NetToRoute> = places
            .iter()
            .enumerate()
            .map(|(index, ends)| {
                NetToRoute::new(
                    ids[index],
                    ends.iter()
                        .enumerate()
                        .map(|(end, (x, y))| {
                            Terminal::around(
                                p(x, y),
                                layers[(index + end) % 2],
                                mm("0.12").unwrap(),
                            )
                        })
                        .collect(),
                    width,
                )
                .with_clearance(clearance)
            })
            .collect();

        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(
            report.is_complete(),
            "{} contested cells remain",
            report.overused
        );

        // Are the tracks of different nets at least width + clearance apart, centre line to centre line?
        let required = width + clearance;
        for (first, left) in report.routed.iter().enumerate() {
            for right in report.routed.iter().skip(first + 1) {
                for a in &left.tracks {
                    for b in &right.tracks {
                        if a.layer != b.layer {
                            continue;
                        }
                        for pair_a in a.points.windows(2) {
                            for pair_b in b.points.windows(2) {
                                let sa = Segment::new(pair_a[0], pair_a[1]);
                                let sb = Segment::new(pair_b[0], pair_b[1]);
                                assert!(
                                    !sa.violates_clearance(sb, required),
                                    "the tracks of {} and {} are too close: {sa:?} / {sb:?}",
                                    left.net,
                                    right.net
                                );
                            }
                        }
                    }
                }
                // The vias, too, are far enough apart that their lands do not overlap.
                for via_a in &left.vias {
                    for via_b in &right.vias {
                        assert!(
                            via_a.at.distance(via_b.at) >= mm("0.45").unwrap(),
                            "the vias overlap: {} / {}",
                            via_a.at,
                            via_b.at
                        );
                    }
                }
            }
        }
    }

    /// **A track does not come close to another net's pad either.**
    ///
    /// Checking tracks against tracks is not enough. A pad is protected only on the side
    /// that passed it in as a terminal, so if any protection is missing a track grazes the
    /// side of the pad.
    #[test]
    fn a_complete_result_keeps_away_from_other_nets_pads() {
        let clearance = mm("0.15").unwrap();
        let width = mm("0.1").unwrap();
        let pad_radius = mm("0.3").unwrap();
        let ids = nets(6);
        // Pack the pads densely. An arrangement that is certain to catch any missing protection.
        let places = [
            [("4", "4"), ("16", "16")],
            [("5.5", "4"), ("16", "14.5")],
            [("4", "5.5"), ("14.5", "16")],
            [("7", "4"), ("16", "11.5")],
            [("4", "7"), ("11.5", "16")],
            [("8.5", "4"), ("16", "10")],
        ];
        let request: Vec<NetToRoute> = places
            .iter()
            .enumerate()
            .map(|(index, ends)| {
                NetToRoute::new(
                    ids[index],
                    ends.iter()
                        .map(|(x, y)| {
                            Terminal::new(
                                p(x, y),
                                CopperLayer(0),
                                Aabb::from_corners(
                                    Point::new(p(x, y).x - pad_radius, p(x, y).y - pad_radius),
                                    Point::new(p(x, y).x + pad_radius, p(x, y).y + pad_radius),
                                ),
                                clearance + width / 2,
                            )
                        })
                        .collect(),
                    width,
                )
                .with_clearance(clearance)
            })
            .collect();

        let report = AutoRouter::new(two_layer_grid(), RouteCost::default()).route(&request);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.overused, 0);

        // Every track is at least clearance + half the track width away from the pads of other nets.
        let required = clearance + width / 2;
        for routed in &report.routed {
            for track in &routed.tracks {
                for (index, other) in request.iter().enumerate() {
                    if other.net == routed.net {
                        continue;
                    }
                    for terminal in &other.terminals {
                        if terminal.layer != track.layer {
                            continue;
                        }
                        for pair in track.points.windows(2) {
                            let segment = Segment::new(pair[0], pair[1]);
                            let distance = distance_to_box(segment, terminal.pad);
                            assert!(
                                distance >= required,
                                "a track is too close to the pad {} of net {index}: {} < {required}",
                                terminal.at,
                                distance
                            );
                        }
                    }
                }
            }
        }
    }

    /// The distance from a segment to a rectangle: the smallest of the distances to the rectangle's 4 sides.
    fn distance_to_box(segment: Segment, area: Aabb) -> Nm {
        let corners = [
            Point::new(area.min().x, area.min().y),
            Point::new(area.max().x, area.min().y),
            Point::new(area.max().x, area.max().y),
            Point::new(area.min().x, area.max().y),
        ];
        (0..4)
            .map(|index| {
                let side = Segment::new(corners[index], corners[(index + 1) % 4]);
                // The distance between two segments can be approximated by the smallest of the
                // distances from each end to the other segment (exact if they do not cross).
                segment
                    .distance_to_point(side.start)
                    .min(segment.distance_to_point(side.end))
                    .min(side.distance_to_point(segment.start))
                    .min(side.distance_to_point(segment.end))
            })
            .min()
            .unwrap_or(Nm::ZERO)
    }

    #[test]
    fn simplify_collapses_a_straight_run() {
        let points = vec![p("0", "0"), p("1", "0"), p("2", "0"), p("3", "1")];
        assert_eq!(
            simplify(points),
            vec![p("0", "0"), p("2", "0"), p("3", "1")]
        );
    }

    #[test]
    fn simplify_keeps_short_paths_intact() {
        let points = vec![p("0", "0"), p("1", "1")];
        assert_eq!(simplify(points.clone()), points);
    }
}
