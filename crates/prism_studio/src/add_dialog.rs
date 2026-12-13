//! The **Add Component** dialog (I2): a search field on top, the components below in categories
//! (Transform / Core, Rendering, Physics, Game, Scripts, Prism, …, Engine collapsed), the recently
//! added ones first, one line of description each. It scrolls with the wheel (Prism's generic
//! menu did not), and the keyboard drives it: `↑` `↓` `PgUp` `PgDn` move, `⏎` adds and closes,
//! `⌘⏎` adds and stays open, `esc` closes.

use std::collections::HashSet;

use bevy::input::ButtonInput;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::events::{PointerClick, PointerPress};
use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use bevy::window::PrimaryWindow;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, layer, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::search::SearchField;
use bevy_prism::inspector::widgets::kit::tooltip::screen_rect;
use bevy_prism::inspector::widgets::kit::{SearchChanged, spawn_search_field};

use crate::commands::StudioCommand;
use crate::details_ui::{self, AddEntry, AddRecents};
use crate::model::Studio;
use crate::scene_model::SceneCmd;
use crate::ui;

const WIDTH: f32 = 400.0;
const ITEM_H: f32 = 28.0;
const HEAD_H: f32 = 26.0;
/// The categories, in the order they are listed. A category not here goes under `Engine`.
pub const ORDER: [&str; 10] = [
    "Transform / Core",
    "Rendering",
    "Physics",
    "Game",
    "Scripts",
    "Prism",
    "Audio",
    "UI",
    "Animation",
    "Engine",
];
/// The category collapsed until the user opens it (or searches).
pub const COLLAPSED: &str = "Engine";

/// What a designer reaches for in each crowded category; the rest of it (derived state, caches,
/// the editor's own widgets) is listed under `Engine`.
const COMMON: [(&str, &[&str]); 4] = [
    ("Transform / Core", &["Transform", "Name"]),
    (
        "Rendering",
        &[
            "Camera",
            "Camera2d",
            "Camera3d",
            "Projection",
            "Mesh2d",
            "Mesh3d",
            "MeshMaterial3d",
            "MeshMaterial2d",
            "Sprite",
            "Text2d",
            "PrimitiveMesh",
            "ShapeMesh",
            "Visibility",
            "RenderLayers",
            "DirectionalLight",
            "PointLight",
            "SpotLight",
            "AmbientLight",
            "RectLight",
            "EnvironmentMapLight",
            "Skybox",
            "DistanceFog",
            "VolumetricFog",
            "VolumetricLight",
            "FogVolume",
            "LightProbe",
            "IrradianceVolume",
            "ClusteredDecal",
            "NotShadowCaster",
            "NotShadowReceiver",
            "Bloom",
            "Tonemapping",
            "DepthOfField",
            "MotionBlur",
            "ChromaticAberration",
            "Vignette",
            "ColorGrading",
            "AutoExposure",
            "Exposure",
            "Msaa",
            "Fxaa",
            "Smaa",
            "TemporalAntiAliasing",
            "ScreenSpaceAmbientOcclusion",
            "ScreenSpaceReflections",
            "ContrastAdaptiveSharpening",
            "Hdr",
            "Wireframe",
            "WireframeColor",
            "Mesh3dWireframe",
            "Mesh2dWireframe",
            "Wireframe2d",
            "Skybox",
        ],
    ),
    (
        "UI",
        &[
            "Node",
            "Text",
            "TextFont",
            "TextColor",
            "TextLayout",
            "TextSpan",
            "BackgroundColor",
            "BorderColor",
            "BackgroundGradient",
            "ImageNode",
            "Outline",
            "BoxShadow",
            "ZIndex",
            "GlobalZIndex",
            "Label",
            "ScrollPosition",
            "TextShadow",
            "UiTransform",
        ],
    ),
    (
        "Audio",
        &["PlaybackSettings", "SpatialListener", "AudioPlayer"],
    ),
];

