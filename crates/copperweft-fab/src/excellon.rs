//! Writing Excellon 2 drill files, and reading them back (DESIGN.md, "Fabrication output").
//!
//! The files are metric, with coordinates in micrometres (3.3) and leading zeros omitted.
//!
//! ```text
//! M48                      start of header
//! FMAT,2
//! ICI,OFF                  absolute coordinates
//! METRIC,TZ,000.000        metric / leading zeros omitted / 3.3 digits
//! T1C0.450                 tool definition (diameter 0.450mm)
//! %                        end of header
//! G90                      absolute mode
//! M71                      metric
//! T1                       tool selection
//! X12700Y-5461             drill a hole
//! M30                      end
//! ```
//!
//! Plated holes (PTH) and non-plated holes (NPTH) go into **separate files**.
//! Mixed in one file, the manufacturer cannot decide the plating step.

use core::fmt::Write as _;
use std::collections::BTreeMap;

use copperweft_geom::Point;
use copperweft_units::{CoordFormat, Nm, Unit};

/// The coordinate format of every drill file: millimetres, 3.3, leading zeros omitted.
const FORMAT: CoordFormat = CoordFormat::EXCELLON_MM_3_3;

/// One hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrillHole {
    pub at: Point,
    pub diameter: Nm,
}

/// The contents of one drill file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DrillFile {
    /// Whether the holes are plated. If false, NPTH (mounting holes and the like).
    pub plated: bool,
    /// The layer span. `(1, total layer count)` for through holes. Also used to decide the file name.
    pub layer_span: Option<(u8, u8)>,
    pub holes: Vec<DrillHole>,
}

impl DrillFile {
    pub fn new(plated: bool) -> Self {
        Self {
            plated,
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.holes.is_empty()
    }

    /// The number of holes per diameter. Used for assigning tools and checking the counts.
    pub fn tool_usage(&self) -> BTreeMap<Nm, usize> {
        let mut counts: BTreeMap<Nm, usize> = BTreeMap::new();
        for hole in &self.holes {
            *counts.entry(hole.diameter).or_default() += 1;
        }
        counts
    }

    /// The file name: `drill_1_4.xln` for plated holes from layer 1 to layer 4,
    /// `drill_npth…` for non-plated ones. The numbers are the layer span.
    pub fn suggested_file_name(&self) -> String {
        let kind = if self.plated { "drill" } else { "drill_npth" };
        match self.layer_span {
            Some((from, to)) => format!("{kind}_{from}_{to}.xln"),
            None => format!("{kind}.xln"),
        }
    }
}

/// Settings for writing.
#[derive(Debug, Clone, PartialEq)]
pub struct ExcellonOptions {
    pub generation_software: String,
    pub version: String,
    pub creation_date: Option<String>,
}

impl Default for ExcellonOptions {
    fn default() -> Self {
        Self {
            generation_software: "Copperweft".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            creation_date: None,
        }
    }
}

/// Why writing failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExcellonWriteError {
    #[error("cannot encode the coordinate: {0}")]
    Coord(#[from] copperweft_units::CoordError),
    #[error("a hole of diameter {diameter} cannot be represented")]
    BadDiameter { diameter: Nm },
}

/// Writes a drill file.
pub fn write_drill(
    file: &DrillFile,
    options: &ExcellonOptions,
) -> Result<String, ExcellonWriteError> {
    // Tool numbers are assigned from T1 in ascending order of diameter. A BTreeMap makes this deterministic.
    let diameters: Vec<Nm> = file.tool_usage().keys().copied().collect();
    for diameter in &diameters {
        if diameter.as_nm() <= 0 {
            return Err(ExcellonWriteError::BadDiameter {
                diameter: *diameter,
            });
        }
    }
    let mut out = String::with_capacity(2048);
    out.push_str("M48\n");
    let _ = writeln!(
        out,
        ";GenerationSoftware,Copperweft,{},{}*%",
        options.generation_software, options.version
    );
    if let Some(date) = &options.creation_date {
        let _ = writeln!(out, ";CreationDate,{date}*%");
    }
    let _ = writeln!(
        out,
        ";FileFunction,{},{},{}*%",
        if file.plated { "Plated" } else { "NonPlated" },
        file.layer_span.map_or(1, |(from, _)| from),
        file.layer_span.map_or(1, |(_, to)| to)
    );
    out.push_str("FMAT,2\n");
    out.push_str("ICI,OFF\n");
    // Excellon names zero suppression the other way round from Gerber:
    // `TZ` = trailing zeros kept = leading zeros omitted.
    let _ = writeln!(
        out,
        "METRIC,TZ,{}.{}",
        "0".repeat(usize::from(FORMAT.int_digits)),
        "0".repeat(usize::from(FORMAT.dec_digits))
    );

    for (index, diameter) in diameters.iter().enumerate() {
        let _ = writeln!(out, "T{}C{}", index + 1, format_diameter(*diameter));
    }
    out.push_str("%\n");
    out.push_str("G90\n");
    out.push_str("M71\n");

    // Output grouped by tool. Within one tool the input order is kept.
    for (index, diameter) in diameters.iter().enumerate() {
        let tool = index + 1;
        let _ = writeln!(out, "T{tool}");
        for hole in file.holes.iter().filter(|h| h.diameter == *diameter) {
            let _ = writeln!(out, "{}", coords(hole.at)?);
        }
    }

    out.push_str("M30\n");
    Ok(out)
}

/// Why reading failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExcellonReadError {
    #[error("line {line}: undefined tool T{tool} was selected")]
    UnknownTool { line: usize, tool: u32 },
    #[error("line {line}: a coordinate appeared before any tool was selected")]
    NoToolSelected { line: usize },
    #[error("line {line}: cannot parse the coordinate: {source}")]
    Coord {
        line: usize,
        #[source]
        source: copperweft_units::CoordError,
    },
}

