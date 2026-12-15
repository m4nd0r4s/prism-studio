//! The Hierarchy page (session S4): the scene's entities as a **virtual tree**, and below it the
//! Details of the selected entity ([`crate::details_ui`]).
//!
//! ```text
//! ┌ search ……………………………………… [+ Create ▾] [⧉] [🗑] ┐
//! │ Hall of Prisms · Level · 14 entities · 1 problem  │
//! ├ rows (virtual) ──────────────────────────────────┤
//! │ ▾ ◇ Room                                  👁  🔓  │
//! │     ◆ Lamp                                👁  🔓  │
//! ├ Details ─────────────────────────────────────────┤
//! │ [ Lamp ]  id: lamp                                │
//! │ ▾ PointLight   intensity … color … range …   ✕    │
//! └───────────────────────────────────────────────────┘
//! ```
//!
//! The rows are a scroll area holding a spacer as tall as every row and a **fixed pool of cells**
//! (the rows in view plus two; cell *i* shows the rows whose index is *i* modulo the pool), so the
//! node count depends on the window, not on the scene. Click selects (`Cmd` adds, `Shift` takes a
//! range), the chevron opens a row, the eye and the lock toggle, a drag onto a row makes the
//! dragged entity its last child (onto the empty area: a root), `F2` or a double click jumps to the
//! name field of Details, `Delete` deletes, `Cmd+D` duplicates; the context menu has the same and
//! *Create child*. Everything is a [`SceneCmd`], so the behaviour is tested without a window.
//!
//! [`sync`] also keeps the **Edit World** in line with the document: when the scene document's
//! revision moves the entities under the scene root are despawned and spawned again from the text
//! (`prism_scene::spawn`); the world is never the truth.

use bevy::feathers::theme::ThemeToken;
use bevy::input::ButtonInput;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::input_focus::{FocusedInput, InputFocus};
use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::{
    PointerClick, PointerDrag, PointerDragDrop, PointerDragEnd, PointerDragEnter, PointerDragLeave,
    PointerPress,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle, TextEdit};
use bevy::ui_widgets::{Activate, TextInput};
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, layer, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, ContextMenu, Ellipsis, MenuChosen, MenuEntry, MenuItem, SearchChanged, Tooltip,
    spawn_empty_state, spawn_search_field,
};
use prism_scene::spawn::{SpawnOptions, SpawnedScene, spawn_scene};
use prism_studio_core::kind::kinds;

use crate::commands::StudioCommand;
use crate::details_ui::{self, MenuButton};
use crate::drag::Target;
use crate::model::Studio;
use crate::pages;
use crate::play_ui::{HierSource, LiveCmd};
use crate::scene_model::{PRESET_GROUPS, Preset, SceneCmd, SceneRevs};
use crate::ui;

/// The height of a row, px.
const ROW_H: f32 = crate::theme::LIST_ROW_H;
/// The indent per depth, px.
const INDENT: f32 = 14.0;

/// The root of the page.
#[derive(Component)]
pub struct HierRoot {
    /// It was built for a scene being shown.
    has_scene: bool,
}

/// The regions of the page that are built again when their counter moves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HRegion {
    /// The search and the buttons.
    Toolbar,
    /// The scene's name and its problems.
    Header,
    /// The selected entity's components.
    Details,
}

#[derive(Component, Clone, Copy)]
struct BuiltAt(u64);

/// The virtual list of rows.
#[derive(Component)]
pub struct HList {
    spacer: Entity,
    pool: Vec<Entity>,
    /// `(width, height, pool size)` the pool was made for.
    geom: Option<(f32, f32, usize)>,
    /// `(first row, rows counter)` the cells were filled for.
    filled: Option<(usize, u64)>,
}

/// What the virtual lists look like (geometry, scroll), for a check's failure message.
pub fn list_debug(world: &mut World) -> String {
    let mut q = world.query::<(&HList, &ScrollPosition, &ComputedNode)>();
    q.iter(world)
        .map(|(l, s, n)| {
            format!(
                "list geom {:?} pool {} scroll {:.0} size {:?}",
                l.geom,
                l.pool.len(),
                s.y,
                n.size()
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Scrolls the virtual list so row `row` is in view (a check's way to a row far down).
pub fn scroll_list_to(world: &mut World, row: usize) {
    let mut q = world.query::<(&HList, &mut ScrollPosition)>();
    for (_, mut s) in q.iter_mut(world) {
        s.y = (row as f32 * ROW_H - 2.0 * ROW_H).max(0.0);
    }
}

/// A cell of the pool and the row it shows now.
#[derive(Component)]
pub struct HCell {
    /// The row index, `usize::MAX` when it shows none.
    index: usize,
    parts: Parts,
}

#[derive(Clone, Copy)]
struct Parts {
    indent: Entity,
    chevron: Entity,
    icon: Entity,
    name: Entity,
    /// After the name, small: where a running entity came from (play mode only).
    tag: Entity,
    eye: Entity,
    lock: Entity,
}

#[derive(Component)]
struct HChevron;
#[derive(Component)]
struct HEye;
#[derive(Component)]
struct HLock;
#[derive(Component)]
pub(crate) struct HSearch;

/// The drag ghost.
#[derive(Resource, Default)]
struct HGhost(Option<Entity>);

/// The scene root in the world.
#[derive(Resource, Default)]
pub struct SceneRootEntity(pub Option<Entity>);

/// Registers the observers and resources.
pub fn plugin(app: &mut App) {
    app.init_resource::<HGhost>()
        .init_resource::<SceneRootEntity>()
        .add_observer(on_click)
        .add_observer(on_press)
        .add_observer(on_menu_chosen)
        .add_observer(on_drag)
        .add_observer(on_drag_end)
        .add_observer(on_drag_enter)
        .add_observer(on_drag_leave)
        .add_observer(on_drop)
        .add_observer(on_search)
        .add_observer(on_rename_key)
        .add_observer(on_menu_button)
        .add_observer(on_menu_button_chosen)
        .add_observer(details_ui::on_number)
        .add_observer(details_ui::on_toggle)
        .add_observer(details_ui::on_vector)
        .add_observer(details_ui::on_color)
        .add_observer(details_ui::on_variant)
        .add_observer(details_ui::on_text)
        .add_observer(details_ui::on_script_drop);
}

fn cmd(c: SceneCmd) -> StudioCommand {
    StudioCommand::Scene(c)
}

// ---- the page ---------------------------------------------------------------------------------

/// The page body, built when the page is shown.
pub fn build_page(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        ui::build(world, |c, theme| {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.hierarchy.empty",
                Icon::Tree,
                "No project",
                "Open a project to edit its scenes.",
                None,
            );
        });
        return;
    }
    world.resource_mut::<Studio>().sync_scene();
    let has_scene = shows_tree(world.resource::<Studio>());
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            HierRoot { has_scene },
            ui::tid("studio.hierarchy.root"),
            ChildOf(body),
        ))
        .id();
    build_root(world, root);
}

/// The Details page body (the right dock): the selected entity's components. It was a region of
/// the Hierarchy page until SH1; the region and its refresh are the same.
pub fn build_details_page(world: &mut World, body: Entity) {
    if !world.resource::<Studio>().is_open() {
        return;
    }
    world.resource_mut::<Studio>().sync_scene();
    let revs = world.resource::<Studio>().scene.revs;
    let e = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            HRegion::Details,
            BuiltAt(rev_of(HRegion::Details, revs)),
            ChildOf(body),
        ))
        .id();
    build_region(world, e, HRegion::Details);
}

fn scene_paths(studio: &Studio) -> Vec<String> {
    studio
        .session()
        .and_then(|s| {
            s.with_library(|l| {
                l.files()
                    .iter()
                    .filter(|(_, f)| f.kind == kinds::SCENE)
                    .map(|(p, _)| p.clone())
                    .take(12)
                    .collect::<Vec<_>>()
            })
        })
        .unwrap_or_default()
}

fn build_root(world: &mut World, root: Entity) {
    let studio = world.resource::<Studio>();
    if !shows_tree(studio) {
        let paths = scene_paths(studio);
        ui::build(world, |c, theme| {
            spawn_empty_state(
                c,
                theme,
                root,
                "studio.hierarchy.empty",
                Icon::Tree,
                "No scene open",
                "Open a .scene.ron from the Assets page (or make one with + Scene), or pick one:",
                None,
            );
            let list = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        padding: UiRect::all(Val::Px(16.0)),
                        ..default()
                    },
                    ChildOf(root),
                ))
                .id();
            for (i, p) in paths.iter().enumerate() {
                ui::button(
                    c,
                    theme,
                    list,
                    format!("studio.hierarchy.open.{i}"),
                    p,
                    Some(Icon::Tree),
                    None,
                    ButtonKind::Secondary,
                    cmd(SceneCmd::Show(format!("assets/{p}"))),
                    true,
                );
            }
        });
        return;
    }
    let revs = studio.scene.revs;
    for region in [HRegion::Toolbar, HRegion::Header] {
        let e = world
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.0,
                    ..default()
                },
                region,
                BuiltAt(rev_of(region, revs)),
                ChildOf(root),
            ))
            .id();
        build_region(world, e, region);
    }
    spawn_vlist(world, root);
}

