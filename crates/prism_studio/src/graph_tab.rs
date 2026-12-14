//! The graph tab (session I8): a `.pgraph` on **Prism's own node canvas**, in the Studio's document
//! area, with the final material beside it.
//!
//! I7 re-implemented the canvas; it is gone. The tab embeds `spawn_node_canvas` (the widget the
//! Nodes workspace is made of) and drives it through the same `GraphEditor` session the hosted
//! bridge (`hosted.rs`) already keeps for every open `.pgraph`:
//!
//! ```text
//!  document text ⇄ hosted bridge ⇄ GraphEditor session ⇄ NodeCanvas (this tab, and Prism's Nodes page)
//! ```
//!
//! so the tab and Window ▸ Prism ▸ Nodes show **one** graph and neither keeps a copy. An edit on
//! the canvas is a session edit; the bridge commits it to the document after it has been quiet
//! (one undo step, the dirty dot). What the Studio adds is:
//!
//! * the **tab itself**: the canvas, a toolbar (undo, redo, save, tidy, straighten, group, note,
//!   minimap) and a status line (compile result, the first error);
//! * the **keys**: the canvas answers `Cmd+Z` and `Cmd+S` with its session's own history and file;
//!   while a hosted graph is the session, those chords are taken here first (the key is consumed)
//!   and become the document manager's `Undo`, `Redo` and `Save`, after the pending edit has been
//!   committed, so there is one history and one dirty state;
//! * the **final preview**: a `ViewportNode` on Prism's `MaterialPreview` camera, beside the
//!   canvas, with the mesh, the light and the background as chips, a drag to orbit and the wheel
//!   to dolly. The material is the graph's, rebuilt by Prism after a debounce on every edit, and
//!   the last good shader stays on a graph with an error; a node can be **pinned** to preview its
//!   intermediate value;
//! * the **lifetime**: the document view is rebuilt whenever the document changes, which would
//!   throw the canvas (its gesture, its view) away on every commit. The tab is built once and
//!   *moved* into each new view ([`detach`] and [`attach`]).
//!
//! What Prism does not offer here is listed in the bead `Prism asks` of I8: a scene mesh for the
//! preview, an embeddable selection inspector, a workspace that can be hosted.

use bevy::input::ButtonInput;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::widget::ViewportNode;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::panels::materials::PreviewNode;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, ChipButton, spawn_chip_button};
use bevy_prism::inspector::widgets::node_canvas::{NodeCanvas, spawn_node_canvas};
use bevy_prism::inspector_core::graph::{GraphPreviews, PreviewCommand};
use bevy_prism::inspector_core::{
    GraphEditor, InspectorCommand, MaterialPreview, NodesPanelCommand, PreviewBackground,
    PreviewLight, PreviewScene,
};

use crate::commands::StudioCommand;
use crate::dock::DockState;
use crate::hosted::{HostKind, Hosted};
use crate::model::Studio;
use crate::ui;

/// The frames the document manager waits for the commit of the pending edit (the save-back, then
/// the bridge's next pass) before it undoes or saves.
const COMMIT_FRAMES: u8 = 4;
/// The width of the preview column, px.
const PREVIEW_W: f32 = 300.0;

/// What the graph tab's toolbar and chips do.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphTabCmd {
    Undo,
    Redo,
    Save,
    /// The layered layout of the whole graph (the selection when something is selected).
    Tidy,
    Straighten,
    /// The selected nodes into a group.
    Group,
    /// A sticky note in the middle of the view.
    Note,
    /// The minimap: when needed, always, never.
    Minimap,
    /// Preview the selected node's value on the mesh (again: the material).
    PinNode,
}

/// The placeholder `build_doc` leaves where the tab goes.
#[derive(Component)]
pub struct GraphSlot(pub String);

#[derive(Component)]
struct TabRoot;

#[derive(Component)]
struct TabStatus;

#[derive(Component)]
struct PreviewBox;

#[derive(Component)]
struct PreviewCaption;

#[derive(Component, Clone, Copy)]
struct MeshChip(PreviewScene);

#[derive(Component, Clone, Copy)]
struct LightChip(PreviewLight);

#[derive(Component, Clone, Copy)]
struct BackgroundChip(PreviewBackground);

#[derive(Component)]
struct PinChip;

