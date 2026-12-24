//! `prism.ecology`: a runtime package. What creatures eat, hunt and fear, and what the wilds do while nobody is looking.
//!
//! * a **diet** in the creature's own data asset (the `diet` section; a species that is a plant has a `plant` section): what it grazes, whom it hunts, whom and what it fears,
//!   what of the game's own it eats (a garden at night), whether it eats carrion or drinks from the hurt, the least of its kind the wilds keep, see [`diet`];
//! * the **rules** ([`world`]): far from every hero (more than `near`, 25 m) a hungry predator that has a prey in its range kills it, at most once each `kill_every`, and the prey's life goes
//!   into its stomach; near a hero the two really move and bite (the game plays it, see `scripts/hunt.gobo` and the creature kit's errands). The wilds are never emptied: below its floor a species is born again;
//! * **plants with life** ([`plant`]): a pool of days of life that creatures eat, that grows back, that care raises. A walking mushroom has one; a garden crop has one too;
//! * the Gobo module `ecology` and the library `eating.gobo` that offers the creatures to the rules every second and applies what they say.
//!
//! The package knows nothing of a boar or a garden: only species, stomachs, points and days of life. What a meal gives (the prey's life), what a bite does and what a kill drops stay the game's.
pub mod diet;
pub mod plant;
pub mod world;

use std::collections::{HashMap, VecDeque};

use bevy::math::Vec2;
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use prism_spawns::{Presence, RegionMap, SpawnAnchor, Spawned, Spawns};

pub use diet::{Diet, Plant, Species};
pub use plant::Pool;
use world::{Beast, Out, Patch, Spot, State, Walk};

fn entity_of(e: EntityId) -> Entity {
    Entity::from_bits(e.0)
}

/// What the game offered, this time round.
struct Offer {
    entity: Entity,
    fed: f32,
    health: f32,
    free: bool,
}

/// What `next` has taken off the queue.
#[derive(Default, Clone)]
struct Current {
    what: String,
    who: i64,
    target: i64,
    days: f32,
    share: f32,
    x: f32,
    z: f32,
    species: String,
    patch: String,
    kind: String,
}

#[derive(Resource)]
pub struct Ecology {
    pub state: State,
    wanted: Vec<(String, Handle<Species>)>,
    offers: Vec<Offer>,
    patches: Vec<Patch>,
    queue: VecDeque<Current>,
    current: Current,
    /// The ecology's own time, in seconds: it runs faster than the game's when `warp` is above 1 (a test that lets a day go by in seconds).
    pub now: f64,
    pub warp: f32,
    /// Closer than this to a hero, what happens is played for real, in metres.
    pub near: f32,
    names: HashMap<u64, String>,
    counts: HashMap<String, usize>,
    rng: u64,
}

impl Default for Ecology {
    fn default() -> Self {
        Ecology { state: State::new(), wanted: vec![], offers: vec![], patches: vec![], queue: VecDeque::new(), current: Current::default(), now: 0.0, warp: 1.0, near: 25.0, names: HashMap::new(), counts: HashMap::new(), rng: 0x2545_f491_4f6c_dd1d }
    }
}

impl Ecology {
    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn species_id(world: &World, e: Entity) -> Option<String> {
    let s = world.get::<Spawned>(e)?;
    if s.rule < 0 {
        return (!s.label.is_empty()).then(|| s.label.clone());
    }
    world.resource::<Spawns>().director.ids.get(s.rule as usize).cloned()
}

fn flat(world: &World, e: Entity) -> Vec2 {
    world.get::<GlobalTransform>(e).map_or(Vec2::ZERO, |g| Vec2::new(g.translation().x, g.translation().z))
}

fn eco(ctx: &mut HostCtx) -> Mut<'_, Ecology> {
    ctx.world().resource_mut::<Ecology>()
}

