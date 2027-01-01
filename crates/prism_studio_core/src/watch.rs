//! The file watcher (proposal §2.1 "External editors are first-class": the Studio is a file
//! watcher, so a change made in any editor behaves as if it were its own).
//!
//! [`ProjectWatcher`] watches the asset roots, `src/`, the extension directories and the project
//! root (non-recursively, for `Prism.toml` and `Cargo.toml`), debounces the raw events with
//! `notify-debouncer-full`, ignores `target/`, `.git/`, `imported_assets/` and the generated parts
//! of `.prism/` (`cache`, `index`, `history`), and sends [`WatchBatch`]es of classified
//! [`FileChange`]s: an asset change carries its kind from §1.3.1.
//!
//! The classification is a pure function ([`Classifier::classify`]) so it is tested without
//! touching the OS.
//!
//! **The OS does not tell the whole story**, so the watcher keeps the set of files it knows and
//! reconciles it: on macOS `notify-debouncer-full` reports a rename as a creation of the new
//! path only, and a moved directory is one event for the directory. After a batch that creates
//! or renames something the known files are checked (a removal is reported for each that is
//! gone), and after a directory event the watched tree is walked again, so the consumer always
//! gets one change per file. `rescan: true` is left for the OS saying it lost events.
//!
//! Directories created *after* the watcher started (a `src/` that did not exist) are not picked
//! up: restart the watcher.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, DebouncedEvent, Debouncer, RecommendedCache};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::kind::{KindId, KindRegistry};
use crate::project::{IgnoreMatcher, Project};
use crate::util::{normalize, slash};
use crate::wake::Waker;

#[derive(Clone, Debug)]
pub struct WatchConfig {
    /// How long events are collected before a batch is sent.
    pub debounce: Duration,
    /// More project-relative directories to ignore, besides the built-in ones.
    pub ignore_dirs: Vec<String>,
    /// Called from the watcher's thread after each batch is sent, so a UI that sleeps between
    /// frames wakes.
    pub wake: Option<Waker>,
}

impl Default for WatchConfig {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(200),
            ignore_dirs: Vec::new(),
            wake: None,
        }
    }
}

