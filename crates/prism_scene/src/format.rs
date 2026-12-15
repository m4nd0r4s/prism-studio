//! The `.scene.ron` serializer: reads the text into the SDM and writes entities and components as
//! text snippets for the lossless document to splice in. This is the only place that knows the
//! file's shape (`version`, `role`, `entities: [ ( id, name, parent, components: { "Type": value } ) ]`);
//! nothing above it does, so a `.bsn` serializer can sit beside it.
//!
//! The hierarchy is a **flat list with a `parent:` id** (the file order is the order among
//! siblings), so moving an entity under another is one line, and a patch addresses an entity by
//! the chain of ids (§1.4).

use crate::patch::{Address, Param, Patch, ROOT};
use crate::sdm::{ComponentData, Instance, Problem, Role, Scene, SceneEntity};
use crate::value::{ParseError, Value, quote};

/// The format version this code writes and reads.
pub const VERSION: u32 = 1;

/// Why a scene could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SceneError {
    /// The text is not valid RON.
    #[error("{0}")]
    Syntax(ParseError),
    /// It is RON, but not a scene.
    #[error("not a scene: {0}")]
    Shape(String),
}

/// Reads a scene from the text of a `.scene.ron` file.
pub fn read(text: &str) -> Result<Scene, SceneError> {
    let root = Value::parse(text).map_err(SceneError::Syntax)?;
    let Value::Struct(_, fields) = &root else {
        return Err(SceneError::Shape("the file is not a struct".into()));
    };
    let mut scene = Scene {
        version: VERSION,
        ..Scene::default()
    };
    let (mut overrides, mut added, mut removed) = (None, None, None);
    for (k, v) in fields {
        match k.as_str() {
            "version" => {
                scene.version = match v {
                    Value::Int(n) if *n >= 0 => *n as u32,
                    _ => return Err(SceneError::Shape("`version` is not a number".into())),
                }
            }
            "role" => {
                scene.role = match v {
                    Value::Ident(r) if r == "Level" => Role::Level,
                    Value::Ident(r) if r == "Prefab" => Role::Prefab,
                    Value::Ident(r) if r == "Variant" => Role::Variant,
                    other => {
                        return Err(SceneError::Shape(format!(
                            "`role` must be Level, Prefab or Variant, not {}",
                            other.to_ron()
                        )));
                    }
                }
            }
            "name" => scene.name = v.as_str().unwrap_or_default().to_string(),
            "base" => scene.base = v.as_str().map(Into::into),
            "settings" => scene.settings = Some(v.clone()),
            "overrides" => overrides = Some(v),
            "added" => added = Some(v),
            "removed" => removed = Some(v),
            "expose" => scene.expose = read_params(v, &mut scene.problems),
            "sealed" => {
                scene.sealed = read_addresses(v, None, &mut scene.problems);
            }
            "entities" => {
                let Value::List(list) = v else {
                    return Err(SceneError::Shape("`entities` is not a list".into()));
                };
                for item in list {
                    scene.entities.push(entity(item, &mut scene.problems)?);
                }
            }
            other => scene.problems.push(Problem::UnknownField {
                entity: None,
                field: other.to_string(),
            }),
        }
    }
    scene.patch = read_patch(overrides, None, added, removed, None, &mut scene.problems)?;
    check(&mut scene);
    Ok(scene)
}

