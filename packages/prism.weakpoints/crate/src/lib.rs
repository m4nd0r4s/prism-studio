//! `prism.weakpoints`: a runtime package. What a creature is weak to is a data asset (`type: "Creature"`, section `anatomy`):
//! the weak points of its body (a side and an opening), what its nature fears or resists, and what a player learns about it
//! by playing. The game says what happened (`weakpoints::open(e, "head_low")` when the creature leaves its head open; a blow
//! asks `point_hit` and `nature_scale`); the package holds the openings, the knowledge and the numbers.
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use gobo::core::schema::Value;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Where an attacker has to stand, seen from the creature.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Any,
    Front,
    Flank,
    Back,
}

impl Side {
    /// `facing` and `to_attacker` are flat directions: where the creature looks, and where the attacker is.
    pub fn allows(self, facing: Vec3, to_attacker: Vec3) -> bool {
        let dot = facing.normalize_or_zero().dot(to_attacker.normalize_or_zero());
        match self {
            Side::Any => true,
            Side::Front => dot >= 0.35,
            Side::Back => dot <= -0.35,
            Side::Flank => dot.abs() < 0.5,
        }
    }
}

/// A place on the body that hurts more when it is open.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Point {
    pub id: String,
    pub name: String,
    pub side: Side,
    /// The opening that has to be on for the point to count.
    pub opening: String,
    /// Where it is, in metres from the creature: right, up, forward.
    pub at: (f32, f32, f32),
    /// Where it is on the picture of the creature (the portrait), as fractions of its width and height; `(0, 0)` when it is not marked there.
    pub drawn: (f32, f32),
    /// Not shown to a player who has not learned of it (see the knowledge steps that reveal `hidden`).
    pub hidden: bool,
    /// The point does not exist until blows of a kind make it: it opens (its `opening`) after `hits` blows of `kind` in a row.
    pub made_by: Option<MadeBy>,
}

/// Blows that crack open a point that was not there.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct MadeBy {
    /// The kind of damage ("impact").
    pub kind: String,
    /// How many in a row.
    pub hits: u32,
    /// Seconds allowed between one blow and the next.
    pub within: f32,
}

impl Default for MadeBy {
    fn default() -> Self {
        MadeBy { kind: String::new(), hits: 3, within: 2.0 }
    }
}

/// A moment when the creature is open. The creature's own script says when it starts (`open`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Opening {
    pub id: String,
    /// How long it stays open, unless the script says otherwise.
    pub seconds: f32,
    /// In words, what makes it happen (for people who write the data).
    pub after: String,
}

impl Default for Opening {
    fn default() -> Self {
        Opening { id: String::new(), seconds: 1.0, after: String::new() }
    }
}

/// What a kind of damage does to this creature.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Nature {
    pub kind: String,
    /// 1.5 is weak to it, 0.75 resists, 0 does not feel it.
    pub scale: f32,
    /// The small word shown with the number: "weak", "resists".
    pub word: String,
}

impl Default for Nature {
    fn default() -> Self {
        Nature { kind: String::new(), scale: 1.0, word: String::new() }
    }
}

/// What one more of the experience of a facet reveals.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Step {
    /// The count of the facet where this step is learned.
    pub at: u32,
    /// What it reveals: "side", "opening", "hidden", "bigger", or any name the game understands.
    pub reveals: String,
    pub text: String,
    /// When set, the earned critical hit of this creature becomes this much (best known wins).
    pub crit: f32,
}

/// A way of knowing a creature (body, nature, habit, interior, blows), growing with its own experience.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Facet {
    pub id: String,
    /// Short name for the notebook.
    pub name: String,
    pub steps: Vec<Step>,
}

#[derive(Asset, TypePath, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Anatomy {
    pub species: String,
    pub name: String,
    /// What a hit on an open point multiplies the damage by.
    pub earned: f32,
    pub points: Vec<Point>,
    pub openings: Vec<Opening>,
    pub nature: Vec<Nature>,
    pub facets: Vec<Facet>,
}

