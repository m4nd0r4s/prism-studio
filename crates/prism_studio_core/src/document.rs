//! Documents: the files the Studio has open (proposal §2.4, §2.8, S2).
//!
//! A [`Document`] is one open file, keyed by its project-relative path. RON files (`.mat.ron`,
//! `.scene.ron`, `catalog.ron`…) are backed by a lossless [`prism_doc::RonDoc`]; everything else is
//! plain text. A document has
//!
//! - **dirty state**: it is dirty while its text differs from what is on disk, so undoing back to
//!   the saved text makes it clean again;
//! - **its own undo stack** ([`DocUndo`]), one step per gesture;
//! - **an external-change state**, set by [`Documents::apply_changes`] from the file watcher.
//!
//! [`Documents`] is the manager. It has no UI and no Bevy: the Studio wraps it in a resource and
//! the tests drive it directly.
//!
//! # What happens when the file changes on disk
//!
//! | The document is | The file is | The manager |
//! |---|---|---|
//! | clean | modified (different text) | reloads it silently, drops the undo steps ([`DocEvent::Reloaded`]) |
//! | clean | modified, and does not parse | keeps the text, records the error ([`External::Invalid`], [`DocEvent::ExternalInvalid`]); a later good write clears it |
//! | dirty | modified | keeps the edits and asks ([`External::Changed`], [`DocEvent::Conflict`]); nothing is overwritten. [`Documents::resolve`] with keep mine, take theirs (undoable) or later |
//! | any | modified to exactly the text we have | nothing to do (our own save, or the same change) |
//! | any | deleted | the document is **orphaned** and keeps its text; saving writes the file again ([`DocEvent::Orphaned`]) |
//! | orphaned | back | not orphaned again; the rules above decide about the text ([`DocEvent::Restored`]) |
//! | any | renamed | the document follows the file ([`DocEvent::Renamed`]) |
//!
//! Saving never overwrites a change it has not seen: it checks the disk first and, if the file
//! differs from what the document last read or wrote, turns that into a conflict instead.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prism_doc::{DocError, Edit, Path as DocPath, RonDoc};

use crate::kind::{KindId, KindRegistry};
use crate::undo::{DocUndo, Gesture, HistoryView};
use crate::util::{normalize, slash, write_atomic};
use crate::watch::{ChangeKind, FileChange, WatchBatch};

/// What goes wrong with a document.
#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    /// The file is outside the project.
    #[error("{} is outside the project", .0.display())]
    OutsideProject(PathBuf),
    /// The file is not text (it does not read as UTF-8).
    #[error("{rel} is not a text file")]
    NotText {
        /// Project-relative path.
        rel: String,
    },
    /// Reading or writing failed.
    #[error("{rel}: {source}")]
    Io {
        /// Project-relative path.
        rel: String,
        /// The cause.
        #[source]
        source: io::Error,
    },
    /// The text is not a valid RON document, or an edit on it was refused.
    #[error("{rel}: {source}")]
    Doc {
        /// Project-relative path.
        rel: String,
        /// The cause.
        #[source]
        source: DocError,
    },
    /// The document is read-only.
    #[error("{rel} is read-only: {reason}")]
    ReadOnly {
        /// Project-relative path.
        rel: String,
        /// Why.
        reason: String,
    },
    /// A value edit on a document that is plain text.
    #[error("{rel} is plain text: it has no values to edit")]
    NotRon {
        /// Project-relative path.
        rel: String,
    },
    /// No document is open for it.
    #[error("{0} is not open")]
    NotOpen(String),
    /// The file changed on disk and the document has not decided what to do about it.
    #[error("{0} changed on disk: keep your version or take theirs first")]
    ExternalChange(String),
}

type Result<T, E = DocumentError> = std::result::Result<T, E>;

/// What backs a document.
#[derive(Clone, Debug)]
enum Content {
    Ron(RonDoc),
    Text(String),
}

impl Content {
    fn text(&self) -> &str {
        match self {
            Content::Ron(d) => d.text(),
            Content::Text(s) => s,
        }
    }

    /// Applies the edits in order as one change (one parse for a RON document).
    fn apply_all(&mut self, edits: &[Edit]) -> std::result::Result<(), DocError> {
        match self {
            Content::Ron(d) => d.apply_edits(edits),
            Content::Text(_) => {
                for e in edits {
                    self.apply(e)?;
                }
                Ok(())
            }
        }
    }

    fn apply(&mut self, edit: &Edit) -> std::result::Result<(), DocError> {
        match self {
            Content::Ron(d) => d.apply_edit(edit).map(|_| ()),
            Content::Text(s) => {
                let end = edit.at + edit.old.len();
                if s.get(edit.at..end) != Some(edit.old.as_str()) {
                    return Err(DocError::Stale);
                }
                s.replace_range(edit.at..end, &edit.new);
                Ok(())
            }
        }
    }
}

