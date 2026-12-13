//! The curves and surfaces a STEP file names, as things that can be asked
//! "where is the point at this parameter" and "what parameter is this point
//! at".
//!
//! A face of a solid is a piece of a surface cut out by curves. To split it
//! into triangles the curves are walked as points in space, the points are
//! carried onto the surface's own two coordinates (`u`, `v`), the piece is
//! split there as a flat shape, and the corners are carried back.

use core::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::mesh::V3;

pub(super) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn scaled(a: V3, by: f64) -> V3 {
    [a[0] * by, a[1] * by, a[2] * by]
}

pub(super) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub(super) fn distance(a: V3, b: V3) -> f64 {
    length(sub(a, b))
}

/// The direction of `a`, or `fallback` when `a` has no length.
pub(super) fn unit_or(a: V3, fallback: V3) -> V3 {
    let size = length(a);
    if size > 1e-300 {
        scaled(a, 1.0 / size)
    } else {
        fallback
    }
}

/// A count from a number that is known to be small and not negative.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Clamped to 1..=4096 before the conversion"
)]
pub(super) fn count(value: f64) -> usize {
    if value.is_finite() {
        value.ceil().clamp(1.0, 4096.0) as usize
    } else {
        1
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Counts of samples and control points: far below 2^52"
)]
pub(super) fn float(value: usize) -> f64 {
    value as f64
}

/// A position and three axes at right angles: `AXIS2_PLACEMENT_3D`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame {
    pub(super) origin: V3,
    pub(super) x: V3,
    pub(super) y: V3,
    pub(super) z: V3,
}

impl Frame {
    pub(super) const WORLD: Self = Self {
        origin: [0.0; 3],
        x: [1.0, 0.0, 0.0],
        y: [0.0, 1.0, 0.0],
        z: [0.0, 0.0, 1.0],
    };

