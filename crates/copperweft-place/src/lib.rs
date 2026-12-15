//! Auto-placement of components (DESIGN.md, "Placement").
//!
//! # What a person placed is not moved
//!
//! A `locked` component **never moves, not even once**. This is not a check
//! added afterwards: such components are structurally outside the set of
//! candidates to move. A component whose position carries meaning, such as an
//! RF component or a connector, cannot be moved by a well-meaning machine
//! (DESIGN.md, "Provenance and connectivity ownership").
//!
//! # What is minimised
//!
//! **HPWL** (the half-perimeter of the rectangle that encloses each net's
//! pins). The industry uses it widely as a lower bound on the real track
//! length. Measuring after routing would be far too slow, so we need to be
//! able to measure how good a placement is without routing.
//!
//! # The stages
//!
//! | Stage | What it does | Why |
//! |----|---------|------|
//! | 1. Attraction | Pulls each component towards the centroid of what it is connected to | Brings HPWL down roughly. Overlaps are ignored |
//! | 2. Spreading | Pushes overlaps apart and fits everything inside the board | This is where the placement first becomes physically valid |
//! | 3. Annealing | Tries moves, swaps and rotations, and also accepts a worsening with some probability | Gets out of the local optimum that 1 and 2 fell into |
//!
//! With attraction alone everything collapses into the centre; with annealing
//! alone the initial placement is so bad that it takes too long.
//!
//! # Determinism
//!
//! Annealing uses random numbers, but from **our own generator with a fixed
//! seed**. The same input always gives the same placement. If it did not, no
//! regression test could be written.

mod model;
mod sa;

use std::collections::BTreeMap;

use copperweft_geom::{Aabb, Point, Vec2};
use copperweft_model::NetId;
use copperweft_units::Nm;

pub use copperweft_model::Side;
pub use model::{Orientation, Part, Pin, Placement, clash, net_hpwl, overlap_depth};
pub use sa::Rng;

/// A placement request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceRequest {
    pub parts: Vec<Part>,
    /// The current position of each component. Same order as `parts`.
    pub placements: Vec<Placement>,
    /// The area components may be placed in.
    pub area: Aabb,
    /// The distance to keep from the board edge.
    pub edge_clearance: Nm,
    /// The spacing between components.
    pub part_clearance: Nm,
    /// Areas where no component may be placed (an antenna keepout, for example).
    pub keepouts: Vec<Aabb>,
}

impl PlaceRequest {
    pub fn new(parts: Vec<Part>, placements: Vec<Placement>, area: Aabb) -> Self {
        Self {
            parts,
            placements,
            area,
            edge_clearance: Nm::new(500_000),
            part_clearance: Nm::new(200_000),
            keepouts: Vec::new(),
        }
    }

    pub fn excluding(mut self, keepouts: impl IntoIterator<Item = Aabb>) -> Self {
        self.keepouts.extend(keepouts);
        self
    }

    /// The area components may be placed in (with the edge clearance taken off).
    pub fn usable(&self) -> Aabb {
        self.area.inflated(-self.edge_clearance)
    }
}

/// Placement settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceOptions {
    /// Number of attraction iterations.
    pub attract_rounds: usize,
    /// Upper limit on spreading iterations.
    pub spread_rounds: usize,
    /// Number of annealing trials.
    pub anneal_steps: usize,
    /// The random seed. **Unless it is changed, the result is always the same.**
    pub seed: u64,
    /// The penalty per 1nm of overlap. It has the same unit as HPWL, so the
    /// two can be added directly.
    pub overlap_weight: u32,
    /// Whether to try rotating components. Turn it off when the orientation
    /// should stay fixed, as with RF components or connectors.
    pub allow_rotation: bool,
    /// How many rings to widen the search by when looking for free space.
    pub settle_rings: usize,
    /// How many times the repair is repeated. Fixing one component moves its
    /// neighbours, so it runs a few times.
    pub settle_rounds: usize,
}

impl Default for PlaceOptions {
    fn default() -> Self {
        Self {
            attract_rounds: 30,
            spread_rounds: 200,
            anneal_steps: 40_000,
            seed: 0x5EED_1234_ABCD_0001,
            // Overlap weighs more than track length. An 8nm detour is better than cutting in by 1nm.
            overlap_weight: 8,
            allow_rotation: true,
            settle_rings: 40,
            settle_rounds: 8,
        }
    }
}

/// The result of a placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceReport {
    pub placements: Vec<Placement>,
    /// The final total HPWL.
    pub hpwl: Nm,
    /// The initial HPWL. Kept so that the improvement can be seen.
    pub initial_hpwl: Nm,
    /// The total depth of the overlaps that remain. **If it is not 0, the
    /// placement is not valid.**
    pub overlap: Nm,
    /// Of that, the overlap **between components that can be moved**.
    ///
    /// When components a person fixed overlap each other, the machine has no
    /// way to repair it. The placer's responsibility is measured by this
    /// number.
    pub movable_overlap: Nm,
    /// The total amount sticking out of the board.
    pub outside: Nm,
    /// The number of components that were not moved.
    pub kept: usize,
}