/// The Hierarchy has a tree to show: a scene is open, or a game is linked (its header carries
/// `Source ▾`, which must stay reachable whichever source is chosen).
fn shows_tree(studio: &Studio) -> bool {
    studio.scene.current.is_some() || studio.linked()
}

fn rev_of(r: HRegion, revs: SceneRevs) -> u64 {
    match r {
        HRegion::Toolbar => 0,
        HRegion::Header => revs.header,
        HRegion::Details => revs.details,
    }
}

fn spawn_vlist(world: &mut World, parent: Entity) {
    let body = world
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                min_height: Val::Px(70.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let scroll = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            bevy::ui_widgets::ScrollArea,
            ui::tid("studio.hierarchy.rows"),
            ChildOf(body),
        ))
        .id();
    let spacer = world
        .spawn((
            Node {
                width: Val::Px(1.0),
                height: Val::Px(1.0),
                flex_shrink: 0.0,
                ..default()
            },
            inert(),
            ChildOf(scroll),
        ))
        .id();
    world.entity_mut(scroll).insert(HList {
        spacer,
        pool: Vec::new(),
        geom: None,
        filled: None,
    });
    ui::build(world, |c, _theme| {
        use bevy::ecs::template::EntityTemplate;
        use bevy::feathers::controls::FeathersScrollbar;
        use bevy::ui_widgets::ControlOrientation;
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
    });
}

fn build_region(world: &mut World, holder: Entity, which: HRegion) {
    if which == HRegion::Details {
        // an open script: what attaches it and what uses it (I7)
        let script = {
            let s = world.resource::<Studio>();
            s.scene
                .props_script
                .as_ref()
                .and_then(|(rel, _, _)| crate::data_model::asset_of(s, rel))
                .filter(|_| !(s.browser.focus && !s.browser.selection.is_empty()))
        };
        if let Some(path) = script {
            world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
                ui::build(world, |c, theme| {
                    let scroll = ui::scroll_area(c, holder);
                    c.entity(scroll).insert(ui::tid("studio.details.scroll"));
                    if path.ends_with(".pgraph") {
                        crate::graph_tab::properties(c, theme, scroll, &studio);
                    } else {
                        crate::assets_ui::script_properties(c, theme, scroll, &studio, &path);
                    }
                });
            });
            return;
        }
        // asset Details: the browser made the last selection (D1)
        let asset_focus = {
            let s = world.resource::<Studio>();
            s.browser.focus && !s.browser.selection.is_empty() && !s.bound()
        };
        let view = if asset_focus {
            None
        } else {
            details_ui::view(world)
        };
        if asset_focus {
            // a kind an editor extension added: its card and inspector under the summary (K2)
            let extra = world.resource_scope(|world: &mut World, mut studio: Mut<Studio>| {
                let path = studio.browser.selection.first().cloned()?;
                crate::ext_ui::asset_extras(world, &mut studio, &path)
            });
            world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
                ui::build(world, |c, theme| {
                    let scroll = ui::scroll_area(c, holder);
                    c.entity(scroll).insert(ui::tid("studio.details.scroll"));
                    crate::assets_ui::build_detail_body(c, theme, scroll, &studio, true);
                    if let Some((ext, trees)) = &extra {
                        for t in trees {
                            crate::ext_ui::render_tree(c, theme, scroll, t, ext);
                        }
                    }
                });
            });
            return;
        }
        ui::build(world, |c, theme| {
            let scroll = ui::scroll_area(c, holder);
            c.entity(scroll).insert(ui::tid("studio.details.scroll"));
            match &view {
                Some(v) => details_ui::build(c, theme, scroll, v),
                None => {
                    spawn_empty_state(
                        c,
                        theme,
                        scroll,
                        "studio.details.empty",
                        Icon::Sliders,
                        "Nothing selected",
                        "Select an entity in the Hierarchy, or a file in Assets, to see and edit its properties.",
                        None,
                    );
                }
            }
        });
        return;
    }
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        ui::build(world, |c, theme| match which {
            HRegion::Toolbar => build_toolbar(c, theme, holder),
            HRegion::Header => build_header(c, theme, holder, &studio),
            HRegion::Details => {}
        });
    });
}

fn build_toolbar(c: &mut Commands, theme: &PrismTheme, parent: Entity) {
    let bar = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    let search = spawn_search_field(c, theme, bar, "studio.hierarchy.search", "Search entities…");
    c.entity(search).insert((
        HSearch,
        crate::fields::SearchHint::new("Search entities\u{2026}", "Search"),
    ));
    let create = ui::button(
        c,
        theme,
        bar,
        "studio.hierarchy.create",
        "Create",
        Some(Icon::Plus),
        None,
        ButtonKind::Primary,
        cmd(SceneCmd::Deselect),
        true,
    );
    c.entity(create)
        .remove::<crate::ui::StudioButton>()
        .insert((MenuButton::Create, Tooltip::new("Create an entity")));
    for (id, icon, tip, command) in [
        (
            "studio.hierarchy.duplicate",
            Icon::Copy,
            "Duplicate (Cmd+D)",
            SceneCmd::Duplicate,
        ),
        (
            "studio.hierarchy.delete",
            Icon::Trash,
            "Delete (Delete)",
            SceneCmd::Delete,
        ),
    ] {
        let b = ui::button(
            c,
            theme,
            bar,
            id,
            "",
            Some(icon),
            None,
            ButtonKind::Secondary,
            cmd(command),
            true,
        );
        c.entity(b).insert(Tooltip::new(tip));
    }
}

/// The header while a game is linked: the green pill (the world is live), `Source ▾`, and, when the
/// scene document is the source, the amber line that says the game does not follow it.
fn build_live_header(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let play = studio.session().map(|s| s.play());
    let game = play
        .and_then(|p| p.hello())
        .map_or("game".to_string(), |h| h.game.clone());
    let bound = studio.bound();
    let row = c
        .spawn((
            Node {
                padding: UiRect::new(Val::Px(12.0), Val::Px(12.0), Val::Px(0.0), Val::Px(6.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            ui::tid("studio.hierarchy.header"),
            ChildOf(parent),
        ))
        .id();
    let (tone, text) = if bound {
        (
            token::STATUS_SUCCESS,
            format!("\u{25cf} Running world \u{b7} {game}"),
        )
    } else {
        (
            token::STATUS_WARNING,
            "Editing the scene while the game runs".to_string(),
        )
    };
    let pill = c
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)),
                border_radius: BorderRadius::MAX,
                min_width: Val::Px(0.0),
                flex_shrink: 1.0,
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color_a(tone.clone(), 0.18)),
            ui::tid(if bound {
                "studio.hierarchy.pill.running"
            } else {
                "studio.hierarchy.pill.document"
            }),
            ChildOf(row),
        ))
        .id();
    ui::fit_label(c, theme, pill, TextRole::SmallStrong, tone, text);
    if bound {
        // what the list shows: the game's entities, and how many of the world's are hidden
        let n = studio.play_view.live_total;
        let hidden = if studio.play_view.show_internal {
            0
        } else {
            studio.play_view.live_internal
        };
        let mut text = format!("{n} entit{}", if n == 1 { "y" } else { "ies" });
        if hidden > 0 {
            text.push_str(&format!(" \u{b7} {hidden} hidden"));
        }
        let count = ui::fit_label(c, theme, row, TextRole::Caption, token::TEXT_TERTIARY, text);
        c.entity(count).insert(ui::tid("studio.hierarchy.count"));
    }
    c.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(row),
    ));
    if bound {
        let on = studio.play_view.show_internal;
        let t = ui::button(
            c,
            theme,
            row,
            "studio.hierarchy.internal",
            "",
            Some(if on { Icon::Eye } else { Icon::EyeOff }),
            None,
            if on {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            StudioCommand::Live(LiveCmd::ToggleInternal),
            true,
        );
        c.entity(t).insert(Tooltip::new(if on {
            "Showing the engine's and the plugins' own entities: click to hide them"
        } else {
            "Hiding the engine's and the plugins' own entities (screenshots in flight, GPU \
             bookkeeping, BRP systems): click to show them"
        }));
    }
    let b = ui::button(
        c,
        theme,
        row,
        "studio.hierarchy.source",
        "Source",
        Some(Icon::ChevronDown),
        None,
        ButtonKind::Ghost,
        cmd(SceneCmd::Deselect),
        true,
    );
    c.entity(b).remove::<crate::ui::StudioButton>().insert((
        MenuButton::Source,
        Tooltip::new("Where the Hierarchy reads from: the running world or the scene document"),
    ));
}

