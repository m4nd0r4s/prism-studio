//! The debugger, the REPL and the test runner (S12, docs/studio-ux.md §10.7 and §11.2).
//!
//! Three tabs of the bottom dock, each built once and refilled in place when its model moves
//! (`Debugger`, `Tests` and the reload list of [`DebugUi`]): **Debugger** (a DAP client attached to
//! a game that opted in with `GoboDebugPlugin`: the call stack with a thread per coroutine task,
//! the variables, watches, the breakpoint list, the last reloads), **REPL** (a line evaluated in
//! the game's project scope, or in the selected frame when stopped) and **Tests** (run, re-run,
//! results, a click opens the failing line). Breakpoints are set in the script editor's gutter
//! (`script_ui`); a stop opens the Debugger tab and brings the script to the front at the line.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::toast::ShowToast;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, SearchChanged, SearchField, spawn_empty_state, spawn_search_field,
};
use prism_studio_core::debug::{Debugger, OutKind, State};
use prism_studio_core::play::PlayState;
use prism_studio_core::reload::ReloadReport;
use prism_studio_core::testrun::{Status, Tests};

use crate::commands::{Effect, StudioCommand};
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// The reloads kept for the Debugger tab.
const KEEP_RELOADS: usize = 8;
/// How often a game that is running is tried for a debug port.
/// The wait before attach try number `tries` (1-based): quick at first (the game opens its port a
/// moment after it starts), then slower, never more than 4 s.
pub fn backoff(tries: u32) -> Duration {
    Duration::from_millis(match tries {
        0..=1 => 300,
        2 => 600,
        3 => 1200,
        4 => 2400,
        _ => 4000,
    })
}

/// How long a game gets to open its debug port before the status says it does not.
const GRACE: Duration = Duration::from_secs(25);

/// The status text for a failed attach: what it means, not the socket's words.
pub fn attach_problem(err: &str, addr: &str, waited: Duration) -> String {
    let e = err.to_lowercase();
    if e.contains("refused") || e.contains("not connected") || e.contains("reset") {
        if waited < GRACE {
            "Waiting for the game\u{2026} (its debug port opens when it starts)".to_string()
        } else {
            format!(
                "The game does not open its debug port on {addr}. It must add GoboDebugPlugin when {} is set.",
                prism_studio_core::debug::ENV_ADDR
            )
        }
    } else if e.contains("timed out") {
        format!("The game on {addr} does not answer the debugger (timed out).")
    } else {
        format!("Could not reach the debugger on {addr}: {err}")
    }
}

/// One reload the game reported.
#[derive(Clone, Debug, PartialEq)]
pub struct ReloadRow {
    pub rel: String,
    pub ok: bool,
    /// `5 instances · 2 tasks restarted`, or why the old code stayed.
    pub text: String,
    pub ms: Option<u64>,
}

/// What the three tabs remember.
pub struct DebugUi {
    pub dbg: Debugger,
    pub tests: Tests,
    /// Where to attach.
    pub addr: String,
    /// Try to attach by itself while a game runs.
    pub auto: bool,
    pub reloads: Vec<ReloadRow>,
    pub reload_rev: u64,
    pub repl_text: String,
    pub watch_text: String,
    pub test_filter: String,
    seen_stops: u64,
    shown_stop: u64,
    next_try: Option<Instant>,
    tries: u32,
    attach_since: Option<Instant>,
}

impl Default for DebugUi {
    fn default() -> Self {
        DebugUi {
            dbg: Debugger::default(),
            tests: Tests::default(),
            addr: Debugger::DEFAULT_ADDR.to_string(),
            auto: true,
            reloads: Vec::new(),
            reload_rev: 0,
            repl_text: String::new(),
            watch_text: String::new(),
            test_filter: String::new(),
            seen_stops: 0,
            shown_stop: 0,
            next_try: None,
            tries: 0,
            attach_since: None,
        }
    }
}

impl DebugUi {
    /// A signature of what the gutter of `abs` draws (its breakpoints and the stopped line).
    pub fn marks(&self, abs: &str) -> u64 {
        let mut h: u64 = 1469598103934665603;
        let mut add = |x: u64| h = (h ^ x).wrapping_mul(1099511628211);
        for l in self.dbg.breakpoints.get(abs).into_iter().flatten() {
            add(*l as u64);
        }
        add(self.dbg.verified.iter().filter(|(p, _)| p == abs).count() as u64 + 7);
        if let Some(f) = self.stopped_at()
            && f.0 == abs
        {
            add(f.1 as u64 + 1_000_003);
        }
        h
    }

    /// The file and line the selected frame is at, while stopped.
    pub fn stopped_at(&self) -> Option<(&str, u32)> {
        if self.dbg.state != State::Stopped {
            return None;
        }
        let f = self.dbg.stack.get(self.dbg.frame)?;
        Some((f.path.as_str(), f.line))
    }

    pub fn note_reload(
        &mut self,
        rel: &str,
        ok: bool,
        report: Option<&ReloadReport>,
        ms: Option<u64>,
    ) {
        let text = match report {
            Some(r) => r.summary(),
            None if ok => "reloaded".to_string(),
            None => "the old code keeps running".to_string(),
        };
        self.reloads.insert(
            0,
            ReloadRow {
                rel: rel.to_string(),
                ok,
                text,
                ms,
            },
        );
        self.reloads.truncate(KEEP_RELOADS);
        self.reload_rev += 1;
    }

