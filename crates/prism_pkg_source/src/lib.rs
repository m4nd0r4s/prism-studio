//! The `pkg://` asset source (K1).
//!
//! A package a project installed (`prism.lock`; `prism_studio_core::pkg` in the Studio's core)
//! has its files at `pkg://<id>/…`, read-only. Bevy parses `pkg://prism.ui-kit/a.png` as the
//! source `pkg` and the path `prism.ui-kit/a.png`, so a game needs one asset source named `pkg`
//! that maps the first segment to the package's assets folder:
//!
//! ```ignore
//! let mut app = App::new();
//! // before DefaultPlugins: Bevy builds the sources when `AssetPlugin` is added
//! prism_pkg_source::register_project(&mut app, env!("CARGO_MANIFEST_DIR"));
//! app.add_plugins(DefaultPlugins);
//! ```
//!
//! The Studio's Edit World registers the same source and points it at the open project with
//! [`PkgSource::set`] when packages come and go.
//!
//! Dependencies are Bevy's asset crate and std on purpose: this reads `prism.lock` and each
//! package's `package.toml` with a few lines of text matching (both files have a fixed layout the
//! Studio writes), so a game does not link the Studio's core.
//!
//! **Not yet:** a *shipped* game has no `~/.prism` to read: the export has to copy the packages'
//! files next to the game (a follow-up of K1).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::asset::io::{
    AssetReader, AssetReaderError, AssetSourceBuilder, AssetSourceId, PathStream, Reader, VecReader,
};
use bevy::prelude::*;

/// The asset source's name: `pkg://…`.
pub const SOURCE: &str = "pkg";

/// The installed packages' assets folders, by package id. A cheap handle: clones share it.
#[derive(Resource, Clone, Default)]
pub struct PkgSource(Arc<Mutex<Vec<(String, PathBuf)>>>);

impl PkgSource {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, PathBuf)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Points the source at these packages: `(id, assets folder)`.
    pub fn set(&self, packages: Vec<(String, PathBuf)>) {
        *self.lock() = packages;
    }

    /// The packages the source serves now.
    pub fn packages(&self) -> Vec<(String, PathBuf)> {
        self.lock().clone()
    }

    /// The file a source path (`<id>/textures/a.png`) names. `None` when no such package is
    /// mounted or the path would leave the package.
    pub fn file(&self, path: &str) -> Option<PathBuf> {
        let (id, rest) = path.split_once('/').unwrap_or((path, ""));
        if rest.split('/').any(|s| s == "..") {
            return None;
        }
        let g = self.lock();
        let (_, dir) = g.iter().find(|(i, _)| i == id)?;
        Some(if rest.is_empty() {
            dir.clone()
        } else {
            dir.join(rest)
        })
    }
}

/// An asset path as a key: `/` separators, no leading slash, no `.` or `..`.
fn key(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The reader behind the `pkg` source.
pub struct PkgReader(PkgSource);

impl AssetReader for PkgReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        match self.0.file(&key(path)).and_then(|f| std::fs::read(f).ok()) {
            Some(b) => Ok(VecReader::new(b)),
            None => Err(AssetReaderError::NotFound(path.to_path_buf())),
        }
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let mut meta = path.as_os_str().to_owned();
        meta.push(".meta");
        match self
            .0
            .file(&key(Path::new(&meta)))
            .and_then(|f| std::fs::read(f).ok())
        {
            Some(b) => Ok(VecReader::new(b)),
            None => Err(AssetReaderError::NotFound(path.to_path_buf())),
        }
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        let k = key(path);
        let dir = self
            .0
            .file(&k)
            .filter(|d| d.is_dir())
            .ok_or_else(|| AssetReaderError::NotFound(path.to_path_buf()))?;
        let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| Path::new(&k).join(e.file_name()))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        let stream: Box<PathStream> = Box::new(bevy::tasks::futures_lite::stream::iter(names));
        Ok(stream)
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(self.0.file(&key(path)).is_some_and(|d| d.is_dir()))
    }
}

/// Registers the `pkg` source and inserts the [`PkgSource`] resource (empty). Call it before
/// `DefaultPlugins`: Bevy keeps a source registered before `AssetPlugin` builds.
pub fn register(app: &mut App) -> PkgSource {
    let source = PkgSource::default();
    let s = source.clone();
    app.register_asset_source(
        AssetSourceId::from(SOURCE),
        AssetSourceBuilder::new(move || Box::new(PkgReader(s.clone()))),
    );
    app.insert_resource(source.clone());
    source
}

/// [`register`], pointed at the packages `<project_dir>/prism.lock` pins (the packages that are
/// not on this machine are left out: the asset loads then fail with a clear `NotFound`).
pub fn register_project(app: &mut App, project_dir: impl AsRef<Path>) -> PkgSource {
    let source = register(app);
    source.set(project_packages(project_dir.as_ref(), None));
    source
}

