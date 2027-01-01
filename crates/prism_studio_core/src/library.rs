//! The asset library (S3): what the asset browser shows and what the asset operations work on.
//!
//! It is the project's [`Scan`] (every classified file, with its content hash), the [`Index`] (who
//! references whom), the [`Catalog`] and the set of directories (empty ones too), kept in memory
//! together. [`Library::load`] builds it; [`Library::refresh`] brings it in line with the disk
//! after a change, and says **what actually differed**: an operation of the Studio's own updates
//! the library as it writes, so the file watcher's echo of it finds nothing new and is not an
//! "external change" (see `docs/studio.md`, "Moves and the watcher").
//!
//! Everything here is a read of the disk or of memory; the writes are in [`crate::ops`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::catalog::Catalog;
use crate::error::{Error, Result};
use crate::index::{Index, Reference};
use crate::kind::{KindId, KindRegistry, RefClass};
use crate::project::Project;
use crate::scan::{FileInfo, Scan};

/// What a [`Library::refresh`] found different from what the library had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refreshed {
    /// Asset paths that appeared, vanished or changed (content, size or kind).
    pub changed: Vec<String>,
    /// A directory appeared or vanished.
    pub dirs_changed: bool,
    /// `catalog.ron` was changed by someone else and read again.
    pub catalog_changed: bool,
}

impl Refreshed {
    /// Nothing differed.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && !self.dirs_changed && !self.catalog_changed
    }
}

/// One thing an asset references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    /// The asset path it names.
    pub target: String,
    /// The target exists.
    pub resolved: bool,
    /// How it is written (a path, or a module).
    pub class: RefClass,
    /// 1-based line of the first reference to it.
    pub line: usize,
}

/// One asset that references another, with where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedBy {
    /// The referrer's asset path.
    pub path: String,
    /// 1-based lines of its references.
    pub lines: Vec<usize>,
}

/// The assets and folders directly inside a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Children {
    /// Names of the sub-folders, sorted.
    pub dirs: Vec<String>,
    /// Asset paths of the files, sorted by name.
    pub files: Vec<String>,
}

/// A refresh that finds at least this many new untracked files imports them (a dropped folder).
pub const AUTO_IMPORT_MIN: usize = 5;

/// The project's assets in memory.
#[derive(Clone, Debug)]
pub struct Library {
    pub(crate) scan: Scan,
    pub(crate) index: Index,
    pub(crate) catalog: Catalog,
    /// The text of `catalog.ron` as the library last read or wrote it (`None`: no file).
    pub(crate) catalog_text: Option<String>,
    revision: u64,
    /// How long [`Library::load`] took (scan and index).
    pub load_time: Duration,
}

impl Library {
    /// Scans the asset roots and builds the index and the catalog. Reads every asset file once.
    pub fn load(project: &Project, registry: &KindRegistry) -> Result<Library> {
        let start = Instant::now();
        let scan = Scan::run(project, registry, None)?;
        let index = Index::build(project, registry, &scan);
        let (catalog, catalog_text) = read_catalog(&project.catalog_path())?;
        Ok(Library {
            scan,
            index,
            catalog,
            catalog_text,
            revision: 1,
            load_time: start.elapsed(),
        })
    }

    /// Reads the disk again and updates what differs. Files whose size and modification time did
    /// not change keep their hash (no re-read).
    pub fn refresh(&mut self, project: &Project, registry: &KindRegistry) -> Result<Refreshed> {
        let new = Scan::run(project, registry, Some(&self.scan))?;
        let mut out = Refreshed::default();
        for (path, info) in &new.files {
            if self.scan.files.get(path) != Some(info) {
                out.changed.push(path.clone());
            }
        }
        for path in self.scan.files.keys() {
            if !new.files.contains_key(path) {
                out.changed.push(path.clone());
            }
        }
        out.dirs_changed = new.dirs != self.scan.dirs;
        self.scan = new;
        if !out.changed.is_empty() {
            self.index
                .update(project, registry, &self.scan, &out.changed);
        }
        let text = std::fs::read_to_string(project.catalog_path()).ok();
        if text != self.catalog_text
            && let Ok((catalog, text)) = read_catalog(&project.catalog_path())
        {
            self.catalog = catalog;
            self.catalog_text = text;
            out.catalog_changed = true;
        }
        if !out.is_empty() {
            self.revision += 1;
        }
        Ok(out)
    }

    /// Adds the new files nothing in the catalog knows to the catalog (a folder dropped into
    /// `assets/` is imported as it is, with no warning per file). Does nothing while the catalog is
    /// missing (that is its own problem) or while a catalog entry's file is gone: that may be a
    /// move, and `prism check --fix` or the repair dialog decides. A batch smaller than
    /// [`AUTO_IMPORT_MIN`] is left alone. Returns how many were added.
    pub fn auto_import(&mut self, project: &Project, changed: &[String]) -> usize {
        if self.catalog_text.is_none() {
            return 0;
        }
        let rec = crate::repair::reconcile(&self.catalog, &self.scan);
        // only what just appeared, and only a batch: one new file is an operation of the Studio
        // (it tracks it itself, as one undoable step), a dropped folder is not
        let new: Vec<String> = rec
            .untracked
            .iter()
            .filter(|p| changed.contains(p))
            .cloned()
            .collect();
        if !rec.vanished.is_empty() || new.len() < AUTO_IMPORT_MIN {
            return 0;
        }
        let mut catalog = self.catalog.clone();
        let added = crate::repair::track(&mut catalog, &self.scan, &new);
        if added == 0 {
            return 0;
        }
        let path = project.catalog_path();
        if catalog.save(&path).is_err() {
            return 0;
        }
        self.catalog = catalog;
        self.catalog_text = std::fs::read_to_string(&path).ok();
        self.revision += 1;
        added
    }