    /// A stop whose frame is known and has not been shown yet.
    fn goto_pending(&mut self) -> bool {
        if self.shown_stop == self.dbg.stops || self.dbg.stack.is_empty() {
            return false;
        }
        self.shown_stop = self.dbg.stops;
        true
    }
}

/// Something on the three tabs.
#[derive(Clone, Debug, PartialEq)]
pub enum DebugCmd {
    Attach,
    Detach,
    Continue,
    StepOver,
    StepIn,
    StepOut,
    Pause,
    /// A frame of the stack: show it (and open its line).
    Frame(usize),
    Thread(i64),
    /// A gutter click: the breakpoint at this line of a script.
    ToggleBreakpoint {
        rel: String,
        line: u32,
    },
    ClearBreakpoints,
    /// Open a breakpoint's line.
    GotoBreakpoint {
        abs: String,
        line: u32,
    },
    RemoveBreakpoint {
        abs: String,
        line: u32,
    },
    AddWatch(String),
    RemoveWatch(usize),
    Repl(String),
    ClearRepl,
    RunTests(String),
    RerunTest(String),
    /// Open the line a result or an output line names.
    OpenAt {
        abs: String,
        line: u32,
        col: u32,
    },
}

impl Studio {
    fn script_abs(&self, rel: &str) -> Option<String> {
        let root = self.session()?.root().to_path_buf();
        let p = root.join(rel);
        Some(
            std::fs::canonicalize(&p)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned(),
        )
    }

    /// The project-relative path of an absolute file, if it is inside the project.
    pub fn script_rel(&self, abs: &str) -> Option<String> {
        let root = self.session()?.root().to_path_buf();
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let p = std::path::Path::new(abs);
        let p = std::fs::canonicalize(p).unwrap_or(p.to_path_buf());
        Some(
            p.strip_prefix(&root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/"),
        )
    }

    /// The absolute path a script's breakpoints are keyed by (the gutter asks).
    pub fn debug_path(&self, rel: &str) -> Option<String> {
        self.script_abs(rel)
    }

    fn goto_abs(&mut self, abs: &str, line: u32, col: u32, fx: &mut Vec<Effect>) {
        match self.script_rel(abs) {
            Some(rel) => self.run(
                StudioCommand::ScriptGoto {
                    rel,
                    line: line as usize,
                    col: col as usize,
                },
                fx,
            ),
            None => fx.push(Effect::Toast(ShowToast::warning(
                "Not in the project",
                format!("{abs} is outside the project folder, so the Studio cannot open it"),
            ))),
        }
    }

    pub fn run_debug(&mut self, c: DebugCmd, fx: &mut Vec<Effect>) {
        use DebugCmd as D;
        match c {
            D::Attach => {
                let addr = self.debug.addr.clone();
                if let Err(e) = self.debug.dbg.connect(&addr) {
                    let why = attach_problem(&e, &addr, Duration::from_secs(3600));
                    self.debug.dbg.note = Some(why.clone());
                    self.debug.dbg.rev += 1;
                    fx.push(Effect::Toast(ShowToast::warning("Could not attach", why)));
                } else {
                    fx.push(crate::commands::toast_ok("Debugger attached", addr));
                }
            }
            D::Detach => self.debug.dbg.disconnect(),
            D::Continue => self.debug.dbg.continue_(),
            D::StepOver => self.debug.dbg.step_over(),
            D::StepIn => self.debug.dbg.step_in(),
            D::StepOut => self.debug.dbg.step_out(),
            D::Pause => self.debug.dbg.pause(),
            D::Frame(i) => {
                self.debug.dbg.select_frame(i);
                if let Some(f) = self.debug.dbg.stack.get(i).cloned() {
                    self.goto_abs(&f.path, f.line, 1, fx);
                }
            }
            D::Thread(id) => self.debug.dbg.select_thread(id),
            D::ToggleBreakpoint { rel, line } => {
                if let Some(abs) = self.script_abs(&rel) {
                    self.debug.dbg.toggle_breakpoint(&abs, line);
                }
            }
            D::ClearBreakpoints => {
                let all: Vec<(String, u32)> = self
                    .debug
                    .dbg
                    .breakpoints
                    .iter()
                    .flat_map(|(p, ls)| ls.iter().map(|l| (p.clone(), *l)))
                    .collect();
                for (p, l) in all {
                    self.debug.dbg.toggle_breakpoint(&p, l);
                }
            }
            D::GotoBreakpoint { abs, line } => self.goto_abs(&abs, line, 1, fx),
            D::RemoveBreakpoint { abs, line } => {
                self.debug.dbg.toggle_breakpoint(&abs, line);
            }
            D::AddWatch(e) => {
                if !e.trim().is_empty() {
                    self.debug.dbg.add_watch(&e);
                }
            }
            D::RemoveWatch(i) => self.debug.dbg.remove_watch(i),
            D::Repl(t) => self.debug.dbg.repl(&t),
            D::ClearRepl => {
                self.debug.dbg.repl.clear();
                self.debug.dbg.output.clear();
                self.debug.dbg.rev += 1;
            }
            D::RunTests(filter) => match self.scripts.root.clone() {
                Some(root) => self.debug.tests.run(&root, &filter),
                None => fx.push(Effect::Toast(ShowToast::warning(
                    "No scripts",
                    "The project has no script root to test",
                ))),
            },
            D::RerunTest(name) => {
                if let Some(root) = self.scripts.root.clone() {
                    self.debug.tests.rerun(&root, &name);
                }
            }
            D::OpenAt { abs, line, col } => self.goto_abs(&abs, line, col, fx),
        }
    }
}

// ---- the regions --------------------------------------------------------------------------------

/// A part of a tab that is filled again when its model moves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DRegion {
    DbgBar,
    DbgBody,
    ReplBody,
    TestsBar,
    TestsBody,
}

