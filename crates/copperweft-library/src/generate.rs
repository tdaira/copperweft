//! Builds footprints **from dimensions**.
//!
//! # Why generate them
//!
//! A new board needs footprints before any library has been filled, and
//! bundling KiCad's libraries would require interpreting their licence.
//!
//! What a datasheet gives is the **dimensions of the part** (body, terminals, pitch),
//! not the dimensions of the pads. IPC-7351 gives a way of deciding
//! "part dimensions → pad dimensions". This module implements that approach for the
//! common package families; [`crate::build_footprint`] builds on the same generators.
//!
//! # Density levels
//!
//! IPC-7351 defines 3 levels (most M / nominal N / least L).
//! Only **nominal** exists here, which covers small boards (down to 0402, down to 0.5mm pitch).
//!
//! # What is returned
//!
//! A [`copperweft_model::Footprint`]. It includes pads, courtyard and silkscreen.
//! The courtyard is a **hard constraint for auto-placement**, so it is always included.

use copperweft_geom::{Aabb, Contour, Point, Vec2};
use copperweft_model::{Footprint, Pad, PadShape};
use copperweft_units::Nm;

/// Decides the pad dimensions from the outside, inside and width of a terminal.
///
/// # The three "extensions"
///
/// IPC-7351 decides a pad by how far it extends in 3 directions:
///
/// - `toe` … how far it extends **outward** from the terminal (where the fillet sits)
/// - `heel` … how far it extends **inward** from the terminal
/// - `side` … how far it extends to the **side** of the terminal
///
/// With too little extension the solder does not take; with too much it shorts to the neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fillet {
    pub toe: Nm,
    pub heel: Nm,
    pub side: Nm,
}

impl Fillet {
    /// The standard for chip parts (1608 and smaller).
    pub const CHIP: Self = Self {
        toe: Nm::new(200_000),
        heel: Nm::new(0),
        side: Nm::new(50_000),
    };

    /// The standard for gull-wing leads (SOIC / SOP / QFP).
    pub const GULL_WING: Self = Self {
        toe: Nm::new(350_000),
        heel: Nm::new(350_000),
        side: Nm::new(30_000),
    };

    /// The standard for bottom terminals (QFN / DFN). **They cannot extend outward, so toe is 0.**
    pub const NO_LEAD: Self = Self {
        toe: Nm::new(0),
        heel: Nm::new(100_000),
        side: Nm::new(0),
    };
}

/// The courtyard margin. The courtyard is this much larger than the part's outline.
///
/// The IPC-7351 standard is 0.25mm. **Cut it down and the pick-and-place machine cannot place the part.**
pub(crate) const COURTYARD_MARGIN: Nm = Nm::new(250_000);

/// How far outside the body outline the silkscreen is drawn.
pub(crate) const SILK_OFFSET: Nm = Nm::new(100_000);

fn rect(width: Nm, height: Nm) -> PadShape {
    PadShape::Rect { width, height }
}

fn contour_of(area: Aabb) -> Contour {
    Contour::from_aabb(area)
}

/// A two-terminal chip part (resistor, capacitor).
///
/// `body` is the body dimensions, `terminal` the terminal length (inward from the end of the body).
/// Example: for 0603 (1608 metric), `body = 1.6 × 0.8mm`, `terminal = 0.3mm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chip {
    pub body: Vec2,
    pub terminal_length: Nm,
    pub fillet: Fillet,
}

impl Chip {
    /// Common sizes by name. For a name this does not return, write the dimensions yourself.
    pub fn metric(name: &str) -> Option<Self> {
        // (body length, body width, terminal length)
        let (length, width, terminal) = match name {
            "0402" | "1005" => (1_000_000, 500_000, 250_000),
            "0603" | "1608" => (1_600_000, 800_000, 300_000),
            "0805" | "2012" => (2_000_000, 1_250_000, 400_000),
            "1206" | "3216" => (3_200_000, 1_600_000, 500_000),
            _ => return None,
        };
        Some(Self {
            body: Vec2::new(Nm::new(length), Nm::new(width)),
            terminal_length: Nm::new(terminal),
            fillet: Fillet::CHIP,
        })
    }

