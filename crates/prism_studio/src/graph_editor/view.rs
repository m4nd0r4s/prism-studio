//! The graph editor's tab (I7).
//!
//! ```text
//! ┌ toolbar: [+ Node] [Fit] [Delete]   name · Surface · 7 nodes · 6 wires ─────────────────────┐
//! ├ canvas ───────────────────────────────────────────────────────────┬ Preview ───────────────┤
//! │   ┌ Time ────┐        ┌ Mul ─────┐         ┌ Surface output ┐     │   (the I5 sphere,       │
//! │   │      out ●━━━━━━● a          │         │ ● color        │     │    live)                │
//! │   └──────────┘      │ b   2.0 out ●━━━━━━━━●                │     │ Problems                │
//! │                     └──────────┘          └────────────────┘     │                         │
//! └───────────────────────────────────────────────────────────────────┴─────────────────────────┘
//! ```
//!
//! The canvas is a clipped area with one container ("the world") that is moved to pan; a node is
//! a box at its canvas position times the zoom, its wires are [`spawn_flow_wire`] curves in a layer
//! under the boxes. Dragging a node moves its box and redraws the wires; the document changes
//! when the drag ends. A drag from a pin draws a wire under the pointer and connects on the pin
//! it is dropped on, checked with Prism's type rules (a refusal says why). Wheel zooms around the
//! pointer, a drag on the background pans, `Delete` deletes, a right click or `+ Node` opens
//! the searchable menu of every node the graph can add.
//!
//! Every change is a text edit of the document ([`super::model`]), so the canvas is built again
//! from the text after it, and undo and redo are the document's.

use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input_focus::InputFocus;
use bevy::picking::events::{
    PointerClick, PointerDrag, PointerDragDrop, PointerDragEnd, PointerDragStart, PointerPress,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::ui_widgets::ValueChange;
use bevy::window::PrimaryWindow;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::flow_wire::{FlowWireMaterial, spawn_flow_wire};
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, NotesChanged, NumberSpec, spawn_notes_field, spawn_number_field,
};
use bevy_prism::inspector::widgets::node_canvas::geom;
use prism_studio_core::graph_edit::{self as ge, HEAD_H, NODE_W, NodeBox, ROW_H, Snapshot};

use super::model::GraphCmd;
use crate::commands::StudioCommand;
use crate::model::{Studio, ViewMode};
use crate::ui;

/// The clipped area the nodes are drawn in.
#[derive(Component)]
pub struct Canvas;

/// The container the pan moves.
#[derive(Component)]
pub struct GraphWorld;

/// The layer of wires, under the boxes.
#[derive(Component)]
pub struct WireLayer;

/// A node's box.
#[derive(Component, Clone, Debug)]
pub struct NodeEnt {
    pub id: String,
    /// Its canvas position when the canvas was built.
    pub at: Vec2,
}

/// A pin: the dot a wire starts or ends on.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct PinEnt {
    pub node: String,
    pub port: String,
    pub input: bool,
    /// A wire feeds it (an input).
    pub wired: bool,
    /// Where the dot's centre is in the world container.
    pub center: Vec2,
}

/// The add-node menu.
#[derive(Component)]
pub struct Menu;

/// The menu's search field.
#[derive(Component)]
pub struct MenuField;

/// The menu's list of results.
#[derive(Component)]
pub struct MenuList;

/// A number field of Properties: the constant it sets.
#[derive(Component, Clone, Debug)]
pub struct ValueCtl {
    pub id: String,
    pub inp: String,
}

/// What a pointer is doing on the canvas right now (it is not part of the document).
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct Gesture {
    /// Nodes being dragged and how far (canvas px).
    pub moving: Option<(Vec<String>, Vec2)>,
    /// A wire being dragged from a pin: the pin, and the pointer in world coordinates.
    pub wire: Option<(PinEnt, Vec2)>,
}

/// What the menu's list shows the results of.
#[derive(Component)]
struct ListQuery(String);

/// The keys of the results the menu lists now, best first.
#[derive(Resource, Default)]
pub struct MenuHits(pub Vec<String>);

