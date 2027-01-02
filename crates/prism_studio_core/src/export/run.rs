//! The export pipeline on a background thread (S14): events, cancel, the five stages.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::bundle::{self, PlistInfo};
use super::plan::Item;
use super::{Validation, human_bytes};
use crate::build::{BuildEvent, BuildRunner, BuildState, CargoOptions, Outcome};
use crate::check::{Problem, Severity};
use crate::kind::KindRegistry;
use crate::project::Project;
use crate::wake::Waker;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Check,
    Cook,
    Compile,
    Package,
    Report,
}

impl Stage {
    pub const ALL: [Stage; 5] = [
        Stage::Check,
        Stage::Cook,
        Stage::Compile,
        Stage::Package,
        Stage::Report,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Stage::Check => "Check",
            Stage::Cook => "Cook",
            Stage::Compile => "Compile",
            Stage::Package => "Package",
            Stage::Report => "Report",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LogLine {
    pub level: LogLevel,
    pub text: String,
}

/// What to export and how.
#[derive(Clone, Debug)]
pub struct ExportOptions {
    /// The build profile (`[targets.<name>]`): `release`, `debug`, …
    pub target: String,
    /// Where the `.app` goes (default `<project>/dist/<target>`).
    pub out: Option<PathBuf>,
    /// Also write `<title>-<version>-<build>-<platform>.zip`.
    pub zip: bool,
    /// Drop the assets nothing references (default on).
    pub prune: bool,
    /// The build number to write (default: `[export] build`, or 1).
    pub build: Option<u32>,
    /// The version to write (default: `[export] version`, else Cargo's).
    pub version: Option<String>,
    /// `CARGO_TARGET_DIR` of the build.
    pub target_dir: Option<PathBuf>,
    /// The `cargo` to run.
    pub cargo: Option<PathBuf>,
    /// Environment for the Cargo build.
    pub env: Vec<(String, String)>,
    /// Stop after the first stage and report the plan.
    pub dry_run: bool,
    /// Package this binary instead of building (tests, and a build done elsewhere).
    pub prebuilt: Option<PathBuf>,
    /// The platform asked for (`windows-x86_64`): anything but the host fails with the cross-compile note.
    pub platform: Option<String>,
    /// Strip the symbols of the bundled binary (default: `[export] strip`, which is on).
    pub strip: Option<bool>,
    pub wake: Option<Waker>,
}

impl ExportOptions {
    pub fn new(target: &str) -> Self {
        Self {
            target: target.to_string(),
            out: None,
            zip: false,
            prune: true,
            build: None,
            version: None,
            target_dir: None,
            cargo: None,
            env: Vec::new(),
            dry_run: false,
            prebuilt: None,
            platform: None,
            strip: None,
            wake: None,
        }
    }
}

/// What the report says (also written as JSON next to the bundle).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ExportReport {
    pub title: String,
    pub version: String,
    pub build: u32,
    pub target: String,
    pub platform: String,
    /// The binary in the bundle (after stripping, if it was).
    pub binary_bytes: u64,
    /// The binary as Cargo built it, before stripping (0 when nothing was stripped).
    pub binary_bytes_built: u64,
    pub stripped: bool,
    pub bundle_bytes: u64,
    pub zip_bytes: Option<u64>,
    pub kept: usize,
    pub kept_bytes: u64,
    pub by_kind: BTreeMap<String, (usize, u64)>,
    pub dropped: Vec<Item>,
    pub dropped_bytes: u64,
    pub scripts_files: usize,
    pub scripts_bytes: u64,
    pub warnings: Vec<String>,
    /// `(stage, seconds)`.
    pub timings: Vec<(String, f64)>,
    /// The binary was searched for the Studio's link and has none.
    pub studio_free: bool,
}

impl ExportReport {
    /// The report as text, for the console and the Export panel.
    pub fn render(&self) -> String {
        let mut o = String::new();
        o.push_str(&format!(
            "{} {} (build {}) · {} · profile {}\n",
            self.title, self.version, self.build, self.platform, self.target
        ));
        if self.bundle_bytes > 0 {
            let binary = if self.stripped {
                format!(
                    "{}, stripped from {}",
                    human_bytes(self.binary_bytes),
                    human_bytes(self.binary_bytes_built)
                )
            } else {
                format!("{}, not stripped", human_bytes(self.binary_bytes))
            };
            o.push_str(&format!(
                "bundle {} (binary {binary}, ",
                human_bytes(self.bundle_bytes)
            ));
        } else {
            o.push_str("plan (");
        }
        o.push_str(&format!(
            "assets {} in {} files, scripts {} in {} files){}\n",
            human_bytes(self.kept_bytes),
            self.kept,
            human_bytes(self.scripts_bytes),
            self.scripts_files,
            self.zip_bytes
                .map(|z| format!(", zip {}", human_bytes(z)))
                .unwrap_or_default()
        ));
        o.push_str("\nassets by kind:\n");
        let mut kinds: Vec<_> = self.by_kind.iter().collect();
        kinds.sort_by_key(|(_, (_, b))| std::cmp::Reverse(*b));
        for (k, (n, b)) in kinds {
            o.push_str(&format!("  {k:<14} {n:>4} files  {:>9}\n", human_bytes(*b)));
        }
        o.push_str(&format!(
            "\ndropped {} files, {}:\n",
            self.dropped.len(),
            human_bytes(self.dropped_bytes)
        ));
        for d in &self.dropped {
            o.push_str(&format!(
                "  {}  ({}, {})\n",
                d.path,
                human_bytes(d.size),
                d.reason
            ));
        }
        if !self.warnings.is_empty() {
            o.push_str("\nwarnings:\n");
            for w in &self.warnings {
                o.push_str(&format!("  {w}\n"));
            }
        }
        o.push_str("\ntimings:");
        for (s, t) in &self.timings {
            o.push_str(&format!(" {s} {t:.1}s"));
        }
        o.push_str(&format!(
            "\nthe Studio's link is {} the binary\n",
            if self.studio_free { "not in" } else { "IN (!)" }
        ));
        o
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOutput {
    pub app: PathBuf,
    pub zip: Option<PathBuf>,
    pub report: ExportReport,
    pub report_json: PathBuf,
    pub report_txt: PathBuf,
    pub version: String,
    pub build: u32,
    /// The binary inside the bundle.
    pub binary: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExportOutcome {
    Success(Box<ExportOutput>),
    /// `dry_run`: the plan, nothing built.
    Planned(Box<ExportReport>),
    /// Errors of the first stage (they are in the state's problems).
    Blocked,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub enum ExportEvent {
    Stage(Stage),
    Log(LogLine),
    Problems(Vec<Problem>),
    /// Cargo's events during the Compile stage.
    Build(Box<BuildEvent>),
    /// Files copied of a total (Cook).
    Progress {
        done: usize,
        total: usize,
    },
    /// Always the last.
    Finished(Box<ExportOutcome>),
}

/// What a panel renders: fold every event into it.
#[derive(Clone, Debug)]
pub struct ExportState {
    pub stage: Option<Stage>,
    pub done: Vec<(Stage, Duration)>,
    pub log: Vec<LogLine>,
    pub problems: Vec<Problem>,
    pub build: BuildState,
    pub copied: (usize, usize),
    pub outcome: Option<ExportOutcome>,
    pub started: Instant,
    stage_started: Instant,
}

impl Default for ExportState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            stage: None,
            done: Vec::new(),
            log: Vec::new(),
            problems: Vec::new(),
            build: BuildState::default(),
            copied: (0, 0),
            outcome: None,
            started: now,
            stage_started: now,
        }
    }
}

impl ExportState {
    pub fn apply(&mut self, e: &ExportEvent) {
        match e {
            ExportEvent::Stage(s) => {
                if let Some(prev) = self.stage {
                    self.done.push((prev, self.stage_started.elapsed()));
                }
                self.stage = Some(*s);
                self.stage_started = Instant::now();
            }
            ExportEvent::Log(l) => self.log.push(l.clone()),
            ExportEvent::Problems(p) => self.problems = p.clone(),
            ExportEvent::Build(b) => self.build.apply(b),
            ExportEvent::Progress { done, total } => self.copied = (*done, *total),
            ExportEvent::Finished(o) => {
                if let Some(prev) = self.stage {
                    self.done.push((prev, self.stage_started.elapsed()));
                }
                self.outcome = Some((**o).clone());
            }
        }
    }