/// Places the components. **Locked components are not moved.**
pub fn place(request: &PlaceRequest, options: &PlaceOptions) -> PlaceReport {
    let board = Board::new(request);
    let initial_hpwl = board.hpwl(&request.placements);
    let kept = request.placements.iter().filter(|p| p.locked).count();

    let mut placements = request.placements.clone();
    attract(&board, &mut placements, options.attract_rounds);
    spread(&board, &mut placements, options.spread_rounds);
    sa::anneal(&board, &mut placements, options);
    // Annealing only treats overlap as a penalty, so spread properly once more at the end.
    spread(&board, &mut placements, options.spread_rounds);
    // Pushing apart can oscillate (a component is pushed back at a wall and
    // returns to where it was). What is left is cleared up by a method that
    // always terminates.
    settle(&board, &mut placements, options);
    // Shorten again the wiring that the repair stretched, **as far as that does not break legality**.
    polish(&board, &mut placements, options);

    PlaceReport {
        hpwl: board.hpwl(&placements),
        initial_hpwl,
        overlap: board.total_overlap(&placements),
        movable_overlap: board.movable_overlap(&placements),
        outside: board.total_outside(&placements),
        kept,
        placements,
    }
}

/// Compare independent annealing runs, including the normal placement as trial zero.
/// Prefer feasible geometry to shorter wiring. Polish the winner again after selection.
pub fn place_best(request: &PlaceRequest, options: &PlaceOptions, starts: u8) -> PlaceReport {
    let score = |r: &PlaceReport| (r.movable_overlap, r.outside, r.hpwl);
    let mut best = place(request, options);
    if starts <= 1 {
        return best;
    }
    let board = Board::new(request);
    let run = |trial: u8| {
        // The RNG forces bit zero high, so step by an even number.
        let seed = options
            .seed
            .wrapping_add(u64::from(trial).wrapping_mul(0x9e37_79b9_7f4a_7c16));
        let mut trial_request = request.clone();
        let mut rng = Rng::new(seed);
        let area = board.usable;
        let mut coordinate = |lo: Nm, hi: Nm| {
            let half = (hi - lo).as_nm().max(0) / 2;
            lo + Nm::new(half + rng.offset(half))
        };
        for index in 0..trial_request.placements.len() {
            if !trial_request.placements[index].locked {
                trial_request.placements[index].at = Point::new(
                    coordinate(area.min().x, area.max().x),
                    coordinate(area.min().y, area.max().y),
                );
                clamp_into(&board, index, &mut trial_request.placements);
            }
        }
        place(
            &trial_request,
            &PlaceOptions {
                seed,
                attract_rounds: 0,
                ..*options
            },
        )
    };
    // Bound the number of simultaneous copies. Join in trial order to break
    // ties deterministically, even when a later trial finishes first.
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    let trials: Vec<_> = (1..starts).collect();
    for batch in trials.chunks(workers) {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = batch
                .iter()
                .map(|&trial| scope.spawn(move || run(trial)))
                .collect();
            for job in jobs {
                let candidate = job.join().expect("placement worker failed");
                if score(&candidate) < score(&best) {
                    best = PlaceReport {
                        initial_hpwl: best.initial_hpwl,
                        ..candidate
                    };
                }
            }
        });
    }
    polish(&board, &mut best.placements, options);
    best.hpwl = board.hpwl(&best.placements);
    best.overlap = board.total_overlap(&best.placements);
    best.movable_overlap = board.movable_overlap(&best.placements);
    best.outside = board.total_outside(&best.placements);
    best
}

/// Everything the scoring needs, gathered together.
pub(crate) struct Board<'a> {
    pub(crate) parts: &'a [Part],
    pub(crate) usable: Aabb,
    pub(crate) keepouts: &'a [Aabb],
    pub(crate) clearance: Nm,
    /// Net → (component index, pin index). Used to work HPWL out again each time.
    pub(crate) nets: Vec<(NetId, Vec<(usize, usize)>)>,
    /// Component → indices of the nets it is involved in. Used to compute the
    /// difference when one component is moved.
    pub(crate) touched: Vec<Vec<usize>>,
}

impl std::fmt::Debug for Board<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Board")
            .field("parts", &self.parts.len())
            .field("nets", &self.nets.len())
            .finish()
    }
}

