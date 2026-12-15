//! The builds an output folder holds (S14 polish): what the Export panel lists under *Output*.
//!
//! Every successful export appends a line to `<out>/.prism-builds.json` (the app, the zip, the
//! sizes, the time). The list also shows what is in the folder without a line (an older export,
//! a zip somebody copied there), so it never hides a bundle.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::bundle;

const LOG: &str = ".prism-builds.json";
const KEEP: usize = 60;

/// One export, as the log keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub title: String,
    pub version: String,
    pub build: u32,
    pub profile: String,
    /// File names in the output folder.
    pub app: String,
    #[serde(default)]
    pub zip: Option<String>,
    pub bundle_bytes: u64,
    #[serde(default)]
    pub zip_bytes: Option<u64>,
    #[serde(default)]
    pub binary_bytes: u64,
    #[serde(default)]
    pub stripped: bool,
    /// Seconds since 1970.
    pub at: u64,
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    pub record: Record,
    /// The app is still there.
    pub app_exists: bool,
    pub zip_exists: bool,
    /// What the list shows as the size: the bundle if it is there, else the zip.
    pub bytes: u64,
    /// The path Finder reveals: the zip, else the app.
    pub path: PathBuf,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn read_log(out: &Path) -> Vec<Record> {
    fs::read_to_string(out.join(LOG))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Adds an export to the folder's log (newest last, the oldest dropped past 60).
pub fn append(out: &Path, mut record: Record) -> std::io::Result<()> {
    if record.at == 0 {
        record.at = now();
    }
    let mut all = read_log(out);
    // a re-export of the same app and build replaces the old line
    all.retain(|r| {
        !(r.app == record.app && r.build == record.build && r.version == record.version)
    });
    all.push(record);
    if all.len() > KEEP {
        all.drain(..all.len() - KEEP);
    }
    fs::write(
        out.join(LOG),
        serde_json::to_string_pretty(&all).unwrap_or_default(),
    )
}

fn mtime(p: &Path) -> u64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// The builds in `out`, newest first: the logged ones, then apps and zips that have no line.
pub fn list(out: &Path) -> Vec<Build> {
    let mut builds: Vec<Build> = read_log(out)
        .into_iter()
        .map(|r| {
            let app = out.join(&r.app);
            let zip = r.zip.as_ref().map(|z| out.join(z));
            let app_exists = app.is_dir();
            let zip_exists = zip.as_ref().is_some_and(|z| z.is_file());
            let bytes = if app_exists {
                r.bundle_bytes
            } else {
                r.zip_bytes.unwrap_or(0)
            };
            let path = match (&zip, zip_exists) {
                (Some(z), true) => z.clone(),
                _ => app,
            };
            Build {
                record: r,
                app_exists,
                zip_exists,
                bytes,
                path,
            }
        })
        .collect();
    let known = |name: &str, builds: &[Build]| {
        builds
            .iter()
            .any(|b| b.record.app == name || b.record.zip.as_deref() == Some(name))
    };
    if let Ok(rd) = fs::read_dir(out) {
        let mut extra = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if name.starts_with('.') || known(&name, &builds) {
                continue;
            }
            let (is_app, is_zip) = (
                name.ends_with(".app") && path.is_dir(),
                name.ends_with(".zip") && path.is_file(),
            );
            if !is_app && !is_zip {
                continue;
            }
            let bytes = if is_app {
                bundle::dir_bytes(&path)
            } else {
                fs::metadata(&path).map_or(0, |m| m.len())
            };
            extra.push(Build {
                record: Record {
                    title: name
                        .trim_end_matches(".app")
                        .trim_end_matches(".zip")
                        .to_string(),
                    app: if is_app { name.clone() } else { String::new() },
                    zip: is_zip.then(|| name.clone()),
                    bundle_bytes: if is_app { bytes } else { 0 },
                    zip_bytes: is_zip.then_some(bytes),
                    at: mtime(&path),
                    ..Record::default()
                },
                app_exists: is_app,
                zip_exists: is_zip,
                bytes,
                path,
            });
        }
        builds.extend(extra);
    }
    builds.sort_by_key(|b| std::cmp::Reverse(b.record.at));
    builds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(build: u32, at: u64) -> Record {
        Record {
            title: "G".into(),
            version: "1.0.0".into(),
            build,
            profile: "release".into(),
            app: "G.app".into(),
            zip: Some(format!("G-1.0.0-{build}.zip")),
            bundle_bytes: 100,
            zip_bytes: Some(40),
            binary_bytes: 90,
            stripped: true,
            at,
        }
    }

    #[test]
    fn the_log_lists_newest_first_and_marks_what_is_gone() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("G.app")).unwrap();
        fs::write(d.path().join("G-1.0.0-2.zip"), "zz").unwrap();
        // (later than the file times of what nobody logged: those are "now")
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 1000;
        append(d.path(), rec(1, now + 100)).unwrap();
        append(d.path(), rec(2, now + 200)).unwrap();
        // the same build again replaces its line
        append(d.path(), rec(2, now + 300)).unwrap();
        // a zip nobody logged
        fs::write(d.path().join("Old-0.9.zip"), "123456").unwrap();
        let l = list(d.path());
        assert_eq!(l.len(), 3, "{l:?}");
        assert_eq!(l[0].record.build, 2);
        assert!(l[0].app_exists && l[0].zip_exists);
        assert_eq!(l[0].bytes, 100);
        assert_eq!(l[1].record.build, 1);
        assert!(l[1].app_exists, "the app is one folder: it is the latest");
        assert!(!l[1].zip_exists, "the first build's zip is gone");
        assert!(
            l.iter()
                .any(|b| b.record.title == "Old-0.9" && b.bytes == 6)
        );
    }
}