/// The tab, which outlives the document view it is shown in.
#[derive(Resource, Default)]
pub struct GraphTab {
    root: Option<Entity>,
    /// The document the tab shows.
    pub rel: String,
    /// The canvas's viewport node (the entity of the [`NodeCanvas`]).
    pub canvas: Option<Entity>,
    /// An undo, redo or save that waits for the pending edit to reach the document.
    waiting: Option<(u8, StudioCommand)>,
    /// The session revision the preview was last woken for.
    woke: u64,
    /// The tab is in a view and on screen.
    pub shown: bool,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<GraphTab>()
        .add_observer(on_chip)
        .add_systems(PreUpdate, take_keys.after(bevy::input::InputSystems));
}

// ---- lifetime --------------------------------------------------------------------------------

/// Takes the tab out of the document view that is about to be rebuilt (the rebuild would despawn
/// it with the rest).
pub fn detach(world: &mut World) {
    let Some(root) = world.resource::<GraphTab>().root else {
        return;
    };
    if let Ok(mut e) = world.get_entity_mut(root) {
        e.remove::<ChildOf>();
        if let Some(mut n) = e.get_mut::<Node>() {
            n.display = Display::None;
        }
    }
}

/// Puts the tab where the new document view left its slot, builds it when there is none, and
/// drops it when the view has no slot (the document is not a graph, or another one is).
pub fn attach(world: &mut World) {
    let slot = world
        .query::<(Entity, &GraphSlot)>()
        .iter(world)
        .map(|(e, s)| (e, s.0.clone()))
        .next();
    let (root, rel) = {
        let t = world.resource::<GraphTab>();
        (t.root, t.rel.clone())
    };
    let Some((slot, want)) = slot else {
        // no slot: a tab that is not in a view any more is not wanted
        if let Some(root) = root
            && world.get::<ChildOf>(root).is_none()
        {
            if let Ok(e) = world.get_entity_mut(root) {
                e.despawn();
            }
            let mut t = world.resource_mut::<GraphTab>();
            t.root = None;
            t.canvas = None;
            t.rel.clear();
            t.waiting = None;
        }
        return;
    };
    if let Some(root) = root
        && rel != want
    {
        if let Ok(e) = world.get_entity_mut(root) {
            e.despawn();
        }
        let mut t = world.resource_mut::<GraphTab>();
        t.root = None;
        t.canvas = None;
    }
    let root = world.resource::<GraphTab>().root;
    match root {
        Some(root) => {
            let in_slot = world.get::<ChildOf>(root).map(|c| c.parent()) == Some(slot);
            if !in_slot {
                let mut e = world.entity_mut(root);
                e.insert(ChildOf(slot));
                if let Some(mut n) = e.get_mut::<Node>() {
                    n.display = Display::Flex;
                }
            }
        }
        None => build(world, slot, &want),
    }
}

fn build(world: &mut World, slot: Entity, rel: &str) {
    let (root, canvas) = ui::build(world, |c, theme| {
        let root = c
            .spawn((
                Node {
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                TabRoot,
                ui::tid("studio.graph.tab"),
                ChildOf(slot),
            ))
            .id();
        toolbar(c, theme, root);
        let body = c
            .spawn((
                Node {
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    ..default()
                },
                ChildOf(root),
            ))
            .id();
        let col = c
            .spawn((
                Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    min_height: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                ChildOf(body),
            ))
            .id();
        let ids = spawn_node_canvas(c, theme, col);
        c.entity(ids.viewport)
            .insert(ui::tid("studio.graph.canvas"));
        preview_column(c, theme, body);
        (root, ids.viewport)
    });
    let mut t = world.resource_mut::<GraphTab>();
    t.root = Some(root);
    t.canvas = Some(canvas);
    t.rel = rel.to_string();
    t.woke = 0;
}

// ---- the toolbar and the preview column ------------------------------------------------------

fn toolbar(c: &mut Commands, theme: &PrismTheme, parent: Entity) {
    let bar = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                column_gap: Val::Px(4.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_DEFAULT)),
            ui::tid("studio.graph.toolbar"),
            ChildOf(parent),
        ))
        .id();
    for (id, label, icon, cmd) in [
        ("undo", "Undo", Icon::Undo, GraphTabCmd::Undo),
        ("redo", "Redo", Icon::Redo, GraphTabCmd::Redo),
        ("save", "Save", Icon::Save, GraphTabCmd::Save),
        ("tidy", "Tidy", Icon::Grid, GraphTabCmd::Tidy),
        (
            "straighten",
            "Straighten",
            Icon::Reroute,
            GraphTabCmd::Straighten,
        ),
        ("group", "Group", Icon::Group, GraphTabCmd::Group),
        ("note", "Note", Icon::Note, GraphTabCmd::Note),
        ("minimap", "Minimap", Icon::Minimap, GraphTabCmd::Minimap),
    ] {
        ui::button(
            c,
            theme,
            bar,
            format!("studio.graph.{id}"),
            label,
            Some(icon),
            None,
            ButtonKind::Secondary,
            StudioCommand::GraphTab(cmd),
            true,
        );
    }
    let status = ui::label(c, theme, bar, TextRole::Caption, token::TEXT_TERTIARY, "");
    c.entity(status).insert((
        TabStatus,
        Node {
            margin: UiRect::left(Val::Px(8.0)),
            ..default()
        },
        ui::tid("studio.graph.status"),
    ));
}

