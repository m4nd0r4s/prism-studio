//! Chain resolution (proposal §1.4, §1.8): a prefab, its variants and an instance, resolved to one
//! flat scene, with the **source of every value** kept so Details can tag a field *Inherited* or
//! *Overridden*.
//!
//! ```text
//!   (type defaults)
//!        ▼
//!   prefab      A.scene.ron      entities, components (sparse)      expose, sealed
//!        ▼
//!   variant     B.scene.ron      base: A, overrides / added / removed
//!        ▼
//!   instance    hall.scene.ron   entity `pedestal_a`  of: B, at / overrides / added / removed
//! ```
//!
//! Each link stores only what it changes. Resolution walks the chain base-most first and applies
//! each link's patch ([`Patch`]): `added` first (so a set can address a new entity), then `set`s in
//! file order, then `removed`. What cannot be applied is **kept in the file and reported**, never
//! dropped: an override whose target is gone is an *orphan*, one that hits a `sealed` field is
//! refused, a reference to a scene that is not there or that loops is a problem of the instance.
//!
//! **Ids.** An instance entity (`pedestal_a`) *is* the root of its prefab; the prefab's other
//! entities get the ids `pedestal_a.crystal`, `pedestal_a.crystal.lens` (the dotted chain is also
//! the address: `crystal.lens:Lens.focus`). A variant opened by itself resolves with the prefab's
//! own ids.
//!
//! The scene source is a [`SceneLoader`], so the same code reads the project's files, the Studio's
//! open (unsaved) documents and the in-memory scenes of a test.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::patch::{Address, Param, Patch, ROOT, set_at};
use crate::sdm::{ComponentData, Instance, Role, Scene, SceneEntity, same_type};
use crate::value::Value;

/// How deep prefabs may nest before resolution gives up (a loop is reported long before).
pub const MAX_DEPTH: usize = 24;

/// Where scenes come from.
pub trait SceneLoader {
    /// The scene at a project-relative or asset path, or why it cannot be had.
    fn load(&self, path: &str) -> Result<Arc<Scene>, String>;
}

/// A set of scenes in memory (tests, benches).
#[derive(Default)]
pub struct MemLoader {
    scenes: HashMap<String, Result<Arc<Scene>, String>>,
}

impl MemLoader {
    /// An empty loader.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a scene read from text; text that does not read is kept as the reason.
    pub fn add(&mut self, path: &str, text: &str) -> &mut Self {
        let r = crate::format::read(text)
            .map(Arc::new)
            .map_err(|e| e.to_string());
        self.scenes.insert(path.to_string(), r);
        self
    }

    /// Adds a scene.
    pub fn add_scene(&mut self, path: &str, scene: Scene) -> &mut Self {
        self.scenes.insert(path.to_string(), Ok(Arc::new(scene)));
        self
    }
}

impl SceneLoader for MemLoader {
    fn load(&self, path: &str) -> Result<Arc<Scene>, String> {
        self.scenes
            .get(path)
            .cloned()
            .unwrap_or_else(|| Err(format!("{path} is not in the project")))
    }
}

/// Where a value of a field comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Src {
    /// A scene of the chain below the one being resolved (its path).
    File(String),
    /// The scene being resolved: an instance's patch, a variant's own patch.
    Top,
}

/// One link's contribution to a component: the value it sets (sparse: only what it sets).
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Whose it is.
    pub src: Src,
    /// What it sets.
    pub value: Value,
}

/// The source tag of a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Set by the scene being edited (the instance's patch): *Overridden*.
    Overridden,
    /// Set by a link below (the path of the scene): *Inherited*.
    Inherited(String),
    /// Set nowhere: the type's default.
    Default,
}

/// The source of the field `path` of a component with these layers.
pub fn source_of(layers: &[Layer], path: &[String]) -> Source {
    match layers.iter().rev().find(|l| l.value.at(path).is_some()) {
        Some(Layer { src: Src::Top, .. }) => Source::Overridden,
        Some(Layer {
            src: Src::File(p), ..
        }) => Source::Inherited(p.clone()),
        None => Source::Default,
    }
}

/// What the field `path` is without the top layer: the value a revert would give (`None`: the
/// type's default).
pub fn below_top(layers: &[Layer], path: &[String]) -> Option<Value> {
    layers
        .iter()
        .rev()
        .filter(|l| l.src != Src::Top)
        .find_map(|l| l.value.at(path).cloned())
}

/// The effective value of the field `path`, from the layers.
pub fn effective(layers: &[Layer], path: &[String]) -> Option<Value> {
    layers.iter().rev().find_map(|l| l.value.at(path).cloned())
}

/// One scene of a chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The path of the scene.
    pub path: String,
    /// Its role.
    pub role: Role,
    /// Its name.
    pub name: String,
}

/// What went wrong with an instance or a chain. Nothing is lost: the file keeps what it says.
#[derive(Clone, Debug, PartialEq)]
pub enum ProblemKind {
    /// The scene an instance or a variant names is not there or does not read.
    Missing {
        /// The path.
        of: String,
        /// Why.
        why: String,
    },
    /// A scene that contains itself, directly or through variants.
    Cycle {
        /// The paths, from the first to the one that closes it.
        chain: Vec<String>,
    },
    /// An override or a tombstone whose target is not in the chain any more.
    Orphan {
        /// What it addresses.
        address: Address,
        /// The scene whose patch holds it (`None`: the scene being resolved).
        in_file: Option<String>,
    },
    /// An override of a `sealed` field: refused.
    Sealed {
        /// What it addressed.
        address: Address,
        /// The scene that sealed it.
        by: String,
    },
    /// An override that cannot be applied to the value (a field of a number).
    CannotSet {
        /// What it addressed.
        address: Address,
        /// Why.
        why: String,
    },
    /// An entity added with an id that is taken, or under a parent that is not there.
    BadAdd {
        /// The id.
        id: String,
        /// Why.
        why: String,
    },
}

/// A problem, and the instance (an entity of the scene being resolved) it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolveProblem {
    /// The instance (`None`: the scene's own patch, a variant opened by itself).
    pub host: Option<String>,
    /// What.
    pub kind: ProblemKind,
}

