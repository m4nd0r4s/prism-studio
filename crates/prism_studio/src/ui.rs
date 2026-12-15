//! Small UI helpers shared by the hub, the workspace and the pages: buttons that send a
//! [`StudioCommand`], clickable rows, text, a scroll area. They are built from the shell's own kit
//! and theme, so the Studio's UI is the shell's UI.
//!
//! Observers are global and keyed on a component (the kit's rule: an observer is an entity, and
//! the budgets count entities), never one per button.

use std::borrow::Cow;

use bevy::ecs::template::EntityTemplate;
use bevy::ecs::world::CommandQueue;
use bevy::feathers::controls::FeathersScrollbar;
use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::{PointerClick, PointerOut, PointerOver};
use bevy::prelude::*;
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::{Activate, ControlOrientation, ScrollArea};
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
pub use bevy_prism::inspector::widgets::kit::common::tid;
use bevy_prism::inspector::widgets::kit::common::{focusable, inert};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_button};

use crate::commands::StudioCommand;

/// A button that sends this command when activated.
#[derive(Component, Clone, Debug)]
pub struct StudioButton(pub StudioCommand);

/// A row that sends this command when clicked, and lights up under the pointer.
#[derive(Component, Clone, Debug)]
pub struct Clickable {
    /// What a click does.
    pub command: StudioCommand,
    /// The colour at rest.
    pub rest: Color,
    /// The colour under the pointer.
    pub hover: Color,
}

/// A small control that is a button without a command of its own: it lights up under the pointer
/// and sends `Activate` on a click and on `Enter`/`Space`, and the component that names what it is
/// (`RefClear`, `MenuButton`, ...) decides what that does. A click on it is its own: it stops there,
/// so no row or panel behind it sees it (a `Clickable` that sent a command here once deselected the
/// entity under the Details panel).
#[derive(Component, Clone, Copy, Debug)]
pub struct ActionRow {
    /// The colour at rest.
    pub rest: Color,
    /// The colour under the pointer.
    pub hover: Color,
}

/// Registers the observers of [`StudioButton`], [`Clickable`] and [`ActionRow`].
pub fn plugin(app: &mut App) {
    app.add_observer(on_activate)
        .add_observer(on_click)
        .add_observer(on_over)
        .add_observer(on_out)
        .add_observer(on_action_click)
        .add_observer(on_action_key)
        .add_observer(on_action_over)
        .add_observer(on_action_out);
}

fn on_action_click(
    mut ev: On<PointerClick>,
    rows: Query<Has<InteractionDisabled>, With<ActionRow>>,
    mut commands: Commands,
) {
    if ev.button != bevy::picking::pointer::PointerButton::Primary {
        return;
    }
    let Ok(disabled) = rows.get(ev.entity) else {
        return;
    };
    ev.propagate(false);
    if !disabled {
        commands.trigger(Activate { entity: ev.entity });
    }
}

fn on_action_key(
    mut ev: On<bevy::input_focus::FocusedInput<bevy::input::keyboard::KeyboardInput>>,
    rows: Query<Has<InteractionDisabled>, With<ActionRow>>,
    mut commands: Commands,
) {
    use bevy::input::keyboard::Key;
    let hop = ev.event_target();
    let Ok(disabled) = rows.get(hop) else { return };
    if ev.original_event_target() != hop || ev.input.state != bevy::input::ButtonState::Pressed {
        return;
    }
    if matches!(ev.input.logical_key, Key::Enter | Key::Space) {
        ev.propagate(false);
        if !disabled {
            commands.trigger(Activate { entity: hop });
        }
    }
}

fn on_action_over(ev: On<PointerOver>, mut rows: Query<(&ActionRow, &mut BackgroundColor)>) {
    if let Ok((r, mut bg)) = rows.get_mut(ev.event_target()) {
        bg.0 = r.hover;
    }
}

fn on_action_out(ev: On<PointerOut>, mut rows: Query<(&ActionRow, &mut BackgroundColor)>) {
    if let Ok((r, mut bg)) = rows.get_mut(ev.event_target()) {
        bg.0 = r.rest;
    }
}

fn on_activate(
    ev: On<Activate>,
    buttons: Query<&StudioButton>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(b) = buttons.get(ev.entity) {
        out.write(b.0.clone());
    }
}

fn on_click(ev: On<PointerClick>, rows: Query<&Clickable>, mut out: MessageWriter<StudioCommand>) {
    if ev.button != bevy::picking::pointer::PointerButton::Primary {
        return;
    }
    if let Ok(r) = rows.get(ev.event_target()) {
        out.write(r.command.clone());
    }
}

