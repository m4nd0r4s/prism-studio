//! A piece lying on the anvil as the hand has it: turned about its length (`roll`, any angle: 0 flat with its face up, a quarter turn on an edge, a half turn flat the other way up) and tipped
//! (`pitch`, the far end up). Where it touches the anvil, and what a blow does there, come from how the piece really lies:
//!
//! * the bent piece rests on the anvil by its low places (the lower hull of its outline): a bar bent into an arch stands on its two ends and its middle is in the air (a bridge); one bent
//!   into a belly stands on its middle; a bar tipped up stands on its low end only;
//! * a blow where the piece touches the anvil works the section (draws it, spreads it, narrows it), as it always did, and presses the curl flat there;
//! * a blow where the piece is **not** touching the anvil does not draw it, it bends it: between two places that touch it bends the piece towards the anvil (so an arch is struck on its
//!   convex side and straightens), past the last place that touches it, it bends it down over the edge (so a raised arm is pushed straight, and the bar hangs and droops over the edge of the anvil).
//!
//! The bar keeps two bends per slice: `ang` (in the plane of its width: how it turns in the plan when it lies flat) and `bow` (in the plane of its thickness: how it curls when it lies flat).
//! Rolled about its length by `beta`, the bend that is up in the world (an arch or a belly) is `-bow * cos(beta) - ang * sin(beta)` and the bend in the plan is `ang * cos(beta) + bow * sin(beta)`.
//! Every roll is brought to the quarter between flat and on the edge the sim works in by turning the piece over (`flip_over`) and mirroring it across its width (`mirror_width`): both are
//! the same piece seen the other way, and both undo themselves.
use crate::bar::{Bar, Blow, CURL, FACES, FLATTEN, M, N};
use std::f64::consts::{FRAC_PI_2, PI};

/// How far over the face of the anvil a place of the piece can stand and still be lying on it (cm): hot iron gives a little and the hammer presses it down.
pub const TOUCH: f64 = 0.25;

/// A part of the piece within this share of its thickness over the face is pressed down onto it by the blow: a thick bar with a gentle curl lies on the anvil as far as the hammer can see.
const GIVE: f64 = 0.7;

/// How gentle the curl of a place may be and still be pressed down onto the face by the blow: how far it stands off the face for each centimetre along the bar from the places that rest on it (about 3.5 degrees).
const PRESS: f64 = 0.06;
/// a tip that hangs free is driven down harder than a span between two supports is bent: it has the whole lever
const CANTILEVER: f64 = 2.5;

/// How much bend a hot blow makes (radians for each centimetre of the span, a blow of full force on iron at yellow heat): the stiffer the section is in the way it is bent, the less.
const GAIN: f64 = 0.016;
/// The moment (cm) of a blow in the middle of ten centimetres between two places that touch the anvil: what `GAIN` is for.
const REF: f64 = 2.5;
/// The most a lever of the piece past its last support counts for (cm), and how narrow the bend is made (the bend is where the moment is greatest, a hinge).
const LEVER: f64 = 9.0;
const HINGE: i32 = 3;

/// How the hand lays the piece.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lay {
    /// Radians about its length: 0 flat with the face up, -pi/2 on the edge that is the high side of the plan, pi flat with the other face up.
    pub roll: f64,
    /// Radians the far end is raised (negative: the base end is raised and the far end is the low one).
    pub pitch: f64,
}

/// What a piece laid on the anvil looks like from outside: how the hand's pose must tilt and lift it, and where every slice stands.
#[derive(Clone, Debug)]
pub struct Laid {
    /// The turn about the lateral axis (radians, positive raises the far end) that makes it rest on its low places, with the pitch the hand gave it.
    pub tilt: f64,
    /// How far the origin (the base end, bottom) is lifted so that the lowest point touches the anvil (cm).
    pub lift: f64,
    /// The height of the lowest and the highest point of each slice over the face of the anvil (cm).
    pub low: Vec<f64>,
    pub top: Vec<f64>,
    /// The axis of each ring (`N + 1`): how far along the stage's x it is from the base end, and how far to the side (cm), after the roll and the tilt.
    pub x: Vec<f64>,
    pub z: Vec<f64>,
    /// Where each slice touches (the lowest corner of it): along and to the side.
    pub foot: Vec<(f64, f64)>,
    /// How far to each side a slice reaches (lowest, highest).
    pub side: Vec<(f64, f64)>,
}

