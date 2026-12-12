//! Instances, variants and Apply (session S8): what the Hierarchy and Details do to a scene
//! document when the entity is an instance of a prefab, or is inside one.
//!
//! An instance is an entity with `of:` and a patch: `at:` (the root's placement), `overrides:` (one
//! line per address), `added:` and `removed:` (proposal §1.4, §1.5). **Every write here is one
//! line of the file** (an override is one line of `overrides`, a revert removes that line), and
//! every operation is one undo step ([`Document::group`]). A variant is the same patch at the top
//! of a scene that has a `base:`, so the same functions serve both: [`Site`] is where the patch
//! lives.
//!
//! **Apply to prefab** moves an override one link down the chain (from the instance into a variant
//! or into the prefab): a line leaves one file and a value is written in another, as **one
//! undoable group across both files** ([`Documents::linked_group`]).
//!
//! What this module does not know is the type registry: it moves [`Value`]s by address.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use prism_doc::{Path as DocPath, Seg};
use prism_scene::format;
use prism_scene::patch::{Address, Patch, ROOT, set_at};
use prism_scene::resolve::{SceneLoader, chain_of, would_cycle};
use prism_scene::{ComponentData, Instance, Scene, SceneEntity, Value};

use crate::document::{Document, DocumentError, Documents};
use crate::scene::{
    SceneOpError, add_component, entities, entity_of, entity_path, read, set_field, set_nested,
};

type Result<T> = std::result::Result<T, SceneOpError>;

/// What an id of the (resolved) scene points at, in terms of the document being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// An entity of the document's own list: a plain entity, or the root of an instance.
    Entity(String),
    /// Inside an instance (`host` is its entity) or, with no host, inside the base chain of a
    /// variant. `path` is the entity's address from the instance's root: `["crystal", "lens"]`.
    Inside {
        /// The instance entity of the document.
        host: Option<String>,
        /// Where, from the root.
        path: Vec<String>,
    },
}

/// Which target a resolved id is in the document `scene` (read from the document, not resolved).
pub fn target_of(scene: &Scene, id: &str) -> Target {
    if scene.get(id).is_some() {
        return Target::Entity(id.to_string());
    }
    let first = id.split('.').next().unwrap_or(id);
    if let Some(e) = scene.get(first)
        && e.instance.is_some()
    {
        let path: Vec<String> = id.split('.').skip(1).map(String::from).collect();
        return Target::Inside {
            host: Some(first.to_string()),
            path,
        };
    }
    if scene.base.is_some() {
        return Target::Inside {
            host: None,
            path: id.split('.').map(String::from).collect(),
        };
    }
    Target::Entity(id.to_string())
}

/// Where the patch of a target is in the document.
pub struct Site<'a> {
    /// The path of the struct that holds `at`, `overrides`, `added` and `removed`: the instance
    /// entity, or the document's root for a variant.
    pub container: DocPath,
    /// What it holds.
    pub patch: &'a Patch,
    /// The container is an instance entity (it can have `at`).
    pub in_entity: bool,
    /// The address of the target's entity inside that patch's space (`["root"]` for the
    /// instance's own root).
    pub entity: Vec<String>,
}

/// Finds the patch of `target` in the scene.
pub fn site<'a>(scene: &'a Scene, target: &Target) -> Result<Site<'a>> {
    match target {
        Target::Entity(id) => {
            let e = entity_of(scene, id)?;
            let inst = e
                .instance
                .as_ref()
                .ok_or_else(|| SceneOpError::NotAnInstance(id.clone()))?;
            Ok(Site {
                container: entity_path(id),
                patch: &inst.patch,
                in_entity: true,
                entity: vec![ROOT.to_string()],
            })
        }
        Target::Inside {
            host: Some(h),
            path,
        } => {
            let e = entity_of(scene, h)?;
            let inst = e
                .instance
                .as_ref()
                .ok_or_else(|| SceneOpError::NotAnInstance(h.clone()))?;
            Ok(Site {
                container: entity_path(h),
                patch: &inst.patch,
                in_entity: true,
                entity: path.clone(),
            })
        }
        Target::Inside { host: None, path } => {
            if scene.base.is_none() {
                return Err(SceneOpError::Refused(
                    "this scene is not a variant: it has no base".into(),
                ));
            }
            Ok(Site {
                container: DocPath::root(),
                patch: &scene.patch,
                in_entity: false,
                entity: path.clone(),
            })
        }
    }
}

