//! Editing on the schematic page: connecting and disconnecting pins, adding and removing
//! components, changing values.
//!
//! # Why the schematic can be edited
//!
//! The circuit can also be changed by the AI or through `circuit.json`. But asking in
//! prose, or re-applying a file, for a single step such as "this pin to that net" or
//! "add one decoupling capacitor" is a detour. **What is on screen can be fixed right
//! there.**
//!
//! # Wires are not drawn. Pins are connected
//!
//! The schematic's wires and labels are derived from the netlist every time
//! ([`crate::design`]). So what the wire tool does is not draw a wire but **put two pins
//! into the same net**. The tool decides the path. No wire drawn by the person is kept, so
//! the picture and the circuit cannot disagree.
//!
//! # On the same undo as the board
//!
//! Every edit becomes a [`copperweft_edit::ChangeSet`] and goes into the same history as
//! the edits to the board. Ctrl+Z takes back the last step whichever page it was made on.
//! How the circuit looks on the schematic (where the symbols are placed) lives outside the
//! board, so it is **brought into line with which components exist every time**
//! ([`App::sync_sheet`]): when an undo brings a component back, its symbol returns to
//! where it was.
//!
//! **Moving and rotating a symbol is taken back by the same Ctrl+Z** ([`SheetMove`]). The
//! placement lives outside the board, so it cannot go into the board's history. It is kept
//! separately and put in the same order as the board's steps by "after how many board
//! steps it was made".
//!
//! # Bringing the board up to date
//!
//! The same rule as [`crate::circuit`]: a net that lost a pin has only its machine-routed
//! tracks discarded. Added components are lined up outside the board. Tracks the person
//! routed are not removed.

use std::collections::BTreeSet;

use crate::layout::droppable;
use copperweft_edit::{Author, Change, ChangeSet};
use copperweft_geom::{Aabb, Point};
use copperweft_i18n::tr;
use copperweft_library::Library;
use copperweft_model::{Component, NetId, PinRef, Placed, Sourcing, SymbolInstance};
use copperweft_units::{Angle, Nm};
use eframe::egui;

use crate::{App, theme};

/// The tools of the schematic page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SheetTool {
    /// Select and move.
    #[default]
    Select,
    /// Connect a pin to a pin.
    Wire,
}

impl SheetTool {
    pub(crate) fn label(self) -> &'static str {
        match self {
            SheetTool::Select => tr!("Select"),
            SheetTool::Wire => tr!("Wire"),
        }
    }
}

/// One part of the library (as listed in the "Parts" tab).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shelf {
    pub(crate) mpn: String,
    pub(crate) detail: String,
}

/// How far `at` is from a pin's shaft (`span`). `None` if it is farther than `slop`.
///
/// `along` is **how far past the ends, along the shaft, is still accepted**. The select
/// tool sets it to 0: a small component (a resistor) has a body smaller than `slop`, and
/// clicking the middle of the body would pick a pin. Picking widely only to the sides of
/// the shaft makes a click on the body the component and a click on the pin's line the pin.
fn reach(span: Aabb, at: Point, slop: Nm, along: Nm) -> Option<Nm> {
    let dx = (span.min().x - at.x).max(at.x - span.max().x).max(Nm::ZERO);
    let dy = (span.min().y - at.y).max(at.y - span.max().y).max(Nm::ZERO);
    let lies_along_x = span.max().x - span.min().x >= span.max().y - span.min().y;
    let (lengthwise, sideways) = if lies_along_x { (dx, dy) } else { (dy, dx) };
    (lengthwise <= along && sideways <= slop).then_some(dx + dy)
}

fn text_of(pin: &PinRef) -> String {
    format!("{}.{}", pin.reference, pin.pad)
}

/// Whether this is a name the tool gave (`N12`). A net the person named must not be
/// absorbed into one of these.
fn is_auto_name(name: &str) -> bool {
    name.strip_prefix('N')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

/// One step of moving (or rotating) a symbol on the schematic.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SheetMove {
    pub(crate) reference: String,
    /// The position and rotation before and after the move.
    pub(crate) from: (Point, Angle),
    pub(crate) to: (Point, Angle),
    /// How many undoable board steps there were when it was made. **Its order relative to
    /// the board's steps** is decided by this: if the board has more steps than this, those
    /// steps came later.
    pub(crate) after: usize,
}

impl App {
    /// The pin at this point. `at` is in sheet coordinates. The one whose shaft (body end
    /// to tip) is nearest.
    pub(crate) fn pin_at(&self, at: Point, slop: Nm, along: Nm) -> Option<PinRef> {
        let mut best: Option<(Nm, PinRef)> = None;
        for instance in &self.schematic.symbols {
            let Some(symbol) = self.symbol_named(&instance.symbol) else {
                continue;
            };
            for pin in &symbol.pins {
                let shaft =
                    Aabb::from_corners(instance.pin_body_end(pin), instance.pin_position(pin));
                let Some(distance) = reach(shaft, at, slop, along) else {
                    continue;
                };
                if best.as_ref().is_none_or(|(nearest, _)| distance < *nearest) {
                    best = Some((
                        distance,
                        PinRef::new(instance.reference.clone(), pin.number.clone()),
                    ));
                }
            }
        }
        best.map(|(_, pin)| pin)
    }

