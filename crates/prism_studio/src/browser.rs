//! The asset browser's model (S3): what the page shows and what each command on it does, in plain
//! Rust, so the tests below drive it with no window.
//!
//! [`Browser`] holds the user's choices (the search text, the kind chips, the current folder, grid
//! or list, the selection, which tree folders are open) and the rows derived from them and from the
//! session's [`Library`]. A row is a folder or an asset; with a search text or a kind chip on, the
//! rows are **every asset under the current folder that matches**, best first (a flat result, the
//! way every editor's search works); otherwise they are the folder's own contents, folders first.
//!
//! Search is `prism_inspector_core::fuzzy`, the matcher of the command palette: the file name is
//! the title (it counts most), the path is the keywords (so `tex moss` finds `textures/moss.png`)
//! and the kind's name is the category.
//!
//! Every change bumps the counter of what it changes ([`BRevs`]), and the page rebuilds only that
//! region: typing in the search field must not rebuild the field.

use std::collections::BTreeSet;
use std::path::PathBuf;

use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector_core::fuzzy::{Haystack, rank};
use prism_studio_core::import::{ImportEdit, Sampler};
use prism_studio_core::kind::{KindId, KindRegistry, kinds};
use prism_studio_core::library::Library;
use prism_studio_core::ops::{DeletePlan, OpError, check_name, join, name_of, parent_of};
use prism_studio_core::session::LibraryStatus;

use crate::commands::{Effect, StudioCommand, toast_err, toast_ok};
use crate::model::{Prompt, Studio};

/// Grid of thumbnails, or a list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Cells with a thumbnail and a name.
    #[default]
    Grid,
    /// One line per asset, with its folder, kind and size.
    List,
}

/// The asset kinds the browser makes from a name alone (the others have their own commands).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewKind {
    /// A `.prefab.ron`: one root entity.
    Prefab,
    /// A `.vfx.ron`.
    Vfx,
    /// A `.ui.ron`.
    Ui,
    /// A `.style.ron`.
    Style,
}

impl NewKind {
    /// Every kind, in the order of the New menu.
    pub const ALL: [NewKind; 4] = [NewKind::Prefab, NewKind::Vfx, NewKind::Ui, NewKind::Style];

    /// The extension the file gets.
    pub fn ext(self) -> &'static str {
        match self {
            NewKind::Prefab => ".prefab.ron",
            NewKind::Vfx => ".vfx.ron",
            NewKind::Ui => ".ui.ron",
            NewKind::Style => ".style.ron",
        }
    }

    /// The prompt's title.
    pub fn title(self) -> &'static str {
        match self {
            NewKind::Prefab => "New prefab",
            NewKind::Vfx => "New VFX",
            NewKind::Ui => "New UI document",
            NewKind::Style => "New style sheet",
        }
    }

    /// The menu entry.
    pub fn label(self) -> &'static str {
        match self {
            NewKind::Prefab => "Prefab",
            NewKind::Vfx => "VFX",
            NewKind::Ui => "UI document",
            NewKind::Style => "Style sheet",
        }
    }

    /// The folder it goes in when the browser is at the root.
    pub fn folder(self) -> &'static str {
        match self {
            NewKind::Prefab => "prefabs",
            NewKind::Vfx => "vfx",
            NewKind::Ui | NewKind::Style => "ui",
        }
    }

    /// The name the prompt starts with.
    pub fn name(self) -> &'static str {
        match self {
            NewKind::Prefab => "new_prefab",
            NewKind::Vfx => "spark",
            NewKind::Ui => "menu",
            NewKind::Style => "theme",
        }
    }

    /// What the prompt says about it.
    pub fn hint(self) -> &'static str {
        match self {
            NewKind::Prefab => "one root entity, made to be instanced",
            NewKind::Vfx => "emitters and tracks",
            NewKind::Ui => "a tree of widgets",
            NewKind::Style => "tokens and classes for UI documents",
        }
    }

    fn make(
        self,
        s: &mut prism_studio_core::session::Session,
        parent: &str,
        name: &str,
    ) -> Result<prism_studio_core::ops::Applied, prism_studio_core::ops::OpError> {
        match self {
            NewKind::Prefab => s.create_prefab(parent, name),
            NewKind::Vfx => s.create_vfx(parent, name),
            NewKind::Ui => s.create_ui(parent, name),
            NewKind::Style => s.create_style(parent, name),
        }
    }
}

/// What a user can do on the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum AssetCmd {
    /// The search text changed.
    Search(String),
    /// Turn a kind chip on or off (the kind's name).
    ToggleKind(String),
    /// Turn every kind chip off.
    ClearKinds,
    /// Copy the selected package files (read-only) into the project so they can be edited (K1).
    MakeLocalCopy,
    /// Grid or list.
    SetMode(Mode),
    /// The size of the thumbnails of the grid, px (the slider of the toolbar).
    SetThumb(f32),
    /// Go to a folder (`""` is the root).
    GoTo(String),
    /// Open or close a folder of the tree.
    ToggleDir(String),
    /// A click on a row (an asset or a folder), with the modifier keys.
    Click {
        /// The path.
        path: String,
        /// `Cmd` or `Ctrl`: add or remove it.
        extend: bool,
        /// `Shift`: from the last click to this one.
        range: bool,
    },
    /// Select this asset, going to its folder first (a link of the dependency view).
    Reveal(String),
    /// Show where this asset is (its folder, scrolled into view, a pulse) without touching the
    /// selection (a click on a reference field, I9).
    Ping(String),
    /// Open an asset as a document, or go into a folder.
    Open(String),
    /// Open a scene (or prefab) and select one of its entities (a "Used by" row of a script).
    OpenEntity {
        /// The scene's asset path.
        path: String,
        /// The entity's stable id.
        id: String,
    },
    /// Ask for the name of a new folder.
    NewFolder,
    /// Ask for the name of a new material.
    NewMaterial,
    /// Ask for the name of a new scene.
    NewScene,
    /// Ask for the name of a new Gobo script.
    NewScript,
    /// Ask for the name of a new input map (`.input.ron`, U3).
    NewInput,
    /// Ask for the name of a new shader graph (`.pgraph`, I7).
    NewGraph,
    /// Ask for the name of a new post-process graph (`.pgraph` of `kind: Post`, H2).
    NewPostGraph,
    /// Ask for the name of a new prefab, VFX, UI document or style sheet (F2, `nq1.57`).
    NewTyped(NewKind),
    /// Ask for the name of a new variant of this prefab (a prefab with a `base:`).
    NewVariant(String),
    /// Ask for the name of a new data asset of this type (a type path or name), S9.
    NewData(String),
    /// Ask for the name of a new data asset that inherits from this one (S9).
    NewDataChild(String),
    /// Add an instance of this prefab to the scene the Hierarchy shows.
    AddToScene(String),
    /// Make this scene (`None`: the open one) the project's main scene: `project.startup_scene`.
    SetMainScene(Option<String>),
    /// Ask for the new name of the selected asset.
    Rename,
    /// The name being typed in the name prompt.
    EntryText(String),
    /// Do what the name prompt asks.
    EntrySubmit,
    /// Delete the selection (asks first when something uses it).
    Delete,
    /// Delete what the prompt listed.
    ConfirmDelete,
    /// Save the documents the operation would rewrite, then do it.
    SaveAndRetry,
    /// Close the prompt without doing anything.
    CancelPrompt,
    /// Move assets and folders into a folder.
    Move {
        /// What moves.
        paths: Vec<String>,
        /// Where to (`""` is the root).
        dir: String,
    },
    /// Take the last project group back.
    Undo,
    /// Apply the last project group that was undone.
    Redo,
    /// An import setting of a texture.
    SetImport {
        /// The texture.
        path: String,
        /// The change.
        edit: ImportEdit,
    },
    /// Show the file in Finder (or the file manager).
    ShowInFinder(String),
    /// Show the file's saved versions in the History panel (S10).
    ShowHistory(String),
}

