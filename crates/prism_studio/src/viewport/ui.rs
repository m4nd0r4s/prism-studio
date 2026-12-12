//! The viewport's view in the document area: a toolbar (tools, space, snapping with its steps), the
//! surface that shows the image, and a small bar over the image for the view (shading, projection,
//! grid, frame).
//!
//! ```text
//! ┌ [Select][Move][Rotate][Scale] │ [World][Local] │ [Snap] 0.5 m  15 °  0.1 × ┐
//! │ ┌─────────────────────────────────────────────────────────────────────────┐ │
//! │ │                                          [Lit][Unlit][Wire] [Persp] [#] [F]│ │
//! │ │            the image of the edit and overlay cameras                       │ │
//! │ │ RMB look · MMB pan · Alt+LMB orbit · scroll zoom · F frame                 │ │
//! │ └─────────────────────────────────────────────────────────────────────────┘ │
//! └─────────────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! Built from [`crate::model::Studio::viewport`]; a button sends a [`ViewportCmd`] and the region is
//! built again when the toolbar's look changes. A number field of a snap step does not rebuild it.

use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, NumberSpec, Tooltip, spawn_number_field};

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
    // The toolbar.
    let bar = c
        .spawn((
            Node {
                min_height: Val::Px(38.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(2.0),
                flex_shrink: 0.0,
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            ui::tid("studio.viewport.toolbar"),
            ChildOf(host),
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

    // The stage: the image fills it; the view bar and the hint float over it.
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
    // Two groups, each one that does not break: the shading modes, and the view's three switches
    // (icons: the names are in the tooltips). Together they are narrower than a narrow document
    // area, so the box has no empty corner and no button on a line of its own.
    let view_bar = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(10.0),
                top: Val::Px(10.0),
                max_width: Val::Percent(96.0),
                padding: UiRect::all(Val::Px(3.0)),
                column_gap: Val::Px(2.0),
                row_gap: Val::Px(2.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::FlexEnd,
                flex_wrap: FlexWrap::Wrap,
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED).with_alpha(0.92)),
            ui::tid("studio.viewport.view_bar"),
            Name::new("studio.viewport.view_bar"),
            ChildOf(stage),
        ))
        .id();
    let group = |c: &mut Commands, id: &'static str| {
        c.spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid(id),
            Name::new(id),
            ChildOf(view_bar),
        ))
        .id()
    };
    let shading = group(c, "studio.viewport.shading_group");
    for m in Shading::ALL {
        seg(
            c,
            theme,
            shading,
            format!("studio.viewport.shading.{}", m.label().to_lowercase()),
            m.label(),
            None,
            s.shading == m,
            ViewportCmd::SetShading(m),
            Some((
                match m {
                    Shading::Lit => "Shade with the scene's lights",
                    Shading::Unlit => "Flat: the scene's lights are off",
                    Shading::Wireframe => "Triangle edges over the shading",
                },
                "",
            )),
        );
    }
    let switches = group(c, "studio.viewport.switch_group");
    seg(
        c,
        theme,
        switches,
        "studio.viewport.projection".into(),
        if s.orthographic { "Ortho" } else { "Persp" },
        None,
        false,
        ViewportCmd::ToggleProjection,
        Some(("Perspective or orthographic camera", "")),
    );
    seg(
        c,
        theme,
        switches,
        "studio.viewport.grid".into(),
        "",
        Some(Icon::Grid),
        s.grid,
        ViewportCmd::ToggleGrid,
        Some(("Show the ground grid", "")),
    );
    seg(
        c,
        theme,
        switches,
        "studio.viewport.frame".into(),
        "",
        Some(Icon::Frame),
        false,
        ViewportCmd::Frame(FrameWhat::Selection),
        Some(("Frame the selection (everything with none selected)", "F")),
    );
    c.spawn((
        Text::new(
            "Right mouse: look, WASD fly · Middle: pan · Alt+Left: orbit · Scroll: zoom · F: frame",
        ),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            bottom: Val::Px(8.0),
            max_width: Val::Percent(70.0),
            ..default()
        },
        bevy_prism::inspector::widgets::kit::common::inert(),
        ChildOf(stage),
    ));
}