impl std::fmt::Display for ProblemKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProblemKind::Missing { of, why } => write!(f, "`{of}` cannot be used: {why}"),
            ProblemKind::Cycle { chain } => {
                write!(f, "a scene contains itself: {}", chain.join(" → "))
            }
            ProblemKind::Orphan { address, in_file } => match in_file {
                Some(p) => write!(f, "`{address}` in {p} points at something that is gone"),
                None => write!(
                    f,
                    "`{address}` points at something the prefab no longer has"
                ),
            },
            ProblemKind::Sealed { address, by } => {
                write!(f, "`{address}` is sealed by {by}: the override is ignored")
            }
            ProblemKind::CannotSet { address, why } => {
                write!(f, "`{address}` cannot be set: {why}")
            }
            ProblemKind::BadAdd { id, why } => write!(f, "`{id}` was not added: {why}"),
        }
    }
}

impl std::fmt::Display for ResolveProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.host {
            Some(h) => write!(f, "{h}: {}", self.kind),
            None => write!(f, "{}", self.kind),
        }
    }
}

/// Where a resolved entity is from, when it is not an entity of the scene itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inside {
    /// The instance entity of the scene being resolved it is inside (`None`: the scene is a
    /// variant and the entity is of its base chain).
    pub host: Option<String>,
    /// The address of the entity from the instance's root: `["crystal"]`, `["crystal", "lens"]`,
    /// `["root"]` for the root of a variant.
    pub path: Vec<String>,
}

/// A scene with its instances resolved.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// The flat scene: instance entities are expanded in place.
    pub scene: Scene,
    /// What went wrong.
    pub problems: Vec<ResolveProblem>,
    /// Every scene that was read to get here (what a change in must resolve again).
    pub deps: Vec<String>,
    /// Entities that are inside an instance or a variant, by resolved id.
    pub inside: HashMap<String, Inside>,
}

impl Resolved {
    /// Whether the scene has nothing to resolve (no instances, no base).
    pub fn is_plain(&self) -> bool {
        self.inside.is_empty() && self.deps.is_empty()
    }

    /// The problems of an instance.
    pub fn problems_of<'a>(
        &'a self,
        host: &'a str,
    ) -> impl Iterator<Item = &'a ResolveProblem> + 'a {
        self.problems
            .iter()
            .filter(move |p| p.host.as_deref() == Some(host))
    }
}

// ---- the flat form --------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct FComp {
    ty: String,
    value: Value,
    /// Filled only when tracking.
    layers: Vec<Layer>,
}

#[derive(Clone, Debug)]
struct FEnt {
    id: String,
    name: String,
    parent: Option<String>,
    locked: bool,
    comps: Vec<FComp>,
    /// Set on the root of a nested instance: what the file said.
    instance: Option<Instance>,
}

#[derive(Clone, Debug)]
struct Seal {
    key: String,
    component: Option<String>,
    field: Vec<String>,
    param: Option<String>,
    by: String,
}

/// A prefab (or a variant) resolved into entities with ids relative to its root.
#[derive(Clone, Debug, Default)]
struct Flat {
    ents: Vec<FEnt>,
    root: String,
    params: Vec<Param>,
    seals: Vec<Seal>,
    chain: Vec<Link>,
    /// Problems found building it: they belong to whoever uses it.
    problems: Vec<ProblemKind>,
}

impl Flat {
    fn index(&self) -> HashMap<String, usize> {
        let mut m = HashMap::with_capacity(self.ents.len());
        for (i, e) in self.ents.iter().enumerate() {
            m.entry(e.id.clone()).or_insert(i);
        }
        m
    }

    fn find_root(&mut self) {
        self.root = self
            .ents
            .iter()
            .find(|e| e.parent.is_none())
            .map(|e| e.id.clone())
            .unwrap_or_default();
    }

    /// The key of an entity path in this flat: the dotted path, with `root` for the root.
    fn key(&self, path: &[String], index: &HashMap<String, usize>) -> String {
        let key = path.join(".");
        if path.first().map(String::as_str) == Some(ROOT) && !index.contains_key(&key) {
            let mut k = self.root.clone();
            for p in &path[1..] {
                k.push('.');
                k.push_str(p);
            }
            return k;
        }
        key
    }

    fn sealed_by(
        &self,
        key: &str,
        component: Option<&str>,
        field: &[String],
        param: Option<&str>,
    ) -> Option<&str> {
        self.seals.iter().find_map(|s| {
            let hit = match (&s.param, param) {
                (Some(a), Some(b)) => a == b,
                (Some(_), None) | (None, Some(_)) => false,
                (None, None) => {
                    s.key == key
                        && match (&s.component, component) {
                            (None, _) => true,
                            (Some(_), None) => false,
                            (Some(sc), Some(c)) => same_type(sc, c) && field.starts_with(&s.field),
                        }
                }
            };
            hit.then_some(s.by.as_str())
        })
    }
}

/// The id an entity of a nested prefab has once it is inside the instance `inst`.
fn mapped(inst: &str, root: &str, id: &str) -> String {
    if id == root {
        inst.to_string()
    } else {
        format!("{inst}.{id}")
    }
}

type Expanded = (Vec<FEnt>, Vec<Seal>, Vec<ProblemKind>);

struct Engine<'a> {
    loader: &'a dyn SceneLoader,
    track: bool,
    flats: HashMap<String, Result<Arc<Flat>, ProblemKind>>,
    stack: Vec<String>,
    deps: BTreeSet<String>,
}

impl<'a> Engine<'a> {
    fn new(loader: &'a dyn SceneLoader, track: bool) -> Self {
        Self {
            loader,
            track,
            flats: HashMap::new(),
            stack: Vec::new(),
            deps: BTreeSet::new(),
        }
    }

    /// The flat of the scene at `path` (cached; a failure is cached too).
    fn flat(&mut self, path: &str) -> Result<Arc<Flat>, ProblemKind> {
        if let Some(i) = self.stack.iter().position(|p| p == path) {
            let mut chain: Vec<String> = self.stack[i..].to_vec();
            chain.push(path.to_string());
            return Err(ProblemKind::Cycle { chain });
        }
        if self.stack.len() >= MAX_DEPTH {
            return Err(ProblemKind::Cycle {
                chain: self.stack.clone(),
            });
        }
        if let Some(r) = self.flats.get(path) {
            return r.clone();
        }
        self.deps.insert(path.to_string());
        let r = match self.loader.load(path) {
            Err(why) => Err(ProblemKind::Missing {
                of: path.to_string(),
                why,
            }),
            Ok(scene) => {
                self.stack.push(path.to_string());
                let r = self.build(&scene, Src::File(path.to_string()), path);
                self.stack.pop();
                r.map(Arc::new)
            }
        };
        // A cycle depends on where it was found: do not remember it for the next caller.
        if !matches!(r, Err(ProblemKind::Cycle { .. })) {
            self.flats.insert(path.to_string(), r.clone());
        }
        r
    }

