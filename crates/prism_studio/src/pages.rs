//! The Studio's pages in the shell: Assets (S3), Hierarchy (S4), Build (S2), Console (S7).
//!
//! They are registered through the shell's page registry (`App::register_group` and
//! `App::register_page`), the same calls Prism's own pages use, so they get a tab, a sub-tab, a
//! `Ctrl+Shift+letter` key and a palette entry for free. A page's body function is called once,
//! when the page is shown; while it stays open it is built again whenever
//! [`Revs::pages`](crate::model::Revs) moves (a build event, a file that appeared).

use bevy::prelude::*;
use bevy_prism::inspector::Panel;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::commands::{Command, RegisterCommand};
use bevy_prism::inspector::shell::strip::Badge;
use bevy_prism::inspector::shell::{
    Group, GroupSpec, HostPageBody, Page, PageStatus, RegisterPage,
};
use bevy_prism::inspector::theme::{Pillar, token};
use prism_studio_core::build::Outcome;

use crate::commands::StudioCommand;
use crate::model::Studio;

/// The Studio's group.
pub const GROUP: Group = Group::new("studio");
/// The asset browser (S3).
pub const ASSETS: Panel = Panel::new("studio.assets");
/// The hierarchy (S4).
pub const HIERARCHY: Panel = Panel::new("studio.hierarchy");
/// The Cargo build.
pub const BUILD: Panel = Panel::new("studio.build");
/// Build and export (S14).
pub const EXPORT: Panel = Panel::new("studio.export");
/// The console (S7).
pub const CONSOLE: Panel = Panel::new("studio.console");
/// The profiler (I8).
pub const PROFILER: Panel = Panel::new("studio.profiler");
/// The sound editor: library, audition, mixer, recorder (S9).
pub const SOUND: Panel = Panel::new("studio.sound");
/// The market of the project: ledger, facts, calculator (Pavio M5 A).
pub const ECONOMY: Panel = Panel::new("studio.economy");
/// The secrets of the project: states, clues and the walk through them (Pavio M6 B).
pub const SECRETS: Panel = Panel::new("studio.secrets");
/// The residents of the project: where each is at an hour, their day, who is together (Pavio V3).
pub const RESIDENTS: Panel = Panel::new("studio.residents");
/// The Trama of the project: what the town believes of the player and how it is told wrong (Pavio V7).
pub const TRAMA: Panel = Panel::new("studio.trama");
/// The debugger (S12).
pub const DEBUGGER: Panel = Panel::new("studio.debugger");
/// The REPL (S12).
pub const REPL: Panel = Panel::new("studio.repl");
/// The test runner (S12).
pub const TESTS: Panel = Panel::new("studio.tests");
/// **Properties** (I2): the right dock's one face. Its content follows the selection: an entity's
/// components, an asset's summary, a script's exports, nothing (a hint).
pub const PROPERTIES: Panel = Panel::new("studio.properties");
/// What the right dock used to be called (Details): the same panel.
pub const DETAILS: Panel = PROPERTIES;

/// The active document: its panel, state and steps (S6). Opened from *Window*, not always there.
pub const DOCUMENT: Panel = Panel::new("studio.document");

/// The History: the project timeline, a file's saved versions, the play change set (S10).
pub const HISTORY: Panel = Panel::new("studio.history");

/// The Problems: errors and warnings of the build, the scripts, the scenes, the assets and the
/// shaders, in one list (UX1c).
pub const PROBLEMS: Panel = Panel::new("studio.problems");

/// The Marketplace: the local registry and the project's packages (K1).
pub const MARKETPLACE: Panel = Panel::new("studio.marketplace");

/// The page the shell's hidden zone shows while no Prism tool is mounted (the shell always has a
/// current page; this one is empty).
pub const VOID: Panel = Panel::new("studio.void");

/// The Studio's pages that are still pages of the shell (only the empty one).
pub const ALL: [Panel; 1] = [VOID];

