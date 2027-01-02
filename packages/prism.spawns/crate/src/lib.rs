//! `prism.spawns`: a runtime package. Where creatures appear.
//!
//! * a **region map** (`.regions.ron` + a painted PNG): zones (clearings, swamp...) and features of the ground (water, trail...), see [`regions`];
//! * **spawn rules** in the creature's own data asset, the `spawn` section, see [`rules`];
//! * the **director** ([`director`]): keeps the creatures of every rule up around the players, nowhere they can see it happen;
//! * the Gobo modules `spawns` and `regions`, and the library `director.gobo` that makes the creatures it asks for.
pub mod director;
pub mod regions;
pub mod rules;

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;

use director::{Action, Director};
pub use regions::{Light, RegionMap, Zone};
pub use rules::Rule;

/// On whoever the creatures are kept up around (the player). It counts as `people` too.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component, Default)]
pub struct SpawnAnchor {
    pub reserved: f32,
}

/// Something that stands in the world and keeps creatures away (`fire`, `people`) or draws them (`carcass`), by its `kind`.
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component, Default)]
pub struct Presence {
    pub kind: String,
}

/// On every creature the director made: which rule and which zone it came from (numbers: `spawns::rule_of`, `spawns::zone_of` give the names).
#[derive(Component, Reflect, Clone, Debug, Default)]
#[reflect(Component, Default)]
pub struct Spawned {
    pub rule: i32,
    pub zone: i32,
    /// The ring of the map it was made in (`-1` when the map has none).
    pub ring: i32,
    /// For the game: has it dealt with this creature yet (its pressure level, its plate)?
    pub greeted: bool,
    /// The rule it is counted as when it was made by hand (`spawns::label`: a test zoo, the debug panel), without the director knowing it.
    pub label: String,
}

/// What the director asked the game to make, and has not been made yet.
struct Request {
    ticket: u64,
    prefab: String,
    at: Vec2,
    pinned: bool,
}

#[derive(Resource, Default)]
pub struct Spawns {
    pub director: Director,
    map: Handle<RegionMap>,
    wanted: Vec<(String, Handle<Rule>)>,
    queue: VecDeque<Request>,
    current: Option<Request>,
    since: f32,
    /// What the director knows the world looks like now (for scripts).
    pub now: f64,
}

impl Spawns {
    pub fn map_handle(&self) -> &Handle<RegionMap> {
        &self.map
    }
    /// The id of the rule a creature was made by (or the label it was given), or empty.
    pub fn rule_name<'a>(&'a self, of: &'a Spawned) -> &'a str {
        match usize::try_from(of.rule) {
            Ok(rule) => self.director.ids.get(rule).map_or("", String::as_str),
            Err(_) => &of.label,
        }
    }
}

fn entity_of(e: EntityId) -> Entity {
    Entity::from_bits(e.0)
}

fn spawns(ctx: &mut HostCtx) -> Mut<'_, Spawns> {
    ctx.world().resource_mut::<Spawns>()
}

fn map_of(ctx: &mut HostCtx) -> Option<&RegionMap> {
    let world = ctx.world();
    let handle = world.resource::<Spawns>().map.clone();
    world.resource::<Assets<RegionMap>>().get(&handle)
}

fn rule_id(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.split('.').next().unwrap_or(file).to_string()
}

