//! Pads and their shapes.
//!
//! Gerber apertures, DRC clearance checks, cutouts in zone fills and the
//! matching against the netlist all start from here.

use copperweft_geom::{Aabb, Contour, Point, Transform};
use copperweft_units::{Angle, Nm};
use serde::{Deserialize, Serialize};

use crate::stackup::{CopperLayer, Side, Stackup};

/// The default tolerance when approximating an arc with a polyline.
pub const DEFAULT_ARC_TOLERANCE: Nm = Nm::new(1_000);

/// The planar shape of a pad.
///
/// It can express every shape a standard Gerber aperture has.
/// For example, `%ADD10R,0.600000X0.400000*%` is [`PadShape::Rect`] and
/// `%ADD11C,1.000000*%` is [`PadShape::Circle`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum PadShape {
    Circle {
        diameter: Nm,
    },
    Rect {
        width: Nm,
        height: Nm,
    },
    /// A rounded rectangle. `radius` is the corner radius.
    RoundRect {
        width: Nm,
        height: Nm,
        radius: Nm,
    },
    /// An oval (both ends are semicircles). The short side is the diameter of the semicircles.
    Oval {
        width: Nm,
        height: Nm,
    },
    /// An arbitrary shape. Used for split thermal pads and antenna feeds.
    Custom {
        outline: Contour,
    },
}

impl PadShape {
    /// The bounding rectangle before rotation, centred on the origin.
    pub fn bounds(&self) -> Aabb {
        let (w, h) = match self {
            PadShape::Circle { diameter } => (*diameter, *diameter),
            PadShape::Rect { width, height }
            | PadShape::RoundRect { width, height, .. }
            | PadShape::Oval { width, height } => (*width, *height),
            PadShape::Custom { outline } => return outline.aabb(),
        };
        Aabb::from_corners(Point::new(-(w / 2), -(h / 2)), Point::new(w / 2, h / 2))
    }

    /// The outline before rotation, centred on the origin. Arcs are approximated by a polyline within `tolerance`.
    pub fn outline(&self, tolerance: Nm) -> Contour {
        match self {
            PadShape::Circle { diameter } => {
                circle_contour(Point::ORIGIN, *diameter / 2, tolerance)
            }
            PadShape::Rect { width, height } => Contour::from_aabb(Aabb::from_corners(
                Point::new(-(*width / 2), -(*height / 2)),
                Point::new(*width / 2, *height / 2),
            )),
            PadShape::RoundRect {
                width,
                height,
                radius,
            } => rounded_rect_contour(*width, *height, *radius, tolerance),
            PadShape::Oval { width, height } => {
                let radius = (*width).min(*height) / 2;
                rounded_rect_contour(*width, *height, radius, tolerance)
            }
            PadShape::Custom { outline } => outline.clone(),
        }
    }
}

/// Builds the outline of a circle from its centre and radius.
///
/// The number of segments is decided from the tolerance. For radius `r` and tolerance `t`,
/// the maximum deviation (sagitta) of a regular n-gon is `r(1 - cos(π/n))`, so the
/// smallest `n` for which this is at most `t` is chosen.
pub fn circle_contour(center: Point, radius: Nm, tolerance: Nm) -> Contour {
    let segments = circle_segments(radius, tolerance);
    let r = radius.to_f64(copperweft_units::Unit::Nm);
    let cx = center.x.to_f64(copperweft_units::Unit::Nm);
    let cy = center.y.to_f64(copperweft_units::Unit::Nm);
    Contour::from_points((0..segments).map(|i| {
        #[allow(clippy::cast_precision_loss)]
        let theta = core::f64::consts::TAU * (i as f64) / (segments as f64);
        Point::from_nm(
            round_f64(cx + r * theta.cos()),
            round_f64(cy + r * theta.sin()),
        )
    }))
}