#[derive(Component)]
struct Built {
    rev: u64,
    /// Where the content goes (a scroll column for the bodies, the node itself for a bar).
    fill: Entity,
}

fn rev_of(which: DRegion, d: &DebugUi) -> u64 {
    match which {
        DRegion::DbgBar | DRegion::DbgBody => d.dbg.rev.wrapping_mul(31).wrapping_add(d.reload_rev),
        DRegion::ReplBody => d.dbg.rev,
        DRegion::TestsBar | DRegion::TestsBody => d.tests.rev,
    }
}

/// Whether a panel rebuilds its own regions (the pages' refresh leaves it alone).
pub fn own_regions(p: bevy_prism::inspector::Panel) -> bool {
    p == pages::DEBUGGER || p == pages::REPL || p == pages::TESTS
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DInput {
    Repl,
    Watch,
    TestFilter,
}

fn root(world: &mut World, parent: Entity, id: &'static str) -> Entity {
    world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid(id),
            ChildOf(parent),
        ))
        .id()
}

fn region(world: &mut World, parent: Entity, which: DRegion, scroll: bool, node: Node) -> Entity {
    let rev = rev_of(which, &world.resource::<Studio>().debug);
    let e = world.spawn((node, which, ChildOf(parent))).id();
    if !scroll {
        world.entity_mut(e).insert(bevy::ui_widgets::ScrollArea);
    }
    let fill = if scroll {
        ui::build(world, |c, _| ui::scroll_area(c, e))
    } else {
        e
    };
    world.entity_mut(e).insert(Built { rev, fill });
    fill_region(world, e);
    e
}

fn bar_node() -> Node {
    Node {
        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
        column_gap: Val::Px(6.0),
        row_gap: Val::Px(4.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        // a narrow panel wraps the buttons onto many lines: the bar never takes the body's room
        // (it scrolls instead)
        max_height: Val::Percent(40.0),
        overflow: Overflow::scroll_y(),
        ..default()
    }
}

fn body_node() -> Node {
    Node {
        flex_grow: 1.0,
        min_height: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    }
}

fn input_row(
    world: &mut World,
    parent: Entity,
    kind: DInput,
    id: &'static str,
    hint: &str,
    text: &str,
) {
    let row = world
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let f = ui::build(world, |c, theme| {
        let f = spawn_search_field(c, theme, row, id, hint);
        c.entity(f).insert(kind);
        f
    });
    if !text.is_empty()
        && let Some(input) = world.get::<SearchField>(f).map(|s| s.input)
        && let Some(mut e) = world.get_mut::<EditableText>(input)
    {
        e.editor_mut().set_text(text);
    }
}

fn no_project(world: &mut World, body: Entity, id: &'static str, icon: Icon, title: &str) {
    ui::build(world, |c, theme| {
        spawn_empty_state(
            c,
            theme,
            body,
            id,
            icon,
            title,
            "Open a project first.",
            None,
        );
    });
}

pub fn build_debugger(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        return no_project(world, body, "studio.debugger.empty", Icon::Bug, "Debugger");
    }
    let r = root(world, body, "studio.debugger.root");
    region(world, r, DRegion::DbgBar, false, bar_node());
    region(world, r, DRegion::DbgBody, true, body_node());
    let text = world.resource::<Studio>().debug.watch_text.clone();
    input_row(
        world,
        r,
        DInput::Watch,
        "studio.debugger.watch",
        "Add a watch expression, ↵",
        &text,
    );
}

pub fn build_repl(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        return no_project(world, body, "studio.repl.empty", Icon::Terminal, "REPL");
    }
    let r = root(world, body, "studio.repl.root");
    let text = world.resource::<Studio>().debug.repl_text.clone();
    input_row(
        world,
        r,
        DInput::Repl,
        "studio.repl.input",
        "Evaluate in the game (VM: running game), ↵",
        &text,
    );
    region(world, r, DRegion::ReplBody, true, body_node());
}

pub fn build_tests(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        return no_project(world, body, "studio.tests.empty", Icon::Check, "Tests");
    }
    let r = root(world, body, "studio.tests.root");
    region(world, r, DRegion::TestsBar, false, bar_node());
    let text = world.resource::<Studio>().debug.test_filter.clone();
    input_row(
        world,
        r,
        DInput::TestFilter,
        "studio.tests.filter",
        "Filter by name, ↵ runs the matching tests",
        &text,
    );
    region(world, r, DRegion::TestsBody, true, body_node());
}

fn clear(world: &mut World, e: Entity) {
    let kids: Vec<Entity> = world
        .get::<Children>(e)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
}

fn fill_region(world: &mut World, e: Entity) {
    let (Some(&which), Some(fill)) = (
        world.get::<DRegion>(e),
        world.get::<Built>(e).map(|b| b.fill),
    ) else {
        return;
    };
    clear(world, fill);
    let (dbg, tests, reloads, addr, playing) = {
        let s = world.resource::<Studio>();
        (
            View::of(&s.debug),
            TestView::of(&s.debug.tests),
            s.debug.reloads.clone(),
            s.debug.addr.clone(),
            s.session()
                .is_some_and(|x| matches!(x.play().state(), PlayState::Running { .. })),
        )
    };
    ui::build(world, |c, theme| match which {
        DRegion::DbgBar => dbg_bar(c, theme, fill, &dbg, &addr, playing),
        DRegion::DbgBody => dbg_body(c, theme, fill, &dbg, &reloads),
        DRegion::ReplBody => repl_body(c, theme, fill, &dbg),
        DRegion::TestsBar => tests_bar(c, theme, fill, &tests),
        DRegion::TestsBody => tests_body(c, theme, fill, &tests),
    });
}

