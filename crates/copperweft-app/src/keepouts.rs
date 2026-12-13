//! `board keepout`: areas where something must not be put, **written down by
//! whoever lays the board out with the tools**.
//!
//! A person draws a keepout in the window. This command is the tools' way: with
//! it an AI that knows "no tracks under the battery holder" or "nothing near the
//! mounting hole" says so, and does not have to hope the router agrees. (`board
//! antenna` makes the two keepouts under the antenna by itself.)
//!
//! Everything that fills the board already honours keepouts — the router
//! (tracks, vias), zone fill, auto-placement (components) and the DRC — so
//! the command only has to put them on the board.
//!
//! # Whose keepout it is
//!
//! A keepout made here carries a mark ([`MARK`]) and a name. Applying a
//! keepout with the name of one made here **replaces** it, so a file can be
//! applied again after a change; `remove` takes away only those. A keepout a
//! person drew, and the antenna's, are listed and never touched.

use copperweft_geom::{Aabb, Point};
use copperweft_model::{
    Author, Component, CopperLayer, Keepout, KeepoutRules, KeepoutScope, Pad, Provenance, Side,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::App;

/// The command a keepout made here is marked with ([`Provenance::tool`]).
pub(crate) const MARK: &str = "board keepout";

/// What `board keepout` reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KeepoutsSpec {
    pub(crate) keepouts: Vec<KeepoutSpec>,
}

/// One keepout: a rectangle (`x`, `y` its centre) or a polygon (`points`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KeepoutSpec {
    /// What it is called. The DRC names it in a violation, and it is what
    /// `remove` and a later `board keepout` find it by.
    pub(crate) name: String,
    /// **Written as every shape on the board is** (a zone, the outline): one
    /// reader, so that what is a rectangle or a polygon here is one there.
    #[serde(flatten)]
    pub(crate) shape: crate::board_tools::ShapeSpec,
    /// Copper layers, 1 the front. None written: every layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) layers: Vec<u8>,
    pub(crate) forbid: Vec<Forbid>,
    /// Why nothing may be here.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) why: String,
}

/// What a keepout keeps out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Forbid {
    /// Every kind of copper, and components: the others together.
    Copper,
    Track,
    Via,
    /// The fill of a zone (a plane is cut out here).
    Zone,
    Component,
}