/// What the document knows about the file having changed under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum External {
    /// The file has other text and the document has unsaved edits.
    Changed {
        /// The text on disk.
        theirs: String,
        /// The user chose *decide later*: do not prompt again, keep the badge.
        deferred: bool,
    },
    /// The file changed but its new text is not valid (a half-written save, a merge marker). The
    /// document keeps its text; a later valid write clears this.
    Invalid {
        /// What is wrong with it.
        error: String,
    },
}

/// What to do about an [`External::Changed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Keep the document's text; the next save overwrites the file.
    KeepMine,
    /// Replace the document's text by the file's. It is an undo step, so mine can come back.
    TakeTheirs,
    /// Decide later: the document stays as it is, flagged, and cannot be saved until it is decided.
    Later,
}

/// What happened to a document because of a change on disk ([`Documents::apply_changes`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocEvent {
    /// A clean document took the new text from disk.
    Reloaded(String),
    /// A dirty document has a change on disk to decide about: prompt.
    Conflict(String),
    /// The file was deleted.
    Orphaned(String),
    /// A deleted file came back.
    Restored(String),
    /// The file's new text is not valid; the document kept its own.
    ExternalInvalid(String, String),
    /// The file was renamed; the document follows it.
    Renamed {
        /// The old project-relative path.
        from: String,
        /// The new one.
        to: String,
    },
}

/// One open file.
#[derive(Clone, Debug)]
pub struct Document {
    rel: String,
    kind: Option<KindId>,
    content: Content,
    /// The text as last read from, or written to, the disk.
    saved: String,
    undo: DocUndo,
    orphaned: bool,
    external: Option<External>,
    read_only: Option<String>,
    /// Grows with every change of the text or of the state (a view redraws on it).
    revision: u64,
    /// A shared gesture key while a batch runs ([`Document::gesture_scope`]).
    scope: Option<String>,
}

fn is_ron(rel: &str) -> bool {
    rel.ends_with(".ron")
}

impl Document {
    pub(crate) fn new(rel: String, kind: Option<KindId>, text: String) -> Result<Self> {
        let content = if is_ron(&rel) {
            Content::Ron(RonDoc::parse(&text).map_err(|source| DocumentError::Doc {
                rel: rel.clone(),
                source,
            })?)
        } else {
            Content::Text(text.clone())
        };
        Ok(Self {
            rel,
            kind,
            content,
            saved: text,
            undo: DocUndo::default(),
            orphaned: false,
            external: None,
            read_only: None,
            revision: 0,
            scope: None,
        })
    }

    /// The project-relative path with `/` separators: the document's key.
    pub fn rel(&self) -> &str {
        &self.rel
    }

