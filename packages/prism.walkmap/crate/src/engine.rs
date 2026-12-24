//! The engine side of `prism.walkmap`: the component that makes a scene object solid, the way a game says where its map is, the Gobo module `walk` and the plugin.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::core::schema::Value;

use crate::{BODY, Blocker, WalkMap};

/// A solid thing of the scene: its footprint is an obstacle `width` by `depth` metres (before the entity's scale), turned as the entity is turned about the vertical (front +z). It is in the map
/// from the frame it comes to the world until it is despawned or the component is taken away, and moves with the entity.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component, Default)]
pub struct WalkBlock {
    pub width: f32,
    pub depth: f32,
}

impl Default for WalkBlock {
    fn default() -> Self {
        WalkBlock { width: 1.0, depth: 1.0 }
    }
}

/// Where the game keeps its [`WalkMap`]. The plugin puts the resource of that name; a game that keeps the map in a resource of its own (its city) replaces this with a function that finds it.
#[derive(Resource, Clone, Copy)]
pub struct WalkAccess(pub fn(&mut World) -> &mut WalkMap);

fn own_map(world: &mut World) -> &mut WalkMap {
    world.resource_mut::<WalkMap>().into_inner()
}

/// What each scene object put into the map.
#[derive(Resource, Default)]
struct Placed(HashMap<Entity, Blocker>);

/// Keeps the obstacles of the scene's objects in the map: a new one is put in, one that moved is moved, one that is gone is taken out. Runs after the transforms are settled.
pub fn collect_blocks(world: &mut World) {
    let Some(access) = world.get_resource::<WalkAccess>().copied() else { return };
    let mut now: Vec<(Entity, Blocker)> = Vec::new();
    let mut query = world.query::<(Entity, &WalkBlock, &GlobalTransform)>();
    for (e, block, at) in query.iter(world) {
        let (scale, rotation, place) = at.to_scale_rotation_translation();
        let (yaw, _, _) = rotation.to_euler(EulerRot::YXZ);
        now.push((e, Blocker { x: place.x, z: place.z, turn: yaw, width: block.width * scale.x.abs(), depth: block.depth * scale.z.abs() }));
    }
    let mut placed = world.remove_resource::<Placed>().unwrap_or_default();
    let alive: std::collections::HashSet<Entity> = now.iter().map(|n| n.0).collect();
    let gone: Vec<Entity> = placed.0.keys().filter(|e| !alive.contains(e)).copied().collect();
    let changed: Vec<(Entity, Blocker)> = now.into_iter().filter(|(e, b)| placed.0.get(e) != Some(b)).collect();
    if !gone.is_empty() || !changed.is_empty() {
        let map = access.0(world);
        for e in gone {
            if let Some(b) = placed.0.remove(&e) {
                map.obstacles.remove(&b);
            }
        }
        for (e, b) in changed {
            if let Some(old) = placed.0.insert(e, b) {
                map.obstacles.remove(&old);
            }
            map.obstacles.put(b);
        }
    }
    world.insert_resource(placed);
}

fn with_map<R>(ctx: &mut HostCtx, f: impl FnOnce(&mut WalkMap) -> R) -> R {
    let world = ctx.world();
    let access = *world.resource::<WalkAccess>();
    f(access.0(world))
}

fn vec3(v: &Value) -> [f32; 3] {
    match v {
        Value::Vec(v) if v.len() >= 3 => [v[0] as f32, v[1] as f32, v[2] as f32],
        _ => [0.0; 3],
    }
}

fn out(x: f32, y: f32, z: f32) -> Value {
    Value::Vec(vec![x as f64, y as f64, z as f64])
}

pub struct WalkApi;

