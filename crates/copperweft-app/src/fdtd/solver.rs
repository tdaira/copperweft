//! 3-D Yee leapfrog with split-field absorbing layers. H is stored as Z0 H.
//! Lengths in mm, time in ns, electric fields in V/mm.
pub(super) mod radiation;
use super::{C, Error, Grid, PML, STOP, Z};
use copperweft_model::Board;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Default)]
struct Field {
    v: [f32; 3],
    split: [f32; 3],
}
#[derive(Clone, Copy)]
struct Axis {
    decay: f32,
    gain: f32,
}
fn coefficients(n: usize, courant: impl Fn(usize) -> f64, half: bool) -> Vec<Axis> {
    (0..n)
        .map(|i| {
            let courant = courant(i);
            let x = i as f64 + if half { 0.5 } else { 0. };
            let distance = x.min((n - 1) as f64 - x);
            let u = (1. - distance / PML as f64).max(0.);
            let loss = 3. * courant * u.powi(3);
            Axis {
                decay: (-loss).exp() as f32,
                gain: if loss == 0. {
                    courant as f32
                } else {
                    (courant * (-(-loss).exp_m1()) / loss) as f32
                },
            }
        })
        .collect()
}
struct AxisSet([Vec<Axis>; 3]);
impl AxisSet {
    fn new(g: &Grid, half: bool) -> Self {
        Self([0, 1, 2].map(|a| coefficients(g.n[a], |i| g.dt * C / g.spacing(a, i, half), half)))
    }
}
#[inline(always)]
fn curl<const MAGNETIC: bool>(
    out: &mut [Field],
    src: &[Field],
    inv: &[[f32; 3]],
    axes: &AxisSet,
    g: &Grid,
) {
    let [nx, ny, nz] = g.n;
    let plane = nx * ny;
    for z in 1..nz - 1 {
        let az = axes.0[2][z];
        for y in 1..ny - 1 {
            let ay = axes.0[1][y];
            let start = plane * z + nx * y;
            for (x, &ax) in axes.0[0].iter().enumerate().take(nx - 1).skip(1) {
                let i = start + x;
                // Both updates use here - neighbour: H uses the negative forward curl.
                let neighbor = |stride| if MAGNETIC { i + stride } else { i - stride };
                let a = src[i].v;
                let b = src[neighbor(1)].v;
                let c = src[neighbor(nx)].v;
                let d = src[neighbor(plane)].v;
                let f = &mut out[i];
                let eps = if MAGNETIC { [1.; 3] } else { inv[i] };
                let mut update = |k: usize, j: Axis, l: Axis, first: f32, second: f32| {
                    let old = f.split[k];
                    let next = j.decay * old + j.gain * first * eps[k];
                    f.v[k] = next + l.decay * (f.v[k] - old) - l.gain * second * eps[k];
                    f.split[k] = next;
                };
                update(0, ay, az, a[2] - c[2], a[1] - d[1]);
                update(1, az, ax, a[0] - d[0], a[2] - b[2]);
                update(2, ax, ay, a[1] - b[1], a[0] - c[0]);
            }
        }
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    pub e: [f32; 3],
    pub h: [f32; 3],
}
pub(super) struct Frame {
    pub time: f64,
    pub samples: Vec<Sample>,
}
#[derive(Clone, Copy)]
pub(super) struct Bin {
    pub point: [f64; 2],
    pub reactance: Option<f64>,
}
pub(super) fn crossings(curve: &[Bin]) -> impl Iterator<Item = [f64; 2]> + '_ {
    curve.windows(2).filter_map(|w| {
        let (x, y) = (w[0].reactance?, w[1].reactance?);
        if (x < 0.) == (y < 0.) || w[0].point[1] <= 0. || w[1].point[1] <= 0. {
            return None;
        }
        Some([0, 1].map(|i| w[0].point[i] + x / (x - y) * (w[1].point[i] - w[0].point[i])))
    })
}
pub(super) struct ResultSet {
    pub radiation: Option<radiation::Report>,
    pub grid: Grid,
    pub curve: Vec<Bin>,
    pub frames: Vec<Frame>,
    pub stride: usize,
    pub heights: [usize; 3],
    pub peaks: [f32; 2],
    pub residual: f64,
}
impl ResultSet {
    pub(super) fn provisional(&self) -> bool {
        self.grid.reduced_padding
            || self.residual > 0.02
            || self.curve.iter().any(|b| b.point[1] < -0.1)
    }
    pub(super) fn best(&self) -> Option<[f64; 2]> {
        self.curve
            .windows(3)
            .map(|w| [w[0].point, w[1].point, w[2].point])
            .filter(|w| w[1][1] > w[0][1] && w[1][1] >= w[2][1] && w[1][1] > 0.)
            .map(|w| w[1])
            .max_by(|a, b| a[1].total_cmp(&b[1]))
    }
}
pub(super) fn norm(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}
impl ResultSet {
    pub(super) fn locations(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let [nx, ny, _] = self.grid.n;
        let step = self.stride;
        (PML..ny - PML)
            .step_by(step)
            .flat_map(move |y| (PML..nx - PML).step_by(step).map(move |x| (x, y)))
    }
    fn record(&mut self, e: &[Field], h: &[Field], time: f64) {
        let g = self.grid;
        let mut samples = Vec::new();
        let offsets = [1, g.n[0], g.plane()];
        for dz in self.heights {
            for (x, y) in self.locations() {
                let i = (g.base + g.depth + dz) * g.plane() + x + y * g.n[0];
                // Average edge and face values onto the same spatial grid nodes.
                let sample = Sample {
                    e: [0, 1, 2].map(|a| (e[i].v[a] + e[i - offsets[a]].v[a]) * 500.),
                    h: [0, 1, 2].map(|a| {
                        let j = offsets[(a + 1) % 3];
                        let k = offsets[(a + 2) % 3];
                        (h[i].v[a] + h[i - j].v[a] + h[i - k].v[a] + h[i - j - k].v[a])
                            * (250. / Z as f32)
                    }),
                };
                for (peak, v) in self.peaks.iter_mut().zip([sample.e, sample.h]) {
                    *peak = peak.max(norm(v));
                }
                samples.push(sample);
            }
        }
        self.frames.push(Frame { time, samples });
    }
}
// A Thevenin generator with resistance R, applied across all z edges of the
// port. The same current passes through each edge. Centre the resistive
// current in time to keep even sub-cell sources passive.
fn excite(g: &Grid, e: &mut [Field], old: f64, source: f64) -> f64 {
    let free = voltage(g, e);
    let k = C * g.dt * Z / (g.er * g.cfg.pitch.powi(2) * g.cfg.resistance);
    let delta = k * (source - 0.5 * (old + free)) / (1. + 0.5 * k * g.top());
    for j in 0..g.depth {
        e[g.port + j * g.plane()].v[2] += delta as f32;
    }
    (old + free + delta * g.top()) * 0.5
}
fn voltage(g: &Grid, e: &[Field]) -> f64 {
    (0..g.depth)
        .map(|k| f64::from(e[g.port + k * g.plane()].v[2]) * g.dz)
        .sum()
}
// At reference impedance R, I=(Vs-V)/R. Twice the incident and reflected
// travelling voltages are Vs and 2V-Vs. Use the SAME half-step for both.
fn spectrum(
    resistance: f64,
    samples: &[[f64; 2]],
    dt: f64,
    [lo, hi]: [f64; 2],
) -> Result<Vec<Bin>, Error> {
    (0..=200)
        .map(|k| {
            let f = lo + (hi - lo) * f64::from(k) / 200.;
            let angle = -std::f64::consts::TAU * f * dt;
            let mut re = [0.; 2];
            let mut im = [0.; 2];
            for (i, v) in samples.iter().enumerate() {
                let (s, c) = (angle * i as f64).sin_cos();
                for j in 0..2 {
                    re[j] += v[j] * c;
                    im[j] += v[j] * s;
                }
            }
            let a = re[0].hypot(im[0]);
            let b = re[1].hypot(im[1]);
            if !a.is_finite() || a < 1e-9 || !b.is_finite() {
                return Err(Error::Unstable);
            }
            // Z_in = R (A+B)/(A-B). Skip poles where current vanishes.
            let den = (re[0] - re[1]).powi(2) + (im[0] - im[1]).powi(2);
            let reactance = (den > 1e-12 * a * a)
                .then(|| 2. * resistance * (im[1] * re[0] - im[0] * re[1]) / den);
            Ok(Bin {
                point: [f, -20. * (b / a).max(1e-6).log10()],
                reactance,
            })
        })
        .collect()
}
pub(super) fn sample_interval(steps: usize) -> usize {
    steps.div_ceil(144).max(1)
}
pub(super) fn run(board: &Board, g: Grid, progress: &AtomicUsize) -> Result<ResultSet, Error> {
    simulate(board, g, progress, true)
}
pub(super) fn simulate(
    board: &Board,
    g: Grid,
    progress: &AtomicUsize,
    record: bool,
) -> Result<ResultSet, Error> {
    let super::Material { inv, columns } = g.material(board, progress)?;
    super::checkpoint(progress)?;
    let mut monitor = g
        .cfg
        .radiation_ghz
        .map(|f| radiation::Monitor::new(&g, &inv, &columns, f));
    let mut e = vec![Field::default(); inv.len()];
    super::checkpoint(progress)?;
    let mut h = e.clone();
    let ae = AxisSet::new(&g, false);
    let ah = AxisSet::new(&g, true);
    let mut waves = Vec::with_capacity(g.steps);
    let [lo, hi] = g.cfg.band;
    let stride = g.n[0].max(g.n[1]).div_ceil(68);
    let mut result = ResultSet {
        radiation: None,
        grid: g,
        curve: vec![],
        frames: vec![],
        stride,
        heights: [1, (g.base - PML) / 2, g.base - PML - 1],
        peaks: [0.; 2],
        residual: 0.,
    };
    let every = sample_interval(g.steps);
    let tail = g.steps / 3;
    let mut before_taper = None;
    let window = |i: usize| {
        if i < g.steps - tail {
            1.
        } else {
            0.5 + 0.5 * (std::f64::consts::PI * (i - (g.steps - tail)) as f64 / tail as f64).cos()
        }
    };
    for step in 0..g.steps {
        if progress.load(Ordering::Relaxed) == STOP {
            return Err(Error::Stopped);
        }
        let t = (step as f64 + 0.5) * g.dt;
        let offset = t - 4. * g.tau;
        let vs =
            (-(offset / g.tau).powi(2)).exp() * (std::f64::consts::PI * (lo + hi) * offset).cos();
        let old = voltage(&g, &e);
        curl::<true>(&mut h, &e, &inv, &ah, &g);
        curl::<false>(&mut e, &h, &inv, &ae, &g);
        if let Some(m) = &monitor {
            m.damp(&g, &mut e);
        }
        let measured = excite(&g, &mut e, old, vs);
        if !measured.is_finite() || measured.abs() > 100. {
            return Err(Error::Unstable);
        }
        if let Some(m) = &mut monitor {
            // The port can look quiet while energy still moves inside the board.
            // Snapshot three powers once, without duplicating any field arrays.
            if step == g.steps - tail {
                before_taper = Some(m.powers(&g, &waves));
            }
            m.record(&g, &e, &h, t, window(step));
        }
        waves.push([vs, 2. * measured - vs]);
        if step % every == 0 {
            if record {
                result.record(&e, &h, t + 0.5 * g.dt);
            }
            if progress.swap(step * 100 / g.steps, Ordering::Relaxed) == STOP {
                return Err(Error::Stopped);
            }
        }
    }

    result.residual = waves[g.steps * 9 / 10..]
        .iter()
        .map(|w| w[1].abs())
        .fold(0., f64::max);
    // Reduce spectral leakage from truncating an unfinished ring-down.
    for (i, v) in waves.iter_mut().enumerate().skip(g.steps - tail) {
        *v = v.map(|x| x * window(i));
    }
    result.curve = spectrum(g.cfg.resistance, &waves, g.dt, g.cfg.band)?;
    if let (Some(m), Some(early)) = (monitor, before_taper)
        && let Some(mut report) = m.finish(&g, &waves, &early, progress)?
    {
        report.provisional |= result.provisional();
        result.radiation = Some(report);
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fdtd_return_loss_on_known_loads() {
        for (r, target) in [(0., 0.), (50., 120.), (150., 6.020599913)] {
            let v = r / (50. + r);
            let curve = spectrum(50., &[[1., 2. * v - 1.]], 0.01, [1., 5.]).unwrap();
            assert!(curve.iter().all(|p| (p.point[1] - target).abs() < 1e-6));
        }
    }

    #[test]
    fn fdtd_delayed_reflection() {
        // Half-amplitude reflection delayed by 0.1 ns. At 2.5 GHz,
        // gamma = -j/2, so Z = 30 - j40 ohms. At 5 GHz it is real.
        let bins = spectrum(50., &[[1., 0.], [0., 0.5]], 0.1, [2.5, 7.5]).unwrap();
        assert!((bins[0].reactance.unwrap() + 40.).abs() < 1e-8);
        assert!((crossings(&bins).next().unwrap()[0] - 5.).abs() < 1e-8);
    }

    // A unit square of vacuum TEM line looking into two semi-infinite
    // branches has input resistance Z0/2. Mirror the transverse neighbours
    // to simulate uniform parallel plates. Run long enough for end echoes
    // to reach the source, so this also exercises the absorbing layers.
    #[test]
    fn fdtd_matched_tem_line() {
        let n = 65;
        let plane = 3 * n;
        let port = plane + n + n / 2;
        let g = Grid {
            reduced_padding: false,
            pad: 0,
            air_min_mm: [0.; 3],
            n: [n, 3, 3],
            cfg: super::super::Config {
                resistance: Z / 2.,
                ..Default::default()
            },
            dz: 1.,
            dt: 0.5 / C,
            origin: [0.; 2],
            port,
            base: 1,
            depth: 1,
            er: 1.,
            steps: 700,
            tau: 0.05,
        };
        let axes = |half| {
            AxisSet([
                coefficients(n, |_| 0.5, half),
                vec![
                    Axis {
                        decay: 1.,
                        gain: 0.5
                    };
                    3
                ],
                vec![
                    Axis {
                        decay: 1.,
                        gain: 0.5
                    };
                    3
                ],
            ])
        };
        let (ae, ah) = (axes(false), axes(true));
        let mut e = vec![Field::default(); 3 * plane];
        let mut h = e.clone();
        let inv = vec![[1.; 3]; e.len()];
        let mut waves = Vec::new();
        for step in 0..g.steps {
            let old = voltage(&g, &e);
            e.copy_within(plane + n..plane + 2 * n, plane + 2 * n);
            curl::<true>(&mut h, &e, &inv, &ah, &g);
            h.copy_within(plane..2 * plane, 0);
            curl::<false>(&mut e, &h, &inv, &ae, &g);
            let vs = (-(((step as f64 + 0.5) * g.dt - 0.25) / g.tau).powi(2)).exp();
            let v = excite(&g, &mut e, old, vs);
            waves.push([vs, 2. * v - vs]);
        }
        let bins = spectrum(g.cfg.resistance, &waves, g.dt, g.cfg.band).unwrap();
        let worst = bins
            .iter()
            .map(|b| b.point[1])
            .fold(f64::INFINITY, f64::min);
        assert!(worst > 35., "matched TEM return loss {worst} dB");
    }

    // TM110 in a square air cavity, L = 20 mm. Ez has nodes on
    // all four walls. H is mirrored in z for the z-independent mode.
    #[test]
    fn fdtd_cavity_resonance() {
        let g = Grid {
            reduced_padding: false,
            pad: 0,
            air_min_mm: [0.; 3],
            n: [23, 23, 3],
            cfg: Default::default(),
            dz: 1.,
            dt: 0.5 / C,
            origin: [0.; 2],
            port: 0,
            base: 0,
            depth: 1,
            er: 1.,
            steps: 100,
            tau: 0.,
        };
        let n = g.plane();
        let mut e = vec![Field::default(); 3 * n];
        let mut h = e.clone();
        let mut inv = vec![[0.; 3]; 3 * n];
        let axes = AxisSet(g.n.map(|m| {
            vec![
                Axis {
                    decay: 1.,
                    gain: 0.5
                };
                m
            ]
        }));
        let mode = |k: usize| (std::f64::consts::PI * k as f64 / 20.).sin() as f32;
        for x in 1..20 {
            for y in 1..20 {
                let i = n + 1 + x + 23 * (1 + y);
                e[i].v[2] = mode(x) * mode(y);
                inv[i][2] = 1.;
            }
        }
        let center = n + 11 * 24;
        let mut crossings = Vec::new();
        for step in 0..g.steps {
            let old = e[center].v[2];
            curl::<true>(&mut h, &e, &inv, &axes, &g);
            h.copy_within(n..2 * n, 0);
            curl::<false>(&mut e, &h, &inv, &axes, &g);
            let new = e[center].v[2];
            if old > 0. && new <= 0. {
                crossings.push((step as f64 + f64::from(old / (old - new))) * g.dt);
            }
        }
        let measured = 1. / (crossings[1] - crossings[0]);
        let expected = C * 2_f64.sqrt() / 40.;
        eprintln!("cavity {measured:.5} GHz (expected {expected:.5})");
        assert!((measured / expected - 1.).abs() < 0.002);
    }
}
