//! Play in the window (session S7): the Play controls of the project bar, the Console page (the
//! game's output, filters and a profiler strip), the Live page (the game's entities, read-only) and
//! the status item.
//!
//! The pages follow the asset browser's rule: the search field is never rebuilt (typing must not
//! lose the focus), and every other part is a **region** that is built again when its own counter
//! in [`PlayView::revs`] moves. A burst of log lines moves a counter at most ten times a second
//! (the core wakes the loop that often), and the rows are the last [`ROWS`] that pass the filter.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use bevy::ui_widgets::ValueChange;
use bevy::window::RequestRedraw;
use bevy_prism::inspector::Panel;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::HostPageBody;
use bevy_prism::inspector::shell::{HostStatus, StatusItem, StatusTone};
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::toast::ShowToast;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, SearchChanged, spawn_chip_button, spawn_empty_state, spawn_search_field,
};
use prism_slp::Level;
use prism_studio_core::console::{Entry, Filter, Source};
use prism_studio_core::play::{PlayState, ReloadOutcome};
use serde_json::Value;

use crate::commands::{StudioCommand, kbd};
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// The most console rows built.
pub const ROWS: usize = 250;
/// The most entity rows built on the Live page.
pub const LIVE_ROWS: usize = 500;
/// The frames the sparkline draws.
const BARS: usize = 60;

/// What the console's toolbar and the Live page do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleCmd {
    ToggleLevel(Level),
    ToggleGame,
    ToggleStudio,
    SetSearch(String),
    Clear,
    TogglePause,
}

/// What the Live page does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveCmd {
    Select(Option<u64>),
    Toggle(u64),
}

/// One counter per region: the region is built again when its counter moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PRevs {
    pub toolbar: u64,
    pub strip: u64,
    pub rows: u64,
    pub live: u64,
}

/// How the Console and the Live page are arranged.
pub struct PlayView {
    pub filter: Filter,
    /// The rows stop following the game (the user is reading).
    pub paused: bool,
    pub revs: PRevs,
    /// Entities of the Live page whose children are hidden.
    pub collapsed: HashSet<u64>,
    /// When the project bar last got a profiler update.
    pub(crate) last_bar: Option<Instant>,
    /// When the rows were last built (a burst is built at most five times a second).
    last_rows: Option<Instant>,
    /// The crash of this run was already told.
    pub(crate) crash_told: bool,
}

impl Default for PlayView {
    fn default() -> Self {
        Self {
            filter: Filter::default(),
            paused: false,
            revs: PRevs {
                toolbar: 1,
                strip: 1,
                rows: 1,
                live: 1,
            },
            collapsed: HashSet::new(),
            last_bar: None,
            last_rows: None,
            crash_told: false,
        }
    }
}

impl Studio {
    /// Console toolbar and search.
    pub fn run_console(&mut self, c: ConsoleCmd) {
        let v = &mut self.play_view;
        match c {
            ConsoleCmd::ToggleLevel(l) => v.filter.toggle_level(l),
            ConsoleCmd::ToggleGame => v.filter.game = !v.filter.game,
            ConsoleCmd::ToggleStudio => v.filter.studio = !v.filter.studio,
            ConsoleCmd::SetSearch(t) => {
                if v.filter.search == t {
                    return;
                }
                v.filter.search = t;
            }
            ConsoleCmd::Clear => {
                if let Some(s) = &mut self.session {
                    s.play_mut().console_mut().clear();
                }
            }
            ConsoleCmd::TogglePause => v.paused = !v.paused,
        }
        v.revs.toolbar += 1;
        v.revs.rows += 1;
    }

    /// The Live page's selection and folding.
    pub fn run_live(&mut self, c: LiveCmd) {
        match c {
            LiveCmd::Select(id) => {
                if let Some(s) = &mut self.session {
                    s.play_mut().select_entity(id);
                }
            }
            LiveCmd::Toggle(id) => {
                if !self.play_view.collapsed.remove(&id) {
                    self.play_view.collapsed.insert(id);
                }
            }
        }
        self.play_view.revs.live += 1;
    }

