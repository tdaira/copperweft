//! The Copperweft program: the window for designing a board (DESIGN.md, "The
//! window"), and the commands that advance a design without opening it.
//!
//! [`App`] is one open project — the board, where the symbols sit on the
//! schematic, the design rules, the undo history — and every operation on it.
//! The window and the commands ([`cli`]) call the same operations, so a design
//! made with one opens in the other.
//!
//! # What lives where
//!
//! - **This file**: the state of [`App`]; opening and saving; live DRC and ERC;
//!   holding and accepting a routing proposal; the fabrication export; and the
//!   canvas, which turns the mouse and the keys into calls on [`Editor`] and
//!   passes a [`copperweft_render::Scene`] to egui's painter
//! - **The parts of the window**: [`chrome`] (bars and tool rail), [`inspector`]
//!   (right panel), [`design`] and [`sheet_edit`] (the schematic page),
//!   [`view3d`], [`ai`] (the dock for instructing the AI)
//! - **Operations on the design**: [`circuit`] (applying a circuit), [`layout`],
//!   [`board_tools`], [`keepouts`], [`autoplace`], [`antenna`], [`propose`]
//!   (routing), [`tidy`]
//! - **Without a window**: [`cli`] (the commands), [`headless`] (pictures),
//!   [`fetch`], [`kicad_part`], [`share`] (the window and the commands writing
//!   one project)
//!
//! What gets selected, where things snap to, whether something can be undone, and
//! what is drawn in which colour and order live in `copperweft-view` and
//! `copperweft-render`, and are tested without opening a window.

use std::path::{Path, PathBuf};

#[cfg(test)]
use copperweft_edit::Change;
use copperweft_edit::ChangeSet;
use copperweft_i18n::tr;
use copperweft_model::{Board, CopperLayer};
use copperweft_render::RenderOptions;
use copperweft_units::{Nm, Unit, mm};
use copperweft_view::{Camera, Editor, Modifiers, Screen, Tool, Viewport};
use eframe::egui;

mod ai;
mod ai_program;
mod ai_steps;
mod antenna;
mod antenna_design;
mod autoplace;
mod board_tools;
mod channels;
mod chrome;
mod circuit;
mod cli;
mod compact;
mod confirm;
mod dense;
mod density;
mod design;
mod fdtd;
mod fetch;
mod headless;
mod icons;
mod inspector;
mod keepouts;
mod kicad_board;
mod kicad_part;
mod lang;
mod layout;
mod lcsc;
mod library;
mod local_route;
mod mechanical;
mod mouser;
mod mouser_key;
mod pad_form;
mod paint;
mod pin_form;
mod pincheck;
mod power_form;
mod procurement;
mod propose;
mod quit;
mod review_panel;
mod route_progress;
mod share;
mod sheet_edit;
mod signal;
mod signal_form;
#[cfg(test)]
mod tests;
mod theme;
mod tidy;
mod via_form;
mod view3d;

use library::{catalogue, demo_board};
use paint::{narrow, paint, to_egui};

fn main() -> eframe::Result {
    // **The tools that open no window.** The AI works on the design from here (`cli.rs`).
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(
        args.first().map(String::as_str),
        Some("do" | "lib" | "import-kicad" | "guide" | "fetch")
    ) {
        std::process::exit(cli::run(args));
    }
    let (path, demo) = match start(args.first().map(String::as_str)) {
        Start::Window { path, demo } => (path, demo),
        Start::Help => {
            println!("{USAGE}");
            std::process::exit(0);
        }
        Start::Refused(option) => {
            eprintln!("unknown option {option}. {USAGE}");
            std::process::exit(2);
        }
    };
    if let Some(path) = &path
        && !path.exists()
    {
        eprintln!("{}", tr!("{path} does not exist", path = path.display()));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Copperweft",
        options,
        Box::new(move |cc| {
            // **Only the window follows the machine's language.** The tools above
            // have already returned, in English (`lang.rs`).
            lang::apply(&cc.egui_ctx, lang::startup());
            theme::apply(&cc.egui_ctx);
            let mut app = App::open(path, demo);
            // **In the real window, checks run in the background.** Waiting for the check in
            // the first frame after opening freezes a large board until the window appears
            // (see `Drc::background` below).
            app.drc.background = true;
            app.native_dialogs = true;
            app.fit_on_first_layout = true;
            #[cfg(target_os = "macos")]
            quit::install(std::sync::Arc::clone(&app.quit), cc.egui_ctx.clone());
            Ok(Box::new(app))
        }),
    )
}

/// The command line in one line. English, like everything the tools print.
const USAGE: &str = "usage: copperweft-app [<project> | --demo] | \
     do <project> [--library <dir>] <command…> | lib [--library <dir>] <command…> | \
     guide [<topic>] | fetch <https URL> <folder>";

/// What the first argument asks for, when it is not one of the tools.
#[derive(Debug, PartialEq, Eq)]
enum Start {
    /// Open the window, on this project or on the demo board.
    Window { path: Option<PathBuf>, demo: bool },
    /// Print the usage.
    Help,
    /// An option there is none of. **Not taken for a project's name**: an
    /// option put before the verb (`--library <dir> do …`) would open the
    /// window and leave the script that ran it waiting for ever.
    Refused(String),
}

fn start(first: Option<&str>) -> Start {
    match first {
        None => Start::Window {
            path: None,
            demo: false,
        },
        Some("--demo") => Start::Window {
            path: None,
            demo: true,
        },
        Some("--help" | "-h") => Start::Help,
        Some(option) if option.starts_with("--") => Start::Refused(option.to_owned()),
        Some(path) => Start::Window {
            path: Some(PathBuf::from(path)),
            demo: false,
        },
    }
}

struct App {
    board: Board,
    editor: Editor,
    camera: Camera,
    render: RenderOptions,
    path: Option<PathBuf>,
    status: String,
    kicad_dialog: Option<kicad_board::Dialog>,
    /// The project named at start-up exists but could not be read. The status says why;
    /// this says *that*, so that nothing has to recognise the sentence.
    open_failed: bool,
    /// The last [`App::save`] did not write the project.
    save_failed: bool,
    /// The size of the screen as last drawn. Needed for picking.
    view: Viewport,
    grid_mm: String,
    width_mm: String,
    /// The footprint about to be placed, chosen from those in the board.
    footprint: Option<copperweft_model::FootprintId>,
    next_reference: usize,
    /// **Machine output is held as a proposal.** It is accepted after being looked at (DESIGN.md, "Proposals").
    proposal: Option<Proposal>,
    zone_net: Option<copperweft_model::NetId>,
    /// The net chosen for the selected zones in the "Selection" tab. **Not [`Self::zone_net`]**:
    /// it starts from the net the zones have, so that pressing the button changes nothing by surprise.
    zone_choice: Option<copperweft_model::NetId>,
    /// The selected zones are on different nets and none has been chosen for them yet.
    zone_mixed: bool,
    /// The selected zones, and their nets, that `zone_choice` was taken from.
    zones_shown: Vec<(copperweft_model::ZoneId, Option<copperweft_model::NetId>)>,
    from_library: Option<String>,
    new_net: String,
    /// The role about to be given to a net.
    role_choice: copperweft_model::NetRole,
    /// The net, and its role, that `role_choice` was taken from.
    role_shown: Option<(copperweft_model::NetId, copperweft_model::NetRole)>,
    /// The value and part number to give a component (being typed).
    part_value: String,
    part_maker: String,
    part_dnp: bool,
    part_mpn: String,
    /// The filter for the list of "placed components" (kept separately from the footprint list).
    placed_filter: String,
    /// The 2 nets a net tie joins (selection in progress).
    tie: [Option<copperweft_model::NetId>; 2],
    rules: Rules,
    rule_text: [String; 4],
    /// The fabrication limits being typed, in the order of [`Rules::fab_limits`].
    fab_text: [String; 9],
    /// The per-role clearance and track width being typed. Empty: the role
    /// has none of its own.
    role_text: std::collections::BTreeMap<copperweft_model::NetRole, [String; 2]>,
    /// The state of ERC.
    erc: Erc,
    /// The symbols used to check this board. **The project carries them.**
    ///
    /// Looking them up in the machine's library would make the check results differ from machine to machine.
    symbols: Vec<copperweft_model::Symbol>,
    /// The name of the symbol being shown.
    shown_symbol: Option<String>,
    /// Where symbols are imported from. **Not saved**: the path differs per machine,
    /// so writing it to the project would make it a lie when opened on another machine.
    library_path: String,
    /// The check settings. **What was opened is carried along.**
    ///
    /// If saving reset them to the defaults, a person's decision to "ignore this check"
    /// would silently disappear. Do that repeatedly and people stop looking at the checks.
    settings: copperweft_project::Settings,
    /// **Live DRC.** If violations are not visible while routing, the person does not notice until the end.
    ///
    /// It does not run every frame. A board of modest size already has 700 items, and
    /// checking on every repaint makes interaction slow. **Only when the board changes.**
    drc: Drc,
    /// Accumulated wheel amount (points). The fraction short of a notch carries over to the next time.
    wheel: f32,
    /// The width and height of the rectangular board outline (mm, being typed).
    outline_mm: [String; 2],
    /// The number of copper layers being chosen in the overview, until it is
    /// applied. `None` shows the board's own number.
    layers_typed: Option<u8>,
    board_tools: dense::BoardTools,
    /// The board coordinate under the cursor (after snapping). `None` outside the board.
    cursor: Option<copperweft_geom::Point>,
    /// The tab open in the right panel.
    tab: inspector::Tab,
    /// The position, within the window, of the canvas as last drawn.
    ///
    /// Needed to float bars above the canvas and to convert board points to window coordinates.
    canvas_rect: egui::Rect,
    /// Where the button went down, while a box selection is in progress (board and screen coordinates).
    box_from: Option<(copperweft_geom::Point, egui::Pos2)>,
    /// The edit count when last saved (or opened). If it differs, there are unsaved changes.
    saved_edits: u64,
    /// The hidden layers.
    hidden_layers: Vec<CopperLayer>,
    /// The filters for the lists (being typed).
    net_filter: String,
    part_filter: String,
    /// The component copied into the value and part number fields. **When the selection changes, the fields are swapped too.**
    part_shown: Option<copperweft_model::ComponentId>,
    /// The position of the violation selected from the list. Highlighted on the board.
    review_panel: Option<review_panel::Panel>,
    focus_mark: Option<copperweft_geom::Point>,
    /// The table of net names shown on pads, and the state of the board when it was built.
    pin_nets_at: Option<(u64, usize, usize)>,
    /// What was last shown as the window title. The operating system is told only when it changes.
    title_shown: String,
    /// The area the tool bar floating over the board occupied in the previous frame.
    options_rect: Option<egui::Rect>,
    /// Session-only preference for the hint on the layout page.
    layout_hints: bool,
    /// How tall the hint is.
    hint_height: f32,
    /// Where the hint is on the screen, while it is shown.
    hint_rect: Option<egui::Rect>,
    /// The button that is down, or was last, went down on the hint: it edits nothing.
    press_on_hint: bool,
    /// The name being typed while asking where to save.
    save_as: Option<String>,
    /// The path being typed in the "Open" field. `None` when the field is not shown.
    open_as: Option<String>,
    /// The folder the fabrication files were last written to from this window, when the
    /// person chose one. The next "Fabrication files" offers it again.
    fab_chosen: Option<PathBuf>,
    /// Whether to let the person choose with the operating system's file dialog. **Only in the real window.**
    /// Tests and picture output have no screen, so a field inside the window (type a path) stands in.
    native_dialogs: bool,
    /// Fit once the native layout canvas has its actual size, even if the sheet opens first.
    fit_on_first_layout: bool,
    /// "New" was pressed, and we are asking whether the unsaved changes may be discarded.
    confirm_new: bool,
    /// The window was asked to close with unsaved changes, and we are asking what to do ([`confirm`]).
    confirm_close: bool,
    /// The person has answered: the window may close.
    close_allowed: bool,
    /// "Revert to before asking" was pressed, and we are asking whether to go ahead ([`confirm`]).
    confirm_revert: bool,
    /// Whether the system may quit the application ([`quit`]). One for the whole run of the window.
    quit: std::sync::Arc<quit::Quit>,
    /// The schematic. **It holds only where the symbols are placed**; connections are derived from the netlist.
    schematic: copperweft_model::Schematic,
    /// The state of the schematic page.
    sheet: design::SchematicView,
    /// The page being shown (schematic or layout), and the record of how the work proceeds.
    workflow: design::Workflow,
    /// The AI dock. Write an instruction and run the AI.
    ai: ai::AiPanel,
    /// The number of edits that do not go on the undo history (schematic placement, the record).
    /// Counted in order to show the unsaved mark.
    extra_edits: u64,
    /// The 3D preview: whether it is shown, its camera and its picture ([`view3d`]).
    antenna_steps: Vec<antenna_design::TieStep>,
    view3d: view3d::View3d,
    saved_extra: u64,
    /// Which revision of the project the design in hand is based on ([`share`]).
    revision: u64,
    /// When the project's revision was last looked at.
    stamp_checked: Option<std::time::Instant>,
    route_reporter: route_progress::Reporter,
    route_snapshot: Option<route_progress::Snapshot>,
    /// The revision for which the person was told "rewritten elsewhere". The same thing is not said repeatedly.
    stale_told: u64,
    /// The name when running as a tool (such as `board route 8`).
    /// **When this is set, saving happens only if the revision is still the one that was read.**
    writer: Option<String>,
}

/// A bundle of changes produced by the machine, and what is in it.
///
/// **It is not in the board yet.** A person looks at it and decides whether to accept or discard it.
struct Proposal {
    set: ChangeSet,
    diff: copperweft_edit::Diff,
    failed: usize,
    /// Accept or reject, item by item. **Not a choice between taking everything and discarding everything.**
    ///
    /// Machine output is sometimes "90% good and 10% terrible".
    /// Make people discard the whole thing then, and they stop using it.
    keep: Vec<bool>,
}

impl Proposal {
    fn new(board: &Board, set: ChangeSet, failed: usize) -> Self {
        let diff = copperweft_edit::diff(board, &set);
        let keep = vec![true; set.len()];
        Self {
            set,
            diff,
            failed,
            keep,
        }
    }

