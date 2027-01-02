//! The Cargo runner and the Build panel's data (proposal §1.2 "Cargo integration", §2.1 "Rebuild",
//! §4.5 "Build errors are data").
//!
//! The Studio never wraps Cargo, it *runs* it: `cargo build|check|run
//! --message-format=json-diagnostic-rendered-ansi`, with the project directory as the working
//! directory. [`BuildRunner::spawn`] starts it on background threads and returns a
//! [`BuildHandle`]: a channel of typed [`BuildEvent`]s (diagnostics with spans, artifacts,
//! progress, program output, and a final [`Finished`] with the outcome and the duration) and
//! [`BuildHandle::cancel`]. A panel keeps a [`BuildState`] and feeds it every event; it is what the
//! Build panel renders.
//!
//! There is no UI and no async runtime here: plain threads and `std::sync::mpsc`.
//!
//! Cancelling stops the whole process group (Cargo, `rustc`, and the game for `run`): `SIGTERM`
//! first, `SIGKILL` after a grace period. On other platforms only the Cargo process is killed.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::project::Project;
use crate::wake::Waker;

/// How long a cancelled build gets to exit after `SIGTERM` before it is killed.
pub const CANCEL_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CargoCommand {
    Build,
    Check,
    Run,
}

impl CargoCommand {
    pub fn subcommand(self) -> &'static str {
        match self {
            CargoCommand::Build => "build",
            CargoCommand::Check => "check",
            CargoCommand::Run => "run",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CargoOptions {
    pub command: CargoCommand,
    /// `--profile <name>` (`release`, or a custom profile).
    pub profile: Option<String>,
    pub package: Option<String>,
    pub bin: Option<String>,
    pub features: Vec<String>,
    pub no_default_features: bool,
    /// More Cargo arguments, before `--`.
    pub extra_args: Vec<String>,
    /// Arguments of the program, after `--` (`run` only).
    pub program_args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// `CARGO_TARGET_DIR`.
    pub target_dir: Option<PathBuf>,
    /// The `cargo` to run: `$CARGO` if set, else `cargo`.
    pub cargo: Option<PathBuf>,
    /// Called from the reader threads after every event, so a UI that sleeps between frames wakes.
    pub wake: Option<Waker>,
    /// Cargo package name → the Prism package that ships it (K3: runtime packages), so that a
    /// compile error in `prism_tween_extras` is attributed to `prism.tween-extras`.
    pub owners: Vec<(String, String)>,
}

impl CargoOptions {
    fn new(command: CargoCommand) -> Self {
        Self {
            command,
            profile: None,
            package: None,
            bin: None,
            features: Vec::new(),
            no_default_features: false,
            extra_args: Vec::new(),
            program_args: Vec::new(),
            env: Vec::new(),
            target_dir: None,
            cargo: None,
            wake: None,
            owners: Vec::new(),
        }
    }

    pub fn build() -> Self {
        Self::new(CargoCommand::Build)
    }

    pub fn check() -> Self {
        Self::new(CargoCommand::Check)
    }

    pub fn run() -> Self {
        Self::new(CargoCommand::Run)
    }

    /// The arguments after `cargo`.
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            self.command.subcommand().to_string(),
            "--message-format=json-diagnostic-rendered-ansi".to_string(),
        ];
        let mut pair = |flag: &str, value: &Option<String>| {
            if let Some(v) = value {
                args.push(flag.to_string());
                args.push(v.clone());
            }
        };
        pair("--profile", &self.profile);
        pair("--package", &self.package);
        pair("--bin", &self.bin);
        if !self.features.is_empty() {
            args.push("--features".into());
            args.push(self.features.join(","));
        }
        if self.no_default_features {
            args.push("--no-default-features".into());
        }
        args.extend(self.extra_args.iter().cloned());
        if self.command == CargoCommand::Run && !self.program_args.is_empty() {
            args.push("--".into());
            args.extend(self.program_args.iter().cloned());
        }
        args
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Error,
    Warning,
    Note,
    Help,
    FailureNote,
    /// An internal compiler error.
    Ice,
}

impl Level {
    fn parse(s: &str) -> Level {
        match s {
            "error" => Level::Error,
            "warning" => Level::Warning,
            "help" => Level::Help,
            "failure-note" => Level::FailureNote,
            "error: internal compiler error" => Level::Ice,
            _ => Level::Note,
        }
    }
}

/// A place in a source file. Positions are 1-based; `file` is as Cargo reports it (relative to the
/// workspace root, or absolute for dependencies).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiagSpan {
    pub file: String,
    pub line_start: usize,
    pub line_end: usize,
    pub column_start: usize,
    pub column_end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub is_primary: bool,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChildDiagnostic {
    pub level: Level,
    pub message: String,
    pub spans: Vec<DiagSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub level: Level,
    /// `E0308`, `unused_variables`…
    pub code: Option<String>,
    pub message: String,
    pub spans: Vec<DiagSpan>,
    /// Notes and help attached to it.
    pub children: Vec<ChildDiagnostic>,
    /// The compiler's own rendering, with ANSI colours: what a log view shows.
    pub rendered: Option<String>,
    /// The package it belongs to.
    pub package: Option<String>,
    /// The target (`bin`, `lib`…) name.
    pub target: Option<String>,
    /// The Prism package (`prism.tween-extras`) whose crate this is, for a diagnostic in the Rust
    /// of a runtime package (K3).
    pub owner: Option<String>,
}

impl Diagnostic {
    /// `error`, `warning`, `note`, `help`.
    pub fn level_word(&self) -> &'static str {
        match self.level {
            Level::Error | Level::Ice => "error",
            Level::Warning => "warning",
            Level::Help => "help",
            Level::FailureNote | Level::Note => "note",
        }
    }

