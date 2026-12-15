//! Prefabs as an asset type of their own (F2).
//!
//! A prefab is the scene format with **exactly one root entity**, saved as `name.prefab.ron`
//! (`role: Prefab`, or `role: Variant` with a `base:`). A level is a `.scene.ron`. The two share
//! everything underneath (the reader, the patch algebra, the `of:` instances); the extension is
//! what the browser, the editor mode and the Gobo APIs go by, and the one root is what an
//! instance's `root:` overrides and `at:` placement address.
//!
//! This module holds what is specific to the type: the checks a prefab must pass and **Make
//! prefab from selection**.

use prism_scene::format;
use prism_scene::sdm::{Role, Scene, SceneEntity};
use prism_scene::{ComponentData, Value};

use crate::check::{Problem, Severity};
use crate::document::{Document, DocumentError};
use crate::kind::{KindId, kinds};
use crate::scene::{SceneOpError, entities, read};

/// The extension of a prefab.
pub const EXT: &str = ".prefab.ron";

/// Whether a path is a prefab.
pub fn is_prefab_path(path: &str) -> bool {
    path.ends_with(EXT)
}

/// What is wrong with the scene-format file at `path` (`file` is how problems name it) given the
/// kind its name says. A `.prefab.ron` needs the Prefab (or Variant) role and one root entity; a
/// `.scene.ron` that says it is a prefab should be renamed (`prism migrate prefabs`).
pub fn problems(path: &str, file: &str, kind: &KindId, text: &str) -> Vec<Problem> {
    let Ok(scene) = format::read(text) else {
        return Vec::new(); // an unreadable file has its own problem
    };
    let mut out = Vec::new();
    if *kind == kinds::PREFAB {
        match scene.role {
            Role::Level => out.push(
                Problem::new(
                    Severity::Warning,
                    "prefab/role",
                    "a .prefab.ron says `role: Level`: a prefab's role is Prefab (or Variant with a `base:`)",
                )
                .at(file, None, None),
            ),
            Role::Prefab => {
                let roots = format::roots(&scene);
                if roots.len() != 1 {
                    let why = if roots.is_empty() {
                        "has no entities".to_string()
                    } else {
                        format!(
                            "has {} root entities ({}): put them under one",
                            roots.len(),
                            roots.join(", ")
                        )
                    };
                    out.push(
                        Problem::new(
                            Severity::Error,
                            "prefab/roots",
                            format!("a prefab needs exactly one root entity, `{path}` {why}"),
                        )
                        .at(file, None, None),
                    );
                }
            }
            Role::Variant => {}
        }
    } else if *kind == kinds::SCENE && matches!(scene.role, Role::Prefab | Role::Variant) {
        out.push(
            Problem::new(
                Severity::Warning,
                "prefab/extension",
                format!(
                    "`{path}` says `role: {}` but is a .scene.ron: rename it to .prefab.ron (`prism migrate prefabs`)",
                    scene.role.name()
                ),
            )
            .at(file, None, None),
        );
    }
    out
}

/// What [`make_from_selection`] worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// The text of the new `.prefab.ron`.
    pub text: String,
    /// The top-level entities of the selection (the ones the instance replaces).
    pub top: Vec<String>,
    /// Their common parent, which the instance goes under.
    pub parent: Option<String>,
    /// Where the selection's root was, which becomes the instance's placement.
    pub at: Option<[f32; 3]>,
    /// The display name of the instance.
    pub name: String,
}

fn floats(v: &Value) -> Option<[f32; 3]> {
    let Value::Tuple(_, items) = v else {
        return None;
    };
    let mut out = [0.0f32; 3];
    if items.len() != 3 {
        return None;
    }
    for (o, i) in out.iter_mut().zip(items) {
        *o = match i {
            Value::Float(f) => *f as f32,
            Value::Int(n) => *n as f32,
            _ => return None,
        };
    }
    Some(out)
}

/// Takes the translation out of a root's `Transform` (it becomes the instance's placement) and
/// leaves the root at the prefab's origin.
fn lift_translation(root: &mut SceneEntity) -> Option<[f32; 3]> {
    let c = root
        .components
        .iter_mut()
        .find(|c| c.ty == "Transform" || c.ty.ends_with("::Transform"))?;
    let Value::Struct(_, fields) = &mut c.value else {
        return None;
    };
    let slot = fields.iter_mut().find(|(k, _)| k == "translation")?;
    let at = floats(&slot.1)?;
    slot.1 = Value::Tuple(
        None,
        vec![Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)],
    );
    Some(at)
}

