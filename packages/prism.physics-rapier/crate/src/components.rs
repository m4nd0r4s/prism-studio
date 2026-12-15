//! The components a level author puts on an entity (Studio: Add Component, Properties; scenes and
//! prefabs). They are plain reflected data; `sync.rs` turns them into `bevy_rapier3d`'s.
use bevy::prelude::*;

/// How a body moves.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BodyKind {
    /// Pushed by forces and gravity, stopped by everything.
    #[default]
    Dynamic,
    /// Moved by you (its `Transform`, or a script) and pushing dynamic bodies; no forces act on it.
    Kinematic,
    /// Never moves.
    Fixed,
}

/// A rigid body: gives the entity a place in the simulation.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct RapierBody {
    pub kind: BodyKind,
    /// 1 is normal gravity, 0 floats, negative falls up.
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    /// Keep the body upright: it cannot rotate (a character capsule).
    pub lock_rotation: bool,
    /// Let the body go to sleep when it comes to rest.
    pub can_sleep: bool,
}

impl Default for RapierBody {
    fn default() -> Self {
        RapierBody {
            kind: BodyKind::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            lock_rotation: false,
            can_sleep: true,
        }
    }
}

/// The shape of a collider, in the entity's own units (the `Transform` scale multiplies it).
#[derive(Reflect, Clone, Copy, Debug, PartialEq)]
pub enum ColliderShape {
    /// A box: half of its size on each axis.
    Cuboid {
        half_extents: Vec3,
    },
    Ball {
        radius: f32,
    },
    /// A capsule standing on y: the half height of the straight part, and the radius.
    Capsule {
        half_height: f32,
        radius: f32,
    },
    Cylinder {
        half_height: f32,
        radius: f32,
    },
    Cone {
        half_height: f32,
        radius: f32,
    },
    /// The convex hull of the entity's `Mesh3d`: cheap, good for moving things.
    ConvexMesh,
    /// The entity's `Mesh3d` as it is, triangle by triangle: exact, for static level geometry
    /// (it does not make a sensor, and a dynamic body cannot be one).
    TriMesh,
}

impl Default for ColliderShape {
    fn default() -> Self {
        ColliderShape::Cuboid {
            half_extents: Vec3::splat(0.5),
        }
    }
}

/// A collider: the shape that bumps into other colliders or, as a sensor, only tells you that it
/// was entered.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Collider {
    pub shape: ColliderShape,
    /// Where the shape is, from the entity's origin.
    pub offset: Vec3,
    /// A sensor does not push or stop anything: it reports who is inside
    /// (`EnterSensor` / `ExitSensor`, `rapier::sensed`).
    pub sensor: bool,
    /// Mass per volume (a body's mass comes from its colliders). Ignored by sensors.
    pub density: f32,
    /// A number you choose, returned in the `tag` of a `Hit` (what kind of thing this is).
    pub tag: u32,
    /// Send `CollisionStarted` / `CollisionEnded` (always on for a sensor). Off saves work for
    /// scenery.
    pub events: bool,
}

impl Default for Collider {
    fn default() -> Self {
        Collider {
            shape: ColliderShape::default(),
            offset: Vec3::ZERO,
            sensor: false,
            density: 1.0,
            tag: 0,
            events: true,
        }
    }
}

/// How two coefficients (friction, restitution) of colliders in contact are mixed into one.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Combine {
    #[default]
    Average,
    Min,
    Multiply,
    Max,
}

/// How much a collider grips what it slides on.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct RapierFriction {
    pub coefficient: f32,
    pub combine: Combine,
}

impl Default for RapierFriction {
    fn default() -> Self {
        RapierFriction {
            coefficient: 0.5,
            combine: Combine::Average,
        }
    }
}

/// How bouncy a collider is: 0 stops dead, 1 bounces back with all its speed.
#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
pub struct RapierRestitution {
    pub coefficient: f32,
    pub combine: Combine,
}