/// The group an entry is listed under, from the category D1 gave it.
pub fn group_of(e: &AddEntry) -> &'static str {
    let c = e.category.as_str();
    let group = match c {
        "Transform" | "Core" => "Transform / Core",
        "Rendering" | "Lighting" | "Studio" => "Rendering",
        "Physics" => "Physics",
        "Scripts" => "Scripts",
        "Prism" => "Prism",
        "Audio" => "Audio",
        "UI" => "UI",
        "Animation" => "Animation",
        _ if c.starts_with("Game") => "Game",
        _ if c.starts_with("bevy_") || ["Input", "Debug", "Scenes"].contains(&c) => "Engine",
        // a crate of the game's that is not the engine's
        _ if c.chars().next().is_some_and(char::is_lowercase) => "Game",
        _ => "Engine",
    };
    match COMMON.iter().find(|(g, _)| *g == group) {
        Some((_, common)) => {
            let base = e.short.split('<').next().unwrap_or(&e.short);
            if common.contains(&base) {
                group
            } else {
                "Engine"
            }
        }
        None => group,
    }
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// A category header (the name, how many it holds, whether it is folded).
    Head(String, usize, bool),
    /// An entry (an index into the dialog's entries) and whether it is a recent one.
    Item(usize),
}

/// The dialog while it is open.
struct Open {
    root: Entity,
    scrim: Entity,
    list: Entity,
    entries: Vec<AddEntry>,
    present: Vec<String>,
    query: String,
    rows: Vec<Row>,
    /// Index into `rows` of the highlighted one (always an `Item`).
    selected: usize,
    folded: HashSet<String>,
    dirty: bool,
    scroll_to: bool,
    restore: Option<Entity>,
}

/// The dialog's state.
#[derive(Resource, Default)]
pub struct AddDialog(Option<Open>);

impl AddDialog {
    /// Whether the dialog is open.
    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }
    /// The rows now listed (a check reads them).
    pub fn rows(&self) -> Vec<Row> {
        self.0.as_ref().map(|o| o.rows.clone()).unwrap_or_default()
    }
    /// The entry the highlight is on.
    pub fn highlighted(&self) -> Option<&AddEntry> {
        let o = self.0.as_ref()?;
        match o.rows.get(o.selected)? {
            Row::Item(i) => o.entries.get(*i),
            Row::Head(..) => None,
        }
    }
    /// The entry of a row.
    pub fn entry(&self, i: usize) -> Option<&AddEntry> {
        self.0.as_ref()?.entries.get(i)
    }
    /// The search text.
    pub fn query(&self) -> &str {
        self.0.as_ref().map_or("", |o| o.query.as_str())
    }
    /// The list's node (its scroll position tells whether it scrolled).
    pub fn list(&self) -> Option<Entity> {
        self.0.as_ref().map(|o| o.list)
    }
    /// The panel's node.
    pub fn root(&self) -> Option<Entity> {
        self.0.as_ref().map(|o| o.root)
    }
}

#[derive(Component)]
pub struct AddSearch;
#[derive(Component)]
struct AddScrim;
/// A row of the list: its index in `rows`.
#[derive(Component, Clone, Copy)]
struct AddRowCell(usize);

pub fn plugin(app: &mut App) {
    app.init_resource::<AddDialog>()
        .add_observer(on_search)
        .add_observer(on_click)
        .add_observer(on_scrim)
        .add_systems(Update, (keys, rebuild).chain());
}

/// Whether `e` matches every word of `query` (name, description, category).
fn matches(e: &AddEntry, query: &str) -> bool {
    let hay = format!(
        "{} {} {} {}",
        e.short,
        e.doc.as_deref().unwrap_or(""),
        group_of(e),
        e.path
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|w| hay.contains(&w.to_lowercase()))
}

/// The rows for `query`: with no query, the recent ones, then each category (the folded one shows
/// only its header); with one, the matches by how well the name fits, categories open.
pub fn rows_for(
    entries: &[AddEntry],
    recents: &[String],
    query: &str,
    folded: &HashSet<String>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    if query.trim().is_empty() {
        let recent: Vec<usize> = recents
            .iter()
            .filter_map(|r| entries.iter().position(|e| e.path == *r))
            .collect();
        if !recent.is_empty() {
            rows.push(Row::Head("Recent".into(), recent.len(), false));
            rows.extend(recent.into_iter().map(Row::Item));
        }
        for cat in ORDER {
            let mut idx: Vec<usize> = (0..entries.len())
                .filter(|i| group_of(&entries[*i]) == cat)
                .collect();
            if idx.is_empty() {
                continue;
            }
            idx.sort_by(|a, b| entries[*a].short.cmp(&entries[*b].short));
            let fold = folded.contains(cat);
            rows.push(Row::Head(cat.to_string(), idx.len(), fold));
            if !fold {
                rows.extend(idx.into_iter().map(Row::Item));
            }
        }
    } else {
        let q = query.trim().to_lowercase();
        let mut hits: Vec<usize> = (0..entries.len())
            .filter(|i| matches(&entries[*i], query))
            .collect();
        let rank = |i: usize| {
            let n = entries[i].short.to_lowercase();
            let cat = ORDER
                .iter()
                .position(|c| *c == group_of(&entries[i]))
                .unwrap_or(ORDER.len());
            (
                if n == q {
                    0
                } else if n.starts_with(&q) {
                    1
                } else if n.contains(&q) {
                    2
                } else {
                    3
                },
                cat,
            )
        };
        hits.sort_by(|a, b| (rank(*a), &entries[*a].short).cmp(&(rank(*b), &entries[*b].short)));
        if hits.is_empty() {
            return rows;
        }
        rows.push(Row::Head(
            format!("{} found", hits.len()),
            hits.len(),
            false,
        ));
        rows.extend(hits.into_iter().map(Row::Item));
    }
    rows
}

