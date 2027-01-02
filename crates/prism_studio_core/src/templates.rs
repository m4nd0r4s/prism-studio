//! Project templates (session S17): what **New project** offers besides an empty folder.
//!
//! A template is a folder of project files under `templates/<id>/files/` (assets and Gobo
//! scripts only: no Rust of its own), the `templates/_common/` files every template shares (the
//! UI sheet, `gobo.toml`) and a picture. Creating one writes a Cargo package with the same small
//! piece of glue (the plugins of Prism and Gobo, `PrismPackagesPlugin` and the Studio link),
//! `Prism.toml`, the files, the runtime packages the template names (installed the way
//! `prism pkg install` does) and a catalog. The result opens, plays and passes `prism check`.
//!
//! A generated game depends on `bevy_prism`, Gobo and this repository's `prism_studio_link` at
//! fixed commits of their repositories, and on the checkouts of this computer when it has them
//! ([`crate::engine`]).

use std::fs;
use std::path::Path;

use crate::engine::{self, Engine};
use crate::kind::KindRegistry;
use crate::pkg::install::{self, Op};
use crate::pkg::registry::Registry;
use crate::project::Project;
use crate::scaffold::{self, NewProject};
use crate::versions;

include!(concat!(env!("OUT_DIR"), "/template_files.rs"));

/// A project template.
#[derive(Debug)]
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    /// One line, under the name on the card.
    pub tagline: &'static str,
    /// A few sentences: what is in it and what to try first.
    pub description: &'static str,
    /// Runtime packages the template installs (ids from the registry).
    pub packages: &'static [&'static str],
    /// What the template shows off, as short words.
    pub tags: &'static [&'static str],
    /// The window title of the game.
    pub title: &'static str,
    /// The window on a computer: wide, or upright as a phone is held.
    pub window: (u32, u32),
    /// More of `Prism.toml`.
    pub manifest: &'static str,
}

const WIDE: (u32, u32) = (1280, 720);

const ALL: &[Template] = &[
    Template {
        id: "empty-3d",
        name: "Empty 3D",
        tagline: "A camera, a light, a floor and one spinning cube.",
        description: "The smallest project that plays: one scene, one Gobo script that loads it and one behaviour (a spinner) to \
                      edit in Details. Start here when you know what you want to build.",
        packages: &[],
        tags: &["3D", "scene", "Gobo"],
        title: "Empty 3D",
        window: WIDE,
        manifest: "",
    },
    Template {
        id: "top-down-shooter",
        name: "3D Top-down shooter",
        tagline: "Move, aim and shoot a ring of drones: a small slice in the style of Volley.",
        description: "A fixed camera above an arena. WASD moves, the arrow keys aim and fire, drones close in from the edge, a HUD \
                      keeps the score and the lives. Shots, drones and the player are prefabs with Gobo behaviours; the HUD is a UI document.",
        packages: &["prism.tween-extras"],
        tags: &["3D", "action", "prefabs", "UI", "tween-extras"],
        title: "Top-down shooter",
        window: WIDE,
        manifest: "",
    },
    Template {
        id: "isometric-puzzle",
        name: "Isometric puzzle",
        tagline: "One room, a fixed isometric camera and a ray that finds what you point at.",
        description: "Click a crate and it slides one step the way you pushed it; a raycast from the camera (prism.physics-rapier) \
                      says what you hit. Get every crate onto a pad. The room is a scene; the pads and crates are prefabs.",
        packages: &["prism.physics-rapier"],
        tags: &["3D", "puzzle", "isometric", "raycast", "physics-rapier"],
        title: "Isometric puzzle",
        window: WIDE,
        manifest: "",
    },
    Template {
        id: "ui-menu",
        name: "2D-ish / UI menu",
        tagline: "A main menu, a settings page and a pause overlay, over a quiet 2D-looking backdrop.",
        description: "Three UI documents with one style sheet, a controller per screen, keyboard and mouse navigation and saved \
                      settings. No gameplay: copy the screens into your game, or build the game behind them.",
        packages: &[],
        tags: &["UI", "menu", "settings", "save"],
        title: "UI menu",
        window: WIDE,
        manifest: "",
    },
    Template {
        id: "2d-pixel",
        name: "2D pixel",
        tagline: "A pixel camera, a sprite sheet and a hero that walks: the start of a 2D game.",
        description: "A Camera2d with a PixelCamera (always shows at least 320 x 180 pixels of the art), the prism.sprites package, \
                      a sample sheet (clips idle and walk) and a Gobo behaviour that moves the hero with the keys and plays the clips.",
        packages: &["prism.sprites"],
        tags: &["2D", "sprites", "pixel-art", "sprites-package"],
        title: "2D pixel",
        window: WIDE,
        manifest: "",
    },
    Template {
        id: "phone-game",
        name: "Phone game",
        tagline: "Pop the bubbles: a small, whole game for one finger, held upright.",
        description: "A title, a round, an end with the best score, in English and Portuguese, with sound and vibration. The interface \
                      stays clear of the camera hole and a slow phone draws fewer pixels. The export panel is set to Android, upright; \
                      on the computer the mouse is the finger.",
        packages: &[
            "prism.touch",
            "prism.phone",
            "prism.languages",
            "prism.screen",
        ],
        tags: &["phone", "Android", "touch", "portrait", "languages"],
        title: "Bubbles",
        window: (405, 720),
        manifest: "\n[export]\n# what Export makes: \"android\", \"web\", or without it a game for this computer\nplatform = \"android\"\n\n\
                   [export.android]\norientation = \"portrait\"\n",
    },
];

