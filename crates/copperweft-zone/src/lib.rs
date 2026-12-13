//! Filling copper zones (DESIGN.md, "Zones").
//!
//! # Steps
//!
//! ```text
//! 1. zone outline ∩ board outline (shrunk by the edge clearance)
//! 2. subtract the keepouts
//! 3. subtract other nets' copper + clearance
//! 4. remove the parts narrower than the minimum width (shrink, then grow by the same amount)
//! 5. open thermal reliefs at pads of the same net, leaving the spokes
//! 6. remove islands connected to nothing
//! ```
//!
//! Putting 4 before 5 is deliberate, because **a thermal spoke is thin copper made on purpose**.
//! In the reverse order, spokes would vanish whenever the spoke width is below the minimum width.
//! Spoke thickness is controlled separately by [`ThermalSettings::spoke_width`].
//!
//! # Shapes the person drew are not refilled
//!
//! As DESIGN.md, "Zones" says, a GND shape that decides antenna performance
//! must not be reshaped on our own. The caller must exclude zones for which
//! [`copperweft_model::Zone::is_refillable`] is false.

use copperweft_geom::{
    Aabb, Containment, Contour, JoinStyle, Point, Polygon, Segment, cross_at, difference,
    intersection, offset, union_all,
};
use copperweft_units::{Angle, Nm, Unit};

pub use copperweft_model::{PadConnection, ThermalSettings};

/// Copper the zone has to avoid (belonging to other nets).
#[derive(Debug, Clone, PartialEq)]
pub struct Obstacle {
    pub shape: Polygon,
    /// The distance to keep from this copper.
    pub clearance: Nm,
}

impl Obstacle {
    pub fn new(shape: Polygon, clearance: Nm) -> Self {
        Self { shape, clearance }
    }
}

/// Copper of the same net that the zone should connect to.
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    pub shape: Polygon,
    pub kind: PadConnection,
    /// The distance kept when the kind is [`PadConnection::None`].
    pub clearance: Nm,
    /// The centre the thermal spokes radiate from. If omitted, the centre of the bounding box is used.
    pub center: Option<Point>,
}

impl Connection {
    pub fn new(shape: Polygon, kind: PadConnection) -> Self {
        Self {
            shape,
            kind,
            clearance: Nm::ZERO,
            center: None,
        }
    }

    pub fn with_clearance(mut self, clearance: Nm) -> Self {
        self.clearance = clearance;
        self
    }

    fn centre(&self) -> Point {
        self.center.unwrap_or_else(|| self.shape.aabb().center())
    }
}

/// The input to a fill.
#[derive(Debug, Clone, PartialEq)]
pub struct FillRequest {
    /// The outline of the area the zone fills.
    pub outline: Contour,
    /// The board outline. If given, the fill is limited to `edge_clearance` inside it.
    pub boundary: Option<Contour>,
    pub edge_clearance: Nm,
    /// Areas where the zone is forbidden.
    pub keepouts: Vec<Contour>,
    pub obstacles: Vec<Obstacle>,
    pub connections: Vec<Connection>,
    /// Parts narrower than this are removed.
    pub min_width: Nm,
    pub thermal: ThermalSettings,
    /// Whether to remove islands connected to nothing.
    pub remove_islands: bool,
}

impl FillRequest {
    pub fn new(outline: Contour) -> Self {
        Self {
            outline,
            boundary: None,
            edge_clearance: Nm::ZERO,
            keepouts: Vec::new(),
            obstacles: Vec::new(),
            connections: Vec::new(),
            min_width: Nm::ZERO,
            thermal: ThermalSettings::default(),
            remove_islands: true,
        }
    }

    pub fn within(mut self, boundary: Contour, edge_clearance: Nm) -> Self {
        self.boundary = Some(boundary);
        self.edge_clearance = edge_clearance;
        self
    }

    pub fn with_min_width(mut self, min_width: Nm) -> Self {
        self.min_width = min_width;
        self
    }