    /// Takes what Play reported into the regions' counters. `fx` gets the toasts.
    pub fn play_changed(
        &mut self,
        ch: &prism_studio_core::play::PlayChange,
        fx: &mut Vec<crate::commands::Effect>,
    ) {
        use crate::commands::Effect;
        let v = &mut self.play_view;
        if ch.state {
            self.revs.bar += 1;
            // The Game card and the viewport's banner follow the state; a game that is gone
            // holds no input.
            self.revs.doc += 1;
            if !self
                .session
                .as_ref()
                .is_some_and(|s| s.play().state().has_process())
            {
                self.view.game_capture = false;
            }
            v.revs.toolbar += 1;
            v.revs.strip += 1;
            v.revs.rows += 1;
            v.revs.live += 1;
        }
        if ch.console {
            if !v.paused {
                v.revs.rows += 1;
            }
            v.revs.toolbar += 1;
        }
        if ch.profile {
            v.revs.strip += 1;
            // the project bar shows the frame rate: once a second is plenty
            if v.last_bar
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            {
                v.last_bar = Some(Instant::now());
                self.revs.bar += 1;
                if self.view.game {
                    self.revs.doc += 1;
                }
            }
        }
        if ch.live {
            v.revs.live += 1;
        }
        for n in &ch.notes {
            let name = n.rel.rsplit('/').next().unwrap_or(&n.rel);
            fx.push(match &n.outcome {
                ReloadOutcome::Reloaded { ms } => Effect::Toast(ShowToast::success(
                    "Hot reload",
                    format!("{name} reloaded in the game ({ms} ms)"),
                )),
                ReloadOutcome::Rejected(why) => Effect::Toast(ShowToast::error(
                    "The game rejected the change",
                    format!("{name}: {why}"),
                )),
                ReloadOutcome::NotSeen => Effect::Toast(ShowToast::warning(
                    "Saved, but not reloaded",
                    format!("{name}: the game has not reloaded it (is its file watcher on?)"),
                )),
                ReloadOutcome::NeedsRestart => Effect::Toast(ShowToast::info(
                    "Rust changed",
                    format!("{name}: restart the game to run the new code"),
                )),
            });
        }
        // a crash is told once per run, however many changes follow it
        if let Some(s) = &self.session {
            match s.play().state() {
                PlayState::Crashed { summary, .. } if !self.play_view.crash_told => {
                    self.play_view.crash_told = true;
                    fx.push(Effect::Toast(ShowToast::error(
                        "The game crashed",
                        summary.clone(),
                    )));
                }
                PlayState::Building | PlayState::Starting => self.play_view.crash_told = false,
                _ => {}
            }
        }
    }
}

// ---- the project bar -----------------------------------------------------------------------

/// What the bar's play chip says.
pub fn chip_look(state: &PlayState) -> (Icon, bevy::feathers::theme::ThemeToken) {
    match state {
        PlayState::Idle | PlayState::Stopped { .. } => (Icon::Play, token::TEXT_TERTIARY),
        PlayState::Building | PlayState::Starting | PlayState::Stopping => {
            (Icon::Busy, token::ACCENT_TOOLS)
        }
        PlayState::Running { linked: true } => (Icon::Success, token::STATUS_SUCCESS),
        PlayState::Running { linked: false } => (Icon::Warning, token::STATUS_WARNING),
        PlayState::BuildFailed { .. } | PlayState::Crashed { .. } => {
            (Icon::Error, token::STATUS_ERROR)
        }
    }
}

/// The text of the bar's chip and of the status item: the state and, while playing, the frame rate.
pub fn state_text(s: &prism_studio_core::session::Session) -> String {
    let play = s.play();
    let mut t = play.state().label();
    if matches!(play.state(), PlayState::Running { linked: true })
        && let Some(p) = play.profile()
    {
        t.push_str(&format!(" · {:.0} fps", p.fps));
    }
    t
}

/// The Play, Stop and Restart buttons and the state chip, built into the project bar.
pub fn bar_controls(
    c: &mut Commands,
    theme: &PrismTheme,
    bar: Entity,
    s: &prism_studio_core::session::Session,
) {
    let state = s.play().state();
    if *state != PlayState::Idle {
        let (glyph, color) = chip_look(state);
        let chip = ui::clickable_row(
            c,
            theme,
            bar,
            Node {
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(Val::Px(11.0)),
                flex_shrink: 0.0,
                ..default()
            },
            StudioCommand::ShowConsole,
        );
        c.entity(chip).insert(ui::tid("studio.play_status"));
        ui::chip(c, theme, chip, glyph, &state_text(s), color);
    }
    play_buttons(c, theme, bar, state, "studio.bar");
}

/// Play, or Stop (and Restart while running), for a state.
pub fn play_buttons(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    state: &PlayState,
    id: &str,
) {
    let busy = matches!(
        state,
        PlayState::Building | PlayState::Starting | PlayState::Running { .. }
    );
    if busy {
        ui::button(
            c,
            theme,
            parent,
            format!("{id}.stop"),
            "Stop",
            Some(Icon::Close),
            Some(&kbd("R")),
            ButtonKind::Secondary,
            StudioCommand::Stop,
            true,
        );
        if matches!(state, PlayState::Running { .. }) {
            ui::button(
                c,
                theme,
                parent,
                format!("{id}.restart"),
                "Restart",
                Some(Icon::Refresh),
                None,
                ButtonKind::Secondary,
                StudioCommand::Restart,
                true,
            );
        }
    } else {
        ui::button(
            c,
            theme,
            parent,
            format!("{id}.play"),
            "Play",
            Some(Icon::Play),
            Some(&kbd("R")),
            ButtonKind::Primary,
            StudioCommand::Play,
            *state != PlayState::Stopping,
        );
    }
}

