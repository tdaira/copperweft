//! The 3D preview: the board as the object that comes back from the fab
//! (DESIGN.md, "The 3D preview").
//!
//! # Whose it is
//!
//! The window's. It is a third way of looking at the same design, beside the
//! schematic and the layout, and nothing can be edited in it — so it is not a
//! [`crate::design::Page`]: a page is what the person is working on, it is
//! saved with the record of the work and told to the AI. While the preview is
//! shown the page stays the layout, and the right panel stays the layout's.
//!
//! # What is done here and what is not
//!
//! What the model is made of and how it is drawn is `copperweft-solid`'s
//! business. This file turns the mouse into camera moves, decides **when** the
//! model and the picture have to be made again, and hands the picture to egui
//! as a texture. The picture is made on the CPU, so the preview appears in
//! the pictures the tools and the tests take of the window like everything
//! else.
//!
//! # When things are made again
//!
//! - The **model** when the board has changed (the same count of edits the
//!   checks watch), or when someone else replaced the board ([`View3d::forget`]).
//! - The **picture** when the model, the camera or the size of the canvas has
//!   changed. While the camera is moving it is drawn with one sample per
//!   pixel; once it rests, it is drawn once more with the edges smoothed.

use copperweft_i18n::tr;
use copperweft_solid::{Camera, Model, Shapes, Tally};
use eframe::egui;

use crate::{App, theme};

/// Radians the board turns per point the pointer is dragged.
const TURN_PER_POINT: f64 = 0.008;

/// Behind the board. A little lighter than the layout's canvas, so that the
/// dark edge of the board and of the packages stands out from it.
pub(crate) const BACKGROUND: [u8; 3] = [0x26, 0x2c, 0x36];

/// Above this many pixels the picture is drawn at one sample per point of the
/// screen instead of per physical pixel.
const MOST_PIXELS: usize = 6_000_000;

/// What the board was when the model was built: the counts of edits.
type Stamp = (u64, u64, bool);

#[derive(Default)]
pub(crate) struct View3d {
    pub(crate) highlighted: Vec<String>,
    /// Whether the preview is shown in place of the layout's canvas.
    pub(crate) on: bool,
    pub(crate) designer: Option<Box<crate::antenna_design::Designer>>,
    pub(crate) fdtd: crate::fdtd::Panel,
    pub(crate) air_mm: Option<f64>,
    /// `None` until the first picture: the camera is fitted to the model then.
    camera: Option<Camera>,
    /// Angles (yaw, pitch) to fit the whole board at, at the next frame, and
    /// how many times closer than that to go.
    refit: Option<(f64, f64, f64)>,
    model: Option<(Stamp, Model)>,
    picture: Option<Picture>,
    /// Where the 3D models the footprints refer to are, and the ones read so
    /// far. `None` until the preview is first opened: looking for the library
    /// touches the disk, and most sessions never open the preview.
    shapes: Option<Shapes>,
}

/// The picture on the screen, and what it was drawn from.
struct Picture {
    stamp: Stamp,
    camera: Camera,
    size: [usize; 2],
    samples: usize,
    texture: egui::TextureHandle,
}

impl View3d {
    pub(crate) fn leave(&mut self) -> bool {
        if let Some(designer) = &mut self.designer {
            designer.pause();
        }
        self.fdtd.pause();
        std::mem::take(&mut self.on)
    }
    pub(crate) fn highlight(&mut self, refs: Vec<String>) {
        self.model = None;
        self.picture = None;
        self.highlighted = refs;
    }
    /// The board was replaced by someone else: the count of edits no longer
    /// says whether the model is of this board.
    pub(crate) fn forget(&mut self) {
        self.designer = None;
        self.fdtd = Default::default();
        self.highlight(Vec::new());
    }

    /// Shows the whole board again, from the angles it is being looked at from.
    pub(crate) fn fit(&mut self) {
        let (yaw, pitch) = self
            .camera
            .map_or((Camera::DEFAULT_YAW, Camera::DEFAULT_PITCH), |camera| {
                (camera.yaw, camera.pitch)
            });
        self.refit = Some((yaw, pitch, 1.0));
    }

    /// Shows the board from these angles, in degrees: `yaw` turns it about
    /// its vertical axis, `pitch` 90 is the top view and -90 the bottom.
    /// `closer` 1 has the whole board in view; 2 is twice as close.
    pub(crate) fn look_from(&mut self, yaw: f64, pitch: f64, closer: f64) {
        self.refit = Some((yaw.to_radians(), pitch.to_radians(), closer.max(0.01)));
    }

    /// Where the board is being looked at from, once a picture has been drawn.
    #[cfg(test)]
    pub(crate) fn camera(&self) -> Option<Camera> {
        self.camera
    }

