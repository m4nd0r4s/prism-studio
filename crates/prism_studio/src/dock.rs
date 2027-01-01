//! The shell frame (SH1): the Studio's own dock tree around the document area.
//!
//! The data is [`prism_studio_core::dock`] (a tree, `layout.ron`, presets); this module draws it
//! and edits it. The window is: a thin top bar (dock toggles, *Layout ▾*), then the tree:
//!
//! ```text
//! left dock │ centre: the document (project bar, tabs, viewport) over the bottom dock │ right dock
//! ```
//!
//! * A panel's body is one entity that lives as long as the project does; the tree is spawned
//!   again when the layout changes and the bodies are re-parented (never rebuilt), so Assets keeps
//!   its scroll and Hierarchy its rows through a preset.
//! * The Studio's pages (Assets, Hierarchy, Build, Console) are built by the same functions the
//!   shell's page host used to call; their body carries [`HostPageBody`] so every system that
//!   looked for the page still finds it.
//! * The right dock is **the shell's zone**, re-parented from its absolute row into the tree
//!   (stage 1 of docs/studio-ux.md §2.7). Its width stays the shell's (`ShellLayout.width`, the
//!   shell's own splitter); the tree mirrors it.
//! * Hidden is `Display::None`, not despawned: the bodies stay (a deviation from the spec's
//!   "a hidden panel is not spawned", noted in studio-ux.md).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::input::ButtonInput;
use bevy::input_focus::InputFocus;
use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::{PointerDragDrop, PointerPress};
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::{HostPageBody, ShellLayout};
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::split::spawn_split_handle;
use bevy_prism::inspector::widgets::kit::{
    Axis as KitAxis, ButtonKind, MenuChosen, MenuEntry, MenuItem, SplitChanged, SplitHandle,
    spawn_empty_state,
};
use bevy_prism::inspector::{InspectorUi, Panel};
use prism_studio_core::dock::{
    Axis, Child, DOCS, Dock, Fit, Layout, Node as DockNode, PRESETS, SessionFile, Size, TabKind,
    ZONE, fit_sides, is_dynamic, is_tool,
};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::pages;
use crate::ui::{self, Clickable};
use crate::{Region, StudioRoot};

/// The top bar's height.
pub const TOPBAR_H: f32 = 42.0;
/// A tab strip's height.
pub const TAB_H: f32 = crate::theme::STRIP_H;
/// Under this window width the top bar shows icons only (Layout, Commands): the labels came to
/// `Co` and `Cor...` at 864 px.
pub const COMPACT_BAR_W: f32 = 1100.0;
/// How long a change waits before it is written.
const DEBOUNCE: Duration = Duration::from_millis(500);

/// What the user can ask of the layout. Reaches [`DockState::apply`] through
/// [`StudioCommand::Dock`].
#[derive(Clone, Debug, PartialEq)]
pub enum DockCmd {
    /// `dock.open`: show a panel (its tab, its dock) and focus it.
    Open(String),
    /// Show a panel without moving the focus (the Studio itself asks: a build started, a project
    /// opened, a stale `Show(page)`).
    Show(String),
    /// Hide or show a dock.
    Toggle(Dock),
    /// Focus mode.
    FocusMode,
    /// The bottom dock's chevron: its tab bar only, or all of it.
    ToggleBottom,
    /// Close a Prism tool's tab (or the Document's): it leaves its dock, `dock.open` brings it back.
    Close(String),
    /// A tab was chosen.
    Select {
        /// The group.
        path: Vec<usize>,
        /// The tab.
        index: usize,
    },
    /// A tab was dropped on another of its group.
    Reorder {
        /// The group.
        path: Vec<usize>,
        /// The dragged tab.
        from: usize,
        /// Where it goes.
        to: usize,
    },
    /// A preset by name.
    Preset(String),
    /// Back to the default layout.
    Reset,
    /// `Shift+Space`: maximise the focused panel, or restore.
    Maximise,
    /// `Esc`: restore.
    Restore,
}

/// The layout, the entities that draw it, and what is waiting to be written.
#[derive(Resource)]
pub struct DockState {
    /// The layout (`layout.ron`).
    pub layout: Layout,
    dir: Option<PathBuf>,
    /// Counts layout changes that need the tree spawned again.
    pub rev: u64,
    built_rev: u64,
    /// The panel that last had the pointer or was opened (`ZONE` for the shell's zone).
    pub focused: Option<String>,
    /// A notice to toast once (a layout file that did not parse).
    pub notice: Option<String>,
    dirty: Option<Instant>,
    root: Entity,
    limbo: Entity,
    max_host: Entity,
    topbar: Entity,
    bodies: HashMap<String, Entity>,
    built: HashSet<String>,
    project: Option<PathBuf>,
    push_zone_width: bool,
    // session.ron
    baseline: SessionFile,
    seen: SessionFile,
    session_dirty: Option<Instant>,
    settle_until: Option<Instant>,
    pending_folds: Option<Vec<String>>,
    /// The Prism tool whose page is live (Prism's pages are singletons: one is mounted at a time).
    pub mounted: Option<String>,
    /// How the side docks are drawn in the room there is (UX1b); never written to `layout.ron`.
    pub squeeze: Squeeze,
    /// The window is narrow enough that the top bar shows icons only (see [`COMPACT_BAR_W`]).
    pub compact_bar: bool,
    applied: Squeeze,
    /// The side dock the user asked for last: it is the last to give way when space is short.
    prefer: Option<Dock>,
}

/// How the two side docks are drawn ([`prism_studio_core::dock::fit_sides`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Squeeze {
    /// The left dock.
    pub left: Fit,
    /// The right dock.
    pub right: Fit,
}

impl Default for Squeeze {
    fn default() -> Self {
        Squeeze {
            left: Fit::Normal,
            right: Fit::Normal,
        }
    }
}

impl Squeeze {
    fn get(&self, d: Dock) -> Fit {
        match d {
            Dock::Left => self.left,
            Dock::Right => self.right,
            Dock::Bottom => Fit::Normal,
        }
    }

    fn set(&mut self, d: Dock, f: Fit) {
        match d {
            Dock::Left => self.left = f,
            Dock::Right => self.right = f,
            Dock::Bottom => {}
        }
    }
}

impl DockState {
    pub(crate) fn mark(&mut self, structural: bool) {
        if structural {
            self.rev += 1;
            self.push_zone_width = true;
        }
        self.dirty = Some(Instant::now());
    }

