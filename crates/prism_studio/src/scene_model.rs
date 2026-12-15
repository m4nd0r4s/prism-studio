//! The scene's state in the Studio, and what the Hierarchy and Details ask of it (session S4).
//!
//! Everything here is plain Rust on top of [`prism_studio_core::scene`]: the **document is the
//! truth**, this module reads the scene from the active document, keeps the selection, the open
//! and closed rows and the search, and turns a [`SceneCmd`] into scene operations. The UI
//! (`scene_ui`) only sends commands and draws what is here, so the behaviour is tested with no
//! window (the tests below, and the scripted check on the real binary).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use prism_scene::resolve::{self, Inside, Link, MemLoader, ResolveProblem};
use prism_scene::spawn::SpawnReport;
use prism_scene::{Row, Scene, Value};
use prism_studio_core::instance::{self, Revert, SceneCache, Scope, Stamp, Target};
use prism_studio_core::scene::{self as ops, Place, SceneOpError};

use crate::commands::{Effect, toast_err, toast_ok};
use crate::model::Studio;

/// What the Hierarchy and the Details ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneCmd {
    /// Click on a row: select it (`extend`: add or remove, `range`: from the last click).
    Select {
        /// The entity.
        id: String,
        /// `Cmd`/`Ctrl`.
        extend: bool,
        /// `Shift`.
        range: bool,
    },
    /// Clear the selection.
    Deselect,
    /// Show where an entity is (its ancestors opened, scrolled into view, a pulse) without
    /// touching the selection (a click on a reference field, I9).
    Ping(String),
    /// Open or close a row.
    Toggle(String),
    /// The search text.
    Search(String),
    /// Make an entity (from a preset) under `parent` (`None`: at the root).
    Create {
        /// What kind.
        preset: Preset,
        /// Where; `None` means at the root.
        parent: Option<String>,
    },
    /// Start renaming a row (the row turns into a text field).
    BeginRename(String),
    /// Stop renaming without a change.
    EndRename,
    /// Rename an entity.
    Rename {
        /// The entity.
        id: String,
        /// The new name.
        name: String,
    },
    /// Move an entity.
    Reparent {
        /// The entity.
        id: String,
        /// The new parent (`None`: the root).
        parent: Option<String>,
        /// Where among the siblings.
        place: Place,
    },
    /// Delete the selection and what is under it.
    Delete,
    /// Duplicate the selection.
    Duplicate,
    /// Hide or show an entity.
    SetHidden {
        /// The entity.
        id: String,
        /// Hidden.
        hidden: bool,
    },
    /// Enable or disable an entity and its subtree (Bevy's `Disabled`; apart from the eye).
    SetEnabled {
        /// The entities (the selection).
        ids: Vec<String>,
        /// Enabled.
        enabled: bool,
    },
    /// A whole component set to `value` on each of `ids` that has it (Reset, Paste values), one
    /// undo step called `label`.
    SetComponent {
        /// The entities.
        ids: Vec<String>,
        /// The component.
        ty: String,
        /// Its new value.
        value: Value,
        /// The undo step's name.
        label: String,
    },
    /// A component added to each of `ids` that lacks it, one undo step.
    AddComponentTo {
        /// The entities.
        ids: Vec<String>,
        /// The type path.
        ty: String,
        /// The value it starts with.
        value: Value,
    },
    /// A component removed from each of `ids` that has it, one undo step.
    RemoveComponents {
        /// The entities.
        ids: Vec<String>,
        /// The component.
        ty: String,
    },
    /// One field set on several entities, one undo step (multi-edit, D1).
    SetFieldMany {
        /// The component.
        ty: String,
        /// The struct fields down to the value.
        path: Vec<String>,
        /// Each entity with the value it gets.
        edits: Vec<(String, Value)>,
        /// `Some(is_final)` while a control is dragged.
        gesture: Option<bool>,
        /// The undo step's name.
        label: String,
    },
    /// Paste the clipboard text: onto the component `ty` of the selection (`Some`), or as a new
    /// component (`None`).
    Paste {
        /// The section the paste was asked on.
        ty: Option<String>,
        /// The clipboard.
        text: String,
    },
    /// Lock or unlock an entity.
    SetLocked {
        /// The entity.
        id: String,
        /// Locked.
        locked: bool,
    },
    /// Add a component to the selected entity.
    AddComponent {
        /// The type path.
        ty: String,
        /// The value it starts with.
        value: Value,
    },
    /// Remove a component from the selected entity.
    RemoveComponent(String),
    /// Set a field of a component of the selected entity (`gesture`: the final flag of a drag).
    SetField {
        /// The entity.
        id: String,
        /// The component's type as written in the file.
        ty: String,
        /// The struct fields down to the value.
        path: Vec<String>,
        /// The new value.
        value: Value,
        /// `Some(is_final)` while a control is dragged.
        gesture: Option<bool>,
    },
    /// Open a scene as the one the Hierarchy shows.
    Show(String),
    /// Add an instance of the prefab at this asset path (under `parent`, or at the root).
    Instantiate {
        /// The prefab's asset path.
        of: String,
        /// Where; `None` means at the root.
        parent: Option<String>,
        /// The instance's position (a drop in the viewport, the camera's focus).
        at: Option<[f32; 3]>,
    },
    /// Make an entity from components (a texture dropped, a model dropped): the name, the
    /// `(type, value)` pairs, where it goes and where it is.
    CreateFrom {
        /// The entity's name.
        name: String,
        /// Its components.
        components: Vec<(String, Value)>,
        /// Under; `None` means at the root.
        parent: Option<String>,
        /// Its position.
        at: Option<[f32; 3]>,
    },
    /// **Make prefab from selection** (F2): the selected entities (and what is under them) become
    /// a new `.prefab.ron`, and one instance of it takes their place.
    MakePrefab,
    /// **Unpack** a prefab instance: it becomes plain entities.
    Unpack(String),
    /// Take overrides of an instance (or of something inside it) back.
    Revert {
        /// The entity (an instance, or inside one).
        id: String,
        /// What.
        what: Revert,
    },
    /// **Apply to prefab**: move overrides down the chain into the scene `link`.
    Apply {
        /// The entity.
        id: String,
        /// Which overrides.
        scope: Scope,
        /// The asset path of the link of the chain they move into.
        link: String,
    },
    /// Set an exposed parameter of an instance.
    SetParam {
        /// The instance.
        id: String,
        /// The parameter.
        name: String,
        /// Its value.
        value: Value,
        /// `Some(is_final)` while a control is dragged.
        gesture: Option<bool>,
    },
    /// Remove the overrides whose target is gone.
    CleanOrphans(String),
    /// **Make unique**: a material of its own (a child of the entity's material) for this one
    /// instance, referenced by an override.
    MakeUnique {
        /// The entity.
        id: String,
        /// The material component.
        comp: String,
    },
    /// Open the prefab or variant an instance is of, in a tab.
    OpenPrefab(String),
    /// Open or close a component's section in Details (`"<entity>/<component>"`).
    ToggleSection(String),
    /// The result of a gizmo drag: the new transform of every entity it moved, written as **one**
    /// undo step called `label` (S5).
    SetTransforms {
        /// The undo step's name.
        label: String,
        /// The entities and their new fields.
        edits: Vec<ops::TransformEdit>,
    },
}

impl SceneCmd {
    /// Creates, deletes, renames, moves or changes the components of entities: what the running
    /// game's Hierarchy does not do (the scene's structure waits for Stop, PM1).
    pub fn changes_structure(&self) -> bool {
        matches!(
            self,
            SceneCmd::Create { .. }
                | SceneCmd::Rename { .. }
                | SceneCmd::Reparent { .. }
                | SceneCmd::Delete
                | SceneCmd::Duplicate
                | SceneCmd::Instantiate { .. }
                | SceneCmd::CreateFrom { .. }
                | SceneCmd::Unpack(_)
                | SceneCmd::MakePrefab
                | SceneCmd::AddComponent { .. }
                | SceneCmd::RemoveComponent(_)
                | SceneCmd::AddComponentTo { .. }
                | SceneCmd::RemoveComponents { .. }
                | SceneCmd::SetComponent { .. }
                | SceneCmd::Paste { .. }
        )
    }
}

/// A kind of entity the Create menu makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// Nothing but a transform.
    Empty,
    /// A box.
    Cube,
    /// A sphere.
    Sphere,
    /// A capsule.
    Capsule,
    /// A cylinder.
    Cylinder,
    /// A flat square.
    Plane,
    /// A cone.
    Cone,
    /// A torus.
    Torus,
    /// A cut gem.
    Gem,
    /// A flat rectangle facing +Z.
    Quad,
    /// A sun.
    DirectionalLight,
    /// A lamp.
    PointLight,
    /// A spot light.
    SpotLight,
    /// An ambient light.
    AmbientLight,
    /// A 3D camera.
    Camera,
    /// A 2D camera.
    Camera2d,
}

/// The groups of the Create menu: its label and what is in it.
pub const PRESET_GROUPS: [(&str, &[Preset]); 3] = [
    (
        "3D Object",
        &[
            Preset::Cube,
            Preset::Sphere,
            Preset::Capsule,
            Preset::Cylinder,
            Preset::Plane,
            Preset::Cone,
            Preset::Torus,
            Preset::Gem,
            Preset::Quad,
        ],
    ),
    (
        "Light",
        &[
            Preset::DirectionalLight,
            Preset::PointLight,
            Preset::SpotLight,
            Preset::AmbientLight,
        ],
    ),
    ("Camera", &[Preset::Camera, Preset::Camera2d]),
];

