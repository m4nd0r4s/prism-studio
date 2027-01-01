//! Asset operations (S3): create, rename, move and delete, each **one undoable group** on the
//! project stack (proposal §2.4 "Group", bead `prism-studio-nq1.40`).
//!
//! # The design
//!
//! Every operation is planned as a list of file-level `Change`s and then run:
//!
//! | Change | Inverse |
//! |---|---|
//! | `MakeDir` | `RemoveDir` (only when empty) |
//! | `Rename { from, to }` (a file or a whole folder) | `Rename { to, from }` |
//! | `Write { path, before, after }` (`None` is "no file") | `Write` with the two swapped |
//!
//! A [`Group`] is the list plus a label. Running it checks each change's precondition just before
//! applying it (a `Write` needs the file to still hold `before`; a `Rename` needs the target to be
//! free), and if one fails the changes already applied are inverted in reverse order, so a group
//! is **all or nothing**. Undoing a group runs the inverses in reverse order with the same rule;
//! redoing runs the changes again. A file someone else changed since fails the precondition and
//! the group is dropped from the stack with an error that names it: the Studio never overwrites
//! what it has not seen.
//!
//! The pieces of a **move or rename** are, in this order: the folders that do not exist yet, the
//! renames (a folder is one rename, so a thousand files cost one syscall), the **referrers
//! rewritten** (every reference found by the [`Index`](crate::index::Index) is spliced at its
//! recorded byte span, so each is one line of the file, as in
//! [`repair::apply_moves`](crate::repair::apply_moves)), and `catalog.ron` (the moved entries get
//! their new path and keep their GUID; a referrer's hash is refreshed only if it was fresh). A
//! Bevy `.meta` beside a moved file moves with it.
//!
//! A **delete** moves the file into `.prism/trash/<stamp>-<n>/<asset path>` instead of removing it
//! (the OS trash cannot be restored from on macOS, so it could not be undone), and takes its
//! catalog line out. Dangling referrers are left as they are: the prompt of the UI listed them.
//!
//! None of this touches open documents or the watcher: the caller gets a [`Touched`] to tell
//! [`Documents`](crate::document::Documents) which files moved, changed or went away, and the
//! library is refreshed here, so the watcher's echo of the Studio's own write finds nothing new.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::catalog::{Catalog, CatalogEntry};
use crate::error::Error;
use crate::kind::{KindRegistry, RefClass};
use crate::library::{Library, Refreshed, UsedBy};
use crate::project::Project;
use crate::scan::hash_bytes;
use crate::util::{slash, write_atomic};

/// Groups kept on the project stack.
pub const UNDO_LIMIT: usize = 100;

/// What a new `.mat.ron` contains.
pub const MATERIAL_TEMPLATE: &str = "// A new material. `type` names the Rust material this file fills in; to inherit from another\n// .mat.ron instead, write `parent: \"materials/other.mat.ron\"` and only what changes.\n(\n    type: \"standard\",\n    params: (),\n)\n";

/// What goes wrong in an asset operation.
#[derive(Debug, thiserror::Error)]
pub enum OpError {
    /// The asset library has not finished loading.
    #[error("the asset library is still loading")]
    NotReady,
    /// There is no such asset or folder.
    #[error("{0} does not exist")]
    NotFound(String),
    /// The target is taken (nothing is ever overwritten).
    #[error("{0} already exists")]
    Exists(String),
    /// A folder moved into itself.
    #[error("a folder cannot move into itself ({0})")]
    IntoItself(String),
    /// A name that cannot be used.
    #[error("{name:?} is not a valid name: {reason}")]
    BadName {
        /// The name.
        name: String,
        /// Why.
        reason: &'static str,
    },
    /// A rename that would leave an asset's kind.
    #[error("{to} would no longer be a {kind}: keep the extension")]
    KindChanged {
        /// The new path.
        to: String,
        /// The kind it had.
        kind: String,
    },
    /// Open documents have unsaved changes in files the operation rewrites or removes.
    #[error("unsaved changes in {}", .0.join(", "))]
    DirtyDocuments(Vec<String>),
    /// Nothing would change.
    #[error("nothing to do")]
    NothingToDo,
    /// A file changed since the operation was recorded, so it cannot be undone or redone.
    #[error("{0} changed since")]
    Stale(String),
    /// The path is part of an installed package: its content is read-only.
    #[error("{0} is part of an installed package, which is read-only: Make local copy to edit it")]
    ReadOnly(String),
    /// Reading or writing failed.
    #[error("{0}")]
    Io(String),
}

/// `Err` for a path that is inside an installed package.
pub(crate) fn writable(path: &str) -> Result<(), OpError> {
    if crate::project::is_package_path(path) {
        Err(OpError::ReadOnly(path.to_string()))
    } else {
        Ok(())
    }
}

impl From<Error> for OpError {
    fn from(e: Error) -> Self {
        OpError::Io(e.to_string())
    }
}

fn io(path: &Path, e: std::io::Error) -> OpError {
    OpError::Io(format!("{}: {e}", path.display()))
}

/// One step of a group, on absolute paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    MakeDir(PathBuf),
    RemoveDir(PathBuf),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Write {
        path: PathBuf,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    },
}

impl Change {
    fn invert(&self) -> Change {
        match self {
            Change::MakeDir(p) => Change::RemoveDir(p.clone()),
            Change::RemoveDir(p) => Change::MakeDir(p.clone()),
            Change::Rename { from, to } => Change::Rename {
                from: to.clone(),
                to: from.clone(),
            },
            Change::Write {
                path,
                before,
                after,
            } => Change::Write {
                path: path.clone(),
                before: after.clone(),
                after: before.clone(),
            },
        }
    }

    /// Whether the change can be applied now.
    fn check(&self) -> Result<(), OpError> {
        match self {
            Change::MakeDir(p) => {
                if p.exists() && !p.is_dir() {
                    return Err(OpError::Exists(p.display().to_string()));
                }
                Ok(())
            }
            Change::RemoveDir(p) => {
                if !p.is_dir() {
                    return Ok(()); // already gone
                }
                let empty = fs::read_dir(p).map_or(true, |mut d| d.next().is_none());
                if empty {
                    Ok(())
                } else {
                    Err(OpError::Stale(format!("{} is not empty:", p.display())))
                }
            }
            Change::Rename { from, to } => {
                if !from.exists() {
                    return Err(OpError::Stale(from.display().to_string()));
                }
                if to.exists() {
                    return Err(OpError::Exists(to.display().to_string()));
                }
                Ok(())
            }
            Change::Write { path, before, .. } => {
                let now = fs::read(path).ok();
                if &now == before {
                    Ok(())
                } else {
                    Err(OpError::Stale(path.display().to_string()))
                }
            }
        }
    }

    fn apply(&self) -> Result<(), OpError> {
        match self {
            Change::MakeDir(p) => fs::create_dir_all(p).map_err(|e| io(p, e)),
            Change::RemoveDir(p) => {
                if p.is_dir() {
                    fs::remove_dir(p).map_err(|e| io(p, e))?;
                }
                Ok(())
            }
            Change::Rename { from, to } => fs::rename(from, to).map_err(|e| io(to, e)),
            Change::Write { path, after, .. } => match after {
                Some(bytes) => {
                    if let Some(dir) = path.parent() {
                        fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
                    }
                    write_atomic(path, bytes).map_err(|e| io(path, e))
                }
                None => match fs::remove_file(path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(io(path, e)),
                },
            },
        }
    }
}

/// Applies `changes` in order, all or nothing.
pub(crate) fn run(changes: &[Change]) -> Result<(), OpError> {
    for (i, c) in changes.iter().enumerate() {
        if let Err(e) = c.check().and_then(|()| c.apply()) {
            for done in changes[..i].iter().rev() {
                let _ = done.invert().apply();
            }
            return Err(e);
        }
    }
    Ok(())
}

/// One undoable step of the project: a label and the changes, across files.
#[derive(Clone, Debug)]
pub struct Group {
    /// What the History shows: `Move rock.mat.ron`.
    pub label: String,
    pub(crate) changes: Vec<Change>,
    /// Its place on the project timeline and when it was done (set when it is recorded).
    pub(crate) seq: u64,
    pub(crate) at: u64,
    /// When it was last taken back (the timeline's clock).
    pub(crate) undone_at: u64,
}

impl Group {
    pub(crate) fn new(label: String, changes: Vec<Change>) -> Self {
        Self {
            label,
            changes,
            seq: 0,
            at: 0,
            undone_at: 0,
        }
    }

