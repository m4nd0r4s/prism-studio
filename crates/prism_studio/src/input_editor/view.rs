//! The input editor's tab (U3).
//!
//! ```text
//! ┌ Actions ──────────────┬ fire ─────────────────────────────┬ Live test ──────────────┐
//! │ [search …]            │ name [fire      ] [Rename]        │ Live from the game      │
//! │ Button  fire    ⚠  ✕  │ kind [Button][Axis][Vec2]         │ move    ▓▓▓░░  0.62     │
//! │ Axis    move       ✕  │ BINDINGS                          │ fire    ●               │
//! │ [name   ][Button][+]  │  Key Space                     ✕  │                         │
//! │                       │  [Listen] [key name][Add]         │                         │
//! │                       │  Mouse [Left][Right] …            │                         │
//! └───────────────────────┴───────────────────────────────────┴─────────────────────────┘
//! ```
//!
//! Every control is one text edit of the file (`prism_studio_core::input_map`), so Cmd+Z and
//! Cmd+S are the document's. The live panel and Listen are systems, not part of the build: the
//! values change every frame, the tab does not rebuild for them.

use bevy::input::ButtonInput;
use bevy::input::gamepad::{Gamepad, GamepadAxis};
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;
use bevy::picking::events::{PointerDrag, PointerDragDrop, PointerDragEnd, PointerDragEnter};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, NotesChanged, NumberSpec, Tooltip, spawn_notes_field, spawn_number_field,
    spawn_toggle_field,
};
use prism_studio_core::input_map::{self as im, Binding, Devices, InputMap, Kind};

use super::model::{InputCmd, Listen, LiveSource, slots_of};
use crate::commands::StudioCommand;
use crate::model::{Studio, ViewMode};
use crate::ui;

/// A row of the action list: what the search looks at.
#[derive(Component, Clone, Debug)]
pub struct ActionRow {
    pub name: String,
    /// The name, the kind and what the action is bound to, lowercase.
    pub hay: String,
}

/// Which text field of the tab a field is.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Search,
    NewName,
    Rename,
    Context,
    Key,
    /// The "new context" field of the tree.
    CtxNew,
    /// A context's header while it is renamed.
    CtxRename,
}

/// The warning of a conflict: on an action's row (`binding: None`) or on a binding's.
#[derive(Component, Clone, Debug)]
pub struct ConflictMark {
    pub action: String,
    pub binding: Option<usize>,
}

/// The restart notice, and the warning box with the places a script uses an action.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Banner {
    Notice,
    Warn,
}

/// The dead zone field of an action.
#[derive(Component, Clone, Debug)]
pub struct DeadzoneCtl(pub String);

/// The invert switch of an action.
#[derive(Component, Clone, Debug)]
pub struct InvertCtl(pub String);

/// A part of the live panel's row of an action.
#[derive(Component, Clone, Debug)]
pub enum Live {
    /// The fill of the bar (a width in percent).
    Fill(String),
    /// The text of the value.
    Text(String),
    /// The dot of a pressed action.
    Dot(String),
    /// The panel's title.
    Title,
}

/// The values the live panel shows (kept out of [`Studio`], which would flag a change every frame).
#[derive(Resource, Default)]
pub struct LiveValues {
    pub values: std::collections::HashMap<String, (f32, f32, bool)>,
    pub source: LiveSource,
}

/// Registers the tab's observers and systems.
pub fn plugin(app: &mut App) {
    app.init_resource::<LiveValues>()
        .add_observer(on_field)
        .add_observer(on_deadzone)
        .add_observer(on_invert)
        .add_observer(on_row_drag)
        .add_observer(on_row_drag_end)
        .add_observer(on_ctx_enter)
        .add_observer(on_ctx_drop)
        .add_systems(Update, (filter_rows, listen, update_live).chain());
}

fn on_field(ev: On<NotesChanged>, fields: Query<&Field>, mut studio: ResMut<Studio>) {
    let Ok(f) = fields.get(ev.entity) else { return };
    // one line: a newline typed in the field is not part of the name
    let t: String = ev.text.replace(['\n', '\r'], "");
    let st = &mut studio.input;
    match f {
        Field::Search => st.search = t,
        Field::NewName => st.new_name = t,
        Field::Rename => st.rename_text = t,
        Field::Context => st.context_text = t,
        Field::Key => st.key_text = t,
        Field::CtxNew => st.ctx_new = t,
        Field::CtxRename => st.ctx_rename_text = t,
    }
}

fn on_deadzone(
    ev: On<ValueChange<f32>>,
    ctl: Query<&DeadzoneCtl>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctl.get(ev.source) else { return };
    out.write(StudioCommand::Input(InputCmd::SetDeadzone {
        action: c.0.clone(),
        value: Some((ev.value * 100.0).round() / 100.0),
    }));
}

fn on_invert(
    ev: On<ValueChange<bool>>,
    ctl: Query<&InvertCtl>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(c) = ctl.get(ev.source) else { return };
    out.write(StudioCommand::Input(InputCmd::SetInvert {
        action: c.0.clone(),
        on: ev.value,
    }));
}

// ---- the build -----------------------------------------------------------------------------

