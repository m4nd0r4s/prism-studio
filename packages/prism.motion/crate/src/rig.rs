//! One body: where its joints are at rest, and how a [`Frame`] becomes skin matrices for it.
use crate::bone::{self, COUNT, MOVED};
use crate::library::{Clip, Frame, Library};
use bevy::math::{Affine3A, Mat3A, Vec3A};
use bevy::prelude::*;

/// How an item sits in the hand that carries it.
#[derive(Clone, Copy, Debug)]
pub enum Hold {
    /// Turns with the hand (a blade). The turn is from the item at rest to a hand in the T-pose.
    Hand(Quat),
    /// Stays upright and turns only with the chest (a shield, a lute).
    Chest(Quat),
    /// Upright like `Chest` until a clip strikes with it, then it turns like `Hand` (a staff, a spear).
    Staff { upright: Quat, struck: Quat },
}

impl Hold {
    /// An item whose own up and front point to `up` and `front` once held.
    pub fn facing(up: Vec3, front: Vec3) -> Quat {
        let up = up.normalize();
        let front = (front - up * front.dot(up)).normalize();
        Quat::from_mat3(&Mat3::from_cols(up.cross(front), up, front))
    }
}

/// One body, ready to move. All in character space, before the scale of its `Transform`: feet at 0, face to +Z.
pub struct Rig {
    rest: [Vec3A; COUNT],
    /// From this body's rest to the T-pose.
    align: [Quat; COUNT],
    holds: [Hold; 2],
}

impl Rig {
    /// `joints` at rest in the order of [`bone::NAMES`]; `holds` for the items of the left and the right hand.
    pub fn new(joints: [Vec3; COUNT], holds: [Hold; 2], library: &Library) -> Rig {
        let rest = joints.map(Vec3A::from);
        let mut align = [Quat::IDENTITY; COUNT];
        for i in 0..MOVED {
            align[i] = match library.reference.get(bone::NAMES[i]) {
                // a bone with a direction of its own points to the next one
                Some(to) => Quat::from_rotation_arc(Vec3::from((rest[i + 1] - rest[i]).normalize()), Vec3::from(*to).normalize()),
                // the soles are flat in both
                None if bone::is_leg(i) => Quat::IDENTITY,
                None => bone::PARENT[i].map_or(Quat::IDENTITY, |p| align[p]),
            };
        }
        Rig { rest, align, holds }
    }

    /// Metres per second, before the body's scale, at which the feet of a clip do not slide.
    pub fn natural_speed(&self, clip: &Clip) -> f32 {
        clip.speed * self.rest[bone::HIPS].y
    }

    /// Skin matrices: where each bone takes the vertices of the rest mesh.
    pub fn skin(&self, frame: &Frame) -> [Affine3A; COUNT] {
        let hip = self.rest[bone::HIPS].y;
        let mut turn = [Quat::IDENTITY; COUNT];
        let mut at = [Vec3A::ZERO; COUNT];
        for i in 0..COUNT {
            turn[i] = if i < MOVED {
                frame.turn[i] * self.align[i]
            } else {
                let hand = |q: Quat| frame.turn[bone::PARENT[i].unwrap()] * q;
                let chest = |q: Quat| Quat::IDENTITY.slerp(frame.turn[bone::CHEST], 0.6) * q;
                match self.holds[i - MOVED] {
                    Hold::Hand(q) => hand(q),
                    Hold::Chest(q) => chest(q),
                    Hold::Staff { upright, struck } => chest(upright).slerp(hand(struck), frame.swing),
                }
            };
            at[i] = match bone::PARENT[i] {
                None => self.rest[i] + Vec3A::from(frame.hips) * hip,
                Some(p) => at[p] + turn[p] * (self.rest[i] - self.rest[p]),
            };
        }
        // other legs than the recorded ones: put the lower foot where it was
        let low = [bone::FOOT_L, bone::TOE_L, bone::FOOT_R, bone::TOE_R]
            .iter()
            .map(|&b| at[b].y - self.rest[b].y)
            .fold(f32::MAX, f32::min);
        let up = Vec3A::Y * (frame.clear * hip - low);
        std::array::from_fn(|i| {
            let matrix3 = Mat3A::from_quat(turn[i]);
            Affine3A { matrix3, translation: at[i] + up - matrix3 * self.rest[i] }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;

    /// A plain adult, 1.75 m, arms half down.
    pub fn adult() -> Rig {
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
        Rig::new(joints, [Hold::Hand(Quat::IDENTITY); 2], library())
    }

    #[test]
    fn bodies_stand_on_the_ground_in_every_clip() {
        let (library, rig) = (library(), adult());
        for (number, clip) in library.clips.iter().enumerate() {
            for k in 0..10 {
                let frame = library.sample(number, k as f32 / 10.0);
                let skin = rig.skin(&frame);
                let at = |b: usize| skin[b].transform_point3a(rig.rest[b]);
                let low = [bone::FOOT_L, bone::TOE_L, bone::FOOT_R, bone::TOE_R].iter().map(|&b| at(b).y - rig.rest[b].y).fold(f32::MAX, f32::min);
                assert!((low - frame.clear * 0.95).abs() < 1e-3, "{}: {low}", clip.name);
                assert!(skin.iter().all(|m| m.is_finite()));
                if clip.name == "Walk_Loop" {
                    assert!(at(bone::HAND_L).x > 0.1 && at(bone::HAND_R).x < -0.1 && at(bone::HEAD).y > 1.3);
                }
            }
        }
    }
}
