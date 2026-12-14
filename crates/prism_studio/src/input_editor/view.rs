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
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, EnumSpec, NotesChanged, Tooltip, spawn_enum_field, spawn_notes_field,
};
use prism_studio_core::input_map::{self as im, Binding, Devices, InputMap, Kind};

use super::form::{Part, devices_of, editor_column, live_column};
use super::model::{InputCmd, Listen, LiveSource};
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
    /// The search field of the "Add binding" popover.
    AddSearch,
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
    /// The dot of a vec2 in its ring.
    Stick(String),
    /// The panel's title.
    Title,
}

/// The values the live panel shows (kept out of [`Studio`], which would flag a change every frame).
#[derive(Resource, Default)]
pub struct LiveValues {
    pub values: std::collections::HashMap<String, (f32, f32, bool)>,
    pub source: LiveSource,
    pub kinds: std::collections::HashMap<String, Kind>,
    /// The bindings (action, index) that fire against the Studio's own devices.
    pub fired: std::collections::HashSet<(String, usize)>,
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
        .add_observer(super::form::on_enum)
        .init_resource::<super::form::InputLayout>()
        .add_systems(
            Update,
            (
                filter_rows,
                super::form::filter_picker,
                listen,
                super::form::update_live,
                super::form::paint_live,
                super::form::responsive,
            )
                .chain(),
        );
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
        Field::AddSearch => st.add_search = t,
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

pub(super) fn column(
    c: &mut Commands,
    parent: Entity,
    width: Option<f32>,
    id: &str,
    part: super::form::Part,
) -> Entity {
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
            row_gap: Val::Px(4.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        // the wheel and the trackpad scroll it (I7)
        bevy::ui_widgets::ScrollArea,
        part,
        ui::tid(id.to_string()),
        ChildOf(parent),
    ))
    .id()
}

fn header(c: &mut Commands, theme: &PrismTheme, parent: Entity, title: &str, id: &str) {
    let h = c
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(10.0)),
                padding: UiRect::vertical(Val::Px(2.0)),
                flex_shrink: 0.0,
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

pub(super) fn row(c: &mut Commands, parent: Entity, gap: i32) -> Entity {
    c.spawn((
        Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(gap as f32),
            min_height: Val::Px(26.0),
            // never shrunk and never wrapped: a wrapped row in a column that may shrink has no height
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(parent),
    ))
    .id()
}

pub(super) fn text_field(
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

pub(super) fn chip_button(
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
                min_width: Val::Px(0.0),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            Part::Host,
            ui::tid("studio.input"),
            ChildOf(parent),
        ))
        .id();
    let map = match studio.input_map() {
        Some(Ok(m)) => m,
        Some(Err(e)) => {
            let body = column(c, host, None, "studio.input.error", Part::Editor);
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
    // the form and the live panel: side by side when wide, one under the other when not
    let right = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                ..default()
            },
            Part::Right,
            bevy::ui_widgets::ScrollArea,
            ui::tid("studio.input.right"),
            ChildOf(host),
        ))
        .id();
    editor_column(
        c,
        theme,
        right,
        studio,
        &map,
        &conflicts,
        sel.as_deref(),
        &rel,
    );
    live_column(c, theme, right, &map);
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
    let col = column(c, host, Some(300.0), "studio.input.actions", Part::Actions);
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
            // a place to drop an action: dashed in spirit, a plain border in fact
            let z = c
                .spawn((
                    Node {
                        margin: UiRect::new(
                            Val::Px(18.0),
                            Val::Px(0.0),
                            Val::Px(2.0),
                            Val::Px(4.0),
                        ),
                        min_height: Val::Px(34.0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BorderColor::all(theme.color(token::BORDER_SUBTLE)),
                    ui::tid(format!("studio.input.ctx.{}.empty", ctx_key(&ctx))),
                    ChildOf(group),
                ))
                .id();
            ui::label(
                c,
                theme,
                z,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "Drop an action here",
            );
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
    let nk = spawn_enum_field(
        c,
        theme,
        r2,
        "studio.input.new.kind",
        EnumSpec::new(Kind::ALL.iter().map(|k| k.name())),
        Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0),
    );
    c.entity(nk).insert(super::form::NewKindCtl);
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
    let name = if ctx.is_empty() { "No context" } else { ctx };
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
            padding: UiRect::new(Val::Px(18.0), Val::Px(6.0), Val::Px(0.0), Val::Px(0.0)),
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
    // the devices its bindings are on, as small icons
    let count = a.bindings.len();
    let devs = c
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                flex_shrink: 0.0,
                ..default()
            },
            Tooltip::new(match count {
                0 => "No bindings".to_string(),
                1 => "1 binding".to_string(),
                n => format!("{n} bindings"),
            }),
            ui::tid(format!("studio.input.action.{}.bindings", a.name)),
            ChildOf(r),
        ))
        .id();
    for d in devices_of(a) {
        ui::icon(c, theme, devs, d.icon(), 12.0, token::TEXT_TERTIARY);
    }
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

pub(super) fn warn_box(
    c: &mut Commands,
    theme: &PrismTheme,
    col: Entity,
    studio: &Studio,
    text: &str,
) {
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

// ---- systems -------------------------------------------------------------------------------

/// Is the input editor the view on screen?
pub(super) fn showing(studio: &Studio) -> bool {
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
pub(super) fn devices(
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
#[allow(clippy::too_many_arguments)]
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