    /// The project-relative files the group touches (writes, creates, renames), for the History.
    pub fn files(&self, root: &Path) -> Vec<String> {
        let rel = |p: &Path| {
            p.strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        let mut out: Vec<String> = Vec::new();
        for c in &self.changes {
            let p = match c {
                Change::Write { path, .. } => rel(path),
                Change::Rename { to, .. } => rel(to),
                _ => continue,
            };
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    fn inverted(&self) -> Vec<Change> {
        self.changes.iter().rev().map(Change::invert).collect()
    }

    /// How many files the group writes (rewrites, creations, the catalog).
    pub fn writes(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| matches!(c, Change::Write { .. }))
            .count()
    }
}

/// What the project stack says about one of its groups, for the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupInfo {
    /// Its place on the timeline.
    pub seq: u64,
    /// When it was done (Unix ms).
    pub at: u64,
    /// The label.
    pub label: String,
    /// Applied (`false`: undone).
    pub applied: bool,
    /// The project-relative files it writes or creates.
    pub files: Vec<String>,
}

/// The project stack: groups, with the ones past `applied` ready to redo.
#[derive(Clone, Debug, Default)]
pub struct ProjectUndo {
    groups: Vec<Group>,
    applied: usize,
    /// Grows with every change (a view redraws on it).
    pub generation: u64,
    notes: Vec<crate::undo::Discarded>,
}

impl ProjectUndo {
    /// Folds changes that already happened into the steps they belong to, so that Undo finds the files as
    /// it left them: a file goes into the last step that wrote it, a new one into the last step that
    /// wrote something under `owner`. With no such step they are not in the history.
    pub(crate) fn amend(&mut self, owner: &Path, changes: Vec<Change>) {
        let done = &mut self.groups[..self.applied];
        let home = done.iter().rposition(|g| {
            g.changes
                .iter()
                .any(|c| matches!(c, Change::Write { path, .. } if path.starts_with(owner)))
        });
        for c in changes {
            if let Change::Write { path, after, .. } = &c
                && let Some(slot) = done.iter_mut().rev().find_map(|g| {
                    g.changes.iter_mut().rev().find_map(|x| match x {
                        Change::Write { path: p, after, .. } if p == path => Some(after),
                        _ => None,
                    })
                })
            {
                slot.clone_from(after);
            } else if let Some(h) = home {
                done[h].changes.push(c);
            }
        }
    }

    pub(crate) fn record(&mut self, mut group: Group) {
        let dropped = self.groups.len() - self.applied;
        if dropped > 0 {
            let (seq, at) = crate::undo::stamp();
            self.notes.push(crate::undo::Discarded {
                seq,
                at,
                steps: dropped,
                reloaded: false,
            });
            if self.notes.len() > 20 {
                self.notes.remove(0);
            }
        }
        self.groups.truncate(self.applied);
        (group.seq, group.at) = crate::undo::stamp();
        self.groups.push(group);
        if self.groups.len() > UNDO_LIMIT {
            self.groups.remove(0);
        }
        self.applied = self.groups.len();
        self.generation += 1;
    }

    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }

    pub fn can_redo(&self) -> bool {
        self.applied < self.groups.len()
    }

    /// The label of the group undo would take back.
    pub fn undo_label(&self) -> Option<&str> {
        self.applied
            .checked_sub(1)
            .map(|i| self.groups[i].label.as_str())
    }

    /// The label of the group redo would apply.
    pub fn redo_label(&self) -> Option<&str> {
        self.groups.get(self.applied).map(|g| g.label.as_str())
    }

    /// The notes of groups thrown away by a new group after an undo.
    pub fn discarded(&self) -> &[crate::undo::Discarded] {
        &self.notes
    }

    /// The groups for the project timeline, oldest first.
    pub fn infos(&self, root: &Path) -> Vec<GroupInfo> {
        self.groups
            .iter()
            .enumerate()
            .map(|(i, g)| GroupInfo {
                seq: g.seq,
                at: g.at,
                label: g.label.clone(),
                applied: i < self.applied,
                files: g.files(root),
            })
            .collect()
    }

    /// The timeline position of the group an undo would take back.
    pub fn undo_seq(&self) -> Option<u64> {
        self.applied.checked_sub(1).map(|i| self.groups[i].seq)
    }

    /// When the group a redo would apply was undone (the timeline's clock).
    pub fn redo_undone_at(&self) -> u64 {
        self.groups.get(self.applied).map_or(0, |g| g.undone_at)
    }

    /// The timeline position of the group a redo would apply.
    pub fn redo_seq(&self) -> Option<u64> {
        self.groups.get(self.applied).map(|g| g.seq)
    }

    /// The labels, oldest first, and how many are applied (what a History view shows).
    pub fn history(&self) -> (Vec<&str>, usize) {
        (
            self.groups.iter().map(|g| g.label.as_str()).collect(),
            self.applied,
        )
    }

    /// Forgets every group.
    pub fn clear(&mut self) {
        self.groups.clear();
        self.applied = 0;
        self.generation += 1;
    }
}

/// What an operation did to the files, project-relative with `/` separators, so the open
/// documents can follow ([`Documents::follow`](crate::document::Documents::follow)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// `(old, new)`: a file or a whole folder moved.
    pub renamed: Vec<(String, String)>,
    /// Files whose text changed.
    pub rewritten: Vec<String>,
    /// Files that are gone (deleted, or a creation that was undone).
    pub removed: Vec<String>,
    /// Files that appeared (created, or a deletion that was undone).
    pub created: Vec<String>,
}

/// What an operation, an undo or a redo did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The group's label.
    pub label: String,
    /// What happened to the files.
    pub touched: Touched,
    /// Assets that moved (every file of a moved folder counts).
    pub moved: usize,
    /// References rewritten.
    pub references: usize,
    /// Files with a rewritten reference.
    pub referrers: usize,
    /// References that could not be rewritten, with why.
    pub skipped: Vec<String>,
    /// What the library found different afterwards.
    pub refreshed: Refreshed,
}

/// A planned rewrite of one referrer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewrite {
    /// The referrer's asset path (before the move).
    pub referrer: String,
    /// References in it that change.
    pub count: usize,
    /// Their lines.
    pub lines: Vec<usize>,
}

/// What a move would do, before it is done.
#[derive(Clone, Debug)]
pub struct MovePlan {
    /// `Move rock.mat.ron`, `Rename ui to hud`.
    pub label: String,
    /// Every file that moves, `(old, new)`, asset paths.
    pub files: Vec<(String, String)>,
    /// The referrers that are rewritten.
    pub rewrites: Vec<Rewrite>,
    /// References that cannot be rewritten (a module reference, a file that changed).
    pub skipped: Vec<String>,
    /// Project-relative paths whose open documents must be saved first: the files rewritten.
    pub at_risk: Vec<String>,
    group: Group,
}

/// What deleting would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeletePlan {
    /// One entry per item asked for.
    pub items: Vec<DeleteItem>,
    /// Project-relative paths whose open documents must be saved first.
    pub at_risk: Vec<String>,
}

impl DeletePlan {
    /// Every referrer outside the deleted items, with its lines, merged.
    pub fn referrers(&self) -> Vec<UsedBy> {
        let mut by: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for it in &self.items {
            for u in &it.used_by {
                by.entry(&u.path).or_default().extend(&u.lines);
            }
        }
        by.into_iter()
            .map(|(path, mut lines)| {
                lines.sort_unstable();
                lines.dedup();
                UsedBy {
                    path: path.to_string(),
                    lines,
                }
            })
            .collect()
    }

    /// Whether anything outside the deleted items uses any of them.
    pub fn is_referenced(&self) -> bool {
        self.items.iter().any(|i| !i.used_by.is_empty())
    }
}

/// One thing to delete.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeleteItem {
    /// Its asset path.
    pub path: String,
    /// A folder (with everything in it).
    pub is_dir: bool,
    /// Assets it holds (1 for a file).
    pub files: usize,
    /// The assets outside the deleted set that reference it or anything in it.
    pub used_by: Vec<UsedBy>,
}

/// Whether `name` can be the name of a file or folder in a project.
pub fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        Err("it is empty")
    } else if name.trim() != name {
        Err("it starts or ends with a space")
    } else if name.starts_with('.') {
        Err("a name that starts with a dot is hidden")
    } else if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        Err("it has a character that file systems do not allow")
    } else if name.chars().any(char::is_control) {
        Err("it has a control character")
    } else if name.len() > 120 {
        Err("it is longer than 120 characters")
    } else {
        Ok(())
    }
}

/// The parent folder of an asset path (`""` for the root).
pub fn parent_of(path: &str) -> &str {
    // `pkg://<id>` is a top-level folder
    if let Some(rest) = path.strip_prefix(crate::project::PKG_SCHEME)
        && !rest.contains('/')
    {
        return "";
    }
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

/// The last segment of an asset path.
pub fn name_of(path: &str) -> &str {
    if let Some(rest) = path.strip_prefix(crate::project::PKG_SCHEME)
        && !rest.contains('/')
    {
        return path;
    }
    path.rsplit('/').next().unwrap_or(path)
}

/// `dir/name`, or just `name` at the root.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

static TRASH_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The operations, on a project's library and project stack.
pub struct Assets<'a> {
    /// The project.
    pub project: &'a Project,
    /// The kinds.
    pub registry: &'a KindRegistry,
    /// The library.
    pub lib: &'a mut Library,
    /// The project stack.
    pub undo: &'a mut ProjectUndo,
}

