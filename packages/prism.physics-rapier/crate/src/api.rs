//! The `rapier` Gobo module: scene queries, forces and velocities, the character mover and the
//! settings. Every function is one host call that returns plain data.
use crate::components::{Collider, KinematicCharacterController};
use crate::debug::debug_enabled;
use crate::layers::RapierLayers;
use crate::sync;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use bevy_gobo::HostCtx;
use bevy_rapier3d::parry::query::details::ShapeCastOptions;
use bevy_rapier3d::prelude as br;
use gobo::core::schema::Value;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// The types the module returns and takes, as `.goboi` text. (`Layer` is generated from the
/// project's layers file: `RapierLayers::goboi`.)
pub const TYPES: &str = r#"@module("rapier") struct Hit {
    entity: Entity,
    point: Vec3,
    normal: Vec3,
    dist: float,
    front: bool,
    tag: int,
}
@module("rapier") struct Filter {
    groups: [Layer] = [],
    exclude: Entity? = none,
    sensors: bool = false,
    solid: bool = false,
}
@module("rapier") struct Move {
    moved: Vec3,
    grounded: bool,
    hit: Entity?,
}
@module("rapier") enum Shape {
    Ball(float),
    Cuboid(Vec3),
    Capsule(float, float),
}
@event @module("rapier") struct EnterSensor { other: Entity }
@event @module("rapier") struct ExitSensor { other: Entity }
@event @module("rapier") struct CollisionStarted { other: Entity }
@event @module("rapier") struct CollisionEnded { other: Entity }
"#;

type QueryState = SystemState<(
    br::ReadRapierContext<'static, 'static>,
    Query<'static, 'static, &'static Collider>,
    Res<'static, RapierLayers>,
)>;

type MoveState = SystemState<(
    br::WriteRapierContext<'static, 'static>,
    Query<
        'static,
        'static,
        (
            &'static br::Collider,
            &'static GlobalTransform,
            Option<&'static KinematicCharacterController>,
            Option<&'static br::CollisionGroups>,
        ),
    >,
)>;

/// The cached system parameters the host functions read through.
#[derive(Resource)]
pub struct Caster {
    query: QueryState,
    mover: MoveState,
}

impl Caster {
    pub fn new(world: &mut World) -> Caster {
        Caster {
            query: SystemState::new(world),
            mover: SystemState::new(world),
        }
    }
}

fn vec3_of(v: &Value) -> Vec3 {
    match v {
        Value::Vec(c) if c.len() >= 3 => Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32),
        _ => Vec3::ZERO,
    }
}

fn vec3_value(v: Vec3) -> Value {
    Value::Vec(vec![f64::from(v.x), f64::from(v.y), f64::from(v.z)])
}

fn entity_value(e: Entity) -> Value {
    Value::Int(e.to_bits() as i64)
}

fn entity_of(v: i64) -> Entity {
    Entity::from_bits(v as u64)
}

/// What a query's `Filter` says, read from the script's value.
struct FilterArgs {
    mask: u32,
    exclude: Option<Entity>,
    sensors: bool,
    solid: bool,
}

fn filter_args(v: &Value, layers: &RapierLayers) -> FilterArgs {
    let mut f = FilterArgs {
        mask: u32::MAX,
        exclude: None,
        sensors: false,
        solid: false,
    };
    if let Some(Value::List(gs)) = v.field("groups") {
        let mut mask = 0u32;
        for g in gs {
            let bit = match g {
                Value::Enum { variant, .. } => layers.bit(variant),
                Value::Int(i) => Some(1u32 << (*i as u32 & 31)),
                _ => None,
            };
            mask |= bit.unwrap_or(0);
        }
        if !gs.is_empty() {
            f.mask = mask;
        }
    }
    match v.field("exclude") {
        Some(Value::Some(b)) => {
            if let Value::Int(i) = **b {
                f.exclude = Some(entity_of(i));
            }
        }
        Some(Value::Int(i)) if *i != 0 => f.exclude = Some(entity_of(*i)),
        _ => {}
    }
    if let Some(Value::Bool(b)) = v.field("sensors") {
        f.sensors = *b;
    }
    if let Some(Value::Bool(b)) = v.field("solid") {
        f.solid = *b;
    }
    f
}

