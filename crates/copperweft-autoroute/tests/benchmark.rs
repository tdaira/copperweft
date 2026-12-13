//! Measures how much of a board the router completes: more than 95% of 100 nets on 4 layers.
//!
//! The board is assembled deterministically, with parts of ordinary shapes, and then measured.
//! No random numbers are used (with them a run can "happen to pass", and then nobody can tell
//! whether the condition was met).

use copperweft_autoroute::Forbidden;
use copperweft_autoroute::{
    AutoRouteOptions, AutoRouter, LayerPlan, NetToRoute, Preferred, RouteCost, RouteGrid, Terminal,
};
use copperweft_geom::{Aabb, Contour, Point, Polygon};
use copperweft_model::{CopperLayer, Net, Netlist};
use copperweft_units::{Nm, mm};

fn mmv(s: &str) -> Nm {
    mm(s).expect("literal")
}

/// The pads of one part.
struct Part {
    pads: Vec<(Point, CopperLayer)>,
}

/// A part with pins along all four sides (QFP-like).
fn quad_pack(center: Point, per_side: usize, pitch: Nm, span: Nm, layer: CopperLayer) -> Part {
    let mut pads = Vec::new();
    let half = span / 2;
    let offset = |index: usize| -> Nm {
        let steps = i64::try_from(index).unwrap_or(0)
            - i64::try_from(per_side.saturating_sub(1)).unwrap_or(0) / 2;
        pitch * steps
    };
    for index in 0..per_side {
        let along = offset(index);
        pads.push((Point::new(center.x + along, center.y - half), layer));
        pads.push((Point::new(center.x + along, center.y + half), layer));
        pads.push((Point::new(center.x - half, center.y + along), layer));
        pads.push((Point::new(center.x + half, center.y + along), layer));
    }
    Part { pads }
}

/// A two-terminal passive part.
fn passive(center: Point, layer: CopperLayer) -> Part {
    let arm = mmv("0.5");
    Part {
        pads: vec![
            (Point::new(center.x - arm, center.y), layer),
            (Point::new(center.x + arm, center.y), layer),
        ],
    }
}

struct Board {
    parts: Vec<Part>,
    outline: Aabb,
}

/// Assembles a 4-layer board: 4 ICs plus passives, a commonplace arrangement.
fn build_board() -> Board {
    let top = CopperLayer(0);
    let bottom = CopperLayer(3);
    let mut parts = Vec::new();

    // Two ICs on the front, two on the back. 0.65mm pitch, 12 pins per side = 48 pins.
    for (index, (x, y)) in [("12", "12"), ("38", "12"), ("12", "38"), ("38", "38")]
        .into_iter()
        .enumerate()
    {
        let layer = if index % 2 == 0 { top } else { bottom };
        parts.push(quad_pack(
            Point::new(mmv(x), mmv(y)),
            12,
            mmv("0.65"),
            mmv("9"),
            layer,
        ));
    }

    // Passives in a grid, placed clear of the IC bodies.
    for row in 0..8 {
        for col in 0..8 {
            let x = mmv("4") + mmv("5.6") * i64::from(row);
            let y = mmv("24") + mmv("0.9") * i64::from(col);
            let layer = if (row + col) % 2 == 0 { top } else { bottom };
            parts.push(passive(Point::new(x, y), layer));
        }
    }

    Board {
        parts,
        outline: Aabb::from_corners(
            Point::new(Nm::ZERO, Nm::ZERO),
            Point::new(mmv("50"), mmv("50")),
        ),
    }
}

