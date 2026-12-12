//! Data assets in the Studio (session S9, proposal §1.7): the operations on a `.data.ron`
//! [`Document`], the cached loader the resolver reads through, and the problems of a data asset.
//!
//! The model is `prism_scene::data` (the format, the `parent:` chain, the merge): this module is the
//! Studio's half, as `scene` and `instance` are for scenes. Every operation is **one undo step** on
//! the document and **one line of the file** (`values: ( damage: 14.0 )` is one line, or, when the
//! file has a line per field, the field's line), and the file stays **sparse**: a field the file does
//! not set is the parent's or the type's default, so setting a value that equals what the parent says
//! takes the line away (a *revert*).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use prism_doc::{Path as DocPath, RonDoc, Seg};
use prism_scene::Value;
use prism_scene::data::{self, DataAsset, DataError, DataLoader, DataProblem, Issue, Severity};
use prism_scene::patch::remove_at;
use prism_scene::value::quote;

use crate::check::{Problem, Severity as CheckSeverity};
use crate::document::{Document, DocumentError, Documents};
use crate::instance::{Stamp, stamp_of};
use crate::kind::kinds;
use crate::scene::set_nested;

/// Why a data operation did not happen.
#[derive(Debug, thiserror::Error)]
pub enum DataOpError {
    /// The document is not a data asset.
    #[error("{0} is not a data asset")]
    NotData(String),
    /// The text does not read as a data asset.
    #[error(transparent)]
    Data(#[from] DataError),
    /// What was asked cannot be done, and why.
    #[error("{0}")]
    Refused(String),
    /// The document refused the edit.
    #[error(transparent)]
    Doc(#[from] DocumentError),
}

type Result<T> = std::result::Result<T, DataOpError>;

/// Whether the document is a data asset.
pub fn is_data(doc: &Document) -> bool {
    doc.kind() == Some(&kinds::DATA)
}

/// Reads the data asset from the document's text.
pub fn read(doc: &Document) -> Result<DataAsset> {
    if !is_data(doc) {
        return Err(DataOpError::NotData(doc.rel().to_string()));
    }
    Ok(data::read(doc.text())?)
}

fn root() -> DocPath {
    DocPath::root()
}

fn values_path() -> DocPath {
    root().join(Seg::key("values"))
}

fn field_path(path: &[String]) -> DocPath {
    path.iter()
        .fold(values_path(), |p, f| p.join(Seg::key(f.as_str())))
}

fn has(doc: &Document, path: &DocPath) -> bool {
    doc.ron().is_some_and(|r| r.contains(path))
}

/// Sets the field `path` (the struct fields from `values` down) to `value`. A field the file does
/// not set is **added** (with any struct around it that is missing), one line. `gesture` is
/// `Some(is_final)` while a control is being dragged: the whole drag is one undo step.
pub fn set_field(
    doc: &mut Document,
    path: &[String],
    value: &Value,
    gesture: Option<bool>,
) -> Result<()> {
    let asset = read(doc)?;
    if path.is_empty() {
        return Err(DataOpError::Refused("there is no field to set".into()));
    }
    if !has(doc, &values_path()) {
        // A hand-written file without `values:`: it gets one holding this field.
        let mut v = value.clone();
        for f in path.iter().rev() {
            v = Value::Struct(None, vec![(f.clone(), v)]);
        }
        doc.set_entry(&root(), "values", &v.to_ron())?;
        return Ok(());
    }
    set_nested(
        doc,
        &values_path(),
        Some(&asset.values),
        path,
        value,
        gesture,
    )
    .map_err(|e| DataOpError::Refused(e.to_string()))
}

/// Takes the field `path` back to the parent's value (`unset`: the line goes). A struct left
/// empty by it goes too (the file stays sparse). Returns how many fields went (0: it did not set it).
pub fn revert(doc: &mut Document, path: &[String]) -> Result<usize> {
    let asset = read(doc)?;
    if path.is_empty() {
        return revert_all(doc);
    }
    if asset.values.at(path).is_none() {
        return Ok(0);
    }
    // The outermost struct that becomes empty once this field is gone is what is removed.
    let mut after = asset.values.clone();
    remove_at(&mut after, path);
    let mut cut = path.len();
    while cut > 1 {
        match after.at(&path[..cut - 1]) {
            Some(Value::Struct(_, f)) if f.is_empty() => cut -= 1,
            _ => break,
        }
    }
    let label = format!("Revert {}", path.join("."));
    doc.group(&label, |d| d.remove(&field_path(&path[..cut])))?;
    Ok(1)
}

/// Takes every field back: `values: ()`. One undo step; returns how many fields went.
pub fn revert_all(doc: &mut Document) -> Result<usize> {
    let asset = read(doc)?;
    let n = asset.sets().len();
    if n == 0 {
        return Ok(0);
    }
    doc.group("Revert all values", |d| {
        d.set(&values_path(), "()").map_err(DataOpError::from)
    })?;
    Ok(n)
}

/// Makes the asset inherit from `parent` (an asset path), or from nothing. A loop is refused.
/// `own` is this asset's own path, as the loader knows it.
pub fn set_parent(
    doc: &mut Document,
    own: &str,
    parent: Option<&str>,
    loader: &dyn DataLoader,
) -> Result<()> {
    let asset = read(doc)?;
    let key = root().join(Seg::key("parent"));
    match parent {
        Some(p) => {
            if data::would_cycle(own, p, loader) {
                return Err(DataOpError::Refused(format!(
                    "{p} inherits from this asset, so this one cannot inherit from it"
                )));
            }
            if asset.parent.as_deref() == Some(p) {
                return Ok(());
            }
            if has(doc, &key) {
                doc.set(&key, &quote(p))?;
            } else {
                doc.set_entry(&root(), "parent", &quote(p))?;
            }
        }
        None => {
            if has(doc, &key) {
                doc.remove(&key)?;
            }
        }
    }
    Ok(())
}

// ---- reading assets for the resolver ---------------------------------------------------------

type CacheEntry = (Stamp, std::result::Result<Arc<DataAsset>, String>);

/// Data assets parsed once and kept until the document or the file changes.
#[derive(Default)]
pub struct DataCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
}

impl DataCache {
    /// A loader reading through the open documents first (their text, saved or not), then the
    /// files, with this cache.
    pub fn loader<'a>(
        &'a self,
        docs: &'a Documents,
        resolve_abs: &'a dyn Fn(&str) -> Option<PathBuf>,
    ) -> CachedDataLoader<'a> {
        CachedDataLoader {
            cache: self,
            docs,
            resolve_abs,
        }
    }

    /// Forgets everything (the project changed).
    pub fn clear(&self) {
        self.entries.lock().expect("data cache").clear();
    }
}

