//! The asset browser page (S3): the Studio's `studio.assets` page of the shell.
//!
//! ```text
//! ┌ search ………………………………… [grid|list] ┐   the regions below are built again only when their own
//! │ chips: All  Materials 12  Textures 8 …  │   counter ([`BRevs`]) moves: typing in the search field
//! │ assets › textures › ui        + − ↶ ↷   │   never rebuilds the field
//! ├ tree ──┬ content (virtual grid or list) ┤
//! │ ▾ tex… │ ▢ ▢ ▢ ▢                         │
//! ├────────┴─────────────────────────────────┤
//! │ details of the selection: uses, used by, import settings
//! └───────────────────────────────────────────┘
//! ```
//!
//! # Virtual lists
//!
//! The content and the tree are **virtual**: the scroll area is a real one (wheel, trackpad,
//! scrollbar), holding a spacer as tall as every row would be and a **fixed pool of cells** that
//! are placed and filled for the rows in view ([`virtual_lists`]). Cell `i` of the pool always
//! shows the rows whose index is `i` modulo the pool size, so scrolling moves cells instead of
//! creating them: the node count depends on the window, never on the number of assets (5,000
//! assets and 5 assets cost the same, which the budget check measures).
//!
//! # Thumbnails
//!
//! A texture's cell shows its thumbnail: the core makes it on a worker thread and caches it by
//! content hash (`prism_studio_core::thumbs`); [`poll_thumbs`] turns what finished into a Bevy
//! image (made through `EditorAssets`, so it is the editor's) and the cell fills again. Anything
//! else, and a texture while it waits or when it cannot be decoded, shows its kind's icon.

use std::collections::{HashMap, HashSet, VecDeque};

use bevy::asset::RenderAssetUsages;
use bevy::input::ButtonInput;
use bevy::input_focus::InputFocus;
use bevy::picking::cursor::EntityCursor;
use bevy::picking::events::{
    PointerClick, PointerDrag, PointerDragDrop, PointerDragEnd, PointerDragEnter, PointerDragLeave,
    PointerPress,
};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::EditableText;
use bevy::ui_widgets::ValueChange;
use bevy::window::SystemCursorIcon;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::shell::HostPageBody;
use bevy_prism::inspector::theme::Pillar;
use bevy_prism::inspector::theme::{PrismTheme, TextRole, layer, token};
use bevy_prism::inspector::widgets::kit::common::inert;
use bevy_prism::inspector::widgets::kit::notes::{NotesChanged, spawn_notes_field};
use bevy_prism::inspector::widgets::kit::{
    ButtonKind, ContextMenu, Ellipsis, EnumSpec, MenuChosen, MenuEntry, MenuItem, SearchChanged,
    Tooltip, spawn_chip_button, spawn_empty_state, spawn_enum_field, spawn_search_field,
    spawn_skeleton, spawn_toggle_field,
};
use prism_studio_core::import::{ImportEdit, Sampler};
use prism_studio_core::kind::{KindId, kinds};
use prism_studio_core::previews::{Card, How, Plan};
use prism_studio_core::session::LibraryStatus;
use prism_studio_core::thumbs::{self, MISS, Make, Preview};

use crate::browser::{
    AssetCmd, BRevs, Browser, Confirm, Mode, NameAction, Row, kind_icon, kind_label, kind_name,
    size_text,
};
use crate::commands::StudioCommand;
use crate::model::{Prompt, Studio};
use crate::ownership::EditorAssets;
use crate::pages;
use crate::previews::{GpuJob, Previews};
use crate::ui;

/// The grid's cell and thumbnail sizes for a thumbnail width: `(cell w, cell h, tile w, tile h)`.
fn dims(thumb: f32) -> (f32, f32, f32, f32) {
    let tile_h = (thumb * 0.78).round();
    (thumb + 12.0, tile_h + 44.0, thumb, tile_h)
}
const GAP: f32 = 6.0;
const PAD: f32 = 8.0;
/// List row height, px.
const LIST_H: f32 = 40.0;
/// Tree row height, px.
const TREE_H: f32 = 24.0;
/// Width of the tree column, px.
const TREE_W: f32 = 150.0;
/// Most thumbnails kept as images.
const THUMB_CAP: usize = 600;

// ---- components ---------------------------------------------------------------------------------

/// The root of the page: its regions are children.
#[derive(Component)]
pub struct BrowserRoot {
    /// It was built for a library that was ready.
    ready: bool,
}

/// Which region of the page an entity is, and the counter it was built at.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    /// The kind chips.
    Chips,
    /// The breadcrumb and the actions.
    Crumbs,
    /// The grid and list buttons.
    Modes,
}

#[derive(Component, Clone, Copy)]
struct BuiltAt(u64);

/// A virtual list.
#[derive(Component)]
pub struct VList {
    kind: ListKind,
    spacer: Entity,
    pool: Vec<Entity>,
    geom: Option<Geom>,
    /// What the cells were last filled for: `(first item, lists counter, thumbs counter)`.
    filled: Option<(usize, u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListKind {
    Content,
    Tree,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Geom {
    kind: ListKind,
    mode: Mode,
    cols: usize,
    stride_h: f32,
    /// The thumbnail width of the grid (the slider), px.
    thumb: f32,
    cell_w: f32,
    view_w: f32,
    view_h: f32,
    pool: usize,
    flat: bool,
}

/// A cell of a pool: which row it shows now.
#[derive(Component)]
pub struct Cell {
    list: ListKind,
    /// The row index, `usize::MAX` when the cell is not showing a row.
    index: usize,
    selected: bool,
    parts: Parts,
}

#[derive(Clone, Copy)]
struct Parts {
    image: Entity,
    /// The card of a data asset, script or input map (title and lines), hidden unless the
    /// thumbnail is one.
    card: Entity,
    card_title: Entity,
    card_lines: [Entity; CARD_LINES],
    icon: Entity,
    name: Entity,
    sub: Entity,
    chevron: Option<Entity>,
}

/// Lines a card shows at most.
const CARD_LINES: usize = 6;

/// The chevron of a tree row.
#[derive(Component)]
struct Chevron;

/// The kind chip of the chip row (`None` is "All").
#[derive(Component)]
pub(crate) struct KindChip(Option<String>);

/// The search field.
#[derive(Component)]
struct BrowserSearch;

/// The name field of the name prompt.
#[derive(Component)]
struct NameField;

/// The import settings' switch of a texture.
#[derive(Component)]
struct SrgbToggle(String);

/// The import settings' sampler dropdown of a texture.
#[derive(Component)]
struct SamplerChoice(String);

/// A click target of the details: what it reveals (a dependency link).
#[derive(Component)]
struct Link;

/// The drag ghost.
#[derive(Resource, Default)]
struct Ghost(Option<Entity>);

/// The thumbnails as Bevy images.
#[derive(Resource, Default)]
pub struct ThumbCache {
    slots: HashMap<String, Slot>,
    order: VecDeque<String>,
    /// Grows when a thumbnail arrives: the visible cells fill again.
    pub rev: u64,
    /// How each asset is previewed, by path, and the library revision it was worked out at.
    plans: HashMap<String, (u64, Plan)>,
    /// Thumbnails the cache was asked for that the Studio draws when it has none: by key.
    gpu: HashMap<String, GpuJob>,
    /// Keys kept alive whatever the grid shows (the check asks for files that are off screen).
    pub pinned: HashSet<String>,
}

/// What a thumbnail is.
#[derive(Clone, Debug)]
pub enum Slot {
    /// Asked for, not there yet.
    Pending,
    /// A Bevy image.
    Ready(Handle<Image>),
    /// A card: an icon and a few lines.
    Card(Card),
    /// It cannot be made: why.
    Failed(String),
}

impl ThumbCache {
    /// Forgets every slot and plan, as a new session would (the check asks the cache again).
    pub fn clear_slots(&mut self) {
        self.slots.clear();
        self.order.clear();
        self.plans.clear();
        self.rev += 1;
    }

    /// The state of the thumbnail of a content hash.
    pub fn get(&self, hash: &str) -> Option<&Slot> {
        self.slots.get(hash)
    }

    /// How `path` is previewed and under which key (worked out again when the library changed).
    pub fn plan(&mut self, studio: &Studio, path: &str) -> Option<Plan> {
        let s = studio.session()?;
        let rev = s.assets_revision();
        if let Some((r, p)) = self.plans.get(path)
            && *r == rev
        {
            return Some(p.clone());
        }
        let p = s.preview_plan(path)?;
        self.plans.insert(path.to_string(), (rev, p.clone()));
        Some(p)
    }

    /// The key a path was last planned under.
    pub fn key_of(&self, path: &str) -> Option<&str> {
        self.plans.get(path).map(|(_, p)| p.key.as_str())
    }
}

/// Registers the observers and the resources.
pub fn plugin(app: &mut App) {
    app.init_resource::<ThumbCache>()
        .init_resource::<Ghost>()
        .add_observer(on_cell_click)
        .add_observer(on_cell_press)
        .add_observer(on_cell_menu)
        .add_observer(on_drag)
        .add_observer(on_drag_end)
        .add_observer(on_drag_enter)
        .add_observer(on_drag_leave)
        .add_observer(on_drop)
        .add_observer(on_search)
        .add_observer(on_kind_chip)
        .add_observer(on_name_text)
        .add_observer(on_srgb)
        .add_observer(on_sampler)
        .add_observer(on_large_drag)
        .add_observer(on_large_scroll)
        .add_observer(on_thumb_slider);
}

// ---- the page -----------------------------------------------------------------------------------

/// The page body, built when the page is shown. A page that is open stays: its regions and lists
/// update through [`sync`].
pub fn build_page(world: &mut World, body: Entity) {
    let (open, status) = {
        let s = world.resource::<Studio>();
        (s.is_open(), s.library_status())
    };
    if !open {
        crate::ui::build(world, |c, theme| {
            spawn_empty_state(
                c,
                theme,
                body,
                "studio.assets.empty",
                Icon::Folder,
                "No project",
                "Open a project to browse its assets.",
                None,
            );
        });
        return;
    }
    let ready = status == Some(LibraryStatus::Ready);
    {
        let mut s = world.resource_mut::<Studio>();
        // The search field starts empty, so the model does too.
        if !s.browser.query.is_empty() {
            s.browser.query.clear();
            s.browser.revs.lists += 1;
        }
        s.sync_browser();
    }
    let root = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BrowserRoot { ready },
            ui::tid("studio.assets.root"),
            ChildOf(body),
        ))
        .id();
    build_root(world, root, status);
}

fn build_root(world: &mut World, root: Entity, status: Option<LibraryStatus>) {
    let revs = world.resource::<Studio>().browser.revs;
    let theme = world.resource::<PrismTheme>().clone();
    match status {
        Some(LibraryStatus::Ready) => {}
        Some(LibraryStatus::Failed(why)) => {
            crate::ui::build(world, |c, theme| {
                spawn_empty_state(
                    c,
                    theme,
                    root,
                    "studio.assets.failed",
                    Icon::Error,
                    "Could not read the assets",
                    &why,
                    None,
                );
            });
            return;
        }
        _ => {
            crate::ui::build(world, |c, theme| {
                let col = ui::vbox(c, root, 8.0);
                c.entity(col).insert(Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(14.0)),
                    row_gap: Val::Px(10.0),
                    ..default()
                });
                ui::label(
                    c,
                    theme,
                    col,
                    TextRole::BodyStrong,
                    token::TEXT_PRIMARY,
                    "Scanning the assets…",
                );
                for i in 0..6 {
                    spawn_skeleton(
                        c,
                        theme,
                        col,
                        format!("studio.assets.skeleton.{i}"),
                        Val::Percent(100.0 - 8.0 * i as f32),
                        22.0,
                    );
                }
            });
            return;
        }
    }
    // The top row: the search field and the view buttons.
    let top = world
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    crate::ui::build(world, |c, theme| {
        let search = spawn_search_field(
            c,
            theme,
            top,
            "studio.assets.search",
            "Search by name or path",
        );
        c.entity(search).insert(BrowserSearch);
        c.queue(move |w: &mut World| {
            if let Some(mut f) =
                w.get_mut::<bevy_prism::inspector::widgets::kit::SearchField>(search)
            {
                f.slash = true;
            }
        });
    });
    // the view buttons are their own region: rebuilding them must not touch the search field
    let modes = world
        .spawn((
            Node {
                column_gap: Val::Px(2.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(top),
        ))
        .id();
    region(world, root, Region::Modes, modes, revs);
    // chips, crumbs
    let chips = world
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(0.0)),
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(2.0),
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    region(world, root, Region::Chips, chips, revs);
    let crumbs = world
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                column_gap: Val::Px(4.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    region(world, root, Region::Crumbs, crumbs, revs);
    // the tree and the content
    let split = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                border: UiRect::top(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            ChildOf(root),
        ))
        .id();
    let tree_col = world
        .spawn((
            Node {
                width: Val::Px(TREE_W),
                flex_shrink: 0.0,
                min_height: Val::Px(0.0),
                border: UiRect::right(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(theme.color(token::BORDER_SUBTLE)),
            TreeColumn,
            ChildOf(split),
        ))
        .id();
    spawn_vlist(world, tree_col, ListKind::Tree);
    let content_col = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                ..default()
            },
            ChildOf(split),
        ))
        .id();
    spawn_vlist(world, content_col, ListKind::Content);
}

