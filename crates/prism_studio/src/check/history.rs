//! S10 in the scripted check: one undo model across the Studio.
//!
//! * the project timeline (one stack across documents, `Cmd+Z` follows the focus, *Undo (project)*
//!   walks the newest step, a click on a History row jumps, a new edit says what it dropped);
//! * the History panel's rows;
//! * the safety net: autosave, a crash (what a killed process leaves in `.prism/history/recovery`
//!   is put back after the project is closed), the recovery sheet, restoring one document;
//! * the file history: snapshots of a save, a diff against now, Restore as an undoable edit;
//! * the audit: every command table is classified, and a sample of the mutating commands of every
//!   editor is run on the fixture project: each must change something, and give every file back
//!   when undone (and again when redone).
//!
//! The real kill (a child process that `abort()`s, then a reopen) is the core test
//! `a_killed_process_leaves_work_that_a_reopen_offers_back`.

use std::collections::BTreeMap;

use prism_studio_core::session::EntryKind;

use super::*;
use crate::audit::{self, Undo};
use crate::history_ui::{HistoryCmd, RecoverCmd};
use crate::scene_model::{Preset, SceneCmd};

const NOTES: &str = "assets/notes.md";
const MOSSY_FILE: &str = "assets/materials/mossy.mat.ron";

type Fp = (BTreeMap<String, String>, BTreeMap<String, String>);

/// Every open document's text and every file under `assets/` (and `Prism.toml`).
fn fp(w: &World, root: &Path) -> Fp {
    let docs = session(w)
        .docs()
        .iter()
        .map(|d| (d.rel().to_string(), d.text().to_string()))
        .collect();
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p
                .strip_prefix(root)
                .map(|r| r.display().to_string())
                .unwrap_or_default();
            if p.is_dir() {
                out.insert(rel.clone(), "<dir>".into());
                walk(root, &p, out);
            } else {
                out.insert(
                    rel,
                    fs::read_to_string(&p).unwrap_or_else(|_| "<binary>".into()),
                );
            }
        }
    }
    let mut disk = BTreeMap::new();
    walk(root, &root.join("assets"), &mut disk);
    disk.insert(
        "Prism.toml".into(),
        fs::read_to_string(root.join("Prism.toml")).unwrap_or_default(),
    );
    (docs, disk)
}

#[derive(Resource)]
struct Snap(Fp);

#[derive(Resource)]
struct After(Fp);

#[derive(Resource)]
struct Kept(String);

#[derive(Resource, Default)]
struct Sampled(Vec<String>);

/// How many texts on screen contain `needle`.
fn texts(w: &mut World, needle: &str) -> usize {
    let mut q = w.query::<&Text>();
    q.iter(w).filter(|t| t.0.contains(needle)).count()
}

/// How many buttons and rows send a command `f` accepts.
fn sends(w: &mut World, f: impl Fn(&StudioCommand) -> bool) -> usize {
    let a = w
        .query::<&crate::ui::StudioButton>()
        .iter(w)
        .filter(|b| f(&b.0))
        .count();
    let b = w
        .query::<&Clickable>()
        .iter(w)
        .filter(|c| f(&c.command))
        .count();
    a + b
}

fn edit_doc(w: &mut World, rel: &str, f: impl Fn(&str) -> String, label: &str) {
    let s = w.resource_mut::<Studio>().into_inner();
    let d = s
        .session
        .as_mut()
        .expect("a project")
        .docs_mut()
        .get_mut(rel)
        .expect("an open document");
    let text = f(d.text());
    d.replace_text(&text, label).expect("an edit");
}

fn a(w: &mut World, c: AssetCmd) {
    w.write_message(StudioCommand::Assets(c));
}

fn hist(w: &mut World, c: HistoryCmd) {
    w.write_message(StudioCommand::History(c));
}

/// A name typed into the prompt and submitted, as one batch.
fn named_new(w: &mut World, make: AssetCmd, name: &str) {
    a(w, make);
    a(w, AssetCmd::EntryText(name.into()));
    a(w, AssetCmd::EntrySubmit);
}

