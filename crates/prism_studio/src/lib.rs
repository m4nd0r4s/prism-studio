//! Prism Studio: the standalone editor window on the v0.8 shell (session S2).
//!
//! `prism_studio_core` holds the behaviour (project, documents, build, watcher) with no UI; this
//! crate is the window around it:
//!
//! | Module | What |
//! |---|---|
//! | [`model`] | [`Studio`](model::Studio): the one resource (open project, recents, prompts, view) |
//! | [`commands`] | [`StudioCommand`](commands::StudioCommand): what the user can ask, and what each does; the palette entries and the keys |
//! | [`dialogs`] | the native Open and New dialogs, asked without ever blocking a system |
//! | [`hub`] | the start screen: recent projects, Open…, New… |
//! | [`workspace`] | the project bar, the tabs, the generic document view, the prompts |
//! | [`pages`] | the Studio's pages in the shell (Assets, Hierarchy, Build, Console) |
//! | [`ownership`] | the world-ownership rule: what the Studio creates is the editor's, not the game's |
//! | [`project_assets`], [`hosted`] | the Edit World's files (documents first, then the disk) and Prism's panels hosted as file-first documents (S6) |
//! | [`check`] | the scripted check (`PRISM_STUDIO_CHECK=1`) |
//! | [`stats`] | start-up, idle-frame and memory measurements (`PRISM_STUDIO_STATS=1`) |
//!
//! The guide is `docs/studio.md`.

pub mod add_dialog;
pub mod assets_bar;
pub mod assets_ui;
pub mod audit;
pub mod browser;
pub mod budget;
pub mod build_ui;
pub mod check;
pub mod clip;
pub mod code;
pub mod commands;
pub mod console_ui;
pub mod data_model;
pub mod data_ui;
pub mod debug_ui;
pub mod details_ui;
pub mod dialogs;
pub mod dock;
pub mod drag;
pub mod economy_ui;
pub mod export_ui;
pub mod ext_ui;
pub mod fields;
pub mod game_preview;
pub mod game_ui;
pub mod game_view;
pub mod graph_tab;
pub mod history_ui;
pub mod hosted;
pub mod hosted_ui;
pub mod hub;
pub mod input_editor;
pub mod live_value;
pub mod market_ui;
pub mod menu;
pub mod model;
pub mod ownership;
pub mod pages;
pub mod ping;
pub mod play_ui;
pub mod previews;
pub mod problems_ui;
pub mod profiler_ui;
pub mod project_assets;
pub mod refs;
pub mod residents_ui;
pub mod scene_model;
pub mod scene_ui;
pub mod scripts;
pub mod secrets_ui;
pub mod sound_editor;
pub mod stats;
pub mod tabs;
pub mod theme;
pub mod toasts;
pub mod topbar;
pub mod trama_ui;
pub mod ui;
pub mod ui_editor;
pub mod viewport;
pub mod welcome;
pub mod workspace;

use std::path::PathBuf;

use bevy::input::ButtonInput;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::window::{PrimaryWindow, WindowCloseRequested, WindowResolution};
use bevy::winit::{EventLoopProxyWrapper, WinitSettings, WinitUserEvent};
use bevy_prism::PrismPlugins;
use bevy_prism::inspector::theme::{PrismTheme, token};
use bevy_prism::inspector::{InspectorPlugin, InspectorUi, InspectorUiCommand};
use bevy_prism::inspector_core::RegisterHostHistory;
use prism_studio_core::Waker;
use prism_studio_core::config;

use commands::{Effect, StudioCommand};
use model::{Studio, ViewMode};

/// The root of the Studio's own UI: it fills the window left of the shell's zone.
#[derive(Component)]
pub struct StudioRoot;

/// The regions of the root, each built again when its counter in [`model::Revs`] moves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    /// The hub.
    Hub,
    /// The project bar, tabs and toolbar.
    Bar,
    /// The document.
    Doc,
    /// The prompt.
    Prompt,
    /// The first-run tour's frame and card.
    Tour,
}

/// The counter a region was built at.
#[derive(Component, Clone, Copy, Debug)]
struct BuiltAt(u64);

/// What the process was asked to do.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// A project to open at start (the first argument).
    pub project: Option<PathBuf>,
    /// Where per-user state lives (default: `~/.config/prism-studio`).
    pub config_dir: Option<PathBuf>,
}