impl FilterArgs {
    fn query_filter(&self) -> br::QueryFilter<'static> {
        let mut qf = br::QueryFilter::default();
        if !self.sensors {
            qf.flags |= br::QueryFilterFlags::EXCLUDE_SENSORS;
        }
        qf.exclude_collider = self.exclude;
        qf.groups = Some(br::CollisionGroups::new(
            br::Group::ALL,
            br::Group::from_bits_truncate(self.mask),
        ));
        qf
    }
}

/// A `rapier::Shape` value as a Rapier shape.
fn shape_of(v: &Value) -> Option<br::Collider> {
    let Value::Enum {
        variant, fields, ..
    } = v
    else {
        return None;
    };
    let f = |i: usize| fields.get(i).map(|(_, v)| v);
    let float = |i: usize| match f(i) {
        Some(Value::Float(x)) => *x as f32,
        Some(Value::Int(x)) => *x as f32,
        _ => 0.0,
    };
    match variant.as_str() {
        "Ball" => Some(br::Collider::ball(float(0))),
        "Cuboid" => {
            let h = f(0).map(vec3_of).unwrap_or(Vec3::splat(0.5));
            Some(br::Collider::cuboid(h.x, h.y, h.z))
        }
        "Capsule" => Some(br::Collider::capsule_y(float(0), float(1))),
        _ => None,
    }
}

fn hit_value(
    e: Entity,
    point: Vec3,
    normal: Vec3,
    dist: f32,
    dir: Vec3,
    tag: u32,
    front: bool,
) -> Value {
    // the normal always faces the ray; `front` is false when the ray started inside the collider
    let normal = if normal == Vec3::ZERO || normal.dot(dir) > 0.0 {
        -normal
    } else {
        normal
    };
    let normal = if normal == Vec3::ZERO { -dir } else { normal };
    Value::Struct(vec![
        ("entity".into(), entity_value(e)),
        ("point".into(), vec3_value(point)),
        ("normal".into(), vec3_value(normal)),
        ("dist".into(), Value::Float(f64::from(dist))),
        ("front".into(), Value::Bool(front)),
        ("tag".into(), Value::Int(i64::from(tag))),
    ])
}

/// Was `o` inside this collider (so the ray came from inside)?
fn starts_inside(c: &bevy_rapier3d::rapier::geometry::Collider, o: Vec3) -> bool {
    c.shape().contains_point(c.position(), o)
}

fn unit(d: Vec3) -> Option<Vec3> {
    d.try_normalize()
}

/// The nearest hit of a ray, or every hit nearest first (at most `limit`).
fn cast_ray(
    world: &mut World,
    o: Vec3,
    d: Vec3,
    max: f32,
    filter: &Value,
    limit: Option<usize>,
) -> Vec<Value> {
    let Some(dir) = unit(d) else {
        return vec![];
    };
    world.resource_scope(|world, mut caster: Mut<Caster>| {
        let Ok((rc, tags, layers)) = caster.query.get(world) else {
            return vec![];
        };
        let Ok(ctx) = rc.single() else {
            return vec![];
        };
        let f = filter_args(filter, &layers);
        let tag = |e: Entity| tags.get(e).map_or(0, |c| c.tag);
        let colliders = &ctx.colliders.colliders;
        ctx.with_query_pipeline(f.query_filter(), |qp| match limit {
            None => {
                // the raw pipeline gives the collider handle: needed to tell a ray that
                // starts inside (`front` false)
                let ray = bevy_rapier3d::rapier::prelude::Ray::new(o, dir);
                qp.query_pipeline
                    .cast_ray_and_get_normal(&ray, max, f.solid)
                    .and_then(|(h, r)| {
                        let c = colliders.get(h)?;
                        let e = br::RapierContextColliders::entity_from_collider(c);
                        Some(hit_value(
                            e,
                            o + dir * r.time_of_impact,
                            r.normal,
                            r.time_of_impact,
                            dir,
                            tag(e),
                            !starts_inside(c, o),
                        ))
                    })
                    .into_iter()
                    .collect()
            }
            Some(n) => {
                let mut hits: Vec<(Entity, f32, Vec3, Vec3, bool)> = qp
                    .intersect_ray(o, dir, max, f.solid)
                    .map(|(e, c, h)| {
                        (e, h.time_of_impact, h.point, h.normal, !starts_inside(c, o))
                    })
                    .collect();
                hits.sort_by(|a, b| a.1.total_cmp(&b.1));
                hits.truncate(n);
                hits.into_iter()
                    .map(|(e, t, p, n, front)| hit_value(e, p, n, t, dir, tag(e), front))
                    .collect()
            }
        })
    })
}

