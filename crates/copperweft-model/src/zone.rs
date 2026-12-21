//! Zones (copper zones) and keepouts.
//!
//! This is where the GND / antenna handling of DESIGN.md, "Zones" takes effect:
//! an antenna keepout stops the copper of every layer it applies to at its boundary.

use copperweft_geom::{Aabb, Contour, Point, Polygon};
use copperweft_units::Nm;
use serde::{Deserialize, Serialize};

use crate::id::Id;
use crate::net::NetId;
use crate::provenance::Provenance;
use crate::stackup::CopperLayer;

pub type ZoneId = Id<Zone>;
pub type KeepoutId = Id<Keepout>;

/// How a pad connects to a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PadConnection {
    /// Thermal relief (connected by radial spokes). The default. For solderability.
    #[default]
    Thermal,
    /// Covered directly by the zone. Favours heat dissipation.
    Solid,
    /// Not connected.
    None,
}

/// The dimensions of a thermal relief.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThermalSettings {
    /// The gap between the pad and the zone.
    pub gap: Nm,
    /// The width of one spoke.
    pub spoke_width: Nm,
    /// The number of spokes.
    pub spoke_count: u8,
}

impl Default for ThermalSettings {
    fn default() -> Self {
        Self {
            gap: Nm::new(300_000),
            spoke_width: Nm::new(300_000),
            spoke_count: 4,
        }
    }
}

/// A copper zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    /// The outline of the area to fill.
    pub outline: Contour,
    /// Interior loops excluded when refilling.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Contour>,
    /// The target copper layers. The same shape is often filled on several layers.
    pub layers: Vec<CopperLayer>,
    /// The net it belongs to. `None` means isolated copper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<NetId>,
    /// The distance kept from copper of other nets.
    pub clearance: Nm,
    /// Parts narrower than this are removed. Removes slivers.
    pub min_width: Nm,
    #[serde(default)]
    pub pad_connection: PadConnection,
    #[serde(default)]
    pub thermal: ThermalSettings,
    /// The fill order of overlapping zones. Larger takes priority.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub priority: i32,
    /// Whether islands cut off from the main body are removed.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub remove_islands: bool,
    #[serde(default)]
    pub provenance: Provenance,
    /// The fill result. It is left out of the zone's own JSON; the project
    /// file stores it beside the zone, so a saved fill comes back on reading.
    #[serde(skip)]
    pub filled: Option<Vec<Polygon>>,
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}
fn default_true() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}

impl Zone {
    pub fn new(outline: Contour, layers: Vec<CopperLayer>, clearance: Nm, min_width: Nm) -> Self {
        Self {
            outline,
            holes: Vec::new(),
            layers,
            net: None,
            clearance,
            min_width,
            pad_connection: PadConnection::default(),
            thermal: ThermalSettings::default(),
            priority: 0,
            remove_islands: true,
            provenance: Provenance::default(),
            filled: None,
        }
    }

    pub fn with_net(mut self, net: NetId) -> Self {
        self.net = Some(net);
        self
    }

    pub fn with_provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = provenance;
        self
    }

    /// Editable boundary including all exclusions, independent of the fill cache.
    pub fn boundary(&self) -> Polygon {
        Polygon::with_holes(self.outline.clone(), self.holes.iter().cloned())
    }

    pub fn covers(&self, layer: CopperLayer) -> bool {
        self.layers.contains(&layer)
    }

    pub fn aabb(&self) -> Aabb {
        self.outline.aabb()
    }

    /// **Whether automatic zone fill may refill this zone.**
    ///
    /// A GND shape drawn by a person determines antenna performance, so it must not be
    /// refilled without being asked (DESIGN.md, "Zones").
    pub fn is_refillable(&self) -> bool {
        !self.provenance.is_protected()
    }
}

/// What a keepout forbids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KeepoutRules {
    /// Forbids all copper. The area directly under an antenna is this.
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_copper: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_track: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_via: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_zone: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_component: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_pad: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl KeepoutRules {
    /// Allows no copper at all. For antennas.
    pub const COPPER_FREE: Self = Self {
        no_copper: true,
        no_track: true,
        no_via: true,
        no_zone: true,
        no_component: true,
        no_pad: false,
    };

    /// Forbids only routing (zones are allowed).
    pub const NO_ROUTING: Self = Self {
        no_copper: false,
        no_track: true,
        no_via: true,
        no_zone: false,
        no_component: false,
        no_pad: false,
    };

    pub const fn forbids_tracks(self) -> bool {
        self.no_copper || self.no_track
    }

    pub const fn forbids_vias(self) -> bool {
        self.no_copper || self.no_via
    }

    pub const fn forbids_zones(self) -> bool {
        self.no_copper || self.no_zone
    }

    pub const fn forbids_components(self) -> bool {
        self.no_component
    }
}