/// Registers the tab's observers and systems.
pub fn plugin(app: &mut App) {
    app.init_resource::<Gesture>()
        .init_resource::<MenuHits>()
        .add_observer(on_press)
        .add_observer(on_drag)
        .add_observer(on_drag_end)
        .add_observer(on_pin_start)
        .add_observer(on_pin_drop)
        .add_observer(on_click)
        .add_observer(on_field)
        .add_observer(on_value)
        .add_systems(
            Update,
            (
                measure_and_pan,
                draw_wires,
                wheel,
                keys,
                menu_results,
                menu_keys,
                paint_selection,
            )
                .chain(),
        );
}

// ---- geometry -------------------------------------------------------------------------------------

/// The pin dot's side, px (not zoomed: a pin stays easy to hit).
const DOT: f32 = 14.0;
/// The padding between a box's edge and its dot.
const EDGE: f32 = 2.0;

/// The centre of a pin in the world container.
fn pin_center(b: &NodeBox, at: Vec2, z: f32, port: &str, input: bool) -> Option<Vec2> {
    let i = if input {
        b.ins.iter().position(|p| p.name == port)?
    } else {
        b.outs.iter().position(|p| p.name == port)?
    };
    let y = (at.y + HEAD_H + ROW_H * (i as f32 + 0.5)) * z;
    let x = if input {
        at.x * z + EDGE + DOT * 0.5
    } else {
        (at.x + NODE_W) * z - EDGE - DOT * 0.5
    };
    Some(Vec2::new(x, y))
}

// ---- the build ------------------------------------------------------------------------------------

/// Builds the graph editor of the active shader graph into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(rel) = studio.graph_doc() else {
        return;
    };
    let host = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(440.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            ui::tid("studio.graph"),
            ChildOf(parent),
        ))
        .id();
    let snap = match studio.graph_snapshot() {
        Some(Ok(s)) => s,
        Some(Err(e)) => {
            let body = c
                .spawn((
                    Node {
                        padding: UiRect::all(Val::Px(14.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        ..default()
                    },
                    ui::tid("studio.graph.error"),
                    ChildOf(host),
                ))
                .id();
            ui::label(
                c,
                theme,
                body,
                TextRole::Body,
                token::STATUS_ERROR,
                format!("This graph does not read: {e}"),
            );
            ui::label(
                c,
                theme,
                body,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "Fix it in the Text view; the editor comes back when it reads.",
            );
            return;
        }
        None => return,
    };
    toolbar(c, theme, host, studio, &snap);
    let row = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(400.0),
                ..default()
            },
            ChildOf(host),
        ))
        .id();
    canvas(c, theme, row, studio, &snap);
    side(c, theme, row, studio, &rel, &snap);
}

fn toolbar(c: &mut Commands, theme: &PrismTheme, host: Entity, studio: &Studio, snap: &Snapshot) {
    let bar = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            ui::tid("studio.graph.toolbar"),
            ChildOf(host),
        ))
        .id();
    let g = &studio.graph_state;
    ui::button(
        c,
        theme,
        bar,
        "studio.graph.add",
        "Node",
        Some(Icon::Plus),
        None,
        if g.menu.is_some() {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Graph(GraphCmd::Menu(Some(None))),
        true,
    );
    ui::button(
        c,
        theme,
        bar,
        "studio.graph.fit",
        "Fit",
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Graph(GraphCmd::Fit),
        true,
    );
    ui::button(
        c,
        theme,
        bar,
        "studio.graph.delete",
        "Delete",
        Some(Icon::Trash),
        None,
        ButtonKind::Ghost,
        StudioCommand::Graph(GraphCmd::Delete),
        true,
    );
    let wires = snap.wires.len();
    ui::label(
        c,
        theme,
        bar,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!(
            "{} · {} · {} node{} · {} wire{}",
            snap.name,
            snap.kind,
            snap.nodes.len(),
            if snap.nodes.len() == 1 { "" } else { "s" },
            wires,
            if wires == 1 { "" } else { "s" },
        ),
    );
    if let Some(n) = &g.notice {
        let l = ui::label(c, theme, bar, TextRole::Caption, token::STATUS_ERROR, n);
        c.entity(l).insert(ui::tid("studio.graph.notice"));
    }
}

