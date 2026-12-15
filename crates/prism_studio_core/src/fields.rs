//! Unknown component fields (`nq1.159`): a scene that says `DirectionalLight ( shadows_enabled: true )`
//! when Bevy 0.20 calls the field `shadow_maps_enabled` loads with no light and no log line in a
//! game. `prism check` has no type registry, but the game's schema dump (`.prism/schema/game.json`,
//! written by the Studio from the game's BRP registry) lists every field of every component, so
//! the scene and prefab files are checked against that: a field the type does not have is a
//! warning, with the nearest names.

use std::collections::BTreeMap;
use std::path::Path;

use prism_scene::sdm::SceneEntity;
use prism_scene::{Value, format};

use crate::check::{Problem, Severity};

/// Where the schema dump lives, relative to the project root.
pub const SCHEMA_FILE: &str = ".prism/schema/game.json";

/// The Studio's own stand-ins for components that are not `Reflect` (`prism_scene::spawn::adapters`):
/// their fields are the adapter's, not a registry type's.
const ADAPTERS: [&str; 2] = ["PrimitiveMesh", "ShapeMesh"];

/// The fields of every struct component the game's registry has.
pub struct Schema {
    /// Full type path -> its field names (only types that are closed structs).
    types: BTreeMap<String, Vec<String>>,
}

impl Schema {
    /// Reads `.prism/schema/game.json` of the project at `root`; `None` when there is none.
    pub fn load(root: &Path) -> Option<Schema> {
        let text = std::fs::read_to_string(root.join(SCHEMA_FILE)).ok()?;
        Self::parse(&text)
    }

    /// Reads a schema dump (a JSON object keyed by type path).
    pub fn parse(text: &str) -> Option<Schema> {
        let json: serde_json::Value = serde_json::from_str(text).ok()?;
        let mut types = BTreeMap::new();
        for (path, ty) in json.as_object()? {
            let closed = ty.get("additionalProperties") == Some(&serde_json::Value::Bool(false));
            if closed && ty.get("kind").and_then(|k| k.as_str()) == Some("Struct") {
                let fields = ty
                    .get("properties")
                    .and_then(|p| p.as_object())
                    .map(|p| p.keys().cloned().collect())
                    .unwrap_or_default();
                types.insert(path.clone(), fields);
            }
        }
        Some(Schema { types })
    }

    /// The fields of the component a scene calls `ty` (a short or a full path). `None` when the
    /// registry does not have it, or when the short name means more than one type.
    fn fields_of(&self, ty: &str) -> Option<&Vec<String>> {
        if let Some(f) = self.types.get(ty) {
            return Some(f);
        }
        let short = format!("::{ty}");
        let mut found = self.types.iter().filter(|(k, _)| k.ends_with(&short));
        let first = found.next()?;
        found.next().is_none().then_some(first.1)
    }

    /// The unknown fields in a scene or prefab file: a warning for each.
    pub fn problems(&self, file: &str, text: &str) -> Vec<Problem> {
        let Ok(scene) = format::read(text) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in &scene.entities {
            self.entity(file, text, e, &mut out);
        }
        out
    }

    fn entity(&self, file: &str, text: &str, e: &SceneEntity, out: &mut Vec<Problem>) {
        for c in &e.components {
            let Value::Struct(_, fields) = &c.value else {
                continue;
            };
            if ADAPTERS.contains(&c.ty.as_str()) {
                continue;
            }
            let Some(known) = self.fields_of(&c.ty) else {
                continue;
            };
            for (name, _) in fields {
                if known.contains(name) {
                    continue;
                }
                let near = nearest(name, known);
                let hint = if near.is_empty() {
                    String::new()
                } else {
                    format!(
                        " (did you mean {}?)",
                        near.iter()
                            .map(|n| format!("`{n}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                let line = line_of(text, &c.ty, name);
                out.push(
                    Problem::new(
                        Severity::Warning,
                        "scene/unknown-field",
                        format!(
                            "`{}` of `{}` has no field `{name}`: the game would drop the whole component{hint}",
                            c.ty, e.name
                        ),
                    )
                    .at(file, line, None),
                );
            }
        }
    }
}

/// Up to three field names that look like `name`: the ones that share a word with it, nearest first.
fn nearest(name: &str, known: &[String]) -> Vec<String> {
    let words: Vec<&str> = name.split('_').collect();
    let mut scored: Vec<(usize, &String)> = known
        .iter()
        .filter(|k| k.split('_').any(|w| words.contains(&w)) || distance(name, k) <= 3)
        .map(|k| (distance(name, k), k))
        .collect();
    scored.sort();
    scored.into_iter().take(3).map(|(_, k)| k.clone()).collect()
}

/// Levenshtein distance.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The line of `field:` after the first `"ty"` key, if the text has them.
fn line_of(text: &str, ty: &str, field: &str) -> Option<usize> {
    let at = text.find(&format!("\"{ty}\""))?;
    let rel = text[at..].find(&format!("{field}:"))?;
    Some(text[..at + rel].matches('\n').count() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = r#"{
        "bevy_light::directional_light::DirectionalLight": {
            "kind": "Struct", "additionalProperties": false,
            "properties": { "illuminance": {}, "shadow_maps_enabled": {}, "color": {} }
        },
        "bevy_light::point_light::PointLight": {
            "kind": "Struct", "additionalProperties": false,
            "properties": { "intensity": {}, "range": {} }
        },
        "game::Light": { "kind": "Struct", "additionalProperties": false, "properties": { "a": {} } },
        "other::Light": { "kind": "Struct", "additionalProperties": false, "properties": { "b": {} } },
        "bevy_light::Mode": { "kind": "Enum", "additionalProperties": false, "properties": {} }
    }"#;

    const SCENE: &str = "(\n    version: 1,\n    role: Level,\n    name: \"T\",\n    entities: [\n        ( id: \"sun\", name: \"Sun\", components: {\n            \"DirectionalLight\": ( illuminance: 9000.0, shadows_enabled: true ),\n            \"PointLight\": ( intensity: 10.0 ),\n            \"Light\": ( zzz: 1 ),\n        } ),\n    ],\n)\n";

    #[test]
    fn an_unknown_field_is_a_warning_with_the_nearest_name() {
        let s = Schema::parse(SCHEMA).unwrap();
        let p = s.problems("assets/t.scene.ron", SCENE);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(p[0].code, "scene/unknown-field");
        assert_eq!(p[0].severity, Severity::Warning);
        assert!(
            p[0].message.contains("`shadows_enabled`"),
            "{}",
            p[0].message
        );
        assert!(
            p[0].message.contains("`shadow_maps_enabled`"),
            "{}",
            p[0].message
        );
        assert_eq!(p[0].line, Some(7));
    }

    #[test]
    fn a_short_name_that_means_two_types_is_not_guessed() {
        let s = Schema::parse(SCHEMA).unwrap();
        assert!(s.fields_of("Light").is_none());
        assert!(s.fields_of("game::Light").is_some());
        assert!(s.fields_of("Mode").is_none(), "an enum has no fields");
    }
}
