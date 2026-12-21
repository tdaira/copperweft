//! Around the canvas: the top bar, the tool rail, the bottom bar, and the bars floated over the board.
//!
//! # What goes where
//!
//! - **Top bar**: the operations needed at any time (undo, save, fabrication) and the design's health (DRC, unrouted).
//! - **Left rail**: the tools. The tool in hand is always visible.
//! - **Bar at the top of the board**: the settings of the tool in hand (width and layer for routing). It changes with the tool.
//! - **Bar at the bottom of the board**: what to press next.
//! - **Bottom bar**: the result of the last operation, the cursor coordinates, the grid and snapping.
//!
//! Spread around the canvas this way, nothing that has to be read (the status above all) can run off a small window.

use copperweft_i18n::{tr, tr_key};
use copperweft_units::{Nm, mm};
use copperweft_view::{Screen, Tool, ToolState};
use eframe::egui;

use crate::App;
use crate::icons::{self, Icon};
use crate::inspector::Tab;
use crate::paint::{SnapToggles, to_egui};
use crate::theme;

/// The tools in order (icon, name, key).
pub(crate) const TOOLS: [(Tool, Icon, &str, &str); 5] = [
    (Tool::Select, Icon::Select, tr_key!("Select"), "S"),
    (Tool::Route, Icon::Route, tr_key!("Route"), "W"),
    (Tool::Zone, Icon::Zone, tr_key!("Zone"), "Z"),
    (Tool::Outline, Icon::Outline, tr_key!("Board outline"), "O"),
    (Tool::Keepout, Icon::Keepout, tr_key!("Keepout"), "K"),
];

/// The list of key bindings. Shown under the "?" in the tool rail.
const SHORTCUTS: [(&str, &str); 19] = [
    (
        "S / W / Z / O / K",
        tr_key!("Select, route, zone, outline, keepout"),
    ),
    (
        tr_key!("1-9"),
        tr_key!("Change layer (drops a via while routing)"),
    ),
    (tr_key!("Click"), tr_key!("Select / place a corner")),
    (
        tr_key!("Click a pad or a track end"),
        tr_key!("Finish the track there"),
    ),
    (
        tr_key!("Click the start point again"),
        tr_key!("Close the zone, outline or keepout"),
    ),
    (
        tr_key!("Right-click, Enter"),
        tr_key!("Finish what is being drawn up to there"),
    ),
    ("Esc", tr_key!("Abandon what is being drawn")),
    ("Del", tr_key!("Delete the selected tracks, vias and zones")),
    ("R / B", tr_key!("Rotate / flip the component")),
    (tr_key!("Shift+click"), tr_key!("Add to the selection")),
    (
        tr_key!("Drag from an empty spot"),
        tr_key!("Select by enclosing"),
    ),
    (tr_key!("Wheel"), tr_key!("Zoom in and out")),
    (tr_key!("Right or middle drag"), tr_key!("Pan the view")),
    ("F", tr_key!("Fit everything in view")),
    ("X", tr_key!("Switch between the schematic and the layout")),
    (
        tr_key!("Schematic: W"),
        tr_key!("Wire. Press the two pins to connect, one after the other"),
    ),
    (
        tr_key!("Schematic: click"),
        tr_key!("Select components, pins and nets (drag to move a component)"),
    ),
    (
        tr_key!("Schematic: Del"),
        tr_key!(
            "Remove the selected component from the circuit / remove the selected pin from its net"
        ),
    ),
    (
        "Ctrl+Z / Ctrl+Shift+Z / Ctrl+S / Ctrl+N / Ctrl+O",
        tr_key!("Undo, redo, save, new, open"),
    ),
];

fn tool_name(tool: Tool) -> &'static str {
    TOOLS
        .iter()
        .find(|(candidate, ..)| *candidate == tool)
        .map_or("", |(_, _, name, _)| copperweft_i18n::lookup(name))
}

