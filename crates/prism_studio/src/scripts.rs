//! Gobo scripts in the Studio (S11): what the analysis says, kept where the UI reads it.
//!
//! * [`ScriptRuntime`] (a non-send resource) is the main thread's end of the analysis, which runs
//!   **on its own thread** (`prism_studio_core::script_service`): [`sync`] sends it the text of
//!   the open script documents and asks for an analysis once the typing paused, and applies the
//!   answers that arrive and are still current. Nothing the main thread does waits for Gobo;
//! * [`ScriptsView`] (in [`Studio`]) is the plain data the UI draws: the diagnostics and tokens of
//!   every script, the type table of the project;
//! * the **type table becomes Details**: [`behaviour_ty`] turns a behaviour's exports into the
//!   same [`Ty`] a reflected component has, so Details, the Add picker, multi-edit, reset and
//!   undo treat a script behaviour like any other component.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use prism_scene::schema::{FieldTy, Ty, VariantShape, VariantTy};
use prism_scene::value::Value;
use prism_studio_core::editor::Lang;
use prism_studio_core::script::{
    Behaviour, FieldDesc, ScriptReport, ScriptTable, Sev, TypeRef, Value as GValue,
};
use prism_studio_core::script_lsp::{Action, CompletionItem, FileEdits, Place, Signature, Symbol};
use prism_studio_core::script_service::{
    ACTIONS, ANALYSE, COMPLETE, DEFINITION, HOVER, REFERENCES, RENAME, SIGNATURE, SYMBOLS,
    ScriptAnswer, ScriptCommand, ScriptQuery, ScriptService, WESL,
};
use prism_studio_core::worker::Worker;

use crate::model::Studio;

/// How often the script directory is looked at for changes made outside the Studio.
const POLL: Duration = Duration::from_millis(500);

/// What the analysis of the project's scripts says, for the UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptsView {
    /// The script root, absolute (`None`: the project has no scripts directory).
    pub root: Option<PathBuf>,
    /// The type table of the project: its behaviours with their exports.
    pub table: ScriptTable,
    /// The latest analysis of each script, by project-relative path (`scripts/ship.gobo`).
    pub reports: BTreeMap<String, ScriptReport>,
    /// The revision of the open document each report was made from (0: the file on disk).
    pub revs: BTreeMap<String, u64>,
    /// Bumped when anything above changed.
    pub rev: u64,
}

impl ScriptsView {
    /// The analysis of the script `rel`.
    pub fn report(&self, rel: &str) -> Option<&ScriptReport> {
        self.reports.get(rel)
    }

    /// `(errors, warnings)` over every script.
    pub fn counts(&self) -> (usize, usize) {
        let mut e = 0;
        let mut w = 0;
        for r in self.reports.values() {
            for d in &r.diagnostics {
                match d.severity {
                    Sev::Error => e += 1,
                    Sev::Warning => w += 1,
                }
            }
        }
        (e, w)
    }

    /// The behaviour a scene's component key names.
    pub fn behaviour(&self, key: &str) -> Option<&Behaviour> {
        self.table.behaviour(key)
    }
}

/// The latest answers to the editor's language queries (I4). The code editor reads what it asked
/// for and takes it (`Option::take`); a new answer replaces an older one of its kind.
#[derive(Default)]
pub struct Answers {
    /// Completion: the file and offset asked, and the items.
    pub completion: Option<(PathBuf, usize, Vec<CompletionItem>)>,
    /// Signature help (`Some(None)`: asked, nothing to show).
    pub signature: Option<Option<Signature>>,
    /// References of the name asked about.
    pub references: Option<Vec<Place>>,
    /// Whether a rename is possible: range, name, or why not.
    pub prepare: Option<Result<(usize, usize, String), String>>,
    /// The edits of a rename, or why not.
    pub rename: Option<Result<Vec<FileEdits>, String>>,
    /// An outline.
    pub symbols: Option<(PathBuf, Vec<Symbol>)>,
    /// Quick fixes.
    pub actions: Option<Vec<Action>>,
    /// Bumped by every answer (a check waits on it).
    pub count: u64,
}

