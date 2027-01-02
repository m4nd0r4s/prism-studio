//! `prism check` (proposal §2.7 "Validation", §2.8): the project's health as typed problems.
//!
//! It validates the manifest (syntax, schema, format, version pins, unknown keys, the files it
//! names), the layout (Cargo package, asset roots), the catalog (parses, no duplicate paths, no
//! entry whose file is gone) and the references between assets (dangling ones, with the file,
//! line and column of each). It never writes: [`crate::repair::fix_all`] is the repair.
//!
//! The same report feeds the CLI (`--json` for CI and the Studio) and, later, the Problems panel.
//! Problem `code`s are stable identifiers of the form `area/what`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::catalog::Catalog;
use crate::error::Error;
use crate::index::Index;
use crate::kind::{KindRegistry, RefClass};
use crate::manifest::MANIFEST_FILE;
use crate::project::Project;
use crate::repair::{self, Reconciliation};
use crate::scan::Scan;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Worth knowing, never a failure.
    Info,
    /// Incomplete or suspicious; fails only under `--strict`.
    Warning,
    /// The project is inconsistent.
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    /// `manifest/invalid`, `refs/dangling`, `catalog/vanished`…
    pub code: String,
    pub message: String,
    /// Project-relative, `/` separators.
    pub file: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl Problem {
    pub fn new(severity: Severity, code: &str, message: impl Into<String>) -> Self {
        Self {
            severity,
            code: code.to_string(),
            message: message.into(),
            file: None,
            line: None,
            column: None,
        }
    }

    pub fn at(
        mut self,
        file: impl Into<String>,
        line: Option<usize>,
        column: Option<usize>,
    ) -> Self {
        self.file = Some(file.into());
        self.line = line;
        self.column = column;
        self
    }

    /// `file:line:column: severity[code]: message`, the shape editors and CI log parsers know.
    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(file) = &self.file {
            out.push_str(file);
            if let Some(line) = self.line {
                out.push_str(&format!(":{line}"));
                if let Some(column) = self.column {
                    out.push_str(&format!(":{column}"));
                }
            }
            out.push_str(": ");
        }
        let word = match self.severity {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        out.push_str(&format!("{word}[{}]: {}", self.code, self.message));
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub assets: usize,
    pub catalog_entries: usize,
    pub references: usize,
    pub dangling: usize,
    pub untracked: usize,
    pub vanished: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CheckReport {
    pub project: Option<PathBuf>,
    pub problems: Vec<Problem>,
    pub stats: Stats,
}

impl CheckReport {
    pub fn count(&self, severity: Severity) -> usize {
        self.problems
            .iter()
            .filter(|p| p.severity == severity)
            .count()
    }

    pub fn errors(&self) -> usize {
        self.count(Severity::Error)
    }

    pub fn warnings(&self) -> usize {
        self.count(Severity::Warning)
    }

    /// No errors. Warnings do not fail a check unless `strict`.
    pub fn passed(&self, strict: bool) -> bool {
        self.errors() == 0 && (!strict || self.warnings() == 0)
    }
}

/// Open the project that contains `start` and check it. A project that cannot be opened is a
/// report with one problem, not an error.
pub fn check_path(start: &Path, registry: &KindRegistry) -> CheckReport {
    let mut report = CheckReport::default();
    let root = match Project::find_root(start) {
        Ok(root) => root,
        Err(Error::ProjectNotFound { start }) => {
            report.problems.push(Problem::new(
                Severity::Error,
                "project/not-found",
                format!(
                    "no Prism.toml in {} or any parent directory (create a project with `prism new`)",
                    start.display()
                ),
            ));
            return report;
        }
        Err(e) => {
            report
                .problems
                .push(Problem::new(Severity::Error, "project/io", e.to_string()));
            return report;
        }
    };
    report.project = Some(root.clone());
    match Project::open(&root) {
        Ok(project) => check_project(&project, registry),
        Err(e) => {
            let relative = |file: &Path| {
                file.strip_prefix(&root)
                    .unwrap_or(file)
                    .to_string_lossy()
                    .replace('\\', "/")
            };
            report.problems.push(match e {
                Error::Source(s) => {
                    Problem::new(Severity::Error, "manifest/invalid", s.message.clone()).at(
                        relative(&s.file),
                        s.line,
                        s.column,
                    )
                }
                Error::NewerFormat {
                    file,
                    found,
                    supported,
                } => Problem::new(
                    Severity::Error,
                    "manifest/newer-format",
                    format!(
                        "format {found} is newer than the format {supported} this version understands; update Prism Studio"
                    ),
                )
                .at(relative(&file), None, None),
                other => Problem::new(Severity::Error, "manifest/io", other.to_string()),
            });
            report
        }
    }
}

/// The actions of the project's input maps, as the scripts call them.
fn input_actions(project: &Project) -> BTreeSet<String> {
    let mut maps = Vec::new();
    for root in project.asset_roots() {
        crate::script::walk(&root.path, 0, &["ron"], &mut maps);
    }
    (maps.iter())
        .filter(|f| f.to_string_lossy().ends_with(".input.ron"))
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .filter_map(|t| crate::input_map::InputMap::read(&t).ok())
        .flat_map(|m| m.actions)
        .map(|a| crate::input_map::variant_name(&a.name))
        .collect()
}

/// The scenes and UI documents of a project, by their asset path.
struct Documents<'a>(&'a Project);

impl prism_scene::resolve::SceneLoader for Documents<'_> {
    fn load(&self, path: &str) -> Result<std::sync::Arc<prism_scene::Scene>, String> {
        let file = (self.0.asset_roots().iter())
            .map(|r| r.path.join(path))
            .find(|f| f.is_file())
            .ok_or_else(|| format!("{path} is not there"))?;
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        prism_scene::format::read(&text)
            .map(std::sync::Arc::new)
            .map_err(|e| e.to_string())
    }
}

