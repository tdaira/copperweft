//! Going between world coordinates (nanometres) and screen coordinates (pixels).
//!
//! # Why the scale is held as a rational number
//!
//! The world is integer nanometres. With the scale held in floating point,
//! merely "taking a point picked on the screen back to the world and out to
//! the screen again" shifts the coordinates. It surfaces as the person
//! clicking the same place twice and getting two different points.
//!
//! The scale is held as an integer: **how many nanometres per screen pixel**
//! (`nm_per_px`). Zooming goes in steps (about 1.25× per step), so continuous
//! values are not needed.

use copperweft_geom::{Aabb, Point};
use copperweft_units::Nm;

/// A position on the screen. The origin is the top left and +y is down (the screen convention).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub x: f64,
    pub y: f64,
}

impl Screen {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// The size of the screen (pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

impl Viewport {
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// A real number on the screen → integer nanometres in the world. **This is the only place that rounds.**
///
/// With `as i64` scattered around, truncation and rounding get mixed and the
/// "places that are 1 nm off" spread out. In a CAD those add up to a mismatch.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the rounding is decided in this one place"
)]
fn to_nm(value: f64) -> Nm {
    Nm::new(value.round() as i64)
}

/// An integer in the world → a real number on the screen.
///
/// The screen does not tell apart differences finer than 1 px, so the f64
/// mantissa (52 bits) is enough. Even once around the Earth is 4×10^16 nm.
#[allow(
    clippy::cast_precision_loss,
    reason = "the screen does not tell apart less than 1 px. The range of nm fits in the f64 mantissa"
)]
fn as_f64(value: i64) -> f64 {
    value as f64
}

/// Where the view is looking and at what scale.
///
/// `center` lands at the centre of the screen. `y` is + upwards in the world and + downwards on the screen, so it is flipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Camera {
    center: Point,
    /// Nanometres per pixel. Smaller is more zoomed in.
    nm_per_px: i64,
}

/// Fully zoomed in. Going finer than 1 px = 1 nm is pointless.
const CLOSEST: i64 = 1;
/// Leave room to fit multiple schematic pages on a small display.
const FARTHEST: i64 = 10_000_000;

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: Point::new(Nm::ZERO, Nm::ZERO),
            // 1 px = 10 µm. A 100 mm board is 10000 px.
            nm_per_px: 10_000,
        }
    }
}

impl Camera {
    pub fn new(center: Point, nm_per_px: i64) -> Self {
        Self {
            center,
            nm_per_px: nm_per_px.clamp(CLOSEST, FARTHEST),
        }
    }

    pub fn center(&self) -> Point {
        self.center
    }

    pub fn nm_per_px(&self) -> i64 {
        self.nm_per_px
    }

    /// How many nm in the world one screen pixel is. Used as the tolerance of hit testing.
    pub fn tolerance(&self, pixels: f64) -> Nm {
        to_nm(pixels * as_f64(self.nm_per_px))
    }

    /// World → screen.
    pub fn to_screen(&self, at: Point, view: Viewport) -> Screen {
        let scale = as_f64(self.nm_per_px);
        Screen::new(
            view.width / 2.0 + as_f64((at.x - self.center.x).as_nm()) / scale,
            // **Screen y points down.** Forget to match this and the board is drawn upside down.
            view.height / 2.0 - as_f64((at.y - self.center.y).as_nm()) / scale,
        )
    }

    /// Screen → world.
    pub fn to_world(&self, at: Screen, view: Viewport) -> Point {
        let scale = as_f64(self.nm_per_px);
        let dx = (at.x - view.width / 2.0) * scale;
        let dy = (at.y - view.height / 2.0) * scale;
        Point::new(self.center.x + to_nm(dx), self.center.y - to_nm(dy))
    }

    /// Grab the screen and move it.
    pub fn panned(&self, dx_px: f64, dy_px: f64) -> Self {
        let scale = as_f64(self.nm_per_px);
        Self {
            center: Point::new(
                self.center.x - to_nm(dx_px * scale),
                self.center.y + to_nm(dy_px * scale),
            ),
            nm_per_px: self.nm_per_px,
        }
    }

    /// Zoom. **The world coordinate under the cursor does not move.**
    ///
    /// Without this, what the person wants to see runs off the screen with every zoom in.
    pub fn zoomed(&self, steps: i32, at: Screen, view: Viewport) -> Self {
        let anchor = self.to_world(at, view);
        let mut scale = self.nm_per_px;
        for _ in 0..steps.abs() {
            scale = if steps > 0 {
                // Zoom out: 1.25× per step. Without rounding up it stops moving at 1.
                (scale * 5).div_euclid(4).max(scale + 1)
            } else {
                (scale * 4).div_euclid(5).min(scale - 1).max(CLOSEST)
            };
            scale = scale.clamp(CLOSEST, FARTHEST);
            if scale == CLOSEST || scale == FARTHEST {
                break;
            }
        }
        // Shift the centre so that `anchor` lands at the same screen position after zooming
        let moved = Self {
            center: self.center,
            nm_per_px: scale,
        };
        let after = moved.to_world(at, view);
        Self {
            center: Point::new(
                moved.center.x + (anchor.x - after.x),
                moved.center.y + (anchor.y - after.y),
            ),
            nm_per_px: scale,
        }
    }

    /// The position and scale at which an area fits on the screen.
    ///
    /// Leaves a small margin. With an exact fit, the edge of the board coincides with the edge of the screen and cannot be seen.
    pub fn fitting(area: Aabb, view: Viewport) -> Self {
        if area == Aabb::EMPTY || view.width <= 0.0 || view.height <= 0.0 {
            return Self::default();
        }
        let center = Point::new(
            (area.min().x + area.max().x) / 2,
            (area.min().y + area.max().y) / 2,
        );
        let need_x = as_f64(area.width().as_nm()) / view.width;
        let need_y = as_f64(area.height().as_nm()) / view.height;
        // A 10% margin
        let scale = to_nm((need_x.max(need_y) * 1.1).ceil()).as_nm();
        Self::new(center, scale.max(CLOSEST))
    }

