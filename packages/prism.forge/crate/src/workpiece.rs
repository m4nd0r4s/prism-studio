//! The bar as a mesh: rings of vertices across its width at each boundary between two slices, a top that follows the thickness of every strip, flat bottom, side walls and end caps,
//! coloured by heat (a glow above red heat, the colours of tempering below it). In the frame of the bar: x along it from the base end, y up from its bottom, z across (the sim's y).
//! Lengths are centimetres, as the sim's.
use bevy::math::{Vec2, Vec3};
use prism_smithing::bar::{Bar, M, N};
use prism_smithing::heat_colour;

use crate::shape::{Kind, Parts, rgb};

/// How dark the iron is where it does not glow: the grey of the ramp is a pale strip against flames and stone, so it is taken down to the dark iron of the tools.
const DARK_IRON: f32 = 0.6;

/// The colour of one place of the bar: a heat colour above red heat (cherry, orange, yellow, white), dark iron below it with the colours of tempering kept. `shade` darkens the sides.
pub fn heat_paint(t: f64, hard: f64, crack: f64, shade: f32) -> [f32; 4] {
    let mut c = heat_colour(t);
    if hard > 0.5 && t < 450.0 {
        c = [c[0].saturating_sub(10), c[1].saturating_add(4), c[2].saturating_add(18), 255];
    }
    let glows = t >= 560.0 && crack < 0.5;
    let k = |v: u8, s: f32| (f32::from(v) * s).clamp(0.0, 255.0) as u8;
    // the colours of tempering (straw, purple, blue) keep their brightness; the rest of the cold iron goes dark
    let tempered = (((t - 180.0) / 120.0).clamp(0.0, 1.0) * (1.0 - ((t - 340.0) / 100.0).clamp(0.0, 1.0))) as f32;
    let s = shade * (1.0 - 0.8 * crack as f32) * if glows { 1.0 } else { DARK_IRON + 0.5 * tempered };
    let rgb3 = [k(c[0], s), k(c[1], s), k(c[2], s)];
    rgb(rgb3, Kind::Iron)
}

/// The uv of an end cap: like a wall, 1 plus how far up (the corners of `quad` run foot, foot, top, top).
const CAP_UV: [Vec2; 4] = [Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 0.0)];

/// A glowing bar is a little cooler towards the tongs (they draw heat off): its colour runs from cherry at the hand to the full heat at the free end, degrees.
const GRADIENT: f64 = 170.0;

/// A band across the bar of a pale colour, where the water will reach.
const MARK: [u8; 3] = [232, 224, 192];