/// The analysis of the scripts, kept off the main thread (I3b): [`ScriptHost`] lives on a worker
/// thread ([`ScriptService`]) and this is the main thread's end of the channel. Not `Send`/`Sync`
/// (the channel's receiver), so a non-send resource.
///
/// The main thread only *sends*: the new text of a script document (a path and a string, per
/// edit), a request to analyse (once the typing has paused), a request for a definition or a
/// hover. What comes back is applied the frame it arrives, and dropped when the documents moved on
/// since the request (`prism_studio_core::worker`).
pub struct ScriptRuntime {
    worker: Option<Worker<ScriptService>>,
    /// The test flag: every query takes this many milliseconds longer.
    delay: Arc<AtomicU64>,
    /// The project the worker was told about.
    project: Option<PathBuf>,
    /// The revision of each open script document the worker has been sent.
    seen: HashMap<String, u64>,
    /// When the worker was last asked to look at the files on disk.
    asked: Option<Instant>,
    /// An analysis is wanted: a document changed, a project opened, and none has come back for it.
    dirty: bool,
    /// When a script document was last typed in: the analysis waits for the typing to stop.
    typed: Option<Instant>,
    /// How long after the last keystroke the analysis is asked for.
    pub debounce: Duration,
    /// The latest hover the worker answered (Markdown).
    pub hover: Option<String>,
    /// How many analyses were applied (a check reads it).
    pub applied: u64,
    /// What the editor's language queries answered.
    pub answers: Answers,
    /// The shader the worker was last asked about: `(rel, revision, dirty)`.
    wesl_key: Option<(String, u64, bool)>,
    /// The revision of the shader text each shader report was made from.
    wesl_rev: HashMap<String, u64>,
}

impl Default for ScriptRuntime {
    fn default() -> Self {
        ScriptRuntime {
            worker: None,
            delay: Arc::new(AtomicU64::new(ScriptService::delay_from_env())),
            project: None,
            seen: HashMap::new(),
            asked: None,
            dirty: false,
            typed: None,
            debounce: ANALYSIS_DEBOUNCE,
            hover: None,
            applied: 0,
            answers: Answers::default(),
            wesl_key: None,
            wesl_rev: HashMap::new(),
        }
    }
}

/// How long after the last keystroke the analysis of the scripts runs (squiggles, gutter marks,
/// the list and Problems follow it). The highlight and the line numbers do not wait.
pub const ANALYSIS_DEBOUNCE: Duration = Duration::from_millis(300);

impl ScriptRuntime {
    fn worker(&mut self) -> &mut Worker<ScriptService> {
        let delay = self.delay.clone();
        self.worker
            .get_or_insert_with(|| ScriptService::spawn(delay))
    }

    /// Asks where the name at byte `offset` of `file` is declared. The answer is applied when it
    /// arrives ([`sync`] sends the command that goes there).
    pub fn request_definition(&mut self, file: PathBuf, offset: usize) {
        self.worker()
            .query(DEFINITION, ScriptQuery::Definition { file, offset });
    }

    /// Asks for the hover text of the name at byte `offset` of `file` (the answer lands in
    /// [`hover`](Self::hover)).
    pub fn request_hover(&mut self, file: PathBuf, offset: usize) {
        self.worker()
            .query(HOVER, ScriptQuery::Hover { file, offset });
    }

    /// Asks for the completion items at `offset` of `file`.
    pub fn request_complete(&mut self, file: PathBuf, offset: usize, assets: PathBuf) {
        self.worker().query(
            COMPLETE,
            ScriptQuery::Complete {
                file,
                offset,
                assets,
            },
        );
    }

    /// Asks for the signature of the call at `offset`.
    pub fn request_signature(&mut self, file: PathBuf, offset: usize) {
        self.worker()
            .query(SIGNATURE, ScriptQuery::Signature { file, offset });
    }

    /// Asks for every use of the name at `offset`.
    pub fn request_references(&mut self, file: PathBuf, offset: usize) {
        self.worker()
            .query(REFERENCES, ScriptQuery::References { file, offset });
    }

    /// Asks whether the name at `offset` can be renamed.
    pub fn request_prepare_rename(&mut self, file: PathBuf, offset: usize) {
        self.worker()
            .query(RENAME, ScriptQuery::PrepareRename { file, offset });
    }