// ---- views (plain copies of what a region draws) ------------------------------------------------

type Out = (OutKind, String, Option<(String, u32)>);
type ScopeView = (String, Vec<(String, String, String)>);

struct View {
    state: State,
    stop_text: String,
    place: Option<String>,
    threads: Vec<(i64, String, bool)>,
    frames: Vec<(usize, String, String, bool)>,
    scopes: Vec<ScopeView>,
    watches: Vec<(String, String)>,
    breakpoints: Vec<(String, u32, bool)>,
    note: Option<String>,
    repl: Vec<(String, Option<String>, bool)>,
    output: Vec<Out>,
}

fn short(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

impl View {
    fn of(d: &DebugUi) -> View {
        let g = &d.dbg;
        let stopped_thread = g.stop.as_ref().map(|s| s.thread);
        View {
            state: g.state,
            stop_text: g
                .stop
                .as_ref()
                .map(|s| {
                    if s.text.is_empty() {
                        s.reason.clone()
                    } else {
                        format!("{}: {}", s.reason, s.text)
                    }
                })
                .unwrap_or_default(),
            place: d.stopped_at().map(|(p, l)| format!("{}:{l}", short(p))),
            threads: g
                .threads
                .iter()
                .map(|t| (t.id, t.name.clone(), Some(t.id) == stopped_thread))
                .collect(),
            frames: g
                .stack
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    (
                        i,
                        f.name.clone(),
                        format!("{}:{}", short(&f.path), f.line),
                        i == g.frame,
                    )
                })
                .collect(),
            scopes: g
                .scopes
                .iter()
                .map(|s| {
                    (
                        s.name.clone(),
                        s.vars
                            .iter()
                            .map(|v| (v.name.clone(), v.value.clone(), v.ty.clone()))
                            .collect(),
                    )
                })
                .collect(),
            watches: g.watches.clone(),
            breakpoints: g
                .breakpoints
                .iter()
                .flat_map(|(p, ls)| {
                    ls.iter()
                        .map(|l| (p.clone(), *l, g.verified.contains(&(p.clone(), *l))))
                })
                .collect(),
            note: g.note.clone(),
            repl: g
                .repl
                .iter()
                .map(|r| (r.input.clone(), r.output.clone(), r.ok))
                .collect(),
            output: g
                .output
                .iter()
                .map(|o| (o.kind, o.text.clone(), o.at.clone()))
                .collect(),
        }
    }
}

struct TestView {
    ran: bool,
    running: bool,
    total: usize,
    passed: usize,
    failed: usize,
    ms: Option<f64>,
    cases: Vec<prism_studio_core::testrun::Case>,
    errors: Vec<prism_studio_core::testrun::CompileError>,
}

impl TestView {
    fn of(t: &Tests) -> TestView {
        TestView {
            ran: t.ran,
            running: t.running,
            total: t.total,
            passed: t.passed(),
            failed: t.failed(),
            ms: t.last_ms,
            cases: t.cases.clone(),
            errors: t.errors.clone(),
        }
    }
}

struct Btn<'a> {
    id: &'a str,
    label: &'a str,
    icon: Option<Icon>,
    kbd: Option<&'a str>,
    cmd: DebugCmd,
    on: bool,
}

fn dbtn(c: &mut Commands, theme: &PrismTheme, parent: Entity, b: Btn<'_>) {
    ui::button(
        c,
        theme,
        parent,
        b.id.to_string(),
        b.label,
        b.icon,
        b.kbd,
        ButtonKind::Secondary,
        StudioCommand::Debug(b.cmd),
        b.on,
    );
}

fn dbg_bar(c: &mut Commands, theme: &PrismTheme, bar: Entity, v: &View, addr: &str, playing: bool) {
    let stopped = v.state == State::Stopped;
    let running = v.state == State::Running;
    let attach = if v.state == State::Disconnected {
        Btn {
            id: "studio.debugger.attach",
            label: "Attach",
            icon: Some(Icon::Bug),
            kbd: None,
            cmd: DebugCmd::Attach,
            on: true,
        }
    } else {
        Btn {
            id: "studio.debugger.detach",
            label: "Detach",
            icon: Some(Icon::Close),
            kbd: None,
            cmd: DebugCmd::Detach,
            on: true,
        }
    };
    dbtn(c, theme, bar, attach);
    for b in [
        Btn {
            id: "studio.debugger.continue",
            label: "Continue",
            icon: Some(Icon::Play),
            kbd: Some("F5"),
            cmd: DebugCmd::Continue,
            on: stopped,
        },
        Btn {
            id: "studio.debugger.over",
            label: "Step over",
            icon: Some(Icon::Step),
            kbd: Some("F10"),
            cmd: DebugCmd::StepOver,
            on: stopped,
        },
        Btn {
            id: "studio.debugger.in",
            label: "Step in",
            icon: None,
            kbd: Some("F11"),
            cmd: DebugCmd::StepIn,
            on: stopped,
        },
        Btn {
            id: "studio.debugger.out",
            label: "Step out",
            icon: None,
            kbd: Some("⇧F11"),
            cmd: DebugCmd::StepOut,
            on: stopped,
        },
        Btn {
            id: "studio.debugger.pause",
            label: "Pause",
            icon: Some(Icon::Pause),
            kbd: None,
            cmd: DebugCmd::Pause,
            on: running,
        },
    ] {
        dbtn(c, theme, bar, b);
    }
    let (tone, text) = match v.state {
        State::Stopped => (
            token::STATUS_WARNING,
            format!(
                "Paused at {} ({})",
                v.place.clone().unwrap_or_else(|| "?".into()),
                v.stop_text
            ),
        ),
        State::Running => (
            token::STATUS_SUCCESS,
            format!("Attached to {addr} · running"),
        ),
        State::Disconnected => (
            token::TEXT_TERTIARY,
            v.note.clone().unwrap_or_else(|| {
                if playing {
                    "Waiting for the game\u{2026}".to_string()
                } else {
                    "Not attached · Play (debug) a game that opts in to the debugger".to_string()
                }
            }),
        ),
    };
    let l = ui::label(c, theme, bar, TextRole::Small, tone, text);
    c.entity(l).insert(ui::tid("studio.debugger.status"));
}

