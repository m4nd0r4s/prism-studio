//! The viewport's view in the document area (SH3): the surface that shows the image fills the
//! stage, and the toolbar floats over it at the top left.
//!
//! ```text
//! ┌ [Select][Move][Rotate][Scale] │ [World][Local] │ [Snap] 0.5 m 15 ° 0.1 × │ ┐
//! │ [Camera ▾] [Lit ▾] [Overlays ▾] [Frame]        (banner: Edit scene · …)    │
//! │                                                                            │
//! │            the image of the edit and overlay cameras                       │
//! │ Edit World · Lit · 12 entities     RMB look · MMB pan · Alt+LMB orbit … │
//! └────────────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! `Camera ▾`, `Lit ▾` and `Overlays ▾` open menus ([`VpMenu`]); a choice is a [`ViewportCmd`].
//!
//! Built from [`crate::model::Studio::viewport`]; a button sends a [`ViewportCmd`] and the region is
//! built again when the toolbar's look changes. A number field of a snap step does not rebuild it.

use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, MenuChosen, MenuEntry, MenuItem, NumberSpec, Tooltip, spawn_number_field,
};

use super::ViewportSurface;
use super::gizmo::{Space, Tool};
use super::model::{FrameWhat, Shading, ViewportCmd};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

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

/// The three menu buttons of the toolbar.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpMenu {
    /// Projection, field of view, fly speed.
    Camera,
    /// Lit, Unlit, Wire.
    Shading,
    /// Grid, stats.
    Overlays,
}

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

fn divider(c: &mut Commands, theme: &PrismTheme, parent: Entity) {
    c.spawn((
        Node {
            width: Val::Px(1.0),
            height: Val::Px(18.0),
            margin: UiRect::horizontal(Val::Px(4.0)),
            ..default()
        },
        BackgroundColor(theme.color(token::BORDER_SUBTLE)),
        ChildOf(parent),
    ));
}

#[allow(clippy::too_many_arguments)]
fn seg(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: String,
    label: &str,
    icon: Option<Icon>,
    on: bool,
    cmd: ViewportCmd,
    tip: Option<(&str, &str)>,
) {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        label,
        icon,
        None,
        if on {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Viewport(cmd),
        true,
    );
    if let Some((text, key)) = tip {
        let t = Tooltip::new(text);
        c.entity(b)
            .insert(if key.is_empty() { t } else { t.kbd(key) });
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
            width: Val::Px(78.0),
            flex_shrink: 0.0,
            ..default()
        },
    ));
}

