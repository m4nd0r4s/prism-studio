//! The top bar (docs/studio-ux.md §4.1): the whole window wide, three groups. Left, the project
//! chip and the branch; in the middle, the Play group and the state chip (centred on the window,
//! not on the free space); right, the dock toggles, *Layout ▾* and the `⌘K` pill. The menus are
//! the platform's ([`crate::menu`]).
//!
//! The bar is built again when its **structure** changes (which buttons exist and which are
//! enabled: [`key`]); the chip's text and the tint of the bar follow the state in place
//! ([`sync`]), so a frame-rate update never rebuilds a button under the pointer.

use std::hash::{Hash, Hasher};

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, MenuChosen, MenuEntry, MenuItem, Tooltip};
use prism_studio_core::dock::Dock;
use prism_studio_core::play::PlayState;

use crate::commands::StudioCommand;
use crate::dock::{DockCmd, DockState, DockToggle, LayoutButton};
use crate::model::Studio;
use crate::ui;

/// The bar itself (tinted by the state of Play).
#[derive(Component)]
pub struct TopBarRoot;

/// The state chip itself (a click opens what explains it).
#[derive(Component)]
pub struct StateChip;

/// The text of the state chip.
#[derive(Component)]
pub struct StateChipText;

/// The glyph of the state chip.
#[derive(Component)]
pub struct StateChipIcon;

/// The project chip: opens *Switch project*.
#[derive(Component)]
pub struct ProjectButton;

/// The `▾` beside Play: *Play last good build*.
#[derive(Component)]
pub struct PlayMoreButton;

