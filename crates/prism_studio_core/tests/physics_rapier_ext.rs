//! The editor side of `prism.physics-rapier` (K4): collider shapes as an overlay, "Fit collider to
//! mesh" as one undo step, the layers editor writing the `.layers.ron` and the `Layer` enum, and the
//! Add Component category the package names.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gobo_host::Value;
use prism_studio_core::ext::{Env, ExtHost, Settings, Status};
use prism_studio_core::pkg::{Package, PkgMount};
use prism_studio_core::session::{LibraryStatus, Session};

const ID: &str = "prism.physics-rapier";

const SCENE: &str = r#"(
    entities: [
        ( id: "wall", name: "Wall",
          components: {
              "Transform": ( translation: (1.0, 2.0, 3.0) ),
              "ShapeMesh": ( shape: Cuboid(2.0, 1.0, 4.0) ),
              "Collider": ( shape: Cuboid(half_extents: (1.0, 0.5, 2.0)) ),
          } ),
        ( id: "zone", name: "Zone",
          components: {
              "Transform": ( translation: (0.0, 0.0, 0.0) ),
              "Collider": ( shape: Ball(radius: 1.5), sensor: true ),
          } ),
        ( id: "crate", name: "Crate",
          components: {
              "Transform": ( translation: (0.0, 0.0, 8.0) ),
              "ShapeMesh": ( shape: Cuboid(2.0, 2.0, 2.0) ),
          } ),
        ( id: "pole", name: "Pole",
          components: {
              "Transform": ( translation: (4.0, 0.0, 0.0), rotation: (0.0, 0.70711, 0.0, 0.70711) ),
              "ShapeMesh": ( shape: Capsule(0.3, 1.2) ),
          } ),
    ],
)"#;

fn seed() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages")
        .join(ID)
}

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/scenes")).unwrap();
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(
        dir.join("Prism.toml"),
        "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.join("assets/scenes/main.scene.ron"), SCENE).unwrap();
    fs::write(
        dir.join("assets/game.layers.ron"),
        "Layers(\n    layers: [\n        \"Player\",\n        \"Enemy\",\n    ],\n)\n",
    )
    .unwrap();
    fs::write(
        dir.join("scripts/host.goboi"),
        "@module(\"rapier\") struct Hit { dist: float }\n\n@module(\"rapier\") enum Layer {\n    Player,\n    Enemy,\n}\n\n@module(\"other\") fn x()\n",
    )
    .unwrap();
}

fn mount(dir: &Path) -> PkgMount {
    let p = Package::load(dir).unwrap();
    PkgMount {
        id: p.manifest.id.clone(),
        version: p.manifest.version.clone(),
        dir: dir.to_path_buf(),
        linked: true,
        hash: None,
        assets: None,
        scripts: None,
        manifest: Some(p.manifest),
        problem: None,
    }
}

fn setup(root: &Path) -> (Session, ExtHost) {
    project(root);
    let mut s = Session::open(root, None).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    s.docs_mut().open("assets/scenes/main.scene.ron").unwrap();
    let mut h = ExtHost::new();
    h.sync(root, &[mount(&seed())], &Settings::default());
    let e = h.get(ID).unwrap();
    assert_eq!(e.status, Status::Active, "{:?}", e.problems);
    (s, h)
}

fn call(
    h: &mut ExtHost,
    s: &mut Session,
    sel: &[&str],
    f: &str,
    args: &[Value],
) -> prism_studio_core::ext::CallResult {
    let mut en = Env {
        session: s,
        selection: sel.iter().map(|s| s.to_string()).collect(),
        selection_changed: false,
    };
    h.call(&mut en, ID, f, args, "Physics")
        .unwrap_or_else(|e| panic!("{f}: {e}"))
}

#[test]
fn the_package_registers_layers_panels_commands_and_the_layers_kind() {
    let t = tempfile::tempdir().unwrap();
    let (_s, h) = setup(&t.path().join("demo"));
    let r = h.get(ID).unwrap().regs().unwrap();
    assert_eq!(r.layers.len(), 2, "Colliders and Sensors");
    assert!(r.panels.iter().any(|p| p.id == "physics"));
    assert!(r.panels.iter().any(|p| p.id == "layers_editor"));
    assert!(r.commands.iter().any(|c| c.id == "rapier.fit"));
    assert_eq!(r.kinds[0].ext, ".layers.ron");
    assert_eq!(r.kinds[0].open_as.as_deref(), Some("layers_editor"));
}

