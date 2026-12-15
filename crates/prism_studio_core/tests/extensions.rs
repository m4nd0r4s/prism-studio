//! Editor extensions (K2) through a session: a Gobo VM per extension, the `editor` API over the
//! document manager (one undo step per command), permissions, the budget, hot reload.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use prism_studio_core::ext::{Env, ExtHost, Settings, Status};
use prism_studio_core::pkg::{Package, Permission, PkgMount};
use prism_studio_core::session::{LibraryStatus, Session};

#[path = "support/array_oracle.rs"]
mod array_oracle;

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/scenes")).unwrap();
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
    fs::write(
        dir.join("assets/scenes/main.scene.ron"),
        prism_scene::format::template(prism_scene::Role::Level, "main"),
    )
    .unwrap();
    fs::write(
        dir.join("assets/scenes/tile.scene.ron"),
        prism_scene::format::template(prism_scene::Role::Prefab, "tile"),
    )
    .unwrap();
}

fn open(dir: &Path) -> Session {
    let mut s = Session::open(dir, None).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    s
}

fn package(dir: &Path, perms: &str, main: &str) -> PathBuf {
    fs::create_dir_all(dir.join("editor")).unwrap();
    fs::write(
        dir.join("package.toml"),
        format!("[package]\nid = \"t.ext\"\nversion = \"0.1.0\"\nkinds = [\"editor-tool\"]\npermissions = [{perms}]\n[contents]\neditor = \"editor/\"\n"),
    )
    .unwrap();
    fs::write(dir.join("editor/main.gobo"), main).unwrap();
    dir.to_path_buf()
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

fn host(dir: &Path, root: &Path, approved: &[Permission]) -> ExtHost {
    let mut h = ExtHost::new();
    let mut s = Settings::default();
    s.approved.insert("t.ext".into(), approved.to_vec());
    h.sync(root, &[mount(dir)], &s);
    h
}

fn active(h: &ExtHost) {
    let e = h.get("t.ext").unwrap();
    assert_eq!(e.status, Status::Active, "{:?}", e.problems);
}

fn env(s: &mut Session) -> Env<'_> {
    Env {
        session: s,
        selection: Vec::new(),
        selection_changed: false,
    }
}

const MAIN: &str = r#"
use editor
use ui
use ui::Widget
use math::Vec3

fn activate() {
    editor::command("two", "Two edits", "two")
    editor::command_shortcut("two", "cmd+shift+t")
    editor::command("boom", "Fails halfway", "boom")
    editor::command("spin", "Spins", "spin")
    editor::command("peek", "Reads outside", "peek")
    editor::panel("p", "Panel", "panel")
}

fn two() {
    let doc = editor::active_document()
    let a = editor::spawn(doc, "Alpha", "")
    editor::spawn(doc, "Beta", a)
    editor::set_position(doc, a, Vec3::new(1.0, 2.0, 3.0))
}

fn boom() {
    let doc = editor::active_document()
    let _g = editor::spawn(doc, "Gamma", "")
    editor::fail_now()
}

fn spin() {
    var n = 0
    while true { n += 1 }
}

fn peek() -> string {
    editor::read_file("/etc/hosts")
}

fn panel() -> Widget {
    ui::column("gap: 4", [ui::text("hi", ""), ui::button("Go", "id: go; on_click: two")])
}
"#;

