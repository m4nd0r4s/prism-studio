//! `prism pkg new`: the files of an empty package (K1).

use std::fs;
use std::path::Path;

use super::package::{Kind, PackageManifest, PkgError, Requires, check_id};
use super::semver::Version;

/// Writes a package folder into `dir` (created; it may exist if it holds none of the files):
/// `package.toml`, `README.md`, `CHANGELOG.md` and a folder per content kind with a sample file.
/// Returns what it wrote, relative to `dir`.
pub fn new_package(
    dir: &Path,
    id: &str,
    name: Option<&str>,
    kinds: &[Kind],
) -> Result<Vec<String>, PkgError> {
    check_id(id).map_err(PkgError::Other)?;
    let kinds: Vec<Kind> = if kinds.is_empty() {
        vec![Kind::AssetPack]
    } else {
        kinds.to_vec()
    };
    let mut m = PackageManifest {
        id: id.to_string(),
        version: Version::new(0, 1, 0),
        name: name
            .map(String::from)
            .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(id).to_string()),
        description: "What this package gives a project, in a sentence.".into(),
        authors: Vec::new(),
        license: Some("MIT OR Apache-2.0".into()),
        tags: Vec::new(),
        kinds: kinds.clone(),
        requires: Default::default(),
        depends: Default::default(),
        provides: Vec::new(),
        permissions: Vec::new(),
        thumbnail: None,
        gallery: Vec::new(),
        contents: Default::default(),
        rust: Default::default(),
        android: Default::default(),
        asset_kinds: Vec::new(),
    };
    let mut files: Vec<(String, String)> = Vec::new();
    if kinds
        .iter()
        .any(|k| !matches!(k, Kind::ScriptLibrary | Kind::EditorTool | Kind::Runtime))
    {
        m.contents.assets = Some("assets/".into());
        files.push((
            "assets/README.md".into(),
            format!("Assets of {id}. Everything in this folder is copied into a project's `assets/{dir}/` when the package is installed.\nReference your own files by that project path, for example `{dir}/materials/grid.mat.ron` (a shader's path is its module path, so `{dir}` has only letters, digits and `_`).\n", dir = crate::pkg::install::vendor_dir(id)),
        ));
    }
    if kinds.contains(&Kind::ScriptLibrary) {
        m.contents.scripts = Some("scripts/".into());
        files.push((
            "scripts/lib.gobo".into(),
            format!(
                "// Gobo module of {id}. A project writes `use pkg::{}::lib;`.\n",
                super::install::script_module(id)
            ),
        ));
    }
    if kinds.contains(&Kind::EditorTool) {
        m.contents.editor = Some("editor/".into());
        files.push((
            "editor/main.gobo".into(),
            crate::ext::TEMPLATE_MAIN.replace("{id}", id),
        ));
        // the API's types and docs, for the language server (completion and hover in `main.gobo`)
        files.push(("editor/host.goboi".into(), crate::ext::api::goboi()));
    }
    if kinds.contains(&Kind::Runtime) {
        m.contents.rust = Some("crate/".into());
        m.contents.scripts = Some("scripts/".into());
        m.requires = Requires {
            studio: "^0.1".parse().ok(),
            prism: format!("^{}", crate::versions::PRISM_MINOR).parse().ok(),
            gobo: "^0.1".parse().ok(),
            bevy: format!("^{}", crate::versions::BEVY_MINOR).parse().ok(),
        };
        m.tags.push("rust".into());
        // `scripts/lib.gobo` of a script library is the runtime package's too
        files.retain(|(rel, _)| !rel.starts_with("scripts/"));
        files.extend(runtime_files(id, &m.name));
    }
    files.push(("package.toml".into(), m.to_toml()));
    if !files.iter().any(|(rel, _)| rel == "README.md") {
        files.push((
            "README.md".into(),
            format!("# {}\n\n{}\n", m.name, m.description),
        ));
    }
    files.push((
        "CHANGELOG.md".into(),
        format!("# Changelog\n\n## {}\n\n- First version.\n", m.version),
    ));
    for (rel, _) in &files {
        if dir.join(rel).exists() {
            return Err(PkgError::Other(format!(
                "{} already exists",
                dir.join(rel).display()
            )));
        }
    }
    let mut written = Vec::new();
    for (rel, text) in files {
        let path = dir.join(&rel);
        if let Some(d) = path.parent() {
            fs::create_dir_all(d).map_err(|e| PkgError::io(d, e))?;
        }
        fs::write(&path, text).map_err(|e| PkgError::io(&path, e))?;
        written.push(rel);
    }
    written.sort();
    Ok(written)
}