/// Where a species could be born: inside one of its home zones, outside everybody's sight, within reach of a hero. None when the map, the rule or a hero is missing.
fn birth_place(world: &mut World, species: &str) -> Option<Vec2> {
    let (homes, no_pop) = {
        let spawns = world.resource::<Spawns>();
        let i = spawns.director.rule_index(species)?;
        let rule = &spawns.director.rules[i];
        (rule.homes.iter().map(|h| h.zone.clone()).collect::<Vec<_>>(), rule.no_pop_within)
    };
    let mut anchors = world.query_filtered::<&GlobalTransform, With<SpawnAnchor>>();
    let anchors: Vec<Vec2> = anchors.iter(world).map(|g| Vec2::new(g.translation().x, g.translation().z)).collect();
    if anchors.is_empty() {
        return None;
    }
    let window = world.resource::<Spawns>().director.settings.window;
    let handle = world.resource::<Spawns>().map_handle().clone();
    let mut rolls: Vec<f32> = (0..96).map(|_| world.resource_mut::<Ecology>().random()).collect();
    let map = world.resource::<Assets<RegionMap>>().get(&handle)?;
    while rolls.len() >= 3 {
        let (a, b, c) = (rolls.pop()?, rolls.pop()?, rolls.pop()?);
        let anchor = anchors[(a * anchors.len() as f32) as usize % anchors.len()];
        let angle = b * std::f32::consts::TAU;
        let distance = no_pop + 6.0 + c * (window - no_pop - 16.0).max(1.0);
        let at = anchor + Vec2::new(angle.cos(), angle.sin()) * distance;
        if anchors.iter().any(|h| h.distance(at) < no_pop + 2.0) {
            continue;
        }
        if map.zone_at(at).is_some_and(|z| homes.contains(&map.zones[z].id)) {
            return Some(at);
        }
    }
    None
}

/// The module `ecology`: what scripts can call.
pub struct Api;
#[gobo::module(name = "ecology", ctx = HostCtx)]
impl Api {
    /// Takes the `diet` and `plant` sections of a creature asset (the file's name is the species: `moss_boar` for `data/creatures/moss_boar.data.ron`).
    pub fn diets(ctx: &mut HostCtx, path: String) {
        let handle = ctx.world().resource::<AssetServer>().load::<Species>(path.clone());
        let file = path.rsplit('/').next().unwrap_or(&path);
        let id = file.split('.').next().unwrap_or(file).to_string();
        let mut e = eco(ctx);
        if !e.wanted.iter().any(|(i, _)| *i == id) {
            e.wanted.push((id, handle));
        }
    }
    /// Is every species loaded?
    pub fn ready(ctx: &mut HostCtx) -> bool {
        let e = eco(ctx);
        e.wanted.iter().all(|(id, _)| e.state.diets.contains_key(id) || e.state.plants_of.contains_key(id))
    }
    /// Turns a condition on or off (`night`, `rain`): a diet's patches name the condition they are eaten in, a plant grows faster in `rain`.
    pub fn set_condition(ctx: &mut HostCtx, name: String, on: bool) {
        let mut e = eco(ctx);
        if on {
            e.state.conditions.insert(name);
        } else {
            e.state.conditions.remove(&name);
        }
    }
    /// Makes the ecology's own time run `factor` times faster than the game's (a test lets a day go by in seconds); 1 is the game's.
    pub fn warp(ctx: &mut HostCtx, factor: f64) {
        eco(ctx).warp = factor.max(0.0) as f32;
    }
    pub fn warped(ctx: &mut HostCtx) -> f64 {
        eco(ctx).warp as f64
    }
    /// Closer than this to a hero (metres), what the creatures do is played for real; farther, it is settled at once.
    pub fn set_near(ctx: &mut HostCtx, metres: f64) {
        eco(ctx).near = metres.max(1.0) as f32;
    }
    /// The seconds of the ecology's own time.
    pub fn now(ctx: &mut HostCtx) -> f64 {
        eco(ctx).now
    }