fn build_header(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    if studio.linked() {
        return build_live_header(c, theme, parent, studio);
    }
    let st = &studio.scene;
    let Some(scene) = &st.scene else { return };
    let row = c
        .spawn((
            Node {
                padding: UiRect::new(Val::Px(12.0), Val::Px(12.0), Val::Px(0.0), Val::Px(6.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            ui::tid("studio.hierarchy.header"),
            ChildOf(parent),
        ))
        .id();
    ui::fit_label(
        c,
        theme,
        row,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        &scene.name,
    );
    ui::fit_label(
        c,
        theme,
        row,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        format!(
            "{} · {} entit{}",
            scene.role.name(),
            scene.entities.len(),
            if scene.entities.len() == 1 {
                "y"
            } else {
                "ies"
            }
        ),
    );
    let n = scene.problems.len()
        + st.spawn.problems.len()
        + st.resolution.problems.len()
        + usize::from(st.error.is_some());
    if n > 0 {
        let why = st
            .error
            .clone()
            .or_else(|| scene.problems.first().map(ToString::to_string))
            .or_else(|| st.resolution.problems.first().map(ToString::to_string))
            .or_else(|| st.spawn.problems.first().map(|(e, m)| format!("{e}: {m}")))
            .unwrap_or_default();
        let w = ui::hbox(c, row, 4.0);
        c.entity(w)
            .insert((Tooltip::new(why), ui::tid("studio.hierarchy.problems")));
        ui::icon(c, theme, w, Icon::Warning, 12.0, token::STATUS_WARNING);
        ui::label(
            c,
            theme,
            w,
            TextRole::Caption,
            token::STATUS_WARNING,
            format!("{n} problem{}", if n == 1 { "" } else { "s" }),
        );
    }
    // Components of types the game defines (the Studio does not have them): kept, not a problem.
    let foreign = st.spawn.foreign.len();
    if foreign > 0 {
        let mut kinds: Vec<&str> = st.spawn.foreign.iter().map(|(_, t)| t.as_str()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let w = ui::hbox(c, row, 4.0);
        c.entity(w).insert((
            Tooltip::new(format!(
                "Components of the game's own types ({}): the Studio keeps them as written and \
                 does not spawn them in the viewport.",
                kinds.join(", ")
            )),
            ui::tid("studio.hierarchy.foreign"),
        ));
        c.entity(w).insert(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            min_width: Val::Px(0.0),
            flex_shrink: 1.0,
            overflow: Overflow::clip(),
            ..default()
        });
        ui::fit_label(
            c,
            theme,
            w,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!(
                "{foreign} game component{}",
                if foreign == 1 { "" } else { "s" }
            ),
        );
    }
}

// ---- keeping everything in line ---------------------------------------------------------------

/// Keeps the model, the world, the regions and the rows in line with the documents. Runs every
/// frame the Studio draws; does nothing while nothing changed.
pub fn sync(world: &mut World) {
    {
        let Some(mut studio) = world.get_resource_mut::<Studio>() else {
            return;
        };
        if studio.bypass_change_detection().sync_scene() {
            studio.set_changed();
        }
    }
    sync_world(world);
    let roots: Vec<(Entity, bool)> = world
        .query::<(Entity, &HierRoot)>()
        .iter(world)
        .map(|(e, r)| (e, r.has_scene))
        .collect();
    for (root, had) in roots {
        let now = shows_tree(world.resource::<Studio>());
        if now != had {
            despawn_children(world, root);
            world.entity_mut(root).insert(HierRoot { has_scene: now });
            build_root(world, root);
            continue;
        }
        let revs = world.resource::<Studio>().scene.revs;
        let stale: Vec<(Entity, HRegion)> = world
            .query::<(Entity, &HRegion, &BuiltAt)>()
            .iter(world)
            .filter(|(_, r, b)| b.0 != rev_of(**r, revs))
            .map(|(e, r, _)| (e, *r))
            .collect();
        for (e, r) in stale {
            despawn_children(world, e);
            world.entity_mut(e).insert(BuiltAt(rev_of(r, revs)));
            build_region(world, e, r);
        }
    }
    rename_watch(world);
    virtual_lists(world);
}

fn despawn_children(world: &mut World, e: Entity) {
    let kids: Vec<Entity> = world
        .get::<Children>(e)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    for k in kids {
        world.entity_mut(k).despawn();
    }
}

/// The scene's entities in the world are the document's, spawned again when it changed.
fn sync_world(world: &mut World) {
    let (target, scene, current) = {
        let studio = world.resource::<Studio>();
        (
            studio.scene.read_at().cloned(),
            studio.scene.scene.clone(),
            studio.scene.spawned_at.clone(),
        )
    };
    let root = world
        .resource::<SceneRootEntity>()
        .0
        .filter(|r| world.get_entity(*r).is_ok());
    let (Some(target), Some(scene)) = (target, scene) else {
        // No scene: nothing of one in the world.
        if let Some(r) = root {
            world.entity_mut(r).despawn();
            world.resource_mut::<SceneRootEntity>().0 = None;
            world
                .resource_mut::<Studio>()
                .bypass_change_detection()
                .scene
                .spawned_at = None;
        }
        return;
    };
    if current.as_ref() == Some(&target) && root.is_some() {
        return;
    }
    let root = match root {
        Some(r) => r,
        None => {
            let r = world
                .spawn((
                    SpawnedScene {
                        rel: target.0.clone(),
                    },
                    Name::new("scene root"),
                    Transform::default(),
                    Visibility::default(),
                ))
                .id();
            world.resource_mut::<SceneRootEntity>().0 = Some(r);
            r
        }
    };
    world.entity_mut(root).insert(SpawnedScene {
        rel: target.0.clone(),
    });
    let report = spawn_scene(world, &scene, root, &SpawnOptions::default());
    hide_game_ui(world, root);
    let mut studio = world.resource_mut::<Studio>();
    let studio = studio.bypass_change_detection();
    let changed = studio.scene.spawn != report;
    studio.scene.spawn = report;
    studio.scene.spawned_at = Some(target);
    studio.scene.spawn_gen += 1;
    if changed {
        // The header and the details show the spawn problems.
        studio.scene.revs.header += 1;
        studio.scene.revs.details += 1;
    }
}

/// A scene's UI roots (a `Node` directly under the scene root) never draw in the Edit World: the
/// Studio's camera is the default UI camera, so a game's HUD would paint over the Studio window.
/// Hidden, the nodes stay in the tree (Hierarchy, Details) and the game draws them when it runs.
fn hide_game_ui(world: &mut World, root: Entity) {
    let roots: Vec<Entity> = world
        .get::<Children>(root)
        .map(|c| {
            c.iter()
                .filter(|e| world.get::<Node>(*e).is_some())
                .collect()
        })
        .unwrap_or_default();
    for e in roots {
        world.entity_mut(e).insert(Visibility::Hidden);
    }
}

/// The inline rename field of a row (`F2`, a double click, the menu, a new entity).
#[derive(Component)]
pub struct RowRename {
    /// The entity being renamed.
    id: String,
    /// It has had the focus.
    focused: bool,
    /// It was accepted or cancelled.
    done: bool,
    /// Frames it has waited for the focus.
    age: u32,
}

/// A rename field that lost the focus accepts what was typed.
fn rename_watch(world: &mut World) {
    let focus = world.get_resource::<InputFocus>().and_then(|f| f.get());
    let mut lost: Vec<(Entity, String, String)> = Vec::new();
    let mut retake: Option<Entity> = None;
    let mut q = world.query::<(Entity, &mut RowRename, &EditableText)>();
    for (e, mut r, t) in q.iter_mut(world) {
        if r.done {
            continue;
        }
        if focus == Some(e) {
            r.focused = true;
        } else if !r.focused && r.age < 30 {
            // something else took the focus in the frames after the field was made
            r.age += 1;
            retake = Some(e);
        } else if r.focused {
            r.done = true;
            lost.push((e, r.id.clone(), t.value().to_string()));
        }
    }
    if let Some(e) = retake
        && let Some(mut f) = world.get_resource_mut::<InputFocus>()
    {
        f.set(e, bevy::input_focus::FocusCause::Navigated);
    }
    for (_, id, text) in lost {
        finish_rename(world, id, Some(text));
    }
}

/// Accepts (`Some(text)`) or cancels the rename of `id`.
fn finish_rename(world: &mut World, id: String, text: Option<String>) {
    let same = text.as_deref().is_none_or(|t| {
        let studio = world.resource::<Studio>();
        studio
            .scene
            .scene
            .as_ref()
            .and_then(|s| s.get(&id))
            .is_none_or(|e| e.name == t.trim())
    });
    match text {
        Some(name) if !same => {
            world.write_message(cmd(SceneCmd::Rename { id, name }));
        }
        _ => {
            world.write_message(cmd(SceneCmd::EndRename));
        }
    }
}

/// `Enter` accepts and `Esc` cancels the inline rename.
fn on_rename_key(
    mut ev: On<FocusedInput<KeyboardInput>>,
    mut fields: Query<(&mut RowRename, &EditableText)>,
    mut commands: Commands,
) {
    let target = ev.event_target();
    let Ok((mut r, t)) = fields.get_mut(target) else {
        return;
    };
    if r.done || ev.input.state != ButtonState::Pressed {
        return;
    }
    let accept = match ev.input.logical_key {
        Key::Enter => true,
        Key::Escape => false,
        _ => return,
    };
    ev.propagate(false);
    r.done = true;
    let (id, text) = (r.id.clone(), accept.then(|| t.value().to_string()));
    commands.queue(move |w: &mut World| finish_rename(w, id, text));
}

/// Makes a row show a text field in place of its name when it is the one being renamed, and puts
/// the name back otherwise.
fn sync_rename(
    world: &mut World,
    theme: &PrismTheme,
    cell: Entity,
    name_part: Entity,
    e: &prism_scene::SceneEntity,
) {
    let want = world.resource::<Studio>().scene.renaming.as_deref() == Some(e.id.as_str());
    let existing: Option<(Entity, bool)> = world.get::<Children>(cell).and_then(|c| {
        c.iter()
            .find_map(|k| world.get::<RowRename>(k).map(|r| (k, r.id == e.id)))
    });
    match (want, existing) {
        (true, Some((_, true))) => return,
        (_, Some((k, _))) => {
            world.entity_mut(k).despawn();
        }
        _ => {}
    }
    if let Some(mut n) = world.get_mut::<Node>(name_part) {
        n.display = if want { Display::None } else { Display::Flex };
    }
    if !want {
        return;
    }
    let field = world
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                padding: UiRect::axes(Val::Px(4.0), Val::Px(0.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::FIELD_BG_EDIT)),
            BorderColor::all(theme.color(token::ACCENT_TOOLS)),
            TextInput,
            EditableText {
                visible_lines: Some(1.0),
                ..EditableText::new(&e.name)
            },
            TabIndex(0),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            TextCursorStyle {
                color: theme.color(token::ACCENT_GRAPH),
                selection_color: theme.color(token::SELECTION_FILL),
                unfocused_selection_color: Color::NONE,
                ..default()
            },
            EntityCursor::System(SystemCursorIcon::Text),
            RowRename {
                id: e.id.clone(),
                focused: false,
                done: false,
                age: 0,
            },
            ui::tid("studio.hierarchy.rename"),
        ))
        .id();
    // after the name, before the eye and the lock
    world.entity_mut(cell).insert_child(4, field);
    if let Some(mut t) = world.get_mut::<EditableText>(field) {
        t.queue_edit(TextEdit::SelectAll);
    }
    if let Some(mut f) = world.get_resource_mut::<InputFocus>() {
        f.set(field, bevy::input_focus::FocusCause::Navigated);
    }
}

// ---- the virtual list -------------------------------------------------------------------------

/// Where row `i` of the Hierarchy is, for a ping (I9): `None` while the list is not on screen.
pub fn locate_row(world: &mut World, i: usize) -> Option<crate::ping::Locate> {
    let (list, geom, pool) = world
        .query::<(Entity, &HList)>()
        .iter(world)
        .find(|(_, l)| l.geom.is_some())
        .and_then(|(e, l)| Some((e, l.geom?, l.pool.clone())))?;
    let cell = pool
        .into_iter()
        .find(|&c| world.get::<HCell>(c).is_some_and(|k| k.index == i));
    Some(crate::ping::Locate {
        list,
        top: 2.0 + i as f32 * ROW_H,
        h: ROW_H,
        view_h: geom.1,
        cell,
    })
}

fn virtual_lists(world: &mut World) {
    let lists: Vec<Entity> = world
        .query_filtered::<Entity, With<HList>>()
        .iter(world)
        .collect();
    if lists.is_empty() {
        return;
    }
    let theme = world.resource::<PrismTheme>().clone();
    for e in lists {
        update_list(world, &theme, e);
    }
}

fn update_list(world: &mut World, theme: &PrismTheme, e: Entity) {
    let Some(node) = world.get::<ComputedNode>(e) else {
        return;
    };
    let k = node.inverse_scale_factor();
    let (vw, vh) = (node.size().x * k, node.size().y * k);
    if vw < 8.0 || vh < 8.0 {
        return;
    }
    let scroll_y = world.get::<ScrollPosition>(e).map_or(0.0, |s| s.y);
    let (spacer, old_geom, filled) = {
        let l = world.get::<HList>(e).expect("a list");
        (l.spacer, l.geom, l.filled)
    };
    let (total, rows_rev) = {
        let studio = world.resource::<Studio>();
        let s = &studio.scene;
        if studio.bound() {
            (studio.play_view.live_rows.len(), s.revs.rows)
        } else {
            (s.rows.len(), s.revs.rows)
        }
    };
    let pool_size = (vh / ROW_H).ceil() as usize + 2;
    let geom = (vw.round(), vh.round(), pool_size);
    if old_geom != Some(geom) {
        let old: Vec<Entity> = world
            .get::<HList>(e)
            .map(|l| l.pool.clone())
            .unwrap_or_default();
        for c in old {
            world.entity_mut(c).despawn();
        }
        let pool: Vec<Entity> = (0..pool_size)
            .map(|_| spawn_cell(world, theme, e, vw))
            .collect();
        let mut l = world.get_mut::<HList>(e).expect("a list");
        l.pool = pool;
        l.geom = Some(geom);
        l.filled = None;
    }
    let total_h = total as f32 * ROW_H + 4.0;
    if let Some(mut n) = world.get_mut::<Node>(spacer) {
        let h = Val::Px(total_h.max(1.0));
        if n.height != h {
            n.height = h;
        }
    }
    let scroll_y = scroll_y.clamp(0.0, (total_h - vh).max(0.0));
    let first = (scroll_y / ROW_H).floor().max(0.0) as usize;
    let key = (first, rows_rev);
    let pool = world.get::<HList>(e).expect("a list").pool.clone();
    if filled == Some(key) && old_geom == Some(geom) {
        return;
    }
    for (slot, &cell) in pool.iter().enumerate() {
        let base = first - first % pool.len().max(1);
        let mut i = base + slot;
        if i < first {
            i += pool.len();
        }
        if i >= total {
            if let Some(mut n) = world.get_mut::<Node>(cell) {
                n.display = Display::None;
            }
            if let Some(mut c) = world.get_mut::<HCell>(cell) {
                c.index = usize::MAX;
            }
            continue;
        }
        if let Some(mut n) = world.get_mut::<Node>(cell) {
            n.display = Display::Flex;
            n.top = Val::Px(2.0 + i as f32 * ROW_H);
        }
        fill_cell(world, theme, cell, i);
    }
    if let Some(mut l) = world.get_mut::<HList>(e) {
        l.filled = Some(key);
    }
}

fn spawn_cell(world: &mut World, theme: &PrismTheme, list: Entity, width: f32) -> Entity {
    let root = world
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(2.0),
                width: Val::Px((width - 12.0).max(40.0)),
                height: Val::Px(ROW_H - 2.0),
                display: Display::None,
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(4.0), Val::Px(0.0)),
                column_gap: Val::Px(4.0),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            EntityCursor::System(SystemCursorIcon::Pointer),
            ChildOf(list),
        ))
        .id();
    let indent = world
        .spawn((
            Node {
                width: Val::Px(0.0),
                flex_shrink: 0.0,
                ..default()
            },
            inert(),
            ChildOf(root),
        ))
        .id();
    let glyph = |world: &mut World, icon: Icon, px: f32, marker: u8| {
        let e = world
            .spawn((
                Text::new(icon.glyph().to_string()),
                theme.icon(px),
                bevy_prism::inspector::fonts::ICON_LINE_HEIGHT,
                TextColor(theme.color(token::TEXT_SECONDARY)),
                Node {
                    width: Val::Px(px + 4.0),
                    flex_shrink: 0.0,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                ChildOf(root),
            ))
            .id();
        match marker {
            0 => world.entity_mut(e).insert(HChevron),
            1 => world.entity_mut(e).insert(HEye),
            2 => world.entity_mut(e).insert(HLock),
            _ => world.entity_mut(e).insert(inert()),
        };
        e
    };
    let chevron = glyph(world, Icon::ChevronRight, 12.0, 0);
    let icon = glyph(world, Icon::Group, 14.0, 9);
    let name = world
        .spawn((
            Text::new(""),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
            Ellipsis::new(""),
            inert(),
            ChildOf(root),
        ))
        .id();
    let tag = world
        .spawn((
            Text::new(""),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            TextLayout {
                linebreak: LineBreak::NoWrap,
                ..default()
            },
            Node {
                display: Display::None,
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                max_width: Val::Percent(55.0),
                overflow: Overflow::clip(),
                ..default()
            },
            Ellipsis::new(""),
            inert(),
            ChildOf(root),
        ))
        .id();
    let eye = glyph(world, Icon::Eye, 13.0, 1);
    let lock = glyph(world, Icon::Unlock, 13.0, 2);
    world.entity_mut(root).insert(HCell {
        index: usize::MAX,
        parts: Parts {
            indent,
            chevron,
            icon,
            name,
            tag,
            eye,
            lock,
        },
    });
    root
}