    /// Asks for the edits that rename the name at `offset`.
    pub fn request_rename(&mut self, file: PathBuf, offset: usize, name: String) {
        self.worker()
            .query(RENAME, ScriptQuery::Rename { file, offset, name });
    }

    /// Asks for the outline of `file`.
    pub fn request_symbols(&mut self, file: PathBuf) {
        self.worker().query(SYMBOLS, ScriptQuery::Symbols { file });
    }

    /// Asks for the quick fixes of a range.
    pub fn request_actions(&mut self, file: PathBuf, start: usize, end: usize) {
        self.worker()
            .query(ACTIONS, ScriptQuery::Actions { file, start, end });
    }

    /// Sends the text of `rel` (at revision `rev`) to the worker now, when it has not been sent: a
    /// query made right after an edit then sees the edit (the frame's `sync` would send it after).
    pub fn push_text(&mut self, rel: &str, file: PathBuf, text: &str, rev: u64) {
        if self.project.is_none() || self.seen.get(rel) == Some(&rev) {
            return;
        }
        if self.seen.contains_key(rel) {
            self.typed = Some(Instant::now());
        }
        self.worker().command(ScriptCommand::SetText {
            file,
            text: text.to_string(),
        });
        self.seen.insert(rel.to_string(), rev);
        self.dirty = true;
    }

    /// The test flag: every query takes `ms` milliseconds longer from now on.
    pub fn set_delay(&self, ms: u64) {
        self.delay.store(ms, Ordering::Relaxed);
    }

    /// Whether the worker has a query that has not come back yet.
    pub fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.busy())
    }

    /// What the worker ran, skipped and dropped.
    pub fn stats(&self) -> prism_studio_core::worker::Stats {
        self.worker.as_ref().map(|w| w.stats()).unwrap_or_default()
    }
}

