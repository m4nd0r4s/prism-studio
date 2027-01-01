//! The local registry (K1): the cache of packages and the index that lists them.
//!
//! ```text
//! ~/.prism/                          (or $PRISM_HOME: the tests and the scripted check use a temp dir)
//!   registry/index.json              every published package: id → versions, with the metadata
//!   registry/archives/<id>-<ver>.prismpkg   the packed packages the index points at
//!   packages/<id>/<ver>/             the unpacked package folders (the cache), content-checked
//! ```
//!
//! `index.json` is the **wire format** a remote marketplace will serve later: the same file, the
//! `archive` field becoming a URL. Everything the Marketplace panel shows (the cards, the details
//! page, the versions, the changelog, the dependencies and permissions) is in the index, so
//! browsing needs no package on disk.
//!
//! The cache is **content-hashed**: an entry is used only if its files hash to the index's
//! `hash`; otherwise it is unpacked again from the archive. Nothing here knows a project.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::package::{
    Kind, Package, PackageManifest, Permission, PkgError, Requires, collect_files, content_hash,
};
use super::resolve::{Candidate, Source};
use super::semver::{Version, VersionReq};
use super::zip;
use crate::util::write_atomic;

/// The environment variable that moves the whole per-user package area.
pub const HOME_ENV: &str = "PRISM_HOME";

/// The newest index format this build reads and writes.
pub const INDEX_FORMAT: u32 = 1;

/// `$PRISM_HOME`, else `~/.prism`; `None` without a home directory.
pub fn home_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os(HOME_ENV) {
        return Some(PathBuf::from(d));
    }
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join(".prism"))
}

/// One published version, as the index lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub version: Version,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub kinds: Vec<Kind>,
    #[serde(default)]
    pub requires: Requires,
    #[serde(default)]
    pub depends: BTreeMap<String, VersionReq>,
    #[serde(default)]
    pub provides: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub gallery: Vec<String>,
    /// The changelog section of this version (Markdown).
    #[serde(default)]
    pub changelog: String,
    /// The package's README (Markdown), for the details page.
    #[serde(default)]
    pub readme: String,
    /// The content hash of the package folder: what the lockfile pins.
    pub hash: String,
    /// Where the packed package is: relative to `registry/` here, a URL on a server.
    pub archive: String,
    /// Packed size in bytes.
    pub size: u64,
    /// Files in the package.
    #[serde(default)]
    pub files: usize,
    /// When it was published (Unix seconds).
    pub published: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexFile {
    pub format: u32,
    /// Per id, the versions, oldest first.
    pub packages: BTreeMap<String, Vec<IndexEntry>>,
}

/// The registry: where it lives and what the index says.
#[derive(Clone, Debug)]
pub struct Registry {
    home: PathBuf,
    index: IndexFile,
}

/// A package id with its newest version, for a list.
#[derive(Clone, Debug)]
pub struct Summary<'a> {
    pub id: &'a str,
    pub newest: &'a IndexEntry,
    pub versions: usize,
}

/// The section of a `CHANGELOG.md` for `version` (`## 1.0.0` or `## [1.0.0] - date`), else
/// nothing.
pub fn changelog_section(text: &str, version: &Version) -> String {
    let want = version.to_string();
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            if inside {
                break;
            }
            let h = h.trim().trim_start_matches('[');
            inside = h.starts_with(&want)
                && !h[want.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit() || c == '.');
            continue;
        }
        if inside {
            out.push(line);
        }
    }
    out.join("\n").trim().to_string()
}

impl Registry {
    /// The registry at the default home.
    pub fn open_default() -> Result<Registry, PkgError> {
        let home = home_dir().ok_or_else(|| {
            PkgError::Other(format!("no home directory: set {HOME_ENV} to a folder"))
        })?;
        Registry::open(&home)
    }

