//! Handles changes to the board as "proposal → diff → commit" (DESIGN.md, "Proposals").
//!
//! # Why the board is not edited directly
//!
//! The requirement is "routing and GND are led by a person". So that the machine's
//! output is not accepted unconditionally, a change is built as a value, a [`ChangeSet`], and
//!
//! 1. a person looks at its contents through [`Diff`]
//! 2. only part of it is accepted with [`ChangeSet::accepting`]
//! 3. it is committed with [`apply`], and the [`Undo`] that comes back undoes it as a whole
//!
//! is the flow. **One automatic run = one ChangeSet = one Undo.**
//!
//! # Protected things cannot be moved by automatic processing
//!
//! When [`ChangeSet::author`] is an automatic generator (placement, routing, zone fill),
//! a change that touches a protected object (made by a person / locked) is **refused**.
//! A person's own operation ([`Author::Human`]) can do anything.
//!
//! With this, the accident of "rerunning the autorouter erased the person's tracks" is
//! prevented by types and checks, not left to the caller getting its implementation right.

mod follow;

use std::collections::BTreeSet;

use copperweft_i18n::tr;
pub use copperweft_model::Author;
use copperweft_model::{
    Board, Component, ComponentId, CopperLayer, NetId, Track, TrackId, Via, ViaId, Zone, ZoneId,
};
use copperweft_units::{Angle, Nm};

pub use follow::{
    Followed, SlideRefusal, follow_components, nearest_segment, simplified, slide_segment,
};

/// A reference to an object on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectRef {
    Track(TrackId),
    Via(ViaId),
    Zone(ZoneId),
    Component(ComponentId),
}

/// One change to the board.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Adds a track. When `id` is given (restoring on undo, for example) it goes in under that ID.
    AddTrack {
        id: Option<TrackId>,
        track: Box<Track>,
    },
    RemoveTrack {
        id: TrackId,
    },
    AddVia {
        id: Option<ViaId>,
        via: Box<Via>,
    },
    RemoveVia {
        id: ViaId,
    },
    AddZone {
        id: Option<ZoneId>,
        zone: Box<Zone>,
    },
    RemoveZone {
        id: ZoneId,
    },
    /// Places a component.
    ///
    /// **Held in a form that can be undone.** Inserting straight into `board.components`
    /// would make Ctrl+Z stop working for that alone, and "one operation = one Undo" would break.
    AddComponent {
        id: Option<ComponentId>,
        component: Box<Component>,
    },
    RemoveComponent {
        id: ComponentId,
    },
    /// Creates a net. The role is carried along (when undo brings back a removed net, the role comes back too).
    AddNet {
        id: Option<NetId>,
        name: String,
        role: copperweft_model::NetRole,
    },
    RemoveNet {
        id: NetId,
    },
    /// Puts a pin into a net / takes it out.
    ///
    /// **`None` is "belongs nowhere".** So that the same pin never ends up in two
    /// nets, it is always taken out before it is put in.
    AssignPin {
        pin: copperweft_model::PinRef,
        net: Option<NetId>,
    },
    /// Replaces the shape of a track (the points of its centre line). **The ID stays** --
    /// removing and redrawing it would make both the selection and what the checks name
    /// into something else.
    ///
    /// The provenance is carried along. A track whose shape a person decided becomes the
    /// person's track, and undo returns it to its previous owner.
    ReshapeTrack {
        id: TrackId,
        points: Vec<copperweft_geom::Point>,
        provenance: copperweft_model::Provenance,
    },
    /// Moves a via (a via inside a pad moves together with the component).
    MoveVia {
        id: ViaId,
        at: copperweft_geom::Point,
    },
    /// Moves a component.
    MoveComponent {
        id: ComponentId,
        at: copperweft_geom::Point,
        rotation: Angle,
    },
    /// Switches the lock.
    SetLocked {
        object: ObjectRef,
        locked: bool,
    },
    /// Changes the net a zone connects to. `filled` is the fill result after that
    /// (when changing, `None` = a refill is needed. Undo brings back the previous fill).
    SetZoneNet {
        id: ZoneId,
        net: Option<NetId>,
        filled: Option<Vec<copperweft_geom::Polygon>>,
    },
    /// Replaces the board outline. **The outline is the board itself**, so a redraw can also be undone in one step.
    SetOutline {
        outline: Vec<copperweft_geom::Contour>,
    },
    /// Replaces the stackup, and renumbers the copper to match.
    ///
    /// A layer number means something only against the stackup, so the two
    /// change together: the bottom stays the bottom and every other layer keeps
    /// its number ([`copperweft_model::Stackup::layer_in`]). Refused while
    /// anything sits on a layer that would have nowhere to go
    /// ([`layers_in_the_way`]).
    ///
    /// Zone fills do not survive a change of layers (a through-hole pad now
    /// reaches layers it did not, or stops reaching them), so they are taken
    /// out; `fills` is what to put in their place — nothing when a person
    /// changes the layers, the old fills when that is undone.
    SetStackup {
        stackup: Box<copperweft_model::Stackup>,
        fills: std::collections::BTreeMap<ZoneId, Vec<copperweft_geom::Polygon>>,
    },
    /// Adds a keepout (a forbidden area).
    AddKeepout {
        id: Option<copperweft_model::KeepoutId>,
        keepout: Box<copperweft_model::Keepout>,
    },
    /// Removes a keepout. Removing one that does not exist does nothing.
    RemoveKeepout {
        id: copperweft_model::KeepoutId,
    },
    /// Changes the role of a net. The design rules (track width, layers, clearance) are decided from it.
    SetNetRole {
        id: NetId,
        role: copperweft_model::NetRole,
    },
    /// Changes the side a component is mounted on (flips it).
    SetComponentSide {
        id: ComponentId,
        side: copperweft_model::Side,
    },
    /// Replaces a component's value and sourcing information (part number and so on).
    ///
    /// **The sourcing information is held whole.** Holding only the part number, undo
    /// could not bring back "sourcing information that was not there".
    SetOpenings {
        footprint: copperweft_model::FootprintId,
        index: usize,
        mask: Option<copperweft_units::Nm>,
        paste: Option<copperweft_units::Nm>,
        no_mask: bool,
        no_paste: bool,
        local_openings: bool,
    },
    SetSilkOffset {
        id: ComponentId,
        offset: Option<copperweft_model::silk::SilkOffset>,
    },
    SetComponentInfo {
        id: ComponentId,
        value: String,
        dnp: bool,
        sourcing: Option<Box<copperweft_model::Sourcing>>,
    },
}