    /// Applies a command to the layout.
    pub fn apply(&mut self, cmd: DockCmd) {
        match cmd {
            DockCmd::Open(p) => {
                // Prism's Errors page is the Problems panel
                let p = if p == "prism.Errors" {
                    "studio.problems".to_string()
                } else {
                    p
                };
                if self.layout.open(&p) {
                    self.prefer_dock_of(&p);
                    self.focused = Some(p);
                    self.mark(true);
                }
            }
            DockCmd::Show(p) => {
                if self.layout.open(&p) {
                    self.mark(true);
                }
            }
            DockCmd::Toggle(d) => {
                if self.auto_collapsed(d) {
                    // The dock is open but the window is too narrow for it: the button brings it
                    // back (another side dock gives way), it does not close it.
                    self.prefer = Some(d);
                    self.mark(false);
                } else {
                    self.layout.toggle(d);
                    self.mark(true);
                }
            }
            DockCmd::FocusMode => {
                self.layout.toggle_focus();
                self.mark(true);
            }
            DockCmd::ToggleBottom => {
                self.layout.bottom_collapsed = !self.layout.bottom_collapsed;
                if !self.layout.bottom_collapsed {
                    self.layout.hidden.retain(|d| *d != Dock::Bottom);
                }
                self.mark(true);
            }
            DockCmd::Close(p) => {
                if self.layout.close(&p) {
                    if self.focused.as_deref() == Some(p.as_str()) {
                        self.focused = None;
                    }
                    self.layout.preset = "Custom".into();
                    self.mark(true);
                }
            }
            DockCmd::Select { path, index } => {
                let mut shown = None;
                if let Some(DockNode::Tabs { panels, .. }) = self.layout.node(&path) {
                    shown = panels.get(index).cloned();
                }
                if let Some(p) = shown {
                    self.layout.open(&p);
                    self.prefer_dock_of(&p);
                    self.focused = Some(p);
                    self.mark(true);
                }
            }
            DockCmd::Reorder { path, from, to } => {
                if self.layout.reorder(&path, from, to) {
                    self.layout.preset = "Custom".into();
                    self.mark(true);
                }
            }
            DockCmd::Preset(name) => {
                let state = std::mem::take(&mut self.layout.state);
                self.layout = Layout::preset(&name);
                self.layout.state = state;
                self.mark(true);
            }
            DockCmd::Reset => {
                self.layout = Layout::default();
                self.mark(true);
            }
            DockCmd::Maximise => {
                if self.layout.maximised.is_some() {
                    self.layout.maximised = None;
                } else if let Some(p) = self.focused.clone()
                    && p != ZONE
                    && p != DOCS
                {
                    self.layout.maximised = Some(p);
                }
                self.mark(true);
            }
            DockCmd::Restore => {
                if self.layout.maximised.take().is_some() {
                    self.mark(true);
                }
            }
        }
    }

    fn prefer_dock_of(&mut self, panel: &str) {
        if let Some(p) = self.layout.find(panel)
            && let Some(d @ (Dock::Left | Dock::Right)) = self.layout.dock_of(&p)
        {
            self.prefer = Some(d);
        }
    }

    /// Whether the dock is open (the user did not hide it) but folded away because the window is
    /// too narrow for it.
    pub fn auto_collapsed(&self, dock: Dock) -> bool {
        self.layout.shows(dock) && self.squeeze.get(dock) == Fit::Collapsed
    }

    /// What the top bar's dock toggles depend on: which side docks the room folded away.
    pub fn squeeze_key(&self) -> u8 {
        u8::from(self.auto_collapsed(Dock::Left))
            | u8::from(self.auto_collapsed(Dock::Right)) << 1
            | u8::from(self.compact_bar) << 2
    }

    /// Whether `panel` is on screen: the shown tab of a shown dock (and the maximised one, if any).
    pub fn shown(&self, panel: &str) -> bool {
        let Some(path) = self.layout.find(panel) else {
            return false;
        };
        let Some(DockNode::Tabs { active, panels, .. }) = self.layout.node(&path) else {
            return false;
        };
        let dock = self.layout.dock_of(&path);
        panels.get(*active).is_some_and(|p| p == panel)
            && dock.is_none_or(|d| self.layout.shows(d))
            && !(dock == Some(Dock::Bottom) && self.layout.bottom_collapsed)
            && self.layout.maximised.as_deref().is_none_or(|m| m == panel)
    }

    /// The entity panels not on screen are parked under (the shell's hidden zone is too).
    pub fn limbo(&self) -> Entity {
        self.limbo
    }

    /// Writes the layout now (the debounce is for the pointer; a check and the exit use this).
    pub fn flush(&mut self) {
        if let (Some(dir), Some(_)) = (&self.dir, self.dirty.take())
            && let Err(e) = self.layout.save(dir)
        {
            warn!("layout not saved: {e}");
        }
    }

    /// The panel body, if it exists.
    pub fn body(&self, panel: &str) -> Option<Entity> {
        self.bodies.get(panel).copied()
    }
}

// ---- components -------------------------------------------------------------------------------

/// A panel's body (or the zone slot, or the document area): what the tree holds.
#[derive(Component, Clone, Debug)]
pub struct PanelBody(pub String);

/// A tab of a strip.
#[derive(Component, Clone, Debug)]
pub struct DockTab {
    /// The group.
    pub path: Vec<usize>,
    /// Its place in the group.
    pub index: usize,
}

/// A splitter between two children: the child whose pixel size it changes.
#[derive(Component, Clone, Debug)]
pub struct DockHandle {
    /// That child's path in the tree.
    pub target: Vec<usize>,
}

#[derive(Component)]
struct DockTreeNode;

/// The node of a dock in the tree (the responsive system sizes and folds it).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockSlot(pub Dock);

#[derive(Component)]
pub(crate) struct LayoutButton;

/// A top bar button that hides or shows a dock.
#[derive(Component)]
pub struct DockToggle(pub Dock);

// ---- the panels -------------------------------------------------------------------------------

/// The title and icon of a panel id (`""` for an id this Studio has no panel for).
pub fn panel_info(id: &str) -> (String, Icon) {
    let s = |t: &str, i| (t.to_string(), i);
    match id {
        "studio.properties" => s("Properties", Icon::Sliders),
        "studio.document" => s("Document", Icon::File),
        "studio.history" => s("History", Icon::History),
        "studio.marketplace" => s("Marketplace", Icon::Cube),
        "studio.export" => s("Export", Icon::Bolt),
        "studio.hierarchy" => s("Hierarchy", Icon::Tree),
        "studio.assets" => s("Assets", Icon::Folder),
        "studio.console" => s("Console", Icon::Terminal),
        "studio.build" => s("Build output", Icon::Bolt),
        "studio.problems" => s("Problems", Icon::Warning),
        "studio.profiler" => s("Profiler", Icon::Gauge),
        "studio.sound" => s("Sound", Icon::Activity),
        "studio.economy" => s("Mercado", Icon::Cube),
        "studio.secrets" => s("Segredos", Icon::Search),
        "studio.residents" => s("Moradores", Icon::Timer),
        "studio.trama" => s("Trama", Icon::Activity),
        "studio.debugger" => s("Debugger", Icon::Bug),
        "studio.repl" => s("REPL", Icon::Terminal),
        "studio.tests" => s("Tests", Icon::Check),
        _ if id.starts_with(crate::ext_ui::PANEL_PREFIX) => {
            (crate::ext_ui::panel_title(id), Icon::Cube)
        }
        _ if is_tool(id) => {
            let page = &id[prism_studio_core::dock::TOOL_PREFIX.len()..];
            (page.to_string(), tool_icon(page))
        }
        _ => (String::new(), Icon::Cube),
    }
}

