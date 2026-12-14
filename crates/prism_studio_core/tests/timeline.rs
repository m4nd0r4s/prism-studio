//! The project timeline, the safety net and the undo of closed documents (S10), with no window.
//!
//! The crash test really kills a process: the test binary runs itself as a child, the child edits
//! and autosaves and calls `abort()`, and the parent opens the project again and restores.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use prism_doc::Path as DocPath;
use prism_studio_core::document::{CloseMode, Documents};
use prism_studio_core::history::SnapKind;
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::session::{EntryKind, LibraryStatus, Session, Stepped};

const ROCK: &str = "// rock\n(\n    type: \"rock\",\n    params: (\n        moss_amount: 0.6,\n    ),\n    textures: ( moss: \"textures/moss.png\" ),\n)\n";
const STONE: &str =
    "// stone\n(\n    type: \"stone\",\n    params: (\n        grit: 1.0,\n    ),\n)\n";
const ROCK_REL: &str = "assets/materials/rock.mat.ron";
const STONE_REL: &str = "assets/materials/stone.mat.ron";
const NOTES_REL: &str = "assets/notes.md";

fn p(s: &str) -> DocPath {
    s.parse().unwrap()
}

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
    fs::write(dir.join(ROCK_REL), ROCK).unwrap();
    fs::write(dir.join(STONE_REL), STONE).unwrap();
    fs::write(dir.join(NOTES_REL), "# notes\n").unwrap();
    fs::write(
        dir.join("assets/textures/moss.png"),
        [0x89, b'P', b'N', b'G'],
    )
    .unwrap();
}

fn open(root: &Path) -> Session {
    let mut s = Session::open(root, None).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    s
}

fn text(s: &Session, rel: &str) -> String {
    s.docs().get(rel).unwrap().text().to_string()
}

#[test]
fn one_timeline_walks_documents_and_the_project_stack() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open(STONE_REL).unwrap();

    // 1 a stone edit, 2 a project group (a rename), 3 an edit of the notes, 4 another stone edit
    s.docs_mut()
        .get_mut(STONE_REL)
        .unwrap()
        .set(&p("params/grit"), "2.0")
        .unwrap();
    s.rename_asset("textures/moss.png", "lichen.png").unwrap();
    s.docs_mut().open(NOTES_REL).unwrap();
    s.docs_mut()
        .get_mut(NOTES_REL)
        .unwrap()
        .replace_text("# notes\nmore\n", "Edit notes")
        .unwrap();
    s.docs_mut()
        .get_mut(STONE_REL)
        .unwrap()
        .set(&p("params/grit"), "3.0")
        .unwrap();

    let tl = s.timeline();
    let labels: Vec<&str> = tl.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Set params/grit",
            "Rename moss.png to lichen.png",
            "Edit notes",
            "Set params/grit"
        ]
    );
    assert_eq!(tl[1].kind, EntryKind::Project);
    assert!(tl.iter().all(|e| e.applied));
    assert!(
        tl.windows(2)
            .all(|w| w[0].seq < w[1].seq && w[0].at <= w[1].at)
    );
    assert_eq!(tl[2].files, [NOTES_REL]);
    assert!(tl[2].summary().contains("1 edit"), "{}", tl[2].summary());

    // undo (project): newest first, whatever the document or stack
    assert_eq!(s.undo_project_label().as_deref(), Some("Set params/grit"));
    assert!(s.undo_project().done());
    assert!(text(&s, STONE_REL).contains("grit: 2.0"));
    assert_eq!(s.undo_project_label().as_deref(), Some("Edit notes"));
    assert!(s.undo_project().done());
    assert_eq!(text(&s, NOTES_REL), "# notes\n");
    let r = s.undo_project();
    assert!(matches!(r, Stepped::Project(_)), "{r:?}");
    assert!(root.join("assets/textures/moss.png").is_file());
    assert!(s.undo_project().done());
    assert!(text(&s, STONE_REL).contains("grit: 1.0"));
    assert!(matches!(s.undo_project(), Stepped::Nothing));

    // redo (project): oldest undone first
    assert!(s.redo_project().done());
    assert!(text(&s, STONE_REL).contains("grit: 2.0"));
    assert!(matches!(s.redo_project(), Stepped::Project(_)));
    assert!(root.join("assets/textures/lichen.png").is_file());
    assert!(s.redo_project().done());
    assert_eq!(text(&s, NOTES_REL), "# notes\nmore\n");
    assert!(s.redo_project().done());
    assert!(text(&s, STONE_REL).contains("grit: 3.0"));
    assert!(matches!(s.redo_project(), Stepped::Nothing));

    // jump back to just after the first stone edit, then forward to the end
    let tl = s.timeline();
    let (n, last) = s.jump_to(tl[0].seq);
    assert!(last.done() && n == 3, "{n} {last:?}");
    assert!(text(&s, STONE_REL).contains("grit: 2.0"));
    assert_eq!(text(&s, NOTES_REL), "# notes\n");
    assert!(root.join("assets/textures/moss.png").is_file());
    // an entry in the middle: after the rename, before the notes edit
    let (n, _) = s.jump_to(tl[1].seq);
    assert_eq!(n, 1);
    assert!(root.join("assets/textures/lichen.png").is_file());
    let end = s.timeline().last().unwrap().seq;
    let (n, _) = s.jump_to(end);
    assert_eq!(n, 2);
    assert_eq!(text(&s, NOTES_REL), "# notes\nmore\n");
    assert!(text(&s, STONE_REL).contains("grit: 3.0"));
}

