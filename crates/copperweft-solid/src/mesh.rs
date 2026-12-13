//! The model: coloured triangles in millimetres.
//!
//! **Not indexed, not instanced.** Every triangle carries its own three
//! corners and its own material. A board is tens of thousands of triangles;
//! at that size the plain list costs a few megabytes and nothing has to keep
//! an index buffer in step with a vertex buffer.
//!
//! Coordinates: x and y are the board's (millimetres, +y up as seen from the
//! top), z is 0 at the bottom face of the board and grows towards the top.

use copperweft_geom::{Contour, Point, Polygon};
use copperweft_units::{Nm, Unit};

/// A point or a direction in millimetres.
pub type V3 = [f64; 3];

/// What a surface is made of, as far as the picture cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Material {
    pub color: [u8; 3],
    /// Metal gets a highlight; everything else is matt.
    pub metal: bool,
}

impl Material {
    pub const fn matt(r: u8, g: u8, b: u8) -> Self {
        Self {
            color: [r, g, b],
            metal: false,
        }
    }

    pub const fn metal(r: u8, g: u8, b: u8) -> Self {
        Self {
            color: [r, g, b],
            metal: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
    pub corners: [V3; 3],
    pub material: Material,
}

/// A board as a solid object.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub triangles: Vec<Triangle>,
}

impl Model {
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The box the model fits in: `(min, max)`. `None` for an empty model.
    pub fn bounds(&self) -> Option<(V3, V3)> {
        let mut corners = self.triangles.iter().flat_map(|triangle| triangle.corners);
        let first = corners.next()?;
        Some(corners.fold((first, first), |(mut min, mut max), corner| {
            for axis in 0..3 {
                min[axis] = min[axis].min(corner[axis]);
                max[axis] = max[axis].max(corner[axis]);
            }
            (min, max)
        }))
    }

    pub(crate) fn push(&mut self, corners: [V3; 3], material: Material) {
        self.triangles.push(Triangle { corners, material });
    }

    /// A flat sheet: the polygons at height `z`.
    pub(crate) fn sheet(&mut self, polygons: &[Polygon], z: f64, material: Material) {
        for polygon in polygons {
            for triangle in copperweft_geom::triangulate(polygon) {
                self.push(triangle.map(|corner| at(corner, z)), material);
            }
        }
    }

    /// A wall standing on a closed contour, from `z0` to `z1`.
    pub(crate) fn wall(&mut self, contour: &Contour, z0: f64, z1: f64, material: Material) {
        let points = contour.points();
        for (index, from) in points.iter().enumerate() {
            let to = points[(index + 1) % points.len()];
            if *from == to {
                continue;
            }
            self.quad(
                [at(*from, z0), at(to, z0), at(to, z1), at(*from, z1)],
                material,
            );
        }
    }

    /// A four-cornered face, corners in order around it.
    pub(crate) fn quad(&mut self, corners: [V3; 4], material: Material) {
        self.push([corners[0], corners[1], corners[2]], material);
        self.push([corners[0], corners[2], corners[3]], material);
    }

    /// A block standing on a four-cornered base (corners in order around it),
    /// from `z0` to `z1`. All six faces.
    pub(crate) fn block(&mut self, base: [[f64; 2]; 4], z0: f64, z1: f64, material: Material) {
        let low = base.map(|corner| [corner[0], corner[1], z0]);
        let high = base.map(|corner| [corner[0], corner[1], z1]);
        self.quad(low, material);
        self.quad(high, material);
        for side in 0..4 {
            let next = (side + 1) % 4;
            self.quad([low[side], low[next], high[next], high[side]], material);
        }
    }
}

/// Nanometres to the model's millimetres.
pub(crate) fn mm(length: Nm) -> f64 {
    length.to_f64(Unit::Mm)
}

/// A board point lifted to height `z`.
pub(crate) fn at(point: Point, z: f64) -> V3 {
    [mm(point.x), mm(point.y), z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_has_twelve_triangles_and_the_bounds_of_its_corners() {
        let mut model = Model::default();
        model.block(
            [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]],
            0.5,
            3.0,
            Material::matt(1, 2, 3),
        );
        assert_eq!(model.triangles.len(), 12);
        assert_eq!(model.bounds(), Some(([0.0, 0.0, 0.5], [2.0, 1.0, 3.0])));
    }

    #[test]
    fn an_empty_model_has_no_bounds() {
        assert_eq!(Model::default().bounds(), None);
    }
}
