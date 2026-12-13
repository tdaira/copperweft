//! Splits a polygon into triangles (divides it into trapezoids, one horizontal strip at a time).
//!
//! # Why it is needed
//!
//! The drawing side (egui / wgpu) **can only fill convex faces**. The contour of a zone
//! is deeply concave because it avoids pads and tracks, so filling it as convex
//! **fills straight across the concave parts, and the zone covers the tracks**.
//!
//! # Why cut into strips (and not ear clipping)
//!
//! Ear clipping bridges the holes to make a single ring, then cuts off ears.
//! But a zone that avoids pads and tracks has dozens of holes, the bridges tangle with each other,
//! and no ear can be found. Any fallback for that case (force-cutting the corner with the fewest obstructions)
//! makes **triangles that span holes**, which fill where there is no copper: in the window
//! a stray polygon, and on translucent layers dark streaks of overlap.
//!
//! Cutting horizontally at the y of each vertex means edges do not cross inside a strip. Sort the edges that
//! span the strip from the left, decide the inside by parity, and fill between two adjacent edges with a trapezoid (two triangles).
//! **Exactly the inside is filled and nothing else**, with no overlap and no gap.
//! An intersection point is decided by the edge and y alone, so it is the same point as in the neighbouring strip, and no crack opens either.
//!
//! # A trapezoid runs for as long as its two edges do
//!
//! Emitting one trapezoid per strip per pair of edges cuts every long edge at the height of every vertex of the
//! polygon, wherever that vertex is: a plane with a thousand holes came out as hundreds of thousands of slivers,
//! and a whole board as millions. A pair of edges that is still a pair in the next strip encloses the same
//! trapezoid, only taller, so it is **kept open and emitted once, when the pair ends**. The pieces above and
//! below it meet it along a horizontal line at one exact y, so the fill is the same set of points as before.
//!
//! # Coordinates stay integers
//!
//! Intersection points are computed in i128 and rounded to the nearest nm. Sorting compares the positions at the middle of
//! the strip as fractions (with floating point in between, the order of two close edges could swap).

use std::collections::BTreeMap;

use crate::{Point, Polygon};

/// One triangle.
pub type Triangle = [Point; 3];

/// Twice the signed area (the cross product). **Exact.**
fn cross(a: Point, b: Point, c: Point) -> i128 {
    let abx = i128::from(b.x.as_nm() - a.x.as_nm());
    let aby = i128::from(b.y.as_nm() - a.y.as_nm());
    let acx = i128::from(c.x.as_nm() - a.x.as_nm());
    let acy = i128::from(c.y.as_nm() - a.y.as_nm());
    abx * acy - aby * acx
}

/// One slanted edge. `lo.y < hi.y`.
#[derive(Clone, Copy)]
struct Edge {
    lo: Point,
    hi: Point,
    /// Which edge of the polygon this is. Two strips have the same edge when they have the same number.
    id: usize,
}

impl Edge {
    /// The x at height `y` (rounded to the nearest nm). Call with `lo.y <= y <= hi.y`.
    fn x_at(self, y: i64) -> i64 {
        let (x0, y0) = (i128::from(self.lo.x.as_nm()), i128::from(self.lo.y.as_nm()));
        let (x1, y1) = (i128::from(self.hi.x.as_nm()), i128::from(self.hi.y.as_nm()));
        let num = (x1 - x0) * (i128::from(y) - y0);
        let den = y1 - y0;
        // Round half away from zero (symmetric for negatives too)
        let q = if num >= 0 {
            (2 * num + den) / (2 * den)
        } else {
            -((-2 * num + den) / (2 * den))
        };
        i64::try_from(x0 + q).unwrap_or(i64::MAX)
    }

    /// The x at the middle of the strip (the doubled height `y2`) as a fraction `(numerator, denominator)`. The denominator is positive.
    fn x_at_twice(self, y2: i128) -> (i128, i128) {
        let (x0, y0) = (i128::from(self.lo.x.as_nm()), i128::from(self.lo.y.as_nm()));
        let (x1, y1) = (i128::from(self.hi.x.as_nm()), i128::from(self.hi.y.as_nm()));
        // x = x0 + (x1-x0)(y-y0)/(y1-y0)、y = y2/2
        // = (2 x0 (y1-y0) + (x1-x0)(y2 - 2 y0)) / (2 (y1-y0))
        let den = 2 * (y1 - y0);
        (2 * x0 * (y1 - y0) + (x1 - x0) * (y2 - 2 * y0), den)
    }
}