/// The status bar's build item (docs/studio-ux.md §4.4): progress while Cargo runs, the result
/// after; a click opens Build output.
fn build_item(s: &prism_studio_core::session::Session) -> Option<StatusItem> {
    use prism_studio_core::build::Outcome;
    let b = s.build_state();
    if b.running {
        let p = &b.progress;
        let mut t = match &p.current {
            Some(c) => format!("Compiling {c} {}", p.count()),
            None => format!("Building {}", p.count()),
        };
        if let Some(f) = p.fraction() {
            t.push_str(&format!(" · {:.0}%", f * 100.0));
        }
        if let Some(left) = p.time_left() {
            t.push_str(&format!(" · ~{} s left", left.as_secs().max(1)));
        }
        return Some(
            StatusItem::new("studio.build", t)
                .tone(StatusTone::Busy)
                .tooltip("Build", "Cargo is building. Click for its output.")
                .opens(pages::BUILD)
                .order(5),
        );
    }
    let f = b.finished.as_ref()?;
    let (icon, tone, text) = match f.outcome {
        Outcome::Success => (
            Icon::Success,
            StatusTone::Ok,
            match b.warnings() {
                0 => format!("Build ok · {:.1} s", f.duration.as_secs_f32()),
                n => format!(
                    "Build ok · {n} warning{} · {:.1} s",
                    if n == 1 { "" } else { "s" },
                    f.duration.as_secs_f32()
                ),
            },
        ),
        Outcome::Failed => (
            Icon::Error,
            StatusTone::Error,
            match b.errors() {
                0 => "Build failed".to_string(),
                1 => "Build failed · 1 error".to_string(),
                n => format!("Build failed · {n} errors"),
            },
        ),
        Outcome::Cancelled => (Icon::Warning, StatusTone::Neutral, "Build cancelled".into()),
    };
    Some(
        StatusItem::new("studio.build", text)
            .icon(icon)
            .tone(tone)
            .tooltip("Build", "The last build. Click for its output.")
            .opens(pages::BUILD)
            .order(5),
    )
}

/// The status bar items: the build, and the game's state with its frame rate (a click opens the
/// Console).
pub fn status(studio: Res<Studio>, mut host: ResMut<HostStatus>) {
    let Some(s) = studio.session() else {
        host.remove("studio.play");
        host.remove("studio.build");
        return;
    };
    match build_item(s) {
        Some(i) => host.set(i),
        None => host.remove("studio.build"),
    }
    let state = s.play().state();
    if *state == PlayState::Idle {
        host.remove("studio.play");
        return;
    }
    let (icon, tone) = match state {
        PlayState::Building | PlayState::Starting | PlayState::Stopping => (None, StatusTone::Busy),
        PlayState::Running { linked: true } if s.play().paused() => {
            (Some(Icon::Pause), StatusTone::Warning)
        }
        PlayState::Running { linked: true } => (Some(Icon::Play), StatusTone::Ok),
        PlayState::Running { linked: false } => (Some(Icon::Warning), StatusTone::Warning),
        PlayState::BuildFailed { .. } | PlayState::Crashed { .. } => {
            (Some(Icon::Error), StatusTone::Error)
        }
        _ => (Some(Icon::Info), StatusTone::Neutral),
    };
    let mut item = StatusItem::new("studio.play", crate::topbar::chip_view(s).text)
        .tone(tone)
        .tooltip("Play", "The game's state. Click for its console.")
        .opens(pages::CONSOLE)
        .order(10);
    if let Some(i) = icon {
        item = item.icon(i);
    }
    host.set(item);
}

// ---- regions -------------------------------------------------------------------------------

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PRegion {
    Toolbar,
    Strip,
    Rows,
    Live,
}

#[derive(Component)]
struct PBuilt(u64);

#[derive(Component)]
struct ConsoleSearch;

/// A row of the console.
#[derive(Component)]
struct ConsoleRow;

/// A row of the Live page's tree.
#[derive(Component)]
struct LiveRow;

/// The bars of the profiler's sparkline.
#[derive(Component)]
struct ProfilerBars;

#[derive(Component)]
struct LevelChip(Level);

#[derive(Component, Clone, Copy)]
struct SourceChip(bool);

fn rev_of(r: PRegion, v: &PlayView) -> u64 {
    match r {
        PRegion::Toolbar => v.revs.toolbar,
        PRegion::Strip => v.revs.strip,
        PRegion::Rows => v.revs.rows,
        PRegion::Live => v.revs.live,
    }
}

pub fn plugin(app: &mut App) {
    app.add_observer(on_search).add_observer(on_chip);
}

fn on_search(
    ev: On<SearchChanged>,
    fields: Query<(), With<ConsoleSearch>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if fields.get(ev.entity).is_ok() {
        out.write(StudioCommand::Console(ConsoleCmd::SetSearch(
            ev.text.clone(),
        )));
    }
}

fn on_chip(
    ev: On<ValueChange<bool>>,
    levels: Query<&LevelChip>,
    sources: Query<&SourceChip>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(l) = levels.get(ev.source) {
        out.write(StudioCommand::Console(ConsoleCmd::ToggleLevel(l.0)));
    } else if let Ok(s) = sources.get(ev.source) {
        out.write(StudioCommand::Console(if s.0 {
            ConsoleCmd::ToggleGame
        } else {
            ConsoleCmd::ToggleStudio
        }));
    }
}

fn column(world: &mut World, parent: Entity) -> Entity {
    world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(parent),
        ))
        .id()
}

fn region(world: &mut World, parent: Entity, which: PRegion, node: Node) -> Entity {
    let rev = rev_of(which, &world.resource::<Studio>().play_view);
    let e = world
        .spawn((node, which, PBuilt(rev), ChildOf(parent)))
        .id();
    build_region(world, e, which);
    e
}