impl Options {
    /// From the command line and the environment.
    pub fn from_env() -> Self {
        Options {
            project: std::env::args_os().nth(1).map(PathBuf::from),
            config_dir: config::config_dir(),
        }
    }
}

/// The Studio's plugin: the resource, the regions, the commands, the pages.
pub struct StudioPlugin(pub Options);

impl Plugin for StudioPlugin {
    fn build(&self, app: &mut App) {
        // A thread that has something to say wakes the event loop (the app draws nothing else).
        let proxy = app
            .world()
            .get_resource::<EventLoopProxyWrapper>()
            .map(|p| (**p).clone());
        let wake = Waker::new(move || {
            if let Some(p) = &proxy {
                let _ = p.send_event(WinitUserEvent::WakeUp);
            }
        });
        app.init_non_send::<scripts::ScriptRuntime>();
        app.insert_resource(Studio::new(self.0.config_dir.clone(), wake))
            .insert_resource(ClearColor(Color::srgb_u8(0x16, 0x18, 0x1d)))
            .add_message::<StudioCommand>()
            .add_plugins(theme::plugin)
            .add_plugins(fields::plugin)
            .add_plugins(prism_sound::EditorPlugin)
            .add_plugins(ui_plugin)
            .add_observer(workspace::on_number)
            .add_observer(workspace::on_toggle)
            .add_observer(workspace::on_text)
            .add_plugins(code::plugin)
            .add_plugins(ext_ui::plugin)
            .add_systems(
                Startup,
                (
                    setup,
                    dock::setup,
                    welcome::load_pictures,
                    open_given(self.0.project.clone()),
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    poll,
                    commands::keys,
                    undo_keys,
                    release_capture,
                    close_requests,
                    apply_commands,
                    scripts::sync,
                    sync_regions,
                    pages::refresh,
                    ui::middle_ellipsis,
                    toasts::place_host,
                    assets_ui::keys,
                    assets_ui::sync,
                    scene_ui::keys,
                    play_ui::sync_bound,
                    scene_ui::sync,
                    play_ui::sync,
                    console_ui::sync,
                    profiler_ui::sync,
                    (pages::status, play_ui::status, sync_title).run_if(resource_changed::<Studio>),
                )
                    .chain(),
            );
        app.add_systems(Update, welcome::follow.after(sync_regions));
        app.add_systems(Update, sound_editor::sync.after(sync_regions));
        app.add_systems(Update, economy_ui::sync.after(sync_regions));
        app.add_systems(Update, secrets_ui::sync.after(sync_regions));
        app.add_systems(Update, residents_ui::sync.after(sync_regions));
        app.add_systems(Update, trama_ui::sync.after(sync_regions));
        // The script editor follows the analysis and the regions (S11).
        app.add_systems(
            Update,
            (
                debug_ui::keys,
                debug_ui::sync,
                // the typed key reaches the field, the document and the glyph layer in this frame
                bevy::text::apply_text_edits,
                code::sync,
                code::apply_goto,
            )
                .chain()
                .after(sync_regions),
        );
        app.add_systems(
            Update,
            (history_ui::autosave_tick, history_ui::sync)
                .chain()
                .after(sync_regions),
        );
        // The Marketplace (K1): redraws what it shows; does the install it has shown it will do.
        app.add_systems(
            Update,
            (market_ui::tick, market_ui::sync).after(sync_regions),
        )
        .add_observer(market_ui::on_search);
        // The graph tab moves into the document view that was just built (I8).
        app.add_systems(
            Update,
            (graph_tab::attach, graph_tab::tick, graph_tab::sync)
                .chain()
                .after(sync_regions),
        );
        // After the frame's commands and regions, outside their chain: the Studio's problems go to
        // Prism's page once a frame at most (and only when the project or a data document changed).
        app.add_systems(
            PostUpdate,
            (
                data_model::sync_problems,
                scripts::sync_problems,
                scripts::no_script_toasts,
            )
                .chain(),
        );
        pages::register(app);
        commands::register(app);
    }
}