impl<'a> Board<'a> {
    pub(crate) fn new(request: &'a PlaceRequest) -> Self {
        let mut by_net: BTreeMap<NetId, Vec<(usize, usize)>> = BTreeMap::new();
        for (part_index, part) in request.parts.iter().enumerate() {
            for (pin_index, pin) in part.pins.iter().enumerate() {
                by_net
                    .entry(pin.net)
                    .or_default()
                    .push((part_index, pin_index));
            }
        }
        // A net with only one pin has no effect on placement
        let nets: Vec<(NetId, Vec<(usize, usize)>)> = by_net
            .into_iter()
            .filter(|(_, members)| members.len() >= 2)
            .collect();

        let mut touched = vec![Vec::new(); request.parts.len()];
        for (net_index, (_, members)) in nets.iter().enumerate() {
            for (part_index, _) in members {
                if !touched[*part_index].contains(&net_index) {
                    touched[*part_index].push(net_index);
                }
            }
        }

        Self {
            parts: &request.parts,
            usable: request.usable(),
            keepouts: &request.keepouts,
            clearance: request.part_clearance,
            nets,
            touched,
        }
    }

    pub(crate) fn courtyard(&self, index: usize, placement: &Placement) -> Aabb {
        placement
            .courtyard_at(self.parts[index].courtyard)
            .inflated(self.clearance / 2)
    }

    pub(crate) fn hpwl(&self, placements: &[Placement]) -> Nm {
        (0..self.nets.len())
            .map(|net| self.net_hpwl(net, placements))
            .sum()
    }

    pub(crate) fn net_hpwl(&self, net: usize, placements: &[Placement]) -> Nm {
        let (_, members) = &self.nets[net];
        net_hpwl(
            members
                .iter()
                .map(|(part, pin)| placements[*part].pin_at(&self.parts[*part].pins[*pin])),
        )
    }

    /// The rectangles of two components that cut into each other, with the
    /// clearance between components around each ([`clash`]). Components on
    /// **opposite faces of the board** meet only where the pins of one come
    /// through: a battery holder on the back lies under the circuit on the front.
    pub(crate) fn clash(
        &self,
        first: usize,
        second: usize,
        placements: &[Placement],
    ) -> Option<(Aabb, Aabb)> {
        clash(
            (&self.parts[first], &placements[first]),
            (&self.parts[second], &placements[second]),
            self.clearance / 2,
        )
    }

    /// How deep two components cut into each other. Zero when they do not.
    pub(crate) fn pair_overlap(&self, first: usize, second: usize, placements: &[Placement]) -> Nm {
        self.clash(first, second, placements)
            .map_or(Nm::ZERO, |(a, b)| overlap_depth(a, b))
    }

    pub(crate) fn total_overlap(&self, placements: &[Placement]) -> Nm {
        let boxes: Vec<Aabb> = (0..self.parts.len())
            .map(|index| self.courtyard(index, &placements[index]))
            .collect();
        let mut total = Nm::ZERO;
        for first in 0..boxes.len() {
            for second in (first + 1)..boxes.len() {
                total += self.pair_overlap(first, second, placements);
            }
            for keepout in self.keepouts {
                total += overlap_depth(boxes[first], *keepout);
            }
        }
        total
    }

    /// Counts only the overlaps between components that can be moved.
    pub(crate) fn movable_overlap(&self, placements: &[Placement]) -> Nm {
        let mut total = Nm::ZERO;
        for first in 0..self.parts.len() {
            for second in (first + 1)..self.parts.len() {
                if placements[first].locked && placements[second].locked {
                    continue;
                }
                total += self.pair_overlap(first, second, placements);
            }
        }
        total
    }

    /// The total HPWL of the nets this component is involved in. Used for the
    /// difference when one component is moved.
    pub(crate) fn local_hpwl(&self, index: usize, placements: &[Placement]) -> Nm {
        self.touched[index]
            .iter()
            .map(|net| self.net_hpwl(*net, placements))
            .sum()
    }

    /// How deep this component cuts into its surroundings.
    pub(crate) fn local_overlap(&self, index: usize, placements: &[Placement]) -> Nm {
        let mine = self.courtyard(index, &placements[index]);
        let mut total = Nm::ZERO;
        for other in 0..self.parts.len() {
            if other == index {
                continue;
            }
            total += self.pair_overlap(index, other, placements);
        }
        for keepout in self.keepouts {
            total += overlap_depth(mine, *keepout);
        }
        total
    }

    /// The amount sticking out of the board.
    pub(crate) fn outside(&self, index: usize, placement: &Placement) -> Nm {
        let part = self.courtyard(index, placement);
        // The part sticking out to the left (bottom) + the part sticking out to the right (top). 0 if inside.
        let over = |part_low: Nm, part_high: Nm, board_low: Nm, board_high: Nm| -> Nm {
            (board_low - part_low).max(Nm::ZERO) + (part_high - board_high).max(Nm::ZERO)
        };
        over(
            part.min().x,
            part.max().x,
            self.usable.min().x,
            self.usable.max().x,
        ) + over(
            part.min().y,
            part.max().y,
            self.usable.min().y,
            self.usable.max().y,
        )
    }

