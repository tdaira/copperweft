//! The pictures for tools and buttons. **Drawn with lines.**
//!
//! Bundling emoji or an icon font brings the glyphs' licence with it, and
//! relying on the operating system's glyphs makes the picture differ from
//! machine to machine (a missing glyph shows as an empty box).
//! A few lines drawn in a 16×16 box give the same picture on every machine.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Select,
    Route,
    Zone,
    Outline,
    Keepout,
    Undo,
    Redo,
    File,
    Save,
    Export,
    Fit,
    Plus,
    Minus,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Rotate,
    Flip,
    Trash,
    Help,
}

/// An arc as a polyline. Angles are in degrees; 3 o'clock is 0°, and down the screen is positive.
fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let steps = 14u8;
    (0..=steps)
        .map(|step| {
            let t = from + (to - from) * f32::from(step) / f32::from(steps);
            let (sin, cos) = t.to_radians().sin_cos();
            (cx + r * cos, cy + r * sin)
        })
        .collect()
}

/// Draws the picture inside `rect`.
pub(crate) fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let scale = rect.width().min(rect.height()) / 16.0;
    let origin = rect.center() - egui::vec2(8.0, 8.0) * scale;
    let at = |(x, y): (f32, f32)| -> Pos2 { origin + egui::vec2(x, y) * scale };
    let stroke = Stroke::new(1.5 * scale.max(0.9), color);
    let open = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().copied().map(at).collect(),
            stroke,
        ));
    };
    let closed = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::closed_line(
            points.iter().copied().map(at).collect(),
            stroke,
        ));
    };
    let ring = |x: f32, y: f32, r: f32| {
        painter.circle_stroke(at((x, y)), r * scale, stroke);
    };
    let dot = |x: f32, y: f32, r: f32| {
        painter.circle_filled(at((x, y)), r * scale, color);
    };

    match icon {
        Icon::Select => {
            let arrow = [
                (3.5, 2.0),
                (3.5, 12.6),
                (6.3, 10.2),
                (8.2, 14.2),
                (10.0, 13.3),
                (8.1, 9.5),
                (11.8, 9.5),
            ];
            painter.add(egui::Shape::convex_polygon(
                arrow.iter().copied().map(at).collect(),
                color.gamma_multiply(0.25),
                Stroke::NONE,
            ));
            closed(&arrow);
        }
        Icon::Route => {
            open(&[(4.6, 12.5), (7.5, 12.5), (12.0, 8.0), (12.0, 5.2)]);
            ring(3.2, 12.5, 1.7);
            ring(12.0, 3.5, 1.7);
        }
        Icon::Zone => {
            let shape = [
                (2.5, 4.5),
                (9.5, 2.5),
                (13.5, 7.0),
                (11.0, 13.0),
                (4.0, 12.5),
            ];
            painter.add(egui::Shape::convex_polygon(
                shape.iter().copied().map(at).collect(),
                color.gamma_multiply(0.28),
                Stroke::NONE,
            ));
            closed(&shape);
        }
        Icon::Outline => {
            closed(&[(2.5, 3.5), (13.5, 3.5), (13.5, 12.5), (2.5, 12.5)]);
            for (x, y) in [(2.5, 3.5), (13.5, 3.5), (13.5, 12.5), (2.5, 12.5)] {
                dot(x, y, 1.5);
            }
        }
        Icon::Keepout => {
            ring(8.0, 8.0, 5.6);
            open(&[(4.1, 4.1), (11.9, 11.9)]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = |points: Vec<(f32, f32)>| -> Vec<(f32, f32)> {
                if icon == Icon::Redo {
                    points.into_iter().map(|(x, y)| (16.0 - x, y)).collect()
                } else {
                    points
                }
            };
            let mut path = vec![(3.5, 6.0), (9.5, 6.0)];
            path.extend(arc(9.5, 9.25, 3.25, -90.0, 90.0));
            path.push((6.0, 12.5));
            open(&flip(path));
            open(&flip(vec![(6.2, 3.2), (3.4, 6.0), (6.2, 8.8)]));
        }
        Icon::File => {
            closed(&[(3., 1.5), (9., 1.5), (13., 5.5), (13., 14.5), (3., 14.5)]);
            open(&[(9., 1.5), (9., 5.5), (13., 5.5)]);
            open(&[(5.5, 8.5), (10.5, 8.5)]);
            open(&[(5.5, 11.), (9., 11.)]);
        }
        Icon::Save => {
            closed(&[
                (3.0, 3.0),
                (11.0, 3.0),
                (13.0, 5.0),
                (13.0, 13.0),
                (3.0, 13.0),
            ]);
            open(&[(5.5, 3.0), (5.5, 6.0), (10.0, 6.0), (10.0, 3.0)]);
            open(&[(5.5, 13.0), (5.5, 9.5), (10.5, 9.5), (10.5, 13.0)]);
        }
        Icon::Export => {
            open(&[(8.0, 2.5), (8.0, 10.0)]);
            open(&[(5.0, 5.5), (8.0, 2.5), (11.0, 5.5)]);
            open(&[(3.0, 9.5), (3.0, 13.0), (13.0, 13.0), (13.0, 9.5)]);
        }
        Icon::Fit => {
            open(&[(2.5, 6.0), (2.5, 2.5), (6.0, 2.5)]);
            open(&[(10.0, 2.5), (13.5, 2.5), (13.5, 6.0)]);
            open(&[(13.5, 10.0), (13.5, 13.5), (10.0, 13.5)]);
            open(&[(6.0, 13.5), (2.5, 13.5), (2.5, 10.0)]);
            dot(8.0, 8.0, 1.4);
        }
        Icon::Plus => {
            open(&[(3.5, 8.0), (12.5, 8.0)]);
            open(&[(8.0, 3.5), (8.0, 12.5)]);
        }
        Icon::Minus => open(&[(3.5, 8.0), (12.5, 8.0)]),
        Icon::Eye | Icon::EyeOff => {
            let mut lid = arc(8.0, 11.2, 7.2, -153.0, -27.0);
            lid.extend(arc(8.0, 4.8, 7.2, 27.0, 153.0));
            closed(&lid);
            ring(8.0, 8.0, 2.0);
            if icon == Icon::EyeOff {
                open(&[(3.0, 13.0), (13.0, 3.0)]);
            }
        }
        Icon::Lock | Icon::Unlock => {
            closed(&[(4.0, 7.5), (12.0, 7.5), (12.0, 13.5), (4.0, 13.5)]);
            let mut shackle = vec![(5.2, 7.5)];
            let end = if icon == Icon::Lock { 0.0 } else { -40.0 };
            shackle.extend(arc(8.0, 5.6, 2.8, -180.0, end));
            if icon == Icon::Lock {
                shackle.push((10.8, 7.5));
            }
            open(&shackle);
        }
        Icon::Rotate => {
            open(&arc(8.0, 8.0, 5.0, -40.0, 250.0));
            open(&[(8.6, 2.2), (11.9, 4.6), (8.9, 7.0)]);
        }
        Icon::Flip => {
            for y in [2.0, 6.0, 10.0] {
                open(&[(8.0, y), (8.0, y + 2.5)]);
            }
            closed(&[(5.8, 4.0), (2.0, 12.0), (5.8, 12.0)]);
            closed(&[(10.2, 4.0), (14.0, 12.0), (10.2, 12.0)]);
        }
        Icon::Trash => {
            open(&[(3.0, 4.5), (13.0, 4.5)]);
            open(&[(6.0, 4.5), (6.5, 2.8), (9.5, 2.8), (10.0, 4.5)]);
            open(&[(4.2, 4.5), (5.0, 13.5), (11.0, 13.5), (11.8, 4.5)]);
        }
        Icon::Help => {
            ring(8.0, 8.0, 5.8);
            let mut hook = arc(8.0, 6.6, 1.9, -180.0, 60.0);
            hook.push((8.0, 9.6));
            open(&hook);
            dot(8.0, 11.6, 0.9);
        }
    }
}

/// A button that is only a picture. When `selected`, it gets a surface in the accent colour.
pub(crate) fn button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), sense);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let (fill, color) = if !enabled {
        (Color32::TRANSPARENT, theme::TEXT_DIM.gamma_multiply(0.45))
    } else if selected {
        (theme::ACCENT, Color32::WHITE)
    } else if response.is_pointer_button_down_on() {
        (theme::ACCENT_SOFT, Color32::WHITE)
    } else if response.hovered() {
        (theme::HOVER, Color32::WHITE)
    } else {
        (Color32::TRANSPARENT, theme::TEXT)
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), fill);
    let inner = Rect::from_center_size(
        rect.center(),
        egui::vec2(16.0, 16.0) * (size / 30.0).max(1.0),
    );
    paint(ui.painter(), inner, icon, color);
    response
}