    // ---- one pass of the rules
    /// Starts a pass: forgets what was offered (the patches of the game stay until the game changes or takes them away).
    pub fn begin(ctx: &mut HostCtx) {
        eco(ctx).offers.clear();
    }
    /// Offers a creature: how full its stomach is (0 to 1), how much of its health is left (0 to 1), and whether it is free (calm and its own master). Its place in this pass, or -1 when it is not of a species the ecology knows.
    pub fn offer(ctx: &mut HostCtx, e: EntityId, fed: f64, health: f64, free: bool) -> i64 {
        let entity = entity_of(e);
        let world = ctx.world();
        let Some(species) = species_id(world, entity) else { return -1 };
        {
            let state = &world.resource::<Ecology>().state;
            if !state.diets.contains_key(&species) && !state.plants_of.contains_key(&species) {
                return -1;
            }
        }
        let mut eco = world.resource_mut::<Ecology>();
        eco.offers.push(Offer { entity, fed: fed as f32, health: health as f32, free });
        eco.offers.len() as i64 - 1
    }
    /// A thing of the game that creatures eat (a garden bed): where it is and the days of life it holds. It stays until the game says it again with another life, or `unpatch`es it.
    pub fn patch(ctx: &mut HostCtx, id: String, kind: String, x: f64, z: f64, life: f64) {
        let mut e = eco(ctx);
        let patch = Patch { id, kind, pos: Vec2::new(x as f32, z as f32), life: life as f32 };
        match e.patches.iter_mut().find(|p| p.id == patch.id) {
            Some(old) => *old = patch,
            None => e.patches.push(patch),
        }
    }
    /// Takes every patch of a kind away (the game offers the ones that are still there again, a bed that was dug up is simply not offered).
    pub fn clear_patches(ctx: &mut HostCtx, kind: String) {
        eco(ctx).patches.retain(|p| p.kind != kind);
    }
    /// Runs the rules on what was offered. Then `next` hands out what they say.
    pub fn resolve(ctx: &mut HostCtx) {
        let world = ctx.world();
        let (now, near) = {
            let e = world.resource::<Ecology>();
            (e.now, e.near)
        };
        let offers: Vec<(Entity, f32, f32, bool)> = world.resource::<Ecology>().offers.iter().map(|o| (o.entity, o.fed, o.health, o.free)).collect();
        let mut beasts = Vec::with_capacity(offers.len());
        for (i, (entity, fed, health, free)) in offers.iter().enumerate() {
            let Some(species) = species_id(world, *entity) else { continue };
            beasts.push(Beast { idx: i, key: entity.to_bits(), species, pos: flat(world, *entity), fed: *fed, health: *health, free: *free });
        }
        let mut anchors = world.query_filtered::<&GlobalTransform, With<SpawnAnchor>>();
        let heroes: Vec<Vec2> = anchors.iter(world).map(|g| Vec2::new(g.translation().x, g.translation().z)).collect();
        let mut presences = world.query::<(&Presence, &GlobalTransform)>();
        let spots: Vec<Spot> = presences.iter(world).map(|(p, g)| Spot { kind: p.kind.clone(), pos: Vec2::new(g.translation().x, g.translation().z) }).collect();
        let patches = world.resource::<Ecology>().patches.clone();
        let outs = {
            let mut e = world.resource_mut::<Ecology>();
            e.names = beasts.iter().map(|b| (b.key, b.species.clone())).collect();
            e.counts.clear();
            for b in &beasts {
                *e.counts.entry(b.species.clone()).or_default() += 1;
            }
            e.state.resolve(now, &beasts, &heroes, &spots, &patches, near)
        };
        let mut queue = VecDeque::new();
        for out in outs {
            let c = match out {
                Out::Eat { who, prey, meal } => Current { what: "eat".into(), who: who as i64, target: prey as i64, share: meal, ..Default::default() },
                Out::Hunt { who, prey } => Current { what: "hunt".into(), who: who as i64, target: prey as i64, ..Default::default() },
                Out::Graze { who, plant, days } => Current { what: "graze".into(), who: who as i64, target: plant as i64, days, ..Default::default() },
                Out::Sip { who, prey, days } => Current { what: "sip".into(), who: who as i64, target: prey as i64, days, ..Default::default() },
                Out::Patch { who, patch, days } => Current { what: "patch".into(), who: who as i64, target: -1, days, patch, ..Default::default() },
                Out::Carrion { who, days } => Current { what: "carrion".into(), who: who as i64, target: -1, days, ..Default::default() },
                Out::Go { who, what, target, at } => Current { what: "go".into(), who: who as i64, target: target.map_or(-1, |t| t as i64), x: at.x, z: at.y, kind: what.word().into(), ..Default::default() },
                Out::Bolt { who, from } => Current { what: "bolt".into(), who: who as i64, target: -1, x: from.x, z: from.y, ..Default::default() },
                Out::Born { species } => {
                    let Some(at) = birth_place(world, &species) else { continue };
                    Current { what: "born".into(), who: -1, target: -1, x: at.x, z: at.y, species, ..Default::default() }
                }
            };
            queue.push_back(c);
        }
        world.resource_mut::<Ecology>().queue.append(&mut queue);
    }
    /// Takes the next thing the rules said; false when there is none. Then `what` is `eat`, `hunt`, `graze`, `sip`, `patch`, `carrion`, `go`, `bolt` or `born`, and `who`, `target` (places in this pass; -1 when none),
    /// `days`, `share`, `at_x`, `at_z`, `species`, `patch_id` and `kind` tell the rest.
    pub fn next(ctx: &mut HostCtx) -> bool {
        let mut e = eco(ctx);
        match e.queue.pop_front() {
            Some(c) => {
                e.current = c;
                true
            }
            None => false,
        }
    }
    pub fn what(ctx: &mut HostCtx) -> String {
        eco(ctx).current.what.clone()
    }
    pub fn who(ctx: &mut HostCtx) -> i64 {
        eco(ctx).current.who
    }
    pub fn target(ctx: &mut HostCtx) -> i64 {
        eco(ctx).current.target
    }
    /// Days of life the meal gave (graze, sip, patch, carrion).
    pub fn days(ctx: &mut HostCtx) -> f64 {
        eco(ctx).current.days as f64
    }
    /// The share of the prey's life that goes into the predator's stomach (eat).
    pub fn share(ctx: &mut HostCtx) -> f64 {
        eco(ctx).current.share as f64
    }
    pub fn at_x(ctx: &mut HostCtx) -> f64 {
        eco(ctx).current.x as f64
    }
    pub fn at_z(ctx: &mut HostCtx) -> f64 {
        eco(ctx).current.z as f64
    }
    /// The species to be born (born).
    pub fn species(ctx: &mut HostCtx) -> String {
        eco(ctx).current.species.clone()
    }
    /// The id of the patch of the game that was eaten (patch).
    pub fn patch_id(ctx: &mut HostCtx) -> String {
        eco(ctx).current.patch.clone()
    }
    /// What a `go` is for: `graze`, `sip` or `carrion`.
    pub fn kind(ctx: &mut HostCtx) -> String {
        eco(ctx).current.kind.clone()
    }