/// What the name prompt is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameAction {
    /// A new folder in `parent`.
    NewFolder {
        /// The folder it goes in.
        parent: String,
    },
    /// A new material in `parent`.
    NewMaterial {
        /// The folder it goes in.
        parent: String,
    },
    /// A new scene in `parent`.
    NewScene {
        /// The folder it goes in.
        parent: String,
    },
    /// A new Gobo script in `parent`.
    NewScript {
        /// The folder it goes in.
        parent: String,
    },
    /// A new input map in `parent`.
    NewInput {
        /// The folder it goes in.
        parent: String,
    },
    /// A new shader graph in `parent`.
    NewGraph {
        /// The folder it goes in.
        parent: String,
    },
    /// A new post-process graph in `parent`.
    NewPostGraph {
        /// The folder it goes in.
        parent: String,
    },
    /// A new prefab, VFX, UI document or style sheet in `parent`.
    NewTyped {
        /// The folder it goes in.
        parent: String,
        /// What it is.
        ty: NewKind,
    },
    /// A new variant of the prefab `base`, in `parent`.
    NewVariant {
        /// The folder it goes in.
        parent: String,
        /// The prefab it varies.
        base: String,
    },
    /// A new data asset of the type `ty` in `parent`, inheriting from `inherits` if given (S9).
    NewData {
        /// The folder it goes in.
        parent: String,
        /// The type, as the file will say it.
        ty: String,
        /// The data asset it inherits from.
        inherits: Option<String>,
    },
    /// Rename `path`, keeping `ext`.
    Rename {
        /// What is renamed.
        path: String,
        /// The extension that stays (`.mat.ron`), empty for a folder.
        ext: String,
    },
}

/// The name prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEntry {
    /// What it is for.
    pub action: NameAction,
    /// What is typed.
    pub text: String,
    /// Why the last try failed.
    pub error: Option<String>,
}

/// What a confirmation shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// Deleting: what is deleted and who uses it.
    Delete(DeletePlan),
    /// Open documents have unsaved changes the operation would rewrite.
    SaveFirst {
        /// The documents.
        files: Vec<String>,
        /// What to do once they are saved.
        then: Retry,
    },
}

/// An operation to run again after the documents were saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retry {
    /// Rename.
    Rename {
        /// What.
        path: String,
        /// To.
        name: String,
    },
    /// Move.
    Move {
        /// What.
        paths: Vec<String>,
        /// Where.
        dir: String,
    },
    /// Delete.
    Delete(Vec<String>),
    /// Undo the last group.
    Undo,
    /// Redo.
    Redo,
}

/// A row of the content: a folder or an asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The asset path.
    pub path: String,
    /// The last segment.
    pub name: String,
    /// The folder it is in (shown in a flat result).
    pub folder: String,
    /// Its kind (`None` for a folder).
    pub kind: Option<KindId>,
    /// A folder.
    pub is_dir: bool,
    /// Bytes (0 for a folder).
    pub size: u64,
    /// Content hash (empty for a folder): the thumbnail's key.
    pub hash: String,
    /// For a folder, what is directly in it.
    pub items: usize,
}

/// A row of the folder tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    /// The folder's asset path (`""` is the root).
    pub path: String,
    /// What to show.
    pub name: String,
    /// How deep (the root is 0).
    pub depth: usize,
    /// It has sub-folders.
    pub has_children: bool,
    /// Its sub-folders show.
    pub open: bool,
}

/// One counter per region of the page: the region is built again when its counter moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BRevs {
    /// The `Type ▾` button.
    pub chips: u64,
    /// The breadcrumb, undo and redo.
    pub crumbs: u64,
    /// The grid or list buttons, the thumbnail size.
    pub modes: u64,
    /// The details of the selection.
    pub detail: u64,
    /// The content and the tree (their rows).
    pub lists: u64,
}

/// The browser.
#[derive(Debug, Default)]
pub struct Browser {
    /// The search text.
    pub query: String,
    /// The kind chips that are on (kind names); none is "all".
    pub kinds: BTreeSet<String>,
    /// The current folder (`""` is the root).
    pub dir: String,
    /// Grid or list.
    pub mode: Mode,
    /// The width of a thumbnail in the grid, px; 0 is the default ([`Browser::thumb_size`]).
    pub thumb: f32,
    /// The selected rows' paths, in the order they were selected.
    pub selection: Vec<String>,
    /// Where a shift-click starts.
    pub anchor: Option<String>,
    /// Open folders of the tree.
    pub expanded: BTreeSet<String>,
    /// The content's rows.
    pub rows: Vec<Row>,
    /// The tree's rows.
    pub tree: Vec<TreeRow>,
    /// How many assets of each kind, by name, for the chips.
    pub counts: Vec<(KindId, usize)>,
    /// How many assets there are.
    pub total: usize,
    /// The content is a flat result (a search or a kind chip is on).
    pub flat: bool,
    /// The regions' counters.
    pub revs: BRevs,
    /// The toolbar is folded: the panel is narrow (Assets docked at a side), UX1b.
    pub narrow: bool,
    /// The name prompt.
    pub entry: Option<NameEntry>,
    /// The confirmation.
    pub confirm: Option<Confirm>,
    /// What is being dragged (paths).
    pub drag: Option<Vec<String>>,
    /// The browser made the last selection: Details shows the asset, not an entity (D1).
    pub focus: bool,
    /// How long the last rebuild of the rows took (the budget run reports it).
    pub last_refresh: std::time::Duration,
    /// The installed packages' folders under `packages/`, by folder name: the id to show.
    pkg_names: std::collections::BTreeMap<String, String>,
    hays: Vec<Haystack>,
    hay_paths: Vec<String>,
    built_lib: u64,
    inputs: u64,
    built_inputs: u64,
}

/// Where the Studio copies a package's assets (the Assets browser's **Packages** section).
mod pkg_assets {
    /// The top-level folder under the primary asset root.
    pub const SECTION: &str = "packages";
}

/// The thumbnail sizes the toolbar's slider allows, px.
pub const THUMB_MIN: f32 = 48.0;
pub const THUMB_MAX: f32 = 176.0;
/// The default width of a thumbnail, px.
pub const THUMB_DEFAULT: f32 = 92.0;

impl Browser {
    /// The width of a thumbnail in the grid, px.
    pub fn thumb_size(&self) -> f32 {
        if self.thumb < THUMB_MIN {
            THUMB_DEFAULT
        } else {
            self.thumb.min(THUMB_MAX)
        }
    }
}

/// The words and icon of a kind a package declared (`[[asset_kinds]]`): `(name, label, icon)`.
/// Kept for the life of the process (a handful of short strings), so the functions below stay
/// `&'static str` for built-in and declared kinds alike.
type Declared = std::collections::HashMap<String, (&'static str, &'static str, Icon)>;
static DECLARED: std::sync::RwLock<Option<Declared>> = std::sync::RwLock::new(None);

