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
    /// How near the foe that hunts the hero is, 0 to 1 (1 at his feet, 0 far off): the music's tension. `danger` also counts calm creatures.
    pub hunted: f32,
    /// What is left of the candle (the hero's life), 1 full to 0 out.
    pub candle: f32,
    pub raining: bool,
    /// How hard it rains now, 0 to 1: the ambience director lets it come up over a few seconds when `raining` starts and go down when it stops.
    pub rain: f32,
    /// How deep in the mine the hero is, 0 to 1 (0 outside it).
    pub depth: f32,
    /// Where the ears are: the `space` when the hero is in an enclosed place, else the open space of the zone. Made by the ambience director.
    pub place: String,
    /// The hour of the world, 0 to 24.
    pub hour: f32,
    /// Facts that a hand holds (the debug panel, a test step): what the game tells of them is ignored until they are let go (`auto`).
    pub forced: Vec<String>,
}

impl Default for SoundContext {
    fn default() -> Self {
        SoundContext { zone: String::new(), ring: -1, space: String::new(), surface: String::new(), wet: 0.0, danger: 0.0, hunted: 0.0, candle: 1.0, raining: false, rain: 0.0, depth: 0.0, place: String::new(), hour: 8.0, forced: Vec::new() }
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
            "hunted" => self.hunted = number(value)?.clamp(0.0, 1.0),
            "candle" => self.candle = number(value)?.clamp(0.0, 1.0),
            "raining" => self.raining = matches!(value.trim(), "1" | "true" | "yes" | "on"),
            "rain" => self.rain = number(value)?.clamp(0.0, 1.0),
            "depth" => self.depth = number(value)?.clamp(0.0, 1.0),
            "place" => self.place = value.to_string(),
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
            "hunted" => format!("{:.2}", self.hunted),
            "candle" => format!("{:.2}", self.candle),
            "raining" => self.raining.to_string(),
            "rain" => format!("{:.2}", self.rain),
            "depth" => format!("{:.2}", self.depth),
            "place" => self.place.clone(),
            "hour" => format!("{:.1}", self.hour),
            _ => String::new(),
        }
    }

    /// A number fact by name (for the parameters an ambience drives: `rain`, `danger`, `wet`, `depth`, `candle`...).
    pub fn number(&self, key: &str) -> f32 {
        match key {
            "ring" => self.ring as f32,
            "wet" => self.wet,
            "danger" => self.danger,
            "hunted" => self.hunted,
            "candle" => self.candle,
            "raining" => f32::from(u8::from(self.raining)),
            "rain" => self.rain,
            "depth" => self.depth,
            "hour" => self.hour,
            "inside" => f32::from(u8::from(self.inside())),
            _ => 0.0,
        }
    }

    pub const KEYS: [&'static str; 13] = ["zone", "ring", "space", "place", "surface", "wet", "danger", "hunted", "candle", "raining", "rain", "depth", "hour"];
}