    pub fn build(&self, name: impl Into<String>) -> Footprint {
        let half_body = self.body.x / 2;
        // The outside of the terminal is the end of the body; the inside is the terminal length in from there.
        let outer = half_body + self.fillet.toe;
        let inner = half_body - self.terminal_length - self.fillet.heel;
        let pad_length = outer - inner;
        let pad_width = self.body.y + self.fillet.side * 2;
        let center = (outer + inner) / 2;

        let mut footprint = Footprint::new(name);
        for (label, sign) in [("1", -1i64), ("2", 1)] {
            footprint.pads.push(Pad::smd(
                label,
                rect(pad_length, pad_width),
                Point::new(center * sign, Nm::ZERO),
            ));
        }
        finish(footprint, self.body)
    }
}

/// Two rows of gull-wing leads (SOIC / SOP / TSSOP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DualRow {
    /// Number of pins per side.
    pub pins_per_side: usize,
    pub pitch: Nm,
    /// The distance between terminal tips (across the body).
    pub span: Nm,
    /// The terminal length (from the tip toward the body).
    pub terminal_length: Nm,
    pub terminal_width: Nm,
    /// The body (not including the terminals).
    pub body: Vec2,
    pub fillet: Fillet,
}

impl DualRow {
    pub fn build(&self, name: impl Into<String>) -> Footprint {
        let outer = self.span / 2 + self.fillet.toe;
        let inner = self.span / 2 - self.terminal_length - self.fillet.heel;
        let pad_length = outer - inner;
        let pad_width = self.terminal_width + self.fillet.side * 2;
        let center = (outer + inner) / 2;

        let mut footprint = Footprint::new(name);
        let count = self.pins_per_side;
        // **Pin 1 is at the top-left, then downward. The right row runs from bottom to top.**
        //
        // The order as seen with the notch (the pin 1 mark) at the top. Counter-clockwise.
        // Getting this wrong wrecks every net, so follow the convention.
        for index in 0..count {
            let y = self.pitch * i64::try_from(index).unwrap_or(0)
                - self.pitch * i64::try_from(count.saturating_sub(1)).unwrap_or(0) / 2;
            footprint.pads.push(Pad::smd(
                (index + 1).to_string(),
                rect(pad_length, pad_width),
                Point::new(-center, -y),
            ));
        }
        for index in 0..count {
            let y = self.pitch * i64::try_from(index).unwrap_or(0)
                - self.pitch * i64::try_from(count.saturating_sub(1)).unwrap_or(0) / 2;
            footprint.pads.push(Pad::smd(
                (count + index + 1).to_string(),
                rect(pad_length, pad_width),
                Point::new(center, y),
            ));
        }
        let extent = Vec2::new(self.span.max(self.body.x), self.body.y);
        finish(footprint, extent)
    }
}

/// Four rows of bottom terminals (QFN / DFN).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuadFlatNoLead {
    /// Number of pins per side.
    pub pins_per_side: usize,
    pub pitch: Nm,
    pub body: Vec2,
    pub terminal_length: Nm,
    pub terminal_width: Nm,
    /// The thermal pad in the centre. `None` when there is none.
    pub thermal_pad: Option<Vec2>,
    pub fillet: Fillet,
}

impl QuadFlatNoLead {
    pub fn build(&self, name: impl Into<String>) -> Footprint {
        let pad_length = self.terminal_length + self.fillet.heel;
        let pad_width = self.terminal_width + self.fillet.side * 2;
        // Terminals extend inward from the end of the body. The pad centre is half a pad length in from the end.
        let center_x = self.body.x / 2 - pad_length / 2;
        let center_y = self.body.y / 2 - pad_length / 2;

        let mut footprint = Footprint::new(name);
        let count = self.pins_per_side;
        let offset = |index: usize| -> Nm {
            self.pitch * i64::try_from(index).unwrap_or(0)
                - self.pitch * i64::try_from(count.saturating_sub(1)).unwrap_or(0) / 2
        };
        let mut number = 1usize;
        // Left (bottom to top) → bottom (left to right) → right (top to bottom) → top (right to left).
        // **Counter-clockwise.** The convention for datasheet pin numbers.
        for index in 0..count {
            footprint.pads.push(Pad::smd(
                number.to_string(),
                rect(pad_length, pad_width),
                Point::new(-center_x, -offset(index)),
            ));
            number += 1;
        }
        for index in 0..count {
            footprint.pads.push(Pad::smd(
                number.to_string(),
                rect(pad_width, pad_length),
                Point::new(offset(index), -center_y),
            ));
            number += 1;
        }
        for index in 0..count {
            footprint.pads.push(Pad::smd(
                number.to_string(),
                rect(pad_length, pad_width),
                Point::new(center_x, offset(index)),
            ));
            number += 1;
        }
        for index in 0..count {
            footprint.pads.push(Pad::smd(
                number.to_string(),
                rect(pad_width, pad_length),
                Point::new(-offset(index), center_y),
            ));
            number += 1;
        }
        if let Some(size) = self.thermal_pad {
            footprint.pads.push(Pad::smd(
                number.to_string(),
                rect(size.x, size.y),
                Point::new(Nm::ZERO, Nm::ZERO),
            ));
        }
        finish(footprint, self.body)
    }
}

