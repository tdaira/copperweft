//! Lets the machine fill in what is left (DESIGN.md, "Proposals").
//!
//! **The copper it produces is not put on the board directly.** It is returned as a
//! [`ChangeSet`], and the person accepts it after looking at the difference.
//!
//! # Each net has its own conditions
//!
//! Routing everything at the same width on the same layers would make assigning roles
//! pointless. For each net, this module takes from the [`RuleSet`]
//!
//! - the track width and clearance (from the role's net class)
//! - the layers it may be routed on (RF on the surface layer only, and so on)
//! - the order of routing (the weakest first; once the board is congested, no good paths
//!   are left)
//!
//! and passes them on. A net with no role is routed with the values chosen on screen.

use std::collections::{BTreeMap, BTreeSet};

use copperweft_autoroute::GridError;
use copperweft_edit::{Author, Change, ChangeSet};
use copperweft_i18n::tr;
use copperweft_model::{Board, CopperLayer, NetId, NetRole};
use copperweft_rules::{DEFAULT_CLASS, RolePolicy, RuleSet};
use copperweft_units::Nm;

mod array_exit;

/// How much narrower than the grid pitch the forbidden area is made.
///
/// # Why shrink it
///
/// The grid pitch is `width + clearance`. A track on the next row is **exactly** the
/// distance the rules require from this one. If the forbidden area (clearance + half the
/// width) is filled as it is, or with a margin added, rounding at the boundary **blocks
/// the next row as well**: both neighbours of a track leaving a pin, and of a track
/// dropping to a plane, become unusable along its whole length, and the neighbouring
/// pins of a fine-pitch package are boxed in and cannot take a single step.
///
/// Shrinking by 3µm puts the next row reliably outside the area. It does not affect the
/// DRC verdict (a violation is "less than"): tracks pass through grid points, so the
/// actual spacing is exactly what the rules require.
const ROW_TRIM: Nm = Nm::new(3_000);

/// The extent looked at when blocking or claiming a cell (half the side, from the cell's
/// centre). [`RouteGrid::with_touch_margin`]. Looking at the whole cell widens the
/// forbidden area by half a cell, and the tips of pins on a 0.4mm pitch fight over cells.
const TOUCH_MARGIN: Nm = Nm::new(1_000);

/// The upper limit on negotiation iterations. Only the nets that hold an overlap are
/// rerouted, so one iteration is cheap. It stops early once no overlap is left.
const MAX_ITERATIONS: usize = 2_000;

/// From how many pins of a supply net left without a via of their own they are
/// led each to the nearest via in the plane, instead of into one tree
/// ([`Terminal::joined`]).
const SEEDS_FROM: usize = 16;

/// The conditions for routing one net. **Decided by its role.**
struct RouteSpec {
    name: String,
    id: NetId,
    width: Nm,
    clearance: Nm,
    /// The copper layers it may be routed on. If empty, it cannot be routed.
    layers: Vec<CopperLayer>,
    /// The smaller, the earlier it is routed.
    priority: u8,
    /// The via's (land diameter, hole diameter).
    via: (Nm, Nm),
}

type Point = copperweft_geom::Point;
type Aabb = copperweft_geom::Aabb;
type Polygon = copperweft_geom::Polygon;

/// Makes a coordinate into a map key.
fn key(at: Point) -> (i64, i64) {
    (at.x.as_nm(), at.y.as_nm())
}

fn stroke(points: &[Point], width: Nm) -> Vec<Polygon> {
    copperweft_geom::stroke_open(points, width, copperweft_geom::CapStyle::Round)
}

fn grown(shapes: &[Polygon], by: Nm) -> Vec<Polygon> {
    if by > Nm::ZERO {
        copperweft_geom::offset(shapes, by, copperweft_geom::JoinStyle::CLEARANCE)
    } else {
        shapes.to_vec()
    }
}

fn bounds_of(shapes: &[Polygon]) -> Aabb {
    shapes
        .iter()
        .fold(Aabb::EMPTY, |all, shape| all.union(shape.aabb()))
}

fn disc(at: Point, diameter: Nm) -> Polygon {
    Polygon::new(copperweft_model::circle_contour(
        at,
        diameter / 2,
        Nm::new(2_000),
    ))
}

/// What is read from the board before routing.
struct Scene {
    /// The extent of the board. With no board outline, the extent of the copper.
    area: Aabb,
    /// Net name → pads (centre, bounding box)
    pads: BTreeMap<String, Vec<(Point, Aabb)>>,
    ids: BTreeMap<String, NetId>,
    /// Pad position → its surroundings (whether it needs an escape, and which way)
    around: BTreeMap<(i64, i64), Surroundings>,
    /// Pad position → copper island
    island: BTreeMap<(i64, i64), usize>,
    /// Net name → the main bodies of the inner-layer planes (island, fill shape)
    planes: BTreeMap<String, Vec<(usize, Vec<Polygon>)>>,
    /// Nets that are not connected yet
    unfinished: BTreeSet<String>,
    /// The board's last copper layer. With the top, the two layers that carry pads.
    bottom: CopperLayer,
    /// The layers tracks may be laid on: the top, the bottom, and every inner layer
    /// that holds no zone ([`signal_layers`]).
    signal: Vec<CopperLayer>,
}

impl Scene {
    fn gather(
        board: &Board,
        netlist: &copperweft_model::Netlist,
        stackup: &copperweft_model::Stackup,
    ) -> Option<Self> {
        let mut area = Aabb::EMPTY;
        for contour in &board.outline {
            area = area.union(contour.aabb());
        }
        for component in board.components.values() {
            if let Some(footprint) = board.footprints.get(component.footprint) {
                for pad in &footprint.pads {
                    area = area.union(pad.bounds_in_board(component.transform()));
                }
            }
        }
        if area == Aabb::EMPTY {
            return None;
        }

        // Copper islands. **A group of pads that is already connected counts as one, and
        // only islands are joined to each other.**
        //
        // **Zones on the surface layers (top, bottom) are left out of the island computation.**
        // The tracks the autorouter lays cut them, and refilling afterwards leaves the
        // cut-off pieces isolated (measured on the GND next to the antenna).
        let items = copperweft_drc::items(board, netlist, &copperweft_drc::BoardItems::default());
        let bottom = stackup.bottom();
        let surface = [CopperLayer::TOP, bottom];
        let solid: Vec<copperweft_drc::DrcItem> = items
            .iter()
            .filter(|item| {
                !(item.kind == copperweft_rules::ItemKind::Zone
                    && item.layers.iter().all(|layer| surface.contains(layer)))
            })
            .cloned()
            .collect();
        let island_of = copperweft_drc::islands(&solid);
        // **By where the pad is, not by its name alone.** A footprint may have several
        // pads of one name (the four lands of a connector's shell, the two ground
        // contacts of a USB receptacle): they are one pin of the circuit and as many
        // pieces of copper on the board, each to be joined.
        let mut pin_island: BTreeMap<(String, String), Vec<(Aabb, usize)>> = BTreeMap::new();
        for (index, item) in solid.iter().enumerate() {
            if let copperweft_drc::ItemRef::Pad { component, pad } = &item.reference
                && let Some(root) = island_of.get(&index)
            {
                pin_island
                    .entry((component.clone(), pad.clone()))
                    .or_default()
                    .push((bounds_of(&item.shape), *root));
            }
        }
        let mut planes: BTreeMap<String, Vec<(usize, Vec<Polygon>)>> = BTreeMap::new();
        for (index, item) in solid.iter().enumerate() {
            if item.kind == copperweft_rules::ItemKind::Zone
                && let (Some(net), Some(root)) = (&item.net, island_of.get(&index))
            {
                planes
                    .entry(net.clone())
                    .or_default()
                    .push((*root, item.shape.clone()));
            }
        }
        // **Keep only the main plane.** For each net, the island with the largest fill area.
        // Merely touching a cut-off piece of a zone does not count as being connected.
        for islands in planes.values_mut() {
            let mut size: BTreeMap<usize, i128> = BTreeMap::new();
            for (root, shapes) in islands.iter() {
                *size.entry(*root).or_default() +=
                    shapes.iter().map(Polygon::area_2x).sum::<i128>();
            }
            if let Some(main) = size.iter().max_by_key(|(_, s)| **s).map(|(root, _)| *root) {
                islands.retain(|(root, _)| *root == main);
            }
        }

        let mut scene = Self {
            area,
            pads: BTreeMap::new(),
            ids: BTreeMap::new(),
            around: BTreeMap::new(),
            island: BTreeMap::new(),
            planes,
            unfinished: BTreeSet::new(),
            bottom,
            signal: signal_layers(board, stackup),
        };
        for (id, net) in netlist.iter() {
            for pin in &net.pins {
                // **Pins the person has decided to connect are left alone** (DESIGN.md,
                // "Design rules": connectivity ownership). For an antenna feed point, or the
                // GND of an RF matching network (where it may connect is already decided),
                // the circuit breaks if the machine drops it to the plane with a nearby via.
                if net.connectivity_of(pin) == copperweft_model::ConnectivityOwnership::Manual {
                    continue;
                }
                let Some((_, component)) = board.component_by_reference(&pin.pin.reference) else {
                    continue;
                };
                let Some(footprint) = board.footprints.get(component.footprint) else {
                    continue;
                };
                let placement = component.transform();
                // Every pad of that name: the pin is all of them
                for pad in footprint.pads.iter().filter(|pad| pad.name == pin.pin.pad) {
                    let at = placement.apply(pad.at);
                    let bounds = pad.bounds_in_board(placement);
                    if let Some((_, root)) = pin_island
                        .get(&(component.reference.clone(), pad.name.clone()))
                        .and_then(|held| held.iter().find(|(area, _)| area.contains(at)))
                    {
                        scene.island.insert(key(at), *root);
                    }
                    scene.around.insert(
                        key(at),
                        Surroundings::of(pad, footprint, component, area.center(), stackup),
                    );
                    scene
                        .pads
                        .entry(net.name.clone())
                        .or_default()
                        .push((at, bounds));
                    scene.ids.insert(net.name.clone(), id);
                }
            }
        }
        // **A line that starts on a pad, not at a pad's position.** The start is the
        // representative point of an island of copper, and for a round through-hole pad
        // (held as a polygon) that is a micrometre off its centre. Compared for equality,
        // every net whose line started on such a pad was taken for finished: the router
        // said "nothing to route" with a terminal block still unconnected.
        scene.unfinished = copperweft_drc::ratsnest(&items)
            .into_iter()
            .filter_map(|(from, _)| {
                scene
                    .pads
                    .iter()
                    .find(|(_, pads)| pads.iter().any(|(_, bounds)| bounds.contains(from)))
                    .map(|(name, _)| name.clone())
            })
            .collect();
        Some(scene)
    }
}

/// The layers a grid can have: **the outer layers that carry pads (the top and the
/// bottom, whatever the number of layers), and every inner layer that holds no zone.**
///
/// An inner layer with a zone on it is a plane, and a track across a plane cuts it; the
/// person who poured it decided what that layer is for. An inner layer left empty is a
/// signal layer: a six-layer board with planes on L2 and L5 routes on L1, L3, L4 and
/// L6, so adding layers gives a crowded board more room.
///
/// The layer selected on screen is not used: right after drawing a zone it is the
/// zone's layer, which may not reach the SMD pads on the top. A one-layer board has
/// only the top.
fn signal_layers(board: &Board, stackup: &copperweft_model::Stackup) -> Vec<CopperLayer> {
    let bottom = stackup.bottom();
    stackup
        .copper_layers()
        .filter(|layer| {
            *layer == CopperLayer::TOP
                || *layer == bottom
                || !board.zones.values().any(|zone| zone.layers.contains(layer))
        })
        .collect()
}

/// Every layer a via's barrel passes, ends included.
fn span(from: CopperLayer, to: CopperLayer) -> Vec<CopperLayer> {
    (from.0.min(to.0)..=from.0.max(to.0))
        .map(CopperLayer)
        .collect()
}

/// The net's class (the one its role gave it; `None` if unclassified).
fn class_of(rules: &RuleSet, name: &str) -> Option<copperweft_rules::ResolvedNetClass> {
    rules
        .net_classes
        .assigned_class(name)
        .filter(|class| *class != DEFAULT_CLASS)
        .and_then(|class| rules.net_classes.resolve(class).ok())
}