    pub fn primary_span(&self) -> Option<&DiagSpan> {
        self.spans.iter().find(|s| s.is_primary)
    }

    /// `aborting due to 1 previous error`, `2 warnings emitted`: rustc's tally lines, which are
    /// not problems of their own and are not counted.
    pub fn is_summary(&self) -> bool {
        self.spans.is_empty()
            && self.code.is_none()
            && (self.message.starts_with("aborting due to")
                || self
                    .message
                    .split_once(' ')
                    .is_some_and(|(n, rest)| n.parse::<u32>().is_ok() && rest.contains("emitted")))
    }
}

/// A compiled unit (`compiler-artifact`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Artifact {
    pub package: String,
    pub target: String,
    pub kinds: Vec<String>,
    pub filenames: Vec<PathBuf>,
    /// Set for a binary: what `run` starts.
    pub executable: Option<PathBuf>,
    /// Up to date: nothing was compiled.
    pub fresh: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// Units finished so far: `compiler-artifact` plus `build-script-executed`.
    pub completed: usize,
    /// The units of the build: the unit graph asked just before it, else the previous build's
    /// total for the same key; `None` until one of them is known.
    pub total: Option<usize>,
    /// How long the previous build with the same key took (for the time left); `None` if none.
    pub expected: Option<Duration>,
    /// The crate Cargo is compiling right now.
    pub current: Option<String>,
}

impl Progress {
    /// `312/540`, or just `312` while the total is unknown.
    pub fn count(&self) -> String {
        match self.total {
            Some(t) => format!("{}/{}", self.completed, t.max(self.completed)),
            None => self.completed.to_string(),
        }
    }

    /// 0..=1, `None` while the total is unknown.
    pub fn fraction(&self) -> Option<f32> {
        self.total
            .filter(|t| *t > 0)
            .map(|t| (self.completed as f32 / t as f32).min(1.0))
    }