impl Assets<'_> {
    fn rel(&self, abs: &Path) -> String {
        abs.strip_prefix(self.project.root())
            .map(slash)
            .unwrap_or_else(|_| abs.display().to_string())
    }

    fn trash_dir(&self) -> PathBuf {
        self.project.prism_dir().join("trash")
    }

    fn primary(&self) -> Result<PathBuf, OpError> {
        self.project
            .primary_root()
            .map(|r| r.path)
            .ok_or_else(|| OpError::Io("the project has no asset root".into()))
    }

    /// The root directory that holds `path` (a file's own root; for a folder, the first root
    /// that has it).
    fn root_of(&self, path: &str) -> Option<PathBuf> {
        let roots = self.project.asset_roots();
        if let Some(info) = self.lib.get(path) {
            return Some(roots[info.root].path.clone());
        }
        roots
            .into_iter()
            .filter(|r| r.holds(path))
            .map(|r| r.path)
            .find(|p| p.join(path).is_dir())
    }

    fn touched(&self, changes: &[Change]) -> Touched {
        let trash = self.trash_dir();
        let mut t = Touched::default();
        for c in changes {
            match c {
                Change::Rename { from, to } => {
                    if to.starts_with(&trash) {
                        t.removed.push(self.rel(from));
                    } else if from.starts_with(&trash) {
                        t.created.push(self.rel(to));
                    } else {
                        t.renamed.push((self.rel(from), self.rel(to)));
                    }
                }
                Change::Write {
                    path,
                    before,
                    after,
                } => match (before, after) {
                    (Some(_), Some(_)) => t.rewritten.push(self.rel(path)),
                    (None, Some(_)) => t.created.push(self.rel(path)),
                    (Some(_), None) => t.removed.push(self.rel(path)),
                    (None, None) => {}
                },
                Change::MakeDir(_) | Change::RemoveDir(_) => {}
            }
        }
        t
    }

    /// Project-relative paths whose open documents would lose or change text if `changes` ran.
    fn at_risk(&self, changes: &[Change]) -> Vec<String> {
        let trash = self.trash_dir();
        let mut out: BTreeSet<String> = BTreeSet::new();
        for c in changes {
            match c {
                Change::Write { path, .. } => {
                    out.insert(self.rel(path));
                }
                Change::Rename { from, to } if to.starts_with(&trash) => {
                    out.insert(self.rel(from));
                }
                _ => {}
            }
        }
        out.into_iter().collect()
    }

    /// Project-relative paths whose open documents block undoing the last group.
    pub fn undo_at_risk(&self) -> Vec<String> {
        match self.undo.applied.checked_sub(1) {
            Some(i) => self.at_risk(&self.undo.groups[i].inverted()),
            None => Vec::new(),
        }
    }

    /// Project-relative paths whose open documents block redoing the next group.
    pub fn redo_at_risk(&self) -> Vec<String> {
        match self.undo.groups.get(self.undo.applied) {
            Some(g) => self.at_risk(&g.changes),
            None => Vec::new(),
        }
    }

    /// Runs a new group, refreshes the library and puts it on the stack.
    fn commit(&mut self, group: Group, plan: Option<&MovePlan>) -> Result<Applied, OpError> {
        run(&group.changes)?;
        let touched = self.touched(&group.changes);
        let refreshed = self
            .lib
            .refresh(self.project, self.registry)
            .map_err(OpError::from)?;
        let mut applied = Applied {
            label: group.label.clone(),
            touched,
            refreshed,
            ..Applied::default()
        };
        if let Some(plan) = plan {
            applied.moved = plan.files.len();
            applied.references = plan.rewrites.iter().map(|r| r.count).sum();
            applied.referrers = plan.rewrites.len();
            applied.skipped = plan.skipped.clone();
        }
        self.undo.record(group);
        Ok(applied)
    }

    // ---- create ----

    /// A new folder `name` inside `parent` (`""` is the root of the primary asset root).
    pub fn create_folder(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        check_name(name).map_err(|reason| OpError::BadName {
            name: name.into(),
            reason,
        })?;
        writable(parent)?;
        let path = join(parent, name);
        let root = self.primary()?;
        if self.lib.is_dir(&path) || self.lib.get(&path).is_some() || root.join(&path).exists() {
            return Err(OpError::Exists(path));
        }
        let changes = self.make_dirs(&root, &path);
        let group = Group::new(format!("New folder {name}"), changes);
        self.commit(group, None)
    }

    /// The `MakeDir`s that bring `dir` (an asset path) into being under `root`, top first.
    fn make_dirs(&self, root: &Path, dir: &str) -> Vec<Change> {
        let mut out = Vec::new();
        let mut acc = String::new();
        for seg in dir.split('/').filter(|s| !s.is_empty()) {
            acc = join(&acc, seg);
            if !root.join(&acc).is_dir() {
                out.push(Change::MakeDir(root.join(&acc)));
            }
        }
        out
    }

    /// A new material `name` (`.mat.ron` is added if missing) in `parent`, from
    /// [`MATERIAL_TEMPLATE`], tracked in the catalog.
    pub fn create_material(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".mat.ron",
            crate::kind::kinds::MATERIAL,
            "material",
            |_| MATERIAL_TEMPLATE.to_string(),
        )
    }

    /// A new material `name` that inherits `parent_material` and says nothing yet (**Make unique**
    /// writes one beside the scene so one instance can differ without losing its batch).
    pub fn create_material_child(
        &mut self,
        parent: &str,
        name: &str,
        parent_material: &str,
        why: &str,
    ) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".mat.ron",
            crate::kind::kinds::MATERIAL,
            "material",
            |_| crate::matfields::child_material_text(parent_material, why),
        )
    }

    /// A new variant `name` of the prefab `base` (a prefab with `base:` and an empty patch).
    pub fn create_variant(
        &mut self,
        parent: &str,
        name: &str,
        base: &str,
    ) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            crate::prefab::EXT,
            crate::kind::kinds::PREFAB,
            "variant",
            |stem| prism_scene::format::variant_template(stem, base),
        )
    }

    /// A new prefab `name` (`.prefab.ron` is added if missing) in `parent`: one root entity with a
    /// Transform, tracked in the catalog.
    pub fn create_prefab(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            crate::prefab::EXT,
            crate::kind::kinds::PREFAB,
            "prefab",
            prism_scene::format::prefab_template,
        )
    }

    /// A new visual effect `name` (`.vfx.ron`): one duration and a scale parameter, no emitters yet.
    pub fn create_vfx(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".vfx.ron",
            crate::kind::kinds::VFX,
            "VFX",
            |stem| {
                format!(
                    "// A visual effect: emitters spawn particles, tracks drive lights, events and camera shake.\n// {stem}\n(\n    duration: 1.0,\n    params: {{\n        \"scale\": Float(1.0),\n    }},\n    emitters: {{}},\n    tracks: {{}},\n)\n"
                )
            },
        )
    }

    /// A new UI document `name` (`.ui.ron`): an empty tree of widgets.
    pub fn create_ui(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".ui.ron",
            crate::kind::kinds::UI,
            "UI document",
            |stem| prism_scene::format::template(prism_scene::Role::Level, stem),
        )
    }

    /// A new style sheet `name` (`.style.ron`): a few tokens and no classes.
    pub fn create_style(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".style.ron",
            crate::kind::kinds::STYLE,
            "style sheet",
            |_| {
                "// The look of the UI: colours and sizes as tokens, and the classes the widgets name.\n(\n    tokens: {\n        \"ink\": \"#dff3ff\",\n        \"text_size\": 24.0,\n    },\n    classes: {},\n)\n"
                    .to_string()
            },
        )
    }

    /// A new empty level `name` (`.scene.ron` is added if missing) in `parent`, tracked in the
    /// catalog. Its display name is the file's stem.
    pub fn create_scene(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".scene.ron",
            crate::kind::kinds::SCENE,
            "scene",
            |stem| prism_scene::format::template(prism_scene::Role::Level, stem),
        )
    }

    /// A new empty action map `name` (`.input.ron` is added if missing) in `parent`, tracked in
    /// the catalog (U3).
    pub fn create_input_map(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".input.ron",
            crate::kind::kinds::INPUT_MAP,
            "input map",
            |_| crate::input_map::TEMPLATE.to_string(),
        )
    }

    /// A new shader graph `name` (`.pgraph` is added if missing) in `parent`: a surface graph with
    /// its output node, tracked in the catalog (I7).
    pub fn create_graph(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".pgraph",
            crate::kind::kinds::SHADER_GRAPH,
            "graph",
            crate::graph_edit::template,
        )
    }

    /// A new post-process graph `name` (`.pgraph` is added if missing) in `parent`: a `kind: Post` graph that passes the screen through,
    /// tracked in the catalog. It becomes a camera effect once a `PostProcessMaterial` names it (`#[post(shader = ..)]`).
    pub fn create_post_graph(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".pgraph",
            crate::kind::kinds::SHADER_GRAPH,
            "post graph",
            crate::graph_edit::template_post,
        )
    }

    /// A new Gobo script `name` (`.gobo` is added if missing) in `parent`: a behaviour with one
    /// exported field and an `update`, tracked in the catalog.
    pub fn create_script(&mut self, parent: &str, name: &str) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".gobo",
            crate::kind::kinds::SCRIPT,
            "script",
            script_template,
        )
    }

    /// A new data asset `name` (`.data.ron` is added if missing) of the type `ty` in `parent`,
    /// tracked in the catalog; with `inherits` it is a child of that data asset (S9).
    pub fn create_data(
        &mut self,
        parent: &str,
        name: &str,
        ty: &str,
        inherits: Option<&str>,
    ) -> Result<Applied, OpError> {
        self.create_from_template(
            parent,
            name,
            ".data.ron",
            crate::kind::kinds::DATA,
            "data asset",
            |_| match inherits {
                Some(p) => prism_scene::data::child_template(ty, p),
                None => prism_scene::data::template(ty),
            },
        )
    }

    fn create_from_template(
        &mut self,
        parent: &str,
        name: &str,
        ext: &str,
        kind: crate::kind::KindId,
        what: &str,
        template: impl FnOnce(&str) -> String,
    ) -> Result<Applied, OpError> {
        let file = if name.ends_with(ext) {
            name.to_string()
        } else {
            format!("{name}{ext}")
        };
        check_name(&file).map_err(|reason| OpError::BadName {
            name: name.into(),
            reason,
        })?;
        writable(parent)?;
        let path = join(parent, &file);
        // a mounted root (the scripts outside the asset roots) holds what is under its directory
        let root = match self
            .project
            .asset_roots()
            .into_iter()
            .find(|r| r.only.is_some() && r.holds(parent))
        {
            Some(r) => r.path,
            None => self.primary()?,
        };
        if self.lib.get(&path).is_some() || root.join(&path).exists() {
            return Err(OpError::Exists(path));
        }
        let text = template(file.strip_suffix(ext).unwrap_or(&file));
        let mut changes = self.make_dirs(&root, parent);
        changes.push(Change::Write {
            path: root.join(&path),
            before: None,
            after: Some(text.clone().into_bytes()),
        });
        let mut catalog = self.lib.catalog.clone();
        catalog.insert_new(CatalogEntry {
            path: path.clone(),
            kind,
            hash: hash_bytes(text.as_bytes()),
            origin: None,
        });
        changes.extend(self.catalog_change(&catalog));
        let group = Group::new(format!("New {what} {file}"), changes);
        self.commit(group, None)
    }

    /// Creates new files (`(asset path, text)`, relative to the primary asset root) as **one undoable
    /// step** called `label`, tracked in the catalog (an editor extension's generator, K2). Nothing
    /// is overwritten: a path that exists is an error.
    pub fn create_files(
        &mut self,
        label: &str,
        files: &[(String, String)],
    ) -> Result<Applied, OpError> {
        let root = self.primary()?;
        let mut changes: Vec<Change> = Vec::new();
        let mut made: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        let mut catalog = self.lib.catalog.clone();
        for (path, text) in files {
            writable(path)?;
            check_name(name_of(path)).map_err(|reason| OpError::BadName {
                name: path.clone(),
                reason,
            })?;
            if self.lib.get(path).is_some() || root.join(path).exists() {
                return Err(OpError::Exists(path.clone()));
            }
            for c in self.make_dirs(&root, parent_of(path)) {
                if let Change::MakeDir(d) = &c
                    && !made.insert(d.clone())
                {
                    continue;
                }
                changes.push(c);
            }
            if let Some(spec) = self.registry.classify(path) {
                catalog.insert_new(CatalogEntry {
                    path: path.clone(),
                    kind: spec.id.clone(),
                    hash: hash_bytes(text.as_bytes()),
                    origin: None,
                });
            }
            changes.push(Change::Write {
                path: root.join(path),
                before: None,
                after: Some(text.clone().into_bytes()),
            });
        }
        changes.extend(self.catalog_change(&catalog));
        self.commit(Group::new(label.to_string(), changes), None)
    }

    /// **Make local copy**: copies files or folders of installed packages (`paths`, asset paths
    /// under `pkg://`) into the folder `dest` of the project's primary asset root, so they can be
    /// edited. Each item keeps its name (a folder keeps its structure; a whole package, `pkg://<id>`,
    /// lands in a folder named after the id's last part). References between the copied files are
    /// rewritten to the copies; references to package files that are not copied stay as they are.
    /// Nothing is overwritten. One undoable step.
    pub fn make_local_copy(&mut self, paths: &[String], dest: &str) -> Result<Applied, OpError> {
        if paths.is_empty() {
            return Err(OpError::NothingToDo);
        }
        if crate::project::is_package_path(dest) {
            return Err(OpError::ReadOnly(dest.to_string()));
        }
        let root = self.primary()?;
        let roots = self.project.asset_roots();
        // (package asset path, local asset path)
        let mut files: Vec<(String, String)> = Vec::new();
        let mut label_name = String::new();
        for p in paths {
            if !crate::project::is_package_path(p) {
                return Err(OpError::Io(format!(
                    "{p} is not in a package: nothing to copy"
                )));
            }
            // the folder an item's name hangs from: a whole package or a package's scripts
            // folder is named by its id
            let whole = roots
                .iter()
                .filter_map(|r| r.package.as_ref())
                .find(|pk| pk.prefix == *p);
            let (parent, name) = match whole {
                Some(pk) => (
                    p.clone(),
                    pk.id.rsplit('.').next().unwrap_or(&pk.id).to_string(),
                ),
                None => (parent_of(p).to_string(), name_of(p).to_string()),
            };
            if label_name.is_empty() {
                label_name.clone_from(&name);
            }
            let members: Vec<String> = if self.lib.is_dir(p) && self.lib.get(p).is_none() {
                self.lib.files_under(p).map(String::from).collect()
            } else if self.lib.get(p).is_some() {
                vec![p.clone()]
            } else {
                return Err(OpError::NotFound(p.clone()));
            };
            for m in members {
                let under = if whole.is_some() {
                    format!("{name}/{}", m[p.len()..].trim_start_matches('/'))
                } else {
                    m[parent.len()..].trim_start_matches('/').to_string()
                };
                files.push((m, join(dest, &under)));
            }
        }
        files.sort();
        files.dedup();
        let map: HashMap<&str, &str> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let mut changes: Vec<Change> = Vec::new();
        let mut made_dirs: HashSet<PathBuf> = HashSet::new();
        let mut catalog = self.lib.catalog.clone();
        let mut references = 0;
        let mut referrers = 0;
        for (from, to) in &files {
            check_name(name_of(to)).map_err(|reason| OpError::BadName {
                name: name_of(to).into(),
                reason,
            })?;
            if self.lib.get(to).is_some() || root.join(to).exists() {
                return Err(OpError::Exists(to.clone()));
            }
            let info = self
                .lib
                .get(from)
                .ok_or_else(|| OpError::NotFound(from.clone()))?;
            let src = roots[info.root].file(from);
            let mut bytes = fs::read(&src).map_err(|e| io(&src, e))?;
            // the references between copied files
            let mut edits: Vec<(Range<usize>, &str)> = self
                .lib
                .index
                .dependencies_of(from)
                .iter()
                .filter(|r| r.class == RefClass::Path)
                .filter_map(|r| map.get(r.target.as_str()).map(|new| (r.span.clone(), *new)))
                .collect();
            if !edits.is_empty()
                && let Ok(mut text) = String::from_utf8(bytes.clone())
            {
                edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
                for (span, new) in &edits {
                    text.replace_range(span.clone(), new);
                }
                references += edits.len();
                referrers += 1;
                bytes = text.into_bytes();
            }
            let abs = root.join(to);
            let mut dirs = Vec::new();
            let mut d = abs.parent();
            while let Some(dir) = d {
                if dir == root || dir.is_dir() || made_dirs.contains(dir) {
                    break;
                }
                dirs.push(dir.to_path_buf());
                d = dir.parent();
            }
            for dir in dirs.into_iter().rev() {
                made_dirs.insert(dir.clone());
                changes.push(Change::MakeDir(dir));
            }
            catalog.insert_new(CatalogEntry {
                path: to.clone(),
                kind: info.kind.clone(),
                hash: hash_bytes(&bytes),
                origin: None,
            });
            changes.push(Change::Write {
                path: abs,
                before: None,
                after: Some(bytes),
            });
        }
        changes.extend(self.catalog_change(&catalog));
        let n = files.len();
        let label = if n == 1 {
            format!("Make local copy of {label_name}")
        } else {
            format!("Make local copy of {label_name} ({n} files)")
        };
        let mut applied = self.commit(Group::new(label, changes), None)?;
        applied.moved = n;
        applied.references = references;
        applied.referrers = referrers;
        Ok(applied)
    }

    /// The change that writes `catalog` (none if it would not differ from the disk).
    fn catalog_change(&self, catalog: &Catalog) -> Option<Change> {
        let path = self.project.catalog_path();
        let before = fs::read(&path).ok();
        let text = catalog.to_ron();
        if before.as_deref() == Some(text.as_bytes()) {
            return None;
        }
        Some(Change::Write {
            path,
            before,
            after: Some(text.into_bytes()),
        })
    }

    // ---- move and rename ----

    /// Renames the asset or folder `path` to `new_name` (a file name, extension included; see
    /// [`KindRegistry::split_name`]).
    pub fn rename(&mut self, path: &str, new_name: &str) -> Result<Applied, OpError> {
        let plan = self.plan_rename(path, new_name)?;
        self.apply_move(plan)
    }

    /// What [`Assets::rename`] would do.
    pub fn plan_rename(&self, path: &str, new_name: &str) -> Result<MovePlan, OpError> {
        check_name(new_name).map_err(|reason| OpError::BadName {
            name: new_name.into(),
            reason,
        })?;
        let to = join(parent_of(path), new_name);
        let mut plan = self.plan_move(&[(path.to_string(), to)])?;
        plan.label = format!("Rename {} to {new_name}", name_of(path));
        plan.group.label.clone_from(&plan.label);
        Ok(plan)
    }

    /// Moves `paths` into the folder `dir` (`""` is the root), keeping their names.
    pub fn move_into(&mut self, paths: &[String], dir: &str) -> Result<Applied, OpError> {
        let plan = self.plan_move_into(paths, dir)?;
        self.apply_move(plan)
    }

    /// What [`Assets::move_into`] would do.
    pub fn plan_move_into(&self, paths: &[String], dir: &str) -> Result<MovePlan, OpError> {
        let items: Vec<(String, String)> = paths
            .iter()
            .map(|p| (p.clone(), join(dir, name_of(p))))
            .collect();
        let mut plan = self.plan_move(&items)?;
        plan.label = match paths {
            [one] => format!("Move {} to {}", name_of(one), folder_name(dir)),
            many => format!("Move {} items to {}", many.len(), folder_name(dir)),
        };
        plan.group.label.clone_from(&plan.label);
        Ok(plan)
    }

    /// Plans moving each `(from, to)` (asset paths; a file or a folder).
    pub fn plan_move(&self, items: &[(String, String)]) -> Result<MovePlan, OpError> {
        let lib = &*self.lib;
        for (from, to) in items {
            writable(from)?;
            writable(to)?;
        }
        // Without no-ops, and without items inside another moved folder.
        let mut items: Vec<&(String, String)> = items.iter().filter(|(f, t)| f != t).collect();
        if items.is_empty() {
            return Err(OpError::NothingToDo);
        }
        let dirs: Vec<&str> = items
            .iter()
            .filter(|(f, _)| lib.is_dir(f) && lib.get(f).is_none())
            .map(|(f, _)| f.as_str())
            .collect();
        items.retain(|(f, _)| !dirs.iter().any(|d| f.starts_with(&format!("{d}/"))));

        let mut files: Vec<(String, String)> = Vec::new();
        let mut renames: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut dest_dirs: Vec<(PathBuf, String)> = Vec::new(); // (root, destination parent)
        let mut taken: HashSet<&str> = HashSet::new();
        for (from, to) in &items {
            let is_dir = lib.is_dir(from) && lib.get(from).is_none();
            if !is_dir && lib.get(from).is_none() {
                return Err(OpError::NotFound(from.clone()));
            }
            let new_name = name_of(to);
            check_name(new_name).map_err(|reason| OpError::BadName {
                name: new_name.into(),
                reason,
            })?;
            let root = self
                .root_of(from)
                .ok_or_else(|| OpError::NotFound(from.clone()))?;
            if !taken.insert(to) {
                return Err(OpError::Exists(to.clone()));
            }
            if lib.is_dir(to) || lib.get(to).is_some() || root.join(to).exists() {
                return Err(OpError::Exists(to.clone()));
            }
            if is_dir {
                if to.starts_with(&format!("{from}/")) {
                    return Err(OpError::IntoItself(from.clone()));
                }
                let root_idx = self
                    .project
                    .asset_roots()
                    .iter()
                    .position(|r| r.path == root)
                    .unwrap_or(0);
                for old in lib.files_under(from) {
                    if lib.get(old).is_some_and(|i| i.root == root_idx) {
                        files.push((old.to_string(), format!("{to}{}", &old[from.len()..])));
                    }
                }
            } else {
                let kind = lib.get(from).map(|i| i.kind.clone());
                if self.registry.kind_of(to) != kind {
                    return Err(OpError::KindChanged {
                        to: to.clone(),
                        kind: kind.map(|k| k.to_string()).unwrap_or_default(),
                    });
                }
                files.push((from.clone(), to.clone()));
                let meta_from = root.join(format!("{from}.meta"));
                if meta_from.is_file() {
                    renames.push((meta_from, root.join(format!("{to}.meta"))));
                }
            }
            renames.insert(0, (root.join(from), root.join(to)));
            dest_dirs.push((root, parent_of(to).to_string()));
        }

        // Referrers: rewrite every path reference to a moved file, wherever the referrer lives
        // after the move.
        let map: HashMap<&str, &str> = files
            .iter()
            .map(|(o, n)| (o.as_str(), n.as_str()))
            .collect();
        type Splice<'a> = (Range<usize>, &'a str, &'a str, usize);
        let mut edits: BTreeMap<&str, Vec<Splice<'_>>> = BTreeMap::new();
        let mut skipped = Vec::new();
        // a script moved inside the scripts root is a module renamed: `use ai::shade::Shade` follows
        let scripts_prefix = self.project.scripts_asset_prefix();
        let module_of = |file: &str| -> Option<String> {
            let rest = file
                .strip_prefix(scripts_prefix.as_deref()?)?
                .strip_prefix('/')?
                .strip_suffix(".gobo")?;
            Some(rest.replace('/', "::"))
        };
        let modules: HashMap<&str, (String, String)> = files
            .iter()
            .filter_map(|(o, n)| Some((o.as_str(), (module_of(o)?, module_of(n)?))))
            .collect();
        for (old, new) in &files {
            for (from, r) in lib.index.references_to(old) {
                if r.class == RefClass::Module
                    && let Some((om, nm)) = modules.get(old.as_str())
                {
                    // the module path is the start of the span; `::Item` after it stays
                    edits.entry(from).or_default().push((
                        r.span.start..r.span.start + om.len(),
                        om.as_str(),
                        nm.as_str(),
                        r.line,
                    ));
                    continue;
                }
                if r.class != RefClass::Path {
                    skipped.push(format!(
                        "{from}:{}:{}: `{old}` is a module reference",
                        r.line, r.column
                    ));
                    continue;
                }
                edits.entry(from).or_default().push((
                    r.span.clone(),
                    old.as_str(),
                    new.as_str(),
                    r.line,
                ));
            }
        }
        let mut rewrites = Vec::new();
        let mut writes: Vec<Change> = Vec::new();
        let mut at_risk = Vec::new();
        let mut text_after: HashMap<String, String> = HashMap::new();
        for (referrer, mut list) in edits {
            let Some(info) = lib.get(referrer) else {
                continue;
            };
            let root_info = &self.project.asset_roots()[info.root];
            if root_info.is_readonly() {
                skipped.push(format!(
                    "{referrer}: in a package (read-only), left as it is"
                ));
                continue;
            }
            let abs = root_info.file(referrer);
            let bytes = fs::read(&abs).map_err(|e| io(&abs, e))?;
            let Ok(mut text) = String::from_utf8(bytes.clone()) else {
                skipped.push(format!("{referrer}: not text, left as it is"));
                continue;
            };
            list.sort_by_key(|e| std::cmp::Reverse(e.0.start));
            let mut lines = Vec::new();
            for (span, old, new, line) in list {
                if text.get(span.clone()) == Some(old) {
                    text.replace_range(span, new);
                    lines.push(line);
                } else {
                    skipped.push(format!(
                        "{referrer}:{line}: the file changed since it was indexed, not rewritten"
                    ));
                }
            }
            if lines.is_empty() {
                continue;
            }
            lines.sort_unstable();
            let final_path = map.get(referrer).copied().unwrap_or(referrer);
            writes.push(Change::Write {
                path: root_info.path.join(final_path),
                before: Some(bytes),
                after: Some(text.clone().into_bytes()),
            });
            at_risk.push(self.rel(&abs));
            text_after.insert(referrer.to_string(), text);
            rewrites.push(Rewrite {
                referrer: referrer.to_string(),
                count: lines.len(),
                lines,
            });
        }

        // The catalog: moved entries get their path (a GUID is kept); untracked ones are tracked
        // now; a referrer's hash is refreshed only if it was fresh.
        let mut catalog = self.lib.catalog.clone();
        let guid_of: HashMap<String, String> = catalog
            .path_index()
            .into_iter()
            .map(|(p, g)| (p.to_string(), g.clone()))
            .collect();
        for (old, new) in &files {
            let info = lib.get(old);
            if info.is_some_and(|i| i.root != 0) {
                continue;
            }
            match guid_of.get(old) {
                Some(g) => {
                    if let Some(e) = catalog.entry_mut(g) {
                        e.path = new.clone();
                    }
                }
                None => {
                    if let Some(i) = info {
                        catalog.insert_new(CatalogEntry {
                            path: new.clone(),
                            kind: i.kind.clone(),
                            hash: i.hash.clone(),
                            origin: None,
                        });
                    }
                }
            }
        }
        for (referrer, text) in &text_after {
            let Some(info) = lib.get(referrer).filter(|i| i.root == 0) else {
                continue;
            };
            let Some(g) = guid_of.get(referrer.as_str()) else {
                continue;
            };
            if let Some(e) = catalog.entry_mut(g)
                && e.hash == info.hash
            {
                e.hash = hash_bytes(text.as_bytes());
            }
        }

        // Changes in order: folders, renames, rewrites, catalog.
        let mut changes: Vec<Change> = Vec::new();
        let mut made: BTreeSet<PathBuf> = BTreeSet::new();
        for (root, parent) in &dest_dirs {
            for c in self.make_dirs(root, parent) {
                if let Change::MakeDir(p) = &c
                    && made.insert(p.clone())
                {
                    changes.push(c);
                }
            }
        }
        // parents first
        changes.sort_by_key(|c| match c {
            Change::MakeDir(p) => p.components().count(),
            _ => 0,
        });
        for (from, to) in renames {
            changes.push(Change::Rename { from, to });
        }
        changes.extend(writes);
        changes.extend(self.catalog_change(&catalog));

        let label = match items.as_slice() {
            [(f, t)] if parent_of(f) == parent_of(t) => {
                format!("Rename {} to {}", name_of(f), name_of(t))
            }
            [(f, t)] => format!("Move {} to {}", name_of(f), folder_name(parent_of(t))),
            many => format!("Move {} items", many.len()),
        };
        Ok(MovePlan {
            label: label.clone(),
            files,
            rewrites,
            skipped,
            at_risk,
            group: Group::new(label, changes),
        })
    }

    /// Does a planned move.
    pub fn apply_move(&mut self, plan: MovePlan) -> Result<Applied, OpError> {
        let group = plan.group.clone();
        self.commit(group, Some(&plan))
    }

    // ---- delete ----

    /// What deleting `paths` (assets or folders) would do: nothing is changed.
    pub fn plan_delete(&self, paths: &[String]) -> Result<DeletePlan, OpError> {
        let lib = &*self.lib;
        for p in paths {
            writable(p)?;
        }
        let mut items: Vec<&String> = paths.iter().collect();
        let dirs: Vec<&str> = paths
            .iter()
            .filter(|p| lib.is_dir(p) && lib.get(p).is_none())
            .map(String::as_str)
            .collect();
        items.retain(|p| !dirs.iter().any(|d| p.starts_with(&format!("{d}/"))));
        if items.is_empty() {
            return Err(OpError::NothingToDo);
        }
        let mut gone: HashSet<&str> = HashSet::new();
        for p in &items {
            if lib.is_dir(p) && lib.get(p).is_none() {
                gone.extend(lib.files_under(p));
            } else if lib.get(p).is_some() {
                gone.insert(p);
            } else {
                return Err(OpError::NotFound((*p).clone()));
            }
        }
        let mut plan = DeletePlan::default();
        for p in items {
            let is_dir = lib.is_dir(p) && lib.get(p).is_none();
            let members: Vec<&str> = if is_dir {
                lib.files_under(p).collect()
            } else {
                vec![p.as_str()]
            };
            let mut used: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for m in &members {
                for u in lib.used_by(m) {
                    if !gone.contains(u.path.as_str()) {
                        used.entry(u.path).or_default().extend(u.lines);
                    }
                }
            }
            plan.items.push(DeleteItem {
                path: p.clone(),
                is_dir,
                files: members.len(),
                used_by: used
                    .into_iter()
                    .map(|(path, mut lines)| {
                        lines.sort_unstable();
                        lines.dedup();
                        UsedBy { path, lines }
                    })
                    .collect(),
            });
            for m in members {
                if let Some(root) = self.root_of(m) {
                    plan.at_risk.push(self.rel(&root.join(m)));
                }
            }
        }
        Ok(plan)
    }

    /// Deletes `paths`: they go to `.prism/trash`, so the group can be undone. Referrers are left
    /// as they are.
    pub fn delete(&mut self, paths: &[String]) -> Result<Applied, OpError> {
        let plan = self.plan_delete(paths)?;
        let stamp = format!(
            "{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis()),
            TRASH_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let trash = self.trash_dir();
        let bin = trash.join(&stamp);
        let mut changes: Vec<Change> = Vec::new();
        let mut catalog = self.lib.catalog.clone();
        let guid_of: HashMap<String, String> = catalog
            .path_index()
            .into_iter()
            .map(|(p, g)| (p.to_string(), g.clone()))
            .collect();
        let mut made: BTreeSet<PathBuf> = BTreeSet::new();
        let mut moved = 0;
        for it in &plan.items {
            let root = self
                .root_of(&it.path)
                .ok_or_else(|| OpError::NotFound(it.path.clone()))?;
            let dest = bin.join(&it.path);
            // the bin's folders, top first
            let mut acc = trash.clone();
            if let Ok(rest) = dest.parent().unwrap_or(&bin).strip_prefix(&trash) {
                for seg in rest.components() {
                    acc = acc.join(seg);
                    if made.insert(acc.clone()) && !acc.is_dir() {
                        changes.push(Change::MakeDir(acc.clone()));
                    }
                }
            }
            changes.push(Change::Rename {
                from: root.join(&it.path),
                to: dest,
            });
            if !it.is_dir {
                let meta = root.join(format!("{}.meta", it.path));
                if meta.is_file() {
                    changes.push(Change::Rename {
                        from: meta,
                        to: bin.join(format!("{}.meta", it.path)),
                    });
                }
            }
            let members: Vec<String> = if it.is_dir {
                self.lib.files_under(&it.path).map(str::to_string).collect()
            } else {
                vec![it.path.clone()]
            };
            for m in members {
                if let Some(g) = guid_of.get(&m) {
                    catalog.take(g);
                }
                moved += 1;
            }
        }
        changes.extend(self.catalog_change(&catalog));
        let label = match plan.items.as_slice() {
            [one] => format!("Delete {}", name_of(&one.path)),
            many => format!("Delete {} items", many.len()),
        };
        let mut applied = self.commit(Group::new(label, changes), None)?;
        applied.moved = moved;
        Ok(applied)
    }

    // ---- undo and redo ----

    /// Takes the last group back, all of it. On a failure nothing changed and the group is dropped.
    pub fn undo_last(&mut self) -> Result<Applied, OpError> {
        let Some(i) = self.undo.applied.checked_sub(1) else {
            return Err(OpError::NothingToDo);
        };
        let group = self.undo.groups[i].clone();
        let inverted = group.inverted();
        match run(&inverted) {
            Ok(()) => {
                self.undo.applied = i;
                self.undo.groups[i].undone_at = crate::undo::stamp().0;
                self.undo.generation += 1;
                self.after_replay(&group.label, &inverted)
            }
            Err(e) => {
                self.undo.groups.remove(i);
                self.undo.applied = i;
                self.undo.generation += 1;
                Err(match e {
                    OpError::Stale(what) => OpError::Stale(format!(
                        "{what} (cannot undo \u{201c}{}\u{201d})",
                        group.label
                    )),
                    other => other,
                })
            }
        }
    }

    /// Applies the group that was undone, all of it.
    pub fn redo_next(&mut self) -> Result<Applied, OpError> {
        let i = self.undo.applied;
        let Some(group) = self.undo.groups.get(i).cloned() else {
            return Err(OpError::NothingToDo);
        };
        match run(&group.changes) {
            Ok(()) => {
                self.undo.applied = i + 1;
                self.undo.generation += 1;
                self.after_replay(&group.label, &group.changes)
            }
            Err(e) => {
                self.undo.groups.remove(i);
                self.undo.generation += 1;
                Err(match e {
                    OpError::Stale(what) => OpError::Stale(format!(
                        "{what} (cannot redo \u{201c}{}\u{201d})",
                        group.label
                    )),
                    other => other,
                })
            }
        }
    }

    fn after_replay(&mut self, label: &str, ran: &[Change]) -> Result<Applied, OpError> {
        let touched = self.touched(ran);
        let refreshed = self
            .lib
            .refresh(self.project, self.registry)
            .map_err(OpError::from)?;
        Ok(Applied {
            label: label.to_string(),
            moved: touched.renamed.len(),
            touched,
            refreshed,
            ..Applied::default()
        })
    }

    /// Records a group of writes made by [`crate::import`] (the settings of an asset).
    pub(crate) fn commit_writes(
        &mut self,
        label: String,
        changes: Vec<Change>,
    ) -> Result<Applied, OpError> {
        self.commit(Group::new(label, changes), None)
    }
}