/// What a blow on a laid piece did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gave {
    /// How much metal flowed (as `hit_blow` says).
    pub drawn: f64,
    /// How far it bent (radians, the bend added at the blow: negative bent it down over an edge, positive towards the anvil between two supports).
    pub bent: f64,
    /// The blow fell on a place that touches the anvil.
    pub held: bool,
    /// Something of the piece touches the anvil at all.
    pub supported: bool,
}

pub fn wrap(a: f64) -> f64 {
    let r = a.rem_euclid(2.0 * PI);
    if r > PI { r - 2.0 * PI } else { r }
}

/// A roll brought to the quarter the sim works in: whether the piece is turned over, whether it is mirrored, and the roll left (between -pi/2 and 0).
pub fn canon(roll: f64) -> (bool, bool, f64) {
    let mut r = wrap(roll);
    let flip = r.cos() < -1e-9;
    if flip {
        r -= PI.copysign(r);
    }
    let mirror = r > 1e-9;
    if mirror {
        r = -r;
    }
    (flip, mirror, r.clamp(-FRAC_PI_2, 0.0))
}

impl Bar {
    /// The piece mirrored across its width (what is on one side of its axis is on the other): the same piece as it is seen in a mirror, which a blow on a mirrored piece works the mirrored way.
    pub fn mirror_width(&mut self) {
        for i in 0..N {
            let width = self.width_at(i);
            self.y0[i] = -(self.y0[i] + width);
            self.dy[i * M..(i + 1) * M].reverse();
            self.v[i * M..(i + 1) * M].reverse();
            self.ang[i] = -self.ang[i];
        }
        if let Some(eye) = self.eye.as_mut() {
            eye.crooked = -eye.crooked;
        }
    }

    /// The axis at each ring: how far along, how far to the side in the plan (cm) and where it points (radians). `N + 1` of them.
    pub fn rings(&self) -> Vec<(f64, f64, f64)> {
        let (mut x, mut z, mut a) = (0.0, 0.0, 0.0);
        let mut out = Vec::with_capacity(N + 1);
        out.push((0.0, 0.0, 0.0));
        for i in 0..N {
            let mid = a + self.ang[i] / 2.0;
            x += mid.cos() * self.ds[i];
            z += mid.sin() * self.ds[i];
            a += self.ang[i];
            out.push((x, z, a));
        }
        out
    }

    /// How high each ring stands over the base end of the axis because of the curl (cm), with nothing taken off: a bar held by its base end curls away from it. `N + 1` values.
    pub fn lift_raw(&self) -> Vec<f64> {
        let (mut slope, mut y) = (0.0, vec![0.0; N + 1]);
        for i in 0..N {
            slope -= self.bow[i];
            y[i + 1] = y[i] + slope.sin() * self.ds[i];
        }
        y
    }

    /// The bend that is up in the world at each slice when the piece is rolled by `roll` (radians a slice, positive: it curves up like a belly, negative like an arch).
    pub fn bend_up(&self, roll: f64) -> Vec<f64> {
        let (c, s) = (roll.cos(), roll.sin());
        (0..N).map(|i| -self.bow[i] * c - self.ang[i] * s).collect()
    }

    /// The bend in the plan of the world at each slice when the piece is rolled by `roll`.
    pub fn bend_plan(&self, roll: f64) -> Vec<f64> {
        let (c, s) = (roll.cos(), roll.sin());
        (0..N).map(|i| self.ang[i] * c + self.bow[i] * s).collect()
    }

    /// Where the piece lies, with the whole anvil under it: see `Laid`.
    pub fn laid(&self, lay: Lay) -> Laid {
        self.laid_on(lay, None)
    }

    /// Where the piece lies on a face of the anvil that is only where `over_at` (along, to the side: where a place of the piece stands as it is laid) says: only what is over the face can rest on it,
    /// what hangs past its edge is free and may go below it. Gives how it lies and which slices are over the face.
    pub fn laid_where(&self, lay: Lay, over_at: &dyn Fn(f64, f64) -> bool) -> (Laid, Vec<bool>) {
        let first = self.laid(lay);
        let over: Vec<bool> = (0..N).map(|i| over_at(first.foot[i].0, first.foot[i].1)).collect();
        if over.iter().all(|o| *o) {
            return (first, over);
        }
        let second = self.laid_on(lay, Some(&over));
        let over: Vec<bool> = (0..N).map(|i| over_at(second.foot[i].0, second.foot[i].1)).collect();
        (second, over)
    }