/// Can it be written as a Gobo name (and is it no keyword)?
fn is_plain_name(id: &str) -> bool {
    use gobo_core::syntax::{SyntaxKind, lexer::lex};
    let mut diags = Vec::new();
    let tokens = lex(id, &mut diags);
    diags.is_empty()
        && tokens
            .iter()
            .filter(|t| t.kind != SyntaxKind::Eof)
            .map(|t| t.kind)
            .eq([SyntaxKind::Ident])
}

/// The widget ids of every UI document with a controller, as the running game names them
/// (`bevy_gobo_ui`'s `iface.rs`): the enum `hud__Hud__nodes` and its variants.
fn ui_nodes(project: &Project) -> std::collections::BTreeMap<String, BTreeSet<String>> {
    use prism_scene::{resolve, ui};
    let docs = Documents(project);
    let mut out = std::collections::BTreeMap::new();
    for root in project.asset_roots() {
        let mut files = Vec::new();
        crate::script::walk(&root.path, 0, &["ron"], &mut files);
        files.retain(|f| {
            f.file_name()
                .is_some_and(|n| ui::is_ui(&n.to_string_lossy()))
        });
        files.sort();
        for f in files {
            let rel = relative_to(&root.path, &f);
            let Ok(scene) = resolve::SceneLoader::load(&docs, &rel) else {
                continue;
            };
            let flat = resolve::resolve(&scene, &docs).scene;
            let Some((controller, _)) = ui::controller(&flat) else {
                continue;
            };
            let ids = (ui::widgets(&flat).into_iter())
                .map(|w| w.id.replace('.', "__"))
                .filter(|id| is_plain_name(id) && !id.starts_with('_'))
                .collect();
            // (the first document of a controller is the one the game takes)
            out.entry(format!("{}__nodes", controller.replace("::", "__")))
                .or_insert(ids);
        }
    }
    out
}

/// The interface with these variants in the enum of a host module; one that is not there is added.
/// `None` when there is nothing to change.
fn with_enum(interface: &str, module: &str, name: &str, want: &BTreeSet<String>) -> Option<String> {
    let head = format!("@module(\"{module}\") enum {name} {{");
    let list: String = want.iter().map(|a| format!("    {a},\n")).collect();
    let Some(from) = interface.find(&head).map(|i| i + head.len()) else {
        // types stand before the first module's functions
        let at = (interface.starts_with("module ").then_some(0))
            .or_else(|| interface.find("\nmodule ").map(|i| i + 1))?;
        return Some(format!(
            "{}{head}\n{list}}}\n\n{}",
            &interface[..at],
            &interface[at..]
        ));
    };
    let to = from + interface[from..].find('}')?;
    let have: BTreeSet<&str> = interface[from..to]
        .split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect();
    if have.iter().copied().eq(want.iter().map(String::as_str)) {
        return None;
    }
    Some(format!(
        "{}\n{list}{}",
        &interface[..from],
        &interface[to..]
    ))
}

/// `host.goboi` as the game would write it now: with the actions of the input maps and the widget
/// ids of the UI documents that are newer than its last run.
fn current_interface(project: &Project, mut text: String) -> String {
    let actions = input_actions(project);
    if !actions.is_empty() {
        text = with_enum(&text, "input", "Action", &actions).unwrap_or(text);
    }
    for (name, ids) in ui_nodes(project) {
        text = with_enum(&text, "ui", &name, &ids).unwrap_or(text);
    }
    text
}

/// Whether the Gobo scripts compile: an error for each place where they do not. A game with one
/// starts and then does nothing, so an export stops here. Apart from [`check_project`], which the
/// Studio runs all the time and which has its own live analysis of the scripts.
pub fn check_scripts(project: &Project) -> Vec<Problem> {
    let Some(mut host) = crate::script::ScriptHost::open(&project.scripts_root()) else {
        return Vec::new();
    };
    // the running game writes `host.goboi`: what was made since is not in it
    let interface = project.scripts_root().join("host.goboi");
    if let Ok(text) = std::fs::read_to_string(&interface) {
        host.set_text(&interface, &current_interface(project, text));
    }
    let mut out = Vec::new();
    for file in host.files() {
        let Some(report) = host.analyse(&file) else {
            continue;
        };
        let rel = relative_to(project.root(), &file);
        for d in report.diagnostics {
            if d.severity != crate::script::Sev::Error {
                continue;
            }
            let code = if d.code.is_empty() {
                "script/error".to_string()
            } else {
                format!("script/{}", d.code)
            };
            out.push(Problem::new(Severity::Error, &code, d.message).at(
                rel.clone(),
                Some(d.line),
                Some(d.col),
            ));
        }
    }
    out
}

/// The style sheets (`.style.ron`): a prop or a value that the UI would leave out, which until now only
/// the running game said.
fn check_styles(project: &Project, report: &mut CheckReport) {
    use prism_scene::ui::{StyleSheet, check_props};
    for root in project.asset_roots() {
        let mut files = Vec::new();
        crate::script::walk(&root.path, 0, &["ron"], &mut files);
        files.retain(|f| f.to_string_lossy().ends_with(".style.ron"));
        files.sort();
        for f in files {
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            let rel = relative_to(project.root(), &f);
            let sheet = match StyleSheet::read(&text) {
                Ok(sheet) => sheet,
                Err(e) => {
                    report.problems.push(
                        Problem::new(Severity::Error, "style/invalid", e.to_string())
                            .at(rel, None, None),
                    );
                    continue;
                }
            };
            for (class, prop, why) in check_props(&sheet) {
                // (one that comes from `extends` is said where it is written)
                if !sheet.classes[&class].iter().any(|(k, _)| *k == prop) {
                    continue;
                }
                let message = format!("class `{class}`: {why}");
                report
                    .problems
                    .push(Problem::new(Severity::Warning, "style/prop", message).at(
                        rel.clone(),
                        line_of_prop(&text, &class, &prop),
                        None,
                    ));
            }
        }
    }
}