/// The mesh of the bar. `mark`: a place along the bar (cm from the base end) to show as a pale band across it (the line the water will reach).
pub fn mesh(bar: &Bar, mark: Option<f64>) -> Parts {
    // the rings: the axis at each boundary between slices and the way it points there
    let mut axis = Vec::with_capacity(N + 1);
    let (mut x, mut y, mut a) = (0.0f64, 0.0f64, 0.0f64);
    axis.push((x, y, a));
    for i in 0..N {
        a += bar.ang[i] / 2.0;
        x += a.cos() * bar.ds[i];
        y += a.sin() * bar.ds[i];
        a += bar.ang[i] / 2.0;
        axis.push((x, y, a));
    }
    // across each ring: the edges of the strips and the thickness on each edge, the mean of the two slices that meet there
    let slice = |b: usize| -> [usize; 2] { [b.saturating_sub(1), b.min(N - 1)] };
    let mut edge = vec![[0.0f64; M + 1]; N + 1];
    let mut high = vec![[0.0f64; M + 1]; N + 1];
    let mut heat = vec![0.0f64; N + 1];
    let mut hard = vec![0.0f64; N + 1];
    let mut crack = vec![0.0f64; N + 1];
    for b in 0..=N {
        for i in slice(b) {
            let mut e = bar.y0[i];
            for k in 0..=M {
                edge[b][k] += e / 2.0;
                let thick = if k == 0 { bar.h(i, 0) } else if k == M { bar.h(i, M - 1) } else { (bar.h(i, k - 1) + bar.h(i, k)) / 2.0 };
                high[b][k] += thick / 2.0;
                if k < M {
                    e += bar.dy[i * M + k];
                }
            }
            heat[b] += bar.t[i] / 2.0;
            hard[b] += bar.hard[i] / 2.0;
            crack[b] = crack[b].max(bar.crack[i]);
        }
    }
    // the eye: a dark recess where it is, as deep as the gap
    let eye_slice = bar.eye.as_ref().map(|e| e.at);
    let eye_dark = |b: usize, k: usize| -> f64 {
        let Some(at) = eye_slice else { return 0.0 };
        let i = b.min(N - 1);
        if (i as f64 - at).abs() > 12.0 {
            return 0.0;
        }
        let gap = bar.eye_gap(i, 1.0).max(bar.eye_gap(i, -1.0));
        let centre = (M as f64) / 2.0;
        if gap > 0.12 && (k as f64 - centre).abs() < 2.6 { (gap / 0.8).min(1.0) } else { 0.0 }
    };
    let mark_b = mark.map(|m| bar.index(m.clamp(0.0, bar.length())));
    let top_at = |b: usize, k: usize| -> Vec3 {
        let (ax, ay, an) = axis[b];
        let e = edge[b][k];
        let h = high[b][k] * (1.0 - 0.7 * eye_dark(b, k));
        Vec3::new((ax - an.sin() * e) as f32, h as f32, (ay + an.cos() * e) as f32)
    };
    let colour = |b: usize, k: usize, shade: f32| -> [f32; 4] {
        if mark_b.is_some_and(|m| (b as f64 - m).abs() < 1.2) {
            return rgb(MARK, Kind::Light);
        }
        let dark = eye_dark(b, k) as f32;
        // a glowing bar is hottest along its middle: the edges a step cooler make a band of heat on the top, and the sides are darker
        let rim = if k == 0 || k == M { 120.0 } else if k == 1 || k == M - 1 { 45.0 } else { 0.0 };
        heat_paint(if heat[b] > 640.0 { heat[b] - rim - GRADIENT * (1.0 - b as f64 / N as f64).powi(2) } else { heat[b] }, hard[b], crack[b], shade * (1.0 - 0.8 * dark))
    };
    let mut p = Parts::new();
    let rows = (M + 1) as u32;
    // the top: smooth normals from the neighbours
    let first = p.len() as u32;
    for b in 0..=N {
        for k in 0..=M {
            let along = top_at((b + 1).min(N), k) - top_at(b.saturating_sub(1), k);
            let across = top_at(b, (k + 1).min(M)) - top_at(b, k.saturating_sub(1));
            let n = across.cross(along).normalize_or_zero();
            let n = if n == Vec3::ZERO { Vec3::Y } else { n };
            let shade = if k == 0 || k == M { 0.8 } else { 1.0 };
            p.vertex(top_at(b, k), n, Vec2::new(0.0, k.min(M - k) as f32), colour(b, k, shade));
        }
    }
    for b in 0..N as u32 {
        for k in 0..M as u32 {
            let (a, bb, c, d) = (first + b * rows + k, first + b * rows + k + 1, first + (b + 1) * rows + k, first + (b + 1) * rows + k + 1);
            p.index.extend([a, bb, c, bb, d, c]);
        }
    }
    // the bottom, flat
    let bottom = p.len() as u32;
    for b in 0..=N {
        for k in 0..=M {
            let t = top_at(b, k);
            p.vertex(Vec3::new(t.x, 0.0, t.z), -Vec3::Y, Vec2::ZERO, colour(b, k, 0.5));
        }
    }
    for b in 0..N as u32 {
        for k in 0..M as u32 {
            let (a, bb, c, d) = (bottom + b * rows + k, bottom + b * rows + k + 1, bottom + (b + 1) * rows + k, bottom + (b + 1) * rows + k + 1);
            p.index.extend([a, c, bb, bb, c, d]);
        }
    }
    // the two side walls, flat shaded
    for k in [0usize, M] {
        let outward = if k == 0 { 1.0 } else { -1.0 };
        for b in 0..N {
            let (t0, t1) = (top_at(b, k), top_at(b + 1, k));
            let (b0, b1) = (Vec3::new(t0.x, 0.0, t0.z), Vec3::new(t1.x, 0.0, t1.z));
            let n = (t1 - t0).cross(Vec3::Y).normalize_or_zero() * -outward;
            let c = colour(b, k, 0.78);
            // a wall: its uv.x is 1 plus how far up it is, so that the surface can draw a dark rim at its foot and at its top and leave the colour of the iron between
            let (down, up) = (Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0));
            if outward > 0.0 {
                p.quad([b1, b0, t0, t1], n, [down, down, up, up], c);
            } else {
                p.quad([b0, b1, t1, t0], n, [down, down, up, up], c);
            }
        }
    }
    // the end caps
    for (b, sign) in [(0usize, -1.0f32), (N, 1.0)] {
        let (a, z) = (top_at(b, 0), top_at(b, M));
        let n = Vec3::new(axis[b].2.cos() as f32 * sign, 0.0, axis[b].2.sin() as f32 * sign);
        let c = colour(b, M / 2, 0.8);
        let (a0, z0) = (Vec3::new(a.x, 0.0, a.z), Vec3::new(z.x, 0.0, z.z));
        if sign < 0.0 {
            p.quad([a0, z0, z, a], n, CAP_UV, c);
        } else {
            p.quad([z0, a0, a, z], n, CAP_UV, c);
        }
    }
    p
}
