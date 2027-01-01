//! A session: one open project with its documents, its file watcher and its build (S2).
//!
//! `Session` is what the Studio's UI holds while a project is open. It has no UI and no Bevy: the
//! UI calls its methods and reads its state, and [`Session::poll`] turns what the background
//! threads produced (file changes, Cargo's output) into [`SessionEvent`]s. Everything a window
//! test would check (open, edit, save, an external change, a build) is checked here with no window.
//!
//! The watcher and the build run on their own threads and call the [`Waker`] after they send, so a
//! UI that sleeps between frames wakes up and calls `poll`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::build::{BuildEvent, BuildHandle, BuildRunner, BuildState, CargoOptions};
use crate::document::{DocEvent, Documents};
use crate::error::Error;
use crate::import::{ImportEdit, TextureImport};
use crate::kind::KindRegistry;
use crate::library::Library;
use crate::ops::{Applied, Assets, DeletePlan, MovePlan, OpError, ProjectUndo};
use crate::play::{ChangeClass, Play, PlayChange, PlayMode, PlayOptions, PlayState};
use crate::project::{Compat, Project};
use crate::scaffold::{self, NewProject};
use crate::thumbs::Thumbnailer;
use crate::wake::Waker;
use crate::watch::{ChangeKind, FileClass, ProjectWatcher, WatchBatch, WatchConfig};

mod timeline;
pub use timeline::{Entry, EntryKind, Stepped};

/// What [`Session::poll`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something happened to an open document because its file changed.
    Doc(DocEvent),
    /// The build produced events (the state changed).
    Build,
    /// The export produced events (S14).
    Export,
    /// Files appeared, vanished or were renamed in the project (a file list is stale).
    FilesChanged,
    /// The asset library finished loading (the first scan of the project).
    LibraryReady,
    /// The assets changed **from outside the Studio** (an editor, `git`, Finder): what the library
    /// found different. The Studio's own operations update the library as they write, so their
    /// echo from the watcher is not reported.
    AssetsChanged(crate::library::Refreshed),
    /// `Prism.toml` changed on disk and was read again (`Err`: it did not read; the old one stays).
    ManifestReloaded(std::result::Result<(), String>),
    /// Rust source or `Cargo.toml` changed since the last build.
    SourceChanged,
    /// Play changed: the state, the console, the profiler, the live world or a hot-reload note.
    Play(PlayChange),
}

/// The Play build that last succeeded ([`Session::last_good_build`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastGood {
    pub exe: PathBuf,
    /// It was built with the Studio link.
    pub linked: bool,
    /// Unix seconds when it was built.
    pub at_secs: u64,
}

/// Why a project did not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The project's pins do not match this Studio.
    #[error(
        "{name} targets Prism {project} but this Studio edits Prism {studio}: the Upgrade assistant is not built yet"
    )]
    Incompatible {
        /// The project's name.
        name: String,
        /// What the project pins.
        project: String,
        /// What this Studio targets.
        studio: String,
    },
    /// Anything else: no `Prism.toml`, a manifest that does not read, a newer format.
    #[error(transparent)]
    Core(Box<Error>),
}

impl From<Error> for OpenError {
    fn from(e: Error) -> Self {
        OpenError::Core(Box::new(e))
    }
}

/// An open project.
pub struct Session {
    project: Project,
    docs: Documents,
    registry: Arc<KindRegistry>,
    /// The kinds editor extensions added (`(id, pattern)`), on top of the built-in ones.
    extra_kinds: Vec<(String, String)>,
    // The channels are `Send` but not `Sync`; the mutexes make the session shareable as a Bevy
    // resource. Only `poll` and the build calls (which take `&mut self`) use them.
    watcher: Mutex<Option<ProjectWatcher>>,
    build: Mutex<Option<BuildHandle>>,
    build_state: BuildState,
    /// The export that runs (S14), and what the Export panel shows of the last one.
    export: Mutex<Option<crate::export::ExportHandle>>,
    export_state: crate::export::ExportState,
    export_revision: u64,
    /// A build was started at least once in this session.
    built: bool,
    /// Source changed after the last build started.
    source_stale: bool,
    /// When the last build started: a file last written before that is not newer than the build.
    build_started: Option<std::time::SystemTime>,
    wake: Option<Waker>,
    target_dir: Option<PathBuf>,
    files: Mutex<Option<Arc<Vec<String>>>>,
    /// Incremented for every change of what the build panel shows.
    build_revision: u64,
    library: Mutex<LibraryCell>,
    /// The watcher said something while the library was loading: read the disk again once it is.
    stale_during_load: bool,
    project_undo: ProjectUndo,
    thumbs: Thumbnailer,
    /// Grows with every change of the assets, the project stack or the library's state.
    assets_revision: u64,
    /// The game: its process, its console, the link to it (S7).
    play: Play,
    /// The Cargo build that runs is Play's: when it ends the game starts.
    play_build: bool,
    /// The Cargo build that runs was started by a change of runtime packages (K3): when it ends
    /// the game's schema is dumped again.
    pkg_build: bool,
    /// The runtime packages the game was last built with: id, version, folder.
    native_sig: Vec<(String, String, PathBuf)>,
    /// A runtime package changed while a build was running: build again when it ends.
    native_rebuild_pending: bool,
    /// What the last runtime package change said the game still needs (`Wiring`), if anything.
    native_notice: Option<String>,
    /// The game is built with the link feature (so it will say hello).
    play_linked: bool,
    /// The Play build is a release one ("Play optimized": the link and the embed, optimised code).
    play_optimized: bool,
    /// How Play launches the game (the last choice; Restart repeats it).
    play_mode: PlayMode,
    last_good: Option<LastGood>,
    /// Stop was asked as the first half of Restart.
    restart_after_stop: bool,
}

/// `(asset path prefix, folder)` of every mounted package folder, for the documents.
fn package_mounts(project: &Project) -> Vec<(String, PathBuf)> {
    project
        .asset_roots()
        .into_iter()
        .filter_map(|r| r.package.map(|p| (p.prefix, r.path)))
        .collect()
}

/// Prism's own asset kinds, then those the installed packages declare (`[[asset_kinds]]` in their
/// `package.toml`), then those the editor extensions registered.
pub fn kind_registry(project: &Project, extension_kinds: &[(String, String)]) -> KindRegistry {
    let mut reg = KindRegistry::builtin();
    reg.register_package_kinds(
        project
            .packages()
            .iter()
            .filter_map(|m| m.manifest.as_ref()),
    );
    for (id, pattern) in extension_kinds {
        reg.register(crate::kind::KindSpec::new(
            crate::kind::KindId::new(id.clone()),
            &[pattern.as_str()],
            crate::kind::Refs::Leaf,
        ));
    }
    reg
}

/// A note for the log without a logging dependency (the core has none): stderr.
fn tracing_note(msg: &str) {
    eprintln!("prism: {msg}");
}