fn canvas(c: &mut Commands, theme: &PrismTheme, row: Entity, studio: &Studio, snap: &Snapshot) {
    let g = &studio.graph_state;
    let z = g.zoom();
    let canvas = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(200.0),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_CANVAS)),
            Canvas,
            ui::tid("studio.graph.canvas"),
            ChildOf(row),
        ))
        .id();
    let world = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(g.pan.x),
                top: Val::Px(g.pan.y),
                width: Val::Px(1.0),
                height: Val::Px(1.0),
                ..default()
            },
            GraphWorld,
            ChildOf(canvas),
        ))
        .id();
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        WireLayer,
        ChildOf(world),
    ));
    for n in &snap.nodes {
        node_box(c, theme, world, g, snap, n, z);
    }
    if g.menu.is_some() {
        menu(c, theme, canvas, g);
    }
}

fn node_box(
    c: &mut Commands,
    theme: &PrismTheme,
    world: Entity,
    g: &super::model::GraphState,
    snap: &Snapshot,
    n: &NodeBox,
    z: f32,
) {
    let selected = g.sel.contains(&n.id);
    let at = Vec2::new(n.at.0, n.at.1);
    let rows = n.ins.len().max(n.outs.len()).max(1);
    let b = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(at.x * z),
                top: Val::Px(at.y * z),
                width: Val::Px(NODE_W * z),
                height: Val::Px(ge::node_height(n) * z),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(6.0 * z)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            BorderColor::all(theme.color(if selected {
                token::ACCENT_GRAPH
            } else {
                token::BORDER_DEFAULT
            })),
            NodeEnt {
                id: n.id.clone(),
                at,
            },
            ui::tid(format!("studio.graph.node.{}", n.id)),
            ChildOf(world),
        ))
        .id();
    // the title
    let head = c
        .spawn((
            Node {
                height: Val::Px(HEAD_H * z),
                padding: UiRect::horizontal(Val::Px(8.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(if n.error.is_some() {
                token::STATUS_ERROR
            } else {
                token::ACCENT_GRAPH_DIM
            })),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(b),
        ))
        .id();
    ui::label(
        c,
        theme,
        head,
        TextRole::Small,
        if n.mute {
            token::TEXT_DISABLED
        } else {
            token::TEXT_PRIMARY
        },
        &n.title,
    );
    if n.title != n.op {
        ui::label(
            c,
            theme,
            head,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            &n.op,
        );
    }
    // the pins
    for i in 0..rows {
        let r = c
            .spawn((
                Node {
                    height: Val::Px(ROW_H * z),
                    padding: UiRect::horizontal(Val::Px(EDGE)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    flex_shrink: 0.0,
                    ..default()
                },
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(b),
            ))
            .id();
        let left = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(r),
            ))
            .id();
        if let Some(p) = n.ins.get(i) {
            let center = pin_center(n, at, z, &p.name, true).unwrap_or_default();
            dot(
                c,
                theme,
                left,
                PinEnt {
                    node: n.id.clone(),
                    port: p.name.clone(),
                    input: true,
                    wired: p.wired,
                    center,
                },
                if p.wired {
                    theme.color(token::ACCENT_GRAPH)
                } else {
                    theme.color(token::TEXT_TERTIARY)
                },
            );
            if z >= 0.7 {
                let text = match &p.value {
                    Some(v) if !p.wired => format!("{}  {v}", p.name),
                    _ => p.name.clone(),
                };
                ui::label(
                    c,
                    theme,
                    left,
                    TextRole::Caption,
                    token::TEXT_SECONDARY,
                    text,
                );
            }
        }
        let right = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(r),
            ))
            .id();
        if let Some(p) = n.outs.get(i) {
            if z >= 0.7 {
                let text = match p.ty {
                    Some(t) => format!("{} {}", p.name, ge::short_ty(t)),
                    None => p.name.clone(),
                };
                ui::label(
                    c,
                    theme,
                    right,
                    TextRole::Caption,
                    token::TEXT_SECONDARY,
                    text,
                );
            }
            let center = pin_center(n, at, z, &p.name, false).unwrap_or_default();
            let used = snap
                .wires
                .iter()
                .any(|w| w.from == n.id && w.from_port == p.name);
            dot(
                c,
                theme,
                right,
                PinEnt {
                    node: n.id.clone(),
                    port: p.name.clone(),
                    input: false,
                    wired: used,
                    center,
                },
                theme.color(token::ACCENT_GRAPH),
            );
        }
    }
}