/// Reads back a drill file written by [`write_drill`], to verify our output.
///
/// Anything [`write_drill`] does not write (inch units, slots, another digit layout) is not understood.
pub fn read_drill(text: &str) -> Result<DrillFile, ExcellonReadError> {
    let mut file = DrillFile::new(true);
    let mut tools: BTreeMap<u32, Nm> = BTreeMap::new();
    let mut current: Option<Nm> = None;
    let mut in_header = true;

    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();

        if let Some(rest) = trimmed.strip_prefix(";FileFunction,") {
            file.plated = rest.starts_with("Plated");
            let parts: Vec<&str> = rest.trim_end_matches("*%").split(',').collect();
            if let (Some(from), Some(to)) = (parts.get(1), parts.get(2))
                && let (Ok(from), Ok(to)) = (from.parse(), to.parse())
            {
                file.layer_span = Some((from, to));
            }
            continue;
        }
        if trimmed == "%" {
            in_header = false;
            continue;
        }
        if trimmed == "M30" {
            break;
        }

        // Tool definition (Tn C diameter) / tool selection (Tn)
        if let Some(rest) = trimmed.strip_prefix('T') {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            let Ok(number) = digits.parse::<u32>() else {
                continue;
            };
            let remainder = &rest[digits.len()..];
            if let Some(spec) = remainder.strip_prefix('C') {
                let diameter = Nm::parse(spec.trim(), Unit::Mm).unwrap_or(Nm::ZERO);
                tools.insert(number, diameter);
            } else if !in_header {
                current = Some(
                    *tools
                        .get(&number)
                        .ok_or(ExcellonReadError::UnknownTool { line, tool: number })?,
                );
            }
            continue;
        }

        if trimmed.starts_with('X') {
            let diameter = current.ok_or(ExcellonReadError::NoToolSelected { line })?;
            file.holes.push(DrillHole {
                at: parse_point(trimmed, line)?,
                diameter,
            });
        }
        // The remaining lines (comments, M48, FMAT, ICI, METRIC, G90, M71) say what the
        // writer always says.
    }

    Ok(file)
}

/// `X12700Y-5461`
fn parse_point(text: &str, line: usize) -> Result<Point, ExcellonReadError> {
    let (x, y) = text
        .strip_prefix('X')
        .and_then(|rest| rest.split_once('Y'))
        .unwrap_or_default();
    let value = |raw: &str| {
        FORMAT
            .decode(raw)
            .map_err(|source| ExcellonReadError::Coord { line, source })
    };
    Ok(Point::new(value(x)?, value(y)?))
}

fn coords(point: Point) -> Result<String, ExcellonWriteError> {
    Ok(format!(
        "X{}Y{}",
        FORMAT.encode(point.x)?,
        FORMAT.encode(point.y)?
    ))
}

