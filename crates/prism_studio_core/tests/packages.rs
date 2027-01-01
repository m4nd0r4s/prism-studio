//! Packages through a session (K1): install, use, update, remove, undo, the lockfile, the assets
//! copied into `assets/packages/<id>/` (and tracked in the catalog with their origin), the read-only
//! script mounts, Make local copy, the script links and a linked dev package.
//! Every test has its own registry (`Session::open_in` with a temp home), never `~/.prism`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use prism_studio_core::kind::kinds;
use prism_studio_core::ops::OpError;
use prism_studio_core::pkg::install::{Op, outdated};
use prism_studio_core::pkg::{Registry, VersionReq};
use prism_studio_core::session::{LibraryStatus, Session};

const SCENE: &str = "(\n  entities: [\n    (name: \"floor\", components: {\"material\": \"packages/t_mats/materials/grid.mat.ron\"}),\n  ],\n)\n";

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/scenes")).unwrap();
    fs::create_dir_all(dir.join("assets/scripts")).unwrap();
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
}

/// A package folder: `files` are `(path, text)`.
fn make_package(
    root: &Path,
    id: &str,
    version: &str,
    depends: &str,
    extra_toml: &str,
    files: &[(&str, &str)],
) -> PathBuf {
    let dir = root.join(format!("src-{id}-{version}"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("package.toml"),
        format!(
            "[package]\nid = \"{id}\"\nversion = \"{version}\"\nname = \"{id}\"\ndescription = \"test\"\ntags = [\"test\"]\nkinds = [\"material-pack\", \"script-library\"]\ndepends = {{ {depends} }}\n{extra_toml}\n[contents]\nassets = \"assets/\"\nscripts = \"scripts/\"\n"
        ),
    )
    .unwrap();
    for (rel, text) in files {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    dir
}

const GRID_MAT: &str =
    "( type: \"grid\", textures: ( base: \"packages/t_mats/textures/grid.png\" ) )\n";

fn mats(root: &Path, version: &str, depends: &str) -> PathBuf {
    make_package(
        root,
        "t.mats",
        version,
        depends,
        "",
        &[
            ("assets/materials/grid.mat.ron", GRID_MAT),
            ("assets/textures/grid.png", "png"),
            ("scripts/steer.gobo", "// steer\n"),
        ],
    )
}

struct Env {
    _t: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    proj: PathBuf,
}

fn env() -> Env {
    let t = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(t.path()).unwrap();
    let proj = root.join("proj");
    fs::create_dir_all(&proj).unwrap();
    project(&proj);
    let home = root.join("home");
    Env {
        _t: t,
        root,
        home,
        proj,
    }
}

impl Env {
    fn publish(&self, dir: &Path) {
        Registry::open(&self.home)
            .unwrap()
            .publish_local(dir)
            .unwrap();
    }

    fn open(&self) -> Session {
        let mut s = Session::open_in(&self.proj, None, Some(self.home.clone())).unwrap();
        assert_eq!(
            s.wait_library(Duration::from_secs(30)),
            LibraryStatus::Ready
        );
        s
    }
}

fn install(s: &mut Session, id: &str) -> Vec<String> {
    let plan = s
        .pkg_plan(&Op::Install {
            id: id.into(),
            req: None,
        })
        .unwrap();
    let names = plan.changes.iter().map(|c| c.describe()).collect();
    s.pkg_apply(&plan).unwrap();
    names
}

#[test]
fn install_copies_the_assets_into_the_project_and_scenes_reference_them() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    let made = install(&mut s, "t.mats");
    assert_eq!(made, ["t.mats 1.0.0 (new)"]);

    // Prism.toml asks, prism.lock pins
    let manifest = fs::read_to_string(e.proj.join("Prism.toml")).unwrap();
    assert!(
        manifest.contains("[packages]") && manifest.contains("\"t.mats\" = \"^1.0.0\""),
        "{manifest}"
    );
    let lock = fs::read_to_string(e.proj.join("prism.lock")).unwrap();
    assert!(
        lock.contains("id = \"t.mats\"") && lock.contains("hash = \"sha256:"),
        "{lock}"
    );

    // the assets are files of the project, in assets/packages/<id>/, with the kinds of their files
    let mat = "packages/t_mats/materials/grid.mat.ron";
    assert_eq!(
        fs::read_to_string(e.proj.join("assets").join(mat)).unwrap(),
        GRID_MAT
    );
    assert!(
        e.proj
            .join("assets/packages/t_mats/textures/grid.png")
            .is_file()
    );
    s.with_library(|l| {
        assert_eq!(l.get(mat).unwrap().kind, kinds::MATERIAL);
        assert!(l.get("packages/t_mats/textures/grid.png").is_some());
        assert_eq!(l.children("packages").dirs, ["t_mats"]);
        assert_eq!(
            l.children("packages/t_mats").dirs,
            ["materials", "textures"]
        );
        // the scene references a material of the package and it resolves, like any project file
        let deps = l.index().dependencies_of("scenes/main.scene.ron");
        assert!(
            deps.iter().any(|d| d.target == mat && d.resolved),
            "{deps:?}"
        );
        // and the package's own material references its texture
        let inner = l.index().dependencies_of(mat);
        assert!(
            inner
                .iter()
                .any(|d| d.target == "packages/t_mats/textures/grid.png" && d.resolved)
        );
        assert_eq!(l.index().referrers_of(mat), ["scenes/main.scene.ron"]);
        // the catalog knows each copy and where it came from
        let (_, entry) = l.catalog().by_path(mat).unwrap();
        let origin = entry.origin.as_ref().expect("an origin");
        assert_eq!(
            (origin.package.as_str(), origin.version.as_str()),
            ("t.mats", "1.0.0")
        );
        assert_eq!(origin.source, entry.hash);
        assert!(
            l.catalog()
                .by_path("packages/t_mats/textures/grid.png")
                .is_some()
        );
        // there is no pkg:// asset: Prism only sees project paths
        assert!(l.get("pkg://t.mats/materials/grid.mat.ron").is_none());
        assert!(!l.children("").dirs.iter().any(|d| d == "pkg://t.mats"));
    })
    .unwrap();

    // the copy is an ordinary asset: it opens editable and can be renamed
    let abs = s.project().resolve_asset(mat).unwrap();
    let key = s.docs_mut().open(&abs).unwrap();
    assert!(s.docs().get(&key).unwrap().read_only().is_none());
    s.rename_asset(mat, "x.mat.ron").unwrap();

    // the package's Gobo modules are the one thing still mounted, read-only, for browsing
    let script = "pkg://t.mats/scripts/steer.gobo";
    s.with_library(|l| assert!(l.get(script).is_some()))
        .unwrap();
    for r in [
        s.rename_asset(script, "x.gobo").map(|_| ()),
        s.delete_assets(&[script.to_string()]).map(|_| ()),
        s.create_folder("pkg://t.mats/scripts", "new").map(|_| ()),
    ] {
        assert!(matches!(r, Err(OpError::ReadOnly(_))), "{r:?}");
    }
}

#[test]
fn an_install_is_one_undoable_step_of_the_project_history() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    install(&mut s, "t.mats");
    assert_eq!(
        s.undo_project_label().as_deref(),
        Some("Install t.mats 1.0.0")
    );
    assert!(
        s.timeline()
            .iter()
            .any(|t| t.label == "Install t.mats 1.0.0")
    );
    s.undo_assets().unwrap();
    assert!(s.project().packages().is_empty());
    assert!(
        !fs::read_to_string(e.proj.join("Prism.toml"))
            .unwrap()
            .contains("packages")
    );
    assert!(!e.proj.join("prism.lock").exists());
    assert!(
        !e.proj.join("assets/packages").exists(),
        "the copies and their folders are gone"
    );
    s.with_library(|l| {
        assert!(l.get("packages/t_mats/materials/grid.mat.ron").is_none());
        assert!(
            l.catalog()
                .by_path("packages/t_mats/materials/grid.mat.ron")
                .is_none()
        );
        // the scene's reference is dangling again, not gone
        assert!(!l.index().dependencies_of("scenes/main.scene.ron")[0].resolved);
    })
    .unwrap();
    s.redo_assets().unwrap();
    assert_eq!(s.project().packages().len(), 1);
    s.with_library(|l| {
        assert!(l.get("packages/t_mats/materials/grid.mat.ron").is_some());
        assert!(
            l.catalog()
                .by_path("packages/t_mats/materials/grid.mat.ron")
                .unwrap()
                .1
                .origin
                .is_some()
        );
    })
    .unwrap();
}

