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
//! **A package that builds on another one's crate** (`prism_motion = { path =
//! "../../prism.motion/crate" }`) says where that crate is in the author's checkout. In the cache
//! the version is part of the path, and the version is the project's choice, so that path leads
//! nowhere. Such a package gets a manifest of its own in the generated crate ([`SHIMS_DIR`]): its
//! `Cargo.toml` with the sources where they are and its path dependencies at the installed crates.
//! Every crate is then the same one for all that use it.
//!
//! The files of the generated crate are part of every install/remove/update **plan**
//! ([`crate::pkg::install::plan`]), so the History step that undoes an install takes them back too.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::install::FileEdit;
use super::lock::PkgMount;
use super::package::{AndroidSpec, PackageManifest, PkgError};
use super::semver::Version;
use crate::project::Project;
use crate::versions::BEVY_MINOR;

/// Where the generated crate is, relative to the project.
pub const GEN_DIR: &str = ".prism/gen/prism_packages";

/// The name of the generated crate (what the game's `Cargo.toml` depends on).
pub const GEN_CRATE: &str = "prism_packages";

/// Where the manifests of packages that build on another package's crate are, relative to
/// [`GEN_DIR`]: one folder per package id.
pub const SHIMS_DIR: &str = "crates";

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
    /// The crate's `Cargo.toml`, as it is.
    pub manifest: String,
    /// Whether the crate has a `build.rs` (it runs at compile time).
    pub build_script: bool,
    /// The package ids it needs to be added after.
    pub after: Vec<String>,
    /// The Add Component category of its components (`[rust] category`).
    pub category: Option<String>,
    /// What it adds to an Android app.
    pub android: AndroidSpec,
    /// The folder of its Java classes (absolute).
    pub java: Option<PathBuf>,
}

/// A crate's `Cargo.toml`, as much as the Studio needs.
struct CrateInfo {
    name: String,
    text: String,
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
    Ok(CrateInfo { name, text, deps })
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
        manifest: info.text,
        after: man.depends.keys().cloned().collect(),
        category: man.rust.category.clone(),
        java: (man.android.java.as_deref()).map(|d| m.dir.join(d.trim_end_matches('/'))),
        android: man.android.clone(),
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
    /// Java libraries and permissions an Android export gets.
    pub android: AndroidSpec,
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
            android: p.android.clone(),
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
        let a = &self.android;
        if !a.dependencies.is_empty() {
            v.push(format!(
                "  On Android it adds the libraries {}.",
                a.dependencies.join(", ")
            ));
        }
        if !a.permissions.is_empty() {
            v.push(format!(
                "  On Android it asks for {}.",
                a.permissions.join(", ")
            ));
        }
        v
    }
}

// ---- the generated crate ------------------------------------------------------------------------

