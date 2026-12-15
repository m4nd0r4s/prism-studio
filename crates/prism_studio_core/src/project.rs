//! [`Project`]: a directory with a `Prism.toml` that is also a Cargo package (proposal §1.2).
//!
//! The layout the core knows about:
//!
//! ```text
//! <root>/Prism.toml              the manifest (committed)
//! <root>/Cargo.toml  src/        the Bevy app crate; the Studio never wraps Cargo
//! <root>/<assets.roots[i]>/      asset roots; the first is the primary root
//! <root>/<primary>/catalog.ron   the asset catalog (committed)
//! <root>/.prism/                 local, git-ignored, always rebuildable:
//!     cache/ index/ history/ schema/ ui.ron
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use globset::{Glob, GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::manifest::{MANIFEST_FILE, Manifest, ManifestDoc};
use crate::pkg::{self, Lock, PkgMount};
use crate::util::{normalize, slash};
use crate::versions;

/// The lines `.gitignore` needs (proposal §2.5 "Generated hygiene").
pub const GITIGNORE_LINES: [&str; 3] = ["target/", ".prism/", "imported_assets/"];

#[derive(Clone, Debug)]
pub struct Project {
    root: PathBuf,
    doc: ManifestDoc,
    /// What `prism.lock` mounts (K1): the installed packages, read when the project opens and
    /// again after an install, a removal, an undo or an edit of the lock.
    mounts: Vec<PkgMount>,
    /// The registry home the mounts were resolved against (`None`: the default).
    home: Option<PathBuf>,
}

/// One mounted asset root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AssetRoot {
    pub index: usize,
    /// As written in the manifest (`assets`).
    pub name: String,
    /// Absolute, lexically normalised.
    pub path: PathBuf,
    /// The first root: it holds the catalog.
    pub primary: bool,
    /// The root holds only this directory (an asset path prefix, `scripts`): the project's own
    /// root mounted for the Gobo scripts when they lie outside every asset root (S11 left them
    /// out of the browser). Asset paths under it keep the prefix, so `path.join(asset path)` is
    /// still the file.
    pub only: Option<String>,
    /// `Some`: this root is a package's content, read-only, with asset paths `pkg://<id>/…`
    /// (K1). `path` is the package's assets (or scripts) folder.
    pub package: Option<PackageRoot>,
}

/// What an asset root that is a package says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackageRoot {
    pub id: String,
    pub version: String,
    /// The asset path prefix of everything in the root: `pkg://<id>` (`pkg://<id>/scripts` for
    /// the package's Gobo modules).
    pub prefix: String,
    /// A linked dev package.
    pub linked: bool,
}

/// The asset paths of a package start with this.
pub const PKG_SCHEME: &str = "pkg://";

/// Whether an asset path is inside a package (read-only).
pub fn is_package_path(asset_path: &str) -> bool {
    asset_path.starts_with(PKG_SCHEME)
}

impl AssetRoot {
    /// A package's content: not writable.
    pub fn is_readonly(&self) -> bool {
        self.package.is_some()
    }

    /// The directory a scan walks.
    pub fn base(&self) -> PathBuf {
        match &self.only {
            Some(d) => self.path.join(d),
            None => self.path.clone(),
        }
    }

    /// The file of the asset path `rel` in this root (it may not exist).
    pub fn file(&self, rel: &str) -> PathBuf {
        match &self.package {
            Some(p) => {
                let rest = rel
                    .strip_prefix(&p.prefix)
                    .map_or(rel, |r| r.trim_start_matches('/'));
                self.path.join(rest)
            }
            None => self.path.join(rel),
        }
    }

    /// The asset path of the file `abs` if it is inside this root (no check of `holds`).
    pub fn rel_of(&self, abs: &Path) -> Option<String> {
        let under = slash(abs.strip_prefix(&self.path).ok()?);
        Some(match &self.package {
            Some(p) if under.is_empty() => p.prefix.clone(),
            Some(p) => format!("{}/{under}", p.prefix),
            None => under,
        })
    }

