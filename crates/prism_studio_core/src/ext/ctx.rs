//! What a host function of the `editor` module sees: the extension's context ([`ExtCtx`]), the
//! registrations it made while activating ([`Registrations`]) and what a call produced ([`Out`]).
//!
//! The context lives as long as the extension's VM. The Studio's state (the open documents, the
//! selection) is **lent** for the duration of one call as an [`Env`]: a host function reaches it
//! through [`ExtCtx::env`], which fails outside a call (an extension cannot keep the session
//! around), and every document an edit touches joins **one batch**, so the whole command is one
//! undo step ([`ExtCtx::begin_call`], [`ExtCtx::finish_call`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gobo_host::Value;

use super::perm::Perms;
use super::widget::{Arena, Widget};
use crate::document::Document;
use crate::session::Session;

/// The Studio's state, lent to an extension for one call.
pub struct Env<'a> {
    /// The open project.
    pub session: &'a mut Session,
    /// The selected entities of the active scene (ids); the extension may change it.
    pub selection: Vec<String>,
    /// The extension changed the selection.
    pub selection_changed: bool,
}

/// A command an extension registered (palette, menu, shortcut, toolbar).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandReg {
    pub id: String,
    pub title: String,
    /// The function that runs it (`main::array`).
    pub handler: String,
    /// `cmd+shift+a` (`cmd` is the platform's command key).
    pub shortcut: Option<String>,
    /// `Tools/Array…`.
    pub menu: Option<String>,
    /// A glyph for the viewport toolbar.
    pub toolbar: Option<String>,
}

/// A dockable panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelReg {
    pub id: String,
    pub title: String,
    /// `fn build() -> Widget`.
    pub build: String,
}

/// A viewport tool: a mode with pointer events and gizmos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolReg {
    pub id: String,
    pub title: String,
    /// `fn pointer(e: Pointer)`.
    pub pointer: String,
    /// `fn draw()`: calls `editor::gizmo_*` and `editor::preview_*`.
    pub draw: String,
    pub glyph: Option<String>,
}

/// A named layer of the viewport's Show menu (`editor::layer`): a drawing the extension keeps in the
/// viewport whatever the tool, drawn again when the scene, the selection or the extension's state
/// changes. **A layer that is not shown is not drawn**: the Studio does not even call its `draw`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerReg {
    pub id: String,
    pub title: String,
    /// `fn draw()`: calls `editor::gizmo_*`.
    pub draw: String,
    /// Shown until the person turns it off in this project.
    pub default_on: bool,
}

/// An asset kind the extension adds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KindReg {
    pub id: String,
    /// `.foo.ron`.
    pub ext: String,
    pub title: String,
    /// `fn thumb(path: string) -> Widget`: the card the Assets browser shows.
    pub thumbnail: Option<String>,
    /// `fn inspect(path: string) -> Widget`: what Properties shows.
    pub inspector: Option<String>,
    /// The id of the panel that edits the asset (opened with the asset path in the state `asset`).
    pub open_as: Option<String>,
}

/// The type of a generator parameter.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamTy {
    Int { min: i64, max: i64 },
    Float { min: f64, max: f64 },
    Bool,
    Text,
    Choice(Vec<String>),
}

/// A field of a generator's form.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub label: String,
    pub ty: ParamTy,
    pub default: Value,
}

/// A "Generate…" entry.
#[derive(Clone, Debug, PartialEq)]
pub struct GeneratorReg {
    pub id: String,
    pub title: String,
    /// `fn run()`: reads its parameters with `editor::param_*`.
    pub run: String,
    pub params: Vec<Param>,
}

/// Everything an extension registered while `activate` ran.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registrations {
    pub commands: Vec<CommandReg>,
    pub panels: Vec<PanelReg>,
    pub tools: Vec<ToolReg>,
    pub layers: Vec<LayerReg>,
    pub kinds: Vec<KindReg>,
    pub generators: Vec<GeneratorReg>,
    pub on_save: Vec<String>,
    pub on_play_start: Vec<String>,
    pub on_play_stop: Vec<String>,
}

