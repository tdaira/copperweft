//! Inspect one immutable import candidate. Confirmation saves exactly what was checked.
use super::{Project, project, save_new, settings, warning};
use copperweft_i18n::tr_key;
use copperweft_io_kicad::{Node, inspect_board, parse_file, read_linked_sheet};
use copperweft_model::{Board, Schematic, Symbol};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Level {
    Error,
    Loss,
    Change,
    Check,
}
use Level::{Change, Check, Error, Loss};

#[derive(Serialize)]
pub(super) struct Finding {
    pub level: Level,
    pub source: String,
    pub code: &'static str,
    pub message: String,
    pub count: usize,
    pub locations: Vec<String>,
}

#[derive(Default)]
struct Findings(Vec<Finding>);

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Findings {
    fn add(
        &mut self,
        path: &Path,
        level: Level,
        code: &'static str,
        message: &str,
        count: usize,
        at: &str,
    ) {
        if count == 0 {
            return;
        }
        let source = filename(path);
        if let Some(row) = self.0.iter_mut().find(|r| {
            r.code == code && r.message == message && r.source == source && r.level == level
        }) {
            row.count += count;
            if !at.is_empty() {
                row.locations.push(at.to_owned());
            }
        } else {
            self.0.push(Finding {
                source,
                level,
                code,
                message: message.to_owned(),
                count,
                locations: if at.is_empty() {
                    Vec::new()
                } else {
                    vec![at.to_owned()]
                },
            });
        }
    }
    fn error(&mut self, path: &Path, msg: &str) {
        self.add(path, Error, "invalid_input", msg, 1, "");
    }

    fn file(&mut self, path: &Path, required: bool) -> Option<String> {
        match std::fs::read_to_string(path) {
            Ok(s) => Some(s),
            Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                self.error(path, &e.to_string());
                None
            }
        }
    }

    fn custom_rules(&mut self, path: &Path) {
        let Some(text) = self.file(path, false) else {
            return;
        };
        // A .kicad_dru contains several top-level expressions, including comments.
        match parse_file(&format!("(rules\n{text}\n)")) {
            Ok(doc) => {
                for item in doc.items().iter().skip(1).filter(|n| !n.is("version")) {
                    self.add(
                        path,
                        Loss,
                        "custom_rule",
                        tr_key!("Custom design rules omitted"),
                        1,
                        word(item, 1).unwrap_or("rule"),
                    );
                }
            }
            Err(e) => self.error(path, &e),
        }
    }

    fn board(&mut self, path: &Path) -> Option<Board> {
        let text = self.file(path, true)?;
        let root = match parse_file(&text) {
            Ok(v) => v,
            Err(e) => {
                self.error(path, &e);
                return None;
            }
        };
        let mut count = |level, code, message, n| self.add(path, level, code, message, n, "");
        let stack = root.get("setup").and_then(|s| s.get("stackup"));
        if let Some(stack) = stack {
            if matches!(field(stack, "copper_finish"), None | Some("None")) {
                count(
                    Change,
                    "default_finish",
                    tr_key!("Unspecified finish uses HASL"),
                    1,
                );
            }
            for layer in stack.all("layer") {
                let plies = layer
                    .items()
                    .iter()
                    .filter(|i| i.word() == Some("addsublayer"))
                    .count();
                if plies > 0 {
                    count(
                        Change,
                        "merged_plies",
                        tr_key!("Dielectric plies combined"),
                        plies + 1,
                    );
                }
                if matches!(field(layer, "type"), Some("prepreg" | "core"))
                    && layer.get("epsilon_r").is_none()
                {
                    count(
                        Change,
                        "default_permittivity",
                        tr_key!("Default dielectric permittivity"),
                        1,
                    );
                }
            }
        } else {
            count(
                Change,
                "default_stackup",
                tr_key!("Standard stackup used"),
                1,
            );
        }
        for n in root.items() {
            let kind = word(n, 0).unwrap_or("");
            let layer = field(n, "layer").unwrap_or("");
            if copperweft_io_kicad::rejected_graphic_layer(n).is_some() || n.is("gr_curve") {
                continue;
            }
            match kind {
                "arc" => count(Change, "arc", tr_key!("Arcs converted to polylines"), 1),
                "gr_circle" | "gr_arc" if layer == "Edge.Cuts" => count(
                    Change,
                    "edge_curve",
                    tr_key!("Curved edges converted to polylines"),
                    1,
                ),
                "gr_text" if layer.ends_with(".Cu") => {
                    count(Loss, "copper_text", tr_key!("Copper text omitted"), 1)
                }
                "dimension" | "target" | "barcode" | "image" | "group" => {
                    count(Loss, "drawing", tr_key!("Drawings or groups omitted"), 1)
                }
                k if k.starts_with("gr_") && layer != "Edge.Cuts" => {
                    count(Loss, "drawing", tr_key!("Drawings or groups omitted"), 1)
                }
                "zone" if n.get("attr").is_some_and(|a| a.get("teardrop").is_some()) => {
                    count(Loss, "teardrop", tr_key!("Generated teardrops omitted"), 1)
                }
                "zone" => {
                    if n.get("placement")
                        .is_some_and(|p| field(p, "enabled") == Some("yes"))
                    {
                        count(
                            Loss,
                            "placement_rule",
                            tr_key!("Sheet placement rules omitted"),
                            1,
                        );
                    }
                    if n.get("keepout").is_none() && n.get("layers").is_some() {
                        count(Change, "split_zone", tr_key!("Zones split by layer"), 1);
                    }
                }
                "footprint" => {
                    let mut courtyard = false;
                    for item in n.items() {
                        let Some(kind) =
                            word(item, 0).filter(|k| k.starts_with("fp_") || *k == "barcode")
                        else {
                            continue;
                        };
                        let layer = field(item, "layer").unwrap_or("");
                        if item.get("layers").is_some_and(|ls| {
                            ls.items().len() > 1
                                && ls.items()[1..].iter().all(|v| {
                                    v.word().is_some_and(|l| {
                                        [".Cu", ".Mask", ".Paste"].iter().any(|s| l.ends_with(s))
                                    })
                                })
                        }) {
                            continue;
                        }
                        if layer == "Edge.Cuts"
                            || [".Mask", ".Paste", ".Cu"]
                                .iter()
                                .any(|suffix| layer.ends_with(suffix))
                        {
                            continue;
                        }
                        if matches!(
                            kind,
                            "fp_line" | "fp_rect" | "fp_poly" | "fp_circle" | "fp_arc"
                        ) {
                            if layer.ends_with(".CrtYd") {
                                courtyard = true;
                                continue;
                            }
                            if layer.ends_with(".SilkS") {
                                continue;
                            }
                        }
                        count(
                            Loss,
                            "footprint_drawing",
                            tr_key!("Drawings or groups omitted"),
                            1,
                        );
                    }
                    if courtyard {
                        count(
                            Change,
                            "courtyard",
                            tr_key!("Courtyards converted to bounding boxes"),
                            1,
                        );
                    }
                    if let Some(attr) = n.get("attr") {
                        for a in attr.items() {
                            match a.word() {
                                Some("exclude_from_bom") => count(
                                    Loss,
                                    "bom_exclusion",
                                    tr_key!("BOM exclusions omitted"),
                                    1,
                                ),
                                Some("exclude_from_pos_files") => count(
                                    Loss,
                                    "placement_exclusion",
                                    tr_key!("Placement exclusions omitted"),
                                    1,
                                ),
                                _ => {}
                            }
                        }
                    }
                    count(
                        Loss,
                        "footprint_properties",
                        tr_key!("Custom footprint properties omitted"),
                        n.all("property")
                            .filter(|p| {
                                // The library ID is replaced with a project-local name;
                                // a nonempty Footprint field is therefore still a loss.
                                let value = word(p, 2);
                                match word(p, 1) {
                                    Some("Reference" | "Value") => false,
                                    Some("Description") if value == field(n, "descr") => false,
                                    _ => value.is_some_and(|s| !s.is_empty()),
                                }
                            })
                            .count(),
                    );
                }
                _ => {}
            }
        }
        match inspect_board(&root) {
            Ok(b) => Some(b),
            Err(errors) => {
                for (at, e) in errors {
                    self.add(path, Error, "board_item", &e, 1, &at);
                }
                None
            }
        }
    }

    fn sheet(
        &mut self,
        path: &Path,
        linked: bool,
        board: Option<&Board>,
    ) -> Option<(Vec<Symbol>, Schematic)> {
        let text = self.file(path, linked)?;
        let root = match parse_file(&text) {
            Ok(root) => root,
            Err(e) => {
                self.add(
                    path,
                    if linked { Error } else { Loss },
                    "sheet_unreadable",
                    &e,
                    1,
                    "",
                );
                return None;
            }
        };
        let sheets = root.all("sheet").count();
        if !linked {
            self.add(
                path,
                Loss,
                "sheet_skipped",
                tr_key!("Schematic omitted in board-only mode"),
                1,
                "",
            );
            self.add(
                path,
                Loss,
                "hierarchy",
                tr_key!("Hierarchical sheets omitted"),
                sheets,
                "",
            );
            return None;
        }
        if sheets > 0 {
            self.add(
                path,
                Loss,
                "hierarchy",
                tr_key!("Hierarchical sheets flattened into one sheet. Child drawings and wiring omitted"),
                sheets,
                "",
            );
        }
        let mut wire_count = 0;
        for n in root.items() {
            match word(n, 0) {
                Some("wire" | "bus" | "bus_entry") => wire_count += 1,
                Some("symbol") => {
                    let r = n
                        .all("property")
                        .find(|p| word(p, 1) == Some("Reference"))
                        .and_then(|p| word(p, 2))
                        .unwrap_or("");
                    if r.starts_with('#') || field(n, "on_board") == Some("no") {
                        self.add(
                            path,
                            Loss,
                            "schematic_only",
                            tr_key!("Power or schematic-only symbols omitted"),
                            1,
                            r,
                        );
                    }
                }
                Some(
                    "text" | "text_box" | "image" | "rectangle" | "arc" | "polyline" | "circle"
                    | "label" | "global_label" | "hierarchical_label" | "no_connect" | "junction",
                ) => {
                    self.add(
                        path,
                        Loss,
                        "annotations",
                        tr_key!("Sheet labels, marks or drawings omitted"),
                        1,
                        "",
                    );
                }
                _ => {}
            }
        }
        self.add(
            path,
            Loss,
            "sheet_wiring",
            tr_key!("Wire paths omitted. Connectivity comes from the PCB"),
            wire_count,
            "",
        );
        let grouped = root
            .all("symbol")
            .filter(|s| field(s, "unit").is_some_and(|u| u != "1"))
            .count();
        let result = if sheets > 0 {
            copperweft_io_kicad::read_hierarchy(path, root, board?)
        } else {
            read_linked_sheet(&text, board?)
        };
        match result {
            Ok((symbols, sheet)) => {
                self.add(
                    path,
                    Change,
                    "grouped_units",
                    tr_key!("Multiple units grouped by reference"),
                    grouped,
                    "",
                );
                Some((symbols, sheet))
            }
            Err(e) => {
                self.error(path, &e);
                None
            }
        }
    }

    fn project(
        &mut self,
        path: &Path,
        requested: bool,
        board: Option<&mut Board>,
        differences: &mut super::ProjectLimits,
    ) -> project::Settings {
        let Some(text) = self.file(path, requested) else {
            self.add(
                path,
                Change,
                "default_rules",
                tr_key!("Copperweft rule defaults used"),
                1,
                "",
            );
            return project::Settings::default();
        };
        let doc: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                self.error(path, &format!("invalid project JSON: {e}"));
                return project::Settings::default();
            }
        };
        if !doc.is_object() {
            self.error(path, "expected a JSON object for the KiCad project");
            return project::Settings::default();
        }
        for path_key in [
            "/board",
            "/board/design_settings",
            "/board/design_settings/rules",
        ] {
            if doc.pointer(path_key).is_some_and(|v| !v.is_object()) {
                self.error(path, &format!("expected an object at {path_key}"));
                return project::Settings::default();
            }
        }
        let rules = doc
            .pointer("/board/design_settings/rules")
            .and_then(Value::as_object);
        if rules.is_none_or(|r| r.is_empty()) || doc.get("net_settings").is_none() {
            self.add(
                path,
                Change,
                "default_rules",
                tr_key!("Copperweft rule defaults used"),
                1,
                "",
            );
        }
        if let Some(rules) = rules {
            for (key, v) in rules {
                if !matches!(
                    key.as_str(),
                    "min_copper_edge_clearance"
                        | "min_hole_to_hole"
                        | "min_through_hole_diameter"
                        | "min_via_annular_width"
                        | "min_track_width"
                        | "min_via_diameter"
                        | "min_clearance"
                ) && !v.is_null()
                {
                    if matches!(key.as_str(), "max_error" | "use_height_for_length_calcs") {
                        self.add(
                            path,
                            Change,
                            "default_setting",
                            tr_key!("Copperweft rule defaults used"),
                            1,
                            key,
                        );
                        continue;
                    }
                    self.add(
                        path,
                        Loss,
                        "unsupported_rule",
                        tr_key!("Board rules omitted"),
                        1,
                        key,
                    );
                }
            }
        }
        if let Some(classes) = doc
            .pointer("/net_settings/classes")
            .and_then(Value::as_array)
        {
            for c in classes {
                for k in [
                    "diff_pair_width",
                    "diff_pair_gap",
                    "diff_pair_via_gap",
                    "microvia_diameter",
                    "microvia_drill",
                ] {
                    if !c[k].is_null() {
                        self.add(
                            path,
                            Loss,
                            "class_rule",
                            tr_key!("Net class fields omitted"),
                            1,
                            &format!("{} / {k}", c["name"]),
                        );
                    }
                }
            }
        }
        match settings(&doc, board.unwrap_or(&mut Board::new()), differences) {
            Ok(v) => v,
            Err(e) => {
                self.error(path, &e);
                project::Settings::default()
            }
        }
    }
}
fn word(n: &Node, i: usize) -> Option<&str> {
    n.items().get(i)?.word()
}
fn field<'a>(n: &'a Node, key: &str) -> Option<&'a str> {
    word(n.get(key)?, 1)
}