/// A [`DataLoader`] over open documents and files, cached by [`DataCache`].
pub struct CachedDataLoader<'a> {
    cache: &'a DataCache,
    docs: &'a Documents,
    resolve_abs: &'a dyn Fn(&str) -> Option<PathBuf>,
}

impl CachedDataLoader<'_> {
    /// The stamp of `asset` now.
    pub fn stamp(&self, asset: &str) -> Stamp {
        stamp_of(self.docs, self.resolve_abs, asset)
    }

    /// Whether every asset in `stamps` is as it was when they were taken.
    pub fn fresh(&self, stamps: &[(String, Stamp)]) -> bool {
        stamps.iter().all(|(p, s)| &self.stamp(p) == s)
    }

    /// The stamps of `deps` now.
    pub fn stamps(&self, deps: &[String]) -> Vec<(String, Stamp)> {
        deps.iter().map(|p| (p.clone(), self.stamp(p))).collect()
    }
}

impl DataLoader for CachedDataLoader<'_> {
    fn load(&self, path: &str) -> std::result::Result<Arc<DataAsset>, String> {
        let stamp = self.stamp(path);
        {
            let map = self.cache.entries.lock().expect("data cache");
            if let Some((s, r)) = map.get(path)
                && *s == stamp
            {
                return r.clone();
            }
        }
        let abs =
            (self.resolve_abs)(path).ok_or_else(|| format!("{path} is not in the project"))?;
        let text = match self.docs.rel_of(&abs).ok().and_then(|r| self.docs.get(&r)) {
            Some(d) => d.text().to_string(),
            None => std::fs::read_to_string(&abs).map_err(|e| e.to_string())?,
        };
        let r = data::read(&text).map(Arc::new).map_err(|e| e.to_string());
        self.cache
            .entries
            .lock()
            .expect("data cache")
            .insert(path.to_string(), (stamp, r.clone()));
        r
    }
}