/// The Console page.
pub fn build_console_page(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        ui::build(world, |c, theme| {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.console.empty",
                Icon::Terminal,
                "No project",
                "Open a project to play it and see what it says.",
                None,
            );
        });
        return;
    }
    {
        // the search field starts empty, so the filter does too
        let mut s = world.resource_mut::<Studio>();
        if !s.play_view.filter.search.is_empty() {
            s.play_view.filter.search.clear();
            s.play_view.revs.rows += 1;
        }
        s.play_view.paused = false;
    }
    let root = column(world, body);
    world
        .entity_mut(root)
        .insert(ui::tid("studio.console.root"));
    let top = world
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    ui::build(world, |c, theme| {
        let search =
            spawn_search_field(c, theme, top, "studio.console.search", "Filter the output");
        c.entity(search).insert(ConsoleSearch);
    });
    region(
        world,
        root,
        PRegion::Toolbar,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(4.0),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
    );
    region(
        world,
        root,
        PRegion::Strip,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            column_gap: Val::Px(10.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
    );
    region(
        world,
        root,
        PRegion::Rows,
        Node {
            flex_grow: 1.0,
            min_height: Val::Px(0.0),
            border: UiRect::top(Val::Px(1.0)),
            flex_direction: FlexDirection::Column,
            ..default()
        },
    );
}

/// The Live page.
pub fn build_live_page(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        ui::build(world, |c, theme| {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.live.empty",
                Icon::Tree,
                "No project",
                "Open a project and press Play to see the game's entities.",
                None,
            );
        });
        return;
    }
    let root = column(world, body);
    world.entity_mut(root).insert(ui::tid("studio.live.root"));
    region(
        world,
        root,
        PRegion::Strip,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            column_gap: Val::Px(10.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
    );
    region(
        world,
        root,
        PRegion::Live,
        Node {
            flex_grow: 1.0,
            min_height: Val::Px(0.0),
            flex_direction: FlexDirection::Column,
            border: UiRect::top(Val::Px(1.0)),
            ..default()
        },
    );
}

/// Builds the regions whose counter moved, and tells Play whether the Live page is on screen.
pub fn sync(world: &mut World) {
    let live_open = world
        .query::<&HostPageBody>()
        .iter(world)
        .any(|p| p.0 == pages::LIVE);
    if let Some(s) = world.resource::<Studio>().session() {
        s.play().set_live_wanted(live_open);
    }
    let revs = world.resource::<Studio>().play_view.revs;
    let at = |r: PRegion| match r {
        PRegion::Toolbar => revs.toolbar,
        PRegion::Strip => revs.strip,
        PRegion::Rows => revs.rows,
        PRegion::Live => revs.live,
    };
    let stale: Vec<(Entity, PRegion)> = world
        .query::<(Entity, &PRegion, &PBuilt)>()
        .iter(world)
        .filter(|(_, r, b)| b.0 != at(**r))
        .map(|(e, r, _)| (e, *r))
        .collect();
    for (e, r) in stale {
        // a burst is built at most five times a second
        if r == PRegion::Rows {
            let mut s = world.resource_mut::<Studio>();
            let wait = s
                .play_view
                .last_rows
                .is_some_and(|t| t.elapsed() < Duration::from_millis(200));
            if wait {
                world.write_message(RequestRedraw);
                continue;
            }
            s.bypass_change_detection().play_view.last_rows = Some(Instant::now());
        }
        let rev = rev_of(r, &world.resource::<Studio>().play_view);
        let kids: Vec<Entity> = world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        world.entity_mut(e).insert(PBuilt(rev));
        build_region(world, e, r);
    }
}

fn build_region(world: &mut World, holder: Entity, which: PRegion) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| match which {
            PRegion::Toolbar => build_toolbar(c, theme, holder, &studio),
            PRegion::Strip => build_strip(c, theme, holder, &studio),
            PRegion::Rows => build_rows(c, theme, holder, &studio),
            PRegion::Live => build_live(c, theme, holder, &studio),
        });
    });
}

// ---- the toolbar -----------------------------------------------------------------------------

fn build_toolbar(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let v = &studio.play_view;
    let counts = s.play().console().counts();
    play_buttons(c, theme, parent, s.play().state(), "studio.console");
    for l in [Level::Debug, Level::Info, Level::Warn, Level::Error] {
        let chip = spawn_chip_button(
            c,
            theme,
            parent,
            format!("studio.console.level.{}", l.as_str().to_lowercase()),
            &format!("{} {}", level_word(l), counts[l as usize]),
            None,
            v.filter.level_on(l),
        );
        c.entity(chip).insert(LevelChip(l));
    }
    for (is_game, label, on) in [
        (true, "Game", v.filter.game),
        (false, "Studio", v.filter.studio),
    ] {
        let chip = spawn_chip_button(
            c,
            theme,
            parent,
            format!(
                "studio.console.source.{}",
                if is_game { "game" } else { "studio" }
            ),
            label,
            None,
            on,
        );
        c.entity(chip).insert(SourceChip(is_game));
    }
    ui::button(
        c,
        theme,
        parent,
        "studio.console.pause",
        if v.paused { "Resume" } else { "Pause" },
        Some(if v.paused { Icon::Play } else { Icon::Pause }),
        None,
        ButtonKind::Secondary,
        StudioCommand::Console(ConsoleCmd::TogglePause),
        true,
    );
    ui::button(
        c,
        theme,
        parent,
        "studio.console.clear",
        "Clear",
        Some(Icon::Trash),
        None,
        ButtonKind::Secondary,
        StudioCommand::Console(ConsoleCmd::Clear),
        true,
    );
}