/// **Make prefab from selection**: the prefab made of the selected entities (and what is under
/// them) of `scene`. One selected root is the prefab's root, moved to the origin (its translation
/// becomes the instance's `at:`); several are put under a new root named `name`. The selection's
/// top-level entities must share a parent.
pub fn make_from_selection(
    scene: &Scene,
    ids: &[String],
    name: &str,
) -> Result<Made, SceneOpError> {
    if ids.is_empty() {
        return Err(SceneOpError::Refused("select an entity first".into()));
    }
    for id in ids {
        crate::scene::entity_of(scene, id)?;
    }
    // the top-level entities: those with no selected ancestor
    let top: Vec<String> = ids
        .iter()
        .filter(|id| {
            !ids.iter()
                .any(|other| other != *id && scene.is_ancestor(other, id))
        })
        .cloned()
        .collect();
    let parent_of = |t: &String| scene.get(t).and_then(|e| e.parent.clone());
    let parent = parent_of(&top[0]);
    if top.iter().any(|t| parent_of(t) != parent) {
        return Err(SceneOpError::Refused(
            "the selection has entities under different parents: select entities that share one"
                .into(),
        ));
    }
    // file order, whole subtrees
    let mut picked: Vec<usize> = Vec::new();
    for t in &top {
        for i in scene.subtree(t) {
            if !picked.contains(&i) {
                picked.push(i);
            }
        }
    }
    picked.sort_unstable();
    let mut ents: Vec<SceneEntity> = picked.iter().map(|&i| scene.entities[i].clone()).collect();
    let mut at = None;
    let inst_name;
    if top.len() == 1 {
        let root = ents
            .iter_mut()
            .find(|e| e.id == top[0])
            .expect("the selection's root is in its subtree");
        root.parent = None;
        inst_name = root.name.clone();
        at = lift_translation(root);
    } else {
        let mut taken = Scene::default();
        taken.entities = ents.clone();
        let root_id = taken.unique_id(name);
        for e in &mut ents {
            if top.contains(&e.id) {
                e.parent = Some(root_id.clone());
            }
        }
        ents.insert(
            0,
            SceneEntity {
                id: root_id,
                name: name.to_string(),
                parent: None,
                locked: false,
                components: vec![ComponentData {
                    ty: "Transform".into(),
                    value: Value::Unit,
                }],
                instance: None,
            },
        );
        inst_name = name.to_string();
    }
    let mut text = format::prefab_template(name);
    // replace the template's entity by the selection's
    let head = text
        .find("    entities: [")
        .expect("the template has an entities list");
    text.truncate(head);
    text.push_str("    entities: [\n");
    for e in &ents {
        text.push_str("        ");
        text.push_str(&format::entity_text(e, 8));
        text.push_str(",\n");
    }
    text.push_str("    ],\n)\n");
    Ok(Made {
        text,
        top,
        parent,
        at,
        name: inst_name,
    })
}

