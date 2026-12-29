//! Turns silkscreen text into **polylines**.
//!
//! # Why we have our own
//!
//! Gerber has no notion of text. It has only lines and areas. So to
//! output "R1", the text has to be **broken down into polylines beforehand**.
//!
//! Carrying an outline font (TrueType) adds glyph rights and a dependency.
//! All the silkscreen needs is reference designators (`R1` `U3` `J1`),
//! so we keep **glyphs drawn with lines**. Changing the line width alone changes the weight,
//! and they stay legible when small, which suits what silkscreen is for.
//!
//! # How the glyphs are made
//!
//! Each character sits on a 6×10 grid of cells and is drawn with polylines.
//! Upper-case letters, digits and a few symbols only. Lower-case letters fall back to upper case
//! (**reference designators are upper case**, so this causes no trouble in practice).

use copperweft_geom::Point;
use copperweft_units::Nm;

/// The glyph cell. Glyphs are drawn 6 wide and 10 high, and scaled when used.
const CELL_WIDTH: i64 = 6;
const CELL_HEIGHT: i64 = 10;
/// The distance from one character to the next.
const ADVANCE: i64 = 8;

/// The lines of one character. Each element is one polyline.
type Glyph = &'static [&'static [(i64, i64)]];

/// The glyph table. **A missing character is output as a box**: if it silently disappeared,
/// nobody would notice that it is not printed on the board.
fn glyph(character: char) -> Glyph {
    match character.to_ascii_uppercase() {
        'A' => &[
            &[(0, 0), (0, 6), (3, 10), (6, 6), (6, 0)],
            &[(0, 4), (6, 4)],
        ],
        'B' => &[
            &[(0, 0), (0, 10), (4, 10), (6, 8), (4, 5), (0, 5)],
            &[(4, 5), (6, 3), (4, 0), (0, 0)],
        ],
        'C' => &[&[(6, 8), (3, 10), (0, 7), (0, 3), (3, 0), (6, 2)]],
        'D' => &[&[(0, 0), (0, 10), (3, 10), (6, 7), (6, 3), (3, 0), (0, 0)]],
        'E' => &[&[(6, 10), (0, 10), (0, 0), (6, 0)], &[(0, 5), (4, 5)]],
        'F' => &[&[(6, 10), (0, 10), (0, 0)], &[(0, 5), (4, 5)]],
        'G' => &[&[
            (6, 8),
            (3, 10),
            (0, 7),
            (0, 3),
            (3, 0),
            (6, 2),
            (6, 5),
            (3, 5),
        ]],
        'H' => &[&[(0, 0), (0, 10)], &[(6, 0), (6, 10)], &[(0, 5), (6, 5)]],
        'I' => &[&[(1, 0), (5, 0)], &[(3, 0), (3, 10)], &[(1, 10), (5, 10)]],
        'J' => &[&[(6, 10), (6, 3), (3, 0), (0, 3)]],
        'K' => &[&[(0, 0), (0, 10)], &[(6, 10), (0, 5)], &[(2, 6), (6, 0)]],
        'L' => &[&[(0, 10), (0, 0), (6, 0)]],
        'M' => &[&[(0, 0), (0, 10), (3, 6), (6, 10), (6, 0)]],
        'N' => &[&[(0, 0), (0, 10), (6, 0), (6, 10)]],
        'O' => &[&[(0, 3), (3, 0), (6, 3), (6, 7), (3, 10), (0, 7), (0, 3)]],
        'P' => &[&[(0, 0), (0, 10), (4, 10), (6, 8), (4, 5), (0, 5)]],
        'Q' => &[
            &[(0, 3), (3, 0), (6, 3), (6, 7), (3, 10), (0, 7), (0, 3)],
            &[(4, 3), (6, 0)],
        ],
        'R' => &[
            &[(0, 0), (0, 10), (4, 10), (6, 8), (4, 5), (0, 5)],
            &[(3, 5), (6, 0)],
        ],
        'S' => &[&[(6, 9), (3, 10), (0, 8), (3, 5), (6, 3), (3, 0), (0, 1)]],
        'T' => &[&[(0, 10), (6, 10)], &[(3, 10), (3, 0)]],
        'U' => &[&[(0, 10), (0, 3), (3, 0), (6, 3), (6, 10)]],
        'V' => &[&[(0, 10), (3, 0), (6, 10)]],
        'W' => &[&[(0, 10), (1, 0), (3, 5), (5, 0), (6, 10)]],
        'X' => &[&[(0, 0), (6, 10)], &[(0, 10), (6, 0)]],
        'Y' => &[&[(0, 10), (3, 5), (6, 10)], &[(3, 5), (3, 0)]],
        'Z' => &[&[(0, 10), (6, 10), (0, 0), (6, 0)]],
        '0' => &[
            &[(0, 3), (3, 0), (6, 3), (6, 7), (3, 10), (0, 7), (0, 3)],
            &[(0, 3), (6, 7)],
        ],
        '1' => &[&[(1, 8), (3, 10), (3, 0)], &[(1, 0), (5, 0)]],
        '2' => &[&[(0, 8), (3, 10), (6, 8), (0, 0), (6, 0)]],
        '3' => &[
            &[(0, 10), (6, 10), (3, 6), (6, 3), (3, 0), (0, 2)],
            &[(3, 6), (2, 6)],
        ],
        '4' => &[&[(4, 0), (4, 10), (0, 4), (6, 4)]],
        '5' => &[&[(6, 10), (0, 10), (0, 6), (3, 7), (6, 4), (3, 0), (0, 1)]],
        '6' => &[&[
            (6, 9),
            (3, 10),
            (0, 6),
            (0, 2),
            (3, 0),
            (6, 2),
            (6, 4),
            (3, 6),
            (0, 5),
        ]],
        '7' => &[&[(0, 10), (6, 10), (2, 0)]],
        '8' => &[
            &[(3, 5), (0, 7), (3, 10), (6, 7), (3, 5)],
            &[(3, 5), (0, 2), (3, 0), (6, 2), (3, 5)],
        ],
        '9' => &[&[
            (0, 1),
            (3, 0),
            (6, 4),
            (6, 8),
            (3, 10),
            (0, 8),
            (0, 6),
            (3, 4),
            (6, 5),
        ]],
        '-' => &[&[(1, 5), (5, 5)]],
        '_' => &[&[(0, 0), (6, 0)]],
        '.' => &[&[(3, 0), (3, 1)]],
        '+' => &[&[(3, 2), (3, 8)], &[(0, 5), (6, 5)]],
        ' ' => &[],
        // **An unknown character is output as a box.** If it were silently dropped, the missing print would go unnoticed.
        _ => &[&[(0, 0), (6, 0), (6, 10), (0, 10), (0, 0)]],
    }
}