impl Change {
    pub fn add_track(track: Track) -> Self {
        Self::AddTrack {
            id: None,
            track: Box::new(track),
        }
    }

    pub fn add_via(via: Via) -> Self {
        Self::AddVia {
            id: None,
            via: Box::new(via),
        }
    }

    pub fn add_component(component: Component) -> Self {
        Change::AddComponent {
            id: None,
            component: Box::new(component),
        }
    }

    pub fn add_zone(zone: Zone) -> Self {
        Self::AddZone {
            id: None,
            zone: Box::new(zone),
        }
    }

    /// The existing object this change touches. `None` for an addition.
    pub fn target(&self) -> Option<ObjectRef> {
        match self {
            Change::AddTrack { id, .. } => id.map(ObjectRef::Track),
            Change::RemoveTrack { id } | Change::ReshapeTrack { id, .. } => {
                Some(ObjectRef::Track(*id))
            }
            Change::AddVia { id, .. } => id.map(ObjectRef::Via),
            Change::RemoveVia { id } | Change::MoveVia { id, .. } => Some(ObjectRef::Via(*id)),
            Change::AddZone { id, .. } => id.map(ObjectRef::Zone),
            Change::RemoveZone { id } => Some(ObjectRef::Zone(*id)),
            Change::AddNet { .. }
            | Change::RemoveNet { .. }
            | Change::AssignPin { .. }
            | Change::SetNetRole { .. }
            | Change::SetOpenings { .. }
            | Change::SetOutline { .. }
            | Change::SetStackup { .. }
            | Change::AddKeepout { .. }
            | Change::RemoveKeepout { .. } => None,
            Change::AddComponent { id, .. } => id.map(ObjectRef::Component),
            Change::RemoveComponent { id } => Some(ObjectRef::Component(*id)),
            Change::MoveComponent { id, .. } => Some(ObjectRef::Component(*id)),
            Change::SetLocked { object, .. } => Some(*object),
            Change::SetZoneNet { id, .. } => Some(ObjectRef::Zone(*id)),
            Change::SetSilkOffset { id, .. }
            | Change::SetComponentInfo { id, .. }
            | Change::SetComponentSide { id, .. } => Some(ObjectRef::Component(*id)),
        }
    }

    /// Whether this change removes something that exists.
    pub fn is_destructive(&self) -> bool {
        matches!(
            self,
            Change::RemoveTrack { .. } | Change::RemoveVia { .. } | Change::RemoveZone { .. }
        )
    }

    /// Whether this change **operates on an existing object**.
    ///
    /// Additions are not included. Even when undo restores with a given ID, that object
    /// does not exist right now, so it must not be put through the existence check.
    pub fn operates_on_existing(&self) -> Option<ObjectRef> {
        match self {
            Change::AddTrack { .. }
            | Change::AddVia { .. }
            | Change::AddZone { .. }
            | Change::AddComponent { .. }
            | Change::AddNet { .. }
            | Change::RemoveNet { .. }
            | Change::AssignPin { .. }
            | Change::SetNetRole { .. }
            | Change::SetOpenings { .. }
            | Change::SetOutline { .. }
            | Change::SetStackup { .. }
            | Change::AddKeepout { .. }
            | Change::RemoveKeepout { .. } => None,
            Change::RemoveTrack { id } | Change::ReshapeTrack { id, .. } => {
                Some(ObjectRef::Track(*id))
            }
            Change::RemoveVia { id } | Change::MoveVia { id, .. } => Some(ObjectRef::Via(*id)),
            Change::RemoveZone { id } => Some(ObjectRef::Zone(*id)),
            Change::RemoveComponent { id } => Some(ObjectRef::Component(*id)),
            Change::MoveComponent { id, .. } => Some(ObjectRef::Component(*id)),
            Change::SetLocked { object, .. } => Some(*object),
            Change::SetZoneNet { id, .. } => Some(ObjectRef::Zone(*id)),
            Change::SetSilkOffset { id, .. }
            | Change::SetComponentInfo { id, .. }
            | Change::SetComponentSide { id, .. } => Some(ObjectRef::Component(*id)),
        }
    }
}

/// A bundle of changes applied together. **Not yet reflected in the board.**
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeSet {
    /// The name shown in the UI and the history, such as "Autoroute (GND)".
    pub label: String,
    /// Whose operation it is. Decides whether it may touch protected objects.
    pub author: Author,
    pub changes: Vec<Change>,
}

impl ChangeSet {
    pub fn new(label: impl Into<String>, author: Author) -> Self {
        Self {
            label: label.into(),
            author,
            changes: Vec::new(),
        }
    }

    pub fn push(&mut self, change: Change) {
        self.changes.push(change);
    }

    pub fn with(mut self, change: Change) -> Self {
        self.changes.push(change);
        self
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Builds a new bundle that keeps only the changes at the given indices.
    ///
    /// Expresses looking at the diff and "accepting only these three" (DESIGN.md, "Proposals").
    pub fn accepting(&self, indices: impl IntoIterator<Item = usize>) -> Self {
        let wanted: BTreeSet<usize> = indices.into_iter().collect();
        Self {
            label: self.label.clone(),
            author: self.author,
            changes: self
                .changes
                .iter()
                .enumerate()
                .filter(|(index, _)| wanted.contains(index))
                .map(|(_, change)| change.clone())
                .collect(),
        }
    }
}

/// The undo information. The return value of [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub struct Undo {
    pub label: String,
    changes: Vec<Change>,
}

impl Undo {
    /// `label` without the "Undo: " that [`Undo::revert`] puts in front of it
    /// each time, so that a redo can be named after the operation itself.
    ///
    /// Here, next to the code that adds the prefix, so that the two cannot
    /// drift apart and no caller has to know the wording.
    #[must_use]
    pub fn original_label(label: &str) -> &str {
        let prefix = tr!("Undo: {label}", label = "");
        let mut rest = label;
        while let Some(stripped) = rest.strip_prefix(prefix.as_str()) {
            rest = stripped;
        }
        rest
    }