/// Opens the dialog under `target` (the `Add Component` button).
pub fn open(world: &mut World, target: Entity) {
    close(world);
    let rect = {
        let (Some(c), Some(t)) = (
            world.get::<ComputedNode>(target),
            world.get::<UiGlobalTransform>(target),
        ) else {
            return;
        };
        screen_rect(c, t)
    };
    let Some(theme) = world.get_resource::<PrismTheme>().cloned() else {
        return;
    };
    let window = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)
        .map_or(Vec2::new(1440.0, 900.0), |w| {
            Vec2::new(w.width(), w.height())
        });
    let present: Vec<String> = {
        let st = &world.resource::<Studio>().scene;
        st.scene
            .as_ref()
            .zip(st.primary())
            .and_then(|(s, id)| s.get(id))
            .map(|e| e.components.iter().map(|c| c.ty.clone()).collect())
            .unwrap_or_default()
    };
    let mut entries = details_ui::picker_entries(world);
    entries.retain(|e| !prism_scene::sdm::same_type(&e.path, "Disabled"));
    let restore = world.get_resource::<InputFocus>().and_then(InputFocus::get);

    let left = (rect.max.x - WIDTH).clamp(6.0, (window.x - WIDTH - 6.0).max(6.0));
    // below the button when there is room, else above it
    let below = window.y - rect.max.y - 14.0;
    let (top, height) = if below >= 320.0 || below >= rect.min.y - 14.0 {
        (rect.max.y + 4.0, below.clamp(200.0, 560.0))
    } else {
        let h = (rect.min.y - 14.0).clamp(200.0, 560.0);
        (rect.min.y - 4.0 - h, h)
    };

    let scrim = world
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(layer::MENU_SCRIM),
            AddScrim,
            ui::tid("studio.add.scrim"),
        ))
        .id();
    let root = world
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                top: Val::Px(top),
                width: Val::Px(WIDTH),
                height: Val::Px(height),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(6.0)),
                row_gap: Val::Px(4.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(9.0)),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_FLOAT)),
            BorderColor::all(theme.color(token::BORDER_DEFAULT)),
            GlobalZIndex(layer::MENU),
            ui::tid("studio.add"),
            Name::new("Add Component"),
        ))
        .id();
    let mut search_input = None;
    {
        let mut c = world.commands();
        let field = spawn_search_field(
            &mut c,
            &theme,
            root,
            "studio.add.search",
            "Search components…",
        );
        c.entity(field).insert(AddSearch);
        c.spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                overflow: Overflow::scroll_y(),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            bevy::ui_widgets::ScrollArea,
            ui::tid("studio.add.list"),
            ChildOf(root),
        ));
        c.spawn((
            Text::new(
                "\u{2191}\u{2193} choose    Enter add    Cmd+Enter add and stay    Esc close",
            ),
            theme.text(TextRole::Caption),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            inert(),
            ChildOf(root),
        ));
    }
    world.flush();
    // the list node is the child of root that holds the ScrollArea
    let list = world
        .get::<Children>(root)
        .and_then(|ch| {
            ch.iter()
                .find(|e| world.get::<bevy::ui_widgets::ScrollArea>(*e).is_some())
        })
        .unwrap_or(root);
    if let Some(field) = world
        .get::<Children>(root)
        .and_then(|ch| ch.iter().find(|e| world.get::<AddSearch>(*e).is_some()))
        && let Some(sf) = world.get::<SearchField>(field)
    {
        search_input = Some(sf.input);
    }
    if let Some(input) = search_input {
        world
            .resource_mut::<InputFocus>()
            .set(input, FocusCause::Navigated);
    }
    let mut folded = HashSet::new();
    folded.insert(COLLAPSED.to_string());
    let mut o = Open {
        root,
        scrim,
        list,
        entries,
        present,
        query: String::new(),
        rows: Vec::new(),
        selected: 0,
        folded,
        dirty: true,
        scroll_to: false,
        restore,
    };
    o.rows = rows_for(&o.entries, &recents(world), "", &o.folded);
    o.selected = first_item(&o.rows, &o.entries, &o.present);
    world.resource_mut::<AddDialog>().0 = Some(o);
}

