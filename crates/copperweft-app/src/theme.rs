//! The look of the window (colours, margins, text sizes), decided in one place.
//!
//! When a colour is written at each place it is used, the same "border" ends up
//! a slightly different grey from place to place. **Using only named colours**
//! keeps the roles of surface, border, text and accent the same across the whole screen.

use eframe::egui::{self, Color32, CornerRadius, Stroke};

/// The furthest back. As dark as the area outside the canvas.
pub(crate) const BASE: Color32 = Color32::from_rgb(0x0e, 0x11, 0x16);
/// The surface of a panel.
pub(crate) const PANEL: Color32 = Color32::from_rgb(0x15, 0x19, 0x20);
/// A surface that sits on a panel (input fields, cards, floating bars).
pub(crate) const RAISED: Color32 = Color32::from_rgb(0x1d, 0x23, 0x2c);
/// While hovered.
pub(crate) const HOVER: Color32 = Color32::from_rgb(0x27, 0x2f, 0x3a);
/// The boundary between surfaces.
pub(crate) const BORDER: Color32 = Color32::from_rgb(0x2a, 0x31, 0x3c);
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xdc, 0xe3, 0xea);
pub(crate) const TEXT_DIM: Color32 = Color32::from_rgb(0x8b, 0x97, 0xa5);
/// Accent. Used only for **the tool, layer and tab that are currently selected**.
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0x3d, 0x8b, 0xfd);
pub(crate) const ACCENT_SOFT: Color32 = Color32::from_rgb(0x1b, 0x2f, 0x4d);
pub(crate) const OK: Color32 = Color32::from_rgb(0x3f, 0xb9, 0x7a);
pub(crate) const WARN: Color32 = Color32::from_rgb(0xff, 0x9f, 0x0a);
pub(crate) const DANGER: Color32 = Color32::from_rgb(0xff, 0x5a, 0x4f);

pub(crate) const RADIUS: u8 = 6;

/// The sizes of the top bar, the bottom bar and the tool column.
pub(crate) const TOP_BAR: f32 = 44.0;
pub(crate) const STATUS_BAR: f32 = 26.0;
pub(crate) const TOOL_RAIL: f32 = 48.0;

/// Applies to the whole window. Once, at start-up.
pub(crate) fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        use egui::{FontFamily, FontId, TextStyle};
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(11.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(13.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(12.0, FontFamily::Monospace),
            ),
        ]
        .into();

        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.button_padding = egui::vec2(10.0, 5.0);
        spacing.interact_size = egui::vec2(32.0, 26.0);
        spacing.combo_width = 120.0;
        spacing.scroll.bar_width = 8.0;
        spacing.scroll.floating = true;

        let radius = CornerRadius::same(RADIUS);
        let visuals = &mut style.visuals;
        visuals.dark_mode = true;
        visuals.override_text_color = Some(TEXT);
        visuals.weak_text_color = Some(TEXT_DIM);
        visuals.panel_fill = PANEL;
        visuals.window_fill = RAISED;
        visuals.window_stroke = Stroke::new(1.0, BORDER);
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = CornerRadius::same(8);
        visuals.extreme_bg_color = BASE;
        visuals.text_edit_bg_color = Some(BASE);
        visuals.faint_bg_color = RAISED;
        visuals.warn_fg_color = WARN;
        visuals.error_fg_color = DANGER;
        visuals.hyperlink_color = ACCENT;
        visuals.selection.bg_fill = ACCENT_SOFT;
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = PANEL;
        widgets.noninteractive.weak_bg_fill = PANEL;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.noninteractive.corner_radius = radius;

        widgets.inactive.bg_fill = RAISED;
        widgets.inactive.weak_bg_fill = RAISED;
        widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.inactive.corner_radius = radius;
        widgets.inactive.expansion = 0.0;

        widgets.hovered.bg_fill = HOVER;
        widgets.hovered.weak_bg_fill = HOVER;
        widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x3a, 0x44, 0x52));
        widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        widgets.hovered.corner_radius = radius;
        widgets.hovered.expansion = 0.0;

        widgets.active.bg_fill = ACCENT_SOFT;
        widgets.active.weak_bg_fill = ACCENT_SOFT;
        widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        widgets.active.corner_radius = radius;
        widgets.active.expansion = 0.0;

        widgets.open.bg_fill = HOVER;
        widgets.open.weak_bg_fill = HOVER;
        widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
        widgets.open.corner_radius = radius;
    });
}

/// The frame of a panel (surface colour only, with margins).
pub(crate) fn panel(margin_x: i8, margin_y: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(egui::Margin::symmetric(margin_x, margin_y))
}

/// A small surface that floats above the canvas.
pub(crate) fn floating() -> egui::Frame {
    egui::Frame::new()
        .fill(RAISED.gamma_multiply(0.96))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(90),
        })
}

