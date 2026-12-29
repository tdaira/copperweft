//! Frequency-domain surface equivalence in homogeneous air. Units throughout
//! are mm, ns, V/mm and Z0 H. Ratios cancel common DFT and peak/RMS factors.
use super::{AtomicUsize, C, Error, Field, Grid, Z};
use std::f64::consts::{PI, TAU};
type V = [f64; 3];
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn phase(a: f64) -> [f64; 2] {
    let (s, c) = a.sin_cos();
    [c, s]
}
struct Face {
    origin: usize,
    normal: usize,
    sign: f64,
    pos: V,
    area: f64,
    // Real / imaginary parts of tangential E and Z0 H at face centre.
    field: [[f64; 4]; 2],
}
struct Dielectric {
    index: usize,
    weight: [f32; 3],
    sum: [[f32; 3]; 2],
}
pub(super) struct Monitor {
    faces: Vec<Face>,
    slab: Vec<Dielectric>,
    freq: f64,
    tangent: f64,
}
#[derive(serde::Serialize)]
pub(crate) struct Report {
    pub ghz: f64,
    pub loss_tangent: f64,
    pub radiation_efficiency: f64,
    pub total_efficiency: f64,
    pub directivity_dbi: f64,
    pub gain_dbi: f64,
    pub realized_gain_dbi: f64,
    pub power_balance_error: f64,
    pub flux_error: f64,
    pub power_drift: f64,
    pub provisional: bool,
    pub relative_db: Vec<Vec<f64>>,
    pub theta_db: Vec<Vec<f64>>,
    pub phi_db: Vec<Vec<f64>>,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Polarization {
    #[default]
    Total,
    Theta,
    Phi,
}
impl Report {
    pub(crate) fn pattern(&self, pol: Polarization) -> &[Vec<f64>] {
        match pol {
            Polarization::Total => &self.relative_db,
            Polarization::Theta => &self.theta_db,
            Polarization::Phi => &self.phi_db,
        }
    }
}
fn gains(directivity_dbi: f64, radiation_efficiency: f64, total_efficiency: f64) -> [f64; 2] {
    [radiation_efficiency, total_efficiency].map(|eff| directivity_dbi + 10. * eff.log10())
}

// Common DFT normalization cancels in these power ratios.
pub(super) struct Powers {
    incident: f64,
    accepted: f64,
    flux: f64,
    loss: f64,
}

impl Powers {
    fn drift(&self, earlier: &Self) -> f64 {
        (self.accepted - earlier.accepted)
            .abs()
            .max((self.flux - earlier.flux).abs())
            .max((self.loss - earlier.loss).abs())
            / self.accepted
    }
}

// A sensitivity check, not a bound on the efficiency error.
const POWER_DRIFT_LIMIT: f64 = 0.02;

impl Monitor {
    pub(super) fn new(g: &Grid, inv: &[[f32; 3]], columns: &[usize], freq: f64) -> Self {
        let stride = [1, g.n[0], g.plane()];
        // Keep the integration surface in air, inside the uniform buffer.
        let low = [g.pad - 2, g.pad - 2, g.base - 2];
        let hi = [0, 1, 2].map(|i| g.n[i] - 1 - low[i]);
        let mut faces = Vec::new();
        let mut slab = Vec::new();
        let size = [g.cfg.pitch, g.cfg.pitch, g.dz];
        for n in 0..3 {
            let a = (n + 1) % 3;
            let b = (n + 2) % 3;
            for (plane, sign) in [(low[n], -1.), (hi[n], 1.)] {
                for u in low[a]..hi[a] {
                    for v in low[b]..hi[b] {
                        let mut ijk = [0; 3];
                        ijk[n] = plane;
                        ijk[a] = u;
                        ijk[b] = v;
                        let pos = [0, 1, 2]
                            .map(|i| g.coord(i, ijk[i]) + if i == n { 0. } else { size[i] * 0.5 });
                        let origin = (0..3).map(|i| stride[i] * ijk[i]).sum();
                        faces.push(Face {
                            origin,
                            normal: n,
                            sign,
                            pos,
                            area: size[a] * size[b],
                            field: [[0.; 4]; 2],
                        });
                    }
                }
            }
        }
        // A material can have unit real permittivity and nonzero loss.
        // Use the substrate raster, including cutouts, to distinguish it from air.
        for &base in columns {
            for layer in 0..=g.depth {
                let index = base + layer * g.plane();
                let xy = if layer == 0 || layer == g.depth {
                    0.5
                } else {
                    1.
                };
                let mut weight = [xy, xy, if layer == g.depth { 0. } else { 1. }];
                for (w, x) in weight.iter_mut().zip(inv[index]) {
                    if x == 0. {
                        *w = 0.;
                    }
                }
                if weight.iter().any(|w| *w > 0.) {
                    slab.push(Dielectric {
                        index,
                        weight,
                        sum: [[0.; 3]; 2],
                    });
                }
            }
        }
        Self {
            faces,
            slab,
            freq,
            tangent: g.cfg.loss_tangent,
        }
    }
    pub(super) fn damp(&self, g: &Grid, e: &mut [Field]) {
        // Conductivity equivalent to the selected tan δ at the analysis
        // frequency. Only dielectric edges are damped (no split PML here).
        let rate = TAU * self.freq * self.tangent * g.dt;
        let bulk = (-rate).exp() as f32;
        let surface = (-rate * g.er / (1. + g.er)).exp() as f32;
        for cell in &self.slab {
            for (v, w) in e[cell.index].v.iter_mut().zip(cell.weight) {
                if w > 0. {
                    *v *= if w == 1. { bulk } else { surface };
                }
            }
        }
    }
    pub(super) fn record(&mut self, g: &Grid, e: &[Field], h: &[Field], t: f64, window: f64) {
        let omega = -TAU * self.freq;
        let ep = phase(omega * (t + g.dt * 0.5)).map(|v| v * window);
        let hp = phase(omega * t).map(|v| v * window);
        let strides = [1, g.n[0], g.plane()];
        for f in &mut self.faces {
            let i = f.origin;
            let n = f.normal;
            let a = (n + 1) % 3;
            let b = (n + 2) % 3;
            let tangential =
                |d: usize, other: usize| f64::from(e[i].v[d] + e[i + strides[other]].v[d]) * 0.5;
            let magnetic = |d: usize| {
                let j = i + strides[d];
                let k = strides[n];
                f64::from(h[i].v[d] + h[j].v[d] + h[i - k].v[d] + h[j - k].v[d]) * 0.25
            };
            let values = [tangential(a, b), tangential(b, a), magnetic(a), magnetic(b)];
            for (k, part) in f.field.iter_mut().enumerate() {
                for (j, x) in part.iter_mut().enumerate() {
                    *x += values[j] * if j < 2 { ep[k] } else { hp[k] };
                }
            }
        }
        for c in &mut self.slab {
            for (part, p) in c.sum.iter_mut().zip(ep) {
                for (x, v) in part.iter_mut().zip(e[c.index].v) {
                    *x += p as f32 * v;
                }
            }
        }
    }
    fn intensity(&self, theta: f64, phi: f64, k: f64) -> [f64; 2] {
        let (st, ct) = theta.sin_cos();
        let (sp, cp) = phi.sin_cos();
        let d = [cp * st, sp * st, ct];
        // At the poles, phi selects the limiting meridian for each cut.
        let e_theta = [cp * ct, sp * ct, -st];
        let e_phi = [-sp, cp, 0.];
        // Z J_s = n × Z H, M_s = -n × E. Integrate equivalent currents
        // with exp(+j k d·r) for the exp(-jωt) Fourier transform.
        let mut j = [[0.; 3]; 2];
        let mut m = [[0.; 3]; 2];
        for f in &self.faces {
            let [c, s] = phase(k * dot(d, f.pos)).map(|v| v * f.sign * f.area);
            let a = (f.normal + 1) % 3;
            let b = (f.normal + 2) % 3;
            for (i, (re, im)) in [(c, -s), (s, c)].into_iter().enumerate() {
                let v = |q: usize| re * f.field[0][q] + im * f.field[1][q];
                j[i][a] -= v(3);
                j[i][b] += v(2);
                m[i][a] += v(1);
                m[i][b] -= v(0);
            }
        }
        let mut sum = [0.; 2];
        for i in 0..2 {
            let x = cross(d, cross(d, j[i]));
            let y = cross(d, m[i]);
            let v = [0, 1, 2].map(|q| x[q] + y[q]);
            sum[0] += dot(v, e_theta).powi(2);
            sum[1] += dot(v, e_phi).powi(2);
        }
        sum.map(|u| u * (k / (4. * PI)).powi(2) / Z)
    }
    pub(super) fn powers(&self, g: &Grid, waves: &[[f64; 2]]) -> Powers {
        let mut power = [0.; 2];
        for (q, p) in power.iter_mut().enumerate() {
            let mut sum = [0.; 2];
            for (i, w) in waves.iter().enumerate() {
                for (s, v) in sum
                    .iter_mut()
                    .zip(phase(-TAU * self.freq * i as f64 * g.dt))
                {
                    *s += w[q] * v;
                }
            }
            *p = sum[0].hypot(sum[1]).powi(2) / (4. * g.cfg.resistance);
        }
        let accepted = power[0] - power[1];
        let k = TAU * self.freq / C;
        let flux = self
            .faces
            .iter()
            .map(|f| {
                f.sign
                    * f.area
                    * f.field
                        .iter()
                        .map(|v| v[0] * v[3] - v[1] * v[2])
                        .sum::<f64>()
            })
            .sum::<f64>()
            / Z;
        let loss = self
            .slab
            .iter()
            .map(|c| {
                c.sum
                    .iter()
                    .map(|v| {
                        (0..3)
                            .map(|i| f64::from(c.weight[i]) * f64::from(v[i]).powi(2))
                            .sum::<f64>()
                    })
                    .sum::<f64>()
            })
            .sum::<f64>()
            * g.er
            * k
            * self.tangent
            * g.cfg.pitch.powi(2)
            * g.dz
            / Z;
        Powers {
            incident: power[0],
            accepted,
            flux,
            loss,
        }
    }

