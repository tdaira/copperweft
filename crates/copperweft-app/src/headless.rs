//! Builds the screen without opening a window, and turns it into a picture.
//!
//! egui only turns input into a list of triangles, so by filling those ourselves
//! neither a window nor a GPU is needed. It is used in 2 places:
//!
//! - **Producing a picture from a tool (command).** The AI checks the schematic and
//!   the board by "looking" at them. From a report of numbers alone it cannot notice
//!   overlapping text or a track that takes a detour. It is given the same picture a
//!   person sees in the window
//! - **Tests.** They drive the program with raw input and check the screen each time (`tests/shot.rs`)

use std::collections::HashMap;

use eframe::App as _;
use eframe::egui;

use crate::App;

/// A stand-in for the window. Takes input, and can turn the last frame into a picture.
pub(crate) struct Window {
    pub(crate) ctx: egui::Context,
    pub(crate) size: egui::Vec2,
    pub(crate) textures: HashMap<egui::TextureId, (usize, usize, Vec<egui::Color32>)>,
    pub(crate) shapes: Vec<egui::epaint::ClippedShape>,
    pub(crate) pixels_per_point: f32,
    /// The current pointer position. **Used only when a test feeds input** (`tests/shot.rs`).
    #[cfg_attr(not(test), expect(dead_code, reason = "Only tests feed input"))]
    pub(crate) pointer: egui::Pos2,
}

impl Window {
    pub(crate) fn new(width: f32, height: f32) -> Self {
        let ctx = egui::Context::default();
        crate::lang::install_fonts(&ctx, copperweft_i18n::language());
        crate::theme::apply(&ctx);
        Self {
            ctx,
            size: egui::vec2(width, height),
            textures: HashMap::new(),
            shapes: Vec::new(),
            pixels_per_point: 1.0,
            pointer: egui::pos2(0.0, 0.0),
        }
    }

    /// Runs 1 frame in the same order as the window.
    pub(crate) fn frame(&mut self, app: &mut App, events: Vec<egui::Event>) {
        self.input_frame(app, events, Vec::new());
    }

    pub(crate) fn input_frame(
        &mut self,
        app: &mut App,
        events: Vec<egui::Event>,
        dropped_files: Vec<egui::DroppedFile>,
    ) {
        let input = egui::RawInput {
            dropped_files,
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), self.size)),
            events,
            time: Some(self.ctx.input(|i| i.time) + 1.0 / 60.0),
            ..Default::default()
        };
        let out = self.ctx.run_ui(input, |ui| {
            let mut shell = eframe::Frame::_new_kittest();
            app.ui(ui, &mut shell);
        });
        for (id, delta) in out.textures_delta.set {
            let egui::ImageData::Color(image) = &delta.image;
            let [w, h] = image.size;
            match delta.pos {
                None => {
                    self.textures.insert(id, (w, h, image.pixels.clone()));
                }
                Some([x0, y0]) => {
                    if let Some((tw, _, pixels)) = self.textures.get_mut(&id) {
                        for y in 0..h {
                            for x in 0..w {
                                pixels[(y0 + y) * *tw + x0 + x] = image.pixels[y * w + x];
                            }
                        }
                    }
                }
            }
        }
        self.shapes = out.shapes;
        self.pixels_per_point = out.pixels_per_point;
    }

    /// Runs frames that do nothing (lets opening animations and things that appear late settle).
    pub(crate) fn settle(&mut self, app: &mut App) {
        for _ in 0..12 {
            self.frame(app, Vec::new());
        }
    }

    /// Fills the triangles. Like egui, blends in gamma space with premultiplied alpha.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "Pixel indices and colours. The range has already been clamped"
    )]
    pub(crate) fn rasterize(&self) -> (usize, usize, Vec<u8>) {
        let w = self.size.x as usize;
        let h = self.size.y as usize;
        let mut buffer = vec![[0.0f32; 3]; w * h];
        let mut broken = 0usize;
        let primitives = self
            .ctx
            .tessellate(self.shapes.clone(), self.pixels_per_point);
        for clipped in &primitives {
            let egui::epaint::Primitive::Mesh(mesh) = &clipped.primitive else {
                continue;
            };
            let texture = self.textures.get(&mesh.texture_id);
            let clip = clipped.clip_rect;
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [
                    mesh.vertices[triangle[0] as usize],
                    mesh.vertices[triangle[1] as usize],
                    mesh.vertices[triangle[2] as usize],
                ];
                let area = (b.pos.x - a.pos.x) * (c.pos.y - a.pos.y)
                    - (b.pos.y - a.pos.y) * (c.pos.x - a.pos.x);
                // A triangle whose coordinates are not numbers is not drawn (the GPU drops it too). Count them and report.
                if !area.is_finite() {
                    broken += 1;
                    continue;
                }
                if area.abs() < 1e-6 {
                    continue;
                }
                let min_x = a.pos.x.min(b.pos.x).min(c.pos.x).max(clip.min.x).max(0.0);
                let max_x = a
                    .pos
                    .x
                    .max(b.pos.x)
                    .max(c.pos.x)
                    .min(clip.max.x)
                    .min(w as f32);
                let min_y = a.pos.y.min(b.pos.y).min(c.pos.y).max(clip.min.y).max(0.0);
                let max_y = a
                    .pos
                    .y
                    .max(b.pos.y)
                    .max(c.pos.y)
                    .min(clip.max.y)
                    .min(h as f32);
                if min_x >= max_x || min_y >= max_y {
                    continue;
                }
                for y in (min_y.floor() as usize)..(max_y.ceil() as usize).min(h) {
                    for x in (min_x.floor() as usize)..(max_x.ceil() as usize).min(w) {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        if px < clip.min.x || px > clip.max.x || py < clip.min.y || py > clip.max.y
                        {
                            continue;
                        }
                        let w0 = ((b.pos.x - px) * (c.pos.y - py)
                            - (b.pos.y - py) * (c.pos.x - px))
                            / area;
                        let w1 = ((c.pos.x - px) * (a.pos.y - py)
                            - (c.pos.y - py) * (a.pos.x - px))
                            / area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let mix = |f: fn(&egui::epaint::Vertex) -> f32| {
                            f(&a) * w0 + f(&b) * w1 + f(&c) * w2
                        };
                        let mut rgba = [
                            mix(|v| f32::from(v.color.r())),
                            mix(|v| f32::from(v.color.g())),
                            mix(|v| f32::from(v.color.b())),
                            mix(|v| f32::from(v.color.a())),
                        ];
                        if let Some((tw, th, pixels)) = texture {
                            let u = mix(|v| v.uv.x) * *tw as f32;
                            let v = mix(|v| v.uv.y) * *th as f32;
                            let tx = (u as usize).min(tw - 1);
                            let ty = (v as usize).min(th - 1);
                            let texel = pixels[ty * tw + tx];
                            rgba[0] *= f32::from(texel.r()) / 255.0;
                            rgba[1] *= f32::from(texel.g()) / 255.0;
                            rgba[2] *= f32::from(texel.b()) / 255.0;
                            rgba[3] *= f32::from(texel.a()) / 255.0;
                        }
                        let under = 1.0 - rgba[3] / 255.0;
                        let pixel = &mut buffer[y * w + x];
                        for channel in 0..3 {
                            pixel[channel] = rgba[channel] + pixel[channel] * under;
                        }
                    }
                }
            }
        }
        if broken > 0 {
            eprintln!("  !! {broken} triangles have coordinates that are not numbers");
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        for pixel in buffer {
            for channel in pixel {
                rgb.push(channel.clamp(0.0, 255.0) as u8);
            }
        }
        (w, h, rgb)
    }
}

