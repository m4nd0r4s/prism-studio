//! The Assets toolbar (UX1b): one row, `New ▾`, the path, search, `Type ▾`, the thumbnail size, the
//! grid and list switch, undo and redo.
//!
//! In a panel narrower than [`NARROW_W`] (Assets docked at a side) the same controls fold: row one
//! holds `+`, the search field, a filter button and `⋯`; row two holds the path with undo and
//! redo. The `⋯` menu has the grid and list switch and the thumbnail sizes (what the slider was).
//! Nothing is cut and nothing is removed; the controls are the same entities in both shapes (the
//! search field keeps its text and its focus), moved between the rows by [`layout`].
//!
//! Where each control of the old toolbar went:
//!
//! | Before | Now |
//! |---|---|
//! | Folder, Material, Scene, Prefab, Script, Input map, Graph, Post buttons | `New ▾` menu |
//! | `Data ▾` (the types of the registry, searchable) | `New ▾` ▸ *Data asset…* (the same searchable list) |
//! | `More ▾` (VFX, UI document, Style sheet) | `New ▾` menu |
//! | the kind chips (*All*, one per kind, multi-select) | `Type ▾` menu (the same toggles, the menu stays open) |
//! | the breadcrumb | the same, between `New` and the search field |
//! | undo, redo | the same icon buttons, right of the breadcrumb |
//! | the search field | the same field, shorter hint |
//! | grid, list | the same switch |
//! | the thumbnail slider (with a stray `92.000` readout) | the same slider without the readout; sizes in the `⋯` menu when narrow |

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, token};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, MenuChosen, MenuEntry, MenuItem, Tooltip, spawn_search_field,
};

use crate::assets_ui::{BrowserSearch, DropDir, Region, ThumbSlider, region};
use crate::browser::{
    AssetCmd, BRevs, Browser, Mode, NewKind, THUMB_MAX, THUMB_MIN, kind_icon, kind_label,
};
use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::ui;

/// Below this width the toolbar folds (Assets at a side), logical px.
pub const NARROW_W: f32 = 560.0;
/// The width back above which it unfolds: a little more, so a panel at the edge does not flap.
const WIDE_W: f32 = 580.0;
const SLIDER_W: f32 = 84.0;
const SLIDER_H: f32 = 22.0;

/// The entities of a toolbar.
#[derive(Component, Clone, Copy, Debug)]
pub struct Bar {
    a: Entity,
    b: Entity,
    new: Entity,
    crumbs: Entity,
    search: Entity,
    kinds: Entity,
    modes: Entity,
}

/// The `New ▾` button.
#[derive(Component)]
pub struct NewButton;

/// The `Type ▾` button.
#[derive(Component)]
pub struct TypeButton;

/// The `⋯` button of the folded toolbar.
#[derive(Component)]
pub struct ViewButton;

/// A Type menu that must open again after a toggle (the person is probably about to flip another).
#[derive(Resource, Default)]
pub struct ReopenType(Option<u8>);

fn cmd(c: AssetCmd) -> StudioCommand {
    StudioCommand::Assets(c)
}

/// Registers the observers and the systems.
pub fn plugin(app: &mut App) {
    app.init_resource::<ReopenType>()
        .add_observer(on_menu_button)
        .add_observer(on_chosen)
        .add_systems(Update, (tune_slider, tune_search, reopen_type));
}

