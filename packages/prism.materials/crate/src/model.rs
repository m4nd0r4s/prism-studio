//! The eight properties every material has, from 0 to 10, and the table of materials a game loads from data assets.
//! A material is a file `data/materials/<id>.matter.data.ron` (`type: "Matter"`); the table is built from the folder.
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// The names of the properties, in the order of `Props::all`.
pub const PROPS: [&str; 8] = ["density", "hardness", "toughness", "elasticity", "window", "corrosion", "affinity", "purity"];

/// What a property is for, in a few words (the item sheet and the editor show it).
pub const PROP_HINTS: [&str; 8] = [
    "the weight of the piece: more blow, less speed",
    "holds the edge and resists scratches; very hard is brittle",
    "takes an impact without cracking",
    "comes back to its shape: springs, bows, hafts",
    "the heat or moisture range it can be worked in; a wide one forgives mistakes",
    "how fast it rusts, rots or spoils",
    "how well it takes a rune or a seal",
    "rises with refining and folding; low purity hides flaws",
];

/// The eight properties, each from 0 to 10. Density is read as g/cm3 where that fits (iron 7.8).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Props {
    pub density: f32,
    pub hardness: f32,
    pub toughness: f32,
    pub elasticity: f32,
    pub window: f32,
    pub corrosion: f32,
    pub affinity: f32,
    pub purity: f32,
}

impl Props {
    pub fn all(&self) -> [f32; 8] {
        [self.density, self.hardness, self.toughness, self.elasticity, self.window, self.corrosion, self.affinity, self.purity]
    }

    /// A property by name, None for a name that is none of the eight.
    pub fn get(&self, name: &str) -> Option<f32> {
        PROPS.iter().position(|p| *p == name).map(|i| self.all()[i])
    }

    /// Every property inside 0 to 10.
    pub fn is_valid(&self) -> bool {
        self.all().iter().all(|v| (0.0..=10.0).contains(v))
    }
}

/// One kind of matter: iron, ash, leather, bread.
#[derive(Asset, TypePath, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Matter {
    pub id: String,
    /// What the player reads ("Iron", "Ash wood").
    pub name: String,
    /// "metal", "stone", "bone", "wood", "leather", "cloth", "food", "paper", "body", "part", ...
    pub category: String,
    pub props: Props,
    /// What is special about it, in a line.
    pub note: String,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Matter,
}

/// Reads the text of a `.data.ron` of type `Matter`.
pub fn read(text: &str) -> Result<Matter, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    match () {
        _ if file.r#type != "Matter" => Err(format!("its type is `{}`, not `Matter`", file.r#type)),
        _ if file.values.id.is_empty() => Err("a material needs an id".into()),
        _ if !file.values.props.is_valid() => Err(format!("`{}` has a property outside 0 to 10", file.values.id)),
        _ => Ok(file.values),
    }
}

/// All the materials of a game, by id.
#[derive(Resource, Clone, Debug, Default)]
pub struct Table {
    matters: BTreeMap<String, Matter>,
}

impl Table {
    pub fn from_matters(list: impl IntoIterator<Item = Matter>) -> Table {
        Table { matters: list.into_iter().map(|m| (m.id.clone(), m)).collect() }
    }

    /// Reads every `*.matter.data.ron` of a folder (for tools and tests that run without the asset server).
    pub fn read_dir(dir: &Path) -> Result<Table, String> {
        let mut list = vec![];
        for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".matter.data.ron")) {
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                list.push(read(&text).map_err(|e| format!("{}: {e}", path.display()))?);
            }
        }
        Ok(Table::from_matters(list))
    }

    pub fn get(&self, id: &str) -> Option<&Matter> {
        self.matters.get(id)
    }

    /// The properties of a material; a material the table does not know has none (all zero).
    pub fn props(&self, id: &str) -> Props {
        self.matters.get(id).map_or_else(Props::default, |m| m.props)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.matters.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.matters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.matters.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Matter> {
        self.matters.values()
    }

    /// The id of a material from what a person or a data file calls it ("Iron", "iron", "red iron").
    pub fn id_of(&self, word: &str) -> Option<&str> {
        let key = word.trim().to_lowercase().replace([' ', '-'], "_");
        self.matters.get_key_value(key.as_str()).map(|(k, _)| k.as_str()).or_else(|| self.matters.values().find(|m| m.name.to_lowercase() == word.trim().to_lowercase()).map(|m| m.id.as_str()))
    }
}
