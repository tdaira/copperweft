//! The state machine of the tools (DESIGN.md, "The window").
//!
//! # A person's action goes through as a "proposal"
//!
//! Even a single track drawn by a person is turned into a
//! [`copperweft_edit::ChangeSet`] and passed through [`copperweft_edit::apply`].
//! The [`Board`] is never modified directly. That way
//!
//! - **one action = one undo** comes out right automatically
//! - a person's edits and machine-generated ones take the same path, so the
//!   protection checks are written in one place only
//!
//! # How undo is held
//!
//! The [`copperweft_edit::Undo`] that `apply` returns is pushed on a stack.
//! `revert` returns an `Undo` again, so pushing that on a second stack gives
//! redo. **Only differences are held, so no copy of the board is needed.**

use copperweft_edit::{Author, Change, ChangeSet, ObjectRef, Undo, apply};
use copperweft_geom::{Contour, Point};
use copperweft_i18n::tr;
use copperweft_model::{Board, CopperLayer, Track, Via, Zone};
use copperweft_units::Nm;

use crate::pick::{PickFilter, pick_one};
use crate::select::Selection;
use crate::snap::{SnapKind, SnapSettings, snap};

/// The tool currently in hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Select and move.
    #[default]
    Select,
    /// Route a track.
    Route,
    /// Draw the outline of a zone (GND / power plane).
    ///
    /// **A person decides the shape of GND.**
    /// The machine is only made to "fill inside that shape".
    Zone,
    /// Draw the board outline. Finishing it **replaces** the outline.
    Outline,
    /// Draw a keepout (an area where no copper goes). Under an antenna, for example.
    Keepout,
}

/// What the keepout about to be drawn contains.
///
/// The default is "all layers, no copper" (under an antenna; the most common use).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeepoutOptions {
    /// The name of the area. Empty means no name.
    pub name: String,
    /// Apply to the current layer only. The default is all layers.
    pub active_layer_only: bool,
    /// Forbid only tracks and vias, and allow zones. The default forbids all copper.
    pub routing_only: bool,
}

/// The tool's work in progress. The drawing side looks at this to draw the "half-drawn line".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ToolState {
    #[default]
    Idle,
    /// In the middle of routing a track. `points` are the bends already fixed, `preview` is the next point.
    ///
    /// `bend` is the corner when the last bend and `preview` are joined by two
    /// segments in 45° steps. `None` if they can be joined straight (or the
    /// track is not constrained to 45°).
    Routing {
        points: Vec<Point>,
        preview: Point,
        bend: Option<Point>,
        layer: CopperLayer,
        width: Nm,
    },
    /// In the middle of drawing the outline of a zone.
    Outlining {
        points: Vec<Point>,
        preview: Point,
        layer: CopperLayer,
    },
}

/// What is being grabbed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grab {
    /// The selected components. `from` is where they were grabbed.
    Parts { from: Point },
    /// One segment of a track (`points[segment]` to `points[segment + 1]`).
    Segment {
        from: Point,
        track: copperweft_model::TrackId,
        segment: usize,
    },
}

/// The track as it will be after the move, shown before the release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackGhost {
    pub points: Vec<Point>,
    pub width: Nm,
    pub layer: CopperLayer,
}

/// The control centre of editing.
///
/// The GUI only tells it "where the click was" and draws the state that comes back.
#[derive(Debug)]
pub struct Editor {
    tool: Tool,
    state: ToolState,
    selection: Selection,
    /// The layer being edited now. New tracks go on it.
    active_layer: CopperLayer,
    track_width: Nm,
    via: (Nm, Nm),
    snap: SnapSettings,
    zone_clearance: Nm,
    zone_min_width: Nm,
    /// The net a zone drawn next belongs to. See [`Self::set_new_zone_net`].
    zone_net: Option<copperweft_model::NetId>,
    keepout: KeepoutOptions,
    /// What is being grabbed and moved right now.
    dragging: Option<Grab>,
    /// The net of the copper about to be drawn.
    ///
    /// **Copper with no net cannot be checked for being connected.**
    /// Neither the ratsnest nor the autorouter takes it into account, so it
    /// becomes copper that means something only to the person who drew it.
    active_net: Option<copperweft_model::NetId>,
    /// The net class of the copper about to be drawn. Needed to look at the exceptions of keepouts.
    active_class: Option<String>,
    /// Why the last action was refused. The window takes it out and shows it to the person.
    refusal: Option<String>,
    /// The most recent snap. The drawing side shows a marker for it.
    hovered: Option<crate::snap::Snap>,
    /// The pad pressed last. **Which pad was pressed does not stay in the selection set**
    /// (the set is per component), so it is remembered here in order to give it a net.
    last_pad: Option<crate::pick::PadRef>,
    undo: Vec<Undo>,
    redo: Vec<Undo>,
    /// The number of edits. A number for **telling exactly whether the board has changed**.
    ///
    /// Judging by the number of objects, nothing changes when a component is
    /// moved or a track is redrawn, and stale check results stay. This holds
    /// a value that **always goes up with every step**.
    edits: u64,
}

impl Editor {
    pub fn new(active_layer: CopperLayer, track_width: Nm) -> Self {
        Self {
            tool: Tool::default(),
            state: ToolState::default(),
            selection: Selection::new(),
            active_layer,
            track_width,
            via: (Nm::new(600_000), Nm::new(300_000)),
            snap: SnapSettings::default(),
            zone_clearance: Nm::new(200_000),
            zone_min_width: Nm::new(200_000),
            zone_net: None,
            dragging: None,
            active_net: None,
            active_class: None,
            refusal: None,
            keepout: KeepoutOptions::default(),
            hovered: None,
            last_pad: None,
            undo: Vec::new(),
            redo: Vec::new(),
            edits: 0,
        }
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn state(&self) -> &ToolState {
        &self.state
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Builds the selection directly. The entry point for actions that **select several things at once** (box select, select all).
    pub fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    pub fn active_layer(&self) -> CopperLayer {
        self.active_layer
    }

    /// Brings the active layer back onto the board after its stackup changed.
    ///
    /// **A layer the board no longer has cannot be drawn on.** The active layer
    /// moves to `layer`, and a route in progress is abandoned rather than
    /// continued on a layer that is gone. No via is placed.
    pub fn move_to_layer(&mut self, layer: CopperLayer) {
        if layer == self.active_layer {
            return;
        }
        if matches!(self.state, ToolState::Routing { .. }) {
            self.state = ToolState::Idle;
        }
        self.active_layer = layer;
    }

    pub fn track_width(&self) -> Nm {
        self.track_width
    }

    /// The width of the next track to be drawn. **Changes neither the copper already drawn nor any other setting.**
    pub fn set_track_width(&mut self, width: Nm) {
        self.track_width = width;
    }

    /// The pad diameter and the drill of the vias placed from now on (the rules' default
    /// dimensions). Vias that are already placed do not change.
    pub fn set_via_size(&mut self, diameter: Nm, drill: Nm) {
        self.via = (diameter, drill);
    }

    pub fn snap_settings(&mut self) -> &mut SnapSettings {
        &mut self.snap
    }

    /// Decides the net of the copper about to be drawn.
    ///
    /// The window passes "the net of the pad that was pressed". Starting from
    /// a pad, **the copper gets a net without the person specifying anything**.
    pub fn set_active_net(&mut self, net: Option<copperweft_model::NetId>) {
        self.active_net = net;
    }

    pub fn active_net(&self) -> Option<copperweft_model::NetId> {
        self.active_net
    }

    /// The net class of the copper about to be drawn. Used to see whether it is **a class the keepout lets through as an exception**.
    pub fn set_active_class(&mut self, class: Option<String>) {
        self.active_class = class;
    }

    /// Takes out the reason the last action was refused (taking it out clears it).
    ///
    /// **When nothing happens and nothing is said, the person assumes the press missed and presses again.**
    pub fn take_refusal(&mut self) -> Option<String> {
        self.refusal.take()
    }

    /// The name of a keepout that forbids routing the segment `from`–`to` on `layer`.
    fn track_keepout(
        &self,
        board: &Board,
        from: Point,
        to: Point,
        layer: CopperLayer,
    ) -> Option<String> {
        let class = self.active_class.as_deref();
        let segment = copperweft_geom::Segment::new(from, to);
        board
            .keepouts
            .values()
            .filter(|keepout| !keepout.permits_track(layer, class))
            .find(|keepout| {
                keepout.contains(from)
                    || keepout.contains(to)
                    || keepout.outline.intersects_segment(segment)
            })
            .map(keepout_label)
    }

    /// The name of a keepout that forbids placing at `at` a via through the layers `from`–`to`.
    fn via_keepout(
        &self,
        board: &Board,
        at: Point,
        from: CopperLayer,
        to: CopperLayer,
    ) -> Option<String> {
        let class = self.active_class.as_deref();
        let (low, high) = (from.0.min(to.0), from.0.max(to.0));
        board
            .keepouts
            .values()
            .filter(|keepout| keepout.contains(at))
            .find(|keepout| {
                (low..=high).any(|layer| !keepout.permits_via(CopperLayer(layer), class))
            })
            .map(keepout_label)
    }

    /// The pad pressed last. The one that is given a net.
    pub fn last_pad(&self) -> Option<crate::pick::PadRef> {
        self.last_pad
    }

    /// What the keepout about to be drawn contains. The window connects it to its fields.
    pub fn keepout_options(&mut self) -> &mut KeepoutOptions {
        &mut self.keepout
    }

    /// Changes the tool in hand. **The half-drawn work is discarded.**
    ///
    /// Letting another action run with a half-finished track left over
    /// causes the accident of "a track appeared without anyone noticing".
    pub fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.state = ToolState::Idle;
        }
        self.tool = tool;
    }

    /// Changes the layer. In the middle of a route, it **places a via there** and continues.
    ///
    /// **The via goes through the whole board**, whichever two layers the track changes
    /// between: the drill file drills every via through, so one recorded as spanning two
    /// layers only would be made without its pads on the others.
    pub fn set_layer(&mut self, board: &mut Board, layer: CopperLayer) {
        if layer == self.active_layer {
            return;
        }
        if let ToolState::Routing { points, .. } = &self.state
            && let Some(at) = points.last().copied()
        {
            // **A via that cannot be placed is not placed. The layer does not change either**:
            // changing it would make the person route, on another layer, the
            // continuation of a track that does not connect.
            let (top, bottom) = (board.stackup.top(), board.stackup.bottom());
            if let Some(name) = self.via_keepout(board, at, top, bottom) {
                self.refusal = Some(tr!(
                    "A via cannot be placed inside keepout \"{name}\"",
                    name = name
                ));
                return;
            }
            let mut set = ChangeSet::new(tr!("Change layer"), Author::Human);
            let mut via = Via::through(at, self.via.0, self.via.1, &board.stackup);
            via.net = self.active_net;
            via.provenance = copperweft_model::Provenance::human();
            set.push(Change::add_via(via));
            // Commit the copper so far. If it is cut under the via, it does not connect.
            self.commit_run(board, &mut set);
            self.record(board, set);
            self.state = ToolState::Routing {
                points: vec![at],
                preview: at,
                bend: None,
                layer,
                width: self.track_width,
            };
        }
        self.active_layer = layer;
    }

    /// What the cursor is snapped to now, and its kind.
    ///
    /// **Without seeing where it snapped, a person cannot route with aim.**
    /// Whether it caught the centre of a pad or merely fell on the grid
    /// changes the copper that results.
    pub fn hover_snap(&self) -> Option<crate::snap::Snap> {
        self.hovered
    }

    /// The cursor moved. The return value is where it snapped.
    pub fn hover(&mut self, board: &Board, at: Point) -> Point {
        self.hovered = Some(snap(board, at, self.active_layer, &self.snap));
        let target = self.resolve(board, at);
        let corner = match &self.state {
            ToolState::Routing { points, .. } => points
                .last()
                .and_then(|from| self.bend_between(*from, target)),
            _ => None,
        };
        match &mut self.state {
            ToolState::Routing { preview, bend, .. } => {
                *preview = target;
                *bend = corner;
            }
            ToolState::Outlining { preview, .. } => *preview = target,
            ToolState::Idle => {}
        }
        target
    }

