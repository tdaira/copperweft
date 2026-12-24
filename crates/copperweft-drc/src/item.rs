//! The items DRC checks, and their spatial index.

use copperweft_geom::{Aabb, Containment, Point, Polygon, Segment};
use copperweft_model::{ConnectivityOwnership, CopperLayer, NetRole};
use copperweft_rules::{ItemContext, ItemKind};
use copperweft_units::Nm;
use rstar::{AABB, RTree, RTreeObject};

/// The item a violation points at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ItemRef {
    Track(u64),
    Via(u64),
    Pad { component: String, pad: String },
    Zone(u64),
    Component(String),
    BoardEdge,
    Keepout(String),
}

impl core::fmt::Display for ItemRef {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ItemRef::Track(id) => write!(f, "track#{id}"),
            ItemRef::Via(id) => write!(f, "via#{id}"),
            ItemRef::Pad { component, pad } => write!(f, "{component}.{pad}"),
            ItemRef::Zone(id) => write!(f, "zone#{id}"),
            ItemRef::Component(reference) => write!(f, "{reference}"),
            ItemRef::BoardEdge => write!(f, "board edge"),
            ItemRef::Keepout(name) => write!(f, "keepout '{name}'"),
        }
    }
}

/// The data of a hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hole {
    pub axis: Option<copperweft_geom::Segment>,
    pub at: Point,
    pub diameter: Nm,
    /// Whether it is plated. A non-plated hole has no electrical connection.
    pub plated: bool,
}

impl Hole {
    /// A circular drill has zero travel.
    pub(crate) fn tool_path(self) -> copperweft_geom::Segment {
        self.axis
            .unwrap_or_else(|| copperweft_geom::Segment::new(self.at, self.at))
    }

    /// Minimum separation of the drill paths, before subtracting radii.
    pub(crate) fn path_distance(self, other: Self) -> Nm {
        match (self.axis, other.axis) {
            (None, None) => self.at.distance(other.at),
            (Some(a), None) => a.distance_to_point(other.at),
            (None, Some(b)) => b.distance_to_point(self.at),
            (Some(a), Some(b)) if a.intersects(b) => Nm::ZERO,
            (Some(a), Some(b)) => a
                .distance_to_point(b.start)
                .min(a.distance_to_point(b.end))
                .min(b.distance_to_point(a.start))
                .min(b.distance_to_point(a.end)),
        }
    }
}

/// One object that DRC handles.
///
/// Whatever board type it came from, here it is flattened to "layers, copper shape, net, hole".
#[derive(Debug, Clone, PartialEq)]
pub struct DrcItem {
    pub reference: ItemRef,
    pub kind: ItemKind,
    /// The layers the copper is on.
    pub layers: Vec<CopperLayer>,
    /// The shape of the copper. It can be in several pieces.
    pub shape: Vec<Polygon>,
    pub net: Option<String>,
    pub net_class: Option<String>,
    /// The role of this net. **Condition expressions read it as `A.NetRole`.**
    ///
    /// Even copper with no class name is matched by the rules as long as its role is known
    /// (`copperweft_rules::RuleSet::role_classes`).
    pub net_role: Option<NetRole>,
    pub hole: Option<Hole>,
    pub local_clearance: Option<Nm>,
    pub zone_connection: Option<copperweft_model::PadConnection>,
    pub mask_expansion: Option<Nm>,
    pub round_smd: Option<(Nm, copperweft_model::SurfaceFinish)>,
    pub connectivity: ConnectivityOwnership,
    /// A representative value, such as the track width, used by the dimension checks.
    pub width: Option<Nm>,
    /// The centre line of a track. Used to tell a neck-down (the narrow stretch coming out of a pad).
    pub path: Vec<copperweft_geom::Point>,
    /// For a keepout, what must not be placed inside.
    pub forbids: Vec<ItemKind>,
    /// The net classes that are exceptions to the keepout (such as the antenna feed line).
    pub except_classes: Vec<String>,
    /// The component it belongs to.
    pub component: Option<String>,
    /// The names of the areas that contain this item (used to evaluate condition expressions).
    pub inside_areas: Vec<String>,
    pub enclosing_areas: Vec<String>,
    pub intersecting_areas: Vec<String>,
}

