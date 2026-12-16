//! The middle and right columns of the input editor (item I9/8): the action's form, its binding
//! cards, the "Add binding" popover, the response section and the live test panel, and the
//! responsive layout that moves them.
//!
//! ```text
//! ┌ header card ───────────────────────────────┐   ┌ Live test ─────────┐
//! │ Name     [fire            ] [Rename]       │   │ fire      ( up )   │
//! │ Kind     [Button|Axis|Vec2]                │   │ move  ● -0.40      │
//! │ Context  [none|game|menu]                  │   │ ▕──────┃▇▇──────▏  │
//! ├ BINDINGS (2)                [+ Add binding]┤   │ look  ● 0.1, 0.8   │
//! │ ⋮⋮ [⌨] [Shift] + [A]                    ✕ │   │       ◯ ⊹          │
//! │ ⋮⋮ [▦] Keys, four directions            ✕ │   └────────────────────┘
//! │       up    [W ✕] [Listen]                 │
//! ├ Response ──────────────────────────────────┤
//! │ Dead zone [━━━━━━━ 0.15]   Invert [ ]      │
//! └────────────────────────────────────────────┘
//! ```
//!
//! Every row is a label column and a control column: nothing in the form wraps, so a row never
//! has to know its own height (a wrapped flex row in a column that may shrink collapses, which is
//! how the old chip wall overlapped itself). The popover is a panel in the flow, not a floating
//! layer: the form scrolls, and a floating layer would be clipped by it.

use std::collections::HashSet;

use bevy::input::ButtonInput;
use bevy::input::gamepad::Gamepad;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;
use bevy::picking::events::{PointerDrag, PointerDragDrop, PointerDragEnd, PointerDragEnter};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, NumberSpec, Tooltip, spawn_enum_field, spawn_number_field,
    spawn_toggle_field,
};
use prism_studio_core::input_map::{self as im, Binding, InputMap, Kind};

use super::model::{InputCmd, Listen, LiveSource, slots_of};
use super::view::{
    Banner, ConflictMark, DeadzoneCtl, Field, InvertCtl, Live, LiveValues, chip_button, column,
    devices, showing, text_field, warn_box,
};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

// ---- the layout ----------------------------------------------------------------------------

/// A part of the tab the responsive layout moves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Host,
    Actions,
    /// Holds the form and the live panel: side by side when wide, one under the other when not.
    Right,
    Editor,
    Live,
}

/// How the tab is laid out for its width.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InputLayout {
    /// Three columns.
    #[default]
    Wide,
    /// The action list, then the form with the live panel under it.
    Medium,
    /// The action list on top, the form with the live panel under it below.
    Narrow,
}

impl InputLayout {
    /// The layout for a width in logical pixels.
    pub fn for_width(w: f32) -> InputLayout {
        if w >= 900.0 {
            InputLayout::Wide
        } else if w >= 600.0 {
            InputLayout::Medium
        } else {
            InputLayout::Narrow
        }
    }
}

/// A row of the form: a label and its control, side by side (stacked when the tab is narrow).
#[derive(Component, Clone, Copy, Debug)]
pub struct FormRow;

/// The label of a [`FormRow`].
#[derive(Component, Clone, Copy, Debug)]
pub struct FormLabel;

/// The control box of a [`FormRow`].
#[derive(Component, Clone, Copy, Debug)]
pub struct FormControl;

/// A row of a title and a button (stacked when the tab is narrow).
#[derive(Component, Clone, Copy, Debug)]
pub struct HeadRow;

fn set(node: &mut Mut<Node>, f: impl FnOnce(&mut Node)) {
    let mut n = node.clone();
    f(&mut n);
    if **node != n {
        **node = n;
    }
}

