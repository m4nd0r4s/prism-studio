//! Data assets in the Studio (S9): what the document view of a `.data.ron` shows ([`DataView`]),
//! what its controls ask for ([`DataCmd`]), and the problems of every data asset.
//!
//! A data asset is a sparse patch over a Rust type; `parent:` is the same patch algebra as an
//! instance's `overrides:` (`prism_scene::data`, `prism_scene::resolve`), so the view reuses
//! Details' field rows with the chain's layers: a field is *Overridden* (this file sets it),
//! *Inherited* (an ancestor does) or *Default* (the type's own). Every edit is one line of the
//! document and one undo step (`prism_studio_core::data`).
//!
//! The schema is the **Studio's own type registry**: a type the game defines is not in it, and the
//! asset then shows its values by what they are (numbers, text, switches, RON) with the same tags.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy::reflect::TypeRegistry;
use prism_scene::Value;
use prism_scene::data::{self, DataLoader, Issue, Resolved};
use prism_scene::reflect::{default_value, find_type};
use prism_scene::schema::{FieldTy, Ty, component};
use prism_scene::validate;
use prism_studio_core::check::{Problem, Severity as CheckSeverity};
use prism_studio_core::data as core_data;
use prism_studio_core::kind::kinds;
use prism_studio_core::library::{Use, UsedBy};

use crate::commands::{Effect, toast_err, toast_ok};
use crate::details_ui::CompView;
use crate::model::Studio;

/// Something a control of a data asset's view asks for. It acts on the active document.
#[derive(Clone, Debug, PartialEq)]
pub enum DataCmd {
    /// Set a field (the struct fields from `values` down). `gesture`: `Some(is_final)` while a
    /// control is dragged, so the whole drag is one undo step.
    SetField {
        /// The field.
        path: Vec<String>,
        /// Its value.
        value: Value,
        /// Part of a drag.
        gesture: Option<bool>,
    },
    /// Take a field back to what the parent (or the type) says: its line goes.
    Revert(Vec<String>),
    /// Take every field back (`values: ()`).
    RevertAll,
    /// Inherit from this asset (`None`: from nothing).
    SetParent(Option<String>),
}

/// What the Studio keeps for data assets.
#[derive(Default)]
pub struct DataState {
    /// Parsed assets, kept until the document or the file changes.
    pub cache: core_data::DataCache,
}

/// What the problems of the data assets were computed from: the project, the library and every open
/// data document's revision. The problems are computed again when it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemsKey {
    /// The project's root.
    pub root: std::path::PathBuf,
    /// The project's asset revision.
    pub assets: u64,
    /// `(document, revision)` of the open data documents.
    pub docs: Vec<(String, u64)>,
}

/// Everything the view of a data asset draws, read once (the builder has no `World`).
pub struct DataView {
    /// The document (project-relative).
    pub rel: String,
    /// The asset path.
    pub asset: String,
    /// The file does not read: why. Nothing else is known then.
    pub invalid: Option<String>,
    /// The type, from this asset or the base-most ancestor that says one.
    pub ty: Option<String>,
    /// The Studio's registry knows the type.
    pub known: bool,
    /// The parent as the file names it.
    pub parent: Option<String>,
    /// The ancestors, base-most first.
    pub chain: Vec<String>,
    /// The fields, as one component section.
    pub comp: Option<CompView>,
    /// How many fields this file sets.
    pub sets: usize,
    /// What is wrong, with the line.
    pub problems: Vec<Problem>,
    /// The assets that inherit from this one.
    pub children: Vec<String>,
    /// Other assets that use this one.
    pub used_by: Vec<UsedBy>,
    /// What this asset uses (but its parent).
    pub uses: Vec<Use>,
    /// The document refuses edits.
    pub read_only: bool,
}

/// Where in the project a document is, as an asset path.
pub fn asset_of(studio: &Studio, rel: &str) -> Option<String> {
    let s = studio.session()?;
    s.project()
        .asset_path_of(&s.project().root().join(rel))
        .map(|(_, p)| p)
}

