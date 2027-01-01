//! The `prism` binary, run for real.

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use predicates::prelude::*;

fn prism() -> Command {
    Command::cargo_bin("prism").unwrap()
}

fn new_project(parent: &Path, name: &str) -> std::path::PathBuf {
    let dir = parent.join(name);
    prism()
        .args(["new", dir.to_str().unwrap()])
        .assert()
        .success();
    dir
}

fn put(project: &Path, rel: &str, text: &str) {
    let path = project.join("assets").join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn new_writes_a_minimal_project() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("halflight");
    prism()
        .args(["new", dir.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains("Created project `halflight`"))
        .stdout(predicate::str::contains("Prism.toml"));
    for file in [
        "Prism.toml",
        "Cargo.toml",
        "src/main.rs",
        "assets/catalog.ron",
        ".gitignore",
    ] {
        assert!(dir.join(file).is_file(), "{file}");
    }
    let cargo = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(cargo.contains("name = \"halflight\""));
    assert!(cargo.contains("bevy = { version = \"0.20.1\", default-features = false"));
    assert!(cargo.contains("bevy_prism"));
    let manifest = fs::read_to_string(dir.join("Prism.toml")).unwrap();
    assert!(manifest.contains("format = 1"));
    assert!(manifest.contains("name = \"halflight\""));
}

#[test]
fn new_json_and_a_name_option() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("My Game");
    let out = prism()
        .args(["new", dir.to_str().unwrap(), "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(
        json["name"], "my_game",
        "a directory name is made into a valid package name"
    );
    assert!(
        json["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "Prism.toml")
    );
    assert!(Path::new(json["project"].as_str().unwrap()).is_dir());

    let other = tmp.path().join("other");
    prism()
        .args(["new", other.to_str().unwrap(), "--name", "ember"])
        .assert()
        .success();
    assert!(
        fs::read_to_string(other.join("Prism.toml"))
            .unwrap()
            .contains("name = \"ember\"")
    );
}

#[test]
fn new_with_a_prism_path_writes_a_path_dependency() {
    let tmp = tempfile::tempdir().unwrap();
    let prism_crate = tmp.path().join("bevy_prism");
    fs::create_dir_all(&prism_crate).unwrap();
    let dir = tmp.path().join("g");
    prism()
        .args([
            "new",
            dir.to_str().unwrap(),
            "--prism-path",
            prism_crate.to_str().unwrap(),
        ])
        .assert()
        .success();
    let cargo = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(cargo.contains("bevy_prism = { path = "), "{cargo}");
    prism()
        .args([
            "new",
            tmp.path().join("h").to_str().unwrap(),
            "--prism-path",
            "/definitely/not/here",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not a directory"));
}

#[test]
fn new_refuses_to_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    fs::write(dir.join("Cargo.toml"), "# mine\n").unwrap();
    prism()
        .args(["new", dir.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("already exists"));
    assert_eq!(
        fs::read_to_string(dir.join("Cargo.toml")).unwrap(),
        "# mine\n"
    );
    let out = prism()
        .args(["new", dir.to_str().unwrap(), "--json"])
        .assert()
        .code(2)
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["ok"], false);
    assert!(json["error"].as_str().unwrap().contains("already exists"));
}

#[test]
fn new_rejects_an_invalid_name() {
    let tmp = tempfile::tempdir().unwrap();
    prism()
        .args([
            "new",
            tmp.path().join("x").to_str().unwrap(),
            "--name",
            "2bad name",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("invalid project name"));
}

#[test]
fn a_project_made_by_new_passes_check() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "clean");
    prism()
        .args(["check", dir.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "prism check: ok, 1 asset, 0 references",
        ));
}

#[test]
fn check_finds_a_dangling_reference_and_exits_non_zero() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    put(
        &dir,
        "materials/m.mat.ron",
        "(\n    texture: \"textures/gone.png\",\n)\n",
    );
    prism()
        .args(["check", "--fix", dir.to_str().unwrap()])
        .assert()
        .code(1)
        .stdout(predicate::str::contains(
            "assets/materials/m.mat.ron:2:15: error[refs/dangling]: `textures/gone.png` does not exist",
        ))
        .stdout(predicate::str::contains("prism check: 1 error, 0 warnings"));
}

#[test]
fn check_json_has_the_report_and_the_verdict() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    put(&dir, "m.mat.ron", "(t: \"x.png\")");
    let out = prism()
        .args(["check", "--json", dir.to_str().unwrap()])
        .assert()
        .code(1)
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["errors"], 1);
    assert_eq!(json["stats"]["assets"], 2);
    assert!(json["fixed"].is_null());
    let codes: Vec<_> = json["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap())
        .collect();
    assert!(
        codes.contains(&"refs/dangling") && codes.contains(&"catalog/untracked"),
        "{codes:?}"
    );
    let dangling = json["problems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == "refs/dangling")
        .unwrap();
    assert_eq!(
        (dangling["file"].as_str(), dangling["line"].as_u64()),
        (Some("assets/m.mat.ron"), Some(1))
    );
}

#[test]
fn check_works_from_a_subdirectory_and_by_default_from_the_cwd() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    let sub = dir.join("assets/materials");
    fs::create_dir_all(&sub).unwrap();
    prism().current_dir(&sub).arg("check").assert().success();
}

