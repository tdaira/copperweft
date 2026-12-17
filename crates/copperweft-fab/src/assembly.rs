//! Assembly files: component positions (PnP) and the bill of materials (BOM) (DESIGN.md, "Fabrication output").
//!
//! Column layout and rotation convention differ between fabs and assembly houses, so [`PnpFormat`] / [`BomFormat`]
//! switch between templates. The default PnP is tab-separated with no header, one component per
//! line; the default BOM is a CSV with one line per part.

use core::fmt::Write as _;
use std::collections::BTreeMap;

use copperweft_geom::Point;
use copperweft_model::{Board, Component, Side};
use copperweft_units::{Angle, Nm, Unit};

use crate::frame::OutputFrame;

/// The material for one PnP / BOM row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyRow {
    pub reference: String,
    pub value: String,
    pub package: String,
    /// The position as it is written: in the coordinates of the Gerbers and the drill file
    /// of the same export ([`OutputFrame`]).
    pub at: Point,
    pub rotation: Angle,
    pub side: Side,
    pub mpn: Option<String>,
    pub manufacturer: Option<String>,
    pub description: Option<String>,
}

impl AssemblyRow {
    /// Builds a row from a component and its placement on the board.
    ///
    /// `frame` is the coordinate system of the files being written. **It has to be the one
    /// the Gerbers and the drill file are written in** ([`OutputFrame::of`] the same board),
    /// or the component lands beside its own pads when the fab overlays the two.
    pub fn from_component(component: &Component, package: &str, frame: OutputFrame) -> Self {
        let sourcing = component.sourcing.as_ref();
        Self {
            reference: component.reference.clone(),
            value: component.value.clone(),
            package: package.to_owned(),
            at: frame.point(component.at),
            rotation: component.rotation.normalized(),
            side: component.side,
            mpn: sourcing.and_then(|s| s.mpn.clone()),
            manufacturer: sourcing.and_then(|s| s.manufacturer.clone()),
            description: sourcing.and_then(|s| s.description.clone()),
        }
    }
}

/// Builds the assembly rows from a board. DNP components are left out.
///
/// The output is stable, in the natural order of reference designators (`C2` before `C10`).
///
/// The positions are in the board's [`OutputFrame`], the same one [`crate::export::package`]
/// writes the copper and the holes in.
pub fn rows_from_board(board: &Board) -> Vec<AssemblyRow> {
    let frame = OutputFrame::of(board);
    let mut rows: Vec<AssemblyRow> = board
        .components
        .values()
        .filter(|c| !c.dnp)
        .map(|c| {
            let package = board
                .footprint_of(c)
                .map_or_else(String::new, |f| f.name.clone());
            AssemblyRow::from_component(c, &package, frame)
        })
        .collect();
    rows.sort_by_key(|row| natural_key(&row.reference));
    rows
}

/// Sort key that puts `C10` after `C2`.
fn natural_key(reference: &str) -> (String, u64, String) {
    let prefix: String = reference
        .chars()
        .take_while(|c| !c.is_ascii_digit())
        .collect();
    let rest = &reference[prefix.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let suffix = rest[digits.len()..].to_owned();
    (prefix, digits.parse().unwrap_or(0), suffix)
}

/// The line ending.
///
/// Some assembly houses' import tools accept only CRLF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
}

impl LineEnding {
    /// Converts a string assembled with LF to this line ending.
    fn apply(self, text: String) -> String {
        match self {
            LineEnding::Lf => text,
            LineEnding::Crlf => text.replace('\n', "\r\n"),
        }
    }
}

/// The PnP template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PnpFormat {
    /// Tab-separated, no header. `Ref X Y Rot Value Package`.
    #[default]
    TabSeparated,
    /// CSV with a header.
    Csv,
    /// JLCPCB's CPL format. `Designator,Mid X,Mid Y,Layer,Rotation`.
    JlcpcbCpl,
}

/// Settings for writing the PnP file.
#[derive(Debug, Clone, PartialEq)]
pub struct PnpOptions {
    pub format: PnpFormat,
    pub unit: Unit,
    /// Per-fab rotation correction. The angle added here is what gets output.
    pub rotation_offset: Angle,
    pub line_ending: LineEnding,
}

impl Default for PnpOptions {
    fn default() -> Self {
        Self {
            format: PnpFormat::TabSeparated,
            unit: Unit::Mm,
            rotation_offset: Angle::ZERO,
            line_ending: LineEnding::Lf,
        }
    }
}