impl Default for Anatomy {
    fn default() -> Self {
        Anatomy { species: String::new(), name: String::new(), earned: 1.75, points: vec![], openings: vec![], nature: vec![], facets: vec![] }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Values {
    anatomy: Anatomy,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

/// Reads the text of a `.data.ron` of type `Creature`: its `anatomy` section.
pub fn read(text: &str) -> Result<Anatomy, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Creature" {
        return Err(format!("its type is `{}`, not `Creature`", file.r#type));
    }
    let anatomy = file.values.anatomy;
    if anatomy.species.is_empty() {
        return Err("a creature needs an `anatomy` section with a `species`".into());
    }
    for point in &anatomy.points {
        if !point.opening.is_empty() && !anatomy.openings.iter().any(|o| o.id == point.opening) {
            return Err(format!("point `{}` names the opening `{}`, which is not listed", point.id, point.opening));
        }
    }
    Ok(anatomy)
}

#[derive(Default, TypePath)]
struct AnatomyLoader;

impl AssetLoader for AnatomyLoader {
    type Asset = Anatomy;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Anatomy, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// On a creature: its anatomy and which openings are on now (id, seconds left).
#[derive(Component, Debug)]
pub struct Weak {
    pub anatomy: Handle<Anatomy>,
    pub open: Vec<(String, f32)>,
    /// The blows in a row so far: the kind, how many and the seconds left to land the next.
    pub chain: (String, u32, f32),
    /// Seconds of watching so far, towards the next bit of experience (see `weakpoints::watch`).
    pub watched: f32,
}

/// What the player has learned: the experience of each facet of each species, and the species as far as the game has met them.
#[derive(Resource, Default)]
pub struct Lore {
    counts: BTreeMap<String, u32>,
    species: BTreeMap<String, Anatomy>,
    /// Where the data of a species is (`<folder>/<species>.data.ron`), to bring back the species of a save that no creature of this session has met yet.
    pub folder: String,
}

fn key(species: &str, facet: &str) -> String {
    format!("{species}/{facet}")
}

impl Lore {
    pub fn count(&self, species: &str, facet: &str) -> u32 {
        self.counts.get(&key(species, facet)).copied().unwrap_or(0)
    }

    /// One more of experience. The step reached, when there is one.
    pub fn learn<'a>(&mut self, anatomy: &'a Anatomy, facet: &str) -> Option<&'a Step> {
        let count = self.counts.entry(key(&anatomy.species, facet)).or_insert(0);
        *count += 1;
        let now = *count;
        anatomy.facets.iter().find(|f| f.id == facet)?.steps.iter().find(|s| s.at == now)
    }

    /// The player used this kind of damage on the species: true the first time (the notebook now shows how the species takes it).
    pub fn try_kind(&mut self, species: &str, kind: &str) -> bool {
        let count = self.counts.entry(key(species, &format!("tried:{kind}"))).or_insert(0);
        *count += 1;
        *count == 1
    }

    /// What the player knows of how this species takes the kinds of damage tried on it: "fire weak".
    pub fn tried(&self, anatomy: &Anatomy) -> Vec<String> {
        let prefix = key(&anatomy.species, "tried:");
        self.counts
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .map(|kind| {
                let how = match anatomy.nature.iter().find(|n| n.kind == kind) {
                    Some(n) if n.scale <= 0.0 => "does not feel it",
                    Some(n) if n.scale > 1.0 => "weak",
                    Some(n) if n.scale < 1.0 => "resists",
                    _ => "normal",
                };
                format!("{kind} {how}")
            })
            .collect()
    }

    /// Does the player know what `reveals` names, in any facet?
    pub fn knows(&self, anatomy: &Anatomy, reveals: &str) -> bool {
        anatomy.facets.iter().any(|f| f.steps.iter().any(|s| s.reveals == reveals && self.count(&anatomy.species, &f.id) >= s.at))
    }

    /// The earned critical hit of this creature for this player.
    pub fn crit_scale(&self, anatomy: &Anatomy) -> f32 {
        let known = anatomy.facets.iter().flat_map(|f| f.steps.iter().filter(|s| s.crit > 0.0 && self.count(&anatomy.species, &f.id) >= s.at));
        known.map(|s| s.crit).fold(anatomy.earned, f32::max)
    }

    /// `species/facet=count;...`, to keep in a save.
    pub fn dump(&self) -> String {
        self.counts.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";")
    }

    pub fn restore(&mut self, text: &str) {
        self.counts = text.split(';').filter_map(|pair| pair.split_once('=')).filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?))).collect();
    }

    /// The `k`th facet with steps of the `i`th species.
    fn facet(&self, i: i64, k: i64) -> Option<(&Anatomy, &Facet)> {
        let anatomy = self.species.values().nth(usize::try_from(i).ok()?)?;
        let facet = anatomy.facets.iter().filter(|f| !f.steps.is_empty()).nth(usize::try_from(k).ok()?)?;
        Some((anatomy, facet))
    }

    /// The notebook page of a species: what is known of each facet. A facet with no experience yet is `???` with the progress to its first step;
    /// a facet with some shows only the steps reached and the progress to the next.
    pub fn page(&self, anatomy: &Anatomy) -> String {
        let mut lines = vec![];
        for facet in anatomy.facets.iter().filter(|f| !f.steps.is_empty()) {
            let count = self.count(&anatomy.species, &facet.id);
            let name = if facet.name.is_empty() { &facet.id } else { &facet.name };
            let known = facet.steps.iter().filter(|s| count >= s.at).count();
            if known == 0 {
                let first = facet.steps.iter().map(|s| s.at).min().unwrap_or(0);
                lines.push(format!("{name} ???  {count}/{first}"));
                continue;
            }
            lines.push(format!("{name} {known}/{}", facet.steps.len()));
            for step in facet.steps.iter().filter(|s| count >= s.at) {
                lines.push(format!("  {}", step.text));
            }
            if let Some(next) = facet.steps.iter().find(|s| count < s.at) {
                lines.push(format!("  ... {count}/{}", next.at));
            }
        }
        let tried = self.tried(anatomy);
        if !tried.is_empty() {
            lines.push(format!("Tried: {}", tried.join(", ")));
        }
        lines.join("\n")
    }
}