fn section(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    title: &str,
    count: Option<usize>,
) {
    let r = ui::hbox(c, parent, 6.0);
    c.entity(r).insert(Node {
        padding: UiRect::new(Val::Px(0.0), Val::Px(0.0), Val::Px(8.0), Val::Px(2.0)),
        column_gap: Val::Px(6.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    });
    ui::label(
        c,
        theme,
        r,
        TextRole::Small,
        token::TEXT_SECONDARY,
        title.to_uppercase(),
    );
    if let Some(n) = count {
        ui::label(
            c,
            theme,
            r,
            TextRole::Small,
            token::TEXT_TERTIARY,
            n.to_string(),
        );
    }
}

fn row_node() -> Node {
    Node {
        padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
        column_gap: Val::Px(8.0),
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    }
}

/// The padding of a body column. The column is the **scroll area** `region` made: its `Node`
/// (overflow, growth, minimum height) must stay, so only the padding changes. (Replacing the
/// whole `Node`, as this once did, made the Debugger tab overflow its panel and never scroll.)
fn pad_col(c: &mut Commands, col: Entity) {
    c.entity(col).entry::<Node>().and_modify(|mut n| {
        n.flex_direction = FlexDirection::Column;
        n.padding = UiRect::axes(Val::Px(10.0), Val::Px(4.0));
    });
}

fn dbg_body(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View, reloads: &[ReloadRow]) {
    pad_col(c, col);
    let stopped = v.state == State::Stopped;
    if stopped {
        if v.threads.len() > 1 {
            section(c, theme, col, "Threads", Some(v.threads.len()));
            for (id, name, here) in &v.threads {
                let r = ui::clickable_row(
                    c,
                    theme,
                    col,
                    row_node(),
                    StudioCommand::Debug(DebugCmd::Thread(*id)),
                );
                c.entity(r)
                    .insert(ui::tid(format!("studio.debugger.thread.{id}")));
                ui::label(
                    c,
                    theme,
                    r,
                    TextRole::MonoSmall,
                    if *here {
                        token::STATUS_WARNING
                    } else {
                        token::TEXT_SECONDARY
                    },
                    format!("{}{name}", if *here { "▶ " } else { "  " }),
                );
            }
        }
        section(c, theme, col, "Call stack", Some(v.frames.len()));
        for (i, name, at, sel) in &v.frames {
            let r = ui::clickable_row(
                c,
                theme,
                col,
                row_node(),
                StudioCommand::Debug(DebugCmd::Frame(*i)),
            );
            c.entity(r)
                .insert(ui::tid(format!("studio.debugger.frame.{i}")));
            ui::label(
                c,
                theme,
                r,
                TextRole::MonoSmall,
                if *sel {
                    token::TEXT_PRIMARY
                } else {
                    token::TEXT_SECONDARY
                },
                format!("{}{name}", if *sel { "▶ " } else { "  " }),
            );
            ui::label(
                c,
                theme,
                r,
                TextRole::MonoSmall,
                token::TEXT_TERTIARY,
                at.clone(),
            );
        }
        for (scope, vars) in &v.scopes {
            section(c, theme, col, scope, Some(vars.len()));
            for (name, value, ty) in vars {
                let r = ui::hbox(c, col, 8.0);
                c.entity(r).insert(row_node());
                ui::label(
                    c,
                    theme,
                    r,
                    TextRole::MonoSmall,
                    token::ACCENT_TOOLS,
                    name.clone(),
                );
                ui::label(
                    c,
                    theme,
                    r,
                    TextRole::MonoSmall,
                    token::TEXT_PRIMARY,
                    value.clone(),
                );
                if !ty.is_empty() {
                    ui::label(
                        c,
                        theme,
                        r,
                        TextRole::MonoSmall,
                        token::TEXT_TERTIARY,
                        ty.clone(),
                    );
                }
            }
        }
    } else {
        section(c, theme, col, "Call stack", None);
        ui::label(
            c,
            theme,
            col,
            TextRole::Small,
            token::TEXT_TERTIARY,
            if v.state == State::Running {
                "The game is running. A breakpoint (click the gutter of a script) or Pause stops it."
            } else {
                "Not attached."
            },
        );
    }
    section(c, theme, col, "Watch", Some(v.watches.len()));
    for (i, (expr, val)) in v.watches.iter().enumerate() {
        let r = ui::hbox(c, col, 8.0);
        c.entity(r).insert(row_node());
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            token::ACCENT_TOOLS,
            expr.clone(),
        );
        let shown = if !val.is_empty() {
            val.clone()
        } else if stopped {
            "…".to_string()
        } else {
            "(not stopped)".to_string()
        };
        ui::label(c, theme, r, TextRole::MonoSmall, token::TEXT_PRIMARY, shown);
        ui::button(
            c,
            theme,
            r,
            format!("studio.debugger.unwatch.{i}"),
            "",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::Debug(DebugCmd::RemoveWatch(i)),
            true,
        );
    }
    section(c, theme, col, "Breakpoints", Some(v.breakpoints.len()));
    if v.breakpoints.is_empty() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "Click a script's gutter to set one.",
        );
    }
    for (i, (abs, line, verified)) in v.breakpoints.iter().enumerate() {
        let r = ui::clickable_row(
            c,
            theme,
            col,
            row_node(),
            StudioCommand::Debug(DebugCmd::GotoBreakpoint {
                abs: abs.clone(),
                line: *line,
            }),
        );
        c.entity(r)
            .insert(ui::tid(format!("studio.debugger.bp.{i}")));
        let attached = v.state != State::Disconnected;
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            if attached && !verified {
                token::STATUS_WARNING
            } else {
                token::STATUS_ERROR
            },
            "●",
        );
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            format!("{}:{line}", short(abs)),
        );
        if attached && !verified {
            ui::label(
                c,
                theme,
                r,
                TextRole::Small,
                token::TEXT_TERTIARY,
                "not verified",
            );
        }
        ui::button(
            c,
            theme,
            r,
            format!("studio.debugger.bp.rm.{i}"),
            "",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::Debug(DebugCmd::RemoveBreakpoint {
                abs: abs.clone(),
                line: *line,
            }),
            true,
        );
    }
    section(c, theme, col, "Reloads", Some(reloads.len()));
    if reloads.is_empty() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Small,
            token::TEXT_TERTIARY,
            "A saved script that the game reloads is reported here.",
        );
    }
    for (i, r) in reloads.iter().enumerate() {
        let row = ui::hbox(c, col, 8.0);
        c.entity(row)
            .insert((row_node(), ui::tid(format!("studio.debugger.reload.{i}"))));
        ui::label(
            c,
            theme,
            row,
            TextRole::MonoSmall,
            if r.ok {
                token::STATUS_SUCCESS
            } else {
                token::STATUS_ERROR
            },
            if r.ok { "✓" } else { "✗" },
        );
        ui::label(
            c,
            theme,
            row,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            short(&r.rel),
        );
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            r.text.clone(),
        );
        if let Some(ms) = r.ms {
            ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("{ms} ms"),
            );
        }
    }
}