/// The files of a runtime package (K3): a Cargo crate with a reflected component, a Gobo host
/// module and the plugin the game's generated `prism_packages` crate adds, the Gobo interface
/// the language server reads (`scripts/host.goboi`, kept current by the crate's test) and a Gobo
/// library file. `Spin` and `spin` are the example to replace.
fn runtime_files(id: &str, name: &str) -> Vec<(String, String)> {
    let krate = super::install::script_module(id);
    let module = super::install::script_module(id.rsplit('.').next().unwrap_or(id));
    let fill = |t: &str| {
        t.replace("{id}", id)
            .replace("{name}", name)
            .replace("{crate}", &krate)
            .replace("{module}", &module)
    };
    vec![
        ("crate/Cargo.toml".into(), fill(RUNTIME_CARGO)),
        ("crate/src/lib.rs".into(), fill(RUNTIME_LIB)),
        ("crate/tests/interface.rs".into(), fill(RUNTIME_TEST)),
        ("scripts/lib.gobo".into(), fill(RUNTIME_GOBO)),
        ("scripts/host.goboi".into(), fill(RUNTIME_GOBOI)),
        ("README.md".into(), fill(RUNTIME_README)),
    ]
}

const RUNTIME_CARGO: &str = r#"[package]
name = "{crate}"
version = "0.1.0"
edition = "2024"
publish = false
description = "{id}: a runtime package for Prism Studio games"

# `bevy_gobo` and `gobo` are named by version: the game's Cargo.toml points them at its copy with
# `[patch.crates-io]` (docs/runtime-packages.md), so the package and the game share one of each.
[dependencies]
bevy = { version = "0.20", default-features = false }
bevy_gobo = "0.0"
gobo = "0.0"
"#;

const RUNTIME_LIB: &str = r#"//! `{id}`: a runtime package. It adds
//!
//! * the reflected component [`Spin`] (shows in the Studio's Add Component and Properties),
//! * the Gobo host module `{module}` (`spin`, `stop_spin`), and
//! * [`PrismPackagePlugin`], the plugin the game's generated `prism_packages` crate adds.
use bevy::prelude::*;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx, ScriptSet};
use gobo::EntityId;

/// Turns an entity around its Y axis.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Spin {
    /// Radians per second.
    pub speed: f32,
}

fn spin_system(time: Res<Time>, mut q: Query<(&Spin, &mut Transform)>) {
    for (spin, mut tf) in &mut q {
        tf.rotate_y(spin.speed * time.delta_secs());
    }
}

