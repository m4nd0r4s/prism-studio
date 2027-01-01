//! Play: the game as its own process, and the link to it (proposal §2.2 and §2.3, session S7).
//!
//! [`Play`] is a small state machine with no UI. The [`Session`](crate::session::Session) builds
//! the game with Cargo (the build runner of S2), then hands the executable to [`Play::launch`],
//! which starts it **in its own process group** with the link's port and token in its environment,
//! and from then on:
//!
//! * two threads read the game's stdout and stderr into the [`Console`];
//! * a supervisor thread waits for the exit (and kills the group on [`Play::stop`]);
//! * a link thread asks `prism.hello` until the game answers, then keeps an event stream open
//!   (logs, the profiler, asset reloads) and, while the Live page is on screen, asks for the
//!   world snapshot and the selected entity's values.
//!
//! A game without the `studio` feature is not linked: it runs, its output is the Console, and the
//! Studio says so. A refused connection means the game ended; a crash is told apart from a stop
//! (exit code, signal, the last lines, the panic's place).
//!
//! [`Play::poll`] folds what the threads produced into the state and reports what changed.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use prism_slp::watch::{WatchedEntity, apply_entity, apply_world};
use prism_slp::{
    Client, ClientError, EntityValues, Hello, Level, Next, Origin, Sample, WatchItem,
    WorldSnapshot, unix_ms,
};
use serde_json::{Value as Json, json};

use crate::console::{Console, SourceRef};
use crate::embed::Embed;
use crate::wake::Waker;

/// How long a stop gets (SIGTERM) before the process group is killed.
pub const STOP_GRACE: Duration = Duration::from_secs(2);
/// How long a linked game may take to answer `prism.hello`.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a saved file may take to show up as reloaded in the game.
pub const RELOAD_TIMEOUT: Duration = Duration::from_secs(6);
/// The frame times the strip keeps.
pub const HISTORY: usize = 120;
/// The most entities a snapshot asks for.
pub const SNAPSHOT_LIMIT: usize = 3000;

/// Where Play is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayState {
    /// Nothing started in this session (or it was cleared).
    Idle,
    /// Cargo is building the game.
    Building,
    /// The build failed or was cancelled; nothing was launched.
    BuildFailed { cancelled: bool, errors: usize },
    /// The process runs and has not said hello yet.
    Starting,
    /// The game runs. `linked`: it answered `prism.hello`.
    Running { linked: bool },
    /// Stop was asked; the process has not gone yet.
    Stopping,
    /// The game ended without a fault, or Stop ended it.
    Stopped { code: Option<i32>, by_user: bool },
    /// The game ended with a non-zero code or a signal.
    Crashed {
        code: Option<i32>,
        signal: Option<i32>,
        summary: String,
    },
}

impl PlayState {
    /// Something is going on: Play is building, starting, running or stopping.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            PlayState::Building
                | PlayState::Starting
                | PlayState::Running { .. }
                | PlayState::Stopping
        )
    }

    /// The game's process exists.
    pub fn has_process(&self) -> bool {
        matches!(
            self,
            PlayState::Starting | PlayState::Running { .. } | PlayState::Stopping
        )
    }

    /// One short phrase for the bar and the status line.
    pub fn label(&self) -> String {
        match self {
            PlayState::Idle => "not playing".into(),
            PlayState::Building => "building…".into(),
            PlayState::BuildFailed {
                cancelled: true, ..
            } => "build cancelled".into(),
            PlayState::BuildFailed { errors: 0, .. } => "build failed".into(),
            PlayState::BuildFailed { errors, .. } => format!(
                "build failed ({errors} error{})",
                if *errors == 1 { "" } else { "s" }
            ),
            PlayState::Starting => "starting…".into(),
            PlayState::Running { linked: true } => "playing".into(),
            PlayState::Running { linked: false } => "playing (no link)".into(),
            PlayState::Stopping => "stopping…".into(),
            PlayState::Stopped { by_user: true, .. } => "stopped".into(),
            PlayState::Stopped { code, .. } => match code {
                Some(c) => format!("exited ({c})"),
                None => "exited".into(),
            },
            PlayState::Crashed { code, signal, .. } => match (code, signal) {
                (_, Some(s)) => format!("crashed (signal {s})"),
                (Some(c), _) => format!("crashed (exit {c})"),
                _ => "crashed".into(),
            },
        }
    }
}

/// The two ways to launch the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    /// **Play**: a debug build with the Studio link, embedded in the Game tab (no window of its
    /// own), the Gobo debugger attached.
    #[default]
    Debug,
    /// **Run Standalone**: a release build, its own window, no embed and no Studio link: the
    /// game as it ships.
    Standalone,
}

impl PlayMode {
    /// The name in menus and in the chip.
    pub fn label(self) -> &'static str {
        match self {
            PlayMode::Debug => "Play (debug)",
            PlayMode::Standalone => "Run Standalone (release)",
        }
    }
}

/// How to start the game.
#[derive(Clone, Debug)]
pub struct PlayOptions {
    /// Launched by Run Standalone: no link, no embed, no debugger, none of the Studio's variables.
    pub standalone: bool,
    pub exe: PathBuf,
    /// The game's working directory (the project).
    pub cwd: PathBuf,
    /// More environment variables.
    pub env: Vec<(String, String)>,
    /// The game was built with the link: wait for its hello.
    pub expect_link: bool,
}

/// What Play measured about the last start.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timings {
    /// When Play was pressed.
    pub requested: Option<Instant>,
    /// How long the build took.
    pub build: Option<Duration>,
    /// From the spawn of the process to its hello.
    pub spawn_to_hello: Option<Duration>,
    /// From Play to the hello: what the user waits.
    pub total: Option<Duration>,
    /// The latest log event's journey (game clock to receipt), ms.
    pub log_latency_ms: Option<f64>,
    /// The mean and the worst over the run, ms, and how many were measured.
    pub log_latency_mean_ms: Option<f64>,
    pub log_latency_max_ms: Option<f64>,
    pub log_latency_count: u64,
}

/// What kind of file changed while the game runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeClass {
    /// An asset Bevy's file watcher reloads.
    Asset,
    /// A Gobo script (the scripts plugin polls the directory).
    Script,
    /// Rust source: only a rebuild helps.
    Rust,
}

/// The answer to "did the game reload what I saved?".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// The game reloaded it, `ms` after the file was written.
    Reloaded { ms: u64 },
    /// The game refused it (a script that does not compile); the old one keeps running.
    Rejected(String),
    /// Nothing came back in [`RELOAD_TIMEOUT`].
    NotSeen,
    /// Rust source: Restart to apply.
    NeedsRestart,
}

/// A hot-reload confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReloadNote {
    pub rel: String,
    pub outcome: ReloadOutcome,
    /// What the reload changed (S12), when the game said.
    pub report: Option<crate::reload::ReloadReport>,
}

/// What [`Play::poll`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayChange {
    /// The state (or the hello) changed.
    pub state: bool,
    /// Console entries arrived.
    pub console: bool,
    /// A profiler sample arrived.
    pub profile: bool,
    /// A profiler detail (the Profiler tab's analyses) arrived.
    pub detail: bool,
    /// A world snapshot or entity values arrived.
    pub live: bool,
    /// Hot-reload confirmations (the UI shows each as a toast).
    pub notes: Vec<ReloadNote>,
}

impl PlayChange {
    pub fn any(&self) -> bool {
        self.state
            || self.console
            || self.profile
            || self.detail
            || self.live
            || !self.notes.is_empty()
    }
}

struct Pending {
    rel: String,
    class: ChangeClass,
    at: Instant,
    at_ms: u64,
}

/// A reload the game reported that no saved file claimed (yet): the game's watcher is often faster
/// than ours, so the confirmation can arrive before the save is noticed.
struct Recent {
    ts_ms: u64,
    at: Instant,
    kind: RecentKind,
    claimed: bool,
    told: bool,
}

enum RecentKind {
    /// An asset path as the game's asset server has it, and its type.
    Asset(String, String),
    /// A script reload: `None` it worked, `Some(why)` it was refused.
    Script(Option<String>),
}

enum Msg {
    Line {
        stderr: bool,
        text: String,
    },
    Hello(Box<Hello>, Duration),
    NoHello(String),
    Event(WatchItem),
    Snapshot(WorldSnapshot),
    Entity(EntityValues),
    /// The selected entity is gone from the game.
    EntityGone(u64),
    /// A live edit did not reach the game.
    EditFailed(String),
    /// The game's action values, or `None` when it has no input map.
    InputLive(Option<(Vec<LiveAction>, u64)>),
    /// `prism_sound::live::SoundLive` as BRP answers it (the mix console).
    SoundLive(Option<serde_json::Value>),
    /// The game answered `prism.play.control`: is it paused now.
    Paused(bool),
    /// The game answered `prism.profile.poll`.
    Profile(Box<prism_slp::profile::Detail>),
    LinkLost(String),
    Exited {
        code: Option<i32>,
        signal: Option<i32>,
    },
}

