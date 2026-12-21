//! The board itself. A collection of physical objects.
//!
//! # Re-running generation
//!
//! DESIGN.md, "Provenance and connectivity ownership": "a person's edit always outranks
//! generated work". When autorouting is redone, the protected objects (tracks a person
//! drew, locked objects) are kept and handed over as both obstacles and connection points.
//! [`Board::protected_tracks`] and [`Board::regenerable_tracks`] draw that line.

use copperweft_geom::{Aabb, Contour, Point};
use serde::{Deserialize, Serialize};

use crate::footprint::{Component, ComponentId, Footprint, FootprintId};
use crate::id::Store;
use crate::routing::{Track, TrackId, Via, ViaId};
use crate::zone::{Keepout, Zone, ZoneId};

/// Where the coordinate origin is taken. Used in Gerber / drill / PnP output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OriginMode {
    /// The centre of the board outline.
    #[default]
    BoardCenter,
    /// Uses the origin of the model coordinates as it is.
    Absolute,
    /// A specified auxiliary origin.
    Auxiliary,
}

/// A board.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Board {
    /// The board outline. If there are several, the first is the outer boundary and the rest are internal cutouts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<Contour>,
    #[serde(default)]
    pub footprints: Store<Footprint>,
    #[serde(default)]
    pub components: Store<Component>,
    #[serde(default)]
    pub tracks: Store<Track>,
    #[serde(default)]
    pub vias: Store<Via>,
    #[serde(default)]
    pub zones: Store<Zone>,
    #[serde(default)]
    pub keepouts: Store<Keepout>,
    /// What should be connected to what.
    ///
    /// **The board owns it.** If it lived outside, net edits alone would fall outside
    /// undo (a `ChangeSet` can only touch a [`Board`]).
    #[serde(default)]
    pub netlist: crate::Netlist,
    /// The copper layers and what lies between them.
    ///
    /// **The board owns it**, for the same reason it owns the netlist: every
    /// layer number on the board means something only against this, and a
    /// change to it has to be one undoable step with the copper it renumbers.
    #[serde(default)]
    pub stackup: crate::Stackup,
    #[serde(default)]
    pub origin_mode: OriginMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auxiliary_origin: Option<Point>,
}

impl Board {
    /// Physical area for route clipping, with internal board cutouts.
    pub fn substrate(&self) -> Option<copperweft_geom::Polygon> {
        let (outer, holes) = self.outline.split_first()?;
        Some(copperweft_geom::Polygon::with_holes(
            outer.clone(),
            holes.iter().cloned(),
        ))
    }