/// What a path is to the Studio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "class", rename_all = "kebab-case")]
pub enum FileClass {
    /// `Prism.toml`.
    Manifest,
    /// `Cargo.toml` or `Cargo.lock`.
    Cargo,
    /// `src/**/*.rs` and `build.rs`: a rebuild is due.
    RustSource,
    /// `<primary asset root>/catalog.ron`.
    Catalog,
    /// An asset of a known kind.
    Asset {
        kind: KindId,
        /// Index into `Project::asset_roots`.
        root: usize,
        /// The asset path (relative to its root).
        asset_path: String,
    },
    /// Bevy's `.meta` beside an asset (import settings).
    AssetMeta { asset_path: String },
    /// A Gobo file of the Studio's extensions directory.
    Extension,
    /// A file a **linked** dev package copies into the project (its `[contents] assets` and `project`):
    /// the project's copy follows it.
    LinkedSource,
    /// Anything else that is not ignored.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum ChangeKind {
    Created,
    Modified,
    Removed,
    Renamed { from: PathBuf },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileChange {
    /// Absolute.
    pub path: PathBuf,
    /// Relative to the project root, `/` separators.
    pub rel: String,
    pub kind: ChangeKind,
    pub class: FileClass,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WatchBatch {
    pub changes: Vec<FileChange>,
    /// The OS lost events (an overflow): files may have changed without being listed. Do a
    /// [`Scan::run`](crate::scan::Scan::run).
    pub rescan: bool,
    pub errors: Vec<String>,
    /// A directory appeared, moved or vanished (its files are expanded by [`Classifier::finish`]).
    #[serde(skip)]
    pub(crate) dirs_changed: bool,
}

impl WatchBatch {
    /// The asset paths touched by this batch, sorted: what [`Scan::update_paths`] and
    /// [`Index::update`] take. A rename contributes both its old and its new path.
    ///
    /// [`Scan::update_paths`]: crate::scan::Scan::update_paths
    /// [`Index::update`]: crate::index::Index::update
    pub fn asset_paths(&self, project: &Project) -> Vec<String> {
        let mut paths = Vec::new();
        for change in &self.changes {
            if let FileClass::Asset { asset_path, .. } = &change.class {
                paths.push(asset_path.clone());
            }
            if let ChangeKind::Renamed { from } = &change.kind
                && let Some((_, old)) = project.asset_path_of(from)
            {
                paths.push(old);
            }
        }
        paths.sort();
        paths.dedup();
        paths
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && !self.rescan && !self.dirs_changed && self.errors.is_empty()
    }
}

/// Decides what a path is. Pure: no filesystem access.
#[derive(Clone)]
pub struct Classifier {
    root: PathBuf,
    ignore_dirs: Vec<String>,
    asset_roots: Vec<crate::project::AssetRoot>,
    extension_roots: Vec<PathBuf>,
    linked_sources: Vec<PathBuf>,
    ignore: IgnoreMatcher,
    registry: Arc<KindRegistry>,
}

/// Directories (first path component) that are never reported.
const IGNORED_TOP: [&str; 3] = ["target", ".git", "imported_assets"];
/// Generated parts of `.prism/`.
const IGNORED_PRISM: [&str; 4] = ["cache", "index", "history", "linked"];

/// The folders of linked packages whose files are copied into the project.
fn linked_sources(project: &Project) -> Vec<PathBuf> {
    project
        .packages()
        .iter()
        .filter(|m| m.linked)
        .flat_map(crate::pkg::install::copied_dirs)
        .map(|d| normalize(&d))
        .collect()
}

impl Classifier {
    pub fn new(project: &Project, registry: Arc<KindRegistry>, config: &WatchConfig) -> Self {
        Self {
            root: project.root().to_path_buf(),
            ignore_dirs: config.ignore_dirs.clone(),
            asset_roots: project.asset_roots(),
            extension_roots: project.layout().extension_roots,
            linked_sources: linked_sources(project),
            ignore: project.ignore_matcher(),
            registry,
        }
    }

    /// `None`: ignored. Otherwise what the file is.
    pub fn classify(&self, abs: &Path) -> Option<FileClass> {
        let abs = normalize(abs);
        if let Some(found) = self.classify_package(&abs) {
            return found;
        }
        if let Some(dir) = self.linked_sources.iter().find(|d| abs.starts_with(d)) {
            let hidden = abs.strip_prefix(dir).is_ok_and(|r| {
                slash(r)
                    .split('/')
                    .any(|n| n.starts_with('.') || n.ends_with('~') || n.ends_with(".prism-tmp"))
            });
            return (!hidden).then_some(FileClass::LinkedSource);
        }
        let rel_path = abs.strip_prefix(&self.root).ok()?;
        let rel = slash(rel_path);
        let mut parts = rel.split('/');
        let top = parts.next()?;
        if IGNORED_TOP.contains(&top) {
            return None;
        }
        if top == ".prism" && parts.next().is_some_and(|d| IGNORED_PRISM.contains(&d)) {
            return None;
        }
        if self
            .ignore_dirs
            .iter()
            .any(|d| rel == *d || rel.starts_with(&format!("{}/", d.trim_end_matches('/'))))
        {
            return None;
        }
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        if name.starts_with('.') || name.ends_with('~') || name.ends_with(".prism-tmp") {
            return None; // .DS_Store, editor swap files, our own temporary writes
        }
        match rel.as_str() {
            "Prism.toml" | "prism.lock" => return Some(FileClass::Manifest),
            "Cargo.toml" | "Cargo.lock" => return Some(FileClass::Cargo),
            "build.rs" => return Some(FileClass::RustSource),
            _ => {}
        }
        for (index, root) in self.asset_roots.iter().enumerate() {
            if root.package.is_some() {
                continue; // a package's files are classified by `classify_package`
            }
            let Ok(under) = abs.strip_prefix(&root.path) else {
                continue;
            };
            let asset_path = slash(under);
            if asset_path.is_empty() || !root.holds(&asset_path) {
                continue;
            }
            if self.ignore.is_ignored(&asset_path) {
                return None; // `assets.ignore`
            }
            if index == 0 && asset_path == "catalog.ron" {
                return Some(FileClass::Catalog);
            }
            if let Some(base) = asset_path.strip_suffix(".meta") {
                return Some(FileClass::AssetMeta {
                    asset_path: base.to_string(),
                });
            }
            return Some(match self.registry.kind_of(&asset_path) {
                Some(kind) => FileClass::Asset {
                    kind,
                    root: index,
                    asset_path,
                },
                None => FileClass::Other,
            });
        }
        if top == "src" && rel.ends_with(".rs") {
            return Some(FileClass::RustSource);
        }
        if rel.ends_with(".gobo") && self.extension_roots.iter().any(|r| abs.starts_with(r)) {
            return Some(FileClass::Extension);
        }
        Some(FileClass::Other)
    }

    /// A file of a **linked** dev package (the Studio hot-reloads it): `Some(class)` if `abs` is
    /// inside one, with the asset path `pkg://<id>/…`. The cache folders of installed packages are
    /// not watched: nothing changes them.
    fn classify_package(&self, abs: &Path) -> Option<Option<FileClass>> {
        let (index, asset_path) = self.asset_roots.iter().enumerate().find_map(|(i, r)| {
            r.package.as_ref().filter(|p| p.linked)?;
            Some((i, r.rel_of(abs)?))
        })?;
        let name = asset_path.rsplit('/').next().unwrap_or(&asset_path);
        if name.starts_with('.') || name.ends_with('~') || name.ends_with(".prism-tmp") {
            return Some(None);
        }
        if let Some(base) = asset_path.strip_suffix(".meta") {
            return Some(Some(FileClass::AssetMeta {
                asset_path: base.to_string(),
            }));
        }
        Some(Some(match self.registry.kind_of(&asset_path) {
            Some(kind) => FileClass::Asset {
                kind,
                root: index,
                asset_path,
            },
            None => FileClass::Other,
        }))
    }

    /// Every tracked file that exists now under the watched places (the project root's own files,
    /// the asset roots, `src/` and the extension directories).
    pub fn walk(&self) -> HashMap<PathBuf, FileClass> {
        let mut found = HashMap::new();
        let mut visit = |dir: &Path, recursive: bool| {
            let mut stack = vec![dir.to_path_buf()];
            while let Some(dir) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Ok(file_type) = entry.file_type() else {
                        continue;
                    };
                    if file_type.is_dir() {
                        if recursive && self.classify(&path).is_some() {
                            stack.push(path);
                        }
                    } else if file_type.is_file()
                        && let Some(class) = self.classify(&path)
                        && !matches!(class, FileClass::Other)
                    {
                        found.insert(path, class);
                    }
                }
            }
        };
        visit(&self.root, false);
        for root in self
            .asset_roots
            .iter()
            .filter(|r| r.package.as_ref().is_none_or(|p| p.linked))
            .map(|r| r.base())
            .chain(self.extension_roots.iter().cloned())
            .chain(self.linked_sources.iter().cloned())
        {
            visit(&root, true);
        }
        visit(&self.root.join("src"), true);
        found
    }

