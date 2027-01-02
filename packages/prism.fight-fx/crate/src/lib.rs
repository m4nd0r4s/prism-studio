//! `prism.fight-fx`: a runtime package. What a fight looks like: particles of forty-nine kinds of `Burst` (hits, slashes, sparks, bones, curses, wards, coins, drops, stars…), drawings of light (`Shine`:
//! a ring, a wave, a sigil, a dome, a pillar, rays) on the ground or round a body, a flash of light, warnings drawn on the ground, a body that blinks white or is washed with a colour, a shaken screen
//! and the short stop of a hit. Scripts ask through the Gobo module `effects`.
//!
//! The package knows nothing of a game: where it needs something of the game it asks for it as a resource,
//! * [`FightSurfaces`]: the material to copy for a body that blinks or is washed (it has the parameters `flash`, a float, and `wash`, a vec4: colour and strength), and the one that carries the warnings
//!   on the ground (`enemy_at`, `enemy_shape`, `mine_at`, `mine_shape`, both vec4/vec3 as in [`Warning`]);
//! * [`FightView`]: where the camera's right is (the chevron of `Burst::Name` faces the screen);
//! * [`Shake`]: how many metres the screen is shaken; the game's camera reads it and takes it (`Shake::take`).
//!
//! From Rust, `ResMut<Fx>` offers a burst by its name (`Fx::burst_named`) or its number (`Fx::burst`).
//! The particle shader is `vfx/fight.wesl` of the package (installed at `assets/packages/prism_fight_fx/vfx/fight.wesl`); `NAMES` and `COUNTS` are in the order of the kinds there.
mod marks;
mod recipes;
mod shapes;

pub use recipes::{Layer, Recipe, Recipes, SHINES};

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use bevy_prism::asset::DynamicSurfaceMaterial;
use bevy_prism::prelude::*;
use gobo::core::schema::Value;

const TYPES: &str = r#"
/// A burst of particles.
@module("effects") enum Burst { Hit, Slash, Dust, Spores, Moss, Spark, Blaze, Ultimate, Bones, Curse, Ward, Pact, Impact, Ember, Mark, Crit, Plate, Drift, Shout, Cage, Shards, Counter, Name, Brand, Inflow, Fingers, Whisper, Rotting, Tether, Shade, Coins, Riseup, Crescent, Sand, Gust, Iron, Siphon, Streak, Bubbles, Drops, Stars, Mire, Weak, Mote, Bolt, Rim, Swirl, Scatter, Gather }
/// A shape of light: on the ground (a ring, a wave that spreads, a sigil, rays), around a body (a dome) or standing up (a pillar).
@module("effects") enum Shine { Ring, Wave, Sigil, Dome, Pillar, Rays }
/// Who a warning on the ground belongs to.
@module("effects") enum Side { Enemy, Mine }
"#;

/// Particles of each `Burst`, for an amount of 1.
pub const COUNTS: [f32; 49] = [
    22.0, 34.0, 26.0, 40.0, 30.0, 46.0, 150.0, 520.0, 90.0, 60.0, 220.0, 260.0, 26.0, 14.0, 1.0, 70.0, 110.0, 24.0, 108.0, 100.0, 70.0, 90.0, 40.0, 90.0, 70.0, 120.0, 36.0, 40.0, 6.0, 120.0, 100.0, 90.0, 140.0, 110.0, 70.0, 160.0, 80.0, 24.0, 12.0, 8.0, 3.0, 8.0, 6.0, 14.0, 34.0, 16.0, 18.0, 22.0, 22.0,
];

/// The names of the kinds of `Burst`, in the order of the shader.
pub const NAMES: [&str; 49] = [
    "Hit", "Slash", "Dust", "Spores", "Moss", "Spark", "Blaze", "Ultimate", "Bones", "Curse", "Ward", "Pact", "Impact", "Ember", "Mark", "Crit", "Plate", "Drift", "Shout", "Cage", "Shards", "Counter", "Name", "Brand", "Inflow", "Fingers",
    "Whisper", "Rotting", "Tether", "Shade", "Coins", "Riseup", "Crescent", "Sand", "Gust", "Iron", "Siphon", "Streak", "Bubbles", "Drops", "Stars", "Mire", "Weak", "Mote", "Bolt", "Rim", "Swirl", "Scatter", "Gather",
];

