//! The bar as a mesh: rings of vertices across its width at each boundary between two slices, a top that follows the thickness of every strip, flat bottom, side walls and end caps,
//! coloured by heat (a glow above red heat, the colours of tempering below it). In the frame of the bar: x along it from the base end, y up from its bottom, z across (the sim's y).
//! Lengths are centimetres, as the sim's.
use bevy::math::{Vec2, Vec3};
use prism_smithing::bar::{Bar, M, N};
use prism_smithing::{heat_colour, oxide_colour};

use crate::shape::{Kind, Parts, rgb};

/// How dark the iron is where it does not glow: the grey of the ramp is a pale strip against flames and stone, so it is taken down to the dark iron of the tools.
const DARK_IRON: f32 = 0.6;

/// The colour of one place of the bar: a heat colour above red heat (cherry, orange, yellow, white), dark iron below it with the colours of tempering kept. `shade` darkens the sides.
pub fn heat_paint(t: f64, hard: f64, crack: f64, shade: f32) -> [f32; 4] {
    finish_paint(t, hard, crack, shade, Finish::default())
}

/// What the surface of a cold bar says about its history: the heat the quenched steel was tempered at (it leaves a colour of oxide that stays), how bright it was polished and how much oil bluing it has.
#[derive(Clone, Copy, Default)]
pub struct Finish {
    pub tempered_at: f64,
    pub polish: f64,
    pub blue: f64,
}

/// `heat_paint` with the finish: a quenched bar tempered to straw, bronze, purple or blue keeps that colour as it cools; polish brightens the iron and oil bluing turns it blue.
pub fn finish_paint(t: f64, hard: f64, crack: f64, shade: f32, finish: Finish) -> [f32; 4] {
    let mut c = heat_colour(t);
    if hard > 0.5 && t < 450.0 {
        c = [c[0].saturating_sub(10), c[1].saturating_add(4), c[2].saturating_add(18), 255];
    }
    let mut bright = 0.0f32;
    if t < 400.0 {
        if hard > 0.2 && (150.0..=380.0).contains(&finish.tempered_at) {
            let o = oxide_colour(finish.tempered_at);
            let w = (0.55 + 0.45 * finish.polish).clamp(0.0, 1.0);
            let mix = |a: u8, b: u8| (f64::from(a) * (1.0 - w) + f64::from(b) * w) as u8;
            c = [mix(c[0], o[0]), mix(c[1], o[1]), mix(c[2], o[2]), 255];
            bright = 0.6;
        }
        if finish.blue > 0.05 {
            let w = (finish.blue * 0.85).clamp(0.0, 1.0);
            let mix = |a: u8, b: u8| (f64::from(a) * (1.0 - w) + f64::from(b) * w) as u8;
            c = [mix(c[0], 40), mix(c[1], 62), mix(c[2], 130), 255];
            bright = bright.max(0.5);
        }
        if finish.polish > 0.05 {
            bright = bright.max((finish.polish as f32).min(1.0) * 0.8);
            let w = 0.3 * finish.polish;
            let lift = |a: u8| (f64::from(a) * (1.0 - w) + 205.0 * w) as u8;
            c = [lift(c[0]), lift(c[1]), lift(c[2]), 255];
        }
    }
    // iron comes up from dark to its glow over a hundred degrees (no step at the first red), and the hotter it is the more it shines by itself: the glow is a little more than the colour it was painted
    let glows = if crack < 0.5 { smoothstep(540.0, 650.0, t) as f32 } else { 0.0 };
    let k = |v: u8, s: f32| (f32::from(v) * s).clamp(0.0, 255.0) as u8;
    // the colours of tempering (straw, purple, blue) keep their brightness; the rest of the cold iron goes dark
    let tempered = (((t - 180.0) / 120.0).clamp(0.0, 1.0) * (1.0 - ((t - 340.0) / 100.0).clamp(0.0, 1.0))) as f32;
    let dark = DARK_IRON + 0.5 * tempered.max(bright);
    let s = shade * (1.0 - 0.8 * crack as f32) * (dark + (1.0 - dark) * glows);
    let rgb3 = [k(c[0], s), k(c[1], s), k(c[2], s)];
    let mut out = rgb(rgb3, Kind::Iron);
    let gain = 1.0 + GLOW_GAIN * smoothstep(620.0, 1150.0, t) as f32 * glows;
    for v in &mut out[..3] {
        *v *= gain;
    }
    out
}

