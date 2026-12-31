//! `prism.harvest`: a runtime package. What a body gives when someone opens it is a data asset (`type: "Creature"`, section `carcass`):
//! the parts it has, where to cut each one, and what each part is like after a given kind of death. The game tells how the creature was
//! hurt (`harvest::wound`), settles it when it falls (`harvest::settle`), and lets the player cut (`harvest::cut`); the package keeps
//! the state of every part of every body and hands back what was taken.
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use serde::Deserialize;
use std::collections::BTreeMap;

/// How a part can be, after the fight and after the knife.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct State {
    pub id: String,
    /// What the label of the part starts with: "Burnt", "Torn". Empty for a part that is fine.
    pub word: String,
    /// What it is worth, 0 to 1. At 0 the part is gone.
    pub worth: f32,
}

impl Default for State {
    fn default() -> Self {
        State { id: String::new(), word: String::new(), worth: 1.0 }
    }
}

/// When a part ends up in a state: how many times `tag` was told (`wound` tells the kind of damage; `settle` adds `killed:<point>`).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Rule {
    pub tag: String,
    pub at_least: u32,
    pub state: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Part {
    pub id: String,
    /// What the item is called: "Moss Boar hide".
    pub item: String,
    /// Where to cut on the body view, as a fraction of its width and height.
    pub spot: (f32, f32),
    /// How long the cut takes, in seconds.
    pub seconds: f32,
    /// How wide the good moment of the cut is, 0 to 1 of the time.
    pub sweet: f32,
    /// How big the part is on the body view (half width and half height, fractions of the body), for the seam the knife follows.
    pub size: (f32, f32),
    /// The force the part takes best, 0 (a feather) to 1 (all the weight): thin hide wants little, bone a lot.
    pub touch: f32,
    /// What the hand feels about it, in a line.
    pub feel: String,
    /// A tag the creature must have been marked with (`mark`) for this part to exist at all: a rare part only the cleverest bodies have. Empty: every body has it.
    pub needs: String,
    /// The first rule that matches sets the state; none matching, the part is `whole`.
    pub rules: Vec<Rule>,
}

impl Default for Part {
    fn default() -> Self {
        Part { id: String::new(), item: String::new(), spot: (0.5, 0.5), seconds: 1.2, sweet: 0.25, size: (0.16, 0.14), touch: 0.5, feel: String::new(), needs: String::new(), rules: vec![] }
    }
}

#[derive(Asset, TypePath, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Carcass {
    /// Seconds the body stays before it goes (the game decides what that means).
    pub stay: f32,
    pub states: Vec<State>,
    pub parts: Vec<Part>,
}

impl Default for Carcass {
    fn default() -> Self {
        Carcass { stay: 180.0, states: vec![], parts: vec![] }
    }
}

