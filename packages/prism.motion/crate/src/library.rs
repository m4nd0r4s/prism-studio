//! The recorded clips. A frame keeps how much every bone turned in the world since the T-pose, so it fits any body.
use crate::bone::{self, MOVED};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Frame {
    /// How far the hips are from standing, in hip heights.
    pub hips: Vec3,
    /// Height of the lower foot over the ground, in hip heights.
    pub clear: f32,
    pub turn: [Quat; MOVED],
    /// 0 to 1: how much a staff leaves its upright place and follows the hand.
    pub swing: f32,
}

impl Frame {
    pub fn mix(&self, other: &Frame, k: f32) -> Frame {
        self.mix_by(other, |_| k)
    }

    /// `k` by bone: an upper body that strikes while the legs walk.
    pub fn mix_by(&self, other: &Frame, k: impl Fn(usize) -> f32) -> Frame {
        let hips = k(bone::HIPS);
        Frame {
            hips: self.hips.lerp(other.hips, hips),
            clear: self.clear + (other.clear - self.clear) * hips,
            turn: std::array::from_fn(|i| self.turn[i].slerp(other.turn[i], k(i))),
            swing: self.swing + (other.swing - self.swing) * k(bone::HAND_R),
        }
    }

    /// Turns everything above the hips, as a lean of the whole trunk.
    pub fn lean(&mut self, by: Quat) {
        let half = Quat::IDENTITY.slerp(by, 0.5);
        for i in 0..MOVED {
            if i == bone::SPINE {
                self.turn[i] = half * self.turn[i];
            } else if i != bone::HIPS && !bone::is_leg(i) {
                self.turn[i] = by * self.turn[i];
            }
        }
    }

    /// Turns the face: `yaw` to its left, `pitch` down.
    pub fn look(&mut self, yaw: f32, pitch: f32) {
        let face = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
        self.turn[bone::CHEST] = Quat::from_rotation_y(yaw * 0.15) * self.turn[bone::CHEST];
        self.turn[bone::NECK] = Quat::IDENTITY.slerp(face, 0.5) * self.turn[bone::NECK];
        self.turn[bone::HEAD] = face * self.turn[bone::HEAD];
    }
}

/// A moment of a clip that the game may want to know about.
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    /// A strike lands, or a throw or a spell leaves the hand.
    Hit,
    StepLeft,
    StepRight,
    /// The action is over (or another one took its place).
    End,
    /// The stroke gathers speed: `SWING_LEAD` seconds of the clip before its `Hit`. Every clip with a `Hit` has one (made when the library is read), so a whoosh
    /// follows the clip, at any speed, and is not tied to the moment the blow was asked for.
    Swing,
}

impl Mark {
    pub const ALL: [Mark; 5] = [Mark::Hit, Mark::StepLeft, Mark::StepRight, Mark::End, Mark::Swing];
}

/// How long before its `Hit` (seconds of the clip, at speed 1) a clip's `Swing` falls.
pub const SWING_LEAD: f32 = 0.07;

#[derive(Deserialize, Clone, Debug)]
pub struct Clip {
    pub name: String,
    first: usize,
    frames: usize,
    /// Seconds.
    pub length: f32,
    pub looped: bool,
    /// Hip heights per second at which the feet do not slide.
    pub speed: f32,
    /// What happens when, from 0 (start) to 1 (end).
    #[serde(default)]
    pub marks: Vec<(Mark, f32)>,
}

impl Clip {
    /// Does the hand strike with what it carries?
    pub fn swings(&self) -> bool {
        ["Sword_Regular", "Sword_Attack", "TreeChopping"].iter().any(|name| self.name.starts_with(name))
    }

    /// Its name in scripts: `Sword_Regular_A` is `SwordRegularA`, `Walk_Loop` is `Walk`.
    pub fn script_name(&self) -> String {
        self.name
            .trim_end_matches("_Loop")
            .split('_')
            .map(|word| word[..1].to_uppercase() + &word[1..])
            .collect()
    }
}

#[derive(Deserialize)]
struct Header {
    bones: Vec<String>,
    reference: HashMap<String, [f32; 3]>,
    clips: Vec<Clip>,
}

pub struct Library {
    pub clips: Vec<Clip>,
    frames: Vec<Frame>,
    /// Where each bone points in the T-pose.
    pub(crate) reference: HashMap<String, [f32; 3]>,
}

impl Library {
    /// `library/motions.bin`, made by `tools/export_motions.js`.
    pub fn read(data: &[u8]) -> Option<Library> {
        let size = u32::from_le_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let head: Header = serde_json::from_slice(data.get(4..4 + size)?).ok()?;
        let to: Vec<usize> = head
            .bones
            .iter()
            .map(|b| bone::NAMES.iter().position(|n| n == b))
            .collect::<Option<_>>()?;
        let frames = data[4 + size..]
            .chunks_exact(16 + head.bones.len() * 8)
            .map(|c| {
                let float = |i: usize| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap());
                let mut turn = [Quat::IDENTITY; MOVED];
                for (bone, q) in to.iter().zip(c[16..].as_chunks::<8>().0) {
                    let part = |i: usize| i16::from_le_bytes([q[i * 2], q[i * 2 + 1]]) as f32 / 32767.0;
                    turn[*bone] = Quat::from_xyzw(part(0), part(1), part(2), part(3)).normalize();
                }
                Frame { hips: Vec3::new(float(0), float(1), float(2)), clear: float(3), turn, swing: 0.0 }
            })
            .collect();
        let mut clips = head.clips;
        for clip in &mut clips {
            if clip.length > 0.0 && !clip.marks.iter().any(|(m, _)| *m == Mark::Swing) && let Some(hit) = clip.marks.iter().find(|(m, _)| *m == Mark::Hit).map(|(_, at)| *at) {
                clip.marks.push((Mark::Swing, (hit - SWING_LEAD / clip.length).max(0.0)));
            }
        }
        Some(Library { clips, frames, reference: head.reference })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.clips.iter().position(|c| c.name == name)
    }

    /// The clip at `phase` (0 to 1; a looped one goes round, another stops at its end).
    pub fn sample(&self, clip: usize, phase: f32) -> Frame {
        let c = &self.clips[clip];
        let x = if c.looped {
            phase.rem_euclid(1.0) * c.frames as f32
        } else {
            phase.clamp(0.0, 1.0) * (c.frames - 1) as f32
        };
        let i = (x as usize).min(c.frames - 1);
        let next = if c.looped { (i + 1) % c.frames } else { (i + 1).min(c.frames - 1) };
        let mut frame = self.frames[c.first + i].mix(&self.frames[c.first + next], x.fract());
        frame.swing = if c.swings() { 1.0 } else { 0.0 };
        frame
    }
}

/// The clips that come with the package.
pub fn library() -> &'static Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        Library::read(include_bytes!("../library/motions.bin")).expect("library/motions.bin")
    })
}

/// The number of a clip of the library. Panics when there is none of that name.
pub fn clip(name: &str) -> usize {
    library().find(name).unwrap_or_else(|| panic!("no motion named {name}"))
}