impl PnpOptions {
    pub fn jlcpcb() -> Self {
        Self {
            format: PnpFormat::JlcpcbCpl,
            ..Self::default()
        }
    }
}

/// Writes the component position file: every row given, in one file.
///
/// [`PnpFormat::TabSeparated`] has no side column, so for that format the caller writes
/// one file per side (sorting the rows by [`AssemblyRow::side`]).
pub fn write_pnp(rows: &[AssemblyRow], options: &PnpOptions) -> String {
    let mut out = String::with_capacity(rows.len() * 64);

    match options.format {
        PnpFormat::TabSeparated => {
            for row in rows {
                let _ = writeln!(
                    out,
                    "{}\t{}\t{}\t{}\t{}\t{}",
                    row.reference,
                    coord(row.at.x, options.unit),
                    coord(row.at.y, options.unit),
                    rotation(row.rotation + options.rotation_offset),
                    row.value,
                    row.package
                );
            }
        }
        PnpFormat::Csv => {
            out.push_str("Reference,X,Y,Rotation,Side,Value,Package\n");
            for row in rows {
                let _ = writeln!(
                    out,
                    "{},{},{},{},{},{},{}",
                    csv_field(&row.reference),
                    coord(row.at.x, options.unit),
                    coord(row.at.y, options.unit),
                    rotation(row.rotation + options.rotation_offset),
                    side_word(row.side),
                    csv_field(&row.value),
                    csv_field(&row.package)
                );
            }
        }
        PnpFormat::JlcpcbCpl => {
            out.push_str("Designator,Mid X,Mid Y,Layer,Rotation\n");
            for row in rows {
                let _ = writeln!(
                    out,
                    "{},{}mm,{}mm,{},{}",
                    csv_field(&row.reference),
                    coord(row.at.x, options.unit),
                    coord(row.at.y, options.unit),
                    side_word(row.side),
                    rotation(row.rotation + options.rotation_offset)
                );
            }
        }
    }

    options.line_ending.apply(out)
}

/// The BOM template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BomFormat {
    /// `Item,Qty,Reference,Value,MPN,Manufacturer,Package,Description`.
    #[default]
    Standard,
    /// JLCPCB's bill of materials. `Comment,Designator,Footprint,LCSC Part #`.
    Jlcpcb,
}

/// Settings for writing the BOM.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BomOptions {
    pub format: BomFormat,
    /// Whether to put a UTF-8 BOM at the start. Sometimes needed so that Excel does not garble the text.
    pub utf8_bom: bool,
    pub line_ending: LineEnding,
}

/// One BOM group (the rows gathered together as the same part).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BomGroup {
    pub references: Vec<String>,
    pub value: String,
    pub package: String,
    pub mpn: Option<String>,
    pub manufacturer: Option<String>,
    pub description: Option<String>,
}

impl BomGroup {
    pub fn quantity(&self) -> usize {
        self.references.len()
    }
}

/// Gathers identical parts together.
///
/// **Rows whose part number, value and package all match** become one line.
/// Parts with no part number are told apart by value and package.
pub fn group_for_bom(rows: &[AssemblyRow]) -> Vec<BomGroup> {
    let mut groups: BTreeMap<_, BomGroup> = BTreeMap::new();

    for row in rows {
        let key = (
            row.manufacturer.clone().unwrap_or_default(),
            row.mpn.clone().unwrap_or_default(),
            row.value.clone(),
            row.package.clone(),
        );
        groups
            .entry(key)
            .or_insert_with(|| BomGroup {
                references: Vec::new(),
                value: row.value.clone(),
                package: row.package.clone(),
                mpn: row.mpn.clone(),
                manufacturer: row.manufacturer.clone(),
                description: row.description.clone(),
            })
            .references
            .push(row.reference.clone());
    }

    let mut out: Vec<BomGroup> = groups.into_values().collect();
    for group in &mut out {
        group.references.sort_by_key(|r| natural_key(r));
    }
    // Sort by the natural order of each group's first reference designator
    out.sort_by_key(|group| natural_key(&group.references[0]));
    out
}