#[test]
fn registrations_edits_undo_and_a_failure_leaves_nothing() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let pkg = package(
        &t.path().join("pkg"),
        "",
        &MAIN.replace("editor::fail_now()", "editor::rename(doc, \"nope\", \"x\")"),
    );
    let mut s = open(&root);
    s.docs_mut().open("assets/scenes/main.scene.ron").unwrap();
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let e = h.get("t.ext").unwrap();
    assert_eq!(e.status, Status::Active, "{:?}", e.problems);
    let regs = e.regs().unwrap();
    assert_eq!(regs.commands.len(), 4);
    assert_eq!(regs.commands[0].shortcut.as_deref(), Some("cmd+shift+t"));
    assert_eq!(regs.panels[0].build, "main::panel");

    let before = s
        .docs()
        .get("assets/scenes/main.scene.ron")
        .unwrap()
        .text()
        .to_string();
    let mut en = env(&mut s);
    h.call(&mut en, "t.ext", "main::two", &[], "Two edits")
        .unwrap();
    let doc = s.docs().get("assets/scenes/main.scene.ron").unwrap();
    assert!(
        doc.text().contains("Alpha") && doc.text().contains("Beta"),
        "{}",
        doc.text()
    );
    assert!(
        doc.text().contains("1.0, 2.0, 3.0") || doc.text().contains("1, 2, 3"),
        "{}",
        doc.text()
    );
    // three edits, one undo step
    let d = s
        .docs_mut()
        .get_mut("assets/scenes/main.scene.ron")
        .unwrap();
    assert_eq!(d.undo_label(), Some("Two edits"));
    assert!(d.undo());
    assert_eq!(d.text(), before);
    assert!(!d.can_undo(), "one step took all three edits back");

    // a command that fails after an edit takes the edit back
    let mut en = env(&mut s);
    let err = h
        .call(&mut en, "t.ext", "main::boom", &[], "Fails")
        .unwrap_err();
    assert!(err.contains("nope"), "{err}");
    let d = s.docs().get("assets/scenes/main.scene.ron").unwrap();
    assert_eq!(d.text(), before, "nothing of a failed command stays");
    // and it is a problem of the extension, not of the editor
    assert!(!h.get("t.ext").unwrap().problems.is_empty());
    assert_eq!(h.get("t.ext").unwrap().status, Status::Active);
}

#[test]
fn a_runaway_loop_is_stopped_by_the_budget() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let pkg = package(
        &t.path().join("pkg"),
        "",
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")")
            .as_str(),
    );
    let mut s = open(&root);
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let start = Instant::now();
    let mut en = env(&mut s);
    let err = h
        .call(&mut en, "t.ext", "main::spin", &[], "Spin")
        .unwrap_err();
    let took = start.elapsed();
    assert!(err.contains("budget"), "{err}");
    assert!(took < Duration::from_secs(3), "stopped in {took:?}");
    // the extension is still alive and can run another command
    assert_eq!(h.get("t.ext").unwrap().status, Status::Active);
    println!("runaway stopped in {took:?}");
}

#[test]
fn a_permission_that_was_not_approved_fails_with_a_clear_error() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let pkg = package(
        &t.path().join("pkg"),
        "\"fs:outside-project\"",
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")")
            .as_str(),
    );
    let mut s = open(&root);
    // declared but not approved
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let mut en = env(&mut s);
    let err = h
        .call(&mut en, "t.ext", "main::peek", &[], "Peek")
        .unwrap_err();
    assert!(
        err.contains("fs:outside-project") && err.contains("approve"),
        "{err}"
    );
    // approved
    let mut h = host(&pkg, &root, &[Permission::FsOutsideProject]);
    active(&h);
    let mut en = env(&mut s);
    let r = h.call(&mut en, "t.ext", "main::peek", &[], "Peek");
    assert!(
        r.is_ok() || !r.unwrap_err().contains("permission"),
        "approved reads"
    );
    // not even declared
    let pkg2 = package(
        &t.path().join("pkg2"),
        "",
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")")
            .as_str(),
    );
    let mut h = host(&pkg2, &root, &[Permission::FsOutsideProject]);
    let mut en = env(&mut s);
    let err = h
        .call(&mut en, "t.ext", "main::peek", &[], "Peek")
        .unwrap_err();
    assert!(err.contains("declare"), "{err}");
}

#[test]
fn a_panel_builds_a_widget_tree() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let pkg = package(
        &t.path().join("pkg"),
        "",
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")")
            .as_str(),
    );
    let mut s = open(&root);
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let mut en = env(&mut s);
    let r = h
        .call(&mut en, "t.ext", "main::panel", &[], "panel")
        .unwrap();
    let tree = r.tree.expect("a tree");
    assert_eq!(tree.kids.len(), 2);
    assert_eq!(tree.find("go").unwrap().prop("on_click"), Some("two"));
}

