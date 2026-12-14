//! The Profiler tab (session I8): every performance reading in one place, and each one opt-in.
//!
//! The Console used to carry a strip with the fps and a bar graph; that moved here. What is new is
//! the list of **analyses** (`prism_slp::profile::Analysis`): a toggle for each, the cost each one
//! measured on itself, and a table or a graph for what it found. *Off means off*: while the tab is
//! not on screen, or the profiler is not switched to a source, the collector is told to stop (the
//! game over the link, the Studio itself through [`prism_profiler`]) and removes its marks from the
//! schedule, so nothing runs.
//!
//! Two sources: the **Game** (the link's `prism.profile.*` methods; the Studio only keeps what the
//! link thread reports) and the **Studio** (the same collector, in this app, read in this system).
//! A *ring* of the last 600 frames is kept on the Studio's side; *Pause* freezes what is shown,
//! *Pin* keeps the ring as it is so a later one can be compared with it, *Capture* asks for one
//! frame's flame graph.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_chip_button};
use prism_profiler::Profiler;
use prism_slp::profile::{Analysis, Detail, FrameRec, ProfileConfig, Timing};
use prism_studio_core::play::PROFILE_FRAMES;

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// How often the readings are refreshed on screen (and the Studio's own collector is read).
const REFRESH: Duration = Duration::from_millis(250);
/// The most bars the frame graph draws.
const BARS: usize = 150;
/// The graph's height, px.
const GRAPH_H: f32 = 52.0;
/// Rows a table shows.
const TOP: usize = 14;

/// What the Profiler's toolbar does.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfilerCmd {
    /// `true`: measure the game; `false`: measure the Studio.
    SetSource(bool),
    /// One analysis on or off.
    Toggle(Analysis),
    /// Freeze what is shown (the collection goes on), or let it move again.
    Pause,
    /// Ask for one frame's flame graph.
    Capture,
    /// Keep the ring as it is now, to compare a later one with it; again to drop it.
    Pin,
    /// Empty the ring.
    Clear,
}

/// A frozen reading.
#[derive(Clone, Default)]
struct Shown {
    /// The source can be read at all.
    available: bool,
    /// What to say when there is nothing to read.
    note: Option<String>,
    fps: f32,
    mean: f32,
    p95: f32,
    max: f32,
    entities: Option<u64>,
    frames: Vec<f32>,
    detail: Detail,
    cfg: ProfileConfig,
}

/// A ring kept to compare with.
#[derive(Clone)]
struct Pinned {
    frames: Vec<f32>,
    mean: f32,
    p95: f32,
}

/// The tab's state (in `Studio.profiler`).
pub struct ProfilerView {
    /// `true`: the Game. The first look is the game: that is what plays.
    pub game: bool,
    game_cfg: ProfileConfig,
    studio_cfg: ProfileConfig,
    /// The Studio's own collector was last set to this.
    studio_applied: Option<ProfileConfig>,
    studio_cursor: u64,
    studio_frames: VecDeque<FrameRec>,
    studio_detail: Detail,
    /// The game's revision last read.
    game_rev: u64,
    pub paused: bool,
    frozen: Option<Shown>,
    pinned: Option<Pinned>,
    pin_request: bool,
    last_refresh: Option<Instant>,
    /// Grows when a reading moved.
    data_rev: u64,
    /// Grows when the toolbar changed.
    controls_rev: u64,
    capture_next: bool,
    /// The tab was on screen last frame.
    pub shown: bool,
    /// Whether the Studio can read the game (it plays and links).
    game_ready: bool,
}

impl Default for ProfilerView {
    fn default() -> Self {
        Self {
            game: true,
            game_cfg: ProfileConfig::default(),
            studio_cfg: ProfileConfig::default(),
            studio_applied: None,
            studio_cursor: 0,
            studio_frames: VecDeque::new(),
            studio_detail: Detail::default(),
            game_rev: 0,
            paused: false,
            frozen: None,
            pinned: None,
            pin_request: false,
            last_refresh: None,
            data_rev: 1,
            controls_rev: 1,
            capture_next: false,
            shown: false,
            game_ready: false,
        }
    }
}