    /// Builds the flat of `scene`, which is the scene at `path`.
    fn build(&mut self, scene: &Scene, src: Src, path: &str) -> Result<Flat, ProblemKind> {
        let mut flat = match &scene.base {
            Some(base) => (*self.flat(base)?).clone(),
            None => Flat::default(),
        };
        flat.chain.push(Link {
            path: path.to_string(),
            role: scene.role,
            name: scene.name.clone(),
        });
        // The scene's own entities: plain, or instances expanded in place.
        let mut own = Flat::default();
        let mut inner = Vec::new();
        for e in &scene.entities {
            self.push_entity(&mut own, e, &src, &mut inner);
        }
        flat.problems.extend(inner);
        flat.ents.extend(own.ents);
        flat.seals.extend(own.seals);
        if flat.root.is_empty() {
            flat.find_root();
        }
        let mut problems = Vec::new();
        self.apply(&mut flat, &scene.patch, &src, &mut problems);
        flat.problems.extend(problems);
        flat.params.extend(scene.expose.iter().cloned());
        // Seals bind what is above this scene, so they come after its own patch.
        let index = flat.index();
        for a in &scene.sealed {
            let seal = match a {
                Address::Param(n) => Seal {
                    key: String::new(),
                    component: None,
                    field: Vec::new(),
                    param: Some(n.clone()),
                    by: path.to_string(),
                },
                Address::Path {
                    entity,
                    component,
                    field,
                } => Seal {
                    key: flat.key(entity, &index),
                    component: component.clone(),
                    field: field.clone(),
                    param: None,
                    by: path.to_string(),
                },
            };
            flat.seals.push(seal);
        }
        Ok(flat)
    }

    /// Adds `e` to `flat`: an entity as it is, or an instance expanded.
    fn push_entity(
        &mut self,
        flat: &mut Flat,
        e: &SceneEntity,
        src: &Src,
        problems: &mut Vec<ProblemKind>,
    ) {
        let Some(inst) = &e.instance else {
            flat.ents.push(self.plain(e, src));
            return;
        };
        match self.expand(e, inst, src) {
            Ok((ents, seals, inner)) => {
                flat.ents.extend(ents);
                flat.seals.extend(seals);
                problems.extend(inner);
            }
            Err(kind) => {
                // The instance stays as a leaf so the hierarchy still shows it.
                problems.push(kind);
                let mut leaf = self.plain(e, src);
                leaf.instance = Some(inst.clone());
                flat.ents.push(leaf);
            }
        }
    }

    fn plain(&self, e: &SceneEntity, src: &Src) -> FEnt {
        FEnt {
            id: e.id.clone(),
            name: e.name.clone(),
            parent: e.parent.clone(),
            locked: e.locked,
            comps: e
                .components
                .iter()
                .map(|c| self.comp(&c.ty, &c.value, src))
                .collect(),
            instance: None,
        }
    }

    fn comp(&self, ty: &str, value: &Value, src: &Src) -> FComp {
        FComp {
            ty: ty.to_string(),
            value: value.clone(),
            layers: if self.track {
                vec![Layer {
                    src: src.clone(),
                    value: value.clone(),
                }]
            } else {
                Vec::new()
            },
        }
    }

    /// Expands the instance entity `e`: the prefab's entities with the patch applied, ids mapped
    /// into the instance (the root is `e` itself). Returns them with the seals and the problems of
    /// the chain.
    fn expand(
        &mut self,
        e: &SceneEntity,
        inst: &Instance,
        src: &Src,
    ) -> Result<Expanded, ProblemKind> {
        let child = self.flat(&inst.of)?;
        let mut f = (*child).clone();
        let inherited = std::mem::take(&mut f.problems);
        // Components written on the instance entity itself replace the root's.
        let mut patch = inst.patch.clone();
        for c in e.components.iter().rev() {
            patch.sets.insert(
                0,
                (
                    Address::component(&[ROOT.to_string()], &c.ty),
                    c.value.clone(),
                ),
            );
        }
        let mut problems = inherited;
        self.apply(&mut f, &patch, src, &mut problems);
        let root = f.root.clone();
        let mut ents = Vec::with_capacity(f.ents.len());
        for mut fe in f.ents {
            let was_root = fe.id == root;
            fe.id = mapped(&e.id, &root, &fe.id);
            fe.parent = match (&fe.parent, was_root) {
                (_, true) => e.parent.clone(),
                (Some(p), false) => Some(mapped(&e.id, &root, p)),
                // Another root of a prefab with several: under the instance.
                (None, false) => Some(e.id.clone()),
            };
            if was_root {
                fe.name = e.name.clone();
                fe.locked = e.locked;
                fe.instance = Some(inst.clone());
            }
            ents.push(fe);
        }
        let seals = f
            .seals
            .into_iter()
            .map(|mut s| {
                if s.param.is_none() {
                    s.key = mapped(&e.id, &root, &s.key);
                }
                s
            })
            .collect();
        Ok((ents, seals, problems))
    }