/// Builds the nets deterministically. Nearby pins are connected, as on a board that has been placed.
fn build_nets(board: &Board, count: usize, netlist: &mut Netlist) -> Vec<NetToRoute> {
    let clearance = mmv("0.15");
    let width = mmv("0.1");
    let access = mmv("0.12");

    // Put all the pads in one list.
    let mut pins: Vec<(Point, CopperLayer)> = Vec::new();
    for part in &board.parts {
        pins.extend(part.pads.iter().copied());
    }
    // Sort by position to make the order deterministic.
    pins.sort_by_key(|(at, layer)| (at.x.as_nm(), at.y.as_nm(), layer.0));

    // Nets are built from **pins that are near each other**.
    //
    // Connecting at random from one edge of the board to the other gives more than 3 vias
    // per net and a congestion that never occurs in practice. The nets of a board that has
    // been placed are local, and this approximates that (the whole purpose of placement
    // is to shorten the tracks, so random connections would measure "a board that has not
    // been placed").
    //
    // A pin belongs to only one net.
    let total = pins.len();
    let mut taken = vec![false; total];
    let mut nets = Vec::new();

    // Spread out the pins used as seeds. `step` is coprime with the count, so the mapping is a bijection.
    let step = 97;
    assert_eq!(gcd(step, total), 1, "the seed selection is not a bijection");

    for index in 0..count {
        let Some(seed) = (0..total)
            .map(|offset| ((index + offset) * step) % total)
            .find(|pin| !taken[*pin])
        else {
            break;
        };
        // The two free pins nearest to the seed. They are chosen from pins some distance away,
        // so that the nets are not all between neighbouring pins of the same part.
        let mut near: Vec<(i128, usize)> = (0..total)
            .filter(|pin| !taken[*pin] && *pin != seed)
            .map(|pin| (pins[seed].0.distance_sq(pins[pin].0), pin))
            .filter(|(distance, _)| *distance > i128::from(mmv("1.5").as_nm()).pow(2))
            .collect();
        if near.len() < 2 {
            break;
        }
        near.sort_unstable();
        let members = [seed, near[0].1, near[1].1];
        for pin in members {
            taken[pin] = true;
        }
        let id = netlist.add(Net::new(format!("N{index}")));
        let terminals: Vec<Terminal> = members
            .iter()
            .map(|pin| {
                let (at, layer) = pins[*pin];
                Terminal::around(at, layer, access)
            })
            .collect();
        nets.push(NetToRoute::new(id, terminals, width).with_clearance(clearance));
    }
    nets
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn build_grid(board: &Board) -> RouteGrid {
    let top = CopperLayer(0);
    let bottom = CopperLayer(3);
    let clearance = mmv("0.15");
    let width = mmv("0.1");
    let pitch = RouteGrid::required_pitch(width, clearance);

    let mut grid = RouteGrid::covering(
        board.outline,
        pitch,
        vec![
            LayerPlan::new(top, Preferred::Horizontal),
            LayerPlan::new(CopperLayer(1), Preferred::Vertical),
            LayerPlan::new(CopperLayer(2), Preferred::Horizontal),
            LayerPlan::new(bottom, Preferred::Vertical),
        ],
    )
    .expect("grid");

    // Outside the board.
    let world = Polygon::new(Contour::from_aabb(board.outline.inflated(mmv("10"))));
    let usable = Polygon::new(Contour::from_aabb(
        board.outline.inflated(-(clearance + width / 2)),
    ));
    let outside = copperweft_geom::difference(&[world], &[usable]);
    let forbidden = Forbidden::new(outside);
    for layer in 0..4 {
        grid.block_from(layer, &forbidden);
    }
    grid
}

#[test]
fn four_layers_and_a_hundred_nets_complete_above_ninety_five_percent() {
    let board = build_board();
    let mut netlist = Netlist::default();
    let nets = build_nets(&board, 100, &mut netlist);
    assert_eq!(nets.len(), 100, "could not build 100 nets");

    let grid = build_grid(&board);
    let report = AutoRouter::new(grid, RouteCost::default())
        .with_options(AutoRouteOptions {
            max_iterations: 40,
            ..AutoRouteOptions::default()
        })
        .route(&nets);

    let completion = report.completion() * 100.0;
    println!(
        "completion {completion:.1}% ({}/{}), vias {}, contested cells {}, iterations {}",
        report.routed.len(),
        nets.len(),
        report.via_count(),
        report.overused,
        report.iterations
    );
    for (net, failure) in report.failed.iter().take(5) {
        println!("  failed {net}: {failure}");
    }
    assert!(
        completion > 95.0,
        "fewer than 95% of the nets were routed: {completion:.1}%"
    );
    // If nothing is contested, the output really satisfies the clearance
    // (the property guaranteed by `a_complete_result_really_satisfies_clearance`).
    assert_eq!(report.overused, 0, "contested cells remain");
    assert!(report.is_complete());
}