impl ProfilerView {
    /// The analyses' configuration for the source shown.
    pub fn cfg(&self) -> &ProfileConfig {
        if self.game {
            &self.game_cfg
        } else {
            &self.studio_cfg
        }
    }

    fn cfg_mut(&mut self) -> &mut ProfileConfig {
        if self.game {
            &mut self.game_cfg
        } else {
            &mut self.studio_cfg
        }
    }
}

impl Studio {
    /// The Profiler's commands.
    pub fn run_profiler(&mut self, c: &ProfilerCmd) {
        let v = &mut self.profiler;
        match c {
            ProfilerCmd::SetSource(game) => {
                if v.game != *game {
                    v.game = *game;
                    v.frozen = None;
                    v.paused = false;
                    v.game_rev = 0;
                }
            }
            ProfilerCmd::Toggle(a) => {
                let on = v.cfg().wants(*a);
                v.cfg_mut().set(*a, !on);
            }
            ProfilerCmd::Pause => {
                v.paused = !v.paused;
                if !v.paused {
                    v.frozen = None;
                }
            }
            ProfilerCmd::Capture => v.capture_next = true,
            // taken in `sync`, from what is shown (it has the world)
            ProfilerCmd::Pin => v.pin_request = true,
            ProfilerCmd::Clear => {
                v.studio_frames.clear();
                v.studio_cursor = 0;
                v.frozen = None;
                v.pinned = None;
                if let Some(s) = &mut self.session {
                    s.play_mut().clear_profile_frames();
                }
            }
        }
        let v = &mut self.profiler;
        v.controls_rev += 1;
        v.data_rev += 1;
    }
}

// ---- the page --------------------------------------------------------------------------------

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Region {
    Head,
    Controls,
    Data,
}

#[derive(Component)]
struct RegionRev(u64);

#[derive(Component)]
struct AnalysisChip(Analysis);

#[derive(Component)]
struct SourceChip(bool);

/// A row of a table (the checks count them).
#[derive(Component)]
struct ProfRow(String);

pub fn plugin(app: &mut App) {
    app.add_plugins(prism_profiler::ProfilerPlugin)
        .add_observer(on_chip);
}

fn on_chip(
    ev: On<ValueChange<bool>>,
    analyses: Query<&AnalysisChip>,
    sources: Query<&SourceChip>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(a) = analyses.get(ev.source) {
        out.write(StudioCommand::Profiler(ProfilerCmd::Toggle(a.0)));
    } else if let Ok(s) = sources.get(ev.source) {
        out.write(StudioCommand::Profiler(ProfilerCmd::SetSource(s.0)));
    }
}

/// The Profiler page.
pub fn build_page(world: &mut World, body: Entity) {
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.profiler.root"),
            ChildOf(body),
        ))
        .id();
    let rev = {
        let s = world.resource::<Studio>();
        (s.profiler.controls_rev, s.profiler.data_rev)
    };
    region(
        world,
        root,
        Region::Head,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
            column_gap: Val::Px(12.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        rev.1,
    );
    region(
        world,
        root,
        Region::Controls,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(4.0),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        rev.0,
    );
    let scroll = ui::build(world, |c, _| ui::scroll_area(c, root));
    region(
        world,
        scroll,
        Region::Data,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(10.0),
            padding: UiRect::axes(Val::Px(2.0), Val::Px(6.0)),
            ..default()
        },
        rev.1,
    );
}

fn region(world: &mut World, parent: Entity, which: Region, node: Node, rev: u64) {
    let e = world
        .spawn((node, which, RegionRev(rev), ChildOf(parent)))
        .id();
    fill(world, e, which);
}

fn fill(world: &mut World, holder: Entity, which: Region) {
    let shown = current(world);
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| match which {
            Region::Head => build_head(c, theme, holder, &shown),
            Region::Controls => build_controls(c, theme, holder, &studio, &shown),
            Region::Data => build_data(c, theme, holder, &studio.profiler, &shown),
        });
    });
}