    /// The time left, only when a previous build of the same key gives a scale.
    pub fn time_left(&self) -> Option<Duration> {
        Some(self.expected?.mul_f32(1.0 - self.fraction()?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Success,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finished {
    pub outcome: Outcome,
    /// The process exit code; `None` when it was killed by a signal.
    pub exit_code: Option<i32>,
    /// What Cargo said about the build part (`build-finished`); `None` if it never got there
    /// (cancelled, or Cargo itself failed).
    pub build_success: Option<bool>,
    pub duration: Duration,
    pub errors: usize,
    pub warnings: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum BuildEvent {
    Started {
        command_line: Vec<String>,
        cwd: PathBuf,
    },
    Progress(Progress),
    Diagnostic(Diagnostic),
    Artifact(Artifact),
    /// A line that is not a Cargo message: Cargo's own status lines (stderr) and the output of the
    /// program for `run`.
    Output {
        stream: Stream,
        line: String,
    },
    /// Always the last event.
    Finished(Finished),
}

/// What the Build panel renders: fold every event into it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BuildState {
    /// Everything in the order it arrived: Cargo's status lines and the diagnostics.
    pub log: Vec<LogEntry>,
    pub command_line: Vec<String>,
    pub running: bool,
    pub progress: Progress,
    pub diagnostics: Vec<Diagnostic>,
    pub artifacts: Vec<Artifact>,
    pub output: Vec<(Stream, String)>,
    pub finished: Option<Finished>,
}

/// One line of the build log (indexes into [`BuildState`]'s lists).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum LogEntry {
    /// `output[i]`.
    Output(usize),
    /// `diagnostics[i]`.
    Diagnostic(usize),
}

impl BuildState {
    pub fn apply(&mut self, event: &BuildEvent) {
        match event {
            BuildEvent::Started { command_line, .. } => {
                *self = BuildState {
                    command_line: command_line.clone(),
                    running: true,
                    ..BuildState::default()
                };
            }
            BuildEvent::Progress(p) => self.progress = p.clone(),
            BuildEvent::Diagnostic(d) => {
                self.log.push(LogEntry::Diagnostic(self.diagnostics.len()));
                self.diagnostics.push(d.clone());
            }
            BuildEvent::Artifact(a) => self.artifacts.push(a.clone()),
            BuildEvent::Output { stream, line } => {
                self.log.push(LogEntry::Output(self.output.len()));
                self.output.push((*stream, line.clone()));
            }
            BuildEvent::Finished(f) => {
                self.running = false;
                self.finished = Some(f.clone());
            }
        }
    }

    pub fn errors(&self) -> usize {
        self.count(|l| matches!(l, Level::Error | Level::Ice))
    }

    pub fn warnings(&self) -> usize {
        self.count(|l| l == Level::Warning)
    }

    fn count(&self, pred: impl Fn(Level) -> bool) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| !d.is_summary() && pred(d.level))
            .count()
    }

    pub fn succeeded(&self) -> bool {
        self.finished
            .as_ref()
            .is_some_and(|f| f.outcome == Outcome::Success)
    }

    /// The binaries the build produced.
    pub fn executables(&self) -> impl Iterator<Item = &Path> {
        self.artifacts
            .iter()
            .filter_map(|a| a.executable.as_deref())
    }
}

// ---- Cargo's JSON ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum CargoMessage {
    CompilerMessage {
        package_id: String,
        target: CargoTarget,
        message: RawDiagnostic,
    },
    CompilerArtifact {
        package_id: String,
        target: CargoTarget,
        #[serde(default)]
        filenames: Vec<PathBuf>,
        #[serde(default)]
        executable: Option<PathBuf>,
        #[serde(default)]
        fresh: bool,
    },
    BuildFinished {
        success: bool,
    },
    BuildScriptExecuted,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct CargoTarget {
    name: String,
    #[serde(default)]
    kind: Vec<String>,
}

#[derive(Deserialize)]
struct RawDiagnostic {
    level: String,
    message: String,
    #[serde(default)]
    code: Option<RawCode>,
    #[serde(default)]
    spans: Vec<RawSpan>,
    #[serde(default)]
    children: Vec<RawDiagnostic>,
    #[serde(default)]
    rendered: Option<String>,
}

#[derive(Deserialize)]
struct RawCode {
    code: String,
}

#[derive(Deserialize)]
struct RawSpan {
    file_name: String,
    byte_start: usize,
    byte_end: usize,
    line_start: usize,
    line_end: usize,
    column_start: usize,
    column_end: usize,
    is_primary: bool,
    #[serde(default)]
    label: Option<String>,
}

impl From<RawSpan> for DiagSpan {
    fn from(s: RawSpan) -> Self {
        DiagSpan {
            file: s.file_name,
            line_start: s.line_start,
            line_end: s.line_end,
            column_start: s.column_start,
            column_end: s.column_end,
            byte_start: s.byte_start,
            byte_end: s.byte_end,
            is_primary: s.is_primary,
            label: s.label,
        }
    }
}

/// `path+file:///x/fixture#0.1.0`, `registry+…#serde@1.0.0` or `fixture 0.1.0 (path+…)` → the
/// package name.
fn package_name(id: &str) -> String {
    if let Some((head, tail)) = id.rsplit_once('#') {
        return match tail.split_once('@') {
            Some((name, _)) => name.to_string(),
            None => head.rsplit('/').next().unwrap_or(head).to_string(),
        };
    }
    id.split_whitespace().next().unwrap_or(id).to_string()
}

enum Parsed {
    Diagnostic(Diagnostic),
    Artifact(Artifact),
    BuildFinished(bool),
    ScriptRan,
    Ignored,
}

/// One line of Cargo's stdout: `None` when it is not a Cargo message (program output).
fn parse_message(line: &str) -> Option<Parsed> {
    if !line.starts_with('{') {
        return None;
    }
    let msg: CargoMessage = serde_json::from_str(line).ok()?;
    Some(match msg {
        CargoMessage::CompilerMessage {
            package_id,
            target,
            message,
        } => {
            let convert = |spans: Vec<RawSpan>| spans.into_iter().map(DiagSpan::from).collect();
            Parsed::Diagnostic(Diagnostic {
                level: Level::parse(&message.level),
                code: message.code.map(|c| c.code),
                message: message.message,
                spans: convert(message.spans),
                children: message
                    .children
                    .into_iter()
                    .map(|c| ChildDiagnostic {
                        level: Level::parse(&c.level),
                        message: c.message,
                        spans: convert(c.spans),
                    })
                    .collect(),
                rendered: message.rendered,
                package: Some(package_name(&package_id)),
                target: Some(target.name),
                owner: None,
            })
        }
        CargoMessage::CompilerArtifact {
            package_id,
            target,
            filenames,
            executable,
            fresh,
        } => Parsed::Artifact(Artifact {
            package: package_name(&package_id),
            target: target.name,
            kinds: target.kind,
            filenames,
            executable,
            fresh,
        }),
        CargoMessage::BuildFinished { success } => Parsed::BuildFinished(success),
        CargoMessage::BuildScriptExecuted => Parsed::ScriptRan,
        CargoMessage::Other => Parsed::Ignored,
    })
}

/// `   Compiling foo v0.1.0 (/path)` → `foo`.
fn compiling_crate(line: &str) -> Option<String> {
    let rest = line
        .trim_start()
        .strip_prefix("Compiling ")
        .or_else(|| line.trim_start().strip_prefix("Checking "))?;
    rest.split_whitespace().next().map(str::to_string)
}

// ---- The runner -----------------------------------------------------------------------------

/// The sending end of a build's events: sends, then wakes the UI.
#[derive(Clone)]
struct Tx {
    tx: Sender<BuildEvent>,
    wake: Option<Waker>,
}

impl Tx {
    fn send(&self, event: BuildEvent) {
        // A receiver that is gone (the handle was dropped) is not an error for the reader threads.
        let _ = self.tx.send(event);
        if let Some(w) = &self.wake {
            w.wake();
        }
    }
}

struct Shared {
    cancel: AtomicBool,
    finished: AtomicBool,
    errors: AtomicUsize,
    warnings: AtomicUsize,
    completed: AtomicUsize,
    /// 0 = unknown.
    total: AtomicUsize,
    /// 0 = unknown.
    expected_ms: AtomicU64,
    build_success: Mutex<Option<bool>>,
}

impl Shared {
    fn progress(&self, current: Option<String>) -> Progress {
        let total = self.total.load(Ordering::SeqCst);
        let expected = self.expected_ms.load(Ordering::SeqCst);
        Progress {
            completed: self.completed.load(Ordering::SeqCst),
            total: (total > 0).then_some(total),
            expected: (expected > 0).then(|| Duration::from_millis(expected)),
            current,
        }
    }
}

/// A running (or finished) Cargo invocation.
pub struct BuildHandle {
    rx: Receiver<BuildEvent>,
    shared: Arc<Shared>,
    supervisor: Option<JoinHandle<()>>,
}

impl BuildHandle {
    /// The events, in order, ending with [`BuildEvent::Finished`]. The channel closes after it.
    pub fn events(&self) -> &Receiver<BuildEvent> {
        &self.rx
    }