/// A [`DataLoader`] over the project's files (`prism check`, a game, a tool with no open documents).
pub struct FsDataLoader<'a> {
    /// The project that says where an asset path is.
    pub project: &'a crate::project::Project,
}

impl DataLoader for FsDataLoader<'_> {
    fn load(&self, path: &str) -> std::result::Result<Arc<DataAsset>, String> {
        let abs = self
            .project
            .resolve_asset(path)
            .ok_or_else(|| format!("{path} is not in the project"))?;
        let text = std::fs::read_to_string(&abs).map_err(|e| e.to_string())?;
        data::read(&text).map(Arc::new).map_err(|e| e.to_string())
    }
}

// ---- problems --------------------------------------------------------------------------------

fn key_line(doc: Option<&RonDoc>, key: &str) -> Option<usize> {
    doc?.line_at(&[Seg::key(key)])
}

/// The deepest part of `path` (struct fields from `values`) the text has, as a line.
fn values_line(doc: Option<&RonDoc>, path: &[String]) -> Option<usize> {
    let d = doc?;
    let mut segs = vec![Seg::key("values")];
    let mut best = d.line_at(&segs);
    for f in path {
        segs.push(Seg::key(f.as_str()));
        match d.line_at(&segs) {
            Some(l) => best = Some(l),
            None => break,
        }
    }
    best
}

fn sev(s: Severity) -> CheckSeverity {
    match s {
        Severity::Info => CheckSeverity::Info,
        Severity::Warning => CheckSeverity::Warning,
        Severity::Error => CheckSeverity::Error,
    }
}

/// What the schema says about the values of `ty`: `None` when the type is not known (nothing can be
/// said, and that is not a problem of the file: the game defines the type).
pub type SchemaCheck<'a> = &'a dyn Fn(&str, &Value) -> Option<Vec<Issue>>;

