//! The Studio's pages in the shell: Assets, Hierarchy and Console are placeholders (filled in S3,
//! S4 and S7), Build is real.
//!
//! They are registered through the shell's page registry (`App::register_group` and
//! `App::register_page`), the same calls Prism's own pages use, so they get a tab, a sub-tab, a
//! `Ctrl+Shift+letter` key and a palette entry for free. A page's body function is called once,
//! when the page is shown; while it stays open it is built again whenever
//! [`Revs::pages`](crate::model::Revs) moves (a build event, a file that appeared).

use bevy::prelude::*;
use bevy_prism::inspector::Panel;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::strip::Badge;
use bevy_prism::inspector::shell::{
    Group, GroupSpec, HostPageBody, Page, PageStatus, RegisterPage,
};
use bevy_prism::inspector::theme::{Pillar, TextRole, token};
use bevy_prism::inspector::widgets::kit::{ButtonKind, spawn_empty_state};
use prism_studio_core::build::{Level, Outcome};

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// The Studio's group.
pub const GROUP: Group = Group::new("studio");
/// The asset browser (S3).
pub const ASSETS: Panel = Panel::new("studio.assets");
/// The hierarchy (S4).
pub const HIERARCHY: Panel = Panel::new("studio.hierarchy");
/// The Cargo build.
pub const BUILD: Panel = Panel::new("studio.build");
/// The console (S7).
pub const CONSOLE: Panel = Panel::new("studio.console");

/// Every page of the Studio, in tab order.
pub const ALL: [Panel; 4] = [ASSETS, HIERARCHY, BUILD, CONSOLE];

/// Whether a panel is one of the Studio's.
pub fn is_studio_page(p: Panel) -> bool {
    ALL.contains(&p)
}

/// The revision a page body was built at.
#[derive(Component, Clone, Copy, Debug)]
struct BuiltAt(u64);

/// Registers the group and the four pages.
pub fn register(app: &mut App) {
    app.register_group(GroupSpec::new("studio", "Studio", Icon::Cube).pillar(Pillar::Tools))
        .register_page(
            Page::new("studio.assets", "Assets", GROUP)
                .icon(Icon::Folder)
                .shortcut("Ctrl+Shift+A")
                .keywords("files,browser,project")
                .body(|w, b| body(w, b, ASSETS)),
        )
        .register_page(
            Page::new("studio.hierarchy", "Hierarchy", GROUP)
                .icon(Icon::Tree)
                .shortcut("Ctrl+Shift+H")
                .keywords("scene,entities,tree")
                .body(|w, b| body(w, b, HIERARCHY)),
        )
        .register_page(
            Page::new("studio.build", "Build", GROUP)
                .icon(Icon::Bolt)
                .shortcut("Ctrl+Shift+B")
                .keywords("cargo,compile,errors,diagnostics")
                .body(|w, b| body(w, b, BUILD)),
        )
        .register_page(
            Page::new("studio.console", "Console", GROUP)
                .icon(Icon::Terminal)
                .shortcut("Ctrl+Shift+C")
                .keywords("log,output")
                .body(|w, b| body(w, b, CONSOLE)),
        );
}

/// Builds the page `p` into `body`.
fn body(world: &mut World, body: Entity, p: Panel) {
    let rev = world.resource::<Studio>().revs.pages;
    world.entity_mut(body).insert(BuiltAt(rev));
    match p {
        ASSETS => assets(world, body),
        HIERARCHY => placeholder(
            world,
            body,
            Icon::Tree,
            "Hierarchy",
            "The scene tree arrives with the scene model (S4).",
        ),
        BUILD => build_page(world, body),
        _ => placeholder(
            world,
            body,
            Icon::Terminal,
            "Console",
            "Logs and the game's output arrive with Play and link (S7).",
        ),
    }
}

/// Builds the open Studio pages again when their revision moved.
pub fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().revs.pages;
    let stale: Vec<(Entity, Panel)> = world
        .query::<(Entity, &HostPageBody, &BuiltAt)>()
        .iter(world)
        .filter(|(_, p, built)| is_studio_page(p.0) && built.0 != rev)
        .map(|(e, p, _)| (e, p.0))
        .collect();
    for (e, p) in stale {
        let kids: Vec<Entity> = world
            .get::<Children>(e)
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        for k in kids {
            world.entity_mut(k).despawn();
        }
        body(world, e, p);
    }
}