/// Writes the bill of materials.
pub fn write_bom(rows: &[AssemblyRow], options: &BomOptions) -> String {
    write_bom_with_codes(rows, options, &BTreeMap::new())
}
/// Only an explicit supplier mapping may populate LCSC Part #.
pub fn write_bom_with_codes(
    rows: &[AssemblyRow],
    options: &BomOptions,
    codes: &BTreeMap<String, String>,
) -> String {
    let groups = group_for_bom(rows);
    let mut out = String::with_capacity(groups.len() * 128);
    if options.utf8_bom {
        out.push('\u{feff}');
    }

    match options.format {
        BomFormat::Standard => {
            out.push_str("Item,Qty,Reference,Value,MPN,Manufacturer,Package,Description\n");
            for (index, group) in groups.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "{},{},{},{},{},{},{},{}",
                    index + 1,
                    group.quantity(),
                    csv_field(&group.references.join(", ")),
                    csv_field(&group.value),
                    csv_field(group.mpn.as_deref().unwrap_or_default()),
                    csv_field(group.manufacturer.as_deref().unwrap_or_default()),
                    csv_field(&group.package),
                    csv_field(group.description.as_deref().unwrap_or_default())
                );
            }
        }
        BomFormat::Jlcpcb => {
            out.push_str("Comment,Designator,Footprint,LCSC Part #\n");
            for group in &groups {
                let _ = writeln!(
                    out,
                    "{},{},{},{}",
                    csv_field(&group.value),
                    csv_field(&group.references.join(",")),
                    csv_field(&group.package),
                    csv_field(
                        group
                            .references
                            .first()
                            .and_then(|r| codes.get(r))
                            .filter(|code| group
                                .references
                                .iter()
                                .all(|r| codes.get(r) == Some(*code)))
                            .map_or("", String::as_str)
                    )
                );
            }
        }
    }

    options.line_ending.apply(out)
}

/// Writes a coordinate with 2 decimal places, the form pick-and-place files use.
fn coord(value: Nm, unit: Unit) -> String {
    let nm_per_unit = unit.nm_per_unit().unsigned_abs();
    let negative = value.as_nm() < 0;
    let abs = value.as_nm().unsigned_abs();
    // Round to 2 decimal places
    let scale = nm_per_unit / 100;
    let hundredths = (abs + scale / 2) / scale;
    let text = format!("{}.{:02}", hundredths / 100, hundredths % 100);
    if negative && hundredths > 0 {
        format!("-{text}")
    } else {
        text
    }
}

/// Writes a rotation with 2 decimal places, in the form `90.00`.
fn rotation(angle: Angle) -> String {
    let normalized = angle.normalized().as_mdeg();
    format!("{}.{:02}", normalized / 1000, (normalized % 1000) / 10)
}

const fn side_word(side: Side) -> &'static str {
    match side {
        Side::Top => "Top",
        Side::Bottom => "Bottom",
    }
}

