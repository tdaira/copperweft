//! What is placed and how a placement is scored (DESIGN.md, "Placement").

use copperweft_geom::{Aabb, Point, Vec2};
use copperweft_model::{ComponentId, NetId, Side};
use copperweft_units::{Angle, Nm};

/// The orientation of a component. **Only steps of 90°** are allowed.
///
/// Allowing arbitrary angles would round the pad coordinates and break the
/// exactness of integer coordinates. In assembly, too, anything other than
/// steps of 90° is hardly ever used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub enum Orientation {
    #[default]
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Orientation {
    pub const ALL: [Orientation; 4] = [
        Orientation::Deg0,
        Orientation::Deg90,
        Orientation::Deg180,
        Orientation::Deg270,
    ];

    pub const fn angle(self) -> Angle {
        match self {
            Orientation::Deg0 => Angle::ZERO,
            Orientation::Deg90 => Angle::DEG_90,
            Orientation::Deg180 => Angle::DEG_180,
            Orientation::Deg270 => Angle::DEG_270,
        }
    }

    /// Rotates a displacement. The steps are 90°, so **no rounding happens**.
    pub const fn rotate(self, v: Vec2) -> Vec2 {
        match self {
            Orientation::Deg0 => v,
            Orientation::Deg90 => Vec2::new(Nm::new(-v.y.as_nm()), v.x),
            Orientation::Deg180 => Vec2::new(Nm::new(-v.x.as_nm()), Nm::new(-v.y.as_nm())),
            Orientation::Deg270 => Vec2::new(v.y, Nm::new(-v.x.as_nm())),
        }
    }

    pub const fn quarter_turns(self) -> u8 {
        match self {
            Orientation::Deg0 => 0,
            Orientation::Deg90 => 1,
            Orientation::Deg180 => 2,
            Orientation::Deg270 => 3,
        }
    }

    pub const fn from_quarter_turns(turns: u8) -> Self {
        match turns % 4 {
            0 => Orientation::Deg0,
            1 => Orientation::Deg90,
            2 => Orientation::Deg180,
            _ => Orientation::Deg270,
        }
    }
}

/// One pin of a component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    /// Displacement from the component origin (at orientation 0°).
    pub offset: Vec2,
    pub net: NetId,
}

impl Pin {
    pub const fn new(offset: Vec2, net: NetId) -> Self {
        Self { offset, net }
    }
}

/// A component to place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub id: ComponentId,
    /// The courtyard (the area the component occupies). Orientation 0°,
    /// centred on the origin.
    pub courtyard: Aabb,
    pub pins: Vec<Pin>,
    /// What it takes up on the **other** face of the board: the lands of pins
    /// that go through it, each by itself (as the courtyard is given:
    /// orientation 0°, around the origin). Empty when nothing comes through.
    pub far_side: Vec<Aabb>,
}

impl Part {
    pub fn new(id: ComponentId, courtyard: Aabb, pins: Vec<Pin>) -> Self {
        Self {
            id,
            courtyard,
            pins,
            far_side: Vec::new(),
        }
    }

    /// A component with copper on the other face: pins through the board.
    /// **There it takes up those lands only** — its body is on its own face,
    /// and between two pins the other face is free board. The lands are
    /// expected to lie inside the courtyard.
    #[must_use]
    pub fn through_board(mut self, lands: impl IntoIterator<Item = Aabb>) -> Self {
        self.far_side = lands.into_iter().collect();
        self
    }
}

/// Where one component is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub at: Point,
    pub orientation: Orientation,
    pub side: Side,
    /// A placement a person decided. **The machine does not move it**
    /// (DESIGN.md, "Provenance and connectivity ownership").
    pub locked: bool,
}

impl Placement {
    pub const fn new(at: Point, orientation: Orientation, side: Side) -> Self {
        Self {
            at,
            orientation,
            side,
            locked: false,
        }
    }

    pub const fn locked(mut self) -> Self {
        self.locked = true;
        self
    }

    /// The actual coordinates of a pin.
    pub fn pin_at(&self, pin: &Pin) -> Point {
        let rotated = self.orientation.rotate(pin.offset);
        // On the bottom side x is mirrored (because the board is turned over)
        let placed = match self.side {
            Side::Top => rotated,
            Side::Bottom => Vec2::new(Nm::new(-rotated.x.as_nm()), rotated.y),
        };
        Point::new(self.at.x + placed.x, self.at.y + placed.y)
    }