/// The surface of a card. One step brighter than a panel.
pub(crate) const CARD: Color32 = Color32::from_rgb(0x1a, 0x1f, 0x28);

/// A card: one unit of work, enclosed by a surface and a border.
///
/// **Where one group ends is shown by the surface, not by the heading text.** With
/// only small headings stacked vertically, it cannot be told whether a list or a
/// button belongs to the group above or the one below (it was pointed out that in
/// the "Parts" tab three independent lists looked like one).
pub(crate) fn card<R>(
    ui: &mut egui::Ui,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    card_noted(ui, title, "", add_contents)
}

/// A card with a short note, such as a count or a kind, beside its heading.
pub(crate) fn card_noted<R>(
    ui: &mut egui::Ui,
    title: &str,
    note: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let out = egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 9))
        .show(ui, |ui| {
            // Even when the content is narrow, the card takes the full width of the panel (so widths line up)
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (bar, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(2), ACCENT);
                ui.add(
                    egui::Label::new(egui::RichText::new(title).size(12.5).strong().color(TEXT))
                        .truncate(),
                );
                if !note.is_empty() {
                    ui.add(
                        egui::Label::new(egui::RichText::new(note).size(11.0).color(TEXT_DIM))
                            .truncate(),
                    );
                }
            });
            ui.add_space(3.0);
            add_contents(ui)
        })
        .inner;
    ui.add_space(8.0);
    out
}

/// The card for when there is nothing (border only, no surface). **Leaves no doubt whether it is empty or failed to load.**
pub(crate) fn empty(ui: &mut egui::Ui, title: &str, text: &str) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(title).size(13.0).color(TEXT));
            ui.add_space(2.0);
            ui.add(egui::Label::new(egui::RichText::new(text).size(11.5).color(TEXT_DIM)).wrap());
        });
    ui.add_space(8.0);
}

/// A step inside a card (the name of a stage, such as "1 Symbol" or "2 Footprint").
pub(crate) fn step(ui: &mut egui::Ui, number: usize, title: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 8.0, ACCENT_SOFT);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            number.to_string(),
            egui::FontId::proportional(10.5),
            Color32::WHITE,
        );
        ui.label(egui::RichText::new(title).size(11.5).color(TEXT_DIM));
    });
}

/// Tiles of numbers (3 columns). **Lower than five stacked rows, and the numbers are easier to compare.**
pub(crate) fn stats(ui: &mut egui::Ui, items: &[(&str, usize)]) {
    let gap = 6.0;
    let width = ((ui.available_width() - gap * 2.0) / 3.0).floor();
    for chunk in items.chunks(3) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (name, value) in chunk {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 40.0), egui::Sense::hover());
                let painter = ui.painter().with_clip_rect(rect);
                painter.rect_filled(rect, CornerRadius::same(6), RAISED);
                painter.text(
                    egui::pos2(rect.min.x + 9.0, rect.min.y + 14.0),
                    egui::Align2::LEFT_CENTER,
                    value.to_string(),
                    egui::FontId::proportional(15.0),
                    TEXT,
                );
                painter.text(
                    egui::pos2(rect.min.x + 9.0, rect.max.y - 10.0),
                    egui::Align2::LEFT_CENTER,
                    *name,
                    egui::FontId::proportional(10.5),
                    TEXT_DIM,
                );
            }
        });
    }
}

/// The button the card most wants pressed. **At most one per card.**
pub(crate) fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_owned()).color(Color32::WHITE))
        .fill(ACCENT_SOFT)
        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.7)))
}

/// A thin divider inside a card.
pub(crate) fn divider(ui: &mut egui::Ui) {
    ui.add_space(2.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, BORDER);
    ui.add_space(2.0);
}

/// The text of [`canvas_hint`] laid out, and how much of the canvas it takes.
pub(crate) fn canvas_hint_size(
    painter: &egui::Painter,
    canvas: egui::Rect,
    text: &str,
) -> (std::sync::Arc<egui::Galley>, egui::Vec2) {
    let galley = painter.layout(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        TEXT,
        (canvas.width() - 60.0).max(120.0),
    );
    let size = galley.size() + egui::vec2(24.0, 14.0);
    (galley, size)
}

/// What the mouse and the keys do right now, floating at the bottom of a canvas. **The same on
/// every page.** It is only read, so it is only drawn. Returns where it is, for
/// a canvas on which a press there would do something to what is behind it.
pub(crate) fn canvas_hint(painter: &egui::Painter, canvas: egui::Rect, text: &str) -> egui::Rect {
    let (galley, size) = canvas_hint_size(painter, canvas, text);
    let face = egui::Rect::from_min_size(
        egui::pos2(
            canvas.center().x - size.x / 2.0,
            canvas.max.y - 12.0 - size.y,
        ),
        size,
    );
    painter.rect(
        face,
        CornerRadius::same(8),
        RAISED.gamma_multiply(0.94),
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    painter.galley(face.min + egui::vec2(12.0, 7.0), galley, TEXT);
    face
}

/// Dim explanatory text.
pub(crate) fn hint(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).size(11.5).color(TEXT_DIM));
}