    /// The tip of the pin (where the wire leaves).
    pub(crate) fn pin_tip(&self, pin: &PinRef) -> Option<Point> {
        let instance = self.schematic.get(&pin.reference)?;
        let symbol = self.symbol_named(&instance.symbol)?;
        let found = symbol.pins.iter().find(|have| have.number == pin.pad)?;
        Some(instance.pin_position(found))
    }

    /// The pin's function name (`P0.03`).
    fn pin_name(&self, pin: &PinRef) -> String {
        self.schematic
            .get(&pin.reference)
            .and_then(|instance| self.symbol_named(&instance.symbol))
            .and_then(|symbol| symbol.pins.iter().find(|have| have.number == pin.pad))
            .map(|found| found.name.clone())
            .unwrap_or_default()
    }

    /// The net the pin is in.
    pub(crate) fn net_of_pin(&self, pin: &PinRef) -> Option<(NetId, String)> {
        self.board
            .netlist
            .iter()
            .find(|(_, net)| net.pins.iter().any(|held| held.pin == *pin))
            .map(|(id, net)| (id, net.name.clone()))
    }

    /// A description of the pin (shown in the bottom bar and the "Selection" tab).
    pub(crate) fn describe_pin(&self, pin: &PinRef) -> String {
        let name = self.pin_name(pin);
        let net = self.net_of_pin(pin).map_or_else(
            || tr!("not connected to anything").to_owned(),
            |(_, net)| net,
        );
        tr!(
            "{pin} ({name}) — {net}",
            pin = text_of(pin),
            name = name,
            net = net
        )
    }

    /// The changes that discard the machine-routed tracks and vias of these nets.
    /// **Locked ones stay** (`board lock`): they count as copper that is kept.
    fn drop_machine_copper(&self, nets: &BTreeSet<NetId>) -> Vec<Change> {
        let on = |net: Option<NetId>| net.is_some_and(|net| nets.contains(&net));
        let tracks = self
            .board
            .tracks
            .iter()
            .filter(|(_, track)| droppable(&track.provenance) && on(track.net))
            .map(|(id, _)| Change::RemoveTrack { id: *id });
        let vias = self
            .board
            .vias
            .iter()
            .filter(|(_, via)| droppable(&via.provenance) && on(via.net))
            .map(|(id, _)| Change::RemoveVia { id: *id });
        tracks.chain(vias).collect()
    }

    /// Whether this net has copper that is not the machine's to discard (the person's
    /// tracks, the antenna, locked machine tracks, zones).
    fn has_kept_copper(&self, net: NetId) -> bool {
        self.board
            .tracks
            .values()
            .any(|track| track.net == Some(net) && !droppable(&track.provenance))
            || self
                .board
                .vias
                .values()
                .any(|via| via.net == Some(net) && !droppable(&via.provenance))
            || self.board.zones.values().any(|zone| zone.net == Some(net))
    }

    /// Applies the change sets in order and **merges them into one undo step**. If one
    /// cannot be applied, shows the reason in the bottom bar and returns `false`.
    fn sheet_apply(&mut self, sets: Vec<ChangeSet>) -> bool {
        if self.locked() {
            self.status = tr!("Editing is not possible while the AI is working").into();
            return false;
        }
        let mut applied = 0usize;
        for set in sets.iter().filter(|set| !set.is_empty()) {
            if let Err(why) = self.editor.apply_changes(&mut self.board, set) {
                self.status = tr!("Cannot change: {why}", why = why);
                break;
            }
            applied += 1;
        }
        for _ in 1..applied {
            self.editor.join_last_two();
        }
        if applied == 0 {
            return false;
        }
        // When the connections change, the zone cutouts change too
        if !self.board.zones.is_empty() {
            self.refill_zones();
        }
        self.proposal = None;
        self.sync_sheet();
        true
    }

    /// A short note for when the net just connected was not drawn as a wire. Empty if it
    /// was drawn as a wire.
    ///
    /// It says that the pins **are connected** (they get labels with the same name) and why
    /// that did not become a wire.
    fn drawn_note(&mut self, net: &str) -> String {
        self.sheet.invalidate();
        let Some((_, held)) = self.board.netlist.find_by_name(net) else {
            return String::new();
        };
        let held = held.clone();
        let schematic = self.schematic.clone();
        match copperweft_circuit::why_not_wired(self.drawing(), &schematic, &held) {
            Some(why) => tr!(
                ". Connected (labels with the same name), but no wire is drawn: {why}",
                why = why
            ),
            None => String::new(),
        }
    }