fn level_word(l: Level) -> &'static str {
    match l {
        Level::Trace => "Trace",
        Level::Debug => "Debug",
        Level::Info => "Info",
        Level::Warn => "Warn",
        Level::Error => "Error",
    }
}

// ---- the profiler strip ----------------------------------------------------------------------

fn build_strip(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let play = s.play();
    let Some(p) = play.profile().filter(|_| play.state().has_process()) else {
        let text = match play.state() {
            PlayState::Running { linked: false } => {
                "No profiler: the game was built without the Studio link."
            }
            PlayState::Building | PlayState::Starting => "Waiting for the game…",
            _ => "The profiler shows here while the game plays.",
        };
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            text,
        );
        return;
    };
    ui::label(
        c,
        theme,
        parent,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        format!("{:.0} fps", p.fps),
    );
    ui::label(
        c,
        theme,
        parent,
        TextRole::MonoSmall,
        token::TEXT_SECONDARY,
        format!(
            "{:.1} ms  p95 {:.1}  max {:.1}",
            p.mean_ms, p.p95_ms, p.max_ms
        ),
    );
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("{} entities", p.entities),
    );
    // the sparkline: one bar per sample, a frame budget of 16.7 ms is green, 33 ms yellow
    let hist: Vec<f32> = play
        .history()
        .iter()
        .rev()
        .take(BARS)
        .rev()
        .copied()
        .collect();
    let top = hist.iter().cloned().fold(16.7_f32, f32::max) * 1.1;
    let bars = c
        .spawn((
            Node {
                height: Val::Px(24.0),
                column_gap: Val::Px(1.0),
                align_items: AlignItems::FlexEnd,
                flex_shrink: 0.0,
                ..default()
            },
            ProfilerBars,
            ui::tid("studio.profiler.bars"),
            ChildOf(parent),
        ))
        .id();
    for ms in hist {
        let color = if ms <= 16.8 {
            token::STATUS_SUCCESS
        } else if ms <= 33.4 {
            token::STATUS_WARNING
        } else {
            token::STATUS_ERROR
        };
        c.spawn((
            Node {
                width: Val::Px(3.0),
                height: Val::Px((ms / top * 24.0).clamp(1.0, 24.0)),
                ..default()
            },
            BackgroundColor(theme.color(color)),
            inert(),
            ChildOf(bars),
        ));
    }
}

// ---- the console rows ------------------------------------------------------------------------

fn level_color(l: Level) -> bevy::feathers::theme::ThemeToken {
    match l {
        Level::Error => token::STATUS_ERROR,
        Level::Warn => token::STATUS_WARNING,
        Level::Info => token::TEXT_SECONDARY,
        Level::Debug | Level::Trace => token::TEXT_TERTIARY,
    }
}

fn letter(l: Level) -> &'static str {
    match l {
        Level::Error => "E",
        Level::Warn => "W",
        Level::Info => "I",
        Level::Debug => "D",
        Level::Trace => "T",
    }
}

/// `+12.345` seconds since the game started, `--` for what came before.
pub fn stamp(ts_ms: u64, started_ms: u64) -> String {
    if started_ms == 0 || ts_ms < started_ms {
        return "      --".into();
    }
    format!("{:>+8.3}", (ts_ms - started_ms) as f64 / 1000.0)
}

fn build_rows(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let play = s.play();
    let (entries, total) = play.console().visible(&studio.play_view.filter, ROWS);
    let scroll = ui::scroll_area(c, parent);
    if !studio.play_view.paused {
        // follow the tail: the layout clamps this to the end of the content
        c.entity(scroll)
            .insert(ScrollPosition(Vec2::new(0.0, 1.0e7)));
    }
    if entries.is_empty() {
        let text = if play.console().is_empty() {
            format!(
                "Press Play ({}) to build and run the game. What it says shows here.",
                kbd("R")
            )
        } else {
            "Nothing passes the filter.".to_string()
        };
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Small,
            token::TEXT_TERTIARY,
            text,
        );
        return;
    }
    if total > entries.len() {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!(
                "… {} earlier lines (the last {} are shown)",
                total - entries.len(),
                entries.len()
            ),
        );
    }
    let started = play.started_ms();
    for (i, e) in entries.iter().enumerate() {
        row(c, theme, scroll, e, started, i);
    }
}

