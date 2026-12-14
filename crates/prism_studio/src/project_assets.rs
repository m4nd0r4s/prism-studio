//! The Edit World's view of the project's files (session S6).
//!
//! Prism's panels read the `Assets` of the world they live in, and those assets come from the
//! `AssetServer`. The Studio's world has to serve **the project that is open** (which changes) and
//! **the text of the open documents, saved or not** (a hosted document is the truth; the file is
//! what it was last saved as). So the world's default asset source is this one:
//!
//! ```text
//!   AssetServer ──read──▶ ProjectReader ──▶ overlay (the open documents' text, set by `hosted`)
//!                                      └──▶ else the file, under the project's asset roots
//!   Prism save-back ──write──▶ DocStore ──▶ overlay + a queue the Studio turns into document edits
//! ```
//!
//! Nothing here touches the disk for a write: a panel's Save lands in the document (one undo step,
//! the dirty dot) and the document's own Save is what writes the file, atomically, like any other
//! document. Reads of files that are not open documents (a texture, a shader the material imports)
//! go to the disk.
//!
//! The pure part (the state, the lookup) has unit tests; [`ProjectReader`] and [`DocStore`] are
//! thin adaptors over it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::asset::AssetPath;
use bevy::asset::io::{
    AssetReader, AssetReaderError, AssetSourceBuilder, AssetSourceId, PathStream, Reader, VecReader,
};
use bevy::prelude::*;
use bevy_prism::asset::save::MatStore;

#[derive(Default)]
struct State {
    /// The mounted asset roots, primary first.
    roots: Vec<PathBuf>,
    /// Asset path (`materials/rock.mat.ron`, `/` separators) to the text of an open document.
    overlay: HashMap<String, String>,
    /// What save-back wrote since the Studio last asked: `(asset path, text)`.
    written: Vec<(String, String)>,
}

/// The project's files as the Edit World sees them. Cheap to clone (a handle).
#[derive(Resource, Clone, Default)]
pub struct ProjectFiles(Arc<Mutex<State>>);

/// An asset path as a key: `/` separators, no leading slash, no `.` or `..`.
pub fn key(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

impl ProjectFiles {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Points the source at a project's asset roots (primary first). Drops every overlay entry.
    pub fn set_roots(&self, roots: Vec<PathBuf>) {
        let mut s = self.lock();
        s.roots = roots;
        s.overlay.clear();
        s.written.clear();
    }

    /// The mounted roots.
    pub fn roots(&self) -> Vec<PathBuf> {
        self.lock().roots.clone()
    }

    /// Shows `text` as the file `path`. `true` if that changed what was there.
    pub fn set_text(&self, path: &str, text: &str) -> bool {
        let mut s = self.lock();
        match s.overlay.get(path) {
            Some(old) if old == text => false,
            _ => {
                s.overlay.insert(path.to_string(), text.to_string());
                true
            }
        }
    }

    /// Stops overriding `path`: the file on disk is read again.
    pub fn clear_text(&self, path: &str) {
        self.lock().overlay.remove(path);
    }

    /// What a read of `path` gives: the open document's text, else the file's bytes. `None` if
    /// neither exists.
    pub fn bytes(&self, path: &Path) -> Option<Vec<u8>> {
        let k = key(path);
        let s = self.lock();
        if let Some(t) = s.overlay.get(&k) {
            return Some(t.clone().into_bytes());
        }
        let roots = s.roots.clone();
        drop(s);
        roots
            .iter()
            .find_map(|root| std::fs::read(root.join(&k)).ok())
    }

    /// The text of `path` (document or file).
    pub fn text(&self, path: &str) -> Option<String> {
        self.bytes(Path::new(path))
            .and_then(|b| String::from_utf8(b).ok())
    }

    /// Whether a read of `path` finds anything.
    pub fn exists(&self, path: &str) -> bool {
        let s = self.lock();
        s.overlay.contains_key(path) || s.roots.iter().any(|r| r.join(path).is_file())
    }

    /// The entries of the directory `dir` (relative paths that include `dir`), from every root
    /// and from the open documents that live in it, sorted and without duplicates. `None` when no
    /// root has such a directory and no document is in it.
    pub fn list(&self, dir: &str) -> Option<Vec<PathBuf>> {
        let s = self.lock();
        let mut found = false;
        let mut names = std::collections::BTreeSet::new();
        for root in &s.roots {
            if let Ok(rd) = std::fs::read_dir(root.join(dir)) {
                found = true;
                for e in rd.flatten() {
                    names.insert(e.file_name().to_string_lossy().into_owned());
                }
            }
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        for k in s.overlay.keys() {
            if let Some(rest) = k.strip_prefix(&prefix) {
                found = true;
                names.insert(rest.split('/').next().unwrap_or(rest).to_string());
            }
        }
        found.then(|| names.into_iter().map(|n| Path::new(dir).join(n)).collect())
    }

    /// Whether `path` is a directory in some root.
    pub fn is_dir(&self, path: &str) -> bool {
        self.lock().roots.iter().any(|r| r.join(path).is_dir())
    }

    /// The root that holds `path` on disk (the primary one when it is nowhere: a new file).
    pub fn root_of(&self, path: &str) -> Option<PathBuf> {
        let s = self.lock();
        s.roots
            .iter()
            .find(|r| r.join(path).is_file())
            .or_else(|| s.roots.first())
            .cloned()
    }

    /// Records a save-back write: the overlay shows it at once and the Studio gets it from
    /// [`take_written`](Self::take_written).
    pub fn write(&self, path: &str, text: &str) {
        let mut s = self.lock();
        s.overlay.insert(path.to_string(), text.to_string());
        s.written.push((path.to_string(), text.to_string()));
    }

    /// What save-back wrote since the last call, oldest first.
    pub fn take_written(&self) -> Vec<(String, String)> {
        std::mem::take(&mut self.lock().written)
    }
}

/// The default asset source of the Edit World.
pub struct ProjectReader(ProjectFiles);

impl AssetReader for ProjectReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        match self.0.bytes(path) {
            Some(b) => Ok(VecReader::new(b)),
            None => Err(AssetReaderError::NotFound(path.to_path_buf())),
        }
    }

    // A `.meta` file is the project's own (a texture's import settings): served like any file;
    // without one the loader's defaults apply, as in a Bevy app.
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let mut meta = path.as_os_str().to_owned();
        meta.push(".meta");
        match self.0.bytes(Path::new(&meta)) {
            Some(b) => Ok(VecReader::new(b)),
            None => Err(AssetReaderError::NotFound(path.to_path_buf())),
        }
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        match self.0.list(&key(path)) {
            Some(entries) => {
                let stream: Box<PathStream> =
                    Box::new(bevy::tasks::futures_lite::stream::iter(entries));
                Ok(stream)
            }
            None => Err(AssetReaderError::NotFound(path.to_path_buf())),
        }
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(self.0.is_dir(&key(path)))
    }
}