impl Preset {
    /// Every preset, in menu order.
    pub const ALL: [Preset; 16] = [
        Preset::Empty,
        Preset::Cube,
        Preset::Sphere,
        Preset::Capsule,
        Preset::Cylinder,
        Preset::Plane,
        Preset::Cone,
        Preset::Torus,
        Preset::Gem,
        Preset::Quad,
        Preset::DirectionalLight,
        Preset::PointLight,
        Preset::SpotLight,
        Preset::AmbientLight,
        Preset::Camera,
        Preset::Camera2d,
    ];

    /// The menu id.
    pub fn id(self) -> &'static str {
        match self {
            Preset::Empty => "empty",
            Preset::Cube => "cube",
            Preset::Sphere => "sphere",
            Preset::Capsule => "capsule",
            Preset::Cylinder => "cylinder",
            Preset::Plane => "plane",
            Preset::Cone => "cone",
            Preset::Torus => "torus",
            Preset::Gem => "gem",
            Preset::Quad => "quad",
            Preset::DirectionalLight => "sun",
            Preset::PointLight => "lamp",
            Preset::SpotLight => "spot",
            Preset::AmbientLight => "ambient",
            Preset::Camera => "camera",
            Preset::Camera2d => "camera2d",
        }
    }

    /// From a menu id.
    pub fn from_id(id: &str) -> Option<Preset> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The name shown, and the new entity's name.
    pub fn label(self) -> &'static str {
        match self {
            Preset::Empty => "Empty",
            Preset::Cube => "Cube",
            Preset::Sphere => "Sphere",
            Preset::Capsule => "Capsule",
            Preset::Cylinder => "Cylinder",
            Preset::Plane => "Plane",
            Preset::Cone => "Cone",
            Preset::Torus => "Torus",
            Preset::Gem => "Gem",
            Preset::Quad => "Quad",
            Preset::DirectionalLight => "Sun",
            Preset::PointLight => "Lamp",
            Preset::SpotLight => "Spot",
            Preset::AmbientLight => "Ambient",
            Preset::Camera => "Camera",
            Preset::Camera2d => "Camera 2D",
        }
    }

    /// The components it starts with, placed at `at` (a point further than a centimetre from the
    /// origin) with a `Transform`.
    pub fn components_at(self, at: Option<Vec3>) -> Vec<prism_scene::ComponentData> {
        place_at(self.components(), at)
    }

    /// The components it starts with.
    pub fn components(self) -> Vec<prism_scene::ComponentData> {
        use prism_scene::ComponentData;
        let c = |ty: &str, value: Value| ComponentData {
            ty: ty.into(),
            value,
        };
        let shape = |name: &str, args: &[f64]| {
            Value::Tuple(
                Some(name.into()),
                args.iter().map(|x| Value::Float(*x as _)).collect(),
            )
        };
        let mesh = |shape: Value| {
            c(
                "PrimitiveMesh",
                Value::Struct(None, vec![("shape".into(), shape)]),
            )
        };
        match self {
            Preset::Empty => vec![],
            Preset::Cube => vec![mesh(shape("Cuboid", &[1.0, 1.0, 1.0]))],
            Preset::Sphere => vec![mesh(shape("Sphere", &[0.5]))],
            Preset::Capsule => vec![mesh(shape("Capsule", &[0.25, 1.0]))],
            Preset::Cylinder => vec![mesh(shape("Cylinder", &[0.5, 1.0]))],
            Preset::Plane => vec![mesh(shape("Plane", &[2.0]))],
            Preset::Cone => vec![mesh(shape("Cone", &[0.5, 1.0]))],
            Preset::Torus => vec![mesh(shape("Torus", &[0.25, 0.5]))],
            Preset::Gem => vec![mesh(shape("Gem", &[5.0, 0.5, 0.5, 0.3, 0.0]))],
            Preset::Quad => vec![mesh(shape("Quad", &[1.0, 1.0]))],
            Preset::DirectionalLight => vec![c(
                "DirectionalLight",
                Value::Struct(
                    None,
                    vec![("shadow_maps_enabled".into(), Value::Bool(true))],
                ),
            )],
            Preset::SpotLight => vec![c("SpotLight", Value::Unit)],
            Preset::AmbientLight => vec![c("AmbientLight", Value::Unit)],
            Preset::Camera2d => vec![c("Camera2d", Value::Unit)],
            Preset::PointLight => vec![c("PointLight", Value::Unit)],
            Preset::Camera => vec![c("Camera3d", Value::Unit)],
        }
    }
}

/// A token of the Hierarchy's search that narrows the matches (§6.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    /// `is:instance`.
    Instance,
    /// `is:hidden`.
    Hidden,
    /// `is:locked`.
    Locked,
    /// `is:disabled`.
    Disabled,
    /// `has:PointLight`: a component whose type name contains this.
    Has(String),
    /// `problem:`.
    Problem,
    /// `override:`: instances with overrides.
    Override,
}

impl Filter {
    /// Whether `e` passes.
    pub fn matches(&self, e: &prism_scene::SceneEntity, r: &Resolution) -> bool {
        match self {
            Filter::Instance => e.instance.is_some(),
            Filter::Hidden => e.is_hidden(),
            Filter::Locked => e.locked,
            Filter::Disabled => e.is_disabled(),
            Filter::Has(t) => e
                .components
                .iter()
                .any(|c| c.ty.to_lowercase().contains(t.as_str())),
            Filter::Problem => r.problems_of(&e.id).next().is_some(),
            Filter::Override => e.instance.as_ref().is_some_and(|i| i.overrides() > 0),
        }
    }
}

/// Splits a search into its words and its tokens (`is:instance`, `is:hidden`, `is:locked`,
/// `is:disabled`, `has:Type`, `problem:`, `override:`); a half-typed token is left out.
pub fn parse_filter(query: &str) -> (String, Vec<Filter>) {
    let mut words = Vec::new();
    let mut filters = Vec::new();
    for w in query.split_whitespace() {
        let lower = w.to_lowercase();
        match lower.split_once(':') {
            Some(("is", "instance")) => filters.push(Filter::Instance),
            Some(("is", "hidden")) => filters.push(Filter::Hidden),
            Some(("is", "locked")) => filters.push(Filter::Locked),
            Some(("is", "disabled")) => filters.push(Filter::Disabled),
            Some(("is", _)) => {}
            Some(("has", t)) if !t.is_empty() => filters.push(Filter::Has(t.to_string())),
            Some(("has", _)) => {}
            Some(("problem", "")) => filters.push(Filter::Problem),
            Some(("override", "")) => filters.push(Filter::Override),
            _ => words.push(w.to_string()),
        }
    }
    (words.join(" "), filters)
}

/// `comps` with a `Transform` at `at` in front (a point further than a centimetre from the origin).
pub fn place_at(
    mut comps: Vec<prism_scene::ComponentData>,
    at: Option<Vec3>,
) -> Vec<prism_scene::ComponentData> {
    if let Some(p) = at.filter(|p| p.length() > 0.01) {
        let r = |x: f32| Value::Float(f64::from((x * 100.0).round() / 100.0) as _);
        comps.insert(
            0,
            prism_scene::ComponentData {
                ty: "Transform".into(),
                value: Value::Struct(
                    None,
                    vec![(
                        "translation".into(),
                        Value::Tuple(None, vec![r(p.x), r(p.y), r(p.z)]),
                    )],
                ),
            },
        );
    }
    comps
}

/// The scene the Hierarchy shows and what is selected in it.
#[derive(Default)]
pub struct SceneState {
    /// The scene document being shown (project-relative path).
    pub current: Option<String>,
    /// The scene, read from that document.
    pub scene: Option<Scene>,
    /// Why the document does not read as a scene (it still shows its text).
    pub error: Option<String>,
    /// The scene as the document says it, before the instances are resolved (what edits address).
    pub source: Option<Scene>,
    /// What resolving the instances found out.
    pub resolution: Resolution,
    /// The scenes the resolver read, parsed once.
    pub cache: SceneCache,
    /// `(document, revision)` the scene was read at.
    pub(crate) read_at_: Option<(String, u64)>,
    /// What Properties shows for an open script (its project path, the library revision, the
    /// running world's revision): the page is built again when it moves.
    pub props_script: Option<(String, u64, u64)>,
    /// The selected entity ids; the last one is the primary (the one Details shows).
    pub selection: Vec<String>,
    /// The selection each other open scene had when it was left (switching scene tabs gives it
    /// back).
    pub remembered: std::collections::HashMap<String, Vec<String>>,
    /// The entities whose children are hidden.
    pub collapsed: HashSet<String>,
    /// The component sections of Details that are closed (`"<entity>/<component>"`).
    pub closed_sections: HashSet<String>,
    /// The search text; with it the rows are a flat list of matches.
    pub query: String,
    /// The rows of the tree (or the matches), in order.
    pub rows: Vec<Row>,
    /// The row being renamed.
    pub renaming: Option<String>,
    /// The entity being dragged.
    pub drag: Option<String>,
    /// The last click, for a range.
    pub(crate) anchor: Option<String>,
    /// Counters: the rows and the header, and the details.
    pub revs: SceneRevs,
    /// The document revision a control of Details produced: not a reason to build Details again
    /// (it would take the control from under the pointer).
    pub own_edit: Option<(String, u64)>,
    /// What the last spawn into the world reported.
    pub spawn: SpawnReport,
    /// `(document, revision)` the world was last spawned at.
    pub spawned_at: Option<(String, u64)>,
    /// How many times the world was spawned: a respawn of the same revision is a new one (the
    /// viewport's tables of entities are keyed on it).
    pub spawn_gen: u64,
}

