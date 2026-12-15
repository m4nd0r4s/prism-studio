//! Scene operations: what the hierarchy and the Details do to a `.scene.ron` **document**.
//!
//! The document (its lossless text) is the truth; the scene data model ([`prism_scene::Scene`]) is
//! read from it ([`read`]) and every operation here is a few edits of that text through
//! [`Document`], so each one is **one undo step** (`Document::group`: all or nothing), one or a few
//! lines of the file, with the comments left alone. The same operations work in a unit test with
//! no window: the hierarchy UI only sends them.

use prism_doc::{Path as DocPath, Seg};
use prism_scene::format::{self, SceneError};
use prism_scene::sdm::same_type;
use prism_scene::{ComponentData, Scene, SceneEntity, Value};

use crate::document::{Document, DocumentError};
use crate::kind::kinds;

/// Why a scene operation did not happen.
#[derive(Debug, thiserror::Error)]
pub enum SceneOpError {
    /// The document is not a scene.
    #[error("{0} is not a scene")]
    NotAScene(String),
    /// The scene's text does not read as a scene.
    #[error(transparent)]
    Scene(#[from] SceneError),
    /// There is no entity with this id.
    #[error("there is no entity `{0}`")]
    NoEntity(String),
    /// The entity has no such component.
    #[error("`{entity}` has no {ty} component")]
    NoComponent {
        /// The entity.
        entity: String,
        /// The component's type.
        ty: String,
    },
    /// The entity already has the component.
    #[error("`{entity}` already has a {ty} component")]
    HasComponent {
        /// The entity.
        entity: String,
        /// The component's type.
        ty: String,
    },
    /// An entity cannot go under itself or under one of its own children.
    #[error("`{0}` cannot go under itself or its own children")]
    WouldCycle(String),
    /// The entity is not an instance (it has no `of:`), so it has no overrides.
    #[error("`{0}` is not an instance of a prefab")]
    NotAnInstance(String),
    /// What was asked cannot be done to an instance, and why.
    #[error("{0}")]
    Refused(String),
    /// An address that does not read.
    #[error(transparent)]
    Address(#[from] prism_scene::patch::AddressError),
    /// The document refused the edit.
    #[error(transparent)]
    Doc(#[from] DocumentError),
}

type Result<T> = std::result::Result<T, SceneOpError>;

/// Where an entity goes among the new parent's children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Where it is in the file (one line changes: its `parent`).
    Keep,
    /// After the other children of the parent.
    Last,
    /// Right before this sibling.
    Before(String),
}

/// Whether the document is a scene: a `.scene.ron`, a prefab (`.prefab.ron`, the same format with
/// one root entity) or a UI document (`.ui.ron`, a scene of UI nodes that the Hierarchy, Details and
/// every operation here treat the same way).
pub fn is_scene(doc: &Document) -> bool {
    doc.kind() == Some(&kinds::SCENE)
        || doc.kind() == Some(&kinds::PREFAB)
        || doc.kind() == Some(&kinds::UI)
}

/// Whether the document is a prefab (`.prefab.ron`): opening it enters Prefab mode.
pub fn is_prefab(doc: &Document) -> bool {
    doc.kind() == Some(&kinds::PREFAB)
}

/// Reads the scene from the document's text.
pub fn read(doc: &Document) -> Result<Scene> {
    if !is_scene(doc) {
        return Err(SceneOpError::NotAScene(doc.rel().to_string()));
    }
    Ok(format::read(doc.text())?)
}

pub(crate) fn entities() -> DocPath {
    DocPath::root().join(Seg::key("entities"))
}

pub(crate) fn entity_path(id: &str) -> DocPath {
    entities().join(Seg::id(id))
}

pub(crate) fn components_path(id: &str) -> DocPath {
    entity_path(id).join(Seg::key("components"))
}

pub(crate) fn entity_of<'a>(scene: &'a Scene, id: &str) -> Result<&'a SceneEntity> {
    scene
        .get(id)
        .ok_or_else(|| SceneOpError::NoEntity(id.to_string()))
}

/// The key a component has in the file (`ty` may be a short path for a full one).
pub(crate) fn component_key(e: &SceneEntity, ty: &str) -> Option<String> {
    e.components
        .iter()
        .find(|c| same_type(&c.ty, ty))
        .map(|c| c.ty.clone())
}

/// Adds an entity named `name` (at the end of the file's list, so last among its siblings) and
/// returns its id. One undo step.
pub fn create_entity(
    doc: &mut Document,
    name: &str,
    parent: Option<&str>,
    components: Vec<ComponentData>,
) -> Result<String> {
    let scene = read(doc)?;
    if let Some(p) = parent {
        entity_of(&scene, p)?;
    }
    let e = SceneEntity {
        id: scene.unique_id(name),
        name: name.to_string(),
        parent: parent.map(String::from),
        locked: false,
        components,
        instance: None,
    };
    let text = format::entity_text(&e, 8);
    doc.group(&format!("Create {name}"), |d| {
        d.push_item(&entities(), &text)
    })?;
    Ok(e.id)
}