    /// From the position, the z axis and a direction that is roughly x.
    /// **The x that was written is straightened** so that it is square to z,
    /// as the format says to.
    pub(super) fn new(origin: V3, axis: Option<V3>, reference: Option<V3>) -> Self {
        let z = unit_or(axis.unwrap_or([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
        let wanted = reference.unwrap_or(if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        });
        let square = sub(wanted, scaled(z, dot(wanted, z)));
        let x = if length(square) > 1e-12 {
            unit_or(square, [1.0, 0.0, 0.0])
        } else {
            // The reference lies along z: any direction square to z will do.
            let other = if z[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            unit_or(sub(other, scaled(z, dot(other, z))), [1.0, 0.0, 0.0])
        };
        Self {
            origin,
            x,
            y: cross(z, x),
            z,
        }
    }

    /// A point given along this frame's axes, in space.
    pub(super) fn out(&self, local: V3) -> V3 {
        add(
            self.origin,
            add(
                scaled(self.x, local[0]),
                add(scaled(self.y, local[1]), scaled(self.z, local[2])),
            ),
        )
    }

    /// A point in space, along this frame's axes.
    pub(super) fn local(&self, point: V3) -> V3 {
        let from = sub(point, self.origin);
        [dot(from, self.x), dot(from, self.y), dot(from, self.z)]
    }
}

/// How finely something round is cut, in millimetres off the true curve.
const SAG: f64 = 0.01;

/// The angle one straight piece of a circle of radius `radius` (millimetres)
/// covers. **Never coarser than 16 pieces a turn**, however small the circle:
/// a pin that is a hexagon reads as a hexagonal pin.
pub(super) fn angle_step(radius: f64) -> f64 {
    let radius = radius.abs().max(1e-9);
    let by_sag = if radius > SAG {
        2.0 * (1.0 - SAG / radius).acos()
    } else {
        PI
    };
    by_sag.clamp(PI / 24.0, PI / 8.0)
}

/// A spline curve or one direction of a spline surface: the degree and the
/// knots written out in full.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Knots {
    pub(super) degree: usize,
    pub(super) knots: Vec<f64>,
}

impl Knots {
    /// From the knots and how many times each is repeated. `None` when the
    /// numbers do not describe `points` control points.
    pub(super) fn new(
        degree: usize,
        values: &[f64],
        repeats: &[f64],
        points: usize,
    ) -> Option<Self> {
        if values.len() != repeats.len() || degree == 0 || points <= degree {
            return None;
        }
        let mut knots = Vec::new();
        for (value, times) in values.iter().zip(repeats) {
            for _ in 0..count(*times) {
                knots.push(*value);
            }
        }
        (knots.len() == points + degree + 1 && knots.windows(2).all(|pair| pair[0] <= pair[1]))
            .then_some(Self { degree, knots })
    }

    fn points(&self) -> usize {
        self.knots.len() - self.degree - 1
    }

    /// The parameters the curve runs between.
    pub(super) fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.points()])
    }

    /// The control points that count at `t`, as (index of the first, weights).
    fn basis(&self, t: f64) -> (usize, Vec<f64>) {
        let degree = self.degree;
        let (low, high) = self.domain();
        let t = t.clamp(low, high);
        // The span: the last knot interval that starts at or before `t`.
        let mut span = degree;
        while span + 1 < self.points() && self.knots[span + 1] <= t {
            span += 1;
        }
        let mut values = vec![0.0; degree + 1];
        let mut left = vec![0.0; degree + 1];
        let mut right = vec![0.0; degree + 1];
        values[0] = 1.0;
        for step in 1..=degree {
            left[step] = t - self.knots[span + 1 - step];
            right[step] = self.knots[span + step] - t;
            let mut saved = 0.0;
            for index in 0..step {
                let width = right[index + 1] + left[step - index];
                let share = if width.abs() > 1e-300 {
                    values[index] / width
                } else {
                    0.0
                };
                values[index] = saved + right[index + 1] * share;
                saved = left[step - index] * share;
            }
            values[step] = saved;
        }
        (span - degree, values)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spline {
    pub(super) knots: Knots,
    pub(super) points: Vec<V3>,
    /// One weight a control point when the curve is rational.
    pub(super) weights: Option<Vec<f64>>,
}

impl Spline {
    pub(super) fn point(&self, t: f64) -> V3 {
        let (first, basis) = self.knots.basis(t);
        let mut sum = [0.0; 3];
        let mut total = 0.0;
        for (offset, share) in basis.iter().enumerate() {
            let index = first + offset;
            let weight = share * self.weights.as_ref().map_or(1.0, |weights| weights[index]);
            sum = add(sum, scaled(self.points[index], weight));
            total += weight;
        }
        if total.abs() > 1e-300 {
            scaled(sum, 1.0 / total)
        } else {
            sum
        }
    }
}

/// A curve in space.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Curve {
    /// `point + t · direction`.
    Line {
        point: V3,
        direction: V3,
    },
    Circle {
        frame: Frame,
        radius: f64,
    },
    Ellipse {
        frame: Frame,
        first: f64,
        second: f64,
    },
    Spline(Spline),
    /// A kind this reader does not know. An edge on it is drawn straight
    /// between its two ends.
    Unknown,
}

impl Curve {
    pub(super) fn point(&self, t: f64) -> V3 {
        match self {
            Curve::Line { point, direction } => add(*point, scaled(*direction, t)),
            Curve::Circle { frame, radius } => frame.out([radius * t.cos(), radius * t.sin(), 0.0]),
            Curve::Ellipse {
                frame,
                first,
                second,
            } => frame.out([first * t.cos(), second * t.sin(), 0.0]),
            Curve::Spline(spline) => spline.point(t),
            Curve::Unknown => [0.0; 3],
        }
    }

    /// The length of one turn of the parameter, for a curve that closes on
    /// itself by going round.
    pub(super) fn period(&self) -> Option<f64> {
        matches!(self, Curve::Circle { .. } | Curve::Ellipse { .. }).then_some(TAU)
    }

    /// The angle on a circle or an ellipse at which `point` lies.
    fn angle_of(&self, point: V3) -> f64 {
        match self {
            Curve::Circle { frame, .. } => {
                let local = frame.local(point);
                local[1].atan2(local[0])
            }
            Curve::Ellipse {
                frame,
                first,
                second,
            } => {
                let local = frame.local(point);
                (local[1] / second.abs().max(1e-300)).atan2(local[0] / first.abs().max(1e-300))
            }
            _ => 0.0,
        }
    }