/// Runs `cmds`, and checks the audit's claim: something changed, and one project undo gives
/// everything back (one redo does it again).
fn probe(
    p: &mut Prog,
    root: &Path,
    name: &'static str,
    cmds: impl Fn() -> Vec<StudioCommand> + Send + Sync + 'static,
) {
    let r1 = root.to_path_buf();
    p.act(3, &format!("audit: {name}"), move |w, _| {
        let before = fp(w, &r1);
        w.insert_resource(Snap(before));
        for c in cmds() {
            let k = audit::classify(&c);
            w.resource_mut::<Sampled>()
                .0
                .push(format!("{name}: {c:?} is {k:?}").chars().take(90).collect());
            w.write_message(c);
        }
    });
    let r2 = root.to_path_buf();
    p.act(
        10,
        &format!("audit: {name} changed something"),
        move |w, r| {
            let now = fp(w, &r2);
            let changed = now != w.resource::<Snap>().0;
            r.ok(
                changed,
                format!("{name}: the command changed a file or a document"),
            );
            w.insert_resource(After(now));
            hist(w, HistoryCmd::UndoProject);
        },
    );
    let r3 = root.to_path_buf();
    p.act(10, &format!("audit: {name} undone"), move |w, r| {
        let now = fp(w, &r3);
        let before = &w.resource::<Snap>().0;
        if now == *before {
            r.ok(
                true,
                format!("{name}: one project undo gives every file and document back"),
            );
        } else {
            let docs: Vec<_> = now
                .0
                .iter()
                .filter(|(k, v)| before.0.get(*k) != Some(*v))
                .map(|(k, _)| k.clone())
                .collect();
            let disk: Vec<_> = now
                .1
                .iter()
                .filter(|(k, v)| before.1.get(*k) != Some(*v))
                .map(|(k, _)| k.clone())
                .chain(before.1.keys().filter(|k| !now.1.contains_key(*k)).cloned())
                .collect();
            r.ok(
                false,
                format!(
                    "{name}: undo did not give everything back (documents {docs:?}, files {disk:?})"
                ),
            );
        }
        hist(w, HistoryCmd::RedoProject);
    });
    let r4 = root.to_path_buf();
    p.act(10, &format!("audit: {name} redone"), move |w, r| {
        let now = fp(w, &r4);
        r.ok(
            now == w.resource::<After>().0,
            format!("{name}: redo does it again, exactly"),
        );
        hist(w, HistoryCmd::UndoProject);
    });
    p.act(8, "audit: back to the start", |_, _| {});
}