impl DrcItem {
    pub fn new(reference: ItemRef, kind: ItemKind, layers: Vec<CopperLayer>) -> Self {
        Self {
            reference,
            kind,
            layers,
            shape: Vec::new(),
            net: None,
            net_class: None,
            net_role: None,
            hole: None,
            local_clearance: None,
            zone_connection: None,
            mask_expansion: Some(copperweft_model::Pad::DEFAULT_MASK_EXPANSION),
            round_smd: None,
            connectivity: ConnectivityOwnership::Auto,
            width: None,
            path: Vec::new(),
            forbids: Vec::new(),
            except_classes: Vec::new(),
            component: None,
            inside_areas: Vec::new(),
            enclosing_areas: Vec::new(),
            intersecting_areas: Vec::new(),
        }
    }

    /// The component it belongs to. Used to tell pads of the same component, and for `A.Component` in condition expressions.
    pub fn with_component(mut self, component: impl Into<String>) -> Self {
        self.component = Some(component.into());
        self
    }

    pub fn with_path(mut self, path: Vec<copperweft_geom::Point>) -> Self {
        self.path = path;
        self
    }

    pub fn with_shape(mut self, shape: Vec<Polygon>) -> Self {
        self.shape = shape;
        self
    }

    pub fn with_net(mut self, net: impl Into<String>, class: impl Into<String>) -> Self {
        self.net = Some(net.into());
        self.net_class = Some(class.into());
        self
    }

    /// Sets only the net name. The rule set decides the class from the role or the assignment.
    pub fn on_net(mut self, net: impl Into<String>) -> Self {
        self.net = Some(net.into());
        self
    }

    pub fn with_role(mut self, role: NetRole) -> Self {
        self.net_role = Some(role);
        self
    }

    pub fn with_hole(mut self, hole: Hole) -> Self {
        self.hole = Some(hole);
        self
    }

    pub fn with_width(mut self, width: Nm) -> Self {
        self.width = Some(width);
        self
    }

    pub fn with_connectivity(mut self, connectivity: ConnectivityOwnership) -> Self {
        self.connectivity = connectivity;
        self
    }

    pub fn aabb(&self) -> Aabb {
        self.shape
            .iter()
            .fold(Aabb::EMPTY, |bb, poly| bb.union(poly.aabb()))
    }

    /// A representative point. Reported as the location of a violation.
    pub fn location(&self) -> Point {
        self.hole
            .map_or_else(|| self.aabb().center(), |hole| hole.at)
    }

    /// Whether there is copper on the given layer.
    pub fn on_layer(&self, layer: CopperLayer) -> bool {
        self.layers.contains(&layer)
    }

    /// Whether it shares a layer with the other item.
    pub fn shares_layer(&self, other: &DrcItem) -> Option<CopperLayer> {
        self.layers
            .iter()
            .find(|layer| other.layers.contains(layer))
            .copied()
    }

    /// The context handed to the condition expressions of the rules.
    pub fn context(&self) -> ItemContext {
        ItemContext {
            net_class: self.net_class.clone(),
            net_name: self.net.clone(),
            net_role: self.net_role,
            kind: Some(self.kind),
            layer: self.layers.first().map(ToString::to_string),
            side: None,
            inside_areas: self.inside_areas.clone(),
            enclosing_areas: self.enclosing_areas.clone(),
            intersecting_areas: self.intersecting_areas.clone(),
            component: self.component.clone(),
        }
    }