fn entity(v: &Value, problems: &mut Vec<Problem>) -> Result<SceneEntity, SceneError> {
    let Value::Struct(_, fields) = v else {
        return Err(SceneError::Shape("an entity is not a struct".into()));
    };
    let mut e = SceneEntity {
        id: String::new(),
        name: String::new(),
        parent: None,
        locked: false,
        components: Vec::new(),
        instance: None,
    };
    let (mut of, mut overrides, mut at, mut added, mut removed) = (None, None, None, None, None);
    for (k, val) in fields {
        match k.as_str() {
            "id" => e.id = val.as_str().unwrap_or_default().to_string(),
            "name" => e.name = val.as_str().unwrap_or_default().to_string(),
            "parent" => e.parent = val.as_str().map(Into::into),
            "locked" => e.locked = val.as_bool().unwrap_or(false),
            "components" => match val {
                Value::Map(m) => {
                    for (key, value) in m {
                        let Some(ty) = key.as_str() else {
                            return Err(SceneError::Shape(
                                "a component's key is not a string".into(),
                            ));
                        };
                        e.components.push(ComponentData {
                            ty: ty.to_string(),
                            value: value.clone(),
                        });
                    }
                }
                _ => return Err(SceneError::Shape("`components` is not a map".into())),
            },
            "of" => of = val.as_str().map(String::from),
            "overrides" => overrides = Some(val),
            "at" => at = Some(val),
            "added" => added = Some(val),
            "removed" => removed = Some(val),
            other => problems.push(Problem::UnknownField {
                entity: Some(e.id.clone()),
                field: other.to_string(),
            }),
        }
    }
    if e.id.is_empty() {
        return Err(SceneError::Shape("an entity has no `id`".into()));
    }
    if e.name.is_empty() {
        e.name = e.id.clone();
    }
    if let Some(of) = of {
        let patch = read_patch(overrides, at, added, removed, Some(&e.id), problems)?;
        e.instance = Some(Instance { of, patch });
    }
    Ok(e)
}

/// `at:`, `overrides:`, `added:` and `removed:` as a [`Patch`]. `at` is sugar for the root's
/// `Transform` fields and is read first.
fn read_patch(
    overrides: Option<&Value>,
    at: Option<&Value>,
    added: Option<&Value>,
    removed: Option<&Value>,
    host: Option<&str>,
    problems: &mut Vec<Problem>,
) -> Result<Patch, SceneError> {
    let mut patch = Patch::default();
    let root = [ROOT.to_string()];
    match at {
        Some(Value::Struct(_, fields)) => {
            for (k, v) in fields {
                patch.sets.push((
                    Address::field(&root, "Transform", std::slice::from_ref(k)),
                    v.clone(),
                ));
            }
        }
        Some(Value::Unit) | None => {}
        Some(_) => {
            return Err(SceneError::Shape(
                "`at` is not a struct of Transform fields".into(),
            ));
        }
    }
    match overrides {
        Some(Value::Map(m)) => {
            for (k, v) in m {
                let Some(text) = k.as_str() else {
                    return Err(SceneError::Shape(
                        "a key of `overrides` is not a string".into(),
                    ));
                };
                match Address::parse(text) {
                    Ok(a) => patch.sets.push((a, v.clone())),
                    Err(e) => problems.push(Problem::BadAddress {
                        entity: host.map(String::from),
                        text: text.to_string(),
                        why: e.why.to_string(),
                    }),
                }
            }
        }
        Some(_) => return Err(SceneError::Shape("`overrides` is not a map".into())),
        None => {}
    }
    match added {
        Some(Value::List(items)) => {
            for item in items {
                patch.added.push(entity(item, problems)?);
            }
        }
        Some(_) => return Err(SceneError::Shape("`added` is not a list".into())),
        None => {}
    }
    if let Some(r) = removed {
        match r {
            Value::List(_) => patch.removed = read_addresses(r, host, problems),
            _ => return Err(SceneError::Shape("`removed` is not a list".into())),
        }
    }
    Ok(patch)
}

fn read_addresses(v: &Value, entity: Option<&str>, problems: &mut Vec<Problem>) -> Vec<Address> {
    let mut out = Vec::new();
    for item in v.items().unwrap_or_default() {
        let Some(text) = item.as_str() else { continue };
        match Address::parse(text) {
            Ok(a) => out.push(a),
            Err(e) => problems.push(Problem::BadAddress {
                entity: entity.map(String::from),
                text: text.to_string(),
                why: e.why.to_string(),
            }),
        }
    }
    out
}