/// The group's badge and the Build page's breadcrumb.
pub fn status(studio: Res<Studio>, mut status: ResMut<PageStatus>) {
    let Some(s) = studio.session() else {
        status.clear_badge(GROUP);
        status.clear_selection(BUILD);
        return;
    };
    let b = s.build_state();
    let errors = b.errors();
    status.set_badge(
        GROUP,
        if errors > 0 {
            Badge::Count(errors as u32, true)
        } else if b.running {
            Badge::Dot(token::ACCENT_TOOLS)
        } else {
            Badge::None
        },
    );
    if s.has_built() {
        status.set_selection(BUILD, build_summary(s));
    } else {
        status.clear_selection(BUILD);
    }
}

/// One line about the build: `building…`, `ok in 3.2 s`, `2 errors`, `cancelled`.
pub fn build_summary(s: &prism_studio_core::session::Session) -> String {
    let b = s.build_state();
    if b.running {
        return match &b.progress.current {
            Some(c) => format!("building {c}…"),
            None => "building…".into(),
        };
    }
    let Some(f) = &b.finished else {
        return "not built".into();
    };
    match f.outcome {
        Outcome::Success if b.warnings() > 0 => {
            format!(
                "ok, {} warnings, {:.1} s",
                b.warnings(),
                f.duration.as_secs_f32()
            )
        }
        Outcome::Success => format!("ok in {:.1} s", f.duration.as_secs_f32()),
        Outcome::Cancelled => "cancelled".into(),
        Outcome::Failed => match b.errors() {
            0 => "failed".into(),
            1 => "1 error".into(),
            n => format!("{n} errors"),
        },
    }
}

fn placeholder(world: &mut World, body: Entity, glyph: Icon, title: &str, sentence: &str) {
    ui::build(world, |c, theme| {
        spawn_empty_state(
            c,
            theme,
            body,
            format!("studio.{}", title.to_lowercase()),
            glyph,
            title,
            sentence,
            None,
        );
    });
}

// ---- Assets: a stopgap list of the project's files, until the browser of S3 ---------------------

fn assets(world: &mut World, body: Entity) {
    let files: Vec<String> = world
        .resource::<Studio>()
        .session()
        .map(|s| s.files().as_ref().clone())
        .unwrap_or_default();
    if files.is_empty() {
        placeholder(
            world,
            body,
            Icon::Folder,
            "Assets",
            "Open a project to see its files. The asset browser arrives in S3.",
        );
        return;
    }
    ui::build(world, |c, theme| {
        let head = ui::hbox(c, body, 6.0);
        c.entity(head).insert(Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            ..default()
        });
        ui::label(
            c,
            theme,
            head,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            "Project files",
        );
        ui::label(
            c,
            theme,
            head,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("{} · the asset browser replaces this in S3", files.len()),
        );
        let scroll = ui::scroll_area(c, body);
        for rel in files.iter().take(500) {
            let row = ui::clickable_row(
                c,
                theme,
                scroll,
                Node {
                    height: Val::Px(theme.metrics().row),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(0.0)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                StudioCommand::OpenDocument {
                    rel: rel.clone(),
                    line: None,
                },
            );
            ui::icon(c, theme, row, file_icon(rel), 14.0, token::TEXT_SECONDARY);
            ui::label(
                c,
                theme,
                row,
                TextRole::Small,
                token::TEXT_PRIMARY,
                rel.as_str(),
            );
        }
        if files.len() > 500 {
            ui::label(
                c,
                theme,
                scroll,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("… and {} more", files.len() - 500),
            );
        }
    });
}

/// The icon of a file in a list.
pub fn file_icon(rel: &str) -> Icon {
    match rel.rsplit('.').next().unwrap_or("") {
        "ron" => Icon::Sliders,
        "rs" | "gobo" => Icon::Code,
        "wesl" | "wgsl" | "pgraph" => Icon::Nodes,
        "toml" => Icon::Settings,
        _ => Icon::File,
    }
}

// ---- Build --------------------------------------------------------------------------------------

/// What the Build page draws, copied out of the session so the world is free to spawn.
struct BuildView {
    open: bool,
    running: bool,
    has_built: bool,
    stale: bool,
    command_line: String,
    progress: String,
    outcome: Option<Outcome>,
    errors: usize,
    warnings: usize,
    seconds: Option<f32>,
    diagnostics: Vec<Diag>,
    output: Vec<String>,
}

