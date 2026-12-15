//! Named collision layers: one `*.layers.ron` file in the project's assets.
//!
//! ```ron
//! Layers(layers: ["Default", "Solid", "Optical", "Player"])
//! ```
//!
//! The first 32 names are the 32 bits of a collision group. The names become the Gobo enum
//! `rapier::Layer` (in the interface text, like `input::Action`), the lists of the
//! `CollisionGroups` component name them, and a query's `Filter.groups` takes them.
use bevy::prelude::*;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The layers of the project, in bit order.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct RapierLayers {
    pub names: Vec<String>,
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
}

/// Parses the text of a `.layers.ron` file.
pub fn parse(text: &str) -> Result<Vec<String>, String> {
    let f: LayersFile = ron::from_str(text).map_err(|e| format!("not a layers file: {e}"))?;
    validate(&f.layers)?;
    Ok(f.layers)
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
    let mut s = String::from("Layers(\n    layers: [\n");
    for n in names {
        s.push_str(&format!("        \"{n}\",\n"));
    }
    s.push_str("    ],\n)\n");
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

    /// The name of the layer a bit index stands for.
    pub fn name(&self, index: usize) -> Option<&str> {
        self.names.get(index).map(String::as_str)
    }

    /// The `.goboi` text of the enum scripts use: `rapier::Layer`.
    pub fn goboi(&self) -> String {
        if self.names.is_empty() {
            // a project with no layers file: one layer, so that the enum exists and scripts that
            // name `Layer` still compile
            return "@module(\"rapier\") enum Layer {\n    Default,\n}\n".to_string();
        }
        let mut s = String::from("@module(\"rapier\") enum Layer {\n");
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
/// the working directory or of the cargo manifest directory.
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
    dirs.iter().find_map(|d| find_in(d, 3))
}

/// Reads the layers (an empty list when there is no file).
pub fn load(world: &World) -> RapierLayers {
    let Some(path) = locate(world) else {
        return RapierLayers::default();
    };
    match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| parse(&t))
    {
        Ok(names) => RapierLayers {
            names,
            source: Some(path),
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
            source: None,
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
    fn bad_names_are_refused() {
        assert!(parse("Layers(layers: [\"a b\"])").is_err());
        assert!(parse("Layers(layers: [\"A\", \"A\"])").is_err());
        assert!(parse("Layers(layers: [\"1A\"])").is_err());
    }
}
