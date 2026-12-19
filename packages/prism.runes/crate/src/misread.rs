//! When a seal fails, the world reads it wrong: one rune is taken for a likeness. The mistake has a logic, so the player learns from it:
//! Give and Take are mirrors, the Hour becomes its neighbour on the dial or its opposite (the same rune turned over), the wick burns
//! one step shorter or longer.
use crate::lang::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mistake {
    /// Give read as Take, or Take as Give.
    MirrorVerb,
    /// The Hour read as the one before it on the dial.
    HourBefore,
    /// The Hour read as the next one on the dial.
    HourAfter,
    /// The Hour read as its opposite.
    HourOpposite,
    ShorterWick,
    LongerWick,
}

impl Mistake {
    pub fn id(self) -> &'static str {
        match self {
            Mistake::MirrorVerb => "mirror verb",
            Mistake::HourBefore => "hour before",
            Mistake::HourAfter => "hour after",
            Mistake::HourOpposite => "hour opposite",
            Mistake::ShorterWick => "shorter wick",
            Mistake::LongerWick => "longer wick",
        }
    }
}

/// A seal read wrong.
#[derive(Clone, PartialEq, Debug)]
pub struct Misread {
    pub seal: Seal,
    pub mistake: Mistake,
    /// Which seal of the chain was misread (0 is the first).
    pub at: usize,
    /// "Ember read as Frost".
    pub what: String,
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn options(seal: &Seal) -> Vec<Mistake> {
    let mut o = Vec::new();
    if matches!(seal.verb, Verb::Give | Verb::Take) {
        o.push(Mistake::MirrorVerb);
    }
    o.extend([Mistake::HourBefore, Mistake::HourAfter, Mistake::HourOpposite]);
    if seal.wick.step(-1).is_some() {
        o.push(Mistake::ShorterWick);
    }
    if seal.wick.step(1).is_some() {
        o.push(Mistake::LongerWick);
    }
    o
}

/// The seal the world reads when the writing fails. The same `seed` gives the same mistake.
pub fn misread(seal: &Seal, seed: u64) -> Misread {
    let seals = seal.chain().len();
    let at = (mix(seed) % seals as u64) as usize;
    let mut out = seal.clone();
    let target = out.nth_mut(at).expect("the index is inside the chain");
    let list = options(target);
    let mistake = list[(mix(seed ^ 0xA5A5) % list.len() as u64) as usize];
    let what = match mistake {
        Mistake::MirrorVerb => {
            let to = if target.verb == Verb::Give { Verb::Take } else { Verb::Give };
            let what = format!("{} read as {}", target.verb.id(), to.id());
            target.verb = to;
            what
        }
        Mistake::HourBefore | Mistake::HourAfter | Mistake::HourOpposite => {
            let to = match mistake {
                Mistake::HourBefore => target.hour.neighbour(-1),
                Mistake::HourAfter => target.hour.neighbour(1),
                _ => target.hour.opposite(),
            };
            let what = format!("{} read as {}", target.hour.name(), to.name());
            target.hour = to;
            what
        }
        Mistake::ShorterWick | Mistake::LongerWick => {
            let to = target.wick.step(if mistake == Mistake::ShorterWick { -1 } else { 1 }).expect("checked in options");
            let what = format!("{} wick read as {}", target.wick.id(), to.id());
            target.wick = to;
            what
        }
    };
    Misread { seal: out, mistake, at, what }
}
