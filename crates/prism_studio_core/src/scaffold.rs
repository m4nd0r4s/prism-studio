//! `prism new`: write a minimal project (proposal §1.2). It writes files and runs nothing: no
//! `cargo`, no `git`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::catalog::{Catalog, CatalogEntry};
use crate::engine;
use crate::error::{Error, Result};
use crate::manifest::{MANIFEST_FILE, ManifestDoc};
use crate::project::Project;
use crate::scan::hash_bytes;
use crate::versions;

#[derive(Clone, Debug)]
pub struct NewProject {
    /// The Cargo package name and `project.name`.
    pub name: String,
    /// A local checkout of `bevy_prism` to depend on by path. Without it the generated
    /// `Cargo.toml` names the repository at the commit this Studio was made with (see
    /// [`crate::engine`]).
    pub prism_path: Option<PathBuf>,
    /// A local checkout of Gobo (the folder with `bevy/bevy_gobo` and `crates/gobo`): the
    /// generated `Cargo.toml` points `[patch.crates-io]` at it, which runtime packages need
    /// (they name `bevy_gobo` and `gobo` by version; docs/runtime-packages.md).
    pub gobo_path: Option<PathBuf>,
    /// Also write an empty main scene and name it as `project.startup_scene`. Off by default (the
    /// library's tests want an empty project); `prism new` and the Studio's New project turn it on.
    pub main_scene: bool,
}

impl NewProject {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            prism_path: None,
            gobo_path: None,
            main_scene: false,
        }
    }

    /// With the main scene (see [`NewProject::main_scene`]).
    pub fn with_main_scene(mut self) -> Self {
        self.main_scene = true;
        self
    }
}

pub struct Created {
    pub project: Project,
    /// What was written, relative to the project root.
    pub files: Vec<String>,
}

/// A Cargo-compatible package name: ASCII letters, digits, `-` and `_`, not starting with a digit
/// or `-`.
pub fn validate_name(name: &str) -> Result<()> {
    let bad = |reason| {
        Err(Error::InvalidName {
            name: name.to_string(),
            reason,
        })
    };
    let Some(first) = name.chars().next() else {
        return bad("it is empty");
    };
    if name.len() > 64 {
        return bad("it is longer than 64 characters");
    }
    if first.is_ascii_digit() || first == '-' {
        return bad("it must start with a letter or `_`");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return bad("use only ASCII letters, digits, `-` and `_`");
    }
    Ok(())
}

/// A valid package name from a directory name (`My Game` → `my_game`).
pub fn name_from_dir(dir: &Path) -> String {
    let raw = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut name: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if name
        .chars()
        .next()
        .is_none_or(|c| c.is_ascii_digit() || c == '-')
    {
        name.insert(0, '_');
    }
    name
}

/// The scene `prism new` writes and names as `project.startup_scene` (the project's main scene).
pub const MAIN_SCENE: &str = "scenes/levels/main.scene.ron";

fn manifest_text(name: &str, main_scene: bool) -> String {
    let startup = if main_scene {
        format!("startup_scene = \"{MAIN_SCENE}\"")
    } else {
        format!("# startup_scene = \"{MAIN_SCENE}\"")
    };
    format!(
        r#"# Prism.toml: the Prism Studio manifest (see docs/project.md). Hand-editable; the Studio
# edits it in place and keeps your comments.
format = 1

[project]
name = "{name}"
prism = "{prism}"
bevy = "{bevy}"
{startup}

[assets]
roots = ["assets"]
ignore = ["**/*.psd", "**/.DS_Store"]

[scripts]
root = "assets/scripts"

[studio]
edit_world = "stock"
play = "process"
extensions = ["extensions"]
"#,
        prism = versions::PRISM_MINOR,
        bevy = versions::BEVY_MINOR,
    )
}

fn cargo_text(new: &NewProject) -> String {
    let (prism, prism_patch) = match &new.prism_path {
        Some(path) => {
            let dep = format!(
                "path = {}",
                engine::path_value(&versions::bevy_prism_crate(path))
            );
            (dep.clone(), dep)
        }
        None => (engine::PRISM.dep(), engine::PRISM.dep()),
    };
    let prism_dep = format!("bevy_prism = {{ {prism} }}");
    let patch = match &new.gobo_path {
        Some(g) => format!(
            "\n# Runtime packages name `bevy_gobo`, `gobo` and `bevy_prism` by version; they are this copy.\n[patch.crates-io]\nbevy_prism = {{ {prism_patch} }}\nbevy_gobo = {{ path = {} }}\ngobo = {{ path = {} }}\n",
            engine::path_value(&g.join("bevy/bevy_gobo")),
            engine::path_value(&g.join("crates/gobo")),
        ),
        None => format!(
            "\n{}",
            engine::patches().replace(
                &format!("bevy_prism = {{ {} }}", engine::PRISM.dep()),
                &format!("bevy_prism = {{ {prism_patch} }}"),
            )
        ),
    };
    format!(
        r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2024"

[dependencies]
bevy = {{ version = "{bevy}", {bevy_features} }}
{prism_dep}
# The runtime packages of prism.lock, plugged in (made by Prism Studio, git-ignored; docs/runtime-packages.md)
prism_packages = {{ path = "{gen_dir}" }}
{patch}"#,
        name = new.name,
        bevy = versions::BEVY_DEPENDENCY,
        bevy_features = versions::BEVY_FEATURES,
        gen_dir = crate::pkg::native::GEN_DIR,
    )
}

