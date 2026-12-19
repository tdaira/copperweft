//! The 2 pages of a design (schematic and layout), and the schematic page.
//!
//! **The schematic and the layout are 2 views of 1 design.** The source of truth for connectivity is the one netlist,
//! and both pages look at it, so moving between them needs no "synchronisation" and no gate: real design
//! goes back and forth (pins are swapped when routing gets tight, a component is added when placement shows
//! something missing). Only these 2 things are needed:
//!
//! - **When the circuit changes, the work left on the board is known** ([`App::work_left`], `board_left` in
//!   `status`). Added components are lined up outside the board, and the machine's tracks on nets whose
//!   connections changed are discarded ([`crate::circuit`])
//! - **The selection crosses pages** ([`App::go_to_page`]). A component selected on the schematic is selected
//!   on the board too
//!
//! How far the design has come is told by the check counts (ERC, DRC, the work left on the board), not by
//! a mark a person sets.
//!
//! # Who the page being shown belongs to
//!
//! The window. Not the design. So changing the page does not make the design "unsaved", and it can be changed while the AI
//! is working too (looking breaks nothing). Even when someone else rewrites the project,
//! the window keeps the page it is showing ([`crate::share`]).
//!
//! # What the schematic holds
//!
//! The source of truth for connectivity is the netlist. The schematic ([`copperweft_model::Schematic`]) holds
//! only where the symbols are placed; the wires and labels are derived from the netlist every time
//! ([`copperweft_circuit::derive`]). So the picture and the circuit cannot disagree.

use std::path::Path;

use copperweft_circuit::Drawing;
use copperweft_geom::Point;
use copperweft_i18n::{tr, tr_key};
use copperweft_model::{Placed, Symbol};
use copperweft_project::WORKFLOW_FILE;
use copperweft_units::{Angle, Nm};
use copperweft_view::{Camera, Screen, Viewport};
use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::paint::{narrow, paint, to_egui};
use crate::{App, theme};

/// A page of the design.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Page {
    /// The schematic. Choose the components, connect them, decide the values.
    #[default]
    Schematic,
    /// The layout. Board outline, placement, antenna, zones, routing.
    Layout,
}

impl Page {
    pub(crate) const ALL: [Page; 2] = [Page::Schematic, Page::Layout];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Page::Schematic => tr!("Schematic"),
            Page::Layout => tr!("Layout"),
        }
    }

    /// The name used by the tools (commands) and when saving.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Page::Schematic => "schematic",
            Page::Layout => "layout",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Page> {
        match key {
            "schematic" => Some(Page::Schematic),
            "layout" => Some(Page::Layout),
            _ => None,
        }
    }

    /// Whether this is the schematic page (otherwise the board).
    pub(crate) fn is_schematic(self) -> bool {
        self == Page::Schematic
    }

    /// The other page.
    pub(crate) fn other(self) -> Page {
        match self {
            Page::Schematic => Page::Layout,
            Page::Layout => Page::Schematic,
        }
    }

    /// What a person checks on this page. It goes into the request to the AI and the tools' replies (it is not written in the window).
    pub(crate) fn what_to_check(self) -> &'static str {
        match self {
            Page::Schematic => {
                "whether the components, connections and values match \
                 the datasheet's reference circuit"
            }
            Page::Layout => "board outline, placement, antenna, zones, routing",
        }
    }
}

/// One line of who said or did what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LogEntry {
    /// The page the person was looking at then.
    pub(crate) page: Page,
    /// `human` (an instruction), `ai` (a reply), `tool` (what a tool did).
    pub(crate) who: String,
    /// What the person typed or the AI said, as it was. With a [`Note`], only
    /// the note's data (what the AI had said until then, the system's reason).
    pub(crate) text: String,
    /// Set when the line is the window's own and not something anyone typed.
    /// Absent in files written before notes existed: their lines are all text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<Note>,
}

/// What the window itself records in the log. **Stored as a kind, worded when
/// shown**: a project file holds no translated sentence, so a log written in
/// one language reads in another, and no code has to recognise a sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Note {
    /// The person reverted to the backup taken before asking.
    Reverted,
    /// The person stopped the AI. The text is what it had said until then.
    Stopped,
    /// The AI finished without saying anything.
    Silent,
    /// The AI ended in failure. The text is what it said and complained of.
    Failed { status: String },
    /// The AI could not be started. The text is the system's reason.
    NotStarted,
    /// The AI's end could not be waited for.
    Unwaited,
    /// The run vanished without a result.
    Lost,
}

