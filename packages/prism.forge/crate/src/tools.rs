//! The things of the workshop as meshes, in centimetres: the room, the hearth with its coals, flames and bellows, the anvil, the tub, the grindstone, the tongs, the hammer, the punch
//! and the chalk outline of the piece to reach. Each builder says where its origin is; the game puts it there. Colours are the city's palette.
use bevy::math::{Quat, Vec2, Vec3};

use crate::layout::*;
use crate::shape::{Kind, Parts, paint};

const IRON: &str = "#4f5a60";
const IRON_DARK: &str = "#33404a";
const IRON_LIGHT: &str = "#a9b3b5";
const STONE: &str = "#978362";
const STONE_DARK: &str = "#6f5d45";
const SOOT: &str = "#2a2622";
const WOOD: &str = "#8a6a46";
const WOOD_DARK: &str = "#5c4630";
const LEATHER: &str = "#6b4a32";

fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

fn plain(hex: &str) -> [f32; 4] {
    paint(hex, Kind::Plain)
}

/// The room: flagstones, the back wall of bricks with its beams, the side walls and what hangs on the wall (a rack of tools). Origin: the floor under the hearth.
pub fn room() -> Parts {
    let mut p = Parts::new();
    let (x0, x1) = ROOM_X;
    let width = x1 - x0;
    // under the slabs: the gaps between them must not show the sky
    p.cube(Vec3::new(x0 + width / 2.0, -6.0, (WALL_Z + ROOM_FRONT) / 2.0), Vec3::new(width + 40.0, 4.0, ROOM_FRONT - WALL_Z + 40.0), plain("#26221e"));
    // flagstones: rows of slabs of slightly different tones
    let mut row = 0;
    let mut z = WALL_Z;
    while z < ROOM_FRONT {
        let depth = 34.0 + hash(row, 1) * 14.0;
        let mut x = x0;
        let mut n = 0;
        while x < x1 {
            let w = 40.0 + hash(row * 31 + n, 2) * 30.0;
            let tone = hash(row * 31 + n, 3);
            let hex = if tone < 0.33 { "#4a3f33" } else if tone < 0.66 { "#5c4a3a" } else { "#6f5d45" };
            p.cube(Vec3::new(x + w / 2.0 - 0.6, -2.0, z + depth / 2.0 - 0.6), Vec3::new(w - 1.2, 4.0, depth - 1.2), plain(hex));
            x += w;
            n += 1;
        }
        z += depth;
        row += 1;
    }
    // the back wall: bricks up to the roof, a skirting of dark stone
    p.cube(Vec3::new(x0 + width / 2.0, 150.0, WALL_Z - 6.0), Vec3::new(width, 300.0, 12.0), paint("#c2b08a", Kind::Brick));
    p.cube(Vec3::new(x0 + width / 2.0, 7.0, WALL_Z + 1.5), Vec3::new(width, 14.0, 3.0), plain(STONE_DARK));
    // the wall of the left side
    p.cube(Vec3::new(x0 - 6.0, 150.0, (WALL_Z + ROOM_FRONT) / 2.0), Vec3::new(12.0, 300.0, ROOM_FRONT - WALL_Z), paint("#a89878", Kind::Brick));
    // posts and a beam across: dark wood
    let beam_y = 196.0;
    p.cube(Vec3::new(x0 + width / 2.0, beam_y, WALL_Z + 6.0), Vec3::new(width, 14.0, 12.0), paint(WOOD_DARK, Kind::Wood));
    for post in [x0 + 20.0, 60.0, 180.0, 300.0, 430.0, x1 - 20.0] {
        p.cube_grain(Vec3::new(post, 98.0, WALL_Z + 5.0), Vec3::new(12.0, 196.0, 10.0), paint(WOOD_DARK, Kind::Wood), 1);
    }
    // a bench along the wall between the hearth and the anvil
    p.cube(Vec3::new(ANVIL_X - 62.0, 36.0, WALL_Z + 14.0), Vec3::new(52.0, 5.0, 24.0), paint(WOOD, Kind::Wood));
    for x in [ANVIL_X - 84.0, ANVIL_X - 40.0] {
        p.cube_grain(Vec3::new(x, 17.0, WALL_Z + 14.0), Vec3::new(5.0, 34.0, 20.0), paint(WOOD_DARK, Kind::Wood), 1);
    }
    // a rack on the wall over the anvil: a rail and the tools hung on it
    let rack_y = 128.0;
    p.cube_grain(Vec3::new(ANVIL_X + 8.0, rack_y, WALL_Z + 3.0), Vec3::new(120.0, 5.0, 4.0), paint(WOOD_DARK, Kind::Wood), 0);
    for (i, x) in [ANVIL_X - 36.0, ANVIL_X - 12.0, ANVIL_X + 16.0, ANVIL_X + 44.0].into_iter().enumerate() {
        let long = 34.0 + hash(i as u32, 9) * 10.0;
        p.cube_grain(Vec3::new(x, rack_y - 4.0 - long / 2.0, WALL_Z + 6.0), Vec3::new(2.4, long, 2.4), paint(WOOD, Kind::Wood), 1);
        match i {
            0 | 2 => p.cube(Vec3::new(x, rack_y - 8.0, WALL_Z + 6.0), Vec3::new(8.0, 5.0, 3.6), plain(IRON)),
            _ => {
                p.beam(Vec3::new(x - 3.0, rack_y - 4.0 - long, WALL_Z + 6.0), Vec3::new(x - 1.0, rack_y - 4.0, WALL_Z + 6.0), 1.4, 1.4, Vec3::Z, plain(IRON));
                p.beam(Vec3::new(x + 3.0, rack_y - 4.0 - long, WALL_Z + 6.0), Vec3::new(x + 1.0, rack_y - 4.0, WALL_Z + 6.0), 1.4, 1.4, Vec3::Z, plain(IRON));
            }
        }
    }
    // sacks of charcoal at the end of the room
    for (i, x) in [-120.0, -98.0].into_iter().enumerate() {
        p.lump(Vec3::new(x, 12.0, WALL_Z + 22.0 + i as f32 * 14.0), Vec3::new(16.0, 14.0, 13.0), 40 + i as u32, plain("#4a3f33"));
    }
    p
}