    /// Whether both belong to the same net. False if either net is unknown.
    pub fn same_net_as(&self, other: &DrcItem) -> bool {
        match (&self.net, &other.net) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
}

/// Whether two copper shapes come closer than `required`. **Exact.**
///
/// An overlap also counts as a violation, as "distance 0".
/// The test is left to [`copperweft_geom::Segment::violates_clearance`], so it goes
/// through neither a square root nor floating point.
pub fn violates_clearance(a: &[Polygon], b: &[Polygon], required: Nm) -> bool {
    for pa in a {
        let bounds_a = pa.aabb().inflated(required);
        for pb in b {
            if !bounds_a.intersects(pb.aabb()) {
                continue;
            }
            if polygons_too_close(pa, pb, required) {
                return true;
            }
        }
    }
    false
}

fn polygons_too_close(a: &Polygon, b: &Polygon, required: Nm) -> bool {
    // When one is entirely contained in the other, they overlap even though their edges are apart.
    if let Some(point) = a.outer().points().first()
        && b.contains_point(*point) == Containment::Inside
    {
        return true;
    }
    if let Some(point) = b.outer().points().first()
        && a.contains_point(*point) == Containment::Inside
    {
        return true;
    }

    // The shortest distance between the contours. The edge of a hole is also an edge of the copper, so it is included.
    //
    // **Only the edges that are near the other shape are compared.** A poured zone is one
    // polygon with tens of thousands of edges (every track and pad it was cut around is a
    // hole in it), and its bounding box is the whole board, so the test above lets every
    // track of every other net through to here. Comparing each of their edges with all of
    // the zone's, exactly, would dominate the time of a whole check. An
    // edge whose own box is further than `required` from the other shape's box cannot be
    // within `required` of any of its edges.
    let reach_a = a.aabb().inflated(required);
    let reach_b = b.aabb().inflated(required);
    let near_b: Vec<Segment> = contour_edges(b)
        .filter(|edge| reach_a.intersects(edge.aabb()))
        .collect();
    if near_b.is_empty() {
        return false;
    }
    for edge_a in contour_edges(a).filter(|edge| reach_b.intersects(edge.aabb())) {
        let reach = edge_a.aabb().inflated(required);
        for edge_b in &near_b {
            if reach.intersects(edge_b.aabb()) && edge_a.violates_clearance(*edge_b, required) {
                return true;
            }
        }
    }
    false
}

fn contour_edges(polygon: &Polygon) -> impl Iterator<Item = Segment> + '_ {
    polygon.outer().edges().chain(
        polygon
            .holes()
            .iter()
            .flat_map(copperweft_geom::Contour::edges),
    )
}

/// Whether two copper shapes touch or overlap. **Exact.**
///
/// # Why [`violates_clearance`] cannot stand in for it
///
/// The clearance test means "distance < required value", so with a required value of 0 it is never true.
/// Touching is distance 0, and `0 < 0` is false.
/// An electrical connection is "connected if touching", so a separate predicate is needed.
pub use copperweft_geom::shapes_touch;

/// A wrapper for putting an item into the spatial index.
#[derive(Debug, Clone, Copy)]
struct Indexed {
    envelope: AABB<[i64; 2]>,
    index: usize,
}

impl RTreeObject for Indexed {
    type Envelope = AABB<[i64; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

/// An index that finds items by their bounding box.
///
/// By brute force, the clearance test is the square of the number of items.
/// A board has thousands of items, so an index that narrows the search to the neighbourhood is needed.
#[derive(Debug)]
pub struct SpatialIndex {
    tree: RTree<Indexed>,
}

impl SpatialIndex {
    /// Builds the index from the bounding boxes of the items.
    pub fn build(items: &[DrcItem]) -> Self {
        let entries: Vec<Indexed> = items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let bb = item.aabb();
                if bb.is_empty() {
                    return None;
                }
                Some(Indexed {
                    envelope: to_envelope(bb),
                    index,
                })
            })
            .collect();
        Self {
            tree: RTree::bulk_load(entries),
        }
    }

    /// The indices of the items that intersect the given area. Returned in ascending order, to be deterministic.
    pub fn query(&self, area: Aabb) -> Vec<usize> {
        if area.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<usize> = self
            .tree
            .locate_in_envelope_intersecting(to_envelope(area))
            .map(|entry| entry.index)
            .collect();
        out.sort_unstable();
        out
    }