fn overrides_path(site: &Site) -> DocPath {
    site.container.join(Seg::key("overrides"))
}

fn has_field(doc: &Document, path: &DocPath) -> bool {
    doc.ron().is_some_and(|r| r.contains(path))
}

/// The placement fields an instance has (`at:`) as a struct.
fn at_value(patch: &Patch) -> Option<Value> {
    let fields: Vec<(String, Value)> = patch
        .sets
        .iter()
        .filter(|(a, _)| a.is_placement())
        .filter_map(|(a, v)| Some((a.field_path().first()?.clone(), v.clone())))
        .collect();
    (!fields.is_empty()).then_some(Value::Struct(None, fields))
}

fn short_name(ty: &str) -> &str {
    ty.rsplit("::").next().unwrap_or(ty)
}

// ---- writing an override -------------------------------------------------------------------

/// Writes one override: the field `field` of the component `comp` of `target` is `value`. One
/// line of the file changes (a new line of `overrides`, or the value of an existing one; the
/// root's `Transform` goes to `at:`). `gesture` is `Some(is_final)` while a control is dragged:
/// the whole drag is one undo step.
pub fn set_override(
    doc: &mut Document,
    target: &Target,
    comp: &str,
    field: &[String],
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let scene = read(doc)?;
    let site = site(&scene, target)?;
    let addr = Address::field(&site.entity, comp, field);
    write_set(doc, &site, &addr, value, gesture)
}

/// Writes the override of an exposed parameter (`$name`) of an instance (or of a variant).
pub fn set_param(
    doc: &mut Document,
    target: &Target,
    name: &str,
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let scene = read(doc)?;
    let site = site(&scene, target)?;
    write_set(
        doc,
        &site,
        &Address::Param(name.to_string()),
        value,
        gesture,
    )
}

fn write_set(
    doc: &mut Document,
    site: &Site,
    addr: &Address,
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    // The root's placement is `at:`.
    if site.in_entity && addr.is_placement() {
        let field = addr.field_path();
        if field.is_empty() {
            return Err(SceneOpError::Refused(
                "the placement is set by its fields".into(),
            ));
        }
        let at_path = site.container.join(Seg::key("at"));
        match at_value(site.patch) {
            Some(existing) => {
                set_nested(doc, &at_path, Some(&existing), field, value, gesture)?;
            }
            None => {
                let mut v = value.clone();
                for f in field[1..].iter().rev() {
                    v = Value::Struct(None, vec![(f.clone(), v)]);
                }
                let whole = Value::Struct(None, vec![(field[0].clone(), v)]);
                if has_field(doc, &at_path) {
                    doc.set(&at_path, &whole.to_ron())?;
                } else {
                    match gesture {
                        Some(is_final) => {
                            // The key of the drag is the value being dragged, as later ticks see it.
                            let full = field
                                .iter()
                                .fold(at_path.clone(), |p, f| p.join(Seg::key(f)));
                            doc.set_entry_tidy_gesture(
                                &site.container,
                                "at",
                                &whole.to_ron(),
                                None,
                                &full,
                                is_final,
                            )?
                        }
                        None => doc.set_entry_tidy(&site.container, "at", &whole.to_ron(), None)?,
                    }
                }
            }
        }
        return Ok(());
    }
    let map = overrides_path(site);
    // A value that is part of a whole-component (or shallower) override already in the file goes
    // inside that one: a second line for the same place would shadow it.
    if let Some((a, v)) = site
        .patch
        .sets
        .iter()
        .rev()
        .find(|(a, _)| !a.is_placement() && !a.same_place(addr) && addr.is_within(a))
    {
        let rest = &addr.field_path()[a.field_path().len()..];
        let mut nv = v.clone();
        set_at(&mut nv, rest, value.clone()).map_err(|e| SceneOpError::Refused(e.0))?;
        let path = map.join(Seg::key(a.to_string()));
        match gesture {
            Some(is_final) => doc.set_gesture(&path, &nv.to_ron(), is_final)?,
            None => doc.set(&path, &nv.to_ron())?,
        }
        return Ok(());
    }
    let existing = site
        .patch
        .sets
        .iter()
        .rev()
        .find(|(a, _)| a.same_place(addr))
        .map(|(a, _)| a.to_string());
    let key = existing.clone().unwrap_or_else(|| addr.to_string());
    let value_path = map.join(Seg::key(&key));
    if existing.is_some() {
        match gesture {
            Some(is_final) => doc.set_gesture(&value_path, &value.to_ron(), is_final)?,
            None => doc.set(&value_path, &value.to_ron())?,
        }
    } else if has_field(doc, &map) {
        match gesture {
            Some(is_final) => {
                doc.set_entry_gesture(&map, &key, &value.to_ron(), &value_path, is_final)?
            }
            None => doc.set_entry(&map, &key, &value.to_ron())?,
        }
    } else {
        // One line per override: the block has the entry on a line of its own.
        let q = prism_scene::value::quote(&key);
        let inline = format!("{{ {q}: {} }}", value.to_ron());
        let block = format!("{{\n    {q}: {},\n}}", value.to_ron());
        match gesture {
            Some(is_final) => doc.set_entry_tidy_gesture(
                &site.container,
                "overrides",
                &inline,
                Some(&block),
                &value_path,
                is_final,
            )?,
            None => doc.set_entry_tidy(&site.container, "overrides", &inline, Some(&block))?,
        }
    }
    Ok(())
}

