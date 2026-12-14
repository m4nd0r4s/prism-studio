//! The safety net: `.prism/history` (S10, bead `.50`).
//!
//! Two things live there, both plain text files the user can read and delete:
//!
//! ```text
//! .prism/history/
//!   files/<key>/<unix ms>-<kind>.snap    a snapshot of a file's text, newest = highest name
//!   recovery/<key>.unsaved               the autosave of a document with unsaved edits
//! ```
//!
//! `<key>` is the project-relative path with `%` as `%25` and `/` as `%2F`.
//!
//! * **File history.** Every save writes a snapshot of the text it wrote (`save`); the first save of
//!   a file also keeps the text it replaced (`base`), so *before my edits* is always there; closing
//!   a document with `Don't save` keeps what was thrown away (`discarded`). A snapshot equal to the
//!   newest one is not written. *Show history* lists them, with a diff against the current text and
//!   a restore (which is an undoable edit of the document, never a silent overwrite).
//! * **Recovery.** While a document has unsaved edits the Studio rewrites its `.unsaved` file every
//!   ~30 s (see [`Documents::autosave`](crate::document::Documents::autosave)). A save, a close or a
//!   clean exit removes it. So a file that is still there when the project opens is the
//!   work a crash (or a kill) left behind: [`HistoryStore::recoveries`] lists it and the Studio
//!   offers *Restore unsaved changes*, with a diff.
//!
//! **Size.** The history is bounded ([`Limits`]): per file the newest [`Limits::per_file`]
//! snapshots (but never fewer than the newest three, whatever their age) and none older than
//! [`Limits::max_age_days`]; over the whole folder [`Limits::total_bytes`], dropping the oldest
//! snapshots of any file first. [`HistoryStore::prune`] runs when a project opens and, for the file
//! concerned, after every snapshot. Everything here is best effort: an I/O error loses a snapshot,
//! never an edit, and is returned for the caller to log.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::util::write_atomic;

/// Why a snapshot was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    /// The text that a save wrote.
    Save,
    /// The text on disk just before the first save the Studio made of the file.
    Base,
    /// The unsaved text of a document closed with *Don't save*.
    Discarded,
    /// The document's text just before a restore replaced it (so the restore can be taken back).
    Replaced,
}

impl SnapKind {
    fn name(self) -> &'static str {
        match self {
            SnapKind::Save => "save",
            SnapKind::Base => "base",
            SnapKind::Discarded => "discarded",
            SnapKind::Replaced => "replaced",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "save" => SnapKind::Save,
            "base" => SnapKind::Base,
            "discarded" => SnapKind::Discarded,
            "replaced" => SnapKind::Replaced,
            _ => return None,
        })
    }

    /// For the list: `Saved`, `Before the first save`, …
    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Save => "Saved",
            SnapKind::Base => "Before the first save",
            SnapKind::Discarded => "Closed without saving",
            SnapKind::Replaced => "Before a restore",
        }
    }
}

/// One snapshot of a file's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// The name of its file without `.snap` (`1765000000000-save`): what [`HistoryStore::read`] takes.
    pub id: String,
    /// When it was taken (Unix ms).
    pub at: u64,
    /// Why.
    pub kind: SnapKind,
    /// Its size in bytes.
    pub size: u64,
}

/// The autosave of a document that was not saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// The project-relative path.
    pub rel: String,
    /// When it was written (Unix ms).
    pub at: u64,
    /// The unsaved text.
    pub text: String,
    /// A hash of the text the file had on disk when the autosave was written.
    pub base: u64,
}

/// How much the history keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Snapshots per file.
    pub per_file: usize,
    /// Days a snapshot may be kept (the newest three of a file are exempt).
    pub max_age_days: u64,
    /// Bytes for the whole folder.
    pub total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_file: 40,
            max_age_days: 30,
            total_bytes: 32 * 1024 * 1024,
        }
    }
}

/// A hash of a text (FNV-1a, 64 bit): to tell whether the file is the one an autosave was made on.
pub fn text_hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

/// Now, in Unix milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn key_of(rel: &str) -> String {
    rel.replace('%', "%25").replace('/', "%2F")
}

fn rel_of(key: &str) -> String {
    key.replace("%2F", "/").replace("%25", "%")
}

/// `.prism/history` of one project.
#[derive(Clone, Debug)]
pub struct HistoryStore {
    dir: PathBuf,
    limits: Limits,
}