const MARKS: [&str; 6] = ["Ring", "Wave", "Sigil", "Dome", "Pillar", "Rays"];

/// The kind of `Burst::Ember`, for a game that makes embers from Rust.
pub const EMBER: u32 = 13;

/// The kind of `Burst::Name`, whose `towards` is replaced by where the camera's right is, so the chevron faces the screen.
const NAME: u32 = 22;

/// The first of the kinds that are tinted by a script.
const TINTED: u32 = 43;

/// A particle of a fight: the usual fields, a turn, and `frame`, the shape in the atlas (`SHAPES`) it is drawn as.
#[derive(ParticleLayout, Clone, Copy)]
pub struct FightPoint {
    #[particle(position)]
    pub pos: Vec3,
    #[particle(velocity)]
    pub vel: Vec3,
    #[particle(age)]
    pub age: f32,
    #[particle(lifetime)]
    pub life: f32,
    #[particle(size)]
    pub size: f32,
    #[particle(color)]
    pub color: Vec4,
    #[particle(rotation)]
    pub turn: f32,
    #[particle(frame)]
    pub frame: f32,
    pub custom: Vec4,
}

#[derive(ParticleModule, Asset, TypePath, Clone)]
#[particles(layout = FightPoint, shader = "packages/prism_fight_fx/vfx/fight.wesl", capacity = 8192, name = "fight_fx")]
pub struct FightFx {
    #[param]
    pub gravity: f32,
}

static FIGHT: EmitterType = EmitterType::new("prism_fight_fx");

struct Spray {
    burst: u32,
    at: Vec3,
    towards: Vec3,
    amount: f32,
    /// The kinds that carry the colour of an Hour (`TINTED` and after): its size in metres, its picture (0 to 3) and its colour.
    tint: Option<(f32, u32, Vec3)>,
    /// Drawn for a small scene (the forge's stage): a tenth of the size, slower.
    small: bool,
}

/// A shape on the ground that fills up until the blow comes.
#[derive(Clone, Copy, Default)]
pub struct Warning {
    pub at: Vec3,
    pub heading: f32,
    /// radius of a circle, or length of a lane
    pub reach: f32,
    /// half of the width of a lane; 0 for a circle
    pub half_width: f32,
    pub seconds: f32,
    pub age: f32,
}

impl Warning {
    /// The unit direction along the ground that leaves the shape by the shortest road from `point` (with `margin` metres to spare); zero when `point` is outside it.
    pub fn escape(&self, point: Vec3, margin: f32) -> Vec3 {
        let r = Vec2::new(point.x - self.at.x, point.z - self.at.z);
        if self.half_width <= 0.0 {
            // a circle
            if r.length() >= self.reach + margin {
                return Vec3::ZERO;
            }
            let way = if r.length() < 0.01 { Vec2::X } else { r.normalize() };
            return Vec3::new(way.x, 0.0, way.y);
        }
        // a lane: `along` is the distance from its start along the heading, `across` the distance from its middle line
        let along_way = Vec2::new(self.heading.sin(), self.heading.cos());
        let side_way = Vec2::new(along_way.y, -along_way.x);
        let (along, across) = (r.dot(along_way), r.dot(side_way));
        if along <= -margin || along >= self.reach + margin || across.abs() >= self.half_width + margin {
            return Vec3::ZERO;
        }
        let to_side = self.half_width + margin - across.abs();
        let sign = if across < 0.0 { -1.0 } else { 1.0 };
        let way = if to_side <= along + margin && to_side <= self.reach + margin - along { side_way * sign } else if along < self.reach * 0.5 { -along_way } else { along_way };
        Vec3::new(way.x, 0.0, way.y)
    }
}

/// When the last long hit-stop began (real seconds): a critical hit. For hands-free shots.
#[derive(Resource, Default)]
pub struct LongStop(pub Option<f32>);

