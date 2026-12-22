//! What the places do to a sound: no ray against geometry, only a *kind of place* for every spot of the world. A building is a [`SoundVolume`] (a box with a space id), the
//! tunnel of a mine or a craft room is the space the hero is told to stand in, and everything else is the open space of the zone. A sound that crosses from one space to
//! another loses what the walls take (the `outside_db` and `outside_cutoff_hz` of an enclosed space, once for the space it comes from and once for the one it goes to).
//! [`SpaceField`] is the [`Occluder`] the engine asks, so that a sound with a place is held back when it starts and a loop all the time.
use crate::data::Space;
use bevy::prelude::*;
use bevy_gobo::{OPEN_HZ, Occluder, Occlusion};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// A box of the world that is the inside of a kind of place: a house, a forge, a tavern. The entity has a `GlobalTransform` (its middle, on the ground; its turn is the box's).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SoundVolume {
    /// The `Space` id.
    pub space: String,
    /// Half of the width and half of the depth, in metres.
    pub half: Vec2,
    /// How tall, in metres.
    pub height: f32,
    /// 0 shut, 1 a door wide open: an open door lets half of what the walls hold back through.
    pub open: f32,
}

impl SoundVolume {
    pub fn new(space: &str, half: Vec2, height: f32) -> SoundVolume {
        SoundVolume { space: space.to_string(), half, height, open: 0.0 }
    }
}

#[derive(Clone, Debug)]
struct Placed {
    space: String,
    centre: Vec3,
    yaw: f32,
    half: Vec2,
    height: f32,
    open: f32,
}

impl Placed {
    fn contains(&self, p: Vec3) -> bool {
        let d = p - self.centre;
        if d.y < -0.5 || d.y > self.height {
            return false;
        }
        let (s, c) = (-self.yaw).sin_cos();
        let local = Vec2::new(d.x * c - d.z * s, d.x * s + d.z * c);
        local.x.abs() <= self.half.x && local.y.abs() <= self.half.y
    }
}

/// What a space holds back, as the field reads it.
#[derive(Clone, Copy, Debug)]
struct Rule {
    enclosed: bool,
    db: f32,
    hz: f32,
}

#[derive(Default)]
struct Data {
    volumes: Vec<Placed>,
    rules: HashMap<String, Rule>,
    /// The space the ears are in when it holds sound back ("" in the open).
    listener: String,
}

/// The walls of the game, shared between the ambience director (which keeps it up to date) and the engine (which asks it).
#[derive(Resource, Clone, Default)]
pub struct SpaceField(Arc<RwLock<Data>>);

impl SpaceField {
    /// The kinds of place and what they hold back.
    pub fn set_spaces<'a>(&self, spaces: impl Iterator<Item = &'a Space>) {
        let mut d = self.0.write().unwrap();
        d.rules = spaces.map(|s| (s.id.clone(), Rule { enclosed: s.enclosed, db: s.outside_db, hz: s.outside_cutoff_hz })).collect();
    }

    /// The boxes of the world.
    pub fn set_volumes<'a>(&self, volumes: impl Iterator<Item = (&'a SoundVolume, &'a GlobalTransform)>) {
        let mut d = self.0.write().unwrap();
        d.volumes = volumes
            .map(|(v, t)| Placed {
                space: v.space.clone(),
                centre: t.translation(),
                yaw: t.rotation().to_euler(EulerRot::YXZ).0,
                half: v.half,
                height: v.height,
                open: v.open.clamp(0.0, 1.0),
            })
            .collect();
    }

    /// The space the ears are in (`""` in the open, or in a space that holds nothing back).
    pub fn set_listener(&self, space: &str) {
        let mut d = self.0.write().unwrap();
        d.listener = space.to_string();
    }

    pub fn listener(&self) -> String {
        self.0.read().unwrap().listener.clone()
    }

    pub fn volumes(&self) -> usize {
        self.0.read().unwrap().volumes.len()
    }

    /// The space of a point: the box it is in, or `""` in the open.
    pub fn space_at(&self, p: Vec3) -> String {
        self.0.read().unwrap().volumes.iter().find(|v| v.contains(p)).map(|v| v.space.clone()).unwrap_or_default()
    }

    /// What the walls hold back of a sound that goes from `source` to a listener in `listener_space` (`""`: the open).
    pub fn held_back(&self, listener_space: &str, source: Vec3) -> Occlusion {
        self.0.read().unwrap().between(listener_space, source)
    }

    /// What a closed space holds back of what is outside it (used for the ambience of outside heard from inside).
    pub fn outside_of(&self, space: &str) -> Occlusion {
        let d = self.0.read().unwrap();
        d.rules.get(space).filter(|r| r.enclosed).map_or(Occlusion::NONE, |r| Occlusion::new(r.db, r.hz))
    }
}

impl Data {
    fn between(&self, listener_space: &str, source: Vec3) -> Occlusion {
        let from = self.volumes.iter().find(|v| v.contains(source));
        let from_space = from.map_or("", |v| v.space.as_str());
        if from_space == listener_space {
            return Occlusion::NONE;
        }
        let mut out = Occlusion::NONE;
        if let Some(v) = from
            && let Some(r) = self.rules.get(&v.space).filter(|r| r.enclosed)
        {
            // an open door lets half of it through
            let share = 1.0 - 0.5 * v.open;
            let hz = if v.open > 0.0 { (r.hz.ln() + (OPEN_HZ.ln() - r.hz.ln()) * 0.5 * v.open).exp() } else { r.hz };
            out = out.and(Occlusion::new(r.db * share, hz));
        }
        if let Some(r) = self.rules.get(listener_space).filter(|r| r.enclosed) {
            out = out.and(Occlusion::new(r.db, r.hz));
        }
        out
    }
}

impl Occluder for SpaceField {
    fn between(&self, _listener: Vec3, source: Vec3) -> Occlusion {
        let d = self.0.read().unwrap();
        d.between(&d.listener, source)
    }
}