    pub fn running(&self) -> bool {
        self.outcome.is_none()
    }

    pub fn succeeded(&self) -> bool {
        matches!(self.outcome, Some(ExportOutcome::Success(_)))
    }

    pub fn output(&self) -> Option<&ExportOutput> {
        match &self.outcome {
            Some(ExportOutcome::Success(o)) => Some(o),
            _ => None,
        }
    }

    /// 0..1 over the five stages; Compile uses Cargo's own progress.
    pub fn fraction(&self) -> f32 {
        let Some(stage) = self.stage else { return 0.0 };
        if self.outcome.is_some() {
            return 1.0;
        }
        let within = match stage {
            Stage::Compile => self.build.progress.fraction().unwrap_or(0.0),
            Stage::Cook if self.copied.1 > 0 => self.copied.0 as f32 / self.copied.1 as f32,
            _ => 0.0,
        };
        // Compile is most of the time
        let (from, span) = match stage {
            Stage::Check => (0.0, 0.05),
            Stage::Cook => (0.05, 0.05),
            Stage::Compile => (0.10, 0.80),
            Stage::Package => (0.90, 0.08),
            Stage::Report => (0.98, 0.02),
        };
        (from + span * within).clamp(0.0, 1.0)
    }
}

pub struct ExportHandle {
    rx: Receiver<ExportEvent>,
    cancel: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ExportHandle {
    pub fn events(&self) -> &Receiver<ExportEvent> {
        &self.rx
    }

    /// Stops the build and removes the partial bundle. The outcome arrives as an event.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::SeqCst)
    }