/// Wakes the UI, but not for every line of a chatty game: at most every 100 ms, with a trailing
/// wake from the supervisor so the last lines of a burst are not left unseen.
struct Notifier {
    wake: Waker,
    last: AtomicU64,
    pending: AtomicBool,
}

impl Notifier {
    fn notify(&self, urgent: bool) {
        let now = unix_ms();
        let last = self.last.load(Ordering::Relaxed);
        if urgent || now.saturating_sub(last) >= 100 {
            self.last.store(now, Ordering::Relaxed);
            self.pending.store(false, Ordering::Relaxed);
            self.wake.wake();
        } else {
            self.pending.store(true, Ordering::Relaxed);
        }
    }

    fn pump(&self) {
        if self.pending.load(Ordering::Relaxed)
            && unix_ms().saturating_sub(self.last.load(Ordering::Relaxed)) >= 100
        {
            self.notify(true);
        }
    }
}

struct Control {
    /// The link threads end when this is set.
    stop_link: AtomicBool,
    /// 0: nothing, 1: terminate the group, 2: kill it.
    kill: AtomicU8,
}

struct Run {
    pid: u32,
    // the receiver is not `Sync`; the lock lets the session be a Bevy resource
    rx: Mutex<Receiver<Msg>>,
    control: Arc<Control>,
    expect_link: bool,
    started: Instant,
    threads: Vec<JoinHandle<()>>,
}

/// The values per second Details asks for by default (a setting: 2, 5, 10, 30).
pub const DEFAULT_RATE_HZ: u32 = 10;
/// Above this frame time (ms) the game is struggling: the Studio halves its asking rate.
const SLOW_FRAME_MS: f32 = 33.0;

/// How often, in milliseconds, the Hierarchy asks the game for its world: 100 while the answers
/// carry changes, then 250 and 500 as they come back empty (a world that stands still costs the
/// game next to nothing to watch; each ask is a pass over every entity on the game's main thread).
fn world_every(quiet_polls: u32) -> u64 {
    match quiet_polls {
        0..=9 => 100,
        10..=29 => 250,
        _ => 500,
    }
}

/// A live edit waiting for the link thread (`world.mutate_components`).
struct Mutation {
    entity: u64,
    component: String,
    path: String,
    value: Json,
}

/// One live edit: a field changed in the running game (the change set, PM1: volatile, S10 keeps
/// it on disk).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveEdit {
    pub entity: u64,
    pub entity_name: Option<String>,
    /// Where the entity came from (`None`: spawned by code, the edit cannot be kept).
    pub origin: Option<Origin>,
    /// The component's short name (`Transform`) and its type path.
    pub component: String,
    pub comp_path: String,
    /// The field as BRP writes it (`.translation.x`).
    pub field: String,
    /// The value when the first edit of this field happened, and now.
    pub start: Json,
    pub current: Json,
}

/// The value at a BRP field path (`.translation.x`, `.items[0]`, `.translation[1]`) of reflected
/// JSON; a `Vec3` is `[x, y, z]`, so `x`, `y`, `z` index an array.
pub fn json_at<'a>(v: &'a Json, path: &str) -> Option<&'a Json> {
    let mut cur = v;
    for part in path_parts(path) {
        cur = step(cur, &part)?;
    }
    Some(cur)
}

/// Sets the value at a BRP field path; false when the path is not there.
pub fn json_set(v: &mut Json, path: &str, new: Json) -> bool {
    let parts = path_parts(path);
    let Some((last, init)) = parts.split_last() else {
        *v = new;
        return true;
    };
    let mut cur = v;
    for part in init {
        match step_mut(cur, part) {
            Some(n) => cur = n,
            None => return false,
        }
    }
    match step_mut(cur, last) {
        Some(n) => {
            *n = new;
            true
        }
        None => false,
    }
}

fn path_parts(path: &str) -> Vec<String> {
    path.replace('[', ".")
        .replace(']', "")
        .split('.')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn index_of(part: &str, is_array: bool) -> Option<usize> {
    part.parse().ok().or(match (part, is_array) {
        ("x", true) => Some(0),
        ("y", true) => Some(1),
        ("z", true) => Some(2),
        _ => None,
    })
}

fn step<'a>(v: &'a Json, part: &str) -> Option<&'a Json> {
    match index_of(part, v.is_array()) {
        Some(i) if v.is_array() => v.get(i),
        _ => v.get(part),
    }
}

fn step_mut<'a>(v: &'a mut Json, part: &str) -> Option<&'a mut Json> {
    match index_of(part, v.is_array()) {
        Some(i) if v.is_array() => v.get_mut(i),
        _ => v.get_mut(part),
    }
}

/// What the Hierarchy and Details ask the link for.
#[derive(Clone)]
struct Want {
    live: Arc<AtomicBool>,
    /// Details is on screen: ask for the selected entity's values.
    details: Arc<AtomicBool>,
    selected: Arc<AtomicU64>,
    /// The short names of the sections that are open (`None`: all).
    open: Arc<Mutex<Option<Vec<String>>>>,
    /// Values per second for the selected entity.
    rate: Arc<AtomicU32>,
    /// The game's mean frame time in tenths of a millisecond (the sampler backs off when it grows).
    frame_x10: Arc<AtomicU32>,
    edits: Arc<Mutex<Vec<Mutation>>>,
    /// `prism.play.control` actions waiting for the link thread (`pause`, `resume`, `step`).
    control: Arc<Mutex<Vec<&'static str>>>,
    /// The input editor is on screen: read the game's action values (`bevy_gobo::InputLive`).
    input: Arc<AtomicBool>,
    /// The sound console is on screen: read the game's `prism_sound::live::SoundLive` and keep its meters on.
    sound: Arc<AtomicBool>,
    /// Console commands waiting for the link thread (`SoundLive.command`: `"<n> <verb> <argument>"`).
    sound_commands: Arc<Mutex<Vec<String>>>,
    /// The profiler's configuration and what to ask of the game (I8).
    profile: Arc<Mutex<ProfileWant>>,
}

/// What the Profiler asks of the game: the analyses to run (sent when they change) and a
/// request to capture a frame for the flame graph.
#[derive(Clone, Debug, Default)]
struct ProfileWant {
    cfg: prism_slp::profile::ProfileConfig,
    /// `cfg` changed since it was sent.
    dirty: bool,
    /// Capture the next frame as a flame graph.
    capture: bool,
}

/// One action's live value in the game (U3): what `bevy_gobo::InputLive` mirrors.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LiveAction {
    pub name: String,
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub pressed: bool,
}

/// `InputLive` as BRP's `world.get_resources` answers it: the actions and how many times the game
/// hot-reloaded the map.
pub fn parse_input_live(v: &serde_json::Value) -> Option<(Vec<LiveAction>, u64)> {
    let v = v.get("value").unwrap_or(v);
    let acts = v.get("actions")?.as_array()?;
    let out = acts
        .iter()
        .filter_map(|a| {
            Some(LiveAction {
                name: a.get("name")?.as_str()?.to_string(),
                kind: a.get("kind")?.as_str()?.to_string(),
                x: a.get("x")?.as_f64()? as f32,
                y: a.get("y")?.as_f64()? as f32,
                pressed: a.get("pressed")?.as_bool()?,
            })
        })
        .collect();
    Some((out, v.get("reloads").and_then(|r| r.as_u64()).unwrap_or(0)))
}

const NONE: u64 = u64::MAX;

/// The frames of the profiler's ring the Studio keeps.
pub const PROFILE_FRAMES: usize = 600;

/// See the module's docs.
pub struct Play {
    /// The last reload report the game logged (S12).
    last_report: Option<crate::reload::ReloadReport>,
    notifier: Arc<Notifier>,
    state: PlayState,
    run: Option<Run>,
    console: Console,
    hello: Option<Hello>,
    structured_logs: bool,
    profile: Option<Sample>,
    history: VecDeque<f32>,
    /// What the game last measured for the Profiler tab (empty while nothing is on).
    profile_detail: prism_slp::profile::Detail,
    detail_revision: u64,
    /// The frames the game reported, newest last ([`PROFILE_FRAMES`] of them).
    profile_frames: VecDeque<prism_slp::profile::FrameRec>,
    snapshot: Option<WorldSnapshot>,
    entity: Option<EntityValues>,
    /// The game's action values (U3), and how many times the game reloaded its map.
    input_live: Option<(Vec<LiveAction>, u64)>,
    input_revision: u64,
    /// The game's sound console board (S9), as BRP gave it.
    sound_live: Option<serde_json::Value>,
    sound_revision: u64,
    /// The change set: live edits since Play (volatile until S10).
    changes: Vec<LiveEdit>,
    want: Want,
    timings: Timings,
    link_up_ms: u64,
    started_ms: u64,
    latency_sum: f64,
    stop_requested: bool,
    pending: Vec<Pending>,
    recent: Vec<Recent>,
    root: PathBuf,
    reload_timeout: Duration,
    rust_noted: bool,
    revision: u64,
    live_revision: u64,
    world_revision: u64,
    port: u16,
    paused: bool,
    embed: Embed,
    token: String,
    /// How the current (or last) run was launched.
    mode: PlayMode,
}