/// The open documents among `dirty` that an operation would lose edits in.
fn blocked(dirty: &[String], at_risk: &[String]) -> std::result::Result<(), OpError> {
    let hit: Vec<String> = dirty
        .iter()
        .filter(|d| at_risk.contains(d))
        .cloned()
        .collect();
    if hit.is_empty() {
        Ok(())
    } else {
        Err(OpError::DirtyDocuments(hit))
    }
}

/// Scans the project on a background thread.
fn spawn_library(
    project: &Project,
    registry: &Arc<KindRegistry>,
    wake: Option<Waker>,
) -> LibraryCell {
    let (tx, rx) = mpsc::channel();
    let (project, registry) = (project.clone(), registry.clone());
    let spawned = std::thread::Builder::new()
        .name("prism-library".into())
        .spawn(move || {
            let result = Library::load(&project, &registry).map_err(|e| e.to_string());
            let _ = tx.send(result);
            if let Some(w) = wake {
                w.wake();
            }
        });
    match spawned {
        Ok(_) => LibraryCell::Loading(rx),
        Err(e) => LibraryCell::Failed(e.to_string()),
    }
}

/// The library: loading in the background, ready, or failed.
enum LibraryCell {
    Loading(Receiver<std::result::Result<Library, String>>),
    Ready(Box<Library>),
    Failed(String),
}

/// Where the asset library is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryStatus {
    /// The first scan is running on a background thread.
    Loading,
    /// Ready to browse.
    Ready,
    /// The scan failed: why.
    Failed(String),
}

impl Session {
    /// Opens the project at `path` (its directory, or any file in it). Refuses a project that pins
    /// another Prism minor ([`Project::compatibility`], §1.2 "Versioning"); a Bevy mismatch is
    /// only reported (see [`Session::compat`]).
    pub fn open(
        path: impl AsRef<Path>,
        wake: Option<Waker>,
    ) -> std::result::Result<Self, OpenError> {
        Self::open_in(path, wake, None)
    }

    /// As [`Session::open`], with the packages resolved against the registry at `home` (tests and
    /// the scripted check use a temporary one; the default is `$PRISM_HOME`, else `~/.prism`).
    pub fn open_in(
        path: impl AsRef<Path>,
        wake: Option<Waker>,
        home: Option<PathBuf>,
    ) -> std::result::Result<Self, OpenError> {
        let mut project = Project::open(path)?;
        if home.is_some() {
            project.set_registry_home(home);
        }
        let compat = project.compatibility();
        if let Some(m) = &compat.prism {
            return Err(OpenError::Incompatible {
                name: project.manifest().project.name.clone(),
                project: m.project.clone(),
                studio: m.studio.clone(),
            });
        }
        let registry = Arc::new(kind_registry(&project, &[]));
        let mut docs = Documents::new(project.root(), registry.clone());
        docs.set_mounts(package_mounts(&project));
        let watcher = ProjectWatcher::start(
            &project,
            registry.clone(),
            WatchConfig {
                wake: wake.clone(),
                ..WatchConfig::default()
            },
        )?;
        // Best effort: a read-only checkout still opens.
        let _ = project.ensure_prism_dir();
        crate::ops::prune_trash(&project, 14);
        docs.history().prune();
        // the Gobo modules of installed packages are linked into the scripts root (before the first
        // scan, which would race with a link that is taken away)
        if let Err(e) = crate::pkg::install::sync_script_links(&project) {
            tracing_note(&format!("package scripts not linked: {e}"));
        }
        let library = spawn_library(&project, &registry, wake.clone());
        let thumbs = Thumbnailer::new(project.thumbs_dir(), wake.clone());
        let play = Play::new(
            project.root(),
            // script paths in logs are relative to the scripts root (`game.gobo:17`) or the project
            &[project.manifest().scripts.root.clone()],
            wake.clone().unwrap_or_else(|| Waker::new(|| {})),
        );
        let mut session = Self {
            project,
            docs,
            registry,
            extra_kinds: Vec::new(),
            watcher: Mutex::new(Some(watcher)),
            build: Mutex::new(None),
            build_state: BuildState::default(),
            export: Mutex::new(None),
            export_state: crate::export::ExportState::default(),
            export_revision: 0,
            built: false,
            source_stale: false,
            build_started: None,
            wake,
            target_dir: None,
            files: Mutex::new(None),
            build_revision: 0,
            library: Mutex::new(library),
            stale_during_load: false,
            project_undo: ProjectUndo::default(),
            thumbs,
            assets_revision: 1,
            play,
            play_build: false,
            pkg_build: false,
            native_sig: Vec::new(),
            native_rebuild_pending: false,
            native_notice: None,
            play_linked: false,
            play_optimized: false,
            play_mode: PlayMode::Debug,
            last_good: None,
            restart_after_stop: false,
        };
        session.last_good = session.read_last_good();
        // the generated crate of the runtime packages (a fresh checkout does not have it)
        session.native_sig = session.native_signature();
        if let Err(e) = crate::pkg::native::sync(&session.project) {
            tracing_note(&format!("runtime packages: the crate was not written: {e}"));
        }
        Ok(session)
    }

    /// Creates a project in `dir` (see [`scaffold::create_project`]) and opens it.
    pub fn create(
        dir: &Path,
        new: &NewProject,
        wake: Option<Waker>,
    ) -> std::result::Result<Self, OpenError> {
        scaffold::create_project(dir, new)?;
        Self::open(dir, wake)
    }

    /// The project.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The main scene: `project.startup_scene` (an asset path). Studio opens it when a project
    /// opens with no session to restore, and the game starts there.
    pub fn main_scene(&self) -> Option<&str> {
        self.project.manifest().project.startup_scene.as_deref()
    }

    /// Makes the scene `asset` the main scene (`None` clears it): one line of `Prism.toml`,
    /// written at once (the manifest is not part of the undo stack). Refuses a file that is not a
    /// scene of the library.
    pub fn set_main_scene(&mut self, asset: Option<&str>) -> std::result::Result<bool, String> {
        if let Some(a) = asset {
            let is_scene = self
                .with_library(|l| {
                    l.get(a)
                        .is_some_and(|f| f.kind == crate::kind::kinds::SCENE)
                })
                .unwrap_or(false);
            if !is_scene {
                return Err(format!("`{a}` is not a scene"));
            }
        }
        if self.main_scene() == asset {
            return Ok(false);
        }
        let manifest = self.project.manifest_path();
        let before = fs::read(&manifest).ok();
        let doc = self.project.manifest_doc_mut();
        doc.set_startup_scene(asset).map_err(|e| e.to_string())?;
        let wrote = self.project.save_manifest().map_err(|e| e.to_string())?;
        if wrote {
            // a change of the project's own file is a step of the project stack like any other
            let after = fs::read(&manifest).ok();
            self.project_undo.record(crate::ops::Group::new(
                match asset {
                    Some(_) => "Set the main scene",
                    None => "Clear the main scene",
                }
                .to_string(),
                vec![crate::ops::Change::Write {
                    path: manifest,
                    before,
                    after,
                }],
            ));
        }
        self.assets_revision += 1;
        Ok(wrote)
    }

