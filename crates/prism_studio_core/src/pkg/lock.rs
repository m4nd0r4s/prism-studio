//! A project's packages (K1): the `[packages]` table of `Prism.toml`, the `prism.lock` beside it,
//! and the **mounts** they make.
//!
//! ```toml
//! # Prism.toml
//! [packages]
//! "prism.ui-kit-dark" = "^1"                  # what the project asks for
//! "studio.dev-pack" = { path = "../dev-pack" } # a linked dev package: read in place, hot-reloads
//! ```
//!
//! ```toml
//! # prism.lock  (generated, committed: the exact versions and content hashes)
//! version = 1
//!
//! [[package]]
//! id = "prism.ui-kit-dark"
//! version = "1.0.0"
//! hash = "sha256:…"
//! ```
//!
//! The lock lists **every** package that is installed, dependencies included, sorted by id, and is
//! written in one fixed layout: the same installs make the same bytes. A package of the lock
//! mounts its assets as the read-only asset root `pkg://<id>/…` and its Gobo modules as
//! `pkg://<id>/scripts/…` ([`PkgMount`]).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::package::{PACKAGE_FILE, PackageManifest, PkgError};
use super::registry::home_dir;
use super::semver::{Version, VersionReq};
use crate::util::normalize;

pub const LOCK_FILE: &str = "prism.lock";
pub const LOCK_FORMAT: u32 = 1;

/// One entry of `[packages]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PackageDep {
    /// A version requirement: `"^1"`.
    Req(VersionReq),
    /// A package folder read in place: `{ path = "../dev-pack" }`.
    Link { path: String },
}

impl<'de> Deserialize<'de> for PackageDep {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<PackageDep, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Req(String),
            Link { path: String },
        }
        match Raw::deserialize(d) {
            Ok(Raw::Req(s)) => s
                .parse()
                .map(PackageDep::Req)
                .map_err(serde::de::Error::custom),
            Ok(Raw::Link { path }) => Ok(PackageDep::Link { path }),
            Err(_) => Err(serde::de::Error::custom(
                "a package is a version requirement (\"^1\") or a linked folder ({ path = \"../dev\" })",
            )),
        }
    }
}

impl PackageDep {
    /// What the Marketplace shows after the id.
    pub fn describe(&self) -> String {
        match self {
            PackageDep::Req(r) => r.to_string(),
            PackageDep::Link { path } => format!("linked: {path}"),
        }
    }
}