fn short_of(ty: &str) -> String {
    ty.rsplit("::").next().unwrap_or(ty).to_string()
}

/// The schema of a type the registry does not know, from the values the chain sets.
pub(crate) fn infer(v: &Value) -> Ty {
    match v {
        Value::Bool(_) => Ty::Bool,
        Value::Int(_) => Ty::Int { signed: true },
        Value::Float(_) => Ty::Float,
        Value::Str(_) => Ty::Str,
        Value::Struct(_, fields) => Ty::Struct {
            path: String::new(),
            fields: fields
                .iter()
                .map(|(k, v)| FieldTy {
                    name: k.clone(),
                    ty: infer(v),
                    docs: None,
                    range: None,
                })
                .collect(),
        },
        _ => Ty::Opaque {
            path: String::new(),
        },
    }
}

/// What the registry says about the values of a type (`None`: it does not know the type).
fn schema_check(registry: &TypeRegistry) -> impl Fn(&str, &Value) -> Option<Vec<Issue>> + '_ {
    move |ty, values| {
        let (_, schema) = component(registry, ty).ok()?;
        Some(validate::check(&schema, values))
    }
}

impl Studio {
    /// The active document, if it is a data asset: `(rel, asset path)`.
    pub fn active_data(&self) -> Option<(String, String)> {
        let doc = self.session()?.docs().active_doc()?;
        if !core_data::is_data(doc) {
            return None;
        }
        let rel = doc.rel().to_string();
        let asset = asset_of(self, &rel)?;
        Some((rel, asset))
    }

    /// What the active data asset's own file says at `path` (for an edit inside an enum).
    pub fn data_value(&self, path: &[String]) -> Option<Value> {
        let doc = self.session()?.docs().active_doc()?;
        let a = core_data::read(doc).ok()?;
        a.values.at(path).cloned()
    }

    /// Reads what the view of the active data asset needs.
    pub fn data_view(&self, registry: &TypeRegistry) -> Option<DataView> {
        let (rel, asset) = self.active_data()?;
        let s = self.session()?;
        let doc = s.docs().get(&rel)?;
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.data.cache.loader(s.docs(), &abs);
        let (used_by, uses) = s
            .with_library(|l| (l.used_by(&asset), l.uses(&asset)))
            .unwrap_or_default();
        let unresolved: Vec<(String, usize)> = uses
            .iter()
            .filter(|u| !u.resolved)
            .map(|u| (u.target.clone(), u.line))
            .collect();
        let schema = schema_check(registry);
        let problems = core_data::problems_of(
            &asset,
            doc.rel(),
            doc.text(),
            &loader,
            Some(&schema),
            &unresolved,
        );
        let mut view = DataView {
            rel: rel.clone(),
            asset: asset.clone(),
            invalid: None,
            ty: None,
            known: false,
            parent: None,
            chain: Vec::new(),
            comp: None,
            sets: 0,
            problems,
            children: Vec::new(),
            used_by: Vec::new(),
            uses: Vec::new(),
            read_only: doc.read_only().is_some(),
        };
        let own = match core_data::read(doc) {
            Ok(a) => a,
            Err(e) => {
                view.invalid = Some(e.to_string());
                return Some(view);
            }
        };
        let resolved: Resolved = data::resolve(&own, &asset, &loader);
        // Who inherits from this asset, and who else uses it.
        for u in used_by {
            let is_data = s
                .with_library(|l| l.get(&u.path).map(|f| f.kind == kinds::DATA))
                .flatten()
                .unwrap_or(false);
            let child = is_data
                && loader
                    .load(&u.path)
                    .is_ok_and(|a| a.parent.as_deref() == Some(asset.as_str()));
            if child {
                view.children.push(u.path);
            } else {
                view.used_by.push(u);
            }
        }
        view.uses = uses
            .into_iter()
            .filter(|u| own.parent.as_deref() != Some(u.target.as_str()))
            .collect();
        view.sets = own.sets().len();
        view.parent = own.parent.clone();
        view.chain = resolved.chain.clone();
        view.ty = resolved.ty.clone();
        let (ty, short, docs, default, known) = match resolved.ty.as_deref() {
            Some(t) => match component(registry, t) {
                Ok((info, ty)) => (
                    ty,
                    info.short,
                    info.docs,
                    find_type(registry, t).ok().and_then(default_value),
                    true,
                ),
                Err(_) => (infer(&resolved.value), short_of(t), None, None, false),
            },
            None => (
                infer(&resolved.value),
                "Values".to_string(),
                None,
                None,
                false,
            ),
        };
        view.known = known;
        view.comp = Some(CompView {
            key: resolved.ty.clone().unwrap_or_default(),
            short,
            docs,
            ty: Ok(ty),
            value: match &resolved.value {
                Value::Unit => Value::Struct(None, Vec::new()),
                v => v.clone(),
            },
            default,
            adapter: false,
            layers: resolved.layers.clone(),
            instance: true,
            material: None,
            others: Vec::new(),
            script: None,
        });
        Some(view)
    }

