//! The project timeline (S10): one ordered list of everything that can be undone, across every
//! document and the project stack, and the three things done with it: *Undo (project)*, *Redo
//! (project)* and *jump to here* (the History panel).
//!
//! **No new stack.** The documents keep their own [`DocUndo`](crate::undo::DocUndo) (`Cmd+Z`
//! follows the focus, as before) and the project stack keeps its file-level groups. What they share
//! is a number: every step and every group is stamped from one counter when it is made
//! ([`crate::undo::stamp`]), so the timeline is just their steps sorted by it. A step of a
//! cross-document group ([`Documents::linked_group`]: Apply to prefab, Make unique, an action
//! rename across scripts, an array apply that touches two files) is **one entry** with the files it
//! touched, and one undo takes all of them back or none. A project group (a move with its referrers
//! rewritten) is one entry too.
//!
//! **Branches.** The History keeps one branch. Undoing and then editing drops what could have been
//! redone (as every stack always did), and the timeline *says so*: a row *Discarded 3 steps* sits
//! where the new edit starts. Nothing is hidden, nothing is kept behind the user's back, and a
//! branch cannot be half applied.
//!
//! **Undo (project)** takes back the newest applied entry of the project, whatever file it is in;
//! **redo** applies the oldest undone one. A closed document's stack is kept for the session, so its
//! steps are on the timeline and undoing one opens the document again. **Jump to** an entry undoes
//! every applied entry after it and redoes every undone one up to it, one at a time, and stops at
//! the first that cannot be done (a document that moved on, an error), saying which.

use super::*;
use crate::document::Top;

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A step of one or more documents.
    Docs,
    /// A group of the project stack (files moved, created, deleted, rewritten).
    Project,
    /// A note that a new edit threw away steps that had been undone.
    Discarded,
}

/// One row of the History.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its place on the timeline; what [`Session::jump_to`] takes.
    pub seq: u64,
    /// When (Unix ms).
    pub at: u64,
    /// What the user did: `Set Ship.speed`, `Rename rock.mat.ron to stone.mat.ron`.
    pub label: String,
    /// What it is.
    pub kind: EntryKind,
    /// The project-relative files it touches (documents of the step, files of the group).
    pub files: Vec<String>,
    /// Applied (`false`: undone, can be redone).
    pub applied: bool,
    /// Bytes its edits insert (documents only).
    pub added: usize,
    /// Bytes its edits remove.
    pub removed: usize,
    /// How many edits (documents), files written (project) or steps dropped (a note).
    pub edits: usize,
}

impl Entry {
    /// The small diff summary of a row: `+120 B −40 B · 3 edits`, `3 files`, `3 steps dropped`.
    pub fn summary(&self) -> String {
        match self.kind {
            EntryKind::Discarded => format!("{} dropped", plural(self.edits, "step")),
            EntryKind::Project => plural(self.edits.max(self.files.len()), "file"),
            EntryKind::Docs => format!(
                "+{} \u{2212}{} \u{b7} {}",
                bytes(self.added),
                bytes(self.removed),
                plural(self.edits, "edit")
            ),
        }
    }
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn bytes(n: usize) -> String {
    if n >= 10_000 {
        format!("{:.1} kB", n as f64 / 1000.0)
    } else {
        format!("{n} B")
    }
}

/// What an undo, a redo or a jump of the project did.
#[derive(Debug)]
pub enum Stepped {
    /// Nothing to do.
    Nothing,
    /// A step of documents was taken (`rel`: the one that held it).
    Docs {
        /// The document that held the step (it is open now).
        rel: String,
        /// Its label.
        label: String,
    },
    /// A group of the project stack.
    Project(Applied),
    /// A cross-document group cannot be done because this document has later edits of its own.
    Blocked(String),
    /// The project stack refused (a dirty document in a file it would rewrite, a file that moved on).
    Failed(OpError),
}

impl Stepped {
    /// Whether something was undone or redone.
    pub fn done(&self) -> bool {
        matches!(self, Stepped::Docs { .. } | Stepped::Project(_))
    }
}

/// What a pick of the next undo or redo found.
enum Pick {
    Docs(Top),
    Project { seq: u64 },
}

impl Pick {
    fn group_seq(&self) -> u64 {
        match self {
            Pick::Docs(t) => t.group_seq,
            Pick::Project { seq } => *seq,
        }
    }
}

/// An entry that remembers the cross-document group it came from while the timeline is built.
struct Linked {
    link: Option<u64>,
    entry: Entry,
}

impl Session {
    /// The timeline, oldest first.
    pub fn timeline(&self) -> Vec<Entry> {
        let mut out: Vec<Linked> = Vec::new();
        for (rel, info) in self.docs.step_infos() {
            // the steps of one cross-document group are one entry
            let existing = info
                .link
                .and_then(|l| out.iter_mut().find(|e| e.link == Some(l)))
                .map(|e| &mut e.entry);
            match existing {
                Some(e) => {
                    e.seq = e.seq.min(info.seq);
                    e.at = e.at.min(info.at);
                    e.added += info.added;
                    e.removed += info.removed;
                    e.edits += info.edits;
                    e.applied &= info.applied;
                    if !e.files.contains(&rel) {
                        e.files.push(rel);
                    }
                }
                None => out.push(Linked {
                    link: info.link,
                    entry: Entry {
                        seq: info.seq,
                        at: info.at,
                        label: info.label,
                        kind: EntryKind::Docs,
                        files: vec![rel],
                        applied: info.applied,
                        added: info.added,
                        removed: info.removed,
                        edits: info.edits,
                    },
                }),
            }
        }
        let mut entries: Vec<Entry> = out.into_iter().map(|l| l.entry).collect();
        for g in self.project_undo.infos(self.project.root()) {
            entries.push(Entry {
                seq: g.seq,
                at: g.at,
                label: g.label,
                kind: EntryKind::Project,
                edits: g.files.len(),
                files: g.files,
                applied: g.applied,
                added: 0,
                removed: 0,
            });
        }
        let notes = self
            .docs
            .discard_notes()
            .into_iter()
            .map(|(rel, d)| (Some(rel), d))
            .chain(self.project_undo.discarded().iter().map(|d| (None, *d)));
        for (rel, d) in notes {
            entries.push(Entry {
                seq: d.seq,
                at: d.at,
                label: match (&rel, d.reloaded) {
                    (Some(r), false) => {
                        format!("Discarded {} in {r}", plural(d.steps, "undone step"))
                    }
                    (Some(r), true) => format!(
                        "Dropped {} of {r}: the file was rewritten outside its history",
                        plural(d.steps, "step")
                    ),
                    (None, _) => format!("Discarded {}", plural(d.steps, "undone project group")),
                },
                kind: EntryKind::Discarded,
                files: rel.into_iter().collect(),
                applied: true,
                added: 0,
                removed: 0,
                edits: d.steps,
            });
        }
        entries.sort_by_key(|e| e.seq);
        entries
    }

