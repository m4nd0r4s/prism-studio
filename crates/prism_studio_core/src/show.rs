//! What the viewport's **Show** menu remembers for a project (`.prism/show.ron`, per machine like
//! the rest of `.prism/`): which of the Studio's own things are drawn (grid, icons, cameras,
//! lights, stats), "Only selected", and which layer of which package is shown.
//!
//! "Hide all" (`G`) is a mode, not a choice: it is not saved, so a project never opens empty.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util::write_atomic;

/// The saved half of the Show menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShowFile {
    /// The ground grid.
    #[serde(default = "yes")]
    pub grid: bool,
    /// The icons of entities that have no mesh.
    #[serde(default = "yes")]
    pub icons: bool,
    /// The cameras' frustums.
    #[serde(default = "yes")]
    pub cameras: bool,
    /// The lights' icons and arrows.
    #[serde(default = "yes")]
    pub lights: bool,
    /// The entity count.
    #[serde(default)]
    pub stats: bool,
    /// Icons and layers draw only what belongs to the selection.
    #[serde(default)]
    pub only_selected: bool,
    /// A package's layer, `package id/layer id`, shown or hidden. A layer that is not here has the
    /// default its package registered.
    #[serde(default)]
    pub layers: BTreeMap<String, bool>,
}

fn yes() -> bool {
    true
}

impl Default for ShowFile {
    fn default() -> Self {
        ShowFile {
            grid: true,
            icons: true,
            cameras: true,
            lights: true,
            stats: false,
            only_selected: false,
            layers: BTreeMap::new(),
        }
    }
}

impl ShowFile {
    /// `root/.prism/show.ron`.
    pub fn path(root: &Path) -> PathBuf {
        root.join(".prism").join("show.ron")
    }

    /// Reads it; a missing or unreadable file is the defaults.
    pub fn load(root: &Path) -> ShowFile {
        fs::read_to_string(Self::path(root))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes it atomically; the defaults delete the file.
    pub fn save(&self, root: &Path) -> io::Result<()> {
        let path = Self::path(root);
        if *self == ShowFile::default() {
            let _ = fs::remove_file(&path);
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        write_atomic(&path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_round_trip_and_the_defaults_leave_no_file() {
        let dir = std::env::temp_dir().join(format!("prism-show-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(ShowFile::load(&dir), ShowFile::default());
        let mut s = ShowFile {
            grid: false,
            only_selected: true,
            ..ShowFile::default()
        };
        s.layers.insert("some.pkg/sensors".into(), false);
        s.save(&dir).unwrap();
        assert_eq!(ShowFile::load(&dir), s);
        ShowFile::default().save(&dir).unwrap();
        assert!(!ShowFile::path(&dir).exists(), "the defaults are not saved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_partial_file_still_reads() {
        let dir = std::env::temp_dir().join(format!("prism-show2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".prism")).unwrap();
        fs::write(ShowFile::path(&dir), "(grid: false)").unwrap();
        let s = ShowFile::load(&dir);
        assert!(!s.grid && s.icons && s.cameras && s.lights);
        let _ = fs::remove_dir_all(&dir);
    }
}
