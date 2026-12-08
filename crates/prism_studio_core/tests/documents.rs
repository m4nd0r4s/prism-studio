//! The document manager with no window: dirty state, undo, save, close, and what happens when a
//! file changes under an open document.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use prism_doc::Path as DocPath;
use prism_studio_core::document::{
    CloseMode, Closed, DocEvent, DocumentError, Documents, External, Resolution, Saved,
};
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::watch::{ChangeKind, FileChange, FileClass};

const ROCK: &str = "// Rock\n(\n    type: \"rock\",\n    params: (\n        moss_amount: 0.6,   // wet\n        uv_scale: (3.0, 2.0),\n    ),\n)\n";
const MAT: &str = "assets/materials/rock.mat.ron";
const NOTE: &str = "assets/notes.md";

fn p(s: &str) -> DocPath {
    s.parse().unwrap()
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    docs: Documents,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    fs::create_dir_all(root.join("assets/materials")).unwrap();
    fs::write(root.join(MAT), ROCK).unwrap();
    fs::write(root.join(NOTE), "# notes\nline two\n").unwrap();
    let docs = Documents::new(&root, Arc::new(KindRegistry::builtin()));
    Fixture {
        _dir: dir,
        root,
        docs,
    }
}

fn change(rel: &str, kind: ChangeKind, root: &Path) -> FileChange {
    FileChange {
        path: root.join(rel),
        rel: rel.into(),
        kind,
        class: FileClass::Other,
    }
}

fn read(f: &Fixture, rel: &str) -> String {
    fs::read_to_string(f.root.join(rel)).unwrap()
}

#[test]
fn opening_keys_by_path_and_kind() {
    let mut f = fixture();
    let key = f.docs.open(f.root.join(MAT)).unwrap();
    assert_eq!(key, MAT);
    // The same file by a relative path is the same document.
    assert_eq!(f.docs.open(MAT).unwrap(), MAT);
    assert_eq!(f.docs.len(), 1);
    let doc = f.docs.get(MAT).unwrap();
    assert!(doc.is_ron());
    assert_eq!(doc.kind().map(|k| k.as_str()), Some("Material"));
    assert_eq!(doc.text(), ROCK);
    assert!(!doc.is_dirty());
    // Plain text for the rest.
    f.docs.open(NOTE).unwrap();
    assert!(!f.docs.get(NOTE).unwrap().is_ron());
    assert_eq!(f.docs.active(), Some(NOTE));
    // Outside the project, and a file that is not text.
    assert!(matches!(
        f.docs.open("/etc/hosts"),
        Err(DocumentError::OutsideProject(_))
    ));
    fs::write(f.root.join("assets/blob.bin"), [0xff, 0xfe, 0x00]).unwrap();
    assert!(matches!(
        f.docs.open("assets/blob.bin"),
        Err(DocumentError::NotText { .. })
    ));
    // A RON file that does not parse does not open.
    fs::write(f.root.join("assets/bad.ron"), "(a: ").unwrap();
    assert!(matches!(
        f.docs.open("assets/bad.ron"),
        Err(DocumentError::Doc { .. })
    ));
}

#[test]
fn editing_makes_it_dirty_and_undo_makes_it_clean_again() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    let doc = f.docs.get_mut(MAT).unwrap();
    doc.set(&p("params/moss_amount"), "0.9").unwrap();
    assert!(doc.is_dirty());
    assert_eq!(doc.title(), "rock.mat.ron •");
    assert_eq!(doc.undo_label(), Some("Set params/moss_amount"));
    assert!(doc.text().contains("moss_amount: 0.9,   // wet"));
    assert!(doc.undo());
    assert!(!doc.is_dirty(), "back to the saved text is clean");
    assert_eq!(doc.text(), ROCK);
    assert_eq!(doc.title(), "rock.mat.ron");
    assert!(doc.redo());
    assert!(doc.is_dirty());
    assert!(!doc.redo());
    // The file did not change: nothing is written before a save.
    assert_eq!(read(&f, MAT), ROCK);
}