#[test]
fn a_project_group_that_rewrites_an_open_document_says_it_dropped_its_steps() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open(ROCK_REL).unwrap();
    s.docs_mut()
        .get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    s.docs_mut().save(ROCK_REL).unwrap();
    s.rename_asset("textures/moss.png", "lichen.png").unwrap();
    // the clean referrer reloaded with the rewritten reference; its steps no longer fit the text
    assert!(text(&s, ROCK_REL).contains("lichen.png"));
    assert!(!s.docs().get(ROCK_REL).unwrap().can_undo());
    let tl = s.timeline();
    let kinds: Vec<EntryKind> = tl.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [EntryKind::Project, EntryKind::Discarded]);
    assert!(
        tl[1].label.starts_with("Dropped 1 step of"),
        "{}",
        tl[1].label
    );
}

#[test]
fn a_closed_documents_stack_survives_and_stacks_work_after_save() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open(ROCK_REL).unwrap();
    s.docs_mut()
        .get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.9")
        .unwrap();
    s.docs_mut().save(ROCK_REL).unwrap();
    // after a save the stack is still there: undo makes it dirty again
    assert!(s.docs_mut().get_mut(ROCK_REL).unwrap().undo());
    assert!(s.docs().get(ROCK_REL).unwrap().is_dirty());
    assert!(s.docs_mut().get_mut(ROCK_REL).unwrap().redo());
    assert!(!s.docs().get(ROCK_REL).unwrap().is_dirty());
    // close it clean: the stack is kept
    s.docs_mut().close(ROCK_REL, CloseMode::IfClean).unwrap();
    assert!(s.docs().get(ROCK_REL).is_none());
    assert_eq!(s.docs().retired(), [ROCK_REL]);
    assert_eq!(s.timeline().len(), 1, "its step is still on the timeline");
    // an undo of the project opens it again and takes the step back
    let r = s.undo_project();
    assert!(r.done(), "{r:?}");
    assert!(text(&s, ROCK_REL).contains("moss_amount: 0.6"));
    assert!(s.docs().get(ROCK_REL).unwrap().is_dirty());

    // closed again, and the file changes under it: the stack no longer fits and goes
    s.docs_mut().save(ROCK_REL).unwrap();
    s.docs_mut().close(ROCK_REL, CloseMode::IfClean).unwrap();
    fs::write(root.join(ROCK_REL), "// other\n(\n    type: \"rock\",\n)\n").unwrap();
    s.docs_mut().open(ROCK_REL).unwrap();
    assert!(!s.docs().get(ROCK_REL).unwrap().can_undo());
}

#[test]
fn a_new_edit_after_an_undo_says_what_it_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open(STONE_REL).unwrap();
    fn d(s: &mut Session) -> &mut prism_studio_core::document::Document {
        s.docs_mut().get_mut(STONE_REL).unwrap()
    }
    d(&mut s).set(&p("params/grit"), "2.0").unwrap();
    d(&mut s).set(&p("params/grit"), "3.0").unwrap();
    d(&mut s).set(&p("params/grit"), "4.0").unwrap();
    assert!(s.undo_project().done());
    assert!(s.undo_project().done());
    d(&mut s).set(&p("params/grit"), "9.0").unwrap();
    let tl = s.timeline();
    let note = tl
        .iter()
        .find(|e| e.kind == EntryKind::Discarded)
        .expect("a note");
    assert_eq!(note.edits, 2);
    assert!(note.label.contains("2 undone steps"), "{}", note.label);
    assert_eq!(note.summary(), "2 steps dropped");
    // the dropped steps are gone, not kept as a second branch
    assert!(!tl.iter().any(|e| !e.applied && e.kind == EntryKind::Docs));
    // the note sits between the step that stayed and the new one
    let kinds: Vec<EntryKind> = tl.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [EntryKind::Docs, EntryKind::Discarded, EntryKind::Docs]
    );
}