/// Turns a string into polylines.
///
/// `at` is the bottom left of the first character. `height` is the height of an upper-case letter.
/// Returns a list of polylines in board coordinates.
pub fn strokes(text: &str, at: Point, height: Nm) -> Vec<Vec<Point>> {
    spaced(text, at, height, ADVANCE)
}

fn spaced(text: &str, at: Point, height: Nm, advance: i64) -> Vec<Vec<Point>> {
    let scale = |value: i64, span: i64| -> Nm { height * value / span.max(1) };
    let mut out = Vec::new();
    let mut cursor = at.x;
    for character in text.chars() {
        for line in glyph(character) {
            if line.len() < 2 {
                continue;
            }
            out.push(
                line.iter()
                    .map(|(x, y)| {
                        Point::new(
                            cursor + scale(*x, CELL_HEIGHT),
                            at.y + scale(*y, CELL_HEIGHT),
                        )
                    })
                    .collect(),
            );
        }
        cursor += scale(advance, CELL_HEIGHT);
    }
    let _ = CELL_WIDTH;
    out
}

/// The width of a string. Used for centring.
pub fn width(text: &str, height: Nm) -> Nm {
    span(text, height, ADVANCE)
}

fn span(text: &str, height: Nm, advance: i64) -> Nm {
    let count = i64::try_from(text.chars().count()).unwrap_or(0);
    if count == 0 {
        return Nm::ZERO;
    }
    // The last character ends with the glyph width, not the advance
    height * (advance * (count - 1) + CELL_WIDTH) / CELL_HEIGHT
}

