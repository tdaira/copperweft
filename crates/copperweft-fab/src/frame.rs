//! The coordinate system of the fabrication files (DESIGN.md, "Fabrication output").
//!
//! # Why this has to live in one place
//!
//! **A fab overlays the placement file on the Gerbers.** A component's X/Y in the
//! placement file therefore has to be measured from the same point, along the same
//! axes, as the copper and the holes written by the same export.
//!
//! If each writer chose its own origin (the placement file relative to [`Board::origin`],
//! say, and the Gerbers in board coordinates), the files would agree only on a board whose
//! origin happens to be its (0, 0); on any other, every component would be offset from its
//! own pads by the distance between the two.
//!
//! [`OutputFrame`] is the one definition. Everything [`crate::export::package`] writes
//! that carries a position goes through it.

use copperweft_geom::{Point, Transform, Vec2};
use copperweft_model::Board;

use crate::excellon::DrillFile;
use crate::gerber::{GerberLayer, Primitive};

/// Maps board coordinates to the coordinates written to the files.
///
/// **A translation only.** The axes are the board's (+x right, +y up, seen from the
/// top), in every file and for both sides: the bottom layers are not mirrored, and
/// neither are the positions of the components on the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputFrame {
    origin: Point,
}

impl OutputFrame {
    /// The frame the board asks for ([`Board::origin`], chosen by its origin mode).
    pub fn of(board: &Board) -> Self {
        Self {
            origin: board.origin(),
        }
    }

    /// A position on the board, as it is written.
    pub fn point(self, at: Point) -> Point {
        at - self.origin.to_vec()
    }

    /// A layer drawn in board coordinates, as it is written.
    pub fn layer(self, sheet: &GerberLayer) -> GerberLayer {
        if self.origin == Point::ORIGIN {
            return sheet.clone();
        }
        let shift = Transform::translate(Vec2::ZERO - self.origin.to_vec());
        let primitives = sheet
            .primitives
            .iter()
            .map(|primitive| match primitive {
                Primitive::Draw {
                    aperture,
                    points,
                    polarity,
                } => Primitive::Draw {
                    aperture: *aperture,
                    points: points.iter().map(|&at| self.point(at)).collect(),
                    polarity: *polarity,
                },
                Primitive::Flash {
                    aperture,
                    at,
                    polarity,
                } => Primitive::Flash {
                    aperture: *aperture,
                    at: self.point(*at),
                    polarity: *polarity,
                },
                Primitive::Region { polygon, polarity } => Primitive::Region {
                    polygon: polygon.transformed(shift),
                    polarity: *polarity,
                },
            })
            .collect();
        GerberLayer {
            function: sheet.function.clone(),
            primitives,
        }
    }

    /// The holes given in board coordinates, as they are written.
    pub fn drill(self, drill: &DrillFile) -> DrillFile {
        let mut out = drill.clone();
        for hole in &mut out.holes {
            hole.at = self.point(hole.at);
            hole.end = hole.end.map(|end| self.point(end));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excellon::DrillHole;
    use crate::gerber::{Aperture, FileFunction, Polarity};
    use copperweft_geom::{Aabb, Contour, Polygon};
    use copperweft_model::OriginMode;
    use copperweft_units::{Nm, mm};

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn frame_at(x: &str, y: &str) -> OutputFrame {
        let mut board = Board::new();
        board.origin_mode = OriginMode::Auxiliary;
        board.auxiliary_origin = Some(p(x, y));
        OutputFrame::of(&board)
    }

    #[test]
    fn the_origin_of_the_board_is_written_as_zero() {
        let frame = frame_at("3", "-2");
        assert_eq!(frame.point(p("3", "-2")), Point::ORIGIN);
        assert_eq!(frame.point(p("5", "1")), p("2", "3"));
    }

    /// Every kind of primitive and every kind of hole moves by the same amount.
    #[test]
    fn every_position_moves_together() {
        let frame = frame_at("10", "20");
        let mut sheet = GerberLayer::new(FileFunction::Profile);
        let aperture = Aperture::circle(Nm::new(100_000));
        sheet.push(Primitive::Draw {
            aperture,
            points: vec![p("10", "20"), p("11", "20")],
            polarity: Polarity::Dark,
        });
        sheet.push(Primitive::Flash {
            aperture,
            at: p("12", "22"),
            polarity: Polarity::Dark,
        });
        sheet.push(Primitive::Region {
            polygon: Polygon::new(Contour::from_aabb(Aabb::from_corners(
                p("10", "20"),
                p("13", "24"),
            ))),
            polarity: Polarity::Dark,
        });
        let moved = frame.layer(&sheet);
        assert_eq!(
            moved.bounds(),
            Aabb::from_corners(p("-0.05", "-0.05"), p("3", "4"))
        );
        assert_eq!(moved.primitives.len(), 3);
        assert!(matches!(
            &moved.primitives[1],
            Primitive::Flash { at, .. } if *at == p("2", "2")
        ));

        let mut drill = DrillFile::new(true);
        drill.holes.push(DrillHole {
            end: Some(p("13", "24")),
            at: p("12", "22"),
            diameter: Nm::new(300_000),
        });
        let moved = frame.drill(&drill);
        assert_eq!(moved.holes[0].at, p("2", "2"));
        assert_eq!(moved.holes[0].end, Some(p("3", "4")));
    }
}