/// Builds the per-net conditions from the roles. Returns (conditions, the number of nets
/// that cannot be routed because of their layer restriction).
///
/// The order is: tightest layer restriction first → priority → name.
fn route_specs(
    scene: &Scene,
    netlist: &copperweft_model::Netlist,
    rules: &RuleSet,
    policy: &RolePolicy,
    width: Nm,
    clearance: Nm,
) -> (Vec<RouteSpec>, usize) {
    let default_class = rules.net_classes.resolve(DEFAULT_CLASS).ok();
    let mut specs = Vec::new();
    let mut unroutable = 0usize;
    for (name, pads) in &scene.pads {
        if pads.len() < 2 || !scene.unfinished.contains(name) {
            continue;
        }
        let Some(id) = scene.ids.get(name).copied() else {
            continue;
        };
        let role = netlist
            .find_by_name(name)
            .map_or(NetRole::Unknown, |(_, net)| net.role);
        // Only a net whose role fixes a class uses that class's values.
        // An unclassified net is routed at the width chosen on screen (it should stay an
        // extension of the person's hand).
        let assigned = class_of(rules, name);
        let (net_width, net_clearance, allowed) = match &assigned {
            Some(class) => (
                class.track_width,
                class.clearance,
                class.allowed_layers.clone(),
            ),
            None => (width, clearance, None),
        };
        // Vias take the class's values (unclassified nets use the default class = the
        // "via diameter" and "drill diameter" on screen)
        let via = assigned
            .as_ref()
            .or(default_class.as_ref())
            .map_or((Nm::new(600_000), Nm::new(300_000)), |class| {
                (class.via_diameter, class.via_drill)
            });
        let layers: Vec<CopperLayer> = scene
            .signal
            .iter()
            .copied()
            .filter(|layer| {
                allowed
                    .as_ref()
                    .is_none_or(|allowed| allowed.contains(layer))
            })
            .collect();
        if layers.is_empty() {
            // The role says "keep off these layers". **Do not route it on our own.**
            unroutable += 1;
            continue;
        }
        specs.push(RouteSpec {
            via,
            name: name.clone(),
            id,
            width: net_width,
            clearance: net_clearance,
            layers,
            priority: policy.priority_of(role),
        });
    }
    specs.sort_by(|a, b| {
        a.layers
            .len()
            .cmp(&b.layers.len())
            .then(a.priority.cmp(&b.priority))
            .then(a.name.cmp(&b.name))
    });
    (specs, unroutable)
}

/// A set of nets routed on the same grid. **Those with the same layer restriction and
/// the same pitch.**
///
/// One grid is shared by all its nets, so "confine just this one net to the surface layer"
/// cannot be expressed in the grid. The pitch also has to follow the widest net, so a bus
/// track (0.2mm) in the same group as power (0.4mm) would be routed on the coarse grid too
/// and could not get out of fine-pitch pins.
struct Group<'a> {
    layers: Vec<CopperLayer>,
    pitch: Nm,
    /// The area the grid covers.
    area: Aabb,
    /// The origin of the grid points. Escape tips are aligned to it.
    origin: Point,
    members: Vec<&'a RouteSpec>,
}

/// `phase` is the number that shifts the grid ([`grid_phase`]). 0 means no shift.
fn groups<'a>(specs: &'a [RouteSpec], area: Aabb, phase: usize) -> Vec<Group<'a>> {
    use copperweft_autoroute::RouteGrid;
    let mut out: Vec<Group<'a>> = Vec::new();
    for spec in specs {
        let pitch = RouteGrid::required_pitch(spec.width, spec.clearance);
        match out
            .iter_mut()
            .find(|group| group.layers == spec.layers && group.pitch == pitch)
        {
            Some(group) => group.members.push(spec),
            None => {
                let half = pitch / 2;
                let (dx, dy) = match phase % 4 {
                    0 => (Nm::ZERO, Nm::ZERO),
                    1 => (half, half),
                    2 => (half, Nm::ZERO),
                    _ => (Nm::ZERO, half),
                };
                let whole = area.inflated(pitch * 4);
                let shifted = Aabb::from_corners(
                    Point::new(whole.min().x + dx, whole.min().y + dy),
                    Point::new(whole.max().x + dx, whole.max().y + dy),
                );
                out.push(Group {
                    layers: spec.layers.clone(),
                    pitch,
                    area: shifted,
                    origin: shifted.min(),
                    members: vec![spec],
                });
            }
        }
    }
    out
}

/// The number that shifts the grid. **On a board that already has machine-routed copper,
/// the grid is shifted by half a cell.**
///
/// The grid pitch (width + clearance) and the component pitch do not line up, so a grid
/// with a given origin leaves gaps it cannot pass through (at 6mil the pitch is 0.2794mm,
/// and the pins are on a 0.4mm pitch). On the same grid, accepting the proposal and
/// routing again would get stuck in the same places, however many times it is pressed.
/// The number is decided by the count of machine copper, so **the same board gives the
/// same proposal**.
fn grid_phase(board: &Board) -> usize {
    let machine = |author: Author| author == Author::AutoRoute;
    let tracks = board
        .tracks
        .values()
        .filter(|track| machine(track.provenance.author))
        .count();
    let vias = board
        .vias
        .values()
        .filter(|via| machine(via.provenance.author))
        .count();
    match tracks + vias {
        0 => 0,
        count => 1 + count % 3,
    }
}

/// What does not change during routing.
struct Context<'a> {
    board: &'a Board,
    rules: &'a RuleSet,
    scene: &'a Scene,
    /// Nets that have a zone (plane). A boxed-in pad can be dropped to it with a via.
    plane_nets: BTreeSet<NetId>,
    /// Per net, "the distance to keep from other nets" (the class's value; unclassified
    /// nets use the value on screen).
    clearance_of: BTreeMap<NetId, Nm>,
    /// The finest group's (pitch, forbidden area). **A neighbouring escape is usually in
    /// this group**, so the neckdown width is decided against it.
    finest: (Nm, Nm),
    /// Per net and via radius, where the centre of a via of the net is inside the
    /// fill of its plane ([`Context::plane_room`]).
    plane_rooms: std::cell::RefCell<PlaneRooms>,
    /// Per net and pad: the via that [`drop_supplies`] put beside the pad, before any
    /// signal was routed.
    dropped: std::cell::RefCell<Dropped>,
}

/// Per net and pad position: the stub and the via that take the pad to its plane.
type Dropped = BTreeMap<(NetId, (i64, i64)), copperweft_model::Via>;

/// Per net and via radius (nm): the area the centre of a via may stand in.
type PlaneRooms = BTreeMap<(NetId, i64), std::rc::Rc<Vec<Polygon>>>;

impl Context<'_> {
    /// The fill of the net's plane in which a whole via of `radius` fits (the fill
    /// shrunk by the radius). **Worked out once for a net**: a plane under a ball
    /// grid array has a hole for every via, and shrinking it again for each of the
    /// net's pins took longer than routing the board.
    fn plane_room(&self, spec: &RouteSpec, radius: Nm) -> std::rc::Rc<Vec<Polygon>> {
        self.plane_rooms
            .borrow_mut()
            .entry((spec.id, radius.as_nm()))
            .or_insert_with(|| {
                std::rc::Rc::new(
                    self.scene
                        .planes
                        .get(&spec.name)
                        .into_iter()
                        .flatten()
                        .flat_map(|(_, shapes)| {
                            copperweft_geom::offset(
                                shapes,
                                -radius,
                                copperweft_geom::JoinStyle::CLEARANCE,
                            )
                        })
                        .collect(),
                )
            })
            .clone()
    }
}

pub(crate) fn propose_routes(
    board: &Board,
    netlist: &copperweft_model::Netlist,
    rules: &RuleSet,
    policy: &RolePolicy,
    width: Nm,
    clearance: Nm,
) -> Result<(ChangeSet, usize), String> {
    use copperweft_autoroute::RouteGrid;

    let stackup = &board.stackup;
    let scene = Scene::gather(board, netlist, stackup).ok_or(tr!("The board is empty"))?;
    let (specs, unroutable) = route_specs(&scene, netlist, rules, policy, width, clearance);
    let mut set = ChangeSet::new(tr!("Autoroute"), Author::AutoRoute);
    if specs.is_empty() {
        return Ok((set, unroutable));
    }
    let ctx = Context {
        board,
        rules,
        scene: &scene,
        plane_nets: board.zones.values().filter_map(|zone| zone.net).collect(),
        clearance_of: scene
            .ids
            .iter()
            .map(|(name, id)| {
                (
                    *id,
                    class_of(rules, name).map_or(clearance, |class| class.clearance),
                )
            })
            .collect(),
        finest: specs
            .iter()
            .map(|spec| {
                (
                    RouteGrid::required_pitch(spec.width, spec.clearance),
                    spec.clearance + spec.width / 2,
                )
            })
            .min()
            .unwrap_or((width + clearance, clearance + width / 2)),
        plane_rooms: std::cell::RefCell::default(),
        dropped: std::cell::RefCell::default(),
    };

    // **The board's copper is held in this one list.** Copper added in this run (fanouts,
    // escapes, routed tracks, vias) goes into the same list, so later decisions always
    // see the board as it is now.
    let arrays = array_exit::find(board);
    let mut copper = board_copper(board, netlist, stackup, &arrays);
    // **No via in a surface-mount land**, the net's own included: the hole draws the
    // solder away from the joint. A land much larger than the via (the exposed pad of
    // a QFN, which is dropped to its plane through vias) is left out, as the check of
    // the same name leaves it out: from twice the via's land in both directions.
    let all_layers: Vec<CopperLayer> = stackup.copper_layers().collect();
    let largest_land = specs
        .iter()
        .map(|spec| spec.via.0)
        .max()
        .unwrap_or(Nm::ZERO);
    for component in board.components.values() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            let land = pad.bounds_in_board(placement);
            if pad.kind == copperweft_model::PadKind::Smd
                && land.width().min(land.height()) < largest_land * 2
            {
                copper.push(Copper {
                    kind: Kind::NoVia,
                    hole: None,
                    layers: all_layers.clone(),
                    shapes: vec![Polygon::new(
                        pad.outline_in_board(placement, Nm::new(2_000)),
                    )],
                    net: None,
                });
            }
        }
    }
    // The routed tracks. They are straightened at the end and then written out.
    let mut tracks: Vec<copperweft_model::Track> = Vec::new();
    let mut failed = unroutable;
    let mut emitted: Vec<Emit> = Vec::new();
    let groups = groups(&specs, scene.area, grid_phase(board));
    // The ways out of the area arrays are drawn before any grid is searched
    let arrays = array_exit::plan(&ctx, &groups, arrays, &mut copper, &mut emitted);
    // And so are the vias that take the pins of the supplies to their planes
    drop_supplies(&ctx, &groups, &arrays, &mut copper, &mut emitted);
    for group in &groups {
        failed += route_group(&ctx, group, &arrays, &mut copper, &mut tracks, &mut emitted)?;
    }
    // **Joints that a routed track passes through part-way.** Not moved when straightening.
    let mut anchors: Vec<(NetId, Point)> = Vec::new();
    for emit in &emitted {
        match emit {
            Emit::Now(Change::AddTrack { track, .. }) => {
                if let Some(net) = track.net {
                    anchors.extend(track.points.iter().map(|point| (net, *point)));
                }
            }
            Emit::Now(Change::AddVia { via, .. }) => {
                if let Some(net) = via.net {
                    anchors.push((net, via.at));
                }
            }
            _ => {}
        }
    }
    for (name, pads) in &scene.pads {
        if let Some(net) = scene.ids.get(name) {
            anchors.extend(pads.iter().map(|(at, _)| (*net, *at)));
        }
    }
    for track in board.tracks.values() {
        if let Some(net) = track.net {
            anchors.extend(track.points.iter().map(|point| (net, *point)));
        }
    }
    for via in board.vias.values() {
        if let Some(net) = via.net {
            anchors.push((net, via.at));
        }
    }
    straighten(&ctx, &mut tracks, &mut copper, &anchors);
    for emit in emitted {
        set.push(match emit {
            Emit::Now(change) => change,
            // **Do not emit zero-length tracks.** A path that only changes layer right on
            // top of a via becomes a track of two identical points (straightening merges
            // them into one). It adds no copper and only trips the checks
            Emit::Track(index) if tracks[index].points.len() < 2 => continue,
            Emit::Track(index) => Change::add_track(tracks[index].clone()),
        });
    }
    Ok((set, failed))
}