/// A shape an extension draws over the viewport.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Line {
        a: [f32; 3],
        b: [f32; 3],
    },
    /// A circle on the ground plane (around +Y).
    Circle {
        center: [f32; 3],
        radius: f32,
    },
    /// An axis-aligned box.
    Box {
        center: [f32; 3],
        size: [f32; 3],
    },
    /// A handle: a small square the pointer can hit; its `id` comes back in pointer events.
    Handle {
        id: String,
        at: [f32; 3],
    },
}

/// A drawn shape and its colour (linear-ish sRGB, 0..=1).
#[derive(Clone, Debug, PartialEq)]
pub struct Gizmo {
    pub shape: Shape,
    pub color: [f32; 4],
    /// Drawn in the **preview layer**: dimmer, under the gizmos, for what a tool is about to do.
    pub preview: bool,
}

/// Something an extension asked the Studio to do once the call is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    OpenPanel(String),
    ClosePanel(String),
    ActivateTool(Option<String>),
    /// Show or hide one of the extension's layers.
    SetLayer(String, bool),
    Toast(String),
    OpenDocument(String),
    /// A call to the running game (BRP: `world.mutate_resources` ...): method and params as JSON text.
    PlayCall(String, String),
}

/// What one call produced.
#[derive(Debug, Default)]
pub struct Out {
    pub effects: Vec<Effect>,
    pub gizmos: Vec<Gizmo>,
    /// Lines `print` and `log::*` wrote.
    pub log: Vec<String>,
}

/// The state a panel, a tool and a generator share: plain values by name. Changing one moves
/// [`Store::rev`], which is how the Studio knows to build a panel again.
#[derive(Clone, Debug, Default)]
pub struct Store {
    pub values: BTreeMap<String, Value>,
    pub rev: u64,
}

impl Store {
    /// Sets a value (no change, no new revision).
    pub fn set(&mut self, key: &str, v: Value) {
        if self.values.get(key) != Some(&v) {
            self.values.insert(key.to_string(), v);
            self.rev += 1;
        }
    }
}

/// A scene a generator builds in memory and writes as one file.
#[derive(Clone, Debug, Default)]
pub struct SceneBuilder {
    pub name: String,
    /// What the file is: a level (the default) or a prefab.
    pub role: prism_scene::Role,
    pub entities: Vec<prism_scene::SceneEntity>,
}

/// The documents and files one call touched, and the label of its undo step.
#[derive(Debug, Default)]
struct Batch {
    label: String,
    docs: Vec<String>,
    /// Files to create when the call ends well, `(asset path, text)`.
    files: Vec<(String, String)>,
}

const NO_CALL: &str = "the editor is not available here: call it from a command, a tool, a panel or a hook, not while the script loads";

/// The context of an extension's VM.
pub struct ExtCtx {
    /// The package id.
    pub id: String,
    pub perms: Perms,
    /// The project's folder.
    pub root: PathBuf,
    pub regs: Registrations,
    /// `activate` is running: registrations are allowed, edits are not.
    pub activating: bool,
    pub store: Store,
    pub arena: Arena,
    pub out: Out,
    pub scenes: Vec<SceneBuilder>,
    /// The values of the generator that runs (`editor::param_*`).
    pub params: BTreeMap<String, Value>,
    /// The Show menu's "Only selected" is on (`editor::only_selected`); the Studio sets it before a call.
    pub only_selected: bool,
    /// Which of this extension's layers are shown, by id (`editor::layer_visible`); set by the Studio before a call.
    pub layers: BTreeMap<String, bool>,
    /// The tree the last `build` returned.
    pub tree: Option<Widget>,
    deadline: Option<Instant>,
    budget: Duration,
    env: *mut Env<'static>,
    batch: Batch,
    /// The scene file the call last parsed: (document, its revision, the scene). Every read host
    /// function (`entities`, `components`, `field` ...) needs the parsed scene, and a command that
    /// loops over the entities calls them once per entity: parsing again each time made a 150 KB
    /// level an O(n²) call. Dropped when a call starts and whenever the call edits a document.
    scene_cache: Option<(String, u64, std::sync::Arc<prism_scene::Scene>)>,
    /// Scene files read from disk because no document of the Studio is open on them (a prefab an
    /// instance names): by project-relative path, with the file's modified time.
    closed_scenes: std::collections::HashMap<
        String,
        (
            Option<std::time::SystemTime>,
            std::sync::Arc<prism_scene::Scene>,
        ),
    >,
}

