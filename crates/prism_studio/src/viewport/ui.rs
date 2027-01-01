//! The viewport's view in the document area (SH3, redone in UX1a): the surface that shows the
//! image fills the stage, and the controls float over it in one row at each top corner, an axis
//! gizmo sits under the right one.
//!
//! ```text
//! ┌ [↖][✥][⟳][⤢] │ [pack tool] │ World [🧲▾]            [Lit ▾] [Show ▾] ┐   one row, never wraps
//! │                                                           (  Y  )      │   narrow: the right
//! │                                                           (X · -X)     │   group is one menu
//! │                                                           [Persp ▾][⌖] │
//! │ 12 entities                  RMB look · WASD fly …                      │   the hint: while RMB is held
//! └────────────────────────────────────────────────────────────────────────┘   and for the first few uses
//! ```
//!
//! * **Left**: the four tools (icons, the name and key in the tooltip), the pack tool that is
//!   active or relevant, World/Local, the snap magnet and its steps' popover.
//! * **Right**: the shading menu and **Show** ([`VpMenu`]); under 600 px they fold into one menu.
//! * **Axis gizmo**: a click on an axis looks from that side; under it Persp/Ortho (with the field
//!   of view and the fly speed) and Frame.
//!
//! Built from [`crate::model::Studio::viewport`]; a button sends a [`ViewportCmd`] (or the
//! extension host's command) and the region is built again when the bar's look changes. The Show
//! menu's switches do not rebuild it: the menu reopens on the new state instead.

use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::ui_widgets::ValueChange;
use bevy::window::PrimaryWindow;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::common::{inert, tid};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, MenuChosen, MenuEntry, MenuItem, NumberSpec, Tooltip, spawn_number_field,
};

use super::gizmo::{Space, Tool};
use super::model::{
    FrameWhat, PackButton, Shading, ShowItem, ViewDir, ViewportCmd, ViewportSettings,
};
use super::{Rt, ViewportSurface};
use crate::commands::StudioCommand;
use crate::ext_ui::ExtCmd;
use crate::model::Studio;
use crate::ui;

/// The stage is narrower than this (logical px): the right group folds into one menu.
pub const NARROW: f32 = 600.0;

/// Which snap step a number field edits.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// World units.
    Translate,
    /// Degrees.
    Rotate,
    /// A factor.
    Scale,
}

/// The menu buttons of the viewport.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpMenu {
    /// Projection, field of view, fly speed (under the axis gizmo).
    Camera,
    /// Lit, Unlit, Wire.
    Shading,
    /// What is drawn: the viewport's things, each pack's layers, Hide all, Developer.
    Show,
    /// The narrow bar's one menu: shading and Show together.
    Fold,
}

/// The right group of the bar, as two nodes: the wide one (the shading and Show buttons) and the
/// narrow one (one menu). [`responsive_bar`] shows one of them.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarFit {
    /// Shown when the stage is wide enough.
    Wide,
    /// Shown under [`NARROW`] px.
    Narrow,
}

/// Viewport chrome that only means something in the 3D edit mode (the axis-view gizmo, the
/// Persp/Ortho menu): hidden while the scene is edited in 2D.
#[derive(Component)]
pub struct ThreeDOnly;

/// Hides the [`ThreeDOnly`] chrome in the 2D edit mode and shows it again in 3D.
pub fn sync_mode_chrome(rt: Res<Rt>, mut nodes: Query<&mut Node, With<ThreeDOnly>>) {
    let want = if rt.mode == super::view2d::EditMode::TwoD {
        Display::None
    } else {
        Display::Flex
    };
    for mut n in &mut nodes {
        if n.display != want {
            n.display = want;
        }
    }
}

/// A ball of the axis gizmo.
#[derive(Component, Clone, Copy, Debug)]
pub struct AxisBall(pub ViewDir);

/// The snap steps' popover.
#[derive(Component)]
pub struct SnapPopover;

/// The snap button's chevron (a press on it or the popover is not "outside").
#[derive(Component)]
pub struct SnapChevron;

/// The text that says what the viewport counts and hides (bottom left).
#[derive(Component)]
pub struct ChipText;

/// The navigation hint (bottom, centred).
#[derive(Component)]
pub struct HintNode;

/// How wide the right-hand menus are at least: they end at their button's right edge, so they stay
/// inside the viewport instead of opening over the dock beside it (UX1b).
const MENU_W: f32 = 184.0;

/// A Show menu that must open again once the command it sent was applied (a switch closes the menu;
/// the person is probably about to flip another one).
#[derive(Resource, Default)]
pub struct ReopenMenu(Option<(Entity, VpMenu, u8)>);