/// Puts the via beside every pin of a supply that its plane has not reached, **before
/// any signal is routed**.
///
/// Taken net by net as the groups come up, the supplies came after the signals of the
/// groups before them, and on a dense board the place beside a decoupling capacitor
/// was by then under a signal's track: the pin was left to the search, on the
/// surface, across the board. A via beside the pad is the one thing these pins
/// need, and nothing else can stand in for it, so they take their places first —
/// as the balls of an area array do ([`array_exit::plan`]).
fn drop_supplies(
    ctx: &Context<'_>,
    groups: &[Group<'_>],
    arrays: &array_exit::Arrays,
    copper: &mut Vec<Copper>,
    emitted: &mut Vec<Emit>,
) {
    for group in groups {
        for spec in &group.members {
            if !ctx.plane_nets.contains(&spec.id) {
                continue;
            }
            let Some(pads) = ctx.scene.pads.get(&spec.name) else {
                continue;
            };
            let plane_roots: BTreeSet<usize> = ctx
                .scene
                .planes
                .get(&spec.name)
                .into_iter()
                .flatten()
                .map(|(root, _)| *root)
                .collect();
            for (at, bounds) in pads {
                let around = ctx.scene.around.get(&key(*at));
                let Some(on) = around
                    .and_then(|around| around.layers.iter().find(|l| group.layers.contains(l)))
                    .copied()
                else {
                    continue;
                };
                // A centre pad takes its via inside itself, and a ball has its own
                // way out: both are decided elsewhere
                let central = around.is_some_and(|around| around.is_central(*bounds))
                    && bounds.width().min(bounds.height()) >= spec.via.0 * 2;
                let on_plane = ctx
                    .scene
                    .island
                    .get(&key(*at))
                    .is_some_and(|root| plane_roots.contains(root));
                if central || on_plane || arrays.is_ball(*at) {
                    continue;
                }
                let Some((stub, via)) = fanout(ctx, group, spec, *at, *bounds, on, copper) else {
                    continue;
                };
                copper.extend(fanout_copper(&stub, &via, spec.id));
                emitted.push(Emit::Now(Change::add_track(stub)));
                emitted.push(Emit::Now(Change::add_via(via.clone())));
                ctx.dropped.borrow_mut().insert((spec.id, key(*at)), via);
            }
        }
    }
}

/// The upper limit on how many times stranded nets are moved to the front and rerouted.
const REORDER_ROUNDS: usize = 4;

/// A change to list in the proposal. **Listed in the order decided** (this becomes the
/// order of the proposal the person sees). Routed tracks are straightened at the end
/// before being written out, so they are held by index.
enum Emit {
    Now(Change),
    Track(usize),
}

/// Routes one group. Returns the number of nets that could not be routed.
fn route_group(
    ctx: &Context<'_>,
    group: &Group<'_>,
    arrays: &array_exit::Arrays,
    copper: &mut Vec<Copper>,
    tracks: &mut Vec<copperweft_model::Track>,
    emitted: &mut Vec<Emit>,
) -> Result<usize, String> {
    use copperweft_autoroute::{
        AutoRouteOptions, AutoRouter, LayerPlan, NetToRoute, Preferred, RouteCost, RouteGrid,
    };

    let mut failed = 0usize;
    let mut requests: Vec<NetToRoute> = Vec::new();
    // Short tracks that lead out of fine-pitch pads. Written out only for the nets that
    // were routed.
    let mut stubs: BTreeMap<NetId, Vec<copperweft_model::Track>> = BTreeMap::new();
    for spec in &group.members {
        match plan_net(ctx, group, spec, arrays, copper, emitted) {
            Planned::Connected => {}
            Planned::Unreachable => {
                if std::env::var_os("CW_ROUTE_WHY").is_some() {
                    eprintln!(
                        "cannot route {}: a pad is not on this group's layers",
                        spec.name
                    );
                }
                failed += 1;
            }
            Planned::Route { terminals, escapes } => {
                if std::env::var_os("CW_ROUTE_TRACE").is_some() && terminals.len() > 8 {
                    eprintln!(
                        "  {}: {} places left for the search to join",
                        spec.name,
                        terminals.len()
                    );
                }
                stubs.insert(spec.id, escapes);
                // A new via stays the fab's distance from the holes the net has
                let least = ctx.rules.fab.min_hole_to_hole;
                let holes = copper
                    .iter()
                    .filter(|item| item.net == Some(spec.id))
                    .filter_map(|item| item.hole)
                    .map(|(at, drill)| (at, (drill + spec.via.1) / 2 + least))
                    .collect();
                requests.push(
                    NetToRoute::new(spec.id, terminals, spec.width)
                        .with_clearance(spec.clearance)
                        .with_holes(holes),
                );
            }
        }
    }
    // Escapes are put back in as tracks for the nets that were routed (not kept otherwise)
    copper.retain(|item| item.kind != Kind::Escape);
    if requests.is_empty() {
        return Ok(failed);
    }

    let plans: Vec<LayerPlan> = group
        .layers
        .iter()
        .enumerate()
        .map(|(index, layer)| {
            let preferred = if index % 2 == 0 {
                Preferred::Horizontal
            } else {
                Preferred::Vertical
            };
            LayerPlan::new(*layer, preferred)
        })
        .collect();
    let mut grid = RouteGrid::covering(group.area, group.pitch, plans)
        .map_err(|why| grid_refusal(&why))?
        // **Only the surroundings of a cell's centre are blocked or claimed.** See
        // [`TOUCH_MARGIN`] for why.
        .with_touch_margin(TOUCH_MARGIN);
    // Within a group the pitch is the same. The distance kept from obstacles follows the
    // widest net.
    let widest = group
        .members
        .iter()
        .map(|s| s.width)
        .max()
        .unwrap_or(Nm::ZERO);
    let widest_clearance = group
        .members
        .iter()
        .map(|s| s.clearance)
        .max()
        .unwrap_or(Nm::ZERO);
    let keep_away = widest_clearance + widest / 2 - ROW_TRIM;
    let own = fill_grid(
        ctx,
        group,
        &mut grid,
        copper,
        &requests,
        widest,
        widest_clearance,
    );

    // Where a via may go is decided by the size of the via actually placed
    // (with the default 0.45mm land, a 0.6mm via gets too close to its neighbour).
    let via_keepout = group
        .members
        .iter()
        .map(|spec| spec.via.0 / 2 + spec.clearance + spec.width / 2)
        .max()
        .unwrap_or(AutoRouteOptions::default().via_keepout);
    let hole_spacing = group
        .members
        .iter()
        .map(|spec| spec.via.1)
        .max()
        .unwrap_or(Nm::ZERO)
        + ctx.rules.fab.min_hole_to_hole;
    // Decide the order and route. Copper of the same net is claimed under its index in
    // that order (the autorouter uses the order of the requests as the net numbers).
    let route_in = |order: &[NetToRoute]| {
        let mut grid = grid.clone();
        for (layer, net, shapes) in &own {
            let Some(id) = order.iter().position(|request| request.net == *net) else {
                continue;
            };
            let id = u32::try_from(id).unwrap_or(u32::MAX);
            grid.own_copper(
                *layer,
                &copperweft_autoroute::Forbidden::new(shapes.clone()),
                id,
            );
            grid.claim_copper(
                *layer,
                &copperweft_autoroute::Forbidden::new(grown(shapes, keep_away)),
                id,
            );
        }
        AutoRouter::new(grid, RouteCost::for_pitch(group.pitch))
            .with_options(AutoRouteOptions {
                via_keepout,
                hole_spacing,
                max_iterations: MAX_ITERATIONS,
            })
            .route(order)
    };
    let mut report = route_in(&requests);
    // **Reroute the stranded nets first.** In a congested area, the tracks routed first
    // fan out across the exits of the later nets (a bus between two fine-pitch parts).
    // Move the nets that failed to the front, route again, and take whichever has fewer
    // failures.
    // **Repeat while the count goes down.** A net moved to the front can block another
    // net, and one reordering does not settle it.
    let mut order = requests.clone();
    for _ in 0..REORDER_ROUNDS {
        // **Only for what the order can change.** A pin that cannot be reached is
        // walled in by the obstacles, whichever net goes first; routing the group
        // again for it takes as long as the first time and ends the same
        if !report
            .failed
            .iter()
            .any(|(_, why)| matches!(why, copperweft_autoroute::NetFailure::Congested { .. }))
        {
            break;
        }
        let stuck: BTreeSet<NetId> = report.failed.iter().map(|(net, _)| *net).collect();
        let (first, rest): (Vec<NetToRoute>, Vec<NetToRoute>) = order
            .iter()
            .cloned()
            .partition(|request| stuck.contains(&request.net));
        order = first.into_iter().chain(rest).collect();
        let again = route_in(&order);
        if again.failed.len() >= report.failed.len() {
            break;
        }
        report = again;
    }

    // Why nets could not be routed. Printed only when `CW_ROUTE_WHY` is set (for
    // investigating the router)
    if std::env::var_os("CW_ROUTE_WHY").is_some() {
        for (net, why) in &report.failed {
            let name = group
                .members
                .iter()
                .find(|spec| spec.id == *net)
                .map_or("?", |spec| spec.name.as_str());
            eprintln!("cannot route {name}: {why}");
            if let copperweft_autoroute::NetFailure::TerminalBlocked { at } = why {
                for (index, layer) in group.layers.iter().enumerate() {
                    if let Some(node) = grid.nearest(*at, index) {
                        eprintln!(
                            "    {layer:?} cell {:?}: {}",
                            grid.position(node),
                            if grid.is_blocked(node) {
                                "blocked by an obstacle"
                            } else {
                                "free (claimed by another pin's area)"
                            }
                        );
                    }
                }
            }
            if let copperweft_autoroute::NetFailure::TerminalBlocked { at } = why
                && let Some(around) = ctx.scene.around.get(&key(*at))
            {
                eprintln!(
                    "    pad gap {} / pitch {} / component extent {}×{} / {} escapes",
                    around.gap,
                    around.spacing,
                    around.extent.width(),
                    around.extent.height(),
                    stubs.get(net).map_or(0, Vec::len)
                );
            }
        }
    }
    // Stubs are added only to the nets that have a path. A net of which one part could
    // not be reached is among them: what was joined is kept (and the net is still
    // counted as not routed); the stub of the pin left out is a dead end, which tidying
    // takes away.
    for routed in &report.routed {
        // The shape of an escape has a meaning (straight out of the pad, then over to a
        // grid point). It is not straightened
        for stub in stubs.remove(&routed.net).unwrap_or_default() {
            copper.push(Copper {
                kind: Kind::Track,
                hole: None,
                layers: vec![stub.layer],
                shapes: stroke(&stub.points, stub.width),
                net: Some(routed.net),
            });
            emitted.push(Emit::Now(Change::add_track(stub)));
        }
        for track in &routed.tracks {
            let track = machine_track(track.points.clone(), track.width, track.layer, routed.net);
            copper.push(Copper {
                kind: Kind::Routed(tracks.len()),
                hole: None,
                layers: vec![track.layer],
                shapes: stroke(&track.points, track.width),
                net: Some(routed.net),
            });
            emitted.push(Emit::Track(tracks.len()));
            tracks.push(track);
        }
        let (diameter, drill) = group
            .members
            .iter()
            .find(|spec| spec.id == routed.net)
            .map_or((Nm::new(600_000), Nm::new(300_000)), |spec| spec.via);
        // **Every via goes through the whole board**, whichever two layers the path changed
        // between: the hole is drilled from top to bottom (the drill file says so), so its
        // land is on every layer, the planes it passes included.
        let bottom = ctx.scene.bottom;
        for via in &routed.vias {
            copper.push(Copper {
                kind: Kind::Via,
                hole: Some((via.at, drill)),
                layers: span(CopperLayer::TOP, bottom),
                shapes: vec![disc(via.at, diameter)],
                net: Some(routed.net),
            });
            let mut made =
                copperweft_model::Via::new(via.at, diameter, drill, CopperLayer::TOP, bottom);
            made.net = Some(routed.net);
            made.provenance.author = Author::AutoRoute;
            emitted.push(Emit::Now(Change::add_via(made)));
        }
    }
    Ok(failed + report.failed.len())
}

/// How one net's terminals were decided.
enum Planned {
    /// Already connected (by a zone, existing tracks, or a fanout). There is nothing to
    /// route.
    Connected,
    /// A pad is not on this group's layers. **Do not settle for a partial connection.**
    Unreachable,
    Route {
        terminals: Vec<copperweft_autoroute::Terminal>,
        /// Short tracks that lead out of fine-pitch pads
        escapes: Vec<copperweft_model::Track>,
    },
}

/// Decides one net's terminals. A pad that can be dropped to a plane is dealt with here
/// by adding a via.
fn plan_net(
    ctx: &Context<'_>,
    group: &Group<'_>,
    spec: &RouteSpec,
    arrays: &array_exit::Arrays,
    copper: &mut Vec<Copper>,
    emitted: &mut Vec<Emit>,
) -> Planned {
    use copperweft_autoroute::Terminal;
    let Some(pads) = ctx.scene.pads.get(&spec.name) else {
        return Planned::Connected;
    };
    let keep = spec.clearance + spec.width / 2 - ROW_TRIM;
    let on_plane_net = ctx.plane_nets.contains(&spec.id);
    let plane_roots: BTreeSet<usize> = ctx
        .scene
        .planes
        .get(&spec.name)
        .into_iter()
        .flatten()
        .map(|(root, _)| *root)
        .collect();
    let bottom = ctx.scene.bottom;
    let has_bottom = bottom != CopperLayer::TOP && group.layers.contains(&bottom);
    let land_of = |at: Point, diameter: Nm| {
        let half = diameter / 2;
        Aabb::from_corners(
            Point::new(at.x - half, at.y - half),
            Point::new(at.x + half, at.y + half),
        )
    };

    let mut terminals: Vec<Terminal> = Vec::new();
    let mut escapes: Vec<copperweft_model::Track> = Vec::new();
    let mut unreachable = false;
    // Islands that already have a representative. The second and later pads of the same
    // island do not become terminals
    let mut represented: BTreeSet<usize> = BTreeSet::new();
    // The plane side's representative (it becomes a terminal only if some pad was left
    // unconnected), and whether it is the pad itself (the back side of a via has more room
    // around it, so that is preferred)
    let mut anchor: Option<(Terminal, bool)> = None;
    let mut plane_joined = false;
    // **Every place that stands in the plane already**: the vias dropped beside the
    // pins, and the pads the plane or a track has reached. A pin that found no room
    // for a via of its own is led to the nearest of them
    // ([`Terminal::joined`]), not made into one tree with all the others like it.
    //
    // **Each with the piece of the plane it stands in.** A pour on a signal layer is
    // in pieces, and a via in one piece is not joined to a via in another: only the
    // places of the piece that holds the most of them are taken as joined.
    let mut seeds: Vec<(Terminal, Vec<usize>)> = Vec::new();
    let pieces_at = |at: Point| -> Vec<usize> {
        ctx.scene
            .planes
            .get(&spec.name)
            .into_iter()
            .flatten()
            .filter(|(_, shapes)| {
                shapes.iter().any(|shape| {
                    shape.aabb().contains(at)
                        && shape.contains_point(at) != copperweft_geom::Containment::Outside
                })
            })
            .map(|(root, _)| *root)
            .collect()
    };
    let seed_via =
        |seeds: &mut Vec<(Terminal, Vec<usize>)>, via: Point, diameter: Nm, on: CopperLayer| {
            // **A point, with no room asked around it.** The via's land is on the grid as
            // the net's copper already; a terminal the size of the land would claim the
            // clearance around it a second time, and where that meets the room of a
            // neighbouring pad the cells go to neither, the pad's way out among them.
            let _ = diameter;
            let point = Aabb::from_point(via);
            let pieces = pieces_at(via);
            seeds.push((
                Terminal::new(via, on, point, Nm::ZERO).joined(),
                pieces.clone(),
            ));
            if has_bottom && bottom != on {
                seeds.push((Terminal::new(via, bottom, point, Nm::ZERO).joined(), pieces));
            }
        };
    for (at, bounds) in pads {
        let around = ctx.scene.around.get(&key(*at));
        // **Connect on a layer where the pad has copper.** Waiting on the top for the SMD
        // pad of a bottom-side component never reaches it.
        let Some(on) = around
            .and_then(|around| around.layers.iter().find(|l| group.layers.contains(l)))
            .copied()
        else {
            // Not on this group's layers (RF confined to the top but the component is on
            // the bottom, and so on)
            unreachable = true;
            continue;
        };
        // **A boxed-in centre pad is dropped to the plane with a via inside the pad.**
        // The thermal pad of a QFN is surrounded by pins on all four sides and cannot get
        // out on the surface layer.
        //
        // **Only in a pad that can take the hole**: at least twice the via's land in
        // both directions, which is where the check stops calling it a via in a land.
        // A narrower centre pad (the 0.2mm strip under a USON) is led out past its
        // end like any other pin.
        if on_plane_net
            && around.is_some_and(|around| around.is_central(*bounds))
            && bounds.width().min(bounds.height()) >= spec.via.0 * 2
        {
            // **Do not add one to a pad that has already been dropped.** Otherwise
            // routing again after accepting stacks vias in the same place.
            let already = copper.iter().any(|item| {
                item.kind == Kind::Via
                    && item.net == Some(spec.id)
                    && item.shapes.iter().any(|shape| {
                        shape.contains_point(*at) != copperweft_geom::Containment::Outside
                    })
            });
            if already {
                plane_joined = true;
                seed_via(&mut seeds, *at, spec.via.0, on);
                if anchor.is_none() && has_bottom {
                    let land = land_of(*at, spec.via.0);
                    anchor = Some((Terminal::new(*at, bottom, land, keep), false));
                }
                continue;
            }
            let (diameter, drill) = spec.via;
            let mut via =
                copperweft_model::Via::new(*at, diameter, drill, CopperLayer::TOP, bottom);
            via.net = Some(spec.id);
            via.provenance.author = Author::AutoRoute;
            emitted.push(Emit::Now(Change::add_via(via)));
            // **A via goes through every layer.** On the inner layers and the bottom it
            // shows as this net's copper
            copper.push(Copper {
                kind: Kind::Via,
                hole: Some((*at, drill)),
                layers: span(CopperLayer::TOP, bottom),
                shapes: vec![disc(*at, diameter)],
                net: Some(spec.id),
            });
            plane_joined = true;
            seed_via(&mut seeds, *at, diameter, on);
            if anchor.is_none() && has_bottom {
                // The back side of the via is not boxed in
                let land = land_of(*at, diameter);
                anchor = Some((Terminal::new(*at, bottom, land, keep), false));
            }
            continue;
        }
        if on_plane_net {
            // **Nothing is added to a pad that is already connected to the plane.**
            let on_plane = ctx
                .scene
                .island
                .get(&key(*at))
                .is_some_and(|root| plane_roots.contains(root));
            // **If it is not connected, drop it to the plane with a via just outside
            // (fanout).** A thick power tree on the top becomes a wall across the paths of
            // the signals.
            // A ball of an area array has its via already ([`array_exit`])
            let ball_via = match arrays.exit(*at) {
                Some(array_exit::Exit::Plane { via, diameter }) => Some((*via, *diameter)),
                _ => None,
            };
            let before = ctx.dropped.borrow().get(&(spec.id, key(*at))).cloned();
            let dropped =
                if on_plane || ball_via.is_some() || before.is_some() || arrays.is_ball(*at) {
                    None
                } else {
                    fanout(ctx, group, spec, *at, *bounds, on, copper)
                };
            if std::env::var_os("CW_ROUTE_TRACE").is_some()
                && !on_plane
                && ball_via.is_none()
                && before.is_none()
                && dropped.is_none()
            {
                eprintln!(
                    "  {}: no via to the plane beside the pad at {:?} (ball {})",
                    spec.name,
                    at,
                    arrays.is_ball(*at)
                );
            }
            let ball_via = ball_via.or(before.map(|via| (via.at, via.diameter)));
            if let Some((via, diameter)) = ball_via {
                plane_joined = true;
                seed_via(&mut seeds, via, diameter, on);
                if has_bottom && anchor.as_ref().is_none_or(|(_, is_pad)| *is_pad) {
                    let land = land_of(via, diameter);
                    anchor = Some((Terminal::new(via, bottom, land, keep), false));
                }
                if anchor.is_none() {
                    anchor = Some((Terminal::new(*at, on, *bounds, keep), true));
                }
                continue;
            }
            if on_plane || dropped.is_some() {
                plane_joined = true;
                if let Some((stub, via)) = dropped {
                    seed_via(&mut seeds, via.at, via.diameter, on);
                    if has_bottom && anchor.as_ref().is_none_or(|(_, is_pad)| *is_pad) {
                        let land = land_of(via.at, via.diameter);
                        anchor = Some((Terminal::new(via.at, bottom, land, keep), false));
                    }
                    copper.extend(fanout_copper(&stub, &via, spec.id));
                    emitted.push(Emit::Now(Change::add_track(stub)));
                    emitted.push(Emit::Now(Change::add_via(via)));
                }
                if anchor.is_none() {
                    anchor = Some((Terminal::new(*at, on, *bounds, keep), true));
                }
                continue;
            }
        }
        // **Only one pad of an island becomes a terminal.** Dutifully joining pads that a
        // zone or existing tracks already connect blocks the paths of other signals.
        if let Some(root) = ctx.scene.island.get(&key(*at))
            && !represented.insert(*root)
        {
            continue;
        }
        // **A ball of an area array is entered at the end of its way out**
        // ([`array_exit`]), on the layer that way ends on.
        if let Some(array_exit::Exit::Signal { tip, layer, shape }) = arrays.exit(*at)
            && group.layers.contains(layer)
        {
            let keepout = grown(shape, keep);
            terminals.push(
                Terminal::new(*tip, *layer, *bounds, keep).with_copper(shape.clone(), keepout),
            );
            continue;
        }
        // **Or at the via beside it**, when that is all the way out it has: on the
        // top and on the bottom, one place for the search.
        if let Some(array_exit::Exit::Via { via, diameter }) = arrays.exit(*at) {
            let land = land_of(*via, *diameter);
            let shape = vec![disc(*via, *diameter)];
            let keepout = grown(&shape, keep);
            for layer in [Some(on), has_bottom.then_some(bottom)]
                .into_iter()
                .flatten()
                .filter(|layer| group.layers.contains(layer))
            {
                terminals.push(
                    Terminal::new(*via, layer, land, keep)
                        .with_copper(shape.clone(), keepout.clone()),
                );
            }
            continue;
        }
        let escape = if arrays.is_ball(*at) {
            None
        } else {
            escape(ctx, group, spec, *at, *bounds, on, copper)
        };
        match escape {
            Some(escape) => {
                let line = stroke(&escape.path, escape.width);
                let mut shape = line.clone();
                shape.push(Polygon::new(copperweft_geom::Contour::from_aabb(*bounds)));
                let keepout = grown(&shape, keep);
                terminals
                    .push(Terminal::new(escape.tip, on, *bounds, keep).with_copper(shape, keepout));
                // So that escapes and fanouts decided later avoid this escape
                copper.push(Copper {
                    kind: Kind::Escape,
                    hole: None,
                    layers: vec![on],
                    shapes: line,
                    net: Some(spec.id),
                });
                escapes.push(machine_track(escape.path, escape.width, on, spec.id));
            }
            None => terminals.push(Terminal::new(*at, on, *bounds, keep)),
        }
    }
    // If pads that did not reach the plane are left, connect them to the plane side's
    // representative
    if plane_joined && !terminals.is_empty() {
        let mut held: BTreeMap<usize, usize> = BTreeMap::new();
        for piece in seeds.iter().flat_map(|(_, pieces)| pieces) {
            *held.entry(*piece).or_default() += 1;
        }
        // The piece with the most places; of two with as many, the first
        let main = held
            .iter()
            .max_by_key(|(piece, count)| (**count, std::cmp::Reverse(**piece)))
            .map(|(piece, _)| *piece);
        let joined: Vec<Terminal> = seeds
            .into_iter()
            .filter(|(_, pieces)| main.is_some_and(|main| pieces.contains(&main)))
            .map(|(terminal, _)| terminal)
            .collect();
        // **Only where the pins left are many.** A handful is joined into one tree
        // with one of the vias, as it always was: the tree's tracks cross the board
        // and are what reaches a pin boxed in on its own layer, which a short track
        // to the nearest via does not always do. Past that number the tree is what
        // does not get laid: the hundred capacitors of a supply net under a
        // connector contend with every signal on the way.
        if joined.is_empty() || terminals.len() < SEEDS_FROM {
            terminals.extend(anchor.map(|(anchor, _)| anchor));
        } else {
            terminals.extend(joined);
        }
    }
    if terminals.len() < 2 {
        Planned::Connected
    } else if unreachable {
        Planned::Unreachable
    } else {
        Planned::Route { terminals, escapes }
    }
}

/// Decides the track that leads out of a fine-pitch pad **by looking at the copper around
/// it**. Outward first, then the two sideways directions. If all of them collide, `None`
/// (the search then starts from the pad as usual).
///
/// Routed outward without looking, tightly packed 0201 chip components (their gap is
/// 0.24mm, so they qualify) get tracks that run into the neighbouring component's pad;
/// the tip is blocked and the net cannot be routed.
fn escape(
    ctx: &Context<'_>,
    group: &Group<'_>,
    spec: &RouteSpec,
    at: Point,
    bounds: Aabb,
    on: CopperLayer,
    copper: &[Copper],
) -> Option<Escape> {
    let around = ctx.scene.around.get(&key(at))?;
    let outward = around.outward(at, bounds);
    // **The escape stays inside the board.** On a component near the edge, a tip extended
    // outward would cross the board outline, and nothing can be routed from there.
    let inside: Option<Polygon> = ctx.board.outline.first().and_then(|outline| {
        copperweft_geom::offset(
            &[Polygon::new(outline.clone())],
            Nm::ZERO - (ctx.rules.fab.min_edge_clearance + spec.width / 2 + EDGE_SLACK),
            copperweft_geom::JoinStyle::CLEARANCE,
        )
        .into_iter()
        .max_by_key(Polygon::area_2x)
    });
    // **Past the vias that stand in the pin's lane.** The supply pins of the row have
    // their vias already, a little way out; a pin between two of them that stops
    // short of the vias ends in a pocket — a land on either side, and no grid point in
    // the gap between them. How far out the farthest of those lands reaches
    // (measured from the pad, along the way out)
    let along = |point: Point| (point.x - at.x) * outward.0 + (point.y - at.y) * outward.1;
    // (a pad with no neighbour has no spacing: any figure will do for it)
    let lane = around.spacing.min(ESCAPE_LANE_REACH) * 2;
    let behind = ESCAPE_LANE_REACH + Nm::new(1_500_000);
    let lands: Option<Nm> = copper
        .iter()
        .filter(|item| {
            item.kind == Kind::Via && item.net != Some(spec.id) && item.layers.contains(&on)
        })
        .filter_map(|item| {
            let (centre, _) = item.hole?;
            let across = ((centre.x - at.x) * outward.1 - (centre.y - at.y) * outward.0).abs();
            let out = along(centre);
            (out > Nm::ZERO && out <= behind && across <= lane)
                .then(|| out + bounds_of(&item.shapes).width() / 2)
        })
        .max();
    let longer = |escape: &Escape| -> Option<Escape> {
        let target = lands? + spec.clearance + spec.width;
        let reached = along(escape.tip);
        // Only a way out that goes outward, at the full width (a narrowed one is a
        // neck-down, and has a longest length)
        if reached <= Nm::ZERO || target <= reached || escape.width < spec.width {
            return None;
        }
        let (gap, pitch) = ((target - reached).as_nm(), group.pitch.as_nm());
        let steps = (gap + pitch - 1) / pitch;
        let end = Point::new(
            escape.tip.x + group.pitch * steps * outward.0,
            escape.tip.y + group.pitch * steps * outward.1,
        );
        let mut path = escape.path.clone();
        path.push(end);
        Some(Escape {
            path,
            tip: end,
            width: escape.width,
        })
    };
    [outward, (outward.1, outward.0), (-outward.1, -outward.0)]
        .into_iter()
        .filter_map(|direction| {
            escape_for(
                at,
                bounds,
                around,
                spec,
                (group.pitch, group.origin),
                ctx.finest,
                (ctx.rules.neckdown_length, ctx.rules.fab.min_track_width),
                direction,
            )
        })
        // **Each way out is also tried with its tip on the grid point on the other side.**
        // The tip goes over to the nearest grid point, and that can be towards a neighbour
        // whose net asks for a wider clearance (a switch node at 0.2mm: the tip ended
        // 0.149mm from its escape). The grid point one pitch the other way is as good a
        // place to route on from.
        .flat_map(|escape| {
            let other = other_side(&escape, group.pitch);
            std::iter::once(escape).chain(other)
        })
        // The longer one first, where there is something to get past
        .flat_map(|escape| longer(&escape).into_iter().chain(std::iter::once(escape)))
        .filter(|escape| {
            inside.as_ref().is_none_or(|inside| {
                escape.path.iter().all(|point| {
                    inside.contains_point(*point) != copperweft_geom::Containment::Outside
                })
            })
        })
        .find(|escape| {
            path_is_clear(
                copper,
                &escape.path,
                escape.width,
                // No margin is added. Aligned to the grid, the tips of neighbouring pins'
                // escapes sit at exactly the minimum spacing (0.4mm pitch, 0.254mm grid).
                // Loosen it only by the polygon approximation error
                spec.clearance - Nm::new(5_000),
                // The larger of the two nets' clearances is what has to be kept
                Some((&ctx.clearance_of, Nm::new(-5_000))),
                spec.id,
                on,
                false,
            )
        })
}

/// The same escape with its tip on the grid point on the other side of the way out.
/// `None` when the way out already ends on a grid point (there is no step sideways).
fn other_side(escape: &Escape, pitch: Nm) -> Option<Escape> {
    let [.., out, tip] = escape.path.as_slice() else {
        return None;
    };
    let (dx, dy) = (tip.x - out.x, tip.y - out.y);
    let moved = if dx != Nm::ZERO && dy == Nm::ZERO {
        Point::new(tip.x - pitch * dx.as_nm().signum(), tip.y)
    } else if dy != Nm::ZERO && dx == Nm::ZERO {
        Point::new(tip.x, tip.y - pitch * dy.as_nm().signum())
    } else {
        return None;
    };
    let mut path = escape.path.clone();
    *path.last_mut()? = moved;
    Some(Escape {
        path,
        tip: moved,
        width: escape.width,
    })
}

/// Copies the board's copper onto the grid. Returns the copper of the nets being routed
/// (layer index, net, shape).
///
/// There is one rule:
/// - a pad handed over as a terminal is claimed by the terminal on that layer (nothing is
///   done here)
/// - **copper of a net being routed** is claimed as that net's. As an obstacle, it would
///   stop a connection to a pad beside a track the person routed part-way. Claimed, other
///   nets avoid it as before
/// - **everything else is an obstacle.** It is avoided by the wider of the two distances,
///   the routed net's and the other's
fn fill_grid(
    ctx: &Context<'_>,
    group: &Group<'_>,
    grid: &mut copperweft_autoroute::RouteGrid,
    copper: &[Copper],
    requests: &[copperweft_autoroute::NetToRoute],
    widest: Nm,
    widest_clearance: Nm,
) -> Vec<(usize, NetId, Vec<Polygon>)> {
    let keep_away = widest_clearance + widest / 2 - ROW_TRIM;
    // Where a track's centre may be: the board outline shrunk by (distance from the edge +
    // half the width). The grid is a little larger than the outline, so unless this is
    // blocked, tracks go around over the edge.
    let inside: Option<Polygon> = ctx.board.outline.first().and_then(|outline| {
        copperweft_geom::offset(
            &[Polygon::new(outline.clone())],
            Nm::ZERO - (ctx.rules.fab.min_edge_clearance + widest / 2 + EDGE_SLACK),
            copperweft_geom::JoinStyle::CLEARANCE,
        )
        .into_iter()
        .max_by_key(Polygon::area_2x)
    });
    let request_of =
        |net: Option<NetId>| net.and_then(|net| requests.iter().find(|request| request.net == net));
    let mut own = Vec::new();
    for (index, layer) in group.layers.iter().enumerate() {
        let mut blocked: Vec<Polygon> = Vec::new();
        // No-track areas. **They are not copper, so no clearance is taken**: it is enough
        // that the track does not enter. Avoided at the same distance as copper, they
        // would block even the cell of a pad just outside their edge (a capacitor beside
        // an antenna keepout), and the terminal would come out as "blocked".
        let mut forbidden: Vec<Polygon> = Vec::new();
        let mut mine: BTreeMap<NetId, Vec<Polygon>> = BTreeMap::new();
        if index == 0 {
            // Where no via may be centred: those areas, grown by the largest land
            let land = group
                .members
                .iter()
                .map(|spec| spec.via.0 / 2)
                .max()
                .unwrap_or(Nm::ZERO);
            let no_via: Vec<Polygon> = copper
                .iter()
                .filter(|item| item.kind == Kind::NoVia)
                .flat_map(|item| grown(&item.shapes, land))
                .collect();
            grid.forbid_vias(&copperweft_autoroute::Forbidden::new(no_via));
        }
        for item in copper.iter().filter(|item| item.layers.contains(layer)) {
            // A margin is added to round edges (see [`ROUND_MARGIN`] for why)
            let shapes = match item.kind {
                Kind::Lane | Kind::NoVia | Kind::Escape => continue,
                Kind::NoTrack => {
                    forbidden.extend(item.shapes.iter().cloned());
                    continue;
                }
                Kind::Via => grown(&item.shapes, ROUND_MARGIN),
                // **Pads are not on the grid.** The forbidden area is shrunk ([`ROW_TRIM`])
                // because tracks through grid points line up exactly as the rules require,
                // and that does not hold for the edge of a pad. Left shrunk, a track
                // passing beside a pad falls short of the clearance by a few µm wherever
                // the pad rows do not line up with the pitch
                Kind::Pad(_) => grown(&item.shapes, ROW_TRIM + TOUCH_MARGIN * 2),
                _ => item.shapes.clone(),
            };
            match request_of(item.net) {
                Some(request) => {
                    let is_terminal = matches!(item.kind, Kind::Pad(bounds) if request
                        .terminals
                        .iter()
                        .any(|terminal| terminal.layer == *layer && terminal.pad == bounds));
                    if !is_terminal {
                        mine.entry(request.net).or_default().extend(shapes);
                    }
                }
                None => {
                    let extra = item
                        .net
                        .and_then(|net| ctx.clearance_of.get(&net))
                        .map_or(Nm::ZERO, |theirs| *theirs - widest_clearance);
                    blocked.extend(grown(&shapes, extra));
                }
            }
        }
        if !blocked.is_empty() {
            grid.block_from(
                index,
                &copperweft_autoroute::Forbidden::new(grown(&blocked, keep_away)),
            );
        }
        if !forbidden.is_empty() {
            grid.block_from(
                index,
                &copperweft_autoroute::Forbidden::new(grown(&forbidden, widest / 2 + EDGE_SLACK)),
            );
        }
        if let Some(inside) = &inside {
            let base = index * grid.cols() * grid.rows();
            for node in base..base + grid.cols() * grid.rows() {
                if !grid.is_blocked(node)
                    && inside.contains_point(grid.position(node))
                        == copperweft_geom::Containment::Outside
                {
                    grid.block_node(node);
                }
            }
        }
        own.extend(mine.into_iter().map(|(net, shapes)| (index, net, shapes)));
    }
    own
}

/// The margin added when straightening (for the polygon approximation error).
const STRAIGHTEN_SLACK: Nm = Nm::new(5_000);

/// The ways to join two points **with 0°, 45° and 90° segments only** (`from` is not
/// included).
///
/// If they can be joined directly, vertically, horizontally or at 45°, one segment.
/// Otherwise two segments, "a 45° diagonal and a vertical or horizontal", in the two
/// possible orders. No segment at an odd angle is made.
fn doglegs(from: Point, to: Point) -> Vec<Vec<Point>> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if dx == Nm::ZERO || dy == Nm::ZERO || dx.abs() == dy.abs() {
        return vec![vec![to]];
    }
    let run = dx.abs().min(dy.abs());
    let (sx, sy) = (dx.signum(), dy.signum());
    let diagonal = copperweft_geom::Vec2::new(run * sx, run * sy);
    vec![vec![from + diagonal, to], vec![to - diagonal, to]]
}

