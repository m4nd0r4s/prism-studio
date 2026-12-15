//! `prism.tween-extras`: a runtime package. It adds
//!
//! * the reflected component [`Bob`] (shows in the Studio's Add Component and Properties),
//! * the Gobo host module `tweenx` (`bob`, `stop_bob`, `pop`), and
//! * [`PrismPackagePlugin`], the plugin the generated `prism_packages` crate adds.
use bevy::prelude::*;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx, ScriptSet};
use gobo::EntityId;
use std::f32::consts::TAU;

/// Floats an entity up and down: its y moves by `height * sin(tau * speed * (t + phase))`.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Bob {
    /// How far it travels from its resting height, in world units.
    pub height: f32,
    /// Full cycles per second.
    pub speed: f32,
    /// Seconds to shift the cycle by (so a row of entities does not bob in step).
    pub phase: f32,
}

/// What `Bob` added to y last frame, so that it is taken off again before the next one.
#[derive(Component, Default)]
struct BobOffset(f32);

/// A scale animation from `from` to 1 (a little overshoot on the way).
#[derive(Component)]
struct Pop {
    from: f32,
    total: f32,
    left: f32,
}

fn ease_out_back(t: f32) -> f32 {
    let (c1, c3) = (1.70158, 2.70158);
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

fn bob_system(
    time: Res<Time>,
    mut commands: Commands,
    mut q: Query<(Entity, &Bob, &mut Transform, Option<&mut BobOffset>)>,
) {
    let t = time.elapsed_secs();
    for (e, bob, mut tf, applied) in &mut q {
        let now = bob.height * (TAU * bob.speed * (t + bob.phase)).sin();
        match applied {
            Some(mut a) => {
                tf.translation.y += now - a.0;
                a.0 = now;
            }
            None => {
                tf.translation.y += now;
                commands.entity(e).insert(BobOffset(now));
            }
        }
    }
}

fn pop_system(
    time: Res<Time>,
    mut commands: Commands,
    mut q: Query<(Entity, &mut Pop, &mut Transform)>,
) {
    for (e, mut p, mut tf) in &mut q {
        p.left = (p.left - time.delta_secs()).max(0.0);
        let k = if p.total > 0.0 {
            1.0 - p.left / p.total
        } else {
            1.0
        };
        tf.scale = Vec3::splat(p.from + (1.0 - p.from) * ease_out_back(k));
        if p.left <= 0.0 {
            tf.scale = Vec3::ONE;
            commands.entity(e).remove::<Pop>();
        }
    }
}

/// The `tweenx` module: what scripts can call.
pub struct TweenApi;
#[gobo::module(name = "tweenx", ctx = HostCtx)]
impl TweenApi {
    /// Make `e` float up and down by `height` world units, `speed` full cycles per second (the same as adding a `Bob` component).
    pub fn bob(ctx: &mut HostCtx, e: EntityId, height: f64, speed: f64) {
        let entity = Entity::from_bits(e.0);
        if let Ok(mut em) = ctx.world().get_entity_mut(entity) {
            em.insert(Bob {
                height: height as f32,
                speed: speed as f32,
                phase: 0.0,
            });
        }
    }
    /// Stop `e` bobbing and put it back at its resting height.
    pub fn stop_bob(ctx: &mut HostCtx, e: EntityId) {
        let entity = Entity::from_bits(e.0);
        let Ok(mut em) = ctx.world().get_entity_mut(entity) else {
            return;
        };
        let applied = em.get::<BobOffset>().map(|a| a.0).unwrap_or(0.0);
        if let Some(mut tf) = em.get_mut::<Transform>() {
            tf.translation.y -= applied;
        }
        em.remove::<(Bob, BobOffset)>();
    }
    /// Scale `e` from `from` up to its normal size over `seconds`, with a little overshoot.
    pub fn pop(ctx: &mut HostCtx, e: EntityId, from: f64, seconds: f64) {
        let entity = Entity::from_bits(e.0);
        if let Ok(mut em) = ctx.world().get_entity_mut(entity) {
            em.insert(Pop {
                from: from as f32,
                total: seconds as f32,
                left: seconds as f32,
            });
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.tween-extras: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut()
            .resource_mut::<GoboRuntime>()
            .add_module(TweenApi::module());
        app.register_gobo_reflected::<Bob>();
        app.add_systems(Update, (bob_system, pop_system).after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `Bob` and `tweenx` for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<Bob>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let bob = bevy_gobo::ReflectCodec::goboi_of(&registry, std::any::TypeId::of::<Bob>())
        .expect("Bob crosses into Gobo");
    format!(
        "// The interface of prism.tween-extras (made by `cargo test` in crate/): the Bob component and the tweenx module.\n{bob}{}",
        TweenApi::module().goboi()
    )
}
