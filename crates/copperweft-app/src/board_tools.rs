//! The commands for what a person does to a board in the window.
//!
//! An assistant works only through the commands, so each of these has one:
//!
//! - **zones of any shape**, several on a layer, listed and removed one by one
//!   (`board zone add`, `board zones`, `board zone remove`) — the plane command
//!   (`board zone <net> <layers>`) makes one rectangle per layer;
//! - **an outline of any shape** (`board outline <outline.json>`);
//! - **pairs of nets that may be joined** (`board tie`, `board untie`, `board ties`);
//! - **locking copper** so that re-routing keeps it (`board lock`, `board unlock`);
//! - **writing the fabrication files** (`fab <folder>`), by the same function as
//!   the window's button ([`App::write_fab_files`]).

use std::path::Path;

use copperweft_geom::{Aabb, Contour, Point};
use copperweft_model::{Author, CopperLayer, Id, Provenance, Zone};
use copperweft_units::{Nm, Unit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::App;

/// The command a zone made by `board zone add` is marked with
/// ([`Provenance::tool`]). The plane
/// command (`board zone <net> <layers>`) replaces planes, and leaves these.
pub(crate) const SHAPED: &str = "board zone add";

/// A rectangle (optionally with rounded corners) or a polygon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) struct ShapeSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) x: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) y: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) width: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) height: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) corner_radius: Option<Nm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) points: Vec<(Nm, Nm)>,
}

/// How many straight pieces a rounded corner is drawn with.
const CORNER_STEPS: u32 = 8;

fn crossing(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| (q - p).cross(r - p).signum();
    side(a, b, c) * side(a, b, d) < 0 && side(c, d, a) * side(c, d, b) < 0
}

impl ShapeSpec {
    /// The outline written. A rectangle without `x`, `y` is centred on `centre`.
    pub(crate) fn contour(&self, centre: Option<Point>) -> Result<Contour, String> {
        let usage = "write either a rectangle (`width`, `height`, and `x`, `y` of its centre) \
                     or a polygon (`points`, three corners or more)";
        if !self.points.is_empty() {
            if self.width.is_some() || self.height.is_some() || self.corner_radius.is_some() {
                return Err(usage.into());
            }
            let mut points: Vec<Point> = self
                .points
                .iter()
                .map(|(x, y)| Point::new(*x, *y))
                .collect();
            if points.first() == points.last() {
                points.pop();
            }
            if points.len() < 3 {
                return Err(usage.into());
            }
            let count = points.len();
            for i in 0..count {
                for j in i + 1..count {
                    let (a, b) = (points[i], points[(i + 1) % count]);
                    let (c, d) = (points[j], points[(j + 1) % count]);
                    if crossing(a, b, c, d) {
                        return Err(format!(
                            "the polygon crosses itself (side {} and side {})",
                            i + 1,
                            j + 1
                        ));
                    }
                }
            }
            let contour = Contour::from_points(points);
            if contour.signed_area_2x() == 0 {
                return Err("the polygon has no area".into());
            }
            return Ok(contour);
        }
        let (Some(width), Some(height)) = (self.width, self.height) else {
            return Err(usage.into());
        };
        if width <= Nm::ZERO || height <= Nm::ZERO {
            return Err("width and height must be greater than 0".into());
        }
        let centre = match (self.x, self.y, centre) {
            (Some(x), Some(y), _) => Point::new(x, y),
            (None, None, Some(centre)) => centre,
            _ => return Err(usage.into()),
        };
        // The width and height stay the numbers written, even when they do not halve evenly
        let low = Point::new(centre.x - width / 2, centre.y - height / 2);
        let high = Point::new(low.x + width, low.y + height);
        let radius = self.corner_radius.unwrap_or(Nm::ZERO);
        if radius < Nm::ZERO || radius * 2 > width.min(height) {
            return Err("corner_radius must be between 0 and half the shorter side".into());
        }
        if radius.is_zero() {
            return Ok(Contour::from_aabb(Aabb::from_corners(low, high)));
        }
        let r = radius.to_f64(Unit::Nm);
        // The centre of each corner's arc and the angle it starts at, counter-clockwise
        let corners = [
            (Point::new(high.x - radius, low.y + radius), 270.0_f64),
            (Point::new(high.x - radius, high.y - radius), 0.0),
            (Point::new(low.x + radius, high.y - radius), 90.0),
            (Point::new(low.x + radius, low.y + radius), 180.0),
        ];
        let mut points = Vec::new();
        for (middle, start) in corners {
            for step in 0..=CORNER_STEPS {
                let angle = (start + 90.0 * f64::from(step) / f64::from(CORNER_STEPS)).to_radians();
                #[allow(clippy::cast_possible_truncation)]
                let (dx, dy) = (
                    (r * angle.cos()).round() as i64,
                    (r * angle.sin()).round() as i64,
                );
                let point = Point::new(middle.x + Nm::new(dx), middle.y + Nm::new(dy));
                if points.last() != Some(&point) {
                    points.push(point);
                }
            }
        }
        Ok(Contour::from_points(points))
    }
}

/// What `board outline <outline.json>` reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OutlineSpec {
    #[serde(flatten)]
    pub(crate) shape: ShapeSpec,
}

/// What `board zone add <zone.json>` reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ZoneSpec {
    pub(crate) net: String,
    /// Copper layers, 1 the front.
    pub(crate) layers: Vec<u8>,
    #[serde(flatten)]
    pub(crate) shape: ShapeSpec,
    /// Where zones of different nets overlap, the larger number is filled and
    /// the other keeps its clearance from it. A plane is 0; without it, 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) priority: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) clearance: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_width: Option<Nm>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) why: String,
}

fn points_json(contour: &Contour) -> Vec<Value> {
    contour
        .points()
        .iter()
        .map(|point| json!([point.x.to_string(), point.y.to_string()]))
        .collect()
}

fn who(provenance: &Provenance) -> &'static str {
    match provenance.author {
        Author::AutoRoute => "auto",
        Author::Human => "human",
        _ => "named",
    }
}

/// The area of filled copper, in mm² to two places.
fn filled_mm2(zone: &Zone) -> f64 {
    let twice: i128 = zone
        .filled
        .iter()
        .flatten()
        .map(copperweft_geom::Polygon::area_2x)
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let mm2 = twice as f64 / 2.0 / 1e12;
    (mm2 * 100.0).round() / 100.0
}

