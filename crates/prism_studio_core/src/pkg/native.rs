//! Runtime packages (K3): the Rust a package ships, and the generated `prism_packages` crate that
//! plugs it into the game.
//!
//! A package of kind `runtime` has `[contents] rust = "crate/"`: a Cargo crate that exports a
//! Bevy plugin (default type name `PrismPackagePlugin`, or `[rust] plugin = "…"`). The project
//! never lists those crates itself. Instead the Studio and the CLI generate **one** crate,
//! `.prism/gen/prism_packages/`, that depends on each installed package's `crate/` by path (into
//! the cache, or into the linked folder) and exposes a single plugin:
//!
//! ```rust,ignore
//! // Cargo.toml: prism_packages = { path = ".prism/gen/prism_packages" }
//! app.add_plugins(prism_packages::PrismPackagesPlugin);   // once, after the Gobo plugins
//! ```
//!
//! **Why `.prism/gen/` and not a committed folder.** The crate's `Cargo.toml` holds the absolute
//! path of the package cache (`~/.prism/packages/<id>/<version>/crate`), which differs per machine,
//! so it is generated, git-ignored, and made again by `prism pkg install` on a fresh checkout. What
//! is committed is what pins it: `[packages]` in `Prism.toml` and `prism.lock` (version and a
//! content hash that covers the Rust sources, so a changed crate is refused).
//!
//! The files of the generated crate are part of every install/remove/update **plan**
//! ([`crate::pkg::install::plan`]), so the History step that undoes an install takes them back too.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::install::FileEdit;
use super::lock::PkgMount;
use super::package::{PackageManifest, PkgError};
use super::semver::Version;
use crate::project::Project;
use crate::versions::BEVY_MINOR;

/// Where the generated crate is, relative to the project.
pub const GEN_DIR: &str = ".prism/gen/prism_packages";

/// The name of the generated crate (what the game's `Cargo.toml` depends on).
pub const GEN_CRATE: &str = "prism_packages";

/// One dependency a package's crate declares, for the install confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrateDep {
    pub name: String,
    /// `0.20`, `path ../x`, `git …`, or `workspace`.
    pub spec: String,
}

impl CrateDep {
    pub fn describe(&self) -> String {
        format!("{} {}", self.name, self.spec)
    }
}

/// A runtime package as the generated crate sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePackage {
    pub id: String,
    pub version: Version,
    /// A linked dev package.
    pub linked: bool,
    /// The folder of the crate (absolute).
    pub crate_dir: PathBuf,
    /// The crate's name (`prism_tween_extras`), from its `Cargo.toml`.
    pub crate_name: String,
    /// The plugin type the crate exports.
    pub plugin: String,
    /// What the crate depends on.
    pub deps: Vec<CrateDep>,
    /// Whether the crate has a `build.rs` (it runs at compile time).
    pub build_script: bool,
    /// The package ids it needs to be added after.
    pub after: Vec<String>,
    /// The Add Component category of its components (`[rust] category`).
    pub category: Option<String>,
}

/// A crate's `Cargo.toml`, as much as the Studio needs.
struct CrateInfo {
    name: String,
    deps: Vec<CrateDep>,
}

fn read_crate(dir: &Path) -> Result<CrateInfo, PkgError> {
    let file = dir.join("Cargo.toml");
    let text = fs::read_to_string(&file).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            PkgError::Other(format!(
                "{}: the crate has no Cargo.toml (`[contents] rust` names a Cargo crate)",
                dir.display()
            ))
        } else {
            PkgError::io(&file, e)
        }
    })?;
    let doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e| PkgError::Other(format!("{}: {e}", file.display())))?;
    let name = doc
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .ok_or_else(|| PkgError::Other(format!("{}: no [package] name", file.display())))?
        .to_string();
    let mut deps = Vec::new();
    if let Some(t) = doc.get("dependencies").and_then(|d| d.as_table_like()) {
        for (k, v) in t.iter() {
            let spec = if let Some(s) = v.as_str() {
                s.to_string()
            } else if let Some(t) = v.as_table_like() {
                let get = |key: &str| t.get(key).and_then(|x| x.as_str()).map(String::from);
                get("version")
                    .or_else(|| get("path").map(|p| format!("path {p}")))
                    .or_else(|| get("git").map(|g| format!("git {g}")))
                    .unwrap_or_else(|| "workspace".into())
            } else {
                "?".into()
            };
            deps.push(CrateDep {
                name: k.to_string(),
                spec,
            });
        }
    }
    Ok(CrateInfo { name, deps })
}