/// Builds the toolbar into `root`.
pub fn build(world: &mut World, root: Entity, revs: BRevs) {
    let bar = world
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                row_gap: Val::Px(6.0),
                min_width: Val::Px(0.0),
                ..default()
            },
            (ui::tid("studio.assets.bar"), Name::new("studio.assets.bar")),
            ChildOf(root),
        ))
        .id();
    let row = |world: &mut World, id: &'static str| {
        world
            .spawn((
                Node {
                    column_gap: Val::Px(8.0),
                    align_items: AlignItems::Center,
                    min_width: Val::Px(0.0),
                    ..default()
                },
                (ui::tid(id), Name::new(id)),
                ChildOf(bar),
            ))
            .id()
    };
    let a = row(world, "studio.assets.bar.a");
    let b = row(world, "studio.assets.bar.b");
    if let Some(mut n) = world.get_mut::<Node>(b) {
        n.display = Display::None;
    }
    let (new, search) = ui::build(world, |c, theme| {
        let new = menu_button(c, theme, a, "studio.assets.new", "New", Some(Icon::Plus));
        c.entity(new).insert((
            NewButton,
            Tooltip::new("New folder, scene, material, script... in this folder"),
        ));
        let search = spawn_search_field(c, theme, a, "studio.assets.search", "Search assets");
        c.entity(search)
            .insert((BrowserSearch, Name::new("studio.assets.search")));
        c.queue(move |w: &mut World| {
            if let Some(mut f) =
                w.get_mut::<bevy_prism::inspector::widgets::kit::SearchField>(search)
            {
                f.slash = true;
            }
            if let Some(mut n) = w.get_mut::<Node>(search) {
                n.min_width = Val::Px(120.0);
                n.overflow = Overflow::clip();
            }
        });
        (new, search)
    });
    let holder =
        |world: &mut World, parent: Entity, node: Node| world.spawn((node, ChildOf(parent))).id();
    let crumbs = holder(
        world,
        a,
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            overflow: Overflow::clip(),
            ..default()
        },
    );
    world.entity_mut(crumbs).insert((
        ui::tid("studio.assets.crumbs"),
        Name::new("studio.assets.crumbs"),
    ));
    let kinds = holder(
        world,
        a,
        Node {
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            ..default()
        },
    );
    let modes = holder(
        world,
        a,
        Node {
            flex_shrink: 0.0,
            column_gap: Val::Px(2.0),
            align_items: AlignItems::Center,
            ..default()
        },
    );
    world.entity_mut(bar).insert(Bar {
        a,
        b,
        new,
        crumbs,
        search,
        kinds,
        modes,
    });
    region(world, root, Region::Crumbs, crumbs, revs);
    region(world, root, Region::Chips, kinds, revs);
    region(world, root, Region::Modes, modes, revs);
    order(world, bar, false);
}

/// A secondary button with a chevron after the label: it opens a menu.
fn menu_button(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    id: &'static str,
    label: &str,
    icon: Option<Icon>,
) -> Entity {
    let b = ui::button(
        c,
        theme,
        parent,
        id,
        label,
        icon,
        None,
        ButtonKind::Secondary,
        cmd(AssetCmd::NewFolder),
        true,
    );
    c.entity(b)
        .remove::<ui::StudioButton>()
        .insert(Name::new(id));
    c.spawn((
        Text::new(Icon::ChevronDown.glyph().to_string()),
        theme.icon(11.0),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        bevy_prism::inspector::widgets::kit::common::inert(),
        ChildOf(b),
    ));
    b
}

/// Puts the controls in the rows of the shape: one row, or two when folded.
fn order(world: &mut World, bar: Entity, narrow: bool) {
    let Some(b) = world.get::<Bar>(bar).copied() else {
        return;
    };
    let (row_a, row_b): (Vec<Entity>, Vec<Entity>) = if narrow {
        (vec![b.new, b.search, b.kinds, b.modes], vec![b.crumbs])
    } else {
        (vec![b.new, b.crumbs, b.search, b.kinds, b.modes], vec![])
    };
    world.entity_mut(b.a).replace_children(&row_a);
    world.entity_mut(b.b).replace_children(&row_b);
    if let Some(mut n) = world.get_mut::<Node>(b.b) {
        n.display = if narrow { Display::Flex } else { Display::None };
    }
    // the search field takes what is left in the folded shape, a fixed share in the wide one
    if let Some(mut n) = world.get_mut::<Node>(b.search) {
        n.flex_grow = if narrow { 1.0 } else { 0.0 };
        // (a flex basis wins over the width: the wide shape has a fixed width, the folded one grows)
        n.flex_basis = if narrow { Val::Px(0.0) } else { Val::Auto };
        n.width = if narrow { Val::Auto } else { Val::Px(250.0) };
        n.flex_shrink = 1.0;
    }
}