    pub(crate) fn total_outside(&self, placements: &[Placement]) -> Nm {
        (0..self.parts.len())
            .map(|index| self.outside(index, &placements[index]))
            .sum()
    }
}

/// Pulls each component towards the centroid of what it is connected to.
///
/// It does not solve for a mechanical equilibrium; it only **repeats moving
/// towards the centroid**. This is simple, but HPWL drops a great deal, and
/// the result is a good enough starting point for the annealing that follows.
fn attract(board: &Board<'_>, placements: &mut [Placement], rounds: usize) {
    for _ in 0..rounds {
        for index in 0..board.parts.len() {
            if placements[index].locked {
                continue;
            }
            let Some(target) = centroid_of_neighbours(board, index, placements) else {
                continue;
            };
            // Moving all the way at once oscillates, so move only half the way
            let current = placements[index].at;
            placements[index].at = Point::new(
                current.x + (target.x - current.x) / 2,
                current.y + (target.y - current.y) / 2,
            );
            clamp_into(board, index, placements);
        }
    }
}

/// The centroid of the pins of the other components connected to this one.
fn centroid_of_neighbours(
    board: &Board<'_>,
    index: usize,
    placements: &[Placement],
) -> Option<Point> {
    let mut sum = Vec2::ZERO;
    let mut count: i64 = 0;
    for net in &board.touched[index] {
        let (_, members) = &board.nets[*net];
        for (part, pin) in members {
            if *part == index {
                continue;
            }
            let at = placements[*part].pin_at(&board.parts[*part].pins[*pin]);
            sum = Vec2::new(sum.x + at.x, sum.y + at.y);
            count += 1;
        }
    }
    (count > 0).then(|| Point::new(sum.x / count, sum.y / count))
}

/// Pushes a component back inside the board.
fn clamp_into(board: &Board<'_>, index: usize, placements: &mut [Placement]) {
    let box_ = board.courtyard(index, &placements[index]);
    let usable = board.usable;
    let shift = |low: Nm, high: Nm, min: Nm, max: Nm| -> Nm {
        if high - low > max - min {
            // It does not fit. Centre it.
            return (min + max) / 2 - (low + high) / 2;
        }
        (min - low).max(Nm::ZERO) - (high - max).max(Nm::ZERO)
    };
    let dx = shift(box_.min().x, box_.max().x, usable.min().x, usable.max().x);
    let dy = shift(box_.min().y, box_.max().y, usable.min().y, usable.max().y);
    placements[index].at = Point::new(placements[index].at.x + dx, placements[index].at.y + dy);
}

/// Pushes overlaps apart.
///
/// Two components that cut into each other are moved apart by half each
/// along the shorter axis. If one of them is locked, the one that can move
/// moves the whole distance.
fn spread(board: &Board<'_>, placements: &mut [Placement], rounds: usize) {
    for _ in 0..rounds {
        let mut moved = false;
        for first in 0..board.parts.len() {
            for second in (first + 1)..board.parts.len() {
                if placements[first].locked && placements[second].locked {
                    continue;
                }
                // On opposite faces these are a pin's land and the courtyard it
                // comes out under: moving that pair apart is all that is needed
                let Some((a, b)) = board.clash(first, second, placements) else {
                    continue;
                };
                let depth = overlap_depth(a, b);
                moved = true;
                // Move away along the shorter axis (the distance moved is the smallest)
                let dx = a.max().x.min(b.max().x) - a.min().x.max(b.min().x);
                let dy = a.max().y.min(b.max().y) - a.min().y.max(b.min().y);
                let push = depth + Nm::new(1);
                let away = if dx <= dy {
                    let sign = if a.center().x <= b.center().x { -1 } else { 1 };
                    Vec2::new(Nm::new(sign * push.as_nm()), Nm::ZERO)
                } else {
                    let sign = if a.center().y <= b.center().y { -1 } else { 1 };
                    Vec2::new(Nm::ZERO, Nm::new(sign * push.as_nm()))
                };
                apply_push(board, placements, first, second, away);
            }
        }
        // Move away from keepouts as well
        for index in 0..board.parts.len() {
            if placements[index].locked {
                continue;
            }
            for keepout in board.keepouts {
                let mine = board.courtyard(index, &placements[index]);
                let depth = overlap_depth(mine, *keepout);
                if depth.is_zero() {
                    continue;
                }
                moved = true;
                let sign = if mine.center().x <= keepout.center().x {
                    -1
                } else {
                    1
                };
                let push = depth.as_nm() + 1;
                placements[index].at = Point::new(
                    placements[index].at.x + Nm::new(sign * push),
                    placements[index].at.y,
                );
                clamp_into(board, index, placements);
            }
        }
        if !moved {
            return;
        }
    }
}

