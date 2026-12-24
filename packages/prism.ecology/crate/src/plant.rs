//! A plant's life: days of life it holds. Creatures that eat plants take it; with time it grows back; whoever tends it raises the most it can hold.
//! The same pool serves a mushroom that walks in the wilds and a crop in a garden. The player never gains life by harvesting: what a pool holds is what the harvest is worth.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Pool {
    /// Days of life it holds now.
    pub life: f32,
    /// The most it holds now: care raises it, up to `max`.
    pub cap: f32,
    /// The most it can ever hold.
    pub max: f32,
}

impl Pool {
    /// A whole plant: it holds all it can for now.
    pub fn new(cap: f32, max: f32) -> Pool {
        let cap = cap.max(0.0);
        Pool { life: cap, cap, max: max.max(cap) }
    }

    /// Has it been given its numbers (a pool read from an old save has none until the game gives them).
    pub fn is_set(&self) -> bool {
        self.cap > 0.0
    }

    /// How much of what it can hold now it holds, 0 to 1.
    pub fn share(&self) -> f32 {
        if self.cap <= 0.0 { 1.0 } else { (self.life / self.cap).clamp(0.0, 1.0) }
    }

    /// What it is worth as food or as a crop, 0 to 1: the life it holds against the most it could ever hold. A plant that was eaten, or never tended, is worth less.
    pub fn grade(&self) -> f32 {
        if self.max <= 0.0 { self.share() } else { (self.life / self.max).clamp(0.0, 1.0) }
    }

    /// Something eats `days` of it. Returns what was really eaten (never more than it holds).
    pub fn bite(&mut self, days: f32) -> f32 {
        let eaten = days.clamp(0.0, self.life.max(0.0));
        self.life -= eaten;
        eaten
    }

    /// It grows back `days` of life, up to what it can hold. Returns how much it grew.
    pub fn regrow(&mut self, days: f32) -> f32 {
        let grown = days.clamp(0.0, (self.cap - self.life).max(0.0));
        self.life += grown;
        grown
    }

    /// Someone tends it: what it can hold goes up by `days`, up to its best. Returns how much it went up.
    pub fn tend(&mut self, days: f32) -> f32 {
        let more = days.clamp(0.0, (self.max - self.cap).max(0.0));
        self.cap += more;
        more
    }

    /// Hurt by weather or neglect: it loses a share of what it can hold (and of what it holds).
    pub fn wither(&mut self, share: f32) {
        let share = share.clamp(0.0, 1.0);
        self.life -= self.life * share;
    }
}