/// A number field of a snap step.
#[derive(Component, Clone, Copy, Debug)]
pub struct VpStep(pub StepKind);

/// A snap step changed (a scrub, a typed value).
pub fn on_step(
    ev: On<ValueChange<f32>>,
    fields: Query<&VpStep>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(f) = fields.get(ev.source) else { return };
    let cmd = match f.0 {
        StepKind::Translate => ViewportCmd::SetSnapTranslate(ev.value),
        StepKind::Rotate => ViewportCmd::SetSnapRotateDeg(ev.value),
        StepKind::Scale => ViewportCmd::SetSnapScale(ev.value),
    };
    out.write(StudioCommand::Viewport(cmd));
}

fn tool_icon(t: Tool) -> Icon {
    match t {
        Tool::Select => Icon::Pointer,
        Tool::Translate => Icon::Move,
        Tool::Rotate => Icon::Refresh,
        Tool::Scale => Icon::Maximize,
    }
}

/// The icon a pack asked for with `editor::tool_glyph`; `None` for a name the Studio has no icon
/// for (the button then shows the tool's title).
pub fn glyph_icon(name: &str) -> Option<Icon> {
    Some(match name {
        "pointer" => Icon::Pointer,
        "brush" => Icon::Edit,
        "grid" => Icon::Grid,
        "cube" => Icon::Cube,
        "layers" => Icon::Layers,
        "move" => Icon::Move,
        "focus" => Icon::Focus,
        _ => return None,
    })
}

fn divider(c: &mut Commands, theme: &PrismTheme, parent: Entity) {
    c.spawn((
        Node {
            width: Val::Px(1.0),
            height: Val::Px(16.0),
            margin: UiRect::horizontal(Val::Px(3.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme.color(token::BORDER_SUBTLE)),
        inert(),
        ChildOf(parent),
    ));
}

/// An icon button of the bar: the accent fill when it is the active one, the name (and key) in its
/// tooltip.
#[allow(clippy::too_many_arguments)]
fn icon_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: String,
    icon: Icon,
    on: bool,
    cmd: StudioCommand,
    tip: Tooltip,
) -> Entity {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        "",
        Some(icon),
        None,
        if on {
            ButtonKind::Primary
        } else {
            ButtonKind::Ghost
        },
        cmd,
        true,
    );
    c.entity(b).insert(tip);
    b
}

/// A text button of the bar (World, Local, a pack's command).
fn text_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: String,
    label: &str,
    cmd: StudioCommand,
    tip: Tooltip,
) -> Entity {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        label,
        None,
        None,
        ButtonKind::Ghost,
        cmd,
        true,
    );
    c.entity(b).insert(tip);
    b
}

/// A horseshoe magnet drawn from nodes (Prism's icon font has none): a U of border, with the two
/// poles in their own colours (red and white) so that it does not read as a letter.
fn magnet(c: &mut Commands, parent: Entity, body: Color, tips: [Color; 2]) {
    let m = c
        .spawn((
            Node {
                width: Val::Px(14.0),
                height: Val::Px(14.0),
                ..default()
            },
            inert(),
            ChildOf(parent),
        ))
        .id();
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(1.0),
            width: Val::Px(14.0),
            height: Val::Px(13.0),
            border: UiRect {
                left: Val::Px(3.0),
                right: Val::Px(3.0),
                bottom: Val::Px(3.0),
                top: Val::Px(0.0),
            },
            border_radius: BorderRadius {
                bottom_left: Val::Px(7.0).into(),
                bottom_right: Val::Px(7.0).into(),
                ..default()
            },
            ..default()
        },
        BorderColor::all(body),
        inert(),
        ChildOf(m),
    ));
    for (left, tip) in [(0.0, tips[0]), (11.0, tips[1])] {
        c.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                top: Val::Px(0.0),
                width: Val::Px(3.0),
                height: Val::Px(5.0),
                ..default()
            },
            BackgroundColor(tip),
            inert(),
            ChildOf(m),
        ));
    }
}

