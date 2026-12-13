//! Play in the window (session S7, PM1): the Play controls of the project bar, the Console page
//! (the game's output, filters and a profiler strip), the status item, and what makes the whole
//! editor a play-mode editor: the **binding** of the Hierarchy and Details to the running game
//! (`Studio::bound`, [`sync_bound`], [`LiveCmd`]). There is no Live page: the Hierarchy lists the
//! running world and Details shows the selected running entity, with live values and live edits.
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

use crate::commands::{StudioCommand, kbd};
use crate::model::Studio;
use crate::pages;
use crate::ui;

/// The most console rows built.
pub const ROWS: usize = 250;
/// The frames the sparkline draws.
const BARS: usize = 60;

/// What the console's toolbar does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleCmd {
    ToggleLevel(Level),
    ToggleGame,
    ToggleStudio,
    SetSearch(String),
    Clear,
    TogglePause,
}

/// Where the Hierarchy (and Details) read from while the game runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HierSource {
    /// The running world (the default while a game is linked).
    #[default]
    Running,
    /// The scene document: the escape hatch for authoring while playing.
    Document,
}

/// What the Hierarchy and Details do in play mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveCmd {
    /// Select a running entity (`None`: nothing).
    Select(Option<u64>),
    /// Fold or unfold a running entity's children.
    Toggle(u64),
    /// `Source ▾`.
    Source(HierSource),
    /// Show or hide the engine's and the plugins' own entities (the screenshot in flight, GPU
    /// bookkeeping, BRP's systems): hidden by default.
    ToggleInternal,
    /// A control of Details wrote a field of a running entity: `comp` is the component's type
    /// path, `field` the BRP path (`.translation`), `value` what the field holds (`None`: that
    /// kind of control cannot write live), `leaf` the document form of the value (for Keep).
    SetField {
        entity: u64,
        comp: String,
        field: String,
        path: Vec<String>,
        value: Option<serde_json::Value>,
        ron: String,
    },
    /// Write one live edit's start value back.
    Revert(usize),
    /// Write every kept-able live edit into its scene and go on playing.
    KeepAll,
    /// Write every start value back.
    DiscardAll,
}

/// The document form of a live edit, for Keep: `((entity, component path, field), path, value)`.
pub(crate) type Leaf = ((u64, String, String), Vec<String>, prism_scene::Value);

/// A row of the running world's tree, in display order.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveEntry {
    pub id: u64,
    pub depth: usize,
    pub has_kids: bool,
    pub expanded: bool,
    pub name: String,
    /// Spawned by code: no document counterpart.
    pub runtime: bool,
    /// The scene entity it was made from.
    pub scene_id: Option<String>,
    /// Where it came from, short: the scene file (`arena`) and the entity's id in it, or `runtime`.
    pub origin: String,
    pub components: usize,
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The most rows of the running world the tree keeps (a snapshot asks for 3,000).
const LIVE_LIMIT: usize = 4000;
/// One counter per region: the region is built again when its counter moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PRevs {
    pub toolbar: u64,
    pub strip: u64,
    pub rows: u64,
}