#[test]
fn check_outside_a_project_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    prism()
        .current_dir(tmp.path())
        .arg("check")
        .assert()
        .code(1)
        .stdout(predicate::str::contains("project/not-found"))
        .stdout(predicate::str::contains("prism new"));
}

#[test]
fn a_broken_manifest_is_reported_with_its_line() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    fs::write(
        dir.join("Prism.toml"),
        "[project]\nname = \"x\"\n[studio]\nedit_world = \"nope\"\n",
    )
    .unwrap();
    prism()
        .args(["check", dir.to_str().unwrap()])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("Prism.toml:4:"))
        .stdout(predicate::str::contains("manifest/invalid"));
}

#[test]
fn warnings_pass_unless_strict() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    put(&dir, "textures/a.png", "a"); // not in the catalog: a warning
    prism()
        .args(["check", dir.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains("warning[catalog/untracked]"));
    prism()
        .args(["check", "--strict", dir.to_str().unwrap()])
        .assert()
        .code(1);
    prism()
        .args(["check", "--fix", "--strict", dir.to_str().unwrap()])
        .assert()
        .success();
}

#[test]
fn fix_repairs_an_external_move_and_its_references() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    put(&dir, "textures/moss.png", "moss-bytes");
    put(
        &dir,
        "materials/m.mat.ron",
        "// kept\n(t: \"textures/moss.png\")\n",
    );
    prism()
        .args(["check", "--fix", dir.to_str().unwrap()])
        .assert()
        .success();

    // `git mv` outside the Studio
    fs::create_dir_all(dir.join("assets/textures/stone")).unwrap();
    fs::rename(
        dir.join("assets/textures/moss.png"),
        dir.join("assets/textures/stone/moss.png"),
    )
    .unwrap();
    prism()
        .args(["check", dir.to_str().unwrap()])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("catalog/vanished"))
        .stdout(predicate::str::contains("textures/stone/moss.png"));

    prism()
        .args(["check", "--fix", dir.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "fixed: `textures/moss.png` moved to `textures/stone/moss.png`",
        ))
        .stdout(predicate::str::contains(
            "1 reference(s) rewritten in materials/m.mat.ron",
        ));
    assert_eq!(
        fs::read_to_string(dir.join("assets/materials/m.mat.ron")).unwrap(),
        "// kept\n(t: \"textures/stone/moss.png\")\n"
    );
    prism()
        .args(["check", dir.to_str().unwrap()])
        .assert()
        .success();
}

#[test]
fn fix_json_reports_what_it_did() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    put(&dir, "textures/a.png", "a");
    let out = prism()
        .args(["check", "--fix", "--json", dir.to_str().unwrap()])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["fixed"]["added"][0], "textures/a.png");
}

#[test]
fn version_and_help() {
    prism()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("prism"));
    prism()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("new"))
        .stdout(predicate::str::contains("check"));
    prism().assert().failure();
}