fn preview_column(c: &mut Commands, theme: &PrismTheme, parent: Entity) {
    let col = c
        .spawn((
            Node {
                width: Val::Px(PREVIEW_W),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::left(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_DEFAULT)),
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            ui::tid("studio.graph.preview"),
            ChildOf(parent),
        ))
        .id();
    // the picture: a square, the ViewportNode goes in when Prism's camera exists
    c.spawn((
        Node {
            width: Val::Percent(100.0),
            aspect_ratio: Some(1.0),
            flex_shrink: 0.0,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(theme.color(token::PREVIEW_BG)),
        BorderColor::all(theme.color(token::BORDER_DEFAULT)),
        PreviewBox,
        ui::tid("studio.graph.preview.box"),
        ChildOf(col),
    ));
    let cap = ui::label(
        c,
        theme,
        col,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Final material",
    );
    c.entity(cap).insert(PreviewCaption);
    chip_row(c, theme, col, "Mesh", |c, row| {
        for s in PreviewScene::ALL {
            let chip = spawn_chip_button(
                c,
                theme,
                row,
                format!("studio.graph.mesh.{}", s.label().to_lowercase()),
                s.label(),
                None,
                false,
            );
            c.entity(chip).insert(MeshChip(s));
        }
    });
    chip_row(c, theme, col, "Light", |c, row| {
        for l in [
            PreviewLight::Studio,
            PreviewLight::Sun,
            PreviewLight::Rim,
            PreviewLight::Flat,
        ] {
            let chip = spawn_chip_button(
                c,
                theme,
                row,
                format!("studio.graph.light.{}", l.label().to_lowercase()),
                l.label(),
                None,
                false,
            );
            c.entity(chip).insert(LightChip(l));
        }
    });
    chip_row(c, theme, col, "Background", |c, row| {
        for b in [
            PreviewBackground::Dark,
            PreviewBackground::Light,
            PreviewBackground::Checker,
            PreviewBackground::Gradient,
        ] {
            let chip = spawn_chip_button(
                c,
                theme,
                row,
                format!("studio.graph.bg.{}", b.label().to_lowercase()),
                b.label(),
                None,
                false,
            );
            c.entity(chip).insert(BackgroundChip(b));
        }
    });
    chip_row(c, theme, col, "Node", |c, row| {
        let chip = spawn_chip_button(
            c,
            theme,
            row,
            "studio.graph.pin",
            "Preview selected node",
            Some(Icon::Pin),
            false,
        );
        c.entity(chip).insert(PinChip);
    });
    ui::label(
        c,
        theme,
        col,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Drag the picture to orbit, scroll to zoom.",
    );
}

fn chip_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    title: &str,
    fill: impl FnOnce(&mut Commands, Entity),
) {
    let col = ui::vbox(c, parent, 2.0);
    ui::label(
        c,
        theme,
        col,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        title,
    );
    let row = c
        .spawn((
            Node {
                column_gap: Val::Px(2.0),
                row_gap: Val::Px(2.0),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
            ChildOf(col),
        ))
        .id();
    fill(c, row);
}

// ---- the chips -------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn on_chip(
    ev: On<ValueChange<bool>>,
    meshes: Query<&MeshChip>,
    lights: Query<&LightChip>,
    backgrounds: Query<&BackgroundChip>,
    pins: Query<(), With<PinChip>>,
    mut core: MessageWriter<InspectorCommand>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(m) = meshes.get(ev.source) {
        core.write(InspectorCommand::PreviewScene(m.0));
    } else if let Ok(l) = lights.get(ev.source) {
        core.write(InspectorCommand::PreviewLight(l.0));
    } else if let Ok(b) = backgrounds.get(ev.source) {
        core.write(InspectorCommand::PreviewBackground(b.0));
    } else if pins.contains(ev.source) {
        out.write(StudioCommand::GraphTab(GraphTabCmd::PinNode));
    }
}