fn circle_segments(radius: Nm, tolerance: Nm) -> u32 {
    const MIN: u32 = 8;
    const MAX: u32 = 512;
    if radius.as_nm() <= 0 || tolerance.as_nm() <= 0 {
        return MIN;
    }
    let r = radius.to_f64(copperweft_units::Unit::Nm);
    let t = tolerance.to_f64(copperweft_units::Unit::Nm);
    if t >= r {
        return MIN;
    }
    // r(1 - cos(π/n)) <= t  ⟺  n >= π / arccos(1 - t/r)
    let n = core::f64::consts::PI / (1.0 - t / r).acos();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = n.ceil() as u32;
    n.clamp(MIN, MAX)
}

fn rounded_rect_contour(width: Nm, height: Nm, radius: Nm, tolerance: Nm) -> Contour {
    let max_radius = width.min(height) / 2;
    let r = radius.min(max_radius);
    if r.as_nm() <= 0 {
        return Contour::from_aabb(Aabb::from_corners(
            Point::new(-(width / 2), -(height / 2)),
            Point::new(width / 2, height / 2),
        ));
    }

    // Go counter-clockwise round the corner centres (the 4 corners of the rectangle inset by r)
    let ix = width / 2 - r;
    let iy = height / 2 - r;
    let corners = [
        (Point::new(ix, iy), 0.0),                                 // top right
        (Point::new(-ix, iy), core::f64::consts::FRAC_PI_2),       // top left
        (Point::new(-ix, -iy), core::f64::consts::PI),             // bottom left
        (Point::new(ix, -iy), 3.0 * core::f64::consts::FRAC_PI_2), // bottom right
    ];

    let per_corner = circle_segments(r, tolerance).div_ceil(4).max(2);
    let radius_f = r.to_f64(copperweft_units::Unit::Nm);
    let mut points = Vec::with_capacity((per_corner as usize + 1) * 4);

    for (center, start) in corners {
        let cx = center.x.to_f64(copperweft_units::Unit::Nm);
        let cy = center.y.to_f64(copperweft_units::Unit::Nm);
        for i in 0..=per_corner {
            #[allow(clippy::cast_precision_loss)]
            let t = (i as f64) / (per_corner as f64);
            let theta = start + core::f64::consts::FRAC_PI_2 * t;
            points.push(Point::from_nm(
                round_f64(cx + radius_f * theta.cos()),
                round_f64(cy + radius_f * theta.sin()),
            ));
        }
    }
    // Drop consecutive duplicate points (they occur when corners touch)
    points.dedup();
    Contour::from_points(points)
}

fn round_f64(v: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    {
        v.round() as i64
    }
}

/// How a pad is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PadKind {
    /// Surface mount. Exists only on the copper layer of one side.
    Smd,
    /// Plated through hole. Exists on all copper layers and connects them electrically.
    ThroughHole { drill: Nm },
    /// Non-plated hole. Mounting holes and the like. Has no electrical connection.
    NonPlated { drill: Nm },
}

impl PadKind {
    pub const fn drill(self) -> Option<Nm> {
        match self {
            PadKind::Smd => None,
            PadKind::ThroughHole { drill } | PadKind::NonPlated { drill } => Some(drill),
        }
    }

    /// Whether it has an electrical connection. A non-plated hole belongs to no net.
    pub const fn is_connectable(self) -> bool {
        !matches!(self, PadKind::NonPlated { .. })
    }
}

/// One pad within a footprint. Coordinates are in the footprint's local system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pad {
    /// The pad name. Matched against `PinRef::pad` in the netlist.
    pub name: String,
    pub kind: PadKind,
    /// Full oval drill dimensions in pad-local axes. The drill diameter is the tool width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<(Nm, Nm)>,
    pub shape: PadShape,
    /// The position relative to the footprint origin.
    pub at: Point,
    /// The pad's own rotation.
    #[serde(default, skip_serializing_if = "is_zero_angle")]
    pub rotation: Angle,
    /// The side an SMD pad sits on. It flips if the footprint is placed on the bottom side.
    #[serde(default)]
    pub side: Side,
    /// How much the solder mask opening is expanded. Negative shrinks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_expansion: Option<Nm>,
    /// How much the paste stencil opening is expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste_expansion: Option<Nm>,
    /// Relative stencil allowance per edge, in millionths of each local dimension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste_ratio_ppm: Option<i32>,
    /// Covered copper, with no opening in the solder mask.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_mask: bool,
    /// No stencil opening, even on a populated component.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_paste: bool,
    /// The project explicitly overrides library mask and stencil settings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_openings: bool,
    /// Copper centre relative to the drill anchor, before pad rotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape_offset: Option<Point>,
    /// Local lower bound for copper clearance, in addition to board rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance: Option<Nm>,
    /// Connection to a same-net pour, overriding the zone default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone_connection: Option<crate::PadConnection>,
}