    pub fn avoiding(mut self, obstacles: impl IntoIterator<Item = Obstacle>) -> Self {
        self.obstacles.extend(obstacles);
        self
    }

    pub fn connecting(mut self, connections: impl IntoIterator<Item = Connection>) -> Self {
        self.connections.extend(connections);
        self
    }

    pub fn excluding(mut self, keepouts: impl IntoIterator<Item = Contour>) -> Self {
        self.keepouts.extend(keepouts);
        self
    }
}

/// The result of a fill.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FillResult {
    /// The filled copper.
    pub polygons: Vec<Polygon>,
    /// How many islands were removed.
    pub removed_islands: usize,
    /// The indices of the [`FillRequest::connections`] that were connected.
    pub connected: Vec<usize>,
    /// The indices that could not be connected. Used by the DRC to report unconnected pads.
    pub unconnected: Vec<usize>,
}

impl FillResult {
    pub fn is_empty(&self) -> bool {
        self.polygons.is_empty()
    }

    /// Twice the area of the filled copper. **Exact.**
    pub fn area_2x(&self) -> i128 {
        self.polygons.iter().map(Polygon::area_2x).sum()
    }

    pub fn aabb(&self) -> Aabb {
        self.polygons
            .iter()
            .fold(Aabb::EMPTY, |bb, p| bb.union(p.aabb()))
    }

    /// Whether the point is on copper.
    pub fn contains(&self, point: Point) -> bool {
        self.polygons
            .iter()
            .any(|p| p.contains_point(point) == Containment::Inside)
    }
}

/// Fills a zone.
pub fn fill(request: &FillRequest) -> FillResult {
    // 1. The intersection of the outline and the board
    let mut area = vec![Polygon::new(request.outline.clone())];
    if let Some(boundary) = &request.boundary {
        let limit = if request.edge_clearance.is_zero() {
            vec![Polygon::new(boundary.clone())]
        } else {
            offset(
                &[Polygon::new(boundary.clone())],
                -request.edge_clearance,
                JoinStyle::POUR,
            )
        };
        if limit.is_empty() {
            return FillResult::default();
        }
        area = intersection(&area, &limit);
    }

    // 2. Subtract the keepouts
    if !request.keepouts.is_empty() {
        let keepouts: Vec<Polygon> = request.keepouts.iter().cloned().map(Polygon::new).collect();
        area = difference(&area, &keepouts);
    }

    // 3. Subtract other nets' copper + clearance, and the pads that are not connected
    let mut forbidden: Vec<Polygon> = Vec::new();
    for obstacle in &request.obstacles {
        forbidden.extend(inflate(&obstacle.shape, obstacle.clearance));
    }
    for connection in &request.connections {
        if connection.kind == PadConnection::None {
            forbidden.extend(inflate(&connection.shape, connection.clearance));
        }
    }
    if !forbidden.is_empty() {
        area = difference(&area, &union_all(&forbidden));
    }

    // 4. Remove the parts narrower than the minimum width
    if request.min_width.as_nm() > 0 && !area.is_empty() {
        let half = request.min_width / 2;
        let shrunk = offset(&area, -half, JoinStyle::CLEARANCE);
        area = if shrunk.is_empty() {
            Vec::new()
        } else {
            offset(&shrunk, half, JoinStyle::CLEARANCE)
        };
    }

    // 5. Thermal reliefs
    if !area.is_empty() {
        let mut voids: Vec<Polygon> = Vec::new();
        for connection in &request.connections {
            if connection.kind != PadConnection::Thermal {
                continue;
            }
            voids.extend(thermal_void(connection, &request.thermal));
        }
        if !voids.is_empty() {
            area = difference(&area, &voids);
        }
    }

    // 6. Island removal
    let mut result = FillResult {
        polygons: area,
        ..FillResult::default()
    };
    classify_connections(&mut result, request);
    if request.remove_islands {
        remove_islands(&mut result, request);
        // Removing islands cannot change what is connected, but redo the tally anyway
        classify_connections(&mut result, request);
    }
    result
}