/// Splits a polygon into triangles.
///
/// Returns an empty list for a shape that cannot be split (fewer than 3 vertices, zero area).
/// **It does not give up silently** — the caller can simply treat it as "nothing to draw".
pub fn triangulate(polygon: &Polygon) -> Vec<Triangle> {
    // **First tidy up the shape.**
    //
    // A Gerber zone can have a contour that goes around a pad and **comes back to the same point**,
    // or a contour whose edges cross each other. When edges cross inside a strip the trapezoid
    // twists, so pass it through Clipper once to get a plain shape separated into outer contour and holes.
    let cleaned = crate::union_all(std::slice::from_ref(polygon));
    cleaned.iter().flat_map(slabs).collect()
}

/// Divides into trapezoids, one horizontal strip at a time. The direction of the rings does not matter (the inside is decided by parity).
fn slabs(polygon: &Polygon) -> Vec<Triangle> {
    let mut edges: Vec<Edge> = Vec::new();
    let mut ys: Vec<i64> = Vec::new();
    for ring in std::iter::once(polygon.outer()).chain(polygon.holes().iter()) {
        let points = ring.points();
        if points.len() < 3 {
            continue;
        }
        for (index, a) in points.iter().enumerate() {
            let b = points[(index + 1) % points.len()];
            ys.push(a.y.as_nm());
            // A horizontal edge can only ever be a strip boundary. The top and bottom edges of a trapezoid are made from intersection points
            if a.y == b.y {
                continue;
            }
            let (lo, hi) = if a.y < b.y { (*a, b) } else { (b, *a) };
            let id = edges.len();
            edges.push(Edge { lo, hi, id });
        }
    }
    ys.sort_unstable();
    ys.dedup();
    edges.sort_by_key(|edge| edge.lo.y);

    let mut out: Vec<Triangle> = Vec::new();
    // The trapezoid between `left` and `right`, from `from` up to `to`.
    let mut emit = |left: Edge, right: Edge, from: i64, to: i64| {
        let point =
            |x: i64, y: i64| Point::new(copperweft_units::Nm::new(x), copperweft_units::Nm::new(y));
        let (l0, r0) = (point(left.x_at(from), from), point(right.x_at(from), from));
        let (l1, r1) = (point(left.x_at(to), to), point(right.x_at(to), to));
        for triangle in [[l0, r0, r1], [l0, r1, l1]] {
            // Do not draw a collapsed triangle (when the trapezoid is a triangle)
            if cross(triangle[0], triangle[1], triangle[2]) != 0 {
                out.push(triangle);
            }
        }
    };
    let mut active: Vec<Edge> = Vec::new();
    // The trapezoids still growing: the pair of edges → the pair, and the y it started at.
    // Ordered, so that the triangles come out in the same order every time.
    let mut open: BTreeMap<(usize, usize), (Edge, Edge, i64)> = BTreeMap::new();
    let mut next = 0usize;
    for band in ys.windows(2) {
        let (y0, y1) = (band[0], band[1]);
        // Keep only the edges that span this strip
        active.retain(|edge| edge.hi.y.as_nm() > y0);
        while next < edges.len() && edges[next].lo.y.as_nm() <= y0 {
            if edges[next].hi.y.as_nm() > y0 {
                active.push(edges[next]);
            }
            next += 1;
        }
        // Sort from the left by position at the middle of the strip. **Compare as fractions.**
        let mid2 = i128::from(y0) + i128::from(y1);
        active.sort_by(|a, b| {
            let (na, da) = a.x_at_twice(mid2);
            let (nb, db) = b.x_at_twice(mid2);
            (na * db).cmp(&(nb * da))
        });
        // Parity: from the left, each pair of edges encloses the inside.
        // A pair that was a pair in the strip below goes on; the others start here.
        let mut still_open = BTreeMap::new();
        let (pairs, _) = active.as_chunks::<2>();
        for &[left, right] in pairs {
            let key = (left.id, right.id);
            let from = open.remove(&key).map_or(y0, |(_, _, from)| from);
            still_open.insert(key, (left, right, from));
        }
        // What did not go on ended at the bottom of this strip
        for (left, right, from) in std::mem::replace(&mut open, still_open).into_values() {
            emit(left, right, from, y0);
        }
    }
    if let Some(top) = ys.last() {
        for (left, right, from) in open.into_values() {
            emit(left, right, from, *top);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the point is inside the triangle (on an edge counts).
    fn inside(a: Point, b: Point, c: Point, p: Point) -> bool {
        let d1 = cross(a, b, p);
        let d2 = cross(b, c, p);
        let d3 = cross(c, a, p);
        let neg = d1 < 0 || d2 < 0 || d3 < 0;
        let pos = d1 > 0 || d2 > 0 || d3 > 0;
        !(neg && pos)
    }
    use crate::{Aabb, Contour};
    use copperweft_units::{Nm, mm};

    fn p(x: &str, y: &str) -> Point {
        Point::new(mm(x).unwrap(), mm(y).unwrap())
    }

    /// The sum of the doubled areas of the triangles.
    fn area2(triangles: &[Triangle]) -> i128 {
        triangles
            .iter()
            .map(|t| cross(t[0], t[1], t[2]).abs())
            .sum()
    }

    #[test]
    fn a_triangle_stays_one_triangle() {
        let polygon = Polygon::new(Contour::new(vec![p("0", "0"), p("4", "0"), p("0", "3")]));
        assert_eq!(triangulate(&polygon).len(), 1);
    }

    #[test]
    fn a_square_becomes_two_triangles() {
        let polygon = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("0", "0"),
            p("4", "4"),
        )));
        assert_eq!(triangulate(&polygon).len(), 2);
    }

    /// **Area is preserved.** The total does not change however the shape is split.
    #[test]
    fn the_area_is_preserved() {
        let polygon = Polygon::new(Contour::from_aabb(Aabb::from_corners(
            p("0", "0"),
            p("4", "4"),
        )));
        // 4mm × 4mm = 16mm², the doubled area is 32mm²
        let expected =
            i128::from(mm("4").unwrap().as_nm()) * i128::from(mm("4").unwrap().as_nm()) * 2;
        assert_eq!(area2(&triangulate(&polygon)), expected);
    }

    /// **It does not span a concave shape.** This is the point of it all —
    /// filled as convex, the concave part gets filled in and the zone covers the tracks.
    #[test]
    fn a_concave_shape_keeps_its_notch() {
        // An L shape (the top-right is missing)
        let polygon = Polygon::new(Contour::new(vec![
            p("0", "0"),
            p("4", "0"),
            p("4", "2"),
            p("2", "2"),
            p("2", "4"),
            p("0", "4"),
        ]));
        let triangles = triangulate(&polygon);
        assert_eq!(triangles.len(), 4, "split into {}", triangles.len());

        // The area is that of the L shape (16 - 4 = 12mm²)
        let unit = i128::from(mm("1").unwrap().as_nm());
        assert_eq!(area2(&triangles), 12 * unit * unit * 2);

        // **No triangle in the missing part.**
        let notch = p("3", "3");
        assert!(
            !triangles.iter().any(|t| inside(t[0], t[1], t[2], notch)),
            "the missing part is being filled"
        );
    }

    /// A shape with a hole. **The inside of the hole is not filled.**
    #[test]
    fn a_hole_is_not_filled() {
        let outer = Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10")));
        let hole = Contour::from_aabb(Aabb::from_corners(p("4", "4"), p("6", "6")));
        let polygon = Polygon::with_holes(outer, [hole]);
        let triangles = triangulate(&polygon);
        assert!(!triangles.is_empty(), "it was not split");

        let unit = i128::from(mm("1").unwrap().as_nm());
        // 100 - 4 = 96mm²
        assert_eq!(
            area2(&triangles),
            96 * unit * unit * 2,
            "the area does not match"
        );
        assert!(
            !triangles
                .iter()
                .any(|t| inside(t[0], t[1], t[2], p("5", "5"))),
            "the inside of the hole is being filled"
        );
    }

    /// Whether any triangle's centroid falls outside the shape (inside a hole). **Nothing is filled where there is no copper.**
    fn spill(polygon: &Polygon, triangles: &[Triangle]) -> usize {
        triangles
            .iter()
            .filter(|t| {
                let c = Point::new(
                    Nm::new((t[0].x.as_nm() + t[1].x.as_nm() + t[2].x.as_nm()) / 3),
                    Nm::new((t[0].y.as_nm() + t[1].y.as_nm() + t[2].y.as_nm()) / 3),
                );
                polygon.contains_point(c) == crate::Containment::Outside
            })
            .count()
    }

    /// **The number of triangles follows the number of vertices, not vertices times edges.**
    ///
    /// Twenty tall slots side by side, each starting and ending a little higher than the one before:
    /// every strip between two of those heights is crossed by nearly all of them. One trapezoid
    /// per strip per pair of edges made about 1,600 triangles of this, and millions of a whole
    /// board; a trapezoid that runs for as long as its two edges do makes a few per slot.
    #[test]
    fn a_long_edge_is_not_cut_at_the_height_of_every_other_vertex() {
        const SLOTS: i64 = 20;
        let unit = mm("1").unwrap().as_nm();
        let at = |x: i64, y: i64| Point::new(Nm::new(x), Nm::new(y));
        let outer = Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("10", "10")));
        let holes: Vec<Contour> = (0..SLOTS)
            .map(|slot| {
                // 0.2 mm wide, 5 mm tall, 0.4 mm apart, each 0.01 mm higher than the last
                let (x, y) = (unit + slot * unit * 2 / 5, unit + slot * unit / 100);
                Contour::from_aabb(Aabb::from_corners(at(x, y), at(x + unit / 5, y + 5 * unit)))
            })
            .collect();
        let polygon = Polygon::with_holes(outer, holes);
        let triangles = triangulate(&polygon);
        assert!(
            triangles.len() < 8 * usize::try_from(SLOTS).unwrap(),
            "{} triangles for {SLOTS} slots",
            triangles.len()
        );
        // 100 - 20 x (0.2 x 5) = 80 mm², and none of it inside a slot
        assert_eq!(
            area2(&triangles),
            80 * i128::from(unit) * i128::from(unit) * 2
        );
        assert_eq!(spill(&polygon, &triangles), 0);
    }

    /// **Even for a zone full of holes, exactly the places that have copper are filled and nothing else.**
    ///
    /// A zone filled around pads and tracks has dozens of holes, and no triangle may span one.
    #[test]
    fn a_plane_full_of_holes_is_covered_exactly() {
        let outer = Contour::from_aabb(Aabb::from_corners(p("0", "0"), p("20", "20")));
        let mut holes = Vec::new();
        // Pad holes (a grid) and the clearance of tracks running diagonally (long thin holes)
        for i in 0..9 {
            for j in 0..9 {
                let x = 1.0 + 2.0 * f64::from(i);
                let y = 1.0 + 2.0 * f64::from(j);
                let corner =
                    |dx: f64, dy: f64| p(&format!("{:.3}", x + dx), &format!("{:.3}", y + dy));
                if (i + j) % 3 == 0 {
                    // A thin diagonal clearance
                    holes.push(Contour::new(vec![
                        corner(0.0, 0.2),
                        corner(0.2, 0.0),
                        corner(1.3, 1.1),
                        corner(1.1, 1.3),
                    ]));
                } else {
                    holes.push(Contour::from_aabb(Aabb::from_corners(
                        corner(0.2, 0.2),
                        corner(0.9, 0.6),
                    )));
                }
            }
        }
        let polygon = Polygon::with_holes(outer, holes);
        let triangles = triangulate(&polygon);
        assert_eq!(
            spill(&polygon, &triangles),
            0,
            "the inside of a hole is being filled"
        );
        assert_eq!(
            area2(&triangles),
            polygon.area_2x(),
            "the area does not match (overlap or gap)"
        );
    }

    #[test]
    fn a_degenerate_polygon_yields_nothing() {
        let polygon = Polygon::new(Contour::new(vec![p("0", "0"), p("1", "1")]));
        assert!(triangulate(&polygon).is_empty());
    }

    /// The same result with the direction reversed. **Gerber does not guarantee direction.**
    #[test]
    fn the_winding_does_not_matter() {
        let forward = Polygon::new(Contour::new(vec![p("0", "0"), p("4", "0"), p("0", "3")]));
        let backward = Polygon::new(Contour::new(vec![p("0", "3"), p("4", "0"), p("0", "0")]));
        assert_eq!(
            area2(&triangulate(&forward)),
            area2(&triangulate(&backward))
        );
    }

    #[test]
    fn a_zero_area_polygon_does_not_hang() {
        let polygon = Polygon::new(Contour::new(vec![
            Point::new(Nm::ZERO, Nm::ZERO),
            Point::new(Nm::ZERO, Nm::ZERO),
            Point::new(Nm::ZERO, Nm::ZERO),
        ]));
        let _ = triangulate(&polygon);
    }
}