/// What resolving the instances of the shown scene found out (S8).
#[derive(Default)]
pub struct Resolution {
    /// Entities inside an instance or a variant, by resolved id.
    pub inside: HashMap<String, Inside>,
    /// What went wrong: missing prefabs, loops, orphans, sealed fields.
    pub problems: Vec<ResolveProblem>,
    /// The scenes it read and what they were like: a change to one resolves again.
    pub deps: Vec<(String, Stamp)>,
    /// The chain of every instance entity (and of a variant's base under `""`), base-most first.
    pub chains: HashMap<String, Vec<Link>>,
}

impl Resolution {
    /// The problems of the instance `host` (`""`: of a variant's own patch).
    pub fn problems_of<'a>(
        &'a self,
        host: &'a str,
    ) -> impl Iterator<Item = &'a ResolveProblem> + 'a {
        self.problems.iter().filter(move |p| match &p.host {
            Some(h) => h == host,
            None => host.is_empty(),
        })
    }
}

/// One counter per region of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SceneRevs {
    /// The toolbar and the scene header.
    pub header: u64,
    /// The rows.
    pub rows: u64,
    /// The details of the selection.
    pub details: u64,
}

impl SceneState {
    /// `(document, revision)` the scene was read at.
    pub fn read_at(&self) -> Option<&(String, u64)> {
        self.read_at_.as_ref()
    }

    /// The primary selected id.
    pub fn primary(&self) -> Option<&str> {
        self.selection.last().map(String::as_str)
    }

    /// Whether `id` is selected.
    pub fn is_selected(&self, id: &str) -> bool {
        self.selection.iter().any(|s| s == id)
    }

    /// Rebuilds the rows from the scene, the open rows and the search.
    pub fn refresh_rows(&mut self) {
        self.rows = match &self.scene {
            None => Vec::new(),
            Some(s) if !self.query.trim().is_empty() => {
                let (text, filters) = parse_filter(&self.query);
                let base: Vec<usize> = if text.is_empty() {
                    (0..s.entities.len()).collect()
                } else {
                    s.search(&text)
                };
                base.into_iter()
                    .filter(|&i| {
                        let e = &s.entities[i];
                        filters.iter().all(|f| f.matches(e, &self.resolution))
                    })
                    .map(|index| Row {
                        index,
                        depth: 0,
                        has_children: false,
                        expanded: false,
                    })
                    .collect()
            }
            Some(s) => {
                let closed = &self.collapsed;
                s.rows(&|id| closed.contains(id))
            }
        };
        self.revs.rows += 1;
    }
}

impl Studio {
    /// Keeps the scene state in line with the documents: which scene is shown, its parse, its rows,
    /// the selection. Returns whether anything changed (so the resource is marked changed).
    pub fn sync_scene(&mut self) -> bool {
        let Some(s) = &self.session else {
            if self.scene.current.is_some() {
                self.scene = SceneState::default();
                return true;
            }
            return false;
        };
        let script = s
            .docs()
            .active_doc()
            .map(|d| d.rel().to_string())
            .filter(|r| r.ends_with(".gobo") || r.ends_with(".pgraph"))
            .map(|r| (r, s.assets_revision(), s.play().world_revision()));
        let mut changed = false;
        if script != self.scene.props_script {
            // opening a script is the last thing the user picked: Properties shows it, until an
            // asset is clicked in the browser
            if script.as_ref().map(|k| &k.0) != self.scene.props_script.as_ref().map(|k| &k.0) {
                self.browser.focus = false;
            }
            self.scene.props_script = script;
            self.scene.revs.details += 1;
            changed = true;
        }
        // The scene shown: the active document if it is a scene, else the last one shown while it
        // is still open (so opening a material does not empty the Hierarchy).
        let active_scene = s
            .docs()
            .active_doc()
            .filter(|d| ops::is_scene(d))
            .map(|d| d.rel().to_string());
        let next = active_scene.or_else(|| {
            self.scene
                .current
                .clone()
                .filter(|rel| s.docs().get(rel).is_some())
        });
        if next != self.scene.current {
            let left = std::mem::take(&mut self.scene.selection);
            if let Some(old) = &self.scene.current {
                self.scene.remembered.insert(old.clone(), left);
            }
            self.scene.current = next.clone();
            self.scene.selection = next
                .as_ref()
                .and_then(|n| self.scene.remembered.get(n).cloned())
                .unwrap_or_default();
            self.scene.collapsed.clear();
            self.scene.renaming = None;
            self.scene.read_at_ = None;
            self.scene.own_edit = None;
            changed = true;
        }
        let Some(rel) = next else {
            if self.scene.scene.take().is_some() {
                changed = true;
            }
            return changed;
        };
        let Some(doc) = s.docs().get(&rel) else {
            return changed;
        };
        let at = (rel.clone(), doc.revision());
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.scene.cache.loader(s.docs(), &abs);
        // Up to date: the document is the revision it was read at, and so is every scene it
        // instances (editing a prefab, saved or not, changes what the instances are).
        if self.scene.read_at_.as_ref() == Some(&at) && loader.fresh(&self.scene.resolution.deps) {
            return changed;
        }
        let read = ops::read(doc).map(|raw| {
            let r = resolve::resolve(&raw, &loader);
            let mut chains = HashMap::new();
            for e in &raw.entities {
                if let Some(i) = &e.instance
                    && let Ok(c) = resolve::chain_of(&i.of, &loader)
                {
                    chains.insert(e.id.clone(), c);
                }
            }
            if let Some(b) = &raw.base
                && let Ok(c) = resolve::chain_of(b, &loader)
            {
                chains.insert(String::new(), c);
            }
            let deps = loader.stamps(&r.deps);
            (raw, r, chains, deps)
        });
        match read {
            Ok((raw, r, chains, deps)) => {
                self.scene.scene = Some(r.scene);
                self.scene.source = Some(raw);
                self.scene.resolution = Resolution {
                    inside: r.inside,
                    problems: r.problems,
                    deps,
                    chains,
                };
                self.scene.error = None;
            }
            Err(e) => {
                // A half-edited text keeps the last good scene on screen and says why.
                self.scene.error = Some(e.to_string());
            }
        }
        self.scene.read_at_ = Some(at.clone());
        let own = self.scene.own_edit.as_ref() == Some(&at);
        if let Some(sc) = &self.scene.scene {
            let ids: HashSet<&str> = sc.entities.iter().map(|e| e.id.as_str()).collect();
            let before = self.scene.selection.len();
            self.scene.selection.retain(|i| ids.contains(i.as_str()));
            if self.scene.selection.len() != before {
                self.scene.revs.details += 1;
            }
        }
        self.scene.refresh_rows();
        self.scene.revs.header += 1;
        if !own {
            self.scene.revs.details += 1;
        }
        true
    }

    fn scene_doc_error(&self) -> Option<String> {
        self.scene.error.clone()
    }

    /// Applies a scene command.
    pub fn run_scene(&mut self, cmd: SceneCmd, fx: &mut Vec<Effect>) {
        self.sync_scene();
        use SceneCmd as C;
        match cmd {
            C::Select { id, extend, range } => self.select(&id, extend, range),
            C::Deselect => {
                self.browser.focus = false;
                if !self.scene.selection.is_empty() {
                    self.scene.selection.clear();
                    self.scene.revs.rows += 1;
                    self.scene.revs.details += 1;
                }
            }
            C::Ping(id) => {
                // every ancestor open, out of any search
                if let Some(sc) = &self.scene.scene {
                    let mut up = sc
                        .entities
                        .iter()
                        .find(|e| e.id == id)
                        .and_then(|e| e.parent.clone());
                    while let Some(p) = up {
                        self.scene.collapsed.remove(&p);
                        up = sc
                            .entities
                            .iter()
                            .find(|e| e.id == p)
                            .and_then(|e| e.parent.clone());
                    }
                }
                self.scene.query.clear();
                self.scene.refresh_rows();
                self.ping = Some(crate::ping::PingReq {
                    target: crate::ping::PingTarget::Entity(id),
                });
            }
            C::Toggle(id) => {
                if !self.scene.collapsed.remove(&id) {
                    self.scene.collapsed.insert(id);
                }
                self.scene.refresh_rows();
            }
            C::Search(q) => {
                self.scene.query = q;
                self.scene.refresh_rows();
            }
            C::ToggleSection(key) => {
                if !self.scene.closed_sections.remove(&key) {
                    self.scene.closed_sections.insert(key);
                }
                self.scene.revs.details += 1;
            }
            C::BeginRename(id) => {
                self.scene.renaming = Some(id);
                self.scene.revs.rows += 1;
            }
            C::EndRename => {
                if self.scene.renaming.take().is_some() {
                    self.scene.revs.rows += 1;
                }
            }
            C::Show(rel) => {
                if let Some(s) = &mut self.session
                    && s.docs_mut().open(&rel).is_ok()
                {
                    self.revs.bar += 1;
                    self.revs.doc += 1;
                    self.sync_scene();
                }
            }
            other => self.edit_scene(other, fx),
        }
    }

    fn select(&mut self, id: &str, extend: bool, range: bool) {
        let Some(scene) = &self.scene.scene else {
            return;
        };
        if scene.get(id).is_none() {
            return;
        }
        // Details follows the last selection: now an entity
        self.browser.focus = false;
        let sel = &mut self.scene.selection;
        if range && let Some(anchor) = self.scene.anchor.clone() {
            let pos = |x: &str| {
                self.scene
                    .rows
                    .iter()
                    .position(|r| scene.entities[r.index].id == x)
            };
            if let (Some(a), Some(b)) = (pos(&anchor), pos(id)) {
                let (lo, hi) = (a.min(b), a.max(b));
                *sel = self.scene.rows[lo..=hi]
                    .iter()
                    .map(|r| scene.entities[r.index].id.clone())
                    .collect();
                // The one that was clicked is the primary.
                sel.retain(|s| s != id);
                sel.push(id.to_string());
            }
        } else if extend {
            if let Some(i) = sel.iter().position(|s| s == id) {
                sel.remove(i);
            } else {
                sel.push(id.to_string());
            }
            self.scene.anchor = Some(id.to_string());
        } else {
            *sel = vec![id.to_string()];
            self.scene.anchor = Some(id.to_string());
        }
        self.scene.revs.rows += 1;
        self.scene.revs.details += 1;
        self.scene.renaming = None;
    }