/// Grows a shape by the clearance.
fn inflate(shape: &Polygon, clearance: Nm) -> Vec<Polygon> {
    if clearance.is_zero() {
        vec![shape.clone()]
    } else {
        offset(
            core::slice::from_ref(shape),
            clearance,
            JoinStyle::CLEARANCE,
        )
    }
}

/// The cut-out shape of a thermal relief (the gap around the pad, minus the spokes).
fn thermal_void(connection: &Connection, settings: &ThermalSettings) -> Vec<Polygon> {
    let void = inflate(&connection.shape, settings.gap);
    if void.is_empty() || settings.spoke_count == 0 || settings.spoke_width.as_nm() <= 0 {
        return void;
    }
    let spokes = spokes(connection, settings);
    if spokes.is_empty() {
        return void;
    }
    difference(&void, &spokes)
}

/// The rectangles of the spokes radiating from the pad centre.
fn spokes(connection: &Connection, settings: &ThermalSettings) -> Vec<Polygon> {
    let centre = connection.centre();
    let bounds = connection.shape.aabb();
    // A length that is sure to cross the gap
    let reach = bounds.width().max(bounds.height()) / 2 + settings.gap * 2 + settings.spoke_width;
    let half_width = settings.spoke_width / 2;

    (0..settings.spoke_count)
        .map(|index| {
            let angle = spoke_angle(index, settings.spoke_count);
            let (sin, cos) = angle.to_radians().sin_cos();
            let dir = (cos, sin);
            let perp = (-sin, cos);

            let point = |along: f64, across: f64| {
                Point::from_nm(
                    centre.x.as_nm() + round(dir.0 * along + perp.0 * across),
                    centre.y.as_nm() + round(dir.1 * along + perp.1 * across),
                )
            };
            let reach = reach.to_f64(Unit::Nm);
            let across = half_width.to_f64(Unit::Nm);
            Polygon::new(Contour::from_points([
                point(0.0, across),
                point(reach, across),
                point(reach, -across),
                point(0.0, -across),
            ]))
        })
        .collect()
}

/// The direction of a spoke. With 4, evenly spaced starting at 45° (the same default as KiCad).
fn spoke_angle(index: u8, count: u8) -> Angle {
    let step = 360_000 / i32::from(count.max(1));
    Angle::from_mdeg(45_000 + step * i32::from(index))
}

fn round(value: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    {
        value.round() as i64
    }
}

/// Decides whether each connection overlaps the filled copper.
fn classify_connections(result: &mut FillResult, request: &FillRequest) {
    result.connected.clear();
    result.unconnected.clear();
    for (index, connection) in request.connections.iter().enumerate() {
        if connection.kind == PadConnection::None {
            continue;
        }
        if touches(&result.polygons, &connection.shape) {
            result.connected.push(index);
        } else {
            result.unconnected.push(index);
        }
    }
}

/// Drops the polygons that touch no connection.
fn remove_islands(result: &mut FillResult, request: &FillRequest) {
    // **Only the connections actually touched** are used as evidence of the main body.
    // Counting connections that are out of reach too (a pad outside the zone, say)
    // would make every island "not connected", and a zone the person drew would
    // vanish entirely.
    let anchors: Vec<&Polygon> = request
        .connections
        .iter()
        .filter(|c| c.kind != PadConnection::None)
        .map(|c| &c.shape)
        .filter(|shape| touches(&result.polygons, shape))
        .collect();

    // With not a single connection touched there is no way to decide what the main
    // body is, so keep everything (`unconnected` reports that nothing connected)
    if anchors.is_empty() {
        return;
    }

    let before = result.polygons.len();
    result
        .polygons
        .retain(|poly| anchors.iter().any(|anchor| overlaps(poly, anchor)));
    result.removed_islands += before - result.polygons.len();
}

