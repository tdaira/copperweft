//! Passes a [`Scene`] to egui's painter.
//!
//! **No decisions are made here.** What is drawn, in what order and in what
//! colour is decided by `copperweft-render`. This file only converts.
use copperweft_view::Screen;

use copperweft_render::{Color, Scene, Shape};
use eframe::egui;

pub(crate) fn to_egui(color: Color) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

pub(crate) fn paint(painter: &egui::Painter, origin: egui::Pos2, scene: &Scene) {
    let at = |point: &Screen| egui::pos2(origin.x + narrow(point.x), origin.y + narrow(point.y));
    // **A polyline with repeated points has the duplicates removed before it is passed on.**
    //
    // A segment of length 0 has no direction, so egui divides by 0 when it builds
    // the corner and produces a triangle whose coordinates are not numbers. The GPU
    // silently drops it (part of the line goes missing), but when the screen was
    // captured as a picture the whole board was painted over (found by opening a
    // real project).
    let distinct = |points: &[Screen], closed: bool| -> Vec<egui::Pos2> {
        let mut out: Vec<egui::Pos2> = Vec::with_capacity(points.len());
        for point in points {
            let next = at(point);
            if out.last().is_none_or(|last| last.distance_sq(next) > 1e-6) {
                out.push(next);
            }
        }
        // In a closed line the last and the first point are neighbours too.
        while closed
            && out.len() > 1
            && out
                .first()
                .zip(out.last())
                .is_some_and(|(first, last)| first.distance_sq(*last) <= 1e-6)
        {
            out.pop();
        }
        out
    };
    for item in &scene.items {
        let color = to_egui(item.color);
        match &item.shape {
            Shape::Stroke { points, width_px } => {
                let width = narrow(*width_px);
                let line = distinct(points, false);
                if line.len() >= 2 {
                    painter.add(egui::Shape::line(line, egui::Stroke::new(width, color)));
                }
                // **Fill the bends and the ends with circles.**
                //
                // A thick line is a chain of one rectangle per segment, which
                // leaves a wedge-shaped gap on the outside of each corner (it
                // was pointed out that it really does look that way).
                // Real copper joins with round ends (`CapStyle::Round`), so the
                // drawing matches that.
                //
                // It cannot be seen while the line is thin, so add them only when it is thick.
                if width > 2.0 {
                    for point in points {
                        painter.circle_filled(at(point), width / 2.0, color);
                    }
                }
            }
            Shape::Line { points, closed } => {
                let points = distinct(points, *closed);
                if points.len() < 2 {
                    continue;
                }
                let stroke = egui::Stroke::new(1.0, color);
                // Closing 2 points gives a line that goes out and comes back, and the corner has no defined direction.
                if *closed && points.len() >= 3 {
                    painter.add(egui::Shape::closed_line(points, stroke));
                } else {
                    painter.add(egui::Shape::line(points, stroke));
                }
            }
            Shape::Fill { triangles } => {
                // **Fill with triangles.** egui can only fill convex shapes, so
                // passing a concave zone as its contour would cover the tracks.
                let mut mesh = egui::Mesh::default();
                for triangle in triangles {
                    let base = u32::try_from(mesh.vertices.len()).unwrap_or(0);
                    for corner in triangle {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: at(corner),
                            uv: egui::epaint::WHITE_UV,
                            color,
                        });
                    }
                    mesh.indices.extend([base, base + 1, base + 2]);
                }
                if !mesh.is_empty() {
                    painter.add(egui::Shape::mesh(mesh));
                }
            }
            Shape::Disc {
                at: center,
                radius_px,
            } => {
                painter.circle_filled(at(center), narrow(*radius_px), color);
            }
        }
    }
}

/// A screen value as egui's f32. **A difference of 1px or less does not show in the drawing.**
#[allow(
    clippy::cast_possible_truncation,
    reason = "Screen coordinates. A difference of 1px or less does not show in the drawing"
)]
pub(crate) fn narrow(value: f64) -> f32 {
    value as f32
}

/// A holder to bind checkboxes to.
pub(crate) struct SnapToggles {
    pub(crate) pads: bool,
    pub(crate) tracks: bool,
    pub(crate) vias: bool,
    pub(crate) grid: bool,
}

impl SnapToggles {
    pub(crate) fn read(settings: &copperweft_view::SnapSettings) -> Self {
        Self {
            pads: settings.to_pads,
            tracks: settings.to_tracks,
            vias: settings.to_vias,
            grid: settings.to_grid,
        }
    }

    pub(crate) fn apply(&self, settings: &mut copperweft_view::SnapSettings) {
        settings.to_pads = self.pads;
        settings.to_tracks = self.tracks;
        settings.to_vias = self.vias;
        settings.to_grid = self.grid;
    }
}