fn dot(c: &mut Commands, theme: &PrismTheme, parent: Entity, pin: PinEnt, color: Color) {
    let id = format!(
        "studio.graph.pin.{}.{}.{}",
        pin.node,
        if pin.input { "in" } else { "out" },
        pin.port
    );
    c.spawn((
        Node {
            width: Val::Px(DOT),
            height: Val::Px(DOT),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.0,
            ..default()
        },
        pin,
        ui::tid(id),
        ChildOf(parent),
    ))
    .with_children(|d| {
        d.spawn((
            Node {
                width: Val::Px(8.0),
                height: Val::Px(8.0),
                border_radius: BorderRadius::MAX,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(color),
            BorderColor::all(theme.color(token::SURFACE_CANVAS)),
            Pickable::IGNORE,
        ));
    });
}

fn menu(c: &mut Commands, theme: &PrismTheme, canvas: Entity, g: &super::model::GraphState) {
    let m = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                top: Val::Px(12.0),
                width: Val::Px(320.0),
                max_height: Val::Percent(90.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(8.0)),
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_FLOAT)),
            BorderColor::all(theme.color(token::BORDER_STRONG)),
            Menu,
            ui::tid("studio.graph.menu"),
            ChildOf(canvas),
        ))
        .id();
    ui::label(
        c,
        theme,
        m,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Add a node: type to search, Enter adds the first, Esc closes",
    );
    let f = spawn_notes_field(c, theme, m, "studio.graph.menu.search", &g.query, 1.0);
    c.entity(f).insert(MenuField);
    c.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(1.0),
            overflow: Overflow::scroll_y(),
            min_height: Val::Px(0.0),
            ..default()
        },
        bevy::ui_widgets::ScrollArea,
        MenuList,
        ui::tid("studio.graph.menu.list"),
        ChildOf(m),
    ));
}

fn side(
    c: &mut Commands,
    theme: &PrismTheme,
    row: Entity,
    studio: &Studio,
    rel: &str,
    snap: &Snapshot,
) {
    let col = c
        .spawn((
            Node {
                width: Val::Px(250.0),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(10.0)),
                row_gap: Val::Px(6.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            bevy::ui_widgets::ScrollArea,
            ui::tid("studio.graph.side"),
            ChildOf(row),
        ))
        .id();
    ui::label(
        c,
        theme,
        col,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        "Preview",
    );
    if let Some(path) = crate::data_model::asset_of(studio, rel) {
        crate::assets_ui::build_large_as(
            c,
            theme,
            col,
            &path,
            prism_studio_core::previews::How::Material,
        );
    }
    let col2 = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            ui::tid("studio.graph.problems"),
            ChildOf(col),
        ))
        .id();
    ui::label(
        c,
        theme,
        col2,
        TextRole::BodyStrong,
        if snap.problems.is_empty() {
            token::TEXT_PRIMARY
        } else {
            token::STATUS_ERROR
        },
        if snap.problems.is_empty() {
            "No problems".to_string()
        } else {
            format!("Problems ({})", snap.problems.len())
        },
    );
    for p in snap.problems.iter().take(8) {
        c.spawn((
            Text::new(p.clone()),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            ChildOf(col2),
        ));
    }
}

// ---- Properties ----------------------------------------------------------------------------------

