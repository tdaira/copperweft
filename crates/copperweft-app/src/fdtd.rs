//! Transient, two-face antenna estimate. Coordinates are millimetres as in the
//! solid renderer. The grid is anchored at the port, not at the world origin.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "Bounded grid indices, field samples and screen coordinates, never CAD edits"
)]
pub(crate) mod commands;
mod panel;
mod solver;
pub(crate) mod tune;
use copperweft_geom::{Point, Polygon};
use copperweft_model::{Board, CopperLayer, PadKind};
use copperweft_units::{Nm, Unit};
pub(crate) use panel::Panel;
use std::sync::atomic::{AtomicUsize, Ordering};
fn checkpoint(progress: &AtomicUsize) -> Result<(), Error> {
    if progress.load(Ordering::Relaxed) == STOP {
        return Err(Error::Stopped);
    }
    Ok(())
}

const C: f64 = 299.792458; // mm/ns
const Z: f64 = 376.730313668; // free-space impedance
const PML: usize = 7;
const STOP: usize = usize::MAX;
#[derive(Clone, Copy, PartialEq)]
struct Config {
    at: [f64; 2],
    band: [f64; 2],
    pitch: f64,
    air_mm: Option<f64>,
    graded: bool,
    radiation_ghz: Option<f64>,
    loss_tangent: f64,
    resistance: f64,
    long: bool,
    extended: bool,
    duration: usize,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            at: [0.; 2],
            band: [1., 4.],
            pitch: 1.,
            air_mm: None,
            graded: false,
            radiation_ghz: None,
            loss_tangent: 0.,
            resistance: 50.,
            long: false,
            extended: false,
            duration: 1,
        }
    }
}
fn xy(p: Point) -> [f64; 2] {
    [p.x.to_f64(Unit::Mm), p.y.to_f64(Unit::Mm)]
}
fn auto_port(board: &Board) -> Option<[f64; 2]> {
    board
        .tracks
        .values()
        .find(|t| {
            t.provenance.is_made_with(crate::layout::ANTENNA_MARK)
                && t.provenance
                    .rationale
                    .as_deref()
                    .is_some_and(|s| s.starts_with("feed line"))
        })
        .and_then(|t| t.points.last().copied())
        .map(xy)
}
#[derive(Debug, Clone, Copy)]
enum Error {
    Air,
    Radiation,
    Board,
    Band,
    Size,
    Port,
    Unresolved,
    Return,
    Short,
    Unstable,
    Stopped,
}
#[derive(Clone, Copy)]
struct Grid {
    cfg: Config,
    reduced_padding: bool,
    pad: usize,
    air_min_mm: [f64; 3],
    n: [usize; 3],
    origin: [f64; 2],
    port: usize,
    base: usize,
    depth: usize,
    dz: f64,
    er: f64,
    dt: f64,
    steps: usize,
    tau: f64,
}
struct Land {
    node: usize,
    horizontal: bool,
    // Valid midpoint directions (+X, -X, +Y, -Y) for a small isolated feed.
    feed: Option<[bool; 4]>,
}

// Distance from the first grid line on/outside the bounding box. Leave
// two extra cells at full resolution before grading by at most 15% per
// step. Extend at constant spacing through the absorbing layer.
fn span(cfg: Config, pitch: f64, cells: usize, free: usize) -> f64 {
    if !cfg.graded || cells <= 2 {
        return cells as f64 * pitch;
    }
    let limit = (C / (16. * cfg.band[1] * pitch)).clamp(1., 2.5);
    let step = |j: usize| pitch * (1. + 0.15 * j.saturating_sub(2) as f64).min(limit);
    let ramp = cells.min(free).min(12);
    (1..=ramp).map(step).sum::<f64>() + (cells - ramp) as f64 * step(ramp)
}
#[derive(Debug)]
struct Material {
    inv: Vec<[f32; 3]>,
    columns: Vec<usize>,
}

