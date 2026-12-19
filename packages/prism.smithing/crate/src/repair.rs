//! Mending a worn or broken blade by hand: the piece is rebuilt as a bar with the wear of the real piece (dull edge, nicks, a bent or snapped tip), the player heats it,
//! hammers the damage back and regrinds the edge, and `assess` says how much wear is left and how much of the old durability the piece can still reach.
use crate::bar::{Bar, N, lim};

fn mix(seed: u32, a: u32) -> f64 {
    let mut h = seed.wrapping_mul(2654435761) ^ a.wrapping_mul(40503).wrapping_add(0x9e3779b9);
    h ^= h >> 15;
    h = h.wrapping_mul(2246822519);
    h ^= h >> 13;
    (h & 0xffff) as f64 / 65535.0
}

/// A bar with the damage of a piece of this size and wear (0 fresh to 1 spent). A broken piece is snapped short, bent and nicked all along.
pub fn worn_bar(length: f64, width: f64, thick: f64, wear: f64, broken: bool, seed: u32) -> Bar {
    let mut bar = Bar::new(length, width.max(1.0), thick.max(0.3));
    bar.hard.fill(0.9);
    bar.tempered_at.fill(260.0);
    for _ in 0..10 {
        for side in [1.0, -1.0] {
            for k in 0..=(length.ceil() as i32) {
                bar.grind(k as f64, side, 0.06, 1.0);
            }
        }
        bar.grind_tip(0.0, 0.05, 1.0);
    }
    bar.t.fill(20.0);
    bar.strain.fill(0.0);
    let wear = lim(wear, 0.0, 1.0);
    for i in 0..N {
        bar.worn[i] = lim(wear * (0.55 + 0.9 * mix(seed, i as u32)), 0.0, 0.95);
    }
    bar.tip_worn = lim(wear, 0.0, 0.95);
    let nicks = if broken { 7 } else { (wear * 5.0).round() as u32 };
    for n in 0..nicks {
        let i = ((0.1 + 0.85 * mix(seed, 200 + n)) * N as f64) as usize;
        bar.crack[i.min(N - 1)] = 0.35 + 0.4 * mix(seed, 300 + n);
    }
    if broken {
        for i in (N - N / 7)..N {
            bar.ds[i] *= 0.5;
        }
        let lean = (0.15 + 0.2 * mix(seed, 400)) / (N / 2) as f64;
        for i in N / 2..N {
            bar.ang[i] = lean;
        }
        for w in &mut bar.worn {
            *w = w.max(0.7);
        }
        bar.tip_worn = 0.9;
    }
    bar
}

/// What a mended piece is.
#[derive(Clone, Debug, PartialEq)]
pub struct Mend {
    /// The wear left (0 to 1): what the piece gets back as its wear.
    pub wear: f64,
    /// How much of the old maximum durability it can still reach (0.55 to 1): grinding away much metal or leaving nicks and burns lowers it.
    pub cap: f64,
    /// Nicks still open.
    pub nicks: u32,
    pub text: String,
}

/// How the piece stands after the work. `volume` is the volume of the bar before the work began.
pub fn assess(bar: &Bar, volume: f64) -> Mend {
    let nicks = bar.crack.iter().filter(|c| **c > 0.05).count() as u32;
    let mean_worn = bar.worn.iter().sum::<f64>() / N as f64;
    let tip = bar.tip_worn;
    let warp = bar.axis().iter().map(|p| p.1.abs()).fold(0.0, f64::max);
    let bent = (warp - 0.4).max(0.0) * 0.25;
    let wear = lim(0.04 + 0.6 * mean_worn + 0.2 * tip + 0.1 * nicks as f64 + bent, 0.0, 1.0);
    let removed = (1.0 - bar.volume() / volume.max(1e-9)).max(0.0);
    let cap = lim(1.0 - 1.6 * removed - 0.05 * nicks as f64 - 0.4 * bar.burnt, 0.55, 1.0);
    let text = if nicks > 0 {
        "Nicks are still open: heat it and hammer them shut."
    } else if mean_worn > 0.3 || tip > 0.3 {
        "The edge is still dull: regrind it."
    } else if bent > 0.0 {
        "It is bent: straighten it on the anvil."
    } else if cap < 0.8 {
        "Mended, but you took a lot of metal off."
    } else {
        "Mended clean."
    };
    Mend { wear, cap, nicks, text: text.into() }
}