#[test]
fn the_lockfile_is_deterministic_and_installing_twice_changes_nothing() {
    let a = env();
    let b = env();
    for e in [&a, &b] {
        e.publish(&mats(&e.root, "1.0.0", ""));
        e.publish(&make_package(
            &e.root,
            "t.other",
            "0.3.0",
            "",
            "",
            &[("assets/o.txt", "o"), ("scripts/o.gobo", "//")],
        ));
    }
    let (mut sa, mut sb) = (a.open(), b.open());
    install(&mut sa, "t.mats");
    install(&mut sa, "t.other");
    install(&mut sb, "t.other");
    install(&mut sb, "t.mats");
    let la = fs::read_to_string(a.proj.join("prism.lock")).unwrap();
    let lb = fs::read_to_string(b.proj.join("prism.lock")).unwrap();
    assert_eq!(la, lb, "the order of the installs does not matter");
    let ma = fs::read_to_string(a.proj.join("Prism.toml")).unwrap();
    assert!(
        ma.find("t.mats").unwrap() < ma.find("t.other").unwrap(),
        "[packages] is sorted"
    );
    // planning an install of what is installed is an error, an update is a no-op
    assert!(
        sa.pkg_plan(&Op::Install {
            id: "t.mats".into(),
            req: None
        })
        .is_err()
    );
    assert!(sa.pkg_plan(&Op::Update { id: None }).unwrap().is_noop());
    // the lock is read back and written again as the same bytes
    let lock = prism_studio_core::pkg::Lock::load(&a.proj).unwrap();
    assert_eq!(lock.to_text(), la);
}