/// Lays the parts out for the tab's width (or the width the checks cap it to).
#[allow(clippy::type_complexity)]
pub fn responsive(
    studio: Res<Studio>,
    mut layout: ResMut<InputLayout>,
    mut commands: Commands,
    mut parts: Query<
        (Entity, &Part, &ComputedNode, &mut Node),
        (
            Without<FormRow>,
            Without<FormLabel>,
            Without<FormControl>,
            Without<HeadRow>,
        ),
    >,
    mut rows: Query<
        (
            &mut Node,
            Option<&FormRow>,
            Option<&FormLabel>,
            Option<&FormControl>,
        ),
        (
            Without<Part>,
            Or<(
                With<FormRow>,
                With<FormLabel>,
                With<FormControl>,
                With<HeadRow>,
            )>,
        ),
    >,
    added: Query<
        (),
        Or<(
            Added<Part>,
            Added<FormRow>,
            Added<FormControl>,
            Added<HeadRow>,
            Added<FormControl>,
        )>,
    >,
    mut last: Local<Option<(InputLayout, Option<u32>)>>,
) {
    let width = parts
        .iter()
        .find(|(_, p, _, _)| **p == Part::Host)
        .map(|(_, _, c, _)| c.size().x * c.inverse_scale_factor());
    let Some(width) = width else { return };
    let mode = InputLayout::for_width(width);
    let cap = studio.input.width_cap.map(|c| c.to_bits());
    if *layout != mode {
        *layout = mode;
    }
    if *last == Some((mode, cap)) && added.is_empty() {
        return;
    }
    *last = Some((mode, cap));
    let narrow = mode == InputLayout::Narrow;
    for (mut node, row, label, control) in &mut rows {
        set(&mut node, |n| match (row.is_some(), label.is_some()) {
            _ if control.is_some() => {
                // beside the label the control shares the row; under it, it is as high as it is
                if narrow {
                    n.flex_grow = 0.0;
                    n.flex_basis = Val::Auto;
                } else {
                    n.flex_grow = 1.0;
                    n.flex_basis = Val::Px(0.0);
                }
            }
            // a form row: label and control side by side, or the label over the control
            (true, _) => {
                n.flex_direction = if narrow {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                };
                n.align_items = if narrow {
                    AlignItems::Stretch
                } else {
                    AlignItems::Center
                };
                n.row_gap = Val::Px(3.0);
            }
            (_, true) => {
                n.width = if narrow { Val::Auto } else { Val::Px(68.0) };
            }
            // a title and a button: one over the other when narrow
            _ => {
                n.flex_direction = if narrow {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                };
                n.align_items = if narrow {
                    AlignItems::FlexStart
                } else {
                    AlignItems::Center
                };
            }
        });
    }
    let capped = studio.input.width_cap;
    for (entity, part, _, mut node) in &mut parts {
        // the wheel goes to the nearest scroll area: only the one that really scrolls has the mark
        let scrolls = match part {
            Part::Right => mode != InputLayout::Wide,
            Part::Editor | Part::Live => mode == InputLayout::Wide,
            _ => true,
        };
        if matches!(part, Part::Right | Part::Editor | Part::Live) {
            if scrolls {
                commands.entity(entity).insert(bevy::ui_widgets::ScrollArea);
            } else {
                commands
                    .entity(entity)
                    .remove::<bevy::ui_widgets::ScrollArea>();
            }
        }
        match part {
            Part::Host => set(&mut node, |n| {
                n.flex_direction = if mode == InputLayout::Narrow {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                };
                match capped {
                    Some(w) => {
                        n.width = Val::Px(w);
                        n.height = Val::Percent(100.0);
                        n.flex_grow = 0.0;
                        n.flex_shrink = 0.0;
                        n.align_self = AlignSelf::FlexStart;
                    }
                    None => {
                        n.width = Val::Auto;
                        n.height = Val::Auto;
                        n.flex_grow = 1.0;
                        n.flex_shrink = 1.0;
                        n.align_self = AlignSelf::Auto;
                    }
                }
            }),
            Part::Actions => set(&mut node, |n| {
                n.flex_shrink = 0.0;
                n.flex_grow = 0.0;
                n.flex_basis = Val::Auto;
                n.min_width = Val::Px(0.0);
                match mode {
                    InputLayout::Wide => {
                        n.width = Val::Px(280.0);
                        n.max_height = Val::Auto;
                    }
                    InputLayout::Medium => {
                        n.width = Val::Px(230.0);
                        n.max_height = Val::Auto;
                    }
                    InputLayout::Narrow => {
                        n.width = Val::Percent(100.0);
                        n.max_height = Val::Px(200.0);
                    }
                }
            }),
            Part::Right => set(&mut node, |n| {
                n.flex_grow = 1.0;
                n.flex_shrink = 1.0;
                n.flex_basis = Val::Px(0.0);
                n.min_width = Val::Px(0.0);
                n.min_height = Val::Px(0.0);
                if mode == InputLayout::Wide {
                    n.flex_direction = FlexDirection::Row;
                    n.overflow = Overflow::visible();
                } else {
                    n.flex_direction = FlexDirection::Column;
                    n.overflow = Overflow::scroll_y();
                }
            }),
            Part::Editor => set(&mut node, |n| {
                n.min_width = Val::Px(0.0);
                if mode == InputLayout::Wide {
                    n.flex_grow = 1.0;
                    n.flex_shrink = 1.0;
                    n.flex_basis = Val::Px(0.0);
                    n.min_width = Val::Px(240.0);
                    n.overflow = Overflow::scroll_y();
                } else {
                    n.flex_grow = 0.0;
                    n.flex_shrink = 0.0;
                    n.flex_basis = Val::Auto;
                    n.overflow = Overflow::visible();
                }
            }),
            Part::Live => set(&mut node, |n| {
                n.min_width = Val::Px(0.0);
                if mode == InputLayout::Wide {
                    n.width = Val::Px(280.0);
                    n.flex_grow = 0.0;
                    n.flex_shrink = 1.0;
                    n.flex_basis = Val::Auto;
                    n.min_width = Val::Px(200.0);
                    n.overflow = Overflow::scroll_y();
                } else {
                    n.width = Val::Auto;
                    n.flex_grow = 0.0;
                    n.flex_shrink = 0.0;
                    n.flex_basis = Val::Auto;
                    n.overflow = Overflow::visible();
                }
            }),
        }
    }
}

// ---- small parts ---------------------------------------------------------------------------

/// A raised rounded panel with a border: a group of the form.
fn card(c: &mut Commands, theme: &PrismTheme, parent: Entity, id: &str) -> Entity {
    c.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            padding: UiRect::all(Val::Px(10.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme.color(token::SURFACE_RAISED)),
        BorderColor::all(theme.color(token::BORDER_SUBTLE)),
        ui::tid(id.to_string()),
        ChildOf(parent),
    ))
    .id()
}

/// A row of a label in its own column and a control in the rest: returns the control's box.
fn form_row(c: &mut Commands, theme: &PrismTheme, parent: Entity, label: &str, id: &str) -> Entity {
    let r = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                min_height: Val::Px(28.0),
                flex_shrink: 0.0,
                ..default()
            },
            FormRow,
            ChildOf(parent),
        ))
        .id();
    let l = ui::label(c, theme, r, TextRole::Caption, token::TEXT_SECONDARY, label);
    c.entity(l).insert((
        Node {
            width: Val::Px(68.0),
            flex_shrink: 0.0,
            ..default()
        },
        FormLabel,
    ));
    c.spawn((
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            ..default()
        },
        FormControl,
        ui::tid(format!("studio.input.form.{id}")),
        ChildOf(r),
    ))
    .id()
}