    /// The registry under `home`. A missing index is an empty registry.
    pub fn open(home: &Path) -> Result<Registry, PkgError> {
        let path = home.join("registry/index.json");
        let index = match fs::read_to_string(&path) {
            Ok(text) => {
                let index: IndexFile = serde_json::from_str(&text)
                    .map_err(|e| PkgError::Other(format!("{}: {e}", path.display())))?;
                if index.format > INDEX_FORMAT {
                    return Err(PkgError::Other(format!(
                        "{}: index format {} is newer than the {INDEX_FORMAT} this version reads",
                        path.display(),
                        index.format
                    )));
                }
                index
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => IndexFile {
                format: INDEX_FORMAT,
                packages: BTreeMap::new(),
            },
            Err(e) => return Err(PkgError::io(&path, e)),
        };
        Ok(Registry {
            home: home.to_path_buf(),
            index,
        })
    }

    /// A number that changes when the index under `home` is written, without reading it: for a view
    /// that asks every frame whether something was published.
    pub fn stamp(home: &Path) -> u64 {
        let Ok(meta) = fs::metadata(home.join("registry/index.json")) else {
            return 0;
        };
        let at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as u64);
        at.wrapping_mul(1_000_003).wrapping_add(meta.len()) | 1
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn index(&self) -> &IndexFile {
        &self.index
    }

    fn index_path(&self) -> PathBuf {
        self.home.join("registry/index.json")
    }

    /// `<home>/packages/<id>/<version>/`.
    pub fn cache_dir(&self, id: &str, version: &Version) -> PathBuf {
        self.home
            .join("packages")
            .join(id)
            .join(version.to_string())
    }

    fn save(&self) -> Result<(), PkgError> {
        let path = self.index_path();
        let dir = path.parent().expect("a parent");
        fs::create_dir_all(dir).map_err(|e| PkgError::io(dir, e))?;
        let text = serde_json::to_string_pretty(&self.index)
            .map_err(|e| PkgError::Other(e.to_string()))?;
        write_atomic(&path, format!("{text}\n").as_bytes()).map_err(|e| PkgError::io(&path, e))
    }

    /// How many versions the registry lists in all (a cheap change signal for a panel).
    pub fn versions_count(&self) -> usize {
        self.index.packages.values().map(Vec::len).sum()
    }

    /// Whether nothing was published.
    pub fn is_empty(&self) -> bool {
        self.index.packages.is_empty()
    }

    /// Every version of `id`, oldest first.
    pub fn versions(&self, id: &str) -> &[IndexEntry] {
        self.index.packages.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn entry(&self, id: &str, version: &Version) -> Option<&IndexEntry> {
        self.versions(id).iter().find(|e| e.version == *version)
    }

    /// The newest version of `id` that is not a pre-release (else the newest of all).
    pub fn latest(&self, id: &str) -> Option<&IndexEntry> {
        let vs = self.versions(id);
        vs.iter()
            .rev()
            .find(|e| e.version.pre.is_none())
            .or_else(|| vs.last())
    }

    /// The packages, sorted by id, filtered by a search text (id, name, description, tags), a
    /// kind and a tag.
    pub fn search(&self, query: &str, kind: Option<Kind>, tag: Option<&str>) -> Vec<Summary<'_>> {
        let q = query.trim().to_lowercase();
        self.index
            .packages
            .iter()
            .filter_map(|(id, vs)| {
                let newest = self.latest(id)?;
                let hit = q.is_empty()
                    || id.to_lowercase().contains(&q)
                    || newest.name.to_lowercase().contains(&q)
                    || newest.description.to_lowercase().contains(&q)
                    || newest.tags.iter().any(|t| t.to_lowercase().contains(&q));
                let kind_ok = kind.is_none_or(|k| newest.kinds.contains(&k));
                let tag_ok = tag.is_none_or(|t| newest.tags.iter().any(|x| x == t));
                (hit && kind_ok && tag_ok).then_some(Summary {
                    id: id.as_str(),
                    newest,
                    versions: vs.len(),
                })
            })
            .collect()
    }

    /// Every tag in use, sorted.
    pub fn tags(&self) -> Vec<String> {
        let mut t: Vec<String> = self
            .index
            .packages
            .keys()
            .filter_map(|id| self.latest(id))
            .flat_map(|e| e.tags.iter().cloned())
            .collect();
        t.sort();
        t.dedup();
        t
    }

    /// Packs a folder into the bytes of a `.prismpkg`, after checking it. Refuses what this
    /// Studio cannot install yet.
    pub fn pack(dir: &Path) -> Result<(Package, Vec<u8>), PkgError> {
        let pkg = Package::load(dir)?;
        pkg.manifest.check_supported()?;
        let files = collect_files(dir)?;
        Ok((pkg, zip::write(&files)))
    }

    /// Reads a `.prismpkg` into `dest` (created; must not exist) and loads it. The files are
    /// written beside `dest` first and renamed, so a failure leaves nothing behind.
    pub fn unpack(bytes: &[u8], dest: &Path) -> Result<Package, PkgError> {
        let files = zip::read(bytes).map_err(|e| PkgError::Other(e.to_string()))?;
        let parent = dest
            .parent()
            .ok_or_else(|| PkgError::Other("bad destination".into()))?;
        fs::create_dir_all(parent).map_err(|e| PkgError::io(parent, e))?;
        let tmp = parent.join(format!(
            ".unpack-{}-{}",
            std::process::id(),
            dest.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let result = (|| {
            for (rel, data) in &files {
                let path = tmp.join(rel);
                if let Some(d) = path.parent() {
                    fs::create_dir_all(d).map_err(|e| PkgError::io(d, e))?;
                }
                fs::write(&path, data).map_err(|e| PkgError::io(&path, e))?;
            }
            Package::load(&tmp)?;
            // the cache is shared by every project: its files are read-only (a stray edit through
            // a mounted path fails instead of changing the package for everyone)
            for (rel, _) in &files {
                let path = tmp.join(rel);
                if let Ok(meta) = fs::metadata(&path) {
                    let mut perm = meta.permissions();
                    perm.set_readonly(true);
                    let _ = fs::set_permissions(&path, perm);
                }
            }
            fs::rename(&tmp, dest).map_err(|e| PkgError::io(dest, e))
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
        Package::load(dest)
    }

    /// Publishes a package folder to this registry: packs it, stores the archive and the unpacked
    /// copy, and lists it. Publishing the same content again is a no-op; the same version with
    /// other content is refused (bump the version).
    pub fn publish_local(&mut self, dir: &Path) -> Result<IndexEntry, PkgError> {
        let (pkg, bytes) = Registry::pack(dir)?;
        let m = &pkg.manifest;
        if let Some(old) = self.entry(&m.id, &m.version) {
            if old.hash == pkg.hash {
                return Ok(old.clone());
            }
            return Err(PkgError::Other(format!(
                "{} {} is already published with different content: bump the version in package.toml",
                m.id, m.version
            )));
        }
        let files = collect_files(dir)?;
        let text_of = |name: &str| {
            files
                .iter()
                .find(|(f, _)| f == name)
                .and_then(|(_, b)| String::from_utf8(b.clone()).ok())
        };
        let changelog = text_of("CHANGELOG.md")
            .map(|t| changelog_section(&t, &m.version))
            .unwrap_or_default();
        let readme = text_of("README.md").unwrap_or_default();
        let archive = format!("archives/{}-{}.prismpkg", m.id, m.version);
        let path = self.home.join("registry").join(&archive);
        let adir = path.parent().expect("a parent");
        fs::create_dir_all(adir).map_err(|e| PkgError::io(adir, e))?;
        write_atomic(&path, &bytes).map_err(|e| PkgError::io(&path, e))?;
        let entry = IndexEntry {
            id: m.id.clone(),
            version: m.version.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            authors: m.authors.clone(),
            license: m.license.clone(),
            tags: m.tags.clone(),
            kinds: m.kinds.clone(),
            requires: m.requires.clone(),
            depends: m.depends.clone(),
            provides: m.provides.clone(),
            permissions: m.permissions.clone(),
            thumbnail: m.thumbnail.clone(),
            gallery: m.gallery.clone(),
            changelog,
            readme: readme.chars().take(20_000).collect(),
            hash: pkg.hash.clone(),
            archive,
            size: bytes.len() as u64,
            files: pkg.files,
            published: crate::config::now(),
        };
        let list = self.index.packages.entry(m.id.clone()).or_default();
        list.push(entry.clone());
        list.sort_by(|a, b| a.version.cmp(&b.version));
        self.index.format = INDEX_FORMAT;
        self.save()?;
        self.ensure_cached(&entry)?;
        Ok(entry)
    }

    /// Takes a version out of the local registry (its index entry, its archive and its cache
    /// folder): for a package still under development that must be published again with other
    /// content under the same version. A project that locks the old content then fails its hash
    /// check until it installs again.
    pub fn unpublish_local(&mut self, id: &str, version: &Version) -> Result<(), PkgError> {
        let Some(old) = self.entry(id, version).cloned() else {
            return Err(PkgError::NotFound(format!(
                "{id} {version} is not in the registry"
            )));
        };
        if let Some(list) = self.index.packages.get_mut(id) {
            list.retain(|e| e.version != *version);
            if list.is_empty() {
                self.index.packages.remove(id);
            }
        }
        self.save()?;
        let archive = self.home.join("registry").join(&old.archive);
        let _ = fs::remove_file(&archive);
        let dir = self.cache_dir(id, version);
        if dir.is_dir() {
            fs::remove_dir_all(&dir).map_err(|e| PkgError::io(&dir, e))?;
        }
        Ok(())
    }

    /// The folder of a published version, unpacked and checked against the index's hash
    /// (unpacked from the archive if it is missing or does not match).
    pub fn ensure_cached(&self, entry: &IndexEntry) -> Result<PathBuf, PkgError> {
        let dir = self.cache_dir(&entry.id, &entry.version);
        if dir.is_dir() {
            match Package::load(&dir) {
                Ok(p) if p.hash == entry.hash => return Ok(dir),
                _ => {
                    fs::remove_dir_all(&dir).map_err(|e| PkgError::io(&dir, e))?;
                }
            }
        }
        let archive = self.home.join("registry").join(&entry.archive);
        let bytes = fs::read(&archive).map_err(|e| {
            PkgError::NotFound(format!(
                "{} {}: the archive {} cannot be read ({e})",
                entry.id,
                entry.version,
                archive.display()
            ))
        })?;
        let pkg = Registry::unpack(&bytes, &dir)?;
        if pkg.hash != entry.hash {
            let _ = fs::remove_dir_all(&dir);
            return Err(PkgError::Hash(format!(
                "{} {}: the archive's content is {} but the index says {}",
                entry.id, entry.version, pkg.hash, entry.hash
            )));
        }
        Ok(dir)
    }

    /// Whether the cache already holds this exact version (checked by hash).
    pub fn is_cached(&self, entry: &IndexEntry) -> bool {
        let dir = self.cache_dir(&entry.id, &entry.version);
        dir.is_dir() && Package::load(&dir).is_ok_and(|p| p.hash == entry.hash)
    }

    /// A file of a package for the Marketplace (its thumbnail, a gallery picture): from the cache
    /// when it is there, else out of the archive. `None` when the package has no such file or its
    /// archive cannot be read. A server would answer the same from a URL.
    pub fn media(&self, entry: &IndexEntry, rel: &str) -> Option<Vec<u8>> {
        if !zip::safe_path(rel) {
            return None;
        }
        let safe = rel.to_string();
        if let Ok(b) = fs::read(self.cache_dir(&entry.id, &entry.version).join(&safe)) {
            return Some(b);
        }
        let bytes = fs::read(self.home.join("registry").join(&entry.archive)).ok()?;
        zip::read(&bytes)
            .ok()?
            .into_iter()
            .find_map(|(p, data)| (p == safe).then_some(data))
    }

    /// Installs a package folder into the cache without publishing it (`install --path`): the
    /// folder is loaded and its manifest returned.
    pub fn load_folder(dir: &Path) -> Result<Package, PkgError> {
        let p = Package::load(dir)?;
        p.manifest.check_supported()?;
        Ok(p)
    }

    /// The hash a folder would have if it were published: `package.toml` and files.
    pub fn hash_of(dir: &Path) -> Result<String, PkgError> {
        Ok(content_hash(&collect_files(dir)?))
    }
}

impl Source for Registry {
    fn candidates(&self, id: &str) -> Vec<Candidate> {
        self.versions(id)
            .iter()
            .map(|e| Candidate {
                version: e.version.clone(),
                depends: e.depends.clone(),
            })
            .collect()
    }
}

/// Re-exported so callers can name the manifest a registry entry came from.
pub type Manifest = PackageManifest;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes a package folder: `files` are `(path, text)`.
    pub fn make_package(
        root: &Path,
        id: &str,
        version: &str,
        depends: &str,
        files: &[(&str, &str)],
    ) -> PathBuf {
        let dir = root.join(format!("src-{id}-{version}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("package.toml"),
            format!(
                "[package]\nid = \"{id}\"\nversion = \"{version}\"\nname = \"Test\"\ndescription = \"A test package\"\ntags = [\"test\", \"ui\"]\nkinds = [\"asset-pack\"]\ndepends = {{ {depends} }}\n\n[contents]\nassets = \"assets/\"\n"
            ),
        )
        .unwrap();
        for (rel, text) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        dir
    }

    fn temp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn publish_lists_caches_and_reopens() {
        let t = temp();
        let home = t.path().join("home");
        let src = make_package(t.path(), "t.one", "1.0.0", "", &[("assets/a.txt", "a")]);
        fs::write(
            src.join("CHANGELOG.md"),
            "# Log\n\n## 1.0.0\n- first\n\n## 0.9.0\n- old\n",
        )
        .unwrap();
        let mut reg = Registry::open(&home).unwrap();
        assert!(reg.index().packages.is_empty());
        let before = Registry::stamp(&home);
        let e = reg.publish_local(&src).unwrap();
        assert_ne!(Registry::stamp(&home), before);
        assert_eq!(Registry::stamp(&home), Registry::stamp(&home));
        assert_eq!(e.changelog, "- first");
        assert!(e.hash.starts_with("sha256:"));
        assert!(
            reg.cache_dir("t.one", &e.version)
                .join("assets/a.txt")
                .is_file()
        );
        assert!(
            home.join("registry/archives/t.one-1.0.0.prismpkg")
                .is_file()
        );
        // a second process sees it
        let again = Registry::open(&home).unwrap();
        assert_eq!(again.latest("t.one").unwrap().hash, e.hash);
        assert_eq!(again.search("test", None, None).len(), 1);
        assert_eq!(again.search("zzz", None, None).len(), 0);
        assert_eq!(again.search("", Some(Kind::UiKit), None).len(), 0);
        assert_eq!(again.search("", Some(Kind::AssetPack), Some("ui")).len(), 1);
        assert_eq!(again.tags(), ["test", "ui"]);
    }

    #[test]
    fn publishing_twice_is_a_no_op_but_new_content_needs_a_new_version() {
        let t = temp();
        let mut reg = Registry::open(&t.path().join("h")).unwrap();
        let src = make_package(t.path(), "t.one", "1.0.0", "", &[("assets/a.txt", "a")]);
        let a = reg.publish_local(&src).unwrap();
        let b = reg.publish_local(&src).unwrap();
        assert_eq!(a, b);
        assert_eq!(reg.versions("t.one").len(), 1);
        fs::write(src.join("assets/a.txt"), "changed").unwrap();
        let e = reg.publish_local(&src).unwrap_err().to_string();
        assert!(e.contains("bump the version"), "{e}");
    }

    #[test]
    fn the_cache_is_repaired_from_the_archive_by_hash() {
        let t = temp();
        let mut reg = Registry::open(&t.path().join("h")).unwrap();
        let src = make_package(t.path(), "t.one", "1.0.0", "", &[("assets/a.txt", "a")]);
        let e = reg.publish_local(&src).unwrap();
        let dir = reg.cache_dir("t.one", &e.version);
        assert!(
            fs::write(dir.join("assets/a.txt"), "edit").is_err(),
            "the cache is read-only"
        );
        fs::remove_file(dir.join("assets/a.txt")).unwrap();
        fs::write(dir.join("assets/a.txt"), "tampered").unwrap();
        assert!(!reg.is_cached(&e));
        reg.ensure_cached(&e).unwrap();
        assert_eq!(fs::read_to_string(dir.join("assets/a.txt")).unwrap(), "a");
        assert!(reg.is_cached(&e));
        // an archive that does not match the index is refused
        fs::remove_dir_all(&dir).unwrap();
        let other = make_package(t.path(), "t.two", "1.0.0", "", &[("assets/z.txt", "z")]);
        let (_, bytes) = Registry::pack(&other).unwrap();
        fs::write(t.path().join("h/registry").join(&e.archive), bytes).unwrap();
        let err = reg.ensure_cached(&e).unwrap_err().to_string();
        assert!(err.contains("index says") || err.contains("t.two"), "{err}");
        assert!(!dir.exists(), "a bad unpack leaves nothing behind");
    }

    #[test]
    fn versions_sort_and_latest_skips_pre_releases() {
        let t = temp();
        let mut reg = Registry::open(&t.path().join("h")).unwrap();
        for v in ["1.10.0", "1.2.0", "2.0.0-beta.1"] {
            let src = make_package(t.path(), "t.one", v, "", &[("assets/a.txt", v)]);
            reg.publish_local(&src).unwrap();
        }
        let order: Vec<String> = reg
            .versions("t.one")
            .iter()
            .map(|e| e.version.to_string())
            .collect();
        assert_eq!(order, ["1.2.0", "1.10.0", "2.0.0-beta.1"]);
        assert_eq!(reg.latest("t.one").unwrap().version.to_string(), "1.10.0");
    }

    #[test]
    fn a_runtime_package_is_published_with_its_crate_but_not_its_target_folder() {
        let t = temp();
        let mut reg = Registry::open(&t.path().join("h")).unwrap();
        let dir = t.path().join("tool");
        fs::create_dir_all(dir.join("crate/src")).unwrap();
        fs::create_dir_all(dir.join("crate/target/debug")).unwrap();
        fs::write(dir.join("crate/src/lib.rs"), "//").unwrap();
        fs::write(
            dir.join("crate/Cargo.toml"),
            "[package]\nname = \"t_tool\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("crate/target/debug/big.o"), "build output").unwrap();
        let manifest = "[package]\nid = \"t.tool\"\nversion = \"0.1.0\"\nkinds = [\"runtime\"]\n[contents]\nrust = \"crate/\"\n";
        fs::write(dir.join("package.toml"), manifest).unwrap();
        let e = reg.publish_local(&dir).unwrap();
        let cache = reg.cache_dir("t.tool", &e.version);
        assert!(cache.join("crate/src/lib.rs").is_file());
        assert!(
            !cache.join("crate/target").exists(),
            "the build output is not part of the package"
        );
        // a crate without a Cargo.toml is refused, with the reason
        fs::remove_file(dir.join("crate/Cargo.toml")).unwrap();
        let e = reg.publish_local(&dir).unwrap_err().to_string();
        assert!(e.contains("Cargo.toml"), "{e}");
    }

    #[test]
    fn the_registry_is_a_source_for_the_resolver() {
        let t = temp();
        let mut reg = Registry::open(&t.path().join("h")).unwrap();
        reg.publish_local(&make_package(
            t.path(),
            "t.base",
            "1.0.0",
            "",
            &[("assets/a", "1")],
        ))
        .unwrap();
        reg.publish_local(&make_package(
            t.path(),
            "t.base",
            "1.1.0",
            "",
            &[("assets/a", "2")],
        ))
        .unwrap();
        reg.publish_local(&make_package(
            t.path(),
            "t.top",
            "1.0.0",
            "\"t.base\" = \"^1\"",
            &[("assets/a", "3")],
        ))
        .unwrap();
        let r = super::super::resolve::resolve(
            &[("t.top".into(), "*".parse().unwrap())],
            &reg,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(r["t.base"].to_string(), "1.1.0");
    }

    #[test]
    fn changelog_sections_are_found_by_heading() {
        let v: Version = "1.0.0".parse().unwrap();
        let t = "## [1.0.0] - 2026-12-14\n- a\n- b\n## 1.0.1\n- c\n";
        assert_eq!(changelog_section(t, &v), "- a\n- b");
        assert_eq!(changelog_section("## 1.0.10\n- x", &v), "");
        assert_eq!(changelog_section("nothing", &v), "");
    }
}