    /// Grows with every change: a view rebuilds on it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn scan(&self) -> &Scan {
        &self.scan
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Every asset: asset path to its file info.
    pub fn files(&self) -> &BTreeMap<String, FileInfo> {
        &self.scan.files
    }

    /// Every directory, as an asset path (`textures/ui`).
    pub fn dirs(&self) -> &BTreeSet<String> {
        &self.scan.dirs
    }

    pub fn get(&self, path: &str) -> Option<&FileInfo> {
        self.scan.files.get(path)
    }

    pub fn is_dir(&self, path: &str) -> bool {
        self.scan.dirs.contains(path)
    }

    /// Number of assets.
    pub fn len(&self) -> usize {
        self.scan.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scan.files.is_empty()
    }

    /// The absolute path of an asset (or of a directory): the first root that has it.
    pub fn abs(&self, project: &Project, path: &str) -> Option<PathBuf> {
        if let Some(info) = self.scan.files.get(path) {
            return Some(project.asset_roots()[info.root].file(path));
        }
        project
            .asset_roots()
            .into_iter()
            .filter(|r| r.holds(path))
            .map(|r| r.file(path))
            .find(|p| p.exists())
    }

    /// The folders and assets directly inside `dir` (`""` is the root).
    pub fn children(&self, dir: &str) -> Children {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let mut out = Children::default();
        for d in self.scan.dirs.range(prefix.clone()..) {
            if !d.starts_with(&prefix) {
                break;
            }
            let rest = &d[prefix.len()..];
            if !rest.is_empty() && !rest.contains('/') {
                out.dirs.push(rest.to_string());
            }
        }
        if dir.is_empty() {
            // an installed package is a top-level folder, named `pkg://<id>`
            let pk = crate::project::PKG_SCHEME;
            for d in self.scan.dirs.range(pk.to_string()..) {
                if !d.starts_with(pk) {
                    break;
                }
                if !d[pk.len()..].contains('/') {
                    out.dirs.push(d.clone());
                }
            }
            out.dirs.sort();
        }
        for (path, _) in self.scan.files.range(prefix.clone()..) {
            if !path.starts_with(&prefix) {
                break;
            }
            if !path[prefix.len()..].contains('/') {
                out.files.push(path.clone());
            }
        }
        out
    }

    /// Every asset under `dir` (any depth).
    pub fn files_under<'a>(&'a self, dir: &str) -> impl Iterator<Item = &'a str> + 'a {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        self.scan
            .files
            .range(prefix.clone()..)
            .take_while(move |(p, _)| p.starts_with(&prefix))
            .map(|(p, _)| p.as_str())
    }

    /// How many assets there are of each kind.
    pub fn kind_counts(&self) -> BTreeMap<KindId, usize> {
        let mut out = BTreeMap::new();
        for f in self.scan.files.values() {
            *out.entry(f.kind.clone()).or_default() += 1;
        }
        out
    }

    /// What `path` references, one entry per distinct target, in file order ("Uses").
    pub fn uses(&self, path: &str) -> Vec<Use> {
        let mut seen = BTreeSet::new();
        self.index
            .dependencies_of(path)
            .iter()
            .filter(|r: &&Reference| seen.insert(r.target.clone()))
            .map(|r| Use {
                target: r.target.clone(),
                resolved: r.resolved,
                class: r.class,
                line: r.line,
            })
            .collect()
    }

    /// Who references `path`, with the lines ("Used by"), sorted by path.
    pub fn used_by(&self, path: &str) -> Vec<UsedBy> {
        let mut out: Vec<UsedBy> = Vec::new();
        for (from, r) in self.index.references_to(path) {
            match out.last_mut() {
                Some(last) if last.path == from => last.lines.push(r.line),
                _ => out.push(UsedBy {
                    path: from.to_string(),
                    lines: vec![r.line],
                }),
            }
        }
        out
    }

    /// Whether anything references `path`.
    pub fn is_referenced(&self, path: &str) -> bool {
        self.index.references_to(path).next().is_some()
    }
}