    /// Only the part that was decided to be accepted.
    fn accepted(&self) -> ChangeSet {
        self.set.accepting(
            self.keep
                .iter()
                .enumerate()
                .filter(|(_, keep)| **keep)
                .map(|(index, _)| index),
        )
    }
}

/// The design rules a person sets by hand.
///
/// # Why they are kept in one place
///
/// The clearance is used in 4 places: DRC, zone fill, autorouting and output.
/// Held separately, they drift apart, so that for example **the value was fixed
/// on screen but tracks are still routed with the old one**. A person edits them in one place.
#[derive(Debug, Clone, PartialEq)]
struct Rules {
    signal_groups: Vec<copperweft_rules::SignalGroup>,
    place_to_fab: bool,
    ai_use_fab: bool,
    require_power_loads: bool,
    stock_quotes: Vec<copperweft_rules::StockQuote>,
    require_quotes: bool,
    pin_tables: Vec<copperweft_rules::PinTable>,
    volumes: Vec<copperweft_rules::Volume>,
    lcsc: Vec<copperweft_rules::LcscPart>,
    loads: std::collections::BTreeMap<String, copperweft_rules::Load>,
    clearance: Nm,
    track_width: Nm,
    via_diameter: Nm,
    via_drill: Nm,
    /// The rules that turn a net's role into design rules.
    ///
    /// **The 4 numbers on screen are only the values for "nets with no role".**
    /// The dimensions for RF and sense lines come from here.
    roles: copperweft_rules::RolePolicy,
    /// Whether the per-role dimensions started from the fine-pitch ones
    /// (`layout::fine_pitch_policy`) and not from the defaults.
    ///
    /// **Held, not read back out of [`Self::roles`]**: a per-role value can be
    /// edited by hand, and after that the roles equal neither starting point.
    fine_pitch: bool,
    /// What the board house can make. Copper below it stops the fabrication files.
    fab: copperweft_rules::FabProfile,
    /// Exceptions written by a person. **Not shown on screen, but carried along.**
    ///
    /// Dropping them would delete the exceptions that were in the file at the time of saving.
    /// What cannot be edited from the screen must not be silently thrown away.
    extra: Vec<copperweft_rules::StoredRule>,
    net_classes: Option<copperweft_rules::NetClasses>,
    /// Pairs of nets that may be joined (net ties). The shorting stub of an inverted-F antenna, for example.
    net_ties: Vec<copperweft_rules::NetTie>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            signal_groups: Default::default(),
            place_to_fab: Default::default(),
            ai_use_fab: Default::default(),
            require_power_loads: Default::default(),
            stock_quotes: Default::default(),
            require_quotes: Default::default(),
            pin_tables: Default::default(),
            volumes: Default::default(),
            lcsc: Default::default(),
            loads: Default::default(),
            clearance: Nm::new(150_000),
            track_width: Nm::new(200_000),
            via_diameter: Nm::new(600_000),
            via_drill: Nm::new(300_000),
            roles: copperweft_rules::RolePolicy::default(),
            fine_pitch: false,
            fab: copperweft_rules::FabProfile::default(),
            extra: Vec::new(),
            net_classes: None,
            net_ties: Vec::new(),
        }
    }
}

impl Rules {
    /// The name a profile carries once its limits are no longer the standard ones.
    const CUSTOM_FAB: &'static str = "Custom";

    /// The per-role dimensions before anyone edits one: the defaults, or the
    /// fine-pitch ones computed from the clearance.
    fn role_baseline(&self) -> copperweft_rules::RolePolicy {
        if self.fine_pitch {
            layout::fine_pitch_policy(self.clearance)
        } else {
            copperweft_rules::RolePolicy::default()
        }
    }

    /// Sets the default clearance. **With fine pitch in force, the per-role caps
    /// follow it**: they were computed from the clearance (`fine_pitch_policy`),
    /// and left behind they would keep power and sense lines at the old value —
    /// wider than the gap between the pins the new one was chosen for.
    ///
    /// **A per-role clearance set by hand stays**: only a value that still is
    /// what the old clearance gave moves to what the new one gives.
    fn set_clearance(&mut self, value: Nm) {
        let before = self.role_baseline();
        self.clearance = value;
        if !self.fine_pitch {
            return;
        }
        let after = self.role_baseline();
        for profile in &mut self.roles.profiles {
            let computed = |policy: &copperweft_rules::RolePolicy| {
                policy.profile(profile.role).map(|found| found.clearance)
            };
            if let (Some(old), Some(new)) = (computed(&before), computed(&after))
                && profile.clearance == old
            {
                profile.clearance = new;
            }
        }
    }

    /// Switches the per-role dimensions between the defaults and the fine-pitch
    /// ones. **They start over from the chosen set**: this is also the way back
    /// from values set by hand.
    fn set_fine_pitch(&mut self, on: bool) {
        self.fine_pitch = on;
        let mut baseline = self.role_baseline();
        // Keep role names disjoint from imported net classes after a reset.
        if let Some(classes) = &self.net_classes {
            baseline.avoid_class_collisions(classes);
        }
        self.roles = baseline;
    }

    /// The clearance and track width a role's nets get: its own where the
    /// policy writes one, the default dimension where it does not.
    fn role_dimensions(&self, role: copperweft_model::NetRole) -> (Nm, Nm) {
        let profile = self.roles.profile(role);
        (
            profile
                .and_then(|profile| profile.clearance)
                .unwrap_or(self.clearance),
            profile
                .and_then(|profile| profile.track_width)
                .unwrap_or(self.track_width),
        )
    }

    /// The roles that carry a clearance or a track width of their own, now or
    /// in either starting set. **A role does not leave the list when its value
    /// is cleared**, or there would be no row left to type it back into.
    fn dimensioned_roles(&self) -> Vec<copperweft_model::NetRole> {
        let own = |policy: &copperweft_rules::RolePolicy, role| {
            policy.profile(role).is_some_and(|profile| {
                profile.class != copperweft_rules::DEFAULT_CLASS
                    && (profile.clearance.is_some() || profile.track_width.is_some())
            })
        };
        let standard = copperweft_rules::RolePolicy::default();
        copperweft_model::NetRole::ALL
            .into_iter()
            .filter(|role| own(&self.roles, *role) || own(&standard, *role))
            .collect()
    }

    /// The fabrication limits as the fields of the "Rules" tab show them, in
    /// the order of [`Self::fab_limits`].
    fn fab_text(&self) -> [String; 9] {
        let mut fab = self.fab.clone();
        Self::fab_limits(&mut fab).map(|limit| millimetres(*limit))
    }

    /// The limits of a profile, in the order the window lists them.
    fn fab_limits(fab: &mut copperweft_rules::FabProfile) -> [&mut Nm; 9] {
        [
            &mut fab.min_track_width,
            &mut fab.min_clearance,
            &mut fab.min_drill,
            &mut fab.min_annular_ring,
            &mut fab.min_edge_clearance,
            &mut fab.min_hole_to_hole,
            &mut fab.min_via_to_track,
            &mut fab.enig_up_to,
            &mut fab.min_via_to_mask,
        ]
    }

    /// Each listed role's own clearance and track width as its fields show
    /// them. Empty where the role has none and takes the default dimension.
    fn role_text(&self) -> std::collections::BTreeMap<copperweft_model::NetRole, [String; 2]> {
        let shown = |value: Option<Nm>| value.map_or_else(String::new, millimetres);
        self.dimensioned_roles()
            .into_iter()
            .map(|role| {
                let profile = self.roles.profile(role);
                (
                    role,
                    [
                        shown(profile.and_then(|profile| profile.clearance)),
                        shown(profile.and_then(|profile| profile.track_width)),
                    ],
                )
            })
            .collect()
    }

    /// Names the fabrication limits after what they are: the standard
    /// profile's name while they equal it, and no longer that name once a
    /// limit differs. A name someone gave to their own limits is kept.
    fn name_fab(&mut self) {
        if let Some(d) = self.fab.jlc_density {
            let base = d.profile();
            self.fab.name.clone_from(&base.name);
            self.fab.name = if self.fab == base {
                base.name
            } else {
                format!("{} +", base.name)
            };
            return;
        }
        let standard = copperweft_rules::FabProfile::default();
        let limits_of = |profile: &copperweft_rules::FabProfile| copperweft_rules::FabProfile {
            name: String::new(),
            ..profile.clone()
        };
        if limits_of(&self.fab) == limits_of(&standard) {
            self.fab.name = standard.name;
        } else if self.fab.name == standard.name || self.fab.name.is_empty() {
            self.fab.name = Self::CUSTOM_FAB.to_owned();
        }
    }

    /// The form passed to DRC. **The default class is filled in completely**:
    /// writing only part of it replaces the class with the rest missing, and DRC fails deep inside.
    ///
    /// On top of the default class built here go the classes and rules
    /// derived from net roles (`copperweft_rules::RolePolicy`).
    /// **The numbers on screen live on as the default class**, so nets with no role
    /// are checked with these values as before.
    fn board_rules(&self, board: &Board) -> copperweft_rules::RuleSet {
        self.stored().for_board(board).unwrap_or_default()
    }

    /// The form that can be saved.
    fn stored(&self) -> copperweft_rules::StoredRules {
        copperweft_rules::StoredRules {
            signal_groups: self.signal_groups.clone(),
            place_to_fab: self.place_to_fab,
            ai_use_fab: self.ai_use_fab,
            require_power_loads: self.require_power_loads,
            stock_quotes: self.stock_quotes.clone(),
            require_quotes: self.require_quotes,
            pin_tables: self.pin_tables.clone(),
            volumes: self.volumes.clone(),
            lcsc: self.lcsc.clone(),
            loads: self.loads.clone(),
            default_class: copperweft_rules::NetClass::new(copperweft_rules::DEFAULT_CLASS)
                .with_clearance(self.clearance)
                .with_track_width(self.track_width)
                .with_via(self.via_diameter, self.via_drill),
            roles: self.roles.clone(),
            rules: self.extra.clone(),
            fine_pitch: Some(self.fine_pitch),
            net_classes: self.net_classes.clone(),
            fab: self.fab.clone(),
            net_ties: self.net_ties.clone(),
        }
    }

    /// Restores from the saved form. **Values that are not written stay at the defaults.**
    fn from_stored(stored: &copperweft_rules::StoredRules) -> Self {
        let fallback = Self::default();
        Self {
            signal_groups: stored.signal_groups.clone(),
            place_to_fab: stored.place_to_fab,
            ai_use_fab: stored.ai_use_fab,
            require_power_loads: stored.require_power_loads,
            stock_quotes: stored.stock_quotes.clone(),
            require_quotes: stored.require_quotes,
            pin_tables: stored.pin_tables.clone(),
            volumes: stored.volumes.clone(),
            lcsc: stored.lcsc.clone(),
            loads: stored.loads.clone(),
            clearance: stored.default_class.clearance.unwrap_or(fallback.clearance),
            track_width: stored
                .default_class
                .track_width
                .unwrap_or(fallback.track_width),
            via_diameter: stored
                .default_class
                .via_diameter
                .unwrap_or(fallback.via_diameter),
            via_drill: stored.default_class.via_drill.unwrap_or(fallback.via_drill),
            roles: stored.roles.clone(),
            // A file from before the flag was written: per-role rules other
            // than the defaults could only have been the fine-pitch ones
            fine_pitch: stored
                .fine_pitch
                .unwrap_or(stored.roles != copperweft_rules::RolePolicy::default()),
            fab: stored.fab.clone(),
            extra: stored.rules.clone(),
            net_classes: stored.net_classes.clone(),
            net_ties: stored.net_ties.clone(),
        }
    }
}

/// A numeric input field. **A value that cannot be read is dropped and the previous value kept.**
///
/// If the setting broke in the middle of typing (at "0.", say), the screen
/// would turn into something else while the person is still typing.
fn length_field(ui: &mut egui::Ui, label: &str, text: &mut String, value: &mut Nm) {
    length_field_named(ui, label, 84.0, text, value);
}

/// [`length_field`] with room for a longer name.
fn length_field_named(
    ui: &mut egui::Ui,
    label: &str,
    name_width: f32,
    text: &mut String,
    value: &mut Nm,
) {
    ui.horizontal(|ui| {
        // Keep the name width the same. **If the left edge of the field shifts from row to row, the numbers are hard to compare**
        ui.add_sized(
            [name_width, 20.0],
            egui::Label::new(egui::RichText::new(label).color(theme::TEXT_DIM))
                .halign(egui::Align::LEFT),
        );
        if ui
            .add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY))
            .changed()
            // (With or without the unit: the field shows "0.2mm", and changing
            // one digit of that must be read like a bare "0.3")
            && let Ok(parsed) = Nm::parse(text, Unit::Mm)
            && parsed > Nm::ZERO
        {
            *value = parsed;
        }
    });
}

/// The state of ERC.
///
/// **Unlike DRC it does not run automatically.** ERC only means something once the symbols
/// are all there; until then the list is nothing but "undecided". It runs when the person presses the button.
#[derive(Default)]
struct Erc {
    report: Option<copperweft_circuit::ErcReport>,
    /// The positions and sentences of the violations. Marked on the board.
    marks: Vec<(copperweft_geom::Point, String)>,
}

/// The state of live DRC.
#[derive(Default)]
struct Drc {
    /// PNG export can omit overlays while retaining check counts in the header.
    hide_overlays: bool,
    on: bool,
    /// Failed revision. Avoid retrying it every frame or reporting stale counts.
    failed: Option<u64>,
    /// The edit count at the last check. None if not checked yet.
    checked: Option<u64>,
    warnings: Vec<copperweft_drc::Violation>,
    marks: Vec<(copperweft_geom::Point, String)>,
    /// **The thin lines for unrouted connections.** A count alone does not say where they remain.
    rats: Vec<(copperweft_geom::Point, copperweft_geom::Point)>,
    /// **Check on another thread, without stopping the window's frames.**
    ///
    /// On a large board a check takes seconds (minutes in an unoptimised build).
    /// Waiting inside a frame keeps the window from appearing right after opening, and freezes the screen on every edit.
    /// In tests it is switched off, so that the result is known on the spot.
    background: bool,
    /// The check running in the background: the edit count when it started, and where the result arrives.
    job: Option<(u64, std::sync::mpsc::Receiver<DrcOutcome>)>,
}

