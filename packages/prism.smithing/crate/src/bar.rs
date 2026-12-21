//! The bar: a piece of metal made of `N` slices along its length, each cut into `M` strips across its width. Every strip keeps its own volume, so hammering never makes
//! metal and never loses it (only fire does, above white). No dice: the same blows give the same piece. A port of `ferro.js` of the vault (Oficina do ferreiro).
//! Lengths are in cm, heat in °C and time in seconds; angles in radians, `ang[i]` is the turn of slice `i` against the one before it.

pub const N: usize = 84;
pub const M: usize = 16;
/// Grams in a cubic centimetre of iron.
pub const DENSITY: f64 = 7.85;
/// How much slag the smith's plain stock iron has (0 clean, 1 all inclusions): the quality of a plain bar is told for this much; each fold works a share of it out.
pub const STOCK_SLAG: f64 = 0.30;
/// How much carbon plain iron holds (0 soft, 1 hard steel): iron is the neutral point, steel is above it and a bar folded too many times falls back under it.
pub const IRON_CARBON: f64 = 0.30;
/// How fast a bar gives its heat to the air (1 was the first guess: a knife blade went from yellow to dull red in six seconds). A 4 mm strip of iron at yellow heat radiates about 15 degrees a second, which is
/// this scale: a thin blade stays workable for a quarter of a minute, a thick bar for the better part of a minute.
pub const COOLING: f64 = 0.36;
/// The thinnest a piece cools as: a tip of a millimetre cools like a bar of this make (conduction from the body keeps it).
pub const COOL_FLOOR: f64 = 0.2;
/// How much a bar turns when it is hit slanting (radians a slice for a blow of full strain at 45 degrees), how much a blow works the face it falls on (curl, radians a slice) and how much a heavy hot blow
/// presses the curl flat, and how much the bar hanging over the edge of the anvil droops under a blow.
pub const SKEW: f64 = 0.02;
pub const CURL: f64 = 0.0005;
pub const FLATTEN: f64 = 0.10;
pub const DROOP: f64 = 0.012;
/// Folds up to this many make the metal better; each one after it burns away carbon and 5% of the bar.
pub const SWEET_FOLDS: u32 = 6;

fn ones() -> Vec<f64> {
    vec![1.0; N]
}

fn zeros() -> Vec<f64> {
    vec![0.0; N]
}

fn one_layer() -> u32 {
    1
}

fn stock_slag() -> f64 {
    STOCK_SLAG
}

fn iron_carbon() -> f64 {
    IRON_CARBON
}

/// A face of the hammer: how far it reaches along the bar (`sx`) and across it (`sy`), and how much of what it moves goes sideways (`a`: 0 spreads, 1 only lengthens).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub name: &'static str,
    pub sx: f64,
    pub sy: f64,
    pub a: f64,
}

/// The faces: flat (spreads both ways), cross-peen (lengthens), straight peen (widens).
pub const FACES: [Face; 3] = [
    Face { name: "flat", sx: 1.5, sy: 1.3, a: 0.55 },
    Face { name: "cross", sx: 0.8, sy: 2.2, a: 0.93 },
    Face { name: "straight", sx: 2.3, sy: 0.75, a: 0.1 },
];

pub fn lim(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

pub fn smooth(a: f64, b: f64, v: f64) -> f64 {
    let v = lim((v - a) / (b - a), 0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// The punched eye of an axe or a hammer head: a dent from each side, which opens when they meet.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Eye {
    pub a: Option<(f64, f64)>,
    pub b: Option<(f64, f64)>,
    pub open: bool,
    pub at: f64,
    pub half_length: f64,
    pub gap: f64,
    pub crooked: f64,
    pub one_side: bool,
}

/// The open eye as a haft meets it (cm): how long it is along the bar, how far open across the thickness, where its middle is from the base end, how crooked it is (a share of the width) and how deep it goes
/// (the width of the bar there: the haft is held along this).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeSize {
    pub length: f64,
    pub opening: f64,
    pub at: f64,
    pub crooked: f64,
    pub depth: f64,
}

/// What is under the bar where a blow falls: the face of the anvil all along it, or only a stretch of it (the rest hangs over the edge or the horn and has nothing under it).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Under {
    #[default]
    Anvil,
    /// The anvil carries the bar between these two distances from its base end (cm); the rest hangs in the air.
    Stretch(f64, f64),
}

/// A blow with the bar lying flat: where it lands, how hard it is, what face of the hammer, and how the hammer stands against the bar.
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    /// Along the bar (cm from its base end) and across it (cm from its axis).
    pub s: f64,
    pub y: f64,
    /// 0 to 1.
    pub force: f64,
    pub face: usize,
    /// The angle between the line of the hammer's face and straight across the bar (radians, 0 square): an oblique blow pushes the metal sideways and turns the bar.
    pub angle: f64,
    pub under: Under,
}