pub(crate) fn row_icon(e: &prism_scene::SceneEntity) -> Icon {
    let has = |t: &str| e.components.iter().any(|c| c.ty.contains(t));
    if e.instance.is_some() {
        Icon::Link
    } else if has("Light") {
        Icon::Bolt
    } else if has("Camera") {
        Icon::Frame
    } else if has("PrimitiveMesh") || has("Mesh") {
        Icon::Cube
    } else if has("VfxPlayer") || has("ParticleEmitter") {
        Icon::Flame
    } else {
        Icon::Group
    }
}

/// A cell of the running world's tree (play mode): the same cell, other contents.
fn fill_live_cell(world: &mut World, theme: &PrismTheme, cell: Entity, i: usize) {
    {
        let name = world.get::<HCell>(cell).expect("a cell").parts.name;
        let rename: Vec<Entity> = world
            .get::<Children>(cell)
            .map(|c| {
                c.iter()
                    .filter(|k| world.get::<RowRename>(*k).is_some())
                    .collect()
            })
            .unwrap_or_default();
        for k in rename {
            world.entity_mut(k).despawn();
        }
        if let Some(mut n) = world.get_mut::<Node>(name) {
            n.display = Display::Flex;
        }
    }
    let (parts, row, selected) = {
        let studio = world.resource::<Studio>();
        let Some(row) = studio.play_view.live_rows.get(i).cloned() else {
            return;
        };
        let sel = studio
            .session()
            .is_some_and(|s| s.play().selected_entity() == Some(row.id));
        (world.get::<HCell>(cell).expect("a cell").parts, row, sel)
    };
    if let Some(mut c) = world.get_mut::<HCell>(cell) {
        c.index = i;
    }
    if let Some(mut n) = world.get_mut::<Node>(parts.indent) {
        n.width = Val::Px(row.depth as f32 * INDENT);
    }
    set_icon(
        world,
        theme,
        parts.chevron,
        if row.expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        token::TEXT_SECONDARY,
    );
    if !row.has_kids
        && let Some(mut c) = world.get_mut::<TextColor>(parts.chevron)
    {
        c.0 = Color::NONE;
    }
    set_icon(
        world,
        theme,
        parts.icon,
        if row.runtime { Icon::Bolt } else { Icon::Group },
        if row.runtime {
            token::TEXT_TERTIARY
        } else {
            token::TEXT_SECONDARY
        },
    );
    // where it came from, said after the name: a scene entity by its id and scene file, a
    // runtime one (spawned by code, nothing in a document to keep an edit into) as `runtime`
    set_text(world, parts.name, &row.name);
    if let Some(mut c) = world.get_mut::<TextColor>(parts.name) {
        c.0 = theme.color(if row.runtime {
            token::TEXT_SECONDARY
        } else {
            token::TEXT_PRIMARY
        });
    }
    set_text(world, parts.tag, &row.origin);
    if let Some(mut n) = world.get_mut::<Node>(parts.tag) {
        n.display = Display::Flex;
    }
    // no hide or lock buttons in the running world (hide would be a live `Visibility` edit: later)
    for part in [parts.eye, parts.lock] {
        if let Some(mut n) = world.get_mut::<Node>(part) {
            n.display = Display::None;
        }
    }
    if let Some(mut b) = world.get_mut::<BackgroundColor>(cell) {
        b.0 = if selected {
            crate::theme::selection()
        } else {
            Color::NONE
        };
    }
    world
        .entity_mut(cell)
        .remove::<Tooltip>()
        .remove::<ContextMenu>()
        .insert(ui::tid(format!("studio.hierarchy.row.{i}")));
}