/// The runtime packages among `mounts`, with their crates read, in the order their plugins are
/// added (a package after what it `depends` on, otherwise by id). Errors name the package.
pub fn native_packages(mounts: &[PkgMount]) -> Result<Vec<NativePackage>, PkgError> {
    let mut found: Vec<NativePackage> = Vec::new();
    for m in mounts {
        let Some(man) = &m.manifest else { continue };
        if !man.is_native() {
            continue;
        }
        found.push(native_of(m, man)?);
    }
    let mut seen_crates: BTreeMap<&str, &str> = BTreeMap::new();
    for p in &found {
        if let Some(other) = seen_crates.insert(&p.crate_name, &p.id) {
            return Err(PkgError::Resolve(format!(
                "{} and {other} both ship a crate called `{}`: Cargo cannot build two",
                p.id, p.crate_name
            )));
        }
    }
    Ok(order(found))
}

fn native_of(m: &PkgMount, man: &PackageManifest) -> Result<NativePackage, PkgError> {
    let rel = man.contents.rust.as_deref().unwrap_or("crate/");
    let crate_dir = m.dir.join(rel.trim_end_matches('/'));
    let info = read_crate(&crate_dir).map_err(|e| PkgError::Other(format!("{}: {e}", man.id)))?;
    Ok(NativePackage {
        id: man.id.clone(),
        version: man.version.clone(),
        linked: m.linked,
        build_script: crate_dir.join("build.rs").is_file(),
        crate_dir,
        crate_name: info.name,
        plugin: man.rust.plugin_name().to_string(),
        deps: info.deps,
        after: man.depends.keys().cloned().collect(),
        category: man.rust.category.clone(),
    })
}

/// Dependencies first, then by id: a stable order.
fn order(mut all: Vec<NativePackage>) -> Vec<NativePackage> {
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let ids: BTreeSet<String> = all.iter().map(|p| p.id.clone()).collect();
    let mut out: Vec<NativePackage> = Vec::new();
    let mut done: BTreeSet<String> = BTreeSet::new();
    while !all.is_empty() {
        let at = all
            .iter()
            .position(|p| p.after.iter().all(|d| !ids.contains(d) || done.contains(d)))
            // a cycle cannot happen (the resolver refuses it); keep the order if it does
            .unwrap_or(0);
        let p = all.remove(at);
        done.insert(p.id.clone());
        out.push(p);
    }
    out
}

/// What the install confirmation says about one runtime package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeNotice {
    pub id: String,
    pub version: Version,
    pub crate_name: String,
    pub deps: Vec<CrateDep>,
    pub build_script: bool,
    pub linked: bool,
}

impl NativeNotice {
    pub fn of(p: &NativePackage) -> NativeNotice {
        NativeNotice {
            id: p.id.clone(),
            version: p.version.clone(),
            crate_name: p.crate_name.clone(),
            deps: p.deps.clone(),
            build_script: p.build_script,
            linked: p.linked,
        }
    }