fn step_field(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    kind: StepKind,
    value: f32,
    unit: &'static str,
) {
    let (id, spec) = match kind {
        StepKind::Translate => (
            "studio.viewport.step.move",
            NumberSpec {
                min: Some(0.001),
                max: Some(1000.0),
                step: Some(0.25),
                precision: 3,
                unit: Some(unit),
                default: Some(0.5),
                pillar: Pillar::Tools,
                ..default()
            },
        ),
        StepKind::Rotate => (
            "studio.viewport.step.rotate",
            NumberSpec {
                min: Some(0.1),
                max: Some(180.0),
                step: Some(5.0),
                precision: 1,
                unit: Some(unit),
                default: Some(15.0),
                pillar: Pillar::Tools,
                ..default()
            },
        ),
        StepKind::Scale => (
            "studio.viewport.step.scale",
            NumberSpec {
                min: Some(0.001),
                max: Some(10.0),
                step: Some(0.05),
                precision: 2,
                unit: Some(unit),
                default: Some(0.1),
                pillar: Pillar::Tools,
                ..default()
            },
        ),
    };
    let f = spawn_number_field(c, theme, parent, id, spec, value);
    c.entity(f).insert((
        Tooltip::new(match kind {
            StepKind::Translate => "Move step, in metres",
            StepKind::Rotate => "Rotate step, in degrees",
            StepKind::Scale => "Scale step, as a factor",
        }),
        VpStep(kind),
        Node {
            width: Val::Px(96.0),
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

// ---- the menus ------------------------------------------------------------------------------------

fn entry(id: impl Into<String>, label: impl Into<String>, on: bool) -> MenuItem {
    MenuEntry::new(id.into(), label.into()).checked(on).into()
}

fn header(label: &str) -> MenuItem {
    MenuEntry::new(format!("hdr:{label}"), label.to_uppercase())
        .disabled()
        .into()
}

fn shading_items(s: &ViewportSettings) -> Vec<MenuItem> {
    Shading::ALL
        .into_iter()
        .map(|m| entry(format!("shading:{}", m.label()), m.label(), s.shading == m))
        .collect()
}

/// The Show menu: the viewport's own things, each pack's layers, Only selected, Hide all, and the
/// Developer section.
pub fn show_items(s: &ViewportSettings) -> Vec<MenuItem> {
    let mut v = vec![
        header("Viewport"),
        entry("show:grid", "Grid", s.grid),
        entry("show:icons", "Icons", s.icons),
        entry("show:cameras", "Cameras", s.cameras),
        entry("show:lights", "Lights", s.lights),
        entry("show:stats", "Stats", s.stats),
    ];
    for sec in &s.pack_sections {
        v.push(MenuItem::Separator);
        v.push(header(&sec.name));
        for (id, title, _) in &sec.layers {
            let key = format!("{}/{id}", sec.ext);
            v.push(entry(format!("layer:{key}"), title, s.layer_on(&key)));
        }
    }
    v.push(MenuItem::Separator);
    v.push(entry("show:only", "Only selected", s.only_selected));
    v.push(
        MenuEntry::new("show:hide", "Hide all")
            .shortcut("G")
            .checked(s.hide_all)
            .into(),
    );
    v.push(MenuItem::Separator);
    v.push(header("Developer"));
    v.push(entry("dev:pixel", "Pixel inspector", s.pixel_inspector));
    v
}

/// The items of a viewport menu, from the settings. A tick marks what is on.
pub fn menu_items(which: VpMenu, s: &ViewportSettings) -> Vec<MenuItem> {
    match which {
        VpMenu::Shading => shading_items(s),
        VpMenu::Show => show_items(s),
        VpMenu::Fold => {
            let mut v = vec![header("Shading")];
            v.extend(shading_items(s));
            v.push(MenuItem::Separator);
            v.extend(show_items(s));
            v
        }
        VpMenu::Camera => {
            let mut v = vec![
                entry("persp", "Perspective", !s.orthographic),
                entry("ortho", "Orthographic", s.orthographic),
                MenuItem::Separator,
            ];
            for f in [35.0, 50.0, 70.0, 90.0] {
                v.push(entry(
                    format!("fov:{f}"),
                    format!("Field of view {f:.0}\u{b0}"),
                    (s.fov_deg - f).abs() < 0.5,
                ));
            }
            v.push(MenuItem::Separator);
            for f in [2.0, 6.0, 12.0, 24.0] {
                v.push(entry(
                    format!("speed:{f}"),
                    format!("Fly speed {f:.0} m/s"),
                    (s.fly_speed - f).abs() < 0.5,
                ));
            }
            v
        }
    }
}

/// What a viewport menu choice does, from its id.
pub fn menu_command(which: VpMenu, id: &str) -> Option<StudioCommand> {
    let vp = |c: ViewportCmd| Some(StudioCommand::Viewport(c));
    let num = |p: &str| id.strip_prefix(p).and_then(|n| n.parse::<f32>().ok());
    if matches!(which, VpMenu::Shading | VpMenu::Fold)
        && let Some(label) = id.strip_prefix("shading:")
    {
        return vp(ViewportCmd::SetShading(
            Shading::ALL.into_iter().find(|m| m.label() == label)?,
        ));
    }
    if matches!(which, VpMenu::Show | VpMenu::Fold) {
        if let Some(key) = id.strip_prefix("layer:") {
            return Some(StudioCommand::Ext(ExtCmd::ToggleLayer {
                key: key.to_string(),
            }));
        }
        match id {
            "show:grid" => return vp(ViewportCmd::ToggleShow(ShowItem::Grid)),
            "show:icons" => return vp(ViewportCmd::ToggleShow(ShowItem::Icons)),
            "show:cameras" => return vp(ViewportCmd::ToggleShow(ShowItem::Cameras)),
            "show:lights" => return vp(ViewportCmd::ToggleShow(ShowItem::Lights)),
            "show:stats" => return vp(ViewportCmd::ToggleShow(ShowItem::Stats)),
            "show:only" => return vp(ViewportCmd::ToggleOnlySelected),
            "show:hide" => return vp(ViewportCmd::ToggleHideAll),
            "dev:pixel" => return vp(ViewportCmd::TogglePixelInspector),
            _ => {}
        }
    }
    if which == VpMenu::Camera {
        return match id {
            "persp" => vp(ViewportCmd::SetOrthographic(false)),
            "ortho" => vp(ViewportCmd::SetOrthographic(true)),
            _ => match (num("fov:"), num("speed:")) {
                (Some(f), _) => vp(ViewportCmd::SetFov(f)),
                (_, Some(v)) => vp(ViewportCmd::SetFlySpeed(v)),
                _ => None,
            },
        };
    }
    None
}

/// A menu button was pressed: its menu opens below it.
pub fn on_menu_button(
    ev: On<bevy::ui_widgets::Activate>,
    buttons: Query<&VpMenu>,
    mut commands: Commands,
) {
    let Ok(&which) = buttons.get(ev.entity) else {
        return;
    };
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        let items = menu_items(which, &w.resource::<Studio>().viewport);
        crate::details_ui::open_below_end(w, target, items, false, MENU_W);
    });
}

/// A choice in a viewport menu. A Show switch reopens the menu once the command is applied.
pub fn on_menu_chosen(
    ev: On<MenuChosen>,
    buttons: Query<&VpMenu>,
    mut out: MessageWriter<StudioCommand>,
    mut reopen: ResMut<ReopenMenu>,
) {
    let Ok(&which) = buttons.get(ev.entity) else {
        return;
    };
    if let Some(cmd) = menu_command(which, &ev.id) {
        let is_switch = !ev.id.starts_with("shading:") && which != VpMenu::Camera;
        if is_switch {
            reopen.0 = Some((ev.entity, which, 2));
        }
        out.write(cmd);
    }
}

/// Opens the Show menu again, with the new state, two frames after a switch.
pub fn reopen_menu(world: &mut World) {
    let Some((target, which, left)) = world.resource_mut::<ReopenMenu>().0.take() else {
        return;
    };
    if left > 1 {
        world.resource_mut::<ReopenMenu>().0 = Some((target, which, left - 1));
        return;
    }
    if world.get_entity(target).is_err() {
        return;
    }
    let items = menu_items(which, &world.resource::<Studio>().viewport);
    crate::details_ui::open_below_end(world, target, items, false, MENU_W);
}

fn menu_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    which: VpMenu,
    id: &'static str,
    label: &str,
    tip: Tooltip,
) -> Entity {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        label,
        None,
        None,
        ButtonKind::Ghost,
        StudioCommand::Viewport(ViewportCmd::Frame(FrameWhat::Selection)),
        true,
    );
    c.entity(b)
        .remove::<ui::StudioButton>()
        .insert((which, tip));
    // the chevron after the label: a menu button reads "Show v", as in the mockup
    c.spawn((
        Text::new(Icon::ChevronDown.glyph().to_string()),
        theme.icon(12.0),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        inert(),
        ChildOf(b),
    ));
    b
}