impl Blow {
    pub fn new(s: f64, y: f64, force: f64, face: usize) -> Blow {
        Blow { s, y, force, face, angle: 0.0, under: Under::Anvil }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Bar {
    /// Length of each slice, cm.
    pub ds: Vec<f64>,
    /// Width of each strip, cm (`N * M`).
    pub dy: Vec<f64>,
    /// Volume of each strip, cm³.
    pub v: Vec<f64>,
    /// Where the side of each slice starts across the width.
    pub y0: Vec<f64>,
    pub ang: Vec<f64>,
    /// Heat of each slice.
    pub t: Vec<f64>,
    /// Hardness taken from quenching (0 soft, 1 glass-hard), and the hottest it has been since, which tempers it.
    pub hard: Vec<f64>,
    pub tempered_at: Vec<f64>,
    pub strain: Vec<f64>,
    pub crack: Vec<f64>,
    pub hits: u32,
    pub cold_hits: u32,
    pub burnt: f64,
    /// How much of the edge the use has worn along each slice (0 to 0.95), and how much of the tip.
    pub worn: Vec<f64>,
    pub tip_worn: f64,
    /// How well the smith's hands know cold iron (0 to 1): it cracks a little less and gives at a lower heat. It only helps, it never gates anything.
    pub tolerance: f64,
    pub eye: Option<Eye>,
    /// Layers of metal laid together by folding or by welding two pieces (1 is a solid bar), and how well the latest join is welded along each slice (1 whole, 0 only lying together).
    #[serde(default = "one_layer")]
    pub layers: u32,
    #[serde(default = "ones")]
    pub weld: Vec<f64>,
    /// The flux on each slice (borax: 1 coated): without it the scale on hot iron keeps two faces from joining. It burns off in the fire.
    #[serde(default = "zeros")]
    pub flux: Vec<f64>,
    /// How much slag is left in the metal (each fold works some out), and how much of the earlier joins was left unwelded (a flaw that stays).
    #[serde(default = "stock_slag")]
    pub slag: f64,
    #[serde(default)]
    pub delam: f64,
    /// How much carbon the metal holds (`IRON_CARBON` is plain iron: hardens as it always did), how deep the hard case of a case-hardened bar goes (0 none, 1 as deep as the box could make it),
    /// the carbon of the steel core of a laminated bar (0: none), and how many times it was folded.
    #[serde(default = "iron_carbon")]
    pub carbon: f64,
    #[serde(default)]
    pub case_depth: f64,
    #[serde(default)]
    pub core: f64,
    #[serde(default)]
    pub folds: u32,
    /// Flaws that look sound and are not: a join struck too cool (a cold shut), scale shut between the faces of a join made with no flux, and a bubble of slag a hard blow trapped. Along the slices.
    #[serde(default = "zeros")]
    pub shut: Vec<f64>,
    #[serde(default = "zeros")]
    pub trapped: Vec<f64>,
    #[serde(default = "zeros")]
    pub bubble: Vec<f64>,
    /// What is left of such flaws in the earlier joins (a fold hides them in the metal for good), 0 to 1.
    #[serde(default)]
    pub hidden: f64,
    /// The finish: how bright the surface was polished (0 to 1), how much of it the oil blued, and whether a spot for a rune was engraved (cm from the end, or negative: none).
    #[serde(default)]
    pub polish: f64,
    #[serde(default)]
    pub blue: f64,
    #[serde(default = "no_rune")]
    pub rune_at: f64,
    /// Seconds the graver has been cutting the spot it is at.
    #[serde(default)]
    pub engraving: f64,
    /// How the bar curls on its length, radians a slice, positive when it bulges towards the face that is up: a blow works the face it falls on, and the bar curls away from the hammer.
    /// Heavy hot blows press it flat on the anvil; turning the bar over lets the other face be worked and calms it down.
    #[serde(default = "zeros")]
    pub bow: Vec<f64>,
}

fn no_rune() -> f64 {
    -1.0
}

impl Bar {
    pub fn new(length: f64, width: f64, thick: f64) -> Bar {
        Bar {
            ds: vec![length / N as f64; N],
            dy: vec![width / M as f64; N * M],
            v: vec![length / N as f64 * width / M as f64 * thick; N * M],
            y0: vec![-width / 2.0; N],
            ang: vec![0.0; N],
            t: vec![20.0; N],
            hard: vec![0.0; N],
            tempered_at: vec![20.0; N],
            strain: vec![0.0; N],
            crack: vec![0.0; N],
            hits: 0,
            cold_hits: 0,
            burnt: 0.0,
            worn: vec![0.0; N],
            tip_worn: 0.0,
            tolerance: 0.0,
            eye: None,
            layers: 1,
            weld: ones(),
            flux: zeros(),
            slag: STOCK_SLAG,
            delam: 0.0,
            carbon: IRON_CARBON,
            case_depth: 0.0,
            core: 0.0,
            folds: 0,
            shut: zeros(),
            trapped: zeros(),
            bubble: zeros(),
            hidden: 0.0,
            polish: 0.0,
            blue: 0.0,
            rune_at: -1.0,
            engraving: 0.0,
            bow: zeros(),
        }
    }

    /// Three bars laid one on the other, not welded yet: an iron face, a steel core and an iron face (`core` is the carbon of the steel). Welded, it is a laminated bar.
    pub fn laminated(length: f64, width: f64, thick: f64, core: f64) -> Bar {
        let mut bar = Bar::new(length, width, thick * 3.0);
        bar.layers = 3;
        bar.weld = zeros();
        bar.core = core;
        bar
    }

    /// Two bars of this size laid one on the other, not yet welded: a stack twice as thick that must be brought to welding heat, fluxed and struck to become one piece.
    pub fn stacked(length: f64, width: f64, thick: f64) -> Bar {
        let mut bar = Bar::new(length, width, thick * 2.0);
        bar.layers = 2;
        bar.weld = zeros();
        bar
    }

    /// How high each ring of the bar (`N + 1` of them, at the boundaries between slices) stands over the anvil because of the curl: the bar lies on its high places and the rest is in the air.
    /// A bar that bulges up (positive `bow`) stands on its ends, one that bulges down on its middle. cm.
    pub fn camber(&self) -> Vec<f64> {
        let mut slope = 0.0;
        let mut y = vec![0.0; N + 1];
        let mut x = vec![0.0; N + 1];
        for i in 0..N {
            slope -= self.bow[i];
            y[i + 1] = y[i] + slope * self.ds[i];
            x[i + 1] = x[i] + self.ds[i];
        }
        // the two ends are the supports: take the straight line between them off
        let (y0, y1, len) = (y[0], y[N], x[N].max(1e-9));
        for b in 0..=N {
            y[b] -= y0 + (y1 - y0) * x[b] / len;
        }
        let low = y.iter().cloned().fold(f64::MAX, f64::min);
        for v in y.iter_mut() {
            *v -= low.min(0.0);
        }
        y
    }

    /// How far the middle of the curl stands from the line between the ends of the bar, cm (the biggest rise of `camber` over the lower end).
    pub fn warp_up(&self) -> f64 {
        let c = self.camber();
        let hi = c.iter().cloned().fold(0.0, f64::max);
        let lo = c.iter().cloned().fold(f64::MAX, f64::min);
        hi - lo
    }

    /// The bar turned over about its length: what was the other face is up. Its plan is the mirror of what it was, the curl bulges the other way, and the dents of the eye swap sides.
    pub fn flip_over(&mut self) {
        for i in 0..N {
            let width = self.width_at(i);
            self.y0[i] = -(self.y0[i] + width);
            self.dy[i * M..(i + 1) * M].reverse();
            self.v[i * M..(i + 1) * M].reverse();
            self.ang[i] = -self.ang[i];
            self.bow[i] = -self.bow[i];
        }
        if let Some(eye) = self.eye.as_mut() {
            std::mem::swap(&mut eye.a, &mut eye.b);
            eye.crooked = -eye.crooked;
        }
    }

    /// Distance from the end of the bar to the middle of slice `u` (fractional).
    pub fn at(&self, u: f64) -> f64 {
        let n = (u.floor().max(0.0) as usize).min(N);
        let x: f64 = self.ds[..n].iter().sum();
        x + self.ds.get(n).copied().unwrap_or(0.0) * (u - n as f64)
    }

    /// The slice (fractional) at this distance from the end.
    pub fn index(&self, mut s: f64) -> f64 {
        let mut i = 0;
        while i < N - 1 && s > self.ds[i] {
            s -= self.ds[i];
            i += 1;
        }
        i as f64 + lim(s / self.ds[i], 0.0, 0.999)
    }

    /// Thickness of a strip.
    pub fn h(&self, i: usize, j: usize) -> f64 {
        self.v[i * M + j] / (self.ds[i] * self.dy[i * M + j])
    }

    pub fn width_at(&self, i: usize) -> f64 {
        self.dy[i * M..(i + 1) * M].iter().sum()
    }

    pub fn thick_at(&self, i: usize) -> f64 {
        let v: f64 = self.v[i * M..(i + 1) * M].iter().sum();
        v / (self.ds[i] * self.width_at(i))
    }

    pub fn volume(&self) -> f64 {
        self.v.iter().sum()
    }

    pub fn length(&self) -> f64 {
        self.ds.iter().sum()
    }

    /// How soft the metal is at this heat: a hard cold bar barely gives, a yellow one gives easily.
    pub fn soft(t: f64) -> f64 {
        0.015 + 1.1 * lim((t - 620.0) / 480.0, 0.0, 1.15).powf(1.25)
    }

    /// Axis of the bar: for each slice, where its middle is and where it points.
    pub fn axis(&self) -> Vec<(f64, f64, f64)> {
        let (mut x, mut y, mut a) = (0.0, 0.0, 0.0);
        let mut out = Vec::with_capacity(N);
        for i in 0..N {
            a += self.ang[i] / 2.0;
            x += a.cos() * self.ds[i] / 2.0;
            y += a.sin() * self.ds[i] / 2.0;
            out.push((x, y, a));
            x += a.cos() * self.ds[i] / 2.0;
            y += a.sin() * self.ds[i] / 2.0;
            a += self.ang[i] / 2.0;
        }
        out
    }

    fn spoil(&mut self, i: usize, by: f64) {
        self.strain[i] += by;
        if self.strain[i] > 1.0 {
            self.crack[i] = (self.crack[i] + 0.35).min(1.0);
            self.strain[i] = 0.5;
        }
    }

    /// The heat under which a blow does harm: a hand that knows cold iron cracks it a little later.
    fn cold_below(&self, base: f64) -> f64 {
        base - 45.0 * self.tolerance
    }

    /// How much harm a blow of this force does to iron of this heat (before the hand that knows it).
    fn cold_harm(&self, near: usize, force: f64) -> f64 {
        force * (1.0 - self.t[near] / 760.0) * if self.hard[near] > 0.3 { 0.9 } else { 0.24 } * (1.0 - 0.5 * self.tolerance)
    }

    pub(crate) fn cold_blow(&mut self, near: usize, force: f64) {
        if self.t[near] < self.cold_below(690.0) {
            self.cold_hits += 1;
            let r = self.cold_harm(near, force);
            for i in near.saturating_sub(1)..=(near + 1).min(N - 1) {
                self.spoil(i, r * if i == near { 1.0 } else { 0.4 });
            }
        }
    }

    /// A blow with the bar lying flat on the anvil: `s` along it, `y` across, `force` 0 to 1, the hammer square on it. Gives how much the metal gave.
    pub fn hit(&mut self, s: f64, y: f64, force: f64, face: usize) -> f64 {
        self.hit_blow(Blow::new(s, y, force, face))
    }

    /// A blow with the bar lying flat, with all of it: where, how hard, with what face of the hammer, at what angle, and what is under the bar there. Gives how much the metal gave.
    ///
    /// * the face of the hammer decides how the metal runs (the cross peen lengthens, the straight peen widens, the flat does both), and turned against the bar by `angle` the lengthening and
    ///   the widening trade places and the metal is pushed sideways, so the bar turns;
    /// * the free end flows a little more readily than the middle, so the last slices are not left a blob of the stock;
    /// * where the anvil is not under the bar the blow does not draw it, it bends it down over the edge; at the very edge of the anvil it draws the supported side faster;
    /// * a blow works the face it falls on: the bar curls away from the hammer (`bow`), and a heavy hot blow presses it flat again.
    pub fn hit_blow(&mut self, blow: Blow) -> f64 {
        self.hit_blow_inner(blow, None)
    }

    /// `hit_blow`, or with the places that lie on the anvil given (`held`, a slice each: the work of `lay.rs` finds them from how the piece is laid) the section work alone: what the piece does
    /// bending, curling and pressing flat is then worked out by the caller.
    pub(crate) fn hit_blow_inner(&mut self, blow: Blow, held_mask: Option<&[bool]>) -> f64 {
        let Blow { s, y, force, angle, under, .. } = blow;
        let base = FACES[blow.face.min(FACES.len() - 1)];
        let (c2, s2) = (angle.cos().powi(2), angle.sin().powi(2));
        let f = Face { name: base.name, sx: base.sx * c2 + base.sy * s2, sy: base.sy * c2 + base.sx * s2, a: base.a * c2 + (1.0 - base.a) * s2 };
        let skew = (2.0 * angle).sin();
        let length = self.length();
        let (mut x, mut gave, mut near, mut dp) = (0.0, 0.0, 0usize, 9.0);
        self.hits += 1;
        self.roughen();
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            let dx = cx - s;
            if dx.abs() < dp {
                dp = dx.abs();
                near = i;
            }
            if dx.abs() > f.sx * 3.2 {
                continue;
            }
            let (held, lip) = match (held_mask, under) {
                (Some(mask), _) => (mask[i], 1.0),
                (None, Under::Anvil) => (true, 1.0),
                (None, Under::Stretch(lo, hi)) => (cx >= lo && cx <= hi, if cx >= lo && cx <= hi && ((cx - lo) < 1.2 || (hi - cx) < 1.2) { 1.3 } else { 1.0 }),
            };
            // the free end flows more readily: a blow within reach of it works its last slices a little harder
            let ends = 1.0 + 0.5 * lim(1.0 - cx.min(length - cx) / (f.sx * 1.3), 0.0, 1.0);
            let l = self.width_at(i);
            let mid = self.y0[i] + l / 2.0;
            let reach = (-dx * dx / (2.0 * f.sx * f.sx)).exp();
            let soft = Self::soft(self.t[i]);
            let m = soft * force * 0.42 * reach * if held { lip * ends } else { 0.12 };
            let (mut yy, mut sum, mut mom, mut iner, mut left) = (self.y0[i], 0.0, 0.0, 0.0, 0.0);
            for j in 0..M {
                let k = i * M + j;
                let c = yy + self.dy[k] / 2.0;
                yy += self.dy[k];
                let g = self.h(i, j);
                let q = m * (-((c - y) * (c - y)) / (2.0 * f.sy * f.sy)).exp() * g / (g + 0.22);
                let w = self.dy[k] / l;
                sum += q * w;
                mom += q * f.a * (c - mid) * w;
                iner += (c - mid) * (c - mid) * w;
                let new = self.dy[k] * (q * (1.0 - f.a)).exp();
                if c < y {
                    left += new - self.dy[k];
                }
                self.dy[k] = new;
            }
            self.y0[i] -= left;
            self.ang[i] -= 0.55 * mom / (iner + 0.05) * self.ds[i];
            // a blow oblique to the bar pushes the metal sideways along the line of the hammer: the bar turns
            self.ang[i] += SKEW * skew * sum;
            self.ds[i] *= (sum * f.a).exp();
            gave += sum;
            let work = soft.min(1.0) * reach;
            if held_mask.is_some() {
                continue;
            }
            if held {
                let curl = CURL * work * (1.15 - force).max(0.15);
                let press = (FLATTEN * work * force).clamp(0.0, 0.5);
                self.bow[i] = self.bow[i] * (1.0 - press) + curl;
            } else {
                // nothing under it: it bends down over the edge of the anvil
                self.bow[i] += DROOP * work * force;
            }
        }
        // a crack at welding heat closes under the hammer: this is how a worn piece is mended
        let mut x = 0.0;
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            if (cx - s).abs() < f.sx * 2.6 && self.t[i] > 1000.0 && self.t[i] < 1290.0 && (self.crack[i] > 0.0 || self.strain[i] > 0.0) {
                let closes = force * Self::soft(self.t[i]) * 0.55;
                self.crack[i] = (self.crack[i] - closes).max(0.0);
                self.strain[i] *= 1.0 - 0.5 * closes.min(1.0);
            }
        }
        self.weld_blow(s, f.sx, force);
        if let Some(eye) = self.eye.clone()
            && eye.open
            && (self.at(eye.at) - s).abs() < eye.half_length + f.sx
        {
            let c = lim(Self::soft(self.t[near]) * force, 0.0, 1.0);
            if let Some(e) = self.eye.as_mut() {
                e.gap *= 1.0 - 0.3 * c;
            }
        }
        self.cold_blow(near, force);
        gave
    }