/// Properties of the graph editor: the selected node (its inputs as number fields, its outputs), or
/// the graph's summary.
pub fn properties(c: &mut Commands, theme: &PrismTheme, scroll: Entity, studio: &Studio) {
    let Some(Ok(snap)) = studio.graph_snapshot() else {
        return;
    };
    let g = &studio.graph_state;
    let node = g.primary().and_then(|id| snap.node(id));
    let Some(n) = node else {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            snap.name.clone(),
        );
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!(
                "{} graph \u{b7} {} nodes \u{b7} {} wires. Select a node to edit its inputs.",
                snap.kind,
                snap.nodes.len(),
                snap.wires.len()
            ),
        );
        return;
    };
    ui::label(
        c,
        theme,
        scroll,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        n.title.clone(),
    );
    let l = ui::label(
        c,
        theme,
        scroll,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("{} \u{b7} {}", n.op, n.id),
    );
    c.entity(l).insert(ui::tid("studio.graph.props.id"));
    if let Some(e) = &n.error {
        ui::label(c, theme, scroll, TextRole::Caption, token::STATUS_ERROR, e);
    }
    if let Some(v) = n.konst {
        field_row(c, theme, scroll, "value", &n.id, "", v);
    }
    if !n.ins.is_empty() {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "INPUTS",
        );
    }
    for p in &n.ins {
        if p.wired {
            let from = snap
                .wires
                .iter()
                .find(|w| w.to == n.id && w.to_port == p.name)
                .map_or(String::new(), |w| format!("{}.{}", w.from, w.from_port));
            let r = c
                .spawn((
                    Node {
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                    ChildOf(scroll),
                ))
                .id();
            ui::label(
                c,
                theme,
                r,
                TextRole::Caption,
                token::TEXT_SECONDARY,
                &p.name,
            );
            ui::label(
                c,
                theme,
                r,
                TextRole::Caption,
                token::ACCENT_GRAPH,
                format!("\u{2190} {from}"),
            );
        } else {
            let v = p
                .value
                .as_deref()
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
            field_row(c, theme, scroll, &p.name, &n.id, &p.name, v);
        }
    }
    if !n.outs.is_empty() {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "OUTPUTS",
        );
    }
    for p in &n.outs {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            match p.ty {
                Some(t) => format!("{} \u{b7} {}", p.name, ge::short_ty(t)),
                None => p.name.clone(),
            },
        );
    }
}

fn field_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    name: &str,
    id: &str,
    inp: &str,
    v: f32,
) {
    let r = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    ui::label(c, theme, r, TextRole::Caption, token::TEXT_SECONDARY, name);
    let f = spawn_number_field(
        c,
        theme,
        r,
        format!("studio.graph.props.{id}.{name}"),
        NumberSpec {
            step: Some(0.1),
            precision: 3,
            pillar: Pillar::Materials,
            default: Some(0.0),
            ..default()
        },
        v,
    );
    c.entity(f).insert(ValueCtl {
        id: id.to_string(),
        inp: inp.to_string(),
    });
}

fn on_value(
    ev: On<ValueChange<f32>>,
    ctl: Query<&ValueCtl>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctl.get(ev.source) else { return };
    out.write(StudioCommand::Graph(GraphCmd::SetValue {
        id: c.id.clone(),
        inp: c.inp.clone(),
        value: ev.value,
    }));
}

// ---- the pointer ---------------------------------------------------------------------------------

/// The canvas and its world: a press or drag there is on the background.
type CanvasQ<'w, 's> = Query<'w, 's, (), Or<(With<Canvas>, With<GraphWorld>)>>;

/// A press on a box selects it; on the background it selects nothing.
fn on_press(
    ev: On<PointerPress>,
    nodes: Query<&NodeEnt>,
    canvases: CanvasQ,
    keys: Res<ButtonInput<KeyCode>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let t = ev.event_target();
    if let Ok(n) = nodes.get(t) {
        let extend = keys.any_pressed([
            KeyCode::ShiftLeft,
            KeyCode::ShiftRight,
            KeyCode::SuperLeft,
            KeyCode::ControlLeft,
        ]);
        out.write(StudioCommand::Graph(GraphCmd::Select {
            id: Some(n.id.clone()),
            extend,
        }));
    } else if canvases.contains(t) && t == ev.original_event_target() {
        out.write(StudioCommand::Graph(GraphCmd::Select {
            id: None,
            extend: false,
        }));
    }
}

/// A drag on a box moves it (and the selection it is in), on a pin pulls a wire, on the
/// background pans.
#[allow(clippy::too_many_arguments)]
fn on_drag(
    ev: On<PointerDrag>,
    nodes: Query<&NodeEnt>,
    pins: Query<&PinEnt>,
    canvases: CanvasQ,
    studio: Res<Studio>,
    scale: Res<UiScale>,
    mut gesture: ResMut<Gesture>,
    mut boxes: Query<(&NodeEnt, &mut Node)>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let s = scale.0.max(0.01);
    let t = ev.event_target();
    let original = ev.original_event_target();
    if let Ok(p) = pins.get(original) {
        // a wire from the pin it started on
        if t == original
            && let Some((_, to)) = &mut gesture.wire
        {
            *to = p.center + ev.distance / s;
        }
        return;
    }
    if let Ok(n) = nodes.get(t) {
        let z = studio.graph_state.zoom();
        let moving = match &gesture.moving {
            Some((ids, _)) => ids.clone(),
            None => {
                if !crate::drag::is_drag(ev.distance / s) {
                    return;
                }
                let sel = &studio.graph_state.sel;
                if sel.contains(&n.id) {
                    sel.clone()
                } else {
                    vec![n.id.clone()]
                }
            }
        };
        let offset = ev.distance / s / z;
        for (b, mut node) in &mut boxes {
            if moving.contains(&b.id) {
                node.left = Val::Px((b.at.x + offset.x) * z);
                node.top = Val::Px((b.at.y + offset.y) * z);
            }
        }
        gesture.moving = Some((moving, offset));
    } else if canvases.contains(t) && t == original {
        out.write(StudioCommand::Graph(GraphCmd::Pan(ev.delta / s)));
    }
}

