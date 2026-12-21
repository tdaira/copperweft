//! Snaps the cursor to a meaningful point.
//!
//! # Why this is needed
//!
//! One screen pixel is 1 nm or 1 mm depending on the zoom. A person aims at
//! "the centre of the pad" and actually clicks a point a few µm off. Starting
//! a track from there makes a **track that is not connected to the pad**, and
//! the DRC reports it as unconnected.
//!
//! # Priority
//!
//! Pad centres, track ends and via centres (that is, **the points that should
//! connect**) take priority over the grid. The grid is "where to land when
//! nothing is nearby". The other way round, a fine grid would stop the cursor
//! from snapping to pads.

use copperweft_geom::Point;
use copperweft_model::{Board, CopperLayer};
use copperweft_units::Nm;

use crate::Camera;

/// What the cursor snapped to. The kind is returned so that it can be shown to the person (a snap marker is drawn).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapKind {
    PadCenter,
    TrackEnd,
    TrackVertex,
    ViaCenter,
    Grid,
    /// Snapped to nothing. The cursor position itself.
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snap {
    pub at: Point,
    pub kind: SnapKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapSettings {
    /// The snap distance (a length in the world). [`SNAP_PIXELS`] on the
    /// screen once [`SnapSettings::follow`] has been told the zoom; until
    /// then, that many pixels at the zoom a view starts with.
    pub radius: Nm,
    /// The grid step. With 0, nothing snaps to the grid.
    pub grid: Nm,
    pub to_pads: bool,
    pub to_tracks: bool,
    pub to_vias: bool,
    pub to_grid: bool,
}

/// How near the cursor has to come on the screen for a point to pull it in.
pub const SNAP_PIXELS: f64 = 10.0;

/// The snap distance never leaves this range, however far the view is zoomed.
/// Zoomed all the way in, ten pixels are a few nanometres and nothing would
/// ever be near; zoomed all the way out, they are centimetres, and the cursor
/// would jump to a pad on the other side of a part.
const NEAREST: Nm = Nm::new(1_000);
const FARTHEST: Nm = Nm::new(1_000_000);

impl SnapSettings {
    /// Brings the snap distance in line with the zoom: [`SNAP_PIXELS`] on the
    /// screen, as a length in the world. Called by the window every frame —
    /// **a person aims in pixels**, so the same slip of the hand must snap
    /// whether the whole board or one pad fills the view.
    pub fn follow(&mut self, camera: &Camera) {
        self.radius = camera.tolerance(SNAP_PIXELS).clamp(NEAREST, FARTHEST);
    }
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            radius: Nm::new(100_000),
            // 0.05 mm. About as fine as KiCad's default.
            grid: Nm::new(50_000),
            to_pads: true,
            to_tracks: true,
            to_vias: true,
            to_grid: true,
        }
    }
}

