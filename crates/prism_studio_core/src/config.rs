//! Per-user state that lives outside any project (proposal §1.2 "Settings", the third layer):
//! `~/.config/prism-studio/`, or the directory in `PRISM_STUDIO_CONFIG_DIR`.
//!
//! In S2 that is the hub's list of recent projects (`recents.ron`). The key map and the theme will
//! live beside it. A file that cannot be read is not an error for the Studio: it starts with the
//! default and says so.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::util::write_atomic;

/// The environment variable that moves the per-user directory (tests, and a scripted check).
pub const CONFIG_DIR_ENV: &str = "PRISM_STUDIO_CONFIG_DIR";

/// How many recent projects are kept.
pub const RECENTS_LIMIT: usize = 12;

const RECENTS_FILE: &str = "recents.ron";

/// The per-user directory: `$PRISM_STUDIO_CONFIG_DIR`, else `~/.config/prism-studio`. `None` if
/// there is no home directory.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(CONFIG_DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join(".config").join("prism-studio"))
}

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A project the user opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    /// The project's directory.
    pub path: PathBuf,
    /// Its name, as it was when last opened.
    pub name: String,
    /// When it was last opened, in seconds since the Unix epoch.
    pub last_opened: u64,
}

/// The recent projects, most recent first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recents {
    entries: Vec<Recent>,
}

impl Recents {
    /// The entries, most recent first.
    pub fn entries(&self) -> &[Recent] {
        &self.entries
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Notes that `path` was opened at `at`: it goes first, once.
    pub fn touch(&mut self, path: &Path, name: &str, at: u64) {
        self.entries.retain(|e| e.path != path);
        self.entries.insert(
            0,
            Recent {
                path: path.to_path_buf(),
                name: name.to_string(),
                last_opened: at,
            },
        );
        self.entries.truncate(RECENTS_LIMIT);
    }

    /// Forgets a project.
    pub fn forget(&mut self, path: &Path) {
        self.entries.retain(|e| e.path != path);
    }

    /// Reads `<dir>/recents.ron`. A missing file is an empty list; a file that does not read is
    /// an empty list too, with the reason.
    pub fn load(dir: &Path) -> (Recents, Option<String>) {
        let path = dir.join(RECENTS_FILE);
        match fs::read_to_string(&path) {
            Ok(text) => match ron::from_str::<Recents>(&text) {
                Ok(r) => (r, None),
                Err(e) => (Recents::default(), Some(format!("{}: {e}", path.display()))),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => (Recents::default(), None),
            Err(e) => (Recents::default(), Some(format!("{}: {e}", path.display()))),
        }
    }

    /// Writes `<dir>/recents.ron` (creating `dir`).
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        write_atomic(
            &dir.join(RECENTS_FILE),
            format!("// Recent projects of Prism Studio (per user, rebuildable).\n{text}\n")
                .as_bytes(),
        )
    }
}

/// `3 min ago`, `2 h ago`, `5 days ago`, for the hub's list.
pub fn ago(now: u64, then: u64) -> String {
    let s = now.saturating_sub(then);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        86_400..=2_591_999 => {
            let d = s / 86_400;
            format!("{d} day{} ago", if d == 1 { "" } else { "s" })
        }
        _ => format!("{} months ago", s / 2_592_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_keeps_one_entry_per_project_most_recent_first() {
        let mut r = Recents::default();
        r.touch(Path::new("/a"), "a", 1);
        r.touch(Path::new("/b"), "b", 2);
        r.touch(Path::new("/a"), "a2", 3);
        let names: Vec<_> = r.entries().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a2", "b"]);
        assert_eq!(r.entries()[0].last_opened, 3);
        r.forget(Path::new("/b"));
        assert_eq!(r.entries().len(), 1);
    }

    #[test]
    fn the_list_is_capped() {
        let mut r = Recents::default();
        for i in 0..RECENTS_LIMIT + 5 {
            r.touch(Path::new(&format!("/p{i}")), "p", i as u64);
        }
        assert_eq!(r.entries().len(), RECENTS_LIMIT);
        assert_eq!(
            r.entries()[0].path,
            Path::new(&format!("/p{}", RECENTS_LIMIT + 4))
        );
    }

    #[test]
    fn it_round_trips_through_the_disk_and_survives_a_bad_file() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("nested/prism-studio");
        let mut r = Recents::default();
        r.touch(Path::new("/work/halflight"), "halflight", 1_700_000_000);
        r.save(&sub).unwrap();
        let (back, warning) = Recents::load(&sub);
        assert_eq!(back, r);
        assert!(warning.is_none());
        // Missing: empty, no warning. Broken: empty, with a reason.
        assert_eq!(
            Recents::load(&dir.path().join("none")).0,
            Recents::default()
        );
        fs::write(sub.join(RECENTS_FILE), "( nope").unwrap();
        let (broken, warning) = Recents::load(&sub);
        assert!(broken.is_empty());
        assert!(warning.unwrap().contains("recents.ron"));
    }

    #[test]
    fn ago_reads_like_a_person() {
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(200, 100), "1 min ago");
        assert_eq!(ago(100 + 7200, 100), "2 h ago");
        assert_eq!(ago(100 + 86_400, 100), "1 day ago");
        assert_eq!(ago(100 + 3 * 86_400, 100), "3 days ago");
    }
}