/// Feeds the worker what changed and applies what it answered, once a frame, without waiting for
/// it: opens the worker for a new project, sends the open documents' text, asks for an analysis
/// when the typing paused (and, now and then, for a look at the files on disk), applies the
/// answers that arrived and are still current.
pub fn sync(
    mut rt: NonSendMut<ScriptRuntime>,
    mut studio: ResMut<Studio>,
    mut redraw: MessageWriter<bevy::window::RequestRedraw>,
    mut commands: MessageWriter<crate::commands::StudioCommand>,
) {
    let studio = studio.bypass_change_detection();
    let Some(s) = studio.session.as_ref() else {
        if rt.project.is_some() {
            rt.project = None;
            rt.seen.clear();
            rt.dirty = false;
            rt.worker().command(ScriptCommand::Reset);
            studio.scripts = ScriptsView::default();
        }
        return;
    };
    let root = s.project().root().to_path_buf();
    let scripts_root = s.project().scripts_root();
    if rt.project.as_ref() != Some(&root) {
        studio.scripts = ScriptsView {
            root: scripts_root.is_dir().then(|| scripts_root.clone()),
            ..Default::default()
        };
        rt.project = Some(root.clone());
        rt.seen.clear();
        rt.asked = None;
        rt.typed = None;
        rt.hover = None;
        rt.dirty = true;
        rt.worker().command(ScriptCommand::Reset);
    }
    let rt = &mut *rt;
    // Open script documents: their text, saved or not, is what the project says.
    let mut open: HashMap<String, u64> = HashMap::new();
    let mut sends: Vec<ScriptCommand> = Vec::new();
    for d in s.docs().iter() {
        if Lang::of(d.rel()).is_code() {
            open.insert(d.rel().to_string(), d.revision());
            if rt.seen.get(d.rel()) != Some(&d.revision()) {
                // a document already known that changes is being typed in (or undone): wait
                if rt.seen.contains_key(d.rel()) {
                    rt.typed = Some(Instant::now());
                }
                sends.push(ScriptCommand::SetText {
                    file: root.join(d.rel()),
                    text: d.text().to_string(),
                });
                rt.seen.insert(d.rel().to_string(), d.revision());
                rt.dirty = true;
            }
        }
    }
    let closed: Vec<String> = rt
        .seen
        .keys()
        .filter(|k| !open.contains_key(*k))
        .cloned()
        .collect();
    for rel in closed {
        sends.push(ScriptCommand::Close(root.join(&rel)));
        rt.seen.remove(&rel);
        rt.dirty = true;
    }
    let worker = rt.worker();
    for c in sends {
        worker.command(c);
    }
    // What came back (the worker drops what the documents moved on from).
    let replies = worker.poll();
    for r in replies {
        match r.answer {
            ScriptAnswer::Refreshed(a) => {
                if !a.host {
                    // no scripts directory (yet): nothing to analyse
                    rt.dirty = false;
                    continue;
                }
                if studio.scripts.root.is_none() {
                    studio.scripts.root = Some(scripts_root.clone());
                }
                let Some(an) = a.analysis else { continue };
                rt.dirty = false;
                rt.applied += 1;
                let mut reports = BTreeMap::new();
                let mut revs = BTreeMap::new();
                for (f, r) in an.reports {
                    let rel = f.strip_prefix(&root).map_or_else(
                        |_| f.to_string_lossy().into_owned(),
                        |p| p.to_string_lossy().into_owned(),
                    );
                    revs.insert(rel.clone(), a.tag.get(&rel).copied().unwrap_or(0));
                    reports.insert(rel, r);
                }
                // shader reports are the shader queries': the gobo analysis leaves them alone
                for (rel, r) in &studio.scripts.reports {
                    if Lang::of(rel) == Lang::Wesl {
                        reports.insert(rel.clone(), r.clone());
                        if let Some(v) = studio.scripts.revs.get(rel) {
                            revs.insert(rel.clone(), *v);
                        }
                    }
                }
                if studio.scripts.reports == reports
                    && studio.scripts.table == an.table
                    && studio.scripts.revs == revs
                {
                    continue;
                }
                let table_changed = studio.scripts.table != an.table;
                studio.scripts.revs = revs;
                studio.scripts.reports = reports;
                studio.scripts.table = an.table;
                studio.scripts.rev += 1;
                if table_changed {
                    // Details and the Add picker read the table.
                    studio.scene.revs.details += 1;
                }
            }
            ScriptAnswer::Definition(site) => {
                let target = site.and_then(|site| {
                    let rel = site
                        .file
                        .strip_prefix(&root)
                        .ok()?
                        .to_string_lossy()
                        .into_owned();
                    Some((rel, site.line, site.col))
                });
                if let Some((rel, line, col)) = target {
                    commands.write(crate::commands::StudioCommand::ScriptGoto { rel, line, col });
                }
            }
            ScriptAnswer::Hover(text) => {
                rt.hover = text;
                rt.answers.count += 1;
            }
            ScriptAnswer::Complete {
                file,
                offset,
                items,
            } => {
                rt.answers.completion = Some((file, offset, items));
                rt.answers.count += 1;
            }
            ScriptAnswer::Signature(sig) => {
                rt.answers.signature = Some(sig);
                rt.answers.count += 1;
            }
            ScriptAnswer::References(places) => {
                rt.answers.references = Some(places);
                rt.answers.count += 1;
            }
            ScriptAnswer::PrepareRename(r) => {
                rt.answers.prepare = Some(r);
                rt.answers.count += 1;
            }
            ScriptAnswer::Rename(r) => {
                rt.answers.rename = Some(r);
                rt.answers.count += 1;
            }
            ScriptAnswer::Symbols { file, symbols } => {
                rt.answers.symbols = Some((file, symbols));
                rt.answers.count += 1;
            }
            ScriptAnswer::Actions(a) => {
                rt.answers.actions = Some(a);
                rt.answers.count += 1;
            }
            ScriptAnswer::Wesl {
                file,
                tokens,
                diagnostics,
            } => {
                let rel = file.strip_prefix(&root).map_or_else(
                    |_| file.to_string_lossy().into_owned(),
                    |p| p.to_string_lossy().into_owned(),
                );
                let rev = rt.wesl_rev.get(&rel).copied().unwrap_or(0);
                let old = studio.scripts.reports.get(&rel).cloned();
                let diags = match diagnostics {
                    Some(d) => d,
                    None => old
                        .as_ref()
                        .map(|r| r.diagnostics.clone())
                        .unwrap_or_default(),
                };
                // (the diagnostics are the last compile's: their offsets are only as good as
                // the text it saw; the editor drops the ones past the end of the text)
                let report = ScriptReport {
                    file: file.clone(),
                    module: String::new(),
                    diagnostics: diags,
                    tokens,
                    table: ScriptTable::default(),
                };
                if old.as_ref() != Some(&report) || studio.scripts.revs.get(&rel) != Some(&rev) {
                    studio.scripts.reports.insert(rel.clone(), report);
                    studio.scripts.revs.insert(rel, rev);
                    studio.scripts.rev += 1;
                }
            }
        }
    }
    let typing = rt.typed.is_some_and(|t| t.elapsed() < rt.debounce);
    if !typing && rt.dirty {
        rt.typed = None;
    }
    // Ask: for the analysis when the typing paused, now and then for a look at the files on disk.
    let (dirty, poll) = (rt.dirty, rt.asked.is_none_or(|t| t.elapsed() >= POLL));
    let tag: BTreeMap<String, u64> = rt.seen.clone().into_iter().collect();
    let pending = rt.worker().pending(ANALYSE);
    if !pending && (dirty && !typing || poll && !dirty) {
        rt.asked = Some(Instant::now());
        rt.worker().query(
            ANALYSE,
            ScriptQuery::Refresh {
                root: scripts_root,
                force: dirty,
                tag,
            },
        );
    }
    // The active shader: its colours follow the text, what compiling it says follows a save.
    let active = s_active_shader(studio);
    if let Some((rel, rev, dirty)) = active
        && !typing
        && rt.wesl_key.as_ref() != Some(&(rel.clone(), rev, dirty))
    {
        rt.wesl_key = Some((rel.clone(), rev, dirty));
        rt.wesl_rev.insert(rel.clone(), rev);
        let assets = studio
            .session
            .as_ref()
            .and_then(|s| s.project().primary_root())
            .map_or_else(|| root.join("assets"), |r| r.path);
        rt.worker().query(
            WESL,
            ScriptQuery::Wesl {
                file: root.join(&rel),
                assets,
                diagnose: !dirty,
            },
        );
    }
    let busy = rt.busy();
    // A window that waits for input would never come back for the answer, or for the end of the
    // typing.
    if typing || busy {
        redraw.write(bevy::window::RequestRedraw);
    }
}

