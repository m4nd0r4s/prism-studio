//! The hub: what the Studio shows while no project is open (proposal §3.1).
//!
//! Recent projects (kept per user, outside any project), *Open…* and *New…*. A recent project
//! whose folder is gone stays in the list, dimmed, until the user tries it (it is then forgotten).

use std::path::Path;

use bevy::prelude::*;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use prism_studio_core::{config, onboarding, samples, templates};

use crate::commands::{StudioCommand, kbd};
use crate::model::Studio;
use crate::ui;
use crate::welcome::{Pictures, WelcomeCmd};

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

/// Builds the hub into `parent`: the Welcome screen (S17).
pub fn build(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    studio: &Studio,
    pictures: &Pictures,
) {
    let now = config::now();
    let body = ui::scroll_area(c, parent);
    c.entity(body).insert(ui::tid("studio.hub.page"));
    let page = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            ChildOf(body),
        ))
        .id();
    let card = c
        .spawn((
            Node {
                width: Val::Px(880.0),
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
        "A Bevy project is a Cargo package with a Prism.toml. Open one, start from a template, or look at a sample.",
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
    // The first run: the tour.
    if studio.welcome.first_run() {
        let banner = c
            .spawn((
                Node {
                    padding: UiRect::all(Val::Px(12.0)),
                    column_gap: Val::Px(12.0),
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                ui::tid("studio.hub.first_run"),
                ChildOf(card),
            ))
            .id();
        ui::label(
            c,
            theme,
            banner,
            TextRole::Body,
            token::TEXT_PRIMARY,
            "First time here? A short tour shows the panels on a small sample.",
        );
        ui::button(
            c,
            theme,
            banner,
            "studio.hub.tour",
            "Take the tour",
            None,
            None,
            ButtonKind::Primary,
            StudioCommand::Welcome(WelcomeCmd::TourStart),
            !studio.busy(),
        );
    }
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
    templates_section(c, theme, card, studio, pictures);
    samples_section(c, theme, card, studio);
    learn_section(c, theme, card, studio);
    ui::label(
        c,
        theme,
        card,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!(
            "{} opens the command palette: every action of the Studio is in it. Help \u{25b8} Take the tour shows the tour again.",
            kbd("K")
        ),
    );
}

fn section(c: &mut Commands, theme: &PrismTheme, card: Entity, title: &str, blurb: &str) {
    ui::label(
        c,
        theme,
        card,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        title,
    );
    c.spawn((
        Text::new(blurb),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        ChildOf(card),
    ));
}

/// The template cards: a picture, a name, what it is, and a button.
fn templates_section(
    c: &mut Commands,
    theme: &PrismTheme,
    card: Entity,
    studio: &Studio,
    pictures: &Pictures,
) {
    section(
        c,
        theme,
        card,
        "New from a template",
        "Each one opens, plays and passes the checks; they are small on purpose.",
    );
    let grid = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(12.0),
                row_gap: Val::Px(12.0),
                ..default()
            },
            ui::tid("studio.hub.templates"),
            ChildOf(card),
        ))
        .id();
    for t in templates::all() {
        let tile = c
            .spawn((
                Node {
                    width: Val::Px(280.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(theme.color(token::SURFACE_RAISED)),
                ui::tid(format!("studio.hub.template_card.{}", t.id)),
                ChildOf(grid),
            ))
            .id();
        if let Some(h) = pictures.0.get(t.id) {
            c.spawn((
                ImageNode::new(h.clone()),
                Node {
                    width: Val::Percent(100.0),
                    aspect_ratio: Some(16.0 / 9.0),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                ui::tid(format!("studio.hub.template_picture.{}", t.id)),
                ChildOf(tile),
            ));
        }
        ui::label(
            c,
            theme,
            tile,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            t.name,
        );
        c.spawn((
            Text::new(t.tagline),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_SECONDARY)),
            Node {
                min_height: Val::Px(34.0),
                ..default()
            },
            ChildOf(tile),
        ));
        ui::button(
            c,
            theme,
            tile,
            format!("studio.hub.template.{}", t.id),
            "Create…",
            Some(Icon::Plus),
            None,
            ButtonKind::Secondary,
            StudioCommand::Welcome(WelcomeCmd::NewFromTemplate {
                id: t.id.to_string(),
                dir: None,
            }),
            !studio.busy(),
        );
    }
}

/// Volley and the templates, to look at or to keep.
fn samples_section(c: &mut Commands, theme: &PrismTheme, card: Entity, studio: &Studio) {
    section(
        c,
        theme,
        card,
        "Samples",
        "Open shows a throwaway copy (nothing you do there is kept); Copy… makes one of your own.",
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
            ui::tid("studio.hub.samples"),
            ChildOf(card),
        ))
        .id();
    for s in samples::all() {
        let row = ui::hbox(c, list, 8.0);
        c.entity(row).insert(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
            ..default()
        });
        let text = ui::vbox(c, row, 1.0);
        c.entity(text).insert(Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            ..default()
        });
        ui::label(
            c,
            theme,
            text,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            s.name.as_str(),
        );
        c.spawn((
            Text::new(s.description.clone()),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            ChildOf(text),
        ));
        ui::button(
            c,
            theme,
            row,
            format!("studio.hub.sample.open.{}", s.id),
            "Open",
            None,
            None,
            ButtonKind::Secondary,
            StudioCommand::Welcome(WelcomeCmd::OpenSample(s.id.clone())),
            !studio.busy(),
        );
        ui::button(
            c,
            theme,
            row,
            format!("studio.hub.sample.copy.{}", s.id),
            "Copy…",
            None,
            None,
            ButtonKind::Ghost,
            StudioCommand::Welcome(WelcomeCmd::CopySample {
                id: s.id.clone(),
                dir: None,
            }),
            !studio.busy(),
        );
    }
}

/// The docs, one click away.
fn learn_section(c: &mut Commands, theme: &PrismTheme, card: Entity, studio: &Studio) {
    section(
        c,
        theme,
        card,
        "Learn",
        "The guides that ship with the Studio.",
    );
    let list = c
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            ui::tid("studio.hub.learn"),
            ChildOf(card),
        ))
        .id();
    for l in onboarding::learn_links() {
        let row = ui::hbox(c, list, 8.0);
        c.entity(row).insert(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        });
        ui::button(
            c,
            theme,
            row,
            format!("studio.hub.learn.{}", l.id),
            l.title,
            None,
            None,
            ButtonKind::Ghost,
            StudioCommand::Welcome(WelcomeCmd::Learn(l.id.to_string())),
            l.path.is_some() || !studio.busy(),
        );
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_TERTIARY,
            l.blurb,
        );
    }
}