impl Play {
    /// A Play for the project at `root`. `script_dirs` are project-relative directories that script
    /// paths in logs are relative to.
    pub fn new(root: &Path, script_dirs: &[String], wake: Waker) -> Self {
        Self {
            notifier: Arc::new(Notifier {
                wake: wake.clone(),
                last: AtomicU64::new(0),
                pending: AtomicBool::new(false),
            }),
            state: PlayState::Idle,
            run: None,
            console: Console::new(root, script_dirs),
            hello: None,
            structured_logs: false,
            profile: None,
            history: VecDeque::new(),
            profile_detail: Default::default(),
            detail_revision: 0,
            profile_frames: VecDeque::new(),
            snapshot: None,
            entity: None,
            input_live: None,
            input_revision: 0,
            sound_live: None,
            sound_revision: 0,
            changes: Vec::new(),
            want: Want {
                live: Arc::new(AtomicBool::new(false)),
                details: Arc::new(AtomicBool::new(false)),
                selected: Arc::new(AtomicU64::new(NONE)),
                open: Arc::default(),
                rate: Arc::new(AtomicU32::new(DEFAULT_RATE_HZ)),
                frame_x10: Arc::new(AtomicU32::new(0)),
                edits: Arc::default(),
                control: Arc::default(),
                input: Arc::new(AtomicBool::new(false)),
                sound: Arc::new(AtomicBool::new(false)),
                sound_commands: Arc::new(Mutex::new(Vec::new())),
                profile: Arc::default(),
            },
            timings: Timings::default(),
            link_up_ms: 0,
            started_ms: 0,
            latency_sum: 0.0,
            stop_requested: false,
            pending: Vec::new(),
            recent: Vec::new(),
            last_report: None,
            root: root.to_path_buf(),
            reload_timeout: RELOAD_TIMEOUT,
            rust_noted: false,
            revision: 1,
            live_revision: 1,
            world_revision: 1,
            port: 0,
            paused: false,
            mode: PlayMode::Debug,
            embed: Embed::new(wake),
            token: String::new(),
        }
    }

    // ---- what the UI reads ----

    /// A client for the running game's link (the checks ask it things BRP knows).
    pub fn client(&self) -> Option<Client> {
        (self.port != 0 && self.run.is_some()).then(|| Client::new(self.port, self.token.clone()))
    }

    /// The embedded Game view's stream and input (S13).
    pub fn embed(&self) -> &Embed {
        &self.embed
    }

    /// The game's virtual time is paused (it asked `prism.play.control`).
    pub fn mode(&self) -> PlayMode {
        self.mode
    }

    pub fn paused(&self) -> bool {
        self.paused && self.state.has_process()
    }

    /// Pause, Resume and Step need a game that answers `prism.play.control` (a `StudioLink` of this
    /// version, linked): without it the buttons are off.
    pub fn can_control(&self) -> bool {
        matches!(self.state, PlayState::Running { linked: true })
            && self
                .hello
                .as_ref()
                .is_some_and(|h| h.capabilities.iter().any(|c| c == "play.control"))
    }

    /// Pauses, or resumes if paused. No-op without [`Play::can_control`].
    pub fn toggle_pause(&mut self) {
        let action = if self.paused { "resume" } else { "pause" };
        self.queue_control(action);
    }

    /// Advances one frame (pauses first when running).
    pub fn step(&mut self) {
        self.queue_control("step");
    }

    fn queue_control(&mut self, action: &'static str) {
        if self.can_control() {
            self.want
                .control
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(action);
        }
    }

    pub fn state(&self) -> &PlayState {
        &self.state
    }

    pub fn console(&self) -> &Console {
        &self.console
    }

    pub fn console_mut(&mut self) -> &mut Console {
        &mut self.console
    }

    /// The game's hello, once it has answered.
    pub fn hello(&self) -> Option<&Hello> {
        self.hello.as_ref()
    }

    /// The latest profiler sample.
    pub fn profile(&self) -> Option<&Sample> {
        self.profile.as_ref()
    }

    /// Turns the Profiler's analyses on or off in the game (sent when they change; `active: false`
    /// stops every collection on the game's side).
    pub fn set_profile_config(&self, cfg: prism_slp::profile::ProfileConfig) {
        let mut w = self.want.profile.lock().unwrap_or_else(|e| e.into_inner());
        if w.cfg != cfg {
            w.cfg = cfg;
            w.dirty = true;
        }
    }

    /// The configuration the Studio asked for.
    pub fn profile_config(&self) -> prism_slp::profile::ProfileConfig {
        self.want
            .profile
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cfg
            .clone()
    }

    /// Capture the next frame of the game as a flame graph.
    pub fn capture_frame(&self) {
        self.want
            .profile
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capture = true;
    }

    /// What the game last measured for the Profiler.
    pub fn profile_detail(&self) -> &prism_slp::profile::Detail {
        &self.profile_detail
    }

    /// Forgets the frames the game reported (the Profiler's *Clear*).
    pub fn clear_profile_frames(&mut self) {
        self.profile_frames.clear();
    }

    /// The frames the game reported since the profiler went on, oldest first.
    pub fn profile_frames(&self) -> &VecDeque<prism_slp::profile::FrameRec> {
        &self.profile_frames
    }

    /// Moves whenever [`Play::profile_detail`] does.
    pub fn detail_revision(&self) -> u64 {
        self.detail_revision
    }

    /// The mean frame time of the last samples, oldest first, ms.
    pub fn history(&self) -> &VecDeque<f32> {
        &self.history
    }

    pub fn snapshot(&self) -> Option<&WorldSnapshot> {
        self.snapshot.as_ref()
    }

    /// The selected entity's live values.
    pub fn entity(&self) -> Option<&EntityValues> {
        self.entity.as_ref()
    }

    /// The game's action values while the input editor asks for them; `None` before the first
    /// answer or when the game has no input map. The number counts the game's map reloads.
    pub fn input_live(&self) -> Option<&(Vec<LiveAction>, u64)> {
        self.input_live.as_ref()
    }

    /// Bumped by every answer (a stream the editor watches).
    pub fn input_revision(&self) -> u64 {
        self.input_revision
    }

    /// The sound console is on screen (or not): the game keeps its meters and the loudness analyser on only while this is set.
    pub fn set_sound_wanted(&self, on: bool) {
        self.want.sound.store(on, Ordering::Relaxed);
    }

    /// Sends a console command (`"<n> <verb> <argument>"`) to the game's `SoundLive`.
    pub fn send_sound_command(&self, command: String) {
        self.want
            .sound_commands
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(command);
    }

    /// The game's sound board as BRP gave it (`SoundLive`), while the console asks for it.
    pub fn sound_live(&self) -> Option<&serde_json::Value> {
        self.sound_live.as_ref()
    }

    /// Bumped by every answer.
    pub fn sound_revision(&self) -> u64 {
        self.sound_revision
    }

    /// The input editor is on screen: ask the link for the action values.
    pub fn set_input_wanted(&self, on: bool) {
        self.want.input.store(on, Ordering::Relaxed);
    }

    pub fn timings(&self) -> &Timings {
        &self.timings
    }

    /// The game's process id while it runs.
    pub fn pid(&self) -> Option<u32> {
        self.run.as_ref().map(|r| r.pid)
    }

    /// When the process was started (Unix ms; 0 before the first launch): the console's clock.
    pub fn started_ms(&self) -> u64 {
        self.started_ms
    }

    /// The port the link listens on (0 before the first launch).
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Whether the game sent structured logs (so raw Bevy lines are not shown twice).
    pub fn has_structured_logs(&self) -> bool {
        self.structured_logs
    }

    /// Moves whenever the state, the hello or a profiler sample does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Moves whenever the snapshot or the entity values do.
    pub fn live_revision(&self) -> u64 {
        self.live_revision
    }

    /// Moves whenever the world's rows do (the Hierarchy's counter; entity values do not move it).
    pub fn world_revision(&self) -> u64 {
        self.world_revision
    }

    /// How long a saved file may take to show up as reloaded (tests shorten it).
    pub fn set_reload_timeout(&mut self, d: Duration) {
        self.reload_timeout = d;
    }

    /// The Hierarchy is on screen and bound: ask the game for its world (`prism.world.watch`).
    pub fn set_live_wanted(&self, on: bool) {
        self.want.live.store(on, Ordering::Relaxed);
    }