/// The line (from 1) where the class of a style sheet sets the prop.
fn line_of_prop(text: &str, class: &str, prop: &str) -> Option<usize> {
    let classes = text.find("classes")?;
    let name = format!("\"{class}\"");
    let class = (text[classes..]
        .match_indices(&name)
        .map(|(i, _)| classes + i))
    .find(|i| text[i + name.len()..].trim_start().starts_with(':'))?;
    let at = (text[class..].match_indices(prop).map(|(i, _)| class + i)).find(|&i| {
        let before = text[..i].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '"' | '$'))
            && text[i + prop.len()..].trim_start().starts_with(':')
    })?;
    Some(text[..at].matches('\n').count() + 1)
}

/// Check an open project.
pub fn check_project(project: &Project, registry: &KindRegistry) -> CheckReport {
    let mut report = CheckReport {
        project: Some(project.root().to_path_buf()),
        ..CheckReport::default()
    };
    check_manifest(project, &mut report);
    check_layout(project, &mut report);
    check_packages(project, &mut report);
    check_runtime_packages(project, &mut report);
    crate::check_sound::check_sound(project, &mut report);
    check_styles(project, &mut report);

    let scan = match Scan::run(project, registry, None) {
        Ok(scan) => scan,
        Err(e) => {
            report
                .problems
                .push(Problem::new(Severity::Error, "assets/io", e.to_string()));
            return report;
        }
    };
    let index = Index::build(project, registry, &scan);
    report.stats.assets = scan.files.len();
    report.stats.references = index.reference_count();

    check_startup_scene(project, &scan, &mut report);
    let reconciliation = check_catalog(project, &scan, &mut report);
    check_references(
        project,
        registry,
        &scan,
        &index,
        reconciliation.as_ref(),
        &mut report,
    );
    report.stats.dangling = report
        .problems
        .iter()
        .filter(|p| p.code == "refs/dangling")
        .count();
    report.problems.sort_by(|a, b| {
        (b.severity, &a.file, a.line, &a.code).cmp(&(a.severity, &b.file, b.line, &b.code))
    });
    report
}

/// `[packages]`, `prism.lock` and the installed folders agree (K1).
fn check_packages(project: &Project, report: &mut CheckReport) {
    use crate::pkg::{Lock, PackageDep, Registry};
    let manifest = project.manifest();
    let lock = match Lock::load(project.root()) {
        Ok(l) => l,
        Err(e) => {
            report.problems.push(
                Problem::new(Severity::Error, "packages/lock", e.to_string()).at(
                    crate::pkg::lock::LOCK_FILE,
                    None,
                    None,
                ),
            );
            return;
        }
    };
    if manifest.packages.is_empty() && lock.packages.is_empty() {
        return;
    }
    let fix = "run `prism pkg install`";
    for (id, dep) in &manifest.packages {
        match (lock.get(id), dep) {
            (None, _) => report.problems.push(
                Problem::new(
                    Severity::Error,
                    "packages/not-locked",
                    format!("{id} is in [packages] but not in prism.lock: {fix}"),
                )
                .at(MANIFEST_FILE, None, None),
            ),
            (Some(l), PackageDep::Req(req)) if !req.matches(&l.version) => {
                report.problems.push(
                    Problem::new(
                        Severity::Error,
                        "packages/lock-stale",
                        format!(
                            "prism.lock has {id} {} but Prism.toml asks for {req}: {fix}",
                            l.version
                        ),
                    )
                    .at(MANIFEST_FILE, None, None),
                );
            }
            _ => {}
        }
    }
    // what is reachable from [packages]
    let mut needed: std::collections::BTreeSet<String> =
        manifest.packages.keys().cloned().collect();
    let mut grew = true;
    while grew {
        grew = false;
        for m in project.packages() {
            if needed.contains(&m.id)
                && let Some(man) = &m.manifest
            {
                for dep in man.depends.keys() {
                    grew |= needed.insert(dep.clone());
                }
            }
        }
    }
    for m in project.packages() {
        if !needed.contains(&m.id) {
            report.problems.push(
                Problem::new(
                    Severity::Warning,
                    "packages/orphan",
                    format!(
                        "{} is in prism.lock but nothing asks for it: remove it from the lock or `prism pkg install` again",
                        m.id
                    ),
                )
                .at(crate::pkg::lock::LOCK_FILE, None, None),
            );
        }
        if let Some(why) = &m.problem {
            report.problems.push(
                Problem::new(Severity::Error, "packages/missing", why.clone()).at(
                    crate::pkg::lock::LOCK_FILE,
                    None,
                    None,
                ),
            );
            continue;
        }
        if let Some(man) = &m.manifest
            && let Err(e) = man.check_supported()
        {
            report.problems.push(
                Problem::new(Severity::Error, "packages/unsupported", e.to_string()).at(
                    crate::pkg::lock::LOCK_FILE,
                    None,
                    None,
                ),
            );
        }
        // a package's assets are copied into the project (`assets/packages/<id>/`): they name each
        // other by those paths, never `pkg://` (which is for editor code only)
        if let Some(assets) = &m.assets {
            for file in package_files_naming_pkg(assets) {
                report.problems.push(
                    Problem::new(
                        Severity::Warning,
                        "packages/pkg-scheme",
                        format!(
                            "{} {}: {file} names `pkg://`, which is not an asset path: a package's assets are copied to `{}/`, write that path",
                            m.id,
                            m.version,
                            crate::pkg::install::vendor_dir(&m.id)
                        ),
                    )
                    .at(crate::pkg::lock::LOCK_FILE, None, None),
                );
            }
            // never copied (an older Studio mounted them): `update` copies them
            if let Some(root) = project.primary_root()
                && !root
                    .path
                    .join(crate::pkg::install::vendor_dir(&m.id))
                    .is_dir()
            {
                report.problems.push(
                    Problem::new(
                        Severity::Warning,
                        "packages/not-copied",
                        format!(
                            "{} {}: its assets are not in the project (`{}/`): run `prism pkg update {}` to copy them",
                            m.id,
                            m.version,
                            crate::pkg::install::vendor_dir(&m.id),
                            m.id
                        ),
                    )
                    .at(crate::pkg::lock::LOCK_FILE, None, None),
                );
            }
        }
        if let (Some(want), false) = (&m.hash, m.linked)
            && let Ok(have) = Registry::hash_of(&m.dir)
            && have != *want
        {
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "packages/hash",
                    format!(
                        "{} {}: the installed files do not match prism.lock (expected {want}, found {have})",
                        m.id, m.version
                    ),
                )
                .at(crate::pkg::lock::LOCK_FILE, None, None),
            );
        }
    }
}