/// Folds or unfolds the toolbar when the panel's width crosses [`NARROW_W`]. Runs every frame the
/// page shows; does nothing while the shape is right.
pub fn layout(world: &mut World) {
    let bars: Vec<(Entity, f32)> = world
        .query::<(Entity, &Bar, &ComputedNode)>()
        .iter(world)
        .map(|(e, _, c)| (e, c.size.x * c.inverse_scale_factor))
        .collect();
    for (bar, width) in bars {
        if width <= 1.0 {
            continue;
        }
        let narrow = world.resource::<Studio>().browser.narrow;
        let now = if narrow {
            width < WIDE_W
        } else {
            width < NARROW_W
        };
        if now == narrow {
            continue;
        }
        {
            let mut s = world.resource_mut::<Studio>();
            s.browser.narrow = now;
            s.browser.revs.chips += 1;
            s.browser.revs.modes += 1;
        }
        order(world, bar, now);
    }
}

// ---- the regions ------------------------------------------------------------------------------

/// The breadcrumb, then undo and redo.
pub fn build_crumbs(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let b = &studio.browser;
    // The path takes the free space and clips.
    let trail = c
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                column_gap: Val::Px(2.0),
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
            Tooltip::new(format!(
                "{} assets in the project. Select one to see what it uses and what uses it. Drag assets onto a folder to move them; every file that points at them is rewritten.",
                b.total
            )),
            ChildOf(parent),
        ))
        .id();
    let mut acc = String::new();
    let mut segs: Vec<(String, String)> = vec![(String::new(), "assets".into())];
    for seg in b.dir.split('/').filter(|s| !s.is_empty()) {
        acc = if acc.is_empty() {
            seg.to_string()
        } else {
            format!("{acc}/{seg}")
        };
        segs.push((acc.clone(), seg.to_string()));
    }
    let last = segs.len() - 1;
    for (i, (path, name)) in segs.into_iter().enumerate() {
        if i > 0 {
            ui::icon(
                c,
                theme,
                trail,
                Icon::ChevronRight,
                10.0,
                token::TEXT_TERTIARY,
            );
        }
        let seg = ui::clickable_row(
            c,
            theme,
            trail,
            Node {
                padding: UiRect::axes(Val::Px(5.0), Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                flex_shrink: 0.0,
                ..default()
            },
            cmd(AssetCmd::GoTo(path.clone())),
        );
        c.entity(seg)
            .insert((DropDir(path), ui::tid(format!("studio.assets.crumb.{i}"))));
        ui::label(
            c,
            theme,
            seg,
            if i == last {
                TextRole::SmallStrong
            } else {
                TextRole::Small
            },
            if i == last {
                token::TEXT_PRIMARY
            } else {
                token::TEXT_SECONDARY
            },
            name,
        );
    }
    if b.flat {
        let what = match (b.query.trim().is_empty(), b.kinds.is_empty()) {
            (false, _) => format!("{} found", b.rows.len()),
            _ => format!("{} shown", b.rows.len()),
        };
        ui::label(
            c,
            theme,
            trail,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("· {what}"),
        );
    }
    // undo and redo
    let s = studio.session();
    let undo = s.and_then(|s| s.project_undo().undo_label().map(str::to_string));
    let redo = s.and_then(|s| s.project_undo().redo_label().map(str::to_string));
    for (icon, id, label, command) in [
        (Icon::Undo, "studio.assets.undo", undo, AssetCmd::Undo),
        (Icon::Redo, "studio.assets.redo", redo, AssetCmd::Redo),
    ] {
        let enabled = label.is_some();
        let btn = ui::button(
            c,
            theme,
            parent,
            id,
            "",
            Some(icon),
            None,
            ButtonKind::Ghost,
            cmd(command),
            enabled,
        );
        let name = if id.ends_with("undo") { "Undo" } else { "Redo" };
        c.entity(btn).insert(Tooltip::new(match &label {
            Some(l) => format!("{name} {l}"),
            None => format!("Nothing to {}", name.to_lowercase()),
        }));
    }
}