// ---- building -------------------------------------------------------------------------------------

const AXIS_RGB: [Color; 3] = [
    Color::srgb(0.95, 0.31, 0.31),
    Color::srgb(0.42, 0.82, 0.36),
    Color::srgb(0.33, 0.55, 1.0),
];

/// Disc size of the axis gizmo, logical px.
const DISC: f32 = 76.0;
/// How far a ball sits from the disc's centre.
const REACH: f32 = 25.0;

fn ball_size(d: ViewDir) -> f32 {
    if matches!(d, ViewDir::PosX | ViewDir::PosY | ViewDir::PosZ) {
        19.0
    } else {
        13.0
    }
}

fn axis_index(d: ViewDir) -> usize {
    match d {
        ViewDir::PosX | ViewDir::NegX => 0,
        ViewDir::PosY | ViewDir::NegY => 1,
        ViewDir::PosZ | ViewDir::NegZ => 2,
    }
}

fn build_axis(c: &mut Commands, theme: &PrismTheme, stage: Entity, s: &ViewportSettings) {
    let cluster = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(10.0),
                top: Val::Px(54.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(6.0),
                ..default()
            },
            tid("studio.viewport.axis"),
            Name::new("studio.viewport.axis"),
            ChildOf(stage),
        ))
        .id();
    let disc = c
        .spawn((
            Node {
                width: Val::Px(DISC),
                height: Val::Px(DISC),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.55)),
            tid("studio.viewport.axis.disc"),
            ThreeDOnly,
            ChildOf(cluster),
        ))
        .id();
    for d in ViewDir::ALL {
        let positive = matches!(d, ViewDir::PosX | ViewDir::PosY | ViewDir::PosZ);
        let size = ball_size(d);
        let col = AXIS_RGB[axis_index(d)];
        let rest = if positive { col } else { col.with_alpha(0.42) };
        let ball = c
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(DISC * 0.5 - size * 0.5),
                    top: Val::Px(DISC * 0.5 - size * 0.5),
                    width: Val::Px(size),
                    height: Val::Px(size),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(rest),
                AxisBall(d),
                ui::Clickable {
                    command: StudioCommand::Viewport(ViewportCmd::AlignView(d)),
                    rest,
                    hover: col.lighter(0.18),
                },
                Tooltip::new(format!("{} view", d.label())),
                tid(format!("studio.viewport.axis.{}", d.id())),
                ChildOf(disc),
            ))
            .id();
        if positive {
            c.spawn((
                Text::new(["X", "Y", "Z"][axis_index(d)]),
                theme.text(TextRole::SmallStrong),
                TextColor(theme.color(token::TEXT_ON_ACCENT)),
                inert(),
                ChildOf(ball),
            ));
        }
    }
    // Projection (with the field of view and the fly speed) and Frame.
    let row = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                padding: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.92)),
            tid("studio.viewport.axis.bar"),
            ChildOf(cluster),
        ))
        .id();
    let camera_menu = menu_button(
        c,
        theme,
        row,
        VpMenu::Camera,
        "studio.viewport.camera_menu",
        if s.orthographic { "Ortho" } else { "Persp" },
        Tooltip::new("Camera").body("Perspective or orthographic, field of view, fly speed."),
    );
    c.entity(camera_menu).insert(ThreeDOnly);
    icon_button(
        c,
        theme,
        row,
        "studio.viewport.frame".into(),
        Icon::Frame,
        false,
        StudioCommand::Viewport(ViewportCmd::Frame(FrameWhat::Selection)),
        Tooltip::new("Frame")
            .body("The selection, or everything with none selected. Shift+F frames everything.")
            .kbd("F"),
    );
}

