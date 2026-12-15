//! The workspace: what the Studio shows while a project is open, left of the shell's zone.
//!
//! ```text
//! ┌ project bar: name · path ………………… build status · Build · Cancel ┐
//! ├ tabs: rock.mat.ron •  | notes.md                                      ┤
//! ├ toolbar: Undo Redo | Values Text ………… state · Save                    ┤
//! │ the document: a tree of fields (RON), a text field, or the text        │
//! └────────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! There is no per-kind editor yet (S3 to S6 bring them). This is the generic one that exercises
//! the document manager end to end: any RON file is a tree whose numbers, booleans and strings can
//! be edited in place; any other file is its text. Every edit goes through
//! [`prism_studio_core::document::Document`], so it is one line of the file, one undo step per
//! gesture, and the title shows the dirty dot.

use bevy::prelude::*;
use bevy::ui_widgets::ValueChange;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{Pillar, PrismTheme, TextRole, layer, token};
use bevy_prism::inspector::widgets::kit::notes::{NotesChanged, spawn_notes_field};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, NumberSpec, spawn_empty_state, spawn_number_field, spawn_toggle_field,
};
use bevy_prism::inspector::widgets::kit::{Ellipsis, Tooltip};
use prism_doc::{Kind, Path as DocPath, RonDoc};
use prism_studio_core::document::{Document, External};

use crate::commands::{StudioCommand, kbd};
use crate::model::{Answer, Prompt, Studio, ViewMode};
use crate::pages;
use crate::ui;

/// The most rows of the value tree that are built.
const MAX_ROWS: usize = 700;

/// A control that edits the value at `path` of the document `rel`.
#[derive(Component, Clone, Debug)]
pub struct DocField {
    /// The document's key.
    pub rel: String,
    /// The value's path.
    pub path: DocPath,
    /// What kind of control it is.
    pub kind: FieldKind,
}

/// The kinds of control a value gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// A number field; `integer` writes whole numbers.
    Number {
        /// Whole numbers only.
        integer: bool,
    },
    /// A switch.
    Bool,
    /// A string, edited as text.
    Str,
    /// The text of a plain-text document.
    Whole,
}

// ---- the project bar, the tabs and the toolbar ------------------------------------------------

/// The icon of a document's tab: its asset kind's (the same as in Assets, the Type menu and the
/// reference fields), else the file's.
fn doc_icon(d: &prism_studio_core::document::Document) -> Icon {
    d.kind()
        .map_or_else(|| pages::file_icon(d.rel()), crate::browser::kind_icon)
}

