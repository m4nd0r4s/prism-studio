//! The UI editor's tab (U2).
//!
//! ```text
//! ┌ [1280×720 ▾] W [1280] H [720]  − 100% + [Fit]  [Game ▾] [Safe] [Snap] ──────────────────────┐
//! │ palette  │ the canvas: the image of the document's own camera, the outlines   │ side panel  │
//! │ Panel    │ and handles over it                                                │ classes     │
//! │ Text     │                                                                    │ layout …    │
//! │ Button … │                                                                    │ controller  │
//! └──────────┴────────────────────────────────────────────────────────────────────┴─────────────┘
//! ```
//!
//! The tab is built with the document region; the toolbar, the palette and the side panel are
//! **regions of their own** that follow their counters, and the overlays on the canvas are
//! **persistent entities** the sync system moves each frame, so a drag is never killed by a rebuild.
//! The pointer reaches one node (the surface); [`input`] decides from the boxes the canvas laid out
//! what a press, a drag or a drop means, in the document's pixels.

use bevy::input::ButtonInput;
use bevy::picking::events::{
    PointerDrag, PointerDragDrop, PointerDragEnd, PointerDragOver, PointerDragStart, PointerMove,
    PointerOut, PointerPress, PointerRelease, PointerScroll,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::{ButtonKind, NumberSpec, Tooltip, spawn_number_field};
use prism_scene::ui::{self as sui, WidgetKind};
use prism_studio_core::ui_edit::{
    self, Edges, Handle, Rect, Side, drag_edge, drop_before, drop_target, hit_test, resize,
};

use super::canvas::CanvasWorld;
use super::model::{DropAt, DropHint, PaletteItem, UiCmd, UiDrag};
use super::panel;
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::scene_model::SceneCmd;
use crate::ui;
use crate::viewport::to_image_px;

// ---- components and messages --------------------------------------------------------------------

/// The node that takes the pointer: the whole stage.
#[derive(Component)]
pub struct UiSurface;

/// A part of the tab that is built again when its counter changes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiRegion {
    /// The toolbar.
    Bar,
    /// The palette.
    Palette,
    /// The side panel.
    Panel,
}

/// What a region was last built from.
#[derive(Component, Default)]
pub struct UiBuilt(pub String);

/// An entity drawn over the canvas.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum UiOverlay {
    /// The image of the document's camera.
    Image,
    /// The border of the document.
    Frame,
    /// The safe area.
    Safe,
    /// The outline of the widget under the pointer.
    Hover,
    /// The outline of the selection.
    Select,
    /// A handle of the selection that resizes it.
    Handle(Handle),
    /// The margin of the selection (a band).
    Margin(Side),
    /// The padding of the selection (a band).
    Padding(Side),
    /// A grip that drags a margin (`false`) or a padding (`true`) side.
    Grip(bool, Side),
    /// Where a drop would land.
    Hint,
    /// The rectangle of a marquee being dragged.
    Marquee,
    /// The outline of the n-th other widget of a multi-selection (the primary has [`UiOverlay::Select`]).
    Also(u8),
}

/// How many other selected widgets get an outline.
pub const ALSO: u8 = 16;

/// A palette entry that can be dragged onto the canvas or the hierarchy.
#[derive(Component, Clone, Debug)]
pub struct UiPaletteItem(pub PaletteItem);

/// The width or the height field of the toolbar.
#[derive(Component, Clone, Copy, Debug)]
pub struct SizeField(pub bool);

/// What the pointer did on the surface (logical pixels of the surface).
#[derive(Message, Clone, Debug)]
pub enum UiInput {
    /// A button went down.
    Press {
        /// Where.
        pos: Vec2,
        /// Which.
        button: PointerButton,
    },
    /// A drag moved.
    Drag {
        /// Where.
        pos: Vec2,
        /// By how much.
        delta: Vec2,
    },
    /// The button went up or the drag ended.
    Release {
        /// Where.
        pos: Vec2,
    },
    /// Something dragged from outside was dropped.
    Drop {
        /// Where.
        pos: Vec2,
    },
    /// The pointer moved over the surface (`dragging`: a drag from outside is over it).
    Hover {
        /// Where.
        pos: Vec2,
        /// A drag from outside.
        dragging: bool,
    },
    /// The pointer left.
    Leave,
    /// The wheel.
    Scroll {
        /// Where.
        pos: Vec2,
        /// Lines.
        amount: f32,
    },
}

/// Registers the tab.
pub fn plugin(app: &mut App) {
    app.add_message::<UiInput>()
        .add_observer(on_press)
        .add_observer(on_drag)
        .add_observer(on_release)
        .add_observer(on_drag_end)
        .add_observer(on_drop)
        .add_observer(on_move)
        .add_observer(on_drag_over)
        .add_observer(on_out)
        .add_observer(on_scroll)
        .add_observer(on_size)
        .add_observer(on_palette_start)
        .add_observer(on_palette_end)
        .add_systems(
            Update,
            (sync_regions, input, sync_overlay)
                .chain()
                .after(super::canvas::sync),
        );
}

// ---- pointer plumbing ---------------------------------------------------------------------------

type SurfaceQ<'w, 's> =
    Query<'w, 's, (&'static ComputedNode, &'static UiGlobalTransform), With<UiSurface>>;

fn local(q: &SurfaceQ, e: Entity, window: Vec2) -> Option<Vec2> {
    let (node, gt) = q.get(e).ok()?;
    let k = node.inverse_scale_factor();
    Some(to_image_px(window, gt.translation, node.size(), k) * k)
}