/// Merges consecutive segments that run in the same direction into one.
fn merged(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            let cross = i128::from((b.x - a.x).as_nm()) * i128::from((point.y - b.y).as_nm())
                - i128::from((b.y - a.y).as_nm()) * i128::from((point.x - b.x).as_nm());
            let ahead = i128::from((b.x - a.x).as_nm()) * i128::from((point.x - b.x).as_nm())
                + i128::from((b.y - a.y).as_nm()) * i128::from((point.y - b.y).as_nm());
            if cross == 0 && ahead >= 0 {
                out.pop();
            } else {
                break;
            }
        }
        if out.last() != Some(&point) {
            out.push(point);
        }
    }
    out
}

/// Removes needless bends from the routed tracks. **A track runs at 0°, 45° or 90° and
/// nothing else.**
///
/// A track routed on the grid becomes a fine staircase where it travels diagonally. If
/// skipping the points in between and joining with "a 45° diagonal and a vertical or
/// horizontal" ([`doglegs`]) **still keeps the required distance from the surrounding
/// copper**, it is joined that way.
///
/// Points that are not moved: both ends of a track, and points where another track of the
/// same net attaches (branches, vias). Skipping them breaks the connection.
///
/// **`anchors` are the joints that are not the ends of routed tracks**: the points of
/// escape and fanout tracks, vias, pad centres, and tracks of the same net already on the
/// board. The router connects terminals to the tree one at a time, so one track can pass
/// over a second terminal and carry on beyond it. Skipping that point would leave a net
/// counted as "routed" broken.
fn straighten(
    ctx: &Context<'_>,
    tracks: &mut [copperweft_model::Track],
    copper: &mut [Copper],
    anchors: &[(NetId, Point)],
) {
    // Per net, "the points where other tracks attach"
    let mut joints: BTreeMap<NetId, BTreeMap<(i64, i64), usize>> = BTreeMap::new();
    for track in tracks.iter() {
        let Some(net) = track.net else { continue };
        for end in [track.points.first(), track.points.last()]
            .into_iter()
            .flatten()
        {
            *joints.entry(net).or_default().entry(key(*end)).or_default() += 1;
        }
    }
    for (net, at) in anchors {
        *joints.entry(*net).or_default().entry(key(*at)).or_default() += 1;
    }
    // **A joint is not necessarily a vertex. If it lies part-way along a segment, split
    // the segment there.**
    //
    // The router connects a branch to "the nearest place on the tree built so far", so the
    // end of a branch lands part-way along a segment of the other track (points that
    // continue in the same direction are written out merged). With only vertices as
    // fixed points, that segment would be replaced by a diagonal shortcut and the branch
    // left behind: a net counted as "routed" would be broken.
    for track in tracks.iter_mut() {
        let Some(on_net) = track.net.and_then(|net| joints.get(&net)) else {
            continue;
        };
        let mut split: Vec<Point> = Vec::with_capacity(track.points.len());
        for pair in track.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            split.push(a);
            let (low_x, high_x) = (a.x.min(b.x).as_nm(), a.x.max(b.x).as_nm());
            let (low_y, high_y) = (a.y.min(b.y).as_nm(), a.y.max(b.y).as_nm());
            let mut between: Vec<Point> = on_net
                .range((low_x, i64::MIN)..=(high_x, i64::MAX))
                .map(|((x, y), _)| Point::new(Nm::new(*x), Nm::new(*y)))
                .filter(|at| {
                    *at != a
                        && *at != b
                        && (low_y..=high_y).contains(&at.y.as_nm())
                        && i128::from((b.x - a.x).as_nm()) * i128::from((at.y - a.y).as_nm())
                            == i128::from((b.y - a.y).as_nm()) * i128::from((at.x - a.x).as_nm())
                })
                .collect();
            between.sort_by_key(|at| ((at.x - a.x).as_nm().abs(), (at.y - a.y).as_nm().abs()));
            split.extend(between);
        }
        split.extend(track.points.last().copied());
        track.points = split;
    }
    let inside: Option<Polygon> = ctx.board.outline.first().and_then(|outline| {
        copperweft_geom::offset(
            &[Polygon::new(outline.clone())],
            Nm::ZERO - ctx.rules.fab.min_edge_clearance,
            copperweft_geom::JoinStyle::CLEARANCE,
        )
        .into_iter()
        .max_by_key(Polygon::area_2x)
    });
    for (index, track) in tracks.iter_mut().enumerate() {
        let Some(net) = track.net else { continue };
        // Tracks of only two points are looked at too. A single segment from a pad centre
        // to a grid point is at an odd angle
        if track.points.len() < 2 {
            continue;
        }
        let own_clearance = ctx.clearance_of.get(&net).copied().unwrap_or(Nm::ZERO);
        let (width, layer) = (track.width, track.layer);
        let clear = |from: Point, to: Point| -> bool {
            let line = stroke(&[from, to], width);
            let reach = bounds_of(&line);
            if inside.as_ref().is_some_and(|inside| {
                !copperweft_geom::difference(&line, std::slice::from_ref(inside)).is_empty()
            }) {
                return false;
            }
            copper.iter().all(|item| {
                if item.net == Some(net)
                    || !item.layers.contains(&layer)
                    || matches!(item.kind, Kind::Lane | Kind::NoVia | Kind::Escape)
                {
                    return true;
                }
                let theirs = item
                    .net
                    .and_then(|other| ctx.clearance_of.get(&other))
                    .copied()
                    .unwrap_or(Nm::ZERO);
                let gap = own_clearance.max(theirs) + STRAIGHTEN_SLACK;
                !bounds_of(&item.shapes).inflated(gap).intersects(reach)
                    || copperweft_geom::intersection(&grown(&item.shapes, gap), &line).is_empty()
            })
        };
        let fixed = |at: Point| {
            joints
                .get(&net)
                .and_then(|points| points.get(&key(at)))
                .is_some_and(|count| *count > 0)
        };
        // Of the ways to join two points, one whose every segment keeps clear of its
        // surroundings
        let joined = |from: Point, to: Point| -> Option<Vec<Point>> {
            doglegs(from, to).into_iter().find(|path| {
                // Look at every segment, including the one from `from` to the first point
                std::iter::once(&from)
                    .chain(path.iter())
                    .zip(path.iter())
                    .all(|(a, b)| clear(*a, *b))
            })
        };
        let points = track.points.clone();
        let mut kept = vec![points[0]];
        let mut from = 0usize;
        while from + 1 < points.len() {
            // Jump to the farthest point without passing a fixed point.
            // If the original single segment is at an odd angle (from a pad centre to a
            // grid point, and so on), fix that too
            let mut to = from + 1;
            let mut path = joined(points[from], points[to]).unwrap_or_else(|| vec![points[to]]);
            while to + 1 < points.len() && !fixed(points[to]) {
                let Some(longer) = joined(points[from], points[to + 1]) else {
                    break;
                };
                path = longer;
                to += 1;
            }
            kept.extend(path);
            from = to;
        }
        let kept = merged(kept);
        if kept != points {
            if let Some(item) = copper
                .iter_mut()
                .find(|item| item.kind == Kind::Routed(index))
            {
                item.shapes = stroke(&kept, width);
            }
            track.points = kept;
        }
    }
}