/// The module `spawns`: what scripts can call.
pub struct Api;
#[gobo::module(name = "spawns", ctx = HostCtx)]
impl Api {
    /// Loads the region map (a `.regions.ron`).
    pub fn regions(ctx: &mut HostCtx, path: String) {
        let handle = ctx.world().resource::<AssetServer>().load::<RegionMap>(path);
        spawns(ctx).map = handle;
    }
    /// Takes the `spawn` section of a creature asset as a rule. Its id is the name of the file (`moss_boar` for `data/creatures/moss_boar.data.ron`).
    pub fn rules(ctx: &mut HostCtx, path: String) {
        let handle = ctx.world().resource::<AssetServer>().load::<Rule>(path.clone());
        let id = rule_id(&path);
        let mut s = spawns(ctx);
        if !s.wanted.iter().any(|(i, _)| *i == id) {
            s.wanted.push((id, handle));
        }
    }
    /// Are the map and every rule loaded?
    pub fn ready(ctx: &mut HostCtx) -> bool {
        let world = ctx.world();
        let s = world.resource::<Spawns>();
        world.resource::<Assets<RegionMap>>().contains(&s.map) && s.wanted.iter().all(|(id, _)| s.director.rule_index(id).is_some())
    }
    /// Turns a condition on or off (`rain`, `shadow`): rules read them in `needs` and `factors`.
    pub fn set_condition(ctx: &mut HostCtx, name: String, on: bool) {
        let mut s = spawns(ctx);
        if on {
            s.director.conditions.insert(name);
        } else {
            s.director.conditions.remove(&name);
        }
    }
    pub fn condition(ctx: &mut HostCtx, name: String) -> bool {
        spawns(ctx).director.conditions.contains(&name)
    }
    /// The game's own multiplier of the density in a zone (its pressure): 1 leaves it, 0 empties the zone.
    pub fn set_factor(ctx: &mut HostCtx, zone: String, factor: f64) {
        spawns(ctx).director.zone_factors.insert(zone, factor as f32);
    }
    pub fn factor(ctx: &mut HostCtx, zone: String) -> f64 {
        spawns(ctx).director.zone_factors.get(&zone).copied().unwrap_or(1.0) as f64
    }
    /// Takes the next thing the director wants made; false when there is none. Then `ticket`, `prefab`, `at_x`, `at_z` say what.
    pub fn next(ctx: &mut HostCtx) -> bool {
        let mut s = spawns(ctx);
        s.current = s.queue.pop_front();
        s.current.is_some()
    }
    pub fn ticket(ctx: &mut HostCtx) -> i64 {
        spawns(ctx).current.as_ref().map_or(0, |r| r.ticket as i64)
    }
    pub fn prefab(ctx: &mut HostCtx) -> String {
        spawns(ctx).current.as_ref().map(|r| r.prefab.clone()).unwrap_or_default()
    }
    pub fn at_x(ctx: &mut HostCtx) -> f64 {
        spawns(ctx).current.as_ref().map_or(0.0, |r| r.at.x as f64)
    }
    pub fn at_z(ctx: &mut HostCtx) -> f64 {
        spawns(ctx).current.as_ref().map_or(0.0, |r| r.at.y as f64)
    }
    /// A creature that was summoned: it does not go away when the player does.
    pub fn pinned(ctx: &mut HostCtx) -> bool {
        spawns(ctx).current.as_ref().is_some_and(|r| r.pinned)
    }
    /// The game made the creature of this ticket.
    pub fn bind(ctx: &mut HostCtx, ticket: i64, e: EntityId) {
        let (rule, zone, born) = {
            let s = spawns(ctx);
            match s.director.tracked.iter().find(|t| t.ticket == ticket as u64) {
                Some(t) => (t.rule as i32, t.home as i32, t.pos),
                None => return,
            }
        };
        let ring = map_of(ctx).and_then(|m| m.ring_at(born)).map_or(-1, |r| r as i32);
        let zone_index = {
            let home_zone = spawns(ctx).director.rules[rule as usize].homes.get(zone as usize).map(|h| h.zone.clone());
            let map = map_of(ctx);
            home_zone.zip(map).and_then(|(z, m)| m.zone_index(&z)).map_or(-1, |i| i as i32)
        };
        spawns(ctx).director.bind(ticket as u64, e.0);
        if let Ok(mut entity) = ctx.world().get_entity_mut(entity_of(e)) {
            entity.insert(Spawned { rule, zone: zone_index, ring, greeted: false, label: String::new() });
        }
    }
    /// Counts a creature made by hand (the test zoo, the debug panel) as one of that rule, so `rule_of` names it and what is tied to the rule (drops, quests) works on it.
    /// The director does not know it: nothing is made again when it falls.
    pub fn label(ctx: &mut HostCtx, e: EntityId, rule: String) {
        if let Ok(mut entity) = ctx.world().get_entity_mut(entity_of(e)) {
            entity.insert(Spawned { rule: -1, zone: -1, ring: -1, greeted: true, label: rule });
        }
    }
    /// A creature made by hand (the debug panel, a test zoo) becomes one of the director's: it counts as alive for its rule, it has the zone and the ring of the place it stands in
    /// (so the pressure of the zone and the level of the ring work on it), it stays while the player is away, and when it falls (`spawns::died`) the rule fills its place again after its delay.
    /// False, and nothing done, when that rule is not loaded: `spawns::label` then names it without the director.
    pub fn adopt(ctx: &mut HostCtx, e: EntityId, rule: String, x: f64, z: f64) -> bool {
        let at = Vec2::new(x as f32, z as f32);
        let Some(i) = spawns(ctx).director.rule_index(&rule) else { return false };
        let (zone, ring, zone_id) = match map_of(ctx) {
            Some(m) => {
                let zone = m.zone_at(at);
                (zone.map_or(-1, |z| z as i32), m.ring_at(at).map_or(-1, |r| r as i32), zone.map(|z| m.zones[z].id.clone()))
            }
            None => (-1, -1, None),
        };
        // the home of the rule that is in the zone it stands in (the first when it stands elsewhere)
        let home = zone_id.and_then(|id| spawns(ctx).director.rules[i].homes.iter().position(|h| h.zone == id)).unwrap_or(0);
        spawns(ctx).director.adopt(i, home, at, e.0);
        if let Ok(mut entity) = ctx.world().get_entity_mut(entity_of(e)) {
            entity.insert(Spawned { rule: i as i32, zone, ring, greeted: false, label: String::new() });
        }
        true
    }
    /// A creature of the director fell: its place is filled again after the rule's delay.
    pub fn died(ctx: &mut HostCtx, e: EntityId) {
        let mut s = spawns(ctx);
        let now = s.now;
        s.director.died(e.0, now);
    }
    /// Makes a creature of this rule at a point, whatever the density says (a tutorial boar). It stays until it is gone by hand or it falls.
    pub fn summon(ctx: &mut HostCtx, rule: String, x: f64, z: f64) -> bool {
        let mut s = spawns(ctx);
        let Some(i) = s.director.rule_index(&rule) else { return false };
        let Action::Spawn { ticket, at, pinned, .. } = s.director.summon(i, Vec2::new(x as f32, z as f32)) else { return false };
        let prefab = s.director.rules[i].prefab.clone();
        s.queue.push_back(Request { ticket, prefab, at, pinned });
        true
    }
    /// The id of the zone a creature was made in, or empty.
    pub fn zone_of(ctx: &mut HostCtx, e: EntityId) -> String {
        let z = ctx.world().get::<Spawned>(entity_of(e)).map_or(-1, |s| s.zone);
        map_of(ctx).and_then(|m| m.zones.get(z.max(0) as usize).filter(|_| z >= 0)).map(|z| z.id.clone()).unwrap_or_default()
    }
    /// The ring (from 0) of the map a creature was made in, or -1 when the map has no rings or the creature was not made by the director.
    pub fn ring_of(ctx: &mut HostCtx, e: EntityId) -> i64 {
        ctx.world().get::<Spawned>(entity_of(e)).map_or(-1, |s| s.ring as i64)
    }
    /// The id of the rule a creature was made by, or empty.
    pub fn rule_of(ctx: &mut HostCtx, e: EntityId) -> String {
        let world = ctx.world();
        let Some(of) = world.get::<Spawned>(entity_of(e)) else { return String::new() };
        world.resource::<Spawns>().rule_name(of).to_string()
    }
    /// How many of a rule are alive now.
    pub fn alive(ctx: &mut HostCtx, rule: String) -> i64 {
        let s = spawns(ctx);
        s.director.rule_index(&rule).map_or(0, |i| s.director.alive(i) as i64)
    }
}

