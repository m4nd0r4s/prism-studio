//! The scene data model (SDM): a scene as entities with stable ids, a parent each and components
//! as [`Value`]s. It knows nothing about files: [`crate::format`] reads and writes the `.scene.ron`
//! text, and a `.bsn` serializer could sit beside it (decision of 2026-12-07).
//!
//! The model is **derived**: the Studio edits the lossless text and reads it again, so the SDM is
//! never the truth and has no setters. What it has is what the views need: the hierarchy, the
//! rows of the tree, lookups, search, and checks that report instead of failing (a merge can
//! produce a duplicate id or a parent that is gone, and the scene must still open).

use std::collections::{HashMap, HashSet};

use crate::patch::{Address, Param, Patch};
use crate::value::Value;

/// What a scene is for (§1.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// Loaded as the world.
    #[default]
    Level,
    /// Designed to be instanced.
    Prefab,
    /// A patch over a base scene.
    Variant,
}

impl Role {
    /// The name in the file.
    pub fn name(self) -> &'static str {
        match self {
            Role::Level => "Level",
            Role::Prefab => "Prefab",
            Role::Variant => "Variant",
        }
    }
}

/// A component on an entity: its type (as written in the file: a short or full type path) and the
/// values the file sets (sparse: a field the file does not mention has its default).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentData {
    /// The type path as written.
    pub ty: String,
    /// The value.
    pub value: Value,
}

/// An entity that is an instance of another scene (`of:`): a reference and the patch over it
/// (§1.4, resolved by [`crate::resolve`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// The scene it instances (an asset path).
    pub of: String,
    /// What the instance changes: `at:` and `overrides:` as sets, `added`, `removed`.
    pub patch: Patch,
}

impl Instance {
    /// An instance with no changes.
    pub fn new(of: impl Into<String>) -> Self {
        Self {
            of: of.into(),
            patch: Patch::default(),
        }
    }

    /// How many overrides (lines of the patch) it has.
    pub fn overrides(&self) -> usize {
        self.patch.len()
    }
}

/// One entity of a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEntity {
    /// The stable id: a slug, never changed after creation (overrides address it).
    pub id: String,
    /// The name shown in the hierarchy.
    pub name: String,
    /// The id of the parent; `None` for a root.
    pub parent: Option<String>,
    /// Locked in the editor: the viewport does not pick or move it.
    pub locked: bool,
    /// Its components, in file order.
    pub components: Vec<ComponentData>,
    /// Set if it is an instance of another scene.
    pub instance: Option<Instance>,
}

impl SceneEntity {
    /// The component of type `ty`, matching the short or the full path.
    pub fn component(&self, ty: &str) -> Option<&ComponentData> {
        self.components.iter().find(|c| same_type(&c.ty, ty))
    }

    /// Whether the entity is disabled (Bevy's `Disabled` marker: the entity and its subtree are
    /// skipped by systems and rendering; the editor's *Enabled* switch).
    pub fn is_disabled(&self) -> bool {
        self.component("Disabled").is_some()
    }

    /// Whether the entity is hidden by its `Visibility` component.
    pub fn is_hidden(&self) -> bool {
        self.component("Visibility")
            .is_some_and(|c| matches!(&c.value, Value::Ident(v) if v == "Hidden"))
    }
}

/// Whether two type paths name the same type (`bevy_light::PointLight` and `PointLight`).
pub fn same_type(a: &str, b: &str) -> bool {
    a == b
        || a.rsplit("::").next() == b.rsplit("::").next()
            && (!a.contains("::") || !b.contains("::"))
}

/// Something a scene has that should be looked at (it still opens).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Two entities have this id (a merge); the first one wins for lookups.
    DuplicateId(String),
    /// An entity names a parent that is not in the scene; it is shown at the root.
    UnknownParent {
        /// The entity.
        entity: String,
        /// The parent it names.
        parent: String,
    },
    /// Entities are each other's ancestors; they are shown at the root.
    Cycle(String),
    /// An address (a key of `overrides`, an entry of `removed`, `binds`, `sealed`) that does not
    /// parse.
    BadAddress {
        /// The entity it is on (none: the scene's own patch).
        entity: Option<String>,
        /// What it says.
        text: String,
        /// Why it does not read.
        why: String,
    },
    /// A field the format does not know.
    UnknownField {
        /// The entity (none for the scene itself).
        entity: Option<String>,
        /// The field.
        field: String,
    },
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::DuplicateId(id) => write!(f, "two entities have the id `{id}`"),
            Problem::UnknownParent { entity, parent } => {
                write!(
                    f,
                    "`{entity}` names a parent `{parent}` that is not in the scene"
                )
            }
            Problem::Cycle(id) => write!(f, "`{id}` is its own ancestor"),
            Problem::BadAddress { entity, text, why } => match entity {
                Some(e) => write!(
                    f,
                    "`{e}` has an override `{text}` that does not read: {why}"
                ),
                None => write!(
                    f,
                    "the scene has an address `{text}` that does not read: {why}"
                ),
            },
            Problem::UnknownField { entity, field } => match entity {
                Some(e) => write!(f, "`{e}` has a field `{field}` this Studio does not know"),
                None => write!(
                    f,
                    "the scene has a field `{field}` this Studio does not know"
                ),
            },
        }
    }
}

