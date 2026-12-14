//! Editor extensions (K2) through a session: a Gobo VM per extension, the `editor` API over the
//! document manager (one undo step per command), permissions, the budget, hot reload.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use prism_studio_core::ext::{Env, ExtHost, Settings, Status};
use prism_studio_core::pkg::{Package, Permission, PkgMount};
use prism_studio_core::session::{LibraryStatus, Session};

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