impl Grid {
    fn coord(&self, axis: usize, i: usize) -> f64 {
        let (pad, h, o) = if axis == 2 {
            (self.base, self.dz, -(self.base as f64) * self.dz)
        } else {
            (self.pad, self.cfg.pitch, self.origin[axis])
        };
        let centre = i.clamp(pad, self.n[axis] - 1 - pad);
        let x = o + centre as f64 * h;
        if i == centre {
            return x;
        }
        let dx = span(self.cfg, h, i.abs_diff(centre), pad - PML);
        if i < centre { x - dx } else { x + dx }
    }
    fn height(&self, offset: usize) -> f64 {
        self.coord(2, self.base + self.depth + offset) - self.top()
    }
    fn spacing(&self, a: usize, i: usize, forward: bool) -> f64 {
        let last = self.n[a] - 1;
        let l = if forward {
            i.min(last - 1)
        } else {
            i.saturating_sub(1)
        };
        let r = (i + 1).min(last);
        (self.coord(a, r) - self.coord(a, l)) / (r - l) as f64
    }

    fn new(board: &Board, cfg: Config) -> Result<Self, Error> {
        if let Some(mm) = cfg.air_mm {
            if !(1.0..=100.).contains(&mm) {
                return Err(Error::Air);
            }
            return Self::with_padding(board, cfg, mm);
        }
        let [lo, hi] = cfg.band;
        let minimum = (0.1 * C / hi).clamp(7., 18.);
        let preferred = minimum.max((0.08 * C / lo).min(18.));
        match Self::with_padding(board, cfg, preferred) {
            Err(Error::Size) if preferred > minimum => {
                let mut grid = Self::with_padding(board, cfg, minimum)?;
                grid.reduced_padding = true;
                Ok(grid)
            }
            result => result,
        }
    }
    fn with_padding(board: &Board, cfg: Config, distance: f64) -> Result<Self, Error> {
        let boundary = board.boundary().ok_or(Error::Board)?;
        let bounds = boundary.aabb();
        let lo = xy(bounds.min());
        let hi = xy(bounds.max());
        let [f0, f1] = cfg.band;
        let h = cfg.pitch;
        if cfg.radiation_ghz.is_some_and(|f| !(f0..=f1).contains(&f))
            || !(0.0..=0.2).contains(&cfg.loss_tangent)
            || (cfg.radiation_ghz.is_none() && cfg.loss_tangent != 0.)
        {
            return Err(Error::Radiation);
        }
        if !(0.1..=12.).contains(&f0)
            || !(f0 + 0.01..=12.).contains(&f1)
            || !(0.25..=4.).contains(&h)
            || !(1.0..=1000.).contains(&cfg.resistance)
        {
            return Err(Error::Band);
        }
        let t = board.stackup.total_thickness().to_f64(Unit::Mm);
        let mut sum = 0.;
        let mut weight = 0.;
        for layer in &board.stackup.dielectrics {
            let w = layer.thickness.to_f64(Unit::Mm);
            sum += layer.epsilon_r * w;
            weight += w;
        }
        let er = sum / weight;
        if !(1.0..=30.).contains(&er)
            || !(0.05..=10.).contains(&t)
            || board.stackup.copper_count() < 2
        {
            return Err(Error::Board);
        }
        // A manual gap is a minimum up to the start of PML. Round outward.
        // Four free cells keep the three recording planes distinct.
        let padding = |pitch: f64| {
            let cells = (distance / pitch).ceil() as usize;
            let mut free = if cfg.air_mm.is_some() {
                cells.max(4)
            } else {
                cells + 2
            };
            let want = free as f64 * pitch;
            while cfg.graded && free > 4 && span(cfg, pitch, free - 1, free - 1) >= want {
                free -= 1;
            }
            PML + free
        };
        let pad = padding(h);
        let mut origin = [0.; 2];
        let mut n = [0; 3];
        let mut feed = [0; 2];
        for i in 0..2 {
            if !(lo[i]..=hi[i]).contains(&cfg.at[i]) {
                return Err(Error::Port);
            }
            if hi[i] - lo[i] > 1024. * h {
                return Err(Error::Size);
            }
            feed[i] = pad + ((cfg.at[i] - lo[i]) / h).ceil() as usize;
            origin[i] = cfg.at[i] - feed[i] as f64 * h;
            n[i] = feed[i] + ((hi[i] - cfg.at[i]) / h).ceil() as usize + pad + 1;
        }
        let depth = (t / h).round().max(1.) as usize;
        let dz = t / depth as f64;
        let base = padding(dz);
        n[2] = 2 * base + depth + 1;
        let dt = 0.96 / C / (2. / (h * h) + 1. / (dz * dz)).sqrt();
        let center = (f0 + f1) / 2.;
        let tau = 0.4 / (f1 - f0).max(center * 0.5);
        let steps = ((4. * tau + (6. / center).max(4. * tau) * if cfg.long { 2. } else { 1. }) / dt)
            .ceil() as usize;
        let steps = if cfg.extended {
            steps * cfg.duration.clamp(1, 4)
        } else {
            steps
        };
        let cells = n.iter().product::<usize>();
        let (max_cells, max_work) = if cfg.extended {
            (6_000_000, 80_000_000_000_u64)
        } else {
            (1_600_000, 3_000_000_000)
        };
        if cfg.radiation_ghz.is_some() {
            let [a, b, c] = [n[0] - 2 * pad + 3, n[1] - 2 * pad + 3, depth + 4];
            let faces = 2 * (a * b + b * c + c * a);
            // Bound the additional DFT memory and the angular integration.
            let slab = if cfg.loss_tangent > 0. {
                (a + 1) * (b + 1) * (depth + 1)
            } else {
                0
            };
            if faces > 160_000
                || slab > 500_000
                || cells * 60 + faces * 256 + slab * 96 > 375_000_000
            {
                return Err(Error::Size);
            }
        }
        if cells > max_cells
            || steps > if cfg.extended { 30_000 } else { 15_000 }
            || cells as u64 * steps as u64 > max_work
        {
            return Err(Error::Size);
        }
        let port = feed[0] + n[0] * (feed[1] + n[1] * base);
        Ok(Self {
            cfg,
            reduced_padding: false,
            pad,
            air_min_mm: std::array::from_fn(|i| {
                if i == 2 {
                    span(cfg, dz, base - PML, base - PML)
                } else {
                    span(cfg, h, pad - PML, pad - PML) - (pad - PML) as f64 * h
                        + (lo[i] - origin[i] - PML as f64 * h)
                            .min(origin[i] + (n[i] - 1 - PML) as f64 * h - hi[i])
                }
            }),
            n,
            origin,
            port,
            base,
            depth,
            dz,
            er,
            dt,
            steps,
            tau,
        })
    }
    fn point(&self, x: usize, y: usize) -> Point {
        let coord = |i: usize, k: usize| Nm::new((self.coord(i, k) * 1e6).round() as i64);
        Point::new(coord(0, x), coord(1, y))
    }
    fn index(&self, p: Point) -> [usize; 2] {
        let v = xy(p);
        [0, 1].map(|i| {
            ((v[i] - self.origin[i]) / self.cfg.pitch)
                .round()
                .clamp(0., (self.n[i] - 1) as f64) as usize
        })
    }
    fn plane(&self) -> usize {
        self.n[0] * self.n[1]
    }
    fn top(&self) -> f64 {
        self.depth as f64 * self.dz
    }
    // Scan only the bounding box of each pad, zone or track. A zero inverse
    // permittivity denotes a PEC edge, which never receives an E increment.
    fn raster(
        &self,
        poly: &Polygon,
        progress: &AtomicUsize,
        mut mark: impl FnMut(usize),
    ) -> Result<(), Error> {
        let b = poly.aabb();
        let [x0, y0] = self.index(b.min());
        let [x1, y1] = self.index(b.max());
        for y in y0..=y1 {
            checkpoint(progress)?;
            for x in x0..=x1 {
                if poly
                    .contains_point(self.point(x, y))
                    .is_inside_or_boundary()
                {
                    mark(x + y * self.n[0]);
                }
            }
        }
        Ok(())
    }
    fn metal(
        &self,
        board: &Board,
        layer: CopperLayer,
        progress: &AtomicUsize,
    ) -> Result<(bool, Vec<[bool; 2]>), Error> {
        checkpoint(progress)?;
        let nx = self.n[0];
        let mut mask = vec![[false; 2]; self.plane()];
        // Two edges whose midpoints are in different conductors can share
        // a node in the gap. Require both endpoints AND the midpoint in
        // one polygon before marking an edge. Keep trace centrelines below.
        let half = Nm::new((self.cfg.pitch * 500_000.).round() as i64);
        let port = self.port % self.plane();
        let at = self.point(port % nx, port / nx);
        let mut contact = false;
        // Overlapping pads, fills and trace strokes can jointly cover
        // an edge even when neither alone covers both its ends.
        let copper = copperweft_solid::copper_on(board, layer);
        let mut islands = Vec::new();
        // Count competing claims so a rounded land cannot borrow an
        // otherwise edge-free node from another island or a barrel.
        let mut occupied = vec![0u8; self.plane()];
        for poly in copperweft_geom::union_all(&copper) {
            checkpoint(progress)?;
            let feed = poly.contains_point(at).is_inside_or_boundary();
            contact |= feed;
            let bounds = poly.aabb();
            let mut nearest = None;
            let center = bounds.center();
            let mut represented = false;
            self.raster(&poly, progress, |i| {
                occupied[i] = occupied[i].saturating_add(1);
                let (x, y) = (i % nx, i / nx);
                let p = self.point(x, y);
                if !represented
                    && nearest.is_none_or(|other| center.distance_sq(p) < center.distance_sq(other))
                {
                    nearest = Some(p);
                }
                let edges = [
                    (x + 1, y, Point::new(p.x + half, p.y)),
                    (x, y + 1, Point::new(p.x, p.y + half)),
                ];
                for (edge, (u, v, mid)) in mask[i].iter_mut().zip(edges) {
                    if u < nx
                        && v < self.n[1]
                        && poly
                            .contains_point(self.point(u, v))
                            .is_inside_or_boundary()
                        && poly.contains_point(mid).is_inside_or_boundary()
                    {
                        *edge = true;
                        represented = true;
                    }
                }
            })?;
            // A missing edge at the end of a larger conductor must
            // never be disguised as an isolated one-cell port.
            if !represented {
                let anchor = if feed {
                    at
                } else if poly.contains_point(center).is_inside_or_boundary() {
                    center
                } else if let Some(point) = nearest {
                    point
                } else if let Some(&point) = poly
                    .outer()
                    .points()
                    .iter()
                    .min_by_key(|&&v| center.distance_sq(v))
                {
                    point
                } else {
                    continue;
                };
                let [x, y] = self.index(anchor);
                let node = x + nx * y;
                if !poly
                    .contains_point(self.point(x, y))
                    .is_inside_or_boundary()
                {
                    occupied[node] = occupied[node].saturating_add(1);
                }
                // Two lands snapped to one port are ambiguous. Count
                // both claims above so a synthetic stub cannot make
                // the unresolved port look valid.
                if !feed && node == port {
                    continue;
                }
                // Keep a full-pitch limit at the port. For passive
                // lands, allow up to one pitch either side of centre.
                let max_span = if feed {
                    self.cfg.pitch
                } else {
                    2. * self.cfg.pitch
                };
                if bounds.width().max(bounds.height()).to_f64(Unit::Mm) > max_span {
                    continue;
                }
                // A staircase must supply its own path to the port.
                // If it misses, material() rejects the unconnected port
                // rather than driving an artificial, isolated stub.
                if board.tracks.values().filter(|t| t.layer == layer).any(|t| {
                    t.points.windows(2).any(|w| {
                        bounds.contains(w[0])
                            && self.index(w[0]) != self.index(w[1])
                            && poly.contains_point(w[0]).is_inside_or_boundary()
                    })
                }) {
                    continue;
                }
                islands.push(Land {
                    node,
                    horizontal: bounds.width() >= bounds.height(),
                    feed: feed.then(|| {
                        [
                            Point::new(at.x + half, at.y),
                            Point::new(at.x - half, at.y),
                            Point::new(at.x, at.y + half),
                            Point::new(at.x, at.y - half),
                        ]
                        .map(|mid| poly.contains_point(mid).is_inside_or_boundary())
                    }),
                });
            }
        }
        // Preserve connectivity of sub-cell traces with a staircase of Yee edges.
        for t in board.tracks.values().filter(|t| t.layer == layer) {
            for pair in t.points.windows(2) {
                checkpoint(progress)?;
                let [mut x, mut y] = self.index(pair[0]);
                let [u, v] = self.index(pair[1]);
                let steps = x.abs_diff(u).max(y.abs_diff(v));
                let (a, b) = (x, y);
                for k in 1..=steps {
                    let next = |a: usize, b: usize| (a * (steps - k) + b * k + steps / 2) / steps;
                    let xx = next(a, u);
                    let yy = next(b, v);
                    if xx != x {
                        mask[x.min(xx) + nx * y][0] = true;
                        x = xx;
                    }
                    if yy != y {
                        mask[x + nx * y.min(yy)][1] = true;
                        y = yy;
                    }
                }
            }
        }
        if !islands.is_empty() {
            Self::through_pads(board, progress, |point| {
                let [x, y] = self.index(point);
                occupied[x + nx * y] = 2;
            })?;
            self.small_lands(board, layer, &mut mask, occupied, islands);
        }
        Ok((contact, mask))
    }
    fn incident(&self, mask: &[[bool; 2]], i: usize) -> bool {
        mask[i][0] || mask[i][1] || mask[i - 1][0] || mask[i - self.n[0]][1]
    }
    fn through_pads(
        board: &Board,
        progress: &AtomicUsize,
        mut mark: impl FnMut(Point),
    ) -> Result<(), Error> {
        for c in board.components.values() {
            checkpoint(progress)?;
            if let Some(fp) = board.footprint_of(c) {
                for pad in &fp.pads {
                    if matches!(pad.kind, PadKind::ThroughHole { .. }) {
                        // Plated barrels follow the drill, even on offset pads.
                        mark(c.transform().apply(pad.at));
                    }
                }
            }
        }
        Ok(())
    }
    fn small_lands(
        &self,
        board: &Board,
        layer: CopperLayer,
        mask: &mut [[bool; 2]],
        mut occupied: Vec<u8>,
        mut islands: Vec<Land>,
    ) {
        // An isolated sub-cell land may have no full Yee edge. Give
        // it one edge along its long axis if a free neighbour exists.
        // Never attach an edge to a different conductor or to a barrel.
        let nx = self.n[0];
        for v in board.vias.values().filter(|v| v.connects(layer)) {
            let [x, y] = self.index(v.at);
            occupied[x + nx * y] = 2;
        }
        for (i, m) in mask.iter().enumerate() {
            if m[0] && i % nx + 1 < nx {
                occupied[i] = 2;
                occupied[i + 1] = 2;
            }
            if m[1] && i + nx < mask.len() {
                occupied[i] = 2;
                occupied[i + nx] = 2;
            }
        }
        islands.sort_by_key(|land| land.feed.is_none());
        for Land {
            node: i,
            horizontal,
            feed,
        } in islands
        {
            if i % nx == 0 || i % nx + 1 == nx || i < nx || i + nx >= mask.len() || occupied[i] != 1
            {
                continue;
            }
            let dirs = if horizontal {
                [(1, 0), (nx, 1)]
            } else {
                [(nx, 1), (1, 0)]
            };
            'land: for (step, k) in dirs {
                for (side, j) in [i + step, i - step].into_iter().enumerate() {
                    if occupied[j] == 0 && feed.is_none_or(|valid| valid[2 * k + side]) {
                        mask[i.min(j)][k] = true;
                        occupied[j] = 2;
                        break 'land;
                    }
                }
            }
        }
    }
    fn material(&self, board: &Board, progress: &AtomicUsize) -> Result<Material, Error> {
        checkpoint(progress)?;
        let top = board.stackup.top();
        let bottom = board.stackup.bottom();
        let slab = Polygon::with_holes(
            board.boundary().ok_or(Error::Board)?.clone(),
            board.outline.iter().skip(1).cloned(),
        );
        let area = self.plane();
        let base = self.base * area;
        let nx = self.n[0];
        let p = self.port - base;
        let mut inv = vec![[1.; 3]; area * self.n[2]];
        let bulk = (1. / self.er) as f32;
        let surface = (2. / (1. + self.er)) as f32;
        let mut columns = Vec::new();
        self.raster(&slab, progress, |i| {
            if self.cfg.loss_tangent > 0. {
                columns.push(i + base);
            }
            for k in 0..=self.depth {
                let xy = if k == 0 || k == self.depth {
                    surface
                } else {
                    bulk
                };
                inv[i + base + k * area] = [xy, xy, if k == self.depth { 1. } else { bulk }];
            }
        })?;
        if !slab
            .contains_point(self.point(p % nx, p / nx))
            .is_inside_or_boundary()
        {
            return Err(Error::Port);
        }
        for (layer, k, error) in [(top, self.depth, Error::Port), (bottom, 0, Error::Return)] {
            let (contact, mask) = self.metal(board, layer, progress)?;
            if !contact {
                return Err(error);
            }
            if !self.incident(&mask, p) {
                return Err(Error::Unresolved);
            }
            for (i, edges) in mask.iter().enumerate() {
                for a in 0..2 {
                    if edges[a] {
                        inv[i + base + k * area][a] = 0.;
                    }
                }
            }
        }
        let mut barrel = |point| {
            let [x, y] = self.index(point);
            for k in 0..self.depth {
                inv[x + nx * y + base + k * area][2] = 0.;
            }
        };
        for v in board
            .vias
            .values()
            .filter(|v| v.connects(top) && v.connects(bottom))
        {
            barrel(v.at);
        }
        Self::through_pads(board, progress, barrel)?;
        if inv[self.port][2] == 0. {
            return Err(Error::Short);
        }
        Ok(Material { inv, columns })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn example(name: &str) -> Board {
        crate::App::open(Some(crate::tests::example::with_board(name)), false)
            .board
            .clone()
    }
    #[test]
    fn fdtd_power_snapshot() {
        use crate::tests::{mmv, pt};
        use copperweft_geom::{Aabb, Contour};
        use copperweft_model::Zone;
        let mut board = Board::default();
        let rect = |lo, hi| Contour::from_aabb(Aabb::from_corners(pt(lo, lo), pt(hi, hi)));
        board.outline.push(rect("-4", "4"));
        for (layer, copper) in [
            (board.stackup.top(), rect("-1", "1")),
            (board.stackup.bottom(), rect("-3", "3")),
        ] {
            let mut zone = Zone::new(
                board.outline[0].clone(),
                vec![layer],
                mmv("0.1"),
                mmv("0.1"),
            );
            zone.filled = Some(vec![Polygon::new(copper)]);
            board.add_zone(zone);
        }
        let mut g = Grid::new(
            &board,
            Config {
                air_mm: Some(1.),
                radiation_ghz: Some(2.4),
                loss_tangent: 0.02,
                ..Default::default()
            },
        )
        .unwrap();
        g.steps = 48;
        g.tau = 5. * g.dt;
        let result = solver::simulate(&board, g, &AtomicUsize::new(0), false).unwrap();
        let r = result.radiation.unwrap();
        // At the taper boundary both DFTs must contain samples 0..32.
        // Including sample 32 in the fields alone shifts drift to ~0.026.
        assert!(
            (r.power_drift - 0.03102).abs() < 0.0005,
            "{}",
            r.power_drift
        );
        assert!(r.provisional);
    }

    #[test]
    fn fdtd_subcell_feed_and_overlapping_fills() {
        use crate::tests::{mmv, pt};
        use copperweft_geom::{Aabb, Contour};
        use copperweft_model::Zone;
        let rect = |x0, y0, x1, y1| Contour::from_aabb(Aabb::from_corners(pt(x0, y0), pt(x1, y1)));
        let mut board = Board::default();
        board.outline.push(rect("-5", "-5", "5", "5"));
        let top = board.stackup.top();
        let bottom = board.stackup.bottom();
        let mut add = |layer, pieces: Vec<Contour>| {
            let mut zone = Zone::new(
                board.outline[0].clone(),
                vec![layer],
                mmv("0.1"),
                mmv("0.1"),
            );
            zone.filled = Some(pieces.into_iter().map(Polygon::new).collect());
            board.add_zone(zone);
        };
        add(bottom, vec![rect("-4", "-4", "4", "4")]);
        add(
            top,
            vec![
                rect("-0.6", "-0.2", "0.2", "0.2"),
                rect("-0.2", "2.8", "0.2", "3.2"),
                rect("-0.8", "-3.2", "0.8", "-2.8"),
                rect("0.8", "-1", "2.6", "1"),
                rect("2.4", "-1", "4", "1"),
            ],
        );
        let g = Grid::new(&board, Config::default()).unwrap();
        let tiny = Grid::new(
            &board,
            Config {
                at: [0., 3.],
                ..Config::default()
            },
        )
        .unwrap();
        assert!(matches!(
            tiny.material(&board, &AtomicUsize::new(0)),
            Err(Error::Unresolved)
        ));
        let long = Grid::new(
            &board,
            Config {
                at: [0., -3.],
                ..Config::default()
            },
        )
        .unwrap();
        assert!(matches!(
            long.material(&board, &AtomicUsize::new(0)),
            Err(Error::Unresolved)
        ));
        let inv = g.material(&board, &AtomicUsize::new(0)).unwrap().inv;
        let i = g.port + g.depth * g.plane();
        assert_eq!(inv[i - 1][0], 0., "the tiny feed should use its free side");
        assert_ne!(inv[i][0], 0., "the feed must not join the nearby fill");
        assert_eq!(
            inv[i + 2][0],
            0.,
            "the overlapping pours cover the full edge"
        );
    }

    #[test]
    fn fdtd_parallel_copper_keeps_the_clearance() {
        use crate::tests::{mmv, pt};
        use copperweft_geom::{Aabb, Contour};
        use copperweft_model::Track;
        let mut board = Board::default();
        board.outline.push(Contour::from_aabb(Aabb::from_corners(
            pt("-4", "-4"),
            pt("4", "4"),
        )));
        let top = board.stackup.top();
        // Edge of feed at 0.15 mm, edge of return at 0.35 mm. At
        // 0.25 mm pitch their old midpoint masks met at 0.25 mm.
        for (y, width) in [("0", "0.30"), ("0.85", "1.0")] {
            board.add_track(Track::segment(pt("-3", y), pt("3", y), mmv(width), top));
        }
        for pitch in [0.25, 0.3, 0.4, 0.5] {
            let g = Grid::new(
                &board,
                Config {
                    pitch,
                    band: [2.2, 2.7],
                    extended: true,
                    ..Default::default()
                },
            )
            .unwrap();
            let (_, m) = g.metal(&board, top, &AtomicUsize::new(0)).unwrap();
            let feed = g.port % g.plane();
            let [x, y] = g.index(pt("0", "0.85"));
            let ground = x + y * g.n[0];
            assert!(m[feed][0] && m[ground][0]);
            assert!(
                (feed..ground).step_by(g.n[0]).any(|i| !m[i][1]),
                "gap closed at {pitch} mm"
            );
        }
    }

    #[test]
    fn fdtd_ifa_returns_through_the_arm() {
        let board = example("fdtd-ifa-path");
        let at = auto_port(&board).unwrap();
        for pitch in [1., 0.5, 0.3, 0.25] {
            let g = Grid::new(
                &board,
                Config {
                    at,
                    pitch,
                    extended: true,
                    band: [2.2, 2.7],
                    ..Default::default()
                },
            )
            .unwrap();
            let (_, m) = g
                .metal(&board, board.stackup.top(), &AtomicUsize::new(0))
                .unwrap();
            let n = g.n[0];
            let start = g.port % g.plane();
            // The only legitimate path to a ground via passes through
            // the radiating strip at x=-13 mm. Cut it out in the second pass.
            let reaches_ground = |cut: bool| {
                let mut seen = vec![false; m.len()];
                let mut todo = vec![start];
                seen[start] = true;
                while let Some(i) = todo.pop() {
                    if cut && g.origin[0] + (i % n) as f64 * pitch < -11. {
                        continue;
                    }
                    for (axis, offset) in [1, n].into_iter().enumerate() {
                        for j in [i - offset, i + offset] {
                            if m[i.min(j)][axis] && !seen[j] {
                                seen[j] = true;
                                todo.push(j);
                            }
                        }
                    }
                }
                board.vias.values().any(|v| {
                    let [x, y] = g.index(v.at);
                    seen[x + n * y]
                })
            };
            assert!(reaches_ground(false), "open arm at {pitch} mm");
            assert!(!reaches_ground(true), "spurious shortcut at {pitch} mm");
        }
    }

    #[test]
    fn fdtd_validation() {
        let board = example("fdtd-validation");
        let cfg = Config {
            at: auto_port(&board).unwrap(),
            ..Config::default()
        };
        let g = Grid::new(&board, cfg).unwrap();
        assert!(g.origin[0] + PML as f64 * cfg.pitch < -15. - 17.);
        assert!(g.dt * C * (2. / cfg.pitch.powi(2) + 1. / g.dz.powi(2)).sqrt() < 1.);
        assert!(matches!(
            Grid::new(
                &board,
                Config {
                    band: [2., 1.],
                    ..cfg
                }
            ),
            Err(Error::Band)
        ));
        assert!(matches!(
            Grid::new(&board, Config { pitch: 0.25, ..cfg }),
            Err(Error::Size)
        ));
        assert!(matches!(
            solver::run(&board, g, &AtomicUsize::new(STOP)),
            Err(Error::Stopped)
        ));
        let fine = Config {
            pitch: 0.25,
            band: [2.2, 2.7],
            long: true,
            extended: true,
            ..cfg
        };
        assert!(Grid::new(&board, fine).is_ok());
        let fallback = Grid::new(
            &board,
            Config {
                pitch: 0.25,
                extended: true,
                ..cfg
            },
        )
        .unwrap();
        assert!(fallback.reduced_padding);
        assert!(!Grid::new(&board, fine).unwrap().reduced_padding);
        let narrow = Config { pitch: 0.5, ..fine };
        assert_eq!(
            Grid::new(
                &board,
                Config {
                    duration: 4,
                    ..narrow
                }
            )
            .unwrap()
            .steps,
            4 * Grid::new(&board, narrow).unwrap().steps
        );
        assert!(matches!(
            Grid::new(
                &board,
                Config {
                    duration: 2,
                    ..fine
                }
            ),
            Err(Error::Size)
        ));
        assert!(matches!(
            Grid::new(
                &board,
                Config {
                    band: [0.2, 0.4],
                    ..fine
                }
            ),
            Err(Error::Size)
        ));
        let mut bare = board;
        bare.tracks = Default::default();
        bare.zones = Default::default();
        bare.components = Default::default();
        bare.vias = Default::default();
        assert!(matches!(
            g.material(&bare, &AtomicUsize::new(0)),
            Err(Error::Port)
        ));
    }
    #[test]
    #[ignore = "multi-resolution FDTD check, run with --profile ci"]
    fn fdtd_sweep() {
        let board = example("fdtd-sweep");
        let at = auto_port(&board).unwrap();
        for pitch in [1.5, 1., 0.65] {
            let g = Grid::new(
                &board,
                Config {
                    at,
                    pitch,
                    ..Config::default()
                },
            )
            .unwrap();
            let start = std::time::Instant::now();
            let result = solver::run(&board, g, &AtomicUsize::new(0)).unwrap();
            eprintln!(
                "{pitch} mm in {:?}, peak {:?}, residual {:.4}",
                start.elapsed(),
                result.best(),
                result.residual
            );
            assert!(result.best().is_some());
            assert!(result.peaks.iter().all(|x| x.is_finite() && *x > 0.));
            assert_eq!(result.curve.len(), 201);
            assert!(result.frames.windows(2).all(|f| f[0].time < f[1].time));
            assert!(result.frames.len() <= 144);
        }
    }
}