fn row(c: &mut Commands, theme: &PrismTheme, parent: Entity, e: &Entry, started: u64, i: usize) {
    let node = Node {
        padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
        column_gap: Val::Px(8.0),
        align_items: AlignItems::FlexStart,
        flex_shrink: 0.0,
        border_radius: BorderRadius::all(Val::Px(3.0)),
        ..default()
    };
    let r = match &e.at {
        Some(at) => ui::clickable_row(
            c,
            theme,
            parent,
            node,
            StudioCommand::OpenDocument {
                rel: at.rel.clone(),
                line: Some(at.line),
            },
        ),
        None => c.spawn((node, ChildOf(parent))).id(),
    };
    c.entity(r)
        .insert((ConsoleRow, ui::tid(format!("studio.console.row.{i}"))));
    let stamp_text = stamp(e.ts_ms, started);
    let mut stamp_font = theme.text(TextRole::MonoSmall);
    stamp_font.font_size = bevy::text::FontSize::Px(11.5);
    c.spawn((
        Text::new(stamp_text),
        stamp_font.clone(),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        inert(),
        ChildOf(r),
    ));
    c.spawn((
        Text::new(letter(e.level)),
        stamp_font,
        TextColor(theme.color(level_color(e.level))),
        inert(),
        ChildOf(r),
    ));
    let message_color = match (e.source, e.level) {
        (_, Level::Error) => token::STATUS_ERROR,
        (_, Level::Warn) => token::STATUS_WARNING,
        (Source::Studio, _) => token::ACCENT_TOOLS,
        _ => token::TEXT_PRIMARY,
    };
    let text = if e.target.is_empty() || e.source == Source::Studio {
        e.message.clone()
    } else {
        format!("{}  {}", short_target(&e.target), e.message)
    };
    c.spawn((
        Text::new(text),
        theme.text(TextRole::MonoSmall),
        TextColor(theme.color(message_color)),
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            ..default()
        },
        inert(),
        ChildOf(r),
    ));
    if let Some(at) = &e.at {
        let name = at.rel.rsplit('/').next().unwrap_or(&at.rel);
        c.spawn((
            Text::new(format!("{name}:{}", at.line)),
            theme.text(TextRole::MonoSmall),
            TextColor(theme.color(token::ACCENT_TOOLS)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            inert(),
            ChildOf(r),
        ));
    }
}

/// The last two segments of a Rust path: `volley::logic::fire` shows as `logic::fire`.
pub fn short_target(t: &str) -> String {
    let parts: Vec<&str> = t.split("::").collect();
    if parts.len() <= 2 {
        t.to_string()
    } else {
        parts[parts.len() - 2..].join("::")
    }
}

// ---- the Live page ---------------------------------------------------------------------------

/// `4v2` for entity index 4, generation 2.
pub fn entity_label(id: u64) -> String {
    format!("{}v{}", id & 0xffff_ffff, id >> 32)
}

/// The rows of the tree, in order, with their depth, hiding the children of collapsed entities.
pub fn tree_order(
    rows: &[prism_slp::EntityRow],
    collapsed: &HashSet<u64>,
    limit: usize,
) -> Vec<(usize, usize, bool)> {
    let known: HashSet<u64> = rows.iter().map(|r| r.id).collect();
    let mut children: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        match r.parent.filter(|p| known.contains(p)) {
            Some(p) => children.entry(p).or_default().push(i),
            None => roots.push(i),
        }
    }
    let mut out = Vec::new();
    let mut stack: Vec<(usize, usize)> = roots.into_iter().rev().map(|i| (i, 0)).collect();
    while let Some((i, depth)) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let kids = children.get(&rows[i].id);
        out.push((i, depth, kids.is_some()));
        if let Some(kids) = kids
            && !collapsed.contains(&rows[i].id)
        {
            stack.extend(kids.iter().rev().map(|k| (*k, depth + 1)));
        }
    }
    out
}