/// Marks `holder` as a region and builds it.
fn region(world: &mut World, _root: Entity, which: Region, holder: Entity, revs: BRevs) {
    let rev = rev_of(which, revs);
    world.entity_mut(holder).insert((which, BuiltAt(rev)));
    build_region(world, holder, which);
}

fn rev_of(r: Region, revs: BRevs) -> u64 {
    match r {
        Region::Chips => revs.chips,
        Region::Crumbs => revs.crumbs,
        Region::Modes => revs.modes,
    }
}

/// A scroll area with a spacer and an empty pool; [`virtual_lists`] fills it.
fn spawn_vlist(world: &mut World, parent: Entity, kind: ListKind) {
    let body = world
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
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
    world.entity_mut(scroll).insert(VList {
        kind,
        spacer,
        pool: Vec::new(),
        geom: None,
        filled: None,
    });
    // the scrollbar
    crate::ui::build(world, |c, _theme| {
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

// ---- the regions --------------------------------------------------------------------------------

fn build_region(world: &mut World, holder: Entity, which: Region) {
    world.resource_scope(|world: &mut World, studio: Mut<Studio>| {
        crate::ui::build(world, |c, theme| match which {
            Region::Chips => build_chips(c, theme, holder, &studio),
            Region::Crumbs => build_crumbs(c, theme, holder, &studio),
            Region::Modes => build_modes(c, theme, holder, &studio),
        });
    });
}

fn cmd(c: AssetCmd) -> StudioCommand {
    StudioCommand::Assets(c)
}

fn build_chips(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let b = &studio.browser;
    let all = spawn_chip_button(
        c,
        theme,
        parent,
        "studio.assets.chip.all",
        &format!("All {}", b.total),
        None,
        b.kinds.is_empty(),
    );
    c.entity(all).insert(KindChip(None));
    for (kind, n) in &b.counts {
        let chip = spawn_chip_button(
            c,
            theme,
            parent,
            format!("studio.assets.chip.{kind}"),
            &format!("{} {n}", kind_label(kind)),
            Some(kind_icon(kind)),
            b.kind_on(kind),
        );
        c.entity(chip).insert(KindChip(Some(kind.to_string())));
    }
}

fn build_modes(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let mode = studio.browser.mode;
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
        c.entity(b).insert(Tooltip::new(tip));
    }
    // the size of the thumbnails
    let slider = bevy_prism::inspector::widgets::controls::slider(
        c,
        parent,
        crate::browser::THUMB_MIN,
        crate::browser::THUMB_MAX,
        studio.browser.thumb_size(),
    )
    .id();
    c.entity(slider).insert((
        ThumbSlider,
        Node {
            width: Val::Px(84.0),
            ..default()
        },
        Tooltip::new("Thumbnail size"),
        ui::tid("studio.assets.thumb_size"),
    ));
}

/// The size slider of the toolbar.
#[derive(Component)]
struct ThumbSlider;

fn on_thumb_slider(
    ev: On<ValueChange<f32>>,
    sliders: Query<(), With<ThumbSlider>>,
    mut out: MessageWriter<StudioCommand>,
    mut commands: Commands,
) {
    if sliders.get(ev.source).is_err() {
        return;
    }
    // the slider is controlled: it shows what it is given
    commands
        .entity(ev.source)
        .insert(bevy::ui_widgets::SliderValue(ev.value));
    out.write(StudioCommand::Assets(AssetCmd::SetThumb(ev.value)));
}

fn build_crumbs(c: &mut Commands, theme: &PrismTheme, parent: Entity, studio: &Studio) {
    let b = &studio.browser;
    // The breadcrumb takes the free space and clips.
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
    // The actions.
    let s = studio.session();
    let undo = s.and_then(|s| s.project_undo().undo_label().map(str::to_string));
    let redo = s.and_then(|s| s.project_undo().redo_label().map(str::to_string));
    for (icon, id, label, command, tip) in [
        (
            Icon::Plus,
            "studio.assets.new_folder",
            "Folder",
            AssetCmd::NewFolder,
            "New folder here",
        ),
        (
            Icon::Materials,
            "studio.assets.new_material",
            "Material",
            AssetCmd::NewMaterial,
            "New material here",
        ),
        (
            Icon::Tree,
            "studio.assets.new_scene",
            "Scene",
            AssetCmd::NewScene,
            "New scene here",
        ),
        (
            Icon::Group,
            "studio.assets.new_prefab",
            "Prefab",
            AssetCmd::NewTyped(crate::browser::NewKind::Prefab),
            "New prefab here: one root entity, made to be instanced",
        ),
        (
            Icon::Code,
            "studio.assets.new_script",
            "Script",
            AssetCmd::NewScript,
            "New Gobo script (a behaviour) in the scripts folder",
        ),
        (
            Icon::Keyboard,
            "studio.assets.new_input",
            "Input map",
            AssetCmd::NewInput,
            "New input map (actions and what drives them) in input/",
        ),
        (
            Icon::Nodes,
            "studio.assets.new_graph",
            "Graph",
            AssetCmd::NewGraph,
            "New shader graph (nodes and wires, edited in a tab) in materials/",
        ),
        (
            Icon::Nodes,
            "studio.assets.new_post_graph",
            "Post",
            AssetCmd::NewPostGraph,
            "New post-process graph (a camera effect written as nodes) in post/",
        ),
    ] {
        let btn = ui::button(
            c,
            theme,
            parent,
            id,
            label,
            Some(icon),
            None,
            ButtonKind::Secondary,
            cmd(command),
            true,
        );
        c.entity(btn).insert(Tooltip::new(tip));
    }
    // A data asset starts with a type: the button opens a menu of the registry's (S9).
    let data = ui::button(
        c,
        theme,
        parent,
        "studio.assets.new_data",
        "Data",
        Some(Icon::Sliders),
        None,
        ButtonKind::Secondary,
        cmd(AssetCmd::NewFolder),
        true,
    );
    c.entity(data).remove::<crate::ui::StudioButton>().insert((
        crate::details_ui::MenuButton::NewData,
        Tooltip::new("New data asset here: pick its type"),
    ));
    // VFX, UI documents and style sheets: the rest of what the browser makes (nq1.57)
    let more = ui::button(
        c,
        theme,
        parent,
        "studio.assets.new_more",
        "More",
        Some(Icon::ChevronDown),
        None,
        ButtonKind::Secondary,
        cmd(AssetCmd::NewFolder),
        true,
    );
    c.entity(more).remove::<crate::ui::StudioButton>().insert((
        crate::details_ui::MenuButton::NewMore,
        Tooltip::new("New VFX, UI document or style sheet here"),
    ));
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

/// The folder tree's column (the checks measure that it fills the dock height).
#[derive(Component)]
pub struct TreeColumn;

/// A row that drops assets into a folder.
#[derive(Component, Clone)]
pub struct DropDir(pub String);

fn section(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    title: &str,
    n: Option<usize>,
) -> Entity {
    let head = ui::hbox(c, parent, 6.0);
    c.entity(head).insert(Node {
        margin: UiRect::top(Val::Px(8.0)),
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        ..default()
    });
    ui::label(
        c,
        theme,
        head,
        TextRole::SmallStrong,
        token::TEXT_SECONDARY,
        title,
    );
    if let Some(n) = n {
        ui::label(
            c,
            theme,
            head,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            n.to_string(),
        );
    }
    ui::vbox(c, parent, 1.0)
}

#[allow(clippy::too_many_arguments)]
fn link_row(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    icon: Icon,
    text: &str,
    note: Option<&str>,
    ok: bool,
    target: &str,
) {
    link_row_cmd(
        c,
        theme,
        parent,
        icon,
        text,
        note,
        ok,
        cmd(AssetCmd::Reveal(target.to_string())),
    );
}

/// A row that runs `command` when clicked.
#[allow(clippy::too_many_arguments)]
fn link_row_cmd(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    icon: Icon,
    text: &str,
    note: Option<&str>,
    ok: bool,
    command: StudioCommand,
) {
    let row = ui::clickable_row(
        c,
        theme,
        parent,
        Node {
            height: Val::Px(22.0),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(0.0)),
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            flex_shrink: 0.0,
            ..default()
        },
        command,
    );
    c.entity(row).insert(Link);
    ui::icon(
        c,
        theme,
        row,
        icon,
        12.0,
        if ok {
            token::TEXT_SECONDARY
        } else {
            token::STATUS_ERROR
        },
    );
    ui::label(
        c,
        theme,
        row,
        TextRole::Small,
        if ok {
            token::TEXT_PRIMARY
        } else {
            token::STATUS_ERROR
        },
        text,
    );
    if let Some(n) = note {
        ui::label(c, theme, row, TextRole::Caption, token::TEXT_TERTIARY, n);
    }
}

/// What the selected asset is: the header, the actions, the kind's own body, what it uses and
/// what uses it. Details (asset Details, D1) draws it; `in_details` adds the kind's own body.
pub fn build_detail_body(
    c: &mut Commands,
    theme: &PrismTheme,
    scroll: Entity,
    studio: &Studio,
    in_details: bool,
) {
    let b = &studio.browser;
    let Some(session) = studio.session() else {
        return;
    };
    let hint = |c: &mut Commands, t: &str| {
        ui::label(c, theme, scroll, TextRole::Small, token::TEXT_TERTIARY, t);
    };
    match b.selection.len() {
        0 => return,
        1 => {}
        n => {
            ui::label(
                c,
                theme,
                scroll,
                TextRole::BodyStrong,
                token::TEXT_PRIMARY,
                format!("{n} items selected"),
            );
            hint(
                c,
                "Drag them onto a folder to move them. Delete removes them to .prism/trash.",
            );
            let row = ui::hbox(c, scroll, 6.0);
            ui::button(
                c,
                theme,
                row,
                "studio.assets.detail.delete",
                "Delete",
                Some(Icon::Trash),
                None,
                ButtonKind::Secondary,
                cmd(AssetCmd::Delete),
                true,
            );
            return;
        }
    }
    let path = b.selection[0].clone();
    let info = session.with_library(|l| {
        let file = l.get(&path).cloned();
        let is_dir = file.is_none() && l.is_dir(&path);
        (
            file,
            is_dir,
            l.uses(&path),
            l.used_by(&path),
            l.children(&path),
        )
    });
    let Some((file, is_dir, uses, used_by, children)) = info else {
        return;
    };
    // header
    let head = ui::hbox(c, scroll, 10.0);
    c.entity(head).insert(Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(10.0),
        flex_shrink: 0.0,
        ..default()
    });
    let icon = match &file {
        Some(f) => kind_icon(&f.kind),
        None => Icon::Folder,
    };
    let thumb = file.as_ref().map(|_| path.clone());
    let tile = c
        .spawn((
            Node {
                width: Val::Px(48.0),
                height: Val::Px(48.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(Val::Px(6.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            DetailThumb(thumb),
            ChildOf(head),
        ))
        .id();
    ui::icon(c, theme, tile, icon, 22.0, token::TEXT_SECONDARY);
    let text = ui::vbox(c, head, 1.0);
    c.entity(text).insert(Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        ..default()
    });
    c.spawn((
        Text::new(name_of(&path)),
        theme.text(TextRole::BodyStrong),
        TextColor(theme.color(token::TEXT_PRIMARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        Ellipsis::new(name_of(&path)),
        Node {
            min_width: Val::Px(0.0),
            ..default()
        },
        inert(),
        ChildOf(text),
    ));
    let sub = match &file {
        Some(f) => format!(
            "{} · {} · {}",
            kind_name(&f.kind),
            size_text(f.size),
            parent_label(&path)
        ),
        None => format!(
            "Folder · {} items · {}",
            children.dirs.len() + children.files.len(),
            parent_label(&path)
        ),
    };
    c.spawn((
        Text::new(sub.clone()),
        theme.text(TextRole::Caption),
        TextColor(theme.color(token::TEXT_TERTIARY)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        Ellipsis::new(sub),
        Node {
            min_width: Val::Px(0.0),
            ..default()
        },
        inert(),
        ChildOf(text),
    ));
    // actions
    let actions = ui::hbox(c, head, 4.0);
    c.entity(actions).insert(Node {
        flex_shrink: 0.0,
        column_gap: Val::Px(4.0),
        align_items: AlignItems::Center,
        ..default()
    });
    let openable = file.as_ref().is_some_and(|f| {
        f.kind != kinds::TEXTURE && f.kind != kinds::MODEL && f.kind != kinds::AUDIO
    });
    for (id, label, icon, command, enabled) in [
        (
            "studio.assets.detail.open",
            "Open",
            Icon::File,
            AssetCmd::Open(path.clone()),
            openable || is_dir,
        ),
        (
            "studio.assets.detail.rename",
            "Rename",
            Icon::Edit,
            AssetCmd::Rename,
            true,
        ),
        (
            "studio.assets.detail.delete",
            "",
            Icon::Trash,
            AssetCmd::Delete,
            true,
        ),
        (
            "studio.assets.detail.history",
            "",
            Icon::History,
            AssetCmd::ShowHistory(path.clone()),
            !is_dir,
        ),
        (
            "studio.assets.detail.finder",
            "",
            Icon::ExternalLink,
            AssetCmd::ShowInFinder(path.clone()),
            true,
        ),
    ] {
        let btn = ui::button(
            c,
            theme,
            actions,
            id,
            label,
            Some(icon),
            None,
            ButtonKind::Secondary,
            cmd(command),
            enabled,
        );
        if label.is_empty() {
            c.entity(btn)
                .insert(Tooltip::new(if id.ends_with("delete") {
                    "Delete"
                } else if id.ends_with("history") {
                    "Show history"
                } else {
                    "Show in Finder"
                }));
        }
    }
    // the large preview (I5): materials and prefabs turn with the mouse
    if in_details && file.is_some() {
        build_large(c, theme, scroll, &path);
    }
    // what the kind has to say (D1)
    if in_details && let Some(f) = &file {
        kind_body(c, theme, scroll, studio, &path, &f.kind);
    }
    // import settings of a texture
    if file.as_ref().is_some_and(|f| f.kind == kinds::TEXTURE)
        && let Ok(t) = session.texture_import(&path)
    {
        let col = section(c, theme, scroll, "Import settings", None);
        let toggles = ui::vbox(c, col, 4.0);
        c.entity(toggles).insert(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
            ..default()
        });
        let row = ui::hbox(c, toggles, 10.0);
        c.entity(row).insert(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(10.0),
            ..default()
        });
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            "sRGB",
        );
        let sw = spawn_toggle_field(
            c,
            theme,
            row,
            "studio.assets.import.srgb",
            t.srgb,
            Some(true),
            Pillar::Tools,
        );
        c.entity(sw).insert(SrgbToggle(path.clone()));
        ui::label(
            c,
            theme,
            row,
            TextRole::Small,
            token::TEXT_SECONDARY,
            "Sampler",
        );
        let current = Sampler::PRESETS
            .iter()
            .position(|s| *s == t.sampler)
            .unwrap_or(0);
        let mut options: Vec<&'static str> = Sampler::PRESETS.iter().map(|s| s.label()).collect();
        if t.sampler == Sampler::Custom {
            options.push("Custom");
        }
        let sel = if t.sampler == Sampler::Custom {
            options.len() - 1
        } else {
            current
        };
        let dd = spawn_enum_field(
            c,
            theme,
            row,
            "studio.assets.import.sampler",
            EnumSpec::new(options),
            sel,
        );
        c.entity(dd).insert(SamplerChoice(path.clone()));
        let note = match (&t.problem, t.exists) {
            (Some(p), _) => format!("{path}.meta does not read: {p}"),
            (None, true) => {
                format!("Written to {path}.meta, one line per change. Undo with the arrows above.")
            }
            (None, false) => format!("No {path}.meta yet: the first change creates it."),
        };
        ui::label(
            c,
            theme,
            toggles,
            TextRole::Caption,
            if t.problem.is_some() {
                token::STATUS_WARNING
            } else {
                token::TEXT_TERTIARY
            },
            note,
        );
    }
    // uses and used by
    let col = section(c, theme, scroll, "Uses", Some(uses.len()));
    if uses.is_empty() {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            if file.is_some() {
                "Nothing referenced."
            } else {
                ""
            },
        );
    }
    for u in uses.iter().take(8) {
        let kind = session
            .with_library(|l| l.get(&u.target).map(|f| f.kind.clone()))
            .flatten();
        link_row(
            c,
            theme,
            col,
            kind.as_ref().map_or(Icon::Warning, kind_icon),
            &u.target,
            Some(&if u.resolved {
                format!("line {}", u.line)
            } else {
                format!("missing · line {}", u.line)
            }),
            u.resolved,
            &u.target,
        );
    }
    if uses.len() > 8 {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("… and {} more", uses.len() - 8),
        );
    }
    used_by_sections(
        c,
        theme,
        scroll,
        studio,
        &path,
        file.as_ref().map(|f| &f.kind),
        &used_by,
    );
}

/// Properties of an open script: its name, then [`used_by_sections`].
pub fn script_properties(
    c: &mut Commands,
    theme: &PrismTheme,
    scroll: Entity,
    studio: &Studio,
    path: &str,
) {
    ui::label(
        c,
        theme,
        scroll,
        TextRole::BodyStrong,
        token::TEXT_PRIMARY,
        path.rsplit('/').next().unwrap_or(path),
    );
    ui::label(
        c,
        theme,
        scroll,
        TextRole::Caption,
        token::TEXT_TERTIARY,
        path,
    );
    let Some(session) = studio.session() else {
        return;
    };
    let used_by = session
        .with_library(|l| l.used_by(path))
        .unwrap_or_default();
    used_by_sections(
        c,
        theme,
        scroll,
        studio,
        path,
        Some(&kinds::SCRIPT),
        &used_by,
    );
}

/// "Attached to" (a script: every entity of every scene that attaches its behaviours), "Running
/// now" (in Play), and "Used by": the assets that reference it, the Rust code that names it, and
/// the promise that it is safe to delete only when the index could see everything.
pub fn used_by_sections(
    c: &mut Commands,
    theme: &PrismTheme,
    scroll: Entity,
    studio: &Studio,
    path: &str,
    kind: Option<&prism_studio_core::kind::KindId>,
    used_by: &[prism_studio_core::library::UsedBy],
) {
    use prism_studio_core::links;
    let Some(session) = studio.session() else {
        return;
    };
    let is_script = kind == Some(&kinds::SCRIPT);
    let (attached, gaps) = session
        .with_library(|l| {
            let attached = if is_script {
                links::attachments(session.project(), session.registry(), l.scan(), path)
            } else {
                Vec::new()
            };
            (attached, links::index_gaps(l.index(), session.registry()))
        })
        .unwrap_or_default();
    let mentions = if kind.is_some() {
        links::code_mentions(session.project(), path)
    } else {
        Vec::new()
    };
    if is_script {
        let col = section(c, theme, scroll, "Attached to", Some(attached.len()));
        if attached.is_empty() {
            ui::label(
                c,
                theme,
                col,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                "No scene or prefab attaches a behaviour of this script.",
            );
        }
        for a in attached.iter().take(12) {
            link_row_cmd(
                c,
                theme,
                col,
                Icon::Cube,
                &format!("{} · {}", a.scene_name, a.entity_name),
                Some(&a.behaviour),
                true,
                cmd(AssetCmd::OpenEntity {
                    path: a.scene.clone(),
                    id: a.entity_id.clone(),
                }),
            );
        }
        if attached.len() > 12 {
            ui::label(
                c,
                theme,
                col,
                TextRole::Caption,
                token::TEXT_TERTIARY,
                format!("… and {} more", attached.len() - 12),
            );
        }
        let live = live_users(studio, path);
        if let Some(live) = live {
            let col = section(c, theme, scroll, "Running now", Some(live.len()));
            if live.is_empty() {
                ui::label(
                    c,
                    theme,
                    col,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    "No running entity has it.",
                );
            }
            for (id, name) in live.iter().take(12) {
                link_row_cmd(
                    c,
                    theme,
                    col,
                    Icon::Play,
                    name,
                    Some(&format!("entity {id}")),
                    true,
                    StudioCommand::Live(crate::play_ui::LiveCmd::Select(Some(*id))),
                );
            }
            if live.len() > 12 {
                ui::label(
                    c,
                    theme,
                    col,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    format!("… and {} more", live.len() - 12),
                );
            }
        }
    }
    let total = used_by.len() + mentions.len();
    let col = section(c, theme, scroll, "Used by", Some(total));
    if total == 0 && attached.is_empty() {
        let (text, colour) = if gaps.is_empty() {
            (
                "Nothing uses it: safe to delete.".to_string(),
                token::TEXT_TERTIARY,
            )
        } else {
            (
                format!(
                    "Nothing found that uses it, but the scan is incomplete: {}. Check before deleting.",
                    gaps.join("; ")
                ),
                token::STATUS_WARNING,
            )
        };
        ui::label(c, theme, col, TextRole::Caption, colour, text);
    }
    for u in used_by.iter().take(8) {
        let kind = session
            .with_library(|l| l.get(&u.path).map(|f| f.kind.clone()))
            .flatten();
        let lines = u
            .lines
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        link_row(
            c,
            theme,
            col,
            kind.as_ref().map_or(Icon::File, kind_icon),
            &u.path,
            Some(&format!("line {lines}")),
            true,
            &u.path,
        );
    }
    if used_by.len() > 8 {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("… and {} more", used_by.len() - 8),
        );
    }
    for m in mentions.iter().take(8) {
        link_row_cmd(
            c,
            theme,
            col,
            Icon::File,
            &m.rel,
            Some(&format!("line {} · Rust code", m.line)),
            true,
            StudioCommand::OpenDocument {
                rel: m.rel.clone(),
                line: Some(m.line),
            },
        );
    }
    if mentions.len() > 8 {
        ui::label(
            c,
            theme,
            col,
            TextRole::Caption,
            token::TEXT_TERTIARY,
            format!("… and {} more in Rust code", mentions.len() - 8),
        );
    }
}

/// The running entities that carry a behaviour of the script (id and name), while the game runs;
/// `None` when no game is running.
fn live_users(studio: &Studio, path: &str) -> Option<Vec<(u64, String)>> {
    let s = studio.session()?;
    let snap = s.play().snapshot()?;
    let abs = s.project().resolve_asset(path)?;
    let names: Vec<&prism_studio_core::script::Behaviour> = studio
        .scripts
        .table
        .behaviours
        .iter()
        .filter(|b| b.file.as_deref() == Some(abs.as_path()))
        .collect();
    Some(
        snap.rows
            .iter()
            .filter(|r| {
                r.components
                    .iter()
                    .any(|k| names.iter().any(|b| *k == b.name || *k == b.short))
            })
            .map(|r| {
                (
                    r.id,
                    r.name.clone().unwrap_or_else(|| format!("Entity {}", r.id)),
                )
            })
            .collect(),
    )
}

/// The body of asset Details that depends on the kind: a material's parameters, a scene's
/// entities and chain, the first lines of a script, text or data file, a model or sound's size.
fn kind_body(
    c: &mut Commands,
    theme: &PrismTheme,
    scroll: Entity,
    studio: &Studio,
    path: &str,
    kind: &prism_studio_core::kind::KindId,
) {
    let Some(session) = studio.session() else {
        return;
    };
    let Some(abs) = session.project().resolve_asset(path) else {
        return;
    };
    let size = std::fs::metadata(&abs).map(|m| m.len()).unwrap_or(0);
    let text = || std::fs::read_to_string(&abs).ok();
    let mut rows: Vec<(String, String)> = vec![("Size".into(), format_size(size))];
    let mut lines: Vec<String> = Vec::new();
    if *kind == kinds::MATERIAL {
        if let Some(Ok(v)) = text().map(|t| prism_scene::Value::parse(&t)) {
            for name in ["shader", "base"] {
                if let Some(x) = v.field(name) {
                    rows.push((name.into(), x.to_ron()));
                }
            }
            for group in ["params", "instances"] {
                if let Some(prism_scene::Value::Struct(_, fs)) = v.field(group) {
                    for (k, x) in fs {
                        rows.push((format!("{group}.{k}"), x.to_ron()));
                    }
                }
            }
        }
    } else if *kind == kinds::SCENE || *kind == kinds::PREFAB {
        if let Some(Ok(sc)) = text().map(|t| prism_scene::format::read(&t)) {
            rows.push(("Role".into(), format!("{:?}", sc.role)));
            rows.push(("Entities".into(), sc.entities.len().to_string()));
            let inst = sc.entities.iter().filter(|e| e.instance.is_some()).count();
            if inst > 0 {
                rows.push(("Instances".into(), inst.to_string()));
            }
            if let Some(b) = &sc.base {
                rows.push(("Base".into(), b.clone()));
            }
        }
    } else if *kind == kinds::SCRIPT {
        // the behaviours this file declares: what a scene can attach, and what each exports
        rows.push(("Path".into(), path.to_string()));
        let here = |f: &Option<std::path::PathBuf>| f.as_deref() == Some(abs.as_path());
        for b in studio
            .scripts
            .table
            .behaviours
            .iter()
            .filter(|b| here(&b.file))
        {
            rows.push(("Behaviour".into(), b.name.clone()));
            if !b.hooks.is_empty() {
                rows.push(("  hooks".into(), b.hooks.join(", ")));
            }
            if !b.requires.is_empty() {
                rows.push(("  requires".into(), b.requires.join(", ")));
            }
            for f in b.exports() {
                let d = if f.doc.is_empty() {
                    String::new()
                } else {
                    format!("  {}", f.doc)
                };
                rows.push((format!("  export {}", f.name), d));
            }
        }
        lines = text()
            .map(|t| t.lines().take(8).map(str::to_string).collect())
            .unwrap_or_default();
    } else if *kind == kinds::DATA {
        // the fields of the data asset, one row each
        if let Some(Ok(v)) = text().map(|t| prism_scene::Value::parse(&t)) {
            match v.field("value").unwrap_or(&v) {
                prism_scene::Value::Struct(_, fs) => {
                    for (k, x) in fs.iter().take(24) {
                        let r = x.to_ron();
                        rows.push((k.clone(), r.chars().take(60).collect()));
                    }
                }
                other => rows.push(("value".into(), other.to_ron())),
            }
        }
    } else if *kind == kinds::SHADER {
        lines = text()
            .map(|t| t.lines().take(8).map(str::to_string).collect())
            .unwrap_or_default();
    }
    let col = section(c, theme, scroll, "Details", None);
    for (k, v) in rows {
        let row = ui::hbox(c, col, 8.0);
        ui::label(c, theme, row, TextRole::Caption, token::TEXT_TERTIARY, k);
        ui::label(c, theme, row, TextRole::MonoSmall, token::TEXT_SECONDARY, v);
    }
    for l in lines {
        ui::label(c, theme, col, TextRole::MonoSmall, token::TEXT_SECONDARY, l);
    }
    if *kind == kinds::MATERIAL {
        // Prism's Materials tool edits the material's parameters live, as a tab next to Properties
        let row = ui::hbox(c, col, 6.0);
        ui::button(
            c,
            theme,
            row,
            "studio.assets.detail.materials",
            "Open the Materials tool",
            Some(Icon::File),
            None,
            ButtonKind::Secondary,
            StudioCommand::Dock(crate::dock::DockCmd::Open("prism.Materials".into())),
            true,
        );
    }
}

fn format_size(n: u64) -> String {
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.1} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1_048_576.0),
    }
}