/// The margin added to the distance from the edge (for grid rounding and the polygon
/// approximation of circles).
const EDGE_SLACK: Nm = Nm::new(25_000);

/// The margin added to round obstacles (via lands).
///
/// A straight move between two cell centres can graze a round edge shallowly, like a
/// chord, even when both ends are outside the forbidden area. With radius r and pitch p
/// the depth is r − √(r² − (p/2)²): 0.02mm for a via (r ≈ 0.42mm, p = 0.254mm). It does
/// not happen at a straight edge, so the margin is added **to round things only** (added
/// to everything, the next row becomes unusable).
const ROUND_MARGIN: Nm = Nm::new(25_000);

/// The pin gap at which an escape lane is reserved (pins closer than this get an escape).
const ESCAPE_LANE_GAP: Nm = Nm::new(500_000);
/// The length (from the end of the pad) and width of an escape lane. An escape bends at
/// its tip, so room for that is included.
const ESCAPE_LANE_REACH: Nm = Nm::new(2_000_000);
const ESCAPE_LANE_WIDTH: Nm = Nm::new(400_000);

/// One thing on the board. Copper, and things that are not copper but take up room.
struct Copper {
    layers: Vec<CopperLayer>,
    shapes: Vec<Polygon>,
    /// `None` means it belongs to no net (an obstacle to everyone).
    net: Option<NetId>,
    kind: Kind,
    /// The hole drilled in it (centre, diameter): a via, a through-hole pad.
    hole: Option<(Point, Nm)>,
}

