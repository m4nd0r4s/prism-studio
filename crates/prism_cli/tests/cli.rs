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
    assert!(cargo.contains("bevy = \"0.20.1\""));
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
