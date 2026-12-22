//! Subtitles for the important sounds: a bank that has a `caption` writes a line when it plays (a creature's cry, the flame going out, steps from far off), with the side
//! it came from, for whoever cannot hear it. A line stays for the seconds of its caption; the same words again renew the line instead of adding another; four lines
//! at most. Turned on and off by the player (`sound::set_subtitles`); the game draws the lines (`sound::subtitle(i)`).
use crate::bank::SoundBanks;
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, Place};

/// How many lines are written at once.
pub const MAX_LINES: usize = 4;

/// One line of the subtitles.
#[derive(Clone, Debug, PartialEq)]
pub struct Subtitle {
    pub text: String,
    /// Where the sound came from (`None`: from the hero, or from nowhere).
    pub at: Option<Vec3>,
    /// Seconds since it was written, and for how long it stays.
    pub age: f32,
    pub seconds: f32,
    /// -1 on the left of where the hero looks, 1 on the right, 0 ahead, behind or from the hero.
    pub side: f32,
    /// Metres from the hero.
    pub distance: f32,
    /// The caption range of the sound (0: none), to say "far".
    pub range: f32,
}

impl Subtitle {
    /// The line as the player reads it: the side of the sound as an arrow, and "far" for what is at the edge of earshot.
    pub fn line(&self) -> String {
        let far = self.range > 0.0 && self.distance > self.range * 0.6;
        let text = if far { format!("{} (far)", self.text) } else { self.text.clone() };
        if self.side < -0.35 {
            format!("< {text}")
        } else if self.side > 0.35 {
            format!("{text} >")
        } else {
            text
        }
    }
    /// 1 while it is fresh, down to 0 over its last half second.
    pub fn alpha(&self) -> f32 {
        ((self.seconds - self.age) / 0.5).clamp(0.0, 1.0)
    }
}

/// The lines written now, and whether the player wants them.
#[derive(Resource, Debug, Default)]
pub struct Subtitles {
    pub on: bool,
    pub lines: Vec<Subtitle>,
    /// Every line ever written, for the tests and the log (the text and the side it was given).
    pub written: Vec<(String, f32)>,
}

impl Subtitles {
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.lines.clear();
        }
    }
}

/// Turn what the banks announced into lines, and let the old ones go.
pub fn collect(time: Res<Time<Real>>, audio: Res<GoboAudio>, mut banks: ResMut<SoundBanks>, mut subs: ResMut<Subtitles>, places: Query<&GlobalTransform>) {
    let dt = time.delta_secs();
    let events = std::mem::take(&mut banks.captions);
    for line in &mut subs.lines {
        line.age += dt;
    }
    subs.lines.retain(|l| l.age < l.seconds);
    let ears = audio.listener_at();
    let turn = audio.listener_rotation();
    let right = (turn * Vec3::X).with_y(0.0).normalize_or_zero();
    // the side of every line follows the head as it turns
    let side_of = |at: Option<Vec3>| -> (f32, f32) {
        let Some(p) = at else { return (0.0, 0.0) };
        let flat = (p - ears).with_y(0.0);
        let distance = flat.length();
        if distance < 1.0 { (0.0, distance) } else { ((flat / distance).dot(right), distance) }
    };
    for line in &mut subs.lines {
        let (side, distance) = side_of(line.at);
        line.side = side;
        line.distance = distance;
    }
    if !subs.on {
        return;
    }
    for e in events {
        let at = match e.place {
            Place::At(p) => Some(p),
            Place::On(entity) => places.get(entity).ok().map(|g| g.translation()),
            Place::None => None,
        };
        let (side, distance) = side_of(at);
        if e.range > 0.0 && at.is_some() && distance > e.range {
            continue;
        }
        let fresh = Subtitle { text: e.text.clone(), at, age: 0.0, seconds: e.seconds, side, distance, range: e.range };
        subs.written.push((fresh.line(), side));
        if subs.written.len() > 200 {
            subs.written.remove(0);
        }
        match subs.lines.iter_mut().find(|l| l.text == e.text) {
            Some(old) => *old = fresh,
            None => {
                if subs.lines.len() >= MAX_LINES {
                    subs.lines.remove(0);
                }
                subs.lines.push(fresh);
            }
        }
    }
}