// ---- keys ------------------------------------------------------------------------------------

/// Whether the session the canvas shows is a hosted graph of the document manager.
fn hosted_session(hosted: &Hosted, editor: &GraphEditor) -> bool {
    let Some(path) = editor.current_path() else {
        return false;
    };
    hosted
        .docs()
        .any(|(rel, k)| k == HostKind::Graph && hosted.asset_of(rel) == Some(path))
}

/// `Cmd+Z`, `Cmd+Shift+Z`, `Cmd+Y` and `Cmd+S` on a hosted graph are the document manager's: the
/// key is consumed before the canvas (or the shell) can answer it with a history of its own.
#[allow(clippy::too_many_arguments)]
fn take_keys(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    hosted: Option<Res<Hosted>>,
    editor: Option<Res<GraphEditor>>,
    tab: Res<GraphTab>,
    studio: Res<Studio>,
    dock: Option<Res<DockState>>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    mut out: MessageWriter<StudioCommand>,
) {
    let (Some(mut keys), Some(hosted), Some(editor)) = (keys, hosted, editor) else {
        return;
    };
    if !studio.is_open() || !hosted_session(&hosted, &editor) {
        return;
    }
    // only while the graph is what the user is working in: the tab, or Prism's Nodes page
    let on_nodes_page = dock.is_some_and(|d| d.shown("prism.Nodes"));
    if !tab.shown && !on_nodes_page {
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
    // a text field undoes its own typing
    if focus
        .and_then(|f| f.get())
        .is_some_and(|e| editables.contains(e))
    {
        return;
    }
    let shift = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
    let (key, cmd) = if keys.just_pressed(KeyCode::KeyZ) {
        (
            KeyCode::KeyZ,
            if shift {
                GraphTabCmd::Redo
            } else {
                GraphTabCmd::Undo
            },
        )
    } else if keys.just_pressed(KeyCode::KeyY) {
        (KeyCode::KeyY, GraphTabCmd::Redo)
    } else if keys.just_pressed(KeyCode::KeyS) && !shift {
        (KeyCode::KeyS, GraphTabCmd::Save)
    } else {
        return;
    };
    keys.clear_just_pressed(key);
    out.write(StudioCommand::GraphTab(cmd));
}

// ---- commands --------------------------------------------------------------------------------

/// The pending edit is committed to the document first: the session is dirty until the bridge's
/// save-back wrote it, and an undo of the document before that would not see it.
fn flush_then(world: &mut World, cmd: StudioCommand) {
    let dirty = {
        let hosted = world.resource::<Hosted>();
        let editor = world.resource::<GraphEditor>();
        hosted_session(hosted, editor) && editor.current().is_some_and(|s| s.dirty())
    };
    if dirty {
        world.write_message(NodesPanelCommand::Save);
        world.resource_mut::<GraphTab>().waiting = Some((COMMIT_FRAMES, cmd));
    } else {
        world.write_message(cmd);
    }
}

/// Runs a toolbar command (the Studio's command handler hands it over, with the world).
pub fn run(world: &mut World, c: GraphTabCmd) {
    match c {
        GraphTabCmd::Undo => flush_then(world, StudioCommand::Undo),
        GraphTabCmd::Redo => flush_then(world, StudioCommand::Redo),
        GraphTabCmd::Save => flush_then(world, StudioCommand::Save),
        GraphTabCmd::Tidy | GraphTabCmd::Straighten | GraphTabCmd::Minimap => {
            let Some(canvas) = world.resource::<GraphTab>().canvas else {
                return;
            };
            let selected = world
                .resource::<GraphEditor>()
                .current()
                .is_some_and(|s| !s.selection.nodes.is_empty());
            if let Some(mut n) = world.get_mut::<NodeCanvas>(canvas) {
                match c {
                    GraphTabCmd::Tidy => n.tidy_request = Some(selected),
                    GraphTabCmd::Straighten => n.straighten_request = true,
                    _ => n.minimap.mode = n.minimap.mode.next(),
                }
            }
        }
        GraphTabCmd::Group => {
            let nodes: Vec<String> = world
                .resource::<GraphEditor>()
                .current()
                .map(|s| s.selection.nodes.iter().cloned().collect())
                .unwrap_or_default();
            if nodes.len() >= 2 {
                world.write_message(NodesPanelCommand::Group {
                    nodes,
                    title: "Group".into(),
                });
            }
        }
        GraphTabCmd::Note => {
            let Some(canvas) = world.resource::<GraphTab>().canvas else {
                return;
            };
            let at = world
                .get::<NodeCanvas>(canvas)
                .map(|n| n.to_canvas(n.size * 0.5))
                .unwrap_or_default();
            world.write_message(NodesPanelCommand::AddComment {
                at: (at.x, at.y),
                size: (200.0, 100.0),
                text: "Note".into(),
            });
        }
        GraphTabCmd::PinNode => {
            let pinned = world.resource::<GraphPreviews>().sphere_node.is_some();
            let node = if pinned {
                None
            } else {
                world
                    .resource::<GraphEditor>()
                    .current()
                    .and_then(|s| s.selection.nodes.iter().next().cloned())
            };
            world.write_message(PreviewCommand::PreviewNode { node });
        }
    }
}

/// Counts down the wait for a commit, then runs what waited.
pub fn tick(world: &mut World) {
    let Some((n, cmd)) = world.resource_mut::<GraphTab>().waiting.take() else {
        return;
    };
    if n <= 1 {
        world.write_message(cmd);
    } else {
        world.resource_mut::<GraphTab>().waiting = Some((n - 1, cmd));
    }
}

// ---- the tab follows the world ---------------------------------------------------------------

/// Once a frame: the canvas is active only while the tab is in a view (and Prism's own workspace
/// canvas is not: two active canvases would both answer the keys), the picture is put in, the
/// preview is woken when the graph changed, the chips show what the preview is, and the status
/// says how the graph compiled.
pub fn sync(world: &mut World) {
    let (root, canvas) = {
        let t = world.resource::<GraphTab>();
        (t.root, t.canvas)
    };
    let (Some(root), Some(canvas)) = (root, canvas) else {
        world.resource_mut::<GraphTab>().shown = false;
        return;
    };
    let attached = world.get::<ChildOf>(root).is_some();
    // Prism's own workspace canvas, when something opened it: two active canvases would both
    // answer the keys, so the tab gives way (its view is remembered)
    let other_active = world
        .query::<(Entity, &NodeCanvas)>()
        .iter(world)
        .any(|(e, c)| e != canvas && c.active && !c.read_only);
    let visible = attached
        && world
            .get::<Node>(root)
            .is_some_and(|n| n.display != Display::None);
    let mut active = visible && !other_active;
    if let Some(mut c) = world.get_mut::<NodeCanvas>(canvas) {
        // No boxes (the session closed or is reloading): Prism's minimap keeps its cached
        // bounds and would write an empty storage buffer, which wgpu rejects (a Prism ask), so
        // the canvas rests until the graph is back.
        active &= !c.boxes.is_empty() || !c.minimap.shown;
        if c.active != active {
            c.active = active;
        }
    }
    world.resource_mut::<GraphTab>().shown = visible;
    if !active {
        return;
    }

    // the picture
    let camera = world.resource::<MaterialPreview>().camera();
    let boxes: Vec<(Entity, bool)> = world
        .query_filtered::<(Entity, Option<&Children>), With<PreviewBox>>()
        .iter(world)
        .map(|(e, k)| (e, k.is_some_and(|k| !k.is_empty())))
        .collect();
    for (b, has) in boxes {
        if !has && let Some(camera) = camera {
            world.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                ViewportNode::new(camera),
                PreviewNode,
                ui::tid("studio.graph.preview.viewport"),
                ChildOf(b),
            ));
        }
    }
    let mp = world.resource::<MaterialPreview>();
    let (scene, light, bg) = (mp.scene, mp.light, mp.background);
    let pinned = world.resource::<GraphPreviews>().sphere_node.clone();
    let mut chips = world.query::<(
        &mut ChipButton,
        Option<&MeshChip>,
        Option<&LightChip>,
        Option<&BackgroundChip>,
        Option<&PinChip>,
    )>();
    for (mut chip, m, l, b, p) in chips.iter_mut(world) {
        let on = if let Some(m) = m {
            m.0 == scene
        } else if let Some(l) = l {
            l.0 == light
        } else if let Some(b) = b {
            b.0 == bg
        } else if p.is_some() {
            pinned.is_some()
        } else {
            continue;
        };
        if chip.on != on {
            chip.on = on;
        }
    }

    // a changed graph is a changed picture
    let (rev, status) = {
        let editor = world.resource::<GraphEditor>();
        match editor.current() {
            Some(s) => {
                let err = s
                    .diagnostics
                    .iter()
                    .find(|d| format!("{:?}", d.severity) == "Error")
                    .map(|d| d.message.clone());
                let status = match (&err, s.ok) {
                    (Some(e), _) => format!("error: {e} (the last good material stays)"),
                    (None, true) => format!(
                        "{} nodes · compiled in {:.1} ms",
                        s.graph.nodes.len(),
                        s.compile_ms
                    ),
                    (None, false) => "compiling…".to_string(),
                };
                (s.revision + s.compiles, status)
            }
            None => (0, "opening…".to_string()),
        }
    };
    let woke = world.resource::<GraphTab>().woke;
    if rev != woke {
        world.resource_mut::<GraphTab>().woke = rev;
        world.write_message(InspectorCommand::PreviewWake);
    }
    let mut s = world.query_filtered::<&mut Text, With<TabStatus>>();
    for mut t in s.iter_mut(world) {
        if t.0 != status {
            t.0.clone_from(&status);
        }
    }
    let text = match pinned {
        Some(n) => format!("Previewing node {n}"),
        None => "Final material".to_string(),
    };
    let mut cap = world.query_filtered::<&mut Text, With<PreviewCaption>>();
    for mut t in cap.iter_mut(world) {
        if t.0 != text {
            t.0.clone_from(&text);
        }
    }
}