    /// Applies `patch` over `flat`, whose ids are relative to its root.
    fn apply(
        &mut self,
        flat: &mut Flat,
        patch: &Patch,
        src: &Src,
        problems: &mut Vec<ProblemKind>,
    ) {
        let file = match src {
            Src::File(p) => Some(p.clone()),
            Src::Top => None,
        };
        // added: entities the chain does not have.
        for a in &patch.added {
            let index = flat.index();
            if index.contains_key(&a.id) {
                problems.push(ProblemKind::BadAdd {
                    id: a.id.clone(),
                    why: "the id is taken".into(),
                });
                continue;
            }
            let parent = match a.parent.as_deref() {
                None => Some(flat.root.clone()),
                Some(p) => {
                    let path: Vec<String> = p.split('.').map(String::from).collect();
                    let key = flat.key(&path, &index);
                    if index.contains_key(&key) {
                        Some(key)
                    } else {
                        problems.push(ProblemKind::BadAdd {
                            id: a.id.clone(),
                            why: format!("the parent `{p}` is not there"),
                        });
                        continue;
                    }
                }
            };
            let mut added = a.clone();
            added.parent = parent.filter(|p| !p.is_empty());
            let mut tmp = Flat::default();
            self.push_entity(&mut tmp, &added, src, problems);
            flat.ents.extend(tmp.ents);
            flat.seals.extend(tmp.seals);
            if flat.root.is_empty() {
                flat.find_root();
            }
        }
        // set
        for (addr, value) in &patch.sets {
            match addr {
                Address::Param(name) => {
                    if let Some(by) = flat.sealed_by("", None, &[], Some(name)) {
                        problems.push(ProblemKind::Sealed {
                            address: addr.clone(),
                            by: by.to_string(),
                        });
                        continue;
                    }
                    let Some(p) = flat.params.iter().find(|p| &p.name == name).cloned() else {
                        problems.push(ProblemKind::Orphan {
                            address: addr.clone(),
                            in_file: file.clone(),
                        });
                        continue;
                    };
                    let mut inner = Vec::new();
                    for b in &p.binds {
                        self.set_one(flat, b, value, src, &mut inner);
                    }
                    // A bind that is gone makes the parameter's line the orphan: that is the line
                    // in the file (and the one a clean-up removes).
                    let mut said = false;
                    for kind in inner {
                        match kind {
                            ProblemKind::Orphan { in_file, .. } => {
                                if !std::mem::replace(&mut said, true) {
                                    problems.push(ProblemKind::Orphan {
                                        address: addr.clone(),
                                        in_file,
                                    });
                                }
                            }
                            other => problems.push(other),
                        }
                    }
                }
                Address::Path { .. } => self.set_one(flat, addr, value, src, problems),
            }
        }
        // removed
        for addr in &patch.removed {
            let Address::Path {
                entity,
                component,
                field,
            } = addr
            else {
                continue;
            };
            let index = flat.index();
            let key = flat.key(entity, &index);
            if let Some(by) = flat.sealed_by(&key, component.as_deref(), field, None) {
                problems.push(ProblemKind::Sealed {
                    address: addr.clone(),
                    by: by.to_string(),
                });
                continue;
            }
            let Some(&i) = index.get(&key) else {
                problems.push(ProblemKind::Orphan {
                    address: addr.clone(),
                    in_file: file.clone(),
                });
                continue;
            };
            match component {
                Some(c) if field.is_empty() => {
                    let comps = &mut flat.ents[i].comps;
                    match comps.iter().position(|x| same_type(&x.ty, c)) {
                        Some(n) => {
                            comps.remove(n);
                        }
                        None => problems.push(ProblemKind::Orphan {
                            address: addr.clone(),
                            in_file: file.clone(),
                        }),
                    }
                }
                Some(_) => problems.push(ProblemKind::CannotSet {
                    address: addr.clone(),
                    why: "a field cannot be removed: revert it".into(),
                }),
                None => {
                    if flat.ents[i].id == flat.root {
                        problems.push(ProblemKind::CannotSet {
                            address: addr.clone(),
                            why: "the root cannot be removed".into(),
                        });
                        continue;
                    }
                    let mut gone = descendants(&flat.ents, &key);
                    gone.insert(key.clone());
                    flat.ents.retain(|e| !gone.contains(&e.id));
                }
            }
        }
    }

    fn set_one(
        &mut self,
        flat: &mut Flat,
        addr: &Address,
        value: &Value,
        src: &Src,
        problems: &mut Vec<ProblemKind>,
    ) {
        let file = match src {
            Src::File(p) => Some(p.clone()),
            Src::Top => None,
        };
        let Address::Path {
            entity,
            component,
            field,
        } = addr
        else {
            return;
        };
        let index = flat.index();
        let key = flat.key(entity, &index);
        if let Some(by) = flat.sealed_by(&key, component.as_deref(), field, None) {
            problems.push(ProblemKind::Sealed {
                address: addr.clone(),
                by: by.to_string(),
            });
            return;
        }
        let orphan = |problems: &mut Vec<ProblemKind>| {
            problems.push(ProblemKind::Orphan {
                address: addr.clone(),
                in_file: file.clone(),
            })
        };
        let Some(&i) = index.get(&key) else {
            return orphan(problems);
        };
        let Some(c) = component else {
            problems.push(ProblemKind::CannotSet {
                address: addr.clone(),
                why: "it names an entity, not a field".into(),
            });
            return;
        };
        let track = self.track;
        let pos = flat.ents[i].comps.iter().position(|x| same_type(&x.ty, c));
        if field.is_empty() {
            // A whole component: replaces, or adds.
            match pos {
                Some(n) => {
                    let comp = &mut flat.ents[i].comps[n];
                    comp.value = value.clone();
                    if track {
                        comp.layers.push(Layer {
                            src: src.clone(),
                            value: value.clone(),
                        });
                    }
                }
                None => {
                    let comp = self.comp(c, value, src);
                    flat.ents[i].comps.push(comp);
                }
            }
            return;
        }
        let Some(n) = pos else {
            return orphan(problems);
        };
        let comp = &mut flat.ents[i].comps[n];
        match set_at(&mut comp.value, field, value.clone()) {
            Ok(()) => {
                if track {
                    let mut sparse = Value::Unit;
                    let _ = set_at(&mut sparse, field, value.clone());
                    comp.layers.push(Layer {
                        src: src.clone(),
                        value: sparse,
                    });
                }
            }
            Err(e) => problems.push(ProblemKind::CannotSet {
                address: addr.clone(),
                why: e.0,
            }),
        }
    }
}

fn descendants(ents: &[FEnt], id: &str) -> HashSet<String> {
    let mut gone: HashSet<String> = HashSet::new();
    let mut grew = true;
    while grew {
        grew = false;
        for e in ents {
            if gone.contains(&e.id) {
                continue;
            }
            if let Some(p) = &e.parent
                && (p == id || gone.contains(p))
            {
                gone.insert(e.id.clone());
                grew = true;
            }
        }
    }
    gone
}

// ---- the public entry points ---------------------------------------------------------------

/// Resolves `host`: every instance entity is expanded into the prefab's entities with the patch
/// applied; a variant (a scene with a `base`) is its base chain with its own patch on top.
pub fn resolve(host: &Scene, loader: &dyn SceneLoader) -> Resolved {
    run(host, loader, false, None).0
}