#[test]
fn a_drag_is_one_undo_step() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    let doc = f.docs.get_mut(MAT).unwrap();
    for (i, v) in ["0.61", "0.7", "0.85"].iter().enumerate() {
        doc.set_gesture(&p("params/moss_amount"), v, i == 2)
            .unwrap();
    }
    assert_eq!(doc.history().labels.len(), 1);
    assert!(doc.undo());
    assert_eq!(doc.text(), ROCK);
    // An edit that changes nothing is not a step.
    doc.set(&p("params/moss_amount"), "0.6").unwrap();
    assert_eq!(doc.history().labels.len(), 1);
    assert!(!doc.is_dirty());
}

#[test]
fn each_document_has_its_own_undo() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs.open(NOTE).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.1")
        .unwrap();
    f.docs
        .get_mut(NOTE)
        .unwrap()
        .replace_text("# notes\nline two\nline three\n", "Type")
        .unwrap();
    // Cmd+Z acts on the focused document (the note), never on the material.
    assert!(f.docs.undo_active());
    assert_eq!(f.docs.get(NOTE).unwrap().text(), "# notes\nline two\n");
    assert!(f.docs.get(MAT).unwrap().is_dirty());
    f.docs.activate(MAT);
    assert!(f.docs.undo_active());
    assert_eq!(f.docs.get(MAT).unwrap().text(), ROCK);
    assert!(!f.docs.undo_active(), "nothing left in this document");
}

#[test]
fn a_ron_document_refuses_text_that_does_not_parse() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    let doc = f.docs.get_mut(MAT).unwrap();
    assert!(doc.replace_text("( broken", "Type").is_err());
    assert_eq!(doc.text(), ROCK);
    assert!(doc.set(&p("nope/x"), "1").is_err());
    f.docs.open(NOTE).unwrap();
    assert!(matches!(
        f.docs.get_mut(NOTE).unwrap().set(&p("a"), "1"),
        Err(DocumentError::NotRon { .. })
    ));
}

#[test]
fn save_writes_one_line_and_save_all_saves_every_dirty_document() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs.open(NOTE).unwrap();
    // Nothing dirty: a save does not touch the file.
    assert_eq!(f.docs.save(MAT).unwrap(), Saved::Unchanged);
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    f.docs
        .get_mut(NOTE)
        .unwrap()
        .replace_text("changed\n", "Type")
        .unwrap();
    assert_eq!(f.docs.dirty(), [MAT, NOTE]);
    assert!(f.docs.any_dirty());
    let results = f.docs.save_all();
    assert!(results.iter().all(|(_, r)| matches!(r, Ok(Saved::Written))));
    assert!(!f.docs.any_dirty());
    assert_eq!(read(&f, NOTE), "changed\n");
    let saved = read(&f, MAT);
    assert!(saved.contains("moss_amount: 0.9,   // wet"));
    assert_eq!(prism_doc::diff_lines(ROCK, &saved), (1, 1), "one line");
    // Undo after a save makes it dirty relative to the new file.
    assert!(f.docs.get_mut(MAT).unwrap().undo());
    assert!(f.docs.get(MAT).unwrap().is_dirty());
    // No stray temporary files.
    let names: Vec<_> = fs::read_dir(f.root.join("assets/materials"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["rock.mat.ron"]);
}

#[test]
fn closing_with_unsaved_changes_asks_first() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs.open(NOTE).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    assert_eq!(
        f.docs.close(MAT, CloseMode::IfClean).unwrap(),
        Closed::NeedsConfirmation
    );
    assert_eq!(f.docs.len(), 2, "still open");
    // Discard throws the edits away; the file is unchanged.
    assert_eq!(f.docs.close(MAT, CloseMode::Discard).unwrap(), Closed::Yes);
    assert_eq!(read(&f, MAT), ROCK);
    assert_eq!(
        f.docs.active(),
        Some(NOTE),
        "focus moved to the neighbour tab"
    );
    // A clean one closes at once.
    assert_eq!(f.docs.close(NOTE, CloseMode::IfClean).unwrap(), Closed::Yes);
    assert_eq!(
        f.docs.close(NOTE, CloseMode::IfClean).unwrap(),
        Closed::NotOpen
    );
    // Save first.
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.2")
        .unwrap();
    assert_eq!(
        f.docs.close(MAT, CloseMode::SaveFirst).unwrap(),
        Closed::Yes
    );
    assert!(read(&f, MAT).contains("0.2"));
    assert!(f.docs.is_empty());
}