    /// The points of the piece of this curve from `from` to `to`, both ends
    /// included and exactly as given. `forward` is whether the piece runs the
    /// way the curve's parameter grows. `unit` is the millimetres in one unit
    /// of the file.
    pub(super) fn between(&self, from: V3, to: V3, forward: bool, unit: f64) -> Vec<V3> {
        let closed = distance(from, to) <= 1e-9 * (1.0 + length(from));
        match self {
            Curve::Line { .. } | Curve::Unknown => vec![from, to],
            Curve::Circle { radius, .. } => {
                self.arc(from, to, forward, closed, angle_step(radius * unit))
            }
            Curve::Ellipse { first, second, .. } => self.arc(
                from,
                to,
                forward,
                closed,
                angle_step(first.abs().max(second.abs()) * unit),
            ),
            Curve::Spline(spline) => spline_between(spline, from, to, forward, closed),
        }
    }

    fn arc(&self, from: V3, to: V3, forward: bool, closed: bool, step: f64) -> Vec<V3> {
        let start = self.angle_of(from);
        let end = self.angle_of(to);
        let sweep = if closed {
            if forward { TAU } else { -TAU }
        } else if forward {
            (end - start).rem_euclid(TAU)
        } else {
            -(start - end).rem_euclid(TAU)
        };
        let pieces = count(sweep.abs() / step);
        let mut points = Vec::with_capacity(pieces + 1);
        points.push(from);
        for index in 1..pieces {
            points.push(self.point(start + sweep * float(index) / float(pieces)));
        }
        points.push(to);
        points
    }
}

fn spline_between(spline: &Spline, from: V3, to: V3, forward: bool, closed: bool) -> Vec<V3> {
    let (low, high) = spline.knots.domain();
    let whole = if spline.knots.degree == 1 {
        spline.points.len() - 1
    } else {
        (spline.points.len() * 4).clamp(8, 64)
    };
    let fine = whole * 8;
    let at = |index: usize| low + (high - low) * float(index) / float(fine);
    let nearest = |target: V3| {
        (0..=fine)
            .map(|index| (index, distance(spline.point(at(index)), target)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(low, |(index, _)| at(index))
    };
    let (start, end) = if closed {
        if forward { (low, high) } else { (high, low) }
    } else {
        (nearest(from), nearest(to))
    };
    let loops = distance(spline.point(low), spline.point(high)) <= 1e-9 * (1.0 + length(from));
    // A curve that closes on itself may be walked across its seam.
    let mut legs = vec![(start, end)];
    if !closed && loops {
        if forward && end < start {
            legs = vec![(start, high), (low, end)];
        } else if !forward && end > start {
            legs = vec![(start, low), (high, end)];
        }
    }
    let mut points = vec![from];
    for (leg_start, leg_end) in legs {
        let pieces = count(float(whole) * (leg_end - leg_start).abs() / (high - low).max(1e-300));
        for index in 1..=pieces {
            points.push(
                spline.point(leg_start + (leg_end - leg_start) * float(index) / float(pieces)),
            );
        }
    }
    if let Some(last) = points.last_mut() {
        *last = to;
    }
    if points.len() < 2 {
        points.push(to);
    }
    points
}

/// A spline surface: a grid of control points.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Patch {
    pub(super) u: Knots,
    pub(super) v: Knots,
    /// `points[i][j]`: `i` along u, `j` along v.
    pub(super) points: Vec<Vec<V3>>,
    pub(super) weights: Option<Vec<Vec<f64>>>,
}

impl Patch {
    fn point(&self, u: f64, v: f64) -> V3 {
        let (first_u, basis_u) = self.u.basis(u);
        let (first_v, basis_v) = self.v.basis(v);
        let mut sum = [0.0; 3];
        let mut total = 0.0;
        for (i, share_u) in basis_u.iter().enumerate() {
            for (j, share_v) in basis_v.iter().enumerate() {
                let (row, column) = (first_u + i, first_v + j);
                let weight = share_u
                    * share_v
                    * self
                        .weights
                        .as_ref()
                        .map_or(1.0, |weights| weights[row][column]);
                sum = add(sum, scaled(self.points[row][column], weight));
                total += weight;
            }
        }
        if total.abs() > 1e-300 {
            scaled(sum, 1.0 / total)
        } else {
            sum
        }
    }
}

/// A surface in space.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Surface {
    Plane(Frame),
    Cylinder {
        frame: Frame,
        radius: f64,
    },
    /// The radius is `radius` at the frame's origin and grows by
    /// `tan(half_angle)` for every unit along the axis.
    Cone {
        frame: Frame,
        radius: f64,
        half_angle: f64,
    },
    Sphere {
        frame: Frame,
        radius: f64,
    },
    Torus {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    Patch(Patch),
    /// `curve` pushed along `direction` (a unit direction): u runs along the
    /// curve, v along the push.
    Extrusion {
        curve: Curve,
        direction: V3,
    },
    /// `curve` turned about the z axis of `frame`: u is the angle, v runs
    /// along the curve.
    Revolution {
        curve: Curve,
        frame: Frame,
    },
    /// A kind this reader does not know. A face on it is drawn flat.
    Unknown,
}

/// What splitting a face needs to know about its surface's two coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Chart {
    /// The length of one turn of each coordinate, when it goes round.
    pub(super) period: [Option<f64>; 2],
    /// Roughly how many units of length one unit of each coordinate covers.
    pub(super) reach: [f64; 2],
    /// How wide a strip of each coordinate may be before the triangles stop
    /// following the surface. `None` when the surface is straight that way.
    pub(super) step: [Option<f64>; 2],
}