    /// Its name (`Prism.toml`).
    pub fn name(&self) -> &str {
        &self.project.manifest().project.name
    }

    /// Its directory.
    pub fn root(&self) -> &Path {
        self.project.root()
    }

    /// The pins against this Studio (a Bevy mismatch is a warning, not a refusal).
    pub fn compat(&self) -> Compat {
        self.project.compatibility()
    }

    /// Adds the asset kinds editor extensions registered (`(kind id, pattern)`: `("foo", ".foo.ron")`)
    /// to the built-in ones, replacing what an earlier call added. Files are classified by the new
    /// set from now on and the library reads the disk again. Returns whether anything changed.
    pub fn set_extension_kinds(&mut self, kinds: &[(String, String)]) -> bool {
        if self.extra_kinds == kinds {
            return false;
        }
        self.extra_kinds = kinds.to_vec();
        self.rebuild_registry();
        self.refresh_library();
        self.assets_revision += 1;
        true
    }

    /// Builds the kinds again (Prism's, the packages', the extensions') and gives them to the
    /// documents.
    fn rebuild_registry(&mut self) {
        let reg = Arc::new(kind_registry(&self.project, &self.extra_kinds));
        self.registry = reg.clone();
        self.docs.set_registry(reg);
    }

    /// The asset kinds.
    pub fn registry(&self) -> &Arc<KindRegistry> {
        &self.registry
    }

    /// The open documents.
    pub fn docs(&self) -> &Documents {
        &self.docs
    }

    /// The open documents, to edit.
    pub fn docs_mut(&mut self) -> &mut Documents {
        &mut self.docs
    }

    // ---- files ----

    /// The project's text files worth opening, project-relative, sorted: `Prism.toml`,
    /// `Cargo.toml`, `src/**.rs`, and the asset roots' RON, graph, shader, script, TOML and
    /// Markdown files. Cached until a file appears or vanishes.
    pub fn files(&self) -> Arc<Vec<String>> {
        let mut cache = self.files.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(files) = cache.as_ref() {
            return files.clone();
        }
        let mut out = Vec::new();
        let root = self.project.root().to_path_buf();
        for rel in ["Prism.toml", "Cargo.toml"] {
            if root.join(rel).is_file() {
                out.push(rel.to_string());
            }
        }
        let mut dirs: Vec<PathBuf> = vec![root.join("src")];
        dirs.extend(self.project.asset_roots().into_iter().map(|r| r.base()));
        dirs.extend(self.project.layout().extension_roots);
        for dir in dirs {
            collect_text_files(&root, &dir, &mut out, 0);
        }
        out.sort();
        out.dedup();
        let files = Arc::new(out);
        *cache = Some(files.clone());
        files
    }

    // ---- the build ----

    /// Where Cargo puts its output (`CARGO_TARGET_DIR`); `None`: the project's own `target/`.
    pub fn set_target_dir(&mut self, dir: Option<PathBuf>) {
        self.target_dir = dir;
    }

    /// What the build panel shows.
    pub fn build_state(&self) -> &BuildState {
        &self.build_state
    }

    /// Changes whenever [`Session::build_state`] does.
    pub fn build_revision(&self) -> u64 {
        self.build_revision
    }

    /// Whether Cargo is running.
    pub fn build_running(&self) -> bool {
        self.build_state.running
    }

    /// Whether Rust source or `Cargo.toml` changed since the last build started.
    pub fn build_is_stale(&self) -> bool {
        self.source_stale
    }

    /// Whether a build ran in this session.
    pub fn has_built(&self) -> bool {
        self.built
    }

    /// Starts `cargo build` (`check: false`) or `cargo check` in the project. `Err` if Cargo is
    /// already running or cannot start.
    pub fn start_build(&mut self, check: bool) -> io::Result<()> {
        if self.build_running() {
            return Err(io::Error::other("a build is already running"));
        }
        let mut options = if check {
            CargoOptions::check()
        } else {
            CargoOptions::build()
        };
        // The same features as Play (debug): the link turns Bevy features on, so a build without it
        // is a second set of every Bevy crate (about 90 units, minutes) that Play then builds
        // again, and the other way round.
        options.features.extend(link_feature(&self.project));
        self.start_cargo(options, false)
    }

    fn start_cargo(&mut self, mut options: CargoOptions, for_play: bool) -> io::Result<()> {
        options.wake = self.wake.clone();
        options.target_dir = self.target_dir.clone();
        let handle = BuildRunner::spawn(&self.project, options)?;
        *self.build.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        self.build_state = BuildState {
            running: true,
            ..BuildState::default()
        };
        self.built = true;
        self.play_build = for_play;
        self.pkg_build = false;
        self.source_stale = false;
        self.build_started = Some(std::time::SystemTime::now());
        self.build_revision += 1;
        Ok(())
    }

    // ---- export (S14) ----

    /// What the Export panel shows: the stages, the log, Cargo's output and the outcome.
    pub fn export_state(&self) -> &crate::export::ExportState {
        &self.export_state
    }

    /// Changes whenever [`Session::export_state`] does.
    pub fn export_revision(&self) -> u64 {
        self.export_revision
    }

    pub fn export_running(&self) -> bool {
        self.export
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Whether an export ran in this session.
    pub fn has_exported(&self) -> bool {
        self.export_state.stage.is_some()
    }

    /// Starts an export on a background thread. `Err` if one is already running.
    pub fn start_export(&mut self, mut options: crate::export::ExportOptions) -> io::Result<()> {
        if self.export_running() {
            return Err(io::Error::other("an export is already running"));
        }
        options.wake = self.wake.clone();
        if options.target_dir.is_none() {
            options.target_dir = self.target_dir.clone();
        }
        let handle = crate::export::start(self.project.clone(), options);
        *self.export.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        self.export_state = crate::export::ExportState::default();
        self.export_revision += 1;
        Ok(())
    }

    /// Stops the export (Cargo, the copy) and removes the partial bundle. The outcome arrives as
    /// an event.
    pub fn cancel_export(&self) {
        if let Some(h) = self
            .export
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            h.cancel();
        }
    }