/// The `{module}` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "{module}", ctx = HostCtx)]
impl Api {
    /// Turn `e` around its Y axis, `speed` radians per second (the same as adding a `Spin` component).
    pub fn spin(ctx: &mut HostCtx, e: EntityId, speed: f64) {
        let entity = Entity::from_bits(e.0);
        if let Ok(mut em) = ctx.world().get_entity_mut(entity) {
            em.insert(Spin { speed: speed as f32 });
        }
    }
    /// Stop `e` turning.
    pub fn stop_spin(ctx: &mut HostCtx, e: EntityId) {
        let entity = Entity::from_bits(e.0);
        if let Ok(mut em) = ctx.world().get_entity_mut(entity) {
            em.remove::<Spin>();
        }
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("{id}: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut()
            .resource_mut::<GoboRuntime>()
            .add_module(Api::module());
        app.register_gobo_reflected::<Spin>();
        app.add_systems(Update, spin_system.after(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `Spin` and `{module}` for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<Spin>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let spin = bevy_gobo::ReflectCodec::goboi_of(&registry, std::any::TypeId::of::<Spin>())
        .expect("Spin crosses into Gobo");
    format!(
        "// The interface of {id} (made by `cargo test` in crate/): the Spin component and the {module} module.
{spin}{}",
        Api::module().goboi()
    )
}
"#;

const RUNTIME_TEST: &str = r#"//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = {crate}::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn the_plugin_registers_the_component_and_the_module() {
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin, {crate}::PrismPackagePlugin));
    app.update();
    let id = app.world().resource::<bevy_gobo::GoboRuntime>().component_id("Spin");
    assert!(id.is_some(), "Spin is a component scripts can use");
}
"#;

const RUNTIME_GOBO: &str = r#"// {id}: Gobo in plain script form. A project writes
//     use pkg::{crate}::lib
// and calls `lib::spin_fast(e)`.
use ecs::Entity
use {module}

/// Turn `e` around quickly (a full turn about every second).
fn spin_fast(e: Entity) {
    {module}::spin(e, 6.28)
}
"#;

const RUNTIME_GOBOI: &str = r#"// The interface of {id} (made by `cargo test` in crate/): the Spin component and the {module} module.
@component @module("{crate}") struct Spin {
    speed: float,
}
module {module}
/// Turn `e` around its Y axis, `speed` radians per second (the same as adding a `Spin` component).
fn spin(e: Entity, speed: float)
/// Stop `e` turning.
fn stop_spin(e: Entity)
"#;

const RUNTIME_README: &str = r#"# {name}

What this package gives a game, in a sentence.

A **runtime** package: its `crate/` runs in the game. Installing it asks for confirmation (native
code), regenerates the game's `prism_packages` crate and rebuilds.

* `crate/`: the Cargo crate. `Spin` is a reflected component (it shows in the Studio's Add
  Component and Properties after the rebuild); `{module}` is a Gobo host module; the plugin
  `PrismPackagePlugin` registers both.
* `scripts/lib.gobo`: Gobo that uses the module (`use pkg::{crate}::lib`).
* `scripts/host.goboi`: the interface the language server reads. `cargo test` in the crate checks
  it; `UPDATE_GOBOI=1 cargo test` rewrites it.

Try it in a game: `prism pkg install --path <this folder> --link --yes`, then `cargo test -p {crate}`
in the game. See docs/runtime-packages.md.
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pkg::Package;

    #[test]
    fn a_new_package_loads_and_does_not_overwrite() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("p");
        let files = new_package(
            &dir,
            "me.thing",
            None,
            &[Kind::MaterialPack, Kind::ScriptLibrary],
        )
        .unwrap();
        assert!(
            files.contains(&"package.toml".to_string())
                && files.contains(&"scripts/lib.gobo".to_string())
        );
        let p = Package::load(&dir).unwrap();
        assert_eq!(p.manifest.id, "me.thing");
        assert_eq!(p.manifest.kinds, [Kind::MaterialPack, Kind::ScriptLibrary]);
        let e = new_package(&dir, "me.thing", None, &[])
            .unwrap_err()
            .to_string();
        assert!(e.contains("already exists"), "{e}");
        let files = new_package(&t.path().join("q"), "me.rt-x", None, &[Kind::Runtime]).unwrap();
        for f in [
            "crate/Cargo.toml",
            "crate/src/lib.rs",
            "crate/tests/interface.rs",
            "scripts/lib.gobo",
            "scripts/host.goboi",
        ] {
            assert!(files.contains(&f.to_string()), "{f} in {files:?}");
        }
        let p = Package::load(&t.path().join("q")).unwrap();
        assert_eq!(p.manifest.kinds, [Kind::Runtime]);
        assert_eq!(p.manifest.contents.rust.as_deref(), Some("crate/"));
        let lib = fs::read_to_string(t.path().join("q/crate/src/lib.rs")).unwrap();
        assert!(
            lib.contains("name = \"rt_x\"") && lib.contains("me.rt-x"),
            "{lib}"
        );
        let cargo = fs::read_to_string(t.path().join("q/crate/Cargo.toml")).unwrap();
        assert!(cargo.contains("name = \"me_rt_x\""), "{cargo}");
        let files =
            new_package(&t.path().join("tool"), "me.tool", None, &[Kind::EditorTool]).unwrap();
        assert!(files.contains(&"editor/main.gobo".to_string()), "{files:?}");
        assert!(!files.iter().any(|f| f.starts_with("assets")), "{files:?}");
        Package::load(&t.path().join("tool")).unwrap();
        assert!(new_package(&t.path().join("r"), "nodot", None, &[]).is_err());
    }
}
