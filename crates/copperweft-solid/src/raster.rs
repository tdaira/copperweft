//! [`Model`] + [`Camera`] → [`Image`].
//!
//! A depth-buffered triangle rasteriser, with nothing in it that is specific
//! to boards. Why it runs on the CPU is in the crate's opening comment.
//!
//! # The decisions that matter
//!
//! - **Both sides of every triangle are drawn.** The model makes no promise
//!   about which way a triangle is wound, so nothing is culled; the depth
//!   buffer decides what is seen. The normal is turned towards the eye before
//!   lighting.
//! - **The light travels with the camera.** A board is turned over to look at
//!   its bottom; a light fixed above it would leave the bottom in the dark.
//! - **One shade per triangle.** Every surface of a board is flat, and two
//!   triangles of the same face must come out the same colour, so the shade
//!   is computed from the triangle's normal alone — not from where on the
//!   screen it is.
//! - **The rows are shared out between threads**, each owning its own band of
//!   the picture, so no two write the same pixel.

use crate::mesh::{Model, V3};

/// The vertical field of view.
const FIELD_OF_VIEW: f64 = 0.61; // 35°

/// Where the board is looked at from: on a sphere around `target`.
///
/// `yaw` 0 looks from the board's -y edge towards +y, so the board's +x is to
/// the right, as on the layout page. `pitch` is the height above the board's
/// plane: a quarter turn up is the top view, a quarter turn down the bottom
/// view. Angles in radians, lengths in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub target: V3,
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
}

impl Camera {
    /// From the front left, looking down at the board.
    pub const DEFAULT_YAW: f64 = -0.45;
    pub const DEFAULT_PITCH: f64 = 0.85;

    const NEAREST: f64 = 0.5;
    const FARTHEST: f64 = 20_000.0;

    /// A camera at the given angles that has the whole model in a picture
    /// `width` by `height`.
    pub fn fitting(model: &Model, yaw: f64, pitch: f64, width: usize, height: usize) -> Self {
        let Some((min, max)) = model.bounds() else {
            return Self {
                target: [0.0; 3],
                yaw,
                pitch,
                distance: 100.0,
            };
        };
        let target = [0, 1, 2].map(|axis| (min[axis] + max[axis]) / 2.0);
        let radius = length([0, 1, 2].map(|axis| (max[axis] - min[axis]) / 2.0)).max(0.5);
        // The narrower of the two half-angles has to take the bounding sphere.
        let aspect = ratio(width.max(1), height.max(1));
        let vertical = FIELD_OF_VIEW / 2.0;
        let horizontal = (vertical.tan() * aspect).atan();
        let half_angle = vertical.min(horizontal);
        Self {
            target,
            yaw,
            pitch,
            distance: 1.03 * radius / half_angle.sin(),
        }
        .clamped()
    }

    fn clamped(mut self) -> Self {
        let quarter = core::f64::consts::FRAC_PI_2;
        self.pitch = self.pitch.clamp(-quarter, quarter);
        self.distance = self.distance.clamp(Self::NEAREST, Self::FARTHEST);
        self
    }

    /// Turns around the target: `yaw` and `pitch` are added.
    #[must_use]
    pub fn orbited(mut self, yaw: f64, pitch: f64) -> Self {
        self.yaw = (self.yaw + yaw) % core::f64::consts::TAU;
        self.pitch += pitch;
        self.clamped()
    }

    /// Moves closer (`factor` below 1) or away.
    #[must_use]
    pub fn zoomed(mut self, factor: f64) -> Self {
        self.distance *= factor;
        self.clamped()
    }

    /// Slides sideways so that what was under the pointer stays under it after
    /// the pointer has moved `(dx, dy)` pixels (y down), in a picture `height`
    /// pixels tall.
    #[must_use]
    pub fn panned(mut self, dx: f64, dy: f64, height: usize) -> Self {
        let per_pixel = 2.0 * self.distance * (FIELD_OF_VIEW / 2.0).tan() / ratio(height.max(1), 1);
        let (right, up, _) = self.axes();
        for axis in 0..3 {
            self.target[axis] += (up[axis] * dy - right[axis] * dx) * per_pixel;
        }
        self
    }

