//! A small builder of meshes as plain data: positions, normals, uvs, vertex colours and indices. All lengths are in the units of the caller (a workshop is built in centimetres).
//! The vertex colour carries what a face is made of in its alpha, as the city's surface reads it: `Kind` (plain, brick, tile, wood, light that glows by itself).
use bevy::math::{Quat, Vec2, Vec3};

/// What a face is made of: the alpha of its vertex colour is the kind over eight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain = 0,
    Brick = 1,
    Tile = 2,
    Wood = 3,
    /// Glows by itself (the colour is divided by four, the surface multiplies it again).
    Light = 4,
    /// Iron that is worked: the colour is what it shows by itself (dark when cold, a heat colour when it glows), the uv says where the dark edge runs (`uv.y` counts the strips of the top in from a
    /// border, and the first two are the dark outline).
    Iron = 7,
}

fn linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// A colour for a vertex from a `#rrggbb` text.
pub fn paint(hex: &str, kind: Kind) -> [f32; 4] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    rgb([(n >> 16) as u8, (n >> 8) as u8, n as u8], kind)
}

/// A colour for a vertex from three bytes.
pub fn rgb(c: [u8; 3], kind: Kind) -> [f32; 4] {
    let (r, g, b) = (linear(c[0]), linear(c[1]), linear(c[2]));
    match kind {
        Kind::Light => [r / 4.0, g / 4.0, b / 4.0, 0.5],
        k => [r, g, b, f32::from(k as u8) / 8.0],
    }
}

/// Texels of the kit (32 of them) cover this many units: a brick of the kit is a fifth of it high.
pub const TILE: f32 = 20.0;

#[derive(Default, Clone)]
pub struct Parts {
    pub at: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub colour: Vec<[f32; 4]>,
    pub index: Vec<u32>,
}

impl Parts {
    pub fn new() -> Parts {
        Parts::default()
    }