/// Every template, in the order the New project page shows them.
pub fn all() -> &'static [Template] {
    ALL
}

pub fn get(id: &str) -> Option<&'static Template> {
    ALL.iter().find(|t| t.id == id)
}

impl Template {
    /// The picture of the card: a PNG, 320 x 180.
    pub fn picture(&self) -> &'static [u8] {
        file(&format!("{}/picture.png", self.id)).unwrap_or(&[])
    }

    /// The project files, relative to the project root.
    pub fn files(&self) -> Vec<(String, &'static [u8])> {
        let mut out: Vec<(String, &'static [u8])> = Vec::new();
        for prefix in ["_common/files/".to_string(), format!("{}/files/", self.id)] {
            for (rel, bytes) in TEMPLATE_FILES {
                if let Some(rest) = rel.strip_prefix(prefix.as_str()) {
                    // a template's own file replaces a shared one
                    out.retain(|(r, _)| r != rest);
                    out.push((rest.to_string(), bytes));
                }
            }
        }
        out
    }

    /// The scene the game starts in (an asset path).
    pub fn startup_scene(&self) -> &'static str {
        scaffold::MAIN_SCENE
    }
}

fn file(rel: &str) -> Option<&'static [u8]> {
    TEMPLATE_FILES
        .iter()
        .find(|(r, _)| *r == rel)
        .map(|(_, b)| *b)
}

