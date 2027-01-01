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
    mut bodies: Query<(Entity, &mut Motion, &SkinnedMesh)>,
    places: TransformHelper,
    mut joints: Query<&mut GlobalTransform, With<Joint>>,
    mut marks: MessageWriter<MotionMark>,
) {
    let dt = time.delta_secs().min(0.1);
    for (entity, mut motion, skin) in &mut bodies {
        // from the transforms of this frame: what carries the body may just have moved
        let Ok(world) = places.compute_global_transform(entity) else { continue };
        let (at, world) = (world.compute_transform(), world.affine());
        let front = at.rotation * Vec3::Z;
        let heading = front.x.atan2(front.z);
        if let Some(target) = motion.look_at {
            motion.face = match places.compute_global_transform(target) {
                Ok(there) => face_towards(heading, (there.translation() - at.translation).xz()),
                Err(_) => Vec2::ZERO,
            };
        }
        let frame = motion.step(dt, heading, at.scale.y, |clip, mark| {
            marks.write(MotionMark { entity, clip, mark });
        });
        let inside = world.inverse();
        let mut reach = [None; 2];
        for (side, to) in reach.iter_mut().enumerate() {
            let goal = motion.reach[side].and_then(|e| places.compute_global_transform(e).ok());
            let (last, k) = motion.grip[side];
            // a hand that lets go comes back from where it was
            let place = goal.map_or(last, |g| inside.transform_point3(g.translation()));
            let k = (k + if goal.is_some() { dt } else { -dt } / 0.3).clamp(0.0, 1.0);
            motion.grip[side] = (place, k);
            if k > 0.0 && place.is_finite() {
                *to = Some((place, k * k * (3.0 - 2.0 * k)));
            }
        }
        let pose = motion.rig().skin_reaching(&frame, reach);
        motion.placed = Some(pose);
        for (joint, matrix) in skin.joints.iter().zip(pose) {
            if let Ok(mut place) = joints.get_mut(*joint) {
                *place = GlobalTransform::from(world * matrix);
            }
        }
    }
}