    /// Ask the build to stop. Returns immediately; the outcome arrives as a
    /// `Finished { outcome: Cancelled }` event. Harmless once it has finished.
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::SeqCst)
    }

    /// Block until the build ends and return everything it produced.
    pub fn wait(mut self) -> BuildState {
        let mut state = BuildState::default();
        for event in self.rx.iter() {
            state.apply(&event);
        }
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.join();
        }
        state
    }
}

impl Drop for BuildHandle {
    fn drop(&mut self) {
        // Do not leave Cargo (or the game) running behind a handle nobody holds.
        if !self.is_finished() {
            self.cancel();
        }
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.join();
        }
    }
}

/// The variables `cargo run` (or a `rustup` shim) puts in the environment of the program it starts:
/// the Studio's own package, binary and toolchain. A `cargo` the Studio starts in a *project* must
/// not see them: they describe the Studio, not the project, and the project's builds must be the
/// ones its own terminal makes, or the two take turns rebuilding each other's artifacts.
/// (`CARGO_HOME`, `CARGO_TARGET_DIR`, `CARGO_INCREMENTAL`, `RUSTFLAGS` and the rest are the user's
/// own choices and stay.)
const LEAKED_BY_CARGO_RUN: &[&str] = &[
    "CARGO",
    "CARGO_MANIFEST_DIR",
    "CARGO_MANIFEST_PATH",
    "CARGO_CRATE_NAME",
    "CARGO_BIN_NAME",
    "CARGO_PRIMARY_PACKAGE",
    "CARGO_TARGET_TMPDIR",
    "CARGO_RUSTC_CURRENT_DIR",
    "RUST_RECURSION_COUNT",
    // the toolchain the *Studio* runs with: the project's `rust-toolchain.toml` decides its own
    "RUSTUP_TOOLCHAIN",
    "RUSTUP_TOOLCHAIN_SOURCE",
];