/// A text that wraps at the width of its box.
fn wrap_label(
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
        Pickable::IGNORE,
        Node {
            flex_shrink: 1.0,
            min_width: Val::Px(0.0),
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

/// A key as a cap: `W`, `Shift`, `Space`.
fn keycap(c: &mut Commands, theme: &PrismTheme, parent: Entity, text: &str) -> Entity {
    let k = c
        .spawn((
            Node {
                min_width: Val::Px(26.0),
                height: Val::Px(24.0),
                padding: UiRect::axes(Val::Px(7.0), Val::Px(0.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect {
                    left: Val::Px(1.0),
                    right: Val::Px(1.0),
                    top: Val::Px(1.0),
                    bottom: Val::Px(2.0),
                },
                border_radius: BorderRadius::all(Val::Px(5.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            BorderColor::all(theme.color(token::BORDER_DEFAULT)),
            ChildOf(parent),
        ))
        .id();
    ui::label(
        c,
        theme,
        k,
        TextRole::SmallStrong,
        token::TEXT_PRIMARY,
        text,
    );
    k
}

/// The device a binding listens to, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Mouse,
    Pad,
    Axis,
    Composite,
}

impl Device {
    /// Of a binding.
    pub fn of(b: &Binding) -> Device {
        match b {
            Binding::Key(_) | Binding::Chord { .. } => Device::Keyboard,
            Binding::Mouse(_) | Binding::Wheel(_) => Device::Mouse,
            Binding::Pad(_) => Device::Pad,
            Binding::PadAxis(_) | Binding::Stick(_) => Device::Axis,
            Binding::Keys { .. } | Binding::KeyAxis { .. } => Device::Composite,
        }
    }

    /// Its icon.
    pub fn icon(self) -> Icon {
        match self {
            Device::Keyboard => Icon::Keyboard,
            Device::Mouse => Icon::Pointer,
            Device::Pad => Icon::Chip,
            Device::Axis => Icon::Sliders,
            Device::Composite => Icon::Grid,
        }
    }

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            Device::Keyboard => "Keyboard",
            Device::Mouse => "Mouse",
            Device::Pad => "Gamepad button",
            Device::Axis => "Gamepad axis or stick",
            Device::Composite => "Keys, as a composite",
        }
    }
}

/// `DPadLeft` as `D-Pad Left`, `LeftTrigger2` as `Left Trigger 2`.
pub fn pad_label(name: &str) -> String {
    let name = name.replace("DPad", "D-Pad");
    let mut s = String::new();
    let mut prev: Option<char> = None;
    for ch in name.chars() {
        if let Some(p) = prev {
            let split = (ch.is_ascii_uppercase() && p != '-' && p != ' ')
                || (ch.is_ascii_digit() && p.is_ascii_alphabetic());
            if split {
                s.push(' ');
            }
        }
        s.push(ch);
        prev = Some(ch);
    }
    s
}

// ---- observers on the form ----------------------------------------------------------------

/// The kind control of the selected action.
#[derive(Component, Clone, Debug)]
pub struct KindCtl(pub String);

/// The context control of the selected action: the contexts, `""` (none) first.
#[derive(Component, Clone, Debug)]
pub struct ContextCtl {
    pub action: String,
    pub options: Vec<String>,
}

/// The kind control of the "new action" row.
#[derive(Component, Clone, Copy, Debug)]
pub struct NewKindCtl;

/// A binding card of the selected action.
#[derive(Component, Clone, Debug)]
pub struct BindingCard {
    pub action: String,
    pub index: usize,
}

/// Something the popover's search narrows down.
#[derive(Component, Clone, Debug)]
pub struct PickerItem {
    pub hay: String,
}

/// A group of the popover (hidden with all its items when none matches).
#[derive(Component, Clone, Debug)]
pub struct PickerGroup {
    pub hay: String,
}

/// The enum controls: kind, context.
pub fn on_enum(
    ev: On<ValueChange<usize>>,
    kind: Query<&KindCtl>,
    ctx: Query<&ContextCtl>,
    new_kind: Query<&NewKindCtl>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(k) = kind.get(ev.source) {
        if let Some(kind) = Kind::ALL.get(ev.value) {
            out.write(StudioCommand::Input(InputCmd::SetKind {
                action: k.0.clone(),
                kind: *kind,
            }));
        }
    } else if let Ok(c) = ctx.get(ev.source) {
        if let Some(context) = c.options.get(ev.value) {
            out.write(StudioCommand::Input(InputCmd::SetContext {
                action: c.action.clone(),
                context: context.clone(),
            }));
        }
    } else if new_kind.contains(ev.source)
        && let Some(kind) = Kind::ALL.get(ev.value)
    {
        out.write(StudioCommand::Input(InputCmd::NewKind(*kind)));
    }
}

/// Hides what the popover's search does not match.
pub fn filter_picker(
    studio: Res<Studio>,
    mut items: Query<(&PickerItem, &mut Node), Without<PickerGroup>>,
    mut groups: Query<(&PickerGroup, &mut Node), Without<PickerItem>>,
    added: Query<(), Added<PickerGroup>>,
    mut last: Local<String>,
) {
    if *last == studio.input.add_search && added.is_empty() {
        return;
    }
    last.clone_from(&studio.input.add_search);
    let q = studio.input.add_search.trim().to_lowercase();
    let show = |hay: &str| q.is_empty() || hay.contains(&q);
    for (i, mut n) in &mut items {
        let d = if show(&i.hay) {
            Display::Flex
        } else {
            Display::None
        };
        if n.display != d {
            n.display = d;
        }
    }
    for (g, mut n) in &mut groups {
        let d = if show(&g.hay) {
            Display::Flex
        } else {
            Display::None
        };
        if n.display != d {
            n.display = d;
        }
    }
}

// ---- the form ------------------------------------------------------------------------------

/// Builds the form of the selected action (or the empty state) into `parent`.
#[allow(clippy::too_many_arguments)]
pub fn editor_column(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    map: &InputMap,
    conflicts: &[im::Conflict],
    sel: Option<&str>,
    rel: &str,
) {
    let col = column(c, parent, None, "studio.input.editor", Part::Editor);
    if let Some(n) = studio.input_notice() {
        let l = wrap_label(c, theme, col, TextRole::Caption, token::STATUS_WARNING, n);
        c.entity(l)
            .insert((Banner::Notice, ui::tid("studio.input.notice")));
    }
    if let Some(w) = &studio.input.warn {
        warn_box(c, theme, col, studio, w);
    }
    let Some(a) = sel.and_then(|s| map.find(s)).map(|i| &map.actions[i]) else {
        ui::label(
            c,
            theme,
            col,
            TextRole::Body,
            token::TEXT_TERTIARY,
            "No action yet: add one on the left.",
        );
        wrap_label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{rel} · scripts read an action as input::pressed(Action::Fire)"),
        );
        return;
    };
    header_card(c, theme, col, studio, map, a);
    bindings_section(c, theme, col, studio, a, conflicts);
    if im::has_analog(a.kind) {
        response_card(c, theme, col, a);
    }
}

fn header_card(
    c: &mut Commands,
    theme: &PrismTheme,
    col: Entity,
    studio: &Studio,
    map: &InputMap,
    a: &im::Action,
) {
    let card = card(c, theme, col, "studio.input.header");
    // name, edited in place
    let r = form_row(c, theme, card, "Name", "name");
    let rename = if studio.input.rename_text.is_empty() {
        a.name.clone()
    } else {
        studio.input.rename_text.clone()
    };
    text_field(c, theme, r, "studio.input.rename", &rename, Field::Rename);
    let b = ui::button(
        c,
        theme,
        r,
        "studio.input.rename.go",
        "Rename",
        None,
        None,
        ButtonKind::Secondary,
        StudioCommand::Input(InputCmd::RenameFromField),
        true,
    );
    c.entity(b).insert(Tooltip::new(
        "Rename the action and every Action::Name in the scripts",
    ));
    // kind
    let r = form_row(c, theme, card, "Kind", "kind");
    let k = spawn_enum_field(
        c,
        theme,
        r,
        "studio.input.kind",
        EnumSpec::new(Kind::ALL.iter().map(|k| k.name())),
        Kind::ALL.iter().position(|k| *k == a.kind).unwrap_or(0),
    );
    c.entity(k).insert(KindCtl(a.name.clone()));
    // context
    let r = form_row(c, theme, card, "Context", "context");
    let mut options = im::contexts(map);
    options.insert(0, String::new());
    let labels: Vec<String> = options
        .iter()
        .map(|o| {
            if o.is_empty() {
                "none".to_string()
            } else {
                o.clone()
            }
        })
        .collect();
    let at = options.iter().position(|o| *o == a.context).unwrap_or(0);
    let e = spawn_enum_field(
        c,
        theme,
        r,
        "studio.input.context.pick",
        EnumSpec::new(labels),
        at,
    );
    c.entity(e).insert(ContextCtl {
        action: a.name.clone(),
        options,
    });
    let r = form_row(c, theme, card, "New", "newctx");
    text_field(
        c,
        theme,
        r,
        "studio.input.context",
        &studio.input.context_text,
        Field::Context,
    );
    let b = ui::button(
        c,
        theme,
        r,
        "studio.input.context.go",
        "Set",
        None,
        None,
        ButtonKind::Secondary,
        StudioCommand::Input(InputCmd::SetContextFromField),
        true,
    );
    c.entity(b).insert(Tooltip::new(
        "Put the action in the context the field names (empty: none); two actions conflict only inside one context",
    ));
    wrap_label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("Action::{} in scripts", im::variant_name(&a.name)),
    );
}

fn bindings_section(
    c: &mut Commands,
    theme: &PrismTheme,
    col: Entity,
    studio: &Studio,
    a: &im::Action,
    conflicts: &[im::Conflict],
) {
    // the title and the add button
    let head = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                min_height: Val::Px(30.0),
                margin: UiRect::top(Val::Px(6.0)),
                flex_shrink: 0.0,
                ..default()
            },
            HeadRow,
            ui::tid("studio.input.section.bindings"),
            ChildOf(col),
        ))
        .id();
    let t = ui::label(
        c,
        theme,
        head,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("BINDINGS ({})", a.bindings.len()),
    );
    c.entity(t).insert(Node {
        flex_grow: 1.0,
        ..default()
    });
    let open = studio.input.add_open;
    let add = ui::button(
        c,
        theme,
        head,
        "studio.input.add",
        if open { "Close" } else { "Add binding" },
        Some(if open { Icon::Close } else { Icon::Plus }),
        None,
        if open {
            ButtonKind::Secondary
        } else {
            ButtonKind::Primary
        },
        StudioCommand::Input(InputCmd::AddOpen(!open)),
        true,
    );
    c.entity(add).insert(Tooltip::new(
        "Press an input, or pick one from the list, to bind it to this action",
    ));
    if open {
        add_panel(c, theme, col, studio, a);
    }
    if a.bindings.is_empty() && !open {
        let e = c
            .spawn((
                Node {
                    padding: UiRect::all(Val::Px(14.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BorderColor::all(theme.color(token::BORDER_SUBTLE)),
                ui::tid("studio.input.empty"),
                ChildOf(col),
            ))
            .id();
        wrap_label(
            c,
            theme,
            e,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Nothing drives this action yet: Add binding.",
        );
    }
    let list = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(col),
        ))
        .id();
    for (i, b) in a.bindings.iter().enumerate() {
        binding_card(c, theme, list, studio, a, i, b, conflicts);
    }
}