    /// Performs the undo.
    pub fn revert(self, board: &mut Board) -> Result<Undo, ApplyError> {
        // An undo is treated as a person's operation. It would be a problem if protected things could not be put back.
        apply(
            board,
            &ChangeSet {
                label: tr!("Undo: {label}", label = self.label),
                author: Author::Human,
                changes: self.changes,
            },
        )
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Combines two steps applied one after the other so that they are undone in one step. `later` is the one applied second.
    ///
    /// For an operation such as **creating a new net and putting a pin into it**, the next
    /// change cannot be written until the ID of the created net is known. It is applied in
    /// two parts, and undone in one step.
    #[must_use]
    pub fn followed_by(mut self, later: Undo) -> Undo {
        // An undo is applied in reverse order. The one applied later is put back first
        let mut changes = later.changes;
        changes.append(&mut self.changes);
        Undo {
            label: self.label,
            changes,
        }
    }
}

/// Why applying failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApplyError {
    #[error("pad unavailable for manual editing")]
    InvalidPad,
    #[error("{object:?} is protected and cannot be changed by an operation of {author:?}")]
    Protected { object: ObjectRef, author: Author },
    #[error("{object:?} was not found")]
    Missing { object: ObjectRef },
    #[error("{layer} still has copper or a keepout, and the new stackup has no such layer")]
    LayerInUse {
        layer: copperweft_model::CopperLayer,
    },
}

/// Reflects the changes in the board.
///
/// **Every change is checked before any is applied.** It never fails part-way and leaves the board in a half-applied state.
/// The returned [`Undo`] puts everything back.
pub fn apply(board: &mut Board, set: &ChangeSet) -> Result<Undo, ApplyError> {
    // 1. Check everything first
    let automatic = set.author.is_regenerable();
    for change in &set.changes {
        if let Change::SetOpenings {
            footprint, index, ..
        } = change
            && (automatic
                || board
                    .footprints
                    .get(*footprint)
                    .and_then(|fp| fp.pads.get(*index))
                    .is_none())
        {
            return Err(ApplyError::InvalidPad);
        }
        if let Change::SetStackup { stackup, .. } = change
            && let Some(layer) = layers_in_the_way(board, stackup).first()
        {
            return Err(ApplyError::LayerInUse { layer: *layer });
        }
        let Some(object) = change.operates_on_existing() else {
            continue;
        };
        if !exists(board, object) {
            return Err(ApplyError::Missing { object });
        }
        if !automatic {
            continue;
        }
        // Removal and modification are guarded by different criteria (see the documentation of Provenance)
        let refused = if change.is_destructive() {
            is_delete_protected(board, object)
        } else {
            is_modify_protected(board, object)
        };
        if refused {
            return Err(ApplyError::Protected {
                object,
                author: set.author,
            });
        }
    }

    // 2. Apply, recording the inverse operations
    let mut inverse = Vec::with_capacity(set.changes.len());
    for change in &set.changes {
        inverse.push(apply_one(board, change));
    }
    // Put back in reverse order
    inverse.reverse();

    Ok(Undo {
        label: set.label.clone(),
        changes: inverse,
    })
}

/// The layers that hold something and would have nowhere to go if the board's
/// stackup became `stackup` (in order, each once). Empty means the change can
/// be made.
///
/// Tracks, vias (either end), zones and keepouts limited to named layers all
/// count. Pads do not: which layers a pad is on is worked out from the stackup.
pub fn layers_in_the_way(board: &Board, stackup: &copperweft_model::Stackup) -> Vec<CopperLayer> {
    let mut used: BTreeSet<CopperLayer> = BTreeSet::new();
    used.extend(board.tracks.values().map(|track| track.layer));
    for via in board.vias.values() {
        used.extend([via.from, via.to]);
    }
    for zone in board.zones.values() {
        used.extend(zone.layers.iter().copied());
    }
    for keepout in board.keepouts.values() {
        if let copperweft_model::KeepoutScope::Layers { layers } = &keepout.scope {
            used.extend(layers.iter().copied());
        }
    }
    used.into_iter()
        .filter(|layer| board.stackup.has(*layer))
        .filter(|layer| board.stackup.layer_in(*layer, stackup).is_none())
        .collect()
}

fn exists(board: &Board, object: ObjectRef) -> bool {
    match object {
        ObjectRef::Track(id) => board.tracks.contains(id),
        ObjectRef::Via(id) => board.vias.contains(id),
        ObjectRef::Zone(id) => board.zones.contains(id),
        ObjectRef::Component(id) => board.components.contains(id),
    }
}

/// Whether it is protected from removal and regeneration.
fn is_delete_protected(board: &Board, object: ObjectRef) -> bool {
    with_provenance(board, object, copperweft_model::Provenance::is_protected)
}

/// Whether it is protected from move and lock operations.
fn is_modify_protected(board: &Board, object: ObjectRef) -> bool {
    with_provenance(
        board,
        object,
        copperweft_model::Provenance::is_modification_protected,
    )
}

fn with_provenance(
    board: &Board,
    object: ObjectRef,
    check: fn(&copperweft_model::Provenance) -> bool,
) -> bool {
    match object {
        ObjectRef::Track(id) => board.tracks.get(id).is_some_and(|t| check(&t.provenance)),
        ObjectRef::Via(id) => board.vias.get(id).is_some_and(|v| check(&v.provenance)),
        ObjectRef::Zone(id) => board.zones.get(id).is_some_and(|z| check(&z.provenance)),
        ObjectRef::Component(id) => board
            .components
            .get(id)
            .is_some_and(|c| check(&c.provenance)),
    }
}

