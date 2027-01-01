//! Installing, removing, updating and linking packages in a project (K1), as **plans**.
//!
//! [`plan`] works out what an operation does to the project without touching the project: the new
//! text of `Prism.toml` and of `prism.lock`, and the list of packages that come, go or change
//! version. (It does put the packages it needs into the registry's cache, which is only a cache.)
//! The CLI writes the files of a plan ([`apply_files`]); the Studio records them as one step of
//! the project's history, so an install is undone with Cmd+Z like a move.
//!
//! The rules:
//! * `[packages]` holds what the project **asks for**; `prism.lock` holds **every** installed
//!   package, dependencies included, with the exact version and the content hash.
//! * One version per id ([`super::resolve`]). Installing never upgrades what is installed
//!   ([`resolve`](super::resolve::resolve) prefers the locked versions); `update` does.
//! * A package that `requires` another Studio, Prism, Bevy or Gobo than the project's is refused,
//!   and says which side is which.
//! * A **runtime** package (K3) also puts the generated `prism_packages` crate into the plan
//!   (`.prism/gen/prism_packages/`, see [`super::native`]), and lists what the install must
//!   confirm in [`PkgPlan::native`].
//! * Removing a package also drops the dependencies nobody else needs. A package another one
//!   depends on cannot be removed on its own.
//! * A **linked** dev package (`{ path = "../dev" }`) is read in place, not cached, and is not
//!   pinned by a hash: its files change while you work and the Studio hot-reloads them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::lock::{Lock, LockedPackage, PackageDep, mounts};
use super::native::{self, NativeNotice};
use super::package::{Package, PkgError};
use super::registry::Registry;
use super::resolve::{Candidate, Source, resolve};
use super::semver::{Version, VersionReq};
use crate::catalog::Catalog;
use crate::project::Project;
use crate::util::{normalize, write_atomic};
use crate::versions::{BEVY_MINOR, GOBO_VERSION, PRISM_MINOR, STUDIO_VERSION};

/// What to do.
#[derive(Clone, Debug)]
pub enum Op {
    /// A package of the registry, at a requirement (default: `^<newest>`).
    Install { id: String, req: Option<VersionReq> },
    /// A package folder read in place.
    Link { dir: PathBuf },
    /// Remove one of the packages the project asked for.
    Remove { id: String },
    /// Move to the newest versions the requirements allow: one package, or all of them.
    Update { id: Option<String> },
}

/// One package that comes, goes or changes version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PkgChange {
    pub id: String,
    pub from: Option<Version>,
    pub to: Option<Version>,
    pub linked: bool,
}

impl PkgChange {
    /// `Install` / `Remove` / `Update` wording for a list.
    pub fn describe(&self) -> String {
        match (&self.from, &self.to) {
            (None, Some(t)) => format!("{} {t} (new)", self.id),
            (Some(f), None) => format!("{} {f} (removed)", self.id),
            (Some(f), Some(t)) => format!("{} {f} -> {t}", self.id),
            (None, None) => self.id.clone(),
        }
    }
}

/// A file an operation rewrites: `before` and `after` are the whole bytes (`None`: no file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdit {
    pub path: PathBuf,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

/// What an operation would do.
#[derive(Clone, Debug)]
pub struct PkgPlan {
    /// The History's label: `Install prism.ui-kit-dark 1.0.0`.
    pub label: String,
    pub changes: Vec<PkgChange>,
    /// The files that differ afterwards: `Prism.toml` and `prism.lock`.
    pub files: Vec<FileEdit>,
    /// The package the operation was about.
    pub subject: Option<String>,
    /// The runtime packages this operation brings or changes: what the install must **confirm**
    /// (native code runs in the game). Empty for content and editor packages.
    pub native: Vec<NativeNotice>,
    /// Whether the game's Rust changes (a runtime package comes, goes or changes): the generated
    /// crate is in `files` and the game needs a rebuild.
    pub rebuild: bool,
    /// Things the person should know: a file of `[contents] project` that was kept because the
    /// project already had another one, or because it was edited.
    pub notes: Vec<String>,
    /// Folders `files` creates (parents first): a step's Undo takes them away again.
    pub dirs_made: Vec<PathBuf>,
    /// Folders `files` empties (deepest first).
    pub dirs_removed: Vec<PathBuf>,
    /// The files a package owns in the project once the plan is applied (copies it wrote now,
    /// and ones that were already its and untouched): the catalog records each with its origin.
    pub vendored: Vec<Owned>,
    /// Asset paths that stop being a package's: the catalog drops their origin (a file the person
    /// edited stays in the project as their own) or the entry itself (the file is gone).
    pub released: Vec<String>,
}

/// A file of the project that a package owns: its path under the primary asset root and where it
/// came from. `hash` is the file as the package wrote it ([`crate::scan::hash_bytes`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    pub rel: String,
    pub package: String,
    pub version: String,
    pub hash: String,
}

impl PkgPlan {
    /// Nothing would change.
    pub fn is_noop(&self) -> bool {
        self.files.is_empty()
    }
}

/// Takes the folders a plan emptied away (the CLI's way, after [`apply_files`]).
pub fn remove_empty_dirs(plan: &PkgPlan) {
    for d in &plan.dirs_removed {
        let _ = fs::remove_dir(d);
    }
}

