//! The watcher against real file events. Timeouts are generous (FSEvents can take a second to
//! deliver) and every test waits for a *sentinel* change instead of sleeping a fixed time, so a
//! slow machine makes the tests slower, not flaky.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use prism_studio_core::Project;
use prism_studio_core::kind::{KindRegistry, kinds};
use prism_studio_core::scaffold::{NewProject, create_project};
use prism_studio_core::watch::{
    ChangeKind, FileChange, FileClass, ProjectWatcher, WatchBatch, WatchConfig,
};

const WAIT: Duration = Duration::from_secs(20);

fn start() -> (tempfile::TempDir, Project, ProjectWatcher) {
    let dir = tempfile::tempdir().unwrap();
    let project = create_project(&dir.path().join("demo"), &NewProject::new("demo"))
        .unwrap()
        .project;
    fs::create_dir_all(project.root().join("assets/materials")).unwrap();
    let config = WatchConfig {
        debounce: Duration::from_millis(150),
        ..WatchConfig::default()
    };
    let watcher =
        ProjectWatcher::start(&project, Arc::new(KindRegistry::builtin()), config).unwrap();
    // let the OS stream settle before the first change
    std::thread::sleep(Duration::from_millis(400));
    (dir, project, watcher)
}

fn write(project: &Project, rel: &str, text: &str) {
    let path = project.root().join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Collect batches until `done` says so or the wait runs out.
fn collect_until(
    watcher: &ProjectWatcher,
    mut done: impl FnMut(&[WatchBatch]) -> bool,
) -> Vec<WatchBatch> {
    let deadline = Instant::now() + WAIT;
    let mut batches = Vec::new();
    while Instant::now() < deadline {
        if let Ok(batch) = watcher.recv_timeout(Duration::from_millis(250)) {
            batches.push(batch);
            if done(&batches) {
                break;
            }
        }
    }
    batches
}

fn changes(batches: &[WatchBatch]) -> Vec<&FileChange> {
    batches.iter().flat_map(|b| &b.changes).collect()
}

fn has(batches: &[WatchBatch], rel: &str) -> bool {
    changes(batches).iter().any(|c| c.rel == rel)
}

/// Whatever else arrives in the next few debounce windows.
fn drain(watcher: &ProjectWatcher) -> Vec<WatchBatch> {
    let mut batches = Vec::new();
    while let Ok(b) = watcher.recv_timeout(Duration::from_millis(900)) {
        batches.push(b);
    }
    batches
}

#[test]
fn an_asset_is_created_modified_and_classified_by_kind() {
    let (_g, project, watcher) = start();
    write(&project, "assets/materials/rock.mat.ron", "(a: 1)");
    let batches = collect_until(&watcher, |b| has(b, "assets/materials/rock.mat.ron"));
    let change = changes(&batches)
        .into_iter()
        .find(|c| c.rel == "assets/materials/rock.mat.ron")
        .unwrap_or_else(|| panic!("no event: {batches:?}"));
    assert_eq!(
        change.class,
        FileClass::Asset {
            kind: kinds::MATERIAL,
            root: 0,
            asset_path: "materials/rock.mat.ron".into()
        }
    );
    assert!(
        matches!(change.kind, ChangeKind::Created | ChangeKind::Modified),
        "{:?}",
        change.kind
    );
    assert_eq!(batches[0].asset_paths(&project), ["materials/rock.mat.ron"]);

    drain(&watcher);
    write(&project, "assets/materials/rock.mat.ron", "(a: 2)");
    let batches = collect_until(&watcher, |b| has(b, "assets/materials/rock.mat.ron"));
    assert!(
        has(&batches, "assets/materials/rock.mat.ron"),
        "{batches:?}"
    );
}

#[test]
fn manifest_cargo_and_rust_sources_are_told_apart() {
    let (_g, project, watcher) = start();
    write(
        &project,
        "Prism.toml",
        "format = 1\n[project]\nname = \"demo2\"\n",
    );
    write(&project, "src/main.rs", "fn main() {}\n");
    write(&project, "Cargo.toml", "[package]\nname = \"demo\"\n");
    let batches = collect_until(&watcher, |b| {
        has(b, "Prism.toml") && has(b, "src/main.rs") && has(b, "Cargo.toml")
    });
    let class_of = |rel: &str| {
        changes(&batches)
            .into_iter()
            .find(|c| c.rel == rel)
            .map(|c| c.class.clone())
    };
    assert_eq!(
        class_of("Prism.toml"),
        Some(FileClass::Manifest),
        "{batches:?}"
    );
    assert_eq!(class_of("src/main.rs"), Some(FileClass::RustSource));
    assert_eq!(class_of("Cargo.toml"), Some(FileClass::Cargo));
}

#[test]
fn target_git_and_prism_cache_are_never_reported() {
    let (_g, project, watcher) = start();
    // make the ignored places exist *and* be written while the watcher runs
    write(&project, "target/debug/build.log", "x");
    write(&project, ".git/index", "x");
    write(&project, ".prism/cache/thumb.bin", "x");
    write(&project, "assets/.DS_Store", "x");
    write(&project, "assets/textures/art.psd", "x");
    // the sentinel proves the watcher was alive and had time to deliver the rest
    write(&project, "assets/materials/sentinel.mat.ron", "()");
    let mut batches = collect_until(&watcher, |b| has(b, "assets/materials/sentinel.mat.ron"));
    assert!(
        has(&batches, "assets/materials/sentinel.mat.ron"),
        "{batches:?}"
    );
    batches.extend(drain(&watcher));
    for c in changes(&batches) {
        assert!(
            !c.rel.starts_with("target/")
                && !c.rel.starts_with(".git/")
                && !c.rel.starts_with(".prism/cache")
                && !c.rel.ends_with(".DS_Store")
                && !c.rel.ends_with(".psd"),
            "ignored path reported: {c:?}"
        );
    }
}

#[test]
fn a_rapid_burst_is_debounced_into_few_batches() {
    let (_g, project, watcher) = start();
    for i in 0..30 {
        write(
            &project,
            "assets/materials/burst.mat.ron",
            &format!("(n: {i})"),
        );
    }
    let mut batches = collect_until(&watcher, |b| has(b, "assets/materials/burst.mat.ron"));
    batches.extend(drain(&watcher));
    let hits = changes(&batches)
        .iter()
        .filter(|c| c.rel == "assets/materials/burst.mat.ron")
        .count();
    assert!(hits >= 1);
    assert!(
        batches.len() <= 5,
        "30 writes became {} batches",
        batches.len()
    );
    assert!(hits <= 5, "30 writes became {hits} changes");
}

#[test]
fn a_rename_reports_the_new_path_and_the_old_one_as_gone() {
    let (_g, project, watcher) = start();
    write(&project, "assets/materials/old.mat.ron", "()");
    collect_until(&watcher, |b| has(b, "assets/materials/old.mat.ron"));
    drain(&watcher);

    fs::rename(
        project.root().join("assets/materials/old.mat.ron"),
        project.root().join("assets/materials/new.mat.ron"),
    )
    .unwrap();
    // macOS reports only the new path; the watcher reconciles the old one
    let mut batches = collect_until(&watcher, |b| {
        has(b, "assets/materials/new.mat.ron") && has(b, "assets/materials/old.mat.ron")
    });
    batches.extend(drain(&watcher));
    let find = |rel: &str| {
        changes(&batches)
            .into_iter()
            .find(|c| c.rel == rel)
            .cloned()
    };
    let new = find("assets/materials/new.mat.ron").unwrap_or_else(|| panic!("{batches:?}"));
    match &new.kind {
        ChangeKind::Renamed { from } => assert!(from.ends_with("assets/materials/old.mat.ron")),
        ChangeKind::Created => {
            let old = find("assets/materials/old.mat.ron")
                .unwrap_or_else(|| panic!("the old path was never reported gone: {batches:?}"));
            assert_eq!(old.kind, ChangeKind::Removed);
        }
        other => panic!("unexpected {other:?}"),
    }
    let paths: Vec<_> = batches
        .iter()
        .flat_map(|b| b.asset_paths(&project))
        .collect();
    assert!(paths.contains(&"materials/new.mat.ron".to_string()));
    assert!(paths.contains(&"materials/old.mat.ron".to_string()));
}

#[test]
fn moving_a_directory_reports_every_file_in_it_both_ways() {
    let (_g, project, watcher) = start();
    write(&project, "assets/materials/pack/a.mat.ron", "()");
    write(&project, "assets/materials/pack/b.mat.ron", "()");
    collect_until(&watcher, |b| has(b, "assets/materials/pack/b.mat.ron"));
    drain(&watcher);

    fs::rename(
        project.root().join("assets/materials/pack"),
        project.root().join("assets/materials/moved"),
    )
    .unwrap();
    let wanted = [
        "assets/materials/moved/a.mat.ron",
        "assets/materials/moved/b.mat.ron",
        "assets/materials/pack/a.mat.ron",
        "assets/materials/pack/b.mat.ron",
    ];
    let mut batches = collect_until(&watcher, |b| wanted.iter().all(|w| has(b, w)));
    batches.extend(drain(&watcher));
    for w in wanted {
        assert!(has(&batches, w), "{w} missing: {batches:?}");
    }
    let kind_of = |rel: &str| {
        changes(&batches)
            .into_iter()
            .rev()
            .find(|c| c.rel == rel)
            .map(|c| c.kind.clone())
    };
    assert_eq!(
        kind_of("assets/materials/pack/a.mat.ron"),
        Some(ChangeKind::Removed)
    );
    assert_eq!(
        kind_of("assets/materials/pack/b.mat.ron"),
        Some(ChangeKind::Removed)
    );
}

#[test]
fn the_watcher_follows_an_external_editor_end_to_end() {
    // `Scan::update_paths` + `Index::update` driven by a real batch
    use prism_studio_core::{Index, Scan};
    let (_g, project, watcher) = start();
    let reg = KindRegistry::builtin();
    let mut scan = Scan::run(&project, &reg, None).unwrap();
    let mut index = Index::build(&project, &reg, &scan);
    write(
        &project,
        "assets/materials/m.mat.ron",
        "(t: \"textures/t.png\")",
    );
    let batches = collect_until(&watcher, |b| has(b, "assets/materials/m.mat.ron"));
    let paths: Vec<String> = batches
        .iter()
        .flat_map(|b| b.asset_paths(&project))
        .collect();
    scan.update_paths(&project, &reg, &paths).unwrap();
    index.update(&project, &reg, &scan, &paths);
    assert!(index.contains("materials/m.mat.ron"));
    assert_eq!(index.dangling().len(), 1, "the texture does not exist yet");
    let _ = Path::new("");
}