struct Diag {
    level: Level,
    message: String,
    code: Option<String>,
    place: Option<String>,
    file: Option<String>,
    line: Option<usize>,
}

fn build_view(studio: &Studio) -> BuildView {
    let Some(s) = studio.session() else {
        return BuildView {
            open: false,
            running: false,
            has_built: false,
            stale: false,
            command_line: String::new(),
            progress: String::new(),
            outcome: None,
            errors: 0,
            warnings: 0,
            seconds: None,
            diagnostics: vec![],
            output: vec![],
        };
    };
    let b = s.build_state();
    let root = s.root().to_path_buf();
    let diagnostics = b
        .diagnostics
        .iter()
        .filter(|d| {
            !d.is_summary() && matches!(d.level, Level::Error | Level::Ice | Level::Warning)
        })
        .map(|d| {
            let span = d.primary_span();
            // Cargo reports workspace-relative paths; a file outside the project cannot be opened.
            let file = span
                .map(|sp| sp.file.clone())
                .filter(|f| !f.starts_with('/') && root.join(f).is_file());
            Diag {
                level: d.level,
                message: d.message.clone(),
                code: d.code.clone(),
                place: span.map(|sp| format!("{}:{}:{}", sp.file, sp.line_start, sp.column_start)),
                file,
                line: span.map(|sp| sp.line_start),
            }
        })
        .collect();
    let output = b
        .output
        .iter()
        .rev()
        .filter(|(_, l)| !l.trim().is_empty())
        .take(6)
        .map(|(_, l)| l.clone())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    BuildView {
        open: true,
        running: b.running,
        has_built: s.has_built(),
        stale: s.build_is_stale(),
        command_line: b.command_line.join(" "),
        progress: format!(
            "{} unit{} finished{}",
            b.progress.completed,
            if b.progress.completed == 1 { "" } else { "s" },
            b.progress
                .current
                .as_ref()
                .map(|c| format!(" · {c}"))
                .unwrap_or_default()
        ),
        outcome: b.finished.as_ref().map(|f| f.outcome),
        errors: b.errors(),
        warnings: b.warnings(),
        seconds: b.finished.as_ref().map(|f| f.duration.as_secs_f32()),
        diagnostics,
        output,
    }
}