    /// Make a batch complete: update the known files with it, report the removals the OS did not
    /// mention, and expand directory events into their files. See the module docs.
    pub fn finish(&self, known: &mut HashSet<PathBuf>, batch: &mut WatchBatch) {
        let tracked = |c: &FileClass| !matches!(c, FileClass::Other);
        for change in &batch.changes {
            match &change.kind {
                ChangeKind::Removed => {
                    known.remove(&change.path);
                }
                ChangeKind::Renamed { from } => {
                    known.remove(from);
                    known.insert(change.path.clone());
                }
                _ if tracked(&change.class) => {
                    known.insert(change.path.clone());
                }
                _ => {}
            }
        }
        let reported: HashSet<PathBuf> = batch.changes.iter().map(|c| c.path.clone()).collect();
        let creates = batch
            .changes
            .iter()
            .any(|c| matches!(c.kind, ChangeKind::Created | ChangeKind::Renamed { .. }));
        let mut extra = Vec::new();
        if batch.dirs_changed || batch.rescan {
            let now = self.walk();
            for path in known.iter().filter(|p| !now.contains_key(*p)) {
                extra.extend(self.change(path, ChangeKind::Removed));
            }
            for path in now.keys().filter(|p| !known.contains(*p)) {
                extra.extend(self.change(path, ChangeKind::Created));
            }
            *known = now.into_keys().collect();
        } else if creates {
            for path in known.iter().filter(|p| !p.exists()) {
                extra.extend(self.change(path, ChangeKind::Removed));
            }
            known.retain(|p| p.exists());
        }
        extra.retain(|c| !reported.contains(&c.path));
        extra.sort_by(|a, b| a.path.cmp(&b.path));
        batch.changes.extend(extra);
        batch.dirs_changed = false;
    }

