//! Routing objects (tracks and vias).

use copperweft_geom::{Aabb, CapStyle, Point, Polygon, Segment, stroke_open};
use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

use crate::id::Id;
use crate::net::NetId;
use crate::provenance::Provenance;
use crate::stackup::{CopperLayer, Stackup};

pub type TrackId = Id<Track>;
pub type ViaId = Id<Via>;

/// One track, represented by its centreline polyline and its width.
///
/// Arcs are held broken down into polylines; there is no arc variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// The centreline. Two or more points.
    pub points: Vec<Point>,
    pub width: Nm,
    pub layer: CopperLayer,
    /// The net it belongs to. Copper that belongs to no net (test patterns and the like) is `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<NetId>,
    #[serde(default)]
    pub provenance: Provenance,
}

impl Track {
    pub fn new(points: Vec<Point>, width: Nm, layer: CopperLayer) -> Self {
        Self {
            points,
            width,
            layer,
            net: None,
            provenance: Provenance::default(),
        }
    }

    /// One track joining two points.
    pub fn segment(from: Point, to: Point, width: Nm, layer: CopperLayer) -> Self {
        Self::new(vec![from, to], width, layer)
    }

    pub fn with_net(mut self, net: NetId) -> Self {
        self.net = Some(net);
        self
    }

    pub fn with_provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = provenance;
        self
    }

    /// Whether it is meaningful as geometry.
    pub fn is_valid(&self) -> bool {
        self.points.len() >= 2 && self.width.as_nm() > 0
    }

    /// Returns the centreline as a sequence of segments.
    pub fn segments(&self) -> impl Iterator<Item = Segment> + '_ {
        self.points.windows(2).map(|w| Segment::new(w[0], w[1]))
    }

    /// The total length of the centreline. An integer square root is taken per segment, so truncation error accumulates. **For totals only**.
    pub fn length(&self) -> Nm {
        self.segments().map(|s| s.length()).sum()
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_points(self.points.iter().copied()).inflated(self.width / 2)
    }

    /// The actual copper shape. Used for Gerber region output and for cutting it out of zone fills.
    pub fn copper(&self) -> Vec<Polygon> {
        if !self.is_valid() {
            return Vec::new();
        }
        stroke_open(&self.points, self.width, CapStyle::Round)
    }

    pub fn start(&self) -> Option<Point> {
        self.points.first().copied()
    }

    pub fn end(&self) -> Option<Point> {
        self.points.last().copied()
    }
}

/// A via. A connection between layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Via {
    pub at: Point,
    /// The pad diameter (land diameter).
    pub diameter: Nm,
    pub drill: Nm,
    /// The range of layers it connects. The order does not matter.
    pub from: CopperLayer,
    pub to: CopperLayer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<NetId>,
    #[serde(default)]
    pub provenance: Provenance,
}

impl Via {
    pub fn new(at: Point, diameter: Nm, drill: Nm, from: CopperLayer, to: CopperLayer) -> Self {
        Self {
            at,
            diameter,
            drill,
            from,
            to,
            net: None,
            provenance: Provenance::default(),
        }
    }

    /// A through via.
    pub fn through(at: Point, diameter: Nm, drill: Nm, stackup: &Stackup) -> Self {
        Self::new(at, diameter, drill, stackup.top(), stackup.bottom())
    }

    pub fn with_net(mut self, net: NetId) -> Self {
        self.net = Some(net);
        self
    }