    /// The camera's right, up and forward directions.
    fn axes(&self) -> (V3, V3, V3) {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        (
            [cos_yaw, sin_yaw, 0.0],
            [-sin_yaw * sin_pitch, cos_yaw * sin_pitch, cos_pitch],
            [-sin_yaw * cos_pitch, cos_yaw * cos_pitch, -sin_pitch],
        )
    }

    /// Where the camera is.
    pub fn eye(&self) -> V3 {
        let (_, _, forward) = self.axes();
        [0, 1, 2].map(|axis| self.target[axis] - forward[axis] * self.distance)
    }

    /// Where a point of the model falls in a picture `width` by `height`
    /// (pixels, y down). `None` if it is behind the camera.
    pub fn project(&self, point: V3, width: usize, height: usize) -> Option<[f64; 2]> {
        let lens = Lens::new(self, width, height);
        let seen = lens.to_view(point);
        (seen[2] > lens.near).then(|| {
            let [x, y, _] = lens.to_screen(seen);
            [x, y]
        })
    }
    /// Intersect the ray through a screen pixel with a horizontal model plane.
    #[must_use]
    pub fn on_plane(
        &self,
        [x, y]: [f64; 2],
        width: usize,
        height: usize,
        z: f64,
    ) -> Option<[f64; 2]> {
        let l = Lens::new(self, width, height);
        let dir = [0, 1, 2].map(|k| {
            l.forward[k]
                + (x - l.half[0]) / l.focal * l.right[k]
                + (l.half[1] - y) / l.focal * l.up[k]
        });
        if dir[2].abs() < 1e-9 {
            return None;
        }
        let t = (z - l.eye[2]) / dir[2];
        (t > l.near).then(|| [0, 1].map(|i| l.eye[i] + dir[i] * t))
    }
}

/// A picture: `width * height` pixels of red, green, blue, alpha, row by row
/// from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// The camera together with the size of the picture.
struct Lens {
    eye: V3,
    right: V3,
    up: V3,
    forward: V3,
    focal: f64,
    half: [f64; 2],
    near: f64,
}

impl Lens {
    fn new(camera: &Camera, width: usize, height: usize) -> Self {
        let (right, up, forward) = camera.axes();
        let half = [ratio(width, 2), ratio(height, 2)];
        Self {
            eye: camera.eye(),
            right,
            up,
            forward,
            focal: half[1] / (FIELD_OF_VIEW / 2.0).tan(),
            half,
            near: (camera.distance * 0.02).max(0.05),
        }
    }

    /// The point as the camera sees it: right, up, and how far ahead.
    fn to_view(&self, point: V3) -> V3 {
        let from_eye = sub(point, self.eye);
        [
            dot(from_eye, self.right),
            dot(from_eye, self.up),
            dot(from_eye, self.forward),
        ]
    }

    /// Pixel position, and 1/depth (larger is nearer; it varies linearly
    /// across the screen, which depth itself does not).
    fn to_screen(&self, seen: V3) -> V3 {
        [
            self.half[0] + seen[0] / seen[2] * self.focal,
            self.half[1] - seen[1] / seen[2] * self.focal,
            1.0 / seen[2],
        ]
    }
}

/// A triangle ready to be filled: three screen positions with 1/depth, and
/// its final colour.
struct Flat {
    corners: [V3; 3],
    color: [u8; 3],
}