/// Builds the viewport into `parent` (the document region).
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let s = &studio.viewport;
    let host = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ui::tid("studio.viewport"),
            ChildOf(parent),
        ))
        .id();
    // The stage: the image fills it; the bars, the axis gizmo, the banner and the chips float over it.
    let stage = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgb(0.1, 0.11, 0.13)),
            ui::tid("studio.viewport.stage"),
            Name::new("studio.viewport.stage"),
            ChildOf(host),
        ))
        .id();
    if let Some(image) = &s.image {
        c.spawn((
            ViewportSurface,
            ImageNode::new(image.clone()),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            ui::tid("studio.viewport.surface"),
            ChildOf(stage),
        ));
    }
    let bar_style = |left: Option<f32>, right: Option<f32>| Node {
        position_type: PositionType::Absolute,
        left: left.map_or(Val::Auto, Val::Px),
        right: right.map_or(Val::Auto, Val::Px),
        top: Val::Px(10.0),
        padding: UiRect::all(Val::Px(3.0)),
        align_items: AlignItems::Center,
        flex_wrap: FlexWrap::NoWrap,
        column_gap: Val::Px(2.0),
        border_radius: BorderRadius::all(Val::Px(8.0)),
        ..default()
    };
    let bar_bg = theme.color(token::SURFACE_RAISED).with_alpha(0.92);

    // ---- the left group: tools, the pack tool, World/Local, snap ------------------------------
    let bar = c
        .spawn((
            bar_style(Some(10.0), None),
            BackgroundColor(bar_bg),
            ui::tid("studio.viewport.toolbar"),
            Name::new("studio.viewport.toolbar"),
            ChildOf(stage),
        ))
        .id();
    for t in Tool::ALL {
        let tip = Tooltip::new(t.label()).kbd(t.key());
        icon_button(
            c,
            theme,
            bar,
            format!("studio.viewport.tool.{}", t.label().to_lowercase()),
            tool_icon(t),
            // one tool at a time: while a pack's tool is the active one, none of these is
            s.tool == t && !s.pack_buttons.iter().any(|b| b.active),
            StudioCommand::Viewport(ViewportCmd::SetTool(t)),
            tip,
        );
    }
    if !s.pack_buttons.is_empty() {
        divider(c, theme, bar);
        for b in &s.pack_buttons {
            pack_button(c, theme, bar, b);
        }
    }
    divider(c, theme, bar);
    let (label, next, tip) = match s.space {
        Space::World => (
            "World",
            Space::Local,
            "Gizmo along the world axes. Click for the selection's own axes.",
        ),
        Space::Local => (
            "Local",
            Space::World,
            "Gizmo along the selection's own axes. Click for the world axes.",
        ),
    };
    text_button(
        c,
        theme,
        bar,
        "studio.viewport.space".into(),
        label,
        StudioCommand::Viewport(ViewportCmd::SetSpace(next)),
        Tooltip::new(format!("{label} space")).body(tip),
    );
    // The snap toggle and the chevron of its steps are one unit.
    let snap = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(0.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.viewport.snap_group"),
            Name::new("studio.viewport.snap_group"),
            ChildOf(bar),
        ))
        .id();
    let magnet_button = ui::button(
        c,
        theme,
        snap,
        "studio.viewport.snap",
        "",
        None,
        None,
        if s.snap_on {
            ButtonKind::Primary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Viewport(ViewportCmd::ToggleSnap),
        true,
    );
    let body = if s.snap_on {
        theme.color(token::TEXT_ON_ACCENT)
    } else {
        theme.color(token::TEXT_PRIMARY)
    };
    let tips = [Color::srgb(0.93, 0.33, 0.33), Color::srgb(0.95, 0.97, 1.0)];
    magnet(c, magnet_button, body, tips);
    c.entity(magnet_button).insert(
        Tooltip::new("Snap")
            .body("Moves, turns and scales in steps. Ctrl flips it while dragging.")
            .kbd("Ctrl"),
    );
    let chevron = ui::button(
        c,
        theme,
        snap,
        "studio.viewport.snap_menu",
        "",
        Some(Icon::ChevronDown),
        None,
        if s.snap_open {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Viewport(ViewportCmd::ToggleSnapPopover),
        true,
    );
    c.entity(chevron).insert((
        SnapChevron,
        Tooltip::new("Snap steps").body("The move, turn and scale steps."),
    ));
    if s.snap_open {
        snap_popover(c, theme, snap, s);
    }

    // ---- the right group: shading and Show (wide), or one menu (narrow) --------------------------
    let wide = c
        .spawn((
            bar_style(None, Some(10.0)),
            BackgroundColor(bar_bg),
            BarFit::Wide,
            ui::tid("studio.viewport.view_bar"),
            Name::new("studio.viewport.view_bar"),
            ChildOf(stage),
        ))
        .id();
    menu_button(
        c,
        theme,
        wide,
        VpMenu::Shading,
        "studio.viewport.shading_menu",
        s.shading.label(),
        Tooltip::new("Shading").body("Lit, Unlit or Wire."),
    );
    menu_button(
        c,
        theme,
        wide,
        VpMenu::Show,
        "studio.viewport.show_menu",
        "Show",
        Tooltip::new("Show")
            .body(
                "What the viewport draws: the grid, icons, cameras, lights and each pack's layers.",
            )
            .kbd("G hides all"),
    );
    let narrow = c
        .spawn((
            Node {
                display: Display::None,
                ..bar_style(None, Some(10.0))
            },
            BackgroundColor(bar_bg),
            BarFit::Narrow,
            ui::tid("studio.viewport.fold_bar"),
            Name::new("studio.viewport.fold_bar"),
            ChildOf(stage),
        ))
        .id();
    menu_button(
        c,
        theme,
        narrow,
        VpMenu::Fold,
        "studio.viewport.fold_menu",
        "View",
        Tooltip::new("View").body("Shading and Show: what the viewport draws."),
    );

    build_axis(c, theme, stage, s);

    // Prefab mode (F2): the prefab is edited alone, in a neutral environment. The pill is always
    // built and shown by `sync_prefab_pill`: the scene state follows the document a few frames
    // after this region is built.
    let pill = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Px(8.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme.color(token::STATUS_INFO_DIM)),
            super::PrefabPill,
            ui::tid("studio.viewport.prefab_mode"),
            Name::new("studio.viewport.prefab_mode"),
            inert(),
            ChildOf(stage),
        ))
        .id();
    c.spawn((
        Text::new(""),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        super::PrefabPillText,
        inert(),
        ChildOf(pill),
    ));
    // While the game runs the Edit World is still the document (§5.5).
    if let Some(sess) = studio.session()
        && sess.play().state().has_process()
    {
        let banner = c
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    bottom: Val::Px(34.0),
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_WARNING_DIM)),
                ui::tid("studio.viewport.banner"),
                Name::new("studio.viewport.banner"),
                inert(),
                ChildOf(stage),
            ))
            .id();
        c.spawn((
            Text::new("Edit scene \u{b7} the game runs separately"),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            inert(),
            ChildOf(banner),
        ));
    }
    // Bottom left: the entity count (Stats), and a reminder while "Hide all" is on. Both are kept
    // current by `sync_texts`; the node is empty (and hidden) when there is nothing to say.
    c.spawn((
        Text::new(""),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            bottom: Val::Px(8.0),
            display: Display::None,
            ..default()
        },
        ChipText,
        ui::tid("studio.viewport.chip"),
        inert(),
        ChildOf(stage),
    ));
    // The navigation hint: while a camera button is held, and the first few times (`sync_texts`).
    c.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            bottom: Val::Px(8.0),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        },
        HintNode,
        ui::tid("studio.viewport.hint"),
        inert(),
        ChildOf(stage),
    ))
    .with_children(|p| {
        p.spawn((
            Text::new(
                "RMB look, WASD fly \u{b7} MMB pan \u{b7} Alt+LMB orbit \u{b7} scroll zoom \u{b7} F frame \u{b7} G hide",
            ),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.7)),
            inert(),
        ));
    });
}