/// One binding as a card: grip, device, what it is (key caps), conflict, remove.
#[allow(clippy::too_many_arguments)]
fn binding_card(
    c: &mut Commands,
    theme: &PrismTheme,
    list: Entity,
    studio: &Studio,
    a: &im::Action,
    i: usize,
    b: &Binding,
    conflicts: &[im::Conflict],
) {
    let shared: Vec<&im::Conflict> = im::inputs_of(b)
        .iter()
        .filter_map(|inp| {
            conflicts
                .iter()
                .find(|c| c.input == *inp && c.actions.contains(&a.name))
        })
        .collect();
    let card = c
        .spawn((
            Node {
                align_items: AlignItems::FlexStart,
                column_gap: Val::Px(8.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            BindingCard {
                action: a.name.clone(),
                index: i,
            },
            ui::tid(format!("studio.input.binding.{i}")),
            ChildOf(list),
        ))
        .id();
    // a drop on the card moves the dragged binding here
    c.entity(card)
        .observe(
            move |mut ev: On<PointerDragEnter>, mut studio: ResMut<Studio>| {
                ev.propagate(false);
                if studio.input.bdrag.is_some() {
                    studio.bypass_change_detection().input.bdrop = Some(i);
                }
            },
        )
        .observe({
            let action = a.name.clone();
            move |mut ev: On<PointerDragDrop>,
                  mut studio: ResMut<Studio>,
                  mut out: MessageWriter<StudioCommand>| {
                ev.propagate(false);
                let st = &mut studio.bypass_change_detection().input;
                st.bdrop = None;
                if let Some(from) = st.bdrag.take()
                    && from != i
                {
                    out.write(StudioCommand::Input(InputCmd::MoveBinding {
                        action: action.clone(),
                        from,
                        to: i,
                    }));
                }
            }
        });
    // the grip
    let grip = ui::icon(
        c,
        theme,
        card,
        Icon::GripVertical,
        14.0,
        token::TEXT_TERTIARY,
    );
    c.entity(grip)
        .insert((
            Node {
                margin: UiRect::top(Val::Px(5.0)),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::default(),
            ui::tid(format!("studio.input.binding.{i}.grip")),
            Tooltip::new("Drag to reorder"),
        ))
        .observe(
            move |ev: On<PointerDrag>, mut studio: ResMut<Studio>, scale: Res<UiScale>| {
                if ev.button != PointerButton::Primary {
                    return;
                }
                let st = &mut studio.bypass_change_detection().input;
                if st.bdrag.is_none() && crate::drag::is_drag(ev.distance / scale.0.max(0.01)) {
                    st.bdrag = Some(i);
                }
            },
        )
        .observe(|_: On<PointerDragEnd>, mut studio: ResMut<Studio>| {
            let st = &mut studio.bypass_change_detection().input;
            st.bdrag = None;
            st.bdrop = None;
        });
    // the device
    let dev = Device::of(b);
    let badge = c
        .spawn((
            Node {
                width: Val::Px(28.0),
                height: Val::Px(28.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(Val::Px(6.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            Tooltip::new(dev.name()),
            ui::tid(format!("studio.input.binding.{i}.device")),
            ChildOf(card),
        ))
        .id();
    ui::icon(c, theme, badge, dev.icon(), 14.0, token::TEXT_SECONDARY);
    // the body
    let body = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    let slots = slots_of(b);
    let top = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(5.0),
                min_height: Val::Px(26.0),
                ..default()
            },
            ui::tid(format!("studio.input.binding.{i}.title")),
            ChildOf(body),
        ))
        .id();
    let warn = !shared.is_empty();
    let name_color = if warn {
        token::STATUS_WARNING
    } else {
        token::TEXT_PRIMARY
    };
    match b {
        Binding::Key(k) => {
            keycap(c, theme, top, &im::key_label(k));
        }
        Binding::Chord { mods, key } => {
            let mut ids: Vec<usize> = mods.iter().filter_map(|m| im::modifier_id(m)).collect();
            ids.sort_unstable();
            ids.dedup();
            for m in ids {
                keycap(c, theme, top, im::MODIFIERS[m]);
                ui::label(c, theme, top, TextRole::Caption, token::TEXT_TERTIARY, "+");
            }
            keycap(c, theme, top, &im::key_label(key));
        }
        Binding::Mouse(n) => {
            ui::label(
                c,
                theme,
                top,
                TextRole::Body,
                name_color,
                format!("{n} mouse button"),
            );
        }
        Binding::Pad(n) => {
            keycap(c, theme, top, &pad_label(n));
        }
        Binding::PadAxis(n) => {
            ui::label(c, theme, top, TextRole::Body, name_color, pad_label(n));
        }
        Binding::Stick(n) => {
            ui::label(
                c,
                theme,
                top,
                TextRole::Body,
                name_color,
                format!("{n} stick"),
            );
        }
        Binding::Wheel(n) => {
            ui::label(
                c,
                theme,
                top,
                TextRole::Body,
                name_color,
                im::wheel_label(n),
            );
        }
        Binding::Keys { .. } => {
            ui::label(
                c,
                theme,
                top,
                TextRole::Body,
                name_color,
                "Keys, four directions",
            );
        }
        Binding::KeyAxis { .. } => {
            ui::label(
                c,
                theme,
                top,
                TextRole::Body,
                name_color,
                "Keys, two directions",
            );
        }
    }
    if let Binding::Chord { mods, .. } = b {
        // the modifiers, to switch on and off
        let sr = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
                ChildOf(body),
            ))
            .id();
        for (mi, m) in im::MODIFIERS.iter().enumerate() {
            let on = mods.iter().any(|x| im::modifier_id(x) == Some(mi));
            let e = chip_button(
                c,
                theme,
                sr,
                format!("studio.input.binding.{i}.mod.{m}"),
                m,
                InputCmd::ChordMod {
                    action: a.name.clone(),
                    index: i,
                    modifier: (*m).to_string(),
                },
                on,
            );
            c.entity(e).insert(Tooltip::new(format!(
                "{} {m} in this chord",
                if on { "Take" } else { "Put" }
            )));
        }
    }
    for (slot, keys) in slots {
        let sr = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    min_height: Val::Px(28.0),
                    ..default()
                },
                ChildOf(body),
            ))
            .id();
        let l = ui::label(c, theme, sr, TextRole::Caption, token::TEXT_SECONDARY, slot);
        c.entity(l).insert(Node {
            width: Val::Px(40.0),
            flex_shrink: 0.0,
            ..default()
        });
        for k in keys {
            let kb = ui::button(
                c,
                theme,
                sr,
                format!("studio.input.binding.{i}.{slot}.key.{k}"),
                &im::key_label(k),
                Some(Icon::Close),
                None,
                ButtonKind::Secondary,
                StudioCommand::Input(InputCmd::SlotRemove {
                    action: a.name.clone(),
                    index: i,
                    slot: slot.to_string(),
                    key: k.clone(),
                }),
                true,
            );
            c.entity(kb)
                .insert(Tooltip::new(format!("Take {} off", im::key_label(k))));
        }
        let listening =
            studio.input.listen.as_ref().is_some_and(|l| {
                l.action == a.name && l.slot.as_ref() == Some(&(i, slot.to_string()))
            });
        let lb = ui::button(
            c,
            theme,
            sr,
            format!("studio.input.binding.{i}.{slot}.listen"),
            if listening {
                "Press a key…"
            } else {
                "Listen"
            },
            Some(Icon::Keyboard),
            None,
            if listening {
                ButtonKind::Primary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Input(InputCmd::Listen(if listening {
                None
            } else {
                Some(Listen {
                    action: a.name.clone(),
                    slot: Some((i, slot.to_string())),
                })
            })),
            true,
        );
        c.entity(lb)
            .insert(Tooltip::new(format!("Press a key to add it to {slot}")));
    }
    if warn {
        let text = shared
            .iter()
            .map(|s| {
                format!(
                    "{} is also {}",
                    s.label,
                    s.actions
                        .iter()
                        .filter(|n| **n != a.name)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let wr = c
            .spawn((
                Node {
                    align_items: AlignItems::FlexStart,
                    column_gap: Val::Px(5.0),
                    ..default()
                },
                ChildOf(body),
            ))
            .id();
        let w = ui::icon(c, theme, wr, Icon::Warning, 12.0, token::STATUS_WARNING);
        c.entity(w).insert((
            ConflictMark {
                action: a.name.clone(),
                binding: Some(i),
            },
            ui::tid(format!("studio.input.binding.{i}.conflict")),
        ));
        let l = wrap_label(c, theme, wr, TextRole::Caption, token::STATUS_WARNING, text);
        c.entity(l)
            .insert(ui::tid(format!("studio.input.binding.{i}.conflict_text")));
    }
    let d = ui::button(
        c,
        theme,
        card,
        format!("studio.input.binding.{i}.remove"),
        "",
        Some(Icon::Close),
        None,
        ButtonKind::Ghost,
        StudioCommand::Input(InputCmd::RemoveBinding {
            action: a.name.clone(),
            index: i,
        }),
        true,
    );
    c.entity(d).insert(Tooltip::new("Remove this binding"));
}

/// The "Add binding" popover: a Listen area and a searchable picker by group.
fn add_panel(c: &mut Commands, theme: &PrismTheme, col: Entity, studio: &Studio, a: &im::Action) {
    let panel = card(c, theme, col, "studio.input.add.panel");
    c.entity(panel)
        .insert(BorderColor::all(theme.color(token::ACCENT_TOOLS)));
    let listening = studio
        .input
        .listen
        .as_ref()
        .is_some_and(|l| l.action == a.name && l.slot.is_none());
    let big = ui::clickable_row(
        c,
        theme,
        panel,
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: Val::Px(2.0),
            height: Val::Px(64.0),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            flex_shrink: 0.0,
            ..default()
        },
        StudioCommand::Input(InputCmd::Listen(if listening {
            None
        } else {
            Some(Listen {
                action: a.name.clone(),
                slot: None,
            })
        })),
    );
    c.entity(big).insert((
        BorderColor::all(theme.color(if listening {
            token::ACCENT_TOOLS
        } else {
            token::BORDER_DEFAULT
        })),
        ui::tid("studio.input.listen"),
        Tooltip::new(
            "Press a key (with Shift, Ctrl or Alt held for a chord), a mouse button or a gamepad button, or push a stick (Esc cancels): it is bound",
        ),
    ));
    ui::icon(
        c,
        theme,
        big,
        Icon::Keyboard,
        18.0,
        if listening {
            token::ACCENT_TOOLS
        } else {
            token::TEXT_SECONDARY
        },
    );
    ui::label(
        c,
        theme,
        big,
        TextRole::Body,
        if listening {
            token::ACCENT_TOOLS
        } else {
            token::TEXT_PRIMARY
        },
        if listening {
            "Listening… press a key, a button or move a stick"
        } else {
            "Press any key, button or stick…"
        },
    );
    let search = c
        .spawn((
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    text_field(
        c,
        theme,
        search,
        "studio.input.add.search",
        &studio.input.add_search,
        Field::AddSearch,
    );
    let q = studio.input.add_search.trim().to_lowercase();

    let group = |c: &mut Commands, name: &str, items: &[String]| -> Entity {
        let hay = format!("{} {}", name.to_lowercase(), items.join(" "));
        let g = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    flex_shrink: 0.0,
                    display: if q.is_empty() || hay.contains(&q) {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..default()
                },
                PickerGroup { hay },
                ui::tid(format!("studio.input.add.group.{}", name.replace(' ', "_"))),
                ChildOf(panel),
            ))
            .id();
        ui::label(
            c,
            theme,
            g,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            name.to_uppercase(),
        );
        g
    };
    let grid = |c: &mut Commands, g: Entity| -> Entity {
        c.spawn((
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(3, 1.0),
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
            ChildOf(g),
        ))
        .id()
    };
    let item =
        |c: &mut Commands, grid: Entity, gname: &str, id: String, label: &str, b: Binding| {
            let fits = im::fits(a.kind, &b);
            let e = chip_button(
                c,
                theme,
                grid,
                id,
                label,
                InputCmd::AddBinding {
                    action: a.name.clone(),
                    binding: b,
                },
                false,
            );
            let hay = format!("{} {}", label.to_lowercase(), gname.to_lowercase());
            c.entity(e).insert(PickerItem { hay });
            if !fits {
                c.entity(e).insert(bevy::ui::InteractionDisabled);
            }
        };

    // keyboard
    let g = group(c, "Keyboard", &["key chord shift ctrl alt".to_string()]);
    let r = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                ..default()
            },
            ChildOf(g),
        ))
        .id();
    text_field(
        c,
        theme,
        r,
        "studio.input.key",
        &studio.input.key_text,
        Field::Key,
    );
    let kb = ui::button(
        c,
        theme,
        r,
        "studio.input.key.add",
        "Add key",
        Some(Icon::Plus),
        None,
        ButtonKind::Secondary,
        StudioCommand::Input(InputCmd::AddKeyFromField),
        true,
    );
    c.entity(kb).insert(Tooltip::new(
        "Bind the key the field names (Space, F5, W, ArrowUp ...); Shift+W makes a chord",
    ));
    wrap_label(
        c,
        theme,
        g,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Type a key name: Space, F5, W, ArrowUp. Shift+W is a chord.",
    );
    // mouse
    let wheels: &[&str] = if im::has_analog(a.kind) {
        im::WHEELS
    } else {
        &[]
    };
    let mut items: Vec<String> = im::MOUSE.iter().map(|m| m.to_lowercase()).collect();
    items.extend(wheels.iter().map(|w| im::wheel_label(w).to_lowercase()));
    let g = group(c, "Mouse", &items);
    let gr = grid(c, g);
    for m in im::MOUSE {
        item(
            c,
            gr,
            "Mouse",
            format!("studio.input.add.mouse.{m}"),
            m,
            Binding::Mouse((*m).into()),
        );
    }
    for w in wheels {
        item(
            c,
            gr,
            "Mouse",
            format!("studio.input.add.wheel.{w}"),
            im::wheel_label(w),
            Binding::Wheel((*w).into()),
        );
    }
    // gamepad buttons
    let items: Vec<String> = im::PAD_BUTTONS
        .iter()
        .map(|m| pad_label(m).to_lowercase())
        .collect();
    let g = group(c, "Gamepad buttons", &items);
    let gr = grid(c, g);
    for p in im::PAD_BUTTONS {
        item(
            c,
            gr,
            "Gamepad buttons",
            format!("studio.input.add.pad.{p}"),
            &pad_label(p),
            Binding::Pad((*p).into()),
        );
    }
    // gamepad axes
    if im::has_analog(a.kind) {
        let mut items: Vec<String> = im::PAD_AXES
            .iter()
            .map(|m| pad_label(m).to_lowercase())
            .collect();
        items.push("left stick right stick".into());
        let g = group(c, "Gamepad axes", &items);
        let gr = grid(c, g);
        for p in im::PAD_AXES {
            item(
                c,
                gr,
                "Gamepad axes",
                format!("studio.input.add.padaxis.{p}"),
                &pad_label(p),
                Binding::PadAxis((*p).into()),
            );
        }
        if a.kind == Kind::Vec2 {
            for s in im::STICKS {
                item(
                    c,
                    gr,
                    "Gamepad axes",
                    format!("studio.input.add.stick.{s}"),
                    &format!("{s} stick"),
                    Binding::Stick((*s).into()),
                );
            }
        }
    }
    // composites
    let g = group(c, "Composite", &["wasd two keys".to_string()]);
    match a.kind {
        Kind::Vec2 => {
            let gr = grid(c, g);
            item(
                c,
                gr,
                "Composite",
                "studio.input.add.wasd".into(),
                "WASD",
                Binding::Keys {
                    up: vec!["W".into()],
                    down: vec!["S".into()],
                    left: vec!["A".into()],
                    right: vec!["D".into()],
                },
            );
        }
        Kind::Axis => {
            let gr = grid(c, g);
            item(
                c,
                gr,
                "Composite",
                "studio.input.add.keyaxis".into(),
                "2 keys (- / +)",
                Binding::KeyAxis {
                    neg: vec!["A".into()],
                    pos: vec!["D".into()],
                },
            );
        }
        Kind::Button => {
            wrap_label(
                c,
                theme,
                g,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "A button takes single keys, mouse and gamepad buttons.",
            );
        }
    }
}

