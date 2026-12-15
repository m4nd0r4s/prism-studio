//! The extension host (K2): one Gobo VM per enabled `editor-tool` package, in this process.
//!
//! * **Isolation.** Each extension has its own VM, its own state and its own registrations. A
//!   script that fails to compile, traps, runs out of its budget or asks for a permission it was not
//!   given stops *that call* and is listed as a problem; the editor and the other extensions go on.
//! * **Budget.** A call has fuel (the VM's instruction budget) and a wall-clock limit (checked by
//!   every host call), so a runaway loop cannot freeze the editor.
//! * **Hot reload.** [`ExtHost::poll_reload`] compares the files of each extension with what it
//!   loaded; a change recompiles and activates again. A version that does not compile leaves the
//!   previous one running and says why.
//! * **Undo.** Every edit of a call joins one batch ([`ExtCtx`]): one undo step per command, and a
//!   command that fails leaves nothing behind.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gobo_host::gobo_core::log::LogBuffer;
use gobo_host::gobo_core::project::{ProjectSource, module_name};
use gobo_host::{Engine, Limits, Runtime, Value};

use super::api::{self, EditorApi, UiApi, callback, tree_of};
use super::ctx::{Env, Out, Registrations};
use super::perm::Perms;
use super::widget::Widget;
use crate::pkg::{Permission, PkgMount};

/// Instructions one call may run (about 0.2 s of work on a laptop).
pub const FUEL: i64 = 60_000_000;
/// The wall-clock limit of one call.
pub const CALL_TIME: Duration = Duration::from_millis(400);
/// The wall-clock limit of a generator (it builds a whole scene, so it may take a few seconds).
pub const GENERATE_TIME: Duration = Duration::from_secs(8);
/// The entry module of an extension and its function.
pub const ENTRY: &str = "main::activate";

/// A problem to list in Problems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtProblem {
    /// The package.
    pub ext: String,
    /// `pkg://id/editor/main.gobo`, when the problem has a place.
    pub file: Option<String>,
    pub line: Option<usize>,
    pub message: String,
    /// It happened while running (not while loading).
    pub runtime: bool,
}

/// Why an extension does not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Loaded and activated.
    Active,
    /// Turned off for this project.
    Disabled,
    /// Does not load (the reason is in the problems).
    Failed,
}

/// What a project says about its extensions.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// Ids turned off in this project.
    pub disabled: BTreeSet<String>,
    /// Approved permissions by package (`.prism/extensions.toml`).
    pub approved: BTreeMap<String, Vec<Permission>>,
}

struct Running {
    rt: Runtime<super::ctx::ExtCtx>,
    ctx: Box<super::ctx::ExtCtx>,
    log: LogBuffer,
}

/// One extension.
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The package folder.
    pub dir: PathBuf,
    /// The folder of its Gobo modules.
    pub editor_dir: PathBuf,
    /// A linked dev package.
    pub linked: bool,
    pub status: Status,
    pub declared: Vec<Permission>,
    pub approved: Vec<Permission>,
    pub problems: Vec<ExtProblem>,
    hash: Option<String>,
    stamp: Vec<(PathBuf, SystemTime, u64)>,
    run: Option<Running>,
    /// How many times it was reloaded.
    pub reloads: u32,
    /// How many calls it ran.
    pub calls: u64,
}

impl Extension {
    /// What it registered.
    pub fn regs(&self) -> Option<&Registrations> {
        self.run.as_ref().map(|r| &r.ctx.regs)
    }

    /// The state revision (panels are built again when it moves).
    pub fn state_rev(&self) -> u64 {
        self.run.as_ref().map_or(0, |r| r.ctx.store.rev)
    }

    /// A value of its state.
    pub fn state(&self, key: &str) -> Option<&Value> {
        self.run.as_ref()?.ctx.store.values.get(key)
    }

    /// Sets a value of its state (the Studio's side: a panel that edits `asset`).
    pub fn set_state(&mut self, key: &str, v: Value) {
        if let Some(r) = &mut self.run {
            r.ctx.store.set(key, v);
        }
    }

    /// Whether the VM runs.
    pub fn running(&self) -> bool {
        self.run.is_some()
    }
}

/// What a successful call returns.
#[derive(Debug)]
pub struct CallResult {
    pub value: Value,
    pub out: Out,
    /// The widget tree, for a call that built one.
    pub tree: Option<Widget>,
}

/// The host of every extension of the open project.
#[derive(Default)]
pub struct ExtHost {
    pub exts: Vec<Extension>,
    root: PathBuf,
    /// Moves whenever a registration or a status may have changed (the palette, the menus and the
    /// panels are made again).
    pub generation: u64,
}