    /// The text of the confirmation, one line per fact.
    pub fn lines(&self) -> Vec<String> {
        let mut v = vec![format!(
            "{} {} runs native code in your game: the Rust crate `{}` is compiled into it.",
            self.id, self.version, self.crate_name
        )];
        if self.deps.is_empty() {
            v.push("  Its crate has no dependencies of its own.".into());
        } else {
            v.push(format!(
                "  Its crate depends on: {}.",
                self.deps
                    .iter()
                    .map(CrateDep::describe)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if self.build_script {
            v.push(
                "  It has a build script (build.rs): that runs on this machine when the game is built."
                    .into(),
            );
        }
        v
    }
}

// ---- the generated crate ------------------------------------------------------------------------

/// The text of the generated crate: `(path relative to the crate, contents)`.
pub fn crate_files(packages: &[NativePackage]) -> Vec<(&'static str, String)> {
    let mut manifest = String::from(
        "# Generated by Prism Studio (`prism pkg install`) from prism.lock. Do not edit: it is made\n\
         # again by every install, remove and update, and it is git-ignored.\n\
         [package]\n\
         name = \"prism_packages\"\n\
         version = \"0.0.0\"\n\
         edition = \"2024\"\n\
         publish = false\n\n\
         [dependencies]\n",
    );
    manifest += &format!("bevy = {{ version = \"{BEVY_MINOR}\", default-features = false }}\n");
    for p in packages {
        manifest += &format!(
            "{} = {{ path = {:?} }}\n",
            p.crate_name,
            p.crate_dir.to_string_lossy()
        );
    }
    let mut lib = String::from(
        "//! Generated by Prism Studio from `prism.lock`: the plugin of every installed runtime\n\
         //! package. Do not edit.\n\
         use bevy::app::{App, Plugin};\n\n\
         /// Adds the plugin of every installed runtime package. Add it once, after the plugins\n\
         /// the packages build on (`GoboPlugin`, `PrismPlugins`).\n\
         #[derive(Default)]\n\
         pub struct PrismPackagesPlugin;\n\n\
         impl Plugin for PrismPackagesPlugin {\n",
    );
    if packages.is_empty() {
        lib += "    fn build(&self, _app: &mut App) {}\n";
    } else {
        lib += "    fn build(&self, app: &mut App) {\n";
        for p in packages {
            lib += &format!(
                "        app.add_plugins({}::{}::default());\n",
                p.crate_name, p.plugin
            );
        }
        lib += "    }\n";
    }
    lib += "}\n\n/// The installed runtime packages: id and version, in the order they are added.\npub const PACKAGES: &[(&str, &str)] = &[";
    for p in packages {
        lib += &format!("\n    ({:?}, {:?}),", p.id, p.version.to_string());
    }
    if !packages.is_empty() {
        lib += "\n";
    }
    lib += "];\n";
    vec![("Cargo.toml", manifest), ("src/lib.rs", lib)]
}

/// The edits that bring the generated crate in line with `packages`. The crate is written when
/// there are runtime packages or when it exists already (so removing the last one empties it
/// instead of leaving a stale list).
pub fn edits(project_root: &Path, packages: &[NativePackage]) -> Vec<FileEdit> {
    let dir = project_root.join(GEN_DIR);
    if packages.is_empty() && !dir.join("Cargo.toml").exists() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (rel, text) in crate_files(packages) {
        let path = dir.join(rel);
        let before = fs::read(&path).ok();
        if before.as_deref() != Some(text.as_bytes()) {
            out.push(FileEdit {
                path,
                before,
                after: Some(text.into_bytes()),
            });
        }
    }
    if !out.is_empty() {
        out.extend(gitignore_edit(project_root));
    }
    out
}

/// Writes the generated crate now (what `prism pkg install` with no argument and a project that
/// is opened do): the mounts of the lock as the project has them. Returns whether it wrote.
pub fn sync(project: &Project) -> Result<bool, PkgError> {
    let packages = native_packages(project.packages())?;
    let edits = edits(project.root(), &packages);
    if edits.is_empty() {
        return Ok(false);
    }
    super::install::apply_files(&edits)?;
    Ok(true)
}

/// `.prism/gen/` in the project's `.gitignore` (the edit, when the line is not there yet).
fn gitignore_edit(root: &Path) -> Option<FileEdit> {
    let line = ".prism/gen/";
    let path = root.join(".gitignore");
    let before = fs::read(&path).ok();
    let text = before
        .as_deref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    if text.lines().any(|l| l.trim() == line) {
        return None;
    }
    let mut out = text;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out += "# The crate that plugs installed runtime packages in (made by `prism pkg install`)\n.prism/gen/\n";
    Some(FileEdit {
        path,
        before,
        after: Some(out.into_bytes()),
    })
}

/// What a project's own files must say for the game to use the generated crate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wiring {
    /// `Cargo.toml` depends on `prism_packages`.
    pub dependency: bool,
    /// Some `.rs` file under `src/` mentions `PrismPackagesPlugin`.
    pub plugin_added: bool,
}

impl Wiring {
    pub fn complete(&self) -> bool {
        self.dependency && self.plugin_added
    }
}

/// Whether the game opted in (one dependency and one `add_plugins`).
pub fn wiring(root: &Path) -> Wiring {
    let dependency = fs::read_to_string(root.join("Cargo.toml"))
        .map(|t| {
            t.parse::<toml_edit::DocumentMut>().is_ok_and(|d| {
                d.get("dependencies")
                    .and_then(|x| x.as_table_like())
                    .is_some_and(|t| t.contains_key(GEN_CRATE))
            })
        })
        .unwrap_or(false);
    let mut plugin_added = false;
    let mut stack = vec![root.join("src")];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs")
                && fs::read_to_string(&p).is_ok_and(|t| t.contains("PrismPackagesPlugin"))
            {
                plugin_added = true;
            }
        }
    }
    Wiring {
        dependency,
        plugin_added,
    }
}