impl ExtCtx {
    /// A fresh context for the package `id`.
    pub fn new(id: &str, perms: Perms, root: PathBuf) -> ExtCtx {
        ExtCtx {
            id: id.to_string(),
            perms,
            root,
            regs: Registrations::default(),
            activating: false,
            store: Store::default(),
            arena: Arena::default(),
            out: Out::default(),
            scenes: Vec::new(),
            params: BTreeMap::new(),
            only_selected: false,
            layers: BTreeMap::new(),
            tree: None,
            deadline: None,
            budget: Duration::from_millis(250),
            env: std::ptr::null_mut(),
            batch: Batch::default(),
            scene_cache: None,
            closed_scenes: std::collections::HashMap::new(),
        }
    }

    /// The parsed scene of an open document, parsed once per call (and again after an edit).
    /// A scene or prefab file nothing has open, read from the project folder (read only, cached by
    /// its modified time): what a script sees of the prefab an instance names.
    pub fn closed_scene(
        &mut self,
        rel: &str,
    ) -> Result<std::sync::Arc<prism_scene::Scene>, String> {
        let not_open =
            || format!("`{rel}` is not open: call editor::open_document(\"{rel}\") first");
        let readable = rel.ends_with(".scene.ron") || rel.ends_with(".prefab.ron");
        let path = self.root.join(rel);
        if !readable || rel.contains("..") || !path.is_file() {
            return Err(not_open());
        }
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some((m, s)) = self.closed_scenes.get(rel)
            && *m == modified
        {
            return Ok(s.clone());
        }
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let scene =
            std::sync::Arc::new(prism_scene::format::read(&text).map_err(|e| e.to_string())?);
        if self.closed_scenes.len() > 256 {
            self.closed_scenes.clear();
        }
        self.closed_scenes
            .insert(rel.to_string(), (modified, scene.clone()));
        Ok(scene)
    }

    pub fn parsed_scene(
        &mut self,
        rel: &str,
        parse: impl FnOnce(&Document) -> Result<prism_scene::Scene, String>,
    ) -> Result<std::sync::Arc<prism_scene::Scene>, String> {
        let revision = self.doc_ref(rel)?.revision();
        if let Some((r, v, s)) = &self.scene_cache
            && r == rel
            && *v == revision
        {
            return Ok(s.clone());
        }
        let scene = std::sync::Arc::new(parse(self.doc_ref(rel)?)?);
        self.scene_cache = Some((rel.to_string(), revision, scene.clone()));
        Ok(scene)
    }

    /// The wall-clock budget of a call (the VM's fuel is the other limit).
    pub fn set_budget(&mut self, d: Duration) {
        self.budget = d;
    }

