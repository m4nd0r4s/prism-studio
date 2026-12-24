//! The rules of who eats whom, without Bevy: beasts are numbers and points, so what the wilds do while nobody watches can be tested on its own.
//!
//! The game offers the beasts that are free now (calm, alive) with how full their stomach is and how hurt they are; `State::resolve` says what happens:
//! far from every hero it settles the meal at once (`Out::Eat`, `Graze`, `Sip`, `Patch`, `Carrion`); near a hero it only gives the order (`Hunt`, `Walk`)
//! and the two really move and bite, and the game tells when the meal is done. Nothing is settled in front of the hero.
use std::collections::{BTreeSet, HashMap};

use bevy::math::Vec2;

use crate::diet::{Diet, Plant, Species};
use crate::plant::Pool;

/// A creature the game offers this time round.
#[derive(Clone, Debug)]
pub struct Beast {
    /// Its place in the list the game offered (what `Out` answers with).
    pub idx: usize,
    /// What the ecology remembers it by (its entity).
    pub key: u64,
    pub species: String,
    pub pos: Vec2,
    /// How full its stomach is, 0 to 1.
    pub fed: f32,
    /// How much of its health it has left, 0 to 1.
    pub health: f32,
    /// Calm and its own master. A creature fighting the hero, running or hiding to digest is counted but not asked to do anything.
    pub free: bool,
}

/// Something that stands in the world and draws or keeps away (`fire`).
#[derive(Clone, Debug)]
pub struct Spot {
    pub kind: String,
    pub pos: Vec2,
}

/// A thing of the game that creatures eat (a garden bed): the game owns its life and applies what was taken.
#[derive(Clone, Debug)]
pub struct Patch {
    pub id: String,
    pub kind: String,
    pub pos: Vec2,
    /// Days of life it holds now.
    pub life: f32,
}

/// What a kill leaves that the killer could not take.
#[derive(Clone, Debug)]
pub struct Remains {
    pub pos: Vec2,
    pub days: f32,
    pub at: f64,
}

/// What it asks of a creature that walks to something near the hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    Graze,
    Sip,
    Carrion,
}

impl Walk {
    pub fn word(self) -> &'static str {
        match self {
            Walk::Graze => "graze",
            Walk::Sip => "sip",
            Walk::Carrion => "carrion",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Far away: `who` caught `prey` and takes `meal` of its life. The prey is gone.
    Eat { who: usize, prey: usize, meal: f32 },
    /// Near the hero: `who` goes after `prey` and bites for real; the game says when it is eaten.
    Hunt { who: usize, prey: usize },
    /// Far away: `who` grazed `days` off a plant creature.
    Graze { who: usize, plant: usize, days: f32 },
    /// Far away: `who` drank `days` from `prey`, who is hurt.
    Sip { who: usize, prey: usize, days: f32 },
    /// Far away: `who` ate `days` of the patch of the game.
    Patch { who: usize, patch: String, days: f32 },
    /// Far away: `who` ate `days` of what a kill left.
    Carrion { who: usize, days: f32 },
    /// Near the hero: `who` walks to `target` (a beast; or the point for carrion), then the game calls `arrive`.
    Go { who: usize, what: Walk, target: Option<usize>, at: Vec2 },
    /// Near the hero: `who` runs from this point for a few seconds.
    Bolt { who: usize, from: Vec2 },
    /// The species is below its floor: one must be born (the game picks the place).
    Born { species: String },
}

#[derive(Clone, Debug)]
pub struct Ledger {
    pub seen: f64,
    pub last_kill: f64,
    pub last_order: f64,
    pub last_graze: f64,
    pub last_sip: f64,
    pub last_patch: f64,
    pub last_bolt: f64,
    pub last_carrion: f64,
}

impl Ledger {
    /// A creature seen for the first time: everything it does is ready as soon as it has settled.
    pub fn first_seen(now: f64) -> Ledger {
        let ready = now - 1.0e9;
        Ledger { seen: now, last_kill: ready, last_order: ready, last_graze: ready, last_sip: ready, last_patch: ready, last_bolt: ready, last_carrion: ready }
    }
}

/// What happened since the last `reset_stats`, for a test and for the log.
#[derive(Default, Clone, Debug)]
pub struct Stats {
    pub eats: u32,
    pub hunts: u32,
    pub grazes: u32,
    pub sips: u32,
    pub patches: u32,
    pub carrion: u32,
    pub bolts: u32,
    pub births: u32,
    /// The fewest alive of each species with a floor, as the rules saw them.
    pub least: HashMap<String, usize>,
}

#[derive(Default)]
pub struct State {
    pub diets: HashMap<String, Diet>,
    pub plants_of: HashMap<String, Plant>,
    /// The life of each plant creature, by what the ecology remembers it by.
    pub plants: HashMap<u64, Pool>,
    pub ledger: HashMap<u64, Ledger>,
    pub remains: Vec<Remains>,
    pub conditions: BTreeSet<String>,
    pub stats: Stats,
    born_at: HashMap<String, f64>,
    /// Seconds a remains lasts before it rots.
    pub rot: f64,
}

const GRAZE_EVERY: f64 = 20.0;
const ORDER_EVERY: f64 = 25.0;
const BOLT_EVERY: f64 = 6.0;
const BIRTH_EVERY: f64 = 10.0;

impl State {
    pub fn new() -> State {
        State { rot: 300.0, ..Default::default() }
    }