#[test]
fn hot_reload_recompiles_and_a_broken_file_keeps_the_last_good_version() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let pkg = package(
        &t.path().join("pkg"),
        "",
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")")
            .as_str(),
    );
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    assert_eq!(h.get("t.ext").unwrap().regs().unwrap().commands.len(), 4);
    assert!(h.poll_reload().is_empty(), "nothing changed");
    // a new command appears
    std::thread::sleep(Duration::from_millis(20));
    let new = MAIN
        .replace("editor::fail_now()", "editor::toast(\"x\")")
        .replace(
            "editor::panel(\"p\"",
            "editor::command(\"more\", \"More\", \"two\")\n    editor::panel(\"p\"",
        );
    fs::write(pkg.join("editor/main.gobo"), new).unwrap();
    assert_eq!(h.poll_reload(), ["t.ext"]);
    assert_eq!(h.get("t.ext").unwrap().regs().unwrap().commands.len(), 5);
    assert_eq!(h.get("t.ext").unwrap().reloads, 1);
    // a script that does not compile: the previous version stays, the error is a problem
    fs::write(
        pkg.join("editor/main.gobo"),
        "fn activate() { this is not gobo }\n",
    )
    .unwrap();
    assert_eq!(h.poll_reload(), ["t.ext"]);
    let e = h.get("t.ext").unwrap();
    assert_eq!(
        e.regs().unwrap().commands.len(),
        5,
        "still running the last good one"
    );
    assert!(!e.problems.is_empty());
    assert!(
        e.problems[0]
            .file
            .as_deref()
            .unwrap()
            .ends_with("editor/main.gobo")
    );
    assert!(e.problems[0].line.is_some());
    // fixed again: the problems go
    fs::write(
        pkg.join("editor/main.gobo"),
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")"),
    )
    .unwrap();
    h.poll_reload();
    assert!(h.get("t.ext").unwrap().problems.is_empty());
}

#[test]
fn disabling_stops_the_vm_and_enabling_starts_it() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let pkg = package(
        &t.path().join("pkg"),
        "",
        MAIN.replace("editor::fail_now()", "editor::toast(\"x\")")
            .as_str(),
    );
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let m = [mount(&pkg)];
    let mut s = Settings::default();
    s.disabled.insert("t.ext".into());
    assert!(h.sync(&root, &m, &s));
    assert_eq!(h.get("t.ext").unwrap().status, Status::Disabled);
    assert!(h.get("t.ext").unwrap().regs().is_none());
    assert!(h.sync(&root, &m, &Settings::default()));
    assert_eq!(h.get("t.ext").unwrap().status, Status::Active);
}

#[test]
fn a_generator_writes_a_scene_as_one_project_step() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let main = r#"
use editor
use math::Vec3

fn activate() {
    editor::generator("g", "Generate grid", "run")
    editor::generator_int("g", "n", "Tiles", 3, 1, 50)
}

fn run() {
    let n = editor::param_int("n")
    let h = editor::new_scene("Grid")
    for i in math::range(n) {
        let _id = editor::scene_instance(h, "scenes/tile.scene.ron", "Tile", "", Vec3::new(i as float * 2.0, 0.0, 0.0))
    }
    editor::scene_write(h, "scenes/grid.scene.ron", false)
}
"#
    .replace("use math::Vec3", "use math\nuse math::Vec3");
    let pkg = package(&t.path().join("pkg"), "", &main);
    let mut s = open(&root);
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    assert_eq!(
        h.get("t.ext").unwrap().status,
        Status::Active,
        "{:?}",
        h.get("t.ext").unwrap().problems
    );
    let g = h.get("t.ext").unwrap().regs().unwrap().generators[0].clone();
    assert_eq!(g.params.len(), 1);
    let mut en = env(&mut s);
    h.run_generator(&mut en, "t.ext", "g", &Default::default())
        .unwrap();
    let text = fs::read_to_string(root.join("assets/scenes/grid.scene.ron")).unwrap();
    assert_eq!(
        text.matches("of: \"scenes/tile.scene.ron\"").count(),
        3,
        "{text}"
    );
    let scene = prism_scene::format::read(&text).unwrap();
    assert_eq!(scene.entities.len(), 3);
    assert_eq!(scene.entities[2].id, "tile_3");
    // one step of the project history takes the file away
    assert_eq!(s.project_undo().undo_label(), Some("Generate grid"));
    s.undo_assets().unwrap();
    assert!(!root.join("assets/scenes/grid.scene.ron").exists());
}