/// The text files under `dir` (relative paths) that name a `pkg://` path.
fn package_files_naming_pkg(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .extension()
                .is_some_and(|x| ["ron", "wesl", "wgsl", "pgraph"].iter().any(|k| x == *k))
                && std::fs::read_to_string(&p).is_ok_and(|t| t.contains("pkg://"))
            {
                out.push(
                    p.strip_prefix(dir)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    out.sort();
    out
}

/// The runtime packages (K3): the generated crate is there and current, and the game opted in.
fn check_runtime_packages(project: &Project, report: &mut CheckReport) {
    use crate::pkg::native;
    let Ok(natives) = native::native_packages(project.packages()) else {
        return; // a crate that does not read is reported by `packages/missing`
    };
    if natives.is_empty() {
        return;
    }
    let dir = project.root().join(native::GEN_DIR);
    let stale = native::crate_files(&natives).iter().any(|(rel, text)| {
        std::fs::read_to_string(dir.join(rel)).map_or(true, |have| have != *text)
    });
    if stale {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "packages/runtime-crate",
                format!(
                    "the generated crate `{}` is missing or out of date for the runtime packages in prism.lock ({}): run `prism pkg install`",
                    native::GEN_DIR,
                    natives
                        .iter()
                        .map(|n| n.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
            .at(crate::pkg::lock::LOCK_FILE, None, None),
        );
    }
    let w = native::wiring(project.root());
    if !w.dependency || !w.plugin_added {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "packages/runtime-wiring",
                format!(
                    "the game has not opted in to its runtime packages ({}).\n{}",
                    match (w.dependency, w.plugin_added) {
                        (false, false) =>
                            "no `prism_packages` dependency and no `PrismPackagesPlugin`",
                        (false, true) => "no `prism_packages` dependency in Cargo.toml",
                        _ => "`PrismPackagesPlugin` is not added in src/",
                    },
                    native::wiring_hint()
                ),
            )
            .at("Cargo.toml", None, None),
        );
    }
}

fn check_manifest(project: &Project, report: &mut CheckReport) {
    let doc = project.manifest_doc();
    let manifest = project.manifest();
    if manifest.format.is_none() {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "manifest/no-format",
                "no `format` key: add `format = 1` so a newer Studio knows how to read this file",
            )
            .at(MANIFEST_FILE, None, None),
        );
    }
    for key in doc.unknown_keys() {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "manifest/unknown-key",
                format!("unknown key `{}` (a typo?)", key.path),
            )
            .at(MANIFEST_FILE, Some(key.line), Some(key.column)),
        );
    }
    let compat = project.compatibility();
    if let Some(m) = compat.prism {
        report.problems.push(
            Problem::new(
                Severity::Error,
                "manifest/prism-version",
                format!(
                    "project.prism is `{}` but this Studio edits Prism {}: the Studio refuses to open it; run the upgrade assistant",
                    m.project, m.studio
                ),
            )
            .at(MANIFEST_FILE, None, None),
        );
    }
    if let Some(m) = compat.bevy {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "manifest/bevy-version",
                format!(
                    "project.bevy is `{}` but Prism targets Bevy {}",
                    m.project, m.studio
                ),
            )
            .at(MANIFEST_FILE, None, None),
        );
    }
    for (pattern, reason) in project.invalid_ignore_globs() {
        report.problems.push(
            Problem::new(
                Severity::Error,
                "manifest/bad-glob",
                format!("assets.ignore: `{pattern}` is not a valid glob ({reason})"),
            )
            .at(MANIFEST_FILE, None, None),
        );
    }
}

fn check_layout(project: &Project, report: &mut CheckReport) {
    if !project.cargo_toml().is_file() {
        report.problems.push(
            Problem::new(
                Severity::Error,
                "project/no-cargo-toml",
                "a Studio project is a Cargo package, but there is no Cargo.toml next to Prism.toml",
            )
            .at("Cargo.toml", None, None),
        );
    }
    for root in project.asset_roots() {
        if !root.base().is_dir() {
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "assets/root-missing",
                    format!("the asset root `{}` is not a directory", root.name),
                )
                .at(MANIFEST_FILE, None, None),
            );
        }
    }
}

fn check_startup_scene(project: &Project, scan: &Scan, report: &mut CheckReport) {
    let Some(scene) = &project.manifest().project.startup_scene else {
        return;
    };
    match scan.files.get(scene) {
        None => report.problems.push(
            Problem::new(
                Severity::Error,
                "manifest/startup-scene-missing",
                format!("project.startup_scene `{scene}` does not exist in any asset root"),
            )
            .at(MANIFEST_FILE, None, None),
        ),
        Some(f) if f.kind != crate::kind::kinds::SCENE => report.problems.push(
            Problem::new(
                Severity::Error,
                "manifest/startup-scene-invalid",
                format!("project.startup_scene `{scene}` is not a scene (a `.scene.ron` file)"),
            )
            .at(MANIFEST_FILE, None, None),
        ),
        Some(_) => {}
    }
}