fn read_catalog(path: &Path) -> Result<(Catalog, Option<String>)> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok((Catalog::parse(path, &text)?, Some(text))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Catalog::default(), None)),
        Err(e) => Err(Error::io(path, e)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use super::*;
    use crate::index::tests::put;
    use crate::project::tests::temp_project;

    pub(crate) fn lib_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Project, Library) {
        let (g, project) = temp_project();
        for (p, t) in files {
            put(&project, p, t);
        }
        let lib = Library::load(&project, &KindRegistry::builtin()).unwrap();
        (g, project, lib)
    }

    #[test]
    fn children_lists_one_level_with_empty_folders() {
        let (_g, project, mut lib) = lib_of(&[
            ("materials/rock.mat.ron", "()"),
            ("materials/ice/ice.mat.ron", "()"),
            ("textures/moss.png", "png"),
            ("top.mat.ron", "()"),
        ]);
        fs::create_dir_all(project.root().join("assets/empty/deeper")).unwrap();
        lib.refresh(&project, &KindRegistry::builtin()).unwrap();
        let root = lib.children("");
        assert_eq!(root.dirs, ["empty", "materials", "textures"]);
        assert_eq!(root.files, ["top.mat.ron"]);
        let m = lib.children("materials");
        assert_eq!(m.dirs, ["ice"]);
        assert_eq!(m.files, ["materials/rock.mat.ron"]);
        assert_eq!(lib.children("empty").dirs, ["deeper"]);
        assert!(lib.is_dir("empty/deeper"));
        assert_eq!(lib.files_under("materials").count(), 2);
        // a folder name that is a prefix of another does not leak into it
        assert_eq!(lib.files_under("material").count(), 0);
    }

    #[test]
    fn uses_and_used_by_are_one_entry_per_asset() {
        let (_g, _p, lib) = lib_of(&[
            (
                "materials/rock.mat.ron",
                "(\n textures: ( a: \"textures/moss.png\", b: \"textures/moss.png\" ),\n)",
            ),
            (
                "materials/mossy.mat.ron",
                "( parent: \"materials/rock.mat.ron\", t: \"textures/moss.png\" )",
            ),
            ("textures/moss.png", "png"),
        ]);
        let uses = lib.uses("materials/rock.mat.ron");
        assert_eq!(uses.len(), 1, "{uses:?}");
        assert_eq!(uses[0].target, "textures/moss.png");
        assert!(uses[0].resolved);
        let used = lib.used_by("textures/moss.png");
        assert_eq!(
            used.iter().map(|u| u.path.as_str()).collect::<Vec<_>>(),
            ["materials/mossy.mat.ron", "materials/rock.mat.ron"]
        );
        assert_eq!(used[1].lines.len(), 2);
        assert!(lib.is_referenced("textures/moss.png"));
        assert!(!lib.is_referenced("materials/mossy.mat.ron"));
    }

    #[test]
    fn a_dropped_folder_is_imported_into_the_catalog() {
        let (_g, project, mut lib) = lib_of(&[("a.mat.ron", "()")]);
        let reg = KindRegistry::builtin();
        crate::repair::fix_all(&project, &reg).unwrap();
        let r = lib.refresh(&project, &reg).unwrap();
        assert_eq!(lib.auto_import(&project, &r.changed), 0, "nothing new");
        put(&project, "one.mat.ron", "()");
        let r = lib.refresh(&project, &reg).unwrap();
        assert_eq!(
            lib.auto_import(&project, &r.changed),
            0,
            "one file is not a drop"
        );
        for i in 0..5 {
            put(&project, &format!("pack/t{i}.mat.ron"), "()");
        }
        let r = lib.refresh(&project, &reg).unwrap();
        assert_eq!(lib.auto_import(&project, &r.changed), 5);
        assert!(lib.catalog().by_path("pack/t1.mat.ron").is_some());
        assert!(
            lib.catalog().by_path("one.mat.ron").is_none(),
            "what was there before stays"
        );
        assert_eq!(lib.catalog().len(), 6);
        // a vanished entry may be a move: nothing is imported until it is decided
        fs::remove_file(project.root().join("assets/a.mat.ron")).unwrap();
        put(&project, "z.mat.ron", "()");
        let r = lib.refresh(&project, &reg).unwrap();
        assert_eq!(lib.auto_import(&project, &r.changed), 0);
    }

    #[test]
    fn refresh_reports_only_what_differs() {
        let (_g, project, mut lib) = lib_of(&[("a.mat.ron", "()")]);
        let reg = KindRegistry::builtin();
        assert!(lib.refresh(&project, &reg).unwrap().is_empty());
        let rev = lib.revision();
        put(&project, "b.mat.ron", "( p: \"a.mat.ron\" )");
        let r = lib.refresh(&project, &reg).unwrap();
        assert_eq!(r.changed, ["b.mat.ron"]);
        assert!(lib.revision() > rev);
        assert_eq!(lib.used_by("a.mat.ron").len(), 1);
        fs::remove_file(project.root().join("assets/b.mat.ron")).unwrap();
        let r = lib.refresh(&project, &reg).unwrap();
        assert_eq!(r.changed, ["b.mat.ron"]);
        assert!(lib.used_by("a.mat.ron").is_empty());
        // an external edit of the catalog is noticed
        let cat = project.catalog_path();
        fs::write(&cat, "(version: 1, assets: {})\n").unwrap();
        assert!(lib.refresh(&project, &reg).unwrap().catalog_changed);
    }
}
