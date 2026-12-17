//! Coupled routing and stack-aware checks shared by the layout panel and CLI.
use crate::App;
use copperweft_geom::{Point, Vec2};
use copperweft_model::{Stackup, Track};
use copperweft_units::{Nm, Unit};
use serde::Deserialize;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Vec<String>>;
fn fail<T>(why: &str) -> Result<T> {
    Err(vec![why.to_owned()])
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pair {
    pub(crate) nets: [String; 2],
    pub(crate) layer: u8,
    pub(crate) width: Nm,
    pub(crate) gap: Nm,
    #[serde(default)]
    pub(crate) spine: Vec<[Nm; 2]>,
    /// Maximum skew of this section, including the bends.
    pub(crate) tolerance: Option<Nm>,
}

// Intersect the parallel offsets at each vertex. The normal bisector
// compensates for the shorter inner bend without changing the edge gap.
impl Pair {
    pub(crate) fn route(self, app: &App) -> Result<[Track; 2]> {
        let mut points: Vec<_> = self.spine.iter().map(|&[x, y]| Point::new(x, y)).collect();
        let mut ends = None;
        let mut flipped = false;
        if points.is_empty() {
            let pins = |name: &str| -> Result<[Point; 2]> {
                let id = app.net_named(name)?;
                let net = app.board.netlist.get(id).unwrap();
                let [a, b] = net.pins.as_slice() else {
                    return fail("automatic pair needs two pins per net");
                };
                let locate = |pin: &copperweft_model::NetPin| {
                    let (at, _, side) = app.pad_of(&pin.pin.to_string())?;
                    if side.is_some_and(|l| l.0 + 1 != self.layer) {
                        return fail("pair layer does not reach the pad");
                    }
                    Ok(at)
                };
                Ok([locate(a)?, locate(b)?])
            };
            let p = pins(&self.nets[0])?;
            let mut n = pins(&self.nets[1])?;
            if p[0].distance_sq(n[1]) + p[1].distance_sq(n[0])
                < p[0].distance_sq(n[0]) + p[1].distance_sq(n[1])
            {
                n.swap(0, 1);
            }
            let a = p[0].midpoint(n[0]);
            let b = p[1].midpoint(n[1]);
            let v = b - a;
            flipped = v.cross(p[0] - a) < 0;
            let lead = (p[0].distance(n[0]).max(p[1].distance(n[1]))).max(self.width + self.gap);
            if v.length() <= lead * 2 {
                return fail("no room for paired launch");
            }
            let k = lead.to_f64(Unit::Mm) / v.length().to_f64(Unit::Mm);
            let inset = Vec2::new(mm(v.x.to_f64(Unit::Mm) * k)?, mm(v.y.to_f64(Unit::Mm) * k)?);
            points.extend([a + inset, b - inset]);
            ends = Some([p, n]);
        }
        if self.nets[0] == self.nets[1]
            || points.len() < 2
            || self.gap <= Nm::ZERO
            || self.width <= Nm::ZERO
            || self.tolerance.is_some_and(|t| t < Nm::ZERO)
        {
            return fail("expected two distinct nets, positive width/gap and a spine");
        }
        let mut normals = Vec::new();
        for p in points.windows(2) {
            let v = (p[1] - p[0]).perp_ccw();
            let (x, y) = (v.x.to_f64(Unit::Mm), v.y.to_f64(Unit::Mm));
            let length = x.hypot(y);
            if length == 0. {
                return fail("duplicate pair waypoint");
            }
            normals.push((x / length, y / length));
        }
        let half = (self.width + self.gap).to_f64(Unit::Mm) / 2.;
        let mut paths = [Vec::new(), Vec::new()];
        for (i, &at) in points.iter().enumerate() {
            let (x, y) = normals[i.saturating_sub(1)];
            let (u, v) = normals[i.min(normals.len() - 1)];
            let dot = x * u + y * v;
            if dot < -1e-9 {
                return fail("pair bend exceeds 90 degrees");
            }
            let k = half / (1. + dot);
            let offset = Vec2::new(mm((x + u) * k)?, mm((y + v) * k)?);
            paths[0].push(at + offset);
            paths[1].push(at - offset);
        }
        for path in &paths {
            if path
                .windows(2)
                .zip(points.windows(2))
                .any(|(p, q)| (p[1] - p[0]).dot(q[1] - q[0]) <= 0)
            {
                return fail("pair bend collapses a segment");
            }
        }
        if flipped {
            paths.swap(0, 1);
        }
        if let Some(ends) = ends {
            for (path, [a, b]) in paths.iter_mut().zip(ends) {
                path.insert(0, a);
                path.push(b);
            }
        }
        let [p, n] = paths;
        let mut pair = [
            app.named_track(&self.nets[0], self.layer, self.width, p)?,
            app.named_track(&self.nets[1], self.layer, self.width, n)?,
        ];
        let [a, b] = pair.each_ref().map(Track::length);
        if let Some(t) = self.tolerance
            && (a - b).abs() > t
        {
            let short = usize::from(b < a);
            tune(
                &mut pair[short],
                a.max(b),
                app.rules.clearance,
                (short == 0) != flipped,
            )?;
            if (pair[0].length() - pair[1].length()).abs() > t {
                return fail("pair skew exceeds tolerance");
            }
        }
        let pitch = self.width + self.gap - Nm::new(2);
        if pair[0]
            .segments()
            .any(|a| pair[1].segments().any(|b| a.violates_clearance(b, pitch)))
        {
            return fail("pair gap lost at a turn");
        }
        Ok(pair)
    }
}

fn mm(x: f64) -> Result<Nm> {
    Nm::parse(&format!("{x:.6}"), Unit::Mm).map_err(|e| vec![e.to_string()])
}

// One trapezoid on the longest straight. Two 45-degree ramps of run r
// add 2r(√2-1); any remaining length goes into the two vertical legs.
pub(crate) fn tune(line: &mut Track, target: Nm, clearance: Nm, left: bool) -> Result<()> {
    let extra = target - line.length();
    if extra < Nm::ZERO {
        return fail("target shorter than route");
    }
    if extra == Nm::ZERO {
        return Ok(());
    }
    let Some((i, s)) = line
        .segments()
        .enumerate()
        .max_by_key(|(_, s)| s.length_sq())
    else {
        return fail("empty track");
    };
    let length = s.length().to_f64(Unit::Mm);
    let delta = extra.to_f64(Unit::Mm);
    let step = (line.width + clearance).to_f64(Unit::Mm);
    if length < 5. * step {
        return fail("no straight section long enough to tune");
    }
    let r = step.min(delta / (2. * (std::f64::consts::SQRT_2 - 1.)));
    let h = r + (delta / 2. - r * (std::f64::consts::SQRT_2 - 1.)).max(0.);
    let v = s.delta();
    let (dx, dy) = (v.x.to_f64(Unit::Mm) / length, v.y.to_f64(Unit::Mm) / length);
    let a = (length - step * 1.5) / 2.;
    let b = length - a;
    let mut points = Vec::new();
    for (x, y) in [(a - r, 0.), (a, r), (a, h), (b, h), (b, r), (b + r, 0.)] {
        let y = if left { y } else { -y };
        points.push(line.points[i] + Vec2::new(mm(dx * x - dy * y)?, mm(dy * x + dx * y)?));
    }
    line.points.splice(i + 1..i + 1, points);
    line.points.dedup();
    if (target - line.length()).abs() > Nm::new(10) {
        return fail("tuning precision exceeded");
    }
    let segs: Vec<_> = line.segments().collect();
    for (j, s) in segs.iter().enumerate() {
        if segs.iter().skip(j + 2).any(|t| s.intersects(*t)) {
            return fail("tuning crosses its own track");
        }
    }
    Ok(())
}

impl App {
    pub(crate) fn check_signal_edit(&self, set: &copperweft_edit::ChangeSet) -> Result<()> {
        let mut trial = App::with(self.board.clone(), None, String::new());
        trial.rules = self.rules.clone();
        copperweft_edit::apply(&mut trial.board, set).map_err(|e| vec![e.to_string()])?;
        trial.refill_zones();
        let before = crate::local_route::Check::of(self);
        let after = crate::local_route::Check::of(&trial);
        if !after.preserves(&before) {
            return fail("routing would introduce DRC errors or disconnect copper");
        }
        Ok(())
    }
}

// Quasi-static boundary elements for rectangular copper between parallel planes.
// Solve for unit potential on one trace. The opposite trace is its negative
// image in odd mode. Mirror the lower half about the centre of the stack.
// Dimensions are in mm. The Green function includes both grounded planes.
fn stripline(h: f64, t: f64, w: f64, gap: Option<f64>, er: f64) -> f64 {
    use std::f64::consts::{E, PI};
    const FACE: usize = 24;
    const SIDE: usize = 6;
    const N: usize = FACE + 2 * SIDE;
    let k = PI / (2. * (2. * h + t));
    let index = |i: usize| f64::from(u32::try_from(i).expect("bounded panel index"));
    let dx = w / index(FACE);
    let dy = t / index(2 * SIDE);
    let panels: [_; N] = std::array::from_fn(|i| {
        if i < FACE {
            ((index(i) + 0.5) * dx, h, dx)
        } else {
            (
                if i < FACE + SIDE { 0. } else { w },
                h + (index((i - FACE) % SIDE) + 0.5) * dy,
                dy,
            )
        }
    });
    let mut a = [[1.; N + 1]; N];
    for (i, &(x, y, _)) in panels.iter().enumerate() {
        for (j, &(u, v, len)) in panels.iter().enumerate() {
            let green = |distance: f64, height: f64, same: bool| {
                if k * distance.abs() > 20. {
                    return 0.;
                }
                let r = (k * distance).sinh().powi(2);
                // On the source panel integrate the logarithmic singularity
                // over its length instead of sampling it at zero distance.
                let denominator = if same {
                    (k * len / (2. * E)).powi(2)
                } else {
                    r + (k * (y - height)).sin().powi(2)
                };
                ((r + (k * (y + height)).sin().powi(2)) / denominator).ln()
            };
            let pair = |d: f64, same| green(d, v, same) + green(d, 2. * h + t - v, false);
            a[i][j] = pair(x - u, i == j) - gap.map_or(0., |s| pair(x + u + s, false));
        }
    }
    // Eliminate the potential coefficients, then sum both halves' charges.
    for i in 0..N {
        let pivot = a[i];
        for row in &mut a[i + 1..] {
            let factor = row[i] / pivot[i];
            for j in i + 1..=N {
                row[j] -= factor * pivot[j];
            }
        }
    }
    let mut q = [0.; N];
    for i in (0..N).rev() {
        q[i] = (a[i][N] - (i + 1..N).map(|j| a[i][j] * q[j]).sum::<f64>()) / a[i][i];
    }
    376.730_313 / (er.sqrt() * 4. * PI * 2. * q.iter().sum::<f64>())
}

// Surface microstrip uses the iCE40 family handbook approximation.
// Both models assume continuous adjacent reference planes.
pub(crate) fn impedance(stack: &Stackup, layer: u8, width: Nm, gap: Nm) -> Result<Value> {
    let count = stack.copper_count();
    if count < 2 || !(1..=count).contains(&layer) || width <= Nm::ZERO || gap <= Nm::ZERO {
        return fail("expected a valid layer, adjacent reference, positive width and gap");
    }
    let i = usize::from(layer - 1);
    let d = &stack.dielectrics[i.saturating_sub(1)];
    let h = d.thickness.to_f64(Unit::Mm);
    let t = stack.copper[i].thickness.to_f64(Unit::Mm);
    let w = width.to_f64(Unit::Mm);
    let s = gap.to_f64(Unit::Mm);
    if h <= 0. || t <= 0. || !d.epsilon_r.is_finite() || d.epsilon_r < 1. {
        return fail("outside impedance approximation");
    }
    if layer != 1 && layer != count {
        let other = &stack.dielectrics[i];
        if d.thickness != other.thickness || (d.epsilon_r - other.epsilon_r).abs() > 1e-6 {
            return fail("asymmetric stripline requires a field solver");
        }
        // Limit panel aspect ratios and avoid extrapolating the inverse.
        let min = t / 4.;
        let max = (16. * t).min(4. * h);
        if !(min..=max).contains(&w) || s < t / 2. || t > h {
            return fail("stripline dimensions outside estimate range, use a field solver");
        }
        let single = stripline(h, t, w, None, d.epsilon_r);
        let diff = |width| 2. * stripline(h, t, width, Some(s), d.epsilon_r);
        let differential = diff(w);
        if !single.is_finite() || single <= 0. || !differential.is_finite() || differential <= 0. {
            return fail("outside impedance approximation");
        }
        let range = diff(max)..=diff(min);
        let solve = |target: f64| -> Option<Nm> {
            if !range.contains(&target) {
                return None;
            }
            let (mut lo, mut hi) = (min, max);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.;
                if diff(mid) > target {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            mm((lo + hi) / 2.).ok()
        };
        return Ok(json!({"model":"symmetric stripline estimate","layer":layer,
            "single_ohms":single,"differential_ohms":differential,
            "width_for_90_ohms":solve(90.),"width_for_100_ohms":solve(100.)}));
    }
    let k = 87. / (d.epsilon_r + 1.41).sqrt();
    let scale = 5.98 * h;
    let coupling = 2. * (1. - 0.48 * (-0.96 * s / h).exp());
    let z = k * (scale / (0.8 * w + t)).ln();
    if !z.is_finite() || z <= 0. {
        return fail("outside impedance approximation");
    }
    let solve = |ohms: f64| {
        let w = (scale / ((ohms / coupling) / k).exp() - t) / 0.8;
        (w > 0.).then(|| mm(w).ok()).flatten()
    };
    Ok(
        json!({"model":"surface microstrip estimate","layer":layer,"single_ohms":z,
        "differential_ohms":z*coupling,"width_for_90_ohms":solve(90.),"width_for_100_ohms":solve(100.)}),
    )
}

impl App {
    pub(crate) fn check_signal_group(&self, g: &copperweft_rules::SignalGroup) -> Result<()> {
        let mut ids = std::collections::BTreeSet::new();
        for name in &g.nets {
            if !ids.insert(self.net_named(name)?) {
                return fail("duplicate signal group member");
            }
        }
        if let Some(name) = &g.reference_ground {
            let id = self.net_named(name)?;
            if ids.contains(&id)
                || !self.board.netlist.get(id).is_some_and(|n| {
                    n.role == copperweft_model::NetRole::Ground
                        || n.name.eq_ignore_ascii_case("GND")
                })
            {
                return fail("expected a separate ground net for reference_ground");
            }
        }
        if ids.len() < 2 || g.max_spread < Nm::ZERO || g.stitch_radius <= Nm::ZERO {
            return fail(
                "expected at least two distinct nets, nonnegative max_spread and positive stitch_radius",
            );
        }
        Ok(())
    }
    pub(crate) fn signal_issues(&self) -> Vec<Value> {
        self.rules
            .signal_groups
            .iter()
            .filter_map(|g| {
                if let Err(errors) = self.check_signal_group(g) {
                    return Some(json!({"group":g,"errors":errors}));
                }
                let names = g.nets.iter().map(String::as_str).collect::<Vec<_>>();
                match self.measure_signals(&names, g.stitch_radius, g.reference_ground.as_deref()) {
                    Err(errors) => Some(json!({"group":g,"errors":errors})),
                    Ok((report, spread, ground_ok)) => {
                        let mut reasons = vec![];
                        match spread {
                            None => reasons.push("missing_track"),
                            Some(d) if d > g.max_spread => reasons.push("planar_spread"),
                            _ => {}
                        }
                        if g.require_ground && !ground_ok {
                            reasons.push("ground_return");
                        }
                        (!reasons.is_empty())
                            .then(|| json!({"group":g,"errors":reasons,"report":report}))
                    }
                }
            })
            .collect()
    }
    /// Report both budget coverage and actual necks. This uses the same
    /// worst permitted layer as automatic routing and the current DRC.
    pub(crate) fn power_report(&self) -> Vec<Value> {
        use copperweft_model::NetRole;
        let rules = self.rules.board_rules(&self.board);
        let mut rails = self
            .rules
            .loads
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        for net in self.board.netlist.nets() {
            if matches!(net.role, NetRole::Power | NetRole::PowerSwitchNode) {
                rails.insert(net.name.clone());
            }
        }
        rails.into_iter().map(|name|{
            let load=self.rules.loads.get(&name);
            let id=self.net_named(&name).ok();
            let required=rules.load_widths.get(&name).copied().filter(|w|*w>Nm::ZERO);
            let mut narrow=vec![];
            let actual=self.board.tracks.iter().filter(|(_,t)|id.is_some() && t.net==id).map(|(i,t)|{
                if required.is_some_and(|w|t.width<w){narrow.push(format!("track#{i}"));}
                t.width
            }).min();
            let issue=if id.is_none(){Some("unknown_net")}else if load.is_none(){Some("missing_load")}else if required.is_none(){Some("no_routing_width")}else if !narrow.is_empty(){Some("undersized")}else if actual.is_none(){Some("no_tracks")}else{None};
            json!({"net":name,"load":load,"required":required,"minimum_track":actual,"narrow_tracks":narrow,"issue":issue})
        }).collect()
    }

    pub(crate) fn signal_report(&self, names: &[&str], radius: Nm) -> Result<Value> {
        self.measure_signals(names, radius, None).map(|m| m.0)
    }
    /// Uses actual poured polygons including holes. A continuous reference
    /// must exist on one adjacent layer for the entire track section.
    fn measure_signals(
        &self,
        names: &[&str],
        radius: Nm,
        reference: Option<&str>,
    ) -> Result<(Value, Option<Nm>, bool)> {
        let mut ground_ok = true;
        if names.is_empty() || radius <= Nm::ZERO {
            return fail("expected signal nets and positive stitching radius");
        }
        let grounds = self
            .board
            .netlist
            .nets()
            .filter(|n| {
                n.role == copperweft_model::NetRole::Ground || n.name.eq_ignore_ascii_case("GND")
            })
            .collect::<Vec<_>>();
        let ground = match reference {
            Some(name) => Some(self.net_named(name)?),
            None => grounds
                .iter()
                .find(|n| n.name.eq_ignore_ascii_case("GND"))
                .or_else(|| (grounds.len() == 1).then(|| &grounds[0]))
                .and_then(|n| self.net_named(&n.name).ok()),
        };
        let gnd = |net| ground.is_some() && net == ground;
        let items = copperweft_drc::items(&self.board, &self.board.netlist, &Default::default());
        let rules = self.rules.board_rules(&self.board);
        // Only restore clearances of this group's own pads and vias, clipped
        // to internal holes. Never extend a plane edge across a split.
        use copperweft_rules::ItemKind;
        let zone_context = copperweft_rules::ItemContext {
            kind: Some(ItemKind::Zone),
            net_name: ground
                .and_then(|id| self.board.netlist.get(id))
                .map(|n| n.name.clone()),
            net_role: ground
                .and_then(|id| self.board.netlist.get(id))
                .map(|n| n.role),
            ..Default::default()
        };
        let mut planes = vec![];
        for z in self.board.zones.values().filter(|z| gnd(z.net)) {
            let mut relief = vec![];
            for item in &items {
                if !matches!(item.kind, ItemKind::Via | ItemKind::Pad)
                    || !item.net.as_deref().is_some_and(|n| names.contains(&n))
                    || !z.layers.iter().any(|l| item.on_layer(*l))
                {
                    continue;
                }
                let gap = rules
                    .clearance_between(
                        &zone_context,
                        &item.context(),
                        z.layers.first().copied(),
                        self.board.stackup.copper_count(),
                    )
                    .value
                    .max(z.clearance)
                    + crate::POLYGON_SLACK * 2;
                relief.extend(copperweft_geom::offset(
                    &item.shape,
                    gap,
                    copperweft_geom::JoinStyle::CLEARANCE,
                ));
            }
            let relief = std::rc::Rc::new(copperweft_geom::union_all(&relief));
            for fill in z.filled.iter().flatten() {
                planes.push((
                    &z.layers,
                    fill,
                    copperweft_geom::Polygon::new(fill.outer().clone()),
                    relief.clone(),
                ));
            }
        }
        let mut lines = Vec::new();
        let mut lengths = Vec::new();
        for name in names {
            let net = Some(self.net_named(name)?);
            let mut length = Nm::ZERO;
            let mut gaps = Vec::new();
            let mut widths = std::collections::BTreeSet::new();
            let mut layers = std::collections::BTreeSet::new();
            for (id, t) in self.board.tracks.iter().filter(|(_, t)| t.net == net) {
                length += t.length();
                widths.insert(t.width);
                layers.insert(t.layer.0 + 1);
                let copper = t.copper();
                let covered = !copper.is_empty()
                    && planes.iter().any(|(layers, fill, outer, relief)| {
                        layers.iter().any(|l| l.0.abs_diff(t.layer.0) == 1)
                            && copperweft_geom::difference(&copper, std::slice::from_ref(outer))
                                .is_empty()
                            && copperweft_geom::difference(
                                &copperweft_geom::difference(&copper, std::slice::from_ref(*fill)),
                                relief,
                            )
                            .is_empty()
                    });
                if !covered {
                    gaps.push(format!("track#{id}"));
                }
            }
            let mut missing = Vec::new();
            for (id, v) in self.board.vias.iter().filter(|(_, v)| v.net == net) {
                if !self.board.vias.values().any(|other| {
                    gnd(other.net)
                        && other.connects(v.from)
                        && other.connects(v.to)
                        && other.at.distance(v.at) <= radius
                }) {
                    missing.push(format!("via#{id}"));
                }
            }
            ground_ok &= gaps.is_empty() && missing.is_empty();
            lengths.push(length);
            lines.push(
                json!({"net":name,"planar_length":length,"widths":widths,"layers":layers,
                "without_continuous_adjacent_ground":gaps,"without_nearby_ground_via":missing}),
            );
        }
        let spread = if lengths.len() > 1 && !lengths.contains(&Nm::ZERO) {
            Some(*lengths.iter().max().unwrap() - *lengths.iter().min().unwrap())
        } else {
            None
        };
        Ok((
            json!({"signals":lines,"stitch_radius":radius,"planar_spread":spread}),
            spread,
            ground_ok,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Fanout;
    use copperweft_model::{Board, CopperLayer, Net, Via};
    fn test_app() -> App {
        let mut board = Board::new();
        for name in ["P", "N", "GND"] {
            board.netlist.add(Net::new(name));
        }
        App::with(board, None, String::new())
    }
    fn batch(app: &App, value: Value) -> Result<copperweft_edit::ChangeSet> {
        app.fanout_changes(serde_json::from_value::<Fanout>(value).unwrap())
    }
    #[test]
    fn automatic_pair_launches_on_pads_and_enig_clears_the_finish_blocker() {
        use copperweft_model::{
            Component, Footprint, NetPin, Pad, PadShape, PinRef, SurfaceFinish,
        };
        let mut board = Board::new();
        let fp = board.add_footprint(Footprint::new("BGA").with_pads(
            ["P", "N"].into_iter().zip([-500000, 500000]).map(|(n, y)| {
                Pad::smd(
                    n,
                    PadShape::Circle {
                        diameter: Nm::new(250000),
                    },
                    Point::from_nm(0, y),
                )
            }),
        ));
        for (name, x) in [("A", 0), ("B", 10000000)] {
            board.add_component(Component::new(name, fp, Point::from_nm(x, 0)));
        }
        for name in ["P", "N"] {
            board.netlist.add(
                Net::new(name).with_pins(["A", "B"].map(|r| NetPin::new(PinRef::new(r, name)))),
            );
        }
        let mut app = App::with(board, None, String::new());
        assert_eq!(
            app.drc_report()
                .1
                .errors()
                .filter(|v| v.constraint == "fab_finish")
                .count(),
            4
        );
        app.board.stackup.finish = SurfaceFinish::Enig;
        let set = batch(
            &app,
            json!({"pairs":[{"nets":["P","N"],"layer":1,"width":"0.2mm","gap":"0.3mm"}]}),
        )
        .unwrap();
        copperweft_edit::apply(&mut app.board, &set).unwrap();
        assert!(!app.drc_report().1.has_errors());
    }

    #[test]
    fn coupled_corner_tunes_the_inner_lane_and_checks_both_before_commit() {
        let mut app = test_app();
        let mut pair = json!({"nets":["P","N"],"layer":1,"width":"0.2mm","gap":"0.3mm",
            "spine":[["0mm","0mm"],["12mm","0mm"],["12mm","10mm"]],"tolerance":"0.001mm"});
        let set = batch(&app, json!({"pairs":[pair]})).unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(app.board.tracks.len(), 0);
        copperweft_edit::apply(&mut app.board, &set).unwrap();
        let mut lines = app.board.tracks.values();
        let a = lines.next().unwrap();
        let b = lines.next().unwrap();
        assert!((a.length() - b.length()).abs() <= Nm::new(10));
        assert!(a.points.len() > 3 || b.points.len() > 3);
        assert_eq!(a.points[0].distance(b.points[0]), Nm::new(500_000));
        pair["spine"] = json!([["6mm", "-4mm"], ["6mm", "4mm"]]);
        assert!(batch(&app, json!({"pairs":[pair]})).is_err());
        assert_eq!(app.board.tracks.len(), 2);
    }
    #[test]
    fn signal_groups_fail_closed_and_survive_reload() {
        let mut app = test_app();
        let group = json!({"nets":["P","N"],"max_spread":"0.1mm","stitch_radius":"1mm","require_ground":false});
        let spec = |g: Value| serde_json::from_value(json!({"signal_groups":[g]})).unwrap();
        let mut duplicate = group.clone();
        duplicate["nets"] = json!(["P", "P"]);
        assert!(app.set_rules(&spec(duplicate)).is_err());
        app.set_rules(&spec(group)).unwrap();
        assert_eq!(app.signal_issues()[0]["errors"], json!(["missing_track"]));
        assert!(crate::compact::require_clean(&json!({"drc_errors":0,"unrouted":0,"preview_blocked_by":[],"signal_issues":app.signal_issues()})).is_err());
        for (name, x) in [("P", 1000000), ("N", 1100000)] {
            app.board.add_track(
                Track::segment(
                    Point::ORIGIN,
                    Point::from_nm(x, 0),
                    Nm::new(200000),
                    CopperLayer(0),
                )
                .with_net(app.net_named(name).unwrap()),
            );
        }
        assert!(app.signal_issues().is_empty());
        app.rules.signal_groups[0].max_spread = Nm::new(99999);
        app.rules.signal_groups[0].require_ground = true;
        assert_eq!(
            app.signal_issues()[0]["errors"],
            json!(["planar_spread", "ground_return"])
        );
        assert_eq!(crate::Rules::from_stored(&app.rules.stored()), app.rules);
        assert!(
            app.board_check()["fab_blocked_by"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["rule"] == "signal_group")
        );
    }
    #[test]
    fn current_budget_checks_necks_and_stale_names() {
        let mut app = test_app();
        let id = app.net_named("P").unwrap();
        app.board.netlist.get_mut(id).unwrap().role = copperweft_model::NetRole::Power;
        assert_eq!(app.power_report()[0]["issue"], "missing_load");
        app.rules.require_power_loads = true;
        assert!(
            app.board_check()["fab_blocked_by"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["rule"] == "missing_power_load")
        );
        let load = serde_json::from_value(json!({"milliamps":2000,"rise_c":10})).unwrap();
        app.rules.loads.insert("P".into(), load);
        app.rules.loads.insert("Z".into(), load);
        app.board.add_track(
            Track::segment(
                Point::ORIGIN,
                Point::from_nm(200000, 0),
                Nm::new(100000),
                CopperLayer(0),
            )
            .with_net(id),
        );
        let report = app.power_report();
        assert_eq!(report[0]["issue"], "undersized");
        assert_eq!(report[0]["narrow_tracks"].as_array().unwrap().len(), 1);
        assert_eq!(report[1]["issue"], "unknown_net");
        assert_eq!(crate::Rules::from_stored(&app.rules.stored()), app.rules);
    }
    #[test]
    fn existing_auto_section_can_be_tuned_once_then_undone() {
        use copperweft_model::{Author, Provenance};
        let mut app = test_app();
        let id = app.board.add_track(
            Track::segment(
                Point::ORIGIN,
                Point::from_nm(8000000, 0),
                Nm::new(200000),
                CopperLayer(0),
            )
            .with_net(app.net_named("P").unwrap())
            .with_provenance(Provenance::generated(Author::AutoRoute)),
        );
        let request = json!({"tune":{format!("track#{id}"):"9mm"}});
        let set = batch(&app, request.clone()).unwrap();
        app.editor.apply_changes(&mut app.board, &set).unwrap();
        assert!(
            (app.board.tracks.get(id).unwrap().length() - Nm::new(9000000)).abs() <= Nm::new(10)
        );
        assert!(batch(&app, request).is_err());
        app.editor.undo(&mut app.board);
        assert_eq!(app.board.tracks.get(id).unwrap().length(), Nm::new(8000000));
    }

    #[test]
    fn drill_span_and_exact_edge_clearance() {
        let mut app = test_app();
        let via = json!({"net":"P","at":["0mm","0mm"],"span":[3,2]});
        let set = batch(&app, json!({"vias":[via]})).unwrap();
        copperweft_edit::apply(&mut app.board, &set).unwrap();
        let v = app.board.vias.values().next().unwrap();
        assert_eq!((v.from.0, v.to.0), (1, 2));
        assert!(
            batch(
                &app,
                json!({"vias":[{"net":"N","at":["2mm","0mm"],"span":[1,5]}]})
            )
            .is_err()
        );
        app.rules.fab.min_via_to_track = Nm::new(400_000);
        let track = |layer, y| json!({"tracks":[{"net":"N","layer":layer,"points":[["-2mm",y],["2mm",y]],"target_length":"4mm"}]});
        assert!(batch(&app, track(1, "0mm")).is_ok());
        assert!(batch(&app, track(2, "0.65mm")).is_ok());
        assert!(batch(&app, track(2, "0.649999mm")).is_err());
        assert_eq!(app.board.tracks.len(), 0);
    }
    #[test]
    fn current_width_follows_copper_and_is_used_by_drc() {
        let mut app = test_app();
        app.rules.loads =
            serde_json::from_value(json!({"P":{"milliamps":2000,"rise_c":10}})).unwrap();
        let width = |a: &App| a.rules.board_rules(&a.board).load_widths["P"];
        let w = width(&app);
        assert!(w > Nm::new(1_000_000));
        app.board.stackup.copper[1].thickness = Nm::new(18000);
        assert!(width(&app) > w);
        app.add_track(
            "P",
            2,
            w,
            vec![Point::ORIGIN, Point::from_nm(10_000_000, 0)],
        )
        .unwrap();
        assert!(
            app.drc_report()
                .1
                .errors()
                .any(|v| v.constraint == "track_width")
        );
        assert_eq!(crate::Rules::from_stored(&app.rules.stored()), app.rules);
    }
    #[test]
    fn symmetric_stripline_resolves_copper_thickness_and_inverts_width() {
        let mut stack = Stackup::standard(3);
        for d in &mut stack.dielectrics {
            d.thickness = Nm::new(200_000);
            d.epsilon_r = 4.;
        }
        let z = impedance(&stack, 2, Nm::new(120_000), Nm::new(100_000)).unwrap();
        // Reference cross-section refined to 100 panels across each face.
        assert!(
            (z["single_ohms"].as_f64().unwrap() - 55.51).abs() < 0.3,
            "{z}"
        );
        assert!(
            (z["differential_ohms"].as_f64().unwrap() - 80.68).abs() < 0.4,
            "{z}"
        );
        for (key, target, expected) in [
            ("width_for_90_ohms", 90., 80000),
            ("width_for_100_ohms", 100., 50000),
        ] {
            let width: Nm = serde_json::from_value(z[key].clone()).unwrap();
            assert!((width.as_nm() - expected).abs() < 1500, "{z}");
            let check = impedance(&stack, 2, width, Nm::new(100000)).unwrap();
            assert!((check["differential_ohms"].as_f64().unwrap() - target).abs() < 0.01);
        }
        assert!(impedance(&stack, 2, Nm::new(120_000), Nm::new(10_000)).is_err());
        let far = impedance(&stack, 2, Nm::new(120_000), Nm::new(1_000_000_000)).unwrap();
        assert!(
            (far["differential_ohms"].as_f64().unwrap()
                - 2. * far["single_ohms"].as_f64().unwrap())
            .abs()
                < 0.001
        );
    }

    #[test]
    fn microstrip_uses_outer_dielectric_only() {
        let mut stack = Stackup::standard(12);
        let z = |s: &Stackup, l| impedance(s, l, Nm::new(120_000), Nm::new(100_000));
        assert!(z(&stack, 2).is_err());
        stack.dielectrics[1] = stack.dielectrics[0].clone();
        assert_eq!(
            z(&stack, 2).unwrap()["model"],
            "symmetric stripline estimate"
        );
        let a = z(&stack, 1).unwrap()["differential_ohms"].as_f64().unwrap();
        assert!((a - 115.59).abs() < 0.02);
        stack.dielectrics[0].epsilon_r = 5.;
        assert!(z(&stack, 1).unwrap()["differential_ohms"].as_f64().unwrap() < a);
        assert_eq!(z(&stack, 12).unwrap()["differential_ohms"], a);
    }
    #[test]
    fn ground_slot_and_stitching_are_measured_on_the_actual_fill() {
        use copperweft_geom::{Contour, Polygon};
        use copperweft_model::Zone;
        let mut app = test_app();
        let g = app.net_named("GND").unwrap();
        let p = app.net_named("P").unwrap();
        let rect = |r: i64| {
            Contour::new(vec![
                Point::from_nm(-r, -r),
                Point::from_nm(r, -r),
                Point::from_nm(r, r),
                Point::from_nm(-r, r),
            ])
        };
        let mut zone = Zone::new(
            rect(5000000),
            vec![CopperLayer(1)],
            Nm::new(200000),
            Nm::new(200000),
        )
        .with_net(g);
        zone.filled = Some(vec![Polygon::new(zone.outline.clone())]);
        let id = app.board.add_zone(zone);
        app.board.add_track(
            Track::segment(
                Point::from_nm(-2000000, 0),
                Point::from_nm(2000000, 0),
                Nm::new(200000),
                CopperLayer(0),
            )
            .with_net(p),
        );
        let via = |at| Via::through(at, Nm::new(600000), Nm::new(300000), &Stackup::default());
        app.board
            .add_via(via(Point::from_nm(2000000, 0)).with_net(p));
        let read =
            |a: &App| a.signal_report(&["P"], Nm::new(1000000)).unwrap()["signals"][0].clone();
        let hole = copperweft_model::circle_contour(
            Point::from_nm(2000000, 0),
            Nm::new(500000),
            Nm::new(2000),
        );
        app.board
            .zones
            .get_mut(id)
            .unwrap()
            .filled
            .as_mut()
            .unwrap()[0]
            .add_hole(hole);
        let mut other = copperweft_model::Net::new("AGND");
        other.role = copperweft_model::NetRole::Ground;
        let agnd = app.board.netlist.add(other);
        app.board
            .add_via(via(Point::from_nm(2200000, 0)).with_net(agnd));
        let saved = app
            .board
            .zones
            .get_mut(id)
            .unwrap()
            .filled
            .replace(vec![Polygon::new(rect(2050000))]);
        assert_eq!(
            read(&app)["without_continuous_adjacent_ground"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        app.board.zones.get_mut(id).unwrap().filled = saved;
        let before = read(&app);
        assert_eq!(before["without_continuous_adjacent_ground"], json!([]));
        assert_eq!(
            before["without_nearby_ground_via"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        app.board
            .zones
            .get_mut(id)
            .unwrap()
            .filled
            .as_mut()
            .unwrap()[0]
            .add_hole(rect(500000));
        app.board
            .add_via(via(Point::from_nm(2900000, 0)).with_net(g));
        let after = read(&app);
        assert_eq!(
            after["without_continuous_adjacent_ground"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(after["without_nearby_ground_via"], json!([]));
    }
}