    fn laid_on(&self, lay: Lay, over: Option<&[bool]>) -> Laid {
        let rings = self.rings();
        let rise = self.lift_raw();
        let (c, s) = (lay.roll.cos(), lay.roll.sin());
        // the corners of every slice, in the world before the tilt: (slice, along, height, side) for the two rings it lies between
        let mut corners: Vec<(usize, f64, f64, f64)> = Vec::with_capacity(N * 8);
        let mut axis = Vec::with_capacity(N + 1);
        for b in 0..=N {
            let (x, z, _) = rings[b];
            axis.push((x, rise[b] * c - z * s, rise[b] * s + z * c));
        }
        let mut weight = (0.0, 0.0);
        for i in 0..N {
            let (w, h, y0) = (self.width_at(i), self.thick_at(i), self.y0[i]);
            let v: f64 = self.v[i * M..(i + 1) * M].iter().sum();
            weight.0 += v * (rings[i].0 + rings[i + 1].0) / 2.0;
            weight.1 += v;
            for b in [i, i + 1] {
                let (x, z, a) = rings[b];
                let (nx, nz) = (-a.sin(), a.cos());
                for zw in [y0, y0 + w] {
                    for yt in [0.0, h] {
                        let (px, py, pz) = (x + nx * zw, rise[b] + yt, z + nz * zw);
                        corners.push((i, px, py * c - pz * s, py * s + pz * c));
                    }
                }
            }
        }
        let centre = if weight.1 > 0.0 { weight.0 / weight.1 } else { 0.0 };
        // the piece rests on the edge of the lower hull that has its weight over it
        let rests = |slice: usize| over.is_none_or(|o| o[slice]);
        let any_over = over.is_none_or(|o| o.iter().any(|x| *x));
        let mut pts: Vec<(f64, f64)> = corners.iter().filter(|k| !any_over || rests(k.0)).map(|k| (k.1, k.2)).collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut hull: Vec<(f64, f64)> = Vec::new();
        for p in pts {
            while hull.len() >= 2 {
                let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
                if (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) <= 1e-12 {
                    hull.pop();
                } else {
                    break;
                }
            }
            hull.push(p);
        }
        let mut rest = 0.0;
        let edges: Vec<&[(f64, f64)]> = hull.windows(2).filter(|p| p[1].0 > p[0].0).collect();
        let pick = edges.iter().find(|p| p[0].0 <= centre + 1e-9 && centre <= p[1].0 + 1e-9).or_else(|| if edges.is_empty() { None } else if centre < edges[0][0].0 { edges.first() } else { edges.last() });
        if let Some(pair) = pick {
            rest = -(pair[1].1 - pair[0].1).atan2(pair[1].0 - pair[0].0);
        }
        let tilt = rest + lay.pitch;
        let (ct, st) = (tilt.cos(), tilt.sin());
        let turn = |x: f64, y: f64| (x * ct - y * st, x * st + y * ct);
        let mut low_all = f64::MAX;
        let mut placed: Vec<(usize, f64, f64, f64)> = Vec::with_capacity(corners.len());
        for k in &corners {
            let (px, py) = turn(k.1, k.2);
            if !any_over || rests(k.0) {
                low_all = low_all.min(py);
            }
            placed.push((k.0, px, py, k.3));
        }
        if low_all == f64::MAX {
            low_all = 0.0;
        }
        let lift = -low_all;
        let mut out = Laid { tilt, lift, low: vec![f64::MAX; N], top: vec![f64::MIN; N], x: Vec::new(), z: Vec::new(), foot: vec![(0.0, 0.0); N], side: vec![(f64::MAX, f64::MIN); N] };
        for (i, px, py, pz) in placed {
            let y = py + lift;
            if y < out.low[i] {
                out.low[i] = y;
                out.foot[i] = (px, pz);
            }
            out.top[i] = out.top[i].max(y);
            out.side[i] = (out.side[i].0.min(pz), out.side[i].1.max(pz));
        }
        for a in &axis {
            out.x.push(turn(a.0, a.1).0);
            out.z.push(a.2);
        }
        out
    }