impl Carcass {
    fn state(&self, id: &str) -> State {
        self.states.iter().find(|s| s.id == id).cloned().unwrap_or(State { id: id.to_string(), word: String::new(), worth: 1.0 })
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Values {
    carcass: Carcass,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

/// Reads the text of a `.data.ron` of type `Creature`: its `carcass` section.
pub fn read(text: &str) -> Result<Carcass, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Creature" {
        return Err(format!("its type is `{}`, not `Creature`", file.r#type));
    }
    let carcass = file.values.carcass;
    if carcass.parts.is_empty() {
        return Err("a creature needs a `carcass` section with at least one part".into());
    }
    for rule in carcass.parts.iter().flat_map(|p| &p.rules) {
        if !carcass.states.iter().any(|s| s.id == rule.state) && rule.state != "whole" {
            return Err(format!("a rule sets the state `{}`, which is not listed", rule.state));
        }
    }
    Ok(carcass)
}

#[derive(Default, TypePath)]
struct CarcassLoader;

impl AssetLoader for CarcassLoader {
    type Asset = Carcass;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Carcass, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// On a creature: how it was hurt, and once it fell, what each of its parts is like and which were cut.
#[derive(Component, Debug)]
pub struct Body {
    pub carcass: Handle<Carcass>,
    pub tags: BTreeMap<String, u32>,
    pub last_point: String,
    pub states: Vec<String>,
    pub taken: Vec<bool>,
}

impl Body {
    /// What each part is like, from how the creature was hurt.
    pub fn settle(&mut self, carcass: &Carcass) {
        if !self.last_point.is_empty() {
            self.tags.insert(format!("killed:{}", self.last_point), 1);
        }
        self.states = carcass
            .parts
            .iter()
            .map(|part| if !part.needs.is_empty() && self.tags.get(&part.needs).copied().unwrap_or(0) == 0 { "lost".to_string() } else { part.rules.iter().find(|r| self.tags.get(&r.tag).copied().unwrap_or(0) >= r.at_least.max(1)).map_or("whole".to_string(), |r| r.state.clone()) })
            .collect();
        self.taken = self.states.iter().map(|state| carcass.state(state).worth <= 0.0).collect();
    }

    /// Takes a part. A bad cut leaves it damaged, unless it was worse already. The label of what came off, empty for nothing.
    pub fn cut(&mut self, carcass: &Carcass, i: usize, good: bool) -> String {
        let (Some(part), Some(state)) = (carcass.parts.get(i), self.states.get(i)) else { return String::new() };
        if self.taken[i] {
            return String::new();
        }
        let now = carcass.state(state);
        let damaged = carcass.state("damaged");
        let used = if good || now.worth <= damaged.worth { now } else { damaged };
        self.taken[i] = true;
        label(&used, part)
    }
}

fn label(state: &State, part: &Part) -> String {
    if state.word.is_empty() {
        part.item.clone()
    } else {
        // sentence case: "Burnt moss boar hide", not "Burnt Moss boar hide"
        let mut chars = part.item.chars();
        let rest = chars.next().map(|c| c.to_lowercase().chain(chars).collect::<String>()).unwrap_or_default();
        format!("{} {}", state.word, rest)
    }
}

fn entity_of(id: EntityId) -> Entity {
    Entity::from_bits(id.0)
}

fn body(world: &World, e: Entity) -> Option<(&Body, &Carcass)> {
    let body = world.get::<Body>(e)?;
    Some((body, world.resource::<Assets<Carcass>>().get(&body.carcass)?))
}

fn part<R: Default>(ctx: &mut HostCtx, e: EntityId, i: i64, ask: impl FnOnce(&Body, &Carcass, &Part, usize) -> R) -> R {
    let Some((b, c)) = body(ctx.world(), entity_of(e)) else { return R::default() };
    let i = i as usize;
    c.parts.get(i).map(|p| ask(b, c, p, i)).unwrap_or_default()
}

/// The `harvest` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "harvest", ctx = HostCtx)]
impl Api {
    /// Gives a creature a body to open (a `.data.ron` of type `Creature`).
    pub fn attach(ctx: &mut HostCtx, e: EntityId, path: String) {
        let carcass = ctx.world().resource::<AssetServer>().load::<Carcass>(path);
        if let Ok(mut owner) = ctx.world().get_entity_mut(entity_of(e)) {
            owner.insert(Body { carcass, tags: BTreeMap::new(), last_point: String::new(), states: vec![], taken: vec![] });
        }
    }
    /// Seconds the body stays, from its data (180 until it has loaded).
    pub fn stay(ctx: &mut HostCtx, e: EntityId) -> f64 {
        body(ctx.world(), entity_of(e)).map_or(180.0, |(_, c)| f64::from(c.stay))
    }
    /// The creature was hurt by a `kind` of damage ("fire", "cut", "impact"), on a weak `point` ("" if not).
    pub fn wound(ctx: &mut HostCtx, e: EntityId, kind: String, point: String) {
        let Some(mut b) = ctx.world().get_mut::<Body>(entity_of(e)) else { return };
        *b.tags.entry(kind).or_insert(0) += 1;
        b.last_point = point;
    }
    /// Marks the creature with a tag (no wound): what parts that `need` it ask for.
    pub fn mark(ctx: &mut HostCtx, e: EntityId, tag: String) {
        let Some(mut b) = ctx.world().get_mut::<Body>(entity_of(e)) else { return };
        *b.tags.entry(tag).or_insert(0) += 1;
    }
    /// The creature fell: what each part is like is decided now.
    pub fn settle(ctx: &mut HostCtx, e: EntityId) {
        let e = entity_of(e);
        let world = ctx.world();
        let Some(carcass) = world.get::<Body>(e).and_then(|b| world.resource::<Assets<Carcass>>().get(&b.carcass)).cloned() else { return };
        if let Some(mut b) = world.get_mut::<Body>(e) {
            b.settle(&carcass);
        }
    }
    /// The creature is whole again (it came back): forget how it was hurt.
    pub fn reset(ctx: &mut HostCtx, e: EntityId) {
        if let Some(mut b) = ctx.world().get_mut::<Body>(entity_of(e)) {
            b.tags.clear();
            b.last_point.clear();
            b.states.clear();
            b.taken.clear();
        }
    }
    /// How many parts there are, and for part `i`: its id, the item it gives, the state it is in ("whole", "burnt"), the label
    /// ("Burnt Moss Boar hide"), where to cut on the body view (fractions), how long the cut takes and how wide its good moment is.
    pub fn part_count(ctx: &mut HostCtx, e: EntityId) -> i64 {
        body(ctx.world(), entity_of(e)).map_or(0, |(_, c)| c.parts.len() as i64)
    }
    pub fn part_id(ctx: &mut HostCtx, e: EntityId, i: i64) -> String {
        part(ctx, e, i, |_, _, p, _| p.id.clone())
    }
    pub fn part_item(ctx: &mut HostCtx, e: EntityId, i: i64) -> String {
        part(ctx, e, i, |_, _, p, _| p.item.clone())
    }
    pub fn part_state(ctx: &mut HostCtx, e: EntityId, i: i64) -> String {
        part(ctx, e, i, |b, _, _, i| b.states.get(i).cloned().unwrap_or_default())
    }
    pub fn part_label(ctx: &mut HostCtx, e: EntityId, i: i64) -> String {
        part(ctx, e, i, |b, c, p, i| b.states.get(i).map(|s| label(&c.state(s), p)).unwrap_or_default())
    }
    pub fn part_x(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.spot.0))
    }
    pub fn part_y(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.spot.1))
    }
    /// The half width and half height of the part on the body view (fractions), the force it takes best (0 to 1) and what the hand feels about it.
    pub fn part_rx(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.size.0))
    }
    pub fn part_ry(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.size.1))
    }
    pub fn part_touch(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.touch))
    }
    pub fn part_feel(ctx: &mut HostCtx, e: EntityId, i: i64) -> String {
        part(ctx, e, i, |_, _, p, _| p.feel.clone())
    }
    pub fn part_seconds(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.seconds))
    }
    pub fn part_sweet(ctx: &mut HostCtx, e: EntityId, i: i64) -> f64 {
        part(ctx, e, i, |_, _, p, _| f64::from(p.sweet))
    }
    /// Is the part taken, or gone for good?
    pub fn part_taken(ctx: &mut HostCtx, e: EntityId, i: i64) -> bool {
        part(ctx, e, i, |b, _, _, i| b.taken.get(i).copied().unwrap_or(true))
    }
    /// Is the part gone from the start (its state is worth nothing)?
    pub fn part_lost(ctx: &mut HostCtx, e: EntityId, i: i64) -> bool {
        part(ctx, e, i, |b, c, _, i| b.states.get(i).is_some_and(|s| c.state(s).worth <= 0.0))
    }
    /// How many parts are still on the body.
    pub fn left(ctx: &mut HostCtx, e: EntityId) -> i64 {
        body(ctx.world(), entity_of(e)).map_or(0, |(b, _)| b.taken.iter().filter(|t| !**t).count() as i64)
    }
    /// Cuts part `i`. `good` is whether the cut was made at the right moment. Returns the label of what came off, empty when nothing did.
    pub fn cut(ctx: &mut HostCtx, e: EntityId, i: i64, good: bool) -> String {
        let e = entity_of(e);
        let world = ctx.world();
        let Some(carcass) = world.get::<Body>(e).and_then(|b| world.resource::<Assets<Carcass>>().get(&b.carcass)).cloned() else { return String::new() };
        let Some(mut b) = world.get_mut::<Body>(e) else { return String::new() };
        b.cut(&carcass, i as usize, good)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.harvest: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(Api::module());
        app.init_asset::<Carcass>().init_asset_loader::<CarcassLoader>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `harvest` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.harvest (made by `cargo test` in crate/): the harvest module.\n{}", Api::module().goboi())
}