/// The Studio's panels the dock tree draws: not pages of the shell.
pub const DOCK_PANELS: [Panel; 19] = [
    EXPORT,
    HIERARCHY,
    ASSETS,
    CONSOLE,
    BUILD,
    PROBLEMS,
    PROFILER,
    SOUND,
    ECONOMY,
    SECRETS,
    RESIDENTS,
    TRAMA,
    DEBUGGER,
    REPL,
    TESTS,
    PROPERTIES,
    DOCUMENT,
    HISTORY,
    MARKETPLACE,
];

/// Whether the shell's own `Cmd+Z` takes the document's steps on this page (it names the host
/// history `studio.doc`), so the Studio's key handler leaves it alone.
pub fn has_history(_p: Panel) -> bool {
    false
}

/// A Prism tool a user can open from *Window ▸ Prism* and the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The dock panel id (`prism.Materials`).
    pub id: String,
    /// The page's title (`Materials`).
    pub title: String,
    /// The group it belongs to (`Compute`, `VFX`): the menu groups by it.
    pub group: String,
}

/// Every page Prism registers (its nine, and any a host adds to the registry), in registry order.
/// `registry` is the live one; the menu, built before a world exists, asks for Prism's own.
pub fn prism_tools(registry: &bevy_prism::inspector::shell::PageRegistry) -> Vec<Tool> {
    registry
        .all_pages()
        .filter(|p| !is_studio_page(*p) && *p != Panel::Errors)
        .map(|p| Tool {
            id: format!("{}{}", prism_studio_core::dock::TOOL_PREFIX, p.id()),
            title: registry.title(p).to_string(),
            group: registry.group_title(registry.group_of(p)).to_string(),
        })
        .collect()
}

/// Prism's own tools, from a fresh registry (the same ones the live registry starts with).
pub fn builtin_tools() -> Vec<Tool> {
    prism_tools(&bevy_prism::inspector::shell::PageRegistry::default())
}

/// Whether a panel is one of the Studio's.
pub fn is_studio_page(p: Panel) -> bool {
    ALL.contains(&p) || DOCK_PANELS.contains(&p)
}

/// The revision a page body was built at.
#[derive(Component, Clone, Copy, Debug)]
struct BuiltAt(u64);

/// Registers the group and the pages that stay in the zone, and the palette's entries that show
/// the panels of the dock tree (`panel.studio.assets` is "Studio: Assets", as when it was a page).
pub fn register(app: &mut App) {
    app.register_group(GroupSpec::new("studio", "Studio", Icon::Cube).pillar(Pillar::Tools))
        .register_page(Page::new("studio.void", "Studio", GROUP).icon(Icon::Cube));
    for (panel, title, key, keywords) in [
        (
            PROPERTIES,
            "Properties",
            "Ctrl+Shift+I",
            "inspector,components,entity,details,selection",
        ),
        (
            DOCUMENT,
            "Document",
            "Ctrl+Shift+D",
            "file,history,undo,save,state,material,graph,vfx",
        ),
        (
            HISTORY,
            "History",
            "Ctrl+Shift+Y",
            "undo,redo,timeline,snapshots,recover,restore,versions",
        ),
        (
            MARKETPLACE,
            "Marketplace",
            "Ctrl+Shift+M",
            "packages,install,registry,store,plugins,kits,libraries",
        ),
        (
            EXPORT,
            "Export",
            "",
            "package,app,bundle,release,ship,zip,macos,standalone",
        ),
        (ASSETS, "Assets", "Ctrl+Shift+A", "files,browser,project"),
        (
            HIERARCHY,
            "Hierarchy",
            "Ctrl+Shift+H",
            "scene,entities,tree",
        ),
        (
            BUILD,
            "Build",
            "Ctrl+Shift+B",
            "cargo,compile,errors,diagnostics",
        ),
        (CONSOLE, "Console", "Ctrl+Shift+C", "log,output,play,game"),
        (
            DEBUGGER,
            "Debugger",
            "",
            "breakpoint,step,stack,locals,watch,dap,gobo",
        ),
        (REPL, "REPL", "", "evaluate,gobo,script,eval"),
        (TESTS, "Tests", "", "test,run,gobo,assert"),
    ] {
        let id: &'static str = Box::leak(format!("panel.{}", panel.id()).into_boxed_str());
        let mut cmd = Command::message(
            id,
            format!("Studio: {title}"),
            StudioCommand::Dock(crate::dock::DockCmd::Open(panel.id().to_string())),
        )
        .keywords(keywords);
        if !key.is_empty() {
            cmd = cmd.shortcut(key);
        }
        app.register_command(cmd);
    }
    // every Prism tool opens as a tab: "Open Materials", "Open Nodes", ...
    for tool in builtin_tools() {
        let id: &'static str =
            Box::leak(format!("prism.open.{}", tool.title.to_lowercase()).into_boxed_str());
        app.register_command(
            Command::message(
                id,
                format!("Open {}", tool.title),
                StudioCommand::Dock(crate::dock::DockCmd::Open(tool.id.clone())),
            )
            .keywords(&format!("prism,tool,panel,{}", tool.group.to_lowercase())),
        );
    }
}