/// A point on a surface: both coordinates, or only `v` where every `u` is
/// the same point (the poles of a sphere, the tip of a cone).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum OnSurface {
    At([f64; 2]),
    Pole(f64),
}

/// The curve a swept surface is made from, with the range of its parameter
/// that the face at hand can reach.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sweep {
    low: f64,
    high: f64,
    /// The curve at evenly spaced parameters, flattened the way the sweep
    /// makes all its positions alike (see [`Surface::flattened`]).
    samples: Vec<[f64; 2]>,
}

/// A surface made ready for one face.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Fitted<'a> {
    surface: &'a Surface,
    pub(super) chart: Chart,
    sweep: Option<Sweep>,
    /// A grid of points of a [`Patch`], to start the search for a parameter.
    grid: Vec<([f64; 2], V3)>,
}

const SWEEP_SAMPLES: usize = 192;
const GRID: usize = 24;

impl Surface {
    /// The point at `(u, v)`.
    pub(super) fn point(&self, [u, v]: [f64; 2]) -> V3 {
        match self {
            Surface::Plane(frame) => frame.out([u, v, 0.0]),
            Surface::Cylinder { frame, radius } => {
                frame.out([radius * u.cos(), radius * u.sin(), v])
            }
            Surface::Cone {
                frame,
                radius,
                half_angle,
            } => {
                let around = radius + v * half_angle.tan();
                frame.out([around * u.cos(), around * u.sin(), v])
            }
            Surface::Sphere { frame, radius } => frame.out([
                radius * v.cos() * u.cos(),
                radius * v.cos() * u.sin(),
                radius * v.sin(),
            ]),
            Surface::Torus {
                frame,
                major,
                minor,
            } => {
                let around = major + minor * v.cos();
                frame.out([around * u.cos(), around * u.sin(), minor * v.sin()])
            }
            Surface::Patch(patch) => patch.point(u, v),
            Surface::Extrusion { curve, direction } => add(curve.point(u), scaled(*direction, v)),
            Surface::Revolution { curve, frame } => {
                let [x, y, z] = frame.local(curve.point(v));
                frame.out([x * u.cos() - y * u.sin(), x * u.sin() + y * u.cos(), z])
            }
            Surface::Unknown => [0.0; 3],
        }
    }

    /// For a swept surface: a point with the sweep taken out, so that every
    /// point the sweep carries one curve point through lands on one spot.
    fn flattened(&self, point: V3) -> [f64; 2] {
        match self {
            Surface::Extrusion { direction, .. } => {
                // Any two directions square to the push.
                let frame = Frame::new([0.0; 3], Some(*direction), None);
                [dot(point, frame.x), dot(point, frame.y)]
            }
            Surface::Revolution { frame, .. } => {
                let [x, y, z] = frame.local(point);
                [x.hypot(y), z]
            }
            _ => [0.0; 2],
        }
    }