    // ---- what happens for real
    /// A walk ended (`kind` as `go` said): the meal is taken now. `target` is the plant or the victim (the creature itself for carrion). Returns the days of life it gave.
    pub fn arrive(ctx: &mut HostCtx, kind: String, who: EntityId, target: EntityId) -> f64 {
        let (who, target) = (entity_of(who), entity_of(target));
        let world = ctx.world();
        let (Some(species), pos) = (species_id(world, who), flat(world, who)) else { return 0.0 };
        let target_species = species_id(world, target).unwrap_or_default();
        let what = match kind.as_str() {
            "sip" => Walk::Sip,
            "carrion" => Walk::Carrion,
            _ => Walk::Graze,
        };
        let mut e = world.resource_mut::<Ecology>();
        let now = e.now;
        e.state.arrived(what, who.to_bits(), &species, Some(target.to_bits()), &target_species, pos, now) as f64
    }
    /// A hunt that was played for real ended in a kill by this creature: its clock for the next one starts now.
    pub fn killed(ctx: &mut HostCtx, who: EntityId) {
        let key = who.0;
        let mut e = eco(ctx);
        let now = e.now;
        e.state.killed(key, now);
    }
    /// What a kill left that its killer could not take, in days, where it lies: a carrion eater comes for it.
    pub fn remains(ctx: &mut HostCtx, x: f64, z: f64, days: f64) {
        let mut e = eco(ctx);
        let now = e.now;
        e.state.remains_add(Vec2::new(x as f32, z as f32), days as f32, now);
    }
    /// How many days of remains lie about now.
    pub fn remains_days(ctx: &mut HostCtx) -> f64 {
        eco(ctx).state.remains.iter().map(|r| r.days as f64).sum()
    }