// ---- the type table as Details --------------------------------------------------------------

/// The deepest a nested type is followed (a recursive struct stops as [`Ty::Recursive`]).
const MAX_DEPTH: usize = 6;

/// A Gobo field type as the Studio's [`Ty`].
///
/// Vectors are tuples of numbers like Bevy's. `Quat`, `Color`, `Curve` and `Gradient` are
/// [`Ty::Opaque`] (the RON text control): Gobo's scene grammar for them (`Rgba(..)`, `(x, y, z, w)`)
/// is not what the Studio's colour and rotation controls write. `Entity` is a [`Ty::Entity`] (the
/// reference field writes Gobo's `Ref("id")`) and `Asset<Kind>` a [`Ty::Handle`].
pub fn ty_of(t: &TypeRef, table: &ScriptTable, depth: usize) -> Ty {
    let opaque = |what: &str| Ty::Opaque { path: what.into() };
    if depth > MAX_DEPTH {
        return Ty::Recursive {
            path: "a recursive type".into(),
        };
    }
    let vector = |n| Ty::Vector { n, integer: false };
    match t {
        TypeRef::Bool => Ty::Bool,
        TypeRef::Int => Ty::Int { signed: true },
        TypeRef::Float => Ty::Float,
        TypeRef::String => Ty::Str,
        TypeRef::Vec2 => vector(2),
        TypeRef::Vec3 => vector(3),
        TypeRef::Vec4 => vector(4),
        TypeRef::Quat => opaque("Quat"),
        TypeRef::Color => opaque("Color"),
        TypeRef::Entity => Ty::Entity,
        TypeRef::Curve => opaque("Curve"),
        TypeRef::Gradient => opaque("Gradient"),
        TypeRef::Unit => Ty::Unit,
        TypeRef::Asset(kind) => Ty::Handle {
            asset: kind.clone(),
        },
        TypeRef::List(t) | TypeRef::Set(t) => Ty::List(Box::new(ty_of(t, table, depth + 1))),
        TypeRef::Option(t) => Ty::Option(Box::new(ty_of(t, table, depth + 1))),
        TypeRef::Map(k, v) => Ty::Map(
            Box::new(ty_of(k, table, depth + 1)),
            Box::new(ty_of(v, table, depth + 1)),
        ),
        TypeRef::Tuple(ts) => Ty::Tuple {
            path: String::new(),
            items: ts.iter().map(|t| ty_of(t, table, depth + 1)).collect(),
        },
        TypeRef::Struct(n) | TypeRef::Data(n) => match table.types.iter().find(|t| &t.name == n) {
            Some(d) => Ty::Struct {
                path: n.clone(),
                fields: field_tys(d.fields.iter().filter(|f| f.export), table, depth + 1),
            },
            None => opaque(n),
        },
        TypeRef::Enum(n) => match table.enums.iter().find(|e| &e.name == n) {
            Some(e) => Ty::Enum {
                path: n.clone(),
                variants: e
                    .variants
                    .iter()
                    .map(|v| VariantTy {
                        name: v.name.clone(),
                        shape: if v.fields.is_empty() {
                            VariantShape::Unit
                        } else if v.named {
                            VariantShape::Struct(
                                v.fields
                                    .iter()
                                    .map(|(n, t)| FieldTy {
                                        name: n.clone(),
                                        ty: ty_of(t, table, depth + 1),
                                        docs: None,
                                        range: None,
                                    })
                                    .collect(),
                            )
                        } else {
                            VariantShape::Tuple(
                                v.fields
                                    .iter()
                                    .map(|(_, t)| ty_of(t, table, depth + 1))
                                    .collect(),
                            )
                        },
                        docs: (!v.doc.is_empty()).then(|| v.doc.clone()),
                    })
                    .collect(),
            },
            None => opaque(n),
        },
    }
}

