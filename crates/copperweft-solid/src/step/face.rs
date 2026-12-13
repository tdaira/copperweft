//! One face of a solid, as triangles.
//!
//! A face is a piece of a surface inside one or more closed loops of edges.
//! The loops are carried onto the surface's own two coordinates, where the
//! face is a flat shape; the flat shape is cut into strips narrow enough to
//! follow the surface, the strips into triangles, and the corners are
//! carried back into space.
//!
//! # A surface that goes round
//!
//! On a cylinder the coordinate around the axis has no beginning. A loop is
//! therefore **unrolled as it is walked**: each point takes the angle nearest
//! to the one before it, so a loop comes out in one piece wherever on the
//! cylinder it lies. Walked this way, a loop that goes once round the axis
//! does not come back to the angle it started from — it ends one full turn
//! on. Two such loops are the two rims of a band, and the band is closed by
//! cutting it open along a line of constant angle.
//!
//! # Which side is the inside
//!
//! **A point is inside the face when an odd number of loops go round it.**
//! The direction the loops were written in is not used, and neither is the
//! side of the face that points outwards: the picture lights both sides.

use copperweft_geom::{Contour, Point, Polygon};

use super::shape::{Fitted, Frame, OnSurface, Surface, count, cross, float, length, sub};
use crate::mesh::V3;

/// A loop on the surface's coordinates, unrolled.
struct Ring {
    points: Vec<[f64; 2]>,
    /// How many whole turns of each coordinate the loop makes before it
    /// closes.
    turns: [i32; 2],
}

fn near(value: f64, reference: f64, period: Option<f64>) -> f64 {
    match period {
        Some(period) => value + period * ((reference - value) / period).round(),
        None => value,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "A count of turns: a loop of a few hundred points cannot make more than a few"
)]
fn turns(by: f64, period: Option<f64>) -> i32 {
    period.map_or(0, |period| (by / period).round().clamp(-8.0, 8.0) as i32)
}

fn ring(fitted: &Fitted<'_>, points: &[V3]) -> Option<Ring> {
    let period = fitted.chart.period;
    let located: Vec<OnSurface> = points.iter().map(|point| fitted.locate(*point)).collect();
    // Start at a point whose two coordinates are both known.
    let start = located
        .iter()
        .position(|at| matches!(at, OnSurface::At(_)))?;
    let total = located.len();
    let around = |index: usize| located[(start + index) % total];
    let OnSurface::At(first) = around(0) else {
        return None;
    };
    let mut out = vec![first];
    let mut last = first;
    for index in 1..total {
        match around(index) {
            OnSurface::At(at) => {
                last = [
                    near(at[0], last[0], period[0]),
                    near(at[1], last[1], period[1]),
                ];
                out.push(last);
            }
            OnSurface::Pole(v) => {
                // Every u is this one point. The loop arrives at the u it
                // had, and leaves at the u of the point that follows.
                let next = (index + 1..=total)
                    .find_map(|later| match around(later) {
                        OnSurface::At(at) => Some(at[0]),
                        OnSurface::Pole(_) => None,
                    })
                    .unwrap_or(last[0]);
                out.push([last[0], v]);
                last = [near(next, last[0], period[0]), v];
                out.push(last);
            }
        }
    }
    let home = [
        near(first[0], last[0], period[0]),
        near(first[1], last[1], period[1]),
    ];
    Some(Ring {
        points: out,
        turns: [
            turns(home[0] - first[0], period[0]),
            turns(home[1] - first[1], period[1]),
        ],
    })
}

/// Twice the area of a closed run of points; the sign is the direction.
fn area_2x(points: &[[f64; 2]]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum()
}

fn middle(points: &[[f64; 2]], axis: usize) -> f64 {
    let low = points.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
    let high = points
        .iter()
        .map(|p| p[axis])
        .fold(f64::NEG_INFINITY, f64::max);
    (low + high) / 2.0
}