fn build_live(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    let play = s.play();
    let linked = matches!(play.state(), PlayState::Running { linked: true });
    let Some(snap) = play.snapshot().filter(|_| linked) else {
        let text = match play.state() {
            PlayState::Running { linked: true } => "Asking the game for its entities…".to_string(),
            PlayState::Running { linked: false } => {
                "The game was built without the Studio link (the `studio` feature), so its world cannot be shown.".to_string()
            }
            PlayState::Building | PlayState::Starting => "Waiting for the game…".to_string(),
            _ => format!("Press Play ({}) to see the entities of the running game, read-only.", kbd("R")),
        };
        spawn_empty_state(
            c,
            theme,
            parent,
            "studio.live.waiting",
            Icon::Tree,
            "The game's world",
            &text,
            None,
        );
        return;
    };
    let selected = play.selected_entity();
    let order = tree_order(&snap.rows, &studio.play_view.collapsed, LIVE_ROWS);
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!(
            "{} entities in the game{} · read-only",
            snap.total,
            if snap.rows.len() < snap.total as usize {
                format!(" (the first {} are listed)", snap.rows.len())
            } else {
                String::new()
            }
        ),
    );
    let scroll = ui::scroll_area(c, parent);
    for (n, (i, depth, has_kids)) in order.iter().enumerate() {
        let r = &snap.rows[*i];
        let is_sel = selected == Some(r.id);
        let row = ui::clickable_row(
            c,
            theme,
            scroll,
            Node {
                padding: UiRect::new(
                    Val::Px(4.0 + 14.0 * *depth as f32),
                    Val::Px(4.0),
                    Val::Px(2.0),
                    Val::Px(2.0),
                ),
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            StudioCommand::Live(LiveCmd::Select(Some(r.id))),
        );
        c.entity(row)
            .insert((LiveRow, ui::tid(format!("studio.live.row.{n}"))));
        if is_sel {
            c.entity(row)
                .insert(BackgroundColor(theme.color(token::SURFACE_HIGH)));
        }
        if *has_kids {
            let chev = ui::clickable_row(
                c,
                theme,
                row,
                Node {
                    width: Val::Px(14.0),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                StudioCommand::Live(LiveCmd::Toggle(r.id)),
            );
            ui::icon(
                c,
                theme,
                chev,
                if studio.play_view.collapsed.contains(&r.id) {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                12.0,
                token::TEXT_SECONDARY,
            );
        } else {
            c.spawn((
                Node {
                    width: Val::Px(14.0),
                    ..default()
                },
                inert(),
                ChildOf(row),
            ));
        }
        let name = r
            .name
            .clone()
            .unwrap_or_else(|| format!("Entity {}", entity_label(r.id)));
        c.spawn((
            Text::new(name),
            theme.text(TextRole::Small),
            TextColor(theme.color(if r.name.is_some() {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_SECONDARY
            })),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            inert(),
            ChildOf(row),
        ));
        c.spawn((
            Text::new(format!("{}  {}", entity_label(r.id), r.components.len())),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            inert(),
            ChildOf(row),
        ));
    }
    if snap.rows.len() > order.len() && studio.play_view.collapsed.is_empty() {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("… {} more not shown", snap.rows.len() - order.len()),
        );
    }
    // the selection's values, below the tree
    let Some(sel) = selected else {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Select an entity to see its components' values.",
        );
        return;
    };
    let details = c
        .spawn((
            Node {
                max_height: Val::Percent(50.0),
                min_height: Val::Px(120.0),
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                border: UiRect::top(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            ui::tid("studio.live.values"),
            ChildOf(parent),
        ))
        .id();
    let Some(e) = play.entity().filter(|e| e.id == sel) else {
        ui::label(
            c,
            theme,
            details,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("Reading {}…", entity_label(sel)),
        );
        return;
    };
    ui::label(
        c,
        theme,
        details,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        format!(
            "{}  {}",
            e.name.clone().unwrap_or_else(|| "Entity".into()),
            entity_label(e.id)
        ),
    );
    let body = ui::scroll_area(c, details);
    for comp in &e.components {
        ui::label(
            c,
            theme,
            body,
            TextRole::SmallStrong,
            token::ACCENT_TOOLS,
            comp.name.clone(),
        );
        match &comp.value {
            None => {
                ui::label(
                    c,
                    theme,
                    body,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    "  not reflected: no value to show",
                );
            }
            Some(v) => {
                let mut lines = Vec::new();
                json_lines(v, 1, &mut lines, 24);
                for l in lines {
                    ui::label(
                        c,
                        theme,
                        body,
                        TextRole::MonoSmall,
                        token::TEXT_SECONDARY,
                        l,
                    );
                }
            }
        }
    }
}

/// A value as indented `name: value` lines; small tuples and lists go on one line.
pub fn json_lines(v: &Value, depth: usize, out: &mut Vec<String>, budget: usize) {
    let pad = "  ".repeat(depth);
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                if out.len() >= budget {
                    out.push(format!("{pad}…"));
                    return;
                }
                match inline(x) {
                    Some(s) => out.push(format!("{pad}{k}: {s}")),
                    None => {
                        out.push(format!("{pad}{k}:"));
                        json_lines(x, depth + 1, out, budget);
                    }
                }
            }
        }
        Value::Array(items) => {
            for (i, x) in items.iter().enumerate() {
                if out.len() >= budget {
                    out.push(format!("{pad}…"));
                    return;
                }
                match inline(x) {
                    Some(s) => out.push(format!("{pad}[{i}] {s}")),
                    None => {
                        out.push(format!("{pad}[{i}]"));
                        json_lines(x, depth + 1, out, budget);
                    }
                }
            }
        }
        other => out.push(format!("{pad}{}", scalar(other))),
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => {
                let t = format!("{f:.3}");
                t.trim_end_matches('0').trim_end_matches('.').to_string()
            }
            _ => n.to_string(),
        },
        Value::String(s) => format!("\"{s}\""),
        Value::Null => "null".into(),
        other => other.to_string(),
    }
}