/// The hearth: a table of stone with a rim round the bed of coals, the chimney breast against the wall with its dark mouth and its lintel. Origin: the floor under its middle.
pub fn hearth() -> Parts {
    let mut p = Parts::new();
    let brick = |hex: &str| paint(hex, Kind::Brick);
    p.cube(Vec3::new(-6.0, 20.0, -6.0), Vec3::new(140.0, 40.0, 78.0), brick(STONE));
    let (bx, bz) = (BED_X, BED_Z);
    let rim = HEARTH_TOP - BED_Y + 1.0;
    let rim_y = BED_Y + rim / 2.0 - 0.5;
    p.cube(Vec3::new(bx.0 - 6.0, rim_y, (bz.0 + bz.1) / 2.0), Vec3::new(12.0, rim, bz.1 - bz.0 + 12.0), plain(SOOT));
    p.cube(Vec3::new(bx.1 + 6.0, rim_y, (bz.0 + bz.1) / 2.0), Vec3::new(12.0, rim, bz.1 - bz.0 + 12.0), plain(SOOT));
    p.cube(Vec3::new((bx.0 + bx.1) / 2.0, rim_y, bz.1 + 6.0), Vec3::new(bx.1 - bx.0, rim, 12.0), plain(SOOT));
    p.cube(Vec3::new((bx.0 + bx.1) / 2.0, BED_Y - 2.0, (bz.0 + bz.1) / 2.0), Vec3::new(bx.1 - bx.0, 4.0, bz.1 - bz.0), plain("#1a1416"));
    // the chimney breast: bricks from the back rim up, the mouth dark with soot
    let top = 300.0;
    p.cube(Vec3::new(9.0, (HEARTH_TOP + top) / 2.0, WALL_Z + 20.0), Vec3::new(92.0, top - HEARTH_TOP, 40.0), brick("#6f5d45"));
    p.cube(Vec3::new(8.0, 88.0, bz.0 - 1.5), Vec3::new(60.0, 74.0, 1.2), plain("#15110f"));
    p.cube_grain(Vec3::new(8.0, 128.0, bz.0 - 4.0), Vec3::new(76.0, 10.0, 10.0), paint(WOOD_DARK, Kind::Wood), 0);
    p.cube(Vec3::new(8.0, 170.0, bz.0 - 20.5), Vec3::new(46.0, 80.0, 0.6), plain("#3a2f28"));
    // the left of the table carries the bellows: a plank
    p.cube_grain(Vec3::new(-70.0, HEARTH_TOP - 1.0, -26.0), Vec3::new(48.0, 3.0, 30.0), paint(WOOD, Kind::Wood), 0);
    // a heap of charcoal in front
    p.lump(Vec3::new(62.0, 4.0, 24.0), Vec3::new(14.0, 9.0, 12.0), 5, plain("#2a2622"));
    p.lump(Vec3::new(76.0, 3.0, 12.0), Vec3::new(10.0, 7.0, 9.0), 6, plain("#33261f"));
    p
}