#[test]
fn check_flags_a_main_scene_that_is_missing_or_not_a_scene() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "p");
    put(&dir, "m.mat.ron", "(t: 1)");
    let manifest = dir.join("Prism.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let start = "startup_scene = \"scenes/levels/main.scene.ron\"";
    assert!(text.contains(start), "prism new names the main scene");
    for (value, code) in [
        ("m.mat.ron", "manifest/startup-scene-invalid"),
        ("scenes/gone.scene.ron", "manifest/startup-scene-missing"),
    ] {
        std::fs::write(
            &manifest,
            text.replace(start, &format!("startup_scene = \"{value}\"")),
        )
        .unwrap();
        prism()
            .args(["check", dir.to_str().unwrap()])
            .assert()
            .code(1)
            .stdout(predicate::str::contains(code));
    }
}

// ---- prism pkg (K1) ----------------------------------------------------------------------------

fn pkg_in(home: &Path) -> Command {
    let mut c = prism();
    c.env("PRISM_HOME", home).arg("pkg");
    c
}

/// A package folder made by `prism pkg new`, with a material and a texture inside.
fn make_pkg(parent: &Path, home: &Path, id: &str, version: &str) -> std::path::PathBuf {
    let dir = parent.join(format!("pkg-{id}-{version}"));
    if !dir.exists() {
        pkg_in(home)
            .args([
                "new",
                dir.to_str().unwrap(),
                "--id",
                id,
                "--kind",
                "material-pack",
                "--kind",
                "script-library",
            ])
            .assert()
            .success();
    }
    let toml = fs::read_to_string(dir.join("package.toml")).unwrap();
    let toml = regex_free_replace(
        &toml,
        "version = \"0.1.0\"",
        &format!("version = \"{version}\""),
    );
    fs::write(dir.join("package.toml"), toml).unwrap();
    fs::create_dir_all(dir.join("assets/textures")).unwrap();
    fs::write(dir.join("assets/textures/grid.png"), version).unwrap();
    fs::write(
        dir.join("assets/grid.mat.ron"),
        format!(
            "( textures: ( base: \"packages/{}/textures/grid.png\" ) )\n",
            id.replace(['.', '-'], "_")
        ),
    )
    .unwrap();
    dir
}

fn regex_free_replace(s: &str, from: &str, to: &str) -> String {
    if s.contains(from) {
        s.replacen(from, to, 1)
    } else {
        s.to_string()
    }
}