/// The variables of [`LEAKED_BY_CARGO_RUN`] and every `CARGO_PKG_*` and `CARGO_BIN_EXE_*`, as
/// names, from `vars`.
pub fn leaked_by_cargo_run<'a>(vars: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    vars.filter(|k| {
        LEAKED_BY_CARGO_RUN.contains(k)
            || k.starts_with("CARGO_PKG_")
            || k.starts_with("CARGO_BIN_EXE_")
    })
    .collect()
}

/// Takes the Studio's own `cargo run` environment out of what `command` inherits.
pub(crate) fn clean_env(command: &mut Command) {
    let vars: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .collect();
    for k in leaked_by_cargo_run(vars.iter().map(String::as_str)) {
        command.env_remove(k);
    }
}

/// The `cargo` to run: `options.cargo`, else the one on `PATH` (a `rustup` shim, which picks the
/// *project's* toolchain from its `rust-toolchain.toml`, exactly as a terminal in the project does),
/// else `$CARGO`, the Cargo that started the Studio (its own toolchain's).
pub(crate) fn cargo_program(options: &CargoOptions) -> PathBuf {
    if let Some(c) = &options.cargo {
        return c.clone();
    }
    let on_path = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("cargo").is_file()));
    if on_path {
        return PathBuf::from("cargo");
    }
    std::env::var_os("CARGO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("cargo"))
}

/// Says what to do when there is no `cargo` at all.
fn no_cargo(e: std::io::Error) -> std::io::Error {
    if e.kind() != std::io::ErrorKind::NotFound {
        return e;
    }
    std::io::Error::new(
        e.kind(),
        "Rust is not installed (there is no `cargo`): install it from https://rustup.rs, then try again",
    )
}

pub struct BuildRunner;

impl BuildRunner {
    /// Run Cargo for `project` (in its root).
    pub fn spawn(project: &Project, options: CargoOptions) -> std::io::Result<BuildHandle> {
        Self::spawn_in(project.root(), options)
    }