// ---- reverting -----------------------------------------------------------------------------

/// What a revert takes back.
#[derive(Clone, Debug, PartialEq)]
pub enum Revert {
    /// One field of a component.
    Field {
        /// The component.
        comp: String,
        /// The field.
        field: Vec<String>,
    },
    /// Every override of a component (and its tombstone).
    Component(String),
    /// A parameter.
    Param(String),
    /// Everything the instance changes: `at`, `overrides`, `added`, `removed`.
    All,
}

/// Takes overrides back (`unset`: the line goes and the value is the parent's again). One undo
/// step; returns how many lines went. A value that is part of a whole-component override cannot
/// be reverted alone: revert the component.
pub fn revert(doc: &mut Document, target: &Target, what: &Revert) -> Result<usize> {
    let scene = read(doc)?;
    let site = site(&scene, target)?;
    let entity = site.entity.clone();
    let hit = |a: &Address| match what {
        Revert::Field { comp, field } => a.same_place(&Address::field(&entity, comp, field)),
        Revert::Component(comp) => a.is_within(&Address::component(&entity, comp)),
        Revert::Param(n) => a == &Address::Param(n.clone()),
        Revert::All => true,
    };
    let sets: Vec<&Address> = site
        .patch
        .sets
        .iter()
        .map(|(a, _)| a)
        .filter(|a| hit(a))
        .collect();
    let tombs: Vec<usize> = site
        .patch
        .removed
        .iter()
        .enumerate()
        .filter(|(_, a)| match what {
            Revert::Component(comp) => a.is_within(&Address::component(&entity, comp)),
            Revert::All => true,
            _ => false,
        })
        .map(|(i, _)| i)
        .collect();
    let drop_added = matches!(what, Revert::All) && !site.patch.added.is_empty();
    let n = sets.len() + tombs.len() + usize::from(drop_added);
    if n == 0 {
        return Ok(0);
    }
    let label = match what {
        Revert::Field { comp, field } => {
            format!("Revert {}.{}", short_name(comp), field.join("."))
        }
        Revert::Component(c) => format!("Revert {}", short_name(c)),
        Revert::Param(p) => format!("Revert ${p}"),
        Revert::All => "Revert all overrides".to_string(),
    };
    let all_sets = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement())
        .count();
    let all_at = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| a.is_placement())
        .count();
    let del_sets = sets.iter().filter(|a| !a.is_placement()).count();
    let del_at = sets.iter().filter(|a| a.is_placement()).count();
    let map = overrides_path(&site);
    let at_path = site.container.join(Seg::key("at"));
    let removed_path = site.container.join(Seg::key("removed"));
    let added_path = site.container.join(Seg::key("added"));
    let all_removed = tombs.len() == site.patch.removed.len();
    let keys: Vec<String> = sets
        .iter()
        .filter(|a| !a.is_placement())
        .map(|a| a.to_string())
        .collect();
    let at_fields: Vec<String> = sets
        .iter()
        .filter(|a| a.is_placement())
        .filter_map(|a| a.field_path().first().cloned())
        .collect();
    doc.group(&label, |d| {
        if del_sets > 0 {
            if del_sets == all_sets {
                d.remove(&map)?;
            } else {
                for k in &keys {
                    d.remove(&map.join(Seg::key(k)))?;
                }
            }
        }
        if del_at > 0 {
            if del_at == all_at {
                d.remove(&at_path)?;
            } else {
                for f in &at_fields {
                    d.remove(&at_path.join(Seg::key(f)))?;
                }
            }
        }
        if !tombs.is_empty() {
            if all_removed {
                d.remove(&removed_path)?;
            } else {
                for i in tombs.iter().rev() {
                    d.remove(&removed_path.join(Seg::Index(*i)))?;
                }
            }
        }
        if drop_added {
            d.remove(&added_path)?;
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(n)
}

// ---- tombstones and added entities ----------------------------------------------------------

/// Removes an entity of the prefab (`comp: None`) or one of its components from this instance: a
/// tombstone in `removed:`, one line. The prefab keeps it; the instance does not have it.
pub fn remove_inside(doc: &mut Document, target: &Target, comp: Option<&str>) -> Result<()> {
    let scene = read(doc)?;
    let site = site(&scene, target)?;
    let addr = match comp {
        Some(c) => Address::component(&site.entity, c),
        None => Address::entity(&site.entity),
    };
    if site.patch.removed.iter().any(|a| a.same_place(&addr)) {
        return Ok(());
    }
    if comp.is_none() && site.entity == [ROOT.to_string()] {
        return Err(SceneOpError::Refused(
            "the root of an instance cannot be removed: delete the instance".into(),
        ));
    }
    let list = site.container.join(Seg::key("removed"));
    let text = prism_scene::value::quote(&addr.to_string());
    let label = match comp {
        Some(c) => format!("Remove {} from the instance", short_name(c)),
        None => format!("Remove {addr} from the instance"),
    };
    // The patch has component overrides of what is removed: they go with it.
    let stale: Vec<String> = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement() && a.is_within(&addr))
        .map(|(a, _)| a.to_string())
        .collect();
    let map = overrides_path(&site);
    let all_sets = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement())
        .count();
    let has_list = has_field(doc, &list);
    let container = site.container.clone();
    doc.group(&label, |d| {
        if !stale.is_empty() {
            if stale.len() == all_sets {
                d.remove(&map)?;
            } else {
                for k in &stale {
                    d.remove(&map.join(Seg::key(k)))?;
                }
            }
        }
        if has_list {
            d.push_item(&list, &text)?;
        } else {
            d.set_entry_tidy(&container, "removed", &format!("[ {text} ]"), None)?;
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(())
}

/// Adds an entity to the instance (or the variant): `added:`, one entry. `parent` is the path of
/// its parent from the root (`[]`: the root). `taken` are the ids already used inside the
/// instance. Returns the id.
pub fn add_inside(
    doc: &mut Document,
    host: Option<&str>,
    parent: &[String],
    name: &str,
    components: Vec<ComponentData>,
    taken: &HashSet<String>,
) -> Result<String> {
    let scene = read(doc)?;
    let target = Target::Inside {
        host: host.map(String::from),
        path: vec![ROOT.to_string()],
    };
    let site = site(&scene, &target)?;
    let base = prism_scene::sdm::slug(name);
    let used = |id: &str| taken.contains(id) || site.patch.added.iter().any(|a| a.id == id);
    let id = if !used(&base) {
        base.clone()
    } else {
        (2..)
            .map(|n| format!("{base}_{n}"))
            .find(|c| !used(c))
            .expect("an unbounded range")
    };
    let e = SceneEntity {
        id: id.clone(),
        name: name.to_string(),
        parent: Some(if parent.is_empty() {
            ROOT.to_string()
        } else {
            parent.join(".")
        }),
        locked: false,
        components,
        instance: None,
    };
    let text = format::entity_text(&e, 12);
    let list = site.container.join(Seg::key("added"));
    let has_list = has_field(doc, &list);
    let container = site.container.clone();
    doc.group(&format!("Add {name} to the instance"), |d| {
        if has_list {
            d.push_item(&list, &text)?;
        } else {
            d.set_entry_tidy(&container, "added", &format!("[ {text} ]"), None)?;
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(id)
}

/// Adds a component to an entity inside an instance: a whole-component override.
pub fn add_component_inside(
    doc: &mut Document,
    target: &Target,
    ty: &str,
    value: &Value,
) -> Result<()> {
    let scene = read(doc)?;
    let site = site(&scene, target)?;
    let addr = Address::component(&site.entity, ty);
    write_set(doc, &site, &addr, value, None)
}

/// Removes entries of the patch (orphans: the prefab no longer has what they address): lines of
/// `overrides` and tombstones in `removed`. One undo step.
pub fn clean(doc: &mut Document, target: &Target, addrs: &[Address]) -> Result<usize> {
    let scene = read(doc)?;
    let site = site(&scene, target)?;
    let sets: Vec<String> = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement() && addrs.iter().any(|x| a.same_place(x)))
        .map(|(a, _)| a.to_string())
        .collect();
    let tombs: Vec<usize> = site
        .patch
        .removed
        .iter()
        .enumerate()
        .filter(|(_, a)| addrs.iter().any(|x| a.same_place(x)))
        .map(|(i, _)| i)
        .collect();
    let n = sets.len() + tombs.len();
    if n == 0 {
        return Ok(0);
    }
    let all_sets = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement())
        .count();
    let map = overrides_path(&site);
    let list = site.container.join(Seg::key("removed"));
    let all_removed = tombs.len() == site.patch.removed.len();
    doc.group("Clean up orphaned overrides", |d| {
        if !sets.is_empty() {
            if sets.len() == all_sets {
                d.remove(&map)?;
            } else {
                for k in &sets {
                    d.remove(&map.join(Seg::key(k)))?;
                }
            }
        }
        if !tombs.is_empty() {
            if all_removed {
                d.remove(&list)?;
            } else {
                for i in tombs.iter().rev() {
                    d.remove(&list.join(Seg::Index(*i)))?;
                }
            }
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(n)
}

// ---- making an instance ---------------------------------------------------------------------

/// Whether an instance of the prefab `of` can be put in the scene `host_asset`: it must load, and
/// must not contain the scene (directly or through its variants): a prefab cannot contain
/// itself.
pub fn check_instantiate(host_asset: &str, of: &str, loader: &dyn SceneLoader) -> Result<()> {
    if would_cycle(host_asset, of, loader) {
        return Err(SceneOpError::Refused(format!(
            "{of} contains this scene (directly or through its variants): an instance of it here would be a loop"
        )));
    }
    loader
        .load(of)
        .map_err(|why| SceneOpError::Refused(format!("{of} cannot be used as a prefab: {why}")))?;
    Ok(())
}

/// Adds an instance of the prefab `of` to the scene ([`check_instantiate`] first). `at` is the
/// placement. Returns the id. One undo step.
pub fn instantiate(
    doc: &mut Document,
    host_asset: &str,
    of: &str,
    name: &str,
    parent: Option<&str>,
    at: Option<[f32; 3]>,
    loader: &dyn SceneLoader,
) -> Result<String> {
    check_instantiate(host_asset, of, loader)?;
    instantiate_unchecked(doc, of, name, parent, at)
}

/// [`instantiate`] without the checks (the caller made them: they need the documents, which the
/// caller has borrowed).
pub fn instantiate_unchecked(
    doc: &mut Document,
    of: &str,
    name: &str,
    parent: Option<&str>,
    at: Option<[f32; 3]>,
) -> Result<String> {
    let scene = read(doc)?;
    if let Some(p) = parent {
        entity_of(&scene, p)?;
    }
    let mut patch = Patch::default();
    if let Some(p) = at {
        let v = Value::Tuple(
            None,
            p.iter()
                .map(|x| Value::Float((f64::from(*x) * 1e4).round() / 1e4 + 0.0))
                .collect(),
        );
        patch.sets.push((
            Address::field(
                &[ROOT.to_string()],
                "Transform",
                &["translation".to_string()],
            ),
            v,
        ));
    }
    let e = SceneEntity {
        id: scene.unique_id(name),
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
    doc.group(&format!("Instantiate {name}"), |d| {
        d.push_item(&entities(), &text)
    })?;
    Ok(e.id)
}

// ---- Apply to prefab ------------------------------------------------------------------------

/// What to move down the chain.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    /// One field of a component.
    Field {
        /// The component.
        comp: String,
        /// The field.
        field: Vec<String>,
    },
    /// Every override of a component.
    Component(String),
    /// A parameter.
    Param(String),
    /// Every override of the instance except its placement.
    All,
}

/// What an Apply did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The documents it changed, the instance's first.
    pub files: Vec<String>,
    /// How many overrides moved.
    pub moved: usize,
}

/// **Apply to prefab**: moves the overrides in `scope` of `target` (in the document `host_rel`) down
/// the chain, into the scene `link` (an asset path: a variant of the instance's chain, or its
/// prefab). The lines leave the instance and the values are written into `link`, as **one
/// undoable group across both files** (an undo in either file undoes both). The placement (`at`) is
/// never applied: it is the instance's own.
pub fn apply_to(
    docs: &mut Documents,
    host_rel: &str,
    target: &Target,
    scope: &Scope,
    link: &str,
    resolve_abs: &dyn Fn(&str) -> Option<PathBuf>,
    loader: &dyn SceneLoader,
) -> Result<Applied> {
    let host = docs
        .get(host_rel)
        .ok_or_else(|| DocumentError::NotOpen(host_rel.to_string()))?;
    let scene = read(host)?;
    let st = site(&scene, target)?;
    let entity = st.entity.clone();
    let hit = |a: &Address| {
        !a.is_placement()
            && match scope {
                Scope::Field { comp, field } => a.same_place(&Address::field(&entity, comp, field)),
                Scope::Component(c) => a.is_within(&Address::component(&entity, c)),
                Scope::Param(n) => a == &Address::Param(n.clone()),
                Scope::All => true,
            }
    };
    let moving: Vec<(Address, Value)> = st
        .patch
        .sets
        .iter()
        .filter(|(a, _)| hit(a))
        .cloned()
        .collect();
    if moving.is_empty() {
        return Err(SceneOpError::Refused(
            "there is no override to apply (the placement of an instance is its own)".into(),
        ));
    }
    // The link must be below the instance.
    let of = match target {
        Target::Inside { host: None, .. } => scene
            .base
            .clone()
            .ok_or_else(|| SceneOpError::Refused("this scene has no base".into()))?,
        Target::Entity(id) | Target::Inside { host: Some(id), .. } => scene
            .get(id)
            .and_then(|e| e.instance.as_ref())
            .map(|i| i.of.clone())
            .ok_or_else(|| SceneOpError::NotAnInstance(id.clone()))?,
    };
    let chain = chain_of(&of, loader).map_err(|k| SceneOpError::Refused(k.to_string()))?;
    let Some(to) = chain.iter().find(|l| l.path == link) else {
        return Err(SceneOpError::Refused(format!(
            "{link} is not in the chain of {of}"
        )));
    };
    let to_name = if to.name.is_empty() {
        link.to_string()
    } else {
        to.name.clone()
    };
    let abs = resolve_abs(link)
        .ok_or_else(|| SceneOpError::Refused(format!("{link} is not a file of the project")))?;
    let link_rel = docs.open(&abs)?;
    if link_rel == host_rel {
        return Err(SceneOpError::Refused(
            "the scene cannot apply to itself".into(),
        ));
    }
    let link_scene = read(docs.get(&link_rel).expect("just opened"))?;
    // Everything is checked before anything is written: all or nothing.
    for (a, _) in &moving {
        plan_write(&link_scene, a)?;
    }
    let label = match scope {
        Scope::Field { comp, field } => {
            format!(
                "Apply {}.{} to {to_name}",
                short_name(comp),
                field.join(".")
            )
        }
        Scope::Component(c) => format!("Apply {} to {to_name}", short_name(c)),
        Scope::Param(p) => format!("Apply ${p} to {to_name}"),
        Scope::All => format!("Apply all overrides to {to_name}"),
    };
    let n = moving.len();
    let (host_s, link_s, target_c) = (host_rel.to_string(), link_rel.clone(), target.clone());
    docs.linked_group(&label, &[host_rel, &link_rel], |docs| {
        // Down first: if the prefab refuses, the instance is untouched.
        for (addr, value) in &moving {
            let d = docs.get_mut(&link_s).expect("open");
            write_down(d, addr, value)?;
        }
        let d = docs.get_mut(&host_s).expect("open");
        let scene = read(d)?;
        let st = site(&scene, &target_c)?;
        let keys: Vec<Address> = moving.iter().map(|(a, _)| a.clone()).collect();
        remove_sets(d, &st, &keys)
    })?;
    Ok(Applied {
        files: vec![host_rel.to_string(), link_rel],
        moved: n,
    })
}

/// Removes the lines of `overrides` for `addrs` (one `remove` each, or the whole map when it
/// would be left empty).
fn remove_sets(doc: &mut Document, site: &Site, addrs: &[Address]) -> Result<()> {
    let map = overrides_path(site);
    let total = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement())
        .count();
    let keys: Vec<String> = site
        .patch
        .sets
        .iter()
        .filter(|(a, _)| !a.is_placement() && addrs.iter().any(|x| a.same_place(x)))
        .map(|(a, _)| a.to_string())
        .collect();
    if keys.is_empty() {
        return Ok(());
    }
    if keys.len() == total {
        doc.remove(&map)?;
    } else {
        for k in &keys {
            doc.remove(&map.join(Seg::key(k)))?;
        }
    }
    Ok(())
}

/// Whether a write of `addr` into `scene` (a link of a chain) is possible: checked before anything
/// is written.
fn plan_write(scene: &Scene, addr: &Address) -> Result<()> {
    match addr {
        Address::Param(n) => {
            if scene.expose.iter().any(|p| &p.name == n) || scene.base.is_some() {
                Ok(())
            } else {
                Err(SceneOpError::Refused(format!(
                    "this scene does not expose a parameter `{n}`"
                )))
            }
        }
        Address::Path { entity, .. } => {
            let first = first_of(scene, entity);
            if scene.base.is_some() && scene.get(&first).is_none() {
                return Ok(()); // a variant's patch
            }
            let e = scene
                .get(&first)
                .ok_or_else(|| SceneOpError::NoEntity(first.clone()))?;
            if e.instance.is_none() && entity.len() > 1 {
                return Err(SceneOpError::Refused(format!(
                    "`{first}` is not a nested instance in that scene"
                )));
            }
            Ok(())
        }
    }
}

/// The id of the entity of the scene an address starts at (`root` is the first root).
fn first_of(scene: &Scene, entity: &[String]) -> String {
    let first = entity.first().cloned().unwrap_or_default();
    if first == ROOT && scene.get(ROOT).is_none() {
        return scene
            .entities
            .iter()
            .find(|e| e.parent.is_none())
            .map_or(first, |e| e.id.clone());
    }
    first
}

/// Writes the value of `addr` into a scene that is a link of a chain, wherever that scene keeps it:
/// the field of a component of a plain entity, an override of a nested instance, or the patch of a
/// variant.
fn write_down(doc: &mut Document, addr: &Address, value: &Value) -> Result<()> {
    let scene = read(doc)?;
    match addr {
        Address::Param(name) => {
            if let Some(p) = scene.expose.iter().find(|p| &p.name == name) {
                // The prefab declares it: its binds are the fields.
                for b in p.binds.clone() {
                    write_down(doc, &b, value)?;
                }
                Ok(())
            } else {
                // A variant carries the parameter's value in its own patch.
                let t = Target::Inside {
                    host: None,
                    path: vec![ROOT.to_string()],
                };
                let st = site(&scene, &t)?;
                write_set(doc, &st, addr, value, None)
            }
        }
        Address::Path {
            entity,
            component,
            field,
        } => {
            let first = first_of(&scene, entity);
            if scene.base.is_some() && scene.get(&first).is_none() {
                let t = Target::Inside {
                    host: None,
                    path: entity.clone(),
                };
                let st = site(&scene, &t)?;
                return write_set(doc, &st, addr, value, None);
            }
            let e = entity_of(&scene, &first)?;
            let rest: Vec<String> = entity.iter().skip(1).cloned().collect();
            if e.instance.is_some() {
                // Into the nested instance's own patch.
                let path = if rest.is_empty() {
                    vec![ROOT.to_string()]
                } else {
                    rest
                };
                let t = Target::Inside {
                    host: Some(first),
                    path,
                };
                let st = site(&scene, &t)?;
                let inner = Address::Path {
                    entity: st.entity.clone(),
                    component: component.clone(),
                    field: field.clone(),
                };
                return write_set(doc, &st, &inner, value, None);
            }
            // A plain entity of the prefab: the component's value in the file.
            let Some(c) = component else {
                return Err(SceneOpError::Refused(format!("`{addr}` names no field")));
            };
            if e.component(c).is_none() {
                if field.is_empty() {
                    return add_component(doc, &first, c, value);
                }
                return Err(SceneOpError::NoComponent {
                    entity: first,
                    ty: c.clone(),
                });
            }
            set_field(doc, &first, c, field, value, None)
        }
    }
}

// ---- reading scenes for the resolver ---------------------------------------------------------

/// The stamp of the asset `asset` now: the open document's revision, else the file's mtime and
/// length (shared by the scene cache and the data cache).
pub(crate) fn stamp_of(
    docs: &Documents,
    resolve_abs: &dyn Fn(&str) -> Option<PathBuf>,
    asset: &str,
) -> Stamp {
    let Some(abs) = resolve_abs(asset) else {
        return Stamp::Missing;
    };
    if let Ok(rel) = docs.rel_of(&abs)
        && let Some(d) = docs.get(&rel)
    {
        return Stamp::Doc(d.revision());
    }
    match std::fs::metadata(&abs) {
        Ok(m) => Stamp::Disk(m.modified().ok(), m.len()),
        Err(_) => Stamp::Missing,
    }
}

/// What a cached scene was read from, to tell whether it is stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stamp {
    /// An open document, at this revision.
    Doc(u64),
    /// A file on disk: when it changed and how long it is.
    Disk(Option<SystemTime>, u64),
    /// Nothing to read.
    Missing,
}

type CacheEntry = (Stamp, std::result::Result<Arc<Scene>, String>);

/// Scenes parsed once and kept until the document or the file changes: what resolving a scene
/// with many instances of a few prefabs needs, and what keeps an edit of the host from reading the
/// prefab's text again.
#[derive(Default)]
pub struct SceneCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
}

impl SceneCache {
    /// A loader reading through the open documents first (their text, saved or not), then the
    /// files, with this cache.
    pub fn loader<'a>(
        &'a self,
        docs: &'a Documents,
        resolve_abs: &'a dyn Fn(&str) -> Option<PathBuf>,
    ) -> CachedLoader<'a> {
        CachedLoader {
            cache: self,
            docs,
            resolve_abs,
        }
    }

    /// Forgets everything (the project changed).
    pub fn clear(&self) {
        self.entries.lock().expect("cache").clear();
    }
}

/// A [`SceneLoader`] over open documents and files, cached by [`SceneCache`].
pub struct CachedLoader<'a> {
    cache: &'a SceneCache,
    docs: &'a Documents,
    resolve_abs: &'a dyn Fn(&str) -> Option<PathBuf>,
}