    pub fn len(&self) -> usize {
        self.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// One vertex; the index of it.
    pub fn vertex(&mut self, at: Vec3, normal: Vec3, uv: Vec2, colour: [f32; 4]) -> u32 {
        self.at.push(at.to_array());
        self.normal.push(normal.to_array());
        self.uv.push(uv.to_array());
        self.colour.push(colour);
        (self.at.len() - 1) as u32
    }

    /// A flat quad (corners in order round it, facing `normal`).
    pub fn quad(&mut self, c: [Vec3; 4], normal: Vec3, uv: [Vec2; 4], colour: [f32; 4]) {
        let first = self.at.len() as u32;
        for i in 0..4 {
            self.vertex(c[i], normal, uv[i], colour);
        }
        self.index.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    /// A triangle with the flat normal of its corners.
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, colour: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let first = self.at.len() as u32;
        for p in [a, b, c] {
            self.vertex(p, n, Vec2::ZERO, colour);
        }
        self.index.extend([first, first + 1, first + 2]);
    }

    /// A quad whose texture runs one tile over `TILE` units, from the position of its corners.
    fn quad_tiled(&mut self, c: [Vec3; 4], normal: Vec3, colour: [f32; 4], flip: bool) {
        let (u, v) = ((c[1] - c[0]).normalize_or_zero(), (c[3] - c[0]).normalize_or_zero());
        let uv = |p: Vec3| {
            let q = p - c[0];
            let (a, b) = (q.dot(u) / TILE, q.dot(v) / TILE);
            if flip { Vec2::new(b, a) } else { Vec2::new(a, b) }
        };
        self.quad(c, normal, [uv(c[0]), uv(c[1]), uv(c[2]), uv(c[3])], colour);
    }

    /// A box with its faces textured by the kit when `colour` says so.
    pub fn cube(&mut self, centre: Vec3, size: Vec3, colour: [f32; 4]) {
        self.cube_grain(centre, size, colour, 1);
    }

    /// A box whose wood grain runs along `grain` (0 x, 1 y, 2 z).
    pub fn cube_grain(&mut self, centre: Vec3, size: Vec3, colour: [f32; 4], grain: usize) {
        let h = size / 2.0;
        let c = centre;
        let p = |x: f32, y: f32, z: f32| c + Vec3::new(x * h.x, y * h.y, z * h.z);
        // the planks of the kit run up the texture's v: turn them so that they run along the grain
        let side = |axis: usize| grain != axis;
        self.quad_tiled([p(-1.0, -1.0, 1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], Vec3::Z, colour, side(0));
        self.quad_tiled([p(1.0, -1.0, -1.0), p(-1.0, -1.0, -1.0), p(-1.0, 1.0, -1.0), p(1.0, 1.0, -1.0)], -Vec3::Z, colour, side(0));
        self.quad_tiled([p(-1.0, 1.0, 1.0), p(1.0, 1.0, 1.0), p(1.0, 1.0, -1.0), p(-1.0, 1.0, -1.0)], Vec3::Y, colour, grain == 2);
        self.quad_tiled([p(-1.0, -1.0, -1.0), p(1.0, -1.0, -1.0), p(1.0, -1.0, 1.0), p(-1.0, -1.0, 1.0)], -Vec3::Y, colour, grain == 2);
        self.quad_tiled([p(-1.0, -1.0, -1.0), p(-1.0, -1.0, 1.0), p(-1.0, 1.0, 1.0), p(-1.0, 1.0, -1.0)], -Vec3::X, colour, side(2));
        self.quad_tiled([p(1.0, -1.0, 1.0), p(1.0, -1.0, -1.0), p(1.0, 1.0, -1.0), p(1.0, 1.0, 1.0)], Vec3::X, colour, side(2));
    }

    /// A box with a thin lighter skin over its top face (a worn edge, a polished face).
    pub fn slab(&mut self, centre: Vec3, size: Vec3, colour: [f32; 4], top: [f32; 4]) {
        self.cube(centre, size, colour);
        let (h, y) = (size / 2.0, centre.y + size.y / 2.0 + 0.02);
        self.quad(
            [Vec3::new(centre.x - h.x, y, centre.z + h.z), Vec3::new(centre.x + h.x, y, centre.z + h.z), Vec3::new(centre.x + h.x, y, centre.z - h.z), Vec3::new(centre.x - h.x, y, centre.z - h.z)],
            Vec3::Y,
            [Vec2::ZERO; 4],
            top,
        );
    }

    /// A box from `a` to `b` of the given width and height, the height standing on `up`.
    pub fn beam(&mut self, a: Vec3, b: Vec3, width: f32, height: f32, up: Vec3, colour: [f32; 4]) {
        let along = b - a;
        let length = along.length();
        if length < 1e-4 {
            return;
        }
        let x = along / length;
        let side = x.cross(up).normalize_or_zero();
        let side = if side == Vec3::ZERO { x.any_orthonormal_vector() } else { side };
        let y = side.cross(x);
        let q = Quat::from_mat3(&bevy::math::Mat3::from_cols(x, y, side));
        let mut part = Parts::new();
        part.cube(Vec3::ZERO, Vec3::new(length, height, width), colour);
        part.turn(q);
        part.shift((a + b) / 2.0);
        self.append(part);
    }

    /// A cylinder (or a cone) along `axis` from `from`: radius at the start, at the end, length, number of sides. `caps` closes the ends.
    #[allow(clippy::too_many_arguments)]
    pub fn cylinder(&mut self, from: Vec3, axis: Vec3, r0: f32, r1: f32, length: f32, sides: usize, colour: [f32; 4], caps: bool) {
        let axis = axis.normalize_or_zero();
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        let first = self.at.len() as u32;
        let slope = (r0 - r1) / length.max(1e-4);
        let n = sides as u32;
        let textured = colour[3] > 0.05 && colour[3] < 0.49;
        for k in 0..=1u32 {
            let (r, d) = if k == 0 { (r0, 0.0) } else { (r1, length) };
            for i in 0..=n {
                let a = i as f32 / sides as f32 * std::f32::consts::TAU;
                let out = u * a.cos() + v * a.sin();
                let normal = (out + axis * slope).normalize_or_zero();
                let uv = if textured { Vec2::new(i as f32 / sides as f32 * (std::f32::consts::TAU * r0.max(r1) / TILE), d / TILE) } else { Vec2::ZERO };
                self.vertex(from + axis * d + out * r, normal, uv, colour);
            }
        }
        for i in 0..n {
            let (a, b, c, d) = (first + i, first + i + 1, first + n + 1 + i, first + n + 2 + i);
            self.index.extend([a, b, c, b, d, c]);
        }
        if caps {
            for (k, (r, d, nrm)) in [(r0, 0.0, -axis), (r1, length, axis)].into_iter().enumerate() {
                if r <= 1e-4 {
                    continue;
                }
                let mid = self.vertex(from + axis * d, nrm, Vec2::ZERO, colour);
                let ring = self.at.len() as u32;
                for i in 0..n {
                    let a = i as f32 / sides as f32 * std::f32::consts::TAU;
                    self.vertex(from + axis * d + (u * a.cos() + v * a.sin()) * r, nrm, Vec2::ZERO, colour);
                }
                for i in 0..n {
                    let (p, q) = (ring + i, ring + (i + 1) % n);
                    if k == 0 {
                        self.index.extend([mid, q, p]);
                    } else {
                        self.index.extend([mid, p, q]);
                    }
                }
            }
        }
    }

    /// An irregular lump: a low ball of `seed`-shaped facets, for coals and stones.
    pub fn lump(&mut self, centre: Vec3, radius: Vec3, seed: u32, colour: [f32; 4]) {
        let rings = 3usize;
        let sides = 6usize;
        let noise = |a: u32, b: u32| {
            let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA6B) ^ seed.wrapping_mul(0xC2B2_AE35);
            h ^= h >> 15;
            h = h.wrapping_mul(0x2C1B_3C6D);
            h ^= h >> 12;
            (h & 0xFFFF) as f32 / 65535.0
        };
        let mut pts: Vec<Vec3> = vec![centre + Vec3::new(0.0, radius.y * (0.8 + 0.3 * noise(0, 0)), 0.0)];
        for r in 1..=rings {
            let polar = r as f32 / rings as f32 * std::f32::consts::FRAC_PI_2 * 1.05;
            for i in 0..sides {
                let a = i as f32 / sides as f32 * std::f32::consts::TAU + noise(r as u32, 7) * 0.5;
                let wobble = 0.75 + 0.45 * noise(r as u32 * 13 + i as u32, 3);
                pts.push(centre + Vec3::new(a.cos() * polar.sin() * radius.x * wobble, polar.cos() * radius.y * wobble - radius.y * 0.1 * r as f32, a.sin() * polar.sin() * radius.z * wobble));
            }
        }
        for i in 0..sides {
            let j = (i + 1) % sides;
            self.tri(pts[0], pts[1 + j], pts[1 + i], colour);
            for r in 0..rings - 1 {
                let (a, b, c, d) = (1 + r * sides + i, 1 + r * sides + j, 1 + (r + 1) * sides + i, 1 + (r + 1) * sides + j);
                self.tri(pts[a], pts[b], pts[d], colour);
                self.tri(pts[a], pts[d], pts[c], colour);
            }
        }
    }

    /// A pyramid with a ring base and a point, for flames.
    pub fn spike(&mut self, base: Vec3, tip: Vec3, radius: f32, sides: usize, colour: [f32; 4], tip_colour: [f32; 4]) {
        let up = (tip - base).normalize_or_zero();
        let u = up.any_orthonormal_vector();
        let v = up.cross(u);
        let ring: Vec<Vec3> = (0..sides)
            .map(|i| {
                let a = i as f32 / sides as f32 * std::f32::consts::TAU;
                base + (u * a.cos() + v * a.sin()) * radius
            })
            .collect();
        for i in 0..sides {
            let j = (i + 1) % sides;
            let n = (ring[j] - ring[i]).cross(tip - ring[i]).normalize_or_zero();
            let first = self.at.len() as u32;
            self.vertex(ring[i], n, Vec2::ZERO, colour);
            self.vertex(ring[j], n, Vec2::ZERO, colour);
            self.vertex(tip, n, Vec2::ZERO, tip_colour);
            self.index.extend([first, first + 1, first + 2]);
        }
    }


    /// A box that narrows (or widens) as it rises: the bottom `bottom` (x, z) at `origin`, the top `top` at `height` above it.
    pub fn frustum(&mut self, origin: Vec3, bottom: Vec2, top: Vec2, height: f32, colour: [f32; 4]) {
        let (b, t) = (bottom / 2.0, top / 2.0);
        let corner = |x: f32, z: f32, up: bool| {
            let (h, y) = if up { (t, height) } else { (b, 0.0) };
            origin + Vec3::new(x * h.x, y, z * h.y)
        };
        let faces: [([(f32, f32); 2], Vec3); 4] = [([(-1.0, 1.0), (1.0, 1.0)], Vec3::Z), ([(1.0, -1.0), (-1.0, -1.0)], -Vec3::Z), ([(-1.0, -1.0), (-1.0, 1.0)], -Vec3::X), ([(1.0, 1.0), (1.0, -1.0)], Vec3::X)];
        for (edge, outward) in faces {
            let c = [corner(edge[0].0, edge[0].1, false), corner(edge[1].0, edge[1].1, false), corner(edge[1].0, edge[1].1, true), corner(edge[0].0, edge[0].1, true)];
            let n = (c[1] - c[0]).cross(c[3] - c[0]).normalize_or_zero();
            let n = if n.dot(outward) < 0.0 { -n } else { n };
            self.quad(c, n, [Vec2::ZERO; 4], colour);
        }
        let top_y = |x: f32, z: f32| corner(x, z, true);
        self.quad([top_y(-1.0, 1.0), top_y(1.0, 1.0), top_y(1.0, -1.0), top_y(-1.0, -1.0)], Vec3::Y, [Vec2::ZERO; 4], colour);
        let bot = |x: f32, z: f32| corner(x, z, false);
        self.quad([bot(-1.0, -1.0), bot(1.0, -1.0), bot(1.0, 1.0), bot(-1.0, 1.0)], -Vec3::Y, [Vec2::ZERO; 4], colour);
    }

    /// A flat ring (an annulus) facing up at height `y`, from radius `r0` to `r1`.
    pub fn ring(&mut self, centre: Vec3, r0: f32, r1: f32, sides: usize, colour: [f32; 4]) {
        for i in 0..sides {
            let (a, b) = (i as f32 / sides as f32 * std::f32::consts::TAU, (i + 1) as f32 / sides as f32 * std::f32::consts::TAU);
            let p = |r: f32, t: f32| centre + Vec3::new(t.cos() * r, 0.0, t.sin() * r);
            self.quad([p(r0, b), p(r1, b), p(r1, a), p(r0, a)], Vec3::Y, [Vec2::ZERO; 4], colour);
        }
    }

    /// A flat disc facing up.
    pub fn disc(&mut self, centre: Vec3, r: f32, sides: usize, colour: [f32; 4]) {
        let mid = self.vertex(centre, Vec3::Y, Vec2::ZERO, colour);
        let first = self.at.len() as u32;
        for i in 0..sides {
            let a = i as f32 / sides as f32 * std::f32::consts::TAU;
            self.vertex(centre + Vec3::new(a.cos() * r, 0.0, a.sin() * r), Vec3::Y, Vec2::ZERO, colour);
        }
        for i in 0..sides as u32 {
            self.index.extend([mid, first + (i + 1) % sides as u32, first + i]);
        }
    }

    pub fn append(&mut self, other: Parts) {
        let base = self.at.len() as u32;
        self.at.extend(other.at);
        self.normal.extend(other.normal);
        self.uv.extend(other.uv);
        self.colour.extend(other.colour);
        self.index.extend(other.index.into_iter().map(|i| i + base));
    }

    pub fn shift(&mut self, by: Vec3) {
        for p in &mut self.at {
            *p = (Vec3::from(*p) + by).to_array();
        }
    }

    pub fn turn(&mut self, q: Quat) {
        for p in &mut self.at {
            *p = (q * Vec3::from(*p)).to_array();
        }
        for n in &mut self.normal {
            *n = (q * Vec3::from(*n)).to_array();
        }
    }

    /// Turns and moves what was built from vertex `from` on.
    pub fn place(&mut self, from: usize, q: Quat, by: Vec3) {
        for p in &mut self.at[from..] {
            *p = (q * Vec3::from(*p) + by).to_array();
        }
        for n in &mut self.normal[from..] {
            *n = (q * Vec3::from(*n)).to_array();
        }
    }

    /// Paints every vertex from `from` on with one colour.
    pub fn tint(&mut self, from: usize, colour: [f32; 4]) {
        for c in &mut self.colour[from..] {
            *c = colour;
        }
    }
}