fn read_params(v: &Value, problems: &mut Vec<Problem>) -> Vec<Param> {
    let mut out = Vec::new();
    for item in v.items().unwrap_or_default() {
        let Some(name) = item.field("name").and_then(Value::as_str) else {
            continue;
        };
        let ty = match item.field("ty") {
            Some(Value::Ident(i)) => i.clone(),
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let range = item
            .field("range")
            .and_then(Value::items)
            .and_then(|r| Some((r.first()?.as_f64()?, r.get(1)?.as_f64()?)));
        out.push(Param {
            name: name.to_string(),
            ty,
            doc: item.field("doc").and_then(Value::as_str).map(String::from),
            range,
            unit: item.field("unit").and_then(Value::as_str).map(String::from),
            binds: item
                .field("binds")
                .map(|b| read_addresses(b, None, problems))
                .unwrap_or_default(),
        });
    }
    out
}

fn check(scene: &mut Scene) {
    let mut seen = std::collections::HashSet::new();
    for e in &scene.entities {
        if !seen.insert(e.id.as_str()) {
            scene.problems.push(Problem::DuplicateId(e.id.clone()));
        }
    }
    for e in &scene.entities {
        if let Some(p) = &e.parent
            && scene.index_of(p).is_none()
        {
            scene.problems.push(Problem::UnknownParent {
                entity: e.id.clone(),
                parent: p.clone(),
            });
        }
    }
    for e in &scene.entities {
        if let Some(p) = &e.parent
            && scene.is_ancestor(&e.id, p)
        {
            scene.problems.push(Problem::Cycle(e.id.clone()));
        }
    }
}

/// A new, empty scene file.
pub fn template(role: Role, name: &str) -> String {
    format!(
        "// A scene: entities with stable ids and components as reflected values (Prism Studio).\n\
         (\n    version: {VERSION},\n    role: {},\n    name: {},\n    entities: [\n    ],\n)\n",
        role.name(),
        quote(name)
    )
}

/// An entity as the text that goes into the `entities` list at `indent` spaces: the id, name and
/// parent on one line, then (for an instance) `of`, `at`, `overrides`, `added` and `removed`, then
/// each component on its own.
pub fn entity_text(e: &SceneEntity, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let mut head = format!("( id: {}, name: {}", quote(&e.id), quote(&e.name));
    if let Some(p) = &e.parent {
        head.push_str(&format!(", parent: {}", quote(p)));
    }
    if e.locked {
        head.push_str(", locked: true");
    }
    let mut lines: Vec<String> = Vec::new();
    if let Some(i) = &e.instance {
        head.push_str(&format!(", of: {}", quote(&i.of)));
        lines.extend(patch_lines(&i.patch, indent + 2));
    }
    if !e.components.is_empty() {
        let mut text = String::from("components: {\n");
        for c in &e.components {
            text.push_str(&format!(
                "{pad}      {}: {},\n",
                quote(&c.ty),
                c.value.to_ron_pretty(indent + 6, 100)
            ));
        }
        text.push_str(&format!("{pad}  }}"));
        lines.push(text);
    } else if e.instance.is_none() {
        head.push_str(", components: {}");
    }
    if lines.is_empty() {
        head.push_str(" )");
        return head;
    }
    let mut out = head;
    out.push_str(",\n");
    let last = lines.len() - 1;
    for (n, l) in lines.iter().enumerate() {
        out.push_str(&format!("{pad}  {l}"));
        out.push_str(if n == last { " )" } else { ",\n" });
    }
    out
}

/// The fields of a patch as the lines of an entity (`at`, `overrides`, `added`, `removed`), each
/// override on a line of its own.
fn patch_lines(patch: &Patch, indent: usize) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut lines = Vec::new();
    let (at, rest): (Vec<_>, Vec<_>) = patch.sets.iter().partition(|(a, _)| a.is_placement());
    if !at.is_empty() {
        let fields: Vec<String> = at
            .iter()
            .filter_map(|(a, v)| Some(format!("{}: {}", a.field_path().first()?, v.to_ron())))
            .collect();
        lines.push(format!("at: ( {} )", fields.join(", ")));
    }
    if !rest.is_empty() {
        let mut text = String::from("overrides: {\n");
        for (a, v) in rest {
            text.push_str(&format!(
                "{pad}    {}: {},\n",
                quote(&a.to_string()),
                v.to_ron_pretty(indent + 4, 100)
            ));
        }
        text.push_str(&format!("{pad}}}"));
        lines.push(text);
    }
    if !patch.added.is_empty() {
        let items: Vec<String> = patch
            .added
            .iter()
            .map(|a| entity_text(a, indent + 4))
            .collect();
        lines.push(format!("added: [ {} ]", items.join(", ")));
    }
    if !patch.removed.is_empty() {
        let items: Vec<String> = patch
            .removed
            .iter()
            .map(|a| quote(&a.to_string()))
            .collect();
        lines.push(format!("removed: [ {} ]", items.join(", ")));
    }
    lines
}