fn is_zero_angle(a: &Angle) -> bool {
    *a == Angle::ZERO
}

impl Pad {
    /// Default expansion of each solder mask aperture in fabrication output.
    pub const DEFAULT_MASK_EXPANSION: Nm = Nm::new(50_000);

    /// Whether the pads differ only in stencil or mask settings.
    pub fn same_copper(&self, other: &Self) -> bool {
        let mut pad = self.clone();
        pad.local_openings = other.local_openings;
        pad.no_paste = other.no_paste;
        pad.no_mask = other.no_mask;
        pad.mask_expansion = other.mask_expansion;
        pad.paste_expansion = other.paste_expansion;
        pad == *other
    }

    pub fn mask_margin(&self) -> Option<Nm> {
        (!self.no_mask).then_some(self.mask_expansion.unwrap_or(Self::DEFAULT_MASK_EXPANSION))
    }

    pub fn smd(name: impl Into<String>, shape: PadShape, at: Point) -> Self {
        Self {
            name: name.into(),
            kind: PadKind::Smd,
            shape,
            at,
            rotation: Angle::ZERO,
            side: Side::Top,
            mask_expansion: None,
            paste_expansion: None,
            paste_ratio_ppm: None,
            no_mask: false,
            no_paste: false,
            local_openings: false,
            slot: None,
            shape_offset: None,
            clearance: None,
            zone_connection: None,
        }
    }

    pub fn through_hole(name: impl Into<String>, shape: PadShape, at: Point, drill: Nm) -> Self {
        Self {
            name: name.into(),
            kind: PadKind::ThroughHole { drill },
            shape,
            at,
            rotation: Angle::ZERO,
            side: Side::Top,
            mask_expansion: None,
            paste_expansion: None,
            paste_ratio_ppm: None,
            no_mask: false,
            no_paste: false,
            local_openings: false,
            slot: None,
            shape_offset: None,
            clearance: None,
            zone_connection: None,
        }
    }

    pub fn with_rotation(mut self, rotation: Angle) -> Self {
        self.rotation = rotation;
        self
    }

    /// The pad's own transform within the footprint.
    pub fn local_transform(&self) -> Transform {
        let placement = Transform::placement(self.at, self.rotation, copperweft_geom::Mirror::None);
        self.shape_offset.map_or(placement, |point| {
            Transform::translate(point.to_vec()).then(placement)
        })
    }

    /// Tool travel between semicircle centres, independent of copper offset.
    pub fn slot_axis(&self, placement: Transform) -> Option<copperweft_geom::Segment> {
        let (w, h) = self.slot?;
        let x = (w - w.min(h)) / 2;
        let y = (h - w.min(h)) / 2;
        let tr = Transform::placement(self.at, self.rotation, copperweft_geom::Mirror::None)
            .then(placement);
        Some(copperweft_geom::Segment::new(
            tr.apply(Point::new(-x, -y)),
            tr.apply(Point::new(x, y)),
        ))
    }

    pub fn slot_outline(&self, placement: Transform, tolerance: Nm) -> Option<Contour> {
        let (width, height) = self.slot?;
        let tr = Transform::placement(self.at, self.rotation, copperweft_geom::Mirror::None)
            .then(placement);
        Some(
            PadShape::Oval { width, height }
                .outline(tolerance)
                .transformed(tr),
        )
    }

