//! What the game knows of where the hero is, in one resource that every sound director reads (ambience, steps, music) so that nobody computes it again.
use bevy::prelude::*;

/// Where the hero is and how things are, for the sound. The game fills it (a system of its own, or the scripts with `sound::set_context`).
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct SoundContext {
    /// The zone of the map ("clearings", "undergrowth", "sap_marsh", "deep_wood", "casca"...).
    pub zone: String,
    /// The difficulty ring, 0 for the first (-1: not in the rings).
    pub ring: i32,
    /// The kind of enclosed place the hero stands in (`Space` id: "forge", "hall", "mine"...), empty in the open.
    pub space: String,
    /// The ground under the hero (`Surface` id).
    pub surface: String,
    /// How wet the ground and the air are, 0 to 1.
    pub wet: f32,
    /// How near and strong the nearest danger is, 0 to 1.
    pub danger: f32,
    /// What is left of the candle (the hero's life), 1 full to 0 out.
    pub candle: f32,
    pub raining: bool,
    /// The hour of the world, 0 to 24.
    pub hour: f32,
    /// Facts that a hand holds (the debug panel, a test step): what the game tells of them is ignored until they are let go (`auto`).
    pub forced: Vec<String>,
}

impl Default for SoundContext {
    fn default() -> Self {
        SoundContext { zone: String::new(), ring: -1, space: String::new(), surface: String::new(), wet: 0.0, danger: 0.0, candle: 1.0, raining: false, hour: 8.0, forced: Vec::new() }
    }
}

impl SoundContext {
    /// Is the hero in an enclosed place?
    pub fn inside(&self) -> bool {
        !self.space.is_empty()
    }

    /// Set one field by its name from text (what `sound::set_context` and the debug step do). Says what is wrong when it can not.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let number = |v: &str| v.trim().parse::<f32>().map_err(|_| format!("`{v}` is not a number"));
        match key {
            "zone" => self.zone = value.to_string(),
            "ring" => self.ring = number(value)? as i32,
            "space" => self.space = value.to_string(),
            "surface" => self.surface = value.to_string(),
            "wet" => self.wet = number(value)?.clamp(0.0, 1.0),
            "danger" => self.danger = number(value)?.clamp(0.0, 1.0),
            "candle" => self.candle = number(value)?.clamp(0.0, 1.0),
            "raining" => self.raining = matches!(value.trim(), "1" | "true" | "yes" | "on"),
            "hour" => self.hour = number(value)?.rem_euclid(24.0),
            _ => return Err(format!("the context has no `{key}`")),
        }
        Ok(())
    }

    /// What the game says of a fact: the same as [`SoundContext::set`], unless a hand holds the fact.
    pub fn tell(&mut self, key: &str, value: &str) -> Result<(), String> {
        if self.forced.iter().any(|k| k == key) {
            return Ok(());
        }
        self.set(key, value)
    }

    /// Is the fact held by a hand?
    pub fn is_forced(&self, key: &str) -> bool {
        self.forced.iter().any(|k| k == key)
    }

    /// A hand sets a fact and holds it (`auto` lets it go: the game tells it again).
    pub fn force(&mut self, key: &str, value: &str) -> Result<(), String> {
        if value == "auto" {
            self.forced.retain(|k| k != key);
            return Ok(());
        }
        self.set(key, value)?;
        if !self.forced.iter().any(|k| k == key) {
            self.forced.push(key.to_string());
        }
        Ok(())
    }

    /// A field as text (empty for a name it does not have).
    pub fn get(&self, key: &str) -> String {
        match key {
            "zone" => self.zone.clone(),
            "ring" => self.ring.to_string(),
            "space" => self.space.clone(),
            "surface" => self.surface.clone(),
            "wet" => format!("{:.2}", self.wet),
            "danger" => format!("{:.2}", self.danger),
            "candle" => format!("{:.2}", self.candle),
            "raining" => self.raining.to_string(),
            "hour" => format!("{:.1}", self.hour),
            _ => String::new(),
        }
    }

    pub const KEYS: [&'static str; 9] = ["zone", "ring", "space", "surface", "wet", "danger", "candle", "raining", "hour"];
}