    pub fn add(&mut self, id: &str, species: Species) {
        match species.diet {
            Some(d) => {
                self.diets.insert(id.to_string(), d);
            }
            None => {
                self.diets.remove(id);
            }
        }
        match species.plant {
            Some(p) => {
                self.plants_of.insert(id.to_string(), p);
            }
            None => {
                self.plants_of.remove(id);
            }
        }
    }

    /// The plants grow back: `dt` seconds of the ecology's own time.
    pub fn grow(&mut self, dt: f32, raining: bool, species_of: &dyn Fn(u64) -> Option<String>) {
        for (key, pool) in self.plants.iter_mut() {
            let Some(plant) = species_of(*key).and_then(|s| self.plants_of.get(&s)) else { continue };
            pool.regrow(plant.regrow * dt * if raining { plant.rain } else { 1.0 });
        }
    }

    /// The pool of a plant creature, made when it is first seen.
    pub fn pool(&mut self, key: u64, species: &str) -> Option<&mut Pool> {
        let plant = self.plants_of.get(species)?;
        let (life, max) = (plant.life, if plant.max > plant.life { plant.max } else { plant.life });
        Some(self.plants.entry(key).or_insert_with(|| Pool::new(life, max)))
    }

    pub fn remains_add(&mut self, pos: Vec2, days: f32, now: f64) {
        if days >= 0.02 {
            self.remains.push(Remains { pos, days, at: now });
        }
    }

    /// Eats from what a kill left: the nearest remains within `range`, `days` at most. Returns what was eaten.
    pub fn eat_remains(&mut self, pos: Vec2, range: f32, want: f32) -> f32 {
        let best = self.remains.iter().enumerate().filter(|(_, r)| r.pos.distance(pos) <= range).min_by(|a, b| a.1.pos.distance(pos).total_cmp(&b.1.pos.distance(pos))).map(|(i, _)| i);
        let Some(i) = best else { return 0.0 };
        let eaten = want.min(self.remains[i].days);
        self.remains[i].days -= eaten;
        if self.remains[i].days < 0.02 {
            self.remains.remove(i);
        }
        eaten
    }

    fn far(heroes: &[Vec2], p: Vec2, near: f32) -> bool {
        heroes.iter().all(|h| h.distance(p) >= near)
    }

