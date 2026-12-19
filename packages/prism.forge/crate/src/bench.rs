//! The two benches after the grindstone, as meshes in centimetres: the haft bench (a table with a vise, a drawknife, sandpaper and a saw) where the stick is carved from a billet of wood,
//! and the mounting bench (a table and the dummy post) where the head goes on the stick, the wedge is driven in and the piece is tried.
use bevy::math::{Vec2, Vec3};
use prism_smithing::wood::{K, N, SPECIES, Tool, Wood};

use crate::layout::*;
use crate::shape::{Kind, Parts, paint, rgb};

const IRON: &str = "#4f5a60";
const IRON_DARK: &str = "#33404a";
const WOOD: &str = "#8a6a46";
const WOOD_DARK: &str = "#5c4630";
const LEATHER: &str = "#6b4a32";

fn plain(hex: &str) -> [f32; 4] {
    paint(hex, Kind::Plain)
}

fn table(p: &mut Parts, x: f32) {
    p.cube(Vec3::new(x, BENCH_TOP - 3.0, -4.0), Vec3::new(104.0, 6.0, 44.0), paint(WOOD, Kind::Wood));
    for dx in [-46.0, 46.0] {
        for dz in [-20.0, 12.0] {
            p.cube_grain(Vec3::new(x + dx, (BENCH_TOP - 6.0) / 2.0, dz), Vec3::new(6.0, BENCH_TOP - 6.0, 6.0), paint(WOOD_DARK, Kind::Wood), 1);
        }
    }
    p.cube(Vec3::new(x, BENCH_TOP - 24.0, -4.0), Vec3::new(92.0, 4.0, 34.0), paint(WOOD_DARK, Kind::Wood));
}

/// The two benches and what stands on them that never moves: a vise at the left end of the haft bench, a few shavings, a block for the wedge. Origin: the floor.
pub fn benches() -> Parts {
    let mut p = Parts::new();
    table(&mut p, HAFT_X);
    table(&mut p, MOUNT_X);
    // the vise: two jaws and a screw
    let vx = haft_base(40.0) - 4.0;
    p.cube(Vec3::new(vx, BENCH_TOP + 3.0, -6.0), Vec3::new(5.0, 6.0, 14.0), plain(IRON_DARK));
    p.cube(Vec3::new(vx - 5.0, BENCH_TOP + 3.0, -6.0), Vec3::new(5.0, 6.0, 14.0), plain(IRON));
    p.cylinder(Vec3::new(vx - 12.0, BENCH_TOP + 3.0, -6.0), Vec3::X, 0.9, 0.9, 12.0, 6, plain(IRON_DARK), true);
    // shavings and a mallet on the haft bench
    for (i, (dx, dz)) in [(-10.0, 12.0), (4.0, 14.0), (22.0, 10.0), (-30.0, 15.0)].into_iter().enumerate() {
        p.cube(Vec3::new(HAFT_X + dx, BENCH_TOP + 0.25, dz), Vec3::new(3.0 + i as f32, 0.5, 1.4), paint("#e8d8b8", Kind::Plain));
    }
    p.cylinder(Vec3::new(HAFT_X + 36.0, BENCH_TOP + 2.2, 13.0), Vec3::Z, 1.1, 1.1, 14.0, 6, paint(WOOD, Kind::Wood), true);
    p.cube(Vec3::new(HAFT_X + 36.0, BENCH_TOP + 2.2, 4.0), Vec3::new(5.0, 4.4, 6.0), paint(WOOD_DARK, Kind::Wood));
    // the mounting bench: a block for the wedge
    p.cube(Vec3::new(MOUNT_X + 40.0, BENCH_TOP + 1.2, 14.0), Vec3::new(8.0, 2.4, 6.0), paint(WOOD_DARK, Kind::Wood));
    p
}

/// The dummy: a post of oak standing on the floor in front of the mounting bench, with a gash for each blow it has taken (the deeper the blow the deeper the gash). Origin: the foot, middle.
pub fn dummy(gashes: &[f32]) -> Parts {
    let mut p = Parts::new();
    let height = BENCH_TOP + 12.0;
    p.cylinder(Vec3::ZERO, Vec3::Y, DUMMY_R + 1.5, DUMMY_R, height, 9, paint(WOOD_DARK, Kind::Wood), true);
    p.cube(Vec3::new(0.0, 2.0, 0.0), Vec3::new(DUMMY_R * 2.0 + 8.0, 4.0, DUMMY_R * 2.0 + 8.0), plain(IRON_DARK));
    let cut = paint("#2c2218", Kind::Plain);
    let pale = paint("#d8c8a0", Kind::Plain);
    for (n, depth) in gashes.iter().take(10).enumerate() {
        let y = height - 8.0 - n as f32 * 4.2;
        let d = 0.6 + depth.clamp(0.0, 1.6) * 2.4;
        p.cube(Vec3::new(-DUMMY_R + d / 2.0 - 0.4, y, 0.0), Vec3::new(d, 2.0, 7.0), cut);
        p.cube(Vec3::new(-DUMMY_R - 0.1, y + 1.4, 0.0), Vec3::new(0.4, 0.5, 7.4), pale);
    }
    p
}