fn on_drag_end(
    ev: On<PointerDragEnd>,
    nodes: Query<&NodeEnt>,
    pins: Query<&PinEnt>,
    mut gesture: ResMut<Gesture>,
    mut out: MessageWriter<StudioCommand>,
) {
    if pins.contains(ev.original_event_target()) {
        gesture.wire = None;
        return;
    }
    if !nodes.contains(ev.event_target()) {
        return;
    }
    let Some((ids, offset)) = gesture.moving.take() else {
        return;
    };
    let moves: Vec<(String, (f32, f32))> = nodes
        .iter()
        .filter(|n| ids.contains(&n.id))
        .map(|n| {
            let p = Vec2::new(geom::snap(n.at.x + offset.x), geom::snap(n.at.y + offset.y));
            (n.id.clone(), (p.x, p.y))
        })
        .collect();
    if !moves.is_empty() && offset != Vec2::ZERO {
        out.write(StudioCommand::Graph(GraphCmd::Move(moves)));
    }
}

fn on_pin_start(ev: On<PointerDragStart>, pins: Query<&PinEnt>, mut gesture: ResMut<Gesture>) {
    if let Ok(p) = pins.get(ev.event_target()) {
        gesture.wire = Some((p.clone(), p.center));
    }
}

/// A wire dropped on a pin of the other kind connects them.
fn on_pin_drop(
    ev: On<PointerDragDrop>,
    pins: Query<&PinEnt>,
    mut out: MessageWriter<StudioCommand>,
) {
    let (Ok(a), Ok(b)) = (pins.get(ev.dropped), pins.get(ev.event_target())) else {
        return;
    };
    if a.input == b.input {
        return;
    }
    let (from, to) = if a.input { (b, a) } else { (a, b) };
    out.write(StudioCommand::Graph(GraphCmd::Connect {
        from: from.node.clone(),
        out: from.port.clone(),
        to: to.node.clone(),
        inp: to.port.clone(),
    }));
}

/// A click on a wired input cuts its wire; a right click on the background opens the menu there.
fn on_click(
    ev: On<PointerClick>,
    pins: Query<&PinEnt>,
    canvases: Query<(&ComputedNode, &UiGlobalTransform), With<Canvas>>,
    studio: Res<Studio>,
    mut gesture: ResMut<Gesture>,
    mut out: MessageWriter<StudioCommand>,
) {
    let t = ev.event_target();
    if ev.button == PointerButton::Primary {
        if let Ok(p) = pins.get(t)
            && p.input
            && p.wired
        {
            if gesture.wire.take().is_some() {
                return;
            }
            out.write(StudioCommand::Graph(GraphCmd::Disconnect {
                to: p.node.clone(),
                inp: p.port.clone(),
            }));
        }
    } else if ev.button == PointerButton::Secondary
        && let Ok((c, tr)) = canvases.get(t)
        && ev.original_event_target() == t
    {
        let r = screen_rect(c, tr);
        let g = &studio.graph_state;
        let p = geom::to_canvas(ev.pointer.position - r.min, g.zoom(), g.pan);
        out.write(StudioCommand::Graph(GraphCmd::Menu(Some(Some((p.x, p.y))))));
    }
}

fn on_field(ev: On<NotesChanged>, fields: Query<(), With<MenuField>>, mut studio: ResMut<Studio>) {
    if fields.contains(ev.entity) {
        let t: String = ev.text.replace(['\n', '\r'], "");
        studio.bypass_change_detection().graph_state.query = t;
    }
}