fn fill_cell(world: &mut World, theme: &PrismTheme, cell: Entity, i: usize) {
    if world.resource::<Studio>().bound() {
        return fill_live_cell(world, theme, cell, i);
    }
    // a cell that showed the running world gets its buttons back
    let parts = world.get::<HCell>(cell).expect("a cell").parts;
    if let Some(mut n) = world.get_mut::<Node>(parts.tag)
        && n.display != Display::None
    {
        n.display = Display::None;
    }
    for part in [parts.eye, parts.lock] {
        if let Some(mut n) = world.get_mut::<Node>(part)
            && n.display == Display::None
        {
            n.display = Display::Flex;
        }
    }
    let (parts, row, entity, selected) = {
        let studio = world.resource::<Studio>();
        let st = &studio.scene;
        let Some(scene) = &st.scene else { return };
        let Some(row) = st.rows.get(i).cloned() else {
            return;
        };
        let e = scene.entities[row.index].clone();
        let sel = st.is_selected(&e.id);
        let parts = world.get::<HCell>(cell).expect("a cell").parts;
        (parts, row, e, sel)
    };
    // S8: a row inside an instance is the prefab's (dimmer, its edits are overrides); an
    // instance's own row shows how many overrides it has, and its menu has the instance actions.
    let (inside, chain, problems) = {
        let st = &world.resource::<Studio>().scene;
        (
            st.resolution.inside.contains_key(&entity.id),
            st.resolution
                .chains
                .get(&entity.id)
                .cloned()
                .unwrap_or_default(),
            st.resolution.problems_of(&entity.id).count(),
        )
    };
    let overrides = entity
        .instance
        .as_ref()
        .filter(|_| !inside)
        .map_or(0, |i| i.overrides());
    if let Some(mut c) = world.get_mut::<HCell>(cell) {
        c.index = i;
    }
    if let Some(mut n) = world.get_mut::<Node>(parts.indent) {
        n.width = Val::Px(row.depth as f32 * INDENT);
    }
    let hidden = entity.is_hidden();
    // a disabled entity dims like a hidden one (its eye stays what it is)
    let dim = hidden || entity.is_disabled();
    set_icon(
        world,
        theme,
        parts.chevron,
        if row.expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        },
        token::TEXT_SECONDARY,
    );
    // A row with nothing under it has no chevron: transparent, not a colour of the surface (it
    // would show through the selection's).
    if !row.has_children
        && let Some(mut c) = world.get_mut::<TextColor>(parts.chevron)
    {
        c.0 = Color::NONE;
    }
    set_icon(
        world,
        theme,
        parts.icon,
        row_icon(&entity),
        if dim {
            token::TEXT_DISABLED
        } else if entity.instance.is_some() && !inside {
            crate::theme::INSTANCE
        } else {
            token::TEXT_SECONDARY
        },
    );
    // What the row says about a prefab instance goes in the tag (right of the name), in words,
    // and the tooltip explains it: `2 overrides` was a `\u{25cf} 2` after the name.
    let instance = entity.instance.is_some() && !inside;
    let tag_text = match (instance, overrides, problems) {
        (true, 0, 0) | (false, _, _) => String::new(),
        (true, n, 0) => format!("{n} override{}", if n == 1 { "" } else { "s" }),
        (true, 0, _) => "\u{26a0} problem".to_string(),
        (true, n, _) => format!(
            "{n} override{} \u{b7} \u{26a0}",
            if n == 1 { "" } else { "s" }
        ),
    };
    set_text(world, parts.name, &entity.name);
    set_text(world, parts.tag, &tag_text);
    if let Some(mut n) = world.get_mut::<Node>(parts.tag) {
        let want = if tag_text.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if n.display != want {
            n.display = want;
        }
    }
    if let Some(mut c) = world.get_mut::<TextColor>(parts.tag) {
        c.0 = theme.color(if problems > 0 {
            token::STATUS_WARNING
        } else {
            token::TEXT_TERTIARY
        });
    }
    if instance || inside {
        let mut tip = Tooltip::new(if inside {
            "Inside a prefab instance".to_string()
        } else {
            format!("Prefab instance: {}", entity.name)
        });
        let mut body = Vec::new();
        if inside {
            body.push(
                "This entity comes from the prefab: an edit here is an override.".to_string(),
            );
        } else {
            body.push(match overrides {
                0 => "Nothing differs from the prefab.".to_string(),
                n => format!(
                    "{n} value{} differ{} from the prefab (overrides). Select it: Properties marks them and can revert or apply them.",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "s" } else { "" }
                ),
            });
        }
        if problems > 0 {
            body.push(format!(
                "{problems} problem{} with the prefab: see Problems.",
                if problems == 1 { "" } else { "s" }
            ));
        }
        tip = tip.body(body.join(" "));
        world.entity_mut(cell).insert(tip);
    } else {
        world.entity_mut(cell).remove::<Tooltip>();
    }
    sync_rename(world, theme, cell, parts.name, &entity);
    if let Some(mut c) = world.get_mut::<TextColor>(parts.name) {
        c.0 = theme.color(if dim {
            token::TEXT_DISABLED
        } else if inside {
            token::TEXT_SECONDARY
        } else if entity.instance.is_some() {
            crate::theme::INSTANCE
        } else {
            token::TEXT_PRIMARY
        });
    }
    set_icon(
        world,
        theme,
        parts.eye,
        if hidden { Icon::EyeOff } else { Icon::Eye },
        if hidden {
            token::TEXT_PRIMARY
        } else {
            token::TEXT_TERTIARY
        },
    );
    set_icon(
        world,
        theme,
        parts.lock,
        if entity.locked {
            Icon::Lock
        } else {
            Icon::Unlock
        },
        if entity.locked {
            token::TEXT_PRIMARY
        } else {
            token::TEXT_DISABLED
        },
    );
    if let Some(mut b) = world.get_mut::<BackgroundColor>(cell) {
        b.0 = if selected {
            crate::theme::selection()
        } else {
            Color::NONE
        };
    }
    world.entity_mut(cell).insert((
        ContextMenu::new(menu_for(
            entity
                .instance
                .as_ref()
                .filter(|_| !inside)
                .map(|_| &chain[..]),
            inside,
            overrides > 0,
            entity
                .components
                .iter()
                .find(|c| c.ty.contains("Material"))
                .map(|c| c.ty.clone()),
        )),
        ui::tid(format!("studio.hierarchy.row.{i}")),
    ));
}