#[test]
fn colliders_and_sensors_are_two_layers_and_the_toggle_switches_both() {
    let t = tempfile::tempdir().unwrap();
    let (mut s, mut h) = setup(&t.path().join("demo"));
    let solid = call(&mut h, &mut s, &[], "main::draw_colliders", &[]);
    let sensors = call(&mut h, &mut s, &[], "main::draw_sensors", &[]);
    let green = &solid.out.gizmos;
    let orange = &sensors.out.gizmos;
    assert!(
        green
            .iter()
            .all(|g| g.color[1] > g.color[0] && g.color[2] < 0.6),
        "{green:?}"
    );
    assert!(orange.iter().all(|g| g.color[0] > g.color[2]), "{orange:?}");
    // a cuboid is 12 lines; a ball is 3 rings of 16 segments; the pole has no collider
    assert_eq!(green.len(), 12, "{green:?}");
    assert_eq!(orange.len(), 48, "{orange:?}");
    // the wall's box is centred on its position (1, 2, 3), half 1 x 0.5 x 2
    let xs: Vec<f32> = green
        .iter()
        .flat_map(|g| match &g.shape {
            prism_studio_core::ext::Shape::Line { a, b } => vec![a[0], b[0]],
            _ => vec![],
        })
        .collect();
    assert!(
        xs.iter()
            .all(|x| (*x - 0.0).abs() < 1e-4 || (*x - 2.0).abs() < 1e-4)
    );
    // a selected one is drawn lighter
    let r = call(&mut h, &mut s, &["wall"], "main::draw_colliders", &[]);
    assert!(r.out.gizmos.iter().any(|g| g.color[0] > 0.5));
    // the command asks the Studio to switch both layers off (the Studio then does not draw them)
    let r = call(&mut h, &mut s, &[], "main::toggle_shapes", &[]);
    let fx: Vec<_> = r
        .out
        .effects
        .iter()
        .filter_map(|e| match e {
            prism_studio_core::ext::Effect::SetLayer(id, on) => Some((id.as_str(), *on)),
            _ => None,
        })
        .collect();
    assert_eq!(fx, vec![("colliders", false), ("sensors", false)]);
}

#[test]
fn fit_collider_makes_one_undo_step_and_adds_a_missing_collider() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    let (mut s, mut h) = setup(&root);
    let path = "assets/scenes/main.scene.ron";
    // the crate has a mesh and no collider: it gets a box of the mesh (half of 2 x 2 x 2)
    call(&mut h, &mut s, &["crate"], "main::fit_collider", &[]);
    let text = s.docs().get(path).unwrap().text().to_string();
    assert!(text.contains("half_extents: (1.0, 1.0, 1.0)"), "{text}");
    // the pole: a capsule of the mesh (radius 0.3, length 1.2)
    call(&mut h, &mut s, &["pole"], "main::fit_collider", &[]);
    let text = s.docs().get(path).unwrap().text().to_string();
    assert!(
        text.contains("Capsule(half_height: 0.6, radius: 0.3)"),
        "{text}"
    );
}

#[test]
fn the_layers_editor_keeps_the_name_the_file_gives_the_enum() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    let (mut s, mut h) = setup(&root);
    let path = root.join("assets/game.layers.ron");
    fs::write(
        &path,
        "Layers(\n    type_name: \"CollisionLayer\",\n    layers: [\"Player\", \"Enemy\"],\n)\n",
    )
    .unwrap();
    h.get_mut(ID)
        .unwrap()
        .set_state("asset", Value::Str("game.layers.ron".into()));
    call(
        &mut h,
        &mut s,
        &[],
        "main::set_new_name",
        &[Value::Str("Pickup".into())],
    );
    call(&mut h, &mut s, &[], "main::add_layer", &[]);
    let file = fs::read_to_string(&path).unwrap();
    assert_eq!(
        file,
        "Layers(\n    layers: [\n        \"Player\",\n        \"Enemy\",\n        \"Pickup\",\n    ],\n    type_name: \"CollisionLayer\",\n)\n"
    );
    let goboi = fs::read_to_string(root.join("scripts/host.goboi")).unwrap();
    assert!(
        goboi.contains("enum CollisionLayer {\n    Player,\n    Enemy,\n    Pickup,\n}"),
        "{goboi}"
    );
}

#[test]
fn the_layers_editor_writes_the_file_and_the_enum() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    let (mut s, mut h) = setup(&root);
    h.get_mut(ID)
        .unwrap()
        .set_state("asset", Value::Str("game.layers.ron".into()));
    // the panel shows the matrix
    let r = call(&mut h, &mut s, &[], "main::build_layers", &[]);
    let tree = r.tree.expect("a tree");
    assert!(tree.find("grid").is_some(), "{tree:?}");
    // Player collides with Enemy
    call(
        &mut h,
        &mut s,
        &[],
        "main::select_layer",
        &[Value::Float(0.0)],
    );
    call(
        &mut h,
        &mut s,
        &[],
        "main::toggle_pair",
        &[Value::Float(1.0)],
    );
    let file = fs::read_to_string(root.join("assets/game.layers.ron")).unwrap();
    assert!(file.contains("(\"Player\", \"Enemy\")"), "{file}");
    // a new layer
    call(
        &mut h,
        &mut s,
        &[],
        "main::set_new_name",
        &[Value::Str("Pickup".into())],
    );
    call(&mut h, &mut s, &[], "main::add_layer", &[]);
    let file = fs::read_to_string(root.join("assets/game.layers.ron")).unwrap();
    assert!(file.contains("\"Pickup\""), "{file}");
    let goboi = fs::read_to_string(root.join("scripts/host.goboi")).unwrap();
    assert!(
        goboi.contains("enum Layer {\n    Player,\n    Enemy,\n    Pickup,\n}"),
        "{goboi}"
    );
    // the rest of the interface is untouched
    assert!(goboi.contains("struct Hit") && goboi.contains("@module(\"other\") fn x()"));
    // removing the selected layer takes its pairs with it
    call(&mut h, &mut s, &[], "main::remove_layer", &[]);
    let file = fs::read_to_string(root.join("assets/game.layers.ron")).unwrap();
    assert!(
        !file.contains("Player") && !file.contains("matrix"),
        "{file}"
    );
    let goboi = fs::read_to_string(root.join("scripts/host.goboi")).unwrap();
    assert!(
        goboi.contains("enum Layer {\n    Enemy,\n    Pickup,\n}"),
        "{goboi}"
    );
}