fn field_tys<'a>(
    fields: impl Iterator<Item = &'a FieldDesc>,
    table: &ScriptTable,
    depth: usize,
) -> Vec<FieldTy> {
    fields
        .filter(|f| !f.attrs.hidden)
        .map(|f| FieldTy {
            name: f.name.clone(),
            ty: ty_of(&f.ty, table, depth),
            docs: (!f.doc.is_empty())
                .then(|| f.doc.clone())
                .or_else(|| f.attrs.tooltip.clone()),
            range: f.attrs.range.map(|(a, b, _)| (a, b)),
        })
        .collect()
}

/// The schema of a behaviour's exports: what Details draws.
pub fn behaviour_ty(b: &Behaviour, table: &ScriptTable) -> Ty {
    Ty::Struct {
        path: b.name.clone(),
        fields: field_tys(b.exports(), table, 0),
    }
}

/// A Gobo constant as the Studio's [`Value`].
pub fn value_of(v: &GValue) -> Value {
    let floats = |xs: &[f64]| xs.iter().map(|x| Value::Float(*x)).collect::<Vec<_>>();
    match v {
        GValue::Bool(b) => Value::Bool(*b),
        GValue::Int(i) => Value::Int(*i),
        GValue::Float(f) => Value::Float(*f),
        GValue::Str(s) => Value::Str(s.clone()),
        GValue::None => Value::Option(None),
        GValue::Some(x) => Value::Option(Some(Box::new(value_of(x)))),
        GValue::List(xs) | GValue::Set(xs) => Value::List(xs.iter().map(value_of).collect()),
        GValue::Vec(xs) => Value::Tuple(None, floats(xs)),
        GValue::Color(c) => Value::Tuple(Some("Rgba".into()), floats(c)),
        GValue::Struct(fs) => Value::Struct(
            None,
            fs.iter().map(|(n, v)| (n.clone(), value_of(v))).collect(),
        ),
        GValue::Enum {
            variant,
            fields,
            named,
        } => {
            if fields.is_empty() {
                Value::Ident(variant.clone())
            } else if *named {
                Value::Struct(
                    Some(variant.clone()),
                    fields
                        .iter()
                        .map(|(n, v)| (n.clone(), value_of(v)))
                        .collect(),
                )
            } else {
                Value::Tuple(
                    Some(variant.clone()),
                    fields.iter().map(|(_, v)| value_of(v)).collect(),
                )
            }
        }
        GValue::Tuple(xs) => Value::Tuple(None, xs.iter().map(value_of).collect()),
        GValue::Map(kv) => Value::Map(kv.iter().map(|(k, v)| (value_of(k), value_of(v))).collect()),
        GValue::Ref(p) => Value::Tuple(Some("Ref".into()), vec![Value::Str(p.clone())]),
        GValue::Curve(keys) => Value::List(
            keys.iter()
                .map(|(t, v)| Value::Tuple(None, vec![Value::Float(*t), Value::Float(*v)]))
                .collect(),
        ),
        GValue::Gradient(stops) => Value::List(
            stops
                .iter()
                .map(|(t, c)| {
                    Value::Tuple(
                        None,
                        vec![
                            Value::Float(*t),
                            Value::Tuple(Some("Rgba".into()), floats(c)),
                        ],
                    )
                })
                .collect(),
        ),
    }
}