/// The `Type ▾` button (a filter icon when folded). It names the filter while one is on.
pub fn build_kinds(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let b = &studio.browser;
    let label = match b.kinds.len() {
        0 => "Type".to_string(),
        1 => b
            .counts
            .iter()
            .find(|(k, _)| b.kind_on(k))
            .map_or("Type".to_string(), |(k, _)| kind_label(k).to_string()),
        n => format!("Type · {n}"),
    };
    let (text, icon) = if b.narrow {
        ("", Some(Icon::Filter))
    } else {
        (label.as_str(), None)
    };
    let btn = menu_button(c, theme, parent, "studio.assets.type", text, icon);
    c.entity(btn)
        .insert((TypeButton, Tooltip::new("Show only some types of asset")));
}

/// The grid and list switch and the thumbnail size: a slider, or `⋯` when folded.
pub fn build_modes(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let mode = studio.browser.mode;
    if studio.browser.narrow {
        let more = ui::button(
            c,
            theme,
            parent,
            "studio.assets.view",
            "",
            Some(Icon::More),
            None,
            ButtonKind::Ghost,
            cmd(AssetCmd::NewFolder),
            true,
        );
        c.entity(more).remove::<ui::StudioButton>().insert((
            ViewButton,
            Name::new("studio.assets.view"),
            Tooltip::new("Grid or list, thumbnail size"),
        ));
        return;
    }
    for (m, icon, id, tip) in [
        (Mode::Grid, Icon::Grid, "studio.assets.grid", "Grid"),
        (Mode::List, Icon::List, "studio.assets.list", "List"),
    ] {
        let b = ui::button(
            c,
            theme,
            parent,
            id,
            "",
            Some(icon),
            None,
            if mode == m {
                ButtonKind::Secondary
            } else {
                ButtonKind::Ghost
            },
            cmd(AssetCmd::SetMode(m)),
            true,
        );
        c.entity(b).insert((Tooltip::new(tip), Name::new(id)));
    }
    // the size of the thumbnails (its number is hidden: `tune_slider`)
    let slider = bevy_prism::inspector::widgets::controls::slider(
        c,
        parent,
        THUMB_MIN,
        THUMB_MAX,
        studio.browser.thumb_size(),
    )
    .id();
    c.entity(slider).insert((
        ThumbSlider,
        crate::fields::StudioSlider,
        Tooltip::new("Thumbnail size"),
        ui::tid("studio.assets.thumb_size"),
        Name::new("studio.assets.thumb_size"),
    ));
}

/// The slider's template (a row-high bar that grows) is applied after the node given here, so the
/// size is set once it is there. The slider shows its value as text (`92.000`), which here is only
/// noise: the text is hidden, the bar stays.
fn tune_slider(
    mut sliders: Query<(Entity, &mut Node), With<ThumbSlider>>,
    kids: Query<&Children>,
    mut texts: Query<&mut Visibility, With<Text>>,
) {
    for (s, mut node) in &mut sliders {
        if node.width != Val::Px(SLIDER_W) || node.flex_grow != 0.0 {
            node.width = Val::Px(SLIDER_W);
            node.height = Val::Px(SLIDER_H);
            node.flex_grow = 0.0;
            node.flex_shrink = 0.0;
            node.margin = UiRect::left(Val::Px(6.0));
        }
        for e in kids.iter_descendants(s) {
            if let Ok(mut v) = texts.get_mut(e)
                && *v != Visibility::Hidden
            {
                *v = Visibility::Hidden;
            }
        }
    }
}

