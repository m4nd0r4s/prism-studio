//! What the Studio shows for a hosted document (session S6): the line above the document view, the
//! **Document** page, and the document's undo as the shell's host history.
//!
//! * [`header`] is the strip at the top of the document area: which panel edits this file, whether
//!   its asset has loaded in the Edit World (and why not), and a button that shows the panel. A
//!   `.mat.ron` that names a Rust type says why no panel hosts it.
//! * The **Document** page (`Studio ▸ Document`, `Ctrl+Shift+D`) is the page of the document that
//!   is active: its name, kind, state, the counters of the bridge, Save, Undo, Redo, and the shell's
//!   **History** tab for its steps. It declares the history `studio.doc` (like Hierarchy), so
//!   `Cmd+Z` and `Cmd+Shift+Z` on these pages are the shell's host scope and take the document's
//!   steps, whether they were made in Prism's panel, the generic view or the text.

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use bevy_prism::inspector_core::{HistoryView, HostHistory};
use prism_studio_core::document::Document;

use crate::commands::StudioCommand;
use crate::hosted::{self, HostKind, HostedInfo};
use crate::model::Studio;
use crate::ui;

/// The strip above a hosted document's view (the check counts them).
#[derive(Component, Clone, Copy, Debug)]
pub struct HostedHeader;

/// The id of the document history the Studio's pages name (`Page::history`).
pub const HISTORY: &str = "studio.doc";

/// The strip above a document's view when a panel hosts it, or the note for a material that no
/// panel can host.
pub fn header(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    doc: &Document,
) {
    let kind = hosted::host_kind(doc);
    let note = hosted::why_not_hosted(doc);
    if kind.is_none() && note.is_none() {
        return;
    }
    let row = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            HostedHeader,
            ui::tid("studio.doc.hosted"),
            ChildOf(parent),
        ))
        .id();
    let grow = || Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    };
    let Some(kind) = kind else {
        ui::icon(c, theme, row, Icon::Info, 14.0, token::TEXT_SECONDARY);
        c.spawn((
            Text::new(note.unwrap_or_default()),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            grow(),
            ChildOf(row),
        ));
        return;
    };
    let info = studio.hosted.get(doc.rel());
    let (glyph, color, text) = state_line(kind, info);
    ui::icon(c, theme, row, glyph, 14.0, color);
    c.spawn((
        Text::new(text),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        grow(),
        ui::tid("studio.doc.hosted.text"),
        ChildOf(row),
    ));
    ui::button(
        c,
        theme,
        row,
        "studio.doc.hosted.show",
        &format!("Show in {}", kind.panel_name()),
        Some(Icon::Eye),
        None,
        ButtonKind::Secondary,
        StudioCommand::ShowHostedPanel,
        true,
    );
}

/// The icon, colour and sentence for the state of a hosted document.
pub fn state_line(
    kind: HostKind,
    info: Option<&HostedInfo>,
) -> (Icon, bevy::feathers::theme::ThemeToken, String) {
    let panel = kind.panel_name();
    match info {
        Some(i) if i.error.is_some() => (
            Icon::Error,
            token::STATUS_ERROR,
            format!(
                "Edited in the {panel} panel, but the asset did not load: {}",
                i.error.clone().unwrap_or_default()
            ),
        ),
        Some(i) if i.loaded => (
            Icon::Check,
            token::STATUS_SUCCESS,
            format!(
                "Edited in the {panel} panel. Its changes are this document's: Cmd+S saves the file, Cmd+Z takes a step back."
            ),
        ),
        _ => (
            Icon::Info,
            token::TEXT_SECONDARY,
            format!("Loading in the Edit World for the {panel} panel…"),
        ),
    }
}

/// The marker of the texts the Document page keeps up to date.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageText {
    /// The file's name.
    Name,
    /// Its path and kind.
    Detail,
    /// Saved, unsaved, and the steps.
    State,
    /// What the bridge did.
    Bridge,
}