/// Catalog problems; returns the reconciliation (for the hints on dangling references).
fn check_catalog(
    project: &Project,
    scan: &Scan,
    report: &mut CheckReport,
) -> Option<Reconciliation> {
    let path = project.catalog_path();
    let shown = relative_to(project.root(), &path);
    if !path.is_file() {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "catalog/missing",
                "there is no catalog: moves made outside the Studio cannot be repaired (`prism check --fix` creates it)",
            )
            .at(shown, None, None),
        );
        return None;
    }
    let catalog = match Catalog::load(&path) {
        Ok(catalog) => catalog,
        Err(Error::Source(e)) => {
            report.problems.push(
                Problem::new(Severity::Error, "catalog/invalid", e.message)
                    .at(shown, e.line, e.column),
            );
            return None;
        }
        Err(Error::NewerFormat {
            found, supported, ..
        }) => {
            report.problems.push(
                Problem::new(
                    Severity::Error,
                    "catalog/newer-format",
                    format!("catalog version {found} is newer than the version {supported} this version understands"),
                )
                .at(shown, None, None),
            );
            return None;
        }
        Err(e) => {
            report
                .problems
                .push(Problem::new(Severity::Error, "catalog/io", e.to_string()));
            return None;
        }
    };
    report.stats.catalog_entries = catalog.len();
    for (path, guids) in catalog.duplicate_paths() {
        report.problems.push(
            Problem::new(
                Severity::Error,
                "catalog/duplicate-path",
                format!(
                    "`{path}` is claimed by {} entries ({}): a bad merge?",
                    guids.len(),
                    guids.join(", ")
                ),
            )
            .at(shown.clone(), None, None),
        );
    }

    let rec = repair::reconcile(&catalog, scan);
    report.stats.vanished = rec.vanished.len();
    report.stats.untracked = rec.untracked.len();
    for v in &rec.vanished {
        let hint = match (&v.auto, v.candidates.first()) {
            (Some(to), _) => {
                format!("it moved to `{to}` (same content): `prism check --fix` repairs it")
            }
            (None, Some(c)) => format!(
                "it may have moved to `{}` ({:?}), pick one: {}",
                c.path,
                c.confidence,
                v.candidates
                    .iter()
                    .map(|c| format!("`{}`", c.path))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            (None, None) => "no file has its content or name: it was deleted (`prism check --fix` drops the entry)".to_string(),
        };
        report.problems.push(
            Problem::new(
                Severity::Error,
                "catalog/vanished",
                format!(
                    "the catalog lists `{}` but the file is gone; {hint}",
                    v.path
                ),
            )
            .at(shown.clone(), None, None),
        );
    }
    if rec.untracked.len() <= UNTRACKED_LISTED {
        for path in &rec.untracked {
            report.problems.push(
                Problem::new(
                    Severity::Warning,
                    "catalog/untracked",
                    format!("`{path}` is not in the catalog (`prism check --fix` adds it)"),
                )
                .at(shown.clone(), None, None),
            );
        }
    } else {
        // a dropped folder of a thousand files is one warning, not a thousand
        let mut folders: std::collections::BTreeMap<&str, usize> = Default::default();
        for path in &rec.untracked {
            let top = path.split_once('/').map_or("(the root)", |(top, _)| top);
            *folders.entry(top).or_default() += 1;
        }
        let list = folders
            .iter()
            .map(|(f, n)| format!("`{f}` ({n})"))
            .collect::<Vec<_>>()
            .join(", ");
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "catalog/untracked",
                format!(
                    "{} assets are not in the catalog, in {list} (`prism check --fix` adds them)",
                    rec.untracked.len()
                ),
            )
            .at(shown.clone(), None, None),
        );
    }
    Some(rec)
}

/// More untracked files than this are reported as one summary warning.
const UNTRACKED_LISTED: usize = 20;

/// The data assets (S9): each must read, its chain must hold (a parent that is there, no loop, one
/// type) and it must say a type. What the type's schema says about the values needs the game's
/// types, which the Studio has and this pure check does not: the Studio's Problems page has those.
fn check_data_assets(
    project: &Project,
    scan: &Scan,
    index: &Index,
    report: &mut CheckReport,
    file_of: &dyn Fn(&str) -> String,
) {
    let loader = crate::data::FsDataLoader { project };
    let dangling = index.dangling();
    for (path, f) in &scan.files {
        if f.kind != crate::kind::kinds::DATA {
            continue;
        }
        let Some(abs) = project.resolve_asset(path) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&abs) else {
            continue;
        };
        for p in crate::data::problems_of(path, &file_of(path), &text, &loader, None, &[]) {
            // a parent that does not exist is already `refs/dangling` on the same line
            if p.code == "data/parent-missing"
                && dangling
                    .iter()
                    .any(|d| &d.from == path && Some(d.reference.line) == p.line)
            {
                continue;
            }
            report.problems.push(p);
        }
    }
}

/// The prefabs (F2): a `.prefab.ron` has one root entity and the Prefab role, and a `.scene.ron`
/// that says it is a prefab should be renamed. Files of installed packages are not the project's
/// to change, so they are left out.
fn check_prefabs(
    project: &Project,
    scan: &Scan,
    report: &mut CheckReport,
    file_of: &dyn Fn(&str) -> String,
) {
    let roots = project.asset_roots();
    let schema = crate::fields::Schema::load(project.root());
    for (path, f) in &scan.files {
        if f.kind != crate::kind::kinds::PREFAB && f.kind != crate::kind::kinds::SCENE {
            continue;
        }
        if roots.get(f.root).is_none_or(|r| r.is_readonly()) {
            continue;
        }
        let Some(abs) = project.resolve_asset(path) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(&abs) else {
            continue;
        };
        report.problems.extend(crate::prefab::problems(
            path,
            &file_of(path),
            &f.kind,
            &text,
        ));
        if let Some(schema) = &schema {
            report
                .problems
                .extend(schema.problems(&file_of(path), &text));
        }
    }
}