fn pack_button(c: &mut Commands, theme: &PrismTheme, parent: Entity, b: &PackButton) {
    let cmd = StudioCommand::Ext(b.cmd.clone());
    let tip = Tooltip::new(b.title.clone()).body(if b.active {
        "The active tool. Click or press Esc to leave it."
    } else {
        "A tool from a package. Click to use it."
    });
    match b.glyph.as_deref().and_then(glyph_icon) {
        Some(icon) => {
            icon_button(c, theme, parent, b.id.clone(), icon, b.active, cmd, tip);
        }
        None => {
            // no icon for it: its title, or the text the package gave a toolbar command
            let text = b.glyph.clone().unwrap_or_else(|| b.title.clone());
            let btn = ui::button(
                c,
                theme,
                parent,
                b.id.clone(),
                &text,
                None,
                None,
                if b.active {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Ghost
                },
                cmd,
                true,
            );
            c.entity(btn).insert(tip);
        }
    }
}

fn snap_popover(c: &mut Commands, theme: &PrismTheme, parent: Entity, s: &ViewportSettings) {
    let pop = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(-6.0),
                top: Val::Px(36.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            GlobalZIndex(20),
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            SnapPopover,
            tid("studio.viewport.snap_popover"),
            Name::new("studio.viewport.snap_popover"),
            ChildOf(parent),
        ))
        .id();
    c.spawn((
        Text::new("SNAP STEPS"),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        inert(),
        ChildOf(pop),
    ));
    for (label, kind, value, unit) in [
        ("Move", StepKind::Translate, s.snap.translate, "m"),
        (
            "Rotate",
            StepKind::Rotate,
            s.snap.rotate.to_degrees(),
            "\u{b0}",
        ),
        ("Scale", StepKind::Scale, s.snap.scale, "\u{d7}"),
    ] {
        let row = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(10.0),
                    ..default()
                },
                ChildOf(pop),
            ))
            .id();
        c.spawn((
            Text::new(label),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            inert(),
            ChildOf(row),
        ));
        step_field(c, theme, row, kind, value, unit);
    }
}