    /// The actual position of the courtyard.
    pub fn courtyard_at(&self, courtyard: Aabb) -> Aabb {
        let corners = [
            Vec2::new(courtyard.min().x, courtyard.min().y),
            Vec2::new(courtyard.max().x, courtyard.min().y),
            Vec2::new(courtyard.max().x, courtyard.max().y),
            Vec2::new(courtyard.min().x, courtyard.max().y),
        ];
        let mut placed = Aabb::EMPTY;
        for corner in corners {
            let rotated = self.orientation.rotate(corner);
            let mirrored = match self.side {
                Side::Top => rotated,
                Side::Bottom => Vec2::new(Nm::new(-rotated.x.as_nm()), rotated.y),
            };
            placed = placed.union(Aabb::from_corners(
                Point::new(self.at.x + mirrored.x, self.at.y + mirrored.y),
                Point::new(self.at.x + mirrored.x, self.at.y + mirrored.y),
            ));
        }
        placed
    }
}

/// Where two components are in each other's way: the rectangle of each that
/// cuts deepest into the other's, on a face of the board both stand on.
/// `None` when neither is in the other's way.
///
/// On the same face that is the two courtyards. On opposite faces a component
/// meets only what the other has on its far side ([`Part::far_side`]): a
/// battery holder on the back lies under the circuit on the front, but not
/// under the pins of a header that come through. `margin` is added around
/// every rectangle.
pub fn clash(
    first: (&Part, &Placement),
    second: (&Part, &Placement),
    margin: Nm,
) -> Option<(Aabb, Aabb)> {
    let around = |(part, at): (&Part, &Placement)| at.courtyard_at(part.courtyard).inflated(margin);
    let (box_first, box_second) = (around(first), around(second));
    if overlap_depth(box_first, box_second).is_zero() {
        return None;
    }
    if first.1.side == second.1.side {
        return Some((box_first, box_second));
    }
    let land = |at: &Placement, land: &Aabb| at.courtyard_at(*land).inflated(margin);
    let of_first = first
        .0
        .far_side
        .iter()
        .map(|l| (land(first.1, l), box_second));
    let of_second = second
        .0
        .far_side
        .iter()
        .map(|l| (box_first, land(second.1, l)));
    let pairs = of_first.chain(of_second);
    let mut deepest: Option<(Nm, Aabb, Aabb)> = None;
    for (mine, theirs) in pairs {
        let depth = overlap_depth(mine, theirs);
        if !depth.is_zero() && deepest.is_none_or(|(most, _, _)| depth > most) {
            deepest = Some((depth, mine, theirs));
        }
    }
    deepest.map(|(_, mine, theirs)| (mine, theirs))
}

/// How deep two rectangles cut into each other: the smallest move needed to
/// separate them.
///
/// 0 if they do not overlap. It is measured as a **distance**, not an area, so
/// it has the same unit as the wirelength (HPWL) and can be added to it
/// directly when scoring.
pub fn overlap_depth(a: Aabb, b: Aabb) -> Nm {
    let dx = a.max().x.min(b.max().x) - a.min().x.max(b.min().x);
    let dy = a.max().y.min(b.max().y) - a.min().y.max(b.min().y);
    if dx.as_nm() <= 0 || dy.as_nm() <= 0 {
        return Nm::ZERO;
    }
    dx.min(dy)
}