    /// Whether the asset path `rel` (or a directory) can live in this root.
    pub fn holds(&self, rel: &str) -> bool {
        if let Some(p) = &self.package {
            return rel == p.prefix
                || rel
                    .strip_prefix(p.prefix.as_str())
                    .is_some_and(|r| r.starts_with('/'));
        }
        if is_package_path(rel) {
            return false;
        }
        match &self.only {
            Some(d) => {
                rel == d
                    || rel
                        .strip_prefix(d.as_str())
                        .is_some_and(|r| r.starts_with('/'))
            }
            None => true,
        }
    }
}

/// Every well-known location of a project, for a UI that wants to show or open them.
#[derive(Clone, Debug, Serialize)]
pub struct Layout {
    pub root: PathBuf,
    pub manifest: PathBuf,
    pub cargo_toml: PathBuf,
    pub src: PathBuf,
    pub asset_roots: Vec<AssetRoot>,
    pub catalog: PathBuf,
    pub scripts_root: PathBuf,
    pub extension_roots: Vec<PathBuf>,
    pub prism_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub index_dir: PathBuf,
    pub history_dir: PathBuf,
    pub schema_dir: PathBuf,
    pub ui_state: PathBuf,
}

/// The pins of a project against the versions this Studio targets (§1.2 "Versioning").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Compat {
    /// `Some` when the project's Prism minor differs: the Studio refuses to open it and offers the
    /// Upgrade assistant.
    pub prism: Option<Mismatch>,
    pub bevy: Option<Mismatch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mismatch {
    pub project: String,
    pub studio: String,
}

impl Compat {
    pub fn is_ok(&self) -> bool {
        self.prism.is_none() && self.bevy.is_none()
    }
}

impl Project {
    /// The directory of the nearest `Prism.toml` at or above `start` (a directory or a file).
    pub fn find_root(start: impl AsRef<Path>) -> Result<PathBuf> {
        let start = start.as_ref();
        let abs = fs::canonicalize(start).map_err(|e| Error::io(start, e))?;
        let mut dir = if abs.is_dir() {
            abs.as_path()
        } else {
            abs.parent().unwrap_or(&abs)
        };
        loop {
            if dir.join(MANIFEST_FILE).is_file() {
                return Ok(dir.to_path_buf());
            }
            match dir.parent() {
                Some(parent) => dir = parent,
                None => {
                    return Err(Error::ProjectNotFound {
                        start: start.to_path_buf(),
                    });
                }
            }
        }
    }

