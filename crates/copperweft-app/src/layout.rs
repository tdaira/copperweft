//! The operations that build the board (the layout). **Called from the tools (commands).**
//!
//! Right after the circuit is built, every component is in the netlist but none
//! has a position yet (they are piled at the origin). The operations here build
//! the board in the order outline → rules → placement → antenna → zones → routing.
//!
//! # Who decides what
//!
//! - **The AI writes the positions.** A datasheet's reference layout (decoupling
//!   capacitors next to the power pins, the matching network in a straight line
//!   from the ANT pin, …) is written in prose and figures, and auto-placement
//!   that only shortens track length cannot reproduce it. The AI reads the
//!   reference layout, turns it into coordinates and passes them in
//! - **The tool unjams.** It opens a way through in front of the pins of
//!   fine-pitch ICs ([`App::spread_parts`])
//! - **The router draws the tracks.** However, the antenna and the short tracks
//!   the AI names ([`App::connect_pins`]) are drawn as a person's copper, and the
//!   router is not allowed to touch them

use std::collections::{BTreeMap, BTreeSet};

use copperweft_geom::{Aabb, Contour, Point};
use copperweft_model::{
    Author, ComponentId, Keepout, KeepoutRules, KeepoutScope, NetId, NetRole, Provenance, Side,
    Track, Via, Zone,
};
use copperweft_units::{Angle, Nm};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::App;
use crate::antenna::{self, AntennaSpec};

/// Finished layer thicknesses from top to bottom for the current layer count.
#[derive(Clone, PartialEq, Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StackSpec {
    pub(crate) copper: Vec<Nm>,
    pub(crate) dielectrics: Vec<Nm>,
    pub(crate) finish: copperweft_model::SurfaceFinish,
    #[serde(default)]
    pub(crate) epsilon_r: Option<Vec<f64>>,
}

impl From<&copperweft_model::Stackup> for StackSpec {
    fn from(stack: &copperweft_model::Stackup) -> Self {
        Self {
            copper: stack.copper.iter().map(|l| l.thickness).collect(),
            dielectrics: stack.dielectrics.iter().map(|l| l.thickness).collect(),
            finish: stack.finish,
            epsilon_r: Some(stack.dielectrics.iter().map(|d| d.epsilon_r).collect()),
        }
    }
}

/// A via per escape and additional routed polylines. Pad coordinates
/// and nets are resolved from the placed board, including bottom-side flips.
#[derive(Debug, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Fanout {
    escapes: Vec<Escape>,
    tracks: Vec<Polyline>,
    pairs: Vec<crate::signal::Pair>,
    vias: Vec<Drill>,
    tune: BTreeMap<String, Nm>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Drill {
    net: String,
    at: [Nm; 2],
    span: [u8; 2],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Escape {
    to_layer: Option<u8>,
    pin: String,
    via: [Nm; 2],
    #[serde(default)]
    bends: Vec<[Nm; 2]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Polyline {
    target_length: Option<Nm>,
    width: Option<Nm>,
    net: String,
    layer: u8,
    points: Vec<[Nm; 2]>,
}

impl Fanout {
    pub(crate) fn with_pair(pair: crate::signal::Pair) -> Self {
        Self {
            pairs: vec![pair],
            ..Self::default()
        }
    }
    pub(crate) fn single(pin: String, via: [Nm; 2]) -> Self {
        Self {
            escapes: vec![Escape {
                pin,
                via,
                bends: Vec::new(),
                to_layer: None,
            }],
            ..Self::default()
        }
    }
}

/// The command the copper and keepouts the antenna drew are marked with ([`Provenance::tool`]). When redrawing, the previous ones are removed by it.
pub(crate) const ANTENNA_MARK: &str = "antenna";
/// The names of the antenna strip's keepouts (inner layers and back; front).
const STRIP_INNER: &str = "ANTENNA";
const STRIP_TOP: &str = "ANTENNA_TOP";

/// Why the number of copper layers was not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LayerRefusal {
    /// Not a number of layers a board can have.
    OutOfRange,
    /// Copper or a layer-scoped keepout sits on these layers, which would
    /// disappear.
    InTheWay(Vec<copperweft_model::CopperLayer>),
    /// The change could not be applied.
    Edit(String),
}

impl LayerRefusal {
    /// The refusal as the commands say it.
    pub(crate) fn lines(&self) -> Vec<String> {
        vec![match self {
            Self::OutOfRange => format!(
                "the number of layers must be 1-{}",
                copperweft_model::Stackup::MAX_LAYERS
            ),
            Self::InTheWay(layers) => {
                let names: Vec<String> = layers
                    .iter()
                    .map(|layer| (u16::from(layer.0) + 1).to_string())
                    .collect();
                format!(
                    "layer {} still holds copper or a keepout and would disappear; move or delete it first",
                    names.join(", ")
                )
            }
            Self::Edit(why) => why.clone(),
        }]
    }
}

/// Design rules. Values that are not written are left unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RulesSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) signal_groups: Option<Vec<copperweft_rules::SignalGroup>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) place_to_fab: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ai_use_fab: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) require_power_loads: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) stock_quotes: Option<Vec<copperweft_rules::StockQuote>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) require_quotes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pin_tables: Option<Vec<copperweft_rules::PinTable>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) volumes: Option<Vec<copperweft_rules::Volume>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lcsc: Option<Vec<copperweft_rules::LcscPart>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) loads: Option<BTreeMap<String, copperweft_rules::Load>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) clearance: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) track_width: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) via_diameter: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) via_drill: Option<Nm>,
    /// Tightens each role's clearance and track width down to the default values,
    /// so that tracks can escape from fine pitch (a 0.4mm QFN and the like)
    /// ([`fine_pitch_policy`]).
    ///
    /// Not written: left as it is. `false`: the per-role rules go back to the
    /// defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fine_pitch: Option<bool>,
    /// One role's own clearance and track width, written the way the saved
    /// rules hold a role (`roles.profiles`). Applied after `fine_pitch`, which
    /// starts every role over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) roles: Vec<RoleSpec>,
    /// What the board house can make. Copper below it stops the fabrication
    /// files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fab: Option<FabSpec>,
}

/// The dimensions of one role. Values that are not written are left unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoleSpec {
    pub(crate) role: NetRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) clearance: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) track_width: Option<Nm>,
}

/// The fabrication limits. Values that are not written are left unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct FabSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_track_width: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_clearance: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_drill: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_annular_ring: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_edge_clearance: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_hole_to_hole: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_via_to_track: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) enig_up_to: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) min_via_to_mask: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) filled_capped_vias: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) auto_via_spans: Option<Vec<[u8; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) microvia_drill: Option<Nm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) approved_via_spans: Option<Vec<[u8; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) microvia_aspect_milli: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) partial_aspect_milli: Option<u32>,
}

/// Whether re-routing may throw this copper away: the machine drew it and
/// nobody locked it (`board lock` keeps a good track through `board unroute`).
pub(crate) fn droppable(provenance: &Provenance) -> bool {
    provenance.author == Author::AutoRoute && !provenance.locked
}

/// Where the components go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlacementSpec {
    pub(crate) parts: Vec<PlaceSpec>,
}

/// Where one component goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlaceSpec {
    #[serde(rename = "ref")]
    pub(crate) reference: String,
    pub(crate) x: Nm,
    pub(crate) y: Nm,
    /// Degrees. Counter-clockwise.
    #[serde(default)]
    pub(crate) rotation: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) side: Option<Side>,
    /// Not to be moved (not even when unjamming). Components whose position has meaning — RF, connectors, crystals.
    /// **Not written: the lock stays as it is** (a position re-applied without
    /// it must not silently unlock a crystal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) locked: Option<bool>,
    /// Why here (which part of the reference layout it is based on).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) why: String,
}

/// Per-role rules for a fine-pitch board.
///
/// The defaults are 0.25mm for measurement lines and 0.4mm for power tracks, but
/// a 0.4mm-pitch QFN has only 0.2mm between its pins. **With a clearance wider
/// than the gap between pads, not a single track can leave the pins.** Only RF
/// and switch nodes keep a little more, and the track width does not vary by role
/// (the router draws nets of the same width and spacing by negotiation on one
/// grid. If the widths differ, the earlier group becomes a wall for the later one).
pub(crate) fn fine_pitch_policy(clearance: Nm) -> copperweft_rules::RolePolicy {
    let mut policy = copperweft_rules::RolePolicy::default();
    for profile in &mut policy.profiles {
        let cap = match profile.role {
            NetRole::Rf => clearance.max(Nm::new(150_000)),
            NetRole::PowerSwitchNode => clearance.max(Nm::new(200_000)),
            _ => clearance,
        };
        profile.clearance = profile.clearance.map(|value| value.min(cap));
        profile.track_width = None;
    }
    // The clearances between pairs of roles (0.4mm from RF and so on) are kept as
    // recommendations. As errors, everything around a fine-pitch IC would turn
    // red and the real violations would be buried.
    for separation in &mut policy.separations {
        separation.severity = copperweft_rules::Severity::Warning;
    }
    policy
}

fn pin_of(text: &str) -> Option<(&str, &str)> {
    text.rsplit_once('.')
        .filter(|(reference, pad)| !reference.is_empty() && !pad.is_empty())
}

/// The gap between two rectangles (negative if they overlap).
fn box_gap(a: Aabb, b: Aabb) -> Nm {
    let dx = (a.min().x - b.max().x).max(b.min().x - a.max().x);
    let dy = (a.min().y - b.max().y).max(b.min().y - a.max().y);
    dx.max(dy)
}