/// Renames the entity (its display name; the id never changes, so overrides survive).
pub fn rename(doc: &mut Document, id: &str, name: &str) -> Result<()> {
    let scene = read(doc)?;
    entity_of(&scene, id)?;
    doc.set(
        &entity_path(id).join(Seg::key("name")),
        &prism_scene::value::quote(name),
    )?;
    Ok(())
}

/// Locks or unlocks the entity in the editor.
pub fn set_locked(doc: &mut Document, id: &str, locked: bool) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    if e.locked == locked {
        return Ok(());
    }
    let label = if locked { "Lock" } else { "Unlock" };
    doc.group(&format!("{label} {}", e.name), |d| {
        if locked {
            d.set_entry(&entity_path(id), "locked", "true")
        } else {
            d.remove(&entity_path(id).join(Seg::key("locked")))
        }
    })?;
    Ok(())
}

/// Hides or shows the entity: its `Visibility` component is `Hidden` or gone.
pub fn set_hidden(doc: &mut Document, id: &str, hidden: bool) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    if e.is_hidden() == hidden {
        return Ok(());
    }
    let label = if hidden { "Hide" } else { "Show" };
    let key = component_key(e, "Visibility");
    let has_components = doc.ron().is_some_and(|r| r.contains(&components_path(id)));
    doc.group(&format!("{label} {}", e.name), |d| match (hidden, key) {
        (true, Some(k)) => d.set(&components_path(id).join(Seg::key(k)), "Hidden"),
        (true, None) if has_components => d.set_entry(&components_path(id), "Visibility", "Hidden"),
        (true, None) => d.set_entry(&entity_path(id), "components", "{ \"Visibility\": Hidden }"),
        (false, Some(k)) => d.remove(&components_path(id).join(Seg::key(k))),
        (false, None) => Ok(()),
    })?;
    Ok(())
}

/// Enables or disables the entity: a `Disabled` component (Bevy's entity disabling; the spawner
/// applies it down the subtree). One undo step, *Disable Lamp* / *Enable Lamp*.
pub fn set_enabled(doc: &mut Document, id: &str, enabled: bool) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    if e.is_disabled() != enabled {
        return Ok(());
    }
    let label = format!("{} {}", if enabled { "Enable" } else { "Disable" }, e.name);
    if enabled {
        doc.group(&label, |d| remove_component(d, id, "Disabled"))
    } else {
        doc.group(&label, |d| add_component(d, id, "Disabled", &Value::Unit))
    }
}

/// Moves the entity under `parent` (`None`: to the root), at `place` among its new siblings.
/// Refuses a cycle. One undo step; with [`Place::Keep`] one line of the file changes.
pub fn reparent(doc: &mut Document, id: &str, parent: Option<&str>, place: Place) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    if let Some(p) = parent {
        entity_of(&scene, p)?;
        if scene.is_ancestor(id, p) {
            return Err(SceneOpError::WouldCycle(id.to_string()));
        }
    }
    let label = format!("Move {}", e.name);
    let same_parent = e.parent.as_deref() == parent;
    // Where in the file's list the entity ends up (an index among the entities without it).
    let target = match &place {
        Place::Keep => None,
        Place::Last => {
            let siblings: Vec<usize> = scene
                .entities
                .iter()
                .enumerate()
                .filter(|(_, s)| s.id != id && s.parent.as_deref() == parent)
                .map(|(i, _)| i)
                .collect();
            siblings.last().copied()
        }
        Place::Before(sib) => Some(
            scene
                .index_of(sib)
                .ok_or_else(|| SceneOpError::NoEntity(sib.clone()))?,
        ),
    };
    let me = scene.index_of(id).expect("checked");
    doc.group(&label, |d| {
        if !same_parent {
            match parent {
                Some(p) => {
                    d.set_entry(&entity_path(id), "parent", &prism_scene::value::quote(p))?
                }
                None => d.remove(&entity_path(id).join(Seg::key("parent")))?,
            }
        }
        if let Some(t) = target {
            // Indices among the list as it will be without the entity.
            let without = |i: usize| if i > me { i - 1 } else { i };
            let insert_at = match &place {
                Place::Before(_) => without(t),
                _ => without(t) + 1,
            };
            if insert_at != me {
                let text = d
                    .ron()
                    .and_then(|r| r.get(&entity_path(id)))
                    .map(str::to_string)
                    .unwrap_or_default();
                d.remove(&entity_path(id))?;
                d.insert_item(&entities(), insert_at, &text)?;
            }
        }
        Ok::<(), DocumentError>(())
    })?;
    Ok(())
}