fn recents(world: &World) -> Vec<String> {
    world
        .get_resource::<AddRecents>()
        .map(|r| r.0.clone())
        .unwrap_or_default()
}

/// The first row that can be chosen (an entry the selection lacks), else the first entry.
fn first_item(rows: &[Row], entries: &[AddEntry], present: &[String]) -> usize {
    let free = |r: &Row| match r {
        Row::Item(i) => !on_entity(present, &entries[*i]),
        Row::Head(..) => false,
    };
    rows.iter()
        .position(free)
        .or_else(|| rows.iter().position(|r| matches!(r, Row::Item(_))))
        .unwrap_or(0)
}

fn on_entity(present: &[String], e: &AddEntry) -> bool {
    present
        .iter()
        .any(|p| prism_scene::sdm::same_type(p, &e.path))
}

/// Closes the dialog.
pub fn close(world: &mut World) {
    let Some(o) = world.resource_mut::<AddDialog>().0.take() else {
        return;
    };
    for e in [o.root, o.scrim] {
        if let Ok(ec) = world.get_entity_mut(e) {
            ec.despawn();
        }
    }
    if let Some(f) = o.restore
        && world.get_entity(f).is_ok()
    {
        world
            .resource_mut::<InputFocus>()
            .set(f, FocusCause::Navigated);
    }
}

/// Whether the entry is on the entity already.
fn is_present(o: &Open, e: &AddEntry) -> bool {
    on_entity(&o.present, e)
}

/// Adds the highlighted entry (or the one at `row`) to the selection.
pub fn choose(world: &mut World, row: Option<usize>, keep_open: bool) {
    let Some((ty, value)) = ({
        let d = world.resource::<AddDialog>();
        let Some(o) = d.0.as_ref() else { return };
        match o.rows.get(row.unwrap_or(o.selected)) {
            Some(Row::Item(i)) if !is_present(o, &o.entries[*i]) => {
                let e = &o.entries[*i];
                Some((e.path.clone(), e.value.clone()))
            }
            _ => None,
        }
    }) else {
        return;
    };
    details_ui::remember_add(world, &ty);
    let ids = world.resource::<Studio>().scene.selection.clone();
    world.write_message(StudioCommand::Scene(SceneCmd::AddComponentTo {
        ids,
        ty: ty.clone(),
        value,
    }));
    if keep_open {
        let recents = recents(world);
        if let Some(o) = world.resource_mut::<AddDialog>().0.as_mut() {
            o.present.push(ty);
            o.rows = rows_for(&o.entries, &recents, &o.query, &o.folded);
            o.dirty = true;
        }
    } else {
        close(world);
    }
}

fn on_search(
    ev: On<SearchChanged>,
    fields: Query<(), With<AddSearch>>,
    mut d: ResMut<AddDialog>,
    recents: Option<Res<AddRecents>>,
) {
    if fields.get(ev.entity).is_err() {
        return;
    }
    let Some(o) = d.0.as_mut() else { return };
    if o.query == ev.text {
        return;
    }
    o.query = ev.text.clone();
    let r = recents.map(|r| r.0.clone()).unwrap_or_default();
    o.rows = rows_for(&o.entries, &r, &o.query, &o.folded);
    o.selected = first_item(&o.rows, &o.entries, &o.present);
    o.dirty = true;
    o.scroll_to = true;
}

fn on_scrim(ev: On<PointerPress>, scrims: Query<(), With<AddScrim>>, mut commands: Commands) {
    if scrims.get(ev.event_target()).is_ok() {
        commands.queue(|w: &mut World| close(w));
    }
}