#[test]
fn the_window_title_follows_the_active_document() {
    let mut f = fixture();
    assert_eq!(f.docs.window_title("demo"), "Prism Studio · demo");
    f.docs.open(MAT).unwrap();
    assert_eq!(
        f.docs.window_title("demo"),
        "Prism Studio · demo · rock.mat.ron"
    );
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("type"), "\"x\"")
        .unwrap();
    assert!(f.docs.window_title("demo").ends_with("rock.mat.ron •"));
}

// ---- external changes ----

#[test]
fn a_clean_document_reloads_silently() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("type"), "\"a\"")
        .unwrap();
    f.docs.save(MAT).unwrap();
    let rev = f.docs.get(MAT).unwrap().revision();
    // An editor writes a new version.
    let theirs = ROCK.replace("0.6", "0.77");
    fs::write(f.root.join(MAT), &theirs).unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    assert_eq!(ev, [DocEvent::Reloaded(MAT.into())]);
    let doc = f.docs.get(MAT).unwrap();
    assert_eq!(doc.text(), theirs);
    assert!(!doc.is_dirty());
    assert!(doc.external().is_none());
    assert!(doc.revision() > rev);
    assert!(
        !doc.can_undo(),
        "a reload from outside drops the undo steps"
    );
}

#[test]
fn our_own_save_is_not_an_external_change() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    f.docs.save(MAT).unwrap();
    // The watcher reports the file we just wrote.
    let ev = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(
        f.docs.get(MAT).unwrap().can_undo(),
        "the undo steps survive"
    );
}

#[test]
fn a_dirty_document_is_asked_never_overwritten() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    let mine = f.docs.get(MAT).unwrap().text().to_string();
    let theirs = ROCK.replace("\"rock\"", "\"granite\"");
    fs::write(f.root.join(MAT), &theirs).unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    assert_eq!(ev, [DocEvent::Conflict(MAT.into())]);
    let doc = f.docs.get(MAT).unwrap();
    assert_eq!(doc.text(), mine, "my edits are untouched");
    assert!(
        matches!(doc.external(), Some(External::Changed { theirs: t, deferred: false }) if *t == theirs)
    );
    assert_eq!(doc.external_diff(), Some((2, 2)));
    // The same event again does not prompt twice.
    let again = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    assert!(again.is_empty(), "{again:?}");
    // A save is refused until it is decided, and the disk keeps theirs.
    assert!(matches!(
        f.docs.save(MAT),
        Err(DocumentError::ExternalChange(_))
    ));
    assert_eq!(read(&f, MAT), theirs);
}

#[test]
fn keep_mine_then_save_overwrites() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    let mine = f.docs.get(MAT).unwrap().text().to_string();
    fs::write(f.root.join(MAT), ROCK.replace("\"rock\"", "\"granite\"")).unwrap();
    f.docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    f.docs.resolve(MAT, Resolution::KeepMine).unwrap();
    assert!(f.docs.get(MAT).unwrap().external().is_none());
    assert!(f.docs.get(MAT).unwrap().is_dirty());
    assert_eq!(f.docs.save(MAT).unwrap(), Saved::Written);
    assert_eq!(read(&f, MAT), mine);
}

#[test]
fn take_theirs_is_undoable_so_my_work_can_come_back() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    let mine = f.docs.get(MAT).unwrap().text().to_string();
    let theirs = ROCK.replace("\"rock\"", "\"granite\"");
    fs::write(f.root.join(MAT), &theirs).unwrap();
    f.docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    f.docs.resolve(MAT, Resolution::TakeTheirs).unwrap();
    let doc = f.docs.get_mut(MAT).unwrap();
    assert_eq!(doc.text(), theirs);
    assert!(!doc.is_dirty());
    assert!(doc.external().is_none());
    assert_eq!(doc.undo_label(), Some("Take the changes from disk"));
    // Undo brings mine back, dirty against what is now on disk.
    assert!(doc.undo());
    assert_eq!(doc.text(), mine);
    assert!(doc.is_dirty());
}

