//! The intermediate representation of Gerber.
//!
//! Shared by reading and writing. Gerber's drawing model has only three things:
//! "drag an aperture (the pen tip), place it, or fill an outline".

use copperweft_geom::{Aabb, Point, Polygon};
use copperweft_units::Nm;

/// An aperture (the shape of the pen tip used for drawing): a circle.
///
/// Tracks, vias, the outline and the legend are drawn with round pens; pads are written as
/// filled regions, so no other aperture shape is needed. `%ADD10C,0.250000*%`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Aperture {
    pub diameter: Nm,
}

impl Aperture {
    pub const fn circle(diameter: Nm) -> Self {
        Self { diameter }
    }

    /// The bounding rectangle of the aperture when placed at one point.
    pub fn bounds_at(self, at: Point) -> Aabb {
        let half = self.diameter / 2;
        Aabb::from_corners(
            Point::new(at.x - half, at.y - half),
            Point::new(at.x + half, at.y + half),
        )
    }

    /// The actual shape of the aperture when placed at one point.
    ///
    /// With the bounding rectangle ([`Aperture::bounds_at`]) a round pad swells into a square.
    /// Using the bounding rectangle for clearance checks produces **a large number of violations that do not really exist**,
    /// so always use this one for checks.
    pub fn shape_at(self, at: Point, tolerance: Nm) -> Polygon {
        Polygon::new(copperweft_model::circle_contour(
            at,
            self.diameter / 2,
            tolerance,
        ))
    }
}

/// The drawing polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Polarity {
    /// Adds copper. `%LPD*%`
    #[default]
    Dark,
    /// Removes copper. `%LPC*%`
    Clear,
}

impl Polarity {
    pub const fn code(self) -> &'static str {
        match self {
            Polarity::Dark => "D",
            Polarity::Clear => "C",
        }
    }
}

/// One drawing command.
#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    /// Draws a line by dragging the aperture (`D01`).
    ///
    /// A whole polyline is held as one `Draw`. When written it is
    /// expanded into `D02` (move) + consecutive `D01`s.
    Draw {
        aperture: Aperture,
        points: Vec<Point>,
        polarity: Polarity,
    },
    /// Places the aperture at one point (`D03`). Pads are this.
    Flash {
        aperture: Aperture,
        at: Point,
        polarity: Polarity,
    },
    /// Fills an outline (`G36`/`G37`). Zone areas are this.
    Region {
        polygon: Polygon,
        polarity: Polarity,
    },
}

impl Primitive {
    pub fn polarity(&self) -> Polarity {
        match self {
            Primitive::Draw { polarity, .. }
            | Primitive::Flash { polarity, .. }
            | Primitive::Region { polarity, .. } => *polarity,
        }
    }

    pub fn aperture(&self) -> Option<Aperture> {
        match self {
            Primitive::Draw { aperture, .. } | Primitive::Flash { aperture, .. } => Some(*aperture),
            Primitive::Region { .. } => None,
        }
    }

    pub fn bounds(&self) -> Aabb {
        match self {
            Primitive::Draw {
                aperture, points, ..
            } => points
                .iter()
                .fold(Aabb::EMPTY, |bb, &p| bb.union(aperture.bounds_at(p))),
            Primitive::Flash { aperture, at, .. } => aperture.bounds_at(*at),
            Primitive::Region { polygon, .. } => polygon.aabb(),
        }
    }
}

/// The `%TF.FileFunction%` attribute of Gerber X2.
///
/// With it the fab can tell the role of each layer mechanically, and there are fewer mix-ups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileFunction {
    /// A copper layer. `index` starts at 1; `total` is the total number of copper layers.
    Copper {
        index: u8,
        total: u8,
    },
    SolderMask {
        top: bool,
    },
    SolderPaste {
        top: bool,
    },
    Legend {
        top: bool,
    },
    /// The board outline.
    Profile,
}

impl FileFunction {
    /// The value part of `%TF.FileFunction,...*%`.
    pub fn attribute_value(&self) -> String {
        match self {
            FileFunction::Copper { index, total } => {
                let position = if *index == 1 {
                    "Top"
                } else if index == total {
                    "Bot"
                } else {
                    "Inr"
                };
                format!("Copper,L{index},{position}")
            }
            FileFunction::SolderMask { top } => {
                format!("Soldermask,{}", side_word(*top))
            }
            FileFunction::SolderPaste { top } => {
                format!("Solderpaste,{}", side_word(*top))
            }
            FileFunction::Legend { top } => format!("Legend,{}", side_word(*top)),
            FileFunction::Profile => "Profile,NP".to_owned(),
        }
    }
}

const fn side_word(top: bool) -> &'static str {
    if top { "Top" } else { "Bot" }
}

/// The contents of one Gerber file.
#[derive(Debug, Clone, PartialEq)]
pub struct GerberLayer {
    pub function: FileFunction,
    pub primitives: Vec<Primitive>,
}

impl GerberLayer {
    pub fn new(function: FileFunction) -> Self {
        Self {
            function,
            primitives: Vec::new(),
        }
    }