    /// The scene operations that change the document. An entity that is an instance, or is inside
    /// one, is edited by overrides on the instance (S8): the same commands, another write.
    fn edit_scene(&mut self, cmd: SceneCmd, fx: &mut Vec<Effect>) {
        use SceneCmd as C;
        let Some(rel) = self.scene.current.clone() else {
            return;
        };
        if matches!(
            cmd,
            C::Instantiate { .. }
                | C::Unpack(_)
                | C::MakePrefab
                | C::Apply { .. }
                | C::MakeUnique { .. }
                | C::OpenPrefab(_)
        ) {
            return self.instance_cmd(cmd, &rel, fx);
        }
        if let C::Paste { ty, text } = cmd {
            return self.paste(ty, &text, fx);
        }
        let selection = self.scene.selection.clone();
        let primary = self.scene.primary().map(str::to_string);
        // The entities of the command that have the component (or, for an add, lack it).
        let with_comp: Vec<String> = {
            let has = |id: &String, ty: &str| {
                self.scene
                    .scene
                    .as_ref()
                    .and_then(|s| s.get(id))
                    .is_some_and(|e| e.component(ty).is_some())
            };
            match &cmd {
                C::SetComponent { ids, ty, .. } | C::RemoveComponents { ids, ty } => {
                    ids.iter().filter(|i| has(i, ty)).cloned().collect()
                }
                C::AddComponentTo { ids, ty, .. } => {
                    ids.iter().filter(|i| !has(i, ty)).cloned().collect()
                }
                _ => Vec::new(),
            }
        };
        // The names of the entities a batch command is about, for its undo label.
        let names: HashMap<String, String> = {
            let ids: Vec<&String> = match &cmd {
                C::SetEnabled { ids, .. }
                | C::SetComponent { ids, .. }
                | C::AddComponentTo { ids, .. }
                | C::RemoveComponents { ids, .. } => ids.iter().collect(),
                _ => Vec::new(),
            };
            ids.into_iter()
                .filter_map(|i| {
                    let e = self.scene.scene.as_ref()?.get(i)?;
                    Some((i.clone(), e.name.clone()))
                })
                .collect()
        };
        let name_of = |id: &str| names.get(id).cloned().unwrap_or_else(|| id.to_string());
        let raw = self.scene.source.clone().unwrap_or_default();
        let tgt = |id: &str| instance::target_of(&raw, id);
        // A plain entity of the document: edited as before.
        let plain = |id: &str| matches!(tgt(id), Target::Entity(e) if raw.get(&e).is_some_and(|x| x.instance.is_none()));
        // An entity of the document's own list (plain, or an instance's root).
        let in_doc = |id: &str| matches!(tgt(id), Target::Entity(_));
        let inside_why = |what: &str| {
            SceneOpError::Refused(format!(
                "{what} an entity inside a prefab is a change to the prefab: open it from the instance's menu (Open prefab)"
            ))
        };
        // Ids already used inside an instance, for a new entity there.
        let taken: HashSet<String> = match (&cmd, self.scene.scene.as_ref()) {
            (
                C::Create {
                    parent: Some(p), ..
                },
                Some(sc),
            ) if !plain(p) => {
                let host = match tgt(p) {
                    Target::Entity(e) | Target::Inside { host: Some(e), .. } => Some(e),
                    Target::Inside { host: None, .. } => None,
                };
                sc.entities
                    .iter()
                    .filter_map(|e| match &host {
                        Some(h) => e.id.strip_prefix(&format!("{h}.")).map(str::to_string),
                        None => Some(e.id.clone()),
                    })
                    .collect()
            }
            _ => HashSet::new(),
        };
        // What the primary's component is made of, to know whether a removal is a tombstone.
        let only_top = match (&cmd, primary.as_deref()) {
            (C::RemoveComponent(ty), Some(id)) if !plain(id) => self
                .inspect(id)
                .map(|i| i.layers_of(ty).iter().all(|l| l.src == resolve::Src::Top)),
            _ => None,
        };
        // A field the prefab sealed cannot be overridden.
        let sealed = match &cmd {
            C::SetField { id, ty, path, .. } if !plain(id) => self.sealed_by(id, ty, path),
            _ => None,
        };
        let orphans: Vec<prism_scene::Address> = match &cmd {
            C::CleanOrphans(id) => self
                .scene
                .resolution
                .problems_of(id)
                .filter_map(|p| match &p.kind {
                    resolve::ProblemKind::Orphan { address, .. } => Some(address.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let focus = self.viewport.focus;
        let Some(s) = &mut self.session else { return };
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return;
        };
        let mut select_after: Option<Vec<String>> = None;
        let mut structural = true;
        let mut own_edit = false;
        let result: Result<(), SceneOpError> = match cmd {
            C::Create { preset, parent } => match parent.as_deref() {
                Some(p) if !plain(p) => {
                    let (host, path) = match tgt(p) {
                        Target::Entity(e) => (Some(e), Vec::new()),
                        Target::Inside { host, path } => (host, path),
                    };
                    instance::add_inside(
                        doc,
                        host.as_deref(),
                        &path,
                        preset.label(),
                        preset.components(),
                        &taken,
                    )
                    .map(|id| {
                        let full = match &host {
                            Some(h) => format!("{h}.{id}"),
                            None => id,
                        };
                        select_after = Some(vec![full]);
                        self.scene.collapsed.remove(p);
                    })
                }
                _ => {
                    // A new root entity spawns where the edit camera looks.
                    ops::create_entity(
                        doc,
                        preset.label(),
                        parent.as_deref(),
                        preset.components_at(parent.is_none().then_some(focus)),
                    )
                    .map(|id| {
                        select_after = Some(vec![id.clone()]);
                        // The parent must be open to show the new row.
                        if let Some(p) = &parent {
                            self.scene.collapsed.remove(p);
                        }
                        self.scene.renaming = Some(id);
                    })
                }
            },
            C::CreateFrom {
                name,
                components,
                parent,
                at,
            } => {
                if parent.as_deref().is_some_and(|p| !plain(p)) {
                    Err(inside_why("Adding to"))
                } else {
                    let comps = components
                        .into_iter()
                        .map(|(ty, value)| prism_scene::ComponentData { ty, value })
                        .collect();
                    let comps = place_at(comps, at.map(Vec3::from));
                    ops::create_entity(doc, &name, parent.as_deref(), comps).map(|id| {
                        select_after = Some(vec![id]);
                        if let Some(p) = &parent {
                            self.scene.collapsed.remove(p);
                        }
                    })
                }
            }
            C::Rename { id, name } => {
                self.scene.renaming = None;
                if name.trim().is_empty() {
                    Ok(())
                } else if !in_doc(&id) {
                    Err(inside_why("Renaming"))
                } else {
                    ops::rename(doc, &id, name.trim())
                }
            }
            C::Reparent { id, parent, place } => {
                if in_doc(&id) && parent.as_deref().is_none_or(in_doc) {
                    ops::reparent(doc, &id, parent.as_deref(), place)
                } else {
                    Err(inside_why("Moving"))
                }
            }
            C::Delete => {
                // What is inside an instance is taken out of the instance (a tombstone); the rest
                // is deleted from the scene.
                let (inside, own): (Vec<String>, Vec<String>) =
                    selection.iter().cloned().partition(|i| !in_doc(i));
                let mut r = Ok(());
                for id in &inside {
                    r = instance::remove_inside(doc, &tgt(id), None);
                    if r.is_err() {
                        break;
                    }
                }
                if r.is_ok() && !own.is_empty() {
                    r = ops::delete(doc, &own).map(|_| ());
                }
                if r.is_ok() {
                    select_after = Some(vec![]);
                }
                r
            }
            C::Duplicate => {
                let mut last = Ok(());
                let mut made = Vec::new();
                for id in &selection {
                    if !in_doc(id) {
                        last = Err(inside_why("Duplicating"));
                        break;
                    }
                    match ops::duplicate(doc, id) {
                        Ok(n) => made.push(n),
                        Err(e) => {
                            last = Err(e);
                            break;
                        }
                    }
                }
                if let [one] = made.as_slice()
                    && last.is_ok()
                {
                    self.scene.renaming = Some(one.clone());
                }
                select_after = Some(made);
                last
            }
            C::SetHidden { id, hidden } => {
                structural = false;
                if plain(&id) {
                    ops::set_hidden(doc, &id, hidden)
                } else {
                    let t = tgt(&id);
                    if hidden {
                        instance::set_override(
                            doc,
                            &t,
                            "Visibility",
                            &[],
                            &Value::Ident("Hidden".into()),
                            None,
                        )
                    } else {
                        // Show: the override goes; if the prefab itself hides it, say Inherited.
                        instance::revert(doc, &t, &Revert::Component("Visibility".into())).and_then(
                            |n| {
                                if n == 0 {
                                    instance::set_override(
                                        doc,
                                        &t,
                                        "Visibility",
                                        &[],
                                        &Value::Ident("Inherited".into()),
                                        None,
                                    )
                                } else {
                                    Ok(())
                                }
                            },
                        )
                    }
                }
            }
            C::SetEnabled { ids, enabled } => {
                structural = false;
                let label = match ids.len() {
                    1 => format!(
                        "{} {}",
                        if enabled { "Enable" } else { "Disable" },
                        name_of(&ids[0])
                    ),
                    n => format!(
                        "{} {n} entities",
                        if enabled { "Enable" } else { "Disable" }
                    ),
                };
                doc.group(&label, |doc| {
                    for id in &ids {
                        if plain(id) {
                            ops::set_enabled(doc, id, enabled)?;
                        } else if enabled {
                            // enabling: the override (or the tombstone) goes
                            let n = instance::revert(
                                doc,
                                &tgt(id),
                                &Revert::Component("Disabled".into()),
                            )?;
                            if n == 0 {
                                instance::remove_inside(doc, &tgt(id), Some("Disabled"))?;
                            }
                        } else {
                            instance::add_component_inside(
                                doc,
                                &tgt(id),
                                "Disabled",
                                &Value::Unit,
                            )?;
                        }
                    }
                    Ok(())
                })
            }
            C::SetComponent {
                ids,
                ty,
                value,
                label,
            } => {
                structural = false;
                doc.group(&label, |doc| {
                    for id in with_comp.iter().filter(|i| ids.contains(i)) {
                        if plain(id) {
                            ops::set_field(doc, id, &ty, &[], &value, None)?;
                        } else {
                            instance::set_override(doc, &tgt(id), &ty, &[], &value, None)?;
                        }
                    }
                    Ok(())
                })
            }
            C::AddComponentTo { ids, ty, value } => {
                let label = match with_comp.len() {
                    1 => format!("Add {} to {}", short_name(&ty), name_of(&with_comp[0])),
                    n => format!("Add {} to {n} entities", short_name(&ty)),
                };
                doc.group(&label, |doc| {
                    for id in with_comp.iter().filter(|i| ids.contains(i)) {
                        if plain(id) {
                            ops::add_component(doc, id, &ty, &value)?;
                        } else {
                            instance::add_component_inside(doc, &tgt(id), &ty, &value)?;
                        }
                    }
                    Ok(())
                })
            }
            C::RemoveComponents { ids, ty } => {
                let label = match with_comp.len() {
                    1 => format!("Remove {} from {}", short_name(&ty), name_of(&with_comp[0])),
                    n => format!("Remove {} from {n} entities", short_name(&ty)),
                };
                doc.group(&label, |doc| {
                    for id in with_comp.iter().filter(|i| ids.contains(i)) {
                        if plain(id) {
                            ops::remove_component(doc, id, &ty)?;
                        } else {
                            instance::remove_inside(doc, &tgt(id), Some(&ty))?;
                        }
                    }
                    Ok(())
                })
            }
            C::SetFieldMany {
                ty,
                path,
                edits,
                gesture,
                label,
            } => {
                structural = false;
                // typed values rebuild Details (the mixed marks go); a drag keeps its controls
                own_edit = gesture.is_some_and(|f| !f);
                let run = |doc: &mut prism_studio_core::document::Document| {
                    let last = edits.len().saturating_sub(1);
                    for (n, (id, value)) in edits.iter().enumerate() {
                        // the gesture ends with its last edit, not with the first entity's
                        let g = gesture.map(|fin| fin && n == last);
                        if plain(id) {
                            ops::set_field(doc, id, &ty, &path, value, g)?;
                        } else {
                            instance::set_override(doc, &tgt(id), &ty, &path, value, g)?;
                        }
                    }
                    Ok(())
                };
                if gesture.is_some() {
                    let scope = format!("many:{ty}/{}", path.join("."));
                    doc.gesture_scope(&scope, &label, run)
                } else {
                    doc.group(&label, run)
                }
            }
            C::Paste { .. } => Ok(()),
            C::SetLocked { id, locked } => {
                structural = false;
                if in_doc(&id) {
                    ops::set_locked(doc, &id, locked)
                } else {
                    Ok(())
                }
            }
            C::AddComponent { ty, value } => match primary.as_deref() {
                Some(id) if plain(id) => ops::add_component(doc, id, &ty, &value),
                Some(id) => instance::add_component_inside(doc, &tgt(id), &ty, &value),
                None => Ok(()),
            },
            C::RemoveComponent(ty) => match primary.as_deref() {
                Some(id) if plain(id) => ops::remove_component(doc, id, &ty),
                // Added by this instance alone: the override goes. The prefab's: a tombstone.
                Some(id) if only_top == Some(true) => {
                    instance::revert(doc, &tgt(id), &Revert::Component(ty)).map(|_| ())
                }
                Some(id) => instance::remove_inside(doc, &tgt(id), Some(&ty)),
                None => Ok(()),
            },
            C::SetField {
                id,
                ty,
                path,
                value,
                gesture,
            } => {
                structural = false;
                own_edit = true;
                if plain(&id) {
                    ops::set_field(doc, &id, &ty, &path, &value, gesture)
                } else if let Some(by) = &sealed {
                    Err(SceneOpError::Refused(format!(
                        "{} is sealed by {by}: a sealed field cannot be overridden",
                        path.join(".")
                    )))
                } else {
                    instance::set_override(doc, &tgt(&id), &ty, &path, &value, gesture)
                }
            }
            C::SetTransforms { label, edits } => {
                structural = false;
                ops::set_transforms(doc, &label, &edits)
            }
            C::Revert { id, what } => instance::revert(doc, &tgt(&id), &what).map(|_| ()),
            C::SetParam {
                id,
                name,
                value,
                gesture,
            } => {
                structural = false;
                own_edit = true;
                let t = match tgt(&id) {
                    Target::Inside { host: None, .. } => Target::Inside {
                        host: None,
                        path: vec![prism_scene::patch::ROOT.to_string()],
                    },
                    Target::Entity(e) | Target::Inside { host: Some(e), .. } => Target::Entity(e),
                };
                instance::set_param(doc, &t, &name, &value, gesture)
            }
            C::CleanOrphans(id) => {
                let t = if id.is_empty() {
                    Target::Inside {
                        host: None,
                        path: vec![prism_scene::patch::ROOT.to_string()],
                    }
                } else {
                    Target::Entity(id)
                };
                instance::clean(doc, &t, &orphans).map(|_| ())
            }
            _ => Ok(()),
        };
        let revision = doc.revision();
        match result {
            Ok(()) => {
                if own_edit {
                    self.scene.own_edit = Some((rel.clone(), revision));
                }
                if let Some(sel) = select_after {
                    self.browser.focus = false;
                    self.scene.selection = sel;
                    self.scene.anchor = self.scene.selection.last().cloned();
                    self.scene.revs.details += 1;
                }
                self.revs.bar += 1;
                self.sync_scene();
                if structural {
                    self.scene.revs.details += 1;
                }
            }
            Err(e) => {
                warn!("scene edit refused: {e}");
                fx.push(toast_err("Could not change the scene", e.to_string()));
            }
        }
        let _ = self.scene_doc_error();
    }

    /// Pastes `text` (`prism:component Type` and the value) onto the selection.
    fn paste(&mut self, ty: Option<String>, text: &str, fx: &mut Vec<Effect>) {
        let Some((from, value)) = parse_component_clip(text) else {
            fx.push(toast_err(
                "Nothing to paste",
                "The clipboard does not hold a component copied from Details.",
            ));
            return;
        };
        let ids = self.scene.selection.clone();
        match ty {
            Some(ty) => {
                if !prism_scene::sdm::same_type(&from, &ty) {
                    fx.push(toast_err(
                        "Wrong type",
                        format!(
                            "The clipboard holds {}, not {}.",
                            short_name(&from),
                            short_name(&ty)
                        ),
                    ));
                    return;
                }
                let label = format!("Paste {} values", short_name(&ty));
                self.edit_scene(
                    SceneCmd::SetComponent {
                        ids,
                        ty,
                        value,
                        label,
                    },
                    fx,
                );
            }
            None => self.edit_scene(
                SceneCmd::AddComponentTo {
                    ids,
                    ty: from,
                    value,
                },
                fx,
            ),
        }
    }

    /// What Details shows for the resolved entity `id`: its components' layers, the chain, the
    /// parameters. `None` for a plain entity.
    pub fn inspect(&self, id: &str) -> Option<resolve::Inspected> {
        let s = self.session.as_ref()?;
        let raw = self.scene.source.as_ref()?;
        if matches!(instance::target_of(raw, id), Target::Entity(e) if raw.get(&e).is_some_and(|x| x.instance.is_none()))
        {
            return None;
        }
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.scene.cache.loader(s.docs(), &abs);
        resolve::inspect(raw, id, &loader)
    }

    /// What the chain behind the instance of `id` seals, for the entity `id`: `(component, field
    /// path, who sealed it)`; a sealed field cannot be overridden.
    pub fn seals_for(&self, id: &str) -> Vec<(Option<String>, Vec<String>, String)> {
        let (Some(s), Some(raw)) = (self.session.as_ref(), self.scene.source.as_ref()) else {
            return Vec::new();
        };
        let target = instance::target_of(raw, id);
        let (of, entity) = match &target {
            Target::Entity(e) => (
                raw.get(e)
                    .and_then(|x| x.instance.as_ref())
                    .map(|i| i.of.clone()),
                vec![prism_scene::patch::ROOT.to_string()],
            ),
            Target::Inside {
                host: Some(h),
                path,
            } => (
                raw.get(h)
                    .and_then(|x| x.instance.as_ref())
                    .map(|i| i.of.clone()),
                path.clone(),
            ),
            Target::Inside { host: None, path } => (raw.base.clone(), path.clone()),
        };
        let Some(of) = of else { return Vec::new() };
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.scene.cache.loader(s.docs(), &abs);
        resolve::seals_of(&of, &loader)
            .into_iter()
            .filter_map(|(a, by)| match a {
                prism_scene::Address::Path {
                    entity: e,
                    component,
                    field,
                } if e == entity => Some((component, field, by)),
                _ => None,
            })
            .collect()
    }

    /// Who sealed the field, if it is sealed.
    pub fn sealed_by(&self, id: &str, comp: &str, field: &[String]) -> Option<String> {
        self.seals_for(id).into_iter().find_map(|(c, f, by)| {
            let comp_hit = c
                .as_deref()
                .is_none_or(|c| prism_scene::sdm::same_type(c, comp));
            (comp_hit && field.starts_with(&f)).then_some(by)
        })
    }

    /// The instance commands that need the documents and the loader together.
    fn instance_cmd(&mut self, cmd: SceneCmd, rel: &str, fx: &mut Vec<Effect>) {
        use SceneCmd as C;
        let raw = self.scene.source.clone().unwrap_or_default();
        let Some(s) = &mut self.session else { return };
        let result: Result<String, SceneOpError> = match cmd {
            C::OpenPrefab(of) => {
                let Some(abs) = s.project().resolve_asset(&of) else {
                    fx.push(toast_err(
                        "Could not open the prefab",
                        format!("{of} is not in the project"),
                    ));
                    return;
                };
                match s.docs_mut().open(&abs) {
                    Ok(key) => {
                        s.docs_mut().activate(&key);
                        self.revs.bar += 1;
                        self.revs.doc += 1;
                        self.sync_scene();
                        return;
                    }
                    Err(e) => Err(e.into()),
                }
            }
            C::Instantiate { of, parent, at } => {
                let host_asset = s
                    .project()
                    .asset_path_of(&s.project().root().join(rel))
                    .map(|(_, p)| p)
                    .unwrap_or_default();
                let abs = |a: &str| s.project().resolve_asset(a);
                let checked = {
                    let loader = self.scene.cache.loader(s.docs(), &abs);
                    instance::check_instantiate(&host_asset, &of, &loader)
                };
                match checked {
                    Err(e) => Err(e),
                    Ok(()) => {
                        let name = pretty_name(&of);
                        match s.docs_mut().get_mut(rel) {
                            Some(doc) => instance::instantiate_unchecked(
                                doc,
                                &of,
                                &name,
                                parent.as_deref(),
                                at,
                            )
                            .map(|id| {
                                self.scene.selection = vec![id.clone()];
                                self.scene.anchor = Some(id);
                                String::new()
                            }),
                            None => return,
                        }
                    }
                }
            }
            C::MakePrefab => {
                let ids = self.scene.selection.clone();
                let Some(doc) = s.docs().get(rel) else { return };
                let raw_scene = prism_studio_core::scene::read(doc);
                let result = raw_scene.and_then(|scene| {
                    let first = ids.first().cloned().unwrap_or_default();
                    let name = scene
                        .get(&first)
                        .map_or_else(|| "Prefab".to_string(), |e| e.name.clone());
                    let made = prism_studio_core::prefab::make_from_selection(&scene, &ids, &name)?;
                    // `prefabs/<name>.prefab.ron`, a number if the name is taken
                    let stem = prism_scene::sdm::slug(&name);
                    let path = (1..)
                        .map(|n| {
                            if n == 1 {
                                format!("prefabs/{stem}.prefab.ron")
                            } else {
                                format!("prefabs/{stem}_{n}.prefab.ron")
                            }
                        })
                        .find(|p| {
                            s.with_library(|l| l.get(p).is_none()).unwrap_or(true)
                                && s.project().resolve_asset(p).is_none_or(|a| !a.exists())
                        })
                        .expect("an unbounded range");
                    s.create_files(
                        &format!("Make prefab {name}"),
                        &[(path.clone(), made.text.clone())],
                    )
                    .map_err(|e| SceneOpError::Refused(e.to_string()))?;
                    let doc = s
                        .docs_mut()
                        .get_mut(rel)
                        .ok_or_else(|| SceneOpError::Refused("the scene is not open".into()))?;
                    let id = prism_studio_core::prefab::replace_with_instance(
                        doc,
                        &made.top,
                        &path,
                        &made.name,
                        made.parent.as_deref(),
                        made.at,
                    )?;
                    Ok((id, path))
                });
                match result {
                    Ok((id, path)) => {
                        self.scene.selection = vec![id.clone()];
                        self.scene.anchor = Some(id);
                        self.bump_assets();
                        Ok(format!(
                            "Made the prefab {path} (open it from the Assets page)"
                        ))
                    }
                    Err(e) => Err(e),
                }
            }
            C::Unpack(id) => {
                let resolved = self.scene.scene.clone().unwrap_or_default();
                match s.docs_mut().get_mut(rel) {
                    Some(doc) => ops::unpack(doc, &id, &resolved).map(|ids| {
                        self.scene.selection = ids.iter().take(1).cloned().collect();
                        self.scene.anchor = ids.into_iter().next();
                        String::new()
                    }),
                    None => return,
                }
            }
            C::Apply { id, scope, link } => {
                let target = instance::target_of(&raw, &id);
                let link_path = s.project().resolve_asset(&link);
                let abs = |a: &str| s.project().resolve_asset(a);
                // The chain as it is now, so the documents can be borrowed for the writes.
                let mut mem = MemLoader::new();
                {
                    let loader = self.scene.cache.loader(s.docs(), &abs);
                    for (path, _) in &self.scene.resolution.deps {
                        if let Ok(sc) = prism_scene::resolve::SceneLoader::load(&loader, path) {
                            mem.add_scene(path, (*sc).clone());
                        }
                    }
                }
                let wanted = link.clone();
                let link_abs = move |a: &str| (a == wanted).then(|| link_path.clone()).flatten();
                let applied =
                    instance::apply_to(s.docs_mut(), rel, &target, &scope, &link, &link_abs, &mem);
                // The prefab opened as a tab; the user stays where they were.
                s.docs_mut().activate(rel);
                applied.map(|a| {
                    format!(
                        "{} override{} moved into {}",
                        a.moved,
                        if a.moved == 1 { "" } else { "s" },
                        a.files.last().cloned().unwrap_or_default()
                    )
                })
            }
            C::MakeUnique { id, comp } => self.make_unique(rel, &raw, &id, &comp),
            _ => return,
        };
        match result {
            Ok(msg) => {
                self.revs.bar += 1;
                self.revs.doc += 1;
                self.sync_scene();
                self.scene.revs.details += 1;
                self.scene.revs.rows += 1;
                if !msg.is_empty() {
                    fx.push(toast_ok("Applied to prefab", msg));
                }
            }
            Err(e) => {
                warn!("instance command refused: {e}");
                fx.push(toast_err("Could not change the scene", e.to_string()));
            }
        }
    }
}

impl Studio {
    /// **Make unique** (§1.4.1): a plain `params:` value of a material cannot be a per-instance
    /// value without its own material, so the instance gets a child of its material beside the
    /// scene (`hall.mats/pedestal_a_crystal.mat.ron`), referenced by an override.
    fn make_unique(
        &mut self,
        rel: &str,
        raw: &Scene,
        id: &str,
        comp: &str,
    ) -> Result<String, SceneOpError> {
        let current = self
            .scene
            .scene
            .as_ref()
            .and_then(|s| s.get(id))
            .and_then(|e| e.component(comp))
            .map(|c| c.value.clone())
            .ok_or_else(|| SceneOpError::Refused(format!("`{id}` has no {comp}")))?;
        let asset = match &current {
            Value::Str(p) => Some(p.clone()),
            v => v.field("asset").and_then(Value::as_str).map(String::from),
        }
        .ok_or_else(|| SceneOpError::Refused(format!("{comp} of `{id}` names no material file")))?;
        let Some(s) = &mut self.session else {
            return Err(SceneOpError::Refused("no project".into()));
        };
        let host_asset = s
            .project()
            .asset_path_of(&s.project().root().join(rel))
            .map(|(_, p)| p)
            .unwrap_or_default();
        let (dir, file) = match host_asset.rsplit_once('/') {
            Some((d, f)) => (d.to_string(), f.to_string()),
            None => (String::new(), host_asset.clone()),
        };
        let stem = file.split('.').next().unwrap_or(&file).to_string();
        let mats = if dir.is_empty() {
            format!("{stem}.mats")
        } else {
            format!("{dir}/{stem}.mats")
        };
        let name = id.replace('.', "_");
        let why = format!("{id} in {stem}");
        let made = s
            .create_material_child(&mats, &name, &asset, &why)
            .map_err(|e| SceneOpError::Refused(e.to_string()))?;
        let _ = made;
        let new_asset = format!("{mats}/{name}.mat.ron");
        let target = instance::target_of(raw, id);
        let doc = s
            .docs_mut()
            .get_mut(rel)
            .ok_or_else(|| SceneOpError::Refused("the scene is not open".into()))?;
        // The component says the new material and keeps the per-instance values it had.
        let whole = match current {
            Value::Struct(name, mut fields) => {
                match fields.iter_mut().find(|(k, _)| k == "asset") {
                    Some(slot) => slot.1 = Value::Str(new_asset.clone()),
                    None => fields.insert(0, ("asset".into(), Value::Str(new_asset.clone()))),
                }
                Value::Struct(name, fields)
            }
            _ => Value::Str(new_asset.clone()),
        };
        doc.group("Make unique", |d| {
            instance::revert(d, &target, &Revert::Component(comp.to_string()))?;
            instance::set_override(d, &target, comp, &[], &whole, None)
        })?;
        self.bump_assets();
        Ok(format!("{id} has its own material {new_asset}"))
    }
}

/// `crystal_pedestal.scene.ron` as `Crystal pedestal`.
pub(crate) fn pretty_name(asset: &str) -> String {
    let stem = asset
        .rsplit('/')
        .next()
        .unwrap_or(asset)
        .split('.')
        .next()
        .unwrap_or(asset);
    let mut out = String::new();
    for (i, w) in stem.split(['_', '-']).filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut c = w.chars();
        if let Some(f) = c.next() {
            out.extend(f.to_uppercase());
            out.push_str(c.as_str());
        }
    }
    if out.is_empty() {
        "Instance".into()
    } else {
        out
    }
}

/// The last segment of a type path.
pub fn short_name(ty: &str) -> &str {
    ty.rsplit("::").next().unwrap_or(ty)
}

/// The clipboard text of a copied component: `prism:component Type`, then the value as RON.
pub fn component_clip(ty: &str, value: &Value) -> String {
    format!("prism:component {ty}\n{}", value.to_ron_pretty(14, 100))
}

/// Reads [`component_clip`] back: the type and the value.
pub fn parse_component_clip(text: &str) -> Option<(String, Value)> {
    let rest = text.strip_prefix("prism:component ")?;
    let (ty, body) = rest.split_once('\n')?;
    Some((ty.trim().to_string(), Value::parse(body).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::StudioCommand;
    use prism_studio_core::Waker;
    use std::fs;

    const SCENE: &str = "(\n    version: 1,\n    role: Level,\n    name: \"Hall\",\n    entities: [\n        ( id: \"room\", name: \"Room\" ),\n        ( id: \"lamp\", name: \"Lamp\", parent: \"room\", components: { \"PointLight\": ( intensity: 800.0 ) } ),\n        ( id: \"box\", name: \"Box\", parent: \"room\" ),\n        ( id: \"far\", name: \"Far\" ),\n    ],\n)\n";

    fn rig() -> (tempfile::TempDir, Studio) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("assets/scenes")).unwrap();
        fs::write(
            root.join("Prism.toml"),
            "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("assets/scenes/hall.scene.ron"), SCENE).unwrap();
        let mut s = Studio::new(Some(dir.path().join("config")), Waker::new(|| {}));
        let mut fx = Vec::new();
        s.run(StudioCommand::OpenProject(root), &mut fx);
        let t = std::time::Instant::now();
        while s.opening.is_some() {
            assert!(t.elapsed().as_secs() < 30);
            s.poll(&mut fx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/scenes/hall.scene.ron".into(),
                line: None,
            },
            &mut fx,
        );
        (dir, s)
    }

    #[test]
    fn scene_tabs_keep_their_selection_and_a_scene_opens_in_its_viewport() {
        use crate::model::ViewMode;
        let (dir, mut s) = rig();
        let root = dir.path().join("demo");
        assert_eq!(
            s.view.mode,
            ViewMode::Viewport,
            "a scene opens in its viewport"
        );
        go(
            &mut s,
            SceneCmd::Select {
                id: "lamp".into(),
                extend: false,
                range: false,
            },
        );
        fs::write(
            root.join("assets/scenes/yard.scene.ron"),
            "( version: 1, role: Level, name: \"Yard\", entities: [ ( id: \"tower\", name: \"Tower\" ) ] )",
        )
        .unwrap();
        let mut fx = Vec::new();
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/scenes/yard.scene.ron".into(),
                line: None,
            },
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(
            s.scene.current.as_deref(),
            Some("assets/scenes/yard.scene.ron")
        );
        assert!(
            s.scene.selection.is_empty(),
            "the other scene starts with none"
        );
        go(
            &mut s,
            SceneCmd::Select {
                id: "tower".into(),
                extend: false,
                range: false,
            },
        );
        s.run(
            StudioCommand::ActivateDocument("assets/scenes/hall.scene.ron".into()),
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(
            s.scene.selection,
            ["lamp"],
            "back on the first tab, its selection is back"
        );
        s.run(
            StudioCommand::ActivateDocument("assets/scenes/yard.scene.ron".into()),
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(s.scene.selection, ["tower"]);
        // A document that is not a scene has no viewport.
        fs::write(root.join("assets/notes.txt"), "hi").unwrap();
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/notes.txt".into(),
                line: None,
            },
            &mut fx,
        );
        assert_ne!(s.view.mode, ViewMode::Viewport);
    }

    fn go(s: &mut Studio, c: SceneCmd) -> Vec<Effect> {
        let mut fx = Vec::new();
        s.run_scene(c, &mut fx);
        fx
    }

    fn rows(s: &Studio) -> Vec<String> {
        let sc = s.scene.scene.as_ref().unwrap();
        s.scene
            .rows
            .iter()
            .map(|r| format!("{}{}", " ".repeat(r.depth), sc.entities[r.index].id))
            .collect()
    }

    #[test]
    fn the_active_scene_document_is_the_scene_shown() {
        let (_d, mut s) = rig();
        s.sync_scene();
        assert_eq!(
            s.scene.current.as_deref(),
            Some("assets/scenes/hall.scene.ron")
        );
        assert_eq!(rows(&s), ["room", " lamp", " box", "far"]);
        // Opening something that is not a scene keeps the scene on screen.
        let mut fx = Vec::new();
        s.run(
            StudioCommand::OpenDocument {
                rel: "src/main.rs".into(),
                line: None,
            },
            &mut fx,
        );
        s.sync_scene();
        assert_eq!(
            s.scene.current.as_deref(),
            Some("assets/scenes/hall.scene.ron")
        );
        // Closing the scene empties it.
        s.run(
            StudioCommand::CloseDocument(Some("assets/scenes/hall.scene.ron".into())),
            &mut fx,
        );
        s.sync_scene();
        assert!(s.scene.current.is_none() && s.scene.scene.is_none());
    }

    #[test]
    fn select_extend_range_toggle_and_search() {
        let (_d, mut s) = rig();
        go(
            &mut s,
            SceneCmd::Select {
                id: "lamp".into(),
                extend: false,
                range: false,
            },
        );
        assert_eq!(s.scene.selection, ["lamp"]);
        go(
            &mut s,
            SceneCmd::Select {
                id: "far".into(),
                extend: true,
                range: false,
            },
        );
        assert_eq!(s.scene.selection, ["lamp", "far"]);
        assert_eq!(s.scene.primary(), Some("far"));
        go(
            &mut s,
            SceneCmd::Select {
                id: "far".into(),
                extend: true,
                range: false,
            },
        );
        assert_eq!(s.scene.selection, ["lamp"]);
        go(
            &mut s,
            SceneCmd::Select {
                id: "room".into(),
                extend: false,
                range: false,
            },
        );
        go(
            &mut s,
            SceneCmd::Select {
                id: "far".into(),
                extend: false,
                range: true,
            },
        );
        assert_eq!(s.scene.selection, ["room", "lamp", "box", "far"]);
        // Collapse hides the children; a selection that is no longer in the scene goes.
        go(&mut s, SceneCmd::Toggle("room".into()));
        assert_eq!(rows(&s), ["room", "far"]);
        go(&mut s, SceneCmd::Toggle("room".into()));
        go(&mut s, SceneCmd::Search("point".into()));
        assert_eq!(rows(&s), ["lamp"]);
        go(&mut s, SceneCmd::Search(String::new()));
        assert_eq!(rows(&s).len(), 4);
    }

    #[test]
    fn create_rename_reparent_delete_duplicate_and_undo() {
        let (_d, mut s) = rig();
        go(
            &mut s,
            SceneCmd::Select {
                id: "room".into(),
                extend: false,
                range: false,
            },
        );
        go(
            &mut s,
            SceneCmd::Create {
                preset: Preset::Cube,
                parent: Some("room".into()),
            },
        );
        // Under the entity it was asked for, selected and being renamed.
        assert_eq!(s.scene.selection, ["cube"]);
        assert_eq!(s.scene.renaming.as_deref(), Some("cube"));
        assert_eq!(rows(&s), ["room", " lamp", " box", " cube", "far"]);
        go(
            &mut s,
            SceneCmd::Rename {
                id: "cube".into(),
                name: "Crate".into(),
            },
        );
        assert_eq!(s.scene.renaming, None);
        assert_eq!(
            s.scene.scene.as_ref().unwrap().get("cube").unwrap().name,
            "Crate"
        );
        go(
            &mut s,
            SceneCmd::Reparent {
                id: "cube".into(),
                parent: Some("far".into()),
                place: Place::Last,
            },
        );
        assert_eq!(rows(&s), ["room", " lamp", " box", "far", " cube"]);
        go(&mut s, SceneCmd::Duplicate);
        assert_eq!(rows(&s).len(), 6);
        go(
            &mut s,
            SceneCmd::Select {
                id: "room".into(),
                extend: false,
                range: false,
            },
        );
        go(&mut s, SceneCmd::Delete);
        assert_eq!(rows(&s), ["far", " cube", " crate_copy"]);
        assert!(s.scene.selection.is_empty());
        // Everything is on the document's own undo stack.
        let mut fx = Vec::new();
        while s.session.as_mut().unwrap().docs_mut().undo_active() {}
        s.run(StudioCommand::Undo, &mut fx);
        s.sync_scene();
        assert_eq!(rows(&s), ["room", " lamp", " box", "far"]);
    }

    #[test]
    fn every_preset_is_a_scene_entity_and_the_filter_tokens_narrow_the_search() {
        let (_d, mut s) = rig();
        for p in Preset::ALL {
            go(
                &mut s,
                SceneCmd::Create {
                    preset: p,
                    parent: None,
                },
            );
            let sc = s.scene.scene.as_ref().unwrap();
            let e = sc.entities.last().unwrap();
            assert_eq!(e.name, p.label());
            assert_eq!(e.components.len(), p.components().len(), "{p:?}");
        }
        assert_eq!(
            parse_filter("is:locked has:Light  lamp  has: foo:bar"),
            (
                "lamp foo:bar".to_string(),
                vec![Filter::Locked, Filter::Has("light".into())]
            )
        );
        go(&mut s, SceneCmd::Search("has:light".into()));
        let ids: Vec<String> = s
            .scene
            .rows
            .iter()
            .map(|r| {
                s.scene.scene.as_ref().unwrap().entities[r.index]
                    .name
                    .clone()
            })
            .collect();
        assert!(ids.contains(&"Sun".to_string()) && ids.contains(&"Spot".to_string()));
        assert!(!ids.contains(&"Cube".to_string()));
        go(&mut s, SceneCmd::Search("is:hidden".into()));
        assert!(s.scene.rows.is_empty(), "nothing is hidden");
    }

    #[test]
    fn set_field_marks_its_own_edit_and_a_refused_edit_says_so() {
        let (_d, mut s) = rig();
        go(
            &mut s,
            SceneCmd::Select {
                id: "lamp".into(),
                extend: false,
                range: false,
            },
        );
        let details = s.scene.revs.details;
        go(
            &mut s,
            SceneCmd::SetField {
                id: "lamp".into(),
                ty: "PointLight".into(),
                path: vec!["intensity".into()],
                value: Value::Float(900.0),
                gesture: Some(false),
            },
        );
        let sc = s.scene.scene.as_ref().unwrap();
        assert_eq!(
            sc.get("lamp")
                .unwrap()
                .component("PointLight")
                .unwrap()
                .value
                .field("intensity"),
            Some(&Value::Float(900.0))
        );
        assert_eq!(
            s.scene.revs.details, details,
            "a drag does not rebuild Details"
        );
        // Undo from outside does.
        let mut fx = Vec::new();
        s.run(StudioCommand::Undo, &mut fx);
        s.sync_scene();
        assert!(s.scene.revs.details > details);
        // A refused edit: no such entity.
        let fx = go(
            &mut s,
            SceneCmd::Rename {
                id: "nope".into(),
                name: "x".into(),
            },
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Toast(_))));
    }

