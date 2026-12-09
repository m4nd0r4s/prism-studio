//! The asset operations through a session: the library loads in the background, a move or rename
//! is one group that the open documents follow, and the watcher's echo of the Studio's own write
//! is **not** reported as an external change, while a real external change is.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use prism_studio_core::document::DocEvent;
use prism_studio_core::ops::OpError;
use prism_studio_core::session::{LibraryStatus, Session, SessionEvent};

const ROCK: &str = "// rock\n( type: \"rock\", textures: ( moss: \"textures/moss.png\" ) )\n";

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/materials")).unwrap();
    fs::create_dir_all(dir.join("assets/textures")).unwrap();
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
    fs::write(dir.join("assets/materials/rock.mat.ron"), ROCK).unwrap();
    fs::write(
        dir.join("assets/textures/moss.png"),
        [0x89, b'P', b'N', b'G'],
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

/// Polls for `for_how_long` and returns every event.
fn listen(s: &mut Session, for_how_long: Duration) -> Vec<SessionEvent> {
    let end = Instant::now() + for_how_long;
    let mut all = Vec::new();
    while Instant::now() < end {
        all.extend(s.poll());
        std::thread::sleep(Duration::from_millis(40));
    }
    all
}

#[test]
fn the_library_loads_in_the_background_and_knows_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = Session::open(&root, None).unwrap();
    // before it is ready, operations say so instead of blocking
    if s.library_status() == LibraryStatus::Loading {
        assert!(matches!(s.create_folder("", "x"), Err(OpError::NotReady)));
    }
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    let n = s.with_library(|l| l.len()).unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        s.with_library(|l| l.used_by("textures/moss.png").len()),
        Some(1)
    );
}

#[test]
fn a_rename_is_followed_by_open_documents_and_is_not_an_external_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open("assets/materials/rock.mat.ron").unwrap(); // a referrer, open
    s.docs_mut().open("assets/textures/moss.png").ok(); // not text: refused, fine
    // let the watcher settle after the fixture was written
    listen(&mut s, Duration::from_millis(700));

    let done = s.rename_asset("textures/moss.png", "lichen.png").unwrap();
    assert_eq!(done.references, 1);
    // the open document of the referrer already has the new text
    let doc = s.docs().get("assets/materials/rock.mat.ron").unwrap();
    assert!(doc.text().contains("textures/lichen.png"), "{}", doc.text());
    assert!(!doc.is_dirty());
    // the files list is fresh
    assert!(
        s.files()
            .iter()
            .any(|f| f == "assets/materials/rock.mat.ron")
    );

    // The watcher reports the writes some hundreds of ms later: nothing of it is news.
    let events = listen(&mut s, Duration::from_millis(1200));
    assert!(
        events.is_empty(),
        "the Studio's own move was reported: {events:?}"
    );
    assert!(s.project_undo().can_undo());
    assert_eq!(
        s.project_undo().undo_label(),
        Some("Rename moss.png to lichen.png")
    );

    // undo: the whole group, and the document follows again, still silent
    s.undo_assets().unwrap();
    assert!(
        s.docs()
            .get("assets/materials/rock.mat.ron")
            .unwrap()
            .text()
            .contains("textures/moss.png")
    );
    assert!(root.join("assets/textures/moss.png").is_file());
    let events = listen(&mut s, Duration::from_millis(1000));
    assert!(events.is_empty(), "the undo was reported: {events:?}");
    s.redo_assets().unwrap();
    assert!(root.join("assets/textures/lichen.png").is_file());
}

#[test]
fn an_open_document_moves_with_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open("assets/materials/rock.mat.ron").unwrap();
    listen(&mut s, Duration::from_millis(600));
    s.create_folder("", "stone").unwrap();
    s.move_assets(&["materials/rock.mat.ron".to_string()], "stone")
        .unwrap();
    assert!(s.docs().get("assets/stone/rock.mat.ron").is_some());
    assert!(s.docs().get("assets/materials/rock.mat.ron").is_none());
    assert_eq!(s.docs().active(), Some("assets/stone/rock.mat.ron"));
    let events = listen(&mut s, Duration::from_millis(1200));
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn unsaved_edits_in_a_file_that_would_be_rewritten_block_the_operation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    let key = s.docs_mut().open("assets/materials/rock.mat.ron").unwrap();
    s.docs_mut()
        .get_mut(&key)
        .unwrap()
        .set(&"type".parse().unwrap(), "\"granite\"")
        .unwrap();
    let err = s
        .rename_asset("textures/moss.png", "lichen.png")
        .unwrap_err();
    match err {
        OpError::DirtyDocuments(list) => assert_eq!(list, std::slice::from_ref(&key)),
        other => panic!("{other:?}"),
    }
    assert!(
        root.join("assets/textures/moss.png").is_file(),
        "nothing moved"
    );
    // saved, it goes through
    s.docs_mut().save(&key).unwrap();
    s.rename_asset("textures/moss.png", "lichen.png").unwrap();
    assert!(s.docs().get(&key).unwrap().text().contains("\"granite\""));
}

#[test]
fn deleting_closes_clean_documents_and_undo_brings_the_file_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open("assets/materials/rock.mat.ron").unwrap();
    let plan = s
        .plan_delete(&["materials/rock.mat.ron".to_string()])
        .unwrap();
    assert!(!plan.is_referenced());
    s.delete_assets(&["materials/rock.mat.ron".to_string()])
        .unwrap();
    assert!(s.docs().get("assets/materials/rock.mat.ron").is_none());
    assert!(!root.join("assets/materials/rock.mat.ron").exists());
    s.undo_assets().unwrap();
    assert_eq!(
        fs::read_to_string(root.join("assets/materials/rock.mat.ron")).unwrap(),
        ROCK
    );
}

#[test]
fn a_change_from_outside_is_reported_and_read_into_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    listen(&mut s, Duration::from_millis(700));
    fs::write(
        root.join("assets/materials/new.mat.ron"),
        "( parent: \"materials/rock.mat.ron\" )\n",
    )
    .unwrap();
    let events = listen(&mut s, Duration::from_millis(1500));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SessionEvent::AssetsChanged(r) if r.changed == ["materials/new.mat.ron"])),
        "{events:?}"
    );
    assert_eq!(
        s.with_library(|l| l.used_by("materials/rock.mat.ron").len()),
        Some(1)
    );
    // and nothing reported as a document event
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SessionEvent::Doc(DocEvent::Conflict(_))))
    );
}