fn anatomy(world: &World, e: Entity) -> Option<(&Weak, &Anatomy)> {
    let weak = world.get::<Weak>(e)?;
    Some((weak, world.resource::<Assets<Anatomy>>().get(&weak.anatomy)?))
}

fn entity_of(id: EntityId) -> Entity {
    Entity::from_bits(id.0)
}

fn vec3(value: &Value) -> Vec3 {
    let number = |v: &Value| match v {
        Value::Float(x) => *x as f32,
        Value::Int(x) => *x as f32,
        _ => 0.0,
    };
    match value {
        Value::Vec(v) if v.len() >= 3 => Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32),
        Value::Struct(fields) if fields.len() >= 3 => Vec3::new(number(&fields[0].1), number(&fields[1].1), number(&fields[2].1)),
        _ => Vec3::ZERO,
    }
}

fn value(v: Vec3) -> Value {
    Value::Vec(vec![f64::from(v.x), f64::from(v.y), f64::from(v.z)])
}

/// Is a point ready: is its opening on (a point with no opening always is)?
fn ready(weak: &Weak, point: &Point) -> bool {
    point.opening.is_empty() || weak.open.iter().any(|(id, _)| *id == point.opening)
}

/// One more blow of `kind` in the chain (`kind`, count, seconds left for the next). True when it was the `hits`-th in a row: the chain starts over.
pub fn strike_chain(chain: &mut (String, u32, f32), kind: &str, hits: u32, within: f32) -> bool {
    let count = if chain.0 == kind && chain.2 > 0.0 { chain.1 + 1 } else { 1 };
    if count < hits {
        *chain = (kind.to_string(), count, within);
        return false;
    }
    *chain = (String::new(), 0, 0.0);
    true
}