fn set_impulse(world: &mut World, e: Entity, linear: Vec3, torque: Vec3) {
    if let Ok(mut em) = world.get_entity_mut(e) {
        let cur = em.get::<br::ExternalImpulse>().copied().unwrap_or_default();
        em.insert(br::ExternalImpulse {
            impulse: cur.impulse + linear,
            torque_impulse: cur.torque_impulse + torque,
        });
    }
}

fn velocity_of(world: &World, e: Entity) -> br::Velocity {
    world.get::<br::Velocity>(e).copied().unwrap_or_default()
}

static STATS_ON: AtomicBool = AtomicBool::new(false);
static CASTS: AtomicU64 = AtomicU64::new(0);
static CAST_NS: AtomicU64 = AtomicU64::new(0);

/// Turns the cost counting of `rapier::raycast` on or off (a measurement, off by default).
pub fn enable_stats(on: bool) {
    STATS_ON.store(on, Ordering::Relaxed);
}

/// The calls of `rapier::raycast` and the nanoseconds they took (the whole host call: reading the
/// arguments, the query, building the `Hit`) since the last call of this.
pub fn take_stats() -> (u64, u64) {
    (
        CASTS.swap(0, Ordering::Relaxed),
        CAST_NS.swap(0, Ordering::Relaxed),
    )
}

/// The module scripts call: `use rapier`.
pub struct RapierApi;