// ---- the proof extensions ---------------------------------------------------------------------

fn seed(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages")
        .join(name)
}

const LEVEL: &str = r#"(
    entities: [
        ( id: "formation", name: "Formation" ),
        ( id: "enemy", name: "Enemy 1.1", parent: "formation", of: "scenes/tile.scene.ron",
          at: ( translation: (-1.0, 4.0, 0.0) ), overrides: { "root:Enemy.col": 0 } ),
    ],
)"#;

/// The array tool extension and the built-in I9 tool make the same scene.
fn array_parity(
    shape: array_oracle::Shape,
    plane: array_oracle::Plane,
    numbering: Option<&str>,
    steps: &[(&str, gobo_host::Value)],
    summary: &str,
) {
    use array_oracle::{self, ArraySpec, By, Numbering};
    use gobo_host::Value;
    let t = tempfile::tempdir().unwrap();
    let mk = |name: &str| {
        let root = t.path().join(name);
        project(&root);
        fs::write(root.join("assets/scenes/main.scene.ron"), LEVEL).unwrap();
        root
    };
    let (a, b) = (mk("a"), mk("b"));

    // the built-in tool
    let mut sa = open(&a);
    sa.docs_mut().open("assets/scenes/main.scene.ron").unwrap();
    let spec = ArraySpec {
        shape,
        plane,
        name: None,
        numbering: numbering.and_then(|n| Numbering::parse(n, By::Col)),
        start: 0,
        row_start: 0,
        origin: [-1.0, 4.0, 0.0],
    };
    array_oracle::make(
        sa.docs_mut()
            .get_mut("assets/scenes/main.scene.ron")
            .unwrap(),
        "enemy",
        &spec,
    )
    .unwrap();
    let want = sa
        .docs()
        .get("assets/scenes/main.scene.ron")
        .unwrap()
        .text()
        .to_string();

    // the extension
    let mut sb = open(&b);
    sb.docs_mut().open("assets/scenes/main.scene.ron").unwrap();
    let dir = seed("prism.array-tool");
    let mut h = ExtHost::new();
    h.sync(&b, &[mount(&dir)], &Settings::default());
    let e = h.get("prism.array-tool").unwrap();
    assert_eq!(e.status, Status::Active, "{:?}", e.problems);
    let call = |h: &mut ExtHost, s: &mut Session, f: &str, args: &[Value]| {
        let mut en = Env {
            session: s,
            selection: vec!["enemy".to_string()],
            selection_changed: false,
        };
        h.call(&mut en, "prism.array-tool", f, args, "Array")
            .unwrap_or_else(|e| panic!("{f}: {e}"))
    };
    for (f, v) in steps {
        call(&mut h, &mut sb, f, std::slice::from_ref(v));
    }
    if let Some(n) = numbering {
        call(&mut h, &mut sb, "main::set_number", &[Value::Str(n.into())]);
    }
    // the panel shows the summary
    let r = call(&mut h, &mut sb, "main::build_panel", &[]);
    let tree = r.tree.expect("a tree");
    assert!(
        tree.find("summary").is_some_and(|w| w.text == summary),
        "{:?}",
        tree.find("summary")
    );
    call(&mut h, &mut sb, "main::apply", &[]);
    let got = sb
        .docs()
        .get("assets/scenes/main.scene.ron")
        .unwrap()
        .text()
        .to_string();
    assert_eq!(got, want);
    // and it is one undo step
    assert!(
        sb.docs_mut()
            .get_mut("assets/scenes/main.scene.ron")
            .unwrap()
            .undo()
    );
    assert_eq!(
        sb.docs()
            .get("assets/scenes/main.scene.ron")
            .unwrap()
            .text(),
        LEVEL
    );
}

#[test]
fn the_array_tool_extension_matches_the_builtin_grid() {
    use array_oracle::{Plane, Shape};
    use gobo_host::Value::{Float, Str};
    array_parity(
        Shape::Grid {
            rows: 2,
            cols: 3,
            dx: 1.0,
            dy: -1.0,
        },
        Plane::Xy,
        Some("Enemy.col"),
        &[
            ("main::set_rows", Float(2.0)),
            ("main::set_cols", Float(3.0)),
            ("main::set_dx", Float(1.0)),
            ("main::set_dy", Float(-1.0)),
        ],
        "6 in all",
    );
}