    /// Electrical anchor with the local copper offset. Drill coordinates remain at `at`.
    pub fn copper_center(&self, placement: Transform) -> Point {
        self.local_transform().then(placement).apply(Point::ORIGIN)
    }

    /// The outline in board coordinates. `placement` is the footprint's placement transform.
    pub fn outline_in_board(&self, placement: Transform, tolerance: Nm) -> Contour {
        self.shape
            .outline(tolerance)
            .transformed(self.local_transform().then(placement))
    }

    /// Apply the KiCad stencil ratio separately on each local axis before placement.
    pub fn paste_outline(&self, placement: Transform, tolerance: Nm) -> Contour {
        let Some(ratio) = self.paste_ratio_ppm else {
            return self.outline_in_board(placement, tolerance);
        };
        let scale = |v: Nm| {
            let delta = i128::from(v.as_nm()) * i128::from(ratio);
            let rounded = (delta + delta.signum() * 500_000) / 1_000_000;
            Nm::new(
                i64::try_from(i128::from(v.as_nm()) + 2 * rounded)
                    .expect("stencil dimension in range"),
            )
        };
        let shape = match self.shape {
            PadShape::Rect { width, height } => PadShape::Rect {
                width: scale(width),
                height: scale(height),
            },
            PadShape::Oval { width, height } => PadShape::Oval {
                width: scale(width),
                height: scale(height),
            },
            PadShape::RoundRect {
                width,
                height,
                radius,
            } => PadShape::RoundRect {
                width: scale(width),
                height: scale(height),
                radius: scale(radius),
            },
            PadShape::Circle { diameter } => PadShape::Circle {
                diameter: scale(diameter),
            },
            PadShape::Custom { ref outline } => PadShape::Custom {
                outline: Contour::new(
                    outline
                        .points()
                        .iter()
                        .map(|p| Point::new(scale(p.x), scale(p.y)))
                        .collect::<Vec<_>>(),
                ),
            },
        };
        shape
            .outline(tolerance)
            .transformed(self.local_transform().then(placement))
    }

    /// The bounding rectangle in board coordinates.
    pub fn bounds_in_board(&self, placement: Transform) -> Aabb {
        self.local_transform()
            .then(placement)
            .apply_aabb(self.shape.bounds())
    }

    /// Layers on which routing, fills and clearance checks must avoid the pad.
    /// A mechanical hole cuts through every layer but carries no copper.
    pub fn obstacle_layers(&self, stackup: &Stackup, side: Side) -> Vec<CopperLayer> {
        if self.kind.drill().is_some() {
            stackup.copper_layers().collect()
        } else {
            self.copper_layers(stackup, side)
        }
    }

    /// The copper layers this pad exists on.
    ///
    /// SMD is on the one layer of the mounting side only, through hole is on all layers. A non-plated hole has copper on no layer.
    pub fn copper_layers(&self, stackup: &Stackup, side: Side) -> Vec<CopperLayer> {
        match self.kind {
            PadKind::Smd => vec![stackup.copper_for_side(effective_side(self.side, side))],
            PadKind::ThroughHole { .. } => stackup.copper_layers().collect(),
            PadKind::NonPlated { .. } => Vec::new(),
        }
    }
}