fn cargo_text(name: &str) -> String {
    format!(
        r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
# no default features: Bevy's own audio would clash with Gobo's (versions::BEVY_FEATURES)
bevy = {{ version = "{bevy}", {bevy_features} }}
bevy_prism = {{ {prism}, features = ["inspector"] }}
bevy_gobo = {{ {gobo} }}
bevy_gobo_scene = {{ {gobo} }}
bevy_gobo_ui = {{ {gobo} }}
# The runtime packages of prism.lock, plugged in (made by Prism Studio, git-ignored; docs/runtime-packages.md)
prism_packages = {{ path = "{gen_dir}" }}
# Prism Studio's link (Play): off by default, so a normal build and a shipped one do not have it
prism_studio_link = {{ {link}, optional = true }}

[features]
studio = ["dep:prism_studio_link"]

[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 2

[profile.release]
opt-level = 3
codegen-units = 16

{patches}"#,
        bevy = versions::BEVY_DEPENDENCY,
        bevy_features = versions::BEVY_FEATURES,
        prism = engine::PRISM.dep(),
        gobo = engine::GOBO.dep(),
        link = engine::STUDIO.dep(),
        patches = engine::patches(),
        gen_dir = crate::pkg::native::GEN_DIR,
    )
}

const MAIN_RS: &str = r#"//! The glue of this game: the plugins of Prism and Gobo. What the game does is in `scripts/*.gobo`
//! (Gobo) and `assets/` (scenes, prefabs, UI documents, the input map): the Studio edits those.
use std::path::PathBuf;

use bevy::prelude::*;
use bevy_gobo::{GoboInputPlugin, GoboPlugin, GoboSavePlugin, GoboScriptsPlugin};
use bevy_gobo_scene::GoboScenePlugin;
use bevy_gobo_ui::GoboUiPlugin;
use bevy_prism::asset::DynamicSurfaceMaterialPlugin;
use bevy_prism::prelude::PrismPlugins;

/// Where the game's files are, and whether this is a shipped game: `Resources/` of a macOS `.app`
/// (Prism Studio's export puts `assets/` and `scripts/` there), or the folder of the executable
/// when it holds `assets/`; otherwise the project (`cargo run`). A shipped game does not watch the
/// scripts and does not write the editor's interface file.
fn project_root() -> (PathBuf, bool) {
    // the web and Android (`prism export --platform …`): the page's folder or the APK has
    // `assets/`, and the scripts and text files come from the pack the binary embeds
    if cfg!(any(target_arch = "wasm32", target_os = "android")) {
        return (PathBuf::new(), true);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundle = dir.parent().map(|contents| contents.join("Resources"));
        for candidate in bundle.into_iter().chain([dir.to_path_buf()]) {
            if candidate.join("assets").is_dir() {
                return (candidate, true);
            }
        }
    }
    (PathBuf::from(env!("CARGO_MANIFEST_DIR")), false)
}

/// The log plugin: with the `studio` feature the Studio gets the structured log stream (it does
/// nothing unless the Studio launched the game).
fn log_plugin() -> bevy::log::LogPlugin {
    bevy::log::LogPlugin {
        #[cfg(feature = "studio")]
        custom_layer: prism_studio_link::log_layer,
        ..default()
    }
}

// (`bevy_main` is how an Android app starts it)
#[bevy_main]
fn main() -> AppExit {
    let (root, shipped) = project_root();
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(AssetPlugin {
                // so that the game finds assets/ from any directory
                file_path: root.join("assets").to_string_lossy().into_owned(),
                // the web has no `.meta` files: asking for each one is a 404
                meta_check: if cfg!(target_arch = "wasm32") {
                    bevy::asset::AssetMetaCheck::Never
                } else {
                    bevy::asset::AssetMetaCheck::Always
                },
                ..default()
            })
            .set(log_plugin())
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "__TITLE__".into(),
                    resolution: __WINDOW__.into(),
                    ..default()
                }),
                ..default()
            }),
        PrismPlugins,
        // loads `.mat.ron` files and draws `DynamicMaterial3d`
        DynamicSurfaceMaterialPlugin,
    ));
    // `ui::`: UI documents (`assets/ui/*.ui.ron`) styled by one sheet; the interface file lets the
    // editor check a script's `@node("..")` against them. The scripts reload when they change.
    let mut ui = GoboUiPlugin::new(root.join("assets")).style("ui/theme.style.ron");
    let mut scripts = GoboScriptsPlugin::new(root.join("scripts"));
    if !shipped {
        let interface = root.join("scripts/host.goboi");
        ui = ui.write_interface(&interface);
        scripts = scripts.watch().write_interface(&interface);
    }
    app.add_plugins((
        GoboPlugin,
        GoboSavePlugin::new("__NAME__"),
        // `scene::` and `asset::`: the Studio's scenes, prefabs and data assets
        GoboScenePlugin::new(root.join("assets")),
        ui,
        // the action map: named actions the scripts read (`input::pressed(Action::Fire)`)
        GoboInputPlugin::new(root.join("assets/input/game.input.ron")),
        scripts,
        // the runtime packages (Prism.toml [packages]), after the Gobo plugins they build on
        prism_packages::PrismPackagesPlugin,
    ));
    // Prism Studio's link (hello, logs, profiler, the world): only with `--features studio`, and
    // inert unless the Studio launched this process
    #[cfg(feature = "studio")]
    app.add_plugins(prism_studio_link::StudioLink::default().prism_version("__PRISM__"));
    app.run()
}
"#;

fn manifest_text(name: &str, t: &Template) -> String {
    format!(
        r#"# Prism.toml: the Prism Studio manifest (see docs/project.md). Hand-editable; the Studio
# edits it in place and keeps your comments.
format = 1

[project]
name = "{name}"
prism = "{prism}"
bevy = "{bevy}"
startup_scene = "{scene}"

[assets]
roots = ["assets"]
ignore = ["**/*.psd", "**/.DS_Store"]

[scripts]
# Gobo module root: module path = file path
root = "scripts"

[studio]
edit_world = "stock"
play = "process"
extensions = ["extensions"]
{more}"#,
        prism = versions::PRISM_MINOR,
        bevy = versions::BEVY_MINOR,
        scene = t.startup_scene(),
        more = t.manifest,
    )
}