#[test]
fn the_array_tool_extension_matches_the_builtin_circle_arc_and_path() {
    use array_oracle::{Plane, Shape};
    use gobo_host::Value::Float;
    // a full circle on the ground plane
    array_parity(
        Shape::Arc {
            count: 4,
            radius: 2.0,
            start_deg: 0.0,
            sweep_deg: 360.0,
        },
        Plane::Xz,
        None,
        &[
            ("main::set_mode", Float(1.0)),
            ("main::set_count", Float(4.0)),
            ("main::set_radius", Float(2.0)),
            ("main::set_start", Float(0.0)),
            ("main::set_plane", Float(1.0)),
        ],
        "4 in all",
    );
    // half a circle
    array_parity(
        Shape::Arc {
            count: 3,
            radius: 1.5,
            start_deg: 30.0,
            sweep_deg: 180.0,
        },
        Plane::Xy,
        None,
        &[
            ("main::set_mode", Float(2.0)),
            ("main::set_count", Float(3.0)),
            ("main::set_radius", Float(1.5)),
            ("main::set_start", Float(30.0)),
            ("main::set_sweep", Float(180.0)),
        ],
        "3 in all",
    );
}

#[test]
fn the_array_tool_extension_matches_the_builtin_path() {
    use array_oracle::{Plane, Shape};
    use gobo_host::Value::{Float, Str};
    array_parity(
        Shape::Path {
            count: 4,
            points: vec![[3.0, 0.0], [3.0, 4.0]],
        },
        Plane::Xz,
        Some("Enemy.col"),
        &[
            ("main::set_mode", Float(3.0)),
            ("main::set_count", Float(4.0)),
            ("main::set_points", Str("3,0;3,4".into())),
            ("main::set_plane", Float(1.0)),
        ],
        "4 in all",
    );
}