impl LogEntry {
    /// The line as the person reads it, in the window's language.
    pub(crate) fn shown(&self) -> String {
        if self.who == "ai"
            && let Some(question) = crate::ai::input_question(&self.text)
        {
            return question.to_owned();
        }
        self.worded(copperweft_i18n::lookup)
    }

    /// The line in English: for the request text given to the AI and for what
    /// the tools print, which do not depend on the window's language.
    pub(crate) fn english(&self) -> String {
        self.worded(|source| source)
    }

    fn worded(&self, lookup: fn(&'static str) -> &'static str) -> String {
        let Some(note) = &self.note else {
            return self.text.clone();
        };
        let sentence = match note {
            Note::Reverted => lookup(tr_key!(
                "Undid the AI's changes and reverted to before asking"
            ))
            .to_owned(),
            Note::Stopped => lookup(tr_key!(
                "You stopped the AI. The changes made up to that point remain"
            ))
            .to_owned(),
            Note::Silent => lookup(tr_key!("(Finished without saying anything)")).to_owned(),
            Note::Failed { status } => copperweft_i18n::render(
                lookup(tr_key!("The AI ended in failure ({status})")),
                &[("status", status)],
            ),
            // The reason is inside the sentence, not after it
            Note::NotStarted => {
                return copperweft_i18n::render(
                    lookup(tr_key!(
                        "Could not start the AI: {why}. Install the `claude` command (Claude Code), \
                         or put the command to run in the environment variable COPPERWEFT_AI_COMMAND"
                    )),
                    &[("why", &self.text)],
                );
            }
            Note::Unwaited => lookup(tr_key!("Could not wait for the AI to finish")).to_owned(),
            Note::Lost => lookup(tr_key!(
                "The process that was running the AI vanished partway"
            ))
            .to_owned(),
        };
        format!("{sentence}\n{}", self.text).trim().to_owned()
    }
}

/// The record of how the design proceeds. Kept in the project's `workflow.json`.
///
/// **Kept apart from the board itself (the files `project.json` ties together).** This is not a design
/// artefact but a record of how the work proceeds, and when it changes the manufactured product does not.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Workflow {
    /// The page last shown (the next time the project is opened, it starts there).
    #[serde(default)]
    pub(crate) page: Page,
    #[serde(default)]
    pub(crate) log: Vec<LogEntry>,
}