    /// Runs a command of a data asset's view on the active document.
    pub fn run_data(&mut self, cmd: DataCmd, fx: &mut Vec<Effect>) {
        let Some((rel, own)) = self.active_data() else {
            return;
        };
        let Some(s) = &mut self.session else { return };
        // A parent that would make a loop is refused before anything is written.
        if let DataCmd::SetParent(Some(p)) = &cmd {
            let abs = |a: &str| s.project().resolve_asset(a);
            let loader = self.data.cache.loader(s.docs(), &abs);
            if data::would_cycle(&own, p, &loader) {
                fx.push(toast_err(
                    "Could not set the parent",
                    format!("{p} inherits from this asset, so this one cannot inherit from it"),
                ));
                return;
            }
        }
        let Some(doc) = s.docs_mut().get_mut(&rel) else {
            return;
        };
        let mut rebuild = true;
        let result: Result<Option<String>, core_data::DataOpError> = match cmd {
            DataCmd::SetField {
                path,
                value,
                gesture,
            } => {
                // Mid-drag the control keeps showing what is typed: the view is not built again.
                rebuild = gesture != Some(false);
                core_data::set_field(doc, &path, &value, gesture).map(|_| None)
            }
            DataCmd::Revert(path) => core_data::revert(doc, &path).map(|_| None),
            DataCmd::RevertAll => core_data::revert_all(doc).map(|n| {
                (n > 0).then(|| {
                    format!(
                        "{n} value{} back to what the parent says",
                        if n == 1 { "" } else { "s" }
                    )
                })
            }),
            // The loop was checked above, with the open documents.
            DataCmd::SetParent(p) => {
                core_data::set_parent(doc, &own, p.as_deref(), &data::MemDataLoader::new())
                    .map(|_| None)
            }
        };
        match result {
            Ok(msg) => {
                if let Some(m) = msg {
                    fx.push(toast_ok("Reverted", m));
                }
                self.revs.bar += 1;
                if rebuild {
                    self.revs.doc += 1;
                }
            }
            Err(e) => fx.push(toast_err("Could not change the data asset", e.to_string())),
        }
    }

