//! Read-only FDTD commands. Use the same grid, feed, sampler and spectrum as
//! the 3D panel. Only explicit antenna apply can commit a trial.
use super::{Board, Config, Grid, PML, auto_port, panel, solver, xy};
use crate::cli::read_json;
use serde_json::{Value, json};
use std::sync::atomic::AtomicUsize;
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Request {
    polarization: Option<solver::radiation::Polarization>,
    pattern_scale: Option<panel::Radius>,
    radiation_ghz: Option<f64>,
    loss_tangent: f64,
    feed_mm: Option<[f64; 2]>,
    band_ghz: Option<[f64; 2]>,
    pitch_mm: Option<f64>,
    air_mm: Option<f64>,
    ohms: Option<f64>,
    double_decay: bool,
    extended: bool,
    graded: bool,
    duration: Option<usize>,
    probe_mm: Option<[f64; 2]>,
    // A frame can be inspected as a spatial map on one of the three planes.
    frame: Option<usize>,
    plane: Option<usize>,
}
pub(super) fn check_duration(extended: bool, duration: usize) -> Result<(), Vec<String>> {
    if !matches!(duration, 1 | 2 | 4) || (!extended && duration != 1) {
        return Err(vec![
            "duration must be 1, or 2 or 4 with extended=true".into(),
        ]);
    }
    Ok(())
}
pub(crate) fn run(board: &Board, path: &str, preview: bool) -> Result<Value, Vec<String>> {
    let r: Request = read_json(path)?;
    if r.polarization.is_some() && r.pattern_scale.is_none() {
        return Err(vec![
            "polarization selects the radius table and requires pattern_scale".into(),
        ]);
    }
    if r.pattern_scale.is_some() && r.radiation_ghz.is_none() {
        return Err(vec!["pattern_scale requires radiation_ghz".into()]);
    }
    let defaults = Config::default();
    let cfg = Config {
        at: r.feed_mm.or_else(|| auto_port(board)).ok_or_else(|| {
            vec!["No generated feed. Specify feed_mm: [x,y] on top copper.".to_owned()]
        })?,
        band: r.band_ghz.unwrap_or(defaults.band),
        pitch: r.pitch_mm.unwrap_or(defaults.pitch),
        air_mm: r.air_mm,
        resistance: r.ohms.unwrap_or(defaults.resistance),
        extended: r.extended,
        graded: r.graded,
        radiation_ghz: r.radiation_ghz,
        loss_tangent: r.loss_tangent,
        long: r.double_decay,
        duration: r.duration.unwrap_or(1),
    };
    check_duration(cfg.extended, cfg.duration)?;
    let error = |e| vec![panel::error_message(e).to_owned()];
    let grid = Grid::new(board, cfg).map_err(error)?;
    if r.plane.is_some_and(|p| p > 2 || r.frame.is_none()) {
        return Err(vec!["plane requires frame and must be 0, 1 or 2".into()]);
    }
    let frame_count = grid.steps.div_ceil(solver::sample_interval(grid.steps));
    if r.frame.is_some_and(|f| f >= frame_count) {
        return Err(vec![format!("frame must be below {frame_count}")]);
    }
    if let Some(p) = r.probe_mm
        && (0..2)
            .any(|i| !(grid.coord(i, PML)..=grid.coord(i, grid.n[i] - 1 - PML)).contains(&p[i]))
    {
        return Err(vec!["probe_mm outside free grid".into()]);
    }
    let mut out = json!({"feed_mm":cfg.at,"grid":grid.n,"graded":cfg.graded,"steps":grid.steps,"step_ns":grid.dt,"pitch_mm":cfg.pitch,"dz_mm":grid.dz,"air_min_mm":grid.air_min_mm,"reduced_padding":grid.reduced_padding,"pml_cells":PML,"frames":frame_count,"ohms":cfg.resistance,"band_ghz":cfg.band});
    if preview {
        return Ok(out);
    }
    let data = solver::simulate(
        board,
        grid,
        &AtomicUsize::new(0),
        r.probe_mm.is_some() || r.frame.is_some(),
    )
    .map_err(error)?;
    out["curve_ghz_rl_db_x_ohm"] = json!(
        data.curve
            .iter()
            .map(|b| (b.point[0], b.point[1], b.reactance))
            .collect::<Vec<_>>()
    );
    out["crossings_ghz_db"] = json!(solver::crossings(&data.curve).collect::<Vec<_>>());
    out["peak_ghz_db"] = json!(data.best());
    out["radiation"] = json!(data.radiation);
    if let (Some(scale), Some(report)) = (r.pattern_scale, &data.radiation) {
        let pol = r.polarization.unwrap_or_default();
        out["radiation"]["polarization"] = json!(pol);
        out["radiation"]["overlay"] = json!(panel::overlay_frame(board, grid.cfg.at));
        out["radiation"]["pattern_scale"] = json!(scale);
        out["radiation"]["radius"] = json!(
            report
                .pattern(pol)
                .iter()
                .map(|row| row.iter().map(|v| scale.ratio(*v)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
    }
    out["residual"] = json!(data.residual);
    out["provisional"] = json!(data.provisional());
    out["heights_mm"] = json!(data.heights.map(|i| grid.height(i)));
    if !data.frames.is_empty() {
        let points: Vec<_> = data
            .locations()
            .map(|(x, y)| xy(grid.point(x, y)))
            .collect();
        let sample = |s: &solver::Sample| json!({"e_v_m":s.e,"h_a_m":s.h});
        if let Some(at) = r.probe_mm {
            let dist = |p: &[f64; 2]| (p[0] - at[0]).hypot(p[1] - at[1]);
            let (i, pos) = points
                .iter()
                .enumerate()
                .min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))
                .ok_or_else(|| vec!["No samples".to_owned()])?;
            out["probe_mm"] = json!(pos);
            out["timeline"]=json!(data.frames.iter().map(|f|json!({"ns":f.time,"planes":([0,1,2]).map(|j|sample(&f.samples[i+j*points.len()]))})).collect::<Vec<_>>());
        }
        if let Some(index) = r.frame {
            let plane = r.plane.unwrap_or(0);
            let f = data
                .frames
                .get(index)
                .ok_or_else(|| vec!["Frame unavailable".to_owned()])?;
            out["frame"] = json!({"ns":f.time,"plane":plane,"xy_mm":points,"samples":f.samples.chunks_exact(points.len()).nth(plane).unwrap_or_default().iter().map(sample).collect::<Vec<_>>()});
        }
    }
    Ok(out)
}
