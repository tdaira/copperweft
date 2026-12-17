//! Conservative world-space bounding boxes for enclosure review.
use crate::App;
use copperweft_solid::{Shapes, V3};
use copperweft_units::Unit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize, Debug, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Bounds {
    min: V3,
    max: V3,
}
// Half a nanometre in mm: rotation roundoff must not turn contact into overlap.
const EPS: f64 = 0.000_000_5;
impl Bounds {
    fn valid(&self) -> bool {
        (0..3).all(|i| {
            self.min[i].is_finite() && self.max[i].is_finite() && self.min[i] < self.max[i]
        })
    }
    fn intersects(&self, b: &Self) -> bool {
        (0..3).all(|i| self.min[i] + EPS < b.max[i] && b.min[i] + EPS < self.max[i])
    }
    fn encloses(&self, b: &Self) -> bool {
        (0..3).all(|i| self.min[i] <= b.min[i] + EPS && self.max[i] + EPS >= b.max[i])
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Space {
    name: String,
    owner: Option<String>,
    bounds: Bounds,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spec {
    #[serde(skip)]
    inactive_exemptions: Vec<String>,
    enclosure: Option<Bounds>,
    #[serde(default)]
    keepouts: Vec<Space>,
}
impl App {
    pub(crate) fn mechanical(&self, spec: Spec) -> Result<Value, Vec<String>> {
        let thickness = self.board.stackup.total_thickness().to_f64(Unit::Mm);
        if thickness <= 0. || spec.enclosure.is_some_and(|b| !b.valid()) {
            return Err(vec![
                "expected positive board thickness and ordered enclosure bounds".into(),
            ]);
        }
        for zone in &spec.keepouts {
            if !zone.bounds.valid()
                || zone.name.trim().is_empty()
                || zone.owner.as_ref().is_some_and(|r| {
                    self.board
                        .component_by_reference(r)
                        .is_none_or(|(_, c)| c.dnp)
                })
            {
                return Err(vec![format!(
                    "invalid mechanical keepout or missing populated owner: {}",
                    zone.name
                )]);
            }
        }
        let mut shapes = if cfg!(test) {
            Shapes::new()
        } else {
            Shapes::installed()
        };
        shapes.near(
            self.path
                .iter()
                .flat_map(|p| [Some(p.as_path()), p.parent()])
                .flatten()
                .map(std::path::Path::to_path_buf)
                .collect(),
        );
        let mut parts = vec![];
        let mut copper_only = vec![];
        let mut incomplete = vec![];
        let mut hits = vec![];
        for c in self.board.components.values().filter(|c| !c.dnp) {
            let r = &c.reference;
            let Some(fp) = self.board.footprint_of(c) else {
                incomplete.push(r);
                continue;
            };
            if copperweft_solid::parts::copper_only(c, fp) {
                copper_only.push(r);
                continue;
            }
            let (model, complete) =
                copperweft_solid::parts::placed_model(c, fp, thickness, &mut shapes);
            let Some((min, max)) = model.bounds() else {
                incomplete.push(r);
                continue;
            };
            let bounds = Bounds { min, max };
            if !complete || !bounds.valid() {
                incomplete.push(r);
            }
            if spec.enclosure.is_some_and(|b| !b.encloses(&bounds)) {
                hits.push(json!({"outside":r}));
            }
            for zone in &spec.keepouts {
                if zone.owner.as_ref() != Some(r) && bounds.intersects(&zone.bounds) {
                    hits.push(json!({"keepout":zone.name,"part":r}));
                }
            }
            for (other, b) in &parts {
                if bounds.intersects(b) {
                    hits.push(json!({"pair":[other,r]}));
                }
            }
            parts.push((r, bounds));
        }
        Ok(
            json!({"method":"AABB candidates in mm; verify actual clearances","inactive_exemptions":spec.inactive_exemptions,"enclosure_checked":spec.enclosure.is_some(),"keepouts_checked":spec.keepouts.len(),"assumed_copper_only":copper_only,"incomplete_models":incomplete,"candidates":hits,"bounds":parts,"board_thickness":thickness}),
        )
    }
}
use copperweft_i18n::tr;
use eframe::egui;
type Outcome = Result<Value, Vec<String>>;
pub(crate) enum Fit {
    Running(std::sync::mpsc::Receiver<Outcome>),
    Done(Outcome),
}
impl Fit {
    pub(crate) fn start(app: &App, spec: Spec) -> Self {
        let (board, path) = (app.board.clone(), app.path.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let trial = App::with(board, path, String::new());
            let _ = tx.send(trial.mechanical(spec));
        });
        Self::Running(rx)
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Check 3D fit"));
        if let Self::Running(rx) = self {
            match rx.try_recv() {
                Ok(r) => *self = Self::Done(r),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    *self = Self::Done(Err(vec![tr!("Check interrupted").into()]))
                }
                Err(_) => {
                    ui.spinner();
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(40));
                }
            }
        }
        if let Self::Done(Err(errors)) = self {
            ui.colored_label(crate::theme::DANGER, errors.join(", "));
        }
        if let Self::Done(Ok(data)) = self {
            ui.label(format!(
                "{} · {}    {} · {}",
                tr!("Enclosures checked"),
                u8::from(data["enclosure_checked"] == true),
                tr!("Keepouts checked"),
                data["keepouts_checked"]
            ));
            let hits = data["candidates"].as_array().unwrap();
            ui.label(format!(
                "{} · {}",
                tr!("Bounding box candidates (verify clearances)"),
                hits.len()
            ));
            egui::ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() * 0.45)
                .show(ui, |ui| {
                    for warning in data["inactive_exemptions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        ui.colored_label(
                            crate::theme::WARN,
                            format!("{} · {warning}", tr!("Inactive exemption (missing or DNP)")),
                        );
                    }
                    for row in hits {
                        let refs = if let Some(pair) = row["pair"].as_array() {
                            pair.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        } else {
                            vec![
                                row["outside"]
                                    .as_str()
                                    .or(row["part"].as_str())
                                    .unwrap_or_default()
                                    .to_owned(),
                            ]
                        };
                        if ui
                            .button(format!(
                                "3D · {} {}",
                                refs.join(" + "),
                                if row["outside"].is_string() {
                                    tr!("Outside enclosure")
                                } else {
                                    row["keepout"].as_str().unwrap_or_default()
                                }
                            ))
                            .clicked()
                        {
                            app.show_3d();
                            let bottom = refs
                                .first()
                                .and_then(|r| app.board.component_by_reference(r))
                                .is_some_and(|(_, c)| c.side == copperweft_model::Side::Bottom);
                            app.view3d
                                .look_from(25., if bottom { -55. } else { 55. }, 1.);
                            app.status = refs.join(" + ");
                            app.view3d.highlight(refs);
                            ui.close_kind(egui::UiKind::Modal);
                        }
                    }
                    for (label, key) in [
                        (tr!("Incomplete models"), "incomplete_models"),
                        (tr!("Assumed copper only"), "assumed_copper_only"),
                    ] {
                        let names = data[key]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>();
                        ui.label(format!("{label} ({})  {}", names.len(), names.join(", ")));
                    }
                });
        }
        if ui.button(tr!("Close report")).clicked() {
            ui.close_kind(egui::UiKind::Modal);
        }
    }
}

