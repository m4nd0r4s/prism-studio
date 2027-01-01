//! Named collision layers: one `*.layers.ron` file in the project's assets.
//!
//! ```ron
//! Layers(layers: ["Default", "Solid", "Optical", "Player"])
//! ```
//!
//! An optional `matrix: [("Player", "EnemyShot"), …]` lists the pairs of layers that collide (what the
//! layers editor's matrix writes). A collider whose `RapierGroups.collides_with` is empty then
//! collides with the layers the matrix pairs with its `member_of` layers (without a matrix: with
//! everything).
//!
//! `type_name: "CollisionLayer"` gives the enum another name than `Layer`, for a game that also uses a
//! package with a `Layer` of its own (prism.motion): the types of the host share one namespace.
//!
//! The first 32 names are the 32 bits of a collision group. The names become the Gobo enum
//! `rapier::Layer` (in the interface text, like `input::Action`), the lists of the
//! `RapierGroups` component name them, and a query's `Filter.groups` takes them.
use bevy::prelude::*;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The layers of the project, in bit order.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct RapierLayers {
    pub names: Vec<String>,
    /// Pairs of layers that collide (either order); empty: no matrix, everything collides.
    pub matrix: Vec<(String, String)>,
    /// What scripts call the enum; empty: `Layer`.
    pub type_name: String,
    /// The file they came from, if any.
    pub source: Option<PathBuf>,
}

/// Where the layers file is, when the game does not want the search to find it: insert this
/// resource before the plugin is added.
#[derive(Resource, Clone, Debug)]
pub struct RapierLayersFile(pub PathBuf);

#[derive(Deserialize)]
#[serde(rename = "Layers")]
struct LayersFile {
    layers: Vec<String>,
    #[serde(default)]
    matrix: Vec<(String, String)>,
    #[serde(default)]
    type_name: String,
}

/// The name of the enum when the file gives none.
const TYPE_NAME: &str = "Layer";

/// Parses the text of a `.layers.ron` file.
pub fn read(text: &str) -> Result<RapierLayers, String> {
    let (names, matrix) = parse_full(text)?;
    let f: LayersFile = ron::from_str(text).map_err(|e| format!("not a layers file: {e}"))?;
    let type_name = f.type_name;
    let mut ch = type_name.chars();
    let ok = type_name.is_empty()
        || (ch.next().is_some_and(|c| c.is_ascii_uppercase())
            && ch.all(|c| c.is_ascii_alphanumeric()));
    if !ok {
        return Err(format!(
            "type_name `{type_name}`: use letters and digits, starting with a capital"
        ));
    }
    Ok(RapierLayers {
        names,
        matrix,
        type_name,
        source: None,
    })
}

/// Parses the text of a `.layers.ron` file: the names.
pub fn parse(text: &str) -> Result<Vec<String>, String> {
    parse_full(text).map(|(names, _)| names)
}

/// Parses the text of a `.layers.ron` file: the names and the matrix pairs.
pub fn parse_full(text: &str) -> Result<(Vec<String>, Vec<(String, String)>), String> {
    let f: LayersFile = ron::from_str(text).map_err(|e| format!("not a layers file: {e}"))?;
    validate(&f.layers)?;
    for (a, b) in &f.matrix {
        for n in [a, b] {
            if !f.layers.contains(n) {
                return Err(format!("the matrix names `{n}`, which is not a layer"));
            }
        }
    }
    Ok((f.layers, f.matrix))
}

/// A layer name is a Gobo enum variant: letters, digits and `_`, starting with a letter, and
/// there are at most 32 of them, each once.
pub fn validate(names: &[String]) -> Result<(), String> {
    if names.len() > 32 {
        return Err(format!("{} layers: there can be at most 32", names.len()));
    }
    for (i, n) in names.iter().enumerate() {
        let mut ch = n.chars();
        let ok = ch.next().is_some_and(|c| c.is_ascii_alphabetic())
            && ch.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ok {
            return Err(format!(
                "layer `{n}`: use letters, digits and `_`, starting with a letter"
            ));
        }
        if names[..i].contains(n) {
            return Err(format!("layer `{n}` is listed twice"));
        }
    }
    Ok(())
}