fn ui_plugin(app: &mut App) {
    ui::plugin(app);
    assets_ui::plugin(app);
    assets_bar::plugin(app);
    previews::plugin(app);
    refs::plugin(app);
    ping::plugin(app);
    scene_ui::plugin(app);
    add_dialog::plugin(app);
    play_ui::plugin(app);
    profiler_ui::plugin(app);
    sound_editor::plugin(app);
    economy_ui::plugin(app);
    secrets_ui::plugin(app);
    residents_ui::plugin(app);
    trama_ui::plugin(app);
    topbar::plugin(app);
    build_ui::plugin(app);
    export_ui::plugin(app);
    debug_ui::plugin(app);
    viewport::plugin(app);
    ui_editor::plugin(app);
    input_editor::plugin(app);
    graph_tab::plugin(app);
    game_view::plugin(app);
    game_preview::plugin(app);
    problems_ui::plugin(app);
    hosted::plugin(app);
    dock::plugin(app);
    tabs::plugin(app);
    // One history for the active document: the Studio's pages that edit it name it, and the
    // shell's `Cmd+Z` and History tab take its steps (S6).
    app.register_host_history(hosted_ui::HISTORY, hosted_ui::DocHistory)
        // The toasts sit inside the zone's bottom right, not over the document area (bead .52).
        .insert_resource(bevy_prism::inspector::shell::ToastPlacement::InsideZone);
}

/// The app: the window, Prism without its own shell, the shell added by the Studio, the Studio.
pub fn app(options: Options) -> App {
    let mut app = App::new();
    // The Edit World reads the project through its documents (S6): the default asset source has
    // to be registered before `AssetPlugin` builds.
    project_assets::register(&mut app);
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Prism Studio".into(),
            resolution: WindowResolution::new(1440, 900),
            ..default()
        }),
        // The Studio decides when to close: a window with unsaved documents asks first.
        close_when_requested: false,
        ..default()
    }))
    // Everything of Prism but the shell, then the shell ourselves (docs/guide/inspector.md,
    // "Disabling the inspector"): the Studio owns when it exists.
    .add_plugins(PrismPlugins.build().disable::<InspectorPlugin>())
    // Materials, graphs and effects are data: the Studio loads the project's own (S6).
    .add_plugins(bevy_prism::asset::DynamicSurfaceMaterialPlugin)
    .add_plugins(InspectorPlugin)
    .insert_resource(WinitSettings::desktop_app())
    .add_plugins(StudioPlugin(options));
    app
}

// ---- systems ----------------------------------------------------------------------------------

pub(crate) fn setup(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        bevy::ui::IsDefaultUiCamera,
        // not layer 0: the edit world's sprites must not draw in window space over the panels
        bevy::camera::visibility::RenderLayers::layer(crate::viewport::LAYER_CHROME),
        Name::new("studio camera"),
    ));
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            StudioRoot,
            Name::new("studio root"),
        ))
        .id();
    for (region, node) in [
        (
            Region::Hub,
            Node {
                flex_grow: 1.0,
                // the window's height, not the Welcome screen's: what is below the fold scrolls
                // (the page is a scroll area; without this the region grew to its content and
                // the window clipped it)
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ),
        (
            Region::Bar,
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                // the tabs and the toolbar never take the document's room, however narrow the
                // area is (they wrap): past half of it they scroll (I7)
                max_height: Val::Percent(50.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ),
        (
            Region::Doc,
            Node {
                flex_grow: 1.0,
                // never the editor's own height: a tall form scrolls inside the area that is left
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ),
        (
            Region::Prompt,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                ..default()
            },
        ),
        (
            Region::Tour,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                ..default()
            },
        ),
    ] {
        let mut e = commands.spawn((
            node,
            region,
            BuiltAt(u64::MAX),
            ChildOf(root),
            Name::new(format!("studio {region:?}")),
        ));
        if region == Region::Bar {
            e.insert(bevy::ui_widgets::ScrollArea);
        }
        if region == Region::Prompt || region == Region::Tour {
            // Full size, but never in the way: only the scrim of a prompt takes the pointer.
            e.insert(Pickable::IGNORE);
        }
    }
}

/// Opens the project named on the command line.
fn open_given(project: Option<PathBuf>) -> impl FnMut(MessageWriter<StudioCommand>) {
    move |mut out| {
        if let Some(p) = &project {
            out.write(StudioCommand::OpenProject(p.clone()));
        }
    }
}