/// The kinds of violation that stop the fabrication files. **The one list**, for
/// the window's button and for `fab`: shorts, intrusions into keepouts,
/// copper at or beyond the edge of the board, and copper below the fab's own
/// minimum width or clearance. Each is a board that comes back
/// from the fab not working, or is not what was drawn — a track outside the
/// outline is milled away. The explicit preview command retains these minimum checks.
pub(crate) const FAB_STOPPERS: [&str; 12] = [
    "clearance",
    "keepout",
    "edge_clearance",
    "fab_track_width",
    "fab_clearance",
    "hole_size",
    "hole_to_hole",
    "annular_width",
    "via_to_track",
    "via_in_pad",
    "via_to_mask",
    "fab_finish",
];

/// What a board without an outline is blocked by, in the list of [`fab_blockers`].
pub(crate) const NO_OUTLINE: &str = "outline";

/// A preview retains the physical safety checks. Production also checks
/// every DRC error, electrical connectivity, placement and schematic ERC.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FabMode {
    Production,
    Preview,
}

impl App {
    pub(crate) fn via_process_issues(&self) -> Vec<Value> {
        let stack = &self.board.stackup;
        self.board.vias.iter().filter_map(|(id,v)|{
            let issue=self.rules.fab.via_process_issue(stack,v)?;
            Some(json!({"via":format!("via#{id}"),"rule":issue,"layers":[u16::from(v.from.0)+1,u16::from(v.to.0)+1],"drill":v.drill}))
        }).collect()
    }
    fn fab_stopping(
        &self,
        report: &copperweft_drc::DrcReport,
        opens: usize,
        mode: FabMode,
    ) -> Vec<(&'static str, usize)> {
        let mut counts = std::collections::BTreeMap::new();
        for v in report.errors() {
            // Ratsnest and DRC may count the same opens differently. Report
            // one actionable count when both checks see missing connections.
            if v.constraint == "unconnected" && opens > 0 {
                continue;
            }
            if mode == FabMode::Production || FAB_STOPPERS.contains(&v.constraint) {
                *counts.entry(v.constraint).or_default() += 1usize;
            }
        }
        if mode == FabMode::Production {
            counts.insert("signal_group", self.signal_issues().len());
            for row in self.power_report() {
                match row["issue"].as_str() {
                    Some("missing_load") if self.rules.require_power_loads => {
                        *counts.entry("missing_power_load").or_default() += 1
                    }
                    Some("unknown_net" | "no_routing_width") => {
                        *counts.entry("invalid_power_load").or_default() += 1
                    }
                    _ => {}
                }
            }
            counts.insert(
                "bom",
                if self.rules.require_quotes {
                    self.bom_issues().len()
                } else {
                    0
                },
            );
            counts.insert("datasheet", self.pin_issues().len());
            counts.insert("unrouted", opens);
            for via in self.board.vias.values() {
                if let Some(issue) = self.rules.fab.via_process_issue(&self.board.stackup, via) {
                    *counts.entry(issue).or_default() += 1;
                }
            }
            let placement = self.placement_checks(true);
            for rule in [
                "unplaced",
                "outside_board",
                "overlapping",
                "in_antenna_strip",
            ] {
                counts.insert(rule, placement[rule].as_array().map_or(0, Vec::len));
            }
            let pins = self.board.netlist.nets().flat_map(|net| &net.pins);
            let mut missing = std::collections::BTreeSet::new();
            for pin in pins {
                let reference = &pin.pin.reference;
                if !self
                    .board
                    .component_by_reference(reference)
                    .and_then(|(_, c)| self.board.footprint_of(c))
                    .is_some_and(|fp| {
                        fp.pads
                            .iter()
                            .any(|p| p.name == pin.pin.pad && p.kind.is_connectable())
                    })
                {
                    *counts.entry("missing_pad").or_default() += 1;
                }
                if self.symbol_of(reference).is_none() {
                    missing.insert(reference);
                }
            }
            if !self.symbols.is_empty() || !self.schematic.is_empty() {
                let erc = copperweft_circuit::check(
                    &self.board.netlist,
                    |r| self.symbol_of(r),
                    &self.settings.erc,
                );
                counts.insert("erc", erc.errors().count());
                counts.insert("missing_symbol", missing.len());
            }
        }
        counts.into_iter().filter(|(_, count)| *count > 0).collect()
    }

    pub(crate) fn fab_blockers(
        &self,
        report: &copperweft_drc::DrcReport,
        opens: usize,
        mode: FabMode,
    ) -> Vec<Value> {
        self.fab_stopping(report, opens, mode)
            .into_iter()
            .chain(self.board.outline.is_empty().then_some((NO_OUTLINE, 1)))
            .map(|(rule, count)| json!({"rule":rule,"count":count}))
            .collect()
    }
}

/// Why the fabrication files were not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FabRefusal {
    /// The board is not ready. **Everything that stops it at once**, as
    /// [`App::fab_blockers`] lists it: a board with no outline and a short is told
    /// of both, not of one and then, after fixing it, of the other.
    Board {
        /// The board has no outline.
        no_outline: bool,
        /// Rule identifiers and counts for the requested export mode.
        violations: Vec<(&'static str, usize)>,
    },
    /// The place chosen is a file.
    NotAFolder(std::path::PathBuf),
    /// Writing failed.
    Write(String),
}

impl FabRefusal {
    /// The refusal as the commands say it (English, one problem per line).
    pub(crate) fn lines(&self) -> Vec<String> {
        match self {
            Self::Board {
                no_outline,
                violations,
            } => {
                let mut lines = Vec::new();
                if *no_outline {
                    lines.push("there is no outline. Set it with `board outline` first".into());
                }
                lines.extend(
                    violations
                        .iter()
                        .map(|(rule, count)| format!("{rule} violations: {count}")),
                );
                if !violations.is_empty() {
                    lines.push(
                        "fix them before writing the fabrication files (`board check` lists them)"
                            .into(),
                    );
                }
                lines
            }
            Self::NotAFolder(path) => vec![format!("{} is a file, not a folder", path.display())],
            Self::Write(why) => vec![why.clone()],
        }
    }
}

/// Why two nets were not made a pair that may be joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TieRefusal {
    /// There is no net of that name.
    NoNet(String),
    /// Both names are the same net.
    SameNet,
    /// The circle the tie is confined to has no size.
    NoRadius,
}