fn engine(log: &LogBuffer) -> Engine<super::ctx::ExtCtx> {
    let log = log.clone();
    Engine::new()
        .interface(api::TYPES)
        .module(EditorApi::module())
        .module(UiApi::module())
        .limits(Limits {
            fuel: FUEL,
            max_depth: 256,
            prim_slots: 1 << 16,
            rc_slots: 1 << 12,
            heap_bytes: 64 << 20,
        })
        .log_sink(move || Box::new(log.clone()))
}

fn gobo_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "gobo") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn stamp_of(dir: &Path) -> Vec<(PathBuf, SystemTime, u64)> {
    gobo_files(dir)
        .into_iter()
        .filter_map(|p| {
            let m = fs::metadata(&p).ok()?;
            Some((p, m.modified().ok()?, m.len()))
        })
        .collect()
}

impl ExtHost {
    /// An empty host.
    pub fn new() -> ExtHost {
        ExtHost::default()
    }

    /// The extension `id`.
    pub fn get(&self, id: &str) -> Option<&Extension> {
        self.exts.iter().find(|e| e.id == id)
    }

    /// The extension `id`, for changing.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Extension> {
        self.exts.iter_mut().find(|e| e.id == id)
    }

    /// Every problem of every extension.
    pub fn problems(&self) -> Vec<&ExtProblem> {
        self.exts.iter().flat_map(|e| e.problems.iter()).collect()
    }

    /// Makes the host match the project: an extension for each mounted `editor-tool` package,
    /// loaded when it is enabled. Returns whether anything changed.
    pub fn sync(&mut self, root: &Path, mounts: &[PkgMount], settings: &Settings) -> bool {
        self.root = root.to_path_buf();
        let mut changed = false;
        let wanted: Vec<&PkgMount> = mounts
            .iter()
            .filter(|m| {
                m.problem.is_none()
                    && m.manifest.as_ref().is_some_and(|mf| {
                        mf.kinds.contains(&crate::pkg::Kind::EditorTool)
                            && mf.contents.editor.is_some()
                    })
            })
            .collect();
        let before = self.exts.len();
        self.exts.retain(|e| wanted.iter().any(|m| m.id == e.id));
        changed |= self.exts.len() != before;
        for m in wanted {
            let mf = m.manifest.as_ref().expect("filtered");
            let approved = settings.approved.get(&m.id).cloned().unwrap_or_default();
            let enabled = !settings.disabled.contains(&m.id);
            let editor_dir = m.dir.join(
                mf.contents
                    .editor
                    .as_deref()
                    .unwrap_or("editor")
                    .trim_end_matches('/'),
            );
            let same = self.exts.iter().position(|e| {
                e.id == m.id
                    && e.version == m.version.to_string()
                    && e.dir == m.dir
                    && e.hash == m.hash
            });
            match same {
                Some(i) => {
                    let e = &mut self.exts[i];
                    let was = (e.status.clone(), e.approved.clone());
                    e.declared = mf.permissions.clone();
                    e.approved = approved.clone();
                    if let Some(r) = &mut e.run {
                        r.ctx.perms = Perms::new(&e.declared, &e.approved);
                    }
                    if !enabled && e.status != Status::Disabled {
                        e.run = None;
                        e.status = Status::Disabled;
                        e.problems.clear();
                        changed = true;
                    } else if enabled && e.status == Status::Disabled {
                        self.reload(i);
                        changed = true;
                    }
                    if was.1 != self.exts[i].approved {
                        changed = true;
                    }
                }
                None => {
                    self.exts.retain(|e| e.id != m.id);
                    self.exts.push(Extension {
                        id: m.id.clone(),
                        name: mf.name.clone(),
                        version: m.version.to_string(),
                        dir: m.dir.clone(),
                        editor_dir,
                        linked: m.linked,
                        status: if enabled {
                            Status::Failed
                        } else {
                            Status::Disabled
                        },
                        declared: mf.permissions.clone(),
                        approved,
                        problems: Vec::new(),
                        hash: m.hash.clone(),
                        stamp: Vec::new(),
                        run: None,
                        reloads: 0,
                        calls: 0,
                    });
                    let i = self.exts.len() - 1;
                    if enabled {
                        self.reload(i);
                    }
                    changed = true;
                }
            }
        }
        if changed {
            self.generation += 1;
        }
        changed
    }

    /// Loads the extensions whose files changed since they were loaded (linked dev packages are
    /// edited in place). Returns the ids that were reloaded.
    pub fn poll_reload(&mut self) -> Vec<String> {
        let mut done = Vec::new();
        for i in 0..self.exts.len() {
            let e = &self.exts[i];
            if e.status == Status::Disabled || stamp_of(&e.editor_dir) == e.stamp {
                continue;
            }
            self.reload(i);
            done.push(self.exts[i].id.clone());
        }
        if !done.is_empty() {
            self.generation += 1;
        }
        done
    }

    /// Compiles the extension's scripts and runs `activate`. On a failure the previous version
    /// stays (if there was one) and the problems say why.
    fn reload(&mut self, i: usize) {
        let e = &mut self.exts[i];
        let stamp = stamp_of(&e.editor_dir);
        let perms = Perms::new(&e.declared, &e.approved);
        match load(&e.id, &e.editor_dir, perms, &self.root) {
            Ok(mut run) => {
                // the state survives a reload: a panel keeps what it was showing
                if let Some(old) = e.run.take() {
                    run.ctx.store = old.ctx.store;
                    run.ctx.store.rev += 1;
                    e.reloads += 1;
                }
                e.run = Some(run);
                e.status = Status::Active;
                e.problems.clear();
            }
            Err(problems) => {
                e.status = if e.run.is_some() {
                    Status::Active
                } else {
                    Status::Failed
                };
                e.problems = problems;
            }
        }
        e.stamp = stamp;
    }

    /// Runs the function `func` of the extension `ext` with `args`, as one undo step called
    /// `label`. The Studio's state is lent through `env` for the call.
    pub fn call(
        &mut self,
        env: &mut Env<'_>,
        ext: &str,
        func: &str,
        args: &[Value],
        label: &str,
    ) -> Result<CallResult, String> {
        self.call_within(env, ext, func, args, label, CALL_TIME)
    }

    /// As [`call`](Self::call) with another wall-clock budget (a generator may take longer than a
    /// click: [`GENERATE_TIME`]). The VM's fuel is the same limit either way.
    pub fn call_within(
        &mut self,
        env: &mut Env<'_>,
        ext: &str,
        func: &str,
        args: &[Value],
        label: &str,
        budget: Duration,
    ) -> Result<CallResult, String> {
        let e = self
            .exts
            .iter_mut()
            .find(|e| e.id == ext)
            .ok_or_else(|| format!("no extension `{ext}`"))?;
        let Some(run) = e.run.as_mut() else {
            return Err(format!("{ext} is not running"));
        };
        let fid = run
            .rt
            .vm()
            .program()
            .resolve_fn(func)
            .ok_or_else(|| format!("{ext} has no function `{func}`"))?;
        run.ctx.set_budget(budget);
        // SAFETY: `env` outlives the call; `finish_call` takes the pointer back before it returns.
        unsafe { run.ctx.begin_call(env, label) };
        let r = run.rt.call_values(&mut run.ctx, fid, args);
        let tree = r.as_ref().ok().and_then(|v| tree_of(&run.ctx, v));
        let problem = run.ctx.finish_call(r.is_ok());
        let out = std::mem::take(&mut run.ctx.out);
        let mut log_lines: Vec<String> = run.log.take().iter().map(|l| l.format()).collect();
        let mut out = out;
        out.log.append(&mut log_lines);
        e.calls += 1;
        match r {
            Ok(value) => {
                if let Some(p) = problem {
                    note(e, None, format!("{func}: {p}"));
                    return Err(p);
                }
                Ok(CallResult { value, out, tree })
            }
            Err(err) => {
                let msg = describe(&err, func);
                note(e, None, msg.clone());
                Err(msg)
            }
        }
    }

    /// Runs a generator: its parameters are the defaults of its form, replaced by `values`. One
    /// undo step (the files it creates are one step of the project history).
    pub fn run_generator(
        &mut self,
        env: &mut Env<'_>,
        ext: &str,
        generator: &str,
        values: &BTreeMap<String, Value>,
    ) -> Result<CallResult, String> {
        let e = self
            .exts
            .iter_mut()
            .find(|e| e.id == ext)
            .ok_or_else(|| format!("no extension `{ext}`"))?;
        let g = e
            .regs()
            .and_then(|r| r.generators.iter().find(|g| g.id == generator).cloned())
            .ok_or_else(|| format!("{ext} has no generator `{generator}`"))?;
        if let Some(run) = e.run.as_mut() {
            run.ctx.params = g
                .params
                .iter()
                .map(|p| {
                    (
                        p.name.clone(),
                        values
                            .get(&p.name)
                            .cloned()
                            .unwrap_or_else(|| p.default.clone()),
                    )
                })
                .collect();
        }
        self.call_within(env, ext, &g.run, &[], &g.title, GENERATE_TIME)
    }

    /// Tells an extension what the Show menu says, for the calls that follow: `Only selected`
    /// (`editor::only_selected`) and which of its layers are shown (`editor::layer_visible`).
    pub fn set_view(&mut self, ext: &str, only_selected: bool, layers: BTreeMap<String, bool>) {
        if let Some(run) = self
            .exts
            .iter_mut()
            .find(|e| e.id == ext)
            .and_then(|e| e.run.as_mut())
        {
            if run.ctx.only_selected != only_selected || run.ctx.layers != layers {
                // panels and layers are built again from the new switches
                run.ctx.store.rev += 1;
            }
            run.ctx.only_selected = only_selected;
            run.ctx.layers = layers;
        }
    }

    /// The registrations of every running extension, flattened (id of the extension first).
    pub fn all_regs(&self) -> impl Iterator<Item = (&Extension, &Registrations)> {
        self.exts.iter().filter_map(|e| e.regs().map(|r| (e, r)))
    }

    /// The qualified callback name of a registered function (for the Studio).
    pub fn callback(name: &str) -> String {
        callback(name)
    }
}

