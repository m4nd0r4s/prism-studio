//! Per-document undo (proposal §2.4): one stack per open document, so undoing in one file never
//! touches another.
//!
//! **Why not the v0.8 `UndoStack`** (`prism_inspector_core::UndoStack`)? It is a Bevy resource of
//! closures over the `World`, keyed by `UndoScope`, a closed enum of inspector objects (a material
//! asset, a particle module, an effect, a graph path). A Studio document is a file with a text, not
//! one of those objects, and this crate has no Bevy. The v0.8 stack's *rules* are kept, so the two
//! History tabs read the same: a label per step, 100 steps, a gesture (a slider drag) is one step,
//! a new edit drops the redo steps, a reload from outside drops them all ([`HistoryView`] has the
//! shape of the v0.8 one). What differs is the step: not a pair of closures but a list of text
//! [`Edit`]s, because "undo is restoring the previous text span": it cannot drift from the file.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use prism_doc::Edit;

/// Steps kept per document (as in v0.8).
pub const UNDO_LIMIT: usize = 100;

/// Redo-discard notes kept per stack.
const NOTES_LIMIT: usize = 20;

static SEQ: AtomicU64 = AtomicU64::new(1);

/// A stamp for a new step: the next number of the one timeline every stack of the process shares
/// (so the steps of different documents, and the project stack's groups, can be put in order),
/// and the wall clock in Unix milliseconds.
pub fn stamp() -> (u64, u64) {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    (SEQ.fetch_add(1, Ordering::Relaxed), at)
}

/// What a stack says about one of its steps, for the project timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepInfo {
    /// Its place on the timeline.
    pub seq: u64,
    /// When it was made (Unix ms).
    pub at: u64,
    /// The label.
    pub label: String,
    /// The cross-document group it belongs to.
    pub link: Option<u64>,
    /// Applied (`false`: undone, can be redone).
    pub applied: bool,
    /// Bytes the step's edits insert.
    pub added: usize,
    /// Bytes they remove.
    pub removed: usize,
    /// How many edits.
    pub edits: usize,
}

/// "These steps were thrown away": a new edit after an undo drops what could have been redone.
/// The History keeps one branch and says so instead of hiding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Discarded {
    /// Where the note goes on the timeline.
    pub seq: u64,
    /// When (Unix ms).
    pub at: u64,
    /// How many steps (or groups) were dropped.
    pub steps: usize,
    /// They were not undone ones thrown away by a new edit: the text changed under the stack
    /// (the file was changed outside, or a project operation rewrote it) and no step fits it any more.
    pub reloaded: bool,
}

/// What a document's History tab shows: the labels, oldest first, and how many are applied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryView {
    /// The steps, oldest first.
    pub labels: Vec<String>,
    /// How many of them are applied; the rest can be redone.
    pub applied: usize,
}

/// A gesture: the edits of one drag (`key`), which is one step until its final one.
#[derive(Clone, Copy, Debug)]
pub struct Gesture<'a> {
    /// Identifies the gesture (`"set params/moss_amount"`).
    pub key: &'a str,
    /// The last edit of the gesture: the step closes.
    pub is_final: bool,
}

#[derive(Clone, Debug)]
struct Step {
    label: String,
    /// In the order they were applied.
    edits: Vec<Edit>,
    /// The id of the cross-document group this step belongs to ([`Documents::linked_group`]): the
    /// steps of the other documents with the same id undo and redo together with it.
    link: Option<u64>,
    seq: u64,
    at: u64,
    /// When it was last taken back (the timeline's clock): *Redo (project)* applies the step
    /// that was undone most recently.
    undone_at: u64,
}

/// The undo stack of one document.
#[derive(Clone, Debug, Default)]
pub struct DocUndo {
    steps: Vec<Step>,
    /// How many steps are applied; the ones past it are the redo steps.
    applied: usize,
    gesture: Option<String>,
    /// An open group: every edit recorded while it is open joins one step.
    group: Option<Group>,
    /// Grows with every change (a view redraws on it).
    pub generation: u64,
    notes: Vec<Discarded>,
}

#[derive(Clone, Debug)]
struct Group {
    label: String,
    /// The step exists (the first edit was recorded).
    started: bool,
    link: Option<u64>,
}

