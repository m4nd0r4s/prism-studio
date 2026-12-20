//! Where the iron meets the wood: how a haft fits an eye (it goes down as far as the wood allows) or a tang (it burns into the end), what a wedge does, how the whole piece takes a
//! blow on the dummy, and what the finished piece is. A port of `encaixe`, `avalia` and `prova` of `juiz.js` of the vault (Oficina do ferreiro). Nothing is drawn by chance.
use std::f64::consts::PI;

use crate::bar::{Bar, EyeSize, N, lim};
use crate::judge::{Reading, Shape};
use crate::wood::{K, N as WN, Wood};

/// How a head sits on its haft.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    /// Hung through an eye (else burnt onto a tang).
    pub eyed: bool,
    /// The wood goes in as far as it has to.
    pub entered: bool,
    /// How far down the head goes (cm).
    pub depth: f64,
    /// How deep the seat is: the width of the bar at the eye, or the length of the tang.
    pub seat: f64,
    /// How loose it is, 0 snug to 1 loose. A wedge takes some of it away.
    pub slack: f64,
    /// Where the head's near face stands, measured from the hand end of the haft (cm).
    pub shoulder: f64,
    /// How much haft sticks out beyond the head (cm).
    pub proud: f64,
    /// The words for the player: what is wrong and where to cut.
    pub text: String,
}

impl Fit {
    /// Can it be mounted at all, and is it not hopelessly loose.
    pub fn ok(&self) -> bool {
        self.entered && self.slack < 0.5
    }

    /// How well it sits, 0 to 1.
    pub fn note(&self) -> f64 {
        if self.ok() { lim(1.0 - self.slack * 1.6, 0.0, 1.0) } else { 0.0 }
    }
}

fn broken_fit(eyed: bool, seat: f64, length: f64) -> Fit {
    Fit { eyed, entered: false, depth: 0.0, seat, slack: 1.0, shoulder: length, proud: 0.0, text: "The haft is broken.".into() }
}

/// The haft meeting an open eye. The eye is an oval `length` long and `opening` across; the head comes down the stick from its end until the wood is too big for the eye.
pub fn fit_eye(eye: &EyeSize, wood: &Wood) -> Fit {
    if wood.broken {
        return broken_fit(true, eye.depth, wood.length);
    }
    let (a, b) = ((eye.length / 2.0).max(0.05), (eye.opening / 2.0).max(0.05));
    let dx = wood.length / (WN as f64 - 1.0);
    // how many times the eye a slice is, the most in any direction (1 is just the eye)
    let tight = |i: usize| -> f64 {
        (0..K)
            .map(|j| {
                let t = j as f64 / K as f64 * 2.0 * PI;
                let r = wood.r[i * K + j];
                (r * t.cos() / a).hypot(r * t.sin() / b)
            })
            .fold(0.0, f64::max)
    };
    let mut i = WN as isize - 1;
    while i >= 0 && tight(i as usize) <= 1.04 {
        i -= 1;
    }
    let down = (WN as isize - 1 - i) as f64 * dx;
    let seat = eye.depth;
    let n = ((seat / dx).round() as usize).max(1);
    let mut full = 0.0;
    for q in 1..=n {
        full += wood.area((i + q as isize).clamp(0, WN as isize - 1) as usize) / (PI * a * b) / n as f64;
    }
    let slack = lim((1.0 - full - 0.15) / 0.85, 0.0, 1.0);
    let entered = down >= seat * 0.95;
    let shoulder = ((i + 1) as f64 * dx).clamp(0.0, wood.length);
    let text = if down < 0.3 {
        "The end of the haft does not go into the eye: thin it down."
    } else if !entered {
        "It goes in part of the way and stops: thin the haft just below the end."
    } else if slack >= 0.5 {
        "The haft dances in the eye: saw the end off and make it again."
    } else if slack > 0.3 {
        "It goes in loose: the wedge will hold it badly."
    } else {
        "It goes in snug."
    };
    Fit { eyed: true, entered, depth: down.min(seat), seat, slack, shoulder, proud: (down - seat).max(0.0), text: text.into() }
}

/// The tang of a head: half its width, half its thickness and how long it is, from the base end of the bar (cm).
pub fn tang_of(bar: &Bar) -> (f64, f64, f64) {
    let length = (bar.length() * 0.3).clamp(1.0, 6.0);
    let (mut w, mut t, mut d) = (0.0, 0.0, 0.0);
    for i in 0..N {
        if d >= length {
            break;
        }
        w += bar.width_at(i) * bar.ds[i];
        t += bar.thick_at(i) * bar.ds[i];
        d += bar.ds[i];
    }
    (w / d.max(1e-9) / 2.0, t / d.max(1e-9) / 2.0, length)
}

/// The haft meeting a tang: the tang is pushed, red hot, into the end of the stick, so the wood round the hole has to be thick enough not to split.
pub fn fit_tang(tang: (f64, f64, f64), wood: &Wood) -> Fit {
    if wood.broken {
        return broken_fit(false, tang.2, wood.length);
    }
    let (half_w, half_t, length) = tang;
    let n = ((length / wood.length).min(0.75) * WN as f64).round() as usize;
    let mut wall = 9.0f64;
    for i in (WN - 1 - n.min(WN - 2))..WN - 1 {
        for k in 0..K {
            let t = k as f64 / K as f64 * 2.0 * PI;
            let (c, s) = (t.cos().abs().max(1e-6), t.sin().abs().max(1e-6));
            wall = wall.min(wood.r[i * K + k] - (half_w / c).min(half_t / s));
        }
    }
    let entered = wall > 0.12;
    let slack = if wall < 0.3 { 0.35 } else { 0.05 };
    let text = if !entered {
        "The tang would split the haft: it is too thin at the end. Leave more wood."
    } else if wall < 0.3 {
        "It fits, but the wall of the wood is thin."
    } else {
        "The tang goes in firm."
    };
    Fit { eyed: false, entered, depth: length, seat: length, slack, shoulder: wood.length, proud: 0.0, text: text.into() }
}

