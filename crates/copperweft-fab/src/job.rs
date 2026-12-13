//! Writes the Gerber Job File (`.gbrjob`) (DESIGN.md, "Fabrication output").
//!
//! A JSON file from which the fab can read the stackup, board thickness and dimensions mechanically.
//! With it, quoting and setting up the manufacturing conditions are automated, and there is less back-and-forth by email.
//!
//! The minimal form of the format is Header + Overall;
//! here we write the **complete version, including the stackup**.

use core::fmt::Write as _;

use copperweft_geom::Aabb;
use copperweft_model::{Stackup, SurfaceFinish};
use copperweft_units::{Nm, Unit};

/// The contents of a job file.
#[derive(Debug, Clone, PartialEq)]
pub struct JobFile {
    pub project_id: String,
    pub version: String,
    pub creation_date: Option<String>,
    pub size: Aabb,
    pub stackup: Stackup,
}

impl JobFile {
    pub fn new(project_id: impl Into<String>, size: Aabb, stackup: Stackup) -> Self {
        Self {
            project_id: project_id.into(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            creation_date: None,
            size,
            stackup,
        }
    }

    pub fn with_creation_date(mut self, date: impl Into<String>) -> Self {
        self.creation_date = Some(date.into());
        self
    }
}

/// Writes the JSON of a `.gbrjob`.
///
/// Assembled by hand so as not to add a dependency. The structure is fixed and the nesting is shallow,
/// so this is easier to follow than bringing in a serializer.
pub fn write_job(job: &JobFile) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");

    // ── Header ──
    out.push_str("    \"Header\": {\n");
    out.push_str("        \"Comment\": \"All values are metric (mm)\",\n");
    if let Some(date) = &job.creation_date {
        let _ = writeln!(out, "        \"CreationDate\": {},", json_string(date));
    }
    out.push_str("        \"GenerationSoftware\": {\n");
    out.push_str("            \"Application\": \"Copperweft\",\n");
    out.push_str("            \"Vendor\": \"Copperweft contributors\",\n");
    let _ = writeln!(
        out,
        "            \"Version\": {}",
        json_string(&job.version)
    );
    out.push_str("        },\n");
    // One board, not a panel of them
    out.push_str("        \"Part\": \"Single\"\n");
    out.push_str("    },\n");

    // ── Overall ──
    out.push_str("    \"Overall\": {\n");
    let _ = writeln!(
        out,
        "        \"BoardThickness\": {},",
        number(job.stackup.total_thickness())
    );
    let _ = writeln!(
        out,
        "        \"LayerNumber\": {},",
        job.stackup.copper_count()
    );
    out.push_str("        \"Name\": {\n");
    let _ = writeln!(
        out,
        "            \"ProjectId\": {}",
        json_string(&job.project_id)
    );
    out.push_str("        },\n");
    out.push_str("        \"Size\": {\n");
    let _ = writeln!(out, "            \"X\": {},", number(job.size.width()));
    let _ = writeln!(out, "            \"Y\": {}", number(job.size.height()));
    out.push_str("        }\n");
    out.push_str("    },\n");

    // ── Material stackup (an extension the minimal form does not have; it helps the fab automate quoting) ──
    out.push_str("    \"MaterialStackup\": [\n");
    let mut entries: Vec<String> = Vec::new();
    for (index, copper) in job.stackup.copper.iter().enumerate() {
        entries.push(format!(
            "        {{ \"Type\": \"Copper\", \"Name\": {}, \"Thickness\": {} }}",
            json_string(&copper.name),
            number(copper.thickness)
        ));
        if let Some(dielectric) = job.stackup.dielectrics.get(index) {
            entries.push(format!(
                "        {{ \"Type\": \"Dielectric\", \"Name\": {}, \"Thickness\": {}, \"DielectricConstant\": {} }}",
                json_string(&dielectric.name),
                number(dielectric.thickness),
                format_f64(dielectric.epsilon_r)
            ));
        }
    }
    out.push_str(&entries.join(",\n"));
    out.push_str("\n    ],\n");