    /// Conservative placement exclusion, consistent with the rectangular placer.
    pub fn overlaps_cutout(&self, extent: Aabb) -> bool {
        self.outline
            .iter()
            .skip(1)
            .any(|c| c.aabb().intersects(extent))
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// The outer boundary of the board outline.
    pub fn boundary(&self) -> Option<&Contour> {
        self.outline.first()
    }

    /// The bounding rectangle of the board outline.
    pub fn extents(&self) -> Aabb {
        self.boundary().map_or(Aabb::EMPTY, Contour::aabb)
    }

    /// The origin of the output coordinates.
    pub fn origin(&self) -> Point {
        match self.origin_mode {
            OriginMode::BoardCenter => {
                let bb = self.extents();
                if bb.is_empty() {
                    Point::ORIGIN
                } else {
                    bb.center()
                }
            }
            OriginMode::Absolute => Point::ORIGIN,
            OriginMode::Auxiliary => self.auxiliary_origin.unwrap_or(Point::ORIGIN),
        }
    }

    pub fn footprint_of(&self, component: &Component) -> Option<&Footprint> {
        self.footprints.get(component.footprint)
    }

    pub fn component_by_reference(&self, reference: &str) -> Option<(ComponentId, &Component)> {
        self.components
            .iter()
            .find(|(_, c)| c.reference == reference)
            .map(|(&id, c)| (id, c))
    }

    pub fn add_footprint(&mut self, footprint: Footprint) -> FootprintId {
        self.footprints.insert(footprint)
    }

    pub fn add_component(&mut self, component: Component) -> ComponentId {
        self.components.insert(component)
    }

    pub fn add_track(&mut self, track: Track) -> TrackId {
        self.tracks.insert(track)
    }

    pub fn add_via(&mut self, via: Via) -> ViaId {
        self.vias.insert(via)
    }

    pub fn add_zone(&mut self, zone: Zone) -> ZoneId {
        self.zones.insert(zone)
    }

    /// The tracks autorouting should treat as both obstacles and connection points (that is, the protected ones).
    pub fn protected_tracks(&self) -> impl Iterator<Item = (TrackId, &Track)> {
        self.tracks
            .iter()
            .filter(|(_, t)| t.provenance.is_protected())
            .map(|(&id, t)| (id, t))
    }

    /// The tracks that may be rerouted.
    pub fn regenerable_tracks(&self) -> impl Iterator<Item = (TrackId, &Track)> {
        self.tracks
            .iter()
            .filter(|(_, t)| t.provenance.is_regenerable())
            .map(|(&id, t)| (id, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::{Pad, PadShape};
    use crate::provenance::Author;
    use crate::provenance::Provenance;
    use crate::stackup::CopperLayer;
    use crate::zone::Keepout;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn rect(x0: &str, y0: &str, x1: &str, y1: &str) -> Contour {
        Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1)))
    }

    fn track(y: &str, provenance: Provenance) -> Track {
        Track::segment(p("0", y), p("5", y), mm("0.15").unwrap(), CopperLayer::TOP)
            .with_provenance(provenance)
    }

    /// A board with 1 track by a person + 2 generated + 1 generated and locked.
    fn mixed_board() -> Board {
        let mut board = Board::new();
        board.add_track(track("0", Provenance::human()));
        board.add_track(track("1", Provenance::generated(Author::AutoRoute)));
        board.add_track(track("2", Provenance::generated(Author::AutoRoute)));
        board.add_track(track(
            "3",
            Provenance::generated(Author::AutoRoute).locked(),
        ));
        board
    }

    #[test]
    fn board_extents_come_from_the_outline() {
        let mut board = Board::new();
        board.outline.push(rect("-15", "-10", "15", "10"));
        assert_eq!(board.extents().width(), mm("30").unwrap());
        assert_eq!(board.origin(), Point::ORIGIN, "centre origin");
    }

    #[test]
    fn empty_board_has_a_safe_origin() {
        let board = Board::new();
        assert!(board.extents().is_empty());
        assert_eq!(board.origin(), Point::ORIGIN);
    }

    #[test]
    fn auxiliary_origin_is_honoured() {
        let mut board = Board::new();
        board.origin_mode = OriginMode::Auxiliary;
        board.auxiliary_origin = Some(p("1", "2"));
        assert_eq!(board.origin(), p("1", "2"));

        board.origin_mode = OriginMode::Absolute;
        assert_eq!(board.origin(), Point::ORIGIN);
    }

    #[test]
    fn protected_and_regenerable_partition_the_tracks() {
        let board = mixed_board();
        assert_eq!(board.protected_tracks().count(), 2);
        assert_eq!(board.regenerable_tracks().count(), 2);
        assert_eq!(
            board.protected_tracks().count() + board.regenerable_tracks().count(),
            board.tracks.len(),
            "protected and regenerable partition the whole"
        );
    }

    #[test]
    fn components_are_found_by_reference() {
        let mut board = Board::new();
        let fp = board.add_footprint(Footprint::new("C_0402").with_pads([Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.5").unwrap(),
                height: mm("0.6").unwrap(),
            },
            p("-0.5", "0"),
        )]));
        board.add_component(Component::new("C3", fp, p("2.5", "-4")));

        let (_, found) = board.component_by_reference("C3").expect("C3");
        assert_eq!(found.at, p("2.5", "-4"));
        assert!(board.component_by_reference("C99").is_none());
        assert!(board.footprint_of(found).is_some());
    }

    #[test]
    fn board_round_trips_through_json() {
        let mut board = mixed_board();
        board.outline.push(rect("-15", "-10", "15", "10"));
        board.keepouts.insert(Keepout::antenna(
            "ANTENNA_KEEPOUT",
            rect("-15", "-10", "-9", "10"),
        ));

        let json = serde_json::to_string_pretty(&board).expect("serialize");
        let back: Board = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, board);
        // The behaviour on re-running is kept too
        assert_eq!(back.regenerable_tracks().count(), 2);
    }
}