fn on_press(ev: On<PointerPress>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(UiInput::Press {
            pos,
            button: ev.button,
        });
    }
}

fn on_drag(ev: On<PointerDrag>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(UiInput::Drag {
            pos,
            delta: ev.delta,
        });
    }
}

fn on_release(ev: On<PointerRelease>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(UiInput::Release { pos });
    }
}

fn on_drag_end(ev: On<PointerDragEnd>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(UiInput::Release { pos });
    }
}

fn on_drop(ev: On<PointerDragDrop>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.event_target(), ev.pointer.position) {
        out.write(UiInput::Drop { pos });
    }
}

fn on_move(ev: On<PointerMove>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        out.write(UiInput::Hover {
            pos,
            dragging: false,
        });
    }
}

fn on_drag_over(ev: On<PointerDragOver>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.event_target(), ev.pointer.position) {
        out.write(UiInput::Hover {
            pos,
            dragging: true,
        });
    }
}

fn on_out(ev: On<PointerOut>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if q.contains(ev.entity) {
        out.write(UiInput::Leave);
    }
}

fn on_scroll(ev: On<PointerScroll>, q: SurfaceQ, mut out: MessageWriter<UiInput>) {
    if let Some(pos) = local(&q, ev.entity, ev.pointer.position) {
        let amount = match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y / 40.0,
        };
        out.write(UiInput::Scroll { pos, amount });
    }
}

fn on_palette_start(
    ev: On<PointerDragStart>,
    items: Query<&UiPaletteItem>,
    mut studio: ResMut<Studio>,
) {
    if let Ok(i) = items.get(ev.entity) {
        studio.ui.palette_drag = Some(i.0.clone());
    }
}

fn on_palette_end(
    ev: On<PointerDragEnd>,
    items: Query<&UiPaletteItem>,
    mut studio: ResMut<Studio>,
) {
    if items.contains(ev.entity) {
        studio.ui.palette_drag = None;
        studio.ui.hint = None;
    }
}

fn on_size(
    ev: On<ValueChange<f32>>,
    fields: Query<&SizeField>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    let c = studio.ui.canvas;
    let v = ev.value.round().max(1.0) as u32;
    out.write(StudioCommand::Ui(if f.0 {
        UiCmd::Size(v, c.h)
    } else {
        UiCmd::Size(c.w, v)
    }));
}

// ---- building -----------------------------------------------------------------------------------