/// Takes in what the background threads produced. A frame happens because a thread woke the loop
/// (or the user did something); the resource is marked changed only if something changed.
pub fn poll(mut studio: ResMut<Studio>, mut commands: Commands) {
    let mut fx = Vec::new();
    let changed = studio.bypass_change_detection().poll(&mut fx);
    if changed {
        studio.set_changed();
    }
    run_effects(fx, &mut commands);
}

fn run_effects(fx: Vec<Effect>, commands: &mut Commands) {
    for e in fx {
        match e {
            Effect::Toast(t) => commands.queue(move |w: &mut World| toasts::show(w, t)),
            Effect::Ui(InspectorUiCommand::Show(p)) if dock::page_of(p.id()).is_some() => {
                commands.queue(move |w: &mut World| {
                    w.write_message(StudioCommand::Dock(dock::DockCmd::Show(p.id().to_string())));
                });
            }
            // a Prism page is a tab the Studio docks (I2), not a page of the shell's zone
            Effect::Ui(InspectorUiCommand::Show(p)) if !pages::is_studio_page(p) => {
                commands.queue(move |w: &mut World| {
                    w.write_message(StudioCommand::Dock(dock::DockCmd::Open(format!(
                        "{}{}",
                        prism_studio_core::dock::TOOL_PREFIX,
                        p.id()
                    ))));
                });
            }
            Effect::Ui(c) => commands.queue(move |w: &mut World| {
                w.write_message(c);
            }),
            Effect::GraphTab(c) => commands.queue(move |w: &mut World| {
                graph_tab::run(w, c);
            }),
            Effect::Copy(text) => commands.queue(move |w: &mut World| {
                clip::write(w, &text);
            }),
            Effect::Exit => commands.queue(|w: &mut World| {
                w.write_message(AppExit::Success);
            }),
        }
    }
}

/// Applies the commands of the frame. Nothing here waits: the native dialogs run on the IO task
/// pool and answer through [`Studio::poll`] (see [`dialogs`]).
pub fn apply_commands(
    mut reader: MessageReader<StudioCommand>,
    mut studio: ResMut<Studio>,
    mut dock: Option<ResMut<dock::DockState>>,
    mut commands: Commands,
) {
    let batch: Vec<StudioCommand> = reader.read().cloned().collect();
    if batch.is_empty() {
        return;
    }
    for cmd in batch {
        if let StudioCommand::Dock(d) = cmd {
            if let Some(dock) = dock.as_mut() {
                dock.apply(d);
            }
            continue;
        }
        let mut fx = Vec::new();
        studio.run(cmd, &mut fx);
        run_effects(fx, &mut commands);
    }
}

fn close_requests(
    mut closes: MessageReader<WindowCloseRequested>,
    mut out: MessageWriter<StudioCommand>,
) {
    if closes.read().next().is_some() {
        out.write(StudioCommand::WindowCloseRequested);
    }
}

/// `Cmd+Z` and `Cmd+Shift+Z` act on the document unless the pointer last pressed Prism's zone (the
/// shell's own scopes take the keys there), or Assets (the project's stack).
/// `Esc` releases the input the Game view captured (§5.5).
fn release_capture(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    if studio.view.game_capture && keys.is_some_and(|k| k.just_pressed(KeyCode::Escape)) {
        out.write(StudioCommand::GameCapture(false));
    }
}