/// Writes the files of a plan (the CLI's way; the Studio goes through its history).
pub fn apply_files(files: &[FileEdit]) -> Result<(), PkgError> {
    for f in files {
        match &f.after {
            Some(bytes) => {
                if let Some(dir) = f.path.parent() {
                    fs::create_dir_all(dir).map_err(|e| PkgError::io(dir, e))?;
                }
                write_atomic(&f.path, bytes).map_err(|e| PkgError::io(&f.path, e))?
            }
            None => match fs::remove_file(&f.path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(PkgError::io(&f.path, e)),
            },
        }
    }
    Ok(())
}

/// `target` as a path relative to the directory `from` (`../dev-pack`); `target` itself when
/// there is no common root.
pub fn relative_path(from: &Path, target: &Path) -> PathBuf {
    let from = normalize(from);
    let target = normalize(target);
    let a: Vec<_> = from.components().collect();
    let b: Vec<_> = target.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return target;
    }
    let mut out = PathBuf::new();
    for _ in common..a.len() {
        out.push("..");
    }
    for c in &b[common..] {
        out.push(c.as_os_str());
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// Whether this Studio, and the project's Prism, Bevy and Gobo, satisfy what a package requires.
/// The project's `bevy` and `prism` pins (`Prism.toml`) are what is compared, not only what this
/// Studio ships, so the message says which side is which.
pub fn check_requires(
    project: &Project,
    id: &str,
    version: &Version,
    r: &super::package::Requires,
) -> Result<(), PkgError> {
    let minor = |v: &str| -> Version {
        let v = v.trim();
        let full = if v.matches('.').count() >= 2 {
            v.to_string()
        } else {
            format!("{v}.0")
        };
        full.parse().unwrap_or_else(|_| Version::new(0, 0, 0))
    };
    let studio: Version = STUDIO_VERSION.parse().expect("a version");
    if let Some(req) = &r.studio
        && !req.matches(&studio)
    {
        return Err(PkgError::Resolve(format!(
            "{id} {version} requires Prism Studio {req}, this is {studio}"
        )));
    }
    let m = &project.manifest().project;
    let prism = m.prism.as_deref().unwrap_or(PRISM_MINOR);
    if let Some(req) = &r.prism
        && !req.matches(&minor(prism))
    {
        return Err(PkgError::Resolve(format!(
            "{id} {version} requires Prism {req}, this project uses Prism {prism} (Prism.toml `prism`; this Studio edits Prism {PRISM_MINOR})"
        )));
    }
    let bevy = m.bevy.as_deref().unwrap_or(BEVY_MINOR);
    if let Some(req) = &r.bevy
        && !req.matches(&minor(bevy))
    {
        return Err(PkgError::Resolve(format!(
            "{id} {version} requires Bevy {req}, this project uses Bevy {bevy} (Prism.toml `bevy`): the package's crate is built for another Bevy"
        )));
    }
    let gobo: Version = GOBO_VERSION.parse().expect("a version");
    if let Some(req) = &r.gobo
        && !req.matches(&gobo)
    {
        return Err(PkgError::Resolve(format!(
            "{id} {version} requires Gobo {req}, this Studio has Gobo {gobo}"
        )));
    }
    Ok(())
}

/// The registry, with linked dev packages overlaid: a linked id has exactly the version its folder
/// says.
struct Overlay<'a> {
    reg: &'a Registry,
    linked: BTreeMap<String, Candidate>,
}

impl Source for Overlay<'_> {
    fn candidates(&self, id: &str) -> Vec<Candidate> {
        match self.linked.get(id) {
            Some(c) => vec![c.clone()],
            None => self.reg.candidates(id),
        }
    }
}

fn locked_versions(lock: &Lock) -> BTreeMap<String, Version> {
    lock.packages
        .iter()
        .filter(|p| p.path.is_none())
        .map(|p| (p.id.clone(), p.version.clone()))
        .collect()
}