/// Only the comparison uses the less restrictive project minima. The saved
/// project, error count, board markers and export checks use the full profile.
fn compare_limits(
    board: &Board,
    settings: &project::Settings,
    items: &[copperweft_drc::DrcItem],
    report: &copperweft_drc::DrcReport,
    limits: &super::ProjectLimits,
    summary: &mut Value,
) {
    if !limits.unavailable.is_empty() {
        summary["project_estimate_unavailable"] = json!(limits.unavailable);
        return;
    }
    let differences = &limits.differences;
    let mut by_rule = std::collections::BTreeMap::new();
    for v in report.errors() {
        match v.constraint {
            // Connectivity has its own list in KiCad. Open via process checks
            // belong to the factory profile, and class sizes are routing defaults.
            "unconnected" | "via_to_mask" | "via_in_pad" | "fab_clearance" | "fab_track_width" => {
                continue;
            }
            "track_width" | "via_diameter" => continue,
            key => *by_rule.entry(key).or_insert(0usize) += 1,
        }
    }

    // Check explicit minima directly, even where the manufacturing check
    // reported a narrower factory constraint or allowed a neck-down.
    by_rule.insert(
        "track_width",
        board
            .tracks
            .values()
            .filter(|t| t.width < limits.track_width)
            .count(),
    );
    by_rule.insert(
        "via_diameter",
        board
            .vias
            .values()
            .filter(|v| v.diameter < limits.via_diameter)
            .count(),
    );
    let count = |key: &str| report.errors().filter(|v| v.constraint == key).count();
    let affected: Vec<_> = differences
        .iter()
        .filter(|d| count(d.constraint) > 0)
        .collect();

    let mut rules = crate::Rules::from_stored(&settings.rules).board_rules(board);
    for d in &affected {
        // At zero edge clearance KiCad still rejects copper touching Edge.Cuts.
        *(d.field)(&mut rules.fab) = if d.constraint == "edge_clearance" && d.project.is_zero() {
            copperweft_units::Nm::new(1)
        } else {
            d.project
        };
    }
    let outline = copperweft_drc::BoardOutline::new(board.outline.clone());
    let input = copperweft_drc::DrcInput::new(items, &rules, board.stackup.copper_count())
        .with_outline(&outline);
    let mut keys: Vec<_> = affected.iter().map(|d| d.constraint).collect();
    // KiCad 10 reports a 501 nm shortfall but accepts 500 nm.
    let clearance = (!board.components.is_empty() || count("clearance") > 0).then_some(
        copperweft_drc::ClearanceComparison {
            tolerance: copperweft_units::Nm::new(500),
            hole_gap: limits.hole_gap,
            board_minimum: limits.clearance,
        },
    );
    if clearance.is_some() {
        keys.push("clearance");
    }
    let counts = copperweft_drc::comparison_error_counts(&input, &keys, clearance);
    for key in keys {
        by_rule.insert(key, counts.get(key).copied().unwrap_or(0));
    }
    let starved = super::thermal::starved(board, items, limits.min_spokes);
    if !starved.is_empty() {
        by_rule.insert("starved_thermal", starved.len());
        summary["starved_thermal"] = Value::Array(starved);
    }
    by_rule.retain(|key, v| {
        let severity_key = match *key {
            "edge_clearance" => "copper_edge_clearance",
            "hole_size" => "drill_out_of_range",
            "keepout" | "disallow" => "items_not_allowed",
            other => other,
        };
        *v > 0 && !limits.non_errors.contains(severity_key)
    });
    summary["project_drc_errors"] = json!(by_rule.values().sum::<usize>());
    summary["project_errors_by_rule"] = json!(by_rule);
    let rows: Vec<_> = affected
        .into_iter()
        .map(|d| {
            let total = count(d.constraint);
            let project = counts.get(d.constraint).copied().unwrap_or(0);
            json!({
                "constraint": d.constraint,
                "project_limit": d.project,
                "fabrication_limit": d.fabrication,
                "at_project_limit": project,
                "at_fabrication_limit": total,
                "fabrication_only": total.saturating_sub(project)
            })
        })
        .collect();
    if !rows.is_empty() {
        summary["limit_comparison"] = Value::Array(rows);
    }
}