fn moved(points: &[[f64; 2]], axis: usize, by: f64) -> Vec<[f64; 2]> {
    points
        .iter()
        .map(|point| {
            let mut point = *point;
            point[axis] += by;
            point
        })
        .collect()
}

/// A rim of a band — a loop that goes once round `axis` — as the run of
/// points from `from` to `from + period`, with a point exactly at each end.
fn rim(points: &[[f64; 2]], axis: usize, from: f64, period: f64) -> Vec<[f64; 2]> {
    let other = 1 - axis;
    // Bring the first point into the turn that starts at `from`.
    let shift = period * ((from - points[0][axis]) / period).ceil();
    let mut walk = moved(points, axis, shift);
    let mut again = walk[0];
    again[axis] += period;
    walk.push(again);
    let end = from + period;
    // Where the walk crosses the end of the turn.
    let crossing = walk
        .windows(2)
        .position(|pair| pair[1][axis] >= end)
        .unwrap_or(walk.len() - 2);
    let (a, b) = (walk[crossing], walk[crossing + 1]);
    let run = b[axis] - a[axis];
    let share = if run.abs() > 1e-300 {
        ((end - a[axis]) / run).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let across = a[other] + (b[other] - a[other]) * share;
    let corner = |along: f64| {
        let mut point = [0.0; 2];
        point[axis] = along;
        point[other] = across;
        point
    };
    let mut out = vec![corner(from)];
    // What lies past the crossing belongs to the start of the turn …
    out.extend(moved(&walk[crossing + 1..walk.len() - 1], axis, -period));
    // … and what lies before it follows.
    out.extend_from_slice(&walk[..=crossing]);
    out.push(corner(end));
    out
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Clamped to ±10^15 before the conversion"
)]
fn whole(value: f64) -> i64 {
    if value.is_finite() {
        value.round().clamp(-1e15, 1e15) as i64
    } else {
        0
    }
}

/// The flat shape, on a grid of whole numbers: `grid[axis]` steps to one
/// unit of the coordinate.
fn shape(contours: &[Vec<[f64; 2]>], grid: [f64; 2]) -> Vec<Polygon> {
    let mut region: Vec<Polygon> = Vec::new();
    for contour in contours {
        let mut points: Vec<Point> = contour
            .iter()
            .map(|at| Point::from_nm(whole(at[0] * grid[0]), whole(at[1] * grid[1])))
            .collect();
        points.dedup();
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() < 3 {
            continue;
        }
        let polygon = Polygon::new(Contour::from_points(points));
        if polygon.area_2x() == 0 {
            continue;
        }
        // Inside an odd number of loops.
        region = copperweft_geom::xor(&region, &[polygon]);
    }
    region
}

fn bounds(region: &[Polygon]) -> Option<[[i64; 2]; 2]> {
    let mut all = region.iter().map(Polygon::aabb);
    let first = all.next()?;
    let whole = all.fold(first, |sum, next| sum.union(next));
    Some([
        [whole.min().x.as_nm(), whole.min().y.as_nm()],
        [whole.max().x.as_nm(), whole.max().y.as_nm()],
    ])
}

fn band(axis: usize, from: i64, to: i64, [low, high]: [[i64; 2]; 2]) -> Polygon {
    let other = 1 - axis;
    let corner = |along: i64, across: i64| {
        let mut at = [0; 2];
        at[axis] = along;
        at[other] = across;
        Point::from_nm(at[0], at[1])
    };
    let (near, far) = (low[other] - 1, high[other] + 1);
    Polygon::new(Contour::from_points([
        corner(from, near),
        corner(to, near),
        corner(to, far),
        corner(from, far),
    ]))
}