fn repl_body(c: &mut Commands, theme: &PrismTheme, col: Entity, v: &View) {
    pad_col(c, col);
    if v.repl.is_empty() && v.output.is_empty() {
        let hint = if v.state == State::Disconnected {
            "Not attached: attach in the Debugger tab. (The Edit World has no script VM; the REPL runs in the game.)"
        } else {
            "Type an expression: `1 + 1`, a call to a function of the scripts. Newest first."
        };
        ui::label(c, theme, col, TextRole::Small, token::TEXT_TERTIARY, hint);
    }
    // newest first: no scrolling to the end is needed to see the answer to what was just typed
    for (input, out, ok) in v.repl.iter().rev().take(80) {
        let r = ui::hbox(c, col, 8.0);
        c.entity(r).insert(row_node());
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            token::ACCENT_TOOLS,
            format!("› {input}"),
        );
        let (tone, text) = match out {
            None => (token::TEXT_TERTIARY, "…".to_string()),
            Some(o) if *ok => (token::TEXT_PRIMARY, o.clone()),
            Some(o) => (token::STATUS_ERROR, o.clone()),
        };
        let l = ui::label(c, theme, r, TextRole::MonoSmall, tone, text);
        c.entity(l).insert(ui::tid("studio.repl.answer"));
    }
    if !v.output.is_empty() {
        section(c, theme, col, "Debug output", Some(v.output.len()));
        for (i, (kind, text, at)) in v.output.iter().rev().take(60).enumerate() {
            let tone = match kind {
                OutKind::Err => token::STATUS_ERROR,
                OutKind::Console => token::TEXT_TERTIARY,
                OutKind::Out => token::TEXT_SECONDARY,
            };
            match at {
                Some((abs, line)) => {
                    let r = ui::clickable_row(
                        c,
                        theme,
                        col,
                        row_node(),
                        StudioCommand::Debug(DebugCmd::OpenAt {
                            abs: abs.clone(),
                            line: *line,
                            col: 1,
                        }),
                    );
                    c.entity(r).insert(ui::tid(format!("studio.repl.out.{i}")));
                    ui::label(c, theme, r, TextRole::MonoSmall, tone, text.clone());
                    ui::label(
                        c,
                        theme,
                        r,
                        TextRole::Small,
                        token::TEXT_TERTIARY,
                        format!("{}:{line}", short(abs)),
                    );
                }
                None => {
                    let r = ui::hbox(c, col, 8.0);
                    c.entity(r).insert(row_node());
                    ui::label(c, theme, r, TextRole::MonoSmall, tone, text.clone());
                }
            }
        }
    }
}