fn on_over(ev: On<PointerOver>, mut rows: Query<(&Clickable, &mut BackgroundColor)>) {
    if let Ok((r, mut bg)) = rows.get_mut(ev.event_target()) {
        bg.0 = r.hover;
    }
}

fn on_out(ev: On<PointerOut>, mut rows: Query<(&Clickable, &mut BackgroundColor)>) {
    if let Ok((r, mut bg)) = rows.get_mut(ev.event_target()) {
        bg.0 = r.rest;
    }
}

/// Runs `f` with `Commands` and the theme, then applies them to the world at once. For code that
/// has a `&mut World` (a page's body function).
pub fn build<R>(world: &mut World, f: impl FnOnce(&mut Commands, &PrismTheme) -> R) -> R {
    let theme = world.resource::<PrismTheme>().clone();
    let mut queue = CommandQueue::default();
    let r = {
        let mut c = Commands::new(&mut queue, world);
        f(&mut c, &theme)
    };
    queue.apply(world);
    r
}

/// A button with a label and an icon that sends `command`.
#[allow(clippy::too_many_arguments)]
pub fn button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: impl Into<Cow<'static, str>>,
    label: &str,
    icon: Option<Icon>,
    kbd: Option<&str>,
    kind: ButtonKind,
    command: StudioCommand,
    enabled: bool,
) -> Entity {
    let b = spawn_button(c, theme, parent, id, label, icon, kbd, kind, Pillar::Tools);
    c.entity(b).insert(StudioButton(command));
    if !enabled {
        c.entity(b).insert(InteractionDisabled);
    }
    b
}