    /// One pass of the rules. `near` is how close to a hero something must be to happen for real.
    pub fn resolve(&mut self, now: f64, beasts: &[Beast], heroes: &[Vec2], spots: &[Spot], patches: &[Patch], near: f32) -> Vec<Out> {
        let mut out = vec![];
        self.remains.retain(|r| now - r.at < self.rot);
        for b in beasts {
            self.ledger.entry(b.key).or_insert_with(|| Ledger::first_seen(now));
            // a plant creature has its pool from the first time it is seen
            if self.plants_of.contains_key(&b.species) {
                self.pool(b.key, &b.species);
            }
        }
        let alive: BTreeSet<u64> = beasts.iter().map(|b| b.key).collect();
        self.ledger.retain(|k, _| alive.contains(k));
        self.plants.retain(|k, _| alive.contains(k));

        let mut taken: BTreeSet<usize> = BTreeSet::new();
        let mut gone: HashMap<String, usize> = HashMap::new();
        let mut caused_by_kill: BTreeSet<String> = BTreeSet::new();

        // fear: a beast that fears something near it runs, when somebody can see it
        for b in beasts.iter().filter(|b| b.free) {
            let Some(diet) = self.diets.get(&b.species) else { continue };
            if diet.fears.is_empty() || Self::far(heroes, b.pos, near * 1.5) {
                continue;
            }
            if now - self.ledger[&b.key].last_bolt < BOLT_EVERY {
                continue;
            }
            let from = diet.fears.iter().find_map(|f| {
                beasts
                    .iter()
                    .filter(|o| o.idx != b.idx && o.species == *f && o.pos.distance(b.pos) <= diet.scare)
                    .map(|o| o.pos)
                    .chain(spots.iter().filter(|s| s.kind == *f && s.pos.distance(b.pos) <= diet.scare).map(|s| s.pos))
                    .min_by(|a, c| a.distance(b.pos).total_cmp(&c.distance(b.pos)))
            });
            if let Some(from) = from {
                self.ledger.get_mut(&b.key).unwrap().last_bolt = now;
                self.stats.bolts += 1;
                out.push(Out::Bolt { who: b.idx, from });
            }
        }

        // every free beast looks for something to eat
        for p in beasts.iter().filter(|b| b.free) {
            let Some(diet) = self.diets.get(&p.species).cloned() else { continue };
            if diet.steals || taken.contains(&p.idx) {
                continue;
            }
            let led = self.ledger[&p.key].clone();
            if now - led.seen < diet.settle as f64 || p.fed >= diet.hunts_below {
                continue;
            }
            // it does not go hunting with what it fears at its side
            let scared = diet.fears.iter().any(|f| beasts.iter().any(|o| o.idx != p.idx && o.species == *f && o.pos.distance(p.pos) <= diet.scare) || spots.iter().any(|s| s.kind == *f && s.pos.distance(p.pos) <= diet.scare));
            if scared {
                continue;
            }
            let seen_by_hero = |a: Vec2| !Self::far(heroes, a, near);

            // 1. a hunt: the preferred prey that is nearest in range, one kill at most each `kill_every`
            if now - led.last_kill >= diet.kill_every as f64 && now - led.last_order >= ORDER_EVERY {
                let mut prey: Option<&Beast> = None;
                for sp in &diet.prey {
                    prey = beasts.iter().filter(|o| o.idx != p.idx && o.free && o.species == *sp && !taken.contains(&o.idx) && o.pos.distance(p.pos) <= diet.range).min_by(|a, c| a.pos.distance(p.pos).total_cmp(&c.pos.distance(p.pos)));
                    if prey.is_some() {
                        break;
                    }
                }
                if let Some(q) = prey {
                    taken.insert(q.idx);
                    if seen_by_hero(p.pos) || seen_by_hero(q.pos) {
                        // in front of somebody: it only happens for real, and only for a species that knows how to bite
                        if diet.chase > 0.0 {
                            self.ledger.get_mut(&p.key).unwrap().last_order = now;
                            self.stats.hunts += 1;
                            out.push(Out::Hunt { who: p.idx, prey: q.idx });
                            taken.insert(p.idx);
                        } else {
                            taken.remove(&q.idx);
                        }
                    } else {
                        let l = self.ledger.get_mut(&p.key).unwrap();
                        l.last_kill = now;
                        l.last_order = now;
                        *gone.entry(q.species.clone()).or_default() += 1;
                        caused_by_kill.insert(q.species.clone());
                        out.push(Out::Eat { who: p.idx, prey: q.idx, meal: diet.meal });
                        taken.insert(p.idx);
                    }
                    continue;
                }
            }
            // 2. a sip from whoever is hurt
            if let Some(d) = &diet.drinks
                && now - led.last_sip >= d.every as f64
            {
                let victim = beasts.iter().filter(|o| o.idx != p.idx && o.free && o.health < d.below && !taken.contains(&o.idx) && o.pos.distance(p.pos) <= diet.range).min_by(|a, c| a.health.total_cmp(&c.health));
                if let Some(q) = victim {
                    self.ledger.get_mut(&p.key).unwrap().last_sip = now;
                    taken.insert(q.idx);
                    taken.insert(p.idx);
                    if seen_by_hero(p.pos) || seen_by_hero(q.pos) {
                        out.push(Out::Go { who: p.idx, what: Walk::Sip, target: Some(q.idx), at: q.pos });
                    } else {
                        self.stats.sips += 1;
                        out.push(Out::Sip { who: p.idx, prey: q.idx, days: d.sip });
                    }
                    continue;
                }
            }
            // 3. a plant creature to graze
            if now - led.last_graze >= GRAZE_EVERY {
                let mut found: Option<&Beast> = None;
                for sp in &diet.grazes {
                    let bite = self.plants_of.get(sp).map_or(0.0, |pl| pl.bite);
                    found = beasts
                        .iter()
                        .filter(|o| o.idx != p.idx && o.species == *sp && o.pos.distance(p.pos) <= diet.range && self.plants.get(&o.key).is_some_and(|pool| pool.life >= bite * 0.5))
                        .min_by(|a, c| a.pos.distance(p.pos).total_cmp(&c.pos.distance(p.pos)));
                    if found.is_some() {
                        break;
                    }
                }
                if let Some(q) = found {
                    self.ledger.get_mut(&p.key).unwrap().last_graze = now;
                    taken.insert(p.idx);
                    if seen_by_hero(p.pos) || seen_by_hero(q.pos) {
                        out.push(Out::Go { who: p.idx, what: Walk::Graze, target: Some(q.idx), at: q.pos });
                    } else {
                        let bite = self.plants_of.get(&q.species).map_or(0.0, |pl| pl.bite);
                        let days = self.plants.get_mut(&q.key).map_or(0.0, |pool| pool.bite(bite));
                        self.stats.grazes += 1;
                        out.push(Out::Graze { who: p.idx, plant: q.idx, days });
                    }
                    continue;
                }
            }
            // 4. a patch of the game (a garden at night), only while nobody is by it
            let mut done = false;
            for e in &diet.patches {
                if (!e.when.is_empty() && !self.conditions.contains(&e.when)) || now - led.last_patch < e.every as f64 {
                    continue;
                }
                let patch = patches.iter().filter(|q| q.kind == e.kind && q.life >= e.bite * 0.25 && q.pos.distance(p.pos) <= e.reach && Self::far(heroes, q.pos, near)).min_by(|a, c| a.pos.distance(p.pos).total_cmp(&c.pos.distance(p.pos)));
                if let Some(q) = patch {
                    self.ledger.get_mut(&p.key).unwrap().last_patch = now;
                    taken.insert(p.idx);
                    self.stats.patches += 1;
                    out.push(Out::Patch { who: p.idx, patch: q.id.clone(), days: e.bite.min(q.life) });
                    done = true;
                    break;
                }
            }
            if done {
                continue;
            }
            // 5. what the others left
            if diet.carrion && now - led.last_carrion >= GRAZE_EVERY {
                let rem = self.remains.iter().filter(|r| r.pos.distance(p.pos) <= diet.range).min_by(|a, c| a.pos.distance(p.pos).total_cmp(&c.pos.distance(p.pos))).cloned();
                if let Some(r) = rem {
                    self.ledger.get_mut(&p.key).unwrap().last_carrion = now;
                    taken.insert(p.idx);
                    if seen_by_hero(p.pos) || seen_by_hero(r.pos) {
                        out.push(Out::Go { who: p.idx, what: Walk::Carrion, target: None, at: r.pos });
                    } else {
                        let days = self.eat_remains(p.pos, diet.range, 1.0e9);
                        self.stats.carrion += 1;
                        out.push(Out::Carrion { who: p.idx, days });
                    }
                }
            }
        }

        // the floor: nothing is left empty
        let species: Vec<(String, u32)> = self.diets.iter().filter(|(_, d)| d.floor > 0).map(|(s, d)| (s.clone(), d.floor)).collect();
        for (sp, floor) in species {
            let have = beasts.iter().filter(|b| b.species == sp).count();
            let least = self.stats.least.entry(sp.clone()).or_insert(have);
            *least = (*least).min(have);
            let after = have.saturating_sub(gone.get(&sp).copied().unwrap_or(0));
            let mut missing = (floor as usize).saturating_sub(after);
            // a loss that came from a kill is made good at once; any other lack waits its turn
            if missing > 0 && !caused_by_kill.contains(&sp) {
                let last = self.born_at.get(&sp).copied().unwrap_or(f64::MIN);
                if now - last < BIRTH_EVERY {
                    missing = 0;
                }
            }
            for _ in 0..missing.min(3) {
                self.born_at.insert(sp.clone(), now);
                self.stats.births += 1;
                out.push(Out::Born { species: sp.clone() });
            }
        }
        out
    }