impl DocUndo {
    /// Records an edit that was just applied. With a [`Gesture`] whose key is open, the edit joins
    /// the step of the gesture (and merges into its last edit if it touches the same place).
    pub fn record(&mut self, label: impl Into<String>, edit: Edit, gesture: Option<Gesture>) {
        self.generation += 1;
        if let Some(g) = &self.group {
            // A group is one step whatever happens inside it (a gesture inside it is not special).
            if g.started
                && let Some(step) = self.steps.last_mut()
            {
                step.edits.push(edit);
                return;
            }
            let (label, link) = (g.label.clone(), g.link);
            self.drop_redo();
            let (seq, at) = stamp();
            self.steps.push(Step {
                label,
                edits: vec![edit],
                link,
                seq,
                at,
                undone_at: 0,
            });
            if self.steps.len() > UNDO_LIMIT {
                self.steps.remove(0);
            }
            self.applied = self.steps.len();
            if let Some(g) = &mut self.group {
                g.started = true;
            }
            self.gesture = None;
            return;
        }
        if let Some(g) = gesture
            && self.gesture.as_deref() == Some(g.key)
            && self.applied == self.steps.len()
            && let Some(step) = self.steps.last_mut()
        {
            if !step.edits.last_mut().is_some_and(|last| last.absorb(&edit)) {
                step.edits.push(edit);
            }
            self.gesture = (!g.is_final).then(|| g.key.to_string());
            return;
        }
        self.drop_redo();
        let (seq, at) = stamp();
        self.steps.push(Step {
            label: label.into(),
            edits: vec![edit],
            link: None,
            seq,
            at,
            undone_at: 0,
        });
        if self.steps.len() > UNDO_LIMIT {
            self.steps.remove(0);
        }
        self.applied = self.steps.len();
        self.gesture = gesture.filter(|g| !g.is_final).map(|g| g.key.to_string());
    }

    /// A new edit after an undo: the steps that were undone go, and the stack notes how many.
    fn drop_redo(&mut self) {
        let n = self.steps.len() - self.applied;
        if n > 0 {
            let (seq, at) = stamp();
            self.notes.push(Discarded {
                seq,
                at,
                steps: n,
                reloaded: false,
            });
            if self.notes.len() > NOTES_LIMIT {
                self.notes.remove(0);
            }
        }
        self.steps.truncate(self.applied);
    }

    /// The notes of steps thrown away by a new edit, oldest first.
    pub fn discarded(&self) -> &[Discarded] {
        &self.notes
    }

    /// The steps for the project timeline, oldest first.
    pub fn infos(&self) -> Vec<StepInfo> {
        self.steps
            .iter()
            .enumerate()
            .map(|(i, s)| StepInfo {
                seq: s.seq,
                at: s.at,
                label: s.label.clone(),
                link: s.link,
                applied: i < self.applied,
                added: s.edits.iter().map(|e| e.new.len()).sum(),
                removed: s.edits.iter().map(|e| e.old.len()).sum(),
                edits: s.edits.len(),
            })
            .collect()
    }

    /// The timeline position of the step an undo would take back.
    pub fn undo_seq(&self) -> Option<u64> {
        self.applied.checked_sub(1).map(|i| self.steps[i].seq)
    }

    /// When the step a redo would apply was undone (the timeline's clock).
    pub fn redo_undone_at(&self) -> u64 {
        self.steps.get(self.applied).map_or(0, |s| s.undone_at)
    }

    /// The timeline position of the step a redo would apply.
    pub fn redo_seq(&self) -> Option<u64> {
        self.steps.get(self.applied).map(|s| s.seq)
    }