    /// Makes the surface ready for a face whose edge passes through
    /// `boundary`. `unit` is the millimetres in one unit of the file.
    pub(super) fn fitted(&self, boundary: &[V3], unit: f64) -> Fitted<'_> {
        let far = |frame: &Frame| {
            boundary
                .iter()
                .map(|point| {
                    let [x, y, _] = frame.local(*point);
                    x.hypot(y)
                })
                .fold(1e-6, f64::max)
        };
        let mut sweep = None;
        let mut grid = Vec::new();
        let chart = match self {
            Surface::Plane(_) | Surface::Unknown => Chart {
                period: [None, None],
                reach: [1.0, 1.0],
                step: [None, None],
            },
            Surface::Cylinder { radius, .. } => Chart {
                period: [Some(TAU), None],
                reach: [radius.abs().max(1e-6), 1.0],
                step: [Some(angle_step(radius * unit)), None],
            },
            Surface::Cone { frame, .. } => {
                let widest = far(frame);
                Chart {
                    period: [Some(TAU), None],
                    reach: [widest, 1.0],
                    step: [Some(angle_step(widest * unit)), None],
                }
            }
            Surface::Sphere { radius, .. } => {
                let radius = radius.abs().max(1e-6);
                Chart {
                    period: [Some(TAU), None],
                    reach: [radius, radius],
                    step: [Some(angle_step(radius * unit)); 2],
                }
            }
            Surface::Torus { major, minor, .. } => {
                let outer = (major.abs() + minor.abs()).max(1e-6);
                let minor = minor.abs().max(1e-6);
                Chart {
                    period: [Some(TAU), Some(TAU)],
                    reach: [outer, minor],
                    step: [
                        Some(angle_step(outer * unit)),
                        Some(angle_step(minor * unit)),
                    ],
                }
            }
            Surface::Patch(patch) => {
                let (u0, u1) = patch.u.domain();
                let (v0, v1) = patch.v.domain();
                for i in 0..=GRID {
                    for j in 0..=GRID {
                        let at = [
                            u0 + (u1 - u0) * float(i) / float(GRID),
                            v0 + (v1 - v0) * float(j) / float(GRID),
                        ];
                        grid.push((at, patch.point(at[0], at[1])));
                    }
                }
                let size = grid
                    .iter()
                    .map(|(_, point)| distance(*point, grid[0].1))
                    .fold(1e-6, f64::max);
                let cells = |knots: &Knots, points: usize| {
                    if knots.degree == 1 {
                        points - 1
                    } else {
                        (points * 2).clamp(4, 24)
                    }
                };
                Chart {
                    period: [None, None],
                    reach: [
                        size / (u1 - u0).abs().max(1e-300),
                        size / (v1 - v0).abs().max(1e-300),
                    ],
                    step: [
                        Some((u1 - u0) / float(cells(&patch.u, patch.points.len()))),
                        Some(
                            (v1 - v0)
                                / float(cells(&patch.v, patch.points.first().map_or(2, Vec::len))),
                        ),
                    ],
                }
            }
            Surface::Extrusion { curve, .. } | Surface::Revolution { curve, .. } => {
                let (low, high, pieces) = curve_range(curve, boundary, unit);
                let samples: Vec<[f64; 2]> = (0..=SWEEP_SAMPLES)
                    .map(|index| {
                        let t = low + (high - low) * float(index) / float(SWEEP_SAMPLES);
                        self.flattened(curve.point(t))
                    })
                    .collect();
                let run: f64 = samples
                    .windows(2)
                    .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
                    .sum();
                sweep = Some(Sweep { low, high, samples });
                let along = (run / (high - low).abs().max(1e-300)).max(1e-9);
                let along_step = pieces.map(|pieces| (high - low) / float(pieces));
                match self {
                    Surface::Revolution { frame, .. } => {
                        let widest = far(frame);
                        Chart {
                            period: [Some(TAU), curve.period()],
                            reach: [widest, along],
                            step: [Some(angle_step(widest * unit)), along_step],
                        }
                    }
                    _ => Chart {
                        period: [curve.period(), None],
                        reach: [along, 1.0],
                        step: [along_step, None],
                    },
                }
            }
        };
        Fitted {
            surface: self,
            chart,
            sweep,
            grid,
        }
    }
}