    /// The file name.
    pub fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }

    /// The asset kind, if the file is an asset of a registered kind.
    pub fn kind(&self) -> Option<&KindId> {
        self.kind.as_ref()
    }

    /// The text, as it would be saved.
    pub fn text(&self) -> &str {
        self.content.text()
    }

    /// The lossless document, for RON files.
    pub fn ron(&self) -> Option<&RonDoc> {
        match &self.content {
            Content::Ron(d) => Some(d),
            Content::Text(_) => None,
        }
    }

    /// Whether this is a RON document (it has values to edit by path).
    pub fn is_ron(&self) -> bool {
        self.ron().is_some()
    }

    /// Whether the text differs from the disk.
    pub fn is_dirty(&self) -> bool {
        self.text() != self.saved
    }

    /// Whether a save would write something: unsaved edits, or a file that is gone.
    pub fn needs_save(&self) -> bool {
        self.is_dirty() || self.orphaned
    }

    /// The file was deleted on disk.
    pub fn is_orphaned(&self) -> bool {
        self.orphaned
    }

    /// What the disk says that the document has not taken in.
    pub fn external(&self) -> Option<&External> {
        self.external.as_ref()
    }

    /// Why the document cannot be edited, if it cannot.
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// Makes the document read-only (a file of a newer format), or editable again.
    pub fn set_read_only(&mut self, reason: Option<String>) {
        self.read_only = reason;
        self.revision += 1;
    }

    /// Changes whenever something a view shows changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The tab and window title text: `rock.mat.ron`, `rock.mat.ron •` when dirty,
    /// `rock.mat.ron (deleted)` when orphaned.
    pub fn title(&self) -> String {
        let mut t = self.name().to_string();
        if self.orphaned {
            t.push_str(" (deleted)");
        } else if self.is_dirty() {
            t.push_str(" •");
        }
        t
    }

    /// The undo steps, for a History view.
    pub fn history(&self) -> HistoryView {
        self.undo.view()
    }

    /// The label of the step `undo` would take back.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.undo_label()
    }

    /// The label of the step `redo` would apply.
    pub fn redo_label(&self) -> Option<&str> {
        self.undo.redo_label()
    }

    /// Whether `undo` has a step.
    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    /// Whether `redo` has a step.
    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    /// `(lines only in mine, lines only in theirs)` while an external change waits, to say how far
    /// apart the two are (the compare view itself is later work).
    pub fn external_diff(&self) -> Option<(usize, usize)> {
        match &self.external {
            Some(External::Changed { theirs, .. }) => {
                Some(prism_doc::diff_lines(self.text(), theirs))
            }
            _ => None,
        }
    }

    // ---- editing ----

    fn writable(&self) -> Result<()> {
        match &self.read_only {
            Some(reason) => Err(DocumentError::ReadOnly {
                rel: self.rel.clone(),
                reason: reason.clone(),
            }),
            None => Ok(()),
        }
    }

    fn ron_mut(&mut self) -> Result<&mut RonDoc> {
        self.writable()?;
        let rel = self.rel.clone();
        match &mut self.content {
            Content::Ron(d) => Ok(d),
            Content::Text(_) => Err(DocumentError::NotRon { rel }),
        }
    }

    fn ron_edit(
        &mut self,
        label: String,
        gesture: Option<(String, bool)>,
        f: impl FnOnce(&mut RonDoc) -> std::result::Result<Edit, DocError>,
    ) -> Result<()> {
        let rel = self.rel.clone();
        let doc = self.ron_mut()?;
        let edit = f(doc).map_err(|source| DocumentError::Doc { rel, source })?;
        if edit.is_noop() {
            if let Some((_, true)) = gesture {
                self.undo.end_gesture();
            }
            return Ok(());
        }
        let g = gesture.as_ref().map(|(key, is_final)| Gesture {
            key: self.scope.as_deref().unwrap_or(key),
            is_final: *is_final,
        });
        self.undo.record(label, edit, g);
        self.revision += 1;
        Ok(())
    }

    /// Replaces the value at `path` by `value_ron`. One undo step.
    pub fn set(&mut self, path: &DocPath, value_ron: &str) -> Result<()> {
        self.ron_edit(format!("Set {path}"), None, |d| d.set(path, value_ron))
    }

    /// [`Document::set`] as part of a gesture (a slider drag): while `is_final` is false the edits
    /// are one step, which closes with the final one.
    pub fn set_gesture(&mut self, path: &DocPath, value_ron: &str, is_final: bool) -> Result<()> {
        let key = format!("set {path}");
        self.ron_edit(format!("Set {path}"), Some((key, is_final)), |d| {
            d.set(path, value_ron)
        })
    }

    /// [`Document::set_entry`] as part of a gesture whose key is the one of [`Document::set_gesture`]
    /// on `value_path` (the value being dragged, which may be deeper than `container/key` when the
    /// entry adds a struct around it): the first step of a drag may add the field and the rest set
    /// it, as one undo step.
    pub fn set_entry_gesture(
        &mut self,
        container: &DocPath,
        key: &str,
        value_ron: &str,
        value_path: &DocPath,
        is_final: bool,
    ) -> Result<()> {
        let gkey = format!("set {value_path}");
        self.ron_edit(format!("Set {value_path}"), Some((gkey, is_final)), |d| {
            d.set_entry(container, key, value_ron)
        })
    }

    /// Sets a struct field or a map entry, adding a line if it is new.
    pub fn set_entry(&mut self, container: &DocPath, key: &str, value_ron: &str) -> Result<()> {
        let label = if container.is_empty() {
            format!("Set {key}")
        } else {
            format!("Set {container}/{key}")
        };
        self.ron_edit(label, None, |d| d.set_entry(container, key, value_ron))
    }

    /// [`Document::set_entry`] for a new field of a struct (an `overrides:` map on an instance):
    /// it goes on a line of its own where the struct allows it, so one line is added and the line
    /// above does not change ([`prism_doc::RonDoc::set_entry_tidy`]).
    pub fn set_entry_tidy(
        &mut self,
        container: &DocPath,
        key: &str,
        value_ron: &str,
        block: Option<&str>,
    ) -> Result<()> {
        let label = if container.is_empty() {
            format!("Set {key}")
        } else {
            format!("Set {container}/{key}")
        };
        self.ron_edit(label, None, |d| {
            d.set_entry_tidy(container, key, value_ron, block)
        })
    }

    /// [`Document::set_entry_tidy`] as part of a gesture (see [`Document::set_entry_gesture`]).
    pub fn set_entry_tidy_gesture(
        &mut self,
        container: &DocPath,
        key: &str,
        value_ron: &str,
        block: Option<&str>,
        value_path: &DocPath,
        is_final: bool,
    ) -> Result<()> {
        let gkey = format!("set {value_path}");
        self.ron_edit(format!("Set {value_path}"), Some((gkey, is_final)), |d| {
            d.set_entry_tidy(container, key, value_ron, block)
        })
    }

    /// Appends an item to a list.
    pub fn push_item(&mut self, container: &DocPath, value_ron: &str) -> Result<()> {
        self.ron_edit(format!("Add item to {container}"), None, |d| {
            d.push_item(container, value_ron)
        })
    }

    /// Inserts an item into a list before position `index` (at the end if it is past it).
    pub fn insert_item(
        &mut self,
        container: &DocPath,
        index: usize,
        value_ron: &str,
    ) -> Result<()> {
        self.ron_edit(format!("Insert item into {container}"), None, |d| {
            d.insert_item(container, index, value_ron)
        })
    }

    /// Runs `f` as **one undo step** called `label`: every edit it makes joins the step. If `f`
    /// fails, the edits it made are taken back and no step is left, so a multi-edit operation (a
    /// reparent, a delete with its children) is all or nothing.
    pub fn group<T, E: From<DocumentError>>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Document) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        self.writable()?;
        // A group inside a group is part of it: one batch, one step.
        if self.undo.group_open() {
            return f(self);
        }
        self.undo.begin_group(label);
        match f(self) {
            Ok(v) => {
                self.undo.end_group();
                Ok(v)
            }
            Err(e) => {
                let edits = self.undo.abort_group();
                if self.content.apply_all(&edits).is_err() {
                    self.undo.clear();
                }
                self.revision += 1;
                Err(e)
            }
        }
    }

    /// Opens a group that belongs to the cross-document group `link`: like the start of
    /// [`Document::group`], closed by [`Document::end_linked`] or [`Document::abort_linked`].
    pub(crate) fn begin_linked(&mut self, label: &str, link: u64) -> Result<()> {
        self.writable()?;
        self.undo.begin_linked_group(label, Some(link));
        Ok(())
    }

    /// Closes a group opened by [`Document::begin_linked`]; its step stays.
    pub(crate) fn end_linked(&mut self) {
        self.undo.end_group();
    }

    /// Closes a group opened by [`Document::begin_linked`] and takes its edits back.
    pub(crate) fn abort_linked(&mut self) {
        let edits = self.undo.abort_group();
        if self.content.apply_all(&edits).is_err() {
            self.undo.clear();
        }
        self.revision += 1;
    }

    /// The id of the cross-document group of the step an undo would take back.
    pub fn undo_link(&self) -> Option<u64> {
        self.undo.undo_link()
    }

    /// Removes several children of one container with a single parse (a delete of a whole subtree
    /// of a scene is one of these, not a thousand). Each removed range is an edit of the undo
    /// step: call it inside [`Document::group`] so they are one step.
    pub fn remove_many(
        &mut self,
        container: &DocPath,
        children: &[prism_doc::Seg],
        label: &str,
    ) -> Result<()> {
        let rel = self.rel.clone();
        let edits = self
            .ron_mut()?
            .remove_many(container, children)
            .map_err(|source| DocumentError::Doc { rel, source })?;
        for e in edits {
            if !e.is_noop() {
                self.undo.record(label, e, None);
            }
        }
        self.revision += 1;
        Ok(())
    }

    /// Removes a field, an entry or an item.
    pub fn remove(&mut self, path: &DocPath) -> Result<()> {
        self.ron_edit(format!("Remove {path}"), None, |d| d.remove(path))
    }

    /// Replaces the whole text (typing in a text view, a paste). A RON document refuses text that
    /// does not parse, and keeps its text. One undo step.
    pub fn replace_text(&mut self, new: &str, label: &str) -> Result<()> {
        self.writable()?;
        let edit = Edit::between(self.text(), new);
        if edit.is_noop() {
            return Ok(());
        }
        let rel = self.rel.clone();
        self.content
            .apply(&edit)
            .map_err(|source| DocumentError::Doc { rel, source })?;
        self.undo.record(label, edit, None);
        self.revision += 1;
        Ok(())
    }

    /// Replaces the whole text as one typing session: the keystrokes between two other actions are
    /// one undo step. For a text field bound to a plain-text document. A RON document refuses text
    /// that does not parse (its text view is read-only; its values are edited by path).
    pub fn type_text(&mut self, new: &str) -> Result<()> {
        self.writable()?;
        let edit = Edit::between(self.text(), new);
        if edit.is_noop() {
            return Ok(());
        }
        let rel = self.rel.clone();
        self.content
            .apply(&edit)
            .map_err(|source| DocumentError::Doc { rel, source })?;
        self.undo.record(
            "Type",
            edit,
            Some(Gesture {
                key: "typing",
                is_final: false,
            }),
        );
        self.revision += 1;
        Ok(())
    }

    /// Makes every gesture edit made in `f` share one gesture key (`scope`): a drag over several
    /// entities is one step. The step is called `label` when `f` made one.
    pub fn gesture_scope<T>(
        &mut self,
        scope: &str,
        label: &str,
        f: impl FnOnce(&mut Document) -> T,
    ) -> T {
        self.scope = Some(scope.to_string());
        let before = self.undo.step_count();
        let out = f(self);
        self.scope = None;
        if self.undo.step_count() > before || self.undo.gesture_open(scope) {
            self.undo.relabel_last(label);
        }
        out
    }

    /// Closes the gesture that is open, if any: the next edit is a new undo step. Saving does it.
    pub fn end_gesture(&mut self) {
        self.undo.end_gesture();
    }

    /// Takes one step back. `false` if there is none.
    pub fn undo(&mut self) -> bool {
        if self.writable().is_err() {
            return false;
        }
        let Some((_, edits)) = self.undo.step_back() else {
            return false;
        };
        self.apply_steps(&edits)
    }

    /// Takes one step forward. `false` if there is none.
    pub fn redo(&mut self) -> bool {
        if self.writable().is_err() {
            return false;
        }
        let Some((_, edits)) = self.undo.step_forward() else {
            return false;
        };
        self.apply_steps(&edits)
    }

    fn apply_steps(&mut self, edits: &[Edit]) -> bool {
        if self.content.apply_all(edits).is_err() {
            // The text is not what the steps were made on: none of them can be trusted.
            self.undo.clear();
            self.revision += 1;
            return false;
        }
        self.revision += 1;
        true
    }

    // ---- the disk ----

    /// Puts `text` in the document as if it had just been read from disk.
    fn load(&mut self, text: &str) -> Result<()> {
        if self.is_ron() {
            let doc = RonDoc::parse(text).map_err(|source| DocumentError::Doc {
                rel: self.rel.clone(),
                source,
            })?;
            self.content = Content::Ron(doc);
        } else {
            self.content = Content::Text(text.to_string());
        }
        self.saved = text.to_string();
        self.undo.clear();
        self.external = None;
        self.orphaned = false;
        self.revision += 1;
        Ok(())
    }

    /// Looks at the file after a change and applies the rules of the module's table.
    fn refresh(&mut self, abs: &Path) -> Option<DocEvent> {
        let bytes = match fs::read(abs) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return self.orphan(),
            Err(_) => return None, // unreadable right now (a save in progress): the next event decides
        };
        let was_orphaned = self.orphaned;
        let Ok(theirs) = String::from_utf8(bytes) else {
            return self.invalid("the file is not valid UTF-8".into());
        };
        self.orphaned = false;
        if theirs == self.saved {
            // Our own save echoing back, a touch, or a file that was put back as it was.
            let had = self.external.take().is_some();
            self.revision += u64::from(was_orphaned || had);
            return was_orphaned.then(|| DocEvent::Restored(self.rel.clone()));
        }
        if theirs == self.text() {
            // The same change as ours: now there is nothing to decide.
            self.saved = theirs;
            self.external = None;
            self.revision += 1;
            return was_orphaned.then(|| DocEvent::Restored(self.rel.clone()));
        }
        if !self.is_dirty() {
            return match self.load(&theirs) {
                Ok(()) => Some(DocEvent::Reloaded(self.rel.clone())),
                Err(e) => self.invalid(e.to_string()),
            };
        }
        let deferred = matches!(
            &self.external,
            Some(External::Changed { deferred: true, .. })
        );
        let already = self.external.as_ref()
            == Some(&External::Changed {
                theirs: theirs.clone(),
                deferred,
            });
        self.external = Some(External::Changed { theirs, deferred });
        self.revision += 1;
        (!already || was_orphaned).then(|| DocEvent::Conflict(self.rel.clone()))
    }

    fn invalid(&mut self, error: String) -> Option<DocEvent> {
        let new = External::Invalid {
            error: error.clone(),
        };
        if self.external.as_ref() == Some(&new) {
            return None;
        }
        self.external = Some(new);
        self.revision += 1;
        Some(DocEvent::ExternalInvalid(self.rel.clone(), error))
    }

    fn orphan(&mut self) -> Option<DocEvent> {
        if self.orphaned {
            return None;
        }
        self.orphaned = true;
        self.revision += 1;
        Some(DocEvent::Orphaned(self.rel.clone()))
    }
}