/// Rebuilds a region when its revision moved. Runs every frame; does nothing while nothing moved.
fn refresh_regions(world: &mut World) {
    let (controls, data) = {
        let s = world.resource::<Studio>();
        (s.profiler.controls_rev, s.profiler.data_rev)
    };
    let stale: Vec<(Entity, Region)> = world
        .query::<(Entity, &Region, &RegionRev)>()
        .iter(world)
        .filter(|(_, r, b)| {
            b.0 != match r {
                Region::Controls => controls,
                _ => data,
            }
        })
        .map(|(e, r, _)| (e, *r))
        .collect();
    for (e, r) in stale {
        let rev = if r == Region::Controls {
            controls
        } else {
            data
        };
        let kids: Vec<Entity> = world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        world.entity_mut(e).insert(RegionRev(rev));
        fill(world, e, r);
    }
}

// ---- the readings ----------------------------------------------------------------------------

fn stats(frames: &[f32]) -> (f32, f32, f32) {
    if frames.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let tail = &frames[frames.len().saturating_sub(120)..];
    let mean = tail.iter().sum::<f32>() / tail.len() as f32;
    let mut s = tail.to_vec();
    s.sort_by(f32::total_cmp);
    let p95 = s[((s.len() as f32 * 0.95) as usize).min(s.len() - 1)];
    (mean, p95, *s.last().unwrap_or(&0.0))
}

/// What is shown now: the frozen reading while paused, else the live source's.
fn current(world: &World) -> Shown {
    let studio = world.resource::<Studio>();
    let v = &studio.profiler;
    if v.paused
        && let Some(f) = &v.frozen
    {
        return f.clone();
    }
    reading(world)
}

fn reading(world: &World) -> Shown {
    let studio = world.resource::<Studio>();
    let v = &studio.profiler;
    let cfg = v.cfg().clone();
    if !v.game {
        let frames: Vec<f32> = v.studio_frames.iter().map(|f| f.ms).collect();
        let (mean, p95, max) = stats(&frames);
        let mut detail = v.studio_detail.clone();
        detail.frames = v.studio_frames.iter().cloned().collect();
        return Shown {
            available: true,
            note: None,
            fps: if mean > 0.0 { 1000.0 / mean } else { 0.0 },
            mean,
            p95,
            max,
            entities: Some(world.entities().count_spawned() as u64),
            frames,
            detail,
            cfg: if v.studio_detail.config.active {
                v.studio_detail.config.clone()
            } else {
                cfg
            },
        };
    }
    let Some(s) = studio.session() else {
        return Shown {
            note: Some("No project.".into()),
            cfg,
            ..default()
        };
    };
    let play = s.play();
    let Some(p) = play.profile().filter(|_| play.state().has_process()) else {
        use prism_studio_core::play::PlayState;
        let text = match play.state() {
            PlayState::Running { linked: false } => {
                "No profiler: the game was built without the Studio link."
            }
            PlayState::Building | PlayState::Starting => "Waiting for the game…",
            _ => "The game's profiler shows here while it plays.",
        };
        return Shown {
            note: Some(text.into()),
            cfg,
            ..default()
        };
    };
    let mut frames: Vec<f32> = play.profile_frames().iter().map(|f| f.ms).collect();
    let live_cfg = play.profile_detail().config.clone();
    let (mean, p95, max, fps) = if frames.len() >= 8 {
        let (m, p, x) = stats(&frames);
        (m, p, x, if m > 0.0 { 1000.0 / m } else { 0.0 })
    } else {
        // the profiler is off: the link's own sample and its history
        frames = play.history().iter().copied().collect();
        (p.mean_ms, p.p95_ms, p.max_ms, p.fps)
    };
    let mut detail = play.profile_detail().clone();
    detail.frames = play.profile_frames().iter().cloned().collect();
    Shown {
        available: true,
        note: None,
        fps,
        mean,
        p95,
        max,
        entities: Some(p.entities),
        frames,
        detail,
        cfg: if live_cfg.active { live_cfg } else { cfg },
    }
}