/// The thumbnail tile of the details: filled by [`sync`] once the thumbnail exists.
#[derive(Component)]
struct DetailThumb(Option<String>);

fn name_of(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn parent_label(p: &str) -> String {
    match p.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => "assets".to_string(),
    }
}

// ---- the sync system ----------------------------------------------------------------------------

static LAST_SYNC_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long the last run of [`sync`] took, ms (the budget run reports it).
pub fn last_sync_ms() -> f32 {
    LAST_SYNC_US.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// Keeps the page in line with the model: the library's state, the regions, the lists, the
/// thumbnails. Runs every frame the Studio draws; does nothing while nothing changed.
pub fn sync(world: &mut World) {
    let started = std::time::Instant::now();
    sync_inner(world);
    LAST_SYNC_US.store(
        started.elapsed().as_micros() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn sync_inner(world: &mut World) {
    // the model first: rows follow the library
    {
        let Some(mut studio) = world.get_resource_mut::<Studio>() else {
            return;
        };
        if studio.is_open() {
            let changed = studio.bypass_change_detection().sync_browser();
            if changed {
                studio.set_changed();
            }
        }
    }
    poll_thumbs(world);
    // the page's root: built again when the library's state changes (loading, ready, failed)
    let roots: Vec<(Entity, bool)> = world
        .query::<(Entity, &BrowserRoot)>()
        .iter(world)
        .map(|(e, r)| (e, r.ready))
        .collect();
    for (root, ready) in roots {
        let status = world.resource::<Studio>().library_status();
        let now = status == Some(LibraryStatus::Ready);
        if now != ready {
            despawn_children(world, root);
            world.entity_mut(root).insert(BrowserRoot { ready: now });
            build_root(world, root, status);
            continue;
        }
        // the regions whose counter moved
        let revs = world.resource::<Studio>().browser.revs;
        let stale: Vec<(Entity, Region)> = world
            .query::<(Entity, &Region, &BuiltAt)>()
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
    virtual_lists(world);
    detail_thumbs(world);
    large_sync(world);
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

/// Whether the Assets page body exists (it is built only while the page is shown).
pub fn page_exists(world: &mut World) -> bool {
    world
        .query_filtered::<(), With<HostPageBody>>()
        .iter(world)
        .next()
        .is_some()
        && world
            .query_filtered::<(), With<BrowserRoot>>()
            .iter(world)
            .next()
            .is_some()
}

// ---- thumbnails ---------------------------------------------------------------------------------

/// Turns the thumbnails the workers and the renderer finished into Bevy images (the editor's) and
/// tells the cells. A worker that found nothing in the cache for a picture the Studio draws hands
/// it to the renderer.
fn poll_thumbs(world: &mut World) {
    let done = {
        let Some(mut studio) = world.get_resource_mut::<Studio>() else {
            return;
        };
        let Some(s) = studio.bypass_change_detection().session.as_mut() else {
            return;
        };
        s.thumbs().poll()
    };
    let drawn = std::mem::take(&mut world.resource_mut::<Previews>().done);
    if done.is_empty() && drawn.is_empty() {
        return;
    }
    // (key, what it ended as)
    enum Ended {
        Image(thumbs::Thumb, bool),
        Card(Card),
        Failed(String),
        Miss,
    }
    let mut ended: Vec<(String, Ended)> = Vec::new();
    for d in done {
        ended.push((
            d.hash,
            match d.result {
                Ok(Preview::Image(t)) => Ended::Image(t, false),
                Ok(Preview::Card(c)) => Ended::Card(c),
                Err(why) if why == MISS => Ended::Miss,
                Err(why) => Ended::Failed(why),
            },
        ));
    }
    for (key, r) in drawn {
        ended.push((
            key,
            match r {
                Ok(t) => Ended::Image(t, true),
                Err(why) => Ended::Failed(why),
            },
        ));
    }
    world.resource_scope(|world: &mut World, mut cache: Mut<ThumbCache>| {
        world.resource_scope(|world: &mut World, mut editor: Mut<EditorAssets>| {
            world.resource_scope(|world: &mut World, mut images: Mut<Assets<Image>>| {
                let mut stores: Vec<(String, thumbs::Thumb)> = Vec::new();
                let mut renders: Vec<GpuJob> = Vec::new();
                for (key, e) in ended {
                    let slot = match e {
                        Ended::Image(t, new) => {
                            let image = Image::new(
                                Extent3d {
                                    width: t.width,
                                    height: t.height,
                                    depth_or_array_layers: 1,
                                },
                                TextureDimension::D2,
                                t.rgba.as_ref().clone(),
                                TextureFormat::Rgba8UnormSrgb,
                                RenderAssetUsages::RENDER_WORLD,
                            );
                            if new {
                                stores.push((key.clone(), t));
                            }
                            Slot::Ready(editor.add(&mut images, image))
                        }
                        Ended::Card(c) => Slot::Card(c),
                        Ended::Failed(why) => Slot::Failed(why),
                        Ended::Miss => match cache.gpu.remove(&key) {
                            // not cached: the Studio draws it; the cell keeps its placeholder
                            Some(job) => {
                                renders.push(job);
                                continue;
                            }
                            None => Slot::Failed("not cached".into()),
                        },
                    };
                    cache.order.push_back(key.clone());
                    cache.slots.insert(key, slot);
                }
                while cache.order.len() > THUMB_CAP {
                    if let Some(old) = cache.order.pop_front() {
                        cache.slots.remove(&old);
                        // asked for again when it comes back into view
                        if let Some(mut studio) = world.get_resource_mut::<Studio>()
                            && let Some(s) = studio.bypass_change_detection().session.as_mut()
                        {
                            s.thumbs().forget(&old);
                        }
                    }
                }
                cache.rev += 1;
                if !renders.is_empty() {
                    let mut p = world.resource_mut::<Previews>();
                    for j in renders {
                        p.request(j);
                    }
                }
                if !stores.is_empty()
                    && let Some(mut studio) = world.get_resource_mut::<Studio>()
                    && let Some(s) = studio.bypass_change_detection().session.as_mut()
                {
                    for (key, t) in stores {
                        s.thumbs().store(&key, t);
                    }
                }
            });
        });
    });
}

/// The thumbnail in the details tile.
fn detail_thumbs(world: &mut World) {
    let tiles: Vec<(Entity, String)> = world
        .query_filtered::<(Entity, &DetailThumb), Without<DetailThumbDone>>()
        .iter(world)
        .filter_map(|(e, t)| t.0.clone().map(|p| (e, p)))
        .collect();
    if tiles.is_empty() {
        return;
    }
    for (tile, path) in tiles {
        let plan = world.resource_scope(|world: &mut World, mut cache: Mut<ThumbCache>| {
            cache.plan(world.resource::<Studio>(), &path)
        });
        let Some(plan) = plan.filter(|p| !matches!(p.how, How::Icon(_))) else {
            world.entity_mut(tile).insert(DetailThumbDone);
            continue;
        };
        let slot = world.resource::<ThumbCache>().get(&plan.key).cloned();
        match slot {
            Some(Slot::Ready(handle)) => {
                let size = world
                    .resource::<Assets<Image>>()
                    .get(&handle)
                    .map_or(UVec2::splat(1), |i| i.size());
                let (w, h) = fit(size, 44.0, 44.0);
                let kids: Vec<Entity> = world
                    .get::<Children>(tile)
                    .map(|c| c.iter().collect())
                    .unwrap_or_default();
                for k in kids {
                    world.entity_mut(k).despawn();
                }
                world.spawn((
                    Node {
                        width: Val::Px(w),
                        height: Val::Px(h),
                        ..default()
                    },
                    ImageNode::new(handle),
                    inert(),
                    ChildOf(tile),
                ));
                world.entity_mut(tile).insert(DetailThumbDone);
            }
            Some(Slot::Card(_)) | Some(Slot::Failed(_)) => {
                world.entity_mut(tile).insert(DetailThumbDone);
            }
            Some(Slot::Pending) => {}
            None => {
                world.resource_scope(|world: &mut World, mut studio: Mut<Studio>| {
                    let mut cache = world.resource_mut::<ThumbCache>();
                    request_plan(studio.bypass_change_detection(), &mut cache, &plan);
                });
            }
        }
    }
}

#[derive(Component)]
struct DetailThumbDone;

// ---- the large preview ------------------------------------------------------------------------

/// The large preview of the details: what it shows is decided by [`large_sync`].
#[derive(Component)]
pub struct LargePreview(pub String);

/// The picture of the large preview: the drag and the wheel turn it.
#[derive(Component)]
pub struct LargeImage;

/// The text of the large preview: a card, or why there is no picture.
#[derive(Component)]
pub struct LargeNote;

/// The side of the large preview's box, px.
const LARGE_BOX: f32 = 240.0;

fn build_large(c: &mut Commands, theme: &PrismTheme, parent: Entity, path: &str) {
    build_large_inner(c, theme, parent, path, None);
}

/// The way a large preview is drawn, when it is not the library's plan.
#[derive(Component)]
struct LargeAs(How);

fn build_large_inner(
    c: &mut Commands,
    theme: &PrismTheme,
    parent: Entity,
    path: &str,
    how: Option<How>,
) {
    let boxed = c
        .spawn((
            Node {
                width: Val::Px(LARGE_BOX),
                height: Val::Px(LARGE_BOX),
                flex_shrink: 0.0,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                border_radius: BorderRadius::all(Val::Px(6.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme.color(token::SURFACE_HIGH)),
            LargePreview(path.to_string()),
            ui::tid("studio.assets.large"),
            ChildOf(parent),
        ))
        .id();
    if let Some(how) = how {
        c.entity(boxed).insert(LargeAs(how));
    }
    c.spawn((
        Node {
            width: Val::Px(LARGE_BOX),
            height: Val::Px(LARGE_BOX),
            display: Display::None,
            ..default()
        },
        ImageNode::default(),
        LargeImage,
        EntityCursor::System(SystemCursorIcon::Grab),
        ui::tid("studio.assets.large.image"),
        ChildOf(boxed),
    ));
    c.spawn((
        Text::new(String::new()),
        theme.text(TextRole::Small),
        TextColor(theme.color(token::TEXT_SECONDARY)),
        TextLayout {
            justify: Justify::Center,
            ..default()
        },
        Node {
            max_width: Val::Px(LARGE_BOX - 16.0),
            ..default()
        },
        LargeNote,
        inert(),
        ui::tid("studio.assets.large.note"),
        ChildOf(boxed),
    ));
}

fn on_large_drag(ev: On<PointerDrag>, q: Query<&LargeImage>, mut p: ResMut<Previews>) {
    if q.get(ev.entity).is_ok() {
        p.orbit(ev.delta);
    }
}

fn on_large_scroll(
    ev: On<bevy::picking::events::PointerScroll>,
    q: Query<&LargeImage>,
    mut p: ResMut<Previews>,
) {
    if q.get(ev.entity).is_ok() {
        let amount = match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y / 40.0,
        };
        p.zoom(amount);
    }
}

/// Keeps the large preview in line with the selection: asks the renderer for what the details
/// show, puts the picture or the reason in the box.
fn large_sync(world: &mut World) {
    let boxes: Vec<(Entity, String)> = world
        .query::<(Entity, &LargePreview)>()
        .iter(world)
        .map(|(e, l)| (e, l.0.clone()))
        .collect();
    let Some((boxed, path)) = boxes.into_iter().next() else {
        if world.resource::<Previews>().large.want.is_some() {
            world.resource_mut::<Previews>().show_large(None);
        }
        return;
    };
    let plan = world.resource_scope(|world: &mut World, mut cache: Mut<ThumbCache>| {
        cache.plan(world.resource::<Studio>(), &path)
    });
    // a graph is drawn as the material it is, live (its key follows the text it is drawn from)
    let plan = match world.get::<LargeAs>(boxed).map(|l| l.0.clone()) {
        Some(how) => Some(Plan {
            key: format!("as:{path}"),
            how,
            render: path.clone(),
        }),
        None => plan,
    };
    let kids: Vec<Entity> = world
        .get::<Children>(boxed)
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    let image = kids
        .iter()
        .copied()
        .find(|k| world.get::<LargeImage>(*k).is_some());
    let note = kids
        .iter()
        .copied()
        .find(|k| world.get::<LargeNote>(*k).is_some());
    let (Some(image), Some(note), Some(plan)) = (image, note, plan) else {
        return;
    };
    // what to show: (picture, text)
    let mut picture: Option<Handle<Image>> = None;
    let mut text = String::new();
    match &plan.how {
        How::Icon(why) => {
            text = if why.is_empty() {
                "No preview for this kind".into()
            } else {
                why.clone()
            }
        }
        how if how.is_gpu() => {
            let job = GpuJob {
                key: format!("large:{}", plan.key),
                how: how.clone(),
                render: plan.render.clone(),
            };
            let (live, failed, handle) = {
                let p = world.resource::<Previews>();
                let same = p.large.want.as_ref() == Some(&job);
                (
                    same && p.large.live,
                    if same { p.large.failed.clone() } else { None },
                    p.large.image.clone(),
                )
            };
            if world.resource::<Previews>().large.want.as_ref() != Some(&job) {
                world.resource_mut::<Previews>().show_large(Some(job));
            }
            if live {
                picture = handle;
            } else {
                text = failed.unwrap_or_else(|| "Preparing the preview\u{2026}".into());
            }
        }
        _ => {
            // a texture, a waveform, a card: the thumbnail, bigger
            world.resource_mut::<Previews>().show_large(None);
            match world.resource::<ThumbCache>().get(&plan.key).cloned() {
                Some(Slot::Ready(h)) => picture = Some(h),
                Some(Slot::Card(c)) => {
                    text = std::iter::once(c.title.clone())
                        .chain(c.lines.iter().cloned())
                        .collect::<Vec<_>>()
                        .join("\n");
                }
                Some(Slot::Failed(why)) => text = why,
                _ => text = "Preparing the preview\u{2026}".into(),
            }
        }
    }
    let gpu = plan.how.is_gpu();
    match picture {
        Some(h) => {
            let size = world
                .resource::<Assets<Image>>()
                .get(&h)
                .map_or(UVec2::splat(1), |i| i.size());
            let (w, hh) = if gpu {
                (LARGE_BOX, LARGE_BOX)
            } else {
                fit(size, LARGE_BOX - 8.0, LARGE_BOX - 8.0)
            };
            if let Some(mut n) = world.get_mut::<Node>(image) {
                n.display = Display::Flex;
                n.width = Val::Px(w);
                n.height = Val::Px(hh);
            }
            if let Some(mut im) = world.get_mut::<ImageNode>(image)
                && im.image != h
            {
                im.image = h;
            }
            if let Some(mut n) = world.get_mut::<Node>(note) {
                n.display = Display::None;
            }
        }
        None => {
            if let Some(mut n) = world.get_mut::<Node>(image) {
                n.display = Display::None;
            }
            if let Some(mut n) = world.get_mut::<Node>(note) {
                n.display = Display::Flex;
            }
            set_text(world, note, &text);
        }
    }
}

/// `size` scaled to fit the box, keeping the ratio, never above its own size by more than 2x.
fn fit(size: UVec2, w: f32, h: f32) -> (f32, f32) {
    let (sw, sh) = (size.x.max(1) as f32, size.y.max(1) as f32);
    let k = (w / sw).min(h / sh).min(2.0);
    ((sw * k).max(1.0), (sh * k).max(1.0))
}

// ---- the virtual lists --------------------------------------------------------------------------

fn virtual_lists(world: &mut World) {
    let lists: Vec<Entity> = world
        .query_filtered::<Entity, With<VList>>()
        .iter(world)
        .collect();
    if lists.is_empty() {
        return;
    }
    let theme = world.resource::<PrismTheme>().clone();
    world.resource_scope(|world: &mut World, mut studio: Mut<Studio>| {
        world.resource_scope(|world: &mut World, mut cache: Mut<ThumbCache>| {
            let studio = studio.bypass_change_detection();
            let cache = cache.bypass_change_detection();
            let mut visible: HashSet<String> = crate::refs::wanted(world);
            visible.extend(cache.pinned.iter().cloned());
            for e in lists {
                update_list(world, &theme, studio, cache, e, &mut visible);
            }
            // work that scrolled out of view is dropped, and asked for again if it comes back
            if let Some(s) = studio.session.as_mut() {
                s.thumbs().want(&visible);
            }
            world.resource_mut::<Previews>().want(&visible);
            cache
                .slots
                .retain(|h, s| !matches!(s, Slot::Pending) || visible.contains(h));
        });
    });
}

/// Where row `i` of the content list is, for a ping (I9): `None` while the list is not on screen.
pub fn locate_content(world: &mut World, i: usize) -> Option<crate::ping::Locate> {
    let (list, g, pool) = world
        .query::<(Entity, &VList)>()
        .iter(world)
        .find(|(_, l)| l.kind == ListKind::Content && l.geom.is_some())
        .and_then(|(e, l)| Some((e, l.geom?, l.pool.clone())))?;
    let row = i / g.cols;
    // a row not yet placed by the virtual list has no cell: the ping scrolls first and finds it
    // on the next frames
    let cell = pool.into_iter().find(|&c| {
        world
            .get::<Cell>(c)
            .is_some_and(|k| k.list == ListKind::Content && k.index == i)
    });
    Some(crate::ping::Locate {
        list,
        top: PAD + row as f32 * g.stride_h,
        h: g.stride_h - GAP,
        view_h: g.view_h,
        cell,
    })
}

fn update_list(
    world: &mut World,
    theme: &PrismTheme,
    studio: &mut Studio,
    cache: &mut ThumbCache,
    e: Entity,
    visible: &mut HashSet<String>,
) {
    let Some(node) = world.get::<ComputedNode>(e) else {
        return;
    };
    let k = node.inverse_scale_factor();
    let (vw, vh) = (node.size().x * k, node.size().y * k);
    if vw < 8.0 || vh < 8.0 {
        return;
    }
    let scroll_y = world.get::<ScrollPosition>(e).map_or(0.0, |s| s.y);
    let (kind, spacer, old_geom, filled) = {
        let l = world.get::<VList>(e).expect("a list");
        (l.kind, l.spacer, l.geom, l.filled)
    };
    let b = &studio.browser;
    let (total, mode, flat) = match kind {
        ListKind::Content => (b.rows.len(), b.mode, b.flat),
        ListKind::Tree => (b.tree.len(), Mode::List, false),
    };
    let bar = 8.0;
    let thumb = b.thumb_size();
    let (grid_w, grid_h, _, _) = dims(thumb);
    let (cols, stride_h, cell_w, pad) = match (kind, mode) {
        (ListKind::Content, Mode::Grid) => (
            (((vw - 2.0 * PAD - bar + GAP) / (grid_w + GAP)).floor() as usize).max(1),
            grid_h + GAP,
            grid_w,
            PAD,
        ),
        (ListKind::Content, Mode::List) => (1, LIST_H, (vw - 2.0 * PAD - bar).max(40.0), PAD),
        (ListKind::Tree, _) => (1, TREE_H, (vw - bar - 8.0).max(40.0), 2.0),
    };
    let rows_total = total.div_ceil(cols);
    let total_h = rows_total as f32 * stride_h + 2.0 * pad;
    let visible_rows = (vh / stride_h).ceil() as usize + 2;
    let geom = Geom {
        kind,
        mode,
        cols,
        stride_h,
        thumb,
        cell_w,
        view_w: vw.round(),
        view_h: vh.round(),
        pool: visible_rows * cols,
        flat,
    };
    if old_geom != Some(geom) {
        // a new pool: the window changed, or grid and list swapped
        let old: Vec<Entity> = world
            .get::<VList>(e)
            .map(|l| l.pool.clone())
            .unwrap_or_default();
        for c in old {
            world.entity_mut(c).despawn();
        }
        let pool: Vec<Entity> = (0..geom.pool)
            .map(|_| spawn_cell(world, theme, e, &geom))
            .collect();
        let mut l = world.get_mut::<VList>(e).expect("a list");
        l.pool = pool;
        l.geom = Some(geom);
        l.filled = None;
    }
    if let Some(mut n) = world.get_mut::<Node>(spacer) {
        let h = Val::Px(total_h.max(1.0));
        if n.height != h {
            n.height = h;
        }
    }
    // the scroll position is the layout's; never trust it past the end of the content
    let scroll_y = scroll_y.clamp(0.0, (total_h - vh).max(0.0));
    let first_row = (scroll_y / stride_h).floor().max(0.0) as usize;
    let first = first_row * cols;
    let key = (first, b.revs.lists, cache.rev);
    let pool = world.get::<VList>(e).expect("a list").pool.clone();
    if filled == Some(key) && old_geom == Some(geom) {
        // texture cells still waiting keep their place in `visible`
        for i in first..(first + pool.len()).min(total) {
            if let (ListKind::Content, Some(r)) = (kind, studio.browser.rows.get(i))
                && let Some(k) = cache.key_of(&r.path)
                && !k.is_empty()
            {
                visible.insert(k.to_string());
            }
        }
        return;
    }
    let mut requests: Vec<Plan> = Vec::new();
    for slot in 0..pool.len() {
        // the item this cell shows: the one in the window whose index is `slot` modulo the pool
        let base = first - first % pool.len().max(1);
        let mut i = base + slot;
        if i < first {
            i += pool.len();
        }
        let cell = pool[slot];
        if i >= total {
            if let Some(mut n) = world.get_mut::<Node>(cell) {
                n.display = Display::None;
            }
            if let Some(mut c) = world.get_mut::<Cell>(cell) {
                c.index = usize::MAX;
            }
            continue;
        }
        let (col, row) = (i % cols, i / cols);
        let (left, top) = match kind {
            ListKind::Content if mode == Mode::Grid => (
                pad + col as f32 * (grid_w + GAP),
                pad + row as f32 * stride_h,
            ),
            _ => (
                if kind == ListKind::Tree { 4.0 } else { pad },
                pad + row as f32 * stride_h,
            ),
        };
        if let Some(mut n) = world.get_mut::<Node>(cell) {
            n.display = Display::Flex;
            n.left = Val::Px(left);
            n.top = Val::Px(top);
        }
        match kind {
            ListKind::Content => {
                let Some(r) = studio.browser.rows.get(i).cloned() else {
                    continue;
                };
                let selected = studio.browser.is_selected(&r.path);
                let main = studio
                    .session()
                    .and_then(|s| s.main_scene())
                    .map(str::to_string);
                let plan = if r.is_dir {
                    None
                } else {
                    cache.plan(studio, &r.path)
                };
                fill_content(
                    world,
                    theme,
                    cache,
                    cell,
                    i,
                    &r,
                    selected,
                    mode,
                    flat,
                    main.as_deref() == Some(r.path.as_str()) && !r.is_dir,
                    plan.as_ref(),
                    thumb,
                    &mut requests,
                );
                if let Some(p) = &plan
                    && !p.key.is_empty()
                {
                    visible.insert(p.key.clone());
                }
            }
            ListKind::Tree => {
                let Some(t) = studio.browser.tree.get(i).cloned() else {
                    continue;
                };
                let selected = studio.browser.dir == t.path && !studio.browser.flat;
                fill_tree(world, theme, cell, i, &t, selected);
            }
        }
    }
    for plan in requests {
        request_plan(studio, cache, &plan);
    }
    if let Some(mut l) = world.get_mut::<VList>(e) {
        l.filled = Some(key);
    }
}

/// Asks for the preview a plan describes: a worker makes a card, a waveform or a texture's image,
/// and looks in the cache for a picture the Studio draws (the renderer is asked when it is not
/// there).
pub(crate) fn request_plan(studio: &mut Studio, cache: &mut ThumbCache, plan: &Plan) {
    let Some(s) = studio.session.as_mut() else {
        return;
    };
    let Some(abs) = s.asset_abs(&plan.render) else {
        return;
    };
    let make = match plan.how {
        How::Image => Make::Image,
        How::Data => Make::Data,
        How::Script => Make::Script,
        How::Input => Make::Input,
        How::Graph => Make::Graph,
        How::Wave => Make::Wave,
        _ => Make::Cached,
    };
    if plan.how.is_gpu() {
        cache.gpu.insert(
            plan.key.clone(),
            GpuJob {
                key: plan.key.clone(),
                how: plan.how.clone(),
                render: plan.render.clone(),
            },
        );
    }
    s.thumbs().request_make(&plan.key, abs, make);
    cache.slots.insert(plan.key.clone(), Slot::Pending);
}

// ---- cells --------------------------------------------------------------------------------------

fn text_bundle(
    theme: &PrismTheme,
    role: TextRole,
    color: bevy::feathers::theme::ThemeToken,
    s: &str,
) -> impl Bundle {
    (
        Text::new(s),
        theme.text(role),
        TextColor(theme.color(color)),
        TextLayout {
            linebreak: LineBreak::NoWrap,
            ..default()
        },
        inert(),
    )
}

fn spawn_cell(world: &mut World, theme: &PrismTheme, list: Entity, g: &Geom) -> Entity {
    let kind = g.kind;
    let root_node = Node {
        position_type: PositionType::Absolute,
        width: Val::Px(g.cell_w),
        height: Val::Px(match (kind, g.mode) {
            (ListKind::Content, Mode::Grid) => dims(g.thumb).1,
            (ListKind::Content, Mode::List) => LIST_H - 2.0,
            (ListKind::Tree, _) => TREE_H,
        }),
        display: Display::None,
        ..default()
    };
    let grid = kind == ListKind::Content && g.mode == Mode::Grid;
    let root = world
        .spawn((
            Node {
                flex_direction: if grid {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                },
                align_items: AlignItems::Center,
                padding: if grid {
                    UiRect::all(Val::Px(6.0))
                } else {
                    UiRect::axes(Val::Px(6.0), Val::Px(0.0))
                },
                column_gap: Val::Px(8.0),
                row_gap: Val::Px(4.0),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..root_node
            },
            BackgroundColor(Color::NONE),
            EntityCursor::System(SystemCursorIcon::Pointer),
            ChildOf(list),
        ))
        .id();
    // the picture: an image over an icon, in a box
    let (box_w, box_h) = if grid {
        let d = dims(g.thumb);
        (d.2, d.3)
    } else if kind == ListKind::Tree {
        (16.0, 16.0)
    } else {
        (28.0, 28.0)
    };
    let tile = world
        .spawn((
            Node {
                width: Val::Px(box_w),
                height: Val::Px(box_h),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                flex_shrink: 0.0,
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(if kind == ListKind::Tree {
                Color::NONE
            } else {
                theme.color(token::SURFACE_HIGH)
            }),
            inert(),
            ChildOf(root),
        ))
        .id();
    let icon_px = if grid {
        28.0
    } else if kind == ListKind::Tree {
        14.0
    } else {
        16.0
    };
    let icon = world
        .spawn((
            Text::new(Icon::File.glyph().to_string()),
            theme.icon(icon_px),
            bevy_prism::inspector::fonts::ICON_LINE_HEIGHT,
            TextColor(theme.color(token::TEXT_SECONDARY)),
            inert(),
            ChildOf(tile),
        ))
        .id();
    let image = world
        .spawn((
            Node {
                width: Val::Px(box_w),
                height: Val::Px(box_h),
                display: Display::None,
                ..default()
            },
            ImageNode::default(),
            inert(),
            ChildOf(tile),
        ))
        .id();
    // the card: a title and a few lines, drawn as text over the tile
    let card = world
        .spawn((
            Node {
                width: Val::Px(box_w),
                height: Val::Px(box_h),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                padding: UiRect::axes(Val::Px(5.0), Val::Px(3.0)),
                overflow: Overflow::clip(),
                display: Display::None,
                ..default()
            },
            inert(),
            ChildOf(tile),
        ))
        .id();
    let card_title = world
        .spawn((
            text_bundle(theme, TextRole::SmallStrong, token::TEXT_PRIMARY, ""),
            Node {
                min_width: Val::Px(0.0),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    let card_lines: [Entity; CARD_LINES] = std::array::from_fn(|_| {
        world
            .spawn((
                text_bundle(theme, TextRole::Caption, token::TEXT_SECONDARY, ""),
                Node {
                    min_width: Val::Px(0.0),
                    ..default()
                },
                ChildOf(card),
            ))
            .id()
    });
    let mut chevron = None;
    if kind == ListKind::Tree {
        // the chevron goes before the folder icon, and is the one part that takes a click
        let ch = world
            .spawn((
                Node {
                    width: Val::Px(16.0),
                    height: Val::Px(TREE_H),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                Chevron,
                EntityCursor::System(SystemCursorIcon::Pointer),
                ChildOf(root),
            ))
            .id();
        world.spawn((
            Text::new(String::new()),
            theme.icon(10.0),
            bevy_prism::inspector::fonts::ICON_LINE_HEIGHT,
            TextColor(theme.color(token::TEXT_TERTIARY)),
            inert(),
            ChildOf(ch),
        ));
        // `ChildOf` order: the chevron was spawned after the tile, so move the tile after it
        world.entity_mut(root).add_child(tile);
        chevron = Some(ch);
    }
    // the text
    let col = world
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: if grid {
                    AlignItems::Center
                } else {
                    AlignItems::FlexStart
                },
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(0.0),
                width: if grid { Val::Percent(100.0) } else { Val::Auto },
                ..default()
            },
            inert(),
            ChildOf(root),
        ))
        .id();
    let name = world
        .spawn((
            text_bundle(
                theme,
                if kind == ListKind::Tree {
                    TextRole::Small
                } else {
                    TextRole::SmallStrong
                },
                token::TEXT_PRIMARY,
                "",
            ),
            Ellipsis::new(""),
            Node {
                min_width: Val::Px(0.0),
                max_width: Val::Percent(100.0),
                ..default()
            },
            ChildOf(col),
        ))
        .id();
    let sub = world
        .spawn((
            text_bundle(theme, TextRole::Caption, token::TEXT_TERTIARY, ""),
            Ellipsis::new(""),
            Node {
                min_width: Val::Px(0.0),
                max_width: Val::Percent(100.0),
                display: if kind == ListKind::Tree {
                    Display::None
                } else {
                    Display::Flex
                },
                ..default()
            },
            ChildOf(col),
        ))
        .id();
    world.entity_mut(root).insert(Cell {
        list: kind,
        index: usize::MAX,
        selected: false,
        parts: Parts {
            image,
            card,
            card_title,
            card_lines,
            icon,
            name,
            sub,
            chevron,
        },
    });
    root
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

fn set_glyph(world: &mut World, e: Entity, icon: Icon) {
    if let Some(mut t) = world.get_mut::<Text>(e) {
        let g = icon.glyph().to_string();
        if t.0 != g {
            t.0 = g;
        }
    }
}

fn set_bg(world: &mut World, e: Entity, c: Color) {
    if let Some(mut b) = world.get_mut::<BackgroundColor>(e)
        && b.0 != c
    {
        b.0 = c;
    }
}

fn select_color(theme: &PrismTheme) -> Color {
    theme.color_a(token::ACCENT_TOOLS, 0.14)
}

#[allow(clippy::too_many_arguments)]
fn fill_content(
    world: &mut World,
    theme: &PrismTheme,
    cache: &ThumbCache,
    cell: Entity,
    index: usize,
    r: &Row,
    selected: bool,
    mode: Mode,
    flat: bool,
    is_main: bool,
    plan: Option<&Plan>,
    thumb: f32,
    requests: &mut Vec<Plan>,
) {
    let parts = {
        let mut c = world.get_mut::<Cell>(cell).expect("a cell");
        c.index = index;
        c.selected = selected;
        c.parts
    };
    set_bg(
        world,
        cell,
        if selected {
            select_color(theme)
        } else {
            Color::NONE
        },
    );
    // the project's main scene (`project.startup_scene`) carries a star and says so
    if is_main {
        set_text(world, parts.name, &format!("\u{2605} {}", r.name));
    } else {
        set_text(world, parts.name, &r.name);
    }
    let sub = if r.is_dir {
        format!("{} item{}", r.items, if r.items == 1 { "" } else { "s" })
    } else {
        let kind = r.kind.as_ref().map_or("", kind_name);
        match (mode, flat) {
            (Mode::List, true) => {
                format!("{} · {kind} · {}", folder_of(&r.folder), size_text(r.size))
            }
            (Mode::List, false) => format!("{kind} · {}", size_text(r.size)),
            (Mode::Grid, true) => folder_of(&r.folder).to_string(),
            (Mode::Grid, false) => kind.to_string(),
        }
    };
    let sub = if is_main {
        format!("{sub} \u{b7} main scene")
    } else if r.kind.as_ref() == Some(&kinds::PREFAB) {
        // a prefab says how many places instance it (F2): the same count as Properties' Used by
        let used = world
            .resource::<Studio>()
            .session()
            .and_then(|s| s.with_library(|l| l.used_by(&r.path).len()))
            .unwrap_or(0);
        format!("{sub} \u{b7} Used by {used}")
    } else {
        sub
    };
    set_text(world, parts.sub, &sub);
    // the picture: the preview of the asset when it has one (an image or a card), else the
    // kind's icon (which is also the placeholder while the preview is made)
    let mut shown = None;
    let mut card = None;
    let mut failure = None;
    if let Some(plan) = plan {
        match &plan.how {
            How::Icon(why) if !why.is_empty() => failure = Some(why.clone()),
            How::Icon(_) => {}
            _ => match cache.get(&plan.key) {
                Some(Slot::Ready(h)) => shown = Some(h.clone()),
                Some(Slot::Card(c)) => card = Some(c.clone()),
                Some(Slot::Failed(why)) => failure = Some(why.clone()),
                Some(Slot::Pending) => {}
                None => requests.push(plan.clone()),
            },
        }
    }
    let (tile_w, tile_h) = match mode {
        Mode::Grid => {
            let d = dims(thumb);
            (d.2, d.3)
        }
        Mode::List => (28.0, 28.0),
    };
    let show = |world: &mut World, e: Entity, on: bool| {
        if let Some(mut n) = world.get_mut::<Node>(e) {
            let d = if on { Display::Flex } else { Display::None };
            if n.display != d {
                n.display = d;
            }
        }
    };
    if let Some(c) = &card {
        // a card: the icon of the kind is its first line, the title and lines follow
        show(world, parts.image, false);
        show(world, parts.icon, false);
        show(world, parts.card, true);
        if let Some(mut n) = world.get_mut::<Node>(parts.card) {
            n.width = Val::Px(tile_w);
            n.height = Val::Px(tile_h);
            // a list row is too small for text: the card shows its title only
            n.padding = if mode == Mode::List {
                UiRect::all(Val::Px(0.0))
            } else {
                UiRect::axes(Val::Px(5.0), Val::Px(3.0))
            };
            n.align_items = if c.mono {
                AlignItems::FlexStart
            } else {
                AlignItems::Center
            };
        }
        set_text(world, parts.card_title, &c.title);
        show(world, parts.card_title, mode == Mode::Grid && !c.mono);
        let room = if mode == Mode::List {
            0
        } else {
            (((tile_h - 8.0) / 13.0).floor() as usize)
                .saturating_sub(usize::from(!c.mono))
                .clamp(1, CARD_LINES)
        };
        for (k, line) in parts.card_lines.iter().enumerate() {
            let text = c.lines.get(k).map(String::as_str).unwrap_or("");
            set_text(world, *line, text);
            show(world, *line, k < room && !text.is_empty());
            let role = if c.mono {
                TextRole::MonoSmall
            } else {
                TextRole::Caption
            };
            world.entity_mut(*line).insert(theme.text(role));
        }
    } else {
        show(world, parts.card, false);
        match shown {
            Some(handle) => {
                let size = world
                    .resource::<Assets<Image>>()
                    .get(&handle)
                    .map_or(UVec2::splat(1), |i| i.size());
                let (w, h) = fit(size, tile_w - 4.0, tile_h - 4.0);
                if let Some(mut n) = world.get_mut::<Node>(parts.image) {
                    n.display = Display::Flex;
                    n.width = Val::Px(w);
                    n.height = Val::Px(h);
                }
                if let Some(mut im) = world.get_mut::<ImageNode>(parts.image)
                    && im.image != handle
                {
                    im.image = handle;
                }
                show(world, parts.icon, false);
            }
            None => {
                show(world, parts.image, false);
                show(world, parts.icon, true);
                set_glyph(
                    world,
                    parts.icon,
                    if r.is_dir {
                        Icon::Folder
                    } else {
                        r.kind.as_ref().map_or(Icon::File, kind_icon)
                    },
                );
            }
        }
    }
    // folders take drops
    if r.is_dir {
        world.entity_mut(cell).insert(DropDir(r.path.clone()));
    } else {
        world.entity_mut(cell).remove::<DropDir>();
    }
    let tip = Tooltip::new(r.path.clone());
    let tip = match failure {
        Some(why) => tip.body(why),
        None => tip,
    };
    sync_package_badge(world, theme, cell, &r.path);
    world
        .entity_mut(cell)
        .insert((tip, ContextMenu::new(menu_for(r, selected, is_main))));
}

/// The small cube on the corner of a cell whose asset lives in an installed package (K1): the
/// file is read-only, *Make local copy* is how it is edited. Cells are reused between rows, so the
/// badge is added and removed to match.
#[derive(Component)]
pub(crate) struct PackageBadge;

fn sync_package_badge(world: &mut World, theme: &PrismTheme, cell: Entity, path: &str) {
    let existing: Option<Entity> = world
        .get::<Children>(cell)
        .and_then(|c| c.iter().find(|e| world.get::<PackageBadge>(*e).is_some()));
    let want = prism_studio_core::project::is_package_path(path);
    match (want, existing) {
        (true, None) => {
            let badge = world
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(2.0),
                        right: Val::Px(2.0),
                        padding: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::SURFACE_HIGH)),
                    PackageBadge,
                    Pickable::IGNORE,
                    crate::ui::tid("studio.assets.badge"),
                    ChildOf(cell),
                ))
                .id();
            world.spawn((
                Text::new(Icon::Cube.glyph().to_string()),
                theme.icon(11.0),
                bevy_prism::inspector::fonts::ICON_LINE_HEIGHT,
                TextColor(theme.color(token::ACCENT_TOOLS)),
                inert(),
                ChildOf(badge),
            ));
        }
        (false, Some(e)) => world.entity_mut(e).despawn(),
        _ => {}
    }
}

fn folder_of(f: &str) -> &str {
    if f.is_empty() { "assets" } else { f }
}

fn menu_for(r: &Row, _selected: bool, is_main: bool) -> Vec<MenuItem> {
    let mut scene_items: Vec<MenuItem> = Vec::new();
    if !r.is_dir && r.path.ends_with(".prefab.ron") {
        // A prefab is instanced (§1.8): into the scene, or varied.
        scene_items.push(
            MenuEntry::new("add_to_scene", "Add to the scene")
                .icon(Icon::Link)
                .into(),
        );
        scene_items.push(
            MenuEntry::new("new_variant", "New variant")
                .icon(Icon::Copy)
                .into(),
        );
        scene_items.push(MenuItem::Separator);
    }
    if !r.is_dir && r.path.ends_with(".scene.ron") {
        if !is_main {
            scene_items.push(
                MenuEntry::new("set_main", "Set as main scene")
                    .icon(Icon::Check)
                    .into(),
            );
        }
        scene_items.push(MenuItem::Separator);
    }
    if !r.is_dir && r.path.ends_with(".data.ron") {
        // A data asset can be inherited from (S9).
        scene_items.push(
            MenuEntry::new("new_child", "New child")
                .icon(Icon::Copy)
                .into(),
        );
        scene_items.push(MenuItem::Separator);
    }
    let mut items = vec![
        MenuEntry::new(
            "open",
            if r.is_dir {
                "Open folder"
            } else if r.path.ends_with(".prefab.ron") {
                "Open prefab"
            } else {
                "Open"
            },
        )
        .icon(Icon::File)
        .into(),
        MenuItem::Separator,
    ];
    items.extend(scene_items);
    if prism_studio_core::project::is_package_path(&r.path) {
        // read-only: copy it into the project to edit it (K1)
        items.push(
            MenuEntry::new("make_copy", "Make local copy")
                .icon(Icon::Copy)
                .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            MenuEntry::new("finder", "Show in Finder")
                .icon(Icon::ExternalLink)
                .into(),
        );
        return items;
    }
    items.extend(menu_rest());
    items
}

fn menu_rest() -> Vec<MenuItem> {
    vec![
        MenuEntry::new("rename", "Rename")
            .icon(Icon::Edit)
            .shortcut("F2")
            .into(),
        MenuEntry::new("delete", "Delete")
            .icon(Icon::Trash)
            .shortcut("\u{232b}")
            .into(),
        MenuItem::Separator,
        MenuEntry::new("history", "Show history")
            .icon(Icon::History)
            .into(),
        MenuEntry::new("finder", "Show in Finder")
            .icon(Icon::ExternalLink)
            .into(),
    ]
}

fn fill_tree(
    world: &mut World,
    theme: &PrismTheme,
    cell: Entity,
    index: usize,
    t: &crate::browser::TreeRow,
    selected: bool,
) {
    let parts = {
        let mut c = world.get_mut::<Cell>(cell).expect("a cell");
        c.index = index;
        c.selected = selected;
        c.parts
    };
    set_bg(
        world,
        cell,
        if selected {
            select_color(theme)
        } else {
            Color::NONE
        },
    );
    if let Some(mut n) = world.get_mut::<Node>(cell) {
        n.padding.left = Val::Px(6.0 + t.depth as f32 * 12.0);
    }
    set_text(world, parts.name, &t.name);
    set_glyph(world, parts.icon, Icon::Folder);
    if let Some(ch) = parts.chevron {
        let glyph = if t.has_children {
            if t.open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            }
        } else {
            Icon::Minus
        };
        let kid = world.get::<Children>(ch).and_then(|c| c.iter().next());
        if let Some(kid) = kid {
            if t.has_children {
                set_glyph(world, kid, glyph);
            } else if let Some(mut tx) = world.get_mut::<Text>(kid) {
                tx.0.clear();
            }
        }
    }
    world.entity_mut(cell).insert(DropDir(t.path.clone()));
}

// ---- the pointer --------------------------------------------------------------------------------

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

/// The path a cell shows now.
fn path_of(studio: &Studio, cell: &Cell) -> Option<String> {
    match cell.list {
        ListKind::Content => studio.browser.rows.get(cell.index).map(|r| r.path.clone()),
        ListKind::Tree => studio.browser.tree.get(cell.index).map(|t| t.path.clone()),
    }
}

fn on_cell_click(
    ev: On<PointerClick>,
    cells: Query<&Cell>,
    chevrons: Query<&ChildOf, With<Chevron>>,
    studio: Res<Studio>,
    keys: Res<ButtonInput<KeyCode>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Primary {
        return;
    }
    let target = ev.event_target();
    if let Ok(parent) = chevrons.get(target) {
        // the chevron opens or closes the folder and nothing else
        if let Ok(cell) = cells.get(parent.parent())
            && let Some(path) = path_of(&studio, cell)
        {
            out.write(cmd(AssetCmd::ToggleDir(path)));
        }
        return;
    }
    let Ok(cell) = cells.get(target) else { return };
    let Some(path) = path_of(&studio, cell) else {
        return;
    };
    match cell.list {
        ListKind::Tree => {
            out.write(cmd(AssetCmd::GoTo(path)));
        }
        ListKind::Content => {
            if ev.count >= 2 {
                out.write(cmd(AssetCmd::Open(path)));
            } else {
                let (extend, range) = modifiers(&keys);
                out.write(cmd(AssetCmd::Click {
                    path,
                    extend,
                    range,
                }));
            }
        }
    }
}

/// A secondary press selects the row it is on (when it is not selected already), so the context
/// menu acts on it.
fn on_cell_press(
    ev: On<PointerPress>,
    cells: Query<&Cell>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    if ev.button != PointerButton::Secondary {
        return;
    }
    let Ok(cell) = cells.get(ev.event_target()) else {
        return;
    };
    if cell.list != ListKind::Content || cell.selected {
        return;
    }
    if let Some(path) = path_of(&studio, cell) {
        out.write(cmd(AssetCmd::Click {
            path,
            extend: false,
            range: false,
        }));
    }
}

fn on_cell_menu(
    ev: On<MenuChosen>,
    cells: Query<&Cell>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(cell) = cells.get(ev.entity) else {
        return;
    };
    let Some(path) = path_of(&studio, cell) else {
        return;
    };
    let command = match ev.id.as_ref() {
        "open" => AssetCmd::Open(path),
        "add_to_scene" => AssetCmd::AddToScene(path),
        "new_variant" => AssetCmd::NewVariant(path),
        "set_main" => AssetCmd::SetMainScene(Some(path)),
        "new_child" => AssetCmd::NewDataChild(path),
        "make_copy" => AssetCmd::MakeLocalCopy,
        "rename" => AssetCmd::Rename,
        "delete" => AssetCmd::Delete,
        "history" => AssetCmd::ShowHistory(path),
        "finder" => AssetCmd::ShowInFinder(path),
        _ => return,
    };
    out.write(cmd(command));
}

/// A pressed cell that has moved past [`crate::drag::DRAG_THRESHOLD`] is dragged: its payload and
/// its ghost start here, never on the press (a click that jitters must not move a file), and the
/// ghost follows the pointer after.
#[allow(clippy::too_many_arguments)]
fn on_drag(
    ev: On<PointerDrag>,
    cells: Query<&Cell>,
    mut studio: ResMut<Studio>,
    mut ghost: ResMut<Ghost>,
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
        || studio.browser.drag.is_some()
        || !crate::drag::is_drag(ev.distance / k)
    {
        return;
    }
    let Ok(cell) = cells.get(ev.event_target()) else {
        return;
    };
    if cell.list != ListKind::Content {
        return;
    }
    let Some(path) = path_of(&studio, cell) else {
        return;
    };
    let paths = if studio.browser.is_selected(&path) {
        studio.browser.selection.clone()
    } else {
        vec![path.clone()]
    };
    let label = match paths.as_slice() {
        [one] => name_of(one).to_string(),
        many => format!("{} items", many.len()),
    };
    studio.bypass_change_detection().browser.drag = Some(paths);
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
            ui::tid("studio.assets.ghost"),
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
    mut ghost: ResMut<Ghost>,
    mut commands: Commands,
) {
    if studio.browser.drag.is_some() {
        studio.bypass_change_detection().browser.drag = None;
    }
    if let Some(g) = ghost.0.take() {
        commands.entity(g).despawn();
    }
}

fn on_drag_enter(
    ev: On<PointerDragEnter>,
    targets: Query<&DropDir>,
    mut colors: Query<&mut BackgroundColor>,
    studio: Res<Studio>,
    theme: Res<PrismTheme>,
) {
    if studio.browser.drag.is_none() || targets.get(ev.event_target()).is_err() {
        return;
    }
    if let Ok(mut bg) = colors.get_mut(ev.event_target()) {
        bg.0 = theme.color_a(token::ACCENT_TOOLS, 0.35);
    }
}

fn on_drag_leave(
    ev: On<PointerDragLeave>,
    targets: Query<&DropDir>,
    cells: Query<&Cell>,
    mut colors: Query<&mut BackgroundColor>,
    theme: Res<PrismTheme>,
) {
    if targets.get(ev.event_target()).is_err() {
        return;
    }
    if let Ok(mut bg) = colors.get_mut(ev.event_target()) {
        let selected = cells.get(ev.event_target()).is_ok_and(|c| c.selected);
        bg.0 = if selected {
            select_color(&theme)
        } else {
            Color::NONE
        };
    }
}

/// What dropping the dragged assets on `target` does: a move into that folder.
pub fn drop_command(studio: &Studio, dir: &str) -> Option<StudioCommand> {
    let paths = studio.browser.drag.clone()?;
    Some(cmd(AssetCmd::Move {
        paths,
        dir: dir.to_string(),
    }))
}

fn on_drop(
    ev: On<PointerDragDrop>,
    targets: Query<&DropDir>,
    studio: Res<Studio>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(DropDir(dir)) = targets.get(ev.event_target()) else {
        return;
    };
    if let Some(c) = drop_command(&studio, dir) {
        out.write(c);
    }
}

// ---- the controls -------------------------------------------------------------------------------

fn on_search(
    ev: On<SearchChanged>,
    fields: Query<(), With<BrowserSearch>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if fields.get(ev.entity).is_ok() {
        out.write(cmd(AssetCmd::Search(ev.text.clone())));
    }
}

fn on_kind_chip(
    ev: On<ValueChange<bool>>,
    chips: Query<&KindChip>,
    switches: Query<&SrgbToggle>,
    mut out: MessageWriter<StudioCommand>,
) {
    if let Ok(chip) = chips.get(ev.source) {
        out.write(cmd(match &chip.0 {
            Some(k) => AssetCmd::ToggleKind(k.clone()),
            None => AssetCmd::ClearKinds,
        }));
    } else if let Ok(SrgbToggle(path)) = switches.get(ev.source) {
        out.write(cmd(AssetCmd::SetImport {
            path: path.clone(),
            edit: ImportEdit::Srgb(ev.value),
        }));
    }
}

fn on_srgb(_ev: On<ValueChange<bool>>) {}

fn on_sampler(
    ev: On<ValueChange<usize>>,
    choices: Query<&SamplerChoice>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(SamplerChoice(path)) = choices.get(ev.source) else {
        return;
    };
    if let Some(s) = Sampler::PRESETS.get(ev.value) {
        out.write(cmd(AssetCmd::SetImport {
            path: path.clone(),
            edit: ImportEdit::Sampler(*s),
        }));
    }
}

fn on_name_text(
    ev: On<NotesChanged>,
    fields: Query<(), With<NameField>>,
    mut out: MessageWriter<StudioCommand>,
) {
    if fields.get(ev.entity).is_ok() {
        out.write(cmd(AssetCmd::EntryText(ev.text.clone())));
    }
}

// ---- keys ---------------------------------------------------------------------------------------

/// `F2`, `Delete` and `Enter` on the Assets page; `Enter` and `Esc` in the asset prompts.
pub fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    dock: Option<Res<crate::dock::DockState>>,
    studio: Res<Studio>,
    focus: Option<Res<InputFocus>>,
    editables: Query<(), With<EditableText>>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Some(keys) = keys else { return };
    let asset_prompt = matches!(
        studio.prompts.front(),
        Some(Prompt::Name | Prompt::DeleteAssets | Prompt::SaveFirst)
    );
    if asset_prompt {
        if keys.just_pressed(KeyCode::Escape) {
            out.write(cmd(AssetCmd::CancelPrompt));
        } else if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
            out.write(cmd(match studio.prompts.front() {
                Some(Prompt::Name) => AssetCmd::EntrySubmit,
                Some(Prompt::DeleteAssets) => AssetCmd::ConfirmDelete,
                _ => AssetCmd::SaveAndRetry,
            }));
        }
        return;
    }
    let on = dock.is_some_and(|d| d.focused.as_deref() == Some(pages::ASSETS.id()));
    if !on || !studio.is_open() || !studio.prompts.is_empty() {
        return;
    }
    if focus
        .and_then(|f| f.get())
        .is_some_and(|e| editables.contains(e))
    {
        return;
    }
    if keys.just_pressed(KeyCode::F2) {
        out.write(cmd(AssetCmd::Rename));
    } else if keys.just_pressed(KeyCode::Delete) || keys.just_pressed(KeyCode::Backspace) {
        out.write(cmd(AssetCmd::Delete));
    } else if keys.just_pressed(KeyCode::Enter)
        && let Some(p) = studio.browser.single()
    {
        out.write(cmd(AssetCmd::Open(p.to_string())));
    }
}

// ---- the prompts --------------------------------------------------------------------------------

/// The asset prompts: the name of a folder, material or rename; deleting what something uses;
/// saving first. Called by `workspace::build_prompt`.
pub fn build_prompt(
    c: &mut Commands,
    theme: &PrismTheme,
    card: Entity,
    studio: &Studio,
    prompt: &Prompt,
) {
    let b = &studio.browser;
    let title_text = |c: &mut Commands, t: String| {
        c.spawn((
            Text::new(t),
            theme.text(TextRole::Title),
            TextColor(theme.color(token::TEXT_PRIMARY)),
            ChildOf(card),
        ));
    };
    let body_text = |c: &mut Commands, t: String, color| {
        c.spawn((
            Text::new(t),
            theme.text(TextRole::Body),
            TextColor(theme.color(color)),
            ChildOf(card),
        ));
    };
    let mut buttons: Vec<(&str, AssetCmd, ButtonKind)> = Vec::new();
    match prompt {
        Prompt::Name => {
            let Some(entry) = &b.entry else { return };
            let (title, go, hint) = match &entry.action {
                NameAction::NewFolder { parent } => (
                    "New folder".to_string(),
                    "Create",
                    format!("in {}", if parent.is_empty() { "assets" } else { parent }),
                ),
                NameAction::NewScene { parent } => (
                    "New scene".to_string(),
                    "Create",
                    format!(
                        "in {} (the .scene.ron is added)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::NewScript { parent } => (
                    "New script".to_string(),
                    "Create",
                    format!(
                        "in {} (a behaviour; the .gobo is added)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::NewGraph { parent } => (
                    "New shader graph".to_string(),
                    "Create",
                    format!(
                        "in {} (the .pgraph is added)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::NewPostGraph { parent } => (
                    "New post-process graph".to_string(),
                    "Create",
                    format!(
                        "in {} (the .pgraph is added; a camera effect names it)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::NewInput { parent } => (
                    "New input map".to_string(),
                    "Create",
                    format!(
                        "in {} (the .input.ron is added)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::NewTyped { parent, ty } => (
                    ty.title().to_string(),
                    "Create",
                    format!(
                        "in {} ({}; the {} is added)",
                        if parent.is_empty() { "assets" } else { parent },
                        ty.hint(),
                        ty.ext()
                    ),
                ),
                NameAction::NewVariant { parent, base } => (
                    format!("New variant of {}", name_of(base)),
                    "Create",
                    format!(
                        "in {} (a prefab with a base and a patch; the .prefab.ron is added)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::NewData {
                    parent,
                    ty,
                    inherits,
                } => (
                    match inherits {
                        Some(p) => format!("New child of {}", name_of(p)),
                        None => format!("New {} data asset", ty.rsplit("::").next().unwrap_or(ty)),
                    },
                    "Create",
                    format!(
                        "in {} (the .data.ron is added; {})",
                        if parent.is_empty() { "assets" } else { parent },
                        match inherits {
                            Some(_) => format!("a {ty} that sets nothing yet"),
                            None => format!("a {ty} with its defaults"),
                        }
                    ),
                ),
                NameAction::NewMaterial { parent } => (
                    "New material".to_string(),
                    "Create",
                    format!(
                        "in {} (the .mat.ron is added)",
                        if parent.is_empty() { "assets" } else { parent }
                    ),
                ),
                NameAction::Rename { path, ext } => (
                    format!("Rename {}", name_of(path)),
                    "Rename",
                    if ext.is_empty() {
                        "Every file inside keeps its place; their references are rewritten."
                            .to_string()
                    } else {
                        format!(
                            "The extension {ext} stays. Every file that points at it is rewritten."
                        )
                    },
                ),
            };
            title_text(c, title);
            body_text(c, hint, token::TEXT_SECONDARY);
            let field = spawn_notes_field(c, theme, card, "studio.prompt.name", &entry.text, 1.0);
            c.entity(field).insert(NameField);
            c.queue(move |w: &mut World| {
                if let Some(mut f) = w.get_resource_mut::<InputFocus>() {
                    f.set(field, bevy::input_focus::FocusCause::Auto);
                }
            });
            if let Some(err) = &entry.error {
                body_text(c, err.clone(), token::STATUS_ERROR);
            }
            buttons.push((go, AssetCmd::EntrySubmit, ButtonKind::Primary));
        }
        Prompt::DeleteAssets => {
            let Some(Confirm::Delete(plan)) = &b.confirm else {
                return;
            };
            let what = match plan.items.as_slice() {
                [one] => name_of(&one.path).to_string(),
                many => format!("{} items", many.len()),
            };
            let users = plan.referrers();
            title_text(c, format!("Delete {what}?"));
            body_text(
                c,
                format!(
                    "{} asset{} still use{} it. Deleting leaves {} with a missing reference:",
                    users.len(),
                    if users.len() == 1 { "" } else { "s" },
                    if users.len() == 1 { "s" } else { "" },
                    if users.len() == 1 { "it" } else { "them" },
                ),
                token::TEXT_SECONDARY,
            );
            let list = c
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        padding: UiRect::all(Val::Px(8.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(theme.color(token::SURFACE_HIGH)),
                    ui::tid("studio.prompt.users"),
                    ChildOf(card),
                ))
                .id();
            for u in users.iter().take(8) {
                let lines = u
                    .lines
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                ui::label(
                    c,
                    theme,
                    list,
                    TextRole::MonoSmall,
                    token::TEXT_PRIMARY,
                    format!("{}  :{lines}", u.path),
                );
            }
            if users.len() > 8 {
                ui::label(
                    c,
                    theme,
                    list,
                    TextRole::Caption,
                    token::TEXT_TERTIARY,
                    format!("… and {} more", users.len() - 8),
                );
            }
            body_text(
                c,
                "It goes to .prism/trash, and Undo brings it back.".into(),
                token::TEXT_TERTIARY,
            );
            buttons.push((
                "Delete anyway",
                AssetCmd::ConfirmDelete,
                ButtonKind::Primary,
            ));
        }
        Prompt::SaveFirst => {
            let Some(Confirm::SaveFirst { files, .. }) = &b.confirm else {
                return;
            };
            title_text(
                c,
                format!(
                    "{} open document{} with unsaved changes",
                    files.len(),
                    if files.len() == 1 { "" } else { "s" }
                ),
            );
            body_text(
                c,
                "This changes text inside them. Save them first, so nothing is lost:".into(),
                token::TEXT_SECONDARY,
            );
            let list = ui::vbox(c, card, 2.0);
            for f in files.iter().take(8) {
                ui::label(
                    c,
                    theme,
                    list,
                    TextRole::MonoSmall,
                    token::TEXT_PRIMARY,
                    f.as_str(),
                );
            }
            buttons.push((
                "Save and continue",
                AssetCmd::SaveAndRetry,
                ButtonKind::Primary,
            ));
        }
        _ => return,
    }
    buttons.push(("Cancel", AssetCmd::CancelPrompt, ButtonKind::Ghost));
    let row = ui::hbox(c, card, 8.0);
    c.entity(row).insert(Node {
        margin: UiRect::top(Val::Px(6.0)),
        column_gap: Val::Px(8.0),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::FlexEnd,
        ..default()
    });
    for (i, (label, command, kind)) in buttons.into_iter().enumerate() {
        ui::button(
            c,
            theme,
            row,
            format!("studio.prompt.{i}"),
            label,
            None,
            None,
            kind,
            cmd(command),
            true,
        );
    }
}

// ---- probes for the scripted check -------------------------------------------------------------

/// What the scripted check can ask of the page without knowing its entities.
pub mod probe {
    use super::*;

    /// Content cells that show a row, and the pool's size (the nodes the content costs).
    pub fn content_cells(world: &mut World) -> (usize, usize) {
        let lists: Vec<(Vec<Entity>, ListKind)> = world
            .query::<&VList>()
            .iter(world)
            .map(|l| (l.pool.clone(), l.kind))
            .collect();
        let mut shown = 0;
        let mut pool = 0;
        for (cells, kind) in lists {
            if kind != ListKind::Content {
                continue;
            }
            pool += cells.len();
            shown += cells
                .iter()
                .filter(|c| {
                    world
                        .get::<Cell>(**c)
                        .is_some_and(|c| c.index != usize::MAX)
                })
                .count();
        }
        (shown, pool)
    }

    /// Every UI entity the page spawned: the root and everything under it.
    pub fn page_entities(world: &mut World) -> usize {
        let roots: Vec<Entity> = world
            .query_filtered::<Entity, With<BrowserRoot>>()
            .iter(world)
            .collect();
        fn count(world: &World, e: Entity) -> usize {
            1 + world
                .get::<Children>(e)
                .map(|c| c.iter().map(|k| count(world, k)).sum())
                .unwrap_or(0)
        }
        roots.into_iter().map(|r| count(world, r)).sum()
    }

    /// The scroll area of the content, to scroll it.
    pub fn content_scroll(world: &mut World) -> Option<Entity> {
        world
            .query::<(Entity, &VList)>()
            .iter(world)
            .find(|(_, l)| l.kind == ListKind::Content)
            .map(|(e, _)| e)
    }

    /// How many thumbnails are images now.
    pub fn thumbs_ready(world: &World) -> usize {
        world
            .resource::<ThumbCache>()
            .slots
            .values()
            .filter(|s| matches!(s, Slot::Ready(_)))
            .count()
    }

    /// Types in the search field, as the keyboard would (the field reports the change itself).
    pub fn set_search(world: &mut World, text: &str) -> bool {
        let field = world
            .query_filtered::<&bevy_prism::inspector::widgets::kit::SearchField, With<BrowserSearch>>()
            .iter(world)
            .next()
            .map(|f| f.input);
        let Some(input) = field else { return false };
        if let Some(mut e) = world.get_mut::<EditableText>(input) {
            e.editor_mut().set_text(text);
            e.queue_edit(bevy::text::TextEdit::TextEnd(false));
            return true;
        }
        false
    }

    /// What the search field looks like, for a failure message.
    pub fn search_debug(world: &mut World) -> String {
        let marked = world
            .query_filtered::<Entity, With<BrowserSearch>>()
            .iter(world)
            .count();
        let fields = world
            .query::<&bevy_prism::inspector::widgets::kit::SearchField>()
            .iter(world)
            .map(|f| f.input)
            .collect::<Vec<_>>();
        let editable = fields
            .iter()
            .filter(|e| world.get::<EditableText>(**e).is_some())
            .count();
        format!(
            "{marked} marked, {} search fields, {editable} with an EditableText",
            fields.len()
        )
    }

    /// Turns a kind chip on (`None` is "All"), through the chip's own change event.
    pub fn click_chip(world: &mut World, kind: Option<&str>) -> bool {
        let chip = world
            .query::<(Entity, &KindChip)>()
            .iter(world)
            .find(|(_, c)| c.0.as_deref() == kind)
            .map(|(e, _)| e);
        let Some(chip) = chip else { return false };
        world.trigger(ValueChange {
            source: chip,
            value: true,
            is_final: true,
        });
        true
    }

    /// Flips the sRGB switch of the details, through its change event.
    pub fn set_srgb(world: &mut World, on: bool) -> bool {
        let sw = world
            .query_filtered::<Entity, With<SrgbToggle>>()
            .iter(world)
            .next();
        let Some(sw) = sw else { return false };
        world.trigger(ValueChange {
            source: sw,
            value: on,
            is_final: true,
        });
        true
    }

    /// Every text under the details region.
    pub fn detail_texts(world: &mut World) -> Vec<String> {
        let regions: Vec<Entity> = world
            .query::<(Entity, &crate::scene_ui::HRegion)>()
            .iter(world)
            .filter(|(_, r)| **r == crate::scene_ui::HRegion::Details)
            .map(|(e, _)| e)
            .collect();
        let mut out = Vec::new();
        fn walk(world: &World, e: Entity, out: &mut Vec<String>) {
            if let Some(t) = world.get::<Text>(e) {
                out.push(t.0.clone());
            }
            if let Some(c) = world.get::<Children>(e) {
                for k in c.iter() {
                    walk(world, k, out);
                }
            }
        }
        for r in regions {
            walk(world, r, &mut out);
        }
        out
    }

    /// Whether any text in the window contains `needle` (a prompt's list, a label).
    pub fn any_text(world: &mut World, needle: &str) -> bool {
        world
            .query::<&Text>()
            .iter(world)
            .any(|t| t.0.contains(needle))
    }

    /// The dependency links of the details: the asset each reveals.
    pub fn links(world: &mut World) -> Vec<String> {
        world
            .query_filtered::<&ui::Clickable, With<Link>>()
            .iter(world)
            .filter_map(|c| match &c.command {
                StudioCommand::Assets(AssetCmd::Reveal(p)) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    /// The dropped-on folder of a cell of the tree or the content: the target of a drag.
    pub fn drop_target(world: &mut World, dir: &str) -> Option<Entity> {
        world
            .query::<(Entity, &DropDir)>()
            .iter(world)
            .find(|(_, d)| d.0 == dir)
            .map(|(e, _)| e)
    }
}

#[allow(dead_code)]
fn _unused(_: &KindId, _: &Browser) {}