impl TieRefusal {
    /// The refusal as the commands say it.
    pub(crate) fn lines(&self) -> Vec<String> {
        vec![match self {
            Self::NoNet(name) => format!("there is no net {name}"),
            Self::SameNet => "a net cannot be tied to itself".into(),
            Self::NoRadius => "the radius must be greater than 0".into(),
        }]
    }
}

impl App {
    fn zone_json(&self, id: copperweft_model::ZoneId, zone: &Zone) -> Value {
        let area = zone.outline.aabb();
        let why = zone.provenance.rationale.as_deref().unwrap_or("");
        let shaped = zone.provenance.is_made_with(SHAPED);
        json!({
            "name": format!("zone#{id}"),
            "net": zone.net.and_then(|net| self.board.netlist.get(net)).map(|net| net.name.clone()),
            "layers": zone.layers.iter().map(|layer| layer.0 + 1).collect::<Vec<_>>(),
            "min": [area.min().x.to_string(), area.min().y.to_string()],
            "max": [area.max().x.to_string(), area.max().y.to_string()],
            "points": points_json(&zone.outline),
            "priority": zone.priority,
            "kind": if shaped { "shaped" } else { "plane" },
            "by": who(&zone.provenance),
            "locked": zone.provenance.locked,
            "why": why,
            "filled_mm2": filled_mm2(zone),
        })
    }

    /// Every zone on the board.
    pub(crate) fn list_zones(&self) -> Value {
        json!({
            "zones": self
                .board
                .zones
                .iter()
                .map(|(id, zone)| self.zone_json(*id, zone))
                .collect::<Vec<_>>(),
        })
    }

    /// Adds one zone of the shape written. Nothing else on its layers is removed.
    pub(crate) fn add_shaped_zone(&mut self, spec: &ZoneSpec) -> Result<Value, Vec<String>> {
        let net = self.net_named(&spec.net)?;
        let count = self.board.stackup.copper_count();
        if spec.layers.is_empty() || spec.layers.iter().any(|layer| !(1..=count).contains(layer)) {
            return Err(vec![format!(
                "layers are 1-{count} (1 is the front, {count} is the back)"
            )]);
        }
        let outline = spec.shape.contour(None).map_err(|why| vec![why])?;
        let (clearance, min_width) = (
            spec.clearance.unwrap_or(Nm::new(200_000)),
            spec.min_width.unwrap_or(Nm::new(150_000)),
        );
        if clearance < Nm::ZERO || min_width <= Nm::ZERO {
            return Err(vec![
                "clearance must be 0 or more and min_width greater than 0".into(),
            ]);
        }
        let mut layers: Vec<CopperLayer> = spec
            .layers
            .iter()
            .map(|layer| CopperLayer(layer - 1))
            .collect();
        layers.sort_unstable();
        layers.dedup();
        let mut zone = Zone::new(outline, layers, clearance, min_width)
            .with_net(net)
            .with_provenance(Provenance::generated(Author::Agent).made_with(SHAPED));
        if !spec.why.trim().is_empty() {
            zone.provenance.rationale = Some(spec.why.trim().to_owned());
        }
        zone.priority = spec.priority.unwrap_or(1);
        let id = self.board.zones.insert(zone);
        let filled = self.refill_zones();
        let made = self
            .board
            .zones
            .get(id)
            .map(|zone| self.zone_json(id, zone));
        Ok(json!({ "zone": made, "filled": filled }))
    }