/// Runs every frame: tells the collectors what the tab wants, and reads them.
pub fn sync(world: &mut World) {
    let shown = world
        .get_resource::<crate::dock::DockState>()
        .is_some_and(|d| d.shown(pages::PROFILER.id()));
    let now = Instant::now();
    let due = {
        let v = &world.resource::<Studio>().profiler;
        v.last_refresh
            .is_none_or(|t| now.duration_since(t) >= REFRESH)
    };

    // 1. what each collector should be doing
    let (want_game, want_studio, game_cfg, studio_cfg) = {
        let v = &world.resource::<Studio>().profiler;
        (
            shown && v.game,
            shown && !v.game,
            v.game_cfg.clone(),
            v.studio_cfg.clone(),
        )
    };
    {
        let mut st = world.resource_mut::<Studio>();
        let st = st.bypass_change_detection();
        if let Some(s) = &mut st.session {
            let mut cfg = game_cfg;
            cfg.active = want_game;
            s.play_mut().set_profile_config(cfg);
        }
    }
    let mut cfg = studio_cfg;
    cfg.active = want_studio;
    let applied = world.resource::<Studio>().profiler.studio_applied.clone();
    if applied.as_ref() != Some(&cfg) {
        prism_profiler::apply(world, cfg.clone());
        let mut st = world.resource_mut::<Studio>();
        st.bypass_change_detection().profiler.studio_applied = Some(cfg);
    }

    let was_shown = world.resource::<Studio>().profiler.shown;
    if was_shown != shown {
        let mut st = world.resource_mut::<Studio>();
        let v = &mut st.bypass_change_detection().profiler;
        v.shown = shown;
        v.controls_rev += 1;
        v.data_rev += 1;
        if !shown {
            v.paused = false;
            v.frozen = None;
        }
    }
    if !shown {
        return;
    }

    // 2. read them
    let mut moved = false;
    if due {
        if want_studio {
            let (since, capture) = {
                let v = &world.resource::<Studio>().profiler;
                (v.studio_cursor, v.capture_next)
            };
            let d = prism_profiler::poll(world, since, capture);
            let mut st = world.resource_mut::<Studio>();
            let v = &mut st.bypass_change_detection().profiler;
            v.capture_next = false;
            v.studio_cursor = d.frame;
            let last = v.studio_frames.back().map_or(0, |f| f.frame);
            for f in d.frames.iter().filter(|f| f.frame > last) {
                if v.studio_frames.len() == PROFILE_FRAMES {
                    v.studio_frames.pop_front();
                }
                v.studio_frames.push_back(f.clone());
            }
            v.studio_detail = d;
            moved = true;
        } else {
            let mut st = world.resource_mut::<Studio>();
            let st = st.bypass_change_detection();
            let capture = std::mem::take(&mut st.profiler.capture_next);
            if capture && let Some(s) = &st.session {
                s.play().capture_frame();
            }
            let rev = st
                .session
                .as_ref()
                .map_or(0, |s| s.play().detail_revision());
            let ready = st
                .session
                .as_ref()
                .is_some_and(|s| s.play().state().has_process() && s.play().profile().is_some());
            let v = &mut st.profiler;
            // the link's samples move without a detail: a game that plays always refreshes
            moved = ready || rev != v.game_rev || ready != v.game_ready || v.last_refresh.is_none();
            v.game_rev = rev;
            v.game_ready = ready;
        }
        let mut st = world.resource_mut::<Studio>();
        st.bypass_change_detection().profiler.last_refresh = Some(now);
    }
    let pin = {
        let mut st = world.resource_mut::<Studio>();
        std::mem::take(&mut st.bypass_change_detection().profiler.pin_request)
    };
    if pin {
        let cur = reading(world);
        let mut st = world.resource_mut::<Studio>();
        let v = &mut st.bypass_change_detection().profiler;
        if v.pinned.is_some() {
            v.pinned = None;
        } else if !cur.frames.is_empty() {
            v.pinned = Some(Pinned {
                mean: cur.mean,
                p95: cur.p95,
                frames: cur.frames,
            });
        }
        v.controls_rev += 1;
        v.data_rev += 1;
    }
    let (paused, frozen) = {
        let v = &world.resource::<Studio>().profiler;
        (v.paused, v.frozen.is_some())
    };
    if paused && !frozen {
        let snap = reading(world);
        let mut st = world.resource_mut::<Studio>();
        st.bypass_change_detection().profiler.frozen = Some(snap);
    } else if moved && !paused {
        let mut st = world.resource_mut::<Studio>();
        st.bypass_change_detection().profiler.data_rev += 1;
    }
    refresh_regions(world);
}

