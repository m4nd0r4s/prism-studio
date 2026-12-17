//! The `spawn` section of a creature asset (`type: "Creature"`): where the creature lives and how many there are.
use bevy::asset::{Asset, AssetLoader, LoadContext, io::Reader};
use bevy::reflect::TypePath;
use serde::Deserialize;

/// A sub-place of a zone: next to a feature of the map (`water`, `trail`) and/or next to something that stands in the world (`presence`: a carcass).
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Place {
    pub feature: String,
    pub presence: String,
    /// Metres; 0 means on the very square (for a feature) or right at it.
    pub within: f32,
}

/// Where a creature lives: a zone, maybe a sub-place of it, and how thick the creatures stand there.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Home {
    pub zone: String,
    pub place: Option<Place>,
    /// Creatures for every hectare (10 000 m²) of the zone that is near the player.
    pub density: f32,
}

impl Default for Home {
    fn default() -> Self {
        Home { zone: String::new(), place: None, density: 1.0 }
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Pack {
    pub min: u32,
    pub max: u32,
}

impl Default for Pack {
    fn default() -> Self {
        Pack { min: 1, max: 1 }
    }
}

/// The density is multiplied by `factor` while the condition `when` is on (`rain`, `shadow`: the game says which are on). A factor of 0 stops them.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Factor {
    pub when: String,
    pub factor: f32,
}

/// Nothing appears where `count` or more things of this kind stand within `within` metres (`fire`, `people`: the players count as `people`).
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Avoid {
    pub kind: String,
    pub within: f32,
    pub count: u32,
}

impl Default for Avoid {
    fn default() -> Self {
        Avoid { kind: String::new(), within: 20.0, count: 1 }
    }
}

#[derive(Asset, TypePath, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Rule {
    /// The prefab that is spawned.
    pub prefab: String,
    pub homes: Vec<Home>,
    /// At most this many of the species alive from this rule, wherever they are.
    pub max_alive: u32,
    /// How many appear together (alone: 1 and 1).
    pub pack: Pack,
    /// Conditions that must all be on (`shadow`) for any to appear.
    pub needs: Vec<String>,
    pub factors: Vec<Factor>,
    pub avoid: Vec<Avoid>,
    /// Seconds after a death before the place it left is filled again.
    pub respawn_delay: f32,
    /// Nothing appears this close to a player: nobody sees it pop in.
    pub no_pop_within: f32,
    /// How long a body lies before it is taken away (once nobody is near it).
    pub body_seconds: f32,
    /// How clever the species is (`simple`, `medium`, `complex`: the rings of the map say how thick each tier stands). Empty: read from `kit.appetite.cleverness` of the same file.
    pub tier: String,
}

impl Default for Rule {
    fn default() -> Self {
        Rule { prefab: String::new(), homes: vec![], max_alive: 4, pack: Pack::default(), needs: vec![], factors: vec![], avoid: vec![], respawn_delay: 120.0, no_pop_within: 60.0, body_seconds: 240.0, tier: String::new() }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Values {
    spawn: Rule,
    kit: Kit,
}

/// Only what the spawner reads of the creature kit.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Kit {
    appetite: Appetite,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Appetite {
    cleverness: String,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

/// Reads the `spawn` section of the text of a `.data.ron` of type `Creature`.
pub fn read(text: &str) -> Result<Rule, String> {
    let options = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    let file: File = options.from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Creature" {
        return Err(format!("its type is `{}`, not `Creature`", file.r#type));
    }
    let mut rule = file.values.spawn;
    if rule.tier.is_empty() {
        rule.tier = file.values.kit.appetite.cleverness;
    }
    if rule.prefab.is_empty() {
        return Err("it has no `spawn` section with a `prefab`".into());
    }
    if rule.homes.is_empty() {
        return Err("`spawn.homes` is empty: a creature needs a zone to live in".into());
    }
    for h in &rule.homes {
        if h.zone.is_empty() {
            return Err("a home has no `zone`".into());
        }
        if h.density < 0.0 {
            return Err(format!("the density in `{}` is negative", h.zone));
        }
        if let Some(p) = &h.place
            && p.feature.is_empty()
            && p.presence.is_empty()
        {
            return Err(format!("the place in `{}` names neither a `feature` nor a `presence`", h.zone));
        }
    }
    if rule.pack.min == 0 || rule.pack.max < rule.pack.min {
        return Err("`pack` needs 1 <= min <= max".into());
    }
    if rule.max_alive == 0 {
        return Err("`max_alive` is 0: nothing could ever appear".into());
    }
    if rule.factors.iter().any(|f| f.when.is_empty() || f.factor < 0.0) || rule.avoid.iter().any(|a| a.kind.is_empty() || a.count == 0) {
        return Err("a factor needs a `when` and a factor of 0 or more; an `avoid` needs a `kind` and a `count` of 1 or more".into());
    }
    Ok(rule)
}

#[derive(Default, TypePath)]
pub struct RuleLoader;

impl AssetLoader for RuleLoader {
    type Asset = Rule;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Rule, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}