fn touches(polygons: &[Polygon], shape: &Polygon) -> bool {
    polygons.iter().any(|poly| overlaps(poly, shape))
}

/// Whether two polygons overlap with non-zero area.
fn overlaps(a: &Polygon, b: &Polygon) -> bool {
    if !a.aabb().intersects(b.aabb()) {
        return false;
    }
    if let Some(answer) = overlap_by_edges(a, b) {
        return answer;
    }
    !intersection(core::slice::from_ref(a), core::slice::from_ref(b)).is_empty()
}

/// From how many edges a polygon is "large" for [`overlap_by_edges`].
const LARGE_SHAPE: usize = 256;

/// [`overlaps`] for a large polygon against a small one, decided from their points and
/// edges where that is certain; `None` where it is not (they only touch, or neither is
/// large), and the area has to be worked out.
///
/// # Why
///
/// **The fill of a zone on a crowded board is one polygon with tens of thousands of
/// edges, and every pad and via of its net is asked whether it lies on it.** Working out
/// the intersection for each walked the whole fill each time: a refill of a board of 130
/// nets took most of a minute, and tidying refills many times over.
///
/// # What is certain
///
/// - A corner of one strictly inside the other: a little of the first's area around that
///   corner is inside the second.
/// - Two edges that cross (each end of one strictly on either side of the other): at the
///   crossing both interiors meet.
/// - No edge of the large one reaches the small one's bounds and no corner of the small
///   one is inside the large one: the small one lies wholly in a hole or outside.
fn overlap_by_edges(a: &Polygon, b: &Polygon) -> Option<bool> {
    let edge_count = |polygon: &Polygon| -> usize {
        polygon.outer().points().len()
            + polygon
                .holes()
                .iter()
                .map(|hole| hole.points().len())
                .sum::<usize>()
    };
    let (large, small) = if edge_count(a) >= edge_count(b) {
        (a, b)
    } else {
        (b, a)
    };
    if edge_count(large) < LARGE_SHAPE {
        return None;
    }
    let corners = |polygon: &Polygon| -> Vec<Point> {
        polygon
            .outer()
            .points()
            .iter()
            .chain(polygon.holes().iter().flat_map(|hole| hole.points().iter()))
            .copied()
            .collect()
    };
    let edges = |polygon: &Polygon| -> Vec<Segment> {
        polygon
            .outer()
            .edges()
            .chain(polygon.holes().iter().flat_map(Contour::edges))
            .collect()
    };
    let small_corners = corners(small);
    if small_corners
        .iter()
        .any(|corner| large.contains_point(*corner) == Containment::Inside)
    {
        return Some(true);
    }
    let reach = small.aabb();
    let near: Vec<Segment> = edges(large)
        .into_iter()
        .filter(|edge| reach.intersects(edge.aabb()))
        .collect();
    if near.is_empty() {
        // The large one's boundary keeps away from the small one, and no corner of the
        // small one is inside it
        return Some(false);
    }
    let crosses = |first: Segment, second: Segment| -> bool {
        let side = |edge: Segment, at: Point| cross_at(edge.start, edge.end, at).signum();
        side(first, second.start) * side(first, second.end) < 0
            && side(second, first.start) * side(second, first.end) < 0
    };
    let small_edges = edges(small);
    if near.iter().any(|edge| {
        let bounds = edge.aabb();
        small_edges
            .iter()
            .any(|other| bounds.intersects(other.aabb()) && crosses(*edge, *other))
    }) {
        return Some(true);
    }
    if near
        .iter()
        .any(|edge| small.contains_point(edge.start) == Containment::Inside)
    {
        return Some(true);
    }
    // They touch at most: along an edge, or corner to edge. Whether any area is shared
    // is for the exact intersection to say
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn rect(x0: &str, y0: &str, x1: &str, y1: &str) -> Contour {
        Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1)))
    }

    fn poly(x0: &str, y0: &str, x1: &str, y1: &str) -> Polygon {
        Polygon::new(rect(x0, y0, x1, y1))
    }

    /// The copper of a track (centre line + track width) as obstacles.
    fn track_obstacles(points: &[Point], width: Nm, clearance: Nm) -> Vec<Obstacle> {
        copperweft_geom::stroke_open(points, width, copperweft_geom::CapStyle::Round)
            .into_iter()
            .map(|shape| Obstacle::new(shape, clearance))
            .collect()
    }

    /// A 20 mm square with a 6 mm square hole in the middle, its outline cut into 400
    /// short edges: large enough for [`overlap_by_edges`] to take it on.
    fn large_ring() -> Polygon {
        let at = |x: i64, y: i64| Point::new(Nm::new(x * 100_000), Nm::new(y * 100_000));
        let mut outer = Vec::new();
        for step in 0..100 {
            outer.push(at(step * 2, 0));
        }
        for step in 0..100 {
            outer.push(at(200, step * 2));
        }
        for step in 0..100 {
            outer.push(at(200 - step * 2, 200));
        }
        for step in 0..100 {
            outer.push(at(0, 200 - step * 2));
        }
        Polygon::with_holes(
            Contour::new(outer),
            vec![Contour::from_aabb(Aabb::from_corners(
                at(70, 70),
                at(130, 130),
            ))],
        )
    }

    /// ★ **Deciding from points and edges gives the answer the intersection gives.**
    /// A small square is moved over a large ring in 0.5 mm steps — inside the copper,
    /// in the hole, outside, across the outer edge, across the hole's edge, and lying
    /// exactly against an edge — and both ways of asking must agree every time.
    #[test]
    fn overlap_by_edges_agrees_with_the_intersection() {
        let ring = large_ring();
        let (mut decided, mut left) = (0usize, 0usize);
        for row in -4..=44 {
            for column in -4..=44 {
                let (x, y) = (column * 50_000, row * 50_000);
                let small = Polygon::new(Contour::from_aabb(Aabb::from_corners(
                    Point::new(Nm::new(x * 10), Nm::new(y * 10)),
                    Point::new(Nm::new(x * 10 + 1_000_000), Nm::new(y * 10 + 1_000_000)),
                )));
                let exact =
                    !intersection(core::slice::from_ref(&ring), core::slice::from_ref(&small))
                        .is_empty();
                for (first, second) in [(&ring, &small), (&small, &ring)] {
                    match overlap_by_edges(first, second) {
                        Some(answer) => {
                            assert_eq!(answer, exact, "the square at ({x}, {y}) x 10 nm");
                            decided += 1;
                        }
                        None => left += 1,
                    }
                    assert_eq!(overlaps(first, second), exact);
                }
            }
        }
        // Most positions are settled without the intersection; the ones left are the
        // squares that lie against an edge
        assert!(decided > 4_000, "{decided} decided, {left} left");
        assert!(left > 0, "no position was left to the intersection");
    }

    /// Two small polygons are not this function's business.
    #[test]
    fn overlap_by_edges_leaves_small_shapes_alone() {
        assert_eq!(
            overlap_by_edges(&poly("0", "0", "2", "2"), &poly("1", "1", "3", "3")),
            None
        );
    }

    fn area_mm2(result: &FillResult) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        {
            result.area_2x() as f64 / 2.0 / 1e12
        }
    }

    #[test]
    fn an_unobstructed_pour_fills_its_whole_outline() {
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
        };
        let result = fill(&request);
        assert_eq!(result.polygons.len(), 1);
        assert!((area_mm2(&result) - 100.0).abs() < 1e-6);
    }

    #[test]
    fn the_pour_is_clipped_to_the_board_with_edge_clearance() {
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("-5", "-5", "15", "15"))
                .within(rect("0", "0", "10", "10"), mm("0.3").unwrap())
        };
        let result = fill(&request);
        let bb = result.aabb();
        assert_eq!(bb.min(), p("0.3", "0.3"));
        assert_eq!(bb.max(), p("9.7", "9.7"));
    }

    #[test]
    fn a_keepout_is_carved_out() {
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10")).excluding([rect("4", "4", "6", "6")])
        };
        let result = fill(&request);
        assert!((area_mm2(&result) - 96.0).abs() < 1e-6);
        assert!(!result.contains(p("5", "5")));
        assert!(result.contains(p("1", "1")));
    }

    /// An antenna keepout along the left edge of the board.
    #[test]
    fn the_antenna_keepout_stops_the_pour_at_its_boundary() {
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("-15", "-10", "15", "10"))
                .excluding([rect("-16", "-11", "-9", "11")])
        };
        let result = fill(&request);
        assert_eq!(
            result.aabb().min().x,
            mm("-9").unwrap(),
            "the zone's left edge does not coincide with the keepout boundary"
        );
        assert!(!result.contains(p("-11", "0")));
        assert!(result.contains(p("-8.5", "0")));
    }

    #[test]
    fn other_net_copper_is_avoided_with_its_clearance() {
        // Avoid a 0.15mm wide track with 0.13mm clearance
        let obstacles = track_obstacles(
            &[p("2", "5"), p("8", "5")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10")).avoiding(obstacles)
        };
        let result = fill(&request);

        assert!(
            !result.contains(p("5", "5")),
            "no copper is placed on top of the track"
        );
        // The cut-out half-width is half the track width (0.075) + clearance (0.13) = 0.205mm
        assert!(!result.contains(p("5", "5.2")));
        assert!(result.contains(p("5", "5.25")));
    }

    #[test]
    fn a_track_crossing_the_pour_splits_it_in_two() {
        let obstacles = track_obstacles(
            &[p("5", "-1"), p("5", "11")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10")).avoiding(obstacles)
        };
        assert_eq!(fill(&request).polygons.len(), 2, "the zone is split in two");
    }

    #[test]
    fn a_solid_connection_leaves_the_pad_covered() {
        let pad = poly("4.7", "4.7", "5.3", "5.3");
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
                .connecting([Connection::new(pad, PadConnection::Solid)])
        };
        let result = fill(&request);
        assert!(
            result.contains(p("5", "5")),
            "a solid connection covers the pad"
        );
        assert!(
            (area_mm2(&result) - 100.0).abs() < 1e-6,
            "nothing is cut out"
        );
    }

    #[test]
    fn a_none_connection_is_isolated_from_the_pour() {
        let pad = poly("4.7", "4.7", "5.3", "5.3");
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10")).connecting([Connection::new(
                pad,
                PadConnection::None,
            )
            .with_clearance(mm("0.2").unwrap())])
        };
        let result = fill(&request);
        assert!(!result.contains(p("5", "5")));
        assert!(
            !result.contains(p("5.4", "5")),
            "kept away by the clearance"
        );
        assert!(result.contains(p("5.6", "5")));
        assert_eq!(result.polygons[0].holes().len(), 1, "cut out as a hole");
    }

    #[test]
    fn a_thermal_connection_leaves_a_gap_with_spokes() {
        let pad = poly("4.7", "4.7", "5.3", "5.3");
        let request = FillRequest {
            thermal: ThermalSettings {
                gap: mm("0.3").unwrap(),
                spoke_width: mm("0.3").unwrap(),
                spoke_count: 4,
            },
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
                .connecting([Connection::new(pad, PadConnection::Thermal)])
        };
        let result = fill(&request);

        // Directly above and beside the pad (directions with no spoke) there is no copper
        assert!(
            !result.contains(p("5", "5.4")),
            "directions with no spoke are cut out"
        );
        // There are spokes in the 45° directions
        assert!(
            result.contains(p("5.3", "5.3")),
            "a spoke remains in the 45° direction"
        );
        // The zone stays in one piece (holes open, but it is not split)
        assert_eq!(result.polygons.len(), 1);
        assert!(area_mm2(&result) < 100.0, "reduced by the gap");
        assert!(area_mm2(&result) > 99.0, "not reduced too much");
    }

    #[test]
    fn thermal_spokes_can_be_disabled_by_setting_the_count_to_zero() {
        let pad = poly("4.7", "4.7", "5.3", "5.3");
        let request = FillRequest {
            thermal: ThermalSettings {
                gap: mm("0.3").unwrap(),
                spoke_width: mm("0.3").unwrap(),
                spoke_count: 0,
            },
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
                .connecting([Connection::new(pad, PadConnection::Thermal)])
        };
        let result = fill(&request);
        assert!(!result.contains(p("5.3", "5.3")), "there is no spoke");
        assert_eq!(result.polygons[0].holes().len(), 1);
    }

    #[test]
    fn slivers_narrower_than_the_minimum_width_are_removed() {
        // A shape with a long thin protrusion 0.1mm wide
        let outline = Contour::from_points([
            p("0", "0"),
            p("10", "0"),
            p("10", "10"),
            p("0", "10"),
            p("0", "5.05"),
            p("-3", "5.05"),
            p("-3", "4.95"),
            p("0", "4.95"),
        ]);
        let wide = FillRequest {
            remove_islands: false,
            ..FillRequest::new(outline.clone())
        };
        assert!(
            fill(&wide).aabb().min().x < mm("-2").unwrap(),
            "left alone, it remains"
        );

        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(outline).with_min_width(mm("0.2").unwrap())
        };
        let result = fill(&request);
        assert!(
            result.aabb().min().x >= mm("-0.2").unwrap(),
            "the 0.1mm protrusion is removed: {:?}",
            result.aabb().min()
        );
    }

    #[test]
    fn thermal_spokes_survive_the_minimum_width_pass() {
        // The spokes remain even with spoke width (0.3) < minimum width (0.5),
        // because the minimum width pass comes before the thermals.
        let pad = poly("4.7", "4.7", "5.3", "5.3");
        let request = FillRequest {
            thermal: ThermalSettings {
                gap: mm("0.3").unwrap(),
                spoke_width: mm("0.3").unwrap(),
                spoke_count: 4,
            },
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
                .connecting([Connection::new(pad, PadConnection::Thermal)])
                .with_min_width(mm("0.5").unwrap())
        };
        let result = fill(&request);
        assert!(
            result.contains(p("5.3", "5.3")),
            "the spoke has not been removed"
        );
    }

    #[test]
    fn islands_with_no_connection_are_removed() {
        // Split the zone in two with a track and put a pad on one side only
        let obstacles = track_obstacles(
            &[p("5", "-1"), p("5", "11")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let pad = poly("1.7", "4.7", "2.3", "5.3");
        let request = FillRequest::new(rect("0", "0", "10", "10"))
            .avoiding(obstacles)
            .connecting([Connection::new(pad, PadConnection::Solid)]);

        let result = fill(&request);
        assert_eq!(result.polygons.len(), 1, "the unconnected side is removed");
        assert_eq!(result.removed_islands, 1);
        assert!(result.contains(p("2", "5")), "the pad side remains");
        assert!(!result.contains(p("8", "5")), "the other side is removed");
    }

    #[test]
    fn islands_are_kept_when_removal_is_disabled() {
        let obstacles = track_obstacles(
            &[p("5", "-1"), p("5", "11")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let pad = poly("1.7", "4.7", "2.3", "5.3");
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
                .avoiding(obstacles)
                .connecting([Connection::new(pad, PadConnection::Solid)])
        };
        let result = fill(&request);
        assert_eq!(result.polygons.len(), 2);
        assert_eq!(result.removed_islands, 0);
    }

    #[test]
    fn with_no_connections_nothing_is_treated_as_an_island() {
        // With not a single connection the "main body" cannot be decided, so keep everything
        let obstacles = track_obstacles(
            &[p("5", "-1"), p("5", "11")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let request = FillRequest::new(rect("0", "0", "10", "10")).avoiding(obstacles);
        let result = fill(&request);
        assert_eq!(result.polygons.len(), 2);
        assert_eq!(result.removed_islands, 0);
    }

    #[test]
    fn a_connection_that_reaches_nothing_does_not_erase_the_fill() {
        // The only connection is outside the zone. The "main body" cannot be decided,
        // so keep everything and report through unconnected that nothing connected.
        let pad = poly("12", "4", "13", "5");
        let request = FillRequest::new(rect("0", "0", "10", "10"))
            .connecting([Connection::new(pad, PadConnection::Solid)]);
        let result = fill(&request);
        assert_eq!(
            result.polygons.len(),
            1,
            "a zone the person drew vanished silently"
        );
        assert_eq!(result.removed_islands, 0);
        assert_eq!(result.unconnected, vec![0]);
    }

    #[test]
    fn connection_status_is_reported() {
        let obstacles = track_obstacles(
            &[p("5", "-1"), p("5", "11")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let reachable = Connection::new(poly("1.7", "4.7", "2.3", "5.3"), PadConnection::Solid);
        // A pad outside the zone
        let stranded = Connection::new(poly("20", "20", "20.6", "20.6"), PadConnection::Solid);

        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10"))
                .avoiding(obstacles)
                .connecting([reachable, stranded])
        };
        let result = fill(&request);
        assert_eq!(result.connected, [0]);
        assert_eq!(
            result.unconnected,
            [1],
            "the pad that cannot be reached is reported"
        );
    }

    #[test]
    fn none_connections_are_excluded_from_the_report() {
        let isolated = Connection::new(poly("4.7", "4.7", "5.3", "5.3"), PadConnection::None)
            .with_clearance(mm("0.2").unwrap());
        let request = FillRequest {
            remove_islands: false,
            ..FillRequest::new(rect("0", "0", "10", "10")).connecting([isolated])
        };
        let result = fill(&request);
        assert!(result.connected.is_empty());
        assert!(
            result.unconnected.is_empty(),
            "a pad isolated on purpose is not reported as unconnected"
        );
    }

    #[test]
    fn a_pour_squeezed_out_of_existence_returns_nothing() {
        let request = FillRequest::new(rect("0", "0", "1", "1"))
            .within(rect("0", "0", "1", "1"), mm("2").unwrap());
        let result = fill(&request);
        assert!(result.is_empty());
        assert!(result.aabb().is_empty());
    }

    #[test]
    fn filling_is_deterministic() {
        let obstacles = track_obstacles(
            &[p("2", "5"), p("8", "5")],
            mm("0.15").unwrap(),
            mm("0.13").unwrap(),
        );
        let request = FillRequest::new(rect("0", "0", "10", "10"))
            .avoiding(obstacles)
            .connecting([Connection::new(
                poly("1.7", "1.7", "2.3", "2.3"),
                PadConnection::Thermal,
            )]);
        assert_eq!(fill(&request), fill(&request));
    }

    #[test]
    fn spoke_angles_are_evenly_distributed_from_45_degrees() {
        assert_eq!(spoke_angle(0, 4), Angle::from_mdeg(45_000));
        assert_eq!(spoke_angle(1, 4), Angle::from_mdeg(135_000));
        assert_eq!(spoke_angle(2, 4), Angle::from_mdeg(225_000));
        assert_eq!(spoke_angle(3, 4), Angle::from_mdeg(315_000));
        assert_eq!(spoke_angle(0, 2), Angle::from_mdeg(45_000));
        assert_eq!(spoke_angle(1, 2), Angle::from_mdeg(225_000));
    }
}