/// The walk map: what is solid, how a body slides along it and the routes through the streets. Positions are `Vec3` (the height is kept as it is) or plain x and z.
#[gobo::module(name = "walk", ctx = HostCtx)]
impl WalkApi {
    /// Can a body of this radius stand here?
    pub fn free(ctx: &mut HostCtx, x: f64, z: f64, radius: f64) -> bool {
        with_map(ctx, |m| m.is_free(x as f32, z as f32, radius as f32))
    }
    /// The free spot closest to a point for a body of this radius.
    #[gobo(values, sig = "(at: Vec3, radius: float) -> Vec3")]
    pub fn nearest(ctx: &mut HostCtx, at: Value, radius: f64) -> Value {
        let p = vec3(&at);
        let [x, z] = with_map(ctx, |m| m.nearest_free([p[0], p[2]], radius as f32));
        out(x, p[1], z)
    }
    /// Where a body of this radius ends when it walks `by` from a point, sliding along what is in the way (it never goes through).
    #[gobo(values, sig = "(from: Vec3, by: Vec3, radius: float) -> Vec3")]
    pub fn step(ctx: &mut HostCtx, from: Value, by: Value, radius: f64) -> Value {
        let (a, d) = (vec3(&from), vec3(&by));
        let [x, z] = with_map(ctx, |m| m.step([a[0], a[2]], [d[0], d[2]], radius as f32));
        out(x, a[1], z)
    }
    /// How long the way through the streets is, in metres (a person is about 0.3 m wide).
    #[gobo(values, sig = "(from: Vec3, to: Vec3, radius: float) -> float")]
    pub fn route_length(ctx: &mut HostCtx, from: Value, to: Value, radius: f64) -> Value {
        let (a, b) = (vec3(&from), vec3(&to));
        let route = with_map(ctx, |m| m.route([a[0], a[2]], [b[0], b[2]], radius as f32));
        Value::Float(f64::from(WalkMap::length(&route)))
    }
    /// How many points the way through the streets has.
    #[gobo(values, sig = "(from: Vec3, to: Vec3) -> int")]
    pub fn route_points(ctx: &mut HostCtx, from: Value, to: Value) -> Value {
        let (a, b) = (vec3(&from), vec3(&to));
        Value::Int(with_map(ctx, |m| m.route([a[0], a[2]], [b[0], b[2]], BODY).len() as i64))
    }
    /// Puts something solid on the ground: a box `width` by `depth` metres, turned `turn` radians (front +z).
    pub fn block(ctx: &mut HostCtx, x: f64, z: f64, turn: f64, width: f64, depth: f64) {
        with_map(ctx, |m| m.obstacles.put(Blocker { x: x as f32, z: z as f32, turn: turn as f32, width: width as f32, depth: depth as f32 }));
    }
    /// Takes away a box put down with `block` (the same numbers). Whether there was one.
    pub fn unblock(ctx: &mut HostCtx, x: f64, z: f64, turn: f64, width: f64, depth: f64) -> bool {
        with_map(ctx, |m| m.obstacles.remove(&Blocker { x: x as f32, z: z as f32, turn: turn as f32, width: width as f32, depth: depth as f32 }))
    }
    /// Takes away every solid thing within `radius` metres of a point. How many went.
    pub fn clear(ctx: &mut HostCtx, x: f64, z: f64, radius: f64) -> i64 {
        with_map(ctx, |m| m.obstacles.clear_circle(x as f32, z as f32, radius as f32) as i64)
    }
    /// How many solid things the map has.
    pub fn blocks(ctx: &mut HostCtx) -> i64 {
        with_map(ctx, |m| m.obstacles.len() as i64)
    }
    /// How many of them are scene objects (`WalkBlock`).
    pub fn scene_blocks(ctx: &mut HostCtx) -> i64 {
        ctx.world().get_resource::<Placed>().map_or(0, |p| p.0.len() as i64)
    }
    /// How many corners the streets have.
    pub fn corners(ctx: &mut HostCtx) -> i64 {
        with_map(ctx, |m| m.streets.nodes.len() as i64)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.walkmap: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(WalkApi::module());
        app.register_type::<WalkBlock>().init_resource::<Placed>();
        // a game that keeps its map elsewhere sets `WalkAccess` itself (before this plugin, or after: it replaces this one)
        if !app.world().contains_resource::<WalkAccess>() {
            app.insert_resource(WalkAccess(own_map));
            app.init_resource::<WalkMap>();
        }
        app.add_systems(PostUpdate, collect_blocks.after(TransformSystems::Propagate));
    }
}

/// The text of `scripts/host.goboi`: the interface of `walk` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.walkmap (made by `cargo test` in crate/): the walk module.\n{}", WalkApi::module().goboi())
}