    pub fn with_provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = provenance;
        self
    }

    /// The copper layers this via connects.
    pub fn layers(&self) -> impl Iterator<Item = CopperLayer> {
        let (lo, hi) = if self.from.index() <= self.to.index() {
            (self.from.index(), self.to.index())
        } else {
            (self.to.index(), self.from.index())
        };
        (lo..=hi).map(CopperLayer)
    }

    pub fn connects(&self, layer: CopperLayer) -> bool {
        let (lo, hi) = if self.from.index() <= self.to.index() {
            (self.from.index(), self.to.index())
        } else {
            (self.to.index(), self.from.index())
        };
        (lo..=hi).contains(&layer.index())
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_corners(
            Point::new(self.at.x - self.diameter / 2, self.at.y - self.diameter / 2),
            Point::new(self.at.x + self.diameter / 2, self.at.y + self.diameter / 2),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::Author;
    use crate::stackup::{CopperLayerDef, DielectricDef, SurfaceFinish};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn four_layer() -> Stackup {
        Stackup {
            copper: (1..=4)
                .map(|i| CopperLayerDef {
                    name: format!("L{i}"),
                    thickness: mm("0.035").unwrap(),
                })
                .collect(),
            dielectrics: (0..3)
                .map(|_| DielectricDef {
                    name: "FR4".into(),
                    thickness: mm("0.2").unwrap(),
                    epsilon_r: 4.4,
                    loss_tangent: None,
                })
                .collect(),
            finish: SurfaceFinish::Enig,
        }
    }

    #[test]
    fn track_length_sums_its_segments() {
        let track = Track::new(
            vec![p("0", "0"), p("3", "4"), p("3", "10")],
            mm("0.15").unwrap(),
            CopperLayer::TOP,
        );
        // 3-4-5 gives 5mm, plus 6mm
        assert_eq!(track.length(), mm("11").unwrap());
        assert_eq!(track.segments().count(), 2);
    }

    #[test]
    fn track_aabb_includes_the_trace_width() {
        let track = Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.2").unwrap(),
            CopperLayer::TOP,
        );
        let bb = track.aabb();
        assert_eq!(bb.height(), mm("0.2").unwrap(), "grows by the track width");
        assert_eq!(bb.width(), mm("10.2").unwrap());
    }

    #[test]
    fn track_copper_is_a_capsule_of_the_right_area() {
        let track = Track::segment(
            p("0", "0"),
            p("10", "0"),
            mm("0.15").unwrap(),
            CopperLayer::TOP,
        );
        let copper = track.copper();
        assert_eq!(copper.len(), 1);
        #[allow(clippy::cast_precision_loss)]
        let area = copper[0].area_2x() as f64 / 2.0 / 1e12;
        let expected = 10.0 * 0.15 + core::f64::consts::PI * 0.075 * 0.075;
        assert!((area - expected).abs() < 0.001, "{area} vs {expected}");
    }

    #[test]
    fn degenerate_tracks_produce_no_copper() {
        assert!(!Track::new(vec![p("0", "0")], mm("0.15").unwrap(), CopperLayer::TOP).is_valid());
        assert!(
            Track::new(vec![p("0", "0")], mm("0.15").unwrap(), CopperLayer::TOP)
                .copper()
                .is_empty()
        );
        assert!(!Track::segment(p("0", "0"), p("1", "0"), Nm::ZERO, CopperLayer::TOP).is_valid());
    }

    #[test]
    fn track_endpoints_are_accessible() {
        let track = Track::new(
            vec![p("0", "0"), p("1", "1"), p("2", "0")],
            mm("0.15").unwrap(),
            CopperLayer::TOP,
        );
        assert_eq!(track.start(), Some(p("0", "0")));
        assert_eq!(track.end(), Some(p("2", "0")));
    }

    #[test]
    fn through_via_spans_every_layer() {
        let stackup = four_layer();
        let via = Via::through(
            Point::ORIGIN,
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            &stackup,
        );
        assert_eq!(via.layers().count(), 4);
        for layer in stackup.copper_layers() {
            assert!(via.connects(layer), "should connect to {layer}");
        }
    }

    #[test]
    fn buried_via_only_spans_its_range() {
        let via = Via::new(
            Point::ORIGIN,
            mm("0.3").unwrap(),
            mm("0.15").unwrap(),
            CopperLayer(1),
            CopperLayer(2),
        );
        assert!(!via.connects(CopperLayer(0)));
        assert!(via.connects(CopperLayer(1)));
        assert!(via.connects(CopperLayer(2)));
        assert!(!via.connects(CopperLayer(3)));
    }

    #[test]
    fn via_span_order_does_not_matter() {
        let forward = Via::new(
            Point::ORIGIN,
            mm("0.3").unwrap(),
            mm("0.15").unwrap(),
            CopperLayer(1),
            CopperLayer(2),
        );
        let reverse = Via::new(
            Point::ORIGIN,
            mm("0.3").unwrap(),
            mm("0.15").unwrap(),
            CopperLayer(2),
            CopperLayer(1),
        );
        assert_eq!(
            forward.layers().collect::<Vec<_>>(),
            reverse.layers().collect::<Vec<_>>()
        );
    }

    #[test]
    fn provenance_travels_with_routing_objects() {
        let human = Track::segment(
            p("0", "0"),
            p("1", "0"),
            mm("0.15").unwrap(),
            CopperLayer::TOP,
        )
        .with_provenance(Provenance::human());
        let auto = Track::segment(
            p("0", "1"),
            p("1", "1"),
            mm("0.15").unwrap(),
            CopperLayer::TOP,
        )
        .with_provenance(Provenance::generated(Author::AutoRoute));

        assert!(human.provenance.is_protected());
        assert!(!human.provenance.is_regenerable());
        assert!(auto.provenance.is_regenerable());
    }

    #[test]
    fn routing_objects_round_trip_through_json() {
        let track = Track::new(
            vec![p("-12", "-5"), p("-7", "-5")],
            mm("0.250001").unwrap(),
            CopperLayer::TOP,
        )
        .with_provenance(Provenance::human().with_rationale("IFA shorting stub"));
        let back: Track = serde_json::from_str(&serde_json::to_string(&track).unwrap()).unwrap();
        assert_eq!(back, track);
        assert_eq!(
            back.width,
            mm("0.250001").unwrap(),
            "the track width does not lose even 1nm"
        );

        let via = Via::new(
            p("1.5", "-2.5"),
            mm("0.6").unwrap(),
            mm("0.3").unwrap(),
            CopperLayer(0),
            CopperLayer(3),
        );
        let back: Via = serde_json::from_str(&serde_json::to_string(&via).unwrap()).unwrap();
        assert_eq!(back, via);
    }
}