    /// The places of the piece that lie on the anvil when it is laid so: low enough, and over the face (see `laid_where`).
    pub fn touching(&self, lay: Lay, over_at: &dyn Fn(f64, f64) -> bool) -> Vec<bool> {
        let (laid, over) = self.laid_where(lay, over_at);
        // the places that really rest on the face, and how far along the bar the nearest of them is from each place
        let mut cx = [0.0; N];
        let mut x = 0.0;
        for i in 0..N {
            cx[i] = x + self.ds[i] / 2.0;
            x += self.ds[i];
        }
        let rests: Vec<usize> = (0..N).filter(|&i| over[i] && laid.low[i] <= 0.1).collect();
        (0..N)
            .map(|i| {
                let span = rests.iter().map(|&r| (cx[r] - cx[i]).abs()).fold(f64::MAX, f64::min);
                let slack = if span == f64::MAX { 0.0 } else { PRESS * span };
                over[i] && laid.low[i] <= TOUCH.max(GIVE * self.thick_at(i)).max(slack)
            })
            .collect()
    }

    /// A blow on a piece laid as `lay` says, on the face of the anvil where `over_at` says a place of the piece is over it (along, to the side). Gives what it did.
    pub fn hit_laid(&mut self, blow: Blow, lay: Lay, over_at: &dyn Fn(f64, f64) -> bool) -> Gave {
        let (flip, mirror, beta) = canon(lay.roll);
        if flip {
            self.flip_over();
        }
        if mirror {
            self.mirror_width();
        }
        let sign = if flip ^ mirror { -1.0 } else { 1.0 };
        let mut blow = blow;
        blow.y *= sign;
        blow.angle *= sign;
        // a mirrored piece is the mirror image of how it lies: what is to the side in the one is on the other side in the other
        let side = if mirror { -1.0 } else { 1.0 };
        let out = self.hit_quarter(blow, Lay { roll: beta, pitch: lay.pitch }, &|x, z| over_at(x, z * side));
        if mirror {
            self.mirror_width();
        }
        if flip {
            self.flip_over();
        }
        out
    }

    fn hit_quarter(&mut self, blow: Blow, lay: Lay, over_at: &dyn Fn(f64, f64) -> bool) -> Gave {
        let (c, sn) = (lay.roll.cos(), lay.roll.sin());
        let touching = self.touching(lay, over_at);
        let s = blow.s;
        let force = blow.force;
        let supported = touching.iter().any(|t| *t);
        let mut cx = [0.0; N];
        let mut x = 0.0;
        for i in 0..N {
            cx[i] = x + self.ds[i] / 2.0;
            x += self.ds[i];
        }
        let near = (0..N).min_by(|a, b| (cx[*a] - s).abs().total_cmp(&(cx[*b] - s).abs())).unwrap_or(0);
        let held = touching[near] || (0..N).any(|i| touching[i] && (cx[i] - s).abs() < 0.6);
        // tipped nearly upright, the piece stands on its end: a blow on the top end upsets it (shortens it and thickens it) and bends nothing
        if lay.pitch.abs() > 1.25 {
            return self.upset(blow, lay.pitch > 0.0, supported);
        }
        let (hits, cold) = (self.hits, self.cold_hits);
        let (wf, we) = (c * c, sn * sn);
        let mut drawn = 0.0;
        if wf > 0.02 {
            drawn += self.hit_blow_inner(Blow { force: force * wf, ..blow }, Some(&touching));
        }
        if we > 0.02 {
            drawn += self.hit_blow_on_edge_inner(Blow { force: force * we, ..blow }, Some(&touching));
        }
        self.hits = hits + 1;
        if self.cold_hits > cold {
            self.cold_hits = cold + 1;
        }
        if !supported {
            return Gave { drawn, bent: 0.0, held: false, supported };
        }
        let base = FACES[blow.face.min(FACES.len() - 1)];
        let sx = base.sx;
        let kup = self.bend_up(lay.roll);
        let mut dk = vec![0.0; N];
        // where the piece touches the anvil under the blow, the hammer presses the curl flat, and the face it falls on curls the piece away from it
        for i in 0..N {
            let dx = cx[i] - s;
            if !touching[i] || dx.abs() > sx * 3.2 {
                continue;
            }
            let work = Self::soft(self.t[i]).min(1.0) * (-dx * dx / (2.0 * sx * sx)).exp();
            let press = (FLATTEN * work * force).clamp(0.0, 0.5);
            dk[i] -= press * kup[i];
            self.bow[i] += CURL * work * (1.15 - force).max(0.15) * c;
        }
        // the nearest places that touch it on each side of the blow
        let left = (0..N).rev().find(|&i| touching[i] && cx[i] <= s);
        let right = (0..N).find(|&i| touching[i] && cx[i] >= s);
        let put = |dk: &mut Vec<f64>, bar: &Bar, lo: usize, hi: usize, at: usize, amp: f64, down: bool| {
            // the bend sits where the moment is greatest, `at`, and falls away from it towards `lo` and `hi`
            for i in lo..=hi {
                let reach = if i == at {
                    1.0
                } else if i < at {
                    (i - lo) as f64 / (at - lo).max(1) as f64
                } else {
                    (hi - i) as f64 / (hi - at).max(1) as f64
                };
                let depth = bar.thick_at(i) * c.abs() + bar.width_at(i) * sn.abs();
                let by = amp * reach.powi(HINGE) * Self::soft(bar.t[i]) * bar.ds[i] / (0.5 + depth);
                dk[i] += if down { -by } else { by };
            }
        };
        match (left, right) {
            (Some(l), Some(r)) if l != r => {
                let (a, b) = (s - cx[l], cx[r] - s);
                if a > 0.45 && b > 0.45 {
                    let moment = (a * b / (a + b) / REF).min(2.0);
                    put(&mut dk, self, l, r, near.clamp(l, r), GAIN * force * moment, false);
                }
            }
            (Some(l), None) if s - cx[l] > 0.45 => {
                let lever = (s - cx[l]).min(LEVER);
                put(&mut dk, self, l, near.max(l), l, CANTILEVER * GAIN * force * (lever / REF).min(2.0), true);
            }
            (None, Some(r)) if cx[r] - s > 0.45 => {
                let lever = (cx[r] - s).min(LEVER);
                put(&mut dk, self, near.min(r), r, r, CANTILEVER * GAIN * force * (lever / REF).min(2.0), true);
            }
            _ => {}
        }
        let mut bent = 0.0;
        for i in 0..N {
            if dk[i] == 0.0 {
                continue;
            }
            self.bow[i] -= dk[i] * c;
            self.ang[i] -= dk[i] * sn;
            bent += dk[i];
        }
        Gave { drawn: drawn + bent.abs() * 2.0, bent, held, supported }
    }