#[test]
fn the_dungeon_generator_is_deterministic_needs_no_other_package_and_is_one_undo_step() {
    use gobo_host::Value;
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let mut s = open(&root);
    let dir = seed("prism.dungeon-gen");
    let mut h = ExtHost::new();
    h.sync(&root, &[mount(&dir)], &Settings::default());
    let e = h.get("prism.dungeon-gen").unwrap();
    assert_eq!(e.status, Status::Active, "{:?}", e.problems);
    let g = e.regs().unwrap().generators[0].clone();
    assert_eq!(g.params.len(), 10);
    let run = |h: &mut ExtHost, s: &mut Session, extra: &[(&str, Value)]| {
        let mut en = Env {
            session: s,
            selection: Vec::new(),
            selection_changed: false,
        };
        let values = extra
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let t0 = Instant::now();
        h.run_generator(&mut en, "prism.dungeon-gen", "dungeon", &values)
            .unwrap_or_else(|e| panic!("generate: {e}"));
        eprintln!("dungeon: {:?}", t0.elapsed());
    };
    let seeded = |seed: i64, name: &str| {
        vec![
            ("seed", Value::Int(seed)),
            ("name", Value::Str(name.into())),
        ]
    };
    run(&mut h, &mut s, &seeded(7, "scenes/d7a"));
    run(&mut h, &mut s, &seeded(7, "scenes/d7b"));
    run(&mut h, &mut s, &seeded(8, "scenes/d8"));
    let read =
        |n: &str| fs::read_to_string(root.join(format!("assets/scenes/{n}.scene.ron"))).unwrap();
    let (a, b, c) = (read("d7a"), read("d7b"), read("d8"));
    // the name is in the file; the same seed makes the same dungeon otherwise
    assert_eq!(a, b);
    assert_ne!(a, c);
    let scene = prism_scene::format::read(&a).unwrap();
    let blocks = |name: &str| {
        scene
            .entities
            .iter()
            .filter(|e| e.name == name && e.component("PrimitiveMesh").is_some())
            .count()
    };
    let (floors, walls) = (blocks("Floor"), blocks("Wall"));
    assert!(floors > 20 && walls > 20, "{floors} floors, {walls} walls");
    // a plain colour on every block: no prefab and no material of a package
    assert!(scene.entities.iter().all(|e| e.instance.is_none()));
    assert!(!a.contains("pkg://") && !a.contains(".mat.ron"));
    assert!(scene.entities.iter().any(|e| e.name == "Start"));
    assert!(scene.entities.iter().any(|e| e.name == "Exit"));
    // each generation is one step of the project history
    assert_eq!(s.project_undo().undo_label(), Some("Generate dungeon"));
    s.undo_assets().unwrap();
    assert!(!root.join("assets/scenes/d8.scene.ron").exists());
    assert!(root.join("assets/scenes/d7b.scene.ron").exists());

    // one entity per tile gives many more entities than strips
    let mut loose = seeded(7, "scenes/d7loose");
    loose.push(("merge", Value::Bool(false)));
    run(&mut h, &mut s, &loose);
    let many = prism_scene::format::read(&read("d7loose")).unwrap();
    assert!(
        many.entities.len() > scene.entities.len() * 2,
        "{} loose against {} strips",
        many.entities.len(),
        scene.entities.len()
    );

    // a prefab goes to prefabs/ with the role Prefab, and can be turned into a different look
    let mut pre = seeded(7, "keep");
    pre.push(("output", Value::Str("Prefab".into())));
    pre.push(("look", Value::Str("Moss".into())));
    run(&mut h, &mut s, &pre);
    let prefab = fs::read_to_string(root.join("assets/prefabs/keep.scene.ron")).unwrap();
    assert!(prefab.contains("role: Prefab"), "{}", &prefab[..200]);
    assert!(prefab.contains("0.28, 0.38, 0.27"), "the Moss floor colour");
    assert_eq!(
        prism_scene::format::read(&prefab).unwrap().role,
        prism_scene::Role::Prefab
    );

    // the panel shows the seed and a summary; its generate button writes the same file
    let mut en = Env {
        session: &mut s,
        selection: Vec::new(),
        selection_changed: false,
    };
    h.call(
        &mut en,
        "prism.dungeon-gen",
        "main::set_seed",
        &[Value::Float(7.0)],
        "Dungeon",
    )
    .unwrap();
    h.call(
        &mut en,
        "prism.dungeon-gen",
        "main::set_name",
        &[Value::Str("scenes/panel".into())],
        "Dungeon",
    )
    .unwrap();
    let r = h
        .call(
            &mut en,
            "prism.dungeon-gen",
            "main::build_panel",
            &[],
            "Dungeon",
        )
        .unwrap();
    let tree = r.tree.expect("a panel");
    assert!(
        tree.find("summary")
            .is_some_and(|w| w.text.contains("rooms")),
        "{:?}",
        tree.find("summary")
    );
    h.call(
        &mut en,
        "prism.dungeon-gen",
        "main::generate",
        &[],
        "Dungeon",
    )
    .unwrap();
    assert_eq!(
        read("panel"),
        a,
        "the panel and the form make the same dungeon"
    );
    // an existing name is never overwritten: the next dungeon gets a number
    h.call(
        &mut en,
        "prism.dungeon-gen",
        "main::generate",
        &[],
        "Dungeon",
    )
    .unwrap();
    assert_eq!(read("panel_2"), a);
}