fn on_click(
    ev: On<PointerClick>,
    cells: Query<&AddRowCell>,
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
) {
    let Ok(AddRowCell(row)) = cells.get(ev.event_target()) else {
        return;
    };
    let row = *row;
    let keep = keys.any_pressed([KeyCode::SuperLeft, KeyCode::ControlLeft]);
    commands.queue(move |w: &mut World| {
        let head = {
            let d = w.resource::<AddDialog>();
            d.0.as_ref().and_then(|o| match o.rows.get(row) {
                Some(Row::Head(n, ..)) => Some(n.clone()),
                _ => None,
            })
        };
        if let Some(name) = head {
            toggle(w, &name);
        } else {
            if let Some(o) = w.resource_mut::<AddDialog>().0.as_mut() {
                o.selected = row;
            }
            choose(w, Some(row), keep);
        }
    });
}

/// Folds or unfolds a category.
fn toggle(world: &mut World, name: &str) {
    let r = recents(world);
    if let Some(o) = world.resource_mut::<AddDialog>().0.as_mut() {
        if name == "Recent" || !o.query.trim().is_empty() {
            return;
        }
        if !o.folded.remove(name) {
            o.folded.insert(name.to_string());
        }
        o.rows = rows_for(&o.entries, &r, &o.query, &o.folded);
        o.selected = o.selected.min(o.rows.len().saturating_sub(1));
        o.dirty = true;
    }
}

fn keys(world: &mut World) {
    if !world.resource::<AddDialog>().is_open() {
        return;
    }
    let (down, up, pgdn, pgup, enter, esc, cmd) = {
        let k = world.resource::<ButtonInput<KeyCode>>();
        (
            k.just_pressed(KeyCode::ArrowDown),
            k.just_pressed(KeyCode::ArrowUp),
            k.just_pressed(KeyCode::PageDown),
            k.just_pressed(KeyCode::PageUp),
            k.just_pressed(KeyCode::Enter) || k.just_pressed(KeyCode::NumpadEnter),
            k.just_pressed(KeyCode::Escape),
            k.any_pressed([KeyCode::SuperLeft, KeyCode::ControlLeft]),
        )
    };
    if esc {
        close(world);
        return;
    }
    if enter {
        choose(world, None, cmd);
        return;
    }
    let step: isize = match (down, up, pgdn, pgup) {
        (true, ..) => 1,
        (_, true, ..) => -1,
        (_, _, true, _) => 8,
        (.., true) => -8,
        _ => return,
    };
    if let Some(o) = world.resource_mut::<AddDialog>().0.as_mut() {
        // the next Item in the direction; headers are skipped
        let items: Vec<usize> = o
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, Row::Item(i) if !on_entity(&o.present, &o.entries[*i])))
            .map(|(i, _)| i)
            .collect();
        if items.is_empty() {
            return;
        }
        let at = items.iter().position(|i| *i >= o.selected).unwrap_or(0) as isize;
        let to = (at + step).clamp(0, items.len() as isize - 1) as usize;
        o.selected = items[to];
        o.dirty = true;
        o.scroll_to = true;
    }
}

/// Where a row starts in the list (rows have fixed heights).
fn top_of(rows: &[Row], index: usize) -> f32 {
    rows.iter()
        .take(index)
        .map(|r| match r {
            Row::Head(..) => HEAD_H,
            Row::Item(_) => ITEM_H,
        })
        .sum()
}