/// Makes a value containing commas, quotes or line breaks safe as CSV.
fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_model::{Footprint, Sourcing};
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    fn row(reference: &str, x: &str, y: &str, deg: i32, value: &str, package: &str) -> AssemblyRow {
        AssemblyRow {
            reference: reference.into(),
            value: value.into(),
            package: package.into(),
            at: p(x, y),
            rotation: Angle::from_deg(deg),
            side: Side::Top,
            mpn: None,
            manufacturer: None,
            description: None,
        }
    }

    #[test]
    fn tab_separated_layout_is_ref_x_y_rot_value_package() {
        let rows = vec![row("C5", "-3.30", "-5.10", 90, "1pF", "C0201")];
        let text = write_pnp(&rows, &PnpOptions::default());
        assert_eq!(text, "C5\t-3.30\t-5.10\t90.00\t1pF\tC0201\n");
    }

    #[test]
    fn coordinates_are_written_with_two_decimals() {
        let rows = vec![
            row("TP1", "11.25", "-9.75", 0, "", "PAD1,0-2,0"),
            row("C3", "9.05", "-8.20", 270, "10uF", "C0402"),
            row("U3", "0.15", "8.40", 90, "", "SON8"),
        ];
        let text = write_pnp(&rows, &PnpOptions::default());
        assert!(
            text.contains("TP1\t11.25\t-9.75\t0.00\t\tPAD1,0-2,0\n"),
            "{text}"
        );
        assert!(text.contains("C3\t9.05\t-8.20\t270.00\t10uF\tC0402\n"));
        assert!(text.contains("U3\t0.15\t8.40\t90.00\t\tSON8\n"));
    }

    #[test]
    fn zero_coordinate_has_no_negative_sign() {
        let rows = vec![row("J1", "0", "3.75", 0, "", "HRS")];
        let text = write_pnp(&rows, &PnpOptions::default());
        assert!(text.contains("J1\t0.00\t3.75\t"), "{text}");
        assert!(!text.contains("-0.00"));
    }

    #[test]
    fn rotation_offset_is_applied_for_fab_conventions() {
        let rows = vec![row("U1", "0", "0", 0, "", "QFN")];
        let options = PnpOptions {
            rotation_offset: Angle::DEG_90,
            ..PnpOptions::default()
        };
        assert!(write_pnp(&rows, &options).contains("\t90.00\t"));
    }

    #[test]
    fn rotation_wraps_around() {
        let rows = vec![row("U1", "0", "0", 270, "", "QFN")];
        let options = PnpOptions {
            rotation_offset: Angle::DEG_180,
            ..PnpOptions::default()
        };
        // 270 + 180 = 450 → 90
        assert!(write_pnp(&rows, &options).contains("\t90.00\t"));
    }

    #[test]
    fn jlcpcb_cpl_uses_its_own_columns() {
        let mut r = row("C5", "-3.30", "-5.10", 90, "1pF", "C0201");
        r.side = Side::Bottom;
        let text = write_pnp(&[r], &PnpOptions::jlcpcb());
        assert!(text.starts_with("Designator,Mid X,Mid Y,Layer,Rotation\n"));
        assert!(text.contains("C5,-3.30mm,-5.10mm,Bottom,90.00\n"), "{text}");
    }

    #[test]
    fn csv_format_has_a_header_and_side_column() {
        let text = write_pnp(
            &[row("R1", "1", "2", 0, "10k", "0402")],
            &PnpOptions {
                format: PnpFormat::Csv,
                ..PnpOptions::default()
            },
        );
        assert!(text.starts_with("Reference,X,Y,Rotation,Side,Value,Package\n"));
        assert!(text.contains("R1,1.00,2.00,0.00,Top,10k,0402\n"));
    }

    #[test]
    fn packages_containing_commas_are_quoted_in_csv() {
        // Package names written with a decimal comma exist: "PAD1,0-2,0"
        let text = write_pnp(
            &[row("TP1", "1", "2", 0, "", "PAD1,0-2,0")],
            &PnpOptions {
                format: PnpFormat::Csv,
                ..PnpOptions::default()
            },
        );
        assert!(text.contains(r#""PAD1,0-2,0""#), "{text}");
    }

    #[test]
    fn bom_groups_identical_parts() {
        let mut rows = Vec::new();
        for reference in ["C4", "C7", "C8", "C10", "C15"] {
            let mut r = row(reference, "0", "0", 0, "100nF", "C0201");
            r.mpn = Some("CAP-100N-0201".into());
            r.manufacturer = Some("Acme".into());
            rows.push(r);
        }
        let groups = group_for_bom(&rows);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].quantity(), 5);
        // In natural order (C10 before C15, C4 first)
        assert_eq!(groups[0].references, ["C4", "C7", "C8", "C10", "C15"]);
    }

    #[test]
    fn bom_separates_parts_with_different_mpn() {
        let mut a = row("C1", "0", "0", 0, "2.2uF", "C0201");
        a.mpn = Some("CAP-2U2-0201".into());
        let mut b = row("C3", "0", "0", 0, "10uF", "C0402");
        b.mpn = Some("CAP-10U-0402".into());
        assert_eq!(group_for_bom(&[a, b]).len(), 2);
    }

    #[test]
    fn bom_header_names_every_column() {
        let text = write_bom(
            &[row("R1", "0", "0", 0, "10k", "0402")],
            &BomOptions::default(),
        );
        assert!(
            text.starts_with("Item,Qty,Reference,Value,MPN,Manufacturer,Package,Description\n"),
            "{text}"
        );
    }

    #[test]
    fn bom_quotes_the_reference_list() {
        let rows = vec![
            row("C5", "0", "0", 0, "1pF", "C0201"),
            row("C6", "0", "0", 0, "1pF", "C0201"),
        ];
        let text = write_bom(&rows, &BomOptions::default());
        assert!(text.contains(r#"1,2,"C5, C6",1pF"#), "{text}");
    }

    #[test]
    fn bom_can_emit_a_utf8_bom() {
        let rows = vec![row("R1", "0", "0", 0, "10k", "0402")];
        let with = write_bom(
            &rows,
            &BomOptions {
                utf8_bom: true,
                ..BomOptions::default()
            },
        );
        assert!(with.starts_with('\u{feff}'));
        assert_eq!(with.as_bytes()[..3], [0xEF, 0xBB, 0xBF]);

        let without = write_bom(&rows, &BomOptions::default());
        assert!(!without.starts_with('\u{feff}'));
    }

    #[test]
    fn jlcpcb_bom_uses_its_own_columns() {
        let mut r = row("U1", "0", "0", 0, "MCU48", "QFN48");
        r.mpn = Some("C0402".into());
        let opts = BomOptions {
            format: BomFormat::Jlcpcb,
            ..Default::default()
        };
        assert!(!write_bom(std::slice::from_ref(&r), &opts).contains("C0402"));
        let text = write_bom_with_codes(
            &[r],
            &BomOptions {
                format: BomFormat::Jlcpcb,
                ..BomOptions::default()
            },
            &BTreeMap::from([("U1".into(), "C123456".into())]),
        );
        assert!(text.starts_with("Comment,Designator,Footprint,LCSC Part #\n"));
        assert!(text.contains("MCU48,U1,QFN48,C123456\n"), "{text}");
    }

    #[test]
    fn natural_ordering_puts_c2_before_c10() {
        let rows = vec![
            row("C10", "0", "0", 0, "a", "x"),
            row("C2", "0", "0", 0, "b", "x"),
            row("R1", "0", "0", 0, "c", "x"),
        ];
        let mut sorted = rows;
        sorted.sort_by_key(|row| natural_key(&row.reference));
        let order: Vec<_> = sorted.iter().map(|r| r.reference.as_str()).collect();
        assert_eq!(order, ["C2", "C10", "R1"]);
    }

    #[test]
    fn rows_from_board_skip_dnp_and_translate_to_the_origin() {
        let mut board = Board::new();
        board.outline.push(copperweft_geom::Contour::from_aabb(
            copperweft_geom::Aabb::from_corners(p("0", "0"), p("20", "10")),
        ));
        let fp = board.add_footprint(Footprint::new("C0201"));

        board.add_component(
            Component::new("C1", fp, p("12", "8"))
                .with_value("100nF")
                .with_rotation(Angle::DEG_90),
        );
        let mut dnp = Component::new("C2", fp, p("5", "5"));
        dnp.dnp = true;
        board.add_component(dnp);

        let rows = rows_from_board(&board);
        assert_eq!(rows.len(), 1, "DNP is left out");
        assert_eq!(rows[0].reference, "C1");
        assert_eq!(rows[0].package, "C0201");
        // The origin is the board centre (10, 5), so the relative position is (2, 3)
        assert_eq!(rows[0].at, p("2", "3"));
        assert_eq!(rows[0].rotation, Angle::DEG_90);
    }

    #[test]
    fn sourcing_information_reaches_the_bom() {
        let mut board = Board::new();
        let fp = board.add_footprint(Footprint::new("QFN48"));
        let mut component = Component::new("U1", fp, Point::ORIGIN).with_value("MCU48-R");
        component.sourcing = Some(Sourcing {
            mpn: Some("MCU48-R".into()),
            manufacturer: Some("Acme Semiconductor".into()),
            description: Some("Wireless microcontroller".into()),
            stock: Some(1234),
            catalog: None,
        });
        board.add_component(component);

        let text = write_bom(&rows_from_board(&board), &BomOptions::default());
        assert!(text.contains("MCU48-R"), "{text}");
        assert!(text.contains("Acme Semiconductor"));
        assert!(text.contains("Wireless microcontroller"));
    }

    #[test]
    fn output_is_deterministic() {
        let rows = vec![
            row("C10", "1", "2", 0, "100nF", "0402"),
            row("C2", "3", "4", 90, "100nF", "0402"),
        ];
        assert_eq!(
            write_pnp(&rows, &PnpOptions::default()),
            write_pnp(&rows, &PnpOptions::default())
        );
        assert_eq!(
            write_bom(&rows, &BomOptions::default()),
            write_bom(&rows, &BomOptions::default())
        );
    }
}