#[test]
fn dependencies_come_with_a_package_and_go_with_it() {
    let e = env();
    e.publish(&make_package(
        &e.root,
        "t.base",
        "1.0.0",
        "",
        "",
        &[("assets/b.txt", "b"), ("scripts/b.gobo", "//")],
    ));
    e.publish(&mats(&e.root, "1.0.0", "\"t.base\" = \"^1\""));
    let mut s = e.open();
    let made = install(&mut s, "t.mats");
    assert_eq!(made, ["t.base 1.0.0 (new)", "t.mats 1.0.0 (new)"]);
    let manifest = fs::read_to_string(e.proj.join("Prism.toml")).unwrap();
    assert!(
        manifest.contains("t.mats") && !manifest.contains("t.base"),
        "only what was asked for: {manifest}"
    );
    assert_eq!(s.project().packages().len(), 2);
    // the dependency alone cannot be removed
    let err = s
        .pkg_plan(&Op::Remove {
            id: "t.base".into(),
        })
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("another package needs it") || err.contains("needs"),
        "{err}"
    );
    // removing the package takes its dependency along
    let plan = s
        .pkg_plan(&Op::Remove {
            id: "t.mats".into(),
        })
        .unwrap();
    assert_eq!(plan.changes.len(), 2);
    s.pkg_apply(&plan).unwrap();
    assert!(s.project().packages().is_empty());
    assert!(
        !e.proj.join("prism.lock").exists(),
        "no packages, no lockfile"
    );
    assert!(
        !fs::read_to_string(e.proj.join("Prism.toml"))
            .unwrap()
            .contains("packages")
    );
}

#[test]
fn update_moves_to_the_newest_allowed_and_install_does_not() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    install(&mut s, "t.mats");
    let reg = Registry::open(&e.home).unwrap();
    assert!(outdated(s.project(), &reg).is_empty());
    // 1.1.0 and 2.0.0 are published
    let newer = mats(&e.root, "1.1.0", "");
    fs::write(newer.join("assets/textures/grid.png"), "png2").unwrap();
    e.publish(&newer);
    let v2 = mats(&e.root, "2.0.0", "");
    fs::write(v2.join("assets/textures/grid.png"), "png3").unwrap();
    e.publish(&v2);
    let reg = Registry::open(&e.home).unwrap();
    let out = outdated(s.project(), &reg);
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].available.to_string(),
        "1.1.0",
        "^1.0.0 does not reach 2.0.0"
    );
    let plan = s
        .pkg_plan(&Op::Update {
            id: Some("t.mats".into()),
        })
        .unwrap();
    assert_eq!(plan.label, "Update t.mats 1.0.0 to 1.1.0");
    s.pkg_apply(&plan).unwrap();
    assert!(
        fs::read_to_string(e.proj.join("prism.lock"))
            .unwrap()
            .contains("version = \"1.1.0\"")
    );
    // the requirement in Prism.toml is untouched
    assert!(
        fs::read_to_string(e.proj.join("Prism.toml"))
            .unwrap()
            .contains("^1.0.0")
    );
    let tex = e.proj.join("assets/packages/t_mats/textures/grid.png");
    assert_eq!(fs::read_to_string(&tex).unwrap(), "png2");
    // the catalog follows: the version of the origin is the new one
    s.with_library(|l| {
        let o = l
            .catalog()
            .by_path("packages/t_mats/textures/grid.png")
            .unwrap()
            .1
            .origin
            .clone()
            .unwrap();
        assert_eq!(o.version, "1.1.0");
    })
    .unwrap();
    s.undo_assets().unwrap();
    assert_eq!(fs::read_to_string(&tex).unwrap(), "png");
    assert!(
        fs::read_to_string(e.proj.join("prism.lock"))
            .unwrap()
            .contains("version = \"1.0.0\"")
    );
}

#[test]
fn a_bad_package_and_a_runtime_package_without_its_crate_are_refused_with_the_reason() {
    let e = env();
    let mut reg = Registry::open(&e.home).unwrap();
    // invalid: wrong id, missing contents
    let bad = e.root.join("bad");
    fs::create_dir_all(&bad).unwrap();
    fs::write(
        bad.join("package.toml"),
        "[package]\nid = \"Bad\"\nversion = \"1\"\nkinds = [\"ui-kit\"]\n",
    )
    .unwrap();
    let err = reg.publish_local(&bad).unwrap_err().to_string();
    assert!(
        err.contains("not a valid package")
            && err.contains("publisher.name")
            && err.contains("version"),
        "{err}"
    );
    // not a package at all
    let err = reg.publish_local(&e.root).unwrap_err().to_string();
    assert!(err.contains("package.toml"), "{err}");
    // a code kind
    let tool = e.root.join("tool");
    fs::create_dir_all(tool.join("scripts")).unwrap();
    fs::write(tool.join("scripts/t.gobo"), "//").unwrap();
    fs::write(
        tool.join("package.toml"),
        "[package]\nid = \"t.tool\"\nversion = \"0.1.0\"\nkinds = [\"runtime\"]\n[contents]\nscripts = \"scripts/\"\nrust = \"scripts/\"\n",
    )
    .unwrap();
    let err = reg.publish_local(&tool).unwrap_err().to_string();
    assert!(
        err.contains("Cargo.toml") && err.contains("runtime"),
        "a runtime package needs its crate: {err}"
    );
    let s = e.open();
    let err = s.pkg_plan(&Op::Link { dir: tool }).unwrap_err().to_string();
    assert!(err.contains("Cargo.toml"), "{err}");
    // nothing is in the registry, so there is nothing to install
    let err = s
        .pkg_plan(&Op::Install {
            id: "t.tool".into(),
            req: None,
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("no package `t.tool`"), "{err}");
    // a requirement of another Prism
    let old = make_package(
        &e.root,
        "t.old",
        "1.0.0",
        "",
        "requires = { prism = \"^0.4\" }",
        &[("assets/a", "1"), ("scripts/a.gobo", "//")],
    );
    e.publish(&old);
    let s = e.open();
    let err = s
        .pkg_plan(&Op::Install {
            id: "t.old".into(),
            req: None,
        })
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("requires Prism ^0.4") && err.contains("0.9"),
        "{err}"
    );
}