    #[test]
    fn a_text_that_does_not_parse_keeps_the_last_good_scene() {
        let (_d, mut s) = rig();
        s.sync_scene();
        let rel = "assets/scenes/hall.scene.ron";
        let doc = s.session.as_mut().unwrap().docs_mut().get_mut(rel).unwrap();
        // Valid RON, not a scene: the shape error is shown, the old scene stays.
        doc.replace_text("( entities: 3 )", "break").unwrap();
        s.sync_scene();
        assert!(s.scene.error.is_some());
        assert_eq!(rows(&s).len(), 4);
        let doc = s.session.as_mut().unwrap().docs_mut().get_mut(rel).unwrap();
        doc.replace_text(SCENE, "fix").unwrap();
        s.sync_scene();
        assert!(s.scene.error.is_none());
    }

    const PREFAB: &str = "(\n    version: 1,\n    role: Prefab,\n    name: \"Lamp post\",\n    sealed: [ \"post:PointLight.range\" ],\n    entities: [\n        ( id: \"base\", name: \"Base\" ),\n        ( id: \"post\", name: \"Post\", parent: \"base\", components: { \"PointLight\": ( intensity: 800.0, range: 5.0 ) } ),\n    ],\n)\n";
    const LEVEL: &str = "(\n    version: 1,\n    role: Level,\n    name: \"Lv\",\n    entities: [\n        ( id: \"a\", name: \"A\", of: \"prefabs/post.prefab.ron\" ),\n        ( id: \"b\", name: \"B\", of: \"prefabs/post.prefab.ron\" ),\n    ],\n)\n";