/// Deletes the entities and everything under them. One undo step. Returns how many entities went.
pub fn delete(doc: &mut Document, ids: &[String]) -> Result<usize> {
    let scene = read(doc)?;
    let mut all: Vec<usize> = Vec::new();
    for id in ids {
        entity_of(&scene, id)?;
        for i in scene.subtree(id) {
            if !all.contains(&i) {
                all.push(i);
            }
        }
    }
    let label = match (ids.len(), all.len()) {
        (1, 1) => format!("Delete {}", scene.entities[all[0]].name),
        (1, n) => format!(
            "Delete {} and {} children",
            scene.entities[all[0]].name,
            n - 1
        ),
        (_, n) => format!("Delete {n} entities"),
    };
    let victims: Vec<String> = all.iter().map(|&i| scene.entities[i].id.clone()).collect();
    let segs: Vec<Seg> = victims.iter().map(Seg::id).collect();
    // One parse for all of them: a subtree of a thousand entities is one splice per entity, not a
    // thousand parses of the whole scene.
    doc.group(&label, |d| d.remove_many(&entities(), &segs, &label))?;
    Ok(all.len())
}

/// Copies the entity and its children (new ids, the name gets " copy") right after it, under the
/// same parent. Returns the id of the copy. The copy is written fresh, so a comment in the
/// original's text is not copied.
pub fn duplicate(doc: &mut Document, id: &str) -> Result<String> {
    duplicate_as(doc, id, None, None)
}

/// [`duplicate`] with a name for the copy (`None`: the name and " copy") and the id it should get
/// (`None`: made from the name; a taken one gets a number), so an array can number the ids as it
/// numbers the names.
pub fn duplicate_as(
    doc: &mut Document,
    id: &str,
    name: Option<&str>,
    new_id: Option<&str>,
) -> Result<String> {
    let scene = read(doc)?;
    let source = entity_of(&scene, id)?;
    let sub = scene.subtree(id);
    let mut taken = scene.clone();
    let mut map: Vec<(String, String)> = Vec::new();
    let mut clones: Vec<SceneEntity> = Vec::new();
    for &i in &sub {
        let e = &scene.entities[i];
        let name = if i == sub[0] {
            name.map_or_else(|| format!("{} copy", e.name), String::from)
        } else {
            e.name.clone()
        };
        let new_id = taken.unique_id(match (i == sub[0], new_id) {
            (true, Some(hint)) => hint,
            _ => &name,
        });
        taken.entities.push(SceneEntity {
            id: new_id.clone(),
            ..e.clone()
        });
        map.push((e.id.clone(), new_id.clone()));
        let mut c = e.clone();
        c.id = new_id;
        c.name = name;
        if i != sub[0] {
            c.parent = c
                .parent
                .as_ref()
                .and_then(|p| map.iter().find(|(old, _)| old == p).map(|(_, n)| n.clone()));
        }
        clones.push(c);
    }
    let at = scene.index_of(id).expect("checked") + 1;
    let label = format!("Duplicate {}", source.name);
    let root_id = clones[0].id.clone();
    doc.group(&label, |d| {
        for (n, c) in clones.iter().enumerate() {
            d.insert_item(&entities(), at + n, &format::entity_text(c, 8))?;
        }
        Ok::<(), DocumentError>(())
    })?;
    Ok(root_id)
}

/// **Unpack**: replaces the instance entity `id` by plain entities, its resolved content
/// (`resolved` is the flat scene, where the instance is already expanded: the root keeps `id`, what
/// is inside has the dotted ids `id.crystal`) written into the scene at the instance's place, the
/// overrides baked in and `of:` gone. Ids that the scene already uses get a number. Returns the
/// ids written, the root first. One undo step called `Unpack <name>`.
pub fn unpack(doc: &mut Document, id: &str, resolved: &Scene) -> Result<Vec<String>> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    if e.instance.is_none() {
        return Err(SceneOpError::Refused(format!(
            "{} is not a prefab instance",
            e.name
        )));
    }
    let prefix = format!("{id}.");
    let content: Vec<&SceneEntity> = resolved
        .entities
        .iter()
        .filter(|r| r.id == id || r.id.starts_with(&prefix))
        .collect();
    if content.is_empty() {
        return Err(SceneOpError::Refused(
            "the prefab did not resolve (is it missing?), so there is nothing to unpack".into(),
        ));
    }
    // The ids the rest of the scene uses.
    let mut taken = scene.clone();
    taken.entities.retain(|x| x.id != id);
    let mut map: Vec<(String, String)> = Vec::new();
    let mut made: Vec<SceneEntity> = Vec::new();
    for r in &content {
        let new_id = if taken.get(&r.id).is_none() {
            r.id.clone()
        } else {
            taken.unique_id(&r.id)
        };
        let mut c = (*r).clone();
        c.id = new_id.clone();
        c.instance = None;
        taken.entities.push(c.clone());
        map.push((r.id.clone(), new_id));
        made.push(c);
    }
    let root_new = map[0].1.clone();
    for c in &mut made {
        if c.id == root_new {
            c.parent = e.parent.clone();
        } else {
            c.parent = c
                .parent
                .as_ref()
                .and_then(|p| map.iter().find(|(old, _)| old == p).map(|(_, n)| n.clone()))
                .or_else(|| Some(root_new.clone()));
        }
    }
    let at = scene.index_of(id).expect("checked");
    let label = format!("Unpack {}", e.name);
    let ids: Vec<String> = made.iter().map(|m| m.id.clone()).collect();
    doc.group(&label, |d| {
        d.remove_many(&entities(), &[Seg::id(id)], &label)?;
        for (n, c) in made.iter().enumerate() {
            d.insert_item(&entities(), at + n, &format::entity_text(c, 8))?;
        }
        Ok::<(), DocumentError>(())
    })?;
    Ok(ids)
}

