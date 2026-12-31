//! Recipes: what a technique looks like, as data. A recipe is a short list of layers (a burst of particles, a drawing of light, a cord between two points, a shake, a hit-stop, a wash on a body) that a
//! script plays by name with `effects::recipe(id, at, towards, scale, seconds)`, so that a new technique needs a line of data and not a line of code. The game gives the JSON (`Recipes::load_json`):
//!
//! ```json
//! { "recipes": { "earthsplitter": { "layers": [
//!     { "burst": "Dust", "up": 0.1, "amount": 1.6 },
//!     { "mark": "Ring", "radius": 3.0, "seconds": 0.5, "colour": [0.8, 0.6, 0.3] },
//!     { "mark": "Sigil", "radius": 2.0, "length": true, "colour": [0.6, 0.5, 0.3] } ],
//!   "shake": 0.2, "hit_stop": 0.06 } } }
//! ```
//!
//! A layer has one of `burst` (a kind of `Burst`, flying `towards` the way asked, or everywhere), `conjure` (a tinted kind with a `colour`, a `size` and a `picture`), `mark` (a `Shine`, on the body when the
//! recipe is played on one), `line` (a row of bursts from the place to `towards`, taken as a point), `wash` and `blink` (on a body). Every size is multiplied by the `scale` asked for; a layer with
//! `"length": true` lasts the `seconds` asked for (a stance, a status) instead of its own. `up` lifts the layer that many metres, `forward` moves it that far along `towards` (taken as a direction).
use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;

use crate::{Fx, NAMES, NewMark, Shake, Spray};

/// The names of the drawings of light.
pub const SHINES: [&str; 6] = ["Ring", "Wave", "Sigil", "Dome", "Pillar", "Rays"];

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Layer {
    /// A kind of `Burst` (`Dust`, `Plate`…).
    #[serde(default)]
    pub burst: Option<String>,
    /// A tinted kind (`Mote`, `Bolt`, `Rim`, `Swirl`, `Scatter`, `Gather`): with `colour`, `size` (metres) and `picture` (0 spark, 1 flame, 2 drop, 3 wisp).
    #[serde(default)]
    pub conjure: Option<String>,
    /// A drawing of light (`Ring`, `Wave`, `Sigil`, `Dome`, `Pillar`, `Rays`).
    #[serde(default)]
    pub mark: Option<String>,
    /// A row of bursts of this kind from the place to the point `towards`.
    #[serde(default)]
    pub line: Option<String>,
    /// Washes the body (needs one) with `colour`, for the layer's `seconds`.
    #[serde(default)]
    pub wash: bool,
    /// A white blink on the body, for the layer's `seconds`.
    #[serde(default)]
    pub blink: bool,
    #[serde(default = "one")]
    pub amount: f32,
    #[serde(default = "one")]
    pub radius: f32,
    #[serde(default = "one")]
    pub seconds: f32,
    /// Lasts the `seconds` the script asked for.
    #[serde(default)]
    pub length: bool,
    #[serde(default = "white")]
    pub colour: [f32; 3],
    #[serde(default = "one")]
    pub size: f32,
    #[serde(default)]
    pub picture: u32,
    /// Metres up from the place.
    #[serde(default)]
    pub up: f32,
    /// Metres along the direction asked for.
    #[serde(default)]
    pub forward: f32,
}

fn one() -> f32 {
    1.0
}

fn white() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Recipe {
    pub layers: Vec<Layer>,
    /// Metres the screen shakes (times the scale, to a limit of one).
    #[serde(default)]
    pub shake: f32,
    /// Seconds the game almost stops.
    #[serde(default)]
    pub hit_stop: f32,
}

#[derive(Deserialize)]
struct File {
    recipes: BTreeMap<String, Recipe>,
}

/// The recipes the game gave.
#[derive(Resource, Default)]
pub struct Recipes {
    all: BTreeMap<String, Recipe>,
}