    /// Details is on screen and bound: ask for the selected entity's values.
    pub fn set_details_wanted(&self, on: bool) {
        self.want.details.store(on, Ordering::Relaxed);
    }

    /// The short names of the component sections that are open; `None`: all of them.
    pub fn set_open_components(&self, open: Option<Vec<String>>) {
        *self.want.open.lock().unwrap_or_else(|e| e.into_inner()) = open;
    }

    /// Values per second for the selected entity (2, 5, 10 or 30).
    pub fn set_rate_hz(&self, hz: u32) {
        self.want.rate.store(hz.clamp(1, 60), Ordering::Relaxed);
    }

    pub fn rate_hz(&self) -> u32 {
        self.want.rate.load(Ordering::Relaxed)
    }

    /// Writes a field of the running entity (`world.mutate_components`, behind the token) and
    /// records it in the change set. `field` is the BRP path (`.translation.x`), `value` what that
    /// field holds as reflection's JSON. False when no game is linked.
    pub fn live_edit(
        &mut self,
        entity: u64,
        component: &str,
        comp_path: &str,
        field: &str,
        value: Json,
    ) -> bool {
        if !matches!(self.state, PlayState::Running { linked: true }) {
            return false;
        }
        let start = self
            .entity
            .as_ref()
            .filter(|e| e.id == entity)
            .and_then(|e| e.components.iter().find(|c| c.name == component))
            .and_then(|c| c.value.as_ref())
            .and_then(|v| json_at(v, field).cloned());
        match self
            .changes
            .iter_mut()
            .find(|c| c.entity == entity && c.comp_path == comp_path && c.field == field)
        {
            Some(c) => c.current = value.clone(),
            None => {
                let row = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.rows.iter().find(|r| r.id == entity));
                self.changes.push(LiveEdit {
                    entity,
                    entity_name: row.and_then(|r| r.name.clone()),
                    origin: row.and_then(|r| r.origin.clone()),
                    component: component.to_string(),
                    comp_path: comp_path.to_string(),
                    field: field.to_string(),
                    start: start.unwrap_or(Json::Null),
                    current: value.clone(),
                });
            }
        }
        // what the field holds now, before the game's next answer
        if let Some(e) = self.entity.as_mut().filter(|e| e.id == entity)
            && let Some(v) = e
                .components
                .iter_mut()
                .find(|c| c.name == component)
                .and_then(|c| c.value.as_mut())
        {
            json_set(v, field, value.clone());
            self.live_revision += 1;
        }
        self.queue_mutation(entity, comp_path, field, value);
        true
    }

    fn queue_mutation(&self, entity: u64, comp_path: &str, field: &str, value: Json) {
        self.want
            .edits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Mutation {
                entity,
                component: comp_path.to_string(),
                path: field.to_string(),
                value,
            });
    }

    /// The live edits since Play, in the order they were first made.
    pub fn live_changes(&self) -> &[LiveEdit] {
        &self.changes
    }

    /// Writes one edit's start value back to the game and drops it from the change set.
    pub fn revert_live(&mut self, i: usize) {
        if i >= self.changes.len() {
            return;
        }
        let c = self.changes.remove(i);
        if self.state.has_process() {
            if let Some(e) = self.entity.as_mut().filter(|e| e.id == c.entity)
                && let Some(v) = e
                    .components
                    .iter_mut()
                    .find(|k| k.name == c.component)
                    .and_then(|k| k.value.as_mut())
            {
                json_set(v, &c.field, c.start.clone());
                self.live_revision += 1;
            }
            self.queue_mutation(c.entity, &c.comp_path, &c.field, c.start);
        }
    }

    /// Writes every start value back (the game is still running) and empties the change set.
    pub fn discard_live(&mut self) {
        while !self.changes.is_empty() {
            self.revert_live(self.changes.len() - 1);
        }
    }

    /// Empties the change set without touching the game (its edits were kept in the documents).
    pub fn forget_live(&mut self) {
        self.changes.clear();
    }

    /// The entity whose values the Live page shows (`None`: none).
    pub fn select_entity(&mut self, id: Option<u64>) {
        self.want
            .selected
            .store(id.unwrap_or(NONE), Ordering::Relaxed);
        if self.entity.as_ref().map(|e| e.id) != id {
            self.entity = None;
            self.live_revision += 1;
        }
    }

    pub fn selected_entity(&self) -> Option<u64> {
        match self.want.selected.load(Ordering::Relaxed) {
            NONE => None,
            id => Some(id),
        }
    }

    // ---- driving it ----

    /// Play was pressed and Cargo starts.
    pub fn begin_build(&mut self) {
        self.timings = Timings {
            requested: Some(Instant::now()),
            ..Timings::default()
        };
        self.set_state(PlayState::Building);
        self.note(Level::Info, "Play: building the game…", None);
    }

    /// The build ended without an executable to run.
    pub fn build_failed(&mut self, cancelled: bool, errors: usize) {
        self.set_state(PlayState::BuildFailed { cancelled, errors });
        let text = if cancelled {
            "Play: the build was cancelled".to_string()
        } else {
            format!(
                "Play: the build failed ({errors} error{}); the game was not started",
                if errors == 1 { "" } else { "s" }
            )
        };
        self.note(
            if cancelled { Level::Warn } else { Level::Error },
            text,
            None,
        );
    }

    /// The build part took this long.
    pub fn build_took(&mut self, d: Duration) {
        self.timings.build = Some(d);
    }

    /// Starts the game. `Err` if the process cannot start (the state is then `BuildFailed`-like:
    /// a Studio note says why).
    pub fn launch(&mut self, opts: PlayOptions) -> io::Result<()> {
        if self.state.has_process() {
            return Err(io::Error::other("the game is already running"));
        }
        let port = prism_slp::free_port();
        let token = prism_slp::new_token();
        let token_for_client = token.clone();
        let mut cmd = Command::new(&opts.exe);
        cmd.current_dir(&opts.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env(prism_slp::ENV_PORT, port.to_string())
            .env(prism_slp::ENV_TOKEN, &token);
        if !opts.standalone {
            cmd.env(prism_slp::ENV_PARENT, std::process::id().to_string())
                .env("PRISM_STUDIO", "1")
                // a Gobo game that opts in listens here for the debugger (S12)
                .env(crate::debug::ENV_ADDR, crate::debug::Debugger::DEFAULT_ADDR);
        }
        self.mode = if opts.standalone {
            PlayMode::Standalone
        } else {
            PlayMode::Debug
        };
        if opts.expect_link && !opts.standalone && self.embed.wants_embedded() {
            // the game's window never shows: the Game view has its picture (S13)
            cmd.env("PRISM_EMBED", "1");
        }
        if std::env::var_os("RUST_BACKTRACE").is_none() {
            cmd.env("RUST_BACKTRACE", "1");
        }
        for (k, v) in &opts.env {
            cmd.env(k, v);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.set_state(PlayState::BuildFailed {
                    cancelled: false,
                    errors: 0,
                });
                self.note(
                    Level::Error,
                    format!("Play: cannot start {}: {e}", opts.exe.display()),
                    None,
                );
                return Err(e);
            }
        };
        let pid = child.id();
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let (tx, rx) = mpsc::channel::<Msg>();
        let control = Arc::new(Control {
            stop_link: AtomicBool::new(false),
            kill: AtomicU8::new(0),
        });
        let (out_done, err_done) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let mut threads = Vec::new();
        for (stream, is_err, done) in [
            (
                Box::new(stdout) as Box<dyn io::Read + Send>,
                false,
                out_done.clone(),
            ),
            (Box::new(stderr), true, err_done.clone()),
        ] {
            let (tx, n) = (tx.clone(), self.notifier.clone());
            threads.push(thread::spawn(move || {
                for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                    let text = String::from_utf8_lossy(&line)
                        .trim_end_matches('\r')
                        .to_string();
                    let _ = tx.send(Msg::Line {
                        stderr: is_err,
                        text,
                    });
                    n.notify(false);
                }
                done.store(true, Ordering::SeqCst);
            }));
        }
        // the supervisor: wait, kill on request, then tell the others
        {
            let (tx, n, control) = (tx.clone(), self.notifier.clone(), control.clone());
            threads.push(thread::spawn(move || {
                let mut term_at: Option<Instant> = None;
                let status = loop {
                    match child.try_wait() {
                        Ok(Some(s)) => break Some(s),
                        Ok(None) => {}
                        Err(_) => break None,
                    }
                    let want = control.kill.load(Ordering::SeqCst);
                    if want >= 1 && term_at.is_none() {
                        term_at = Some(Instant::now());
                        signal_group(pid, false);
                    }
                    if want >= 2 || term_at.is_some_and(|t| t.elapsed() >= STOP_GRACE) {
                        signal_group(pid, true);
                    }
                    n.pump();
                    thread::sleep(Duration::from_millis(10));
                };
                // the last lines (a panic's message) are read before the exit is told
                let t = Instant::now();
                while !(out_done.load(Ordering::SeqCst) && err_done.load(Ordering::SeqCst))
                    && t.elapsed() < Duration::from_secs(1)
                {
                    thread::sleep(Duration::from_millis(5));
                }
                control.stop_link.store(true, Ordering::SeqCst);
                let (code, signal) = match status {
                    Some(s) => (s.code(), exit_signal(&s)),
                    None => (None, None),
                };
                let _ = tx.send(Msg::Exited { code, signal });
                n.notify(true);
            }));
        }
        if opts.expect_link {
            let client = Client::new(port, token);
            {
                let control = control.clone();
                self.embed.start(client.clone(), move || {
                    control.stop_link.load(Ordering::SeqCst)
                });
            }
            {
                let (tx, n, control) = (tx.clone(), self.notifier.clone(), control.clone());
                let started = Instant::now();
                let want = self.want.clone();
                threads.push(thread::spawn(move || {
                    link_thread(client, tx, n, control, started, want)
                }));
            }
        }
        self.port = port;
        self.token = token_for_client;
        self.hello = None;
        self.structured_logs = false;
        self.profile = None;
        self.history.clear();
        self.profile_frames.clear();
        self.profile_detail = Default::default();
        self.paused = false;
        self.want
            .control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.snapshot = None;
        self.entity = None;
        self.input_live = None;
        self.sound_live = None;
        self.changes.clear();
        self.pending.clear();
        self.recent.clear();
        self.rust_noted = false;
        self.stop_requested = false;
        self.latency_sum = 0.0;
        self.timings.spawn_to_hello = None;
        self.timings.total = None;
        self.timings.log_latency_ms = None;
        self.timings.log_latency_mean_ms = None;
        self.timings.log_latency_max_ms = None;
        self.timings.log_latency_count = 0;
        self.link_up_ms = 0;
        self.started_ms = unix_ms();
        self.run = Some(Run {
            pid,
            rx: Mutex::new(rx),
            control,
            expect_link: opts.expect_link,
            started: Instant::now(),
            threads,
        });
        let name = opts
            .exe
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.note(
            Level::Info,
            format!("Play: started {name} (pid {pid})"),
            None,
        );
        if opts.expect_link {
            self.set_state(PlayState::Starting);
        } else if opts.standalone {
            self.set_state(PlayState::Running { linked: false });
            self.timings.total = self.timings.requested.map(|t| t.elapsed());
            self.note(
                Level::Info,
                "Run Standalone: a release build in its own window, as it ships (no Studio link, no debugger).",
                None,
            );
        } else {
            self.set_state(PlayState::Running { linked: false });
            self.timings.total = self.timings.requested.map(|t| t.elapsed());
            self.note(
                Level::Warn,
                "The game was built without the Studio link: its output shows here, but there is no hierarchy, profiler or reload confirmation. Add the `studio` feature (docs/studio.md, \"Play\").",
                None,
            );
        }
        Ok(())
    }

    /// Asks the game to end (SIGTERM to its process group, SIGKILL after [`STOP_GRACE`]).
    pub fn stop(&mut self) {
        if let Some(run) = &self.run {
            self.stop_requested = true;
            run.control.kill.store(1, Ordering::SeqCst);
            if self.state != PlayState::Stopping {
                self.set_state(PlayState::Stopping);
            }
        }
    }

    /// Kills the game at once and waits a moment for the threads (the Studio is closing).
    pub fn shutdown(&mut self) {
        if let Some(run) = self.run.take() {
            run.control.kill.store(2, Ordering::SeqCst);
            run.control.stop_link.store(true, Ordering::SeqCst);
            join_within(run.threads, Duration::from_secs(2));
        }
    }

    /// Forgets how the last run ended (Play is idle again).
    pub fn reset(&mut self) {
        if !self.state.is_active() {
            self.set_state(PlayState::Idle);
        }
    }

    /// A note from the Studio in the console.
    pub fn note(&mut self, level: Level, text: impl Into<String>, at: Option<SourceRef>) {
        self.console.push_studio(level, text, at, unix_ms());
    }

    /// A file changed while the game may be running: expect it to reload (or say it cannot).
    pub fn note_changed(&mut self, rel: &str, class: ChangeClass) -> Option<ReloadNote> {
        if !matches!(self.state, PlayState::Running { .. }) {
            return None;
        }
        match class {
            ChangeClass::Rust => {
                if self.rust_noted {
                    return None;
                }
                self.rust_noted = true;
                self.note(
                    Level::Info,
                    format!("{rel} changed: restart the game to run the new code"),
                    Some(SourceRef {
                        rel: rel.to_string(),
                        line: 1,
                    }),
                );
                Some(ReloadNote {
                    rel: rel.to_string(),
                    outcome: ReloadOutcome::NeedsRestart,
                    report: None,
                })
            }
            _ => {
                // when the file was written: the game's reload is measured from there, however
                // late our watcher noticed
                let save_ms = std::fs::metadata(self.root.join(rel))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or_else(unix_ms, |d| d.as_millis() as u64)
                    .min(unix_ms());
                // the game may have reloaded it already
                let hit = self.recent.iter().position(|r| {
                    !r.claimed
                        && r.ts_ms + 500 >= save_ms
                        && match (&r.kind, class) {
                            (RecentKind::Asset(path, _), ChangeClass::Asset) => {
                                rel == path || rel.ends_with(&format!("/{path}"))
                            }
                            (RecentKind::Script(_), ChangeClass::Script) => true,
                            _ => false,
                        }
                });
                if let Some(i) = hit {
                    self.recent[i].claimed = true;
                    let ts = self.recent[i].ts_ms;
                    let outcome = match &self.recent[i].kind {
                        RecentKind::Script(Some(why)) => ReloadOutcome::Rejected(why.clone()),
                        _ => ReloadOutcome::Reloaded {
                            ms: ts.saturating_sub(save_ms),
                        },
                    };
                    return Some(self.make_note(rel, outcome));
                }
                // a save is often several writes: one expectation per file
                self.pending.retain(|p| p.rel != rel);
                self.pending.push(Pending {
                    rel: rel.to_string(),
                    class,
                    at: Instant::now(),
                    at_ms: save_ms,
                });
                None
            }
        }
    }

    // ---- folding what the threads produced ----

    /// Takes in the messages of the threads and the timeouts. Cheap when there is nothing.
    pub fn poll(&mut self) -> PlayChange {
        let mut ch = PlayChange::default();
        self.notifier.pump();
        let msgs: Vec<Msg> = match &self.run {
            Some(r) => {
                r.rx.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .try_iter()
                    .collect()
            }
            None => Vec::new(),
        };
        for m in msgs {
            self.apply(m, &mut ch);
        }
        // a game that never says hello: it runs, unlinked
        if let (PlayState::Starting, Some(run)) = (&self.state, &self.run)
            && run.expect_link
            && run.started.elapsed() > HELLO_TIMEOUT
        {
            self.link_missing(
                "the game did not answer prism.hello in two minutes",
                &mut ch,
            );
        }
        // saved files that nothing confirmed
        let now = Instant::now();
        let mut i = 0;
        while i < self.pending.len() {
            if now.duration_since(self.pending[i].at) >= self.reload_timeout {
                let p = self.pending.remove(i);
                self.finish_reload(&p.rel, ReloadOutcome::NotSeen, &mut ch);
            } else {
                i += 1;
            }
        }
        // reloads that no save claimed: say so after a moment (the save may still be on its way)
        let mut told = Vec::new();
        for r in &mut self.recent {
            if !r.claimed && !r.told && r.at.elapsed() > Duration::from_millis(1500) {
                r.told = true;
                if let RecentKind::Asset(path, kind) = &r.kind {
                    told.push(format!("The game reloaded {path} ({kind})"));
                }
            }
        }
        for t in told {
            self.note(Level::Info, t, None);
            ch.console = true;
        }
        self.recent
            .retain(|r| r.at.elapsed() < Duration::from_secs(15));
        ch
    }

    fn set_state(&mut self, s: PlayState) {
        if self.state != s {
            self.state = s;
            self.revision += 1;
        }
    }

    fn link_missing(&mut self, why: &str, ch: &mut PlayChange) {
        if matches!(self.state, PlayState::Starting) {
            self.set_state(PlayState::Running { linked: false });
            self.timings.total = self.timings.requested.map(|t| t.elapsed());
        }
        self.note(
            Level::Warn,
            format!("No link to the game: {why}. Its output still shows here."),
            None,
        );
        ch.state = true;
        ch.console = true;
    }

    fn apply(&mut self, m: Msg, ch: &mut PlayChange) {
        match m {
            Msg::Line { stderr, text } => {
                self.console
                    .push_line(stderr, &text, self.structured_logs, unix_ms());
                ch.console = true;
            }
            Msg::Hello(h, took) => {
                self.structured_logs = h.capabilities.iter().any(|c| c == "logs");
                if self.structured_logs {
                    self.console.drop_raw_bevy();
                }
                self.link_up_ms = unix_ms();
                self.timings.spawn_to_hello = Some(took);
                self.timings.total = self.timings.requested.map(|t| t.elapsed());
                self.note(
                    Level::Info,
                    format!(
                        "Linked: {} (pid {}, Bevy {}) answered prism.hello in {} ms",
                        h.game,
                        h.pid,
                        h.bevy,
                        took.as_millis()
                    ),
                    None,
                );
                self.hello = Some(*h);
                if matches!(self.state, PlayState::Starting) {
                    self.set_state(PlayState::Running { linked: true });
                }
                self.revision += 1;
                ch.state = true;
                ch.console = true;
            }
            Msg::NoHello(why) => self.link_missing(&why, ch),
            Msg::Event(WatchItem::Log(_, ev)) => {
                if ev.ts_ms >= self.link_up_ms && self.link_up_ms > 0 {
                    let ms = unix_ms().saturating_sub(ev.ts_ms) as f64;
                    let n = self.timings.log_latency_count + 1;
                    self.latency_sum += ms;
                    self.timings.log_latency_count = n;
                    self.timings.log_latency_ms = Some(ms);
                    self.timings.log_latency_mean_ms = Some(self.latency_sum / n as f64);
                    self.timings.log_latency_max_ms =
                        Some(self.timings.log_latency_max_ms.map_or(ms, |m| m.max(ms)));
                }
                self.script_reload_log(&ev, ch);
                self.console.push_event(&ev);
                ch.console = true;
            }
            Msg::Event(WatchItem::Profile(s)) => {
                if self.history.len() == HISTORY {
                    self.history.pop_front();
                }
                self.history.push_back(s.mean_ms);
                self.want
                    .frame_x10
                    .store((s.mean_ms * 10.0) as u32, Ordering::Relaxed);
                self.profile = Some(s);
                self.revision += 1;
                ch.profile = true;
            }
            Msg::Event(WatchItem::Asset(a)) => {
                let hit = self
                    .pending
                    .iter()
                    .position(|p| p.rel == a.path || p.rel.ends_with(&format!("/{}", a.path)));
                match hit {
                    Some(i) => {
                        let p = self.pending.remove(i);
                        let ms = a.ts_ms.saturating_sub(p.at_ms);
                        self.finish_reload(&p.rel, ReloadOutcome::Reloaded { ms }, ch);
                    }
                    None => self.recent.push(Recent {
                        ts_ms: a.ts_ms,
                        at: Instant::now(),
                        kind: RecentKind::Asset(a.path, a.kind),
                        claimed: false,
                        told: false,
                    }),
                }
            }
            Msg::Snapshot(s) => {
                self.snapshot = Some(s);
                self.world_revision += 1;
                self.live_revision += 1;
                ch.live = true;
            }
            Msg::Profile(d) => {
                let last = self.profile_frames.back().map_or(0, |f| f.frame);
                for f in d.frames.iter().filter(|f| f.frame > last) {
                    if self.profile_frames.len() == PROFILE_FRAMES {
                        self.profile_frames.pop_front();
                    }
                    self.profile_frames.push_back(f.clone());
                }
                self.profile_detail = *d;
                self.detail_revision += 1;
                ch.detail = true;
            }
            Msg::Paused(p) => {
                if p != self.paused {
                    self.paused = p;
                    self.note(
                        Level::Info,
                        if p { "Play: paused" } else { "Play: resumed" },
                        None,
                    );
                    self.revision += 1;
                    ch.state = true;
                }
            }
            Msg::EntityGone(id) => {
                if Some(id) == self.selected_entity() && self.entity.take().is_some() {
                    self.live_revision += 1;
                    ch.live = true;
                }
            }
            Msg::InputLive(v) => {
                self.input_live = v;
                self.input_revision += 1;
            }
            Msg::SoundLive(v) => {
                self.sound_live = v;
                self.sound_revision += 1;
            }
            Msg::EditFailed(why) => {
                self.note(Level::Error, format!("A live edit failed: {why}"), None);
                ch.console = true;
            }
            Msg::Entity(e) => {
                if Some(e.id) == self.selected_entity() {
                    self.entity = Some(e);
                    self.live_revision += 1;
                    ch.live = true;
                }
            }
            Msg::LinkLost(why) => {
                if self.state.has_process() && !self.stop_requested {
                    self.note(
                        Level::Warn,
                        format!("The link to the game dropped: {why}"),
                        None,
                    );
                    ch.console = true;
                }
            }
            Msg::Exited { code, signal } => self.exited(code, signal, ch),
        }
    }

    /// Bevy's file watcher is not the only thing that reloads: the Gobo plugin says so in a log.
    fn script_reload_log(&mut self, ev: &prism_slp::LogEvent, ch: &mut PlayChange) {
        if !ev.target.contains("bevy_gobo") {
            return;
        }
        let scripts: Vec<(String, u64)> = self
            .pending
            .iter()
            .filter(|p| p.class == ChangeClass::Script)
            .map(|p| (p.rel.clone(), p.at_ms))
            .collect();
        if let Some(r) = crate::reload::parse(&ev.message) {
            self.last_report = Some(r);
        }
        let outcome = if ev.message.starts_with("reloaded:") {
            Some(None)
        } else if ev.message.starts_with("reload rejected") {
            Some(Some(
                ev.message
                    .lines()
                    .skip(1)
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("see the console")
                    .trim()
                    .to_string(),
            ))
        } else {
            None
        };
        let Some(why) = outcome else { return };
        if scripts.is_empty() {
            self.recent.push(Recent {
                ts_ms: ev.ts_ms,
                at: Instant::now(),
                kind: RecentKind::Script(why),
                claimed: false,
                told: false,
            });
            return;
        }
        for (rel, at_ms) in scripts {
            self.pending.retain(|p| p.rel != rel);
            let o = match &why {
                None => ReloadOutcome::Reloaded {
                    ms: ev.ts_ms.saturating_sub(at_ms),
                },
                Some(w) => ReloadOutcome::Rejected(w.clone()),
            };
            self.finish_reload(&rel, o, ch);
        }
    }

    fn finish_reload(&mut self, rel: &str, outcome: ReloadOutcome, ch: &mut PlayChange) {
        let note = self.make_note(rel, outcome);
        ch.console = true;
        ch.notes.push(note);
    }

    /// Writes the confirmation in the console and returns it.
    fn make_note(&mut self, rel: &str, outcome: ReloadOutcome) -> ReloadNote {
        let (level, text) = match &outcome {
            ReloadOutcome::Reloaded { ms } => (
                Level::Info,
                format!("✓ {rel} reloaded in the game ({ms} ms after the save)"),
            ),
            ReloadOutcome::Rejected(why) => (
                Level::Error,
                format!("✗ the game rejected {rel}: {why} (the old one keeps running)"),
            ),
            ReloadOutcome::NotSeen => (
                Level::Warn,
                format!(
                    "{rel} was saved but the game has not reloaded it (is its file watcher on?)"
                ),
            ),
            ReloadOutcome::NeedsRestart => {
                (Level::Info, format!("{rel} changed: restart the game"))
            }
        };
        let at = Some(SourceRef {
            rel: rel.to_string(),
            line: 1,
        });
        self.note(level, text, at);
        let report = match outcome {
            ReloadOutcome::Reloaded { .. } | ReloadOutcome::Rejected(_) => self.last_report.clone(),
            _ => None,
        };
        if let Some(r) = report.as_ref().filter(|r| r.rejected.is_none()) {
            self.note(Level::Info, format!("  {}", r.summary()), None);
        }
        ReloadNote {
            rel: rel.to_string(),
            outcome,
            report,
        }
    }

    fn exited(&mut self, code: Option<i32>, signal: Option<i32>, ch: &mut PlayChange) {
        let run = self.run.take();
        self.embed.end();
        if let Some(run) = run {
            run.control.stop_link.store(true, Ordering::SeqCst);
            join_within(run.threads, Duration::from_millis(250));
        }
        // what the link kept for the last moments: the structured events that did not arrive yet
        // are lost with the stream; the raw lines were all read before this message
        self.snapshot = None;
        self.entity = None;
        self.input_live = None;
        self.sound_live = None;
        self.pending.clear();
        let by_user = self.stop_requested;
        let clean = code == Some(0);
        if by_user || clean {
            let text = if by_user {
                "Game stopped".to_string()
            } else {
                "Game exited (0)".to_string()
            };
            self.note(Level::Info, text, None);
            self.set_state(PlayState::Stopped { code, by_user });
        } else {
            let summary = self.crash_summary(code, signal);
            let at = self
                .console
                .iter()
                .rev()
                .take(60)
                .find(|e| e.message.contains("panicked at") && e.at.is_some())
                .and_then(|e| e.at.clone());
            self.note(Level::Error, format!("Game crashed: {summary}"), at);
            self.set_state(PlayState::Crashed {
                code,
                signal,
                summary,
            });
        }
        ch.state = true;
        ch.console = true;
        ch.live = true;
    }

    fn crash_summary(&self, code: Option<i32>, signal: Option<i32>) -> String {
        let how = match (code, signal) {
            (_, Some(s)) => format!("killed by signal {s}"),
            (Some(c), _) => format!("exit code {c}"),
            _ => "ended abnormally".into(),
        };
        // the panic's message is the line after "panicked at <place>:" (or on it, in newer Rust)
        let lines = self.console.tail_text(60);
        let panic = lines
            .iter()
            .position(|l| l.contains("panicked at"))
            .map(|i| {
                let first = lines[i].trim().to_string();
                match lines.get(i + 1) {
                    Some(next) if first.ends_with(':') && !next.trim().is_empty() => {
                        format!("{first} {}", next.trim())
                    }
                    _ => first,
                }
            });
        match panic {
            Some(p) => format!("{how}; {p}"),
            None => how,
        }
    }
}

