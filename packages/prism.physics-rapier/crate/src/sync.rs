//! Turns the author's components (`components.rs`) into `bevy_rapier3d`'s, when they appear or
//! change. The simulation itself is `bevy_rapier3d`'s: this is only the mapping.
use crate::components::*;
use crate::layers::RapierLayers;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy_rapier3d::prelude as br;

/// A mesh collider whose mesh was not loaded yet: tried again every frame until it is.
#[derive(Component)]
pub struct MeshPending;

fn combine(c: Combine) -> br::CoefficientCombineRule {
    match c {
        Combine::Average => br::CoefficientCombineRule::Average,
        Combine::Min => br::CoefficientCombineRule::Min,
        Combine::Multiply => br::CoefficientCombineRule::Multiply,
        Combine::Max => br::CoefficientCombineRule::Max,
    }
}

/// The vertices and triangles of a mesh, in its own space.
pub fn mesh_geometry(mesh: &Mesh) -> Option<(Vec<Vec3>, Vec<[u32; 3]>)> {
    let VertexAttributeValues::Float32x3(pos) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else {
        return None;
    };
    let verts: Vec<Vec3> = pos.iter().map(|p| Vec3::from(*p)).collect();
    let tris: Vec<[u32; 3]> = match mesh.indices()? {
        Indices::U16(i) => i
            .chunks_exact(3)
            .map(|c| [c[0] as u32, c[1] as u32, c[2] as u32])
            .collect(),
        Indices::U32(i) => i.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
    };
    Some((verts, tris))
}

#[derive(Debug)]
pub enum ShapeError {
    NoMesh,
    Invalid(String),
}

/// The Rapier shape of a collider, or why there is none (a mesh that is not loaded yet).
pub fn make_shape(c: &Collider, mesh: Option<&Mesh>) -> Result<br::Collider, ShapeError> {
    let shape = match c.shape {
        ColliderShape::Cuboid { half_extents: h } => br::Collider::cuboid(h.x, h.y, h.z),
        ColliderShape::Ball { radius } => br::Collider::ball(radius),
        ColliderShape::Capsule {
            half_height,
            radius,
        } => br::Collider::capsule_y(half_height, radius),
        ColliderShape::Cylinder {
            half_height,
            radius,
        } => br::Collider::cylinder(half_height, radius),
        ColliderShape::Cone {
            half_height,
            radius,
        } => br::Collider::cone(half_height, radius),
        ColliderShape::ConvexMesh => {
            let (v, _) = mesh_geometry(mesh.ok_or(ShapeError::NoMesh)?)
                .ok_or(ShapeError::Invalid("the mesh has no positions".into()))?;
            br::Collider::convex_hull(&v)
                .ok_or(ShapeError::Invalid("no convex hull for that mesh".into()))?
        }
        ColliderShape::TriMesh => {
            let (v, t) = mesh_geometry(mesh.ok_or(ShapeError::NoMesh)?)
                .ok_or(ShapeError::Invalid("the mesh has no triangles".into()))?;
            br::Collider::trimesh(v, t)
                .map_err(|e| ShapeError::Invalid(format!("trimesh: {e:?}")))?
        }
    };
    Ok(if c.offset == Vec3::ZERO {
        shape
    } else {
        br::Collider::compound(vec![(c.offset, Quat::IDENTITY, shape)])
    })
}

pub fn sync_bodies(
    mut commands: Commands,
    changed: Query<(Entity, &RapierBody), Changed<RapierBody>>,
    mut removed: RemovedComponents<RapierBody>,
) {
    for (e, b) in &changed {
        let mut em = commands.entity(e);
        em.insert((
            match b.kind {
                BodyKind::Dynamic => br::RigidBody::Dynamic,
                BodyKind::Kinematic => br::RigidBody::KinematicPositionBased,
                BodyKind::Fixed => br::RigidBody::Fixed,
            },
            br::GravityScale(b.gravity_scale),
            br::Damping {
                linear_damping: b.linear_damping,
                angular_damping: b.angular_damping,
            },
            if b.can_sleep {
                br::Sleeping::default()
            } else {
                br::Sleeping::disabled()
            },
        ));
        if b.lock_rotation {
            em.insert(br::LockedAxes::ROTATION_LOCKED);
        } else {
            em.remove::<br::LockedAxes>();
        }
    }
    for e in removed.read() {
        if let Ok(mut em) = commands.get_entity(e) {
            em.remove::<(br::RigidBody, br::GravityScale, br::Damping, br::Sleeping)>();
        }
    }
}