/// A button with an icon and text. "Save" and "Fabrication files" in the top bar.
fn action(ui: &mut egui::Ui, icon: Icon, text: &str, primary: bool) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, theme::TEXT);
    let size = egui::vec2(galley.size().x + 38.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = match (primary, response.hovered()) {
        (true, true) => theme::ACCENT.gamma_multiply(0.85),
        (true, false) => theme::ACCENT,
        (false, true) => theme::HOVER,
        (false, false) => theme::RAISED,
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(theme::RADIUS),
        fill,
        egui::Stroke::new(
            1.0,
            if primary {
                theme::ACCENT
            } else {
                theme::BORDER
            },
        ),
        egui::StrokeKind::Inside,
    );
    let color = if primary {
        egui::Color32::WHITE
    } else {
        theme::TEXT
    };
    icons::paint(
        ui.painter(),
        egui::Rect::from_center_size(
            egui::pos2(rect.min.x + 16.0, rect.center().y),
            egui::vec2(15.0, 15.0),
        ),
        icon,
        color,
    );
    ui.painter().galley(
        egui::pos2(rect.min.x + 29.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response
}

/// A vertical divider.
pub(crate) fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 20.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        egui::Stroke::new(1.0, theme::BORDER),
    );
}

impl App {
    /// The window title. The project's name, and whether there are unsaved changes.
    pub(crate) fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || tr!("Untitled board").to_string(),
                |name| name.to_string_lossy().into_owned(),
            )
    }

    /// Whether the board has changed since it was saved.
    pub(crate) fn is_modified(&self) -> bool {
        self.editor.edits() != self.saved_edits || self.extra_edits != self.saved_extra
    }

    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // The mark: copper lines woven together.
            let (mark, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
            let copper = egui::Color32::from_rgb(0xe0, 0x8a, 0x3c);
            ui.painter()
                .rect_filled(mark, egui::CornerRadius::same(6), theme::RAISED);
            for (offset, color) in [(-4.0, copper), (4.0, theme::ACCENT)] {
                ui.painter().line_segment(
                    [
                        egui::pos2(mark.center().x + offset, mark.min.y + 4.0),
                        egui::pos2(mark.center().x + offset, mark.max.y - 4.0),
                    ],
                    egui::Stroke::new(2.0, color),
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(mark.min.x + 4.0, mark.center().y + offset),
                        egui::pos2(mark.max.x - 4.0, mark.center().y + offset),
                    ],
                    egui::Stroke::new(2.0, color.gamma_multiply(0.75)),
                );
            }
            ui.label(egui::RichText::new("Copperweft").size(14.0).strong());
            divider(ui);
            // **A board can be started and opened from inside the window.** It used
            // to be possible only through the start-up arguments.
            if ui
                .button(tr!("New"))
                .on_hover_text(tr!("Start with an empty board (Ctrl+N)"))
                .clicked()
            {
                self.new_board();
            }
            if ui
                .button(tr!("Open"))
                .on_hover_text(tr!("Open a project (Ctrl+O)"))
                .clicked()
            {
                self.ask_open();
            }
            if self.native_dialogs && ui.add_enabled(!self.is_modified(), egui::Button::new("KiCad…"))
                .on_hover_text(tr!("Import a KiCad board into a new project. Save changes first."))
                .clicked() {
                self.ask_import_kicad();
            }
            divider(ui);
            ui.label(egui::RichText::new(self.title()).color(theme::TEXT));
            if self.is_modified() {
                ui.label(
                    egui::RichText::new(tr!("● Unsaved"))
                        .size(11.0)
                        .color(theme::WARN),
                )
                .on_hover_text(tr!("There are unsaved changes"));
            }
            divider(ui);

            ui.spacing_mut().item_spacing.x = 2.0;
            // **There is one undo, whichever page is shown.** What was undone is shown in the bar below
            let can_undo = self.editor.can_undo() || !self.sheet.moves.is_empty();
            let can_redo = self.editor.can_redo() || !self.sheet.unmoves.is_empty();
            if icons::button(ui, Icon::Undo, 30.0, false, can_undo)
                .on_hover_text(tr!("Undo (Ctrl+Z)"))
                .clicked()
            {
                self.undo_told();
            }
            if icons::button(ui, Icon::Redo, 30.0, false, can_redo)
                .on_hover_text(tr!("Redo (Ctrl+Shift+Z)"))
                .clicked()
            {
                self.redo_told();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // **If it cannot be output, it never becomes a board.** Design and output are completed in the same window.
                if action(ui, Icon::Export, tr!("Fabrication files"), true)
                    .on_hover_text(tr!(
                        "Write out Gerber, drill, PnP and BOM (DRC runs before they are written)"
                    ))
                    .clicked()
                {
                    self.export();
                }
                if action(ui, Icon::Save, tr!("Save"), false)
                    .on_hover_text(tr!("Save (Ctrl+S). Save somewhere else: Ctrl+Shift+S"))
                    .clicked()
                {
                    self.save();
                }
                divider(ui);
                // **The design's health is always somewhere visible.** Pressing it opens the checks tab.
                if self.workflow.page.is_schematic() {
                    // **The schematic page does not show the board's violation count.** It would look like a mistake in the circuit.
                    theme::chip(
                        ui,
                        &tr!("Components {count}", count = self.board.components.len()),
                        theme::TEXT_DIM,
                    )
                    .on_hover_text(tr!(
                        "This is the schematic page. The board checks (DRC, unrouted) appear on the layout page"
                    ));
                } else if self.drc.on && self.drc.failed.is_some() {
                    ui.colored_label(theme::DANGER,tr!("DRC could not run to the end"));
                } else if self.drc.on && self.drc.checked.is_none() && self.drc_running() {
                    // **No count is shown while there has not been a single result yet.** Showing 0
                    // would look like "no problems".
                    theme::chip(ui, tr!("DRC checking…"), theme::TEXT_DIM).on_hover_text(tr!(
                        "The opened board is being checked in the background. The counts appear when it finishes"
                    ));
                } else if self.drc.on {
                    let open = self.drc.rats.len();
                    let errors = self.drc.marks.len();
                    let unrouted = theme::chip(
                        ui,
                        &tr!("Unrouted {count}", count = open),
                        if open == 0 { theme::OK } else { theme::WARN },
                    )
                    .on_hover_text(tr!("The number of pairs not yet connected"));
                    let drc = theme::chip(
                        ui,
                        &format!("DRC {errors}"),
                        if errors == 0 {
                            theme::OK
                        } else {
                            theme::DANGER
                        },
                    )
                    .on_hover_text(tr!(
                        "The number of design rule violations. Press to open the list"
                    ));
                    if !self.drc.warnings.is_empty()
                        && theme::chip(ui, &tr!("Warnings {count}", count = self.drc.warnings.len()), theme::WARN).clicked()
                    {
                        self.show_warnings();
                    }
                    if unrouted.clicked() || drc.clicked() {
                        self.tab = Tab::Checks;
                    }
                } else if theme::chip(ui, tr!("DRC off"), theme::TEXT_DIM)
                    .on_hover_text(tr!("Live DRC is switched off. Press to switch it on"))
                    .clicked()
                {
                    self.drc.on = true;
                }
                // **What is left to place stands beside what is left to route**, whether or not
                // the checks are on: it is counted from the board, not by the DRC. Always there on
                // the layout page, at 0 too, so that nothing beside it moves when it changes.
                if !self.workflow.page.is_schematic() {
                    let unplaced = self.work_left().to_place;
                    theme::chip(
                        ui,
                        &tr!("Unplaced {count}", count = unplaced),
                        if unplaced == 0 { theme::OK } else { theme::WARN },
                    )
                    .on_hover_text(tr!(
                        "Components not placed yet: still piled at the origin, or outside the board outline"
                    ));
                }
                divider(ui);
                self.language_menu(ui);
            });
        });
    }

    /// The language of the window's text. It starts as the operating system's
    /// (`lang.rs`) and is not saved: the next start asks the system again.
    fn language_menu(&mut self, ui: &mut egui::Ui) {
        let current = copperweft_i18n::language();
        let mut chosen = current;
        ui.menu_button(current.code(), |ui| {
            for lang in copperweft_i18n::Lang::ALL {
                // Each language under its own name, so that it can be found
                // whatever the window is showing now.
                if ui
                    .selectable_label(lang == current, lang.native_name())
                    .clicked()
                {
                    chosen = lang;
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(tr!("Language"));
        if chosen != current {
            crate::lang::apply(ui.ctx(), chosen);
            self.status = tr!("Language: {name}", name = chosen.native_name());
        }
    }

    pub(crate) fn tool_rail(&mut self, ui: &mut egui::Ui) {
        // **The tools shown are those of the page being looked at.** If the board's tools (zone, outline, …)
        // were shown on the schematic, pressing them would do nothing. Fit-to-view and zooming also act on the page being looked at
        let sheet = self.workflow.page.is_schematic();
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(2.0);
            if sheet {
                use crate::sheet_edit::SheetTool;
                for (tool, icon, key, what) in [
                    (
                        SheetTool::Select,
                        Icon::Select,
                        "S",
                        tr!("Select components, pins and nets. Grab to move"),
                    ),
                    (
                        SheetTool::Wire,
                        Icon::Route,
                        "W",
                        tr!("Press the two pins to connect, one after the other"),
                    ),
                ] {
                    let selected = self.sheet.tool == tool;
                    if icons::button(ui, icon, 34.0, selected, true)
                        .on_hover_text(format!("{} ({key}) — {what}", tool.label()))
                        .clicked()
                    {
                        self.set_sheet_tool(tool);
                    }
                }
            } else {
                for (tool, icon, name, key) in TOOLS {
                    let selected = self.editor.tool() == tool;
                    if icons::button(ui, icon, 34.0, selected, true)
                        .on_hover_text(format!("{} ({key})", copperweft_i18n::lookup(name)))
                        .clicked()
                    {
                        self.editor.set_tool(tool);
                    }
                }
            }
            ui.add_space(6.0);
            let (line, _) = ui.allocate_exact_size(egui::vec2(24.0, 1.0), egui::Sense::hover());
            ui.painter().rect_filled(line, 0.0, theme::BORDER);
            ui.add_space(6.0);
            if icons::button(ui, Icon::Fit, 34.0, false, true)
                .on_hover_text(tr!("Fit everything in view (F)"))
                .clicked()
            {
                if sheet {
                    self.sheet.fit_pending = true;
                } else {
                    self.fit();
                }
            }
            if icons::button(ui, Icon::Plus, 34.0, false, true)
                .on_hover_text(tr!("Zoom in"))
                .clicked()
            {
                if sheet {
                    self.zoom_sheet(-1);
                } else {
                    self.zoom(-1);
                }
            }
            if icons::button(ui, Icon::Minus, 34.0, false, true)
                .on_hover_text(tr!("Zoom out"))
                .clicked()
            {
                if sheet {
                    self.zoom_sheet(1);
                } else {
                    self.zoom(1);
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                icons::button(ui, Icon::Help, 34.0, false, true).on_hover_ui(|ui| {
                    ui.label(egui::RichText::new(tr!("Keys and mouse")).strong());
                    egui::Grid::new("shortcuts")
                        .num_columns(2)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            for (keys, what) in SHORTCUTS {
                                ui.label(
                                    egui::RichText::new(copperweft_i18n::lookup(keys))
                                        .color(theme::ACCENT),
                                );
                                ui.label(copperweft_i18n::lookup(what));
                                ui.end_row();
                            }
                        });
                });
            });
        });
    }

    /// Zooms in or out about the centre of the view.
    pub(crate) fn zoom(&mut self, steps: i32) {
        let center = Screen::new(self.view.width / 2.0, self.view.height / 2.0);
        self.camera = self.camera.zoomed(steps, center, self.view);
    }

    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.spacing_mut().interact_size.y = 18.0;
            let small = |text: String| egui::RichText::new(text).size(11.5);
            // **While the schematic is shown, its zoom, position and selection are shown.** The board's grid and
            // snapping do not apply to the schematic, so they are not shown (the schematic's grid is fixed at 1.27mm)
            if self.workflow.page.is_schematic() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    #[allow(
                        clippy::cast_precision_loss,
                        reason = "display only; three digits are enough"
                    )]
                    let scale = 1_000_000.0 / self.sheet.camera.nm_per_px().max(1) as f64;
                    ui.label(small(format!("{scale:.1} px/mm")).color(theme::TEXT_DIM))
                        .on_hover_text(tr!("The current zoom (how many px one mm is)"));
                    divider(ui);
                    let cursor = match self.sheet.cursor {
                        Some(at) => format!(
                            "X {:.2}  Y {:.2} mm",
                            at.x.to_f64(copperweft_units::Unit::Mm),
                            at.y.to_f64(copperweft_units::Unit::Mm)
                        ),
                        None => "X —  Y — mm".to_string(),
                    };
                    ui.label(egui::RichText::new(cursor).monospace().size(11.5))
                        .on_hover_text(tr!("Cursor position (on the schematic)"));
                    divider(ui);
                    let chosen = if self.sheet.pin.is_some() {
                        tr!("1 pin").to_owned()
                    } else {
                        tr!("Selected {count}", count = self.sheet.selected.len())
                    };
                    ui.label(small(chosen).color(theme::TEXT_DIM));
                    divider(ui);
                    ui.label(
                        small(tr!("Tool: {tool}", tool = self.sheet.tool.label()))
                            .color(theme::TEXT_DIM),
                    );
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(small(self.status.clone())).truncate())
                            .on_hover_text(self.status.clone());
                    });
                });
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "display only; three digits are enough"
                )]
                let scale = 1_000_000.0 / self.camera.nm_per_px().max(1) as f64;
                ui.label(small(format!("{scale:.1} px/mm")).color(theme::TEXT_DIM))
                    .on_hover_text(tr!("The current zoom (how many px one mm is)"));
                divider(ui);

                // The snap switches. **What it snaps to decides the shape of the track being drawn**, so they are kept within easy reach.
                let mut toggles = SnapToggles::read(self.editor.snap_settings());
                ui.spacing_mut().item_spacing.x = 4.0;
                for (on, label, what) in [
                    (&mut toggles.grid, tr!("Grid"), tr!("Snap to the grid")),
                    (&mut toggles.vias, tr!("Vias"), tr!("Snap to vias")),
                    (
                        &mut toggles.tracks,
                        tr!("Track ends"),
                        tr!("Snap to track ends"),
                    ),
                    (&mut toggles.pads, tr!("Pads"), tr!("Snap to pads")),
                ] {
                    theme::switch(ui, on, label, 11.0).on_hover_text(what);
                }
                toggles.apply(self.editor.snap_settings());
                ui.label(small(tr!("Snap").into()).color(theme::TEXT_DIM));
                ui.spacing_mut().item_spacing.x = 8.0;
                divider(ui);

                ui.label(small("mm".into()).color(theme::TEXT_DIM));
                let grid = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.grid_mm)
                            .desired_width(40.0)
                            .font(egui::FontId::proportional(11.5))
                            .margin(egui::Margin::symmetric(4, 1)),
                    )
                    .on_hover_text(tr!("Grid pitch (mm)"));
                if grid.changed()
                    && let Ok(grid) = mm(&self.grid_mm)
                    && grid > Nm::ZERO
                {
                    self.editor.snap_settings().grid = grid;
                }
                ui.label(small(tr!("Grid").into()).color(theme::TEXT_DIM));
                divider(ui);

                ui.label(
                    egui::RichText::new(self.cursor_text())
                        .monospace()
                        .size(11.5),
                )
                .on_hover_text(tr!(
                    "Cursor position (after snapping; where a press would place something)"
                ));
                divider(ui);
                ui.label(
                    small(tr!(
                        "Selected {count}",
                        count = self.editor.selection().len()
                    ))
                    .color(theme::TEXT_DIM),
                );

                // The remaining width goes to the status text. It is cut if long (the full text appears on hover).
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(small(self.status.clone())).truncate())
                        .on_hover_text(self.status.clone());
                });
            });
        });
    }

    fn show_start(&self) -> bool {
        !(self.locked()
            || self.editor.tool() != Tool::Select
            || !self.board.outline.is_empty()
            || !self.board.components.is_empty()
            || !self.board.tracks.is_empty()
            || !self.board.vias.is_empty()
            || !self.board.zones.is_empty()
            || !self.board.keepouts.is_empty())
    }
    fn layout_start(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::primary(tr!("Start a schematic"))).clicked() {
                self.go_to_page(crate::design::Page::Schematic);
            }
            if ui.button(tr!("Add a component")).clicked() {
                self.tab = Tab::Parts;
            }
            if ui.button(tr!("Draw board outline")).clicked() {
                self.editor.set_tool(Tool::Outline);
            }
        });
    }
    pub(crate) fn layout_canvas(&mut self, ui: &mut egui::Ui) {
        // Reserve two lines independently of the tool and live route length.
        // Fit, picking and drawing all use the same reduced viewport.
        let mut board = ui.available_rect_before_wrap();
        let hints = self.layout_hints && board.width() >= 200. && board.height() >= 160.;
        if hints {
            board.max.y -= 40.;
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(board), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(board));
            self.canvas(ui);
            if self.locked() {
                ui.disable();
            }
            self.overlays(ui);
        });
        if hints {
            // Read the current tool state after processing this frame's input.
            let strip =
                egui::Rect::from_min_size(board.left_bottom(), egui::vec2(board.width(), 40.));
            ui.painter().rect_filled(strip, 0., theme::RAISED);
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(strip.shrink2(egui::vec2(8., 4.))),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("layout-hints")
                        .min_scrolled_height(0.)
                        .max_height(32.)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(self.next_step())
                                        .size(12.)
                                        .color(theme::TEXT),
                                )
                                .wrap(),
                            );
                        });
                },
            );
        }
    }

    /// Tool settings floated over the board. **Placed on the same surface, right after the canvas is drawn.**
    ///
    /// Floating the controls on a separate layer (`egui::Area`) blocks input to the board
    /// while their size is measured on the first frame (a right-drag then does not
    /// pan the view). Placed afterwards on the same surface as
    /// the canvas, only the widgets on the bar take input.
    pub(crate) fn overlays(&mut self, ui: &mut egui::Ui) {
        let canvas = self.canvas_rect;
        if canvas.width() < 200.0 || canvas.height() < 120.0 {
            return;
        }
        // Do not let presses on the bar's surface through to the board (so that pressing a gap in the bar does not start a track).
        if let Some(face) = self.options_rect {
            ui.interact(
                face,
                egui::Id::new("tool_options_face"),
                egui::Sense::click_and_drag(),
            );
        }
        let room = egui::Rect::from_min_max(
            canvas.min + egui::vec2(12.0, 12.0),
            canvas.max - egui::vec2(12.0, 12.0),
        );
        let bar = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(room)
                    .layout(egui::Layout::left_to_right(egui::Align::Min)),
                |ui| {
                    theme::floating()
                        .show(ui, |ui| {
                            if self.show_start() {
                                self.layout_start(ui)
                            } else {
                                ui.horizontal(|ui| self.tool_options(ui));
                            }
                        })
                        .response
                        .rect
                },
            )
            .inner;
        self.options_rect = Some(bar);
    }

    /// The settings of the tool in hand.
    fn tool_options(&mut self, ui: &mut egui::Ui) {
        let tool = self.editor.tool();
        ui.label(egui::RichText::new(tool_name(tool)).strong());
        divider(ui);
        match tool {
            Tool::Select => {
                let count = self.editor.selection().len();
                if count == 0 {
                    theme::hint(ui, tr!("Nothing selected"));
                    return;
                }
                ui.label(tr!("{count} selected", count = count));
                ui.spacing_mut().item_spacing.x = 2.0;
                if self.selected_part().is_some() {
                    if icons::button(ui, Icon::Rotate, 26.0, false, true)
                        .on_hover_text(tr!("Rotate 90° (R)"))
                        .clicked()
                    {
                        self.editor.rotate_components(&mut self.board);
                    }
                    if icons::button(ui, Icon::Flip, 26.0, false, true)
                        .on_hover_text(tr!("Flip (B)"))
                        .clicked()
                    {
                        self.editor.flip_components(&mut self.board);
                    }
                }
                if icons::button(ui, Icon::Trash, 26.0, false, true)
                    .on_hover_text(tr!("Delete"))
                    .clicked()
                {
                    self.delete_selected();
                }
            }
            Tool::Route => {
                ui.label(egui::RichText::new(tr!("Width")).color(theme::TEXT_DIM));
                if ui
                    .add(egui::TextEdit::singleline(&mut self.width_mm).desired_width(40.0))
                    .on_hover_text(tr!(
                        "Width of the tracks drawn from now on (mm). Copper already drawn is not changed"
                    ))
                    .changed()
                {
                    self.width_typed();
                }
                ui.label(egui::RichText::new("mm").color(theme::TEXT_DIM));
                divider(ui);
                self.layer_chips(ui);
                divider(ui);
                let net = self
                    .editor
                    .active_net()
                    .and_then(|id| self.board.netlist.get(id))
                    .map(|net| net.name.clone());
                match net {
                    Some(name) => {
                        ui.label(egui::RichText::new(tr!("Net")).color(theme::TEXT_DIM));
                        ui.label(name);
                    }
                    None => theme::hint(ui, tr!("No net")),
                }
            }
            Tool::Zone => {
                self.layer_chips(ui);
                divider(ui);
                // **The net is chosen before the zone is drawn**: any net, not
                // only ground. What is drawn over a zone of another net is filled
                // in preference to it (an island in a plane)
                ui.label(tr!("Zone's net"));
                self.net_combo(ui, "zone_net_tool");
                self.editor.set_new_zone_net(self.zone_net);
                divider(ui);
                theme::hint(
                    ui,
                    tr!("The machine fills the inside of the enclosed shape"),
                );
            }
            Tool::Outline => {
                ui.add(egui::TextEdit::singleline(&mut self.outline_mm[0]).desired_width(40.0));
                ui.label("×");
                ui.add(egui::TextEdit::singleline(&mut self.outline_mm[1]).desired_width(40.0));
                ui.label(egui::RichText::new("mm").color(theme::TEXT_DIM));
                if ui.button(tr!("Make it this rectangle")).clicked() {
                    self.rect_outline_typed();
                }
            }
            Tool::Keepout => {
                // **What is forbidden, and on which layers, is chosen before drawing.** The default is
                // "all layers, all copper" (under an antenna).
                let active = self.editor.active_layer();
                let options = self.editor.keepout_options();
                ui.label(egui::RichText::new(tr!("Name")).color(theme::TEXT_DIM));
                ui.add(
                    egui::TextEdit::singleline(&mut options.name)
                        .desired_width(90.0)
                        .hint_text("ANTENNA"),
                )
                .on_hover_text(tr!("The area's name. May be empty"));
                divider(ui);
                let here = tr!("L{layer} only", layer = active.0 + 1);
                if let Some(picked) = theme::segments(
                    ui,
                    &[
                        (tr!("All layers"), tr!("Apply to every copper layer")),
                        (here.as_str(), tr!("Apply only to the layer selected now")),
                    ],
                    usize::from(options.active_layer_only),
                    12.0,
                ) {
                    options.active_layer_only = picked == 1;
                }
                if let Some(picked) = theme::segments(
                    ui,
                    &[
                        (
                            tr!("All copper"),
                            tr!("Tracks, vias, zones and components may not be placed"),
                        ),
                        (
                            tr!("Tracks and vias"),
                            tr!("Forbid only tracks and vias. Zones can still be filled"),
                        ),
                    ],
                    usize::from(options.routing_only),
                    12.0,
                ) {
                    options.routing_only = picked == 1;
                }
            }
        }
    }

    /// The row of small chips for choosing a layer.
    fn layer_chips(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let bottom = self.board.stackup.bottom();
            for layer in self.board.stackup.copper_layers() {
                let active = self.editor.active_layer() == layer;
                let color = to_egui(self.render.palette.layer(layer, bottom));
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(40.0, 24.0), egui::Sense::click());
                let fill = if active {
                    theme::ACCENT_SOFT
                } else if response.hovered() {
                    theme::HOVER
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter().rect(
                    rect,
                    egui::CornerRadius::same(5),
                    fill,
                    egui::Stroke::new(
                        1.0,
                        if active {
                            theme::ACCENT
                        } else {
                            egui::Color32::TRANSPARENT
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                ui.painter().circle_filled(
                    egui::pos2(rect.min.x + 10.0, rect.center().y),
                    4.0,
                    color,
                );
                ui.painter().text(
                    egui::pos2(rect.min.x + 18.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("L{}", layer.0 + 1),
                    egui::FontId::proportional(12.0),
                    if active {
                        egui::Color32::WHITE
                    } else {
                        theme::TEXT
                    },
                );
                if response.on_hover_text(self.layer_summary(layer)).clicked() {
                    self.set_layer(layer);
                }
            }
        });
    }

    /// What to press next. **It changes with the tool and with how far along the work is.**
    ///
    /// Operations such as "pressing a digit while routing drops a via" or "Enter
    /// finishes" cannot be found by someone who does not know them. Show only
    /// what is needed, when it is needed.
    pub(crate) fn next_step(&self) -> String {
        match (self.editor.tool(), self.editor.state()) {
            (
                _,
                ToolState::Routing {
                    points,
                    preview,
                    bend,
                    ..
                },
            ) => {
                // The length of the corners placed so far plus the one segment to the cursor.
                #[allow(clippy::cast_precision_loss, reason = "display only")]
                let length: f64 = points
                    .iter()
                    .chain(bend.iter())
                    .chain(std::iter::once(preview))
                    .collect::<Vec<_>>()
                    .windows(2)
                    .map(|pair| pair[0].distance(*pair[1]).as_nm() as f64 / 1e6)
                    .sum::<f64>()
                    .max(0.0);
                tr!(
                    "Click for a corner · press a pad or a track end to finish · right-click / Enter to finish up to here · 1-9 to change layer (via) · Esc to abandon    {length} mm",
                    length = format!("{length:.2}")
                )
            }
            (_, ToolState::Outlining { points, .. }) => tr!(
                "Click for a vertex ({count} points) · press the start point again to close (right-click / Enter also works) · Esc to abandon",
                count = points.len()
            ),
            (Tool::Select, _) if self.editor.selection().is_empty() => {
                tr!("Click to select · drag to move a component or a track segment (connected tracks follow) · drag from an empty spot to select by enclosing · right-drag to pan the view").into()
            }
            (Tool::Select, _) => {
                tr!("Drag to move · R to rotate · B to flip · Del to delete tracks · Shift+click to add")
                    .into()
            }
            (Tool::Route, _) => tr!("Click a pad or a start point to begin routing").into(),
            (Tool::Zone, _) => {
                tr!("Click the corners of the area to make a zone, in order, to enclose it").into()
            }
            (Tool::Outline, _) => {
                tr!("Click the board's corners in order to enclose it (typing numbers in the fields above makes a rectangle)").into()
            }
            (Tool::Keepout, _) => {
                tr!("Click the corners of the area where copper is not allowed, in order, to enclose it").into()
            }
        }
    }
}