/// The materials of the game that the package draws on (see the top of the crate). Until they are set, bodies do not blink or wash and the warnings are not drawn.
#[derive(Resource, Default)]
pub struct FightSurfaces {
    /// The material of the bodies (`flash`, `wash`): a body that blinks or is washed wears a copy of it.
    pub body: Option<Handle<DynamicSurfaceMaterial>>,
    /// The material of the ground (`enemy_at`, `enemy_shape`, `mine_at`, `mine_shape`).
    pub ground: Option<Handle<DynamicSurfaceMaterial>>,
}

/// Where the camera looks from: its right, on the ground.
#[derive(Resource)]
pub struct FightView {
    pub right: Vec3,
}

impl Default for FightView {
    fn default() -> Self {
        FightView { right: Vec3::X }
    }
}

/// How many metres the screen is shaken (the largest of what was asked since the camera last took it).
#[derive(Resource, Default)]
pub struct Shake(pub f32);

impl Shake {
    /// What was asked, for the camera to shake by; it starts again from nothing.
    pub fn take(&mut self) -> f32 {
        std::mem::take(&mut self.0)
    }
}

/// The systems of the package, to order a system of the game before or after them.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FightFxSet;

/// What a body's owner asked of the effects on it, for a game that shows that body to others (see [`Fx::journal`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Played {
    Recipe { id: String, body: Option<Entity>, at: Vec3, towards: Vec3, scale: f32, seconds: f32 },
    Wash { body: Entity, colour: Vec3, seconds: f32 },
    Blink { body: Entity, seconds: f32 },
}

/// What was asked of the effects and is not yet in the world.
#[derive(Resource, Default)]
pub struct Fx {
    /// When on, the recipes, washes and blinks asked for by scripts are also kept here, for the game to take and tell others.
    pub journal: Option<Vec<Played>>,
    sprays: Vec<Spray>,
    warnings: [Warning; 2],
    /// real seconds the game still crawls
    stop: f32,
    flashes: Vec<(Vec3, f32)>,
    /// white blinks over a body that was hit: where, and for how long
    whites: Vec<(Entity, f32)>,
    /// bodies washed with the colour of what afflicts them (poison green, blood red…): the colour and for how long
    washes: Vec<(Entity, Vec3, f32)>,
    marks: Vec<NewMark>,
}

impl Fx {
    /// Washes a body with a colour, from Rust (what a script's `effects::wash` does).
    pub fn wash_body(&mut self, body: Entity, colour: Vec3, seconds: f32) {
        self.washes.push((body, colour, seconds));
    }

    /// A white blink on a body, from Rust.
    pub fn blink_body(&mut self, body: Entity, seconds: f32) {
        self.whites.push((body, seconds));
    }

    /// A burst by its name, from Rust (the forge's sparks, steam and embers).
    pub fn burst_named(&mut self, name: &str, at: Vec3, towards: Vec3, amount: f32, small: bool) {
        if let Some(burst) = NAMES.iter().position(|n| *n == name) {
            self.burst(burst as u32, at, towards, amount, small);
        }
    }

    /// A burst by its number (`EMBER`…, the order of `NAMES`), from Rust. A number beyond the kinds is ignored.
    pub fn burst(&mut self, burst: u32, at: Vec3, towards: Vec3, amount: f32, small: bool) {
        if (burst as usize) < NAMES.len() {
            self.sprays.push(Spray { burst, at, towards, amount, tint: None, small });
        }
    }

    /// How many bursts wait for the next frame.
    pub fn queued(&self) -> usize {
        self.sprays.len()
    }
}

/// A shape of light asked for by a script and not yet in the world.
pub(crate) struct NewMark {
    kind: u32,
    at: Vec3,
    body: Option<Entity>,
    radius: f32,
    seconds: f32,
    colour: Vec3,
}