/// The module `regions`: the painted map, for scripts.
pub struct RegionApi;
#[gobo::module(name = "regions", ctx = HostCtx)]
impl RegionApi {
    /// The id of the zone at a point, or empty where the map names none.
    pub fn zone(ctx: &mut HostCtx, x: f64, z: f64) -> String {
        map_of(ctx).and_then(|m| m.zone_at(Vec2::new(x as f32, z as f32)).map(|i| m.zones[i].id.clone())).unwrap_or_default()
    }
    /// The name of a zone, for the screen.
    pub fn name(ctx: &mut HostCtx, zone: String) -> String {
        map_of(ctx).and_then(|m| m.zone_index(&zone).map(|i| m.zones[i].name.clone())).unwrap_or_default()
    }
    /// The x of a named point of the map (`first_glade`), 0 when there is none.
    pub fn spot_x(ctx: &mut HostCtx, id: String) -> f64 {
        map_of(ctx).and_then(|m| m.spot(&id)).map_or(0.0, |p| p.x as f64)
    }
    /// The z of a named point of the map.
    pub fn spot_z(ctx: &mut HostCtx, id: String) -> f64 {
        map_of(ctx).and_then(|m| m.spot(&id)).map_or(0.0, |p| p.y as f64)
    }
    /// How many rings of difficulty the map has (0 when none).
    pub fn ring_count(ctx: &mut HostCtx) -> i64 {
        map_of(ctx).map_or(0, |m| m.rings.steps.len() as i64)
    }
    /// The ring (from 0) at a point, or -1 when the map has no rings.
    pub fn ring(ctx: &mut HostCtx, x: f64, z: f64) -> i64 {
        map_of(ctx).and_then(|m| m.ring_at(Vec2::new(x as f32, z as f32))).map_or(-1, |r| r as i64)
    }
    /// The name of a ring, for the screen.
    pub fn ring_name(ctx: &mut HostCtx, ring: i64) -> String {
        map_of(ctx).and_then(|m| m.rings.steps.get(ring.max(0) as usize).filter(|_| ring >= 0)).map(|r| r.name.clone()).unwrap_or_default()
    }
    /// The levels a creature made in the ring gets over its species (0 for no ring).
    pub fn ring_level_bonus(ctx: &mut HostCtx, ring: i64) -> i64 {
        map_of(ctx).and_then(|m| m.rings.steps.get(ring.max(0) as usize).filter(|_| ring >= 0)).map_or(0, |r| r.level_bonus as i64)
    }
    /// What a creature made in the ring drops, as a multiple (1 for no ring).
    pub fn ring_drop(ctx: &mut HostCtx, ring: i64) -> f64 {
        map_of(ctx).and_then(|m| m.rings.steps.get(ring.max(0) as usize).filter(|_| ring >= 0)).map_or(1.0, |r| r.drop as f64)
    }
    /// Metres in a straight line from the centre of the rings (0 when the map has none).
    pub fn centre_distance(ctx: &mut HostCtx, x: f64, z: f64) -> f64 {
        map_of(ctx).map_or(0.0, |m| m.centre_distance(Vec2::new(x as f32, z as f32)) as f64)
    }
    /// Is the feature (`water`, `trail`) on this square?
    pub fn has(ctx: &mut HostCtx, x: f64, z: f64, feature: String) -> bool {
        near(ctx, x, z, feature, 0.0)
    }
    /// Is the feature on a square within this many metres?
    pub fn near(ctx: &mut HostCtx, x: f64, z: f64, feature: String, within: f64) -> bool {
        near(ctx, x, z, feature, within)
    }
}