fn note(e: &mut Extension, file: Option<String>, message: String) {
    let p = ExtProblem {
        ext: e.id.clone(),
        file,
        line: None,
        message,
        runtime: true,
    };
    if !e.problems.contains(&p) {
        e.problems.push(p);
        if e.problems.len() > 20 {
            e.problems.remove(0);
        }
    }
}

/// A trap as one message: what happened and where.
fn describe(err: &gobo_host::ScriptError, func: &str) -> String {
    use gobo_host::Trap;
    match err.trap() {
        Some(Trap::OutOfFuel) => format!(
            "`{func}` ran out of its budget ({} million instructions) and was stopped: a command must finish quickly",
            FUEL / 1_000_000
        ),
        Some(Trap::OutOfMemory) => format!("`{func}` used too much memory and was stopped"),
        Some(Trap::StackOverflow) => format!("`{func}` recursed too deep and was stopped"),
        _ => format!("{err}"),
    }
}

fn load(
    id: &str,
    editor_dir: &Path,
    perms: Perms,
    root: &Path,
) -> Result<Running, Vec<ExtProblem>> {
    let problem = |file: Option<String>, line: Option<usize>, message: String| ExtProblem {
        ext: id.to_string(),
        file,
        line,
        message,
        runtime: false,
    };
    let files = gobo_files(editor_dir);
    if files.is_empty() {
        return Err(vec![problem(
            None,
            None,
            format!(
                "{} has no .gobo file: an extension needs `main.gobo` with `fn activate()`",
                editor_dir.display()
            ),
        )]);
    }
    let mut sources = Vec::new();
    for f in &files {
        let text = fs::read_to_string(f)
            .map_err(|e| vec![problem(None, None, format!("{}: {e}", f.display()))])?;
        let module = module_name(editor_dir, f).map_err(|e| vec![problem(None, None, e)])?;
        let rel = f
            .strip_prefix(editor_dir)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        sources.push(ProjectSource {
            path: format!("pkg://{id}/editor/{rel}"),
            module,
            text,
        });
    }
    if !sources.iter().any(|s| s.module == "main") {
        return Err(vec![problem(
            None,
            None,
            "an extension needs `main.gobo` (the module `main`) with `fn activate()`".into(),
        )]);
    }
    let log = LogBuffer::new();
    let eng = engine(&log);
    let (_, prog, map) = eng.compile_project(&sources).map_err(|e| {
        e.diagnostics
            .iter()
            .map(|d| {
                let (file, line, _) = e.map.line_col(d.span.start);
                let rendered = e.map.render(d);
                let first = rendered.lines().next().unwrap_or(&d.message).to_string();
                problem(
                    Some(file.to_string()),
                    Some(line),
                    format!(
                        "{} {}",
                        d.code,
                        first
                            .trim_start_matches("error")
                            .trim_start_matches(&format!("[{}]", d.code))
                            .trim_start_matches(':')
                            .trim()
                    ),
                )
            })
            .collect::<Vec<_>>()
    })?;
    let mut rt = eng
        .instantiate(prog)
        .map_err(|e| vec![problem(None, None, e.to_string())])?;
    rt.vm_mut().set_source_map(Arc::new(map.clone()));
    let mut ctx = Box::new(super::ctx::ExtCtx::new(id, perms, root.to_path_buf()));
    let Some(entry) = rt.vm().program().func_index(ENTRY) else {
        return Err(vec![problem(
            None,
            None,
            "`main.gobo` needs `fn activate()`".into(),
        )]);
    };
    ctx.activating = true;
    ctx.set_budget(CALL_TIME);
    // `activate` registers things; it needs no Studio state, so no environment is lent
    let r = rt.call_values(&mut ctx, entry, &[]);
    ctx.activating = false;
    if let Err(e) = r {
        return Err(vec![problem(
            None,
            None,
            format!("activate failed: {}", describe(&e, "activate")),
        )]);
    }
    Ok(Running { rt, ctx, log })
}
