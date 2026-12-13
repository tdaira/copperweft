//! Regions that tracks cannot pass through.
//!
//! A set of polygons, each an obstacle inflated by the clearance, used to block grid cells.

use copperweft_geom::{Aabb, Containment, Point, Polygon, Segment};
use rstar::{AABB, RTree, RTreeObject};

/// An edge stored in the spatial index.
#[derive(Debug, Clone, Copy)]
struct IndexedEdge {
    envelope: AABB<[i64; 2]>,
    segment: Segment,
}

impl RTreeObject for IndexedEdge {
    type Envelope = AABB<[i64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

fn envelope_of(bb: Aabb) -> AABB<[i64; 2]> {
    AABB::from_corners(
        [bb.min().x.as_nm(), bb.min().y.as_nm()],
        [bb.max().x.as_nm(), bb.max().y.as_nm()],
    )
}

/// The regions the path search cannot pass through.
///
/// The overlap test against a cell is repeated tens of thousands of times,
/// so the edges go into a spatial index and only the nearby ones are looked at.
/// Without the index this is not fast enough for interactive use.
#[derive(Debug, Clone, Default)]
pub struct Forbidden {
    regions: Vec<Polygon>,
    /// The bounding rectangle of each region. Used as an early reject for the inside/outside test.
    bounds: Vec<Aabb>,
    edges: RTree<IndexedEdge>,
}

impl PartialEq for Forbidden {
    fn eq(&self, other: &Self) -> bool {
        // The index is determined by `regions`, so it is not compared.
        self.regions == other.regions
    }
}

impl Forbidden {
    pub fn new(regions: Vec<Polygon>) -> Self {
        let bounds = regions.iter().map(Polygon::aabb).collect();
        let entries: Vec<IndexedEdge> = regions
            .iter()
            .flat_map(contour_edges)
            .map(|segment| IndexedEdge {
                envelope: envelope_of(segment.aabb()),
                segment,
            })
            .collect();
        Self {
            regions,
            bounds,
            edges: RTree::bulk_load(entries),
        }
    }

    /// The edges of the forbidden regions near the given area.
    fn nearby_edges(&self, area: Aabb) -> impl Iterator<Item = Segment> + '_ {
        self.edges
            .locate_in_envelope_intersecting(envelope_of(area))
            .map(|entry| entry.segment)
    }

    pub(crate) fn regions(&self) -> &[Polygon] {
        &self.regions
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// Whether the point is in the **interior** of a forbidden region. The boundary counts as passable.
    ///
    /// The obstacles are inflated by the clearance, so a path that touches the boundary
    /// satisfies the clearance exactly. Forbidding the boundary would drop paths that can be routed.
    pub(crate) fn contains(&self, point: Point) -> bool {
        self.regions
            .iter()
            .zip(&self.bounds)
            .any(|(region, bounds)| {
                bounds.contains(point) && region.contains_point(point) == Containment::Inside
            })
    }

    /// Whether the rectangle overlaps a forbidden region at all.
    ///
    /// Used to block grid cells. If a cell is made **impassable as soon as any part of it
    /// touches a forbidden region**, the segment joining the centres of two free cells
    /// always stays inside those two cells, so the clearance is guaranteed along the whole path.
    /// The naive method of looking only at the centre does not give this guarantee.
    pub(crate) fn intersects_aabb(&self, area: Aabb) -> bool {
        if self.regions.is_empty() {
            return false;
        }
        let corners = [
            Point::new(area.min().x, area.min().y),
            Point::new(area.max().x, area.min().y),
            Point::new(area.max().x, area.max().y),
            Point::new(area.min().x, area.max().y),
        ];
        // Do the boundaries cross?
        for edge in self.nearby_edges(area) {
            if area.contains(edge.start) || area.contains(edge.end) {
                return true;
            }
            for pair in 0..4 {
                let side = Segment::new(corners[pair], corners[(pair + 1) % 4]);
                if side.intersection(edge).is_some() {
                    return true;
                }
            }
        }
        // If no edge crosses, the rectangle is entirely inside or entirely outside. One corner decides.
        self.contains(area.center()) || self.contains(corners[0])
    }
}

fn contour_edges(region: &Polygon) -> impl Iterator<Item = Segment> + '_ {
    region.outer().edges().chain(
        region
            .holes()
            .iter()
            .flat_map(copperweft_geom::Contour::edges),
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

    #[test]
    fn holes_in_a_region_are_navigable() {
        let ring = Polygon::with_holes(
            Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10"))),
            [Contour::from_aabb(Aabb::from_corners(
                p("4", "4"),
                p("6", "6"),
            ))],
        );
        let forbidden = Forbidden::new(vec![ring]);
        assert!(
            !forbidden.contains(p("5", "5")),
            "the inside of a hole is passable"
        );
        assert!(
            forbidden.contains(p("1", "1")),
            "the inside of the copper is not passable"
        );
    }
}