/// The Properties page of a graph: the node's values are on the node, and the full inspector of a
/// node is Prism's, in its Nodes page.
pub fn properties(c: &mut Commands, theme: &PrismTheme, parent: Entity, _studio: &Studio) {
    ui::label(
        c,
        theme,
        parent,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        "Shader graph",
    );
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "A node's values are on the node. The inspector of the selected node is Prism's Nodes page.",
    );
    ui::button(
        c,
        theme,
        parent,
        "studio.graph.open_prism",
        "Open Prism's Nodes page",
        Some(Icon::Nodes),
        None,
        ButtonKind::Secondary,
        StudioCommand::ShowHostedPanel,
        true,
    );
}

/// What the scripted checks read.
pub mod support {
    use super::*;

    /// The tab's canvas.
    pub fn canvas(world: &World) -> Option<Entity> {
        world.resource::<GraphTab>().canvas
    }

    /// The tab is built, in a view, and not hidden.
    pub fn shown(world: &World) -> bool {
        world.resource::<GraphTab>().shown
    }

    /// The root of the tab.
    pub fn root(world: &World) -> Option<Entity> {
        world.resource::<GraphTab>().root
    }

    /// The status line.
    pub fn status(world: &mut World) -> String {
        world
            .query_filtered::<&Text, With<TabStatus>>()
            .iter(world)
            .next()
            .map(|t| t.0.clone())
            .unwrap_or_default()
    }