pub fn vec3(value: &Value) -> Vec3 {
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

fn out(v: Vec3) -> Value {
    Value::Vec(v.to_array().map(f64::from).to_vec())
}

/// The number of an enum argument among `names`.
pub fn index(value: &Value, names: &[&str]) -> usize {
    match value {
        Value::Enum { variant, .. } => names.iter().position(|n| n == variant).unwrap_or(0),
        Value::Int(i) => (*i).clamp(0, names.len() as i64 - 1) as usize,
        _ => 0,
    }
}

pub struct EffectsApi;

#[gobo::module(name = "effects", ctx = HostCtx)]
impl EffectsApi {
    /// Particles at a point. `towards` is where they fly (zero: everywhere) and `amount` 1 is the usual size.
    #[gobo(values, sig = "(burst: Burst, at: Vec3, towards: Vec3, amount: float)")]
    pub fn burst(ctx: &mut HostCtx, burst: Value, at: Value, towards: Value, amount: f64) {
        let burst = index(&burst, &NAMES) as u32;
        let spray = Spray { burst, at: vec3(&at), towards: vec3(&towards), amount: amount as f32, tint: None, small: false };
        let mut fx = ctx.world().resource_mut::<Fx>();
        if (5..=7).contains(&burst) {
            fx.flashes.push((spray.at, [1.0, 3.0, 8.0][burst as usize - 5]));
        }
        fx.sprays.push(spray);
    }
    /// A row of bursts from `from` to `to`, one every half metre (a trail, a cord between two bodies). `towards` of each is the way from `from` to `to`.
    #[gobo(values, sig = "(burst: Burst, from: Vec3, to: Vec3, amount: float)")]
    pub fn line(ctx: &mut HostCtx, burst: Value, from: Value, to: Value, amount: f64) {
        let burst = index(&burst, &NAMES) as u32;
        let (from, to) = (vec3(&from), vec3(&to));
        let way = (to - from).normalize_or_zero();
        let points = ((to - from).length() / 0.5).ceil().clamp(1.0, 40.0) as u32;
        let mut fx = ctx.world().resource_mut::<Fx>();
        for i in 0..=points {
            let at = from.lerp(to, i as f32 / points as f32);
            fx.sprays.push(Spray { burst, at, towards: way, amount: amount as f32, tint: None, small: false });
        }
    }
    /// Particles of the colour of an Hour: `Mote` (rising from a disc of `size` metres), `Bolt` (flying `size` metres towards `towards`), `Rim` (the edge of a ring of that radius),
    /// `Swirl`, `Scatter` and `Gather` (spinning, going out, coming in, within `size`). `picture` is 0 spark, 1 flame, 2 drop, 3 wisp; `amount` 1 is the usual number.
    #[gobo(values, sig = "(burst: Burst, at: Vec3, towards: Vec3, colour: Vec3, size: float, picture: int, amount: float)")]
    pub fn conjure(ctx: &mut HostCtx, burst: Value, at: Value, towards: Value, colour: Value, size: f64, picture: i64, amount: f64) {
        let burst = (index(&burst, &NAMES) as u32).max(TINTED);
        let spray = Spray { burst, at: vec3(&at), towards: vec3(&towards), amount: amount as f32, tint: Some((size as f32, picture.clamp(0, 3) as u32, vec3(&colour))), small: false };
        ctx.world().resource_mut::<Fx>().sprays.push(spray);
    }
    /// A shape of light at a point, as wide as `radius`, that lasts `seconds`. `colour` is red green blue from 0 to 1.
    #[gobo(values, sig = "(mark: Shine, at: Vec3, radius: float, seconds: float, colour: Vec3)")]
    pub fn mark(ctx: &mut HostCtx, mark: Value, at: Value, radius: f64, seconds: f64, colour: Value) {
        let kind = index(&mark, &MARKS) as u32;
        ctx.world().resource_mut::<Fx>().marks.push(NewMark { kind, at: vec3(&at), body: None, radius: radius as f32, seconds: seconds as f32, colour: vec3(&colour) });
    }
    /// The same, but on a body: it follows it (at its feet) until it ends.
    #[gobo(values, sig = "(mark: Shine, body: Entity, radius: float, seconds: float, colour: Vec3)")]
    pub fn mark_on(ctx: &mut HostCtx, mark: Value, body: gobo::EntityId, radius: f64, seconds: f64, colour: Value) {
        let kind = index(&mark, &MARKS) as u32;
        ctx.world().resource_mut::<Fx>().marks.push(NewMark { kind, at: Vec3::ZERO, body: Some(Entity::from_bits(body.0)), radius: radius as f32, seconds: seconds as f32, colour: vec3(&colour) });
    }
    /// A circle on the ground that fills up in `seconds`. One of each side at a time.
    #[gobo(values, sig = "(side: Side, at: Vec3, radius: float, seconds: float)")]
    pub fn warn_circle(ctx: &mut HostCtx, side: Value, at: Value, radius: f64, seconds: f64) {
        let warning = Warning { at: vec3(&at), reach: radius as f32, seconds: seconds as f32, ..default() };
        ctx.world().resource_mut::<Fx>().warnings[index(&side, &["Enemy", "Mine"])] = warning;
    }
    /// A lane on the ground from `at` towards `heading` (radians, 0 is +z), that fills up in `seconds`.
    #[gobo(values, sig = "(side: Side, at: Vec3, heading: float, length: float, width: float, seconds: float)")]
    pub fn warn_lane(ctx: &mut HostCtx, side: Value, at: Value, heading: f64, length: f64, width: f64, seconds: f64) {
        let warning = Warning { at: vec3(&at), heading: heading as f32, reach: length as f32, half_width: width as f32 * 0.5, seconds: seconds as f32, age: 0.0 };
        ctx.world().resource_mut::<Fx>().warnings[index(&side, &["Enemy", "Mine"])] = warning;
    }
    /// Takes the warning of a side off the ground.
    #[gobo(values, sig = "(side: Side)")]
    pub fn clear_warning(ctx: &mut HostCtx, side: Value) {
        ctx.world().resource_mut::<Fx>().warnings[index(&side, &["Enemy", "Mine"])] = Warning::default();
    }
    /// Seconds until the warning of a side lands: 0 when there is none on the ground (a bot that dodges reads it).
    #[gobo(values, sig = "(side: Side) -> float")]
    pub fn warning_left(ctx: &mut HostCtx, side: Value) -> f64 {
        let w = ctx.world().resource::<Fx>().warnings[index(&side, &["Enemy", "Mine"])];
        if w.seconds > 0.0 { (w.seconds - w.age).max(0.0) as f64 } else { 0.0 }
    }
    /// The way (a unit direction along the ground) that leaves the warning of a side by the shortest road from `point`, with `margin` metres to spare:
    /// zero when `point` is outside it (margin included) or no warning is up.
    #[gobo(values, sig = "(side: Side, point: Vec3, margin: float) -> Vec3")]
    pub fn warning_escape(ctx: &mut HostCtx, side: Value, point: Value, margin: f64) -> Value {
        let w = ctx.world().resource::<Fx>().warnings[index(&side, &["Enemy", "Mine"])];
        let way = if w.seconds > 0.0 { w.escape(vec3(&point), margin as f32) } else { Vec3::ZERO };
        out(way)
    }
    /// Shakes the screen by about this many metres, fading at once.
    pub fn shake(ctx: &mut HostCtx, metres: f64) {
        let mut shake = ctx.world().resource_mut::<Shake>();
        shake.0 = shake.0.max(metres as f32);
    }
    /// A white blink on a body (an entity with the material of the people), lasting this many seconds.
    pub fn blink(ctx: &mut HostCtx, body: gobo::EntityId, seconds: f64) {
        let mut fx = ctx.world().resource_mut::<Fx>();
        if let Some(journal) = &mut fx.journal {
            journal.push(Played::Blink { body: Entity::from_bits(body.0), seconds: seconds as f32 });
        }
        fx.whites.push((Entity::from_bits(body.0), seconds as f32));
    }
    /// Washes a body with a colour (it pulses a little) for this many seconds: the sign of poison, a bleed, a stun. Ask again to keep it.
    #[gobo(values, sig = "(body: Entity, colour: Vec3, seconds: float)")]
    pub fn wash(ctx: &mut HostCtx, body: gobo::EntityId, colour: Value, seconds: f64) {
        let mut fx = ctx.world().resource_mut::<Fx>();
        if let Some(journal) = &mut fx.journal {
            journal.push(Played::Wash { body: Entity::from_bits(body.0), colour: vec3(&colour), seconds: seconds as f32 });
        }
        fx.washes.push((Entity::from_bits(body.0), vec3(&colour), seconds as f32));
    }
    /// Plays a recipe of the game's data (`Recipes`, see `recipes.rs`) at a point: `towards` is the way it faces (a direction, or the far end of a cord), `scale` multiplies its sizes and `seconds` is how long
    /// its layers that last do (a stance, a status). Nothing happens, and a line is written, when there is no such recipe.
    #[gobo(values, sig = "(id: string, at: Vec3, towards: Vec3, scale: float, seconds: float)")]
    pub fn recipe(ctx: &mut HostCtx, id: String, at: Value, towards: Value, scale: f64, seconds: f64) {
        play(ctx, &id, vec3(&at), vec3(&towards), None, scale as f32, seconds as f32);
    }
    /// The same, on a body: its drawings of light follow it (at its feet) and a layer can wash or blink it.
    #[gobo(values, sig = "(id: string, body: Entity, at: Vec3, towards: Vec3, scale: float, seconds: float)")]
    pub fn recipe_on(ctx: &mut HostCtx, id: String, body: gobo::EntityId, at: Value, towards: Value, scale: f64, seconds: f64) {
        play(ctx, &id, vec3(&at), vec3(&towards), Some(Entity::from_bits(body.0)), scale as f32, seconds as f32);
    }
    /// Is there a recipe of this id?
    pub fn has_recipe(ctx: &mut HostCtx, id: String) -> bool {
        ctx.world().resource::<Recipes>().get(&id).is_some()
    }
    /// The game almost stops for a moment, so that a blow is felt.
    pub fn hit_stop(ctx: &mut HostCtx, seconds: f64) {
        if seconds >= 0.12 {
            let now = ctx.world().resource::<Time<Real>>().elapsed_secs();
            ctx.world().resource_mut::<LongStop>().0 = Some(now);
        }
        let mut fx = ctx.world().resource_mut::<Fx>();
        fx.stop = fx.stop.max(seconds as f32);
    }
}

/// Plays a recipe from a script (`effects::recipe`).
fn play(ctx: &mut HostCtx, id: &str, at: Vec3, towards: Vec3, body: Option<Entity>, scale: f32, seconds: f32) {
    let world = ctx.world();
    world.resource_scope(|world, recipes: Mut<Recipes>| {
        world.resource_scope(|world, mut shake: Mut<Shake>| {
            let mut fx = world.resource_mut::<Fx>();
            if let Some(journal) = &mut fx.journal {
                journal.push(Played::Recipe { id: id.to_string(), body, at, towards, scale, seconds });
            }
            if !fx.play(&recipes, &mut shake, id, at, towards, body, scale, seconds) {
                warn!("prism.fight-fx: no recipe `{id}`");
            }
        });
    });
}

fn setup(mut modules: ResMut<Assets<FightFx>>, mut types: ResMut<ParticleTypes>, mut materials: ResMut<Assets<StdParticleMaterial>>, mut images: ResMut<Assets<Image>>) {
    let module = modules.add(FightFx { gravity: 7.0 });
    let material = materials.add(StdParticleMaterial::default().with_texture(images.add(shapes::shape_atlas())).with_flipbook(Flipbook { columns: 8, rows: 2, fps: 0.0, blend_frames: false }));
    types
        .define(&FIGHT, Emitter::new(module).capacity(8192).budget(8192).emit_slices(4).render(ParticleRender::billboard(material)).sort(ParticleSort::None))
        .expect("the fight particles are registered");
}

fn spray(mut fx: ResMut<Fx>, mut vfx: VfxCommands, view: Res<FightView>) {
    let right = view.right;
    for s in fx.sprays.drain(..) {
        // the length of the direction carries the amount
        let way = if s.burst == NAME { right } else { s.towards };
        let towards = (way.normalize_or_zero() + Vec3::Y * 1e-3) * s.amount.max(0.1);
        let sixteenths = (s.amount * 16.0).round().clamp(1.0, 4000.0) as u32;
        let user = match s.tint {
            Some((size, picture, colour)) => {
                let nibble = |v: f32| (v.clamp(0.0, 1.0) * 15.0).round() as u32;
                s.burst | (((size * 16.0).round().clamp(0.0, 1023.0) as u32) << 8) | (picture << 18) | (nibble(colour.x) << 20) | (nibble(colour.y) << 24) | (nibble(colour.z) << 28)
            }
            None => s.burst | (sixteenths << 8) | (u32::from(s.small) << 31),
        };
        vfx.emit_user(&FIGHT, s.at, towards, (COUNTS[s.burst as usize] * s.amount) as u32, user);
    }
}

#[derive(Component)]
struct Flash {
    power: f32,
    age: f32,
}

fn flash(mut commands: Commands, time: Res<Time>, mut fx: ResMut<Fx>, mut lights: Query<(Entity, &mut Flash, &mut PointLight)>) {
    for (at, power) in fx.flashes.drain(..) {
        commands.spawn((Flash { power, age: 0.0 }, Transform::from_translation(at + Vec3::Y * 1.2), PointLight { color: Color::srgb(1.0, 0.42, 0.12), range: 6.0 + power * 2.5, intensity: 0.0, ..default() }));
    }
    for (entity, mut flash, mut light) in &mut lights {
        flash.age += time.delta_secs();
        let left = 1.0 - flash.age / (0.25 + flash.power * 0.09);
        if left <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            light.intensity = 330_000.0 * flash.power * left * left;
        }
    }
}