/// Builds the tabs and the toolbar into `parent` (the project bar moved to the top bar, SH2).
pub fn build_bar(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(s) = studio.session() else { return };
    // The tabs.
    let docs = s.docs();
    let game_active = studio.view.game;
    let tabs = c
        .spawn((
            Node {
                height: Val::Px(crate::theme::STRIP_H),
                align_items: AlignItems::FlexEnd,
                // One row, never stacked: the tabs that do not fit fold into the overflow menu, and
                // the active one always shows (tabs.rs).
                column_gap: Val::Px(1.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_STATUS)),
            ui::tid("studio.tabs"),
            ChildOf(parent),
        ))
        .id();
    game_tab(c, theme, tabs, studio);
    for d in docs.iter() {
        let active = !game_active && docs.active() == Some(d.rel());
        let tab = ui::clickable_row(
            c,
            theme,
            tabs,
            Node {
                height: Val::Px(crate::theme::STRIP_H),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(7.0),
                border: UiRect::bottom(Val::Px(2.0)),
                border_radius: BorderRadius::top(Val::Px(6.0)),
                // a tab is as wide as its name up to a limit (the name is cut in the middle)
                max_width: Val::Px(220.0),
                min_width: Val::Px(0.0),
                flex_shrink: 0.0,
                ..default()
            },
            StudioCommand::ActivateDocument(d.rel().to_string()),
        );
        let rest = if active {
            theme.color(token::SURFACE_BASE)
        } else {
            Color::NONE
        };
        c.entity(tab).insert((
            crate::tabs::StripTab::new(
                d.title(),
                Some(doc_icon(d)),
                active,
                StudioCommand::ActivateDocument(d.rel().to_string()),
            ),
            BackgroundColor(rest),
            BorderColor::all(if active {
                theme.color(token::ACCENT_TOOLS)
            } else {
                Color::NONE
            }),
            ui::Clickable {
                command: StudioCommand::ActivateDocument(d.rel().to_string()),
                rest,
                hover: theme.color(token::SURFACE_HIGH),
            },
            ui::tid(format!("studio.tab.{}", d.rel())),
        ));
        ui::icon(c, theme, tab, doc_icon(d), 13.0, token::TEXT_SECONDARY);
        // The name sits in a box that may shrink and clips, and is cut in the middle when it does.
        let name_box = c
            .spawn((
                Node {
                    flex_shrink: 1.0,
                    min_width: Val::Px(0.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(tab),
            ))
            .id();
        c.spawn((
            Text::new(d.title()),
            theme.text(if active {
                TextRole::SmallStrong
            } else {
                TextRole::Small
            }),
            TextColor(theme.color(if d.is_orphaned() {
                token::STATUS_WARNING
            } else if active {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_SECONDARY
            })),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            ui::MiddleEllipsis {
                full: d.title().to_string(),
            },
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(name_box),
        ));
        let close = ui::button(
            c,
            theme,
            tab,
            format!("studio.tab_close.{}", d.rel()),
            "",
            Some(Icon::Close),
            None,
            ButtonKind::Ghost,
            StudioCommand::CloseDocument(Some(d.rel().to_string())),
            true,
        );
        c.entity(close).insert(Node {
            width: Val::Px(20.0),
            height: Val::Px(20.0),
            min_width: Val::Px(20.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        });
    }
    crate::tabs::make_strip(c, theme, tabs);
    // The toolbar of the active document (the Game tab has none).
    if game_active {
        return;
    }
    let Some(doc) = docs.active_doc() else { return };
    let tool = c
        .spawn((
            Node {
                height: Val::Px(40.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(0.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_BASE)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            ui::tid("studio.toolbar"),
            ChildOf(parent),
        ))
        .id();
    let undo = ui::button(
        c,
        theme,
        tool,
        "studio.undo",
        "",
        Some(Icon::Undo),
        None,
        ButtonKind::Ghost,
        StudioCommand::Undo,
        doc.can_undo(),
    );
    c.entity(undo).insert(Tooltip::new(match doc.undo_label() {
        Some(l) => format!("Undo {l}"),
        None => "Nothing to undo".to_string(),
    }));
    let redo = ui::button(
        c,
        theme,
        tool,
        "studio.redo",
        "",
        Some(Icon::Redo),
        None,
        ButtonKind::Ghost,
        StudioCommand::Redo,
        doc.can_redo(),
    );
    c.entity(redo).insert(Tooltip::new(match doc.redo_label() {
        Some(l) => format!("Redo {l}"),
        None => "Nothing to redo".to_string(),
    }));
    // The next undo step's label (or the redo one), cut to what fits; with nothing to undo or
    // redo the box stays as a spacer and says nothing.
    let hint = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            ChildOf(tool),
        ))
        .id();
    let step = match (doc.undo_label(), doc.redo_label()) {
        (Some(u), _) => Some(format!("Undo: {u}")),
        (None, Some(r)) => Some(format!("Redo: {r}")),
        _ => None,
    };
    if let Some(text) = step {
        c.spawn((
            Text::new(text.clone()),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            Ellipsis::new(text.clone()),
            Node {
                min_width: Val::Px(0.0),
                ..default()
            },
            ChildOf(hint),
        ));
        c.entity(hint).insert(Tooltip::new(text));
    }
    // State chips.
    let mode = studio.view.mode;
    if let Some(reason) = doc.read_only() {
        ui::chip(
            c,
            theme,
            tool,
            Icon::Lock,
            &format!("read-only: {reason}"),
            token::STATUS_WARNING,
        );
    }
    if doc.is_orphaned() {
        ui::chip(
            c,
            theme,
            tool,
            Icon::Warning,
            "deleted on disk",
            token::STATUS_WARNING,
        );
    }
    if matches!(doc.external(), Some(External::Changed { .. })) {
        ui::chip(
            c,
            theme,
            tool,
            Icon::Warning,
            "changed on disk",
            token::STATUS_WARNING,
        );
    }
    if doc.is_ron() {
        let seg = |c: &mut Commands, label: &str, m: ViewMode, id: &'static str| {
            ui::button(
                c,
                theme,
                tool,
                id,
                label,
                None,
                None,
                if mode == m {
                    ButtonKind::Secondary
                } else {
                    ButtonKind::Ghost
                },
                StudioCommand::SetViewMode(m),
                true,
            );
        };
        if prism_studio_core::ui_edit::is_ui(doc) {
            seg(c, "Editor", ViewMode::Ui, "studio.view.ui");
        } else if prism_studio_core::ui_edit::is_style(doc) {
            seg(c, "Editor", ViewMode::Style, "studio.view.style");
        } else if prism_studio_core::input_map::is_input(doc) {
            seg(c, "Editor", ViewMode::Input, "studio.view.input");
        } else if prism_studio_core::graph_edit::is_graph(doc) {
            seg(c, "Graph", ViewMode::Graph, "studio.view.graph");
        } else if prism_studio_core::scene::is_scene(doc) {
            seg(c, "Viewport", ViewMode::Viewport, "studio.view.viewport");
        }
        if prism_studio_core::data::is_data(doc) {
            seg(c, "Data", ViewMode::Data, "studio.view.data");
        }
        if prism_studio_core::editor::Lang::of(doc.rel()).is_code() {
            seg(c, "Script", ViewMode::Script, "studio.view.script");
        } else {
            seg(c, "Values", ViewMode::Values, "studio.view.values");
        }
        seg(c, "Text", ViewMode::Text, "studio.view.text");
    }
    let save = ui::button(
        c,
        theme,
        tool,
        "studio.save",
        "Save",
        Some(Icon::Save),
        None,
        if doc.needs_save() {
            ButtonKind::Primary
        } else {
            ButtonKind::Ghost
        },
        StudioCommand::Save,
        doc.needs_save(),
    );
    c.entity(save).insert(Tooltip::new("Save").kbd(kbd("S")));
}

// ---- the document -----------------------------------------------------------------------------

/// The pinned `Game` tab, left of the document tabs: never closable, a green dot while the game
/// runs (§9.1).
fn game_tab(c: &mut Commands, theme: &PrismTheme, tabs: Entity, studio: &Studio) {
    let active = studio.view.game;
    let running = studio
        .session()
        .is_some_and(|s| s.play().state().has_process());
    let rest = if active {
        theme.color(token::SURFACE_BASE)
    } else {
        Color::NONE
    };
    let tab = ui::clickable_row(
        c,
        theme,
        tabs,
        Node {
            height: Val::Px(crate::theme::STRIP_H),
            padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(7.0),
            border: UiRect::bottom(Val::Px(2.0)),
            border_radius: BorderRadius::top(Val::Px(6.0)),
            flex_shrink: 0.0,
            ..default()
        },
        StudioCommand::ShowGame,
    );
    c.entity(tab).insert((
        crate::tabs::StripTab::new("Game", Some(Icon::Play), active, StudioCommand::ShowGame)
            .pinned(),
        BackgroundColor(rest),
        BorderColor::all(if active {
            theme.color(token::ACCENT_TOOLS)
        } else {
            Color::NONE
        }),
        ui::Clickable {
            command: StudioCommand::ShowGame,
            rest,
            hover: theme.color(token::SURFACE_HIGH),
        },
        ui::tid("studio.tab.game"),
    ));
    ui::icon(c, theme, tab, Icon::Play, 13.0, token::TEXT_SECONDARY);
    ui::label(
        c,
        theme,
        tab,
        if active {
            TextRole::SmallStrong
        } else {
            TextRole::Small
        },
        if active {
            token::TEXT_PRIMARY
        } else {
            token::TEXT_SECONDARY
        },
        "Game",
    );
    if running {
        c.spawn((
            Node {
                width: Val::Px(7.0),
                height: Val::Px(7.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme.color(token::STATUS_SUCCESS)),
            ui::tid("studio.tab.game.dot"),
            bevy_prism::inspector::widgets::kit::common::inert(),
            ChildOf(tab),
        ));
    }
}

/// What the document region was built from: it is built again when any of it changes.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct DocBuilt {
    /// The region's counter.
    pub rev: u64,
}

/// Builds the document view of the active document into `parent`.
pub fn build_doc(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    data: Option<&crate::data_model::DataView>,
) {
    let Some(s) = studio.session() else { return };
    if studio.view.game {
        crate::game_ui::build(c, theme, parent, studio);
        return;
    }
    let Some(doc) = s.docs().active_doc() else {
        spawn_empty_state(
            c,
            theme,
            parent,
            "studio.doc.empty",
            Icon::File,
            "No document open",
            "Open a file from the Assets page, or press the palette key and type \"Open file\".",
            None,
        );
        return;
    };
    // A notice when the disk and the document disagree.
    banner(c, theme, parent, doc);
    // A panel of Prism's edits this file, or no panel can (S6).
    crate::hosted_ui::header(c, theme, parent, studio, doc);
    let mode = if doc.is_ron()
        || prism_studio_core::editor::Lang::of(doc.rel()).is_code()
        || prism_studio_core::graph_edit::is_graph(doc)
    {
        studio.view.mode
    } else {
        ViewMode::Values
    };
    // The viewport is a scene's view; any other document in that mode shows its values.
    let mode = match mode {
        ViewMode::Viewport
            if prism_studio_core::scene::is_scene(doc)
                && !prism_studio_core::ui_edit::is_ui(doc) =>
        {
            ViewMode::Viewport
        }
        ViewMode::Viewport => ViewMode::Values,
        // the UI editor is a UI document's, the style editor a style sheet's
        ViewMode::Ui if prism_studio_core::ui_edit::is_ui(doc) => ViewMode::Ui,
        ViewMode::Ui => ViewMode::Values,
        ViewMode::Style if prism_studio_core::ui_edit::is_style(doc) => ViewMode::Style,
        ViewMode::Style => ViewMode::Values,
        // the input editor is an input map's
        ViewMode::Input if prism_studio_core::input_map::is_input(doc) => ViewMode::Input,
        ViewMode::Input => ViewMode::Values,
        // the graph editor is a shader graph's
        ViewMode::Graph if prism_studio_core::graph_edit::is_graph(doc) => ViewMode::Graph,
        ViewMode::Graph => ViewMode::Values,
        // The data view is a data asset's; any other document in that mode shows its values.
        ViewMode::Data if prism_studio_core::data::is_data(doc) => ViewMode::Data,
        ViewMode::Data => ViewMode::Values,
        // The editor is a script's; any other document in that mode shows its values.
        ViewMode::Script if !prism_studio_core::editor::Lang::of(doc.rel()).is_code() => {
            ViewMode::Values
        }
        m => m,
    };
    match mode {
        ViewMode::Viewport => crate::viewport::ui::build(c, theme, parent, studio),
        ViewMode::Ui => crate::ui_editor::view::build(c, theme, parent, studio),
        ViewMode::Style => crate::ui_editor::style::build(c, theme, parent, studio),
        ViewMode::Input => crate::input_editor::view::build(c, theme, parent, studio),
        ViewMode::Graph => {
            // Prism's node canvas goes here (`graph_tab::attach`), so the canvas outlives this view
            c.spawn((
                Node {
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    ..default()
                },
                crate::graph_tab::GraphSlot(doc.rel().to_string()),
                ChildOf(parent),
            ));
        }
        ViewMode::Data => match data {
            Some(v) => crate::data_ui::build(c, theme, parent, v),
            None => crate::code::build(c, theme, parent, studio, doc.rel()),
        },
        ViewMode::Script => crate::code::build(c, theme, parent, studio, doc.rel()),
        ViewMode::Text => crate::code::build(c, theme, parent, studio, doc.rel()),
        ViewMode::Values => match doc.ron() {
            Some(ron) => tree_view(c, theme, parent, doc, ron, studio),
            None => crate::code::build(c, theme, parent, studio, doc.rel()),
        },
    }
}

fn banner(c: &mut Commands, theme: &PrismTheme, parent: Entity, doc: &Document) {
    let message = match (doc.external(), doc.is_orphaned()) {
        (Some(External::Changed { .. }), _) => Some(format!(
            "{} changed on disk while it has unsaved edits. Keep yours, take theirs, or decide later; nothing is overwritten until you do.",
            doc.name()
        )),
        (Some(External::Invalid { error }), _) => Some(format!(
            "{} changed on disk but the new text is not valid ({error}). Your version is kept.",
            doc.name()
        )),
        (None, true) => Some(format!(
            "{} was deleted on disk. Your text is kept: Save writes the file again.",
            doc.name()
        )),
        _ => None,
    };
    let Some(m) = message else { return };
    let row = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::STATUS_WARNING_DIM)),
            ui::tid("studio.doc.banner"),
            ChildOf(parent),
        ))
        .id();
    ui::icon(c, theme, row, Icon::Warning, 14.0, token::STATUS_WARNING);
    c.spawn((
        Text::new(m),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            ..default()
        },
        ChildOf(row),
    ));
}