use copperweft_rules::Volume;
use copperweft_units::Nm;
impl App {
    fn absent(&self, r: &str) -> bool {
        self.board
            .component_by_reference(r)
            .is_none_or(|(_, c)| c.dnp)
    }
    /// A stale exemption must not suppress the other checks. Leave the stored rules untouched.
    pub(crate) fn project_limits(&self) -> Result<Spec, Vec<String>> {
        let mut volumes = self.rules.volumes.clone();
        let mut warnings = Vec::new();
        for volume in &mut volumes {
            if let Some(name) = &volume.name
                && let Some(owner) = &volume.owner
                && self.absent(owner)
            {
                warnings.push(format!("{name} · {owner}"));
                volume.owner = None;
            }
        }
        let mut spec = self.volume_spec(&volumes)?;
        spec.inactive_exemptions = warnings;
        Ok(spec)
    }
    pub(crate) fn volume_spec(&self, rows: &[Volume]) -> Result<Spec, Vec<String>> {
        let mut spec = Spec::default();
        let mut names = std::collections::BTreeSet::new();
        for row in rows {
            let bounds = Bounds {
                min: row.min.map(|v| v.to_f64(Unit::Mm)),
                max: row.max.map(|v| v.to_f64(Unit::Mm)),
            };
            let invalid = || {
                vec![
                    tr!("Board coordinates (mm). Check bounds, unique names and fitted parts.")
                        .to_owned(),
                ]
            };
            if !bounds.valid() {
                return Err(invalid());
            }
            if let Some(name) = &row.name {
                if name.trim().is_empty()
                    || !names.insert(name.trim())
                    || row.owner.as_ref().is_some_and(|r| self.absent(r))
                {
                    return Err(invalid());
                }
                spec.keepouts.push(Space {
                    name: name.clone(),
                    owner: row.owner.clone(),
                    bounds,
                });
            } else if row.owner.is_some() || spec.enclosure.replace(bounds).is_some() {
                return Err(invalid());
            }
        }
        Ok(spec)
    }
}
#[derive(Default)]
struct Draft {
    name: Option<String>,
    owner: String,
    xyz: [[String; 3]; 2],
}
impl Draft {
    fn parse(&self) -> Option<Volume> {
        let mut xyz = [[Nm::ZERO; 3]; 2];
        for (src, dst) in self.xyz.iter().zip(&mut xyz) {
            for (s, out) in src.iter().zip(dst) {
                if s.contains(',') {
                    return None;
                }
                *out = Nm::parse(s.trim(), Unit::Mm).ok()?;
            }
        }
        Some(Volume {
            name: self.name.as_ref().map(|s| s.trim().to_owned()),
            owner: (!self.owner.trim().is_empty()).then(|| self.owner.trim().to_owned()),
            min: xyz[0],
            max: xyz[1],
        })
    }
}
pub(crate) struct Volumes {
    rows: Vec<Draft>,
    invalid: bool,
}
impl Volumes {
    pub(crate) fn new(v: &[Volume]) -> Self {
        Self {
            rows: v
                .iter()
                .map(|r| Draft {
                    name: r.name.clone(),
                    owner: r.owner.clone().unwrap_or_default(),
                    xyz: [r.min, r.max].map(|a| a.map(crate::millimetres)),
                })
                .collect(),
            invalid: false,
        }
    }
    fn validated(&self, app: &App) -> Option<Vec<Volume>> {
        let rows = self
            .rows
            .iter()
            .map(Draft::parse)
            .collect::<Option<Vec<_>>>()?;
        app.volume_spec(&rows).ok()?;
        Some(rows)
    }
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.heading(tr!("Mechanical limits"));
        let hint = tr!("Board coordinates (mm). Check bounds, unique names and fitted parts.");
        if self.invalid && self.validated(app).is_none() {
            ui.colored_label(crate::theme::DANGER, hint);
        } else {
            ui.label(hint);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.rows.iter().any(|v| v.name.is_none()),
                    egui::Button::new(tr!("Enclosure")),
                )
                .clicked()
            {
                self.rows.push(Draft::default());
            }
            if ui.button(tr!("Add keepout")).clicked() {
                self.rows.push(Draft {
                    name: Some(String::new()),
                    ..Default::default()
                });
            }
        });
        let mut remove = None;
        egui::ScrollArea::both()
            .max_height(ui.ctx().content_rect().height() * 0.45)
            .show(ui, |ui| {
                for (i, v) in self.rows.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.separator();
                        ui.horizontal(|ui| {
                            if let Some(name) = &mut v.name {
                                ui.add(
                                    egui::TextEdit::singleline(name)
                                        .desired_width(155.)
                                        .hint_text(tr!("Space name")),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut v.owner)
                                        .desired_width(200.)
                                        .hint_text(tr!("Exempt part (optional)")),
                                );
                            } else {
                                ui.strong(tr!("Enclosure"));
                            }
                            if ui.button(tr!("Delete")).clicked() {
                                remove = Some(i);
                            }
                        });
                        for (key, row) in ["min", "max"].into_iter().zip(&mut v.xyz) {
                            ui.horizontal(|ui| {
                                ui.label(key);
                                for (axis, s) in ["X", "Y", "Z"].into_iter().zip(row) {
                                    ui.label(axis);
                                    ui.add(
                                        egui::TextEdit::singleline(s)
                                            .desired_width(100.)
                                            .hint_text(format!("{axis} {key}")),
                                    );
                                }
                            });
                        }
                    });
                }
            });
        if let Some(i) = remove {
            self.rows.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button(tr!("Save limits")).clicked() {
                if let Some(rows) = self.validated(app) {
                    if app.rules.volumes != rows {
                        app.rules.volumes = rows;
                        app.extra_edits += 1;
                        app.view3d.forget();
                    }
                    ui.close_kind(egui::UiKind::Modal);
                } else {
                    self.invalid = true;
                }
            }
            if ui.button(tr!("Cancel")).clicked() {
                ui.close_kind(egui::UiKind::Modal);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Board, Component, Footprint, Pad, PadShape, Side};
    #[test]
    fn touching_is_not_penetration() {
        let top = Bounds {
            min: [0.; 3],
            max: [1.; 3],
        };
        let mut below = Bounds {
            min: [0., 0., -1.],
            max: [1., 1., 6e-17],
        };
        assert!(!below.intersects(&top));
        below.max[2] = 1e-6;
        assert!(below.intersects(&top));
        let mut inside = top;
        inside.min[2] = -6e-17;
        assert!(top.encloses(&inside));
    }

    #[test]
    fn enclosure_insertion_and_population() {
        let mut b = Board::new();
        let fp = b.add_footprint(Footprint::new("0402").with_pads(
            [-500000, 500000].into_iter().map(|x| {
                Pad::smd(
                    "1",
                    PadShape::Circle {
                        diameter: copperweft_units::Nm::new(400000),
                    },
                    copperweft_geom::Point::from_nm(x, 0),
                )
            }),
        ));
        b.add_component(Component::new("TP1", fp, Default::default()));
        let first = b.add_component(Component::new("R1", fp, Default::default()));
        let second = b.add_component(Component::new("R2", fp, Default::default()));
        let mut app = App::with(b, None, String::new());
        let spec = || {
            serde_json::from_value(json!({"enclosure":{"min":[-5,-5,0],"max":[5,5,10]},"keepouts":[{"name":"plug","owner":"R1","bounds":{"min":[-5,-5,0],"max":[5,5,10]}}]})).unwrap()
        };
        let result = app.mechanical(spec()).unwrap();
        assert_eq!(result["assumed_copper_only"], json!(["TP1"]));
        assert_eq!(result["incomplete_models"].as_array().unwrap().len(), 2);
        assert_eq!(result["candidates"].as_array().unwrap().len(), 2);
        app.board.components.get_mut(second).unwrap().side = Side::Bottom;
        assert_eq!(
            app.mechanical(spec()).unwrap()["candidates"],
            json!([{"outside":"R2"}])
        );
        app.board.components.get_mut(second).unwrap().dnp = true;
        assert_eq!(app.mechanical(spec()).unwrap()["candidates"], json!([]));
        app.board.components.get_mut(first).unwrap().dnp = true;
        assert!(app.mechanical(spec()).is_err());
    }
}