/// Creates the project `template` in `dir` (made if missing; nothing that exists is
/// overwritten): the files, the packages, the catalog. `registry` is where the packages come from
/// (`None`: the user's), and a package the registry lacks is published to it from this
/// repository's `packages/`.
pub fn create(
    dir: &Path,
    name: &str,
    template: &Template,
    from: &Engine,
    registry: Option<Registry>,
) -> Result<Project, String> {
    let new = NewProject::new(name);
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let files = template.files();
    for (rel, _) in &files {
        if dir.join(rel).exists() {
            return Err(format!("{} already exists", dir.join(rel).display()));
        }
    }
    scaffold::create_project(dir, &new).map_err(|e| err(&e))?;
    let write = |rel: &str, bytes: &[u8]| -> Result<(), String> {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    write("Prism.toml", manifest_text(name, template).as_bytes())?;
    write("Cargo.toml", cargo_text(name).as_bytes())?;
    if let Some(local) = &from.local {
        write(engine::LOCAL_CONFIG, local.cargo_config().as_bytes())?;
    }
    let main = MAIN_RS
        .replace("__TITLE__", template.title)
        .replace("__WINDOW__", &format!("{:?}", template.window))
        .replace("__NAME__", name)
        .replace("__PRISM__", versions::PRISM_MINOR);
    write("src/main.rs", main.as_bytes())?;
    // the scaffold's empty main scene goes: the template has its own
    let _ = fs::remove_file(dir.join("assets").join(scaffold::MAIN_SCENE));
    for (rel, bytes) in &files {
        write(rel, bytes)?;
    }
    let ignore = dir.join(".gitignore");
    let mut text = fs::read_to_string(&ignore).unwrap_or_default();
    for line in ["scripts/pkg/", "Cargo.lock", engine::LOCAL_CONFIG] {
        if !text.lines().any(|l| l.trim() == line) {
            text.push_str(&format!("{line}\n"));
        }
    }
    fs::write(&ignore, text).map_err(|e| err(&e))?;

    if !template.packages.is_empty() {
        let mut reg = match registry {
            Some(r) => r,
            None => Registry::open_default().map_err(|e| err(&e))?,
        };
        for id in template.packages {
            install_package(dir, id, &mut reg, from)?;
        }
    }
    let project = Project::open(dir).map_err(|e| err(&e))?;
    crate::repair::fix_all(&project, &KindRegistry::builtin()).map_err(|e| err(&e))?;
    Project::open(dir).map_err(|e| err(&e))
}

fn install_package(dir: &Path, id: &str, reg: &mut Registry, from: &Engine) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("{id}: {e}");
    if reg.latest(id).is_none() {
        let folder = from.packages.as_ref().map(|p| p.join(id));
        match folder.filter(|f| f.is_dir()) {
            Some(folder) => reg.publish_local(&folder).map_err(|e| err(&e))?,
            None => {
                return Err(format!(
                    "the package {id} is not in the registry (publish it with scripts/seed-packages.sh)"
                ));
            }
        };
    }
    let project = Project::open(dir).map_err(|e| err(&e))?;
    let plan = install::plan(
        &project,
        reg,
        &Op::Install {
            id: id.to_string(),
            req: None,
        },
    )
    .map_err(|e| err(&e))?;
    install::apply_files(&plan.files).map_err(|e| err(&e))?;
    install::remove_empty_dirs(&plan);
    install::track_project_files(&project, &KindRegistry::builtin(), &plan).map_err(|e| err(&e))?;
    let after = Project::open(dir).map_err(|e| err(&e))?;
    install::sync_script_links(&after).map_err(|e| err(&e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_has_a_picture_and_files() {
        for t in all() {
            assert!(t.picture().starts_with(b"\x89PNG"), "{}: picture", t.id);
            let files = t.files();
            assert!(
                files
                    .iter()
                    .any(|(r, _)| r == &format!("assets/{}", scaffold::MAIN_SCENE)),
                "{}: no main scene",
                t.id
            );
            assert!(
                files.iter().any(|(r, _)| r.starts_with("scripts/")),
                "{}",
                t.id
            );
            assert!(
                files
                    .iter()
                    .any(|(r, _)| r == "assets/input/game.input.ron"),
                "{}",
                t.id
            );
        }
        assert_eq!(all().len(), 6);
        assert!(get("empty-3d").is_some() && get("nope").is_none());
    }

    #[test]
    fn the_generated_manifest_and_cargo_text_parse() {
        let cargo = cargo_text("g");
        let doc = cargo.parse::<toml_edit::DocumentMut>().unwrap();
        for (name, rev) in [
            ("bevy_prism", engine::PRISM.rev),
            ("bevy_gobo", engine::GOBO.rev),
            ("bevy_gobo_scene", engine::GOBO.rev),
            ("bevy_gobo_ui", engine::GOBO.rev),
            ("prism_studio_link", engine::STUDIO.rev),
        ] {
            assert_eq!(
                doc["dependencies"][name]["rev"].as_str(),
                Some(rev),
                "{name}"
            );
        }
        assert!(
            !cargo.contains("path = \"/"),
            "no folder of this computer: {cargo}"
        );
        for t in all() {
            let text = manifest_text("g", t);
            crate::manifest::parse_manifest(Path::new("Prism.toml"), &text)
                .unwrap_or_else(|e| panic!("{}: {e:?}", t.id));
        }
        assert!(manifest_text("g", get("phone-game").unwrap()).contains("portrait"));
    }
}