/// Adds a component with `value` (`Value::Unit`: all defaults) to the entity.
pub fn add_component(doc: &mut Document, id: &str, ty: &str, value: &Value) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    if component_key(e, ty).is_some() {
        return Err(SceneOpError::HasComponent {
            entity: id.to_string(),
            ty: ty.to_string(),
        });
    }
    let has_map = doc.ron().is_some_and(|r| r.contains(&components_path(id)));
    let text = value.to_ron_pretty(14, 100);
    let label = format!("Add {} to {}", short(ty), e.name);
    doc.group(&label, |d| {
        if has_map {
            d.set_entry(&components_path(id), ty, &text)
        } else {
            d.set_entry(
                &entity_path(id),
                "components",
                &format!("{{ {}: {text} }}", prism_scene::value::quote(ty)),
            )
        }
    })?;
    Ok(())
}

/// Removes a component from the entity.
pub fn remove_component(doc: &mut Document, id: &str, ty: &str) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    let Some(key) = component_key(e, ty) else {
        return Err(SceneOpError::NoComponent {
            entity: id.to_string(),
            ty: ty.to_string(),
        });
    };
    let label = format!("Remove {} from {}", short(ty), e.name);
    doc.group(&label, |d| {
        d.remove(&components_path(id).join(Seg::key(key)))
    })?;
    Ok(())
}

/// Sets one field of a component: `path` is the struct fields down to it, `value` what it becomes.
/// A field the file does not mention yet is added (sparse: only what differs is written), with any
/// struct around it that is missing. `gesture` is `Some(is_final)` while a control is being dragged:
/// the whole drag is one undo step.
pub fn set_field(
    doc: &mut Document,
    id: &str,
    ty: &str,
    path: &[String],
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let scene = read(doc)?;
    let e = entity_of(&scene, id)?;
    let Some(key) = component_key(e, ty) else {
        return Err(SceneOpError::NoComponent {
            entity: id.to_string(),
            ty: ty.to_string(),
        });
    };
    let comp = components_path(id).join(Seg::key(key));
    if path.is_empty() {
        doc.set(&comp, &value.to_ron())?;
        return Ok(());
    }
    set_nested(
        doc,
        &comp,
        e.component(ty).map(|c| &c.value),
        path,
        value,
        gesture,
    )
}

/// Sets the field `path` inside the struct at `root` in the document (`root_value` is what the
/// document holds there now, if anything: asking the document is a parse of the whole text). Adds
/// the field, and any struct around it that is missing; one line changes.
pub(crate) fn set_nested(
    doc: &mut Document,
    root: &DocPath,
    root_value: Option<&Value>,
    path: &[String],
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let comp = root.clone();
    // The deepest path that exists in the file, from the value already read.
    let comp_value = root_value;
    let mut existing = comp.clone();
    let mut depth = 0;
    for n in 0..path.len() {
        let has = comp_value.is_some_and(|v| v.at(&path[..=n]).is_some());
        if !has {
            break;
        }
        existing = existing.join(Seg::key(&path[n]));
        depth += 1;
    }
    if depth == path.len() {
        match gesture {
            Some(is_final) => doc.set_gesture(&existing, &value.to_ron(), is_final)?,
            None => doc.set(&existing, &value.to_ron())?,
        }
        return Ok(());
    }
    // Wrap what is missing: `a: (b: (c: value))`.
    let rest = &path[depth..];
    let mut v = value.clone();
    for f in rest[1..].iter().rev() {
        v = Value::Struct(None, vec![(f.clone(), v)]);
    }
    let container_is_unit = match comp_value.and_then(|v| v.at(&path[..depth])) {
        Some(v) => *v == Value::Unit,
        None => false,
    };
    if container_is_unit {
        // `()` means "all defaults": it becomes the struct that sets this field.
        let whole = Value::Struct(None, vec![(rest[0].clone(), v)]);
        match gesture {
            Some(is_final) => doc.set_gesture(&existing, &whole.to_ron(), is_final)?,
            None => doc.set(&existing, &whole.to_ron())?,
        }
    } else {
        match gesture {
            Some(is_final) => {
                let full = path.iter().fold(comp.clone(), |p, f| p.join(Seg::key(f)));
                doc.set_entry_gesture(&existing, &rest[0], &v.to_ron(), &full, is_final)?
            }
            None => doc.set_entry(&existing, &rest[0], &v.to_ron())?,
        }
    }
    Ok(())
}

/// The new transform fields of one entity (what a gizmo drag commits). `None` leaves a field
/// alone: the file stays sparse, so a translate writes only `translation`.
#[derive(Clone, Debug, PartialEq)]
pub struct TransformEdit {
    /// The entity.
    pub id: String,
    /// The new local translation.
    pub translation: Option<[f32; 3]>,
    /// The new local rotation as Euler angles, radians, `XYZ` order (how the file writes one).
    pub rotation: Option<[f32; 3]>,
    /// The new local scale.
    pub scale: Option<[f32; 3]>,
}