/// The range of layers a keepout applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum KeepoutScope {
    /// All copper layers. The area directly under an antenna is this.
    AllLayers,
    /// Only the specified layers.
    Layers { layers: Vec<CopperLayer> },
}

impl KeepoutScope {
    pub fn applies_to(&self, layer: CopperLayer) -> bool {
        match self {
            KeepoutScope::AllLayers => true,
            KeepoutScope::Layers { layers } => layers.contains(&layer),
        }
    }
}

/// A keepout area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keepout {
    /// The area name. DRC rules refer to it with `A.insideArea('ANTENNA_KEEPOUT')`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub outline: Contour,
    pub scope: KeepoutScope,
    pub rules: KeepoutRules,
    /// Only these net classes are let through as an exception. Used to pass an RF feed line into the antenna area.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except_net_classes: Vec<String>,
    #[serde(default)]
    pub provenance: Provenance,
}

impl Keepout {
    pub fn new(outline: Contour, scope: KeepoutScope, rules: KeepoutRules) -> Self {
        Self {
            name: None,
            outline,
            scope,
            rules,
            except_net_classes: Vec::new(),
            provenance: Provenance::default(),
        }
    }

    /// An area for an antenna that forbids copper on all layers.
    pub fn antenna(name: impl Into<String>, outline: Contour) -> Self {
        Self {
            name: Some(name.into()),
            outline,
            scope: KeepoutScope::AllLayers,
            rules: KeepoutRules::COPPER_FREE,
            except_net_classes: Vec::new(),
            provenance: Provenance::human(),
        }
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn allowing(mut self, net_class: impl Into<String>) -> Self {
        self.except_net_classes.push(net_class.into());
        self
    }

    pub fn aabb(&self) -> Aabb {
        self.outline.aabb()
    }

    /// Whether it applies to this layer.
    pub fn applies_to_layer(&self, layer: CopperLayer) -> bool {
        self.scope.applies_to(layer)
    }

    /// Whether this net class is let through as an exception.
    fn permits_net_class(&self, net_class: Option<&str>) -> bool {
        net_class.is_some_and(|c| self.except_net_classes.iter().any(|e| e == c))
    }

    /// Whether a point is inside this area (the boundary included).
    pub fn contains(&self, point: Point) -> bool {
        self.outline.contains_point(point).is_inside_or_boundary()
    }

    /// Whether a track of the given layer and net class may be drawn here.
    pub fn permits_track(&self, layer: CopperLayer, net_class: Option<&str>) -> bool {
        !self.applies_to_layer(layer)
            || !self.rules.forbids_tracks()
            || self.permits_net_class(net_class)
    }

    /// Whether a via of the given layer and net class may be placed here.
    pub fn permits_via(&self, layer: CopperLayer, net_class: Option<&str>) -> bool {
        !self.applies_to_layer(layer)
            || !self.rules.forbids_vias()
            || self.permits_net_class(net_class)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provenance::Author;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn rect(x0: &str, y0: &str, x1: &str, y1: &str) -> Contour {
        Contour::from_aabb(Aabb::from_corners(p(x0, y0), p(x1, y1)))
    }

    /// An antenna keepout: a 6mm strip down the left edge of a 30 x 20mm board.
    fn antenna_keepout() -> Keepout {
        Keepout::antenna("ANTENNA_KEEPOUT", rect("-15", "-10", "-9", "10"))
    }

    #[test]
    fn antenna_keepout_forbids_everything_on_every_layer() {
        let ko = antenna_keepout();
        for layer in 0..4 {
            let layer = CopperLayer(layer);
            assert!(ko.applies_to_layer(layer), "applies to {layer}");
            assert!(!ko.permits_track(layer, None));
            assert!(!ko.permits_via(layer, None));
        }
        assert!(ko.rules.forbids_zones());
        assert!(ko.rules.forbids_components());
    }

    #[test]
    fn antenna_keepout_covers_the_expected_area() {
        let ko = antenna_keepout();
        assert!(ko.contains(p("-12", "0")), "inside the area");
        assert!(
            !ko.contains(p("-8.9", "0")),
            "right of the boundary is outside the area"
        );
        assert!(ko.contains(p("-9", "0")), "the boundary itself is included");
        assert_eq!(ko.aabb().width(), mm("6").unwrap());
    }

    #[test]
    fn rf_net_class_can_be_let_through() {
        // Only the feed line is let through into the antenna area
        let ko = antenna_keepout().allowing("RF_50R");
        assert!(ko.permits_track(CopperLayer::TOP, Some("RF_50R")));
        assert!(!ko.permits_track(CopperLayer::TOP, Some("Default")));
        assert!(!ko.permits_track(CopperLayer::TOP, None));
    }

    #[test]
    fn layer_scoped_keepout_only_affects_its_layers() {
        let ko = Keepout::new(
            rect("0", "0", "10", "10"),
            KeepoutScope::Layers {
                layers: vec![CopperLayer(1)],
            },
            KeepoutRules::NO_ROUTING,
        );
        assert!(!ko.permits_track(CopperLayer(1), None), "forbidden on L2");
        assert!(ko.permits_track(CopperLayer(0), None), "L1 is free");
        assert!(
            !ko.rules.forbids_zones(),
            "NO_ROUTING does not forbid zones"
        );
    }

    #[test]
    fn copper_free_rules_imply_all_the_specific_ones() {
        let rules = KeepoutRules {
            no_copper: true,
            ..KeepoutRules::default()
        };
        assert!(rules.forbids_tracks());
        assert!(rules.forbids_vias());
        assert!(rules.forbids_zones());
    }

    #[test]
    fn human_drawn_zones_are_not_refilled() {
        let outline = rect("0", "0", "10", "10");
        let auto = Zone::new(
            outline.clone(),
            vec![CopperLayer(1)],
            mm("0.2").unwrap(),
            mm("0.15").unwrap(),
        )
        .with_provenance(Provenance::generated(Author::ZoneFill));
        assert!(auto.is_refillable());

        // A GND shape drawn by a person determines antenna performance, so it is left alone
        let human = Zone::new(
            outline,
            vec![CopperLayer(1)],
            mm("0.2").unwrap(),
            mm("0.15").unwrap(),
        )
        .with_provenance(Provenance::human());
        assert!(!human.is_refillable());
    }

    #[test]
    fn zone_layer_membership() {
        let zone = Zone::new(
            rect("0", "0", "10", "10"),
            vec![CopperLayer(1), CopperLayer(2)],
            mm("0.2").unwrap(),
            mm("0.15").unwrap(),
        );
        assert!(zone.covers(CopperLayer(1)));
        assert!(zone.covers(CopperLayer(2)));
        assert!(!zone.covers(CopperLayer(0)));
    }

    #[test]
    fn the_fill_is_left_out_of_the_zones_own_json() {
        let mut zone = Zone::new(
            rect("0", "0", "10", "10"),
            vec![CopperLayer(1)],
            mm("0.2").unwrap(),
            mm("0.15").unwrap(),
        );
        zone.filled = Some(vec![Polygon::new(rect("0", "0", "10", "10"))]);
        let json = serde_json::to_string(&zone).unwrap();
        assert!(
            !json.contains("filled"),
            "the fill is stored beside the zone, not in it"
        );
        let back: Zone = serde_json::from_str(&json).unwrap();
        assert!(back.filled.is_none());
    }

    #[test]
    fn zone_round_trips_through_json() {
        let zone = Zone::new(
            rect("-9", "-10", "15", "10"),
            vec![CopperLayer(1), CopperLayer(2)],
            mm("0.2").unwrap(),
            mm("0.15").unwrap(),
        )
        .with_provenance(Provenance::human().with_rationale("Tuned to match the antenna"));
        let back: Zone = serde_json::from_str(&serde_json::to_string(&zone).unwrap()).unwrap();
        assert_eq!(back, zone);
        assert!(!back.is_refillable());
    }

    #[test]
    fn keepout_round_trips_through_json() {
        let ko = antenna_keepout().allowing("RF_50R");
        let back: Keepout = serde_json::from_str(&serde_json::to_string(&ko).unwrap()).unwrap();
        assert_eq!(back, ko);
        assert_eq!(back.name.as_deref(), Some("ANTENNA_KEEPOUT"));
    }
}