/// What the state chip shows.
pub struct ChipView {
    pub text: String,
    pub icon: Icon,
    pub tone: bevy::feathers::theme::ThemeToken,
    /// The line under the bar: green playing, amber paused, red failed or crashed.
    pub line: Option<LineTone>,
    /// What a click opens.
    pub opens: StudioCommand,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineTone {
    Play,
    Paused,
    Bad,
}

/// `4,812`.
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// What the chip says for the session's state (§4.1's table).
pub fn chip_view(s: &prism_studio_core::session::Session) -> ChipView {
    let play = s.play();
    let state = play.state();
    let building = s.build_running();
    let v = |text: String, icon, tone, line, opens| ChipView {
        text,
        icon,
        tone,
        line,
        opens,
    };
    match state {
        PlayState::Idle if building => v(
            format!("Building {}", s.build_state().progress.count()),
            Icon::Busy,
            token::ACCENT_TOOLS,
            None,
            StudioCommand::ShowBuild,
        ),
        PlayState::Idle => v(
            "Ready".into(),
            Icon::Play,
            token::TEXT_TERTIARY,
            None,
            StudioCommand::ShowConsole,
        ),
        PlayState::Stopped { .. } => v(
            "Stopped".into(),
            Icon::Play,
            token::TEXT_TERTIARY,
            None,
            StudioCommand::ShowConsole,
        ),
        PlayState::Building => v(
            format!("Building {}", s.build_state().progress.count()),
            Icon::Busy,
            token::ACCENT_TOOLS,
            None,
            StudioCommand::ShowBuild,
        ),
        PlayState::BuildFailed {
            cancelled: true, ..
        } => v(
            "Build cancelled".into(),
            Icon::Warning,
            token::TEXT_TERTIARY,
            None,
            StudioCommand::ShowBuild,
        ),
        PlayState::BuildFailed { errors, .. } => v(
            match errors {
                0 => "Build failed".into(),
                1 => "Build failed · 1 error".into(),
                n => format!("Build failed · {n} errors"),
            },
            Icon::Error,
            token::STATUS_ERROR,
            Some(LineTone::Bad),
            StudioCommand::ShowBuild,
        ),
        PlayState::Starting => v(
            "Starting…".into(),
            Icon::Busy,
            token::ACCENT_TOOLS,
            None,
            StudioCommand::ShowConsole,
        ),
        PlayState::Running { linked: true } if play.paused() => v(
            match play.profile() {
                Some(p) => format!("Paused · frame {}", thousands(p.frame)),
                None => "Paused".into(),
            },
            Icon::Pause,
            token::STATUS_WARNING,
            Some(LineTone::Paused),
            StudioCommand::ShowConsole,
        ),
        PlayState::Running { linked: true } => v(
            match play.profile() {
                Some(p) => format!("Running · {:.0} fps", p.fps),
                None => "Running".into(),
            },
            Icon::Success,
            token::STATUS_SUCCESS,
            Some(LineTone::Play),
            StudioCommand::ShowConsole,
        ),
        PlayState::Running { linked: false }
            if play.mode() == prism_studio_core::play::PlayMode::Standalone =>
        {
            v(
                "Standalone · release".into(),
                Icon::Success,
                token::STATUS_SUCCESS,
                Some(LineTone::Play),
                StudioCommand::ShowConsole,
            )
        }
        PlayState::Running { linked: false } => v(
            "Running · no link".into(),
            Icon::Warning,
            token::STATUS_WARNING,
            Some(LineTone::Play),
            StudioCommand::ShowConsole,
        ),
        PlayState::Stopping => v(
            "Stopping…".into(),
            Icon::Busy,
            token::ACCENT_TOOLS,
            None,
            StudioCommand::ShowConsole,
        ),
        PlayState::Crashed { summary, .. } => {
            let short: String = summary.chars().take(36).collect();
            v(
                format!("Crashed · {short}"),
                Icon::Error,
                token::STATUS_ERROR,
                Some(LineTone::Bad),
                StudioCommand::ShowConsole,
            )
        }
    }
}

/// What decides the buttons: a hash of it changes exactly when the bar must be built again.
pub fn key(world: &World) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let dock = world.resource::<DockState>();
    dock.rev.hash(&mut h);
    dock.squeeze_key().hash(&mut h);
    let studio = world.resource::<Studio>();
    match studio.session() {
        None => 0u8.hash(&mut h),
        Some(s) => {
            s.name().hash(&mut h);
            let play = s.play();
            std::mem::discriminant(play.state()).hash(&mut h);
            if let PlayState::Running { linked } = play.state() {
                linked.hash(&mut h);
            }
            play.paused().hash(&mut h);
            play.can_control().hash(&mut h);
            s.build_running().hash(&mut h);
            matches!(play.state(), PlayState::Crashed { .. }).hash(&mut h);
            s.last_good_build().is_some().hash(&mut h);
        }
    }
    h.finish()
}