/// One package of the lockfile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedPackage {
    pub id: String,
    pub version: Version,
    /// The content hash; `None` for a linked dev package (its content changes under it).
    pub hash: Option<String>,
    /// The folder of a linked dev package, as written in `Prism.toml` (project-relative).
    pub path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLock {
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    package: Vec<RawLocked>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLocked {
    id: String,
    version: Version,
    #[serde(default)]
    hash: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

/// The lockfile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    /// Sorted by id.
    pub packages: Vec<LockedPackage>,
}

impl Lock {
    pub fn get(&self, id: &str) -> Option<&LockedPackage> {
        self.packages.iter().find(|p| p.id == id)
    }

    pub fn parse(file: &Path, text: &str) -> Result<Lock, PkgError> {
        let raw: RawLock = toml_edit::de::from_str(text).map_err(|e| {
            let mut err = crate::error::SourceError::new(file, e.message().to_string());
            if let Some(span) = e.span() {
                err = err.at(text, span.start);
            }
            PkgError::Source(err)
        })?;
        if raw.version.unwrap_or(1) > LOCK_FORMAT {
            return Err(PkgError::Other(format!(
                "{}: lock format {} is newer than the {LOCK_FORMAT} this version reads",
                file.display(),
                raw.version.unwrap_or(1)
            )));
        }
        let mut packages: Vec<LockedPackage> = raw
            .package
            .into_iter()
            .map(|p| LockedPackage {
                id: p.id,
                version: p.version,
                hash: p.hash,
                path: p.path,
            })
            .collect();
        packages.sort_by(|a, b| a.id.cmp(&b.id));
        for w in packages.windows(2) {
            if w[0].id == w[1].id {
                return Err(PkgError::Other(format!(
                    "{}: {} is locked twice (one version per package)",
                    file.display(),
                    w[0].id
                )));
            }
        }
        Ok(Lock { packages })
    }

    /// Reads `<root>/prism.lock`; no file is an empty lock.
    pub fn load(root: &Path) -> Result<Lock, PkgError> {
        let path = root.join(LOCK_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => Lock::parse(&path, &text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Lock::default()),
            Err(e) => Err(PkgError::io(&path, e)),
        }
    }

    /// The file's text: one fixed layout, sorted by id, so the same lock is the same bytes.
    pub fn to_text(&self) -> String {
        let mut s = String::from(
            "# Generated by `prism pkg` and Prism Studio. Commit it: it pins the exact versions and\n# content hashes of the installed packages. Edit [packages] in Prism.toml instead.\nversion = 1\n",
        );
        let mut sorted: Vec<&LockedPackage> = self.packages.iter().collect();
        sorted.sort_by(|a, b| a.id.cmp(&b.id));
        for p in sorted {
            s += &format!(
                "\n[[package]]\nid = {:?}\nversion = {:?}\n",
                p.id,
                p.version.to_string()
            );
            if let Some(h) = &p.hash {
                s += &format!("hash = {h:?}\n");
            }
            if let Some(path) = &p.path {
                s += &format!("path = {path:?}\n");
            }
        }
        s
    }
}

/// What a locked package mounts in a project.
#[derive(Clone, Debug)]
pub struct PkgMount {
    pub id: String,
    pub version: Version,
    /// The package folder: the cache entry, or the linked folder.
    pub dir: PathBuf,
    /// A linked dev package.
    pub linked: bool,
    /// The content hash the lock pins (`None` for a linked one).
    pub hash: Option<String>,
    /// The assets folder (mounted at `pkg://<id>/`).
    pub assets: Option<PathBuf>,
    /// The Gobo modules folder (mounted at `pkg://<id>/scripts/`).
    pub scripts: Option<PathBuf>,
    /// What the package's own `package.toml` says, if it reads.
    pub manifest: Option<PackageManifest>,
    /// Why the mount is empty: the package is not on this machine, or its manifest does not read.
    pub problem: Option<String>,
}

impl PkgMount {
    /// The asset path prefix of the assets: `pkg://<id>`.
    pub fn prefix(&self) -> String {
        format!("pkg://{}", self.id)
    }

    /// The prefix of the scripts: `pkg://<id>/scripts`.
    pub fn scripts_prefix(&self) -> String {
        format!("pkg://{}/scripts", self.id)
    }

    /// `pkg://<id>/…` → the file on disk, if the asset path is in this package.
    pub fn resolve(&self, asset_path: &str) -> Option<PathBuf> {
        let rest = asset_path
            .strip_prefix(&self.scripts_prefix())
            .and_then(|r| r.strip_prefix('/'))
            .map(|r| (self.scripts.as_ref(), r))
            .or_else(|| {
                asset_path
                    .strip_prefix(&self.prefix())
                    .and_then(|r| r.strip_prefix('/'))
                    .map(|r| (self.assets.as_ref(), r))
            })?;
        rest.0.map(|d| d.join(rest.1))
    }
}

/// Builds the mounts of a lock: where each package is on disk. `home` is the registry's home (the
/// cache is under it); a linked package's path is relative to `root`.
pub fn mounts(root: &Path, home: Option<&Path>, lock: &Lock) -> Vec<PkgMount> {
    let home = home.map(Path::to_path_buf).or_else(home_dir);
    lock.packages
        .iter()
        .map(|p| {
            let (dir, linked) = match (&p.path, &home) {
                (Some(rel), _) => (normalize(&root.join(rel)), true),
                (None, Some(h)) => (
                    h.join("packages").join(&p.id).join(p.version.to_string()),
                    false,
                ),
                (None, None) => (PathBuf::new(), false),
            };
            let mut m = PkgMount {
                id: p.id.clone(),
                version: p.version.clone(),
                dir: dir.clone(),
                linked,
                hash: p.hash.clone(),
                assets: None,
                scripts: None,
                manifest: None,
                problem: None,
            };
            let file = dir.join(PACKAGE_FILE);
            match fs::read_to_string(&file) {
                Ok(text) => match PackageManifest::parse(&file, &text) {
                    Ok(man) => {
                        m.assets = man
                            .contents
                            .assets
                            .as_ref()
                            .map(|a| dir.join(a.trim_end_matches('/')))
                            .filter(|d| d.is_dir());
                        m.scripts = man
                            .contents
                            .scripts
                            .as_ref()
                            .map(|a| dir.join(a.trim_end_matches('/')))
                            .filter(|d| d.is_dir());
                        m.manifest = Some(man);
                    }
                    Err(e) => m.problem = Some(e.to_string()),
                },
                Err(_) => {
                    m.problem = Some(if linked {
                        format!(
                            "the linked package folder {} is missing or has no {PACKAGE_FILE}",
                            dir.display()
                        )
                    } else {
                        format!(
                            "{} {} is not installed on this machine: run `prism pkg install`",
                            p.id, p.version
                        )
                    });
                }
            }
            m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lp(id: &str, v: &str, hash: Option<&str>, path: Option<&str>) -> LockedPackage {
        LockedPackage {
            id: id.into(),
            version: v.parse().unwrap(),
            hash: hash.map(String::from),
            path: path.map(String::from),
        }
    }

    #[test]
    fn the_lock_round_trips_in_one_fixed_layout() {
        let lock = Lock {
            packages: vec![
                lp("b.two", "1.0.0", Some("sha256:bb"), None),
                lp("a.one", "0.2.0", None, Some("../dev")),
            ],
        };
        let text = lock.to_text();
        let back = Lock::parse(Path::new("prism.lock"), &text).unwrap();
        // sorted by id, whatever the order it was built in
        assert_eq!(back.packages[0].id, "a.one");
        assert_eq!(back.to_text(), text, "text -> lock -> text is the identity");
        let rev = Lock {
            packages: lock.packages.iter().rev().cloned().collect(),
        };
        assert_eq!(
            rev.to_text(),
            text,
            "the order of the installs does not matter"
        );
        assert!(text.contains("hash = \"sha256:bb\"") && text.contains("path = \"../dev\""));
    }

    #[test]
    fn a_lock_with_a_package_twice_or_a_newer_format_is_refused() {
        let twice = "version = 1\n[[package]]\nid = \"a.b\"\nversion = \"1.0.0\"\n[[package]]\nid = \"a.b\"\nversion = \"1.1.0\"\n";
        let e = Lock::parse(Path::new("prism.lock"), twice)
            .unwrap_err()
            .to_string();
        assert!(e.contains("locked twice"), "{e}");
        let e = Lock::parse(Path::new("prism.lock"), "version = 9\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("newer"), "{e}");
        let e = Lock::parse(
            Path::new("prism.lock"),
            "[[package]]\nid = \"a.b\"\nversion = \"1.0\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("prism.lock") && e.contains("version"), "{e}");
    }

    #[test]
    fn dependencies_in_prism_toml_are_a_requirement_or_a_link() {
        #[derive(Deserialize)]
        struct T {
            packages: std::collections::BTreeMap<String, PackageDep>,
        }
        let t: T = toml_edit::de::from_str(
            "[packages]\n\"a.b\" = \"^1\"\n\"c.d\" = { path = \"../x\" }\n",
        )
        .unwrap();
        assert!(matches!(&t.packages["a.b"], PackageDep::Req(r) if r.as_str() == "^1"));
        assert!(matches!(&t.packages["c.d"], PackageDep::Link { path } if path == "../x"));
        assert!(toml_edit::de::from_str::<T>("[packages]\n\"a.b\" = \"zzz\"\n").is_err());
    }

    #[test]
    fn a_mount_finds_its_folders_or_says_why_not() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let dir = home.join("packages/a.one/1.0.0");
        fs::create_dir_all(dir.join("assets/m")).unwrap();
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::write(
            dir.join(PACKAGE_FILE),
            "[package]\nid = \"a.one\"\nversion = \"1.0.0\"\nkinds = [\"asset-pack\", \"script-library\"]\n[contents]\nassets = \"assets/\"\nscripts = \"scripts/\"\n",
        )
        .unwrap();
        let lock = Lock {
            packages: vec![
                lp("a.one", "1.0.0", Some("sha256:x"), None),
                lp("z.gone", "1.0.0", Some("sha256:y"), None),
            ],
        };
        let ms = mounts(t.path(), Some(&home), &lock);
        assert_eq!(ms[0].assets.as_deref(), Some(dir.join("assets").as_path()));
        assert_eq!(
            ms[0].resolve("pkg://a.one/m/x.png"),
            Some(dir.join("assets/m/x.png"))
        );
        assert_eq!(
            ms[0].resolve("pkg://a.one/scripts/ai/steer.gobo"),
            Some(dir.join("scripts/ai/steer.gobo"))
        );
        assert_eq!(ms[0].resolve("pkg://other/x"), None);
        assert!(ms[0].problem.is_none());
        let why = ms[1].problem.as_deref().unwrap();
        assert!(
            why.contains("not installed") && why.contains("prism pkg install"),
            "{why}"
        );
    }
}