    /// Pressed.
    pub fn click(&mut self, board: &mut Board, at: Point, modifiers: Modifiers) {
        let snapped = snap(board, at, self.active_layer, &self.snap);
        // Whether it snapped to copper (a pad, the end or a corner of a track, a via). The track ends there.
        let on_copper = !matches!(snapped.kind, SnapKind::Grid | SnapKind::Free);
        match self.tool {
            Tool::Select => self.click_select(board, at, modifiers),
            Tool::Route => self.click_route(board, snapped.at, on_copper),
            Tool::Zone | Tool::Outline | Tool::Keepout => self.click_zone(board, snapped.at),
        }
    }

    /// Right click. **If something is half-drawn, it is finished as far as it goes.**
    ///
    /// A track with fewer than 2 points or an enclosure with fewer than 3 is
    /// discarded (the same as `finish`). With nothing being drawn it does
    /// nothing. The return value is "whether something was ended".
    pub fn finish_or_cancel(&mut self, board: &mut Board) -> bool {
        if self.state == ToolState::Idle {
            return false;
        }
        self.finish(board);
        self.state = ToolState::Idle;
        true
    }

    /// Selects the objects that lie **wholly inside** the enclosed area. With `add`, they are added to the current selection.
    ///
    /// A component is judged by the extent of its pads. Tracks and vias count
    /// only on the current layer (the same objects a click can select).
    pub fn select_within(&mut self, board: &Board, area: copperweft_geom::Aabb, add: bool) {
        let inside = |point: Point| {
            point.x >= area.min().x
                && point.x <= area.max().x
                && point.y >= area.min().y
                && point.y <= area.max().y
        };
        let mut found: Vec<ObjectRef> = Vec::new();
        for (id, component) in board.components.iter() {
            let Some(footprint) = board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            let mut bounds = copperweft_geom::Aabb::from_point(component.at);
            for pad in &footprint.pads {
                bounds = bounds.union(pad.bounds_in_board(placement));
            }
            if inside(bounds.min()) && inside(bounds.max()) {
                found.push(ObjectRef::Component(*id));
            }
        }
        for (id, track) in board.tracks.iter() {
            if track.layer == self.active_layer
                && !track.points.is_empty()
                && track.points.iter().all(|point| inside(*point))
            {
                found.push(ObjectRef::Track(*id));
            }
        }
        for (id, via) in board.vias.iter() {
            if inside(via.at) {
                found.push(ObjectRef::Via(*id));
            }
        }
        if !add {
            self.selection.clear();
        }
        self.selection.extend(found);
        self.last_pad = None;
    }

    /// Double click / Enter. Finishes what is half-drawn.
    pub fn finish(&mut self, board: &mut Board) {
        match &self.state {
            ToolState::Routing { .. } => {
                let mut set = ChangeSet::new(tr!("Route a track"), Author::Human);
                self.commit_run(board, &mut set);
                self.state = ToolState::Idle;
                self.record(board, set);
            }
            ToolState::Outlining { points, layer, .. } => {
                // **Fewer than 3 points is not an area.** Do not make a zone of zero area.
                if points.len() < 3 {
                    self.state = ToolState::Idle;
                    return;
                }
                let contour = Contour::new(points.clone());
                let set = match self.tool {
                    Tool::Outline => ChangeSet::new(tr!("Set the board outline"), Author::Human)
                        .with(Change::SetOutline {
                            outline: vec![contour],
                        }),
                    Tool::Keepout => {
                        let scope = if self.keepout.active_layer_only {
                            copperweft_model::KeepoutScope::Layers {
                                layers: vec![*layer],
                            }
                        } else {
                            copperweft_model::KeepoutScope::AllLayers
                        };
                        let rules = if self.keepout.routing_only {
                            copperweft_model::KeepoutRules::NO_ROUTING
                        } else {
                            copperweft_model::KeepoutRules::COPPER_FREE
                        };
                        let mut keepout = copperweft_model::Keepout::new(contour, scope, rules);
                        let name = self.keepout.name.trim();
                        if !name.is_empty() {
                            keepout.name = Some(name.to_owned());
                        }
                        keepout.provenance = copperweft_model::Provenance::human();
                        ChangeSet::new(tr!("Draw a keepout"), Author::Human).with(
                            Change::AddKeepout {
                                id: None,
                                keepout: Box::new(keepout),
                            },
                        )
                    }
                    _ => {
                        // **A zone drawn over another wins where they overlap**: it
                        // gets a priority above every zone of another net that it
                        // reaches on its layer, so a pour drawn inside a plane is an
                        // island in it. Drawn with the same priority the two would
                        // both be filled there — a short the size of the pour
                        let area = contour.aabb();
                        let above = board
                            .zones
                            .values()
                            .filter(|other| {
                                other.layers.contains(layer)
                                    && other.net != self.zone_net
                                    && other.outline.aabb().intersects(area)
                            })
                            .map(|other| other.priority + 1)
                            .max()
                            .unwrap_or(0);
                        let mut zone = Zone::new(
                            contour,
                            vec![*layer],
                            self.zone_clearance,
                            self.zone_min_width,
                        );
                        zone.net = self.zone_net;
                        zone.priority = above;
                        zone.provenance = copperweft_model::Provenance::human();
                        ChangeSet::new(tr!("Draw a zone"), Author::Human)
                            .with(Change::add_zone(zone))
                    }
                };
                self.state = ToolState::Idle;
                self.record(board, set);
            }
            ToolState::Idle => {}
        }
    }

    /// Esc. Discards what is half-drawn. **Not a single piece of copper is added.**
    pub fn cancel(&mut self) {
        self.state = ToolState::Idle;
        self.dragging = None;
    }

    /// Grab. For a component the selected components move; for a track, that one segment.
    ///
    /// **Nothing happens at the moment of grabbing.** If a mere press moved
    /// things, a click meant to select would wreck the placement.
    pub fn begin_drag(&mut self, board: &Board, at: Point) {
        if self.tool != Tool::Select {
            return;
        }
        // **Grab what is at the place that was pressed.**
        //
        // The rule is not "if a component is selected, it moves wherever the
        // drag starts from": dragging with the intention of grabbing another
        // component would move the one already selected, and so would
        // dragging from empty space.
        let hit = pick_one(board, at, self.snap.radius, &self.filter());
        match hit {
            // Grabbed a component that is selected. **The selection stays as it is**: several can be selected and moved together.
            Some(hit) if self.selection.contains(hit.object) && self.grabs_a_component(board) => {}
            // **If what was grabbed is not selected, select it on the spot.**
            //
            // Forcing "select first, then grab" means nothing happens on the
            // first press. People take that as "it cannot be moved" (this was
            // actually said).
            Some(hit) if matches!(hit.object, ObjectRef::Component(_)) => {
                self.selection.set(hit.object);
                self.last_pad = hit.pad;
            }
            // **For a track, grab the one segment at the place that was pressed.** The selection is per track
            // (one polyline), but what the person wants to move is "this segment". Which segment that is, the
            // position of the press tells most honestly.
            Some(hit) => {
                let ObjectRef::Track(track) = hit.object else {
                    return;
                };
                let Some(segment) = board
                    .tracks
                    .get(track)
                    .and_then(|track| copperweft_edit::nearest_segment(&track.points, at))
                else {
                    return;
                };
                if !self.selection.contains(hit.object) {
                    self.selection.set(hit.object);
                }
                self.last_pad = None;
                self.dragging = Some(Grab::Segment {
                    from: at,
                    track,
                    segment,
                });
                return;
            }
            None => return,
        }
        self.dragging = Some(Grab::Parts { from: at });
    }

    /// Released while grabbing. Only here does anything move. **One move = one undo.**
    /// Connected tracks follow (`copperweft_edit::follow`).
    pub fn end_drag(&mut self, board: &mut Board, at: Point) {
        match self.dragging.take() {
            None => {}
            Some(Grab::Parts { from }) => {
                let delta = self.drag_delta(from, at);
                if delta.x == Nm::ZERO && delta.y == Nm::ZERO {
                    return;
                }
                let moves = self.part_moves(board, delta);
                self.move_parts(board, tr!("Move components"), &moves);
            }
            Some(Grab::Segment {
                from,
                track,
                segment,
            }) => {
                let grid = self.snap.to_grid.then_some(self.snap.grid);
                match copperweft_edit::slide_segment(board, track, segment, at - from, grid) {
                    Ok(changes) => {
                        let mut set = ChangeSet::new(tr!("Move a track segment"), Author::Human);
                        for change in changes {
                            set.push(change);
                        }
                        self.record(board, set);
                    }
                    Err(why) => self.refusal = Some(why.reason().to_owned()),
                }
            }
        }
    }

    /// Where the selected components end up when moved by `delta`.
    fn part_moves(
        &self,
        board: &Board,
        delta: copperweft_geom::Vec2,
    ) -> Vec<(
        copperweft_model::ComponentId,
        Point,
        copperweft_units::Angle,
    )> {
        self.selection
            .iter()
            .filter_map(|object| {
                let ObjectRef::Component(id) = object else {
                    return None;
                };
                let component = board.components.get(id)?;
                Some((id, component.at + delta, component.rotation))
            })
            .collect()
    }

    /// Moves components and makes the connected tracks and vias follow. **All of it is one undo.**
    ///
    /// The shape of the tracks that follow is read from the board **before**
    /// the components move (which track is connected to which pad can only be
    /// known before the move).
    fn move_parts(
        &mut self,
        board: &mut Board,
        label: &str,
        moves: &[(
            copperweft_model::ComponentId,
            Point,
            copperweft_units::Angle,
        )],
    ) {
        let followed = copperweft_edit::follow_components(board, moves);
        let mut set = ChangeSet::new(label, Author::Human);
        for (id, at, rotation) in moves {
            set.push(Change::MoveComponent {
                id: *id,
                at: *at,
                rotation: *rotation,
            });
        }
        for change in followed.changes {
            set.push(change);
        }
        self.record(board, set);
        if followed.locked > 0 {
            self.refusal = Some(tr!(
                "{count} locked tracks and vias were made to follow too (their shape changed; press Ctrl+Z if that is wrong)",
                count = followed.locked
            ));
        }
    }

    /// Whether something is being grabbed right now. The drawing side uses it to show "moving".
    pub fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// How far the components move if dragged to `at` while grabbed. `None` if no component is grabbed.
    ///
    /// The drawing side uses it to **show the destination before the release**.
    /// It is the same computation as the move on release ([`Self::end_drag`]),
    /// so the components are put exactly where it was shown.
    pub fn drag_preview(&self, at: Point) -> Option<copperweft_geom::Vec2> {
        match self.dragging {
            Some(Grab::Parts { from }) => Some(self.drag_delta(from, at)),
            _ => None,
        }
    }

