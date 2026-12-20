//! The wood of a haft: a block that only loses. Each slice keeps its radius in `K` directions, and the wood has a grain, rings and a knot, none of them drawn by chance at the
//! moment of the cut. A port of `madeira.js` of the vault (Oficina do ferreiro, the second round). Lengths are in cm; `x` runs from the hand end (0) to the end that takes the head.
use std::f64::consts::{PI, TAU};

use crate::bar::lim;

/// Slices along the haft and directions round it.
pub const N: usize = 100;
pub const K: usize = 16;
/// How far the blade travels between two cuts (cm).
const CUT_EVERY: f64 = 0.4;

/// A kind of wood: how heavy, how hard to cut, how easily it tears along the grain and how much blow it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Species {
    pub id: &'static str,
    pub name: &'static str,
    pub text: &'static str,
    /// Grams in a cubic centimetre.
    pub density: f64,
    /// How hard it is to cut (the knife goes less deep).
    pub hardness: f64,
    /// How easily it tears when cut against the grain.
    pub tears: f64,
    /// How much of a blow it takes.
    pub strength: f64,
    pub light: [u8; 3],
    pub dark: [u8; 3],
}

pub const SPECIES: [Species; 6] = [
    Species { id: "ash", name: "Ash", text: "takes a blow", density: 0.68, hardness: 1.0, tears: 0.7, strength: 1.0, light: [0xe8, 0xd8, 0xb8], dark: [0xc2, 0xb0, 0x8a] },
    Species { id: "oak", name: "Oak", text: "hard and heavy", density: 0.76, hardness: 1.35, tears: 1.15, strength: 0.9, light: [0xc2, 0xb0, 0x8a], dark: [0x6f, 0x5d, 0x45] },
    Species { id: "walnut", name: "Walnut", text: "soft and handsome", density: 0.6, hardness: 0.75, tears: 0.85, strength: 0.65, light: [0x97, 0x83, 0x62], dark: [0x4a, 0x3f, 0x33] },
    Species { id: "pine", name: "Pine", text: "light, soft and resinous", density: 0.45, hardness: 0.6, tears: 1.0, strength: 0.45, light: [0xe8, 0xd8, 0xa0], dark: [0xc8, 0xa8, 0x68] },
    Species { id: "willow", name: "Willow", text: "light and supple", density: 0.42, hardness: 0.5, tears: 0.7, strength: 0.5, light: [0xd8, 0xc8, 0xa0], dark: [0x9a, 0x8a, 0x60] },
    Species { id: "yew", name: "Yew", text: "the best wood for a bow", density: 0.68, hardness: 1.1, tears: 0.6, strength: 1.15, light: [0xd8, 0xa0, 0x60], dark: [0x8a, 0x4a, 0x2a] },
];

/// The species of an id ("ash", "oak", "walnut"), or ash.
pub fn species_of(id: &str) -> usize {
    SPECIES.iter().position(|s| s.id == id).unwrap_or(0)
}

/// The tools that cut wood.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    /// The drawknife: takes wood off in strokes along the grain.
    #[default]
    Knife,
    /// Sandpaper: takes off ridges and splinters, and a little wood with them.
    Sand,
    /// The saw: shortens the stick.
    Saw,
}

impl Tool {
    pub fn next(self) -> Tool {
        match self {
            Tool::Knife => Tool::Sand,
            Tool::Sand => Tool::Saw,
            Tool::Saw => Tool::Knife,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Knife => "drawknife",
            Tool::Sand => "sandpaper",
            Tool::Saw => "saw",
        }
    }
}

/// A deterministic hash of three numbers, 0 to 1.
fn mix(a: u32, b: u32, c: u32) -> f64 {
    let mut h = (a ^ 0x9e37_79b9).wrapping_mul(0x85eb_ca6b) ^ b.wrapping_add(77).wrapping_mul(0xc2b2_ae35) ^ c.wrapping_add(13).wrapping_mul(0x27d4_eb2f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    f64::from(h) / 4_294_967_296.0
}

/// The difference of two angles, in -PI..PI.
fn dif(a: f64, b: f64) -> f64 {
    let d = (a - b) % TAU;
    if d > PI {
        d - TAU
    } else if d < -PI {
        d + TAU
    } else {
        d
    }
}

/// What one cut did: the wood that came off (cm³ over the slices touched) and the wood it tore out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cut {
    pub removed: f64,
    pub torn: f64,
}