    fn rel(&self, abs: &Path) -> String {
        // a file of a linked package: its `pkg://<id>/…` asset path
        for r in &self.asset_roots {
            if r.package.as_ref().is_some_and(|p| p.linked)
                && let Some(rel) = r.rel_of(&normalize(abs))
            {
                return rel;
            }
        }
        abs.strip_prefix(&self.root)
            .map(slash)
            .unwrap_or_else(|_| abs.to_string_lossy().into_owned())
    }

    fn change(&self, path: &Path, kind: ChangeKind) -> Option<FileChange> {
        Some(FileChange {
            class: self.classify(path)?,
            rel: self.rel(path),
            path: path.to_path_buf(),
            kind,
        })
    }

    /// Turn debounced OS events into one batch. Pure apart from `is_dir` / `exists` checks on
    /// the paths the events name.
    pub fn batch(&self, result: DebounceEventResult) -> WatchBatch {
        let mut batch = WatchBatch::default();
        let events = match result {
            Ok(events) => events,
            Err(errors) => {
                batch.errors = errors.iter().map(ToString::to_string).collect();
                return batch;
            }
        };
        for event in &events {
            if event.event.need_rescan() {
                batch.rescan = true;
            }
            self.add_event(event, &mut batch);
        }
        batch
    }

    fn push(&self, path: &Path, kind: ChangeKind, batch: &mut WatchBatch) {
        let gone = matches!(kind, ChangeKind::Removed);
        if !gone && path.is_dir() {
            batch.dirs_changed = true; // a directory appeared or moved in
            return;
        }
        if gone && path.extension().is_none() && self.classify(path).is_some() {
            batch.dirs_changed = true; // maybe a directory that vanished
        }
        if let Some(change) = self.change(path, kind) {
            merge(&mut batch.changes, change);
        }
    }