// ---- drawing ---------------------------------------------------------------------------------

fn ms_color(ms: f32) -> bevy::feathers::theme::ThemeToken {
    if ms <= 16.8 {
        token::STATUS_SUCCESS
    } else if ms <= 33.4 {
        token::STATUS_WARNING
    } else {
        token::STATUS_ERROR
    }
}

fn build_head(c: &mut Commands, theme: &PrismTheme, parent: Entity, s: &Shown) {
    if !s.available {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            s.note.clone().unwrap_or_default(),
        );
        return;
    }
    ui::label(
        c,
        theme,
        parent,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        format!("{:.0} fps", s.fps),
    );
    ui::label(
        c,
        theme,
        parent,
        TextRole::MonoSmall,
        token::TEXT_SECONDARY,
        format!("{:.1} ms  p95 {:.1}  max {:.1}", s.mean, s.p95, s.max),
    );
    if let Some(n) = s.entities {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{n} entities"),
        );
    }
}

fn build_controls(c: &mut Commands, theme: &PrismTheme, parent: Entity, st: &Studio, s: &Shown) {
    let v = &st.profiler;
    for (game, label) in [(true, "Game"), (false, "Studio")] {
        let chip = spawn_chip_button(
            c,
            theme,
            parent,
            format!(
                "studio.profiler.source.{}",
                if game { "game" } else { "studio" }
            ),
            label,
            None,
            v.game == game,
        );
        c.entity(chip).insert(SourceChip(game));
    }
    ui::button(
        c,
        theme,
        parent,
        "studio.profiler.pause",
        if v.paused { "Resume" } else { "Pause" },
        Some(if v.paused { Icon::Play } else { Icon::Pause }),
        None,
        ButtonKind::Secondary,
        StudioCommand::Profiler(ProfilerCmd::Pause),
        s.available,
    );
    ui::button(
        c,
        theme,
        parent,
        "studio.profiler.capture",
        "Capture frame",
        Some(Icon::Eye),
        None,
        ButtonKind::Secondary,
        StudioCommand::Profiler(ProfilerCmd::Capture),
        s.available && v.cfg().wants(Analysis::Flame),
    );
    ui::button(
        c,
        theme,
        parent,
        "studio.profiler.pin",
        if v.pinned.is_some() {
            "Drop pin"
        } else {
            "Pin to compare"
        },
        Some(Icon::Pin),
        None,
        ButtonKind::Secondary,
        StudioCommand::Profiler(ProfilerCmd::Pin),
        s.available,
    );
    ui::button(
        c,
        theme,
        parent,
        "studio.profiler.clear",
        "Clear",
        Some(Icon::Trash),
        None,
        ButtonKind::Secondary,
        StudioCommand::Profiler(ProfilerCmd::Clear),
        s.available,
    );
    // a line break: the analyses are the next row of the wrapped toolbar
    c.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Px(0.0),
            ..default()
        },
        ChildOf(parent),
    ));
    for a in Analysis::ALL {
        let chip = spawn_chip_button(
            c,
            theme,
            parent,
            format!("studio.profiler.an.{}", a.key()),
            a.title(),
            None,
            v.cfg().wants(a),
        );
        c.entity(chip).insert(AnalysisChip(a));
    }
}