    /// The data assets the active one can inherit from: of the same type, and not itself.
    pub fn parent_candidates(&self) -> Vec<String> {
        let Some((rel, own)) = self.active_data() else {
            return Vec::new();
        };
        let Some(s) = self.session() else {
            return Vec::new();
        };
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.data.cache.loader(s.docs(), &abs);
        let mine = s
            .docs()
            .get(&rel)
            .and_then(|d| core_data::read(d).ok())
            .and_then(|a| data::resolve(&a, &own, &loader).ty);
        let all: Vec<String> = s
            .with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(p, f)| f.kind == kinds::DATA && **p != own)
                    .map(|(p, _)| p.clone())
                    .collect()
            })
            .unwrap_or_default();
        all.into_iter()
            .filter(|p| {
                loader
                    .load(p)
                    .ok()
                    .is_some_and(|a| mine.is_none() || data::resolve(&a, p, &loader).ty == mine)
            })
            .collect()
    }

    /// The type a new child of the data asset `parent` has (its resolved type).
    pub fn data_type_of(&self, parent: &str) -> Option<String> {
        let s = self.session()?;
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.data.cache.loader(s.docs(), &abs);
        let a = loader.load(parent).ok()?;
        data::resolve(&a, parent, &loader).ty
    }

    // ---- problems ----

    /// What the problems of the data assets depend on now.
    pub fn problems_key(&self) -> Option<ProblemsKey> {
        let s = self.session()?;
        let mut docs: Vec<(String, u64)> = s
            .docs()
            .iter()
            .filter(|d| core_data::is_data(d))
            .map(|d| (d.rel().to_string(), d.revision()))
            .collect();
        docs.sort();
        Some(ProblemsKey {
            root: s.project().root().to_path_buf(),
            assets: s.assets_revision(),
            docs,
        })
    }

    /// The problems of every data asset of the project: its file, its chain and, where the
    /// registry knows the type, its values.
    pub fn compute_data_problems(&self, registry: &TypeRegistry) -> Vec<Problem> {
        let Some(s) = self.session() else {
            return Vec::new();
        };
        let list: Vec<(String, Vec<(String, usize)>)> = s
            .with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(_, f)| f.kind == kinds::DATA)
                    .map(|(p, _)| {
                        let unresolved = l
                            .uses(p)
                            .into_iter()
                            .filter(|u| !u.resolved)
                            .map(|u| (u.target, u.line))
                            .collect();
                        (p.clone(), unresolved)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let abs = |a: &str| s.project().resolve_asset(a);
        let loader = self.data.cache.loader(s.docs(), &abs);
        let schema = schema_check(registry);
        let mut out = Vec::new();
        for (asset, unresolved) in list {
            let Some(path) = abs(&asset) else { continue };
            // The open document's text (saved or not), else the file's.
            let open = s
                .docs()
                .rel_of(&path)
                .ok()
                .and_then(|r| s.docs().get(&r).map(|d| d.text().to_string()));
            let Some(text) = open.or_else(|| std::fs::read_to_string(&path).ok()) else {
                continue;
            };
            let file = path
                .strip_prefix(s.project().root())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| asset.clone());
            out.extend(core_data::problems_of(
                &asset,
                &file,
                &text,
                &loader,
                Some(&schema),
                &unresolved,
            ));
        }
        out
    }
}