/// Rounds a float for the file: a gizmo's maths leaves digits no one wants to read (`0.1f32` is
/// `0.10000000149011612` as a double), and a negative zero is just zero.
fn tidy(x: f32, places: i32) -> f64 {
    let k = 10f64.powi(places);
    let r = (f64::from(x) * k).round() / k;
    if r == 0.0 { 0.0 } else { r }
}

fn vec3_items(v: [f32; 3], places: i32) -> Vec<Value> {
    v.iter().map(|x| Value::Float(tidy(*x, places))).collect()
}

/// Sets the transform of several entities as **one undo step** called `label` (a gizmo drag that
/// moves a selection, committed on release). An entity with no `Transform` component gets one.
/// Nothing in here opens a group of its own, so the step is one whatever the number of entities.
pub fn set_transforms(doc: &mut Document, label: &str, edits: &[TransformEdit]) -> Result<()> {
    use crate::instance::{Target, set_override, target_of};
    doc.group(label, |d| {
        for e in edits {
            // Read again per entity: the text moved under the one before.
            let scene = read(d)?;
            let fields = [
                (
                    "translation",
                    e.translation.map(|v| Value::Tuple(None, vec3_items(v, 4))),
                ),
                (
                    "rotation",
                    e.rotation
                        .map(|v| Value::Tuple(Some("Euler".into()), vec3_items(v, 6))),
                ),
                (
                    "scale",
                    e.scale.map(|v| Value::Tuple(None, vec3_items(v, 4))),
                ),
            ];
            // An instance, or an entity inside one, is moved by an override (`at:` for the root).
            let target = target_of(&scene, &e.id);
            let plain = matches!(&target, Target::Entity(id)
                if scene.get(id).is_some_and(|x| x.instance.is_none()));
            if !plain {
                for (field, value) in fields {
                    if let Some(value) = value {
                        set_override(d, &target, "Transform", &[field.to_string()], &value, None)?;
                    }
                }
                continue;
            }
            let ent = entity_of(&scene, &e.id)?;
            if component_key(ent, "Transform").is_none() {
                let comps = components_path(&e.id);
                if d.ron().is_some_and(|r| r.contains(&comps)) {
                    d.set_entry(&comps, "Transform", "()")?;
                } else {
                    d.set_entry(&entity_path(&e.id), "components", "{ \"Transform\": () }")?;
                }
            }
            for (field, value) in fields {
                if let Some(value) = value {
                    set_field(d, &e.id, "Transform", &[field.to_string()], &value, None)?;
                }
            }
        }
        Ok(())
    })
}