/// The placeholder says `Search assets` when the field has room for it and `Search` when it does
/// not (a panel at a side), so it never runs under the `/` hint.
fn tune_search(
    bars: Query<&Bar>,
    nodes: Query<&ComputedNode>,
    kids: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    for bar in &bars {
        let Ok(n) = nodes.get(bar.search) else {
            continue;
        };
        let width = n.size.x * n.inverse_scale_factor;
        if width <= 1.0 {
            continue;
        }
        let want = if width < 190.0 {
            "Search"
        } else {
            "Search assets"
        };
        for e in kids.iter_descendants(bar.search) {
            if let Ok(mut t) = texts.get_mut(e)
                && t.0.starts_with("Search")
                && t.0 != want
            {
                t.0 = want.to_string();
            }
        }
    }
}

// ---- the menus --------------------------------------------------------------------------------

fn new_items() -> Vec<MenuItem> {
    let e = |id: &str, label: &str, icon: Icon, hint: &str| -> MenuItem {
        let mut e = MenuEntry::new(id.to_string(), label.to_string()).icon(icon);
        if !hint.is_empty() {
            e = e.shortcut(hint);
        }
        e.into()
    };
    let typed = |k: NewKind, icon: Icon| -> MenuItem {
        e(
            &format!("new:{}", k.label()),
            k.label(),
            icon,
            &format!("{}/", k.folder()),
        )
    };
    vec![
        e("new:folder", "Folder", Icon::Folder, ""),
        MenuItem::Separator,
        e("new:scene", "Scene", Icon::Tree, ""),
        typed(NewKind::Prefab, Icon::Group),
        e("new:material", "Material", Icon::Materials, ""),
        e("new:graph", "Shader graph", Icon::Nodes, "materials/"),
        e("new:post", "Post-process graph", Icon::Nodes, "post/"),
        typed(NewKind::Vfx, Icon::Vfx),
        MenuItem::Separator,
        e("new:script", "Script", Icon::Code, "scripts/"),
        e("new:input", "Input map", Icon::Keyboard, "input/"),
        e("new:data", "Data asset…", Icon::Sliders, ""),
        typed(NewKind::Ui, Icon::Sliders),
        typed(NewKind::Style, Icon::Sliders),
    ]
}

fn type_items(b: &Browser) -> Vec<MenuItem> {
    let mut v: Vec<MenuItem> = vec![
        MenuEntry::new("kind:all", "All types")
            .shortcut(b.total.to_string())
            .checked(b.kinds.is_empty())
            .into(),
        MenuItem::Separator,
    ];
    for (k, n) in &b.counts {
        v.push(
            MenuEntry::new(format!("kind:{k}"), kind_label(k))
                .icon(kind_icon(k))
                .shortcut(n.to_string())
                .checked(b.kind_on(k))
                .into(),
        );
    }
    v
}

fn view_items(b: &Browser) -> Vec<MenuItem> {
    let size = b.thumb_size();
    let mut v: Vec<MenuItem> = vec![
        MenuEntry::new("view:grid", "Grid")
            .icon(Icon::Grid)
            .checked(b.mode == Mode::Grid)
            .into(),
        MenuEntry::new("view:list", "List")
            .icon(Icon::List)
            .checked(b.mode == Mode::List)
            .into(),
        MenuItem::Separator,
    ];
    let steps = [("Small", 56.0f32), ("Medium", 92.0), ("Large", 140.0)];
    let near = steps
        .iter()
        .min_by(|a, b2| (a.1 - size).abs().total_cmp(&(b2.1 - size).abs()))
        .map(|s| s.0);
    for (name, px) in steps {
        v.push(
            MenuEntry::new(format!("size:{px}"), format!("{name} thumbnails"))
                .checked(Some(name) == near)
                .into(),
        );
    }
    v
}