    /// Sets fields of the Export form in `Prism.toml` (`[export]`, a profile's features) as one
    /// step of the project's undo stack. Every text must pass [`export::fields::check`]; a
    /// refused one stops the whole edit and nothing is written. Returns whether the file changed.
    pub fn set_export_fields(
        &mut self,
        label: &str,
        edits: &[(crate::export::fields::Field, String)],
    ) -> std::result::Result<bool, String> {
        use crate::export::fields;
        for (f, text) in edits {
            let c = fields::check(&self.project, f, text);
            if let Some(e) = c.error {
                return Err(format!("{}: {e}", f.label()));
            }
        }
        let manifest = self.project.manifest_path();
        let before = fs::read(&manifest).ok();
        let backup = self.project.manifest_doc().clone();
        for (f, text) in edits {
            if let Err(e) = fields::apply(self.project.manifest_doc_mut(), f, text) {
                *self.project.manifest_doc_mut() = backup;
                return Err(e);
            }
        }
        let wrote = self.project.save_manifest().map_err(|e| e.to_string())?;
        if wrote {
            let after = fs::read(&manifest).ok();
            self.project_undo.record(crate::ops::Group::new(
                label.to_string(),
                vec![crate::ops::Change::Write {
                    path: manifest,
                    before,
                    after,
                }],
            ));
            self.assets_revision += 1;
        }
        Ok(wrote)
    }

    /// Writes the build number of an export back to `Prism.toml` (`[export] build`). It follows
    /// the export; it is not a step of the undo stack.
    pub fn set_export_build(&mut self, build: u32) -> std::result::Result<(), String> {
        self.project
            .manifest_doc_mut()
            .set(&["export", "build"], i64::from(build))
            .map_err(|e| e.to_string())?;
        self.project.save_manifest().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn poll_export(&mut self) -> bool {
        let mut guard = self.export.lock().unwrap_or_else(|e| e.into_inner());
        let Some(handle) = guard.as_ref() else {
            return false;
        };
        let mut changed = false;
        let mut done = false;
        for event in handle.events().try_iter() {
            done |= matches!(event, crate::export::ExportEvent::Finished(_));
            self.export_state.apply(&event);
            changed = true;
        }
        if done {
            *guard = None;
        }
        drop(guard);
        if changed {
            self.export_revision += 1;
        }
        changed
    }

    // ---- play ----

    /// The game: its state, console, profiler and live world.
    pub fn play(&self) -> &Play {
        &self.play
    }

    pub fn play_mut(&mut self) -> &mut Play {
        &mut self.play
    }

    /// Builds the game (with the `studio` feature if its `Cargo.toml` has one) and starts it in its
    /// own process when the build succeeds. `Err` if a build is running or Cargo cannot start.
    pub fn start_play(&mut self) -> io::Result<()> {
        self.start_play_mode(PlayMode::Debug)
    }

    /// [`Session::start_play`], or **Run Standalone** (`PlayMode::Standalone`): a release build
    /// without the Studio link, in the game's own window.
    pub fn start_play_mode(&mut self, mode: PlayMode) -> io::Result<()> {
        self.start_play_inner(mode, false)
    }

    /// **Play optimized**: the same as Play (the Studio link, embedded in the Game tab, the Gobo
    /// debugger) but built in release, for a game whose debug build is too slow to judge by.
    pub fn start_play_optimized(&mut self) -> io::Result<()> {
        self.start_play_inner(PlayMode::Debug, true)
    }

    /// Whether the last Play was built in release (see [`Session::start_play_optimized`]).
    pub fn play_optimized(&self) -> bool {
        self.play_optimized
    }

    fn start_play_inner(&mut self, mode: PlayMode, optimized: bool) -> io::Result<()> {
        if self.play.state().is_active() {
            return Err(io::Error::other("the game is already running"));
        }
        if self.build_running() {
            return Err(io::Error::other("a build is already running"));
        }
        let mut options = CargoOptions::build();
        match mode {
            PlayMode::Debug => {
                let feature = link_feature(&self.project);
                self.play_linked = feature.is_some();
                options.features.extend(feature);
                if optimized {
                    options.profile = Some("release".into());
                }
            }
            PlayMode::Standalone => {
                self.play_linked = false;
                options.profile = Some("release".into());
            }
        }
        self.play_mode = mode;
        self.play_optimized = optimized && mode == PlayMode::Debug;
        self.start_cargo(options, true)?;
        self.play.begin_build();
        Ok(())
    }

    /// How the last Play was (or the next will be) launched.
    pub fn play_mode(&self) -> PlayMode {
        self.play_mode
    }

    /// Ends Play: cancels the build, or stops the game (SIGTERM to its process group, then SIGKILL).
    pub fn stop_play(&mut self) {
        self.restart_after_stop = false;
        match self.play.state() {
            PlayState::Building => self.cancel_build(),
            s if s.has_process() => self.play.stop(),
            _ => {}
        }
    }

    /// Stops the game and starts it again (building first if the source changed).
    pub fn restart_play(&mut self) -> io::Result<()> {
        if self.play.state().has_process() {
            self.restart_after_stop = true;
            self.play.stop();
            Ok(())
        } else {
            self.start_play_mode(self.play_mode)
        }
    }

    fn under_asset_root(&self, rel: &str) -> bool {
        self.project.asset_roots().iter().any(|r| {
            let name = r.name.trim_matches('/');
            rel.starts_with(&format!("{name}/"))
        })
    }

    /// The executable of the Play build: the binary of the project's own package.
    fn play_executable(&self) -> Option<PathBuf> {
        let name = cargo_package_name(&self.project)
            .unwrap_or_else(|| self.project.manifest().project.name.clone());
        let bins: Vec<&crate::build::Artifact> = self
            .build_state
            .artifacts
            .iter()
            .filter(|a| a.executable.is_some() && a.kinds.iter().any(|k| k == "bin"))
            .collect();
        bins.iter()
            .find(|a| a.package == name || a.target == name)
            .or_else(|| bins.first())
            .and_then(|a| a.executable.clone())
    }

    /// The Play build ended: start the game, or say why not.
    fn after_play_build(&mut self) {
        use crate::build::Outcome;
        let Some(f) = self.build_state.finished.clone() else {
            return;
        };
        if f.outcome != Outcome::Success {
            let errors = self.build_state.errors();
            self.play
                .build_failed(f.outcome == Outcome::Cancelled, errors);
            return;
        }
        self.play.build_took(f.duration);
        match self.play_executable() {
            Some(exe) => {
                let standalone = self.play_mode == PlayMode::Standalone;
                if !standalone {
                    self.remember_good_build(&exe);
                    if self.play_linked {
                        self.dump_schema(&exe);
                    }
                }
                let _ = self.play.launch(PlayOptions {
                    standalone,
                    exe,
                    cwd: self.project.root().to_path_buf(),
                    env: Vec::new(),
                    expect_link: self.play_linked,
                });
            }
            None => {
                self.play.build_failed(false, 0);
                self.play.note(
                    prism_slp::Level::Error,
                    "Play: the build made no executable (is this project a binary crate?)",
                    None,
                );
            }
        }
    }

    /// The game's types for Add Component > Game: a build with the link writes its type registry
    /// (`PRISM_DUMP_SCHEMA`, no window, a moment) to `.prism/schema/game.json`, which the picker and
    /// Properties read. It runs beside the game's launch and never blocks it.
    pub fn dump_schema(&self, exe: &Path) {
        let (exe, root, file) = (
            exe.to_path_buf(),
            self.project.root().to_path_buf(),
            self.project.schema_dir().join("game.json"),
        );
        std::thread::spawn(move || {
            crate::pkg::rebuild::dump_schema(&root, &file, &exe);
        });
    }

    fn last_good_file(&self) -> PathBuf {
        self.project.prism_dir().join("last_good_build.json")
    }

    fn remember_good_build(&mut self, exe: &Path) {
        let at = crate::config::now();
        let v = serde_json::json!({ "exe": exe, "linked": self.play_linked, "at": at });
        if self.project.prism_dir().is_dir()
            && let Ok(b) = serde_json::to_vec_pretty(&v)
        {
            let _ = crate::util::write_atomic(&self.last_good_file(), &b);
        }
        self.last_good = Some(LastGood {
            exe: exe.to_path_buf(),
            linked: self.play_linked,
            at_secs: at,
        });
    }

    fn read_last_good(&self) -> Option<LastGood> {
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(self.last_good_file()).ok()?).ok()?;
        Some(LastGood {
            exe: PathBuf::from(v.get("exe")?.as_str()?),
            linked: v.get("linked").and_then(|l| l.as_bool()).unwrap_or(false),
            at_secs: v.get("at").and_then(|a| a.as_u64()).unwrap_or(0),
        })
    }