/// The dependency tables of a manifest that count for a crate that is a dependency itself:
/// `[dependencies]`, `[build-dependencies]` and those of each `[target.…]`.
fn dependency_tables(doc: &mut toml_edit::DocumentMut) -> Vec<&mut dyn toml_edit::TableLike> {
    let mut out: Vec<&mut dyn toml_edit::TableLike> = Vec::new();
    for (key, item) in doc.iter_mut() {
        let Some(t) = item.as_table_like_mut() else {
            continue;
        };
        match key.get() {
            "dependencies" | "build-dependencies" => out.push(t),
            "target" => {
                for (_, target) in t.iter_mut() {
                    let Some(target) = target.as_table_like_mut() else {
                        continue;
                    };
                    for (key, item) in target.iter_mut() {
                        if matches!(key.get(), "dependencies" | "build-dependencies")
                            && let Some(t) = item.as_table_like_mut()
                        {
                            out.push(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The crate a dependency is on: its `package`, or the name it has in the table.
fn dependency_crate(key: &str, item: &dyn toml_edit::TableLike) -> String {
    item.get("package")
        .and_then(|p| p.as_str())
        .unwrap_or(key)
        .to_string()
}

/// Whether the package's crate names another installed package's crate by path.
fn needs_shim(p: &NativePackage, packages: &[NativePackage]) -> bool {
    let Ok(mut doc) = p.manifest.parse::<toml_edit::DocumentMut>() else {
        return false;
    };
    dependency_tables(&mut doc).iter().any(|t| {
        t.iter().any(|(key, item)| {
            item.as_table_like().is_some_and(|d| {
                let name = dependency_crate(key, d);
                d.contains_key("path") && packages.iter().any(|q| q.crate_name == name)
            })
        })
    })
}

/// The manifest of a package that builds on other packages' crates: its own `Cargo.toml`, with the
/// sources where they are and every path dependency at the crate that is installed. `shims` are the
/// ids that have such a manifest themselves.
fn shim_manifest(
    p: &NativePackage,
    packages: &[NativePackage],
    shims: &BTreeSet<&str>,
) -> Option<String> {
    let mut doc: toml_edit::DocumentMut = p.manifest.parse().ok()?;
    // tests, examples and tools of the package are not the game's
    for key in [
        "workspace",
        "dev-dependencies",
        "bin",
        "example",
        "test",
        "bench",
    ] {
        doc.remove(key);
    }
    for t in dependency_tables(&mut doc) {
        for (key, item) in t.iter_mut() {
            let Some(d) = item.as_table_like_mut() else {
                continue;
            };
            let Some(path) = d.get("path").and_then(|x| x.as_str()).map(String::from) else {
                continue;
            };
            let name = dependency_crate(key.get(), d);
            let at = match packages.iter().find(|q| q.crate_name == name) {
                Some(q) if shims.contains(q.id.as_str()) => format!("../{}", q.id),
                Some(q) => q.crate_dir.to_string_lossy().into_owned(),
                None => p.crate_dir.join(path).to_string_lossy().into_owned(),
            };
            d.insert("path", toml_edit::value(at));
        }
    }
    let lib = doc
        .entry("lib")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()?;
    let source = lib
        .get("path")
        .and_then(|x| x.as_str())
        .unwrap_or("src/lib.rs")
        .to_string();
    lib.insert(
        "path",
        toml_edit::value(p.crate_dir.join(source).to_string_lossy().into_owned()),
    );
    if p.build_script {
        let build = p.crate_dir.join("build.rs").to_string_lossy().into_owned();
        doc.get_mut("package")?
            .as_table_like_mut()?
            .insert("build", toml_edit::value(build));
    }
    Some(format!(
        "# Generated by Prism Studio from {} {}: the crates it builds on, at the versions this\n\
         # project has. Do not edit.\n{doc}",
        p.id, p.version
    ))
}

/// The text of the generated crate: `(path relative to the crate, contents)`.
pub fn crate_files(packages: &[NativePackage]) -> Vec<(String, String)> {
    let shims: BTreeSet<&str> = packages
        .iter()
        .filter(|p| needs_shim(p, packages))
        .map(|p| p.id.as_str())
        .collect();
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
            if shims.contains(p.id.as_str()) {
                format!("{SHIMS_DIR}/{}", p.id)
            } else {
                p.crate_dir.to_string_lossy().into_owned()
            }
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
    let mut files = vec![
        ("Cargo.toml".to_string(), manifest),
        ("src/lib.rs".to_string(), lib),
    ];
    for p in packages.iter().filter(|p| shims.contains(p.id.as_str())) {
        if let Some(text) = shim_manifest(p, packages, &shims) {
            files.push((format!("{SHIMS_DIR}/{}/Cargo.toml", p.id), text));
        }
    }
    files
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
    let files = crate_files(packages);
    // the manifests of packages that are gone
    let mut old: Vec<PathBuf> = fs::read_dir(dir.join(SHIMS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("Cargo.toml"))
        .filter(|p| !files.iter().any(|(rel, _)| dir.join(rel) == *p))
        .collect();
    old.sort();
    for path in old {
        if let Ok(before) = fs::read(&path) {
            out.push(FileEdit {
                path,
                before: Some(before),
                after: None,
            });
        }
    }
    for (rel, text) in files {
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
            manifest: format!("[package]\nname = \"{krate}\"\n\n[dependencies]\nbevy = \"0.20\"\n"),
            build_script: false,
            after: after.iter().map(|s| s.to_string()).collect(),
            category: None,
            android: AndroidSpec::default(),
            java: None,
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

    /// `a` on `b` on `c`, each by the path it has in the author's checkout.
    fn chain() -> Vec<NativePackage> {
        let mut a = pkg("t.a", "t_a", &["t.b"]);
        a.manifest += "t_b = { path = \"../../t.b/crate\" }\nown = { path = \"own\" }\n\n\
            [dev-dependencies]\nt_x = { path = \"../../t.x/crate\" }\n\n[workspace]\n";
        let mut b = pkg("t.b", "t_b", &["t.c"]);
        b.manifest += "c = { package = \"t_c\", path = \"../../t.c/crate\" }\n";
        vec![pkg("t.c", "t_c", &[]), b, a]
    }

    #[test]
    fn a_crate_on_another_packages_crate_gets_a_manifest_with_the_installed_one() {
        let files = crate_files(&chain());
        let at = |rel: &str| {
            &files
                .iter()
                .find(|(r, _)| r == rel)
                .unwrap_or_else(|| panic!("no {rel}"))
                .1
        };
        let main = at("Cargo.toml");
        assert!(main.contains("t_a = { path = \"crates/t.a\" }"), "{main}");
        assert!(main.contains("t_b = { path = \"crates/t.b\" }"), "{main}");
        let c = "/home/x/.prism/packages/t.c/1.0.0/crate";
        assert!(
            main.contains(&format!("t_c = {{ path = {c:?} }}")),
            "{main}"
        );
        assert_eq!(files.len(), 4, "`t.c` builds on no package");

        let a: toml_edit::DocumentMut = at("crates/t.a/Cargo.toml").parse().unwrap();
        let home = "/home/x/.prism/packages/t.a/1.0.0/crate";
        assert_eq!(a["dependencies"]["t_b"]["path"].as_str(), Some("../t.b"));
        assert_eq!(
            a["dependencies"]["own"]["path"].as_str(),
            Some(format!("{home}/own").as_str())
        );
        assert_eq!(
            a["lib"]["path"].as_str(),
            Some(format!("{home}/src/lib.rs").as_str())
        );
        assert!(a.get("dev-dependencies").is_none() && a.get("workspace").is_none());
        let b: toml_edit::DocumentMut = at("crates/t.b/Cargo.toml").parse().unwrap();
        assert_eq!(b["dependencies"]["c"]["path"].as_str(), Some(c));
    }

    #[test]
    fn the_manifest_of_a_removed_package_goes() {
        let dir = std::env::temp_dir().join(format!("prism_shims_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        crate::pkg::install::apply_files(&edits(&dir, &chain())).unwrap();
        let shim = dir.join(GEN_DIR).join("crates/t.a/Cargo.toml");
        assert!(shim.is_file());
        assert!(edits(&dir, &chain()).is_empty(), "nothing to do twice");
        let left = edits(&dir, &chain()[..2]);
        assert!(left.iter().any(|f| f.path == shim && f.after.is_none()));
        crate::pkg::install::apply_files(&left).unwrap();
        assert!(!shim.exists());
        fs::remove_dir_all(&dir).unwrap();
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
