//! The right panel. **Layers are always shown; the rest is switched by tabs.**
//!
//! # Why tabs
//!
//! Layers, grid, ERC, components, design rules, nets and autorouting stacked in
//! one tall panel do not fit an 800px window: the bottom half falls outside it
//! and can be neither touched nor read.
//!
//! So the panel is split by kind of work, and only the contents of the open tab go
//! into the vertical scroll area. What is needed at any time (save, undo, status)
//! is not in the panel at all: it is in the top and bottom bars.

use copperweft_edit::{Change, ObjectRef};
use copperweft_i18n::tr;
use copperweft_model::CopperLayer;
use copperweft_units::{Nm, Unit};
use eframe::egui;

use crate::icons::{self, Icon};
use crate::library::catalogue;
use crate::paint::to_egui;
use crate::theme;
use crate::{App, length_field, length_field_named};

/// The tabs of the right panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    /// The selected objects. Shows **only what concerns the selection**.
    #[default]
    Design,
    /// The board (schematic) as a whole. Always shows the same thing, whatever is selected.
    Overview,
    Parts,
    Nets,
    Rules,
    Checks,
    Auto,
}

impl Tab {
    pub(crate) const ALL: [Self; 7] = [
        Self::Design,
        Self::Overview,
        Self::Parts,
        Self::Nets,
        Self::Rules,
        Self::Checks,
        Self::Auto,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Design => tr!("Selection"),
            Self::Overview => tr!("Overview"),
            Self::Parts => tr!("Components"),
            Self::Nets => tr!("Nets"),
            Self::Rules => tr!("Rules"),
            Self::Checks => tr!("Checks"),
            Self::Auto => tr!("Auto"),
        }
    }
}

/// What a layer is called. With only a number, you would have to count every time which is the front and which the back.
fn layer_role(layer: CopperLayer, stackup: &copperweft_model::Stackup) -> &'static str {
    match stackup.side_of(layer) {
        Some(copperweft_model::Side::Top) => tr!("front"),
        Some(copperweft_model::Side::Bottom) => tr!("back"),
        None => tr!("inner"),
    }
}

/// One row of a list. Highlighted when selected.
/// Puts a text field and the button to its right on one row. Returns (field, button).
///
/// **The button is placed at the right end first, and the rest becomes the field.**
/// Fixing the field's width as "the rest − the button's expected width" makes the
/// row stick out of the panel when the estimate is short by even 1px, and the
/// panel then grows a little every frame until it reaches its maximum width
/// (found by using the real thing).
pub(crate) fn field_and_button(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    button: &str,
) -> (egui::Response, egui::Response) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pressed = ui.button(button);
            let typed = ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(hint)
                    .desired_width(ui.available_width()),
            );
            (typed, pressed)
        })
        .inner
    })
    .inner
}

pub(crate) fn row(ui: &mut egui::Ui, selected: bool, main: &str, sub: &str) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let fill = if selected {
        theme::ACCENT_SOFT
    } else if response.hovered() {
        theme::HOVER
    } else {
        egui::Color32::TRANSPARENT
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, egui::CornerRadius::same(4), fill);
    // **The name comes first; the description gets only the width that is left.** Drawn
    // the other way round, a long description cuts the name off and the row is unreadable
    // (part numbers vanish from the component list).
    let inner = rect.shrink2(egui::vec2(8.0, 0.0));
    let color = if selected {
        egui::Color32::WHITE
    } else {
        theme::TEXT
    };
    let name = painter.layout_no_wrap(main.to_owned(), egui::FontId::proportional(13.0), color);
    let name_width = name.size().x.min(inner.width());
    let name_height = name.size().y;
    painter.with_clip_rect(inner).galley(
        egui::pos2(inner.min.x, inner.center().y - name_height / 2.0),
        name,
        color,
    );
    let room = inner.width() - name_width - 10.0;
    if !sub.is_empty() && room > 24.0 {
        let detail = painter.layout_no_wrap(
            sub.to_owned(),
            egui::FontId::proportional(11.0),
            theme::TEXT_DIM,
        );
        let size = detail.size();
        // Right-align it if it fits. If not, draw it right after the name and cut it at the right end
        let left = if size.x <= room {
            inner.max.x - size.x
        } else {
            inner.max.x - room
        };
        painter
            .with_clip_rect(egui::Rect::from_min_max(
                egui::pos2(inner.max.x - room, rect.min.y),
                egui::pos2(inner.max.x, rect.max.y),
            ))
            .galley(
                egui::pos2(left, inner.center().y - size.y / 2.0),
                detail,
                theme::TEXT_DIM,
            );
    }
    response
}

/// The search field.
fn search(ui: &mut egui::Ui, text: &mut String, hint: &'static str) {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
}

fn matches(name: &str, filter: &str) -> bool {
    let filter = filter.trim();
    filter.is_empty() || name.to_lowercase().contains(&filter.to_lowercase())
}

/// A labelled single-line input (the label widths are aligned).
fn labelled(ui: &mut egui::Ui, label: &str, text: &mut String) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_sized(
            [44.0, 20.0],
            egui::Label::new(egui::RichText::new(label).color(theme::TEXT_DIM)),
        );
        ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY))
    })
    .inner
}

/// A list to choose a net from. Returns whether one was pressed.
///
/// `mixed`: what it is for has several nets, so none is shown as the current one.
fn net_picker(
    ui: &mut egui::Ui,
    board: &copperweft_model::Board,
    chosen: &mut Option<copperweft_model::NetId>,
    salt: &str,
    mixed: bool,
) -> bool {
    let shown = if mixed {
        "—".to_owned()
    } else {
        chosen
            .and_then(|id| board.netlist.get(id))
            .map_or_else(|| tr!("None").to_string(), |net| net.name.clone())
    };
    let mut pressed = false;
    egui::ComboBox::from_id_salt(salt)
        .width(ui.available_width().min(220.0))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            pressed |= ui.selectable_value(chosen, None, tr!("None")).clicked();
            for (id, net) in board.netlist.iter() {
                pressed |= ui
                    .selectable_value(chosen, Some(id), net.name.as_str())
                    .clicked();
            }
        });
    pressed
}