    /// Starts a call: lends the Studio's state, names the undo step, starts the clock.
    ///
    /// # Safety
    /// `env` must stay alive and unmoved until [`ExtCtx::finish_call`].
    pub unsafe fn begin_call(&mut self, env: &mut Env<'_>, label: &str) {
        self.env = (env as *mut Env<'_>).cast::<Env<'static>>();
        self.batch = Batch {
            label: label.to_string(),
            ..Batch::default()
        };
        self.out = Out::default();
        self.arena.clear();
        self.scenes.clear();
        self.scene_cache = None;
        self.deadline = Some(Instant::now() + self.budget);
    }

    /// Ends a call: closes every batch (one undo step per document), and creates the files the
    /// call asked for; a call that failed takes its edits back and writes nothing. Returns the
    /// problem of the file step, if there was one.
    pub fn finish_call(&mut self, ok: bool) -> Option<String> {
        let mut problem = None;
        // SAFETY: `begin_call`'s caller keeps the environment alive until here.
        if let Some(env) = unsafe { self.env.as_mut() } {
            for rel in std::mem::take(&mut self.batch.docs) {
                if let Some(d) = env.session.docs_mut().get_mut(&rel) {
                    d.end_batch();
                    if !ok {
                        d.undo();
                    }
                }
            }
            let files = std::mem::take(&mut self.batch.files);
            if ok && !files.is_empty() {
                let label = self.batch.label.clone();
                if let Err(e) = env.session.create_files(&label, &files) {
                    problem = Some(e.to_string());
                }
            }
        }
        self.env = std::ptr::null_mut();
        self.deadline = None;
        self.batch = Batch::default();
        problem
    }

    /// The lent state. Fails outside a call.
    pub fn env(&mut self) -> Result<&mut Env<'static>, String> {
        self.check_time()?;
        // SAFETY: set by `begin_call`, whose caller keeps it alive until `finish_call`.
        unsafe { self.env.as_mut() }.ok_or_else(|| NO_CALL.to_string())
    }

    /// Whether a call is running.
    pub fn in_call(&self) -> bool {
        !self.env.is_null()
    }

    /// Fails when the call has used its time.
    pub fn check_time(&self) -> Result<(), String> {
        match self.deadline {
            Some(d) if Instant::now() > d => Err(format!(
                "{} used more than {} ms in one call: stopped (a command must not run for long)",
                self.id,
                self.budget.as_millis()
            )),
            _ => Ok(()),
        }
    }

    /// The label of the undo step of this call.
    pub fn label(&self) -> &str {
        &self.batch.label
    }

    /// A document for reading.
    pub fn doc_ref(&mut self, rel: &str) -> Result<&Document, String> {
        let env = self.env()?;
        env.session.docs().get(rel).ok_or_else(|| {
            format!("`{rel}` is not open: call editor::open_document(\"{rel}\") first")
        })
    }

    /// A document for editing: it joins the call's batch.
    pub fn doc(&mut self, rel: &str) -> Result<&mut Document, String> {
        if self.activating {
            return Err("documents cannot be edited while the script loads".into());
        }
        let label = self.batch.label.clone();
        let first = !self.batch.docs.iter().any(|d| d == rel);
        self.scene_cache = None;
        self.check_time()?;
        // SAFETY: set by `begin_call`, whose caller keeps it alive until `finish_call`.
        let env = unsafe { self.env.as_mut() }.ok_or_else(|| NO_CALL.to_string())?;
        let d = env.session.docs_mut().get_mut(rel).ok_or_else(|| {
            format!("`{rel}` is not open: call editor::open_document(\"{rel}\") first")
        })?;
        if let Some(why) = d.read_only() {
            return Err(format!("`{rel}` is read-only ({why})"));
        }
        if first {
            d.begin_batch(&label);
            self.batch.docs.push(rel.to_string());
        }
        Ok(d)
    }

    /// Queues a file to create when the call ends well.
    pub fn queue_file(&mut self, asset_path: &str, text: String) {
        if let Some(f) = self.batch.files.iter_mut().find(|(p, _)| p == asset_path) {
            f.1 = text;
        } else {
            self.batch.files.push((asset_path.to_string(), text));
        }
    }

    /// Whether a file is queued.
    pub fn is_queued(&self, asset_path: &str) -> bool {
        self.batch.files.iter().any(|(p, _)| p == asset_path)
    }
}
