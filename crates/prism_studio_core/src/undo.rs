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

use prism_doc::Edit;

/// Steps kept per document (as in v0.8).
pub const UNDO_LIMIT: usize = 100;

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
}

/// The undo stack of one document.
#[derive(Clone, Debug, Default)]
pub struct DocUndo {
    steps: Vec<Step>,
    /// How many steps are applied; the ones past it are the redo steps.
    applied: usize,
    gesture: Option<String>,
    /// Grows with every change (a view redraws on it).
    pub generation: u64,
}

impl DocUndo {
    /// Records an edit that was just applied. With a [`Gesture`] whose key is open, the edit joins
    /// the step of the gesture (and merges into its last edit if it touches the same place).
    pub fn record(&mut self, label: impl Into<String>, edit: Edit, gesture: Option<Gesture>) {
        self.generation += 1;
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
        self.steps.truncate(self.applied);
        self.steps.push(Step {
            label: label.into(),
            edits: vec![edit],
        });
        if self.steps.len() > UNDO_LIMIT {
            self.steps.remove(0);
        }
        self.applied = self.steps.len();
        self.gesture = gesture.filter(|g| !g.is_final).map(|g| g.key.to_string());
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