#[test]
fn a_linked_group_is_one_entry_and_undoes_in_both_files_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open(ROCK_REL).unwrap();
    s.docs_mut().open(STONE_REL).unwrap();
    s.docs_mut()
        .linked_group::<(), prism_studio_core::document::DocumentError>(
            "Make both harder",
            &[ROCK_REL, STONE_REL],
            |docs| {
                docs.get_mut(ROCK_REL)
                    .unwrap()
                    .set(&p("params/moss_amount"), "1.0")?;
                docs.get_mut(STONE_REL)
                    .unwrap()
                    .set(&p("params/grit"), "5.0")?;
                Ok(())
            },
        )
        .unwrap();
    let tl = s.timeline();
    assert_eq!(tl.len(), 1);
    assert_eq!(tl[0].label, "Make both harder");
    assert_eq!(tl[0].files.len(), 2);
    assert_eq!(tl[0].edits, 2);
    // one undo (project) takes back both, one redo applies both
    assert!(s.undo_project().done());
    assert!(text(&s, ROCK_REL).contains("moss_amount: 0.6"));
    assert!(text(&s, STONE_REL).contains("grit: 1.0"));
    assert!(s.timeline().iter().all(|e| !e.applied));
    assert!(s.redo_project().done());
    assert!(text(&s, ROCK_REL).contains("moss_amount: 1.0"));
    assert!(text(&s, STONE_REL).contains("grit: 5.0"));
}

#[test]
fn saves_keep_snapshots_and_a_restore_is_an_undoable_edit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut s = open(&root);
    s.docs_mut().open(ROCK_REL).unwrap();
    s.docs_mut()
        .get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.7")
        .unwrap();
    s.docs_mut().save(ROCK_REL).unwrap();
    s.docs_mut()
        .get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.8")
        .unwrap();
    s.docs_mut().save(ROCK_REL).unwrap();
    let list = s.docs().history().list(ROCK_REL);
    assert_eq!(list.len(), 3, "{list:?}");
    assert_eq!(
        list[2].kind,
        SnapKind::Base,
        "the text the first save replaced"
    );
    assert_eq!(
        s.docs().history().read(ROCK_REL, &list[2].id).as_deref(),
        Some(ROCK)
    );
    // restore the first version: an edit of the document, dirty, undoable
    let base = list[2].id.clone();
    s.docs_mut().restore_snapshot(ROCK_REL, &base).unwrap();
    assert_eq!(text(&s, ROCK_REL), ROCK);
    assert!(s.docs().get(ROCK_REL).unwrap().is_dirty());
    assert_eq!(
        s.docs().get(ROCK_REL).unwrap().undo_label(),
        Some("Restore an earlier version")
    );
    assert!(s.undo_project().done());
    assert!(text(&s, ROCK_REL).contains("moss_amount: 0.8"));
}

#[test]
fn autosave_writes_only_dirty_documents_and_a_save_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut docs = Documents::new(&root, Arc::new(KindRegistry::builtin()));
    docs.set_autosave_every(Duration::from_millis(50));
    docs.open(ROCK_REL).unwrap();
    docs.open(STONE_REL).unwrap();
    let t0 = Instant::now();
    assert!(docs.autosave(t0).is_empty());
    docs.get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.2")
        .unwrap();
    // the timer starts when the edits do; before it runs out nothing is written
    assert!(docs.autosave(t0).is_empty());
    assert!(docs.autosave(t0 + Duration::from_millis(10)).is_empty());
    let wrote = docs.autosave(t0 + Duration::from_millis(80));
    assert_eq!(wrote, [ROCK_REL], "only the dirty one");
    // nothing changed since: not written again
    assert!(docs.autosave(t0 + Duration::from_millis(200)).is_empty());
    let rec = docs.history().recoveries();
    assert_eq!(rec.len(), 1);
    assert!(rec[0].text.contains("moss_amount: 0.2"));
    // a save clears it
    docs.save(ROCK_REL).unwrap();
    assert!(docs.history().recoveries().is_empty());
    // dirty again and autosaved; undone back to the saved text: the autosave goes
    docs.get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.3")
        .unwrap();
    docs.autosave(t0 + Duration::from_millis(300));
    docs.autosave(t0 + Duration::from_millis(400));
    assert_eq!(docs.history().recoveries().len(), 1);
    docs.get_mut(ROCK_REL).unwrap().undo();
    docs.autosave(t0 + Duration::from_millis(500));
    assert!(docs.history().recoveries().is_empty());
}