/// The Document page's body.
pub fn build_page(world: &mut World, body: Entity) {
    let open = world
        .resource::<Studio>()
        .session()
        .is_some_and(|s| s.docs().active_doc().is_some());
    ui::build(world, |c, theme| {
        if !open {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.document.empty",
                Icon::File,
                "No document open",
                "Open a file from the Assets page: its panel, its steps and its state show here.",
                None,
            );
            return;
        }
        let col = ui::vbox(c, body, 10.0);
        c.entity(col).insert(Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(14.0)),
            row_gap: Val::Px(8.0),
            ..default()
        });
        for (which, role, color, id) in [
            (
                PageText::Name,
                TextRole::Title,
                token::TEXT_PRIMARY,
                "studio.document.name",
            ),
            (
                PageText::Detail,
                TextRole::Small,
                token::TEXT_SECONDARY,
                "studio.document.detail",
            ),
            (
                PageText::State,
                TextRole::Body,
                token::TEXT_PRIMARY,
                "studio.document.state",
            ),
            (
                PageText::Bridge,
                TextRole::Small,
                token::TEXT_SECONDARY,
                "studio.document.bridge",
            ),
        ] {
            c.spawn((
                Text::new(""),
                theme.text(role),
                TextColor(theme.color(color)),
                which,
                ui::tid(id),
                ChildOf(col),
            ));
        }
        let bar = ui::hbox(c, col, 6.0);
        let save = crate::commands::kbd("S");
        let undo = crate::commands::kbd("Z");
        let buttons = [
            (
                "studio.document.save",
                "Save",
                Icon::Save,
                Some(save.as_str()),
                ButtonKind::Primary,
                StudioCommand::Save,
            ),
            (
                "studio.document.undo",
                "Undo",
                Icon::Undo,
                Some(undo.as_str()),
                ButtonKind::Secondary,
                StudioCommand::Undo,
            ),
            (
                "studio.document.redo",
                "Redo",
                Icon::Redo,
                None,
                ButtonKind::Secondary,
                StudioCommand::Redo,
            ),
            (
                "studio.document.show",
                "Show in panel",
                Icon::Eye,
                None,
                ButtonKind::Secondary,
                StudioCommand::ShowHostedPanel,
            ),
        ];
        for (id, label, icon, kbd, kind, cmd) in buttons {
            ui::button(c, theme, bar, id, label, Some(icon), kbd, kind, cmd, true);
        }
    });
    fill(world);
}

/// Writes the Document page's texts (when the page exists).
pub fn fill(world: &mut World) {
    let lines = page_lines(world.resource::<Studio>());
    let mut q = world.query::<(&PageText, &mut Text)>();
    for (which, mut text) in q.iter_mut(world) {
        let s = match which {
            PageText::Name => lines.name.as_str(),
            PageText::Detail => lines.detail.as_str(),
            PageText::State => lines.state.as_str(),
            PageText::Bridge => lines.bridge.as_str(),
        };
        if text.0 != s {
            text.0 = s.to_string();
        }
    }
}

#[derive(Default, Debug, PartialEq)]
struct Lines {
    name: String,
    detail: String,
    state: String,
    bridge: String,
}

fn page_lines(studio: &Studio) -> Lines {
    let Some(doc) = studio.session().and_then(|s| s.docs().active_doc()) else {
        return Lines::default();
    };
    let kind = hosted::host_kind(doc);
    let h = doc.history();
    let state = if doc.is_orphaned() {
        "Deleted on disk; Save writes it again".to_string()
    } else if doc.is_dirty() {
        "Unsaved changes".to_string()
    } else {
        "Saved".to_string()
    };
    let steps = match (h.applied, h.labels.len()) {
        (0, 0) => "no steps".to_string(),
        (a, n) if a == n => format!("{n} step{}", if n == 1 { "" } else { "s" }),
        (a, n) => format!("{a} of {n} steps applied"),
    };
    let info = studio.hosted.get(doc.rel());
    Lines {
        name: doc.title(),
        detail: format!(
            "{} · {}",
            doc.rel(),
            doc.kind().map_or("text".to_string(), |k| k.to_string())
        ),
        state: format!("{state} · {steps}"),
        bridge: match (kind, info) {
            (Some(k), Some(i)) => format!(
                "{} panel · {} · {} change{} from the panel, {} from the document",
                k.panel_name(),
                if i.loaded { "loaded" } else { "not loaded" },
                i.commits,
                if i.commits == 1 { "" } else { "s" },
                i.reloads
            ),
            (Some(k), None) => format!("{} panel · loading", k.panel_name()),
            (None, _) => {
                "No Prism panel hosts this file; its values and its text are the views.".to_string()
            }
        },
    }
}

/// Keeps the Document page current while it exists.
pub fn refresh_page(world: &mut World) {
    if !world.resource_ref::<Studio>().is_changed() {
        return;
    }
    fill(world);
}

/// The active document's steps as the shell's host history.
pub struct DocHistory;

impl HostHistory for DocHistory {
    fn title(&self, w: &World) -> String {
        w.resource::<Studio>()
            .session()
            .and_then(|s| s.docs().active_doc())
            .map_or_else(|| "document".to_string(), |d| d.name().to_string())
    }

    fn view(&self, w: &World) -> HistoryView {
        let h = w
            .resource::<Studio>()
            .session()
            .and_then(|s| s.docs().active_doc())
            .map(|d| d.history())
            .unwrap_or_default();
        HistoryView {
            labels: h.labels,
            applied: h.applied,
        }
    }

    fn undo(&self, w: &mut World) {
        step(w, true);
    }

    fn redo(&self, w: &mut World) {
        step(w, false);
    }
}

/// One step of the active document, now (the shell's `jump_to` asks the history until it agrees,
/// so it cannot be a message that is applied next frame).
fn step(w: &mut World, undo: bool) {
    let mut studio = w.resource_mut::<Studio>();
    let st = studio.bypass_change_detection();
    let did = match st.session.as_mut() {
        Some(s) if undo => s.docs_mut().undo_active(),
        Some(s) => s.docs_mut().redo_active(),
        None => false,
    };
    if did {
        st.revs.bar += 1;
        st.revs.doc += 1;
        studio.set_changed();
    }
}