/// A wedge of hard wood, driven into the end of the haft across the eye. Origin: the point, pointing down along -y.
pub fn wedge() -> Parts {
    let mut p = Parts::new();
    p.frustum(Vec3::ZERO, Vec2::new(0.1, 0.3), Vec2::new(0.9, 1.7), 3.6, paint("#c2b08a", Kind::Plain));
    p
}

/// The tool in the hand, in the frame of the cut: the edge that touches the wood is at the origin, the tool lies along x.
pub fn tool(tool: Tool) -> Parts {
    let mut p = Parts::new();
    let iron = plain("#a9b3b5");
    let grip = paint(WOOD_DARK, Kind::Wood);
    match tool {
        Tool::Knife => {
            p.cube(Vec3::new(0.0, 0.4, 0.0), Vec3::new(15.0, 0.8, 1.6), iron);
            for sign in [-1.0_f32, 1.0] {
                p.beam(Vec3::new(sign * 7.0, 0.8, 0.0), Vec3::new(sign * 9.0, 6.0, 0.0), 1.2, 1.2, Vec3::Z, plain(IRON));
                p.cylinder(Vec3::new(sign * 9.0, 6.0, 0.0), Vec3::new(sign * 0.35, 0.9, 0.0).normalize(), 1.2, 1.2, 7.0, 6, grip, true);
            }
        }
        Tool::Sand => {
            p.cube(Vec3::new(0.0, 0.8, 0.0), Vec3::new(8.0, 1.6, 5.0), paint("#d8c8a0", Kind::Plain));
            p.cube(Vec3::new(0.0, 2.2, 0.0), Vec3::new(6.0, 1.4, 4.0), paint(LEATHER, Kind::Plain));
        }
        Tool::Saw => {
            p.cube(Vec3::new(0.0, 4.0, 0.0), Vec3::new(26.0, 7.0, 0.4), iron);
            for i in 0..13 {
                p.cube(Vec3::new(-12.0 + i as f32 * 2.0, 0.3, 0.0), Vec3::new(1.0, 0.8, 0.5), plain(IRON_DARK));
            }
            p.cube(Vec3::new(15.5, 5.0, 0.0), Vec3::new(7.0, 5.5, 1.6), grip);
        }
    }
    p
}

/// A stick as a mesh: from the hand end at x = 0 to `length`, a ring of `K` points at each of `N` slices, coloured by the rings of the tree and darker where the grain tore. Angle 0 of the
/// stick looks up (the way the eye's length lies); the game turns it about x.
pub fn wood_mesh(wood: &Wood) -> Parts {
    let mut p = Parts::new();
    let kind = &SPECIES[wood.species.min(SPECIES.len() - 1)];
    let at = |i: usize, k: usize| -> Vec3 {
        let r = wood.r[i * K + k % K] as f32;
        let t = (k % K) as f32 / K as f32 * std::f32::consts::TAU;
        Vec3::new(i as f32 / (N - 1) as f32 * wood.length as f32, r * t.cos(), r * t.sin())
    };
    let colour = |i: usize, k: usize| -> [f32; 4] {
        let shade = (wood.ring_at(i, k % K) as f32 / 1.6).clamp(0.0, 1.0);
        let torn = wood.tear[i * K + k % K] as f32;
        let mix = |a: u8, b: u8| f32::from(a) * (1.0 - shade) + f32::from(b) * shade;
        let dim = 1.0 - 0.45 * torn.clamp(0.0, 1.0);
        let c = [mix(kind.light[0], kind.dark[0]) * dim, mix(kind.light[1], kind.dark[1]) * dim, mix(kind.light[2], kind.dark[2]) * dim];
        rgb([c[0] as u8, c[1] as u8, c[2] as u8], Kind::Plain)
    };
    let cols = (K + 1) as u32;
    for i in 0..N {
        for k in 0..=K {
            let a = at(i, k);
            // the normal of a tube points away from its axis
            let normal = Vec3::new(0.0, a.y, a.z).normalize_or_zero();
            let normal = if normal == Vec3::ZERO { Vec3::Y } else { normal };
            p.vertex(a, normal, Vec2::new(0.0, 0.0), colour(i, k));
        }
    }
    for i in 0..(N - 1) as u32 {
        for k in 0..K as u32 {
            let (a, b, c, d) = (i * cols + k, i * cols + k + 1, (i + 1) * cols + k, (i + 1) * cols + k + 1);
            p.index.extend([a, c, b, b, c, d]);
        }
    }
    // the two ends of the stick, flat, in the pale of fresh wood
    for (i, sign) in [(0usize, -1.0f32), (N - 1, 1.0)] {
        let centre = Vec3::new(at(i, 0).x, 0.0, 0.0);
        let first = p.len() as u32;
        let pale = rgb([kind.light[0].saturating_add(14), kind.light[1].saturating_add(12), kind.light[2].saturating_add(8)], Kind::Plain);
        p.vertex(centre, Vec3::X * sign, Vec2::ZERO, pale);
        for k in 0..K {
            p.vertex(at(i, k), Vec3::X * sign, Vec2::ZERO, pale);
        }
        for k in 0..K as u32 {
            let (a, b) = (first + 1 + k, first + 1 + (k + 1) % K as u32);
            if sign > 0.0 {
                p.index.extend([first, a, b]);
            } else {
                p.index.extend([first, b, a]);
            }
        }
    }
    p
}