fn column(c: &mut Commands, parent: Entity, width: Option<f32>, id: &str) -> Entity {
    c.spawn((
        Node {
            width: width.map_or(Val::Auto, Val::Px),
            flex_grow: if width.is_some() { 0.0 } else { 1.0 },
            // a narrow area squeezes the columns (down to a readable width), it never pushes the
            // last one out of the window
            flex_shrink: 1.0,
            flex_basis: if width.is_some() {
                Val::Auto
            } else {
                Val::Px(0.0)
            },
            min_width: Val::Px(if width.is_some() { 180.0 } else { 240.0 }),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(10.0)),
            row_gap: Val::Px(3.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        // the wheel and the trackpad scroll it (I7)
        bevy::ui_widgets::ScrollArea,
        ui::tid(id.to_string()),
        ChildOf(parent),
    ))
    .id()
}

fn header(c: &mut Commands, theme: &PrismTheme, parent: Entity, title: &str, id: &str) {
    let h = c
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(8.0)),
                padding: UiRect::vertical(Val::Px(2.0)),
                ..default()
            },
            ui::tid(format!("studio.input.section.{id}")),
            ChildOf(parent),
        ))
        .id();
    ui::label(
        c,
        theme,
        h,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        title.to_uppercase(),
    );
}

fn row(c: &mut Commands, parent: Entity, gap: i32) -> Entity {
    c.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(gap as f32),
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(3.0),
            min_height: Val::Px(26.0),
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

fn text_field(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: &str,
    text: &str,
    which: Field,
) -> Entity {
    let f = spawn_notes_field(c, theme, parent, id.to_string(), text, 1.0);
    c.entity(f).insert(which);
    f
}

fn chip_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: String,
    label: &str,
    cmd: InputCmd,
    on: bool,
) -> Entity {
    ui::button(
        c,
        theme,
        parent,
        id,
        label,
        None,
        None,
        if on {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Input(cmd),
        true,
    )
}

/// Builds the input editor of the active input map into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(rel) = studio.input_doc() else {
        return;
    };
    let host = c
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            ui::tid("studio.input"),
            ChildOf(parent),
        ))
        .id();
    let map = match studio.input_map() {
        Some(Ok(m)) => m,
        Some(Err(e)) => {
            let body = column(c, host, None, "studio.input.error");
            ui::label(
                c,
                theme,
                body,
                TextRole::Body,
                token::STATUS_ERROR,
                format!("This action map does not read: {e}"),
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
    let conflicts = im::conflicts(&map);
    let sel = studio
        .input
        .sel
        .clone()
        .filter(|s| map.find(s).is_some())
        .or_else(|| map.actions.first().map(|a| a.name.clone()));
    actions_column(c, theme, host, studio, &map, &conflicts, sel.as_deref());
    editor_column(
        c,
        theme,
        host,
        studio,
        &map,
        &conflicts,
        sel.as_deref(),
        &rel,
    );
    live_column(c, theme, host, &map);
}

fn actions_column(
    c: &mut Commands,
    theme: &PrismTheme,
    host: Entity,
    studio: &Studio,
    map: &InputMap,
    conflicts: &[im::Conflict],
    sel: Option<&str>,
) {
    let col = column(c, host, Some(300.0), "studio.input.actions");
    header(
        c,
        theme,
        col,
        &format!("Actions ({})", map.actions.len()),
        "actions",
    );
    let r = row(c, col, 4);
    text_field(
        c,
        theme,
        r,
        "studio.input.search",
        &studio.input.search,
        Field::Search,
    );
    let q = studio.input.search.to_lowercase();
    for (ctx, idxs) in im::groups(map, &studio.input.extra_contexts) {
        let any = q.is_empty() || idxs.iter().any(|&i| hay_of(&map.actions[i]).contains(&q));
        let group = c
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    display: if any { Display::Flex } else { Display::None },
                    ..default()
                },
                BackgroundColor(Color::NONE),
                CtxGroup { ctx: ctx.clone() },
                ui::tid(format!("studio.input.ctx.{}", ctx_key(&ctx))),
                ChildOf(col),
            ))
            .id();
        ctx_header(c, theme, group, studio, &ctx, idxs.len());
        if studio.input.collapsed.contains(&ctx) {
            continue;
        }
        if idxs.is_empty() {
            let l = ui::label(
                c,
                theme,
                group,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "No actions: drag one here",
            );
            c.entity(l).insert(Node {
                margin: UiRect::left(Val::Px(22.0)),
                ..default()
            });
        }
        for &i in &idxs {
            let a = &map.actions[i];
            action_row(c, theme, group, studio, a, conflicts, sel, &q, &ctx);
        }
    }
    // new action
    header(c, theme, col, "New action", "new");
    let r = row(c, col, 4);
    text_field(
        c,
        theme,
        r,
        "studio.input.new.name",
        &studio.input.new_name,
        Field::NewName,
    );
    let kind = studio.input.new_kind.unwrap_or(Kind::Button);
    let r2 = row(c, col, 4);
    for k in Kind::ALL {
        chip_button(
            c,
            theme,
            r2,
            format!("studio.input.new.kind.{}", k.name()),
            k.name(),
            InputCmd::NewKind(k),
            k == kind,
        );
    }
    let b = ui::button(
        c,
        theme,
        r2,
        "studio.input.new.add",
        "Add",
        Some(Icon::Plus),
        None,
        ButtonKind::Primary,
        StudioCommand::Input(InputCmd::AddFromFields),
        true,
    );
    c.entity(b)
        .insert(Tooltip::new("Add an action with this name and kind"));
    // new context
    header(c, theme, col, "New context", "newctx");
    let r3 = row(c, col, 4);
    text_field(
        c,
        theme,
        r3,
        "studio.input.newctx.name",
        &studio.input.ctx_new,
        Field::CtxNew,
    );
    let b = ui::button(
        c,
        theme,
        r3,
        "studio.input.newctx.add",
        "Add",
        Some(Icon::Plus),
        None,
        ButtonKind::Primary,
        StudioCommand::Input(InputCmd::AddContextFromField),
        true,
    );
    c.entity(b).insert(Tooltip::new(
        "Add a context; it holds actions once you drag some into it",
    ));
}