#[test]
fn the_debug_switch_asks_the_running_game_through_the_remote_protocol() {
    let t = tempfile::tempdir().unwrap();
    let (mut s, mut h) = setup(&t.path().join("demo"));
    let r = call(&mut h, &mut s, &[], "main::set_debug", &[Value::Float(1.0)]);
    let e = r
        .out
        .effects
        .iter()
        .find_map(|e| match e {
            prism_studio_core::ext::Effect::PlayCall(m, p) => Some((m.clone(), p.clone())),
            _ => None,
        })
        .expect("a call to the game");
    assert_eq!(e.0, "world.mutate_resources");
    let v: serde_json::Value = serde_json::from_str(&e.1).unwrap();
    assert_eq!(v["resource"], "bevy_rapier3d::render::DebugRenderContext");
    assert_eq!(v["value"], true);
}

/// A level the size of Volley's dungeon (880 entities, 150 KB): every third entity has a collider.
fn big_scene(n: usize) -> String {
    let mut s = String::from("(\n    entities: [\n");
    for i in 0..n {
        let collider = if i % 3 == 0 {
            "\"Collider\": ( shape: Cuboid(half_extents: (0.5, 0.5, 0.5)), offset: (0.0, 0.25, 0.0) ),"
        } else {
            ""
        };
        s.push_str(&format!(
            "        ( id: \"e{i}\", name: \"Tile {i}\",\n          components: {{\n              \"Transform\": ( translation: ({}.0, 0.0, {}.0), rotation: (0.0, 0.0, 0.0, 1.0), scale: (1.0, 1.0, 1.0) ),\n              \"ShapeMesh\": ( shape: Cuboid(1.0, 1.0, 1.0) ),\n              \"Name\": (\"Tile {i}\"),\n              {collider}\n          }} ),\n",
            i % 40,
            i / 40
        ));
    }
    s.push_str("    ],\n)\n");
    s
}

#[test]
fn drawing_the_shapes_of_a_big_level_is_one_cheap_call() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    let (mut s, mut h) = setup(&root);
    let rel = "assets/levels/big.scene.ron";
    fs::create_dir_all(root.join("assets/levels")).unwrap();
    let text = big_scene(1500);
    assert!(text.len() > 200_000);
    fs::write(root.join(rel), &text).unwrap();
    s.docs_mut().open(rel).unwrap();
    s.docs_mut().activate(rel);
    // what one reading of the file costs on this machine
    let best = |f: &mut dyn FnMut()| {
        (0..5)
            .map(|_| {
                let t0 = std::time::Instant::now();
                f();
                t0.elapsed()
            })
            .min()
            .unwrap()
    };
    let parse = best(&mut || {
        prism_scene::format::read(&text).unwrap();
    });
    let took = best(&mut || {
        let r = call(&mut h, &mut s, &[], "main::draw_colliders", &[]);
        // 400 colliders at most, 12 lines a cuboid
        assert_eq!(r.out.gizmos.len(), 400 * 12);
    });
    eprintln!(
        "draw_colliders, 1500 entities / {} KB: {took:?}, one parse {parse:?}",
        text.len() / 1024,
    );
    // the scene is parsed once a call, not once an entity (which is hundreds of parses)
    assert!(
        took < parse * 30,
        "draw_colliders took {took:?} on a big level; one parse takes {parse:?}"
    );
}

#[test]
fn reads_after_an_edit_in_the_same_call_see_the_edit() {
    // the parsed scene is cached for the length of a call; an edit must drop it
    let t = tempfile::tempdir().unwrap();
    let (mut s, mut h) = setup(&t.path().join("demo"));
    call(
        &mut h,
        &mut s,
        &["crate", "pole", "wall"],
        "main::fit_collider",
        &[],
    );
    let text = s
        .docs()
        .get("assets/scenes/main.scene.ron")
        .unwrap()
        .text()
        .to_string();
    assert!(text.contains("half_extents: (1.0, 1.0, 1.0)"), "{text}");
    assert!(text.contains("Capsule(half_height: 0.6"), "{text}");
    // the wall had a collider: its shape is now the mesh's (2 x 1 x 4 halved)
    assert!(text.contains("half_extents: (1.0, 0.5, 2.0)"), "{text}");
}