    /// Puts two pins into the same net (the schematic's wire tool).
    pub(crate) fn connect_pins_on_sheet(&mut self, from: &PinRef, to: &PinRef) {
        if from == to {
            self.status = tr!("That is the same pin. Click a different pin").into();
            return;
        }
        let (a, b) = (self.net_of_pin(from), self.net_of_pin(to));
        let label = tr!(
            "Connect {from} and {to}",
            from = text_of(from),
            to = text_of(to)
        );
        match (a, b) {
            (Some((a, name)), Some((b, _))) if a == b => {
                self.status = tr!("Already connected ({name})", name = name);
            }
            (None, None) => {
                // Make the new net first, then put the pins in. The ID is not known until
                // it is made, so it takes two steps
                let name = (1..)
                    .map(|number| format!("N{number}"))
                    .find(|name| self.board.netlist.find_by_name(name).is_none())
                    .expect("a free name exists eventually");
                let make = ChangeSet::new(label.clone(), Author::Human).with(Change::AddNet {
                    id: None,
                    name: name.clone(),
                    role: copperweft_model::NetRole::Unknown,
                });
                if !self.sheet_apply(vec![make]) {
                    return;
                }
                let Some((id, _)) = self.board.netlist.find_by_name(&name) else {
                    return;
                };
                let mut join = ChangeSet::new(label, Author::Human);
                for pin in [from, to] {
                    join.push(Change::AssignPin {
                        pin: pin.clone(),
                        net: Some(id),
                    });
                }
                if self.sheet_apply(vec![join]) {
                    self.editor.join_last_two();
                    self.status = tr!(
                        "Connected {from} and {to} (new net {name}){note}",
                        from = text_of(from),
                        to = text_of(to),
                        name = name,
                        note = self.drawn_note(&name)
                    );
                }
            }
            (Some((id, name)), None) | (None, Some((id, name))) => {
                let loose = if self.net_of_pin(from).is_none() {
                    from
                } else {
                    to
                };
                let set = ChangeSet::new(label, Author::Human).with(Change::AssignPin {
                    pin: loose.clone(),
                    net: Some(id),
                });
                if self.sheet_apply(vec![set]) {
                    self.status = tr!(
                        "Connected {pin} to {name}{note}",
                        pin = text_of(loose),
                        name = name,
                        note = self.drawn_note(&name)
                    );
                }
            }
            (Some((a, a_name)), Some((b, b_name))) => {
                // Merge the two nets into one. **Keep the side with the name the person
                // gave, and with the person's copper**
                let swap = (is_auto_name(&a_name) && !is_auto_name(&b_name))
                    || (self.has_kept_copper(b) && !self.has_kept_copper(a));
                let ((keep, keep_name), (gone, gone_name)) = if swap {
                    ((b, b_name), (a, a_name))
                } else {
                    ((a, a_name), (b, b_name))
                };
                if self.has_kept_copper(gone) {
                    self.status = tr!(
                        "Cannot merge {keep} and {gone}: \
                         both have tracks you routed, or zones, on the board. \
                         Remove one of them on the layout page first",
                        keep = keep_name,
                        gone = gone_name
                    );
                    return;
                }
                let mut set = ChangeSet::new(label, Author::Human);
                for change in self.drop_machine_copper(&BTreeSet::from([gone])) {
                    set.push(change);
                }
                let moving: Vec<PinRef> = self
                    .board
                    .netlist
                    .get(gone)
                    .map(|net| net.pins.iter().map(|held| held.pin.clone()).collect())
                    .unwrap_or_default();
                for pin in moving {
                    set.push(Change::AssignPin {
                        pin,
                        net: Some(keep),
                    });
                }
                set.push(Change::RemoveNet { id: gone });
                if self.sheet_apply(vec![set]) {
                    self.status = tr!(
                        "Merged {gone} into {keep} (Ctrl+Z if that is wrong){note}",
                        gone = gone_name,
                        keep = keep_name,
                        note = self.drawn_note(&keep_name)
                    );
                }
            }
        }
    }

    /// Disconnects a pin from its net.
    pub(crate) fn disconnect_pin(&mut self, pin: &PinRef) {
        let Some((net, name)) = self.net_of_pin(pin) else {
            self.status = tr!("{pin} is not connected to anything", pin = text_of(pin));
            return;
        };
        let mut set = ChangeSet::new(
            tr!(
                "Disconnect {pin} from {name}",
                pin = text_of(pin),
                name = name
            ),
            Author::Human,
        );
        // The machine's tracks on a net that lost a pin no longer fit
        for change in self.drop_machine_copper(&BTreeSet::from([net])) {
            set.push(change);
        }
        set.push(Change::AssignPin {
            pin: pin.clone(),
            net: None,
        });
        // Remove a net that became empty (keep it if copper remains; whether it may go is
        // for the person to decide)
        let left = self.board.netlist.get(net).map_or(0, |net| {
            net.pins.iter().filter(|held| held.pin != *pin).count()
        });
        if left == 0 && !self.has_kept_copper(net) {
            set.push(Change::RemoveNet { id: net });
        }
        if self.sheet_apply(vec![set]) {
            self.status = tr!(
                "Disconnected {pin} from {name}",
                pin = text_of(pin),
                name = name
            );
        }
    }

    /// Removes components from the circuit (takes their pins out of the nets and removes
    /// them from the board too).
    pub(crate) fn remove_parts_from_circuit(&mut self, references: &[String]) {
        let ids: Vec<_> = references
            .iter()
            .filter_map(|reference| self.board.component_by_reference(reference))
            .map(|(id, _)| id)
            .collect();
        if ids.is_empty() {
            return;
        }
        let touched: BTreeSet<NetId> = self
            .board
            .netlist
            .iter()
            .filter(|(_, net)| {
                net.pins
                    .iter()
                    .any(|held| references.contains(&held.pin.reference))
            })
            .map(|(id, _)| id)
            .collect();
        let mut set = ChangeSet::new(
            tr!(
                "Remove {references} from the circuit",
                references = references.join(" ")
            ),
            Author::Human,
        );
        for change in self.drop_machine_copper(&touched) {
            set.push(change);
        }
        for net in &touched {
            let Some(held) = self.board.netlist.get(*net) else {
                continue;
            };
            let mut left = 0usize;
            for pin in &held.pins {
                if references.contains(&pin.pin.reference) {
                    set.push(Change::AssignPin {
                        pin: pin.pin.clone(),
                        net: None,
                    });
                } else {
                    left += 1;
                }
            }
            if left == 0 && !self.has_kept_copper(*net) {
                set.push(Change::RemoveNet { id: *net });
            }
        }
        for id in ids {
            set.push(Change::RemoveComponent { id });
        }
        if self.sheet_apply(vec![set]) {
            self.sheet.selected.clear();
            self.status = tr!(
                "Removed {references} from the circuit \
                 (also gone from the board; Ctrl+Z if that is wrong)",
                references = references.join(" ")
            );
        }
    }