impl Recipes {
    /// Adds the recipes of a JSON text (`{ "recipes": { id: { "layers": [..] } } }`); a recipe with the same id is replaced. What is wrong with a layer is said, with the recipe it is in.
    pub fn load_json(&mut self, text: &str) -> Result<usize, String> {
        let file: File = serde_json::from_str(text).map_err(|e| format!("fx recipes: {e}"))?;
        for (id, recipe) in &file.recipes {
            for (i, layer) in recipe.layers.iter().enumerate() {
                check(layer).map_err(|why| format!("fx recipe {id}, layer {i}: {why}"))?;
            }
        }
        let n = file.recipes.len();
        self.all.extend(file.recipes);
        Ok(n)
    }

    pub fn get(&self, id: &str) -> Option<&Recipe> {
        self.all.get(id)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.all.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// Is every name of a layer one the package knows, and does it do one thing?
pub fn check(layer: &Layer) -> Result<(), String> {
    let known = |name: &str| NAMES.contains(&name);
    let mut things = 0;
    for (name, label) in [(&layer.burst, "burst"), (&layer.conjure, "burst"), (&layer.line, "burst")] {
        if let Some(b) = name {
            things += 1;
            if !known(b) {
                return Err(format!("no {label} `{b}`"));
            }
        }
    }
    if let Some(m) = &layer.mark {
        things += 1;
        if !SHINES.contains(&m.as_str()) {
            return Err(format!("no mark `{m}`"));
        }
    }
    things += usize::from(layer.wash) + usize::from(layer.blink);
    if things != 1 {
        return Err(format!("a layer does one thing (burst, conjure, mark, line, wash or blink), this one does {things}"));
    }
    Ok(())
}

fn number_of(names: &[&str], name: &str) -> u32 {
    names.iter().position(|n| *n == name).unwrap_or(0) as u32
}

impl Fx {
    /// Plays a recipe: `at` is the place (or the body's feet when `body` is given), `towards` the way it faces (a direction) or the far end of a cord (a point), `scale` multiplies the sizes and
    /// `seconds` is how long a layer that "lasts" does. False when there is no such recipe.
    #[allow(clippy::too_many_arguments)]
    pub fn play(&mut self, recipes: &Recipes, shake: &mut Shake, id: &str, at: Vec3, towards: Vec3, body: Option<Entity>, scale: f32, seconds: f32) -> bool {
        let Some(recipe) = recipes.get(id) else { return false };
        let scale = scale.max(0.05);
        let way = Vec3::new(towards.x, 0.0, towards.z).normalize_or_zero();
        for layer in &recipe.layers {
            let place = at + Vec3::Y * layer.up + way * layer.forward;
            let lasts = if layer.length { seconds } else { layer.seconds };
            let colour = Vec3::from(layer.colour);
            if let Some(name) = &layer.burst {
                self.sprays.push(Spray { burst: number_of(&NAMES, name), at: place, towards: way, amount: layer.amount * scale, tint: None, small: false });
            } else if let Some(name) = &layer.conjure {
                let burst = number_of(&NAMES, name).max(crate::TINTED);
                self.sprays.push(Spray { burst, at: place, towards: way, amount: layer.amount * scale, tint: Some((layer.size * scale, layer.picture.min(3), colour)), small: false });
            } else if let Some(name) = &layer.line {
                let burst = number_of(&NAMES, name);
                let (from, to) = (place, towards);
                let along = (to - from).normalize_or_zero();
                let points = ((to - from).length() / 0.5).ceil().clamp(1.0, 40.0) as u32;
                for i in 0..=points {
                    self.sprays.push(Spray { burst, at: from.lerp(to, i as f32 / points as f32), towards: along, amount: layer.amount * scale, tint: None, small: false });
                }
            } else if let Some(name) = &layer.mark {
                let kind = number_of(&SHINES, name);
                self.marks.push(NewMark { kind, at: place, body, radius: layer.radius * scale, seconds: lasts, colour });
            } else if layer.wash {
                if let Some(body) = body {
                    self.washes.push((body, colour, lasts));
                }
            } else if layer.blink {
                if let Some(body) = body {
                    self.whites.push((body, lasts));
                }
            }
        }
        if recipe.shake > 0.0 {
            shake.0 = shake.0.max((recipe.shake * scale).min(1.0));
        }
        if recipe.hit_stop > 0.0 {
            self.stop = self.stop.max(recipe.hit_stop);
        }
        true
    }
}