/// If the footprint is placed on the bottom side, the pad's side flips too.
fn effective_side(pad_side: Side, footprint_side: Side) -> Side {
    match footprint_side {
        Side::Top => pad_side,
        Side::Bottom => pad_side.flipped(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::{Containment, Mirror};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn four_layer() -> Stackup {
        use crate::stackup::{CopperLayerDef, DielectricDef, SurfaceFinish};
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
    fn rect_pad_matches_the_gerber_aperture() {
        // %ADD10R,0.600000X0.400000*%
        let shape = PadShape::Rect {
            width: mm("0.6").unwrap(),
            height: mm("0.4").unwrap(),
        };
        let bb = shape.bounds();
        assert_eq!(bb.width(), mm("0.6").unwrap());
        assert_eq!(bb.height(), mm("0.4").unwrap());

        let outline = shape.outline(DEFAULT_ARC_TOLERANCE);
        assert_eq!(outline.len(), 4);
        assert!(outline.is_ccw());
    }

    #[test]
    fn circle_pad_matches_the_gerber_aperture() {
        // %ADD11C,1.000000*%
        let shape = PadShape::Circle {
            diameter: mm("1").unwrap(),
        };
        assert_eq!(shape.bounds().width(), mm("1").unwrap());
        let outline = shape.outline(DEFAULT_ARC_TOLERANCE);
        assert!(outline.is_valid());
        assert!(outline.is_ccw(), "generated counter-clockwise");
    }

    #[test]
    fn circle_approximation_respects_the_tolerance() {
        let radius = mm("0.5").unwrap();
        let tolerance = Nm::new(1_000); // 1µm
        let outline = circle_contour(Point::ORIGIN, radius, tolerance);

        // The approximating polygon stays inside the true circle, and the deviation is within tolerance
        for point in outline.points() {
            let d = Point::ORIGIN.distance(*point);
            assert!(d <= radius, "a vertex is outside the circle");
            assert!(
                radius - d <= Nm::new(2),
                "the vertices should be on the circumference"
            );
        }
        // The midpoint of an edge is the furthest inside. Check that the deviation there is within tolerance.
        let edge = outline.edges().next().expect("there is an edge");
        let sagitta = radius - Point::ORIGIN.distance(edge.midpoint());
        assert!(
            sagitta <= tolerance,
            "the sagitta {sagitta} exceeded the tolerance"
        );
    }

    #[test]
    fn tighter_tolerance_gives_more_segments() {
        let radius = mm("0.5").unwrap();
        let coarse = circle_contour(Point::ORIGIN, radius, Nm::new(10_000)).len();
        let fine = circle_contour(Point::ORIGIN, radius, Nm::new(100)).len();
        assert!(
            fine > coarse,
            "a finer tolerance gives more vertices: {fine} vs {coarse}"
        );
        assert!(coarse >= 8, "at least an octagon is kept");
    }

    #[test]
    fn rounded_rect_stays_within_its_bounds() {
        let shape = PadShape::RoundRect {
            width: mm("1.0").unwrap(),
            height: mm("0.6").unwrap(),
            radius: mm("0.15").unwrap(),
        };
        let outline = shape.outline(DEFAULT_ARC_TOLERANCE);
        let bb = outline.aabb();
        assert!(bb.width() <= mm("1.0").unwrap());
        assert!(bb.height() <= mm("0.6").unwrap());
        assert!(outline.is_ccw());
        // The corners are rounded, so the area is smaller than the rectangle
        let rect_area =
            2 * i128::from(mm("1.0").unwrap().as_nm()) * i128::from(mm("0.6").unwrap().as_nm());
        assert!(outline.signed_area_2x() < rect_area);
    }

    #[test]
    fn oval_pad_is_a_fully_rounded_rect() {
        let shape = PadShape::Oval {
            width: mm("1.0").unwrap(),
            height: mm("0.5").unwrap(),
        };
        let outline = shape.outline(DEFAULT_ARC_TOLERANCE);
        // It is rounded to the full short side, so both ends are semicircles
        assert_eq!(outline.aabb().height(), mm("0.5").unwrap());
        assert!(outline.contains_point(Point::ORIGIN) == Containment::Inside);
    }

    #[test]
    fn radius_larger_than_half_the_short_side_is_clamped() {
        let shape = PadShape::RoundRect {
            width: mm("1.0").unwrap(),
            height: mm("0.5").unwrap(),
            radius: mm("5").unwrap(), // obviously too large
        };
        let outline = shape.outline(DEFAULT_ARC_TOLERANCE);
        assert_eq!(
            outline.aabb().height(),
            mm("0.5").unwrap(),
            "does not overflow"
        );
    }

    #[test]
    fn zero_radius_rounded_rect_is_a_plain_rect() {
        let shape = PadShape::RoundRect {
            width: mm("1.0").unwrap(),
            height: mm("0.6").unwrap(),
            radius: Nm::ZERO,
        };
        assert_eq!(shape.outline(DEFAULT_ARC_TOLERANCE).len(), 4);
    }

    #[test]
    fn pad_outline_follows_the_component_placement() {
        // A capacitor placed at (2.5, -4) rotated 90°
        let pad = Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.5").unwrap(),
                height: mm("0.6").unwrap(),
            },
            p("-0.5", "0"),
        );
        let placement = Transform::placement(p("2.5", "-4"), Angle::DEG_90, Mirror::None);
        let bb = pad.bounds_in_board(placement);

        // The 90° rotation moves the pad to the lower side of the component centre
        assert_eq!(bb.center(), p("2.5", "-4.5"));
        // The rotation swaps width and height
        assert_eq!(bb.width(), mm("0.6").unwrap());
        assert_eq!(bb.height(), mm("0.5").unwrap());
    }

    #[test]
    fn pad_outline_round_trips_through_the_placement() {
        let pad = Pad::smd(
            "1",
            PadShape::Rect {
                width: mm("0.6").unwrap(),
                height: mm("0.4").unwrap(),
            },
            p("0.3", "0.1"),
        );
        for deg in [0, 90, 180, 270] {
            let placement = Transform::placement(p("5", "-3"), Angle::from_deg(deg), Mirror::None);
            let in_board = pad.outline_in_board(placement, DEFAULT_ARC_TOLERANCE);
            let back = in_board.transformed(placement.inverse());
            assert_eq!(
                back,
                pad.shape
                    .outline(DEFAULT_ARC_TOLERANCE)
                    .transformed(pad.local_transform()),
                "does not round-trip at rot{deg}"
            );
        }
    }

    #[test]
    fn smd_pads_live_on_one_layer_through_holes_on_all() {
        let stackup = four_layer();
        let smd = Pad::smd(
            "1",
            PadShape::Circle {
                diameter: mm("0.5").unwrap(),
            },
            Point::ORIGIN,
        );
        let tht = Pad::through_hole(
            "1",
            PadShape::Circle {
                diameter: mm("1.6").unwrap(),
            },
            Point::ORIGIN,
            mm("0.8").unwrap(),
        );

        assert_eq!(smd.copper_layers(&stackup, Side::Top), vec![CopperLayer(0)]);
        assert_eq!(
            smd.copper_layers(&stackup, Side::Bottom),
            vec![CopperLayer(3)],
            "mounted on the bottom side, it ends up on the bottom copper layer"
        );
        assert_eq!(tht.copper_layers(&stackup, Side::Top).len(), 4);
    }

    #[test]
    fn non_plated_holes_carry_no_copper_and_no_net() {
        let npth = Pad {
            kind: PadKind::NonPlated {
                drill: mm("2.2").unwrap(),
            },
            ..Pad::smd(
                "MH1",
                PadShape::Circle {
                    diameter: mm("2.2").unwrap(),
                },
                Point::ORIGIN,
            )
        };
        assert!(npth.copper_layers(&four_layer(), Side::Top).is_empty());
        assert_eq!(npth.obstacle_layers(&four_layer(), Side::Bottom).len(), 4);
        assert!(!npth.kind.is_connectable());
        assert_eq!(npth.kind.drill(), Some(mm("2.2").unwrap()));
    }

    #[test]
    fn pad_round_trips_through_json() {
        let pad = Pad::through_hole(
            "2",
            PadShape::RoundRect {
                width: mm("1.6").unwrap(),
                height: mm("1.6").unwrap(),
                radius: mm("0.2").unwrap(),
            },
            p("1.5", "-0.5"),
            mm("0.8").unwrap(),
        )
        .with_rotation(Angle::DEG_90);
        let json = serde_json::to_string(&pad).expect("serialize");
        let back: Pad = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, pad);
        // Lengths are stored in a form a person can read
        assert!(json.contains("0.8mm"), "{json}");
    }
}