fn section(c: &mut Commands, theme: &PrismTheme, parent: Entity, a: Analysis, s: &Shown) -> Entity {
    let col = ui::vbox(c, parent, 3.0);
    c.entity(col)
        .insert(ui::tid(format!("studio.profiler.sec.{}", a.key())));
    let head = ui::hbox(c, col, 8.0);
    ui::label(
        c,
        theme,
        head,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        a.title(),
    );
    let cost = s
        .detail
        .overhead
        .iter()
        .find(|(k, _)| k == a.key() || (a == Analysis::Breakdown && k == "ring"))
        .map(|(_, ms)| *ms);
    let text = match cost {
        Some(ms) => format!("costs {ms:.3} ms/frame"),
        None => "cost not measured yet".to_string(),
    };
    let e = ui::label(
        c,
        theme,
        head,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        text,
    );
    c.entity(e)
        .insert(ui::tid(format!("studio.profiler.cost.{}", a.key())));
    if let Some((_, note)) = s.detail.notes.iter().find(|(k, _)| k == a.key()) {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            note.clone(),
        );
    }
    col
}

fn bar_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: String,
    name: &str,
    frac: f32,
    value: String,
) {
    let row = c
        .spawn((
            Node {
                height: Val::Px(18.0),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                ..default()
            },
            ProfRow(id.clone()),
            ui::tid(id),
            ChildOf(parent),
        ))
        .id();
    let name_box = c
        .spawn((
            Node {
                width: Val::Px(200.0),
                overflow: Overflow::clip(),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    ui::label(
        c,
        theme,
        name_box,
        TextRole::Small,
        token::TEXT_SECONDARY,
        name,
    );
    let track = c
        .spawn((
            Node {
                flex_grow: 1.0,
                height: Val::Px(6.0),
                min_width: Val::Px(0.0),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            ChildOf(row),
        ))
        .id();
    c.spawn((
        Node {
            width: Val::Percent((frac * 100.0).clamp(0.0, 100.0)),
            height: Val::Percent(100.0),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(theme.color(token::ACCENT_TOOLS)),
        inert(),
        ChildOf(track),
    ));
    ui::label(
        c,
        theme,
        row,
        TextRole::MonoSmall,
        token::TEXT_TERTIARY,
        value,
    );
}

fn timing_table(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    key: &str,
    rows: &[Timing],
    total: Option<f32>,
) {
    if rows.is_empty() {
        return;
    }
    let top = rows.iter().map(|t| t.ms).fold(0.0001_f32, f32::max);
    let total = total.unwrap_or(top);
    for (i, t) in rows.iter().take(TOP).enumerate() {
        bar_row(
            c,
            theme,
            parent,
            format!("studio.profiler.{key}.{i}"),
            &t.name,
            t.ms / total.max(0.0001),
            format!("{:.3} ms", t.ms),
        );
    }
}

fn graph(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: &str,
    frames: &[f32],
    faint: bool,
) {
    let group = frames.len().div_ceil(BARS).max(1);
    let bars: Vec<f32> = frames
        .chunks(group)
        .map(|g| g.iter().cloned().fold(0.0, f32::max))
        .collect();
    let top = bars.iter().cloned().fold(16.7_f32, f32::max) * 1.1;
    let holder = c
        .spawn((
            Node {
                height: Val::Px(GRAPH_H),
                column_gap: Val::Px(1.0),
                align_items: AlignItems::FlexEnd,
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid(id.to_string()),
            ChildOf(parent),
        ))
        .id();
    for ms in bars {
        let color = if faint {
            theme.color(token::TEXT_TERTIARY).with_alpha(0.5)
        } else {
            theme.color(ms_color(ms))
        };
        c.spawn((
            Node {
                width: Val::Px(3.0),
                height: Val::Px((ms / top * GRAPH_H).clamp(1.0, GRAPH_H)),
                ..default()
            },
            BackgroundColor(color),
            inert(),
            ChildOf(holder),
        ));
    }
}

fn flame(c: &mut Commands, theme: &PrismTheme, parent: Entity, d: &Detail) {
    let total = d
        .flame
        .iter()
        .map(|s| s.start_us + s.dur_us)
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let depth = d.flame.iter().map(|s| s.depth).max().unwrap_or(0) as f32 + 1.0;
    let holder = c
        .spawn((
            Node {
                height: Val::Px(depth * 17.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.profiler.flame"),
            ChildOf(parent),
        ))
        .id();
    for (i, sp) in d.flame.iter().enumerate() {
        let b = c
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(sp.start_us as f32 / total * 100.0),
                    width: Val::Percent((sp.dur_us as f32 / total * 100.0).max(0.2)),
                    top: Val::Px(sp.depth as f32 * 17.0),
                    height: Val::Px(16.0),
                    overflow: Overflow::clip(),
                    padding: UiRect::horizontal(Val::Px(3.0)),
                    align_items: AlignItems::Center,
                    border: UiRect::right(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(
                    theme
                        .color(token::ACCENT_TOOLS)
                        .with_alpha(0.9 - 0.2 * (sp.depth as f32).min(3.0)),
                ),
                BorderColor::all(theme.color(token::SURFACE_BASE)),
                ProfRow(format!("studio.profiler.flame.{i}")),
                ChildOf(holder),
            ))
            .id();
        ui::label(
            c,
            theme,
            b,
            TextRole::Caption,
            token::TEXT_PRIMARY,
            format!("{} {:.2} ms", sp.name, sp.dur_us as f32 / 1000.0),
        );
    }
}

fn build_data(c: &mut Commands, theme: &PrismTheme, parent: Entity, v: &ProfilerView, s: &Shown) {
    if !s.available {
        return;
    }
    // the frame graph
    let g = ui::vbox(c, parent, 4.0);
    let title = if s.cfg.active {
        format!("Frame time, last {} frames", s.frames.len())
    } else {
        "Frame time (the profiler is off: the game's own samples)".to_string()
    };
    ui::label(c, theme, g, TextRole::Caption, token::TEXT_TERTIARY, title);
    graph(c, theme, g, "studio.profiler.graph", &s.frames, false);
    if let Some(p) = &v.pinned {
        graph(c, theme, g, "studio.profiler.graph.pinned", &p.frames, true);
        ui::label(
            c,
            theme,
            g,
            TextRole::MonoSmall,
            token::TEXT_SECONDARY,
            format!(
                "pinned {:.2} ms (p95 {:.2})  →  now {:.2} ms (p95 {:.2}): {:+.2} ms",
                p.mean,
                p.p95,
                s.mean,
                s.p95,
                s.mean - p.mean
            ),
        );
    }
    let total_cost: f32 = s.detail.overhead.iter().map(|(_, m)| *m).sum();
    let e = ui::label(
        c,
        theme,
        g,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        if s.cfg.active {
            format!("The profiler itself costs {total_cost:.3} ms/frame")
        } else {
            "The profiler is off: nothing is being collected.".to_string()
        },
    );
    c.entity(e).insert(ui::tid("studio.profiler.total"));

    for a in Analysis::ALL {
        if !s.cfg.is_on(a) {
            continue;
        }
        let col = section(c, theme, parent, a, s);
        let d = &s.detail;
        match a {
            Analysis::Breakdown => {
                let total: f32 = d.breakdown.iter().map(|t| t.ms).sum();
                timing_table(c, theme, col, "breakdown", &d.breakdown, Some(total));
            }
            Analysis::Systems => timing_table(c, theme, col, "systems", &d.systems, None),
            Analysis::Sets => timing_table(c, theme, col, "sets", &d.sets, None),
            Analysis::Gpu => {
                if d.gpu.is_empty() {
                    ui::label(
                        c,
                        theme,
                        col,
                        TextRole::Caption,
                        token::TEXT_TERTIARY,
                        "No GPU timings: the app has no `RenderDiagnosticsPlugin`, or the GPU has no timestamp queries.",
                    );
                }
                timing_table(c, theme, col, "gpu", &d.gpu, None);
            }
            Analysis::Archetypes => {
                let top = d
                    .archetypes
                    .iter()
                    .map(|r| r.entities)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                for (i, r) in d.archetypes.iter().take(TOP).enumerate() {
                    bar_row(
                        c,
                        theme,
                        col,
                        format!("studio.profiler.archetypes.{i}"),
                        &ui::middle_cut(&r.label, 30),
                        r.entities as f32 / top as f32,
                        format!("{} × {} comp.", r.entities, r.components),
                    );
                }
            }
            Analysis::Memory => {
                if let Some(mb) = d.rss_mb {
                    ui::label(
                        c,
                        theme,
                        col,
                        TextRole::MonoSmall,
                        token::TEXT_SECONDARY,
                        format!("process memory {mb:.0} MB"),
                    );
                }
                let top = d.assets.iter().map(|r| r.count).max().unwrap_or(1).max(1);
                for (i, r) in d.assets.iter().take(TOP).enumerate() {
                    bar_row(
                        c,
                        theme,
                        col,
                        format!("studio.profiler.assets.{i}"),
                        &r.kind,
                        r.count as f32 / top as f32,
                        if r.bytes > 0 {
                            format!("{} · {:.1} MB", r.count, r.bytes as f32 / 1.0e6)
                        } else {
                            format!("{}", r.count)
                        },
                    );
                }
            }
            Analysis::Flame => {
                if d.flame.is_empty() {
                    ui::label(
                        c,
                        theme,
                        col,
                        TextRole::Caption,
                        token::TEXT_TERTIARY,
                        "Press Capture frame: one frame's schedules and sets are recorded.",
                    );
                } else {
                    ui::label(
                        c,
                        theme,
                        col,
                        TextRole::Caption,
                        token::TEXT_TERTIARY,
                        format!("frame {}", d.flame_frame),
                    );
                    flame(c, theme, col, d);
                }
            }
        }
    }
}

/// What the scripted checks read and press.
pub mod support {
    use super::*;

    /// The tab's analysis toggle, through the chip's own change event.
    pub fn press_analysis(world: &mut World, a: Analysis) -> bool {
        let chip = world
            .query::<(Entity, &AnalysisChip)>()
            .iter(world)
            .find(|(_, c)| c.0 == a)
            .map(|(e, _)| e);
        let Some(chip) = chip else { return false };
        world.trigger(ValueChange {
            source: chip,
            value: true,
            is_final: true,
        });
        true
    }

    /// The source chip (`true`: Game), through its change event.
    pub fn press_source(world: &mut World, game: bool) -> bool {
        let chip = world
            .query::<(Entity, &SourceChip)>()
            .iter(world)
            .find(|(_, c)| c.0 == game)
            .map(|(e, _)| e);
        let Some(chip) = chip else { return false };
        world.trigger(ValueChange {
            source: chip,
            value: true,
            is_final: true,
        });
        true
    }

    /// Whether the Studio's own collector has marks in the schedule, and how many.
    pub fn studio_marks(world: &World) -> usize {
        world
            .get_resource::<Profiler>()
            .map_or(0, Profiler::marks_installed)
    }

    /// Frames the Studio's own collector keeps.
    pub fn studio_ring(world: &World) -> usize {
        world
            .get_resource::<Profiler>()
            .map_or(0, |p| p.ring().len())
    }

    /// The configuration the Studio's own collector runs.
    pub fn studio_config(world: &World) -> Option<ProfileConfig> {
        world.get_resource::<Profiler>().map(|p| p.config().clone())
    }

    /// The configuration the game was last told (`None`: no game).
    pub fn game_config(world: &World) -> Option<ProfileConfig> {
        world
            .resource::<Studio>()
            .session()
            .map(|s| s.play().profile_config())
    }

    /// How many rows of a table (`breakdown`, `sets`, `archetypes`…) are on screen.
    pub fn rows(world: &mut World, key: &str) -> usize {
        let prefix = format!("studio.profiler.{key}.");
        world
            .query::<&ProfRow>()
            .iter(world)
            .filter(|r| r.0.starts_with(&prefix))
            .count()
    }
}