    // ---- plants
    /// The days of life a plant creature holds now (0 when it is no plant).
    pub fn plant_life(ctx: &mut HostCtx, e: EntityId) -> f64 {
        eco(ctx).state.plants.get(&e.0).map_or(0.0, |p| p.life as f64)
    }
    /// How much of what it can hold it holds, 0 to 1 (1 when it is no plant).
    pub fn plant_share(ctx: &mut HostCtx, e: EntityId) -> f64 {
        eco(ctx).state.plants.get(&e.0).map_or(1.0, |p| p.share() as f64)
    }
    /// What it is worth as food, 0 to 1: its life against the most it could ever hold.
    pub fn plant_grade(ctx: &mut HostCtx, e: EntityId) -> f64 {
        eco(ctx).state.plants.get(&e.0).map_or(1.0, |p| p.grade() as f64)
    }
    /// Tends a plant creature: what it can hold goes up by `days`.
    pub fn plant_tend(ctx: &mut HostCtx, e: EntityId, days: f64) {
        if let Some(p) = eco(ctx).state.plants.get_mut(&e.0) {
            p.tend(days as f32);
        }
    }

    // ---- reading
    /// A number of the creature's diet (`chase`, `bite`, `hurt` (a sip's share of the leech's damage), `range`, `scare`, `kill_every`, `meal`, `floor`); 0 when it has none.
    pub fn diet_number(ctx: &mut HostCtx, e: EntityId, name: String) -> f64 {
        let world = ctx.world();
        let Some(species) = species_id(world, entity_of(e)) else { return 0.0 };
        let Some(d) = world.resource::<Ecology>().state.diets.get(&species).cloned() else { return 0.0 };
        let value = match name.as_str() {
            "chase" => d.chase,
            "bite" => d.bite,
            "range" => d.range,
            "scare" => d.scare,
            "kill_every" => d.kill_every,
            "meal" => d.meal,
            "hurt" => d.drinks.as_ref().map_or(0.0, |x| x.hurt),
            "floor" => d.floor as f32,
            _ => 0.0,
        };
        value as f64
    }
    /// How many of a species were alive at the last pass.
    pub fn count(ctx: &mut HostCtx, species: String) -> i64 {
        eco(ctx).counts.get(&species).copied().unwrap_or(0) as i64
    }
    /// What the wilds did since `reset`, as one line.
    pub fn report(ctx: &mut HostCtx) -> String {
        eco(ctx).state.report()
    }
    /// Clears what `report` counts.
    pub fn reset(ctx: &mut HostCtx) {
        eco(ctx).state.stats = Default::default();
    }
    /// Forgets what the ecology remembers of the creatures (a test).
    pub fn forget(ctx: &mut HostCtx) {
        let mut e = eco(ctx);
        e.state.ledger.clear();
        e.state.plants.clear();
        e.state.remains.clear();
        e.queue.clear();
    }
}

fn load_species(mut eco: ResMut<Ecology>, species: Res<Assets<Species>>) {
    let mut ready = vec![];
    for (id, handle) in &eco.wanted {
        if !eco.state.diets.contains_key(id)
            && !eco.state.plants_of.contains_key(id)
            && let Some(s) = species.get(handle)
        {
            ready.push((id.clone(), s.clone()));
        }
    }
    for (id, s) in ready {
        eco.state.add(&id, s);
    }
}

fn run_clock(time: Res<Time>, mut eco: ResMut<Ecology>) {
    let dt = time.delta_secs().min(0.25) * eco.warp;
    eco.now += dt as f64;
    let raining = eco.state.conditions.contains("rain");
    let e = &mut *eco;
    let names = &e.names;
    e.state.grow(dt, raining, &|k| names.get(&k).cloned());
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.ecology: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(Api::module());
        app.init_asset::<Species>().init_asset_loader::<diet::SpeciesLoader>().init_resource::<Ecology>().add_systems(Update, (load_species, run_clock).chain());
    }
}

/// The text of `scripts/host.goboi`: the interface of `ecology` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.ecology (made by `cargo test` in crate/): the ecology module.\n{}", Api::module().goboi())
}