fn apply_push(
    board: &Board<'_>,
    placements: &mut [Placement],
    first: usize,
    second: usize,
    away: Vec2,
) {
    let half = Vec2::new(Nm::new(away.x.as_nm() / 2), Nm::new(away.y.as_nm() / 2));
    match (placements[first].locked, placements[second].locked) {
        (false, false) => {
            placements[first].at = shifted(placements[first].at, half);
            placements[second].at = shifted(
                placements[second].at,
                Vec2::new(
                    Nm::new(-(away.x.as_nm() - half.x.as_nm())),
                    Nm::new(-(away.y.as_nm() - half.y.as_nm())),
                ),
            );
            clamp_into(board, first, placements);
            clamp_into(board, second, placements);
        }
        (true, false) => {
            placements[second].at = shifted(
                placements[second].at,
                Vec2::new(Nm::new(-away.x.as_nm()), Nm::new(-away.y.as_nm())),
            );
            clamp_into(board, second, placements);
        }
        (false, true) => {
            placements[first].at = shifted(placements[first].at, away);
            clamp_into(board, first, placements);
        }
        (true, true) => {}
    }
}

fn shifted(at: Point, by: Vec2) -> Point {
    Point::new(at.x + by.x, at.y + by.y)
}

/// Clears up the remaining overlaps by **a method that always terminates**.
///
/// # Why pushing apart alone is not enough
///
/// When a component is pushed back at the edge of the board, pushing apart
/// returns it to where it was. Push → sent back by the wall → push again: it
/// oscillates by repeating this and never settles.
///
/// # What it does
///
/// **Only the components that collide** are placed again, by searching
/// outwards from where they are in a spiral. It does not rearrange
/// everything; it confines itself to repair, so it does not destroy the
/// track length the annealing achieved.
fn settle(board: &Board<'_>, placements: &mut [Placement], options: &PlaceOptions) {
    for _ in 0..options.settle_rounds {
        // Repair the deepest ones first. Ties are broken by index so that the order is deterministic.
        let mut trouble: Vec<(Nm, usize)> = (0..board.parts.len())
            .filter(|index| !placements[*index].locked)
            .map(|index| (board.local_overlap(index, placements), index))
            .filter(|(depth, index)| {
                !depth.is_zero() || !board.outside(*index, &placements[*index]).is_zero()
            })
            .collect();
        if trouble.is_empty() {
            return;
        }
        trouble.sort_by_key(|(depth, index)| (std::cmp::Reverse(*depth), *index));

        for (_, index) in trouble {
            if let Some(at) = free_spot(board, placements, index, options) {
                placements[index].at = at;
            }
        }
    }
}

/// Shortens the track length while keeping legality.
///
/// Unlike annealing, it **accepts no worsening and no violation at all**.
/// It is the finishing step that wins back what was lost when the repair
/// ([`settle`]) moved components far away. It starts with large moves and
/// makes them finer and finer.
fn polish(board: &Board<'_>, placements: &mut [Placement], options: &PlaceOptions) {
    let mut step = board.usable.width().max(board.usable.height()) / 8;
    let floor = board.clearance.max(Nm::new(50_000));
    while step >= floor {
        let mut improved = false;
        for index in 0..board.parts.len() {
            if placements[index].locked {
                continue;
            }
            let Some(target) = centroid_of_neighbours(board, index, placements) else {
                continue;
            };
            let before = board.local_hpwl(index, placements);
            let origin = placements[index].at;
            // Move towards the centroid by step
            let toward = |value: Nm, goal: Nm| -> Nm {
                if goal > value {
                    value + step.min(goal - value)
                } else {
                    value - step.min(value - goal)
                }
            };
            for candidate in [
                Point::new(toward(origin.x, target.x), toward(origin.y, target.y)),
                Point::new(toward(origin.x, target.x), origin.y),
                Point::new(origin.x, toward(origin.y, target.y)),
            ] {
                if candidate == origin {
                    continue;
                }
                placements[index].at = candidate;
                if !clashes(board, placements, index)
                    && board.local_hpwl(index, placements) < before
                {
                    improved = true;
                    break;
                }
                placements[index].at = origin;
            }
        }
        if !improved {
            step = step / 2;
        }
    }
    let _ = options;
}

/// Whether this component collides with anything else. It is compared with
/// **everything, not only what is already settled**.
fn clashes(board: &Board<'_>, placements: &[Placement], index: usize) -> bool {
    !board.local_overlap(index, placements).is_zero()
        || !board.outside(index, &placements[index]).is_zero()
}