#[test]
fn decide_later_keeps_the_flag_and_blocks_the_save() {
    let mut f = fixture();
    f.docs.open(NOTE).unwrap();
    f.docs
        .get_mut(NOTE)
        .unwrap()
        .replace_text("mine\n", "Type")
        .unwrap();
    fs::write(f.root.join(NOTE), "theirs\n").unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(NOTE, ChangeKind::Modified, &f.root)]);
    assert_eq!(ev, [DocEvent::Conflict(NOTE.into())]);
    f.docs.resolve(NOTE, Resolution::Later).unwrap();
    assert!(matches!(
        f.docs.get(NOTE).unwrap().external(),
        Some(External::Changed { deferred: true, .. })
    ));
    // Another change keeps it deferred (no new prompt for the same text).
    let ev = f
        .docs
        .apply_changes(&[change(NOTE, ChangeKind::Modified, &f.root)]);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(f.docs.save(NOTE).is_err());
    f.docs.resolve(NOTE, Resolution::TakeTheirs).unwrap();
    assert_eq!(f.docs.get(NOTE).unwrap().text(), "theirs\n");
}

#[test]
fn the_same_change_on_both_sides_is_no_conflict() {
    let mut f = fixture();
    f.docs.open(NOTE).unwrap();
    f.docs
        .get_mut(NOTE)
        .unwrap()
        .replace_text("same\n", "Type")
        .unwrap();
    fs::write(f.root.join(NOTE), "same\n").unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(NOTE, ChangeKind::Modified, &f.root)]);
    assert!(ev.is_empty());
    assert!(!f.docs.get(NOTE).unwrap().is_dirty());
}

#[test]
fn a_deleted_file_orphans_the_document_and_save_brings_it_back() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    fs::remove_file(f.root.join(MAT)).unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Removed, &f.root)]);
    assert_eq!(ev, [DocEvent::Orphaned(MAT.into())]);
    let doc = f.docs.get(MAT).unwrap();
    assert!(doc.is_orphaned());
    assert!(doc.text().contains("0.9"), "the text is kept");
    assert_eq!(doc.title(), "rock.mat.ron (deleted)");
    assert!(doc.needs_save());
    // A second removal event is not news.
    assert!(
        f.docs
            .apply_changes(&[change(MAT, ChangeKind::Removed, &f.root)])
            .is_empty()
    );
    // Closing asks, because the text would be lost.
    assert_eq!(
        f.docs.close(MAT, CloseMode::IfClean).unwrap(),
        Closed::NeedsConfirmation
    );
    // Saving writes the file again.
    assert_eq!(f.docs.save(MAT).unwrap(), Saved::Written);
    assert!(!f.docs.get(MAT).unwrap().is_orphaned());
    assert!(read(&f, MAT).contains("0.9"));
}

#[test]
fn a_clean_orphan_comes_back_when_the_file_does() {
    let mut f = fixture();
    f.docs.open(NOTE).unwrap();
    fs::remove_file(f.root.join(NOTE)).unwrap();
    f.docs
        .apply_changes(&[change(NOTE, ChangeKind::Removed, &f.root)]);
    assert!(f.docs.get(NOTE).unwrap().is_orphaned());
    // The file is back as it was (git checkout): restored, nothing else.
    fs::write(f.root.join(NOTE), "# notes\nline two\n").unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(NOTE, ChangeKind::Created, &f.root)]);
    assert_eq!(ev, [DocEvent::Restored(NOTE.into())]);
    assert!(!f.docs.get(NOTE).unwrap().is_orphaned());
    // Or with other text: a clean document reloads it.
    fs::remove_file(f.root.join(NOTE)).unwrap();
    f.docs
        .apply_changes(&[change(NOTE, ChangeKind::Removed, &f.root)]);
    fs::write(f.root.join(NOTE), "new\n").unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(NOTE, ChangeKind::Created, &f.root)]);
    assert_eq!(ev, [DocEvent::Reloaded(NOTE.into())]);
    assert_eq!(f.docs.get(NOTE).unwrap().text(), "new\n");
}

