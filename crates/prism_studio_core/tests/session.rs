//! A session with no window: opening, refusing, the file list, the watcher feeding the documents,
//! and a real build of a tiny crate (a clean one, a failing one, a cancelled one).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use prism_doc::Path as DocPath;
use prism_studio_core::Waker;
use prism_studio_core::build::{Level, Outcome};
use prism_studio_core::document::{DocEvent, Resolution};
use prism_studio_core::scaffold::NewProject;
use prism_studio_core::session::{OpenError, Session, SessionEvent};

const WAIT: Duration = Duration::from_secs(60);

/// A project that builds with no dependencies, so a test can run Cargo for real in a moment.
fn tiny_project(dir: &Path, name: &str, main_rs: &str, prism: &str) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/materials")).unwrap();
    fs::write(
        dir.join("Prism.toml"),
        format!("format = 1\n[project]\nname = \"{name}\"\nprism = \"{prism}\"\nbevy = \"0.20\"\n"),
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n"
        ),
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), main_rs).unwrap();
    fs::write(
        dir.join("assets/materials/rock.mat.ron"),
        "// rock\n( type: \"rock\", params: ( moss_amount: 0.6 ) )\n",
    )
    .unwrap();
    fs::write(dir.join("assets/notes.md"), "# notes\n").unwrap();
    fs::write(dir.join("assets/texture.png"), [0x89, b'P', b'N', b'G']).unwrap();
}

fn pump(
    session: &mut Session,
    mut done: impl FnMut(&Session, &[SessionEvent]) -> bool,
) -> Vec<SessionEvent> {
    let deadline = Instant::now() + WAIT;
    let mut all = Vec::new();
    while Instant::now() < deadline {
        let ev = session.poll();
        all.extend(ev);
        if done(session, &all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    panic!("timed out; events so far: {all:?}");
}

#[test]
fn opens_a_project_lists_files_and_refuses_another_prism_minor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    tiny_project(&root, "demo", "fn main() {}\n", "0.9");
    let s = Session::open(&root, None).unwrap();
    assert_eq!(s.name(), "demo");
    assert_eq!(
        *s.files(),
        [
            "Cargo.toml",
            "Prism.toml",
            "assets/materials/rock.mat.ron",
            "assets/notes.md",
            "src/main.rs"
        ],
        "text files only (the png is not listed)"
    );
    assert!(!s.build_running() && !s.has_built());
    drop(s);

    let other = dir.path().join("old");
    tiny_project(&other, "old", "fn main() {}\n", "0.7");
    match Session::open(&other, None) {
        Err(OpenError::Incompatible {
            project, studio, ..
        }) => {
            assert_eq!((project.as_str(), studio.as_str()), ("0.7", "0.9"));
        }
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("opened"),
    }
    // No project at all.
    assert!(matches!(
        Session::open(dir.path().join("nothing"), None),
        Err(OpenError::Core(_))
    ));
}

#[test]
fn create_makes_a_project_and_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("fresh");
    let s = Session::create(&target, &NewProject::new("fresh"), None).unwrap();
    assert_eq!(s.name(), "fresh");
    assert!(target.join("Prism.toml").is_file() && target.join("assets/catalog.ron").is_file());
    assert!(matches!(
        Session::create(&target, &NewProject::new("fresh"), None),
        Err(OpenError::Core(_))
    ));
}

#[test]
fn the_watcher_reaches_the_documents_through_poll_and_wakes_the_ui() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    tiny_project(&root, "demo", "fn main() {}\n", "0.9");
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = wakes.clone();
    let mut s = Session::open(
        &root,
        Some(Waker::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        })),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let mat = "assets/materials/rock.mat.ron";
    s.docs_mut().open(mat).unwrap();
    // Another program edits it: the clean document reloads.
    fs::write(
        root.join(mat),
        "( type: \"rock\", params: ( moss_amount: 0.1 ) )\n",
    )
    .unwrap();
    let ev = pump(&mut s, |_, ev| {
        ev.contains(&SessionEvent::Doc(DocEvent::Reloaded(mat.into())))
    });
    assert!(ev.contains(&SessionEvent::Doc(DocEvent::Reloaded(mat.into()))));
    assert!(wakes.load(Ordering::SeqCst) > 0, "the UI was woken");
    assert!(s.docs().get(mat).unwrap().text().contains("0.1"));
    // The user edits; another program edits again: asked, not overwritten.
    let p: DocPath = "params/moss_amount".parse().unwrap();
    s.docs_mut().get_mut(mat).unwrap().set(&p, "0.9").unwrap();
    fs::write(
        root.join(mat),
        "( type: \"granite\", params: ( moss_amount: 0.1 ) )\n",
    )
    .unwrap();
    pump(&mut s, |_, ev| {
        ev.contains(&SessionEvent::Doc(DocEvent::Conflict(mat.into())))
    });
    s.docs_mut().resolve(mat, Resolution::KeepMine).unwrap();
    s.docs_mut().save(mat).unwrap();
    assert!(fs::read_to_string(root.join(mat)).unwrap().contains("0.9"));
    // A new file is a file-list change; a Rust change makes the build stale.
    fs::write(root.join("assets/materials/new.mat.ron"), "(a: 1)").unwrap();
    pump(&mut s, |_, ev| ev.contains(&SessionEvent::FilesChanged));
    assert!(
        s.files()
            .contains(&"assets/materials/new.mat.ron".to_string())
    );
    fs::write(root.join("src/main.rs"), "fn main() { println!(); }\n").unwrap();
    pump(&mut s, |_, ev| ev.contains(&SessionEvent::SourceChanged));
    assert!(s.build_is_stale());
}