    /// A real hunt ended with a kill: the hunter's clock for the next one starts now.
    pub fn killed(&mut self, key: u64, now: f64) {
        if let Some(l) = self.ledger.get_mut(&key) {
            l.last_kill = now;
            l.last_order = now;
        }
        self.stats.eats += 1;
    }

    /// A walk to a plant, a victim or remains ended: the meal is taken now. Returns the days it gave (0 when there was nothing left).
    pub fn arrived(&mut self, what: Walk, who_key: u64, who_species: &str, target_key: Option<u64>, target_species: &str, pos: Vec2, now: f64) -> f32 {
        let diet = self.diets.get(who_species).cloned().unwrap_or_default();
        match what {
            Walk::Graze => {
                let bite = self.plants_of.get(target_species).map_or(0.0, |pl| pl.bite);
                let days = target_key.and_then(|k| self.plants.get_mut(&k)).map_or(0.0, |pool| pool.bite(bite));
                if days > 0.0 {
                    self.stats.grazes += 1;
                }
                days
            }
            Walk::Sip => {
                if let Some(l) = self.ledger.get_mut(&who_key) {
                    l.last_sip = now;
                }
                self.stats.sips += 1;
                diet.drinks.map_or(0.0, |d| d.sip)
            }
            Walk::Carrion => {
                let days = self.eat_remains(pos, diet.range.min(6.0).max(3.0), 1.0e9);
                if days > 0.0 {
                    self.stats.carrion += 1;
                }
                days
            }
        }
    }

    /// What the wilds did since the stats were cleared, as one line.
    pub fn report(&self) -> String {
        let s = &self.stats;
        let mut least: Vec<String> = s.least.iter().map(|(k, v)| format!("{k}>={v}")).collect();
        least.sort();
        format!("eats={} hunts={} grazes={} sips={} patches={} carrion={} bolts={} births={} least:[{}]", s.eats, s.hunts, s.grazes, s.sips, s.patches, s.carrion, s.bolts, s.births, least.join(" "))
    }
}