    pub(super) fn finish(
        &self,
        g: &Grid,
        waves: &[[f64; 2]],
        before_taper: &Powers,
        progress: &AtomicUsize,
    ) -> Result<Option<Report>, Error> {
        let final_power = self.powers(g, waves);
        let Powers {
            incident,
            accepted,
            flux,
            loss,
        } = final_power;
        if incident < 1e-16 || accepted < 1e-5 * incident {
            return Ok(None);
        }
        let power_drift = final_power.drift(before_taper);
        let k = TAU * self.freq / C;
        let mut patterns = [Vec::new(), Vec::new(), Vec::new()];
        let mut peak = 0f64;
        let mut radiated = 0.;
        let angle = PI / 18.;
        for i in 0..=18 {
            let theta = f64::from(i) * angle;
            let weight =
                ((theta - angle * 0.5).max(0.).cos() - (theta + angle * 0.5).min(PI).cos()) * angle;
            let mut rows = [Vec::new(), Vec::new(), Vec::new()];
            for j in 0..36 {
                super::super::checkpoint(progress)?;
                let [ut, up] = self.intensity(theta, f64::from(j) * angle, k);
                let intensity = ut + up;
                radiated += intensity * weight;
                peak = peak.max(intensity);
                for (row, value) in rows.iter_mut().zip([intensity, ut, up]) {
                    row.push(value);
                }
            }
            for (p, row) in patterns.iter_mut().zip(rows) {
                p.push(row);
            }
        }
        if !radiated.is_finite() || radiated <= 0. || !loss.is_finite() {
            return Ok(None);
        }
        for v in patterns.iter_mut().flatten().flatten() {
            *v = 10. * (*v / peak).max(1e-12).log10();
        }
        let radiation_efficiency = radiated / (radiated + loss);
        let power_balance_error = ((radiated + loss) / accepted - 1.).abs();
        let flux_error = (flux / radiated - 1.).abs();
        let [relative_db, theta_db, phi_db] = patterns;
        let directivity_dbi = 10. * (4. * PI * peak / radiated).log10();
        let total_efficiency = radiation_efficiency * accepted / incident;
        let [gain_dbi, realized_gain_dbi] =
            gains(directivity_dbi, radiation_efficiency, total_efficiency);
        if !gain_dbi.is_finite() || !realized_gain_dbi.is_finite() {
            return Ok(None);
        }
        Ok(Some(Report {
            ghz: self.freq,
            loss_tangent: self.tangent,
            radiation_efficiency,
            total_efficiency,
            directivity_dbi,
            gain_dbi,
            realized_gain_dbi,
            power_balance_error,
            flux_error,
            power_drift,
            provisional: power_balance_error > 0.1
                || flux_error > 0.1
                || power_drift > POWER_DRIFT_LIMIT,
            relative_db,
            theta_db,
            phi_db,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fdtd::Config;
    #[test]
    fn power_drift_detects_redistribution_even_when_both_snapshots_balance() {
        let end = Powers {
            incident: 200.,
            accepted: 100.,
            flux: 80.,
            loss: 20.,
        };
        let early = Powers {
            flux: 85.,
            loss: 15.,
            ..end
        };
        assert_eq!(end.drift(&end), 0.);
        assert_eq!(end.drift(&early), 0.05);
        assert!(end.drift(&early) > POWER_DRIFT_LIMIT);
        for snapshot in [
            Powers {
                accepted: 97.,
                ..end
            },
            Powers { flux: 77., ..end },
            Powers { loss: 23., ..end },
        ] {
            assert_eq!(end.drift(&snapshot), 0.03);
        }
    }

    #[test]
    fn electric_current_element_has_dipole_pattern_and_radiation_resistance() {
        // One equivalent z-directed electric current element on the +x face.
        // With RMS current I=1 A its integrated power is Z (k dl)^2 / (6 pi).
        let dl = 0.4;
        let k = TAU * 2.441 / C;
        let monitor = Monitor {
            freq: 2.441,
            tangent: 0.,
            slab: vec![],
            faces: vec![Face {
                origin: 0,
                normal: 0,
                sign: 1.,
                pos: [0.; 3],
                area: 1.,
                field: [[0., 0., Z * dl, 0.], [0.; 4]],
            }],
        };
        let peak = monitor.intensity(PI / 2., 0., k)[0];
        let expected = Z * (k * dl).powi(2) / (6. * PI);
        assert!((peak * (8. * PI / 3.) / expected - 1.).abs() < 1e-12);
        for i in 0..=18 {
            let theta = f64::from(i) * PI / 18.;
            let [t, p] = monitor.intensity(theta, 0.7, k);
            assert!((t / peak - theta.sin().powi(2)).abs() < 1e-12);
            assert!(p < 1e-12 * peak);
        }
    }

    #[test]
    fn gains_separate_material_loss_from_mismatch() {
        assert_eq!(gains(2., 1., 1.), [2., 2.]);
        let [g, realized] = gains(2., 0.5, 0.25);
        assert!((g + 1.0103).abs() < 1e-5);
        assert!((realized + 4.0206).abs() < 1e-5);
    }
    #[test]
    fn matched_surface_currents_cancel_backwards() {
        let m = Monitor {
            freq: 1.,
            tangent: 0.,
            slab: vec![],
            faces: vec![Face {
                origin: 0,
                normal: 2,
                sign: 1.,
                pos: [0.; 3],
                area: 1.,
                field: [[1., 0., 0., 1.], [0.; 4]],
            }],
        };
        let [forward, orthogonal] = m.intensity(0., 0., 1.);
        assert!(forward > 0. && orthogonal < 1e-20);
        let [t, p] = m.intensity(0., PI / 2., 1.);
        assert!(t < 1e-20 && (p / forward - 1.).abs() < 1e-10);
        let [t, p] = m.intensity(0., PI / 4., 1.);
        assert!((t / forward - 0.5).abs() < 1e-10 && (p / forward - 0.5).abs() < 1e-10);
        assert!(m.intensity(PI, 0., 1.).iter().sum::<f64>() < 1e-20);
        assert!((forward / m.intensity(PI / 2., 0., 1.).iter().sum::<f64>() - 4.).abs() < 1e-10);
    }
    #[test]
    fn unit_permittivity_does_not_erase_dielectric_loss() {
        let b = crate::App::open(Some(crate::tests::example::with_board("rf-unit")), false).board;
        let mut g = Grid::new(
            &b,
            Config {
                at: crate::fdtd::auto_port(&b).unwrap(),
                radiation_ghz: Some(2.4),
                loss_tangent: 0.02,
                ..Default::default()
            },
        )
        .unwrap();
        g.er = 1.;
        let mat = g.material(&b, &AtomicUsize::new(0)).unwrap();
        let m = Monitor::new(&g, &mat.inv, &mat.columns, 2.4);
        assert!(
            m.slab
                .iter()
                .any(|c| c.index == g.port && c.weight[2] == 1.)
        );
        assert!(
            m.slab
                .iter()
                .all(|c| c.index < g.plane() * (g.base + g.depth) || c.weight[2] == 0.)
        );
    }

    #[test]
    #[ignore = "closed-surface energy balance on a PCB"]
    fn rf_energy() {
        let b = crate::App::open(Some(crate::tests::example::with_board("rf-energy")), false).board;
        for loss_tangent in [0., 0.02] {
            let g = Grid::new(
                &b,
                Config {
                    at: crate::fdtd::auto_port(&b).unwrap(),
                    graded: true,
                    band: [2.2, 2.7],
                    radiation_ghz: Some(2.4),
                    loss_tangent,
                    long: true,
                    extended: true,
                    duration: 4,
                    ..Config::default()
                },
            )
            .unwrap();
            let result = super::super::simulate(&b, g, &AtomicUsize::new(0), false).unwrap();
            let r = result.radiation.unwrap();
            eprintln!(
                "tan {loss_tangent} eta {:.4} total {:.4} D {:.3} balance {:.4} flux {:.4} provisional {}",
                r.radiation_efficiency,
                r.total_efficiency,
                r.directivity_dbi,
                r.power_balance_error,
                r.flux_error,
                r.provisional
            );
            assert!(r.power_balance_error < 0.10 && r.flux_error < 0.10);
            assert!((0.0..=r.radiation_efficiency).contains(&r.total_efficiency));
            assert_eq!(loss_tangent == 0., r.radiation_efficiency == 1.);
        }
    }
}