/// The coals: one lump each. `lumps` says where each is and which vertices are its own, so that the glow can be repainted without rebuilding.
pub struct Coals {
    pub parts: Parts,
    pub lumps: Vec<Lump>,
}

#[derive(Clone, Copy, Debug)]
pub struct Lump {
    pub x: f32,
    pub z: f32,
    pub seed: f32,
    pub first: usize,
    pub end: usize,
}

/// How many lumps of coal lie in the bed.
const COALS: u32 = 96;

pub fn coals() -> Coals {
    let mut p = Parts::new();
    let mut lumps = vec![];
    let (bx, bz) = (BED_X, BED_Z);
    for i in 0..COALS {
        let u = hash(i, 11);
        let v = hash(i, 12);
        let (x, z) = (bx.0 + 3.0 + u * (bx.1 - bx.0 - 6.0), bz.0 + 3.0 + v * (bz.1 - bz.0 - 6.0));
        let size = 2.4 + hash(i, 13) * 2.3;
        let first = p.len();
        p.lump(Vec3::new(x, BED_Y + 2.6 + hash(i, 14) * 3.6, z), Vec3::new(size * 1.2, size * 0.8, size), 100 + i, paint("#c8583a", Kind::Light));
        lumps.push(Lump { x, z, seed: hash(i, 15), first, end: p.len() });
    }
    Coals { parts: p, lumps }
}

/// The colour of a glowing thing at a temperature (degrees): the same ramp as the bar, as a light.
pub fn glow(t: f32) -> [f32; 4] {
    let c = prism_smithing::heat_colour(f64::from(t));
    crate::shape::rgb([c[0], c[1], c[2]], Kind::Light)
}

/// Repaints the coals: hotter where the bar lies and when the fire is blown, flickering by time, and breathing with the bellows. `bar` is the stretch of the bed (x) the bar
/// covers; `breath` is how far the bellows are pressed (0 to 1, 0.5 at rest): the bed brightens in a wave from the nozzle as the air goes in.
pub fn glow_coals(coals: &Coals, colours: &mut [[f32; 4]], fire_heat: f32, bellows: f32, time: f32, bar: Option<(f32, f32)>, breath: f32) {
    let push = (breath - 0.5) * 2.0 * bellows;
    let idle = 0.5 + 0.5 * (time * 0.9).sin();
    for lump in &coals.lumps {
        let near = bar.map_or(0.0, |(a, b)| {
            let d = if lump.x < a { a - lump.x } else if lump.x > b { lump.x - b } else { 0.0 };
            (1.0 - d / 16.0).clamp(0.0, 1.0)
        });
        let flicker = (time * (2.0 + lump.seed * 3.0) + lump.seed * 40.0).sin() * 0.5 + 0.5;
        let ember = 0.5 + 0.5 * flicker;
        let middle = 1.0 - (((lump.x - 8.0) / 34.0).powi(2) + (lump.z / 30.0).powi(2)).min(1.0);
        // the wave of air runs from the left (the nozzle) over the bed
        let wave = (0.5 + 0.5 * (lump.x * 0.12 - time * 6.0).sin()) * push.max(0.0);
        let t = 470.0 + (fire_heat - 930.0) * 0.25 + (middle * 200.0 + near * 90.0 + bellows * 140.0 + idle * 30.0) * ember + push * 110.0 + wave * 70.0 + lump.seed * 60.0;
        let c = glow(t.clamp(480.0, 840.0));
        for v in &mut colours[lump.first..lump.end] {
            *v = c;
        }
    }
}