    #[test]
    fn an_instance_is_edited_by_overrides_and_applied_to_its_prefab() {
        let (dir, mut s) = rig();
        let root = dir.path().join("demo");
        fs::create_dir_all(root.join("assets/prefabs")).unwrap();
        fs::create_dir_all(root.join("assets/levels")).unwrap();
        fs::write(root.join("assets/prefabs/post.prefab.ron"), PREFAB).unwrap();
        fs::write(root.join("assets/levels/lv.scene.ron"), LEVEL).unwrap();
        let lv = "assets/levels/lv.scene.ron";
        let post = "assets/prefabs/post.prefab.ron";
        let mut fx = Vec::new();
        s.run(
            StudioCommand::OpenDocument {
                rel: lv.into(),
                line: None,
            },
            &mut fx,
        );
        s.sync_scene();
        // The Hierarchy shows the resolved scene: each instance and what is inside it.
        assert_eq!(rows(&s), ["a", " a.post", "b", " b.post"]);
        assert!(s.scene.resolution.inside.contains_key("a.post"));
        assert!(!s.scene.resolution.inside.contains_key("a"));
        // An edit of something inside an instance is one override line of the instance.
        let set = |id: &str, v: f64| SceneCmd::SetField {
            id: id.into(),
            ty: "PointLight".into(),
            path: vec!["intensity".into()],
            value: Value::Float(v),
            gesture: None,
        };
        let before = doc_text(&s, lv);
        let fx = go(&mut s, set("a.post", 9000.0));
        assert!(fx.is_empty(), "{:?}", fx.len());
        let after = doc_text(&s, lv);
        assert!(
            after.contains("\"post:PointLight.intensity\": 9000.0"),
            "{after}"
        );
        assert_eq!(
            prism_doc::diff_lines(&before, &after),
            (1, 1),
            "an entity on one line: that line"
        );
        let sc = s.scene.scene.as_ref().unwrap();
        let v = |id: &str| {
            sc.get(id)
                .unwrap()
                .component("PointLight")
                .unwrap()
                .value
                .field("intensity")
                .cloned()
        };
        assert_eq!(
            (v("a.post"), v("b.post")),
            (Some(Value::Float(9000.0)), Some(Value::Float(800.0)))
        );
        // The inspected entity says where each field is from.
        let ins = s.inspect("a.post").unwrap();
        let layers = ins.layers_of("PointLight");
        use prism_scene::resolve::{Source, source_of};
        assert_eq!(
            source_of(layers, &["intensity".to_string()]),
            Source::Overridden
        );
        assert!(matches!(
            source_of(layers, &["range".to_string()]),
            Source::Inherited(_)
        ));
        assert!(s.inspect("a").is_some() && s.inspect("lamp").is_none());
        // A sealed field is refused, with the reason.
        let fx = go(
            &mut s,
            SceneCmd::SetField {
                id: "a.post".into(),
                ty: "PointLight".into(),
                path: vec!["range".into()],
                value: Value::Float(1.0),
                gesture: None,
            },
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Toast(_))));
        assert_eq!(doc_text(&s, lv), after);
        assert_eq!(
            s.sealed_by("a.post", "PointLight", &["range".to_string()])
                .as_deref(),
            Some("prefabs/post.prefab.ron")
        );
        // Renaming or moving what is inside a prefab is refused (it is the prefab's structure).
        let fx = go(
            &mut s,
            SceneCmd::Rename {
                id: "a.post".into(),
                name: "x".into(),
            },
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Toast(_))));
        // Apply the override to the prefab: one group across both files; undo takes both back.
        go(
            &mut s,
            SceneCmd::Select {
                id: "a.post".into(),
                extend: false,
                range: false,
            },
        );
        let fx = go(
            &mut s,
            SceneCmd::Apply {
                id: "a.post".into(),
                scope: Scope::All,
                link: "prefabs/post.prefab.ron".into(),
            },
        );
        assert!(
            fx.iter()
                .all(|e| !matches!(e, Effect::Toast(t) if format!("{t:?}").contains("Could not")))
        );
        assert_eq!(doc_text(&s, lv), before, "the override left the level");
        assert!(doc_text(&s, post).contains("intensity: 9000.0"));
        s.sync_scene();
        let sc = s.scene.scene.as_ref().unwrap();
        assert_eq!(
            sc.get("b.post")
                .unwrap()
                .component("PointLight")
                .unwrap()
                .value
                .field("intensity"),
            Some(&Value::Float(9000.0)),
            "every instance follows the prefab"
        );
        let mut fx = Vec::new();
        s.run(StudioCommand::ActivateDocument(lv.into()), &mut fx);
        assert!(s.session.as_mut().unwrap().docs_mut().undo_active());
        assert_eq!(doc_text(&s, lv), after);
        assert!(!doc_text(&s, post).contains("9000"));
        // Revert is one line, and the field goes back to the prefab's.
        go(
            &mut s,
            SceneCmd::Revert {
                id: "a".into(),
                what: Revert::All,
            },
        );
        assert_eq!(doc_text(&s, lv), before);
        // An instance of a prefab that contains this scene is a loop and is refused.
        let fx = go(
            &mut s,
            SceneCmd::Instantiate {
                of: "levels/lv.scene.ron".into(),
                parent: None,
                at: None,
            },
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::Toast(_))));
        // Instantiate adds one entity, selected.
        go(
            &mut s,
            SceneCmd::Instantiate {
                of: "prefabs/post.prefab.ron".into(),
                parent: None,
                at: None,
            },
        );
        assert!(
            s.scene.scene.as_ref().unwrap().get("lamp_post").is_some()
                || s.scene.scene.as_ref().unwrap().get("post").is_some()
        );
    }

    fn doc_text(s: &Studio, rel: &str) -> String {
        s.session
            .as_ref()
            .unwrap()
            .docs()
            .get(rel)
            .unwrap()
            .text()
            .to_string()
    }
}