    fn add_event(&self, event: &DebouncedEvent, batch: &mut WatchBatch) {
        let paths = &event.event.paths;
        match event.event.kind {
            EventKind::Create(_) => {
                for p in paths {
                    self.push(p, ChangeKind::Created, batch);
                }
            }
            EventKind::Remove(_) => {
                for p in paths {
                    self.push(p, ChangeKind::Removed, batch);
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if paths.len() == 2 => {
                let (from, to) = (&paths[0], &paths[1]);
                match (self.classify(from).is_some(), self.classify(to).is_some()) {
                    (true, true) => {
                        self.push(to, ChangeKind::Renamed { from: from.clone() }, batch)
                    }
                    (true, false) => self.push(from, ChangeKind::Removed, batch),
                    (false, true) => self.push(to, ChangeKind::Created, batch),
                    (false, false) => {}
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                for p in paths {
                    self.push(p, ChangeKind::Removed, batch);
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                for p in paths {
                    self.push(p, ChangeKind::Created, batch);
                }
            }
            EventKind::Modify(ModifyKind::Name(_)) => {
                for p in paths {
                    let kind = if p.exists() {
                        ChangeKind::Created
                    } else {
                        ChangeKind::Removed
                    };
                    self.push(p, kind, batch);
                }
            }
            EventKind::Modify(_) | EventKind::Any => {
                for p in paths {
                    self.push(p, ChangeKind::Modified, batch);
                }
            }
            EventKind::Access(_) | EventKind::Other => {}
        }
    }
}

/// Several events for one path in a batch become one change.
fn merge(changes: &mut Vec<FileChange>, new: FileChange) {
    let Some(old) = changes.iter_mut().find(|c| c.path == new.path) else {
        changes.push(new);
        return;
    };
    old.kind = match (&old.kind, &new.kind) {
        (ChangeKind::Created, ChangeKind::Modified) => ChangeKind::Created,
        (ChangeKind::Removed, ChangeKind::Created) => ChangeKind::Modified,
        (ChangeKind::Renamed { from }, ChangeKind::Modified) => {
            ChangeKind::Renamed { from: from.clone() }
        }
        (_, newer) => newer.clone(),
    };
}

/// A running watcher. Dropping it stops the watching.
pub struct ProjectWatcher {
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
    rx: Receiver<WatchBatch>,
}

impl ProjectWatcher {
    pub fn start(
        project: &Project,
        registry: Arc<KindRegistry>,
        config: WatchConfig,
    ) -> Result<ProjectWatcher> {
        let classifier = Classifier::new(project, registry, &config);
        let (tx, rx) = mpsc::channel();
        let known: Arc<Mutex<HashSet<PathBuf>>> = Arc::default();
        let callback_known = known.clone();
        let callback_classifier = classifier.clone();
        let callback_wake = config.wake.clone();
        let mut debouncer =
            notify_debouncer_full::new_debouncer(config.debounce, None, move |result| {
                let mut batch = callback_classifier.batch(result);
                callback_classifier.finish(&mut callback_known.lock().unwrap(), &mut batch);
                if !batch.is_empty() {
                    let _ = tx.send(batch);
                    if let Some(w) = &callback_wake {
                        w.wake();
                    }
                }
            })
            .map_err(|e| Error::Other(format!("cannot start the file watcher: {e}")))?;

        let watch = |debouncer: &mut Debouncer<RecommendedWatcher, RecommendedCache>,
                     path: &Path,
                     mode: RecursiveMode|
         -> Result<()> {
            debouncer
                .watch(path, mode)
                .map_err(|e| Error::Other(format!("cannot watch {}: {e}", path.display())))
        };
        // the root itself, shallow: Prism.toml, Cargo.toml
        watch(&mut debouncer, project.root(), RecursiveMode::NonRecursive)?;
        let mut deep: Vec<PathBuf> = project
            .asset_roots()
            .into_iter()
            // the cache folders of installed packages never change: only linked ones are watched
            .filter(|r| r.package.as_ref().is_none_or(|p| p.linked))
            .map(|r| r.base())
            .collect();
        deep.push(project.root().join("src"));
        deep.extend(project.layout().extension_roots);
        deep.extend(linked_sources(project));
        // the Gobo scripts' root: a game's scripts reload while it plays, and the Studio says so
        // (S7). Often outside the asset roots (`scripts/` beside `src/`), so it is watched itself.
        let scripts = project.root().join(&project.manifest().scripts.root);
        if scripts.is_dir() && !deep.iter().any(|d| scripts.starts_with(d)) {
            deep.push(scripts);
        }
        for dir in deep {
            if dir.is_dir() && dir != project.root() {
                watch(&mut debouncer, &dir, RecursiveMode::Recursive)?;
            }
        }
        // after the streams are up, so nothing created in between is missed by both
        *known.lock().unwrap() = classifier.walk().into_keys().collect();
        Ok(ProjectWatcher {
            _debouncer: debouncer,
            rx,
        })
    }

    pub fn events(&self) -> &Receiver<WatchBatch> {
        &self.rx
    }

    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> std::result::Result<WatchBatch, RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use notify::event::{CreateKind, DataChange};

    use super::*;
    use crate::kind::{KindSpec, Refs, kinds};
    use crate::project::tests::temp_project;

    fn classifier(project: &Project) -> Classifier {
        Classifier::new(
            project,
            Arc::new(KindRegistry::builtin()),
            &WatchConfig::default(),
        )
    }

    #[test]
    fn classification_of_every_kind_of_path() {
        let (_g, project) = temp_project();
        let c = classifier(&project);
        let at = |rel: &str| c.classify(&project.root().join(rel));
        let asset = |kind: KindId, p: &str| FileClass::Asset {
            kind,
            root: 0,
            asset_path: p.into(),
        };

        assert_eq!(at("Prism.toml"), Some(FileClass::Manifest));
        assert_eq!(at("Cargo.toml"), Some(FileClass::Cargo));
        assert_eq!(at("Cargo.lock"), Some(FileClass::Cargo));
        assert_eq!(at("src/main.rs"), Some(FileClass::RustSource));
        assert_eq!(at("src/game/enemy.rs"), Some(FileClass::RustSource));
        assert_eq!(at("build.rs"), Some(FileClass::RustSource));
        assert_eq!(at("assets/catalog.ron"), Some(FileClass::Catalog));
        assert_eq!(
            at("assets/materials/rock.mat.ron"),
            Some(asset(kinds::MATERIAL, "materials/rock.mat.ron"))
        );
        assert_eq!(
            at("assets/scenes/levels/hall.scene.ron"),
            Some(asset(kinds::SCENE, "scenes/levels/hall.scene.ron"))
        );
        assert_eq!(
            at("assets/textures/moss.png"),
            Some(asset(kinds::TEXTURE, "textures/moss.png"))
        );
        assert_eq!(
            at("assets/scripts/ai/shade.gobo"),
            Some(asset(kinds::SCRIPT, "scripts/ai/shade.gobo"))
        );
        assert_eq!(
            at("assets/materials/lib/wave.pgraph"),
            Some(asset(kinds::SHADER_GRAPH, "materials/lib/wave.pgraph"))
        );
        assert_eq!(
            at("assets/textures/moss.png.meta"),
            Some(FileClass::AssetMeta {
                asset_path: "textures/moss.png".into()
            })
        );
        assert_eq!(at("assets/notes.txt"), Some(FileClass::Other));
        assert_eq!(at("extensions/align.gobo"), Some(FileClass::Extension));
        assert_eq!(at("README.md"), Some(FileClass::Other));
    }

    #[test]
    fn ignored_paths() {
        let (_g, project) = temp_project();
        let c = classifier(&project);
        let at = |rel: &str| c.classify(&project.root().join(rel));
        for rel in [
            "target/debug/game",
            "target/x.rs",
            ".git/HEAD",
            ".git/objects/ab/cdef",
            "imported_assets/Default/a.ktx2",
            ".prism/cache/a.bin",
            ".prism/index/deps",
            ".prism/history/1.ron",
            "assets/textures/art.psd",
            "assets/.DS_Store",
            "assets/materials/.rock.mat.ron.prism-tmp",
            "assets/materials/rock.mat.ron~",
        ] {
            assert_eq!(at(rel), None, "{rel}");
        }
        // the rest of `.prism/` is reported
        assert_eq!(at(".prism/ui.ron"), Some(FileClass::Other));
        assert_eq!(at(".prism/schema/types.json"), Some(FileClass::Other));
        // outside the project
        assert_eq!(c.classify(Path::new("/elsewhere/a.mat.ron")), None);
    }

    #[test]
    fn extra_ignored_directories() {
        let (_g, project) = temp_project();
        let config = WatchConfig {
            ignore_dirs: vec!["vendor".into()],
            ..WatchConfig::default()
        };
        let c = Classifier::new(&project, Arc::new(KindRegistry::builtin()), &config);
        assert_eq!(c.classify(&project.root().join("vendor/x.rs")), None);
        assert_eq!(
            c.classify(&project.root().join("vendored.txt")),
            Some(FileClass::Other)
        );
    }

    #[test]
    fn a_fake_kind_is_classified_like_any_other() {
        let (_g, project) = temp_project();
        let mut reg = KindRegistry::builtin();
        reg.register(KindSpec::new(KindId::new("Fake"), &[".fake"], Refs::Leaf));
        let c = Classifier::new(&project, Arc::new(reg), &WatchConfig::default());
        assert_eq!(
            c.classify(&project.root().join("assets/a/b.fake")),
            Some(FileClass::Asset {
                kind: KindId::new("Fake"),
                root: 0,
                asset_path: "a/b.fake".into()
            })
        );
    }

    fn event(kind: EventKind, paths: &[&Path]) -> DebouncedEvent {
        let mut e = notify::Event::new(kind);
        for p in paths {
            e = e.add_path(p.to_path_buf());
        }
        DebouncedEvent::new(e, Instant::now())
    }

    #[test]
    fn events_for_one_path_merge_and_renames_keep_both_paths() {
        let (_g, project) = temp_project();
        let c = classifier(&project);
        let path = project.root().join("assets/a.mat.ron");
        let batch = c.batch(Ok(vec![
            event(EventKind::Create(CreateKind::File), &[&path]),
            event(
                EventKind::Modify(ModifyKind::Data(DataChange::Content)),
                &[&path],
            ),
        ]));
        assert_eq!(batch.changes.len(), 1);
        assert_eq!(batch.changes[0].kind, ChangeKind::Created);
        assert_eq!(batch.asset_paths(&project), ["a.mat.ron"]);

        let from = project.root().join("assets/old.mat.ron");
        let batch = c.batch(Ok(vec![event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &[&from, &path],
        )]));
        assert_eq!(batch.changes[0].kind, ChangeKind::Renamed { from });
        assert_eq!(batch.asset_paths(&project), ["a.mat.ron", "old.mat.ron"]);
    }

    #[test]
    fn a_rename_out_of_a_watched_place_is_a_removal() {
        let (_g, project) = temp_project();
        let c = classifier(&project);
        let from = project.root().join("assets/a.mat.ron");
        let to = project.root().join("target/a.mat.ron");
        let batch = c.batch(Ok(vec![event(
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            &[&from, &to],
        )]));
        assert_eq!(batch.changes.len(), 1);
        assert_eq!(batch.changes[0].kind, ChangeKind::Removed);
        assert_eq!(batch.changes[0].path, from);
    }

    #[test]
    fn finish_reports_what_the_os_did_not() {
        let (_g, project) = temp_project();
        let c = classifier(&project);
        let assets = project.root().join("assets");
        std::fs::create_dir_all(assets.join("m")).unwrap();
        std::fs::write(assets.join("m/old.mat.ron"), "()").unwrap();
        std::fs::write(assets.join("m/keep.mat.ron"), "()").unwrap();
        let mut known: HashSet<PathBuf> = c.walk().into_keys().collect();
        assert_eq!(
            known.len(),
            6,
            "two assets, the catalog, Cargo.toml, Prism.toml, main.rs: {known:?}"
        );

        // a rename the OS reports as a creation only
        std::fs::rename(assets.join("m/old.mat.ron"), assets.join("m/new.mat.ron")).unwrap();
        let mut batch = c.batch(Ok(vec![event(
            EventKind::Create(CreateKind::File),
            &[&assets.join("m/new.mat.ron")],
        )]));
        c.finish(&mut known, &mut batch);
        let kinds: Vec<_> = batch
            .changes
            .iter()
            .map(|ch| (ch.rel.as_str(), ch.kind.clone()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("assets/m/new.mat.ron", ChangeKind::Created),
                ("assets/m/old.mat.ron", ChangeKind::Removed),
            ]
        );
        assert!(!known.contains(&assets.join("m/old.mat.ron")));
        assert!(known.contains(&assets.join("m/new.mat.ron")));

        // a directory moved: one event for the directory, every file reported
        std::fs::rename(assets.join("m"), assets.join("n")).unwrap();
        let mut batch = c.batch(Ok(vec![event(
            EventKind::Create(CreateKind::Folder),
            &[&assets.join("n")],
        )]));
        assert!(batch.dirs_changed);
        c.finish(&mut known, &mut batch);
        let mut kinds: Vec<_> = batch
            .changes
            .iter()
            .map(|ch| (ch.rel.clone(), ch.kind.clone()))
            .collect();
        kinds.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            kinds,
            [
                ("assets/m/keep.mat.ron".to_string(), ChangeKind::Removed),
                ("assets/m/new.mat.ron".to_string(), ChangeKind::Removed),
                ("assets/n/keep.mat.ron".to_string(), ChangeKind::Created),
                ("assets/n/new.mat.ron".to_string(), ChangeKind::Created),
            ]
        );
        assert!(!batch.dirs_changed && !batch.rescan);
    }
}