/// Applies one change and returns its inverse operation.
fn apply_one(board: &mut Board, change: &Change) -> Change {
    match change {
        Change::AddTrack { id, track } => {
            let id = match id {
                Some(id) => {
                    board.tracks.insert_with_id(*id, (**track).clone());
                    *id
                }
                None => board.tracks.insert((**track).clone()),
            };
            Change::RemoveTrack { id }
        }
        Change::RemoveTrack { id } => {
            let track = board.tracks.remove(*id).expect("already checked");
            Change::AddTrack {
                id: Some(*id),
                track: Box::new(track),
            }
        }
        Change::AddNet { id, name, role } => {
            let net = copperweft_model::Net::new(name.clone()).with_role(*role);
            let id = match id {
                Some(id) => {
                    board.netlist.insert_with_id(*id, net);
                    *id
                }
                None => board.netlist.add(net),
            };
            Change::RemoveNet { id }
        }
        Change::RemoveNet { id } => {
            let (name, role) = board
                .netlist
                .get(*id)
                .map_or_else(Default::default, |net| (net.name.clone(), net.role));
            board.netlist.remove(*id);
            Change::AddNet {
                id: Some(*id),
                name,
                role,
            }
        }
        Change::SetOutline { outline } => Change::SetOutline {
            outline: std::mem::replace(&mut board.outline, outline.clone()),
        },
        Change::SetStackup { stackup, fills } => {
            let before = std::mem::replace(&mut board.stackup, (**stackup).clone());
            let after = &board.stackup;
            // Checked before anything was applied: every layer in use has
            // somewhere to go. A layer that somehow does not is left as it is
            // rather than moved somewhere arbitrary.
            let moved = |layer: CopperLayer| before.layer_in(layer, after).unwrap_or(layer);
            for track in board.tracks.values_mut() {
                track.layer = moved(track.layer);
            }
            for via in board.vias.values_mut() {
                via.from = moved(via.from);
                via.to = moved(via.to);
            }
            let mut old_fills = std::collections::BTreeMap::new();
            for (id, zone) in board.zones.iter_mut() {
                for layer in &mut zone.layers {
                    *layer = moved(*layer);
                }
                if let Some(fill) = zone.filled.take() {
                    old_fills.insert(*id, fill);
                }
                zone.filled = fills.get(id).cloned();
            }
            for keepout in board.keepouts.values_mut() {
                if let copperweft_model::KeepoutScope::Layers { layers } = &mut keepout.scope {
                    for layer in layers {
                        *layer = moved(*layer);
                    }
                }
            }
            Change::SetStackup {
                stackup: Box::new(before),
                fills: old_fills,
            }
        }
        Change::AddKeepout { id, keepout } => {
            let id = match id {
                Some(id) => {
                    board.keepouts.insert_with_id(*id, (**keepout).clone());
                    *id
                }
                None => board.keepouts.insert((**keepout).clone()),
            };
            Change::RemoveKeepout { id }
        }
        Change::RemoveKeepout { id } => match board.keepouts.remove(*id) {
            Some(keepout) => Change::AddKeepout {
                id: Some(*id),
                keepout: Box::new(keepout),
            },
            None => Change::RemoveKeepout { id: *id },
        },
        Change::SetNetRole { id, role } => {
            let net = board.netlist.get_mut(*id).expect("already checked");
            let previous = Change::SetNetRole {
                id: *id,
                role: net.role,
            };
            net.role = *role;
            previous
        }
        Change::AssignPin { pin, net } => {
            // Remember where it was before moving it
            let was = board
                .netlist
                .iter()
                .find(|(_, have)| have.pins.iter().any(|held| held.pin == *pin))
                .map(|(id, _)| id);
            for have in board.netlist.nets_mut() {
                have.pins.retain(|held| held.pin != *pin);
            }
            if let Some(net) = net
                && let Some(target) = board.netlist.get_mut(*net)
            {
                target.pins.push(copperweft_model::NetPin::new(pin.clone()));
            }
            Change::AssignPin {
                pin: pin.clone(),
                net: was,
            }
        }
        Change::AddComponent { id, component } => {
            let id = match id {
                Some(id) => {
                    board.components.insert_with_id(*id, (**component).clone());
                    *id
                }
                None => board.components.insert((**component).clone()),
            };
            Change::RemoveComponent { id }
        }
        Change::RemoveComponent { id } => {
            let component = board.components.remove(*id).expect("already checked");
            Change::AddComponent {
                id: Some(*id),
                component: Box::new(component),
            }
        }
        Change::AddVia { id, via } => {
            let id = match id {
                Some(id) => {
                    board.vias.insert_with_id(*id, (**via).clone());
                    *id
                }
                None => board.vias.insert((**via).clone()),
            };
            Change::RemoveVia { id }
        }
        Change::RemoveVia { id } => {
            let via = board.vias.remove(*id).expect("already checked");
            Change::AddVia {
                id: Some(*id),
                via: Box::new(via),
            }
        }
        Change::AddZone { id, zone } => {
            let id = match id {
                Some(id) => {
                    board.zones.insert_with_id(*id, (**zone).clone());
                    *id
                }
                None => board.zones.insert((**zone).clone()),
            };
            Change::RemoveZone { id }
        }
        Change::RemoveZone { id } => {
            let zone = board.zones.remove(*id).expect("already checked");
            Change::AddZone {
                id: Some(*id),
                zone: Box::new(zone),
            }
        }
        Change::ReshapeTrack {
            id,
            points,
            provenance,
        } => {
            let track = board.tracks.get_mut(*id).expect("already checked");
            Change::ReshapeTrack {
                id: *id,
                points: std::mem::replace(&mut track.points, points.clone()),
                provenance: std::mem::replace(&mut track.provenance, provenance.clone()),
            }
        }
        Change::MoveVia { id, at } => {
            let via = board.vias.get_mut(*id).expect("already checked");
            Change::MoveVia {
                id: *id,
                at: std::mem::replace(&mut via.at, *at),
            }
        }
        Change::MoveComponent { id, at, rotation } => {
            let component = board.components.get_mut(*id).expect("already checked");
            let previous = Change::MoveComponent {
                id: *id,
                at: component.at,
                rotation: component.rotation,
            };
            component.at = *at;
            component.rotation = *rotation;
            previous
        }
        Change::SetLocked { object, locked } => {
            let previous = set_locked(board, *object, *locked);
            Change::SetLocked {
                object: *object,
                locked: previous,
            }
        }
        Change::SetZoneNet { id, net, filled } => {
            let zone = board.zones.get_mut(*id).expect("already checked");
            let previous = Change::SetZoneNet {
                id: *id,
                net: zone.net,
                filled: zone.filled.take(),
            };
            zone.net = *net;
            zone.filled.clone_from(filled);
            previous
        }
        Change::SetComponentSide { id, side } => {
            let component = board.components.get_mut(*id).expect("already checked");
            let previous = Change::SetComponentSide {
                id: *id,
                side: component.side,
            };
            component.side = *side;
            previous
        }
        Change::SetOpenings {
            footprint,
            index,
            mask,
            paste,
            no_mask,
            no_paste,
            local_openings,
        } => {
            let pad = &mut board
                .footprints
                .get_mut(*footprint)
                .expect("validated footprint")
                .pads[*index];
            Change::SetOpenings {
                footprint: *footprint,
                index: *index,
                mask: std::mem::replace(&mut pad.mask_expansion, *mask),
                paste: std::mem::replace(&mut pad.paste_expansion, *paste),
                no_mask: std::mem::replace(&mut pad.no_mask, *no_mask),
                local_openings: std::mem::replace(&mut pad.local_openings, *local_openings),
                no_paste: std::mem::replace(&mut pad.no_paste, *no_paste),
            }
        }
        Change::SetSilkOffset { id, offset } => {
            let component = board.components.get_mut(*id).expect("already checked");
            Change::SetSilkOffset {
                id: *id,
                offset: std::mem::replace(&mut component.silk_offset, *offset),
            }
        }
        Change::SetComponentInfo {
            id,
            value,
            dnp,
            sourcing,
        } => {
            let component = board.components.get_mut(*id).expect("already checked");
            let previous = Change::SetComponentInfo {
                id: *id,
                value: std::mem::replace(&mut component.value, value.clone()),
                dnp: std::mem::replace(&mut component.dnp, *dnp),
                sourcing: component.sourcing.take().map(Box::new),
            };
            component.sourcing = sourcing.as_deref().cloned();
            previous
        }
    }
}

