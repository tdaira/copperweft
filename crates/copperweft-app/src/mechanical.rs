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
            json!({"method":"AABB candidates in mm; verify actual clearances","enclosure_checked":spec.enclosure.is_some(),"keepouts_checked":spec.keepouts.len(),"assumed_copper_only":copper_only,"incomplete_models":incomplete,"candidates":hits,"bounds":parts,"board_thickness":thickness}),
        )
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