/// The flames over the coals: upright cards that the game draws with a flame material (a shader that scrolls a noise up each card and cuts the flame out of it). Each card is a
/// quad standing on the bed, `uv.x` across it and `uv.y` up it (0 at the foot, 1 at the top of the tallest flame it can hold); its vertex colour carries three numbers for the
/// shader: `r` its own seed, `g` how tall its flame stands against the others, `b` how wide. Origin: the floor under the hearth. Nothing moves here: the shader does it.
pub fn flame_cards() -> Parts {
    let mut p = Parts::new();
    let (bx, bz) = (BED_X, BED_Z);
    // (row depth from the back of the bed 0..1, cards in the row, height, width, how tall its flames are against the rest)
    let rows: [(f32, u32, f32, f32, f32); 3] = [(0.10, 6, 24.0, 10.0, 1.0), (0.50, 4, 17.0, 9.0, 0.8), (0.92, 5, 8.0, 7.5, 0.5)];
    let mut n = 0;
    for (depth, count, height, width, tall) in rows {
        for k in 0..count {
            let u = (k as f32 + 0.5 + (hash(n, 61) - 0.5) * 0.7) / count as f32;
            let x = bx.0 + 4.0 + u * (bx.1 - bx.0 - 8.0);
            let z = bz.0 + 3.0 + (depth + (hash(n, 62) - 0.5) * 0.08) * (bz.1 - bz.0 - 6.0);
            let yaw = (hash(n, 63) - 0.5) * 1.1;
            let h = height * (0.8 + 0.4 * hash(n, 64));
            let w = width * (0.8 + 0.4 * hash(n, 65));
            let colour = [hash(n, 66), tall * (0.85 + 0.3 * hash(n, 67)), hash(n, 68), 0.0];
            let base = Vec3::new(x, BED_Y + 7.0, z);
            let side = Quat::from_rotation_y(yaw) * Vec3::X * (w / 2.0);
            p.quad(
                [base - side, base + side, base + side + Vec3::Y * h, base - side + Vec3::Y * h],
                Quat::from_rotation_y(yaw) * Vec3::Z,
                [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0)],
                colour,
            );
            n += 1;
        }
    }
    p
}

/// The quad the aim ring is drawn on: flat, a unit radius (two across), uv 0 to 1. The game scales it to the ring's radius and draws a ring on it with a shader.
pub fn aim_quad() -> Parts {
    let mut p = Parts::new();
    let c = [Vec3::new(-1.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 1.0), Vec3::new(1.0, 0.0, -1.0), Vec3::new(-1.0, 0.0, -1.0)];
    p.quad(c, Vec3::Y, [Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)], [1.0, 1.0, 1.0, 0.0]);
    p
}

/// The bellows: a lower board, an upper board that swings on a hinge at the back, the leather between and the lever. `k` is how pressed they are (0 open, 1 shut).
/// Origin: the middle of the lower board's front (the nozzle's end).
pub fn bellows(k: f32) -> Parts {
    let mut p = Parts::new();
    let board = paint(WOOD, Kind::Wood);
    let rim = paint(WOOD_DARK, Kind::Wood);
    let leather = plain("#4a3a2a");
    let open = (1.0 - k) * 15.0_f32.to_radians();
    p.cube_grain(Vec3::new(-18.0, 1.5, 0.0), Vec3::new(36.0, 3.0, 22.0), board, 0);
    let mut up = Parts::new();
    up.cube_grain(Vec3::new(18.0, 1.5, 0.0), Vec3::new(36.0, 3.0, 22.0), rim, 0);
    up.beam(Vec3::new(-10.0, 3.0, 0.0), Vec3::new(36.0, 3.0, 0.0), 3.0, 3.0, Vec3::Y, board);
    up.place(0, Quat::from_rotation_z(open), Vec3::ZERO);
    up.shift(Vec3::new(-36.0, 6.5, 0.0));
    p.append(up);
    let top_front = Vec3::new(-36.0 + 36.0 * open.cos(), 6.5 + 36.0 * open.sin(), 0.0);
    for side in [-1.0_f32, 1.0] {
        let z = side * 11.0;
        let fold = 2.0 + 3.0 * (1.0 - k);
        let (low_a, low_b) = (Vec3::new(-36.0, 3.0, z), Vec3::new(0.0, 3.0, z));
        let (up_a, up_b) = (Vec3::new(-36.0, 6.5, z), Vec3::new(top_front.x, top_front.y, z));
        let mid_a = (low_a + up_a) / 2.0 + Vec3::new(0.0, 0.0, side * fold);
        let mid_b = (low_b + up_b) / 2.0 + Vec3::new(0.0, 0.0, side * fold);
        let n = Vec3::new(0.0, 0.0, side);
        p.quad([low_a, low_b, mid_b, mid_a], n, [Vec2::ZERO; 4], leather);
        p.quad([mid_a, mid_b, up_b, up_a], n, [Vec2::ZERO; 4], leather);
    }
    p.cylinder(Vec3::new(0.0, 4.0, 0.0), Vec3::X, 2.6, 1.3, 26.0, 8, plain(IRON), true);
    p
}