/// Resolves to look at one entity: like [`resolve`], but keeps the layers of every component of
/// the instance the entity `id` is in, and returns [`Inspected`] for it.
pub fn inspect(host: &Scene, id: &str, loader: &dyn SceneLoader) -> Option<Inspected> {
    // Only the instance the entity is in is worth the tracking.
    let first = id.split('.').next().unwrap_or(id);
    let only = host
        .get(first)
        .filter(|e| e.instance.is_some())
        .map(|_| first.to_string());
    let (resolved, ents) = run(host, loader, true, only.as_deref());
    let ent = ents.into_iter().find(|e| e.id == id)?;
    let entity = resolved.scene.get(id)?.clone();
    let of = match &only {
        Some(o) => host
            .get(o)
            .and_then(|e| e.instance.as_ref())
            .map(|i| i.of.clone()),
        None => host.base.clone(),
    };
    let (chain, params) = match &of {
        Some(of) => {
            let mut eng = Engine::new(loader, false);
            match eng.flat(of) {
                Ok(f) => (f.chain.clone(), f.params.clone()),
                Err(_) => (Vec::new(), Vec::new()),
            }
        }
        None => (Vec::new(), Vec::new()),
    };
    Some(Inspected {
        entity,
        layers: ent.comps.into_iter().map(|c| (c.ty, c.layers)).collect(),
        chain,
        params,
        problems: resolved.problems,
    })
}

/// What Details shows for a resolved entity.
#[derive(Clone, Debug)]
pub struct Inspected {
    /// The entity as resolved.
    pub entity: SceneEntity,
    /// Each component's type and its layers, base-most first.
    pub layers: Vec<(String, Vec<Layer>)>,
    /// The chain of the instance (or of the variant's base), base-most first.
    pub chain: Vec<Link>,
    /// The parameters the instance's prefab exposes.
    pub params: Vec<Param>,
    /// The problems of the resolution.
    pub problems: Vec<ResolveProblem>,
}

impl Inspected {
    /// The layers of a component.
    pub fn layers_of(&self, ty: &str) -> &[Layer] {
        self.layers
            .iter()
            .find(|(t, _)| same_type(t, ty))
            .map(|(_, l)| l.as_slice())
            .unwrap_or(&[])
    }
}

/// The chain behind `of`: the scenes the instance's prefab is made of, base-most first.
pub fn chain_of(of: &str, loader: &dyn SceneLoader) -> Result<Vec<Link>, ProblemKind> {
    let mut eng = Engine::new(loader, false);
    eng.flat(of).map(|f| f.chain.clone())
}

/// What the chain behind `of` seals, as addresses in the prefab's own space (`root` is its root),
/// each with the scene that sealed it.
pub fn seals_of(of: &str, loader: &dyn SceneLoader) -> Vec<(Address, String)> {
    let mut eng = Engine::new(loader, false);
    let Ok(f) = eng.flat(of) else {
        return Vec::new();
    };
    f.seals
        .iter()
        .map(|s| {
            if let Some(p) = &s.param {
                return (Address::Param(p.clone()), s.by.clone());
            }
            let entity: Vec<String> = if s.key == f.root {
                vec![ROOT.to_string()]
            } else {
                s.key.split('.').map(String::from).collect()
            };
            (
                Address::Path {
                    entity,
                    component: s.component.clone(),
                    field: s.field.clone(),
                },
                s.by.clone(),
            )
        })
        .collect()
}

/// The parameters a prefab (or variant) exposes, with those of its base chain.
pub fn params_of(of: &str, loader: &dyn SceneLoader) -> Vec<Param> {
    let mut eng = Engine::new(loader, false);
    eng.flat(of).map(|f| f.params.clone()).unwrap_or_default()
}

/// Whether making `host_path` contain (an instance of) `of` would close a loop: `of` reaches
/// `host_path` through its variants and its own instances.
pub fn would_cycle(host_path: &str, of: &str, loader: &dyn SceneLoader) -> bool {
    let mut seen = HashSet::new();
    let mut todo = vec![of.to_string()];
    while let Some(p) = todo.pop() {
        if p == host_path {
            return true;
        }
        if !seen.insert(p.clone()) {
            continue;
        }
        let Ok(scene) = loader.load(&p) else { continue };
        todo.extend(scene.base.iter().cloned());
        let mut instances = |e: &SceneEntity| {
            if let Some(i) = &e.instance {
                todo.push(i.of.clone());
                for a in &i.patch.added {
                    todo.extend(a.instance.iter().map(|i| i.of.clone()));
                }
            }
        };
        scene.entities.iter().for_each(&mut instances);
        scene.patch.added.iter().for_each(&mut instances);
    }
    false
}

fn run(
    host: &Scene,
    loader: &dyn SceneLoader,
    track: bool,
    only: Option<&str>,
) -> (Resolved, Vec<FEnt>) {
    let has_instances = host.entities.iter().any(|e| e.instance.is_some());
    if !has_instances && host.base.is_none() {
        return (
            Resolved {
                scene: host.clone(),
                ..Resolved::default()
            },
            Vec::new(),
        );
    }
    let mut eng = Engine::new(loader, track);
    let mut problems: Vec<ResolveProblem> = Vec::new();
    let mut inside: HashMap<String, Inside> = HashMap::new();
    let mut ents: Vec<FEnt> = Vec::new();
    let mut out = Scene {
        entities: Vec::new(),
        ..host.clone()
    };
    // A variant opened by itself: its base chain with the scene's patch on top, as the scene.
    if let Some(base) = &host.base {
        let mut flat = match eng.flat(base) {
            Ok(f) => (*f).clone(),
            Err(kind) => {
                problems.push(ResolveProblem { host: None, kind });
                Flat::default()
            }
        };
        let inherited = std::mem::take(&mut flat.problems);
        let mut own = inherited;
        eng.apply(&mut flat, &host.patch, &Src::Top, &mut own);
        problems.extend(
            own.into_iter()
                .map(|kind| ResolveProblem { host: None, kind }),
        );
        let root = flat.root.clone();
        for e in &flat.ents {
            let path: Vec<String> = if e.id == root {
                vec![ROOT.to_string()]
            } else {
                e.id.split('.').map(String::from).collect()
            };
            inside.insert(e.id.clone(), Inside { host: None, path });
        }
        ents.extend(flat.ents);
    }
    for e in &host.entities {
        let Some(inst) = &e.instance else {
            ents.push(eng.plain(e, &Src::Top));
            continue;
        };
        if only.is_some_and(|o| o != e.id) {
            // Not the one being inspected: a leaf is enough.
            let mut leaf = eng.plain(e, &Src::Top);
            leaf.instance = Some(inst.clone());
            ents.push(leaf);
            continue;
        }
        match eng.expand(e, inst, &Src::Top) {
            Ok((xs, _seals, probs)) => {
                for x in &xs {
                    if x.id != e.id {
                        let rel: Vec<String> = x.id[e.id.len() + 1..]
                            .split('.')
                            .map(String::from)
                            .collect();
                        inside.insert(
                            x.id.clone(),
                            Inside {
                                host: Some(e.id.clone()),
                                path: rel,
                            },
                        );
                    }
                }
                problems.extend(probs.into_iter().map(|kind| ResolveProblem {
                    host: Some(e.id.clone()),
                    kind,
                }));
                ents.extend(xs);
            }
            Err(kind) => {
                problems.push(ResolveProblem {
                    host: Some(e.id.clone()),
                    kind,
                });
                let mut leaf = eng.plain(e, &Src::Top);
                leaf.instance = Some(inst.clone());
                ents.push(leaf);
            }
        }
    }
    out.entities = ents.iter().map(to_entity).collect();
    (
        Resolved {
            scene: out,
            problems,
            deps: eng.deps.into_iter().collect(),
            inside,
        },
        if track { ents } else { Vec::new() },
    )
}