/// Cuts a shape into strips of `width` across `axis`. One piece when the
/// surface is straight that way.
fn strips(region: Vec<Polygon>, axis: usize, width: Option<f64>) -> Vec<Vec<Polygon>> {
    let (Some(width), Some(frame)) = (width, bounds(&region)) else {
        return vec![region];
    };
    let (low, high) = (frame[0][axis], frame[1][axis]);
    let span = float(usize::try_from(high - low).unwrap_or(0));
    let pieces = count(span / width.max(1.0)).min(256);
    if pieces <= 1 {
        return vec![region];
    }
    (0..pieces)
        .map(|index| {
            let edge = |step: usize| low + whole(span * float(step) / float(pieces));
            let to = if index + 1 == pieces {
                high
            } else {
                edge(index + 1)
            };
            copperweft_geom::intersection(&region, &[band(axis, edge(index), to, frame)])
        })
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// The triangles of a face on `surface` inside `loops` (each a closed run of
/// points in space, the last joined to the first). `unit` is the millimetres
/// in one unit of the file.
pub(super) fn split(surface: &Surface, loops: &[Vec<V3>], unit: f64, out: &mut Vec<[V3; 3]>) {
    if matches!(surface, Surface::Unknown) {
        flat(loops, unit, out);
        return;
    }
    let boundary: Vec<V3> = loops.iter().flatten().copied().collect();
    let fitted = surface.fitted(&boundary, unit);
    let chart = fitted.chart;
    let rings: Vec<Ring> = loops
        .iter()
        .filter(|points| points.len() >= 2)
        .filter_map(|points| ring(&fitted, points))
        .collect();

    // The coordinate the rims of a band go round, when there are any.
    let axis = [0, 1]
        .into_iter()
        .find(|axis| rings.iter().any(|ring| ring.turns[*axis] != 0));
    if let Some(axis) = axis
        && rings.iter().any(|ring| ring.turns[1 - axis] != 0)
    {
        // A loop that goes round both ways at once: not a shape this can
        // unroll.
        flat(loops, unit, out);
        return;
    }

    let mut contours: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut window = None;
    if let Some(axis) = axis {
        let Some(period) = chart.period[axis] else {
            return;
        };
        let other = 1 - axis;
        let mut rims: Vec<Vec<[f64; 2]>> = rings
            .iter()
            .filter(|ring| ring.turns[axis] != 0)
            .map(|ring| {
                let mut points = ring.points.clone();
                if ring.turns[axis] < 0 {
                    points.reverse();
                }
                points
            })
            .collect();
        rims.sort_by(|a, b| middle(a, other).total_cmp(&middle(b, other)));
        let from = rims[0][0][axis];
        window = Some((axis, from, from + period));
        for pair in rims.chunks(2) {
            let mut contour = rim(&pair[0], axis, from, period);
            if let Some(second) = pair.get(1) {
                contour.extend(rim(second, axis, from, period).into_iter().rev());
            } else if let Some(pole) = fitted
                .pole_near(middle(&pair[0], other))
                .filter(|_| axis == 0)
            {
                // One rim only: a cap, closed at the pole.
                contour.push([from + period, pole]);
                contour.push([from, pole]);
            } else {
                continue;
            }
            contours.push(contour);
        }
        // A hole may lie across the line the band was cut open along: put it
        // on both sides, and keep what falls inside one turn.
        for ring in rings.iter().filter(|ring| ring.turns[axis] == 0) {
            let turn = ((from + period / 2.0 - middle(&ring.points, axis)) / period).round();
            for copy in [-1.0, 0.0, 1.0] {
                contours.push(moved(&ring.points, axis, (turn + copy) * period));
            }
        }
    } else {
        let size = |ring: &Ring| (area_2x(&ring.points) * chart.reach[0] * chart.reach[1]).abs();
        let nothing = rings.iter().map(size).sum::<f64>() * unit * unit < 1e-9;
        if let Some([low, high]) = fitted.whole().filter(|_| nothing) {
            // A sphere or a ring with no edge: all of it.
            contours.push(vec![low, [high[0], low[1]], high, [low[0], high[1]]]);
        } else if let Some(widest) = rings.iter().max_by(|a, b| size(a).total_cmp(&size(b))) {
            // A hole is unrolled on its own: bring it to the turn the
            // outside is in.
            for ring in &rings {
                let mut points = ring.points.clone();
                for (axis, period) in chart.period.into_iter().enumerate() {
                    if let Some(period) = period {
                        let apart = middle(&widest.points, axis) - middle(&points, axis);
                        points = moved(&points, axis, period * (apart / period).round());
                    }
                }
                contours.push(points);
            }
        }
    }

    // Whole numbers for the flat shape: a millionth of a millimetre a step.
    let grid = [chart.reach[0] * unit * 1e6, chart.reach[1] * unit * 1e6];
    let mut region = shape(&contours, grid);
    if let (Some((axis, from, to)), Some(frame)) = (window, bounds(&region)) {
        let turn = band(
            axis,
            whole(from * grid[axis]),
            whole(to * grid[axis]),
            frame,
        );
        region = copperweft_geom::intersection(&region, &[turn]);
    }
    for strip in strips(region, 0, chart.step[0].map(|step| step * grid[0])) {
        for cell in strips(strip, 1, chart.step[1].map(|step| step * grid[1])) {
            for polygon in &cell {
                for triangle in copperweft_geom::triangulate(polygon) {
                    out.push(triangle.map(|corner| {
                        fitted.point([
                            corner.x.to_f64(copperweft_units::Unit::Nm) / grid[0],
                            corner.y.to_f64(copperweft_units::Unit::Nm) / grid[1],
                        ])
                    }));
                }
            }
        }
    }
}

/// A face drawn as if it were flat: on the plane its loops lie nearest to.
fn flat(loops: &[Vec<V3>], unit: f64, out: &mut Vec<[V3; 3]>) {
    let Some(longest) = loops.iter().max_by_key(|points| points.len()) else {
        return;
    };
    if longest.len() < 3 {
        return;
    }
    // Newell's method: the normal of a loop that is not quite flat.
    let mut normal = [0.0; 3];
    for (a, b) in longest.iter().zip(longest.iter().cycle().skip(1)) {
        let sum = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        let gap = sub(*a, *b);
        normal = [
            normal[0] + gap[1] * sum[2],
            normal[1] + gap[2] * sum[0],
            normal[2] + gap[0] * sum[1],
        ];
    }
    if length(normal) <= 1e-300 {
        return;
    }
    let frame = Frame::new(longest[0], Some(normal), None);
    debug_assert!(length(cross(frame.x, frame.y)) > 0.5);
    let surface = Surface::Plane(frame);
    split(&surface, loops, unit, out);
}

#[cfg(test)]
mod tests {
    use core::f64::consts::{PI, TAU};

    use super::super::shape::{Curve, distance};
    use super::*;

    fn area(triangles: &[[V3; 3]]) -> f64 {
        triangles
            .iter()
            .map(|[a, b, c]| length(cross(sub(*b, *a), sub(*c, *a))) / 2.0)
            .sum()
    }

    fn circle(z: f64, radius: f64) -> Curve {
        Curve::Circle {
            frame: Frame::new([0.0, 0.0, z], None, None),
            radius,
        }
    }

    /// A square with a square hole: the hole is not filled.
    #[test]
    fn a_hole_in_a_flat_face_stays_open() {
        let square = |half: f64| {
            vec![
                [-half, -half, 1.0],
                [half, -half, 1.0],
                [half, half, 1.0],
                [-half, half, 1.0],
            ]
        };
        let mut out = Vec::new();
        split(
            &Surface::Plane(Frame::new([0.0, 0.0, 1.0], None, None)),
            &[square(2.0), square(1.0)],
            1.0,
            &mut out,
        );
        assert!((area(&out) - 12.0).abs() < 1e-6, "{}", area(&out));
        assert!(
            out.iter()
                .flatten()
                .all(|corner| (corner[2] - 1.0).abs() < 1e-9)
        );
    }

    /// The wall of a cylinder the way a CAD kernel writes it: one loop that
    /// runs up a seam, round the top, down the same seam, and back round the
    /// bottom.
    #[test]
    fn a_cylinder_wall_with_a_seam_goes_all_the_way_round() {
        let (radius, height) = (0.5, 2.0);
        let low = [radius, 0.0, 0.0];
        let high = [radius, 0.0, height];
        let mut points = vec![low];
        points.extend(circle(height, radius).between(high, high, true, 1.0));
        points.extend(circle(0.0, radius).between(low, low, false, 1.0));
        points.pop();
        let mut out = Vec::new();
        split(
            &Surface::Cylinder {
                frame: Frame::WORLD,
                radius,
            },
            &[points],
            1.0,
            &mut out,
        );
        let exact = TAU * radius * height;
        assert!((area(&out) / exact - 1.0).abs() < 0.02, "{}", area(&out));
        // Every corner is on the cylinder, and no triangle cuts through it.
        for triangle in &out {
            let centre = [0, 1, 2].map(|axis| triangle.iter().map(|c| c[axis]).sum::<f64>() / 3.0);
            assert!(centre[0].hypot(centre[1]) > radius * 0.95, "{triangle:?}");
            for corner in triangle {
                assert!((corner[0].hypot(corner[1]) - radius).abs() < 1e-6);
            }
        }
    }

    /// The same wall the way other programs write it: two loops, one round
    /// each rim, and no seam.
    #[test]
    fn a_cylinder_wall_between_two_rims_goes_all_the_way_round() {
        let (radius, height) = (0.5, 2.0);
        let rim_at = |z: f64, forward: bool| {
            let start = [radius, 0.0, z];
            let mut points = circle(z, radius).between(start, start, forward, 1.0);
            points.pop();
            points
        };
        let mut out = Vec::new();
        split(
            &Surface::Cylinder {
                frame: Frame::WORLD,
                radius,
            },
            &[rim_at(0.0, true), rim_at(height, false)],
            1.0,
            &mut out,
        );
        let exact = TAU * radius * height;
        assert!((area(&out) / exact - 1.0).abs() < 0.02, "{}", area(&out));
    }

    /// Half a sphere above one loop round the equator.
    #[test]
    fn a_cap_is_closed_at_the_pole() {
        let radius = 1.0;
        let start = [radius, 0.0, 0.3];
        let mut rim = circle(0.3, radius).between(start, start, true, 1.0);
        rim.pop();
        let sphere = Surface::Sphere {
            frame: Frame::WORLD,
            radius: (1.0f64 + 0.09).sqrt(),
        };
        let mut out = Vec::new();
        split(&sphere, &[rim], 1.0, &mut out);
        // The cap above z = 0.3 of a sphere of radius R: 2πR(R − 0.3).
        let big = (1.0f64 + 0.09).sqrt();
        let exact = TAU * big * (big - 0.3);
        assert!((area(&out) / exact - 1.0).abs() < 0.03, "{}", area(&out));
        assert!(out.iter().flatten().all(|corner| corner[2] > 0.3 - 1e-6));
    }

    /// A sphere written with no edge at all is the whole sphere.
    #[test]
    fn a_sphere_with_no_edge_is_whole() {
        let mut out = Vec::new();
        split(
            &Surface::Sphere {
                frame: Frame::WORLD,
                radius: 1.0,
            },
            &[],
            1.0,
            &mut out,
        );
        assert!(
            (area(&out) / (4.0 * PI) - 1.0).abs() < 0.03,
            "{}",
            area(&out)
        );
        assert!(
            out.iter()
                .flatten()
                .all(|c| (distance(*c, [0.0; 3]) - 1.0).abs() < 1e-6)
        );
    }

    /// A face on a surface this reader does not know is still drawn: flat,
    /// between its edges.
    #[test]
    fn a_face_on_an_unknown_surface_is_drawn_flat() {
        let mut out = Vec::new();
        split(
            &Surface::Unknown,
            &[vec![
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [2.0, 0.0, 3.0],
                [0.0, 0.0, 3.0],
            ]],
            1.0,
            &mut out,
        );
        assert!((area(&out) - 6.0).abs() < 1e-6);
    }
}