/// Draws the model as the camera sees it.
///
/// `samples` is the number of samples per pixel along each axis (1 to 4):
/// with 2, four samples are averaged into each pixel, which smooths the edges
/// of tracks at four times the cost.
pub fn render(
    model: &Model,
    camera: &Camera,
    width: usize,
    height: usize,
    samples: usize,
    background: [u8; 3],
) -> Image {
    let samples = samples.clamp(1, 4);
    let (wide, tall) = (width * samples, height * samples);
    if wide == 0 || tall == 0 {
        return Image {
            width,
            height,
            rgba: Vec::new(),
        };
    }
    let flats = prepare(model, camera, wide, tall);
    let mut colors = vec![background; wide * tall];
    // 1/depth of what is in each pixel. 0 is "infinitely far": nothing yet.
    let mut depths = vec![0.0f32; wide * tall];

    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    let rows_per_band = tall.div_ceil(threads);
    std::thread::scope(|scope| {
        let bands = colors
            .chunks_mut(rows_per_band * wide)
            .zip(depths.chunks_mut(rows_per_band * wide));
        for (index, (colors, depths)) in bands.enumerate() {
            let flats = &flats;
            scope.spawn(move || fill(flats, index * rows_per_band, wide, colors, depths));
        }
    });

    let mut rgba = Vec::with_capacity(width * height * 4);
    let count = u32::try_from(samples * samples).unwrap_or(1);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 3];
            for sub_y in 0..samples {
                let row = (y * samples + sub_y) * wide + x * samples;
                for color in &colors[row..row + samples] {
                    for channel in 0..3 {
                        sum[channel] += u32::from(color[channel]);
                    }
                }
            }
            rgba.extend(sum.map(|channel| u8::try_from(channel / count).unwrap_or(u8::MAX)));
            rgba.push(u8::MAX);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

/// Projects, clips and shades every triangle.
fn prepare(model: &Model, camera: &Camera, width: usize, height: usize) -> Vec<Flat> {
    let lens = Lens::new(camera, width, height);
    // The light comes over the viewer's left shoulder; a weaker one from the
    // right keeps the sides it misses from going flat.
    let toward_eye = scale(lens.forward, -1.0);
    let key = unit(add(
        add(scale(toward_eye, 0.8), scale(lens.up, 0.5)),
        scale(lens.right, -0.3),
    ));
    let fill = unit(add(
        add(scale(toward_eye, 0.5), scale(lens.right, 0.8)),
        scale(lens.up, -0.2),
    ));
    let halfway = unit(add(key, toward_eye));

    let mut flats = Vec::with_capacity(model.triangles.len());
    for triangle in &model.triangles {
        let [a, b, c] = triangle.corners;
        let mut normal = cross(sub(b, a), sub(c, a));
        let size = length(normal);
        if size < 1e-12 {
            continue;
        }
        normal = scale(normal, 1.0 / size);
        if dot(normal, sub(lens.eye, a)) < 0.0 {
            normal = scale(normal, -1.0);
        }
        let light = 0.38 + 0.52 * dot(normal, key).max(0.0) + 0.18 * dot(normal, fill).max(0.0);
        let shine = dot(normal, halfway).max(0.0);
        let glint = if triangle.material.metal {
            0.5 * shine.powi(20)
        } else {
            0.06 * shine.powi(10)
        };
        let color = triangle
            .material
            .color
            .map(|channel| shade(f64::from(channel) * light + 255.0 * glint));

        // Cut away what is behind the near plane. A triangle becomes a
        // polygon of at most four corners.
        let seen = triangle.corners.map(|corner| lens.to_view(corner));
        let mut kept: Vec<V3> = Vec::with_capacity(4);
        for index in 0..3 {
            let (from, to) = (seen[index], seen[(index + 1) % 3]);
            let (inside, next_inside) = (from[2] >= lens.near, to[2] >= lens.near);
            if inside {
                kept.push(from);
            }
            if inside != next_inside {
                let along = (lens.near - from[2]) / (to[2] - from[2]);
                kept.push(add(from, scale(sub(to, from), along)));
            }
        }
        for index in 1..kept.len().saturating_sub(1) {
            flats.push(Flat {
                corners: [kept[0], kept[index], kept[index + 1]].map(|seen| lens.to_screen(seen)),
                color,
            });
        }
    }
    flats
}