#[test]
fn closing_without_saving_keeps_the_text_in_the_history_and_nothing_to_recover() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let mut docs = Documents::new(&root, Arc::new(KindRegistry::builtin()));
    docs.set_autosave_every(Duration::ZERO);
    docs.open(ROCK_REL).unwrap();
    docs.get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.2")
        .unwrap();
    let t = Instant::now();
    docs.autosave(t);
    docs.autosave(t);
    assert_eq!(docs.history().recoveries().len(), 1);
    docs.close(ROCK_REL, CloseMode::Discard).unwrap();
    assert!(docs.history().recoveries().is_empty());
    let list = docs.history().list(ROCK_REL);
    assert_eq!(list[0].kind, SnapKind::Discarded);
    assert!(
        docs.history()
            .read(ROCK_REL, &list[0].id)
            .unwrap()
            .contains("moss_amount: 0.2")
    );
    assert!(docs.recoverable().is_empty());
}

/// The child half of the crash test: edits, autosaves, and dies without a word.
#[test]
fn crash_child() {
    let Some(dir) = std::env::var_os("PRISM_CRASH_DIR") else {
        return; // an ordinary run of the suite: nothing to do
    };
    let root = PathBuf::from(dir);
    let mut docs = Documents::new(&root, Arc::new(KindRegistry::builtin()));
    docs.set_autosave_every(Duration::ZERO);
    docs.open(ROCK_REL).unwrap();
    docs.open(STONE_REL).unwrap();
    docs.get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.123")
        .unwrap();
    docs.get_mut(STONE_REL)
        .unwrap()
        .set(&p("params/grit"), "7.5")
        .unwrap();
    let t = Instant::now();
    docs.autosave(t); // starts the timers
    assert_eq!(docs.autosave(t).len(), 2);
    // an edit after the last autosave is lost, as it would be in a crash
    docs.get_mut(ROCK_REL)
        .unwrap()
        .set(&p("params/moss_amount"), "0.999")
        .unwrap();
    std::process::abort();
}

#[test]
fn a_killed_process_leaves_work_that_a_reopen_offers_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("demo");
    project(&root);
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child", "--nocapture", "--test-threads=1"])
        .env("PRISM_CRASH_DIR", &root)
        .status()
        .unwrap();
    assert!(!status.success(), "the child must have died: {status:?}");
    // the files on disk are untouched: nothing was saved
    assert_eq!(fs::read_to_string(root.join(ROCK_REL)).unwrap(), ROCK);

    // reopen: the project offers the work back, with what the file holds now
    let mut s = open(&root);
    let rec = s.docs().recoverable();
    let rels: Vec<&str> = rec.iter().map(|r| r.rel.as_str()).collect();
    assert_eq!(rels, [ROCK_REL, STONE_REL]);
    assert!(rec[0].unsaved.contains("moss_amount: 0.123"));
    assert_eq!(rec[0].disk, ROCK);
    assert!(!rec[0].disk_changed);
    let d = prism_studio_core::diff::diff(&rec[0].disk, &rec[0].unsaved);
    assert_eq!((d.added, d.removed), (1, 1));

    // restore the rock, throw the stone away
    s.docs_mut().restore_recovery(ROCK_REL).unwrap();
    s.docs_mut().discard_recovery(STONE_REL);
    let doc = s.docs().get(ROCK_REL).unwrap();
    assert!(doc.text().contains("moss_amount: 0.123"));
    assert!(doc.is_dirty(), "restored as unsaved, as it was");
    assert_eq!(doc.undo_label(), Some("Restore unsaved changes"));
    assert!(s.docs().recoverable().is_empty());
    assert_eq!(fs::read_to_string(root.join(STONE_REL)).unwrap(), STONE);
    // the thrown-away text is in the file's history
    let hist = s.docs().history().list(STONE_REL);
    assert_eq!(hist[0].kind, SnapKind::Discarded);
    // and the restore can be taken back
    assert!(s.undo_project().done());
    assert_eq!(text(&s, ROCK_REL), ROCK);
}