/// Whether a hole of `drill` at `at` keeps the fab's distance from every hole
/// already there, **those of its own net included**: two vias of one net side by
/// side are no short, and the web between their holes still breaks in the drill.
fn holes_apart(ctx: &Context<'_>, copper: &[Copper], at: Point, drill: Nm) -> bool {
    let least = ctx.rules.fab.min_hole_to_hole;
    copper
        .iter()
        .filter_map(|item| item.hole)
        .all(|(there, other)| at.distance(there) >= (drill + other) / 2 + least)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A pad (bounding box). On the layers where it was handed over as a terminal, the
    /// terminal claims it.
    Pad(Aabb),
    Track,
    Via,
    /// A track routed in this run (index into `tracks`). Its shape changes when it is
    /// straightened at the end.
    Routed(usize),
    /// An escape that has just been decided. If the net is routed, it is put back in as
    /// [`Kind::Routed`].
    Escape,
    /// An escape lane. **Not copper**: a reservation that keeps fanout vias and tracks
    /// away.
    Lane,
    /// An area where no via may be placed (keepout).
    NoVia,
    /// An area no track may pass through (keepout). **To a track it is an obstacle just
    /// like copper**: tracks routed on the grid, escapes, fanout tracks and straightening
    /// all avoid it.
    NoTrack,
}

/// Collects the board's copper and keepouts.
fn board_copper(
    board: &Board,
    netlist: &copperweft_model::Netlist,
    stackup: &copperweft_model::Stackup,
    arrays: &array_exit::Arrays,
) -> Vec<Copper> {
    let all: Vec<CopperLayer> = stackup.copper_layers().collect();
    // **Look at the netlist that was passed in.** Looking at the one the board holds, when
    // a different one is passed, leaves every pad without a net, and even the net's own
    // pads look like someone else's copper.
    let pins = netlist.pin_index();
    let mut out = Vec::new();
    for component in board.components.values() {
        let Some(footprint) = board.footprints.get(component.footprint) else {
            continue;
        };
        let placement = component.transform();
        for pad in &footprint.pads {
            let net = pins
                .get(&copperweft_model::PinRef::new(
                    component.reference.clone(),
                    pad.name.clone(),
                ))
                .copied();
            // **The escape lane of a fine-pitch pin.** An escape is routed straight out in
            // a later group without looking at obstacles, so a fanout via placed there
            // would collide with it.
            let bounds = pad.bounds_in_board(placement);
            let at = placement.apply(pad.at);
            let gap = footprint
                .pads
                .iter()
                .filter(|other| other.name != pad.name)
                .map(|other| aabb_gap(bounds, other.bounds_in_board(placement)))
                .min()
                .unwrap_or(Nm::new(i64::MAX));
            // No lane is reserved for two-pin chip components. Escapes choose their
            // direction by looking at the surrounding copper, so it is not needed, and the
            // lanes of tightly packed 0201s would cover each other's pads.
            // Nor for a ball of an area array: its way out is drawn from the array
            // ([`array_exit`]), and a lane from every ball would cover the whole of it.
            if net.is_some()
                && footprint.pads.len() > 2
                && !arrays.is_ball(at)
                && gap < ESCAPE_LANE_GAP
                && !bounds.contains(component.at)
            {
                let extent = footprint
                    .pads
                    .iter()
                    .fold(copperweft_geom::Aabb::EMPTY, |all, other| {
                        all.union(other.bounds_in_board(placement))
                    });
                let board_center = board
                    .outline
                    .iter()
                    .fold(copperweft_geom::Aabb::EMPTY, |all, contour| {
                        all.union(contour.aabb())
                    })
                    .center();
                let (dx, dy) = outward_axis(at, bounds, component.at, extent, board_center);
                let half = bounds.width().max(bounds.height()) / 2;
                let reach = half + ESCAPE_LANE_REACH;
                let end = if dx != 0 {
                    copperweft_geom::Point::new(at.x + reach * dx, at.y)
                } else {
                    copperweft_geom::Point::new(at.x, at.y + reach * dy)
                };
                out.push(Copper {
                    kind: Kind::Lane,
                    hole: None,
                    layers: pad.copper_layers(stackup, component.side),
                    shapes: copperweft_geom::stroke_open(
                        &[at, end],
                        ESCAPE_LANE_WIDTH,
                        copperweft_geom::CapStyle::Round,
                    ),
                    net,
                });
            }
            out.push(Copper {
                kind: Kind::Pad(bounds),
                hole: pad.kind.drill().map(|drill| (at, drill)),
                layers: pad.copper_layers(stackup, component.side),
                shapes: vec![copperweft_geom::Polygon::new(
                    pad.outline_in_board(placement, Nm::new(2_000)),
                )],
                net,
            });
        }
    }
    for track in board.tracks.values() {
        out.push(Copper {
            kind: Kind::Track,
            hole: None,
            layers: vec![track.layer],
            shapes: copperweft_geom::stroke_open(
                &track.points,
                track.width,
                copperweft_geom::CapStyle::Round,
            ),
            net: track.net,
        });
    }
    for via in board.vias.values() {
        out.push(Copper {
            kind: Kind::Via,
            hole: Some((via.at, via.drill)),
            layers: all.clone(),
            shapes: vec![disc(via.at, via.diameter)],
            net: via.net,
        });
    }
    // Zone fills are not included. **Refilling after vias are added makes the fill avoid
    // the vias** (it is refilled on accepting). Included, a full power plane would not let
    // another net's via be placed anywhere.
    for keepout in board.keepouts.values() {
        let shape = || vec![Polygon::new(keepout.outline.clone())];
        if keepout.rules.forbids_vias() {
            out.push(Copper {
                kind: Kind::NoVia,
                hole: None,
                layers: all.clone(),
                shapes: shape(),
                net: None,
            });
        }
        if keepout.rules.forbids_tracks() {
            out.push(Copper {
                kind: Kind::NoTrack,
                hole: None,
                layers: all
                    .iter()
                    .copied()
                    .filter(|layer| keepout.scope.applies_to(*layer))
                    .collect(),
                shapes: shape(),
                net: None,
            });
        }
    }
    out
}

/// The copper a fanout added.
fn fanout_copper(
    stub: &copperweft_model::Track,
    via: &copperweft_model::Via,
    net: NetId,
) -> [Copper; 2] {
    [
        Copper {
            kind: Kind::Track,
            hole: None,
            layers: vec![stub.layer],
            shapes: stroke(&stub.points, stub.width),
            net: Some(net),
        },
        Copper {
            kind: Kind::Via,
            hole: Some((via.at, via.drill)),
            layers: span(via.from, via.to),
            shapes: vec![disc(via.at, via.diameter)],
            net: Some(net),
        },
    ]
}

