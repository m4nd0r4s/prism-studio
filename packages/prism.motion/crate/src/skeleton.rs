//! The bones on screen: one entity each, placed straight in the world every frame.
use crate::bone::COUNT;
use crate::library::Mark;
use crate::motion::{Motion, face_towards};
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;

/// One bone of a body. It has no `Transform`: its place comes from the [`Motion`].
#[derive(Component)]
pub struct Joint;

/// The mesh of every body is already in its rest pose, so all of them share one set of bind poses.
#[derive(Resource)]
pub(crate) struct RestPose(Handle<SkinnedMeshInverseBindposes>);

impl FromWorld for RestPose {
    fn from_world(world: &mut World) -> Self {
        let mut poses = world.resource_mut::<Assets<SkinnedMeshInverseBindposes>>();
        RestPose(poses.add(SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY; COUNT])))
    }
}

/// Every [`Motion`] gets bones of its own. The mesh must be skinned to [`crate::bone::NAMES`], at rest.
pub(crate) fn add_bones(mut commands: Commands, rest: Res<RestPose>, bodies: Query<Entity, (With<Motion>, Without<SkinnedMesh>)>) {
    for body in &bodies {
        let joints = (0..COUNT).map(|_| commands.spawn((Joint, GlobalTransform::default(), ChildOf(body))).id()).collect();
        commands.entity(body).insert(SkinnedMesh { inverse_bindposes: rest.0.clone(), joints });
    }
}

/// A moment of a clip went by on `entity`. Scripts get it as the event `MotionMark`.
#[derive(Message, Clone, Copy, Debug)]
pub struct MotionMark {
    pub entity: Entity,
    pub clip: usize,
    pub mark: Mark,
}

pub(crate) fn pose(
    time: Res<Time>,
    mut bodies: Query<(Entity, &mut Motion, &SkinnedMesh, &Transform)>,
    places: Query<&Transform>,
    mut joints: Query<&mut GlobalTransform, With<Joint>>,
    mut marks: MessageWriter<MotionMark>,
) {
    let dt = time.delta_secs().min(0.1);
    for (entity, mut motion, skin, at) in &mut bodies {
        let front = at.rotation * Vec3::Z;
        let heading = front.x.atan2(front.z);
        if let Some(target) = motion.look_at {
            motion.face = match places.get(target) {
                Ok(there) => face_towards(heading, (there.translation - at.translation).xz()),
                Err(_) => Vec2::ZERO,
            };
        }
        let frame = motion.step(dt, heading, at.scale.y, |clip, mark| {
            marks.write(MotionMark { entity, clip, mark });
        });
        let world = at.compute_affine();
        for (joint, matrix) in skin.joints.iter().zip(motion.rig().skin(&frame)) {
            if let Ok(mut place) = joints.get_mut(*joint) {
                *place = GlobalTransform::from(world * matrix);
            }
        }
    }
}