/// The anvil on its stump. Origin: the floor under its middle.
pub fn anvil() -> Parts {
    let mut p = Parts::new();
    let iron = plain(IRON);
    let dark = plain(IRON_DARK);
    p.cylinder(Vec3::ZERO, Vec3::Y, 24.0, 22.0, 50.0, 10, paint("#6f5640", Kind::Wood), true);
    for y in [10.0, 40.0] {
        p.cylinder(Vec3::new(0.0, y, 0.0), Vec3::Y, 24.5, 24.5, 2.4, 10, dark, false);
    }
    p.slab(Vec3::new(0.0, 53.0, 0.0), Vec3::new(46.0, 6.0, 27.0), iron, plain("#6a757b"));
    p.frustum(Vec3::new(0.0, 56.0, 0.0), Vec2::new(24.0, 16.0), Vec2::new(18.0, 13.0), 14.0, dark);
    p.slab(Vec3::new(0.0, 74.0, 0.0), Vec3::new(70.0, 8.0, 17.0), iron, plain("#808c90"));
    p.cube(Vec3::new(-35.5, 72.0, 0.0), Vec3::new(5.0, 4.0, 15.0), dark);
    p.cylinder(Vec3::new(35.0, 70.0, 0.0), Vec3::X, 8.2, 1.6, 42.0, 10, iron, true);
    p.quad([Vec3::new(-26.0, 78.05, 2.5), Vec3::new(-21.0, 78.05, 2.5), Vec3::new(-21.0, 78.05, -2.5), Vec3::new(-26.0, 78.05, -2.5)], Vec3::Y, [Vec2::ZERO; 4], plain("#15110f"));
    p.quad([Vec3::new(-14.0, 78.05, 1.0), Vec3::new(-11.5, 78.05, 1.0), Vec3::new(-11.5, 78.05, -1.0), Vec3::new(-14.0, 78.05, -1.0)], Vec3::Y, [Vec2::ZERO; 4], plain("#15110f"));
    p
}

/// The tub: a barrel with iron hoops, open at the top. Origin: the floor under its middle. The water is a separate mesh (`water`).
pub fn tub() -> Parts {
    let mut p = Parts::new();
    p.cylinder(Vec3::ZERO, Vec3::Y, TUB_RADIUS, TUB_RADIUS - 1.5, 58.0, 14, paint(WOOD, Kind::Wood), false);
    for y in [6.0, 26.0, 46.0] {
        p.cylinder(Vec3::new(0.0, y, 0.0), Vec3::Y, TUB_RADIUS + 0.7 - y * 0.012, TUB_RADIUS + 0.7 - y * 0.012, 3.0, 14, plain(IRON_DARK), false);
    }
    p.ring(Vec3::new(0.0, 58.2, 0.0), TUB_RADIUS - 3.4, TUB_RADIUS - 0.4, 14, paint(WOOD_DARK, Kind::Wood));
    p.cylinder(Vec3::new(0.0, WATER_Y, 0.0), Vec3::Y, TUB_RADIUS - 3.4, TUB_RADIUS - 3.4, 8.2, 14, plain("#33261f"), false);
    p.cylinder(Vec3::ZERO, Vec3::Y, TUB_RADIUS - 5.0, TUB_RADIUS - 5.0, 20.0, 14, plain("#1a1416"), true);
    p
}