fn build_page(world: &mut World, body: Entity) {
    let v = build_view(world.resource::<Studio>());
    ui::build(world, |c, theme| {
        if !v.open {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.build.empty",
                Icon::Bolt,
                "No project",
                "Open a project to build it with Cargo.",
                None,
            );
            return;
        }
        // The bar: run, check, cancel.
        let bar = ui::hbox(c, body, 6.0);
        c.entity(bar).insert(Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            flex_shrink: 0.0,
            ..default()
        });
        ui::button(
            c,
            theme,
            bar,
            "studio.build.run",
            "Build",
            Some(Icon::Play),
            Some(&crate::commands::kbd("B")),
            ButtonKind::Primary,
            StudioCommand::Build,
            !v.running,
        );
        ui::button(
            c,
            theme,
            bar,
            "studio.build.check",
            "Check",
            Some(Icon::Check),
            None,
            ButtonKind::Secondary,
            StudioCommand::Check,
            !v.running,
        );
        ui::button(
            c,
            theme,
            bar,
            "studio.build.cancel",
            "Cancel",
            Some(Icon::Close),
            None,
            ButtonKind::Secondary,
            StudioCommand::CancelBuild,
            v.running,
        );
        // The state.
        let state = ui::vbox(c, body, 2.0);
        c.entity(state).insert(Node {
            padding: UiRect::axes(Val::Px(12.0), Val::Px(2.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            flex_shrink: 0.0,
            ..default()
        });
        let (glyph, color, line) = match (v.running, v.outcome) {
            (true, _) => (
                Icon::Busy,
                token::ACCENT_TOOLS,
                format!("Building… {}", v.progress),
            ),
            (_, Some(Outcome::Success)) => (
                Icon::Success,
                token::STATUS_SUCCESS,
                format!(
                    "Build succeeded in {:.1} s{}",
                    v.seconds.unwrap_or(0.0),
                    if v.warnings > 0 {
                        format!(
                            ", {} warning{}",
                            v.warnings,
                            if v.warnings == 1 { "" } else { "s" }
                        )
                    } else {
                        String::new()
                    }
                ),
            ),
            (_, Some(Outcome::Failed)) => (
                Icon::Error,
                token::STATUS_ERROR,
                format!(
                    "Build failed: {} error{}, {} warning{}",
                    v.errors,
                    if v.errors == 1 { "" } else { "s" },
                    v.warnings,
                    if v.warnings == 1 { "" } else { "s" }
                ),
            ),
            (_, Some(Outcome::Cancelled)) => (
                Icon::Warning,
                token::STATUS_WARNING,
                "Build cancelled".to_string(),
            ),
            (_, None) => (
                Icon::Info,
                token::TEXT_TERTIARY,
                "Not built yet in this session".to_string(),
            ),
        };
        let head = ui::hbox(c, state, 8.0);
        ui::icon(c, theme, head, glyph, 16.0, color);
        ui::label(
            c,
            theme,
            head,
            TextRole::BodyStrong,
            token::TEXT_PRIMARY,
            line,
        );
        if v.stale && v.has_built && !v.running {
            ui::label(
                c,
                theme,
                state,
                TextRole::Caption,
                token::STATUS_WARNING,
                "Rust source changed since this build.",
            );
        }
        if !v.command_line.is_empty() {
            ui::label(
                c,
                theme,
                state,
                TextRole::MonoSmall,
                token::TEXT_TERTIARY,
                v.command_line.clone(),
            );
        }
        // Diagnostics, with file:line.
        let scroll = ui::scroll_area(c, body);
        if v.diagnostics.is_empty() {
            if v.has_built && !v.running {
                if v.outcome == Some(Outcome::Failed) {
                    ui::label(
                        c,
                        theme,
                        scroll,
                        TextRole::Small,
                        token::TEXT_SECONDARY,
                        "Cargo failed without a diagnostic. Its last output:",
                    );
                    for l in &v.output {
                        ui::label(
                            c,
                            theme,
                            scroll,
                            TextRole::MonoSmall,
                            token::TEXT_SECONDARY,
                            l.clone(),
                        );
                    }
                } else {
                    ui::label(
                        c,
                        theme,
                        scroll,
                        TextRole::Small,
                        token::TEXT_TERTIARY,
                        "No errors or warnings.",
                    );
                }
            }
            return;
        }
        for (i, d) in v.diagnostics.iter().take(200).enumerate() {
            let (g, col) = match d.level {
                Level::Warning => (Icon::Warning, token::STATUS_WARNING),
                _ => (Icon::Error, token::STATUS_ERROR),
            };
            let node = Node {
                min_height: Val::Px(theme.metrics().row + 10.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                align_items: AlignItems::FlexStart,
                column_gap: Val::Px(8.0),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                flex_shrink: 0.0,
                ..default()
            };
            let row = match (&d.file, d.line) {
                (Some(file), line) => ui::clickable_row(
                    c,
                    theme,
                    scroll,
                    node,
                    StudioCommand::OpenDocument {
                        rel: file.clone(),
                        line,
                    },
                ),
                _ => c.spawn((node, ChildOf(scroll))).id(),
            };
            c.entity(row)
                .insert(crate::ui::tid(format!("studio.build.diag.{i}")));
            ui::icon(c, theme, row, g, 14.0, col);
            let text = ui::vbox(c, row, 1.0);
            c.entity(text).insert(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(1.0),
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                ..default()
            });
            c.spawn((
                Text::new(d.message.clone()),
                theme.text(TextRole::Small),
                TextColor(theme.color(token::TEXT_PRIMARY)),
                bevy_prism::inspector::widgets::kit::common::inert(),
                ChildOf(text),
            ));
            let meta = ui::hbox(c, text, 8.0);
            if let Some(place) = &d.place {
                ui::label(
                    c,
                    theme,
                    meta,
                    TextRole::MonoSmall,
                    token::ACCENT_TOOLS,
                    place.clone(),
                );
            }
            if let Some(code) = &d.code {
                ui::label(
                    c,
                    theme,
                    meta,
                    TextRole::MonoSmall,
                    token::TEXT_TERTIARY,
                    code.clone(),
                );
            }
        }
        if v.diagnostics.len() > 200 {
            ui::label(
                c,
                theme,
                scroll,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("… and {} more", v.diagnostics.len() - 200),
            );
        }
    });
}