/// What to tell the user to add, when the game has not opted in.
pub fn wiring_hint() -> String {
    format!(
        "To use runtime packages the game opts in once:\n  Cargo.toml   [dependencies]  {GEN_CRATE} = {{ path = \"{GEN_DIR}\" }}\n  main.rs      app.add_plugins({GEN_CRATE}::PrismPackagesPlugin);   // after the Gobo plugins\n  (the packages' crates name bevy_gobo and gobo by version: Cargo.toml needs `[patch.crates-io]`\n  lines that point them at your copy, see docs/runtime-packages.md)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(id: &str, krate: &str, after: &[&str]) -> NativePackage {
        NativePackage {
            id: id.into(),
            version: "1.0.0".parse().unwrap(),
            linked: false,
            crate_dir: PathBuf::from(format!("/home/x/.prism/packages/{id}/1.0.0/crate")),
            crate_name: krate.into(),
            plugin: "PrismPackagePlugin".into(),
            deps: vec![CrateDep {
                name: "bevy".into(),
                spec: "0.20".into(),
            }],
            build_script: false,
            after: after.iter().map(|s| s.to_string()).collect(),
            category: None,
        }
    }

    #[test]
    fn dependencies_are_added_first_then_by_id() {
        let o = order(vec![
            pkg("a.late", "a_late", &["z.base"]),
            pkg("z.base", "z_base", &[]),
            pkg("b.other", "b_other", &[]),
        ]);
        let ids: Vec<&str> = o.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["b.other", "z.base", "a.late"]);
    }

    #[test]
    fn the_generated_crate_is_stable_and_lists_every_plugin() {
        let a = crate_files(&[pkg("a.one", "a_one", &[]), pkg("b.two", "b_two", &[])]);
        let b = crate_files(&[pkg("a.one", "a_one", &[]), pkg("b.two", "b_two", &[])]);
        assert_eq!(a, b);
        let lib = &a[1].1;
        assert!(lib.contains("app.add_plugins(a_one::PrismPackagePlugin::default());"));
        assert!(lib.contains("app.add_plugins(b_two::PrismPackagePlugin::default());"));
        assert!(lib.contains("(\"a.one\", \"1.0.0\")"));
        assert!(
            a[0].1
                .contains("a_one = { path = \"/home/x/.prism/packages/a.one/1.0.0/crate\" }")
        );
        let empty = crate_files(&[]);
        assert!(empty[1].1.contains("fn build(&self, _app: &mut App) {}"));
    }

    #[test]
    fn the_notice_names_the_crate_and_its_dependencies() {
        let mut p = pkg("a.one", "a_one", &[]);
        p.build_script = true;
        let lines = NativeNotice::of(&p).lines().join("\n");
        assert!(lines.contains("runs native code in your game"));
        assert!(lines.contains("bevy 0.20"));
        assert!(lines.contains("build.rs"));
    }
}