const MAIN_RS: &str = r#"use std::path::PathBuf;

use bevy::prelude::*;
use bevy_prism::PrismPlugins;
use prism_packages::PrismPackagesPlugin;

/// Where the game's files are: `Resources/` of a macOS `.app` (Prism Studio's export puts `assets/`
/// there), or the folder of the executable when it holds `assets/`; otherwise the project (`cargo run`).
fn project_root() -> PathBuf {
    // a web build: the page's folder serves `assets/`
    if cfg!(target_arch = "wasm32") {
        return PathBuf::new();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundle = dir.parent().map(|contents| contents.join("Resources"));
        for candidate in bundle.into_iter().chain([dir.to_path_buf()]) {
            if candidate.join("assets").is_dir() {
                return candidate;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// (`bevy_main` is how an Android app starts it)
#[bevy_main]
fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(AssetPlugin {
                file_path: project_root().join("assets").to_string_lossy().into_owned(),
                // the web has no `.meta` files: asking for each one is a 404
                meta_check: if cfg!(target_arch = "wasm32") {
                    bevy::asset::AssetMetaCheck::Never
                } else {
                    bevy::asset::AssetMetaCheck::Always
                },
                ..default()
            }),
            PrismPlugins,
            PrismPackagesPlugin,
        ))
        .run();
}
"#;

/// Create the project in `dir` (created if missing). Nothing that exists is overwritten: if any
/// file to write is already there the call fails before writing anything. An existing
/// `.gitignore` only gets the missing lines.
pub fn create_project(dir: &Path, new: &NewProject) -> Result<Created> {
    validate_name(&new.name)?;
    let mut catalog = Catalog::default();
    let mut files: Vec<(String, String)> = Vec::new();
    if new.main_scene {
        let scene = prism_scene::format::template(prism_scene::Role::Level, "main");
        catalog.insert_new(CatalogEntry {
            path: MAIN_SCENE.to_string(),
            kind: crate::kind::kinds::SCENE,
            hash: hash_bytes(scene.as_bytes()),
            origin: None,
        });
        files.push((format!("assets/{MAIN_SCENE}"), scene));
    }
    let mut all = vec![
        (
            MANIFEST_FILE.to_string(),
            manifest_text(&new.name, new.main_scene),
        ),
        ("Cargo.toml".to_string(), cargo_text(new)),
        ("src/main.rs".to_string(), MAIN_RS.to_string()),
        ("assets/catalog.ron".to_string(), catalog.to_ron()),
    ];
    all.append(&mut files);
    // the crate that plugs the installed runtime packages in: empty until one is installed
    for (rel, text) in crate::pkg::native::crate_files(&[]) {
        all.push((format!("{}/{rel}", crate::pkg::native::GEN_DIR), text));
    }
    let files = all;
    for (rel, _) in &files {
        let path = dir.join(rel);
        if path.exists() {
            return Err(Error::AlreadyExists(path));
        }
    }
    fs::create_dir_all(dir.join("assets")).map_err(|e| Error::io(dir, e))?;
    fs::create_dir_all(dir.join("src")).map_err(|e| Error::io(dir, e))?;
    let gen_src = dir.join(crate::pkg::native::GEN_DIR).join("src");
    fs::create_dir_all(&gen_src).map_err(|e| Error::io(&gen_src, e))?;
    if new.main_scene {
        let levels = dir.join("assets/scenes/levels");
        fs::create_dir_all(&levels).map_err(|e| Error::io(&levels, e))?;
    }
    let mut written = Vec::new();
    for (rel, text) in &files {
        let path = dir.join(rel);
        fs::write(&path, text).map_err(|e| Error::io(&path, e))?;
        written.push(rel.clone());
    }
    let root = fs::canonicalize(dir).map_err(|e| Error::io(dir, e))?;
    let doc = ManifestDoc::load(root.join(MANIFEST_FILE))?;
    let project = Project::from_parts(root, doc);
    if !project.ensure_gitignore()?.is_empty() {
        written.push(".gitignore".to_string());
    }
    Ok(Created {
        project,
        files: written,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_minimal_project_that_opens() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("halflight");
        let created = create_project(&root, &NewProject::new("halflight")).unwrap();
        assert_eq!(
            created.files,
            [
                "Prism.toml",
                "Cargo.toml",
                "src/main.rs",
                "assets/catalog.ron",
                ".prism/gen/prism_packages/Cargo.toml",
                ".prism/gen/prism_packages/src/lib.rs",
                ".gitignore"
            ]
        );
        let project = Project::open(&root).unwrap();
        assert_eq!(project.manifest().project.name, "halflight");
        assert_eq!(project.manifest().format, Some(1));
        assert!(project.compatibility().is_ok());
        assert!(project.manifest_doc().unknown_keys().is_empty());
        let cargo = fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("bevy = { version = \"0.20.1\", default-features = false"),
            "{cargo}"
        );
        let doc = cargo.parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(
            doc["dependencies"]["bevy_prism"]["rev"].as_str(),
            Some(engine::PRISM.rev),
            "it builds on another computer: {cargo}"
        );
        assert!(!cargo.contains("path = \"/"), "{cargo}");
        assert!(
            cargo.contains("prism_packages = { path = \".prism/gen/prism_packages\" }"),
            "{cargo}"
        );
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        assert!(main.contains("PrismPackagesPlugin"), "{main}");
        assert!(root.join(".prism/gen/prism_packages/src/lib.rs").is_file());
        assert!(root.join("assets").is_dir());
        assert!(
            Catalog::load(&project.catalog_path()).unwrap().is_empty(),
            "an empty catalog"
        );
        let ignore = fs::read_to_string(root.join(".gitignore")).unwrap();
        assert!(ignore.contains(".prism/") && ignore.contains("target/"));
    }

    #[test]
    fn the_main_scene_is_written_tracked_and_named() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("g");
        let created = create_project(&root, &NewProject::new("g").with_main_scene()).unwrap();
        assert!(created.files.contains(&format!("assets/{MAIN_SCENE}")));
        let project = Project::open(&root).unwrap();
        assert_eq!(
            project.manifest().project.startup_scene.as_deref(),
            Some(MAIN_SCENE)
        );
        assert!(root.join("assets").join(MAIN_SCENE).is_file());
        assert_eq!(Catalog::load(&project.catalog_path()).unwrap().len(), 1);
    }

    #[test]
    fn a_path_dependency_for_bevy_prism() {
        let dir = tempfile::tempdir().unwrap();
        let mut new = NewProject::new("g");
        new.prism_path = Some(PathBuf::from("/opt/prism/crates/bevy_prism"));
        create_project(dir.path(), &new).unwrap();
        let cargo = fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("bevy_prism = { path = \"/opt/prism/crates/bevy_prism\" }"),
            "{cargo}"
        );
        // the generated Cargo.toml is valid TOML
        cargo.parse::<toml_edit::DocumentMut>().unwrap();
    }

    #[test]
    fn the_prism_workspace_resolves_to_its_bevy_prism_crate_and_bevy_has_no_default_features() {
        // `--prism-path ../prism` names the workspace (a virtual manifest): cargo needs the crate
        let ws = tempfile::tempdir().unwrap();
        let krate = ws.path().join("crates/bevy_prism");
        fs::create_dir_all(&krate).unwrap();
        fs::write(
            krate.join("Cargo.toml"),
            "[package]\nname = \"bevy_prism\"\n",
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut new = NewProject::new("g");
        new.prism_path = Some(ws.path().to_path_buf());
        create_project(dir.path(), &new).unwrap();
        let cargo = fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
        let doc = cargo.parse::<toml_edit::DocumentMut>().unwrap();
        let prism = doc["dependencies"]["bevy_prism"]["path"].as_str().unwrap();
        assert!(prism.ends_with("crates/bevy_prism"), "{cargo}");
        // Bevy's default audio clashes with Gobo's: no default features
        assert_eq!(
            doc["dependencies"]["bevy"]["default-features"].as_bool(),
            Some(false),
            "{cargo}"
        );
    }

    #[test]
    fn a_gobo_path_patches_crates_io() {
        let dir = tempfile::tempdir().unwrap();
        let mut new = NewProject::new("g");
        new.gobo_path = Some(PathBuf::from("/opt/gobo"));
        create_project(dir.path(), &new).unwrap();
        let cargo = fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("[patch.crates-io]")
                && cargo.contains("bevy_gobo = { path = \"/opt/gobo/bevy/bevy_gobo\" }")
                && cargo.contains("gobo = { path = \"/opt/gobo/crates/gobo\" }"),
            "{cargo}"
        );
        cargo.parse::<toml_edit::DocumentMut>().unwrap();
    }

    #[test]
    fn refuses_to_overwrite_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Cargo.toml"), "# mine\n").unwrap();
        let err = create_project(dir.path(), &NewProject::new("x"))
            .err()
            .unwrap();
        assert!(matches!(err, Error::AlreadyExists(_)), "{err:?}");
        assert!(!dir.path().join("Prism.toml").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("Cargo.toml")).unwrap(),
            "# mine\n"
        );
    }

    #[test]
    fn names_are_validated() {
        for ok in ["halflight", "my-game", "_x", "g2"] {
            assert!(validate_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", "2fast", "-x", "has space", "ünï", &"a".repeat(65)] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
        assert_eq!(name_from_dir(Path::new("/x/My Game")), "my_game");
        assert_eq!(name_from_dir(Path::new("/x/2d")), "_2d");
    }
}