// ---- systems --------------------------------------------------------------------------------------

/// Under [`NARROW`] logical px the right group is one menu.
pub fn responsive_bar(
    stages: Query<&ComputedNode, With<ViewportSurface>>,
    mut bars: Query<(&BarFit, &mut Node)>,
) {
    let Some(w) = stages
        .iter()
        .next()
        .map(|n| n.size().x * n.inverse_scale_factor())
        .filter(|w| *w > 1.0)
    else {
        return;
    };
    let narrow = w < NARROW;
    for (fit, mut node) in &mut bars {
        let want = match (*fit, narrow) {
            (BarFit::Wide, false) | (BarFit::Narrow, true) => Display::Flex,
            _ => Display::None,
        };
        if node.display != want {
            node.display = want;
        }
    }
}

/// Puts the axis gizmo's balls where the camera's axes point.
pub fn update_axis(
    rt: Res<Rt>,
    mut balls: Query<(&AxisBall, &mut Node, &mut ZIndex, &mut BackgroundColor)>,
) {
    let inv = rt.cam.rotation().inverse();
    for (b, mut node, mut z, mut bg) in &mut balls {
        let p = inv * b.0.axis();
        let size = ball_size(b.0);
        let left = DISC * 0.5 + p.x * REACH - size * 0.5;
        let top = DISC * 0.5 - p.y * REACH - size * 0.5;
        if node.left != Val::Px(left) {
            node.left = Val::Px(left);
        }
        if node.top != Val::Px(top) {
            node.top = Val::Px(top);
        }
        // nearer balls draw over farther ones; the ones behind fade
        let depth = (p.z * 10.0).round() as i32;
        if z.0 != depth {
            z.0 = depth;
        }
        let positive = matches!(b.0, ViewDir::PosX | ViewDir::PosY | ViewDir::PosZ);
        let alpha = (if positive { 1.0 } else { 0.5 }) * (0.65 + 0.35 * (p.z * 0.5 + 0.5));
        let c = bg.0.with_alpha(alpha);
        if bg.0 != c {
            bg.0 = c;
        }
    }
}