/// The half-perimeter wirelength (HPWL) of a net. The standard estimate of
/// track length.
///
/// The width + height of the smallest rectangle that encloses the pins. It is
/// a good lower bound on the real track length, and the industry uses it
/// widely to measure how good a placement is.
pub fn net_hpwl(pins: impl IntoIterator<Item = Point>) -> Nm {
    let mut bounds = Aabb::EMPTY;
    let mut any = false;
    for pin in pins {
        bounds = bounds.union(Aabb::from_corners(pin, pin));
        any = true;
    }
    if !any {
        return Nm::ZERO;
    }
    bounds.width() + bounds.height()
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Component, Footprint, Net, Netlist, Store};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn v(x: &str, y: &str) -> Vec2 {
        Vec2::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn a_net() -> NetId {
        let mut netlist = Netlist::default();
        netlist.add(Net::new("N1"))
    }

    fn a_component() -> ComponentId {
        let mut store: Store<Component> = Store::default();
        let mut footprints: Store<Footprint> = Store::default();
        let footprint = footprints.insert(Footprint::new("R0402"));
        store.insert(Component::new("R1", footprint, Point::ORIGIN))
    }

    #[test]
    fn a_quarter_turn_is_exact() {
        let offset = v("1.27", "0.635");
        assert_eq!(Orientation::Deg90.rotate(offset), v("-0.635", "1.27"));
        assert_eq!(Orientation::Deg180.rotate(offset), v("-1.27", "-0.635"));
        assert_eq!(Orientation::Deg270.rotate(offset), v("0.635", "-1.27"));
        // Four turns bring it back to where it started: proof that no rounding crept in.
        let mut turned = offset;
        for _ in 0..4 {
            turned = Orientation::Deg90.rotate(turned);
        }
        assert_eq!(turned, offset);
    }

    #[test]
    fn a_pin_follows_its_part() {
        let pin = Pin::new(v("1", "0"), a_net());
        let placement = Placement::new(p("10", "10"), Orientation::Deg0, Side::Top);
        assert_eq!(placement.pin_at(&pin), p("11", "10"));

        let turned = Placement::new(p("10", "10"), Orientation::Deg90, Side::Top);
        assert_eq!(turned.pin_at(&pin), p("10", "11"));
    }

    /// A component on the bottom side has x mirrored, because the board is
    /// looked at turned over.
    #[test]
    fn the_bottom_side_mirrors_x() {
        let pin = Pin::new(v("1", "2"), a_net());
        let bottom = Placement::new(p("10", "10"), Orientation::Deg0, Side::Bottom);
        assert_eq!(bottom.pin_at(&pin), p("9", "12"));
    }

    #[test]
    fn a_courtyard_follows_rotation() {
        let courtyard = Aabb::from_corners(p("-1", "-0.5"), p("1", "0.5"));
        let flat = Placement::new(p("5", "5"), Orientation::Deg0, Side::Top);
        assert_eq!(
            flat.courtyard_at(courtyard),
            Aabb::from_corners(p("4", "4.5"), p("6", "5.5"))
        );
        let upright = Placement::new(p("5", "5"), Orientation::Deg90, Side::Top);
        assert_eq!(
            upright.courtyard_at(courtyard),
            Aabb::from_corners(p("4.5", "4"), p("5.5", "6"))
        );
    }

    #[test]
    fn overlap_is_measured_as_the_shortest_way_apart() {
        let a = Aabb::from_corners(p("0", "0"), p("10", "2"));
        let b = Aabb::from_corners(p("8", "1"), p("18", "3"));
        // They cut in 2mm horizontally and 1mm vertically → moving 1mm separates them
        assert_eq!(overlap_depth(a, b), mm("1").unwrap());
        assert_eq!(overlap_depth(b, a), mm("1").unwrap());
    }

    #[test]
    fn touching_rectangles_do_not_overlap() {
        let a = Aabb::from_corners(p("0", "0"), p("10", "2"));
        let b = Aabb::from_corners(p("10", "0"), p("20", "2"));
        assert_eq!(overlap_depth(a, b), Nm::ZERO);
    }

    #[test]
    fn hpwl_is_the_half_perimeter_of_the_pin_box() {
        let pins = [p("0", "0"), p("3", "4"), p("1", "1")];
        assert_eq!(net_hpwl(pins), mm("7").unwrap());
    }

    #[test]
    fn a_single_pin_net_costs_nothing() {
        assert_eq!(net_hpwl([p("5", "5")]), Nm::ZERO);
        assert_eq!(net_hpwl([]), Nm::ZERO);
    }

    #[test]
    fn a_locked_placement_says_so() {
        let placement = Placement::new(p("0", "0"), Orientation::Deg0, Side::Top).locked();
        assert!(placement.locked);
        assert!(!Placement::new(p("0", "0"), Orientation::Deg0, Side::Top).locked);
    }

    #[test]
    fn quarter_turns_round_trip() {
        for orientation in Orientation::ALL {
            assert_eq!(
                Orientation::from_quarter_turns(orientation.quarter_turns()),
                orientation
            );
        }
        assert_eq!(Orientation::from_quarter_turns(4), Orientation::Deg0);
    }

    #[test]
    fn a_part_carries_its_pins() {
        let part = Part::new(
            a_component(),
            Aabb::from_corners(p("-1", "-0.5"), p("1", "0.5")),
            vec![Pin::new(v("-0.5", "0"), a_net())],
        );
        assert_eq!(part.pins.len(), 1);
    }
}