struct Candidate {
    board: Board,
    settings: project::Settings,
    symbols: Vec<Symbol>,
    schematic: Schematic,
}

pub(crate) struct Preview {
    pub input: PathBuf,
    pub(super) findings: Vec<Finding>,
    pub summary: Value,
    candidate: Option<Candidate>,
}

impl Preview {
    pub(super) fn read(input: &Path) -> Self {
        let mut issues = Findings::default();
        let extension = input.extension().and_then(|s| s.to_str());
        let mut candidate = None;
        let mut summary = json!({});
        if matches!(extension, Some("kicad_pcb" | "kicad_pro" | "kicad_sch")) {
            let mut board = issues.board(&input.with_extension("kicad_pcb"));
            let mut differences = super::ProjectLimits::default();
            let pro = input.with_extension("kicad_pro");
            let settings = if extension == Some("kicad_pcb") {
                if pro.exists() {
                    issues.add(
                        &pro,
                        Loss,
                        "project_skipped",
                        tr_key!("Project rules omitted in PCB-only mode"),
                        1,
                        "",
                    );
                }
                issues.add(
                    input,
                    Change,
                    "default_rules",
                    tr_key!("Copperweft rule defaults used"),
                    1,
                    "",
                );
                project::Settings::default()
            } else {
                issues.project(
                    &pro,
                    extension == Some("kicad_pro"),
                    board.as_mut(),
                    &mut differences,
                )
            };
            issues.custom_rules(&input.with_extension("kicad_dru"));
            let (symbols, schematic) = issues
                .sheet(
                    &input.with_extension("kicad_sch"),
                    extension == Some("kicad_sch"),
                    board.as_ref(),
                )
                .unwrap_or_default();
            if let Some(mut board) = board {
                board.netlist.apply_symbols(|reference| {
                    let instance = schematic.get(reference)?;
                    symbols.iter().find(|s| s.name == instance.symbol)
                });
                project::adopt(&mut board);
                summary = json!({
                    "net_classes":settings.rules.net_classes.as_ref().map_or(0,|c|c.len()),
                    "filled_zones":board.zones.values().filter(|z|z.filled.as_ref().is_some_and(|p|!p.is_empty())).count(),
                    "copper_layers":board.stackup.copper_count(),
                    "components":board.components.len(),"nets":board.netlist.len(),"tracks":board.tracks.len(),"vias":board.vias.len(),
                    "zones":board.zones.len(),"cutouts":board.outline.len().saturating_sub(1),"keepouts":board.keepouts.len(),
                    "schematic_symbols":schematic.symbols.len(),
                    "slots":board.footprints.values().flat_map(|f|&f.pads).filter(|p|p.slot.is_some()).count()
                });
                if !issues.0.iter().any(|r| r.level == Error) {
                    let (items, report) =
                        crate::run_drc(&board, &crate::Rules::from_stored(&settings.rules));
                    for v in report.errors() {
                        issues.add(
                            input,
                            Check,
                            "drc_error",
                            v.constraint,
                            1,
                            &v.location.to_string(),
                        );
                    }
                    if extension != Some("kicad_pcb") && pro.is_file() {
                        compare_limits(
                            &board,
                            &settings,
                            &items,
                            &report,
                            &differences,
                            &mut summary,
                        );
                    }
                    let unrouted = copperweft_drc::ratsnest(&items).len();
                    summary["drc_errors"] = json!(report.errors().count());
                    summary["unrouted"] = json!(unrouted);
                    issues.add(
                        input,
                        Check,
                        "unrouted",
                        tr_key!("Unrouted connections"),
                        unrouted,
                        "",
                    );
                    candidate = Some(Candidate {
                        board,
                        settings,
                        symbols,
                        schematic,
                    });
                }
            }
        } else {
            issues.error(input, "expected .kicad_pcb, .kicad_sch or .kicad_pro");
        }
        issues.0.sort_by_key(|r| r.level);
        Self {
            input: input.to_owned(),
            summary,
            findings: issues.0,
            candidate,
        }
    }
    pub(super) fn blocked(&self) -> bool {
        self.candidate.is_none()
    }
    pub(super) fn needs_approval(&self) -> bool {
        self.findings.iter().any(|r| r.level == Loss)
    }
    pub(super) fn json(&self) -> Value {
        json!({"input":filename(&self.input),"can_import":!self.blocked(),"requires_approval":self.needs_approval(),"findings":self.findings,"summary":self.summary,"warning":warning(),"kicad_drc_compared":false})
    }
    pub(super) fn save(&self, output: &Path, approved: bool) -> Result<Value, String> {
        if self.blocked() || (self.needs_approval() && !approved) {
            let mut msg = if self.blocked() {
                "KiCad import blocked".to_string()
            } else {
                "Review omissions with --check and use --allow-loss to accept them".into()
            };
            for r in &self.findings {
                msg.push_str(&format!(
                    "\n{} / {} × {} — {} {}",
                    r.source,
                    r.code,
                    r.count,
                    r.message,
                    r.locations.join(", ")
                ));
            }
            return Err(msg);
        }
        if output.extension().is_none_or(|e| e != "cwft") {
            return Err("choose a new .cwft directory".into());
        }
        let Candidate {
            board,
            settings,
            symbols,
            schematic,
        } = self.candidate.as_ref().ok_or("no board")?;
        let mut report = self.json();
        report["loss_accepted"] = json!(self.needs_approval() && approved);
        save_new(output, || {
            project::write(
                output,
                &Project {
                    board,
                    settings,
                    symbols,
                    schematic,
                },
            )
            .map_err(|e| e.to_string())?;
            let loaded = project::read(output).map_err(|e| e.to_string())?;
            if &loaded.board != board
                || &loaded.settings != settings
                || &loaded.symbols != symbols
                || &loaded.schematic != schematic
            {
                return Err("saved project differs from import".into());
            }
            std::fs::write(
                output.join("kicad-import.json"),
                serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())
        })?;
        let mut result = self.summary.clone();
        result["project"] = json!(output);
        result["warning"] = json!(warning());
        result["report"] = report;
        Ok(result)
    }
}