/// The file text a layers editor writes.
pub fn to_ron(names: &[String]) -> String {
    to_ron_full(names, &[])
}

/// The file text with a matrix (the pairs that collide).
pub fn to_ron_full(names: &[String], matrix: &[(String, String)]) -> String {
    let mut s = String::from("Layers(\n    layers: [\n");
    for n in names {
        s.push_str(&format!("        \"{n}\",\n"));
    }
    s.push_str("    ],\n");
    if !matrix.is_empty() {
        s.push_str("    matrix: [\n");
        for (a, b) in matrix {
            s.push_str(&format!("        (\"{a}\", \"{b}\"),\n"));
        }
        s.push_str("    ],\n");
    }
    s.push_str(")\n");
    s
}

impl RapierLayers {
    /// The bit of a layer, or none for a name that is not one.
    pub fn bit(&self, name: &str) -> Option<u32> {
        self.names.iter().position(|n| n == name).map(|i| 1u32 << i)
    }

    /// The mask of a list of names: all bits for an empty list. The names that are not layers
    /// are returned too, so that the caller can say so.
    pub fn mask(&self, names: &[String]) -> (u32, Vec<String>) {
        if names.is_empty() {
            return (u32::MAX, Vec::new());
        }
        let mut mask = 0;
        let mut unknown = Vec::new();
        for n in names {
            match self.bit(n) {
                Some(b) => mask |= b,
                None => unknown.push(n.clone()),
            }
        }
        (mask, unknown)
    }

    /// What the layers named in `member_of` collide with, by the matrix (all bits without one).
    pub fn partners(&self, member_of: &[String]) -> u32 {
        if self.matrix.is_empty() {
            return u32::MAX;
        }
        let mut mask = 0;
        for (a, b) in &self.matrix {
            let any = member_of.is_empty();
            let (ma, mb) = (any || member_of.contains(a), any || member_of.contains(b));
            if ma {
                mask |= self.bit(b).unwrap_or(0);
            }
            if mb {
                mask |= self.bit(a).unwrap_or(0);
            }
        }
        mask
    }

    /// Has the project no layers?
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The name of the layer a bit index stands for.
    pub fn name(&self, index: usize) -> Option<&str> {
        self.names.get(index).map(String::as_str)
    }

    /// What scripts call the enum of the layers.
    pub fn type_name(&self) -> &str {
        if self.type_name.is_empty() {
            TYPE_NAME
        } else {
            &self.type_name
        }
    }

    /// The `.goboi` text of the enum scripts use: `rapier::Layer` (or its `type_name`).
    pub fn goboi(&self) -> String {
        if self.names.is_empty() {
            // a project with no layers file: one layer, so that the enum exists and scripts that
            // name `Layer` still compile
            return "@module(\"rapier\") enum Layer {\n    Default,\n}\n".to_string();
        }
        let mut s = format!("@module(\"rapier\") enum {} {{\n", self.type_name());
        for n in &self.names {
            s.push_str(&format!("    {n},\n"));
        }
        s.push_str("}\n");
        s
    }
}

/// The first `*.layers.ron` under `dir` (a few levels deep), by path order.
fn find_in(dir: &Path, depth: usize) -> Option<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in &entries {
        let p = e.path();
        if p.is_file() && p.to_string_lossy().ends_with(".layers.ron") {
            return Some(p);
        }
    }
    if depth > 0 {
        for e in &entries {
            let p = e.path();
            let name = e.file_name();
            let name = name.to_string_lossy();
            if p.is_dir()
                && !name.starts_with('.')
                && name != "target"
                && let Some(f) = find_in(&p, depth - 1)
            {
                return Some(f);
            }
        }
    }
    None
}