fn near(ctx: &mut HostCtx, x: f64, z: f64, feature: String, within: f64) -> bool {
    map_of(ctx).is_some_and(|m| m.feature_bit(&feature).is_some_and(|bit| m.near(Vec2::new(x as f32, z as f32), bit, within as f32)))
}

fn load_rules(mut s: ResMut<Spawns>, rules: Res<Assets<Rule>>) {
    let mut ready = vec![];
    for (id, handle) in &s.wanted {
        if s.director.rule_index(id).is_none()
            && let Some(rule) = rules.get(handle)
        {
            ready.push((id.clone(), rule.clone()));
        }
    }
    for (id, rule) in ready {
        s.director.add_rule(&id, rule);
    }
}

const TICK: f32 = 0.5;

#[allow(clippy::too_many_arguments)]
fn direct(
    mut commands: Commands,
    time: Res<Time>,
    maps: Res<Assets<RegionMap>>,
    mut s: ResMut<Spawns>,
    anchors: Query<&GlobalTransform, With<SpawnAnchor>>,
    presences: Query<(&Presence, &GlobalTransform)>,
    mut creatures: Query<(Entity, &GlobalTransform), With<Spawned>>,
) {
    s.now = time.elapsed_secs_f64();
    s.since += time.delta_secs();
    if s.since < TICK {
        return;
    }
    s.since = 0.0;
    let Some(map) = maps.get(&s.map) else { return };
    // where everything is now; what has vanished is forgotten
    let seen: std::collections::HashSet<u64> = creatures.iter().map(|(e, _)| e.to_bits()).collect();
    let gone: Vec<u64> = s.director.tracked.iter().filter(|t| t.entity != 0 && !seen.contains(&t.entity)).map(|t| t.entity).collect();
    for e in gone {
        s.director.forget(e);
    }
    for (e, at) in &mut creatures {
        if let Some(t) = s.director.tracked.iter_mut().find(|t| t.entity == e.to_bits()) {
            t.pos = Vec2::new(at.translation().x, at.translation().z);
        }
    }
    let anchors: Vec<Vec2> = anchors.iter().map(|g| Vec2::new(g.translation().x, g.translation().z)).collect();
    let presences: Vec<(String, Vec2)> = presences.iter().map(|(p, g)| (p.kind.clone(), Vec2::new(g.translation().x, g.translation().z))).collect();
    let now = s.now;
    let actions = s.director.step(now, map, &anchors, &presences);
    for action in actions {
        match action {
            Action::Remove(e) => {
                if e != 0
                    && let Ok(mut entity) = commands.get_entity(Entity::from_bits(e))
                {
                    entity.despawn();
                }
            }
            Action::Spawn { ticket, rule, at, pinned } => {
                let prefab = s.director.rules[rule].prefab.clone();
                debug!("spawns: {prefab} at {:.0},{:.0}{}", at.x, at.y, if pinned { " (pinned)" } else { "" });
                s.queue.push_back(Request { ticket, prefab, at, pinned });
            }
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.spawns: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(Api::module());
        scripts.add_module(RegionApi::module());
        app.init_asset::<RegionMap>()
            .init_asset_loader::<regions::RegionLoader>()
            .init_asset::<Rule>()
            .init_asset_loader::<rules::RuleLoader>()
            .init_resource::<Spawns>()
            .register_type::<SpawnAnchor>()
            .register_type::<Presence>()
            .register_type::<Spawned>()
            .add_systems(Update, (load_rules, direct).chain());
    }
}

/// The text of `scripts/host.goboi`: the interface of `spawns` and `regions` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.spawns (made by `cargo test` in crate/): the spawns and regions modules.\n{}\n{}", Api::module().goboi(), RegionApi::module().goboi())
}