/// Fills one band of rows: `colors` and `depths` hold the rows from
/// `first_row` on, `width` pixels each.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "Pixel indices, already clamped to the picture; and a depth, \
              which needs no more than f32 holds"
)]
fn fill(
    flats: &[Flat],
    first_row: usize,
    width: usize,
    colors: &mut [[u8; 3]],
    depths: &mut [f32],
) {
    let rows = colors.len() / width;
    let (top, bottom) = (first_row as f64, (first_row + rows) as f64);
    // A sample exactly on an edge belongs to both triangles that share it.
    // Being a hair generous means the two never leave a pinhole between them.
    const EDGE: f64 = -1e-9;
    for flat in flats {
        let [a, b, c] = flat.corners;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if !area.is_finite() || area.abs() < 1e-12 {
            continue;
        }
        let min_y = a[1].min(b[1]).min(c[1]).max(top);
        let max_y = a[1].max(b[1]).max(c[1]).min(bottom);
        let min_x = a[0].min(b[0]).min(c[0]).max(0.0);
        let max_x = a[0].max(b[0]).max(c[0]).min(width as f64);
        if min_y >= max_y || min_x >= max_x {
            continue;
        }
        // Pixel centres are at +0.5: the first centre at or after the minimum.
        let (x0, x1) = (
            (min_x - 0.5).ceil().max(0.0) as usize,
            (max_x - 0.5).floor(),
        );
        let (y0, y1) = (
            (min_y - 0.5).ceil().max(0.0) as usize,
            (max_y - 0.5).floor(),
        );
        if x1 < x0 as f64 || y1 < y0 as f64 {
            continue;
        }
        let (x1, y1) = (x1 as usize, (y1 as usize).min(first_row + rows - 1));
        // The weights of the three corners at a sample. Each changes by a
        // fixed step per pixel along a row, so where a row enters and leaves
        // the triangle is solved for instead of testing every pixel of the
        // bounding box: a long thin triangle lying diagonally has a bounding
        // box thousands of times its own area.
        let steps = [
            (b[1] - c[1]) / area,
            (c[1] - a[1]) / area,
            (a[1] - b[1]) / area,
        ];
        let first_x = x0 as f64 + 0.5;
        for y in y0..=y1 {
            let sample_y = y as f64 + 0.5;
            let start_a = ((b[0] - first_x) * (c[1] - sample_y)
                - (c[0] - first_x) * (b[1] - sample_y))
                / area;
            let start_b = ((c[0] - first_x) * (a[1] - sample_y)
                - (a[0] - first_x) * (c[1] - sample_y))
                / area;
            let starts = [start_a, start_b, 1.0 - start_a - start_b];
            // Pixels along the row, counted from x0, where all three are inside.
            let (mut enter, mut leave) = (0.0f64, (x1 - x0) as f64);
            for (start, step) in starts.into_iter().zip(steps) {
                if step > 0.0 {
                    enter = enter.max(((EDGE - start) / step).ceil());
                } else if step < 0.0 {
                    leave = leave.min(((EDGE - start) / step).floor());
                } else if start < EDGE {
                    leave = -1.0;
                }
            }
            if enter > leave {
                continue;
            }
            let row = (y - first_row) * width + x0;
            for along in (enter as usize)..=(leave as usize) {
                let weight_a = start_a + steps[0] * along as f64;
                let weight_b = start_b + steps[1] * along as f64;
                let weight_c = 1.0 - weight_a - weight_b;
                let depth = (weight_a * a[2] + weight_b * b[2] + weight_c * c[2]) as f32;
                if depth > depths[row + along] {
                    depths[row + along] = depth;
                    colors[row + along] = flat.color;
                }
            }
        }
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Clamped to 0..=255 first"
)]
fn shade(value: f64) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