/// The nearest meaningful point.
pub fn snap(board: &Board, at: Point, layer: CopperLayer, settings: &SnapSettings) -> Snap {
    let mut best: Option<(Nm, SnapKind, Point)> = None;
    let mut consider = |point: Point, kind: SnapKind| {
        let distance = point.distance(at);
        if distance > settings.radius {
            return;
        }
        // At the same distance, keep the one seen first (the one with the higher priority)
        if best.as_ref().is_none_or(|(best, _, _)| distance < *best) {
            best = Some((distance, kind, point));
        }
    };

    if settings.to_pads {
        for (_, component) in board.components.iter() {
            let Some(footprint) = board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            for pad in &footprint.pads {
                consider(pad.copper_center(placement), SnapKind::PadCenter);
            }
        }
    }

    if settings.to_vias {
        for (_, via) in board.vias.iter() {
            if layer < via.from.min(via.to) || layer > via.from.max(via.to) {
                continue;
            }
            consider(via.at, SnapKind::ViaCenter);
        }
    }

    if settings.to_tracks {
        for (_, track) in board.tracks.iter() {
            if track.layer != layer {
                continue;
            }
            // An end is "a point to connect to", so it takes priority over a bend along the way
            if let Some(first) = track.points.first() {
                consider(*first, SnapKind::TrackEnd);
            }
            if let Some(last) = track.points.last() {
                consider(*last, SnapKind::TrackEnd);
            }
            for point in track.points.iter().skip(1).rev().skip(1) {
                consider(*point, SnapKind::TrackVertex);
            }
        }
    }

    if let Some((_, kind, point)) = best {
        return Snap { at: point, kind };
    }

    if settings.to_grid && settings.grid.as_nm() > 0 {
        let round = |value: Nm| -> Nm {
            let step = settings.grid.as_nm();
            let half = step / 2;
            let raw = value.as_nm();
            // Use div_euclid so that the rounding is the same on the negative side
            Nm::new((raw + half).div_euclid(step) * step)
        };
        return Snap {
            at: Point::new(round(at.x), round(at.y)),
            kind: SnapKind::Grid,
        };
    }

    Snap {
        at,
        kind: SnapKind::Free,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Component, Footprint, Pad, PadShape, Track, Via};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    const L1: CopperLayer = CopperLayer(0);
    const L4: CopperLayer = CopperLayer(3);

    fn board_with_a_pad_at(at: Point) -> Board {
        let mut board = Board::new();
        let mut footprint = Footprint::new("P");
        footprint.pads.push(Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.5").unwrap(),
                height: mm("0.5").unwrap(),
            },
            p("0", "0"),
        ));
        let fp = board.footprints.insert(footprint);
        board.components.insert(Component::new("R1", fp, at));
        board
    }

    /// ★ The snap distance is a distance on the screen: zoomed out, a point
    /// further away in the world still pulls the cursor in; zoomed in, a
    /// point that near on the board is many pixels off and does not.
    #[test]
    fn the_snap_distance_follows_the_zoom() {
        let board = board_with_a_pad_at(p("5", "5"));
        let cursor = p("5.3", "5");
        let mut settings = SnapSettings {
            to_grid: false,
            ..SnapSettings::default()
        };
        // The zoom a view starts with: the distance it always had
        settings.follow(&Camera::default());
        assert_eq!(settings.radius, SnapSettings::default().radius);
        assert_eq!(snap(&board, cursor, L1, &settings).kind, SnapKind::Free);
        // Zoomed out to 50 µm a pixel, 0.3 mm is six pixels: near
        settings.follow(&Camera::new(p("5", "5"), 50_000));
        assert_eq!(settings.radius, mm("0.5").unwrap());
        assert_eq!(snap(&board, cursor, L1, &settings).at, p("5", "5"));
        // Zoomed in to 1 µm a pixel, 0.05 mm is fifty pixels: not near
        settings.follow(&Camera::new(p("5", "5"), 1_000));
        assert_eq!(
            snap(&board, p("5.05", "5"), L1, &settings).kind,
            SnapKind::Free
        );
        // At the ends of the zoom it stays a distance a hand can use
        settings.follow(&Camera::new(p("5", "5"), 1));
        assert_eq!(settings.radius, NEAREST);
        settings.follow(&Camera::new(p("5", "5"), 1_000_000));
        assert_eq!(settings.radius, FARTHEST);
    }

    #[test]
    fn a_pad_centre_pulls_the_cursor_in() {
        let board = board_with_a_pad_at(p("5", "5"));
        let found = snap(&board, p("5.02", "4.98"), L1, &SnapSettings::default());
        assert_eq!(found.at, p("5", "5"));
        assert_eq!(found.kind, SnapKind::PadCenter);
    }

    #[test]
    fn far_from_everything_it_falls_back_to_the_grid() {
        let board = board_with_a_pad_at(p("5", "5"));
        let found = snap(&board, p("20.02", "19.99"), L1, &SnapSettings::default());
        assert_eq!(found.kind, SnapKind::Grid);
        assert_eq!(found.at, p("20", "20"));
    }

    /// **A point that should connect is stronger than the grid.** The other way round, the track would not connect to the pad.
    #[test]
    fn a_pad_wins_over_the_grid() {
        // A pad whose centre is not on the grid
        let board = board_with_a_pad_at(p("5.013", "5.007"));
        let found = snap(&board, p("5.02", "5.0"), L1, &SnapSettings::default());
        assert_eq!(found.kind, SnapKind::PadCenter);
        assert_eq!(found.at, p("5.013", "5.007"));
    }

    #[test]
    fn a_track_end_is_a_snap_target() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("0", "0"),
            p("3.017", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let found = snap(&board, p("3.02", "0.01"), L1, &SnapSettings::default());
        assert_eq!(found.kind, SnapKind::TrackEnd);
        assert_eq!(found.at, p("3.017", "0"));
    }

    #[test]
    fn a_track_on_another_layer_is_ignored() {
        let mut board = Board::new();
        board.tracks.insert(Track::segment(
            p("0", "0"),
            p("3.017", "0"),
            mm("0.2").unwrap(),
            L1,
        ));
        let found = snap(&board, p("3.02", "0.01"), L4, &SnapSettings::default());
        assert_ne!(found.kind, SnapKind::TrackEnd);
    }

    #[test]
    fn a_via_snaps_from_any_layer_it_spans() {
        let mut board = Board::new();
        board.vias.insert(Via::new(
            p("2.013", "2"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            L1,
            L4,
        ));
        for layer in [L1, CopperLayer(2), L4] {
            let found = snap(&board, p("2.02", "2.01"), layer, &SnapSettings::default());
            assert_eq!(found.kind, SnapKind::ViaCenter, "layer {layer:?}");
        }
    }

    #[test]
    fn snapping_can_be_turned_off_entirely() {
        let board = board_with_a_pad_at(p("5", "5"));
        let settings = SnapSettings {
            to_pads: false,
            to_tracks: false,
            to_vias: false,
            to_grid: false,
            ..SnapSettings::default()
        };
        let found = snap(&board, p("5.02", "4.98"), L1, &settings);
        assert_eq!(found.kind, SnapKind::Free);
        assert_eq!(found.at, p("5.02", "4.98"));
    }

    #[test]
    fn the_grid_rounds_the_same_way_on_both_sides_of_zero() {
        let board = Board::new();
        let settings = SnapSettings::default();
        assert_eq!(snap(&board, p("0.024", "0"), L1, &settings).at.x, Nm::ZERO);
        assert_eq!(snap(&board, p("-0.024", "0"), L1, &settings).at.x, Nm::ZERO);
        assert_eq!(
            snap(&board, p("0.026", "0"), L1, &settings).at.x,
            mm("0.05").unwrap()
        );
        assert_eq!(
            snap(&board, p("-0.026", "0"), L1, &settings).at.x,
            mm("-0.05").unwrap()
        );
    }
}