    /// How well a slice stands on its edge (0 to 1): a tall thin section (a knife blade) has no thickness to stand on and bends away from a blow on its edge instead of taking it; one as thick as it is tall stands firm.
    pub fn edge_firm(&self, i: usize) -> f64 {
        smooth(0.06, 0.3, self.thick_at(i) / self.width_at(i).max(1e-6))
    }

    /// A blow with the bar rolled a quarter turn about its length, standing on its edge (the one at the high side of the plan, `y0 + width`): with all of it, as `hit_blow`.
    ///
    /// The bar is the same bar, so the same hammer does the same work with width and thickness swapped: the metal is squeezed down the width (which is now the height), lengthens by the share the face of
    /// the hammer sends along the bar (`Face::a`) and the rest thickens it. Flat on the face, the same blows spread the width and thin the thickness. The foot stays on the anvil (`y0` does not move) and the
    /// edge that takes the blow comes down the most. An arch of the plan (it stands up in the air when rolled) is pressed flat under the hammer; a stretch with nothing under it droops in the plan.
    /// A section much taller than it is thick (`edge_firm`) gives only a little: it has nothing to stand on.
    pub fn hit_blow_on_edge(&mut self, blow: Blow) -> f64 {
        self.hit_blow_on_edge_inner(blow, None)
    }