/// What a component takes up **on each face of the board**, from its pads.
///
/// Two components are in each other's way only where they stand on the same
/// face. A battery holder on the back lies under the circuit on the front, and
/// a check that looked at the outline alone would push the two apart until
/// the holder sat at the edge of the board.
///
/// - On the face it is mounted on, a component takes the whole rectangle
///   around its pads: its body is there.
/// - On the other face it takes only the pads that have copper there — the
///   pins of a through-hole part, or pads drawn on the far side (an edge
///   connector) — each by itself: between two pins there is free board.
struct Faces {
    /// The rectangle around every pad, whichever face it is on.
    extent: Aabb,
    /// Top, bottom.
    on: [Vec<Aabb>; 2],
}

impl Faces {
    fn of(
        component: &copperweft_model::Component,
        footprint: &copperweft_model::Footprint,
    ) -> Self {
        let face = |side: Side| usize::from(side == Side::Bottom);
        let placement = component.transform();
        let own = face(component.side);
        let mut extent = Aabb::EMPTY;
        let mut on: [Vec<Aabb>; 2] = [Vec::new(), Vec::new()];
        for pad in &footprint.pads {
            let bounds = pad.bounds_in_board(placement);
            extent = extent.union(bounds);
            // A pad is drawn for a footprint on the top: on the bottom it is turned over with it
            let flipped = (face(pad.side) + own) % 2;
            if pad.kind.drill().is_some() || flipped != own {
                on[1 - own].push(bounds);
            }
        }
        if !footprint.pads.is_empty() {
            on[own].push(extent);
        }
        Self { extent, on }
    }

    /// The two rectangles, one of each component, that are closest on a face
    /// both stand on. `None` when they share no face.
    fn nearest(&self, other: &Self) -> Option<(Aabb, Aabb)> {
        let mut best: Option<(Nm, Aabb, Aabb)> = None;
        for face in 0..2 {
            for mine in &self.on[face] {
                for theirs in &other.on[face] {
                    let gap = box_gap(*mine, *theirs);
                    if best.is_none_or(|(least, _, _)| gap < least) {
                        best = Some((gap, *mine, *theirs));
                    }
                }
            }
        }
        best.map(|(_, mine, theirs)| (mine, theirs))
    }
}

impl App {
    /// The rectangle enclosing the board outline. `None` if there is no outline.
    pub(crate) fn board_box(&self) -> Option<Aabb> {
        let mut all = self.board.outline.iter().map(Contour::aabb);
        let first = all.next()?;
        Some(all.fold(first, Aabb::union))
    }

    /// The area that may be filled with zones: the outline minus the antenna strip.
    fn ground_box(&self) -> Option<Aabb> {
        let board = self.board_box()?;
        let Some(strip) = self
            .board
            .keepouts
            .values()
            .find(|keepout| keepout.name.as_deref() == Some(STRIP_INNER))
            .map(Keepout::aabb)
        else {
            return Some(board);
        };
        // The strip is attached to one edge of the outline. Take the remaining rectangle
        let (min, max) = (board.min(), board.max());
        Some(if strip.max().x < max.x && strip.min().x <= min.x {
            Aabb::from_corners(Point::new(strip.max().x, min.y), max)
        } else if strip.min().x > min.x && strip.max().x >= max.x {
            Aabb::from_corners(min, Point::new(strip.min().x, max.y))
        } else if strip.max().y < max.y && strip.min().y <= min.y {
            Aabb::from_corners(Point::new(min.x, strip.max().y), max)
        } else {
            Aabb::from_corners(min, Point::new(max.x, strip.min().y))
        })
    }

    pub(crate) fn net_named(&self, name: &str) -> Result<NetId, Vec<String>> {
        self.board
            .netlist
            .iter()
            .find(|(_, net)| net.name == name)
            .map(|(id, _)| id)
            .ok_or_else(|| vec![format!("there is no net {name}")])
    }

    /// The centre of the pad of a pin (`U1.3`), and its net.
    pub(crate) fn pad_of(
        &self,
        text: &str,
    ) -> Result<(Point, Option<NetId>, Option<copperweft_model::CopperLayer>), Vec<String>> {
        let Some((reference, pad)) = pin_of(text) else {
            return Err(vec![format!(
                "pin {text} is not in the form `reference designator.pin number`"
            )]);
        };
        let Some((_, component)) = self.board.component_by_reference(reference) else {
            return Err(vec![format!("there is no component {reference}")]);
        };
        let held = self
            .board
            .footprint_of(component)
            .and_then(|footprint| footprint.pad(pad))
            .ok_or_else(|| vec![format!("{reference} has no pad {pad}")])?;
        let net = self
            .board
            .netlist
            .iter()
            .find(|(_, net)| {
                net.pins
                    .iter()
                    .any(|pin| pin.pin.reference == reference && pin.pin.pad == pad)
            })
            .map(|(id, _)| id);
        let surface = matches!(held.kind, copperweft_model::PadKind::Smd)
            .then(|| self.board.stackup.copper_for_side(component.side));
        Ok((held.copper_center(component.transform()), net, surface))
    }

    /// Makes the outline a rectangle of this size. **It stays centred where the
    /// outline was**; with no outline yet it is centred on what is placed, and
    /// on an empty board its lower left goes at the origin
    /// ([`copperweft_view::Editor::set_rect_outline`]).
    pub(crate) fn set_outline(&mut self, width: Nm, height: Nm) -> Result<Value, Vec<String>> {
        if width <= Nm::ZERO || height <= Nm::ZERO {
            return Err(vec![
                "the outline's width and height must be greater than 0".into(),
            ]);
        }
        self.editor.set_rect_outline(&mut self.board, width, height);
        self.refill_zones();
        let outline = self.board_box().unwrap_or(Aabb::EMPTY);
        Ok(json!({
            "outline": {
                "min": [outline.min().x.to_string(), outline.min().y.to_string()],
                "max": [outline.max().x.to_string(), outline.max().y.to_string()],
            }
        }))
    }

    pub(crate) fn set_stack_spec(&mut self, spec: StackSpec) -> Result<Value, Vec<String>> {
        let stack = Self::stack_from(self.board.stackup.clone(), spec)?;
        self.apply_stack(stack).map_err(|why| why.lines())
    }
    pub(crate) fn stack_from(
        mut stack: copperweft_model::Stackup,
        spec: StackSpec,
    ) -> Result<copperweft_model::Stackup, Vec<String>> {
        if spec.copper.len() != stack.copper.len()
            || spec.dielectrics.len() != stack.dielectrics.len()
        {
            return Err(vec![format!(
                "expected {} copper and {} dielectric thicknesses",
                stack.copper.len(),
                stack.dielectrics.len()
            )]);
        }
        for (layer, t) in stack.copper.iter_mut().zip(spec.copper) {
            layer.thickness = t;
        }
        for (layer, t) in stack.dielectrics.iter_mut().zip(spec.dielectrics) {
            layer.thickness = t;
        }
        if let Some(values) = spec.epsilon_r {
            if values.len() != stack.dielectrics.len()
                || values.iter().any(|v| !v.is_finite() || *v < 1.)
            {
                return Err(vec![
                    "expected one relative permittivity ≥ 1 per dielectric".into(),
                ]);
            }
            for (d, value) in stack.dielectrics.iter_mut().zip(values) {
                d.epsilon_r = value;
            }
        }
        stack.finish = spec.finish;
        Ok(stack)
    }

    /// Changes the number of copper layers, as one step that can be undone.
    ///
    /// **The top and the bottom stay where they are**: inner layers are added or
    /// removed between them, and what sits on the bottom moves with it. The
    /// finish and surviving copper thicknesses follow the layer mapping.
    /// Preserve custom dielectric stacks from each face towards the centre.
    /// Refused while copper or a layer-scoped keepout sits on a layer that would
    /// disappear — nothing is thrown away to make the change possible.
    pub(crate) fn set_layer_count(&mut self, layers: u8) -> Result<Value, LayerRefusal> {
        let most = copperweft_model::Stackup::MAX_LAYERS;
        if layers == 0 || layers > most {
            return Err(LayerRefusal::OutOfRange);
        }
        if layers == self.board.stackup.copper_count() {
            return Ok(json!({ "layers": layers, "changed": false }));
        }
        let next = Self::resized_stack(&self.board.stackup, layers);
        let mut reply = self.apply_stack(next)?;
        reply["stackup_review"] = json!(
            "Check board layers before impedance or load calculations. New layers use standard values."
        );
        Ok(reply)
    }

    pub(crate) fn resized_stack(
        old: &copperweft_model::Stackup,
        layers: u8,
    ) -> copperweft_model::Stackup {
        let mut next = copperweft_model::Stackup::standard(layers);
        next.finish = old.finish;
        for layer in old.copper_layers() {
            if let Some(dest) = old.layer_in(layer, &next) {
                next.copper[usize::from(dest.0)].thickness =
                    old.copper[usize::from(layer.0)].thickness;
            }
        }
        let custom =
            old.dielectrics != copperweft_model::Stackup::standard(old.copper_count()).dielectrics;
        if custom {
            // Add or remove gaps at the centre. An odd shared gap stays with the top.
            let n = old.dielectrics.len().min(next.dielectrics.len());
            let (top, bottom) = (n.div_ceil(2), n / 2);
            let last = next.dielectrics.len() - bottom;
            next.dielectrics[..top].clone_from_slice(&old.dielectrics[..top]);
            next.dielectrics[last..]
                .clone_from_slice(&old.dielectrics[old.dielectrics.len() - bottom..]);
        }
        next
    }
    pub(crate) fn apply_stack(
        &mut self,
        stackup: copperweft_model::Stackup,
    ) -> Result<Value, LayerRefusal> {
        let sum = stackup
            .copper
            .iter()
            .map(|l| l.thickness)
            .chain(stackup.dielectrics.iter().map(|l| l.thickness))
            .try_fold(0i64, |acc, t| {
                if t <= Nm::ZERO {
                    None
                } else {
                    acc.checked_add(t.as_nm())
                }
            });
        if sum.is_none() {
            return Err(LayerRefusal::Edit(
                "layer thicknesses must be positive and their sum representable".into(),
            ));
        }
        let layers = stackup.copper_count();
        if self.board.stackup == stackup {
            return Ok(json!({ "layers": layers, "changed": false }));
        }
        let before = self.board.stackup.clone();
        let blocked = copperweft_edit::layers_in_the_way(&self.board, &stackup);
        if !blocked.is_empty() {
            return Err(LayerRefusal::InTheWay(blocked));
        }
        let mut set = copperweft_edit::ChangeSet::new(
            copperweft_i18n::tr!("Change the number of layers"),
            Author::Human,
        );
        set.push(copperweft_edit::Change::SetStackup {
            stackup: Box::new(stackup),
            fills: BTreeMap::new(),
        });
        self.editor
            .apply_changes(&mut self.board, &set)
            .map_err(|why| LayerRefusal::Edit(why.to_string()))?;
        self.proposal = None;
        self.reset_stack_approval();
        self.fit_layers(Some(&before));
        self.refill_zones();
        Ok(json!({
            "layers": layers,
            "changed": true,
            "before": before.copper_count(),
            "thickness": self.board.stackup.total_thickness().to_string(),
        }))
    }