    /// The executable of the last Play build that succeeded, and when it was built: still on disk
    /// (a failed build leaves it alone). `None` before the first good build. Cheap: kept in memory.
    pub fn last_good_build(&self) -> Option<LastGood> {
        self.last_good.clone().filter(|g| g.exe.is_file())
    }

    /// Plays the last good build without building. `Err` if there is none, or something runs.
    pub fn play_last_good(&mut self) -> io::Result<()> {
        if self.play.state().has_process() || self.build_running() {
            return Err(io::Error::other("the game is already running"));
        }
        let good = self
            .last_good_build()
            .ok_or_else(|| io::Error::other("there is no earlier good build"))?;
        self.play_linked = good.linked;
        self.play_mode = PlayMode::Debug;
        self.play.launch(PlayOptions {
            standalone: false,
            exe: good.exe,
            cwd: self.project.root().to_path_buf(),
            env: Vec::new(),
            expect_link: good.linked,
        })
    }

    /// Asks the running build to stop; the outcome arrives as `Finished { Cancelled }`.
    pub fn cancel_build(&mut self) {
        if let Some(h) = self
            .build
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            h.cancel();
        }
    }

    // ---- polling ----

    /// Takes in what the background threads produced: file changes (applied to the documents,
    /// the manifest and the file list) and build events. Cheap when there is nothing.
    pub fn poll(&mut self) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        let mut play_notes = Vec::new();
        let batches: Vec<WatchBatch> = {
            let guard = self.watcher.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_ref()
                .map(|w| w.events().try_iter().collect())
                .unwrap_or_default()
        };
        for batch in &batches {
            events.extend(
                self.docs
                    .apply_batch(batch)
                    .into_iter()
                    .map(SessionEvent::Doc),
            );
            // a linked package's file changed: its copy in the project follows, and the game sees that one
            if (batch.rescan
                || batch
                    .changes
                    .iter()
                    .any(|c| c.class == FileClass::LinkedSource))
                && self.sync_linked()
            {
                self.assets_revision += 1;
            }
            let mut files = false;
            let mut assets = batch.rescan;
            for c in &batch.changes {
                if matches!(c.kind, ChangeKind::Modified | ChangeKind::Created) {
                    let class = match &c.class {
                        FileClass::RustSource => Some(ChangeClass::Rust),
                        FileClass::Cargo if !c.rel.ends_with("Cargo.lock") => {
                            Some(ChangeClass::Rust)
                        }
                        // a script is a script even where the scripts folder is mounted as an asset
                        // root: the game reloads it through Gobo, not through Bevy's asset server
                        _ if c.rel.ends_with(".gobo") => Some(ChangeClass::Script),
                        FileClass::Asset { .. } => Some(ChangeClass::Asset),
                        // a file of a kind the Studio does not know, in an asset root: the game's
                        // watcher still reloads it (a text file, a data file)
                        FileClass::Other if self.under_asset_root(&c.rel) => {
                            Some(ChangeClass::Asset)
                        }
                        _ => None,
                    };
                    if let Some(class) = class
                        && let Some(note) = self.play.note_changed(&c.rel, class)
                    {
                        play_notes.push(note);
                    }
                }
                let asset_class = matches!(
                    c.class,
                    FileClass::Asset { .. }
                        | FileClass::AssetMeta { .. }
                        | FileClass::Catalog
                        | FileClass::Other
                );
                assets |= asset_class;
                // An asset's own change is judged by the library below: the Studio's own
                // operation has already updated it, so its echo is not news.
                files |= !asset_class && !matches!(c.kind, ChangeKind::Modified);
                match c.class {
                    FileClass::Manifest => {
                        let before = self.package_signature();
                        let r = self.project.reload_manifest().map_err(|e| e.to_string());
                        if self.package_signature() != before {
                            self.on_packages_changed();
                        }
                        // the badge on the main scene follows an edit made outside
                        self.assets_revision += 1;
                        events.push(SessionEvent::ManifestReloaded(r));
                    }
                    // The build itself writes `Cargo.lock`: that is not an edit.
                    FileClass::Cargo if c.rel.ends_with("Cargo.lock") => {}
                    FileClass::RustSource | FileClass::Cargo => {
                        // The watcher reports a save up to a debounce window late: a file last
                        // written before the build started is already in that build.
                        let written = fs::metadata(&c.path).and_then(|m| m.modified()).ok();
                        let in_build =
                            matches!((written, self.build_started), (Some(w), Some(b)) if w <= b);
                        if !in_build {
                            self.source_stale = true;
                            events.push(SessionEvent::SourceChanged);
                        }
                    }
                    _ => {}
                }
            }
            if assets {
                match self.refresh_library() {
                    Some(r) if !r.is_empty() => {
                        files |= !matches!(r.changed.len(), 0) || r.dirs_changed;
                        events.push(SessionEvent::AssetsChanged(r));
                    }
                    Some(_) => {}
                    None => self.stale_during_load = true,
                }
            }
            if files {
                *self.files.lock().unwrap_or_else(|e| e.into_inner()) = None;
                events.push(SessionEvent::FilesChanged);
            }
        }
        if self.poll_build() {
            events.push(SessionEvent::Build);
        }
        if self.poll_export() {
            events.push(SessionEvent::Export);
        }
        let mut play = self.play.poll();
        play.console |= !play_notes.is_empty();
        play.notes.extend(play_notes);
        if self.restart_after_stop && !self.play.state().is_active() {
            self.restart_after_stop = false;
            let _ = self.start_play_mode(self.play_mode);
            play.state = true;
        }
        if play.any() {
            events.push(SessionEvent::Play(play));
        }
        if self.poll_library() {
            events.push(SessionEvent::LibraryReady);
        }
        events
    }

    // ---- the asset library (S3) ----

    /// Where the asset library is: loading, ready, or failed.
    pub fn library_status(&self) -> LibraryStatus {
        match &*self.library.lock().unwrap_or_else(|e| e.into_inner()) {
            LibraryCell::Loading(_) => LibraryStatus::Loading,
            LibraryCell::Ready(_) => LibraryStatus::Ready,
            LibraryCell::Failed(why) => LibraryStatus::Failed(why.clone()),
        }
    }

    /// Runs `f` on the library if it is ready.
    pub fn with_library<R>(&self, f: impl FnOnce(&Library) -> R) -> Option<R> {
        match &*self.library.lock().unwrap_or_else(|e| e.into_inner()) {
            LibraryCell::Ready(lib) => Some(f(lib)),
            _ => None,
        }
    }

    /// Grows with every change the asset browser shows: the library, the project stack, whether
    /// the library is ready.
    pub fn assets_revision(&self) -> u64 {
        self.assets_revision
    }

    /// Takes the finished scan if it is there. `true` when the library just became ready.
    fn poll_library(&mut self) -> bool {
        let mut cell = self.library.lock().unwrap_or_else(|e| e.into_inner());
        let LibraryCell::Loading(rx) = &*cell else {
            return false;
        };
        let next = match rx.try_recv() {
            Ok(Ok(lib)) => LibraryCell::Ready(Box::new(lib)),
            Ok(Err(why)) => LibraryCell::Failed(why),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => LibraryCell::Failed("the scan stopped".into()),
        };
        *cell = next;
        drop(cell);
        self.assets_revision += 1;
        if std::mem::take(&mut self.stale_during_load) {
            self.refresh_library();
        }
        true
    }

    /// Reads the disk again into the library. `None` while it is loading.
    fn refresh_library(&mut self) -> Option<crate::library::Refreshed> {
        let mut cell = self.library.lock().unwrap_or_else(|e| e.into_inner());
        let LibraryCell::Ready(lib) = &mut *cell else {
            return None;
        };
        let mut r = lib.refresh(&self.project, &self.registry).ok()?;
        if !r.changed.is_empty() && lib.auto_import(&self.project, &r.changed) > 0 {
            r.catalog_changed = true;
        }
        if !r.is_empty() {
            self.assets_revision += 1;
        }
        Some(r)
    }

    /// Waits until the library is ready (or failed). For tests and scripts; the UI never waits.
    pub fn wait_library(&mut self, timeout: Duration) -> LibraryStatus {
        let start = Instant::now();
        loop {
            self.poll_library();
            let status = self.library_status();
            if status != LibraryStatus::Loading || start.elapsed() > timeout {
                return status;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs an asset operation with the library, the project stack and the paths of the open
    /// documents that have unsaved changes, then makes the open documents follow what it did.
    fn asset_op(
        &mut self,
        f: impl FnOnce(&mut Assets<'_>, &[String]) -> std::result::Result<Applied, OpError>,
    ) -> std::result::Result<Applied, OpError> {
        let dirty = self.docs.dirty();
        let mut cell = self.library.lock().unwrap_or_else(|e| e.into_inner());
        let LibraryCell::Ready(lib) = &mut *cell else {
            return Err(OpError::NotReady);
        };
        let mut assets = Assets {
            project: &self.project,
            registry: &self.registry,
            lib,
            undo: &mut self.project_undo,
        };
        let applied = f(&mut assets, &dirty)?;
        drop(cell);
        // an undo or a redo may have written Prism.toml or prism.lock back (the main scene, a
        // package install): read them again
        let before = self.package_signature();
        let _ = self.project.reload_manifest();
        if self.package_signature() != before {
            self.on_packages_changed();
        }
        let t = &applied.touched;
        self.docs.follow(&t.renamed, &t.rewritten, &t.removed);
        *self.files.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.assets_revision += 1;
        Ok(applied)
    }

    // ---- packages (K1) ----

    /// What the mounted packages are, to tell when they changed.
    fn package_signature(&self) -> Vec<(String, String, PathBuf)> {
        self.project
            .packages()
            .iter()
            .map(|m| (m.id.clone(), m.version.to_string(), m.dir.clone()))
            .collect()
    }

    /// The installed packages changed (an install, a removal, an undo, an edit of the lock):
    /// link the scripts, tell the documents, scan the roots again, watch the linked folders.
    fn on_packages_changed(&mut self) {
        if let Err(e) = crate::pkg::install::sync_script_links(&self.project) {
            tracing_note(&format!("package scripts not linked: {e}"));
        }
        self.docs.set_mounts(package_mounts(&self.project));
        // the packages may declare asset kinds (`[[asset_kinds]]`)
        self.rebuild_registry();
        // a restarted watcher sees the linked folders that are mounted now
        if let Ok(w) = ProjectWatcher::start(
            &self.project,
            self.registry.clone(),
            WatchConfig {
                wake: self.wake.clone(),
                ..WatchConfig::default()
            },
        ) {
            *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
        }
        self.refresh_library();
        *self.files.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.assets_revision += 1;
        self.on_native_changed();
    }

    /// The runtime packages as they are mounted: what, in the end, makes the game's Rust.
    fn native_signature(&self) -> Vec<(String, String, PathBuf)> {
        self.project
            .packages()
            .iter()
            .filter(|m| m.manifest.as_ref().is_some_and(|x| x.is_native()))
            .map(|m| (m.id.clone(), m.version.to_string(), m.dir.clone()))
            .collect()
    }

    /// A runtime package came, went or changed (an install, a removal, an undo, a pull): write the
    /// generated `prism_packages` crate (an undo already did; a checkout did not) and build the
    /// game again, which also dumps its schema for Add Component.
    fn on_native_changed(&mut self) {
        let sig = self.native_signature();
        if sig == self.native_sig {
            return;
        }
        self.native_sig = sig;
        if let Err(e) = crate::pkg::native::sync(&self.project) {
            tracing_note(&format!("runtime packages: the crate was not written: {e}"));
        }
        let wiring = crate::pkg::native::wiring(self.project.root());
        self.native_notice = (!self.native_sig.is_empty() && !wiring.complete())
            .then(crate::pkg::native::wiring_hint);
        if self.native_notice.is_some() {
            return; // building would not use the packages: the notice says what to add
        }
        if self.build_running() {
            self.native_rebuild_pending = true;
        } else if let Err(e) = self.rebuild_for_packages() {
            tracing_note(&format!("runtime packages: the build did not start: {e}"));
        }
    }

    /// Builds the game now because its runtime packages changed (and dumps its schema when it
    /// succeeds). The build shows in the Build panel; errors in a package's crate say which package.
    pub fn rebuild_for_packages(&mut self) -> io::Result<()> {
        if self.build_running() {
            return Err(io::Error::other("a build is already running"));
        }
        let options = crate::pkg::rebuild::cargo_options(&self.project, self.target_dir.clone());
        self.start_cargo(options, false)?;
        self.pkg_build = true;
        Ok(())
    }

    /// What the game still needs to use its runtime packages (the opt-in lines), if it has not
    /// opted in.
    pub fn native_notice(&self) -> Option<&str> {
        self.native_notice.as_deref()
    }

    /// A package build ended: with a good one the game's schema is dumped again.
    fn after_pkg_build(&mut self) {
        use crate::build::Outcome;
        if self.build_state.finished.as_ref().map(|f| f.outcome) == Some(Outcome::Success)
            && let Some(exe) = crate::pkg::rebuild::executable(&self.project, &self.build_state)
        {
            self.dump_schema(&exe);
        }
        if std::mem::take(&mut self.native_rebuild_pending) {
            let _ = self.rebuild_for_packages();
        }
    }

    /// The local registry this project installs from.
    pub fn pkg_registry(&self) -> std::result::Result<crate::pkg::Registry, crate::pkg::PkgError> {
        match self.project.registry_home() {
            Some(home) => crate::pkg::Registry::open(&home),
            None => crate::pkg::Registry::open_default(),
        }
    }

    /// Changes when something is published to [`Session::pkg_registry`]; cheap enough for every frame.
    pub fn pkg_registry_stamp(&self) -> u64 {
        self.project
            .registry_home()
            .map_or(0, |home| crate::pkg::Registry::stamp(&home))
    }

    /// What an install, a removal, an update or a link would do. Does not change the project.
    pub fn pkg_plan(
        &self,
        op: &crate::pkg::install::Op,
    ) -> std::result::Result<crate::pkg::install::PkgPlan, crate::pkg::PkgError> {
        crate::pkg::install::plan(&self.project, &self.pkg_registry()?, op)
    }

    /// Applies a plan: writes `Prism.toml` and `prism.lock`, records **one step of the project
    /// history** (Cmd+Z takes the install back), mounts the packages.
    pub fn pkg_apply(
        &mut self,
        plan: &crate::pkg::install::PkgPlan,
    ) -> std::result::Result<(), String> {
        if plan.is_noop() {
            return Ok(());
        }
        let mut changes: Vec<crate::ops::Change> = plan
            .dirs_made
            .iter()
            .map(|d| crate::ops::Change::MakeDir(d.clone()))
            .collect();
        changes.extend(plan.files.iter().map(|f| crate::ops::Change::Write {
            path: f.path.clone(),
            before: f.before.clone(),
            after: f.after.clone(),
        }));
        changes.extend(crate::pkg::install::catalog_change(
            &self.project,
            &self.registry,
            plan,
        ));
        changes.extend(
            plan.dirs_removed
                .iter()
                .map(|d| crate::ops::Change::RemoveDir(d.clone())),
        );
        crate::ops::run(&changes).map_err(|e| e.to_string())?;
        self.project_undo
            .record(crate::ops::Group::new(plan.label.clone(), changes));
        let _ = self.project.reload_manifest();
        self.on_packages_changed();
        Ok(())
    }

    /// Brings the project's copies of its linked packages to what their folders have now. It is no step
    /// of its own in the history: the step that linked the package takes these copies back too.
    fn sync_linked(&mut self) -> bool {
        use crate::ops::Change;
        let plan = match crate::pkg::install::sync_linked(&self.project) {
            Ok(Some(p)) => p,
            Ok(None) => return false,
            Err(e) => {
                tracing_note(&format!("linked packages: not copied: {e}"));
                return false;
            }
        };
        let mut changes: Vec<Change> = plan
            .dirs_made
            .iter()
            .map(|d| Change::MakeDir(d.clone()))
            .collect();
        changes.extend(plan.files.iter().map(|f| Change::Write {
            path: f.path.clone(),
            before: f.before.clone(),
            after: f.after.clone(),
        }));
        changes.extend(crate::pkg::install::catalog_change(
            &self.project,
            &self.registry,
            &plan,
        ));
        if let Err(e) = crate::ops::run(&changes) {
            tracing_note(&format!("linked packages: not copied: {e}"));
            return false;
        }
        self.project_undo
            .amend(&self.project.root().join(".prism/linked"), changes);
        self.refresh_library();
        true
    }

    /// **Make local copy**: copies package files into the project (see
    /// [`Assets::make_local_copy`]).
    pub fn make_local_copy(
        &mut self,
        paths: &[String],
        dest: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.make_local_copy(paths, dest))
    }

    /// A new folder.
    pub fn create_folder(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_folder(parent, name))
    }

    /// A new material.
    pub fn create_material(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_material(parent, name))
    }

    /// A new material that inherits `parent_material` (Make unique).
    pub fn create_material_child(
        &mut self,
        parent: &str,
        name: &str,
        parent_material: &str,
        why: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_material_child(parent, name, parent_material, why))
    }

    /// A new variant of a prefab.
    pub fn create_variant(
        &mut self,
        parent: &str,
        name: &str,
        base: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_variant(parent, name, base))
    }

    /// A new visual effect.
    pub fn create_vfx(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_vfx(parent, name))
    }

    /// A new UI document.
    pub fn create_ui(&mut self, parent: &str, name: &str) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_ui(parent, name))
    }

    /// A new style sheet.
    pub fn create_style(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_style(parent, name))
    }

    /// A new prefab (one root entity).
    pub fn create_prefab(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_prefab(parent, name))
    }

    /// A new empty scene.
    pub fn create_scene(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_scene(parent, name))
    }

    /// Creates new files (asset paths, with their text) as one step of the project history
    /// (an editor extension's command, K2). See [`Assets::create_files`].
    pub fn create_files(
        &mut self,
        label: &str,
        files: &[(String, String)],
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_files(label, files))
    }

    /// A new empty input map in `parent` (U3).
    pub fn create_input_map(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_input_map(parent, name))
    }

    /// A new shader graph in `parent` (I7).
    pub fn create_graph(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_graph(parent, name))
    }

    /// A new post-process graph in `parent`.
    pub fn create_post_graph(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_post_graph(parent, name))
    }

    /// A new Gobo script in `parent`.
    pub fn create_script(
        &mut self,
        parent: &str,
        name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_script(parent, name))
    }

    /// A new data asset of the type `ty` (S9), or a child of the data asset `inherits`.
    pub fn create_data(
        &mut self,
        parent: &str,
        name: &str,
        ty: &str,
        inherits: Option<&str>,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.create_data(parent, name, ty, inherits))
    }

    /// What renaming would do (nothing changes).
    pub fn plan_rename(
        &self,
        path: &str,
        new_name: &str,
    ) -> std::result::Result<MovePlan, OpError> {
        self.plan(|a| a.plan_rename(path, new_name))
    }

    /// What moving would do (nothing changes).
    pub fn plan_move_into(
        &self,
        paths: &[String],
        dir: &str,
    ) -> std::result::Result<MovePlan, OpError> {
        self.plan(|a| a.plan_move_into(paths, dir))
    }

    /// What deleting would do (nothing changes).
    pub fn plan_delete(&self, paths: &[String]) -> std::result::Result<DeletePlan, OpError> {
        self.plan(|a| a.plan_delete(paths))
    }

    fn plan<R>(
        &self,
        f: impl FnOnce(&Assets<'_>) -> std::result::Result<R, OpError>,
    ) -> std::result::Result<R, OpError> {
        let mut cell = self.library.lock().unwrap_or_else(|e| e.into_inner());
        let LibraryCell::Ready(lib) = &mut *cell else {
            return Err(OpError::NotReady);
        };
        let mut undo = ProjectUndo::default();
        let assets = Assets {
            project: &self.project,
            registry: &self.registry,
            lib,
            undo: &mut undo,
        };
        f(&assets)
    }

    /// Renames an asset or folder, rewriting every referrer, as one group. Open documents with
    /// unsaved changes in a file that is rewritten are [`OpError::DirtyDocuments`].
    pub fn rename_asset(
        &mut self,
        path: &str,
        new_name: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, dirty| {
            let plan = a.plan_rename(path, new_name)?;
            blocked(dirty, &plan.at_risk)?;
            a.apply_move(plan)
        })
    }

    /// Moves assets and folders into the folder `dir`, rewriting every referrer, as one group.
    pub fn move_assets(
        &mut self,
        paths: &[String],
        dir: &str,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, dirty| {
            let plan = a.plan_move_into(paths, dir)?;
            blocked(dirty, &plan.at_risk)?;
            a.apply_move(plan)
        })
    }

    /// Deletes assets and folders into `.prism/trash` (undoable).
    pub fn delete_assets(&mut self, paths: &[String]) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, dirty| {
            let plan = a.plan_delete(paths)?;
            blocked(dirty, &plan.at_risk)?;
            a.delete(paths)
        })
    }

    /// Edits one import setting of a texture (one group, one line of its `.meta`).
    pub fn edit_import(
        &mut self,
        asset: &str,
        edit: ImportEdit,
    ) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, _| a.edit_texture_import(asset, edit))
    }

    /// The import settings of a texture.
    pub fn texture_import(&self, asset: &str) -> std::result::Result<TextureImport, OpError> {
        self.plan(|a| a.texture_import(asset))
    }

    /// Takes the last project group back (all of it).
    pub fn undo_assets(&mut self) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, dirty| {
            blocked(dirty, &a.undo_at_risk())?;
            a.undo_last()
        })
    }

    /// Applies the project group that was undone.
    pub fn redo_assets(&mut self) -> std::result::Result<Applied, OpError> {
        self.asset_op(|a, dirty| {
            blocked(dirty, &a.redo_at_risk())?;
            a.redo_next()
        })
    }

    /// Changes whenever anything on the project timeline does (a step, an undo, a group, a closed
    /// document's stack): the History panel redraws on it.
    pub fn undo_signature(&self) -> u64 {
        self.docs
            .undo_generation()
            .wrapping_mul(1_000_003)
            .wrapping_add(self.project_undo.generation)
    }

    /// The project stack (labels for the toolbar and the History).
    pub fn project_undo(&self) -> &ProjectUndo {
        &self.project_undo
    }

    /// The thumbnail maker.
    pub fn thumbs(&mut self) -> &mut Thumbnailer {
        &mut self.thumbs
    }

    /// Where the previews are cached (`.prism/thumbs`).
    pub fn thumbs_dir(&self) -> PathBuf {
        self.project.thumbs_dir()
    }

    /// How an asset is previewed and under which key (the key follows its content and what it
    /// depends on).
    pub fn preview_plan(&self, path: &str) -> Option<crate::previews::Plan> {
        let reg = self.registry.clone();
        self.with_library(|l| crate::previews::plan_with(l, Some(&reg), path))
            .flatten()
    }

    /// The absolute path of an asset or folder (the first root that has it).
    pub fn asset_abs(&self, path: &str) -> Option<PathBuf> {
        self.with_library(|l| l.abs(&self.project, path)).flatten()
    }

    /// Folds the build's events into [`Session::build_state`].
    fn poll_build(&mut self) -> bool {
        let mut guard = self.build.lock().unwrap_or_else(|e| e.into_inner());
        let Some(handle) = guard.as_ref() else {
            return false;
        };
        let mut changed = false;
        let mut done = false;
        for event in handle.events().try_iter() {
            done |= matches!(event, BuildEvent::Finished(_));
            self.build_state.apply(&event);
            changed = true;
        }
        if done {
            // Dropping a finished handle joins its supervisor, which has already returned.
            *guard = None;
        }
        drop(guard);
        if done && self.play_build {
            self.play_build = false;
            self.after_play_build();
        }
        if done && std::mem::take(&mut self.pkg_build) {
            self.after_pkg_build();
        }
        if changed {
            self.build_revision += 1;
        }
        changed
    }

    /// Stops what runs in the background (a build) before the session is dropped.
    pub fn shutdown(&mut self) {
        self.restart_after_stop = false;
        self.docs.clean_shutdown();
        self.play.shutdown();
        self.cancel_build();
        *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // Dropping an unfinished handle cancels and joins it.
        *self.build.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.export.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.build_state.running = false;
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Text files the Studio can open, by extension; `dir` is walked without following into `target`,
/// `.git`, `.prism` or `imported_assets`.
fn collect_text_files(root: &Path, dir: &Path, out: &mut Vec<String>, depth: usize) {
    const EXTS: [&str; 10] = [
        "ron", "pgraph", "wesl", "gobo", "toml", "rs", "md", "txt", "wgsl", "json",
    ];
    const SKIP: [&str; 4] = ["target", ".git", ".prism", "imported_assets"];
    if depth > 12 || out.len() > 20_000 {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIP.contains(&name.as_str()) {
                collect_text_files(root, &path, out, depth + 1);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTS.contains(&e))
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            );
        }
    }
}

/// The Cargo feature that adds the Studio link, if the project declares one: `studio`.
pub fn link_feature(project: &Project) -> Option<String> {
    let text = fs::read_to_string(project.cargo_toml()).ok()?;
    let doc: toml_edit::DocumentMut = text.parse().ok()?;
    doc.get("features")?
        .as_table_like()?
        .contains_key("studio")
        .then(|| "studio".to_string())
}

/// `[package] name` of the project's `Cargo.toml`.
fn cargo_package_name(project: &Project) -> Option<String> {
    let text = fs::read_to_string(project.cargo_toml()).ok()?;
    let doc: toml_edit::DocumentMut = text.parse().ok()?;
    doc.get("package")?
        .get("name")?
        .as_str()
        .map(str::to_string)
}