fn response_card(c: &mut Commands, theme: &PrismTheme, col: Entity, a: &im::Action) {
    let head = c
        .spawn((
            Node {
                min_height: Val::Px(30.0),
                margin: UiRect::top(Val::Px(6.0)),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.input.section.response"),
            ChildOf(col),
        ))
        .id();
    ui::label(
        c,
        theme,
        head,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "RESPONSE",
    );
    let card = card(c, theme, col, "studio.input.response");
    let r = form_row(c, theme, card, "Dead zone", "deadzone");
    let f = spawn_number_field(
        c,
        theme,
        r,
        "studio.input.deadzone",
        NumberSpec {
            min: Some(0.0),
            max: Some(0.95),
            // the fill bar is the slider: drag across the field
            range: Some((0.0, 0.95)),
            step: Some(0.05),
            precision: 2,
            pillar: Pillar::Tools,
            default: Some(0.15),
            ..default()
        },
        a.deadzone.unwrap_or(0.15),
    );
    c.entity(f).insert(DeadzoneCtl(a.name.clone()));
    let r = form_row(c, theme, card, "Invert", "invert");
    let t = spawn_toggle_field(
        c,
        theme,
        r,
        "studio.input.invert",
        a.invert,
        Some(false),
        Pillar::Tools,
    );
    c.entity(t).insert(InvertCtl(a.name.clone()));
    wrap_label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Sticks and axes under the dead zone read zero; invert negates an axis (a vec2's y).",
    );
}

// ---- the live panel -------------------------------------------------------------------------

/// Builds the live test panel.
pub fn live_column(c: &mut Commands, theme: &PrismTheme, parent: Entity, map: &InputMap) {
    let col = column(c, parent, None, "studio.input.live", Part::Live);
    let head = c
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(8.0)),
                padding: UiRect::vertical(Val::Px(2.0)),
                flex_shrink: 0.0,
                ..default()
            },
            ui::tid("studio.input.section.live"),
            ChildOf(col),
        ))
        .id();
    ui::label(
        c,
        theme,
        head,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "LIVE TEST",
    );
    let t = wrap_label(
        c,
        theme,
        col,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Local preview: press keys over this window",
    );
    c.entity(t)
        .insert((Live::Title, ui::tid("studio.input.live.title")));
    for a in &map.actions {
        let box_ = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                ui::tid(format!("studio.input.live.{}", a.name)),
                ChildOf(col),
            ))
            .id();
        let r = c
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    min_height: Val::Px(22.0),
                    ..default()
                },
                ChildOf(box_),
            ))
            .id();
        let off = theme.color(token::SURFACE_HIGH);
        if a.kind == Kind::Button {
            let n = ui::label(
                c,
                theme,
                r,
                TextRole::Body,
                token::TEXT_PRIMARY,
                a.name.clone(),
            );
            c.entity(n).insert(Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                ..default()
            });
            // a button is a pill that lights
            let pill = c
                .spawn((
                    Node {
                        height: Val::Px(22.0),
                        min_width: Val::Px(56.0),
                        padding: UiRect::axes(Val::Px(12.0), Val::Px(0.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(Val::Px(11.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(off),
                    Live::Dot(a.name.clone()),
                    ui::tid(format!("studio.input.live.{}.dot", a.name)),
                    ChildOf(r),
                ))
                .id();
            let v = ui::label(c, theme, pill, TextRole::Caption, token::TEXT_PRIMARY, "up");
            c.entity(v).insert((
                Live::Text(a.name.clone()),
                ui::tid(format!("studio.input.live.{}.text", a.name)),
            ));
            continue;
        }
        c.spawn((
            Node {
                width: Val::Px(10.0),
                height: Val::Px(10.0),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(off),
            Live::Dot(a.name.clone()),
            ui::tid(format!("studio.input.live.{}.dot", a.name)),
            ChildOf(r),
        ));
        let n = ui::label(
            c,
            theme,
            r,
            TextRole::Body,
            token::TEXT_PRIMARY,
            a.name.clone(),
        );
        c.entity(n).insert(Node {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_width: Val::Px(0.0),
            ..default()
        });
        let v = ui::label(
            c,
            theme,
            r,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            "0.00",
        );
        c.entity(v).insert((
            Live::Text(a.name.clone()),
            ui::tid(format!("studio.input.live.{}.text", a.name)),
        ));
        if a.kind == Kind::Axis {
            // an axis: a bar centred at zero
            let bar = c
                .spawn((
                    Node {
                        height: Val::Px(10.0),
                        border_radius: BorderRadius::all(Val::Px(5.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(off),
                    ui::tid(format!("studio.input.live.{}.bar", a.name)),
                    ChildOf(box_),
                ))
                .id();
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    width: Val::Percent(0.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(theme.color(token::ACCENT_TOOLS)),
                Live::Fill(a.name.clone()),
                ui::tid(format!("studio.input.live.{}.fill", a.name)),
                ChildOf(bar),
            ));
            // the zero mark
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    width: Val::Px(1.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(theme.color(token::TEXT_TERTIARY)),
                ChildOf(bar),
            ));
        } else {
            // a vec2: a dot in a circle
            let ring = c
                .spawn((
                    Node {
                        width: Val::Px(76.0),
                        height: Val::Px(76.0),
                        align_self: AlignSelf::Center,
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(38.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(off),
                    BorderColor::all(theme.color(token::BORDER_DEFAULT)),
                    ui::tid(format!("studio.input.live.{}.ring", a.name)),
                    ChildOf(box_),
                ))
                .id();
            // the crosshair
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Px(0.0),
                    width: Val::Px(1.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(theme.color_a(token::TEXT_TERTIARY, 0.5)),
                ChildOf(ring),
            ));
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Percent(50.0),
                    width: Val::Percent(100.0),
                    height: Val::Px(1.0),
                    ..default()
                },
                BackgroundColor(theme.color_a(token::TEXT_TERTIARY, 0.5)),
                ChildOf(ring),
            ));
            c.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Percent(50.0),
                    width: Val::Px(10.0),
                    height: Val::Px(10.0),
                    margin: UiRect::all(Val::Px(-5.0)),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::ACCENT_TOOLS)),
                Live::Stick(a.name.clone()),
                ui::tid(format!("studio.input.live.{}.stick", a.name)),
                ChildOf(ring),
            ));
        }
    }
}