/// The water of the tub: a disc with a few lighter rings that spread out. `ripple` is how disturbed it is (0 calm, 1 just dipped). Origin: the floor under the tub.
pub fn water(time: f32, ripple: f32) -> Parts {
    let mut p = Parts::new();
    let y = WATER_Y;
    let r = TUB_RADIUS - 3.4;
    let sides = 16;
    p.disc(Vec3::new(0.0, y, 0.0), r, sides, plain("#2f5a74"));
    for k in 0..3 {
        let phase = (time * 0.35 * (1.0 + ripple * 2.0) + k as f32 * 0.33) % 1.0;
        let radius = (0.15 + phase * 0.8) * r;
        let width = 1.0 + ripple * 1.2;
        let c = if phase < 0.5 { "#3f8a98" } else { "#2f5a74" };
        if radius + width < r {
            p.ring(Vec3::new(0.0, y + 0.08, 0.0), radius, radius + width, sides, plain(c));
        }
    }
    p.quad([Vec3::new(-14.0, y + 0.1, 8.0), Vec3::new(-6.0, y + 0.1, 8.0), Vec3::new(-6.0, y + 0.1, 6.5), Vec3::new(-14.0, y + 0.1, 6.5)], Vec3::Y, [Vec2::ZERO; 4], plain("#7cc3b9"));
    p
}

/// The frame of the grindstone: two legs, a trough of water under the roller and the crank. Origin: the floor under the middle of the roller.
pub fn grindstone_frame() -> Parts {
    let mut p = Parts::new();
    let wood = paint(WOOD_DARK, Kind::Wood);
    for x in [-ROLLER_HALF - 8.0, ROLLER_HALF + 8.0] {
        for z in [-13.0, 13.0] {
            p.beam(Vec3::new(x, 0.0, z * 1.5), Vec3::new(x, ROLLER_Y + 2.0, z * 0.45), 6.0, 6.0, Vec3::X, wood);
        }
        p.cube_grain(Vec3::new(x, ROLLER_Y + 4.0, 0.0), Vec3::new(8.0, 6.0, 22.0), paint(WOOD, Kind::Wood), 2);
    }
    p.cube(Vec3::new(0.0, 33.0, 0.0), Vec3::new(2.0 * ROLLER_HALF + 8.0, 5.0, 28.0), paint(WOOD, Kind::Wood));
    for z in [-14.0, 14.0] {
        p.cube(Vec3::new(0.0, 38.0, z), Vec3::new(2.0 * ROLLER_HALF + 8.0, 6.0, 3.0), paint(WOOD, Kind::Wood));
    }
    p.quad([Vec3::new(-ROLLER_HALF, 36.2, 12.0), Vec3::new(ROLLER_HALF, 36.2, 12.0), Vec3::new(ROLLER_HALF, 36.2, -12.0), Vec3::new(-ROLLER_HALF, 36.2, -12.0)], Vec3::Y, [Vec2::ZERO; 4], plain("#2f5a74"));
    p.cylinder(Vec3::new(-ROLLER_HALF - 12.0, ROLLER_Y, 0.0), Vec3::X, 2.0, 2.0, 2.0 * ROLLER_HALF + 28.0, 8, plain(IRON), true);
    p.beam(Vec3::new(ROLLER_HALF + 14.0, ROLLER_Y, 0.0), Vec3::new(ROLLER_HALF + 14.0, ROLLER_Y - 12.0, 10.0), 2.4, 2.4, Vec3::X, plain(IRON));
    p.cylinder(Vec3::new(ROLLER_HALF + 14.0, ROLLER_Y - 12.0, 10.0), Vec3::X, 1.8, 1.8, 10.0, 8, paint(WOOD, Kind::Wood), true);
    p
}