    /// Block until it ends.
    pub fn wait(mut self) -> ExportState {
        let mut state = ExportState::default();
        for e in self.rx.iter() {
            state.apply(&e);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        state
    }
}

impl Drop for ExportHandle {
    fn drop(&mut self) {
        if !self.is_finished() {
            self.cancel();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Ctx {
    tx: Sender<ExportEvent>,
    cancel: Arc<AtomicBool>,
    wake: Option<Waker>,
}

impl Ctx {
    fn send(&self, e: ExportEvent) {
        let _ = self.tx.send(e);
        if let Some(w) = &self.wake {
            w.wake();
        }
    }

    fn log(&self, level: LogLevel, text: impl Into<String>) {
        self.send(ExportEvent::Log(LogLine {
            level,
            text: text.into(),
        }));
    }

    fn info(&self, text: impl Into<String>) {
        self.log(LogLevel::Info, text);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Start an export. `registry` builds on the thread (the builtin kinds).
pub fn start(project: Project, options: ExportOptions) -> ExportHandle {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let ctx = Ctx {
        tx,
        cancel: cancel.clone(),
        wake: options.wake.clone(),
    };
    let done = finished.clone();
    let thread = thread::spawn(move || {
        let outcome = pipeline(&project, &options, &ctx);
        done.store(true, Ordering::SeqCst);
        ctx.send(ExportEvent::Finished(Box::new(outcome)));
    });
    ExportHandle {
        rx,
        cancel,
        finished,
        thread: Some(thread),
    }
}

fn find_in_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    let first = needle[0];
    let mut i = 0;
    while let Some(p) = hay[i..hay.len() - needle.len() + 1]
        .iter()
        .position(|b| *b == first)
    {
        let at = i + p;
        if &hay[at..at + needle.len()] == needle {
            return true;
        }
        i = at + 1;
    }
    false
}

/// Whether the binary carries the Studio's link (its crate name is in every build that links it).
pub fn binary_has_studio_link(binary: &Path) -> std::io::Result<bool> {
    let bytes = fs::read(binary)?;
    Ok(find_in_bytes(&bytes, b"prism_studio_link"))
}

struct Timer(Vec<(String, f64)>, Instant);

impl Timer {
    fn lap(&mut self, name: &str) {
        self.0
            .push((name.to_string(), self.1.elapsed().as_secs_f64()));
        self.1 = Instant::now();
    }
}

fn pipeline(project: &Project, o: &ExportOptions, ctx: &Ctx) -> ExportOutcome {
    let mut timer = Timer(Vec::new(), Instant::now());
    // ---- 1 Check
    ctx.send(ExportEvent::Stage(Stage::Check));
    // the platform being packaged: the host's, or (with a binary built elsewhere) another one
    let platform = o.platform.clone().unwrap_or_else(super::host_platform);
    let Some(os) = super::Os::of(&platform) else {
        return ExportOutcome::Failed(format!(
            "unknown platform `{platform}` (windows-x86_64, linux-x86_64, macos-aarch64, web, android)"
        ));
    };
    // the web and a phone are built from any host (a Rust target like any other)
    if !os.is_cross() && platform != super::host_platform() && o.prebuilt.is_none() {
        let why = super::NOT_YET
            .iter()
            .find(|(n, _)| *n == platform)
            .map_or("is not a platform known to the export", |(_, w)| *w);
        return ExportOutcome::Failed(format!(
            "{platform} is not supported yet from here: it {why}; this machine builds {}",
            super::host_platform()
        ));
    }
    // the web needs wasm-bindgen (of the game's version): say so before a long compile
    if os == super::Os::Web && o.prebuilt.is_none() && !o.dry_run {
        let lock = fs::read_to_string(project.root().join("Cargo.lock")).unwrap_or_default();
        if let Err(e) =
            super::web::find_bindgen(super::web::locked_bindgen_version(&lock).as_deref())
        {
            return ExportOutcome::Failed(e);
        }
    }
    // a phone needs Google's tools: the same
    let android = if os == super::Os::Android && !o.dry_run {
        match super::android::find_tools() {
            Ok(t) => Some(t),
            Err(e) => return ExportOutcome::Failed(e),
        }
    } else {
        None
    };
    let registry = KindRegistry::builtin();
    ctx.info(format!("checking the project for `{}`…", o.target));
    let v = super::validate(project, &registry, &o.target, o.prune);
    ctx.send(ExportEvent::Problems(v.problems.clone()));
    for p in v.problems.iter().filter(|p| p.severity != Severity::Info) {
        ctx.log(
            if p.severity == Severity::Error {
                LogLevel::Error
            } else {
                LogLevel::Warn
            },
            p.render(),
        );
    }
    ctx.info(format!(
        "check: {} errors, {} warnings; {} assets ship, {} dropped ({})",
        v.errors(),
        v.warnings(),
        v.plan.kept.len(),
        v.plan.dropped.len(),
        human_bytes(v.plan.dropped_bytes())
    ));
    timer.lap("check");
    if v.blocked() {
        ctx.log(LogLevel::Error, "export blocked: fix the errors above");
        return ExportOutcome::Blocked;
    }
    let Some(profile) = v.profile.clone() else {
        return ExportOutcome::Blocked;
    };
    let mut settings = v.settings.clone();
    if let Some(b) = o.build {
        settings.build = b;
    }
    if let Some(version) = &o.version {
        settings.version = version.clone();
    }
    let mut report = ExportReport {
        title: settings.title.clone(),
        version: settings.version.clone(),
        build: settings.build,
        target: o.target.clone(),
        platform: platform.clone(),
        kept: v.plan.kept.len(),
        kept_bytes: v.plan.kept_bytes(),
        by_kind: v.plan.kept_by_kind(),
        dropped: v.plan.dropped.clone(),
        dropped_bytes: v.plan.dropped_bytes(),
        scripts_files: v.scripts.0,
        scripts_bytes: v.scripts.1,
        warnings: v
            .problems
            .iter()
            .filter(|p| p.severity == Severity::Warning)
            .map(Problem::render)
            .collect(),
        ..ExportReport::default()
    };
    if let Some(s) = o.strip {
        settings.strip = s;
    }
    if o.dry_run {
        return ExportOutcome::Planned(Box::new(report));
    }
    if ctx.cancelled() {
        return ExportOutcome::Cancelled;
    }

    let out = o
        .out
        .clone()
        .unwrap_or_else(|| super::default_out(project, &o.target));
    let app = bundle::bundle_dir(&out, &settings.title, os);
    let tmp = out.join(format!(".{}.app.partial", settings.title));
    let cleanup = |tmp: &Path| {
        let _ = fs::remove_dir_all(tmp);
    };
    if let Err(e) = fs::create_dir_all(&out) {
        return ExportOutcome::Failed(format!("{}: {e}", out.display()));
    }
    cleanup(&tmp);
    let resources = bundle::resources_dir(&tmp, os);
    let macos = bundle::binary_dir(&tmp, os);

    // ---- 2 Cook
    ctx.send(ExportEvent::Stage(Stage::Cook));
    if let Err(e) = cook(project, &v, &resources, ctx) {
        cleanup(&tmp);
        return e;
    }
    // the web and a phone: the text files the Gobo plugins read go into the binary (`GOBO_PACK`)
    let mut o = o.clone();
    if os.is_cross() {
        let pack_file = out.join(format!(".{}.gobo.pack", settings.title));
        match super::web::pack(&tmp).and_then(|(blob, n)| fs::write(&pack_file, blob).map(|()| n)) {
            Ok(n) => ctx.info(format!("{n} text files packed into the binary")),
            Err(e) => {
                cleanup(&tmp);
                return ExportOutcome::Failed(format!("the pack of the text files: {e}"));
            }
        }
        // the scripts are in the pack; they are not files of the game as well
        let _ = fs::remove_dir_all(tmp.join("scripts"));
        o.env
            .push(("GOBO_PACK".into(), pack_file.to_string_lossy().into_owned()));
    }
    if let Some(tools) = &android {
        match tools.cargo_env() {
            Ok(env) => o.env.extend(env),
            Err(e) => {
                cleanup(&tmp);
                return ExportOutcome::Failed(e);
            }
        }
    }
    let o = &o;
    timer.lap("cook");

    // ---- 3 Compile
    ctx.send(ExportEvent::Stage(Stage::Compile));
    let binary = match &o.prebuilt {
        Some(b) => {
            ctx.info(format!("using the binary {}", b.display()));
            b.clone()
        }
        None => match compile(project, o, &profile, &settings.bin, os, ctx) {
            Ok(b) => b,
            Err(e) => {
                cleanup(&tmp);
                return e;
            }
        },
    };
    timer.lap("compile");

    // ---- 4 Package
    ctx.send(ExportEvent::Stage(Stage::Package));
    match binary_has_studio_link(&binary) {
        Ok(false) => report.studio_free = true,
        Ok(true) => {
            cleanup(&tmp);
            return ExportOutcome::Failed(format!(
                "{} carries the Studio's link (`prism_studio_link`): the `studio` feature must not be on in an export. Check `[features] default` and the profile's features",
                binary.display()
            ));
        }
        Err(e) => {
            cleanup(&tmp);
            return ExportOutcome::Failed(format!("{}: {e}", binary.display()));
        }
    }
    report.binary_bytes = fs::metadata(&binary).map_or(0, |m| m.len());
    let result = if os == super::Os::Web {
        package_web(project, &tmp, &binary, &settings, &v, &report, ctx)
    } else if let Some(tools) = &android {
        package_android(project, tools, &tmp, &binary, &settings, &v, &report, ctx)
    } else {
        package(
            &tmp, &macos, &resources, &binary, &settings, &v, &report, os, ctx,
        )
    };
    match result {
        Err(e) => {
            cleanup(&tmp);
            return e;
        }
        Ok(stripped) => {
            report.stripped = stripped;
            report.binary_bytes_built = report.binary_bytes;
        }
    }
    if ctx.cancelled() {
        cleanup(&tmp);
        return ExportOutcome::Cancelled;
    }
    let _ = fs::remove_dir_all(&app);
    if let Err(e) = fs::rename(&tmp, &app) {
        cleanup(&tmp);
        return ExportOutcome::Failed(format!("{}: {e}", app.display()));
    }
    if os == super::Os::Mac
        && cfg!(target_os = "macos")
        && let Err(e) = bundle::sign_adhoc(&app)
    {
        ctx.log(LogLevel::Warn, format!("not signed: {e}"));
        report
            .warnings
            .push(format!("the bundle is not signed: {e}"));
    }
    report.bundle_bytes = bundle::dir_bytes(&app);
    // what is in the bundle now (stripped, and signed)
    let exe_name = if os == super::Os::Web {
        format!("{}_bg.wasm", settings.bin)
    } else if os == super::Os::Android {
        format!("{}.apk", super::android::file_stem(&settings))
    } else {
        os.exe_name(&settings.bin)
    };
    report.binary_bytes = fs::metadata(bundle::binary_dir(&app, os).join(&exe_name))
        .map_or(report.binary_bytes, |m| m.len());
    if report.stripped {
        ctx.info(format!(
            "stripped the binary: {} → {}",
            human_bytes(report.binary_bytes_built),
            human_bytes(report.binary_bytes)
        ));
    }
    let mut zip = None;
    if o.zip {
        let name = format!(
            "{}-{}-{}-{}.{}",
            settings.title.replace(' ', "-"),
            settings.version,
            settings.build,
            platform,
            bundle::archive_ext(os)
        );
        let path = out.join(name);
        ctx.info(format!("zipping to {}", path.display()));
        let zipped = if os.is_cross() {
            super::web::zip_contents(&app, &path)
        } else {
            bundle::zip(&app, &path)
        };
        match zipped {
            Ok(()) => {
                report.zip_bytes = fs::metadata(&path).ok().map(|m| m.len());
                zip = Some(path);
            }
            Err(e) => {
                return ExportOutcome::Failed(format!("zip failed: {e}"));
            }
        }
    }
    timer.lap("package");

    // ---- 5 Report
    ctx.send(ExportEvent::Stage(Stage::Report));
    timer.lap("report");
    report.timings = timer.0.clone();
    let base = settings.title.replace(' ', "-");
    let report_json = out.join(format!("{base}-report.json"));
    let report_txt = out.join(format!("{base}-report.txt"));
    let _ = fs::write(
        &report_json,
        serde_json::to_string_pretty(&report).unwrap_or_default(),
    );
    let _ = fs::write(&report_txt, report.render());
    ctx.info(format!(
        "exported {} ({})",
        app.display(),
        human_bytes(report.bundle_bytes)
    ));
    let binary_in_bundle = bundle::binary_dir(&app, os).join(&exe_name);
    let _ = super::builds::append(
        &out,
        super::builds::Record {
            title: settings.title.clone(),
            version: settings.version.clone(),
            build: settings.build,
            profile: o.target.clone(),
            app: app
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            zip: zip
                .as_ref()
                .and_then(|z| z.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
            bundle_bytes: report.bundle_bytes,
            zip_bytes: report.zip_bytes,
            binary_bytes: report.binary_bytes,
            stripped: report.stripped,
            at: 0,
        },
    );
    ExportOutcome::Success(Box::new(ExportOutput {
        app,
        zip,
        report,
        report_json,
        report_txt,
        version: settings.version,
        build: settings.build,
        binary: binary_in_bundle,
    }))
}

/// Stage stages the files: the assets of the plan, laid out as in the project, and the scripts.
fn cook(
    project: &Project,
    v: &Validation,
    resources: &Path,
    ctx: &Ctx,
) -> Result<(), ExportOutcome> {
    let roots = project.asset_roots();
    let total = v.plan.kept.len();
    ctx.info(format!(
        "cook: {total} assets, {} scripts (source)",
        v.scripts.0
    ));
    for (n, item) in v.plan.kept.iter().enumerate() {
        if ctx.cancelled() {
            return Err(ExportOutcome::Cancelled);
        }
        let root_name = v.root_of.get(&item.path).cloned().unwrap_or_default();
        let Some(root) = roots.iter().find(|r| r.name == root_name) else {
            continue;
        };
        let from = root.file(&item.path);
        let to = resources.join(&root.name).join(&item.path);
        let fail = |e: std::io::Error| ExportOutcome::Failed(format!("{}: {e}", from.display()));
        fs::create_dir_all(to.parent().unwrap_or(resources)).map_err(fail)?;
        fs::copy(&from, &to).map_err(fail)?;
        if n % 25 == 0 || n + 1 == total {
            ctx.send(ExportEvent::Progress { done: n + 1, total });
        }
    }
    let scripts = project.scripts_root();
    if scripts.is_dir() {
        let rel = scripts.strip_prefix(project.root()).unwrap_or(&scripts);
        let dst = resources.join(rel);
        let cancel = || ctx.cancelled();
        match bundle::copy_tree(&scripts, &dst, &super::script_skipped, &cancel) {
            Ok((n, b)) => ctx.info(format!("scripts: {n} files, {}", human_bytes(b))),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                return Err(ExportOutcome::Cancelled);
            }
            Err(e) => {
                return Err(ExportOutcome::Failed(format!("{}: {e}", scripts.display())));
            }
        }
    }
    Ok(())
}

/// Stage 3: `cargo build`; returns the binary.
fn compile(
    project: &Project,
    o: &ExportOptions,
    profile: &super::BuildProfile,
    bin: &str,
    os: super::Os,
    ctx: &Ctx,
) -> Result<PathBuf, ExportOutcome> {
    let cargo = super::cargo_info(project).map_err(ExportOutcome::Failed)?;
    let mut opts = CargoOptions::build();
    opts.profile = Some(profile.cargo_profile.clone());
    opts.bin = Some(bin.to_string());
    opts.target_dir = o.target_dir.clone();
    opts.cargo = o.cargo.clone();
    opts.env = o.env.clone();
    if os == super::Os::Web {
        opts.extra_args
            .extend(["--target".to_string(), super::web::TARGET.to_string()]);
    }
    let mut dir = project.root().to_path_buf();
    if os == super::Os::Android {
        opts.extra_args
            .extend(["--target".to_string(), super::android::TARGET.to_string()]);
        // the manifest is not the game's, its target folder is
        opts.bin = None;
        opts.target_dir = opts
            .target_dir
            .or_else(|| std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from))
            .or_else(|| Some(project.root().join("target")));
        dir = android_manifest(project).map_err(ExportOutcome::Failed)?;
    }
    // the `studio` feature never ships, even when the game makes it a default
    let mut features = profile.features.clone();
    if cargo
        .default_features
        .iter()
        .any(|f| super::is_studio_feature(f))
    {
        opts.no_default_features = true;
        features.extend(
            cargo
                .default_features
                .iter()
                .filter(|f| !super::is_studio_feature(f))
                .cloned(),
        );
    }
    features.sort();
    features.dedup();
    opts.features = features;
    let handle = BuildRunner::spawn_in(&dir, opts)
        .map_err(|e| ExportOutcome::Failed(format!("cannot run cargo: {e}")))?;
    let mut state = BuildState::default();
    loop {
        if ctx.cancelled() {
            handle.cancel();
        }
        match handle.events().recv_timeout(Duration::from_millis(100)) {
            Ok(ev) => {
                state.apply(&ev);
                let last = matches!(ev, BuildEvent::Finished(_));
                ctx.send(ExportEvent::Build(Box::new(ev)));
                if last {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let outcome = state.finished.as_ref().map(|f| f.outcome);
    match outcome {
        Some(Outcome::Success) => {}
        Some(Outcome::Cancelled) => return Err(ExportOutcome::Cancelled),
        _ => {
            // what Cargo said last: a failure before the compiler runs (a bad path dependency) has no diagnostic
            let tail: Vec<&str> = state
                .output
                .iter()
                .map(|(_, l)| l.trim())
                .filter(|l| !l.is_empty())
                .rev()
                .take(6)
                .collect();
            let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
            return Err(ExportOutcome::Failed(format!(
                "cargo build failed ({} errors){}{tail}",
                state.errors(),
                if tail.is_empty() { "" } else { ":\n" },
            )));
        }
    }
    let libraries = state
        .artifacts
        .iter()
        .filter(|a| os == super::Os::Android && a.target == super::android::LIB)
        .flat_map(|a| a.filenames.iter().map(PathBuf::as_path));
    let bin_path = state
        .executables()
        .chain(libraries)
        .find(|p| p.file_name().is_some_and(|n| *n == *os.exe_name(bin)))
        .map(Path::to_path_buf);
    bin_path.ok_or_else(|| ExportOutcome::Failed(format!("cargo built no binary named `{bin}`")))
}

/// The manifest the Android library is built from, beside the game's lock file; returns its folder.
fn android_manifest(project: &Project) -> Result<PathBuf, String> {
    let path = project.cargo_toml();
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = {
        let small = project.manifest().export.android.small.unwrap_or(true);
        super::android::cargo_manifest(project.root(), &text, small)?
    };
    let dir = project.root().join(super::android::GEN_DIR);
    let fail = |e: std::io::Error| format!("{}: {e}", dir.display());
    fs::create_dir_all(&dir).map_err(fail)?;
    fs::write(dir.join("Cargo.toml"), text).map_err(fail)?;
    // the same versions as on this computer
    let lock = project.root().join("Cargo.lock");
    if lock.is_file() {
        fs::copy(lock, dir.join("Cargo.lock")).map_err(fail)?;
    }
    Ok(dir)
}

/// Stage 4 for a phone: the APK; what was staged is in it, so it does not stay beside it.
#[allow(clippy::too_many_arguments)]
fn package_android(
    project: &Project,
    tools: &super::android::Tools,
    dir: &Path,
    library: &Path,
    s: &super::Settings,
    v: &Validation,
    report: &ExportReport,
    ctx: &Ctx,
) -> Result<bool, ExportOutcome> {
    let fail =
        |what: &str, e: &dyn std::fmt::Display| ExportOutcome::Failed(format!("{what}: {e}"));
    let home = crate::pkg::registry::home_dir()
        .ok_or_else(|| ExportOutcome::Failed("no home folder for Gradle".into()))?;
    let work = project.root().join("target/android");
    // a folder Gradle can look at again: the staged one has another name every time it is moved
    let assets = work.join("assets");
    let _ = fs::remove_dir_all(&assets);
    fs::create_dir_all(&work).map_err(|e| fail("the Gradle project", &e))?;
    let staged = dir.join("assets");
    fs::create_dir_all(&staged).map_err(|e| fail("assets", &e))?;
    bundle::copy_tree(&staged, &assets, &|_| false, &|| ctx.cancelled())
        .map_err(|e| fail("assets", &e))?;
    fs::remove_dir_all(dir).map_err(|e| fail("the staged files", &e))?;
    let natives = crate::pkg::native::native_packages(project.packages())
        .map_err(|e| fail("the packages", &e))?;
    // Android takes a PNG; the icon can be the `.icns` the Studio made of one
    let s = &super::Settings {
        icon: s
            .icon
            .as_ref()
            .and_then(|i| super::fields::icon_preview(project, &i.to_string_lossy())),
        ..s.clone()
    };
    let extras = super::android::Extras::of(&natives, &project.manifest().export.android.meta_data);
    let (_, own_key) = super::android::package(
        tools,
        &super::android::App {
            settings: s,
            extras: &extras,
            library,
            assets: &assets,
            work: &work,
            out: dir,
            orientation: project.manifest().export.android.orientation.as_deref(),
        },
        &home,
        &|line| ctx.info(line),
    )
    .map_err(ExportOutcome::Failed)?;
    if !own_key {
        ctx.info("signed with the debug key: for trying it, not for the Play Store");
    }
    write_export_manifest(dir, s, v, report)?;
    Ok(false)
}

/// `prism-export.json`: what was exported.
fn write_export_manifest(
    dir: &Path,
    s: &super::Settings,
    v: &Validation,
    report: &ExportReport,
) -> Result<(), ExportOutcome> {
    let manifest = serde_json::json!({
        "title": s.title,
        "version": s.version,
        "build": s.build,
        "target": report.target,
        "platform": report.platform,
        "author": s.author,
        "description": s.description,
        "assets": v.plan.kept.len(),
        "dropped": v.plan.dropped.len(),
    });
    fs::write(
        dir.join("prism-export.json"),
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|e| ExportOutcome::Failed(format!("prism-export.json: {e}")))?;
    Ok(())
}

/// Stage 4 for the web: wasm-bindgen's output and `index.html` beside the staged `assets/`.
fn package_web(
    project: &Project,
    dir: &Path,
    wasm: &Path,
    s: &super::Settings,
    v: &Validation,
    report: &ExportReport,
    ctx: &Ctx,
) -> Result<bool, ExportOutcome> {
    let fail =
        |what: &str, e: &dyn std::fmt::Display| ExportOutcome::Failed(format!("{what}: {e}"));
    fs::create_dir_all(dir).map_err(|e| fail("the web folder", &e))?;
    ctx.info("web: wasm-bindgen --target web");
    let lock = fs::read_to_string(project.root().join("Cargo.lock")).unwrap_or_default();
    let want = super::web::locked_bindgen_version(&lock);
    let notes =
        super::web::bindgen(wasm, dir, &s.bin, want.as_deref()).map_err(ExportOutcome::Failed)?;
    for n in notes {
        ctx.log(LogLevel::Warn, n);
    }
    fs::write(
        dir.join("index.html"),
        super::web::index_html(&s.title, &s.bin),
    )
    .map_err(|e| fail("index.html", &e))?;
    write_export_manifest(dir, s, v, report)?;
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
fn package(
    tmp: &Path,
    macos: &Path,
    resources: &Path,
    binary: &Path,
    s: &super::Settings,
    v: &Validation,
    report: &ExportReport,
    os: super::Os,
    ctx: &Ctx,
) -> Result<bool, ExportOutcome> {
    let fail =
        |what: &str, e: &dyn std::fmt::Display| ExportOutcome::Failed(format!("{what}: {e}"));
    fs::create_dir_all(macos).map_err(|e| fail("MacOS", &e))?;
    fs::create_dir_all(resources).map_err(|e| fail("Resources", &e))?;
    let bundled = macos.join(os.exe_name(&s.bin));
    fs::copy(binary, &bundled).map_err(|e| fail("binary", &e))?;
    let mut stripped = false;
    // `strip` is the host's: it handles the host's own binaries (macOS Mach-O, Linux ELF); a Windows
    // `.exe` keeps its symbols in a separate .pdb and has nothing to strip
    let host_os = super::Os::of(&super::host_platform());
    if s.strip && os != super::Os::Windows && host_os == Some(os) && cfg!(unix) {
        match bundle::strip_binary(&bundled) {
            Ok(()) => stripped = true,
            Err(e) => ctx.log(LogLevel::Warn, format!("not stripped: {e}")),
        }
    }
    if os == super::Os::Mac {
        package_mac_extras(tmp, resources, s, ctx)?;
    } else if let Some(png) = &s.icon {
        package_icon(resources, png, &s.title, os, ctx);
    }
    let manifest = serde_json::json!({
        "title": s.title,
        "version": s.version,
        "build": s.build,
        "target": report.target,
        "platform": report.platform,
        "author": s.author,
        "description": s.description,
        "assets": v.plan.kept.len(),
        "dropped": v.plan.dropped.len(),
    });
    fs::write(
        resources.join("prism-export.json"),
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|e| fail("prism-export.json", &e))?;
    Ok(stripped)
}

/// The macOS bundle's `Info.plist` and `AppIcon.icns`.
fn package_mac_extras(
    tmp: &Path,
    resources: &Path,
    s: &super::Settings,
    ctx: &Ctx,
) -> Result<(), ExportOutcome> {
    let fail =
        |what: &str, e: &dyn std::fmt::Display| ExportOutcome::Failed(format!("{what}: {e}"));
    let mut icon = false;
    if let Some(png) = &s.icon {
        let scratch = tmp.join("icon-scratch");
        let to = resources.join("AppIcon.icns");
        // a ready .icns is used as it is; a PNG is turned into one
        let made = if png
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("icns"))
        {
            fs::copy(png, &to).map(|_| ()).map_err(|e| e.to_string())
        } else {
            bundle::make_icns(png, &to, &scratch)
        };
        match made {
            Ok(()) => icon = true,
            Err(e) => ctx.log(LogLevel::Warn, format!("no icon: {e}")),
        }
        let _ = fs::remove_dir_all(&scratch);
    }
    let plist = bundle::info_plist(&PlistInfo {
        executable: s.bin.clone(),
        title: s.title.clone(),
        identifier: s.identifier.clone(),
        version: s.version.clone(),
        build: s.build,
        icon,
        category: s.category.clone(),
        copyright: s
            .copyright
            .clone()
            .or_else(|| s.author.as_ref().map(|a| format!("© {a}"))),
        description: s.description.clone(),
        min_macos: s.min_macos.clone(),
    });
    fs::write(tmp.join("Contents/Info.plist"), plist).map_err(|e| fail("Info.plist", &e))
}

/// The icon of a Windows or Linux folder: `<Title>.ico` (made from a PNG, or a ready `.ico`) or
/// `<Title>.png`, beside the executable. It is not embedded in the `.exe` (that takes a resource
/// editor): the game or a shortcut can use the file.
fn package_icon(resources: &Path, icon: &Path, title: &str, os: super::Os, ctx: &Ctx) {
    let ext = icon
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let made = match (os, ext.as_str()) {
        (super::Os::Windows, "ico") => fs::copy(icon, resources.join(format!("{title}.ico")))
            .map(|_| ())
            .map_err(|e| e.to_string()),
        (super::Os::Windows, "png") => fs::read(icon)
            .map_err(|e| e.to_string())
            .and_then(|png| bundle::ico_from_png(&png))
            .and_then(|ico| {
                fs::write(resources.join(format!("{title}.ico")), ico).map_err(|e| e.to_string())
            }),
        (super::Os::Linux, "png") => fs::copy(icon, resources.join(format!("{title}.png")))
            .map(|_| ())
            .map_err(|e| e.to_string()),
        _ => Err(format!("a .{ext} icon is not used on this platform")),
    };
    if let Err(e) = made {
        ctx.log(LogLevel::Warn, format!("no icon: {e}"));
    }
}