/// A line of text in a role and a colour token.
pub fn label(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    role: TextRole,
    color: bevy::feathers::theme::ThemeToken,
    s: impl Into<String>,
) -> Entity {
    c.spawn((
        Text::new(s),
        theme.text(role),
        TextColor(theme.color(color)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        inert(),
        ChildOf(parent),
    ))
    .id()
}

/// A one-line text that shrinks with `…` when its row is too narrow, and says the whole text in its
/// tooltip. The box may shrink (`min_width: 0`) and clips. Use it for a name, a count or a path
/// next to other things in a row.
pub fn fit_label(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    role: TextRole,
    color: bevy::feathers::theme::ThemeToken,
    s: impl Into<String>,
) -> Entity {
    let s = s.into();
    c.spawn((
        Text::new(s.clone()),
        theme.text(role),
        TextColor(theme.color(color)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        Node {
            flex_shrink: 1.0,
            min_width: Val::Px(0.0),
            overflow: Overflow::clip(),
            ..default()
        },
        bevy_prism::inspector::widgets::kit::ellipsis::Ellipsis::new(s.clone()),
        crate::fields::AutoTip,
        inert(),
        ChildOf(parent),
    ))
    .id()
}

/// A text that wraps to the width of its column (a warning, a note, a reason): never one long line
/// that leaves the panel. The parent must give it a width (a column that stretches its children).
pub fn note(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    role: TextRole,
    color: bevy::feathers::theme::ThemeToken,
    s: impl Into<String>,
) -> Entity {
    c.spawn((
        Text::new(s),
        theme.text(role),
        TextColor(theme.color(color)),
        TextLayout::linebreak(LineBreak::WordOrCharacter),
        Node {
            width: Val::Percent(100.0),
            min_width: Val::Px(0.0),
            flex_shrink: 0.0,
            ..default()
        },
        inert(),
        ChildOf(parent),
    ))
    .id()
}

/// An icon glyph in a colour.
pub fn icon(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    icon: Icon,
    px: f32,
    color: bevy::feathers::theme::ThemeToken,
) -> Entity {
    c.spawn((
        Text::new(icon.glyph().to_string()),
        theme.icon(px),
        bevy_prism::inspector::fonts::ICON_LINE_HEIGHT,
        TextColor(theme.color(color)),
        inert(),
        ChildOf(parent),
    ))
    .id()
}

/// A horizontal container.
pub fn hbox(c: &mut Commands, parent: Entity, gap: f32) -> Entity {
    c.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(gap),
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

/// A vertical container.
pub fn vbox(c: &mut Commands, parent: Entity, gap: f32) -> Entity {
    c.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(gap),
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

/// A row that is a click target for `command`.
pub fn clickable_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    node: Node,
    command: StudioCommand,
) -> Entity {
    let rest = Color::NONE;
    let hover = theme.color(token::SURFACE_HIGH);
    c.spawn((
        node,
        BackgroundColor(rest),
        Clickable {
            command,
            rest,
            hover,
        },
        EntityCursor::System(SystemCursorIcon::Pointer),
        focusable(),
        ChildOf(parent),
    ))
    .id()
}

/// A small control under `parent` that sends `Activate` when clicked (see [`ActionRow`]); give it
/// the component that says what it does. Use this, never [`clickable_row`] with a throwaway
/// command: a `Clickable` always sends its command.
pub fn action_row(c: &mut Commands, theme: &PrismTheme, parent: Entity, node: Node) -> Entity {
    let rest = Color::NONE;
    let hover = theme.color(token::SURFACE_HIGH);
    c.spawn((
        node,
        BackgroundColor(rest),
        ActionRow { rest, hover },
        EntityCursor::System(SystemCursorIcon::Pointer),
        focusable(),
        ChildOf(parent),
    ))
    .id()
}

/// A scroll area under `parent` (wheel, trackpad and a scrollbar); returns the column to fill.
pub fn scroll_area(c: &mut Commands, parent: Entity) -> Entity {
    let body = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                min_width: Val::Px(0.0),
                align_items: AlignItems::Stretch,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let scroll = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                padding: UiRect::all(Val::Px(8.0)),
                overflow: Overflow::scroll_y(),
                align_items: AlignItems::Stretch,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            ScrollArea,
            ChildOf(body),
        ))
        .id();
    c.spawn_scene(bsn! {
        @FeathersScrollbar {
            @target: {EntityTemplate::from(scroll)},
            @orientation: {ControlOrientation::Vertical},
            @auto_hide: {true},
        }
    })
    .insert((
        Node {
            width: Val::Px(8.0),
            border_radius: BorderRadius::all(Val::Px(3.0)),
            ..default()
        },
        ChildOf(body),
    ));
    scroll
}

/// A rounded chip with an icon and a text, tinted by a token (the build status).
pub fn chip(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    glyph: Icon,
    text: &str,
    color: bevy::feathers::theme::ThemeToken,
) -> Entity {
    let root = c
        .spawn((
            Node {
                height: Val::Px(22.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(5.0),
                border_radius: BorderRadius::all(Val::Px(11.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            ChildOf(parent),
        ))
        .id();
    icon(c, theme, root, glyph, 12.0, color);
    label(
        c,
        theme,
        root,
        TextRole::CaptionStrong,
        token::TEXT_PRIMARY,
        text,
    );
    root
}

/// A one-line text that shortens itself **in the middle** with `…` to the width of its box
/// (`~/dev/.personal/…/prism-studio`): the end of a path is what tells projects apart, so that is
/// kept. The text is monospace, so the width of one character is measured from the text as it is
/// shown and the number that fit follows (one or two frames after a resize). The box is the
/// text's parent: it must be allowed to shrink (`min_width: 0`, a flex child) and clip.
#[derive(Component, Clone, Debug)]
pub struct MiddleEllipsis {
    /// The whole text.
    pub full: String,
}

/// The `full` text cut to `fit` characters with a `…` in the middle, the tail longer than the head.
pub fn middle_cut(full: &str, fit: usize) -> String {
    let chars: Vec<char> = full.chars().collect();
    if chars.len() <= fit {
        return full.to_string();
    }
    if fit < 5 {
        // hardly any room: what tells projects apart is the end
        let tail = fit.saturating_sub(1);
        let mut out = String::from("…");
        out.extend(&chars[chars.len() - tail..]);
        return out;
    }
    let keep = fit - 1;
    let head = keep * 2 / 5;
    let tail = keep - head;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

/// Fits every [`MiddleEllipsis`] to its box. Writes only when the shown text changes.
pub fn middle_ellipsis(
    mut texts: Query<(&mut Text, &MiddleEllipsis, &ComputedNode, &ChildOf)>,
    boxes: Query<&ComputedNode>,
) {
    for (mut text, m, own, parent) in &mut texts {
        let Ok(container) = boxes.get(parent.parent()) else {
            continue;
        };
        let k = own.inverse_scale_factor();
        let (own_w, avail) = (
            own.size().x * k,
            container.size().x * container.inverse_scale_factor(),
        );
        let shown = text.0.chars().count();
        if own_w < 1.0 || avail < 1.0 || shown == 0 {
            continue;
        }
        let per_char = own_w / shown as f32;
        let fit = (avail / per_char).floor() as usize;
        let want = middle_cut(&m.full, fit);
        if text.0 != want {
            text.0 = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_cut_in_the_middle_and_keeps_its_end() {
        let p = "~/dev/.personal/prism-studio";
        assert_eq!(middle_cut(p, 40), p);
        let cut = middle_cut(p, 16);
        assert_eq!(cut.chars().count(), 16, "{cut}");
        assert!(
            cut.starts_with("~/d") && cut.ends_with("sm-studio"),
            "{cut}"
        );
        assert!(cut.contains('…'));
        // hardly any room: the end, with the ellipsis
        assert_eq!(middle_cut(p, 4), "…dio");
    }
}