/// The roller of the grindstone, with facets of different tones so that its turning shows. Origin: the middle of its axis, along x.
pub fn roller() -> Parts {
    let mut p = Parts::new();
    let sides = 14;
    for i in 0..sides {
        let (a, b) = (i as f32 / sides as f32 * std::f32::consts::TAU, (i + 1) as f32 / sides as f32 * std::f32::consts::TAU);
        let tone = hash(i, 77);
        let hex = if i % 2 == 0 { "#c2b08a" } else if tone < 0.5 { "#6f5d45" } else { "#978362" };
        let c = plain(hex);
        let q = |t: f32, x: f32| Vec3::new(x, t.cos() * ROLLER_R, t.sin() * ROLLER_R);
        let mid = (a + b) / 2.0;
        p.quad([q(a, -ROLLER_HALF), q(b, -ROLLER_HALF), q(b, ROLLER_HALF), q(a, ROLLER_HALF)], Vec3::new(0.0, mid.cos(), mid.sin()), [Vec2::ZERO; 4], c);
    }
    for (x, n) in [(-ROLLER_HALF, -Vec3::X), (ROLLER_HALF, Vec3::X)] {
        let mid = p.vertex(Vec3::new(x, 0.0, 0.0), n, Vec2::ZERO, plain("#6f5d45"));
        let ring = p.len() as u32;
        for i in 0..sides {
            let a = i as f32 / sides as f32 * std::f32::consts::TAU;
            p.vertex(Vec3::new(x, a.cos() * ROLLER_R, a.sin() * ROLLER_R), n, Vec2::ZERO, plain("#6f5d45"));
        }
        for i in 0..sides as u32 {
            let (a, b) = (ring + i, ring + (i + 1) % sides as u32);
            if x < 0.0 {
                p.index.extend([mid, b, a]);
            } else {
                p.index.extend([mid, a, b]);
            }
        }
    }
    p
}

/// The tongs, in the frame of the bar: origin at the base end of the bar on its bottom, x along the bar. The jaws hold the first centimetres, the handles go back and a gloved fist
/// closes on them. `gap` is half the width of the bar there.
pub fn tongs(gap: f32) -> Parts {
    let mut p = Parts::new();
    let iron = plain(IRON);
    let glove = plain(LEATHER);
    for side in [-1.0_f32, 1.0] {
        let jaw = gap + 0.9;
        p.beam(Vec3::new(7.0, 1.4, side * jaw), Vec3::new(-2.0, 1.4, side * (jaw + 0.4)), 1.6, 2.8, Vec3::Y, iron);
        p.beam(Vec3::new(-2.0, 1.4, side * (jaw + 0.4)), Vec3::new(-14.0, 2.2, side * 2.4), 1.8, 2.4, Vec3::Y, iron);
        p.beam(Vec3::new(-14.0, 2.2, side * 2.4), Vec3::new(-32.0, 4.0, -side * 2.0), 1.6, 1.6, Vec3::Y, iron);
        p.cylinder(Vec3::new(-32.0, 4.0, -side * 2.0), Vec3::NEG_X, 1.1, 1.1, 5.0, 6, iron, true);
    }
    p.cylinder(Vec3::new(-8.0, 0.0, 0.0), Vec3::Y, 1.3, 1.3, 3.6, 8, plain(IRON_LIGHT), true);
    p.cube(Vec3::new(-41.0, 4.2, 0.0), Vec3::new(11.0, 6.4, 7.0), glove);
    p.cube(Vec3::new(-40.0, 8.0, 0.0), Vec3::new(7.0, 2.0, 6.0), glove);
    p.beam(Vec3::new(-47.0, 5.0, 1.0), Vec3::new(-62.0, 14.0, 20.0), 6.5, 6.0, Vec3::Y, plain("#4a3f33"));
    p
}