fn check_references(
    project: &Project,
    registry: &KindRegistry,
    scan: &Scan,
    index: &Index,
    rec: Option<&Reconciliation>,
    report: &mut CheckReport,
) {
    let roots = project.asset_roots();
    let file_of = |asset_path: &str| {
        let root = scan.files.get(asset_path).map_or(0, |f| f.root);
        match roots.get(root) {
            // the scripts mounted from outside the asset roots: the path already says where
            Some(r) if r.only.is_some() => asset_path.to_string(),
            r => format!(
                "{}/{asset_path}",
                r.map_or("assets", |r| r.name.as_str())
                    .trim_end_matches('/')
            ),
        }
    };
    for d in index.dangling() {
        let r = &d.reference;
        let what = match r.class {
            RefClass::Path => format!("`{}` does not exist", r.target),
            RefClass::Module => format!("the module file `{}` does not exist", r.target),
            RefClass::Symbol => format!("`{}` does not exist", r.target),
        };
        let hint = rec
            .and_then(|rec| rec.vanished.iter().find(|v| v.path == r.target))
            .and_then(|v| match (&v.auto, v.candidates.first()) {
                (Some(to), _) => Some(format!(
                    " (it moved to `{to}`: `prism check --fix` repairs the reference)"
                )),
                (None, Some(c)) => Some(format!(" (maybe `{}`)", c.path)),
                _ => None,
            })
            .unwrap_or_default();
        report.problems.push(
            Problem::new(Severity::Error, "refs/dangling", format!("{what}{hint}")).at(
                file_of(&d.from),
                Some(r.line),
                Some(r.column),
            ),
        );
    }
    check_data_assets(project, scan, index, report, &file_of);
    check_prefabs(project, scan, report, &file_of);
    for (path, message) in index.unreadable() {
        report.problems.push(
            Problem::new(
                Severity::Warning,
                "refs/unreadable",
                format!("its references could not be read: {message}"),
            )
            .at(file_of(path), None, None),
        );
    }
    let unscanned: BTreeMap<_, _> = index.unscanned(registry);
    for (kind, u) in unscanned {
        report.problems.push(Problem::new(
            Severity::Info,
            "refs/not-scanned",
            format!(
                "{} {kind} file{} not scanned for references: {}",
                u.count,
                if u.count == 1 { " was" } else { "s were" },
                u.reason
            ),
        ));
    }
}