/// How many times the person has used the camera buttons (kept per user, so the hint is not shown
/// for ever): the hint goes away after [`NavHints::LEARNED`] uses.
#[derive(Resource, Default)]
pub struct NavHints {
    /// Uses so far.
    pub uses: u8,
    /// `uses` changed and is not saved yet.
    pub dirty: bool,
}

impl NavHints {
    /// The hint is shown until the camera buttons were used this many times.
    pub const LEARNED: u8 = 3;
}

/// What `sync_texts` remembers between frames.
#[derive(Default)]
pub struct HintState {
    was_navigating: bool,
}

/// The entity count and the "hidden" reminder (bottom left), and the navigation hint.
#[allow(clippy::type_complexity)]
pub fn sync_texts(
    studio: Res<Studio>,
    rt: Res<Rt>,
    mut chips: Query<(&mut Text, &mut Node), (With<ChipText>, Without<HintNode>)>,
    mut hints: Query<&mut Node, (With<HintNode>, Without<ChipText>)>,
    mut state: Local<HintState>,
    mut uses: ResMut<NavHints>,
) {
    let s = &studio.viewport;
    let entities = studio
        .scene
        .scene
        .as_ref()
        .map_or(0, |sc| sc.entities.len());
    let mut parts: Vec<String> = Vec::new();
    if s.hide_all {
        parts.push("Hidden \u{b7} G shows again".into());
    } else if s.stats {
        parts.push(format!("{entities} entities"));
    }
    if s.only_selected && !s.hide_all {
        parts.push("Only selected".into());
    }
    let text = parts.join(" \u{b7} ");
    for (mut t, mut n) in &mut chips {
        if t.0 != text {
            t.0.clone_from(&text);
        }
        let d = if text.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if n.display != d {
            n.display = d;
        }
    }
    // The hint shows while a camera button is held and until it has been used a few times.
    let navigating = rt.nav.is_some();
    if state.was_navigating && !navigating {
        uses.uses = uses.uses.saturating_add(1);
        uses.dirty = true;
    }
    state.was_navigating = navigating;
    let show = navigating || uses.uses < NavHints::LEARNED;
    let d = if show { Display::Flex } else { Display::None };
    for mut n in &mut hints {
        if n.display != d {
            n.display = d;
        }
    }
}

/// Closes the snap steps' popover on `Esc` and on a press outside it.
pub fn dismiss_popover(
    studio: Res<Studio>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    popovers: Query<(&ComputedNode, &UiGlobalTransform), With<SnapPopover>>,
    chevrons: Query<(&ComputedNode, &UiGlobalTransform), With<SnapChevron>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if !studio.viewport.snap_open {
        return;
    }
    let esc = keys.is_some_and(|k| k.just_pressed(KeyCode::Escape));
    let outside = mouse.is_some_and(|m| m.just_pressed(MouseButton::Left)) && {
        let Some(p) = windows
            .iter()
            .next()
            .and_then(Window::physical_cursor_position)
        else {
            return;
        };
        !popovers
            .iter()
            .chain(chevrons.iter())
            .any(|(n, t)| n.contains_point(*t, p))
    };
    if esc || outside {
        out.write(StudioCommand::Viewport(ViewportCmd::CloseSnapPopover));
    }
}