impl App {
    fn silk_position(&mut self, ui: &mut egui::Ui) {
        use copperweft_edit::{Author, ChangeSet};
        use copperweft_geom::{Aabb, Vec2};
        let Some(ObjectRef::Component(id)) = self.editor.selection().iter().next() else {
            return;
        };
        let Some(part) = self.board.components.get(id) else {
            return;
        };
        let Some(fp) = self.board.footprints.get(part.footprint) else {
            return;
        };
        let before = part.silk_offset;
        let mut manual = before.is_some();
        ui.checkbox(&mut manual, tr!("Silkscreen offset (mm)"));
        let offset = manual.then(|| {
            ui.push_id(id, |ui| {
                let mut value = before.unwrap_or_else(|| {
                    let bounds = fp.pads.iter().fold(Aabb::EMPTY, |b, p| {
                        b.union(p.bounds_in_board(part.transform()))
                    });
                    if bounds == Aabb::EMPTY {
                        return Vec2::default().into();
                    }
                    Vec2::new(
                        (bounds.min().x + bounds.max().x) / 2 - part.at.x,
                        bounds.max().y - part.at.y + Nm::new(800_000),
                    )
                    .into()
                });
                ui.horizontal_wrapped(|ui| {
                    for (axis, v) in [("X ", &mut value.delta.x), ("Y ", &mut value.delta.y)] {
                        // Keep the in-progress drag out of the undo stack.
                        let key = ui.id().with(("silk", id, axis));
                        let mut mm = ui
                            .data(|d| d.get_temp::<f64>(key))
                            .unwrap_or_else(|| v.to_f64(Unit::Mm));
                        let response = ui.add(
                            egui::DragValue::new(&mut mm)
                                .prefix(axis)
                                .speed(0.01)
                                .fixed_decimals(3)
                                .update_while_editing(false)
                                .range(-1000.0..=1000.0),
                        );
                        if response.dragged() {
                            ui.data_mut(|d| d.insert_temp(key, mm));
                        } else {
                            ui.data_mut(|d| d.remove::<f64>(key));
                            if (response.changed() || response.drag_stopped())
                                && let Ok(length) = copperweft_units::mm(&format!("{mm:.3}"))
                            {
                                *v = length;
                            }
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut value.compact, tr!("Compact (0.5 mm)"));
                    ui.checkbox(&mut value.vertical, tr!("Rotate 90°"));
                });
                value
            })
            .inner
        });
        if before != offset {
            let set = ChangeSet::new(tr!("Silkscreen offset (mm)"), Author::Human)
                .with(Change::SetSilkOffset { id, offset });
            if let Err(err) = self.editor.apply_changes(&mut self.board, &set) {
                self.status = err.to_string();
            }
        }
    }

    /// The whole right panel.
    pub(crate) fn side_panel(&mut self, ui: &mut egui::Ui) {
        if self.view3d.on && self.antenna_panel(ui) {
            return;
        }
        // **The schematic page shows neither layers nor the board checks.** A list of things
        // the schematic does not have only makes the viewer think "something is missing".
        let sheet = self.workflow.page.is_schematic();
        if !sheet {
            self.layers_section(ui);
        }
        // **Tabs that do not apply to the schematic are not shown** (design rules and autorouting belong to the board)
        let hidden = |tab: Tab| sheet && matches!(tab, Tab::Rules | Tab::Auto);
        if hidden(self.tab) {
            self.tab = Tab::Design;
        }
        let size = 12.5;
        // Keep Nets and Checks together on both pages. Filled selections
        // remain clear on either row, even when long translations wrap.
        for group in [
            &[Tab::Design, Tab::Overview, Tab::Parts][..],
            &[Tab::Nets, Tab::Checks, Tab::Rules, Tab::Auto][..],
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2., 2.);
                for &tab in group {
                    if hidden(tab) {
                        continue;
                    }
                    let mut label = tab.label().to_string();
                    // **If the checks have something worth looking at, it shows without opening the tab.**
                    if tab == Tab::Checks && !sheet && self.drc.on && !self.drc.marks.is_empty() {
                        label = format!("{label} {}", self.drc.marks.len());
                    }
                    if tab == Tab::Auto && self.proposal.is_some() {
                        label.push_str(" •");
                    }

                    if ui
                        .selectable_label(self.tab == tab, egui::RichText::new(label).size(size))
                        .clicked()
                    {
                        self.tab = tab;
                    }
                }
            });
        }
        theme::divider(ui);
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("inspector")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // **While the AI is working, things can be looked at but not changed.**
                // Writing instructions and stopping happen in the bar below the canvas ([`App::ai_dock`])
                if self.locked() {
                    ui.disable();
                }
                match self.tab {
                    // "Selection" and "Components" show what belongs to the page being looked at
                    Tab::Design if sheet => self.sheet_design_tab(ui),
                    Tab::Overview if sheet => self.sheet_overview_tab(ui),
                    Tab::Parts if sheet => {
                        let centre = self.sheet_centre();
                        self.sheet_parts_tab(ui, centre);
                    }
                    Tab::Design => self.design_tab(ui),
                    Tab::Overview => self.overview_tab(ui),
                    Tab::Parts => self.parts_tab(ui),
                    Tab::Nets => self.nets_tab(ui),
                    Tab::Rules => self.rules_tab(ui),
                    Tab::Checks => self.checks_tab(ui),
                    Tab::Auto => self.auto_tab(ui),
                }
                ui.add_space(4.0);
            });
    }

    /// The list of layers. **Colour, name, contents and the visibility switch** on one row.
    fn layers_section(&mut self, ui: &mut egui::Ui) {
        theme::card_noted(
            ui,
            tr!("Layers"),
            &tr!(
                "{count} copper layers, {thickness}",
                count = self.board.stackup.copper_count(),
                thickness = self.board.stackup.total_thickness()
            ),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("layer-rows")
                    .min_scrolled_height(48.)
                    .max_height((ui.ctx().content_rect().height() * 0.34 - 145.).max(54.))
                    .show(ui, |ui| self.layer_rows(ui));
            },
        );
    }

    fn layer_rows(&mut self, ui: &mut egui::Ui) {
        let bottom = self.board.stackup.bottom();
        for layer in self.board.stackup.copper_layers() {
            let active = self.editor.active_layer() == layer;
            let hidden = self.hidden_layers.contains(&layer);
            let width = ui.available_width();
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::click());
            // Reveal a newly selected layer without fighting manual scrolling.
            if active {
                let id = ui.id().with("last-active");
                let changed = ui.data_mut(|data| {
                    let previous = data.get_temp::<u8>(id);
                    data.insert_temp(id, layer.0);
                    previous != Some(layer.0)
                });
                if changed {
                    ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
                }
            }
            // The digit keys reach the first nine layers
            let response = response.on_hover_text(if layer.0 < 9 {
                tr!(
                    "{summary} (switch with the {key} key)",
                    summary = self.layer_summary(layer),
                    key = layer.0 + 1
                )
            } else {
                self.layer_summary(layer)
            });
            let painter = ui.painter().with_clip_rect(rect);
            let fill = if active {
                theme::ACCENT_SOFT
            } else if response.hovered() {
                theme::HOVER
            } else {
                egui::Color32::TRANSPARENT
            };
            painter.rect_filled(rect, egui::CornerRadius::same(4), fill);
            let color = to_egui(self.render.palette.layer(layer, bottom));
            let swatch = egui::Rect::from_center_size(
                egui::pos2(rect.min.x + 14.0, rect.center().y),
                egui::vec2(12.0, 12.0),
            );
            painter.rect_filled(
                swatch,
                egui::CornerRadius::same(3),
                if hidden {
                    color.gamma_multiply(0.3)
                } else {
                    color
                },
            );
            let name = painter.text(
                egui::pos2(rect.min.x + 28.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                format!("L{}", layer.0 + 1),
                egui::FontId::proportional(13.0),
                if active {
                    egui::Color32::WHITE
                } else {
                    theme::TEXT
                },
            );
            painter.text(
                egui::pos2(name.max.x + 6.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                layer_role(layer, &self.board.stackup),
                egui::FontId::proportional(11.0),
                theme::TEXT_DIM,
            );
            let eye = egui::Rect::from_center_size(
                egui::pos2(rect.max.x - 15.0, rect.center().y),
                egui::vec2(24.0, 24.0),
            );
            painter
                .with_clip_rect(egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(eye.min.x - 4.0, rect.max.y),
                ))
                .text(
                    egui::pos2(eye.min.x - 6.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    self.layer_contents(layer),
                    egui::FontId::proportional(11.0),
                    theme::TEXT_DIM,
                );
            if response.clicked() {
                self.set_layer(layer);
            }
            // The eye button is laid over the row (whatever is placed later gets the press).
            let toggled = ui
                .scope_builder(egui::UiBuilder::new().max_rect(eye), |ui| {
                    icons::button(
                        ui,
                        if hidden { Icon::EyeOff } else { Icon::Eye },
                        24.0,
                        false,
                        true,
                    )
                    .on_hover_text(if hidden {
                        tr!("Show this layer")
                    } else {
                        tr!("Hide this layer")
                    })
                    .clicked()
                })
                .inner;
            if toggled {
                if hidden {
                    self.hidden_layers.retain(|other| *other != layer);
                } else {
                    self.hidden_layers.push(layer);
                }
            }
        }
    }

    /// The short contents shown at the right of a layer row (the number of tracks and of zones).
    ///
    /// The row shows only counts: the zones' net names would overflow it and overlap the layer name.
    /// The names appear on hover (`layer_summary`).
    fn layer_contents(&self, layer: CopperLayer) -> String {
        let tracks = self
            .board
            .tracks
            .values()
            .filter(|track| track.layer == layer)
            .count();
        let zones = self
            .board
            .zones
            .values()
            .filter(|zone| zone.layers.contains(&layer))
            .count();
        if zones == 0 {
            tr!("Tracks {tracks}", tracks = tracks)
        } else {
            tr!(
                "Tracks {tracks} · Zones {zones}",
                tracks = tracks,
                zones = zones
            )
        }
    }

    /// The selected objects. If nothing is selected, it only says so (things about the whole board are in the "Overview" tab).
    fn design_tab(&mut self, ui: &mut egui::Ui) {
        let (mut parts, mut tracks, mut vias, mut zones) = (0usize, 0usize, 0usize, 0usize);
        for object in self.editor.selection().iter() {
            match object {
                ObjectRef::Component(_) => parts += 1,
                ObjectRef::Track(_) => tracks += 1,
                ObjectRef::Via(_) => vias += 1,
                ObjectRef::Zone(_) => zones += 1,
            }
        }
        if parts + tracks + vias + zones == 0 {
            theme::empty(
                ui,
                tr!("Nothing selected"),
                tr!(
                    "Press something on the board to edit it here. Hold Shift to add more. \
                     Things about the whole board, such as the outline and zones, are in the \"Overview\" tab."
                ),
            );
            return;
        }
        let mut kinds = Vec::new();
        for (count, name) in [
            (parts, tr!("Components")),
            (tracks, tr!("Tracks")),
            (vias, tr!("Vias")),
            (zones, tr!("Zones")),
        ] {
            if count > 0 {
                kinds.push(format!("{name} {count}"));
            }
        }
        theme::card_noted(ui, tr!("Selection"), &kinds.join(" · "), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if parts > 0 {
                    if icons::button(ui, Icon::Rotate, 28.0, false, true)
                        .on_hover_text(tr!("Rotate 90° (R)"))
                        .clicked()
                    {
                        self.editor.rotate_components(&mut self.board);
                    }
                    if icons::button(ui, Icon::Flip, 28.0, false, true)
                        .on_hover_text(tr!("Flip (B)"))
                        .clicked()
                    {
                        self.editor.flip_components(&mut self.board);
                    }
                }
                if icons::button(ui, Icon::Lock, 28.0, false, true)
                    .on_hover_text(tr!("Lock (neither the machine nor a person may move it)"))
                    .clicked()
                {
                    self.editor.set_locked(&mut self.board, true);
                    self.status = tr!("Locked").into();
                }
                if icons::button(ui, Icon::Unlock, 28.0, false, true)
                    .on_hover_text(tr!("Unlock"))
                    .clicked()
                {
                    self.editor.set_locked(&mut self.board, false);
                    self.status = tr!("Unlocked").into();
                }
                let can_delete = self.can_delete_selected();
                if icons::button(ui, Icon::Trash, 28.0, false, can_delete)
                    .on_hover_text(tr!(
                        "Delete. Components on the schematic are removed on the schematic page"
                    ))
                    .clicked()
                {
                    self.delete_selected();
                }
            });
        });

        // **Without a part number a component is nothing in particular.** Symbols, ERC and the BOM are all looked up by part number.
        let part = self.selected_part().map(|part| {
            let footprint = self
                .board
                .footprints
                .get(part.footprint)
                .map_or_else(String::new, |footprint| footprint.name.clone());
            let place = tr!(
                "X {x}  Y {y} mm · {rotation}° · {side}",
                x = format!("{:.3}", part.at.x.to_f64(Unit::Mm)),
                y = format!("{:.3}", part.at.y.to_f64(Unit::Mm)),
                rotation = part.rotation.to_deg_f64(),
                side = match part.side {
                    copperweft_model::Side::Top => tr!("front"),
                    copperweft_model::Side::Bottom => tr!("back"),
                }
            );
            (part.reference.clone(), footprint, place)
        });
        if let Some((reference, footprint, place)) = part {
            theme::card_noted(
                ui,
                &tr!("Component {reference}", reference = reference),
                &footprint,
                |ui| {
                    theme::hint(ui, place);
                    let mut enter = false;
                    enter |= labelled(ui, tr!("Value"), &mut self.part_value).lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if self.editor.selection().len() == 1 {
                        self.silk_position(ui);
                        if ui.button(tr!("Pad openings")).clicked() {
                            self.open_pads();
                        }
                        if ui
                            .checkbox(&mut self.part_dnp, tr!("DNP (no BOM, placement or paste)"))
                            .changed()
                        {
                            self.apply_part_dnp();
                        }
                        enter |= labelled(ui, tr!("Manufacturer"), &mut self.part_maker)
                            .lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    }
                    enter |= labelled(ui, tr!("Part number"), &mut self.part_mpn).lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ui
                        .add(theme::primary(tr!("Set value and part number")))
                        .clicked()
                        || enter
                    {
                        self.apply_part_info();
                    }
                },
            );
        }

        if zones > 0 {
            theme::card(ui, tr!("Zone's net"), |ui| {
                if net_picker(
                    ui,
                    &self.board,
                    &mut self.zone_choice,
                    "zone_net_design",
                    self.zone_mixed,
                ) {
                    self.zone_mixed = false;
                }
                // Zones on different nets: nothing to connect to until one is chosen
                if ui
                    .add_enabled(
                        !self.zone_mixed,
                        egui::Button::new(tr!("Connect to this net and refill")),
                    )
                    .clicked()
                {
                    self.connect_zone(self.zone_choice);
                }
            });
        }
    }

    /// The board as a whole: the outline, the counts of what is on it, zones and keepouts. **Not affected by the selection.**
    fn overview_tab(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("Outline"), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.outline_mm[0]).desired_width(44.0));
                ui.label("×");
                ui.add(egui::TextEdit::singleline(&mut self.outline_mm[1]).desired_width(44.0));
                ui.label("mm");
            });
            // **The outline can also be made from numbers.** Making "a 30mm square" by pressing four corners is unreliable.
            if ui.button(tr!("Make it this rectangle")).clicked() {
                self.rect_outline_typed();
            }
        });

        theme::card(ui, tr!("Board contents"), |ui| {
            theme::stats(
                ui,
                &[
                    (tr!("Components"), self.board.components.len()),
                    (tr!("Nets"), self.board.netlist.len()),
                    (tr!("Tracks"), self.board.tracks.len()),
                    (tr!("Vias"), self.board.vias.len()),
                    (tr!("Zones"), self.board.zones.len()),
                    (tr!("Keepouts"), self.board.keepouts.len()),
                ],
            );
        });

        if !self.board.keepouts.is_empty() {
            let remove = theme::card_noted(
                ui,
                tr!("Keepouts"),
                &tr!("{count} in total", count = self.board.keepouts.len()),
                |ui| {
                    let mut remove = None;
                    for (number, (id, keepout)) in self.board.keepouts.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if icons::button(ui, Icon::Trash, 24.0, false, true)
                                .on_hover_text(tr!("Delete this keepout"))
                                .clicked()
                            {
                                remove = Some(*id);
                            }
                            ui.label(format!(
                                "{}: {}",
                                number + 1,
                                keepout
                                    .name
                                    .as_deref()
                                    .unwrap_or(tr!("All layers, no copper"))
                            ));
                        });
                    }
                    remove
                },
            );
            if let Some(id) = remove {
                self.editor.remove_keepout(&mut self.board, id);
                self.refill_zones();
            }
        }

        theme::card(ui, tr!("Zones"), |ui| {
            theme::hint(
                ui,
                tr!(
                    "After moving components or tracks, fit the zones' shape to the board as it is now."
                ),
            );
            if ui.button(tr!("Refill zones")).clicked() {
                let filled = self.refill_zones();
                self.status = tr!("Filled {count} zones", count = filled);
            }
        });

        // **The number of layers belongs to the board**, so it is changed here, with
        // the outline, and not in a setting of the program.
        let has = self.board.stackup.copper_count();
        let mut wanted = self.layers_typed.unwrap_or(has);
        let change = theme::card(ui, tr!("Number of layers"), |ui| {
            theme::hint(
                ui,
                tr!("The front and the back stay; inner layers are added or removed between them."),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut wanted)
                        .range(1..=copperweft_model::Stackup::MAX_LAYERS)
                        .speed(0.05),
                );
                ui.add_enabled(
                    wanted != has,
                    egui::Button::new(tr!("Change the number of layers")),
                )
                .clicked()
            })
            .inner
        });
        self.layers_typed = (wanted != has).then_some(wanted);
        if change {
            self.set_layer_count_told(wanted);
        }
        self.stackup_panel(ui);
    }

    /// The field for choosing a net (the selected net is one, shared by the "Nets" tab and the zone tool).
    pub(crate) fn net_combo(&mut self, ui: &mut egui::Ui, salt: &str) {
        net_picker(ui, &self.board, &mut self.zone_net, salt, false);
    }

    fn parts_tab(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("Build from the library"), |ui| {
            theme::hint(ui, tr!("Generic footprints made from dimensions."));
            for (label, _) in catalogue() {
                let chosen = self.from_library.as_deref() == Some(label);
                if row(ui, chosen, label, "").clicked() {
                    self.from_library = Some(label.to_string());
                }
            }
            if ui
                .add_enabled(
                    self.from_library.is_some(),
                    egui::Button::new(tr!("Build and place at the centre of the view")),
                )
                .on_disabled_hover_text(tr!("Choose from the list above"))
                .clicked()
                && let Some(label) = self.from_library.clone()
            {
                self.place_from_catalogue(&label);
            }
        });

        // **Show all of them.** A list cut short would leave the footprints past its end impossible to place.
        let footprints: Vec<(copperweft_model::FootprintId, String)> = self
            .board
            .footprints
            .iter()
            .filter(|(_, footprint)| matches(&footprint.name, &self.part_filter))
            .map(|(id, footprint)| (*id, footprint.name.clone()))
            .collect();
        theme::card_noted(
            ui,
            tr!("Footprints on this board"),
            &tr!("{count} kinds", count = self.board.footprints.len()),
            |ui| {
                search(ui, &mut self.part_filter, tr!("Filter by name"));
                if footprints.is_empty() {
                    theme::hint(ui, tr!("There are none"));
                }
                egui::ScrollArea::vertical()
                    .id_salt("footprints")
                    .max_height(170.0)
                    .show_rows(ui, 24.0, footprints.len(), |ui, range| {
                        for (id, name) in &footprints[range] {
                            if row(ui, self.footprint == Some(*id), name, "").clicked() {
                                self.footprint = Some(*id);
                            }
                        }
                    });
                if ui
                    .add_enabled(
                        self.footprint.is_some(),
                        egui::Button::new(tr!("Place at the centre of the view")),
                    )
                    .on_disabled_hover_text(tr!("Choose from the list above"))
                    .clicked()
                    && let Some(footprint) = self.footprint
                {
                    self.place_footprint(footprint);
                }
            },
        );

        // Each list keeps its own filter. **Text typed in the field above must not shrink the list below as well**
        let parts: Vec<(copperweft_model::ComponentId, String, String)> = self
            .board
            .components
            .iter()
            .filter(|(_, part)| {
                matches(&part.reference, &self.placed_filter)
                    || matches(&part.value, &self.placed_filter)
            })
            .map(|(id, part)| (*id, part.reference.clone(), part.value.clone()))
            .collect();
        let go = theme::card_noted(
            ui,
            tr!("Placed components"),
            &tr!("{count} placed", count = self.board.components.len()),
            |ui| {
                search(
                    ui,
                    &mut self.placed_filter,
                    tr!("Filter by designator or value"),
                );
                if parts.is_empty() {
                    theme::hint(ui, tr!("None yet"));
                }
                let mut go = None;
                egui::ScrollArea::vertical()
                    .id_salt("placed")
                    .max_height(220.0)
                    .show_rows(ui, 24.0, parts.len(), |ui, range| {
                        for (id, reference, value) in &parts[range] {
                            let chosen =
                                self.editor.selection().contains(ObjectRef::Component(*id));
                            if row(ui, chosen, reference, value)
                                .on_hover_text(tr!("Press to select it and move the view there"))
                                .clicked()
                            {
                                go = Some(*id);
                            }
                        }
                    });
                go
            },
        );
        if let Some(id) = go
            && let Some(at) = self.board.components.get(id).map(|part| part.at)
        {
            self.editor.selection_mut().set(ObjectRef::Component(id));
            self.look_at(at);
        }
    }

    fn nets_tab(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("New net"), |ui| {
            let (typed, pressed) =
                field_and_button(ui, &mut self.new_net, tr!("Name (e.g. GND)"), tr!("Create"));
            let enter = typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if pressed.clicked() || enter {
                let name = self.new_net.trim().to_string();
                if name.is_empty() {
                    self.status = tr!("Enter a name for the net").into();
                } else if let Some(id) = self.editor.add_net(&mut self.board, name.clone()) {
                    self.zone_net = Some(id);
                    self.new_net.clear();
                    self.status = tr!("Created net {name}", name = name);
                } else {
                    self.status = tr!(
                        "Cannot create net {name} (the name is already taken)",
                        name = name
                    );
                }
            }
        });

        // **Show all of them.** Only the first 40 could be chosen before.
        let nets: Vec<(copperweft_model::NetId, String, String)> = self
            .board
            .netlist
            .iter()
            .filter(|(_, net)| matches(&net.name, &self.net_filter))
            .map(|(id, net)| {
                (
                    id,
                    net.name.clone(),
                    tr!(
                        "{role} · {count} pins",
                        role = net.role.label(),
                        count = net.pins.len()
                    ),
                )
            })
            .collect();
        theme::card_noted(
            ui,
            tr!("Nets"),
            &tr!("{count} nets", count = self.board.netlist.len()),
            |ui| {
                search(ui, &mut self.net_filter, tr!("Filter by name"));
                if nets.is_empty() {
                    theme::hint(ui, tr!("There are none"));
                }
                egui::ScrollArea::vertical()
                    .id_salt("nets")
                    .max_height(230.0)
                    .show_rows(ui, 24.0, nets.len(), |ui, range| {
                        for (id, name, detail) in &nets[range] {
                            if row(ui, self.zone_net == Some(*id), name, detail).clicked() {
                                self.zone_net = Some(*id);
                                // Light that net up on the schematic too
                                self.sheet.net = Some(name.clone());
                                self.sheet.selected.clear();
                                self.sheet.pin = None;
                            }
                        }
                    });
            },
        );

        // A net pressed just above shows its own role from the first frame
        self.sync_net_fields();
        // **The design rules follow from the role.** If the role guessed from the name is wrong, change it.
        //
        // The field is shown whenever a net is selected, not only in the frame a button is pressed.
        let Some((name, role)) = self
            .zone_net
            .and_then(|id| self.board.netlist.get(id))
            .map(|net| (net.name.clone(), net.role))
        else {
            theme::empty(
                ui,
                tr!("No net selected"),
                tr!("Choose a net from the list above to set its role and assign pads."),
            );
            return;
        };
        theme::card_noted(
            ui,
            &tr!("Selected net {name}", name = name),
            role.label(),
            |ui| {
                theme::step(ui, 1, tr!("Role (the design rules follow from this)"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("net_role")
                        .selected_text(self.role_choice.label())
                        .show_ui(ui, |ui| {
                            for role in copperweft_model::NetRole::ALL {
                                ui.selectable_value(&mut self.role_choice, role, role.label());
                            }
                        });
                    if ui.button(tr!("Set role")).clicked() {
                        self.apply_net_role();
                    }
                });
                // From here down are board operations (pads, zones). On the schematic, pins are connected with the wire tool
                if self.workflow.page.is_schematic() {
                    theme::step(ui, 2, tr!("Connect"));
                    theme::hint(
                        ui,
                        tr!(
                            "To connect a pin to this net, use the wire tool (W) and press the pin to connect and a pin already in this net."
                        ),
                    );
                    return;
                }
                theme::step(ui, 2, tr!("Connect to this net"));
                let pad = self.last_pad_name();
                if ui
                    .add_enabled(
                        pad.is_some(),
                        egui::Button::new(match &pad {
                            Some(pad) => tr!("Connect {pad} to this net", pad = pad),
                            None => tr!("Connect a pad to this net").to_string(),
                        }),
                    )
                    .on_disabled_hover_text(tr!("With the select tool, press the pad to connect"))
                    .clicked()
                {
                    match self.editor.assign_last_pad(&mut self.board, self.zone_net) {
                        Some(name) => self.status = tr!("Connected to {name}", name = name),
                        None => self.status = tr!("No pad or no net is selected").into(),
                    }
                }
                if ui
                    .button(tr!("Connect the selected zone to this net"))
                    .clicked()
                {
                    self.connect_zone(self.zone_net);
                }
            },
        );
    }

    /// The name of the pad pressed last (`R1.2`).
    fn last_pad_name(&self) -> Option<String> {
        let pad = self.editor.last_pad()?;
        let part = self.board.components.get(pad.component)?;
        let footprint = self.board.footprints.get(part.footprint)?;
        let name = &footprint.pads.get(pad.index)?.name;
        Some(format!("{}.{name}", part.reference))
    }

    fn rules_tab(&mut self, ui: &mut egui::Ui) {
        let before = self.rules.clone();
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("Manufacturing")).clicked() {
                self.review_panel = Some(crate::review_panel::Panel::Density(Box::new(
                    crate::density::Density::new(self),
                )));
            }
            if ui.button(tr!("Mouser / DigiKey estimate")).clicked() {
                self.review_panel = Some(crate::review_panel::Panel::Mouser(
                    crate::mouser::Estimate::new(self),
                ));
            }
            if self.board.stackup.copper_count() >= 3 && ui.button(tr!("Via spans")).clicked() {
                self.review_panel = Some(crate::review_panel::Panel::Spans(
                    crate::via_form::Spans(self.rules.fab.clone()),
                ));
            }
            if ui.button(tr!("Matched signals")).clicked() {
                self.review_panel = Some(crate::review_panel::Panel::Signals(Default::default()));
            }
            if ui.button(tr!("Power rails")).clicked() {
                self.review_panel = Some(crate::review_panel::Panel::Power(
                    crate::power_form::Power(self.power_report()),
                ));
            }
            if ui.button(tr!("Edit pin tables")).clicked() {
                self.review_panel = Some(crate::review_panel::Panel::Tables(
                    crate::pin_form::Tables::new(self.rules.pin_tables.clone()),
                ));
            }
        });
        if self.rules.fab.jlc_density.is_some() && ui.button(tr!("JLCPCB assembly")).clicked() {
            self.review_panel = Some(crate::review_panel::Panel::Lcsc(crate::lcsc::Parts::new(
                self,
            )));
        }
        theme::card(ui, tr!("Default dimensions (mm)"), |ui| {
            let mut rules = self.rules.clone();
            let mut text = self.rule_text.clone();
            length_field(ui, tr!("Clearance"), &mut text[0], &mut rules.clearance);
            length_field(ui, tr!("Track width"), &mut text[1], &mut rules.track_width);
            length_field(
                ui,
                tr!("Via diameter"),
                &mut text[2],
                &mut rules.via_diameter,
            );
            length_field(
                ui,
                tr!("Drill diameter"),
                &mut text[3],
                &mut rules.via_drill,
            );
            if rules.clearance != self.rules.clearance {
                // (Set from the value it had, so that the per-role caps that
                // followed the old clearance are told from those set by hand)
                let typed = std::mem::replace(&mut rules.clearance, self.rules.clearance);
                rules.set_clearance(typed);
                self.role_text = rules.role_text();
            }
            if rules != self.rules {
                // When the rules change, the checks are redone. **Never show a stale verdict.**
                self.invalidate_drc();
            }
            self.replace_rules(rules);
            self.rule_text = text;
            theme::hint(
                ui,
                tr!(
                    "The values for nets with no role. Dimensions for RF and power follow from the net's role."
                ),
            );
        });

        let mut remove = None;
        for (i, g) in self.rules.signal_groups.iter().enumerate() {
            ui.push_id(("matched", i), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Δ ≤ {}: {}", g.max_spread, g.nets.join(", ")));
                    if ui.button(tr!("Delete")).clicked() {
                        remove = Some(i);
                    }
                });
                if let Err(errors) = self.check_signal_group(g) {
                    ui.colored_label(ui.visuals().error_fg_color, errors.join(", "));
                }
            });
        }
        if let Some(i) = remove {
            self.rules.signal_groups.remove(i);
            self.extra_edits += 1;
            self.invalidate_drc();
        }
        if ui
            .checkbox(
                &mut self.rules.require_power_loads,
                tr!("Require current budgets for power nets"),
            )
            .changed()
        {
            self.invalidate_drc();
        }
        let mut discard = None;
        for name in self
            .rules
            .loads
            .keys()
            .filter(|name| self.board.netlist.find_by_name(name).is_none())
        {
            ui.horizontal(|ui| {
                ui.label(name);
                if ui.button(tr!("Delete")).clicked() {
                    discard = Some(name.clone());
                }
            });
        }
        if let Some(name) = discard {
            self.rules.loads.remove(&name);
            self.invalidate_drc();
        }
        if ui
            .checkbox(
                &mut self.rules.require_quotes,
                tr!("Require BOM stock quotes"),
            )
            .changed()
        {
            self.invalidate_drc();
        }
        ui.collapsing(tr!("BOM stock quotes"), |ui| {
            for issue in self.bom_issues() {
                ui.label(format!(
                    "{} {} ×{}  {}",
                    issue["manufacturer"].as_str().unwrap_or_default(),
                    issue["mpn"].as_str().unwrap_or_default(),
                    issue["needed"],
                    issue["errors"]
                ));
                ui.small(issue["references"].to_string());
            }
            let mut remove = None;
            for (i, q) in self.rules.stock_quotes.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.separator();
                    labelled(ui, tr!("Manufacturer"), &mut q.manufacturer);
                    labelled(ui, tr!("Part number"), &mut q.mpn);
                    labelled(ui, tr!("Supplier"), &mut q.supplier);
                    labelled(ui, "YYYY-MM-DD", &mut q.checked_on);
                    ui.horizontal(|ui| {
                        ui.label(tr!("Available quantity"));
                        ui.add(egui::DragValue::new(&mut q.available));
                        if ui.button(tr!("Delete")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                self.rules.stock_quotes.remove(i);
            }
            if ui.button(tr!("Add stock quote")).clicked() {
                self.rules.stock_quotes.push(copperweft_rules::StockQuote {
                    manufacturer: String::new(),
                    mpn: String::new(),
                    supplier: String::new(),
                    checked_on: String::new(),
                    available: 0,
                });
            }
        });
        if !self.rules.pin_tables.is_empty() {
            ui.collapsing(tr!("Datasheet pin checks"), |ui| {
                let issues = self.pin_issues();
                let mut remove = None;
                for (i, t) in self.rules.pin_tables.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.label(format!(
                            "{} · {} · {} p.{}",
                            t.reference, t.mpn, t.source, t.page
                        ));
                        for issue in issues.iter().filter(|x| x["reference"] == t.reference) {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!(
                                    "{} {}",
                                    issue["pad"].as_str().unwrap_or_default(),
                                    issue["error"].as_str().unwrap_or_default()
                                ),
                            );
                        }
                        if ui.button(tr!("Delete")).clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.rules.pin_tables.remove(i);
                    self.invalidate_drc();
                }
            });
        }
        self.fab_limits_card(ui);
        self.roles_card(ui);

        theme::card(ui, tr!("Nets that may be joined (net ties)"), |ui| {
            theme::hint(
                ui,
                tr!(
                    "Tells the checks about an intended short, such as the short of an inverted-F antenna."
                ),
            );
            let nets: Vec<(copperweft_model::NetId, String)> = self
                .board
                .netlist
                .iter()
                .map(|(id, net)| (id, net.name.clone()))
                .collect();
            ui.horizontal(|ui| {
                for (slot, salt) in [(0usize, "tie_a"), (1, "tie_b")] {
                    egui::ComboBox::from_id_salt(salt)
                        .width(92.0)
                        .selected_text(
                            self.tie[slot]
                                .and_then(|id| self.board.netlist.get(id))
                                .map_or_else(|| tr!("Choose").to_string(), |net| net.name.clone()),
                        )
                        .show_ui(ui, |ui| {
                            for (id, name) in &nets {
                                ui.selectable_value(&mut self.tie[slot], Some(*id), name);
                            }
                        });
                    if slot == 0 {
                        ui.label("↔");
                    }
                }
            });
            if ui.button(tr!("Allow these two to be joined")).clicked() {
                self.tie_selected_nets();
            }
            if !self.rules.net_ties.is_empty() {
                theme::divider(ui);
            }
            let mut untie = None;
            for (index, tie) in self.rules.net_ties.iter().enumerate() {
                ui.horizontal(|ui| {
                    if icons::button(ui, Icon::Trash, 24.0, false, true)
                        .on_hover_text(tr!("Remove this pair"))
                        .clicked()
                    {
                        untie = Some(index);
                    }
                    // Where, if the pair is tied in one place (`board tie … <x> <y>`)
                    let place = tie.place.map_or_else(String::new, |place| {
                        format!("  @ {}, {} (r {})", place.x, place.y, place.radius)
                    });
                    ui.label(format!("{} ↔ {}{place}", tie.a, tie.b));
                });
            }
            if let Some(index) = untie {
                self.rules.net_ties.remove(index);
                self.invalidate_drc();
            }
        });
        // **A changed rule is a change to save**: the limits decide whether the
        // fabrication files are written, so leaving without saving must ask
        if self.rules != before {
            self.extra_edits += 1;
        }
    }

    /// What the board house can make. **Everything that stops the fabrication
    /// files can be set here**: a limit that could only be read would leave a
    /// board made elsewhere with no way to pass.
    fn fab_limits_card(&mut self, ui: &mut egui::Ui) {
        let name = self.rules.fab.name.clone();
        theme::card_noted(ui, tr!("Fabrication limits (mm)"), &name, |ui| {
            let mut fab = self.rules.fab.clone();
            let mut text = self.fab_text.clone();
            let names = limit_names();
            for ((name, text), limit) in names
                .into_iter()
                .zip(&mut text)
                .zip(crate::Rules::fab_limits(&mut fab))
            {
                length_field_named(ui, name, 144.0, text, limit);
            }
            ui.checkbox(
                &mut fab.filled_capped_vias,
                tr!("Filled and copper-capped vias (via-in-pad)"),
            );
            let standard = copperweft_rules::FabProfile::default();
            let back = ui
                .add_enabled(
                    self.rules.fab != standard,
                    egui::Button::new(tr!("Back to the standard limits")),
                )
                .clicked();
            if back {
                fab = standard;
            }
            if fab != self.rules.fab {
                self.rules.fab = fab;
                // The name says whose limits these are: no longer the standard
                // profile's once one of them differs
                self.rules.name_fab();
                self.invalidate_drc();
            }
            self.fab_text = if back { self.rules.fab_text() } else { text };
            theme::hint(
                ui,
                tr!(
                    "What the board house can make. Copper below these stops the fabrication files. Take the values from the board house's capability table."
                ),
            );
        });
    }

    /// The clearance and track width each role carries, and the switch between
    /// the two sets they start from.
    fn roles_card(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("Dimensions by role (mm)"), |ui| {
            let mut fine_pitch = self.rules.fine_pitch;
            if theme::switch(
                ui,
                &mut fine_pitch,
                tr!("Fine pitch (ICs below 0.5 mm pitch)"),
                12.5,
            )
            .changed()
            {
                self.rules.set_fine_pitch(fine_pitch);
                self.role_text = self.rules.role_text();
                self.invalidate_drc();
            }
            let dim = |text: &str| egui::RichText::new(text).color(theme::TEXT_DIM);
            // Two fields of the same width beside the name, whatever the panel's width
            let row =
                |ui: &mut egui::Ui, name: &str, cells: &mut dyn FnMut(&mut egui::Ui, usize)| {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [96.0, 20.0],
                            egui::Label::new(dim(name))
                                .halign(egui::Align::LEFT)
                                .truncate(),
                        );
                        let width =
                            ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(40.0);
                        for column in 0..2 {
                            ui.allocate_ui(egui::vec2(width, 20.0), |ui| {
                                ui.set_width(width);
                                cells(ui, column);
                            });
                        }
                    });
                };
            let heads = [tr!("Clearance"), tr!("Track width")];
            row(ui, "", &mut |ui, column| {
                ui.label(dim(heads[column]));
            });
            let mut roles = self.rules.roles.clone();
            let defaults = [self.rules.clearance, self.rules.track_width];
            for role in self.rules.dimensioned_roles() {
                let Some(profile) = roles.profiles.iter_mut().find(|p| p.role == role) else {
                    continue;
                };
                let text = self.role_text.entry(role).or_default();
                row(ui, role.label(), &mut |ui, column| {
                    let value = if column == 0 {
                        &mut profile.clearance
                    } else {
                        &mut profile.track_width
                    };
                    // An empty field is not "0": the role takes the default
                    // dimension, shown faintly in its place
                    let changed = ui
                        .add(
                            egui::TextEdit::singleline(&mut text[column])
                                .hint_text(crate::millimetres(defaults[column]))
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                    if !changed {
                        return;
                    }
                    if text[column].trim().is_empty() {
                        *value = None;
                    } else if let Ok(parsed) = Nm::parse(&text[column], Unit::Mm)
                        && parsed > Nm::ZERO
                    {
                        *value = Some(parsed);
                    }
                });
            }
            if roles != self.rules.roles {
                self.rules.roles = roles;
                self.invalidate_drc();
            }
            theme::hint(
                ui,
                tr!(
                    "A role's own clearance and track width. An empty field takes the default dimension above. Switching fine pitch on or off starts every role over from that set."
                ),
            );
        });
    }

    fn checks_tab(&mut self, ui: &mut egui::Ui) {
        // While the schematic is shown, only the circuit check (ERC) is shown
        if !self.workflow.page.is_schematic() {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!("Production checks")).clicked() {
                    self.open_production_checks();
                }
                if ui.button(tr!("Check 3D fit")).clicked() {
                    self.review_panel = Some(crate::review_panel::Panel::Fit(
                        match self.project_limits() {
                            Ok(spec) => crate::mechanical::Fit::start(self, spec),
                            Err(e) => crate::mechanical::Fit::Done(Err(e)),
                        },
                    ));
                }
            });
            self.drc_section(ui);
        }
        self.erc_section(ui);
        if !self.workflow.page.is_schematic() && ui.button(tr!("Mechanical limits")).clicked() {
            self.review_panel = Some(crate::review_panel::Panel::Volumes(
                crate::mechanical::Volumes::new(&self.rules.volumes),
            ));
        }
        if !self.workflow.page.is_schematic() && ui.button(tr!("Fabrication preview")).clicked() {
            self.review_panel = Some(crate::review_panel::Panel::Preview(
                crate::review_panel::Preview::new(self),
            ));
        }
        self.symbols_section(ui);
    }

    fn drc_section(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("DRC (copper check)"), |ui| {
            theme::switch(
                ui,
                &mut self.drc.on,
                tr!("Check while drawing (live DRC)"),
                12.5,
            );
            if !self.drc.on {
                theme::hint(
                    ui,
                    tr!("Switched off. Neither violations nor unrouted connections are shown."),
                );
                return;
            }
            if self.drc.failed.is_some() {
                ui.colored_label(theme::DANGER, tr!("DRC could not run to the end"));
                return;
            }
            ui.horizontal(|ui| {
                let errors = self.drc.marks.len();
                theme::chip(
                    ui,
                    &tr!("{count} violations", count = errors),
                    if errors == 0 {
                        theme::OK
                    } else {
                        theme::DANGER
                    },
                );
                let open = self.drc.rats.len();
                theme::chip(
                    ui,
                    &tr!("{count} unrouted", count = open),
                    if open == 0 { theme::OK } else { theme::WARN },
                );
            });
            if !self.drc.warnings.is_empty()
                && theme::chip(
                    ui,
                    &tr!("Warnings {count}", count = self.drc.warnings.len()),
                    theme::WARN,
                )
                .clicked()
            {
                self.show_warnings();
            }
            // **Where the violation is, and why, can be read** (the red circle on the board
            // does not say). Pressing one moves the view there.
            let mut go = None;
            egui::ScrollArea::vertical()
                .id_salt("drc")
                .max_height(200.0)
                .show(ui, |ui| {
                    for (index, (at, message)) in self.drc.marks.iter().take(200).enumerate() {
                        let chosen = self.focus_mark == Some(*at);
                        let response = ui
                            .add(
                                egui::Button::selectable(
                                    chosen,
                                    egui::RichText::new(format!("{}. {message}", index + 1))
                                        .size(12.0),
                                )
                                .wrap()
                                .frame_when_inactive(false),
                            )
                            .on_hover_text(tr!("Press to look at that place"));
                        if response.clicked() {
                            go = Some(*at);
                        }
                    }
                });
            if let Some(at) = go {
                self.focus_mark = Some(at);
                self.look_at(at);
            }
        });
    }

    fn erc_section(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("ERC (circuit check)"), |ui| {
            // **It cannot be pressed without symbols.** Pressing it would only line up
            // "undecided" results, and thinking a check was done is the worst outcome.
            if ui
                .add_enabled(!self.symbols.is_empty(), theme::primary(tr!("Run ERC")))
                .on_disabled_hover_text(tr!("First import them under \"Symbols\" below"))
                .clicked()
            {
                self.run_erc();
            }
            let Some(report) = &self.erc.report else {
                theme::hint(ui, tr!("Not run yet."));
                return;
            };
            ui.horizontal_wrapped(|ui| {
                let errors = report.errors().count();
                theme::chip(
                    ui,
                    &tr!("Errors {count}", count = errors),
                    if errors == 0 {
                        theme::OK
                    } else {
                        theme::DANGER
                    },
                );
                let warnings = report.warnings().count();
                theme::chip(
                    ui,
                    &tr!("Warnings {count}", count = warnings),
                    if warnings == 0 {
                        theme::OK
                    } else {
                        theme::WARN
                    },
                );
                theme::chip(
                    ui,
                    &tr!("Notes {count}", count = report.notes().count()),
                    theme::TEXT_DIM,
                );
            });
            // **Show how much could be looked at.** Hiding the number of undecided nets
            // makes "ERC passed" be mistaken for having checked everything.
            theme::hint(
                ui,
                tr!(
                    "Decided {checked} / undecided {skipped}{note}",
                    checked = report.checked_nets,
                    skipped = report.skipped_nets,
                    note = if report.skipped_nets > 0 {
                        tr!(" (the undecided ones lack symbols)")
                    } else {
                        ""
                    }
                ),
            );
            egui::ScrollArea::vertical()
                .id_salt("erc")
                .max_height(160.0)
                .show(ui, |ui| {
                    for violation in report.violations.iter().take(40) {
                        ui.label(egui::RichText::new(violation.to_string()).size(12.0));
                    }
                });
        });
    }

    /// The symbols ERC reads: importing them, and checking the pin arrangement.
    fn symbols_section(&mut self, ui: &mut egui::Ui) {
        theme::card_noted(
            ui,
            tr!("Symbols"),
            &tr!("{count} in total", count = self.symbols.len()),
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.library_path)
                        .hint_text(tr!(
                            "Where the symbols are kept (the place with the .kicad_sym files)"
                        ))
                        .desired_width(f32::INFINITY),
                );
                if ui.button(tr!("Import symbols")).clicked() {
                    self.import_symbols();
                }
                if self.symbols.is_empty() {
                    return;
                }
                let names: Vec<String> = self.symbols.iter().map(|s| s.name.clone()).collect();
                let shown = self
                    .symbol_to_show()
                    .map_or_else(String::new, |s| s.name.clone());
                egui::ComboBox::from_id_salt("symbol")
                    .width(ui.available_width().min(220.0))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for name in &names {
                            ui.selectable_value(&mut self.shown_symbol, Some(name.clone()), name);
                        }
                    });
                // **The pin arrangement can be checked by eye.**
                // From a list of numbers alone, a wrong connection goes unnoticed.
                self.paint_symbol(ui, 180.0);
            },
        );
    }

    fn auto_tab(&mut self, ui: &mut egui::Ui) {
        let work = self.work_left();
        // A stale zero must not disable an operation after a recent change.
        let connections = work
            .to_route
            .filter(|_| self.drc.checked == Some(self.editor.edits()) && !self.drc_running());
        // **Placement comes before routing**, on the screen as in the work.
        theme::card(ui, tr!("Auto-placement"), |ui| {
            theme::hint(
                ui,
                tr!(
                    "Places the components that are not placed yet, as a proposal. Components already on the board are not moved."
                ),
            );
            if self.board_box().is_none() {
                ui.colored_label(theme::WARN, tr!("Draw the board outline first"));
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(work.to_place > 0, theme::primary(tr!("Place the rest")))
                    .clicked()
                {
                    self.propose_placement();
                }
                ui.colored_label(
                    if work.to_place == 0 {
                        theme::OK
                    } else {
                        theme::WARN
                    },
                    tr!("Unplaced {count}", count = work.to_place),
                );
            });
        });
        theme::card(ui, tr!("Autorouting"), |ui| {
            theme::hint(
                ui,
                tr!(
                    "The machine routes the remaining nets. The result comes as a proposal, so look at it before accepting. Copper a person drew is not touched."
                ),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        connections != Some(0),
                        theme::primary(tr!("Route the rest")),
                    )
                    .clicked()
                {
                    self.propose();
                }
                match connections {
                    Some(n) => {
                        ui.colored_label(
                            if n == 0 { theme::OK } else { theme::WARN },
                            tr!("Unrouted {count}", count = n),
                        );
                    }
                    None => {
                        ui.label(if self.drc.failed.is_some() {
                            tr!("DRC could not run to the end")
                        } else if self.drc.on {
                            tr!("DRC checking…")
                        } else {
                            tr!("DRC off")
                        });
                    }
                }
            });
        });
        self.fanout_panel(ui);
        self.signal_panel(ui);
        if self.proposal.is_none() {
            return;
        }
        let (accept, discard) = theme::card(ui, tr!("Proposal"), |ui| {
            let (mut accept, mut discard) = (false, false);
            if let Some(proposal) = &self.proposal {
                // **The difference is shown in numbers.** The machine's output must not be
                // accepted without seeing what increases and what decreases.
                if proposal.diff.moved_components > 0 {
                    ui.label(tr!(
                        "Components moved: {count}",
                        count = proposal.diff.moved_components
                    ));
                } else {
                    ui.label(tr!(
                        "Tracks +{tracks} / vias +{vias} / total length +{length} mm",
                        tracks = proposal.diff.added_tracks,
                        vias = proposal.diff.added_vias,
                        length = format!("{:.2}", proposal.diff.added_length.to_f64(Unit::Mm))
                    ));
                    theme::hint(
                        ui,
                        tr!(
                            "{count} nets touched",
                            count = proposal.diff.touched_nets.len()
                        ),
                    );
                }
                if proposal.failed > 0 {
                    ui.colored_label(
                        theme::WARN,
                        tr!("{count} could not be routed", count = proposal.failed),
                    );
                }
                let kept = proposal.keep.iter().filter(|keep| **keep).count();
                ui.label(tr!(
                    "Accept {kept} of {total}",
                    kept = kept,
                    total = proposal.keep.len()
                ));
            }
            // Accepting or rejecting one at a time. **It is not a choice between swallowing everything and discarding everything.**
            if let Some(proposal) = &mut self.proposal {
                egui::ScrollArea::vertical()
                    .id_salt("proposal")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for (index, keep) in proposal.keep.iter_mut().enumerate() {
                            let label = match proposal.set.changes.get(index) {
                                Some(Change::AddTrack { track, .. }) => {
                                    tr!(
                                        "Track {length} mm",
                                        length = format!("{:.2}", track.length().to_f64(Unit::Mm))
                                    )
                                }
                                Some(Change::AddVia { .. }) => tr!("Via").to_string(),
                                Some(Change::MoveComponent { id, at, .. }) => tr!(
                                    "{reference} to {x}, {y} mm",
                                    reference = self
                                        .board
                                        .components
                                        .get(*id)
                                        .map_or("?", |component| component.reference.as_str()),
                                    x = format!("{:.2}", at.x.to_f64(Unit::Mm)),
                                    y = format!("{:.2}", at.y.to_f64(Unit::Mm))
                                ),
                                Some(_) => tr!("Change").to_string(),
                                None => continue,
                            };
                            ui.checkbox(keep, label);
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(tr!("Accept"))).clicked() {
                        accept = true;
                    }
                    if ui.button(tr!("Discard")).clicked() {
                        discard = true;
                    }
                });
            }
            (accept, discard)
        });
        if accept {
            self.accept_proposal();
        }
        if discard {
            self.proposal = None;
            self.status = tr!("Discarded the proposal").into();
        }
    }
}

pub(crate) fn limit_names() -> [&'static str; 9] {
    [
        tr!("Minimum track width"),
        tr!("Minimum clearance"),
        tr!("Minimum drill"),
        tr!("Minimum annular ring"),
        tr!("Edge clearance"),
        tr!("Hole-to-hole spacing"),
        tr!("Via drill to track"),
        tr!("ENIG for round pads ≤"),
        tr!("Via drill to mask opening"),
    ]
}
