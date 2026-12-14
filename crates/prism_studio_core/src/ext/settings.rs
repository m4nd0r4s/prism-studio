//! What a project says about its extensions: which are turned off, and which permissions were
//! approved for which package. Kept in `.prism/extensions.toml` (per machine and project, like the
//! rest of `.prism/`), not in the manifest: approving a permission is a decision of the person at
//! this keyboard, and a package someone else committed never approves itself.
//!
//! ```toml
//! disabled = ["studio.noisy-tool"]
//!
//! [approved]
//! "studio.fetcher" = ["net"]
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::host::Settings;
use crate::pkg::Permission;

pub const FILE: &str = "extensions.toml";

#[derive(Serialize, Deserialize, Default)]
struct Raw {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    disabled: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    approved: BTreeMap<String, Vec<String>>,
}

pub fn path(root: &Path) -> PathBuf {
    root.join(".prism").join(FILE)
}

/// Reads the settings; a missing or unreadable file is "nothing off, nothing approved".
pub fn load(root: &Path) -> Settings {
    let Ok(text) = fs::read_to_string(path(root)) else {
        return Settings::default();
    };
    let raw: Raw = toml_edit::de::from_str(&text).unwrap_or_default();
    Settings {
        disabled: raw.disabled.into_iter().collect::<BTreeSet<_>>(),
        approved: raw
            .approved
            .into_iter()
            .map(|(id, ps)| {
                (
                    id,
                    ps.iter().filter_map(|p| Permission::from_id(p)).collect(),
                )
            })
            .collect(),
    }
}

pub fn save(root: &Path, s: &Settings) -> std::io::Result<()> {
    let raw = Raw {
        disabled: s.disabled.iter().cloned().collect(),
        approved: s
            .approved
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(id, ps)| (id.clone(), ps.iter().map(|p| p.id().to_string()).collect()))
            .collect(),
    };
    let p = path(root);
    if raw.disabled.is_empty() && raw.approved.is_empty() {
        let _ = fs::remove_file(&p);
        return Ok(());
    }
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = toml_edit::ser::to_string_pretty(&raw)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    fs::write(p, text)
}

/// Turns one extension on or off for the project.
pub fn set_enabled(root: &Path, id: &str, enabled: bool) -> std::io::Result<Settings> {
    let mut s = load(root);
    if enabled {
        s.disabled.remove(id);
    } else {
        s.disabled.insert(id.to_string());
    }
    save(root, &s)?;
    Ok(s)
}

/// Approves `perms` (and nothing else) for the package.
pub fn approve(root: &Path, id: &str, perms: &[Permission]) -> std::io::Result<Settings> {
    let mut s = load(root);
    if perms.is_empty() {
        s.approved.remove(id);
    } else {
        s.approved.insert(id.to_string(), perms.to_vec());
    }
    save(root, &s)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("ext-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(load(&dir).disabled.is_empty());
        set_enabled(&dir, "a.b", false).unwrap();
        approve(&dir, "c.d", &[Permission::Net]).unwrap();
        let s = load(&dir);
        assert!(s.disabled.contains("a.b"));
        assert_eq!(s.approved["c.d"], vec![Permission::Net]);
        set_enabled(&dir, "a.b", true).unwrap();
        approve(&dir, "c.d", &[]).unwrap();
        assert!(!path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