/// Learns the words and icons of the kinds packages declared in `registry`.
pub fn learn_kinds(registry: &KindRegistry) {
    let mut map = DECLARED.write().unwrap_or_else(|e| e.into_inner());
    let map = map.get_or_insert_with(Default::default);
    for spec in registry.iter() {
        let m = &spec.meta;
        let (Some(name), Some(label)) = (&m.name, &m.label) else {
            continue;
        };
        let icon = m
            .icon
            .as_deref()
            .and_then(icon_by_name)
            .unwrap_or(Icon::File);
        let known = map
            .get(spec.id.as_str())
            .is_some_and(|(n, l, i)| n == name && l == label && *i == icon);
        if !known {
            let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
            map.insert(
                spec.id.as_str().to_string(),
                (leak(name), leak(label), icon),
            );
        }
    }
}

/// A Studio icon by name: its own (`Grid`, `grid`) or its Lucide name (`grid-3x3`).
pub fn icon_by_name(name: &str) -> Option<Icon> {
    Icon::ALL.into_iter().find(|i| {
        format!("{i:?}").eq_ignore_ascii_case(name) || i.lucide_name().eq_ignore_ascii_case(name)
    })
}

fn declared(k: &KindId) -> Option<(&'static str, &'static str, Icon)> {
    DECLARED.read().ok()?.as_ref()?.get(k.as_str()).copied()
}

/// What a kind is called on a chip and in the list.
pub fn kind_label(k: &KindId) -> &'static str {
    match k.as_str() {
        "Material" => "Materials",
        "ShaderGraph" => "Graphs",
        "Shader" => "Shaders",
        "Vfx" => "VFX",
        "Scene" => "Scenes",
        "Prefab" => "Prefabs",
        "Data" => "Data",
        "Script" => "Scripts",
        "Texture" => "Textures",
        "Model" => "Models",
        "Audio" => "Audio",
        "InputMap" => "Inputs",
        "Localization" => "Locales",
        "Curve" => "Curves",
        "Gradient" => "Gradients",
        "KernelPreset" => "Kernels",
        "Pipelines" => "Pipelines",
        "Ui" => "UI",
        "Style" => "Styles",
        _ => declared(k).map_or("Other", |d| d.1),
    }
}

/// The singular name of a kind.
pub fn kind_name(k: &KindId) -> &'static str {
    match k.as_str() {
        "Material" => "Material",
        "ShaderGraph" => "Shader graph",
        "Shader" => "Shader",
        "Vfx" => "VFX",
        "Scene" => "Scene",
        "Prefab" => "Prefab",
        "Data" => "Data asset",
        "Script" => "Script",
        "Texture" => "Texture",
        "Model" => "Model",
        "Audio" => "Audio",
        "InputMap" => "Input map",
        "Localization" => "Localization",
        "Curve" => "Curve",
        "Gradient" => "Gradient",
        "KernelPreset" => "Kernel preset",
        "Pipelines" => "Pipelines",
        "Ui" => "UI document",
        "Style" => "Style sheet",
        _ => declared(k).map_or("Asset", |d| d.0),
    }
}

/// The icon of a kind (a thumbnail stands in for it on textures once it is made).
pub fn kind_icon(k: &KindId) -> Icon {
    match k.as_str() {
        "Material" => Icon::Sphere,
        "ShaderGraph" => Icon::Nodes,
        "Shader" => Icon::Chip,
        "Vfx" => Icon::Vfx,
        "Scene" => Icon::Tree,
        "Prefab" => Icon::Group,
        "Data" => Icon::Table,
        "Script" => Icon::Code,
        "Texture" => Icon::Textures,
        "Model" => Icon::Cube,
        "Audio" => Icon::Activity,
        "Curve" => Icon::Curve,
        "Gradient" => Icon::Gradient,
        "KernelPreset" => Icon::Compute,
        "Pipelines" => Icon::Gauge,
        "Ui" => Icon::Layers,
        "Style" => Icon::Sliders,
        "InputMap" => Icon::Keyboard,
        "Localization" => Icon::Book,
        _ => declared(k).map_or(Icon::File, |d| d.2),
    }
}

/// `1.4 MB`.
pub fn size_text(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.1} KB", b / K)
    } else if b < K * K * K {
        format!("{:.1} MB", b / (K * K))
    } else {
        format!("{:.2} GB", b / (K * K * K))
    }
}

impl Browser {
    fn changed_inputs(&mut self) {
        self.inputs += 1;
        self.revs.lists += 1;
        self.revs.crumbs += 1;
    }

    /// A project was opened: the folder, the search, the chips, the selection and the open folders of the
    /// last one go (the grid or list choice and the region counters stay).
    pub fn for_a_new_project(&mut self) {
        let (mode, revs) = (self.mode, self.revs);
        *self = Browser {
            mode,
            revs,
            ..Default::default()
        };
    }

    /// Makes the next refresh read everything again.
    pub fn built_lib_reset(&mut self) {
        self.built_lib = 0;
    }

    /// Whether a kind chip is on.
    pub fn kind_on(&self, k: &KindId) -> bool {
        self.kinds.contains(k.as_str())
    }

    /// Whether a path is selected.
    pub fn is_selected(&self, path: &str) -> bool {
        self.selection.iter().any(|p| p == path)
    }