/// Searches outwards from the current position in a spiral for free space.
/// It looks at the nearest places first, so the component does not move far.
fn free_spot(
    board: &Board<'_>,
    placements: &mut [Placement],
    index: usize,
    options: &PlaceOptions,
) -> Option<Point> {
    let origin = placements[index].at;
    let mine = board.courtyard(index, &placements[index]);
    // The step comes from the size of the component. Too fine is slow; too coarse misses gaps.
    let step = mine
        .width()
        .min(mine.height())
        .max(board.clearance)
        .max(Nm::new(50_000))
        / 2;

    for ring in 1..=options.settle_rings {
        let reach = i64::try_from(ring).unwrap_or(1);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                if dx.abs() != reach && dy.abs() != reach {
                    continue; // the inside of the ring was looked at on the previous lap
                }
                placements[index].at = Point::new(origin.x + step * dx, origin.y + step * dy);
                if !clashes(board, placements, index) {
                    let found = placements[index].at;
                    placements[index].at = origin;
                    return Some(found);
                }
            }
        }
    }
    placements[index].at = origin;
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Component, ComponentId, Footprint, FootprintId, Net, Netlist, Store};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn v(x: &str, y: &str) -> Vec2 {
        Vec2::new(mm(x).unwrap(), mm(y).unwrap())
    }

    struct Fixture {
        components: Store<Component>,
        footprint: FootprintId,
        netlist: Netlist,
    }

    impl Fixture {
        fn new() -> Self {
            let mut footprints: Store<Footprint> = Store::default();
            let footprint = footprints.insert(Footprint::new("R0402"));
            Self {
                components: Store::default(),
                footprint,
                netlist: Netlist::default(),
            }
        }

        fn part(&mut self, name: &str, nets: &[NetId]) -> Part {
            let id: ComponentId =
                self.components
                    .insert(Component::new(name, self.footprint, Point::ORIGIN));
            let pins = nets
                .iter()
                .enumerate()
                .map(|(index, net)| {
                    let side = if index == 0 { "-0.5" } else { "0.5" };
                    Pin::new(v(side, "0"), *net)
                })
                .collect();
            Part::new(
                id,
                Aabb::from_corners(p("-0.6", "-0.35"), p("0.6", "0.35")),
                pins,
            )
        }

        fn net(&mut self, name: &str) -> NetId {
            self.netlist.add(Net::new(name))
        }
    }

    fn area() -> Aabb {
        Aabb::from_corners(p("0", "0"), p("40", "40"))
    }

    /// Components connected in a chain, deliberately scattered so that they
    /// can then be placed again.
    fn chain(count: usize) -> (PlaceRequest, Fixture) {
        let mut fixture = Fixture::new();
        let nets: Vec<NetId> = (0..count).map(|i| fixture.net(&format!("N{i}"))).collect();
        let mut parts = Vec::new();
        let mut placements = Vec::new();
        for index in 0..count {
            let a = nets[index];
            let b = nets[(index + 1) % count];
            parts.push(fixture.part(&format!("R{index}"), &[a, b]));
            // Scatter them one after another over the whole board
            let x = 2 + (index * 7) % 36;
            let y = 2 + (index * 13) % 36;
            placements.push(Placement::new(
                Point::new(mm(&x.to_string()).unwrap(), mm(&y.to_string()).unwrap()),
                Orientation::Deg0,
                Side::Top,
            ));
        }
        (PlaceRequest::new(parts, placements, area()), fixture)
    }

    #[test]
    fn placement_shortens_the_wiring() {
        let (request, _fixture) = chain(20);
        let report = place(&request, &PlaceOptions::default());
        assert!(
            improvement(&report) < 0.5,
            "HPWL did not shrink: {:.2} → {:.2} ({:.0}%)",
            request_hpwl(&request).to_f64(copperweft_units::Unit::Mm),
            report.hpwl.to_f64(copperweft_units::Unit::Mm),
            improvement(&report) * 100.0
        );
    }

    /// Whether the placement is physically valid as far as the machine is
    /// responsible for it: overlaps between components a person fixed cannot be
    /// repaired by the machine, so they are not counted.
    fn is_legal(report: &PlaceReport) -> bool {
        report.movable_overlap.is_zero() && report.outside.is_zero()
    }

    /// How much HPWL shrank. 1.0 means unchanged, 0.5 means half.
    fn improvement(report: &PlaceReport) -> f64 {
        if report.initial_hpwl.is_zero() {
            return 1.0;
        }
        report.hpwl / report.initial_hpwl
    }

    fn request_hpwl(request: &PlaceRequest) -> Nm {
        Board::new(request).hpwl(&request.placements)
    }

    #[test]
    fn the_result_has_no_overlaps() {
        let (request, _fixture) = chain(24);
        let report = place(&request, &PlaceOptions::default());
        assert_eq!(
            report.overlap,
            Nm::ZERO,
            "components still overlap: {} mm",
            report.overlap.to_f64(copperweft_units::Unit::Mm)
        );
        assert!(is_legal(&report));
    }

    #[test]
    fn everything_stays_on_the_board() {
        let (request, _fixture) = chain(20);
        let report = place(&request, &PlaceOptions::default());
        let board = Board::new(&request);
        for (index, placement) in report.placements.iter().enumerate() {
            let box_ = board.courtyard(index, placement);
            assert!(
                board.usable.contains_aabb(box_),
                "component {index} sticks out of the board: {box_:?}"
            );
        }
    }

    /// **A component a person placed does not move by even 1nm.**
    #[test]
    fn a_locked_part_never_moves() {
        let (mut request, _fixture) = chain(20);
        // Fix three of the scattered initial positions
        let fixed: Vec<(usize, Placement)> = [2usize, 7, 15]
            .into_iter()
            .map(|index| {
                request.placements[index].locked = true;
                (index, request.placements[index])
            })
            .collect();

        let report = place(&request, &PlaceOptions::default());
        for (index, before) in fixed {
            assert_eq!(
                report.placements[index], before,
                "fixed component {index} has moved"
            );
        }
        assert_eq!(report.kept, 3);
    }

    /// No component is placed in a keepout (an antenna area, for example).
    #[test]
    fn a_keepout_stays_empty() {
        let (request, _fixture) = chain(16);
        let keepout = Aabb::from_corners(p("0", "0"), p("12", "40"));
        let request = request.excluding([keepout]);
        let report = place(&request, &PlaceOptions::default());
        let board = Board::new(&request);
        for (index, placement) in report.placements.iter().enumerate() {
            assert_eq!(
                overlap_depth(board.courtyard(index, placement), keepout),
                Nm::ZERO,
                "component {index} is inside the keepout"
            );
        }
    }

    #[test]
    fn multiple_starts_preserve_the_baseline_and_locks() {
        let (mut request, _) = chain(12);
        request.placements[0].locked = true;
        let options = PlaceOptions {
            anneal_steps: 2000,
            ..PlaceOptions::default()
        };
        let baseline = place(&request, &options);
        assert_eq!(place_best(&request, &options, 1), baseline);
        let best = place_best(&request, &options, 4);
        assert_eq!(place_best(&request, &options, 4), best);
        assert_eq!(best.placements[0], request.placements[0]);
        assert_eq!(best.initial_hpwl, baseline.initial_hpwl);
        assert!(
            (best.movable_overlap, best.outside, best.hpwl)
                <= (baseline.movable_overlap, baseline.outside, baseline.hpwl)
        );
    }

    #[test]
    fn placing_is_deterministic() {
        let (request, _fixture) = chain(20);
        let first = place(&request, &PlaceOptions::default());
        let second = place(&request, &PlaceOptions::default());
        assert_eq!(first, second);
    }

    #[test]
    fn a_different_seed_gives_a_different_but_valid_layout() {
        let (request, _fixture) = chain(20);
        let first = place(&request, &PlaceOptions::default());
        let second = place(
            &request,
            &PlaceOptions {
                seed: 0xABCD_0000_1111_2222,
                ..PlaceOptions::default()
            },
        );
        assert!(is_legal(&first) && is_legal(&second));
        // A different seed may change the answer, but both are valid
        assert!(improvement(&second) < 0.6);
    }

    #[test]
    fn parts_on_opposite_sides_may_share_the_same_spot() {
        let mut fixture = Fixture::new();
        let net = fixture.net("N");
        let parts = vec![
            fixture.part("R1", &[net, net]),
            fixture.part("R2", &[net, net]),
        ];
        let placements = vec![
            Placement::new(p("10", "10"), Orientation::Deg0, Side::Top),
            Placement::new(p("10", "10"), Orientation::Deg0, Side::Bottom),
        ];
        let request = PlaceRequest::new(parts, placements, area());
        let board = Board::new(&request);
        assert_eq!(
            board.total_overlap(&request.placements),
            Nm::ZERO,
            "components on the top and the bottom are treated as overlapping"
        );
    }

    /// The lands of a part's two pins, as they come out on the other face.
    fn lands() -> [Aabb; 2] {
        [
            Aabb::from_corners(p("-0.6", "-0.1"), p("-0.4", "0.1")),
            Aabb::from_corners(p("0.4", "-0.1"), p("0.6", "0.1")),
        ]
    }

    /// … unless one of them has pins through the board: those come out on
    /// the other face, where the other component would lie on them.
    #[test]
    fn a_part_with_pins_through_the_board_is_in_the_way_on_both_sides() {
        let mut fixture = Fixture::new();
        let net = fixture.net("N");
        let parts = vec![
            fixture.part("J1", &[net, net]).through_board(lands()),
            fixture.part("BT1", &[net, net]),
        ];
        let placements = vec![
            Placement::new(p("10", "10"), Orientation::Deg0, Side::Top),
            Placement::new(p("10", "10"), Orientation::Deg0, Side::Bottom),
        ];
        let request = PlaceRequest::new(parts, placements, area());
        let board = Board::new(&request);
        assert!(board.total_overlap(&request.placements) > Nm::ZERO);
        let report = place(&request, &PlaceOptions::default());
        assert!(is_legal(&report), "overlap {}", report.overlap);
        assert_ne!(report.placements[0].at, report.placements[1].at);
    }

    /// **On the far face a through-hole part takes up its pins only**, as the
    /// placement check counts it: a holder with pins 20 mm apart leaves the
    /// board between them free on the other face, and a part there is not
    /// moved away. Over a pin it is.
    #[test]
    fn between_the_pins_of_a_through_hole_part_the_far_face_is_free() {
        let mut fixture = Fixture::new();
        let net = fixture.net("N");
        let holder = |fixture: &mut Fixture| {
            let mut part = fixture.part("BT1", &[net, net]);
            part.courtyard = Aabb::from_corners(p("-11", "-5"), p("11", "5"));
            part.through_board([
                Aabb::from_corners(p("-10.8", "-0.8"), p("-9.2", "0.8")),
                Aabb::from_corners(p("9.2", "-0.8"), p("10.8", "0.8")),
            ])
        };
        let on_the_back = |at: Point| Placement::new(at, Orientation::Deg0, Side::Bottom);
        let on_the_front = |at: Point| Placement::new(at, Orientation::Deg0, Side::Top);

        // In the middle of the holder, on the other face
        let parts = vec![holder(&mut fixture), fixture.part("R1", &[net, net])];
        let placements = vec![
            on_the_back(p("20", "20")).locked(),
            on_the_front(p("20", "20")),
        ];
        let request = PlaceRequest::new(parts, placements, area());
        let board = Board::new(&request);
        assert_eq!(
            board.total_overlap(&request.placements),
            Nm::ZERO,
            "the whole courtyard is kept clear on the far face"
        );

        // Over one of its pins (the holder is mirrored on the back; the pins are symmetric)
        let parts = vec![holder(&mut fixture), fixture.part("R2", &[net, net])];
        let placements = vec![
            on_the_back(p("20", "20")).locked(),
            on_the_front(p("10", "20")),
        ];
        let request = PlaceRequest::new(parts, placements, area());
        let board = Board::new(&request);
        assert!(board.total_overlap(&request.placements) > Nm::ZERO);
        let report = place(&request, &PlaceOptions::default());
        assert!(is_legal(&report), "overlap {}", report.overlap);
        assert_ne!(report.placements[1].at, p("10", "20"), "left on the pin");

        // On the holder's own face the whole courtyard is taken, as before
        let parts = vec![holder(&mut fixture), fixture.part("R3", &[net, net])];
        let placements = vec![
            on_the_back(p("20", "20")).locked(),
            on_the_back(p("20", "20")),
        ];
        let request = PlaceRequest::new(parts, placements, area());
        assert!(Board::new(&request).total_overlap(&request.placements) > Nm::ZERO);
    }

    #[test]
    fn an_empty_request_is_handled() {
        let request = PlaceRequest::new(Vec::new(), Vec::new(), area());
        let report = place(&request, &PlaceOptions::default());
        assert!(is_legal(&report));
        assert_eq!(report.hpwl, Nm::ZERO);
        assert!((improvement(&report) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_single_part_is_left_where_it_fits() {
        let mut fixture = Fixture::new();
        let net = fixture.net("N");
        let request = PlaceRequest::new(
            vec![fixture.part("R1", &[net, net])],
            vec![Placement::new(p("20", "20"), Orientation::Deg0, Side::Top)],
            area(),
        );
        let report = place(&request, &PlaceOptions::default());
        let board = Board::new(&request);
        assert!(
            is_legal(&report),
            "overlap {} outside {} usable {:?} courtyard {:?}",
            report.overlap,
            report.outside,
            board.usable,
            board.courtyard(0, &report.placements[0])
        );
    }

    /// Even an initial placement that sticks out of the board is brought back inside.
    #[test]
    fn a_part_starting_outside_is_brought_in() {
        let mut fixture = Fixture::new();
        let net = fixture.net("N");
        let other = fixture.net("M");
        let request = PlaceRequest::new(
            vec![
                fixture.part("R1", &[net, other]),
                fixture.part("R2", &[other, net]),
            ],
            vec![
                Placement::new(p("-10", "-10"), Orientation::Deg0, Side::Top),
                Placement::new(p("60", "60"), Orientation::Deg0, Side::Top),
            ],
            area(),
        );
        let report = place(&request, &PlaceOptions::default());
        assert!(is_legal(&report), "outside {} ", report.outside);
    }
}