#[gobo::module(name = "rapier", ctx = HostCtx)]
impl RapierApi {
    /// The nearest collider the ray meets within `max_dist`, or none. `filter.groups` lists the layers the ray sees (empty: all), `filter.exclude` skips one entity, `filter.sensors` lets sensors stop it, and `filter.solid` makes a ray that starts inside a collider hit it at distance 0. The normal always faces the ray; `front` is false when the ray came from inside.
    #[gobo(values, sig = "(origin: Vec3, dir: Vec3, max_dist: float, filter: Filter) -> Hit?")]
    pub fn raycast(
        ctx: &mut HostCtx,
        origin: Value,
        dir: Value,
        max_dist: f64,
        filter: Value,
    ) -> Value {
        let started = STATS_ON.load(Ordering::Relaxed).then(Instant::now);
        let mut hits = cast_ray(
            ctx.world(),
            vec3_of(&origin),
            vec3_of(&dir),
            max_dist as f32,
            &filter,
            None,
        );
        let out = match hits.pop() {
            Some(h) => Value::Some(Box::new(h)),
            None => Value::None,
        };
        if let Some(t) = started {
            CASTS.fetch_add(1, Ordering::Relaxed);
            CAST_NS.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
        out
    }

    /// Every collider along the ray, nearest first, at most `limit` of them (a beam that passes through glass; a lit query).
    #[gobo(
        values,
        sig = "(origin: Vec3, dir: Vec3, max_dist: float, filter: Filter, limit: int) -> [Hit]"
    )]
    pub fn raycast_all(
        ctx: &mut HostCtx,
        origin: Value,
        dir: Value,
        max_dist: f64,
        filter: Value,
        limit: i64,
    ) -> Value {
        Value::List(cast_ray(
            ctx.world(),
            vec3_of(&origin),
            vec3_of(&dir),
            max_dist as f32,
            &filter,
            Some(limit.max(0) as usize),
        ))
    }

    /// Sweeps `shape` from `origin` along `dir` and returns the first collider it touches within `max_dist`: `dist` is how far the shape travelled, `point` and `normal` are on the thing hit.
    #[gobo(
        values,
        sig = "(shape: Shape, origin: Vec3, dir: Vec3, max_dist: float, filter: Filter) -> Hit?"
    )]
    pub fn shapecast(
        ctx: &mut HostCtx,
        shape: Value,
        origin: Value,
        dir: Value,
        max_dist: f64,
        filter: Value,
    ) -> Value {
        let (Some(shape), Some(dir)) = (shape_of(&shape), unit(vec3_of(&dir))) else {
            return Value::None;
        };
        let o = vec3_of(&origin);
        ctx.world()
            .resource_scope(|world, mut caster: Mut<Caster>| {
                let Ok((rc, tags, layers)) = caster.query.get(world) else {
                    return Value::None;
                };
                let Ok(c) = rc.single() else {
                    return Value::None;
                };
                let f = filter_args(&filter, &layers);
                let opts = ShapeCastOptions {
                    max_time_of_impact: max_dist as f32,
                    target_distance: 0.0,
                    stop_at_penetration: f.solid,
                    compute_impact_geometry_on_penetration: true,
                };
                let hit = c.with_query_pipeline(f.query_filter(), |qp| {
                    qp.cast_shape(o, Quat::IDENTITY, dir, &shape, opts)
                });
                match hit {
                    Some((e, h)) => {
                        let (p, n) = h
                            .details
                            .map(|d| (d.witness1, d.normal1))
                            .unwrap_or((o + dir * h.time_of_impact, -dir));
                        let tag = tags.get(e).map_or(0, |c| c.tag);
                        Value::Some(Box::new(hit_value(
                            e,
                            p,
                            n,
                            h.time_of_impact,
                            dir,
                            tag,
                            true,
                        )))
                    }
                    None => Value::None,
                }
            })
    }

    /// The entities whose colliders touch `shape` placed at `at` (no rotation).
    #[gobo(values, sig = "(shape: Shape, at: Vec3, filter: Filter) -> [Entity]")]
    pub fn overlap(ctx: &mut HostCtx, shape: Value, at: Value, filter: Value) -> Value {
        let Some(shape) = shape_of(&shape) else {
            return Value::List(vec![]);
        };
        let at = vec3_of(&at);
        ctx.world()
            .resource_scope(|world, mut caster: Mut<Caster>| {
                let Ok((rc, _tags, layers)) = caster.query.get(world) else {
                    return Value::List(vec![]);
                };
                let Ok(c) = rc.single() else {
                    return Value::List(vec![]);
                };
                let f = filter_args(&filter, &layers);
                let out: Vec<Value> = c.with_query_pipeline(f.query_filter(), |qp| {
                    qp.intersect_shape(at, Quat::IDENTITY, &shape)
                        .map(|(e, _)| entity_value(e))
                        .collect()
                });
                Value::List(out)
            })
    }

    /// The entities that are inside the sensor right now.
    #[gobo(values, sig = "(sensor: Entity) -> [Entity]")]
    pub fn sensed(ctx: &mut HostCtx, sensor: i64) -> Value {
        let s = entity_of(sensor);
        ctx.world()
            .resource_scope(|world, mut caster: Mut<Caster>| {
                let Ok((rc, _, _)) = caster.query.get(world) else {
                    return Value::List(vec![]);
                };
                let Ok(c) = rc.single() else {
                    return Value::List(vec![]);
                };
                Value::List(
                    c.intersection_pairs_with(s)
                        .filter(|(_, _, inside)| *inside)
                        .map(|(a, b, _)| entity_value(if a == s { b } else { a }))
                        .collect(),
                )
            })
    }

    /// The linear velocity of a body, in units per second.
    #[gobo(values, sig = "(e: Entity) -> Vec3")]
    pub fn velocity(ctx: &mut HostCtx, e: i64) -> Value {
        vec3_value(velocity_of(ctx.world(), entity_of(e)).linear)
    }

    /// Sets the linear velocity of a body.
    #[gobo(values, sig = "(e: Entity, v: Vec3)")]
    pub fn set_velocity(ctx: &mut HostCtx, e: i64, v: Value) {
        let (e, v) = (entity_of(e), vec3_of(&v));
        let world = ctx.world();
        let cur = velocity_of(world, e);
        if let Ok(mut em) = world.get_entity_mut(e) {
            em.insert(br::Velocity {
                linear: v,
                angular: cur.angular,
            });
        }
    }

    /// Sets the angular velocity of a body, radians per second around each axis.
    #[gobo(values, sig = "(e: Entity, w: Vec3)")]
    pub fn set_angular_velocity(ctx: &mut HostCtx, e: i64, w: Value) {
        let (e, w) = (entity_of(e), vec3_of(&w));
        let world = ctx.world();
        let cur = velocity_of(world, e);
        if let Ok(mut em) = world.get_entity_mut(e) {
            em.insert(br::Velocity {
                linear: cur.linear,
                angular: w,
            });
        }
    }

    /// A push, once: the velocity of the body changes by `impulse / mass`.
    #[gobo(values, sig = "(e: Entity, impulse: Vec3)")]
    pub fn apply_impulse(ctx: &mut HostCtx, e: i64, impulse: Value) {
        set_impulse(ctx.world(), entity_of(e), vec3_of(&impulse), Vec3::ZERO);
    }

    /// A twist, once.
    #[gobo(values, sig = "(e: Entity, impulse: Vec3)")]
    pub fn apply_torque_impulse(ctx: &mut HostCtx, e: i64, impulse: Value) {
        set_impulse(ctx.world(), entity_of(e), Vec3::ZERO, vec3_of(&impulse));
    }

    /// A force that keeps pushing every step until you set another (a thruster); `Vec3::zero()` stops it.
    #[gobo(values, sig = "(e: Entity, force: Vec3)")]
    pub fn set_force(ctx: &mut HostCtx, e: i64, force: Value) {
        let (e, f) = (entity_of(e), vec3_of(&force));
        if let Ok(mut em) = ctx.world().get_entity_mut(e) {
            let torque = em
                .get::<br::ExternalForce>()
                .map_or(Vec3::ZERO, |c| c.torque);
            em.insert(br::ExternalForce { force: f, torque });
        }
    }

    /// Moves a kinematic character by `desired` (a velocity, units per second) for `dt` seconds, sliding along what it meets and stopping at walls, and puts the entity there. `moved` is the displacement made, `grounded` says it stands on something, `hit` is what it ran into first. Uses the entity's `KinematicCharacterController` settings (defaults without one) and its `Collider`.
    #[gobo(values, sig = "(e: Entity, desired: Vec3, dt: float) -> Move")]
    pub fn move_and_slide(ctx: &mut HostCtx, e: i64, desired: Value, dt: f64) -> Value {
        let (e, movement) = (entity_of(e), vec3_of(&desired) * dt as f32);
        let r = move_character(ctx.world(), e, movement);
        Value::Struct(vec![
            ("moved".into(), vec3_value(r.0)),
            ("grounded".into(), Value::Bool(r.1)),
            (
                "hit".into(),
                match r.2 {
                    Some(h) => Value::Some(Box::new(entity_value(h))),
                    None => Value::None,
                },
            ),
        ])
    }

    /// The gravity of the world, units per second squared.
    #[gobo(values, sig = "() -> Vec3")]
    pub fn gravity(ctx: &mut HostCtx) -> Value {
        let w = ctx.world();
        let mut q = w.query_filtered::<&br::RapierConfiguration, With<br::DefaultRapierContext>>();
        vec3_value(q.iter(w).next().map_or(Vec3::ZERO, |c| c.gravity))
    }

    /// Sets the gravity of the world (a shooter in a plane: `Vec3::zero()`).
    #[gobo(values, sig = "(g: Vec3)")]
    pub fn set_gravity(ctx: &mut HostCtx, g: Value) {
        let g = vec3_of(&g);
        let w = ctx.world();
        let mut q =
            w.query_filtered::<&mut br::RapierConfiguration, With<br::DefaultRapierContext>>();
        for mut c in q.iter_mut(w) {
            c.gravity = g;
        }
    }

    /// Steps the simulation by a fixed `dt` seconds per frame (`0.0` goes back to the frame time, at most 1/60 s).
    pub fn set_timestep(ctx: &mut HostCtx, dt: f64) {
        let mode = if dt > 0.0 {
            br::TimestepMode::Fixed {
                dt: dt as f32,
                substeps: 1,
            }
        } else {
            br::TimestepMode::default()
        };
        ctx.world().insert_resource(mode);
    }

    /// Runs the simulation (`true`) or freezes it (`false`): queries and events still work while it is frozen.
    pub fn set_active(ctx: &mut HostCtx, on: bool) {
        let w = ctx.world();
        let mut q =
            w.query_filtered::<&mut br::RapierConfiguration, With<br::DefaultRapierContext>>();
        for mut c in q.iter_mut(w) {
            c.physics_pipeline_active = on;
        }
    }

    /// Draws the colliders, joints and contacts over the game (`true`), or stops (`false`).
    pub fn debug_draw(ctx: &mut HostCtx, on: bool) {
        crate::debug::set_debug(ctx.world(), on);
    }

    /// Is the debug draw on?
    pub fn debug_draw_on(ctx: &mut HostCtx) -> bool {
        debug_enabled(ctx.world())
    }
}