/// The icon of a Prism tool by its page id (`Materials`, `VFX`, ...).
pub fn tool_icon(page: &str) -> Icon {
    match page {
        "Materials" => Icon::Materials,
        "Textures" => Icon::Textures,
        "Compute" | "Buffers" | "Graph" => Icon::Compute,
        "Nodes" => Icon::Nodes,
        "VFX" | "Particles" => Icon::Vfx,
        _ => Icon::Cube,
    }
}

/// Whether the dock tree has a panel for `id`.
fn is_known(id: &str) -> bool {
    id == DOCS || !panel_info(id).0.is_empty()
}

/// The page a panel id is built by, if it is one of the Studio's pages.
pub fn page_of(id: &str) -> Option<Panel> {
    pages::DOCK_PANELS.iter().copied().find(|p| p.id() == id)
}

// ---- plugin -----------------------------------------------------------------------------------

/// The systems and observers.
pub fn plugin(app: &mut App) {
    app.add_observer(on_split)
        .add_observer(on_press)
        .add_observer(on_tab_drop)
        .add_observer(on_layout_button)
        .add_observer(on_layout_chosen)
        .add_systems(
            Update,
            (
                keys,
                sync,
                responsive,
                responsive_bottom,
                zone_width,
                persist,
                session_sync,
                layout_root,
            )
                .chain()
                .after(crate::apply_commands),
        );
}

/// Builds the entities the tree hangs from, and moves the Studio's document area into the tree's
/// Docs slot.
pub fn setup(
    mut commands: Commands,
    root: Query<Entity, With<StudioRoot>>,
    regions: Query<(Entity, &Region)>,
    studio: Res<Studio>,
) {
    let Ok(root) = root.single() else { return };
    let config_dir = studio.config_dir.clone();
    let (layout, notice) = config_dir
        .as_deref()
        .map_or((Layout::default(), None), Layout::load);
    let column = || Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        min_height: Val::Px(0.0),
        flex_direction: FlexDirection::Column,
        overflow: Overflow::clip(),
        ..default()
    };
    let topbar = commands
        .spawn((
            Node {
                height: Val::Px(TOPBAR_H),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(Val::Px(10.0)),
                column_gap: Val::Px(6.0),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            ui::tid("studio.topbar"),
            ChildOf(root),
            Name::new("studio top bar"),
        ))
        .id();
    let dock_root = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                ..default()
            },
            ui::tid("studio.dock"),
            ChildOf(root),
            Name::new("studio dock root"),
        ))
        .id();
    let max_host = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(TOPBAR_H),
                bottom: Val::Px(0.0),
                display: Display::None,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::srgb_u8(0x16, 0x18, 0x1d)),
            ui::tid("studio.dock.maximised"),
            ChildOf(root),
            Name::new("studio maximised panel"),
        ))
        .id();
    let limbo = commands
        .spawn((
            Node {
                display: Display::None,
                ..default()
            },
            ChildOf(root),
            Name::new("studio dock limbo"),
        ))
        .id();
    let docs_body = commands
        .spawn((
            column(),
            PanelBody(DOCS.into()),
            ChildOf(limbo),
            Name::new("studio docs"),
        ))
        .id();
    // The bar above the document, always: the query's order is the archetypes', not the spawn's.
    for want in [Region::Bar, Region::Doc] {
        for (e, r) in &regions {
            if *r == want {
                commands.entity(e).insert(ChildOf(docs_body));
            }
        }
    }
    let mut bodies = HashMap::new();
    bodies.insert(DOCS.to_string(), docs_body);
    commands.insert_resource(DockState {
        layout,
        dir: config_dir,
        rev: 1,
        built_rev: 0,
        focused: None,
        notice,
        dirty: None,
        root: dock_root,
        limbo,
        max_host,
        topbar,
        bodies,
        built: HashSet::new(),
        project: None,
        push_zone_width: true,
        baseline: SessionFile::default(),
        seen: SessionFile::default(),
        session_dirty: None,
        settle_until: None,
        pending_folds: None,
        mounted: None,
        squeeze: Squeeze::default(),
        compact_bar: false,
        applied: Squeeze::default(),
        prefer: None,
    });
}

// ---- keys -------------------------------------------------------------------------------------

fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    studio: Res<Studio>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    if !studio.is_open() || !studio.prompts.is_empty() {
        return;
    }
    let editing = focus
        .and_then(|f| f.get())
        .is_some_and(|e| editables.contains(e));
    let held = |a, b| keys.any_pressed([a, b]);
    let ctrl = held(KeyCode::ControlLeft, KeyCode::ControlRight);
    let sup = held(KeyCode::SuperLeft, KeyCode::SuperRight);
    let alt = held(KeyCode::AltLeft, KeyCode::AltRight);
    let shift = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
    let mut cmd = |c| {
        out.write(StudioCommand::Dock(c));
    };
    // Page keys became focus keys: Ctrl+Shift+letter shows and focuses a panel.
    if ctrl && shift && !alt && !sup {
        for (key, panel) in [
            (KeyCode::KeyA, "studio.assets"),
            (KeyCode::KeyH, "studio.hierarchy"),
            (KeyCode::KeyB, "studio.build"),
            (KeyCode::KeyC, "studio.console"),
            (KeyCode::KeyE, "studio.problems"),
            (KeyCode::KeyF, "studio.profiler"),
            (KeyCode::KeyI, "studio.properties"),
            (KeyCode::KeyD, "studio.document"),
            (KeyCode::KeyY, "studio.history"),
        ] {
            if keys.just_pressed(key) {
                cmd(DockCmd::Open(panel.into()));
                return;
            }
        }
    }
    // The dock toggles: Alt+Cmd+1/2/3 and Alt+Cmd+0 (Ctrl+Alt elsewhere).
    let chord = if cfg!(target_os = "macos") { sup } else { ctrl };
    if chord && alt && !shift {
        for (key, c) in [
            (KeyCode::Digit1, DockCmd::Toggle(Dock::Left)),
            (KeyCode::Digit2, DockCmd::Toggle(Dock::Bottom)),
            (KeyCode::Digit3, DockCmd::Toggle(Dock::Right)),
            (KeyCode::Digit0, DockCmd::FocusMode),
        ] {
            if keys.just_pressed(key) {
                cmd(c);
                return;
            }
        }
    }
    if !editing && !ctrl && !sup && !alt {
        if shift && keys.just_pressed(KeyCode::Space) {
            cmd(DockCmd::Maximise);
        } else if keys.just_pressed(KeyCode::Escape) {
            cmd(DockCmd::Restore);
        }
    }
}

// ---- observers --------------------------------------------------------------------------------

/// A splitter moved: the size goes into the tree (and, after a pause, into `layout.ron`).
fn on_split(
    ev: On<SplitChanged>,
    handles: Query<&DockHandle>,
    ui: Res<InspectorUi>,
    mut dock: ResMut<DockState>,
) {
    if let Ok(h) = handles.get(ev.entity) {
        if dock.layout.set_size(&h.target, Size::Px(ev.size)) {
            dock.mark(false);
        }
    } else if ui.shell().is_some_and(|s| s.handle == ev.entity) && {
        let at = dock.layout.dock_path(Dock::Right);
        dock.layout.set_size(at, Size::Px(ev.size))
    } {
        dock.mark(false);
    }
}