/// A badge that only shows a state (it cannot be pressed). Border and text only, no surface.
pub(crate) fn badge(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(11.0),
        Color32::PLACEHOLDER,
    );
    let pad = egui::vec2(7.0, 2.5);
    let (rect, response) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::hover());
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, color.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + pad, galley, color);
    response
}

/// A small chip that shows a count or a state.
pub(crate) fn chip(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = egui::vec2(galley.size().x + 26.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if response.hovered() { HOVER } else { RAISED };
    ui.painter().rect(
        rect,
        CornerRadius::same(12),
        fill,
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(egui::pos2(rect.min.x + 11.0, rect.center().y), 3.5, color);
    ui.painter().galley(
        egui::pos2(rect.min.x + 19.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response
}

// ── Tabs, switches, choices, buttons ──────────────────────
//
// **Told apart by shape**, so that what pressing one will do (change what is
// shown, flip a switch, run something) is known before pressing it.
//
// | What | Shape |
// |---|---|
// | Tab (changes what is shown) | Text and an underline only. No surface, no border |
// | Switch (changes a state) | A switch whose knob moves left and right |
// | Choice (one of several) | Inside one connected border, only the selected one has a surface |
// | Button (runs something) | A box with a border and a surface (egui's default). The one to press most is [`primary`] |

/// A tab: text and an underline only. **The selected one has white text and a coloured underline.**
pub(crate) fn tab(ui: &mut egui::Ui, selected: bool, text: &str, size: f32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(size),
        Color32::PLACEHOLDER,
    );
    let pad = egui::vec2(size * 0.48, size * 0.5);
    let (rect, response) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::click());
    let color = if selected || response.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    ui.painter().galley(rect.min + pad, galley, color);
    let line = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + pad.x * 0.5, rect.max.y - 2.0),
        egui::pos2(rect.max.x - pad.x * 0.5, rect.max.y),
    );
    if selected {
        ui.painter()
            .rect_filled(line, CornerRadius::same(1), ACCENT);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(line, CornerRadius::same(1), BORDER);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A switch: a knob that moves left and right, and its name. Pressing it flips `on`.
pub(crate) fn switch(ui: &mut egui::Ui, on: &mut bool, text: &str, size: f32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(size),
        Color32::PLACEHOLDER,
    );
    let track = egui::vec2((size * 1.9).round(), (size * 1.1).round());
    let gap = size * 0.45;
    let total = egui::vec2(
        track.x + gap + galley.size().x + size * 0.5,
        track.y.max(galley.size().y) + 4.0,
    );
    let (rect, mut response) = ui.allocate_exact_size(total, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let face = egui::Rect::from_min_size(
        egui::pos2(rect.min.x, rect.center().y - track.y / 2.0),
        track,
    );
    let radius = track.y / 2.0;
    let how = ui.ctx().animate_bool_responsive(response.id, *on);
    let fill = if *on {
        ACCENT
    } else if response.hovered() {
        Color32::from_rgb(0x3a, 0x44, 0x52)
    } else {
        BORDER
    };
    ui.painter().rect_filled(face, radius, fill);
    let knob = egui::pos2(
        egui::lerp((face.min.x + radius)..=(face.max.x - radius), how),
        face.center().y,
    );
    ui.painter().circle_filled(
        knob,
        radius - 2.0,
        if *on { Color32::WHITE } else { TEXT_DIM },
    );
    let color = if *on || response.hovered() {
        TEXT
    } else {
        TEXT_DIM
    };
    ui.painter().galley(
        egui::pos2(face.max.x + gap, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A choice (one of several): inside one connected border, only the selected one has a surface.
/// When one is pressed, returns its index. `items` is (name, hover text).
pub(crate) fn segments(
    ui: &mut egui::Ui,
    items: &[(&str, &str)],
    selected: usize,
    size: f32,
) -> Option<usize> {
    let mut picked = None;
    egui::Frame::new()
        .fill(BASE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (index, (text, what)) in items.iter().enumerate() {
                    let chosen = index == selected;
                    let galley = ui.painter().layout_no_wrap(
                        (*text).to_owned(),
                        egui::FontId::proportional(size),
                        Color32::PLACEHOLDER,
                    );
                    let pad = egui::vec2(size * 0.7, size * 0.22);
                    let (rect, response) =
                        ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::click());
                    if chosen {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), HOVER);
                    }
                    let color = if chosen || response.hovered() {
                        Color32::WHITE
                    } else {
                        TEXT_DIM
                    };
                    ui.painter().galley(rect.min + pad, galley, color);
                    if response.on_hover_text(*what).clicked() {
                        picked = Some(index);
                    }
                }
            });
        });
    picked
}