// ---- systems -------------------------------------------------------------------------------------

fn showing(studio: &Studio) -> bool {
    studio.view.mode == ViewMode::Graph && studio.graph_doc().is_some()
}

/// Keeps the world container where the pan says, measures the canvas and fits the view the first
/// time a graph shows.
fn measure_and_pan(
    mut studio: ResMut<Studio>,
    canvases: Query<(&ComputedNode, &UiGlobalTransform), With<Canvas>>,
    mut worlds: Query<&mut Node, With<GraphWorld>>,
) {
    if !showing(&studio) {
        return;
    }
    let pan = studio.graph_state.pan;
    for mut n in &mut worlds {
        if n.left != Val::Px(pan.x) || n.top != Val::Px(pan.y) {
            n.left = Val::Px(pan.x);
            n.top = Val::Px(pan.y);
        }
    }
    let Some((c, t)) = canvases.iter().next() else {
        return;
    };
    let size = screen_rect(c, t).size();
    if size.x < 50.0 || size.y < 50.0 {
        return;
    }
    if (studio.graph_state.view - size).length() > 0.5 {
        studio.bypass_change_detection().graph_state.view = size;
    }
    if let Some(rel) = studio.graph_doc()
        && studio.graph_state.fitted.as_deref() != Some(rel.as_str())
    {
        studio.graph_state.fitted = Some(rel);
        studio.graph_fit();
    }
}

/// Draws the wires of the graph and the one being pulled.
#[allow(clippy::too_many_arguments)]
fn draw_wires(
    mut commands: Commands,
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
    gesture: Res<Gesture>,
    layers: Query<(Entity, Option<&Children>), With<WireLayer>>,
    mut materials: ResMut<Assets<FlowWireMaterial>>,
    mut last: Local<Option<(Entity, u64, u32, Gesture)>>,
    mut cache: Local<Option<(u64, Snapshot)>>,
) {
    if !showing(&studio) {
        return;
    }
    let Some((layer, kids)) = layers.iter().next() else {
        return;
    };
    let g = &studio.graph_state;
    let key = (layer, g.rev, g.zoom().to_bits(), gesture.clone());
    if last.as_ref() == Some(&key) {
        return;
    }
    *last = Some(key);
    if cache.as_ref().is_none_or(|(rev, _)| *rev != g.rev) {
        match studio.graph_snapshot() {
            Some(Ok(s)) => *cache = Some((g.rev, s)),
            _ => return,
        }
    }
    let Some((_, snap)) = cache.as_ref() else {
        return;
    };
    for k in kids.into_iter().flatten() {
        commands.entity(*k).despawn();
    }
    let z = g.zoom();
    let moved = |id: &str, at: Vec2| -> Vec2 {
        match &gesture.moving {
            Some((ids, off)) if ids.iter().any(|i| i == id) => at + *off,
            _ => at,
        }
    };
    for w in &snap.wires {
        let (Some(a), Some(b)) = (snap.node(&w.from), snap.node(&w.to)) else {
            continue;
        };
        let (Some(from), Some(to)) = (
            pin_center(
                a,
                moved(&a.id, Vec2::new(a.at.0, a.at.1)),
                z,
                &w.from_port,
                false,
            ),
            pin_center(
                b,
                moved(&b.id, Vec2::new(b.at.0, b.at.1)),
                z,
                &w.to_port,
                true,
            ),
        ) else {
            continue;
        };
        let color = if w.ok {
            theme.color(token::ACCENT_GRAPH)
        } else {
            theme.color(token::STATUS_ERROR)
        };
        spawn_flow_wire(&mut commands, &mut materials, layer, from, to, color, false);
    }
    if let Some((pin, to)) = &gesture.wire {
        let (from, to) = if pin.input {
            (*to, pin.center)
        } else {
            (pin.center, *to)
        };
        spawn_flow_wire(
            &mut commands,
            &mut materials,
            layer,
            from,
            to,
            theme.color(token::ACCENT_GRAPH_STRONG),
            true,
        );
    }
}