/// A press anywhere in a panel focuses it (the keys of Assets and Hierarchy follow it).
fn on_press(
    ev: On<PointerPress>,
    parents: Query<&ChildOf>,
    bodies: Query<&PanelBody>,
    mut dock: ResMut<DockState>,
) {
    let mut e = ev.event_target();
    loop {
        if let Ok(b) = bodies.get(e) {
            if dock.focused.as_deref() != Some(b.0.as_str()) {
                dock.focused = Some(b.0.clone());
            }
            return;
        }
        match parents.get(e) {
            Ok(p) => e = p.parent(),
            Err(_) => return,
        }
    }
}

/// A tab dropped on another of the same group reorders the group.
fn on_tab_drop(
    ev: On<PointerDragDrop>,
    tabs: Query<&DockTab>,
    mut out: MessageWriter<StudioCommand>,
) {
    let (Ok(to), Ok(from)) = (tabs.get(ev.event_target()), tabs.get(ev.dropped)) else {
        return;
    };
    if to.path == from.path && to.index != from.index {
        out.write(StudioCommand::Dock(DockCmd::Reorder {
            path: to.path.clone(),
            from: from.index,
            to: to.index,
        }));
    }
}

fn on_layout_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<(), With<LayoutButton>>,
    mut commands: Commands,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        let current = w.resource::<DockState>().layout.preset.clone();
        let mut items: Vec<MenuItem> = PRESETS
            .iter()
            .map(|p| {
                let mut e = MenuEntry::new(format!("preset:{p}"), (*p).to_string());
                e.checked = *p == current;
                e.into()
            })
            .collect();
        items.push(MenuEntry::new("reset", "Reset layout").into());
        crate::details_ui::open_below(w, target, items, false);
    });
}

fn on_layout_chosen(
    ev: On<MenuChosen>,
    buttons: Query<(), With<LayoutButton>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if buttons.get(ev.entity).is_err() {
        return;
    }
    let id = ev.id.to_string();
    out.write(StudioCommand::Dock(match id.strip_prefix("preset:") {
        Some(p) => DockCmd::Preset(p.to_string()),
        None => DockCmd::Reset,
    }));
}

// ---- the systems ------------------------------------------------------------------------------

/// The root: the whole window above the shell's status bar (the hub has all of it).
fn layout_root(
    studio: Res<Studio>,
    ui: Res<InspectorUi>,
    mut nodes: Query<&mut Node>,
    root: Query<Entity, With<StudioRoot>>,
    dock: Res<DockState>,
) {
    let Ok(root) = root.single() else { return };
    let open = studio.is_open();
    let bottom = if open && ui.open {
        bevy_prism::inspector::shell::STATUS_H
    } else {
        0.0
    };
    let set = |nodes: &mut Query<&mut Node>, e: Entity, f: &dyn Fn(&mut Node)| {
        if let Ok(mut n) = nodes.get_mut(e) {
            let mut copy = n.clone();
            f(&mut copy);
            if copy != *n {
                *n = copy;
            }
        }
    };
    set(&mut nodes, root, &|n| {
        n.bottom = Val::Px(bottom);
        n.right = Val::Px(0.0);
        n.display = Display::Flex;
    });
    let shown = if open { Display::Flex } else { Display::None };
    let maximised = dock.layout.maximised.is_some();
    set(&mut nodes, dock.topbar, &|n| n.display = shown);
    set(&mut nodes, dock.root, &|n| {
        n.display = if open && !maximised {
            Display::Flex
        } else {
            Display::None
        };
    });
    set(&mut nodes, dock.max_host, &|n| {
        n.display = if open && maximised {
            Display::Flex
        } else {
            Display::None
        };
    });
}

/// Fits the side docks to the room (UX1b): they shrink, then fold away, before the centre goes
/// under [`prism_studio_core::dock::CENTRE_MIN`], and come back when there is room. The layout
/// (the sizes the user dragged, which docks are open) is never touched: only the nodes are.
fn responsive(world: &mut World) {
    if !world.resource::<Studio>().is_open() {
        return;
    }
    let (root, plan, compact) = {
        let st = world.resource::<DockState>();
        let Some(c) = world.get::<ComputedNode>(st.root) else {
            return;
        };
        let width = c.size.x * c.inverse_scale_factor;
        if width <= 1.0 || st.layout.maximised.is_some() {
            return;
        }
        let compact = width < COMPACT_BAR_W;
        let sides: Vec<(Dock, f32)> = [Dock::Left, Dock::Right]
            .into_iter()
            .filter(|d| st.layout.shows(*d))
            .filter_map(|d| match st.layout.size(st.layout.dock_path(d)) {
                Some(Size::Px(p)) => Some((d, p)),
                _ => None,
            })
            .collect();
        (st.root, fit_sides(width, &sides, st.prefer), compact)
    };
    let _ = root;
    if world.resource::<DockState>().compact_bar != compact {
        world.resource_mut::<DockState>().compact_bar = compact;
    }
    let mut now = Squeeze::default();
    for (d, f) in plan {
        now.set(d, f);
    }
    let (applied, layout_paths) = {
        let mut st = world.resource_mut::<DockState>();
        if st.squeeze != now {
            st.squeeze = now;
        }
        (
            st.applied,
            [Dock::Left, Dock::Right].map(|d| (d, st.layout.dock_path(d))),
        )
    };
    if applied == now {
        return;
    }
    for (d, path) in layout_paths {
        let (was, want) = (applied.get(d), now.get(d));
        if was == want {
            continue;
        }
        let saved = match world.resource::<DockState>().layout.size(path) {
            Some(Size::Px(p)) => p,
            _ => continue,
        };
        let slots: Vec<Entity> = world
            .query::<(Entity, &DockSlot)>()
            .iter(world)
            .filter(|(_, s)| s.0 == d)
            .map(|(e, _)| e)
            .collect();
        let handles: Vec<Entity> = world
            .query::<(Entity, &DockHandle)>()
            .iter(world)
            .filter(|(_, h)| h.target == path)
            .map(|(e, _)| e)
            .collect();
        let (display, width) = match want {
            Fit::Normal => (Display::Flex, saved),
            Fit::Width(w) => (Display::Flex, w),
            Fit::Collapsed => (Display::None, saved),
        };
        for e in slots {
            if let Some(mut n) = world.get_mut::<Node>(e) {
                n.display = display;
                n.width = Val::Px(width);
            }
        }
        for e in handles {
            if let Some(mut n) = world.get_mut::<Node>(e) {
                n.display = display;
            }
        }
    }
    world
        .resource_mut::<DockState>()
        .bypass_change_detection()
        .applied = now;
}