/// The range of a swept curve's parameter that the face can reach, and how
/// many straight pieces that range needs (`None`: it is straight).
fn curve_range(curve: &Curve, boundary: &[V3], unit: f64) -> (f64, f64, Option<usize>) {
    match curve {
        Curve::Circle { radius, .. } => (0.0, TAU, Some(count(TAU / angle_step(radius * unit)))),
        Curve::Ellipse { first, second, .. } => (
            0.0,
            TAU,
            Some(count(
                TAU / angle_step(first.abs().max(second.abs()) * unit),
            )),
        ),
        Curve::Spline(spline) => {
            let (low, high) = spline.knots.domain();
            let pieces = if spline.knots.degree == 1 {
                spline.points.len() - 1
            } else {
                (spline.points.len() * 4).clamp(8, 64)
            };
            (low, high, Some(pieces))
        }
        Curve::Line { point, direction } => {
            // A line has no ends of its own: as far as the face reaches.
            let size = length(*direction).max(1e-300);
            let reach = boundary
                .iter()
                .map(|at| distance(*at, *point))
                .fold(0.0, f64::max)
                / size;
            (-reach * 1.01 - 1e-9, reach * 1.01 + 1e-9, None)
        }
        Curve::Unknown => (0.0, 1.0, None),
    }
}