/// Where Prism's save-back reads and writes: the documents, not the disk.
pub struct DocStore(pub ProjectFiles);

impl MatStore for DocStore {
    fn read(&self, path: &AssetPath<'_>) -> Result<String, String> {
        let p = key(path.path());
        self.0.text(&p).ok_or_else(|| format!("{p}: not found"))
    }

    fn write(&self, path: &AssetPath<'_>, text: &str) -> Result<(), String> {
        self.0.write(&key(path.path()), text);
        Ok(())
    }
}

/// Makes the Edit World's default asset source and inserts [`ProjectFiles`]. Call it before
/// `DefaultPlugins` (Bevy keeps a source registered before `AssetPlugin` builds).
pub fn register(app: &mut App) -> ProjectFiles {
    let files = ProjectFiles::default();
    let f = files.clone();
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(move || Box::new(ProjectReader(f.clone()))),
    );
    // `pkg://<id>/…`: the installed packages, read-only (K1); `hosted` points it at the project
    prism_pkg_source::register(app);
    app.insert_resource(files.clone());
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(roots: Vec<PathBuf>) -> ProjectFiles {
        let f = ProjectFiles::default();
        f.set_roots(roots);
        f
    }

    #[test]
    fn overlay_wins_over_the_disk_and_clears_back() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("materials")).unwrap();
        std::fs::write(dir.path().join("materials/a.mat.ron"), "disk").unwrap();
        let f = files(vec![dir.path().to_path_buf()]);
        assert_eq!(f.text("materials/a.mat.ron").as_deref(), Some("disk"));
        assert!(f.set_text("materials/a.mat.ron", "open"));
        assert!(
            !f.set_text("materials/a.mat.ron", "open"),
            "same text: no change"
        );
        assert_eq!(f.text("materials/a.mat.ron").as_deref(), Some("open"));
        f.clear_text("materials/a.mat.ron");
        assert_eq!(f.text("materials/a.mat.ron").as_deref(), Some("disk"));
        assert!(f.text("materials/none.mat.ron").is_none());
    }

    #[test]
    fn a_write_shows_at_once_and_is_queued_once() {
        let f = files(vec![]);
        let store = DocStore(f.clone());
        let p = AssetPath::from("materials/a.mat.ron");
        store.write(&p, "new").unwrap();
        assert_eq!(store.read(&p).unwrap(), "new");
        assert_eq!(
            f.take_written(),
            vec![("materials/a.mat.ron".to_string(), "new".to_string())]
        );
        assert!(f.take_written().is_empty());
    }

    #[test]
    fn the_second_root_is_searched_and_keys_are_normalised() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        std::fs::write(b.path().join("x.txt"), "b").unwrap();
        let f = files(vec![a.path().to_path_buf(), b.path().to_path_buf()]);
        assert_eq!(f.bytes(Path::new("/x.txt")).unwrap(), b"b");
        assert_eq!(f.root_of("x.txt").unwrap(), b.path());
        assert_eq!(
            f.root_of("new.txt").unwrap(),
            a.path(),
            "a new file goes to the primary root"
        );
        assert_eq!(key(Path::new("./a//b/c")), "a/b/c");
    }

    #[test]
    fn a_directory_lists_the_disk_and_the_open_documents() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("materials")).unwrap();
        std::fs::write(dir.path().join("materials/a.pgraph"), "x").unwrap();
        let f = files(vec![dir.path().to_path_buf()]);
        f.set_text("materials/b.pgraph", "y");
        f.set_text("materials/a.pgraph", "z");
        assert_eq!(
            f.list("materials").unwrap(),
            vec![
                Path::new("materials/a.pgraph").to_path_buf(),
                Path::new("materials/b.pgraph").to_path_buf()
            ]
        );
        assert_eq!(
            f.list("").unwrap(),
            vec![Path::new("materials").to_path_buf()]
        );
        assert!(f.list("nothing").is_none());
        assert!(f.is_dir("materials") && !f.is_dir("materials/a.pgraph"));
    }

    #[test]
    fn setting_the_roots_drops_the_overlay() {
        let f = files(vec![]);
        f.set_text("a.txt", "x");
        f.set_roots(vec![]);
        assert!(!f.exists("a.txt"));
    }
}