/// Tool diameters are in mm with 3 decimal places. The form is `T1C0.450`.
fn format_diameter(diameter: Nm) -> String {
    let abs = diameter.as_nm().unsigned_abs();
    format!("{}.{:03}", abs / 1_000_000, (abs % 1_000_000) / 1_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    /// A row of 6 holes at 2.54mm pitch (a pin header), and two vias.
    fn small_board() -> DrillFile {
        let mut file = DrillFile::new(true);
        file.layer_span = Some((1, 4));
        for y in ["-6.35", "-3.81", "-1.27", "1.27", "3.81", "6.35"] {
            file.holes.push(DrillHole {
                at: p("12.5", y),
                diameter: mm("1").unwrap(),
            });
        }
        for (x, y) in [("-3.125", "4.5"), ("-6.25", "-8")] {
            file.holes.push(DrillHole {
                at: p(x, y),
                diameter: mm("0.3").unwrap(),
            });
        }
        file
    }

    #[test]
    fn header_declares_format_and_units() {
        let text = write_drill(&small_board(), &ExcellonOptions::default()).unwrap();
        assert!(text.starts_with("M48\n"));
        assert!(text.contains("FMAT,2\n"));
        assert!(text.contains("ICI,OFF\n"));
        assert!(text.contains("METRIC,TZ,000.000\n"), "{text}");
        assert!(text.contains("\n%\nG90\nM71\n"), "{text}");
        assert!(text.ends_with("M30\n"));
    }

    #[test]
    fn tools_are_numbered_by_ascending_diameter() {
        let text = write_drill(&small_board(), &ExcellonOptions::default()).unwrap();
        // 0.300 is T1, 1.000 is T2
        assert!(text.contains("T1C0.300\n"), "{text}");
        assert!(text.contains("T2C1.000\n"), "{text}");
    }

    #[test]
    fn coordinates_are_encoded_in_micrometres_without_leading_zeros() {
        let text = write_drill(&small_board(), &ExcellonOptions::default()).unwrap();
        for expected in ["X12500Y-6350", "X12500Y1270", "X-3125Y4500", "X-6250Y-8000"] {
            assert!(text.contains(expected), "{expected} is missing:\n{text}");
        }
    }

    #[test]
    fn holes_are_grouped_by_tool() {
        let text = write_drill(&small_board(), &ExcellonOptions::default()).unwrap();
        let t1 = text.find("\nT1\n").expect("T1 selection");
        let t2 = text.find("\nT2\n").expect("T2 selection");
        assert!(t1 < t2, "tools are switched in ascending order");
        // T1 (0.300) has 2 holes, T2 (1.000) has 6
        let after_t2 = &text[t2..];
        assert_eq!(after_t2.matches("X12500").count(), 6);
    }

    #[test]
    fn tool_usage_counts_every_hole() {
        let usage = small_board().tool_usage();
        assert_eq!(usage.get(&mm("1").unwrap()), Some(&6));
        assert_eq!(usage.get(&mm("0.3").unwrap()), Some(&2));
    }

    #[test]
    fn round_trips_through_read() {
        let file = small_board();
        let text = write_drill(&file, &ExcellonOptions::default()).unwrap();
        let back = read_drill(&text).unwrap();

        assert_eq!(back.plated, file.plated);
        assert_eq!(back.layer_span, file.layer_span);
        assert_eq!(back.tool_usage(), file.tool_usage());
        // The sets of holes match (the order is grouped by tool, so compare as sets)
        let mut a: Vec<_> = back.holes.iter().map(|h| (h.at, h.diameter)).collect();
        let mut b: Vec<_> = file.holes.iter().map(|h| (h.at, h.diameter)).collect();
        a.sort_by_key(|(p, d)| (p.x, p.y, *d));
        b.sort_by_key(|(p, d)| (p.x, p.y, *d));
        assert_eq!(a, b);
    }

    #[test]
    fn plated_and_non_plated_get_different_names() {
        let mut pth = DrillFile::new(true);
        pth.layer_span = Some((1, 4));
        assert_eq!(pth.suggested_file_name(), "drill_1_4.xln");

        let npth = DrillFile::new(false);
        assert_eq!(npth.suggested_file_name(), "drill_npth.xln");
    }

    #[test]
    fn plating_is_recorded_in_the_file() {
        let mut npth = DrillFile::new(false);
        npth.holes.push(DrillHole {
            at: Point::ORIGIN,
            diameter: mm("2.2").unwrap(),
        });
        let text = write_drill(&npth, &ExcellonOptions::default()).unwrap();
        assert!(text.contains(";FileFunction,NonPlated"), "{text}");
        assert!(!read_drill(&text).unwrap().plated);
    }

    #[test]
    fn zero_diameter_is_rejected() {
        let mut file = DrillFile::new(true);
        file.holes.push(DrillHole {
            at: Point::ORIGIN,
            diameter: Nm::ZERO,
        });
        assert!(matches!(
            write_drill(&file, &ExcellonOptions::default()),
            Err(ExcellonWriteError::BadDiameter { .. })
        ));
    }

    #[test]
    fn empty_file_is_still_valid() {
        let file = DrillFile::new(true);
        assert!(file.is_empty());
        let text = write_drill(&file, &ExcellonOptions::default()).unwrap();
        assert!(text.starts_with("M48\n"));
        assert!(text.ends_with("M30\n"));
        assert!(read_drill(&text).unwrap().is_empty());
    }

    #[test]
    fn writing_is_deterministic() {
        let file = small_board();
        let options = ExcellonOptions::default();
        assert_eq!(
            write_drill(&file, &options).unwrap(),
            write_drill(&file, &options).unwrap()
        );
    }
}