/// Places a via just outside a pad and connects it with a short track to drop the pad to
/// the plane (fanout).
///
/// The via goes **inside the fill of the same net's plane**, where it can keep clearance
/// from other nets' copper and from the board outline. Outward (seen from the component's
/// centre) is tried first, then the 8 directions, nearest first. The track may be narrowed
/// (within the neckdown length).
fn fanout(
    ctx: &Context<'_>,
    group: &Group<'_>,
    spec: &RouteSpec,
    at: Point,
    bounds: Aabb,
    on: CopperLayer,
    copper: &[Copper],
) -> Option<(copperweft_model::Track, copperweft_model::Via)> {
    let around = ctx.scene.around.get(&key(at));
    let outline = ctx.board.outline.first();
    let (pitch, origin) = (group.pitch, group.origin);
    const STEP: Nm = Nm::new(100_000);
    // **Search beyond the end of the escape lane.** Outside a fine-pitch power pin the
    // space is filled with the neighbouring pins' lanes, so searching only within the lane
    // finds no place for the via, and the pins end up joined by a track on the top. That
    // track runs right outside the component and blocks every signal's exit.
    const FARTHEST: Nm = Nm::new(ESCAPE_LANE_REACH.as_nm() + 1_000_000);
    // The width when narrowing. **If it barely differs from the specified width, do not
    // narrow**: taking 6mil (0.1524mm) down to 0.15mm opens no new passages and only leaves
    // tracks below the minimum.
    const NARROW: Nm = Nm::new(150_000);
    let narrowest = if spec.width > NARROW + Nm::new(20_000) {
        NARROW
    } else {
        spec.width
    };
    let (diameter, drill) = spec.via;
    let radius = diameter / 2;
    let clearance = spec.clearance + crate::POLYGON_SLACK;

    // Where a via's centre must not go: other nets' copper grown by (radius + clearance).
    // **The clearance is the larger of the two nets'**: a via of a 0.127mm net placed
    // 0.197mm from a switch node's track (whose class asks for 0.2mm) is a violation, and
    // the via is the one that came too close.
    // **Only the copper within reach of this pad.** Growing every piece of copper on
    // the board for each supply pin is the number of supply pins times the size of the
    // board: a board with a thousand decoupling pins did not finish in twenty minutes.
    let within = {
        let far = FARTHEST + bounds.width().max(bounds.height()) + diameter + Nm::new(1_000_000);
        Aabb::from_corners(
            Point::new(at.x - far, at.y - far),
            Point::new(at.x + far, at.y + far),
        )
    };
    let grown: Vec<(copperweft_geom::Aabb, Vec<copperweft_geom::Polygon>)> = copper
        .iter()
        .filter(|item| item.net != Some(spec.id))
        .filter(|item| bounds_of(&item.shapes).intersects(within))
        .map(|item| {
            let theirs = item
                .net
                .and_then(|other| ctx.clearance_of.get(&other))
                .map_or(Nm::ZERO, |theirs| *theirs + crate::POLYGON_SLACK);
            let shapes = copperweft_geom::offset(
                &item.shapes,
                radius + clearance.max(theirs),
                copperweft_geom::JoinStyle::CLEARANCE,
            );
            let area = shapes
                .iter()
                .fold(copperweft_geom::Aabb::EMPTY, |all, shape| {
                    all.union(shape.aabb())
                });
            (area, shapes)
        })
        .collect();
    // The same net's plane fill in which the whole via fits (shrunk by the radius)
    let planes = ctx.plane_room(spec, radius);
    let inside_board: Vec<copperweft_geom::Polygon> = outline
        .map(|outline| {
            copperweft_geom::offset(
                &[copperweft_geom::Polygon::new(outline.clone())],
                -(radius + clearance),
                copperweft_geom::JoinStyle::CLEARANCE,
            )
        })
        .unwrap_or_default();
    let inside = |shapes: &[copperweft_geom::Polygon], point: copperweft_geom::Point| {
        shapes
            .iter()
            .any(|shape| shape.contains_point(point) != copperweft_geom::Containment::Outside)
    };
    let via_fits = |point: copperweft_geom::Point| {
        holes_apart(ctx, copper, point, drill)
            && inside(&planes, point)
            && (outline.is_none() || inside(&inside_board, point))
            && !grown
                .iter()
                .any(|(area, shapes)| area.contains(point) && inside(shapes, point))
    };
    let stub_fits = |path: &[copperweft_geom::Point], width: Nm| {
        path_is_clear(
            copper,
            path,
            width,
            clearance,
            Some((&ctx.clearance_of, crate::POLYGON_SLACK)),
            spec.id,
            on,
            true,
        )
    };

    // Directions to search: outward first, then the 8 directions
    let outward = around.map(|around| around.outward(at, bounds));
    let mut directions: Vec<(i64, i64)> = outward.into_iter().collect();
    for direction in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        if !directions.contains(&direction) {
            directions.push(direction);
        }
    }
    let half = bounds.width().max(bounds.height()) / 2;
    // **A fine-pitch pin is put on a grid row first and then extended outward.**
    //
    // Extended straight from the pad's position, the track runs between grid rows for 2mm
    // or more. The escapes of the neighbouring signal pins come out aligned to grid rows,
    // so the row on the side this track leans towards falls inside the track's forbidden
    // area, and the exits are blocked lane and all. Leaving in the same shape as an
    // escape (out → over to a grid point)
    // and running along that row to the via keeps it exactly width + clearance from the
    // next row.
    // **A narrowed stub is a neck-down, and a neck-down has a longest length.** The
    // specified width is tried first; the narrow one only for a stub short enough to
    // be one. Taken without asking (a 0.5mm-pitch LQFP with 0.2mm tracks has stubs of
    // up to 3mm), the narrow width is a "below the minimum width" error.
    let neck = ctx.rules.neckdown_length;
    let widths = |path: &[Point]| -> Vec<Nm> {
        let length = path
            .windows(2)
            .fold(Nm::ZERO, |sum, pair| sum + pair[0].distance(pair[1]));
        if narrowest < spec.width && length <= neck {
            vec![spec.width, narrowest]
        } else {
            vec![spec.width]
        }
    };
    let dropped = |path: Vec<Point>, width: Nm| {
        let end = *path.last()?;
        let mut via =
            copperweft_model::Via::new(end, diameter, drill, CopperLayer::TOP, ctx.scene.bottom);
        via.net = Some(spec.id);
        via.provenance.author = Author::AutoRoute;
        Some((machine_track(path, width, on, spec.id), via))
    };
    if let (Some(around), Some(direction)) = (around, outward)
        && around.gap < ESCAPE_LANE_GAP
        && !around.is_central(bounds)
    {
        // **On the pin's own line first, close to the pad.** There the land of the via
        // is as far from the lines of the two neighbouring pins as it can be, and
        // their ways out pass it on either side. Moved over to a grid row, it
        // stands up to half a pitch nearer one of them and closes that pin's way out:
        // the supply pins of a 0.4mm row walled in the signals between them.
        // (a round distance: the tracks that go on from the via turn at 45°, and from a
        // place that is not on a whole micrometre they cannot do so exactly)
        const ROUND: i64 = 10_000;
        let mut reach = Nm::new(((half + radius + clearance).as_nm() + ROUND - 1) / ROUND * ROUND);
        let near = reach + Nm::new(1_200_000);
        while reach <= near {
            let point = Point::new(at.x + reach * direction.0, at.y + reach * direction.1);
            if via_fits(point)
                && let Some(width) = widths(&[at, point])
                    .into_iter()
                    .find(|width| stub_fits(&[at, point], *width))
            {
                return dropped(vec![at, point], width);
            }
            reach += STEP;
        }
        let reach = half + spec.clearance + spec.width + pitch;
        let leave = leave_pad(at, direction, reach, (pitch, origin));
        let tip = *leave.last().unwrap_or(&at);
        let mut steps = 1i64;
        while pitch * steps <= FARTHEST {
            let point = Point::new(
                tip.x + pitch * steps * direction.0,
                tip.y + pitch * steps * direction.1,
            );
            let mut path = leave.clone();
            path.push(point);
            if via_fits(point)
                && let Some(width) = widths(&path)
                    .into_iter()
                    .find(|width| stub_fits(&path, *width))
            {
                return dropped(path, width);
            }
            steps += 1;
        }
    }
    for (dx, dy) in directions {
        let mut reach = half + radius + clearance;
        while reach <= FARTHEST {
            // A diagonal covers the same distance at 45°
            let (ox, oy) = if dx != 0 && dy != 0 {
                let diagonal = Nm::new(reach.as_nm() * 7071 / 10_000);
                (diagonal * dx, diagonal * dy)
            } else {
                (reach * dx, reach * dy)
            };
            let point = Point::new(at.x + ox, at.y + oy);
            if via_fits(point) {
                for width in widths(&[at, point]) {
                    if stub_fits(&[at, point], width) {
                        return dropped(vec![at, point], width);
                    }
                }
            }
            reach += STEP;
        }
    }
    None
}

/// The points that go out from the pad towards `direction` by at least `reach` and then
/// over to the nearest grid point. The last point is the grid point (the autorouter
/// routes on from there).
fn leave_pad(
    at: Point,
    (dx, dy): (i64, i64),
    reach: Nm,
    (pitch, origin): (Nm, Point),
) -> Vec<Point> {
    // To the nearest grid line (rounded in integers)
    let snap = |value: Nm, base: Nm| -> Nm {
        let (offset, step) = ((value - base).as_nm(), pitch.as_nm());
        base + pitch * (offset + step / 2).div_euclid(step)
    };
    let (out, tip) = if dx != 0 {
        let x = snap(at.x + reach * dx, origin.x);
        (Point::new(x, at.y), Point::new(x, snap(at.y, origin.y)))
    } else {
        let y = snap(at.y + reach * dy, origin.y);
        (Point::new(at.x, y), Point::new(snap(at.x, origin.x), y))
    };
    let mut path = vec![at, out];
    if tip != out {
        path.push(tip);
    }
    path
}

/// Whether a track of width `width` placed on `path` keeps `clearance` from other nets'
/// copper.
///
/// With `theirs` (each net's own clearance, and the slack to add to it), the distance kept
/// from a piece of copper is the larger of `clearance` and what that copper's net asks for.
#[allow(clippy::too_many_arguments)]
fn path_is_clear(
    copper: &[Copper],
    path: &[copperweft_geom::Point],
    width: Nm,
    clearance: Nm,
    theirs: Option<(&BTreeMap<NetId, Nm>, Nm)>,
    net: NetId,
    on: CopperLayer,
    lanes: bool,
) -> bool {
    let stroke = copperweft_geom::stroke_open(path, width, copperweft_geom::CapStyle::Round);
    let area = stroke
        .iter()
        .fold(copperweft_geom::Aabb::EMPTY, |all, shape| {
            all.union(shape.aabb())
        });
    copper
        .iter()
        .filter(|item| item.net != Some(net) && item.layers.contains(&on))
        // An area where no via may go does not stop a track
        .filter(|item| item.kind != Kind::NoVia)
        .filter(|item| lanes || item.kind != Kind::Lane)
        .all(|item| {
            let clearance = theirs
                .and_then(|(of, slack)| {
                    item.net
                        .and_then(|other| of.get(&other))
                        .map(|theirs| *theirs + slack)
                })
                .map_or(clearance, |theirs| clearance.max(theirs));
            let area = area.inflated(clearance);
            let near = item
                .shapes
                .iter()
                .fold(copperweft_geom::Aabb::EMPTY, |all, shape| {
                    all.union(shape.aabb())
                });
            !near.intersects(area)
                || copperweft_geom::intersection(
                    &copperweft_geom::offset(
                        &item.shapes,
                        clearance,
                        copperweft_geom::JoinStyle::CLEARANCE,
                    ),
                    &stroke,
                )
                .is_empty()
        })
}

/// One track routed by the machine. **Its provenance is the autorouter** (weaker than the
/// person's copper).
fn machine_track(
    points: Vec<copperweft_geom::Point>,
    width: Nm,
    layer: CopperLayer,
    net: NetId,
) -> copperweft_model::Track {
    let mut track = copperweft_model::Track::new(points, width, layer);
    track.net = Some(net);
    track.provenance.author = Author::AutoRoute;
    track
}

/// The gap between two rectangles (0 if they overlap).
fn aabb_gap(a: copperweft_geom::Aabb, b: copperweft_geom::Aabb) -> Nm {
    let dx = (b.min().x - a.max().x)
        .max(a.min().x - b.max().x)
        .max(Nm::ZERO);
    let dy = (b.min().y - a.max().y)
        .max(a.min().y - b.max().y)
        .max(Nm::ZERO);
    dx.max(dy)
}

/// The axis from a pad out of its component. `(±1, 0)` or `(0, ±1)`.
///
/// # The direction seen from the component's centre does not settle it
///
/// A pad near the end of a wide component (a chip array) is far from the centre
/// **sideways**. Decided by the direction from the centre, a pad that should leave
/// straight up would leave sideways, run into the neighbouring pad, and not take a single
/// step from the pin.
///
/// - If the pad is elongated (long side at least 1.5 times the short side), **the
///   direction of the long side**. Pins extend towards the outside of the component (QFN,
///   SOT, connectors, arrays).
/// - If it is close to square, the offsets are divided by the aspect ratio of the
///   component's extent before being compared.
fn outward_axis(
    at: copperweft_geom::Point,
    bounds: copperweft_geom::Aabb,
    center: copperweft_geom::Point,
    extent: copperweft_geom::Aabb,
    board: copperweft_geom::Point,
) -> (i64, i64) {
    let (dx, dy) = (at.x - center.x, at.y - center.y);
    let (w, h) = (bounds.width().as_nm(), bounds.height().as_nm());
    let horizontal = if w * 2 >= h * 3 {
        true
    } else if h * 2 >= w * 3 {
        false
    } else {
        // Compare |dx| / half-width with |dy| / half-height (by multiplying)
        let (half_w, half_h) = (
            (extent.width() / 2).as_nm().max(1),
            (extent.height() / 2).as_nm().max(1),
        );
        i128::from(dx.abs().as_nm()) * i128::from(half_h)
            >= i128::from(dy.abs().as_nm()) * i128::from(half_w)
    };
    // For a pad on the component's centre line (programming pads lined up along the board
    // edge, and so on) neither end of the long side is the outside. **Point it into the
    // board**: pointing it outward crosses the edge.
    let (along, half_len, inward) = if horizontal {
        (dx, bounds.width() / 2, board.x - at.x)
    } else {
        (dy, bounds.height() / 2, board.y - at.y)
    };
    let sign = |value: Nm| if value < Nm::ZERO { -1 } else { 1 };
    let way = if along.abs() * 2 < half_len {
        sign(inward)
    } else {
        sign(along)
    };
    if horizontal { (way, 0) } else { (0, way) }
}