    /// Whether there is a step to undo.
    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }

    /// Whether there is a step to redo.
    pub fn can_redo(&self) -> bool {
        self.applied < self.steps.len()
    }

    /// The label of the step `undo` would take back.
    pub fn undo_label(&self) -> Option<&str> {
        self.applied
            .checked_sub(1)
            .map(|i| self.steps[i].label.as_str())
    }

    /// The label of the step `redo` would apply.
    pub fn redo_label(&self) -> Option<&str> {
        self.steps.get(self.applied).map(|s| s.label.as_str())
    }

    /// The edits that undo the last applied step, in the order to apply them, with its label. The
    /// stack counts the step as undone: if applying them fails, call [`DocUndo::clear`].
    pub fn step_back(&mut self) -> Option<(String, Vec<Edit>)> {
        let i = self.applied.checked_sub(1)?;
        self.applied = i;
        self.steps[i].undone_at = stamp().0;
        self.gesture = None;
        self.generation += 1;
        let step = &self.steps[i];
        Some((
            step.label.clone(),
            step.edits.iter().rev().map(Edit::invert).collect(),
        ))
    }

    /// The edits that redo the next step, in order, with its label.
    pub fn step_forward(&mut self) -> Option<(String, Vec<Edit>)> {
        let step = self.steps.get(self.applied)?;
        let out = (step.label.clone(), step.edits.clone());
        self.applied += 1;
        self.gesture = None;
        self.generation += 1;
        Some(out)
    }

    /// Opens a group: the edits recorded until [`DocUndo::end_group`] are one step called `label`.
    pub fn begin_group(&mut self, label: impl Into<String>) {
        self.begin_linked_group(label, None);
    }

    /// [`DocUndo::begin_group`] for a step that belongs to a cross-document group with this id.
    pub fn begin_linked_group(&mut self, label: impl Into<String>, link: Option<u64>) {
        self.gesture = None;
        self.group = Some(Group {
            label: label.into(),
            started: false,
            link,
        });
    }

    /// The cross-document id of the step `undo` would take back.
    pub fn undo_link(&self) -> Option<u64> {
        self.applied.checked_sub(1).and_then(|i| self.steps[i].link)
    }

    /// The cross-document id of the step `redo` would apply.
    pub fn redo_link(&self) -> Option<u64> {
        self.steps.get(self.applied).and_then(|s| s.link)
    }

    /// Whether an applied step (`applied`) or a step that can be redone (`!applied`) has this id.
    pub fn has_link(&self, link: u64, applied: bool) -> bool {
        let (lo, hi) = if applied {
            (0, self.applied)
        } else {
            (self.applied, self.steps.len())
        };
        self.steps[lo..hi].iter().any(|s| s.link == Some(link))
    }

    /// Drops the steps that were undone (the redo steps): a cross-document group that failed
    /// half way is taken back and must leave nothing to redo.
    pub fn forget_redo(&mut self) {
        self.steps.truncate(self.applied);
        self.generation += 1;
    }

    /// Closes the group; the step stays (nothing was recorded: no step).
    pub fn end_group(&mut self) {
        self.group = None;
    }

    /// How many steps there are.
    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    /// Whether a group is open (a group inside it joins it).
    pub fn group_open(&self) -> bool {
        self.group.is_some()
    }

    /// Renames the newest step (a batch names itself after its first edit's label otherwise).
    pub fn relabel_last(&mut self, label: impl Into<String>) {
        if let Some(step) = self.steps.last_mut() {
            step.label = label.into();
        }
    }

    /// Closes the group and takes its step out again, returning the edits that undo it (in the
    /// order to apply them): the group failed half way and the caller reverts the text.
    pub fn abort_group(&mut self) -> Vec<Edit> {
        let started = self.group.take().is_some_and(|g| g.started);
        if !started {
            return Vec::new();
        }
        let Some(step) = self.steps.pop() else {
            return Vec::new();
        };
        self.applied = self.steps.len();
        self.generation += 1;
        step.edits.iter().rev().map(Edit::invert).collect()
    }

    /// Closes the open gesture without recording anything.
    pub fn end_gesture(&mut self) {
        self.gesture = None;
    }

    /// Whether a gesture with this key is open.
    pub fn gesture_open(&self, key: &str) -> bool {
        self.gesture.as_deref() == Some(key)
    }

    /// Forgets everything: the text was replaced from outside, so no step is valid any more.
    pub fn clear(&mut self) {
        if !self.steps.is_empty() {
            let (seq, at) = stamp();
            self.notes.push(Discarded {
                seq,
                at,
                steps: self.steps.len(),
                reloaded: true,
            });
            if self.notes.len() > NOTES_LIMIT {
                self.notes.remove(0);
            }
        }
        self.steps.clear();
        self.applied = 0;
        self.gesture = None;
        self.generation += 1;
    }

    /// For a History view.
    pub fn view(&self) -> HistoryView {
        HistoryView {
            labels: self.steps.iter().map(|s| s.label.clone()).collect(),
            applied: self.applied,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_is_one_step_and_an_aborted_one_leaves_none() {
        let mut u = DocUndo::default();
        u.begin_group("Move");
        u.record(
            "x",
            Edit {
                at: 0,
                old: "a".into(),
                new: "b".into(),
            },
            None,
        );
        u.record(
            "y",
            Edit {
                at: 4,
                old: "c".into(),
                new: "d".into(),
            },
            None,
        );
        u.end_group();
        assert_eq!(u.view().labels, ["Move"]);
        let (label, edits) = u.step_back().unwrap();
        assert_eq!(label, "Move");
        // Undone in reverse order.
        assert_eq!(edits[0].at, 4);
        assert_eq!(edits[1].at, 0);
        u.step_forward();
        u.begin_group("Bad");
        u.record(
            "x",
            Edit {
                at: 1,
                old: "1".into(),
                new: "2".into(),
            },
            None,
        );
        let undo = u.abort_group();
        assert_eq!(undo.len(), 1);
        assert_eq!(u.view().labels, ["Move"]);
        // A group with no edit leaves no step.
        u.begin_group("Nothing");
        u.end_group();
        assert_eq!(u.view().labels, ["Move"]);
    }

    fn e(at: usize, old: &str, new: &str) -> Edit {
        Edit {
            at,
            old: old.into(),
            new: new.into(),
        }
    }

    #[test]
    fn steps_undo_and_redo_in_order() {
        let mut u = DocUndo::default();
        u.record("a", e(0, "1", "2"), None);
        u.record("b", e(5, "x", "y"), None);
        assert_eq!(u.undo_label(), Some("b"));
        let (label, edits) = u.step_back().unwrap();
        assert_eq!((label.as_str(), edits), ("b", vec![e(5, "y", "x")]));
        assert_eq!(u.redo_label(), Some("b"));
        assert!(u.can_redo());
        let (_, edits) = u.step_forward().unwrap();
        assert_eq!(edits, vec![e(5, "x", "y")]);
        assert!(!u.can_redo());
    }

    #[test]
    fn a_new_edit_drops_the_redo_steps() {
        let mut u = DocUndo::default();
        u.record("a", e(0, "1", "2"), None);
        u.record("b", e(0, "2", "3"), None);
        u.step_back();
        u.record("c", e(0, "2", "9"), None);
        assert!(!u.can_redo());
        assert_eq!(u.view().labels, ["a", "c"]);
    }

    #[test]
    fn a_gesture_is_one_step() {
        let mut u = DocUndo::default();
        let g = |is_final| {
            Some(Gesture {
                key: "drag",
                is_final,
            })
        };
        u.record("Set x", e(3, "1.0", "1.1"), g(false));
        u.record("Set x", e(3, "1.1", "1.2"), g(false));
        u.record("Set x", e(3, "1.2", "1.5"), g(true));
        assert_eq!(u.view().labels, ["Set x"]);
        assert!(!u.gesture_open("drag"));
        let (_, edits) = u.step_back().unwrap();
        assert_eq!(edits, vec![e(3, "1.5", "1.0")], "one merged edit");
        // The next gesture with the same key is a new step.
        u.step_forward();
        u.record("Set x", e(3, "1.5", "2.0"), g(true));
        assert_eq!(u.view().labels.len(), 2);
    }

    #[test]
    fn the_limit_drops_the_oldest() {
        let mut u = DocUndo::default();
        for i in 0..UNDO_LIMIT + 5 {
            u.record(format!("s{i}"), e(0, "a", "b"), None);
        }
        let v = u.view();
        assert_eq!(v.labels.len(), UNDO_LIMIT);
        assert_eq!(v.labels[0], "s5");
        assert_eq!(v.applied, UNDO_LIMIT);
    }

    #[test]
    fn clear_forgets_everything() {
        let mut u = DocUndo::default();
        u.record("a", e(0, "1", "2"), None);
        u.clear();
        assert!(!u.can_undo() && !u.can_redo());
    }
}