/// Puts the errors among the problems of the data assets into Prism's Problems page (`ErrorLog`).
/// The log can only be added to or cleared, so what is not ours is kept and put back (a Prism ask:
/// remove by owner). Warnings stay in the document view: the page shows every entry as an error.
pub fn sync_problems(
    studio: Res<Studio>,
    registry: Res<AppTypeRegistry>,
    log: Option<ResMut<bevy_prism::inspector_core::ErrorLog>>,
    frame: Option<Res<bevy::diagnostic::FrameCount>>,
    mut last: Local<Vec<Problem>>,
    mut key: Local<Option<ProblemsKey>>,
) {
    if !studio.is_changed() {
        return;
    }
    let now = studio.problems_key();
    if now == *key {
        return;
    }
    let found = match &now {
        Some(_) => studio.compute_data_problems(&registry.read()),
        None => Vec::new(),
    };
    *key = now;
    let errors: Vec<Problem> = found
        .into_iter()
        .filter(|p| p.severity == CheckSeverity::Error)
        .collect();
    if *last == errors {
        return;
    }
    last.clone_from(&errors);
    let Some(mut log) = log else { return };
    use bevy_prism::inspector_core::{ErrorEntry, ErrorSource};
    let frame = frame.map_or(0, |f| f.0);
    let ours = |e: &ErrorEntry| e.source == ErrorSource::Asset && e.owner.starts_with("data ");
    let keep: Vec<ErrorEntry> = log.entries().iter().filter(|e| !ours(e)).cloned().collect();
    log.clear();
    for e in keep {
        log.push(e);
    }
    let mut seen: HashSet<(Option<String>, Option<usize>, String)> = HashSet::new();
    for p in errors {
        if !seen.insert((p.file.clone(), p.line, p.message.clone())) {
            continue;
        }
        let file = p.file.clone().unwrap_or_default();
        log.push(ErrorEntry {
            source: ErrorSource::Asset,
            owner: format!("data {}", file.rsplit('/').next().unwrap_or(&file)),
            message: p.message.clone(),
            detail: format!("{}\n{}", p.code, p.message),
            file: p.file.clone(),
            line: p.line.map(|l| l as u32),
            column: p.column.map(|c| c as u32),
            count: 1,
            first_frame: frame,
            last_frame: frame,
            quarantined: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::StudioCommand;
    use crate::model::ViewMode;
    use prism_scene::resolve::{Source, source_of};
    use prism_studio_core::Waker;
    use std::fs;

    /// A type with a range, as the game would register it.
    #[derive(Reflect, Default)]
    #[reflect(Default)]
    #[allow(dead_code)]
    struct Gun {
        /// Hit points.
        #[reflect(@std::ops::RangeInclusive::<f32>::new(0.0, 100.0))]
        damage: f32,
        rate: f32,
    }

    const BASE: &str =
        "(\n    version: 1,\n    type: \"Gun\",\n    values: ( damage: 10.0, rate: 2.0 ),\n)\n";
    const CHILD: &str =
        "(\n    version: 1,\n    parent: \"data/base.data.ron\",\n    values: ( rate: 3.0 ),\n)\n";

    fn registry() -> TypeRegistry {
        let mut r = TypeRegistry::default();
        r.register::<Gun>();
        r
    }

    fn rig() -> (tempfile::TempDir, Studio) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("assets/data")).unwrap();
        fs::write(
            root.join("Prism.toml"),
            "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("assets/data/base.data.ron"), BASE).unwrap();
        fs::write(root.join("assets/data/child.data.ron"), CHILD).unwrap();
        let mut s = Studio::new(Some(dir.path().join("config")), Waker::new(|| {}));
        let mut fx = Vec::new();
        s.run(StudioCommand::OpenProject(root), &mut fx);
        let t = std::time::Instant::now();
        while s.opening.is_some() {
            assert!(t.elapsed().as_secs() < 30);
            s.poll(&mut fx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // the library loads in the background
        while s
            .session()
            .is_some_and(|x| x.with_library(|_| ()).is_none())
        {
            assert!(t.elapsed().as_secs() < 30);
            s.poll(&mut fx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/data/child.data.ron".into(),
                line: None,
            },
            &mut fx,
        );
        (dir, s)
    }

    fn go(s: &mut Studio, c: DataCmd) -> Vec<Effect> {
        let mut fx = Vec::new();
        s.run(StudioCommand::Data(c), &mut fx);
        fx
    }

    fn text(s: &Studio) -> String {
        s.session()
            .unwrap()
            .docs()
            .active_doc()
            .unwrap()
            .text()
            .to_string()
    }

    fn p(s: &str) -> Vec<String> {
        s.split('.').map(str::to_string).collect()
    }

    #[test]
    fn a_data_asset_opens_in_its_view_with_the_chain_read_and_each_field_tagged() {
        let (_d, s) = rig();
        assert_eq!(s.view.mode, ViewMode::Data);
        let v = s.data_view(&registry()).expect("a data view");
        assert_eq!(v.asset, "data/child.data.ron");
        assert_eq!(v.ty.as_deref(), Some("Gun"));
        assert!(v.known, "the registry has the type");
        assert_eq!(v.parent.as_deref(), Some("data/base.data.ron"));
        assert_eq!(v.sets, 1);
        let layers = v.comp.as_ref().unwrap().layers.clone();
        assert_eq!(source_of(&layers, &p("rate")), Source::Overridden);
        assert_eq!(
            source_of(&layers, &p("damage")),
            Source::Inherited("data/base.data.ron".into())
        );
        assert!(v.problems.is_empty(), "{:?}", v.problems);
        // the type is not in this registry: the values are read as written
        let u = s.data_view(&TypeRegistry::default()).unwrap();
        assert!(!u.known && u.ty.as_deref() == Some("Gun"));
    }

    #[test]
    fn edits_are_one_line_and_an_equal_value_reverts_and_a_loop_is_refused() {
        let (_d, mut s) = rig();
        let before = text(&s);
        go(
            &mut s,
            DataCmd::SetField {
                path: p("damage"),
                value: Value::Float(20.0),
                gesture: None,
            },
        );
        assert!(text(&s).contains("damage: 20.0"));
        assert_eq!(
            s.data_view(&registry()).unwrap().sets,
            2,
            "the child sets both now"
        );
        go(&mut s, DataCmd::Revert(p("damage")));
        assert_eq!(text(&s), before, "a revert takes the line away");
        // a drag is one step
        for (x, last) in [(1.0, false), (2.0, false), (3.0, true)] {
            go(
                &mut s,
                DataCmd::SetField {
                    path: p("damage"),
                    value: Value::Float(x),
                    gesture: Some(last),
                },
            );
        }
        let mut fx = Vec::new();
        s.run(StudioCommand::Undo, &mut fx);
        assert_eq!(text(&s), before, "one undo takes the whole drag");
        // the base cannot inherit from its child
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/data/base.data.ron".into(),
                line: None,
            },
            &mut fx,
        );
        let fx = go(
            &mut s,
            DataCmd::SetParent(Some("data/child.data.ron".into())),
        );
        assert_eq!(text(&s), BASE, "refused: nothing written");
        assert!(
            fx.iter().any(|e| matches!(e, Effect::Toast(_))),
            "and the refusal is said"
        );
        // the base's candidates for a parent: nothing of its own type but its child, which is refused
        // above; the child's: the base
        s.run(
            StudioCommand::ActivateDocument("assets/data/child.data.ron".into()),
            &mut Vec::new(),
        );
        assert_eq!(s.parent_candidates(), ["data/base.data.ron"]);
    }

    #[test]
    fn where_used_and_the_problems_of_the_project() {
        let (_d, mut s) = rig();
        s.run(
            StudioCommand::OpenDocument {
                rel: "assets/data/base.data.ron".into(),
                line: None,
            },
            &mut Vec::new(),
        );
        let v = s.data_view(&registry()).unwrap();
        assert_eq!(v.children, ["data/child.data.ron"]);
        assert!(v.used_by.is_empty());
        // a value out of its range is a warning with its line; a wrong shape an error
        go(
            &mut s,
            DataCmd::SetField {
                path: p("damage"),
                value: Value::Float(500.0),
                gesture: None,
            },
        );
        let all = s.compute_data_problems(&registry());
        let range = all.iter().find(|x| x.code == "data/out-of-range").unwrap();
        assert_eq!(range.severity, CheckSeverity::Warning);
        assert_eq!(range.line, Some(4));
        go(
            &mut s,
            DataCmd::SetField {
                path: p("rate"),
                value: Value::Str("fast".into()),
                gesture: None,
            },
        );
        let all = s.compute_data_problems(&registry());
        assert!(
            all.iter()
                .any(|x| x.code == "data/wrong-type" && x.severity == CheckSeverity::Error)
        );
        // the key changes with the document, so the problems are computed again
        let k1 = s.problems_key();
        go(&mut s, DataCmd::Revert(p("rate")));
        assert_ne!(k1, s.problems_key());
    }
}