/// What a save did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    /// The file was written.
    Written,
    /// Nothing to write: the document is not dirty and its file exists. The file is not touched.
    Unchanged,
}

/// What closing a document needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseMode {
    /// Close it if it has nothing to lose, else ask.
    IfClean,
    /// Close it and drop its unsaved edits.
    Discard,
    /// Save it, then close it.
    SaveFirst,
}

/// What [`Documents::close`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// It is closed.
    Yes,
    /// It has unsaved changes (or is a deleted file with text): ask the user, then call again
    /// with [`CloseMode::Discard`] or [`CloseMode::SaveFirst`].
    NeedsConfirmation,
    /// It was not open.
    NotOpen,
}

/// The open documents of a project.
pub struct Documents {
    root: PathBuf,
    registry: Arc<KindRegistry>,
    /// In the order they were opened: the order of the tabs.
    docs: Vec<Document>,
    active: Option<String>,
    index: HashMap<String, usize>,
    /// The next id of a cross-document group.
    next_link: u64,
    /// The document that kept the last undo or redo of a cross-document group from happening.
    blocked: Option<String>,
}

impl std::fmt::Debug for Documents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Documents")
            .field("root", &self.root)
            .field("docs", &self.docs)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

impl Documents {
    /// A manager for the project at `root`.
    pub fn new(root: impl Into<PathBuf>, registry: Arc<KindRegistry>) -> Self {
        Self {
            root: root.into(),
            registry,
            docs: Vec::new(),
            active: None,
            index: HashMap::new(),
            next_link: 1,
            blocked: None,
        }
    }