    /// Removes zones by name (`zone#3`). **What a person drew is not removed.**
    pub(crate) fn remove_zones(&mut self, names: &[&str]) -> Result<Value, Vec<String>> {
        if names.is_empty() {
            return Err(vec![
                "board zone remove <zone#number> [<zone#number>…]".into(),
            ]);
        }
        let mut ids = Vec::new();
        let mut problems = Vec::new();
        for name in names {
            let Some(raw) = name
                .strip_prefix("zone#")
                .and_then(|n| n.parse::<u64>().ok())
            else {
                problems.push(format!("{name} is not in the form `zone#number`"));
                continue;
            };
            let id = Id::from_raw(raw);
            match self.board.zones.get(id) {
                None => problems.push(format!("there is no {name}")),
                Some(zone) if zone.provenance.author == Author::Human => {
                    problems.push(format!(
                        "{name} is a zone a person drew, so it is not removed"
                    ));
                }
                Some(zone) if zone.provenance.locked => {
                    problems.push(format!("{name} is locked; `board unlock` it first"));
                }
                Some(_) => ids.push(id),
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        for id in ids {
            self.board.zones.remove(id);
        }
        let filled = self.refill_zones();
        Ok(json!({ "removed": names, "filled": filled }))
    }

    /// Sets an outline of any shape. A rectangle without `x`, `y` stays centred
    /// where the outline was.
    pub(crate) fn set_outline_shape(&mut self, spec: &OutlineSpec) -> Result<Value, Vec<String>> {
        let centre = self
            .board_box()
            .map_or(Point::new(Nm::ZERO, Nm::ZERO), |area| area.center());
        let outline = spec.shape.contour(Some(centre)).map_err(|why| vec![why])?;
        let area = outline.aabb();
        let points = points_json(&outline);
        self.board.outline = vec![outline];
        self.refill_zones();
        // Said, not refused: the outline is often drawn before the parts are moved in.
        // **The same answer as the placement check gives** (a component is outside
        // when any of it is)
        let outside = self.placement_report()["outside_board"].clone();
        Ok(json!({
            "outline": {
                "min": [area.min().x.to_string(), area.min().y.to_string()],
                "max": [area.max().x.to_string(), area.max().y.to_string()],
                "points": points,
            },
            "components_outside": outside,
        }))
    }

    /// The pairs of nets that may be joined, and where.
    pub(crate) fn list_ties(&self) -> Value {
        json!({
            "ties": self
                .rules
                .net_ties
                .iter()
                .map(|tie| {
                    json!({
                        "nets": [tie.a, tie.b],
                        "at": tie.place.map(|place| [place.x.to_string(), place.y.to_string()]),
                        "radius": tie.place.map(|place| place.radius.to_string()),
                    })
                })
                .collect::<Vec<_>>(),
        })
    }

    /// Makes two nets a pair that may be joined: copper of one touching copper
    /// of the other is no longer a clearance violation — **within `place`**, a
    /// circle, if one is given, and anywhere if not. Tying a pair again
    /// replaces where.
    pub(crate) fn tie_nets(
        &mut self,
        a: &str,
        b: &str,
        place: Option<copperweft_rules::TiePlace>,
    ) -> Result<Value, TieRefusal> {
        for name in [a, b] {
            if self.net_named(name).is_err() {
                return Err(TieRefusal::NoNet(name.to_owned()));
            }
        }
        if a == b {
            return Err(TieRefusal::SameNet);
        }
        if place.is_some_and(|place| place.radius <= Nm::ZERO) {
            return Err(TieRefusal::NoRadius);
        }
        self.rules.net_ties.retain(|tie| !tie.joins(a, b));
        let mut tie = copperweft_rules::NetTie::new(a, b);
        tie.place = place;
        self.rules.net_ties.push(tie);
        self.refill_zones();
        Ok(self.list_ties())
    }

    /// Takes a pair back.
    pub(crate) fn untie_nets(&mut self, a: &str, b: &str) -> Result<Value, Vec<String>> {
        let before = self.rules.net_ties.len();
        self.rules.net_ties.retain(|tie| !tie.joins(a, b));
        if self.rules.net_ties.len() == before {
            return Err(vec![format!(
                "{a} and {b} are not a pair that may be joined"
            )]);
        }
        self.refill_zones();
        Ok(self.list_ties())
    }

    /// Locks or unlocks by name: `track#12`, `via#3`, `zone#2`, `net:GND` (all the
    /// copper of a net), or a reference designator. **Locked copper survives
    /// `board unroute` and a component being moved by `board place`.** All or none.
    pub(crate) fn set_locked(
        &mut self,
        names: &[&str],
        locked: bool,
    ) -> Result<Value, Vec<String>> {
        if names.is_empty() {
            return Err(vec![
                "board lock|unlock <track#number|via#number|zone#number|net:<name>|reference designator>…"
                    .into(),
            ]);
        }
        let mut tracks = Vec::new();
        let mut vias = Vec::new();
        let mut zones = Vec::new();
        let mut components = Vec::new();
        let mut problems = Vec::new();
        let number = |name: &str, prefix: &str| {
            name.strip_prefix(prefix)
                .and_then(|n| n.parse::<u64>().ok())
        };
        for name in names {
            if let Some(raw) = number(name, "track#") {
                let id = Id::from_raw(raw);
                if self.board.tracks.get(id).is_some() {
                    tracks.push(id);
                } else {
                    problems.push(format!("there is no {name}"));
                }
            } else if let Some(raw) = number(name, "via#") {
                let id = Id::from_raw(raw);
                if self.board.vias.get(id).is_some() {
                    vias.push(id);
                } else {
                    problems.push(format!("there is no {name}"));
                }
            } else if let Some(raw) = number(name, "zone#") {
                let id = Id::from_raw(raw);
                if self.board.zones.get(id).is_some() {
                    zones.push(id);
                } else {
                    problems.push(format!("there is no {name}"));
                }
            } else if let Some(net) = name.strip_prefix("net:") {
                match self.net_named(net) {
                    Ok(net) => {
                        tracks.extend(
                            self.board
                                .tracks
                                .iter()
                                .filter(|(_, t)| t.net == Some(net))
                                .map(|(id, _)| *id),
                        );
                        vias.extend(
                            self.board
                                .vias
                                .iter()
                                .filter(|(_, v)| v.net == Some(net))
                                .map(|(id, _)| *id),
                        );
                    }
                    Err(why) => problems.extend(why),
                }
            } else if let Some((id, _)) = self
                .board
                .components
                .iter()
                .find(|(_, component)| component.reference == *name)
            {
                components.push(*id);
            } else {
                problems.push(format!(
                    "{name} is not `track#number`, `via#number`, `zone#number`, `net:<name>` or a reference designator on the board"
                ));
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        for id in &tracks {
            if let Some(track) = self.board.tracks.get_mut(*id) {
                track.provenance.locked = locked;
            }
        }
        for id in &vias {
            if let Some(via) = self.board.vias.get_mut(*id) {
                via.provenance.locked = locked;
            }
        }
        for id in &zones {
            if let Some(zone) = self.board.zones.get_mut(*id) {
                zone.provenance.locked = locked;
            }
        }
        for id in &components {
            if let Some(component) = self.board.components.get_mut(*id) {
                component.provenance.locked = locked;
            }
        }
        Ok(json!({
            "locked": locked,
            "tracks": tracks.len(),
            "vias": vias.len(),
            "zones": zones.len(),
            "components": components.len(),
        }))
    }

    /// Check production readiness against the refilled copper.
    pub(crate) fn fab_refusal(&mut self) -> Option<FabRefusal> {
        self.refusal_for(FabMode::Production)
    }

    fn refusal_for(&mut self, mode: FabMode) -> Option<FabRefusal> {
        self.refill_zones();
        let (items, report) = self.drc_report();
        let violations = self.fab_stopping(&report, copperweft_drc::ratsnest(&items).len(), mode);
        let no_outline = self.board.outline.is_empty();
        (no_outline || !violations.is_empty()).then_some(FabRefusal::Board {
            no_outline,
            violations,
        })
    }

    /// Writes the fabrication files into `dir` and returns their names. **The one
    /// way out to the board house**, for the window's button and for `fab`: the
    /// board is checked ([`Self::fab_refusal`]), and a folder is made or an
    /// existing folder written into — never a file replaced.
    pub(crate) fn write_fab_files(
        &mut self,
        dir: &Path,
        mode: FabMode,
    ) -> Result<copperweft_fab::export::ExportReport, FabRefusal> {
        if let Some(refusal) = self.refusal_for(mode) {
            return Err(refusal);
        }
        if dir.exists() && !dir.is_dir() {
            return Err(FabRefusal::NotAFolder(dir.to_owned()));
        }
        copperweft_fab::export::write_package_report(
            &self.board,
            &copperweft_fab::export::ExportOptions {
                filled_capped_vias: self.rules.fab.filled_capped_vias,
                preview: mode == FabMode::Preview,
                ..Default::default()
            },
            dir,
        )
        .map_err(FabRefusal::Write)
    }

    /// Normal production export.
    pub(crate) fn write_fab(&mut self, dir: &Path) -> Result<Value, Vec<String>> {
        self.export_report(dir, FabMode::Production)
    }

    pub(crate) fn export_report(
        &mut self,
        dir: &Path,
        mode: FabMode,
    ) -> Result<Value, Vec<String>> {
        let files = self
            .write_fab_files(dir, mode)
            .map_err(|refusal| refusal.lines())?;
        let check = self.board_check();
        Ok(json!({
            "folder": dir.display().to_string(), "preview":mode==FabMode::Preview, "fab_blocked_by":check["fab_blocked_by"],
            "files": files.files, "cleanup_warning":files.cleanup_warning,
            "unrouted": check["unrouted"],
            "drc_errors": check["drc_errors"],
            "drc_warnings": check["drc_warnings"],
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{PlaceSpec, PlacementSpec};
    use crate::tests::{drc_errors, mmv, pt};
    use copperweft_model::{
        Board, Component, Footprint, Net, NetPin, Pad, PadShape, PinRef, Track,
    };

    /// A 20×20 board with three one-pad parts: A (N1) at (-5,0), B (N2) at (5,0),
    /// C (N1) at (5,5). GND has no pins.
    fn board() -> App {
        let mut app = App::with(Board::new(), None, String::new());
        app.board
            .outline
            .push(Contour::from_aabb(Aabb::from_corners(
                pt("-10", "-10"),
                pt("10", "10"),
            )));
        let mut footprint = Footprint::new("PAD");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mmv("0.8"),
                height: mmv("0.8"),
            },
            pt("0", "0"),
        ));
        let footprint = app.board.footprints.insert(footprint);
        for (name, at) in [
            ("A", pt("-5", "0")),
            ("B", pt("5", "0")),
            ("C", pt("5", "5")),
        ] {
            app.board
                .components
                .insert(Component::new(name, footprint, at));
        }
        let mut netlist = copperweft_model::Netlist::new();
        netlist.add(Net::new("N1").with_pins([
            NetPin::new(PinRef::new("A", "1")),
            NetPin::new(PinRef::new("C", "1")),
        ]));
        netlist.add(Net::new("N2").with_pins([NetPin::new(PinRef::new("B", "1"))]));
        netlist.add(Net::new("GND"));
        app.board.netlist = netlist;
        app
    }

    #[test]
    fn changing_layers_requires_new_fabrication_approval() {
        let mut app = board();
        app.set_layer_count(4).unwrap();
        app.rules.fab.approved_via_spans = vec![[3, 4]];
        app.rules.fab.partial_aspect_milli = Some(1000);
        app.set_layer_count(6).unwrap();
        assert!(app.rules.fab.approved_via_spans.is_empty());
        assert_eq!(app.rules.fab.partial_aspect_milli, None);
    }

    #[test]
    fn channel_route_connects_and_preserves_existing_copper() {
        let mut app = board();
        app.set_layer_count(2).map_err(|e| e.lines()).unwrap();
        assert!(app.route_channels().is_err());
        app.set_layer_count(4).map_err(|e| e.lines()).unwrap();
        let check = app.route_channels().unwrap();
        assert_eq!(check["unrouted"], 0);
        assert_eq!(check["drc_errors"], 0);
        let count = app.board.tracks.len();
        assert!(count > 0);
        assert!(app.route_channels().is_err());
        assert_eq!(count, app.board.tracks.len());
    }

    #[test]
    fn deleting_a_component_does_not_make_its_net_complete() {
        let mut app = board();
        app.board.components.retain(|_, c| c.reference != "C");
        assert!(
            app.board_check()["fab_blocked_by"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["rule"] == "missing_pad")
        );
    }

    #[test]
    fn open_drills_respect_pad_and_mask_even_on_their_own_net() {
        use copperweft_model::Via;
        // A ends at -4.6. With 0.15 radius, 0.05 expansion and 0.05
        // clearance, the first legal centre is -4.35.
        for (x, expected) in [
            ("-5", "via_in_pad"),
            ("-4.46", "via_in_pad"),
            ("-4.36", "via_to_mask"),
            ("-4.35", ""),
        ] {
            let mut app = board();
            let net = app.net_named("N1").unwrap();
            let via =
                Via::through(pt(x, "0"), mmv("0.6"), mmv("0.3"), &app.board.stackup).with_net(net);
            app.board.add_via(via);
            let blockers = app.board_check()["preview_blocked_by"].clone();
            if expected.is_empty() {
                assert_eq!(blockers, json!([]));
            } else {
                assert_eq!(blockers, json!([{"rule":expected,"count":1}]));
                assert!(app.fab_refusal().is_some());
            }
            app.rules.fab.filled_capped_vias = true;
            assert_eq!(app.board_check()["preview_blocked_by"], json!([]));
        }
    }

    #[test]
    fn buried_vias_miss_surface_pads_and_filling_never_waives_a_short() {
        use copperweft_model::Via;
        let mut app = board();
        let net = app.net_named("N2").unwrap();
        let mut via = Via::new(
            pt("-5", "0"),
            mmv("0.6"),
            mmv("0.3"),
            CopperLayer(1),
            CopperLayer(2),
        )
        .with_net(net);
        app.board.add_via(via.clone());
        assert_eq!(app.board_check()["preview_blocked_by"], json!([]));
        app.board.vias.retain(|_, _| false);
        via.from = CopperLayer(0);
        app.board.add_via(via);
        app.rules.fab.filled_capped_vias = true;
        assert!(
            !app.board_check()["preview_blocked_by"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    fn zone_spec(text: &str) -> ZoneSpec {
        serde_json::from_str(text).expect("the zone")
    }

    fn outline_spec(text: &str) -> OutlineSpec {
        serde_json::from_str(text).expect("the outline")
    }

    fn filled(zone: &Zone, at: Point) -> bool {
        zone.filled
            .iter()
            .flatten()
            .any(|polygon| polygon.contains_point(at) != copperweft_geom::Containment::Outside)
    }

    fn track(app: &App, net: &str, author: Author, points: Vec<Point>) -> Track {
        Track::new(points, mmv("0.2"), CopperLayer(0))
            .with_net(app.net_named(net).expect("the net"))
            .with_provenance(Provenance::generated(author))
    }

    fn clearance_errors(app: &App) -> usize {
        drc_errors(app)
            .iter()
            .filter(|violation| violation.constraint == "clearance")
            .count()
    }

    /// ★ A pour of its own shape sits inside a plane of another net: the plane
    /// stays clear of it, the plane command leaves it, and it is listed and removed by name.
    #[test]
    fn a_shaped_zone_lives_inside_a_plane() {
        let mut app = board();
        app.add_zone("GND", &[1]).expect("the plane");
        let reply = app
            .add_shaped_zone(&zone_spec(
                r#"{"net": "N2", "layers": [1], "x": "5mm", "y": "0mm", "width": "4mm",
                    "height": "4mm", "why": "a pour under B"}"#,
            ))
            .expect("the pour");
        assert_eq!(reply["zone"]["kind"], "shaped");
        assert_eq!(reply["zone"]["net"], "N2");
        assert_eq!(reply["zone"]["priority"], 1);
        assert_eq!(reply["zone"]["why"], "a pour under B");
        assert!(reply["zone"]["filled_mm2"].as_f64().expect("an area") > 10.0);
        let name = reply["zone"]["name"].as_str().expect("a name").to_owned();
        assert_eq!(app.board.zones.len(), 2);

        let find = |app: &App, shaped: bool| {
            app.board
                .zones
                .values()
                .find(|zone| zone.provenance.is_made_with(SHAPED) == shaped)
                .cloned()
                .expect("the zone")
        };
        let (plane, pour) = (find(&app, false), find(&app, true));
        assert!(filled(&pour, pt("5", "1.5")), "the pour is not filled");
        assert!(
            !filled(&plane, pt("5", "1.5")),
            "the plane fills the pour: a short"
        );
        // Just outside the pour: inside its clearance, so neither
        assert!(!filled(&plane, pt("5", "2.1")) && !filled(&pour, pt("5", "2.1")));
        assert!(
            filled(&plane, pt("-2", "-6")),
            "the plane is not filled elsewhere"
        );
        assert_eq!(clearance_errors(&app), 0);

        // **Rewording the reason does not change what the zone is**: the plane
        // again, and the pour is still there (what a zone is does not depend on
        // how its reason begins)
        for zone in app.board.zones.values_mut() {
            if zone.provenance.is_made_with(SHAPED) {
                zone.provenance.rationale = Some("keeps the regulator cool".into());
            }
        }
        app.add_zone("GND", &[1]).expect("the plane again");
        assert_eq!(app.board.zones.len(), 2);
        let listed = app.list_zones();
        let kinds: Vec<&str> = listed["zones"]
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|zone| zone["kind"].as_str())
            .collect();
        assert!(
            kinds.contains(&"plane") && kinds.contains(&"shaped"),
            "{kinds:?}"
        );

        app.remove_zones(&[&name]).expect("removed");
        assert_eq!(app.board.zones.len(), 1);
        assert!(
            filled(&find(&app, false), pt("5", "1.5")),
            "the plane does not close up"
        );

        // A locked plane is neither removed nor replaced
        let plane_name = app.list_zones()["zones"][0]["name"]
            .as_str()
            .expect("a name")
            .to_owned();
        app.set_locked(&[&plane_name], true).expect("locked");
        let why = app.remove_zones(&[&plane_name]).expect_err("refused");
        assert!(why[0].contains("is locked"), "{why:?}");
        let why = app.add_zone("N1", &[1]).expect_err("refused");
        assert!(why[0].contains("is locked"), "{why:?}");
        assert_eq!(app.board.zones.len(), 1);
        app.set_locked(&[&plane_name], false).expect("unlocked");

        // A person's zone, and names that are not zones
        let mut drawn = find(&app, false);
        drawn.provenance = Provenance::human();
        let drawn = app.board.zones.insert(drawn);
        let why = app
            .remove_zones(&[&format!("zone#{drawn}")])
            .expect_err("refused");
        assert!(why[0].contains("a person drew"), "{why:?}");
        assert!(app.remove_zones(&["zone#99999"]).is_err());
        assert!(app.remove_zones(&["track#1"]).is_err());
        assert_eq!(app.board.zones.len(), 2);
        // A bad layer, an unknown net, a shape with no area
        for bad in [
            r#"{"net": "N2", "layers": [9], "x": "0mm", "y": "0mm", "width": "1mm", "height": "1mm"}"#,
            r#"{"net": "NOPE", "layers": [1], "x": "0mm", "y": "0mm", "width": "1mm", "height": "1mm"}"#,
            r#"{"net": "N2", "layers": [1], "width": "1mm", "height": "1mm"}"#,
            r#"{"net": "N2", "layers": [1], "points": [["0mm","0mm"],["1mm","1mm"],["2mm","2mm"]]}"#,
        ] {
            assert!(app.add_shaped_zone(&zone_spec(bad)).is_err(), "{bad}");
        }
        assert_eq!(app.board.zones.len(), 2);
    }

    /// ★ In the window: the zone tool offers the net, and a zone of another net
    /// drawn inside a plane is an island in it, not a short.
    #[test]
    fn the_window_draws_a_zone_of_any_net_inside_a_plane() {
        use copperweft_view::{Modifiers, Tool};
        let mut app = board();
        app.workflow.page = crate::design::Page::Layout;
        app.add_zone("GND", &[1]).expect("the plane");
        app.editor.set_tool(Tool::Zone);
        let mut window = crate::tests::shot::Window::new(1600.0, 1000.0);
        window.settle(&mut app);
        let texts = window.texts();
        assert!(
            texts.iter().any(|text| text == "Zone's net"),
            "the zone tool does not offer a net: {texts:?}"
        );
        // What the chooser does when N2 is picked
        app.zone_net = Some(app.net_named("N2").expect("N2"));
        window.settle(&mut app);
        for at in [pt("3", "-2"), pt("7", "-2"), pt("7", "2"), pt("3", "2")] {
            app.editor.click(&mut app.board, at, Modifiers::default());
        }
        app.editor.finish(&mut app.board);
        app.refill_zones();
        assert_eq!(app.board.zones.len(), 2);
        let n2 = app.net_named("N2").ok();
        let pour = app
            .board
            .zones
            .values()
            .find(|zone| zone.net == n2)
            .cloned()
            .expect("the pour");
        let plane = app
            .board
            .zones
            .values()
            .find(|zone| zone.net != n2)
            .cloned()
            .expect("the plane");
        assert_eq!(pour.priority, 1);
        assert!(filled(&pour, pt("5", "1.5")), "the pour is not filled");
        assert!(
            !filled(&plane, pt("5", "1.5")),
            "the plane fills the pour: a short"
        );
        assert_eq!(clearance_errors(&app), 0);
        // …and it is the person's: the plane command leaves it
        app.add_zone("GND", &[1]).expect("the plane again");
        assert_eq!(app.board.zones.len(), 2);
    }

    /// An outline of any shape: an L, a rectangle with rounded corners; one that
    /// crosses itself is refused and the outline stays.
    #[test]
    fn the_outline_takes_any_shape() {
        let mut app = board();
        let reply = app
            .set_outline_shape(&outline_spec(
                r#"{"points": [["-10mm","-10mm"],["10mm","-10mm"],["10mm","0mm"],["0mm","0mm"],
                               ["0mm","10mm"],["-10mm","10mm"]]}"#,
            ))
            .expect("the L");
        assert_eq!(app.board.outline.len(), 1);
        assert_eq!(app.board.outline[0].points().len(), 6);
        // C stands at (5,5), in the corner that was cut away, and B's pad straddles
        // the edge of the notch. **The outline is asked, not its bounding box**, and
        // the placement check gives the same answer
        assert_eq!(reply["components_outside"], json!(["B", "C"]));
        assert_eq!(app.placement_report()["outside_board"], json!(["B", "C"]));
        // …and both are still to place: what is reported outside is offered to auto-placement
        let waiting: Vec<&str> = app
            .unplaced_parts()
            .iter()
            .filter_map(|id| app.board.components.get(*id))
            .map(|component| component.reference.as_str())
            .collect();
        assert_eq!(waiting, ["B", "C"]);
        // A plane is cut to the outline
        app.add_zone("GND", &[2]).expect("a plane");
        let plane = app.board.zones.values().next().expect("the plane").clone();
        assert!(filled(&plane, pt("-5", "5")) && !filled(&plane, pt("5", "5")));

        let before = app.board.outline.clone();
        let why = app
            .set_outline_shape(&outline_spec(
                r#"{"points": [["0mm","0mm"],["10mm","10mm"],["10mm","0mm"],["0mm","10mm"]]}"#,
            ))
            .expect_err("a bow tie");
        assert!(why[0].contains("crosses itself"), "{why:?}");
        assert!(
            app.set_outline_shape(&outline_spec(
                r#"{"width": "20mm", "height": "10mm", "corner_radius": "6mm"}"#
            ))
            .is_err()
        );
        assert_eq!(app.board.outline, before);

        app.set_outline_shape(&outline_spec(
            r#"{"width": "20mm", "height": "10mm", "corner_radius": "2mm"}"#,
        ))
        .expect("rounded");
        let outline = &app.board.outline[0];
        assert_eq!(outline.aabb().width(), mmv("20"));
        assert_eq!(outline.aabb().height(), mmv("10"));
        assert_eq!(outline.aabb().center(), pt("0", "0"));
        assert!(
            outline.points().len() > 16,
            "{} points",
            outline.points().len()
        );
        // The corner itself is cut away; the middle of an edge is not
        assert!(
            !outline
                .contains_point(pt("9.9", "4.9"))
                .is_inside_or_boundary()
        );
        assert!(outline.contains_point(pt("0", "5")).is_inside_or_boundary());
    }

    /// ★ Copper below what the fab can make stops the fabrication files, whatever
    /// the rules allow: a track narrower than the fab's minimum is said by
    /// `board check`, by `fab` and by the window, and nothing is written.
    #[test]
    fn copper_below_the_fabs_minimum_stops_the_files() {
        let mut app = board();
        assert_eq!(app.board_check()["preview_blocked_by"], json!([]));

        let mut thin = track(&app, "N1", Author::Agent, vec![pt("-5", "0"), pt("0", "0")]);
        thin.width = mmv("0.05");
        app.board.tracks.insert(thin);
        assert_eq!(
            app.board_check()["preview_blocked_by"],
            json!([{ "rule": "fab_track_width", "count": 1 }])
        );

        let dir = std::env::temp_dir().join(format!("cw-fab-minimum-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let why = app.write_fab(&dir).expect_err("refused");
        assert!(why[0].contains("fab_track_width violations"), "{why:?}");
        let told = crate::fab_refusal_told(&app.fab_refusal().expect("refused"));
        assert!(
            told.contains("Fab minimum track width violations"),
            "{told}"
        );
        assert!(!dir.exists(), "something was written");
    }

    /// ★ Two nets joined on purpose are a short until they are made a pair; the
    /// check says where, and the fabrication files are refused until then.
    #[test]
    fn a_tie_allows_a_join_and_the_files_wait_for_it() {
        let mut app = board();
        let joining = track(&app, "N1", Author::Agent, vec![pt("-5", "0"), pt("5", "0")]);
        app.board.tracks.insert(joining);
        assert!(
            clearance_errors(&app) > 0,
            "N1 across the pad of N2 is not a short"
        );

        let check = app.board_check();
        let first = &check["drc_error_list"][0];
        assert!(
            first["at"].as_array().is_some_and(|at| at.len() == 2),
            "{first}"
        );
        assert_eq!(first["layer"], 1);
        assert!(
            first["items"]
                .as_array()
                .is_some_and(|items| !items.is_empty()),
            "{first}"
        );
        assert!(
            check["drc_errors_by_rule"]["clearance"]
                .as_u64()
                .is_some_and(|n| n > 0)
        );
        assert_eq!(check["preview_blocked_by"][0]["rule"], "clearance");

        let dir = std::env::temp_dir().join(format!("cw-fab-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let why = app.write_fab(&dir).expect_err("refused");
        assert!(why[0].contains("clearance violations"), "{why:?}");
        assert!(!dir.exists(), "something was written");

        // ★ With no outline as well, **both are said**, as `board check` lists
        // both: not the short alone, and the outline only once it is fixed
        let outline = std::mem::take(&mut app.board.outline);
        let rules: Vec<Value> = app.board_check()["preview_blocked_by"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|blocker| blocker["rule"].clone())
            .collect();
        assert_eq!(rules, [json!("clearance"), json!("outline")]);
        let why = app.write_fab(&dir).expect_err("refused");
        assert!(why[0].contains("no outline"), "{why:?}");
        assert!(why[1].contains("clearance violations"), "{why:?}");
        let told = crate::fab_refusal_told(&app.fab_refusal().expect("refused"));
        assert!(told.contains("No board outline"), "{told}");
        assert!(told.contains("Clearance violations"), "{told}");
        assert!(!dir.exists(), "something was written");
        app.board.outline = outline;

        assert!(app.tie_nets("N1", "NOPE", None).is_err());
        assert!(app.tie_nets("N1", "N1", None).is_err());
        let ties = app.tie_nets("N2", "N1", None).expect("tied");
        assert_eq!(ties["ties"][0]["nets"], json!(["N2", "N1"]));
        assert_eq!(ties["ties"][0]["at"], Value::Null);
        app.tie_nets("N1", "N2", None)
            .expect("again, in the other order");
        assert_eq!(app.rules.net_ties.len(), 1);
        assert_eq!(
            clearance_errors(&app),
            0,
            "the pair is still called a short"
        );
        assert_eq!(app.board_check()["preview_blocked_by"], json!([]));

        // ★ Tied in one place: the join at B's pad (5,0) is allowed, and a
        // second touch elsewhere is a short again
        let circle = |x: &str, y: &str| copperweft_rules::TiePlace {
            x: mmv(x),
            y: mmv(y),
            radius: mmv("1"),
        };
        let ties = app
            .tie_nets("N1", "N2", Some(circle("5", "0")))
            .expect("tied there");
        assert_eq!(
            app.rules.net_ties.len(),
            1,
            "the place did not replace the pair"
        );
        assert_eq!(ties["ties"][0]["at"], json!(["5mm", "0mm"]));
        assert_eq!(ties["ties"][0]["radius"], "1mm");
        assert_eq!(
            clearance_errors(&app),
            0,
            "the join in its place is called a short"
        );
        let stray = track(
            &app,
            "N2",
            Author::Agent,
            vec![pt("-5", "-4"), pt("-5", "0")],
        );
        let stray = app.board.tracks.insert(stray);
        assert!(
            clearance_errors(&app) > 0,
            "a second touch far from the place passes"
        );
        app.tie_nets("N1", "N2", None).expect("anywhere");
        assert_eq!(
            clearance_errors(&app),
            0,
            "tied anywhere, and still a short"
        );
        app.tie_nets("N1", "N2", Some(circle("5", "0")))
            .expect("tied there");
        app.board.tracks.remove(stray);
        assert_eq!(clearance_errors(&app), 0);
        // The place somewhere else: the join itself is now outside it
        app.tie_nets("N1", "N2", Some(circle("-8", "8")))
            .expect("tied elsewhere");
        assert!(
            clearance_errors(&app) > 0,
            "a place that does not hold the join allows it"
        );
        app.tie_nets("N1", "N2", Some(circle("5", "0")))
            .expect("tied there");
        let none = copperweft_rules::TiePlace {
            radius: mmv("0"),
            ..circle("5", "0")
        };
        assert!(app.tie_nets("N1", "N2", Some(none)).is_err());

        let reply = app.export_report(&dir, FabMode::Preview).expect("written");
        let files = reply["files"].as_array().expect("files");
        assert!(files.len() > 5, "{files:?}");
        for file in files {
            assert!(dir.join(file.as_str().expect("a name")).is_file(), "{file}");
        }
        let _ = std::fs::remove_dir_all(&dir);

        app.untie_nets("N1", "N2").expect("untied");
        assert!(app.untie_nets("N1", "N2").is_err());
        assert!(clearance_errors(&app) > 0);
    }

    /// A locked track survives the routing being dropped; a position applied
    /// again without `locked` does not unlock the component.
    #[test]
    fn locks_hold() {
        let mut app = board();
        let keep = track(
            &app,
            "N1",
            Author::AutoRoute,
            vec![pt("-5", "0"), pt("-5", "3")],
        );
        let drop = track(
            &app,
            "N1",
            Author::AutoRoute,
            vec![pt("5", "5"), pt("5", "8")],
        );
        let keep = app.board.tracks.insert(keep);
        app.board.tracks.insert(drop);

        let why = app
            .set_locked(&[&format!("track#{keep}"), "track#99999", "NOBODY"], true)
            .expect_err("refused");
        assert_eq!(why.len(), 2, "{why:?}");
        assert!(!app.board.tracks.get(keep).expect("it").provenance.locked);

        let reply = app
            .set_locked(&[&format!("track#{keep}"), "A"], true)
            .expect("locked");
        assert_eq!(
            (reply["tracks"].clone(), reply["components"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(app.drop_machine_routing(), 1);
        assert!(
            app.board.tracks.get(keep).is_some(),
            "the locked track was dropped"
        );
        let copper = app.copper_of("N1").expect("copper");
        assert_eq!(copper["tracks"][0]["locked"], true);

        // The same place again, with no word about the lock
        let spot = |locked| PlacementSpec {
            parts: vec![PlaceSpec {
                reference: "A".into(),
                x: mmv("-5"),
                y: mmv("0"),
                rotation: 0,
                side: None,
                locked,
                why: String::new(),
            }],
        };
        let locked = |app: &App| {
            app.board
                .component_by_reference("A")
                .expect("A")
                .1
                .provenance
                .locked
        };
        app.place_parts(&spot(None)).expect("placed");
        assert!(locked(&app), "placing again unlocked it");
        app.place_parts(&spot(Some(false))).expect("placed");
        assert!(!locked(&app));

        app.set_locked(&["net:N1"], false).expect("unlocked");
        assert_eq!(app.drop_machine_routing(), 1);
        assert!(app.board.tracks.is_empty());
    }

    /// ★ A component moved by `board place` takes the copper that is kept with it.
    #[test]
    fn kept_copper_follows_a_moved_component() {
        let mut app = board();
        let named = track(
            &app,
            "N1",
            Author::Agent,
            vec![pt("-5", "0"), pt("-5", "3")],
        );
        let named = app.board.tracks.insert(named);
        let machine = track(
            &app,
            "N1",
            Author::AutoRoute,
            vec![pt("-5", "0"), pt("-8", "0")],
        );
        app.board.tracks.insert(machine);
        let reply = app
            .place_parts(&PlacementSpec {
                parts: vec![PlaceSpec {
                    reference: "A".into(),
                    x: mmv("-6"),
                    y: mmv("0"),
                    rotation: 0,
                    side: None,
                    locked: None,
                    why: String::new(),
                }],
            })
            .expect("placed");
        assert_eq!(reply["followed_copper"], 1, "{reply}");
        assert_eq!(reply["dropped_tracks"], 1, "{reply}");
        let track = app.board.tracks.get(named).expect("the named track");
        assert!(
            track.points.contains(&pt("-6", "0")),
            "the track does not reach the pad where it now is: {:?}",
            track.points
        );
        assert!(
            track.points.contains(&pt("-5", "3")),
            "the far end moved: {:?}",
            track.points
        );
    }
}