fn branch_of(root: &std::path::Path) -> Option<String> {
    let head = std::fs::read_to_string(root.join(".git/HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(b) => Some(b.to_string()),
        None => Some(head.chars().take(7).collect()),
    }
}

/// Builds the groups into `bar` (which is empty).
pub fn build(world: &mut World, bar: Entity) {
    let (shows, preset, compact) = {
        let st = world.resource::<DockState>();
        (
            [Dock::Left, Dock::Bottom, Dock::Right].map(|d| {
                (
                    st.layout.shows(d) && !st.auto_collapsed(d),
                    st.auto_collapsed(d),
                )
            }),
            st.layout.preset.clone(),
            st.compact_bar,
        )
    };
    struct Facts {
        name: String,
        root: std::path::PathBuf,
        state: PlayState,
        paused: bool,
        can_control: bool,
        building: bool,
        has_good: bool,
    }
    let facts = world.resource::<Studio>().session().map(|s| Facts {
        name: s.name().to_string(),
        root: s.root().to_path_buf(),
        state: s.play().state().clone(),
        paused: s.play().paused(),
        can_control: s.play().can_control(),
        building: s.build_running(),
        has_good: s.last_good_build().is_some(),
    });
    let branch = facts.as_ref().and_then(|f| branch_of(&f.root));
    let theme_bg = world.resource::<PrismTheme>().color(token::SURFACE_RAISED);
    let line = world.resource::<PrismTheme>().color(token::BORDER_SUBTLE);
    world.entity_mut(bar).insert((
        BackgroundColor(theme_bg),
        BorderColor::all(line),
        TopBarRoot,
    ));
    ui::build(world, |c, theme| {
        let group = |c: &mut Commands, grow: bool, _end: bool| {
            c.spawn((
                Node {
                    flex_grow: if grow { 1.0 } else { 0.0 },
                    flex_basis: if grow { Val::Px(0.0) } else { Val::Auto },
                    flex_shrink: if grow { 1.0 } else { 0.0 },
                    min_width: Val::Px(0.0),
                    align_items: AlignItems::Center,
                    // (the end group packs to the start and its first child takes the free space as
                    // a margin: when the window is too narrow the clip cuts the last controls, not
                    // the dock toggles)
                    justify_content: JustifyContent::FlexStart,
                    column_gap: Val::Px(6.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
                ChildOf(bar),
            ))
            .id()
        };
        // ---- left: identity, project, branch
        let left = group(c, true, false);
        ui::icon(c, theme, left, Icon::Cube, 15.0, token::ACCENT_TOOLS);
        if let Some(f) = &facts {
            let p = ui::button(
                c,
                theme,
                left,
                "studio.top.project",
                &f.name,
                Some(Icon::Folder),
                None,
                ButtonKind::Ghost,
                StudioCommand::Settings,
                true,
            );
            c.entity(p).remove::<ui::StudioButton>().insert((
                ProjectButton,
                Tooltip::new(f.name.clone()).body(f.root.display().to_string()),
            ));
            if let Some(b) = &branch {
                let chip = c
                    .spawn((
                        Node {
                            height: Val::Px(22.0),
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
                            align_items: AlignItems::Center,
                            border_radius: BorderRadius::all(Val::Px(11.0)),
                            flex_shrink: 1.0,
                            min_width: Val::Px(0.0),
                            ..default()
                        },
                        BackgroundColor(theme.color(token::SURFACE_HIGH)),
                        Tooltip::new("Git branch"),
                        ui::tid("studio.top.branch"),
                        ChildOf(left),
                    ))
                    .id();
                ui::label(
                    c,
                    theme,
                    chip,
                    TextRole::Caption,
                    token::TEXT_SECONDARY,
                    b.clone(),
                );
            }
        }
        // ---- middle: the Play group
        let mid = group(c, false, false);
        c.entity(mid).insert(Name::new("studio.top.play_group"));
        if let Some(f) = &facts {
            play_group(
                c,
                theme,
                mid,
                f.state.clone(),
                f.paused,
                f.can_control,
                f.building,
                f.has_good,
            );
            let view = StateView::new();
            let chip = ui::clickable_row(
                c,
                theme,
                mid,
                Node {
                    height: Val::Px(24.0),
                    padding: UiRect::axes(Val::Px(9.0), Val::Px(0.0)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    border_radius: BorderRadius::all(Val::Px(12.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                StudioCommand::ShowConsole,
            );
            c.entity(chip).insert((
                ui::tid("studio.top.chip"),
                Name::new("studio.top.chip"),
                StateChip,
            ));
            let icon = ui::icon(c, theme, chip, Icon::Play, 12.0, token::TEXT_TERTIARY);
            c.entity(icon).insert(StateChipIcon);
            let text = ui::label(
                c,
                theme,
                chip,
                TextRole::CaptionStrong,
                token::TEXT_PRIMARY,
                view.text,
            );
            c.entity(text).insert(StateChipText);
        }
        // ---- right: toggles, layout, palette
        let right = group(c, true, true);
        for ((dock, icon), on) in [
            (Dock::Left, Icon::PanelLeft),
            (Dock::Bottom, Icon::PanelBottom),
            (Dock::Right, Icon::PanelRight),
        ]
        .into_iter()
        .zip(shows)
        {
            let (on, folded) = on;
            let b = ui::button(
                c,
                theme,
                right,
                format!("studio.topbar.toggle.{dock:?}").to_lowercase(),
                "",
                Some(icon),
                None,
                if on {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
                StudioCommand::Dock(DockCmd::Toggle(dock)),
                true,
            );
            c.entity(b).insert(DockToggle(dock));
            if dock == Dock::Left {
                c.queue(move |w: &mut World| {
                    if let Some(mut n) = w.get_mut::<Node>(b) {
                        n.margin.left = Val::Auto;
                    }
                });
            }
            if folded {
                c.entity(b).insert(Tooltip::new(
                    "Open, but folded away: the window is too narrow. Click to bring it back.",
                ));
            }
        }
        // a narrow window: icons, the words go to the tooltips (a cut `Commands` read `Co`)
        let l = ui::button(
            c,
            theme,
            right,
            "studio.topbar.layout",
            &if compact {
                String::new()
            } else {
                format!("Layout: {preset}")
            },
            Some(if compact {
                Icon::Grid
            } else {
                Icon::ChevronDown
            }),
            None,
            ButtonKind::Ghost,
            StudioCommand::Dock(DockCmd::Restore),
            true,
        );
        c.entity(l)
            .remove::<ui::StudioButton>()
            .insert((LayoutButton, Tooltip::new(format!("Layout: {preset}"))));
        let kbd_k = crate::commands::kbd("K");
        let k = ui::button(
            c,
            theme,
            right,
            "studio.top.palette",
            if compact { "" } else { "Commands" },
            Some(Icon::Search),
            if compact { None } else { Some(&kbd_k) },
            ButtonKind::Secondary,
            StudioCommand::OpenPalette,
            true,
        );
        c.entity(k).insert(Name::new("studio commands button"));
        c.entity(k)
            .insert(Tooltip::new("Command palette").kbd(crate::commands::kbd("K")));
    });
}

struct StateView {
    text: String,
}

impl StateView {
    fn new() -> Self {
        StateView {
            text: "Ready".into(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn play_group(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    state: PlayState,
    paused: bool,
    can_control: bool,
    building: bool,
    has_good: bool,
) {
    use PlayState as P;
    let building = building || matches!(state, P::Building);
    let running = matches!(state, P::Running { .. });
    let process = state.has_process();
    let stopping = matches!(state, P::Stopping);
    let crashed = matches!(state, P::Crashed { .. });
    let failed = matches!(state, P::BuildFailed { .. });
    let kbd = |k: &str| crate::commands::kbd(k);
    let tip = |c: &mut Commands, b: Entity, title: &str, key: Option<String>| {
        let mut t = Tooltip::new(title);
        if let Some(k) = key {
            t = t.kbd(k);
        }
        c.entity(b).insert(t);
    };
    // Play: a spinner while Building, off while the game exists.
    let play_on = !building && !process;
    let p = ui::button(
        c,
        theme,
        parent,
        "studio.top.play",
        "Play",
        Some(if building { Icon::Busy } else { Icon::Play }),
        None,
        if play_on {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        },
        StudioCommand::Play,
        play_on,
    );
    tip(c, p, "Play", Some(kbd("R")));
    c.entity(p).insert(Name::new("studio.top.play"));
    let _ = (failed, has_good);
    {
        let more = ui::button(
            c,
            theme,
            parent,
            "studio.top.play_more",
            "",
            Some(Icon::ChevronDown),
            None,
            ButtonKind::Ghost,
            StudioCommand::PlayLastGood,
            true,
        );
        c.entity(more).remove::<ui::StudioButton>().insert((
            PlayMoreButton,
            Tooltip::new("Play (debug) · Run Standalone (release)"),
        ));
    }
    // Pause / Resume, and Step while paused.
    let pause_on = running && can_control;
    let pz = ui::button(
        c,
        theme,
        parent,
        "studio.top.pause",
        "",
        Some(if paused { Icon::Play } else { Icon::Pause }),
        None,
        if paused {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        },
        StudioCommand::Pause,
        pause_on,
    );
    tip(
        c,
        pz,
        if paused { "Resume" } else { "Pause" },
        Some(kbd("Shift+P")),
    );
    c.entity(pz).insert(Name::new("studio.top.pause"));
    if paused {
        let st = ui::button(
            c,
            theme,
            parent,
            "studio.top.step",
            "",
            Some(Icon::Step),
            None,
            ButtonKind::Secondary,
            StudioCommand::Step,
            true,
        );
        tip(c, st, "Step one frame", Some(kbd("Alt+P")));
        c.entity(st).insert(Name::new("studio.top.step"));
    }
    // Stop, which is Cancel while building.
    let stop_on = building || (process && !stopping);
    let sp = ui::button(
        c,
        theme,
        parent,
        "studio.top.stop",
        if building { "Cancel" } else { "" },
        Some(if stopping { Icon::Busy } else { Icon::Close }),
        None,
        ButtonKind::Secondary,
        StudioCommand::Stop,
        stop_on,
    );
    tip(
        c,
        sp,
        if building { "Cancel the build" } else { "Stop" },
        Some(if building { kbd("Period") } else { kbd("R") }),
    );
    c.entity(sp).insert(Name::new("studio.top.stop"));
    // Restart: highlighted after a crash.
    let rs_on = running || crashed;
    let rs = ui::button(
        c,
        theme,
        parent,
        "studio.top.restart",
        "",
        Some(Icon::Refresh),
        None,
        if crashed {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        },
        StudioCommand::Restart,
        rs_on,
    );
    tip(c, rs, "Restart", Some(kbd("Shift+R")));
    c.entity(rs).insert(Name::new("studio.top.restart"));
}

// ---- in place ---------------------------------------------------------------------------------

/// The chip's text, glyph and colour, and the bar's tint and 2 px line, follow the state.
#[allow(clippy::type_complexity)]
pub fn sync(
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
    mut texts: Query<(&mut Text, &mut TextColor), (With<StateChipText>, Without<StateChipIcon>)>,
    mut icons: Query<(&mut Text, &mut TextColor), With<StateChipIcon>>,
    mut bars: Query<(&mut BackgroundColor, &mut BorderColor, &mut Node), With<TopBarRoot>>,
    mut chips: Query<&mut ui::Clickable, With<StateChip>>,
) {
    let Some(s) = studio.session() else { return };
    let v = chip_view(s);
    for mut c in &mut chips {
        if std::mem::discriminant(&c.command) != std::mem::discriminant(&v.opens)
            || format!("{:?}", c.command) != format!("{:?}", v.opens)
        {
            c.command = v.opens.clone();
        }
    }
    for (mut t, mut col) in &mut texts {
        if t.0 != v.text {
            t.0 = v.text.clone();
        }
        let want = theme.color(token::TEXT_PRIMARY);
        if col.0 != want {
            col.0 = want;
        }
    }
    for (mut t, mut col) in &mut icons {
        let g = v.icon.glyph().to_string();
        if t.0 != g {
            t.0 = g;
        }
        let want = theme.color(v.tone.clone());
        if col.0 != want {
            col.0 = want;
        }
    }
    for (mut bg, mut border, mut node) in &mut bars {
        let base = theme.color(token::SURFACE_RAISED);
        let (tint, line) = match v.line {
            Some(LineTone::Play) => (
                Some(token::STATUS_SUCCESS),
                theme.color(token::STATUS_SUCCESS),
            ),
            Some(LineTone::Paused) => (
                Some(token::STATUS_WARNING),
                theme.color(token::STATUS_WARNING),
            ),
            Some(LineTone::Bad) => (None, theme.color(token::STATUS_ERROR)),
            None => (None, theme.color(token::BORDER_SUBTLE)),
        };
        let want_bg = match tint {
            Some(t) => base.mix(&theme.color(t), 0.07),
            None => base,
        };
        if bg.0 != want_bg {
            bg.0 = want_bg;
        }
        let want_border = BorderColor::all(line);
        if *border != want_border {
            *border = want_border;
        }
        let w = if v.line.is_some() { 2.0 } else { 1.0 };
        if node.border.bottom != Val::Px(w) {
            node.border.bottom = Val::Px(w);
        }
    }
}

/// The chip opens what explains it: Build output while building or failed, the Console otherwise.
pub fn chip_target(studio: &Studio) -> StudioCommand {
    studio
        .session()
        .map_or(StudioCommand::ShowConsole, |s| chip_view(s).opens)
}

// ---- the project menu --------------------------------------------------------------------------

pub fn plugin(app: &mut App) {
    app.add_observer(on_project_button)
        .add_observer(on_project_chosen)
        .add_observer(on_more_button)
        .add_observer(on_more_chosen)
        .add_systems(Update, sync.run_if(resource_changed::<Studio>));
}

fn on_project_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<(), With<ProjectButton>>,
    mut commands: Commands,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        let recents = crate::menu::recents(w.resource::<Studio>());
        let mut items: Vec<MenuItem> = recents
            .iter()
            .enumerate()
            .map(|(i, (name, _))| MenuEntry::new(format!("recent:{i}"), name.clone()).into())
            .collect();
        items.push(MenuEntry::new("open", "Open…").into());
        items.push(MenuEntry::new("new", "New…").into());
        items.push(MenuEntry::new("close", "Close project").into());
        crate::details_ui::open_below(w, target, items, false);
    });
}

fn on_project_chosen(
    ev: On<MenuChosen>,
    buttons: Query<(), With<ProjectButton>>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let id = ev.id.to_string();
    out.write(match id.as_str() {
        "open" => StudioCommand::OpenProjectDialog,
        "new" => StudioCommand::NewProjectDialog,
        "close" => StudioCommand::CloseProject,
        other => {
            let recents = crate::menu::recents(&studio);
            match other
                .strip_prefix("recent:")
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| recents.get(i))
            {
                Some((_, path)) => StudioCommand::OpenProject(path.clone()),
                None => return,
            }
        }
    });
}

fn on_more_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<(), With<PlayMoreButton>>,
    studio: Res<Studio>,
    mut commands: Commands,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let good = studio
        .session()
        .and_then(|s| s.last_good_build())
        .map(|g| age_text(prism_studio_core::config::now().saturating_sub(g.at_secs)));
    let running = studio
        .session()
        .is_some_and(|s| s.play().state().is_active());
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        let mut items: Vec<MenuItem> = vec![
            off(
                MenuEntry::new("play", "Play (debug) · embedded, with the debugger")
                    .shortcut(crate::commands::kbd("R")),
                running,
            ),
            off(
                MenuEntry::new("optimized", "Play optimized (release) · embedded, fast")
                    .shortcut(crate::commands::kbd("Alt+Shift+R")),
                running,
            ),
            off(
                MenuEntry::new("standalone", "Run Standalone (release) · its own window")
                    .shortcut(crate::commands::kbd("Alt+R")),
                running,
            ),
        ];
        if let Some(age) = good {
            items.push(MenuItem::Separator);
            items.push(off(
                MenuEntry::new("last_good", format!("Play last good build · {age}")),
                running,
            ));
        }
        crate::details_ui::open_below(w, target, items, false);
    });
}

fn off(e: MenuEntry, disabled: bool) -> MenuItem {
    if disabled { e.disabled() } else { e }.into()
}

fn on_more_chosen(
    ev: On<MenuChosen>,
    buttons: Query<(), With<PlayMoreButton>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    match &*ev.id {
        "play" => {
            out.write(StudioCommand::Play);
        }
        "optimized" => {
            out.write(StudioCommand::PlayOptimized);
        }
        "standalone" => {
            out.write(StudioCommand::RunStandalone);
        }
        "last_good" => {
            out.write(StudioCommand::PlayLastGood);
        }
        _ => {}
    }
}

/// `3 min ago`, `2 h ago`, `5 d ago`.
pub fn age_text(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86399 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_groups_and_age_reads() {
        assert_eq!(thousands(4812), "4,812");
        assert_eq!(thousands(12), "12");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(age_text(30), "just now");
        assert_eq!(age_text(600), "10 min ago");
        assert_eq!(age_text(7200), "2 h ago");
    }
}