    /// The one selected path, if exactly one is.
    pub fn single(&self) -> Option<&str> {
        match self.selection.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    fn set_selection(&mut self, sel: Vec<String>) {
        if self.selection != sel {
            self.selection = sel;
            self.focus = true;
            self.revs.detail += 1;
            self.revs.lists += 1;
        }
    }

    /// Selects only `path`.
    pub fn select_one(&mut self, path: &str) {
        self.anchor = Some(path.to_string());
        self.set_selection(vec![path.to_string()]);
    }

    /// A click with the modifier keys.
    pub fn click(&mut self, path: &str, extend: bool, range: bool) {
        if range && let Some(anchor) = self.anchor.clone() {
            let at = |p: &str| self.rows.iter().position(|r| r.path == p);
            if let (Some(a), Some(b)) = (at(&anchor), at(path)) {
                let (lo, hi) = (a.min(b), a.max(b));
                let sel = self.rows[lo..=hi].iter().map(|r| r.path.clone()).collect();
                self.set_selection(sel);
                return;
            }
        }
        if extend {
            let mut sel = self.selection.clone();
            if let Some(i) = sel.iter().position(|p| p == path) {
                sel.remove(i);
            } else {
                sel.push(path.to_string());
            }
            self.anchor = Some(path.to_string());
            self.set_selection(sel);
        } else {
            self.select_one(path);
        }
    }

    /// Brings the rows in line with the library and the choices. Returns whether anything
    /// changed (the page's lists need to be drawn again).
    pub fn refresh(&mut self, lib: &Library, registry: &KindRegistry) -> bool {
        let lib_changed = self.built_lib != lib.revision();
        if !lib_changed && self.built_inputs == self.inputs {
            return false;
        }
        let started = std::time::Instant::now();
        if lib_changed {
            learn_kinds(registry);
            self.hay_paths = lib.files().keys().cloned().collect();
            self.hays = self
                .hay_paths
                .iter()
                .map(|p| {
                    let kind = lib.get(p).map(|f| kind_name(&f.kind)).unwrap_or("");
                    Haystack::new(name_of(p), kind, p, "")
                })
                .collect();
            self.counts = lib.kind_counts().into_iter().collect();
            self.total = lib.len();
            self.revs.chips += 1;
            // a folder that is gone: go to the nearest one that is not
            while !self.dir.is_empty() && !lib.is_dir(&self.dir) {
                self.dir = parent_of(&self.dir).to_string();
                self.revs.crumbs += 1;
            }
            self.expanded.retain(|d| lib.is_dir(d));
            self.build_tree(lib);
        }
        self.build_rows(lib, registry);
        // the selection only keeps what still exists
        let keep: Vec<String> = self
            .selection
            .iter()
            .filter(|p| lib.get(p).is_some() || lib.is_dir(p))
            .cloned()
            .collect();
        if keep.len() != self.selection.len() {
            self.selection = keep;
        }
        self.built_lib = lib.revision();
        self.built_inputs = self.inputs;
        self.revs.lists += 1;
        self.revs.detail += 1;
        self.last_refresh = started.elapsed();
        true
    }

    /// What a folder is called in the tree and the grid: the folder `packages/` that holds every
    /// installed package's assets is the **Packages** section, and each folder in it is named
    /// after the package (`prism.dungeon-gen`, not the folder `prism_dungeon_gen`).
    pub fn dir_label(&self, path: &str) -> String {
        if path == pkg_assets::SECTION {
            return "Packages".into();
        }
        if let Some(name) = path
            .strip_prefix(pkg_assets::SECTION)
            .and_then(|r| r.strip_prefix('/'))
            && let Some(id) = self.pkg_names.get(name)
        {
            return id.clone();
        }
        name_of(path).to_string()
    }

    /// Points the browser at the installed packages (the ids whose assets are under `packages/`).
    /// Returns whether the labels changed.
    pub fn set_packages(&mut self, ids: &[String]) -> bool {
        let names = ids
            .iter()
            .map(|id| {
                (
                    prism_studio_core::pkg::install::vendor_dir(id)
                        .trim_start_matches("packages/")
                        .to_string(),
                    id.clone(),
                )
            })
            .collect();
        if self.pkg_names == names {
            return false;
        }
        self.pkg_names = names;
        self.changed_inputs();
        true
    }

    fn build_tree(&mut self, lib: &Library) {
        let mut dirs: Vec<Vec<&str>> = lib
            .dirs()
            .iter()
            .map(|d| d.split('/').collect::<Vec<_>>())
            .collect();
        // the Packages section comes last
        dirs.sort_by_key(|d| (d[0] == pkg_assets::SECTION, d.clone()));
        self.tree.clear();
        self.tree.push(TreeRow {
            path: String::new(),
            name: "assets".into(),
            depth: 0,
            has_children: !dirs.is_empty(),
            open: true,
        });
        for (i, segs) in dirs.iter().enumerate() {
            // shown when every ancestor is open
            let shown = (1..segs.len()).all(|n| self.expanded.contains(&segs[..n].join("/")));
            if !shown {
                continue;
            }
            let path = segs.join("/");
            let has_children = dirs
                .get(i + 1)
                .is_some_and(|next| next.len() > segs.len() && next[..segs.len()] == segs[..]);
            self.tree.push(TreeRow {
                open: self.expanded.contains(&path),
                name: self.dir_label(&path),
                path,
                depth: segs.len(),
                has_children,
            });
        }
    }

    fn build_rows(&mut self, lib: &Library, _registry: &KindRegistry) {
        let query = self.query.trim().to_string();
        self.flat = !query.is_empty() || !self.kinds.is_empty();
        let under = if self.dir.is_empty() {
            String::new()
        } else {
            format!("{}/", self.dir)
        };
        let row_of = |path: &str| {
            let info = lib.get(path)?;
            Some(Row {
                path: path.to_string(),
                name: name_of(path).to_string(),
                folder: parent_of(path).to_string(),
                kind: Some(info.kind.clone()),
                is_dir: false,
                size: info.size,
                hash: info.hash.clone(),
                items: 0,
            })
        };
        let kind_ok = |path: &str| {
            self.kinds.is_empty()
                || lib
                    .get(path)
                    .is_some_and(|f| self.kinds.contains(f.kind.as_str()))
        };
        let mut rows = Vec::new();
        if self.flat {
            if query.is_empty() {
                for p in &self.hay_paths {
                    if p.starts_with(&under) && kind_ok(p) {
                        rows.extend(row_of(p));
                    }
                }
            } else {
                for (i, _) in rank(&self.hays, &query, self.hays.len()) {
                    let p = &self.hay_paths[i];
                    if p.starts_with(&under) && kind_ok(p) {
                        rows.extend(row_of(p));
                    }
                }
            }
        } else {
            let mut children = lib.children(&self.dir);
            if self.dir.is_empty() {
                // the Packages section comes last
                children
                    .dirs
                    .sort_by_key(|d| (d == pkg_assets::SECTION, d.clone()));
            }
            for d in &children.dirs {
                let path = join(&self.dir, d);
                let inner = lib.children(&path);
                rows.push(Row {
                    name: self.dir_label(&path),
                    folder: self.dir.clone(),
                    kind: None,
                    is_dir: true,
                    size: 0,
                    hash: String::new(),
                    items: inner.dirs.len() + inner.files.len(),
                    path,
                });
            }
            for f in &children.files {
                rows.extend(row_of(f));
            }
        }
        self.rows = rows;
    }
}

impl Studio {
    /// Brings the browser's rows in line with the session's library. Cheap when nothing changed.
    pub fn sync_browser(&mut self) -> bool {
        let Some(s) = &self.session else { return false };
        let b = &mut self.browser;
        let reg = s.registry().clone();
        let ids: Vec<String> = s
            .project()
            .packages()
            .iter()
            .map(|m| m.id.clone())
            .collect();
        let labels = b.set_packages(&ids);
        s.with_library(|lib| b.refresh(lib, &reg)).unwrap_or(false) || labels
    }

    /// The project-relative path of an asset, for the document manager.
    pub fn project_rel(&self, asset: &str) -> Option<String> {
        let s = self.session()?;
        let abs: PathBuf = s.asset_abs(asset)?;
        abs.strip_prefix(s.root())
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    }

    pub(crate) fn bump_assets(&mut self) {
        let b = &mut self.browser;
        b.revs.lists += 1;
        b.revs.detail += 1;
        b.revs.chips += 1;
        b.revs.crumbs += 1;
        self.revs.bar += 1;
        self.revs.doc += 1;
    }

    fn close_prompt(&mut self, which: fn(&Prompt) -> bool) {
        if self.prompts.front().is_some_and(which) {
            self.prompts.pop_front();
            self.revs.prompts += 1;
        }
    }

    fn op_error(&mut self, e: &OpError, retry: Option<Retry>, fx: &mut Vec<Effect>) {
        match (e, retry) {
            (OpError::DirtyDocuments(files), Some(then)) => {
                self.browser.confirm = Some(Confirm::SaveFirst {
                    files: files.clone(),
                    then,
                });
                self.ask(Prompt::SaveFirst);
                self.revs.prompts += 1;
            }
            _ => fx.push(toast_err("Could not do that", e.to_string())),
        }
    }

    /// What the toast says after an operation.
    fn say_done(&mut self, label: &str, references: usize, skipped: usize, fx: &mut Vec<Effect>) {
        let mut detail = String::new();
        if references > 0 {
            detail = format!(
                "{references} reference{} rewritten",
                if references == 1 { "" } else { "s" }
            );
        }
        if skipped > 0 {
            if !detail.is_empty() {
                detail.push_str(", ");
            }
            detail.push_str(&format!("{skipped} not rewritten"));
        }
        fx.push(toast_ok(label, detail));
    }

