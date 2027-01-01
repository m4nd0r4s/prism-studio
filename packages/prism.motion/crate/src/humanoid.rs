//! A body from a scene, without Rust: [`Humanoid`] makes the [`Motion`], [`HumanoidSkin`] marks the meshes that follow its
//! bones, [`BoneSocket`] puts a thing (a lantern, a hat) on one of them.
use crate::bone::{self, COUNT};
use crate::library::library;
use crate::motion::Motion;
use crate::rig::{Hold, Rig};
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use std::sync::Arc;

/// Gives this entity a [`Motion`]. The body faces +Z. It may hang from something that moves (a boat).
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component, Default)]
#[require(Transform, Visibility)]
pub struct Humanoid {
    /// Where the joints are at rest, in the order of [`bone::NAMES`] (27, or 29 with the two items). Empty for a plain adult of 1.75 m.
    pub joints: Vec<Vec3>,
    /// The clip it does at rest, by its name in scripts (`Idle`, `SittingIdle`).
    pub idle: String,
    /// Where in that clip it begins (0 to 1). A crowd with one phase moves as one; give each its own.
    pub phase: f32,
    /// How fast it plays the clips at rest: 1 as recorded.
    pub rate: f32,
    /// The trunk leans when speeding up, when stopping and into the turns.
    pub leans: bool,
    /// Sends `MotionMark` for footsteps too.
    pub steps: bool,
}

impl Default for Humanoid {
    fn default() -> Self {
        Self { joints: vec![], idle: "Idle".into(), phase: 0.0, rate: 1.0, leans: true, steps: false }
    }
}

/// The mesh of this entity is skinned to [`bone::NAMES`] and follows the nearest [`Motion`] above it. One body can have many of them,
/// one for each material.
#[derive(Component, Reflect, Default, Clone, Debug)]
#[reflect(Component, Default)]
pub struct HumanoidSkin;

/// A child of a body that follows one of its bones: something carried or worn. Meshes and lights can hang from it.
#[derive(Component, Reflect, Clone, Debug)]
#[reflect(Component, Default)]
#[require(Transform, Visibility)]
pub struct BoneSocket {
    /// One of [`bone::NAMES`]: `handR`, `head`, `chest`.
    pub bone: String,
    /// From the joint, in the space of the body at rest.
    pub offset: Vec3,
    /// Does not turn with the bone: a lantern hangs.
    pub upright: bool,
}

impl Default for BoneSocket {
    fn default() -> Self {
        Self { bone: "handR".into(), offset: Vec3::ZERO, upright: false }
    }
}

/// The joints of a plain adult, 1.75 m, arms half down.
pub fn adult() -> [Vec3; COUNT] {
    let mut joints = [Vec3::ZERO; COUNT];
    for (i, y) in [(0, 0.95), (1, 1.05), (2, 1.25), (3, 1.48), (4, 1.58)] {
        joints[i].y = y;
    }
    for (first, side) in [(5, 1.0), (16, -1.0)] {
        for (k, (x, y, z)) in [
            (0.18, 1.42, 0.0), (0.36, 1.22, 0.0), (0.54, 1.02, 0.0), (0.6, 0.95, 0.0), (0.63, 0.91, 0.0), (0.57, 1.0, 0.04), (0.59, 0.97, 0.06),
            (0.1, 0.9, 0.0), (0.1, 0.5, 0.0), (0.1, 0.08, 0.0), (0.1, 0.02, 0.14),
        ]
        .into_iter()
        .enumerate()
        {
            joints[first + k] = Vec3::new(x * side, y, z);
        }
    }
    joints[27] = joints[8];
    joints[28] = joints[19];
    joints
}

pub(crate) fn make(mut commands: Commands, bodies: Query<(Entity, &Humanoid), Without<Motion>>) {
    for (entity, body) in &bodies {
        let mut joints = adult();
        match body.joints.len() {
            0 => {}
            n if n == COUNT || n == bone::MOVED => {
                joints[..n].copy_from_slice(&body.joints);
                if n == bone::MOVED {
                    joints[27] = joints[8];
                    joints[28] = joints[19];
                }
            }
            n => error!("prism.motion: a Humanoid has {n} joints, not {} or {COUNT}: a plain adult moves instead", bone::MOVED),
        }
        let mut motion = Motion::new(Arc::new(Rig::new(joints, [Hold::Hand(Quat::IDENTITY); 2], library())));
        motion.leans = body.leans;
        motion.steps = body.steps;
        motion.phase = body.phase;
        motion.idle_rate = body.rate;
        match library().clips.iter().position(|c| c.script_name() == body.idle) {
            Some(clip) => motion.set_idle(clip, body.phase),
            None => error!("prism.motion: there is no clip `{}`", body.idle),
        }
        commands.entity(entity).insert(motion);
    }
}

pub(crate) fn dress(
    mut commands: Commands,
    skins: Query<Entity, (With<HumanoidSkin>, Without<SkinnedMesh>)>,
    above: Query<&ChildOf>,
    bodies: Query<&SkinnedMesh, With<Motion>>,
) {
    for skin in &skins {
        // the bones may come a frame later
        if let Some(bones) = above.iter_ancestors(skin).find_map(|e| bodies.get(e).ok()) {
            commands.entity(skin).insert(bones.clone());
        }
    }
}

pub(crate) fn place_sockets(bodies: Query<&Motion>, mut sockets: Query<(&BoneSocket, &ChildOf, &mut Transform)>) {
    for (socket, body, mut at) in &mut sockets {
        let Ok(motion) = bodies.get(body.parent()) else { continue };
        let Some(number) = bone::NAMES.iter().position(|n| *n == socket.bone) else { continue };
        let Some((place, turn)) = motion.bone(number, socket.offset) else { continue };
        at.translation = place;
        at.rotation = if socket.upright { Quat::IDENTITY } else { turn };
    }
}