/// Builds the tab into `parent` (the document region).
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, _studio: &Studio) {
    let host = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.ui"),
            ChildOf(parent),
        ))
        .id();
    c.spawn((
        Node {
            min_height: Val::Px(34.0),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(theme.color(token::SURFACE_RAISED)),
        UiRegion::Bar,
        UiBuilt::default(),
        ui::tid("studio.ui.bar"),
        ChildOf(host),
    ));
    let body = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                ..default()
            },
            ChildOf(host),
        ))
        .id();
    c.spawn((
        Node {
            width: Val::Px(168.0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(8.0)),
            row_gap: Val::Px(3.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(theme.color(token::SURFACE_BASE)),
        bevy::ui_widgets::ScrollArea,
        UiRegion::Palette,
        UiBuilt::default(),
        ui::tid("studio.ui.palette"),
        ChildOf(body),
    ));
    // the stage: the surface takes the pointer; the image and the overlays sit over it and ignore it
    let stage = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgb(0.1, 0.11, 0.13)),
            UiSurface,
            ui::tid("studio.ui.surface"),
            Name::new("studio.ui.surface"),
            ChildOf(body),
        ))
        .id();
    let overlay =
        |c: &mut Commands, kind: UiOverlay, name: String, border: f32, color: Color, fill: f32| {
            let mut e = c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    border: UiRect::all(Val::Px(border)),
                    ..default()
                },
                BorderColor::all(color),
                BackgroundColor(color.with_alpha(fill)),
                kind,
                inert(),
                ui::tid(format!("studio.ui.overlay.{name}")),
                Name::new(format!("studio.ui.overlay.{name}")),
                ChildOf(stage),
            ));
            if kind == UiOverlay::Image {
                e.insert(ImageNode::default());
            }
        };
    let blue = Color::srgb(0.38, 0.62, 1.0);
    let orange = Color::srgb(0.98, 0.6, 0.25);
    let green = Color::srgb(0.4, 0.8, 0.45);
    overlay(c, UiOverlay::Image, "image".into(), 0.0, Color::NONE, 0.0);
    overlay(
        c,
        UiOverlay::Frame,
        "frame".into(),
        1.0,
        Color::srgb(0.35, 0.37, 0.42),
        0.0,
    );
    overlay(
        c,
        UiOverlay::Safe,
        "safe".into(),
        1.0,
        Color::srgb(0.95, 0.8, 0.25),
        0.0,
    );
    for s in Side::ALL {
        overlay(
            c,
            UiOverlay::Margin(s),
            format!("margin.{}", s.field()),
            0.0,
            orange,
            0.35,
        );
        overlay(
            c,
            UiOverlay::Padding(s),
            format!("padding.{}", s.field()),
            0.0,
            green,
            0.35,
        );
    }
    overlay(
        c,
        UiOverlay::Hover,
        "hover".into(),
        1.0,
        blue.with_alpha(0.7),
        0.06,
    );
    overlay(c, UiOverlay::Select, "select".into(), 2.0, blue, 0.0);
    for n in 0..ALSO {
        overlay(
            c,
            UiOverlay::Also(n),
            format!("also.{n}"),
            1.0,
            blue.with_alpha(0.7),
            0.0,
        );
    }
    overlay(c, UiOverlay::Marquee, "marquee".into(), 1.0, blue, 0.12);
    overlay(
        c,
        UiOverlay::Hint,
        "hint".into(),
        2.0,
        Color::srgb(0.3, 0.9, 0.5),
        0.15,
    );
    for s in Side::ALL {
        overlay(
            c,
            UiOverlay::Grip(false, s),
            format!("grip.margin.{}", s.field()),
            1.0,
            orange,
            0.9,
        );
        overlay(
            c,
            UiOverlay::Grip(true, s),
            format!("grip.padding.{}", s.field()),
            1.0,
            green,
            0.9,
        );
    }
    for h in Handle::ALL {
        overlay(
            c,
            UiOverlay::Handle(h),
            format!("handle.{h:?}").to_lowercase(),
            1.0,
            blue,
            1.0,
        );
    }
    c.spawn((
        Text::new("wheel zoom \u{b7} middle drag or Space+drag pan"),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            bottom: Val::Px(8.0),
            ..default()
        },
        inert(),
        ChildOf(stage),
    ));
    c.spawn((
        Node {
            width: Val::Px(300.0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(8.0)),
            row_gap: Val::Px(2.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(theme.color(token::SURFACE_BASE)),
        bevy::ui_widgets::ScrollArea,
        UiRegion::Panel,
        UiBuilt::default(),
        ui::tid("studio.ui.panel"),
        ChildOf(body),
    ));
}

fn bar_key(s: &Studio) -> String {
    let c = s.ui.canvas;
    format!(
        "{}|{}x{}|{:.2}|{:?}|{}|{}|{}|{:?}",
        s.ui.revs.bar,
        c.w,
        c.h,
        c.zoom,
        s.ui.backdrop,
        s.ui.safe,
        s.ui.snap,
        s.ui.live,
        s.ui.preview
    )
}

fn panel_key(s: &Studio) -> String {
    format!(
        "{}|{:?}|{:?}|{}",
        s.ui.revs.panel,
        s.scene.selection,
        s.ui.preview,
        s.scene.read_at().map_or(0, |r| r.1)
    )
}

fn palette_key(s: &Studio) -> String {
    format!("{:?}", s.ui.prefabs)
}

/// Builds the regions whose counters moved.
pub fn sync_regions(world: &mut World) {
    let regions: Vec<(Entity, UiRegion, String)> = world
        .query::<(Entity, &UiRegion, &UiBuilt)>()
        .iter(world)
        .map(|(e, r, b)| (e, *r, b.0.clone()))
        .collect();
    if regions.is_empty() {
        return;
    }
    // the surface size, for the first fit
    let surface = world
        .query_filtered::<&ComputedNode, With<UiSurface>>()
        .iter(world)
        .next()
        .map(|n| n.size() * n.inverse_scale_factor());
    {
        let mut studio = world.resource_mut::<Studio>();
        let studio = studio.bypass_change_detection();
        if let Some(s) = surface {
            studio.ui.surface = [s.x, s.y];
            if studio.ui.fit_pending && s.x > 64.0 && s.y > 64.0 {
                studio.ui.canvas.fit([s.x, s.y]);
                studio.ui.fit_pending = false;
                studio.ui.revs.bar += 1;
            }
        }
    }
    for (e, region, built) in regions {
        let key = {
            let s = world.resource::<Studio>();
            match region {
                UiRegion::Bar => bar_key(s),
                UiRegion::Panel => panel_key(s),
                UiRegion::Palette => palette_key(s),
            }
        };
        if built == key {
            continue;
        }
        let kids: Vec<Entity> = world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        world.entity_mut(e).insert(UiBuilt(key));
        world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
            ui::build(world, |c, theme| match region {
                UiRegion::Bar => build_bar(c, theme, e, &studio),
                UiRegion::Palette => build_palette(c, theme, e, &studio),
                UiRegion::Panel => build_panel(c, theme, e, &studio),
            });
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn toggle_btn(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: &str,
    label: &str,
    on: bool,
    cmd: UiCmd,
    tip: &str,
) {
    let b = ui::button(
        c,
        theme,
        parent,
        id.to_string(),
        label,
        None,
        None,
        if on {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Ui(cmd),
        true,
    );
    c.entity(b).insert(Tooltip::new(tip.to_string()));
}

#[allow(clippy::too_many_arguments)]
fn icon_btn(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: &str,
    label: &str,
    icon: Option<Icon>,
    cmd: UiCmd,
    tip: &str,
) {
    let b = ui::button(
        c,
        theme,
        parent,
        id.to_string(),
        label,
        icon,
        None,
        ButtonKind::Ghost,
        StudioCommand::Ui(cmd),
        true,
    );
    c.entity(b).insert(Tooltip::new(tip.to_string()));
}

fn build_bar(c: &mut Commands, theme: &PrismTheme, bar: Entity, studio: &Studio) {
    let canvas = studio.ui.canvas;
    let preset = ui_edit::PRESETS
        .iter()
        .find(|p| p.w == canvas.w && p.h == canvas.h)
        .map_or_else(
            || format!("{}\u{d7}{}", canvas.w, canvas.h),
            |p| p.name.to_string(),
        );
    panel::toolbar_menu(
        c,
        theme,
        bar,
        panel::UiMenu::Preset,
        "studio.ui.preset",
        &preset,
        "Resolution and aspect",
    );
    for (is_w, v, label) in [(true, canvas.w, "W"), (false, canvas.h, "H")] {
        ui::label(
            c,
            theme,
            bar,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            label,
        );
        let f = spawn_number_field(
            c,
            theme,
            bar,
            if is_w {
                "studio.ui.width"
            } else {
                "studio.ui.height"
            },
            NumberSpec {
                min: Some(1.0),
                max: Some(ui_edit::MAX_SIDE as f32),
                step: Some(10.0),
                precision: 0,
                integer: true,
                pillar: Pillar::Tools,
                ..default()
            },
            v as f32,
        );
        c.entity(f).insert((
            SizeField(is_w),
            Node {
                width: Val::Px(74.0),
                min_width: Val::Px(60.0),
                flex_grow: 0.0,
                ..default()
            },
        ));
    }
    let sep = |c: &mut Commands| {
        c.spawn((
            Node {
                width: Val::Px(1.0),
                height: Val::Px(18.0),
                margin: UiRect::horizontal(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::BORDER_SUBTLE)),
            ChildOf(bar),
        ));
    };
    sep(c);
    icon_btn(
        c,
        theme,
        bar,
        "studio.ui.zoom_out",
        "",
        Some(Icon::ZoomOut),
        UiCmd::Zoom(1.0 / 1.25),
        "Zoom out",
    );
    let z = ui::label(
        c,
        theme,
        bar,
        TextRole::Caption,
        token::TEXT_SECONDARY,
        format!("{:.0}%", canvas.zoom * 100.0),
    );
    c.entity(z).insert(ui::tid("studio.ui.zoom"));
    icon_btn(
        c,
        theme,
        bar,
        "studio.ui.zoom_in",
        "",
        Some(Icon::ZoomIn),
        UiCmd::Zoom(1.25),
        "Zoom in",
    );
    icon_btn(
        c,
        theme,
        bar,
        "studio.ui.fit",
        "Fit",
        Some(Icon::Frame),
        UiCmd::Fit,
        "Fit the whole canvas",
    );
    icon_btn(
        c,
        theme,
        bar,
        "studio.ui.zoom_100",
        "100%",
        None,
        UiCmd::ZoomTo(1.0),
        "Actual size",
    );
    sep(c);
    let name = match studio.ui.backdrop {
        ui_edit::Backdrop::Game => "Game",
        ui_edit::Backdrop::Checker => "Checker",
        ui_edit::Backdrop::Light => "Light",
    };
    panel::toolbar_menu(
        c,
        theme,
        bar,
        panel::UiMenu::Backdrop,
        "studio.ui.backdrop",
        name,
        "What is behind the UI",
    );
    toggle_btn(
        c,
        theme,
        bar,
        "studio.ui.safe",
        "Safe area",
        studio.ui.safe,
        UiCmd::ToggleSafe,
        "Show the title-safe area",
    );
    toggle_btn(
        c,
        theme,
        bar,
        "studio.ui.snap",
        "Snap",
        studio.ui.snap,
        UiCmd::ToggleSnap,
        "Whole pixels while dragging",
    );
    toggle_btn(
        c,
        theme,
        bar,
        "studio.ui.live",
        "Live",
        studio.ui.live,
        UiCmd::ToggleLive,
        "While the game runs, save each edit so the game reloads it",
    );
}

fn palette_icon(k: WidgetKind) -> Icon {
    match k {
        WidgetKind::Text => Icon::Note,
        WidgetKind::Button => Icon::Pointer,
        WidgetKind::Image => Icon::Textures,
        WidgetKind::Slider => Icon::Sliders,
        WidgetKind::Toggle => Icon::Check,
        WidgetKind::Progress => Icon::Gauge,
        WidgetKind::List => Icon::List,
        WidgetKind::TextInput => Icon::Edit,
        WidgetKind::Scroll => Icon::Layers,
        _ => Icon::Region,
    }
}

fn build_palette(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    ui::label(
        c,
        theme,
        parent,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "WIDGETS",
    );
    let item = |c: &mut Commands, it: PaletteItem, id: String, icon: Icon, tip: &str| {
        let b = ui::button(
            c,
            theme,
            parent,
            id,
            &it.label(),
            Some(icon),
            None,
            ButtonKind::Ghost,
            StudioCommand::Ui(UiCmd::AddAtSelection(it.clone())),
            true,
        );
        c.entity(b)
            .insert((UiPaletteItem(it), Tooltip::new(tip.to_string())));
    };
    for k in ui_edit::PALETTE {
        item(
            c,
            PaletteItem::Widget(k),
            format!("studio.ui.palette.{}", k.name()),
            palette_icon(k),
            "Drag onto the canvas or the hierarchy; click to add under the selection",
        );
    }
    if !studio.ui.prefabs.is_empty() {
        let l = ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "PREFABS",
        );
        c.entity(l).insert(Node {
            margin: UiRect::top(Val::Px(8.0)),
            ..default()
        });
        for (path, name) in &studio.ui.prefabs {
            item(
                c,
                PaletteItem::Prefab(path.clone()),
                format!("studio.ui.palette.prefab.{name}"),
                Icon::Cube,
                path,
            );
        }
    }
}

fn build_panel(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let primary = studio.scene.primary().map(str::to_string);
    if let Some(id) = &primary
        && let Some(e) = studio.scene.scene.as_ref().and_then(|s| s.get(id))
    {
        let kind = sui::kind_of(e);
        let t = ui::label(
            c,
            theme,
            parent,
            TextRole::Body,
            token::TEXT_PRIMARY,
            format!("{} \u{b7} {}", e.name, kind.name()),
        );
        c.entity(t).insert(ui::tid("studio.ui.panel.title"));
        let raw_instance = studio
            .scene
            .source
            .as_ref()
            .and_then(|s| s.get(id))
            .is_some_and(|e| e.instance.is_some());
        if raw_instance {
            ui::label(
                c,
                theme,
                parent,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "An instance of a prefab: edit the prefab's own file",
            );
        }
        panel::class_section(c, theme, parent, studio, id);
        panel::controller_section(c, theme, parent, studio, Some(id));
        panel::widget_rows(c, theme, parent, studio, id);
    } else {
        ui::label(
            c,
            theme,
            parent,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Select a widget on the canvas or in the Hierarchy",
        );
        panel::controller_section(c, theme, parent, studio, None);
    }
    panel::preview_section(c, theme, parent, studio);
    if !studio.ui.problems.is_empty() {
        panel::header(c, theme, parent, "Problems", "problems");
        for p in &studio.ui.problems {
            ui::label(
                c,
                theme,
                parent,
                TextRole::Caption,
                token::STATUS_WARNING,
                p.clone(),
            );
        }
    }
}

// ---- the overlays -------------------------------------------------------------------------------

/// The padding and margin of the selected widget, read when the selection or the document changed.
#[derive(Default)]
struct EdgeCache {
    key: String,
    padding: Option<Edges>,
    margin: Option<Edges>,
}

/// The `(padding, margin)` the widget has with its classes applied.
pub fn edges_of(studio: &Studio, id: &str) -> (Edges, Edges) {
    let zero = (Edges::all(0.0), Edges::all(0.0));
    let Some(scene) = studio.scene.scene.as_ref() else {
        return zero;
    };
    let refs = studio.ui.sheet_refs();
    let (styled, _) = ui_edit::styled(scene, &refs);
    let get = |k: &str| {
        styled
            .get(id)
            .and_then(|e| ui_edit::read_prop(e, k))
            .and_then(|v| Edges::from_style(&v))
            .unwrap_or(Edges::all(0.0))
    };
    (get("padding"), get("margin"))
}

fn rect_node(n: &mut Node, r: Option<[f32; 4]>) {
    match r {
        Some([x, y, w, h]) => {
            let set = |slot: &mut Val, v: f32| {
                let want = Val::Px(v);
                if *slot != want {
                    *slot = want;
                }
            };
            set(&mut n.left, x);
            set(&mut n.top, y);
            set(&mut n.width, w.max(0.0));
            set(&mut n.height, h.max(0.0));
            if n.display != Display::Flex {
                n.display = Display::Flex;
            }
        }
        None => {
            if n.display != Display::None {
                n.display = Display::None;
            }
        }
    }
}

/// What a press on a grip grabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    /// A resize handle.
    Resize(Handle),
    /// A padding (`true`) or margin (`false`) side.
    Edge(bool, Side),
}

/// Where the grips and handles of a selection are on the surface (logical pixels).
pub fn grips(
    canvas: &ui_edit::Canvas,
    r: Rect,
    padding: Edges,
    margin: Edges,
) -> Vec<(Grab, [f32; 2])> {
    let min = 12.0 / canvas.zoom;
    let mut v = Vec::new();
    for h in Handle::ALL {
        v.push((Grab::Resize(h), canvas.to_screen(h.at(r))));
    }
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    for s in Side::ALL {
        let p = padding.side(s).max(min);
        let m = margin.side(s).max(min);
        let (pp, mp) = match s {
            Side::Top => ([cx, r.y + p], [cx, r.y - m]),
            Side::Bottom => ([cx, r.y + r.h - p], [cx, r.y + r.h + m]),
            Side::Left => ([r.x + p, cy], [r.x - m, cy]),
            Side::Right => ([r.x + r.w - p, cy], [r.x + r.w + m, cy]),
        };
        v.push((Grab::Edge(true, s), canvas.to_screen(pp)));
        v.push((Grab::Edge(false, s), canvas.to_screen(mp)));
    }
    v
}

/// Moves the overlays to what the state says.
#[allow(clippy::type_complexity)]
fn sync_overlay(
    studio: Res<Studio>,
    cw: Res<CanvasWorld>,
    mut overlays: Query<(&UiOverlay, &mut Node, Option<&mut ImageNode>)>,
    mut cache: Local<EdgeCache>,
) {
    if overlays.is_empty() {
        return;
    }
    let ui = &studio.ui;
    let canvas = ui.canvas;
    let z = canvas.zoom;
    let sel = studio.scene.primary().map(str::to_string);
    let key = format!("{:?}|{}|{}", sel, ui.laid_rev, ui.revs.canvas);
    if cache.key != key {
        cache.key = key;
        match &sel {
            Some(id) => {
                let (p, m) = edges_of(&studio, id);
                cache.padding = Some(p);
                cache.margin = Some(m);
            }
            None => {
                cache.padding = None;
                cache.margin = None;
            }
        }
    }
    let to_rect = |r: Rect| -> [f32; 4] {
        let p = canvas.to_screen([r.x, r.y]);
        [p[0], p[1], r.w * z, r.h * z]
    };
    let sel_rect = sel.as_deref().and_then(|id| ui.rect_of(id));
    let padding = cache.padding.unwrap_or(Edges::all(0.0));
    let margin = cache.margin.unwrap_or(Edges::all(0.0));
    let grip_list = sel_rect
        .map(|r| grips(&canvas, r, padding, margin))
        .unwrap_or_default();
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect { x, y, w, h };
    for (kind, mut n, img) in &mut overlays {
        let r: Option<[f32; 4]> = match *kind {
            UiOverlay::Image => {
                if let (Some(mut i), Some(h)) = (img, cw.image.clone())
                    && i.image != h
                {
                    i.image = h;
                }
                let p = canvas.to_screen([0.0, 0.0]);
                Some([p[0], p[1], canvas.w as f32 * z, canvas.h as f32 * z])
            }
            UiOverlay::Frame => {
                let p = canvas.to_screen([0.0, 0.0]);
                Some([
                    p[0] - 1.0,
                    p[1] - 1.0,
                    canvas.w as f32 * z + 2.0,
                    canvas.h as f32 * z + 2.0,
                ])
            }
            UiOverlay::Safe => ui.safe.then(|| {
                let [x, y, w, h] = canvas.safe_area();
                to_rect(rect(x, y, w, h))
            }),
            UiOverlay::Hover => ui
                .hover
                .as_deref()
                .filter(|h| Some(*h) != sel.as_deref())
                .and_then(|h| ui.rect_of(h))
                .map(to_rect),
            UiOverlay::Select => sel_rect.map(to_rect),
            UiOverlay::Also(n) => studio
                .scene
                .selection
                .iter()
                .filter(|s| Some(s.as_str()) != sel.as_deref())
                .nth(n as usize)
                .and_then(|id| ui.rect_of(id))
                .map(to_rect),
            UiOverlay::Marquee => match &ui.drag {
                Some(UiDrag::Marquee { from, to, .. }) => Some(to_rect(rect(
                    from[0].min(to[0]),
                    from[1].min(to[1]),
                    (from[0] - to[0]).abs(),
                    (from[1] - to[1]).abs(),
                ))),
                _ => None,
            },
            UiOverlay::Hint => ui.hint.as_ref().map(|h| to_rect(h.rect)),
            UiOverlay::Padding(s) => sel_rect.and_then(|r| {
                let e = padding.side(s);
                (e > 0.0).then(|| {
                    let mid_h = r.h - padding.top - padding.bottom;
                    to_rect(match s {
                        Side::Top => rect(r.x, r.y, r.w, e),
                        Side::Bottom => rect(r.x, r.y + r.h - e, r.w, e),
                        Side::Left => rect(r.x, r.y + padding.top, e, mid_h),
                        Side::Right => rect(r.x + r.w - e, r.y + padding.top, e, mid_h),
                    })
                })
            }),
            UiOverlay::Margin(s) => sel_rect.and_then(|r| {
                let e = margin.side(s);
                (e > 0.0).then(|| {
                    let wide = r.w + margin.left + margin.right;
                    to_rect(match s {
                        Side::Top => rect(r.x - margin.left, r.y - e, wide, e),
                        Side::Bottom => rect(r.x - margin.left, r.y + r.h, wide, e),
                        Side::Left => rect(r.x - e, r.y, e, r.h),
                        Side::Right => rect(r.x + r.w, r.y, e, r.h),
                    })
                })
            }),
            UiOverlay::Handle(h) => grip_list
                .iter()
                .find(|(g, _)| *g == Grab::Resize(h))
                .map(|(_, p)| [p[0] - 4.0, p[1] - 4.0, 8.0, 8.0]),
            UiOverlay::Grip(pad, s) => grip_list
                .iter()
                .find(|(g, _)| *g == Grab::Edge(pad, s))
                .map(|(_, p)| [p[0] - 4.0, p[1] - 4.0, 8.0, 8.0]),
        };
        rect_node(&mut n, r);
    }
}

// ---- the pointer's meaning ----------------------------------------------------------------------

const GRAB: f32 = 7.0;

fn root_id(studio: &Studio) -> Option<String> {
    sui::root_of(studio.scene.scene.as_ref()?).map(|r| r.id.clone())
}

/// Where a drop at the document point `d` lands: the container under it (the root when none) and the
/// sibling it goes before.
pub fn drop_at(studio: &Studio, d: [f32; 2], dragging: Option<&str>) -> Option<DropHint> {
    let scene = studio.scene.scene.as_ref()?;
    let root = root_id(studio)?;
    let mut target = drop_target(scene, &studio.ui.laid, d, dragging)
        .map(str::to_string)
        .unwrap_or_else(|| root.clone());
    // near the border of a container the drop is beside it, not in it: that is how a container
    // is reordered among its siblings
    let mut beside: Option<Option<String>> = None;
    if target != root
        && let (Some(r), Some(parent)) = (
            studio.ui.rect_of(&target),
            scene.get(&target).and_then(|e| e.parent.clone()),
        )
    {
        let band = (10.0 / studio.ui.canvas.zoom.max(0.01)).min(r.w.min(r.h) / 4.0);
        let row_of = |id: &str| {
            let refs = studio.ui.sheet_refs();
            let (styled, _) = ui_edit::styled(scene, &refs);
            styled
                .get(id)
                .and_then(|e| ui_edit::read_prop(e, "direction"))
                .and_then(|v| v.as_str().map(|s| s.starts_with("row")))
                .unwrap_or(false)
        };
        let row = row_of(&parent);
        let (near, far) = if row {
            (d[0] - r.x, r.x + r.w - d[0])
        } else {
            (d[1] - r.y, r.y + r.h - d[1])
        };
        if near < band || far < band {
            let sibs: Vec<&str> = scene
                .entities
                .iter()
                .filter(|e| {
                    e.parent.as_deref() == Some(parent.as_str()) && Some(e.id.as_str()) != dragging
                })
                .map(|e| e.id.as_str())
                .collect();
            let at = sibs.iter().position(|i| *i == target);
            beside = Some(if near < band {
                Some(target.clone())
            } else {
                at.and_then(|k| sibs.get(k + 1)).map(|s| s.to_string())
            });
            target = parent;
        }
    }
    let children: Vec<(String, Rect)> = scene
        .entities
        .iter()
        .filter(|e| e.parent.as_deref() == Some(target.as_str()) && Some(e.id.as_str()) != dragging)
        .filter_map(|e| studio.ui.rect_of(&e.id).map(|r| (e.id.clone(), r)))
        .collect();
    let refs = studio.ui.sheet_refs();
    let (styled, _) = ui_edit::styled(scene, &refs);
    let row = styled
        .get(&target)
        .and_then(|e| ui_edit::read_prop(e, "direction"))
        .and_then(|v| v.as_str().map(|s| s.starts_with("row")))
        .unwrap_or(false);
    let before = match beside {
        Some(b) => b,
        None => drop_before(&children, row, d).map(str::to_string),
    };
    let tr = studio.ui.rect_of(&target).unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        w: studio.ui.canvas.w as f32,
        h: studio.ui.canvas.h as f32,
    });
    // the indicator: a line before the sibling, or the container's box
    let rect = match before
        .as_deref()
        .and_then(|b| children.iter().find(|(i, _)| i == b))
    {
        Some((_, r)) if row => Rect {
            x: r.x - 2.0,
            y: r.y,
            w: 3.0,
            h: r.h,
        },
        Some((_, r)) => Rect {
            x: r.x,
            y: r.y - 2.0,
            w: r.w,
            h: 3.0,
        },
        None => tr,
    };
    Some(DropHint {
        at: DropAt {
            parent: Some(target),
            before,
        },
        rect,
    })
}