#[test]
fn an_unparseable_write_does_not_replace_the_text() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    // A half-written save from another program.
    fs::write(f.root.join(MAT), "( type: \"rock\", params: (").unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    assert!(matches!(&ev[..], [DocEvent::ExternalInvalid(r, _)] if r == MAT));
    let doc = f.docs.get(MAT).unwrap();
    assert_eq!(doc.text(), ROCK);
    assert!(matches!(doc.external(), Some(External::Invalid { .. })));
    // The completed write clears it and reloads.
    let theirs = ROCK.replace("0.6", "0.7");
    fs::write(f.root.join(MAT), &theirs).unwrap();
    let ev = f
        .docs
        .apply_changes(&[change(MAT, ChangeKind::Modified, &f.root)]);
    assert_eq!(ev, [DocEvent::Reloaded(MAT.into())]);
    assert!(f.docs.get(MAT).unwrap().external().is_none());
    assert_eq!(f.docs.get(MAT).unwrap().text(), theirs);
}

#[test]
fn a_save_never_overwrites_a_change_it_has_not_seen() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    // Another program wrote the file and the watcher has not told us yet.
    let theirs = ROCK.replace("\"rock\"", "\"granite\"");
    fs::write(f.root.join(MAT), &theirs).unwrap();
    assert!(matches!(
        f.docs.save(MAT),
        Err(DocumentError::ExternalChange(_))
    ));
    assert_eq!(read(&f, MAT), theirs, "not overwritten");
    assert!(matches!(
        f.docs.get(MAT).unwrap().external(),
        Some(External::Changed { .. })
    ));
}

#[test]
fn a_renamed_file_keeps_its_document() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    f.docs
        .get_mut(MAT)
        .unwrap()
        .set(&p("type"), "\"x\"")
        .unwrap();
    let new = "assets/materials/stone.mat.ron";
    fs::rename(f.root.join(MAT), f.root.join(new)).unwrap();
    let ev = f.docs.apply_changes(&[change(
        new,
        ChangeKind::Renamed {
            from: f.root.join(MAT),
        },
        &f.root,
    )]);
    assert_eq!(
        ev,
        [DocEvent::Renamed {
            from: MAT.into(),
            to: new.into()
        }]
    );
    assert!(f.docs.get(MAT).is_none());
    let doc = f.docs.get(new).unwrap();
    assert!(doc.is_dirty(), "its edits came along");
    assert_eq!(f.docs.active(), Some(new));
    assert_eq!(f.docs.save(new).unwrap(), Saved::Written);
    assert!(read(&f, new).contains("\"x\""));
}

#[test]
fn read_only_documents_refuse_edits_and_saves() {
    let mut f = fixture();
    f.docs.open(MAT).unwrap();
    let doc = f.docs.get_mut(MAT).unwrap();
    doc.set_read_only(Some("written by a newer Studio".into()));
    assert!(matches!(
        doc.set(&p("type"), "\"x\""),
        Err(DocumentError::ReadOnly { .. })
    ));
    assert!(!doc.undo());
    assert!(matches!(
        f.docs.save(MAT),
        Err(DocumentError::ReadOnly { .. })
    ));
}

/// Against the real watcher: a write by "another program" reaches an open document.
#[test]
fn the_real_watcher_feeds_the_manager() {
    use prism_studio_core::scaffold::{NewProject, create_project};
    use prism_studio_core::watch::{ProjectWatcher, WatchConfig};
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let project = create_project(&dir.path().join("demo"), &NewProject::new("demo"))
        .unwrap()
        .project;
    fs::create_dir_all(project.root().join("assets/materials")).unwrap();
    fs::write(project.root().join(MAT), ROCK).unwrap();
    let registry = Arc::new(KindRegistry::builtin());
    let config = WatchConfig {
        debounce: Duration::from_millis(150),
        ..WatchConfig::default()
    };
    let watcher = ProjectWatcher::start(&project, registry.clone(), config).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let mut docs = Documents::new(project.root(), registry);
    docs.open(MAT).unwrap();
    let theirs = ROCK.replace("0.6", "0.42");
    fs::write(project.root().join(MAT), &theirs).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut events = Vec::new();
    while Instant::now() < deadline && events.is_empty() {
        if let Ok(batch) = watcher.recv_timeout(Duration::from_millis(250)) {
            events.extend(docs.apply_batch(&batch));
        }
    }
    assert_eq!(events, [DocEvent::Reloaded(MAT.into())]);
    assert_eq!(docs.get(MAT).unwrap().text(), theirs);
}