    /// A blow on the end of a piece that stands on its other end: it is shortened and thickened where it falls.
    fn upset(&mut self, blow: Blow, far_up: bool, supported: bool) -> Gave {
        let length = self.length();
        let mut x = 0.0;
        let (mut drawn, mut near, mut dp) = (0.0, 0usize, f64::MAX);
        self.hits += 1;
        self.roughen();
        let top = if far_up { length } else { 0.0 };
        let d = (top - blow.s).abs();
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            if (cx - blow.s).abs() < dp {
                dp = (cx - blow.s).abs();
                near = i;
            }
            let from_top = (cx - top).abs();
            let reach = (-from_top * from_top / 8.0).exp() * (-d * d / 18.0).exp();
            let q = Self::soft(self.t[i]) * blow.force * 0.2 * reach;
            if q < 1e-6 {
                continue;
            }
            // shorter by q, wider and thicker by half of it each: the metal is the same
            self.ds[i] *= (-q).exp();
            for j in 0..M {
                self.dy[i * M + j] *= (q / 2.0).exp();
            }
            self.y0[i] *= (q / 2.0).exp();
            drawn += q;
        }
        self.cold_blow(near, blow.force);
        Gave { drawn, bent: 0.0, held: d < 3.0, supported }
    }

    /// The bend a blow over the horn makes, on a piece laid as `roll` says: the horn bends the piece in the plan of the world, away from the hammer.
    pub fn bend_laid(&mut self, s: f64, side: f64, force: f64, roll: f64) -> f64 {
        let (flip, mirror, beta) = canon(roll);
        if flip {
            self.flip_over();
        }
        if mirror {
            self.mirror_width();
        }
        let sign = if flip ^ mirror { -1.0 } else { 1.0 };
        let (c, sn) = (beta.cos(), beta.sin());
        let before = self.ang.clone();
        let q = self.bend(s, side * sign, force);
        for i in 0..N {
            let d = self.ang[i] - before[i];
            self.ang[i] = before[i] + d * c;
            self.bow[i] -= d * sn;
        }
        if mirror {
            self.mirror_width();
        }
        if flip {
            self.flip_over();
        }
        q
    }
}