    /// Changes a component's value.
    pub(crate) fn set_part_value(&mut self, reference: &str, value: &str) {
        let Some((id, component)) = self.board.component_by_reference(reference) else {
            return;
        };
        if component.value == value {
            self.status = tr!("The value is unchanged").into();
            return;
        }
        let set = ChangeSet::new(
            tr!(
                "Set the value of {reference} to {value}",
                reference = reference,
                value = value
            ),
            Author::Human,
        )
        .with(Change::SetComponentInfo {
            id,
            value: value.to_owned(),
            dnp: component.dnp,
            sourcing: component.sourcing.clone().map(Box::new),
        });
        if self.sheet_apply(vec![set]) {
            self.status = tr!(
                "Changed the value of {reference} to {value}",
                reference = reference,
                value = value
            );
        }
    }

    /// The library beside the project.
    ///
    /// (What the project copied from it is compared with it by
    /// [`footprints_differing_from_library`].)
    pub(crate) fn open_library(&self) -> Result<Library, String> {
        let Some(project) = &self.path else {
            return Err(
                tr!("Save under a name first (the library is kept beside the project)").into(),
            );
        };
        let root = crate::ai::library_beside(project);
        if root.join("parts.json").is_file() {
            Library::open(&root)
        } else {
            Library::create(&root)
        }
        .map_err(|why| tr!("Library {path}: {why}", path = root.display(), why = why))
    }

    /// Reloads the list of the library's parts.
    pub(crate) fn reload_shelf(&mut self) {
        match self.open_library() {
            Ok(library) => {
                self.sheet.shelf = library
                    .parts()
                    .iter()
                    .map(|part| Shelf {
                        mpn: part.mpn.clone(),
                        detail: if part.description.is_empty() {
                            part.footprint.clone()
                        } else {
                            part.description.clone()
                        },
                    })
                    .collect();
                self.sheet.shelf_read = true;
            }
            Err(why) => {
                self.sheet.shelf.clear();
                self.sheet.shelf_read = true;
                self.status = why;
            }
        }
    }

