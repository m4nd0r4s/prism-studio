//! What a creature sounds like, from its own data file: the `sound` section of a `type: "Creature"` asset (the same file `prism.creature-kit`,
//! `prism.weakpoints` and `prism.harvest` read their sections of).
//!
//! ```ron
//! sound: ( material: "hide", voice: "boar", step: ( stride: 1.5, weight: 0.45, grade_weight: 0.45 ), calls: ( idle: (9.0, 24.0), hunt: (3.0, 6.0) ) ),
//! ```
//! `material` is what a blow on it feels like (the target class of the `ImpactRule`s) and `voice` is the name of its banks (`creature.<voice>.hurt`, `.die`, `.idle`... see `voice`).
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use serde::Deserialize;

/// The `sound` section of a creature.
#[derive(Asset, TypePath, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct BodySound {
    /// The class of the body as a target (`flesh`, `hide`, `shell`, `chitin`, `slime`, `fungal`...).
    pub material: String,
    /// The voice of the species: `creature.<voice>.*` are its banks; empty: it has none.
    pub voice: String,
    /// How it steps (nothing when `stride` is 0: it flies, or does not walk).
    pub step: StepSound,
    /// How often it makes the calls of a day (`idle`, `hungry`, `fed`, `hunt`, `flee`): see `voice`.
    pub calls: crate::voice::CallSound,
}

/// How a creature steps: a footfall every `stride` metres it goes, from the bank `creature.<voice>.step` with the ground's own sound softly under it.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct StepSound {
    /// Metres between two footfalls (0: none). A trot is a footfall about every metre and a half.
    pub stride: f32,
    /// How heavy it is, 0 a leaf to 1 a boulder.
    pub weight: f32,
    /// How much heavier it gets at the highest grade (`weight + grade_weight`, at most 1): a creature that eats its way up the grades steps harder.
    pub grade_weight: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Values {
    sound: BodySound,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

/// Reads the text of a `.data.ron` of type `Creature`: its `sound` section.
pub fn read(text: &str) -> Result<BodySound, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Creature" {
        return Err(format!("its type is `{}`, not `Creature`", file.r#type));
    }
    Ok(file.values.sound)
}

#[derive(Default, TypePath)]
pub(crate) struct BodyLoader;

impl AssetLoader for BodyLoader {
    type Asset = BodySound;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<BodySound, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// On a creature: where its sound data is.
#[derive(Component, Debug)]
pub struct SoundBody(pub Handle<BodySound>);