fn set_locked(board: &mut Board, object: ObjectRef, locked: bool) -> bool {
    let slot: &mut bool = match object {
        ObjectRef::Track(id) => {
            &mut board
                .tracks
                .get_mut(id)
                .expect("already checked")
                .provenance
                .locked
        }
        ObjectRef::Via(id) => {
            &mut board
                .vias
                .get_mut(id)
                .expect("already checked")
                .provenance
                .locked
        }
        ObjectRef::Zone(id) => {
            &mut board
                .zones
                .get_mut(id)
                .expect("already checked")
                .provenance
                .locked
        }
        ObjectRef::Component(id) => {
            &mut board
                .components
                .get_mut(id)
                .expect("already checked")
                .provenance
                .locked
        }
    };
    let previous = *slot;
    *slot = locked;
    previous
}

/// The summary of a diff. A person looks at it before committing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Diff {
    pub added_tracks: usize,
    pub removed_tracks: usize,
    pub added_vias: usize,
    pub removed_vias: usize,
    pub added_zones: usize,
    pub removed_zones: usize,
    pub added_components: usize,
    pub removed_components: usize,
    pub moved_components: usize,
    /// Tracks whose shape changes (an edge was dragged, or they followed a component).
    pub reshaped_tracks: usize,
    pub moved_vias: usize,
    pub lock_changes: usize,
    /// Creating nets and assigning pins.
    pub net_changes: usize,
    /// Changing the net a zone connects to.
    pub zone_changes: usize,
    /// Rewriting a component's value and part number.
    pub part_changes: usize,
    /// Changes to the board outline and keepouts.
    pub board_changes: usize,
    /// The total length of the tracks added.
    pub added_length: Nm,
    /// The total length of the tracks removed.
    pub removed_length: Nm,
    /// The nets affected.
    pub touched_nets: BTreeSet<NetId>,
}