impl Workflow {
    /// The default if there is none (start from the schematic). **It also opens with the default when the file cannot be read**:
    /// even if the record of how the work proceeds is broken, the design itself must open.
    pub(crate) fn load(project: &Path) -> Self {
        std::fs::read_to_string(project.join(WORKFLOW_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub(crate) fn note(&mut self, who: &str, text: impl Into<String>) {
        self.log.push(LogEntry {
            page: self.page,
            who: who.to_owned(),
            text: text.into(),
            note: None,
        });
    }

    /// Records something the window itself did, with the data that goes with it.
    pub(crate) fn note_own(&mut self, who: &str, note: Note, text: impl Into<String>) {
        self.log.push(LogEntry {
            page: self.page,
            who: who.to_owned(),
            text: text.into(),
            note: Some(note),
        });
    }
}

/// The work left on the board. What has to be done for the board to catch up after the circuit changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct WorkLeft {
    /// Components not placed yet (still stacked at the origin, or outside the board).
    pub(crate) to_place: usize,
    /// Connections not made yet. Unknown when the checks are switched off.
    pub(crate) to_route: Option<usize>,
}

/// The state of the schematic page.
#[derive(Debug)]
pub(crate) struct SchematicView {
    pub(crate) camera: Camera,
    /// Not fitted to the whole yet (just opened, or just rebuilt).
    pub(crate) fit_pending: bool,
    /// Zoom in on this functional block (or component) instead of the whole. Used by the tool that produces pictures.
    pub(crate) focus: Option<String>,
    pub(crate) selected: Vec<String>,
    pub(crate) net: Option<String>,
    /// The tool in hand ([`crate::sheet_edit`]).
    pub(crate) tool: crate::sheet_edit::SheetTool,
    /// With the wire tool, the pin pressed first.
    pub(crate) wire_from: Option<copperweft_model::PinRef>,
    /// The selected pin.
    pub(crate) pin: Option<copperweft_model::PinRef>,
    /// The pin under the cursor (the wire tool shows what can be pressed).
    hover_pin: Option<copperweft_model::PinRef>,
    /// The cursor position (sheet coordinates).
    pub(crate) cursor: Option<Point>,
    /// How a component appears on the schematic while it is gone from the board. Brought back if an undo restores the component.
    pub(crate) shelved: std::collections::BTreeMap<String, copperweft_model::SymbolInstance>,
    /// The edit count when the schematic was last brought in line with the board's components.
    pub(crate) synced: Option<u64>,
    /// The "Parts" tab: the list of library parts, the filter, and the selected part number.
    pub(crate) shelf: Vec<crate::sheet_edit::Shelf>,
    pub(crate) shelf_read: bool,
    pub(crate) shelf_filter: String,
    pub(crate) shelf_pick: Option<String>,
    /// The "Import a KiCad part" fields.
    pub(crate) kicad: crate::kicad_part::KicadImport,
    /// The "Selection" tab: the value field, and which component it belongs to.
    pub(crate) value_text: String,
    pub(crate) value_of: Option<String>,
    /// The grabbed symbol, and the offset from the grabbed point to the symbol's origin.
    drag: Option<(String, Point)>,
    /// The position and rotation when grabbed. On release, the move from here goes into the history.
    drag_from: Option<(Point, Angle)>,
    /// The history of symbol moves ([`crate::sheet_edit::SheetMove`]), and the undone ones.
    pub(crate) moves: Vec<crate::sheet_edit::SheetMove>,
    pub(crate) unmoves: Vec<crate::sheet_edit::SheetMove>,
    /// The board's edit count when the history was last touched.
    pub(crate) history_edits: u64,
    /// The derived wires and labels. Thrown away when the circuit or the placement changes.
    drawing: Option<Drawing>,
    wheel: f32,
}

impl Default for SchematicView {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            fit_pending: true,
            focus: None,
            selected: Vec::new(),
            net: None,
            tool: crate::sheet_edit::SheetTool::default(),
            wire_from: None,
            pin: None,
            hover_pin: None,
            cursor: None,
            shelved: std::collections::BTreeMap::new(),
            synced: None,
            shelf: Vec::new(),
            shelf_read: false,
            shelf_filter: String::new(),
            shelf_pick: None,
            kicad: crate::kicad_part::KicadImport::default(),
            value_text: String::new(),
            value_of: None,
            drag: None,
            drag_from: None,
            moves: Vec::new(),
            unmoves: Vec::new(),
            history_edits: 0,
            drawing: None,
            wheel: 0.0,
        }
    }
}

impl SchematicView {
    /// The circuit or the placement changed. Derive the wires and labels again.
    pub(crate) fn invalidate(&mut self) {
        self.drawing = None;
    }
}

/// The grid symbols are placed on (1.27mm). Pin tips line up with each other.
const SHEET_GRID: Nm = Nm::new(1_270_000);

pub(crate) fn snapped(at: Point) -> Point {
    let snap = |value: Nm| {
        let step = SHEET_GRID.as_nm();
        Nm::new((value.as_nm() + step / 2).div_euclid(step) * step)
    };
    Point::new(snap(at.x), snap(at.y))
}

impl App {
    /// Looks up a symbol by name.
    pub(crate) fn symbol_named(&self, name: &str) -> Option<&Symbol> {
        self.symbols.iter().find(|symbol| symbol.name == name)
    }

    /// The schematic's wires and labels (derived).
    pub(crate) fn drawing(&mut self) -> &Drawing {
        if self.sheet.drawing.is_none() {
            let drawing =
                copperweft_circuit::derive(&self.schematic, &self.board.netlist, |name| {
                    self.symbols.iter().find(|symbol| symbol.name == name)
                });
            self.sheet.drawing = Some(drawing);
        }
        self.sheet.drawing.as_ref().expect("set just above")
    }

