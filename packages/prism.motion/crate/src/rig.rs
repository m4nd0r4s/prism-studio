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
        self.skin_reaching(frame, [None; 2])
    }

    /// Where a joint is at rest.
    pub fn rest(&self, bone: usize) -> Vec3 {
        self.rest[bone].into()
    }

    /// The same, with the wrists taken to places in the space of the body: the left and the right one, each with how much of the way
    /// it goes (0 to 1). The elbows bend where the clip has them.
    pub fn skin_reaching(&self, frame: &Frame, reach: [Option<(Vec3, f32)>; 2]) -> [Affine3A; COUNT] {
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
        for (first, goal) in [bone::ARM_L, bone::ARM_R].into_iter().zip(reach) {
            if let Some((goal, k)) = goal {
                let wrist = at[first + 2].lerp(Vec3A::from(goal) - up, k.clamp(0.0, 1.0));
                self.bend(first, wrist, &mut at, &mut turn);
            }
        }
        std::array::from_fn(|i| {
            let matrix3 = Mat3A::from_quat(turn[i]);
            Affine3A { matrix3, translation: at[i] + up - matrix3 * self.rest[i] }
        })
    }

    /// Bends one arm so that its wrist comes to `goal`, or as near as the arm is long.
    fn bend(&self, first: usize, goal: Vec3A, at: &mut [Vec3A; COUNT], turn: &mut [Quat; COUNT]) {
        let (shoulder, elbow, wrist) = (at[first], at[first + 1], at[first + 2]);
        let (upper, fore) = ((elbow - shoulder).length(), (wrist - elbow).length());
        let way = goal - shoulder;
        let far = way.length().clamp((upper - fore).abs() + 0.01, upper + fore - 0.004);
        let Some(to) = way.try_normalize() else { return };
        // the elbow stays on the side where it is, a little lower
        let side = elbow - shoulder - Vec3A::Y * 0.1;
        let Some(side) = (side - to * side.dot(to)).try_normalize() else { return };
        let along = (upper * upper + far * far - fore * fore) / (2.0 * far);
        let out = (upper * upper - along * along).max(0.0).sqrt();
        let (new_elbow, new_wrist) = (shoulder + to * along + side * out, shoulder + to * far);
        let arc = |a: Vec3A, b: Vec3A| Quat::from_rotation_arc(a.normalize().into(), b.normalize().into());
        let swing = arc(elbow - shoulder, new_elbow - shoulder);
        let fold = arc(wrist - elbow, new_wrist - new_elbow);
        turn[first] = swing * turn[first];
        at[first + 1] = new_elbow;
        let item = if first == bone::ARM_L { MOVED } else { MOVED + 1 };
        for i in (first + 1..first + 7).chain([item]) {
            turn[i] = fold * turn[i];
            if i != first + 1 {
                let p = bone::PARENT[i].unwrap();
                at[i] = at[p] + turn[p] * (self.rest[i] - self.rest[p]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;

    /// A plain adult, 1.75 m, arms half down.
    pub fn adult() -> Rig {
        Rig::new(crate::adult(), [Hold::Hand(Quat::IDENTITY); 2], library())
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

    #[test]
    fn a_wrist_comes_to_what_it_reaches_for_and_the_arm_keeps_its_length() {
        let (library, rig) = (library(), adult());
        let frame = library.sample(library::clip("Idle_Loop"), 0.3);
        let goal = Vec3::new(0.2, 1.2, 0.35);
        let skin = rig.skin_reaching(&frame, [Some((goal, 1.0)), None]);
        let at = |b: usize| Vec3::from(skin[b].transform_point3a(rig.rest[b]));
        assert!(at(bone::HAND_L).distance(goal) < 1e-3, "{}", at(bone::HAND_L));
        for b in [bone::ARM_L, bone::ARM_L + 1] {
            assert!((at(b).distance(at(b + 1)) - rig.rest(b).distance(rig.rest(b + 1))).abs() < 1e-3);
        }
        // too far away: it points there
        let skin = rig.skin_reaching(&frame, [Some((Vec3::new(0.2, 1.4, 9.0), 1.0)), None]);
        assert!(skin.iter().all(|m| m.is_finite()) && skin[bone::HAND_L].transform_point3a(rig.rest[bone::HAND_L]).z > 0.4);
    }
}