/// Reference centre relative to the part, in board axes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SilkOffset {
    #[serde(flatten)]
    pub delta: copperweft_geom::Vec2,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compact: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vertical: bool,
}

impl From<copperweft_geom::Vec2> for SilkOffset {
    fn from(delta: copperweft_geom::Vec2) -> Self {
        Self {
            delta,
            ..Self::default()
        }
    }
}

impl SilkOffset {
    pub const COMPACT_HEIGHT: Nm = Nm::new(500_000);
    /// Leave space between glyphs even at 0.5 mm height with 0.12 mm ink.
    pub fn lines(self, text: &str, at: Point, height: Nm) -> Vec<Vec<Point>> {
        let advance = if self.compact && height <= Self::COMPACT_HEIGHT {
            11
        } else {
            ADVANCE
        };
        let center = at + self.delta;
        let start = Point::new(
            center.x - span(text, height, advance) / 2,
            center.y - height / 2,
        );
        let mut lines = spaced(text, start, height, advance);
        if self.vertical {
            for p in lines.iter_mut().flatten() {
                let v = *p - center;
                *p = Point::new(center.x - v.y, center.y + v.x);
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn at() -> Point {
        Point::new(Nm::ZERO, Nm::ZERO)
    }

    #[test]
    fn every_reference_character_has_strokes() {
        for character in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars() {
            let lines = strokes(&character.to_string(), at(), mm("1").unwrap());
            assert!(!lines.is_empty(), "{character} has no lines");
        }
    }

    /// **An unknown character is output as a box.** If it silently disappeared, the missing print would go unnoticed.
    #[test]
    fn an_unknown_character_is_not_silently_dropped() {
        let lines = strokes("あ", at(), mm("1").unwrap());
        assert!(!lines.is_empty(), "the unknown character disappeared");
    }

    #[test]
    fn a_space_draws_nothing_but_advances() {
        assert!(strokes(" ", at(), mm("1").unwrap()).is_empty());
        assert!(width("A A", mm("1").unwrap()) > width("A", mm("1").unwrap()));
    }

    /// **Text comes out at the requested height.** If it differs from the size asked for, it cannot be read on the board.
    #[test]
    fn the_text_is_as_tall_as_asked() {
        let height = mm("1.2").unwrap();
        let lines = strokes("R", at(), height);
        let top = lines
            .iter()
            .flatten()
            .map(|point| point.y)
            .max()
            .expect("lines");
        assert_eq!(top, height);
    }

    #[test]
    fn characters_do_not_overlap() {
        let height = mm("1").unwrap();
        let one = strokes("I", at(), height);
        let two = strokes("II", at(), height);
        let first_right = one
            .iter()
            .flatten()
            .map(|point| point.x)
            .max()
            .expect("lines");
        let second_left = two
            .iter()
            .flatten()
            .map(|point| point.x)
            .filter(|x| *x > first_right)
            .min();
        assert!(second_left.is_some(), "the second character overlaps");
    }

    #[test]
    fn lowercase_falls_back_to_uppercase() {
        let height = mm("1").unwrap();
        assert_eq!(strokes("r", at(), height), strokes("R", at(), height));
    }

    #[test]
    fn the_width_of_nothing_is_zero() {
        assert_eq!(width("", mm("1").unwrap()), Nm::ZERO);
    }

    /// The same string gives the same lines. **No diff between revisions.**
    #[test]
    fn strokes_are_deterministic() {
        let height = mm("1").unwrap();
        assert_eq!(strokes("U12", at(), height), strokes("U12", at(), height));
    }
}