    /// Open the project that contains `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Project> {
        let root = Self::find_root(path)?;
        let doc = ManifestDoc::load(root.join(MANIFEST_FILE))?;
        let mut project = Project {
            root,
            doc,
            mounts: Vec::new(),
            home: None,
        };
        project.reload_packages();
        Ok(project)
    }

    pub(crate) fn from_parts(root: PathBuf, doc: ManifestDoc) -> Project {
        Project {
            root,
            doc,
            mounts: Vec::new(),
            home: None,
        }
    }

    /// The installed packages and where they are on disk (from `prism.lock`).
    pub fn packages(&self) -> &[PkgMount] {
        &self.mounts
    }

    /// Reads `prism.lock` again and rebuilds the mounts. A lock that does not read mounts
    /// nothing (`prism check` reports it).
    pub fn reload_packages(&mut self) {
        self.mounts = match Lock::load(&self.root) {
            Ok(lock) => pkg::lock::mounts(&self.root, self.home.as_deref(), &lock),
            Err(_) => Vec::new(),
        };
    }

    /// Resolves packages against another registry home (tests and the scripted check; the
    /// default is `$PRISM_HOME`, else `~/.prism`).
    pub fn set_registry_home(&mut self, home: Option<PathBuf>) {
        self.home = home;
        self.reload_packages();
    }

    /// The registry home this project resolves packages against.
    pub fn registry_home(&self) -> Option<PathBuf> {
        self.home.clone().or_else(pkg::registry::home_dir)
    }

    /// `prism.lock`.
    pub fn lock_path(&self) -> PathBuf {
        self.root.join(pkg::lock::LOCK_FILE)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.root.join(MANIFEST_FILE)
    }

    pub fn manifest(&self) -> &Manifest {
        self.doc.manifest()
    }

    /// The lossless manifest document (edit with its setters, then [`Project::save_manifest`]).
    pub fn manifest_doc(&self) -> &ManifestDoc {
        &self.doc
    }

    pub fn manifest_doc_mut(&mut self) -> &mut ManifestDoc {
        &mut self.doc
    }

    /// Write the manifest if it changed. Returns whether a write happened.
    pub fn save_manifest(&mut self) -> Result<bool> {
        self.doc.save()
    }

    /// Re-read `Prism.toml` from disk (after an external change), dropping unsaved edits.
    pub fn reload_manifest(&mut self) -> Result<()> {
        self.doc = ManifestDoc::load(self.manifest_path())?;
        self.reload_packages();
        Ok(())
    }

    pub fn cargo_toml(&self) -> PathBuf {
        self.root.join("Cargo.toml")
    }

    /// The mounted asset roots, primary first.
    pub fn asset_roots(&self) -> Vec<AssetRoot> {
        let mut roots: Vec<AssetRoot> = self
            .manifest()
            .assets
            .roots
            .iter()
            .enumerate()
            .map(|(index, name)| AssetRoot {
                index,
                name: name.clone(),
                path: normalize(&self.root.join(name)),
                primary: index == 0,
                only: None,
                package: None,
            })
            .collect();
        // the Gobo scripts outside every asset root (`scripts/` beside `src/`): an extra root
        // so the Assets browser lists them like any asset
        let scripts = self.scripts_root();
        if scripts.is_dir()
            && !roots.iter().any(|r| scripts.starts_with(&r.path))
            && let Ok(rel) = scripts.strip_prefix(&self.root)
            && !slash(rel).is_empty()
        {
            roots.push(AssetRoot {
                index: roots.len(),
                name: slash(rel),
                path: normalize(&self.root),
                primary: false,
                only: Some(slash(rel)),
                package: None,
            });
        }
        // the Gobo modules of the installed packages: read-only roots, `pkg://<id>/scripts`
        // (a view of the library's code; the game reads it through the `pkg::` link). A package's
        // *assets* are copies in the project (`assets/packages/<id>/`), not a root.
        for m in &self.mounts {
            if let Some(dir) = &m.scripts {
                let prefix = m.scripts_prefix();
                roots.push(AssetRoot {
                    index: roots.len(),
                    name: prefix.clone(),
                    path: normalize(dir),
                    primary: false,
                    only: None,
                    package: Some(PackageRoot {
                        id: m.id.clone(),
                        version: m.version.to_string(),
                        prefix,
                        linked: m.linked,
                    }),
                });
            }
        }
        roots
    }

    pub fn primary_root(&self) -> Option<AssetRoot> {
        self.asset_roots().into_iter().next()
    }

    /// `<primary root>/catalog.ron`.
    pub fn catalog_path(&self) -> PathBuf {
        self.primary_root()
            .map_or_else(|| self.root.join("assets"), |r| r.path)
            .join("catalog.ron")
    }

    pub fn scripts_root(&self) -> PathBuf {
        normalize(&self.root.join(&self.manifest().scripts.root))
    }

    /// The scripts root as an asset path prefix (`scripts` for `assets/scripts` under the root
    /// `assets`); `None` when it lies outside every asset root.
    pub fn scripts_asset_prefix(&self) -> Option<String> {
        let scripts = self.scripts_root();
        self.asset_roots()
            .iter()
            .filter(|r| !r.is_readonly())
            .find_map(|root| {
                let rel = scripts.strip_prefix(&root.path).ok()?;
                let rel = slash(rel);
                (!rel.is_empty()).then_some(rel)
            })
    }

    /// The folder a new script goes in, as an asset path: the scripts root inside an asset root,
    /// or the mounted one outside them; `None` when there is no scripts directory.
    pub fn scripts_asset_dir(&self) -> Option<String> {
        self.scripts_asset_prefix().or_else(|| {
            self.asset_roots()
                .into_iter()
                .find(|r| r.only.is_some() && r.base() == self.scripts_root())
                .and_then(|r| r.only)
        })
    }

    pub fn prism_dir(&self) -> PathBuf {
        self.root.join(".prism")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.prism_dir().join("cache")
    }

    /// The previews of the asset browser (I5): `.prism/thumbs/<key>.png`, local and rebuildable.
    pub fn thumbs_dir(&self) -> PathBuf {
        self.prism_dir().join("thumbs")
    }

    pub fn index_dir(&self) -> PathBuf {
        self.prism_dir().join("index")
    }

    pub fn history_dir(&self) -> PathBuf {
        self.prism_dir().join("history")
    }

    pub fn schema_dir(&self) -> PathBuf {
        self.prism_dir().join("schema")
    }

    pub fn ui_state_path(&self) -> PathBuf {
        self.prism_dir().join("ui.ron")
    }

    pub fn layout(&self) -> Layout {
        Layout {
            root: self.root.clone(),
            manifest: self.manifest_path(),
            cargo_toml: self.cargo_toml(),
            src: self.root.join("src"),
            asset_roots: self.asset_roots(),
            catalog: self.catalog_path(),
            scripts_root: self.scripts_root(),
            extension_roots: self
                .manifest()
                .studio
                .extensions
                .iter()
                .map(|e| normalize(&self.root.join(e)))
                .collect(),
            prism_dir: self.prism_dir(),
            cache_dir: self.cache_dir(),
            index_dir: self.index_dir(),
            history_dir: self.history_dir(),
            schema_dir: self.schema_dir(),
            ui_state: self.ui_state_path(),
        }
    }

    /// Create `.prism/` and its subdirectories on demand, with a `.gitignore` that ignores
    /// everything in it (it is all local and rebuildable). Never overwrites an existing file.
    pub fn ensure_prism_dir(&self) -> Result<()> {
        for dir in [
            self.cache_dir(),
            self.thumbs_dir(),
            self.index_dir(),
            self.history_dir(),
            self.schema_dir(),
        ] {
            fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        }
        let ignore = self.prism_dir().join(".gitignore");
        if !ignore.exists() {
            let text = "# Local to this checkout and rebuildable: never committed.\n*\n";
            fs::write(&ignore, text).map_err(|e| Error::io(&ignore, e))?;
        }
        Ok(())
    }

    /// Make sure the project's `.gitignore` has [`GITIGNORE_LINES`], appending only what is
    /// missing. Returns the lines it added.
    pub fn ensure_gitignore(&self) -> Result<Vec<&'static str>> {
        let path = self.root.join(".gitignore");
        let existing = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(Error::io(&path, e)),
        };
        let present = |wanted: &str| {
            let bare = wanted.trim_end_matches('/');
            existing.lines().any(|l| {
                let l = l.trim().trim_start_matches('/').trim_end_matches('/');
                l == bare
            })
        };
        let missing: Vec<&'static str> = GITIGNORE_LINES
            .into_iter()
            .filter(|l| !present(l))
            .collect();
        if !missing.is_empty() {
            let mut text = existing;
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            for line in &missing {
                text.push_str(line);
                text.push('\n');
            }
            fs::write(&path, text).map_err(|e| Error::io(&path, e))?;
        }
        Ok(missing)
    }

    /// Where `abs` lies in the asset roots: `(root index, asset path)`. When roots overlap the
    /// first one wins.
    pub fn asset_path_of(&self, abs: &Path) -> Option<(usize, String)> {
        let abs = normalize(abs);
        self.asset_roots().into_iter().find_map(|root| {
            let rel = root.rel_of(&abs)?;
            (rel != root.package.as_ref().map_or("", |p| p.prefix.as_str())
                && !rel.is_empty()
                && root.holds(&rel))
            .then_some((root.index, rel))
        })
    }

    /// The absolute path of an asset path: the first root that has the file.
    pub fn resolve_asset(&self, asset_path: &str) -> Option<PathBuf> {
        self.asset_roots()
            .into_iter()
            .filter(|r| r.holds(asset_path))
            .map(|r| r.file(asset_path))
            .find(|p| p.is_file())
    }

    /// The matcher for `assets.ignore`. Invalid globs are skipped here and listed by
    /// [`Project::invalid_ignore_globs`].
    pub fn ignore_matcher(&self) -> IgnoreMatcher {
        let mut builder = GlobSetBuilder::new();
        for pattern in &self.manifest().assets.ignore {
            if let Ok(glob) = build_glob(pattern) {
                builder.add(glob);
            }
        }
        IgnoreMatcher(builder.build().unwrap_or_else(|_| GlobSet::empty()))
    }

    /// `(pattern, reason)` for every `assets.ignore` entry that is not a valid glob.
    pub fn invalid_ignore_globs(&self) -> Vec<(String, String)> {
        self.manifest()
            .assets
            .ignore
            .iter()
            .filter_map(|p| {
                build_glob(p)
                    .err()
                    .map(|e| (p.clone(), e.kind().to_string()))
            })
            .collect()
    }

    /// Compare the project's pins with the versions this build targets.
    pub fn compatibility(&self) -> Compat {
        let p = &self.manifest().project;
        let mismatch = |pin: &Option<String>, studio: &str| {
            let pin = pin.as_deref()?;
            (versions::minor_of(pin) != studio).then(|| Mismatch {
                project: pin.to_string(),
                studio: studio.to_string(),
            })
        };
        Compat {
            prism: mismatch(&p.prism, versions::PRISM_MINOR),
            bevy: mismatch(&p.bevy, versions::BEVY_MINOR),
        }
    }
}