/// A row of the hierarchy tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The entity's index in [`Scene::entities`].
    pub index: usize,
    /// How deep it is (0 for a root).
    pub depth: usize,
    /// It has children.
    pub has_children: bool,
    /// Its children are shown.
    pub expanded: bool,
}

/// A scene.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// The format version.
    pub version: u32,
    /// Level, prefab or variant.
    pub role: Role,
    /// The scene's name.
    pub name: String,
    /// For a variant: the scene it patches.
    pub base: Option<String>,
    /// For a variant: its patch (`overrides:`, `added:`, `removed:` at the top of the file).
    pub patch: Patch,
    /// The parameters a prefab exposes (`expose:`), §1.8.
    pub expose: Vec<Param>,
    /// The fields the prefab locks for what is above it (`sealed:`), §1.4.
    pub sealed: Vec<Address>,
    /// The `settings:` block, as written.
    pub settings: Option<Value>,
    /// The entities in file order (which is the order among siblings).
    pub entities: Vec<SceneEntity>,
    /// What to look at.
    pub problems: Vec<Problem>,
}

impl Scene {
    /// The position of the entity with this id (the first, if the id is duplicated).
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.entities.iter().position(|e| e.id == id)
    }

    /// The entity with this id.
    pub fn get(&self, id: &str) -> Option<&SceneEntity> {
        self.index_of(id).map(|i| &self.entities[i])
    }

    /// The indices of the children of `parent` (`None`: the roots), in file order. An entity whose
    /// parent is not in the scene counts as a root.
    pub fn children(&self, parent: Option<&str>) -> Vec<usize> {
        let known: HashSet<&str> = self.entities.iter().map(|e| e.id.as_str()).collect();
        self.entities
            .iter()
            .enumerate()
            .filter(|(_, e)| match (&e.parent, parent) {
                (Some(p), Some(want)) => p == want,
                (None, None) => true,
                (Some(p), None) => !known.contains(p.as_str()),
                (None, Some(_)) => false,
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Whether `ancestor` is `id` or one of its ancestors.
    pub fn is_ancestor(&self, ancestor: &str, id: &str) -> bool {
        let mut cur = Some(id);
        let mut hops = 0;
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            hops += 1;
            if hops > self.entities.len() {
                return false;
            }
            cur = self.get(c).and_then(|e| e.parent.as_deref());
        }
        false
    }

    /// `id` and everything under it, parents before children, in tree order.
    pub fn subtree(&self, id: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        if let Some(i) = self.index_of(id) {
            self.collect(i, &self.children_map(), &mut out, &mut seen);
        }
        out
    }

    fn collect(
        &self,
        i: usize,
        by_parent: &HashMap<&str, Vec<usize>>,
        out: &mut Vec<usize>,
        seen: &mut HashSet<usize>,
    ) {
        if !seen.insert(i) {
            return;
        }
        out.push(i);
        if let Some(kids) = by_parent.get(self.entities[i].id.as_str()) {
            for &c in kids {
                self.collect(c, by_parent, out, seen);
            }
        }
    }

    /// The ids from the root down to `id` (`["door", "hinge"]`): the address of §1.4.
    pub fn path_of(&self, id: &str) -> Vec<String> {
        let mut path = vec![id.to_string()];
        let mut cur = self.get(id).and_then(|e| e.parent.clone());
        while let Some(p) = cur {
            if path.contains(&p) {
                break;
            }
            path.push(p.clone());
            cur = self.get(&p).and_then(|e| e.parent.clone());
        }
        path.reverse();
        path
    }

    /// The rows of the tree: roots first, children after their parent, a collapsed entity's
    /// subtree left out. `collapsed` says which entities are closed. Entities that are in a cycle
    /// are shown as roots so none is lost.
    pub fn rows(&self, collapsed: &dyn Fn(&str) -> bool) -> Vec<Row> {
        let mut rows = Vec::with_capacity(self.entities.len());
        let mut seen = vec![false; self.entities.len()];
        let by_parent = self.children_map();
        for r in self.children(None) {
            self.rows_under(r, 0, collapsed, &by_parent, &mut seen, &mut rows);
        }
        // What no root reaches (a cycle) is shown as roots; a collapsed subtree is reached.
        let mut reached = vec![false; self.entities.len()];
        let mut s = HashSet::new();
        for r in self.children(None) {
            let mut out = Vec::new();
            self.collect(r, &by_parent, &mut out, &mut s);
            for i in out {
                reached[i] = true;
            }
        }
        for i in 0..self.entities.len() {
            if !reached[i] && !seen[i] {
                self.rows_under(i, 0, collapsed, &by_parent, &mut seen, &mut rows);
            }
        }
        rows
    }

    fn children_map(&self) -> HashMap<&str, Vec<usize>> {
        let mut m: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, e) in self.entities.iter().enumerate() {
            if let Some(p) = &e.parent {
                m.entry(p.as_str()).or_default().push(i);
            }
        }
        m
    }

    fn rows_under(
        &self,
        i: usize,
        depth: usize,
        collapsed: &dyn Fn(&str) -> bool,
        by_parent: &HashMap<&str, Vec<usize>>,
        seen: &mut [bool],
        rows: &mut Vec<Row>,
    ) {
        if seen[i] {
            return;
        }
        seen[i] = true;
        let e = &self.entities[i];
        let kids = by_parent.get(e.id.as_str());
        let has_children = kids.is_some_and(|k| !k.is_empty());
        let expanded = has_children && !collapsed(&e.id);
        rows.push(Row {
            index: i,
            depth,
            has_children,
            expanded,
        });
        if expanded && let Some(kids) = kids {
            for &k in kids {
                self.rows_under(k, depth + 1, collapsed, by_parent, seen, rows);
            }
        }
    }

    /// The indices of the entities that match `query` (case-insensitive, every word must be in the
    /// name, the id or a component's type name), in file order.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        self.entities
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let hay = format!(
                    "{} {} {}",
                    e.name.to_lowercase(),
                    e.id.to_lowercase(),
                    e.components
                        .iter()
                        .map(|c| c.ty.to_lowercase())
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// An id for a new entity named `name`: a slug, with `_2`, `_3`… if it is taken.
    pub fn unique_id(&self, name: &str) -> String {
        let base = slug(name);
        if self.index_of(&base).is_none() {
            return base;
        }
        (2..)
            .map(|n| format!("{base}_{n}"))
            .find(|c| self.index_of(c).is_none())
            .expect("an unbounded range")
    }
}

/// A name as an id: lower case, letters and digits, `_` between words (`"Hall door"` is
/// `hall_door`); `entity` if nothing is left.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut pending = false;
    for c in name.chars() {
        if c.is_alphanumeric() {
            if pending && !out.is_empty() {
                out.push('_');
            }
            pending = false;
            out.extend(c.to_lowercase());
        } else {
            pending = true;
        }
    }
    if out.is_empty() {
        out.push_str("entity");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: &str, parent: Option<&str>) -> SceneEntity {
        SceneEntity {
            id: id.into(),
            name: id.to_uppercase(),
            parent: parent.map(Into::into),
            locked: false,
            components: vec![],
            instance: None,
        }
    }

    fn scene() -> Scene {
        Scene {
            entities: vec![
                e("a", None),
                e("b", Some("a")),
                e("c", Some("b")),
                e("d", None),
                e("e", Some("a")),
            ],
            ..Scene::default()
        }
    }

    #[test]
    fn rows_are_tree_order_and_collapse() {
        let s = scene();
        let ids = |rows: &[Row]| {
            rows.iter()
                .map(|r| format!("{}{}", " ".repeat(r.depth), s.entities[r.index].id))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&s.rows(&|_| false)), ["a", " b", "  c", " e", "d"]);
        let closed_b = s.rows(&|id| id == "b");
        assert_eq!(ids(&closed_b), ["a", " b", " e", "d"]);
        assert!(closed_b[1].has_children && !closed_b[1].expanded);
        assert_eq!(ids(&s.rows(&|id| id == "a")), ["a", "d"]);
    }

    #[test]
    fn a_cycle_and_a_missing_parent_do_not_lose_entities() {
        let s = Scene {
            entities: vec![e("x", Some("y")), e("y", Some("x")), e("z", Some("gone"))],
            ..Scene::default()
        };
        let rows = s.rows(&|_| false);
        assert_eq!(rows.len(), 3);
        assert_eq!(s.children(None), vec![2]);
    }

    #[test]
    fn ancestry_subtrees_and_paths() {
        let s = scene();
        assert!(s.is_ancestor("a", "c") && s.is_ancestor("c", "c") && !s.is_ancestor("c", "a"));
        let sub: Vec<_> = s
            .subtree("a")
            .iter()
            .map(|&i| s.entities[i].id.clone())
            .collect();
        assert_eq!(sub, ["a", "b", "c", "e"]);
        assert_eq!(s.path_of("c"), ["a", "b", "c"]);
    }

    #[test]
    fn ids_are_slugs_and_unique() {
        assert_eq!(slug("Hall door"), "hall_door");
        assert_eq!(slug("  Ünï  --  Cöde "), "ünï_cöde");
        assert_eq!(slug("!!!"), "entity");
        let s = scene();
        assert_eq!(s.unique_id("A"), "a_2");
        assert_eq!(s.unique_id("Fresh"), "fresh");
    }

    #[test]
    fn search_matches_name_id_and_components() {
        let mut s = scene();
        s.entities[1].components.push(ComponentData {
            ty: "bevy_light::PointLight".into(),
            value: Value::Unit,
        });
        assert_eq!(s.search("point"), vec![1]);
        assert_eq!(s.search("B point"), vec![1]);
        assert_eq!(s.search("nothing"), Vec::<usize>::new());
    }

    #[test]
    fn type_paths_match_short_and_full() {
        assert!(same_type("PointLight", "bevy_light::PointLight"));
        assert!(same_type("a::X", "a::X"));
        assert!(!same_type("a::X", "b::X"));
        assert!(!same_type("Point", "PointLight"));
    }
}