fn on_menu_button(
    ev: On<Activate>,
    new: Query<(), With<NewButton>>,
    kinds: Query<(), With<TypeButton>>,
    view: Query<(), With<ViewButton>>,
    mut commands: Commands,
) {
    let target = ev.entity;
    let which = if new.contains(target) {
        0
    } else if kinds.contains(target) {
        1
    } else if view.contains(target) {
        2
    } else {
        return;
    };
    commands.queue(move |w: &mut World| open(w, target, which));
}

fn open(w: &mut World, target: Entity, which: u8) {
    let items = {
        let b = &w.resource::<Studio>().browser;
        match which {
            0 => new_items(),
            1 => type_items(b),
            _ => view_items(b),
        }
    };
    // the menus of the controls at the right end the button's right edge: they stay in the panel
    if which == 0 {
        crate::details_ui::open_below(w, target, items, false);
    } else {
        crate::details_ui::open_below_end(w, target, items, false, 200.0);
    }
}

fn on_chosen(
    ev: On<MenuChosen>,
    new: Query<(), With<NewButton>>,
    kinds: Query<(), With<TypeButton>>,
    view: Query<(), With<ViewButton>>,
    mut out: MessageWriter<StudioCommand>,
    mut reopen: ResMut<ReopenType>,
    mut commands: Commands,
) {
    let id = ev.id.to_string();
    let target = ev.entity;
    if new.contains(target) {
        let c = match id.as_str() {
            "new:folder" => Some(AssetCmd::NewFolder),
            "new:scene" => Some(AssetCmd::NewScene),
            "new:material" => Some(AssetCmd::NewMaterial),
            "new:graph" => Some(AssetCmd::NewGraph),
            "new:post" => Some(AssetCmd::NewPostGraph),
            "new:script" => Some(AssetCmd::NewScript),
            "new:input" => Some(AssetCmd::NewInput),
            other => other
                .strip_prefix("new:")
                .and_then(|l| NewKind::ALL.iter().find(|k| k.label() == l))
                .map(|k| AssetCmd::NewTyped(*k)),
        };
        if let Some(c) = c {
            out.write(cmd(c));
        } else if id == "new:data" {
            // a data asset starts with its type: the registry's types, searchable
            commands.queue(move |w: &mut World| {
                let items = crate::data_ui::type_menu(w);
                crate::details_ui::open_below(w, target, items, true);
            });
        } else if !id.starts_with("new:") {
            // a type of that list (its entries are type paths)
            commands.queue(move |w: &mut World| {
                if let Some(ty) = crate::data_ui::type_choice(w, &id) {
                    w.write_message(cmd(AssetCmd::NewData(ty)));
                }
            });
        }
    } else if kinds.contains(target) {
        if id == "kind:all" {
            out.write(cmd(AssetCmd::ClearKinds));
        } else if let Some(k) = id.strip_prefix("kind:") {
            out.write(cmd(AssetCmd::ToggleKind(k.to_string())));
        }
        reopen.0 = Some(2);
    } else if view.contains(target) {
        match id.as_str() {
            "view:grid" => {
                out.write(cmd(AssetCmd::SetMode(Mode::Grid)));
            }
            "view:list" => {
                out.write(cmd(AssetCmd::SetMode(Mode::List)));
            }
            other => {
                if let Some(px) = other
                    .strip_prefix("size:")
                    .and_then(|p| p.parse::<f32>().ok())
                {
                    out.write(cmd(AssetCmd::SetThumb(px)));
                }
            }
        }
    }
}

/// Opens the Type menu again, with the new state, two frames after a toggle.
fn reopen_type(world: &mut World) {
    let Some(left) = world.resource_mut::<ReopenType>().0.take() else {
        return;
    };
    if left > 1 {
        world.resource_mut::<ReopenType>().0 = Some(left - 1);
        return;
    }
    let target = world
        .query_filtered::<Entity, With<TypeButton>>()
        .iter(world)
        .next();
    if let Some(t) = target {
        open(world, t, 1);
    }
}