type LiveParts<'w, 's> = Query<
    'w,
    's,
    (
        &'static Live,
        Option<&'static mut Node>,
        Option<&'static mut Text>,
        Option<&'static mut BackgroundColor>,
    ),
>;

/// Reads the values: the running game's over the link, or the Studio's own devices hitting the
/// bindings (which of them fire, too).
pub fn update_live(
    studio: Res<Studio>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    pads: Query<&Gamepad>,
    mut live: ResMut<LiveValues>,
) {
    let show = showing(&studio);
    if let Some(s) = studio.session() {
        s.play().set_input_wanted(show && studio.linked());
    }
    if !show {
        return;
    }
    let Some(Ok(map)) = studio.input_map() else {
        return;
    };
    let d = devices(keys.as_deref(), mouse.as_deref(), &pads);
    let taken = im::taken_keys(&map.actions, &d);
    // which binding of which action fires against the Studio's own devices
    let mut fired: HashSet<(String, usize)> = HashSet::new();
    for a in &map.actions {
        for (i, b) in a.bindings.iter().enumerate() {
            let mut one = a.clone();
            one.bindings = vec![b.clone()];
            let (x, y, p) = im::evaluate_with(&one, &d, &taken);
            if p || x != 0.0 || y != 0.0 {
                fired.insert((a.name.clone(), i));
            }
        }
    }
    let mut values = std::collections::HashMap::new();
    let game = studio
        .linked()
        .then(|| {
            studio
                .session()
                .and_then(|s| s.play().input_live().cloned())
        })
        .flatten();
    let source = if let Some((acts, _)) = game {
        for a in acts {
            values.insert(a.name.clone(), (a.x, a.y, a.pressed));
        }
        // the game does not say which binding drove an action: an action that is down with none of
        // its bindings firing against the Studio's devices lights all its cards
        for a in &map.actions {
            let (x, y, p) = values.get(&a.name).copied().unwrap_or_default();
            let any = (0..a.bindings.len()).any(|i| fired.contains(&(a.name.clone(), i)));
            if (p || x != 0.0 || y != 0.0) && !any {
                for i in 0..a.bindings.len() {
                    fired.insert((a.name.clone(), i));
                }
            }
        }
        LiveSource::Game
    } else {
        for a in &map.actions {
            values.insert(a.name.clone(), im::evaluate_with(a, &d, &taken));
        }
        LiveSource::Local
    };
    live.kinds = map
        .actions
        .iter()
        .map(|a| (a.name.clone(), a.kind))
        .collect();
    if live.values != values {
        live.values = values;
    }
    if live.fired != fired {
        live.fired = fired;
    }
    live.source = source;
}

