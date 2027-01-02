//! A downloaded Studio: `Prism Studio.app`, away from the repository it was built in.
//!
//! What the Studio reads beside its own code (the guides, the packages of the templates) is in the
//! repository when it runs from there, and in `Contents/Resources` of the app otherwise
//! (`scripts/bundle.sh` puts it there).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::pkg::{Package, PkgError, Registry};

/// `Contents/Resources` of the app this program is in.
pub fn resources() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    resources_of(&exe)
}

fn resources_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    (macos.ends_with("MacOS") && contents.ends_with("Contents"))
        .then(|| contents.join("Resources"))
        .filter(|r| r.is_dir())
}

/// The repository this program was built in, when it is on this computer and the program is not an
/// installed app.
pub fn checkout() -> Option<PathBuf> {
    if resources().is_some() {
        return None;
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .ok()
        .filter(|s| s.join("crates/prism_studio_link/Cargo.toml").is_file())
}

/// The `PATH` with the folders Rust and Homebrew install to, or `None` when nothing is missing. An
/// app opened from the Finder gets only the system's folders, so it would not find `cargo`.
pub fn path_with_tools(path: Option<OsString>, home: Option<&Path>) -> Option<OsString> {
    let mut dirs: Vec<PathBuf> = path
        .as_ref()
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    let tools = home
        .map(|h| h.join(".cargo/bin"))
        .into_iter()
        .chain(["/opt/homebrew/bin".into(), "/usr/local/bin".into()]);
    let missing: Vec<PathBuf> = tools.filter(|d| d.is_dir() && !dirs.contains(d)).collect();
    if missing.is_empty() {
        return None;
    }
    dirs.extend(missing);
    std::env::join_paths(dirs).ok()
}

/// Publishes the packages in `folder` the registry does not have at their version (the Marketplace of
/// a downloaded Studio would be empty), once per Studio version. Returns how many were added.
pub fn seed_registry(folder: &Path, home: &Path, studio: &str) -> Result<usize, PkgError> {
    let mark = home.join("registry").join(format!("seeded-{studio}"));
    if mark.is_file() {
        return Ok(0);
    }
    let mut reg = Registry::open(home)?;
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| PkgError::io(folder, e))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("package.toml").is_file())
        .collect();
    dirs.sort();
    let mut added = 0;
    for dir in dirs {
        let m = Package::load(&dir)?.manifest;
        // (a version the user published from a checkout stays)
        if reg.entry(&m.id, &m.version).is_none() {
            reg.publish_local(&dir)?;
            added += 1;
        }
    }
    std::fs::create_dir_all(home.join("registry"))
        .and_then(|()| std::fs::write(&mark, ""))
        .map_err(|e| PkgError::io(&mark, e))?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packages_of_the_app_are_published_once() {
        let t = tempfile::tempdir().unwrap();
        let folder = checkout().unwrap().join("packages");
        let n = seed_registry(&folder, t.path(), "1").unwrap();
        assert!(n >= 10, "{n}");
        let reg = Registry::open(t.path()).unwrap();
        for template in crate::templates::all() {
            for id in template.packages {
                assert!(reg.latest(id).is_some(), "{id}");
            }
        }
        assert_eq!(seed_registry(&folder, t.path(), "1").unwrap(), 0);
        assert_eq!(seed_registry(&folder, t.path(), "2").unwrap(), 0);
    }

    #[test]
    fn the_resources_are_beside_the_program_of_an_app_only() {
        let t = tempfile::tempdir().unwrap();
        let app = t.path().join("Prism Studio.app/Contents");
        std::fs::create_dir_all(app.join("Resources")).unwrap();
        assert_eq!(
            resources_of(&app.join("MacOS/prism-studio")),
            Some(app.join("Resources"))
        );
        assert_eq!(
            resources_of(&t.path().join("target/debug/prism-studio")),
            None
        );
        assert!(checkout().is_some(), "the tests run in the repository");
    }

    #[test]
    fn cargo_is_found_when_the_finder_opens_the_app() {
        let t = tempfile::tempdir().unwrap();
        let bin = t.path().join(".cargo/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let path = path_with_tools(Some("/usr/bin:/bin".into()), Some(t.path())).unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(dirs[0], Path::new("/usr/bin"), "what was there comes first");
        assert!(dirs.contains(&bin));
        assert_eq!(path_with_tools(Some(path), Some(t.path())), None);
    }
}