fn build_glob(pattern: &str) -> std::result::Result<Glob, globset::Error> {
    GlobBuilder::new(pattern).literal_separator(true).build()
}

/// Matches asset paths against `assets.ignore`.
#[derive(Clone, Debug)]
pub struct IgnoreMatcher(GlobSet);

impl IgnoreMatcher {
    pub fn is_ignored(&self, asset_path: &str) -> bool {
        self.0.is_match(asset_path)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::scaffold::{NewProject, create_project};

    pub(crate) fn temp_project() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        let project = create_project(&root, &NewProject::new("demo"))
            .unwrap()
            .project;
        (dir, project)
    }

    #[test]
    fn find_root_walks_up_from_a_file_or_a_directory() {
        let (_guard, project) = temp_project();
        let deep = project.root().join("assets/materials/deep");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("a.mat.ron"), "()").unwrap();
        assert_eq!(Project::find_root(&deep).unwrap(), project.root());
        assert_eq!(
            Project::find_root(deep.join("a.mat.ron")).unwrap(),
            project.root()
        );
        assert_eq!(Project::open(&deep).unwrap().root(), project.root());
    }

    #[test]
    fn scripts_outside_the_asset_roots_are_mounted_as_their_own_root() {
        let (_guard, project) = temp_project();
        // the default scripts root lies inside `assets/`: nothing is added
        assert_eq!(project.asset_roots().len(), 1);
        let outside = project.root().join("scripts");
        let manifest = std::fs::read_to_string(project.manifest_path()).unwrap();
        let manifest = manifest.replace("root = \"assets/scripts\"", "root = \"scripts\"");
        fs::write(project.manifest_path(), manifest).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("ship.gobo"), "// ship").unwrap();
        let project = Project::open(project.root()).unwrap();
        // so the scripts have an asset prefix now
        assert_eq!(project.scripts_asset_prefix().as_deref(), Some("scripts"));
        let roots = project.asset_roots();
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[1].only.as_deref(), Some("scripts"));
        assert!(roots[1].holds("scripts/ship.gobo") && !roots[1].holds("src/main.rs"));
        assert_eq!(project.scripts_asset_dir().as_deref(), Some("scripts"));
        assert_eq!(
            project.asset_path_of(&outside.join("ship.gobo")),
            Some((1, "scripts/ship.gobo".to_string()))
        );
        assert_eq!(
            project.asset_path_of(&project.root().join("src/main.rs")),
            None
        );
    }

    #[test]
    fn find_root_fails_outside_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let err = Project::find_root(dir.path()).unwrap_err();
        assert!(matches!(err, Error::ProjectNotFound { .. }), "{err:?}");
        assert!(err.to_string().contains("Prism.toml"));
    }

    #[test]
    fn layout_exposes_roots_and_the_prism_dir() {
        let (_guard, project) = temp_project();
        let layout = project.layout();
        assert_eq!(layout.asset_roots.len(), 1);
        assert!(layout.asset_roots[0].primary);
        assert_eq!(layout.catalog, project.root().join("assets/catalog.ron"));
        assert_eq!(layout.prism_dir, project.root().join(".prism"));
        assert_eq!(layout.cache_dir, project.root().join(".prism/cache"));
        assert_eq!(project.scripts_asset_prefix().as_deref(), Some("scripts"));
    }

    #[test]
    fn prism_dir_is_created_on_demand_and_ignores_itself() {
        let (_guard, project) = temp_project();
        // (a new project has `.prism/gen/` already, for the runtime packages' crate)
        assert!(!project.prism_dir().join("cache").exists());
        project.ensure_prism_dir().unwrap();
        for dir in ["cache", "index", "history", "schema", "thumbs"] {
            assert!(project.prism_dir().join(dir).is_dir(), "{dir}");
        }
        let ignore = fs::read_to_string(project.prism_dir().join(".gitignore")).unwrap();
        assert!(ignore.lines().any(|l| l == "*"));
        // the previews live under it: git never sees them, the project's own .gitignore names it too
        assert_eq!(project.thumbs_dir(), project.prism_dir().join("thumbs"));
        assert!(GITIGNORE_LINES.contains(&".prism/"));
        // idempotent, and never overwrites
        fs::write(project.prism_dir().join(".gitignore"), "custom\n").unwrap();
        project.ensure_prism_dir().unwrap();
        assert_eq!(
            fs::read_to_string(project.prism_dir().join(".gitignore")).unwrap(),
            "custom\n"
        );
    }

    #[test]
    fn gitignore_gets_only_the_missing_lines() {
        let (_guard, project) = temp_project();
        let path = project.root().join(".gitignore");
        fs::write(&path, "*.log\n/target\n").unwrap();
        let added = project.ensure_gitignore().unwrap();
        assert_eq!(added, [".prism/", "imported_assets/"]);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "*.log\n/target\n.prism/\nimported_assets/\n");
        assert!(project.ensure_gitignore().unwrap().is_empty());
    }

    #[test]
    fn asset_paths_map_both_ways() {
        let (_guard, project) = temp_project();
        let abs = project.root().join("assets/materials/rock.mat.ron");
        assert_eq!(
            project.asset_path_of(&abs),
            Some((0, "materials/rock.mat.ron".into()))
        );
        assert_eq!(
            project.asset_path_of(&project.root().join("src/main.rs")),
            None
        );
        fs::create_dir_all(abs.parent().unwrap()).unwrap();
        fs::write(&abs, "()").unwrap();
        assert_eq!(project.resolve_asset("materials/rock.mat.ron"), Some(abs));
        assert_eq!(project.resolve_asset("nope.mat.ron"), None);
    }

    #[test]
    fn ignore_globs_match_asset_paths() {
        let (_guard, project) = temp_project();
        let m = project.ignore_matcher();
        assert!(m.is_ignored("textures/art.psd"));
        assert!(m.is_ignored("art.psd"));
        assert!(m.is_ignored("a/b/.DS_Store"));
        assert!(!m.is_ignored("textures/moss.png"));
    }

    #[test]
    fn compatibility_compares_minors() {
        let (_guard, mut project) = temp_project();
        assert!(project.compatibility().is_ok());
        project
            .manifest_doc_mut()
            .set(&["project", "prism"], "0.8")
            .unwrap();
        let compat = project.compatibility();
        assert_eq!(
            compat.prism,
            Some(Mismatch {
                project: "0.8".into(),
                studio: "0.9".into()
            })
        );
        project
            .manifest_doc_mut()
            .set(&["project", "prism"], "0.9.3")
            .unwrap();
        assert!(project.compatibility().is_ok());
    }
}