    pub fn push(&mut self, primitive: Primitive) {
        self.primitives.push(primitive);
    }

    pub fn bounds(&self) -> Aabb {
        self.primitives
            .iter()
            .fold(Aabb::EMPTY, |bb, p| bb.union(p.bounds()))
    }

    /// Returns the apertures in use, without duplicates, in order of appearance.
    pub fn apertures(&self) -> Vec<Aperture> {
        let mut out: Vec<Aperture> = Vec::new();
        for primitive in &self.primitives {
            if let Some(aperture) = primitive.aperture()
                && !out.contains(&aperture)
            {
                out.push(aperture);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    /// Treating a round pad as its bounding rectangle produces a large number of clearance violations that do not really exist.
    #[test]
    fn a_round_pad_is_round_not_square() {
        let aperture = Aperture::circle(copperweft_units::mm("1").unwrap());
        let at = Point::new(
            copperweft_units::mm("5").unwrap(),
            copperweft_units::mm("5").unwrap(),
        );
        let shape = aperture.shape_at(at, copperweft_units::mm("0.005").unwrap());
        let corner = Point::new(
            copperweft_units::mm("5.49").unwrap(),
            copperweft_units::mm("5.49").unwrap(),
        );
        assert!(
            aperture.bounds_at(at).contains(corner),
            "the bounding rectangle contains the corner"
        );
        assert!(
            !shape.contains_point(corner).is_inside_or_boundary(),
            "a corner outside the circle is judged to be copper"
        );
        // The centre and the point directly beside it are of course inside
        assert!(shape.contains_point(at).is_inside_or_boundary());
    }

    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    #[test]
    fn aperture_bounds_are_centred_on_the_flash_point() {
        let a = Aperture::circle(mm("0.8").unwrap());
        let bb = a.bounds_at(p("1", "2"));
        assert_eq!(bb.center(), p("1", "2"));
        assert_eq!(bb.width(), mm("0.8").unwrap());
        assert_eq!(bb.height(), mm("0.8").unwrap());
    }

    #[test]
    fn file_function_values_match_the_spec() {
        assert_eq!(
            FileFunction::Copper { index: 1, total: 4 }.attribute_value(),
            "Copper,L1,Top"
        );
        assert_eq!(
            FileFunction::Copper { index: 2, total: 4 }.attribute_value(),
            "Copper,L2,Inr"
        );
        assert_eq!(
            FileFunction::Copper { index: 4, total: 4 }.attribute_value(),
            "Copper,L4,Bot"
        );
        assert_eq!(
            FileFunction::SolderMask { top: true }.attribute_value(),
            "Soldermask,Top"
        );
        assert_eq!(
            FileFunction::Legend { top: false }.attribute_value(),
            "Legend,Bot"
        );
        assert_eq!(FileFunction::Profile.attribute_value(), "Profile,NP");
    }

    #[test]
    fn two_layer_board_labels_both_sides_correctly() {
        assert_eq!(
            FileFunction::Copper { index: 1, total: 2 }.attribute_value(),
            "Copper,L1,Top"
        );
        assert_eq!(
            FileFunction::Copper { index: 2, total: 2 }.attribute_value(),
            "Copper,L2,Bot"
        );
    }

    #[test]
    fn apertures_are_deduplicated_in_first_use_order() {
        let a = Aperture::circle(mm("0.15").unwrap());
        let b = Aperture::circle(mm("0.6").unwrap());
        let mut layer = GerberLayer::new(FileFunction::Copper { index: 1, total: 4 });
        layer.push(Primitive::Flash {
            aperture: b,
            at: Point::ORIGIN,
            polarity: Polarity::Dark,
        });
        layer.push(Primitive::Draw {
            aperture: a,
            points: vec![Point::ORIGIN, p("1", "0")],
            polarity: Polarity::Dark,
        });
        layer.push(Primitive::Flash {
            aperture: b,
            at: p("2", "0"),
            polarity: Polarity::Dark,
        });

        assert_eq!(
            layer.apertures(),
            vec![b, a],
            "order of appearance, no duplicates"
        );
    }

    #[test]
    fn regions_use_no_aperture() {
        let region = Primitive::Region {
            polygon: copperweft_geom::Polygon::new(copperweft_geom::Contour::from_aabb(
                Aabb::from_corners(p("0", "0"), p("1", "1")),
            )),
            polarity: Polarity::Dark,
        };
        assert_eq!(region.aperture(), None);
        assert_eq!(region.bounds().width(), mm("1").unwrap());
    }

    #[test]
    fn layer_bounds_cover_every_primitive() {
        let mut layer = GerberLayer::new(FileFunction::Profile);
        layer.push(Primitive::Draw {
            aperture: Aperture::circle(mm("0.2").unwrap()),
            points: vec![p("-15", "-10"), p("15", "10")],
            polarity: Polarity::Dark,
        });
        let bb = layer.bounds();
        // Extends outward by half the line width
        assert_eq!(bb.min().x, mm("-15.1").unwrap());
        assert_eq!(bb.max().x, mm("15.1").unwrap());
    }
}