/// A group of the action tree: the context's header and its rows.
#[derive(Component, Clone, Debug)]
pub struct CtxGroup {
    pub ctx: String,
}

/// The header of a context: a click opens or closes it, and an action dropped on it joins it.
#[derive(Component, Clone, Debug)]
pub struct CtxHeader {
    pub ctx: String,
}

/// Which context a row of the tree is in (a drop on a row is a drop on its context).
#[derive(Component, Clone, Debug)]
pub struct RowCtx(pub String);

/// The id part of a context: the default one has a name no context can have.
pub fn ctx_key(ctx: &str) -> String {
    if ctx.is_empty() {
        "(none)".into()
    } else {
        ctx.to_string()
    }
}

fn ctx_header(
    c: &mut Commands,
    theme: &PrismTheme,
    group: Entity,
    studio: &Studio,
    ctx: &str,
    count: usize,
) {
    let closed = studio.input.collapsed.contains(ctx);
    let key = ctx_key(ctx);
    let h = ui::clickable_row(
        c,
        theme,
        group,
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            min_height: Val::Px(26.0),
            padding: UiRect::axes(Val::Px(4.0), Val::Px(0.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        StudioCommand::Input(InputCmd::ToggleContext(ctx.to_string())),
    );
    c.entity(h).insert((
        CtxHeader {
            ctx: ctx.to_string(),
        },
        ui::tid(format!("studio.input.ctx.{key}.header")),
    ));
    ui::icon(
        c,
        theme,
        h,
        if closed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        },
        12.0,
        token::TEXT_SECONDARY,
    );
    if studio.input.ctx_rename.as_deref() == Some(ctx) && !ctx.is_empty() {
        text_field(
            c,
            theme,
            h,
            &format!("studio.input.ctx.{key}.rename.field"),
            &studio.input.ctx_rename_text,
            Field::CtxRename,
        );
        ui::button(
            c,
            theme,
            h,
            format!("studio.input.ctx.{key}.rename.apply"),
            "Rename",
            None,
            None,
            ButtonKind::Primary,
            StudioCommand::Input(InputCmd::RenameContextFromField),
            true,
        );
        ui::button(
            c,
            theme,
            h,
            format!("studio.input.ctx.{key}.rename.cancel"),
            "",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::Input(InputCmd::RenameContextStart(None)),
            true,
        );
        return;
    }
    let name = if ctx.is_empty() { "(none)" } else { ctx };
    let l = ui::label(
        c,
        theme,
        h,
        TextRole::SmallStrong,
        token::TEXT_PRIMARY,
        name,
    );
    c.entity(l).insert(Node {
        flex_grow: 1.0,
        ..default()
    });
    let n = ui::label(
        c,
        theme,
        h,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        count.to_string(),
    );
    c.entity(n)
        .insert(ui::tid(format!("studio.input.ctx.{key}.count")));
    if !ctx.is_empty() {
        let b = ui::button(
            c,
            theme,
            h,
            format!("studio.input.ctx.{key}.rename"),
            "",
            Some(Icon::Edit),
            None,
            ButtonKind::Ghost,
            StudioCommand::Input(InputCmd::RenameContextStart(Some(ctx.to_string()))),
            true,
        );
        c.entity(b)
            .insert(Tooltip::new(format!("Rename the {ctx} context")));
    }
}

/// What the search looks at: the name, the kind, the context and the bindings, lowercase.
fn hay_of(a: &im::Action) -> String {
    format!(
        "{} {} {} {}",
        a.name.to_lowercase(),
        a.kind.name().to_lowercase(),
        a.context.to_lowercase(),
        a.bindings
            .iter()
            .map(|b| im::describe(b).to_lowercase())
            .collect::<Vec<_>>()
            .join(" ")
    )
}

/// One action of the tree: its kind, its name, how many bindings it has, a conflict mark, delete.
/// Dragging it onto another context's header or rows moves it there.
#[allow(clippy::too_many_arguments)]
fn action_row(
    c: &mut Commands,
    theme: &PrismTheme,
    group: Entity,
    studio: &Studio,
    a: &im::Action,
    conflicts: &[im::Conflict],
    sel: Option<&str>,
    q: &str,
    ctx: &str,
) {
    let hay = hay_of(a);
    let in_conflict = !im::conflicts_of(conflicts, &a.name).is_empty();
    let selected = sel == Some(a.name.as_str());
    let r = ui::clickable_row(
        c,
        theme,
        group,
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            min_height: Val::Px(28.0),
            padding: UiRect::new(Val::Px(22.0), Val::Px(6.0), Val::Px(0.0), Val::Px(0.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            display: if q.is_empty() || hay.contains(q) {
                Display::Flex
            } else {
                Display::None
            },
            ..default()
        },
        StudioCommand::Input(InputCmd::Select(Some(a.name.clone()))),
    );
    c.entity(r).insert((
        ActionRow {
            name: a.name.clone(),
            hay,
        },
        RowCtx(ctx.to_string()),
        ui::tid(format!("studio.input.action.{}", a.name)),
    ));
    if selected {
        c.entity(r)
            .insert(BackgroundColor(theme.color(token::SURFACE_HIGH)));
    }
    let k = ui::label(
        c,
        theme,
        r,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        a.kind.name(),
    );
    c.entity(k).insert((
        Node {
            width: Val::Px(40.0),
            flex_shrink: 0.0,
            ..default()
        },
        ui::tid(format!("studio.input.action.{}.kind", a.name)),
    ));
    let n = ui::label(
        c,
        theme,
        r,
        TextRole::Body,
        if in_conflict {
            token::STATUS_WARNING
        } else {
            token::TEXT_PRIMARY
        },
        a.name.clone(),
    );
    c.entity(n).insert(Node {
        flex_grow: 1.0,
        min_width: Val::Px(0.0),
        ..default()
    });
    let count = a.bindings.len();
    let b = ui::label(
        c,
        theme,
        r,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("\u{d7}{count}"),
    );
    c.entity(b).insert((
        Tooltip::new(match count {
            0 => "No bindings".to_string(),
            1 => "1 binding".to_string(),
            n => format!("{n} bindings"),
        }),
        ui::tid(format!("studio.input.action.{}.bindings", a.name)),
    ));
    if in_conflict {
        let w = ui::icon(c, theme, r, Icon::Warning, 12.0, token::STATUS_WARNING);
        c.entity(w).insert((
            ConflictMark {
                action: a.name.clone(),
                binding: None,
            },
            ui::tid(format!("studio.input.action.{}.conflict", a.name)),
        ));
    }
    let force = studio.input.confirm_delete.as_deref() == Some(a.name.as_str());
    let d = ui::button(
        c,
        theme,
        r,
        format!("studio.input.action.{}.delete", a.name),
        "",
        Some(Icon::Trash),
        None,
        if force {
            ButtonKind::Secondary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Input(InputCmd::Delete {
            name: a.name.clone(),
            force,
        }),
        true,
    );
    c.entity(d).insert(Tooltip::new(if force {
        format!("Delete {} anyway (scripts still use it)", a.name)
    } else {
        format!("Delete the action {}", a.name)
    }));
}

#[allow(clippy::too_many_arguments)]
fn editor_column(
    c: &mut Commands,
    theme: &PrismTheme,
    host: Entity,
    studio: &Studio,
    map: &InputMap,
    conflicts: &[im::Conflict],
    sel: Option<&str>,
    rel: &str,
) {
    let col = column(c, host, None, "studio.input.editor");
    // a notice after a save while a game runs
    if let Some(n) = studio.input_notice() {
        let l = ui::label(c, theme, col, TextRole::Caption, token::STATUS_WARNING, n);
        c.entity(l).insert((
            Banner::Notice,
            ui::tid("studio.input.notice"),
            Node {
                flex_shrink: 1.0,
                ..default()
            },
        ));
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
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{rel} · scripts read an action as input::pressed(Action::Fire)"),
        );
        return;
    };
    let t = ui::label(
        c,
        theme,
        col,
        TextRole::Title,
        token::TEXT_PRIMARY,
        a.name.clone(),
    );
    c.entity(t).insert(ui::tid("studio.input.title"));
    ui::label(
        c,
        theme,
        col,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!("Action::{} in scripts", im::variant_name(&a.name)),
    );
    // name
    header(c, theme, col, "Name and kind", "name");
    let r = row(c, col, 4);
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
    let r = row(c, col, 4);
    for k in Kind::ALL {
        chip_button(
            c,
            theme,
            r,
            format!("studio.input.kind.{}", k.name()),
            k.name(),
            InputCmd::SetKind {
                action: a.name.clone(),
                kind: k,
            },
            a.kind == k,
        );
    }
    // bindings
    header(c, theme, col, "Bindings", "bindings");
    if a.bindings.is_empty() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Nothing drives this action yet.",
        );
    }
    for (i, b) in a.bindings.iter().enumerate() {
        binding_row(c, theme, col, studio, a, i, b, conflicts);
    }
    // add
    header(c, theme, col, "Add a binding", "add");
    let r = row(c, col, 4);
    let listening = studio
        .input
        .listen
        .as_ref()
        .is_some_and(|l| l.action == a.name && l.slot.is_none());
    let l = ui::button(
        c,
        theme,
        r,
        "studio.input.listen",
        if listening {
            "Press a key, a button or move a stick…"
        } else {
            "Listen"
        },
        Some(Icon::Keyboard),
        None,
        if listening {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        },
        StudioCommand::Input(InputCmd::Listen(if listening {
            None
        } else {
            Some(Listen {
                action: a.name.clone(),
                slot: None,
            })
        })),
        true,
    );
    c.entity(l).insert(Tooltip::new(
        "Press a key (with Shift, Ctrl or Alt held for a chord), a mouse button or a gamepad button (Esc cancels): it is bound",
    ));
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
        ButtonKind::Ghost,
        StudioCommand::Input(InputCmd::AddKeyFromField),
        true,
    );
    c.entity(kb).insert(Tooltip::new(
        "Bind the key the field names (Space, F5, W, ArrowUp ...); Shift+W makes a chord",
    ));
    let add = |c: &mut Commands, parent: Entity, id: String, label: &str, b: Binding| {
        let fits = im::fits(a.kind, &b);
        let e = chip_button(
            c,
            theme,
            parent,
            id,
            label,
            InputCmd::AddBinding {
                action: a.name.clone(),
                binding: b,
            },
            false,
        );
        if !fits {
            c.entity(e).insert(bevy::ui::InteractionDisabled);
        }
    };
    let r = row(c, col, 3);
    ui::label(
        c,
        theme,
        r,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Mouse",
    );
    for m in im::MOUSE {
        add(
            c,
            r,
            format!("studio.input.add.mouse.{m}"),
            m,
            Binding::Mouse((*m).into()),
        );
    }
    let r = row(c, col, 3);
    ui::label(
        c,
        theme,
        r,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        "Gamepad",
    );
    for p in im::PAD_BUTTONS {
        add(
            c,
            r,
            format!("studio.input.add.pad.{p}"),
            p,
            Binding::Pad((*p).into()),
        );
    }
    if im::has_analog(a.kind) {
        let r = row(c, col, 3);
        ui::label(c, theme, r, TextRole::Caption, token::TEXT_TERTIARY, "Axis");
        for p in im::PAD_AXES {
            add(
                c,
                r,
                format!("studio.input.add.padaxis.{p}"),
                p,
                Binding::PadAxis((*p).into()),
            );
        }
        if a.kind == Kind::Vec2 {
            for s in im::STICKS {
                add(
                    c,
                    r,
                    format!("studio.input.add.stick.{s}"),
                    &format!("{s} stick"),
                    Binding::Stick((*s).into()),
                );
            }
        }
    }
    let r = row(c, col, 3);
    ui::label(c, theme, r, TextRole::Caption, token::TEXT_TERTIARY, "Keys");
    match a.kind {
        Kind::Vec2 => add(
            c,
            r,
            "studio.input.add.wasd".into(),
            "WASD composite",
            Binding::Keys {
                up: vec!["W".into()],
                down: vec!["S".into()],
                left: vec!["A".into()],
                right: vec!["D".into()],
            },
        ),
        Kind::Axis => add(
            c,
            r,
            "studio.input.add.keyaxis".into(),
            "Two keys (- and +)",
            Binding::KeyAxis {
                neg: vec!["A".into()],
                pos: vec!["D".into()],
            },
        ),
        Kind::Button => {
            ui::label(
                c,
                theme,
                r,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "a button takes single keys, mouse and gamepad buttons",
            );
        }
    }
    // context: conflicts count inside one
    header(c, theme, col, "Context", "context");
    let r = row(c, col, 4);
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
        "Put the action in this context (empty: the default one); two actions conflict only inside one context",
    ));
    let r = row(c, col, 4);
    let mut all = im::contexts(map);
    all.insert(0, String::new());
    for ctx in all {
        let label = if ctx.is_empty() {
            "none".to_string()
        } else {
            ctx.clone()
        };
        let on = a.context == ctx;
        chip_button(
            c,
            theme,
            r,
            format!(
                "studio.input.context.{}",
                if ctx.is_empty() { "none" } else { &ctx }
            ),
            &label,
            InputCmd::SetContext {
                action: a.name.clone(),
                context: ctx,
            },
            on,
        );
    }
    // dead zone and invert
    if im::has_analog(a.kind) {
        header(c, theme, col, "Response", "response");
        let r = row(c, col, 6);
        ui::label(
            c,
            theme,
            r,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            "Dead zone",
        );
        let f = spawn_number_field(
            c,
            theme,
            r,
            "studio.input.deadzone",
            NumberSpec {
                min: Some(0.0),
                max: Some(0.95),
                step: Some(0.05),
                precision: 2,
                pillar: Pillar::Tools,
                default: Some(0.15),
                ..default()
            },
            a.deadzone.unwrap_or(0.15),
        );
        c.entity(f).insert(DeadzoneCtl(a.name.clone()));
        let r = row(c, col, 6);
        ui::label(
            c,
            theme,
            r,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            "Invert",
        );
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
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "Sticks and axes under the dead zone read zero; invert negates an axis (a vec2's y).",
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn binding_row(
    c: &mut Commands,
    theme: &PrismTheme,
    col: Entity,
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
    let r = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            ui::tid(format!("studio.input.binding.{i}")),
            ChildOf(col),
        ))
        .id();
    let top = row(c, r, 6);
    let slots = slots_of(b);
    let title = ui::label(
        c,
        theme,
        top,
        TextRole::Body,
        if shared.is_empty() {
            token::TEXT_PRIMARY
        } else {
            token::STATUS_WARNING
        },
        if slots.is_empty() {
            im::describe(b)
        } else {
            match b {
                Binding::Keys { .. } => "Keys, four directions".to_string(),
                _ => "Keys, two directions".to_string(),
            }
        },
    );
    c.entity(title).insert(Node {
        flex_grow: 1.0,
        ..default()
    });
    if !shared.is_empty() {
        let w = ui::icon(c, theme, top, Icon::Warning, 12.0, token::STATUS_WARNING);
        c.entity(w).insert((
            ConflictMark {
                action: a.name.clone(),
                binding: Some(i),
            },
            ui::tid(format!("studio.input.binding.{i}.conflict")),
        ));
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
        let l = ui::label(
            c,
            theme,
            top,
            TextRole::Caption,
            token::STATUS_WARNING,
            text,
        );
        c.entity(l)
            .insert(ui::tid(format!("studio.input.binding.{i}.conflict_text")));
    }
    let d = ui::button(
        c,
        theme,
        top,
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
    if let Binding::Chord { mods, .. } = b {
        let sr = row(c, r, 4);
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
        let sr = row(c, r, 4);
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
                &format!("{}  ✕", im::key_label(k)),
                None,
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
}

fn warn_box(c: &mut Commands, theme: &PrismTheme, col: Entity, studio: &Studio, text: &str) {
    let b = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                padding: UiRect::all(Val::Px(8.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            Banner::Warn,
            ui::tid("studio.input.warn"),
            ChildOf(col),
        ))
        .id();
    ui::label(c, theme, b, TextRole::Small, token::STATUS_WARNING, text);
    for (n, u) in studio.input.usages.iter().enumerate().take(12) {
        let r = ui::clickable_row(
            c,
            theme,
            b,
            Node {
                column_gap: Val::Px(8.0),
                min_height: Val::Px(22.0),
                ..default()
            },
            StudioCommand::OpenDocument {
                rel: u.rel.clone(),
                line: Some(u.line),
            },
        );
        c.entity(r)
            .insert(ui::tid(format!("studio.input.usage.{n}")));
        ui::label(
            c,
            theme,
            r,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            format!("{}:{}", u.rel, u.line),
        );
        ui::label(
            c,
            theme,
            r,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            u.text.clone(),
        );
    }
}

fn live_column(c: &mut Commands, theme: &PrismTheme, host: Entity, map: &InputMap) {
    let col = column(c, host, Some(300.0), "studio.input.live");
    header(c, theme, col, "Live test", "live");
    let t = ui::label(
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
        let r = row(c, col, 6);
        c.entity(r).insert(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            min_height: Val::Px(24.0),
            ..default()
        });
        let n = ui::label(
            c,
            theme,
            r,
            TextRole::Body,
            token::TEXT_PRIMARY,
            a.name.clone(),
        );
        c.entity(n).insert(Node {
            width: Val::Px(86.0),
            flex_shrink: 0.0,
            ..default()
        });
        c.spawn((
            Node {
                width: Val::Px(10.0),
                height: Val::Px(10.0),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            Live::Dot(a.name.clone()),
            ui::tid(format!("studio.input.live.{}.dot", a.name)),
            ChildOf(r),
        ));
        if a.kind != Kind::Button {
            let bar = c
                .spawn((
                    Node {
                        width: Val::Px(90.0),
                        height: Val::Px(8.0),
                        flex_shrink: 0.0,
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::SURFACE_HIGH)),
                    ChildOf(r),
                ))
                .id();
            // the fill grows from the middle of the bar: -1 is the left half, +1 the right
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
        }
        let v = ui::label(
            c,
            theme,
            r,
            TextRole::Caption,
            token::TEXT_SECONDARY,
            if a.kind == Kind::Button { "up" } else { "0.00" },
        );
        c.entity(v).insert((
            Live::Text(a.name.clone()),
            ui::tid(format!("studio.input.live.{}.text", a.name)),
        ));
    }
}