    /// `hit_blow_on_edge`, or with the places that lie on the anvil given: then only the section work is done here (see `hit_blow_inner`).
    pub(crate) fn hit_blow_on_edge_inner(&mut self, blow: Blow, held_mask: Option<&[bool]>) -> f64 {
        let Blow { s, force, angle, under, .. } = blow;
        let base = FACES[blow.face.min(FACES.len() - 1)];
        let (c2, s2) = (angle.cos().powi(2), angle.sin().powi(2));
        let (sx, a) = (base.sx * c2 + base.sy * s2, base.a * c2 + (1.0 - base.a) * s2);
        let skew = (2.0 * angle).sin();
        let pressure = (1.5 / sx).sqrt();
        let length = self.length();
        let (mut x, mut gave, mut near, mut dp) = (0.0, 0.0, 0usize, 9.0);
        self.hits += 1;
        self.roughen();
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            let dx = cx - s;
            if dx.abs() < dp {
                dp = dx.abs();
                near = i;
            }
            if dx.abs() > sx * 3.2 {
                continue;
            }
            let (held, lip) = match (held_mask, under) {
                (Some(mask), _) => (mask[i], 1.0),
                (None, Under::Anvil) => (true, 1.0),
                (None, Under::Stretch(lo, hi)) => (cx >= lo && cx <= hi, if cx >= lo && cx <= hi && ((cx - lo) < 1.2 || (hi - cx) < 1.2) { 1.3 } else { 1.0 }),
            };
            let ends = 1.0 + 0.5 * lim(1.0 - cx.min(length - cx) / (sx * 1.3), 0.0, 1.0);
            let l = self.width_at(i);
            let reach = (-dx * dx / (2.0 * sx * sx)).exp();
            let soft = Self::soft(self.t[i]);
            let firm = 0.06 + 0.94 * self.edge_firm(i);
            // a narrow face (the cross peen) is a line of the same hammer: it presses harder and moves more where it falls
            let m = soft * force * 0.42 * reach * firm * l / (l + 0.22) * pressure * if held { lip * ends } else { 0.12 };
            let mut sum = 0.0;
            for j in 0..M {
                let k = i * M + j;
                // the strips are stacked along the width: the top one (the highest `j`) takes the blow, the foot is held by the anvil
                let u = (j as f64 + 0.5) / M as f64;
                let q = m * (0.55 + 0.9 * u);
                sum += q * self.dy[k] / l;
                self.dy[k] *= (-q).exp();
            }
            self.ds[i] *= (sum * a).exp();
            self.ang[i] += SKEW * skew * sum;
            gave += sum;
            let work = soft.min(1.0) * reach;
            if held_mask.is_some() {
                continue;
            }
            if held {
                if self.ang[i] < 0.0 {
                    self.ang[i] *= 1.0 - (work * force * 0.5).clamp(0.0, 0.6);
                }
            } else {
                // the part hanging past the far edge of the anvil turns down, the part hanging before the near edge turns down the other way (it climbs towards the anvil)
                let hangs_before = matches!(under, Under::Stretch(lo, _) if cx < lo);
                self.ang[i] += DROOP * work * force * if hangs_before { 1.0 } else { -1.0 };
            }
        }
        let mut x = 0.0;
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            if (cx - s).abs() < sx * 2.6 && self.t[i] > 1000.0 && self.t[i] < 1290.0 && (self.crack[i] > 0.0 || self.strain[i] > 0.0) {
                let closes = force * Self::soft(self.t[i]) * 0.55;
                self.crack[i] = (self.crack[i] - closes).max(0.0);
                self.strain[i] *= 1.0 - 0.5 * closes.min(1.0);
            }
        }
        self.cold_blow(near, force);
        gave
    }

    /// How ready the iron of a slice is to weld: a narrow band of heat (yellow to white), too cool is no weld and above it the metal burns.
    pub fn welding_heat(t: f64) -> f64 {
        smooth(1130.0, 1185.0, t) * (1.0 - smooth(1262.0, 1296.0, t))
    }

    /// A flat blow at `s` presses the two faces of the stack together where they are hot enough and fluxed. Nothing else makes a weld.
    ///
    /// Whether the join can close at a slice: it is in the middle of the bar, or the slice on the middle side of it is already welded.
    pub fn ready(&self, i: usize) -> bool {
        let length = self.length();
        let mid = length / 2.0;
        let cx: f64 = self.ds[..i].iter().sum::<f64>() + self.ds[i] / 2.0;
        let toward = if cx < mid { (i + 1).min(N - 1) } else { i.saturating_sub(1) };
        (cx - mid).abs() < 0.12 * length || self.weld[toward] >= 0.5
    }

    /// The join closes from the middle out, so that the slag and the scale are squeezed to the edges: a blow where the middle side is not welded yet makes nothing, and a hard one there (or a hard first
    /// blow anywhere) shuts a bubble of slag inside. A blow a little too cool for welding makes a **cold shut**: the faces stick and look joined, and are not. With no flux the scale stays between them
    /// (a weak spot that looks welded). None of the three shows on the bar: only the ring of a tap tells (`tap`), and a good weld struck over a cold shut mends it.
    fn weld_blow(&mut self, s: f64, reach: f64, force: f64) {
        if self.layers < 2 {
            return;
        }
        let length = self.length();
        let mid = length / 2.0;
        let press = lim(force / 0.45, 0.0, 1.0);
        let mut centres = [0.0; N];
        let mut x = 0.0;
        for i in 0..N {
            centres[i] = x + self.ds[i] / 2.0;
            x += self.ds[i];
        }
        // the middle first, then outwards on both sides: the join closes in that order
        let order: Vec<usize> = (0..N).filter(|&i| centres[i] < mid).rev().chain((0..N).filter(|&i| centres[i] >= mid)).collect();
        for i in order {
            let cx = centres[i];
            let dx = cx - s;
            if dx.abs() > reach * 3.2 {
                continue;
            }
            let g = (-dx * dx / (2.0 * reach * reach)).exp();
            let heat = Self::welding_heat(self.t[i]);
            let cool = smooth(1010.0, 1130.0, self.t[i]) * (1.0 - heat);
            let fluxed = lim(self.flux[i] * 1.25, 0.0, 1.0);
            // from the middle out: this slice is in the middle, or the one on the middle side of it is welded
            let ready = self.ready(i);
            if self.weld[i] >= 1.0 && self.shut[i] <= 0.0 {
                continue;
            }
            if !ready {
                // outside in: nothing takes, and a hard blow shuts the slag in
                if force > 0.55 && heat > 0.3 {
                    self.bubble[i] = (self.bubble[i] + (force - 0.55) * 2.2 * g).min(1.0);
                }
                continue;
            }
            let proper = 0.55 * heat * press * g * fluxed;
            let dirty = 0.55 * heat * press * g * (1.0 - fluxed) * 0.4;
            let tack = 0.55 * cool * press * g * fluxed * 0.9;
            let before = self.weld[i];
            self.weld[i] = (self.weld[i] + proper + dirty + tack).min(1.0);
            self.shut[i] = (self.shut[i] + tack).min(1.0);
            self.trapped[i] = (self.trapped[i] + dirty).min(1.0);
            // a hot clean blow closes what a cool one only stuck, and a light one on the middle side pushes a bubble and some slag out
            if proper > 0.0 {
                self.shut[i] = (self.shut[i] - 1.4 * proper).max(0.0);
                if force <= 0.55 {
                    self.bubble[i] = (self.bubble[i] - 0.6 * proper).max(0.0);
                    self.slag = (self.slag - 0.0001 * g).max(0.02);
                }
            }
            // the first blow on a join that is still open: hard, it shuts a bubble in
            if before < 0.15 && force > 0.7 && heat > 0.3 {
                self.bubble[i] = (self.bubble[i] + (force - 0.7) * 1.6 * g).min(1.0);
            }
        }
    }

    /// How much of the join of the layers is really sound along the bar, 0 to 1: a cold shut, scale and a bubble look welded and are not. 1 for a solid bar.
    pub fn sound(&self) -> f64 {
        if self.layers < 2 {
            return 1.0;
        }
        (0..N).map(|i| (self.weld[i] - self.shut[i] - self.trapped[i]).max(0.0) * (1.0 - 0.7 * self.bubble[i])).sum::<f64>() / N as f64
    }

    /// The hidden flaw of the metal, 0 to 1: what the earlier joins left shut in it, and what the latest has now.
    pub fn flawed(&self) -> f64 {
        let now = (0..N).map(|i| (self.shut[i] + self.trapped[i]).min(self.weld[i]).max(self.bubble[i] * 0.7).min(1.0)).sum::<f64>() / N as f64;
        (self.hidden + now).min(1.0)
    }

    /// Listens to the bar struck lightly with the hammer at `s` cm from its end. `sense` is the smith's ear (1 ordinary, up to 2: Perception).
    /// Gives how sound it rings, 0 (a dull thud) to 1 (a clear ring), and how sure the ear is: a poor ear can take one for the other.
    pub fn tap(&self, s: f64, sense: f64) -> (f64, f64) {
        let u = self.index(s.clamp(0.0, self.length())) as usize;
        let (mut bad, mut seen) = (0.0, 0.0);
        for i in u.saturating_sub(3)..(u + 4).min(N) {
            let w = 1.0 - (i as f64 - u as f64).abs() / 4.0;
            bad += w * (self.shut[i] + self.trapped[i]).min(self.weld[i].max(0.05)).max(self.bubble[i] * 0.8).min(1.0);
            seen += w;
        }
        let local = if seen > 0.0 { bad / seen } else { 0.0 };
        // the older joins ring through the whole bar
        let dull = (local + 0.6 * self.hidden).min(1.0);
        let sure = lim(0.35 + 0.35 * (sense - 0.5), 0.2, 1.0);
        // a poor ear is off by an amount that depends on where it listens
        let n = (s * 12.9898 + f64::from(self.hits) * 0.37).sin() * 43758.547;
        let slip = (n - n.floor() - 0.5) * 2.0 * (1.0 - sure) * 0.5;
        (lim(1.0 - dull + slip, 0.0, 1.0), sure)
    }

    /// Flux (borax) thrown on the part of the bar from `from` to `to` cm: it sticks only to iron that is hot (above a dull red). Gives how much of the bar took it, 0 to 1.
    pub fn add_flux(&mut self, from: f64, to: f64) -> f64 {
        let (mut x, mut took, mut seen) = (0.0, 0.0, 0.0);
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            if cx < from || cx > to {
                continue;
            }
            seen += 1.0;
            if self.t[i] >= 650.0 {
                self.flux[i] = 1.0;
                took += 1.0;
            }
        }
        if seen > 0.0 { took / seen } else { 0.0 }
    }

    /// How well the latest join of the layers is welded: 1 for a solid bar.
    pub fn welded(&self) -> f64 {
        if self.layers < 2 { 1.0 } else { self.weld.iter().sum::<f64>() / N as f64 }
    }

    /// What is wrong with the joins of the layers, 0 to 1: the earlier ones left open or shut with a flaw, and the latest as it stands (a cold shut, scale and a bubble count, though they do not show).
    pub fn laminated_flaw(&self) -> f64 {
        (self.delam + self.hidden + if self.layers < 2 { 0.0 } else { 1.0 - self.sound() }).min(1.0)
    }

    /// Folds the bar over on itself in the middle: half as long, twice as thick, two more layers laid together and not welded yet. It must be hot all along or it cracks at the bend.
    /// The first fold also works some slag out (each one more does). Says why when it will not.
    pub fn fold(&mut self) -> Result<(), &'static str> {
        if self.length() < 7.0 {
            return Err("It is too short to fold.");
        }
        if self.eye.is_some() {
            return Err("It has an eye: fold before punching it.");
        }
        if self.core > 0.0 {
            return Err("A laminated bar is not folded: the steel core would mix into the iron.");
        }
        if self.coldest() < 820.0 {
            return Err("Too cold to fold: it would crack at the bend. Heat it all along.");
        }
        let half = N / 2;
        let take = |v: &Vec<f64>, a: usize| (v[a], v[N - 1 - a]);
        let (mut ds, mut dy, mut v, mut y0, mut ang) = (vec![0.0; N], vec![0.0; N * M], vec![0.0; N * M], vec![0.0; N], vec![0.0; N]);
        let (mut t, mut strain, mut crack, mut worn, mut flux) = (vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N], vec![0.0; N]);
        for p in 0..half {
            let (da, db) = take(&self.ds, p);
            let (ya, yb) = take(&self.y0, p);
            let (aa, ab) = take(&self.ang, p);
            let (ta, tb) = take(&self.t, p);
            let (sa, sb) = take(&self.strain, p);
            let (ca, cb) = take(&self.crack, p);
            let (wa, wb) = take(&self.worn, p);
            let (fa, fb) = take(&self.flux, p);
            // the two halves, one on the other: lengths and widths average, the volume adds up
            for k in 0..2 {
                let at = p * 2 + k;
                ds[at] = (da + db) / 4.0;
                y0[at] = (ya + yb) / 2.0;
                ang[at] = (aa + ab) / 4.0;
                t[at] = (ta + tb) / 2.0;
                strain[at] = (sa + sb) / 2.0;
                crack[at] = ca.max(cb);
                worn[at] = (wa + wb) / 2.0;
                flux[at] = fa.min(fb);
                for j in 0..M {
                    dy[at * M + j] = (self.dy[p * M + j] + self.dy[(N - 1 - p) * M + j]) / 2.0;
                    v[at * M + j] = (self.v[p * M + j] + self.v[(N - 1 - p) * M + j]) / 2.0;
                }
            }
        }
        self.delam = (self.delam + if self.layers < 2 { 0.0 } else { 1.0 - self.welded() }).min(1.0);
        // what the join hid in itself stays in the metal for good
        self.hidden = (self.hidden + if self.layers < 2 { 0.0 } else { (self.welded() - self.sound()).max(0.0) }).min(1.0);
        self.shut = zeros();
        self.trapped = zeros();
        self.bubble = zeros();
        self.ds = ds;
        self.dy = dy;
        self.v = v;
        self.y0 = y0;
        self.ang = ang;
        self.bow = zeros();
        self.t = t;
        self.strain = strain;
        self.crack = crack;
        self.worn = worn;
        self.flux = flux;
        self.hard.fill(0.0);
        self.tempered_at.fill(20.0);
        self.weld = zeros();
        self.layers = (self.layers * 2).min(64);
        self.slag *= 0.55;
        self.folds += 1;
        // the case is worked into the core, and a little of every fold is lost to the scale
        self.case_depth = 0.0;
        self.polish = 0.0;
        self.blue = 0.0;
        for v in self.v.iter_mut() {
            *v *= 0.99;
        }
        if self.folds > SWEET_FOLDS {
            // too many folds: the carbon burns out (steel goes back to soft iron) and 5% of the bar with it
            self.carbon = (self.carbon - 0.14).max(0.0);
            for v in self.v.iter_mut() {
                *v *= 0.95;
            }
            self.burnt += 0.05;
        }
        Ok(())
    }

    /// A blow with the bar standing on its edge, on the edge that is up (`side` 1 or -1): it narrows, thickens, and takes out the belly that is up.
    pub fn hit_edge(&mut self, s: f64, side: f64, force: f64) -> f64 {
        let (mut x, mut gave, mut near, mut dp) = (0.0, 0.0, 0usize, 9.0);
        self.hits += 1;
        self.roughen();
        let sx = 2.6;
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            let dx = cx - s;
            if dx.abs() < dp {
                dp = dx.abs();
                near = i;
            }
            if dx.abs() > sx * 3.2 {
                continue;
            }
            let w = (-dx * dx / (2.0 * sx * sx)).exp();
            let l = self.width_at(i);
            let m = Self::soft(self.t[i]) * force * 0.34 * w * l / (l + 0.8);
            let mut took = 0.0;
            for j in 0..M {
                let k = i * M + j;
                let u = if side > 0.0 { (j as f64 + 0.5) / M as f64 } else { 1.0 - (j as f64 + 0.5) / M as f64 };
                let q = m * (0.45 + 1.1 * u);
                let new = self.dy[k] * (-q).exp();
                took += self.dy[k] - new;
                self.dy[k] = new;
            }
            if side < 0.0 {
                self.y0[i] += took;
            }
            self.ds[i] *= (m * 0.22).exp();
            gave += m;
        }
        let lo = near.saturating_sub(7);
        let hi = (near + 8).min(N);
        let sum: f64 = self.ang[lo..hi].iter().sum();
        if sum * side < 0.0 {
            let q = lim(Self::soft(self.t[near]) * force * 1.3, 0.0, 0.8);
            for i in near.saturating_sub(5)..(near + 6).min(N) {
                let d = i as f64 - near as f64;
                self.ang[i] *= 1.0 - q * (-(d * d) / 18.0).exp();
            }
            gave += q * 0.2;
        }
        if self.t[near] < self.cold_below(690.0) {
            self.cold_hits += 1;
            let r = self.cold_harm(near, force);
            self.spoil(near, r);
        }
        gave
    }

    /// A punch, bar standing on its edge: each side sinks its own dent, and when the two meet the eye opens and the next blows widen it.
    pub fn punch(&mut self, s: f64, side: f64, force: f64) -> f64 {
        let u = self.index(s);
        let i = u.floor() as usize;
        let q = Self::soft(self.t[i]) * force;
        self.hits += 1;
        if self.t[i] < self.cold_below(780.0) {
            self.cold_hits += 1;
            self.spoil(i, force * 0.35 * (1.0 - 0.5 * self.tolerance));
            return 0.0;
        }
        let w = self.width_at(i);
        let mut eye = self.eye.take().unwrap_or_default();
        let mut spoil: Option<(usize, f64)> = None;
        let mut result = q;
        if !eye.open {
            let slot = if side > 0.0 { &mut eye.a } else { &mut eye.b };
            match slot {
                Some((cu, depth)) => {
                    let weight = *depth / (*depth + 0.3);
                    *cu = *cu * weight + u * (1.0 - weight);
                    *depth += 0.3 * q * 2.8 / w;
                }
                None => *slot = Some((u, 0.3 * q * 2.8 / w)),
            }
            let depth = eye.a.map_or(0.0, |c| c.1) + eye.b.map_or(0.0, |c| c.1);
            if depth >= 1.0 {
                let a = eye.a.or(eye.b).unwrap();
                let b = eye.b.or(eye.a).unwrap();
                eye.open = true;
                eye.at = (a.0 + b.0) / 2.0;
                eye.crooked = (self.at(a.0) - self.at(b.0)) / w;
                eye.half_length = 0.7;
                eye.gap = 0.45;
                eye.one_side = eye.a.is_none() || eye.b.is_none();
                if eye.one_side {
                    spoil = Some((eye.at.floor() as usize, 0.9));
                }
            }
        } else if (self.at(eye.at) - s).abs() < eye.half_length + 0.8 {
            let c = eye.at.floor() as usize;
            let x = self.at(eye.at);
            eye.half_length = (eye.half_length + 0.11 * q).min(1.9);
            eye.gap = (eye.gap + 0.15 * q).min(2.7);
            let t = self.thick_at(c);
            let near_end = x.min(self.length() - x) < eye.half_length + 0.45;
            spoil = Some((c, 0.5 * (eye.gap / t - 0.95).max(0.0) + if near_end { 0.4 } else { 0.0 }));
        } else {
            result = 0.0;
        }
        self.eye = Some(eye);
        if let Some((c, by)) = spoil {
            self.spoil(c, by);
        }
        result
    }

    /// The bar as one line of text (numbers to five places), to keep a forged head in a bag.
    pub fn to_text(&self) -> String {
        let mut bar = self.clone();
        for list in [&mut bar.ds, &mut bar.dy, &mut bar.v, &mut bar.y0, &mut bar.ang, &mut bar.t, &mut bar.hard, &mut bar.tempered_at, &mut bar.strain, &mut bar.crack, &mut bar.worn, &mut bar.weld] {
            for x in list.iter_mut() {
                *x = (*x * 1.0e5).round() / 1.0e5;
            }
        }
        bar.flux.fill(0.0);
        serde_json::to_string(&bar).unwrap_or_default()
    }

    /// A bar kept by `to_text`.
    pub fn from_text(text: &str) -> Option<Bar> {
        serde_json::from_str(text).ok()
    }

    /// The open eye as the haft meets it, if there is one.
    pub fn eye_size(&self) -> Option<EyeSize> {
        let e = self.eye.as_ref().filter(|e| e.open)?;
        let slice = (e.at.floor().max(0.0) as usize).min(N - 1);
        Some(EyeSize { length: e.half_length * 2.0, opening: e.gap, at: self.at(e.at), crooked: e.crooked, depth: self.width_at(slice) })
    }

    /// How open the eye is at slice `i`, seen from one side (1 or -1).
    pub fn eye_gap(&self, i: usize, side: f64) -> f64 {
        let Some(f) = &self.eye else { return 0.0 };
        let x = self.at(i as f64 + 0.5);
        if f.open {
            let d = (x - self.at(f.at) - side * f.crooked * self.width_at(i) / 2.0) / f.half_length;
            return if d * d < 1.0 { f.gap * (1.0 - d * d).sqrt() } else { 0.0 };
        }
        let Some((u, depth)) = (if side > 0.0 { f.a } else { f.b }) else { return 0.0 };
        let d = (x - self.at(u)) / 0.7;
        if d * d < 1.0 { 0.45 * (depth * 1.6).min(1.0) * (1.0 - d * d).sqrt() } else { 0.0 }
    }

    /// On the horn of the anvil the bar has nothing under it, and the blow bends it away from the hammer.
    pub fn bend(&mut self, s: f64, side: f64, force: f64) -> f64 {
        let u = self.index(s);
        let c = u.floor() as usize;
        let q = Self::soft(self.t[c]) * force * 0.2 / (0.35 + self.width_at(c) * 0.22);
        self.hits += 1;
        let mut x = 0.0;
        for i in 0..N {
            let dx = x + self.ds[i] / 2.0 - s;
            x += self.ds[i];
            if dx.abs() < 6.0 {
                self.ang[i] -= side * q * (-dx * dx / 4.5).exp() * self.ds[i] / 8.5;
            }
        }
        if self.t[c] < self.cold_below(690.0) {
            self.cold_hits += 1;
            let r = self.cold_harm(c, force);
            self.spoil(c, r);
        }
        q
    }

    /// Time passes: the bar cools, heat walks along it, and the fire heats what is in it. `fire`: (its heat, from, to) in cm along the bar.
    pub fn pass(&mut self, dt: f64, fire: Option<(f64, f64, f64)>) {
        // heat walking between slices is stable only for short steps: the shorter the bar the shorter they must be (a short head or a chisel is under ten centimetres)
        let shortest = self.ds.iter().cloned().fold(f64::MAX, f64::min).max(0.02);
        let longest_step = 0.4 * shortest * shortest / 0.11;
        let steps = (dt / longest_step).ceil().max(1.0) as usize;
        for _ in 0..steps {
            self.pass_once(dt / steps as f64, fire);
        }
    }

    fn pass_once(&mut self, dt: f64, fire: Option<(f64, f64, f64)>) {
        let before = self.t.clone();
        let mut x = 0.0;
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            let thick = self.thick_at(i);
            let width = self.width_at(i);
            let g = (thick * width / (thick + width) * 1.6).max(COOL_FLOOR);
            let k = (self.t[i] + 273.0) / 1000.0;
            let mut d = -COOLING * (7.5 * (k.powi(4) - 0.0074) + 0.012 * (self.t[i] - 20.0)) / g;
            if let Some((heat, from, to)) = fire {
                let inside = smooth(from - 2.5, from + 1.5, cx) * (1.0 - smooth(to - 1.5, to + 2.5, cx));
                d = d * (1.0 - inside) + inside * (heat - self.t[i]) * 0.2 / g.sqrt();
            }
            let a = before[i.saturating_sub(1)];
            let b = before[(i + 1).min(N - 1)];
            d += (a + b - 2.0 * before[i]) * 0.11 / (self.ds[i] * self.ds[i]);
            self.t[i] = lim(self.t[i] + d * dt, 20.0, 1500.0);
            if self.hard[i] > 0.0 {
                self.tempered_at[i] = self.tempered_at[i].max(self.t[i]);
                if self.t[i] > 720.0 {
                    self.hard[i] = 0.0;
                }
            }
            // flux flows over the hot iron and is used up there: it is gone sooner the hotter it is
            if self.flux[i] > 0.0 && self.t[i] > 950.0 {
                self.flux[i] = (self.flux[i] - dt * (0.012 + 0.00035 * (self.t[i] - 950.0))).max(0.0);
            }
            if self.t[i] > 1290.0 {
                let gone = 1.0 - 0.02 * dt * (self.t[i] - 1290.0) / 60.0;
                for j in 0..M {
                    self.v[i * M + j] *= gone;
                }
                self.burnt += dt / N as f64;
                self.spoil(i, dt * 0.12);
            }
        }
    }

    /// Dips the bar in water: what was between 760 and 950 hardens. Too hot cracks; unequal sides bend. `from`/`to`: the part dipped, in cm from the end.
    pub fn quench(&mut self, from: f64, to: f64) {
        self.quench_in(from, to, false);
    }

    /// Dips the bar in water or in oil. Oil is gentler: steel is less likely to crack in it and it hardens a little less. Steel (more carbon) hardens harder than iron and cracks sooner in water;
    /// a bar with little carbon never gets really hard. A polished bar dipped in oil at the heat of blue (a little over 270 degrees, after tempering) takes the blue of oil bluing, which keeps rust off.
    pub fn quench_in(&mut self, from: f64, to: f64, oil: bool) {
        let gain = self.carbon - IRON_CARBON;
        let k = lim(1.0 + 1.2 * gain, 0.5, 1.35) * if oil { 0.9 } else { 1.0 };
        let crack_from = 1040.0 - 200.0 * gain.max(0.0) + if oil { 160.0 } else { 0.0 };
        let mut x = 0.0;
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            if cx < from || cx > to {
                continue;
            }
            let t = self.t[i];
            if oil && self.polish > 0.2 && (240.0..=420.0).contains(&t) {
                self.blue = (self.blue + 0.34 * self.polish).min(1.0);
            }
            let hardened = (smooth(735.0, 790.0, t) * (1.0 - 0.45 * smooth(960.0, 1150.0, t)) * k).min(1.0);
            self.hard[i] = (self.hard[i] * if t < 720.0 { 1.0 } else { 0.0 }).max(hardened);
            if t > 720.0 {
                self.tempered_at[i] = 20.0;
            }
            let (mut a, mut b) = (0.0, 0.0);
            for j in 0..M {
                if j < M / 2 {
                    a += self.v[i * M + j];
                } else {
                    b += self.v[i * M + j];
                }
            }
            if t > 735.0 {
                self.ang[i] += 0.05 * (b - a) / (a + b) * self.ds[i] * if oil { 0.5 } else { 1.0 };
                if t > crack_from {
                    let by = 0.6 * smooth(crack_from, crack_from + 160.0, t) + self.strain[i] * 0.5;
                    self.spoil(i, by);
                }
            }
            self.t[i] = 25.0;
        }
    }

    /// The finish is struck off by the hammer: the polish, the blue and the engraved spot.
    pub(crate) fn roughen(&mut self) {
        self.polish = 0.0;
        self.blue = 0.0;
        self.rune_at = -1.0;
    }

    /// Holds the grindstone's soft wheel on the bar, `dt` seconds: the surface goes bright. It takes no metal and gives no heat worth speaking of.
    pub fn polish_by(&mut self, dt: f64, force: f64) -> f64 {
        let before = self.polish;
        self.polish = (self.polish + dt * force * 0.32).min(1.0);
        self.polish - before
    }

    /// The graver cuts a small flat for a rune at `s` cm from the end. It skates off hard metal: it only bites iron that is soft or has been tempered to blue. True when it bit.
    pub fn engrave_at(&mut self, s: f64, dt: f64) -> bool {
        let i = (self.index(s.clamp(0.0, self.length())) as usize).min(N - 1);
        if self.firm(i) > 0.55 {
            return false;
        }
        self.engraving += dt;
        if self.engraving >= 1.6 {
            self.rune_at = s;
            self.engraving = 0.0;
        }
        true
    }

    /// The bar rests in a closed box of charcoal and ground bone in the fire for `hours` at `heat` degrees: the carbon creeps into the iron from the outside. Too cool does nothing, too hot
    /// burns the iron and melts the case away. Gives the depth of the case that was added.
    pub fn cement(&mut self, hours: f64, heat: f64, bone: f64) -> f64 {
        let window = smooth(790.0, 880.0, heat) * (1.0 - smooth(990.0, 1080.0, heat));
        let scorch = smooth(1100.0, 1230.0, heat);
        let by = hours * 0.17 * window * (0.7 + 0.3 * lim(bone, 0.0, 1.0));
        self.case_depth = (self.case_depth + by - hours * 0.2 * scorch).clamp(0.0, 1.0);
        self.carbon = IRON_CARBON + 0.5 * self.case_depth;
        if scorch > 0.0 {
            self.burnt += hours * 0.05 * scorch;
        }
        by
    }

    /// The tip against the stone: the edge of a chisel or an axe. `y` is where across the width the stone touches.
    pub fn grind_tip(&mut self, y: f64, dt: f64, force: f64) -> f64 {
        let (mut d, mut took) = (0.0, 0.0);
        for i in (0..N).rev() {
            if d >= 1.3 {
                break;
            }
            let c = d + self.ds[i] / 2.0;
            d += self.ds[i];
            let mut o = self.y0[i];
            for j in 0..M {
                let k = i * M + j;
                let m = o + self.dy[k] / 2.0;
                o += self.dy[k];
                let w = (-((m - y) * (m - y)) / 1.6).exp();
                let g = self.h(i, j);
                let target = 0.015 + c * 0.36;
                if g > target && w > 0.03 {
                    let q = (g - target) * (1.0 - (-dt * force * w * 2.4).exp());
                    self.v[k] -= q * self.ds[i] * self.dy[k];
                    took += q;
                }
            }
            if self.t[i] < 700.0 {
                self.t[i] = (self.t[i] + dt * force * 20.0).min(700.0);
            }
            if self.hard[i] > 0.0 {
                self.tempered_at[i] = self.tempered_at[i].max(self.t[i]);
            }
        }
        self.tip_worn = (self.tip_worn - dt * force * 0.45).max(0.0);
        took
    }

    /// The stone eats the edge on one side, in a bevel. Grinding too hot takes the temper out.
    pub fn grind(&mut self, s: f64, side: f64, dt: f64, force: f64) -> f64 {
        let (mut x, mut took) = (0.0, 0.0);
        for i in 0..N {
            let cx = x + self.ds[i] / 2.0;
            x += self.ds[i];
            let w = (-((cx - s) * (cx - s)) / (2.0 * 1.1 * 1.1)).exp();
            if w < 0.03 {
                continue;
            }
            let mut d = 0.0;
            let bevel = (self.width_at(i) * 0.45).min(1.1);
            for n in 0..M {
                let j = if side > 0.0 { M - 1 - n } else { n };
                let k = i * M + j;
                let c = d + self.dy[k] / 2.0;
                d += self.dy[k];
                if c > bevel {
                    break;
                }
                let g = self.h(i, j);
                let target = 0.018 + c * 0.34;
                if g > target {
                    let q = (g - target) * (1.0 - (-dt * force * w * 2.6).exp());
                    self.v[k] -= q * self.ds[i] * self.dy[k];
                    took += q;
                }
            }
            if self.t[i] < 700.0 {
                self.t[i] = (self.t[i] + dt * force * w * 34.0).min(700.0);
            }
            // the stone takes the wear off the edge where it works
            self.worn[i] = (self.worn[i] - dt * force * w * 0.5).max(0.0);
            if self.hard[i] > 0.0 {
                self.tempered_at[i] = self.tempered_at[i].max(self.t[i]);
            }
        }
        took
    }

    /// The bevel of one edge of a slice (1 the +y edge, -1 the other): how wide it is, cm, where the strips are thinner than the body of the bar, and how thick the very edge is.
    pub fn bevel(&self, i: usize, side: f64) -> (f64, f64) {
        let body = (0..M).map(|j| self.h(i, j)).fold(0.0, f64::max);
        let (mut width, mut edge) = (0.0, body);
        for n in 0..M {
            let j = if side > 0.0 { M - 1 - n } else { n };
            if self.h(i, j) < body * 0.8 {
                width += self.dy[i * M + j];
                if n == 0 {
                    edge = self.h(i, j);
                }
            } else {
                break;
            }
        }
        (width, edge)
    }

    /// How firm the slice is: hard, and not tempered too far.
    pub fn firm(&self, i: usize) -> f64 {
        self.hard[i] * (1.0 - 0.6 * lim((self.tempered_at[i] - 170.0) / 430.0, 0.0, 1.0))
    }

    /// How brittle: hard, and not tempered enough.
    pub fn brittle(&self, i: usize) -> f64 {
        self.hard[i] * (1.0 - lim((self.tempered_at[i] - 120.0) / 170.0, 0.0, 1.0))
    }

    /// How sharp the edge of slice `i` is on one side (1 or -1): a thin strip is sharp.
    pub fn edge_sharp(&self, i: usize, side: f64) -> f64 {
        (1.0 - smooth(0.03, 0.16, self.h(i, if side > 0.0 { M - 1 } else { 0 }))) * (1.0 - self.worn[i])
    }

    /// How sharp the tip is across its width.
    pub fn tip_sharp(&self) -> f64 {
        let s: f64 = (0..M).map(|j| 1.0 - smooth(0.04, 0.2, self.h(N - 1, j))).sum();
        s / M as f64 * (1.0 - self.tip_worn)
    }

    /// The hottest slice.
    pub fn hottest(&self) -> f64 {
        self.t.iter().cloned().fold(20.0, f64::max)
    }

    /// How many seconds slice `i` stays above `to` degrees in the air, cooling alone (no neighbours, no fire), up to 99. The same law as `pass`, so what the card says is what happens.
    pub fn cool_time(&self, i: usize, to: f64) -> f64 {
        let i = i.min(N - 1);
        let g = (self.thick_at(i) * self.width_at(i) / (self.thick_at(i) + self.width_at(i)).max(1e-6) * 1.6).max(COOL_FLOOR);
        let mut t = self.t[i];
        let mut secs = 0.0;
        while t > to && secs < 99.0 {
            let k = (t + 273.0) / 1000.0;
            let d = -COOLING * (7.5 * (k.powi(4) - 0.0074) + 0.012 * (t - 20.0)) / g;
            t += d * 0.25;
            secs += 0.25;
        }
        secs
    }

    pub fn coldest(&self) -> f64 {
        self.t.iter().cloned().fold(1500.0, f64::min)
    }
}