/// The Create menu (§6.5): Empty, the groups, then the project's prefabs. `prefix` goes before
/// every id (`new.` in a row's menu).
pub fn create_menu(world: &World, prefix: &str, prefabs: bool) -> Vec<MenuItem> {
    let list = if prefabs {
        prefab_paths(world)
    } else {
        Vec::new()
    };
    create_menu_items(prefix, prefabs, &list)
}

fn create_menu_items(prefix: &str, prefabs: bool, list: &[String]) -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = vec![
        MenuEntry::new(
            format!("{prefix}{}", Preset::Empty.id()),
            Preset::Empty.label(),
        )
        .into(),
    ];
    for (label, presets) in PRESET_GROUPS {
        let sub: Vec<MenuItem> = presets
            .iter()
            .map(|p| MenuEntry::new(format!("{prefix}{}", p.id()), p.label()).into())
            .collect();
        items.push(
            MenuEntry::new(format!("group.{label}"), label)
                .submenu(sub)
                .into(),
        );
    }
    if prefabs {
        let sub: Vec<MenuItem> = if list.is_empty() {
            vec![
                MenuEntry::new("none", "No prefabs in the project")
                    .disabled()
                    .into(),
            ]
        } else {
            list.iter()
                .map(|p| {
                    MenuEntry::new(format!("prefab:{p}"), crate::scene_model::pretty_name(p))
                        .shortcut(p.clone())
                        .into()
                })
                .collect()
        };
        items.push(MenuItem::Separator);
        items.push(
            MenuEntry::new("prefabs", "Prefab instance\u{2026}")
                .icon(Icon::Link)
                .submenu(sub)
                .into(),
        );
    }
    items
}

/// The project's prefabs and variants (but not the prefab shown).
fn prefab_paths(world: &World) -> Vec<String> {
    let studio = world.resource::<Studio>();
    let Some(session) = studio.session() else {
        return Vec::new();
    };
    let current = studio.scene.current.as_ref().and_then(|rel| {
        session
            .project()
            .asset_path_of(&session.project().root().join(rel))
            .map(|(_, p)| p)
    });
    let mut out: Vec<String> = session
        .with_library(|lib| {
            lib.files()
                .iter()
                .filter(|(_, i)| i.kind.as_str() == "Prefab")
                .map(|(p, _)| p.clone())
                .collect()
        })
        .unwrap_or_default();
    out.retain(|p| Some(p) != current.as_ref());
    out.sort();
    out
}

fn menu_for(
    chain: Option<&[prism_scene::resolve::Link]>,
    inside: bool,
    has_overrides: bool,
    material: Option<String>,
) -> Vec<MenuItem> {
    let create = create_menu_items("new.", false, &[]);
    let mut items: Vec<MenuItem> = vec![
        MenuEntry::new("rename", "Rename")
            .icon(Icon::Edit)
            .shortcut("F2")
            .into(),
        MenuEntry::new("duplicate", "Duplicate")
            .icon(Icon::Copy)
            .shortcut("\u{2318}D")
            .into(),
        MenuEntry::new(
            "delete",
            if inside {
                "Remove from the instance"
            } else {
                "Delete"
            },
        )
        .icon(Icon::Trash)
        .shortcut("\u{232b}")
        .into(),
        MenuItem::Separator,
        MenuEntry::new("create", "Create child")
            .icon(Icon::Plus)
            .submenu(create)
            .into(),
    ];
    if chain.is_none() && !inside {
        items.push(MenuItem::Separator);
        items.push(
            MenuEntry::new("make_prefab", "Make prefab from selection")
                .icon(Icon::Group)
                .into(),
        );
    }
    // An instance: open its prefab, put its overrides back or down the chain.
    if let Some(chain) = chain {
        items.push(MenuItem::Separator);
        if let Some(top) = chain.last() {
            items.push(
                MenuEntry::new(format!("open:{}", top.path), "Open prefab")
                    .icon(Icon::ExternalLink)
                    .into(),
            );
            items
                .push(MenuEntry::new(format!("reveal:{}", top.path), "Select prefab asset").into());
        }
        if let Some(ty) = material {
            items.push(MenuEntry::new(format!("unique:{ty}"), "Make unique").into());
        }
        items.push(MenuEntry::new("unpack", "Unpack prefab").into());
        if has_overrides {
            let apply: Vec<MenuItem> = chain
                .iter()
                .enumerate()
                .rev()
                .map(|(n, l)| {
                    let role = if n == 0 { "prefab" } else { "variant" };
                    MenuEntry::new(
                        format!("apply:{}", l.path),
                        format!("{} ({role})", crate::details_ui::link_name(l)),
                    )
                    .into()
                })
                .collect();
            items.push(
                MenuEntry::new("apply", "Apply all overrides to")
                    .icon(Icon::Save)
                    .submenu(apply)
                    .into(),
            );
            items.push(
                MenuEntry::new("revert_all", "Revert all overrides")
                    .icon(Icon::Reset)
                    .into(),
            );
        }
    }
    items
}

fn set_text(world: &mut World, e: Entity, s: &str) {
    if let Some(mut t) = world.get_mut::<Text>(e)
        && t.0 != s
    {
        t.0 = s.to_string();
    }
    if let Some(mut el) = world.get_mut::<Ellipsis>(e) {
        el.set(s);
    }
}

fn set_icon(world: &mut World, theme: &PrismTheme, e: Entity, icon: Icon, color: ThemeToken) {
    if let Some(mut t) = world.get_mut::<Text>(e) {
        let g = icon.glyph().to_string();
        if t.0 != g {
            t.0 = g;
        }
    }
    if let Some(mut c) = world.get_mut::<TextColor>(e) {
        c.0 = theme.color(color);
    }
}

// ---- pointer ----------------------------------------------------------------------------------

/// The cell that shows the entity `id` now (what the scripted check presses and drags).
pub(crate) fn cell_of(world: &mut World, id: &str) -> Option<Entity> {
    let cells: Vec<(Entity, usize)> = world
        .query::<(Entity, &HCell)>()
        .iter(world)
        .map(|(e, c)| (e, c.index))
        .collect();
    let studio = world.resource::<Studio>();
    let st = &studio.scene;
    cells.into_iter().find_map(|(e, index)| {
        let row = st.rows.get(index)?;
        (st.scene.as_ref()?.entities.get(row.index)?.id == id).then_some(e)
    })
}