impl CachedLoader<'_> {
    /// The stamp of `asset` now.
    pub fn stamp(&self, asset: &str) -> Stamp {
        stamp_of(self.docs, self.resolve_abs, asset)
    }

    /// Whether every scene in `stamps` is as it was when they were taken.
    pub fn fresh(&self, stamps: &[(String, Stamp)]) -> bool {
        stamps.iter().all(|(p, s)| &self.stamp(p) == s)
    }

    /// The stamps of `deps` now.
    pub fn stamps(&self, deps: &[String]) -> Vec<(String, Stamp)> {
        deps.iter().map(|p| (p.clone(), self.stamp(p))).collect()
    }
}

impl SceneLoader for CachedLoader<'_> {
    fn load(&self, path: &str) -> std::result::Result<Arc<Scene>, String> {
        let stamp = self.stamp(path);
        {
            let map = self.cache.entries.lock().expect("cache");
            if let Some((s, r)) = map.get(path)
                && *s == stamp
            {
                return r.clone();
            }
        }
        let abs =
            (self.resolve_abs)(path).ok_or_else(|| format!("{path} is not in the project"))?;
        let text = match self.docs.rel_of(&abs).ok().and_then(|r| self.docs.get(&r)) {
            Some(d) => d.text().to_string(),
            None => std::fs::read_to_string(&abs).map_err(|e| e.to_string())?,
        };
        let r = format::read(&text).map(Arc::new).map_err(|e| e.to_string());
        self.cache
            .entries
            .lock()
            .expect("cache")
            .insert(path.to_string(), (stamp, r.clone()));
        r
    }
}