// ---- the value tree ---------------------------------------------------------------------------

fn expanded(studio: &Studio, rel: &str, path: &DocPath, depth: usize) -> bool {
    studio
        .view
        .toggled
        .get(&format!("{rel}::{path}"))
        .copied()
        .unwrap_or(depth < 3)
}

fn tree_view(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    doc: &Document,
    ron: &RonDoc,
    studio: &Studio,
) {
    let scroll = ui::scroll_area(c, parent);
    c.entity(scroll).insert(ui::tid("studio.doc.tree"));
    let mut rows = 0;
    tree_rows(
        c,
        theme,
        scroll,
        doc.rel(),
        ron,
        &DocPath::root(),
        0,
        studio,
        &mut rows,
        doc.read_only().is_some(),
    );
    if rows >= MAX_ROWS {
        ui::label(
            c,
            theme,
            scroll,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            "The tree stops here; the Text view shows the whole file.",
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn tree_rows(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    rel: &str,
    ron: &RonDoc,
    path: &DocPath,
    depth: usize,
    studio: &Studio,
    rows: &mut usize,
    read_only: bool,
) {
    let Ok((_, entries)) = ron.entries(path) else {
        return;
    };
    for e in entries {
        if *rows >= MAX_ROWS {
            return;
        }
        *rows += 1;
        let child = path.join(e.seg.clone());
        let indent = 8.0 + depth as f32 * 16.0;
        if e.kind.is_container() {
            let open = expanded(studio, rel, &child, depth + 1);
            let count = ron.entries(&child).map(|(_, r)| r.len()).unwrap_or(0);
            let row = ui::clickable_row(
                c,
                theme,
                parent,
                Node {
                    height: Val::Px(theme.metrics().row),
                    padding: UiRect::left(Val::Px(indent)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                StudioCommand::ToggleNode(format!("{rel}::{child}")),
            );
            c.entity(row)
                .insert(ui::tid(format!("studio.node.{child}")));
            ui::icon(
                c,
                theme,
                row,
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                12.0,
                token::TEXT_SECONDARY,
            );
            ui::label(
                c,
                theme,
                row,
                TextRole::SmallStrong,
                token::TEXT_PRIMARY,
                e.label.clone(),
            );
            ui::label(
                c,
                theme,
                row,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("{} · {count}", kind_name(e.kind)),
            );
            if open {
                tree_rows(
                    c,
                    theme,
                    parent,
                    rel,
                    ron,
                    &child,
                    depth + 1,
                    studio,
                    rows,
                    read_only,
                );
            }
        } else {
            let row = c
                .spawn((
                    Node {
                        min_height: Val::Px(theme.metrics().row),
                        padding: UiRect::left(Val::Px(indent + 18.0)),
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ChildOf(parent),
                ))
                .id();
            c.spawn((
                Text::new(e.label.clone()),
                theme.text(TextRole::Small),
                TextColor(theme.color(token::TEXT_SECONDARY)),
                TextLayout {
                    linebreak: LineBreak::NoWrap,
                    ..default()
                },
                Node {
                    width: Val::Px(150.0),
                    flex_shrink: 0.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
                ChildOf(row),
            ));
            leaf(c, theme, row, rel, &child, &e.text, read_only);
        }
    }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Struct => "struct",
        Kind::Map => "map",
        Kind::List => "list",
        Kind::Tuple => "tuple",
        Kind::Leaf => "value",
    }
}

/// The control for one value: a number field, a switch, a text field, or its text.
fn leaf(
    c: &mut Commands,
    theme: &PrismTheme,
    row: Entity,
    rel: &str,
    path: &DocPath,
    text: &str,
    read_only: bool,
) {
    let id = format!("studio.field.{rel}.{path}");
    let field = |kind| DocField {
        rel: rel.to_string(),
        path: path.clone(),
        kind,
    };
    if !read_only {
        if let Some((value, integer)) = parse_number(text) {
            let spec = NumberSpec {
                precision: if integer { 0 } else { 3 },
                integer,
                step: integer.then_some(1.0),
                pillar: Pillar::Tools,
                ..default()
            };
            let f = spawn_number_field(c, theme, row, id, spec, value);
            c.entity(f).insert(field(FieldKind::Number { integer }));
            return;
        }
        if text == "true" || text == "false" {
            let f = spawn_toggle_field(c, theme, row, id, text == "true", None, Pillar::Tools);
            c.entity(f).insert(field(FieldKind::Bool));
            return;
        }
        if let Some(s) = unquote(text) {
            let f = spawn_notes_field(c, theme, row, id, &s, 1.0);
            c.entity(f).insert(field(FieldKind::Str));
            return;
        }
    }
    // Anything else (an identifier, `Some(..)`, a char, a number in another notation): its text.
    c.spawn((
        Text::new(text.to_string()),
        theme.text(TextRole::MonoSmall),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        ChildOf(row),
    ));
}

/// A RON number literal as `(value, is a whole number)`: `0.6`, `-2`, `1e3`, `1_000`.
pub fn parse_number(text: &str) -> Option<(f32, bool)> {
    let t = text.trim();
    let first = t.chars().next()?;
    if !(first.is_ascii_digit() || first == '-' || first == '+' || first == '.') {
        return None;
    }
    let clean: String = t.chars().filter(|c| *c != '_').collect();
    let v: f64 = clean.parse().ok()?;
    let integer = !clean.contains(['.', 'e', 'E']);
    v.is_finite().then_some((v as f32, integer))
}

/// The contents of a RON string literal.
pub fn unquote(text: &str) -> Option<String> {
    let t = text.trim();
    (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        .then(|| ron::from_str::<String>(t).ok())
        .flatten()
}

/// A float as RON text that stays a float.
pub fn float_text(v: f32) -> String {
    let t = format!("{v}");
    if t.contains(['.', 'e', 'E']) || !v.is_finite() {
        t
    } else {
        format!("{t}.0")
    }
}

/// A string as a RON literal.
pub fn quote(s: &str) -> String {
    ron::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

// ---- edits from the fields --------------------------------------------------------------------

fn apply(studio: &mut Studio, f: &DocField, value: String, gesture_final: Option<bool>) {
    let Some(s) = &mut studio.session else { return };
    let Some(doc) = s.docs_mut().get_mut(&f.rel) else {
        return;
    };
    let r = match (f.kind, gesture_final) {
        (FieldKind::Whole, _) => doc.type_text(&value),
        (_, Some(is_final)) => doc.set_gesture(&f.path, &value, is_final),
        (_, None) => doc.set(&f.path, &value),
    };
    match r {
        // The field already shows what was typed: only the bar (the dirty dot, the undo label)
        // is built again, not the tree.
        Ok(()) => studio.revs.bar += 1,
        Err(e) => warn!("edit refused: {e}"),
    }
}

/// A number field changed (a scrub, a typed value).
pub fn on_number(ev: On<ValueChange<f32>>, fields: Query<&DocField>, mut studio: ResMut<Studio>) {
    let Ok(f) = fields.get(ev.source) else { return };
    let FieldKind::Number { integer } = f.kind else {
        return;
    };
    let text = if integer {
        format!("{}", ev.value.round() as i64)
    } else {
        float_text(ev.value)
    };
    apply(&mut studio, f, text, Some(ev.is_final));
}

/// A switch changed.
pub fn on_toggle(ev: On<ValueChange<bool>>, fields: Query<&DocField>, mut studio: ResMut<Studio>) {
    let Ok(f) = fields.get(ev.source) else { return };
    if f.kind == FieldKind::Bool {
        apply(&mut studio, f, ev.value.to_string(), None);
    }
}

/// A text field changed (a string value, or the text of a plain-text document).
pub fn on_text(ev: On<NotesChanged>, fields: Query<&DocField>, mut studio: ResMut<Studio>) {
    let Ok(f) = fields.get(ev.entity) else { return };
    match f.kind {
        FieldKind::Str => apply(&mut studio, f, quote(&ev.text), Some(false)),
        FieldKind::Whole => apply(&mut studio, f, ev.text.clone(), Some(false)),
        _ => {}
    }
}

// ---- prompts ----------------------------------------------------------------------------------

/// Builds the question on screen (a dimmed scrim and a card), if there is one.
pub fn build_prompt(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let Some(p) = studio.prompts.front() else {
        return;
    };
    let (title, text, buttons): (String, String, Vec<(&str, Answer, ButtonKind)>) = match p {
        Prompt::CloseDocument(rel) => (
            format!("Save changes to {}?", rel.rsplit('/').next().unwrap_or(rel)),
            "Your changes are lost if you do not save them.".into(),
            vec![
                ("Save", Answer::Save, ButtonKind::Primary),
                ("Don't save", Answer::Discard, ButtonKind::Secondary),
                ("Cancel", Answer::Cancel, ButtonKind::Ghost),
            ],
        ),
        Prompt::CloseProject | Prompt::Quit => {
            let n = studio.session().map_or(0, |s| s.docs().dirty().len());
            (
                format!(
                    "{n} document{} with unsaved changes",
                    if n == 1 { "" } else { "s" }
                ),
                "Save them before closing, or lose the changes.".into(),
                vec![
                    ("Save all", Answer::Save, ButtonKind::Primary),
                    ("Don't save", Answer::Discard, ButtonKind::Secondary),
                    ("Cancel", Answer::Cancel, ButtonKind::Ghost),
                ],
            )
        }
        Prompt::Name | Prompt::DeleteAssets | Prompt::SaveFirst => {
            (String::new(), String::new(), Vec::new())
        }
        Prompt::Recover => {
            let n = studio.hist.recover.len();
            (
                "Restore unsaved changes?".to_string(),
                format!(
                    "Studio stopped before {n} document{} {} saved. Their autosaves are below, with what they change.",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "was" } else { "were" },
                ),
                vec![
                    ("Restore all", Answer::Save, ButtonKind::Primary),
                    ("Discard all", Answer::Discard, ButtonKind::Secondary),
                    ("Decide later", Answer::Later, ButtonKind::Ghost),
                ],
            )
        }
        Prompt::KeepLive => {
            let n = studio.live_total();
            (
                format!("Keep {n} live edit{}?", if n == 1 { "" } else { "s" }),
                "The game changed these while it ran. Tick the ones to keep: they are written into \
                 the scene that is open as one undo step. The rest are lost when the game stops \
                 (a UI document goes back to what it was)."
                    .into(),
                vec![
                    ("Keep selected", Answer::Save, ButtonKind::Primary),
                    ("Discard all", Answer::Discard, ButtonKind::Secondary),
                    ("Cancel", Answer::Cancel, ButtonKind::Ghost),
                ],
            )
        }
        Prompt::External(rel) => {
            let diff = studio
                .session()
                .and_then(|s| s.docs().get(rel))
                .and_then(Document::external_diff)
                .map(|(mine, theirs)| {
                    format!(
                        " Yours differs in {mine} line{}, theirs in {theirs}.",
                        if mine == 1 { "" } else { "s" }
                    )
                })
                .unwrap_or_default();
            (
                format!("{} changed on disk", rel.rsplit('/').next().unwrap_or(rel)),
                format!(
                    "You have unsaved edits and the file was changed by another program.{diff} Nothing is overwritten until you choose."
                ),
                vec![
                    ("Keep mine", Answer::KeepMine, ButtonKind::Primary),
                    ("Take theirs", Answer::TakeTheirs, ButtonKind::Secondary),
                    ("Decide later", Answer::Later, ButtonKind::Ghost),
                ],
            )
        }
    };
    let scrim = c
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
            GlobalZIndex(layer::DIALOG),
            ui::tid("studio.prompt"),
            ChildOf(parent),
        ))
        .id();
    let card = c
        .spawn((
            Node {
                width: Val::Px(440.0),
                max_width: Val::Percent(90.0),
                padding: UiRect::all(Val::Px(18.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(10.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_FLOAT)),
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            ChildOf(scrim),
        ))
        .id();
    if matches!(p, Prompt::Name | Prompt::DeleteAssets | Prompt::SaveFirst) {
        crate::assets_ui::build_prompt(c, theme, card, studio, p);
        return;
    }
    c.spawn((
        Text::new(title),
        theme.text(TextRole::Title),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        ChildOf(card),
    ));
    c.spawn((
        Text::new(text),
        theme.text(TextRole::Body),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        ChildOf(card),
    ));
    if matches!(p, Prompt::Recover) {
        crate::history_ui::recover_body(c, theme, card, studio);
    }
    if matches!(p, Prompt::KeepLive)
        && let Some(sess) = studio.session()
    {
        // one ticked row per change: the entity, the field, start to now (the ones that cannot be
        // kept, spawned by code or not in the open scene, say so); then the documents the live
        // preview saved. A click ticks or unticks the row.
        let list = ui::vbox(c, card, 2.0);
        let skip = &studio.play_view.keep_skip;
        let mark = |i: usize| {
            if skip.contains(&i) {
                "\u{2610}"
            } else {
                "\u{2611}"
            }
        };
        let edits = sess.play().live_changes();
        let mut rows: Vec<(String, bool)> = edits
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let keep = studio.keepable(e);
                (
                    format!(
                        "{} {} \u{b7} {}{}  {} \u{2192} {}{}",
                        mark(i),
                        e.entity_name.clone().unwrap_or_else(|| "Entity".into()),
                        e.component,
                        e.field,
                        e.start,
                        e.current,
                        if keep { "" } else { "   cannot be kept" }
                    ),
                    keep,
                )
            })
            .collect();
        for (j, (rel, start)) in studio.live_docs().iter().enumerate() {
            let now = sess.docs().get(rel).map(|d| d.text()).unwrap_or_default();
            rows.push((
                format!(
                    "{} {rel} \u{b7} saved while playing  {}",
                    mark(edits.len() + j),
                    prism_studio_core::diff::diff(start, now).summary()
                ),
                true,
            ));
        }
        for (i, (text, keep)) in rows.into_iter().take(14).enumerate() {
            let row = ui::clickable_row(
                c,
                theme,
                list,
                Node {
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    ..default()
                },
                StudioCommand::Live(crate::play_ui::LiveCmd::ToggleKeep(i)),
            );
            c.entity(row)
                .insert(ui::tid(format!("studio.prompt.edit.{i}")));
            ui::label(
                c,
                theme,
                row,
                TextRole::MonoSmall,
                if keep {
                    token::TEXT_PRIMARY
                } else {
                    token::TEXT_TERTIARY
                },
                text,
            );
        }
    }
    let row = ui::hbox(c, card, 8.0);
    c.entity(row).insert(Node {
        margin: UiRect::top(Val::Px(6.0)),
        column_gap: Val::Px(8.0),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::FlexEnd,
        ..default()
    });
    for (i, (label, answer, kind)) in buttons.into_iter().enumerate() {
        ui::button(
            c,
            theme,
            row,
            format!("studio.prompt.{i}"),
            label,
            None,
            None,
            kind,
            StudioCommand::Answer(answer),
            true,
        );
    }
}
