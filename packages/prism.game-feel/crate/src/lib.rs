//! `prism.game-feel`: a runtime package. It adds
//!
//! * the Gobo host module `feel`: `hitstop` (game time almost stops for a few real
//!   milliseconds), `number` (a number or a word that jumps up from a point of the world and
//!   fades: damage, a heal, "+3"), `puff` (a burst of little squares: a death, dust, blood) and
//!   `set_font` / `set_number_size` for the numbers, and
//! * [`PrismPackagePlugin`], the plugin the game's generated `prism_packages` crate adds.
//!
//! The screen shake is Gobo's own (`camera::shake`), the sprite flash is `prism.sprites`
//! (`sprite::flash`).
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};

/// What `feel::hitstop` asked for: game time (`Time<Virtual>`) runs at `speed` until `left`
/// seconds of real time have gone.
#[derive(Resource, Default, Debug)]
pub struct HitStop {
    /// Real seconds still to go (0: no hitstop).
    pub left: f32,
    /// The speed of game time while it lasts (0.0 to 1.0).
    pub speed: f32,
    /// The speed game time had before, put back at the end (`None`: none is under way).
    before: Option<f32>,
}

impl HitStop {
    /// Ask for a stop of `seconds` (real time) at `speed`. A longer one under way is kept; the
    /// slower speed wins.
    pub fn kick(&mut self, seconds: f32, speed: f32) {
        if seconds <= 0.0 {
            return;
        }
        let speed = speed.clamp(0.0, 1.0);
        if self.left > 0.0 {
            self.speed = self.speed.min(speed);
        } else {
            self.speed = speed;
        }
        self.left = self.left.max(seconds);
    }
}

/// The font and size of `feel::number`.
#[derive(Resource, Debug, Clone)]
pub struct NumberStyle {
    /// A font path under the asset root ("" uses Bevy's default font, when the game has it).
    pub font: String,
    /// The size of the text in world units.
    pub size: f32,
    /// Seconds a number lives.
    pub life: f32,
    /// How fast it jumps up (world units per second at the start).
    pub rise: f32,
}

impl Default for NumberStyle {
    fn default() -> Self {
        Self {
            font: String::new(),
            size: 11.0,
            life: 0.8,
            rise: 40.0,
        }
    }
}

/// A floating number: it rises, slows down and fades.
#[derive(Component, Debug)]
pub struct FloatingNumber {
    pub age: f32,
    pub life: f32,
    pub velocity: Vec2,
    pub color: Color,
}

/// One square of a puff.
#[derive(Component, Debug)]
pub struct PuffBit {
    pub age: f32,
    pub life: f32,
    pub velocity: Vec2,
    pub color: Color,
    pub size: f32,
}

/// A tiny random source (no extra crate): xorshift, seeded once.
#[derive(Resource)]
struct Rng(u64);