    /// Rewrites the design rules.
    pub(crate) fn set_rules(&mut self, spec: &RulesSpec) -> Result<Value, Vec<String>> {
        // Validate the entire update before changing any rule.
        if let Some(groups) = &spec.signal_groups {
            for group in groups {
                self.check_signal_group(group)?;
            }
        }
        if let Some(v) = &spec.volumes {
            self.volume_spec(v)?;
        }
        if let Some(parts) = &spec.lcsc {
            crate::lcsc::validate(parts)?;
        }
        if let Some(loads) = &spec.loads {
            for name in loads.keys() {
                self.net_named(name)?;
            }
        }
        if let Some(fab) = &spec.fab {
            if fab.microvia_drill.is_some_and(|d| d < Nm::ZERO) {
                return Err(vec![
                    "microvia_drill must be nonnegative (zero disables it)".into(),
                ]);
            }
            if fab.min_via_to_mask.is_some_and(|gap| gap < Nm::ZERO) {
                return Err(vec!["min_via_to_mask must be nonnegative".into()]);
            }
            if fab
                .auto_via_spans
                .iter()
                .chain(&fab.approved_via_spans)
                .flatten()
                .any(|&[a, b]| a == 0 || a >= b || b > self.board.stackup.copper_count())
            {
                return Err(vec!["invalid automatic or approved via spans".into()]);
            }
        }
        if let Some(value) = spec.clearance {
            // (The fine-pitch caps per role are recomputed from it, if in force)
            self.rules.set_clearance(value);
        }
        if let Some(value) = spec.track_width {
            self.rules.track_width = value;
        }
        if let Some(value) = spec.via_diameter {
            self.rules.via_diameter = value;
        }
        if let Some(value) = spec.via_drill {
            self.rules.via_drill = value;
        }
        if let Some(on) = spec.fine_pitch {
            self.rules.set_fine_pitch(on);
        }
        for role in &spec.roles {
            // (A role the policy holds no profile for has no class to carry a
            // dimension: every role has one unless the file was edited by hand)
            let Some(profile) = self
                .rules
                .roles
                .profiles
                .iter_mut()
                .find(|profile| profile.role == role.role)
            else {
                continue;
            };
            if let Some(value) = role.clearance {
                profile.clearance = Some(value);
            }
            if let Some(value) = role.track_width {
                profile.track_width = Some(value);
            }
        }
        if let Some(value) = &spec.signal_groups {
            self.rules.signal_groups.clone_from(value);
        }
        if let Some(value) = &spec.place_to_fab {
            self.rules.place_to_fab.clone_from(value);
        }
        if let Some(value) = &spec.ai_use_fab {
            self.rules.ai_use_fab.clone_from(value);
        }
        if let Some(value) = &spec.require_power_loads {
            self.rules.require_power_loads.clone_from(value);
        }
        if let Some(value) = &spec.stock_quotes {
            self.rules.stock_quotes.clone_from(value);
        }
        if let Some(value) = &spec.require_quotes {
            self.rules.require_quotes.clone_from(value);
        }
        if let Some(value) = &spec.pin_tables {
            self.rules.pin_tables.clone_from(value);
        }
        if let Some(value) = &spec.volumes {
            self.rules.volumes.clone_from(value);
        }
        if let Some(value) = &spec.lcsc {
            self.rules.lcsc.clone_from(value);
        }
        if let Some(loads) = &spec.loads {
            self.rules.loads.clone_from(loads);
        }
        if let Some(fab) = &spec.fab {
            let written = [
                fab.min_track_width,
                fab.min_clearance,
                fab.min_drill,
                fab.min_annular_ring,
                fab.min_edge_clearance,
                fab.min_hole_to_hole,
                fab.min_via_to_track,
                fab.enig_up_to,
                fab.min_via_to_mask,
            ];
            for (limit, value) in crate::Rules::fab_limits(&mut self.rules.fab)
                .into_iter()
                .zip(written)
            {
                if let Some(value) = value {
                    *limit = value;
                }
            }
            if let Some(value) = fab.filled_capped_vias {
                self.rules.fab.filled_capped_vias = value;
            }
            if let Some(n) = fab.microvia_aspect_milli {
                self.rules.fab.microvia_aspect_milli = (n > 0).then_some(n);
            }
            if let Some(n) = fab.partial_aspect_milli {
                self.rules.fab.partial_aspect_milli = (n > 0).then_some(n);
            }
            if let Some(drill) = fab.microvia_drill {
                self.rules.fab.microvia_drill = (drill > Nm::ZERO).then_some(drill);
            }
            if let Some(spans) = &fab.approved_via_spans {
                self.rules.fab.approved_via_spans.clone_from(spans);
            }
            if let Some(spans) = &fab.auto_via_spans {
                self.rules.fab.auto_via_spans.clone_from(spans);
            }
            match &fab.name {
                Some(name) => {
                    self.rules.fab.jlc_density = None;
                    self.rules.fab.name.clone_from(name);
                }
                None => self.rules.name_fab(),
            }
        }
        self.sync_rule_fields();
        self.refill_zones();
        self.invalidate_drc();
        Ok(json!({
            "clearance": self.rules.clearance.to_string(),
            "track_width": self.rules.track_width.to_string(),
            "via_diameter": self.rules.via_diameter.to_string(),
            "via_drill": self.rules.via_drill.to_string(),
            // **The state in force**, not what the file said
            "fine_pitch": self.rules.fine_pitch,
            "signal_groups":self.rules.signal_groups,
            "place_to_fab":self.rules.place_to_fab,
            "ai_use_fab":self.rules.ai_use_fab,
            "require_power_loads":self.rules.require_power_loads,
            "stock_quotes":self.rules.stock_quotes,
            "require_quotes":self.rules.require_quotes,
            "pin_tables":self.rules.pin_tables,
            "volumes":self.rules.volumes,
            "lcsc":self.rules.lcsc,
            "loads":self.rules.loads,
            "roles": self.roles_told(),
            "fab": self.fab_told(),
        }))
    }

    /// The clearance and track width in force for each role that carries its
    /// own, as `board rules` answers them.
    fn roles_told(&self) -> Vec<Value> {
        self.rules
            .dimensioned_roles()
            .into_iter()
            .map(|role| {
                let (clearance, track_width) = self.rules.role_dimensions(role);
                json!({
                    "role": role.name(),
                    "clearance": clearance.to_string(),
                    "track_width": track_width.to_string(),
                })
            })
            .collect()
    }

    /// The fabrication limits in force, as `board rules` and `board check`
    /// answer them: what a `fab_track_width` or `fab_clearance` violation was
    /// measured against.
    pub(crate) fn fab_told(&self) -> Value {
        let fab = &self.rules.fab;
        json!({
        "jlc_density":fab.jlc_density,            "name": fab.name,
            "min_track_width": fab.min_track_width.to_string(),
            "min_clearance": fab.min_clearance.to_string(),
            "min_drill": fab.min_drill.to_string(),
            "min_annular_ring": fab.min_annular_ring.to_string(),
            "min_via_land": fab.via_land_floor().map(|n| n.to_string()),
            "min_edge_clearance": fab.min_edge_clearance.to_string(),
            "min_hole_to_hole": fab.min_hole_to_hole.to_string(),
            "min_via_to_mask": fab.min_via_to_mask.to_string(),
            "filled_capped_vias":fab.filled_capped_vias,
            "min_via_to_track": fab.min_via_to_track.to_string(),
            "enig_up_to": fab.enig_up_to.to_string(),
            "auto_via_spans":fab.auto_via_spans,
            "approved_via_spans":fab.approved_via_spans,
            "microvia_drill":fab.microvia_drill,
            "microvia_aspect_milli":fab.microvia_aspect_milli,
            "partial_aspect_milli":fab.partial_aspect_milli,
        })
    }

    /// Brings the on-screen input fields, and the width of the track to draw, in line with the current rules.
    pub(crate) fn sync_rule_fields(&mut self) {
        self.sync_rule_text();
        self.sync_tool_width();
    }

    /// Puts in other rules. **The width of the track to draw follows the default width**, unless
    /// it was set apart by hand.
    pub(crate) fn replace_rules(&mut self, rules: crate::Rules) {
        let follows = rules.track_width != self.rules.track_width
            && self.editor.track_width() == self.rules.track_width;
        self.rules = rules;
        if follows {
            self.sync_tool_width();
        }
    }

    /// Makes the width of the track to draw the rules' default width.
    pub(crate) fn sync_tool_width(&mut self) {
        self.width_mm = self
            .rules
            .track_width
            .to_f64(copperweft_units::Unit::Mm)
            .to_string();
        self.width_typed();
    }