fn tests_bar(c: &mut Commands, theme: &PrismTheme, bar: Entity, t: &TestView) {
    ui::button(
        c,
        theme,
        bar,
        "studio.tests.run",
        if t.ran { "Run again" } else { "Run all" },
        Some(Icon::Play),
        None,
        ButtonKind::Primary,
        StudioCommand::Debug(DebugCmd::RunTests(String::new())),
        !t.running,
    );
    let files = {
        let mut f: Vec<&std::path::PathBuf> = t.errors.iter().map(|e| &e.file).collect();
        f.sort();
        f.dedup();
        f.len()
    };
    let skipped = if files > 0 {
        format!(
            " · {files} file{} did not compile",
            if files == 1 { "" } else { "s" }
        )
    } else {
        String::new()
    };
    let (tone, text) = if t.running {
        (
            token::TEXT_SECONDARY,
            format!(
                "Running… {} of {}",
                t.cases
                    .iter()
                    .filter(|x| x.status != Status::Running)
                    .count(),
                t.total
            ),
        )
    } else if !t.ran {
        (token::TEXT_TERTIARY, "Not run yet".to_string())
    } else if t.cases.is_empty() {
        (
            if files > 0 {
                token::STATUS_ERROR
            } else {
                token::TEXT_TERTIARY
            },
            format!("No tests ran{skipped}"),
        )
    } else if t.failed > 0 {
        (
            token::STATUS_ERROR,
            format!(
                "{} passed · {} failed · {:.0} ms{skipped}",
                t.passed,
                t.failed,
                t.ms.unwrap_or(0.0)
            ),
        )
    } else {
        (
            if files > 0 {
                token::STATUS_WARNING
            } else {
                token::STATUS_SUCCESS
            },
            format!(
                "{} passed · {:.0} ms{skipped}",
                t.passed,
                t.ms.unwrap_or(0.0)
            ),
        )
    };
    let l = ui::label(c, theme, bar, TextRole::Small, tone, text);
    c.entity(l).insert(ui::tid("studio.tests.summary"));
}

fn tests_body(c: &mut Commands, theme: &PrismTheme, col: Entity, t: &TestView) {
    pad_col(c, col);
    for (i, e) in t.errors.iter().enumerate() {
        let abs = e.file.to_string_lossy().into_owned();
        let r = ui::clickable_row(
            c,
            theme,
            col,
            row_node(),
            StudioCommand::Debug(DebugCmd::OpenAt {
                abs: abs.clone(),
                line: e.line,
                col: e.column,
            }),
        );
        c.entity(r)
            .insert(ui::tid(format!("studio.tests.error.{i}")));
        ui::label(c, theme, r, TextRole::MonoSmall, token::STATUS_ERROR, "✗");
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            token::TEXT_TERTIARY,
            format!("{}:{}:{}", short(&abs), e.line, e.column),
        );
        ui::label(
            c,
            theme,
            r,
            TextRole::Small,
            token::TEXT_PRIMARY,
            e.message.clone(),
        );
    }
    for (i, case) in t.cases.iter().enumerate() {
        let click = match &case.at {
            Some((f, l, col)) => StudioCommand::Debug(DebugCmd::OpenAt {
                abs: f.to_string_lossy().into_owned(),
                line: *l,
                col: *col,
            }),
            None => StudioCommand::Debug(DebugCmd::RerunTest(case.name.clone())),
        };
        let r = ui::clickable_row(c, theme, col, row_node(), click);
        c.entity(r).insert(ui::tid(format!("studio.tests.row.{i}")));
        let (mark, tone) = match case.status {
            Status::Passed => ("✓", token::STATUS_SUCCESS),
            Status::Failed => ("✗", token::STATUS_ERROR),
            Status::Running => ("…", token::TEXT_TERTIARY),
            Status::Pending => ("·", token::TEXT_TERTIARY),
        };
        ui::label(c, theme, r, TextRole::MonoSmall, tone, mark);
        ui::label(
            c,
            theme,
            r,
            TextRole::MonoSmall,
            token::TEXT_PRIMARY,
            case.name.clone(),
        );
        if case.status != Status::Running {
            ui::label(
                c,
                theme,
                r,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("{:.1} ms", case.ms),
            );
        }
        if let Some((f, l, _)) = &case.at {
            ui::label(
                c,
                theme,
                r,
                TextRole::Small,
                token::TEXT_TERTIARY,
                format!("{}:{l}", short(&f.to_string_lossy())),
            );
        }
        ui::button(
            c,
            theme,
            r,
            format!("studio.tests.rerun.{i}"),
            "",
            Some(Icon::Refresh),
            None,
            ButtonKind::Ghost,
            StudioCommand::Debug(DebugCmd::RerunTest(case.name.clone())),
            !t.running,
        );
        if let Some(m) = &case.message
            && case.status == Status::Failed
        {
            let first = m.lines().next().unwrap_or("");
            let d = ui::hbox(c, col, 8.0);
            c.entity(d).insert(Node {
                padding: UiRect::new(Val::Px(26.0), Val::Px(6.0), Val::Px(0.0), Val::Px(2.0)),
                flex_shrink: 0.0,
                ..default()
            });
            ui::label(
                c,
                theme,
                d,
                TextRole::Small,
                token::STATUS_ERROR,
                first.to_string(),
            );
        }
        for line in case.output.iter().take(6) {
            let d = ui::hbox(c, col, 8.0);
            c.entity(d).insert(Node {
                padding: UiRect::new(Val::Px(26.0), Val::Px(6.0), Val::Px(0.0), Val::Px(0.0)),
                flex_shrink: 0.0,
                ..default()
            });
            ui::label(
                c,
                theme,
                d,
                TextRole::MonoSmall,
                token::TEXT_TERTIARY,
                line.clone(),
            );
        }
    }
}