    /// The next undo (`undo`) or redo of the whole project: the newest applied, or the oldest
    /// undone, of the documents and the project stack together.
    fn pick(&self, undo: bool, recent: bool) -> Option<Pick> {
        let d = if undo {
            self.docs.undo_top()
        } else {
            self.docs.redo_top(recent)
        };
        let p = if undo {
            self.project_undo.undo_seq()
        } else {
            self.project_undo.redo_seq()
        };
        match (d, p) {
            (None, None) => None,
            (Some(d), None) => Some(Pick::Docs(d)),
            (None, Some(seq)) => Some(Pick::Project { seq }),
            (Some(d), Some(p)) => {
                let docs_first = if undo {
                    d.seq > p
                } else if recent {
                    d.undone_at > self.project_undo.redo_undone_at()
                } else {
                    d.seq < p
                };
                Some(if docs_first {
                    Pick::Docs(d)
                } else {
                    Pick::Project { seq: p }
                })
            }
        }
    }

    /// Takes back the newest applied thing of the project, in any document or on the project stack
    /// (*Edit ▸ Undo (project)*). A closed document's step opens the document.
    pub fn undo_project(&mut self) -> Stepped {
        self.step_project(true, true)
    }

    /// Applies the oldest thing that was undone (*Edit ▸ Redo (project)*).
    pub fn redo_project(&mut self) -> Stepped {
        self.step_project(false, true)
    }

    /// The label of what [`Session::undo_project`] would take back.
    pub fn undo_project_label(&self) -> Option<String> {
        self.pick_label(true)
    }

    /// The label of what [`Session::redo_project`] would apply.
    pub fn redo_project_label(&self) -> Option<String> {
        self.pick_label(false)
    }

    fn pick_label(&self, undo: bool) -> Option<String> {
        match self.pick(undo, true)? {
            Pick::Project { seq } => self
                .project_undo
                .infos(self.project.root())
                .into_iter()
                .find(|g| g.seq == seq)
                .map(|g| g.label),
            Pick::Docs(t) => self
                .docs
                .step_infos()
                .into_iter()
                .find(|(_, i)| i.seq == t.seq)
                .map(|(_, i)| i.label),
        }
    }

    fn step_project(&mut self, undo: bool, recent: bool) -> Stepped {
        // A few tries: a closed document whose file changed loses its stack and the next one is tried.
        for _ in 0..8 {
            match self.pick(undo, recent) {
                None => return Stepped::Nothing,
                Some(Pick::Project { .. }) => {
                    let r = if undo {
                        self.undo_assets()
                    } else {
                        self.redo_assets()
                    };
                    return match r {
                        Ok(a) => Stepped::Project(a),
                        Err(OpError::NothingToDo) => Stepped::Nothing,
                        Err(e) => Stepped::Failed(e),
                    };
                }
                Some(Pick::Docs(top)) => {
                    let label = self.pick_label(undo).unwrap_or_default();
                    if self.docs.step_doc(&top.rel, undo) {
                        return Stepped::Docs {
                            rel: top.rel,
                            label,
                        };
                    }
                    if let Some(b) = self.docs.undo_blocked() {
                        return Stepped::Blocked(b.to_string());
                    }
                }
            }
        }
        Stepped::Nothing
    }

    /// Brings the project to the state just after the entry `seq` (a click in the History): every
    /// applied entry after it is undone, newest first, and every undone entry up to it is redone,
    /// oldest first. Stops at the first that cannot be done and returns why; the entries done
    /// stay done. Returns how many were taken, with the last result.
    pub fn jump_to(&mut self, seq: u64) -> (usize, Stepped) {
        let mut n = 0;
        let mut last = Stepped::Nothing;
        // every pass moves one entry across the cut, so the entry count bounds the loop
        for _ in 0..2000 {
            let undo = self.pick(true, false).is_some_and(|p| p.group_seq() > seq);
            let redo = !undo
                && self
                    .pick(false, false)
                    .is_some_and(|p| p.group_seq() <= seq);
            if !undo && !redo {
                break;
            }
            let s = self.step_project(undo, false);
            if !s.done() {
                return (n, s);
            }
            n += 1;
            last = s;
        }
        (n, last)
    }
}
