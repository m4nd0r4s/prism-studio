//! What the smith's level and body only help with. Nothing here blocks an action: a first-day smith can forge anything, a master just has a steadier hand.
use crate::bar::lim;

/// The most a level counts.
pub const TOP_LEVEL: f64 = 10.0;

/// The hand at the anvil: the trade level (0 to 10), Strength (1 is an ordinary body) and Dexterity (1 is an ordinary hand).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skill {
    pub level: f64,
    pub might: f64,
    pub fine: f64,
    /// The smith's ear and eye (Perception, 1 is ordinary): it makes the ring of a tapped bar clearer.
    pub sense: f64,
}

impl Default for Skill {
    fn default() -> Self {
        Skill { level: 0.0, might: 1.0, fine: 1.0, sense: 1.0 }
    }
}

impl Skill {
    pub fn new(level: f64, might: f64, fine: f64) -> Skill {
        Skill { level: lim(level, 0.0, TOP_LEVEL), might: might.max(0.2), fine: fine.max(0.2), sense: 1.0 }
    }

    pub fn with_sense(self, sense: f64) -> Skill {
        Skill { sense: lim(sense, 0.2, 3.0), ..self }
    }

    /// How far a blow wanders from the aim (in the units of the aim ring) for a blow of this strength (0 to 1): harder blows wander more; a trained hand and a fine one wander less.
    pub fn wobble(&self, charge: f64) -> f64 {
        (0.35 + 0.9 * lim(charge, 0.0, 1.0)) * (1.0 - 0.065 * self.level) / self.fine
    }

    /// How much cold iron it takes before the metal is harmed (0 to 1; the bar uses it to lower its cold line and soften the harm).
    pub fn tolerance(&self) -> f64 {
        self.level / TOP_LEVEL
    }

    /// What the judge adds to the quality of a piece (at most 0.06).
    pub fn quality_bonus(&self) -> f64 {
        0.006 * self.level
    }

    /// The hardest blow the arm can strike (1 is the ordinary maximum).
    pub fn max_blow(&self) -> f64 {
        lim(1.0 + 0.8 * (self.might - 1.0), 1.0, 1.4)
    }

    /// The strength of a blow: what the player charged, a little more with a heavier hammer, held under the arm's limit.
    pub fn blow(&self, charge: f64, hammer: f64) -> f64 {
        (charge * (1.0 + 0.04 * self.level) * hammer).min(self.max_blow())
    }

    /// How steady the hand looks on the ring, 0 (shaking) to 1 (still), at an ordinary blow.
    pub fn steadiness(&self) -> f64 {
        lim(1.0 - self.wobble(0.5) / 1.2, 0.0, 1.0)
    }
}