pub fn run(p: &mut Prog, _shots: &Option<PathBuf>, root: &Path) {
    use StudioCommand as C;
    let root = root.to_path_buf();
    p.act(1, "S10: a sampling list", |w, _| {
        w.insert_resource(Sampled::default());
    });

    // ---- the timeline: one stack across documents -------------------------------------------
    p.act(2, "open two documents", |w, _| {
        w.write_message(C::OpenDocument {
            rel: NOTES.into(),
            line: None,
        });
        w.write_message(C::OpenDocument {
            rel: MOSSY_FILE.into(),
            line: None,
        });
    });
    p.act(
        6,
        "edit the notes, then the material, then a folder is made",
        |w, _| {
            edit_doc(w, NOTES, |t| format!("{t}one\n"), "Edit notes");
            edit_doc(
                w,
                MOSSY_FILE,
                |t| format!("{t}// two\n"),
                "Edit the material",
            );
            named_new(w, AssetCmd::NewFolder, "keep");
        },
    );
    p.act(8, "the timeline lists the three, newest last", |w, r| {
        let t = session(w).timeline();
        let live: Vec<_> = t
            .iter()
            .filter(|e| e.kind != EntryKind::Discarded)
            .collect();
        r.ok(
            live.len() >= 3 && live.iter().all(|e| e.applied),
            format!(
                "the timeline holds the edits of two documents and a folder ({})",
                live.len()
            ),
        );
        r.ok(
            live.last().is_some_and(|e| e.kind == EntryKind::Project)
                && live.iter().any(|e| e.label == "Edit notes")
                && live.iter().any(|e| e.label == "Edit the material"),
            "in the order they were made, with their names",
        );
        r.ok(
            session(w).undo_project_label().is_some(),
            "Undo (project) has a label",
        );
        // Cmd+Z follows the focus: the active document's own stack, not the newest step
        w.write_message(C::ActivateDocument(NOTES.into()));
    });
    p.act(4, "Cmd+Z follows the focus", |w, _| {
        w.write_message(C::Undo);
    });
    p.act(4, "only the focused document stepped back", |w, r| {
        r.ok(
            !doc_text(w, NOTES).contains("one\n"),
            "Undo with the notes focused took the notes' edit back",
        );
        r.ok(
            doc_text(w, MOSSY_FILE).contains("// two"),
            "and left the material's edit alone",
        );
        hist(w, HistoryCmd::UndoProject);
    });
    p.act(
        6,
        "Undo (project) takes the newest applied step: the folder",
        |w, r| {
            let t = session(w).timeline();
            r.ok(
                t.iter()
                    .filter(|e| e.kind == EntryKind::Project)
                    .all(|e| !e.applied),
                "the folder is undone first, whatever is focused",
            );
            hist(w, HistoryCmd::UndoProject);
        },
    );
    p.act(6, "and then the material's edit", |w, r| {
        r.ok(
            !doc_text(w, MOSSY_FILE).contains("// two"),
            "the next Undo (project) took the material's edit, in another document",
        );
        hist(w, HistoryCmd::RedoProject);
        hist(w, HistoryCmd::RedoProject);
        hist(w, HistoryCmd::RedoProject);
    });
    p.act(8, "redo walks back forward, across documents", |w, r| {
        r.ok(
            doc_text(w, MOSSY_FILE).contains("// two") && doc_text(w, NOTES).contains("one\n"),
            "Redo (project) put the edits of both documents back",
        );
    });

    // ---- the History panel -------------------------------------------------------------------
    p.act(2, "open the History panel", |w, _| {
        w.write_message(C::Dock(crate::dock::DockCmd::Open("studio.history".into())));
    });
    p.until("the History panel", 15, |w| page_ready(w, pages::HISTORY));
    p.act(8, "the panel lists the steps", |w, r| {
        let jumps: Vec<u64> = w
            .query::<&Clickable>()
            .iter(w)
            .filter_map(|c| match &c.command {
                C::History(HistoryCmd::Jump(s)) => Some(*s),
                _ => None,
            })
            .collect();
        r.ok(
            jumps.len() >= 3,
            format!("each row jumps to its step on a click ({})", jumps.len()),
        );
        // jump back to just after the first step: the notes' edit is the oldest
        let first = *jumps.iter().min().expect("a row");
        hist(w, HistoryCmd::Jump(first));
    });
    p.act(10, "a jump goes back through the documents", |w, r| {
        r.ok(
            doc_text(w, NOTES).contains("one\n") && !doc_text(w, MOSSY_FILE).contains("// two"),
            "Jump to the first step keeps it and undoes everything after, in every document",
        );
        // a new edit in a document that has an undone step drops it, and says so
        edit_doc(
            w,
            MOSSY_FILE,
            |t| format!("{t}// three\n"),
            "Edit the material again",
        );
    });
    p.act(8, "the branch is truncated, with a note", |w, r| {
        let t = session(w).timeline();
        let note = t.iter().find(|e| e.kind == EntryKind::Discarded);
        r.ok(
            note.is_some_and(|n| n.edits >= 1),
            "the timeline says how many undone steps the new edit discarded",
        );
        r.ok(
            texts(w, "dropped") >= 1,
            format!("the panel shows the note as a row ({:?})", {
                let mut q = w.query::<&Text>();
                q.iter(w).map(|t| t.0.clone()).take(40).collect::<Vec<_>>()
            }),
        );
        hist(w, HistoryCmd::Tab(crate::history_ui::Tab::Live));
    });
    p.act(6, "Live is empty without a game", |w, r| {
        r.ok(
            sends(w, |c| {
                matches!(c, StudioCommand::Live(crate::play_ui::LiveCmd::KeepAll))
            }) == 1,
            "the Live tab has Keep all and Discard all",
        );
        hist(w, HistoryCmd::Tab(crate::history_ui::Tab::Project));
    });

    // ---- file history: a save keeps a snapshot ---------------------------------------------
    p.act(3, "save the notes, then edit and save again", |w, _| {
        w.write_message(C::ActivateDocument(NOTES.into()));
        w.write_message(C::Save);
    });
    p.act(6, "a second version", |w, _| {
        edit_doc(w, NOTES, |t| format!("{t}four\n"), "Edit notes once more");
        w.write_message(C::Save);
    });
    p.act(8, "the file's history holds both", |w, r| {
        let list = session(w).docs().history().list(NOTES);
        r.ok(
            list.len() >= 2,
            format!(
                "two saves left snapshots in .prism/history ({})",
                list.len()
            ),
        );
        hist(w, HistoryCmd::ShowFile(NOTES.into()));
    });
    p.until("the File tab", 10, |w| {
        page_ready(w, pages::HISTORY)
            && sends(w, |c| {
                matches!(c, StudioCommand::History(HistoryCmd::Restore(_)))
            }) > 0
    });
    p.act(4, "diff the oldest snapshot against now", |w, r| {
        let id = session(w)
            .docs()
            .history()
            .list(NOTES)
            .last()
            .map(|s| s.id.clone())
            .expect("a snapshot");
        r.ok(
            sends(w, |c| {
                matches!(c, StudioCommand::History(HistoryCmd::Restore(_)))
            }) >= 2,
            "the File tab lists the snapshots",
        );
        hist(w, HistoryCmd::Preview(id));
    });
    p.act(8, "the diff is on screen, then Restore", |w, r| {
        r.ok(
            texts(w, "this version") == 1,
            "the diff against the text now is drawn",
        );
        let id = session(w)
            .docs()
            .history()
            .list(NOTES)
            .last()
            .map(|s| s.id.clone())
            .expect("a snapshot");
        let now = doc_text(w, NOTES);
        w.insert_resource(Kept(now));
        hist(w, HistoryCmd::Restore(id));
    });
    p.act(8, "Restore is an undoable edit", |w, r| {
        let was = w.resource::<Kept>().0.clone();
        r.ok(
            doc_text(w, NOTES) != was,
            "Restore put an earlier version in the document",
        );
        r.ok(
            session(w).docs().get(NOTES).is_some_and(|d| d.is_dirty()),
            "unsaved, until the user saves",
        );
        w.write_message(C::Undo);
    });
    p.act(6, "undo brings the text back", |w, r| {
        let was = w.resource::<Kept>().0.clone();
        r.ok(doc_text(w, NOTES) == was, "Cmd+Z takes a restore back");
    });

    // ---- autosave, a crash, the recovery sheet ---------------------------------------------
    p.act(3, "an unsaved edit", |w, _| {
        edit_doc(w, NOTES, |t| format!("{t}unsaved work\n"), "Typing");
    });
    {
        let root = root.clone();
        p.until(
            "the autosave is written (about every 30 s; the check shortens it)",
            20,
            move |_| {
                recovery_dir(&root).is_some_and(|d| d.join("assets%2Fnotes.md.unsaved").is_file())
            },
        );
    }
    {
        let root = root.clone();
        p.act(
            2,
            "the process 'dies': what it left is kept, then the Studio closes",
            move |w, r| {
                let dir = recovery_dir(&root).expect("a recovery directory");
                let stash = root
                    .parent()
                    .map(|p| p.join("crash_stash"))
                    .expect("a parent");
                let _ = fs::remove_dir_all(&stash);
                fs::create_dir_all(&stash).expect("a stash");
                for e in fs::read_dir(&dir).expect("a listing").flatten() {
                    fs::copy(e.path(), stash.join(e.file_name())).expect("a copy");
                }
                r.ok(
                    fs::read_dir(&stash).is_ok_and(|d| d.count() >= 1),
                    "the autosave of the unsaved notes is on disk",
                );
                w.write_message(C::CloseProject);
            },
        );
    }
    p.until("the close question", 10, |w| {
        matches!(studio(w).prompts.front(), Some(Prompt::CloseProject))
    });
    p.act(2, "Don't save", |w, _| {
        w.write_message(C::Answer(Answer::Discard));
    });
    p.until("back at the hub", 20, |w| !studio(w).is_open());
    {
        let root = root.clone();
        p.act(
            2,
            "a clean close removed the autosave; a crash would have left it: put it back",
            move |w, r| {
                r.ok(
                    recovery_dir(&root)
                        .is_none_or(|d| fs::read_dir(d).is_ok_and(|mut e| e.next().is_none())),
                    "a clean close (even Don't save) leaves nothing to recover",
                );
                let stash = root
                    .parent()
                    .map(|p| p.join("crash_stash"))
                    .expect("a parent");
                let dir = root.join(".prism/history/recovery");
                fs::create_dir_all(&dir).expect("a recovery directory");
                for e in fs::read_dir(&stash).expect("a stash").flatten() {
                    fs::copy(e.path(), dir.join(e.file_name())).expect("a copy");
                }
                w.write_message(C::OpenProject(root.clone()));
            },
        );
    }
    p.until("the project reopens with the sheet", 60, |w| {
        studio(w).is_open() && matches!(studio(w).prompts.front(), Some(Prompt::Recover))
    });
    p.act(6, "the sheet offers the document with its diff", |w, r| {
        let s = studio(w);
        r.ok(
            s.hist.recover.iter().any(|r| r.rel == NOTES),
            format!(
                "Restore unsaved changes lists the notes ({:?})",
                s.hist
                    .recover
                    .iter()
                    .map(|r| r.rel.clone())
                    .collect::<Vec<_>>()
            ),
        );
        r.ok(
            sends(w, |c| {
                matches!(
                    c,
                    StudioCommand::History(HistoryCmd::Recover(RecoverCmd::Pick(_)))
                )
            }) >= 1
                && (texts(w, "unsaved work") + texts(w, "// three")) >= 1,
            "with a row and the diff of the autosave against the file",
        );
        r.ok(
            !doc_text(w, NOTES).contains("unsaved work"),
            "nothing is restored until asked",
        );
        w.write_message(C::History(HistoryCmd::Recover(RecoverCmd::Restore(
            NOTES.into(),
        ))));
        w.write_message(C::History(HistoryCmd::Recover(RecoverCmd::DiscardAll)));
    });
    p.act(8, "restored as an unsaved, undoable edit", |w, r| {
        r.ok(
            doc_text(w, NOTES).contains("unsaved work")
                && session(w).docs().get(NOTES).is_some_and(|d| d.is_dirty()),
            "the notes have the unsaved work back, unsaved",
        );
        r.ok(
            !matches!(studio(w).prompts.front(), Some(Prompt::Recover)),
            "the sheet is gone once every document is decided",
        );
        w.write_message(C::Undo);
    });
    p.act(6, "undo of a restore", |w, r| {
        r.ok(
            !doc_text(w, NOTES).contains("unsaved work"),
            "Cmd+Z takes the restored text back to the file's",
        );
    });

    // ---- the audit -----------------------------------------------------------------------------
    p.act(2, "the tables are complete and say why", |_, r| {
        let mut total = 0;
        let mut bare = 0;
        let mut by = [0usize; 5];
        for (en, rows) in audit::TABLES {
            for (pat, k) in *rows {
                total += 1;
                match k {
                    Undo::Doc => by[0] += 1,
                    Undo::Linked => by[1] += 1,
                    Undo::Project => by[2] += 1,
                    Undo::Delegates => by[3] += 1,
                    Undo::Not(why) => {
                        by[4] += 1;
                        if why.len() < 10 {
                            bare += 1;
                            r.ok(
                                false,
                                format!("{en}: {pat} is not undoable and does not say why"),
                            );
                        }
                    }
                }
            }
        }
        r.ok(
            total > 200 && bare == 0,
            format!(
                "{total} commands classified ({} doc, {} linked, {} project, {} delegate, {} not undoable with a reason)",
                by[0], by[1], by[2], by[3], by[4]
            ),
        );
        r.ok(
            audit::classify(&C::Scene(SceneCmd::Delete)) == Undo::Doc
                && audit::classify(&C::Assets(AssetCmd::Move {
                    paths: Vec::new(),
                    dir: String::new(),
                })) == Undo::Project
                && matches!(audit::classify(&C::Quit), Undo::Not(_)),
            "classify() follows a wrapper to the enum it wraps",
        );
    });
    audit_samples(p, &root);
    p.act(2, "how much was sampled", |w, r| {
        let n = w.resource::<Sampled>().0.len();
        r.ok(
            n >= 20,
            format!("{n} commands of the editors were run and undone"),
        );
    });
}

