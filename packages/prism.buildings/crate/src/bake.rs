//! Pieces of a kit into a mesh: flat-shaded solids with a vertex colour, in the surface of the city (the colour's alpha says what it is made of: 0 plain, 4 light, 6 mist).
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::book::{Look, Shape};

/// A colour as a vertex takes it: linear, and the alpha that tells the surface what it is.
pub fn vertex_colour(rgb: [u8; 3], look: Look) -> [f32; 4] {
    let lin = |b: u8| {
        let c = b as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(rgb[0]), lin(rgb[1]), lin(rgb[2]));
    match look {
        Look::Plain => [r, g, b, 0.0],
        // a light shines at four times its colour
        Look::Glow => [r / 4.0, g / 4.0, b / 4.0, 4.0 / 8.0],
        Look::Mist => [r, g, b, 6.0 / 8.0],
    }
}

/// Triangles that gather into a mesh.
#[derive(Default, Clone)]
pub struct Mesher {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Mesher {
    pub fn is_empty(&self) -> bool {
        self.idx.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.idx.len() / 3
    }

    /// One triangle, turned so that it faces away from `inside` (every solid here is convex).
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, inside: Vec3, colour: [f32; 4]) {
        let n = (b - a).cross(c - a);
        if n.length_squared() < 1e-12 {
            return;
        }
        let (b, c, n) = if n.dot((a + b + c) / 3.0 - inside) < 0.0 { (c, b, -n) } else { (b, c, n) };
        let n = n.normalize();
        let base = self.pos.len() as u32;
        for p in [a, b, c] {
            self.pos.push(p.to_array());
            self.nor.push(n.to_array());
            self.col.push(colour);
        }
        self.idx.extend([base, base + 1, base + 2]);
    }

    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, inside: Vec3, colour: [f32; 4]) {
        self.tri(a, b, c, inside, colour);
        self.tri(a, c, d, inside, colour);
    }

    /// A solid in the unit box (-0.5..0.5), placed by `place`.
    pub fn solid(&mut self, shape: Shape, sides: u32, place: &Affine3A, colour: [f32; 4]) {
        let at = |v: Vec3| Vec3::from(place.transform_point3a(v.into()));
        let inside = at(Vec3::ZERO);
        match shape {
            Shape::Box => {
                let p = |x: f32, y: f32, z: f32| at(Vec3::new(x, y, z) - Vec3::splat(0.5));
                let c = [
                    p(0.0, 0.0, 0.0),
                    p(1.0, 0.0, 0.0),
                    p(1.0, 1.0, 0.0),
                    p(0.0, 1.0, 0.0),
                    p(0.0, 0.0, 1.0),
                    p(1.0, 0.0, 1.0),
                    p(1.0, 1.0, 1.0),
                    p(0.0, 1.0, 1.0),
                ];
                for q in [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [3, 2, 6, 7], [0, 3, 7, 4], [1, 2, 6, 5]] {
                    self.quad(c[q[0]], c[q[1]], c[q[2]], c[q[3]], inside, colour);
                }
            }
            Shape::Cylinder | Shape::Disc => {
                let n = if sides == 0 { 8 } else { sides.max(3) } as usize;
                let ring = |y: f32| -> Vec<Vec3> { (0..n).map(|i| at(Vec3::new(0.5 * (TAU * i as f32 / n as f32).cos(), y, 0.5 * (TAU * i as f32 / n as f32).sin()))).collect() };
                let (low, high) = (ring(-0.5), ring(0.5));
                for i in 0..n {
                    let j = (i + 1) % n;
                    self.quad(low[i], low[j], high[j], high[i], inside, colour);
                    self.tri(low[0], low[i], low[j], inside, colour);
                    self.tri(high[0], high[i], high[j], inside, colour);
                }
            }
            Shape::Cone | Shape::Pyramid => {
                let (n, turn, radius) = if shape == Shape::Pyramid { (4usize, PI / 4.0, 0.5 * 2f32.sqrt()) } else { (if sides == 0 { 8 } else { sides.max(3) } as usize, 0.0, 0.5) };
                let base: Vec<Vec3> = (0..n).map(|i| at(Vec3::new(radius * (turn + TAU * i as f32 / n as f32).cos(), -0.5, radius * (turn + TAU * i as f32 / n as f32).sin()))).collect();
                let tip = at(Vec3::new(0.0, 0.5, 0.0));
                for i in 0..n {
                    let j = (i + 1) % n;
                    self.tri(base[i], base[j], tip, inside, colour);
                    self.tri(base[0], base[i], base[j], inside, colour);
                }
            }
            Shape::Dome | Shape::Ball => {
                let n = if sides == 0 { 8 } else { sides.max(4) } as usize;
                let rings = if shape == Shape::Dome { 4 } else { 6 };
                // from the rim (or the south pole) up to the top
                let (from, to) = if shape == Shape::Dome { (0.0, FRAC_PI_2) } else { (-FRAC_PI_2, FRAC_PI_2) };
                let point = |ring: usize, i: usize| {
                    let phi = from + (to - from) * ring as f32 / rings as f32;
                    let (r, y) = if shape == Shape::Dome { (0.5 * phi.cos(), -0.5 + phi.sin()) } else { (0.5 * phi.cos(), 0.5 * phi.sin()) };
                    at(Vec3::new(r * (TAU * i as f32 / n as f32).cos(), y, r * (TAU * i as f32 / n as f32).sin()))
                };
                for ring in 0..rings {
                    for i in 0..n {
                        let j = (i + 1) % n;
                        self.quad(point(ring, i), point(ring, j), point(ring + 1, j), point(ring + 1, i), inside, colour);
                    }
                }
                if shape == Shape::Dome {
                    for i in 1..n - 1 {
                        self.tri(point(0, 0), point(0, i), point(0, i + 1), inside, colour);
                    }
                }
            }
            Shape::Prism => {
                let p = |x: f32, y: f32, z: f32| at(Vec3::new(x, y, z));
                let (a0, b0, c0) = (p(-0.5, -0.5, -0.5), p(0.5, -0.5, -0.5), p(0.0, 0.5, -0.5));
                let (a1, b1, c1) = (p(-0.5, -0.5, 0.5), p(0.5, -0.5, 0.5), p(0.0, 0.5, 0.5));
                self.tri(a0, b0, c0, inside, colour);
                self.tri(a1, b1, c1, inside, colour);
                self.quad(a0, b0, b1, a1, inside, colour);
                self.quad(a0, c0, c1, a1, inside, colour);
                self.quad(b0, c0, c1, b1, inside, colour);
            }
        }
    }

    pub fn into_mesh(self) -> Mesh {
        let n = self.pos.len();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; n])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Where a piece goes: its middle, its size and its turn in degrees (x, y, z), mirrored over the door's axis when asked.