/// Works out an operation. Reads the project and the registry; writes nothing but the cache.
pub fn plan(project: &Project, reg: &Registry, op: &Op) -> Result<PkgPlan, PkgError> {
    let old_lock = Lock::load(project.root())?;
    let mut deps: BTreeMap<String, PackageDep> = project.manifest().packages.clone();
    let mut prefer = locked_versions(&old_lock);
    let mut set_dep: Option<(String, PackageDep)> = None;
    let mut remove_dep: Option<String> = None;
    let subject;

    match op {
        Op::Install { id, req } => {
            subject = Some(id.clone());
            if let Some(PackageDep::Link { path }) = deps.get(id) {
                return Err(PkgError::Other(format!(
                    "{id} is linked from {path}: remove the link first"
                )));
            }
            let req = match req {
                Some(r) => r.clone(),
                None => match deps.get(id) {
                    Some(PackageDep::Req(r)) if old_lock.get(id).is_some() => {
                        return Err(PkgError::Other(format!(
                            "{id} {} is already installed (asked for {r}); `update` moves it",
                            old_lock
                                .get(id)
                                .map(|p| p.version.to_string())
                                .unwrap_or_default()
                        )));
                    }
                    _ => {
                        let e = reg.latest(id).ok_or_else(|| {
                            PkgError::NotFound(format!(
                                "no package `{id}` in the registry ({})",
                                reg.home().join("registry/index.json").display()
                            ))
                        })?;
                        format!("^{}", e.version)
                            .parse()
                            .map_err(|e: String| PkgError::Other(e))?
                    }
                },
            };
            let dep = PackageDep::Req(req);
            deps.insert(id.clone(), dep.clone());
            set_dep = Some((id.clone(), dep));
        }
        Op::Link { dir } => {
            let pkg = Package::load(dir)?;
            pkg.manifest.check_supported()?;
            check_requires(
                project,
                &pkg.manifest.id,
                &pkg.manifest.version,
                &pkg.manifest.requires,
            )?;
            let id = pkg.manifest.id.clone();
            subject = Some(id.clone());
            let rel = relative_path(
                project.root(),
                &fs::canonicalize(dir).unwrap_or_else(|_| dir.clone()),
            );
            let dep = PackageDep::Link {
                path: rel.to_string_lossy().replace('\\', "/"),
            };
            deps.insert(id.clone(), dep.clone());
            set_dep = Some((id, dep));
            prefer.remove(&pkg.manifest.id);
        }
        Op::Remove { id } => {
            subject = Some(id.clone());
            if !deps.contains_key(id) {
                return Err(match old_lock.get(id) {
                    Some(_) => {
                        let users: Vec<String> = deps.keys().cloned().collect();
                        PkgError::Other(format!(
                            "{id} is installed because another package needs it ({}): remove that one instead",
                            users.join(", ")
                        ))
                    }
                    None => PkgError::NotFound(format!("{id} is not installed")),
                });
            }
            // another package that depends on it keeps it
            for p in &old_lock.packages {
                if p.id == *id {
                    continue;
                }
                let needs = installed_depends(project, reg, p).contains_key(id.as_str());
                if needs && deps.contains_key(&p.id) {
                    return Err(PkgError::Other(format!(
                        "{} needs {id}: remove {} first",
                        p.id, p.id
                    )));
                }
            }
            deps.remove(id);
            remove_dep = Some(id.clone());
        }
        Op::Update { id } => {
            subject = id.clone();
            match id {
                Some(id) => {
                    if !deps.contains_key(id) {
                        return Err(PkgError::NotFound(format!(
                            "{id} is not a package of this project (`prism pkg list`)"
                        )));
                    }
                    prefer.remove(id);
                }
                None => prefer.clear(),
            }
        }
    }

    // what the project asks for: requirements, and the folders linked in place
    let mut roots: Vec<(String, VersionReq)> = Vec::new();
    let mut linked: BTreeMap<String, Candidate> = BTreeMap::new();
    let mut linked_paths: BTreeMap<String, String> = BTreeMap::new();
    for (id, dep) in &deps {
        match dep {
            PackageDep::Req(r) => roots.push((id.clone(), r.clone())),
            PackageDep::Link { path } => {
                let dir = normalize(&project.root().join(path));
                let pkg = Package::load(&dir)?;
                pkg.manifest.check_supported()?;
                check_requires(
                    project,
                    &pkg.manifest.id,
                    &pkg.manifest.version,
                    &pkg.manifest.requires,
                )?;
                if pkg.manifest.id != *id {
                    return Err(PkgError::Other(format!(
                        "{path}: the folder is package {}, but Prism.toml links it as {id}",
                        pkg.manifest.id
                    )));
                }
                roots.push((id.clone(), VersionReq::exact(&pkg.manifest.version)));
                linked.insert(
                    id.clone(),
                    Candidate {
                        version: pkg.manifest.version.clone(),
                        depends: pkg.manifest.depends.clone(),
                    },
                );
                linked_paths.insert(id.clone(), path.clone());
            }
        }
    }
    let source = Overlay { reg, linked };
    let chosen = resolve(&roots, &source, &prefer)?;

    let mut packages = Vec::new();
    for (id, version) in &chosen {
        if let Some(path) = linked_paths.get(id) {
            packages.push(LockedPackage {
                id: id.clone(),
                version: version.clone(),
                hash: None,
                path: Some(path.clone()),
            });
            continue;
        }
        let entry = reg
            .entry(id, version)
            .ok_or_else(|| PkgError::NotFound(format!("{id} {version} is not in the registry")))?;
        check_requires(project, &entry.id, &entry.version, &entry.requires)?;
        reg.ensure_cached(entry)?;
        packages.push(LockedPackage {
            id: id.clone(),
            version: version.clone(),
            hash: Some(entry.hash.clone()),
            path: None,
        });
    }
    let new_lock = Lock { packages };

    // the changes against the old lock
    let mut changes = Vec::new();
    let ids: BTreeSet<&str> = old_lock
        .packages
        .iter()
        .chain(&new_lock.packages)
        .map(|p| p.id.as_str())
        .collect();
    for id in ids {
        let (old, new) = (old_lock.get(id), new_lock.get(id));
        let differs = match (old, new) {
            (Some(a), Some(b)) => a.version != b.version || a.hash != b.hash || a.path != b.path,
            _ => true,
        };
        if differs {
            changes.push(PkgChange {
                id: id.to_string(),
                from: old.map(|p| p.version.clone()),
                to: new.map(|p| p.version.clone()),
                linked: new.or(old).is_some_and(|p| p.path.is_some()),
            });
        }
    }

    // the files
    let mut files = Vec::new();
    let manifest_before = fs::read(project.manifest_path()).ok();
    let mut doc = project.manifest_doc().clone();
    if let Some((id, dep)) = &set_dep {
        doc.set_package(id, dep)
            .map_err(|e| PkgError::Other(e.to_string()))?;
    }
    if let Some(id) = &remove_dep {
        doc.remove_package(id)
            .map_err(|e| PkgError::Other(e.to_string()))?;
    }
    let manifest_after = doc.text().into_bytes();
    if manifest_before.as_deref() != Some(manifest_after.as_slice()) {
        files.push(FileEdit {
            path: project.manifest_path(),
            before: manifest_before,
            after: Some(manifest_after),
        });
    }
    let lock_path = project.lock_path();
    let lock_before = fs::read(&lock_path).ok();
    let lock_after = if new_lock.packages.is_empty() {
        None
    } else {
        Some(new_lock.to_text().into_bytes())
    };
    if lock_before != lock_after {
        files.push(FileEdit {
            path: lock_path,
            before: lock_before,
            after: lock_after,
        });
    }

    // K3: the generated crate that plugs the runtime packages in, from the new lock
    let new_mounts = mounts(project.root(), Some(reg.home()), &new_lock);
    let natives = native::native_packages(&new_mounts)?;
    files.extend(native::edits(project.root(), &natives));
    let was_native = |id: &str| {
        project
            .packages()
            .iter()
            .any(|m| m.id == id && m.manifest.as_ref().is_some_and(|x| x.is_native()))
    };
    let rebuild = changes
        .iter()
        .any(|c| was_native(&c.id) || natives.iter().any(|n| n.id == c.id));
    let notices = natives
        .iter()
        .filter(|n| changes.iter().any(|c| c.id == n.id && c.to.is_some()))
        .map(NativeNotice::of)
        .collect();

    // the files the packages copy into the project: `[contents] assets` under
    // `assets/packages/<id>/`, `[contents] project` at the paths the package gives
    let mut notes = Vec::new();
    let (mut dirs_made, mut dirs_removed) = (Vec::new(), Vec::new());
    let (mut vendored, mut released) = (Vec::new(), Vec::new());
    if let Some(root) = project.primary_root().map(|r| r.path) {
        let catalog = Catalog::load_or_empty(&project.catalog_path()).unwrap_or_default();
        let old_mounts: Vec<_> = mounts(project.root(), Some(reg.home()), &old_lock)
            .into_iter()
            .filter(|m| !m.linked)
            .collect();
        let mut old = source_files(&old_mounts)?;
        let new = source_files(&new_mounts)?;
        // a linked folder has no older version to compare with: what it had last time is written down
        let mut copied = BTreeSet::new();
        for p in old_lock.packages.iter().filter(|p| p.path.is_some()) {
            if let Some(last) = read_linked_record(project.root(), &p.id, &p.version) {
                copied.insert(p.id.clone());
                old.extend(last);
            }
        }
        let v = vendor_edits(&root, &catalog, &copied, &old, &new);
        files.extend(v.edits);
        let linked = |id: &str| new_mounts.iter().any(|m| m.id == id && m.linked);
        let ids: BTreeSet<&str> = old_lock
            .packages
            .iter()
            .map(|p| p.id.as_str())
            .chain(new_mounts.iter().map(|m| m.id.as_str()))
            .collect();
        for id in ids {
            files.extend(linked_record_edit(
                project.root(),
                id,
                linked(id).then_some(&new),
            ));
        }
        notes = v.notes;
        dirs_made = v.dirs_made;
        dirs_removed = v.dirs_removed;
        vendored = v.owned;
        released = v.released;
    }

    let label = label_of(op, &changes);
    Ok(PkgPlan {
        label,
        changes,
        files,
        subject,
        native: notices,
        rebuild,
        notes,
        dirs_made,
        dirs_removed,
        vendored,
        released,
    })
}

