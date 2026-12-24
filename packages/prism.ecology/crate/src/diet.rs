//! The data of a species: what it eats, hunts and fears. It is the `diet` section (and, for a plant, the `plant` section) of the creature's own `.data.ron`,
//! next to `spawn` and `kit`; the id of the species is the name of the file (`moss_boar`), the same as the spawn rule's.
use bevy::asset::{Asset, AssetLoader, LoadContext, io::Reader};
use bevy::reflect::TypePath;
use serde::Deserialize;

fn ninety() -> f32 {
    90.0
}
fn sixty() -> f32 {
    60.0
}
fn fourteen() -> f32 {
    14.0
}
fn half() -> f32 {
    0.5
}
fn six_tenths() -> f32 {
    0.6
}
fn thirty() -> f32 {
    30.0
}
fn twenty() -> f32 {
    20.0
}

/// A creature that drinks from whoever is hurt instead of killing it (a leech).
#[derive(Deserialize, Clone, Debug)]
pub struct Drink {
    /// Whoever has less than this share of its health left is a victim (of any species).
    #[serde(default = "six_tenths")]
    pub below: f32,
    /// Days of life one sip takes into its stomach.
    pub sip: f32,
    /// Seconds between two sips.
    #[serde(default = "thirty")]
    pub every: f32,
    /// How much of the victim's health one sip takes, as a share of the leech's own damage stat.
    #[serde(default = "half")]
    pub hurt: f32,
}

/// Something of the game's own that it eats (a garden): the game puts patches of that `kind` (`ecology::patch`) and the creature goes for the ones that are not guarded.
#[derive(Deserialize, Clone, Debug)]
pub struct Eats {
    pub kind: String,
    /// A condition the game turns on (`night`): empty is always.
    #[serde(default)]
    pub when: String,
    /// How far from itself it comes for it, metres.
    #[serde(default = "sixty")]
    pub reach: f32,
    /// Days of life one visit takes from the patch.
    pub bite: f32,
    /// Seconds between two visits.
    #[serde(default = "ninety")]
    pub every: f32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Diet {
    /// The species whose plant life it grazes, best first (a species with a `plant` section).
    #[serde(default)]
    pub grazes: Vec<String>,
    /// The species it hunts, preferred first.
    #[serde(default)]
    pub prey: Vec<String>,
    #[serde(default)]
    pub drinks: Option<Drink>,
    #[serde(default)]
    pub patches: Vec<Eats>,
    /// It eats what other beasts leave of their kills.
    #[serde(default)]
    pub carrion: bool,
    /// It takes life only from the hero (a moth): it never hunts or grazes, and the ecology leaves it alone.
    #[serde(default)]
    pub steals: bool,
    /// Whom or what it runs from: species ids, or a kind of presence (`fire`).
    #[serde(default)]
    pub fears: Vec<String>,
    /// How near the feared thing must be to make it run, metres.
    #[serde(default = "fourteen")]
    pub scare: f32,
    /// How far from itself it looks for something to eat, metres.
    #[serde(default = "sixty")]
    pub range: f32,
    /// It hunts only with a stomach emptier than this share.
    #[serde(default = "six_tenths")]
    pub hunts_below: f32,
    /// At most one kill every this many seconds.
    #[serde(default = "ninety")]
    pub kill_every: f32,
    /// The share of the prey's life that goes into its stomach (the rest is left as carrion).
    #[serde(default = "half")]
    pub meal: f32,
    /// How many of this species the ecology keeps alive near the hero: below it, one is born (and none is taken while that would leave less).
    #[serde(default)]
    pub floor: u32,
    /// Seconds it must be seen for before it first eats (nothing happens the moment the creatures appear).
    #[serde(default = "twenty")]
    pub settle: f32,
    /// How fast it closes in on its prey when it hunts for real, as a share of its walk (and what its bite does as a share of its damage).
    #[serde(default)]
    pub chase: f32,
    #[serde(default)]
    pub bite: f32,
}

impl Default for Diet {
    fn default() -> Self {
        Diet {
            grazes: vec![],
            prey: vec![],
            drinks: None,
            patches: vec![],
            carrion: false,
            steals: false,
            fears: vec![],
            scare: fourteen(),
            range: sixty(),
            hunts_below: six_tenths(),
            kill_every: ninety(),
            meal: half(),
            floor: 0,
            settle: twenty(),
            chase: 0.0,
            bite: 0.0,
        }
    }
}

/// A species that is a plant too: a pool of life the beasts that graze it eat, that grows back with time (and faster in the rain).
#[derive(Deserialize, Clone, Debug)]
pub struct Plant {
    /// Days of life it holds when whole, and the most care could ever raise that to.
    pub life: f32,
    #[serde(default)]
    pub max: f32,
    /// Days of life it grows back each second.
    pub regrow: f32,
    /// The factor on that while it rains.
    #[serde(default = "one")]
    pub rain: f32,
    /// What one graze takes, in days.
    pub bite: f32,
}

fn one() -> f32 {
    1.0
}

/// What the file gives: the two sections (either can be missing).
#[derive(Asset, TypePath, Clone, Debug, Default)]
pub struct Species {
    pub diet: Option<Diet>,
    pub plant: Option<Plant>,
}

#[derive(Deserialize)]
struct Values {
    #[serde(default)]
    diet: Option<Diet>,
    #[serde(default)]
    plant: Option<Plant>,
}

#[derive(Deserialize)]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

/// Reads the `diet` and `plant` sections of the text of a `.data.ron` of type `Creature`.
pub fn read(text: &str) -> Result<Species, String> {
    let options = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    let file: File = options.from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Creature" {
        return Err(format!("its type is `{}`, not `Creature`", file.r#type));
    }
    let species = Species { diet: file.values.diet, plant: file.values.plant };
    if species.diet.is_none() && species.plant.is_none() {
        return Err("it has neither a `diet` nor a `plant` section".into());
    }
    if let Some(d) = &species.diet {
        if d.range <= 0.0 || d.scare <= 0.0 || d.kill_every <= 0.0 {
            return Err("`range`, `scare` and `kill_every` must be above 0".into());
        }
        if !(0.0..=1.0).contains(&d.meal) || !(0.0..=1.0).contains(&d.hunts_below) {
            return Err("`meal` and `hunts_below` are shares between 0 and 1".into());
        }
        if d.patches.iter().any(|p| p.kind.is_empty() || p.bite <= 0.0) {
            return Err("a patch needs a `kind` and a `bite` above 0".into());
        }
    }
    if let Some(p) = &species.plant
        && (p.life <= 0.0 || p.regrow < 0.0 || p.bite <= 0.0)
    {
        return Err("a plant needs `life` and `bite` above 0 and a `regrow` of 0 or more".into());
    }
    Ok(species)
}

#[derive(Default, TypePath)]
pub struct SpeciesLoader;

impl AssetLoader for SpeciesLoader {
    type Asset = Species;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Species, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}