/// The wheel zooms around the pointer, over the canvas.
fn wheel(
    mut events: MessageReader<MouseWheel>,
    studio: Res<Studio>,
    window: Query<&Window, With<PrimaryWindow>>,
    canvases: Query<(&ComputedNode, &UiGlobalTransform), With<Canvas>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if !showing(&studio) {
        events.clear();
        return;
    }
    let Some(cursor) = window.iter().next().and_then(Window::cursor_position) else {
        events.clear();
        return;
    };
    let Some((c, t)) = canvases.iter().next() else {
        events.clear();
        return;
    };
    let r = screen_rect(c, t);
    for e in events.read() {
        if !r.contains(cursor) {
            continue;
        }
        let step = match e.unit {
            MouseScrollUnit::Line => e.y * 0.1,
            MouseScrollUnit::Pixel => e.y / 400.0,
        };
        if step != 0.0 {
            out.write(StudioCommand::Graph(GraphCmd::Zoom {
                factor: 1.0 + step,
                at: cursor - r.min,
            }));
        }
    }
}

/// `Delete` deletes the selection when no text field has the focus.
fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    studio: Res<Studio>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    if !showing(&studio) || studio.graph_state.menu.is_some() || studio.graph_state.sel.is_empty() {
        return;
    }
    if focus
        .and_then(|f| f.get())
        .is_some_and(|e| editables.contains(e))
    {
        return;
    }
    if keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace]) {
        out.write(StudioCommand::Graph(GraphCmd::Delete));
    }
}

/// The menu's results follow its text.
fn menu_results(world: &mut World) {
    let list: Option<Entity> = world
        .query_filtered::<Entity, With<MenuList>>()
        .iter(world)
        .next();
    let Some(list) = list else { return };
    let query = world.resource::<Studio>().graph_state.query.clone();
    let shown = world.get::<ListQuery>(list).map(|q| q.0.clone());
    if shown.as_deref() == Some(query.as_str()) {
        return;
    }
    let hits: Vec<(String, String, String)> = {
        let studio = world.resource::<Studio>();
        let Some(Ok(g)) = studio.graph() else { return };
        let items = ge::palette(&g, &studio.graph_state.know);
        ge::search(&items, &query)
            .into_iter()
            .take(30)
            .map(|i| {
                (
                    items[i].key.clone(),
                    items[i].title.clone(),
                    items[i].category.clone(),
                )
            })
            .collect()
    };
    let kids: Vec<Entity> = world
        .get::<Children>(list)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    world.entity_mut(list).insert(ListQuery(query));
    world.insert_resource(MenuHits(hits.iter().map(|h| h.0.clone()).collect()));
    ui::build(world, |c, theme| {
        for (key, title, cat) in &hits {
            let r = ui::clickable_row(
                c,
                theme,
                list,
                Node {
                    height: Val::Px(24.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    flex_shrink: 0.0,
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    ..default()
                },
                StudioCommand::Graph(GraphCmd::Add { key: key.clone() }),
            );
            c.entity(r)
                .insert(ui::tid(format!("studio.graph.menu.item.{key}")));
            ui::label(c, theme, r, TextRole::Small, token::TEXT_PRIMARY, title);
            ui::label(c, theme, r, TextRole::Caption, token::TEXT_TERTIARY, cat);
        }
        if hits.is_empty() {
            ui::label(
                c,
                theme,
                list,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "No node matches",
            );
        }
    });
}

/// `Enter` adds the menu's first result, `Esc` closes it.
fn menu_keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    studio: Res<Studio>,
    hits: Res<MenuHits>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    if !showing(&studio) || studio.graph_state.menu.is_none() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        out.write(StudioCommand::Graph(GraphCmd::Menu(None)));
    } else if keys.just_pressed(KeyCode::Enter)
        && let Some(first) = hits.0.first().cloned()
    {
        out.write(StudioCommand::Graph(GraphCmd::Add { key: first }));
    }
}

/// The selected boxes' border: a selection does not rebuild the canvas (a press that selects must
/// not remove the box the pointer is dragging).
fn paint_selection(
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
    mut boxes: Query<(&NodeEnt, &mut BorderColor)>,
) {
    if !studio.is_changed() {
        return;
    }
    for (b, mut border) in &mut boxes {
        let want = BorderColor::all(theme.color(if studio.graph_state.sel.contains(&b.id) {
            token::ACCENT_GRAPH
        } else {
            token::BORDER_DEFAULT
        }));
        if *border != want {
            *border = want;
        }
    }
}
