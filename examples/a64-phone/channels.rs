//! Inner-layer channel assignment for the 0.325 mm via lattice.
//! Each connection leaves a plated via and stays on one layer until the
//! next terminal. No extra via barrels are required. Integer grid units.
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    io::{self, BufRead},
};
const W: usize = 193;
const H: usize = 257;
const N: usize = W * H;
const L: usize = 8;
fn index(x: i32, y: i32) -> usize {
    assert!(x.abs() < 95 && y.abs() < 127);
    (y + 128) as usize * W + (x + 96) as usize
}
fn distance(a: usize, b: usize) -> usize {
    let dx = (a % W).abs_diff(b % W);
    let dy = (a / W).abs_diff(b / W);
    10 * dx.max(dy) + 4 * dx.min(dy)
}
fn main() {
    let mut args = std::env::args().skip(1);
    let x_max: usize = args.next().expect("x limit").parse().unwrap();
    let y_max: usize = args.next().expect("y limit").parse().unwrap();
    assert!(x_max <= 94 && y_max <= 126);
    let inside = |p: usize| (p % W).abs_diff(W / 2) <= x_max && (p / W).abs_diff(H / 2) <= y_max;
    let mut via = vec![0; N];
    let mut edges = vec![];
    for row in io::stdin().lock().lines() {
        let v: Vec<i32> = row
            .unwrap()
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        let a = index(v[1], v[2]);
        if v.len() == 3 {
            assert!(inside(a));
            assert_eq!(via[a], 0);
            via[a] = v[0];
        } else {
            edges.push((v[0], a, index(v[3], v[4]), v[5]));
        }
    }
    let mut owner = vec![0; N * L];
    // Opposite diagonals cannot share a unit square.
    let mut diagonal = vec![0; N * L];
    let mut cost = vec![usize::MAX; N * L];
    let mut prev = vec![0; N * L];
    let mut touched = vec![];
    for (id, a, b, preferred) in edges {
        for k in touched.drain(..) {
            cost[k] = usize::MAX;
        }
        let mut open = BinaryHeap::new();
        for l in 0..L {
            let k = l * N + a;
            // Prefer the same layer for both members of a high-speed pair.
            // A penalty allows a fallback in a blocked channel.
            cost[k] = if preferred == 0 || preferred as usize == l + 3 {
                0
            } else {
                400
            };
            prev[k] = k;
            touched.push(k);
            open.push(Reverse((distance(a, b) + cost[k], cost[k], k)));
        }
        let mut goal = None;
        while let Some(Reverse((_, g, k))) = open.pop() {
            if cost[k] != g {
                continue;
            }
            let p = k % N;
            if p == b {
                goal = Some(k);
                break;
            }
            for d in [1, W, W + 1, W - 1] {
                for t in [k + d, k - d] {
                    let q = t % N;
                    if !inside(q) {
                        continue;
                    }
                    if (via[q] != 0 && via[q] != id) || (owner[t] != 0 && owner[t] != id) {
                        continue;
                    }
                    let diag = d == W + 1 || d == W - 1;
                    if diag {
                        let left = k.min(t);
                        let cell = if d == W + 1 { left } else { left - 1 };
                        if diagonal[cell] != 0 && diagonal[cell] != id {
                            continue;
                        }
                        // A diagonal can pass only 0.230 mm from a corner.
                        if [k.min(t) + W, k.max(t) - W]
                            .iter()
                            .any(|c| via[c % N] != 0 && via[c % N] != id)
                        {
                            continue;
                        }
                    }
                    let turn = if prev[k] != k && prev[k] + t != 2 * k {
                        8
                    } else {
                        0
                    };
                    let ng = g + if diag { 14 } else { 10 } + turn;
                    if ng < cost[t] {
                        if cost[t] == usize::MAX {
                            touched.push(t);
                        }
                        cost[t] = ng;
                        prev[t] = k;
                        open.push(Reverse((ng + distance(q, b), ng, t)));
                    }
                }
            }
        }
        let Some(mut k) = goal else {
            println!("FAIL {id}");
            continue;
        };
        print!("{} {}", id, k / N + 3);
        let mut next = k;
        loop {
            let t = prev[k];
            owner[k] = id;
            let d = k.abs_diff(t);
            if d == W + 1 {
                diagonal[k.min(t)] = id;
            }
            if d == W - 1 {
                diagonal[k.min(t) - 1] = id;
            }
            if next == k || t == k || next + t != 2 * k {
                print!(" {} {}", (k % W) as i32 - 96, ((k % N) / W) as i32 - 128);
            }
            if t == k {
                break;
            }
            next = k;
            k = t;
        }
        println!();
    }
}