/// `a / b` for two counts of pixels.
#[allow(
    clippy::cast_precision_loss,
    reason = "Picture sizes are far below 2^52"
)]
fn ratio(a: usize, b: usize) -> f64 {
    a as f64 / b as f64
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, by: f64) -> V3 {
    [a[0] * by, a[1] * by, a[2] * by]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> V3 {
    scale(a, 1.0 / length(a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Material;

    const BACKGROUND: [u8; 3] = [10, 20, 30];
    const RED: Material = Material::matt(200, 0, 0);
    const BLUE: Material = Material::matt(0, 0, 200);

    fn pixel(image: &Image, x: usize, y: usize) -> [u8; 3] {
        let at = (y * image.width + x) * 4;
        [image.rgba[at], image.rgba[at + 1], image.rgba[at + 2]]
    }

    /// A square sheet of side `2 * half` at height `z`.
    fn sheet(model: &mut Model, half: f64, z: f64, material: Material) {
        model.quad(
            [
                [-half, -half, z],
                [half, -half, z],
                [half, half, z],
                [-half, half, z],
            ],
            material,
        );
    }

    fn top_view(model: &Model, size: usize) -> Camera {
        Camera::fitting(model, 0.0, core::f64::consts::FRAC_PI_2, size, size)
    }

    #[test]
    fn the_model_is_in_the_middle_and_the_background_around_it() {
        let mut model = Model::default();
        sheet(&mut model, 5.0, 0.0, RED);
        let image = render(&model, &top_view(&model, 200), 200, 200, 1, BACKGROUND);
        assert_eq!((image.width, image.height), (200, 200));
        assert_eq!(image.rgba.len(), 200 * 200 * 4);
        let middle = pixel(&image, 100, 100);
        assert!(middle[0] > 100 && middle[2] < 40, "{middle:?}");
        assert_eq!(pixel(&image, 2, 2), BACKGROUND);
        // One flat face is one colour, across the diagonal it was split along.
        assert_eq!(pixel(&image, 80, 120), pixel(&image, 120, 80));
    }

    #[test]
    fn the_nearer_surface_hides_the_farther_one_from_either_side() {
        let mut model = Model::default();
        sheet(&mut model, 5.0, 0.0, RED);
        sheet(&mut model, 5.0, 1.0, BLUE);
        let from_above = render(&model, &top_view(&model, 100), 100, 100, 1, BACKGROUND);
        assert!(pixel(&from_above, 50, 50)[2] > 100);
        let below = Camera::fitting(&model, 0.0, -core::f64::consts::FRAC_PI_2, 100, 100);
        let from_below = render(&model, &below, 100, 100, 1, BACKGROUND);
        assert!(pixel(&from_below, 50, 50)[0] > 100);
    }

    /// Seen from the top, +x is to the right and +y is up, as on the layout
    /// page; seen from the bottom the board is turned over about its x axis.
    #[test]
    fn the_top_view_has_x_to_the_right_and_y_up() {
        let model = Model::default();
        let top = Camera {
            target: [0.0; 3],
            yaw: 0.0,
            pitch: core::f64::consts::FRAC_PI_2,
            distance: 50.0,
        };
        let middle = top.project([0.0, 0.0, 0.0], 100, 100).unwrap();
        let right = top.project([1.0, 0.0, 0.0], 100, 100).unwrap();
        let up = top.project([0.0, 1.0, 0.0], 100, 100).unwrap();
        assert!((middle[0] - 50.0).abs() < 1e-9 && (middle[1] - 50.0).abs() < 1e-9);
        assert!(right[0] > middle[0] && (right[1] - middle[1]).abs() < 1e-9);
        assert!(up[1] < middle[1] && (up[0] - middle[0]).abs() < 1e-9);

        let bottom = Camera {
            pitch: -core::f64::consts::FRAC_PI_2,
            ..top
        };
        let right = bottom.project([1.0, 0.0, 0.0], 100, 100).unwrap();
        let up = bottom.project([0.0, 1.0, 0.0], 100, 100).unwrap();
        assert!(right[0] > 50.0 && up[1] > 50.0);
        assert!(model.is_empty());
    }

    #[test]
    fn a_fitted_camera_has_the_whole_model_in_the_picture() {
        let mut model = Model::default();
        model.block(
            [[-20.0, -3.0], [20.0, -3.0], [20.0, 3.0], [-20.0, 3.0]],
            0.0,
            8.0,
            RED,
        );
        for (width, height) in [(300, 200), (200, 300), (640, 100)] {
            for (yaw, pitch) in [(0.0, 1.5), (-0.45, 0.85), (2.0, -0.4), (1.0, 0.0)] {
                let camera = Camera::fitting(&model, yaw, pitch, width, height);
                for triangle in &model.triangles {
                    for corner in triangle.corners {
                        let [x, y] = camera.project(corner, width, height).unwrap();
                        assert!(
                            (0.0..=ratio(width, 1)).contains(&x)
                                && (0.0..=ratio(height, 1)).contains(&y),
                            "({x}, {y}) is outside {width} x {height}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn panning_keeps_the_point_under_the_pointer() {
        let camera = Camera {
            target: [0.0; 3],
            yaw: 0.3,
            pitch: 0.9,
            distance: 80.0,
        };
        let before = camera.project([0.0; 3], 400, 300).unwrap();
        let after = camera
            .panned(25.0, -10.0, 300)
            .project([0.0; 3], 400, 300)
            .unwrap();
        assert!((after[0] - before[0] - 25.0).abs() < 1e-6);
        assert!((after[1] - before[1] + 10.0).abs() < 1e-6);
    }

    #[test]
    fn the_camera_cannot_be_turned_past_straight_up_or_down() {
        let camera = Camera {
            target: [0.0; 3],
            yaw: 0.0,
            pitch: 1.0,
            distance: 80.0,
        };
        assert_eq!(camera.orbited(0.0, 5.0).pitch, core::f64::consts::FRAC_PI_2);
        assert_eq!(
            camera.orbited(0.0, -5.0).pitch,
            -core::f64::consts::FRAC_PI_2
        );
    }

    /// With the camera inside the model, what is behind it is cut away and
    /// nothing is drawn from coordinates that are not numbers.
    #[test]
    fn a_surface_that_passes_behind_the_camera_is_clipped() {
        let mut model = Model::default();
        sheet(&mut model, 500.0, 0.0, RED);
        let camera = Camera {
            target: [0.0, 0.0, 0.0],
            yaw: 0.0,
            pitch: 0.2,
            distance: 10.0,
        };
        let image = render(&model, &camera, 120, 80, 1, BACKGROUND);
        // The ground fills the lower part of the picture; the sky is above the horizon.
        assert!(pixel(&image, 60, 70)[0] > 60);
        assert_eq!(pixel(&image, 60, 2), BACKGROUND);
    }

    #[test]
    fn more_samples_soften_an_edge_and_keep_the_size() {
        let mut model = Model::default();
        sheet(&mut model, 5.0, 0.0, RED);
        let camera = Camera::fitting(&model, 0.4, 1.0, 120, 120);
        let rough = render(&model, &camera, 120, 120, 1, BACKGROUND);
        let smooth = render(&model, &camera, 120, 120, 3, BACKGROUND);
        assert_eq!(smooth.rgba.len(), rough.rgba.len());
        let shades = |image: &Image| {
            let mut seen: Vec<[u8; 3]> = (0..120 * 120)
                .map(|index| pixel(image, index % 120, index / 120))
                .collect();
            seen.sort_unstable();
            seen.dedup();
            seen.len()
        };
        assert_eq!(shades(&rough), 2);
        assert!(shades(&smooth) > 2);
    }
}