fn pick(studio: &Studio, pos: Vec2) -> Option<String> {
    let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
    let root = root_id(studio);
    hit_test(&studio.ui.laid, d)
        .filter(|i| Some(*i) != root.as_deref())
        .map(str::to_string)
}

/// The widgets a marquee from `a` to `b` (document pixels) selects: those it touches, at the
/// shallowest level that has any (the root is not one).
pub fn marquee_ids(studio: &Studio, a: [f32; 2], b: [f32; 2]) -> Vec<String> {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    let root = root_id(studio);
    let hit: Vec<&ui_edit::Laid> = studio
        .ui
        .laid
        .iter()
        .filter(|l| Some(l.id.as_str()) != root.as_deref())
        .filter(|l| {
            let r = l.rect;
            r.x < x1 && r.x + r.w > x0 && r.y < y1 && r.y + r.h > y0
        })
        .collect();
    let Some(depth) = hit.iter().map(|l| l.depth).min() else {
        return Vec::new();
    };
    hit.into_iter()
        .filter(|l| l.depth == depth)
        .map(|l| l.id.clone())
        .collect()
}

fn grab_at(studio: &Studio, pos: Vec2) -> Option<Grab> {
    let id = studio.scene.primary()?;
    let r = studio.ui.rect_of(id)?;
    let (p, m) = edges_of(studio, id);
    grips(&studio.ui.canvas, r, p, m)
        .into_iter()
        .find(|(_, at)| (at[0] - pos.x).abs() <= GRAB && (at[1] - pos.y).abs() <= GRAB)
        .map(|(g, _)| g)
}