/// A body that blinks white or is washed with a colour: it wears a copy of the body material with `flash` or `wash` up,
/// and gets its own material back when both are over.
#[derive(Component)]
struct Dressed {
    own: Handle<DynamicSurfaceMaterial>,
    flash: f32,
    wash: Vec3,
    wash_left: f32,
}

type Key = [u8; 3];

fn key_of(colour: Vec3) -> Key {
    [(colour.x * 100.0) as u8, (colour.y * 100.0) as u8, (colour.z * 100.0) as u8]
}

/// A copy of the body material, with one parameter set.
fn copy_of(base: Option<&Handle<DynamicSurfaceMaterial>>, dynamics: &mut Assets<DynamicSurfaceMaterial>, name: &str, value: impl Into<MatValue>) -> Option<Handle<DynamicSurfaceMaterial>> {
    let mut copy = dynamics.get(base?).cloned()?;
    let _ = copy.set(name, value);
    Some(dynamics.add(copy))
}

fn blink(
    mut commands: Commands,
    time: Res<Time<Real>>,
    surfaces: Res<FightSurfaces>,
    mut fx: ResMut<Fx>,
    mut dynamics: ResMut<Assets<DynamicSurfaceMaterial>>,
    mut flash_copy: Local<Option<Handle<DynamicSurfaceMaterial>>>,
    mut wash_copies: Local<Vec<(Key, Handle<DynamicSurfaceMaterial>)>>,
    mut bodies: Query<&mut DynamicMaterial3d>,
    mut dressed: Query<(Entity, &mut Dressed)>,
) {
    let flashes: Vec<(Entity, f32)> = fx.whites.drain(..).collect();
    let washes: Vec<(Entity, Vec3, f32)> = fx.washes.drain(..).collect();
    for (entity, seconds) in flashes {
        if let Ok((_, mut on)) = dressed.get_mut(entity) {
            on.flash = on.flash.max(seconds);
        } else if let Ok(material) = bodies.get(entity) {
            commands.entity(entity).insert(Dressed { own: material.0.clone(), flash: seconds, wash: Vec3::ZERO, wash_left: 0.0 });
        }
    }
    for (entity, colour, seconds) in washes {
        if let Ok((_, mut on)) = dressed.get_mut(entity) {
            on.wash = colour;
            on.wash_left = seconds;
        } else if let Ok(material) = bodies.get(entity) {
            commands.entity(entity).insert(Dressed { own: material.0.clone(), flash: 0.0, wash: colour, wash_left: seconds });
        }
    }
    // every wash pulses together, about three times a second
    let pulse = 0.7 + 0.3 * (time.elapsed_secs() * 19.0).sin();
    for (key, copy) in wash_copies.iter() {
        if let Some(mut material) = dynamics.get_mut(copy) {
            let _ = material.set("wash", Vec4::new(key[0] as f32 / 100.0, key[1] as f32 / 100.0, key[2] as f32 / 100.0, pulse));
        }
    }
    for (entity, mut on) in &mut dressed {
        on.flash = (on.flash - time.delta_secs()).max(0.0);
        on.wash_left = (on.wash_left - time.delta_secs()).max(0.0);
        let wanted = if on.flash > 0.0 {
            if flash_copy.is_none() {
                *flash_copy = copy_of(surfaces.body.as_ref(), &mut dynamics, "flash", 1.0f32);
            }
            flash_copy.clone()
        } else if on.wash_left > 0.0 {
            let key = key_of(on.wash);
            if !wash_copies.iter().any(|(k, _)| *k == key) {
                if let Some(copy) = copy_of(surfaces.body.as_ref(), &mut dynamics, "wash", Vec4::new(on.wash.x, on.wash.y, on.wash.z, pulse)) {
                    wash_copies.push((key, copy));
                }
            }
            wash_copies.iter().find(|(k, _)| *k == key).map(|(_, copy)| copy.clone())
        } else {
            Some(on.own.clone())
        };
        let Ok(mut material) = bodies.get_mut(entity) else {
            commands.entity(entity).remove::<Dressed>();
            continue;
        };
        if let Some(wanted) = wanted {
            if material.0 != wanted {
                material.0 = wanted;
            }
        }
        if on.flash <= 0.0 && on.wash_left <= 0.0 {
            commands.entity(entity).remove::<Dressed>();
        }
    }
}