    /// How the tracks change if dragged to `at` while grabbed (the dragged segment, the tracks that follow).
    ///
    /// It comes from **the same computation as on release**. While the drag is at a place it cannot move to, the reason is returned as `Err`.
    pub fn drag_tracks(&self, board: &Board, at: Point) -> Result<Vec<TrackGhost>, &'static str> {
        let changes = match self.dragging {
            None => return Ok(Vec::new()),
            Some(Grab::Parts { from }) => {
                let delta = self.drag_delta(from, at);
                if delta.x == Nm::ZERO && delta.y == Nm::ZERO {
                    return Ok(Vec::new());
                }
                copperweft_edit::follow_components(board, &self.part_moves(board, delta)).changes
            }
            Some(Grab::Segment {
                from,
                track,
                segment,
            }) => {
                let grid = self.snap.to_grid.then_some(self.snap.grid);
                copperweft_edit::slide_segment(board, track, segment, at - from, grid)
                    .map_err(copperweft_edit::SlideRefusal::reason)?
            }
        };
        Ok(changes
            .into_iter()
            .filter_map(|change| {
                let Change::ReshapeTrack { id, points, .. } = change else {
                    return None;
                };
                let track = board.tracks.get(id)?;
                Some(TrackGhost {
                    points,
                    width: track.width,
                    layer: track.layer,
                })
            })
            .collect())
    }

    /// The amount of movement from the point grabbed to the point released. **If snapping to the grid, it is rounded to a multiple of the grid.**
    ///
    /// Screen pixels turned into nm as they are would land components at odd
    /// positions such as 12.3371mm. A component that is on the grid stays on
    /// the grid after it is moved.
    fn drag_delta(&self, from: Point, at: Point) -> copperweft_geom::Vec2 {
        let grid = self.snap.grid.as_nm();
        let round = |value: Nm| -> Nm {
            if !self.snap.to_grid || grid <= 0 {
                return value;
            }
            Nm::new((value.as_nm() + grid / 2).div_euclid(grid) * grid)
        };
        copperweft_geom::Vec2::new(round(at.x - from.x), round(at.y - from.y))
    }

    /// Places a component. **The footprint is one the board already holds**: the caller
    /// adds it to the board first.
    pub fn place_component(
        &mut self,
        board: &mut Board,
        footprint: copperweft_model::FootprintId,
        reference: impl Into<String>,
        at: Point,
    ) {
        if board.footprints.get(footprint).is_none() {
            return;
        }
        let mut set = ChangeSet::new(tr!("Place a component"), Author::Human);
        set.push(Change::add_component(copperweft_model::Component::new(
            reference, footprint, at,
        )));
        self.record(board, set);
    }

    /// Deletes the selected components. **Editing tracks does not delete them**, so this is called explicitly.
    pub fn delete_components(&mut self, board: &mut Board) {
        let mut set = ChangeSet::new(tr!("Delete components"), Author::Human);
        for object in self.selection.iter() {
            if let ObjectRef::Component(id) = object {
                set.push(Change::RemoveComponent { id });
            }
        }
        self.selection.clear();
        self.record(board, set);
    }

    fn grabs_a_component(&self, board: &Board) -> bool {
        let _ = board;
        self.selection
            .iter()
            .any(|object| matches!(object, ObjectRef::Component(_)))
    }

    /// Deletes what is selected.
    pub fn delete_selection(&mut self, board: &mut Board) {
        if self.selection.is_empty() {
            return;
        }
        let mut set = ChangeSet::new(tr!("Delete"), Author::Human);
        for object in self.selection.iter() {
            match object {
                ObjectRef::Track(id) => set.push(Change::RemoveTrack { id }),
                ObjectRef::Via(id) => set.push(Change::RemoveVia { id }),
                ObjectRef::Zone(id) => set.push(Change::RemoveZone { id }),
                // Components are not deleted while editing tracks. This is not an omission:
                // being able to delete, in the middle of routing, something that corresponds to the bill of materials causes accidents.
                ObjectRef::Component(_) => {}
            }
        }
        self.selection.clear();
        self.record(board, set);
    }

    /// Puts in a bundle of changes the machine produced, **as one step that can be undone**.
    ///
    /// `apply` rejects changes that hit copper made by a person or locked copper.
    /// That is not swallowed here; it is shown to the person as it is.
    pub fn apply_proposal(
        &mut self,
        board: &mut Board,
        set: &ChangeSet,
    ) -> Result<usize, copperweft_edit::ApplyError> {
        let count = set.len();
        let undo = apply(board, set)?;
        self.undo.push(undo);
        self.edits += 1;
        self.redo.clear();
        Ok(count)
    }

    /// Puts in a bundle of a person's changes, **as one step that can be undone**. The edits of the schematic page
    /// (connecting and disconnecting pins, adding and removing components) go through here.
    pub fn apply_changes(
        &mut self,
        board: &mut Board,
        set: &ChangeSet,
    ) -> Result<(), copperweft_edit::ApplyError> {
        if set.is_empty() {
            return Ok(());
        }
        let undo = apply(board, set)?;
        self.undo.push(undo);
        self.edits += 1;
        self.redo.clear();
        self.prune_selection(board);
        Ok(())
    }

    /// Joins the last two steps so that one undo takes back both ([`copperweft_edit::Undo::followed_by`]).
    pub fn join_last_two(&mut self) {
        if self.undo.len() < 2 {
            return;
        }
        let later = self.undo.pop().expect("there are two");
        let earlier = self.undo.pop().expect("there are two");
        self.undo.push(earlier.followed_by(later));
    }

    /// The name of the step that will be undone next. Used to **tell the person what was undone when
    /// undoing a change on a page that is not visible**.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|step| step.label.as_str())
    }

    /// The name of the step that will be redone next.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|step| step.label.as_str())
    }

    /// The net the next zone drawn belongs to (`None`: none, to be decided
    /// afterwards with [`Self::set_zone_net`]).
    ///
    /// Choosing the net before drawing keeps it in sight: a zone drawn without
    /// a net and given one in a separate step is a step nothing on the screen
    /// points at.
    pub fn set_new_zone_net(&mut self, net: Option<copperweft_model::NetId>) {
        self.zone_net = net;
    }

    /// Decides the net the selected zones connect to. **Can be undone.**
    ///
    /// **A zone means something only once its net is decided.** Without a
    /// net, the fill cannot join copper of the same net, and to the DRC it
    /// looks like isolated copper. When the net changes the fill is rebuilt
    /// (no old copper is left). Undoing brings the previous fill back.
    pub fn set_zone_net(&mut self, board: &mut Board, net: Option<copperweft_model::NetId>) {
        let mut set = ChangeSet::new(tr!("Zone net"), Author::Human);
        for object in self.selection.iter() {
            if let ObjectRef::Zone(id) = object
                && board.zones.get(id).is_some_and(|zone| zone.net != net)
            {
                set.push(Change::SetZoneNet {
                    id,
                    net,
                    filled: None,
                });
            }
        }
        if !set.is_empty() {
            self.record(board, set);
        }
    }

    /// Makes a width × height rectangle the board outline. **Can be undone.**
    ///
    /// For an outline such as "30mm square", entering numbers is surer than pressing four corners.
    ///
    /// **If the board has an outline, its centre is kept.** Putting the lower
    /// left at the origin every time would, on a board laid out around the
    /// origin, shift only the outline up and to the right and leave components
    /// outside it. If the board has no outline, the new one is centred on the
    /// objects that are placed. If the board is empty, the lower left goes at
    /// the origin.
    pub fn set_rect_outline(&mut self, board: &mut Board, width: Nm, height: Nm) {
        if width <= Nm::ZERO || height <= Nm::ZERO {
            return;
        }
        let mut around = copperweft_geom::Aabb::EMPTY;
        for contour in &board.outline {
            around = around.union(contour.aabb());
        }
        if around.is_empty() {
            for (_, component) in board.components.iter() {
                around = around.union(copperweft_geom::Aabb::from_point(component.at));
            }
            for (_, track) in board.tracks.iter() {
                for point in &track.points {
                    around = around.union(copperweft_geom::Aabb::from_point(*point));
                }
            }
        }
        let low = if around.is_empty() {
            Point::new(Nm::ZERO, Nm::ZERO)
        } else {
            // Even for dimensions that do not halve evenly, the width and height stay the numbers that were entered
            let centre = around.center();
            Point::new(centre.x - width / 2, centre.y - height / 2)
        };
        let rect = Contour::from_aabb(copperweft_geom::Aabb::from_corners(
            low,
            Point::new(low.x + width, low.y + height),
        ));
        if board.outline == [rect.clone()] {
            return;
        }
        let set =
            ChangeSet::new(tr!("Set the board outline"), Author::Human).with(Change::SetOutline {
                outline: vec![rect],
            });
        self.record(board, set);
    }

    /// Deletes a keepout. **Can be undone.**
    pub fn remove_keepout(&mut self, board: &mut Board, id: copperweft_model::KeepoutId) {
        if !board.keepouts.contains(id) {
            return;
        }
        let set = ChangeSet::new(tr!("Delete a keepout"), Author::Human)
            .with(Change::RemoveKeepout { id });
        self.record(board, set);
    }

    /// Changes the role of a net. **Can be undone.** Does nothing if the role is the same.
    pub fn set_net_role(
        &mut self,
        board: &mut Board,
        net: copperweft_model::NetId,
        role: copperweft_model::NetRole,
    ) {
        if board.netlist.get(net).is_none_or(|have| have.role == role) {
            return;
        }
        let mut set = ChangeSet::new(tr!("Net role"), Author::Human);
        set.push(Change::SetNetRole { id: net, role });
        self.record(board, set);
    }

    /// Rotates the selected components by 90° (counter-clockwise, about the component's origin). **One undo takes it back.**
    pub fn rotate_components(&mut self, board: &mut Board) {
        let moves: Vec<_> = self
            .selection
            .iter()
            .filter_map(|object| {
                let ObjectRef::Component(id) = object else {
                    return None;
                };
                let component = board.components.get(id)?;
                Some((
                    id,
                    component.at,
                    (component.rotation + copperweft_units::Angle::from_deg(90)).normalized(),
                ))
            })
            .collect();
        // Even when rotated, the connected tracks follow
        self.move_parts(board, tr!("Rotate components"), &moves);
    }

    /// Flips the selected components (front ↔ back). **One undo takes it back.**
    ///
    /// A component on the back takes the mirrored shape, and its SMD pads sit on the back copper layer
    /// (`Component::transform` and `Pad::copper_layers` do that).
    pub fn flip_components(&mut self, board: &mut Board) {
        let mut set = ChangeSet::new(tr!("Flip components"), Author::Human);
        for object in self.selection.iter() {
            let ObjectRef::Component(id) = object else {
                continue;
            };
            let Some(component) = board.components.get(id) else {
                continue;
            };
            set.push(Change::SetComponentSide {
                id,
                side: component.side.flipped(),
            });
        }
        self.record(board, set);
    }

    /// Gives the selected components a value and a part number. **Can be undone.**
    ///
    /// **Without a part number a component is nothing in particular.** Symbol
    /// import, the ERC and the BOM all look a component up by part number or
    /// value, so a component placed in the window was picked up by none of
    /// them. An empty part number means "no part number". The other sourcing
    /// fields (the manufacturer and so on) are kept. If nothing changes,
    /// nothing is pushed on the history.
    pub fn set_component_info(&mut self, board: &mut Board, value: &str, mpn: &str) {
        self.set_part_details(board, value, mpn, None);
    }

    pub fn set_part_details(
        &mut self,
        board: &mut Board,
        value: &str,
        mpn: &str,
        assembly: Option<(&str, bool)>,
    ) {
        let value = value.trim();
        let mpn = mpn.trim();
        let mut set = ChangeSet::new(tr!("Component value and part number"), Author::Human);
        for object in self.selection.iter() {
            let ObjectRef::Component(id) = object else {
                continue;
            };
            let Some(component) = board.components.get(id) else {
                continue;
            };
            let mut sourcing = component.sourcing.clone().unwrap_or_default();
            let mut dnp = component.dnp;
            if let Some((maker, skip)) = assembly {
                sourcing.manufacturer = (!maker.trim().is_empty()).then(|| maker.trim().to_owned());
                dnp = skip;
            }
            sourcing.mpn = (!mpn.is_empty()).then(|| mpn.to_string());
            let sourcing =
                (sourcing != copperweft_model::Sourcing::default()).then(|| Box::new(sourcing));
            if component.dnp == dnp
                && component.value == value
                && component.sourcing.as_ref() == sourcing.as_deref()
            {
                continue;
            }
            set.push(Change::SetComponentInfo {
                id,
                dnp,
                value: value.to_string(),
                sourcing,
            });
        }
        self.record(board, set);
    }

    /// Creates a net. **Can be undone.**
    pub fn add_net(
        &mut self,
        board: &mut Board,
        name: impl Into<String>,
    ) -> Option<copperweft_model::NetId> {
        let name = name.into();
        if name.trim().is_empty() {
            return None;
        }
        // **The role is inferred from the name and set along with it.** A name
        // such as `GND`, `ANT` or `VBAT` settles the role, and the rules for
        // track width, layer and clearance apply as they are. If it cannot be
        // inferred the net is unclassified. If it is wrong, a person changes it.
        let role = copperweft_model::infer_role(&copperweft_model::Net::new(name.clone()))
            .map_or(copperweft_model::NetRole::Unknown, |guess| guess.role);
        let mut set = ChangeSet::new(tr!("Create a net"), Author::Human);
        set.push(Change::AddNet {
            id: None,
            name: name.clone(),
            role,
        });
        self.record(board, set);
        board
            .netlist
            .iter()
            .find(|(_, net)| net.name == name)
            .map(|(id, _)| id)
    }

    /// Puts the pad pressed last into the given net. **Can be undone.**
    ///
    /// **Without a net, connectivity cannot be checked.** It becomes copper
    /// that neither the ratsnest nor the autorouter takes into account.
    pub fn assign_last_pad(
        &mut self,
        board: &mut Board,
        net: Option<copperweft_model::NetId>,
    ) -> Option<String> {
        let pad = self.last_pad?;
        let component = board.components.get(pad.component)?;
        let footprint = board.footprints.get(component.footprint)?;
        let name = footprint.pads.get(pad.index)?.name.clone();
        let pin = copperweft_model::PinRef::new(component.reference.clone(), name);
        let mut set = ChangeSet::new(tr!("Connect a pad"), Author::Human);
        set.push(Change::AssignPin {
            pin: pin.clone(),
            net,
        });
        self.record(board, set);
        net.and_then(|net| board.netlist.get(net))
            .map(|net| net.name.clone())
    }

    /// Locks / unlocks what is selected.
    pub fn set_locked(&mut self, board: &mut Board, locked: bool) {
        if self.selection.is_empty() {
            return;
        }
        let set = copperweft_edit::plan_lock(board, self.selection.iter(), locked);
        self.record(board, set);
    }

    /// The board was replaced from outside (a project someone else wrote was read again).
    ///
    /// **The undo history is discarded.** One step of the history is "the
    /// difference from the previous board", so applied to a different board
    /// it moves unrelated objects. What is half-drawn is discarded for the
    /// same reason, and objects that are gone are removed from the selection.
    /// The person's stance, such as the tool, the layer and the track width, is kept.
    pub fn board_replaced(&mut self, board: &Board) {
        self.undo.clear();
        self.redo.clear();
        self.state = ToolState::Idle;
        self.dragging = None;
        self.hovered = None;
        self.last_pad = None;
        self.prune_selection(board);
        self.edits += 1;
    }

    /// The number of edits. If it has gone up, the board has changed.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// The number of steps that can be undone. Used to **order steps outside the board (moving a symbol
    /// in the schematic) in the same sequence as the board's steps**: it lets one remember after which step that step was made.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// Discards the redo queue. When a new step is made outside the board,
    /// the steps undone before it must not be revived by "redo".
    pub fn clear_redo(&mut self) {
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, board: &mut Board) {
        if let Some(step) = self.undo.pop()
            && let Ok(back) = step.revert(board)
        {
            self.redo.push(back);
            self.edits += 1;
            // If something that is gone stays selected, the next action points at an object that does not exist
            self.prune_selection(board);
        }
    }

    pub fn redo(&mut self, board: &mut Board) {
        if let Some(step) = self.redo.pop()
            && let Ok(back) = step.revert(board)
        {
            self.undo.push(back);
            self.edits += 1;
            self.prune_selection(board);
        }
    }

    // ---- Internals ----

    /// Turns the cursor position into the point after snapping.
    ///
    /// **The destination is not rounded.** Rounded onto the 45° lines, the
    /// track would not reach the grid point aimed at, and aiming at a pad
    /// would give a single segment at an odd angle. The destination is left
    /// as it is, and the way there is joined with two segments in 45° steps
    /// ([`Self::bend_between`]).
    fn resolve(&self, board: &Board, at: Point) -> Point {
        snap(board, at, self.active_layer, &self.snap).at
    }

    /// The corner when `from` and `to` are joined "straight, then 45°".
    ///
    /// `None` if a single vertical, horizontal or 45° segment joins them.
    /// **Straight first, entering the destination at 45°** (no bend right after leaving a pad).
    fn bend_between(&self, from: Point, to: Point) -> Option<Point> {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        if dx == Nm::ZERO || dy == Nm::ZERO || dx.abs() == dy.abs() {
            return None;
        }
        let sign = |value: Nm, size: Nm| {
            if value < Nm::ZERO {
                Nm::ZERO - size
            } else {
                size
            }
        };
        Some(if dx.abs() > dy.abs() {
            Point::new(to.x - sign(dx, dy.abs()), from.y)
        } else {
            Point::new(from.x, to.y - sign(dy, dx.abs()))
        })
    }

    fn click_select(&mut self, board: &Board, at: Point, modifiers: Modifiers) {
        let tolerance = self.snap.radius;
        let hit = pick_one(board, at, tolerance, &self.filter());
        self.last_pad = hit.and_then(|hit| hit.pad);
        match hit {
            Some(hit) if modifiers.toggle => self.selection.toggle(hit.object),
            Some(hit) if modifiers.add => self.selection.add(hit.object),
            Some(hit) => self.selection.set(hit.object),
            // **Pressing empty space clears the selection.** It leaves a way back from a mistaken press.
            None if !modifiers.add && !modifiers.toggle => self.selection.clear(),
            None => {}
        }
    }

    fn click_zone(&mut self, board: &mut Board, at: Point) {
        let near = self.snap.radius;
        match &mut self.state {
            ToolState::Outlining {
                points, preview, ..
            } => {
                // **Pressing the start point again, or pressing the same place twice, closes the shape.**
                //
                // A double click or Enter closes it too, but after enclosing an
                // area nothing on the screen says so; pressing the start point is
                // what a person tries.
                let closes = points
                    .first()
                    .is_some_and(|first| points.len() >= 3 && first.distance(at) <= near);
                if points.last() == Some(&at) || closes {
                    // With fewer than 3 points, take it as a repeated press and ignore it
                    if points.len() >= 3 {
                        self.finish(board);
                    }
                    return;
                }
                points.push(at);
                *preview = at;
            }
            _ => {
                self.state = ToolState::Outlining {
                    points: vec![at],
                    preview: at,
                    layer: self.active_layer,
                };
            }
        }
    }

    fn click_route(&mut self, board: &mut Board, at: Point, on_copper: bool) {
        // The way from the last bend to here. If they cannot be joined straight, one corner goes in between.
        let mut leg: Vec<Point> = Vec::new();
        if let ToolState::Routing { points, .. } = &self.state
            && let Some(&from) = points.last()
            && from != at
        {
            leg.extend(self.bend_between(from, at));
            leg.push(at);
        }
        // **A track that enters a keepout is not allowed to be drawn.** Rather than scolding in the DRC after it is drawn,
        // it is stopped before. The half-drawn track is left as it is, so another way can be chosen.
        if let ToolState::Routing { points, layer, .. } = &self.state
            && let Some(&from) = points.last()
        {
            let mut start = from;
            for &end in &leg {
                if let Some(name) = self.track_keepout(board, start, end, *layer) {
                    self.refusal = Some(tr!(
                        "A track cannot be routed into keepout \"{name}\"",
                        name = name
                    ));
                    return;
                }
                start = end;
            }
        }
        match &mut self.state {
            // Changing the tool discards what is half-drawn, so a half-drawn
            // outline never arrives here. If it does, start over as a track.
            ToolState::Idle | ToolState::Outlining { .. } => {
                self.state = ToolState::Routing {
                    points: vec![at],
                    preview: at,
                    bend: None,
                    layer: self.active_layer,
                    width: self.track_width,
                };
            }
            ToolState::Routing {
                points,
                preview,
                bend,
                ..
            } => {
                // Pressing the same place twice finishes. So that a dead end does not leave the person stuck.
                if points.last() == Some(&at) {
                    self.finish(board);
                    return;
                }
                points.extend(leg);
                *preview = at;
                *bend = None;
                // **Once it reaches copper, it ends there.** Pressing a pad, the end of a track or a via
                // means "connect here". If the track kept growing after the press, there would be no telling
                // how to end it.
                if on_copper {
                    self.finish(board);
                }
            }
        }
    }

    /// Turns the half-drawn polyline into a [`Change`].
    fn commit_run(&mut self, board: &Board, set: &mut ChangeSet) {
        let _ = board;
        let ToolState::Routing {
            points,
            layer,
            width,
            ..
        } = &self.state
        else {
            return;
        };
        // With a single point no copper is added. **Do not make a track of zero length.**
        if points.len() < 2 {
            return;
        }
        let mut track = Track::new(points.clone(), *width, *layer);
        track.net = self.active_net;
        // **Drawn by a person, and recorded so**: the machine neither moves nor removes it
        track.provenance = copperweft_model::Provenance::human();
        set.push(Change::add_track(track));
    }

    fn filter(&self) -> PickFilter {
        PickFilter::everything().on_layers([self.active_layer])
    }

    /// Commits a change and pushes it on the undo history.
    ///
    /// **Does nothing if it is empty.** With an empty Undo on the stack,
    /// some presses of Ctrl+Z would do nothing, which confuses people.
    fn record(&mut self, board: &mut Board, set: ChangeSet) {
        if set.is_empty() {
            return;
        }
        if let Ok(undo) = apply(board, &set) {
            self.undo.push(undo);
            self.edits += 1;
            // **A new action discards the redo stack.**
            // Keeping it would make it impossible to decide which branch of the forked history to follow.
            self.redo.clear();
        }
    }

    fn prune_selection(&mut self, board: &Board) {
        let gone: Vec<ObjectRef> = self
            .selection
            .iter()
            .filter(|object| match object {
                ObjectRef::Track(id) => board.tracks.get(*id).is_none(),
                ObjectRef::Via(id) => board.vias.get(*id).is_none(),
                ObjectRef::Zone(id) => board.zones.get(*id).is_none(),
                ObjectRef::Component(id) => board.components.get(*id).is_none(),
            })
            .collect();
        for object in gone {
            self.selection.remove(object);
        }
    }
}