    let _ = writeln!(
        out,
        "    \"DesignRules\": {{ \"Layers\": {} }},",
        job.stackup.copper_count()
    );
    let _ = writeln!(
        out,
        "    \"SurfaceFinish\": {}",
        json_string(finish_word(job.stackup.finish))
    );

    out.push_str("}\n");
    out
}

/// Writes a length as a number in mm. Trailing zeros are dropped.
fn number(value: Nm) -> String {
    let text = format!("{:.6}", value.to_f64(Unit::Mm));
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn format_f64(value: f64) -> String {
    let text = format!("{value:.4}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

const fn finish_word(finish: SurfaceFinish) -> &'static str {
    match finish {
        SurfaceFinish::Hasl => "HASL",
        SurfaceFinish::LeadFreeHasl => "HASL(LeadFree)",
        SurfaceFinish::Enig => "ENIG",
        SurfaceFinish::Osp => "OSP",
        SurfaceFinish::ImmersionSilver => "Immersion silver",
        SurfaceFinish::ImmersionTin => "Immersion tin",
    }
}

/// Escapes a value as a JSON string.
fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_geom::Point;
    use copperweft_model::{CopperLayerDef, DielectricDef};
    use copperweft_units::mm;

    fn four_layer() -> Stackup {
        Stackup {
            copper: vec![
                CopperLayerDef {
                    name: "L1".into(),
                    thickness: mm("0.035").unwrap(),
                },
                CopperLayerDef {
                    name: "L2".into(),
                    thickness: mm("0.0152").unwrap(),
                },
                CopperLayerDef {
                    name: "L3".into(),
                    thickness: mm("0.0152").unwrap(),
                },
                CopperLayerDef {
                    name: "L4".into(),
                    thickness: mm("0.035").unwrap(),
                },
            ],
            dielectrics: vec![
                DielectricDef {
                    name: "Prepreg".into(),
                    thickness: mm("0.21").unwrap(),
                    epsilon_r: 4.2,
                    loss_tangent: None,
                },
                DielectricDef {
                    name: "Core".into(),
                    thickness: mm("0.4").unwrap(),
                    epsilon_r: 4.4,
                    loss_tangent: None,
                },
                DielectricDef {
                    name: "Prepreg".into(),
                    thickness: mm("0.21").unwrap(),
                    epsilon_r: 4.2,
                    loss_tangent: None,
                },
            ],
            finish: SurfaceFinish::Enig,
        }
    }

    fn board_size() -> Aabb {
        Aabb::from_corners(
            Point::new(mm("-15.25").unwrap(), mm("-10.125").unwrap()),
            Point::new(mm("15.25").unwrap(), mm("10.125").unwrap()),
        )
    }

    fn four_layer_job() -> JobFile {
        JobFile::new("demo_main_board", board_size(), four_layer())
            .with_creation_date("2026-01-01T00:00:00Z")
    }

    #[test]
    fn overall_states_thickness_layers_and_size() {
        let text = write_job(&four_layer_job());
        assert!(text.contains(r#""BoardThickness": 0.9204"#), "{text}");
        assert!(text.contains(r#""LayerNumber": 4"#));
        assert!(text.contains(r#""ProjectId": "demo_main_board""#));
        assert!(text.contains(r#""X": 30.5"#));
        assert!(text.contains(r#""Y": 20.25"#));
    }

    #[test]
    fn header_declares_the_generating_software() {
        let text = write_job(&four_layer_job());
        assert!(text.contains(r#""Application": "Copperweft""#));
        assert!(text.contains(r#""CreationDate": "2026-01-01T00:00:00Z""#));
        assert!(text.contains(r#""Part": "Single""#));
    }

    #[test]
    fn output_is_valid_json() {
        // Without adding a dependency, mechanically check only that brackets and quotes are balanced
        let text = write_job(&four_layer_job());
        let mut depth_brace = 0i32;
        let mut depth_bracket = 0i32;
        let mut in_string = false;
        let mut escaped = false;
        for ch in text.chars() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                '{' => depth_brace += 1,
                '}' => depth_brace -= 1,
                '[' => depth_bracket += 1,
                ']' => depth_bracket -= 1,
                _ => {}
            }
            assert!(
                depth_brace >= 0 && depth_bracket >= 0,
                "closed too many times"
            );
        }
        assert_eq!(depth_brace, 0, "a brace is not closed");
        assert_eq!(depth_bracket, 0, "a square bracket is not closed");
        assert!(!in_string, "a string is not closed");
    }

    #[test]
    fn material_stackup_alternates_copper_and_dielectric() {
        let text = write_job(&four_layer_job());
        let start = text.find("\"MaterialStackup\"").expect("stackup");
        let section = &text[start..];
        // 4 copper layers + 3 dielectric layers
        assert_eq!(section.matches(r#""Type": "Copper""#).count(), 4);
        assert_eq!(section.matches(r#""Type": "Dielectric""#).count(), 3);
        // Order: L1, Prepreg, L2, Core, L3, Prepreg, L4
        let l1 = section.find(r#""Name": "L1""#).unwrap();
        let prepreg = section.find(r#""Name": "Prepreg""#).unwrap();
        let l2 = section.find(r#""Name": "L2""#).unwrap();
        assert!(
            l1 < prepreg && prepreg < l2,
            "copper and dielectric alternate"
        );
    }

    #[test]
    fn dielectric_constant_is_included_for_impedance_work() {
        let text = write_job(&four_layer_job());
        assert!(text.contains(r#""DielectricConstant": 4.2"#), "{text}");
        assert!(text.contains(r#""DielectricConstant": 4.4"#));
    }

    #[test]
    fn surface_finish_is_declared() {
        assert!(write_job(&four_layer_job()).contains(r#""SurfaceFinish": "ENIG""#));

        let mut job = four_layer_job();
        job.stackup.finish = SurfaceFinish::LeadFreeHasl;
        assert!(write_job(&job).contains(r#""SurfaceFinish": "HASL(LeadFree)""#));
    }

    #[test]
    fn strings_are_escaped() {
        let job = JobFile::new(r#"proj "quoted" \ back"#, board_size(), four_layer());
        let text = write_job(&job);
        assert!(text.contains(r#""proj \"quoted\" \\ back""#), "{text}");
    }

    #[test]
    fn numbers_drop_trailing_zeros() {
        assert_eq!(number(mm("0.9204").unwrap()), "0.9204");
        assert_eq!(number(mm("30.5").unwrap()), "30.5");
        assert_eq!(number(mm("1").unwrap()), "1");
        assert_eq!(number(Nm::ZERO), "0");
    }

    #[test]
    fn two_layer_board_is_described_correctly() {
        let stackup = Stackup {
            copper: vec![
                CopperLayerDef {
                    name: "F.Cu".into(),
                    thickness: mm("0.035").unwrap(),
                },
                CopperLayerDef {
                    name: "B.Cu".into(),
                    thickness: mm("0.035").unwrap(),
                },
            ],
            dielectrics: vec![DielectricDef {
                name: "FR4".into(),
                thickness: mm("1.53").unwrap(),
                epsilon_r: 4.5,
                loss_tangent: None,
            }],
            finish: SurfaceFinish::Hasl,
        };
        let text = write_job(&JobFile::new("two_layer", board_size(), stackup));
        assert!(text.contains(r#""LayerNumber": 2"#));
        assert!(text.contains(r#""BoardThickness": 1.6"#));
    }

    #[test]
    fn output_is_deterministic() {
        assert_eq!(write_job(&four_layer_job()), write_job(&four_layer_job()));
    }
}