fn warn(time: Res<Time>, mut fx: ResMut<Fx>, surfaces: Res<FightSurfaces>, mut dynamics: ResMut<Assets<DynamicSurfaceMaterial>>, mut shown: Local<bool>) {
    let any = fx.warnings.iter().any(|w| w.seconds > 0.0);
    if !any && !*shown {
        return;
    }
    *shown = any;
    let Some(ground) = &surfaces.ground else { return };
    let Some(mut material) = dynamics.get_mut(ground) else { return };
    for (warning, name) in fx.warnings.iter_mut().zip(["enemy", "mine"]) {
        warning.age += time.delta_secs();
        if warning.age >= warning.seconds {
            *warning = Warning::default();
        }
        let w = *warning;
        let filled = if w.seconds > 0.0 { w.age / w.seconds } else { 0.0 };
        let _ = material.set(&format!("{name}_at"), Vec4::new(w.at.x, w.at.y, w.at.z, w.heading));
        let _ = material.set(&format!("{name}_shape"), Vec3::new(w.reach, w.half_width, filled));
    }
}

fn hit_stop(real: Res<Time<Real>>, mut game: ResMut<Time<Virtual>>, mut fx: ResMut<Fx>, mut slow: Local<bool>) {
    fx.stop = (fx.stop - real.delta_secs()).max(0.0);
    let now = fx.stop > 0.0;
    if now != *slow {
        *slow = now;
        game.set_relative_speed(if now { 0.06 } else { 1.0 });
    }
}

#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.fight-fx: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_interface(TYPES);
        scripts.add_module(EffectsApi::module());
        app.init_resource::<Fx>()
            .init_resource::<LongStop>()
            .init_resource::<FightSurfaces>()
            .init_resource::<FightView>()
            .init_resource::<Shake>()
            .init_resource::<Recipes>()
            .add_vfx_module::<FightFx>()
            .add_systems(Startup, (setup, marks::mark_setup))
            .add_systems(First, hit_stop)
            .add_systems(PostUpdate, (spray, flash, warn, blink, marks::marks).in_set(FightFxSet));
    }
}

/// The text of `scripts/host.goboi`: the interface of `effects` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.fight-fx (made by `cargo test` in crate/): the effects module and its enums.\n{TYPES}{}", EffectsApi::module().goboi())
}