/// A pin header with leads (1 row / 2 rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinHeader {
    pub rows: usize,
    pub columns: usize,
    pub pitch: Nm,
    pub drill: Nm,
    /// The land diameter. Must be larger than `drill`.
    pub land: Nm,
}

impl PinHeader {
    /// One row at 2.54mm pitch.
    pub fn single_row(columns: usize) -> Self {
        Self {
            rows: 1,
            columns,
            pitch: Nm::new(2_540_000),
            drill: Nm::new(1_000_000),
            land: Nm::new(1_700_000),
        }
    }

    pub fn build(&self, name: impl Into<String>) -> Footprint {
        let mut footprint = Footprint::new(name);
        let span = |count: usize, index: usize| -> Nm {
            self.pitch * i64::try_from(index).unwrap_or(0)
                - self.pitch * i64::try_from(count.saturating_sub(1)).unwrap_or(0) / 2
        };
        let mut number = 1usize;
        for column in 0..self.columns {
            for row in 0..self.rows {
                // **Pin 1 is at the corner.** The convention is to make only pin 1 a square pad, but
                // here the shape stays the same and only the number shows it (a square pad is an orientation
                // mark, so the silkscreen is enough).
                footprint.pads.push(Pad::through_hole(
                    number.to_string(),
                    PadShape::Circle {
                        diameter: self.land,
                    },
                    Point::new(span(self.columns, column), span(self.rows, row)),
                    self.drill,
                ));
                number += 1;
            }
        }
        let body = Vec2::new(
            self.pitch * i64::try_from(self.columns).unwrap_or(1),
            self.pitch * i64::try_from(self.rows).unwrap_or(1),
        );
        finish(footprint, body)
    }
}

