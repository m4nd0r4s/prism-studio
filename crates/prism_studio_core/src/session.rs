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
use std::sync::{Arc, Mutex};

use crate::build::{BuildEvent, BuildHandle, BuildRunner, BuildState, CargoOptions};
use crate::document::{DocEvent, Documents};
use crate::error::Error;
use crate::kind::KindRegistry;
use crate::project::{Compat, Project};
use crate::scaffold::{self, NewProject};
use crate::wake::Waker;
use crate::watch::{ChangeKind, FileClass, ProjectWatcher, WatchBatch, WatchConfig};

/// What [`Session::poll`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Something happened to an open document because its file changed.
    Doc(DocEvent),
    /// The build produced events (the state changed).
    Build,
    /// Files appeared, vanished or were renamed in the project (a file list is stale).
    FilesChanged,
    /// `Prism.toml` changed on disk and was read again (`Err`: it did not read; the old one stays).
    ManifestReloaded(std::result::Result<(), String>),
    /// Rust source or `Cargo.toml` changed since the last build.
    SourceChanged,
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
    // The channels are `Send` but not `Sync`; the mutexes make the session shareable as a Bevy
    // resource. Only `poll` and the build calls (which take `&mut self`) use them.
    watcher: Mutex<Option<ProjectWatcher>>,
    build: Mutex<Option<BuildHandle>>,
    build_state: BuildState,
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
}

impl Session {
    /// Opens the project at `path` (its directory, or any file in it). Refuses a project that pins
    /// another Prism minor ([`Project::compatibility`], §1.2 "Versioning"); a Bevy mismatch is
    /// only reported (see [`Session::compat`]).
    pub fn open(
        path: impl AsRef<Path>,
        wake: Option<Waker>,
    ) -> std::result::Result<Self, OpenError> {
        let project = Project::open(path)?;
        let compat = project.compatibility();
        if let Some(m) = &compat.prism {
            return Err(OpenError::Incompatible {
                name: project.manifest().project.name.clone(),
                project: m.project.clone(),
                studio: m.studio.clone(),
            });
        }
        let registry = Arc::new(KindRegistry::builtin());
        let docs = Documents::new(project.root(), registry.clone());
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
        Ok(Self {
            project,
            docs,
            registry,
            watcher: Mutex::new(Some(watcher)),
            build: Mutex::new(None),
            build_state: BuildState::default(),
            built: false,
            source_stale: false,
            build_started: None,
            wake,
            target_dir: None,
            files: Mutex::new(None),
            build_revision: 0,
        })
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
        dirs.extend(self.project.asset_roots().into_iter().map(|r| r.path));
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
        options.wake = self.wake.clone();
        options.target_dir = self.target_dir.clone();
        let handle = BuildRunner::spawn(&self.project, options)?;
        *self.build.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        self.build_state = BuildState {
            running: true,
            ..BuildState::default()
        };
        self.built = true;
        self.source_stale = false;
        self.build_started = Some(std::time::SystemTime::now());
        self.build_revision += 1;
        Ok(())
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
            let mut files = batch.rescan;
            for c in &batch.changes {
                files |= !matches!(c.kind, ChangeKind::Modified);
                match c.class {
                    FileClass::Manifest => {
                        let r = self.project.reload_manifest().map_err(|e| e.to_string());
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
            if files {
                *self.files.lock().unwrap_or_else(|e| e.into_inner()) = None;
                events.push(SessionEvent::FilesChanged);
            }
        }
        if self.poll_build() {
            events.push(SessionEvent::Build);
        }
        events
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
        if changed {
            self.build_revision += 1;
        }
        changed
    }

    /// Stops what runs in the background (a build) before the session is dropped.
    pub fn shutdown(&mut self) {
        self.cancel_build();
        *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // Dropping an unfinished handle cancels and joins it.
        *self.build.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