    /// The other items within `margin` around an item. The item itself is not included.
    pub fn neighbours(&self, items: &[DrcItem], index: usize, margin: Nm) -> Vec<usize> {
        let area = items[index].aabb().inflated(margin);
        let mut out = self.query(area);
        out.retain(|&other| other != index);
        out
    }

    pub fn len(&self) -> usize {
        self.tree.size()
    }

    pub fn is_empty(&self) -> bool {
        self.tree.size() == 0
    }
}

fn to_envelope(bb: Aabb) -> AABB<[i64; 2]> {
    AABB::from_corners(
        [bb.min().x.as_nm(), bb.min().y.as_nm()],
        [bb.max().x.as_nm(), bb.max().y.as_nm()],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::Contour;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn square(x0: &str, y0: &str, x1: &str, y1: &str) -> Polygon {
        Polygon::new(Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1))))
    }

    fn item(name: u64, shape: Polygon) -> DrcItem {
        DrcItem::new(ItemRef::Track(name), ItemKind::Track, vec![CopperLayer(0)])
            .with_shape(vec![shape])
    }

    #[test]
    fn clearance_is_exact_at_the_boundary() {
        let a = [square("0", "0", "1", "1")];
        let b = [square("1.13", "0", "2", "1")];
        // The distance is exactly 0.13mm
        assert!(
            !violates_clearance(&a, &b, mm("0.13").unwrap()),
            "exactly the limit passes"
        );
        assert!(
            violates_clearance(&a, &b, mm("0.130001").unwrap()),
            "1nm short"
        );
        assert!(!violates_clearance(&a, &b, mm("0.129999").unwrap()));
    }

    #[test]
    fn overlapping_shapes_always_violate() {
        let a = [square("0", "0", "2", "2")];
        let b = [square("1", "1", "3", "3")];
        assert!(violates_clearance(&a, &b, Nm::new(1)));
    }

    #[test]
    fn a_shape_fully_inside_another_is_detected() {
        // The edges are apart but the shapes overlap. Bounding boxes alone would miss it.
        let outer = [square("0", "0", "10", "10")];
        let inner = [square("4", "4", "6", "6")];
        assert!(violates_clearance(&outer, &inner, Nm::new(1)));
        assert!(
            violates_clearance(&inner, &outer, Nm::new(1)),
            "in either order"
        );
    }

    #[test]
    fn distant_shapes_do_not_violate() {
        let a = [square("0", "0", "1", "1")];
        let b = [square("50", "50", "51", "51")];
        assert!(!violates_clearance(&a, &b, mm("1").unwrap()));
    }

    #[test]
    fn hole_edges_count_as_copper_edges() {
        // A shape inside the hole of ring-shaped copper is far from the outer edge but close to the edge of the hole
        let ring = [Polygon::with_holes(
            Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10"))),
            [Contour::from_aabb(Aabb::from_corners(
                p("4", "4"),
                p("6", "6"),
            ))],
        )];
        let inside_hole = [square("4.9", "4.9", "5.1", "5.1")];
        // From the edge of the hole (x=4.0) to the shape (x=4.9) is 0.9mm
        assert!(
            violates_clearance(&ring, &inside_hole, mm("1.0").unwrap()),
            "the distance to the edge of the hole is not looked at"
        );
        assert!(!violates_clearance(&ring, &inside_hole, mm("0.5").unwrap()));
        // It does not touch the copper itself
        assert!(!shapes_touch(&ring, &inside_hole));
    }

    #[test]
    fn index_finds_only_nearby_items() {
        let items: Vec<DrcItem> = (0..10)
            .map(|i| {
                let x = i * 10;
                item(
                    u64::try_from(i).unwrap(),
                    Polygon::new(Contour::from_aabb(Aabb::from_corners(
                        Point::from_nm(x * 1_000_000, 0),
                        Point::from_nm((x + 1) * 1_000_000, 1_000_000),
                    ))),
                )
            })
            .collect();
        let index = SpatialIndex::build(&items);
        assert_eq!(index.len(), 10);

        let found = index.query(Aabb::from_corners(p("-1", "-1"), p("11", "2")));
        assert_eq!(found, [0, 1], "only the nearby ones are returned");
    }

    #[test]
    fn neighbours_exclude_the_item_itself() {
        let items = vec![
            item(1, square("0", "0", "1", "1")),
            item(2, square("1.1", "0", "2", "1")),
            item(3, square("50", "0", "51", "1")),
        ];
        let index = SpatialIndex::build(&items);
        let neighbours = index.neighbours(&items, 0, mm("0.5").unwrap());
        assert_eq!(neighbours, [1]);
    }

    #[test]
    fn index_results_are_sorted_for_determinism() {
        let items: Vec<DrcItem> = (0..20)
            .map(|i| {
                item(
                    i,
                    Polygon::new(Contour::from_aabb(Aabb::from_corners(
                        Point::from_nm(i64::try_from(i).unwrap() * 100_000, 0),
                        Point::from_nm(i64::try_from(i).unwrap() * 100_000 + 50_000, 100_000),
                    ))),
                )
            })
            .collect();
        let index = SpatialIndex::build(&items);
        let found = index.query(Aabb::from_corners(p("-1", "-1"), p("100", "100")));
        let mut sorted = found.clone();
        sorted.sort_unstable();
        assert_eq!(
            found, sorted,
            "an undefined iteration order makes the DRC report order waver"
        );
    }

    #[test]
    fn empty_shapes_are_skipped_by_the_index() {
        let items = vec![
            DrcItem::new(ItemRef::Track(1), ItemKind::Track, vec![CopperLayer(0)]),
            item(2, square("0", "0", "1", "1")),
        ];
        let index = SpatialIndex::build(&items);
        assert_eq!(
            index.len(),
            1,
            "an item with no shape does not enter the index"
        );
    }

    #[test]
    fn shared_layers_are_detected() {
        let a = DrcItem::new(ItemRef::Track(1), ItemKind::Track, vec![CopperLayer(0)]);
        let b = DrcItem::new(
            ItemRef::Via(1),
            ItemKind::Via,
            vec![CopperLayer(0), CopperLayer(1)],
        );
        let c = DrcItem::new(ItemRef::Track(2), ItemKind::Track, vec![CopperLayer(2)]);
        assert_eq!(a.shares_layer(&b), Some(CopperLayer(0)));
        assert_eq!(a.shares_layer(&c), None);
        assert!(b.on_layer(CopperLayer(1)));
    }

    #[test]
    fn same_net_requires_both_to_be_known() {
        let a = item(1, square("0", "0", "1", "1")).with_net("GND", "Default");
        let b = item(2, square("2", "0", "3", "1")).with_net("GND", "Default");
        let unknown = item(3, square("4", "0", "5", "1"));
        assert!(a.same_net_as(&b));
        assert!(
            !a.same_net_as(&unknown),
            "an unknown net is not considered the same net"
        );
    }

    #[test]
    fn location_prefers_the_hole_centre() {
        let with_hole = item(1, square("0", "0", "2", "2")).with_hole(Hole {
            axis: None,
            at: p("1", "1"),
            diameter: mm("0.3").unwrap(),
            plated: true,
        });
        assert_eq!(with_hole.location(), p("1", "1"));

        let without = item(2, square("0", "0", "2", "2"));
        assert_eq!(without.location(), p("1", "1"), "the centre of the shape");
    }

    #[test]
    fn item_reference_displays_readably() {
        assert_eq!(ItemRef::Track(7).to_string(), "track#7");
        assert_eq!(
            ItemRef::Pad {
                component: "U1".into(),
                pad: "4".into()
            }
            .to_string(),
            "U1.4"
        );
        assert_eq!(
            ItemRef::Keepout("ANTENNA_KEEPOUT".into()).to_string(),
            "keepout 'ANTENNA_KEEPOUT'"
        );
    }
}