#[derive(Clone, Debug)]
pub struct Wood {
    pub species: usize,
    pub length: f64,
    pub seed: u32,
    /// The radius of each slice in each direction (`N * K`), and how torn each place is (0 to 1).
    pub r: Vec<f64>,
    pub tear: Vec<f64>,
    pub cuts: u32,
    pub chips: u32,
    pub broken: bool,
    /// The distance the blade has travelled since its last cut (cm).
    pub carry: f64,
    /// Has a tool touched it.
    pub touched: bool,
    grain: f64,
    side: f64,
    /// Where the heart of the tree lies in the section, for the rings.
    pub heart: (f64, f64),
    /// The knot: where along the stick and round it.
    pub knot: (f64, f64),
}

impl Wood {
    /// A block `width` (the direction 0) by `height` (across it) and `length` long. The seed is the log it came from: it changes the grain, the rings and the knot.
    pub fn new(species: usize, length: f64, width: f64, height: f64, seed: u32) -> Wood {
        let mut r = vec![0.0; N * K];
        for i in 0..N {
            for k in 0..K {
                let t = k as f64 / K as f64 * TAU;
                let (c, s) = (t.cos().abs(), t.sin().abs());
                r[i * K + k] = (width / 2.0 / c.max(1e-6)).min(height / 2.0 / s.max(1e-6));
            }
        }
        Wood {
            species: species.min(SPECIES.len() - 1),
            length,
            seed,
            r,
            tear: vec![0.0; N * K],
            cuts: 0,
            chips: 0,
            broken: false,
            carry: 0.0,
            touched: false,
            grain: (mix(seed, 1, 0) - 0.5) * 0.16,
            side: mix(seed, 2, 0) * TAU,
            heart: ((mix(seed, 3, 0) - 0.5) * 5.0, 3.0 + mix(seed, 4, 0) * 4.0),
            knot: (length * (0.2 + 0.6 * mix(seed, 5, 0)), mix(seed, 6, 0) * TAU),
        }
    }