    /// The area of the world visible now. Used to narrow down what to draw.
    pub fn visible(&self, view: Viewport) -> Aabb {
        let top_left = self.to_world(Screen::new(0.0, 0.0), view);
        let bottom_right = self.to_world(Screen::new(view.width, view.height), view);
        Aabb::from_corners(
            Point::new(
                top_left.x.min(bottom_right.x),
                top_left.y.min(bottom_right.y),
            ),
            Point::new(
                top_left.x.max(bottom_right.x),
                top_left.y.max(bottom_right.y),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use copperweft_units::mm;

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    const VIEW: Viewport = Viewport::new(800.0, 600.0);

    #[test]
    fn the_centre_lands_in_the_middle_of_the_screen() {
        let camera = Camera::new(p("10", "20"), 10_000);
        let at = camera.to_screen(p("10", "20"), VIEW);
        assert!((at.x - 400.0).abs() < 0.001, "{at:?}");
        assert!((at.y - 300.0).abs() < 0.001, "{at:?}");
    }

    /// The world has +y up, the screen has +y down.
    #[test]
    fn up_in_the_world_is_up_on_the_screen() {
        let camera = Camera::new(p("0", "0"), 10_000);
        let higher = camera.to_screen(p("0", "1"), VIEW);
        let lower = camera.to_screen(p("0", "-1"), VIEW);
        assert!(higher.y < lower.y, "up and down are swapped");
    }

    #[test]
    fn screen_and_world_are_inverses() {
        let camera = Camera::new(p("3", "-7"), 2_500);
        for at in [p("3", "-7"), p("5", "-2"), p("-1", "-9")] {
            let round_trip = camera.to_world(camera.to_screen(at, VIEW), VIEW);
            assert_eq!(round_trip, at, "{at} changed over the round trip");
        }
    }

    /// **Picking the same point twice gives the same answer.** The reason the scale is held as an integer.
    #[test]
    fn picking_the_same_pixel_twice_gives_the_same_point() {
        let camera = Camera::new(p("1.234", "5.678"), 3_333);
        let pixel = Screen::new(123.0, 456.0);
        assert_eq!(
            camera.to_world(pixel, VIEW),
            camera.to_world(pixel, VIEW),
            "the same pixel became a different point"
        );
    }

    #[test]
    fn panning_moves_the_view_the_other_way() {
        let camera = Camera::new(p("0", "0"), 10_000);
        // Grabbing the screen and moving it 10 px to the right moves the centre of the view to the left
        let moved = camera.panned(10.0, 0.0);
        assert!(moved.center().x < camera.center().x);
        // 10px × 10000nm = 0.1mm
        assert_eq!(moved.center().x, mm("-0.1").unwrap());
    }

    /// **What is under the cursor does not move.** Without this, it is lost with every zoom.
    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let camera = Camera::new(p("0", "0"), 10_000);
        let cursor = Screen::new(700.0, 100.0);
        let before = camera.to_world(cursor, VIEW);
        for steps in [-1, -3, 1, 4] {
            let zoomed = camera.zoomed(steps, cursor, VIEW);
            let after = zoomed.to_world(cursor, VIEW);
            let slip = (after.x - before.x)
                .as_nm()
                .abs()
                .max((after.y - before.y).as_nm().abs());
            assert!(
                slip <= zoomed.nm_per_px(),
                "{steps} steps slipped {slip} nm (1 px = {} nm)",
                zoomed.nm_per_px()
            );
        }
    }

    #[test]
    fn zooming_in_makes_things_bigger() {
        let camera = Camera::new(p("0", "0"), 10_000);
        let closer = camera.zoomed(-1, Screen::new(400.0, 300.0), VIEW);
        assert!(closer.nm_per_px() < camera.nm_per_px());
        let farther = camera.zoomed(1, Screen::new(400.0, 300.0), VIEW);
        assert!(farther.nm_per_px() > camera.nm_per_px());
    }

    #[test]
    fn zoom_stops_at_its_limits() {
        let camera = Camera::new(p("0", "0"), 10_000);
        let cursor = Screen::new(400.0, 300.0);
        let way_in = camera.zoomed(-1_000, cursor, VIEW);
        assert_eq!(way_in.nm_per_px(), CLOSEST);
        let way_out = camera.zoomed(1_000, cursor, VIEW);
        assert_eq!(way_out.nm_per_px(), FARTHEST);
    }

    #[test]
    fn fitting_shows_the_whole_area() {
        let area = Aabb::from_corners(p("-14", "-12"), p("14", "12"));
        let camera = Camera::fitting(area, VIEW);
        let seen = camera.visible(VIEW);
        assert!(
            seen.min().x <= area.min().x
                && seen.min().y <= area.min().y
                && seen.max().x >= area.max().x
                && seen.max().y >= area.max().y,
            "does not fit: {seen:?}"
        );
    }

    #[test]
    fn fitting_an_empty_area_does_not_panic() {
        let camera = Camera::fitting(Aabb::EMPTY, VIEW);
        assert_eq!(camera.nm_per_px(), Camera::default().nm_per_px());
    }

    #[test]
    fn a_pixel_of_tolerance_is_one_pixel_of_world() {
        let camera = Camera::new(p("0", "0"), 5_000);
        assert_eq!(camera.tolerance(1.0), Nm::new(5_000));
        assert_eq!(camera.tolerance(4.0), Nm::new(20_000));
    }
}