/// The result of one check: the violation marks, and the thin lines for unrouted connections.
type DrcOutcome = (
    Vec<(copperweft_geom::Point, String)>,
    Vec<(copperweft_geom::Point, copperweft_geom::Point)>,
    Vec<copperweft_drc::Violation>,
);

/// Checks the board against the design rules. The window's frame and the background thread take the same path.
fn run_drc(
    board: &copperweft_model::Board,
    rules: &Rules,
) -> (Vec<copperweft_drc::DrcItem>, copperweft_drc::DrcReport) {
    let items = copperweft_drc::items(
        board,
        &board.netlist,
        &copperweft_drc::BoardItems::default(),
    );
    let rules = rules.board_rules(board);
    // **Pass the board outline.** Without it, the check of clearance to the board edge is skipped entirely
    // (the router avoids the edge, but nobody was looking at tracks and vias placed by name)
    let outline = copperweft_drc::BoardOutline::new(board.outline.clone());
    let report = copperweft_drc::check(
        &copperweft_drc::DrcInput::new(&items, &rules, board.stackup.copper_count())
            .with_outline(&outline),
    );
    (items, report)
}

/// Takes only what is shown on the board out of the check result.
fn drc_outcome(board: &copperweft_model::Board, rules: &Rules) -> DrcOutcome {
    let (items, report) = run_drc(board, rules);
    let marks = report
        .errors()
        .map(|violation| (violation.location, violation.message.clone()))
        .collect();
    (
        marks,
        copperweft_drc::ratsnest(&items),
        report.warnings().cloned().collect(),
    )
}

/// The upper bound on how far a zone can cut inward because circles and round ends are approximated by polygons.
const POLYGON_SLACK: Nm = Nm::new(5_000);

/// The amount of one wheel notch (points). The default egui uses to turn 1 line into points.
const WHEEL_NOTCH: f32 = 40.0;

/// A length as a field under a "(mm)" heading shows it: the number alone.
fn millimetres(value: Nm) -> String {
    let text = value.to_string();
    text.strip_suffix("mm").unwrap_or(&text).to_owned()
}

/// A refusal to write the fabrication files, as the bottom bar says it.
fn fab_refusal_told(refusal: &board_tools::FabRefusal) -> String {
    use board_tools::FabRefusal;
    match refusal {
        FabRefusal::Board {
            no_outline: true,
            violations,
        } if violations.is_empty() => tr!(
            "Cannot export: {why}",
            why = tr!("Draw the board outline first")
        ),
        // **Shorts, intrusions into keepouts, copper at the board edge and copper
        // below the fab's minimum stop the output.** Unrouted connections also stop production.
        // A missing outline is said with them, first: everything to fix at once
        FabRefusal::Board {
            no_outline,
            violations,
        } => {
            let blocking: Vec<String> = no_outline
                .then(|| tr!("No board outline").to_owned())
                .into_iter()
                .chain(violations.iter().map(|(rule, count)| {
                    let label = match *rule {
                        "clearance" => tr!("Clearance"),
                        "keepout" => tr!("Keepout"),
                        "fab_track_width" => tr!("Fab minimum track width"),
                        "fab_clearance" => tr!("Fab minimum clearance"),
                        "edge_clearance" => tr!("Board edge"),
                        "via_in_pad" => tr!("Via drill in SMD pad"),
                        "via_to_mask" => tr!("Via drill to mask opening"),
                        other => other,
                    };
                    tr!("{label} violations: {count}", label = label, count = *count)
                }))
                .collect();
            tr!(
                "{violations}. Fix them before exporting",
                violations = blocking.join(tr!(", "))
            )
        }
        FabRefusal::NotAFolder(path) => tr!(
            "Cannot export: {why}",
            why = tr!("{path} is a file, not a folder", path = path.display())
        ),
        FabRefusal::Write(why) => tr!("Cannot export: {why}", why = why),
    }
}

impl App {
    fn open(path: Option<PathBuf>, demo: bool) -> Self {
        if demo {
            let mut app = Self::with(demo_board(), None, tr!("Opened the demo board").into());
            app.drc.on = true;
            app.fit();
            return app;
        }
        // **Only our own format can be opened.** Gerber files are not a design: opening
        // them would mean guessing connections from drawing commands.
        let mut settings = copperweft_project::Settings::default();
        let mut rules = Rules::default();
        let mut symbols = Vec::new();
        let mut schematic = copperweft_model::Schematic::default();
        let mut workflow = design::Workflow::default();
        // The page to show is decided when a project is opened and when a new one is created under a name.
        // A window opened without even a name starts from the board ([`Self::with`]).
        let mut workflow_known = matches!(&path, Some(path) if !path.exists());
        let mut open_failed = false;
        let (board, status) = match &path {
            Some(dir) if copperweft_project::is_project(dir) => {
                match copperweft_project::read(dir) {
                    Ok(loaded) => {
                        let mut status = tr!("Opened {path}", path = dir.display());
                        // Do not open silently when the library side has changed: the
                        // copies that no longer match their record, and the ones the
                        // part library now holds another shape for. Named, not updated.
                        let mut differ: Vec<String> = loaded
                            .drifted
                            .iter()
                            .map(|drifted| drifted.reference.name.clone())
                            .collect();
                        differ.extend(sheet_edit::footprints_differing_from_library(
                            &loaded.board,
                            &ai::library_beside(dir),
                        ));
                        differ.sort();
                        differ.dedup();
                        if !differ.is_empty() {
                            status = format!(
                                "{}: {}",
                                tr!(
                                    "{status} ({count} footprints differ from the library)",
                                    status = status,
                                    count = differ.len()
                                ),
                                differ.join(", ")
                            );
                        }
                        // **Carry the opened settings along.** Saving does not reset them to the defaults.
                        settings = loaded.settings;
                        rules = Rules::from_stored(&settings.rules);
                        symbols = loaded.symbols;
                        schematic = loaded.schematic;
                        workflow = design::Workflow::load(dir);
                        // **A project with a board and no schematic opens on the board.**
                        // Opened on the schematic page, a finished board looks like an empty screen.
                        if schematic.is_empty()
                            && !loaded.board.components.is_empty()
                            && workflow == design::Workflow::default()
                        {
                            workflow.page = design::Page::Layout;
                        }
                        workflow_known = true;
                        (loaded.board, status)
                    }
                    Err(why) => {
                        open_failed = true;
                        (
                            Board::new(),
                            format!(
                                "{}: {why}",
                                tr!("Could not open {path}", path = dir.display())
                            ),
                        )
                    }
                }
            }
            Some(path) if path.exists() => (
                Board::new(),
                tr!(
                    "{path} is not a Copperweft project. Starting with an empty board",
                    path = path.display()
                ),
            ),
            // Given a name that does not exist, assume the intent is to create a new project there.
            Some(path) => (
                Board::new(),
                tr!("Creating a new project at {path}", path = path.display()),
            ),
            None => (Board::new(), tr!("New board").to_string()),
        };
        let revision = path
            .as_deref()
            .map_or(0, |dir| share::Stamp::read(dir).revision);
        let mut app = Self::with(board, path, status);
        app.open_failed = open_failed;
        app.revision = revision;
        app.rules = rules;
        app.symbols = symbols;
        app.schematic = schematic;
        if workflow_known {
            app.workflow = workflow;
        }
        // The width to draw with starts from the project's own rule, too
        app.sync_rule_fields();
        app.settings = settings;
        // **Checks are on from the start.** Routing with them off means neither violations nor
        // unrouted connections are noticed until the end. If it is slow, it can be switched off in the checks tab.
        app.drc.on = true;
        app.fit();
        app
    }