    /// Brings the input fields of the "Rules" tab in line with the current rules.
    pub(crate) fn sync_rule_text(&mut self) {
        self.rule_text = [
            self.rules.clearance.to_string(),
            self.rules.track_width.to_string(),
            self.rules.via_diameter.to_string(),
            self.rules.via_drill.to_string(),
        ];
        self.fab_text = self.rules.fab_text();
        self.role_text = self.rules.role_text();
    }

    /// Places components. **If even one reference designator is unknown, nothing is moved.**
    pub(crate) fn place_parts(&mut self, spec: &PlacementSpec) -> Result<Value, Vec<String>> {
        let mut problems = Vec::new();
        let mut seen = BTreeSet::new();
        for part in &spec.parts {
            if !seen.insert(part.reference.as_str()) {
                problems.push(format!("{} appears twice", part.reference));
            }
            if self.board.component_by_reference(&part.reference).is_none() {
                problems.push(format!(
                    "component {} is not in the circuit",
                    part.reference
                ));
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        // **Copper that is kept goes with the component**: named and locked tracks
        // and vias, and what a person drew, are reshaped to reach the pads where
        // they now are, as dragging in the window does. Which track ends on which
        // pad can only be read before the move. A component that changes face is
        // left out (its pads are mirrored; nothing can simply follow)
        let moves: Vec<(copperweft_model::ComponentId, Point, Angle)> = spec
            .parts
            .iter()
            .filter_map(|part| {
                let (id, component) = self.board.component_by_reference(&part.reference)?;
                (part.side.is_none_or(|side| side == component.side)).then(|| {
                    (
                        id,
                        Point::new(part.x, part.y),
                        Angle::from_mdeg(part.rotation.rem_euclid(360) * 1000),
                    )
                })
            })
            .collect();
        let mut follow = copperweft_edit::ChangeSet::new("follow", Author::Human);
        for change in copperweft_edit::follow_components(&self.board, &moves).changes {
            // The machine's own tracks are dropped below and routed again
            let kept = |provenance: Option<&Provenance>| provenance.is_some_and(|p| !droppable(p));
            let keep = match &change {
                copperweft_edit::Change::ReshapeTrack { id, .. } => {
                    kept(self.board.tracks.get(*id).map(|track| &track.provenance))
                }
                copperweft_edit::Change::MoveVia { id, .. } => {
                    kept(self.board.vias.get(*id).map(|via| &via.provenance))
                }
                _ => false,
            };
            if keep {
                follow.push(change);
            }
        }
        let mut moved = BTreeSet::new();
        for part in &spec.parts {
            let Some(component) = self
                .board
                .components
                .values_mut()
                .find(|component| component.reference == part.reference)
            else {
                continue;
            };
            let before = (component.at, component.rotation, component.side);
            component.at = Point::new(part.x, part.y);
            component.rotation = Angle::from_mdeg(part.rotation.rem_euclid(360) * 1000);
            if let Some(side) = part.side {
                component.side = side;
            }
            if before != (component.at, component.rotation, component.side) {
                moved.insert(component.reference.clone());
            }
            if let Some(locked) = part.locked {
                component.provenance.locked = locked;
            }
            if !part.why.is_empty() {
                component.provenance.rationale = Some(part.why.clone());
            }
        }
        // When a component moves, the machine's tracks drawn to its pins no longer fit.
        // **Only the tracks of the nets that the moved components' pins are on are dropped.**
        // Dropping everything each time one component moves would mean re-routing the whole
        // board for every small fix, and tracks that got through before would not get
        // through the next time (the more you fix, the worse it gets)
        let nets: BTreeSet<NetId> = self
            .board
            .netlist
            .iter()
            .filter(|(_, net)| {
                net.pins
                    .iter()
                    .any(|pin| moved.contains(&pin.pin.reference))
            })
            .map(|(id, _)| id)
            .collect();
        let dropped = self.drop_machine_routing_on(&nets);
        let (followed, not_followed) = if follow.changes.is_empty() {
            (0, None)
        } else {
            let count = follow.changes.len();
            match copperweft_edit::apply(&mut self.board, &follow) {
                Ok(_) => (count, None),
                // Said, not hidden: the copper is then where the component was
                Err(why) => (
                    0,
                    Some(format!("{count} tracks and vias could not follow: {why}")),
                ),
            }
        };
        self.refill_zones();
        let mut report = self.placement_report();
        if let Some(map) = report.as_object_mut() {
            map.insert("followed_copper".into(), json!(followed));
            if let Some(why) = not_followed {
                map.insert("copper_left_behind".into(), json!(why));
            }
            map.insert("placed".into(), json!(spec.parts.len()));
            map.insert("moved".into(), json!(moved));
            map.insert("dropped_tracks".into(), json!(dropped));
        }
        Ok(report)
    }

    /// The number of components not placed yet. Called every frame, so it does
    /// not compare every pair for overlap.
    pub(crate) fn parts_to_place(&self) -> usize {
        self.unplaced_parts().len()
    }

    /// The components not placed yet: those still piled on one another at the
    /// origin or elsewhere, and those outside the board.
    pub(crate) fn unplaced_parts(&self) -> BTreeSet<copperweft_model::ComponentId> {
        let board = self.board_box();
        // **The outline itself is asked, not only its bounding box**, as in
        // [`Self::placement_report`]: a component in the cut-away corner of an
        // L-shaped board is outside
        let edge = self.board.outline.first();
        // **On the same face.** A component put on the back exactly under one on the front
        // (a battery holder under the IC) is placed, not piled
        let spot = |component: &copperweft_model::Component| {
            (
                component.at.x.as_nm(),
                component.at.y.as_nm(),
                component.side == Side::Bottom,
            )
        };
        let mut piled: BTreeMap<(i64, i64, bool), usize> = BTreeMap::new();
        for component in self.board.components.values() {
            *piled.entry(spot(component)).or_default() += 1;
        }
        self.board
            .components
            .iter()
            .filter(|(_, component)| {
                if piled.get(&spot(component)).is_some_and(|count| *count > 1) {
                    return true;
                }
                let (Some(board), Some(footprint)) = (board, self.board.footprint_of(component))
                else {
                    return false;
                };
                let placement = component.transform();
                let extent = footprint
                    .pads
                    .iter()
                    .map(|pad| pad.bounds_in_board(placement))
                    .fold(Aabb::EMPTY, Aabb::union);
                let (min, max) = (extent.min(), extent.max());
                self.board.overlaps_cutout(extent)
                    || !(board.contains(min) && board.contains(max))
                    || edge.is_some_and(|edge| {
                        [min, max, Point::new(min.x, max.y), Point::new(max.x, min.y)]
                            .into_iter()
                            .any(|corner| !edge.contains_point(corner).is_inside_or_boundary())
                    })
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Lines up the components added to the circuit outside the board, on its right. Returns the components it lined up.
    ///
    /// **Does nothing if the board has not been started yet** (no outline, and no
    /// other component placed either). On a board that has not been started,
    /// everything is in the pile at the origin, and that itself is the mark of "unplaced".
    pub(crate) fn park_new_parts(&mut self, added: &[String]) -> Vec<String> {
        let Some(board) = self.board_box() else {
            return Vec::new();
        };
        let started = self.board.components.values().any(|component| {
            component.at != Point::ORIGIN && !added.contains(&component.reference)
        });
        if !started {
            return Vec::new();
        }
        let gap = Nm::new(1_000_000);
        let left = board.max().x + gap + gap;
        let mut top = board.max().y;
        let mut parked = Vec::new();
        for reference in added {
            let Some(extent) =
                self.board
                    .component_by_reference(reference)
                    .and_then(|(_, component)| {
                        let footprint = self.board.footprint_of(component)?;
                        let placement = component.transform();
                        Some(
                            footprint
                                .pads
                                .iter()
                                .map(|pad| pad.bounds_in_board(placement))
                                .fold(Aabb::EMPTY, Aabb::union),
                        )
                    })
            else {
                continue;
            };
            let Some(component) = self
                .board
                .components
                .values_mut()
                .find(|component| component.reference == *reference)
            else {
                continue;
            };
            // Shift from the current position (the origin) just far enough that the box's top-left corner comes to (left, top)
            component.at = Point::new(
                component.at.x + (left - extent.min().x),
                component.at.y + (top - extent.max().y),
            );
            top = top - (extent.max().y - extent.min().y) - gap;
            parked.push(reference.clone());
        }
        parked
    }

    /// The placement check. Components not placed, outside the board, and overlapping.
    pub(crate) fn placement_report(&self) -> Value {
        self.placement_checks(false)
    }

    pub(crate) fn placement_checks(&self, production: bool) -> Value {
        let board = self.board_box();
        let ground = self.ground_box();
        let mut boxes: Vec<(&str, Aabb)> = Vec::new();
        let mut faces: Vec<Faces> = Vec::new();
        let mut piled: BTreeMap<(i64, i64, bool), Vec<&str>> = BTreeMap::new();
        let mut locked = BTreeSet::new();
        let mut dnp = BTreeSet::new();
        for component in self.board.components.values() {
            if let Some(footprint) = self.board.footprint_of(component) {
                let standing = Faces::of(component, footprint);
                if standing.extent == Aabb::EMPTY {
                    continue;
                }
                if production && component.provenance.locked {
                    locked.insert(component.reference.as_str());
                }
                boxes.push((component.reference.as_str(), standing.extent));
                faces.push(standing);
            }
            if production && component.dnp {
                dnp.insert(component.reference.as_str());
                continue;
            }
            piled
                .entry((
                    component.at.x.as_nm(),
                    component.at.y.as_nm(),
                    component.side == Side::Bottom,
                ))
                .or_default()
                .push(component.reference.as_str());
        }
        // Two or more at the same point of the same face is a pile that has not been placed yet
        let unplaced: Vec<&str> = piled
            .values()
            .filter(|pile| pile.len() > 1 && !pile.iter().all(|r| locked.contains(r)))
            .flatten()
            .copied()
            .collect();
        // **The outline itself is asked, not its bounding box**: on a board with a
        // notch or an L shape, a component in the part cut away is outside
        let edge = self.board.outline.first();
        let outside: Vec<&str> = boxes
            .iter()
            .filter(|(reference, extent)| {
                if self.board.overlaps_cutout(*extent) {
                    return true;
                }
                if locked.contains(reference) && board.is_some_and(|b| b.intersects(*extent)) {
                    return false;
                }
                let (min, max) = (extent.min(), extent.max());
                board.is_some_and(|board| !(board.contains(min) && board.contains(max)))
                    || edge.is_some_and(|edge| {
                        [min, max, Point::new(min.x, max.y), Point::new(max.x, min.y)]
                            .into_iter()
                            .any(|corner| !edge.contains_point(corner).is_inside_or_boundary())
                    })
            })
            .map(|(reference, _)| *reference)
            .collect();
        let in_antenna: Vec<&str> = boxes
            .iter()
            .filter(|(reference, extent)| {
                !outside.contains(reference)
                    && ground.is_some_and(|ground| {
                        !(ground.contains(extent.min()) && ground.contains(extent.max()))
                    })
            })
            .map(|(reference, _)| *reference)
            .collect();
        let mut overlaps = Vec::new();
        // **On the same face of the board.** A component on the back may lie under one on
        // the front ([`Faces`])
        for (index, (a, _)) in boxes.iter().enumerate() {
            for (other, (b, _)) in boxes.iter().enumerate().skip(index + 1) {
                if production
                    && ((locked.contains(a) && locked.contains(b))
                        || dnp.contains(a)
                        || dnp.contains(b))
                {
                    continue;
                }
                if unplaced.contains(a) && unplaced.contains(b) {
                    continue;
                }
                if faces[index]
                    .nearest(&faces[other])
                    .is_some_and(|(mine, theirs)| box_gap(mine, theirs) < Nm::ZERO)
                {
                    overlaps.push(format!("{a} and {b}"));
                }
            }
        }
        json!({
            "unplaced": unplaced,
            "outside_board": outside,
            "in_antenna_strip": in_antenna,
            "overlapping": overlaps,
        })
    }

    /// Drops the tracks and vias the machine drew. A person's copper (the antenna, named tracks) is kept.
    pub(crate) fn drop_machine_routing(&mut self) -> usize {
        let before = self.board.tracks.len() + self.board.vias.len();
        self.board
            .tracks
            .retain(|_, track| !droppable(&track.provenance));
        self.board.vias.retain(|_, via| !droppable(&via.provenance));
        self.proposal = None;
        self.invalidate_drc();
        before - self.board.tracks.len() - self.board.vias.len()
    }

    /// Drops only the machine-drawn tracks and vias of the named nets.
    pub(crate) fn drop_machine_routing_on(&mut self, nets: &BTreeSet<NetId>) -> usize {
        let before = self.board.tracks.len() + self.board.vias.len();
        let on = |net: Option<NetId>| net.is_some_and(|net| nets.contains(&net));
        self.board
            .tracks
            .retain(|_, track| !droppable(&track.provenance) || !on(track.net));
        self.board
            .vias
            .retain(|_, via| !droppable(&via.provenance) || !on(via.net));
        self.proposal = None;
        self.invalidate_drc();
        before - self.board.tracks.len() - self.board.vias.len()
    }

    /// Drops only the autorouting of the named nets (`board unroute <net>…`).
    pub(crate) fn unroute_nets(&mut self, names: &[&str]) -> Result<Value, Vec<String>> {
        let mut nets = BTreeSet::new();
        for name in names {
            nets.insert(self.net_named(name)?);
        }
        let dropped = self.drop_machine_routing_on(&nets);
        self.refill_zones();
        Ok(json!({ "nets": names, "dropped_tracks": dropped }))
    }

    /// Places one via at a named position (through-hole). **The router is not allowed to touch it** (it survives re-routing).
    ///
    /// Used to connect the last one the router cannot find a way for, by deciding
    /// the position yourself (dropping a decoupling capacitor's GND to the
    /// inner-layer zone, and the like).
    pub(crate) fn add_via(&mut self, at: Point, net: &str) -> Result<Value, Vec<String>> {
        let via = self.named_via(at, net)?;
        let via = self.board.vias.insert(via);
        self.proposal = None;
        self.refill_zones();
        Ok(
            json!({"via": format!("via#{via}"), "net": net, "at": [at.x.to_string(), at.y.to_string()]}),
        )
    }

    /// Build the entire batch before changing the board. The window can
    /// preview it and the CLI applies it in one edit, refilling planes once.
    pub(crate) fn fanout_changes(
        &self,
        batch: Fanout,
    ) -> Result<copperweft_edit::ChangeSet, Vec<String>> {
        use copperweft_edit::{Change, ChangeSet};
        let mut set = ChangeSet::new(copperweft_i18n::tr!("Fanout"), Author::Agent);
        let rules = self.rules.board_rules(&self.board);
        let width = |net: &str| rules.routing_width(net, self.rules.track_width);
        let point = |[x, y]: [Nm; 2]| Point::new(x, y);
        let mut used = BTreeSet::new();
        let mut sites: BTreeSet<_> = self.board.vias.values().map(|v| v.at).collect();

        let checked = !batch.pairs.is_empty()
            || !batch.vias.is_empty()
            || !batch.tune.is_empty()
            || batch
                .tracks
                .iter()
                .any(|t| t.target_length.is_some() || t.width.is_some())
            || batch.escapes.iter().any(|e| e.to_layer.is_some());
        for (name, target) in batch.tune {
            let id = name
                .strip_prefix("track#")
                .and_then(|s| s.parse().ok())
                .map(copperweft_model::Id::from_raw)
                .ok_or_else(|| vec![format!("invalid track {name}")])?;
            let mut track = self
                .board
                .tracks
                .get(id)
                .filter(|t| droppable(&t.provenance))
                .cloned()
                .ok_or_else(|| vec![format!("{name} must be an unlocked autorouted track")])?;
            crate::signal::tune(&mut track, target, self.rules.clearance, true)?;
            set.push(Change::ReshapeTrack {
                id,
                points: track.points,
                provenance: track.provenance.locked(),
            });
        }
        for drill in batch.vias {
            let at = point(drill.at);
            set.push(Change::add_via(self.span_via(at, &drill.net, drill.span)?));
        }
        for pair in batch.pairs {
            for track in pair.route(self)? {
                set.push(Change::add_track(track));
            }
        }
        for escape in batch.escapes {
            let (start, net, layer) = self.pad_of(&escape.pin)?;
            let net = net
                .and_then(|id| self.board.netlist.get(id))
                .ok_or_else(|| vec![format!("{} has no net", escape.pin)])?
                .name
                .clone();
            let Some(layer) = layer else {
                return Err(vec![format!("{} needs one surface pad", escape.pin)]);
            };
            let end = point(escape.via);
            if !sites.insert(end) || !used.insert(escape.pin.clone()) || start == end {
                return Err(vec![format!(
                    "duplicate pin, occupied via or zero escape at {}",
                    escape.pin
                )]);
            }
            let mut path = vec![start];
            path.extend(escape.bends.into_iter().map(point));
            path.push(end);
            set.push(Change::add_track(self.named_track(
                &net,
                layer.0 + 1,
                width(&net),
                path,
            )?));
            let via = match escape.to_layer {
                Some(to) => self.span_via(end, &net, [layer.0 + 1, to])?,
                None => self.named_via(end, &net)?,
            };
            set.push(Change::add_via(via));
        }
        for track in batch.tracks {
            let mut line = self.named_track(
                &track.net,
                track.layer,
                track.width.unwrap_or_else(|| width(&track.net)),
                track.points.into_iter().map(point).collect(),
            )?;
            if let Some(target) = track.target_length {
                crate::signal::tune(&mut line, target, self.rules.clearance, true)?;
            }
            set.push(Change::add_track(line));
        }
        if set.is_empty() {
            return Err(vec!["Empty fanout".into()]);
        }
        if checked {
            self.check_signal_edit(&set)?;
        }
        Ok(set)
    }

    fn span_via(&self, at: Point, net: &str, [a, b]: [u8; 2]) -> Result<Via, Vec<String>> {
        if a == b || a.min(b) == 0 || a.max(b) > self.board.stackup.copper_count() {
            return Err(vec![format!("invalid via span L{a}–L{b}")]);
        }
        let mut via = self.named_via(at, net)?;
        via.from = copperweft_model::CopperLayer(a.min(b) - 1);
        via.to = copperweft_model::CopperLayer(a.max(b) - 1);
        Ok(via)
    }

    fn named_via(&self, at: Point, net: &str) -> Result<Via, Vec<String>> {
        let id = self.net_named(net)?;
        Ok(Via::through(
            at,
            self.rules.via_diameter,
            self.rules.via_drill,
            &self.board.stackup,
        )
        .with_net(id)
        .with_provenance(
            Provenance::generated(Author::Agent)
                .with_rationale(format!("named via: {net}"))
                .locked(),
        ))
    }

    /// Draws one track along a named list of points. **The router is not allowed to touch it** (it survives re-routing).
    pub(crate) fn add_track(
        &mut self,
        net: &str,
        layer: u8,
        width: Nm,
        points: Vec<Point>,
    ) -> Result<Value, Vec<String>> {
        let track = self.named_track(net, layer, width, points)?;
        let length = track.length();
        let track = self.board.tracks.insert(track);
        self.proposal = None;
        self.refill_zones();
        Ok(
            json!({"track": format!("track#{track}"), "net": net, "layer": layer, "length": length.to_string()}),
        )
    }

    pub(crate) fn named_track(
        &self,
        net: &str,
        layer: u8,
        width: Nm,
        points: Vec<Point>,
    ) -> Result<Track, Vec<String>> {
        let id = self.net_named(net)?;
        let layers = self.board.stackup.copper_count();
        if layer == 0 || layer > layers {
            return Err(vec![format!("there is no layer {layer} (1-{layers})")]);
        }
        if points.len() < 2 || points.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(vec![
                "a track needs two or more points, with neighbouring points different".into(),
            ]);
        }
        if width <= Nm::ZERO {
            return Err(vec!["the track's width must be greater than 0".into()]);
        }
        Ok(
            Track::new(points, width, copperweft_model::CopperLayer(layer - 1))
                .with_net(id)
                .with_provenance(
                    Provenance::generated(Author::Agent)
                        .with_rationale(format!("named track: {net}"))
                        .locked(),
                ),
        )
    }

    /// Removes tracks and vias by the names the checks use (`track#12`, `via#3`).
    /// Both the machine's and the named ones can be removed.
    /// **What a person drew is not removed.**
    pub(crate) fn remove_copper(&mut self, names: &[&str]) -> Result<Value, Vec<String>> {
        let mut tracks = Vec::new();
        let mut vias = Vec::new();
        let mut problems = Vec::new();
        for name in names {
            let number = |text: &str| text.parse::<u64>().ok();
            if let Some(raw) = name.strip_prefix("track#").and_then(number) {
                let id = copperweft_model::Id::from_raw(raw);
                match self.board.tracks.get(id) {
                    None => problems.push(format!("there is no {name}")),
                    Some(track) if track.provenance.author == Author::Human => {
                        problems.push(format!(
                            "{name} is a track a person drew, so it is not removed"
                        ));
                    }
                    Some(_) => tracks.push(id),
                }
            } else if let Some(raw) = name.strip_prefix("via#").and_then(number) {
                let id = copperweft_model::Id::from_raw(raw);
                match self.board.vias.get(id) {
                    None => problems.push(format!("there is no {name}")),
                    Some(via) if via.provenance.author == Author::Human => {
                        problems.push(format!(
                            "{name} is a via a person placed, so it is not removed"
                        ));
                    }
                    Some(_) => vias.push(id),
                }
            } else {
                problems.push(format!(
                    "{name} is not in the form `track#number` or `via#number`"
                ));
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        for id in &tracks {
            self.board.tracks.remove(*id);
        }
        for id in &vias {
            self.board.vias.remove(*id);
        }
        self.proposal = None;
        self.refill_zones();
        Ok(json!({ "removed": names }))
    }

    /// Lists a net's copper (tracks and vias) by name, layer, points and who placed it.
    /// Material for deciding what to remove and where to add when fixing by hand.
    pub(crate) fn copper_of(&self, net: &str) -> Result<Value, Vec<String>> {
        let id = self.net_named(net)?;
        let who = |provenance: &Provenance| match provenance.author {
            Author::AutoRoute => "auto",
            Author::Human => "human",
            _ => "named",
        };
        let tracks: Vec<Value> = self
            .board
            .tracks
            .iter()
            .filter(|(_, track)| track.net == Some(id))
            .map(|(track_id, track)| {
                json!({
                    "name": format!("track#{track_id}"),
                    "layer": track.layer.0 + 1,
                    "width": track.width.to_string(),
                    "points": track
                        .points
                        .iter()
                        .map(|point| json!([point.x.to_string(), point.y.to_string()]))
                        .collect::<Vec<_>>(),
                    "by": who(&track.provenance),
                    "locked": track.provenance.locked,
                })
            })
            .collect();
        let vias: Vec<Value> = self
            .board
            .vias
            .iter()
            .filter(|(_, via)| via.net == Some(id))
            .map(|(via_id, via)| {
                json!({
                    "name": format!("via#{via_id}"),
                    "span":[via.from.0+1,via.to.0+1],
                    "at": [via.at.x.to_string(), via.at.y.to_string()],
                    "by": who(&via.provenance),
                    "locked": via.provenance.locked,
                })
            })
            .collect();
        Ok(json!({ "net": net, "tracks": tracks, "vias": vias }))
    }

    /// Tidies the placement. **Opens a way for tracks and vias in front of the pins of fine-pitch ICs.**
    ///
    /// Grid autorouting needs at least one column to escape sideways once it has
    /// left a pin. Reference layouts put decoupling capacitors 0.3–0.6mm beyond
    /// the pins (on the assumption that a person threads tracks through the gaps),
    /// so as they stand, a pin's tip is hemmed in by the neighbouring pins and the
    /// component in front, and cannot take a single step out.
    ///
    /// Keeping the arrangement, it pushes apart components that are too close:
    /// - a fine-pitch IC (three or more pins, with less than 0.5mm between pins) and any other component: at least `ring`
    /// - any other pair of components: at least `gap`
    ///
    /// **Only components on the same face of the board are pushed apart** ([`Faces`]): one on
    /// the back stays under the ones on the front.
    ///
    /// Locked components are not moved. Returns the number of pairs it could not separate.
    pub(crate) fn spread_parts(&mut self, ring: Nm, gap: Nm) -> Value {
        struct Part {
            id: ComponentId,
            extent: Aabb,
            faces: Faces,
            fine: bool,
            fixed: bool,
        }
        let inside = self
            .ground_box()
            .map(|area| area.inflated(Nm::new(-400_000)));
        let measure = |app: &Self| -> Vec<Part> {
            app.board
                .components
                .iter()
                .filter_map(|(id, component)| {
                    let footprint = app.board.footprint_of(component)?;
                    let placement = component.transform();
                    let boxes: Vec<Aabb> = footprint
                        .pads
                        .iter()
                        .map(|pad| pad.bounds_in_board(placement))
                        .collect();
                    let extent = boxes.iter().fold(Aabb::EMPTY, |all, one| all.union(*one));
                    let mut closest = Nm::new(i64::MAX);
                    for (index, a) in boxes.iter().enumerate() {
                        for (other, b) in boxes.iter().enumerate().skip(index + 1) {
                            if footprint.pads[index].name != footprint.pads[other].name {
                                closest = closest.min(box_gap(*a, *b));
                            }
                        }
                    }
                    Some(Part {
                        id: *id,
                        extent,
                        faces: Faces::of(component, footprint),
                        fine: footprint.pads.len() > 2 && closest < Nm::new(500_000),
                        fixed: component.provenance.locked,
                    })
                })
                .collect()
        };
        let before: BTreeMap<ComponentId, Point> = self
            .board
            .components
            .iter()
            .map(|(id, component)| (*id, component.at))
            .collect();
        let mut remaining = 0usize;
        for _ in 0..3000 {
            let parts = measure(self);
            let mut moves: BTreeMap<ComponentId, (i64, i64)> = BTreeMap::new();
            remaining = 0;
            for (index, a) in parts.iter().enumerate() {
                for b in parts.iter().skip(index + 1) {
                    if a.fixed && b.fixed {
                        continue;
                    }
                    let need = if a.fine || b.fine { ring } else { gap };
                    // What the two take up on a face they share. On opposite faces they
                    // are not in each other's way, however much one lies over the other
                    let Some((box_a, box_b)) = a.faces.nearest(&b.faces) else {
                        continue;
                    };
                    // The gap on each axis (negative means overlap). Separate along the axis that falls short by less
                    let dx = (box_a.min().x - box_b.max().x).max(box_b.min().x - box_a.max().x);
                    let dy = (box_a.min().y - box_b.max().y).max(box_b.min().y - box_a.max().y);
                    if dx >= need || dy >= need {
                        continue;
                    }
                    remaining += 1;
                    let (short_x, short_y) = ((need - dx).as_nm(), (need - dy).as_nm());
                    let (ca, cb) = (box_a.center(), box_b.center());
                    let along_x = short_x <= short_y;
                    let (push, sign) = if along_x {
                        (short_x, if ca.x <= cb.x { -1 } else { 1 })
                    } else {
                        (short_y, if ca.y <= cb.y { -1 } else { 1 })
                    };
                    // Half each (if one is fixed, the one that moves takes all of it). Move a little at a time so it converges
                    let (share_a, share_b) = match (a.fixed, b.fixed) {
                        (true, _) => (0, push),
                        (_, true) => (push, 0),
                        _ => (push / 2, push - push / 2),
                    };
                    let step = |share: i64| (share * 6 / 10).max(share.min(2_000));
                    let entry = moves.entry(a.id).or_insert((0, 0));
                    if along_x {
                        entry.0 += sign * step(share_a);
                    } else {
                        entry.1 += sign * step(share_a);
                    }
                    let entry = moves.entry(b.id).or_insert((0, 0));
                    if along_x {
                        entry.0 -= sign * step(share_b);
                    } else {
                        entry.1 -= sign * step(share_b);
                    }
                }
            }
            if remaining == 0 {
                break;
            }
            for part in &parts {
                let Some((mut mx, mut my)) = moves.get(&part.id).copied() else {
                    continue;
                };
                if part.fixed {
                    continue;
                }
                // Keep it inside the board (the whole bounding rectangle of the pads)
                if let Some(inside) = inside {
                    let low_x = (inside.min().x - part.extent.min().x).as_nm();
                    let high_x = (inside.max().x - part.extent.max().x).as_nm();
                    let low_y = (inside.min().y - part.extent.min().y).as_nm();
                    let high_y = (inside.max().y - part.extent.max().y).as_nm();
                    mx = mx.max(low_x.min(high_x)).min(high_x.max(low_x));
                    my = my.max(low_y.min(high_y)).min(high_y.max(low_y));
                }
                if let Some(component) = self.board.components.get_mut(part.id) {
                    component.at =
                        Point::new(component.at.x + Nm::new(mx), component.at.y + Nm::new(my));
                }
            }
        }
        let moved: Vec<Value> = self
            .board
            .components
            .iter()
            .filter(|(id, component)| before.get(*id) != Some(&component.at))
            .map(|(_, component)| {
                json!({
                    "ref": component.reference,
                    "x": component.at.x.to_string(),
                    "y": component.at.y.to_string(),
                })
            })
            .collect();
        let dropped = self.drop_machine_routing();
        self.refill_zones();
        json!({
            "moved": moved,
            "still_too_close": remaining,
            "dropped_tracks": dropped,
        })
    }

    pub(crate) fn antenna_clearance(&self, feed: &str, ground: &str) -> Nm {
        use copperweft_rules::{ItemContext, ItemKind};
        let track = |name: &str, role| ItemContext {
            net_name: Some(name.into()),
            net_role: Some(role),
            kind: Some(ItemKind::Track),
            ..ItemContext::default()
        };
        self.rules
            .board_rules(&self.board)
            .clearance_between(
                &track(feed, NetRole::Rf),
                &track(ground, NetRole::Ground),
                Some(copperweft_model::CopperLayer(0)),
                self.board.stackup.copper_count(),
            )
            .value
            .max(Nm::new(200_000))
    }

    /// Removes the antenna drawn before (copper and keepouts).
    fn remove_antenna(&mut self) {
        let marked = |provenance: &Provenance| provenance.is_made_with(ANTENNA_MARK);
        self.board
            .tracks
            .retain(|_, track| !marked(&track.provenance));
        self.board.vias.retain(|_, via| !marked(&via.provenance));
        self.board
            .keepouts
            .retain(|_, keepout| !marked(&keepout.provenance));
    }

    /// Replaces the generated antenna. A CLI redraw invalidates machine routes.
    ///
    /// What is drawn: the radiating element, the feed arm and the feed line (feed-side
    /// net), the short and its vias (GND), the strip's keepouts (no copper on the inner
    /// layers and the back; on the front no zones, tracks or vias other than the
    /// antenna), and the net tie between the feed-side net and GND. The planes are
    /// reshaped to avoid the strip (zones of their own shape, a person's and locked ones are not).
    pub(crate) fn draw_antenna(&mut self, spec: &AntennaSpec) -> Result<Value, Vec<String>> {
        self.build_antenna(spec, true)
    }
    pub(crate) fn build_antenna(
        &mut self,
        spec: &AntennaSpec,
        drop_routes: bool,
    ) -> Result<Value, Vec<String>> {
        let Some(board) = self.board_box() else {
            return Err(vec![
                "there is no outline. Set it with `board outline` first".into(),
            ]);
        };
        let (feed_pad, feed_net, face) = self.pad_of(&spec.feed_to)?;
        if face.is_some_and(|l| l != self.board.stackup.top()) {
            return Err(vec!["feed pad is not on the top layer".into()]);
        }
        let Some(feed_net) = feed_net else {
            return Err(vec![format!(
                "{} is not connected to any net",
                spec.feed_to
            )]);
        };
        let ground = self.net_named(&spec.ground_net)?;
        if feed_net == ground {
            return Err(vec![format!(
                "{} is connected to {}. The feed line goes to the pin on the antenna side of the matching network",
                spec.feed_to, spec.ground_net
            )]);
        }
        let plan = antenna::plan(spec, board, feed_pad)?;
        let feed_name = self
            .board
            .netlist
            .get(feed_net)
            .map(|net| net.name.clone())
            .unwrap_or_default();

        // Before changing the feed or removing the short, retire only the
        // exception at the generated short. Global ties have no provenance.
        let previous = antenna::generated_tie(&self.board);
        let shorted = !plan.short.is_empty();
        let clearance = self.antenna_clearance(&feed_name, &spec.ground_net);
        if (plan.element.len() > 2 || !plan.branch.is_empty())
            && plan.lowest - spec.width / 2 < clearance
        {
            return Err(vec!["folded tip is too close to the ground edge".into()]);
        }
        if shorted && spec.feed_gap < spec.width + clearance {
            return Err(vec![
                "feed_gap is too narrow for the RF/GND clearance".into(),
            ]);
        }
        let retained_global = self.antenna_global_tie();
        if let Some(old) = previous
            && let Some(i) = self.rules.net_ties.iter().position(|t| *t == old)
        {
            self.rules.net_ties.remove(i);
        }
        self.remove_antenna();
        let mark = |part: &str| {
            let rationale = if part == "short" {
                // Clip only the RF/GND junction. Keep at least the required
                // spacing between the two perpendicular arms outside the disk.
                let radius = spec.width + clearance.max(Nm::new(300_000));
                format!("short (radius_nm={}, {})", radius.as_nm(), spec.source)
            } else {
                format!("{part} ({})", spec.source)
            };
            Provenance::generated(Author::Agent)
                .made_with(ANTENNA_MARK)
                .with_rationale(rationale)
                .locked()
        };
        for (points, width, net, part) in [
            (&plan.element, spec.width, feed_net, "radiating element"),
            (&plan.branch, spec.width, feed_net, "secondary arm"),
            (&plan.feed_arm, spec.width, feed_net, "feed arm"),
            (&plan.feed_line, spec.feed_width, feed_net, "feed line"),
            (&plan.short, spec.width, ground, "short"),
        ] {
            if points.is_empty() {
                continue;
            }
            self.board.tracks.insert(
                Track::new(points.clone(), width, copperweft_model::CopperLayer(0))
                    .with_net(net)
                    .with_provenance(mark(part)),
            );
        }
        let stackup = self.board.stackup.clone();
        for at in &plan.vias {
            self.board.vias.insert(
                Via::through(*at, self.rules.via_diameter, self.rules.via_drill, &stackup)
                    .with_net(ground)
                    .with_provenance(mark("via of the short")),
            );
        }

        let layers: Vec<copperweft_model::CopperLayer> = stackup.copper_layers().collect();
        let strip = Contour::from_aabb(plan.strip);
        let mut inner = Keepout::new(
            strip.clone(),
            KeepoutScope::Layers {
                layers: layers[1..].to_vec(),
            },
            KeepoutRules::COPPER_FREE,
        )
        .with_name(STRIP_INNER);
        inner.provenance = mark("strip (inner layers and back)");
        self.board.keepouts.insert(inner);
        // Exceptions are written by net class name. The rules hold the role → class name mapping
        let class_of = |role: NetRole| -> String {
            self.rules
                .roles
                .profiles
                .iter()
                .find(|profile| profile.role == role)
                .map_or_else(
                    || copperweft_rules::DEFAULT_CLASS.to_owned(),
                    |profile| profile.class.clone(),
                )
        };
        let (ground_class, rf_class) = (class_of(NetRole::Ground), class_of(NetRole::Rf));
        let mut top = Keepout::new(
            strip,
            KeepoutScope::Layers {
                layers: vec![layers[0]],
            },
            KeepoutRules {
                no_track: true,
                no_zone: true,
                no_via: true,
                ..KeepoutRules::default()
            },
        )
        .with_name(STRIP_TOP)
        // Only the antenna's copper (RF and GND) may be placed. Autorouting ignores the exception and avoids the whole strip
        .allowing(ground_class)
        .allowing(rf_class);
        top.provenance = mark("strip (front)");
        self.board.keepouts.insert(top);

        if let Some(tie) = antenna::generated_tie(&self.board)
            && !self.rules.net_ties.iter().any(|t| t == &tie)
        {
            self.rules.net_ties.push(tie);
        }
        // Without the RF role, the net does not fall under the front strip's exception (Rf) and DRC turns red
        if let Some(net) = self.board.netlist.get_mut(feed_net)
            && net.role != NetRole::Rf
        {
            net.role = NetRole::Rf;
        }
        // The planes avoid the strip. **Only the planes**: a zone of its own shape
        // (`board zone add`), one a person drew and a locked one keep their outline
        // (the strip's keepouts still cut their fill)
        let area = Contour::from_aabb(plan.ground);
        for zone in self.board.zones.values_mut() {
            if zone.provenance.author != Author::Human
                && !zone.provenance.is_made_with(crate::board_tools::SHAPED)
                && !zone.provenance.locked
            {
                zone.outline = area.clone();
            }
        }
        let dropped = if drop_routes {
            self.drop_machine_routing()
        } else {
            0
        };
        self.refill_zones();

        let length = |points: &[Point]| -> Nm {
            points
                .windows(2)
                .map(|pair| pair[0].distance(pair[1]))
                .fold(Nm::ZERO, |sum, one| sum + one)
        };
        Ok(json!({
            "feed_net": feed_name,
            "ground_net": spec.ground_net,
            "branch_length":(!plan.branch.is_empty()).then(||length(&plan.branch).to_string()),
            "element_length": length(&plan.element).to_string(),
            "feed_line_length": length(&plan.feed_line).to_string(),
            "ground_vias": plan.vias.len(),
            "strip": {
                "min": [plan.strip.min().x.to_string(), plan.strip.min().y.to_string()],
                "max": [plan.strip.max().x.to_string(), plan.strip.max().y.to_string()],
            },
            "pattern": spec.pattern,
            "retained_global_tie":retained_global,
            "net_tie": shorted.then_some([&feed_name, &spec.ground_net]),
            "dropped_tracks": dropped,
            "not_verified": "only the shape was built. The resonant frequency and the matching are not calculated (measure on real hardware and tune with the matching network)",
        }))
    }

    /// Adds a zone. Its area is the rectangle of the outline minus the antenna strip. A zone on the same layer is replaced.
    pub(crate) fn add_zone(&mut self, net: &str, layers: &[u8]) -> Result<Value, Vec<String>> {
        let id = self.net_named(net)?;
        let Some(area) = self.ground_box() else {
            return Err(vec![
                "there is no outline. Set it with `board outline` first".into(),
            ]);
        };
        let count = self.board.stackup.copper_count();
        if layers.is_empty() || layers.iter().any(|layer| !(1..=count).contains(layer)) {
            return Err(vec![format!(
                "layers are 1-{count} (1 is the front, {count} is the back)"
            )]);
        }
        let replaced = |zone: &Zone, layer: copperweft_model::CopperLayer| {
            zone.layers.contains(&layer)
                && zone.provenance.author != Author::Human
                && !zone.provenance.is_made_with(crate::board_tools::SHAPED)
        };
        let locked: Vec<String> = self
            .board
            .zones
            .iter()
            .filter(|(_, zone)| {
                zone.provenance.locked
                    && layers
                        .iter()
                        .any(|layer| replaced(zone, copperweft_model::CopperLayer(layer - 1)))
            })
            .map(|(id, _)| {
                format!("zone#{id} is locked and would be replaced; `board unlock` it first")
            })
            .collect();
        if !locked.is_empty() {
            return Err(locked);
        }
        for layer in layers {
            let layer = copperweft_model::CopperLayer(layer - 1);
            // **A plane replaces the plane that was there, and nothing else**: a
            // zone of its own shape (`board zone add`) and one a person drew stay
            self.board.zones.retain(|_, zone| !replaced(zone, layer));
            self.board.zones.insert(
                Zone::new(
                    Contour::from_aabb(area),
                    vec![layer],
                    Nm::new(200_000),
                    Nm::new(150_000),
                )
                .with_net(id)
                .with_provenance(Provenance::generated(Author::Agent)),
            );
        }
        let filled = self.refill_zones();
        Ok(json!({ "net": net, "layers": layers, "filled": filled }))
    }

    /// Joins two named pins with a short track (vertical or horizontal, then 45° at the end). **The router is not allowed to touch it.**
    ///
    /// Used for tracks whose path itself has meaning, such as RF tracks.
    pub(crate) fn connect_pins(
        &mut self,
        from: &str,
        to: &str,
        width: Nm,
    ) -> Result<Value, Vec<String>> {
        let (start, net_a, _) = self.pad_of(from)?;
        let (end, net_b, _) = self.pad_of(to)?;
        let (Some(net), true) = (net_a, net_a == net_b) else {
            return Err(vec![format!("{from} and {to} are not on the same net")]);
        };
        let points = antenna::octilinear(start, end);
        let length = start.distance(end);
        self.board.tracks.insert(
            Track::new(points, width, copperweft_model::CopperLayer(0))
                .with_net(net)
                .with_provenance(
                    Provenance::generated(Author::Agent)
                        .with_rationale(format!("named track: {from} → {to}"))
                        .locked(),
                ),
        );
        self.refill_zones();
        Ok(json!({ "from": from, "to": to, "length": length.to_string() }))
    }

    /// Has the router draw the rest. **Runs until a proposal adds nothing more, tidies, and
    /// tries again while that leaves fewer connections unrouted.**
    ///
    /// Tidying is part of routing, not only a finish: it removes the copper that connects
    /// nothing and the detours, and that is the room a net that was boxed in needs. On a board
    /// a step denser than the example (`examples/nrf54l15-flash-ifa`), the first pass left six
    /// connections and the pass after tidying routed them all.
    pub(crate) fn route_all(&mut self, rounds: usize, fast: bool) -> Value {
        self.route_passes(rounds, fast, None)
    }

    pub(crate) fn route_passes(
        &mut self,
        rounds: usize,
        fast: bool,
        negotiation: Option<usize>,
    ) -> Value {
        /// How many times "route, then tidy" is run at most.
        const PASSES: usize = 4;
        self.drc.on = true;
        let started = std::time::Instant::now();
        let mut log = Vec::new();
        let mut tidied = Value::Null;
        let mut left_last: Option<usize> = None;
        // With `CW_ROUTE_PROGRESS` set, each round and each tidying is reported on the
        // error stream as it ends. A crowded board takes many minutes, and the answer
        // (on the output stream) comes only at the end
        let progress = std::env::var_os("CW_ROUTE_PROGRESS").is_some();
        let tell = |what: &Value| {
            if progress {
                eprintln!("route: {what}");
            }
        };
        for pass in 1..=PASSES {
            let mut added = false;
            let mut stalled = 0;
            for round in 1..=rounds {
                self.route_reporter.round(pass, round);
                let round_started = std::time::Instant::now();
                self.invalidate_drc();
                self.refresh_drc();
                let before = self.drc.rats.len();
                self.route_reporter.checked(before, self.drc.marks.len());
                if before == 0 {
                    break;
                }
                // When no copper was added the default phase would repeat forever.
                // Try the remaining half-cell offsets within the same round budget.
                let phase = (crate::propose::grid_phase(&self.board) + stalled) % 4;
                let result = self.propose_phase(if let Some(limit) = negotiation {
                    crate::propose::Pass::Negotiate(phase, limit)
                } else if fast {
                    crate::propose::Pass::Fast(phase)
                } else {
                    crate::propose::Pass::Full(phase)
                });
                let Some(proposal) = self.proposal.as_ref() else {
                    log.push(json!({ "pass": pass, "round": round, "phase":phase, "stopped": self.status }));
                    stalled += 1;
                    if result.is_err() || stalled == 4 {
                        break;
                    }
                    continue;
                };
                let (tracks, vias, failed) = (
                    proposal.diff.added_tracks,
                    proposal.diff.added_vias,
                    proposal.failed,
                );
                stalled = 0;
                self.accept_proposal();
                added = true;
                self.route_reporter
                    .step(crate::route_progress::Stage::Check, 0, 0);
                self.invalidate_drc();
                self.refresh_drc();
                self.route_reporter
                    .checked(self.drc.rats.len(), self.drc.marks.len());
                log.push(json!({
                    "pass": pass,
                    "round": round,
                    "phase":phase, "added_tracks": tracks,
                    "added_vias": vias,
                    "failed": failed,
                    "unrouted_before": before,
                    "unrouted_after": self.drc.rats.len(),
                    "seconds": (round_started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
                }));
                if let Some(last) = log.last() {
                    tell(last);
                }
            }
            // A quick trial leaves the expensive final polish to board tidy.
            // A later pass that added nothing has already had its cleanup.
            if fast || (pass > 1 && !added) {
                break;
            }
            // **Once routing is done, the unneeded bends are removed.** The router turns its path on the grid
            // straight into tracks, so a 45° right after a 90°, and steps of less than 0.1mm, are left behind ([`crate::tidy`])
            let report = self.tidy_routing();
            tell(&json!({ "pass": pass, "tidied": report }));
            // The first pass's report is the one that says what tidying did to the routing;
            // the later passes tidy only what they added
            if pass == 1 {
                tidied = report;
            }
            self.invalidate_drc();
            self.refresh_drc();
            let left = self.drc.rats.len();
            if left == 0 || left_last.is_some_and(|last| left >= last) {
                break;
            }
            left_last = Some(left);
        }
        let mut summary = self.board_check();
        if let Some(map) = summary.as_object_mut() {
            map.insert("tidied".into(), tidied);
            map.insert("rounds".into(), json!(log));
            map.insert(
                "seconds".into(),
                json!((started.elapsed().as_secs_f64() * 10.0).round() / 10.0),
            );
        }
        summary
    }

    /// The board check: unrouted connections and DRC.
    pub(crate) fn board_check(&mut self) -> Value {
        self.board_check_listing(false)
    }

    /// The board check. `all`: every violation is listed, not the first 40
    /// errors and 20 warnings.
    pub(crate) fn board_check_listing(&mut self, all: bool) -> Value {
        self.drc.on = true;
        self.invalidate_drc();
        self.refresh_drc();
        let (_, report) = self.drc_report();
        // **Where it is**, so that a picture can be taken around it (`board png
        // --around`) and the copper named in it removed (`board remove`)
        let describe = |violation: &copperweft_drc::Violation| {
            json!({
                "rule": violation.constraint,
                "message": violation.message,
                "at": [violation.location.x.to_string(), violation.location.y.to_string()],
                "layer": violation.layer.map(|layer| layer.0 + 1),
                "items": violation.items.iter().map(ToString::to_string).collect::<Vec<_>>(),
            })
        };
        // Count every violation, but only format the requested details.
        let listing = |severity, limit: usize| {
            let mut counts = BTreeMap::<_, usize>::new();
            let mut details = Vec::new();
            for v in report.violations.iter().filter(|v| v.severity == severity) {
                *counts.entry(v.constraint).or_default() += 1;
                if all || details.len() < limit {
                    details.push(describe(v));
                }
            }
            (counts.values().sum::<usize>(), counts, details)
        };
        let (errors, by_rule, error_list) = listing(copperweft_rules::Severity::Error, 40);
        let (warnings, warning_counts, warning_list) =
            listing(copperweft_rules::Severity::Warning, 20);
        let unrouted: Vec<Value> = self
            .drc
            .rats
            .iter()
            .map(|(from, to)| {
                json!({
                    "from": [from.x.to_string(), from.y.to_string()],
                    "to": [to.x.to_string(), to.y.to_string()],
                    "net": self.net_under(*from).and_then(|id| self.board.netlist.get(id)).map(|net| net.name.clone()),
                })
            })
            .collect();
        json!({
            "unrouted": unrouted.len(),
            "unrouted_pairs": unrouted,
            "drc_errors": errors,
            "drc_errors_by_rule": by_rule,
            "drc_error_list": error_list,
            "drc_warnings": warnings,
            "drc_warnings_by_rule": warning_counts,
            "drc_warning_list": warning_list,
            "via_process_issues":self.via_process_issues(),
            "signal_issues":self.signal_issues(),
            "power":self.power_report(),
            "bom_issues":self.bom_issues(),
            "pin_issues":self.pin_issues(),
            "fab_blocked_by": self.fab_blockers(&report,unrouted.len(),crate::board_tools::FabMode::Production),
            "preview_blocked_by":self.fab_blockers(&report,unrouted.len(),crate::board_tools::FabMode::Preview),
            // What the `fab_*` rules were measured against (`board rules` sets them)
            "fab": self.fab_told(),
            "tracks": self.board.tracks.len(),
            "vias": self.board.vias.len(),
        })
    }
}