pub fn place(at: Vec3, size: Vec3, rot_deg: [f32; 3], mirror: bool) -> Affine3A {
    let (mut at, mut rot) = (at, rot_deg);
    if mirror {
        at.x = -at.x;
        rot[1] = -rot[1];
        rot[2] = -rot[2];
    }
    let q = Quat::from_euler(EulerRot::YXZ, rot[1].to_radians(), rot[0].to_radians(), rot[2].to_radians());
    Affine3A::from_scale_rotation_translation(size, q, at)
}

/// The height of the roof of a mesh over a spot of its plan: the highest triangle that covers it (`None` where the mesh is not over it).
pub struct RoofMap {
    tris: Vec<[Vec3; 3]>,
    pub top: f32,
}

impl RoofMap {
    pub fn of(mesh: &Mesh) -> RoofMap {
        let mut tris = Vec::new();
        let mut top = 0.0f32;
        if let Some(positions) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()) {
            let p = |i: usize| Vec3::from(positions[i]);
            let triple: Vec<usize> = match mesh.indices() {
                Some(Indices::U16(v)) => v.iter().map(|i| *i as usize).collect(),
                Some(Indices::U32(v)) => v.iter().map(|i| *i as usize).collect(),
                None => (0..positions.len()).collect(),
            };
            for t in triple.chunks_exact(3) {
                let tri = [p(t[0]), p(t[1]), p(t[2])];
                top = top.max(tri[0].y).max(tri[1].y).max(tri[2].y);
                tris.push(tri);
            }
        }
        RoofMap { tris, top }
    }

    pub fn height(&self, x: f32, z: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for [a, b, c] in &self.tris {
            let d = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
            if d.abs() < 1e-6 {
                continue;
            }
            let u = ((b.z - c.z) * (x - c.x) + (c.x - b.x) * (z - c.z)) / d;
            let v = ((c.z - a.z) * (x - c.x) + (a.x - c.x) * (z - c.z)) / d;
            let w = 1.0 - u - v;
            if u >= -1e-4 && v >= -1e-4 && w >= -1e-4 {
                let y = u * a.y + v * b.y + w * c.y;
                best = Some(best.map_or(y, |b| b.max(y)));
            }
        }
        best
    }
}