/// The folder under the primary asset root where a package's `[contents] assets` are copied:
/// `packages/<id with . and - as _>`. The id's dots and dashes become `_` because a shader's asset
/// path is its WESL module path (`package::packages::prism_dungeon_gen::floor`), and a module path
/// is made of identifiers.
pub fn vendor_dir(id: &str) -> String {
    format!("{VENDOR_DIR}/{}", script_module(id))
}

/// The folder every package's assets are copied into, under the primary asset root.
pub const VENDOR_DIR: &str = "packages";

/// A file a package ships, to be copied into the project.
struct Src {
    id: String,
    version: Version,
    hash: String,
    bytes: Vec<u8>,
}

/// The files the packages of `mounts` copy into the project, by the path they get under the
/// primary asset root: `[contents] assets` go to [`vendor_dir`], `[contents] project` keeps its
/// own paths. Two packages that want the same path are an error.
fn source_files(mounts: &[super::lock::PkgMount]) -> Result<BTreeMap<String, Src>, PkgError> {
    fn walk(dir: &Path, base: &Path, put: &mut dyn FnMut(String, Vec<u8>)) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                walk(&p, base, put);
            } else if t.is_file()
                && let (Ok(rel), Ok(bytes)) = (p.strip_prefix(base), fs::read(&p))
            {
                put(rel.to_string_lossy().replace('\\', "/"), bytes);
            }
        }
    }
    let mut out: BTreeMap<String, Src> = BTreeMap::new();
    let mut clash: Option<PkgError> = None;
    for m in mounts {
        let Some(man) = &m.manifest else { continue };
        let mut roots: Vec<(PathBuf, String)> = Vec::new();
        if let Some(d) = &m.assets {
            roots.push((d.clone(), format!("{}/", vendor_dir(&m.id))));
        }
        if let Some(sub) = &man.contents.project {
            roots.push((m.dir.join(sub.trim_end_matches('/')), String::new()));
        }
        for (base, prefix) in roots {
            walk(&base, &base, &mut |rel, bytes| {
                let rel = format!("{prefix}{rel}");
                let src = Src {
                    id: m.id.clone(),
                    version: m.version.clone(),
                    hash: crate::scan::hash_bytes(&bytes),
                    bytes,
                };
                if let Some(other) = out.get(&rel)
                    && other.id != m.id
                    && clash.is_none()
                {
                    clash = Some(PkgError::Other(format!(
                        "{} and {} both put a file at {rel}: only one of them can be installed",
                        other.id, m.id
                    )));
                }
                out.insert(rel, src);
            });
        }
    }
    match clash {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// Where the files a linked package had at the last copy are written down (path to hash). It tells a
/// file the person deleted from one the package just got, as the cache does for an installed package.
/// Local to this machine, as the link is.
fn linked_record(root: &Path, id: &str) -> PathBuf {
    root.join(".prism/linked")
        .join(format!("{}.json", script_module(id)))
}

fn read_linked_record(root: &Path, id: &str, version: &Version) -> Option<BTreeMap<String, Src>> {
    let text = fs::read(linked_record(root, id)).ok()?;
    let files: BTreeMap<String, String> = serde_json::from_slice(&text).ok()?;
    Some(
        files
            .into_iter()
            .map(|(rel, hash)| {
                let src = Src {
                    id: id.to_string(),
                    version: version.clone(),
                    hash,
                    bytes: Vec::new(),
                };
                (rel, src)
            })
            .collect(),
    )
}

/// The edit that writes the record of a linked package from `files`; without them (it is not linked)
/// the one that takes the record away. `None`: the record is right.
fn linked_record_edit(
    root: &Path,
    id: &str,
    files: Option<&BTreeMap<String, Src>>,
) -> Option<FileEdit> {
    let path = linked_record(root, id);
    let before = fs::read(&path).ok();
    let after = files.map(|f| {
        let hashes: BTreeMap<&str, &str> = f
            .iter()
            .filter(|(_, s)| s.id == id)
            .map(|(rel, s)| (rel.as_str(), s.hash.as_str()))
            .collect();
        serde_json::to_vec_pretty(&hashes).unwrap_or_default()
    });
    (before != after).then_some(FileEdit {
        path,
        before,
        after,
    })
}

/// The folders of a linked package whose files are copied into the project.
pub(crate) fn copied_dirs(m: &super::lock::PkgMount) -> Vec<PathBuf> {
    let project = m
        .manifest
        .as_ref()
        .and_then(|x| x.contents.project.as_ref())
        .map(|p| m.dir.join(p.trim_end_matches('/')));
    m.assets.iter().cloned().chain(project).collect()
}

/// What brings the project's copies of its **linked** packages to what their folders have now: the
/// live half of a link (`prism pkg update` does the same with the whole project). Nothing else of the
/// project changes, and what the person edited or deleted stays so. `None`: nothing to do, or a linked
/// folder cannot be read right now.
pub fn sync_linked(project: &Project) -> Result<Option<PkgPlan>, PkgError> {
    let Some(root) = project.primary_root().map(|r| r.path) else {
        return Ok(None);
    };
    let linked: Vec<_> = project
        .packages()
        .iter()
        .filter(|m| m.linked && m.problem.is_none())
        // a folder that is away (a checkout under way) is not a package without files
        .filter(|m| {
            let declares = m
                .manifest
                .as_ref()
                .is_some_and(|x| x.contents.assets.is_some());
            declares == m.assets.is_some() && copied_dirs(m).iter().all(|d| d.is_dir())
        })
        .cloned()
        .collect();
    let mut catalog = Catalog::load_or_empty(&project.catalog_path()).unwrap_or_default();
    let others: Vec<_> = catalog
        .iter()
        .filter(|(_, e)| {
            e.origin
                .as_ref()
                .is_some_and(|o| !linked.iter().any(|m| m.id == o.package))
        })
        .map(|(g, _)| g.clone())
        .collect();
    for g in others {
        catalog.take(&g);
    }
    let new = source_files(&linked)?;
    let mut old = BTreeMap::new();
    let mut copied = BTreeSet::new();
    for m in &linked {
        if let Some(last) = read_linked_record(project.root(), &m.id, &m.version) {
            copied.insert(m.id.clone());
            old.extend(last);
        }
    }
    let v = vendor_edits(&root, &catalog, &copied, &old, &new);
    let mut files = v.edits;
    for m in &linked {
        files.extend(linked_record_edit(project.root(), &m.id, Some(&new)));
    }
    if files.is_empty() {
        return Ok(None);
    }
    Ok(Some(PkgPlan {
        label: "Copy the linked packages' changes".into(),
        changes: Vec::new(),
        files,
        subject: None,
        native: Vec::new(),
        rebuild: false,
        notes: v.notes,
        dirs_made: v.dirs_made,
        dirs_removed: v.dirs_removed,
        vendored: v.owned,
        released: v.released,
    }))
}

/// What moving the project's copied files from the old packages to the new ones does.
struct VendorEdits {
    edits: Vec<FileEdit>,
    notes: Vec<String>,
    dirs_made: Vec<PathBuf>,
    dirs_removed: Vec<PathBuf>,
    owned: Vec<Owned>,
    released: Vec<String>,
}

/// What moving the project from the `old` set of copied files to the `new` one writes. A file the
/// person edited, or one the project had already, is **kept** (and said in the notes): an install
/// never overwrites work, and a removal never deletes it.
///
/// What is **ours** (a package's copy) comes from the catalog: an entry with an `origin` names the
/// package and the hash the file had when it was copied, so an edit is a different hash. `old` (the
/// previous versions in the cache, and for a linked package what its folder had at the last copy,
/// with its id in `copied`) adds one thing: a package whose files the catalog tracks has
/// all of `old`'s files, so one that is missing now was **deleted by the person** and is not
/// brought back. A package the project never copied (an older Studio mounted it) has none of
/// them, and all its files are written.
fn vendor_edits(
    root: &Path,
    catalog: &Catalog,
    copied: &BTreeSet<String>,
    old: &BTreeMap<String, Src>,
    new: &BTreeMap<String, Src>,
) -> VendorEdits {
    use crate::scan::hash_bytes;
    // path -> (package, hash when copied), from the catalog
    let mut origin: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    let mut vendored_ids: BTreeSet<&str> = copied.iter().map(String::as_str).collect();
    for (_, e) in catalog.iter() {
        if let Some(o) = &e.origin {
            origin.insert(e.path.as_str(), (o.package.as_str(), o.source.as_str()));
            vendored_ids.insert(o.package.as_str());
        }
    }
    // the hash a file had when the package copied it, if it is ours
    let was = |rel: &str, id: &str| -> Option<String> {
        match origin.get(rel) {
            Some((pkg, h)) if *pkg == id => Some((*h).to_string()),
            _ => old
                .get(rel)
                .filter(|s| s.id == id && vendored_ids.contains(id))
                .map(|s| s.hash.clone()),
        }
    };
    let mut out = VendorEdits {
        edits: Vec::new(),
        notes: Vec::new(),
        dirs_made: Vec::new(),
        dirs_removed: Vec::new(),
        owned: Vec::new(),
        released: Vec::new(),
    };
    let mut touched: BTreeSet<PathBuf> = BTreeSet::new();
    let mut gone: BTreeSet<PathBuf> = BTreeSet::new();
    let owned = |rel: &str, s: &Src| Owned {
        rel: rel.to_string(),
        package: s.id.clone(),
        version: s.version.to_string(),
        hash: s.hash.clone(),
    };
    for (rel, src) in new {
        let path = root.join(rel);
        let now = fs::read(&path).ok();
        match (was(rel, &src.id), &now) {
            // ours and unchanged: bring it to the new bytes
            (Some(h), Some(cur)) if hash_bytes(cur) == h => {
                if *cur != src.bytes {
                    out.edits.push(FileEdit {
                        path,
                        before: now.clone(),
                        after: Some(src.bytes.clone()),
                    });
                }
                out.owned.push(owned(rel, src));
            }
            // ours, but the person edited it
            (Some(_), Some(_)) => out
                .notes
                .push(format!("{rel} was edited: {} left it as it is", src.id)),
            // ours, deleted by the person: not brought back
            (Some(_), None) => {}
            // new here and free
            (None, None) => {
                for a in path
                    .ancestors()
                    .skip(1)
                    .take_while(|a| *a != root && a.starts_with(root))
                {
                    if !a.exists() {
                        touched.insert(a.to_path_buf());
                    }
                }
                out.edits.push(FileEdit {
                    path,
                    before: None,
                    after: Some(src.bytes.clone()),
                });
                out.owned.push(owned(rel, src));
            }
            // new here, but the project has a file there already
            (None, Some(cur)) => {
                if *cur == src.bytes {
                    // the very same file (a project that had it before): it becomes the package's
                    out.owned.push(owned(rel, src));
                } else {
                    out.notes.push(format!(
                        "{rel} already exists in the project: {} did not replace it",
                        src.id
                    ));
                }
            }
        }
    }
    // files a package no longer has: its removal, or a newer version that dropped them
    let mut candidates: BTreeMap<&str, &str> = BTreeMap::new();
    for (rel, s) in old {
        if !new.contains_key(rel) {
            candidates.insert(rel.as_str(), s.id.as_str());
        }
    }
    for (rel, (id, _)) in &origin {
        if !new.contains_key(*rel) {
            candidates.insert(rel, id);
        }
    }
    for (rel, id) in candidates {
        let Some(h) = was(rel, id) else { continue };
        let path = root.join(rel);
        match fs::read(&path) {
            Ok(cur) if hash_bytes(&cur) == h => {
                gone.insert(path.clone());
                out.edits.push(FileEdit {
                    path,
                    before: Some(cur),
                    after: None,
                });
                out.released.push(rel.to_string());
            }
            Ok(_) => {
                out.notes
                    .push(format!("{rel} was edited: {id} kept it in the project"));
                out.released.push(rel.to_string());
            }
            Err(_) => out.released.push(rel.to_string()),
        }
    }
    // folders that the removal empties, deepest first
    let mut removed: BTreeSet<PathBuf> = BTreeSet::new();
    for f in &gone {
        for a in f
            .ancestors()
            .skip(1)
            .take_while(|a| *a != root && a.starts_with(root))
        {
            let left = fs::read_dir(a)
                .map(|rd| {
                    rd.flatten()
                        .any(|e| !gone.contains(&e.path()) && !removed.contains(&e.path()))
                })
                .unwrap_or(true);
            if left {
                break;
            }
            removed.insert(a.to_path_buf());
        }
    }
    let mut removed: Vec<PathBuf> = removed.into_iter().collect();
    removed.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    out.dirs_made = touched.into_iter().collect();
    out.dirs_removed = removed;
    out
}

/// What an installed package says it depends on (read from the cache or its linked folder).
fn installed_depends(
    project: &Project,
    reg: &Registry,
    p: &LockedPackage,
) -> BTreeMap<String, VersionReq> {
    if let Some(m) = project.packages().iter().find(|m| m.id == p.id)
        && let Some(man) = &m.manifest
    {
        return man.depends.clone();
    }
    reg.entry(&p.id, &p.version)
        .map(|e| e.depends.clone())
        .unwrap_or_default()
}

fn label_of(op: &Op, changes: &[PkgChange]) -> String {
    match op {
        Op::Install { id, .. } => {
            let v = changes
                .iter()
                .find(|c| c.id == *id)
                .and_then(|c| c.to.as_ref())
                .map(|v| format!(" {v}"))
                .unwrap_or_default();
            format!("Install {id}{v}")
        }
        Op::Link { dir } => {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("Link dev package {name}")
        }
        Op::Remove { id } => format!("Remove {id}"),
        Op::Update { id } => {
            let ups: Vec<&PkgChange> = changes
                .iter()
                .filter(|c| c.from.is_some() && c.to.is_some())
                .collect();
            match (id, ups.as_slice()) {
                (Some(id), [c]) => format!(
                    "Update {id} {} to {}",
                    c.from.as_ref().unwrap(),
                    c.to.as_ref().unwrap()
                ),
                (Some(id), _) => format!("Update {id}"),
                (None, [c]) => format!(
                    "Update {} {} to {}",
                    c.id,
                    c.from.as_ref().unwrap(),
                    c.to.as_ref().unwrap()
                ),
                (None, ups) => format!("Update {} packages", ups.len()),
            }
        }
    }
}

/// One installed package with what the registry has newer, for the Installed tab's badges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outdated {
    pub id: String,
    pub installed: Version,
    pub available: Version,
}

