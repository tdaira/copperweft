//! Simulated annealing (DESIGN.md, "Placement").
//!
//! Attraction and spreading alone cannot change the **arrangement** of the
//! components relative to each other. An improvement such as "swapping these
//! two makes both shorter" can only be reached by passing through a state
//! that is slightly worse.
//!
//! So a worsening is also accepted, with some probability. That probability
//! falls with the temperature, and at the end only improvements are taken
//! (= hill climbing).
//!
//! # Why we keep our own random numbers
//!
//! Placement must give **the same answer from the same input**.
//! Otherwise no regression test can be written, and "it passed yesterday"
//! happens. The standard random numbers may change with the implementation
//! or the version, so we keep our own generator with a fixed seed.

use copperweft_geom::Point;
use copperweft_units::Nm;

use crate::model::{Orientation, Placement};
use crate::{Board, PlaceOptions};

/// xorshift64\*. Small, fast, and **gives the same sequence whatever the version**.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            // A seed of 0 degenerates, so always make it non-zero
            state: seed | 1,
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A uniform random number in `0..limit`.
    pub fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        usize::try_from(self.next_u64() % limit as u64).unwrap_or(0)
    }

    /// A uniform random number in `-span..=span`.
    pub fn offset(&mut self, span: i64) -> i64 {
        if span <= 0 {
            return 0;
        }
        let width = u64::try_from(span * 2 + 1).unwrap_or(1);
        i64::try_from(self.next_u64() % width).unwrap_or(0) - span
    }

    /// `0..1` in thousandths.
    pub fn permille(&mut self) -> u64 {
        self.next_u64() % 1_000
    }
}

/// What one move does.
enum Move {
    /// Move it a little.
    Nudge { index: usize, dx: i64, dy: i64 },
    /// Swap the positions of two.
    Swap { first: usize, second: usize },
    /// Rotate it.
    Turn { index: usize, to: Orientation },
}

/// The annealing itself.
pub(crate) fn anneal(board: &Board<'_>, placements: &mut [Placement], options: &PlaceOptions) {
    let movable: Vec<usize> = (0..board.parts.len())
        .filter(|index| !placements[*index].locked)
        .collect();
    if movable.len() < 2 || options.anneal_steps == 0 {
        return;
    }

    let mut rng = Rng::new(options.seed);
    // The size of a move comes from the size of the board: large at first, one cell at the end.
    let span = board.usable.width().max(board.usable.height()).as_nm() / 4;

    for step in 0..options.anneal_steps {
        // The temperature goes from 1000 to 0. It is used as it is as the measure of the acceptance probability.
        let remaining = options.anneal_steps - step;
        let temperature = (remaining * 1_000 / options.anneal_steps.max(1)) as u64;
        let reach = span * i64::try_from(remaining).unwrap_or(1)
            / i64::try_from(options.anneal_steps.max(1)).unwrap_or(1);

        let candidate = propose(&mut rng, &movable, reach.max(1_000), options.allow_rotation);
        let touched = touched_by(&candidate);
        let before = score(board, placements, &touched, options);
        let undo = apply(placements, &candidate);
        let after = score(board, placements, &touched, options);

        if accept(before, after, temperature, &mut rng) {
            continue;
        }
        apply(placements, &undo);
    }
}

fn propose(rng: &mut Rng, movable: &[usize], reach: i64, allow_rotation: bool) -> Move {
    let roll = rng.below(100);
    let index = movable[rng.below(movable.len())];
    if roll < 60 {
        Move::Nudge {
            index,
            dx: rng.offset(reach),
            dy: rng.offset(reach),
        }
    } else if roll < 85 || !allow_rotation {
        let second = movable[rng.below(movable.len())];
        if second == index {
            Move::Nudge {
                index,
                dx: rng.offset(reach),
                dy: rng.offset(reach),
            }
        } else {
            Move::Swap {
                first: index,
                second,
            }
        }
    } else {
        Move::Turn {
            index,
            to: Orientation::from_quarter_turns(u8::try_from(rng.below(4)).unwrap_or(0)),
        }
    }
}

fn touched_by(candidate: &Move) -> Vec<usize> {
    match candidate {
        Move::Nudge { index, .. } | Move::Turn { index, .. } => vec![*index],
        Move::Swap { first, second } => vec![*first, *second],
    }
}

/// Makes a move and returns the move that undoes it.
fn apply(placements: &mut [Placement], candidate: &Move) -> Move {
    match candidate {
        Move::Nudge { index, dx, dy } => {
            let at = placements[*index].at;
            placements[*index].at = Point::new(at.x + Nm::new(*dx), at.y + Nm::new(*dy));
            Move::Nudge {
                index: *index,
                dx: -dx,
                dy: -dy,
            }
        }
        Move::Swap { first, second } => {
            let a = placements[*first].at;
            let b = placements[*second].at;
            placements[*first].at = b;
            placements[*second].at = a;
            Move::Swap {
                first: *first,
                second: *second,
            }
        }
        Move::Turn { index, to } => {
            let was = placements[*index].orientation;
            placements[*index].orientation = *to;
            Move::Turn {
                index: *index,
                to: was,
            }
        }
    }
}