    /// Rearranges the schematic automatically. Symbols a person moved are not moved.
    pub(crate) fn layout_schematic(&mut self) {
        let symbols = &self.symbols;
        let previous = &self.schematic;
        let board = &self.board;
        let laid = copperweft_circuit::auto_layout(
            &board.netlist,
            |reference| {
                // The symbol name is the one in the previous schematic if there is one, otherwise the component's part number or value
                let name = previous
                    .get(reference)
                    .map(|instance| instance.symbol.clone())
                    .or_else(|| {
                        let component = board
                            .components
                            .values()
                            .find(|component| component.reference == reference)?;
                        component
                            .sourcing
                            .as_ref()
                            .and_then(|sourcing| sourcing.mpn.clone())
                            .or_else(|| Some(component.value.clone()))
                    })?;
                let symbol = symbols
                    .iter()
                    .find(|symbol| symbol.name.eq_ignore_ascii_case(&name))?;
                let block = previous
                    .get(reference)
                    .and_then(|instance| instance.block.clone());
                Some((symbol, block))
            },
            previous,
            &copperweft_circuit::LayoutOptions::default(),
        );
        self.schematic = laid;
        self.sheet.invalidate();
        self.sheet.fit_pending = true;
        self.extra_edits += 1;
    }

    /// Moves a symbol (and records that a person placed it).
    pub(crate) fn move_symbol(
        &mut self,
        reference: &str,
        at: Point,
        rotation: Option<Angle>,
    ) -> bool {
        let Some(instance) = self.schematic.get_mut(reference) else {
            return false;
        };
        instance.at = snapped(at);
        if let Some(rotation) = rotation {
            instance.rotation = rotation;
        }
        instance.placed_by = Placed::Human;
        self.sheet.invalidate();
        self.extra_edits += 1;
        true
    }