fn rebuild(world: &mut World) {
    let Some((list, rows, entries, selected, present, query, scroll_to)) = ({
        let d = world.resource::<AddDialog>();
        d.0.as_ref().filter(|o| o.dirty).map(|o| {
            (
                o.list,
                o.rows.clone(),
                o.entries.clone(),
                o.selected,
                o.present.clone(),
                o.query.clone(),
                o.scroll_to,
            )
        })
    }) else {
        return;
    };
    let Some(theme) = world.get_resource::<PrismTheme>().cloned() else {
        return;
    };
    if let Some(ch) = world.get::<Children>(list) {
        let kids: Vec<Entity> = ch.iter().collect();
        for k in kids {
            if let Ok(e) = world.get_entity_mut(k) {
                e.despawn();
            }
        }
    }
    let mut c = world.commands();
    if rows.is_empty() {
        c.spawn((
            Node {
                padding: UiRect::all(Val::Px(12.0)),
                ..default()
            },
            Text::new(format!("No component matches \u{201c}{query}\u{201d}.")),
            theme.text(TextRole::Small),
            TextColor(theme.color(token::TEXT_TERTIARY)),
            ChildOf(list),
        ));
    }
    for (i, row) in rows.iter().enumerate() {
        match row {
            Row::Head(name, n, folded) => {
                let h = c
                    .spawn((
                        Node {
                            height: Val::Px(HEAD_H),
                            flex_shrink: 0.0,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(6.0),
                            padding: UiRect::horizontal(Val::Px(6.0)),
                            ..default()
                        },
                        AddRowCell(i),
                        ui::tid(format!("studio.add.head.{name}")),
                        ChildOf(list),
                    ))
                    .id();
                let arrow = if name == "Recent" || !query.trim().is_empty() {
                    None
                } else if *folded {
                    Some(Icon::ChevronRight)
                } else {
                    Some(Icon::ChevronDown)
                };
                if let Some(icon) = arrow {
                    c.spawn((
                        Text::new(icon.glyph().to_string()),
                        theme.icon(12.0),
                        TextColor(theme.color(token::TEXT_TERTIARY)),
                        inert(),
                        ChildOf(h),
                    ));
                }
                c.spawn((
                    Text::new(name.to_uppercase()),
                    theme.text(TextRole::CaptionStrong),
                    TextColor(theme.color(token::TEXT_TERTIARY)),
                    inert(),
                    ChildOf(h),
                ));
                if !query.trim().is_empty() && name.ends_with("found") {
                    // the count is in the name
                } else {
                    c.spawn((
                        Text::new(format!("{n}")),
                        theme.text(TextRole::Caption),
                        TextColor(theme.color(token::TEXT_TERTIARY)),
                        inert(),
                        ChildOf(h),
                    ));
                }
            }
            Row::Item(ix) => {
                let e = &entries[*ix];
                let on = present
                    .iter()
                    .any(|p| prism_scene::sdm::same_type(p, &e.path));
                let sel = i == selected;
                let row = c
                    .spawn((
                        Node {
                            height: Val::Px(ITEM_H),
                            flex_shrink: 0.0,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            padding: UiRect::horizontal(Val::Px(8.0)),
                            border_radius: BorderRadius::all(Val::Px(5.0)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BackgroundColor(if sel {
                            theme.color_a(token::ACCENT_TOOLS, 0.3)
                        } else {
                            Color::NONE
                        }),
                        AddRowCell(i),
                        ui::tid(format!("studio.add.item.{}", e.short)),
                        ChildOf(list),
                    ))
                    .id();
                let tone = if on {
                    token::TEXT_TERTIARY
                } else {
                    token::TEXT_PRIMARY
                };
                c.spawn((
                    Text::new(e.short.clone()),
                    theme.text(TextRole::Body),
                    TextColor(theme.color(tone)),
                    TextLayout {
                        linebreak: LineBreak::NoWrap,
                        ..default()
                    },
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    inert(),
                    ChildOf(row),
                ));
                let doc = if on {
                    "already on this entity".to_string()
                } else {
                    e.doc.clone().unwrap_or_default()
                };
                c.spawn((
                    Text::new(doc),
                    theme.text(TextRole::Caption),
                    TextColor(theme.color(token::TEXT_TERTIARY)),
                    TextLayout {
                        linebreak: LineBreak::NoWrap,
                        ..default()
                    },
                    Node {
                        flex_shrink: 1.0,
                        min_width: Val::Px(0.0),
                        ..default()
                    },
                    inert(),
                    ChildOf(row),
                ));
                if !query.trim().is_empty() {
                    c.spawn((
                        Text::new(group_of(e)),
                        theme.text(TextRole::Caption),
                        TextColor(theme.color(token::TEXT_TERTIARY)),
                        Node {
                            margin: UiRect::left(Val::Auto),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        inert(),
                        ChildOf(row),
                    ));
                }
            }
        }
    }
    world.flush();
    if scroll_to {
        // keep the highlighted row in view: the list is `height` tall, rows have fixed heights
        let top = top_of(&rows, selected);
        let view = world
            .get::<ComputedNode>(list)
            .map_or(400.0, |c| c.size().y * c.inverse_scale_factor());
        if let Some(mut sp) = world.get_mut::<ScrollPosition>(list) {
            if top < sp.y {
                sp.y = top;
            } else if top + ITEM_H > sp.y + view {
                sp.y = top + ITEM_H - view;
            }
        } else {
            world.entity_mut(list).insert(ScrollPosition(Vec2::new(
                0.0,
                (top + ITEM_H - view).max(0.0),
            )));
        }
    }
    if let Some(o) = world.resource_mut::<AddDialog>().0.as_mut() {
        o.dirty = false;
        o.scroll_to = false;
    }
}