/// The packages an `update` would move.
pub fn outdated(project: &Project, reg: &Registry) -> Vec<Outdated> {
    match plan(project, reg, &Op::Update { id: None }) {
        Ok(p) => p
            .changes
            .iter()
            .filter_map(|c| match (&c.from, &c.to) {
                (Some(f), Some(t)) if t > f => Some(Outdated {
                    id: c.id.clone(),
                    installed: f.clone(),
                    available: t.clone(),
                }),
                _ => None,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// The module name of a package's Gobo scripts under the project's scripts root: `prism.gobo-utils`
/// is `pkg::prism_gobo_utils`.
pub fn script_module(id: &str) -> String {
    id.replace(['.', '-'], "_")
}

const LINKS_DIR: &str = "pkg";

/// Makes `<scripts root>/pkg/<module>` point at each installed package's Gobo modules, and removes
/// the ones of packages that are gone. Gobo finds modules by their path under one script root, so
/// this is what lets a project `use pkg::prism_gobo_utils::steer`. The links are generated and
/// git-ignored (`prism pkg install` makes them again on a fresh checkout). Returns the module
/// names that were linked now.
pub fn sync_script_links(project: &Project) -> Result<Vec<String>, PkgError> {
    let scripts = project.scripts_root();
    let dir = scripts.join(LINKS_DIR);
    let wanted: BTreeMap<String, PathBuf> = project
        .packages()
        .iter()
        .filter_map(|m| {
            m.scripts
                .as_ref()
                .map(|s| (script_module(&m.id), s.clone()))
        })
        .collect();
    if wanted.is_empty() && !dir.exists() {
        return Ok(Vec::new());
    }
    // our own directory: only links inside; a real folder of the user's is left alone
    if dir.exists() {
        let ours = fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .all(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
            })
            .unwrap_or(false);
        if !ours {
            return Err(PkgError::Other(format!(
                "{} is a folder of the project's own scripts: rename it so packages can be linked there",
                dir.display()
            )));
        }
    }
    let mut made = Vec::new();
    fs::create_dir_all(&dir).map_err(|e| PkgError::io(&dir, e))?;
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let keep = wanted
                .get(&name)
                .is_some_and(|t| fs::read_link(e.path()).is_ok_and(|l| l == *t));
            if !keep {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    for (name, target) in &wanted {
        let link = dir.join(name);
        if link.symlink_metadata().is_ok() {
            continue;
        }
        link_dir(target, &link)?;
        made.push(name.clone());
    }
    if wanted.is_empty() {
        let _ = fs::remove_dir(&dir);
    } else {
        ignore_links(project)?;
    }
    Ok(made)
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> Result<(), PkgError> {
    std::os::unix::fs::symlink(target, link).map_err(|e| PkgError::io(link, e))
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> Result<(), PkgError> {
    std::os::windows::fs::symlink_dir(target, link).map_err(|e| PkgError::io(link, e))
}

#[cfg(not(any(unix, windows)))]
fn link_dir(_target: &Path, link: &Path) -> Result<(), PkgError> {
    Err(PkgError::Other(format!(
        "{}: linking package scripts is not supported on this system yet",
        link.display()
    )))
}

/// `<scripts>/pkg/` in the project's `.gitignore`.
fn ignore_links(project: &Project) -> Result<(), PkgError> {
    let rel = project
        .scripts_root()
        .strip_prefix(project.root())
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let line = if rel.is_empty() {
        format!("{LINKS_DIR}/")
    } else {
        format!("{rel}/{LINKS_DIR}/")
    };
    let path = project.root().join(".gitignore");
    let text = fs::read_to_string(&path).unwrap_or_default();
    if text.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    let mut out = text;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out += &format!("# Gobo modules of installed packages (made by `prism pkg install`)\n{line}\n");
    fs::write(&path, out).map_err(|e| PkgError::io(&path, e))
}

/// Brings the cache in line with the lock: every locked package is in the cache with its hash
/// (what `prism pkg install` with no argument does on a fresh checkout). Returns what it fetched.
pub fn restore(project: &Project, reg: &Registry) -> Result<Vec<String>, PkgError> {
    let lock = Lock::load(project.root())?;
    let mut fetched = Vec::new();
    for p in &lock.packages {
        let Some(hash) = &p.hash else { continue };
        let entry = reg.entry(&p.id, &p.version).ok_or_else(|| {
            PkgError::NotFound(format!(
                "{} {} is locked but not in the registry: publish it, or install it with `--path`",
                p.id, p.version
            ))
        })?;
        if entry.hash != *hash {
            return Err(PkgError::Hash(format!(
                "{} {}: prism.lock pins {hash} but the registry has {}",
                p.id, p.version, entry.hash
            )));
        }
        if !reg.is_cached(entry) {
            reg.ensure_cached(entry)?;
            fetched.push(format!("{} {}", p.id, p.version));
        }
    }
    Ok(fetched)
}

/// The catalog edit that goes with a plan's **project files** (the copies of `[contents] assets`
/// and `project`): a file the install writes is tracked like any asset the Studio makes (so
/// `prism check` has no "not in the catalog" warning) and carries its **origin**, the package and
/// version it came from. A file it removes leaves the catalog, a changed one gets its hash, and
/// a file that stops being a package's (edited, so kept) loses its origin.
pub(crate) fn catalog_change(
    project: &crate::project::Project,
    registry: &crate::kind::KindRegistry,
    plan: &PkgPlan,
) -> Option<crate::ops::Change> {
    use crate::catalog::{CatalogEntry, Origin};
    let root = project.primary_root()?.path;
    let path = project.catalog_path();
    let before = fs::read(&path).ok();
    let mut catalog = Catalog::load_or_empty(&path).ok()?;
    let rel_of = |p: &Path| {
        p.strip_prefix(&root)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    };
    let mut removed: BTreeSet<String> = BTreeSet::new();
    for f in &plan.files {
        let Some(rel) = rel_of(&f.path) else { continue };
        let guid = catalog.by_path(&rel).map(|(g, _)| g.clone());
        match (&f.after, guid) {
            (Some(bytes), Some(g)) => {
                if let Some(e) = catalog.entry_mut(&g) {
                    e.hash = crate::scan::hash_bytes(bytes);
                }
            }
            (Some(bytes), None) => {
                if let Some(spec) = registry.classify(&rel) {
                    catalog.insert_new(CatalogEntry {
                        path: rel,
                        kind: spec.id.clone(),
                        hash: crate::scan::hash_bytes(bytes),
                        origin: None,
                    });
                }
            }
            (None, Some(g)) => {
                catalog.take(&g);
                removed.insert(rel);
            }
            (None, None) => {
                removed.insert(rel);
            }
        }
    }
    for o in &plan.vendored {
        let origin = Origin {
            package: o.package.clone(),
            version: o.version.clone(),
            source: o.hash.clone(),
        };
        match catalog.by_path(&o.rel).map(|(g, _)| g.clone()) {
            Some(g) => {
                if let Some(e) = catalog.entry_mut(&g) {
                    e.origin = Some(origin);
                }
            }
            // a file the project already had, now the package's
            None => {
                if let Some(spec) = registry.classify(&o.rel) {
                    catalog.insert_new(CatalogEntry {
                        path: o.rel.clone(),
                        kind: spec.id.clone(),
                        hash: o.hash.clone(),
                        origin: Some(origin),
                    });
                }
            }
        }
    }
    for rel in &plan.released {
        let Some(g) = catalog.by_path(rel).map(|(g, _)| g.clone()) else {
            continue;
        };
        if removed.contains(rel) || !root.join(rel).exists() {
            catalog.take(&g);
        } else if let Some(e) = catalog.entry_mut(&g) {
            e.origin = None;
        }
    }
    let text = catalog.to_ron();
    (before.as_deref() != Some(text.as_bytes())).then(|| crate::ops::Change::Write {
        path,
        before,
        after: Some(text.into_bytes()),
    })
}

/// Tracks the project files a plan wrote in the catalog (what the CLI does after `apply_files`;
/// the Studio folds the same edit into its undo step).
pub fn track_project_files(
    project: &crate::project::Project,
    registry: &crate::kind::KindRegistry,
    plan: &PkgPlan,
) -> std::io::Result<()> {
    match catalog_change(project, registry, plan) {
        Some(c) => crate::ops::run(&[c]).map_err(|e| std::io::Error::other(e.to_string())),
        None => Ok(()),
    }
}