impl Fitted<'_> {
    pub(super) fn point(&self, at: [f64; 2]) -> V3 {
        self.surface.point(at)
    }

    /// The coordinates of `point`, which lies on the surface (or close).
    pub(super) fn locate(&self, point: V3) -> OnSurface {
        match self.surface {
            Surface::Plane(frame) => {
                let [x, y, _] = frame.local(point);
                OnSurface::At([x, y])
            }
            Surface::Cylinder { frame, .. } => {
                let [x, y, z] = frame.local(point);
                OnSurface::At([y.atan2(x), z])
            }
            Surface::Cone {
                frame,
                radius,
                half_angle,
            } => {
                let [x, y, z] = frame.local(point);
                let around = radius + z * half_angle.tan();
                if x.hypot(y) <= 1e-9 * (1.0 + radius.abs()) {
                    OnSurface::Pole(z)
                } else if around < 0.0 {
                    // The other half of the double cone.
                    OnSurface::At([(-y).atan2(-x), z])
                } else {
                    OnSurface::At([y.atan2(x), z])
                }
            }
            Surface::Sphere { frame, radius } => {
                let [x, y, z] = frame.local(point);
                let radius = radius.abs().max(1e-300);
                let height = (z / radius).clamp(-1.0, 1.0).asin();
                if x.hypot(y) <= 1e-9 * radius {
                    OnSurface::Pole(height)
                } else {
                    OnSurface::At([y.atan2(x), height])
                }
            }
            Surface::Torus { frame, major, .. } => {
                let [x, y, z] = frame.local(point);
                OnSurface::At([y.atan2(x), z.atan2(x.hypot(y) - major)])
            }
            Surface::Patch(patch) => OnSurface::At(self.search(patch, point)),
            Surface::Extrusion { curve, direction } => {
                let u = self.along(self.surface.flattened(point));
                OnSurface::At([u, dot(sub(point, curve.point(u)), *direction)])
            }
            Surface::Revolution { curve, frame } => {
                let v = self.along(self.surface.flattened(point));
                let [x, y, _] = frame.local(point);
                let [cx, cy, _] = frame.local(curve.point(v));
                if x.hypot(y) <= 1e-9 || cx.hypot(cy) <= 1e-9 {
                    // On the axis: every angle is this one point.
                    OnSurface::Pole(v)
                } else {
                    OnSurface::At([(y.atan2(x) - cy.atan2(cx)).rem_euclid(TAU), v])
                }
            }
            Surface::Unknown => OnSurface::At([0.0; 2]),
        }
    }

    /// The parameter of the swept curve nearest to a flattened point.
    fn along(&self, target: [f64; 2]) -> f64 {
        let Some(sweep) = &self.sweep else {
            return 0.0;
        };
        let (Surface::Extrusion { curve, .. } | Surface::Revolution { curve, .. }) = self.surface
        else {
            return 0.0;
        };
        let off = |at: [f64; 2]| (at[0] - target[0]).hypot(at[1] - target[1]);
        let best = sweep
            .samples
            .iter()
            .enumerate()
            .min_by(|a, b| off(*a.1).total_cmp(&off(*b.1)))
            .map_or(0, |(index, _)| index);
        let width = (sweep.high - sweep.low) / float(SWEEP_SAMPLES);
        let middle = sweep.low + width * float(best);
        // Narrow down between the two neighbours of the nearest sample.
        let mut low = (middle - width).max(sweep.low);
        let mut high = (middle + width).min(sweep.high);
        let miss = |t: f64| off(self.surface.flattened(curve.point(t)));
        for _ in 0..40 {
            let third = (high - low) / 3.0;
            if miss(low + third) < miss(high - third) {
                high -= third;
            } else {
                low += third;
            }
        }
        (low + high) / 2.0
    }

    /// The coordinates on a spline surface nearest to `point`: from the
    /// nearest point of the grid, by Newton's method.
    fn search(&self, patch: &Patch, point: V3) -> [f64; 2] {
        let (u0, u1) = patch.u.domain();
        let (v0, v1) = patch.v.domain();
        let mut at = self
            .grid
            .iter()
            .min_by(|a, b| distance(a.1, point).total_cmp(&distance(b.1, point)))
            .map_or([u0, v0], |(at, _)| *at);
        let du = (u1 - u0) * 1e-6;
        let dv = (v1 - v0) * 1e-6;
        for _ in 0..24 {
            let here = patch.point(at[0], at[1]);
            let miss = sub(point, here);
            // Central differences, one-sided at the edge of the surface.
            let (ua, ub) = ((at[0] - du).max(u0), (at[0] + du).min(u1));
            let (va, vb) = ((at[1] - dv).max(v0), (at[1] + dv).min(v1));
            let along_u = scaled(
                sub(patch.point(ub, at[1]), patch.point(ua, at[1])),
                1.0 / (ub - ua).max(1e-300),
            );
            let along_v = scaled(
                sub(patch.point(at[0], vb), patch.point(at[0], va)),
                1.0 / (vb - va).max(1e-300),
            );
            let (a, b, c) = (
                dot(along_u, along_u),
                dot(along_u, along_v),
                dot(along_v, along_v),
            );
            let (p, q) = (dot(along_u, miss), dot(along_v, miss));
            let bottom = a * c - b * b;
            if bottom.abs() <= 1e-300 {
                break;
            }
            let step = [(p * c - q * b) / bottom, (q * a - p * b) / bottom];
            at = [
                (at[0] + step[0]).clamp(u0, u1),
                (at[1] + step[1]).clamp(v0, v1),
            ];
            if step[0].abs() <= (u1 - u0) * 1e-10 && step[1].abs() <= (v1 - v0) * 1e-10 {
                break;
            }
        }
        at
    }

    /// The `v` of the place where every `u` is one point, nearest to `v`.
    /// `None` for a surface that has no such place.
    pub(super) fn pole_near(&self, v: f64) -> Option<f64> {
        match self.surface {
            Surface::Sphere { .. } => Some(if v >= 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 }),
            Surface::Cone {
                radius, half_angle, ..
            } => {
                let slope = half_angle.tan();
                (slope.abs() > 1e-12).then(|| -radius / slope)
            }
            _ => None,
        }
    }

    /// The whole of a surface that closes on itself with no edge at all.
    pub(super) fn whole(&self) -> Option<[[f64; 2]; 2]> {
        match self.surface {
            Surface::Sphere { .. } => Some([[0.0, -FRAC_PI_2], [TAU, FRAC_PI_2]]),
            Surface::Torus { .. } => Some([[0.0, 0.0], [TAU, TAU]]),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        distance(a, b) < 1e-9
    }

    #[test]
    fn a_frame_straightens_the_x_it_was_given() {
        let frame = Frame::new(
            [1.0, 2.0, 3.0],
            Some([0.0, 0.0, 2.0]),
            Some([1.0, 0.0, 1.0]),
        );
        assert!(close(frame.x, [1.0, 0.0, 0.0]));
        assert!(close(frame.y, [0.0, 1.0, 0.0]));
        assert!(close(frame.out([1.0, 1.0, 1.0]), [2.0, 3.0, 4.0]));
        assert!(close(frame.local([2.0, 3.0, 4.0]), [1.0, 1.0, 1.0]));
    }

    /// A quarter of a circle, walked each way round.
    #[test]
    fn an_arc_goes_the_way_it_is_told() {
        let circle = Curve::Circle {
            frame: Frame::WORLD,
            radius: 1.0,
        };
        let (east, north) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let short = circle.between(east, north, true, 1.0);
        assert_eq!(short.first(), Some(&east));
        assert_eq!(short.last(), Some(&north));
        assert!(
            short
                .iter()
                .all(|point| point[0] >= -1e-9 && point[1] >= -1e-9)
        );
        // The other way round is the long way: three quarters.
        let long = circle.between(east, north, false, 1.0);
        assert!(long.len() > short.len() * 2);
        assert!(long.iter().any(|point| point[0] < -0.9));
        // The same point at both ends is the whole circle.
        let whole = circle.between(east, east, true, 1.0);
        assert!(whole.len() >= 17);
        assert!(
            whole
                .iter()
                .all(|point| (length(*point) - 1.0).abs() < 1e-9)
        );
    }

    /// A quarter circle written as a rational spline is a quarter circle.
    #[test]
    fn a_rational_spline_is_followed() {
        let weight = core::f64::consts::FRAC_1_SQRT_2;
        let spline = Spline {
            knots: Knots::new(2, &[0.0, 1.0], &[3.0, 3.0], 3).expect("the knots"),
            points: vec![[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            weights: Some(vec![1.0, weight, 1.0]),
        };
        for index in 0..=10 {
            let point = spline.point(f64::from(index) / 10.0);
            assert!((length(point) - 1.0).abs() < 1e-12, "{point:?}");
        }
        assert!(close(spline.point(0.0), [1.0, 0.0, 0.0]));
        assert!(close(spline.point(1.0), [0.0, 1.0, 0.0]));
    }

    #[test]
    fn knots_that_do_not_fit_the_points_are_refused() {
        assert!(Knots::new(2, &[0.0, 1.0], &[3.0, 3.0], 4).is_none());
        assert!(Knots::new(2, &[0.0, 1.0], &[3.0], 3).is_none());
    }

    /// Every kind of surface gives back the coordinates a point was made at.
    #[test]
    fn a_point_is_found_again_on_its_surface() {
        let frame = Frame::new(
            [0.5, -1.0, 2.0],
            Some([0.0, 1.0, 1.0]),
            Some([1.0, 0.0, 0.0]),
        );
        let line = Curve::Line {
            point: [1.0, 0.0, 0.0],
            direction: [0.5, 0.0, 1.0],
        };
        let patch = Patch {
            u: Knots::new(2, &[0.0, 1.0], &[3.0, 3.0], 3).expect("u"),
            v: Knots::new(1, &[0.0, 2.0], &[2.0, 2.0], 2).expect("v"),
            points: vec![
                vec![[0.0, 0.0, 0.0], [0.0, 3.0, 0.0]],
                vec![[1.0, 0.0, 1.5], [1.0, 3.0, 1.0]],
                vec![[2.0, 0.0, 0.0], [2.0, 3.0, 0.5]],
            ],
            weights: None,
        };
        let surfaces = [
            Surface::Plane(frame),
            Surface::Cylinder { frame, radius: 0.7 },
            Surface::Cone {
                frame,
                radius: 1.0,
                half_angle: 0.3,
            },
            Surface::Sphere { frame, radius: 2.0 },
            Surface::Torus {
                frame,
                major: 3.0,
                minor: 0.5,
            },
            Surface::Patch(patch),
            Surface::Extrusion {
                curve: Curve::Circle { frame, radius: 1.2 },
                direction: frame.z,
            },
            Surface::Revolution {
                curve: line,
                frame: Frame::WORLD,
            },
        ];
        for surface in &surfaces {
            let at = [0.8, 0.4];
            let point = surface.point(at);
            let fitted = surface.fitted(&[point, surface.point([0.1, 0.2])], 1.0);
            let OnSurface::At(found) = fitted.locate(point) else {
                panic!("{surface:?}: not a pole");
            };
            assert!(
                distance(fitted.point(found), point) < 1e-6,
                "{surface:?}: {found:?}"
            );
            assert!(
                (found[0] - at[0]).abs() < 1e-5 && (found[1] - at[1]).abs() < 1e-5,
                "{surface:?}: {found:?}"
            );
        }
    }

    #[test]
    fn the_top_of_a_sphere_is_a_pole() {
        let sphere = Surface::Sphere {
            frame: Frame::WORLD,
            radius: 2.0,
        };
        let fitted = sphere.fitted(&[], 1.0);
        assert_eq!(fitted.locate([0.0, 0.0, 2.0]), OnSurface::Pole(FRAC_PI_2));
        assert_eq!(fitted.pole_near(1.0), Some(FRAC_PI_2));
        assert_eq!(fitted.pole_near(-1.0), Some(-FRAC_PI_2));
    }
}