#[test]
fn the_tile_map_tool_paints_erases_fills_and_every_stroke_is_one_undo_step() {
    use gobo_host::Value::{self, Float, Str};
    use prism_studio_core::ext::api::pointer_value;
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    fs::create_dir_all(root.join("assets/tiles")).unwrap();
    fs::write(
        root.join("assets/tiles/dungeon.tilepalette.ron"),
        "(\n    name: \"Dungeon\",\n    tiles: [\n        ( name: \"Floor\", size: (1.0, 0.2, 1.0), color: (0.4, 0.4, 0.46) ),\n        ( name: \"Wall\", size: (1.0, 2.0, 1.0), color: (0.3, 0.3, 0.36), roughness: 0.9 ),\n        ( name: \"Torch\", size: (0.3, 0.5, 0.3), offset: (0.0, 2.0, 0.0), color: (1.0, 0.6, 0.2), emissive: Some((1.0, 0.5, 0.1)) ),\n    ],\n)\n",
    )
    .unwrap();
    let mut s = open(&root);
    let path = "assets/scenes/main.scene.ron";
    s.docs_mut().open(path).unwrap();
    let dir = seed("prism.tilemap");
    let mut h = ExtHost::new();
    h.sync(&root, &[mount(&dir)], &Settings::default());
    let e = h.get("prism.tilemap").unwrap();
    assert_eq!(e.status, Status::Active, "{:?}", e.problems);
    let regs = e.regs().unwrap().clone();
    assert_eq!(regs.kinds.len(), 1);
    assert_eq!(regs.generators.len(), 1);
    assert_eq!(regs.tools.len(), 1);
    assert_eq!(regs.overlays.len(), 1);
    let call = |h: &mut ExtHost, s: &mut Session, f: &str, args: &[Value]| {
        let mut en = Env {
            session: s,
            selection: Vec::new(),
            selection_changed: false,
        };
        h.call(&mut en, "prism.tilemap", f, args, "Tile map")
            .unwrap_or_else(|e| panic!("{f}: {e}"))
    };
    let text = |s: &Session| s.docs().get(path).unwrap().text().to_string();
    let cells = |s: &Session| -> String {
        let tx = text(s);
        let at = tx.find("cells: \"").map(|i| i + 8);
        match at {
            Some(i) => tx[i..].split('"').next().unwrap().to_string(),
            None => String::new(),
        }
    };
    let ptr = |h: &mut ExtHost, s: &mut Session, kind: &str, x: f32, z: f32, alt: bool| {
        let p = pointer_value(kind, 0, [x, 0.0, z], true, "", false, false, alt);
        call(h, s, "main::pointer", &[p]);
    };
    let stroke = |h: &mut ExtHost, s: &mut Session, a: (f32, f32), b: (f32, f32), alt: bool| {
        ptr(h, s, "down", a.0, a.1, alt);
        ptr(h, s, "move", b.0, b.1, alt);
        ptr(h, s, "up", b.0, b.1, alt);
    };

    // a map with one layer
    call(&mut h, &mut s, "main::add_map", &[]);
    let tx = text(&s);
    assert!(tx.contains("TileMap") && tx.contains("TileLayer"), "{tx}");
    assert_eq!(cells(&s), "");
    let after_add = tx;

    // paint a row of walls: one stroke, one undo step
    call(&mut h, &mut s, "main::set_tile", &[Float(1.0)]);
    stroke(&mut h, &mut s, (0.5, 0.5), (3.5, 0.5), false);
    assert_eq!(cells(&s), "0,0,1;1,0,1;2,0,1;3,0,1");
    assert!(s.docs_mut().get_mut(path).unwrap().undo());
    assert_eq!(text(&s), after_add, "one undo takes the whole stroke back");
    assert!(s.docs_mut().get_mut(path).unwrap().redo());
    assert_eq!(cells(&s), "0,0,1;1,0,1;2,0,1;3,0,1");

    // erase two of them (the Erase tool), then Alt does the same while painting
    call(&mut h, &mut s, "main::set_tool", &[Float(1.0)]);
    stroke(&mut h, &mut s, (1.5, 0.5), (1.5, 0.5), false);
    assert_eq!(cells(&s), "0,0,1;2,0,1;3,0,1");
    call(&mut h, &mut s, "main::set_tool", &[Float(0.0)]);
    stroke(&mut h, &mut s, (3.5, 0.5), (3.5, 0.5), true);
    assert_eq!(cells(&s), "0,0,1;2,0,1");

    // a rectangle of floor, below the row (negative cells too)
    call(&mut h, &mut s, "main::set_tool", &[Float(2.0)]);
    call(&mut h, &mut s, "main::set_tile", &[Float(0.0)]);
    stroke(&mut h, &mut s, (-1.5, 1.5), (1.5, 2.5), false);
    assert_eq!(
        cells(&s),
        "0,0,1;2,0,1;-2,1,0;-1,1,0;0,1,0;1,1,0;-2,2,0;-1,2,0;0,2,0;1,2,0"
    );

    // fill: the connected floor becomes torches; a click on a cell of another kind changes only that region
    call(&mut h, &mut s, "main::set_tool", &[Float(3.0)]);
    call(&mut h, &mut s, "main::set_tile", &[Float(2.0)]);
    ptr(&mut h, &mut s, "down", -0.5, 1.5, false);
    ptr(&mut h, &mut s, "up", -0.5, 1.5, false);
    assert_eq!(
        cells(&s),
        "0,0,1;2,0,1;-2,1,2;-1,1,2;0,1,2;1,1,2;-2,2,2;-1,2,2;0,2,2;1,2,2"
    );
    // filling an empty cell is bounded to a window, not the whole plane
    let before = cells(&s);
    ptr(&mut h, &mut s, "down", 20.5, 20.5, false);
    ptr(&mut h, &mut s, "up", 20.5, 20.5, false);
    let filled = cells(&s);
    assert_ne!(before, filled);
    assert!(filled.split(';').count() < 5000, "bounded");
    assert!(s.docs_mut().get_mut(path).unwrap().undo());
    assert_eq!(cells(&s), before, "the fill is one undo step");

    // a second layer, lifted, and the panel and the overlay build
    call(&mut h, &mut s, "main::add_layer", &[]);
    assert!(text(&s).contains("Layer 1"));
    let panel = call(&mut h, &mut s, "main::build_panel", &[]);
    assert!(panel.tree.is_some());
    call(&mut h, &mut s, "main::draw_overlay", &[]);
    call(&mut h, &mut s, "main::draw", &[]);

    // the palette asset has a thumbnail and an inspector
    let kind = regs.kinds[0].clone();
    let th = call(
        &mut h,
        &mut s,
        &kind.thumbnail.clone().unwrap(),
        &[Str("tiles/dungeon.tilepalette.ron".into())],
    );
    assert!(
        th.tree
            .is_some_and(|t| t.text.contains("3 tiles") || format!("{t:?}").contains("3 tiles"))
    );
}