    /// Applies a command of the browser.
    pub fn run_assets(&mut self, cmd: AssetCmd, fx: &mut Vec<Effect>) {
        let before = self.browser.revs.detail;
        self.run_assets_inner(cmd, fx);
        // Details follows the asset selection
        if self.browser.revs.detail != before {
            self.scene.revs.details += 1;
        }
    }

    fn run_assets_inner(&mut self, cmd: AssetCmd, fx: &mut Vec<Effect>) {
        use AssetCmd as A;
        match cmd {
            A::Search(q) => {
                if self.browser.query != q {
                    self.browser.query = q;
                    self.browser.changed_inputs();
                }
            }
            A::ToggleKind(k) => {
                if !self.browser.kinds.remove(&k) {
                    self.browser.kinds.insert(k);
                }
                self.browser.changed_inputs();
                self.browser.revs.chips += 1;
            }
            A::ClearKinds => {
                if !self.browser.kinds.is_empty() {
                    self.browser.kinds.clear();
                    self.browser.changed_inputs();
                    self.browser.revs.chips += 1;
                }
            }
            A::SetMode(m) => {
                if self.browser.mode != m {
                    self.browser.mode = m;
                    self.browser.revs.modes += 1;
                    self.browser.revs.lists += 1;
                }
            }
            A::SetThumb(px) => {
                let px = px.clamp(THUMB_MIN, THUMB_MAX).round();
                if (self.browser.thumb_size() - px).abs() > 0.5 {
                    self.browser.thumb = px;
                    self.browser.revs.lists += 1;
                }
            }
            A::GoTo(dir) => {
                if self.browser.dir != dir {
                    self.browser.dir = dir.clone();
                    // open its ancestors in the tree so it is seen
                    let mut acc = String::new();
                    for seg in dir.split('/').filter(|s| !s.is_empty()) {
                        acc = join(&acc, seg);
                        if acc != dir {
                            self.browser.expanded.insert(acc.clone());
                        }
                    }
                    self.browser.selection.clear();
                    self.browser.changed_inputs();
                    self.browser.built_lib = 0; // the tree is built again
                    self.browser.revs.detail += 1;
                }
            }
            A::ToggleDir(d) => {
                if !self.browser.expanded.remove(&d) {
                    self.browser.expanded.insert(d);
                }
                self.browser.built_lib = 0;
                self.browser.revs.lists += 1;
            }
            A::Click {
                path,
                extend,
                range,
            } => self.browser.click(&path, extend, range),
            A::Reveal(path) => {
                let dir = parent_of(&path).to_string();
                let is_dir = self
                    .session()
                    .and_then(|s| s.with_library(|l| l.is_dir(&path) && l.get(&path).is_none()))
                    .unwrap_or(false);
                if is_dir {
                    self.run_assets(A::GoTo(path), fx);
                    return;
                }
                // out of any search, in the asset's folder
                self.browser.query.clear();
                self.browser.kinds.clear();
                self.browser.revs.chips += 1;
                self.run_assets(A::GoTo(dir), fx);
                self.browser.dir = parent_of(&path).to_string();
                self.browser.built_inputs = 0;
                self.browser.select_one(&path);
            }
            A::Ping(path) => {
                let dir = parent_of(&path).to_string();
                let is_dir = self
                    .session()
                    .and_then(|s| s.with_library(|l| l.is_dir(&path) && l.get(&path).is_none()))
                    .unwrap_or(false);
                let dir = if is_dir { path.clone() } else { dir };
                // out of any search, in the folder; the selection stays as it is
                self.browser.query.clear();
                self.browser.kinds.clear();
                self.browser.revs.chips += 1;
                if self.browser.dir != dir {
                    self.browser.dir = dir.clone();
                    let mut acc = String::new();
                    for seg in dir.split('/').filter(|s| !s.is_empty()) {
                        acc = join(&acc, seg);
                        if acc != dir {
                            self.browser.expanded.insert(acc.clone());
                        }
                    }
                    self.browser.built_lib = 0;
                }
                self.browser.changed_inputs();
                self.browser.built_inputs = 0;
                self.ping = Some(crate::ping::PingReq {
                    target: crate::ping::PingTarget::Asset(path),
                });
            }
            A::Open(path) => self.open_asset(&path, fx),
            A::OpenEntity { path, id } => {
                if let Some(rel) = self.project_rel(&path) {
                    // a scene that is not the one shown starts with this selection; the one shown
                    // is told now
                    self.scene.remembered.insert(rel.clone(), vec![id.clone()]);
                    self.open_asset(&path, fx);
                    if self.scene.current.as_deref() == Some(rel.as_str()) {
                        self.run(
                            StudioCommand::Scene(crate::scene_model::SceneCmd::Select {
                                id,
                                extend: false,
                                range: false,
                            }),
                            fx,
                        );
                    }
                }
            }
            A::NewFolder => self.ask_name(
                NameAction::NewFolder {
                    parent: self.browser.dir.clone(),
                },
                "New folder".into(),
            ),
            A::NewMaterial => self.ask_name(
                NameAction::NewMaterial {
                    parent: self.browser.dir.clone(),
                },
                "new_material".into(),
            ),
            A::NewScene => self.ask_name(
                NameAction::NewScene {
                    parent: self.browser.dir.clone(),
                },
                "new_scene".into(),
            ),
            A::NewScript => {
                // a script goes in the scripts folder unless the user is already inside one
                let here = self.browser.dir.clone();
                let scripts = self.session().and_then(|s| s.project().scripts_asset_dir());
                let parent = match scripts {
                    Some(d) if here == d || here.starts_with(&format!("{d}/")) => here,
                    Some(d) => d,
                    None => here,
                };
                self.ask_name(NameAction::NewScript { parent }, "new_behaviour".into())
            }
            A::NewInput => {
                // the maps of a game live in `input/` unless the user is inside a folder
                let here = self.browser.dir.clone();
                let parent = if here.is_empty() {
                    "input".to_string()
                } else {
                    here
                };
                self.ask_name(NameAction::NewInput { parent }, "game".into())
            }
            A::NewGraph => {
                // the graphs of a game live in `materials/` unless the user is inside a folder
                let here = self.browser.dir.clone();
                let parent = if here.is_empty() {
                    "materials".to_string()
                } else {
                    here
                };
                self.ask_name(NameAction::NewGraph { parent }, "glow".into())
            }
            A::NewPostGraph => {
                // post passes live in `post/` next to the effects' own shaders
                let here = self.browser.dir.clone();
                let parent = if here.is_empty() {
                    "post".to_string()
                } else {
                    here
                };
                self.ask_name(NameAction::NewPostGraph { parent }, "grade".into())
            }
            A::NewTyped(ty) => {
                let here = self.browser.dir.clone();
                let parent = if here.is_empty() {
                    ty.folder().to_string()
                } else {
                    here
                };
                self.ask_name(NameAction::NewTyped { parent, ty }, ty.name().into());
            }
            A::NewVariant(base) => {
                let stem = base
                    .rsplit('/')
                    .next()
                    .unwrap_or(&base)
                    .split('.')
                    .next()
                    .unwrap_or("variant")
                    .to_string();
                self.ask_name(
                    NameAction::NewVariant {
                        parent: ops_parent(&base).to_string(),
                        base,
                    },
                    format!("{stem}_variant"),
                )
            }
            A::NewData(ty) => {
                let stem = ty.rsplit("::").next().unwrap_or(&ty).to_lowercase();
                self.ask_name(
                    NameAction::NewData {
                        parent: self.browser.dir.clone(),
                        ty,
                        inherits: None,
                    },
                    format!("new_{stem}"),
                )
            }
            A::NewDataChild(base) => {
                let Some(ty) = self.data_type_of(&base) else {
                    fx.push(toast_err(
                        "Could not make a child",
                        format!("{base} has no type yet: set one first"),
                    ));
                    return;
                };
                let stem = name_of(&base).trim_end_matches(".data.ron").to_string();
                self.ask_name(
                    NameAction::NewData {
                        parent: ops_parent(&base).to_string(),
                        ty,
                        inherits: Some(base),
                    },
                    format!("{stem}_child"),
                )
            }
            A::AddToScene(of) => self.run_scene(
                crate::scene_model::SceneCmd::Instantiate {
                    of,
                    parent: None,
                    at: None,
                },
                fx,
            ),
            A::SetMainScene(path) => {
                let path = path.or_else(|| {
                    let rel = self.scene.current.clone()?;
                    crate::data_model::asset_of(self, &rel)
                });
                let Some(path) = path else {
                    fx.push(toast_err("Main scene", "Open a scene first"));
                    return;
                };
                let Some(s) = &mut self.session else { return };
                match s.set_main_scene(Some(&path)) {
                    Ok(true) => fx.push(toast_ok(
                        "Main scene",
                        format!("{path} opens first (Prism.toml: project.startup_scene)"),
                    )),
                    Ok(false) => fx.push(toast_ok("Main scene", format!("{path} already is"))),
                    Err(e) => fx.push(toast_err("Main scene", e)),
                }
                self.bump_assets();
            }
            A::MakeLocalCopy => self.make_local_copy(fx),
            A::Rename => {
                let Some(path) = self.browser.single().map(str::to_string) else {
                    return;
                };
                let Some(s) = self.session() else { return };
                let is_dir = s
                    .with_library(|l| l.is_dir(&path) && l.get(&path).is_none())
                    .unwrap_or(false);
                let name = name_of(&path).to_string();
                let (stem, ext) = if is_dir {
                    (name.as_str(), "")
                } else {
                    s.registry().split_name(&name)
                };
                let (text, ext) = (stem.to_string(), ext.to_string());
                self.ask_name(NameAction::Rename { path, ext }, text);
            }
            A::EntryText(t) => {
                if let Some(e) = &mut self.browser.entry {
                    e.text = t.replace(['\n', '\r'], "");
                }
            }
            A::EntrySubmit => self.submit_entry(fx),
            A::Delete => self.ask_delete(fx),
            A::ConfirmDelete => {
                let Some(Confirm::Delete(plan)) = self.browser.confirm.take() else {
                    return;
                };
                self.close_prompt(|p| matches!(p, Prompt::DeleteAssets));
                let paths: Vec<String> = plan.items.iter().map(|i| i.path.clone()).collect();
                self.do_delete(paths, fx);
            }
            A::SaveAndRetry => {
                let Some(Confirm::SaveFirst { files, then }) = self.browser.confirm.take() else {
                    return;
                };
                self.close_prompt(|p| matches!(p, Prompt::SaveFirst));
                if let Some(s) = &mut self.session {
                    for f in &files {
                        if let Err(e) = s.docs_mut().save(f) {
                            fx.push(toast_err("Could not save", format!("{f}: {e}")));
                            return;
                        }
                    }
                }
                self.revs.bar += 1;
                self.revs.doc += 1;
                self.retry(then, fx);
            }
            A::CancelPrompt => {
                self.browser.entry = None;
                self.browser.confirm = None;
                self.close_prompt(|p| {
                    matches!(p, Prompt::Name | Prompt::DeleteAssets | Prompt::SaveFirst)
                });
            }
            A::Move { paths, dir } => self.do_move(paths, dir, fx),
            A::Undo => self.do_history(true, fx),
            A::Redo => self.do_history(false, fx),
            A::SetImport { path, edit } => {
                let Some(s) = &mut self.session else { return };
                match s.edit_import(&path, edit) {
                    Ok(a) => {
                        self.bump_assets();
                        fx.push(toast_ok(&a.label, ""));
                    }
                    Err(e) => fx.push(toast_err(
                        "Could not change the import settings",
                        e.to_string(),
                    )),
                }
            }
            A::ShowHistory(path) => {
                self.run_history(crate::history_ui::HistoryCmd::ShowFile(path), fx);
            }
            A::ShowInFinder(path) => {
                if let Some(abs) = self.session().and_then(|s| s.asset_abs(&path)) {
                    reveal(&abs);
                }
            }
        }
    }