#[test]
fn make_local_copy_copies_a_script_library_folder_into_the_project() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    install(&mut s, "t.mats");
    let applied = s
        .make_local_copy(&["pkg://t.mats/scripts".into()], "mine")
        .unwrap();
    assert_eq!(applied.moved, 1);
    assert!(e.proj.join("assets/mine/mats/steer.gobo").is_file());
    // the copy is an ordinary, editable, catalogued asset; the package is untouched
    s.with_library(|l| {
        assert!(l.get("mine/mats/steer.gobo").is_some());
        assert!(l.get("pkg://t.mats/scripts/steer.gobo").is_some());
        assert!(l.catalog().by_path("mine/mats/steer.gobo").is_some());
    })
    .unwrap();
    // nothing is overwritten
    let err = s
        .make_local_copy(&["pkg://t.mats/scripts".into()], "mine")
        .unwrap_err();
    assert!(matches!(err, OpError::Exists(_)), "{err:?}");
    s.undo_assets().unwrap();
    assert!(!e.proj.join("assets/mine/mats/steer.gobo").exists());
    // a project file is not a package file
    assert!(
        s.make_local_copy(&["scenes/main.scene.ron".into()], "mine")
            .is_err()
    );
}

#[test]
fn script_libraries_are_linked_into_the_scripts_root_so_use_finds_them() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    install(&mut s, "t.mats");
    let link = e.proj.join("assets/scripts/pkg/t_mats");
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(
        link.join("steer.gobo").is_file(),
        "`use pkg::t_mats::steer`"
    );
    let ignore = fs::read_to_string(e.proj.join(".gitignore")).unwrap();
    assert!(ignore.contains("assets/scripts/pkg/"), "{ignore}");
    // Gobo sees it as a module of the project
    let srcs = gobo_core::project::discover(&e.proj.join("assets/scripts")).unwrap();
    assert!(
        srcs.iter().any(|m| m.module == "pkg::t_mats::steer"),
        "{:?}",
        srcs.iter().map(|m| &m.module).collect::<Vec<_>>()
    );
    // removal takes the link away and leaves the user's own scripts alone
    fs::write(e.proj.join("assets/scripts/mine.gobo"), "//").unwrap();
    let plan = s
        .pkg_plan(&Op::Remove {
            id: "t.mats".into(),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(!e.proj.join("assets/scripts/pkg").exists());
    assert!(e.proj.join("assets/scripts/mine.gobo").is_file());
}

#[test]
fn a_linked_dev_package_is_copied_on_link_and_again_on_update() {
    let e = env();
    let dev = mats(&e.root, "0.1.0", "");
    let mut s = e.open();
    let plan = s.pkg_plan(&Op::Link { dir: dev.clone() }).unwrap();
    assert_eq!(plan.label, "Link dev package src-t.mats-0.1.0");
    s.pkg_apply(&plan).unwrap();
    let manifest = fs::read_to_string(e.proj.join("Prism.toml")).unwrap();
    assert!(
        manifest.contains("path = \"../src-t.mats-0.1.0\""),
        "{manifest}"
    );
    let lock = fs::read_to_string(e.proj.join("prism.lock")).unwrap();
    assert!(
        lock.contains("path = ") && !lock.contains("hash ="),
        "a linked package has no hash: {lock}"
    );
    assert!(s.project().packages()[0].linked);
    let tex = e.proj.join("assets/packages/t_mats/textures/grid.png");
    assert_eq!(fs::read_to_string(&tex).unwrap(), "png");
    // a change in the dev folder reaches the project on `update`, a file added too; an edit of
    // the project's copy is kept
    fs::write(dev.join("assets/textures/grid.png"), "changed").unwrap();
    fs::write(dev.join("assets/textures/new.png"), "new").unwrap();
    let plan = s
        .pkg_plan(&Op::Update {
            id: Some("t.mats".into()),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert_eq!(fs::read_to_string(&tex).unwrap(), "changed");
    assert_eq!(
        fs::read_to_string(e.proj.join("assets/packages/t_mats/textures/new.png")).unwrap(),
        "new"
    );
    fs::write(&tex, "mine").unwrap();
    fs::write(dev.join("assets/textures/grid.png"), "changed again").unwrap();
    let plan = s
        .pkg_plan(&Op::Update {
            id: Some("t.mats".into()),
        })
        .unwrap();
    assert!(
        plan.notes.iter().any(|n| n.contains("grid.png was edited")),
        "{:?}",
        plan.notes
    );
    s.pkg_apply(&plan).unwrap();
    assert_eq!(fs::read_to_string(&tex).unwrap(), "mine");
    // it can be removed again: the copy you did not change goes, the edited one stays
    let plan = s
        .pkg_plan(&Op::Remove {
            id: "t.mats".into(),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(s.project().packages().is_empty());
    assert!(
        !e.proj
            .join("assets/packages/t_mats/textures/new.png")
            .exists()
    );
    assert_eq!(fs::read_to_string(&tex).unwrap(), "mine");
}

#[test]
fn a_linked_package_does_not_bring_back_a_file_that_was_deleted() {
    let e = env();
    let dev = mats(&e.root, "0.1.0", "");
    let mut s = e.open();
    let plan = s.pkg_plan(&Op::Link { dir: dev.clone() }).unwrap();
    s.pkg_apply(&plan).unwrap();
    let tex = e.proj.join("assets/packages/t_mats/textures/grid.png");
    // deleted in the Studio: the catalog forgets it too
    s.delete_assets(&["packages/t_mats/textures/grid.png".into()])
        .unwrap();
    assert!(!tex.exists());
    fs::write(dev.join("assets/textures/new.png"), "new").unwrap();
    let update = Op::Update {
        id: Some("t.mats".into()),
    };
    let plan = s.pkg_plan(&update).unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(!tex.exists(), "the person deleted it");
    assert!(
        e.proj
            .join("assets/packages/t_mats/textures/new.png")
            .is_file()
    );
    assert!(s.pkg_plan(&update).unwrap().is_noop());
    // removed and linked again: everything is there again
    let plan = s
        .pkg_plan(&Op::Remove {
            id: "t.mats".into(),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(!e.proj.join(".prism/linked/t_mats.json").exists());
    let plan = s.pkg_plan(&Op::Link { dir: dev }).unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(tex.is_file());
}

/// Polls the session until `done`, as the Studio does each frame.
fn poll_until(s: &mut Session, what: &str, done: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        s.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_change_in_a_linked_package_reaches_the_project_while_the_studio_is_open() {
    let e = env();
    let dev = mats(&e.root, "0.1.0", "");
    e.publish(&make_package(
        &e.root,
        "t.other",
        "1.0.0",
        "",
        "",
        &[("assets/a.png", "a"), ("scripts/a.gobo", "//")],
    ));
    let mut s = e.open();
    install(&mut s, "t.other");
    let plan = s.pkg_plan(&Op::Link { dir: dev.clone() }).unwrap();
    s.pkg_apply(&plan).unwrap();
    let at = |rel: &str| e.proj.join("assets/packages/t_mats").join(rel);
    let read = |rel: &str| fs::read_to_string(at(rel)).unwrap_or_default();
    std::thread::sleep(Duration::from_millis(300));

    fs::write(dev.join("assets/textures/grid.png"), "changed").unwrap();
    fs::create_dir_all(dev.join("assets/fx")).unwrap();
    fs::write(dev.join("assets/fx/new.png"), "new").unwrap();
    poll_until(&mut s, "the copies follow", || {
        read("textures/grid.png") == "changed" && read("fx/new.png") == "new"
    });
    // an edit of the copy is kept, a file the package drops goes, other packages are not touched
    fs::write(at("textures/grid.png"), "mine").unwrap();
    fs::write(dev.join("assets/textures/grid.png"), "changed again").unwrap();
    fs::remove_file(dev.join("assets/fx/new.png")).unwrap();
    poll_until(&mut s, "the dropped file goes", || {
        !at("fx/new.png").exists()
    });
    assert_eq!(read("textures/grid.png"), "mine");
    assert!(e.proj.join("assets/packages/t_other/a.png").is_file());
}

#[test]
fn undo_of_a_link_takes_the_live_copies_back_too() {
    let e = env();
    let dev = mats(&e.root, "0.1.0", "");
    let mut s = e.open();
    let plan = s.pkg_plan(&Op::Link { dir: dev.clone() }).unwrap();
    s.pkg_apply(&plan).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    fs::write(dev.join("assets/textures/grid.png"), "changed").unwrap();
    fs::write(dev.join("assets/textures/new.png"), "new").unwrap();
    let dir = e.proj.join("assets/packages/t_mats/textures");
    poll_until(&mut s, "the copies follow", || {
        fs::read_to_string(dir.join("grid.png")).unwrap_or_default() == "changed"
            && dir.join("new.png").is_file()
    });
    s.undo_assets().unwrap();
    assert!(!e.proj.join("assets/packages").exists());
    assert!(s.project().packages().is_empty());
}

#[test]
fn a_fresh_checkout_restores_the_cache_from_the_lock() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    install(&mut s, "t.mats");
    drop(s);
    // another machine: same project files, an empty cache, the registry has the archive
    let cache = e.home.join("packages");
    fs::remove_dir_all(&cache).unwrap();
    let s = e.open();
    assert!(
        s.project().packages()[0].problem.is_some(),
        "not installed here yet"
    );
    let reg = s.pkg_registry().unwrap();
    let fetched = prism_studio_core::pkg::install::restore(s.project(), &reg).unwrap();
    assert_eq!(fetched, ["t.mats 1.0.0"]);
    drop(s);
    let s = e.open();
    assert!(s.project().packages()[0].problem.is_none());
    // a lock that disagrees with the registry is refused
    let lock = fs::read_to_string(e.proj.join("prism.lock")).unwrap();
    let bad = lock.replace("sha256:", "sha256:00");
    fs::write(e.proj.join("prism.lock"), bad).unwrap();
    let reg = s.pkg_registry().unwrap();
    let err = prism_studio_core::pkg::install::restore(s.project(), &reg)
        .unwrap_err()
        .to_string();
    assert!(err.contains("prism.lock pins"), "{err}");
    let _ = VersionReq::any();
}

// ---- runtime packages (K3) ---------------------------------------------------------------------

/// A runtime package `t.rt`: a crate `t_rt` with a dependency of its own, and a Gobo library file.
fn runtime(root: &Path, version: &str, requires: &str) -> PathBuf {
    let tag: u32 = requires.bytes().map(u32::from).sum();
    let dir = root.join(format!("src-t.rt-{version}-{tag}"));
    fs::create_dir_all(dir.join("crate/src")).unwrap();
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(
        dir.join("package.toml"),
        format!(
            "[package]\nid = \"t.rt\"\nversion = \"{version}\"\nname = \"rt\"\ndescription = \"test\"\ntags = [\"test\"]\nkinds = [\"runtime\"]\n{requires}\n[contents]\nscripts = \"scripts/\"\nrust = \"crate/\"\n"
        ),
    )
    .unwrap();
    fs::write(
        dir.join("crate/Cargo.toml"),
        "[package]\nname = \"t_rt\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nbevy = \"0.20\"\nserde = \"1\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("crate/src/lib.rs"),
        "#[derive(Default)]\npub struct PrismPackagePlugin;\n",
    )
    .unwrap();
    fs::write(dir.join("scripts/lib.gobo"), "// t.rt\n").unwrap();
    dir
}

#[test]
fn a_runtime_package_regenerates_the_crate_is_confirmed_and_goes_cleanly() {
    use prism_studio_core::pkg::native;
    let e = env();
    e.publish(&runtime(&e.root, "1.0.0", ""));
    let mut s = e.open();
    let gen_dir = e.proj.join(native::GEN_DIR);

    // the plan says what runs natively, brings the generated crate and asks for a rebuild
    let plan = s
        .pkg_plan(&Op::Install {
            id: "t.rt".into(),
            req: None,
        })
        .unwrap();
    assert!(plan.rebuild);
    assert_eq!(plan.native.len(), 1);
    let said = plan.native[0].lines().join("\n");
    assert!(
        said.contains("runs native code in your game")
            && said.contains("t_rt")
            && said.contains("serde 1"),
        "{said}"
    );
    assert!(
        plan.files
            .iter()
            .any(|f| f.path == gen_dir.join("Cargo.toml")),
        "the generated crate is part of the plan (and so of the history step)"
    );
    // nothing was written by planning
    assert!(!gen_dir.join("Cargo.toml").exists());

    s.pkg_apply(&plan).unwrap();
    let cargo = fs::read_to_string(gen_dir.join("Cargo.toml")).unwrap();
    assert!(
        cargo.contains("t_rt = { path = ") && cargo.contains("/crate\" }"),
        "{cargo}"
    );
    let lib = fs::read_to_string(gen_dir.join("src/lib.rs")).unwrap();
    assert!(
        lib.contains("pub struct PrismPackagesPlugin") && lib.contains("t_rt::PrismPackagePlugin"),
        "{lib}"
    );
    let ignore = fs::read_to_string(e.proj.join(".gitignore")).unwrap();
    assert!(ignore.lines().any(|l| l == ".prism/gen/"), "{ignore}");
    // the game has not opted in: the session says how
    assert!(
        s.native_notice()
            .is_some_and(|n| n.contains("PrismPackagesPlugin")),
        "{:?}",
        s.native_notice()
    );
    assert!(!native::wiring(&e.proj).complete());
    fs::write(
        e.proj.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[dependencies]\nprism_packages = { path = \".prism/gen/prism_packages\" }\n\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        e.proj.join("src/main.rs"),
        "fn main() { App::new().add_plugins(prism_packages::PrismPackagesPlugin); }\n",
    )
    .unwrap();
    assert!(native::wiring(&e.proj).complete());

    // the Gobo library is linked for `use pkg::t_rt::lib`
    assert!(e.proj.join("assets/scripts/pkg/t_rt/lib.gobo").is_file());

    // the lock's hash covers the Rust sources: a changed line is a mismatch `prism check` names
    let lock = fs::read_to_string(e.proj.join("prism.lock")).unwrap();
    assert!(lock.contains("id = \"t.rt\"") && lock.contains("hash = \"sha256:"));
    let reg = Registry::open(&e.home).unwrap();
    let cache = reg.cache_dir("t.rt", &"1.0.0".parse().unwrap());
    let reg_kinds = prism_studio_core::kind::KindRegistry::builtin();
    let check = |home: &Path| {
        let mut p = prism_studio_core::project::Project::open(&e.proj).unwrap();
        p.set_registry_home(Some(home.to_path_buf()));
        p.reload_packages();
        prism_studio_core::check::check_project(&p, &reg_kinds)
    };
    let clean = check(&e.home);
    assert!(
        !clean.problems.iter().any(|p| p.code == "packages/hash"),
        "{:?}",
        clean.problems
    );
    let src = cache.join("crate/src/lib.rs");
    let was = fs::read_to_string(&src).unwrap();
    // (the cache is read-only)
    let mut perm = fs::metadata(&src).unwrap().permissions();
    {
        use std::os::unix::fs::PermissionsExt;
        perm.set_mode(perm.mode() | 0o200);
    }
    fs::set_permissions(&src, perm).unwrap();
    fs::write(&src, format!("{was}// edited\n")).unwrap();
    let dirty = check(&e.home);
    assert!(
        dirty.problems.iter().any(|p| p.code == "packages/hash"),
        "a changed Rust file is not what the lock pins: {:?}",
        dirty.problems
    );
    fs::write(&src, was).unwrap();

    // removing it regenerates an empty crate (the game still builds) and takes the link away
    let plan = s.pkg_plan(&Op::Remove { id: "t.rt".into() }).unwrap();
    assert!(plan.rebuild);
    s.pkg_apply(&plan).unwrap();
    let cargo = fs::read_to_string(gen_dir.join("Cargo.toml")).unwrap();
    assert!(!cargo.contains("t_rt"), "{cargo}");
    let lib = fs::read_to_string(gen_dir.join("src/lib.rs")).unwrap();
    assert!(
        lib.contains("pub struct PrismPackagesPlugin") && !lib.contains("t_rt"),
        "{lib}"
    );
    assert!(!e.proj.join("assets/scripts/pkg/t_rt").exists());
    // and one undo step brings the crate back, with the lock
    s.undo_assets().unwrap();
    let cargo = fs::read_to_string(gen_dir.join("Cargo.toml")).unwrap();
    assert!(cargo.contains("t_rt = { path = "), "{cargo}");
    assert!(
        fs::read_to_string(e.proj.join("prism.lock"))
            .unwrap()
            .contains("t.rt")
    );
}

#[test]
fn a_runtime_package_for_another_bevy_gobo_or_prism_is_refused_with_the_versions() {
    let e = env();
    let mut s = e.open();
    for (n, (requires, id, needle)) in [
        (
            "requires = { bevy = \"^0.19\" }",
            "t.rt",
            "requires Bevy ^0.19",
        ),
        (
            "requires = { gobo = \"^9.0\" }",
            "t.rt",
            "requires Gobo ^9.0",
        ),
        (
            "requires = { prism = \"^7.0\" }",
            "t.rt",
            "requires Prism ^7.0",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // a fresh registry per case: the same id and version with other requirements
        let home = e.root.join(format!("home-{n}"));
        Registry::open(&home)
            .unwrap()
            .publish_local(&runtime(&e.root, "1.0.0", requires))
            .unwrap();
        let other = Session::open_in(&e.proj, None, Some(home)).unwrap();
        let err = other
            .pkg_plan(&Op::Install {
                id: id.into(),
                req: None,
            })
            .unwrap_err()
            .to_string();
        assert!(err.contains(needle), "{needle} in {err}");
    }
    let _ = &mut s;
}

/// A package that copies files into the project (`[contents] project`).
fn with_project(root: &Path, version: &str, body: &str) -> PathBuf {
    let dir = root.join(format!("src-t.proj-{version}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("project/materials/pack")).unwrap();
    fs::write(
        dir.join("package.toml"),
        format!(
            "[package]\nid = \"t.proj\"\nversion = \"{version}\"\nname = \"t.proj\"\ndescription = \"test\"\ntags = [\"test\"]\nkinds = [\"material-pack\"]\n[contents]\nproject = \"project/\"\n"
        ),
    )
    .unwrap();
    fs::write(dir.join("project/materials/pack/a.wesl"), body).unwrap();
    fs::write(
        dir.join("project/materials/pack/a.mat.ron"),
        "( shader: \"materials/pack/a.wesl\" )\n",
    )
    .unwrap();
    dir
}

#[test]
fn project_files_are_copied_on_install_kept_when_edited_and_taken_away_on_removal() {
    let e = env();
    e.publish(&with_project(&e.root, "1.0.0", "// one\n"));
    let mut s = e.open();
    let wesl = e.proj.join("assets/materials/pack/a.wesl");
    let mat = e.proj.join("assets/materials/pack/a.mat.ron");

    // install: the files are in the project, one undoable step
    install(&mut s, "t.proj");
    assert_eq!(fs::read_to_string(&wesl).unwrap(), "// one\n");
    assert!(mat.is_file());
    // the files are tracked in the catalog like any asset the Studio makes
    let catalog =
        |e: &Env| fs::read_to_string(e.proj.join("assets/catalog.ron")).unwrap_or_default();
    assert!(
        catalog(&e).contains("materials/pack/a.mat.ron")
            && catalog(&e).contains("materials/pack/a.wesl"),
        "{}",
        catalog(&e)
    );
    // undo takes the files and the folder away; redo brings them back
    s.undo_assets().unwrap();
    assert!(!wesl.exists() && !e.proj.join("assets/materials/pack").exists());
    assert!(!catalog(&e).contains("materials/pack/a.wesl"));
    s.redo_assets().unwrap();
    assert_eq!(fs::read_to_string(&wesl).unwrap(), "// one\n");
    assert!(catalog(&e).contains("materials/pack/a.wesl"));

    // an update replaces an unchanged file and keeps an edited one
    fs::write(
        &mat,
        "( shader: \"materials/pack/a.wesl\", edited: true )\n",
    )
    .unwrap();
    e.publish(&with_project(&e.root, "1.1.0", "// two\n"));
    let plan = s
        .pkg_plan(&Op::Update {
            id: Some("t.proj".into()),
        })
        .unwrap();
    assert!(
        plan.notes
            .iter()
            .any(|n| n.contains("a.mat.ron was edited")),
        "{:?}",
        plan.notes
    );
    s.pkg_apply(&plan).unwrap();
    assert_eq!(fs::read_to_string(&wesl).unwrap(), "// two\n");
    assert!(fs::read_to_string(&mat).unwrap().contains("edited: true"));

    // removal takes the unchanged file away and keeps the edited one
    let plan = s
        .pkg_plan(&Op::Remove {
            id: "t.proj".into(),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(!wesl.exists());
    assert!(!catalog(&e).contains("materials/pack/a.wesl"));
    assert!(mat.is_file(), "an edited file is the person's now");
    s.undo_assets().unwrap();
    assert_eq!(fs::read_to_string(&wesl).unwrap(), "// two\n");
}

#[test]
fn a_project_file_that_the_project_already_has_is_not_replaced() {
    let e = env();
    fs::create_dir_all(e.proj.join("assets/materials/pack")).unwrap();
    fs::write(e.proj.join("assets/materials/pack/a.wesl"), "// mine\n").unwrap();
    e.publish(&with_project(&e.root, "1.0.0", "// one\n"));
    let s = e.open();
    let plan = s
        .pkg_plan(&Op::Install {
            id: "t.proj".into(),
            req: None,
        })
        .unwrap();
    assert!(
        plan.notes
            .iter()
            .any(|n| n.contains("a.wesl already exists"))
    );
    assert!(!plan.files.iter().any(|f| f.path.ends_with("a.wesl")));
    assert!(plan.files.iter().any(|f| f.path.ends_with("a.mat.ron")));
}

#[test]
fn a_copy_the_person_deleted_is_not_brought_back_and_an_old_install_gets_its_files() {
    let e = env();
    e.publish(&mats(&e.root, "1.0.0", ""));
    let mut s = e.open();
    install(&mut s, "t.mats");
    let tex = "packages/t_mats/textures/grid.png";
    let tex_file = e.proj.join("assets").join(tex);
    // deleted in the Studio (the catalog forgets the file)
    s.delete_assets(&[tex.to_string()]).unwrap();
    assert!(!tex_file.exists());
    let newer = mats(&e.root, "1.1.0", "");
    fs::write(newer.join("assets/textures/grid.png"), "png2").unwrap();
    fs::write(newer.join("assets/textures/extra.png"), "x").unwrap();
    e.publish(&newer);
    let plan = s
        .pkg_plan(&Op::Update {
            id: Some("t.mats".into()),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(
        !tex_file.exists(),
        "a file the person deleted stays deleted"
    );
    assert!(
        e.proj
            .join("assets/packages/t_mats/textures/extra.png")
            .is_file(),
        "a file new in the update comes"
    );
    // removal leaves the project clean
    let plan = s
        .pkg_plan(&Op::Remove {
            id: "t.mats".into(),
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert!(!e.proj.join("assets/packages").exists());
    s.with_library(|l| {
        assert!(
            l.catalog()
                .iter()
                .all(|(_, c)| c.origin.is_none() && !c.path.starts_with("packages/"))
        );
    })
    .unwrap();

    // a project that installed before copies existed (an older Studio mounted the assets): the
    // lock has the package, the project has no copies and no origins; `update` copies them
    let mut s = e.open();
    install(&mut s, "t.mats");
    fs::remove_dir_all(e.proj.join("assets/packages")).unwrap();
    let _ = fs::remove_file(e.proj.join("assets/catalog.ron"));
    let s = e.open();
    let plan = s
        .pkg_plan(&Op::Update {
            id: Some("t.mats".into()),
        })
        .unwrap();
    assert!(
        plan.files
            .iter()
            .any(|f| f.path.ends_with("packages/t_mats/materials/grid.mat.ron")),
        "{:?}",
        plan.files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
}

#[test]
fn two_packages_that_would_copy_to_the_same_folder_are_refused() {
    let e = env();
    // `a.b-c` and `a-b.c` are both `a_b_c`
    e.publish(&make_package(
        &e.root,
        "a.b-c",
        "1.0.0",
        "",
        "",
        &[("assets/x.txt", "1"), ("scripts/o.gobo", "//")],
    ));
    e.publish(&make_package(
        &e.root,
        "a-b.c",
        "1.0.0",
        "",
        "",
        &[("assets/x.txt", "2"), ("scripts/o.gobo", "//")],
    ));
    let mut s = e.open();
    install(&mut s, "a.b-c");
    let err = s
        .pkg_plan(&Op::Install {
            id: "a-b.c".into(),
            req: None,
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("both put a file at"), "{err}");
}