/// The bottom dock gives way on a short window (rpd): its node's height is the saved one while the
/// centre keeps [`prism_studio_core::dock::CENTRE_MIN_H`], else what is left (not under
/// [`prism_studio_core::dock::BOTTOM_FLOOR`]). The saved height is never touched.
fn responsive_bottom(world: &mut World) {
    if !world.resource::<Studio>().is_open() {
        return;
    }
    let (height, saved) = {
        let st = world.resource::<DockState>();
        if st.layout.maximised.is_some()
            || st.layout.bottom_collapsed
            || !st.layout.shows(Dock::Bottom)
        {
            return;
        }
        let Some(c) = world.get::<ComputedNode>(st.root) else {
            return;
        };
        let height = c.size.y * c.inverse_scale_factor;
        let Some(Size::Px(saved)) = st.layout.size(st.layout.dock_path(Dock::Bottom)) else {
            return;
        };
        (height, saved)
    };
    if height <= 1.0 {
        return;
    }
    let want = Val::Px(prism_studio_core::dock::fit_bottom(height, saved));
    let slots: Vec<Entity> = world
        .query::<(Entity, &DockSlot)>()
        .iter(world)
        .filter(|(_, s)| s.0 == Dock::Bottom)
        .map(|(e, _)| e)
        .collect();
    for e in slots {
        if let Some(mut n) = world.get_mut::<Node>(e)
            && n.height != want
        {
            n.height = want;
        }
    }
}

/// The shell's zone width follows the tree after a preset or a load, and the zone never
/// maximises (its Maximise button would cover the window, not the dock).
fn zone_width(mut dock: ResMut<DockState>, mut layout: ResMut<ShellLayout>) {
    if layout.maximized {
        layout.maximized = false;
    }
    if dock.push_zone_width {
        dock.push_zone_width = false;
        if let Some(Size::Px(p)) = dock.layout.size(dock.layout.dock_path(Dock::Right))
            && (layout.width - p).abs() > 0.5
        {
            layout.width = p;
        }
    }
}

/// Writes the layout 500 ms after the last change.
fn persist(mut dock: ResMut<DockState>) {
    if dock.dirty.is_some_and(|t| t.elapsed() >= DEBOUNCE) {
        dock.bypass_change_detection().flush();
    }
}

/// Spawns the tree again when the layout changed, builds the panels that show, keeps the zone
/// in the right dock.
fn sync(world: &mut World) {
    if let Some(n) = world.resource_mut::<DockState>().notice.take() {
        crate::toasts::show(
            world,
            bevy_prism::inspector::widgets::kit::toast::ShowToast::warning("Layout reset", n),
        );
    }
    let open = world.resource::<Studio>().is_open();
    // A project opened, closed or changed: the panel bodies start again.
    let key = world
        .resource::<Studio>()
        .session()
        .map(|s| s.root().to_path_buf());
    if world.resource::<DockState>().project != key {
        project_changed(world, key);
    }
    let st = world.resource::<DockState>();
    if st.rev != st.built_rev {
        rebuild(world);
    }
    if open {
        top_bar(world);
        build_visible(world);
        reparent_zone(world);
        sync_tools(world);
    }
}

fn despawn_children(world: &mut World, e: Entity) {
    let kids: Vec<Entity> = world
        .get::<Children>(e)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
}

fn project_changed(world: &mut World, key: Option<PathBuf>) {
    let bodies: Vec<Entity> = world
        .resource::<DockState>()
        .bodies
        .iter()
        .filter(|(id, _)| id.as_str() != DOCS && id.as_str() != ZONE)
        .map(|(_, e)| *e)
        .collect();
    for e in bodies {
        despawn_children(world, e);
    }
    {
        let mut st = world.resource_mut::<DockState>();
        st.built.clear();
        st.project = key.clone();
        st.session_dirty = None;
        st.pending_folds = None;
        // the tools are per project: the last project's go, this one's come back below
        for t in st.layout.open_tools() {
            st.layout.close(&t);
        }
        if st.mounted.take().is_some() {
            world.write_message(bevy_prism::inspector::InspectorUiCommand::Show(pages::VOID));
            st = world.resource_mut::<DockState>();
        }
        st.mark(true);
    }
    let Some(root) = key else { return };
    let sf = SessionFile::load(&root);
    {
        let mut st = world.resource_mut::<DockState>();
        let mut order: Vec<String> = sf.tools.iter().filter(|t| is_dynamic(t)).cloned().collect();
        if let Some(a) = &sf.tool_active
            && let Some(i) = order.iter().position(|t| t == a)
        {
            let a = order.remove(i);
            order.push(a);
        }
        for t in order {
            st.layout.open(&t);
        }
        st.mark(true);
        st.baseline = sf.clone();
        st.seen = SessionFile::default();
        st.settle_until = Some(Instant::now() + Duration::from_secs(2));
        st.pending_folds = Some(sf.collapsed.clone());
    }
    // Reopen what was open (the active one last, so it stays active).
    let mut docs: Vec<String> = sf
        .docs
        .iter()
        .filter(|d| root.join(d).is_file())
        .cloned()
        .collect();
    if let Some(a) = &sf.active
        && let Some(i) = docs.iter().position(|d| d == a)
    {
        let a = docs.remove(i);
        docs.push(a);
    }
    // Nothing to restore (a new project, or one opened for the first time): the main scene
    // (`project.startup_scene`) opens. The last session's tabs win when there are any.
    if docs.is_empty()
        && let Some(rel) = main_scene_rel(world, &root)
    {
        docs.push(rel);
    }
    for rel in docs {
        world.write_message(StudioCommand::OpenDocument { rel, line: None });
    }
}

/// The main scene as a project-relative path, when the manifest names one that is on disk.
fn main_scene_rel(world: &World, root: &Path) -> Option<String> {
    main_scene_in(world.resource::<Studio>(), root)
}

/// The main scene as a project-relative path, for the project the Studio has open.
pub fn main_scene_of(studio: &Studio) -> Option<String> {
    let root = studio.session()?.project().root().to_path_buf();
    main_scene_in(studio, &root)
}

fn main_scene_in(studio: &Studio, root: &Path) -> Option<String> {
    let s = studio.session()?;
    let abs = s.project().resolve_asset(s.main_scene()?)?;
    abs.is_file().then_some(())?;
    abs.strip_prefix(root)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
}

/// The body of `id`, made on first use.
fn body_of(world: &mut World, id: &str) -> Entity {
    if let Some(e) = world.resource::<DockState>().bodies.get(id) {
        return *e;
    }
    let limbo = world.resource::<DockState>().limbo;
    let mut e = world.spawn((
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            min_height: Val::Px(0.0),
            flex_direction: FlexDirection::Column,
            overflow: Overflow::clip(),
            ..default()
        },
        PanelBody(id.to_string()),
        ChildOf(limbo),
        Name::new(format!("studio panel {id}")),
    ));
    if let Some(p) = page_of(id) {
        e.insert(HostPageBody(p));
    }
    let e = e.id();
    world
        .resource_mut::<DockState>()
        .bodies
        .insert(id.to_string(), e);
    e
}

/// Whether a page is on screen now. A page's redraw asks this first: a built page stays alive
/// behind another tab, and following the project there costs every keystroke of the code editor.
pub fn dock_shows(world: &World, page: Panel) -> bool {
    world
        .get_resource::<DockState>()
        .is_none_or(|d| d.shown(page.id()))
}