/// The values every export has when a scene sets nothing (a field without a default is left
/// out: the script requires it).
pub fn behaviour_default(b: &Behaviour) -> Value {
    Value::Struct(
        None,
        b.exports()
            .filter_map(|f| Some((f.name.clone(), value_of(f.default.as_ref()?))))
            .collect(),
    )
}

// ---- `@was`: scene migration ---------------------------------------------------------------------

impl Studio {
    /// Rewrites every scene of the project that names an export or an enum variant by its old
    /// name (`@was("old")`): the scenes are opened as documents and left unsaved, one undo step
    /// each, so the change can be read (the diff) and undone before it is saved.
    pub fn migrate_scripts(&mut self, fx: &mut Vec<crate::commands::Effect>) {
        let table = self.scripts.table.clone();
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let back = s.docs().active().map(str::to_string);
        let rels: Vec<String> = s
            .files()
            .iter()
            .filter(|r| r.ends_with(".scene.ron"))
            .cloned()
            .collect();
        let (mut scenes, mut renames) = (0, 0);
        for rel in rels {
            let text = match s.docs().get(&rel) {
                Some(d) => d.text().to_string(),
                None => match std::fs::read_to_string(s.docs().abs_of(&rel)) {
                    Ok(t) => t,
                    Err(_) => continue,
                },
            };
            let Some((new, notes)) = prism_studio_core::script::migrate_scene(&text, &table) else {
                continue;
            };
            if s.docs().get(&rel).is_none() && s.docs_mut().open(&rel).is_err() {
                continue;
            }
            let Some(doc) = s.docs_mut().get_mut(&rel) else {
                continue;
            };
            if doc.replace_text(&new, "Migrate scripts (@was)").is_ok() {
                scenes += 1;
                renames += notes.len();
            }
        }
        if let Some(b) = back {
            s.docs_mut().activate(&b);
        }
        self.revs.bar += 1;
        self.revs.doc += 1;
        fx.push(if scenes == 0 {
            crate::commands::toast_ok(
                "Scenes are up to date",
                "No scene names a script field or variant by its old (@was) name.",
            )
        } else {
            crate::commands::toast_ok(
                "Scenes migrated",
                format!(
                    "{renames} rename{} in {scenes} scene{}; not saved yet (undo reverts).",
                    if renames == 1 { "" } else { "s" },
                    if scenes == 1 { "" } else { "s" }
                ),
            )
        });
    }

    /// The names scenes use that scripts renamed: `(scene, renames)`, for the status line and the
    /// check. Reads the scenes' text (open documents first).
    pub fn pending_migrations(&self) -> Vec<(String, usize)> {
        let Some(s) = self.session.as_ref() else {
            return Vec::new();
        };
        s.files()
            .iter()
            .filter(|r| r.ends_with(".scene.ron"))
            .filter_map(|rel| {
                let text = match s.docs().get(rel) {
                    Some(d) => d.text().to_string(),
                    None => std::fs::read_to_string(s.docs().abs_of(rel)).ok()?,
                };
                let (_, n) = prism_studio_core::script::migrate_scene(&text, &self.scripts.table)?;
                Some((rel.clone(), n.len()))
            })
            .collect()
    }
}