    /// Says where the 3D models are, in place of looking for KiCad's on this
    /// machine. **For the tests**: a picture must not depend on what is
    /// installed where the tests run.
    #[cfg(test)]
    pub(crate) fn use_shapes(&mut self, shapes: Shapes) {
        self.shapes = Some(shapes);
        self.model = None;
        self.picture = None;
    }

    /// How the parts of the model shown were drawn, and the model references
    /// that could not be shown (the path as the footprint wrote it, and why).
    pub(crate) fn parts(&self) -> (Tally, Vec<(String, String)>) {
        self.shapes
            .as_ref()
            .map_or_else(Default::default, |shapes| {
                (
                    shapes.tally(),
                    shapes
                        .problems()
                        .iter()
                        .map(|(path, why)| (path.clone(), why.to_string()))
                        .collect(),
                )
            })
    }

    /// How many triangles the model shown has. For the tests and the tools.
    pub(crate) fn triangles(&self) -> usize {
        self.model
            .as_ref()
            .map_or(0, |(_, model)| model.triangles.len())
    }
}

impl App {
    /// Opens the 3D preview. **The design does not change.**
    pub(crate) fn show_3d(&mut self) {
        if self.view3d.on {
            return;
        }
        // The preview is of the board. Going by way of the layout page
        // carries the selection over from the schematic like any other
        // change of page
        self.go_to_page(crate::design::Page::Layout);
        // Nothing is left half-drawn on a canvas that cannot be seen
        self.editor.cancel();
        self.box_from = None;
        self.view3d.on = true;
        self.status = tr!("Page: {page}", page = tr!("3D"));
    }