fn recovery_dir(root: &Path) -> Option<PathBuf> {
    let d = root.join(".prism/history/recovery");
    d.is_dir().then_some(d)
}

/// A sample of the mutating commands of every editor: each is run, undone and redone.
fn audit_samples(p: &mut Prog, root: &Path) {
    use StudioCommand as C;
    let acm = |c: AssetCmd| C::Assets(c);
    let named_cmds = |make: AssetCmd, name: &'static str| {
        vec![
            C::Assets(make),
            C::Assets(AssetCmd::EntryText(name.into())),
            C::Assets(AssetCmd::EntrySubmit),
        ]
    };
    // setup that stays: a folder, a scene, an input map
    p.act(2, "audit setup: a folder", |w, _| {
        named_new(w, AssetCmd::NewFolder, "bin");
    });
    p.act(6, "scene", |w, _| {
        named_new(w, AssetCmd::NewScene, "stage2");
    });
    p.act(6, "input map", |w, _| {
        named_new(w, AssetCmd::NewInput, "controls");
    });
    p.act(8, "open the scene", |w, _| {
        a(w, AssetCmd::Open("stage2.scene.ron".into()));
    });
    p.until("the scene is open", 20, |w| {
        studio(w).scene.current.as_deref() == Some("assets/stage2.scene.ron")
            && studio(w).scene.scene.is_some()
    });

    // file operations: one group of the project stack each
    probe(p, root, "new folder", move || {
        named_cmds(AssetCmd::NewFolder, "audit")
    });
    probe(p, root, "new material", move || {
        named_cmds(AssetCmd::NewMaterial, "audit_mat")
    });
    probe(p, root, "rename an asset with its referrer", move || {
        vec![
            C::Assets(AssetCmd::Click {
                path: "materials/rock.mat.ron".into(),
                extend: false,
                range: false,
            }),
            C::Assets(AssetCmd::Rename),
            C::Assets(AssetCmd::EntryText("granite".into())),
            C::Assets(AssetCmd::EntrySubmit),
        ]
    });
    probe(p, root, "move an asset", move || {
        vec![acm(AssetCmd::Move {
            paths: vec!["materials/mossy.mat.ron".into()],
            dir: "bin".into(),
        })]
    });
    probe(p, root, "delete an asset", move || {
        vec![
            acm(AssetCmd::Click {
                path: "textures/ui/icon.png".into(),
                extend: false,
                range: false,
            }),
            acm(AssetCmd::Delete),
            acm(AssetCmd::ConfirmDelete),
        ]
    });
    probe(p, root, "make the scene the main scene", move || {
        vec![acm(AssetCmd::SetMainScene(Some("stage2.scene.ron".into())))]
    });
    probe(p, root, "change an import setting", move || {
        vec![acm(AssetCmd::SetImport {
            path: "textures/moss.png".into(),
            edit: prism_studio_core::import::ImportEdit::Srgb(false),
        })]
    });

    // the scene's commands: steps of the scene's own stack
    probe(p, root, "create an entity", || {
        vec![C::Scene(SceneCmd::Create {
            preset: Preset::Cube,
            parent: None,
        })]
    });
    p.act(4, "audit setup: a cube", |w, _| {
        scmd(
            w,
            SceneCmd::Create {
                preset: Preset::Cube,
                parent: None,
            },
        );
    });
    p.act(4, "select it", |w, _| select(w, "cube"));
    probe(p, root, "rename an entity", || {
        vec![C::Scene(SceneCmd::Rename {
            id: "cube".into(),
            name: "Crate".into(),
        })]
    });
    probe(p, root, "duplicate", || vec![C::Scene(SceneCmd::Duplicate)]);
    probe(p, root, "hide an entity", || {
        vec![C::Scene(SceneCmd::SetHidden {
            id: "cube".into(),
            hidden: true,
        })]
    });
    probe(p, root, "lock an entity", || {
        vec![C::Scene(SceneCmd::SetLocked {
            id: "cube".into(),
            locked: true,
        })]
    });
    probe(p, root, "disable an entity", || {
        vec![C::Scene(SceneCmd::SetEnabled {
            ids: vec!["cube".into()],
            enabled: false,
        })]
    });
    probe(p, root, "delete the selection", || {
        vec![
            C::Scene(SceneCmd::Select {
                id: "cube".into(),
                extend: false,
                range: false,
            }),
            C::Scene(SceneCmd::Delete),
        ]
    });

    // the input editor
    p.act(4, "open the input map", |w, _| {
        a(w, AssetCmd::Open("input/controls.input.ron".into()));
    });
    p.act(10, "audit setup: an action", |w, _| {
        w.write_message(C::Input(crate::input_editor::model::InputCmd::Add {
            name: "fire".into(),
            kind: prism_studio_core::input_map::Kind::Button,
        }));
    });
    probe(p, root, "add an action", || {
        vec![C::Input(crate::input_editor::model::InputCmd::Add {
            name: "jump".into(),
            kind: prism_studio_core::input_map::Kind::Button,
        })]
    });
    probe(p, root, "bind a key", || {
        vec![C::Input(crate::input_editor::model::InputCmd::AddBinding {
            action: "fire".into(),
            binding: prism_studio_core::input_map::Binding::Key("Space".into()),
        })]
    });
    probe(p, root, "rename an action", || {
        vec![C::Input(crate::input_editor::model::InputCmd::Rename {
            from: "fire".into(),
            to: "shoot".into(),
        })]
    });
    probe(p, root, "delete an action", || {
        vec![C::Input(crate::input_editor::model::InputCmd::Delete {
            name: "fire".into(),
            force: true,
        })]
    });
}