/// Replaces the entities `top` (and what is under them) of the scene document by one instance of
/// the prefab `of`, where the first of them was. One undo step. Returns the instance's id.
pub fn replace_with_instance(
    doc: &mut Document,
    top: &[String],
    of: &str,
    name: &str,
    parent: Option<&str>,
    at: Option<[f32; 3]>,
) -> Result<String, SceneOpError> {
    use prism_doc::Seg;
    use prism_scene::patch::{Address, Patch, ROOT};
    use prism_scene::sdm::Instance;
    let scene = read(doc)?;
    let first = top
        .iter()
        .filter_map(|t| scene.index_of(t))
        .min()
        .ok_or_else(|| SceneOpError::NoEntity(top.first().cloned().unwrap_or_default()))?;
    let mut victims: Vec<String> = Vec::new();
    for t in top {
        for i in scene.subtree(t) {
            let id = scene.entities[i].id.clone();
            if !victims.contains(&id) {
                victims.push(id);
            }
        }
    }
    let mut remaining = scene.clone();
    remaining.entities.retain(|e| !victims.contains(&e.id));
    let mut patch = Patch::default();
    if let Some(p) = at {
        patch.sets.push((
            Address::field(
                &[ROOT.to_string()],
                "Transform",
                &["translation".to_string()],
            ),
            Value::Tuple(
                None,
                p.iter()
                    .map(|x| Value::Float((f64::from(*x) * 1e4).round() / 1e4 + 0.0))
                    .collect(),
            ),
        ));
    }
    let e = SceneEntity {
        id: remaining.unique_id(name),
        name: name.to_string(),
        parent: parent.map(String::from),
        locked: false,
        components: Vec::new(),
        instance: Some(Instance {
            of: of.to_string(),
            patch,
        }),
    };
    let text = format::entity_text(&e, 8);
    let segs: Vec<Seg> = victims.iter().map(Seg::id).collect();
    let label = format!("Make prefab {name}");
    // the instance goes where the first removed entity was (entities before it stay before it)
    let removed_before = scene.entities[..first]
        .iter()
        .filter(|x| victims.contains(&x.id))
        .count();
    doc.group(&label, |d| {
        d.remove_many(&entities(), &segs, &label)?;
        d.insert_item(&entities(), first - removed_before, &text)?;
        Ok::<(), DocumentError>(())
    })?;
    Ok(e.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALL: &str = r#"(
    version: 1,
    role: Level,
    name: "Hall",
    entities: [
        ( id: "floor", name: "Floor", components: { "Transform": (translation: (0.0, 0.0, 0.0)) } ),
        ( id: "lamp", name: "Lamp", components: { "Transform": (translation: (3.0, 1.0, 2.0)) } ),
        ( id: "bulb", name: "Bulb", parent: "lamp", components: { "PointLight": () } ),
        ( id: "door", name: "Door", components: {} ),
    ],
)
"#;

    fn doc(text: &str) -> Document {
        Document::new(
            "assets/hall.scene.ron".into(),
            Some(kinds::SCENE),
            text.into(),
        )
        .unwrap()
    }

    #[test]
    fn a_prefab_needs_one_root_and_the_role() {
        let two = "( version: 1, role: Prefab, name: \"P\", entities: [ ( id: \"a\", name: \"A\", components: {} ), ( id: \"b\", name: \"B\", components: {} ) ] )";
        let p = problems("p.prefab.ron", "assets/p.prefab.ron", &kinds::PREFAB, two);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].code, "prefab/roots");
        let one = prism_scene::format::prefab_template("Crate");
        assert!(problems("c.prefab.ron", "c", &kinds::PREFAB, &one).is_empty());
        let level = "( version: 1, role: Level, name: \"P\", entities: [ ( id: \"a\", name: \"A\", components: {} ) ] )";
        assert_eq!(
            problems("p.prefab.ron", "p", &kinds::PREFAB, level)[0].code,
            "prefab/role"
        );
        let old = "( version: 1, role: Prefab, name: \"P\", entities: [ ( id: \"a\", name: \"A\", components: {} ) ] )";
        assert_eq!(
            problems("p.scene.ron", "p", &kinds::SCENE, old)[0].code,
            "prefab/extension"
        );
        assert!(problems("hall.scene.ron", "h", &kinds::SCENE, HALL).is_empty());
    }

    #[test]
    fn make_a_prefab_from_one_selected_entity_keeps_its_children_and_places_the_instance() {
        let scene = format::read(HALL).unwrap();
        let made = make_from_selection(&scene, &["lamp".into()], "Lamp").unwrap();
        assert_eq!(made.top, ["lamp"]);
        assert_eq!(made.at, Some([3.0, 1.0, 2.0]));
        let p = format::read(&made.text).unwrap();
        assert_eq!(p.role, Role::Prefab);
        assert_eq!(format::roots(&p), ["lamp"]);
        assert_eq!(p.entities.len(), 2);
        assert!(made.text.contains("(0.0, 0.0, 0.0)"), "{}", made.text);

        let mut d = doc(HALL);
        let id = replace_with_instance(
            &mut d,
            &made.top,
            "prefabs/lamp.prefab.ron",
            &made.name,
            made.parent.as_deref(),
            made.at,
        )
        .unwrap();
        let after = read(&d).unwrap();
        let ids: Vec<&str> = after.entities.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["floor", id.as_str(), "door"]);
        let inst = after.get(&id).unwrap().instance.as_ref().unwrap();
        assert_eq!(inst.of, "prefabs/lamp.prefab.ron");
        assert_eq!(inst.overrides(), 1);
        // one undo brings the level back
        assert!(d.undo());
        assert_eq!(d.text(), HALL);
    }

    #[test]
    fn several_selected_entities_get_a_new_root() {
        let scene = format::read(HALL).unwrap();
        let made = make_from_selection(&scene, &["floor".into(), "door".into()], "Room").unwrap();
        let p = format::read(&made.text).unwrap();
        assert_eq!(format::roots(&p), ["room"]);
        assert_eq!(p.entities.len(), 3);
        assert_eq!(p.get("floor").unwrap().parent.as_deref(), Some("room"));
        assert!(made.at.is_none());
    }

    #[test]
    fn a_selection_under_different_parents_is_refused() {
        let scene = format::read(HALL).unwrap();
        let err = make_from_selection(&scene, &["bulb".into(), "door".into()], "X").unwrap_err();
        assert!(err.to_string().contains("share"), "{err}");
    }
}