/// Moves the shape of `e` by `movement`, applies the result to its transform and reports
/// `(moved, grounded, first_hit)`.
fn move_character(world: &mut World, e: Entity, movement: Vec3) -> (Vec3, bool, Option<Entity>) {
    let none = (Vec3::ZERO, false, None);
    world.resource_scope(|world, mut caster: Mut<Caster>| {
        let (moved, grounded, first) = {
            let Ok((mut rc, bodies)) = caster.mover.get_mut(world) else {
                return none;
            };
            let Ok((shape, gt, settings, groups)) = bodies.get(e) else {
                return none;
            };
            let Ok(mut ctx) = rc.single_mut() else {
                return none;
            };
            let s = settings.cloned().unwrap_or_default();
            let (_, rot, pos) = gt.to_scale_rotation_translation();
            let options = br::MoveShapeOptions {
                up: s.up,
                offset: br::CharacterLength::Absolute(s.offset),
                slide: s.slide,
                autostep: (s.autostep_height > 0.0).then_some(br::CharacterAutostep {
                    max_height: br::CharacterLength::Absolute(s.autostep_height),
                    min_width: br::CharacterLength::Absolute(s.autostep_min_width),
                    include_dynamic_bodies: false,
                }),
                max_slope_climb_angle: s.max_slope_climb.to_radians(),
                min_slope_slide_angle: s.min_slope_slide.to_radians(),
                apply_impulse_to_dynamic_bodies: s.push_dynamic_bodies,
                snap_to_ground: (s.snap_to_ground > 0.0)
                    .then_some(br::CharacterLength::Absolute(s.snap_to_ground)),
                ..default()
            };
            let mut filter = br::QueryFilter::default();
            filter.flags |= br::QueryFilterFlags::EXCLUDE_SENSORS;
            filter.exclude_collider = Some(e);
            filter.exclude_rigid_body = Some(e);
            filter.groups = groups.copied();
            let mut first = None;
            let out = ctx.move_shape(movement, shape, pos, rot, s.mass, &options, filter, |c| {
                if first.is_none() {
                    first = Some(c.entity);
                }
            });
            (out.effective_translation, out.grounded, first)
        };
        // the entity goes there: a world displacement as a change of the local translation
        if let Some(mut tf) = world.get_mut::<Transform>(e) {
            tf.translation += moved;
        }
        (moved, grounded, first)
    })
}

/// A collider component of an entity as a Rapier shape (what `shape_of` does for a script's).
pub fn shape_of_collider(c: &Collider, mesh: Option<&Mesh>) -> Option<br::Collider> {
    sync::make_shape(c, mesh).ok()
}