fn id_of(studio: &Studio, cell: &HCell) -> Option<String> {
    if studio.bound() {
        return None;
    }
    let st = &studio.scene;
    let row = st.rows.get(cell.index)?;
    Some(st.scene.as_ref()?.entities.get(row.index)?.id.clone())
}

fn modifiers(keys: &ButtonInput<KeyCode>) -> (bool, bool) {
    let extend = if cfg!(target_os = "macos") {
        keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight])
    } else {
        keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
    };
    (
        extend,
        keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
    )
}

type PartQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChildOf,
        Option<&'static HChevron>,
        Option<&'static HEye>,
        Option<&'static HLock>,
    ),
>;

fn on_click(
    ev: On<PointerClick>,
    cells: Query<&HCell>,
    parts: PartQuery,
    studio: Res<Studio>,
    keys: Res<ButtonInput<KeyCode>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let target = ev.event_target();
    if studio.bound() {
        // play mode: the rows are the running world's
        let live = |cell: &HCell| studio.play_view.live_rows.get(cell.index).map(|r| r.id);
        if let Ok((parent, chevron, _, _)) = parts.get(target)
            && let Ok(cell) = cells.get(parent.parent())
        {
            if chevron.is_some()
                && let Some(id) = live(cell)
            {
                out.write(StudioCommand::Live(LiveCmd::Toggle(id)));
            }
            return;
        }
        if let Ok(cell) = cells.get(target)
            && let Some(id) = live(cell)
        {
            out.write(StudioCommand::Live(LiveCmd::Select(Some(id))));
        }
        return;
    }
    if let Ok((parent, chevron, eye, lock)) = parts.get(target)
        && let Ok(cell) = cells.get(parent.parent())
        && let Some(id) = id_of(&studio, cell)
    {
        let entity = studio.scene.scene.as_ref().and_then(|s| s.get(&id));
        if chevron.is_some() {
            out.write(cmd(SceneCmd::Toggle(id)));
        } else if eye.is_some() {
            let hidden = entity.is_some_and(|e| e.is_hidden());
            out.write(cmd(SceneCmd::SetHidden {
                id,
                hidden: !hidden,
            }));
        } else if lock.is_some() {
            let locked = entity.is_some_and(|e| e.locked);
            out.write(cmd(SceneCmd::SetLocked {
                id,
                locked: !locked,
            }));
        }
        return;
    }
    let Ok(cell) = cells.get(target) else { return };
    let Some(id) = id_of(&studio, cell) else {
        return;
    };
    if ev.count >= 2 {
        out.write(cmd(SceneCmd::BeginRename(id)));
    } else {
        let (extend, range) = modifiers(&keys);
        out.write(cmd(SceneCmd::Select { id, extend, range }));
    }
}

/// A secondary press selects the row it is on, so the context menu acts on it.
fn on_press(
    ev: On<PointerPress>,
    cells: Query<&HCell>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Secondary {
        return;
    }
    let Ok(cell) = cells.get(ev.event_target()) else {
        return;
    };
    if let Some(id) = id_of(&studio, cell)
        && !studio.scene.is_selected(&id)
    {
        out.write(cmd(SceneCmd::Select {
            id,
            extend: false,
            range: false,
        }));
    }
}

fn on_menu_chosen(
    ev: On<MenuChosen>,
    cells: Query<&HCell>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(cell) = cells.get(ev.entity) else {
        return;
    };
    let Some(id) = id_of(&studio, cell) else {
        return;
    };
    let command = match ev.id.as_ref() {
        "rename" => SceneCmd::BeginRename(id),
        "duplicate" => SceneCmd::Duplicate,
        "delete" => SceneCmd::Delete,
        "unpack" => SceneCmd::Unpack(id),
        "make_prefab" => SceneCmd::MakePrefab,
        "revert_all" => SceneCmd::Revert {
            id,
            what: prism_studio_core::instance::Revert::All,
        },
        other => {
            if let Some(path) = other.strip_prefix("open:") {
                SceneCmd::OpenPrefab(path.to_string())
            } else if let Some(path) = other.strip_prefix("reveal:") {
                out.write(StudioCommand::Assets(crate::browser::AssetCmd::Reveal(
                    path.to_string(),
                )));
                return;
            } else if let Some(comp) = other.strip_prefix("unique:") {
                SceneCmd::MakeUnique {
                    id,
                    comp: comp.to_string(),
                }
            } else if let Some(link) = other.strip_prefix("apply:") {
                SceneCmd::Apply {
                    id,
                    scope: prism_studio_core::instance::Scope::All,
                    link: link.to_string(),
                }
            } else {
                match other.strip_prefix("new.").and_then(Preset::from_id) {
                    Some(preset) => SceneCmd::Create {
                        preset,
                        parent: Some(id),
                    },
                    None => return,
                }
            }
        }
    };
    out.write(cmd(command));
}

/// A pressed row that has moved past [`crate::drag::DRAG_THRESHOLD`] is dragged: its payload and
/// its ghost start here, never on the press (a click that jitters is a click), and the ghost
/// follows the pointer after.
#[allow(clippy::too_many_arguments)]
fn on_drag(
    ev: On<PointerDrag>,
    cells: Query<&HCell>,
    mut studio: ResMut<Studio>,
    mut ghost: ResMut<HGhost>,
    theme: Res<PrismTheme>,
    scale: Res<UiScale>,
    mut nodes: Query<&mut Node>,
    mut commands: Commands,
) {
    let k = scale.0.max(0.01);
    if let Some(g) = ghost.0 {
        if let Ok(mut n) = nodes.get_mut(g) {
            n.left = Val::Px(ev.pointer.position.x / k + 12.0);
            n.top = Val::Px(ev.pointer.position.y / k + 12.0);
        }
        return;
    }
    if ev.button != PointerButton::Primary
        || studio.scene.drag.is_some()
        || !crate::drag::is_drag(ev.distance / k)
    {
        return;
    }
    let Ok(cell) = cells.get(ev.event_target()) else {
        return;
    };
    let Some(id) = id_of(&studio, cell) else {
        return;
    };
    let label = studio
        .scene
        .scene
        .as_ref()
        .and_then(|s| s.get(&id))
        .map(|e| e.name.clone())
        .unwrap_or_default();
    studio.bypass_change_detection().scene.drag = Some(id);
    let e = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(ev.pointer.position.x / k + 12.0),
                top: Val::Px(ev.pointer.position.y / k + 12.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_FLOAT)),
            BorderColor::all(theme.color(token::ACCENT_TOOLS)),
            GlobalZIndex(layer::DIALOG),
            inert(),
            ui::tid("studio.hierarchy.ghost"),
        ))
        .id();
    commands.spawn((
        Text::new(label),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        inert(),
        ChildOf(e),
    ));
    ghost.0 = Some(e);
}

fn on_drag_end(
    _ev: On<PointerDragEnd>,
    mut studio: ResMut<Studio>,
    mut ghost: ResMut<HGhost>,
    mut commands: Commands,
) {
    if studio.scene.drag.is_some() {
        studio.bypass_change_detection().scene.drag = None;
    }
    if let Some(g) = ghost.0.take() {
        commands.entity(g).despawn();
    }
}

fn on_drag_enter(
    ev: On<PointerDragEnter>,
    cells: Query<&HCell>,
    mut colors: Query<&mut BackgroundColor>,
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
) {
    let Ok(cell) = cells.get(ev.event_target()) else {
        return;
    };
    let Some(id) = id_of(&studio, cell) else {
        return;
    };
    // a row lights up only when it takes the drag (§6.9: a target that cannot is not lit)
    if studio
        .drop_plan(&Target::Row(id))
        .is_some_and(|plan| plan.is_ok())
        && let Ok(mut bg) = colors.get_mut(ev.event_target())
    {
        bg.0 = theme.color_a(token::ACCENT_TOOLS, 0.4);
    }
}

fn on_drag_leave(
    ev: On<PointerDragLeave>,
    cells: Query<&HCell>,
    mut lists: Query<&mut HList>,
    mut colors: Query<&mut BackgroundColor>,
) {
    if cells.get(ev.event_target()).is_err() {
        return;
    }
    if let Ok(mut bg) = colors.get_mut(ev.event_target()) {
        bg.0 = Color::NONE;
    }
    // The cells fill again, so the selection colour comes back.
    for mut l in &mut lists {
        l.filled = None;
    }
}

/// What dropping the drag on `target` (a row, or `None` for the empty area) does.
pub fn drop_commands(studio: &Studio, target: Option<&str>) -> Vec<StudioCommand> {
    let t = match target {
        Some(id) => Target::Row(id.to_string()),
        None => Target::Root,
    };
    studio
        .drop_plan(&t)
        .and_then(Result::ok)
        .unwrap_or_default()
}