/// The name a folder goes by in a label (`the root` for `""`).
fn folder_name(dir: &str) -> &str {
    if dir.is_empty() {
        "the root"
    } else {
        name_of(dir)
    }
}

/// Removes trash older than `days` days (best effort, silent). The Studio calls it when a project
/// opens.
pub fn prune_trash(project: &Project, days: u64) {
    let dir = project.prism_dir().join("trash");
    let Ok(read) = fs::read_dir(&dir) else { return };
    let now = std::time::SystemTime::now();
    for entry in read.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age.as_secs() > days * 86_400);
        if old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// The text of a new script: a behaviour named after the file, ready to attach to an entity.
fn script_template(stem: &str) -> String {
    let name: String = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect();
    let name = if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("Script{name}")
    } else {
        name
    };
    format!(
        "// A behaviour: attach it to an entity in the Studio (Details, Add component, Scripts).\n\
         use ecs::{{@behaviour, @on}}\n\
         use bevy::Transform\n\
         \n\
         @behaviour(requires: [Transform])\n\
         struct {name} {{\n\
         \x20   export speed: float = 1.0\n\
         }}\n\
         \n\
         impl {name} {{\n\
         \x20   @on(update)\n\
         \x20   fn update(var self, dt: float, var t: Transform) {{\n\
         \x20       t.translation.x += self.speed * dt\n\
         \x20   }}\n\
         }}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::lib_of;

    const ROCK: &str = "// Base rock\n(\n    type: \"rock\",\n    textures: ( moss: \"textures/moss.png\" ),\n    other: \"textures/moss.png\",\n)\n";
    const MOSSY: &str = "( parent: \"materials/rock.mat.ron\", params: ( a: 1.0 ) )\n";
    const PLAIN: &str = "( type: \"x\" )\n";

    fn fixture() -> (tempfile::TempDir, Project, Library, KindRegistry) {
        let (g, project, _) = lib_of(&[
            ("materials/rock.mat.ron", ROCK),
            ("materials/mossy.mat.ron", MOSSY),
            ("materials/plain.mat.ron", PLAIN),
            ("textures/moss.png", "png bytes"),
            ("textures/moss.png.meta", "(meta)"),
            ("textures/ui/icon.png", "icon"),
        ]);
        let reg = KindRegistry::builtin();
        // track everything in the catalog, as `prism check --fix` does
        crate::repair::fix_all(&project, &reg).unwrap();
        let lib = Library::load(&project, &reg).unwrap();
        (g, project, lib, reg)
    }

    fn read(project: &Project, rel: &str) -> String {
        fs::read_to_string(project.root().join("assets").join(rel)).unwrap()
    }

    fn exists(project: &Project, rel: &str) -> bool {
        project.root().join("assets").join(rel).exists()
    }

    fn changed_lines(a: &str, b: &str) -> usize {
        a.lines().zip(b.lines()).filter(|(x, y)| x != y).count()
            + a.lines().count().abs_diff(b.lines().count())
    }

    macro_rules! ops {
        ($project:expr, $reg:expr, $lib:expr, $undo:expr) => {
            Assets {
                project: &$project,
                registry: &$reg,
                lib: &mut $lib,
                undo: &mut $undo,
            }
        };
    }

    fn catalog_paths(project: &Project) -> Vec<String> {
        Catalog::load(&project.catalog_path())
            .unwrap()
            .iter()
            .map(|(_, e)| e.path.clone())
            .collect()
    }

    #[test]
    fn rename_rewrites_every_referrer_one_line_each_and_undo_restores_all() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        let before_rock = read(&project, "materials/rock.mat.ron");
        let before_cat = fs::read_to_string(project.catalog_path()).unwrap();
        let guid = lib
            .catalog()
            .by_path("textures/moss.png")
            .unwrap()
            .0
            .clone();

        let done = ops!(project, reg, lib, undo)
            .rename("textures/moss.png", "lichen.png")
            .unwrap();
        assert_eq!(done.label, "Rename moss.png to lichen.png");
        assert!(!exists(&project, "textures/moss.png"));
        assert!(exists(&project, "textures/lichen.png"));
        assert!(
            exists(&project, "textures/lichen.png.meta"),
            "the .meta moves with the file"
        );
        assert!(!exists(&project, "textures/moss.png.meta"));
        // the referrer: two references, still the same lines, comment kept
        let rock = read(&project, "materials/rock.mat.ron");
        assert!(rock.contains("textures/lichen.png") && !rock.contains("moss.png"));
        assert!(rock.starts_with("// Base rock\n"));
        assert_eq!(changed_lines(&before_rock, &rock), 2, "{rock}");
        assert_eq!(done.references, 2);
        assert_eq!(done.referrers, 1);
        // the catalog line moved, the GUID stayed
        let (g2, e) = lib.catalog().by_path("textures/lichen.png").unwrap();
        assert_eq!(g2, &guid);
        assert_eq!(e.kind, crate::kind::kinds::TEXTURE);
        assert!(!catalog_paths(&project).contains(&"textures/moss.png".to_string()));
        // the library already knows
        assert_eq!(lib.used_by("textures/lichen.png").len(), 1);
        assert!(lib.used_by("textures/moss.png").is_empty());
        assert!(undo.can_undo() && !undo.can_redo());

        // one undo takes the whole group back: file, .meta, referrer, catalog
        let u = ops!(project, reg, lib, undo).undo_last().unwrap();
        assert!(
            exists(&project, "textures/moss.png") && exists(&project, "textures/moss.png.meta")
        );
        assert!(!exists(&project, "textures/lichen.png"));
        assert_eq!(read(&project, "materials/rock.mat.ron"), before_rock);
        assert_eq!(
            fs::read_to_string(project.catalog_path()).unwrap(),
            before_cat
        );
        assert!(
            u.touched
                .rewritten
                .iter()
                .any(|p| p.ends_with("rock.mat.ron"))
        );
        assert_eq!(lib.used_by("textures/moss.png").len(), 1);
        assert!(!undo.can_undo() && undo.can_redo());
        assert_eq!(undo.redo_label(), Some("Rename moss.png to lichen.png"));

        // and redo does it again
        ops!(project, reg, lib, undo).redo_next().unwrap();
        assert!(exists(&project, "textures/lichen.png"));
        assert!(read(&project, "materials/rock.mat.ron").contains("lichen.png"));
        assert!(lib.catalog().by_path("textures/lichen.png").is_some());
    }

    /// Bead `prism-studio-nq1.58`: a move or a rename rewrites the references of a scene too, one
    /// line each, and an entity that is merely *called* like a path is left alone.
    #[test]
    fn a_move_rewrites_the_use_lines_of_a_module_and_the_gobo_asset_paths() {
        let (_g, project, mut lib, reg) = fixture();
        fs::create_dir_all(project.root().join("assets/scripts/ai")).unwrap();
        fs::create_dir_all(project.root().join("assets/prefabs")).unwrap();
        fs::write(
            project.root().join("assets/prefabs/bullet.prefab.ron"),
            "( version: 1, role: Prefab, name: \"B\", entities: [] )\n",
        )
        .unwrap();
        fs::write(
            project.root().join("assets/scripts/ai/shade.gobo"),
            "fn shade() {}\n",
        )
        .unwrap();
        fs::write(
            project.root().join("assets/scripts/door.gobo"),
            "use ai::shade::shade\nfn open() { asset::prefab(\"prefabs/bullet.prefab.ron\") }\n",
        )
        .unwrap();
        lib.refresh(&project, &reg).unwrap();
        let mut undo = ProjectUndo::default();
        ops!(project, reg, lib, undo)
            .rename("prefabs/bullet.prefab.ron", "round.prefab.ron")
            .unwrap();
        let door = fs::read_to_string(project.root().join("assets/scripts/door.gobo")).unwrap();
        assert!(door.contains("\"prefabs/round.prefab.ron\""), "{door}");
        ops!(project, reg, lib, undo)
            .rename("scripts/ai/shade.gobo", "tint.gobo")
            .unwrap();
        let door = fs::read_to_string(project.root().join("assets/scripts/door.gobo")).unwrap();
        assert!(door.starts_with("use ai::tint::shade\n"), "{door}");
    }

    #[test]
    fn a_rename_and_a_move_rewrite_a_scene_one_line_each() {
        const SCENE: &str = "// the hall\n(\n    version: 1,\n    role: Level,\n    name: \"Hall\",\n    entities: [\n        ( id: \"rock\", name: \"textures/moss.png\",\n          components: { \"Material\": \"materials/rock.mat.ron\", \"Sprite\": ( image: \"textures/moss.png\" ) } ),\n        ( id: \"p\", name: \"P\", of: \"scenes/prefabs/p.prefab.ron\" ),\n    ],\n)\n";
        let (_g, project, mut lib, reg) = fixture();
        fs::create_dir_all(project.root().join("assets/scenes/prefabs")).unwrap();
        fs::write(project.root().join("assets/scenes/hall.scene.ron"), SCENE).unwrap();
        fs::write(
            project.root().join("assets/scenes/prefabs/p.prefab.ron"),
            "( version: 1, role: Prefab, name: \"P\", entities: [] )\n",
        )
        .unwrap();
        lib.refresh(&project, &reg).unwrap();
        assert_eq!(
            lib.used_by("materials/rock.mat.ron").len(),
            2,
            "mossy and the scene"
        );
        assert_eq!(lib.used_by("scenes/prefabs/p.prefab.ron").len(), 1);
        let mut undo = ProjectUndo::default();

        // rename the texture: one line of the scene (the Sprite's), not the entity's name
        let done = ops!(project, reg, lib, undo)
            .rename("textures/moss.png", "lichen.png")
            .unwrap();
        let scene = read(&project, "scenes/hall.scene.ron");
        assert_eq!(changed_lines(SCENE, &scene), 1, "{scene}");
        assert!(scene.contains("image: \"textures/lichen.png\""));
        assert!(
            scene.contains("name: \"textures/moss.png\""),
            "an entity's name is not a reference"
        );
        assert!(scene.starts_with("// the hall\n"));
        assert!(done.referrers >= 2, "the material and the scene");

        // move the prefab: the `of` follows; the scene still reads as a scene
        ops!(project, reg, lib, undo)
            .move_into(&["scenes/prefabs/p.prefab.ron".to_string()], "scenes")
            .unwrap();
        let scene = read(&project, "scenes/hall.scene.ron");
        assert!(scene.contains("of: \"scenes/p.prefab.ron\""), "{scene}");
        prism_scene::format::read(&scene).unwrap();

        // undo both: the scene is byte for byte what it was
        ops!(project, reg, lib, undo).undo_last().unwrap();
        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert_eq!(read(&project, "scenes/hall.scene.ron"), SCENE);
    }

    #[test]
    fn a_referrer_that_moves_too_is_rewritten_at_its_new_place() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        // moving the folder `materials` rewrites mossy's `parent` (itself moving) once
        let done = ops!(project, reg, lib, undo)
            .rename("materials", "mats")
            .unwrap();
        assert_eq!(done.moved, 3);
        assert!(!exists(&project, "materials"));
        let mossy = read(&project, "mats/mossy.mat.ron");
        assert!(mossy.contains("\"mats/rock.mat.ron\""), "{mossy}");
        // rock's reference to the texture did not change
        assert!(read(&project, "mats/rock.mat.ron").contains("textures/moss.png"));
        assert!(lib.catalog().by_path("mats/rock.mat.ron").is_some());
        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert!(read(&project, "materials/mossy.mat.ron").contains("\"materials/rock.mat.ron\""));
        assert!(!exists(&project, "mats"));
        assert!(lib.catalog().by_path("materials/rock.mat.ron").is_some());
    }

    #[test]
    fn moving_into_a_folder_that_does_not_exist_makes_it_and_undo_removes_it() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        ops!(project, reg, lib, undo)
            .move_into(&["textures/moss.png".into()], "textures/moss/new")
            .unwrap();
        assert!(exists(&project, "textures/moss/new/moss.png"));
        assert!(read(&project, "materials/rock.mat.ron").contains("textures/moss/new/moss.png"));
        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert!(
            !exists(&project, "textures/moss"),
            "the folders it made go too"
        );
        assert!(exists(&project, "textures/moss.png"));
    }

    #[test]
    fn a_new_prefab_has_one_root_a_kind_of_its_own_and_a_variant_is_a_prefab_too() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        let mut a = Assets {
            project: &project,
            registry: &reg,
            lib: &mut lib,
            undo: &mut undo,
        };
        a.create_prefab("prefabs", "Crate").unwrap();
        let text = read(&project, "prefabs/Crate.prefab.ron");
        let s = prism_scene::format::read(&text).unwrap();
        assert_eq!(prism_scene::format::roots(&s).len(), 1, "{text}");
        assert_eq!(
            a.lib
                .get("prefabs/Crate.prefab.ron")
                .map(|f| f.kind.clone()),
            Some(crate::kind::kinds::PREFAB)
        );
        a.create_variant("prefabs", "Big", "prefabs/Crate.prefab.ron")
            .unwrap();
        assert!(exists(&project, "prefabs/Big.prefab.ron"));
        assert!(a.create_prefab("prefabs", "Crate").is_err(), "no overwrite");
        a.undo_last().unwrap();
        a.undo_last().unwrap();
        assert!(!exists(&project, "prefabs/Crate.prefab.ron"));
    }

    #[test]
    fn every_kind_can_be_made_from_the_browser() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        let mut a = Assets {
            project: &project,
            registry: &reg,
            lib: &mut lib,
            undo: &mut undo,
        };
        a.create_vfx("vfx", "spark").unwrap();
        a.create_ui("ui", "menu").unwrap();
        a.create_style("ui", "theme").unwrap();
        for (path, kind) in [
            ("vfx/spark.vfx.ron", crate::kind::kinds::VFX),
            ("ui/menu.ui.ron", crate::kind::kinds::UI),
            ("ui/theme.style.ron", crate::kind::kinds::STYLE),
        ] {
            assert_eq!(
                a.lib.get(path).map(|f| f.kind.clone()),
                Some(kind),
                "{path}"
            );
            assert!(
                prism_scene::Value::parse(&read(&project, path)).is_ok(),
                "{path}"
            );
        }
    }

    #[test]
    fn nothing_is_overwritten_and_bad_requests_are_refused() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        let mut a = ops!(project, reg, lib, undo);
        assert!(matches!(
            a.rename("materials/rock.mat.ron", "plain.mat.ron"),
            Err(OpError::Exists(_))
        ));
        assert!(matches!(
            a.rename("materials/rock.mat.ron", "rock.txt"),
            Err(OpError::KindChanged { .. })
        ));
        assert!(matches!(
            a.rename("materials/rock.mat.ron", "a/b.mat.ron"),
            Err(OpError::BadName { .. })
        ));
        assert!(matches!(
            a.rename("materials/rock.mat.ron", ".hidden.mat.ron"),
            Err(OpError::BadName { .. })
        ));
        assert!(matches!(
            a.move_into(&["textures".into()], "textures/ui"),
            Err(OpError::IntoItself(_))
        ));
        assert!(matches!(
            a.rename("nope.png", "x.png"),
            Err(OpError::NotFound(_))
        ));
        assert!(matches!(
            a.move_into(&["materials/rock.mat.ron".into()], "materials"),
            Err(OpError::NothingToDo)
        ));
        assert!(!undo.can_undo(), "a refused operation leaves no group");
        assert_eq!(read(&project, "materials/rock.mat.ron"), ROCK);
    }

    #[test]
    fn a_file_that_changed_since_makes_the_undo_fail_whole_and_drops_the_group() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        ops!(project, reg, lib, undo)
            .rename("textures/moss.png", "lichen.png")
            .unwrap();
        // someone edits the referrer after the move
        let rock = project.root().join("assets/materials/rock.mat.ron");
        let edited = format!("{}// edited\n", fs::read_to_string(&rock).unwrap());
        fs::write(&rock, &edited).unwrap();
        let err = ops!(project, reg, lib, undo).undo_last().unwrap_err();
        assert!(matches!(err, OpError::Stale(_)), "{err:?}");
        // nothing was half undone: the texture is still renamed, the edit is intact
        assert!(exists(&project, "textures/lichen.png"));
        assert!(!exists(&project, "textures/moss.png"));
        assert_eq!(fs::read_to_string(&rock).unwrap(), edited);
        assert!(!undo.can_undo(), "the group that cannot work is gone");
    }

    #[test]
    fn delete_goes_to_the_trash_lists_users_and_can_be_undone() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        let plan = ops!(project, reg, lib, undo)
            .plan_delete(&["textures/moss.png".into()])
            .unwrap();
        assert!(plan.is_referenced());
        let who: Vec<String> = plan.referrers().into_iter().map(|u| u.path).collect();
        assert_eq!(who, ["materials/rock.mat.ron"]);
        assert_eq!(plan.items[0].used_by[0].lines, [4, 5]);
        // an unreferenced asset has no users
        let free = ops!(project, reg, lib, undo)
            .plan_delete(&["textures/ui/icon.png".into()])
            .unwrap();
        assert!(!free.is_referenced());
        // deleting the referrer together with the target leaves nobody outside
        let both = ops!(project, reg, lib, undo)
            .plan_delete(&["textures/moss.png".into(), "materials/rock.mat.ron".into()])
            .unwrap();
        assert!(
            both.referrers()
                .iter()
                .all(|u| u.path != "materials/rock.mat.ron")
        );

        let done = ops!(project, reg, lib, undo)
            .delete(&["textures/moss.png".into()])
            .unwrap();
        assert!(!exists(&project, "textures/moss.png"));
        assert!(!exists(&project, "textures/moss.png.meta"));
        assert_eq!(done.touched.removed.len(), 2);
        let trash = project.root().join(".prism/trash");
        assert!(trash.is_dir() && fs::read_dir(&trash).unwrap().count() == 1);
        assert!(lib.catalog().by_path("textures/moss.png").is_none());
        // the referrer now dangles, and the library says so
        assert!(!lib.index().dangling().is_empty());

        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert_eq!(read(&project, "textures/moss.png"), "png bytes");
        assert!(exists(&project, "textures/moss.png.meta"));
        assert!(lib.catalog().by_path("textures/moss.png").is_some());
        assert!(lib.index().dangling().is_empty());
    }

    #[test]
    fn deleting_a_folder_takes_everything_in_it() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        let plan = ops!(project, reg, lib, undo)
            .plan_delete(&["textures".into()])
            .unwrap();
        assert_eq!(plan.items[0].files, 2);
        assert!(plan.is_referenced());
        ops!(project, reg, lib, undo)
            .delete(&["textures".into()])
            .unwrap();
        assert!(!exists(&project, "textures"));
        assert!(
            !catalog_paths(&project)
                .iter()
                .any(|p| p.starts_with("textures/"))
        );
        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert_eq!(read(&project, "textures/ui/icon.png"), "icon");
        assert!(catalog_paths(&project).contains(&"textures/ui/icon.png".to_string()));
    }

    #[test]
    fn create_folder_and_material_are_groups_and_the_catalog_tracks_the_material() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        ops!(project, reg, lib, undo)
            .create_folder("materials", "stone")
            .unwrap();
        assert!(project.root().join("assets/materials/stone").is_dir());
        assert!(lib.is_dir("materials/stone"));
        let done = ops!(project, reg, lib, undo)
            .create_material("materials/stone", "granite")
            .unwrap();
        assert_eq!(done.label, "New material granite.mat.ron");
        assert_eq!(
            read(&project, "materials/stone/granite.mat.ron"),
            MATERIAL_TEMPLATE
        );
        assert!(lib.get("materials/stone/granite.mat.ron").is_some());
        let (_, e) = lib
            .catalog()
            .by_path("materials/stone/granite.mat.ron")
            .unwrap();
        assert_eq!(e.hash, hash_bytes(MATERIAL_TEMPLATE.as_bytes()));
        assert!(matches!(
            ops!(project, reg, lib, undo).create_material("materials/stone", "granite"),
            Err(OpError::Exists(_))
        ));
        assert!(matches!(
            ops!(project, reg, lib, undo).create_folder("", "a/b"),
            Err(OpError::BadName { .. })
        ));
        // undo twice: the material, then the folder
        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert!(!exists(&project, "materials/stone/granite.mat.ron"));
        assert!(!catalog_paths(&project).contains(&"materials/stone/granite.mat.ron".to_string()));
        ops!(project, reg, lib, undo).undo_last().unwrap();
        assert!(!exists(&project, "materials/stone"));
        assert!(undo.can_redo());
        // a new operation drops the redo steps
        ops!(project, reg, lib, undo)
            .create_folder("", "extra")
            .unwrap();
        assert!(!undo.can_redo());
    }

    #[test]
    fn undoing_a_new_folder_that_got_a_file_in_it_is_refused_and_keeps_the_file() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        ops!(project, reg, lib, undo)
            .create_folder("", "keep")
            .unwrap();
        fs::write(project.root().join("assets/keep/a.mat.ron"), "()").unwrap();
        assert!(ops!(project, reg, lib, undo).undo_last().is_err());
        assert!(exists(&project, "keep/a.mat.ron"));
    }

    #[test]
    fn the_stack_is_limited_and_names_are_checked() {
        assert!(check_name("rock.mat.ron").is_ok());
        for bad in ["", " a", "a ", ".a", "a/b", "a\\b", "a:b", "a\nb"] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        let mut s = ProjectUndo::default();
        for i in 0..UNDO_LIMIT + 5 {
            s.record(Group::new(format!("g{i}"), Vec::new()));
        }
        assert_eq!(s.history().0.len(), UNDO_LIMIT);
        assert_eq!(s.undo_label(), Some("g104"));
        assert_eq!(parent_of("a/b/c.png"), "a/b");
        assert_eq!(parent_of("c.png"), "");
        assert_eq!(join("", "x"), "x");
        assert_eq!(join("a", "x"), "a/x");
    }

    #[test]
    fn untracked_assets_are_tracked_when_they_move() {
        let (_g, project, mut lib, reg) = fixture();
        let mut undo = ProjectUndo::default();
        // add an asset the catalog does not know
        fs::write(project.root().join("assets/textures/new.png"), "n").unwrap();
        lib.refresh(&project, &reg).unwrap();
        assert!(lib.catalog().by_path("textures/new.png").is_none());
        ops!(project, reg, lib, undo)
            .rename("textures/new.png", "newer.png")
            .unwrap();
        assert!(lib.catalog().by_path("textures/newer.png").is_some());
    }
}