    /// The placement nearest to `at` that does not overlap another symbol.
    ///
    /// **An added component is not always put in the same place (the centre of the
    /// view).** Adding two in a row stacked them exactly, and the lower one could not be
    /// seen (found by using the real program).
    fn free_spot(&self, symbol: &copperweft_model::Symbol, at: Point) -> Point {
        let gap = Nm::new(2_540_000);
        // Rotation is ignored. Estimate with a square whose side is the long side
        let square = |bounds: Aabb, at: Point| {
            let reach = [
                bounds.min().x,
                bounds.min().y,
                bounds.max().x,
                bounds.max().y,
            ]
            .into_iter()
            .map(|value| {
                if value < Nm::ZERO {
                    Nm::ZERO - value
                } else {
                    value
                }
            })
            .fold(gap, Nm::max);
            Aabb::from_corners(
                Point::new(at.x - reach, at.y - reach),
                Point::new(at.x + reach, at.y + reach),
            )
        };
        let taken: Vec<Aabb> = self
            .schematic
            .symbols
            .iter()
            .filter_map(|instance| {
                let held = self.symbol_named(&instance.symbol)?;
                Some(square(held.bounds(), instance.at))
            })
            .collect();
        let mine = square(symbol.bounds(), Point::ORIGIN);
        let step = mine.max().x - mine.min().x + gap;
        // Search for a free place, nearest first (in widening rings)
        for ring in 0..16i64 {
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let spot = crate::design::snapped(Point::new(
                        at.x + Nm::new(step.as_nm() * dx),
                        at.y + Nm::new(step.as_nm() * dy),
                    ));
                    let wanted = square(symbol.bounds(), spot);
                    if !taken.iter().any(|other| other.intersects(wanted)) {
                        return spot;
                    }
                }
            }
        }
        crate::design::snapped(at)
    }

    /// Adds a library part to the circuit. The symbol goes in a free place near the centre
    /// of the view.
    pub(crate) fn add_part_to_circuit(&mut self, mpn: &str, at: Point) -> Option<String> {
        let library = match self.open_library() {
            Ok(library) => library,
            Err(why) => {
                self.status = why;
                return None;
            }
        };
        let Some(entry) = library.find(mpn).cloned() else {
            self.status = tr!("Part {mpn} is not in the library", mpn = mpn);
            return None;
        };
        let (symbol, footprint) = match (
            library.symbol(&entry.symbol),
            library.footprint(&entry.footprint),
        ) {
            (Ok(symbol), Ok(footprint)) => (symbol, footprint),
            (Err(why), _) | (_, Err(why)) => {
                self.status = format!("{mpn}: {why}");
                return None;
            }
        };
        // The reference designator is the prefix with the smallest free number
        let prefix = if symbol.reference_prefix.is_empty() {
            "U".to_owned()
        } else {
            symbol.reference_prefix.clone()
        };
        let reference = (1..)
            .map(|number| format!("{prefix}{number}"))
            .find(|name| self.board.component_by_reference(name).is_none())
            .expect("a free number exists eventually");
        let existing = self
            .board
            .footprints
            .iter()
            .find(|(_, held)| crate::sheet_edit::matches_library(held, &footprint))
            .map(|(id, _)| *id);
        let footprint_id = existing.unwrap_or_else(|| self.board.footprints.insert(footprint));
        let mut component = Component::new(reference.clone(), footprint_id, Point::ORIGIN)
            .with_value(entry.mpn.clone());
        component.sourcing = Some(Sourcing {
            mpn: Some(entry.mpn.clone()),
            manufacturer: (!entry.manufacturer.is_empty()).then(|| entry.manufacturer.clone()),
            description: None,
            stock: None,
            catalog: Some("library".into()),
        });
        let set = ChangeSet::new(
            tr!(
                "Add {reference} ({mpn}) to the circuit",
                reference = reference,
                mpn = mpn
            ),
            Author::Human,
        )
        .with(Change::add_component(component));
        // The project holds the symbol (one with the same name is replaced)
        match self
            .symbols
            .iter_mut()
            .find(|held| held.name == symbol.name)
        {
            Some(held) => *held = symbol.clone(),
            None => self.symbols.push(symbol.clone()),
        }
        let at = self.free_spot(&symbol, at);
        // Put how it looks into the backup first. Once the component exists,
        // [`Self::sync_sheet`] brings it out
        self.sheet.shelved.insert(
            reference.clone(),
            SymbolInstance::new(
                reference.clone(),
                symbol.name.clone(),
                crate::design::snapped(at),
            )
            .placed_by(Placed::Human),
        );
        if !self.sheet_apply(vec![set]) {
            self.sheet.shelved.remove(&reference);
            return None;
        }
        // If there is already a board, line it up outside the board (at the origin it would
        // overlap the components and tracks there)
        self.park_new_parts(std::slice::from_ref(&reference));
        self.invalidate_drc();
        self.sheet.selected = vec![reference.clone()];
        self.sheet.pin = None;
        self.status = tr!(
            "Added {reference} ({mpn}). Connect its pins with the wire tool (W)",
            reference = reference,
            mpn = mpn
        );
        Some(reference)
    }

    /// Brings what is on the schematic into line with the board's components. Does work
    /// only when the edit count has changed.
    ///
    /// **When a component disappears its symbol goes to the backup; when it returns, the
    /// symbol comes out of the backup.** Components may come and go through undo and redo,
    /// and their symbols stay where they were.
    pub(crate) fn sync_sheet(&mut self) {
        let now = self.editor.edits();
        if self.sheet.synced == Some(now) {
            return;
        }
        self.sheet.synced = Some(now);
        let on_board: BTreeSet<String> = self
            .board
            .components
            .values()
            .map(|component| component.reference.clone())
            .collect();
        // Do nothing for a board with no schematic (one that was only imported)
        if self.schematic.is_empty() && self.sheet.shelved.is_empty() {
            return;
        }
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.schematic.symbols)
            .into_iter()
            .partition(|instance| on_board.contains(&instance.reference));
        self.schematic.symbols = kept;
        for instance in gone {
            self.sheet
                .shelved
                .insert(instance.reference.clone(), instance);
        }
        let back: Vec<String> = self
            .sheet
            .shelved
            .keys()
            .filter(|reference| on_board.contains(*reference))
            .cloned()
            .collect();
        for reference in back {
            if self.schematic.get(&reference).is_none()
                && let Some(instance) = self.sheet.shelved.remove(&reference)
            {
                self.schematic.symbols.push(instance);
            }
        }
        // Do not keep pointing at things that are gone
        self.sheet
            .selected
            .retain(|reference| on_board.contains(reference));
        let alive = |pin: &Option<PinRef>| {
            pin.as_ref()
                .is_some_and(|pin| on_board.contains(&pin.reference))
        };
        if !alive(&self.sheet.pin) {
            self.sheet.pin = None;
        }
        if !alive(&self.sheet.wire_from) {
            self.sheet.wire_from = None;
        }
        if self
            .sheet
            .net
            .as_ref()
            .is_some_and(|net| self.board.netlist.find_by_name(net).is_none())
        {
            self.sheet.net = None;
        }
        self.sheet.invalidate();
    }

    /// If the board was edited outside the board's history, discards the redo queue (of
    /// moves).
    ///
    /// A new board step discards the board's redo queue. Unless the redo of moves is
    /// treated the same way, "a move undone earlier" comes back to life after the new step.
    fn settle_sheet_history(&mut self) {
        if self.editor.edits() != self.sheet.history_edits {
            self.sheet.unmoves.clear();
            self.sheet.history_edits = self.editor.edits();
        }
    }

    /// Records one step of moving (or rotating) a symbol in the history. `from` is the
    /// position and rotation before the move.
    pub(crate) fn record_sheet_move(&mut self, reference: &str, from: (Point, Angle)) {
        let Some(to) = self
            .schematic
            .get(reference)
            .map(|instance| (instance.at, instance.rotation))
        else {
            return;
        };
        if to == from {
            return; // Grabbed, and released in the same place
        }
        self.settle_sheet_history();
        self.sheet.moves.push(SheetMove {
            reference: reference.to_owned(),
            from,
            to,
            after: self.editor.undo_depth(),
        });
        // A new step. What was undone before can no longer be redone (board steps included)
        self.sheet.unmoves.clear();
        self.editor.clear_redo();
    }

    /// Puts a symbol back where the history says. Does nothing if it is no longer on the
    /// schematic.
    fn put_symbol(&mut self, reference: &str, (at, rotation): (Point, Angle)) -> bool {
        let Some(instance) = self.schematic.get_mut(reference) else {
            return false;
        };
        instance.at = at;
        instance.rotation = rotation;
        self.sheet.invalidate();
        self.extra_edits += 1;
        true
    }

    /// Undoes. **It says what was undone**: it may be a step on the page that is not
    /// showing.
    pub(crate) fn undo_told(&mut self) {
        if self.locked() {
            self.status = tr!("Editing is not possible while the AI is working").into();
            return;
        }
        self.settle_sheet_history();
        // If the last step is a symbol move, take that back (it was made after the board's
        // steps)
        while self
            .sheet
            .moves
            .last()
            .is_some_and(|step| step.after >= self.editor.undo_depth())
        {
            let step = self.sheet.moves.pop().expect("just looked at it");
            if self.put_symbol(&step.reference, step.from) {
                self.status = tr!("Undid: moving {reference}", reference = step.reference);
                self.sheet.unmoves.push(step);
                return;
            }
            // A move whose component is gone is skipped silently
        }
        let Some(label) = self.editor.undo_label().map(str::to_owned) else {
            self.status = tr!("Nothing to undo").into();
            return;
        };
        let stack = self.board.stackup.clone();
        let antenna = self.antenna_transition(false);
        self.editor.undo(&mut self.board);
        if let Some(track) = antenna {
            self.antenna_history(false, track);
        }
        if self.board.stackup != stack {
            self.reset_stack_approval();
        }
        self.after_history_step();
        self.sheet.history_edits = self.editor.edits();
        let label = copperweft_edit::Undo::original_label(&label);
        self.status = tr!("Undid: {label}", label = label);
    }

    /// Redoes.
    pub(crate) fn redo_told(&mut self) {
        if self.locked() {
            self.status = tr!("Editing is not possible while the AI is working").into();
            return;
        }
        self.settle_sheet_history();
        // If the next step to redo is a symbol move, redo that (steps go back in the order
        // they were made)
        while self
            .sheet
            .unmoves
            .last()
            .is_some_and(|step| step.after <= self.editor.undo_depth())
        {
            let step = self.sheet.unmoves.pop().expect("just looked at it");
            if self.put_symbol(&step.reference, step.to) {
                self.status = tr!("Redid: moving {reference}", reference = step.reference);
                self.sheet.moves.push(step);
                return;
            }
        }
        let Some(label) = self.editor.redo_label().map(str::to_owned) else {
            self.status = tr!("Nothing to redo").into();
            return;
        };
        let had: BTreeSet<String> = self
            .board
            .components
            .values()
            .map(|component| component.reference.clone())
            .collect();
        let stack = self.board.stackup.clone();
        let antenna = self.antenna_transition(true);
        self.editor.redo(&mut self.board);
        if let Some(track) = antenna {
            self.antenna_history(true, track);
        }
        if self.board.stackup != stack {
            self.reset_stack_approval();
        }
        // **Components that were added again are lined up outside the board again.**
        // Lining up happens outside the history, so a redo alone would put them back at
        // the origin (on top of the board)
        let again: Vec<String> = self
            .board
            .components
            .values()
            .filter(|component| {
                component.at == Point::ORIGIN && !had.contains(&component.reference)
            })
            .map(|component| component.reference.clone())
            .collect();
        if !again.is_empty() {
            self.park_new_parts(&again);
            self.invalidate_drc();
        }
        self.after_history_step();
        self.sheet.history_edits = self.editor.edits();
        let label = copperweft_edit::Undo::original_label(&label);
        self.status = tr!("Redid: {label}", label = label);
    }

    fn after_history_step(&mut self) {
        self.part_shown = None;
        self.sync_sheet();
        // The step may have been a change of the number of layers
        self.fit_layers(None);
        // If the connections came back, bring the zone cutouts back too
        if !self.board.zones.is_empty() && !self.schematic.is_empty() {
            self.refill_zones();
        }
    }

    /// Deletes what is selected on the schematic: a pin is disconnected from its net, a
    /// component is removed from the circuit.
    pub(crate) fn sheet_delete(&mut self) {
        if let Some(pin) = self.sheet.pin.clone() {
            self.disconnect_pin(&pin);
        } else if !self.sheet.selected.is_empty() {
            let references = self.sheet.selected.clone();
            self.remove_parts_from_circuit(&references);
        } else {
            self.status = tr!("Nothing is selected to delete (click a component or a pin)").into();
        }
    }

    /// Switches the schematic tool. A half-drawn wire is discarded.
    pub(crate) fn set_sheet_tool(&mut self, tool: SheetTool) {
        self.sheet.tool = tool;
        self.sheet.wire_from = None;
        self.status = match tool {
            SheetTool::Select => tr!("Select: click a component to select it, drag to move it. \
                     Click a pin to see what it connects to")
            .into(),
            SheetTool::Wire => {
                tr!("Wire: click the two pins to connect, one after the other (Esc to cancel)")
                    .into()
            }
        };
    }

    /// `pin` was clicked with the wire tool.
    pub(crate) fn wire_click(&mut self, pin: Option<PinRef>) {
        match (self.sheet.wire_from.take(), pin) {
            (None, Some(pin)) => {
                self.status = tr!(
                    "From {pin}. Click the pin to connect it to (Esc to cancel)",
                    pin = self.describe_pin(&pin)
                );
                self.sheet.wire_from = Some(pin);
            }
            (Some(from), Some(to)) => self.connect_pins_on_sheet(&from, &to),
            (Some(_), None) => self.status = tr!("Cancelled. Click on a pin").into(),
            (None, None) => {
                self.status =
                    tr!("Click on a pin (a pin is the short line coming out of a component)").into()
            }
        }
    }

    /// The "Selection" tab of the schematic page: what the selected component, pin or net
    /// contains, and the actions available on the spot.
    ///
    /// **Only the selected thing is shown.** Anything about the schematic as a whole is in
    /// the "Overview" tab ([`Self::sheet_overview_tab`]).
    pub(crate) fn sheet_design_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(pin) = self.sheet.pin.clone() {
            let described = self.describe_pin(&pin);
            let connected = self.net_of_pin(&pin).is_some();
            theme::card(ui, &tr!("Pin {pin}", pin = text_of(&pin)), |ui| {
                ui.add(egui::Label::new(described).wrap());
                if ui
                    .add_enabled(connected, egui::Button::new(tr!("Disconnect from net")))
                    .on_hover_text(tr!(
                        "Disconnect this pin from the net it is connected to (Del)"
                    ))
                    .clicked()
                {
                    self.disconnect_pin(&pin);
                }
                theme::hint(
                    ui,
                    tr!(
                        "To connect it, click this pin and the pin to connect it to \
                         with the wire tool (W)."
                    ),
                );
            });
        } else if let Some(reference) = self.sheet.selected.first().cloned() {
            let others = self.sheet.selected.len() - 1;
            self.part_on_sheet(ui, &reference);
            if others > 0 {
                theme::hint(
                    ui,
                    tr!(
                        "{others} more selected. The one shown is the first.",
                        others = others
                    ),
                );
            }
        } else if let Some(name) = self.sheet.net.clone() {
            let found = self.board.netlist.find_by_name(&name).map(|(_, net)| {
                (
                    tr!(
                        "{role} · {count} pins",
                        role = net.role.label(),
                        count = net.pins.len()
                    ),
                    net.pins
                        .iter()
                        .map(|held| text_of(&held.pin))
                        .collect::<Vec<_>>()
                        .join("  "),
                )
            });
            let (note, pins) = found.unwrap_or_default();
            theme::card_noted(ui, &tr!("Net {name}", name = name), &note, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(pins).size(12.0)).wrap());
                theme::hint(ui, tr!("Change its role in the \"Nets\" tab."));
            });
        } else {
            theme::empty(
                ui,
                tr!("Nothing selected"),
                tr!(
                    "Click a component to change its value, or a pin to see what it connects to. \
                     Connect with the wire tool (W); add components in the \"Components\" tab. \
                     Anything about the schematic as a whole is in the \"Overview\" tab."
                ),
            );
        }
    }

    /// The "Overview" tab of the schematic page: about the schematic itself. It does not
    /// depend on what is selected.
    pub(crate) fn sheet_overview_tab(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("What the circuit contains"), |ui| {
            theme::stats(
                ui,
                &[
                    (tr!("Components"), self.board.components.len()),
                    (tr!("Nets"), self.board.netlist.len()),
                    (tr!("On the schematic"), self.schematic.symbols.len()),
                ],
            );
        });
        theme::card(ui, tr!("Arrangement"), |ui| {
            theme::hint(
                ui,
                tr!("Arranged automatically by functional block. \
                     Components you have moved stay where they are."),
            );
            if ui
                .button(tr!("Rearrange the schematic"))
                .on_hover_text(tr!(
                    "Rearrange automatically. Components you have moved stay where they are"
                ))
                .clicked()
            {
                self.layout_schematic();
                self.status = tr!("Rearranged the schematic").into();
            }
        });
    }

    /// The one selected component.
    fn part_on_sheet(&mut self, ui: &mut egui::Ui, reference: &str) {
        let Some((_, component)) = self.board.component_by_reference(reference) else {
            return;
        };
        let (value, mpn) = (
            component.value.clone(),
            component
                .sourcing
                .as_ref()
                .and_then(|sourcing| sourcing.mpn.clone())
                .unwrap_or_default(),
        );
        // When the selection changes, set the field to that component's value
        if self.sheet.value_of.as_deref() != Some(reference) {
            self.sheet.value_of = Some(reference.to_owned());
            self.sheet.value_text = value;
        }
        theme::card_noted(
            ui,
            &tr!("Component {reference}", reference = reference),
            &mpn,
            |ui| {
                let (typed, pressed) = crate::inspector::field_and_button(
                    ui,
                    &mut self.sheet.value_text,
                    tr!("Value (e.g. 100nF)"),
                    tr!("Change value"),
                );
                let enter =
                    typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if pressed.clicked() || enter {
                    let value = self.sheet.value_text.trim().to_owned();
                    self.set_part_value(reference, &value);
                }
                if ui
                    .button(tr!("Remove from circuit"))
                    .on_hover_text(tr!("Remove this component from the circuit. \
                     It is removed from the board too (Del)"))
                    .clicked()
                {
                    self.remove_parts_from_circuit(&[reference.to_owned()]);
                }
            },
        );
        // Pins and what they connect to
        let pins: Vec<(String, String, String)> = self
            .schematic
            .get(reference)
            .and_then(|instance| self.symbol_named(&instance.symbol))
            .map(|symbol| {
                symbol
                    .pins
                    .iter()
                    .map(|pin| {
                        let net = self
                            .net_of_pin(&PinRef::new(reference, pin.number.clone()))
                            .map_or_else(|| "—".to_owned(), |(_, net)| net);
                        (pin.number.clone(), pin.name.clone(), net)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if pins.is_empty() {
            return;
        }
        theme::card_noted(
            ui,
            tr!("Pins and connections"),
            &tr!("{count} pins", count = pins.len()),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("sheet_pins")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for (number, name, net) in &pins {
                            let chosen = self.sheet.pin.as_ref().is_some_and(|pin| {
                                pin.reference == reference && pin.pad == *number
                            });
                            if crate::inspector::row(ui, chosen, &format!("{number}  {name}"), net)
                                .clicked()
                            {
                                self.sheet.pin = Some(PinRef::new(reference, number.clone()));
                            }
                        }
                    });
            },
        );
    }

    /// The "Parts" tab of the schematic page: adds library parts to the circuit.
    pub(crate) fn sheet_parts_tab(&mut self, ui: &mut egui::Ui, centre: Point) {
        if !self.sheet.shelf_read {
            self.reload_shelf();
        }
        let count = self.sheet.shelf.len();
        theme::card_noted(
            ui,
            tr!("Add to the circuit from the library"),
            &tr!("{count} parts", count = count),
            |ui| {
                let (_, pressed) = crate::inspector::field_and_button(
                    ui,
                    &mut self.sheet.shelf_filter,
                    tr!("Filter by part number or description"),
                    tr!("Reload"),
                );
                if pressed
                    .on_hover_text(tr!("Reload the library (library/ beside the project)"))
                    .clicked()
                {
                    self.reload_shelf();
                }
                let needle = self.sheet.shelf_filter.to_lowercase();
                let shown: Vec<Shelf> = self
                    .sheet
                    .shelf
                    .iter()
                    .filter(|part| {
                        needle.is_empty()
                            || part.mpn.to_lowercase().contains(&needle)
                            || part.detail.to_lowercase().contains(&needle)
                    })
                    .cloned()
                    .collect();
                if shown.is_empty() {
                    theme::hint(
                        ui,
                        if self.sheet.shelf.is_empty() {
                            tr!("The library has no parts. \
                                 Add some with \"Import a KiCad part\" below, or ask the AI.")
                        } else {
                            tr!("No part matches.")
                        },
                    );
                }
                egui::ScrollArea::vertical()
                    .id_salt("shelf")
                    .max_height(260.0)
                    .show_rows(ui, 24.0, shown.len(), |ui, range| {
                        for part in &shown[range] {
                            let chosen =
                                self.sheet.shelf_pick.as_deref() == Some(part.mpn.as_str());
                            if crate::inspector::row(ui, chosen, &part.mpn, &part.detail).clicked()
                            {
                                self.sheet.shelf_pick = Some(part.mpn.clone());
                            }
                        }
                    });
                if ui
                    .add_enabled(
                        self.sheet.shelf_pick.is_some(),
                        theme::primary(tr!("Add to the schematic")),
                    )
                    .on_disabled_hover_text(tr!("Select a part from the list above"))
                    .on_hover_text(tr!("Placed at the centre of the view. \
                         Then drag it into place and connect its pins with the wire tool"))
                    .clicked()
                    && let Some(mpn) = self.sheet.shelf_pick.clone()
                {
                    self.add_part_to_circuit(&mpn, centre);
                }
            },
        );
        self.kicad_section(ui);
    }
}