/// A value that fits on a line: a scalar, or up to six scalars in a list or an object.
fn inline(v: &Value) -> Option<String> {
    match v {
        Value::Array(a) if a.len() <= 6 && a.iter().all(|x| !x.is_array() && !x.is_object()) => {
            Some(format!(
                "({})",
                a.iter().map(scalar).collect::<Vec<_>>().join(", ")
            ))
        }
        Value::Object(m) if m.len() <= 4 && m.values().all(|x| !x.is_array() && !x.is_object()) => {
            Some(format!(
                "{{ {} }}",
                m.iter()
                    .map(|(k, x)| format!("{k}: {}", scalar(x)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
        Value::Array(_) | Value::Object(_) => None,
        other => Some(scalar(other)),
    }
}

/// Used by the page registration: is `p` one of the pages that build their own regions.
pub fn own_regions(p: Panel) -> bool {
    p == pages::CONSOLE || p == pages::LIVE
}

#[cfg(test)]
mod tests {
    use prism_slp::EntityRow;
    use serde_json::json;

    use super::*;

    fn row(id: u64, parent: Option<u64>) -> EntityRow {
        EntityRow {
            id,
            name: None,
            parent,
            components: vec![],
        }
    }

    #[test]
    fn the_tree_is_depth_first_in_snapshot_order_and_folds() {
        let rows = vec![
            row(1, None),
            row(2, Some(1)),
            row(3, Some(2)),
            row(4, Some(1)),
            row(5, None),
            row(6, Some(99)),
        ];
        let all = tree_order(&rows, &HashSet::new(), 100);
        let ids: Vec<(u64, usize)> = all.iter().map(|(i, d, _)| (rows[*i].id, *d)).collect();
        // 6's parent is not in the snapshot: it is a root
        assert_eq!(ids, [(1, 0), (2, 1), (3, 2), (4, 1), (5, 0), (6, 0)]);
        assert!(all[0].2 && !all[2].2);
        let folded = tree_order(&rows, &HashSet::from([2]), 100);
        assert_eq!(
            folded
                .iter()
                .map(|(i, _, _)| rows[*i].id)
                .collect::<Vec<_>>(),
            [1, 2, 4, 5, 6]
        );
        assert_eq!(tree_order(&rows, &HashSet::new(), 2).len(), 2);
    }

    #[test]
    fn values_print_as_short_lines() {
        let mut out = Vec::new();
        json_lines(
            &json!({"translation": [1.0, 2.5, 0.0], "scale": {"x": 1.0, "y": 1}, "name": "a", "deep": {"a": {"b": [1, [2]]}}}),
            1,
            &mut out,
            40,
        );
        assert!(
            out.contains(&"  translation: (1, 2.5, 0)".to_string()),
            "{out:?}"
        );
        assert!(
            out.contains(&"  scale: { x: 1, y: 1 }".to_string()),
            "{out:?}"
        );
        assert!(out.contains(&"  name: \"a\"".to_string()));
        assert!(out.iter().any(|l| l.trim() == "b:"), "{out:?}");
        let mut capped = Vec::new();
        json_lines(&json!({"a": [[1], [2], [3], [4]]}), 0, &mut capped, 3);
        assert!(capped.last().unwrap().ends_with('…'));
    }

    #[test]
    fn stamps_are_seconds_into_the_run() {
        assert_eq!(stamp(12_345, 10_000), "  +2.345");
        assert_eq!(stamp(9_000, 10_000).trim(), "--");
        assert_eq!(stamp(5, 0).trim(), "--");
        assert_eq!(short_target("volley::logic::fire"), "logic::fire");
        assert_eq!(short_target("gobo"), "gobo");
        assert_eq!(entity_label(0x0000_0002_0000_0004), "4v2");
    }
}

/// What the scripted check (and tests) read and press on the pages.
pub mod support {
    use bevy::text::EditableText;

    use super::*;

    /// Types in the console's search field, as the keyboard would.
    pub fn set_search(world: &mut World, text: &str) -> bool {
        let field = world
            .query_filtered::<&bevy_prism::inspector::widgets::kit::SearchField, With<ConsoleSearch>>()
            .iter(world)
            .next()
            .map(|f| f.input);
        let Some(input) = field else { return false };
        if let Some(mut e) = world.get_mut::<EditableText>(input) {
            e.editor_mut().set_text(text);
            e.queue_edit(bevy::text::TextEdit::TextEnd(false));
            return true;
        }
        false
    }

    /// Presses a level chip, through the chip's own change event.
    pub fn click_level(world: &mut World, level: Level) -> bool {
        let chip = world
            .query::<(Entity, &LevelChip)>()
            .iter(world)
            .find(|(_, c)| c.0 == level)
            .map(|(e, _)| e);
        let Some(chip) = chip else { return false };
        world.trigger(ValueChange {
            source: chip,
            value: true,
            is_final: true,
        });
        true
    }

    /// How many console rows are on screen.
    pub fn console_rows(world: &mut World) -> usize {
        world.query::<&ConsoleRow>().iter(world).count()
    }

    /// How many rows of the Live tree are on screen.
    pub fn live_rows(world: &mut World) -> usize {
        world.query::<&LiveRow>().iter(world).count()
    }

    /// How many bars the profiler's sparkline has.
    pub fn profiler_bars(world: &mut World) -> usize {
        let bars: Vec<Entity> = world
            .query_filtered::<Entity, With<ProfilerBars>>()
            .iter(world)
            .collect();
        bars.iter()
            .map(|b| world.get::<Children>(*b).map_or(0, |c| c.len()))
            .sum()
    }

    /// Whether any text on screen contains `needle`.
    pub fn text_on_screen(world: &mut World, needle: &str) -> bool {
        world
            .query::<&Text>()
            .iter(world)
            .any(|t| t.0.contains(needle))
    }

    /// The command of the first clickable row that opens `rel`.
    pub fn link_to(world: &mut World, rel: &str) -> Option<StudioCommand> {
        world
            .query::<&crate::ui::Clickable>()
            .iter(world)
            .map(|c| c.command.clone())
            .find(|c| matches!(c, StudioCommand::OpenDocument { rel: r, .. } if r == rel))
    }
}