    fn reindex(&mut self) {
        self.index = self
            .docs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.rel.clone(), i))
            .collect();
    }

    /// The project-relative key of `path` (absolute, or already relative).
    pub fn rel_of(&self, path: &Path) -> Result<String> {
        if path.is_relative() {
            return Ok(slash(&normalize(path)));
        }
        let abs = normalize(path);
        if let Ok(rel) = abs.strip_prefix(normalize(&self.root)) {
            return Ok(slash(rel));
        }
        // A symlinked root (macOS `/var` and `/private/var`): compare resolved paths.
        let (root, dir) = (
            fs::canonicalize(&self.root),
            fs::canonicalize(abs.parent().unwrap_or(&abs)),
        );
        if let (Ok(root), Ok(dir), Some(name)) = (root, dir, abs.file_name())
            && let Ok(rel) = dir.join(name).strip_prefix(&root)
        {
            return Ok(slash(rel));
        }
        Err(DocumentError::OutsideProject(path.to_path_buf()))
    }

    /// The absolute path of a key.
    pub fn abs_of(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// Opens a file (a project-relative or an absolute path) and makes it the active document. A
    /// document that is already open is only activated. Returns its key.
    pub fn open(&mut self, path: impl AsRef<Path>) -> Result<String> {
        let rel = self.rel_of(path.as_ref())?;
        if !self.index.contains_key(&rel) {
            let abs = self.abs_of(&rel);
            let bytes = fs::read(&abs).map_err(|source| DocumentError::Io {
                rel: rel.clone(),
                source,
            })?;
            let text = String::from_utf8(bytes)
                .map_err(|_| DocumentError::NotText { rel: rel.clone() })?;
            let kind = self.registry.kind_of(&rel);
            self.docs.push(Document::new(rel.clone(), kind, text)?);
            self.reindex();
        }
        self.active = Some(rel.clone());
        Ok(rel)
    }

    /// The open document with this key.
    pub fn get(&self, rel: &str) -> Option<&Document> {
        self.index.get(rel).map(|i| &self.docs[*i])
    }

    /// The open document with this key, to edit.
    pub fn get_mut(&mut self, rel: &str) -> Option<&mut Document> {
        let i = *self.index.get(rel)?;
        Some(&mut self.docs[i])
    }

    fn require(&mut self, rel: &str) -> Result<&mut Document> {
        self.get_mut(rel)
            .ok_or_else(|| DocumentError::NotOpen(rel.to_string()))
    }

    /// The open documents, in tab order.
    pub fn iter(&self) -> impl Iterator<Item = &Document> {
        self.docs.iter()
    }

    /// How many are open.
    pub fn len(&self) -> usize {
        self.docs.len()
    }

    /// Whether none is open.
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    /// The focused document's key (what `Cmd+Z` and `Cmd+S` act on).
    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// The focused document.
    pub fn active_doc(&self) -> Option<&Document> {
        self.active.as_deref().and_then(|r| self.get(r))
    }

    /// Focuses a document.
    pub fn activate(&mut self, rel: &str) -> bool {
        let open = self.index.contains_key(rel);
        if open {
            self.active = Some(rel.to_string());
        }
        open
    }

    /// The keys of the documents that need saving.
    pub fn dirty(&self) -> Vec<String> {
        self.docs
            .iter()
            .filter(|d| d.needs_save())
            .map(|d| d.rel.clone())
            .collect()
    }

    /// Whether any document has unsaved changes.
    pub fn any_dirty(&self) -> bool {
        self.docs.iter().any(Document::needs_save)
    }

    /// The window title: `Prism Studio · halflight · rock.mat.ron •`.
    pub fn window_title(&self, project_name: &str) -> String {
        match self.active_doc() {
            Some(d) => format!("Prism Studio · {project_name} · {}", d.title()),
            None => format!("Prism Studio · {project_name}"),
        }
    }

    /// Undoes the active document's last step. If the step is one of a cross-document group
    /// ([`Documents::linked_group`]) the same step of every other document of the group is undone
    /// with it, or nothing is: when another document has edits after its step the undo is refused
    /// ([`Documents::undo_blocked`]) because undoing half a group would break the files.
    pub fn undo_active(&mut self) -> bool {
        self.step_active(true)
    }

    /// Redoes the active document's next step (and the rest of its cross-document group).
    pub fn redo_active(&mut self) -> bool {
        self.step_active(false)
    }

    /// The document that stopped the last undo or redo of a group: it has later edits of its own.
    pub fn undo_blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }

    fn step_active(&mut self, undo: bool) -> bool {
        self.blocked = None;
        let Some(active) = self.active.clone() else {
            return false;
        };
        let Some(doc) = self.get(&active) else {
            return false;
        };
        let link = if undo {
            doc.undo.undo_link()
        } else {
            doc.undo.redo_link()
        };
        let Some(link) = link else {
            let d = self.get_mut(&active).expect("checked");
            return if undo { d.undo() } else { d.redo() };
        };
        // The other documents of the group: each must have its step of it ready (on top).
        let mut partners = Vec::new();
        for d in self.docs.iter().filter(|d| d.rel != active) {
            if !d.undo.has_link(link, undo) {
                continue;
            }
            let ready = if undo {
                d.undo.undo_link() == Some(link)
            } else {
                d.undo.redo_link() == Some(link)
            };
            if !ready {
                self.blocked = Some(d.rel.clone());
                return false;
            }
            partners.push(d.rel.clone());
        }
        let mut done = true;
        for rel in std::iter::once(active).chain(partners) {
            let d = self.get_mut(&rel).expect("checked");
            done &= if undo { d.undo() } else { d.redo() };
        }
        done
    }

    /// Runs `f` as **one undoable group across the documents** `rels` (Apply to prefab changes an
    /// instance's file and a prefab's): each document gets one step called `label`, and an undo
    /// or a redo in any of them goes through all of them ([`Documents::undo_active`]). The
    /// documents must be open and writable. If `f` fails every edit it made is taken back and no
    /// step is left in any of them.
    pub fn linked_group<T, E: From<DocumentError>>(
        &mut self,
        label: &str,
        rels: &[&str],
        f: impl FnOnce(&mut Documents) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let link = self.next_link;
        self.next_link += 1;
        let mut begun: Vec<String> = Vec::new();
        for rel in rels {
            if begun.iter().any(|b| b == rel) {
                continue;
            }
            let d = match self.get_mut(rel) {
                Some(d) => d,
                None => {
                    self.abort_linked(&begun);
                    return Err(DocumentError::NotOpen((*rel).to_string()).into());
                }
            };
            if let Err(e) = d.begin_linked(label, link) {
                self.abort_linked(&begun);
                return Err(e.into());
            }
            begun.push((*rel).to_string());
        }
        match f(self) {
            Ok(v) => {
                for rel in &begun {
                    if let Some(d) = self.get_mut(rel) {
                        d.end_linked();
                    }
                }
                Ok(v)
            }
            Err(e) => {
                self.abort_linked(&begun);
                Err(e)
            }
        }
    }

    fn abort_linked(&mut self, rels: &[String]) {
        for rel in rels {
            if let Some(d) = self.get_mut(rel) {
                d.abort_linked();
            }
        }
    }

    // ---- saving and closing ----

    /// Saves a document: writes its text if it has unsaved changes or its file is gone. The file
    /// is replaced atomically. If the file changed on disk since the document last saw it, nothing
    /// is written and the change becomes a conflict instead.
    pub fn save(&mut self, rel: &str) -> Result<Saved> {
        let abs = self.abs_of(rel);
        let doc = self.require(rel)?;
        doc.writable()?;
        if matches!(doc.external, Some(External::Changed { .. })) {
            return Err(DocumentError::ExternalChange(rel.to_string()));
        }
        if !doc.needs_save() {
            return Ok(Saved::Unchanged);
        }
        // Never overwrite what we have not seen.
        match fs::read(&abs) {
            Ok(bytes) => {
                if String::from_utf8_lossy(&bytes) != doc.saved {
                    doc.refresh(&abs);
                    if matches!(doc.external, Some(External::Changed { .. })) {
                        return Err(DocumentError::ExternalChange(rel.to_string()));
                    }
                    if !doc.needs_save() {
                        return Ok(Saved::Unchanged);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(DocumentError::Io {
                    rel: rel.to_string(),
                    source,
                });
            }
        }
        if let Some(dir) = abs.parent() {
            fs::create_dir_all(dir).map_err(|source| DocumentError::Io {
                rel: rel.to_string(),
                source,
            })?;
        }
        write_atomic(&abs, doc.text().as_bytes()).map_err(|source| DocumentError::Io {
            rel: rel.to_string(),
            source,
        })?;
        doc.saved = doc.text().to_string();
        doc.orphaned = false;
        doc.external = None;
        doc.undo.end_gesture();
        doc.revision += 1;
        Ok(Saved::Written)
    }

    /// Saves every document that needs it. One result per document that was tried.
    pub fn save_all(&mut self) -> Vec<(String, Result<Saved>)> {
        self.dirty()
            .into_iter()
            .map(|rel| {
                let r = self.save(&rel);
                (rel, r)
            })
            .collect()
    }

    /// Closes a document. A dirty one is not closed by [`CloseMode::IfClean`]: it answers
    /// [`Closed::NeedsConfirmation`] and the UI asks. The next active document is the neighbour tab.
    pub fn close(&mut self, rel: &str, mode: CloseMode) -> Result<Closed> {
        let Some(&i) = self.index.get(rel) else {
            return Ok(Closed::NotOpen);
        };
        if self.docs[i].needs_save() {
            match mode {
                CloseMode::IfClean => return Ok(Closed::NeedsConfirmation),
                CloseMode::SaveFirst => {
                    self.save(rel)?;
                }
                CloseMode::Discard => {}
            }
        }
        self.docs.remove(i);
        self.reindex();
        if self.active.as_deref() == Some(rel) {
            self.active = self
                .docs
                .get(i.min(self.docs.len().saturating_sub(1)))
                .map(|d| d.rel.clone());
        }
        Ok(Closed::Yes)
    }

    // ---- changes from outside ----

    /// Applies the changes the file watcher saw. Returns what happened to the open documents.
    pub fn apply_batch(&mut self, batch: &WatchBatch) -> Vec<DocEvent> {
        let mut events = self.apply_changes(&batch.changes);
        if batch.rescan {
            events.extend(self.recheck_all());
        }
        events
    }

    /// [`Documents::apply_batch`] for a list of changes.
    pub fn apply_changes(&mut self, changes: &[FileChange]) -> Vec<DocEvent> {
        let mut events = Vec::new();
        for c in changes {
            let rel = c.rel.clone();
            if let ChangeKind::Renamed { from } = &c.kind
                && let Ok(old) = self.rel_of(from)
                && old != rel
                && self.index.contains_key(&old)
                && !self.index.contains_key(&rel)
            {
                self.rename(&old, &rel);
                events.push(DocEvent::Renamed {
                    from: old,
                    to: rel.clone(),
                });
            }
            let Some(&i) = self.index.get(&rel) else {
                continue;
            };
            let abs = self.abs_of(&rel);
            let event = match &c.kind {
                ChangeKind::Removed => self.docs[i].orphan(),
                _ => self.docs[i].refresh(&abs),
            };
            events.extend(event);
        }
        events
    }

    /// After the OS lost events: look at every open document's file.
    fn recheck_all(&mut self) -> Vec<DocEvent> {
        let rels: Vec<String> = self.docs.iter().map(|d| d.rel.clone()).collect();
        rels.into_iter()
            .filter_map(|rel| {
                let abs = self.abs_of(&rel);
                self.get_mut(&rel).and_then(|d| d.refresh(&abs))
            })
            .collect()
    }

    fn rename(&mut self, from: &str, to: &str) {
        if let Some(&i) = self.index.get(from) {
            self.docs[i].rel = to.to_string();
            self.docs[i].kind = self.registry.kind_of(to);
            self.docs[i].revision += 1;
            if self.active.as_deref() == Some(from) {
                self.active = Some(to.to_string());
            }
            self.reindex();
        }
    }

    /// Makes the open documents follow what a project operation did to the files (S3): a document
    /// of a file (or of anything inside a folder) that moved takes its new path; one whose file
    /// was rewritten takes the new text (a clean document reloads; a dirty one is a conflict like
    /// any change on disk, which the operation avoids by asking to save first); one whose file is
    /// gone is closed if it is clean and orphaned if it has edits. The watcher's echo of the same
    /// change then finds nothing to do.
    pub fn follow(
        &mut self,
        renamed: &[(String, String)],
        rewritten: &[String],
        removed: &[String],
    ) -> Vec<DocEvent> {
        let mut events = Vec::new();
        let under = |rel: &str, dir: &str| -> Option<String> {
            if rel == dir {
                Some(String::new())
            } else {
                rel.strip_prefix(&format!("{dir}/")).map(str::to_string)
            }
        };
        for (from, to) in renamed {
            let hits: Vec<(String, String)> = self
                .docs
                .iter()
                .filter_map(|d| {
                    under(&d.rel, from).map(|rest| {
                        let new = if rest.is_empty() {
                            to.clone()
                        } else {
                            format!("{to}/{rest}")
                        };
                        (d.rel.clone(), new)
                    })
                })
                .collect();
            for (old, new) in hits {
                if !self.index.contains_key(&new) {
                    self.rename(&old, &new);
                    events.push(DocEvent::Renamed { from: old, to: new });
                }
            }
        }
        for rel in rewritten {
            if let Some(&i) = self.index.get(rel) {
                let abs = self.abs_of(rel);
                events.extend(self.docs[i].refresh(&abs));
            }
        }
        for gone in removed {
            let hits: Vec<String> = self
                .docs
                .iter()
                .filter(|d| under(&d.rel, gone).is_some())
                .map(|d| d.rel.clone())
                .collect();
            for rel in hits {
                let Some(&i) = self.index.get(&rel) else {
                    continue;
                };
                if self.docs[i].needs_save() {
                    events.extend(self.docs[i].orphan());
                } else {
                    let _ = self.close(&rel, CloseMode::Discard);
                }
            }
        }
        events
    }

    /// Decides what to do about a change on disk that the document could not take in alone.
    pub fn resolve(&mut self, rel: &str, how: Resolution) -> Result<()> {
        let doc = self.require(rel)?;
        let Some(External::Changed { theirs, .. }) = doc.external.clone() else {
            return Ok(());
        };
        match how {
            Resolution::KeepMine => {
                // Their text is now what the disk holds as far as we are concerned, so the next
                // save replaces it with ours.
                doc.saved = theirs;
                doc.external = None;
            }
            Resolution::TakeTheirs => {
                if doc.writable().is_ok() {
                    // An undo step, so the user's edits can come back.
                    let edit = Edit::between(doc.text(), &theirs);
                    let rel = doc.rel.clone();
                    doc.content
                        .apply(&edit)
                        .map_err(|source| DocumentError::Doc { rel, source })?;
                    doc.undo.record("Take the changes from disk", edit, None);
                } else {
                    doc.load(&theirs)?;
                }
                doc.saved = theirs;
                doc.external = None;
            }
            Resolution::Later => {
                doc.external = Some(External::Changed {
                    theirs,
                    deferred: true,
                });
            }
        }
        doc.revision += 1;
        Ok(())
    }
}