/// The hammer's head with its haft, in the frame of the blow: the face that strikes is at the origin, the head goes up along y, the haft goes back along +z (towards the hand).
/// `face`: 0 flat, 1 cross-peen (the edge across the bar), 2 straight peen (the edge along the bar).
pub fn hammer(face: usize) -> Parts {
    let mut p = Parts::new();
    let head = plain("#5b6870");
    let steel = plain("#a9b3b5");
    let wood = paint(WOOD, Kind::Wood);
    let (w, len) = (5.4, 15.0);
    match face {
        1 | 2 => {
            let tip = if face == 1 { Vec2::new(0.7, w) } else { Vec2::new(w, 0.7) };
            p.frustum(Vec3::ZERO, tip, Vec2::new(w, w), 4.2, steel);
            p.cube(Vec3::new(0.0, 4.2 + (len - 6.2) / 2.0, 0.0), Vec3::new(w, len - 6.2, w), head);
            p.frustum(Vec3::new(0.0, len - 2.0, 0.0), Vec2::new(w, w), Vec2::new(3.6, 3.6), 2.0, head);
        }
        _ => {
            p.frustum(Vec3::ZERO, Vec2::new(w - 0.4, w - 0.4), Vec2::new(w, w), 1.2, steel);
            p.cube(Vec3::new(0.0, 1.2 + (len - 4.2) / 2.0, 0.0), Vec3::new(w, len - 4.2, w), head);
            p.frustum(Vec3::new(0.0, len - 3.0, 0.0), Vec2::new(w, w), Vec2::new(2.6, 2.6), 3.0, head);
        }
    }
    p.cylinder(Vec3::new(0.0, len / 2.0 + 0.3, -3.0), Vec3::Z, 1.5, 1.5, 46.0, 7, wood, true);
    p.cylinder(Vec3::new(0.0, len / 2.0 + 0.3, 40.0), Vec3::Z, 1.9, 1.9, 6.0, 7, plain(LEATHER), true);
    p
}

/// A punch, in the frame of the blow: its tip at the origin, standing up along y.
pub fn punch() -> Parts {
    let mut p = Parts::new();
    let steel = plain("#7a8589");
    p.frustum(Vec3::ZERO, Vec2::new(0.9, 0.9), Vec2::new(2.6, 2.6), 7.0, steel);
    p.cylinder(Vec3::new(0.0, 7.0, 0.0), Vec3::Y, 1.5, 1.4, 20.0, 7, steel, true);
    p.cylinder(Vec3::new(0.0, 27.0, 0.0), Vec3::Y, 2.6, 1.8, 2.5, 7, plain(IRON_DARK), true);
    p
}

/// The chalk outline of the piece to reach, drawn on the face of the anvil beside the bar: a dashed line round the target (`profile`: fractions along 0..1 and half widths),
/// `length` long, from the base end of the bar. Origin: the base end of the bar, on the face.
pub fn chalk(length: f32, profile: &[(f32, f32)]) -> Parts {
    let mut p = Parts::new();
    let c = paint("#e8e0c0", Kind::Light);
    let half = |f: f32| {
        let mut last = (0.0, profile.first().map_or(0.0, |p| p.1));
        for &(t, w) in profile {
            if f <= t {
                let span = (t - last.0).max(1e-6);
                return last.1 + (w - last.1) * (f - last.0) / span;
            }
            last = (t, w);
        }
        last.1
    };
    let steps = (length / 1.6).ceil().max(4.0) as usize;
    let y = 0.12;
    for side in [-1.0_f32, 1.0] {
        for i in (0..steps).step_by(2) {
            let (f0, f1) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
            p.beam(Vec3::new(f0 * length, y, side * half(f0)), Vec3::new(f1 * length, y, side * half(f1)), 0.45, 0.2, Vec3::Y, c);
        }
    }
    let tip = half(1.0);
    p.beam(Vec3::new(length, y, -tip - 1.0), Vec3::new(length, y, tip + 1.0), 0.45, 0.2, Vec3::Y, c);
    p
}

/// A lantern hanging on a short chain: a dark cage with a flame in it. Origin: the hook.
pub fn lantern() -> Parts {
    let mut p = Parts::new();
    let cage = plain(SOOT);
    p.cylinder(Vec3::ZERO, Vec3::NEG_Y, 0.4, 0.4, 14.0, 4, plain(IRON_DARK), false);
    p.cube(Vec3::new(0.0, -15.0, 0.0), Vec3::new(8.0, 1.6, 8.0), cage);
    p.cube(Vec3::new(0.0, -21.0, 0.0), Vec3::new(5.0, 9.0, 5.0), paint("#ffd98a", Kind::Light));
    p.cube(Vec3::new(0.0, -26.5, 0.0), Vec3::new(8.0, 1.6, 8.0), cage);
    for (x, z) in [(-3.6, -3.6), (3.6, -3.6), (3.6, 3.6), (-3.6, 3.6)] {
        p.cube(Vec3::new(x, -21.0, z), Vec3::new(0.9, 12.0, 0.9), cage);
    }
    p
}