/// Scores only the parts involved. Recounting the whole board would make
/// annealing too slow to work.
fn score(
    board: &Board<'_>,
    placements: &[Placement],
    touched: &[usize],
    options: &PlaceOptions,
) -> i64 {
    let mut total: i64 = 0;
    // Collect the nets involved, so that the same net is not counted twice
    let mut nets: Vec<usize> = Vec::new();
    for index in touched {
        for net in &board.touched[*index] {
            if !nets.contains(net) {
                nets.push(*net);
            }
        }
    }
    for net in nets {
        total += board.net_hpwl(net, placements).as_nm();
    }
    for index in touched {
        let penalty =
            board.local_overlap(*index, placements) + board.outside(*index, &placements[*index]);
        total += penalty.as_nm() * i64::from(options.overlap_weight);
    }
    total
}

/// Whether to accept.
///
/// An improvement is always accepted. A worsening passes more easily the
/// higher the temperature. No exponential is used: the decision is made from
/// **the ratio of the worsening to the temperature** (it stays in integers,
/// and it reproduces).
fn accept(before: i64, after: i64, temperature: u64, rng: &mut Rng) -> bool {
    if after <= before {
        return true;
    }
    if temperature == 0 {
        return false;
    }
    let worse = u64::try_from(after - before).unwrap_or(u64::MAX);
    // A worsening smaller than "temperature × scale" passes with some probability.
    // The scale is 1um. A coarser worsening than that hardly passes even when the temperature is high.
    let scale = 1_000u64;
    let allowance = temperature.saturating_mul(scale);
    if worse >= allowance {
        return false;
    }
    // The smaller the worsening, the more easily it passes
    let chance = 1_000 - (worse * 1_000 / allowance.max(1));
    rng.permille() < chance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_repeats_exactly() {
        let mut first = Rng::new(42);
        let mut second = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(first.next_u64(), second.next_u64());
        }
    }

    #[test]
    fn a_zero_seed_does_not_degenerate() {
        let mut rng = Rng::new(0);
        let values: Vec<u64> = (0..8).map(|_| rng.next_u64()).collect();
        assert!(values.iter().any(|value| *value != 0));
        assert!(values.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn below_stays_in_range() {
        let mut rng = Rng::new(7);
        for _ in 0..1_000 {
            assert!(rng.below(10) < 10);
        }
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.below(1), 0);
    }

    #[test]
    fn offset_stays_in_range() {
        let mut rng = Rng::new(11);
        for _ in 0..1_000 {
            let value = rng.offset(50);
            assert!((-50..=50).contains(&value), "{value}");
        }
        assert_eq!(rng.offset(0), 0);
        assert_eq!(rng.offset(-5), 0);
    }

    #[test]
    fn below_covers_its_range() {
        let mut rng = Rng::new(3);
        let mut seen = [false; 8];
        for _ in 0..500 {
            seen[rng.below(8)] = true;
        }
        assert!(
            seen.iter().all(|hit| *hit),
            "the distribution is too skewed"
        );
    }

    #[test]
    fn an_improvement_is_always_accepted() {
        let mut rng = Rng::new(1);
        assert!(accept(100, 50, 0, &mut rng));
        assert!(accept(100, 100, 0, &mut rng));
    }

    #[test]
    fn at_zero_temperature_nothing_gets_worse() {
        let mut rng = Rng::new(1);
        for _ in 0..100 {
            assert!(!accept(100, 101, 0, &mut rng));
        }
    }

    /// The higher the temperature, the more easily a worsening passes. Without
    /// this there is no way out of a local optimum.
    #[test]
    fn a_higher_temperature_accepts_more() {
        let count = |temperature: u64| -> usize {
            let mut rng = Rng::new(99);
            (0..2_000)
                .filter(|_| accept(0, 100_000, temperature, &mut rng))
                .count()
        };
        let cold = count(200);
        let warm = count(1_000);
        assert!(
            warm > cold,
            "raising the temperature did not make it pass more easily"
        );
        assert!(
            cold < 2_000 && warm < 2_000,
            "everything is being let through"
        );
    }

    #[test]
    fn a_huge_worsening_is_refused_even_when_hot() {
        let mut rng = Rng::new(5);
        for _ in 0..100 {
            assert!(!accept(0, 1_000_000_000, 1_000, &mut rng));
        }
    }
}