/// Paints the live panel and the firing cards from [`LiveValues`]. Every frame, writing only what
/// changed: a rebuilt tab starts from the build's colours and must catch up.
pub fn paint_live(
    studio: Res<Studio>,
    live: Res<LiveValues>,
    theme: Res<PrismTheme>,
    mut parts: LiveParts,
    mut cards: Query<(&BindingCard, &mut BackgroundColor, &mut BorderColor), Without<Live>>,
) {
    if !showing(&studio) {
        return;
    }
    let on = theme.color(token::ACCENT_TOOLS);
    let off = theme.color(token::SURFACE_HIGH);
    for (part, node, text, bg) in &mut parts {
        match part {
            Live::Title => {
                if let Some(mut t) = text {
                    let s = match live.source {
                        LiveSource::Game => "Live from the running game",
                        LiveSource::Local => "Local preview: press keys over this window",
                    };
                    if t.0 != s {
                        t.0 = s.to_string();
                    }
                }
            }
            Live::Fill(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut node) = node {
                    let x = v.0.clamp(-1.0, 1.0);
                    let (w, l) = (
                        Val::Percent(x.abs() * 50.0),
                        Val::Percent(if x < 0.0 { 50.0 + x * 50.0 } else { 50.0 }),
                    );
                    if node.width != w {
                        node.width = w;
                    }
                    if node.left != l {
                        node.left = l;
                    }
                }
            }
            Live::Stick(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut node) = node {
                    let mut p = Vec2::new(v.0, v.1);
                    if p.length() > 1.0 {
                        p = p.normalize();
                    }
                    // the dot stays inside the ring: its centre goes up to 42% from the middle
                    let (l, t) = (
                        Val::Percent(50.0 + p.x * 42.0),
                        Val::Percent(50.0 - p.y * 42.0),
                    );
                    if node.left != l {
                        node.left = l;
                    }
                    if node.top != t {
                        node.top = t;
                    }
                }
            }
            Live::Text(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut t) = text {
                    let s = match live.kinds.get(n) {
                        Some(Kind::Button) => if v.2 { "down" } else { "up" }.to_string(),
                        Some(Kind::Vec2) => format!("{:.2}, {:.2}", v.0, v.1),
                        _ => format!("{:.2}", v.0),
                    };
                    if t.0 != s {
                        t.0 = s;
                    }
                }
            }
            Live::Dot(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut bg) = bg {
                    let want = if v.2 || v.0 != 0.0 || v.1 != 0.0 {
                        on
                    } else {
                        off
                    };
                    if bg.0 != want {
                        bg.0 = want;
                    }
                }
            }
        }
    }
    // the binding cards: the one that fires lights up
    let selected = studio.input.sel.clone();
    for (card, mut bg, mut border) in &mut cards {
        let firing = live.fired.contains(&(card.action.clone(), card.index))
            && selected.as_deref() == Some(card.action.as_str());
        let drop = studio.input.bdrag.is_some() && studio.input.bdrop == Some(card.index);
        let (want_bg, want_border) = if firing {
            (
                theme.color_a(token::ACCENT_TOOLS, 0.16),
                theme.color(token::ACCENT_TOOLS),
            )
        } else if drop {
            (
                theme.color(token::SURFACE_HIGH),
                theme.color(token::ACCENT_TOOLS),
            )
        } else {
            (
                theme.color(token::SURFACE_RAISED),
                theme.color(token::BORDER_SUBTLE),
            )
        };
        if bg.0 != want_bg {
            bg.0 = want_bg;
        }
        if border.top != want_border {
            *border = BorderColor::all(want_border);
        }
    }
}

/// The devices an action's bindings are on, once each (for the tree's rows).
pub fn devices_of(a: &im::Action) -> Vec<Device> {
    let mut v: Vec<Device> = Vec::new();
    for b in &a.bindings {
        let d = Device::of(b);
        if !v.contains(&d) {
            v.push(d);
        }
    }
    v
}