// ---- systems ------------------------------------------------------------------------------------

pub fn plugin(app: &mut App) {
    app.add_observer(on_search);
}

fn on_search(ev: On<SearchChanged>, fields: Query<&DInput>, mut studio: ResMut<Studio>) {
    let Ok(k) = fields.get(ev.entity) else { return };
    let d = &mut studio.debug;
    match k {
        DInput::Repl => d.repl_text = ev.text.clone(),
        DInput::Watch => d.watch_text = ev.text.clone(),
        DInput::TestFilter => d.test_filter = ev.text.clone(),
    }
}

/// `Enter` in one of the fields and the debugger's function keys.
pub fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    focus: Option<Res<InputFocus>>,
    fields: Query<(&SearchField, &DInput)>,
    mut editables: Query<&mut EditableText>,
    mut studio: ResMut<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    let enter = keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter);
    if enter
        && let Some(f) = focus.as_ref().and_then(|f| f.get())
        && let Some((_, kind)) = fields.iter().find(|(s, _)| s.input == f)
    {
        let d = &mut studio.debug;
        let (text, cmd): (String, fn(String) -> DebugCmd) = match kind {
            DInput::Repl => (std::mem::take(&mut d.repl_text), DebugCmd::Repl),
            DInput::Watch => (std::mem::take(&mut d.watch_text), DebugCmd::AddWatch),
            DInput::TestFilter => (d.test_filter.clone(), DebugCmd::RunTests),
        };
        if !text.trim().is_empty() || *kind == DInput::TestFilter {
            out.write(StudioCommand::Debug(cmd(text)));
            if *kind != DInput::TestFilter
                && let Ok(mut e) = editables.get_mut(f)
            {
                e.editor_mut().set_text("");
            }
        }
        return;
    }
    if studio.debug.dbg.state != State::Stopped {
        return;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let cmd = if keys.just_pressed(KeyCode::F5) {
        Some(DebugCmd::Continue)
    } else if keys.just_pressed(KeyCode::F10) {
        Some(DebugCmd::StepOver)
    } else if keys.just_pressed(KeyCode::F11) {
        Some(if shift {
            DebugCmd::StepOut
        } else {
            DebugCmd::StepIn
        })
    } else {
        None
    };
    if let Some(c) = cmd {
        out.write(StudioCommand::Debug(c));
    }
}

/// Once a frame: folds in what the game and the test worker sent, attaches by itself while a game
/// runs, brings the editor to a stop, and fills the regions whose model moved.
pub fn sync(world: &mut World) {
    {
        let mut s = world.resource_mut::<Studio>();
        // a game that can be debugged: Play (debug), from the build's end (the port opens before
        // the hello), not a standalone release run
        let playing = s.session().is_some_and(|x| {
            matches!(
                x.play().state(),
                PlayState::Starting | PlayState::Running { .. }
            ) && x.play().mode() == prism_studio_core::play::PlayMode::Debug
        });
        let d = &mut s.debug;
        d.dbg.poll();
        d.tests.poll();
        if !playing {
            d.tries = 0;
            d.next_try = None;
            d.attach_since = None;
        } else if d.auto && !d.dbg.connected() && d.next_try.is_none_or(|t| Instant::now() >= t) {
            let since = *d.attach_since.get_or_insert_with(Instant::now);
            d.tries += 1;
            d.next_try = Some(Instant::now() + backoff(d.tries));
            let addr = d.addr.clone();
            if let Err(e) = d.dbg.connect(&addr) {
                d.dbg.note = Some(attach_problem(&e, &addr, since.elapsed()));
                d.dbg.rev += 1;
            }
        }
    }
    // a new stop: the Debugger tab, then the script at the line once the stack is known
    let (stop, goto) = {
        let mut s = world.resource_mut::<Studio>();
        let d = &mut s.debug;
        let stop = d.dbg.stops != d.seen_stops;
        d.seen_stops = d.dbg.stops;
        let goto = if d.dbg.state == State::Stopped && d.goto_pending() {
            d.stopped_at().map(|(p, l)| (p.to_string(), l))
        } else {
            None
        };
        (stop, goto)
    };
    if stop {
        world.write_message(StudioCommand::Dock(crate::dock::DockCmd::Show(
            "studio.debugger".into(),
        )));
    }
    if let Some((abs, line)) = goto {
        world.write_message(StudioCommand::Debug(DebugCmd::OpenAt { abs, line, col: 1 }));
    }
    let regions: Vec<(Entity, DRegion, u64)> = world
        .query::<(Entity, &DRegion, &Built)>()
        .iter(world)
        .map(|(e, r, b)| (e, *r, b.rev))
        .collect();
    for (e, which, built) in regions {
        let now = rev_of(which, &world.resource::<Studio>().debug);
        if now != built {
            if let Some(mut b) = world.get_mut::<Built>(e) {
                b.rev = now;
            }
            fill_region(world, e);
        }
    }
}

/// The lines a gutter marks for a script's absolute path: its breakpoints and the stopped line.
pub fn gutter_marks(d: &DebugUi, abs: &str) -> (BTreeSet<u32>, Option<u32>) {
    (
        d.dbg.breakpoints.get(abs).cloned().unwrap_or_default(),
        d.stopped_at().filter(|(p, _)| *p == abs).map(|(_, l)| l),
    )
}