impl HistoryStore {
    /// The store of the project at `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            dir: root.join(".prism").join("history"),
            limits: Limits::default(),
        }
    }

    /// The same store with other limits (tests, a setting later).
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Its limits.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    fn file_dir(&self, rel: &str) -> PathBuf {
        self.dir.join("files").join(key_of(rel))
    }

    fn recovery_path(&self, rel: &str) -> PathBuf {
        self.dir
            .join("recovery")
            .join(format!("{}.unsaved", key_of(rel)))
    }

    // ---- file history ----

    /// Keeps `text` as a snapshot of `rel`, unless it is the newest snapshot's text already.
    /// Returns the snapshot, or `None` for a duplicate.
    pub fn snapshot(&self, rel: &str, text: &str, kind: SnapKind) -> io::Result<Option<Snapshot>> {
        let list = self.list(rel);
        if let Some(newest) = list.first()
            && self.read(rel, &newest.id).as_deref() == Some(text)
        {
            return Ok(None);
        }
        let dir = self.file_dir(rel);
        fs::create_dir_all(&dir)?;
        // Two snapshots in one millisecond must not collide: the id counts up past the newest.
        let at = now_ms().max(list.first().map_or(0, |s| s.at + 1));
        let id = format!("{at:013}-{}", kind.name());
        write_atomic(&dir.join(format!("{id}.snap")), text.as_bytes())?;
        let snap = Snapshot {
            id,
            at,
            kind,
            size: text.len() as u64,
        };
        let _ = self.prune_file(rel);
        Ok(Some(snap))
    }

    /// The snapshots of `rel`, newest first.
    pub fn list(&self, rel: &str) -> Vec<Snapshot> {
        let Ok(rd) = fs::read_dir(self.file_dir(rel)) else {
            return Vec::new();
        };
        let mut out: Vec<Snapshot> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let id = name.strip_suffix(".snap")?.to_string();
                let (at, kind) = id.split_once('-')?;
                Some(Snapshot {
                    at: at.parse().ok()?,
                    kind: SnapKind::parse(kind)?,
                    size: e.metadata().map_or(0, |m| m.len()),
                    id,
                })
            })
            .collect();
        out.sort_by(|a, b| b.id.cmp(&a.id));
        out
    }

    /// The text of a snapshot.
    pub fn read(&self, rel: &str, id: &str) -> Option<String> {
        if id.contains('/') || id.contains('\\') || id.contains("..") {
            return None;
        }
        fs::read_to_string(self.file_dir(rel).join(format!("{id}.snap"))).ok()
    }

    /// Whether any snapshot of `rel` exists.
    pub fn has(&self, rel: &str) -> bool {
        !self.list(rel).is_empty()
    }

    // ---- recovery ----

    /// Writes the autosave of `rel`: `text` is its unsaved text, `base` the [`text_hash`] of the
    /// text on disk it is made on.
    pub fn write_recovery(&self, rel: &str, text: &str, base: u64) -> io::Result<()> {
        let path = self.recovery_path(rel);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let body = format!("#prism-history v1 base={base} at={}\n{text}", now_ms());
        write_atomic(&path, body.as_bytes())
    }

    /// Removes the autosave of `rel` (a save, a close, a clean exit). `true` if there was one.
    pub fn clear_recovery(&self, rel: &str) -> bool {
        fs::remove_file(self.recovery_path(rel)).is_ok()
    }

    /// The autosaves left in the folder: what an interrupted session never saved.
    pub fn recoveries(&self) -> Vec<Recovery> {
        let Ok(rd) = fs::read_dir(self.dir.join("recovery")) else {
            return Vec::new();
        };
        let mut out: Vec<Recovery> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let key = name.strip_suffix(".unsaved")?;
                let raw = fs::read_to_string(e.path()).ok()?;
                let (head, text) = raw.split_once('\n')?;
                let mut base = None;
                let mut at = 0;
                for part in head.strip_prefix("#prism-history v1 ")?.split(' ') {
                    match part.split_once('=') {
                        Some(("base", v)) => base = v.parse().ok(),
                        Some(("at", v)) => at = v.parse().unwrap_or(0),
                        _ => {}
                    }
                }
                Some(Recovery {
                    rel: rel_of(key),
                    at,
                    text: text.to_string(),
                    base: base?,
                })
            })
            .collect();
        out.sort_by(|a, b| a.rel.cmp(&b.rel));
        out
    }

    // ---- size ----

    fn prune_file(&self, rel: &str) -> io::Result<usize> {
        let list = self.list(rel);
        let cutoff = now_ms().saturating_sub(self.limits.max_age_days * 86_400_000);
        let mut removed = 0;
        for (i, s) in list.iter().enumerate() {
            let too_many = i >= self.limits.per_file;
            let too_old = s.at < cutoff && i >= 3;
            if too_many || too_old {
                fs::remove_file(self.file_dir(rel).join(format!("{}.snap", s.id)))?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Applies the limits to the whole folder. Returns how many snapshots went.
    pub fn prune(&self) -> usize {
        let Ok(rd) = fs::read_dir(self.dir.join("files")) else {
            return 0;
        };
        let mut removed = 0;
        let mut all: Vec<(u64, PathBuf, u64)> = Vec::new();
        for e in rd.flatten() {
            let key = e.file_name().to_string_lossy().into_owned();
            let rel = rel_of(&key);
            removed += self.prune_file(&rel).unwrap_or(0);
            for s in self.list(&rel) {
                all.push((
                    s.at,
                    self.file_dir(&rel).join(format!("{}.snap", s.id)),
                    s.size,
                ));
            }
            let _ = fs::remove_dir(e.path());
        }
        let mut total: u64 = all.iter().map(|a| a.2).sum();
        all.sort();
        for (_, path, size) in all {
            if total <= self.limits.total_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total -= size;
                removed += 1;
            }
        }
        removed
    }

    /// The bytes the folder holds (snapshots and autosaves).
    pub fn size(&self) -> u64 {
        fn walk(p: &Path) -> u64 {
            let Ok(rd) = fs::read_dir(p) else { return 0 };
            rd.flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => walk(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        }
        walk(&self.dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, HistoryStore) {
        let d = tempfile::tempdir().unwrap();
        let s = HistoryStore::new(d.path());
        (d, s)
    }

    #[test]
    fn snapshots_list_newest_first_and_skip_duplicates() {
        let (_d, s) = store();
        let a = s
            .snapshot("a/b.ron", "one", SnapKind::Base)
            .unwrap()
            .unwrap();
        let b = s
            .snapshot("a/b.ron", "two", SnapKind::Save)
            .unwrap()
            .unwrap();
        assert!(
            s.snapshot("a/b.ron", "two", SnapKind::Save)
                .unwrap()
                .is_none()
        );
        let list = s.list("a/b.ron");
        assert_eq!(
            list.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            [b.id.as_str(), a.id.as_str()]
        );
        assert_eq!(s.read("a/b.ron", &a.id).as_deref(), Some("one"));
        assert_eq!(s.read("a/b.ron", "../x"), None);
        assert_eq!(list[0].kind, SnapKind::Save);
    }

    #[test]
    fn keys_survive_slashes_and_percent() {
        for rel in ["a/b.ron", "100%/x y.ron", "%2F"] {
            assert_eq!(rel_of(&key_of(rel)), rel);
        }
    }

    #[test]
    fn per_file_and_total_limits_prune_the_oldest() {
        let (d, _) = store();
        let s = HistoryStore::new(d.path()).with_limits(Limits {
            per_file: 3,
            max_age_days: 30,
            total_bytes: 40,
        });
        for i in 0..6 {
            s.snapshot("f.ron", &format!("version {i}"), SnapKind::Save)
                .unwrap();
        }
        assert_eq!(s.list("f.ron").len(), 3, "per file");
        for i in 0..4 {
            s.snapshot("g.ron", &format!("other text {i}"), SnapKind::Save)
                .unwrap();
        }
        s.prune();
        let bytes: u64 = s
            .list("f.ron")
            .iter()
            .chain(&s.list("g.ron"))
            .map(|x| x.size)
            .sum();
        assert!(bytes <= 40, "{bytes}");
        // the oldest snapshots (of any file) went first: the newest of g.ron survived
        assert_eq!(
            s.read("g.ron", &s.list("g.ron")[0].id).as_deref(),
            Some("other text 3")
        );
    }

    #[test]
    fn recovery_round_trips_and_clears() {
        let (_d, s) = store();
        s.write_recovery("x/a.scene.ron", "(\n  a: 1,\n)\n", 42)
            .unwrap();
        let r = s.recoveries();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].rel, "x/a.scene.ron");
        assert_eq!(r[0].text, "(\n  a: 1,\n)\n");
        assert_eq!(r[0].base, 42);
        assert!(s.clear_recovery("x/a.scene.ron"));
        assert!(s.recoveries().is_empty());
        assert!(!s.clear_recovery("x/a.scene.ron"));
    }

    #[test]
    fn hashes_tell_texts_apart() {
        assert_ne!(text_hash("a"), text_hash("b"));
        assert_eq!(text_hash("same"), text_hash("same"));
    }
}