/// A new, empty prefab file (`.prefab.ron`): the scene format with `role: Prefab` and the one root
/// entity a prefab must have (`root_name` is its display name).
pub fn prefab_template(name: &str) -> String {
    let id = Scene::default().unique_id(name);
    format!(
        "// A prefab: one root entity (and what is under it), made to be instanced (Prism Studio).\n\
         (\n    version: {VERSION},\n    role: Prefab,\n    name: {},\n    entities: [\n        ( id: {}, name: {}, components: {{\n            \"Transform\": (),\n        }} ),\n    ],\n)\n",
        quote(name),
        quote(&id),
        quote(name)
    )
}

/// The ids of the entities with no parent: a prefab must have exactly one.
pub fn roots(scene: &Scene) -> Vec<&str> {
    scene
        .entities
        .iter()
        .filter(|e| e.parent.is_none())
        .map(|e| e.id.as_str())
        .collect()
}

/// A new variant of the prefab at `base`: a base and an empty patch (§1.8).
pub fn variant_template(name: &str, base: &str) -> String {
    format!(
        "// A variant: the prefab `base` and a patch over it (one line per override).\n\
         (\n    version: {VERSION},\n    role: Variant,\n    name: {},\n    base: {},\n    overrides: {{\n    }},\n)\n",
        quote(name),
        quote(base)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALL: &str = r#"// assets/scenes/levels/hall.scene.ron
(
    version: 1,
    role: Level,
    name: "Hall of Prisms",
    settings: ( ambient: Rgba(0.02, 0.03, 0.05, 1.0), gravity: (0.0, -9.81, 0.0) ),
    entities: [
        ( id: "sun",  name: "Sun",
          components: {
              "DirectionalLight": ( illuminance: 11000.0, shadows: true ),
              "Transform": ( rotation: Euler(-0.9, 0.4, 0.0) ),
          } ),
        ( id: "pedestal_a", name: "Pedestal A", parent: "sun",
          of: "scenes/prefabs/crystal_pedestal_red.prefab.ron",
          at: ( translation: (4.0, 0.0, -2.0) ),
          overrides: { "$pulse_period": 1.4, "crystal:Pulse.period": 1.4 },
          removed: [ "sparkles" ] ),
        ( id: "lamp", name: "Lamp", locked: true, components: { "Visibility": Hidden } ),
    ],
)
"#;

    #[test]
    fn reads_the_proposals_hall() {
        let s = read(HALL).unwrap();
        assert_eq!(
            (s.version, s.role, s.name.as_str()),
            (1, Role::Level, "Hall of Prisms")
        );
        assert_eq!(s.entities.len(), 3);
        assert!(s.settings.is_some());
        let sun = s.get("sun").unwrap();
        assert_eq!(sun.components.len(), 2);
        assert_eq!(
            sun.component("DirectionalLight")
                .unwrap()
                .value
                .field("illuminance"),
            Some(&Value::Float(11000.0))
        );
        let ped = s.get("pedestal_a").unwrap();
        assert_eq!(ped.parent.as_deref(), Some("sun"));
        let inst = ped.instance.as_ref().unwrap();
        assert!(inst.of.ends_with("crystal_pedestal_red.prefab.ron"));
        assert_eq!(inst.overrides(), 1 + 2 + 1);
        let lamp = s.get("lamp").unwrap();
        assert!(lamp.locked && lamp.is_hidden());
        assert!(s.problems.is_empty(), "{:?}", s.problems);
    }

    #[test]
    fn problems_are_reported_not_fatal() {
        let text = r#"( version: 1, role: Level, name: "x", wat: 1, entities: [
            ( id: "a", name: "A", parent: "b" ),
            ( id: "b", name: "B", parent: "a" ),
            ( id: "a", name: "A again", parent: "gone", extra: 1 ),
        ] )"#;
        let s = read(text).unwrap();
        assert!(s.problems.contains(&Problem::DuplicateId("a".into())));
        assert!(s.problems.contains(&Problem::UnknownParent {
            entity: "a".into(),
            parent: "gone".into()
        }));
        assert!(s.problems.iter().any(|p| matches!(p, Problem::Cycle(_))));
        assert!(s.problems.contains(&Problem::UnknownField {
            entity: None,
            field: "wat".into()
        }));
        assert!(s.problems.iter().any(|p| matches!(
            p,
            Problem::UnknownField {
                entity: Some(_),
                ..
            }
        )));
    }

    #[test]
    fn what_is_not_a_scene_says_why() {
        assert!(matches!(read("(1, 2)"), Err(SceneError::Shape(_))));
        assert!(matches!(read("( entities: 3 )"), Err(SceneError::Shape(_))));
        assert!(
            matches!(read("( entities: [ ( name: \"x\" ) ] )"), Err(SceneError::Shape(m)) if m.contains("id"))
        );
        assert!(matches!(read("( role: Nope )"), Err(SceneError::Shape(_))));
        assert!(matches!(read("(\n  a: )"), Err(SceneError::Syntax(e)) if e.line == 2));
    }

    #[test]
    fn the_template_and_an_entity_text_read_back() {
        let t = template(Role::Prefab, "Crystal \"A\"");
        let s = read(&t).unwrap();
        assert_eq!(
            (s.role, s.name.as_str(), s.entities.len()),
            (Role::Prefab, "Crystal \"A\"", 0)
        );
        let e = SceneEntity {
            id: "crate".into(),
            name: "Crate".into(),
            parent: Some("room".into()),
            locked: true,
            components: vec![ComponentData {
                ty: "Transform".into(),
                value: Value::Struct(
                    None,
                    vec![(
                        "translation".into(),
                        Value::Tuple(
                            None,
                            vec![Value::Float(1.0), Value::Float(0.0), Value::Float(0.0)],
                        ),
                    )],
                ),
            }],
            instance: None,
        };
        let text = format!("( entities: [\n        {},\n    ] )", entity_text(&e, 8));
        let back = read(&text).unwrap();
        assert_eq!(back.entities[0], e);
        // An entity with no components is one line.
        let bare = SceneEntity {
            components: vec![],
            parent: None,
            locked: false,
            ..e
        };
        assert!(!entity_text(&bare, 8).contains('\n'));
    }

    #[test]
    fn an_instance_prints_one_line_per_override_and_reads_back() {
        let mut patch = Patch::default();
        patch.sets.push((
            Address::parse("root:Transform.translation").unwrap(),
            Value::Tuple(
                None,
                vec![Value::Float(4.0), Value::Float(0.0), Value::Float(-2.0)],
            ),
        ));
        patch
            .sets
            .push((Address::parse("$tint").unwrap(), Value::Float(0.5)));
        patch.sets.push((
            Address::parse("glow:PointLight.intensity").unwrap(),
            Value::Float(9.0),
        ));
        patch.removed.push(Address::parse("sparkles").unwrap());
        let e = SceneEntity {
            id: "ped".into(),
            name: "Ped".into(),
            parent: Some("sun".into()),
            locked: false,
            components: vec![],
            instance: Some(Instance {
                of: "prefabs/p.prefab.ron".into(),
                patch,
            }),
        };
        let text = entity_text(&e, 8);
        assert_eq!(
            text.lines()
                .filter(|l| l.contains("$tint") || l.contains("intensity"))
                .count(),
            2
        );
        let back = read(&format!("( entities: [\n        {text},\n    ] )")).unwrap();
        assert_eq!(back.entities[0], e);
        // A variant template reads as a variant with an empty patch.
        let v = read(&variant_template("Red", "prefabs/p.prefab.ron")).unwrap();
        assert_eq!(
            (v.role, v.base.as_deref()),
            (Role::Variant, Some("prefabs/p.prefab.ron"))
        );
        assert!(v.patch.is_empty());
    }
}