impl Diff {
    /// The total number of changes.
    pub fn total(&self) -> usize {
        self.net_changes
            + self.added_components
            + self.removed_components
            + self.added_tracks
            + self.removed_tracks
            + self.added_vias
            + self.removed_vias
            + self.added_zones
            + self.removed_zones
            + self.moved_components
            + self.lock_changes
            + self.zone_changes
            + self.part_changes
            + self.board_changes
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
}

/// Finds out what would happen if the changes were applied, without applying them.
pub fn diff(board: &Board, set: &ChangeSet) -> Diff {
    let mut out = Diff::default();
    let mut note_net = |net: Option<NetId>| {
        if let Some(net) = net {
            out.touched_nets.insert(net);
        }
    };

    for change in &set.changes {
        match change {
            Change::AddTrack { track, .. } => {
                out.added_tracks += 1;
                out.added_length += track.length();
                note_net(track.net);
            }
            Change::RemoveTrack { id } => {
                out.removed_tracks += 1;
                if let Some(track) = board.tracks.get(*id) {
                    out.removed_length += track.length();
                    note_net(track.net);
                }
            }
            Change::AddVia { via, .. } => {
                out.added_vias += 1;
                note_net(via.net);
            }
            Change::RemoveVia { id } => {
                out.removed_vias += 1;
                if let Some(via) = board.vias.get(*id) {
                    note_net(via.net);
                }
            }
            Change::AddNet { .. }
            | Change::RemoveNet { .. }
            | Change::AssignPin { .. }
            | Change::SetNetRole { .. } => {
                out.net_changes += 1;
            }
            Change::AddComponent { .. } => out.added_components += 1,
            Change::RemoveComponent { .. } => out.removed_components += 1,
            Change::AddZone { zone, .. } => {
                out.added_zones += 1;
                note_net(zone.net);
            }
            Change::RemoveZone { id } => {
                out.removed_zones += 1;
                if let Some(zone) = board.zones.get(*id) {
                    note_net(zone.net);
                }
            }
            Change::MoveComponent { .. } => out.moved_components += 1,
            Change::ReshapeTrack { id, .. } => {
                out.reshaped_tracks += 1;
                if let Some(track) = board.tracks.get(*id) {
                    note_net(track.net);
                }
            }
            Change::MoveVia { id, .. } => {
                out.moved_vias += 1;
                if let Some(via) = board.vias.get(*id) {
                    note_net(via.net);
                }
            }
            Change::SetLocked { .. } => out.lock_changes += 1,
            Change::SetSilkOffset { .. } | Change::SetComponentInfo { .. } => out.part_changes += 1,
            Change::SetComponentSide { .. } => out.moved_components += 1,
            Change::SetOpenings { .. }
            | Change::SetOutline { .. }
            | Change::SetStackup { .. }
            | Change::AddKeepout { .. }
            | Change::RemoveKeepout { .. } => out.board_changes += 1,
            Change::SetZoneNet { id, net, .. } => {
                out.zone_changes += 1;
                note_net(*net);
                if let Some(zone) = board.zones.get(*id) {
                    note_net(zone.net);
                }
            }
        }
    }
    out
}

/// Builds the changes that lock or unlock the given objects.
///
/// Serves "lock everything a person touched at once" (DESIGN.md, "Locking"). Objects
/// that are not on the board are left out; the changes come in a fixed order whatever
/// order the objects were given in.
pub fn plan_lock(
    board: &Board,
    objects: impl IntoIterator<Item = ObjectRef>,
    locked: bool,
) -> ChangeSet {
    let label = if locked { tr!("Lock") } else { tr!("Unlock") };
    let mut set = ChangeSet::new(label, Author::Human);
    let objects: BTreeSet<ObjectRef> = objects.into_iter().collect();
    for object in objects {
        let exists = match object {
            ObjectRef::Track(id) => board.tracks.contains(id),
            ObjectRef::Via(id) => board.vias.contains(id),
            ObjectRef::Zone(id) => board.zones.contains(id),
            ObjectRef::Component(id) => board.components.contains(id),
        };
        if exists {
            set.push(Change::SetLocked { object, locked });
        }
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Aabb, Contour, Point};
    use copperweft_model::{CopperLayer, Footprint, Provenance};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn rect(x0: &str, y0: &str, x1: &str, y1: &str) -> Contour {
        Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1)))
    }

    fn track(y: &str, provenance: Provenance) -> Track {
        Track::segment(p("0", y), p("5", y), mm("0.15").unwrap(), CopperLayer(0))
            .with_provenance(provenance)
    }

    /// One by a person + two automatic + one locked automatic.
    fn mixed_board() -> (Board, Vec<TrackId>) {
        let mut board = Board::new();
        let ids = vec![
            board.add_track(track("0", Provenance::human())),
            board.add_track(track("1", Provenance::generated(Author::AutoRoute))),
            board.add_track(track("2", Provenance::generated(Author::AutoRoute))),
            board.add_track(track(
                "3",
                Provenance::generated(Author::AutoRoute).locked(),
            )),
        ];
        (board, ids)
    }

    #[test]
    fn a_change_set_does_not_touch_the_board_until_applied() {
        let (mut board, _) = mixed_board();
        let before = board.clone();
        let set = ChangeSet::new("add", Author::AutoRoute).with(Change::add_track(track(
            "9",
            Provenance::generated(Author::AutoRoute),
        )));

        // Looking at the diff does not change the board
        let summary = diff(&board, &set);
        assert_eq!(summary.added_tracks, 1);
        assert_eq!(board, before);

        // It changes only once committed
        apply(&mut board, &set).expect("apply");
        assert_ne!(board, before);
        assert_eq!(board.tracks.len(), 5);
    }

    #[test]
    fn applying_returns_an_undo_that_restores_the_board() {
        let (mut board, ids) = mixed_board();
        let before = board.clone();

        let set = ChangeSet::new("remove two, add one", Author::AutoRoute)
            .with(Change::RemoveTrack { id: ids[1] })
            .with(Change::RemoveTrack { id: ids[2] })
            .with(Change::add_track(track(
                "9",
                Provenance::generated(Author::AutoRoute),
            )));

        let undo = apply(&mut board, &set).expect("apply");
        assert_eq!(board.tracks.len(), 3);

        undo.revert(&mut board).expect("undo");
        assert_eq!(board, before, "undo does not put it back as it was");
    }

    #[test]
    fn undo_restores_the_original_ids() {
        let (mut board, ids) = mixed_board();
        let set =
            ChangeSet::new("remove", Author::AutoRoute).with(Change::RemoveTrack { id: ids[1] });
        let undo = apply(&mut board, &set).expect("apply");
        assert!(!board.tracks.contains(ids[1]));

        undo.revert(&mut board).expect("undo");
        assert!(board.tracks.contains(ids[1]), "the ID has changed");
    }

    #[test]
    fn undo_can_itself_be_undone() {
        let (mut board, ids) = mixed_board();
        let after_remove = {
            let set = ChangeSet::new("remove", Author::AutoRoute)
                .with(Change::RemoveTrack { id: ids[1] });
            let undo = apply(&mut board, &set).expect("apply");
            let snapshot = board.clone();
            let redo = undo.revert(&mut board).expect("undo");
            redo.revert(&mut board).expect("redo");
            snapshot
        };
        assert_eq!(board, after_remove, "redo does not bring it back");
    }

    /// ★ Automatic processing cannot remove protected things.
    #[test]
    fn automatic_changes_cannot_remove_protected_objects() {
        let (mut board, ids) = mixed_board();
        let before = board.clone();

        for protected in [ids[0], ids[3]] {
            let set = ChangeSet::new("remove", Author::AutoRoute)
                .with(Change::RemoveTrack { id: protected });
            let error = apply(&mut board, &set).expect_err("should be refused");
            assert!(matches!(error, ApplyError::Protected { .. }), "{error}");
            assert_eq!(board, before, "the board changed although it was refused");
        }
    }

    #[test]
    fn a_human_can_remove_anything() {
        let (mut board, ids) = mixed_board();
        let set = ChangeSet::new("remove", Author::Human).with(Change::RemoveTrack { id: ids[0] });
        apply(&mut board, &set).expect("a person's operation goes through");
        assert_eq!(board.tracks.len(), 3);
    }

    /// Every change is checked first. It never fails part-way and gets half applied.
    #[test]
    fn a_rejected_change_set_leaves_the_board_untouched() {
        let (mut board, ids) = mixed_board();
        let before = board.clone();

        let set = ChangeSet::new("remove", Author::AutoRoute)
            .with(Change::RemoveTrack { id: ids[1] }) // this one can be removed
            .with(Change::RemoveTrack { id: ids[0] }); // this one is protected

        assert!(apply(&mut board, &set).is_err());
        assert_eq!(board, before, "only the first change was applied");
    }

    #[test]
    fn a_missing_object_is_reported() {
        let (mut board, _) = mixed_board();
        let set = ChangeSet::new("remove", Author::Human).with(Change::RemoveTrack {
            id: TrackId::from_raw(999),
        });
        assert!(matches!(
            apply(&mut board, &set),
            Err(ApplyError::Missing { .. })
        ));
    }

    /// ★ Look at the diff and accept only part of it.
    #[test]
    fn a_change_set_can_be_partially_accepted() {
        let (mut board, _) = mixed_board();
        let set = ChangeSet::new("propose three", Author::AutoRoute)
            .with(Change::add_track(track(
                "10",
                Provenance::generated(Author::AutoRoute),
            )))
            .with(Change::add_track(track(
                "11",
                Provenance::generated(Author::AutoRoute),
            )))
            .with(Change::add_track(track(
                "12",
                Provenance::generated(Author::AutoRoute),
            )));

        // Accept only the first and the third
        let accepted = set.accepting([0, 2]);
        assert_eq!(accepted.len(), 2);
        apply(&mut board, &accepted).expect("apply");
        assert_eq!(board.tracks.len(), 6, "4 + 2");
    }

    #[test]
    fn the_diff_summarises_what_will_change() {
        let (board, ids) = mixed_board();
        let net = NetId::from_raw(7);
        let set = ChangeSet::new("swap", Author::AutoRoute)
            .with(Change::RemoveTrack { id: ids[1] })
            .with(Change::add_track(
                track("9", Provenance::generated(Author::AutoRoute)).with_net(net),
            ));

        let summary = diff(&board, &set);
        assert_eq!(summary.removed_tracks, 1);
        assert_eq!(summary.added_tracks, 1);
        assert_eq!(summary.total(), 2);
        assert_eq!(summary.added_length, mm("5").unwrap());
        assert_eq!(summary.removed_length, mm("5").unwrap());
        assert!(summary.touched_nets.contains(&net));
    }

    /// ★ Once locked, it is protected from later automatic processing.
    #[test]
    fn locking_protects_an_object_from_later_automatic_runs() {
        let mut board = Board::new();
        let id = board.add_track(track("0", Provenance::generated(Author::AutoRoute)));

        // Before the lock it is up for discarding
        assert_eq!(board.regenerable_tracks().count(), 1);

        // Lock it
        let lock = plan_lock(&board, [ObjectRef::Track(id)], true);
        let undo = apply(&mut board, &lock).expect("lock");
        assert!(board.tracks.get(id).unwrap().provenance.locked);

        // After the lock it is no longer up for discarding
        assert_eq!(
            board.regenerable_tracks().count(),
            0,
            "still up for discarding although it was locked"
        );

        // Unlocking brings it back
        undo.revert(&mut board).expect("unlock");
        assert_eq!(board.regenerable_tracks().count(), 1);
    }

    #[test]
    fn moving_a_component_is_undoable() {
        let mut board = Board::new();
        let footprint = board.add_footprint(Footprint::new("0402"));
        let id = board.add_component(Component::new("C1", footprint, p("1", "1")));

        let set = ChangeSet::new("move", Author::AutoPlace).with(Change::MoveComponent {
            id,
            at: p("5", "5"),
            rotation: Angle::DEG_90,
        });
        let undo = apply(&mut board, &set).expect("apply");
        assert_eq!(board.components.get(id).unwrap().at, p("5", "5"));
        assert_eq!(board.components.get(id).unwrap().rotation, Angle::DEG_90);

        undo.revert(&mut board).expect("undo");
        assert_eq!(board.components.get(id).unwrap().at, p("1", "1"));
        assert_eq!(board.components.get(id).unwrap().rotation, Angle::ZERO);
    }

    #[test]
    fn a_locked_component_cannot_be_moved_automatically() {
        let mut board = Board::new();
        let footprint = board.add_footprint(Footprint::new("0402"));
        let id = board.add_component(Component::new("C1", footprint, p("1", "1")));
        board.components.get_mut(id).unwrap().provenance = Provenance::human();

        let set = ChangeSet::new("move", Author::AutoPlace).with(Change::MoveComponent {
            id,
            at: p("5", "5"),
            rotation: Angle::ZERO,
        });
        assert!(matches!(
            apply(&mut board, &set),
            Err(ApplyError::Protected { .. })
        ));
        assert_eq!(board.components.get(id).unwrap().at, p("1", "1"));
    }

    #[test]
    fn an_empty_change_set_is_a_no_op() {
        let (mut board, _) = mixed_board();
        let before = board.clone();
        let set = ChangeSet::new("do nothing", Author::AutoRoute);
        assert!(set.is_empty());
        assert!(diff(&board, &set).is_empty());
        let undo = apply(&mut board, &set).expect("apply");
        assert!(undo.is_empty());
        assert_eq!(board, before);
    }

    /// **Changing the net a zone connects to can also be undone as one step.** Written
    /// directly, without going into the history, Ctrl+Z would put back a different,
    /// earlier operation instead.
    #[test]
    fn a_zone_net_change_is_undone_with_its_fill() {
        let mut board = Board::new();
        let gnd = board.netlist.add(copperweft_model::Net::new("GND"));
        let vdd = board.netlist.add(copperweft_model::Net::new("VDD"));
        let mut zone = Zone::new(
            rect("0", "0", "5", "5"),
            vec![CopperLayer(0)],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        );
        zone.net = Some(gnd);
        zone.filled = Some(vec![copperweft_geom::Polygon::new(rect(
            "1", "1", "4", "4",
        ))]);
        let id = board.zones.insert(zone);
        let before = board.clone();

        let set = ChangeSet::new("zone net", Author::Human).with(Change::SetZoneNet {
            id,
            net: Some(vdd),
            filled: None,
        });
        assert_eq!(diff(&board, &set).total(), 1);
        let undo = apply(&mut board, &set).expect("apply");
        let zone = board.zones.get(id).expect("zone");
        assert_eq!(zone.net, Some(vdd));
        assert!(zone.filled.is_none(), "the fill of the old net remained");

        undo.revert(&mut board).expect("undo");
        assert_eq!(board, before, "the fill is not put back");
    }

    /// **A component's value and part number can also be undone as one step.** A component
    /// that had no sourcing information goes back to "none" on undo.
    #[test]
    fn component_info_is_undone_exactly() {
        let mut board = Board::new();
        let fp = board.footprints.insert(Footprint::new("QFN"));
        let id = board
            .components
            .insert(copperweft_model::Component::new("U1", fp, p("0", "0")));
        let before = board.clone();
        let sourcing = copperweft_model::Sourcing {
            mpn: Some("REG-3V3-QFN24".into()),
            ..copperweft_model::Sourcing::default()
        };
        let set = ChangeSet::new("component info", Author::Human).with(Change::SetComponentInfo {
            id,
            value: "REG-3V3".into(),
            dnp: true,
            sourcing: Some(Box::new(sourcing.clone())),
        });
        assert_eq!(diff(&board, &set).total(), 1);
        let undo = apply(&mut board, &set).expect("apply");
        let part = board.components.get(id).expect("component");
        assert_eq!(part.value, "REG-3V3");
        assert!(part.dnp);
        assert_eq!(part.sourcing.as_ref(), Some(&sourcing));
        undo.revert(&mut board).expect("undo");
        assert_eq!(board, before);
    }

    #[test]
    fn undo_manual_silk_restores_automatic_position() {
        let mut board = Board::new();
        let fp = board.footprints.insert(Footprint::new("QFN"));
        let id = board
            .components
            .insert(copperweft_model::Component::new("U1", fp, p("0", "0")));
        let before = board.clone();
        let offset = Some(p("-2", "3").to_vec().into());
        let set = ChangeSet::new("silk", Author::Human).with(Change::SetSilkOffset { id, offset });
        let undo = apply(&mut board, &set).unwrap();
        assert_eq!(board.components.get(id).unwrap().silk_offset, offset);
        undo.revert(&mut board).unwrap();
        assert_eq!(board, before);
    }

    /// **The role of a net can also be undone as one step.** Bringing back a removed net brings back its role too.
    #[test]
    fn a_net_role_is_undone_and_survives_remove_and_restore() {
        use copperweft_model::NetRole;
        let mut board = Board::new();
        let set = ChangeSet::new("net", Author::Human).with(Change::AddNet {
            id: None,
            name: "ANT".into(),
            role: NetRole::Rf,
        });
        apply(&mut board, &set).expect("create");
        let id = board.netlist.find_by_name("ANT").expect("ANT").0;
        assert_eq!(board.netlist.get(id).unwrap().role, NetRole::Rf);

        let change = ChangeSet::new("role", Author::Human).with(Change::SetNetRole {
            id,
            role: NetRole::Ground,
        });
        let undo = apply(&mut board, &change).expect("change");
        assert_eq!(board.netlist.get(id).unwrap().role, NetRole::Ground);
        undo.revert(&mut board).expect("put back");
        assert_eq!(board.netlist.get(id).unwrap().role, NetRole::Rf);

        let remove = ChangeSet::new("remove", Author::Human).with(Change::RemoveNet { id });
        let undo = apply(&mut board, &remove).expect("remove");
        undo.revert(&mut board).expect("put back");
        assert_eq!(
            board.netlist.get(id).unwrap().role,
            NetRole::Rf,
            "the role was lost"
        );
    }

    /// **The board outline and keepouts can also be undone as one step.**
    #[test]
    fn outline_and_keepouts_are_undone() {
        let mut board = Board::new();
        let before = board.clone();
        let keepout = copperweft_model::Keepout::antenna("ANT", rect("0", "24", "30", "30"));
        let set = ChangeSet::new("outline and keepout", Author::Human)
            .with(Change::SetOutline {
                outline: vec![rect("0", "0", "30", "30")],
            })
            .with(Change::AddKeepout {
                id: None,
                keepout: Box::new(keepout),
            });
        assert_eq!(diff(&board, &set).total(), 2);
        let undo = apply(&mut board, &set).expect("apply");
        assert_eq!(board.outline.len(), 1);
        assert_eq!(board.keepouts.len(), 1);
        let id = *board.keepouts.iter().next().unwrap().0;

        let remove = ChangeSet::new("remove", Author::Human).with(Change::RemoveKeepout { id });
        let back = apply(&mut board, &remove).expect("remove");
        assert!(board.keepouts.is_empty());
        back.revert(&mut board).expect("put back");
        assert_eq!(
            board.keepouts.len(),
            1,
            "the removed keepout does not come back"
        );

        undo.revert(&mut board).expect("undo");
        assert_eq!(board, before);
    }

    /// A four-layer board with copper on the top and the bottom, and a through via.
    fn outer_copper() -> Board {
        let mut board = Board::new();
        board.add_track(track("0", Provenance::human()));
        board.add_track(
            Track::segment(
                p("0", "4"),
                p("5", "4"),
                mm("0.15").unwrap(),
                CopperLayer(3),
            )
            .with_provenance(Provenance::human()),
        );
        let via = copperweft_model::Via::through(
            p("5", "0"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            &board.stackup,
        );
        board.vias.insert(via);
        board.zones.insert(Zone::new(
            rect("0", "0", "5", "5"),
            vec![CopperLayer(3)],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        ));
        board
    }

    fn to_layers(count: u8) -> ChangeSet {
        ChangeSet::new("layers", Author::Human).with(Change::SetStackup {
            stackup: Box::new(copperweft_model::Stackup::standard(count)),
            fills: std::collections::BTreeMap::new(),
        })
    }

    /// **The bottom stays the bottom.** What was drawn on the back is still on the back
    /// when layers are added between, and a through via still goes all the way through.
    #[test]
    fn adding_layers_keeps_the_bottom_at_the_bottom() {
        let mut board = outer_copper();
        apply(&mut board, &to_layers(6)).expect("apply");

        assert_eq!(board.stackup.copper_count(), 6);
        let layers: Vec<CopperLayer> = board.tracks.values().map(|track| track.layer).collect();
        assert_eq!(layers, vec![CopperLayer(0), CopperLayer(5)]);
        let via = board.vias.values().next().expect("the via");
        assert_eq!((via.from, via.to), (CopperLayer(0), CopperLayer(5)));
        let zone = board.zones.values().next().expect("the zone");
        assert_eq!(zone.layers, vec![CopperLayer(5)]);
    }

    #[test]
    fn a_four_layer_board_becomes_a_two_layer_one_when_the_inside_is_empty() {
        let mut board = outer_copper();
        apply(&mut board, &to_layers(2)).expect("apply");

        let layers: Vec<CopperLayer> = board.tracks.values().map(|track| track.layer).collect();
        assert_eq!(layers, vec![CopperLayer(0), CopperLayer(1)]);
        let via = board.vias.values().next().expect("the via");
        assert_eq!((via.from, via.to), (CopperLayer(0), CopperLayer(1)));
    }

    /// One undo puts back the layers, the numbering and the zone fill.
    #[test]
    fn a_change_of_layers_is_undone_in_one_step() {
        let mut board = outer_copper();
        let zone = board
            .zones
            .iter()
            .next()
            .map(|(id, _)| *id)
            .expect("the zone");
        board.zones.get_mut(zone).expect("the zone").filled =
            Some(vec![copperweft_geom::Polygon::new(rect(
                "0", "0", "5", "5",
            ))]);
        let before = board.clone();

        let undo = apply(&mut board, &to_layers(8)).expect("apply");
        assert_ne!(board, before);
        // The fill was made for the old layers. It is dropped, not carried over
        assert_eq!(board.zones.get(zone).expect("the zone").filled, None);

        let redo = undo.revert(&mut board).expect("undo");
        assert_eq!(board, before);
        redo.revert(&mut board).expect("redo");
        assert_eq!(board.stackup.copper_count(), 8);
    }

    /// **Nothing is thrown away to make room.** Copper on a layer that would disappear
    /// refuses the change and names the layer; the board is left as it was.
    #[test]
    fn layers_that_still_hold_copper_cannot_be_removed() {
        let mut board = outer_copper();
        board.add_track(
            Track::segment(
                p("0", "2"),
                p("5", "2"),
                mm("0.15").unwrap(),
                CopperLayer(1),
            )
            .with_provenance(Provenance::human()),
        );
        let before = board.clone();

        assert_eq!(
            layers_in_the_way(&board, &copperweft_model::Stackup::standard(2)),
            vec![CopperLayer(1)]
        );
        let error = apply(&mut board, &to_layers(2)).expect_err("must refuse");
        assert!(
            matches!(error, ApplyError::LayerInUse { layer } if layer == CopperLayer(1)),
            "{error}"
        );
        assert_eq!(board, before);
        // Adding layers is always possible
        assert!(layers_in_the_way(&board, &copperweft_model::Stackup::standard(6)).is_empty());
    }
}