impl Default for Rng {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl Rng {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// Runs the hitstop on real time, so that it ends even though game time is slowed.
pub fn drive_hitstop(real: Res<Time<Real>>, mut stop: ResMut<HitStop>, mut virt: ResMut<Time<Virtual>>) {
    if stop.left <= 0.0 {
        return;
    }
    let before = *stop.before.get_or_insert(virt.relative_speed());
    stop.left -= real.delta_secs();
    if stop.left <= 0.0 {
        stop.left = 0.0;
        stop.before = None;
        virt.set_relative_speed(before);
    } else {
        virt.set_relative_speed(stop.speed);
    }
}

fn drive_numbers(
    time: Res<Time>,
    mut commands: Commands,
    mut q: Query<(Entity, &mut FloatingNumber, &mut Transform, &mut TextColor)>,
) {
    let dt = time.delta_secs();
    for (e, mut n, mut tf, mut color) in &mut q {
        n.age += dt;
        if n.age >= n.life {
            commands.entity(e).try_despawn();
            continue;
        }
        tf.translation.x += n.velocity.x * dt;
        tf.translation.y += n.velocity.y * dt;
        // it slows as it climbs
        n.velocity.y -= n.velocity.y * 3.0 * dt;
        let k = n.age / n.life;
        // a pop at the start, a fade in the last half
        let s = if k < 0.15 { 1.0 + 0.6 * (1.0 - k / 0.15) } else { 1.0 };
        tf.scale = Vec3::splat(s);
        let alpha = if k < 0.5 { 1.0 } else { 1.0 - (k - 0.5) / 0.5 };
        color.0 = n.color.with_alpha(alpha);
    }
}

fn drive_puffs(time: Res<Time>, mut commands: Commands, mut q: Query<(Entity, &mut PuffBit, &mut Transform, &mut Sprite)>) {
    let dt = time.delta_secs();
    for (e, mut p, mut tf, mut sprite) in &mut q {
        p.age += dt;
        if p.age >= p.life {
            commands.entity(e).try_despawn();
            continue;
        }
        tf.translation.x += p.velocity.x * dt;
        tf.translation.y += p.velocity.y * dt;
        p.velocity *= 1.0 - (4.0 * dt).min(1.0);
        p.velocity.y += 10.0 * dt;
        let k = p.age / p.life;
        let size = p.size * (1.0 - 0.6 * k);
        sprite.custom_size = Some(Vec2::splat(size.max(0.5)));
        sprite.color = p.color.with_alpha(1.0 - k * k);
    }
}

/// Spawn a floating number now (what `feel::number` does), with a dark copy one pixel down and right under it, so that
/// it reads over any background. Returns the number (the shadow is its own entity, moving the same way).
pub fn spawn_number(world: &mut World, at: Vec3, text: String, color: Color) -> Entity {
    let style = world.get_resource::<NumberStyle>().cloned().unwrap_or_default();
    let drift = world.get_resource_mut::<Rng>().map(|mut r| r.range(-8.0, 8.0)).unwrap_or(0.0);
    let mut font = TextFont::from_font_size(style.size);
    if !style.font.is_empty()
        && let Some(assets) = world.get_resource::<AssetServer>()
    {
        font.font = assets.load(style.font.clone()).into();
    }
    let shadow = Color::srgb(0.08, 0.02, 0.04);
    let mut one = |world: &mut World, at: Vec3, color: Color, name: &'static str| {
        world
            .spawn((
                Name::new(name),
                Text2d::new(text.clone()),
                font.clone(),
                TextColor(color),
                Transform::from_translation(at),
                FloatingNumber {
                    age: 0.0,
                    life: style.life,
                    velocity: Vec2::new(drift, style.rise),
                    color,
                },
            ))
            .id()
    };
    let _shade = one(world, at + Vec3::new(1.0, -1.0, -0.01), shadow, "FloatingNumberShadow");
    one(world, at, color, "FloatingNumber")
}

/// Spawn a puff of `count` squares now (what `feel::puff` does).
pub fn spawn_puff(world: &mut World, at: Vec3, color: Color, count: u32, speed: f32, size: f32) {
    let count = count.min(200);
    for _ in 0..count {
        let (angle, v, life, sz, dx) = {
            let mut rng = world.get_resource_or_insert_with(Rng::default);
            (
                rng.range(0.0, std::f32::consts::TAU),
                rng.range(0.3, 1.0) * speed,
                rng.range(0.35, 0.7),
                rng.range(0.6, 1.2) * size,
                rng.range(-1.0, 1.0),
            )
        };
        let velocity = Vec2::new(angle.cos(), angle.sin().abs() * 0.8 + 0.2) * v;
        world.spawn((
            Name::new("PuffBit"),
            Sprite::from_color(color, Vec2::splat(sz)),
            Transform::from_translation(at + Vec3::new(dx, 0.0, 0.1)),
            PuffBit {
                age: 0.0,
                life,
                velocity,
                color,
                size: sz,
            },
        ));
    }
}

fn rgb(r: f64, g: f64, b: f64) -> Color {
    Color::srgb(r as f32, g as f32, b as f32)
}

/// The `feel` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "feel", ctx = HostCtx)]
impl Api {
    /// Hitstop: game time runs at `speed` (0 stops it, 0.05 is a crawl) for `seconds` of real time, then goes on. The longer of two stops wins, and the slower speed. Pausing (`time::pause`) is separate and still works.
    pub fn hitstop(ctx: &mut HostCtx, seconds: f64, speed: f64) {
        ctx.world().get_resource_or_insert_with(HitStop::default).kick(seconds as f32, speed as f32);
    }
    /// Is a hitstop under way?
    pub fn in_hitstop(ctx: &mut HostCtx) -> bool {
        ctx.world().get_resource::<HitStop>().is_some_and(|h| h.left > 0.0)
    }
    /// A number (or a short word) that jumps up from the world point (`x`, `y`, `z`), in the colour `r`, `g`, `b` (0 to 1), and fades: damage, a heal, "+3".
    pub fn number(ctx: &mut HostCtx, x: f64, y: f64, z: f64, text: String, r: f64, g: f64, b: f64) {
        let at = Vec3::new(x as f32, y as f32, z as f32);
        spawn_number(ctx.world(), at, text, rgb(r, g, b));
    }
    /// The font of the numbers (a path under the asset root, like a UI style's font) and their size in world units.
    pub fn set_font(ctx: &mut HostCtx, path: String, size: f64) {
        let mut style = ctx.world().get_resource_or_insert_with(NumberStyle::default);
        style.font = path;
        style.size = size as f32;
    }
    /// How long a number lives (seconds) and how fast it jumps up (world units per second).
    pub fn set_number_motion(ctx: &mut HostCtx, life: f64, rise: f64) {
        let mut style = ctx.world().get_resource_or_insert_with(NumberStyle::default);
        style.life = life.max(0.05) as f32;
        style.rise = rise as f32;
    }
    /// A puff: `count` little squares of the colour `r`, `g`, `b` burst out of (`x`, `y`, `z`) at up to `speed` world units per second, `size` units wide, and fade (a death, dust, sparks).
    pub fn puff(ctx: &mut HostCtx, x: f64, y: f64, z: f64, r: f64, g: f64, b: f64, count: i64, speed: f64, size: f64) {
        let at = Vec3::new(x as f32, y as f32, z as f32);
        spawn_puff(ctx.world(), at, rgb(r, g, b), count.max(0) as u32, speed as f32, size as f32);
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.game-feel: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<HitStop>()
            .init_resource::<NumberStyle>()
            .init_resource::<Rng>()
            .add_systems(First, drive_hitstop.after(bevy::time::TimeSystems))
            .add_systems(Update, (drive_numbers, drive_puffs).after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `feel` for the language server.
pub fn interface() -> String {
    format!(
        "// The interface of prism.game-feel (made by `cargo test` in crate/): the feel module.\n{}",
        Api::module().goboi()
    )
}
