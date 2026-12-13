//! How many units a build has, for its progress (docs/studio-ux.md §10.2).
//!
//! Cargo reports no total. Two sources, in order: the **unit graph** (`cargo build --unit-graph`
//! with `RUSTC_BOOTSTRAP=1`, which is unstable: it is used only for this query, never for the
//! build itself, and a failure just means no total), and the **previous build's** total and
//! duration for the same key (command, profile, package, features, `Cargo.lock` hash), kept in
//! `.prism/build_totals.json`.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build::CargoOptions;

/// What a good build taught.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Previous {
    pub total: usize,
    pub millis: u64,
}

const FILE: &str = "build_totals.json";
/// Keys kept; the oldest keys (by name) go first.
const MAX_KEYS: usize = 32;

/// The key of a build: what changes its set of units.
pub(crate) fn key(dir: &Path, o: &CargoOptions) -> String {
    let lock = std::fs::read(dir.join("Cargo.lock")).unwrap_or_default();
    let hash = Sha256::digest(&lock);
    let short: String = hash.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!(
        "{}|{}|{}|{}|{}|{short}",
        o.command.subcommand(),
        o.profile.as_deref().unwrap_or("dev"),
        o.package.as_deref().unwrap_or(""),
        o.bin.as_deref().unwrap_or(""),
        o.features.join(",") + if o.no_default_features { "!d" } else { "" },
    )
}

fn read(dir: &Path) -> BTreeMap<String, Previous> {
    std::fs::read(dir.join(".prism").join(FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(crate) fn load(dir: &Path, key: &str) -> Option<Previous> {
    read(dir).get(key).copied()
}

pub(crate) fn save(dir: &Path, key: &str, total: usize, took: Duration) {
    // Only where the project already has its `.prism/` (a build never creates one).
    let prism = dir.join(".prism");
    if !prism.is_dir() {
        return;
    }
    let mut all = read(dir);
    all.insert(
        key.to_string(),
        Previous {
            total,
            millis: took.as_millis() as u64,
        },
    );
    while all.len() > MAX_KEYS {
        let Some(first) = all.keys().next().cloned() else {
            break;
        };
        all.remove(&first);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&all) {
        let _ = std::fs::write(prism.join(FILE), bytes);
    }
}

/// The units of the unit graph for `o` (`cargo <cmd> --unit-graph -Z unstable-options`), `None` if
/// Cargo refuses or the answer is not what was expected.
pub(crate) fn query(cargo: &Path, dir: &Path, o: &CargoOptions) -> Option<usize> {
    let mut cmd = Command::new(cargo);
    crate::build::clean_env(&mut cmd);
    cmd.arg(o.command.subcommand())
        .args(["--unit-graph", "-Z", "unstable-options"]);
    // the same selection as the build, none of its output flags
    let args = o.args();
    let mut it = args.iter().skip(2);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--profile" | "--package" | "--bin" | "--features" => {
                cmd.arg(a);
                if let Some(v) = it.next() {
                    cmd.arg(v);
                }
            }
            "--no-default-features" => {
                cmd.arg(a);
            }
            _ => {}
        }
    }
    cmd.current_dir(dir)
        .env("RUSTC_BOOTSTRAP", "1")
        .env("CARGO_TERM_PROGRESS_WHEN", "never")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    if let Some(t) = &o.target_dir {
        cmd.env("CARGO_TARGET_DIR", t);
    }
    for (k, v) in &o.env {
        cmd.env(k, v);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let n = v.get("units")?.as_array()?.len();
    (n > 0).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_round_trip_by_key() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join(".prism")).unwrap();
        let k = key(d.path(), &CargoOptions::build());
        assert_eq!(load(d.path(), &k), None);
        save(d.path(), &k, 540, Duration::from_secs(50));
        assert_eq!(
            load(d.path(), &k),
            Some(Previous {
                total: 540,
                millis: 50_000
            })
        );
        let mut other = CargoOptions::build();
        other.features = vec!["studio".into()];
        assert_eq!(load(d.path(), &key(d.path(), &other)), None);
    }

    #[test]
    fn without_a_prism_dir_nothing_is_written() {
        let d = tempfile::tempdir().unwrap();
        save(d.path(), "k", 1, Duration::ZERO);
        assert!(!d.path().join(".prism").exists());
    }
}