impl Drop for Play {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Waits for a run's threads, but no longer than `limit`; the ones still going are left to end by
/// themselves. A thread that reads the game's output ends when **every** process that holds it is gone,
/// and the game may have left one behind: the Studio must not freeze until then.
fn join_within(threads: Vec<JoinHandle<()>>, limit: Duration) {
    let t = Instant::now();
    while threads.iter().any(|h| !h.is_finished()) && t.elapsed() < limit {
        thread::sleep(Duration::from_millis(5));
    }
    for h in threads.into_iter().filter(JoinHandle::is_finished) {
        let _ = h.join();
    }
}

#[cfg(unix)]
fn signal_group(pid: u32, hard: bool) {
    let signal = if hard { libc::SIGKILL } else { libc::SIGTERM };
    // SAFETY: `kill(2)` on a pid we spawned, which leads its own process group (`process_group(0)`).
    let ok = unsafe { libc::kill(-(pid as i32), signal) } == 0;
    if !ok {
        // SAFETY: as above, the process itself.
        unsafe { libc::kill(pid as i32, signal) };
    }
}

#[cfg(not(unix))]
fn signal_group(_pid: u32, _hard: bool) {}

#[cfg(unix)]
fn exit_signal(s: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    s.signal()
}

#[cfg(not(unix))]
fn exit_signal(_s: &std::process::ExitStatus) -> Option<i32> {
    None
}

/// The link thread: hello, then the event stream, then (while wanted) the world.
fn link_thread(
    client: Client,
    tx: Sender<Msg>,
    n: Arc<Notifier>,
    control: Arc<Control>,
    started: Instant,
    want: Want,
) {
    let send = |m: Msg, urgent: bool| {
        let _ = tx.send(m);
        n.notify(urgent);
    };
    // 1. hello
    let hello = loop {
        if control.stop_link.load(Ordering::SeqCst) {
            return;
        }
        match client.hello(Duration::from_millis(800)) {
            Ok(h) => break h,
            Err(ClientError::Status(401)) => {
                send(
                    Msg::NoHello("the game refused the session token".into()),
                    true,
                );
                return;
            }
            Err(_) => {}
        }
        if started.elapsed() > HELLO_TIMEOUT {
            send(
                Msg::NoHello("the game did not answer in two minutes".into()),
                true,
            );
            return;
        }
        thread::sleep(Duration::from_millis(25));
    };
    let watch = hello.capabilities.iter().any(|c| c == "world.watch");
    send(Msg::Hello(Box::new(hello), started.elapsed()), true);
    // 2. the event stream, on its own thread (it blocks)
    let watcher = {
        let (client, tx, n, control) = (client.clone(), tx.clone(), n.clone(), control.clone());
        thread::spawn(move || {
            let mut log_cursor = 0u64;
            let mut asset_cursor = 0u64;
            while !control.stop_link.load(Ordering::SeqCst) {
                let query =
                    format!("topics=log,profile,asset&log={log_cursor}&asset={asset_cursor}");
                let mut w = match client.watch(&query) {
                    Ok(w) => w,
                    Err(_) => {
                        thread::sleep(Duration::from_millis(200));
                        continue;
                    }
                };
                let mut idle = 0;
                while !control.stop_link.load(Ordering::SeqCst) {
                    match w.read_next() {
                        Ok(Next::Item(item)) => {
                            idle = 0;
                            match &item {
                                WatchItem::Log(seq, _) => log_cursor = *seq,
                                WatchItem::Asset(_) => asset_cursor += 1,
                                WatchItem::Profile(_) => {}
                            }
                            let _ = tx.send(Msg::Event(item));
                            n.notify(false);
                        }
                        Ok(Next::Idle) => {
                            idle += 1;
                            if idle > 5 {
                                break;
                            }
                        }
                        Ok(Next::Closed) | Err(_) => break,
                    }
                }
                if !control.stop_link.load(Ordering::SeqCst) {
                    let _ = tx.send(Msg::LinkLost("the event stream ended".into()));
                    n.notify(true);
                    thread::sleep(Duration::from_millis(500));
                }
            }
        })
    };
    // a new game knows nothing of the Profiler's configuration: send it
    want.profile.lock().unwrap_or_else(|e| e.into_inner()).dirty = true;
    // 3. requests while the Hierarchy and Details are on screen
    let long_ago = Instant::now() - Duration::from_secs(60);
    let (mut snap_at, mut ent_at) = (long_ago, long_ago);
    let mut was_live = false;
    let mut input_at = long_ago;
    let mut sound_at = long_ago;
    let mut sound_was = false;
    let mut prof_at = long_ago;
    let mut prof_cursor = 0u64;
    let mut cursor: Option<u64> = None;
    // consecutive world polls that found nothing new (the polling backs off, see `world_every`)
    let mut quiet_polls = 0u32;
    let mut mirror = WorldSnapshot::default();
    let mut held = WatchedEntity::default();
    let mut held_names: Vec<String> = Vec::new();
    let mut last_selected = NONE;
    while !control.stop_link.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(40));
        let actions: Vec<&'static str> =
            std::mem::take(&mut *want.control.lock().unwrap_or_else(|e| e.into_inner()));
        for action in actions {
            if let Ok(v) = client.call(
                "prism.play.control",
                json!({ "action": action }),
                Duration::from_secs(3),
            ) && let Some(p) = v.get("paused").and_then(serde_json::Value::as_bool)
            {
                send(Msg::Paused(p), true);
            }
        }
        // live edits go first, in order, whatever is on screen
        let edits: Vec<Mutation> =
            std::mem::take(&mut *want.edits.lock().unwrap_or_else(|e| e.into_inner()));
        for m in edits {
            if let Err(e) = client.call(
                "world.mutate_components",
                json!({"entity": m.entity, "component": m.component, "path": m.path, "value": m.value}),
                Duration::from_secs(3),
            ) {
                send(Msg::EditFailed(e.to_string()), false);
            }
        }
        let live = want.live.load(Ordering::Relaxed);
        if live != was_live {
            was_live = live;
            cursor = None;
            quiet_polls = 0;
            mirror = WorldSnapshot::default();
            snap_at = long_ago;
        }
        // the game is struggling: ask half as often
        let slow = want.frame_x10.load(Ordering::Relaxed) as f32 > SLOW_FRAME_MS * 10.0;
        let back_off = if slow { 2 } else { 1 };
        if live {
            let every = if watch {
                world_every(quiet_polls)
            } else {
                1000
            } * back_off;
            if snap_at.elapsed() >= Duration::from_millis(every) {
                snap_at = Instant::now();
                if watch {
                    match client.call(
                        "prism.world.watch",
                        json!({"cursor": cursor, "limit": SNAPSHOT_LIMIT}),
                        Duration::from_secs(3),
                    ) {
                        Ok(v) => match apply_world(&mut mirror, &v) {
                            Some(d) => {
                                let first = cursor.is_none();
                                cursor = Some(d.seq);
                                quiet_polls = if d.any() || first {
                                    0
                                } else {
                                    quiet_polls.saturating_add(1)
                                };
                                if d.any() || first {
                                    send(Msg::Snapshot(mirror.clone()), false);
                                }
                            }
                            None => cursor = None,
                        },
                        Err(_) => cursor = None, // the supervisor says why
                    }
                } else if let Ok(v) = client.call(
                    "prism.world.snapshot",
                    json!({"limit": SNAPSHOT_LIMIT}),
                    Duration::from_secs(3),
                ) && let Some(s) = WorldSnapshot::from_json(&v)
                {
                    send(Msg::Snapshot(s), false);
                }
            }
        }
        // the Profiler: its analyses when they change, then what they measured, four times a second
        {
            let (cfg, dirty, capture) = {
                let mut w = want.profile.lock().unwrap_or_else(|e| e.into_inner());
                let out = (w.cfg.clone(), w.dirty, w.capture);
                w.dirty = false;
                w.capture = false;
                out
            };
            if dirty {
                let _ = client.call(
                    "prism.profile.config",
                    cfg.to_json(),
                    Duration::from_secs(3),
                );
                prof_cursor = 0;
            }
            if cfg.active && (dirty || capture || prof_at.elapsed() >= Duration::from_millis(250)) {
                prof_at = Instant::now();
                if let Ok(v) = client.call(
                    "prism.profile.poll",
                    json!({"since": prof_cursor, "capture": capture}),
                    Duration::from_secs(3),
                ) {
                    let d = prism_slp::profile::Detail::from_json(&v);
                    prof_cursor = d.frame;
                    send(Msg::Profile(Box::new(d)), false);
                }
            }
        }
        // the sound console (S9): the board ten times a second while it is on screen; the game keeps its meters on only while asked to
        let sound = want.sound.load(Ordering::Relaxed);
        if sound != sound_was {
            sound_was = sound;
            let _ = client.call(
                "world.mutate_resources",
                json!({"resource": "prism_sound::live::SoundLive", "path": ".wanted", "value": sound}),
                Duration::from_secs(2),
            );
            if !sound {
                send(Msg::SoundLive(None), false);
            }
        }
        if sound {
            let commands: Vec<String> = std::mem::take(
                &mut *want
                    .sound_commands
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()),
            );
            for command in commands {
                let _ = client.call(
                    "world.mutate_resources",
                    json!({"resource": "prism_sound::live::SoundLive", "path": ".command", "value": command}),
                    Duration::from_secs(2),
                );
            }
            if sound_at.elapsed() >= Duration::from_millis(100) {
                sound_at = Instant::now();
                match client.call(
                    "world.get_resources",
                    json!({"resource": "prism_sound::live::SoundLive"}),
                    Duration::from_secs(2),
                ) {
                    Ok(v) => send(
                        Msg::SoundLive(Some(v.get("value").cloned().unwrap_or(v))),
                        false,
                    ),
                    Err(ClientError::Rpc { .. }) => send(Msg::SoundLive(None), false),
                    Err(_) => {}
                }
            }
        }
        // the input editor's live values: twenty times a second while it is on screen
        if want.input.load(Ordering::Relaxed) && input_at.elapsed() >= Duration::from_millis(50) {
            input_at = Instant::now();
            match client.call(
                "world.get_resources",
                json!({"resource": "bevy_gobo::input::InputLive"}),
                Duration::from_secs(2),
            ) {
                Ok(v) => send(Msg::InputLive(parse_input_live(&v)), false),
                Err(ClientError::Rpc { .. }) => send(Msg::InputLive(None), false),
                Err(_) => {}
            }
        }
        let selected = want.selected.load(Ordering::Relaxed);
        if selected != last_selected {
            last_selected = selected;
            held = WatchedEntity::default();
            held_names.clear();
            ent_at = long_ago;
        }
        if selected == NONE || !want.details.load(Ordering::Relaxed) {
            continue;
        }
        let hz = want.rate.load(Ordering::Relaxed).max(1);
        let every = (1000 / hz).max(40) as u64 * back_off;
        if ent_at.elapsed() < Duration::from_millis(every) {
            continue;
        }
        ent_at = Instant::now();
        if !watch {
            if let Ok(v) = client.call(
                "prism.world.entity",
                json!({"id": selected}),
                Duration::from_secs(3),
            ) && let Some(e) = EntityValues::from_json(&v)
            {
                send(Msg::Entity(e), false);
            }
            continue;
        }
        let open = want.open.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let known: serde_json::Map<String, Json> = held
            .hashes
            .iter()
            .map(|(k, h)| (k.clone(), Json::String(h.to_string())))
            .collect();
        let mut params = json!({"id": selected, "known": known});
        if let Some(open) = open {
            params["components"] = json!(open);
        }
        match client.call("prism.world.entity.watch", params, Duration::from_secs(3)) {
            Ok(v) => {
                let first = held.values.is_none();
                if let Some(moved) = apply_entity(&mut held, &v)
                    && let Some(e) = &held.values
                {
                    let names: Vec<String> = e.components.iter().map(|c| c.name.clone()).collect();
                    if first || !moved.is_empty() || names != held_names {
                        held_names = names;
                        send(Msg::Entity(e.clone()), false);
                    }
                }
            }
            Err(ClientError::Rpc { .. }) => send(Msg::EntityGone(selected), false),
            Err(_) => {}
        }
    }
    let _ = watcher.join();
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_input_live_resource_is_read_from_brp() {
        let v = serde_json::json!({"value": {"actions": [
            {"name": "fire", "kind": "Button", "x": 1.0, "y": 0.0, "pressed": true},
            {"name": "move", "kind": "Axis", "x": -0.5, "y": 0.0, "pressed": false}
        ], "version": 0, "reloads": 2}});
        let (a, reloads) = super::parse_input_live(&v).unwrap();
        assert_eq!(reloads, 2);
        assert_eq!(a.len(), 2);
        assert!(a[0].pressed && a[1].x == -0.5);
        assert!(super::parse_input_live(&serde_json::json!({})).is_none());
    }

    use prism_slp::LogEvent;

    use super::*;

    fn playing() -> Play {
        let mut p = Play::new(Path::new("/nonexistent"), &[], Waker::new(|| {}));
        p.state = PlayState::Running { linked: true };
        p
    }

    fn gobo(message: &str) -> Msg {
        Msg::Event(WatchItem::Log(
            1,
            LogEvent::new(Level::Info, "bevy_gobo::scripts", message),
        ))
    }

    #[test]
    fn a_gobo_reload_log_confirms_the_saved_scripts() {
        let mut p = playing();
        p.note_changed("scripts/game.gobo", ChangeClass::Script);
        p.note_changed("assets/rock.mat.ron", ChangeClass::Asset);
        let mut ch = PlayChange::default();
        p.apply(gobo("scripts changed on disk: queueing a reload"), &mut ch);
        assert!(ch.notes.is_empty(), "the queueing line is not the reload");
        p.apply(gobo("reloaded: 4 modules in 3 ms"), &mut ch);
        assert_eq!(ch.notes.len(), 1);
        assert_eq!(ch.notes[0].rel, "scripts/game.gobo");
        assert!(matches!(
            ch.notes[0].outcome,
            ReloadOutcome::Reloaded { .. }
        ));
        // the asset is still waiting for Bevy's watcher
        assert_eq!(p.pending.len(), 1);
    }

    #[test]
    fn a_reload_note_carries_the_report_of_what_changed() {
        let mut p = playing();
        p.note_changed("scripts/ship.gobo", ChangeClass::Script);
        let mut ch = PlayChange::default();
        p.apply(
            gobo("reloaded: reloaded · 1 behaviours · 5 instances · 1 systems · 1 fields migrated · 0 defaults · 0 dropped · 2 tasks restarted · 4.1 ms"),
            &mut ch,
        );
        let r = ch.notes[0].report.clone().expect("the report");
        assert_eq!(
            (r.instances, r.tasks_restarted, r.fields_migrated),
            (5, 2, 1)
        );
        let mut ch = PlayChange::default();
        p.note_changed("scripts/ship.gobo", ChangeClass::Script);
        p.apply(
            gobo("reload rejected, the old scripts keep running:\nship.gobo:3:1: bad"),
            &mut ch,
        );
        assert!(ch.notes[0].report.as_ref().unwrap().rejected.is_some());
    }

    #[test]
    fn a_rejected_script_says_why_and_the_old_one_keeps_running() {
        let mut p = playing();
        p.note_changed("scripts/ship.gobo", ChangeClass::Script);
        let mut ch = PlayChange::default();
        p.apply(gobo("reload rejected, the old scripts keep running:\nship.gobo:12:5: unknown name `speeed`"), &mut ch);
        assert_eq!(ch.notes.len(), 1);
        assert!(
            matches!(&ch.notes[0].outcome, ReloadOutcome::Rejected(w) if w.contains("unknown name"))
        );
        let note = p
            .console
            .iter()
            .rev()
            .find(|e| e.source == crate::console::Source::Studio)
            .unwrap();
        assert_eq!(note.level, Level::Error);
    }

    #[test]
    fn changes_are_only_tracked_while_the_game_runs() {
        let mut p = Play::new(Path::new("/nonexistent"), &[], Waker::new(|| {}));
        assert!(p.note_changed("src/main.rs", ChangeClass::Rust).is_none());
        p.note_changed("scripts/a.gobo", ChangeClass::Script);
        assert!(p.pending.is_empty());
        assert_eq!(PlayState::Idle.label(), "not playing");
        assert_eq!(
            PlayState::BuildFailed {
                cancelled: false,
                errors: 2
            }
            .label(),
            "build failed (2 errors)"
        );
        assert!(PlayState::Building.is_active() && !PlayState::Building.has_process());
    }
}