pub fn sync_colliders(
    mut commands: Commands,
    meshes: Option<Res<Assets<Mesh>>>,
    q: Query<(Entity, &Collider, Option<&Mesh3d>), Or<(Changed<Collider>, With<MeshPending>)>>,
    mut removed: RemovedComponents<Collider>,
) {
    for (e, c, mesh) in &q {
        let mesh_ref = mesh.and_then(|m| meshes.as_ref().and_then(|a| a.get(&m.0)));
        let shape = match make_shape(c, mesh_ref) {
            Ok(s) => s,
            Err(ShapeError::NoMesh) => {
                // the mesh arrives later (a handle that is still loading)
                commands.entity(e).insert(MeshPending);
                continue;
            }
            Err(ShapeError::Invalid(why)) => {
                warn!("prism.physics-rapier: collider of {e}: {why}");
                commands.entity(e).remove::<MeshPending>();
                continue;
            }
        };
        let mut em = commands.entity(e);
        em.remove::<MeshPending>();
        em.insert((
            shape,
            br::ColliderMassProperties::Density(c.density.max(0.0)),
            br::ActiveCollisionTypes::all(),
        ));
        if c.sensor {
            em.insert(br::Sensor);
        } else {
            em.remove::<br::Sensor>();
        }
        if c.sensor || c.events {
            em.insert(br::ActiveEvents::COLLISION_EVENTS);
        } else {
            em.remove::<br::ActiveEvents>();
        }
    }
    for e in removed.read() {
        if let Ok(mut em) = commands.get_entity(e) {
            em.remove::<(
                br::Collider,
                br::Sensor,
                br::ActiveEvents,
                br::ActiveCollisionTypes,
                br::ColliderMassProperties,
                MeshPending,
            )>();
        }
    }
}

pub fn sync_surface(
    mut commands: Commands,
    friction: Query<(Entity, &RapierFriction), Changed<RapierFriction>>,
    restitution: Query<(Entity, &RapierRestitution), Changed<RapierRestitution>>,
    ccd: Query<(Entity, &RapierCcd), Changed<RapierCcd>>,
    velocity: Query<(Entity, &RapierVelocity), Changed<RapierVelocity>>,
) {
    for (e, f) in &friction {
        commands.entity(e).insert(br::Friction {
            coefficient: f.coefficient,
            combine_rule: combine(f.combine),
        });
    }
    for (e, r) in &restitution {
        commands.entity(e).insert(br::Restitution {
            coefficient: r.coefficient,
            combine_rule: combine(r.combine),
        });
    }
    for (e, c) in &ccd {
        commands.entity(e).insert(br::Ccd { enabled: c.enabled });
    }
    for (e, v) in &velocity {
        commands.entity(e).insert(br::Velocity {
            linear: v.linear,
            angular: v.angular,
        });
    }
}

/// The collision groups of a collider, from the layer names.
pub fn groups_of(g: &RapierGroups, layers: &RapierLayers) -> br::CollisionGroups {
    let (m, bad_m) = layers.mask(&g.member_of);
    let (f, bad_f) = if g.collides_with.is_empty() {
        (layers.partners(&g.member_of), Vec::new())
    } else {
        layers.mask(&g.collides_with)
    };
    for n in bad_m.iter().chain(&bad_f) {
        warn!(
            "prism.physics-rapier: `{n}` is not a layer (layers file: {:?})",
            layers.source
        );
    }
    br::CollisionGroups::new(
        br::Group::from_bits_truncate(m),
        br::Group::from_bits_truncate(f),
    )
}

pub fn sync_groups(
    mut commands: Commands,
    layers: Res<RapierLayers>,
    changed: Query<(Entity, &RapierGroups), Changed<RapierGroups>>,
    all: Query<(Entity, &RapierGroups)>,
    mut removed: RemovedComponents<RapierGroups>,
) {
    if layers.is_changed() && !layers.is_added() {
        for (e, g) in &all {
            commands.entity(e).insert(groups_of(g, &layers));
        }
        return;
    }
    for (e, g) in &changed {
        commands.entity(e).insert(groups_of(g, &layers));
    }
    for e in removed.read() {
        if let Ok(mut em) = commands.get_entity(e) {
            em.remove::<br::CollisionGroups>();
        }
    }
}

pub fn sync_joints(
    mut commands: Commands,
    changed: Query<(Entity, &Joint), Changed<Joint>>,
    mut removed: RemovedComponents<Joint>,
) {
    for (e, j) in &changed {
        if j.other == Entity::PLACEHOLDER {
            continue;
        }
        let axis = j.axis.try_normalize().unwrap_or(Vec3::Y);
        let joint: br::TypedJoint = match j.kind {
            JointKind::Fixed => br::FixedJointBuilder::new()
                .local_anchor1(j.anchor)
                .local_anchor2(j.other_anchor)
                .into(),
            JointKind::Revolute => {
                let mut b = br::RevoluteJointBuilder::new(axis)
                    .local_anchor1(j.anchor)
                    .local_anchor2(j.other_anchor);
                if j.limited {
                    b = b.limits([j.limit_min, j.limit_max]);
                }
                b.into()
            }
            JointKind::Prismatic => {
                let mut b = br::PrismaticJointBuilder::new(axis)
                    .local_anchor1(j.anchor)
                    .local_anchor2(j.other_anchor);
                if j.limited {
                    b = b.limits([j.limit_min, j.limit_max]);
                }
                b.into()
            }
        };
        commands
            .entity(e)
            .insert(br::ImpulseJoint::new(j.other, joint));
    }
    for e in removed.read() {
        if let Ok(mut em) = commands.get_entity(e) {
            em.remove::<br::ImpulseJoint>();
        }
    }
}