/// The fit of this head on this haft, from the head's own measures.
pub fn fit_of(bar: &Bar, reading: &Reading, wood: &Wood) -> Fit {
    match (reading.shape.eyed(), reading.eye) {
        (true, Some(eye)) => fit_eye(&eye, wood),
        _ => fit_tang(tang_of(bar), wood),
    }
}

/// What one blow on the dummy said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It held.
    Held,
    /// The head came off the haft.
    FlewOff,
    /// The haft broke at its thinnest.
    HaftBroke,
}

/// The tests of the piece so far.
#[derive(Clone, Debug, Default)]
pub struct Test {
    pub blows: u32,
    /// How deep the blows went (cm, all together).
    pub depth: f64,
    /// How much the head has worked loose (it flies off at 1).
    pub loose: f64,
    /// How tightly the wedge was driven, 0 to 1.
    pub wedge: f64,
    /// How hard the guard and the pommel hold the grip against the shoulder of the blade, 0 to 1 (the pommel is peened over the tang).
    pub clamp: f64,
}

/// What a blow did.
#[derive(Clone, Debug)]
pub struct Blow {
    pub outcome: Outcome,
    pub depth: f64,
    pub note: &'static str,
}

/// The energy of a blow with this piece (joules, near enough): the weight of the head and how fast it comes round at the end of this haft.
pub fn energy(head_g: f64, haft_g: f64, haft_cm: f64, fit: &Fit) -> f64 {
    let reach = if fit.eyed { (fit.shoulder - 6.0).max(5.0) } else { haft_cm + 3.0 };
    let inertia = (haft_g * ((haft_cm / 2.0 - 6.0).powi(2) + haft_cm * haft_cm / 12.0) + head_g * reach * reach) / 1.0e7;
    let speed = 4.0 + reach / 100.0 * 14.0 / (1.0 + 1.2 * inertia.sqrt());
    0.5 * head_g / 1000.0 * if fit.eyed { 1.0 } else { 0.33 } * speed * speed
}

/// One blow of the piece against the dummy: the head works loose a little when it sits loose, the haft may break, a brittle edge chips and a soft one dulls. The head's edge wears in the bar.
pub fn blow(bar: &mut Bar, wood: &mut Wood, fit: &Fit, reading: &Reading, test: &mut Test) -> Blow {
    test.blows += 1;
    let e = energy(reading.weight, wood.weight(), wood.length, fit);
    let slack = (fit.slack - 0.25 * test.wedge - 0.3 * test.clamp).max(0.0);
    if fit.eyed {
        test.loose += (slack - 0.2).max(0.0) * e / 16.0;
        if test.loose > 1.0 {
            return Blow { outcome: Outcome::FlewOff, depth: 0.0, note: "The head flew off the haft." };
        }
    }
    if e * if fit.eyed { 1.0 } else { 0.5 } > 10.0 + 90.0 * wood.strength() {
        wood.broken = true;
        return Blow { outcome: Outcome::HaftBroke, depth: 0.0, note: "The haft broke at its thinnest place." };
    }
    let cutting = reading.notes.cutting / 100.0;
    let blunt = matches!(reading.shape, Shape::Hammer);
    let depth = if blunt {
        (e * 0.05 * (0.5 + 0.5 * reading.firm)).min(1.4)
    } else if fit.eyed {
        e * 0.085 * (0.15 + 0.85 * cutting)
    } else {
        cutting
    };
    let mut note = "";
    if !blunt {
        let rough = if fit.eyed { 1.0 } else { 0.35 };
        let by = if reading.brittle > 0.5 {
            note = "The edge chipped: hard and never tempered.";
            0.16 * reading.brittle * rough
        } else {
            let soft = 1.0 - reading.firm;
            if soft > 0.6 {
                note = "The edge rolled: soft iron.";
            }
            (0.004 + 0.06 * soft * soft) * rough
        };
        for w in &mut bar.worn {
            *w = (*w + by).min(0.95);
        }
        bar.tip_worn = (bar.tip_worn + by).min(0.95);
    }
    test.depth += depth;
    Blow { outcome: Outcome::Held, depth, note }
}

/// The finished piece: what the fight reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    /// The quality of the whole, 0 to 1: the head most, the grip and the fit as well.
    pub quality: f64,
    /// Times the durability the piece has: a thin or loose haft breaks sooner.
    pub durability: f64,
    /// The length of the haft (cm) and its mean radius (cm).
    pub haft_length: f64,
    pub haft_radius: f64,
    pub grip: f64,
    pub fit: f64,
}

/// What the head, the haft and the fit come to. `head_quality` is the head's own (the judge's, with the smith's hand), 0 to 1.
pub fn finish(head_quality: f64, wood: &Wood, fit: &Fit, test: &Test) -> Finished {
    let grip = wood.grip().grade / 100.0;
    let fit_note = fit.note();
    let quality = lim(head_quality * 0.64 + grip * 0.16 + fit_note * 0.2, 0.0, 1.0);
    let loose = (fit.slack - 0.25 * test.wedge - 0.3 * test.clamp).max(0.0);
    let durability = lim((0.55 + 0.45 * wood.strength()) * (1.0 - 0.6 * loose), 0.35, 1.0);
    Finished { quality, durability, haft_length: wood.length, haft_radius: wood.mean_radius(), grip, fit: fit_note }
}