/// The name of a keepout as shown to the person.
fn keepout_label(keepout: &copperweft_model::Keepout) -> String {
    keepout
        .name
        .clone()
        .unwrap_or_else(|| tr!("unnamed").to_owned())
}

/// The modifier keys that are held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// Shift. Adds to the selection.
    pub add: bool,
    /// Ctrl / Cmd. Toggles the selection.
    pub toggle: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Component, Footprint, Pad, PadShape};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    const L1: CopperLayer = CopperLayer(0);
    const L4: CopperLayer = CopperLayer(3);

    fn editor() -> Editor {
        Editor::new(L1, mm("0.2").unwrap())
    }

    fn board_with_pads() -> Board {
        let mut board = Board::new();
        let mut footprint = Footprint::new("P");
        for (name, at) in [("1", p("0", "0")), ("2", p("2", "0"))] {
            footprint.pads.push(Pad::smd(
                name,
                PadShape::Rect {
                    width: mm("0.6").unwrap(),
                    height: mm("0.6").unwrap(),
                },
                at,
            ));
        }
        let fp = board.footprints.insert(footprint);
        board
            .components
            .insert(Component::new("R1", fp, p("5", "5")));
        board
    }

    #[test]
    fn drawing_a_track_adds_exactly_one_track() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        assert_eq!(board.tracks.len(), 1);
        let track = board.tracks.iter().next().expect("a track").1;
        assert_eq!(track.points, vec![p("0", "0"), p("5", "0")]);
        assert_eq!(track.layer, L1);
    }

    fn antenna_keepout() -> copperweft_model::Keepout {
        copperweft_model::Keepout::antenna(
            "ANT",
            Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                p("3", "-1"),
                p("6", "1"),
            )),
        )
    }

    /// ★ A track that crosses a keepout cannot be drawn. The half-drawn track stays, and a reason is given.
    #[test]
    fn a_track_into_a_keepout_is_refused() {
        let mut board = Board::new();
        board.keepouts.insert(antenna_keepout());
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        // Both a track that ends inside and one that passes through
        for to in [p("5", "0"), p("8", "0")] {
            editor.click(&mut board, to, Modifiers::default());
            assert!(editor.take_refusal().is_some_and(|why| why.contains("ANT")));
        }
        // It can be routed around
        editor.click(&mut board, p("0", "3"), Modifiers::default());
        assert_eq!(editor.take_refusal(), None);
        editor.finish(&mut board);
        let track = board.tracks.iter().next().expect("a track").1;
        assert_eq!(track.points, vec![p("0", "0"), p("0", "3")]);
    }

    /// A track of a net class listed as an exception can pass through the keepout.
    #[test]
    fn an_excepted_class_routes_through_a_keepout() {
        let mut board = Board::new();
        board.keepouts.insert(antenna_keepout().allowing("RF"));
        let mut editor = editor();
        editor.set_active_class(Some("RF".to_owned()));
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        assert_eq!(editor.take_refusal(), None);
        assert_eq!(board.tracks.len(), 1);
    }

    /// ★ Inside a keepout that forbids vias, changing the layer places no via. The layer does not change either.
    #[test]
    fn a_via_in_a_keepout_is_refused() {
        let mut board = Board::new();
        board.keepouts.insert(copperweft_model::Keepout::new(
            Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                p("3", "-1"),
                p("6", "1"),
            )),
            copperweft_model::KeepoutScope::Layers {
                layers: vec![CopperLayer(1)],
            },
            copperweft_model::KeepoutRules {
                no_via: true,
                ..copperweft_model::KeepoutRules::default()
            },
        ));
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        // The track can be drawn (only vias are forbidden, and on an inner layer at that)
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        assert_eq!(editor.take_refusal(), None);
        // A via from front to back also goes through the inner layer, so it cannot be placed
        editor.set_layer(&mut board, CopperLayer(3));
        assert!(editor.take_refusal().is_some());
        assert_eq!(board.vias.len(), 0);
        assert_eq!(editor.active_layer(), L1);
    }

    /// **Esc adds not a single piece of copper.**
    #[test]
    fn cancelling_leaves_no_copper() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.cancel();
        assert_eq!(board.tracks.len(), 0);
        assert_eq!(*editor.state(), ToolState::Idle);
    }

    #[test]
    fn a_single_click_makes_no_zero_length_track() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.finish(&mut board);
        assert_eq!(board.tracks.len(), 0);
    }

    #[test]
    fn a_bend_becomes_one_polyline() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        for at in [p("0", "0"), p("5", "0"), p("5", "5")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.tracks.len(), 1);
        assert_eq!(board.tracks.iter().next().unwrap().1.points.len(), 3);
    }

    /// The start of a track snaps to the centre of the pad. **No unconnected track is made.**
    #[test]
    fn routing_starts_from_the_pad_centre() {
        let mut board = board_with_pads();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        // Press a little off the centre of the pad
        editor.click(&mut board, p("5.02", "4.98"), Modifiers::default());
        editor.click(&mut board, p("8", "5"), Modifiers::default());
        editor.finish(&mut board);
        let track = board.tracks.iter().next().expect("a track").1;
        assert_eq!(track.points[0], p("5", "5"), "not on the centre of the pad");
    }

    /// **The destination stays as it is, and the way there is joined with two segments in 45° steps.**
    ///
    /// Rounding the destination onto the 45° lines would leave the track short of the grid point that was pressed.
    #[test]
    fn a_target_off_the_45_degree_lines_is_reached_with_one_bend() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        // The corner is visible in the half-drawn track too
        editor.hover(&board, p("10", "0.5"));
        assert!(matches!(
            editor.state(),
            ToolState::Routing { bend: Some(bend), .. } if *bend == p("9.5", "0")
        ));
        editor.click(&mut board, p("10", "0.5"), Modifiers::default());
        editor.finish(&mut board);
        let track = board.tracks.iter().next().expect("a track").1;
        // Goes straight, and enters the destination at 45°
        assert_eq!(
            track.points,
            vec![p("0", "0"), p("9.5", "0"), p("10", "0.5")]
        );
        // When the vertical part is longer, vertical goes first
        let mut editor = self::editor();
        let mut board = Board::new();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("-1", "-4"), Modifiers::default());
        editor.finish(&mut board);
        let track = board.tracks.iter().next().expect("a track").1;
        assert_eq!(track.points, vec![p("0", "0"), p("0", "-3"), p("-1", "-4")]);
    }

    /// **No corner is put in for a destination that can be joined straight.**
    #[test]
    fn a_target_on_a_45_degree_line_needs_no_bend() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("3", "3"), Modifiers::default());
        editor.click(&mut board, p("3", "6"), Modifiers::default());
        editor.finish(&mut board);
        let track = board.tracks.iter().next().expect("a track").1;
        assert_eq!(track.points, vec![p("0", "0"), p("3", "3"), p("3", "6")]);
    }

    /// ★ **Pressing a pad ends the track there.**
    ///
    /// A track that kept growing after a pad was pressed could not be ended
    /// without knowing about the double click or Enter.
    #[test]
    fn clicking_a_pad_ends_the_track_there() {
        let mut board = board_with_pads();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        // Empty space is a bend. It still continues
        editor.click(&mut board, p("5", "8"), Modifiers::default());
        assert!(matches!(editor.state(), ToolState::Routing { .. }));
        assert_eq!(board.tracks.len(), 0);
        // On to the other pad. It is finished at the moment of the press
        let other = p("7", "5");
        editor.click(&mut board, other, Modifiers::default());
        assert_eq!(
            *editor.state(),
            ToolState::Idle,
            "still going after a pad was pressed"
        );
        assert_eq!(board.tracks.len(), 1);
        let track = board.tracks.iter().next().expect("a track").1;
        assert_eq!(track.points.first(), Some(&p("5", "5")));
        assert_eq!(track.points.last(), Some(&other));
        // One undo takes it back
        editor.undo(&mut board);
        assert_eq!(board.tracks.len(), 0);
    }

    /// **A right click finishes what is half-drawn as far as it goes.** If there is not enough, it is discarded.
    #[test]
    fn a_right_click_ends_what_is_being_drawn() {
        let mut board = Board::new();
        let mut editor = editor();
        assert!(
            !editor.finish_or_cancel(&mut board),
            "nothing is being drawn"
        );
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("4", "0"), Modifiers::default());
        assert!(editor.finish_or_cancel(&mut board));
        assert_eq!(board.tracks.len(), 1);
        assert_eq!(*editor.state(), ToolState::Idle);
        // With a single point no copper is added, and nothing half-drawn is left either
        editor.click(&mut board, p("8", "8"), Modifiers::default());
        assert!(editor.finish_or_cancel(&mut board));
        assert_eq!(board.tracks.len(), 1);
        assert_eq!(*editor.state(), ToolState::Idle);
    }

    /// ★ **An enclosure closes when its start point is pressed again.**
    ///
    /// A double click or Enter is not the only way to close it.
    #[test]
    fn clicking_the_first_corner_again_closes_the_shape() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Keepout);
        for (x, y) in [("0", "0"), ("6", "0"), ("6", "4"), ("0", "4")] {
            editor.click(&mut board, p(x, y), Modifiers::default());
        }
        assert_eq!(board.keepouts.len(), 0);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        assert_eq!(
            board.keepouts.len(),
            1,
            "pressing the start point does not close it"
        );
        assert_eq!(*editor.state(), ToolState::Idle);
        let keepout = board.keepouts.iter().next().expect("a keepout").1;
        assert_eq!(
            keepout.outline.points().len(),
            4,
            "the start point is in twice"
        );
        assert_eq!(keepout.scope, copperweft_model::KeepoutScope::AllLayers);
        assert!(keepout.rules.forbids_zones());

        // It can be drawn with a chosen name, layer and set of forbidden things
        *editor.keepout_options() = KeepoutOptions {
            name: " RF ".into(),
            active_layer_only: true,
            routing_only: true,
        };
        for (x, y) in [("0", "10"), ("6", "10"), ("6", "14"), ("0", "10")] {
            editor.click(&mut board, p(x, y), Modifiers::default());
        }
        let keepout = board.keepouts.iter().nth(1).expect("the second one").1;
        assert_eq!(keepout.name.as_deref(), Some("RF"));
        assert_eq!(
            keepout.scope,
            copperweft_model::KeepoutScope::Layers { layers: vec![L1] }
        );
        assert!(keepout.rules.forbids_tracks() && !keepout.rules.forbids_zones());

        // Pressing the same corner twice closes it too (the same for a zone)
        editor.set_tool(Tool::Zone);
        for (x, y) in [("10", "0"), ("16", "0"), ("16", "4"), ("16", "4")] {
            editor.click(&mut board, p(x, y), Modifiers::default());
        }
        assert_eq!(board.zones.len(), 1);
        // With only 2 points, pressing the start point again does nothing
        editor.click(&mut board, p("20", "0"), Modifiers::default());
        editor.click(&mut board, p("24", "0"), Modifiers::default());
        editor.click(&mut board, p("20", "0"), Modifiers::default());
        assert_eq!(board.zones.len(), 1);
    }

    /// ★ **What lies wholly inside the enclosed area is selected.**
    #[test]
    fn a_box_selects_what_lies_wholly_inside() {
        let mut board = board_with_pads();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("20", "20"), Modifiers::default());
        editor.click(&mut board, p("24", "20"), Modifiers::default());
        editor.finish(&mut board);
        editor.set_tool(Tool::Select);
        let area = |a: Point, b: Point| copperweft_geom::Aabb::from_corners(a, b);
        // A box that takes in only half of the track does not select it
        editor.select_within(&board, area(p("19", "19"), p("22", "21")), false);
        assert!(editor.selection().is_empty());
        editor.select_within(&board, area(p("19", "19"), p("25", "21")), false);
        assert_eq!(editor.selection().len(), 1);
        // Add the component
        editor.select_within(&board, area(p("-50", "-50"), p("18", "18")), true);
        assert!(editor.selection().len() >= 2, "it was not added");
        assert!(
            editor
                .selection()
                .iter()
                .any(|object| matches!(object, ObjectRef::Component(_)))
        );
    }

    /// ★ **Changing the dimensions does not move the centre of the outline.**
    ///
    /// Entering the dimensions again on a board laid out around the origin shifted only the outline up and to the right.
    #[test]
    fn a_typed_outline_keeps_the_centre_of_the_old_one() {
        let mut board = Board::new();
        let mut editor = editor();
        board
            .outline
            .push(Contour::from_aabb(copperweft_geom::Aabb::from_corners(
                p("-15", "-15"),
                p("15", "15"),
            )));
        let mm = |v: &str| copperweft_units::mm(v).expect("mm");
        editor.set_rect_outline(&mut board, mm("30"), mm("30"));
        assert!(
            !editor.can_undo(),
            "rewritten although the dimensions are the same"
        );
        editor.set_rect_outline(&mut board, mm("40"), mm("20"));
        let bounds = board.outline[0].aabb();
        assert_eq!(
            (bounds.min(), bounds.max()),
            (p("-20", "-10"), p("20", "10"))
        );

        // With no outline, it is centred on the components that are placed
        let mut board = board_with_pads();
        let centre = {
            let mut all = copperweft_geom::Aabb::EMPTY;
            for (_, component) in board.components.iter() {
                all = all.union(copperweft_geom::Aabb::from_point(component.at));
            }
            all.center()
        };
        editor.set_rect_outline(&mut board, mm("40"), mm("20"));
        assert_eq!(board.outline[0].aabb().center(), centre);

        // On an empty board the lower left is the origin
        let mut board = Board::new();
        editor.set_rect_outline(&mut board, mm("40"), mm("20"));
        assert_eq!(board.outline[0].aabb().min(), p("0", "0"));
    }

    /// **Changing the layer drops a via.** Without it the track is cut between layers.
    #[test]
    fn changing_layer_mid_route_drops_a_via() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_layer(&mut board, L4);
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.finish(&mut board);

        assert_eq!(board.vias.len(), 1, "no via was placed");
        let via = board.vias.iter().next().unwrap().1;
        assert_eq!(via.at, p("5", "0"));

        let layers: Vec<CopperLayer> = board.tracks.iter().map(|(_, t)| t.layer).collect();
        assert!(layers.contains(&L1) && layers.contains(&L4), "{layers:?}");
    }

    /// ★ **The via goes through the whole board**, also when the track only moves to
    /// the next layer: every via is drilled through, so a via between two layers
    /// only would come back without pads on the others. Its size is the one given.
    #[test]
    fn a_layer_change_places_a_through_via_of_the_given_size() {
        let mut board = Board::new();
        board.stackup = copperweft_model::Stackup::standard(6);
        let mut editor = editor();
        editor.set_via_size(mm("0.8").unwrap(), mm("0.4").unwrap());
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_layer(&mut board, CopperLayer(1));
        editor.finish(&mut board);

        let via = board.vias.iter().next().expect("a via").1;
        assert_eq!((via.from, via.to), (CopperLayer(0), CopperLayer(5)));
        assert_eq!(
            (via.diameter, via.drill),
            (mm("0.8").unwrap(), mm("0.4").unwrap())
        );
    }

    /// ★ **Copper drawn by hand is recorded as a person's**, the track and the via:
    /// the commands that remove or redo the machine's copper tell by the author.
    #[test]
    fn hand_drawn_copper_is_recorded_as_a_persons() {
        use copperweft_model::Author;
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_layer(&mut board, L4);
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.finish(&mut board);

        assert_eq!(board.tracks.len(), 2);
        assert!(
            board
                .tracks
                .values()
                .all(|track| track.provenance.author == Author::Human)
        );
        assert!(
            board
                .vias
                .values()
                .all(|via| via.provenance.author == Author::Human)
        );
    }

    #[test]
    fn switching_tools_throws_away_the_half_drawn_track() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_tool(Tool::Select);
        assert_eq!(*editor.state(), ToolState::Idle);
        assert_eq!(board.tracks.len(), 0);
    }

    /// **One action = one undo.**
    #[test]
    fn one_track_is_one_undo() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        for at in [p("0", "0"), p("5", "0"), p("5", "5")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.tracks.len(), 1);
        editor.undo(&mut board);
        assert_eq!(board.tracks.len(), 0, "one undo does not remove it");
        editor.redo(&mut board);
        assert_eq!(board.tracks.len(), 1, "redo does not bring it back");
    }

    #[test]
    fn undo_of_a_layer_change_removes_the_via_too() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_layer(&mut board, L4);
        editor.undo(&mut board);
        assert_eq!(board.vias.len(), 0);
        assert_eq!(board.tracks.len(), 0);
    }

    #[test]
    fn nothing_to_undo_is_not_an_error() {
        let mut board = Board::new();
        let mut editor = editor();
        assert!(!editor.can_undo());
        editor.undo(&mut board);
        editor.redo(&mut board);
    }

    /// **A new action discards the redo stack.**
    #[test]
    fn a_new_edit_drops_the_redo_stack() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        editor.undo(&mut board);
        assert!(editor.can_redo());

        editor.click(&mut board, p("0", "5"), Modifiers::default());
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.finish(&mut board);
        assert!(!editor.can_redo(), "the forked history is still there");
    }

    #[test]
    fn clicking_copper_selects_it() {
        let mut board = Board::new();
        let id = board.tracks.insert(Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let mut editor = editor();
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        assert!(editor.selection().contains(ObjectRef::Track(id)));
    }

    #[test]
    fn clicking_empty_space_clears_the_selection() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let mut editor = editor();
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        assert_eq!(editor.selection().len(), 1);
        editor.click(&mut board, p("50", "50"), Modifiers::default());
        assert!(editor.selection().is_empty());
    }

    #[test]
    fn shift_adds_to_the_selection() {
        let mut board = Board::new();
        for y in ["0", "5"] {
            board.tracks.insert(Track::segment(
                p("0", y),
                p("10", y),
                mm("0.2").unwrap(),
                L1,
            ));
        }
        let mut editor = editor();
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.click(
            &mut board,
            p("5", "5"),
            Modifiers {
                add: true,
                toggle: false,
            },
        );
        assert_eq!(editor.selection().len(), 2);
    }

    #[test]
    fn deleting_removes_the_selected_copper() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let mut editor = editor();
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.delete_selection(&mut board);
        assert_eq!(board.tracks.len(), 0);
        assert!(editor.selection().is_empty());
        editor.undo(&mut board);
        assert_eq!(board.tracks.len(), 1, "what was deleted does not come back");
    }

    /// If something removed by an undo stays selected, the next action points at nothing.
    #[test]
    fn undo_forgets_objects_that_no_longer_exist() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        editor.set_tool(Tool::Select);
        editor.click(&mut board, p("2", "0"), Modifiers::default());
        assert_eq!(editor.selection().len(), 1);
        editor.undo(&mut board);
        assert!(
            editor.selection().is_empty(),
            "an object that is gone is still selected"
        );
    }

    #[test]
    fn locking_is_one_undoable_step() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let mut editor = editor();
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_locked(&mut board, true);
        assert!(board.tracks.iter().all(|(_, t)| t.provenance.locked));
        editor.undo(&mut board);
        assert!(board.tracks.iter().all(|(_, t)| !t.provenance.locked));
    }

    /// The look of the half-drawn track can be read. The GUI draws this.
    #[test]
    fn the_half_drawn_track_is_visible_to_the_view() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.hover(&board, p("4", "0"));
        match editor.state() {
            ToolState::Routing {
                points, preview, ..
            } => {
                assert_eq!(points, &vec![p("0", "0")]);
                assert_eq!(*preview, p("4", "0"));
            }
            other => panic!("not a half-drawn track: {other:?}"),
        }
    }

    /// **Changing the track width does not lose the work so far.**
    ///
    /// The width is a setting of the `Editor`, not a reason to build a new one:
    /// the undo history, the tool and the grid stay as they are.
    #[test]
    fn changing_the_track_width_keeps_everything_else() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.snap_settings().grid = mm("0.5").unwrap();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        let edits = editor.edits();

        editor.set_track_width(mm("0.5").unwrap());

        assert_eq!(editor.track_width(), mm("0.5").unwrap());
        assert!(editor.can_undo(), "the undo history was lost");
        assert_eq!(editor.tool(), Tool::Route, "the tool changed");
        assert_eq!(
            editor.snap_settings().grid,
            mm("0.5").unwrap(),
            "the grid was reset"
        );
        assert_eq!(editor.edits(), edits, "the number of edits was reset");

        // The new width applies from the next track drawn
        editor.click(&mut board, p("0", "5"), Modifiers::default());
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.finish(&mut board);
        let widths: Vec<Nm> = board.tracks.iter().map(|(_, t)| t.width).collect();
        assert!(widths.contains(&mm("0.5").unwrap()), "{widths:?}");
        assert!(
            widths.contains(&mm("0.2").unwrap()),
            "the copper already drawn changed too: {widths:?}"
        );
    }

    /// **Changing the net of a zone is taken back by one undo too.** Left out of the history,
    /// Ctrl+Z would remove the action before it instead (drawing the zone, for example).
    #[test]
    fn a_zone_net_change_is_one_undo() {
        let mut board = Board::new();
        let gnd = board.netlist.add(copperweft_model::Net::new("GND"));
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        for at in [p("0", "0"), p("10", "0"), p("10", "10"), p("0", "10")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        let id = *board.zones.iter().next().unwrap().0;
        editor.selection_mut().set(ObjectRef::Zone(id));

        editor.set_zone_net(&mut board, Some(gnd));
        assert_eq!(board.zones.get(id).unwrap().net, Some(gnd));
        // Choosing the same net again does not add to the history
        let edits = editor.edits();
        editor.set_zone_net(&mut board, Some(gnd));
        assert_eq!(editor.edits(), edits);

        editor.undo(&mut board);
        assert_eq!(board.zones.len(), 1, "the zone itself was removed");
        assert_eq!(
            board.zones.get(id).unwrap().net,
            None,
            "the net does not come back"
        );
        editor.redo(&mut board);
        assert_eq!(board.zones.get(id).unwrap().net, Some(gnd));
    }

    /// **A component can be rotated and flipped.** One undo takes back either.
    #[test]
    fn a_part_is_rotated_and_flipped() {
        use copperweft_model::Side;
        use copperweft_units::Angle;
        let mut board = Board::new();
        let fp = board.footprints.insert(Footprint::new("R"));
        let id = board
            .components
            .insert(Component::new("R1", fp, p("3", "4")));
        let mut editor = editor();
        editor.selection_mut().set(ObjectRef::Component(id));

        editor.rotate_components(&mut board);
        assert_eq!(
            board.components.get(id).unwrap().rotation,
            Angle::from_deg(90)
        );
        assert_eq!(
            board.components.get(id).unwrap().at,
            p("3", "4"),
            "the position moved"
        );
        for _ in 0..3 {
            editor.rotate_components(&mut board);
        }
        assert_eq!(
            board.components.get(id).unwrap().rotation,
            Angle::ZERO,
            "does not come full circle"
        );

        editor.flip_components(&mut board);
        assert_eq!(board.components.get(id).unwrap().side, Side::Bottom);
        editor.undo(&mut board);
        assert_eq!(board.components.get(id).unwrap().side, Side::Top);
    }

    /// **The role comes from the name.** Left "unclassified", RF and power nets made in
    /// the window would be checked under the default rules.
    #[test]
    fn a_new_net_gets_a_role_from_its_name() {
        use copperweft_model::NetRole;
        let mut board = Board::new();
        let mut editor = editor();
        for (name, role) in [
            ("GND", NetRole::Ground),
            ("ANT", NetRole::Rf),
            ("VBAT", NetRole::Power),
            ("SDA", NetRole::Bus),
            ("FOO", NetRole::Unknown),
        ] {
            let id = editor.add_net(&mut board, name).expect(name);
            assert_eq!(board.netlist.get(id).unwrap().role, role, "{name}");
        }
        // One undo takes back a change of role
        let foo = board.netlist.find_by_name("FOO").unwrap().0;
        editor.set_net_role(&mut board, foo, NetRole::Rf);
        assert_eq!(board.netlist.get(foo).unwrap().role, NetRole::Rf);
        editor.undo(&mut board);
        assert_eq!(board.netlist.get(foo).unwrap().role, NetRole::Unknown);
        assert!(
            board.netlist.find_by_name("FOO").is_some(),
            "the net was removed too"
        );
    }

    /// The selected component gets a value and a part number, and one undo takes it back.
    #[test]
    fn a_part_gets_a_value_and_a_part_number() {
        let mut board = Board::new();
        let fp = board.footprints.insert(Footprint::new("QFN"));
        let id = board
            .components
            .insert(Component::new("U1", fp, p("0", "0")));
        let mut editor = editor();
        editor.selection_mut().set(ObjectRef::Component(id));

        editor.set_component_info(&mut board, " REG-3V3 ", "REG-3V3-QFN24");
        let part = board.components.get(id).unwrap();
        assert_eq!(part.value, "REG-3V3");
        assert_eq!(
            part.sourcing.as_ref().and_then(|s| s.mpn.as_deref()),
            Some("REG-3V3-QFN24")
        );
        // Entering the same values once more does not add to the history
        let edits = editor.edits();
        editor.set_component_info(&mut board, "REG-3V3", "REG-3V3-QFN24");
        assert_eq!(editor.edits(), edits);

        editor.undo(&mut board);
        let part = board.components.get(id).unwrap();
        assert!(part.value.is_empty());
        assert!(
            part.sourcing.is_none(),
            "sourcing information that was not there stayed"
        );
    }

    /// **The outline and a keepout can be drawn.** The outline is replaced, and one undo takes back either.
    #[test]
    fn a_person_draws_the_board_outline_and_a_keepout() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_rect_outline(&mut board, mm("30").unwrap(), mm("30").unwrap());
        assert_eq!(board.outline.len(), 1);
        assert_eq!(
            board.outline[0].aabb(),
            copperweft_geom::Aabb::from_corners(p("0", "0"), p("30", "30"))
        );

        // Drawing it again replaces it (it does not add one)
        editor.set_tool(Tool::Outline);
        for at in [p("0", "0"), p("20", "0"), p("20", "20"), p("0", "20")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.outline.len(), 1);
        assert_eq!(board.outline[0].aabb().width(), mm("20").unwrap());
        editor.undo(&mut board);
        assert_eq!(board.outline[0].aabb().width(), mm("30").unwrap());

        editor.set_tool(Tool::Keepout);
        for at in [p("0", "24"), p("30", "24"), p("30", "30"), p("0", "30")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.keepouts.len(), 1);
        assert!(board.zones.is_empty(), "it became a zone");
        let id = *board.keepouts.iter().next().unwrap().0;
        editor.remove_keepout(&mut board, id);
        assert!(board.keepouts.is_empty());
        editor.undo(&mut board);
        assert_eq!(board.keepouts.len(), 1);
    }

    /// **A person decides the shape of GND.**
    #[test]
    fn a_person_can_draw_a_zone_outline() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        for at in [p("0", "0"), p("10", "0"), p("10", "10"), p("0", "10")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.zones.len(), 1);
        let zone = board.zones.iter().next().unwrap().1;
        assert_eq!(zone.outline.len(), 4);
        assert_eq!(zone.layers, vec![L1]);
    }

    /// ★ A zone is drawn on the net chosen for it — any net — and one drawn over
    /// a zone of another net takes priority there: an island in a plane.
    #[test]
    fn a_zone_is_drawn_on_the_chosen_net_and_over_another_it_wins() {
        let mut board = Board::new();
        let gnd = board.netlist.add(copperweft_model::Net::new("GND"));
        let vdd = board.netlist.add(copperweft_model::Net::new("VDD"));
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        let square = |editor: &mut Editor, board: &mut Board, low: &str, high: &str| {
            for at in [p(low, low), p(high, low), p(high, high), p(low, high)] {
                editor.click(board, at, Modifiers::default());
            }
            editor.finish(board);
        };
        editor.set_new_zone_net(Some(gnd));
        square(&mut editor, &mut board, "0", "20");
        editor.set_new_zone_net(Some(vdd));
        square(&mut editor, &mut board, "5", "10");
        // Beside both, on the same net as the plane: nothing to win against
        editor.set_new_zone_net(Some(gnd));
        square(&mut editor, &mut board, "30", "40");
        let zones: Vec<_> = board.zones.values().collect();
        assert_eq!(zones.len(), 3);
        assert_eq!((zones[0].net, zones[0].priority), (Some(gnd), 0));
        assert_eq!((zones[1].net, zones[1].priority), (Some(vdd), 1));
        assert_eq!((zones[2].net, zones[2].priority), (Some(gnd), 0));
        assert!(
            zones
                .iter()
                .all(|zone| zone.provenance.author == Author::Human)
        );
        // One undo takes the island away again
        editor.undo(&mut board);
        editor.undo(&mut board);
        assert_eq!(board.zones.len(), 1);
    }

    /// **Fewer than 3 points is not an area.** No zone of zero area is made.
    #[test]
    fn fewer_than_three_points_makes_no_zone() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("10", "0"), Modifiers::default());
        editor.finish(&mut board);
        assert_eq!(board.zones.len(), 0);
    }

    #[test]
    fn cancelling_a_zone_leaves_no_copper() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        for at in [p("0", "0"), p("10", "0"), p("10", "10")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.cancel();
        assert_eq!(board.zones.len(), 0);
    }

    /// A zone too is one action = one undo.
    #[test]
    fn a_zone_is_one_undo() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        for at in [p("0", "0"), p("10", "0"), p("10", "10")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.zones.len(), 1);
        editor.undo(&mut board);
        assert_eq!(board.zones.len(), 0);
        editor.redo(&mut board);
        assert_eq!(board.zones.len(), 1);
    }

    /// A zone goes on the layer being edited.
    #[test]
    fn a_zone_lands_on_the_active_layer() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_layer(&mut board, L4);
        editor.set_tool(Tool::Zone);
        for at in [p("0", "0"), p("10", "0"), p("10", "10")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        assert_eq!(board.zones.iter().next().unwrap().1.layers, vec![L4]);
    }

    /// **An outline is not constrained to 45°.** The shape of GND is decided by what the board needs,
    /// and arbitrary angles are needed, as for an antenna keepout.
    #[test]
    fn a_zone_outline_is_not_forced_to_45_degrees() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.snap_settings().to_grid = false;
        editor.set_tool(Tool::Zone);
        for at in [p("0", "0"), p("10", "1.3"), p("10", "10")] {
            editor.click(&mut board, at, Modifiers::default());
        }
        editor.finish(&mut board);
        let zone = board.zones.iter().next().unwrap().1;
        assert_eq!(zone.outline.points()[1], p("10", "1.3"));
    }

    /// The half-drawn outline is visible from the drawing side.
    #[test]
    fn the_half_drawn_outline_is_visible_to_the_view() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Zone);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.hover(&board, p("4", "0"));
        match editor.state() {
            ToolState::Outlining {
                points, preview, ..
            } => {
                assert_eq!(points, &vec![p("0", "0")]);
                assert_eq!(*preview, p("4", "0"));
            }
            other => panic!("not a half-drawn outline: {other:?}"),
        }
    }

    /// **A component can be moved.** One grab and release is one undo.
    #[test]
    fn a_person_can_move_a_part() {
        let mut board = board_with_pads();
        let id = *board.components.iter().next().unwrap().0;
        let before = board.components.get(id).unwrap().at;

        let mut editor = editor();
        editor.click(&mut board, before, Modifiers::default());
        assert!(editor.selection().contains(ObjectRef::Component(id)));

        editor.begin_drag(&board, before);
        assert!(editor.is_dragging());
        editor.end_drag(&mut board, p("8", "8"));

        let after = board.components.get(id).unwrap().at;
        assert_ne!(after, before, "the component did not move");
        editor.undo(&mut board);
        assert_eq!(
            board.components.get(id).unwrap().at,
            before,
            "does not go back"
        );
    }

    /// **A mere press does not move it.** A click meant to select does not wreck the placement.
    #[test]
    fn clicking_without_moving_leaves_the_part_alone() {
        let mut board = board_with_pads();
        let id = *board.components.iter().next().unwrap().0;
        let before = board.components.get(id).unwrap().at;
        let mut editor = editor();
        editor.click(&mut board, before, Modifiers::default());
        editor.begin_drag(&board, before);
        editor.end_drag(&mut board, before);
        assert_eq!(board.components.get(id).unwrap().at, before);
        assert!(
            !editor.can_undo(),
            "history was pushed although nothing moved"
        );
    }

    /// **A placed component can be undone too.** If Ctrl+Z fails here alone, people stop trusting it.
    #[test]
    fn a_placed_part_can_be_undone() {
        let mut board = board_with_pads();
        let footprint = *board.footprints.iter().next().unwrap().0;
        let before = board.components.len();
        let mut editor = editor();
        editor.place_component(&mut board, footprint, "R9", p("20", "20"));
        assert_eq!(board.components.len(), before + 1);
        editor.undo(&mut board);
        assert_eq!(
            board.components.len(),
            before,
            "the placed component is not removed"
        );
        editor.redo(&mut board);
        assert_eq!(board.components.len(), before + 1);
    }

    #[test]
    fn deleting_a_part_is_undoable() {
        let mut board = board_with_pads();
        let id = *board.components.iter().next().unwrap().0;
        let mut editor = editor();
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        assert!(editor.selection().contains(ObjectRef::Component(id)));
        editor.delete_components(&mut board);
        assert_eq!(board.components.len(), 0);
        editor.undo(&mut board);
        assert_eq!(board.components.len(), 1);
    }

    /// Esc releases the grab too.
    #[test]
    fn cancel_releases_the_grab() {
        let mut board = board_with_pads();
        let mut editor = editor();
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.begin_drag(&board, p("5", "5"));
        editor.cancel();
        assert!(!editor.is_dragging());
    }

    /// **A zone means something only once its net is decided.**
    #[test]
    fn a_zone_can_be_given_a_net() {
        use copperweft_geom::{Aabb, Contour};
        let mut board = Board::new();
        let mut netlist = copperweft_model::Netlist::new();
        let gnd = netlist.add(copperweft_model::Net::new("GND"));
        let mut zone = copperweft_model::Zone::new(
            Contour::from_aabb(Aabb::from_corners(p("-5", "-5"), p("5", "5"))),
            vec![L1],
            mm("0.2").unwrap(),
            mm("0.2").unwrap(),
        );
        zone.filled = Some(vec![copperweft_geom::Polygon::new(Contour::from_aabb(
            Aabb::from_corners(p("-5", "-5"), p("5", "5")),
        ))]);
        let id = board.zones.insert(zone);

        let mut editor = editor();
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        assert!(editor.selection().contains(ObjectRef::Zone(id)));
        editor.set_zone_net(&mut board, Some(gnd));

        let zone = board.zones.get(id).expect("a zone");
        assert_eq!(zone.net, Some(gnd));
        // **No old fill is left.** When the net changes, the shape changes too.
        assert!(zone.filled.is_none(), "old copper is left");
    }

    /// **Copper drawn starting from a pad gets a net.**
    ///
    /// Without it, neither the connectivity check nor the ratsnest nor autorouting means anything.
    #[test]
    fn copper_drawn_from_a_pad_carries_its_net() {
        let mut board = Board::new();
        let mut netlist = copperweft_model::Netlist::new();
        let net = netlist.add(copperweft_model::Net::new("N1"));

        let mut editor = editor();
        editor.set_active_net(Some(net));
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.set_layer(&mut board, L4);
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.finish(&mut board);

        assert!(
            board.tracks.iter().all(|(_, track)| track.net == Some(net)),
            "the track has no net"
        );
        assert!(
            board.vias.iter().all(|(_, via)| via.net == Some(net)),
            "the via has no net"
        );
    }

    /// With no net specified, none is set. **Nothing is decided on its own.**
    #[test]
    fn copper_drawn_in_open_space_has_no_net() {
        let mut board = Board::new();
        let mut editor = editor();
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        assert!(board.tracks.iter().all(|(_, track)| track.net.is_none()));
    }

    /// **It remembers which pad was pressed.** That is the one that is given a net.
    #[test]
    fn the_editor_remembers_which_pad_was_clicked() {
        let mut board = board_with_pads();
        let mut editor = editor();
        editor.click(&mut board, p("7", "5"), Modifiers::default());
        let pad = editor.last_pad().expect("the pad was not remembered");
        assert_eq!(pad.index, 1, "should be pad number 2");
        // Pressing empty space forgets it
        editor.click(&mut board, p("50", "50"), Modifiers::default());
        assert!(editor.last_pad().is_none());
    }

    /// **Net edits can be undone too.** If this alone is left out, people stop trusting it.
    #[test]
    fn making_a_net_and_assigning_a_pad_is_undoable() {
        let mut board = board_with_pads();
        let mut editor = editor();
        let net = editor
            .add_net(&mut board, "N1")
            .expect("could not create it");
        assert_eq!(board.netlist.len(), 1);

        editor.click(&mut board, p("5", "5"), Modifiers::default());
        assert!(editor.assign_last_pad(&mut board, Some(net)).is_some());
        assert_eq!(board.netlist.get(net).map(|net| net.pins.len()), Some(1));

        editor.undo(&mut board);
        assert_eq!(board.netlist.get(net).map(|net| net.pins.len()), Some(0));
        editor.undo(&mut board);
        assert_eq!(board.netlist.len(), 0, "the net is not removed");
    }

    /// **The same pin is in one net only.** If it were in two, the checks would contradict each other.
    #[test]
    fn a_pin_moves_rather_than_joining_two_nets() {
        let mut board = board_with_pads();
        let mut editor = editor();
        let a = editor.add_net(&mut board, "A").expect("A");
        let b = editor.add_net(&mut board, "B").expect("B");
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.assign_last_pad(&mut board, Some(a));
        editor.assign_last_pad(&mut board, Some(b));
        assert_eq!(board.netlist.get(a).map(|net| net.pins.len()), Some(0));
        assert_eq!(board.netlist.get(b).map(|net| net.pins.len()), Some(1));
        // Undoing puts it back in A
        editor.undo(&mut board);
        assert_eq!(board.netlist.get(a).map(|net| net.pins.len()), Some(1));
    }

    #[test]
    fn an_empty_name_makes_no_net() {
        let mut board = Board::new();
        let mut editor = editor();
        assert!(editor.add_net(&mut board, "  ").is_none());
        assert_eq!(board.netlist.len(), 0);
    }

    /// **It always goes up with every step.** Judging by the number of objects, nothing changes
    /// when a component is moved, and stale check results stay.
    #[test]
    fn every_edit_bumps_the_counter() {
        let mut board = board_with_pads();
        let mut editor = editor();
        let start = editor.edits();

        // Route
        editor.set_tool(Tool::Route);
        editor.click(&mut board, p("0", "0"), Modifiers::default());
        editor.click(&mut board, p("5", "0"), Modifiers::default());
        editor.finish(&mut board);
        let after_route = editor.edits();
        assert!(after_route > start, "routing does not bump it");

        // Move a component (the number of objects does not change)
        editor.set_tool(Tool::Select);
        editor.click(&mut board, p("5", "5"), Modifiers::default());
        editor.begin_drag(&board, p("5", "5"));
        editor.end_drag(&mut board, p("8", "8"));
        let after_move = editor.edits();
        assert!(after_move > after_route, "moving does not bump it");

        // An undo bumps it too (the board has changed)
        editor.undo(&mut board);
        assert!(editor.edits() > after_move, "undo does not bump it");
    }

    /// **It moves in one gesture.** The component at the place pressed is grabbed on the spot.
    ///
    /// Forcing "select first, then grab" means nothing happens on the first
    /// press, and people take that as "it cannot be moved".
    #[test]
    fn a_part_moves_in_one_gesture() {
        let mut board = board_with_pads();
        let id = *board.components.iter().next().unwrap().0;
        let before = board.components.get(id).unwrap().at;

        let mut editor = editor();
        // Grab straight away, without selecting
        editor.begin_drag(&board, p("5", "5"));
        assert!(editor.is_dragging(), "not grabbed");
        editor.end_drag(&mut board, p("9", "9"));
        assert_ne!(board.components.get(id).unwrap().at, before, "did not move");
    }

    /// **It can be grabbed on its body too.** A two-pin component has a gap in the middle.
    #[test]
    fn a_part_can_be_grabbed_by_its_body() {
        let mut board = board_with_pads();
        // Give it a courtyard (real footprints have one)
        let fp = *board.footprints.iter().next().unwrap().0;
        if let Some(footprint) = board.footprints.get_mut(fp) {
            footprint.courtyard = Some(copperweft_geom::Contour::from_aabb(
                copperweft_geom::Aabb::from_corners(p("-1.2", "-0.8"), p("3.2", "0.8")),
            ));
        }
        let id = *board.components.iter().next().unwrap().0;
        let before = board.components.get(id).unwrap().at;

        let mut editor = editor();
        // Press between the pads (the centre of the component)
        editor.begin_drag(&board, p("6", "5"));
        assert!(editor.is_dragging(), "the body was not grabbed");
        editor.end_drag(&mut board, p("6", "8"));
        assert_ne!(board.components.get(id).unwrap().at, before);
    }

    /// Nothing can be grabbed in empty space. **Grabbing nothing does not send a component flying.**
    #[test]
    fn empty_space_grabs_nothing() {
        let board = board_with_pads();
        let mut editor = editor();
        editor.begin_drag(&board, p("50", "50"));
        assert!(!editor.is_dragging());
    }

    /// **Even with a component selected, dragging from empty space moves nothing.**
    ///
    /// A selected component does not move wherever the drag starts from.
    #[test]
    fn dragging_from_empty_space_does_not_move_the_selected_part() {
        let mut board = board_with_pads();
        let id = *board.components.iter().next().unwrap().0;
        let before = board.components.get(id).unwrap().at;
        let mut editor = editor();
        editor.selection_mut().set(ObjectRef::Component(id));

        editor.begin_drag(&board, p("50", "50"));
        assert!(!editor.is_dragging(), "empty space was grabbed");
        editor.end_drag(&mut board, p("55", "55"));
        assert_eq!(
            board.components.get(id).unwrap().at,
            before,
            "the component moved"
        );
    }

    /// **The amount moved is a multiple of the grid.** A component that is on the grid stays on the grid after it is moved.
    #[test]
    fn a_dragged_part_stays_on_the_grid() {
        let mut board = board_with_pads();
        let id = *board.components.iter().next().unwrap().0;
        let before = board.components.get(id).unwrap().at;
        let mut editor = editor();
        editor.snap_settings().grid = mm("0.5").unwrap();
        editor.snap_settings().to_grid = true;

        editor.begin_drag(&board, p("5", "5"));
        // The destination shown before the release and the position after it are the same
        let shown = editor.drag_preview(p("6.13", "5.38")).expect("grabbing");
        editor.end_drag(&mut board, p("6.13", "5.38"));
        let after = board.components.get(id).unwrap().at;
        assert_eq!(
            after.x - before.x,
            mm("1").unwrap(),
            "1.13 should round to 1.0"
        );
        assert_eq!(
            after.y - before.y,
            mm("0.5").unwrap(),
            "0.38 should round to 0.5"
        );
        assert_eq!((shown.x, shown.y), (after.x - before.x, after.y - before.y));

        // With snapping to the grid turned off, it moves exactly as dragged
        editor.snap_settings().to_grid = false;
        let grab = Point::new(
            p("5", "5").x + mm("1").unwrap(),
            p("5", "5").y + mm("0.5").unwrap(),
        );
        editor.begin_drag(&board, grab);
        editor.end_drag(&mut board, Point::new(grab.x + mm("0.13").unwrap(), grab.y));
        assert_eq!(
            board.components.get(id).unwrap().at.x - after.x,
            mm("0.13").unwrap()
        );
    }

    /// **The component that was grabbed moves. Not the one selected earlier.**
    #[test]
    fn dragging_another_part_moves_that_part_not_the_selected_one() {
        let mut board = board_with_pads();
        let first = *board.components.iter().next().unwrap().0;
        let fp = board.components.get(first).unwrap().footprint;
        let second =
            board
                .components
                .insert(copperweft_model::Component::new("R9", fp, p("20", "20")));
        let first_at = board.components.get(first).unwrap().at;
        let mut editor = editor();
        editor.selection_mut().set(ObjectRef::Component(first));

        // Grab pad 1 (the origin) of the second component and drag
        editor.begin_drag(&board, p("20", "20"));
        assert!(editor.is_dragging(), "the second component was not grabbed");
        editor.end_drag(&mut board, p("20", "23"));

        assert_eq!(
            board.components.get(first).unwrap().at,
            first_at,
            "the component selected earlier moved"
        );
        assert_eq!(board.components.get(second).unwrap().at, p("20", "23"));
        assert!(editor.selection().contains(ObjectRef::Component(second)));
    }

    fn track(board: &mut Board, points: &[Point]) -> copperweft_model::TrackId {
        board
            .tracks
            .insert(Track::new(points.to_vec(), mm("0.2").unwrap(), L1))
    }

    /// **Grabbing one segment of a track and dragging moves that segment, and both neighbours follow.** Even when it was not
    /// selected, the grabbed track becomes selected, and one undo takes it back.
    #[test]
    fn a_segment_of_a_track_is_dragged_and_its_neighbours_follow() {
        let mut board = Board::new();
        let line = [p("20", "20"), p("20", "22"), p("24", "22"), p("24", "25")];
        let id = track(&mut board, &line);
        let mut editor = editor();
        // Press on the horizontal segment and drag down
        editor.begin_drag(&board, p("22", "22"));
        assert!(editor.is_dragging(), "the segment was not grabbed");
        assert!(editor.selection().contains(ObjectRef::Track(id)));
        assert_eq!(
            editor.drag_preview(p("22", "23")),
            None,
            "not a destination of components"
        );
        // The shape shown before the release and the shape after it are the same
        let shown = editor
            .drag_tracks(&board, p("22", "23"))
            .expect("can be moved");
        editor.end_drag(&mut board, p("22", "23"));
        let made = board.tracks.get(id).unwrap().points.clone();
        assert_eq!(
            made,
            vec![p("20", "20"), p("20", "23"), p("24", "23"), p("24", "25")]
        );
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].points, made);
        assert!(!editor.is_dragging());

        editor.undo(&mut board);
        assert_eq!(board.tracks.get(id).unwrap().points, line.to_vec());
    }

    /// Dragged to where it cannot move and released, nothing changes and a reason is left.
    #[test]
    fn a_segment_dragged_too_far_is_refused_with_a_reason() {
        let mut board = Board::new();
        let line = [p("20", "20"), p("20", "24"), p("24", "24")];
        let id = track(&mut board, &line);
        // Another track is connected partway along the vertical segment, at (20,22)
        track(&mut board, &[p("17", "22"), p("20", "22")]);
        let mut editor = editor();
        editor.begin_drag(&board, p("22", "24"));
        // Drag to a place past the connection at (20,22)
        assert!(editor.drag_tracks(&board, p("22", "21")).is_err());
        editor.end_drag(&mut board, p("22", "21"));
        assert_eq!(board.tracks.get(id).unwrap().points, line.to_vec());
        assert!(editor.take_refusal().is_some(), "no reason was left");
        assert!(
            !editor.can_undo(),
            "history was pushed although nothing was done"
        );
    }

    /// **Moving a component makes the tracks connected to its pads follow.** The component and the tracks are one undo.
    #[test]
    fn a_track_follows_the_part_it_is_connected_to() {
        let mut board = board_with_pads();
        let part = *board.components.iter().next().unwrap().0;
        // A track leaving pad 2 (7,5)
        let line = [p("7", "5"), p("7", "8"), p("12", "8")];
        let id = track(&mut board, &line);
        let mut editor = editor();
        editor.begin_drag(&board, p("5", "5"));
        let shown = editor.drag_tracks(&board, p("6", "5")).expect("follows");
        editor.end_drag(&mut board, p("6", "5"));
        assert_eq!(board.components.get(part).unwrap().at, p("6", "5"));
        let made = board.tracks.get(id).unwrap().points.clone();
        assert_eq!(made, vec![p("8", "5"), p("8", "8"), p("12", "8")]);
        assert_eq!(
            shown[0].points, made,
            "committed in the shape that was shown"
        );

        editor.undo(&mut board);
        assert_eq!(board.components.get(part).unwrap().at, p("5", "5"));
        assert_eq!(board.tracks.get(id).unwrap().points, line.to_vec());
    }

    /// Even when a component is rotated, the track follows to the pad's new position.
    #[test]
    fn a_track_follows_a_part_that_is_rotated() {
        let mut board = board_with_pads();
        let part = *board.components.iter().next().unwrap().0;
        let id = track(&mut board, &[p("7", "5"), p("9", "5"), p("12", "8")]);
        let mut editor = editor();
        editor.selection_mut().set(ObjectRef::Component(part));
        editor.rotate_components(&mut board);
        let made = board.tracks.get(id).unwrap().points.clone();
        assert_eq!(made.first(), Some(&p("5", "7")), "{made:?}");
        assert_eq!(made.last(), Some(&p("12", "8")), "{made:?}");
        editor.undo(&mut board);
        assert_eq!(
            board.tracks.get(id).unwrap().points,
            vec![p("7", "5"), p("9", "5"), p("12", "8")]
        );
    }
}