#[test]
fn the_api_has_an_interface_with_docs_for_the_language_server() {
    let text = prism_studio_core::ext::api::goboi();
    assert!(
        text.contains("fn command("),
        "{}",
        &text[..text.len().min(400)]
    );
    assert!(text.contains("Registers a command"), "the docs are in it");
    assert!(text.contains("struct Pointer"), "the types are in it");
    assert!(text.contains("fn column("), "the ui module is in it");
}

#[test]
fn the_new_package_template_loads_and_its_command_and_panel_work() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let main = prism_studio_core::ext::TEMPLATE_MAIN.replace("{id}", "t.ext");
    let pkg = package(&t.path().join("pkg"), "", &main);
    let mut s = open(&root);
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let regs = h.get("t.ext").unwrap().regs().unwrap().clone();
    assert_eq!(regs.commands.len(), 1);
    assert_eq!(regs.panels.len(), 1);
    let mut en = env(&mut s);
    let tree = h
        .call(&mut en, "t.ext", &regs.panels[0].build, &[], "panel")
        .unwrap()
        .tree;
    assert!(tree.is_some(), "the panel builds a tree");
    let mut en = env(&mut s);
    h.call(&mut en, "t.ext", &regs.commands[0].handler, &[], "Hello")
        .unwrap();
}

#[test]
fn a_generator_whose_package_is_missing_says_which_one() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("demo");
    project(&root);
    let main = r#"
use editor
use math::Vec3

fn activate() {
    editor::generator("g", "Make", "make")
}

fn make() {
    let h = editor::new_scene("G")
    let _i = editor::scene_instance(h, "pkg://prism.absent/prefabs/x.scene.ron", "X", "", Vec3::new(0.0, 0.0, 0.0))
    editor::scene_write(h, "scenes/d.scene.ron", false)
}
"#;
    let pkg = package(&t.path().join("pkg"), "", main);
    let mut s = open(&root);
    let mut h = host(&pkg, &root, &[]);
    active(&h);
    let mut en = env(&mut s);
    let values = std::collections::HashMap::new();
    let err = h
        .run_generator(&mut en, "t.ext", "g", &values.into_iter().collect())
        .expect_err("the package of the prefab is not installed");
    let err = err.to_string();
    assert!(
        err.contains("prism.absent") && err.contains("not installed"),
        "{err}"
    );
    assert!(
        !root.join("assets/scenes/d.scene.ron").exists(),
        "nothing was written"
    );
}