/// How far a padding (`pad`) or margin side grows when the pointer moves `(dx, dy)` document pixels.
fn edge_delta(side: Side, pad: bool, dx: f32, dy: f32) -> f32 {
    match (side, pad) {
        (Side::Top, true) | (Side::Bottom, false) => dy,
        (Side::Bottom, true) | (Side::Top, false) => -dy,
        (Side::Left, true) | (Side::Right, false) => dx,
        (Side::Right, true) | (Side::Left, false) => -dx,
    }
}

/// Turns the pointer into edits.
fn input(
    mut reader: MessageReader<UiInput>,
    mut studio: ResMut<Studio>,
    mut out: MessageWriter<StudioCommand>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if reader.is_empty() {
        return;
    }
    let space = keys.pressed(KeyCode::Space);
    let command = keys.any_pressed([
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
    ]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    for msg in reader.read() {
        match msg {
            UiInput::Press { pos, button } => {
                if studio.ui_doc().is_none() {
                    continue;
                }
                if *button == PointerButton::Middle || (space && *button == PointerButton::Primary)
                {
                    studio.ui.drag = Some(UiDrag::Pan);
                    continue;
                }
                if *button != PointerButton::Primary {
                    continue;
                }
                if let Some(g) = grab_at(&studio, *pos) {
                    let Some(id) = studio.scene.primary().map(str::to_string) else {
                        continue;
                    };
                    let Some(start) = studio.ui.rect_of(&id) else {
                        continue;
                    };
                    let from = studio.ui.canvas.to_doc([pos.x, pos.y]);
                    studio.ui.drag = Some(match g {
                        Grab::Resize(handle) => UiDrag::Resize {
                            id,
                            handle,
                            start,
                            from,
                        },
                        Grab::Edge(pad, side) => {
                            let (p, m) = edges_of(&studio, &id);
                            UiDrag::Edge {
                                id,
                                key: if pad { "padding" } else { "margin" },
                                side,
                                start: if pad { p } else { m },
                                from,
                            }
                        }
                    });
                    continue;
                }
                match pick(&studio, *pos) {
                    Some(id) => {
                        if !studio.scene.is_selected(&id) || shift || command {
                            out.write(StudioCommand::Scene(SceneCmd::Select {
                                id: id.clone(),
                                extend: command,
                                range: shift,
                            }));
                        }
                        studio.ui.drag = Some(UiDrag::Press {
                            id,
                            from: [pos.x, pos.y],
                            moving: false,
                        });
                    }
                    None => {
                        // a click on nothing deselects (on release); a drag is a marquee
                        let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                        studio.ui.drag = Some(UiDrag::Marquee {
                            from: d,
                            to: d,
                            extend: shift || command,
                        });
                    }
                }
            }
            UiInput::Drag { pos, delta } => match studio.ui.drag.clone() {
                Some(UiDrag::Pan) => {
                    out.write(StudioCommand::Ui(UiCmd::Pan([delta.x, delta.y])));
                }
                Some(UiDrag::Resize {
                    id,
                    handle,
                    start,
                    from,
                }) => {
                    let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                    let (w, h) = resize(
                        start,
                        handle,
                        [d[0] - from[0], d[1] - from[1]],
                        studio.ui.snap,
                    );
                    out.write(StudioCommand::Ui(UiCmd::Resize {
                        id,
                        w,
                        h,
                        axes: ui_edit::handle_axes(handle),
                        gesture: Some(false),
                    }));
                }
                Some(UiDrag::Edge {
                    id,
                    key,
                    side,
                    start,
                    from,
                }) => {
                    let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                    let delta = edge_delta(side, key == "padding", d[0] - from[0], d[1] - from[1]);
                    out.write(StudioCommand::Ui(UiCmd::Edge {
                        id,
                        key: key.to_string(),
                        edges: drag_edge(start, side, delta, studio.ui.snap),
                        gesture: Some(false),
                    }));
                }
                Some(UiDrag::Marquee { from, extend, .. }) => {
                    let to = studio.ui.canvas.to_doc([pos.x, pos.y]);
                    studio.ui.drag = Some(UiDrag::Marquee { from, to, extend });
                }
                Some(UiDrag::Press { id, from, moving }) => {
                    let far = (pos.x - from[0]).hypot(pos.y - from[1]) > 6.0;
                    if far || moving {
                        let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                        studio.ui.hint = drop_at(&studio, d, Some(&id));
                        studio.ui.drag = Some(UiDrag::Press {
                            id,
                            from,
                            moving: true,
                        });
                    }
                }
                None => {}
            },
            UiInput::Release { pos } => {
                let drag = studio.ui.drag.take();
                match drag {
                    Some(UiDrag::Resize {
                        id,
                        handle,
                        start,
                        from,
                    }) => {
                        let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                        let (w, h) = resize(
                            start,
                            handle,
                            [d[0] - from[0], d[1] - from[1]],
                            studio.ui.snap,
                        );
                        out.write(StudioCommand::Ui(UiCmd::Resize {
                            id,
                            w,
                            h,
                            axes: ui_edit::handle_axes(handle),
                            gesture: Some(true),
                        }));
                    }
                    Some(UiDrag::Edge {
                        id,
                        key,
                        side,
                        start,
                        from,
                    }) => {
                        let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                        let delta =
                            edge_delta(side, key == "padding", d[0] - from[0], d[1] - from[1]);
                        out.write(StudioCommand::Ui(UiCmd::Edge {
                            id,
                            key: key.to_string(),
                            edges: drag_edge(start, side, delta, studio.ui.snap),
                            gesture: Some(true),
                        }));
                    }
                    Some(UiDrag::Marquee { from, extend, .. }) => {
                        let to = studio.ui.canvas.to_doc([pos.x, pos.y]);
                        let size = ((to[0] - from[0]).abs(), (to[1] - from[1]).abs());
                        if size.0.max(size.1) * studio.ui.canvas.zoom < 4.0 {
                            if !extend {
                                out.write(StudioCommand::Scene(SceneCmd::Deselect));
                            }
                        } else {
                            let ids = marquee_ids(&studio, from, to);
                            out.write(StudioCommand::Ui(UiCmd::SelectMany { ids, extend }));
                        }
                    }
                    Some(UiDrag::Press {
                        id, moving: true, ..
                    }) => {
                        if let Some(h) = studio.ui.hint.take() {
                            out.write(StudioCommand::Ui(UiCmd::Move { id, at: h.at }));
                        }
                    }
                    _ => {}
                }
                studio.ui.hint = None;
            }
            UiInput::Drop { pos } => {
                if let Some(item) = studio.ui.palette_drag.take() {
                    let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                    if let Some(h) = drop_at(&studio, d, None) {
                        out.write(StudioCommand::Ui(UiCmd::Add { item, at: h.at }));
                    }
                }
                studio.ui.hint = None;
            }
            UiInput::Hover { pos, dragging } => {
                if *dragging {
                    if studio.ui.palette_drag.is_some() {
                        let d = studio.ui.canvas.to_doc([pos.x, pos.y]);
                        studio.ui.hint = drop_at(&studio, d, None);
                    }
                    continue;
                }
                let hit = pick(&studio, *pos);
                if hit != studio.ui.hover {
                    studio.ui.hover = hit;
                }
            }
            UiInput::Leave => {
                if studio.ui.hover.is_some() {
                    studio.ui.hover = None;
                }
            }
            UiInput::Scroll { pos, amount } => {
                let factor = 1.1f32.powf(*amount);
                studio.ui.canvas.zoom_at([pos.x, pos.y], factor);
                studio.ui.revs.bar += 1;
            }
        }
    }
}

/// Where a widget goes when a palette entry is clicked: inside the selected container, else in the
/// document's root.
pub fn click_target(studio: &Studio) -> DropAt {
    let scene = studio.scene.scene.as_ref();
    let parent = studio
        .scene
        .primary()
        .and_then(|id| scene.and_then(|s| s.get(id)))
        .filter(|e| ui_edit::can_hold(e))
        .map(|e| e.id.clone())
        .or_else(|| root_id(studio));
    DropAt {
        parent,
        before: None,
    }
}