fn to_entity(e: &FEnt) -> SceneEntity {
    SceneEntity {
        id: e.id.clone(),
        name: e.name.clone(),
        parent: e.parent.clone(),
        locked: e.locked,
        components: e
            .comps
            .iter()
            .map(|c| ComponentData {
                ty: c.ty.clone(),
                value: c.value.clone(),
            })
            .collect(),
        instance: e.instance.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFAB: &str = r#"(
        version: 1, role: Prefab, name: "Crystal Pedestal",
        expose: [
            ( name: "tint", ty: Color, doc: "Crystal and glow colour",
              binds: ["crystal:CrystalLook.tint", "glow:PointLight.color"] ),
            ( name: "pulse_period", ty: Float, range: (0.2, 8.0), unit: "s", binds: ["crystal:Pulse.period"] ),
        ],
        sealed: [ "base:Mesh3d" ],
        entities: [
            ( id: "base", name: "Base", components: { "Mesh3d": "models/pedestal.glb#Mesh0", "Transform": ( translation: (0.0, 1.0, 0.0) ) } ),
            ( id: "crystal", name: "Crystal", parent: "base",
              components: {
                  "CrystalLook": ( tint: (1.0, 1.0, 1.0, 1.0), facets: 6 ),
                  "Pulse": ( period: 2.0 ),
              } ),
            ( id: "glow", name: "Glow", parent: "crystal", components: { "PointLight": ( intensity: 4000.0, range: 6.0, color: (1.0, 1.0, 1.0, 1.0) ) } ),
            ( id: "sparkles", name: "Sparkles", parent: "crystal", components: { "VfxPlayer": ( looping: true ) } ),
        ],
    )"#;

    const RED: &str = r#"(
        version: 1, role: Variant, name: "Crystal Pedestal (red)",
        base: "prefabs/pedestal.prefab.ron",
        overrides: { "$tint": (1.0, 0.25, 0.3, 1.0), "sparkles:VfxPlayer.looping": false },
    )"#;

    const HALL: &str = r#"(
        version: 1, role: Level, name: "Hall",
        entities: [
            ( id: "sun", name: "Sun", components: { "DirectionalLight": ( illuminance: 11000.0 ) } ),
            ( id: "pedestal_a", name: "Pedestal A", parent: "sun", of: "prefabs/pedestal_red.prefab.ron",
              at: ( translation: (4.0, 0.0, -2.0) ),
              overrides: { "$pulse_period": 1.4, "glow:PointLight.intensity": 9000.0 },
              removed: [ "sparkles" ] ),
            ( id: "pedestal_b", name: "Pedestal B", of: "prefabs/pedestal.prefab.ron" ),
        ],
    )"#;

    fn loader() -> MemLoader {
        let mut l = MemLoader::new();
        l.add("prefabs/pedestal.prefab.ron", PREFAB)
            .add("prefabs/pedestal_red.prefab.ron", RED);
        l
    }

    fn hall() -> Scene {
        crate::format::read(HALL).unwrap()
    }

    fn comp<'a>(s: &'a Scene, id: &str, ty: &str) -> Option<&'a Value> {
        s.get(id)?.component(ty).map(|c| &c.value)
    }

    fn f(p: &str) -> Vec<String> {
        vec![p.to_string()]
    }

    #[test]
    fn an_instance_is_its_chain_with_the_patch_applied() {
        let l = loader();
        let r = resolve(&hall(), &l);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let s = &r.scene;
        // The instance is the prefab's root; the rest are `pedestal_a.<id>`.
        let ids: Vec<&str> = s.entities.iter().map(|e| e.id.as_str()).collect();
        assert!(ids.contains(&"pedestal_a") && ids.contains(&"pedestal_a.crystal"));
        assert!(ids.contains(&"pedestal_a.glow") && ids.contains(&"pedestal_b.sparkles"));
        // `removed: sparkles` took the sparkles (and nothing else) from `a`.
        assert!(!ids.contains(&"pedestal_a.sparkles"));
        assert_eq!(s.get("pedestal_a").unwrap().name, "Pedestal A");
        assert_eq!(s.get("pedestal_a").unwrap().parent.as_deref(), Some("sun"));
        assert_eq!(
            s.get("pedestal_a.crystal").unwrap().parent.as_deref(),
            Some("pedestal_a")
        );
        // The root's `at` merged into the prefab's own transform: the rest is kept.
        let t = comp(s, "pedestal_a", "Transform").unwrap();
        assert_eq!(t.to_ron(), "(translation: (4.0, 0.0, -2.0))");
        // The prefab is untouched by the instance; the variant's `$tint` reached two fields.
        assert_eq!(
            comp(s, "pedestal_b", "Transform").unwrap().to_ron(),
            "(translation: (0.0, 1.0, 0.0))"
        );
        let red = "(1.0, 0.25, 0.3, 1.0)";
        assert_eq!(
            comp(s, "pedestal_a.crystal", "CrystalLook")
                .unwrap()
                .field("tint")
                .unwrap()
                .to_ron(),
            red
        );
        assert_eq!(
            comp(s, "pedestal_a.glow", "PointLight")
                .unwrap()
                .field("color")
                .unwrap()
                .to_ron(),
            red
        );
        // The instance's own override and its parameter.
        assert_eq!(
            comp(s, "pedestal_a.glow", "PointLight")
                .unwrap()
                .field("intensity"),
            Some(&Value::Float(9000.0))
        );
        assert_eq!(
            comp(s, "pedestal_a.crystal", "Pulse")
                .unwrap()
                .field("period"),
            Some(&Value::Float(1.4))
        );
        // `b` is the plain prefab: white, 2 s.
        assert_eq!(
            comp(s, "pedestal_b.crystal", "Pulse")
                .unwrap()
                .field("period"),
            Some(&Value::Float(2.0))
        );
        // Where things are from, for the Studio.
        assert_eq!(
            r.inside["pedestal_a.glow"],
            Inside {
                host: Some("pedestal_a".into()),
                path: vec!["glow".into()]
            }
        );
        assert!(!r.inside.contains_key("pedestal_a"));
        assert!(r.deps.contains(&"prefabs/pedestal.prefab.ron".to_string()));
        assert!(s.get("pedestal_a").unwrap().instance.is_some());
    }

    #[test]
    fn a_variant_opened_by_itself_is_its_base_with_its_patch() {
        let l = loader();
        let red = crate::format::read(RED).unwrap();
        let r = resolve(&red, &l);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let s = &r.scene;
        assert_eq!(s.entities.len(), 4);
        assert_eq!(
            comp(s, "crystal", "CrystalLook")
                .unwrap()
                .field("tint")
                .unwrap()
                .to_ron(),
            "(1.0, 0.25, 0.3, 1.0)"
        );
        assert_eq!(r.inside["glow"].path, ["glow"]);
        assert_eq!(r.inside["base"].path, ["root"]);
        assert_eq!(r.inside["base"].host, None);
        // Its own patch is the top layer there.
        let ins = inspect(&red, "crystal", &l).unwrap();
        assert_eq!(
            source_of(ins.layers_of("CrystalLook"), &f("tint")),
            Source::Overridden
        );
        assert_eq!(
            source_of(ins.layers_of("CrystalLook"), &f("facets")),
            Source::Inherited("prefabs/pedestal.prefab.ron".into())
        );
    }

    #[test]
    fn sources_say_inherited_overridden_or_default() {
        let l = loader();
        let ins = inspect(&hall(), "pedestal_a.glow", &l).unwrap();
        let light = ins.layers_of("PointLight");
        assert_eq!(source_of(light, &f("intensity")), Source::Overridden);
        assert_eq!(
            source_of(light, &f("color")),
            Source::Inherited("prefabs/pedestal_red.prefab.ron".into()),
            "the variant's $tint set it"
        );
        assert_eq!(
            source_of(light, &f("range")),
            Source::Inherited("prefabs/pedestal.prefab.ron".into())
        );
        assert_eq!(source_of(light, &f("shadows")), Source::Default);
        // A revert goes back to what is below.
        assert_eq!(
            below_top(light, &f("intensity")),
            Some(Value::Float(4000.0))
        );
        assert_eq!(below_top(light, &f("shadows")), None);
        assert_eq!(
            effective(light, &f("intensity")),
            Some(Value::Float(9000.0))
        );
        // The chain, base first, and what the prefab exposes.
        let names: Vec<&str> = ins.chain.iter().map(|l| l.path.as_str()).collect();
        assert_eq!(
            names,
            [
                "prefabs/pedestal.prefab.ron",
                "prefabs/pedestal_red.prefab.ron"
            ]
        );
        assert_eq!(ins.params.len(), 2);
        // The root of the instance is the placement.
        let root = inspect(&hall(), "pedestal_a", &l).unwrap();
        assert_eq!(
            source_of(root.layers_of("Transform"), &f("translation")),
            Source::Overridden
        );
    }

    #[test]
    fn a_sealed_field_refuses_the_override_and_says_who_sealed_it() {
        let l = loader();
        let mut h = hall();
        h.entities[1].instance.as_mut().unwrap().patch.sets.push((
            Address::parse("base:Mesh3d").unwrap(),
            Value::str("models/other.glb#Mesh0"),
        ));
        let r = resolve(&h, &l);
        assert!(
            r.problems.iter().any(|p| matches!(&p.kind,
            ProblemKind::Sealed { by, .. } if by == "prefabs/pedestal.prefab.ron")
                && p.host.as_deref() == Some("pedestal_a")),
            "{:?}",
            r.problems
        );
        assert_eq!(
            comp(&r.scene, "pedestal_a", "Mesh3d").unwrap(),
            &Value::str("models/pedestal.glb#Mesh0")
        );
    }

    #[test]
    fn an_override_of_something_that_is_gone_is_an_orphan_and_stays_in_the_file() {
        let l = loader();
        let mut h = hall();
        let patch = &mut h.entities[2].instance.as_mut().unwrap().patch;
        patch
            .sets
            .push((Address::parse("ghost:Light.x").unwrap(), Value::Int(1)));
        patch
            .sets
            .push((Address::parse("crystal:Gone.x").unwrap(), Value::Int(1)));
        patch.removed.push(Address::parse("nothing").unwrap());
        let r = resolve(&h, &l);
        let orphans: Vec<_> = r
            .problems_of("pedestal_b")
            .filter(|p| matches!(p.kind, ProblemKind::Orphan { .. }))
            .collect();
        assert_eq!(orphans.len(), 3, "{:?}", r.problems);
        // Everything else resolved.
        assert!(r.scene.get("pedestal_b.crystal").is_some());
    }

    #[test]
    fn a_whole_component_set_adds_the_component_and_added_makes_an_entity() {
        let l = loader();
        let mut h = hall();
        let patch = &mut h.entities[2].instance.as_mut().unwrap().patch;
        patch.sets.push((
            Address::parse("crystal:Glint").unwrap(),
            Value::Struct(None, vec![("size".into(), Value::Float(2.0))]),
        ));
        patch.added.push(SceneEntity {
            id: "label".into(),
            name: "Label".into(),
            parent: Some("root".into()),
            locked: false,
            components: vec![ComponentData {
                ty: "Name".into(),
                value: Value::str("B"),
            }],
            instance: None,
        });
        let r = resolve(&h, &l);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert!(comp(&r.scene, "pedestal_b.crystal", "Glint").is_some());
        let label = r.scene.get("pedestal_b.label").unwrap();
        assert_eq!(label.parent.as_deref(), Some("pedestal_b"));
        // A taken id and a missing parent are refused, reported.
        let patch = &mut h.entities[2].instance.as_mut().unwrap().patch;
        let first = patch.added[0].clone();
        patch.added.push(first.clone());
        patch.added.push(SceneEntity {
            id: "other".into(),
            parent: Some("gone".into()),
            ..first
        });
        let r = resolve(&h, &l);
        assert_eq!(
            r.problems
                .iter()
                .filter(|p| matches!(p.kind, ProblemKind::BadAdd { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn a_missing_prefab_is_reported_and_the_instance_stays_as_a_leaf() {
        let l = loader();
        let mut h = hall();
        h.entities[2].instance.as_mut().unwrap().of = "prefabs/nope.prefab.ron".into();
        let r = resolve(&h, &l);
        assert!(r.problems.iter().any(|p| matches!(&p.kind,
            ProblemKind::Missing { of, .. } if of.ends_with("nope.prefab.ron"))
            && p.host.as_deref() == Some("pedestal_b")));
        let b = r.scene.get("pedestal_b").unwrap();
        assert!(b.instance.is_some(), "still in the hierarchy");
    }

    #[test]
    fn cycles_are_found_through_instances_and_through_variants() {
        let mut l = MemLoader::new();
        // a contains b; b contains a.
        l.add(
            "a.scene.ron",
            r#"( entities: [ ( id: "x", name: "X", of: "b.scene.ron" ) ] )"#,
        )
        .add(
            "b.scene.ron",
            r#"( entities: [ ( id: "y", name: "Y", of: "a.scene.ron" ) ] )"#,
        )
        // v1 and v2 are each other's base.
        .add("v1.scene.ron", r#"( role: Variant, base: "v2.scene.ron" )"#)
        .add("v2.scene.ron", r#"( role: Variant, base: "v1.scene.ron" )"#)
        .add(
            "self.scene.ron",
            r#"( entities: [ ( id: "me", name: "Me", of: "self.scene.ron" ) ] )"#,
        );
        let host = crate::format::read(
            r#"( entities: [ ( id: "i", name: "I", of: "a.scene.ron" ), ( id: "j", name: "J", of: "v1.scene.ron" ), ( id: "k", name: "K", of: "self.scene.ron" ) ] )"#,
        )
        .unwrap();
        let r = resolve(&host, &l);
        let cycles: Vec<_> = r
            .problems
            .iter()
            .filter_map(|p| match &p.kind {
                ProblemKind::Cycle { chain } => Some((p.host.clone().unwrap(), chain.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(cycles.len(), 3, "{:?}", r.problems);
        assert!(
            cycles
                .iter()
                .any(|(h, c)| h == "i" && c.first() == c.last())
        );
        // The resolver terminated and the instances are leaves.
        assert!(r.scene.get("i").is_some() && r.scene.get("j").is_some());
        // And the check a Studio makes before it writes an instance.
        assert!(would_cycle("a.scene.ron", "b.scene.ron", &l));
        assert!(would_cycle("a.scene.ron", "a.scene.ron", &l));
        assert!(!would_cycle("c.scene.ron", "b.scene.ron", &l));
    }

    #[test]
    fn what_a_chain_seals_is_listed_with_who_sealed_it() {
        let l = loader();
        let seals = seals_of("prefabs/pedestal_red.prefab.ron", &l);
        assert_eq!(
            seals,
            vec![(
                Address::parse("root:Mesh3d").unwrap(),
                "prefabs/pedestal.prefab.ron".to_string()
            )]
        );
    }

    #[test]
    fn nested_prefabs_are_addressed_by_the_dotted_chain() {
        let mut l = loader();
        l.add(
            "prefabs/shrine.prefab.ron",
            r#"( role: Prefab, entities: [
                ( id: "floor", name: "Floor", components: { "Mesh3d": "f.glb" } ),
                ( id: "ped", name: "Ped", parent: "floor", of: "prefabs/pedestal.prefab.ron",
                  overrides: { "crystal:Pulse.period": 5.0 } ),
            ] )"#,
        );
        let host = crate::format::read(
            r#"( entities: [ ( id: "s", name: "S", of: "prefabs/shrine.prefab.ron",
                overrides: { "ped.glow:PointLight.range": 2.5, "ped:Transform.translation": (0.0, 0.0, 9.0) } ) ] )"#,
        )
        .unwrap();
        let r = resolve(&host, &l);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let s = &r.scene;
        assert_eq!(
            comp(s, "s.ped.crystal", "Pulse").unwrap().field("period"),
            Some(&Value::Float(5.0))
        );
        assert_eq!(
            comp(s, "s.ped.glow", "PointLight").unwrap().field("range"),
            Some(&Value::Float(2.5))
        );
        assert_eq!(s.get("s.ped").unwrap().parent.as_deref(), Some("s"));
        assert!(
            s.get("s.ped").unwrap().instance.is_some(),
            "a nested instance root shows as one"
        );
        assert_eq!(r.inside["s.ped.glow"].path, ["ped", "glow"]);
        // Provenance: the nested instance's own override is inherited from the shrine, the
        // outer one is the top.
        let ins = inspect(&host, "s.ped.crystal", &l).unwrap();
        assert_eq!(
            source_of(ins.layers_of("Pulse"), &f("period")),
            Source::Inherited("prefabs/shrine.prefab.ron".into())
        );
        let ins = inspect(&host, "s.ped.glow", &l).unwrap();
        assert_eq!(
            source_of(ins.layers_of("PointLight"), &f("range")),
            Source::Overridden
        );
    }

    #[test]
    fn a_big_scene_resolves_fast_and_shares_the_prefab_chain() {
        use std::fmt::Write as _;
        let l = loader();
        let mut text = String::from("( entities: [\n");
        for i in 0..1000 {
            let of = if i % 2 == 0 {
                "prefabs/pedestal_red.prefab.ron"
            } else {
                "prefabs/pedestal.prefab.ron"
            };
            let _ = writeln!(
                text,
                "( id: \"p{i}\", name: \"P{i}\", of: \"{of}\", at: ( translation: ({i}.0, 0.0, 0.0) ), overrides: {{ \"$pulse_period\": 1.5, \"glow:PointLight.intensity\": {i}.0 }} ),"
            );
        }
        text.push_str("] )");
        let host = crate::format::read(&text).unwrap();
        let t = std::time::Instant::now();
        let r = resolve(&host, &l);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        println!(
            "RESOLVE_BUDGET 1000 instances of a 4-entity prefab chain ({} entities): {ms:.1} ms",
            r.scene.entities.len()
        );
        assert_eq!(r.scene.entities.len(), 4000);
        assert!(r.problems.is_empty());
    }
}