/// Builds the body of every panel that shows and has not been built for this project.
fn build_visible(world: &mut World) {
    let want: Vec<String> = {
        let st = world.resource::<DockState>();
        st.layout
            .panels()
            .into_iter()
            .filter(|p| {
                p != DOCS && p != ZONE && !is_tool(p) && !st.built.contains(p) && st.shown(p)
            })
            .collect()
    };
    for id in want {
        let e = body_of(world, &id);
        world.resource_mut::<DockState>().built.insert(id.clone());
        if let Some(p) = page_of(&id) {
            pages::build_body(world, e, p);
        } else if id.starts_with(crate::ext_ui::PANEL_PREFIX) {
            crate::ext_ui::mark_body(world, e, &id);
        } else {
            stub(world, e, &id);
        }
    }
}

/// A panel with no body of its own.
fn stub(world: &mut World, body: Entity, id: &str) {
    let (title, icon) = panel_info(id);
    let title = title.as_str();
    let text = "Nothing to show here yet.";
    ui::build(world, |c, theme| {
        spawn_empty_state(
            c,
            theme,
            body,
            format!("{id}.empty"),
            icon,
            title,
            text,
            None,
        );
    });
}

/// The shell's own zone (its rail, breadcrumb and page host) is not on screen any more (I2):
/// Properties is the right dock's face and Prism's pages are tabs the Studio mounts
/// ([`sync_tools`]). The row stays alive, parked and hidden, because the shell's palette, status
/// bar and page driver hang from it.
fn reparent_zone(world: &mut World) {
    let Some(shell) = world.resource::<InspectorUi>().shell() else {
        return;
    };
    let limbo = world.resource::<DockState>().limbo;
    if world.get::<ChildOf>(shell.row).map(ChildOf::parent) == Some(limbo) {
        return;
    }
    world.entity_mut(shell.row).insert(ChildOf(limbo));
    if let Some(mut n) = world.get_mut::<Node>(shell.row) {
        n.display = Display::None;
    }
    world.entity_mut(shell.row).remove::<GlobalZIndex>();
}

/// Mounts the Prism tool that shows (the focused one if several do) into its tab's body, and lets
/// the shell's driver drop the one that no longer does. A page Prism's own commands asked the
/// shell to show (its palette, a selection) becomes a tab the same way.
fn sync_tools(world: &mut World) {
    if !world.resource::<Studio>().is_open() {
        return;
    }
    let (panel_now, open_now) = {
        let ui = world.resource::<InspectorUi>();
        (ui.panel, ui.open)
    };
    let live = world.resource::<DockState>().mounted.clone();
    // 0. Prism's Errors page is the Studio's Problems panel (a toast's *Open*, the palette, the
    // shell's own counter): the dock shows that one and the shell goes back to its empty page
    if open_now && panel_now == Panel::Errors {
        world.write_message(StudioCommand::Dock(DockCmd::Open("studio.problems".into())));
        world.write_message(bevy_prism::inspector::InspectorUiCommand::Show(pages::VOID));
        return;
    }
    // 1. the shell was asked to show a Prism page by someone else: it is a tab now
    if open_now && !pages::is_studio_page(panel_now) {
        let id = format!("{}{}", prism_studio_core::dock::TOOL_PREFIX, panel_now.id());
        if live.as_deref() != Some(id.as_str()) {
            world.write_message(StudioCommand::Dock(DockCmd::Open(id)));
        }
    }
    // 2. the tool that should be live
    let want: Option<String> = {
        let st = world.resource::<DockState>();
        let shown: Vec<String> = st
            .layout
            .panels()
            .into_iter()
            .filter(|p| is_tool(p) && st.shown(p))
            .collect();
        match &st.focused {
            Some(f) if shown.contains(f) => Some(f.clone()),
            _ => match &live {
                Some(l) if shown.contains(l) => Some(l.clone()),
                _ => shown.first().cloned(),
            },
        }
    };
    if want == live {
        // an empty body of a tool that shows but is not live says so
        placeholders(world);
        return;
    }
    match want {
        Some(id) => {
            let page = &id[prism_studio_core::dock::TOOL_PREFIX.len()..];
            let panel = world
                .resource::<bevy_prism::inspector::shell::PageRegistry>()
                .all_pages()
                .find(|p| p.id() == page);
            let body = body_of(world, &id);
            // the body's children (a placeholder) go
            despawn_children(world, body);
            if let Some(panel) = panel
                && bevy_prism::inspector::mount::mount_panel(world, panel, body).is_some()
            {
                world.resource_mut::<DockState>().mounted = Some(id);
            } else {
                world.resource_mut::<DockState>().mounted = None;
            }
        }
        None => {
            // nothing shows: the shell's driver drops the page when it is asked for another
            world.write_message(bevy_prism::inspector::InspectorUiCommand::Show(pages::VOID));
            world.resource_mut::<DockState>().mounted = None;
        }
    }
}

/// A tab of a Prism tool that shows but is not the live one (Prism's pages are singletons).
fn placeholders(world: &mut World) {
    let live = world.resource::<DockState>().mounted.clone();
    let todo: Vec<String> = {
        let st = world.resource::<DockState>();
        st.layout
            .panels()
            .into_iter()
            .filter(|p| is_tool(p) && st.shown(p) && Some(p) != live.as_ref())
            .collect()
    };
    for id in todo {
        let body = body_of(world, &id);
        if world.get::<Children>(body).is_some_and(|c| !c.is_empty()) {
            continue;
        }
        let (title, icon) = panel_info(&id);
        ui::build(world, |c, theme| {
            spawn_empty_state(
                c,
                theme,
                body,
                format!("{id}.placeholder"),
                icon,
                &title,
                "Prism's tools run one at a time: click this tab again to bring it here.",
                None,
            );
        });
    }
}