/// Finishes a footprint by adding the courtyard and silkscreen.
///
/// **The courtyard is a hard constraint for auto-placement**, so forgetting it makes components overlap.
fn finish(mut footprint: Footprint, body: Vec2) -> Footprint {
    let pads = footprint.pads.iter().fold(Aabb::EMPTY, |all, pad| {
        all.union(pad.bounds_in_board(copperweft_geom::Transform::IDENTITY))
    });
    let body_area = Aabb::from_corners(
        Point::new(Nm::ZERO - body.x / 2, Nm::ZERO - body.y / 2),
        Point::new(body.x / 2, body.y / 2),
    );
    let extent = if pads == Aabb::EMPTY {
        body_area
    } else {
        pads.union(body_area)
    };
    footprint.courtyard = Some(contour_of(extent.inflated(COURTYARD_MARGIN)));
    // The silkscreen is the outline of the body. It is moved outside the pads so that it does not overlap copper.
    let silk = if body_area.width() > Nm::ZERO {
        body_area.inflated(SILK_OFFSET)
    } else {
        extent
    };
    footprint.silkscreen = vec![contour_of(silk)];
    footprint
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn mmv(v: &str) -> Nm {
        mm(v).unwrap()
    }

    #[test]
    fn a_chip_has_two_pads_placed_symmetrically() {
        let footprint = Chip::metric("0603").expect("0603").build("R_0603");
        assert_eq!(footprint.pads.len(), 2);
        let left = footprint.pads[0].at;
        let right = footprint.pads[1].at;
        assert_eq!(
            left.x,
            Nm::ZERO - right.x,
            "left and right are not symmetric"
        );
        assert_eq!(left.y, Nm::ZERO);
    }

    /// **Extend past the terminal.** Without room for the fillet the solder does not take.
    #[test]
    fn a_chip_pad_reaches_past_the_body() {
        let chip = Chip::metric("0603").expect("0603");
        let footprint = chip.build("R_0603");
        let bounds = footprint.pads[1].bounds_in_board(copperweft_geom::Transform::IDENTITY);
        assert!(
            bounds.max().x > chip.body.x / 2,
            "does not reach past the end of the body {}: {}",
            chip.body.x / 2,
            bounds.max().x
        );
    }

    /// **Extend to the side too.** Narrower than the terminal and the solder does not flow around it.
    #[test]
    fn a_chip_pad_is_wider_than_the_body() {
        let chip = Chip::metric("0402").expect("0402");
        let footprint = chip.build("C_0402");
        assert!(
            footprint.pads[0]
                .bounds_in_board(copperweft_geom::Transform::IDENTITY)
                .height()
                > chip.body.y
        );
    }

    #[test]
    fn unknown_chip_sizes_are_refused() {
        assert!(Chip::metric("9999").is_none());
    }

    #[test]
    fn a_dual_row_part_has_pins_on_both_sides() {
        let part = DualRow {
            pins_per_side: 4,
            pitch: mmv("1.27"),
            span: mmv("5.4"),
            terminal_length: mmv("0.8"),
            terminal_width: mmv("0.4"),
            body: Vec2::new(mmv("4.9"), mmv("3.9")),
            fillet: Fillet::GULL_WING,
        };
        let footprint = part.build("SOIC-8");
        assert_eq!(footprint.pads.len(), 8);
        let left = footprint.pads[0].at.x;
        let right = footprint.pads[4].at.x;
        assert!(left < Nm::ZERO && right > Nm::ZERO, "{left} / {right}");
        assert_eq!(left, Nm::ZERO - right, "left and right are not symmetric");
    }

    /// **Pins are spaced by the pitch.** When they are off, the leads do not land on the pads.
    #[test]
    fn dual_row_pins_are_spaced_by_the_pitch() {
        let part = DualRow {
            pins_per_side: 4,
            pitch: mmv("1.27"),
            span: mmv("5.4"),
            terminal_length: mmv("0.8"),
            terminal_width: mmv("0.4"),
            body: Vec2::new(mmv("4.9"), mmv("3.9")),
            fillet: Fillet::GULL_WING,
        };
        let footprint = part.build("SOIC-8");
        let gap = (footprint.pads[1].at.y - footprint.pads[0].at.y).abs();
        assert_eq!(gap, mmv("1.27"));
    }

    /// Pin 1 is at the top-left, then downward. **Breaking the numbering convention wrecks every net.**
    #[test]
    fn pin_one_is_at_the_top_left_and_numbering_runs_down() {
        let part = DualRow {
            pins_per_side: 4,
            pitch: mmv("1.27"),
            span: mmv("5.4"),
            terminal_length: mmv("0.8"),
            terminal_width: mmv("0.4"),
            body: Vec2::new(mmv("4.9"), mmv("3.9")),
            fillet: Fillet::GULL_WING,
        };
        let footprint = part.build("SOIC-8");
        let pad = |name: &str| {
            footprint
                .pads
                .iter()
                .find(|pad| pad.name == name)
                .expect(name)
                .at
        };
        assert!(pad("1").x < Nm::ZERO, "pin 1 is not on the left");
        assert!(pad("1").y > Nm::ZERO, "pin 1 is not at the top");
        assert!(
            pad("2").y < pad("1").y,
            "the left row does not run downward"
        );
        // Counter-clockwise: the one after pin 4 (pin 5) is at the bottom of the right row
        assert!(pad("5").x > Nm::ZERO, "pin 5 is not on the right");
        assert!(pad("5").y < pad("8").y, "the right row does not run upward");
    }

    #[test]
    fn a_quad_part_has_four_sides() {
        let part = QuadFlatNoLead {
            pins_per_side: 6,
            pitch: mmv("0.5"),
            body: Vec2::new(mmv("4"), mmv("4")),
            terminal_length: mmv("0.4"),
            terminal_width: mmv("0.25"),
            thermal_pad: None,
            fillet: Fillet::NO_LEAD,
        };
        let footprint = part.build("QFN-24");
        assert_eq!(footprint.pads.len(), 24);
        // 6 on each of the 4 sides
        let left = footprint
            .pads
            .iter()
            .filter(|pad| pad.at.x < Nm::ZERO && pad.at.y.abs() < mmv("1.5"))
            .count();
        assert_eq!(left, 6, "the left side does not have 6");
    }

    /// The thermal pad adds one more pad, in the centre.
    #[test]
    fn a_thermal_pad_sits_in_the_middle() {
        let part = QuadFlatNoLead {
            pins_per_side: 4,
            pitch: mmv("0.5"),
            body: Vec2::new(mmv("3"), mmv("3")),
            terminal_length: mmv("0.4"),
            terminal_width: mmv("0.25"),
            thermal_pad: Some(Vec2::new(mmv("1.7"), mmv("1.7"))),
            fillet: Fillet::NO_LEAD,
        };
        let footprint = part.build("QFN-16");
        assert_eq!(footprint.pads.len(), 17);
        let last = footprint.pads.last().unwrap();
        assert_eq!(last.at, Point::new(Nm::ZERO, Nm::ZERO));
    }

    /// **Bottom terminals do not extend outward.** If they did, they would hit the neighbouring component.
    #[test]
    fn no_lead_pads_stay_inside_the_body() {
        let part = QuadFlatNoLead {
            pins_per_side: 4,
            pitch: mmv("0.5"),
            body: Vec2::new(mmv("3"), mmv("3")),
            terminal_length: mmv("0.4"),
            terminal_width: mmv("0.25"),
            thermal_pad: None,
            fillet: Fillet::NO_LEAD,
        };
        let footprint = part.build("QFN-16");
        for pad in &footprint.pads {
            assert!(
                pad.bounds_in_board(copperweft_geom::Transform::IDENTITY)
                    .max()
                    .x
                    <= mmv("1.5")
                    && pad
                        .bounds_in_board(copperweft_geom::Transform::IDENTITY)
                        .max()
                        .y
                        <= mmv("1.5"),
                "{} sticks out of the body",
                pad.name
            );
        }
    }

    #[test]
    fn a_pin_header_uses_through_holes() {
        let footprint = PinHeader::single_row(4).build("PinHeader-1x4");
        assert_eq!(footprint.pads.len(), 4);
        assert!(
            footprint
                .pads
                .iter()
                .all(|pad| matches!(pad.kind, copperweft_model::PadKind::ThroughHole { .. })),
            "they are not through holes"
        );
    }

    #[test]
    fn a_pin_header_is_spaced_by_its_pitch() {
        let footprint = PinHeader::single_row(4).build("PinHeader-1x4");
        let gap = footprint.pads[1].at.x - footprint.pads[0].at.x;
        assert_eq!(gap, mmv("2.54"));
    }

    /// **The courtyard is always included.** It is a hard constraint for auto-placement,
    /// so without it components are placed on top of each other.
    #[test]
    fn every_footprint_gets_a_courtyard() {
        let made = [
            Chip::metric("0603").unwrap().build("R"),
            PinHeader::single_row(2).build("J"),
        ];
        for footprint in made {
            let courtyard = footprint.courtyard.expect("no courtyard");
            let pads = footprint.pads.iter().fold(Aabb::EMPTY, |all, pad| {
                all.union(pad.bounds_in_board(copperweft_geom::Transform::IDENTITY))
            });
            let area = courtyard.aabb();
            assert!(
                area.min().x < pads.min().x && area.max().x > pads.max().x,
                "the courtyard does not enclose the pads"
            );
        }
    }

    #[test]
    fn every_footprint_gets_silkscreen() {
        let footprint = Chip::metric("0805").unwrap().build("C");
        assert!(!footprint.silkscreen.is_empty());
    }

    /// The same dimensions give the same footprint. **The board does not change between versions.**
    #[test]
    fn generation_is_deterministic() {
        let once = Chip::metric("0603").unwrap().build("R_0603");
        let twice = Chip::metric("0603").unwrap().build("R_0603");
        assert_eq!(once, twice);
    }

    /// Zero pins does not crash either.
    #[test]
    fn zero_pins_does_not_panic() {
        let part = DualRow {
            pins_per_side: 0,
            pitch: mmv("1.27"),
            span: mmv("5.4"),
            terminal_length: mmv("0.8"),
            terminal_width: mmv("0.4"),
            body: Vec2::new(mmv("4.9"), mmv("3.9")),
            fillet: Fillet::GULL_WING,
        };
        assert_eq!(part.build("SOIC-0").pads.len(), 0);
    }
}