fn undo_keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    ui: Res<InspectorUi>,
    dock: Option<Res<dock::DockState>>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    wholes: Query<&workspace::DocField>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    if !keys.just_pressed(KeyCode::KeyZ) {
        return;
    }
    let held = |a, b| keys.any_pressed([a, b]);
    let command = if cfg!(target_os = "macos") {
        held(KeyCode::SuperLeft, KeyCode::SuperRight)
    } else {
        held(KeyCode::ControlLeft, KeyCode::ControlRight)
    };
    let alt = held(KeyCode::AltLeft, KeyCode::AltRight);
    if !command || alt {
        return;
    }
    let focused = dock.as_ref().and_then(|d| d.focused.clone());
    let on_assets = focused.as_deref() == Some(pages::ASSETS.id());
    // The shell's own scopes take the keys whenever the zone shows a page of Prism's, or one of the
    // Studio's that names the document's history (Details, Document): the shell undoes it whatever
    // panel has the pointer's focus, so the Studio must not undo it a second time. (With Assets
    // focused the project's stack is asked as well; the shell still takes its step. Known, SH4.)
    let in_tool = focused
        .as_deref()
        .is_some_and(prism_studio_core::dock::is_tool);
    if ui.open && !on_assets && in_tool && !pages::is_studio_page(ui.panel) {
        return;
    }
    // A text field undoes its own typing, except one that *is* a document's text (a script, a
    // plain-text file): the field has no history of its own, the document's is the one (and the
    // field shows the text it goes back to, `code::sync`).
    if focus.and_then(|f| f.get()).is_some_and(|e| {
        editables.contains(e)
            && !wholes
                .get(e)
                .is_ok_and(|f| f.kind == workspace::FieldKind::Whole)
    }) {
        return;
    }
    let redo = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
    // On Assets the keys act on the project's stack (a move, a rename, a delete are one group);
    // everywhere else on the active document.
    out.write(if on_assets {
        StudioCommand::Assets(if redo {
            browser::AssetCmd::Redo
        } else {
            browser::AssetCmd::Undo
        })
    } else if redo {
        StudioCommand::Redo
    } else {
        StudioCommand::Undo
    });
}

/// Builds the regions whose counter moved.
fn sync_regions(world: &mut World) {
    if !world.resource_ref::<Studio>().is_changed() {
        return;
    }
    let (revs, open) = {
        let s = world.resource::<Studio>();
        (s.revs, s.is_open())
    };
    let regions: Vec<(Entity, Region, u64)> = world
        .query::<(Entity, &Region, &BuiltAt)>()
        .iter(world)
        .map(|(e, r, b)| (e, *r, b.0))
        .collect();
    for (e, region, built) in regions {
        let rev = match region {
            Region::Hub => revs.hub,
            Region::Bar => revs.bar,
            Region::Doc => revs.doc,
            Region::Prompt => revs.prompts,
            Region::Tour => revs.tour,
        };
        // Which regions show at all.
        let shown = match region {
            Region::Hub => !open,
            Region::Bar | Region::Doc => open,
            Region::Prompt | Region::Tour => true,
        };
        if let Some(mut n) = world.get_mut::<Node>(e) {
            let display = if shown { Display::Flex } else { Display::None };
            if n.display != display {
                n.display = display;
            }
        }
        // The prompt sits above everything: it has no size of its own.
        if built == rev {
            continue;
        }
        if region == Region::Doc {
            // the graph tab outlives the view it is in (see `graph_tab`)
            graph_tab::detach(world);
        }
        let kids: Vec<Entity> = world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        world.entity_mut(e).insert(BuiltAt(rev));
        let pictures = world
            .get_resource::<welcome::Pictures>()
            .cloned()
            .unwrap_or_default();
        world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
            // A data asset's view reads the type registry, which the builder cannot.
            let data = (region == Region::Doc && open && studio.view.mode == ViewMode::Data)
                .then(|| {
                    let registry = world.resource::<AppTypeRegistry>().clone();
                    let registry = registry.read();
                    studio.data_view(&registry)
                })
                .flatten();
            ui::build(world, |c, theme| match region {
                Region::Hub if !open => hub::build(c, theme, e, &studio, &pictures),
                Region::Bar if open => workspace::build_bar(c, theme, e, &studio),
                Region::Doc if open => workspace::build_doc(c, theme, e, &studio, data.as_ref()),
                Region::Prompt => workspace::build_prompt(c, theme, e, &studio),
                Region::Tour => welcome::build_tour(c, theme, e, &studio),
                _ => {}
            });
        });
    }
}

/// The window's title follows the active document: `Prism Studio · halflight · rock.mat.ron •`.
fn sync_title(studio: Res<Studio>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    let title = studio.window_title();
    for mut w in &mut windows {
        if w.title != title {
            w.title.clone_from(&title);
        }
    }
}

/// Opens the shell on the Studio's first page when a project opens (a helper for the check).
pub fn show_page(world: &mut World, page: bevy_prism::inspector::Panel) {
    world.write_message(InspectorUiCommand::Show(page));
}

/// The theme's surface colour, for code that has no `PrismTheme` yet.
pub fn base_color(theme: &PrismTheme) -> Color {
    theme.color(token::SURFACE_BASE)
}
