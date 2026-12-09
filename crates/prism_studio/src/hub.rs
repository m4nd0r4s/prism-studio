//! The hub: what the Studio shows while no project is open (proposal §3.1).
//!
//! Recent projects (kept per user, outside any project), *Open…* and *New…*. A recent project
//! whose folder is gone stays in the list, dimmed, until the user tries it (it is then forgotten).

use std::path::Path;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use prism_studio_core::config;

use crate::commands::{StudioCommand, kbd};
use crate::model::Studio;
use crate::ui;

/// `/Users/me/dev/x` as `~/dev/x`.
pub fn tidy(path: &Path) -> String {
    let s = path.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && s.starts_with(&home) => format!("~{}", &s[home.len()..]),
        _ => s,
    }
}

/// What the hub says while it waits for the file dialog or for a project to open.
pub fn busy_text(studio: &Studio) -> Option<String> {
    if let Some(o) = &studio.opening {
        return Some(if o.new {
            format!("Creating {}…", o.name)
        } else {
            format!("Opening {}…", o.name)
        });
    }
    studio.dialog.as_ref().map(|d| match d.kind {
        crate::dialogs::DialogKind::OpenProject => {
            "Waiting for the file dialog: choose the project's folder…".to_string()
        }
        crate::dialogs::DialogKind::NewProject => {
            "Waiting for the file dialog: choose a name and a place for the new project…"
                .to_string()
        }
    })
}

/// Builds the hub into `parent`.
pub fn build(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let now = config::now();
    let page = c
        .spawn((
            Node {
                flex_grow: 1.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let card = c
        .spawn((
            Node {
                width: Val::Px(560.0),
                max_width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(14.0),
                ..default()
            },
            ChildOf(page),
        ))
        .id();
    // Title.
    let head = ui::vbox(c, card, 4.0);
    ui::label(
        c,
        theme,
        head,
        TextRole::Display,
        token::TEXT_PRIMARY,
        "Prism Studio",
    );
    ui::label(
        c,
        theme,
        head,
        TextRole::Body,
        token::TEXT_SECONDARY,
        "A Bevy project is a Cargo package with a Prism.toml. Open one, or start a new one.",
    );
    // Actions.
    let actions = ui::hbox(c, card, 8.0);
    ui::button(
        c,
        theme,
        actions,
        "studio.hub.open",
        "Open…",
        Some(Icon::Folder),
        Some(&kbd("O")),
        ButtonKind::Primary,
        StudioCommand::OpenProjectDialog,
        !studio.busy(),
    );
    ui::button(
        c,
        theme,
        actions,
        "studio.hub.new",
        "New…",
        Some(Icon::Plus),
        Some(&kbd("Shift+N")),
        ButtonKind::Secondary,
        StudioCommand::NewProjectDialog,
        !studio.busy(),
    );
    // What the hub is waiting for: never a dead-looking window.
    if let Some(text) = busy_text(studio) {
        let row = c
            .spawn((
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                    column_gap: Val::Px(8.0),
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                ui::tid("studio.hub.busy"),
                ChildOf(card),
            ))
            .id();
        ui::icon(c, theme, row, Icon::History, 14.0, token::ACCENT_TOOLS);
        ui::label(c, theme, row, TextRole::Small, token::TEXT_PRIMARY, text);
    }
    // What went wrong with the last open.
    if let Some(n) = &studio.notice {
        let card_err = c
            .spawn((
                Node {
                    padding: UiRect::all(Val::Px(10.0)),
                    column_gap: Val::Px(8.0),
                    align_items: AlignItems::FlexStart,
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::STATUS_ERROR_DIM)),
                ui::tid("studio.hub.notice"),
                ChildOf(card),
            ))
            .id();
        ui::icon(c, theme, card_err, Icon::Error, 14.0, token::STATUS_ERROR);
        c.spawn((
            Text::new(n.text.clone()),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            Node {
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                ..default()
            },
            ChildOf(card_err),
        ));
    }
    // Recent projects.
    ui::label(
        c,
        theme,
        card,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        "Recent projects",
    );
    let list = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                padding: UiRect::all(Val::Px(4.0)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_RAISED)),
            ui::tid("studio.hub.recents"),
            ChildOf(card),
        ))
        .id();
    if studio.recents.is_empty() {
        spawn_empty_state(
            c,
            theme,
            list,
            "studio.hub.empty",
            Icon::History,
            "No recent projects",
            "Projects you open or create show up here, on this computer only.",
            None,
        );
    }
    for (i, r) in studio.recents.entries().iter().enumerate() {
        let exists = r.path.join("Prism.toml").is_file();
        let row = ui::clickable_row(
            c,
            theme,
            list,
            Node {
                height: Val::Px(theme.metrics().row + 14.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            StudioCommand::OpenProject(r.path.clone()),
        );
        c.entity(row)
            .insert(ui::tid(format!("studio.hub.recent.{i}")));
        ui::icon(
            c,
            theme,
            row,
            Icon::Folder,
            16.0,
            if exists {
                token::ACCENT_TOOLS
            } else {
                token::TEXT_TERTIARY
            },
        );
        let text = ui::vbox(c, row, 1.0);
        c.entity(text).insert(Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            overflow: Overflow::clip(),
            ..default()
        });
        ui::label(
            c,
            theme,
            text,
            TextRole::BodyStrong,
            if exists {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_TERTIARY
            },
            r.name.as_str(),
        );
        ui::label(
            c,
            theme,
            text,
            TextRole::MonoSmall,
            token::TEXT_TERTIARY,
            tidy(&r.path),
        );
        ui::label(
            c,
            theme,
            row,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            if exists {
                config::ago(now, r.last_opened)
            } else {
                "not found".into()
            },
        );
    }
    ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!(
            "{} opens the command palette: every action of the Studio is in it.",
            kbd("K")
        ),
    );
}