/// A 24-bit BMP. Written by hand **so as not to add a dependency** (uncompressed is enough).
#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "The screen size fits in 32 bits"
)]
pub(crate) fn bmp(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size);
    out.extend(b"BM");
    out.extend((size as u32).to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend((w as i32).to_le_bytes());
    out.extend((h as i32).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend([0u8; 24]);
    for y in (0..h).rev() {
        for x in 0..w {
            let at = (y * w + x) * 3;
            out.extend([rgb[at + 2], rgb[at + 1], rgb[at]]);
        }
        out.resize(out.len() + row - w * 3, 0);
    }
    out
}

/// PNG (uncompressed deflate). Written by hand **so as not to add a dependency**.
///
/// There is no compression: a tool only produces one picture at a time, and what
/// matters is that the format can be read, not its size.
#[allow(
    clippy::cast_possible_truncation,
    reason = "The screen size and the chunk length fit in 32 bits"
)]
pub(crate) fn png(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = Vec::with_capacity(4 + data.len());
        body.extend(kind);
        body.extend(data);
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    // Each scanline starts with filter number 0 (none)
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in rgb.chunks(w * 3) {
        raw.push(0);
        raw.extend(row);
    }
    // zlib: header + uncompressed blocks (at most 65535 bytes each) + adler32
    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65_535).peekable();
    while let Some(block) = blocks.next() {
        zlib.push(u8::from(blocks.peek().is_none()));
        zlib.extend((block.len() as u16).to_le_bytes());
        zlib.extend((!(block.len() as u16)).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend(((b << 16) | a).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut header = Vec::with_capacity(13);
    header.extend((w as u32).to_be_bytes());
    header.extend((h as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8-bit, RGB
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    /// The PNG signature and the order of the chunks are right (what a reader checks first).
    #[test]
    fn a_png_starts_with_the_signature_and_ends_with_iend() {
        let bytes = super::png(2, 1, &[255, 0, 0, 0, 255, 0]);
        assert_eq!(
            &bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        );
        assert_eq!(&bytes[12..16], b"IHDR");
        assert_eq!(&bytes[bytes.len() - 8..bytes.len() - 4], b"IEND");
        // The CRC of IEND is a fixed value
        assert_eq!(&bytes[bytes.len() - 4..], &[0xae, 0x42, 0x60, 0x82]);
    }
}