/// The `weakpoints` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "weakpoints", ctx = HostCtx)]
impl Api {
    /// Gives a creature its anatomy (a `.data.ron` of type `Creature`).
    pub fn attach(ctx: &mut HostCtx, e: EntityId, path: String) {
        let handle = ctx.world().resource::<AssetServer>().load::<Anatomy>(path);
        if let Ok(mut owner) = ctx.world().get_entity_mut(entity_of(e)) {
            owner.insert(Weak { anatomy: handle, open: vec![], chain: (String::new(), 0, 0.0), watched: 0.0 });
        }
    }
    /// The name of the creature's species ("Moss Boar"), empty until its data has loaded.
    pub fn name(ctx: &mut HostCtx, e: EntityId) -> String {
        anatomy(ctx.world(), entity_of(e)).map(|(_, a)| a.name.clone()).unwrap_or_default()
    }
    /// The creature is open at `opening` for the time its data says.
    pub fn open(ctx: &mut HostCtx, e: EntityId, opening: String) {
        let seconds = anatomy(ctx.world(), entity_of(e)).and_then(|(_, a)| a.openings.iter().find(|o| o.id == opening)).map_or(1.0, |o| o.seconds);
        Self::open_for(ctx, e, opening, f64::from(seconds));
    }
    /// The creature is open at `opening` for this many seconds (renews it when it is on).
    pub fn open_for(ctx: &mut HostCtx, e: EntityId, opening: String, seconds: f64) {
        let Some(mut weak) = ctx.world().get_mut::<Weak>(entity_of(e)) else { return };
        weak.open.retain(|(id, _)| *id != opening);
        weak.open.push((opening, seconds as f32));
    }
    /// The opening is over.
    pub fn close(ctx: &mut HostCtx, e: EntityId, opening: String) {
        if let Some(mut weak) = ctx.world().get_mut::<Weak>(entity_of(e)) {
            weak.open.retain(|(id, _)| *id != opening);
        }
    }
    /// Closes every opening (the creature fell, or ran).
    pub fn close_all(ctx: &mut HostCtx, e: EntityId) {
        if let Some(mut weak) = ctx.world().get_mut::<Weak>(entity_of(e)) {
            weak.open.clear();
        }
    }
    /// Is this opening on?
    pub fn is_open(ctx: &mut HostCtx, e: EntityId, opening: String) -> bool {
        ctx.world().get::<Weak>(entity_of(e)).is_some_and(|w| w.open.iter().any(|(id, _)| *id == opening))
    }
    /// The point a blow from `to_attacker` lands on, when the creature looks along `facing` (flat directions): its id, or empty.
    #[gobo(values, sig = "(e: Entity, facing: Vec3, to_attacker: Vec3) -> string")]
    pub fn point_hit(ctx: &mut HostCtx, e: EntityId, facing: Value, to_attacker: Value) -> String {
        let (facing, from) = (vec3(&facing), vec3(&to_attacker));
        let Some((weak, a)) = anatomy(ctx.world(), entity_of(e)) else { return String::new() };
        a.points.iter().find(|p| ready(weak, p) && p.side.allows(facing, from)).map(|p| p.id.clone()).unwrap_or_default()
    }
    /// A blow of `kind` from `to_attacker`: when blows of the kind a point is made by come in a row, the point opens. Its opening, or empty.
    #[gobo(values, sig = "(e: Entity, kind: string, facing: Vec3, to_attacker: Vec3) -> string")]
    pub fn chain(ctx: &mut HostCtx, e: EntityId, kind: String, facing: Value, to_attacker: Value) -> String {
        let (facing, from) = (vec3(&facing), vec3(&to_attacker));
        let e = entity_of(e);
        let Some((_, a)) = anatomy(ctx.world(), e) else { return String::new() };
        let made = a.points.iter().find_map(|p| p.made_by.as_ref().filter(|m| m.kind == kind && p.side.allows(facing, from)).map(|m| (p.opening.clone(), m.hits, m.within)));
        let Some(mut weak) = ctx.world().get_mut::<Weak>(e) else { return String::new() };
        let Some((opening, hits, within)) = made else {
            weak.chain = (String::new(), 0, 0.0);
            return String::new();
        };
        if !strike_chain(&mut weak.chain, &kind, hits, within) {
            return String::new();
        }
        Self::open(ctx, gobo::EntityId(e.to_bits()), opening.clone());
        opening
    }
    /// The name of a point.
    pub fn point_name(ctx: &mut HostCtx, e: EntityId, point: String) -> String {
        anatomy(ctx.world(), entity_of(e)).and_then(|(_, a)| a.points.iter().find(|p| p.id == point)).map(|p| p.name.clone()).unwrap_or_default()
    }
    /// Where a point is in the world.
    #[gobo(sig = "(e: Entity, point: string) -> Vec3")]
    pub fn point_at(ctx: &mut HostCtx, e: EntityId, point: String) -> Value {
        let e = entity_of(e);
        let world = ctx.world();
        let Some(at) = anatomy(world, e).and_then(|(_, a)| a.points.iter().find(|p| p.id == point)).map(|p| Vec3::new(p.at.0, p.at.1, p.at.2)) else { return value(Vec3::ZERO) };
        let Some(t) = world.get::<Transform>(e) else { return value(Vec3::ZERO) };
        value(t.transform_point(at))
    }
    /// How many points the creature has, and the id, whether it is ready now and whether it is secret, of each.
    pub fn point_count(ctx: &mut HostCtx, e: EntityId) -> i64 {
        anatomy(ctx.world(), entity_of(e)).map_or(0, |(_, a)| a.points.len() as i64)
    }
    pub fn point_id(ctx: &mut HostCtx, e: EntityId, i: i64) -> String {
        anatomy(ctx.world(), entity_of(e)).and_then(|(_, a)| a.points.get(i as usize)).map(|p| p.id.clone()).unwrap_or_default()
    }
    pub fn point_ready(ctx: &mut HostCtx, e: EntityId, i: i64) -> bool {
        anatomy(ctx.world(), entity_of(e)).and_then(|(w, a)| a.points.get(i as usize).map(|p| ready(w, p))).unwrap_or(false)
    }
    pub fn point_hidden(ctx: &mut HostCtx, e: EntityId, i: i64) -> bool {
        anatomy(ctx.world(), entity_of(e)).and_then(|(_, a)| a.points.get(i as usize)).is_some_and(|p| p.hidden)
    }
    /// What `kind` of damage ("fire", "impact") does to this creature: a factor, 1 when its nature does not care.
    pub fn nature_scale(ctx: &mut HostCtx, e: EntityId, kind: String) -> f64 {
        anatomy(ctx.world(), entity_of(e)).and_then(|(_, a)| a.nature.iter().find(|n| n.kind == kind)).map_or(1.0, |n| f64::from(n.scale))
    }
    /// The small word to show with the number: "weak", "resists", or empty.
    pub fn nature_word(ctx: &mut HostCtx, e: EntityId, kind: String) -> String {
        anatomy(ctx.world(), entity_of(e)).and_then(|(_, a)| a.nature.iter().find(|n| n.kind == kind)).map(|n| n.word.clone()).unwrap_or_default()
    }
    /// What a hit on an open point multiplies the damage by, for what the player knows of this creature.
    pub fn crit_scale(ctx: &mut HostCtx, e: EntityId) -> f64 {
        let world = ctx.world();
        let Some((_, a)) = anatomy(world, entity_of(e)) else { return 1.0 };
        f64::from(world.resource::<Lore>().crit_scale(a))
    }
    /// One more of experience in a facet of this creature ("body": a critical hit). The text of the step reached, or empty.
    pub fn learn(ctx: &mut HostCtx, e: EntityId, facet: String) -> String {
        ctx.world().resource_scope(|world, mut lore: Mut<Lore>| {
            let Some((_, a)) = anatomy(world, entity_of(e)) else { return String::new() };
            lore.learn(a, &facet).map(|s| s.text.clone()).unwrap_or_default()
        })
    }
    /// How much experience the player has in a facet of this creature.
    pub fn experience(ctx: &mut HostCtx, e: EntityId, facet: String) -> i64 {
        let world = ctx.world();
        anatomy(world, entity_of(e)).map_or(0, |(_, a)| i64::from(world.resource::<Lore>().count(&a.species, &facet)))
    }
    /// The player used this kind of damage on the creature. The word its nature gives it ("weak", "resists", "normal") the first time, empty after.
    pub fn try_kind(ctx: &mut HostCtx, e: EntityId, kind: String) -> String {
        let world = ctx.world();
        let Some((_, a)) = anatomy(world, entity_of(e)) else { return String::new() };
        let (species, how) = (a.species.clone(), a.nature.iter().find(|n| n.kind == kind).map(|n| if n.scale > 1.0 { "weak" } else if n.scale <= 0.0 { "does not feel it" } else if n.scale < 1.0 { "resists" } else { "normal" }));
        let first = world.resource_mut::<Lore>().try_kind(&species, &kind);
        if first { how.unwrap_or("normal").to_string() } else { String::new() }
    }
    /// The creature was watched for `dt` seconds (unnoticed, followed...): every `every` seconds is one more of experience in the facet. The text of the step reached, or empty.
    pub fn watch(ctx: &mut HostCtx, e: EntityId, facet: String, dt: f64, every: f64) -> String {
        let entity = entity_of(e);
        let Some(mut weak) = ctx.world().get_mut::<Weak>(entity) else { return String::new() };
        weak.watched += dt as f32;
        if f64::from(weak.watched) < every {
            return String::new();
        }
        weak.watched = 0.0;
        Self::learn(ctx, e, facet)
    }
    /// A blow of `kind` was used on the creature. When its nature has something to say about that kind (weak, resists, does not feel it) it is one more of experience in `nature`: the text of the step reached, or empty.
    pub fn felt(ctx: &mut HostCtx, e: EntityId, kind: String) -> String {
        let cares = anatomy(ctx.world(), entity_of(e)).is_some_and(|(_, a)| a.nature.iter().any(|n| n.kind == kind));
        if cares { Self::learn(ctx, e, "nature".to_string()) } else { String::new() }
    }
    /// Does the player know what `reveals` names ("side", "opening", "hidden") of this creature?
    pub fn knows(ctx: &mut HostCtx, e: EntityId, reveals: String) -> bool {
        let world = ctx.world();
        anatomy(world, entity_of(e)).is_some_and(|(_, a)| world.resource::<Lore>().knows(a, &reveals))
    }
    /// The species met so far, and a notebook page for each.
    pub fn species_count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Lore>().species.len() as i64
    }
    pub fn species_name(ctx: &mut HostCtx, i: i64) -> String {
        ctx.world().resource::<Lore>().species.values().nth(i as usize).map(|a| a.name.clone()).unwrap_or_default()
    }
    pub fn species_page(ctx: &mut HostCtx, i: i64) -> String {
        let lore = ctx.world().resource::<Lore>();
        lore.species.values().nth(i as usize).map(|a| lore.page(a)).unwrap_or_default()
    }
    /// The id of the species met ("moss_boar"): the name of its files.
    pub fn species_id(ctx: &mut HostCtx, i: i64) -> String {
        ctx.world().resource::<Lore>().species.keys().nth(i as usize).cloned().unwrap_or_default()
    }
    /// How many facets (with steps to learn) the species has, and for facet `k` its name, how many of its steps are known, how many there are, and the notes learned (one a line).
    pub fn facet_count(ctx: &mut HostCtx, i: i64) -> i64 {
        let lore = ctx.world().resource::<Lore>();
        lore.species.values().nth(i as usize).map_or(0, |a| a.facets.iter().filter(|f| !f.steps.is_empty()).count() as i64)
    }
    pub fn facet_name(ctx: &mut HostCtx, i: i64, k: i64) -> String {
        let lore = ctx.world().resource::<Lore>();
        lore.facet(i, k).map(|(_, f)| if f.name.is_empty() { f.id.clone() } else { f.name.clone() }).unwrap_or_default()
    }
    pub fn facet_known(ctx: &mut HostCtx, i: i64, k: i64) -> i64 {
        let lore = ctx.world().resource::<Lore>();
        lore.facet(i, k).map_or(0, |(a, f)| f.steps.iter().filter(|s| lore.count(&a.species, &f.id) >= s.at).count() as i64)
    }
    pub fn facet_total(ctx: &mut HostCtx, i: i64, k: i64) -> i64 {
        let lore = ctx.world().resource::<Lore>();
        lore.facet(i, k).map_or(0, |(_, f)| f.steps.len() as i64)
    }
    pub fn facet_notes(ctx: &mut HostCtx, i: i64, k: i64) -> String {
        let lore = ctx.world().resource::<Lore>();
        lore.facet(i, k).map(|(a, f)| f.steps.iter().filter(|s| lore.count(&a.species, &f.id) >= s.at).map(|s| s.text.clone()).collect::<Vec<_>>().join("\n")).unwrap_or_default()
    }
    /// What the player tried on the species: "fire weak, impact normal" (empty when nothing).
    /// How many weak points the species has, and which the player may see: all that are not hidden, and the hidden ones once learned of.
    pub fn species_point_count(ctx: &mut HostCtx, i: i64) -> i64 {
        ctx.world().resource::<Lore>().species.values().nth(i as usize).map(|a| a.points.len() as i64).unwrap_or(0)
    }
    pub fn species_point_name(ctx: &mut HostCtx, i: i64, k: i64) -> String {
        ctx.world().resource::<Lore>().species.values().nth(i as usize).and_then(|a| a.points.get(k as usize)).map(|p| p.name.clone()).unwrap_or_default()
    }
    /// Does the player know this point: the "side" step for the ones in plain sight, the "hidden" step for the others.
    pub fn species_point_known(ctx: &mut HostCtx, i: i64, k: i64) -> bool {
        let lore = ctx.world().resource::<Lore>();
        let Some(a) = lore.species.values().nth(i as usize) else { return false };
        let Some(p) = a.points.get(k as usize) else { return false };
        lore.knows(a, if p.hidden { "hidden" } else { "side" })
    }
    /// Where the point is on the portrait, as a fraction of its width (`x`) and height (`y`); 0 when it is not marked there.
    pub fn species_point_x(ctx: &mut HostCtx, i: i64, k: i64) -> f64 {
        ctx.world().resource::<Lore>().species.values().nth(i as usize).and_then(|a| a.points.get(k as usize)).map(|p| p.drawn.0 as f64).unwrap_or(0.0)
    }
    pub fn species_point_y(ctx: &mut HostCtx, i: i64, k: i64) -> f64 {
        ctx.world().resource::<Lore>().species.values().nth(i as usize).and_then(|a| a.points.get(k as usize)).map(|p| p.drawn.1 as f64).unwrap_or(0.0)
    }
    pub fn species_tried(ctx: &mut HostCtx, i: i64) -> String {
        let lore = ctx.world().resource::<Lore>();
        lore.species.values().nth(i as usize).map(|a| lore.tried(a).join(", ")).unwrap_or_default()
    }
    /// What the player knows, as text to keep in a save, and the way back.
    pub fn dump_lore(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Lore>().dump()
    }
    pub fn restore_lore(ctx: &mut HostCtx, text: String) {
        ctx.world().resource_mut::<Lore>().restore(&text);
    }
}