/// Builds the Studio panel `p` into `body` (the dock tree calls it the way the shell called the
/// page body, and marks `body` with [`HostPageBody`]).
pub fn build_body(world: &mut World, body: Entity, p: Panel) {
    // a page that follows the project by itself (the Marketplace, History) may have filled the
    // body while it was hidden: without this the page would be there twice
    let kids: Vec<Entity> = world
        .get::<Children>(body)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
    self::body(world, body, p);
}

/// Builds the page `p` into `body`.
fn body(world: &mut World, body: Entity, p: Panel) {
    let rev = world.resource::<Studio>().revs.pages;
    world.entity_mut(body).insert(BuiltAt(rev));
    match p {
        ASSETS => crate::assets_ui::build_page(world, body),
        HIERARCHY => crate::scene_ui::build_page(world, body),
        PROPERTIES => crate::scene_ui::build_details_page(world, body),
        DOCUMENT => crate::hosted_ui::build_page(world, body),
        HISTORY => crate::history_ui::build_page(world, body),
        MARKETPLACE => crate::market_ui::build_page(world, body),
        EXPORT => crate::export_ui::build_page(world, body),
        BUILD => crate::build_ui::build_page(world, body),
        PROBLEMS => crate::problems_ui::build_page(world, body),
        CONSOLE => crate::play_ui::build_console_page(world, body),
        PROFILER => crate::profiler_ui::build_page(world, body),
        SOUND => crate::sound_editor::build_page(world, body),
        ECONOMY => crate::economy_ui::build_page(world, body),
        SECRETS => crate::secrets_ui::build_page(world, body),
        RESIDENTS => crate::residents_ui::build_page(world, body),
        TRAMA => crate::trama_ui::build_page(world, body),
        DEBUGGER => crate::debug_ui::build_debugger(world, body),
        REPL => crate::debug_ui::build_repl(world, body),
        TESTS => crate::debug_ui::build_tests(world, body),
        _ => {}
    }
}

/// Builds the open Studio pages again when their revision moved.
pub fn refresh(world: &mut World) {
    let rev = world.resource::<Studio>().revs.pages;
    let stale: Vec<(Entity, Panel)> = world
        .query::<(Entity, &HostPageBody, &BuiltAt)>()
        .iter(world)
        .filter(|(_, p, built)| {
            is_studio_page(p.0)
                && p.0 != ASSETS
                && p.0 != HIERARCHY
                && p.0 != PROPERTIES
                && p.0 != DOCUMENT
                && p.0 != HISTORY
                && p.0 != MARKETPLACE
                && p.0 != PROBLEMS
                && !crate::play_ui::own_regions(p.0)
                && !crate::debug_ui::own_regions(p.0)
                && built.0 != rev
        })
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
        } else if matches!(
            s.play().state(),
            prism_studio_core::play::PlayState::Crashed { .. }
        ) {
            Badge::Dot(token::STATUS_ERROR)
        } else if b.running || s.play().state().is_active() {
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

/// The icon of a file in a list.
pub fn file_icon(rel: &str) -> Icon {
    match rel.rsplit('.').next().unwrap_or("") {
        "ron" => Icon::File,
        "rs" | "gobo" => Icon::Code,
        "wesl" | "wgsl" => Icon::Chip,
        "pgraph" => Icon::Nodes,
        "toml" => Icon::Settings,
        _ => Icon::File,
    }
}

// ---- Build --------------------------------------------------------------------------------------