fn relative_to(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use super::*;
    use crate::index::tests::put;
    use crate::kind::{KindId, KindSpec, RawRef, ReadContext, ReadError, ReferenceReader, Refs};
    use crate::project::tests::temp_project;

    fn run(project: &Project) -> CheckReport {
        check_path(project.root(), &KindRegistry::builtin())
    }

    fn codes(report: &CheckReport) -> Vec<&str> {
        report.problems.iter().map(|p| p.code.as_str()).collect()
    }

    fn fixed(project: &Project) {
        repair::fix_all(project, &KindRegistry::builtin()).unwrap();
    }

    #[test]
    fn a_script_that_does_not_compile_is_an_error_with_its_place() {
        let (_g, project) = temp_project();
        let dir = project.scripts_root();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("fine.gobo"), "fn two() -> int { 2 }\n").unwrap();
        assert_eq!(check_scripts(&project), []);
        fs::write(dir.join("bad.gobo"), "\nfn f() -> int { nothing_here() }\n").unwrap();
        let found = check_scripts(&project);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].file.as_deref().unwrap().ends_with("bad.gobo"));
        assert_eq!(found[0].line, Some(2));
    }

    #[test]
    fn an_action_is_known_before_the_game_ran() {
        let (_g, project) = temp_project();
        let (dir, map) = (
            project.scripts_root(),
            project.asset_roots()[0].path.join("input"),
        );
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&map).unwrap();
        let host = "module input\n@module(\"input\") enum Action {\n    Fire,\n}\nfn pressed(a: Action) -> bool\n";
        fs::write(dir.join("host.goboi"), host).unwrap();
        let script = "use input::Action\nfn f() -> bool { input::pressed(Action::OpenMap) }\n";
        fs::write(dir.join("a.gobo"), script).unwrap();
        assert_eq!(check_scripts(&project).len(), 1, "no such action anywhere");
        let text = "(actions: [(name: \"fire\", kind: Button, bindings: []), (name: \"open_map\", kind: Button, bindings: [])])";
        fs::write(map.join("game.input.ron"), text).unwrap();
        assert_eq!(check_scripts(&project), []);
    }

    #[test]
    fn a_widget_is_known_before_the_game_ran() {
        let (_g, project) = temp_project();
        let (dir, ui) = (
            project.scripts_root(),
            project.asset_roots()[0].path.join("ui"),
        );
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&ui).unwrap();
        let interface = |ids: &str| {
            let text = format!("{ids}module ui\nfn set_text(node: Entity, text: string)\n");
            current_interface(&project, text)
        };
        assert!(!interface("").contains("enum"));
        let doc = r#"(version: 1, role: Level, name: "HUD", entities: [
            ( id: "hud", name: "HUD", components: { "hud::Hud": () } ),
            ( id: "score", name: "Score", parent: "hud", components: { "UiWidget": ( kind: Text ), "Text": ("0") } ),
            ( id: "_dot", name: "Dot", parent: "hud", components: { "UiWidget": ( kind: Panel ) } ),
            ( id: "continue", name: "Go", parent: "hud", components: { "UiWidget": ( kind: Button ) } ),
        ])"#;
        fs::write(ui.join("hud.ui.ron"), doc).unwrap();
        let want = "@module(\"ui\") enum hud__Hud__nodes {\n    hud,\n    score,\n}";
        assert!(interface("").starts_with(want), "{}", interface(""));
        // one that is older than the document
        let old = "@module(\"ui\") enum hud__Hud__nodes {\n    hud,\n    lives,\n}\n\n";
        assert!(interface(old).starts_with(want), "{}", interface(old));
        assert_eq!(interface(old).matches("enum").count(), 1);
    }

    #[test]
    fn a_style_that_does_nothing_is_said_with_its_line() {
        let (_g, project) = temp_project();
        let ui = project.asset_roots()[0].path.join("ui");
        fs::create_dir_all(&ui).unwrap();
        let sheet = ui.join("theme.style.ron");
        let text = |justify: &str, color: &str| {
            format!(
                "(\n  version: 1,\n  tokens: {{ \"ink\": \"#102030\" }},\n  classes: {{\n    \"bar\": (\n      align_self: center,\n      justify: {justify},\n    ),\n    \"top\": (extends: [\"bar\"], hover: (color: \"{color}\")),\n  }},\n)\n"
            )
        };
        let of_styles = || {
            let all = run(&project).problems;
            (all.into_iter().filter(|p| p.code.starts_with("style/"))).collect::<Vec<_>>()
        };
        fs::write(&sheet, text("\"between\"", "$ink")).unwrap();
        assert_eq!(of_styles(), []);

        fs::write(&sheet, text("\"space_between\"", "$inc")).unwrap();
        let found = of_styles();
        let lines: Vec<_> = found.iter().map(|p| p.line).collect();
        assert_eq!(lines, [Some(7), Some(9)], "{found:#?}");
        assert!(found[0].message.contains("between"), "{found:#?}");
        assert!(found.iter().all(|p| p.severity == Severity::Warning));

        fs::write(&sheet, "(version: 1, colours: {})").unwrap();
        assert_eq!(of_styles()[0].code, "style/invalid");
    }

    #[test]
    fn a_broken_style_sheet_is_one_problem() {
        let (_g, project) = temp_project();
        let ui = project.asset_roots()[0].path.join("ui");
        fs::create_dir_all(&ui).unwrap();
        fs::write(ui.join("theme.style.ron"), "(version: 1, classes: {").unwrap();
        let report = run(&project);
        let errors = report.errors();
        assert_eq!(errors, 1, "{:#?}", report.problems);
    }

    #[test]
    fn a_fresh_project_is_clean() {
        let (_g, project) = temp_project();
        let report = run(&project);
        assert!(report.problems.is_empty(), "{:#?}", report.problems);
        assert!(report.passed(true));
    }

    #[test]
    fn not_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let report = check_path(dir.path(), &KindRegistry::builtin());
        assert_eq!(codes(&report), ["project/not-found"]);
        assert!(!report.passed(false));
        assert!(report.project.is_none());
    }

    #[test]
    fn a_broken_manifest_is_one_problem_with_file_and_line() {
        let (_g, project) = temp_project();
        fs::write(
            project.root().join("Prism.toml"),
            "[project]\nname = \"x\"\n\n[studio]\nedit_world = \"banana\"\n",
        )
        .unwrap();
        let report = run(&project);
        assert_eq!(report.problems.len(), 1);
        let p = &report.problems[0];
        assert_eq!(
            (p.code.as_str(), p.file.as_deref(), p.line),
            ("manifest/invalid", Some("Prism.toml"), Some(5))
        );
        assert!(p.render().starts_with("Prism.toml:5:"), "{}", p.render());
        assert!(p.message.contains("banana"));
    }

    #[test]
    fn manifest_warnings_and_errors() {
        let (_g, project) = temp_project();
        fs::write(
            project.root().join("Prism.toml"),
            "[project]\nname = \"x\"\nprism = \"0.8\"\nbevy = \"0.19\"\nstartup_sene = \"a\"\nstartup_scene = \"scenes/none.scene.ron\"\n\n[assets]\nignore = [\"[\"]\n",
        )
        .unwrap();
        fs::remove_file(project.root().join("Cargo.toml")).unwrap();
        let report = run(&project);
        let mut got = codes(&report);
        got.sort_unstable();
        assert_eq!(
            got,
            [
                "manifest/bad-glob",
                "manifest/bevy-version",
                "manifest/no-format",
                "manifest/prism-version",
                "manifest/startup-scene-missing",
                "manifest/unknown-key",
                "project/no-cargo-toml",
            ]
        );
        let unknown = report
            .problems
            .iter()
            .find(|p| p.code == "manifest/unknown-key")
            .unwrap();
        assert_eq!(unknown.line, Some(5));
        assert_eq!(report.errors(), 4);
        assert!(!report.passed(false));
    }

    #[test]
    fn a_newer_manifest_format_is_reported() {
        let (_g, project) = temp_project();
        fs::write(
            project.root().join("Prism.toml"),
            "format = 5\n[project]\nname = \"x\"\n",
        )
        .unwrap();
        let report = run(&project);
        assert_eq!(codes(&report), ["manifest/newer-format"]);
    }

    #[test]
    fn dangling_references_have_file_line_and_column() {
        let (_g, project) = temp_project();
        put(
            &project,
            "materials/m.mat.ron",
            "(\n    texture: \"textures/gone.png\",\n)\n",
        );
        fixed(&project);
        let report = run(&project);
        assert_eq!(codes(&report), ["refs/dangling"]);
        let p = &report.problems[0];
        assert_eq!(p.file.as_deref(), Some("assets/materials/m.mat.ron"));
        assert_eq!((p.line, p.column), (Some(2), Some(15)));
        assert_eq!(
            p.render(),
            "assets/materials/m.mat.ron:2:15: error[refs/dangling]: `textures/gone.png` does not exist"
        );
        assert_eq!(report.stats.dangling, 1);
        assert_eq!(report.stats.references, 1);
    }

    #[test]
    fn an_external_move_is_explained_and_repairable() {
        let (_g, project) = temp_project();
        put(&project, "textures/moss.png", "bytes");
        put(
            &project,
            "materials/m.mat.ron",
            "(t: \"textures/moss.png\")",
        );
        fixed(&project);
        fs::create_dir_all(project.root().join("assets/textures/stone")).unwrap();
        fs::rename(
            project.root().join("assets/textures/moss.png"),
            project.root().join("assets/textures/stone/moss.png"),
        )
        .unwrap();
        let report = run(&project);
        let mut got = codes(&report);
        got.sort_unstable();
        assert_eq!(got, ["catalog/vanished", "refs/dangling"]);
        for p in &report.problems {
            assert!(
                p.message.contains("textures/stone/moss.png"),
                "{}",
                p.render()
            );
            assert!(p.message.contains("--fix"), "{}", p.render());
        }
        assert_eq!(report.stats.vanished, 1);

        repair::fix_all(&project, &KindRegistry::builtin()).unwrap();
        let report = run(&project);
        assert!(report.problems.is_empty(), "{:#?}", report.problems);
    }

    #[test]
    fn a_dropped_folder_is_one_summary_warning() {
        let (_g, project) = temp_project();
        for i in 0..30 {
            put(&project, &format!("pack/tex{i}.png"), "a");
        }
        let report = run(&project);
        assert_eq!(codes(&report), ["catalog/untracked"]);
        assert!(
            report.problems[0].message.contains("`pack` (30)"),
            "{:?}",
            report.problems
        );
        assert_eq!(report.stats.untracked, 30);
    }

    #[test]
    fn generated_folders_are_not_assets() {
        let (_g, project) = temp_project();
        put(&project, "target/prism/wesl/a.wesl", "x");
        put(&project, "imported_assets/b.png", "x");
        put(&project, "tex/c.png", "x");
        repair::fix_all(&project, &KindRegistry::builtin()).unwrap();
        let catalog = crate::catalog::Catalog::load(&project.catalog_path()).unwrap();
        let paths: Vec<_> = catalog.iter().map(|(_, e)| e.path.clone()).collect();
        assert_eq!(paths, ["tex/c.png"]);
        assert!(run(&project).problems.is_empty());
    }

    #[test]
    fn untracked_assets_are_a_warning_and_a_missing_catalog_too() {
        let (_g, project) = temp_project();
        put(&project, "textures/a.png", "a");
        let report = run(&project);
        assert_eq!(codes(&report), ["catalog/untracked"]);
        assert!(report.passed(false), "warnings do not fail");
        assert!(!report.passed(true), "--strict does");

        fs::rename(
            project.root().join("assets/catalog.ron"),
            project.root().join("catalog.bak"),
        )
        .unwrap();
        let report = run(&project);
        assert_eq!(codes(&report), ["catalog/missing"]);
    }

    #[test]
    fn a_broken_catalog_is_an_error_with_a_position() {
        let (_g, project) = temp_project();
        fs::write(
            project.catalog_path(),
            "(\n  version: 1,\n  assets: { \"a\": ( path: 3 ) },\n)",
        )
        .unwrap();
        let report = run(&project);
        assert_eq!(codes(&report), ["catalog/invalid"]);
        let p = &report.problems[0];
        assert_eq!(
            (p.file.as_deref(), p.line),
            (Some("assets/catalog.ron"), Some(3))
        );
    }

    #[test]
    fn duplicate_catalog_paths_are_an_error() {
        let (_g, project) = temp_project();
        put(&project, "a.mat.ron", "()");
        fs::write(
            project.catalog_path(),
            "(version: 1, assets: {\n\"aaaa-0001\": ( path: \"a.mat.ron\", kind: Material, hash: \"h\" ),\n\"aaaa-0002\": ( path: \"a.mat.ron\", kind: Material, hash: \"h\" ),\n})",
        )
        .unwrap();
        assert!(codes(&run(&project)).contains(&"catalog/duplicate-path"));
    }

    #[test]
    fn unscanned_kinds_are_an_info_and_never_fail() {
        let (_g, project) = temp_project();
        put(&project, "graphs/nodes/dissolve.wesl", "");
        fixed(&project);
        let report = run(&project);
        assert_eq!(codes(&report), ["refs/not-scanned"]);
        assert_eq!(report.problems[0].severity, Severity::Info);
        assert!(
            report.problems[0]
                .message
                .contains("1 Shader file was not scanned")
        );
        assert!(report.passed(true));
    }

    struct FakeReader;
    impl ReferenceReader for FakeReader {
        fn references(&self, ctx: &ReadContext<'_>) -> Result<Vec<RawRef>, ReadError> {
            Ok(ctx
                .text
                .lines()
                .filter_map(|l| l.strip_prefix("needs: "))
                .map(|t| {
                    let start = ctx.text.find(t).unwrap();
                    RawRef {
                        target: t.to_string(),
                        span: start..start + t.len(),
                        class: RefClass::Path,
                    }
                })
                .collect())
        }
    }

    #[test]
    fn extension_kinds_are_checked_like_built_in_ones() {
        let (_g, project) = temp_project();
        put(&project, "a.fake", "needs: nowhere.fake\n");
        let mut reg = KindRegistry::builtin();
        reg.register(KindSpec::new(
            KindId::new("Fake"),
            &[".fake"],
            Refs::Reader(Arc::new(FakeReader)),
        ));
        repair::fix_all(&project, &reg).unwrap();
        let report = check_path(project.root(), &reg);
        assert_eq!(codes(&report), ["refs/dangling"]);
        assert_eq!(report.problems[0].file.as_deref(), Some("assets/a.fake"));
    }

    #[test]
    fn the_json_shape_is_stable() {
        let (_g, project) = temp_project();
        put(&project, "m.mat.ron", "(t: \"x.png\")");
        fixed(&project);
        let json = serde_json::to_value(run(&project)).unwrap();
        assert_eq!(json["problems"][0]["severity"], "error");
        assert_eq!(json["problems"][0]["code"], "refs/dangling");
        assert_eq!(json["problems"][0]["file"], "assets/m.mat.ron");
        assert_eq!(json["problems"][0]["line"], 1);
        assert_eq!(json["stats"]["dangling"], 1);
        assert!(json["project"].is_string());
    }
}