    /// The page bar. Shown right below the top bar. **Only the tabs that switch between the 2 pages,
    /// and the 3D tab.**
    ///
    /// **Nothing stands between the tabs.** The work left on the board (unplaced, unrouted) comes and
    /// goes with the state of the board, and written here it would push the 3D tab aside whenever it
    /// appeared. The counts are in the top bar's right-hand corner, on the layout page, and in `status`.
    ///
    /// It carries no description of the page and no "tell the AI what to fix, or fix it by hand" (repeating in words
    /// what can be seen turns the bar into reading matter and buries what is needed). The AI's state and the stop button
    /// are always shown in the bar below the canvas ([`App::ai_dock`]).
    pub(crate) fn page_bar(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Max), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let current = self.workflow.page;
            for page in Page::ALL {
                // **The page can be changed even while the AI is working.** Looking breaks nothing
                // While the 3D preview is shown, neither page is the one being looked at
                if theme::tab(ui, page == current && !self.view3d.on, page.label(), 13.0)
                    .on_hover_text(tr!(
                        "Press X to switch. The selected component stays selected on the other page"
                    ))
                    .clicked()
                {
                    self.go_to_page(page);
                }
            }
            // **The 3D preview sits beside the pages, and is not one** ([`crate::view3d`]): nothing is
            // edited in it. It can be opened while the AI is working too
            if theme::tab(ui, self.view3d.on, tr!("3D"), 13.0)
                .on_hover_text(tr!(
                    "The board as it will be made: solder mask, silkscreen and component bodies. \
                     Nothing can be edited here"
                ))
                .clicked()
            {
                self.show_3d();
            }
            if !self.workflow.page.is_schematic() && !self.view3d.on {
                ui.add_space(12.);
                ui.checkbox(&mut self.layout_hints, tr!("Show hints"));
            }
        });
    }

    /// Switches the page. **The design does not change** (nor does it become unsaved).
    ///
    /// The selected components stay selected on the other page: this removes the chore of deciding on "this component" in the
    /// schematic and then finding it again on the board.
    pub(crate) fn go_to_page(&mut self, page: Page) {
        let from = self.workflow.page;
        // **Going to a page leaves the 3D preview**, whoever asks: a tab, X, or an import that
        // shows its result on the schematic ([`crate::view3d`])
        let from_3d = std::mem::take(&mut self.view3d.on);
        if from == page {
            if from_3d {
                self.status = tr!("Page: {page}", page = page.label());
            }
            return;
        }
        // **The component selection is always the same on the 2 pages.** When the rule was "take the selection along if
        // there is one, otherwise keep the destination's", changing the page after reselecting or deselecting on one side
        // left the previous component (or pin) showing in the right panel.
        match from {
            Page::Schematic => {
                // If only a pin is selected, take that pin's component along
                let mut wanted: Vec<String> = self.sheet.selected.clone();
                if wanted.is_empty()
                    && let Some(pin) = &self.sheet.pin
                {
                    wanted.push(pin.reference.clone());
                }
                let picked: Vec<_> = self
                    .board
                    .components
                    .iter()
                    .filter(|(_, component)| wanted.contains(&component.reference))
                    .map(|(id, _)| copperweft_edit::ObjectRef::Component(*id))
                    .collect();
                // Tracks, vias and zones exist only on the board. Leave them selected
                let kept: Vec<_> = self
                    .editor
                    .selection()
                    .iter()
                    .filter(|object| !matches!(object, copperweft_edit::ObjectRef::Component(_)))
                    .collect();
                let selection = self.editor.selection_mut();
                selection.clear();
                selection.extend(if picked.is_empty() { kept } else { picked });
            }
            Page::Layout => {
                // Discard a track or a drag in progress, so that nothing is left to continue on a page that is not visible
                self.editor.cancel();
                self.box_from = None;
                let picked: Vec<String> = self
                    .editor
                    .selection()
                    .iter()
                    .filter_map(|object| match object {
                        copperweft_edit::ObjectRef::Component(id) => self
                            .board
                            .components
                            .get(id)
                            .map(|component| component.reference.clone()),
                        _ => None,
                    })
                    .collect();
                // If a pin of the same component was selected, keep it (the person is still looking at 1 component)
                let same_part = self
                    .sheet
                    .pin
                    .as_ref()
                    .is_some_and(|pin| picked.len() == 1 && picked[0] == pin.reference);
                if !same_part {
                    self.sheet.pin = None;
                }
                if !picked.is_empty() {
                    self.sheet.net = None;
                }
                self.sheet.selected = picked;
            }
        }
        self.workflow.page = page;
        self.status = tr!("Page: {page}", page = page.label());
    }

    /// The work left on the board.
    pub(crate) fn work_left(&self) -> WorkLeft {
        WorkLeft {
            to_place: self.parts_to_place(),
            // When the checks are off or have not run yet, say it is unknown (do not say 0)
            to_route: (self.drc.on && self.drc.checked.is_some()).then_some(self.drc.rats.len()),
        }
    }

    /// Fits the schematic to the whole.
    pub(crate) fn fit_schematic(&mut self, view: Viewport) {
        // If a functional block is named, fit only that (the tool that produces pictures zooms in on it)
        let shown = match &self.sheet.focus {
            Some(block) => copperweft_model::Schematic {
                symbols: self
                    .schematic
                    .symbols
                    .iter()
                    .filter(|instance| {
                        instance.block.as_deref() == Some(block.as_str())
                            || instance.reference == *block
                    })
                    .cloned()
                    .collect(),
            },
            None => self.schematic.clone(),
        };
        self.sheet.camera = copperweft_render::schematic::fitting(
            &shown,
            |name| self.symbols.iter().find(|symbol| symbol.name == name),
            view,
        );
        self.sheet.fit_pending = false;
    }

    /// The size of the schematic page.
    fn sheet_viewport(&self) -> Viewport {
        Viewport::new(
            f64::from(self.canvas_rect.width()),
            f64::from(self.canvas_rect.height()),
        )
    }

    /// The centre of the schematic page (sheet coordinates). Added components are placed here.
    pub(crate) fn sheet_centre(&self) -> Point {
        let view = self.sheet_viewport();
        self.sheet
            .camera
            .to_world(Screen::new(view.width / 2.0, view.height / 2.0), view)
    }

    /// Zooms the schematic in or out about the centre of the screen.
    pub(crate) fn zoom_sheet(&mut self, steps: i32) {
        let view = self.sheet_viewport();
        let centre = Screen::new(view.width / 2.0, view.height / 2.0);
        self.sheet.camera = self.sheet.camera.zoomed(steps, centre, view);
    }

    /// The schematic page.
    pub(crate) fn schematic_canvas(&mut self, ui: &mut egui::Ui) {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        self.canvas_rect = rect;
        let view = Viewport::new(f64::from(rect.width()), f64::from(rect.height()));
        painter.rect_filled(rect, 0.0, theme::BASE);
        if self.schematic.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr!("There is no schematic yet. \
                     Give an instruction in \"AI\" below, or add parts from the \"Components\" tab"),
                egui::FontId::proportional(14.0),
                theme::TEXT_DIM,
            );
            return;
        }
        if self.sheet.fit_pending {
            self.fit_schematic(view);
        }
        let local = |at: egui::Pos2| {
            Screen::new(f64::from(at.x - rect.min.x), f64::from(at.y - rect.min.y))
        };
        let wiring = self.sheet.tool == crate::sheet_edit::SheetTool::Wire;
        self.sheet.cursor = response
            .hover_pos()
            .map(|at| self.sheet.camera.to_world(local(at), view));
        // Pins are thin, so they are picked a little generously. **With the select tool the margin is only to the sides of the pin's line**:
        // widened beyond the tip or the root, a small component's pin gets picked even when the body is pressed
        // (only the rounding from pressing exactly on the tip is allowed for)
        let pin_slop = self.sheet.camera.tolerance(8.0);
        let pin_along = if wiring {
            pin_slop
        } else {
            self.sheet.camera.tolerance(2.0)
        };
        self.sheet.hover_pin = self
            .sheet
            .cursor
            .and_then(|at| self.pin_at(at, pin_slop, pin_along));

        // Grab the screen and move it (middle button / right drag)
        if response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Secondary)
        {
            let delta = response.drag_delta();
            self.sheet.camera = self
                .sheet
                .camera
                .panned(f64::from(delta.x), f64::from(delta.y));
        }
        if let Some(cursor) = response.hover_pos() {
            self.sheet.wheel += ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                            egui::MouseWheelUnit::Point => delta.y,
                            egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                                delta.y * crate::WHEEL_NOTCH
                            }
                        }),
                        _ => None,
                    })
                    .sum::<f32>()
            });
            while self.sheet.wheel.abs() >= crate::WHEEL_NOTCH {
                let steps = if self.sheet.wheel > 0.0 { -1 } else { 1 };
                self.sheet.camera = self.sheet.camera.zoomed(steps, local(cursor), view);
                self.sheet.wheel -= crate::WHEEL_NOTCH.copysign(self.sheet.wheel);
            }
        }

        let slop = self.sheet.camera.tolerance(6.0);
        let pick = |app: &App, at: Point| {
            copperweft_render::schematic::pick(
                &app.schematic,
                |name| app.symbols.iter().find(|symbol| symbol.name == name),
                at,
                slop,
            )
        };

        // A left drag moves a symbol. The grab position is "where the button went down" (the same reason as on the board).
        // **It cannot be moved while the AI is working** (pressing to check still works)
        let locked = self.locked();
        if !locked
            && !wiring
            && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            let at = self.sheet.camera.to_world(local(origin), view);
            if let Some(reference) = pick(self, at)
                && let Some(instance) = self.schematic.get(&reference)
            {
                let offset = Point::new(instance.at.x - at.x, instance.at.y - at.y);
                self.sheet.drag_from = Some((instance.at, instance.rotation));
                self.sheet.selected = vec![reference.clone()];
                self.sheet.drag = Some((reference, offset));
            }
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(cursor) = response.interact_pointer_pos()
            && let Some((reference, offset)) = self.sheet.drag.clone()
        {
            let at = self.sheet.camera.to_world(local(cursor), view);
            self.move_symbol(
                &reference,
                Point::new(at.x + offset.x, at.y + offset.y),
                None,
            );
        }
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some((reference, _)) = self.sheet.drag.take()
        {
            // **From grab to release is 1 move.** Putting every frame in between into the history
            // would mean pressing undo dozens of times
            if let Some(from) = self.sheet.drag_from.take() {
                self.record_sheet_move(&reference, from);
            }
            self.status = tr!(
                "Moved {reference} (automatic rearrangement will not move it)",
                reference = reference
            );
        }
        // A right click cancels a wire in progress
        if response.secondary_clicked() && self.sheet.wire_from.take().is_some() {
            self.status = tr!("Cancelled").into();
        }
        if response.clicked()
            && let Some(cursor) = response.interact_pointer_pos()
        {
            let at = self.sheet.camera.to_world(local(cursor), view);
            let pin = self.pin_at(at, pin_slop, pin_along);
            if wiring {
                if locked {
                    self.status = tr!("Editing is locked while the AI is working").into();
                } else {
                    self.wire_click(pin);
                }
            } else if let Some(pin) = pin {
                // **Look at pins first.** A pin is inside the component's frame, so unless it is picked before the component it cannot be selected
                self.status = self.describe_pin(&pin);
                self.sheet.selected = vec![pin.reference.clone()];
                self.sheet.net = self.net_of_pin(&pin).map(|(_, net)| net);
                self.sheet.pin = Some(pin);
            } else if let Some(reference) = pick(self, at) {
                self.status = self.describe_part(&reference);
                self.sheet.selected = vec![reference];
                self.sheet.net = None;
                self.sheet.pin = None;
            } else if let Some(net) =
                copperweft_render::schematic::pick_net(self.drawing(), at, slop)
            {
                let pins = self
                    .board
                    .netlist
                    .find_by_name(&net)
                    .map_or(0, |(_, net)| net.pins.len());
                self.status = tr!("Net {net} ({pins} pins)", net = net, pins = pins);
                self.sheet.net = Some(net);
                self.sheet.selected.clear();
                self.sheet.pin = None;
            } else {
                self.sheet.selected.clear();
                self.sheet.net = None;
                self.sheet.pin = None;
            }
        }
        // R rotates, F fits the whole
        if response.hovered() {
            let (rotate, fit) = ui.input(|input| {
                (
                    input.key_pressed(egui::Key::R),
                    input.key_pressed(egui::Key::F),
                )
            });
            if rotate
                && !locked
                && !wiring
                && let Some(reference) = self.sheet.selected.first().cloned()
                && let Some(instance) = self.schematic.get(&reference)
            {
                let (at, before, turned) = (
                    instance.at,
                    instance.rotation,
                    Angle::from_mdeg(instance.rotation.as_mdeg() + 90_000).normalized(),
                );
                self.move_symbol(&reference, at, Some(turned));
                self.record_sheet_move(&reference, (at, before));
            }
            if fit {
                self.fit_schematic(view);
            }
        }

        self.drawing();
        let Some(drawing) = self.sheet.drawing.as_ref() else {
            return;
        };
        let style = copperweft_render::SchematicStyle {
            palette: copperweft_render::SchematicPalette::default(),
            selected: &self.sheet.selected,
            highlight_net: self.sheet.net.as_deref(),
        };
        let built = copperweft_render::schematic::build(
            &self.schematic,
            drawing,
            |name| self.symbols.iter().find(|symbol| symbol.name == name),
            |reference| {
                self.board
                    .components
                    .values()
                    .find(|component| component.reference == reference)
                    .map(|component| component.value.clone())
                    .filter(|value| !value.is_empty())
            },
            &self.sheet.camera,
            view,
            &style,
        );
        let painter = painter.with_clip_rect(rect);
        paint(&painter, rect.min, &built.scene);
        for label in &built.labels {
            let at = egui::pos2(
                rect.min.x + narrow(label.at.x),
                rect.min.y + narrow(label.at.y),
            );
            if !rect.expand(40.0).contains(at) || label.size_px < 4.0 {
                continue;
            }
            let anchor = match label.align {
                copperweft_render::LabelAlign::Left => egui::Align2::LEFT_CENTER,
                copperweft_render::LabelAlign::Right => egui::Align2::RIGHT_CENTER,
                copperweft_render::LabelAlign::Center => egui::Align2::CENTER_CENTER,
            };
            painter.text(
                at,
                anchor,
                &label.text,
                egui::FontId::proportional(narrow(label.size_px)),
                to_egui(label.color),
            );
        }

        // The tool's marks: the selected pin, the pin that can be pressed, the wire in progress
        let on_screen = |at: Point| {
            let screen = self.sheet.camera.to_screen(at, view);
            egui::pos2(rect.min.x + narrow(screen.x), rect.min.y + narrow(screen.y))
        };
        if let Some(tip) = self.sheet.pin.as_ref().and_then(|pin| self.pin_tip(pin)) {
            painter.circle_stroke(on_screen(tip), 5.0, egui::Stroke::new(1.5, theme::ACCENT));
        }
        if wiring {
            if let Some(tip) = self
                .sheet
                .hover_pin
                .as_ref()
                .and_then(|pin| self.pin_tip(pin))
            {
                painter.circle_filled(on_screen(tip), 4.0, theme::OK);
            }
            if let Some(from) = self
                .sheet
                .wire_from
                .as_ref()
                .and_then(|pin| self.pin_tip(pin))
            {
                painter.circle_filled(on_screen(from), 4.0, theme::ACCENT);
                if let Some(to) = self.sheet.cursor {
                    painter.line_segment(
                        [on_screen(from), on_screen(to)],
                        egui::Stroke::new(1.5, theme::ACCENT),
                    );
                }
            }
        }
        // The next move. It is only read, so it is only drawn
        let hint = match (self.sheet.tool, self.sheet.wire_from.is_some()) {
            (crate::sheet_edit::SheetTool::Wire, false) => {
                tr!("Wire: press the pin to connect · S returns to select")
            }
            (crate::sheet_edit::SheetTool::Wire, true) => {
                tr!("Press the pin to connect to · Esc / right click cancels")
            }
            (crate::sheet_edit::SheetTool::Select, _) => {
                tr!("Click to select · Drag to move a component · R rotates · \
                         Del removes · W wires · Right drag pans the view")
            }
        };
        let galley = painter.layout(
            hint.to_owned(),
            egui::FontId::proportional(12.0),
            theme::TEXT,
            (rect.width() - 60.0).max(120.0),
        );
        let size = galley.size() + egui::vec2(24.0, 14.0);
        let pill = egui::Rect::from_min_size(
            egui::pos2(rect.center().x - size.x / 2.0, rect.max.y - size.y - 12.0),
            size,
        );
        painter.rect_filled(pill, 8.0, theme::RAISED);
        painter.galley(pill.min + egui::vec2(12.0, 7.0), galley, theme::TEXT);
    }

    /// While the AI is working, shows "locked" over the screen.
    ///
    /// **The reason a press does nothing is shown where the press happens.** If it silently did nothing,
    /// the person would think the window had frozen.
    pub(crate) fn lock_banner(&self, ui: &egui::Ui) {
        if !self.locked() {
            return;
        }
        let text = tr!("AI is working — editing is locked (looking and zooming still work)");
        let font = egui::FontId::proportional(12.5);
        // The painter of a disabled surface dims its colours, so draw on another layer (a dimmed notice could not be read)
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("lock_banner"),
            ))
            .with_clip_rect(self.canvas_rect);
        let galley = painter.layout_no_wrap(text.to_owned(), font, theme::TEXT);
        let size = galley.size() + egui::vec2(24.0, 12.0);
        let at = egui::pos2(
            self.canvas_rect.center().x - size.x / 2.0,
            self.canvas_rect.max.y
                - size.y
                - if self.workflow.page.is_schematic() || self.view3d.on {
                    52.
                } else {
                    14.
                },
        );
        let face = egui::Rect::from_min_size(at, size);
        painter.rect_filled(face, 6.0, theme::RAISED);
        painter.rect_stroke(
            face,
            6.0,
            egui::Stroke::new(1.0, theme::WARN),
            egui::StrokeKind::Inside,
        );
        painter.galley(at + egui::vec2(12.0, 6.0), galley, theme::TEXT);
    }

    /// The description of one component (shown in the bottom bar when it is selected).
    fn describe_part(&self, reference: &str) -> String {
        let Some(component) = self
            .board
            .components
            .values()
            .find(|component| component.reference == reference)
        else {
            return reference.to_owned();
        };
        let mpn = component
            .sourcing
            .as_ref()
            .and_then(|sourcing| sourcing.mpn.clone())
            .unwrap_or_default();
        format!("{reference}  {}  {mpn}", component.value)
    }
}