/// The count on the Problems tab (hidden while there is nothing to show; the panel's sync writes
/// its text and colour).
fn problems_badge(c: &mut Commands, theme: &PrismTheme, tab: Entity) {
    let b = c
        .spawn((
            Node {
                min_width: Val::Px(16.0),
                height: Val::Px(16.0),
                padding: UiRect::horizontal(Val::Px(5.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(Val::Px(8.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::NONE),
            crate::problems_ui::ProblemsBadge,
            Name::new("studio.problems.badge"),
            ChildOf(tab),
        ))
        .id();
    ui::label(
        c,
        theme,
        b,
        TextRole::CaptionStrong,
        token::TEXT_PRIMARY,
        "0",
    );
}

// ---- the tree ---------------------------------------------------------------------------------

fn rebuild(world: &mut World) {
    let (layout, root, limbo, max_host) = {
        let st = world.resource::<DockState>();
        (st.layout.clone(), st.root, st.limbo, st.max_host)
    };
    // The bodies out of the tree first, so they survive it.
    let bodies: Vec<Entity> = world
        .resource::<DockState>()
        .bodies
        .values()
        .copied()
        .collect();
    for b in bodies {
        world.entity_mut(b).insert(ChildOf(limbo));
    }
    despawn_children(world, root);
    despawn_children(world, max_host);
    if let Some(m) = &layout.maximised {
        let (title, icon) = panel_info(m);
        ui::build(world, |c, theme| {
            let bar = c
                .spawn((
                    Node {
                        height: Val::Px(TAB_H),
                        flex_shrink: 0.0,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        padding: UiRect::horizontal(Val::Px(12.0)),
                        border: UiRect::bottom(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::SURFACE_RAISED)),
                    BorderColor::all(theme.color(token::BORDER_SUBTLE)),
                    ChildOf(max_host),
                ))
                .id();
            ui::icon(c, theme, bar, icon, 14.0, token::TEXT_SECONDARY);
            ui::label(
                c,
                theme,
                bar,
                TextRole::SmallStrong,
                token::TEXT_PRIMARY,
                title,
            );
            ui::label(
                c,
                theme,
                bar,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "Shift+Space or Esc restores",
            );
        });
        let b = body_of(world, m);
        world.entity_mut(b).insert(ChildOf(max_host));
        if let Some(mut n) = world.get_mut::<Node>(b) {
            n.display = Display::Flex;
        }
    }
    let wrapper = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            DockTreeNode,
            ChildOf(root),
        ))
        .id();
    if layout.maximised.is_none() {
        fill(world, &layout, &[], wrapper);
    }
    let rev = world.resource::<DockState>().rev;
    {
        let mut st = world.resource_mut::<DockState>();
        st.built_rev = rev;
        // the new nodes carry the saved sizes: the room is applied to them again
        st.applied = Squeeze::default();
    }
    let bar = world.resource::<DockState>().topbar;
    world.entity_mut(bar).remove::<TopBuilt>();
}

fn child_style(size: Size, axis: Axis, zone: bool) -> Node {
    let mut n = Node {
        min_width: Val::Px(0.0),
        min_height: Val::Px(0.0),
        flex_direction: FlexDirection::Column,
        // a panel never draws over its neighbour
        overflow: Overflow::clip(),
        ..default()
    };
    match size {
        Size::Px(p) if !zone => {
            n.flex_shrink = 0.0;
            match axis {
                Axis::Horizontal => n.width = Val::Px(p),
                Axis::Vertical => n.height = Val::Px(p),
            }
        }
        Size::Px(_) => n.flex_shrink = 0.0,
        Size::Frac(f) => {
            n.flex_grow = f;
            n.flex_basis = Val::Px(0.0);
        }
        Size::Fill => {
            n.flex_grow = 1.0;
            n.flex_basis = Val::Px(0.0);
        }
    }
    n
}

/// No node is the shell's zone any more (I2): the right dock is an ordinary group.
fn is_zone(_node: &DockNode) -> bool {
    false
}

fn hidden(layout: &Layout, p: &[usize]) -> bool {
    layout.dock_at(p).is_some_and(|d| !layout.shows(d))
}

/// Fills `wrapper` with the node at `path`.
fn fill(world: &mut World, layout: &Layout, path: &[usize], wrapper: Entity) {
    let Some(node) = layout.node(path).cloned() else {
        return;
    };
    match node {
        DockNode::Split { axis, children } => {
            if let Some(mut n) = world.get_mut::<Node>(wrapper) {
                n.flex_direction = match axis {
                    Axis::Horizontal => FlexDirection::Row,
                    Axis::Vertical => FlexDirection::Column,
                };
            }
            let ids: Vec<Entity> = children.iter().map(|_| world.spawn_empty().id()).collect();
            for (i, child) in children.iter().enumerate() {
                let mut p = path.to_vec();
                p.push(i);
                let mut style = child_style(child.size, axis, is_zone(&child.node));
                if hidden(layout, &p) {
                    style.display = Display::None;
                }
                if p == layout.dock_path(Dock::Bottom) && layout.bottom_collapsed {
                    style.height = Val::Auto;
                    style.flex_grow = 0.0;
                }
                world
                    .entity_mut(ids[i])
                    .insert((style, DockTreeNode, ChildOf(wrapper)));
                if let Some(d) = layout.dock_at(&p) {
                    world.entity_mut(ids[i]).insert(DockSlot(d));
                }
                fill(world, layout, &p, ids[i]);
                if i + 1 < children.len() {
                    handle(world, layout, path, axis, &children, i, &ids, wrapper);
                }
            }
        }
        DockNode::Tabs {
            kind,
            active,
            panels,
        } => tabs(world, layout, path, wrapper, kind, active, &panels),
    }
}

#[allow(clippy::too_many_arguments)]
fn handle(
    world: &mut World,
    layout: &Layout,
    path: &[usize],
    axis: Axis,
    children: &[Child],
    i: usize,
    ids: &[Entity],
    parent: Entity,
) {
    let (prev, next) = (&children[i], &children[i + 1]);
    // The shell's own splitter sits inside the zone.
    if is_zone(&next.node) || is_zone(&prev.node) {
        return;
    }
    let mut pp = path.to_vec();
    pp.push(i);
    let mut np = path.to_vec();
    np.push(i + 1);
    let (target, tp, grow) = match (prev.size, next.size) {
        (Size::Px(_), _) => (ids[i], pp.clone(), 1.0),
        (_, Size::Px(_)) => (ids[i + 1], np.clone(), -1.0),
        _ => (ids[i], pp.clone(), 1.0),
    };
    let dock = layout.dock_at(&tp);
    let (min, max) = dock.map_or((60.0, 2000.0), Dock::limits);
    let default = match dock {
        Some(Dock::Left) => 312.0,
        Some(Dock::Bottom) => 272.0,
        _ => match layout.size(&tp) {
            Some(Size::Px(p)) => p,
            _ => 200.0,
        },
    };
    let off = hidden(layout, &pp)
        || hidden(layout, &np)
        || (layout.bottom_collapsed && tp == layout.dock_path(Dock::Bottom));
    let id = format!("studio.dock.handle.{}", path_id(&tp));
    let h = ui::build(world, |c, theme| {
        spawn_split_handle(
            c,
            theme,
            parent,
            id,
            SplitHandle {
                zone: target,
                axis: match axis {
                    Axis::Horizontal => KitAxis::Horizontal,
                    Axis::Vertical => KitAxis::Vertical,
                },
                min,
                max,
                default,
                grow,
            },
        )
    });
    world.entity_mut(h).insert(DockHandle { target: tp });
    if off && let Some(mut n) = world.get_mut::<Node>(h) {
        n.display = Display::None;
    }
}

fn path_id(path: &[usize]) -> String {
    path.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("-")
}

fn tabs(
    world: &mut World,
    layout: &Layout,
    path: &[usize],
    wrapper: Entity,
    kind: TabKind,
    active: usize,
    panels: &[String],
) {
    let strip = !(kind == TabKind::Docs && panels.len() == 1 && panels[0] == DOCS);
    let is_bottom = layout.dock_of(path) == Some(Dock::Bottom);
    let collapsed = is_bottom && layout.bottom_collapsed;
    if strip {
        ui::build(world, |c, theme| {
            let bar = c
                .spawn((
                    Node {
                        height: Val::Px(TAB_H),
                        flex_shrink: 0.0,
                        align_items: AlignItems::Stretch,
                        padding: UiRect::horizontal(Val::Px(4.0)),
                        border: UiRect::bottom(Val::Px(1.0)),
                        // the tabs that do not fit fold into the overflow menu (tabs.rs)
                        min_width: Val::Px(0.0),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::SURFACE_RAISED)),
                    BorderColor::all(theme.color(token::BORDER_SUBTLE)),
                    ui::tid(format!("studio.dock.strip.{}", path_id(path))),
                    ChildOf(wrapper),
                ))
                .id();
            for (i, p) in panels.iter().enumerate() {
                let (title, icon) = panel_info(p);
                let on = i == active;
                let tab = c
                    .spawn((
                        Node {
                            padding: UiRect::horizontal(Val::Px(10.0)),
                            column_gap: Val::Px(6.0),
                            align_items: AlignItems::Center,
                            border: UiRect::bottom(Val::Px(2.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        crate::tabs::StripTab::new(
                            title.clone(),
                            Some(icon),
                            on,
                            StudioCommand::Dock(DockCmd::Select {
                                path: path.to_vec(),
                                index: i,
                            }),
                        ),
                        BorderColor::all(if on {
                            theme.color(token::ACCENT_TOOLS)
                        } else {
                            Color::NONE
                        }),
                        BackgroundColor(Color::NONE),
                        Clickable {
                            command: StudioCommand::Dock(DockCmd::Select {
                                path: path.to_vec(),
                                index: i,
                            }),
                            rest: Color::NONE,
                            hover: theme.color(token::SURFACE_HIGH),
                        },
                        EntityCursor::System(SystemCursorIcon::Pointer),
                        DockTab {
                            path: path.to_vec(),
                            index: i,
                        },
                        ui::tid(format!("studio.dock.tab.{p}")),
                        ChildOf(bar),
                    ))
                    .id();
                let col = if on {
                    token::TEXT_PRIMARY
                } else {
                    token::TEXT_TERTIARY
                };
                ui::icon(c, theme, tab, icon, 13.0, col.clone());
                ui::label(c, theme, tab, TextRole::SmallStrong, col.clone(), title);
                if p == "studio.problems" {
                    problems_badge(c, theme, tab);
                }
                if is_dynamic(p) {
                    // a tool's tab closes: it leaves the dock, the menu opens it again
                    let x = c
                        .spawn((
                            Node {
                                width: Val::Px(16.0),
                                height: Val::Px(16.0),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                border_radius: BorderRadius::all(Val::Px(3.0)),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            Clickable {
                                command: StudioCommand::Dock(DockCmd::Close(p.clone())),
                                rest: Color::NONE,
                                hover: theme.color(token::SURFACE_HIGH),
                            },
                            EntityCursor::System(SystemCursorIcon::Pointer),
                            ui::tid(format!("studio.dock.close.{p}")),
                            ChildOf(tab),
                        ))
                        .id();
                    ui::icon(c, theme, x, Icon::Close, 10.0, col);
                }
            }
            crate::tabs::make_strip(c, theme, bar);
            if is_bottom {
                c.spawn((
                    Node {
                        flex_grow: 1.0,
                        ..default()
                    },
                    ChildOf(bar),
                ));
                let b = ui::button(
                    c,
                    theme,
                    bar,
                    "studio.dock.bottom_chevron",
                    "",
                    Some(if collapsed {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    }),
                    None,
                    ButtonKind::Ghost,
                    StudioCommand::Dock(DockCmd::ToggleBottom),
                    true,
                );
                c.entity(b).insert(Node {
                    align_self: AlignSelf::Center,
                    ..default()
                });
            }
        });
    }
    // The panels: only the shown one displays; the rest stay (Display::None) with their state.
    let area = world
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                display: if collapsed {
                    Display::None
                } else {
                    Display::Flex
                },
                ..default()
            },
            ChildOf(wrapper),
        ))
        .id();
    for (i, p) in panels.iter().enumerate() {
        // An id this Studio has no panel for is kept in the file and not drawn.
        let known = is_known(p);
        if !known {
            continue;
        }
        let b = body_of(world, p);
        world.entity_mut(b).insert(ChildOf(area));
        if let Some(mut n) = world.get_mut::<Node>(b) {
            n.display = if i == active {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
}

// ---- the top bar ------------------------------------------------------------------------------

#[derive(Component)]
struct TopBuilt(u64);

/// The top bar, built again when its structure changed ([`crate::topbar::key`]).
fn top_bar(world: &mut World) {
    let bar = world.resource::<DockState>().topbar;
    let key = crate::topbar::key(world);
    if world.get::<TopBuilt>(bar).is_some_and(|b| b.0 == key) {
        return;
    }
    world.entity_mut(bar).insert(TopBuilt(key));
    despawn_children(world, bar);
    crate::topbar::build(world, bar);
}

// ---- session.ron ------------------------------------------------------------------------------

/// The open documents and the folded rows, written 500 ms after they change (never within two
/// seconds of opening the project, while the last session is still being restored).
fn session_sync(world: &mut World) {
    let Some(root) = world.resource::<DockState>().project.clone() else {
        return;
    };
    // The folds come back once the scene they belong to is current.
    let folds = world.resource::<DockState>().pending_folds.clone();
    if let Some(f) = folds {
        let current = world.resource::<Studio>().scene.current.is_some();
        if current || f.is_empty() {
            if current && !f.is_empty() {
                let mut studio = world.resource_mut::<Studio>();
                studio.scene.collapsed = f.iter().cloned().collect();
                studio.scene.refresh_rows();
            }
            world.resource_mut::<DockState>().pending_folds = None;
        }
    }
    let now = {
        let studio = world.resource::<Studio>();
        let Some(s) = studio.session() else { return };
        let mut collapsed: Vec<String> = studio.scene.collapsed.iter().cloned().collect();
        collapsed.sort();
        let dock = world.resource::<DockState>();
        let tools = dock.layout.open_tools();
        let tool_active = tools.iter().find(|t| dock.shown(t)).cloned();
        SessionFile {
            docs: s.docs().iter().map(|d| d.rel().to_string()).collect(),
            active: s.docs().active().map(str::to_string),
            collapsed,
            tools,
            tool_active,
        }
    };
    let mut st = world.resource_mut::<DockState>();
    if now != st.seen {
        st.seen = now;
        st.session_dirty = Some(Instant::now());
    }
    let settled = st.settle_until.is_none_or(|t| Instant::now() >= t);
    if settled && st.session_dirty.is_some_and(|t| t.elapsed() >= DEBOUNCE) {
        st.session_dirty = None;
        // Folds of a scene that is not open yet are kept from the file, not forgotten.
        let mut out = st.seen.clone();
        if out.collapsed.is_empty() && st.pending_folds.is_some() {
            out.collapsed = st.baseline.collapsed.clone();
        }
        if out != st.baseline {
            st.baseline = out.clone();
            if let Err(e) = out.save(&root) {
                warn!("session not saved: {e}");
            }
        }
    }
}