    fn with(board: Board, path: Option<PathBuf>, status: String) -> Self {
        Self {
            board,
            editor: Editor::new(CopperLayer(0), Nm::new(200_000)),
            camera: Camera::default(),
            render: RenderOptions::default(),
            path,
            status,
            kicad_dialog: None,
            open_failed: false,
            save_failed: false,
            view: Viewport::new(1024.0, 768.0),
            grid_mm: "0.05".into(),
            width_mm: "0.2".into(),
            footprint: None,
            next_reference: 0,
            proposal: None,
            zone_net: None,
            zone_choice: None,
            zone_mixed: false,
            zones_shown: Vec::new(),
            from_library: None,
            new_net: String::new(),
            tie: [None, None],
            part_value: String::new(),
            role_choice: copperweft_model::NetRole::Unknown,
            role_shown: None,
            part_maker: String::new(),
            part_dnp: false,
            part_mpn: String::new(),
            placed_filter: String::new(),
            rules: Rules::default(),
            erc: Erc::default(),
            symbols: Vec::new(),
            shown_symbol: None,
            library_path: String::new(),
            settings: copperweft_project::Settings::default(),
            rule_text: ["0.15".into(), "0.2".into(), "0.6".into(), "0.3".into()],
            fab_text: Rules::default().fab_text(),
            role_text: Rules::default().role_text(),
            drc: Drc::default(),
            wheel: 0.0,
            cursor: None,
            outline_mm: ["30".into(), "30".into()],
            layers_typed: None,
            board_tools: Default::default(),
            tab: inspector::Tab::default(),
            canvas_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0)),
            box_from: None,
            saved_edits: 0,
            hidden_layers: Vec::new(),
            net_filter: String::new(),
            part_filter: String::new(),
            part_shown: None,
            review_panel: None,
            focus_mark: None,
            pin_nets_at: None,
            title_shown: String::new(),
            options_rect: None,
            layout_hints: true,
            hint_height: 0.0,
            hint_rect: None,
            press_on_hint: false,
            save_as: None,
            open_as: None,
            fab_chosen: None,
            native_dialogs: false,
            fit_on_first_layout: false,
            confirm_new: false,
            confirm_close: false,
            close_allowed: false,
            confirm_revert: false,
            quit: std::sync::Arc::default(),
            schematic: copperweft_model::Schematic::default(),
            sheet: design::SchematicView::default(),
            // **When started with a board, show the board.** Starting from the schematic is
            // for creating a new project ([`Self::open`]).
            workflow: design::Workflow {
                page: design::Page::Layout,
                ..design::Workflow::default()
            },
            ai: ai::AiPanel::default(),
            extra_edits: 0,
            antenna_steps: Vec::new(),
            view3d: view3d::View3d::default(),
            saved_extra: 0,
            revision: 0,
            stamp_checked: None,
            route_reporter: Default::default(),
            route_snapshot: None,
            stale_told: 0,
            writer: None,
        }
    }

    /// **The machine fills inside the shape a person drew.** The shape is the person's, the fill is the machine's.
    ///
    /// It connects to copper of the same net and keeps the clearance away from copper of other nets.
    /// The fill result is stored on the zone, so DRC and drawing can use it as it is.
    fn refill_zones(&mut self) -> usize {
        let boundary = self.board.outline.first().cloned();
        // The pads and their nets. **A pad is copper**, so like a track,
        // those of other nets are avoided and those of the same net are connected.
        // Filling without avoiding them makes the GND zone cover every signal pin.
        let stackup = self.board.stackup.clone();
        let pin_net = self.board.netlist.pin_index();
        let mut pads = Vec::new();
        for (_, component) in self.board.components.iter() {
            let Some(footprint) = self.board.footprints.get(component.footprint) else {
                continue;
            };
            let placement = component.transform();
            for pad in &footprint.pads {
                let layers = pad.obstacle_layers(&stackup, component.side);
                if layers.is_empty() {
                    continue;
                }
                let shape =
                    copperweft_geom::Polygon::new(pad.outline_in_board(placement, Nm::new(2_000)));
                let net = pin_net
                    .get(&copperweft_model::PinRef::new(
                        component.reference.clone(),
                        pad.name.clone(),
                    ))
                    .copied();
                pads.push((layers, shape, net, pad));
            }
        }
        // **The design rules decide the clearance.** Keeping away by the zone's own clearance alone
        // falls just short for nets whose role gives them a wide clearance (power 0.2mm, RF 0.3mm),
        // and DRC reports a violation. Take the wider of the two, and add the amount by which
        // approximating circles with polygons cuts inward (a few µm).
        let ruleset = self.rules.board_rules(&self.board);
        // Rules scoped to outer or inner layers ask which layer is the bottom one
        let layer_count = self.board.stackup.copper_count();
        let netlist = &self.board.netlist;
        let context = |net: Option<copperweft_model::NetId>, kind: copperweft_rules::ItemKind| {
            let found = net.and_then(|id| netlist.get(id));
            copperweft_rules::ItemContext {
                net_name: found.map(|n| n.name.clone()),
                net_role: found.map(|n| n.role),
                kind: Some(kind),
                ..copperweft_rules::ItemContext::default()
            }
        };
        let zones: Vec<copperweft_model::ZoneId> =
            self.board.zones.iter().map(|(id, _)| *id).collect();
        let mut filled = 0usize;
        for id in zones {
            let Some(zone) = self.board.zones.get(id) else {
                continue;
            };
            let (outline, layers, clearance, min_width, net, pad_connection) = (
                zone.outline.clone(),
                zone.layers.clone(),
                zone.clearance,
                zone.min_width,
                zone.net,
                zone.pad_connection,
            );
            // **Where zones of different nets overlap, the one with the higher
            // priority is filled** and this one stays clear of its outline. Without
            // this a pour inside a plane would be a short the size of the pour
            let priority = zone.priority;
            let above: Vec<(copperweft_geom::Polygon, Option<copperweft_model::NetId>)> = self
                .board
                .zones
                .iter()
                .filter(|(other_id, other)| {
                    **other_id != id
                        && other.net != net
                        && other.priority > priority
                        && other.layers.iter().any(|layer| layers.contains(layer))
                })
                .map(|(_, other)| (other.boundary(), other.net))
                .collect();
            let away = |other: Option<copperweft_model::NetId>, kind| {
                let rule = ruleset
                    .clearance_between(
                        &context(net, copperweft_rules::ItemKind::Zone),
                        &context(other, kind),
                        layers.first().copied(),
                        layer_count,
                    )
                    .value;
                clearance.max(rule) + POLYGON_SLACK
            };
            // Copper of other nets is avoided. Copper of the same net is connected.
            let mut obstacles: Vec<copperweft_zone::Obstacle> = Vec::new();
            let mut connections: Vec<copperweft_zone::Connection> = Vec::new();
            for (shape, other) in above {
                obstacles.push(copperweft_zone::Obstacle::new(
                    shape,
                    away(other, copperweft_rules::ItemKind::Zone),
                ));
            }
            for (_, track) in self.board.tracks.iter() {
                if !layers.contains(&track.layer) {
                    continue;
                }
                let shapes = copperweft_geom::stroke_open(
                    &track.points,
                    track.width,
                    copperweft_geom::CapStyle::Round,
                );
                if track.net == net && net.is_some() {
                    connections.extend(shapes.into_iter().map(|shape| {
                        copperweft_zone::Connection::new(
                            shape,
                            copperweft_model::PadConnection::Solid,
                        )
                    }));
                } else {
                    obstacles.extend(shapes.into_iter().map(|shape| {
                        copperweft_zone::Obstacle::new(
                            shape,
                            away(track.net, copperweft_rules::ItemKind::Track),
                        )
                    }));
                }
            }
            for (_, via) in self.board.vias.iter() {
                if !layers.iter().any(|&layer| via.connects(layer)) {
                    continue;
                }
                let shape = copperweft_geom::Polygon::new(copperweft_model::circle_contour(
                    via.at,
                    via.diameter / 2,
                    Nm::new(2_000),
                ));
                if via.net == net && net.is_some() {
                    connections.push(copperweft_zone::Connection::new(
                        shape,
                        copperweft_model::PadConnection::Solid,
                    ));
                } else {
                    obstacles.push(copperweft_zone::Obstacle::new(
                        shape,
                        away(via.net, copperweft_rules::ItemKind::Via),
                    ));
                }
            }
            for (pad_layers, shape, pad_net, pad) in &pads {
                // **A pad that is not on that layer does not matter.** A top-side SMD pad does not cut a hole in an inner layer.
                if !pad_layers.iter().any(|layer| layers.contains(layer)) {
                    continue;
                }
                if *pad_net == net && net.is_some() {
                    connections.push(
                        copperweft_zone::Connection::new(
                            shape.clone(),
                            pad.zone_connection.unwrap_or(pad_connection),
                        )
                        .with_clearance(clearance.max(pad.clearance.unwrap_or(Nm::ZERO))),
                    );
                } else {
                    obstacles.push(copperweft_zone::Obstacle::new(
                        shape.clone(),
                        away(*pad_net, copperweft_rules::ItemKind::Pad)
                            .max(pad.clearance.unwrap_or(Nm::ZERO) + POLYGON_SLACK),
                    ));
                }
            }
            let mut request = copperweft_zone::FillRequest::new(outline).with_min_width(min_width);
            request = request.excluding(zone.holes.iter().cloned());
            for cutout in self.board.outline.iter().skip(1) {
                obstacles.push(copperweft_zone::Obstacle::new(
                    copperweft_geom::Polygon::new(cutout.oriented_ccw()),
                    clearance,
                ));
            }
            request.thermal = zone.thermal;
            request.remove_islands = zone.remove_islands;
            if let Some(boundary) = &boundary {
                request = request.within(boundary.clone(), clearance);
            }
            // **Nothing is filled inside a keepout.** No GND under the antenna.
            request = request.excluding(
                self.board
                    .keepouts
                    .values()
                    .filter(|keepout| {
                        keepout.rules.forbids_zones()
                            && layers.iter().any(|layer| keepout.scope.applies_to(*layer))
                    })
                    .map(|keepout| keepout.outline.clone()),
            );
            let result =
                copperweft_zone::fill(&request.avoiding(obstacles).connecting(connections));
            if let Some(zone) = self.board.zones.get_mut(id) {
                zone.filled = Some(result.polygons);
                filled += 1;
            }
        }
        // After a refill, redo the check too
        self.invalidate_drc();
        filled
    }

    /// Makes the check run again.
    ///
    /// Call it **when the board changed by a path other than editing** (a refill, a rule change,
    /// replacement from outside). Editing itself is picked up from the `Editor`'s count.
    fn invalidate_drc(&mut self) {
        self.drc.failed = None;
        self.drc.job = None;
        self.drc.checked = None;
    }

    /// Has the machine route the rest, and holds it **as a proposal** (not in the board yet).
    fn propose(&mut self) {
        let start = propose::grid_phase(&self.board);
        for offset in 0..4 {
            if self.propose_phase(propose::Pass::Full((start + offset) % 4)) != Ok(false) {
                break;
            }
        }
    }

    // Ok(false) means an empty proposal. Errors cannot be fixed by shifting the grid.
    fn propose_phase(&mut self, phase: propose::Pass<'_>) -> Result<bool, ()> {
        let rules = self.rules.board_rules(&self.board);
        match propose::propose_routes(
            &self.board,
            &self.board.netlist,
            &rules,
            &self.rules.roles,
            (self.editor.track_width(), self.rules.clearance),
            phase,
            &self.route_reporter,
        ) {
            Ok((set, failed)) if set.is_empty() => {
                self.proposal = None;
                self.status = tr!(
                    "Nothing to route ({failed} could not be routed)",
                    failed = failed
                );
                if failed == 0 {
                    return Err(());
                }
            }
            Ok((set, failed)) => {
                let proposal = Proposal::new(&self.board, set, failed);
                self.status = tr!("Proposal: {count} changes", count = proposal.diff.total());
                self.proposal = Some(proposal);
            }
            Err(why) => {
                self.proposal = None;
                self.status = tr!("Cannot route: {why}", why = why);
                return Err(());
            }
        }
        Ok(self.proposal.is_some())
    }

    /// Puts the proposal into the board. **A person's copper is not touched**:
    /// a change whose author is the machine is refused by `apply` when it hits a protected object.
    fn accept_proposal(&mut self) {
        let Some(proposal) = self.proposal.take() else {
            return;
        };
        match self
            .editor
            .apply_proposal(&mut self.board, &proposal.accepted())
        {
            Ok(count) => {
                // **The fill belongs to the machine.** With the old fill left in place, the tracks just
                // added overlap the zones of other nets and the fabrication files cannot be written.
                let filled = if self.board.zones.is_empty() {
                    0
                } else {
                    self.refill_zones()
                };
                self.status = if filled == 0 {
                    tr!("Accepted {count} changes", count = count)
                } else {
                    tr!(
                        "Accepted {count} changes (refilled {filled} zones)",
                        count = count,
                        filled = filled
                    )
                };
            }
            Err(why) => self.status = tr!("Cannot accept: {why}", why = why),
        }
        self.invalidate_drc();
    }

    /// The symbol to show now. The first one if none is selected.
    fn symbol_to_show(&self) -> Option<&copperweft_model::Symbol> {
        match &self.shown_symbol {
            Some(name) => self.symbols.iter().find(|symbol| &symbol.name == name),
            None => self.symbols.first(),
        }
    }

    /// Draws the symbol inside the given frame.
    ///
    /// **The decisions belong to `copperweft-render`.** This only passes on the
    /// lines and text it receives (DESIGN.md, "The window").
    fn paint_symbol(&self, ui: &mut egui::Ui, height: f32) {
        let Some(symbol) = self.symbol_to_show() else {
            ui.label(tr!("No symbol"));
            return;
        };
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        // **Drawn on the same background colour and in the same colours as the schematic.** In other
        // colours on white paper, this alone would glow in the dark screen and not look like the
        // same thing as the component seen in the schematic
        painter.rect_filled(rect, 6.0, theme::BASE);

        let view = Viewport::new(f64::from(rect.width()), f64::from(rect.height()));
        let camera = copperweft_render::symbol::fitting(symbol, view);
        let sheet = copperweft_render::SchematicPalette::default();
        let palette = copperweft_render::SymbolPalette {
            body: sheet.body,
            pin: sheet.pin,
            power_pin: sheet.power_pin,
            no_connect: sheet.no_connect,
            pin_name: sheet.pin_name,
            pin_number: sheet.pin_number,
        };
        let built = copperweft_render::symbol::build(symbol, &camera, view, &palette);

        let at = |screen: copperweft_view::Screen| {
            egui::pos2(rect.min.x + narrow(screen.x), rect.min.y + narrow(screen.y))
        };
        // Lines and fills are drawn by the same path as the schematic (neither thick lines nor fills are dropped just here)
        crate::paint::paint(&painter, rect.min, &built.scene);
        for label in &built.labels {
            let anchor = match label.align {
                copperweft_render::LabelAlign::Left => egui::Align2::LEFT_CENTER,
                copperweft_render::LabelAlign::Right => egui::Align2::RIGHT_CENTER,
                copperweft_render::LabelAlign::Center => egui::Align2::CENTER_CENTER,
            };
            painter.text(
                at(label.at),
                anchor,
                &label.text,
                egui::FontId::proportional(narrow(label.size_px)),
                to_egui(label.color),
            );
        }
    }

    /// Looks up the symbol for a reference designator.
    ///
    /// # What the key is
    ///
    /// The symbol the schematic names for the component. For a board with no schematic
    /// (one that was only imported): the part number (`Sourcing::mpn`), or failing that
    /// the value (`Component::value`), compared with the symbols' names — a library
    /// that names each symbol by its part number matches this way.
    ///
    /// For a component that matches nothing, ERC stays undecided (it does not silently pass).
    fn symbol_of(&self, reference: &str) -> Option<&copperweft_model::Symbol> {
        // **If it is placed in the schematic, the symbol written there.**
        if let Some(found) = self
            .schematic
            .get(reference)
            .and_then(|instance| self.symbol_named(&instance.symbol))
        {
            return Some(found);
        }
        let component = self
            .board
            .components
            .values()
            .find(|component| component.reference == reference)?;
        let keys = [
            component
                .sourcing
                .as_ref()
                .and_then(|sourcing| sourcing.mpn.as_deref()),
            (!component.value.is_empty()).then_some(component.value.as_str()),
        ];
        keys.into_iter().flatten().find_map(|key| {
            self.symbols
                .iter()
                .find(|symbol| symbol.name.eq_ignore_ascii_case(key))
        })
    }

    /// The position of the pin's copper. **Where the violation mark goes.**
    fn pin_position(&self, pin: &copperweft_model::PinRef) -> Option<copperweft_geom::Point> {
        let component = self
            .board
            .components
            .values()
            .find(|component| component.reference == pin.reference)?;
        let footprint = self.board.footprints.get(component.footprint)?;
        let pad = footprint.pads.iter().find(|pad| pad.name == pin.pad)?;
        Some(pad.copper_center(component.transform()))
    }

    /// Imports symbols from a library.
    ///
    /// It brings back **only those for the part numbers this board uses**. Carrying the whole
    /// library would bloat the project with unrelated symbols.
    fn import_symbols(&mut self) {
        let path = self.library_path.trim();
        if path.is_empty() {
            self.status =
                tr!("Enter where the symbols are (the place that holds `.kicad_sym`)").into();
            return;
        }
        let found = copperweft_io_kicad::symbols_under(std::path::Path::new(path));
        if found.is_empty() {
            self.status = tr!("No `.kicad_sym` in {path}", path = path);
            return;
        }
        // The part numbers and values this board uses
        let wanted: std::collections::BTreeSet<String> = self
            .board
            .components
            .values()
            .flat_map(|component| {
                [
                    component
                        .sourcing
                        .as_ref()
                        .and_then(|sourcing| sourcing.mpn.clone()),
                    (!component.value.is_empty()).then(|| component.value.clone()),
                ]
            })
            .flatten()
            .map(|key| key.to_ascii_lowercase())
            .collect();

        let mut taken: Vec<copperweft_model::Symbol> = found
            .into_iter()
            .filter(|symbol| wanted.contains(&symbol.name.to_ascii_lowercase()))
            .collect();
        taken.sort_by(|a, b| a.name.cmp(&b.name));
        taken.dedup_by(|a, b| a.name == b.name);

        let count = taken.len();
        self.symbols = taken;
        self.erc = Erc::default(); // the previous result is stale
        self.status = if count == 0 {
            tr!(
                "{path} had no symbol matching this board's part numbers",
                path = path
            )
        } else {
            tr!("Imported {count} symbols", count = count)
        };
    }

    /// Runs ERC. **Only when pressed.**
    fn run_erc(&mut self) {
        if self.symbols.is_empty() {
            self.status = tr!("Cannot run ERC without symbols. Import them first").into();
            self.erc = Erc::default();
            return;
        }
        let report = copperweft_circuit::check(
            &self.board.netlist,
            |reference| self.symbol_of(reference),
            &self.settings.erc,
        );
        // The mark goes at the position of the first pin. **It points out on the board which pin this is about.**
        self.erc.marks = report
            .violations
            .iter()
            .filter_map(|violation| {
                let at = violation
                    .pins
                    .iter()
                    .find_map(|pin| self.pin_position(pin))?;
                Some((at, violation.message.clone()))
            })
            .collect();
        self.status = tr!(
            "ERC: {errors} errors / {warnings} warnings \
             ({checked} nets decided, {skipped} undecided)",
            errors = report.errors().count(),
            warnings = report.warnings().count(),
            checked = report.checked_nets,
            skipped = report.skipped_nets
        );
        self.erc.report = Some(report);
    }

    /// Checks the current board against the design rules on screen.
    ///
    /// **Live DRC and the check before output take the same path.** Built separately,
    /// "passed on screen but cannot be exported" (or the reverse) would happen.
    fn drc_report(&self) -> (Vec<copperweft_drc::DrcItem>, copperweft_drc::DrcReport) {
        run_drc(&self.board, &self.rules)
    }

    /// Whether a check is running in the background right now.
    fn drc_running(&self) -> bool {
        self.drc.job.is_some()
    }

    /// Called from the window's frame. When set to run in the background, returns without waiting for the check.
    ///
    /// **The old result stays on show until the new one arrives.** Clearing it would make
    /// the marks flicker on every edit. That a check is running is shown in the top bar.
    fn refresh_drc_for_frame(&mut self, ctx: &egui::Context) {
        if !self.drc.background || !self.drc.on {
            self.drc.failed = None;
            self.drc.job = None;
            self.refresh_drc();
            return;
        }
        let now = self.editor.edits();
        if let Some((started, results)) = &self.drc.job {
            match results.try_recv() {
                Ok((marks, rats, warnings)) => {
                    self.drc.warnings = warnings;
                    self.drc.marks = marks;
                    self.drc.rats = rats;
                    // Record it under the count at the start. If there were edits meanwhile, it runs once more below.
                    self.drc.checked = Some(*started);
                    self.drc.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                // Do not mark a failed inspection as a successful check.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.drc.failed = Some(*started);
                    self.drc.checked = None;
                    self.drc.job = None;
                    self.status = tr!("DRC could not run to the end").to_owned();
                }
            }
        }
        if self.drc.checked == Some(now) || self.drc.failed == Some(now) {
            return;
        }
        self.drc.failed = None;
        let (send, results) = std::sync::mpsc::channel();
        let board = self.board.clone();
        let rules = self.rules.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // It does not matter if the receiver is gone (the window was closed).
            let _ = send.send(drc_outcome(&board, &rules));
            ctx.request_repaint();
        });
        self.drc.job = Some((now, results));
    }

    /// Checks again if the board has changed.
    fn refresh_drc(&mut self) {
        if !self.drc.on {
            self.drc.warnings.clear();
            self.drc.marks.clear();
            self.drc.rats.clear();
            // **When the marks are cleared, clear "checked" too.** Left set, switching it back on
            // shows 0 violations until the next edit.
            self.drc.checked = None;
            return;
        }
        // **Go by the edit count.** Going by the number of objects, nothing changes when a
        // component is moved or a track is rerouted, and the old verdict stays.
        let now = self.editor.edits();
        if self.drc.checked == Some(now) {
            return;
        }
        self.drc.checked = Some(now);
        (self.drc.marks, self.drc.rats, self.drc.warnings) = drc_outcome(&self.board, &self.rules);
    }

    /// Moves the view so that the board fits the screen.
    fn fit(&mut self) {
        let mut area = copperweft_geom::Aabb::EMPTY;
        for contour in &self.board.outline {
            area = area.union(contour.aabb());
        }
        for (_, component) in self.board.components.iter() {
            if let Some(footprint) = self.board.footprints.get(component.footprint) {
                let placement = component.transform();
                for pad in &footprint.pads {
                    area = area.union(pad.bounds_in_board(placement));
                }
            }
        }
        for (_, track) in self.board.tracks.iter() {
            for point in &track.points {
                area = area.extended(*point);
            }
        }
        if area != copperweft_geom::Aabb::EMPTY {
            // Room at the bottom for the hint, so that it does not cover the board's edge
            let mut view = self.view;
            if self.hint_shown() {
                // (the board is given some margin anyway)
                let covered = f64::from(self.hint_height) + 20.0 - 0.04 * view.height;
                view.height -= 2.0 * covered.max(0.0);
            }
            self.camera = Camera::fitting(area, view);
        }
    }

    /// Saves to the project directory (`copperweft-project`).
    ///
    /// **What is written can be read.** The format guarantees the round trip,
    /// so all this has to do is keep the path single.
    fn save(&mut self) {
        // Until the write below succeeds, the project has not been saved.
        self.save_failed = true;
        let Some(path) = self.path.clone() else {
            // **Ask where to save**, so that a design started from nothing or from the
            // demo can be kept.
            self.ask_save_as();
            return;
        };
        // **Hold the pen while writing** ([`share`]).
        let tool = self.writer.is_some();
        let own = match share::Pen::try_take(&path, std::time::Duration::from_secs(10)) {
            Ok(pen) => pen,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.exists() => None,
            Err(why) => {
                self.status = tr!("Cannot save: {why}", why = why);
                return;
            }
        };
        if own.is_none() && path.exists() {
            self.status = tr!(
                "Cannot save: someone else is writing and the turn to write has not come. \
                 Wait a little, read again, and retry"
            )
            .into();
            return;
        }
        let disk = share::Stamp::read(&path);
        if tool && disk.revision != self.revision {
            // While thinking, a person (or another tool) changed the board. An answer to the old board is not written
            self.status = tr!(
                "Cannot save: someone else rewrote the project between reading and writing \
                 (revision {from} → {to}, {by}). Read the current state again \
                 (status, board placement and so on) and retry",
                from = self.revision,
                to = disk.revision,
                by = disk.by
            );
            return;
        }
        // Saving takes the footprints into this project's library.
        // The screen side has to be put in the same shape, or the next save shows a difference.
        copperweft_project::adopt(&mut self.board);
        // **Copy the design rules edited on screen into the form that is written out.**
        self.settings.rules = self.rules.stored();
        let stamp = share::Stamp {
            revision: disk.revision.max(self.revision) + 1,
            by: self.writer.clone().unwrap_or_else(|| "window".to_owned()),
        };
        let written = copperweft_project::write_with_state(
            &path,
            &copperweft_project::Project {
                board: &self.board,
                symbols: &self.symbols,
                schematic: &self.schematic,
                settings: &self.settings,
            },
            &self.workflow,
            &stamp,
        );
        drop(own);
        match written {
            Ok(()) => {
                self.revision = stamp.revision;
                self.saved_edits = self.editor.edits();
                self.saved_extra = self.extra_edits;
                self.save_failed = false;
                self.status = tr!("Saved to {path}", path = path.display());
            }
            Err(why) => self.status = tr!("Cannot save: {why}", why = why),
        }
    }

    /// "Save as": asks where to save, and saves there. A project that has never been saved
    /// comes here from "Save" too.
    ///
    /// **The place is chosen with the operating system's file dialog**: the folder is
    /// browsed to and the name typed there, as in any other program. Where there is no
    /// such dialog — the tests, a window driven without a display — a field for the path
    /// is shown.
    pub(crate) fn ask_save_as(&mut self) {
        let suggested = self
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || format!("untitled.{}", copperweft_project::EXTENSION),
                |name| name.to_string_lossy().into_owned(),
            );
        if self.native_dialogs {
            let mut dialog = rfd::FileDialog::new()
                .set_title(tr!(
                    "Choose where to save the project (a .cwft folder is created)"
                ))
                .set_file_name(&suggested);
            // Start next to the project that is open now
            if let Some(near) = self.path.as_deref().and_then(Path::parent)
                && near.is_dir()
            {
                dialog = dialog.set_directory(near);
            }
            match dialog.save_file() {
                Some(picked) => {
                    self.save_to(&picked.display().to_string());
                    // Why it could not be saved is shown in the bar below. The typed-path field is not shown
                    self.save_as = None;
                }
                None => self.status = tr!("Cancelled saving").into(),
            }
            return;
        }
        self.save_as = Some(suggested);
        self.status = tr!("Enter a name to save under").into();
    }

    /// The small window that asks where to save. Once the name is decided, saves there.
    fn save_as_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.save_as.take() else {
            return;
        };
        let (mut confirm, mut cancel) = (false, false);
        egui::Window::new(tr!("Save as"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -40.0))
            .show(ctx, |ui| {
                theme::hint(
                    ui,
                    tr!("A project is created as a folder. \
                         A relative name is a path from where the program was started."),
                );
                let typed = ui.add(
                    egui::TextEdit::singleline(&mut name)
                        .desired_width(320.0)
                        .hint_text("board.cwft"),
                );
                confirm |=
                    typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(tr!("Save")).fill(theme::ACCENT_SOFT))
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui.button(tr!("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.status = tr!("Cancelled saving").into();
        } else if confirm {
            self.save_to(&name);
        } else {
            self.save_as = Some(name);
        }
    }

    /// Project replacement keeps the capabilities of the existing window.
    fn replace_with(&mut self, mut other: Self) {
        other.drc.background = self.drc.background;
        other.native_dialogs = self.native_dialogs;
        other.fit_on_first_layout = self.native_dialogs;
        // The system goes on asking the one it was given
        other.quit = std::sync::Arc::clone(&self.quit);
        *self = other;
    }

    /// "New". **If there are unsaved changes, first ask whether they may be discarded.**
    pub(crate) fn new_board(&mut self) {
        if self.is_modified() {
            self.confirm_new = true;
        } else {
            self.replace_with(Self::open(None, false));
        }
    }

    /// "Open". **Choose the project folder (.cwft) with the operating system's file dialog**:
    /// nobody has to remember the location or type it without a mistake.
    pub(crate) fn ask_open(&mut self) {
        if self.native_dialogs {
            let mut dialog = rfd::FileDialog::new().set_title(if self.is_modified() {
                tr!("Choose a project (a .cwft folder) — unsaved changes will be discarded")
            } else {
                tr!("Choose a project (a .cwft folder)")
            });
            // Start next to the project that is open now
            if let Some(near) = self.path.as_deref().and_then(Path::parent)
                && near.is_dir()
            {
                dialog = dialog.set_directory(near);
            }
            match dialog.pick_folder() {
                Some(picked) => {
                    self.open_from(&picked.display().to_string());
                    // The reason it could not be opened is shown in the bar below. The typed-path field is not shown
                    self.open_as = None;
                }
                None => self.status = tr!("Cancelled opening").into(),
            }
            return;
        }
        let shown = self
            .path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        self.open_as = Some(shown);
    }

    /// Opens the project at the typed path. **If it cannot be opened, the current board stays as it is.**
    fn open_from(&mut self, name: &str) {
        let name = name.trim();
        let path = PathBuf::from(name);
        if name.is_empty() || !copperweft_project::is_project(&path) {
            self.status = tr!("{name} is not a Copperweft project", name = name);
            self.open_as = Some(name.to_owned());
            return;
        }
        if let Err(why) = copperweft_project::read(&path) {
            self.status = format!("{}: {why}", tr!("Could not open {path}", path = name));
            self.open_as = Some(name.to_owned());
            return;
        }
        self.replace_with(Self::open(Some(path), false));
    }

    /// The confirmation for "New" and the field for "Open".
    fn file_dialogs(&mut self, ctx: &egui::Context) {
        if self.confirm_new {
            let (mut go, mut stay) = (false, false);
            egui::Window::new(tr!("Start a new board"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -40.0))
                .show(ctx, |ui| {
                    ui.label(tr!(
                        "There are unsaved changes. Discard them and start a new board?"
                    ));
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Discard and start")).clicked() {
                            go = true;
                        }
                        if ui
                            .add(egui::Button::new(tr!("Cancel")).fill(theme::ACCENT_SOFT))
                            .clicked()
                        {
                            stay = true;
                        }
                    });
                });
            if go {
                self.replace_with(Self::open(None, false));
            } else if stay {
                self.confirm_new = false;
            }
        }
        let Some(mut name) = self.open_as.take() else {
            return;
        };
        let (mut confirm, mut cancel) = (false, false);
        let modified = self.is_modified();
        egui::Window::new(tr!("Open a project"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -40.0))
            .show(ctx, |ui| {
                theme::hint(
                    ui,
                    tr!("Enter the path to the project folder (.cwft). \
                             A relative path starts from where the program was started."),
                );
                if modified {
                    ui.colored_label(theme::WARN, tr!("Unsaved changes will be discarded"));
                }
                let typed = ui.add(
                    egui::TextEdit::singleline(&mut name)
                        .desired_width(420.0)
                        .hint_text("board.cwft"),
                );
                confirm |=
                    typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(tr!("Open")).fill(theme::ACCENT_SOFT))
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui.button(tr!("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.status = tr!("Cancelled opening").into();
        } else if confirm {
            self.open_from(&name);
        } else {
            self.open_as = Some(name);
        }
    }

    /// Saves under the decided name.
    pub(crate) fn save_to(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.status = tr!("The name to save under is empty").into();
            self.save_as = Some(String::new());
            return;
        }
        let mut path = PathBuf::from(name);
        let refuse = |app: &mut Self, path: &Path| {
            app.status = tr!(
                "{path} already exists and is not a Copperweft project. Use another name",
                path = path.display()
            );
            app.save_as = Some(name.to_string());
        };
        // **Never overwrite someone else's things.** A file or folder that already exists and is not Copperweft's is refused.
        if path.exists() && !copperweft_project::is_project(&path) {
            refuse(self, &path);
            return;
        }
        // **A project is a `.cwft` folder.** A name given without the ending gets it, so that
        // "Open" finds what "Save" made
        if path.extension().and_then(|ending| ending.to_str())
            != Some(copperweft_project::EXTENSION)
        {
            let mut named = path.into_os_string();
            named.push(".");
            named.push(copperweft_project::EXTENSION);
            path = PathBuf::from(named);
            if path.exists() && !copperweft_project::is_project(&path) {
                refuse(self, &path);
                return;
            }
        }
        // **Saving an open project somewhere else takes everything with it.** A save writes
        // the design; the project folder also holds what a save does not rewrite (the
        // project's own library, the checks ticked by hand), so the folder is copied first.
        if let Some(from) = self.path.clone()
            && from != path
            && from.is_dir()
            && !path.exists()
            && let Err(why) = copy_folder(&from, &path)
        {
            self.status = tr!(
                "Cannot copy the project to {path}: {why}",
                path = path.display(),
                why = why
            );
            return;
        }
        self.path = Some(path);
        self.save();
    }

    /// The net of the pad at that position.
    fn net_under(&self, at: copperweft_geom::Point) -> Option<copperweft_model::NetId> {
        let tolerance = Nm::new(100_000);
        let pins = self.board.netlist.pin_index();
        self.board.components.values().find_map(|component| {
            let footprint = self.board.footprints.get(component.footprint)?;
            let placement = component.transform();
            footprint
                .pads
                .iter()
                .filter(|pad| {
                    pad.bounds_in_board(placement)
                        .inflated(tolerance)
                        .contains(at)
                })
                .find_map(|pad| {
                    pins.get(&copperweft_model::PinRef::new(
                        component.reference.clone(),
                        pad.name.clone(),
                    ))
                    .copied()
                })
        })
    }

    /// Where the fabrication files of this project go: `<name>-fab` beside the project
    /// (`board.cwft` → `board-fab`), so two projects kept in one folder do not write
    /// over each other's files. A board that has never been saved has no place of its
    /// own: its files are offered the folder `fab`.
    pub(crate) fn fab_dir(&self) -> std::path::PathBuf {
        let Some(path) = self.path.as_ref() else {
            return std::path::PathBuf::from("fab");
        };
        let name = path.file_stem().map_or_else(
            || "board".into(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        path.with_file_name(format!("{name}-fab"))
    }

    /// Writes out the full set of fabrication files.
    ///
    /// DRC is **always run** before output. If copper with violations goes out,
    /// it is noticed only once the boards arrive (DESIGN.md, "Routing").
    ///
    /// **The folder is chosen in the operating system's file dialog**, which offers
    /// [`Self::fab_dir`] (or the folder chosen last time) and can be confirmed as it is.
    /// The board is checked first: there is no point in choosing a place for files that
    /// will not be written. Without such a dialog (the tests) the files go to
    /// the folder offered.
    pub(crate) fn export(&mut self) {
        if let Some(refusal) = self.fab_refusal() {
            self.status = fab_refusal_told(&refusal);
            return;
        }
        let offered = self.fab_chosen.clone().unwrap_or_else(|| self.fab_dir());
        if !self.native_dialogs {
            self.export_to(&offered);
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title(tr!(
            "Choose the folder for the fabrication files (it is created if it does not exist)"
        ));
        if let Some(name) = offered.file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
        if let Some(near) = offered.parent()
            && near.is_dir()
        {
            dialog = dialog.set_directory(near);
        }
        match dialog.save_file() {
            Some(picked) => {
                if self.export_to(&picked) {
                    self.fab_chosen = Some(picked);
                }
            }
            None => self.status = tr!("Cancelled exporting").into(),
        }
    }

    /// Writes the fabrication files into `dir` the way the `fab` command does
    /// ([`Self::write_fab_files`]), and says what happened in the bottom bar.
    pub(crate) fn export_to(&mut self, dir: &Path) -> bool {
        let (ok, status) = self.export_status(dir, board_tools::FabMode::Production);
        self.status = status;
        ok
    }
    fn export_status(&mut self, dir: &Path, mode: board_tools::FabMode) -> (bool, String) {
        match self.write_fab_files(dir, mode) {
            Ok((report, warnings)) => {
                let mut status = tr!(
                    "Wrote {count} files to {dir}",
                    dir = dir.display(),
                    count = report.files.len()
                );
                if !report.legend_omissions.is_empty() {
                    status = format!(
                        "{} · JLCPCB-legend.txt · {status}",
                        tr!("Silkscreen omissions")
                    );
                }
                if let Some(warning) = &report.cleanup_warning {
                    status.push(' ');
                    status.push_str(warning);
                }
                if matches!(mode, board_tools::FabMode::Production) {
                    self.review_panel = Some(review_panel::Panel::Receipt(review_panel::Receipt {
                        folder: std::path::absolute(dir)
                            .unwrap_or_else(|_| dir.to_owned())
                            .display()
                            .to_string(),
                        report,
                        warnings,
                    }));
                }
                (true, status)
            }
            Err(refusal) => (false, fab_refusal_told(&refusal)),
        }
    }

    /// Changes the number of copper layers from the window, and says what happened
    /// in the bottom bar.
    pub(crate) fn set_layer_count_told(&mut self, layers: u8) {
        if self.locked() {
            self.status = tr!("Editing is not possible while the AI is working").into();
            return;
        }
        self.layers_typed = None;
        self.status = match self.set_layer_count(layers) {
            Ok(_) => tr!(
                "The board now has {count} copper layers",
                count = self.board.stackup.copper_count()
            ),
            Err(layout::LayerRefusal::InTheWay(blocked)) => {
                let names: Vec<String> = blocked
                    .iter()
                    .map(|layer| format!("L{}", u16::from(layer.0) + 1))
                    .collect();
                tr!(
                    "Cannot change the number of layers: {layers} still holds copper or a keepout. Move or delete it first",
                    layers = names.join(tr!(", "))
                )
            }
            Err(why) => tr!("Cannot change: {why}", why = why.lines().join(tr!(", "))),
        };
    }

    /// Keeps what the window remembers about layers inside the board's stackup:
    /// the active layer and the hidden ones. Called whenever the stackup may
    /// have changed (a layer-count change, undo, redo).
    pub(crate) fn fit_layers(&mut self, before: Option<&copperweft_model::Stackup>) {
        let stackup = &self.board.stackup;
        let active = self.editor.active_layer();
        // **The bottom stays the bottom.** Someone drawing on the back keeps
        // drawing on the back when layers are added in between.
        let moved = before
            .and_then(|before| before.layer_in(active, stackup))
            .or_else(|| stackup.has(active).then_some(active))
            .unwrap_or(CopperLayer::TOP);
        self.editor.move_to_layer(moved);
        self.hidden_layers.retain(|layer| stackup.has(*layer));
        self.render.active_layer = self.editor.active_layer();
    }

    /// Makes a rectangle of the typed width × height the board outline.
    fn rect_outline_typed(&mut self) {
        let (Ok(width), Ok(height)) = (mm(&self.outline_mm[0]), mm(&self.outline_mm[1])) else {
            self.status = tr!("Enter the board outline's width and height in mm").into();
            return;
        };
        // The one refusal of `set_outline` is a size that is not positive
        if self.set_outline(width, height).is_err() {
            self.status = tr!("The board outline's width and height must be greater than 0").into();
            return;
        }
        self.fit();
        self.status = tr!(
            "Set the board outline to {width} × {height} mm",
            width = width.to_f64(Unit::Mm),
            height = height.to_f64(Unit::Mm)
        );
    }

    /// The text of a layer button. **What is on that layer** (the number of tracks and the nets of the zones).
    ///
    /// When no line shows after switching layers, this tells a drawing fault from a layer
    /// that has no tracks (power and GND drop to the planes through vias).
    fn layer_summary(&self, layer: CopperLayer) -> String {
        let tracks = self
            .board
            .tracks
            .values()
            .filter(|track| track.layer == layer)
            .count();
        let mut planes: Vec<String> = self
            .board
            .zones
            .values()
            .filter(|zone| zone.layers.contains(&layer))
            .filter_map(|zone| zone.net.and_then(|net| self.board.netlist.get(net)))
            .map(|net| net.name.clone())
            .collect();
        planes.sort();
        planes.dedup();
        let mut text = tr!(
            "L{layer}  Tracks {tracks}",
            layer = layer.0 + 1,
            tracks = tracks
        );
        if !planes.is_empty() {
            text.push_str(&tr!(" / Zones {nets}", nets = planes.join(tr!(", "))));
        }
        text
    }

    /// The cursor coordinate display. mm **from the origin of the board outline** (after snapping; where a press would place something).
    fn cursor_text(&self) -> String {
        match self.cursor {
            Some(at) => format!(
                "X {:.3}  Y {:.3} mm",
                at.x.to_f64(Unit::Mm),
                at.y.to_f64(Unit::Mm)
            ),
            None => "X —  Y — mm".to_string(),
        }
    }

    /// Gives the selected net a role.
    fn apply_net_role(&mut self) {
        let Some(id) = self.zone_net else {
            self.status = tr!("No net is selected").into();
            return;
        };
        self.editor
            .set_net_role(&mut self.board, id, self.role_choice);
        if let Some(net) = self.board.netlist.get(id) {
            self.status = tr!(
                "Set {net} to \"{role}\"",
                net = net.name,
                role = net.role.label()
            );
        }
    }

    /// The first of the selected components.
    fn selected_part(&self) -> Option<&copperweft_model::Component> {
        self.editor
            .selection()
            .iter()
            .find_map(|object| match object {
                copperweft_edit::ObjectRef::Component(id) => self.board.components.get(id),
                _ => None,
            })
    }

    /// Gives the typed value and part number to the selected component.
    fn apply_part_info(&mut self) {
        if self.selected_part().is_none() {
            self.status = tr!("No component is selected").into();
            return;
        }
        let edits = self.editor.edits();
        self.editor.set_part_details(
            &mut self.board,
            &self.part_value,
            &self.part_mpn,
            self.part_shown
                .filter(|_| self.editor.selection().len() == 1)
                .map(|_| (self.part_maker.as_str(), self.part_dnp)),
        );
        self.status = if self.editor.edits() == edits {
            tr!("Nothing changed").into()
        } else {
            // When the part number changes, the matching symbol changes too. **Do not show a stale ERC.**
            self.erc = Erc::default();
            tr!(
                "Set value \"{value}\" and part number \"{mpn}\"",
                value = self.part_value.trim(),
                mpn = self.part_mpn.trim()
            )
        };
    }

    /// Makes the 2 selected nets a "pair that may be joined".
    ///
    /// It tells DRC about **an intended short that does not appear in the netlist** (the shorting
    /// stub of an inverted-F antenna, for example). Untold, it is a clearance violation and the
    /// fabrication files cannot be written.
    fn tie_selected_nets(&mut self) {
        let name = |id: Option<copperweft_model::NetId>| {
            id.and_then(|id| self.board.netlist.get(id))
                .map(|net| net.name.clone())
        };
        let (Some(a), Some(b)) = (name(self.tie[0]), name(self.tie[1])) else {
            self.status = tr!("Select 2 nets to make a pair that may be joined").into();
            return;
        };
        // Tying a pair again replaces where it may join. The window has no field
        // for the place, so it leaves a pair that exists as it is
        if self.rules.net_ties.iter().any(|tie| tie.joins(&a, &b)) {
            self.status = tr!(
                "{a} and {b} are already a pair that may be joined",
                a = a,
                b = b
            );
            return;
        }
        self.status = match self.tie_nets(&a, &b, None) {
            Ok(_) => tr!("Made {a} and {b} a pair that may be joined", a = a, b = b),
            Err(board_tools::TieRefusal::SameNet) => tr!("A net cannot be tied to itself").into(),
            Err(why) => tr!("Cannot change: {why}", why = why.lines().join(tr!(", "))),
        };
    }

    /// The track width field was rewritten.
    ///
    /// **Only the width changes**: the undo history, the tool and the grid stay as they
    /// are. A value that cannot be read, or one that is 0 or less, is dropped (the setting
    /// does not break in the middle of typing).
    fn width_typed(&mut self) {
        if let Ok(width) = mm(&self.width_mm)
            && width > Nm::ZERO
        {
            // The width applies only to new tracks. Copper that is already routed does not change.
            self.editor.set_track_width(width);
        }
    }

    fn set_layer(&mut self, layer: CopperLayer) {
        // A via placed by the layer change has the rules' size, as the router's has
        self.editor
            .set_via_size(self.rules.via_diameter, self.rules.via_drill);
        self.editor.set_layer(&mut self.board, layer);
        if let Some(why) = self.editor.take_refusal() {
            self.status = why;
        }
        self.render.active_layer = self.editor.active_layer();
    }

    /// Moves the centre of the screen to that point (the zoom stays as it is).
    fn look_at(&mut self, at: copperweft_geom::Point) {
        // An explicit locate request takes precedence over the initial fit.
        self.fit_on_first_layout = false;
        self.camera = Camera::new(at, self.camera.nm_per_px());
    }

    /// Where in the window a point of the board is drawn.
    #[cfg(test)]
    fn screen_of(&self, at: copperweft_geom::Point) -> egui::Pos2 {
        let screen = self.camera.to_screen(at, self.view);
        egui::pos2(
            self.canvas_rect.min.x + narrow(screen.x),
            self.canvas_rect.min.y + narrow(screen.y),
        )
    }

    /// A reference designator that is not in use yet.
    ///
    /// **If the opened board has `U1`, `U1` is not handed out.** A duplicate designator
    /// would make a net's pin point at 2 components.
    fn next_free_reference(&mut self) -> String {
        loop {
            self.next_reference += 1;
            let reference = format!("U{}", self.next_reference);
            if !self
                .board
                .components
                .values()
                .any(|component| component.reference == reference)
            {
                return reference;
            }
        }
    }

    /// Places a footprint that is in the board at the centre of the screen.
    fn place_footprint(&mut self, footprint: copperweft_model::FootprintId) {
        let at = self.camera.center();
        let reference = self.next_free_reference();
        self.editor
            .place_component(&mut self.board, footprint, reference.clone(), at);
        self.footprint = Some(footprint);
        // **Leave the placed component selected.** It shows which one was just placed, and rotating or moving can follow at once.
        if let Some((id, _)) = self
            .board
            .components
            .iter()
            .find(|(_, component)| component.reference == reference)
        {
            self.editor
                .selection_mut()
                .set(copperweft_edit::ObjectRef::Component(*id));
            self.editor.set_tool(Tool::Select);
        }
        self.status = tr!("Placed {reference}. Drag to move it", reference = reference);
    }

    /// Generates a footprint from the library's dimensions and places it at the centre of the screen.
    fn place_from_catalogue(&mut self, label: &str) {
        let Some((_, footprint)) = catalogue().into_iter().find(|(name, _)| *name == label) else {
            return;
        };
        // **Only one of each shape is kept.** Adding one on every press would bloat the board.
        let existing = self
            .board
            .footprints
            .iter()
            .find(|(_, have)| have.name == footprint.name)
            .map(|(id, _)| *id);
        let id = match existing {
            Some(id) => id,
            None => self.board.footprints.insert(footprint),
        };
        self.place_footprint(id);
    }

    /// The selected components: those on the schematic, and the rest.
    fn selected_parts(
        &self,
    ) -> (
        Vec<copperweft_edit::ObjectRef>,
        Vec<copperweft_edit::ObjectRef>,
    ) {
        self.editor
            .selection()
            .iter()
            .filter(|object| matches!(object, copperweft_edit::ObjectRef::Component(_)))
            .partition(|object| self.on_schematic(*object))
    }

    /// Whether this is a component that the schematic has.
    fn on_schematic(&self, object: copperweft_edit::ObjectRef) -> bool {
        let copperweft_edit::ObjectRef::Component(id) = object else {
            return false;
        };
        self.board
            .components
            .get(id)
            .is_some_and(|part| self.schematic.get(&part.reference).is_some())
    }

    /// Whether the delete button has anything to delete.
    fn can_delete_selected(&self) -> bool {
        self.editor
            .selection()
            .iter()
            .any(|object| !self.on_schematic(object))
    }

    /// Why the components `held` were not deleted.
    fn held_by_schematic(&self, held: &[copperweft_edit::ObjectRef]) -> String {
        let references: Vec<&str> = held
            .iter()
            .filter_map(|object| match object {
                copperweft_edit::ObjectRef::Component(id) => self.board.components.get(*id),
                _ => None,
            })
            .map(|part| part.reference.as_str())
            .collect();
        tr!(
            "Components on the schematic cannot be deleted here. Remove them on the schematic page: {references}",
            references = references.join(", ")
        )
    }

    /// The delete button on the layout page: deletes what is selected, **except the components
    /// that are on the schematic**.
    ///
    /// Deleting one of those here would leave its connections in the circuit without the
    /// component. It is removed on the schematic page, which takes it out of both. A component
    /// that only the board has can be deleted nowhere else, so it is deleted here.
    fn delete_selected(&mut self) {
        let (held, free) = self.selected_parts();
        let count = self.editor.selection().len() - held.len();
        let edits = self.editor.edits();
        self.editor.delete_selection(&mut self.board);
        if !free.is_empty() {
            self.editor.selection_mut().extend(free);
            self.editor.delete_components(&mut self.board);
            // One press is one step to undo
            if self.editor.edits() == edits + 2 {
                self.editor.join_last_two();
            }
        }
        let mut told = Vec::new();
        if count > 0 {
            told.push(tr!(
                "Deleted {count} objects (Ctrl+Z brings them back)",
                count = count
            ));
        }
        if !held.is_empty() {
            told.push(self.held_by_schematic(&held));
            self.editor.selection_mut().extend(held);
        }
        self.status = told.join(" · ");
    }

    /// Marks the selected component as fitted or not, **at once**.
    ///
    /// A tick that waited for a button to be pressed was lost, without a word, when another
    /// component was selected. The value and part number being typed are left alone.
    fn apply_part_dnp(&mut self) {
        let Some(part) = self.part_shown.and_then(|id| self.board.components.get(id)) else {
            return;
        };
        let reference = part.reference.clone();
        let value = part.value.clone();
        let sourcing = part.sourcing.clone().unwrap_or_default();
        self.editor.set_part_details(
            &mut self.board,
            &value,
            sourcing.mpn.as_deref().unwrap_or_default(),
            Some((
                sourcing.manufacturer.as_deref().unwrap_or_default(),
                self.part_dnp,
            )),
        );
        self.status = if self.part_dnp {
            tr!("{reference} is marked DNP", reference = reference)
        } else {
            tr!("{reference} is no longer marked DNP", reference = reference)
        };
    }

    /// The Del key on the layout page: deletes the selected tracks, vias and zones.
    ///
    /// **Components stay, and stay selected, and the status says why.** Dropping the selection
    /// without a word looked as if the key were broken.
    fn delete_copper(&mut self) {
        let (held, free) = self.selected_parts();
        self.editor.delete_selection(&mut self.board);
        if !held.is_empty() {
            self.status = self.held_by_schematic(&held);
        } else if !free.is_empty() {
            self.status =
                tr!("The Del key does not delete components. Use the delete button").into();
        }
        let selection = self.editor.selection_mut();
        selection.extend(held);
        selection.extend(free);
    }

    /// Connects the selected zones to `net` and refills them.
    fn connect_zone(&mut self, net: Option<copperweft_model::NetId>) {
        self.editor.set_zone_net(&mut self.board, net);
        let filled = self.refill_zones();
        self.status = tr!("Refilled {filled} zones", filled = filled);
    }

    /// When the selected component changes, swaps the value and part number fields to that component's,
    /// so the current value is seen where it is edited and a fix does not mean retyping everything.
    fn sync_part_fields(&mut self) {
        let chosen = self
            .editor
            .selection()
            .iter()
            .find_map(|object| match object {
                copperweft_edit::ObjectRef::Component(id) => Some(id),
                _ => None,
            });
        // The DNP tick is never a choice waiting to be applied, so it follows the board on every
        // frame: undo changes it with the same component still selected
        if let Some(part) = chosen.and_then(|id| self.board.components.get(id)) {
            self.part_dnp = part.dnp;
        }
        if chosen == self.part_shown {
            return;
        }
        self.part_shown = chosen;
        if let Some(part) = chosen.and_then(|id| self.board.components.get(id)) {
            self.part_value = part.value.clone();
            self.part_maker = part
                .sourcing
                .as_ref()
                .and_then(|s| s.manufacturer.clone())
                .unwrap_or_default();
            self.part_mpn = part
                .sourcing
                .as_ref()
                .and_then(|sourcing| sourcing.mpn.clone())
                .unwrap_or_default();
        }
    }

    /// Makes the net and role choices start from **what the selected zone or net has now**.
    ///
    /// Showing the previous choice instead would connect a zone to another net, or give a net
    /// another role, at the press of a button. A choice made by hand stays until the selection,
    /// or what it has, changes.
    fn sync_net_fields(&mut self) {
        let zones: Vec<_> = self
            .editor
            .selection()
            .iter()
            .filter_map(|object| match object {
                copperweft_edit::ObjectRef::Zone(id) => {
                    self.board.zones.get(id).map(|zone| (id, zone.net))
                }
                _ => None,
            })
            .collect();
        if zones != self.zones_shown {
            self.zone_choice = zones.first().and_then(|(_, net)| *net);
            self.zone_mixed = zones.iter().any(|(_, net)| *net != self.zone_choice);
            self.zones_shown = zones;
        }
        let net = self
            .zone_net
            .and_then(|id| self.board.netlist.get(id).map(|net| (id, net.role)));
        if net != self.role_shown {
            if let Some((_, role)) = net {
                self.role_choice = role;
            }
            self.role_shown = net;
        }
    }

    /// Brings the drawn layers, the grid and the net names in line with the current state.
    fn sync_render(&mut self) {
        self.render.active_layer = self.editor.active_layer();
        self.render.grid = Some(self.editor.snap_settings().grid);
        self.render.visible_layers = if self.hidden_layers.is_empty() {
            Vec::new()
        } else {
            let shown: Vec<CopperLayer> = self
                .board
                .stackup
                .copper_layers()
                .filter(|layer| !self.hidden_layers.contains(layer))
                .collect();
            // Empty means "show everything", so when everything is hidden, put in 1 layer that cannot exist.
            if shown.is_empty() {
                vec![CopperLayer(u8::MAX)]
            } else {
                shown
            }
        };
        // The net name table is rebuilt only when the board changes (every frame would be heavy).
        let now = (
            self.editor.edits(),
            self.board.netlist.len(),
            self.board.components.len(),
        );
        if self.pin_nets_at != Some(now) {
            self.pin_nets_at = Some(now);
            self.render.pin_nets = self
                .board
                .netlist
                .iter()
                .flat_map(|(_, net)| {
                    net.pins.iter().map(|pin| {
                        (
                            (pin.pin.reference.clone(), pin.pin.pad.clone()),
                            net.name.clone(),
                        )
                    })
                })
                .collect();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let mut pressed: Vec<(egui::Key, egui::Modifiers)> = Vec::new();
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    pressed.push((*key, *modifiers));
                }
            }
        });
        // **While text is being typed, keys are not passed to the tools.**
        //
        // Otherwise typing "w" into a net name switches to the route tool, and Backspace
        // inside a field deletes the selected track. Only saving works from inside a field too.
        let typing = ctx.egui_wants_keyboard_input();
        for (key, modifiers) in pressed {
            let ctrl = modifiers.command;
            if typing && !(ctrl && key == egui::Key::S) {
                continue;
            }
            // **X switches between the schematic and the layout.** It only changes the view, so it works while the AI is working too
            if key == egui::Key::X && !ctrl {
                // From the 3D preview too: it is shown over the layout page, so X goes to the schematic
                self.go_to_page(self.workflow.page.other());
                continue;
            }
            // **No editing while the AI is working.** Only the keys for looking get through
            if self.locked() && key != egui::Key::F {
                if ctrl && key == egui::Key::S {
                    self.status = tr!("Editing is not possible while the AI is working").into();
                }
                continue;
            }
            // **In the 3D preview nothing is edited.** Passing the layout tools' keys would rotate and
            // delete components on a canvas that is not visible. Saving, undo and the like still work
            if self.view3d.on {
                match key {
                    egui::Key::S if ctrl && modifiers.shift => self.ask_save_as(),
                    egui::Key::S if ctrl => self.save(),
                    egui::Key::N if ctrl => self.new_board(),
                    egui::Key::O if ctrl => self.ask_open(),
                    egui::Key::Z if ctrl && modifiers.shift => self.redo_told(),
                    egui::Key::Z if ctrl => self.undo_told(),
                    egui::Key::F => self.view3d.fit(),
                    egui::Key::Escape => self.go_to_page(self.workflow.page),
                    _ => {}
                }
                continue;
            }
            // **While the schematic is shown, the keys are the schematic tools' keys.** Passing the board
            // tools' keys would rotate and delete components on the board that is not visible (R and F are taken by the schematic page)
            if self.workflow.page.is_schematic() {
                match key {
                    egui::Key::S if ctrl && modifiers.shift => self.ask_save_as(),
                    egui::Key::S if ctrl => self.save(),
                    egui::Key::N if ctrl => self.new_board(),
                    egui::Key::O if ctrl => self.ask_open(),
                    egui::Key::Z if ctrl && modifiers.shift => self.redo_told(),
                    egui::Key::Z if ctrl => self.undo_told(),
                    egui::Key::S => self.set_sheet_tool(sheet_edit::SheetTool::Select),
                    egui::Key::W => self.set_sheet_tool(sheet_edit::SheetTool::Wire),
                    egui::Key::Escape => {
                        if self.sheet.wire_from.take().is_some() {
                            self.status = tr!("Cancelled").into();
                        } else {
                            self.sheet.selected.clear();
                            self.sheet.pin = None;
                            self.sheet.net = None;
                        }
                    }
                    egui::Key::Delete | egui::Key::Backspace => self.sheet_delete(),
                    _ => {}
                }
                continue;
            }
            match key {
                egui::Key::Escape => self.editor.cancel(),
                egui::Key::Enter => self.editor.finish(&mut self.board),
                egui::Key::Delete | egui::Key::Backspace => self.delete_copper(),
                egui::Key::Z if ctrl && modifiers.shift => self.redo_told(),
                egui::Key::Z if ctrl => self.undo_told(),
                egui::Key::S if ctrl && modifiers.shift => self.ask_save_as(),
                egui::Key::S if ctrl => self.save(),
                egui::Key::N if ctrl => self.new_board(),
                egui::Key::O if ctrl => self.ask_open(),
                egui::Key::S => self.editor.set_tool(Tool::Select),
                egui::Key::W => self.editor.set_tool(Tool::Route),
                egui::Key::Z if !ctrl => self.editor.set_tool(Tool::Zone),
                egui::Key::O if !ctrl => self.editor.set_tool(Tool::Outline),
                egui::Key::K if !ctrl => self.editor.set_tool(Tool::Keepout),
                egui::Key::F => self.fit(),
                egui::Key::R => self.editor.rotate_components(&mut self.board),
                egui::Key::B => self.editor.flip_components(&mut self.board),
                // **The digits choose a layer.** Nine keys reach nine layers;
                // the layer list reaches the rest.
                key => {
                    const DIGITS: [egui::Key; 9] = [
                        egui::Key::Num1,
                        egui::Key::Num2,
                        egui::Key::Num3,
                        egui::Key::Num4,
                        egui::Key::Num5,
                        egui::Key::Num6,
                        egui::Key::Num7,
                        egui::Key::Num8,
                        egui::Key::Num9,
                    ];
                    let layer = DIGITS
                        .iter()
                        .position(|digit| *digit == key)
                        .and_then(|index| u8::try_from(index).ok())
                        .map(CopperLayer)
                        .filter(|layer| self.board.stackup.has(*layer));
                    if let Some(layer) = layer {
                        self.set_layer(layer);
                    }
                }
            }
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        self.canvas_rect = rect;
        self.view = Viewport::new(f64::from(rect.width()), f64::from(rect.height()));
        if self.fit_on_first_layout && rect.is_positive() {
            self.fit_on_first_layout = false;
            self.fit();
        }
        painter.rect_filled(rect, 0.0, to_egui(self.render.palette.background));
        // How near "near" is, for snapping and for picking, is a distance on the screen
        self.editor.snap_settings().follow(&self.camera);

        // Screen positions are handled with the top-left corner as the origin. Shift by the width of the panels.
        let local = |at: egui::Pos2| {
            Screen::new(f64::from(at.x - rect.min.x), f64::from(at.y - rect.min.y))
        };

        // A left drag moves components. **A press alone moves nothing** (the `Editor`'s job).
        //
        // **The grab position is "where the button went down".** egui reports "a drag has started"
        // only after the pointer has moved, so the coordinate at that time is already **after the move**.
        // Picking there tries to grab where there is no component, and nothing happens.
        // **While the AI is working, the board can only be looked at** (panning and zooming get through below)
        let locked = self.locked();
        // **Nor does a press that began on the hint edit what is behind it**, wherever it ends.
        // Panning and zooming get through there as well, which a widget over the hint would stop
        if let Some(at) = ui.input(|input| {
            input.events.iter().rev().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos, pressed: true, ..
                } => Some(*pos),
                _ => None,
            })
        }) {
            self.press_on_hint = self.hint_rect.is_some_and(|hint| hint.contains(at));
        }
        let editable = !locked && !self.press_on_hint;
        if editable
            && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            let at = self.camera.to_world(local(origin), self.view);
            self.editor.begin_drag(&self.board, at);
            // **A drag from empty space is a box selection.** When a component was grabbed, it moves.
            if self.editor.tool() == Tool::Select && !self.editor.is_dragging() {
                self.box_from = Some((at, origin));
            }
        }
        if editable
            && response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(cursor) = response.interact_pointer_pos()
        {
            let at = self.camera.to_world(local(cursor), self.view);
            if let Some((from, _)) = self.box_from.take() {
                let add = ui.input(|input| input.modifiers.shift);
                self.editor.select_within(
                    &self.board,
                    copperweft_geom::Aabb::from_corners(from, at),
                    add,
                );
                let count = self.editor.selection().len();
                self.status = tr!("Box-selected: {count} objects", count = count);
            } else {
                self.editor.end_drag(&mut self.board, at);
                // Why it could not be moved, and what was not allowed to follow
                if let Some(why) = self.editor.take_refusal() {
                    self.status = why;
                }
            }
        }
        if !response.dragged_by(egui::PointerButton::Primary) {
            self.box_from = None;
        }

        // Grab the screen and move it (middle button / right drag)
        if response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Secondary)
        {
            let delta = response.drag_delta();
            self.camera = self.camera.panned(f64::from(delta.x), f64::from(delta.y));
        }

        if let Some(cursor) = response.hover_pos() {
            // Zoom. **What is under the cursor does not move** (the `Camera`'s job).
            //
            // **1 notch = 1 step.** Smooth scrolling (`smooth_scroll_delta`) delivers
            // 1 notch spread over several frames, so counting 1 step per frame
            // jumps 11 steps for 1 notch. Accumulate the raw amount, and take 1 step each time a notch's worth has built up.
            self.wheel += ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                            egui::MouseWheelUnit::Point => delta.y,
                            // 1 line or 1 page counts as 1 notch
                            egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                                delta.y * WHEEL_NOTCH
                            }
                        }),
                        _ => None,
                    })
                    .sum::<f32>()
            });
            while self.wheel.abs() >= WHEEL_NOTCH {
                let steps = if self.wheel > 0.0 { -1 } else { 1 };
                self.camera = self.camera.zoomed(steps, local(cursor), self.view);
                self.wheel -= WHEEL_NOTCH.copysign(self.wheel);
            }
            self.editor.snap_settings().follow(&self.camera);
            let at = self.camera.to_world(local(cursor), self.view);
            // Show where it snapped to. **Where a press would place something** is given in numbers.
            self.cursor = Some(self.editor.hover(&self.board, at));
        } else {
            self.cursor = None;
        }

        // A crosshair while a drawing tool is held. It shows that **pressing now places something**.
        if response.hovered() {
            ui.ctx().set_cursor_icon(if locked {
                egui::CursorIcon::NotAllowed
            } else if self.editor.is_dragging() {
                egui::CursorIcon::Grabbing
            } else if self.editor.tool() == Tool::Select {
                egui::CursorIcon::Default
            } else {
                egui::CursorIcon::Crosshair
            });
        }

        // **With a drawing tool, a press that slides a little still counts as 1 press.**
        //
        // egui treats a move of a few pixels after the press as a "drag" and reports no click.
        // With the select tool that is what moves components, but while drawing a line or an area,
        // a slight movement of the hand leaves the point unplaced, and "pressing does nothing".
        let drawing = self.editor.tool() != Tool::Select;
        let pressed = editable
            && (response.clicked()
                || (drawing && response.drag_stopped_by(egui::PointerButton::Primary)));
        if pressed && let Some(cursor) = response.interact_pointer_pos() {
            let at = self.camera.to_world(local(cursor), self.view);
            // **Take over the net of the pressed pad.** Without the person specifying anything,
            // the copper gets a net and takes part in the checks, the ratsnest and autorouting.
            if self.editor.tool() == Tool::Route
                && matches!(self.editor.state(), copperweft_view::ToolState::Idle)
            {
                let net = self.net_under(at);
                self.editor.set_active_net(net);
                // So that the editor can see whether this is a class the keepout lets through as an exception
                let class = net
                    .and_then(|net| self.board.netlist.get(net))
                    .and_then(|net| {
                        self.rules
                            .board_rules(&self.board)
                            .net_classes
                            .assigned_class(&net.name)
                            .map(str::to_owned)
                    });
                self.editor.set_active_class(class);
            }
            let modifiers = ui.input(|input| Modifiers {
                add: input.modifiers.shift,
                toggle: input.modifiers.command,
            });
            self.editor.click(&mut self.board, at, modifiers);
            if let Some(why) = self.editor.take_refusal() {
                self.status = why;
            }
        }
        if editable && response.double_clicked() {
            self.editor.finish(&mut self.board);
        }
        // **A right click ends the track in progress at that point.** Separate from a right drag (which moves the screen).
        if editable && response.secondary_clicked() {
            self.editor.finish_or_cancel(&mut self.board);
        }

        self.sync_render();
        let scene = copperweft_render::build(
            &self.board,
            &self.camera,
            self.view,
            self.editor.selection(),
            self.editor.state(),
            self.editor.hover_snap(),
            &self.render,
        );
        paint(&painter, rect.min, &scene);
        // Text (reference designators, pad numbers and net names). `copperweft-render` decided what goes where.
        for label in &scene.labels {
            let anchor = match label.align {
                copperweft_render::LabelAlign::Left => egui::Align2::LEFT_CENTER,
                copperweft_render::LabelAlign::Right => egui::Align2::RIGHT_CENTER,
                copperweft_render::LabelAlign::Center => egui::Align2::CENTER_CENTER,
            };
            painter.text(
                egui::pos2(
                    rect.min.x + narrow(label.at.x),
                    rect.min.y + narrow(label.at.y),
                ),
                anchor,
                &label.text,
                egui::FontId::proportional(narrow(label.size_px)),
                to_egui(label.color),
            );
        }

        // The frame of a box selection in progress.
        if let Some((_, from)) = self.box_from
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let frame = egui::Rect::from_two_pos(from, pointer);
            painter.rect(
                frame,
                0.0,
                theme::ACCENT.gamma_multiply(0.12),
                egui::Stroke::new(1.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
        }

        // **Where the grabbed components will go**, shown while dragging. The frame comes from
        // the same calculation as on release (the move rounded to the grid).
        if let Some(pointer) = response.interact_pointer_pos().or(response.hover_pos())
            && let Some(delta) = self
                .editor
                .drag_preview(self.camera.to_world(local(pointer), self.view))
            && (delta.x != Nm::ZERO || delta.y != Nm::ZERO)
        {
            let ghost = to_egui(self.render.palette.selection);
            for object in self.editor.selection().iter() {
                let copperweft_edit::ObjectRef::Component(id) = object else {
                    continue;
                };
                let Some(component) = self.board.components.get(id) else {
                    continue;
                };
                let Some(footprint) = self.board.footprints.get(component.footprint) else {
                    continue;
                };
                let placement = component.transform();
                let moved = |area: copperweft_geom::Aabb| {
                    let a = self.camera.to_screen(area.min() + delta, self.view);
                    let b = self.camera.to_screen(area.max() + delta, self.view);
                    egui::Rect::from_two_pos(
                        egui::pos2(rect.min.x + narrow(a.x), rect.min.y + narrow(a.y)),
                        egui::pos2(rect.min.x + narrow(b.x), rect.min.y + narrow(b.y)),
                    )
                };
                for pad in &footprint.pads {
                    painter.rect_filled(
                        moved(pad.bounds_in_board(placement)),
                        1.0,
                        ghost.gamma_multiply(0.35),
                    );
                }
                painter.rect_stroke(
                    moved(
                        component
                            .bounds_in_board(footprint)
                            .inflated(Nm::new(150_000)),
                    ),
                    1.0,
                    egui::Stroke::new(1.0, ghost),
                    egui::StrokeKind::Middle,
                );
            }
        }

        // **Where the dragged segment and the tracks that follow will go.** They are drawn from the same calculation as on release,
        // so what is seen is what gets committed. While dragged to where it cannot move, no line is drawn and the reason is given
        if self.editor.is_dragging()
            && let Some(pointer) = response.interact_pointer_pos().or(response.hover_pos())
        {
            let at = self.camera.to_world(local(pointer), self.view);
            match self.editor.drag_tracks(&self.board, at) {
                Ok(ghosts) => {
                    let ghost = to_egui(self.render.palette.selection);
                    for track in &ghosts {
                        let points: Vec<egui::Pos2> = track
                            .points
                            .iter()
                            .map(|point| {
                                let on = self.camera.to_screen(*point, self.view);
                                egui::pos2(rect.min.x + narrow(on.x), rect.min.y + narrow(on.y))
                            })
                            .collect();
                        let width = {
                            // The track width as a screen length (map 2 points and take the difference)
                            let origin = copperweft_geom::Point::new(Nm::ZERO, Nm::ZERO);
                            let across = copperweft_geom::Point::new(track.width, Nm::ZERO);
                            let (a, b) = (
                                self.camera.to_screen(origin, self.view),
                                self.camera.to_screen(across, self.view),
                            );
                            narrow((b.x - a.x).abs()).max(1.5)
                        };
                        painter.add(egui::Shape::line(
                            points,
                            egui::Stroke::new(width, ghost.gamma_multiply(0.55)),
                        ));
                    }
                }
                Err(why) => {
                    painter.text(
                        pointer + egui::vec2(14.0, 14.0),
                        egui::Align2::LEFT_TOP,
                        why,
                        egui::FontId::proportional(12.0),
                        theme::WARN,
                    );
                }
            }
        }

        // The thin lines for unrouted connections. **What still remains** is laid faintly over the copper.
        for (from, to) in self.drc.rats.iter().filter(|_| !self.drc.hide_overlays) {
            let a = self.camera.to_screen(*from, self.view);
            let b = self.camera.to_screen(*to, self.view);
            painter.line_segment(
                [
                    egui::pos2(rect.min.x + narrow(a.x), rect.min.y + narrow(a.y)),
                    egui::pos2(rect.min.x + narrow(b.x), rect.min.y + narrow(b.y)),
                ],
                egui::Stroke::new(
                    1.0,
                    egui::Color32::from_rgba_unmultiplied(0xa8, 0xd4, 0xff, 150),
                ),
            );
        }

        // The check marks. **DRC (copper) and ERC (circuit) get different colours**: they are fixed in different places.
        // The violation marks go last, on top of the board. **One that is overlooked stays until shipping.**
        let hover = response.hover_pos();
        let mut nearest: Option<(f32, egui::Pos2, &str, egui::Color32)> = None;
        if let Some(at) = self.focus_mark {
            let p = self.camera.to_screen(at, self.view);
            let center = rect.min + egui::vec2(narrow(p.x), narrow(p.y));
            painter.circle_stroke(center, 15., egui::Stroke::new(2., theme::WARN));
        }
        let marks = self
            .erc
            .marks
            .iter()
            .map(|mark| (mark, theme::WARN, 9.0))
            .chain(self.drc.marks.iter().map(|mark| (mark, theme::DANGER, 7.0)));
        for ((at, message), color, radius) in marks.filter(|_| !self.drc.hide_overlays) {
            let screen = self.camera.to_screen(*at, self.view);
            let center = egui::pos2(rect.min.x + narrow(screen.x), rect.min.y + narrow(screen.y));
            if !rect.contains(center) {
                continue;
            }

            painter.circle(
                center,
                radius,
                color.gamma_multiply(0.18),
                egui::Stroke::new(2.0, color),
            );

            if let Some(hover) = hover {
                let distance = hover.distance(center);
                if distance <= radius + 5.0 && nearest.is_none_or(|(best, ..)| distance < best) {
                    nearest = Some((distance, center, message, color));
                }
            }
        }
        // **Putting the cursor on a mark shows the reason**: a circle alone does not say
        // what the violation is.
        if let Some((_, center, message, color)) = nearest {
            let galley = painter.layout(
                message.to_owned(),
                egui::FontId::proportional(12.0),
                theme::TEXT,
                320.0,
            );
            let size = galley.size() + egui::vec2(20.0, 12.0);
            let mut corner = center + egui::vec2(14.0, 14.0);
            corner.x = corner
                .x
                .min(rect.max.x - size.x - 4.0)
                .max(rect.min.x + 4.0);
            corner.y = corner
                .y
                .min(rect.max.y - size.y - 4.0)
                .max(rect.min.y + 4.0);
            let card = egui::Rect::from_min_size(corner, size);
            painter.rect(
                card,
                egui::CornerRadius::same(6),
                theme::RAISED,
                egui::Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
            painter.galley(card.min + egui::vec2(10.0, 6.0), galley, theme::TEXT);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Before looking at input, load what others (the AI) wrote ([`share`])
        self.ai_poll(&ctx);
        self.share_begin(&ctx);
        self.guard_close(&ctx);
        if self.review_panel.is_none() && self.kicad_dialog.is_none() && !self.asking() {
            self.keys(&ctx);
        }
        self.take_dropped_files(&ctx);
        self.sync_sheet();
        self.refresh_drc_for_frame(&ctx);
        self.sync_part_fields();
        self.sync_net_fields();

        // Show the name and the unsaved mark in the window title. The operating system is told only when it changes.
        let title = format!(
            "{}{} — Copperweft",
            self.title(),
            if self.is_modified() { " ●" } else { "" }
        );
        if title != self.title_shown {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title_shown = title;
        }

        egui::Panel::top("top_bar")
            .exact_size(theme::TOP_BAR)
            .resizable(false)
            .frame(theme::panel(10, 0))
            .show(ui, |ui| {
                // While the AI is working, save, undo, new and open cannot be pressed either
                if self.locked() {
                    ui.disable();
                }
                self.top_bar(ui);
            });
        egui::Panel::top("page_bar")
            .exact_size(34.0)
            .resizable(false)
            .frame(theme::panel(10, 0))
            .show(ui, |ui| self.page_bar(ui));
        egui::Panel::bottom("status_bar")
            .exact_size(theme::STATUS_BAR)
            .resizable(false)
            .frame(theme::panel(10, 0))
            .show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("tool_rail")
            .exact_size(theme::TOOL_RAIL)
            .resizable(false)
            .frame(theme::panel(0, 6))
            .show(ui, |ui| {
                // The tools are the layout's: there is nothing for them to act on in the 3D preview
                if self.locked() || self.view3d.on {
                    ui.disable();
                }
                self.tool_rail(ui);
            });
        egui::Panel::right("inspector")
            .default_size(312.0)
            .size_range(280.0..=460.0)
            .frame(theme::panel(10, 6))
            .show(ui, |ui| self.side_panel(ui));
        // **The conversation with the AI is shown whichever tab is open.** Even while the AI is working,
        // this alone can be pressed (write the next instruction, stop)
        let dock = egui::Panel::bottom("ai_dock")
            .resizable(false)
            .frame(theme::panel(10, 8))
            .show(ui, |ui| self.ai_dock(ui));
        self.ai.dock = Some(dock.response.rect);
        egui::CentralPanel::no_frame().show(ui, |ui| {
            // The schematic and the layout are 2 pages of the same design ([`design`]).
            if self.view3d.on {
                self.canvas_3d(ui);
            } else if self.workflow.page.is_schematic() {
                self.schematic_canvas(ui);
            } else {
                self.layout_canvas(ui);
            }
            self.lock_banner(ui);
        });
        self.save_as_dialog(&ctx);
        self.file_dialogs(&ctx);
        self.confirm_dialogs(&ctx);
        self.show_review_panel(&ctx);
        self.show_kicad_dialog(&ctx);
        self.share_end();
        self.quit
            .note_unsaved(self.is_modified() && !self.close_allowed);
    }
}

/// Copies a folder and everything in it.
fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