/// The items of a toolbar menu, from the settings. A tick marks what is on.
pub fn menu_items(which: VpMenu, s: &super::model::ViewportSettings) -> Vec<MenuItem> {
    let entry = |id: String, label: String, on: bool| -> MenuItem {
        let e = MenuEntry::new(id, label);
        if on { e.icon(Icon::Check) } else { e }.into()
    };
    match which {
        VpMenu::Shading => Shading::ALL
            .into_iter()
            .map(|m| {
                entry(
                    format!("shading:{}", m.label()),
                    m.label().into(),
                    s.shading == m,
                )
            })
            .collect(),
        VpMenu::Overlays => vec![
            entry("grid".into(), "Grid".into(), s.grid),
            entry("stats".into(), "Stats".into(), s.stats),
        ],
        VpMenu::Camera => {
            let mut v = vec![
                entry("persp".into(), "Perspective".into(), !s.orthographic),
                entry("ortho".into(), "Orthographic".into(), s.orthographic),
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

/// What a toolbar menu choice does, from its id.
pub fn menu_command(which: VpMenu, id: &str) -> Option<ViewportCmd> {
    let num = |p: &str| id.strip_prefix(p).and_then(|n| n.parse::<f32>().ok());
    Some(match (which, id) {
        (VpMenu::Shading, _) => {
            let m = Shading::ALL
                .into_iter()
                .find(|m| id.strip_prefix("shading:") == Some(m.label()))?;
            ViewportCmd::SetShading(m)
        }
        (VpMenu::Overlays, "grid") => ViewportCmd::ToggleGrid,
        (VpMenu::Overlays, "stats") => ViewportCmd::ToggleStats,
        (VpMenu::Camera, "persp") => ViewportCmd::SetOrthographic(false),
        (VpMenu::Camera, "ortho") => ViewportCmd::SetOrthographic(true),
        (VpMenu::Camera, _) => match (num("fov:"), num("speed:")) {
            (Some(f), _) => ViewportCmd::SetFov(f),
            (_, Some(v)) => ViewportCmd::SetFlySpeed(v),
            _ => return None,
        },
        _ => return None,
    })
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
        crate::details_ui::open_below(w, target, items, false);
    });
}

/// A choice in a toolbar menu.
pub fn on_menu_chosen(
    ev: On<MenuChosen>,
    buttons: Query<&VpMenu>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(&which) = buttons.get(ev.entity) else {
        return;
    };
    if let Some(cmd) = menu_command(which, &ev.id) {
        out.write(StudioCommand::Viewport(cmd));
    }
}

fn menu_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    which: VpMenu,
    id: &'static str,
    label: &str,
    tip: &str,
) {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        label,
        Some(Icon::ChevronDown),
        None,
        ButtonKind::Ghost,
        StudioCommand::Viewport(ViewportCmd::Frame(FrameWhat::Selection)),
        true,
    );
    c.entity(b)
        .remove::<ui::StudioButton>()
        .insert((which, Tooltip::new(tip.to_string())));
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
    // The stage: the image fills it; the toolbar, the banner and the chips float over it.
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
    // The toolbar, an overlay at the top left. It wraps below the stage's width.
    let bar = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(10.0),
                top: Val::Px(10.0),
                max_width: Val::Percent(96.0),
                padding: UiRect::all(Val::Px(3.0)),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(2.0),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.92)),
            ui::tid("studio.viewport.toolbar"),
            Name::new("studio.viewport.toolbar"),
            ChildOf(stage),
        ))
        .id();
    for t in Tool::ALL {
        seg(
            c,
            theme,
            bar,
            format!("studio.viewport.tool.{}", t.label().to_lowercase()),
            t.label(),
            Some(tool_icon(t)),
            s.tool == t,
            ViewportCmd::SetTool(t),
            Some((t.label(), t.key())),
        );
    }
    divider(c, theme, bar);
    for (label, space, tip) in [
        ("World", Space::World, "Gizmo along the world axes"),
        (
            "Local",
            Space::Local,
            "Gizmo along the selection's own axes",
        ),
    ] {
        seg(
            c,
            theme,
            bar,
            format!("studio.viewport.space.{}", label.to_lowercase()),
            label,
            None,
            s.space == space,
            ViewportCmd::SetSpace(space),
            Some((tip, "")),
        );
    }
    divider(c, theme, bar);
    // The snap toggle and its three steps are one unit: when the toolbar wraps, they move together
    // (a step on a line of its own, without its toggle, read as a stray number).
    let snap = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.viewport.snap_group"),
            Name::new("studio.viewport.snap_group"),
            ChildOf(bar),
        ))
        .id();
    seg(
        c,
        theme,
        snap,
        "studio.viewport.snap".into(),
        "Snap",
        None,
        s.snap_on,
        ViewportCmd::ToggleSnap,
        Some((
            "Snap moves, turns and scales to steps (Ctrl flips it while dragging)",
            "Ctrl",
        )),
    );
    step_field(c, theme, snap, StepKind::Translate, s.snap.translate, "m");
    step_field(
        c,
        theme,
        snap,
        StepKind::Rotate,
        s.snap.rotate.to_degrees(),
        "°",
    );
    step_field(c, theme, snap, StepKind::Scale, s.snap.scale, "×");
    divider(c, theme, bar);
    // The view's own menus and the frame button: one group that does not break.
    let view = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.viewport.view_group"),
            Name::new("studio.viewport.view_group"),
            ChildOf(bar),
        ))
        .id();
    menu_button(
        c,
        theme,
        view,
        VpMenu::Camera,
        "studio.viewport.camera_menu",
        if s.orthographic { "Ortho" } else { "Persp" },
        "Camera: projection, field of view, fly speed",
    );
    menu_button(
        c,
        theme,
        view,
        VpMenu::Shading,
        "studio.viewport.shading_menu",
        s.shading.label(),
        "View mode: Lit, Unlit, Wire",
    );
    menu_button(
        c,
        theme,
        view,
        VpMenu::Overlays,
        "studio.viewport.overlays_menu",
        "Overlays",
        "Overlays: grid, stats",
    );
    seg(
        c,
        theme,
        view,
        "studio.viewport.frame".into(),
        "",
        Some(Icon::Frame),
        false,
        ViewportCmd::Frame(FrameWhat::Selection),
        Some(("Frame the selection (everything with none selected)", "F")),
    );
    // Prefab mode (F2): the prefab is edited alone, in a neutral environment.
    if super::prefab_mode(studio) {
        let name = studio
            .scene
            .current
            .as_deref()
            .and_then(|r| r.rsplit('/').next())
            .unwrap_or("prefab");
        let pill = c
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Px(8.0),
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_INFO_DIM)),
                ui::tid("studio.viewport.prefab_mode"),
                Name::new("studio.viewport.prefab_mode"),
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(stage),
            ))
            .id();
        c.spawn((
            Text::new(format!("Prefab mode \u{b7} {name} \u{b7} shown alone")),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(pill),
        ));
    }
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
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(stage),
            ))
            .id();
        c.spawn((
            Text::new("Edit scene \u{b7} the game runs separately"),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(banner),
        ));
    }
    // Bottom left: what the view is (and, with Stats on, what it costs).
    let entities = studio
        .scene
        .scene
        .as_ref()
        .map_or(0, |sc| sc.entities.len());
    let mut chip = format!("Edit World \u{b7} {}", s.shading.label());
    if s.stats {
        chip.push_str(&format!(" \u{b7} {entities} entities"));
    }
    c.spawn((
        Text::new(chip),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            bottom: Val::Px(8.0),
            ..default()
        },
        ui::tid("studio.viewport.chip"),
        bevy_prism::inspector::widgets::kit::common::inert(),
        ChildOf(stage),
    ));
    c.spawn((
        Text::new("RMB look, WASD fly \u{b7} MMB pan \u{b7} Alt+LMB orbit \u{b7} scroll zoom \u{b7} F frame"),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            bottom: Val::Px(8.0),
            max_width: Val::Percent(60.0),
            ..default()
        },
        bevy_prism::inspector::widgets::kit::common::inert(),
        ChildOf(stage),
    ));
}