fn tick(time: Res<Time>, mut creatures: Query<&mut Weak>) {
    let dt = time.delta_secs();
    for mut weak in &mut creatures {
        weak.chain.2 -= dt;
        if weak.open.is_empty() {
            continue;
        }
        weak.open.retain_mut(|(_, left)| {
            *left -= dt;
            *left > 0.0
        });
    }
}

/// Lets the notebook know a species as soon as its data has loaded.
fn meet(assets: Res<Assets<Anatomy>>, creatures: Query<&Weak, Added<Weak>>, mut lore: ResMut<Lore>, mut waiting: Local<Vec<Handle<Anatomy>>>) {
    waiting.extend(creatures.iter().map(|w| w.anatomy.clone()));
    waiting.retain(|handle| match assets.get(handle) {
        Some(a) => {
            lore.species.insert(a.species.clone(), a.clone());
            false
        }
        None => true,
    });
}

/// A save brings back what the player learned, but a species is known only once its data has loaded: asks for the data of every species in the lore that is not known yet.
fn recall(assets: Res<Assets<Anatomy>>, server: Res<AssetServer>, mut lore: ResMut<Lore>, mut waiting: Local<Vec<Handle<Anatomy>>>, mut asked: Local<std::collections::BTreeSet<String>>) {
    if lore.is_changed() && !lore.folder.is_empty() {
        let missing: Vec<String> = lore.counts.keys().filter_map(|k| k.split_once('/')).map(|(species, _)| species.to_string()).filter(|s| !lore.species.contains_key(s) && !asked.contains(s)).collect();
        for species in missing {
            waiting.push(server.load(format!("{}/{species}.data.ron", lore.folder)));
            asked.insert(species);
        }
    }
    let ready: Vec<Anatomy> = waiting.iter().filter_map(|h| assets.get(h).cloned()).collect();
    if !ready.is_empty() {
        waiting.retain(|h| assets.get(h).is_none());
        for a in ready {
            lore.species.entry(a.species.clone()).or_insert(a);
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.weakpoints: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(Api::module());
        app.init_asset::<Anatomy>().init_asset_loader::<AnatomyLoader>().insert_resource(Lore { folder: "data/creatures".into(), ..default() }).add_systems(Update, (tick, meet, recall));
    }
}

/// The text of `scripts/host.goboi`: the interface of `weakpoints` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.weakpoints (made by `cargo test` in crate/): the weakpoints module.\n{}", Api::module().goboi())
}