#[test]
fn a_build_that_succeeds_and_one_that_fails_with_file_and_line() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    let root = dir.path().join("demo");
    tiny_project(&root, "demo", "fn main() {}\n", "0.9");
    let mut s = Session::open(&root, None).unwrap();
    s.set_target_dir(Some(target));

    s.start_build(false).unwrap();
    assert!(s.build_running());
    assert!(s.start_build(false).is_err(), "one build at a time");
    pump(&mut s, |s, _| !s.build_running());
    let st = s.build_state();
    assert!(
        st.succeeded(),
        "{:?} {:?}",
        st.finished,
        st.diagnostics
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(st.errors(), 0);
    assert!(!s.build_is_stale());

    // A type error, with its place.
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    let x: i32 = \"a\";\n}\n",
    )
    .unwrap();
    s.start_build(false).unwrap();
    pump(&mut s, |s, _| !s.build_running());
    let st = s.build_state();
    assert_eq!(st.finished.as_ref().unwrap().outcome, Outcome::Failed);
    let d = st
        .diagnostics
        .iter()
        .find(|d| d.level == Level::Error && !d.is_summary())
        .expect("an error diagnostic");
    let span = d.primary_span().unwrap();
    assert_eq!((span.file.as_str(), span.line_start), ("src/main.rs", 2));
    assert_eq!(st.errors(), 1);
    assert!(s.build_revision() > 0);

    // `cargo check` is a build too.
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    s.start_build(true).unwrap();
    pump(&mut s, |s, _| !s.build_running());
    assert!(s.build_state().succeeded());
    assert!(s.build_state().command_line.iter().any(|a| a == "check"));
}

#[test]
fn a_build_can_be_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    // A build script that sleeps gives us time to cancel.
    tiny_project(&root, "demo", "fn main() {}\n", "0.9");
    fs::write(
        root.join("build.rs"),
        "fn main() { std::thread::sleep(std::time::Duration::from_secs(30)); }\n",
    )
    .unwrap();
    let mut s = Session::open(&root, None).unwrap();
    s.set_target_dir(Some(dir.path().join("target")));
    s.start_build(false).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    s.cancel_build();
    pump(&mut s, |s, _| !s.build_running());
    assert_eq!(
        s.build_state().finished.as_ref().unwrap().outcome,
        Outcome::Cancelled
    );
}

#[test]
fn the_main_scene_is_set_cleared_and_only_a_scene() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("g");
    let mut s = Session::create(&target, &NewProject::new("g").with_main_scene(), None).unwrap();
    assert_eq!(s.main_scene(), Some("scenes/levels/main.scene.ron"));
    // not ready yet: the library is scanned in the background
    let start = std::time::Instant::now();
    while s.with_library(|_| ()).is_none() && start.elapsed().as_secs() < 20 {
        s.poll();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    s.create_scene("scenes/levels", "arena").unwrap();
    assert!(
        s.set_main_scene(Some("scenes/levels/arena.scene.ron"))
            .unwrap()
    );
    assert!(
        std::fs::read_to_string(target.join("Prism.toml"))
            .unwrap()
            .contains("startup_scene = \"scenes/levels/arena.scene.ron\"")
    );
    // the same again writes nothing; a file that is not a scene is refused
    assert!(
        !s.set_main_scene(Some("scenes/levels/arena.scene.ron"))
            .unwrap()
    );
    assert!(s.set_main_scene(Some("catalog.ron")).is_err());
    assert!(s.set_main_scene(None).unwrap());
    assert_eq!(s.main_scene(), None);
}