/// The project's layers file: `RapierLayersFile`, else `PRISM_ASSETS_DIR`, else `assets/` of
/// the working directory, of the cargo manifest directory, or of an exported game (`assets/` next
/// to the executable, or `Contents/Resources/assets` of a macOS `.app`).
pub fn locate(world: &World) -> Option<PathBuf> {
    if let Some(f) = world.get_resource::<RapierLayersFile>() {
        return Some(f.0.clone());
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(d) = std::env::var("PRISM_ASSETS_DIR") {
        dirs.push(PathBuf::from(d));
    }
    dirs.push(PathBuf::from("assets"));
    if let Ok(m) = std::env::var("CARGO_MANIFEST_DIR") {
        dirs.push(Path::new(&m).join("assets"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        if let Some(contents) = dir.parent() {
            dirs.push(contents.join("Resources/assets"));
        }
        dirs.push(dir.join("assets"));
    }
    dirs.iter().find_map(|d| find_in(d, 3))
}

/// Reads the layers (an empty list when there is no file).
pub fn load(world: &World) -> RapierLayers {
    let Some(path) = locate(world) else {
        return RapierLayers::default();
    };
    match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| read(&t))
    {
        Ok(layers) => RapierLayers {
            source: Some(path),
            ..layers
        },
        Err(e) => {
            error!("prism.physics-rapier: {}: {e}", path.display());
            RapierLayers::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layers_file_makes_masks_and_an_enum() {
        let names = parse("Layers(layers: [\"Default\", \"Solid\", \"Optical\"])").unwrap();
        let l = RapierLayers {
            names,
            ..Default::default()
        };
        assert_eq!(l.bit("Solid"), Some(2));
        assert_eq!(l.mask(&["Optical".into(), "Default".into()]).0, 0b101);
        assert_eq!(l.mask(&[]).0, u32::MAX);
        assert_eq!(l.mask(&["Nope".into()]).1, vec!["Nope".to_string()]);
        assert_eq!(
            l.goboi(),
            "@module(\"rapier\") enum Layer {\n    Default,\n    Solid,\n    Optical,\n}\n"
        );
        assert_eq!(parse(&to_ron(&l.names)).unwrap(), l.names);
    }

    #[test]
    fn a_matrix_says_what_a_layer_collides_with() {
        let (names, matrix) = parse_full(
            "Layers(layers: [\"Player\", \"Enemy\", \"Shot\"], matrix: [(\"Shot\", \"Enemy\"), (\"Player\", \"Enemy\")])",
        )
        .unwrap();
        let l = RapierLayers {
            names: names.clone(),
            matrix: matrix.clone(),
            ..Default::default()
        };
        assert_eq!(l.partners(&["Shot".into()]), 0b010);
        assert_eq!(l.partners(&["Enemy".into()]), 0b101);
        assert_eq!(
            parse_full(&to_ron_full(&names, &matrix)).unwrap(),
            (names, matrix)
        );
        assert!(parse_full("Layers(layers: [\"A\"], matrix: [(\"A\", \"B\")])").is_err());
        assert_eq!(RapierLayers::default().partners(&["X".into()]), u32::MAX);
    }

    #[test]
    fn the_enum_can_have_another_name() {
        let l = read("Layers(layers: [\"Solid\"], type_name: \"CollisionLayer\")").unwrap();
        assert_eq!(
            l.goboi(),
            "@module(\"rapier\") enum CollisionLayer {\n    Solid,\n}\n"
        );
        assert_eq!(read("Layers(layers: [\"Solid\"])").unwrap().type_name(), "Layer");
        assert!(read("Layers(layers: [\"Solid\"], type_name: \"a b\")").is_err());
    }

    #[test]
    fn bad_names_are_refused() {
        assert!(parse("Layers(layers: [\"a b\"])").is_err());
        assert!(parse("Layers(layers: [\"A\", \"A\"])").is_err());
        assert!(parse("Layers(layers: [\"1A\"])").is_err());
    }
}