/// The problems of the data asset `asset` (an asset path) whose file is shown as `file`, from its
/// text: it does not read, its chain (a parent that is gone, a loop, a type that differs), and, when
/// a `schema` is given, its values against the type. `unresolved` are the asset paths the file
/// names that do not exist, with their line (the dependency index knows them).
pub fn problems_of(
    asset: &str,
    file: &str,
    text: &str,
    loader: &dyn DataLoader,
    schema: Option<SchemaCheck<'_>>,
    unresolved: &[(String, usize)],
) -> Vec<Problem> {
    let at = |p: Problem, line: Option<usize>| p.at(file, line, None);
    let asset_data = match data::read(text) {
        Ok(a) => a,
        Err(e) => {
            let line = match &e {
                DataError::Syntax(pe) => Some(pe.line),
                DataError::Shape(_) => None,
            };
            return vec![at(
                Problem::new(CheckSeverity::Error, "data/invalid", e.to_string()),
                line,
            )];
        }
    };
    let doc = RonDoc::parse(text).ok();
    let doc = doc.as_ref();
    let mut out = Vec::new();
    let resolved = data::resolve(&asset_data, asset, loader);
    for p in &resolved.problems {
        let (code, severity, line) = match p {
            DataProblem::NoType => ("data/no-type", CheckSeverity::Error, None),
            DataProblem::ParentMissing { in_file: None, .. } => (
                "data/parent-missing",
                CheckSeverity::Error,
                key_line(doc, "parent"),
            ),
            DataProblem::Cycle { .. } => {
                ("data/cycle", CheckSeverity::Error, key_line(doc, "parent"))
            }
            DataProblem::TypeMismatch { file: None, .. } => (
                "data/type-mismatch",
                CheckSeverity::Error,
                key_line(doc, "type"),
            ),
            DataProblem::UnknownField {
                file: None, field, ..
            } => (
                "data/unknown-file-field",
                CheckSeverity::Warning,
                key_line(doc, field),
            ),
            // what an ancestor does wrong is that file's own problem
            _ => continue,
        };
        out.push(at(Problem::new(severity, code, p.to_string()), line));
    }
    // The parent is reported as a missing parent: do not report it twice as a dangling reference.
    for (target, line) in unresolved {
        if asset_data.parent.as_deref() == Some(target.as_str()) {
            continue;
        }
        out.push(at(
            Problem::new(
                CheckSeverity::Error,
                "data/dangling-asset",
                format!("`{target}` does not exist"),
            ),
            Some(*line),
        ));
    }
    if let (Some(schema), Some(ty)) = (schema, resolved.ty.as_deref())
        && let Some(issues) = schema(ty, &asset_data.values)
    {
        for i in issues {
            out.push(at(
                Problem::new(sev(i.severity), i.code, i.message),
                values_line(doc, &i.path),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_scene::data::MemDataLoader;

    fn doc_of(text: &str) -> (tempfile::TempDir, Documents, String) {
        let (g, project) = crate::project::tests::temp_project();
        let abs = project.root().join("assets/data/w.data.ron");
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(&abs, text).unwrap();
        let mut docs = Documents::new(
            project.root(),
            Arc::new(crate::kind::KindRegistry::builtin()),
        );
        let key = docs.open(&abs).unwrap();
        (g, docs, key)
    }

    fn p(s: &str) -> Vec<String> {
        s.split('.').map(str::to_string).collect()
    }

    const FILE: &str = "// a weapon\n(\n    version: 1,\n    type: \"WeaponStats\", // the type\n    values: (\n        damage: 10.0, // hit points\n        drop: ( chance: 0.1, count: 2 ),\n    ),\n)\n";

    #[test]
    fn a_field_is_one_line_and_a_revert_takes_the_line_and_the_empty_struct_away() {
        let (_g, mut docs, key) = doc_of(FILE);
        let d = docs.get_mut(&key).unwrap();
        set_field(d, &p("damage"), &Value::Float(14.0), None).unwrap();
        assert_eq!(
            d.text(),
            FILE.replace("damage: 10.0", "damage: 14.0"),
            "one line changed, the comment stays"
        );
        // a field the file does not mention is added
        set_field(d, &p("cooldown"), &Value::Float(0.8), None).unwrap();
        assert!(d.text().contains("cooldown: 0.8"), "{}", d.text());
        // reverting the only field of `drop` takes `drop` with it, one step
        assert_eq!(revert(d, &p("drop.chance")).unwrap(), 1);
        assert!(d.text().contains("count: 2"));
        assert_eq!(revert(d, &p("drop.count")).unwrap(), 1);
        assert!(!d.text().contains("drop"), "{}", d.text());
        assert_eq!(revert(d, &p("nothing")).unwrap(), 0);
        // undo of the last revert brings `drop` back with its count
        assert!(d.undo());
        assert!(d.text().contains("count: 2"));
        assert!(read(d).is_ok());
    }

    #[test]
    fn a_nested_field_the_file_lacks_is_added_with_its_struct_and_revert_all_empties_values() {
        let (_g, mut docs, key) = doc_of("(type: \"W\", values: ())\n");
        let d = docs.get_mut(&key).unwrap();
        set_field(d, &p("drop.chance"), &Value::Float(0.3), None).unwrap();
        let a = read(d).unwrap();
        assert_eq!(a.values.to_ron(), "(drop: (chance: 0.3))");
        assert_eq!(revert_all(d).unwrap(), 1);
        assert_eq!(read(d).unwrap().values, Value::Unit);
        assert_eq!(revert_all(d).unwrap(), 0);
        // a file that has no `values:` at all gets one
        let (_g2, mut docs2, key2) = doc_of("(type: \"W\")\n");
        let d2 = docs2.get_mut(&key2).unwrap();
        set_field(d2, &p("a.b"), &Value::Int(1), None).unwrap();
        assert_eq!(read(d2).unwrap().values.to_ron(), "(a: (b: 1))");
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        let (_g, mut docs, key) = doc_of(FILE);
        let d = docs.get_mut(&key).unwrap();
        for (x, last) in [(11.0, false), (12.0, false), (13.0, true)] {
            set_field(d, &p("damage"), &Value::Float(x), Some(last)).unwrap();
        }
        assert!(d.text().contains("damage: 13.0"));
        assert!(d.undo());
        assert_eq!(d.text(), FILE, "one step takes the whole drag back");
    }

    #[test]
    fn the_parent_is_set_removed_and_a_loop_refused() {
        let (_g, mut docs, key) = doc_of(FILE);
        let mut l = MemDataLoader::new();
        l.add("data/base.data.ron", "(type: \"WeaponStats\")");
        let own = "data/w.data.ron";
        let d = docs.get_mut(&key).unwrap();
        set_parent(d, own, Some("data/base.data.ron"), &l).unwrap();
        assert_eq!(
            read(d).unwrap().parent.as_deref(),
            Some("data/base.data.ron")
        );
        set_parent(d, own, Some("data/other.data.ron"), &l).unwrap();
        assert_eq!(
            read(d).unwrap().parent.as_deref(),
            Some("data/other.data.ron")
        );
        set_parent(d, own, None, &l).unwrap();
        assert_eq!(read(d).unwrap().parent, None);
        // a loop: base inherits from w, so w cannot inherit from base
        let mut l2 = MemDataLoader::new();
        l2.add(
            "data/base.data.ron",
            "(type: \"W\", parent: \"data/w.data.ron\")",
        );
        let err = set_parent(d, own, Some("data/base.data.ron"), &l2);
        assert!(matches!(err, Err(DataOpError::Refused(_))), "{err:?}");
    }

    #[test]
    fn problems_have_a_code_a_file_and_a_line() {
        let text = "(\n    type: \"W\",\n    parent: \"data/gone.data.ron\",\n    wat: 1,\n    values: (\n        a: 1,\n        bad: 2,\n    ),\n)\n";
        let l = MemDataLoader::new();
        let schema = |ty: &str, _v: &Value| {
            assert_eq!(ty, "W");
            Some(vec![Issue {
                path: vec!["bad".into()],
                code: "data/unknown-field",
                severity: Severity::Error,
                message: "`bad` is not a field".into(),
            }])
        };
        let got = problems_of(
            "data/x.data.ron",
            "assets/data/x.data.ron",
            text,
            &l,
            Some(&schema),
            &[("textures/gone.png".into(), 6)],
        );
        let find = |c: &str| {
            got.iter()
                .find(|p| p.code == c)
                .unwrap_or_else(|| panic!("{c}: {got:?}"))
        };
        assert_eq!(find("data/parent-missing").line, Some(3));
        assert_eq!(find("data/unknown-file-field").line, Some(4));
        assert_eq!(find("data/unknown-field").line, Some(7));
        assert_eq!(find("data/dangling-asset").line, Some(6));
        assert!(
            got.iter()
                .all(|p| p.file.as_deref() == Some("assets/data/x.data.ron"))
        );
        // a file that does not read is one problem with the parser's line
        let bad = problems_of("a", "f", "(values: (", &l, None, &[]);
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].code, "data/invalid");
    }
}