    pub fn kind(&self) -> &'static Species {
        &SPECIES[self.species]
    }

    fn slice(&self, x: f64) -> usize {
        (x / self.length * (N as f64 - 1.0)).round().clamp(0.0, N as f64 - 1.0) as usize
    }

    /// The radius at `x` in the direction `t` (radians), between the sampled directions.
    pub fn radius(&self, x: f64, t: f64) -> f64 {
        let i = self.slice(x);
        let u = ((t / TAU).rem_euclid(1.0)) * K as f64;
        let k = u.floor() as usize % K;
        let f = u - u.floor();
        self.r[i * K + k] * (1.0 - f) + self.r[i * K + (k + 1) % K] * f
    }

    fn knot_at(&self, x: f64, t: f64) -> f64 {
        (-((x - self.knot.0).powi(2)) / 0.9 - dif(t, self.knot.1).powi(2) / 0.16).exp()
    }

    /// One bite of the tool at `x`, in the direction `t` round the stick, travelling along it towards `dir` (1 towards the head end, -1 towards the hand). `fine` is how well the blade cuts (0 to 1).
    pub fn cut(&mut self, tool: Tool, x: f64, t: f64, dir: f64, fine: f64) -> Cut {
        let mut out = Cut::default();
        if self.broken || x < -0.5 || x > self.length + 0.5 {
            return out;
        }
        self.touched = true;
        self.cuts += 1;
        let dx = self.length / (N as f64 - 1.0);
        let c = self.slice(x);
        let kind = *self.kind();
        if tool == Tool::Sand {
            let reach = ((1.1 / dx).round() as usize).max(1);
            let before = self.r.clone();
            for i in c.saturating_sub(reach)..=(c + reach).min(N - 1) {
                for k in 0..K {
                    let d = dif(k as f64 / K as f64 * TAU, t);
                    if d.abs() > 0.9 {
                        continue;
                    }
                    let p = i * K + k;
                    let around = (before[i * K + (k + 1) % K] + before[i * K + (k + K - 1) % K] + before[i.saturating_sub(1) * K + k] + before[(i + 1).min(N - 1) * K + k]) / 4.0;
                    let g = 0.3 * (d * 1.5).cos();
                    let n = before[p].min(before[p] + (around - before[p]) * g) - 0.0012 * g;
                    out.removed += before[p] - n;
                    self.r[p] = n;
                    self.tear[p] *= 1.0 - 0.22 * g;
                }
            }
            self.check(c);
            return out;
        }
        let wide = 0.75;
        let reach = ((wide * 1.6 / dx).ceil() as usize).max(1);
        let step = ((1.2 / dx).round() as usize).max(2);
        let ahead = (c as f64 + dir * step as f64).clamp(0.0, N as f64 - 1.0);
        let behind = (c as f64 - dir * step as f64).clamp(0.0, N as f64 - 1.0);
        let r0 = self.radius(x, t);
        let slope = (self.radius(ahead * dx, t) - self.radius(behind * dx, t)) / ((ahead - behind).abs() * dx).max(0.2) - dir * self.grain * dif(t, self.side).cos();
        let knot = self.knot_at(x, t);
        // the blade rests on the wood round it: it shaves what stands high and digs no hole
        let rest = ((0.9 / dx).round() as usize).max(1);
        let support = if c < rest || c + rest > N - 1 { r0 } else { r0.max((self.radius((c - rest) as f64 * dx, t) + self.radius((c + rest) as f64 * dx, t)) / 2.0) };
        // cutting uphill, against the grain, tears; so does a knot
        let against = lim((slope - 0.07) * 5.0, 0.0, 1.0) + knot * 0.35;
        let depth = 0.055 * (0.35 + 0.85 * fine) / (kind.hardness * (1.0 + 1.6 * knot));
        for i in c.saturating_sub(reach)..=(c + reach).min(N - 1) {
            let e = (-(((i as f64 - c as f64) * dx).powi(2)) / (2.0 * (wide * 0.6).powi(2))).exp();
            if e < 0.05 {
                continue;
            }
            let rr = self.radius(i as f64 * dx, t);
            let d = (rr - 1.3 * depth * e).max(support - depth);
            if d < rr {
                for k in 0..K {
                    let a = dif(k as f64 / K as f64 * TAU, t);
                    if a.abs() > 1.25 {
                        continue;
                    }
                    let p = i * K + k;
                    let n = d / a.cos();
                    if n < self.r[p] {
                        out.removed += self.r[p] - n;
                        self.r[p] = n;
                        self.tear[p] *= 0.75;
                    }
                }
            }
            if against > 0.12 {
                for k in 0..K {
                    let a = dif(k as f64 / K as f64 * TAU, t);
                    if a.abs() * self.r[i * K + k] > 0.5 {
                        continue;
                    }
                    let z = mix(self.seed, i as u32, k as u32);
                    let q = against * kind.tears * (1.3 - fine * 0.6) * e * z * z * 0.09;
                    if q > 0.004 {
                        self.r[i * K + k] -= q;
                        self.tear[i * K + k] = (self.tear[i * K + k] + q * 9.0).min(1.0);
                        out.torn += q;
                    }
                }
            }
        }
        if out.torn > 0.02 {
            self.chips += 1;
        }
        self.check(c);
        out
    }

    /// The wood never goes under a thread, and a stick cut thin at one place breaks there.
    fn check(&mut self, c: usize) {
        for i in c.saturating_sub(4)..=(c + 4).min(N - 1) {
            for k in 0..K {
                if self.r[i * K + k] < 0.12 {
                    self.r[i * K + k] = 0.12;
                }
            }
            if self.thinnest(i) < 0.5 {
                self.broken = true;
            }
        }
    }

    /// The thinnest the slice is (cm across).
    pub fn thinnest(&self, i: usize) -> f64 {
        (0..K / 2).map(|k| self.r[i * K + k] + self.r[i * K + k + K / 2]).fold(9.0, f64::min)
    }

    /// The saw: what is shorter than half is thrown away. Gives the length that was sawn off (0 when it was too short to cut or the cut was too near an end).
    pub fn saw(&mut self, x: f64) -> f64 {
        if self.broken || x < 1.0 || x > self.length - 1.0 {
            return 0.0;
        }
        let keep = if x > self.length / 2.0 { (0.0, x) } else { (x, self.length) };
        let kept = keep.1 - keep.0;
        if kept < 7.0 {
            return 0.0;
        }
        let (r, g) = (self.r.clone(), self.tear.clone());
        for i in 0..N {
            let u = (keep.0 + kept * i as f64 / (N as f64 - 1.0)) / self.length * (N as f64 - 1.0);
            let a = (u.floor() as usize).min(N - 2);
            let f = u - a as f64;
            for k in 0..K {
                self.r[i * K + k] = r[a * K + k] * (1.0 - f) + r[(a + 1) * K + k] * f;
                self.tear[i * K + k] = g[a * K + k] * (1.0 - f) + g[(a + 1) * K + k] * f;
            }
        }
        self.knot.0 -= keep.0;
        let off = self.length - kept;
        self.length = kept;
        self.touched = true;
        self.cuts += 1;
        off
    }

    /// The area of a slice (cm²).
    pub fn area(&self, i: usize) -> f64 {
        let mut a = 0.0;
        for k in 0..K {
            a += self.r[i * K + k] * self.r[i * K + (k + 1) % K];
        }
        a * (TAU / K as f64).sin() / 2.0
    }

    /// The way round a slice (cm).
    pub fn girth(&self, i: usize) -> f64 {
        let mut s = 0.0;
        for k in 0..K {
            let (a, b) = (self.r[i * K + k], self.r[i * K + (k + 1) % K]);
            s += (a * a + b * b - 2.0 * a * b * (TAU / K as f64).cos()).sqrt();
        }
        s
    }

    pub fn volume(&self) -> f64 {
        let mut v = 0.0;
        for i in 0..N {
            v += self.area(i) * if i > 0 && i < N - 1 { 1.0 } else { 0.5 };
        }
        v * self.length / (N as f64 - 1.0)
    }

    /// The weight in grams.
    pub fn weight(&self) -> f64 {
        self.volume() * self.kind().density
    }

    /// Where the hand holds: the first 16 cm from the hand end. A good grip goes round about 11 cm, has no splinters or ridges and is oval more than round (a round one turns in the hand).
    pub fn grip(&self) -> Grip {
        let n = if self.length > 20.0 { (N as f64 * (16.0 / self.length).min(0.5)).round() as usize } else { N };
        let from = if self.length > 20.0 { 2 } else { 4 };
        let (mut girth, mut splinter, mut ridge, mut oval, mut thin, mut count) = (0.0, 0.0, 0.0, 0.0, 9.0f64, 0.0);
        for i in from..n.saturating_sub(2).max(from + 1) {
            count += 1.0;
            girth += self.girth(i);
            let (mut most, mut least) = (0.0f64, 9.0f64);
            for k in 0..K {
                let p = i * K + k;
                let d = self.r[p] - (self.r[i * K + (k + 1) % K] + self.r[i * K + (k + K - 1) % K]) / 2.0;
                splinter += self.tear[p] / K as f64;
                ridge += (d - 0.02).max(0.0) / K as f64;
                if k < K / 2 {
                    let e = self.r[p] + self.r[p + K / 2];
                    most = most.max(e);
                    least = least.min(e);
                }
            }
            oval += most / least;
            thin = thin.min(least);
        }
        let (girth, splinter, ridge, oval) = (girth / count, splinter / count, ridge / count, oval / count);
        let grade = 100.0 * lim((1.0 - (girth - 11.0).abs() / 7.0) * (1.0 - lim(splinter * 2.2, 0.0, 0.6)) * (1.0 - lim(ridge * 22.0, 0.0, 0.55)) * if oval > 1.1 && oval < 1.75 { 1.0 } else { 0.82 }, 0.0, 1.0);
        Grip { girth, splinter, ridge, oval, thinnest: thin, grade }
    }

    /// The mean radius of the stick over its length, for the weight the fight reads (cm).
    pub fn mean_radius(&self) -> f64 {
        (self.volume() / (PI * self.length.max(1.0))).sqrt()
    }

    /// How much of a blow the stick takes: the species, and the thinnest place along it.
    pub fn strength(&self) -> f64 {
        let mut thin = 9.0f64;
        for i in 2..N - 2 {
            thin = thin.min(self.thinnest(i));
        }
        self.kind().strength * lim((thin - 0.6) / 1.6, 0.0, 1.0)
    }

    /// The shade of the wood at a place: the rings of the tree show as the cut goes down, 0 light to 1 dark.
    pub fn ring_at(&self, i: usize, k: usize) -> f64 {
        let t = k as f64 / K as f64 * TAU;
        let r = self.r[i * K + k];
        let x = i as f64 / (N as f64 - 1.0) * self.length;
        let y = r * t.sin() + self.heart.1;
        let z = r * t.cos() + self.heart.0 + x * self.grain;
        let d = y.hypot(z) + 0.12 * (x * 0.5 + f64::from(self.seed)).sin();
        let u = (d * 1.9) % 1.0;
        lim(if u < 0.62 { u * 0.5 } else { 0.95 } + self.knot_at(x, t) * 1.6, 0.0, 1.6)
    }
}

/// How the hand finds the stick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grip {
    pub girth: f64,
    pub splinter: f64,
    pub ridge: f64,
    pub oval: f64,
    pub thinnest: f64,
    /// 0 to 100.
    pub grade: f64,
}

/// A drawknife stroke (or a sanding) along the stick from `x0` to `x1` at the side `t`: the cuts at every few millimetres. Gives what came off and what was torn.
pub fn stroke(wood: &mut Wood, tool: Tool, x0: f64, x1: f64, t: f64, fine: f64) -> Cut {
    let dir = if x1 >= x0 { 1.0 } else { -1.0 };
    let mut total = Cut::default();
    // one cut for every 0.4 cm the blade travels, however it is sampled (a fast frame or a slow one cuts the same)
    wood.carry += (x1 - x0).abs();
    while wood.carry >= CUT_EVERY {
        wood.carry -= CUT_EVERY;
        let x = x1 - dir * wood.carry;
        let c = wood.cut(tool, x, t, dir, fine);
        total.removed += c.removed;
        total.torn += c.torn;
    }
    total
}