/// How the Console and the Live page are arranged.
pub struct PlayView {
    pub filter: Filter,
    /// The rows stop following the game (the user is reading).
    pub paused: bool,
    pub revs: PRevs,
    /// Running entities whose children are hidden in the Hierarchy.
    pub collapsed: HashSet<u64>,
    /// `Source ▾`.
    pub source: HierSource,
    /// The running world as the Hierarchy lists it (rebuilt when the world or the folding moves).
    pub live_rows: Vec<LiveEntry>,
    /// Show the engine's and the plugins' own entities (off by default).
    pub show_internal: bool,
    /// How many entities of the world there are, and how many of them are internal.
    pub live_total: usize,
    pub live_internal: usize,
    /// What the Hierarchy and Details were last built for: `(bound, a game is linked)`.
    pub(crate) mode: (bool, bool),
    seen_world: u64,
    seen_live: u64,
    /// The scene selection the running selection was last mapped from.
    mapped_from: Option<Option<String>>,
    /// The document form of each live edit, for Keep: `((entity, component path, field), path, value)`.
    pub(crate) leaves: Vec<Leaf>,
    /// Restart (not Stop) was asked, and the sheet is open.
    pub(crate) then_restart: bool,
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
            },
            collapsed: HashSet::new(),
            source: HierSource::Running,
            live_rows: Vec::new(),
            show_internal: false,
            live_total: 0,
            live_internal: 0,
            mode: (false, false),
            seen_world: 0,
            seen_live: 0,
            mapped_from: None,
            leaves: Vec::new(),
            then_restart: false,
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

    /// A game is linked: the editor is in play mode.
    pub fn linked(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| matches!(s.play().state(), PlayState::Running { linked: true }))
    }

    /// The Hierarchy and Details read the running game (a game is linked and `Source` says so).
    pub fn bound(&self) -> bool {
        self.linked() && self.play_view.source == HierSource::Running
    }

    /// Whether a live edit can be written into the scene document now: it came from a scene
    /// entity of the scene that is open, and the component is in the file.
    pub fn keepable(&self, e: &prism_studio_core::play::LiveEdit) -> bool {
        self.keep_target(e).is_some()
    }

    /// `(entity id, the component's key in the file)` of a keepable edit.
    fn keep_target(&self, e: &prism_studio_core::play::LiveEdit) -> Option<(String, String)> {
        let o = e.origin.as_ref()?;
        let current = self.scene.current.as_deref()?;
        if let Some(scene) = &o.scene
            && !current.ends_with(scene.as_str())
            && !scene.ends_with(current)
        {
            return None;
        }
        let entity = self.scene.scene.as_ref()?.get(&o.id)?;
        let key = entity
            .components
            .iter()
            .find(|c| prism_scene::sdm::same_type(&c.ty, &e.component))?
            .ty
            .clone();
        Some((o.id.clone(), key))
    }

    /// Details and the Hierarchy are built again.
    pub(crate) fn live_dirty(&mut self) {
        self.scene.revs.details += 1;
        self.scene.revs.rows += 1;
        self.scene.revs.header += 1;
    }

    /// Selection, folding, `Source`, live edits.
    pub fn run_live(&mut self, c: LiveCmd, fx: &mut Vec<crate::commands::Effect>) {
        use crate::commands::{StudioCommand as Cmd, toast_err};
        use crate::scene_model::SceneCmd;
        match c {
            LiveCmd::Select(id) => {
                let row = id.and_then(|id| {
                    self.session
                        .as_ref()?
                        .play()
                        .snapshot()?
                        .rows
                        .iter()
                        .find(|r| r.id == id)
                        .cloned()
                });
                if let Some(s) = &mut self.session {
                    s.play_mut().select_entity(id);
                }
                // one selection: a running scene entity selects its document counterpart too (the
                // Edit World outlines it), a runtime one maps to nothing
                let target = row.and_then(|r| r.origin).map(|o| o.id);
                match target {
                    Some(id) => self.run(
                        Cmd::Scene(SceneCmd::Select {
                            id,
                            extend: false,
                            range: false,
                        }),
                        fx,
                    ),
                    None => self.run(Cmd::Scene(SceneCmd::Deselect), fx),
                }
                // what the document selection is now (an origin the open scene lacks selects
                // nothing): the viewport mapping must not undo the click
                self.play_view.mapped_from = Some(self.scene.primary().map(str::to_string));
                self.scene.revs.details += 1;
                self.scene.revs.rows += 1;
            }
            LiveCmd::Toggle(id) => {
                if !self.play_view.collapsed.remove(&id) {
                    self.play_view.collapsed.insert(id);
                }
                self.play_view.seen_world = 0;
            }
            LiveCmd::ToggleInternal => {
                self.play_view.show_internal = !self.play_view.show_internal;
                self.play_view.seen_world = 0;
                self.scene.revs.header += 1;
            }
            LiveCmd::Source(s) => {
                self.play_view.source = s;
                self.play_view.mapped_from = None;
                self.revs.bar += 1;
                self.live_dirty();
            }
            LiveCmd::SetField {
                entity,
                comp,
                field,
                path,
                value,
                ron,
            } => {
                let Some(value) = value else {
                    fx.push(toast_err(
                        "Not editable live yet",
                        "This kind of field (a variant, an option, a colour, an asset path) \
                         cannot be written into the running game; edit the scene instead."
                            .to_string(),
                    ));
                    self.scene.revs.details += 1;
                    return;
                };
                let short = comp.rsplit("::").next().unwrap_or(&comp).to_string();
                let ok = self
                    .session
                    .as_mut()
                    .is_some_and(|s| s.play_mut().live_edit(entity, &short, &comp, &field, value));
                if !ok {
                    fx.push(toast_err("No game to edit", "The game is not linked."));
                    return;
                }
                if let Ok(v) = prism_scene::Value::parse(&ron) {
                    let key = (entity, comp, field);
                    match self.play_view.leaves.iter_mut().find(|l| l.0 == key) {
                        Some(l) => l.2 = v,
                        None => self.play_view.leaves.push((key, path, v)),
                    }
                }
                // Details is built again when the control is let go (`sync_bound`)
                self.revs.bar += 1;
            }
            LiveCmd::Revert(i) => {
                if let Some(s) = &mut self.session {
                    s.play_mut().revert_live(i);
                }
                self.revs.bar += 1;
                self.scene.revs.details += 1;
            }
            LiveCmd::KeepAll => {
                self.keep_live(fx);
                self.revs.bar += 1;
                self.scene.revs.details += 1;
            }
            LiveCmd::DiscardAll => {
                let n = self
                    .session
                    .as_ref()
                    .map_or(0, |s| s.play().live_changes().len());
                if let Some(s) = &mut self.session {
                    s.play_mut().discard_live();
                }
                self.play_view.leaves.clear();
                if n > 0 {
                    fx.push(crate::commands::Effect::Toast(ShowToast::info(
                        "Live edits discarded",
                        format!("{n} live edit{} written back to the game", plural(n)),
                    )));
                }
                self.revs.bar += 1;
                self.scene.revs.details += 1;
            }
        }
    }

    /// Writes every keepable live edit into its scene (one `SetField` each, through the same
    /// command a control of the document uses), then forgets the change set. The game goes on.
    pub fn keep_live(&mut self, fx: &mut Vec<crate::commands::Effect>) -> usize {
        use crate::commands::StudioCommand as Cmd;
        use crate::scene_model::SceneCmd;
        let Some(s) = &self.session else { return 0 };
        let edits: Vec<_> = s.play().live_changes().to_vec();
        let mut kept = 0;
        let mut lost = 0;
        for e in &edits {
            let leaf = self
                .play_view
                .leaves
                .iter()
                .find(|l| l.0 == (e.entity, e.comp_path.clone(), e.field.clone()))
                .cloned();
            match (self.keep_target(e), leaf) {
                (Some((id, ty)), Some((_, path, value))) => {
                    self.run(
                        Cmd::Scene(SceneCmd::SetField {
                            id,
                            ty,
                            path,
                            value,
                            gesture: None,
                        }),
                        fx,
                    );
                    kept += 1;
                }
                _ => lost += 1,
            }
        }
        if let Some(s) = &mut self.session {
            s.play_mut().forget_live();
        }
        self.play_view.leaves.clear();
        if kept + lost > 0 {
            fx.push(crate::commands::Effect::Toast(ShowToast::info(
                if kept > 0 {
                    "Live edits kept"
                } else {
                    "Live edits discarded"
                },
                format!(
                    "{kept} written into the scene{}",
                    if lost > 0 {
                        format!(
                            ", {lost} could not be kept (spawned by code, or not in the open scene)"
                        )
                    } else {
                        String::new()
                    }
                ),
            )));
        }
        kept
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
        for n in &ch.notes {
            let name = n.rel.rsplit('/').next().unwrap_or(&n.rel);
            match &n.outcome {
                ReloadOutcome::Reloaded { ms } => {
                    self.debug
                        .note_reload(&n.rel, true, n.report.as_ref(), Some(*ms))
                }
                ReloadOutcome::Rejected(why) => {
                    let r = n.report.clone().unwrap_or_else(|| {
                        prism_studio_core::reload::ReloadReport {
                            rejected: Some(why.clone()),
                            ..Default::default()
                        }
                    });
                    self.debug.note_reload(&n.rel, false, Some(&r), None)
                }
                _ => {}
            }
            fx.push(match &n.outcome {
                ReloadOutcome::Reloaded { ms } => Effect::Toast(ShowToast::success(
                    "Hot reload",
                    match &n.report {
                        Some(r) => {
                            format!("{name} reloaded in the game ({ms} ms) · {}", r.summary())
                        }
                        None => format!("{name} reloaded in the game ({ms} ms)"),
                    },
                )),
                ReloadOutcome::Rejected(why) => Effect::Toast(ShowToast::error(
                    "The game rejected the change",
                    format!("{name}: {why} · the old code keeps running"),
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
    let mut text = crate::topbar::chip_view(s).text;
    if matches!(state, PlayState::Running { linked: true }) {
        // the editor is in play mode: its left status cell says so
        text = format!("\u{25cf} PLAY \u{b7} {text}");
        let n = s.play().live_changes().len();
        if n > 0 {
            text.push_str(&format!(" \u{b7} {n} live edit{}", plural(n)));
        }
    }
    let mut item = StatusItem::new("studio.play", text)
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
}

#[derive(Component)]
struct PBuilt(u64);

#[derive(Component)]
struct ConsoleSearch;

/// A row of the console.
#[derive(Component)]
struct ConsoleRow;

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

/// Binds the Hierarchy and Details to the running game while one is linked, and back to the
/// documents when it ends. Runs every frame; does nothing while nothing moved.
///
/// * the **mode** (`bound`, `linked`) changing rebuilds the Hierarchy header, rows and Details;
///   Play's selection is the scene's primary (mapped to its running counterpart) on the way in,
///   and dropped on the way out, where the scene selection stays as it was kept in step;
/// * the game is **asked** for its world only while the Hierarchy is on screen and bound, for the
///   selected entity's values only while Details is, and only for the sections that are open;
/// * the tree is rebuilt when the world or the folding moved; Details when the values moved, but
///   not while a control of it is being used (the control would be rebuilt under the pointer).
pub fn sync_bound(world: &mut World) {
    let (bound, linked) = {
        let s = world.resource::<Studio>();
        (s.bound(), s.linked())
    };
    let hier_shown = world
        .get_resource::<crate::dock::DockState>()
        .is_some_and(|d| d.shown(pages::HIERARCHY.id()));
    let details_shown = world
        .query::<&HostPageBody>()
        .iter(world)
        .any(|p| p.0 == pages::DETAILS);
    let busy = control_in_use(world);
    let mut studio = world.resource_mut::<Studio>();
    let studio = studio.bypass_change_detection();
    let mut dirty = false;
    if studio.play_view.mode != (bound, linked) {
        let was_bound = studio.play_view.mode.0;
        studio.play_view.mode = (bound, linked);
        studio.play_view.seen_world = 0;
        studio.play_view.live_rows.clear();
        studio.play_view.mapped_from = None;
        if !linked && was_bound {
            // the game ended: the running selection goes, the scene selection stays
            if let Some(s) = &mut studio.session {
                s.play_mut().select_entity(None);
                s.play_mut().set_live_wanted(false);
                s.play_mut().set_details_wanted(false);
            }
        }
        studio.live_dirty();
        dirty = true;
    }
    if bound {
        let primary = studio.scene.primary().map(str::to_string);
        // on Play, and when the document selection moves (a click in the viewport): the running
        // counterpart of the selected scene entity is selected
        let wants_map = studio.play_view.mapped_from.as_ref() != Some(&primary);
        let Some(s) = &mut studio.session else { return };
        let play = s.play_mut();
        play.set_live_wanted(hier_shown || wants_map);
        play.set_details_wanted(details_shown);
        if wants_map && let Some(snap) = play.snapshot() {
            let hit = primary.as_ref().and_then(|p| {
                snap.rows
                    .iter()
                    .find(|r| r.origin.as_ref().is_some_and(|o| &o.id == p))
                    .map(|r| r.id)
            });
            if let Some(id) = hit {
                play.select_entity(Some(id));
            } else if primary.is_none() {
                play.select_entity(None);
            }
            studio.play_view.mapped_from = Some(primary);
            studio.scene.revs.details += 1;
            studio.scene.revs.rows += 1;
            dirty = true;
        }
        let Some(s) = &mut studio.session else { return };
        let play = s.play_mut();
        // the sections that are open: the game sends values for those only
        let selected = play.selected_entity();
        let open: Option<Vec<String>> = selected.and_then(|id| {
            let e = play.entity().filter(|e| e.id == id)?;
            Some(
                e.components
                    .iter()
                    .filter(|c| {
                        !studio.scene.closed_sections.contains(&format!(
                            "{}/{}",
                            crate::live_value::live_id(id),
                            c.path
                        ))
                    })
                    .map(|c| c.name.clone())
                    .collect(),
            )
        });
        play.set_open_components(open);
        let (world_rev, live_rev) = (play.world_revision(), play.live_revision());
        if world_rev != studio.play_view.seen_world {
            studio.play_view.seen_world = world_rev;
            let show_internal = studio.play_view.show_internal;
            let (rows, total, internal) = studio
                .session
                .as_ref()
                .and_then(|s| s.play().snapshot())
                .map(|snap| {
                    let kept: Vec<prism_slp::EntityRow> = snap
                        .rows
                        .iter()
                        .filter(|r| show_internal || !is_internal(r))
                        .cloned()
                        .collect();
                    let internal =
                        snap.rows.len() - snap.rows.iter().filter(|r| !is_internal(r)).count();
                    let rows: Vec<LiveEntry> =
                        tree_order(&kept, &studio.play_view.collapsed, LIVE_LIMIT)
                            .into_iter()
                            .map(|(i, depth, has_kids)| {
                                let r = &kept[i];
                                LiveEntry {
                                    id: r.id,
                                    depth,
                                    has_kids,
                                    expanded: !studio.play_view.collapsed.contains(&r.id),
                                    name: display_name(r),
                                    runtime: r.origin.is_none(),
                                    scene_id: r.origin.as_ref().map(|o| o.id.clone()),
                                    origin: origin_label(r),
                                    components: r.components.len(),
                                }
                            })
                            .collect();
                    (rows, kept.len(), internal)
                })
                .unwrap_or_default();
            if (studio.play_view.live_total, studio.play_view.live_internal) != (total, internal) {
                // the header says how many there are
                studio.scene.revs.header += 1;
            }
            studio.play_view.live_total = total;
            studio.play_view.live_internal = internal;
            studio.play_view.live_rows = rows;
            studio.scene.revs.rows += 1;
            dirty = true;
        }
        if live_rev != studio.play_view.seen_live && !busy {
            studio.play_view.seen_live = live_rev;
            studio.scene.revs.details += 1;
            dirty = true;
        }
    } else if let Some(s) = &studio.session {
        s.play().set_live_wanted(false);
        s.play().set_details_wanted(false);
    }
    if dirty {
        world.resource_mut::<Studio>().set_changed();
    }
}

/// A control of Details is being used (a drag, a focused field): it must not be rebuilt.
fn control_in_use(world: &mut World) -> bool {
    if world
        .get_resource::<ButtonInput<MouseButton>>()
        .is_some_and(|m| m.pressed(MouseButton::Left))
    {
        return true;
    }
    let Some(focus) = world
        .get_resource::<bevy::input_focus::InputFocus>()
        .and_then(|f| f.get())
    else {
        return false;
    };
    let mut at = Some(focus);
    for _ in 0..12 {
        let Some(e) = at else { return false };
        if world.get::<crate::details_ui::SceneField>(e).is_some() {
            return true;
        }
        at = world.get::<ChildOf>(e).map(ChildOf::parent);
    }
    false
}

/// Builds the regions whose counter moved.
pub fn sync(world: &mut World) {
    let revs = world.resource::<Studio>().play_view.revs;
    let at = |r: PRegion| match r {
        PRegion::Toolbar => revs.toolbar,
        PRegion::Strip => revs.strip,
        PRegion::Rows => revs.rows,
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
/// Components that only the engine, its renderer and the plugins put on entities of their own: an
/// entity that has one is the machinery's, not the game's (a screenshot in flight, a GPU
/// resource, a monitor, a pointer, BRP's registered systems).
const INTERNAL_COMPONENTS: &[&str] = &[
    "Screenshot",
    "Capturing",
    "Captured",
    "Monitor",
    "PointerId",
    "Window",
    "PrimaryWindow",
    "SystemIdMarker",
    "GpuLabel",
    "GpuConsumer",
    "MaterialConsumer",
    "BatchMirror",
    "GpuInstances",
    "ParticleDraw",
    "InstancedMaterial",
    "Observer",
    "ObserverState",
    "IsResource",
    "Resource",
];

/// Names the plugins give the entities they own.
const INTERNAL_PREFIXES: &[&str] = &["material:", "prism_particles:"];

/// Whether `row` is the machinery's and not the game's.
pub fn is_internal(row: &prism_slp::EntityRow) -> bool {
    row.origin.is_none()
        && (row.components.iter().any(|c| {
            INTERNAL_COMPONENTS.contains(&c.as_str()) || c.starts_with("RegisteredSystem")
        }) || row
            .name
            .as_deref()
            .is_some_and(|n| INTERNAL_PREFIXES.iter().any(|p| n.starts_with(p))))
}

/// Components that say nothing about what an unnamed entity is.
const BOOKKEEPING: &[&str] = &[
    "GlobalTransform",
    "Transform",
    "TransformTreeChanged",
    "Visibility",
    "InheritedVisibility",
    "ViewVisibility",
    "VisibilityClass",
    "PreviousGlobalTransform",
    "Aabb",
    "ChildOf",
    "Children",
    "Name",
    "SceneEntityId",
    "SceneInstance",
    "ComputedNode",
    "ComputedStackIndex",
    "ComputedUiRenderTargetInfo",
    "ComputedUiTargetCamera",
    "ComputedTextBlock",
    "UiGlobalTransform",
    "UiTransform",
    "ContentSize",
    "BackgroundColor",
    "BorderColor",
    "FocusPolicy",
    "ScrollPosition",
    "ZIndex",
    "EmSize",
    "TextNodeFlags",
    "LetterSpacing",
    "LineHeight",
    "FontHinting",
    "TextLayout",
    "TextLayoutInfo",
    "TextFont",
    "TextColor",
    "Node",
];

/// What the Hierarchy calls an entity: its `Name`, else the last component that says something
/// (a game's marker comes after the engine's, `BannerText`), else its id.
pub fn display_name(row: &prism_slp::EntityRow) -> String {
    if let Some(n) = row.name.as_deref().filter(|n| !n.is_empty()) {
        return n.to_string();
    }
    row.components
        .iter()
        .rev()
        .find(|c| {
            !BOOKKEEPING.contains(&c.as_str())
                && !c.starts_with("Inherited<")
                && !c.starts_with("Propagate<")
                && !c.starts_with("SyncToSubWorld")
        })
        .cloned()
        .unwrap_or_else(|| format!("Entity {}", entity_label(row.id)))
}

/// Where a component sits in Details of a running entity: its Transform and Name first, the
/// game's own components next, the engine's bookkeeping (GlobalTransform, ChildOf, visibility
/// caches…) last.
pub fn detail_rank(name: &str) -> u8 {
    match name {
        "Transform" => 0,
        "Name" => 1,
        n if BOOKKEEPING.contains(&n)
            || n.starts_with("Inherited<")
            || n.starts_with("Propagate<")
            || n.starts_with("SyncToSubWorld") =>
        {
            3
        }
        _ => 2,
    }
}

/// Where an entity came from, short: `enemy_0_0 · arena` for a scene entity, `runtime` otherwise.
pub fn origin_label(row: &prism_slp::EntityRow) -> String {
    match &row.origin {
        Some(o) => {
            let file = o.scene.as_deref().map(|s| {
                let name = s.rsplit('/').next().unwrap_or(s);
                name.strip_suffix(".scene.ron")
                    .or_else(|| name.strip_suffix(".ron"))
                    .unwrap_or(name)
                    .to_string()
            });
            match file {
                Some(f) => format!("{} \u{b7} {f}", o.id),
                None => o.id.clone(),
            }
        }
        None => "runtime".to_string(),
    }
}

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

/// Used by the page registration: is `p` one of the pages that build their own regions.
pub fn own_regions(p: Panel) -> bool {
    p == pages::CONSOLE
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_slp::EntityRow;

    fn row(id: u64, parent: Option<u64>) -> EntityRow {
        EntityRow {
            id,
            name: None,
            parent,
            components: vec![],
            origin: None,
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