    /// Run Cargo in `dir` (a directory with a `Cargo.toml`).
    pub fn spawn_in(dir: &Path, options: CargoOptions) -> std::io::Result<BuildHandle> {
        let cargo = cargo_program(&options);
        let args = options.args();
        let mut command = Command::new(&cargo);
        clean_env(&mut command);
        command
            .args(&args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("CARGO_TERM_PROGRESS_WHEN", "never");
        if let Some(target_dir) = &options.target_dir {
            command.env("CARGO_TARGET_DIR", target_dir);
        }
        for (k, v) in &options.env {
            command.env(k, v);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(no_cargo)?;
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");

        let (raw_tx, rx) = mpsc::channel();
        let tx = Tx {
            tx: raw_tx,
            wake: options.wake.clone(),
        };
        let shared = Arc::new(Shared {
            cancel: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            errors: AtomicUsize::new(0),
            warnings: AtomicUsize::new(0),
            completed: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            expected_ms: AtomicU64::new(0),
            build_success: Mutex::new(None),
        });
        // The build's total: the previous one for this key at once, the unit graph a moment later.
        let key = crate::build_total::key(dir, &options);
        let previous = crate::build_total::load(dir, &key);
        if let Some(p) = &previous {
            shared.total.store(p.total, Ordering::SeqCst);
            shared.expected_ms.store(p.millis.max(1), Ordering::SeqCst);
        }
        let mut command_line = vec![cargo.to_string_lossy().into_owned()];
        command_line.extend(args);
        tx.send(BuildEvent::Started {
            command_line,
            cwd: dir.to_path_buf(),
        });

        if options.command != CargoCommand::Run {
            let (tx, shared, options, dir) = (
                tx.clone(),
                shared.clone(),
                options.clone(),
                dir.to_path_buf(),
            );
            let cargo = cargo.clone();
            thread::spawn(move || {
                if let Some(total) = crate::build_total::query(&cargo, &dir, &options) {
                    shared.total.store(total, Ordering::SeqCst);
                    if !shared.finished.load(Ordering::SeqCst) {
                        tx.send(BuildEvent::Progress(shared.progress(None)));
                    }
                }
            });
        }
        let out_thread = {
            let (tx, shared) = (tx.clone(), shared.clone());
            let owners = options.owners.clone();
            thread::spawn(move || read_stdout(stdout, &tx, &shared, &owners))
        };
        let err_thread = {
            let (tx, shared) = (tx.clone(), shared.clone());
            thread::spawn(move || read_stderr(stderr, &tx, &shared))
        };
        let supervisor = {
            let shared = shared.clone();
            let dir = dir.to_path_buf();
            let command = options.command;
            let options = options.clone();
            thread::spawn(move || {
                let started = Instant::now();
                let status = supervise(&mut child, &shared);
                let _ = out_thread.join();
                let _ = err_thread.join();
                let cancelled = shared.cancel.load(Ordering::SeqCst);
                let outcome = match &status {
                    _ if cancelled => Outcome::Cancelled,
                    Ok(s) if s.success() => Outcome::Success,
                    _ => Outcome::Failed,
                };
                let finished = Finished {
                    outcome,
                    exit_code: status.as_ref().ok().and_then(|s| s.code()),
                    build_success: *shared.build_success.lock().unwrap(),
                    duration: started.elapsed(),
                    errors: shared.errors.load(Ordering::SeqCst),
                    warnings: shared.warnings.load(Ordering::SeqCst),
                };
                // A good build teaches the next one its total and its duration.
                if outcome == Outcome::Success && command != CargoCommand::Run {
                    let done = shared.completed.load(Ordering::SeqCst);
                    // (the key again: a first build writes `Cargo.lock`, which is part of it)
                    let key = crate::build_total::key(&dir, &options);
                    crate::build_total::save(&dir, &key, done.max(1), started.elapsed());
                }
                shared.finished.store(true, Ordering::SeqCst);
                tx.send(BuildEvent::Finished(finished));
            })
        };
        Ok(BuildHandle {
            rx,
            shared,
            supervisor: Some(supervisor),
        })
    }
}

/// Wait for the child; on cancel, terminate its process group, then kill it after the grace.
fn supervise(
    child: &mut std::process::Child,
    shared: &Shared,
) -> std::io::Result<std::process::ExitStatus> {
    let mut cancelled_at: Option<Instant> = None;
    let mut killed = false;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if shared.cancel.load(Ordering::SeqCst) {
            match cancelled_at {
                None => {
                    cancelled_at = Some(Instant::now());
                    terminate(child, false);
                }
                Some(at) if !killed && at.elapsed() >= CANCEL_GRACE => {
                    killed = true;
                    terminate(child, true);
                }
                Some(_) => {}
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn terminate(child: &mut std::process::Child, hard: bool) {
    let signal = if hard { libc::SIGKILL } else { libc::SIGTERM };
    let pid = child.id() as i32;
    // SAFETY: `kill(2)` with a pid we spawned (its own process group, see `process_group(0)`).
    let group_ok = unsafe { libc::kill(-pid, signal) } == 0;
    if !group_ok {
        // SAFETY: as above, the child itself.
        unsafe { libc::kill(pid, signal) };
    }
}

#[cfg(not(unix))]
fn terminate(child: &mut std::process::Child, _hard: bool) {
    let _ = child.kill();
}

fn read_stdout(stdout: impl Read, tx: &Tx, shared: &Shared, owners: &[(String, String)]) {
    for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line)
            .trim_end_matches('\r')
            .to_string();
        match parse_message(&line) {
            Some(Parsed::Diagnostic(mut d)) => {
                d.owner = d.package.as_ref().and_then(|p| {
                    owners
                        .iter()
                        .find(|(krate, _)| krate == p)
                        .map(|(_, id)| id.clone())
                });
                if !d.is_summary() {
                    match d.level {
                        Level::Error | Level::Ice => shared.errors.fetch_add(1, Ordering::SeqCst),
                        Level::Warning => shared.warnings.fetch_add(1, Ordering::SeqCst),
                        _ => 0,
                    };
                }
                tx.send(BuildEvent::Diagnostic(d));
            }
            Some(Parsed::Artifact(a)) => {
                shared.completed.fetch_add(1, Ordering::SeqCst);
                let current = Some(a.package.clone());
                tx.send(BuildEvent::Artifact(a));
                tx.send(BuildEvent::Progress(shared.progress(current)));
            }
            Some(Parsed::ScriptRan) => {
                shared.completed.fetch_add(1, Ordering::SeqCst);
                tx.send(BuildEvent::Progress(shared.progress(None)));
            }
            Some(Parsed::BuildFinished(success)) => {
                *shared.build_success.lock().unwrap() = Some(success);
            }
            Some(Parsed::Ignored) => {}
            None => {
                tx.send(BuildEvent::Output {
                    stream: Stream::Stdout,
                    line,
                });
            }
        }
    }
}

fn read_stderr(stderr: impl Read, tx: &Tx, shared: &Shared) {
    for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line)
            .trim_end_matches('\r')
            .to_string();
        if let Some(current) = compiling_crate(&line) {
            tx.send(BuildEvent::Progress(shared.progress(Some(current))));
        }
        tx.send(BuildEvent::Output {
            stream: Stream::Stderr,
            line,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ERROR_LINE: &str = r#"{"reason":"compiler-message","package_id":"path+file:///w/fixture#0.1.0","manifest_path":"/w/fixture/Cargo.toml","target":{"kind":["bin"],"crate_types":["bin"],"name":"fixture","src_path":"/w/fixture/src/main.rs","edition":"2021","doc":true,"doctest":false,"test":true},"message":{"rendered":"\u001b[0m\u001b[1m\u001b[38;5;9merror[E0308]\u001b[0m: mismatched types\n","$message_type":"diagnostic","children":[{"children":[],"code":null,"level":"note","message":"expected due to this","rendered":null,"spans":[]}],"code":{"code":"E0308","explanation":"x"},"level":"error","message":"mismatched types","spans":[{"byte_end":40,"byte_start":38,"column_end":22,"column_start":20,"expansion":null,"file_name":"src/main.rs","is_primary":true,"label":"expected `u32`, found `&str`","line_end":2,"line_start":2,"suggested_replacement":null,"suggestion_applicability":null,"text":[]}]}}"#;

    const ARTIFACT_LINE: &str = r#"{"reason":"compiler-artifact","package_id":"registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0","manifest_path":"/x","target":{"kind":["lib"],"crate_types":["lib"],"name":"serde","src_path":"/x"},"profile":{"opt_level":"0"},"features":[],"filenames":["/t/libserde.rlib"],"executable":null,"fresh":true}"#;

    #[test]
    fn parses_a_compiler_message_with_spans_code_and_children() {
        let Some(Parsed::Diagnostic(d)) = parse_message(ERROR_LINE) else {
            panic!("not a diagnostic")
        };
        assert_eq!(d.level, Level::Error);
        assert_eq!(d.code.as_deref(), Some("E0308"));
        assert_eq!(d.package.as_deref(), Some("fixture"));
        assert_eq!(d.target.as_deref(), Some("fixture"));
        let span = d.primary_span().unwrap();
        assert_eq!(
            (span.file.as_str(), span.line_start, span.column_start),
            ("src/main.rs", 2, 20)
        );
        assert_eq!(span.label.as_deref(), Some("expected `u32`, found `&str`"));
        assert_eq!(d.children.len(), 1);
        assert_eq!(d.children[0].level, Level::Note);
        assert!(
            d.rendered.as_deref().unwrap().contains('\u{1b}'),
            "ANSI kept"
        );
        assert!(!d.is_summary());
    }

    #[test]
    fn progress_counts_fraction_and_time_left() {
        let p = Progress {
            completed: 100,
            total: Some(400),
            expected: Some(Duration::from_secs(40)),
            current: None,
        };
        assert_eq!(p.count(), "100/400");
        assert_eq!(p.fraction(), Some(0.25));
        assert_eq!(p.time_left(), Some(Duration::from_secs(30)));
        let q = Progress {
            completed: 7,
            ..Progress::default()
        };
        assert_eq!(
            (q.count().as_str(), q.fraction(), q.time_left()),
            ("7", None, None)
        );
    }

    #[test]
    fn parses_artifacts_and_build_finished_and_ignores_the_rest() {
        let Some(Parsed::Artifact(a)) = parse_message(ARTIFACT_LINE) else {
            panic!("not an artifact")
        };
        assert_eq!(
            (a.package.as_str(), a.target.as_str(), a.fresh),
            ("serde", "serde", true)
        );
        assert_eq!(a.kinds, ["lib"]);
        assert!(a.executable.is_none());
        assert!(matches!(
            parse_message(r#"{"reason":"build-finished","success":true}"#),
            Some(Parsed::BuildFinished(true))
        ));
        assert!(matches!(
            parse_message(r#"{"reason":"build-script-executed","package_id":"x"}"#),
            Some(Parsed::ScriptRan)
        ));
        assert!(matches!(
            parse_message(r#"{"reason":"something-new","a":1}"#),
            Some(Parsed::Ignored)
        ));
        assert!(parse_message("hello from the game").is_none());
        assert!(parse_message("{not json").is_none());
    }

    #[test]
    fn package_ids_of_every_cargo_era() {
        assert_eq!(package_name("path+file:///w/fixture#0.1.0"), "fixture");
        assert_eq!(
            package_name("path+file:///w/fixture#renamed@0.1.0"),
            "renamed"
        );
        assert_eq!(
            package_name("registry+https://x/index#serde@1.0.0"),
            "serde"
        );
        assert_eq!(package_name("serde 1.0.0 (registry+https://x)"), "serde");
    }

    #[test]
    fn summary_lines_are_not_counted() {
        let mut state = BuildState::default();
        let diag = |level, message: &str| Diagnostic {
            level,
            code: None,
            message: message.into(),
            spans: Vec::new(),
            children: Vec::new(),
            rendered: None,
            package: None,
            target: None,
            owner: None,
        };
        for d in [
            diag(Level::Error, "aborting due to 1 previous error"),
            diag(Level::Warning, "2 warnings emitted"),
            diag(Level::Warning, "unused variable: `x`"),
        ] {
            state.apply(&BuildEvent::Diagnostic(d));
        }
        assert_eq!((state.errors(), state.warnings()), (0, 1));
    }

    #[test]
    fn compiling_lines_name_the_crate() {
        assert_eq!(
            compiling_crate("   Compiling serde v1.0.0").as_deref(),
            Some("serde")
        );
        assert_eq!(
            compiling_crate("    Checking fixture v0.1.0 (/w)").as_deref(),
            Some("fixture")
        );
        assert_eq!(compiling_crate("    Finished `dev` profile"), None);
    }

    #[test]
    fn the_command_line() {
        let mut o = CargoOptions::run();
        o.profile = Some("release".into());
        o.features = vec!["studio".into(), "x".into()];
        o.no_default_features = true;
        o.program_args = vec!["--level".into(), "3".into()];
        assert_eq!(
            o.args(),
            [
                "run",
                "--message-format=json-diagnostic-rendered-ansi",
                "--profile",
                "release",
                "--features",
                "studio,x",
                "--no-default-features",
                "--",
                "--level",
                "3"
            ]
        );
        assert_eq!(
            CargoOptions::check().args(),
            ["check", "--message-format=json-diagnostic-rendered-ansi"]
        );
    }

    #[test]
    fn what_cargo_run_leaks_is_taken_out_and_the_users_choices_stay() {
        let vars = [
            "CARGO",
            "CARGO_MANIFEST_DIR",
            "CARGO_PKG_NAME",
            "CARGO_PKG_VERSION_MAJOR",
            "CARGO_BIN_EXE_prism_studio",
            "RUSTUP_TOOLCHAIN",
            "RUSTUP_TOOLCHAIN_SOURCE",
            "RUST_RECURSION_COUNT",
            "CARGO_HOME",
            "CARGO_TARGET_DIR",
            "CARGO_INCREMENTAL",
            "RUSTFLAGS",
            "RUSTUP_HOME",
            "PATH",
        ];
        let out = leaked_by_cargo_run(vars.iter().copied());
        assert_eq!(
            out,
            [
                "CARGO",
                "CARGO_MANIFEST_DIR",
                "CARGO_PKG_NAME",
                "CARGO_PKG_VERSION_MAJOR",
                "CARGO_BIN_EXE_prism_studio",
                "RUSTUP_TOOLCHAIN",
                "RUSTUP_TOOLCHAIN_SOURCE",
                "RUST_RECURSION_COUNT",
            ]
        );
    }

    #[test]
    fn an_explicit_cargo_wins() {
        let mut o = CargoOptions::build();
        o.cargo = Some(PathBuf::from("/x/cargo"));
        assert_eq!(cargo_program(&o), PathBuf::from("/x/cargo"));
    }
}
