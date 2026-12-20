//! The durability of a made piece: how many points of integrity it has before it breaks.
//!
//! ```text
//! integrity = base of the type x material x work x layers x fit x hand x tool
//! ```
//!
//! The work weighs most (0.5 to 1.3), then the material and the layers; the maker's hand is at most +15%, the tool 0.85 to 1.1.
//! Every factor is kept on the piece, so that its sheet can say why it came out good or bad.
use crate::model::Props;

/// The six factors that come after the base, in the order the sheet reads them.
pub const FACTORS: [&str; 6] = ["material", "work", "layers", "fit", "hand", "tool"];

/// What each factor means, for the sheet.
pub const FACTOR_HINTS: [&str; 6] = ["what it is made of (toughness of each part)", "measures, cracks, heat, quenching, finish", "folded layers, or a flaw hidden in the weld", "how the haft sits and is mounted", "the fundamentals and rank of who made it", "the hammer and anvil of who made it"];

/// The range each factor can take.
pub const RANGES: [(f32, f32); 6] = [(0.05, 2.0), (0.5, 1.3), (0.3, 1.4), (0.35, 1.1), (0.9, 1.15), (0.85, 1.1)];

/// The factors of one piece. `base` is the points of its type (a knife, a sword, a mace) for a reference piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Factors {
    pub base: f32,
    pub material: f32,
    pub work: f32,
    pub layers: f32,
    pub fit: f32,
    pub hand: f32,
    pub tool: f32,
}

impl Factors {
    pub fn new(base: f32) -> Factors {
        Factors { base, material: 1.0, work: 1.0, layers: 1.0, fit: 1.0, hand: 1.0, tool: 1.0 }
    }

    /// The points of integrity: the base times the six factors (at least one point).
    pub fn integrity(&self) -> f32 {
        (self.base * self.material * self.work * self.layers * self.fit * self.hand * self.tool).max(1.0)
    }

    /// The six factors by name, in `FACTORS` order.
    pub fn named(&self) -> [(&'static str, f32); 6] {
        [("material", self.material), ("work", self.work), ("layers", self.layers), ("fit", self.fit), ("hand", self.hand), ("tool", self.tool)]
    }

    /// One factor by name.
    pub fn get(&self, name: &str) -> Option<f32> {
        self.named().iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }

    /// Sets one factor by name, kept inside its range. False for a name that is none of the six.
    pub fn set(&mut self, name: &str, value: f32) -> bool {
        let Some(at) = FACTORS.iter().position(|f| *f == name) else { return false };
        let value = value.clamp(RANGES[at].0, RANGES[at].1);
        match at {
            0 => self.material = value,
            1 => self.work = value,
            2 => self.layers = value,
            3 => self.fit = value,
            4 => self.hand = value,
            _ => self.tool = value,
        }
        true
    }

    /// Which factor holds the piece back most (below 1), or helps most (above 1): a line for the sheet, None when all are plain.
    pub fn verdict(&self) -> Option<String> {
        let named = self.named();
        let low = named.iter().filter(|(_, v)| *v < 0.93).min_by(|a, b| a.1.total_cmp(&b.1));
        let high = named.iter().filter(|(_, v)| *v > 1.07).max_by(|a, b| a.1.total_cmp(&b.1));
        match (low, high) {
            (Some((l, _)), Some((h, _))) => Some(format!("best: {h}; weakest: {l}")),
            (Some((l, _)), None) => Some(format!("weakest: {l}")),
            (None, Some((h, _))) => Some(format!("best: {h}")),
            _ => None,
        }
    }
}

/// How tough the parts are against the reference ones: the head (the blade, the block of metal) counts for most, the haft for the rest.
/// A haft is read by toughness and elasticity (a stiff haft cracks, a springy one gives), a head by toughness. 1 is the reference piece.
pub fn material_factor(head: &Props, haft: Option<&Props>, reference_head: &Props, reference_haft: &Props) -> f32 {
    let head_ratio = head.toughness / reference_head.toughness.max(0.1);
    match haft {
        Some(h) => {
            let grip = |p: &Props| 0.6 * p.toughness + 0.4 * p.elasticity;
            let haft_ratio = grip(h) / grip(reference_haft).max(0.1);
            head_ratio * (0.85 + 0.15 * haft_ratio)
        }
        None => head_ratio,
    }
    .clamp(RANGES[0].0, RANGES[0].1)
}

/// The work of the maker from the quality the forge read (0 to 1): measures, heat, cracks, quenching, finish. 0.5 to 1.3; a plain 0.5 quality is 0.9.
pub fn work_factor(quality: f32) -> f32 {
    (0.5 + 0.8 * quality.clamp(0.0, 1.0)).clamp(RANGES[1].0, RANGES[1].1)
}

/// The maker's hand, 0.9 to 1.15: half from the fundamental of the trade (`attr`, 1 is an ordinary body; 2 or more is the most it counts), half from the rank
/// (0 curious to 4 master). A curious hand with an ordinary body is a little under 1; a master with a strong body adds the full 15%.
pub fn hand_factor(attr: f32, rank: i32) -> f32 {
    let attr = ((attr - 0.8) / 1.2).clamp(0.0, 1.0);
    let rank = (rank as f32 / 4.0).clamp(0.0, 1.0);
    0.9 + 0.25 * (0.5 * attr + 0.5 * rank)
}

/// The tool of the maker, 0.85 to 1.1, from the share of the tool's own integrity left (0 to 1) and how well it was made (0 to 1). The house tools of a smithy are plain: 1.0.
pub fn tool_factor(left: f32, made: f32) -> f32 {
    let worn = 0.85 + 0.15 * left.clamp(0.0, 1.0);
    (worn * (0.95 + 0.15 * made.clamp(0.0, 1.0))).clamp(RANGES[5].0, RANGES[5].1)
}