/// How much more than its painted colour a white-hot piece shines by itself (a share: the hottest iron is this much brighter than the ramp of colours says).
const GLOW_GAIN: f32 = 0.45;

/// The uv of an end cap: like a wall, 1 plus how far up (the corners of `quad` run foot, foot, top, top).
const CAP_UV: [Vec2; 4] = [Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(2.0, 0.0)];

/// A glowing bar is a little cooler towards the tongs (they draw heat off): its colour runs from cherry at the hand to the full heat at the free end, degrees.
const GRADIENT: f64 = 230.0;

/// A band across the bar of a pale colour, where the water will reach.
const MARK: [u8; 3] = [232, 224, 192];

fn smoothstep(a: f64, b: f64, v: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The mesh of the bar. `mark`: a place along the bar (cm from the base end) to show as a pale band across it (the line the water will reach).
pub fn mesh(bar: &Bar, mark: Option<f64>) -> Parts {
    build(bar, mark, false)
}

/// The mesh of a bar the hand lays on the anvil: as `mesh`, but the curl lifts it as it is (nothing taken off so that its ends are level): the hand puts the bar down by the places that touch the anvil.
pub fn mesh_laid(bar: &Bar, mark: Option<f64>) -> Parts {
    build(bar, mark, true)
}

fn build(bar: &Bar, mark: Option<f64>, laid: bool) -> Parts {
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
    let mut temper = vec![0.0f64; N + 1];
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
            temper[b] += bar.tempered_at[i] / 2.0;
            crack[b] = crack[b].max(bar.crack[i]);
        }
    }
    let mark_b = mark.map(|m| bar.index(m.clamp(0.0, bar.length())));
    let top_at = |b: usize, k: usize| -> Vec3 {
        let (ax, ay, an) = axis[b];
        let e = edge[b][k];
        let h = high[b][k];
        Vec3::new((ax - an.sin() * e) as f32, h as f32, (ay + an.cos() * e) as f32)
    };
    let colour = |b: usize, k: usize, shade: f32| -> [f32; 4] {
        if mark_b.is_some_and(|m| (b as f64 - m).abs() < 1.2) {
            return rgb(MARK, Kind::Light);
        }
        // a glowing bar is hottest along its middle: the edges a step cooler make a band of heat on the top, and the sides are darker
        let rim = if k == 0 || k == M { 120.0 } else if k == 1 || k == M - 1 { 45.0 } else { 0.0 };
        let finish = Finish { tempered_at: temper[b], polish: bar.polish, blue: bar.blue };
        // folded steel shows its layers on the top as fine wavy lines across the bar (clearer the more folds, up to the sweet spot)
        let pattern = if k > 0 && k < M && bar.folds >= 3 && bar.weld[b.min(N - 1)] > 0.9 {
            let lines = f64::from(bar.folds.min(prism_smithing::bar::SWEET_FOLDS)) * 1.5;
            let wave = ((k as f64 / M as f64) * lines * std::f64::consts::TAU + (b as f64 * 0.35).sin() * 1.6).sin();
            1.0 - 0.14 * wave.max(0.0) * (f64::from(bar.folds.min(prism_smithing::bar::SWEET_FOLDS)) / 6.0)
        } else {
            1.0
        };
        let mut paint = finish_paint(if heat[b] > 640.0 { heat[b] - rim - GRADIENT * (1.0 - b as f64 / N as f64).powi(2) } else { heat[b] }, hard[b], crack[b], shade * pattern as f32, finish);
        // a bevel ground or drawn thin at an edge is bright bare steel: the thinner the strip against the body of the bar there, the brighter it shows (nothing while the iron glows)
        if heat[b] < 560.0 {
            let body = high[b].iter().cloned().fold(0.0f64, f64::max);
            if body > 0.12 {
                let ground = (1.0 - high[b][k] / body).clamp(0.0, 1.0);
                let lift = (smoothstep(0.2, 0.75, ground) * 0.85) as f32;
                if lift > 0.0 {
                    let steel = rgb([222, 228, 236], Kind::Iron);
                    for c in 0..3 {
                        paint[c] += (steel[c] * shade.max(0.6) - paint[c]) * lift;
                    }
                }
            }
        }
        paint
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
            // the bottom is seen when the bar stands on its edge: it is iron like the top, a little darker, with the same dark outline round it
            let shade = if k == 0 || k == M { 0.55 } else { 0.8 };
            p.vertex(Vec3::new(t.x, 0.0, t.z), -Vec3::Y, Vec2::new(0.0, k.min(M - k) as f32), colour(b, k, shade));
        }
    }
    for b in 0..N as u32 {
        for k in 0..M as u32 {
            let (a, bb, c, d) = (bottom + b * rows + k, bottom + b * rows + k + 1, bottom + (b + 1) * rows + k, bottom + (b + 1) * rows + k + 1);
            p.index.extend([a, c, bb, bb, c, d]);
        }
    }
    // the two side walls, flat shaded; where the eye is, a real dent and then a real hole through the width with a tube inside
    let reach: Vec<f64> = {
        let mut r = vec![0.0; N + 1];
        for i in 0..N {
            r[i + 1] = r[i] + bar.ds[i];
        }
        r
    };
    for k in [0usize, M] {
        let outward = if k == 0 { 1.0 } else { -1.0 };
        let side = if k == M { 1.0 } else { -1.0 };
        for b in 0..N {
            let (t0, t1) = (top_at(b, k), top_at(b + 1, k));
            let c = colour(b, k, 0.78);
            let in_dir = |bb: usize| {
                let (me, other) = (top_at(bb, k), top_at(bb, M - k));
                Vec3::new(other.x - me.x, 0.0, other.z - me.z).normalize_or_zero()
            };
            // a wall: its uv.x is 1 plus how far up it is, so that the surface can draw a dark rim at its foot and at its top and leave the colour of the iron between
            let (down, up) = (Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0));
            let wall = |p: &mut Parts, (b0, t0): (Vec3, Vec3), (b1, t1): (Vec3, Vec3), c: [f32; 4]| {
                let n = (t1 - t0).cross(Vec3::Y).normalize_or_zero() * -outward;
                if outward > 0.0 {
                    p.quad([b1, b0, t0, t1], n, [down, down, up, up], c);
                } else {
                    p.quad([b0, b1, t1, t0], n, [down, down, up, up], c);
                }
            };
            let (h0, h1) = (t0.y, t1.y);
            let hole = |bb: usize, h: f32| -> Option<(f32, f32)> {
                let eye = bar.eye.as_ref().filter(|e| e.open)?;
                let width = bar.width_at(bb.min(N - 1));
                let d = (reach[bb] - bar.at(eye.at) - side * eye.crooked * width) / eye.half_length;
                if d * d >= 1.0 {
                    return None;
                }
                let half = ((eye.gap / 2.0) * (1.0 - d * d).sqrt()).min(f64::from(h) * 0.46) as f32;
                Some((h / 2.0 - half, h / 2.0 + half))
            };
            let dent = |bb: usize| -> f32 { (bar.eye_gap(bb.min(N - 1), side) * 1.3) as f32 };
            let (e0, e1) = (hole(b, h0), hole(b + 1, h1));
            let (d0, d1) = (dent(b), dent(b + 1));
            let (g0, g1) = (Vec3::new(t0.x, 0.0, t0.z), Vec3::new(t1.x, 0.0, t1.z));
            if e0.is_some() || e1.is_some() {
                let (lo0, hi0) = e0.unwrap_or((h0 / 2.0, h0 / 2.0));
                let (lo1, hi1) = e1.unwrap_or((h1 / 2.0, h1 / 2.0));
                let at = |t: Vec3, y: f32| Vec3::new(t.x, y, t.z);
                wall(&mut p, (g0, at(t0, lo0)), (g1, at(t1, lo1)), c);
                wall(&mut p, (at(t0, hi0), t0), (at(t1, hi1), t1), c);
                // the tube through the iron: the floor of the hole and its roof, from this wall to the other
                let (o0, o1) = (top_at(b, M - k), top_at(b + 1, M - k));
                let (q0, q1) = (hole(b, o0.y), hole(b + 1, o1.y));
                let (qlo0, qhi0) = q0.unwrap_or((o0.y / 2.0, o0.y / 2.0));
                let (qlo1, qhi1) = q1.unwrap_or((o1.y / 2.0, o1.y / 2.0));
                if k == 0 && (lo0 < hi0 || lo1 < hi1) {
                    let dark = colour(b, M / 2, 0.22);
                    p.quad([at(t0, lo0), at(t1, lo1), at(o1, qlo1), at(o0, qlo0)], Vec3::Y, [Vec2::ZERO; 4], dark);
                    p.quad([at(t1, hi1), at(t0, hi0), at(o0, qhi0), at(o1, qhi1)], -Vec3::Y, [Vec2::ZERO; 4], dark);
                }
            } else if d0 > 0.02 || d1 > 0.02 {
                // a dent being punched: a pit in the wall with sloping sides
                let (mid0, mid1) = (h0 / 2.0, h1 / 2.0);
                let pit = |h: f32| (h * 0.3).min(0.5);
                let (p0, p1) = (pit(h0), pit(h1));
                let in0 = in_dir(b);
                let in1 = in_dir(b + 1);
                let lv = |t: Vec3, i: Vec3, y: f32, inset: f32| Vec3::new(t.x, y, t.z) + i * inset;
                let steps0 = [(0.0, 0.0), (mid0 - p0 - 0.12, 0.0), (mid0 - p0, d0), (mid0 + p0, d0), (mid0 + p0 + 0.12, 0.0), (h0, 0.0)];
                let steps1 = [(0.0, 0.0), (mid1 - p1 - 0.12, 0.0), (mid1 - p1, d1), (mid1 + p1, d1), (mid1 + p1 + 0.12, 0.0), (h1, 0.0)];
                for s in 0..5 {
                    let shade = if s == 2 { 0.3 } else { 0.78 };
                    wall(&mut p, (lv(t0, in0, steps0[s].0, steps0[s].1), lv(t0, in0, steps0[s + 1].0, steps0[s + 1].1)), (lv(t1, in1, steps1[s].0, steps1[s].1), lv(t1, in1, steps1[s + 1].0, steps1[s + 1].1)), colour(b, k, shade));
                }
            } else if bar.layers > 1 {
                // the layers show on the sides as bands with a dark line between them; where the latest join is still open its two bands are dark
                let bands = bar.layers.min(8) as usize;
                let at = |g: Vec3, t: Vec3, f: f32| g + (t - g) * f;
                for q in 0..bands {
                    let (f0, f1) = (q as f32 / bands as f32, (q + 1) as f32 / bands as f32);
                    let open = bar.weld[b.min(N - 1)] < 0.5 && (q + 1 == bands / 2 || q == bands / 2);
                    let shade = if open { 0.3 } else if q % 2 == 0 { 1.0 } else { 0.7 };
                    wall(&mut p, (at(g0, t0, f0), at(g0, t0, f1)), (at(g1, t1, f0), at(g1, t1, f1)), colour(b, k, 0.78 * shade));
                }
            } else {
                wall(&mut p, (g0, t0), (g1, t1), c);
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
    // a bar that is curled on its length stands on its high places: every vertex is lifted by the curl where it is along the bar
    let camber = if laid { bar.lift_raw() } else { bar.camber() };
    if camber.iter().any(|c| c.abs() > 1e-4) {
        let xs: Vec<f32> = axis.iter().map(|a| a.0 as f32).collect();
        for v in p.at.iter_mut() {
            let b = xs.partition_point(|x| *x < v[0]).clamp(1, N);
            let (x0, x1) = (xs[b - 1], xs[b]);
            let k = if x1 > x0 { ((v[0] - x0) / (x1 - x0)).clamp(0.0, 1.0) } else { 0.0 };
            v[1] += camber[b - 1] as f32 * (1.0 - k) + camber[b] as f32 * k;
        }
    }
    p
}
