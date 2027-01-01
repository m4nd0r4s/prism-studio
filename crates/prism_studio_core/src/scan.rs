//! The asset tree as the core sees it: every classified file of every asset root, with a content
//! hash. It feeds the catalog (move detection) and the dependency index.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::kind::{KindId, KindRegistry};
use crate::project::Project;
use crate::util::hex;

/// Length of a content hash in hex digits (48 bits of SHA-256).
pub const HASH_LEN: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    pub kind: KindId,
    /// The root it lives in (`Project::asset_roots` index).
    pub root: usize,
    pub hash: String,
    pub size: u64,
    pub mtime: Option<SystemTime>,
}

#[derive(Clone, Debug, Default)]
pub struct Scan {
    /// Asset path (relative to its root, `/` separators) to file info. When two roots hold the
    /// same path the first root wins.
    pub files: BTreeMap<String, FileInfo>,
    /// Every directory of every asset root, as an asset path (`textures/ui`), empty ones too (a
    /// folder the user just made has no file yet). Filled by [`Scan::run`]; [`Scan::update_paths`]
    /// leaves it alone.
    pub dirs: BTreeSet<String>,
}

/// The content hash of a file's bytes, as stored in the catalog.
pub fn hash_bytes(bytes: &[u8]) -> String {
    let mut hex = hex(&Sha256::digest(bytes));
    hex.truncate(HASH_LEN);
    hex
}

fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let mut hex = hex(&hasher.finalize());
    hex.truncate(HASH_LEN);
    Ok(hex)
}

/// Folders at the top of an asset root that tools generate (Cargo's `target/`, the engine's
/// `imported_assets/`): they are never assets, whatever files they hold (`assets/target/prism/wesl`
/// is the shaders Prism writes). Folders that start with a dot are skipped everywhere.
pub const GENERATED_DIRS: &[&str] = &["target", "imported_assets"];

/// `rel` (an asset path) is inside a generated folder of its root ([`GENERATED_DIRS`]).
pub fn is_generated(rel: &str) -> bool {
    rel.split('/')
        .next()
        .is_some_and(|top| rel.contains('/') && GENERATED_DIRS.contains(&top))
}

impl Scan {
    /// Walk every asset root. With `prev`, a file whose size and modification time are unchanged
    /// keeps its previous hash (no re-read).
    pub fn run(project: &Project, registry: &KindRegistry, prev: Option<&Scan>) -> Result<Scan> {
        let ignore = project.ignore_matcher();
        let mut scan = Scan::default();
        for root in project.asset_roots() {
            if !root.base().is_dir() {
                continue;
            }
            if let Some(only) = &root.only {
                scan.dirs.insert(only.clone());
            }
            if let Some(p) = &root.package {
                // `pkg://<id>` is a folder of the tree (and `pkg://<id>/scripts`)
                scan.dirs.insert(p.prefix.clone());
            }
            let mut stack = vec![root.base()];
            while let Some(dir) = stack.pop() {
                let entries = fs::read_dir(&dir).map_err(|e| Error::io(&dir, e))?;
                for entry in entries {
                    let entry = entry.map_err(|e| Error::io(&dir, e))?;
                    let name = entry.file_name();
                    if name.to_string_lossy().starts_with('.') {
                        continue; // .DS_Store, .git, our own temporary files
                    }
                    let Ok(file_type) = entry.file_type() else {
                        continue;
                    };
                    if file_type.is_dir() {
                        if let Some(rel) = root.rel_of(&entry.path()) {
                            if GENERATED_DIRS.contains(&rel.as_str()) && root.only.is_none() {
                                continue;
                            }
                            scan.dirs.insert(rel);
                        }
                        stack.push(entry.path());
                    } else if file_type.is_file() {
                        let Some(rel) = root.rel_of(&entry.path()) else {
                            continue;
                        };
                        if root.primary && rel == "catalog.ron" {
                            continue;
                        }
                        if scan.files.contains_key(&rel) || ignore.is_ignored(&rel) {
                            continue;
                        }
                        let Some(kind) = registry.kind_of(&rel) else {
                            continue;
                        };
                        let info = file_info(
                            &entry.path(),
                            kind,
                            root.index,
                            prev.and_then(|p| p.files.get(&rel)),
                        )?;
                        scan.files.insert(rel, info);
                    }
                }
            }
        }
        Ok(scan)
    }

    /// Re-read only `paths` (asset paths): a path that is gone is dropped, one that exists is
    /// (re)hashed. This is what the watcher's batches feed. A directory change needs
    /// [`Scan::run`].
    pub fn update_paths(
        &mut self,
        project: &Project,
        registry: &KindRegistry,
        paths: &[String],
    ) -> Result<()> {
        let ignore = project.ignore_matcher();
        for rel in paths {
            let found = project
                .asset_roots()
                .into_iter()
                .filter(|r| r.holds(rel))
                .map(|r| (r.index, r.file(rel)))
                .find(|(_, p)| p.is_file());
            let kind = registry.kind_of(rel);
            let skip = ignore.is_ignored(rel)
                || is_generated(rel)
                || (rel == "catalog.ron" && found.as_ref().is_some_and(|(i, _)| *i == 0));
            match (found, kind) {
                (Some((root, path)), Some(kind)) if !skip => {
                    let info = file_info(&path, kind, root, self.files.get(rel))?;
                    self.files.insert(rel.clone(), info);
                }
                _ => {
                    self.files.remove(rel);
                }
            }
        }
        Ok(())
    }