fn on_drop(
    mut ev: On<PointerDragDrop>,
    cells: Query<&HCell>,
    lists: Query<(), With<HList>>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
    mut commands: Commands,
) {
    let target = ev.event_target();
    let id = if let Ok(cell) = cells.get(target) {
        // a drop on a row is that row's: it does not go on up to the list (the root)
        ev.propagate(false);
        match id_of(&studio, cell) {
            Some(id) => Some(id),
            None => return,
        }
    } else if lists.get(target).is_ok() {
        None
    } else {
        return;
    };
    let t = match &id {
        Some(id) => Target::Row(id.clone()),
        None => Target::Root,
    };
    match studio.drop_plan(&t) {
        Some(Ok(cmds)) => {
            for c in cmds {
                out.write(c);
            }
        }
        Some(Err(why)) => {
            commands.queue(move |w: &mut World| {
                crate::toasts::show(
                    w,
                    bevy_prism::inspector::widgets::kit::toast::ShowToast::warning(
                        "Cannot drop here",
                        why,
                    ),
                )
            });
        }
        None => {}
    }
}

fn on_search(
    ev: On<SearchChanged>,
    fields: Query<(), With<HSearch>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if fields.get(ev.entity).is_ok() {
        out.write(cmd(SceneCmd::Search(ev.text.clone())));
    }
}

// ---- the menu buttons -------------------------------------------------------------------------

fn on_menu_button(
    ev: On<Activate>,
    buttons: Query<(&MenuButton, Option<&details_ui::ApplyScope>)>,
    picks: Query<&crate::refs::RefPick>,
    mut commands: Commands,
) {
    let Ok((kind, scope)) = buttons.get(ev.entity) else {
        return;
    };
    let (kind, scope) = (*kind, scope.cloned());
    let pick = picks.get(ev.entity).ok().cloned();
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        if kind == MenuButton::Add {
            crate::add_dialog::open(w, target);
            return;
        }
        let (items, search) = match kind {
            MenuButton::Asset => (
                pick.as_ref()
                    .map_or_else(Vec::new, |p| crate::refs::menu(w, p.0)),
                true,
            ),
            MenuButton::Component => {
                let key = scope.and_then(|s| s.0).unwrap_or_default();
                (details_ui::component_menu(w, &key), false)
            }
            MenuButton::Entity => (details_ui::entity_menu(w), false),
            MenuButton::Add => (Vec::new(), false),
            MenuButton::Create => (create_menu(w, "", true), false),
            MenuButton::Apply => (details_ui::apply_menu(w), false),
            MenuButton::DataParent => (crate::data_ui::parent_menu(w), false),
            MenuButton::Source => (source_menu(w), false),
        };
        details_ui::open_below(w, target, items, search);
    });
}

fn on_menu_button_chosen(
    ev: On<MenuChosen>,
    buttons: Query<(&MenuButton, Option<&details_ui::ApplyScope>)>,
    picks: Query<&crate::refs::RefPick>,
    mut commands: Commands,
) {
    let Ok((kind, scope)) = buttons.get(ev.entity) else {
        return;
    };
    let (kind, scope) = (*kind, scope.cloned());
    let pick = picks.get(ev.entity).ok().cloned();
    let id = ev.id.to_string();
    commands.queue(move |w: &mut World| match kind {
        MenuButton::Asset => {
            if let Some(p) = pick {
                crate::refs::set(w, p.0, &id);
            }
        }
        MenuButton::Component => {
            let key = scope.and_then(|s| s.0).unwrap_or_default();
            details_ui::component_choice(w, &key, &id);
        }
        MenuButton::Entity => details_ui::entity_choice(w, &id),
        MenuButton::Create => {
            if let Some(preset) = Preset::from_id(&id) {
                w.write_message(cmd(SceneCmd::Create {
                    preset,
                    parent: None,
                }));
            } else if let Some(of) = id.strip_prefix("prefab:") {
                let at = w.resource::<Studio>().viewport.focus;
                w.write_message(cmd(SceneCmd::Instantiate {
                    of: of.to_string(),
                    parent: None,
                    at: (at.length() > 0.01).then(|| at.to_array()),
                }));
            }
        }
        MenuButton::Add => {
            if let Some((ty, value)) = details_ui::add_choice(w, &id) {
                details_ui::remember_add(w, &ty);
                // every selected entity that lacks it gets it, in one step (D1)
                let ids = w.resource::<Studio>().scene.selection.clone();
                w.write_message(cmd(SceneCmd::AddComponentTo { ids, ty, value }));
            }
        }
        MenuButton::Source => {
            w.write_message(StudioCommand::Live(LiveCmd::Source(if id == "document" {
                HierSource::Document
            } else {
                HierSource::Running
            })));
        }
        MenuButton::DataParent => {
            let parent = (id != crate::data_ui::NO_PARENT).then_some(id);
            w.write_message(StudioCommand::Data(crate::data_model::DataCmd::SetParent(
                parent,
            )));
        }
        MenuButton::Apply => {
            // The id of an entry is the asset path of the link.
            let Some(target) = w.resource::<Studio>().scene.primary().map(str::to_string) else {
                return;
            };
            let scope = match scope.and_then(|s| s.0) {
                Some(comp) => prism_studio_core::instance::Scope::Component(comp),
                None => prism_studio_core::instance::Scope::All,
            };
            w.write_message(cmd(SceneCmd::Apply {
                id: target,
                scope,
                link: id,
            }));
        }
    });
}

/// The `Source ▾` menu: the running world, or the scene document.
fn source_menu(world: &World) -> Vec<MenuItem> {
    let studio = world.resource::<Studio>();
    let doc = studio
        .scene
        .current
        .as_deref()
        .map_or("no scene open".to_string(), |c| {
            c.rsplit('/').next().unwrap_or(c).to_string()
        });
    vec![
        MenuEntry::new("running", "Running world").into(),
        MenuEntry::new("document", format!("Scene document · {doc}")).into(),
    ]
}

// ---- keys -------------------------------------------------------------------------------------

/// `F2`, `Delete` and `Cmd+D` on the Hierarchy page, when no text field has the focus.
pub fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    dock: Option<Res<crate::dock::DockState>>,
    studio: Res<Studio>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    let on = dock.is_some_and(|d| d.focused.as_deref() == Some(pages::HIERARCHY.id()));
    if !on || studio.scene.scene.is_none() || studio.bound() {
        return;
    }
    if focus
        .and_then(|f| f.get())
        .is_some_and(|e| editables.contains(e))
    {
        return;
    }
    let (command, _) = modifiers(&keys);
    if keys.just_pressed(KeyCode::F2) {
        if let Some(id) = studio.scene.primary() {
            out.write(cmd(SceneCmd::BeginRename(id.to_string())));
        }
    } else if keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace]) && !command {
        out.write(cmd(SceneCmd::Delete));
    } else if command && keys.just_pressed(KeyCode::KeyD) {
        out.write(cmd(SceneCmd::Duplicate));
    }
}

// ---- probes for the scripted check ------------------------------------------------------------

/// The ids of every entry (submenus included) of the context menu of the row showing `id`.
pub fn row_menu_ids(world: &mut World, id: &str) -> Vec<String> {
    fn walk(items: &[MenuItem], out: &mut Vec<String>) {
        for i in items {
            if let MenuItem::Entry(e) = i {
                out.push(e.id.to_string());
                walk(&e.submenu, out);
            }
        }
    }
    let cells: Vec<(Entity, usize)> = world
        .query::<(Entity, &HCell)>()
        .iter(world)
        .map(|(e, c)| (e, c.index))
        .collect();
    let mut out = Vec::new();
    for (e, index) in cells {
        let studio = world.resource::<Studio>();
        let shown = studio
            .scene
            .rows
            .get(index)
            .and_then(|r| studio.scene.scene.as_ref()?.entities.get(r.index))
            .is_some_and(|x| x.id == id);
        if shown && let Some(m) = world.get::<ContextMenu>(e) {
            walk(&m.0, &mut out);
        }
    }
    out
}

/// The inline rename field of a row, if one is shown, with whether it has the focus.
pub fn rename_field(world: &mut World) -> Option<(Entity, bool)> {
    let focus = world.get_resource::<InputFocus>().and_then(|f| f.get());
    let wanted = world.resource::<Studio>().scene.renaming.clone();
    world
        .query::<(Entity, &RowRename)>()
        .iter(world)
        .find(|(_, r)| !r.done && wanted.as_deref().is_none_or(|w| w == r.id))
        .map(|(e, _)| (e, focus == Some(e)))
}