    /// Whether the picture has Prism's camera in it.
    pub fn has_picture(world: &mut World) -> bool {
        world
            .query_filtered::<(), (With<ViewportNode>, With<PreviewNode>)>()
            .iter(world)
            .count()
            > 0
    }

    /// Presses a chip of the preview by its tail (`mesh.cube`, `light.sun`, `bg.checker`).
    pub fn press(world: &mut World, which: &str) -> bool {
        let (kind, name) = which.split_once('.').unwrap_or((which, ""));
        let mut target = None;
        match kind {
            "mesh" => {
                for (e, c) in world.query::<(Entity, &MeshChip)>().iter(world) {
                    if c.0.label().to_lowercase() == name {
                        target = Some(e);
                    }
                }
            }
            "light" => {
                for (e, c) in world.query::<(Entity, &LightChip)>().iter(world) {
                    if c.0.label().to_lowercase() == name {
                        target = Some(e);
                    }
                }
            }
            "bg" => {
                for (e, c) in world.query::<(Entity, &BackgroundChip)>().iter(world) {
                    if c.0.label().to_lowercase() == name {
                        target = Some(e);
                    }
                }
            }
            _ => {}
        }
        let Some(e) = target else { return false };
        world.trigger(ValueChange {
            source: e,
            value: true,
            is_final: true,
        });
        true
    }
}