#[test]
fn pkg_new_pack_and_publish_make_a_package_other_projects_can_install() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let dir = make_pkg(tmp.path(), &home, "me.grid", "0.1.0");
    // pack: a reproducible archive
    let a = tmp.path().join("a.prismpkg");
    let b = tmp.path().join("b.prismpkg");
    for out in [&a, &b] {
        pkg_in(&home)
            .args([
                "pack",
                dir.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
            ])
            .assert()
            .success()
            .stdout(predicate::str::contains("Packed me.grid 0.1.0"));
    }
    assert_eq!(
        fs::read(&a).unwrap(),
        fs::read(&b).unwrap(),
        "the same folder packs to the same bytes"
    );
    pkg_in(&home)
        .args(["publish", dir.to_str().unwrap(), "--local"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Published me.grid 0.1.0"));
    pkg_in(&home)
        .args(["publish", dir.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--local"));
    // the registry lists it, searchable by kind and text
    pkg_in(&home)
        .args(["list", "--available", "--kind", "material-pack"])
        .assert()
        .success()
        .stdout(predicate::str::contains("me.grid 0.1.0"));
    pkg_in(&home)
        .args(["list", "--available", "--search", "nothing-like-this"])
        .assert()
        .success()
        .stdout(predicate::str::contains("No package matches"));
    pkg_in(&home)
        .args(["list", "--available", "--kind", "bogus"])
        .assert()
        .code(2);
}

#[test]
fn pkg_install_by_id_lists_updates_and_removes() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let p = new_project(tmp.path(), "game");
    let dir = make_pkg(tmp.path(), &home, "me.grid", "1.0.0");
    pkg_in(&home)
        .args(["publish", dir.to_str().unwrap(), "--local"])
        .assert()
        .success();

    let proj = p.to_str().unwrap();
    // a dry run changes nothing
    pkg_in(&home)
        .args(["install", "me.grid", "--project", proj, "--dry-run"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Would: Install me.grid 1.0.0"));
    assert!(!p.join("prism.lock").exists());
    pkg_in(&home)
        .args(["install", "me.grid", "--project", proj])
        .assert()
        .success()
        .stdout(predicate::str::contains("Install me.grid 1.0.0"));
    let manifest = fs::read_to_string(p.join("Prism.toml")).unwrap();
    assert!(manifest.contains("\"me.grid\" = \"^1.0.0\""), "{manifest}");
    let lock = fs::read_to_string(p.join("prism.lock")).unwrap();
    assert!(lock.contains("hash = \"sha256:"));
    // the project checks clean with the package's files mounted, and a scene-less reference resolves
    put(
        &p,
        "mat.mat.ron",
        "( base: \"packages/me_grid/textures/grid.png\" )\n",
    );
    prism()
        .env("PRISM_HOME", &home)
        .args(["check", proj])
        .assert()
        .success();
    // installing again, and removing what is not installed, are errors with reasons
    pkg_in(&home)
        .args(["install", "me.grid", "--project", proj])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("already installed"));
    pkg_in(&home)
        .args(["remove", "zzz.none", "--project", proj])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not installed"));
    // 1.1.0 appears: list says so, update moves, the lock changes
    let v11 = make_pkg(tmp.path(), &home, "me.grid", "1.1.0");
    pkg_in(&home)
        .args(["publish", v11.to_str().unwrap(), "--local"])
        .assert()
        .success();
    pkg_in(&home)
        .args(["list", "--project", proj])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("me.grid 1.0.0")
                .and(predicate::str::contains("update available: 1.1.0")),
        );
    pkg_in(&home)
        .args(["update", "--project", proj])
        .assert()
        .success()
        .stdout(predicate::str::contains("1.0.0 -> 1.1.0"));
    assert!(
        fs::read_to_string(p.join("prism.lock"))
            .unwrap()
            .contains("version = \"1.1.0\"")
    );
    pkg_in(&home)
        .args(["update", "--project", proj])
        .assert()
        .success()
        .stdout(predicate::str::contains("Nothing to change"));
    // remove
    pkg_in(&home)
        .args(["remove", "me.grid", "--project", proj])
        .assert()
        .success()
        .stdout(predicate::str::contains("Remove me.grid"));
    assert!(!p.join("prism.lock").exists());
    assert!(
        !fs::read_to_string(p.join("Prism.toml"))
            .unwrap()
            .contains("me.grid")
    );
}

#[test]
fn pkg_install_from_a_path_an_archive_and_as_a_link() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let p = new_project(tmp.path(), "game");
    let proj = p.to_str().unwrap();
    let dir = make_pkg(tmp.path(), &home, "me.grid", "0.2.0");
    // a folder: published to the local registry and installed at exactly that version
    pkg_in(&home)
        .args([
            "install",
            "--path",
            dir.to_str().unwrap(),
            "--project",
            proj,
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Install me.grid 0.2.0"));
    assert!(
        fs::read_to_string(p.join("Prism.toml"))
            .unwrap()
            .contains("\"me.grid\" = \"=0.2.0\"")
    );
    pkg_in(&home)
        .args(["remove", "me.grid", "--project", proj])
        .assert()
        .success();
    // an archive
    let archive = tmp.path().join("g.prismpkg");
    pkg_in(&home)
        .args([
            "pack",
            dir.to_str().unwrap(),
            "--out",
            archive.to_str().unwrap(),
        ])
        .assert()
        .success();
    let other_home = tmp.path().join("home2");
    pkg_in(&other_home)
        .args([
            "install",
            "--path",
            archive.to_str().unwrap(),
            "--project",
            proj,
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Install me.grid 0.2.0"));
    pkg_in(&other_home)
        .args(["remove", "me.grid", "--project", proj])
        .assert()
        .success();
    // a link: read in place, no copy in the cache, no hash in the lock
    let fresh = tmp.path().join("home3");
    pkg_in(&fresh)
        .args([
            "install",
            "--path",
            dir.to_str().unwrap(),
            "--link",
            "--project",
            proj,
        ])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("Link dev package").and(predicate::str::contains("[linked]")),
        );
    let lock = fs::read_to_string(p.join("prism.lock")).unwrap();
    assert!(
        lock.contains("path = ") && !lock.contains("hash ="),
        "{lock}"
    );
    assert!(
        !fresh.join("packages").exists(),
        "a linked package is not copied"
    );
    prism()
        .env("PRISM_HOME", &fresh)
        .args(["check", proj, "--strict"])
        .assert()
        .success();
    // an edit of the linked folder is the package, no re-install
    fs::write(dir.join("assets/textures/grid.png"), "edited").unwrap();
    prism()
        .args(["check", proj])
        .env("PRISM_HOME", &fresh)
        .assert()
        .success();
}

#[test]
fn pkg_errors_say_what_is_wrong() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let p = new_project(tmp.path(), "game");
    let proj = p.to_str().unwrap();
    // an invalid package: every problem is listed
    let bad = tmp.path().join("bad");
    fs::create_dir_all(&bad).unwrap();
    fs::write(
        bad.join("package.toml"),
        "[package]\nid = \"nodot\"\nversion = \"1.0\"\nkinds = [\"toaster\"]\n",
    )
    .unwrap();
    pkg_in(&home)
        .args(["pack", bad.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(
            predicate::str::contains("not a valid package")
                .and(predicate::str::contains("publisher.name"))
                .and(predicate::str::contains("version"))
                .and(predicate::str::contains("toaster")),
        );
    // a runtime package is scaffolded with its crate; without the crate it is refused everywhere
    let tool = tmp.path().join("tool");
    pkg_in(&home)
        .args([
            "new",
            tool.to_str().unwrap(),
            "--id",
            "me.tool",
            "--kind",
            "runtime",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("crate/src/lib.rs"));
    fs::remove_file(tool.join("crate/Cargo.toml")).unwrap();
    for args in [vec!["pack"], vec!["publish", "--local"]] {
        let mut a = vec![args[0], tool.to_str().unwrap()];
        a.extend(&args[1..]);
        pkg_in(&home)
            .args(&a)
            .assert()
            .code(2)
            .stderr(predicate::str::contains("Cargo.toml"));
    }
    pkg_in(&home)
        .args([
            "install",
            "--path",
            tool.to_str().unwrap(),
            "--link",
            "--project",
            proj,
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Cargo.toml"));
    // an unknown package; not a project; a bad requirement
    pkg_in(&home)
        .args(["install", "me.nothing", "--project", proj])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("no package `me.nothing`"));
    pkg_in(&home)
        .args(["install", "me.nothing@zzz", "--project", proj])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("is not a version"));
    pkg_in(&home)
        .args([
            "install",
            "me.grid",
            "--project",
            tmp.path().to_str().unwrap(),
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("Prism.toml"));
    // --json errors are one object
    let out = pkg_in(&home)
        .args(["install", "me.nothing", "--project", proj, "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], false);
}

#[test]
fn prism_check_reports_a_lock_that_does_not_match_the_machine() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let p = new_project(tmp.path(), "game");
    let proj = p.to_str().unwrap();
    let dir = make_pkg(tmp.path(), &home, "me.grid", "1.0.0");
    pkg_in(&home)
        .args(["publish", dir.to_str().unwrap(), "--local"])
        .assert()
        .success();
    pkg_in(&home)
        .args(["install", "me.grid", "--project", proj])
        .assert()
        .success();
    prism()
        .env("PRISM_HOME", &home)
        .args(["check", proj])
        .assert()
        .success();
    // a fresh machine: the lock says it, the cache does not have it
    let empty = tmp.path().join("empty-home");
    prism()
        .env("PRISM_HOME", &empty)
        .args(["check", proj])
        .assert()
        .code(1)
        .stdout(
            predicate::str::contains("packages/missing")
                .and(predicate::str::contains("prism pkg install")),
        );
    // `prism pkg install` with no argument restores it from the registry... which has no archive here
    pkg_in(&empty)
        .args(["install", "--project", proj])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not in the registry"));
    // a package asked for in Prism.toml but never locked
    let manifest = fs::read_to_string(p.join("Prism.toml")).unwrap();
    fs::remove_file(p.join("prism.lock")).unwrap();
    assert!(manifest.contains("me.grid"));
    prism()
        .env("PRISM_HOME", &home)
        .args(["check", proj])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("packages/not-locked"));
    // `prism pkg install` writes the lock again, the same bytes
    pkg_in(&home)
        .args(["install", "--project", proj])
        .assert()
        .success();
    prism()
        .env("PRISM_HOME", &home)
        .args(["check", proj, "--strict"])
        .assert()
        .success();
}

#[test]
fn a_runtime_package_asks_for_confirmation_regenerates_the_crate_and_goes_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let p = new_project(tmp.path(), "game");
    let proj = p.to_str().unwrap();
    // `prism new` already has the (empty) generated crate and the game's opt-in
    assert!(p.join(".prism/gen/prism_packages/src/lib.rs").is_file());
    assert!(
        fs::read_to_string(p.join("src/main.rs"))
            .unwrap()
            .contains("PrismPackagesPlugin")
    );
    let dir = tmp.path().join("rt");
    pkg_in(&home)
        .args([
            "new",
            dir.to_str().unwrap(),
            "--id",
            "me.spin",
            "--kind",
            "runtime",
        ])
        .assert()
        .success();
    // without --yes there is no tty to ask: native code is not installed unconfirmed
    pkg_in(&home)
        .args([
            "install",
            "--path",
            dir.to_str().unwrap(),
            "--project",
            proj,
            "--no-build",
        ])
        .assert()
        .code(2)
        .stderr(
            predicate::str::contains("runs native code in your game")
                .and(predicate::str::contains("--yes")),
        );
    assert!(
        !fs::read_to_string(p.join("Prism.toml"))
            .unwrap()
            .contains("me.spin")
    );
    pkg_in(&home)
        .args([
            "install",
            "--path",
            dir.to_str().unwrap(),
            "--project",
            proj,
            "--yes",
            "--no-build",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("runs native code in your game"));
    let cargo = fs::read_to_string(p.join(".prism/gen/prism_packages/Cargo.toml")).unwrap();
    assert!(cargo.contains("me_spin = { path = "), "{cargo}");
    let lib = fs::read_to_string(p.join(".prism/gen/prism_packages/src/lib.rs")).unwrap();
    assert!(lib.contains("me_spin::PrismPackagePlugin"), "{lib}");
    pkg_in(&home)
        .args(["remove", "me.spin", "--project", proj, "--no-build"])
        .assert()
        .success();
    let cargo = fs::read_to_string(p.join(".prism/gen/prism_packages/Cargo.toml")).unwrap();
    assert!(!cargo.contains("me_spin"), "{cargo}");
}

#[test]
fn export_dry_run_lists_the_plan_and_blocks_on_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = new_project(tmp.path(), "shipme");
    put(&dir, "audio/unused.wav", "xxxx");
    prism()
        .args(["export", "--dry-run", "--json"])
        .current_dir(&dir)
        .assert()
        .success()
        .stdout(predicate::str::contains("\"dry_run\":true"))
        .stdout(predicate::str::contains("audio/unused.wav"));
    // a dangling reference blocks: exit 1, no build started
    put(
        &dir,
        "materials/m.mat.ron",
        "(parent: \"textures/gone.png\")",
    );
    prism()
        .args(["export", "--dry-run"])
        .current_dir(&dir)
        .assert()
        .code(1)
        .stdout(predicate::str::contains("blocked"));
    // another platform: exit 2 with the reason
    prism()
        .args(["export", "--platform", "windows-x86_64"])
        .current_dir(&dir)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not supported yet"));
}