    /// Whether any asset lives under `dir` (an asset path prefix without a trailing slash).
    pub fn has_dir(&self, dir: &str) -> bool {
        let prefix = format!("{dir}/");
        self.files
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(k, _)| k.starts_with(&prefix))
    }

    /// The files of the primary root (the ones the catalog tracks).
    pub fn primary(&self) -> impl Iterator<Item = (&String, &FileInfo)> {
        self.files.iter().filter(|(_, f)| f.root == 0)
    }
}

fn file_info(path: &Path, kind: KindId, root: usize, prev: Option<&FileInfo>) -> Result<FileInfo> {
    let meta = fs::metadata(path).map_err(|e| Error::io(path, e))?;
    let mtime = meta.modified().ok();
    let size = meta.len();
    let hash = match prev {
        Some(p) if p.size == size && p.mtime == mtime && mtime.is_some() => p.hash.clone(),
        _ => hash_file(path).map_err(|e| Error::io(path, e))?,
    };
    Ok(FileInfo {
        kind,
        root,
        hash,
        size,
        mtime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::temp_project;

    fn write(project: &Project, rel: &str, text: &str) {
        let path = project.root().join("assets").join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn scan_classifies_hashes_and_ignores() {
        let (_g, project) = temp_project();
        write(&project, "materials/rock.mat.ron", "(a: 1)");
        write(&project, "textures/moss.png", "png");
        write(&project, "textures/moss.png.meta", "meta");
        write(&project, "textures/art.psd", "psd");
        write(&project, "notes.txt", "x");
        write(&project, ".hidden.mat.ron", "x");
        let scan = Scan::run(&project, &KindRegistry::builtin(), None).unwrap();
        let keys: Vec<_> = scan.files.keys().map(String::as_str).collect();
        assert_eq!(keys, ["materials/rock.mat.ron", "textures/moss.png"]);
        let rock = &scan.files["materials/rock.mat.ron"];
        assert_eq!(rock.hash, hash_bytes(b"(a: 1)"));
        assert_eq!(rock.hash.len(), HASH_LEN);
        assert_eq!(rock.kind, crate::kind::kinds::MATERIAL);
    }

    #[test]
    fn scan_skips_the_catalog_itself() {
        let (_g, project) = temp_project();
        assert!(project.catalog_path().is_file());
        let scan = Scan::run(&project, &KindRegistry::builtin(), None).unwrap();
        assert!(scan.files.is_empty(), "{:?}", scan.files);
    }

    #[test]
    fn update_paths_adds_changes_and_drops() {
        let (_g, project) = temp_project();
        let reg = KindRegistry::builtin();
        write(&project, "a.mat.ron", "1");
        let mut scan = Scan::run(&project, &reg, None).unwrap();
        let old = scan.files["a.mat.ron"].hash.clone();
        write(&project, "a.mat.ron", "22");
        write(&project, "b.mat.ron", "3");
        scan.update_paths(&project, &reg, &["a.mat.ron".into(), "b.mat.ron".into()])
            .unwrap();
        assert_ne!(scan.files["a.mat.ron"].hash, old);
        assert!(scan.files.contains_key("b.mat.ron"));
        fs::remove_file(project.root().join("assets/a.mat.ron")).unwrap();
        scan.update_paths(&project, &reg, &["a.mat.ron".into()])
            .unwrap();
        assert!(!scan.files.contains_key("a.mat.ron"));
    }

    #[test]
    fn unchanged_files_reuse_their_hash() {
        let (_g, project) = temp_project();
        let reg = KindRegistry::builtin();
        write(&project, "a.mat.ron", "1");
        let mut first = Scan::run(&project, &reg, None).unwrap();
        // poison the cached hash: a rescan with `prev` must trust size + mtime and keep it
        first.files.get_mut("a.mat.ron").unwrap().hash = "cached".into();
        let again = Scan::run(&project, &reg, Some(&first)).unwrap();
        assert_eq!(again.files["a.mat.ron"].hash, "cached");
        let fresh = Scan::run(&project, &reg, None).unwrap();
        assert_ne!(fresh.files["a.mat.ron"].hash, "cached");
    }

    #[test]
    fn has_dir_is_a_prefix_test_on_whole_segments() {
        let mut scan = Scan::default();
        let info = FileInfo {
            kind: KindId::new("K"),
            root: 0,
            hash: String::new(),
            size: 0,
            mtime: None,
        };
        scan.files.insert("scripts/ai/shade.gobo".into(), info);
        assert!(scan.has_dir("scripts/ai"));
        assert!(scan.has_dir("scripts"));
        assert!(!scan.has_dir("scripts/a"));
        assert!(!scan.has_dir("script"));
    }
}