// ---- no toasts for diagnostics --------------------------------------------------------------

/// Prism shows every entry of its error log as a toast (and records it in the notification list).
/// The errors of a script are diagnostics: they live in the editor (squiggles, gutter, list) and in
/// Problems, never as toasts, so what Prism raised for them is taken back the frame it is raised.
/// Runs after Prism's toasts (they are made in `Update`), before the frame is drawn.
pub fn no_script_toasts(world: &mut World) {
    use bevy_prism::inspector::overlay::toast_key;
    use bevy_prism::inspector_core::ErrorLog;
    let Some(log) = world.get_resource::<ErrorLog>() else {
        return;
    };
    let keys: Vec<String> = log
        .entries()
        .iter()
        .filter(|e| is_script_entry(e))
        .map(toast_key)
        .collect();
    if keys.is_empty() {
        return;
    }
    for k in &keys {
        bevy_prism::inspector::widgets::kit::dismiss_key(world, k);
    }
    if let Some(mut n) =
        world.get_resource_mut::<bevy_prism::inspector::shell::popovers::NotificationLog>()
    {
        let before = n.entries.len();
        n.entries.retain(|e| !keys.contains(&e.key));
        if n.entries.len() != before {
            n.unread = n.unread.saturating_sub((before - n.entries.len()) as u32);
            n.generation += 1;
        }
    }
}

/// Whether an entry of Prism's error log is one of the Studio's script errors.
fn is_script_entry(e: &bevy_prism::inspector_core::ErrorEntry) -> bool {
    e.source == bevy_prism::inspector_core::ErrorSource::Asset && e.owner.starts_with("script ")
}

// ---- Problems -----------------------------------------------------------------------------------

/// Puts the errors of the scripts into Prism's Problems page (`ErrorLog`). The log can only be
/// added to or cleared, so what is not ours is kept and put back, as the data assets do.
pub fn sync_problems(
    studio: Res<Studio>,
    log: Option<ResMut<bevy_prism::inspector_core::ErrorLog>>,
    frame: Option<Res<bevy::diagnostic::FrameCount>>,
    mut last: Local<(Option<PathBuf>, u64)>,
) {
    let key = (
        studio.session().map(|s| s.project().root().to_path_buf()),
        studio.scripts.rev,
    );
    if *last == key {
        return;
    }
    *last = key;
    let Some(mut log) = log else { return };
    use bevy_prism::inspector_core::{ErrorEntry, ErrorSource};
    let ours = |e: &ErrorEntry| e.source == ErrorSource::Asset && e.owner.starts_with("script ");
    let before = log.entries().iter().filter(|e| ours(e)).count();
    let mut errors: Vec<(String, prism_studio_core::script::ScriptDiag)> = Vec::new();
    for (rel, r) in &studio.scripts.reports {
        for d in r.diagnostics.iter().filter(|d| d.severity == Sev::Error) {
            errors.push((rel.clone(), d.clone()));
        }
    }
    if before == 0 && errors.is_empty() {
        return;
    }
    let keep: Vec<ErrorEntry> = log.entries().iter().filter(|e| !ours(e)).cloned().collect();
    log.clear();
    for e in keep {
        log.push(e);
    }
    let frame = frame.map_or(0, |f| f.0);
    for (rel, d) in errors {
        log.push(ErrorEntry {
            source: ErrorSource::Asset,
            owner: format!("script {}", rel.rsplit('/').next().unwrap_or(&rel)),
            message: d.message.lines().next().unwrap_or_default().to_string(),
            detail: format!("{}\n{}", d.code, d.message),
            file: Some(rel),
            line: Some(d.line as u32),
            column: Some(d.col as u32),
            count: 1,
            first_frame: frame,
            last_frame: frame,
            quarantined: false,
        });
    }
}

/// The active document when it is a shader: `(rel, revision, dirty)`.
fn s_active_shader(studio: &Studio) -> Option<(String, u64, bool)> {
    let d = studio.session.as_ref()?.docs().active_doc()?;
    (Lang::of(d.rel()) == Lang::Wesl).then(|| (d.rel().to_string(), d.revision(), d.is_dirty()))
}