// ---- systems -------------------------------------------------------------------------------

/// Is the input editor the view on screen?
fn showing(studio: &Studio) -> bool {
    studio.view.mode == ViewMode::Input && studio.input_doc().is_some()
}

/// The search field hides the rows that do not match (the list is not rebuilt: the field keeps
/// its focus).
fn filter_rows(
    studio: Res<Studio>,
    mut rows: Query<(&ActionRow, &RowCtx, &mut Node), Without<CtxGroup>>,
    mut groups: Query<(&CtxGroup, &mut Node), Without<ActionRow>>,
    mut last: Local<String>,
) {
    if *last == studio.input.search {
        return;
    }
    last.clone_from(&studio.input.search);
    let q = studio.input.search.to_lowercase();
    let mut found: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (r, ctx, mut n) in &mut rows {
        let show = q.is_empty() || r.hay.contains(&q);
        if show {
            found.insert(ctx.0.clone());
        }
        let d = if show { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
    }
    // a group with no row the search finds is hidden with its header (collapsed groups have no
    // rows: they go by the file, so the build decides those)
    for (g, mut n) in &mut groups {
        let d = if q.is_empty() || found.contains(&g.ctx) {
            Display::Flex
        } else {
            Display::None
        };
        if n.display != d {
            n.display = d;
        }
    }
}

/// A row pressed and moved far enough is being dragged: the drop on a context moves it there.
fn on_row_drag(
    ev: On<PointerDrag>,
    rows: Query<&ActionRow>,
    mut studio: ResMut<Studio>,
    scale: Res<UiScale>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let Ok(r) = rows.get(ev.event_target()) else {
        return;
    };
    let st = &mut studio.bypass_change_detection().input;
    st.drag_dist = ev.distance.length() / scale.0.max(0.01);
    if st.drag.is_none() && crate::drag::is_drag(ev.distance / scale.0.max(0.01)) {
        st.drag = Some(r.name.clone());
    }
}

fn on_row_drag_end(
    ev: On<PointerDragEnd>,
    rows: Query<&ActionRow>,
    mut studio: ResMut<Studio>,
    mut groups: Query<&mut BackgroundColor, With<CtxGroup>>,
) {
    if rows.contains(ev.event_target()) {
        studio.bypass_change_detection().input.drag = None;
        for mut bg in &mut groups {
            bg.0 = Color::NONE;
        }
    }
}

/// A context that takes the drag lights up.
fn on_ctx_enter(
    ev: On<PointerDragEnter>,
    groups: Query<&CtxGroup>,
    mut colors: Query<&mut BackgroundColor, With<CtxGroup>>,
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
) {
    let Ok(g) = groups.get(ev.event_target()) else {
        return;
    };
    for mut bg in &mut colors {
        bg.0 = Color::NONE;
    }
    if studio.input.drag.is_some()
        && studio.input_context_of(studio.input.drag.as_deref().unwrap_or(""))
            != Some(g.ctx.clone())
        && let Ok(mut bg) = colors.get_mut(ev.event_target())
    {
        bg.0 = theme.color_a(token::ACCENT_TOOLS, 0.18);
    }
}

fn on_ctx_drop(
    mut ev: On<PointerDragDrop>,
    groups: Query<&CtxGroup>,
    mut studio: ResMut<Studio>,
    mut out: MessageWriter<StudioCommand>,
    mut colors: Query<&mut BackgroundColor, With<CtxGroup>>,
) {
    let Ok(g) = groups.get(ev.event_target()) else {
        return;
    };
    ev.propagate(false);
    for mut bg in &mut colors {
        bg.0 = Color::NONE;
    }
    let Some(action) = studio.bypass_change_detection().input.drag.take() else {
        return;
    };
    if studio.input_context_of(&action).as_deref() != Some(g.ctx.as_str()) {
        out.write(StudioCommand::Input(InputCmd::SetContext {
            action,
            context: g.ctx.clone(),
        }));
    }
}

fn pad_axis_of(name: &str) -> Option<GamepadAxis> {
    Some(match name {
        "LeftStickX" => GamepadAxis::LeftStickX,
        "LeftStickY" => GamepadAxis::LeftStickY,
        "LeftZ" => GamepadAxis::LeftZ,
        "RightStickX" => GamepadAxis::RightStickX,
        "RightStickY" => GamepadAxis::RightStickY,
        "RightZ" => GamepadAxis::RightZ,
        _ => return None,
    })
}

/// What the Studio's own devices say right now.
fn devices(
    keys: Option<&ButtonInput<KeyCode>>,
    mouse: Option<&ButtonInput<MouseButton>>,
    pads: &Query<&Gamepad>,
) -> Devices {
    let mut d = Devices::default();
    if let Some(k) = keys {
        d.keys = k.get_pressed().map(|k| format!("{k:?}")).collect();
    }
    if let Some(m) = mouse {
        d.mouse = m.get_pressed().map(|m| format!("{m:?}")).collect();
    }
    for p in pads {
        d.pad_buttons
            .extend(p.get_pressed().map(|b| format!("{b:?}")));
        for name in im::PAD_AXES {
            if let Some(v) = pad_axis_of(name).and_then(|a| p.get(a))
                && v != 0.0
            {
                d.pad_axes.push(((*name).to_string(), v));
            }
        }
    }
    d
}

/// Listen: the next key, chord (Shift, Ctrl or Alt held with a key), mouse button or gamepad button
/// (or a pushed stick) is bound.
fn listen(
    studio: Res<Studio>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    pads: Query<&Gamepad>,
    mut out: MessageWriter<StudioCommand>,
    mut was: Local<Option<Listen>>,
    mut frames: Local<u32>,
    mut used: Local<bool>,
) {
    let Some(l) = studio.input.listen.clone() else {
        *was = None;
        return;
    };
    if was.as_ref() != Some(&l) {
        *was = Some(l.clone());
        *frames = 0;
    }
    // the click that started it is over by the next frame
    *frames += 1;
    if *frames < 2 {
        return;
    }
    let bind = |out: &mut MessageWriter<StudioCommand>, b: Binding| {
        out.write(StudioCommand::Input(InputCmd::AddBinding {
            action: l.action.clone(),
            binding: b,
        }));
        out.write(StudioCommand::Input(InputCmd::Listen(None)));
    };
    if let Some(k) = keys.as_deref() {
        if k.just_pressed(KeyCode::Escape) {
            out.write(StudioCommand::Input(InputCmd::Listen(None)));
            return;
        }
        // Cmd+key is a Studio command (Cmd+S saves), not a binding: a Cmd chord is set with the
        // modifier chips of a chord row
        let cmd = k.pressed(KeyCode::SuperLeft) || k.pressed(KeyCode::SuperRight);
        let held: Vec<&str> = im::MODIFIERS
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                *i != 3
                    && k.get_pressed()
                        .any(|p| im::modifier_of_key(&format!("{p:?}")) == Some(*i))
            })
            .map(|(_, n)| *n)
            .collect();
        if !cmd {
            // a modifier on its own is a key once it is let go without a key pressed with it
            if let Some(m) = k
                .get_just_released()
                .find(|r| im::modifier_of_key(&format!("{r:?}")).is_some())
                && !*used
            {
                let name = format!("{m:?}");
                if im::is_key(&name) && l.slot.is_none() {
                    *used = false;
                    return bind(&mut out, Binding::Key(im::key_spelling(&name)));
                }
            }
            if held.is_empty() {
                *used = false;
            }
            let pressed = k
                .get_just_pressed()
                .map(|key| format!("{key:?}"))
                .find(|n| im::modifier_of_key(n).is_none() && im::is_key(n));
            if let Some(name) = pressed {
                if let Some((i, slot)) = &l.slot {
                    out.write(StudioCommand::Input(InputCmd::SlotAdd {
                        action: l.action.clone(),
                        index: *i,
                        slot: slot.clone(),
                        key: name,
                    }));
                    out.write(StudioCommand::Input(InputCmd::Listen(None)));
                } else if held.is_empty() {
                    bind(&mut out, Binding::Key(im::key_spelling(&name)));
                } else {
                    *used = true;
                    bind(
                        &mut out,
                        Binding::Chord {
                            mods: held.iter().map(|m| (*m).to_string()).collect(),
                            key: im::key_spelling(&name),
                        },
                    );
                }
                return;
            }
        }
    }
    if l.slot.is_some() {
        return;
    }
    if let Some(m) = mouse.as_deref()
        && let Some(b) = m.get_just_pressed().next()
    {
        let name = format!("{b:?}");
        if im::MOUSE.contains(&name.as_str()) {
            return bind(&mut out, Binding::Mouse(name));
        }
    }
    for p in &pads {
        if let Some(b) = p.get_just_pressed().next() {
            let name = format!("{b:?}");
            if im::PAD_BUTTONS.contains(&name.as_str()) {
                return bind(&mut out, Binding::Pad(name));
            }
        }
        for name in im::PAD_AXES {
            if pad_axis_of(name)
                .and_then(|a| p.get(a))
                .is_some_and(|v| v.abs() > 0.7)
            {
                return bind(&mut out, Binding::PadAxis((*name).to_string()));
            }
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

/// Fills the live panel: the running game's values over the link, or the Studio's own devices
/// hitting the bindings.
fn update_live(
    studio: Res<Studio>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    pads: Query<&Gamepad>,
    mut live: ResMut<LiveValues>,
    mut parts: LiveParts,
    theme: Res<PrismTheme>,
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
        LiveSource::Game
    } else {
        let d = devices(keys.as_deref(), mouse.as_deref(), &pads);
        let taken = im::taken_keys(&map.actions, &d);
        for a in &map.actions {
            values.insert(a.name.clone(), im::evaluate_with(a, &d, &taken));
        }
        LiveSource::Local
    };
    if live.values == values && live.source == source {
        return;
    }
    live.values = values;
    live.source = source;
    let on = theme.color(token::ACCENT_TOOLS);
    let off = theme.color(token::SURFACE_HIGH);
    for (part, node, text, bg) in &mut parts {
        match part {
            Live::Title => {
                if let Some(mut t) = text {
                    t.0 = match source {
                        LiveSource::Game => "Live from the running game".to_string(),
                        LiveSource::Local => {
                            "Local preview: press keys over this window".to_string()
                        }
                    };
                }
            }
            Live::Fill(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut node) = node {
                    let x = v.0.clamp(-1.0, 1.0);
                    node.width = Val::Percent(x.abs() * 50.0);
                    node.left = Val::Percent(if x < 0.0 { 50.0 + x * 50.0 } else { 50.0 });
                }
            }
            Live::Text(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut t) = text {
                    let kind = map.actions.iter().find(|a| a.name == *n).map(|a| a.kind);
                    t.0 = match kind {
                        Some(Kind::Button) => if v.2 { "down" } else { "up" }.to_string(),
                        Some(Kind::Vec2) => format!("{:.2}, {:.2}", v.0, v.1),
                        _ => format!("{:.2}", v.0),
                    };
                }
            }
            Live::Dot(n) => {
                let v = live.values.get(n).copied().unwrap_or_default();
                if let Some(mut bg) = bg {
                    bg.0 = if v.2 { on } else { off };
                }
            }
        }
    }
}