/// The pins of each net (tests use it to compare contents).
#[cfg(test)]
pub(crate) fn pins_by_net(app: &App) -> std::collections::BTreeMap<String, BTreeSet<String>> {
    app.board
        .netlist
        .nets()
        .map(|net| {
            (
                net.name.clone(),
                net.pins.iter().map(|held| text_of(&held.pin)).collect(),
            )
        })
        .collect()
}

/// The names of the footprints of `board` that the part library at `root` now holds
/// in another shape, in order of name.
///
/// A project keeps its own copy of every footprint it uses, so that loading always
/// gives the same board. The copy is not followed: when the library's file of the same
/// name is changed afterwards, the board keeps the old shape — **and that must be
/// said**, or a corrected footprint is taken to be on the board when it is not.
/// Nothing is updated here. A footprint the library does not have (one made from
/// dimensions, or a library that is not there) is not a difference.
pub(crate) fn footprints_differing_from_library(
    board: &copperweft_model::Board,
    root: &std::path::Path,
) -> Vec<String> {
    let Ok(library) = Library::open(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = board
        .footprints
        .values()
        .filter(|copy| {
            library.footprint(&copy.name).is_ok_and(|mut current| {
                // Where a copy came from is the project's own note, not part of the shape
                current.origin.clone_from(&copy.origin);
                if matches_library(copy, &current) {
                    current.pads.clone_from(&copy.pads);
                }
                current != **copy
            })
        })
        .map(|copy| copy.name.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

pub(crate) fn matches_library(
    held: &copperweft_model::Footprint,
    library: &copperweft_model::Footprint,
) -> bool {
    held.name == library.name
        && held.pads.len() == library.pads.len()
        && held.pads.iter().zip(&library.pads).all(|(a, b)| {
            if a.local_openings {
                a.same_copper(b)
            } else {
                a == b
            }
        })
}