    fn ask_name(&mut self, action: NameAction, text: String) {
        self.browser.entry = Some(NameEntry {
            action,
            text,
            error: None,
        });
        // replace a prompt of the same kind, if there is one
        self.prompts.retain(|p| !matches!(p, Prompt::Name));
        self.ask(Prompt::Name);
        self.revs.prompts += 1;
    }

    fn submit_entry(&mut self, fx: &mut Vec<Effect>) {
        let Some(entry) = self.browser.entry.clone() else {
            return;
        };
        let name = entry.text.trim().to_string();
        let fail = |this: &mut Studio, why: String| {
            if let Some(e) = &mut this.browser.entry {
                e.error = Some(why);
            }
            this.revs.prompts += 1;
        };
        if let Err(why) = check_name(&name) {
            return fail(
                self,
                format!("\u{201c}{name}\u{201d} is not a valid name: {why}"),
            );
        }
        let Some(s) = &mut self.session else { return };
        let result = match &entry.action {
            NameAction::NewFolder { parent } => s.create_folder(parent, &name),
            NameAction::NewMaterial { parent } => s.create_material(parent, &name),
            NameAction::NewScene { parent } => s.create_scene(parent, &name),
            NameAction::NewScript { parent } => s.create_script(parent, &name),
            NameAction::NewInput { parent } => s.create_input_map(parent, &name),
            NameAction::NewGraph { parent } => s.create_graph(parent, &name),
            NameAction::NewPostGraph { parent } => s.create_post_graph(parent, &name),
            NameAction::NewVariant { parent, base } => s.create_variant(parent, &name, base),
            NameAction::NewTyped { parent, ty } => ty.make(s, parent, &name),
            NameAction::NewData {
                parent,
                ty,
                inherits,
            } => s.create_data(parent, &name, ty, inherits.as_deref()),
            NameAction::Rename { path, ext } => s.rename_asset(path, &format!("{name}{ext}")),
        };
        match result {
            Ok(a) => {
                self.browser.entry = None;
                self.close_prompt(|p| matches!(p, Prompt::Name));
                // select what was made or renamed
                let target = match &entry.action {
                    NameAction::NewFolder { parent } => join(parent, &name),
                    NameAction::NewMaterial { parent } => {
                        let file = if name.ends_with(".mat.ron") {
                            name.clone()
                        } else {
                            format!("{name}.mat.ron")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewScene { parent } => {
                        let file = if name.ends_with(".scene.ron") {
                            name.clone()
                        } else {
                            format!("{name}.scene.ron")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewVariant { parent, .. } => {
                        let ext = NewKind::Prefab.ext();
                        let file = if name.ends_with(ext) {
                            name.clone()
                        } else {
                            format!("{name}{ext}")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewTyped { parent, ty } => {
                        let file = if name.ends_with(ty.ext()) {
                            name.clone()
                        } else {
                            format!("{name}{}", ty.ext())
                        };
                        join(parent, &file)
                    }
                    NameAction::NewScript { parent } => {
                        let file = if name.ends_with(".gobo") {
                            name.clone()
                        } else {
                            format!("{name}.gobo")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewInput { parent } => {
                        let file = if name.ends_with(".input.ron") {
                            name.clone()
                        } else {
                            format!("{name}.input.ron")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewGraph { parent } => {
                        let file = if name.ends_with(".pgraph") {
                            name.clone()
                        } else {
                            format!("{name}.pgraph")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewPostGraph { parent } => {
                        let file = if name.ends_with(".pgraph") {
                            name.clone()
                        } else {
                            format!("{name}.pgraph")
                        };
                        join(parent, &file)
                    }
                    NameAction::NewData { parent, .. } => {
                        let file = if name.ends_with(".data.ron") {
                            name.clone()
                        } else {
                            format!("{name}.data.ron")
                        };
                        join(parent, &file)
                    }
                    NameAction::Rename { path, ext } => {
                        join(parent_of(path), &format!("{name}{ext}"))
                    }
                };
                self.bump_assets();
                self.browser.select_one(&target);
                self.browser.built_lib = 0;
                self.say_done(&a.label, a.references, a.skipped.len(), fx);
            }
            Err(OpError::DirtyDocuments(files)) => {
                if let NameAction::Rename { path, ext } = &entry.action {
                    self.browser.entry = None;
                    self.close_prompt(|p| matches!(p, Prompt::Name));
                    self.op_error(
                        &OpError::DirtyDocuments(files),
                        Some(Retry::Rename {
                            path: path.clone(),
                            name: format!("{name}{ext}"),
                        }),
                        fx,
                    );
                }
            }
            Err(e) => fail(self, e.to_string()),
        }
    }

    /// **Make local copy** of the selected package files into the folder that is open (the root
    /// when that is a package folder). Cmd+Z takes the copy back.
    fn make_local_copy(&mut self, fx: &mut Vec<Effect>) {
        let paths: Vec<String> = self
            .browser
            .selection
            .iter()
            .filter(|p| prism_studio_core::project::is_package_path(p))
            .cloned()
            .collect();
        if paths.is_empty() {
            fx.push(toast_err(
                "Nothing to copy",
                "Select files of an installed package: the rest are already yours.",
            ));
            return;
        }
        let dest = {
            let d = self.browser.dir.clone();
            if prism_studio_core::project::is_package_path(&d) {
                String::new()
            } else {
                d
            }
        };
        let Some(s) = &mut self.session else { return };
        match s.make_local_copy(&paths, &dest) {
            Ok(applied) => {
                self.undone += 1;
                self.bump_assets();
                self.hist.rev += 1;
                fx.push(toast_ok(
                    "Made a local copy",
                    format!(
                        "{}. They are yours to edit; Cmd+Z takes the copy back.",
                        applied.label
                    ),
                ));
            }
            Err(e) => self.op_error(&e, None, fx),
        }
    }

    fn ask_delete(&mut self, fx: &mut Vec<Effect>) {
        let paths = self.browser.selection.clone();
        if paths.is_empty() {
            return;
        }
        let Some(s) = self.session() else { return };
        match s.plan_delete(&paths) {
            Ok(plan) if plan.is_referenced() => {
                self.browser.confirm = Some(Confirm::Delete(plan));
                self.prompts.retain(|p| !matches!(p, Prompt::DeleteAssets));
                self.ask(Prompt::DeleteAssets);
                self.revs.prompts += 1;
            }
            // nothing uses it: it goes to the trash at once, and the toast's undo is one key away
            Ok(plan) => {
                let paths = plan.items.iter().map(|i| i.path.clone()).collect();
                self.do_delete(paths, fx);
            }
            Err(e) => fx.push(toast_err("Could not delete", e.to_string())),
        }
    }

    fn do_delete(&mut self, paths: Vec<String>, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        match s.delete_assets(&paths) {
            Ok(a) => {
                self.browser.selection.clear();
                self.bump_assets();
                self.browser.built_lib = 0;
                fx.push(toast_ok(
                    &a.label,
                    "Moved to .prism/trash. Undo brings it back.",
                ));
            }
            Err(e) => self.op_error(&e, Some(Retry::Delete(paths)), fx),
        }
    }

    fn do_move(&mut self, paths: Vec<String>, dir: String, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        match s.move_assets(&paths, &dir) {
            Ok(a) => {
                let moved: Vec<String> = paths.iter().map(|p| join(&dir, name_of(p))).collect();
                self.bump_assets();
                self.browser.built_lib = 0;
                self.browser.set_selection(moved);
                self.say_done(&a.label, a.references, a.skipped.len(), fx);
            }
            Err(OpError::NothingToDo) => {}
            Err(e) => self.op_error(&e, Some(Retry::Move { paths, dir }), fx),
        }
    }

    fn do_history(&mut self, undo: bool, fx: &mut Vec<Effect>) {
        let Some(s) = &mut self.session else { return };
        let r = if undo {
            s.undo_assets()
        } else {
            s.redo_assets()
        };
        match r {
            Ok(a) => {
                self.bump_assets();
                self.browser.built_lib = 0;
                let verb = if undo { "Undid" } else { "Redid" };
                fx.push(toast_ok(
                    &format!("{verb} {}", a.label.to_lowercase_first()),
                    "",
                ));
            }
            Err(OpError::NothingToDo) => {}
            Err(e) => {
                self.bump_assets();
                let retry = if undo { Retry::Undo } else { Retry::Redo };
                self.op_error(&e, Some(retry), fx);
            }
        }
    }

    fn retry(&mut self, then: Retry, fx: &mut Vec<Effect>) {
        match then {
            Retry::Rename { path, name } => {
                let Some(s) = &mut self.session else { return };
                match s.rename_asset(&path, &name) {
                    Ok(a) => {
                        self.bump_assets();
                        self.browser.built_lib = 0;
                        self.browser.select_one(&join(parent_of(&path), &name));
                        self.say_done(&a.label, a.references, a.skipped.len(), fx);
                    }
                    Err(e) => fx.push(toast_err("Could not rename", e.to_string())),
                }
            }
            Retry::Move { paths, dir } => self.do_move(paths, dir, fx),
            Retry::Delete(paths) => self.do_delete(paths, fx),
            Retry::Undo => self.do_history(true, fx),
            Retry::Redo => self.do_history(false, fx),
        }
    }

    fn open_asset(&mut self, path: &str, fx: &mut Vec<Effect>) {
        let Some(s) = self.session() else { return };
        let info = s.with_library(|l| {
            (
                l.is_dir(path) && l.get(path).is_none(),
                l.get(path).map(|f| f.kind.clone()),
            )
        });
        let Some((is_dir, kind)) = info else { return };
        if is_dir {
            self.run_assets(AssetCmd::GoTo(path.to_string()), fx);
            return;
        }
        // Binary assets have no document: their settings are in the details below.
        let binary = kind
            .as_ref()
            .is_some_and(|k| *k == kinds::TEXTURE || *k == kinds::MODEL || *k == kinds::AUDIO);
        self.browser.select_one(path);
        if binary {
            return;
        }
        if let Some(rel) = self.project_rel(path) {
            self.run(StudioCommand::OpenDocument { rel, line: None }, fx);
        }
    }

    /// The state of the library for the page.
    pub fn library_status(&self) -> Option<LibraryStatus> {
        self.session().map(|s| s.library_status())
    }
}

trait LowerFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowerFirst for str {
    fn to_lowercase_first(&self) -> String {
        let mut c = self.chars();
        match c.next() {
            Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    }
}

/// Shows a file in Finder (macOS), or opens its folder.
fn reveal(abs: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(abs)
        .spawn();
    #[cfg(not(target_os = "macos"))]
    if let Some(dir) = abs.parent() {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

/// The kinds a chip row offers, in a stable order, with their counts.
pub fn chip_kinds(b: &Browser) -> Vec<(KindId, usize)> {
    b.counts.clone()
}

/// The sampler choices of the import settings, as the dropdown lists them.
pub fn sampler_options() -> Vec<&'static str> {
    Sampler::PRESETS.iter().map(|s| s.label()).collect()
}

/// The folder of an asset path (`""` at the root).
fn ops_parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_studio_core::kind::KindRegistry;
    use prism_studio_core::project::Project;

    fn lib_with(files: &[&str]) -> (tempfile::TempDir, Library, KindRegistry) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("p");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(
            root.join("Prism.toml"),
            "format = 1\n[project]\nname = \"p\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname=\"p\"\nversion=\"0.0.0\"\n",
        )
        .unwrap();
        for f in files {
            let p = root.join("assets").join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let project = Project::open(&root).unwrap();
        let reg = KindRegistry::builtin();
        let lib = Library::load(&project, &reg).unwrap();
        (dir, lib, reg)
    }

    const FILES: [&str; 8] = [
        "materials/rock.mat.ron",
        "materials/rocky_cliff.mat.ron",
        "materials/moss.mat.ron",
        "textures/moss.png",
        "textures/rock_normal.png",
        "textures/ui/rock_icon.png",
        "scripts/rocket.gobo",
        "notes.vfx.ron",
    ];

    fn names(b: &Browser) -> Vec<&str> {
        b.rows.iter().map(|r| r.path.as_str()).collect()
    }

    #[test]
    fn a_folder_shows_its_own_contents_folders_first() {
        let (_g, lib, reg) = lib_with(&FILES);
        let mut b = Browser::default();
        assert!(b.refresh(&lib, &reg));
        assert!(!b.flat);
        assert_eq!(
            names(&b),
            ["materials", "scripts", "textures", "notes.vfx.ron"]
        );
        assert_eq!(b.rows[0].items, 3);
        assert!(!b.refresh(&lib, &reg), "nothing changed, nothing rebuilt");
        b.dir = "textures".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert_eq!(
            names(&b),
            [
                "textures/ui",
                "textures/moss.png",
                "textures/rock_normal.png"
            ]
        );
        assert_eq!(b.total, 8);
    }

    #[test]
    fn search_ranks_the_name_first_then_the_path_and_is_scoped_to_the_folder() {
        let (_g, lib, reg) = lib_with(&FILES);
        let mut b = Browser::default();
        b.refresh(&lib, &reg);
        b.query = "rock".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert!(b.flat);
        let found = names(&b);
        // names that start with the query lead, the shorter name first (the palette's rule)
        assert!(name_of(found[0]).starts_with("rock"), "{found:?}");
        let pos = |p: &str| found.iter().position(|f| *f == p).unwrap();
        assert!(pos("materials/rock.mat.ron") < pos("materials/rocky_cliff.mat.ron"));
        assert!(found.contains(&"materials/rocky_cliff.mat.ron"));
        assert!(found.contains(&"textures/rock_normal.png"));
        assert!(found.contains(&"scripts/rocket.gobo"));
        assert!(!found.contains(&"textures/moss.png"));
        // a name match beats a match that is only in the folder name
        assert!(pos("materials/rock.mat.ron") < pos("textures/ui/rock_icon.png"));
        // the path is searched too: `ui` is in no name, only in a folder
        b.query = "ui".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert_eq!(names(&b), ["textures/ui/rock_icon.png"]);
        b.query = "rock".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        // every word has to match, in the name or the path: `tex rock` is the textures with rock
        b.query = "tex rock".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert_eq!(
            {
                let mut v = names(&b);
                v.sort();
                v
            },
            ["textures/rock_normal.png", "textures/ui/rock_icon.png"]
        );
        // scoped to the current folder
        b.query = "rock".into();
        b.dir = "materials".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert_eq!(
            names(&b),
            ["materials/rock.mat.ron", "materials/rocky_cliff.mat.ron"]
        );
        // no match
        b.query = "zzzz".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert!(b.rows.is_empty());
    }

    #[test]
    fn kind_chips_filter_across_folders_and_combine_with_search() {
        let (_g, lib, reg) = lib_with(&FILES);
        let mut b = Browser::default();
        b.refresh(&lib, &reg);
        assert_eq!(
            b.counts
                .iter()
                .map(|(k, n)| (k.as_str(), *n))
                .collect::<Vec<_>>(),
            [("Material", 3), ("Script", 1), ("Texture", 3), ("Vfx", 1)]
        );
        b.kinds.insert("Texture".into());
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert!(b.flat);
        assert_eq!(
            names(&b),
            [
                "textures/moss.png",
                "textures/rock_normal.png",
                "textures/ui/rock_icon.png"
            ]
        );
        // two chips are a union
        b.kinds.insert("Script".into());
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert_eq!(b.rows.len(), 4);
        // with a search
        b.query = "rock".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        assert!(names(&b).iter().all(|p| !p.starts_with("materials")));
        assert_eq!(b.rows.len(), 3);
    }

    #[test]
    fn the_tree_shows_open_folders_only_and_selection_works() {
        let (_g, lib, reg) = lib_with(&FILES);
        let mut b = Browser::default();
        b.refresh(&lib, &reg);
        let t: Vec<(&str, usize)> = b.tree.iter().map(|r| (r.path.as_str(), r.depth)).collect();
        assert_eq!(
            t,
            [("", 0), ("materials", 1), ("scripts", 1), ("textures", 1)]
        );
        assert!(b.tree[3].has_children && !b.tree[3].open);
        b.expanded.insert("textures".into());
        b.built_lib = 0;
        b.refresh(&lib, &reg);
        assert!(
            b.tree
                .iter()
                .any(|r| r.path == "textures/ui" && r.depth == 2)
        );
        // selection: click, extend, range
        b.dir = "textures".into();
        b.changed_inputs();
        b.refresh(&lib, &reg);
        b.click("textures/moss.png", false, false);
        assert_eq!(b.single(), Some("textures/moss.png"));
        b.click("textures/rock_normal.png", true, false);
        assert_eq!(b.selection.len(), 2);
        b.click("textures/moss.png", true, false);
        assert_eq!(b.single(), Some("textures/rock_normal.png"));
        b.click("textures/ui", false, false);
        b.click("textures/rock_normal.png", false, true);
        assert_eq!(b.selection.len(), 3, "{:?}", b.selection);
    }

    #[test]
    fn a_new_project_starts_at_the_root_and_keeps_the_view_mode() {
        let mut b = Browser {
            dir: "data".into(),
            query: "hard".into(),
            mode: Mode::List,
            selection: vec!["data/a.ron".into()],
            ..Default::default()
        };
        b.expanded.insert("data".into());
        b.for_a_new_project();
        assert!(b.dir.is_empty() && b.query.is_empty() && b.selection.is_empty());
        assert!(b.expanded.is_empty());
        assert_eq!(b.mode, Mode::List);
    }

    #[test]
    fn names_sizes_and_kinds_read_well() {
        assert_eq!(size_text(12), "12 B");
        assert_eq!(size_text(1536), "1.5 KB");
        assert_eq!(size_text(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(kind_label(&kinds::MATERIAL), "Materials");
        assert_eq!(kind_name(&kinds::SHADER_GRAPH), "Shader graph");
        assert_eq!("Move rock".to_lowercase_first(), "move rock");
    }
}