pub(crate) fn short(ty: &str) -> &str {
    ty.rsplit("::").next().unwrap_or(ty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_doc::diff_lines;

    const SCENE: &str = r#"// the hall
(
    version: 1,
    role: Level,
    name: "Hall",
    entities: [
        // the light
        ( id: "sun", name: "Sun",
          components: {
              "DirectionalLight": ( illuminance: 11000.0 ), // bright
              "Transform": ( translation: (1.0, 2.0, 3.0) ),
          } ),
        ( id: "a", name: "A" ),
        ( id: "b", name: "B", parent: "a" ),
        ( id: "c", name: "C", parent: "b", components: { "Visibility": Visible } ),
        ( id: "d", name: "D", components: {} ),
    ],
)
"#;

    fn doc(text: &str) -> Document {
        Document::new("assets/s.scene.ron".into(), Some(kinds::SCENE), text.into()).unwrap()
    }

    fn ids(d: &Document) -> Vec<String> {
        read(d)
            .unwrap()
            .entities
            .iter()
            .map(|e| e.id.clone())
            .collect()
    }

    fn parents(d: &Document) -> Vec<(String, Option<String>)> {
        read(d)
            .unwrap()
            .entities
            .iter()
            .map(|e| (e.id.clone(), e.parent.clone()))
            .collect()
    }

    #[test]
    fn rename_is_one_line_and_the_id_stays() {
        let mut d = doc(SCENE);
        rename(&mut d, "a", "Alpha \"1\"").unwrap();
        let s = read(&d).unwrap();
        assert_eq!(s.get("a").unwrap().name, "Alpha \"1\"");
        assert_eq!(diff_lines(SCENE, d.text()), (1, 1));
        assert!(d.text().contains("// the light"));
        assert!(d.undo());
        assert_eq!(d.text(), SCENE);
        assert!(matches!(
            rename(&mut d, "zzz", "x"),
            Err(SceneOpError::NoEntity(_))
        ));
    }

    #[test]
    fn create_adds_a_line_and_picks_a_unique_id() {
        let mut d = doc(SCENE);
        let id = create_entity(&mut d, "A", None, vec![]).unwrap();
        assert_eq!(id, "a_2");
        let child = create_entity(
            &mut d,
            "Lamp",
            Some("sun"),
            vec![ComponentData {
                ty: "Transform".into(),
                value: Value::Struct(
                    None,
                    vec![(
                        "translation".into(),
                        Value::Tuple(
                            None,
                            vec![Value::Float(0.0), Value::Float(1.0), Value::Float(0.0)],
                        ),
                    )],
                ),
            }],
        )
        .unwrap();
        let s = read(&d).unwrap();
        assert_eq!(s.get(&child).unwrap().parent.as_deref(), Some("sun"));
        assert_eq!(s.get(&child).unwrap().components.len(), 1);
        assert_eq!(s.entities.len(), 7);
        // Two steps, each undoes alone.
        assert!(d.undo() && d.undo());
        assert_eq!(d.text(), SCENE);
        assert!(matches!(
            create_entity(&mut d, "X", Some("nope"), vec![]),
            Err(SceneOpError::NoEntity(_))
        ));
    }

    #[test]
    fn create_in_the_empty_template_and_in_one_with_no_entities_key() {
        let mut d = doc(&format::template(prism_scene::Role::Level, "New"));
        let id = create_entity(&mut d, "First", None, vec![]).unwrap();
        assert_eq!(id, "first");
        assert_eq!(read(&d).unwrap().entities.len(), 1);
        create_entity(&mut d, "Second", Some("first"), vec![]).unwrap();
        assert_eq!(
            read(&d).unwrap().entities[1].parent.as_deref(),
            Some("first")
        );
    }

    #[test]
    fn reparent_keep_is_one_line_and_refuses_cycles() {
        let mut d = doc(SCENE);
        reparent(&mut d, "d", Some("c"), Place::Keep).unwrap();
        assert_eq!(
            parents(&d).last().unwrap(),
            &("d".to_string(), Some("c".to_string()))
        );
        assert_eq!(diff_lines(SCENE, d.text()), (1, 1));
        reparent(&mut d, "d", None, Place::Keep).unwrap();
        assert_eq!(read(&d).unwrap().get("d").unwrap().parent, None);
        // `a` under its own grandchild is a cycle.
        assert!(matches!(
            reparent(&mut d, "a", Some("c"), Place::Keep),
            Err(SceneOpError::WouldCycle(_))
        ));
        assert!(matches!(
            reparent(&mut d, "a", Some("a"), Place::Keep),
            Err(SceneOpError::WouldCycle(_))
        ));
        while d.undo() {}
        assert_eq!(d.text(), SCENE);
    }

    #[test]
    fn reparent_with_a_place_moves_the_text_in_one_undo_step() {
        let mut d = doc(SCENE);
        let before = d.text().to_string();
        // `d` becomes the first child of `a`: before `b`.
        reparent(&mut d, "d", Some("a"), Place::Before("b".into())).unwrap();
        assert_eq!(ids(&d), ["sun", "a", "d", "b", "c"]);
        assert_eq!(
            read(&d).unwrap().get("d").unwrap().parent.as_deref(),
            Some("a")
        );
        // Last child of `sun`: after its (no) children: stays put but gets the parent.
        reparent(&mut d, "b", Some("sun"), Place::Last).unwrap();
        assert_eq!(
            read(&d).unwrap().get("b").unwrap().parent.as_deref(),
            Some("sun")
        );
        assert!(d.undo() && d.undo());
        assert_eq!(d.text(), before);
        assert!(d.redo());
        assert_eq!(ids(&d), ["sun", "a", "d", "b", "c"]);
        // The text of an entity with a comment survives a move.
        let mut d = doc(SCENE);
        reparent(&mut d, "sun", None, Place::Before("d".into())).unwrap();
        assert_eq!(ids(&d), ["a", "b", "c", "sun", "d"]);
        assert!(d.text().contains("// bright"));
    }

    #[test]
    fn delete_takes_the_children_and_undoes_as_one() {
        let mut d = doc(SCENE);
        let n = delete(&mut d, &["a".to_string()]).unwrap();
        assert_eq!(n, 3);
        assert_eq!(ids(&d), ["sun", "d"]);
        assert_eq!(d.undo_label(), Some("Delete A and 2 children"));
        assert!(d.undo());
        assert_eq!(d.text(), SCENE);
        assert!(d.redo());
        assert_eq!(ids(&d), ["sun", "d"]);
    }

    #[test]
    fn duplicate_copies_the_subtree_with_new_ids() {
        let mut d = doc(SCENE);
        let copy = duplicate(&mut d, "a").unwrap();
        assert_eq!(copy, "a_copy");
        let s = read(&d).unwrap();
        assert_eq!(s.entities.len(), 8);
        let names: Vec<_> = s.entities.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Sun", "A", "A copy", "B", "C", "B", "C", "D"]);
        // The copy's children point at the copy, not the original.
        let b_copy = s
            .entities
            .iter()
            .find(|e| e.name == "B" && e.id != "b")
            .unwrap();
        assert_eq!(b_copy.parent.as_deref(), Some("a_copy"));
        let c_copy = s
            .entities
            .iter()
            .find(|e| e.name == "C" && e.id != "c")
            .unwrap();
        assert_eq!(c_copy.parent.as_deref(), Some(b_copy.id.as_str()));
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert!(d.undo());
        assert_eq!(d.text(), SCENE);
    }

    #[test]
    fn components_add_remove_and_set_fields_sparsely() {
        let mut d = doc(SCENE);
        // A field that exists: one line.
        set_field(
            &mut d,
            "sun",
            "DirectionalLight",
            &["illuminance".into()],
            &Value::Float(5000.0),
            None,
        )
        .unwrap();
        assert_eq!(diff_lines(SCENE, d.text()), (1, 1));
        assert!(d.text().contains("// bright"));
        // A field the file does not set yet: a new entry in the struct.
        set_field(
            &mut d,
            "sun",
            "DirectionalLight",
            &["shadows".into()],
            &Value::Bool(true),
            None,
        )
        .unwrap();
        assert!(d.text().contains("shadows: true"));
        // Nested and missing: wrapped.
        set_field(
            &mut d,
            "sun",
            "DirectionalLight",
            &["cascade".into(), "far".into()],
            &Value::Float(9.0),
            None,
        )
        .unwrap();
        assert_eq!(
            read(&d)
                .unwrap()
                .get("sun")
                .unwrap()
                .component("DirectionalLight")
                .unwrap()
                .value
                .at(&["cascade", "far"]),
            Some(&Value::Float(9.0))
        );
        // A component that is `()`: becomes a struct.
        add_component(&mut d, "a", "bevy_light::PointLight", &Value::Unit).unwrap();
        assert!(matches!(
            add_component(&mut d, "a", "PointLight", &Value::Unit),
            Err(SceneOpError::HasComponent { .. })
        ));
        set_field(
            &mut d,
            "a",
            "PointLight",
            &["intensity".into()],
            &Value::Float(800.0),
            None,
        )
        .unwrap();
        let s = read(&d).unwrap();
        assert_eq!(
            s.get("a")
                .unwrap()
                .component("PointLight")
                .unwrap()
                .value
                .field("intensity"),
            Some(&Value::Float(800.0))
        );
        // On an entity with no `components` key at all.
        add_component(&mut d, "b", "Name", &Value::str("bee")).unwrap();
        assert_eq!(
            read(&d).unwrap().get("b").unwrap().components[0].value,
            Value::str("bee")
        );
        remove_component(&mut d, "a", "PointLight").unwrap();
        assert!(read(&d).unwrap().get("a").unwrap().components.is_empty());
        assert!(matches!(
            remove_component(&mut d, "a", "PointLight"),
            Err(SceneOpError::NoComponent { .. })
        ));
        // Every one of these is a step; undoing them all restores the file.
        while d.undo() {}
        assert_eq!(d.text(), SCENE);
    }

    #[test]
    fn unpack_writes_the_resolved_content_in_place_of_the_instance() {
        let mut d = doc(r#"(
    version: 1,
    role: Level,
    name: "U",
    entities: [
        ( id: "a", name: "A" ),
        ( id: "ped", name: "Pedestal", parent: "a", of: "prefabs/ped.prefab.ron" ),
        ( id: "kid", name: "Kid", parent: "ped" ),
    ],
)
"#);
        let before = d.text().to_string();
        let mut resolved = read(&d).unwrap();
        for e in &mut resolved.entities {
            if e.id == "ped" {
                e.instance = None;
            }
        }
        let mk = |id: &str, parent: &str| SceneEntity {
            id: id.into(),
            name: id.into(),
            parent: Some(parent.into()),
            locked: false,
            components: vec![],
            instance: None,
        };
        resolved.entities.push(mk("ped.crystal", "ped"));
        resolved
            .entities
            .push(mk("ped.crystal.lens", "ped.crystal"));
        let ids = unpack(&mut d, "ped", &resolved).unwrap();
        assert_eq!(ids, ["ped", "ped.crystal", "ped.crystal.lens"]);
        let s = read(&d).unwrap();
        assert!(s.get("ped").unwrap().instance.is_none(), "of: is gone");
        assert_eq!(s.get("ped").unwrap().parent.as_deref(), Some("a"));
        assert_eq!(
            s.get("ped.crystal.lens").unwrap().parent.as_deref(),
            Some("ped.crystal")
        );
        assert_eq!(s.get("kid").unwrap().parent.as_deref(), Some("ped"));
        assert_eq!(
            s.entities.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["a", "ped", "ped.crystal", "ped.crystal.lens", "kid"],
            "in the instance's place"
        );
        assert!(d.undo(), "one step");
        assert_eq!(d.text(), before);
        assert!(matches!(
            unpack(&mut d, "a", &resolved),
            Err(SceneOpError::Refused(_))
        ));
    }

    #[test]
    fn a_drag_on_a_new_field_is_one_step() {
        let mut d = doc(SCENE);
        let path = ["cascade".to_string(), "far".to_string()];
        for (i, v) in [1.0, 2.0, 3.0, 4.0].iter().enumerate() {
            set_field(
                &mut d,
                "sun",
                "DirectionalLight",
                &path,
                &Value::Float(*v),
                Some(i == 3),
            )
            .unwrap();
        }
        assert_eq!(
            read(&d)
                .unwrap()
                .get("sun")
                .unwrap()
                .component("DirectionalLight")
                .unwrap()
                .value
                .at(&["cascade", "far"]),
            Some(&Value::Float(4.0))
        );
        assert!(d.undo());
        assert_eq!(
            d.text(),
            SCENE,
            "the whole drag, including the field's creation, is one step"
        );
    }

    #[test]
    fn a_gizmo_commit_of_many_entities_is_one_undo_step_and_one_line_each() {
        let mut d = doc(SCENE);
        let before = d.text().to_string();
        let edits = vec![
            TransformEdit {
                id: "sun".into(),
                translation: Some([1.5, 2.0, 3.0]),
                rotation: None,
                scale: None,
            },
            // `a` has no Transform at all, `d` has an empty component map.
            TransformEdit {
                id: "a".into(),
                translation: Some([0.1, 0.0, -0.0]),
                rotation: Some([0.0, 1.5707964, 0.0]),
                scale: Some([2.0, 2.0, 2.0]),
            },
            TransformEdit {
                id: "d".into(),
                translation: Some([4.0, 5.0, 6.0]),
                rotation: None,
                scale: None,
            },
        ];
        set_transforms(&mut d, "Move 3 entities", &edits).unwrap();
        let s = read(&d).unwrap();
        let t = |id: &str| {
            s.get(id)
                .unwrap()
                .component("Transform")
                .unwrap()
                .value
                .to_ron()
        };
        assert_eq!(t("sun"), "(translation: (1.5, 2.0, 3.0))");
        assert!(
            t("a").contains("translation: (0.1, 0.0, 0.0)"),
            "{}",
            t("a")
        );
        assert!(
            t("a").contains("rotation: Euler(0.0, 1.570796, 0.0)"),
            "{}",
            t("a")
        );
        assert!(t("a").contains("scale: (2.0, 2.0, 2.0)"));
        assert_eq!(t("d"), "(translation: (4.0, 5.0, 6.0))");
        // The comment of the light survived, and the whole thing is one step.
        assert!(d.text().contains("// bright"));
        assert_eq!(d.undo_label(), Some("Move 3 entities"));
        d.undo();
        assert_eq!(d.text(), before);
        assert!(!d.can_undo());
    }

    #[test]
    fn lock_and_visibility() {
        let mut d = doc(SCENE);
        set_locked(&mut d, "a", true).unwrap();
        assert!(read(&d).unwrap().get("a").unwrap().locked);
        set_locked(&mut d, "a", false).unwrap();
        assert!(!read(&d).unwrap().get("a").unwrap().locked);
        // Hide an entity with no components key, one with a Visibility, one with an empty map.
        for id in ["a", "c", "d"] {
            set_hidden(&mut d, id, true).unwrap();
            assert!(read(&d).unwrap().get(id).unwrap().is_hidden(), "{id}");
        }
        set_hidden(&mut d, "c", false).unwrap();
        assert!(!read(&d).unwrap().get("c").unwrap().is_hidden());
        while d.undo() {}
        assert_eq!(d.text(), SCENE);
    }

    #[test]
    fn enable_is_one_step_and_groups_nest() {
        let mut d = doc(SCENE);
        set_enabled(&mut d, "a", false).unwrap();
        assert!(read(&d).unwrap().get("a").unwrap().is_disabled());
        set_enabled(&mut d, "a", true).unwrap();
        assert!(!read(&d).unwrap().get("a").unwrap().is_disabled());
        set_enabled(&mut d, "a", false).unwrap();
        set_enabled(&mut d, "c", false).unwrap();
        // a batch of two is one step
        let mut d2 = doc(SCENE);
        d2.group("Both", |d| {
            set_enabled(d, "a", false)?;
            set_enabled(d, "c", false)
        })
        .unwrap();
        assert!(read(&d2).unwrap().get("c").unwrap().is_disabled());
        assert!(d2.undo());
        assert_eq!(d2.text(), SCENE);
        assert!(!d2.can_undo());
    }

    #[test]
    fn a_failed_group_leaves_the_text_and_the_stack_alone() {
        let mut d = doc(SCENE);
        // `delete` of two ids where the second is missing fails before any edit; force a failure
        // inside a group instead.
        let r = d.group("Bad", |d| {
            d.set(&entity_path("a").join(Seg::key("name")), "\"x\"")?;
            d.set(&entity_path("zzz").join(Seg::key("name")), "\"y\"")
        });
        assert!(r.is_err());
        assert_eq!(d.text(), SCENE);
        assert!(!d.can_undo());
    }

    #[test]
    fn a_non_scene_document_is_refused() {
        let d = Document::new("a.mat.ron".into(), Some(kinds::MATERIAL), "()".into()).unwrap();
        assert!(matches!(read(&d), Err(SceneOpError::NotAScene(_))));
    }
}