/// A pad's surroundings. They decide whether it needs an escape, which way, and how
/// narrow.
struct Surroundings {
    /// The component's centre. The reference for "outward".
    center: copperweft_geom::Point,
    /// The bounding box of all the component's pads. Used to decide "outward" for
    /// elongated components.
    extent: copperweft_geom::Aabb,
    /// The board's centre. A pad with no definite outward direction is pointed inward.
    board: copperweft_geom::Point,
    /// The gap to the nearest pad of the same component.
    gap: Nm,
    /// The centre-to-centre distance (pitch) to the nearest pad of the same component.
    spacing: Nm,
    /// The layers this pad has copper on.
    layers: Vec<CopperLayer>,
}

impl Surroundings {
    fn of(
        pad: &copperweft_model::Pad,
        footprint: &copperweft_model::Footprint,
        component: &copperweft_model::Component,
        board: Point,
        stackup: &copperweft_model::Stackup,
    ) -> Self {
        let placement = component.transform();
        let at = placement.apply(pad.at);
        let bounds = pad.bounds_in_board(placement);
        let others = footprint.pads.iter().filter(|other| other.name != pad.name);
        Self {
            center: component.at,
            extent: footprint.pads.iter().fold(Aabb::EMPTY, |all, other| {
                all.union(other.bounds_in_board(placement))
            }),
            board,
            gap: others
                .clone()
                .map(|other| aabb_gap(bounds, other.bounds_in_board(placement)))
                .min()
                .unwrap_or(Nm::new(i64::MAX)),
            spacing: others
                .map(|other| {
                    let there = placement.apply(other.at);
                    (there.x - at.x).abs().max((there.y - at.y).abs())
                })
                .min()
                .unwrap_or(Nm::new(i64::MAX)),
            // The SMD pad of a bottom-side component has copper only on the bottom
            layers: pad.copper_layers(stackup, component.side),
        }
    }

    /// The axis from this pad out of its component.
    fn outward(&self, at: Point, bounds: Aabb) -> (i64, i64) {
        outward_axis(at, bounds, self.center, self.extent, self.board)
    }

    /// The component's centre is inside this pad (a thermal pad, and so on). It has no
    /// outward direction.
    fn is_central(&self, bounds: copperweft_geom::Aabb) -> bool {
        self.gap < Nm::new(i64::MAX) && bounds.contains(self.center)
    }
}

/// The margin when judging how far the tip moves sideways (for the polygon approximation
/// and cell rounding).
const SIDEWAYS_SLACK: Nm = Nm::new(8_000);

/// A short track that leads out of a fine-pitch pad.
struct Escape {
    /// Pad centre → out → grid point.
    path: Vec<copperweft_geom::Point>,
    /// The tip, on a grid point. The autorouter routes on from here.
    tip: copperweft_geom::Point,
    /// The width of the escape section only (neckdown).
    width: Nm,
}

/// The way **out of the component** from a fine-pitch pad (DESIGN.md, "Routing").
///
/// When no track fits through the gap to the neighbouring pad (it is less than width +
/// clearance × 2), the pin's surroundings are filled with the neighbours' clearance areas
/// and the grid search cannot take a single step. Routing a 0.5mm-pitch QFN at 0.2mm
/// width, 8 of 9 nets failed this way.
///
/// - The direction out is fixed by the component's shape (outward from the centre,
///   whichever of vertical and horizontal is nearer)
/// - **The tip is aligned to a grid point.** The grid pitch (0.35mm) and the pin pitch
///   (0.5mm) do not line up, so handed over unaligned, rounding puts it in the
///   neighbour's area and the whole terminal is blocked
/// - **Only the escape section is narrowed (neckdown).** The width is chosen so that the
///   forbidden area of the neighbouring escape does not reach this tip. Beyond it, the
///   track is routed at the specified width
///
/// No escape is made for a pad at the component's centre (a thermal pad).
#[allow(
    clippy::too_many_arguments,
    reason = "the pad, surroundings, net conditions, grid and direction come separately"
)]
fn escape_for(
    at: copperweft_geom::Point,
    bounds: copperweft_geom::Aabb,
    around: &Surroundings,
    spec: &RouteSpec,
    (pitch, origin): (Nm, copperweft_geom::Point),
    (neighbour_pitch, neighbour_keep): (Nm, Nm),
    (neckdown_length, narrowest): (Nm, Nm),
    (dx, dy): (i64, i64),
) -> Option<Escape> {
    if around.gap >= spec.width + spec.clearance * 2 {
        return None; // A track fits through the gap. Let the search run as usual
    }
    if around.is_central(bounds) {
        return None;
    }
    let (half_w, half_h) = (bounds.width() / 2, bounds.height() / 2);
    // The neighbour's tip comes at most half the (neighbour's group's) pitch towards us.
    // The width at which the neighbour's forbidden area (clearance + half the neighbour's
    // width), at that position, does not reach this escape section.
    let room = around.spacing - neighbour_pitch / 2 - neighbour_keep;
    // **When narrowing, decide the width assuming the neighbour is narrowed by the same
    // amount.**
    //
    // The formula above takes the neighbouring escape at its specified width. Where this
    // one is narrowed the neighbour is narrowed for the same reason, so that narrows too
    // much (routing a 0.4mm pitch at 6mil gives 0.114mm, below the 5mil fabrication
    // minimum). Taking the neighbour's width as w too,
    // `w/2 + clearance + w/2 <= spacing - pitch/2`, so w can be as large as the right-hand
    // side minus the clearance.
    let neighbour_clearance = neighbour_keep - spec.width.min(neighbour_keep) / 2;
    let both_narrowed =
        around.spacing - neighbour_pitch / 2 - neighbour_clearance.max(spec.clearance);
    // **Never narrower than the fabrication minimum (the DRC accepts nothing below it
    // either). Try at the minimum.**
    //
    // The estimate above is the worst case, "the neighbour's tip as far towards us as it
    // goes", and for a net with a wide clearance (0.2mm for a switch node) it falls below
    // the minimum. Giving the escape up there would leave the terminal blocked (the
    // output of a switching regulator). Whether it actually fits is checked by the
    // caller against the surrounding copper ([`path_is_clear`]).
    let width = spec.width.min((room * 2).max(both_narrowed).max(narrowest));
    // Until it is past the end of the pad and out of the neighbour's forbidden area (pad +
    // clearance + half the width)
    let half = if dx != 0 { half_w } else { half_h };
    let reach = half + spec.clearance + spec.width + pitch;
    // **A net with a wider clearance than its neighbour goes straight out until it is past
    // the neighbour's exit.**
    //
    // The bend towards a grid point comes up to half the pitch closer to the neighbouring
    // pin's column. Between equal clearances the neighbouring column stays usable, but
    // with a wider clearance the forbidden area reaches in front of the neighbour's tip
    // and the neighbour cannot take a single step (the pin next to a switch node). The
    // bend is pushed out as far as the neckdown length allows.
    let reach = if spec.clearance > neighbour_clearance {
        reach.max(neckdown_length - pitch * 2 - STRAIGHTEN_SLACK)
    } else {
        reach
    };
    let mut path = leave_pad(at, (dx, dy), reach, (pitch, origin));
    // **If the tip, once moved over, is too close to the neighbouring escape, go out one
    // cell further before moving over.**
    //
    // The tip is moved to the nearest grid column. It moves by at most half the pitch, and
    // by that much it approaches the neighbouring pin's straight escape. The remaining
    // `pin pitch − amount moved` has to hold
    // `escape width/2 + clearance + width of the track leaving the tip/2`. At 5mil (grid
    // 0.254mm) on a 0.4mm pitch it always does, but at 6mil (grid 0.2794mm) pins whose tip
    // moves more than 0.13mm come up a few µm short, the neighbour takes the tip's cell, and
    // the result is "the terminal is blocked". Moving over beyond the end of the
    // neighbouring escape puts grid columns next to each other, a pitch apart.
    let sideways = |path: &[copperweft_geom::Point]| match path {
        [_, out, tip] => copperweft_geom::Segment::new(*out, *tip).length(),
        _ => Nm::ZERO,
    };
    let length_of = |path: &[copperweft_geom::Point]| {
        path.windows(2)
            .map(|pair| copperweft_geom::Segment::new(pair[0], pair[1]).length())
            .fold(Nm::ZERO, |sum, piece| sum + piece)
    };
    // The narrowed section may be as long as the neckdown length the DRC allows
    let fits =
        |path: &[copperweft_geom::Point]| width >= spec.width || length_of(path) <= neckdown_length;
    if around.spacing - sideways(&path)
        < width / 2 + spec.clearance + spec.width / 2 + SIDEWAYS_SLACK
    {
        // If extending would exceed that length, leave it as it was (thick power tracks,
        // and so on)
        let longer = leave_pad(at, (dx, dy), reach + pitch, (pitch, origin));
        if fits(&longer) {
            path = longer;
        }
    }
    let tip = *path.last()?;
    // If the narrowed section is longer than the neckdown the DRC allows, make no escape
    // (do not create a violation)
    if !fits(&path) {
        return None;
    }
    Some(Escape { path, tip, width })
}

/// Why the routing grid could not be built, in the window's language.
///
/// Worded here and not by the error's own `Display`: that text is English
/// for developers, and this one ends up in the status bar.
fn grid_refusal(why: &GridError) -> String {
    match why {
        GridError::ZeroPitch => tr!("the routing grid's pitch is zero or negative").to_owned(),
        GridError::Empty => tr!("there is no area or no layer to route on").to_owned(),
        GridError::TooLarge { nodes } => tr!(
            "the routing grid is too large ({nodes} cells); use a coarser pitch",
            nodes = nodes
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every reason the grid can refuse has its own sentence, with the number
    /// that goes with it (the status bar shows this, not the error's `Display`).
    #[test]
    fn a_grid_refusal_is_worded_by_the_app() {
        assert_eq!(
            grid_refusal(&GridError::ZeroPitch),
            "the routing grid's pitch is zero or negative"
        );
        assert_eq!(
            grid_refusal(&GridError::Empty),
            "there is no area or no layer to route on"
        );
        assert_eq!(
            grid_refusal(&GridError::TooLarge { nodes: 50_000_000 }),
            "the routing grid is too large (50000000 cells); use a coarser pitch"
        );
    }
    use copperweft_geom::{Aabb, Point};
    use copperweft_units::mm;

    fn at(x: &str, y: &str) -> Point {
        Point::new(mm(x).expect("mm"), mm(y).expect("mm"))
    }

    fn pad(center: Point, width: &str, height: &str) -> Aabb {
        let (w, h) = (mm(width).expect("mm") / 2, mm(height).expect("mm") / 2);
        Aabb::from_corners(
            Point::new(center.x - w, center.y - h),
            Point::new(center.x + w, center.y + h),
        )
    }

    /// ★ A pin of a wide component leaves in the pin's own direction (its long side).
    ///
    /// The second pin from the end of a chip array (5×2.4mm) is 1.5mm sideways and
    /// 0.9mm vertically from the component's centre. Decided by the direction from the
    /// centre it leaves sideways and runs into the neighbouring pin.
    #[test]
    fn an_end_pin_of_a_wide_part_leaves_along_its_own_length() {
        let centre = at("0", "0");
        let extent = pad(centre, "5.0", "2.4");
        let pin = at("-2.2", "0.9");
        let way = outward_axis(pin, pad(pin, "0.5", "0.6"), centre, extent, at("10", "10"));
        // The end pin (0.5×0.6) is close to square. Compared after dividing by the
        // component's aspect ratio, it leaves sideways from the component's end (there is
        // no neighbouring pin there)
        assert_eq!(way, (-1, 0));
        let pin = at("-1.5", "-0.9");
        let way = outward_axis(pin, pad(pin, "0.3", "0.6"), centre, extent, at("10", "10"));
        assert_eq!(way, (0, -1), "an elongated pin goes along its long side");
    }

    /// A pin on the left side of a QFN goes left, one on the top side goes up.
    #[test]
    fn quad_pins_leave_away_from_the_body() {
        let centre = at("0", "0");
        let extent = pad(centre, "6.7", "6.7");
        let left = at("-3.025", "2.2");
        assert_eq!(
            outward_axis(left, pad(left, "0.65", "0.2"), centre, extent, at("0", "0")),
            (-1, 0)
        );
        let top = at("2.2", "3.025");
        assert_eq!(
            outward_axis(top, pad(top, "0.2", "0.65"), centre, extent, at("0", "0")),
            (0, 1)
        );
    }

    /// ★ For a pin on the component's centre line, neither way is the outside. **Point it
    /// into the board.**
    ///
    /// Programming pads placed along the board edge (one row) are this case. Pointing them
    /// outward crosses the edge.
    #[test]
    fn a_pin_on_the_centre_line_turns_into_the_board() {
        let centre = at("15", "0");
        let extent = pad(centre, "2.0", "7.6");
        let pin = at("15", "2.54");
        let way = outward_axis(pin, pad(pin, "2.0", "1.0"), centre, extent, at("0", "0"));
        assert_eq!(way, (-1, 0));
    }
}