    /// The canvas of the 3D preview.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "The size of the canvas in pixels: positive, and far below 2^32"
    )]
    pub(crate) fn canvas_3d(&mut self, ui: &mut egui::Ui) {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let rect = response.rect;
        self.canvas_rect = rect;
        let [r, g, b] = BACKGROUND;
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(r, g, b));

        let stamp: Stamp = (
            self.editor.edits(),
            self.extra_edits,
            self.rules.fab.jlc_density.is_some(),
        );
        if self.view3d.model.as_ref().is_some_and(|(s, _)| *s != stamp) {
            self.view3d.highlighted.clear();
        }
        if self
            .view3d
            .model
            .as_ref()
            .is_none_or(|(built, _)| *built != stamp)
        {
            // A model kept with the project is referred to by a path from the
            // project's directory, or from the one it lies in.
            let near: Vec<std::path::PathBuf> = self
                .path
                .iter()
                .flat_map(|project| [Some(project.as_path()), project.parent()])
                .flatten()
                .map(std::path::Path::to_path_buf)
                .collect();
            // Under test a picture must not depend on what is installed
            // where the tests run: no library unless the test names one.
            let shapes = self.view3d.shapes.get_or_insert_with(if cfg!(test) {
                Shapes::new
            } else {
                Shapes::installed
            });
            shapes.near(near);
            self.view3d.model = Some((
                stamp,
                copperweft_solid::build_with_options(
                    &self.board,
                    Some(shapes),
                    &self.view3d.highlighted,
                    &copperweft_fab::export::ExportOptions {
                        jlc_assembly: self.rules.fab.jlc_density.map(|_| Default::default()),
                        ..Default::default()
                    },
                ),
            ));
        }
        let view = &mut self.view3d;
        let Some((_, model)) = &view.model else {
            return;
        };
        if model.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr!("Draw the board outline on the layout page to see the board in 3D"),
                egui::FontId::proportional(14.0),
                theme::TEXT_DIM,
            );
            view.picture = None;
            return;
        }

        // The picture is drawn pixel for pixel, unless the screen is so dense
        // and the canvas so large that it would not keep up with the pointer
        let mut scale = ui.ctx().pixels_per_point();
        if (rect.width() * scale * rect.height() * scale) as usize > MOST_PIXELS {
            scale = 1.0;
        }
        let size = [
            ((rect.width() * scale).round() as usize).max(1),
            ((rect.height() * scale).round() as usize).max(1),
        ];

        let mut camera = view.camera.unwrap_or_else(|| {
            Camera::fitting(
                model,
                Camera::DEFAULT_YAW,
                Camera::DEFAULT_PITCH,
                size[0],
                size[1],
            )
        });
        if response.double_clicked() {
            view.refit = Some((camera.yaw, camera.pitch, 1.0));
        }
        if let Some((yaw, pitch, closer)) = view.refit.take() {
            camera = Camera::fitting(model, yaw, pitch, size[0], size[1]).zoomed(1.0 / closer);
        }
        // Left drag turns the board; the board follows the pointer
        if response.dragged_by(egui::PointerButton::Primary) {
            let by = response.drag_delta();
            camera = camera.orbited(
                -f64::from(by.x) * TURN_PER_POINT,
                f64::from(by.y) * TURN_PER_POINT,
            );
        }
        // Middle or right drag slides it, as on the layout page
        if response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Secondary)
        {
            let by = response.drag_delta() * scale;
            camera = camera.panned(f64::from(by.x), f64::from(by.y), size[1]);
        }
        if response.hovered() {
            let (scroll, pinch) =
                ui.input(|input| (input.smooth_scroll_delta.y, input.zoom_delta()));
            if scroll != 0.0 || pinch != 1.0 {
                camera = camera.zoomed((-f64::from(scroll) * 0.0025).exp() / f64::from(pinch));
            }
            ui.ctx().set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        view.camera = Some(camera);

        let moving = response.dragged()
            || view
                .picture
                .as_ref()
                .is_some_and(|picture| picture.camera != camera);
        let samples = if moving { 1 } else { 2 };
        let current = view.picture.as_ref().is_some_and(|picture| {
            picture.stamp == stamp
                && picture.camera == camera
                && picture.size == size
                && picture.samples >= samples
        });
        if !current {
            let image =
                copperweft_solid::render(model, &camera, size[0], size[1], samples, BACKGROUND);
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
            let texture = match view.picture.take() {
                Some(mut picture) => {
                    picture.texture.set(image, egui::TextureOptions::LINEAR);
                    picture.texture
                }
                None => ui
                    .ctx()
                    .load_texture("board_3d", image, egui::TextureOptions::LINEAR),
            };
            view.picture = Some(Picture {
                stamp,
                camera,
                size,
                samples,
                texture,
            });
            // Drawn in a hurry: come back and smooth it once nothing moves
            if samples == 1 {
                ui.ctx().request_repaint();
            }
        }
        if let Some(picture) = &view.picture {
            painter.image(
                picture.texture.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        view.fdtd
            .paint(&painter, &response, camera, size, &self.board);
        self.overlays_3d(ui, rect);
    }

    /// The views to jump to, and how to move. Laid over the picture like the
    /// layout's tool settings.
    fn overlays_3d(&mut self, ui: &mut egui::Ui, canvas: egui::Rect) {
        if canvas.width() < 200.0 || canvas.height() < 120.0 {
            return;
        }
        let room = egui::Rect::from_min_max(
            canvas.min + egui::vec2(12.0, 12.0),
            canvas.max - egui::vec2(12.0, 12.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(room)
                .layout(egui::Layout::left_to_right(egui::Align::Min)),
            |ui| {
                theme::floating().show(ui, |ui| {
                    ui.horizontal(|ui| {
if !self.view3d.highlighted.is_empty() && ui.button(tr!("Clear highlight")).clicked(){self.view3d.highlight(Vec::new());ui.ctx().request_repaint();}
                        ui.label(egui::RichText::new(tr!("3D")).strong());
                        crate::chrome::divider(ui);
                        if ui
                            .button(tr!("Top"))
                            .on_hover_text(tr!("Look at the top of the board, straight on"))
                            .clicked()
                        {
                            self.view3d.look_from(0.0, 90.0, 1.0);
                        }
                        if ui
                            .button(tr!("Bottom"))
                            .on_hover_text(tr!(
                                "Look at the bottom of the board, turned over top to bottom"
                            ))
                            .clicked()
                        {
                            self.view3d.look_from(0.0, -90.0, 1.0);
                        }
                        if ui
                            .button(tr!("Whole board"))
                            .on_hover_text(tr!(
                                "Bring the whole board back into view (F, or double-click)"
                            ))
                            .clicked()
                        {
                            self.view3d.fit();
                        }
                        crate::chrome::divider(ui);
                        // What the parts in the picture are: the models
                        // their footprints refer to, bodies guessed from the
                        // pads, or some of each
                        let (tally, _) = self.view3d.parts();
                        let note = if tally.from_files == 0 {
                            tr!("Component bodies are approximate: sized from the pads, not from the parts").to_owned()
                        } else if tally.guessed == 0 {
                            tr!("Parts are drawn from the 3D models their footprints refer to").to_owned()
                        } else {
                            tr!(
                                "{count} parts have no 3D model to show: their bodies are sized from the pads",
                                count = tally.guessed
                            )
                        };
                        theme::hint(ui, note);
                    });
                });
            },
        );

        let painter = ui.painter().with_clip_rect(canvas);
        let galley = painter.layout(
            tr!("Drag to turn the board · right-drag to move it · scroll to zoom").to_owned(),
            egui::FontId::proportional(12.0),
            theme::TEXT,
            (canvas.width() - 60.0).max(120.0),
        );
        let size = galley.size() + egui::vec2(24.0, 14.0);
        let pill = egui::Rect::from_min_size(
            egui::pos2(
                canvas.center().x - size.x / 2.0,
                canvas.max.y - 14.0 - size.y,
            ),
            size,
        );
        painter.rect(
            pill,
            egui::CornerRadius::same(8),
            theme::RAISED.gamma_multiply(0.94),
            egui::Stroke::new(1.0, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        painter.galley(pill.min + egui::vec2(12.0, 7.0), galley, theme::TEXT);
    }
}