fn forbidden(rules: KeepoutRules) -> Vec<&'static str> {
    if rules.no_copper {
        return vec!["copper"];
    }
    [
        (rules.no_track, "track"),
        (rules.no_via, "via"),
        (rules.no_zone, "zone"),
        (rules.no_component, "component"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect()
}

fn made_here(keepout: &Keepout) -> bool {
    keepout.provenance.is_made_with(MARK)
}

fn overlap(a: Aabb, b: Aabb) -> bool {
    a.min().x < b.max().x && b.min().x < a.max().x && a.min().y < b.max().y && b.min().y < a.max().y
}

/// Whether a box reaches into a keepout. The keepout's own shape is asked, not
/// only its extent: a triangle in a corner does not hold what is beside it.
fn reaches(keepout: &Keepout, area: Aabb) -> bool {
    if !overlap(keepout.aabb(), area) {
        return false;
    }
    let (min, max) = (area.min(), area.max());
    let inside =
        |point: Point| min.x <= point.x && point.x <= max.x && min.y <= point.y && point.y <= max.y;
    [
        min,
        max,
        Point::new(min.x, max.y),
        Point::new(max.x, min.y),
        area.center(),
    ]
    .into_iter()
    .any(|corner| keepout.contains(corner))
        || keepout.outline.points().iter().any(|point| inside(*point))
}

impl App {
    /// The pads that reach into a keepout, each with the component it is on
    /// and the copper layers it has copper on (every layer if it is drilled).
    fn pads_in<'a>(
        &'a self,
        keepout: &'a Keepout,
    ) -> impl Iterator<Item = (&'a Component, &'a Pad, Vec<CopperLayer>)> + 'a {
        let layers: Vec<CopperLayer> = self.board.stackup.copper_layers().collect();
        self.board.components.values().flat_map(move |component| {
            let layers = layers.clone();
            let placement = component.transform();
            self.board
                .footprint_of(component)
                .into_iter()
                .flat_map(|footprint| footprint.pads.iter())
                .filter(move |pad| reaches(keepout, pad.bounds_in_board(placement)))
                .map(move |pad| {
                    let on = if pad.kind.drill().is_some() {
                        layers.clone()
                    } else {
                        let front = (pad.side == Side::Top) == (component.side == Side::Top);
                        let face = if front { layers.first() } else { layers.last() };
                        face.copied().into_iter().collect()
                    };
                    (component, pad, on)
                })
        })
    }

    /// The components a keepout that forbids components already has in it:
    /// those with a pad in it on a layer it applies to.
    fn components_in(&self, keepout: &Keepout) -> Vec<String> {
        if !(keepout.rules.no_copper || keepout.rules.forbids_components()) {
            return Vec::new();
        }
        let mut found: Vec<String> = Vec::new();
        for (component, _, on) in self.pads_in(keepout) {
            if on.iter().any(|layer| keepout.applies_to_layer(*layer))
                && !found.contains(&component.reference)
            {
                found.push(component.reference.clone());
            }
        }
        found
    }

    /// The pads a keepout that forbids tracks has in it, as `U2.5`: **no track
    /// can reach them**, so their nets stay unrouted. Almost always a mistake
    /// in where the keepout was put.
    fn pads_cut_off(&self, keepout: &Keepout) -> Vec<String> {
        if !keepout.rules.forbids_tracks() {
            return Vec::new();
        }
        self.pads_in(keepout)
            .filter(|(_, _, on)| on.iter().all(|layer| keepout.applies_to_layer(*layer)))
            .map(|(component, pad, _)| format!("{}.{}", component.reference, pad.name))
            .collect()
    }

    fn keepout_json(&self, keepout: &Keepout) -> Value {
        let area = keepout.aabb();
        let layers = match &keepout.scope {
            KeepoutScope::AllLayers => json!("all"),
            KeepoutScope::Layers { layers } => {
                json!(layers.iter().map(|layer| layer.0 + 1).collect::<Vec<_>>())
            }
        };
        let why = keepout.provenance.rationale.as_deref().unwrap_or("");
        let made_by = if made_here(keepout) {
            MARK
        } else if keepout.provenance.author == Author::Human {
            "person"
        } else {
            "tool"
        };
        json!({
            "name": keepout.name,
            "min": [area.min().x.to_string(), area.min().y.to_string()],
            "max": [area.max().x.to_string(), area.max().y.to_string()],
            "layers": layers,
            "forbid": forbidden(keepout.rules),
            "made_by": made_by,
            "why": why,
            "components_inside": self.components_in(keepout),
            "pads_cut_off": self.pads_cut_off(keepout),
        })
    }

    /// Every keepout on the board, whoever made it.
    pub(crate) fn list_keepouts(&self) -> Value {
        json!({
            "keepouts": self
                .board
                .keepouts
                .values()
                .map(|keepout| self.keepout_json(keepout))
                .collect::<Vec<_>>(),
        })
    }

    /// Puts the keepouts of `spec` on the board. One with the name of a
    /// keepout made here before replaces it. **All or none**: if one of them
    /// is refused, the board is left as it was.
    pub(crate) fn set_keepouts(&mut self, spec: &KeepoutsSpec) -> Result<Value, Vec<String>> {
        let count = self.board.stackup.copper_count();
        let mut problems = Vec::new();
        let mut made = Vec::new();
        for (index, one) in spec.keepouts.iter().enumerate() {
            let name = one.name.trim();
            let mut refuse = |why: String| {
                let called = if name.is_empty() {
                    format!("keepout {}", index + 1)
                } else {
                    name.to_owned()
                };
                problems.push(format!("{called}: {why}"));
            };
            if name.is_empty() {
                refuse("it has no name".into());
                continue;
            }
            if spec.keepouts[..index]
                .iter()
                .any(|earlier| earlier.name.trim() == name)
            {
                refuse("the name is written twice".into());
                continue;
            }
            if self
                .board
                .keepouts
                .values()
                .any(|have| have.name.as_deref() == Some(name) && !made_here(have))
            {
                refuse(
                    "a keepout of that name is on the board and was not made by `board keepout` \
                     (a person drew it, or it is the antenna's); choose another name"
                        .into(),
                );
                continue;
            }
            let outline = match one.shape.contour(None) {
                Ok(outline) => outline,
                Err(why) => {
                    refuse(why);
                    continue;
                }
            };
            if one.forbid.is_empty() {
                refuse(
                    "`forbid` is empty (write what is kept out: copper, track, via, zone, component)"
                        .into(),
                );
                continue;
            }
            if one.layers.iter().any(|layer| !(1..=count).contains(layer)) {
                refuse(format!(
                    "layers are 1-{count} (1 is the front, {count} is the back)"
                ));
                continue;
            }
            let mut rules = KeepoutRules::default();
            for what in &one.forbid {
                match what {
                    Forbid::Copper => rules = KeepoutRules::COPPER_FREE,
                    Forbid::Track => rules.no_track = true,
                    Forbid::Via => rules.no_via = true,
                    Forbid::Zone => rules.no_zone = true,
                    Forbid::Component => rules.no_component = true,
                }
            }
            let mut layers: Vec<CopperLayer> = one
                .layers
                .iter()
                .map(|layer| CopperLayer(layer - 1))
                .collect();
            layers.sort_unstable();
            layers.dedup();
            let scope = if layers.is_empty() {
                KeepoutScope::AllLayers
            } else {
                KeepoutScope::Layers { layers }
            };
            let mut keepout = Keepout::new(outline, scope, rules).with_name(name);
            keepout.provenance = Provenance::generated(Author::Agent).made_with(MARK);
            if !one.why.trim().is_empty() {
                keepout.provenance.rationale = Some(one.why.trim().to_owned());
            }
            made.push(keepout);
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        if made.is_empty() {
            return Err(vec!["`keepouts` is empty".into()]);
        }
        let names: Vec<String> = made
            .iter()
            .filter_map(|keepout| keepout.name.clone())
            .collect();
        self.board.keepouts.retain(|_, have| {
            !(made_here(have) && have.name.as_ref().is_some_and(|name| names.contains(name)))
        });
        for keepout in made {
            self.board.keepouts.insert(keepout);
        }
        // A zone is cut out where a keepout forbids it
        let filled = self.refill_zones();
        let set: Vec<Value> = self
            .board
            .keepouts
            .values()
            .filter(|keepout| {
                made_here(keepout)
                    && keepout
                        .name
                        .as_ref()
                        .is_some_and(|name| names.contains(name))
            })
            .map(|keepout| self.keepout_json(keepout))
            .collect();
        Ok(json!({ "keepouts": set, "filled": filled }))
    }

    /// Takes away keepouts made by `board keepout`, by name. All or none.
    pub(crate) fn remove_keepouts(&mut self, names: &[&str]) -> Result<Value, Vec<String>> {
        if names.is_empty() {
            return Err(vec!["board keepout remove <name> [<name>…]".into()]);
        }
        let mut problems = Vec::new();
        for name in names {
            let mut found = self
                .board
                .keepouts
                .values()
                .filter(|have| have.name.as_deref() == Some(*name));
            match found.next() {
                None => problems.push(format!("{name}: there is no keepout of that name")),
                Some(have) if !made_here(have) => problems.push(format!(
                    "{name}: it was not made by `board keepout` (a person drew it, or it is \
                     the antenna's) and is left alone"
                )),
                Some(_) => {}
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        self.board.keepouts.retain(|_, have| {
            !(made_here(have)
                && have
                    .name
                    .as_deref()
                    .is_some_and(|name| names.contains(&name)))
        });
        let filled = self.refill_zones();
        Ok(json!({ "removed": names, "filled": filled }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{mmv, pt};
    use copperweft_geom::Contour;
    use copperweft_model::{Board, Component, Footprint, Pad, PadShape};

    fn board() -> App {
        let mut app = App::with(Board::new(), None, String::new());
        app.set_outline(mmv("40"), mmv("40")).expect("an outline");
        app
    }

    fn spec(text: &str) -> KeepoutsSpec {
        serde_json::from_str(text).expect("the spec")
    }

    fn names(app: &App) -> Vec<String> {
        app.board
            .keepouts
            .values()
            .filter_map(|keepout| keepout.name.clone())
            .collect()
    }

    /// ★ A rectangle and a polygon, on the layers and with the bans written,
    /// are on the board; the same file applied again replaces them.
    #[test]
    fn keepouts_are_put_on_the_board_and_applied_again_replace_themselves() {
        let mut app = board();
        let centre = app.board_box().expect("an outline").center();
        let file = format!(
            r#"{{"keepouts": [
                {{"name": "UNDER_BATTERY", "x": "{x}", "y": "{y}", "width": "20mm", "height": "16mm",
                  "layers": [4], "forbid": ["track", "via"], "why": "the holder's spring presses here"}},
                {{"name": "CORNER", "points": [["0mm","0mm"],["5mm","0mm"],["0mm","5mm"]],
                  "forbid": ["copper"]}}]}}"#,
            x = centre.x,
            y = centre.y
        );
        let reply = app.set_keepouts(&spec(&file)).expect("set");
        assert_eq!(names(&app), ["UNDER_BATTERY", "CORNER"]);
        let battery = app.board.keepouts.values().next().expect("the first");
        assert_eq!(battery.aabb().width(), mmv("20"));
        assert_eq!(battery.aabb().height(), mmv("16"));
        assert_eq!(battery.aabb().center(), centre);
        assert!(
            battery.applies_to_layer(CopperLayer(3)) && !battery.applies_to_layer(CopperLayer(0))
        );
        assert!(battery.rules.forbids_tracks() && battery.rules.forbids_vias());
        assert!(!battery.rules.forbids_zones() && !battery.rules.forbids_components());
        let corner = app.board.keepouts.values().nth(1).expect("the second");
        assert_eq!(corner.scope, KeepoutScope::AllLayers);
        assert_eq!(corner.rules, KeepoutRules::COPPER_FREE);
        assert_eq!(corner.outline.points().len(), 3);

        assert_eq!(reply["keepouts"][0]["layers"], json!([4]));
        assert_eq!(reply["keepouts"][0]["forbid"], json!(["track", "via"]));
        assert_eq!(reply["keepouts"][0]["made_by"], "board keepout");
        assert_eq!(
            reply["keepouts"][0]["why"],
            "the holder's spring presses here"
        );
        assert_eq!(reply["keepouts"][1]["layers"], "all");
        assert_eq!(reply["keepouts"][1]["forbid"], json!(["copper"]));

        // Again, with one of them changed: still two, and the new size
        let again = file.replace("20mm", "24mm");
        app.set_keepouts(&spec(&again)).expect("set again");
        assert_eq!(app.board.keepouts.len(), 2);
        let battery = app
            .board
            .keepouts
            .values()
            .find(|keepout| keepout.name.as_deref() == Some("UNDER_BATTERY"))
            .expect("still there");
        assert_eq!(battery.aabb().width(), mmv("24"));

        let listed = app.list_keepouts();
        assert_eq!(listed["keepouts"].as_array().expect("a list").len(), 2);

        app.remove_keepouts(&["CORNER"]).expect("removed");
        assert_eq!(names(&app), ["UNDER_BATTERY"]);
    }

    /// A keepout a person drew is listed, and neither replaced nor removed.
    #[test]
    fn a_persons_keepout_is_left_alone() {
        let mut app = board();
        let mut drawn = Keepout::new(
            Contour::from_aabb(Aabb::from_corners(pt("1", "1"), pt("4", "4"))),
            KeepoutScope::AllLayers,
            KeepoutRules::NO_ROUTING,
        )
        .with_name("MINE");
        drawn.provenance = Provenance::human();
        app.board.keepouts.insert(drawn.clone());

        let same_name = spec(
            r#"{"keepouts": [{"name": "MINE", "x": "10mm", "y": "10mm", "width": "2mm",
                "height": "2mm", "forbid": ["via"]}]}"#,
        );
        let why = app.set_keepouts(&same_name).expect_err("refused");
        assert!(why[0].contains("not made by `board keepout`"), "{why:?}");
        let why = app.remove_keepouts(&["MINE"]).expect_err("refused");
        assert!(why[0].contains("left alone"), "{why:?}");
        assert_eq!(app.board.keepouts.values().next(), Some(&drawn));
        assert_eq!(app.list_keepouts()["keepouts"][0]["made_by"], "person");
        assert!(app.remove_keepouts(&["NO_SUCH"]).is_err());
    }

    /// One mistake in the file, and nothing of it is put on the board.
    #[test]
    fn a_file_with_a_mistake_changes_nothing() {
        let mut app = board();
        for (mistake, needle) in [
            (
                r#"{"name": "A", "x": "1mm", "y": "1mm", "width": "2mm", "height": "2mm", "forbid": []}"#,
                "`forbid` is empty",
            ),
            (
                r#"{"name": "A", "x": "1mm", "y": "1mm", "width": "0mm", "height": "2mm", "forbid": ["via"]}"#,
                "greater than 0",
            ),
            (
                r#"{"name": "A", "x": "1mm", "y": "1mm", "forbid": ["via"]}"#,
                "either a rectangle",
            ),
            (
                r#"{"name": "A", "points": [["0mm","0mm"],["1mm","1mm"]], "forbid": ["via"]}"#,
                "either a rectangle",
            ),
            (
                r#"{"name": "A", "x": "1mm", "y": "1mm", "width": "2mm", "height": "2mm", "layers": [9], "forbid": ["via"]}"#,
                "layers are 1-4",
            ),
            (
                r#"{"name": " ", "x": "1mm", "y": "1mm", "width": "2mm", "height": "2mm", "forbid": ["via"]}"#,
                "no name",
            ),
            (
                r#"{"name": "GOOD", "x": "1mm", "y": "1mm", "width": "2mm", "height": "2mm", "forbid": ["via"]}"#,
                "written twice",
            ),
        ] {
            let file = format!(
                r#"{{"keepouts": [{{"name": "GOOD", "x": "5mm", "y": "5mm", "width": "2mm",
                    "height": "2mm", "forbid": ["track"]}}, {mistake}]}}"#
            );
            let why = app.set_keepouts(&spec(&file)).expect_err("refused");
            assert!(
                why.iter().any(|line| line.contains(needle)),
                "{needle}: {why:?}"
            );
            assert!(
                app.board.keepouts.is_empty(),
                "{needle}: something was kept"
            );
        }
        assert!(app.set_keepouts(&spec(r#"{"keepouts": []}"#)).is_err());
    }

    /// The reply names the components already standing where components are
    /// now forbidden — on the face the keepout applies to.
    #[test]
    fn the_components_already_inside_are_named() {
        let mut app = board();
        let centre = app.board_box().expect("an outline").center();
        let mut footprint = Footprint::new("P");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("1"),
                height: mmv("1"),
            },
            pt("0", "0"),
        ));
        let footprint = app.board.footprints.insert(footprint);
        app.board
            .components
            .insert(Component::new("R1", footprint, centre));
        app.board
            .components
            .insert(Component::new("BT1", footprint, centre).on_side(Side::Bottom));
        let far = Point::new(centre.x + mmv("15"), centre.y);
        app.board
            .components
            .insert(Component::new("R2", footprint, far));
        let file = |layers: &str, forbid: &str| {
            spec(&format!(
                r#"{{"keepouts": [{{"name": "K", "x": "{}", "y": "{}", "width": "6mm",
                    "height": "6mm"{layers}, "forbid": ["{forbid}"]}}]}}"#,
                centre.x, centre.y
            ))
        };
        let inside = |reply: &Value| reply["keepouts"][0]["components_inside"].clone();
        let reply = app.set_keepouts(&file("", "component")).expect("set");
        assert_eq!(inside(&reply), json!(["R1", "BT1"]));
        let reply = app
            .set_keepouts(&file(r#", "layers": [1]"#, "component"))
            .expect("set");
        assert_eq!(inside(&reply), json!(["R1"]));
        let reply = app
            .set_keepouts(&file(r#", "layers": [4]"#, "copper"))
            .expect("set");
        assert_eq!(inside(&reply), json!(["BT1"]));
        // A keepout for tracks says nothing about components
        let reply = app.set_keepouts(&file("", "track")).expect("set");
        assert_eq!(inside(&reply), json!([]));
        // …but it cuts off the pads in it, on the faces it applies to
        let cut = |reply: &Value| reply["keepouts"][0]["pads_cut_off"].clone();
        assert_eq!(cut(&reply), json!(["R1.1", "BT1.1"]));
        let reply = app
            .set_keepouts(&file(r#", "layers": [4]"#, "track"))
            .expect("set");
        assert_eq!(cut(&reply), json!(["BT1.1"]));
        let reply = app.set_keepouts(&file("", "zone")).expect("set");
        assert_eq!(cut(&reply), json!([]));
    }
}