/// `$PRISM_HOME`, else `~/.prism`.
pub fn home_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("PRISM_HOME").filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(h));
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join(".prism"))
}

/// One `[[package]]` of `prism.lock`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Locked {
    id: String,
    version: String,
    path: Option<String>,
}

/// The value of `key = "value"` on a line.
fn string_value(line: &str, key: &str) -> Option<String> {
    let rest = line.trim().strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim();
    let rest = rest.strip_prefix('"')?;
    let end = rest.rfind('"')?;
    Some(rest[..end].replace("\\\\", "\\").replace("\\\"", "\""))
}

/// Reads the `[[package]]` tables of a `prism.lock`.
fn parse_lock(text: &str) -> Vec<Locked> {
    let mut out: Vec<Locked> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t == "[[package]]" {
            out.push(Locked::default());
        } else if let Some(p) = out.last_mut() {
            if let Some(v) = string_value(t, "id") {
                p.id = v;
            } else if let Some(v) = string_value(t, "version") {
                p.version = v;
            } else if let Some(v) = string_value(t, "path") {
                p.path = Some(v);
            }
        }
    }
    out.retain(|p| !p.id.is_empty());
    out
}

/// The assets folder a package's `package.toml` names (`contents.assets`, default `assets`).
fn assets_folder(package_dir: &Path) -> PathBuf {
    let text = std::fs::read_to_string(package_dir.join("package.toml")).unwrap_or_default();
    let mut in_contents = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_contents = t == "[contents]";
        } else if in_contents && let Some(v) = string_value(t, "assets") {
            return package_dir.join(v.trim_end_matches('/'));
        }
    }
    package_dir.join("assets")
}

/// The `(id, assets folder)` of every package `<project_dir>/prism.lock` pins that is on this
/// machine and has assets: a linked one in its own folder, the others in
/// `<home>/packages/<id>/<version>` (`home`, else [`home_dir`]).
pub fn project_packages(project_dir: &Path, home: Option<&Path>) -> Vec<(String, PathBuf)> {
    let Ok(text) = std::fs::read_to_string(project_dir.join("prism.lock")) else {
        return Vec::new();
    };
    let home = home.map(Path::to_path_buf).or_else(home_dir);
    parse_lock(&text)
        .into_iter()
        .filter_map(|p| {
            let dir = match (&p.path, &home) {
                (Some(rel), _) => project_dir.join(rel),
                (None, Some(h)) => h.join("packages").join(&p.id).join(&p.version),
                (None, None) => return None,
            };
            let assets = assets_folder(&dir);
            assets.is_dir().then_some((p.id, assets))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = "# Generated\nversion = 1\n\n[[package]]\nid = \"a.one\"\nversion = \"1.2.0\"\nhash = \"sha256:ab\"\n\n[[package]]\nid = \"b.two\"\nversion = \"0.1.0\"\npath = \"../two\"\n";

    #[test]
    fn the_lock_reads_ids_versions_and_links() {
        let l = parse_lock(LOCK);
        assert_eq!(l.len(), 2);
        assert_eq!(
            (l[0].id.as_str(), l[0].version.as_str()),
            ("a.one", "1.2.0")
        );
        assert_eq!(l[0].path, None);
        assert_eq!(l[1].path.as_deref(), Some("../two"));
    }

    #[test]
    fn packages_resolve_in_the_cache_and_in_a_linked_folder() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let proj = dir.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let cached = home.join("packages/a.one/1.2.0");
        std::fs::create_dir_all(cached.join("assets/textures")).unwrap();
        std::fs::write(cached.join("assets/textures/g.png"), "px").unwrap();
        let linked = dir.path().join("two");
        std::fs::create_dir_all(linked.join("art")).unwrap();
        std::fs::write(
            linked.join("package.toml"),
            "[package]\nid = \"b.two\"\n[contents]\nassets = \"art/\"\n",
        )
        .unwrap();
        std::fs::write(proj.join("prism.lock"), LOCK).unwrap();
        let pk = project_packages(&proj, Some(&home));
        assert_eq!(pk.len(), 2);
        let s = PkgSource::default();
        s.set(pk);
        assert_eq!(
            std::fs::read(s.file("a.one/textures/g.png").unwrap()).unwrap(),
            b"px"
        );
        assert!(s.file("b.two").unwrap().ends_with("art"));
        assert!(s.file("c.three/x").is_none());
        assert!(s.file("a.one/../x").is_none(), "no way out of the package");
    }

    #[test]
    fn a_missing_lock_mounts_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(project_packages(dir.path(), None).is_empty());
    }
}