/// The velocity a body starts with. (Afterwards the simulation owns it: read and write it with
/// `rapier::velocity` and `rapier::set_velocity`.)
#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
pub struct RapierVelocity {
    pub linear: Vec3,
    /// Radians per second around each axis.
    pub angular: Vec3,
}

/// Which layers a collider is on and which it touches. The names come from the project's
/// `*.layers.ron` file; an empty list means all layers.
#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Component, Default)]
pub struct RapierGroups {
    /// The layers this collider belongs to.
    pub member_of: Vec<String>,
    /// The layers it collides with (and that `raycast` and the other queries can see it on).
    pub collides_with: Vec<String>,
}

/// Continuous collision detection: a fast body is stopped by a thin wall instead of passing
/// through it. Costs more, so only on what needs it (bullets).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct RapierCcd {
    pub enabled: bool,
}

impl Default for RapierCcd {
    fn default() -> Self {
        RapierCcd { enabled: true }
    }
}

/// The kinds of joint.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JointKind {
    /// Glues two bodies together.
    #[default]
    Fixed,
    /// A hinge around `axis`.
    Revolute,
    /// A slider along `axis`.
    Prismatic,
}

/// A joint between this body and `other`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Joint {
    pub kind: JointKind,
    /// The body it is joined to.
    pub other: Entity,
    /// The joint's place on this body (local).
    pub anchor: Vec3,
    /// The joint's place on the other body (local).
    pub other_anchor: Vec3,
    /// The hinge axis or the slide direction (local, both bodies).
    pub axis: Vec3,
    /// Limit the movement to `limit_min..limit_max` (radians for a hinge, units for a slider).
    pub limited: bool,
    pub limit_min: f32,
    pub limit_max: f32,
}

impl Default for Joint {
    fn default() -> Self {
        Joint {
            kind: JointKind::Fixed,
            other: Entity::PLACEHOLDER,
            anchor: Vec3::ZERO,
            other_anchor: Vec3::ZERO,
            axis: Vec3::Y,
            limited: false,
            limit_min: 0.0,
            limit_max: 0.0,
        }
    }
}

/// The settings of `rapier::move_and_slide` for this entity (it also needs a `Collider`).
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct KinematicCharacterController {
    /// A gap kept between the character and what it touches.
    pub offset: f32,
    pub up: Vec3,
    /// Slide along walls instead of stopping at them.
    pub slide: bool,
    /// The steepest slope it climbs, in degrees.
    pub max_slope_climb: f32,
    /// A slope steeper than this makes it slide down, in degrees.
    pub min_slope_slide: f32,
    /// Stay on the ground going down slopes and steps smaller than this (0 turns it off).
    pub snap_to_ground: f32,
    /// Walk up steps this high (0 turns it off).
    pub autostep_height: f32,
    /// The narrowest ledge it steps onto.
    pub autostep_min_width: f32,
    /// Push dynamic bodies out of the way.
    pub push_dynamic_bodies: bool,
    /// Mass used when it pushes.
    pub mass: f32,
}

impl Default for KinematicCharacterController {
    fn default() -> Self {
        KinematicCharacterController {
            offset: 0.01,
            up: Vec3::Y,
            slide: true,
            max_slope_climb: 45.0,
            min_slope_slide: 30.0,
            snap_to_ground: 0.2,
            autostep_height: 0.0,
            autostep_min_width: 0.1,
            push_dynamic_bodies: true,
            mass: 1.0,
        }
    }
}

/// Registers every component for reflection (scenes, the Studio).
pub fn register_types(app: &mut App) {
    app.register_type::<BodyKind>()
        .register_type::<RapierBody>()
        .register_type::<ColliderShape>()
        .register_type::<Collider>()
        .register_type::<Combine>()
        .register_type::<RapierFriction>()
        .register_type::<RapierRestitution>()
        .register_type::<RapierVelocity>()
        .register_type::<RapierGroups>()
        .register_type::<RapierCcd>()
        .register_type::<JointKind>()
        .register_type::<Joint>()
        .register_type::<KinematicCharacterController>();
}
