//! The director: from the rules, the map and where the players are, it decides what appears and what goes away.
//! It knows nothing of Bevy: entities are numbers, so the rules of the game of spawning can be tested on their own.
use std::collections::{BTreeSet, HashMap};

use bevy::math::Vec2;

use crate::regions::RegionMap;
use crate::rules::Rule;

#[derive(Clone, Debug)]
pub struct Settings {
    /// Creatures are kept up around every anchor, this far.
    pub window: f32,
    /// A creature further than this from every anchor is taken away (unless it was summoned).
    pub keep: f32,
    /// Tries to find a good place, for each pack.
    pub tries: u32,
    /// A body stays while someone is this near.
    pub body_watch: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { window: 160.0, keep: 230.0, tries: 16, body_watch: 25.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Tracked {
    /// 0 until the game has made the creature and told the director (`bind`).
    pub entity: u64,
    pub ticket: u64,
    pub rule: usize,
    pub home: usize,
    pub pos: Vec2,
    pub dead_at: Option<f64>,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Make a creature of this rule here.
    Spawn { ticket: u64, rule: usize, at: Vec2, pinned: bool },
    /// Take this creature away.
    Remove(u64),
}

#[derive(Default)]
struct RuleState {
    /// When the places left by the dead are filled again.
    refill_at: Vec<f64>,
}

pub struct Director {
    pub settings: Settings,
    pub ids: Vec<String>,
    pub rules: Vec<Rule>,
    state: Vec<RuleState>,
    pub conditions: BTreeSet<String>,
    pub zone_factors: HashMap<String, f32>,
    pub tracked: Vec<Tracked>,
    next_ticket: u64,
    rng: u64,
}

impl Default for Director {
    fn default() -> Self {
        Director::new(0x9e37_79b9_7f4a_7c15)
    }
}

impl Director {
    pub fn new(seed: u64) -> Director {
        Director { settings: Settings::default(), ids: vec![], rules: vec![], state: vec![], conditions: BTreeSet::new(), zone_factors: HashMap::new(), tracked: vec![], next_ticket: 1, rng: seed | 1 }
    }

    pub fn add_rule(&mut self, id: &str, rule: Rule) -> usize {
        if let Some(i) = self.ids.iter().position(|o| o == id) {
            self.rules[i] = rule;
            return i;
        }
        self.ids.push(id.to_string());
        self.rules.push(rule);
        self.state.push(RuleState::default());
        self.rules.len() - 1
    }

    pub fn rule_index(&self, id: &str) -> Option<usize> {
        self.ids.iter().position(|o| o == id)
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        ((self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32) / (1u64 << 24) as f32
    }

    pub fn alive(&self, rule: usize) -> usize {
        self.tracked.iter().filter(|t| t.rule == rule && t.dead_at.is_none()).count()
    }

    /// The game made the creature the director asked for.
    pub fn bind(&mut self, ticket: u64, entity: u64) {
        if let Some(t) = self.tracked.iter_mut().find(|t| t.ticket == ticket) {
            t.entity = entity;
        }
    }

    /// A creature fell: its place is filled again after the rule's `respawn_delay`.
    pub fn died(&mut self, entity: u64, now: f64) {
        let Some(t) = self.tracked.iter_mut().find(|t| t.entity == entity && t.dead_at.is_none()) else { return };
        t.dead_at = Some(now);
        let delay = self.rules[t.rule].respawn_delay as f64;
        self.state[t.rule].refill_at.push(now + delay);
    }

    /// A creature the game made by hand (the debug panel, a test zoo) joins the director: it counts as alive for its rule, stays while the player is away
    /// (it is pinned) and, when it falls, its place is filled again after the rule's delay like the others'.
    pub fn adopt(&mut self, rule: usize, home: usize, at: Vec2, entity: u64) {
        let ticket = self.take_ticket();
        self.tracked.push(Tracked { entity, ticket, rule, home, pos: at, dead_at: None, pinned: true });
    }

    /// The creature is gone from the world without the director: forget it (its place is free at once).
    pub fn forget(&mut self, entity: u64) {
        self.tracked.retain(|t| t.entity != entity);
    }

    /// Asks for a creature of the rule here, whatever the density says. It stays until it is taken away by hand or it dies and lies its time.
    pub fn summon(&mut self, rule: usize, at: Vec2) -> Action {
        let ticket = self.take_ticket();
        self.tracked.push(Tracked { entity: 0, ticket, rule, home: 0, pos: at, dead_at: None, pinned: true });
        Action::Spawn { ticket, rule, at, pinned: true }
    }

    fn take_ticket(&mut self) -> u64 {
        self.next_ticket += 1;
        self.next_ticket - 1
    }

    /// How much the conditions and the game's zone factors multiply a rule's density by, in a zone.
    pub fn factor(&self, rule: usize, zone: &str) -> f32 {
        let r = &self.rules[rule];
        if !r.needs.iter().all(|n| self.conditions.contains(n)) {
            return 0.0;
        }
        let mut k = self.zone_factors.get(zone).copied().unwrap_or(1.0);
        for f in &r.factors {
            if self.conditions.contains(&f.when) {
                k *= f.factor;
            }
        }
        k
    }

    /// One look at the world. `presences` are things that stand in the world (`fire`, `carcass`): the anchors count as `people` besides.
    pub fn step(&mut self, now: f64, map: &RegionMap, anchors: &[Vec2], presences: &[(String, Vec2)]) -> Vec<Action> {
        let mut actions = vec![];
        if anchors.is_empty() {
            return actions;
        }
        let near_anchor = |p: Vec2, range: f32| anchors.iter().any(|a| a.distance(p) <= range);
        let keep = self.settings.keep;
        let watch = self.settings.body_watch;
        // what goes away: bodies nobody watches after their time, and creatures far from everyone
        let rules = &self.rules;
        self.tracked.retain(|t| {
            let gone = match t.dead_at {
                Some(at) => now - at >= rules[t.rule].body_seconds as f64 && !near_anchor(t.pos, watch),
                None => !t.pinned && t.entity != 0 && !near_anchor(t.pos, keep),
            };
            if gone {
                actions.push(Action::Remove(t.entity));
            }
            !gone
        });
        for i in 0..self.rules.len() {
            self.state[i].refill_at.retain(|&at| at > now);
            if let Some(a) = self.fill(i, map, anchors, presences) {
                actions.extend(a);
            }
        }
        actions
    }

    fn fill(&mut self, i: usize, map: &RegionMap, anchors: &[Vec2], presences: &[(String, Vec2)]) -> Option<Vec<Action>> {
        let window = self.settings.window;
        let rule = self.rules[i].clone();
        // how many there should be, home by home
        let mut wanted = vec![0.0f32; rule.homes.len()];
        for (j, home) in rule.homes.iter().enumerate() {
            let Some(zone) = map.zone_index(&home.zone) else { continue };
            let area = map.area_in_weighted(zone, anchors, window, 4, |p| map.weight_at(p, &rule.tier));
            wanted[j] = area / 10_000.0 * home.density * self.factor(i, &home.zone);
        }
        let target = (wanted.iter().sum::<f32>().round() as usize).min(rule.max_alive as usize);
        let taken = self.alive(i) + self.state[i].refill_at.len();
        if taken >= target {
            return None;
        }
        // the home that has the least of what it wants
        let home = (0..rule.homes.len()).filter(|&j| wanted[j] > 0.0).max_by(|&a, &b| {
            let lack = |j: usize| wanted[j] - self.tracked.iter().filter(|t| t.rule == i && t.home == j && t.dead_at.is_none()).count() as f32;
            lack(a).total_cmp(&lack(b))
        })?;
        let zone = map.zone_index(&rule.homes[home].zone)?;
        let first = (0..self.settings.tries).find_map(|_| {
            let c = anchors[(self.random() * anchors.len() as f32) as usize % anchors.len()];
            let angle = self.random() * std::f32::consts::TAU;
            let (lo, hi) = (rule.no_pop_within.min(window * 0.9), window);
            let r = (lo * lo + self.random() * (hi * hi - lo * lo)).sqrt();
            let p = c + Vec2::new(angle.cos(), angle.sin()) * r;
            // the ring says how thick this tier stands here: a point is kept with that chance
            (self.fits(&rule, home, zone, map, p, anchors, presences) && self.random() < map.weight_at(p, &rule.tier)).then_some(p)
        })?;
        let room = (rule.max_alive as usize - self.alive(i)).max(1) as u32;
        let size = (rule.pack.min + (self.random() * (rule.pack.max - rule.pack.min + 1) as f32) as u32).min(rule.pack.max).min(room);
        let mut actions = vec![];
        for n in 0..size {
            let at = if n == 0 {
                first
            } else {
                let (a, d) = (self.random() * std::f32::consts::TAU, 1.5 + self.random() * 2.5);
                let p = first + Vec2::new(a.cos(), a.sin()) * d;
                if self.fits(&rule, home, zone, map, p, anchors, presences) { p } else { first }
            };
            let ticket = self.take_ticket();
            self.tracked.push(Tracked { entity: 0, ticket, rule: i, home, pos: at, dead_at: None, pinned: false });
            actions.push(Action::Spawn { ticket, rule: i, at, pinned: false });
        }
        Some(actions)
    }

    #[allow(clippy::too_many_arguments)]
    fn fits(&self, rule: &Rule, home: usize, zone: usize, map: &RegionMap, p: Vec2, anchors: &[Vec2], presences: &[(String, Vec2)]) -> bool {
        if map.zone_at(p) != Some(zone) || anchors.iter().any(|a| a.distance(p) < rule.no_pop_within) {
            return false;
        }
        if let Some(solid) = map.feature_bit("solid")
            && map.near(p, solid, 1.0)
        {
            return false;
        }
        if let Some(place) = &rule.homes[home].place {
            if !place.feature.is_empty() {
                match map.feature_bit(&place.feature) {
                    Some(bit) if map.near(p, bit, place.within) => {}
                    _ => return false,
                }
            }
            if !place.presence.is_empty() && !presences.iter().any(|(k, q)| *k == place.presence && q.distance(p) <= place.within.max(1.0)) {
                return false;
            }
        }
        for a in &rule.avoid {
            let mut n = presences.iter().filter(|(k, q)| *k == a.kind && q.distance(p) <= a.within).count();
            if a.kind == "people" {
                n += anchors.iter().filter(|q| q.distance(p) <= a.within).count();
            }
            if n >= a.count as usize {
                return false;
            }
        }
        true
    }
}