#[cfg(test)]
mod graded_tests {
    use super::*;
    #[test]
    fn monotonic_dual_intervals_and_outward_rounding() {
        let b = crate::App::open(Some(crate::tests::example::with_board("stretch")), false).board;
        let cfg = Config {
            at: auto_port(&b).unwrap(),
            air_mm: Some(15.),
            ..Default::default()
        };
        let regular = Grid::new(&b, cfg).unwrap();
        let g = Grid::new(
            &b,
            Config {
                graded: true,
                ..cfg
            },
        )
        .unwrap();
        assert_eq!(regular.dt, g.dt);
        assert!(g.n.iter().product::<usize>() < regular.n.iter().product());
        for a in 0..3 {
            assert!(g.air_min_mm[a] >= 15. - 1e-7);
            for i in 1..g.n[a] - 1 {
                let step = g.spacing(a, i, true);
                assert!(step > 0.);
                assert!(
                    (g.spacing(a, i, false) - (step + g.spacing(a, i - 1, true)) * 0.5).abs()
                        < 1e-9
                );
            }
        }
        assert_eq!(
            xy(g.point(g.port % g.n[0], g.port / g.n[0] % g.n[1])),
            cfg.at
        );
    }
    #[test]
    #[ignore = "compare uniform and graded domains"]
    fn rf_speed() {
        let b = crate::App::open(Some(crate::tests::example::with_board("rf-speed")), false).board;
        let mut peaks = vec![];
        for graded in [false, true] {
            let g = Grid::new(
                &b,
                Config {
                    at: auto_port(&b).unwrap(),
                    band: [2.2, 2.7],
                    air_mm: Some(20.),
                    graded,
                    long: true,
                    ..Default::default()
                },
            )
            .unwrap();
            let start = std::time::Instant::now();
            let data = solver::simulate(&b, g, &AtomicUsize::new(0), false).unwrap();
            eprintln!(
                "graded={graded} n={:?} elapsed={:?} peak={:?} residual={}",
                g.n,
                start.elapsed(),
                data.best(),
                data.residual
            );
            peaks.push(data.best().unwrap());
        }
        assert!((peaks[0][0] - peaks[1][0]).abs() < 0.04);
        assert!((peaks[0][1] - peaks[1][1]).abs() < 2.);
    }
}
