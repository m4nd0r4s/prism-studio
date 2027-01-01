//! The dock tree (SH1): the window's layout as data, with no UI.
//!
//! The layout is a **tree** from the start (docs/studio-ux.md §3.2): `Split` nodes (an axis and
//! sized children) and `Tabs` nodes (a group of panel ids). The three docks and the bottom dock
//! are not special nodes, they are fixed *positions* in the tree (see [`Dock::path`]): the root is
//! a horizontal split `[left, centre, right]` and the centre is a vertical split `[docs, bottom]`.
//! Every preset has that skeleton, so hiding a dock is a flag and nothing is rewritten when
//! drag-to-redock (SH5) arrives.
//!
//! The file is `layout.ron` in the per-user directory. Reading is forgiving: unknown fields are
//! ignored, sizes and indices are clamped, and a file that does not parse is moved to
//! `layout.ron.bad` and the default is used (the caller gets a notice to toast).
//!
//! `session.ron` ([`SessionFile`]) is the per-project half: what is open and which Hierarchy rows
//! are folded.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util::write_atomic;

/// The layout file's name.
pub const LAYOUT_FILE: &str = "layout.ron";
/// The version written; a file of another version is read as far as it parses.
pub const VERSION: u32 = 2;

/// The panel id of the Docs group's content: the Studio's project bar, tabs and document.
pub const DOCS: &str = "studio.docs";
/// The panel id of the shell's zone. Layouts saved before I2 hold it: it reads as [`PROPERTIES`].
pub const ZONE: &str = "studio.zone";
/// The right dock's face: one Properties panel, whose content follows the selection (I2).
pub const PROPERTIES: &str = "studio.properties";
/// The id of the active document's panel (state, steps): it joins the right dock when opened.
pub const DOCUMENT: &str = "studio.document";
/// The History panel (S10): the project timeline, a file's saved versions, the play change set.
pub const HISTORY: &str = "studio.history";
/// The Marketplace panel (K1): the local registry, the packages of the project.
pub const MARKETPLACE: &str = "studio.marketplace";
/// The Export panel (S14): the build profile, the check, the stages, the report.
pub const EXPORT: &str = "studio.export";
/// A Prism tool's panel id is this followed by the page id (`prism.Materials`): it joins a dock
/// when opened from *Window ▸ Prism* or the palette, and leaves it when closed.
pub const TOOL_PREFIX: &str = "prism.";

/// Whether `id` is a Prism tool's panel.
pub fn is_tool(id: &str) -> bool {
    id.starts_with(TOOL_PREFIX)
}

/// Whether a panel joins and leaves its dock on demand (Prism's tools, the Document panel, and the
/// panels of editor extensions, `ext.<package>.<panel>`).
pub fn is_dynamic(id: &str) -> bool {
    is_tool(id)
        || id == DOCUMENT
        || id == HISTORY
        || id == MARKETPLACE
        || id == EXPORT
        || id.starts_with("ext.")
}

/// Prism's tools that are logs or timelines open in the bottom dock, the others in the right one.
pub fn tool_is_bottom(id: &str) -> bool {
    matches!(id, "prism.Graph")
}

/// A child's size along its parent's axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Size {
    /// Logical pixels.
    Px(f32),
    /// A share of what the pixel-sized siblings leave.
    Frac(f32),
    /// What is left.
    Fill,
}

/// A split's axis: `Horizontal` lays the children left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    /// Side by side.
    Horizontal,
    /// One above the other.
    Vertical,
}

/// What a tab group holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabKind {
    /// Panels.
    #[default]
    Tools,
    /// Documents.
    Docs,
}

/// A node of the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    /// Sized children along an axis.
    Split {
        /// The axis.
        axis: Axis,
        /// The children, in order.
        children: Vec<Child>,
    },
    /// A tab group.
    Tabs {
        /// What it holds.
        #[serde(default)]
        kind: TabKind,
        /// The shown panel (an index into `panels`).
        #[serde(default)]
        active: usize,
        /// Panel ids, in tab order.
        panels: Vec<String>,
    },
}

/// A child of a split.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Child {
    /// Its size.
    pub size: Size,
    /// Its content.
    pub node: Node,
}

/// The docks that can be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dock {
    /// Hierarchy and Assets.
    #[serde(rename = "left")]
    Left,
    /// Console and Build output, under the centre.
    #[serde(rename = "bottom")]
    Bottom,
    /// Details and Prism's pages.
    #[serde(rename = "right")]
    Right,
}

/// The two shapes of the skeleton the docks hang from.
///
/// `Wide` (UX1b, every preset) is a vertical split `[[left, docs, right], bottom]`: the bottom dock
/// spans the whole window. `Side` (what a layout saved before UX1b holds) is a horizontal split
/// `[left, [docs, bottom], right]`: the bottom dock sits under the centre only. Both are read and
/// drawn; nothing converts one to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skeleton {
    /// Bottom dock under the centre only.
    Side,
    /// Bottom dock across the window.
    Wide,
}

impl Dock {
    /// Smallest and largest size, logical px (the bottom's smallest is its tab bar).
    pub fn limits(self) -> (f32, f32) {
        match self {
            Dock::Left => (220.0, 560.0),
            Dock::Bottom => (120.0, 720.0),
            Dock::Right => (360.0, 720.0),
        }
    }

    /// The name in menus and in the palette.
    pub fn label(self) -> &'static str {
        match self {
            Dock::Left => "Left dock",
            Dock::Bottom => "Bottom dock",
            Dock::Right => "Right dock",
        }
    }
}

/// The presets of *Layout ▾*, in menu order.
pub const PRESETS: [&str; 5] = ["Default", "Assets left", "Tall viewport", "Debug", "Focus"];

/// The default left dock's width, logical px.
pub const DEFAULT_LEFT: f32 = 280.0;
/// The default right dock's width, logical px.
pub const DEFAULT_RIGHT: f32 = 372.0;
/// The default bottom dock's height, logical px.
pub const DEFAULT_BOTTOM: f32 = 252.0;

/// The narrowest the centre (the documents) may get before a side dock gives way, logical px.
pub const CENTRE_MIN: f32 = 480.0;
/// The shortest the centre (tabs, toolbar and a usable viewport) may get before the bottom dock
/// gives way, logical px.
pub const CENTRE_MIN_H: f32 = 300.0;
/// The least height the bottom dock shrinks to (its tab strip, a toolbar and a few rows).
pub const BOTTOM_FLOOR: f32 = 150.0;

/// The height the bottom dock takes in a window `window_h` tall when its saved height is `saved`:
/// the saved one while the centre keeps [`CENTRE_MIN_H`], else what is left, never under
/// [`BOTTOM_FLOOR`] (and never more than saved).
pub fn fit_bottom(window_h: f32, saved: f32) -> f32 {
    let room = window_h - CENTRE_MIN_H;
    if room >= saved {
        saved
    } else {
        room.max(BOTTOM_FLOOR).min(saved)
    }
}

/// A splitter's thickness (`kit::split::HANDLE`), logical px.
pub const HANDLE_W: f32 = 4.0;

/// How a side dock is drawn in the room there is. The user's saved size and open state are never
/// touched: this is recomputed from them whenever the window changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// The saved width.
    Normal,
    /// Narrower than saved, logical px.
    Width(f32),
    /// Out of the way until there is room (or the user asks for it).
    Collapsed,
}

/// The least a side dock shrinks to before it collapses, logical px.
pub fn side_floor(dock: Dock) -> f32 {
    match dock {
        Dock::Right => 280.0,
        _ => 200.0,
    }
}

/// What the side docks that show (`sides`: dock and saved width) get in a window `window_w` wide:
/// they shrink toward their floors first and collapse one by one, before the centre goes under
/// [`CENTRE_MIN`]. The dock `keep` collapses last; with no preference the left one goes first.
/// The result has an entry for every dock in `sides`.
pub fn fit_sides(window_w: f32, sides: &[(Dock, f32)], keep: Option<Dock>) -> Vec<(Dock, Fit)> {
    let mut order: Vec<Dock> = sides.iter().map(|(d, _)| *d).collect();
    // collapse order: the kept dock last, otherwise the left one first
    order.sort_by_key(|d| match (Some(*d) == keep, *d == Dock::Left) {
        (true, _) => 2,
        (false, true) => 0,
        (false, false) => 1,
    });
    let saved = |d: Dock| sides.iter().find(|(x, _)| *x == d).map_or(0.0, |(_, w)| *w);
    let mut live: Vec<Dock> = sides.iter().map(|(d, _)| *d).collect();
    let mut out: Vec<(Dock, Fit)> = Vec::new();
    loop {
        let room = window_w - CENTRE_MIN - HANDLE_W * live.len() as f32;
        let total: f32 = live.iter().map(|d| saved(*d)).sum();
        let floors: f32 = live.iter().map(|d| side_floor(*d).min(saved(*d))).sum();
        if total <= room || live.is_empty() {
            out.extend(live.iter().map(|d| (*d, Fit::Normal)));
            break;
        }
        if floors <= room {
            let t = ((room - floors) / (total - floors)).clamp(0.0, 1.0);
            for d in &live {
                let (s, f) = (saved(*d), side_floor(*d).min(saved(*d)));
                out.push((*d, Fit::Width((f + t * (s - f)).round())));
            }
            break;
        }
        // the first of the collapse order that is still live goes
        let gone = order
            .iter()
            .copied()
            .find(|d| live.contains(d))
            .unwrap_or(Dock::Left);
        live.retain(|d| *d != gone);
        out.push((gone, Fit::Collapsed));
    }
    out
}

/// The window's layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The format version.
    #[serde(default)]
    pub version: u32,
    /// The preset this started from (or `"Custom"`).
    #[serde(default)]
    pub preset: String,
    /// The tree.
    pub root: Node,
    /// Docks the user hid.
    #[serde(default)]
    pub hidden: Vec<Dock>,
    /// A panel id while `Shift+Space` is on.
    #[serde(default)]
    pub maximised: Option<String>,
    /// Focus mode: the three docks hidden; `hidden` is kept so it restores exactly.
    #[serde(default)]
    pub focus: bool,
    /// The bottom dock shows its tab bar only.
    #[serde(default)]
    pub bottom_collapsed: bool,
    /// Each panel's state blob (the panel's own codec).
    #[serde(default)]
    pub state: BTreeMap<String, String>,
}

fn tabs(panels: &[&str]) -> Node {
    Node::Tabs {
        kind: TabKind::Tools,
        active: 0,
        panels: panels.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn child(size: Size, node: Node) -> Child {
    Child { size, node }
}

/// `[[left, docs, right], bottom]`: the bottom dock across the window.
fn skeleton(left: Child, bottom: Child, right_px: f32) -> Node {
    Node::Split {
        axis: Axis::Vertical,
        children: vec![
            child(
                Size::Fill,
                Node::Split {
                    axis: Axis::Horizontal,
                    children: vec![
                        left,
                        child(
                            Size::Fill,
                            Node::Tabs {
                                kind: TabKind::Docs,
                                active: 0,
                                panels: vec![DOCS.to_string()],
                            },
                        ),
                        child(Size::Px(right_px), tabs(&[PROPERTIES])),
                    ],
                },
            ),
            bottom,
        ],
    }
}

const BOTTOM: [&str; 7] = [
    "studio.console",
    "studio.build",
    "studio.problems",
    "studio.profiler",
    "studio.debugger",
    "studio.repl",
    "studio.tests",
];

/// Panels that a layout saved before they existed does not hold: `open` adds them to the bottom
/// dock's group (S12).
const LATE_BOTTOM: [&str; 8] = [
    "studio.debugger",
    "studio.repl",
    "studio.tests",
    "studio.sound",
    "studio.economy",
    "studio.secrets",
    "studio.residents",
    "studio.trama",
];

impl Default for Layout {
    fn default() -> Self {
        Layout::preset("Default")
    }
}

impl Layout {
    /// A preset by name (an unknown name is the default).
    pub fn preset(name: &str) -> Layout {
        let both_left = |px: f32| {
            child(
                Size::Px(px),
                Node::Split {
                    axis: Axis::Vertical,
                    children: vec![
                        child(Size::Frac(0.41), tabs(&["studio.hierarchy"])),
                        child(Size::Frac(0.59), tabs(&["studio.assets"])),
                    ],
                },
            )
        };
        let hierarchy = |px: f32| child(Size::Px(px), tabs(&["studio.hierarchy"]));
        let assets_first: Vec<&str> = std::iter::once("studio.assets").chain(BOTTOM).collect();
        let (root, bottom_collapsed, focus) = match name {
            "Assets left" => (
                skeleton(
                    both_left(312.0),
                    child(Size::Px(272.0), tabs(&BOTTOM)),
                    DEFAULT_RIGHT,
                ),
                false,
                false,
            ),
            "Tall viewport" => (
                skeleton(
                    both_left(260.0),
                    child(Size::Px(272.0), tabs(&BOTTOM)),
                    DEFAULT_RIGHT,
                ),
                true,
                false,
            ),
            "Debug" => (
                skeleton(
                    both_left(312.0),
                    child(
                        Size::Px(420.0),
                        tabs(&[
                            "studio.console",
                            "studio.debugger",
                            "studio.repl",
                            "studio.tests",
                            "studio.profiler",
                            "studio.build",
                            "studio.problems",
                        ]),
                    ),
                    DEFAULT_RIGHT,
                ),
                false,
                false,
            ),
            "Focus" => (
                skeleton(
                    hierarchy(DEFAULT_LEFT),
                    child(Size::Px(DEFAULT_BOTTOM), tabs(&assets_first)),
                    DEFAULT_RIGHT,
                ),
                false,
                true,
            ),
            // The default (UX1b): Hierarchy left, the scene in the centre, Properties right, and
            // Assets across the bottom as the open tab of the dock the Console lives in.
            _ => (
                skeleton(
                    hierarchy(DEFAULT_LEFT),
                    child(Size::Px(DEFAULT_BOTTOM), tabs(&assets_first)),
                    DEFAULT_RIGHT,
                ),
                false,
                false,
            ),
        };
        let name = if PRESETS.contains(&name) {
            name
        } else {
            "Default"
        };
        Layout {
            version: VERSION,
            preset: name.to_string(),
            root,
            hidden: Vec::new(),
            maximised: None,
            focus,
            bottom_collapsed,
            state: BTreeMap::new(),
        }
    }

    /// Which skeleton the tree has: a vertical split at the root is [`Skeleton::Wide`].
    pub fn skeleton(&self) -> Skeleton {
        match &self.root {
            Node::Split {
                axis: Axis::Vertical,
                ..
            } => Skeleton::Wide,
            _ => Skeleton::Side,
        }
    }

    /// Where `dock` sits in the tree: child indices from the root (see [`Skeleton`]).
    pub fn dock_path(&self, dock: Dock) -> &'static [usize] {
        match (self.skeleton(), dock) {
            (Skeleton::Side, Dock::Left) => &[0],
            (Skeleton::Side, Dock::Bottom) => &[1, 1],
            (Skeleton::Side, Dock::Right) => &[2],
            (Skeleton::Wide, Dock::Left) => &[0, 0],
            (Skeleton::Wide, Dock::Bottom) => &[1],
            (Skeleton::Wide, Dock::Right) => &[0, 2],
        }
    }

    /// The path of the group that holds the documents.
    pub fn docs_path(&self) -> &'static [usize] {
        match self.skeleton() {
            Skeleton::Side => &[1, 0],
            Skeleton::Wide => &[0, 1],
        }
    }

    /// The node at `path`.
    pub fn node(&self, path: &[usize]) -> Option<&Node> {
        let mut n = &self.root;
        for i in path {
            match n {
                Node::Split { children, .. } => n = &children.get(*i)?.node,
                Node::Tabs { .. } => return None,
            }
        }
        Some(n)
    }

    /// The node at `path`, mutable.
    pub fn node_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        let mut n = &mut self.root;
        for i in path {
            match n {
                Node::Split { children, .. } => n = &mut children.get_mut(*i)?.node,
                Node::Tabs { .. } => return None,
            }
        }
        Some(n)
    }

    /// The size of the child at `path` (the root has none).
    pub fn size(&self, path: &[usize]) -> Option<Size> {
        let (last, parent) = path.split_last()?;
        match self.node(parent)? {
            Node::Split { children, .. } => children.get(*last).map(|c| c.size),
            Node::Tabs { .. } => None,
        }
    }

    /// Sets the size of the child at `path`, clamped for a dock. `true` if it changed.
    pub fn set_size(&mut self, path: &[usize], size: Size) -> bool {
        let Some((last, parent)) = path.split_last() else {
            return false;
        };
        let limits = self.dock_at(path).map(Dock::limits);
        let size = match (size, limits) {
            (Size::Px(p), Some((lo, hi))) => Size::Px(p.clamp(lo, hi)),
            (Size::Px(p), None) => Size::Px(p.max(40.0)),
            (Size::Frac(f), _) => Size::Frac(f.max(0.05)),
            (s, _) => s,
        };
        match self.node_mut(parent) {
            Some(Node::Split { children, .. }) => match children.get_mut(*last) {
                Some(c) if c.size != size => {
                    c.size = size;
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether `dock` shows (not hidden, not in focus mode).
    pub fn shows(&self, dock: Dock) -> bool {
        !self.focus && !self.hidden.contains(&dock)
    }

    /// Hides or shows `dock`. Showing a dock while in focus mode leaves focus mode.
    pub fn toggle(&mut self, dock: Dock) {
        if self.focus {
            self.focus = false;
            self.hidden.retain(|d| *d != dock);
            return;
        }
        if let Some(i) = self.hidden.iter().position(|d| *d == dock) {
            self.hidden.remove(i);
        } else {
            self.hidden.push(dock);
        }
    }

    /// Focus mode on or off; `hidden` is untouched, so it restores exactly.
    pub fn toggle_focus(&mut self) {
        self.focus = !self.focus;
    }

    /// Every panel id of the tree, in order.
    pub fn panels(&self) -> Vec<String> {
        fn walk(n: &Node, out: &mut Vec<String>) {
            match n {
                Node::Split { children, .. } => children.iter().for_each(|c| walk(&c.node, out)),
                Node::Tabs { panels, .. } => out.extend(panels.iter().cloned()),
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    /// Whether `panel` is on screen: the shown tab of its group, in a dock that shows (not hidden,
    /// not in focus mode, not the collapsed bottom dock).
    pub fn visible(&self, panel: &str) -> bool {
        let Some(path) = self.find(panel) else {
            return false;
        };
        let Some(Node::Tabs { active, panels, .. }) = self.node(&path) else {
            return false;
        };
        if panels.get(*active).map(String::as_str) != Some(panel) {
            return false;
        }
        match self.dock_at(&path) {
            Some(d) => self.shows(d) && !(d == Dock::Bottom && self.bottom_collapsed),
            None => true,
        }
    }

    /// The path of the group that holds `panel`.
    pub fn find(&self, panel: &str) -> Option<Vec<usize>> {
        fn walk(n: &Node, panel: &str, at: &mut Vec<usize>) -> bool {
            match n {
                Node::Tabs { panels, .. } => panels.iter().any(|p| p == panel),
                Node::Split { children, .. } => {
                    for (i, c) in children.iter().enumerate() {
                        at.push(i);
                        if walk(&c.node, panel, at) {
                            return true;
                        }
                        at.pop();
                    }
                    false
                }
            }
        }
        let mut at = Vec::new();
        walk(&self.root, panel, &mut at).then_some(at)
    }

    /// The dock a group path lies in.
    pub fn dock_of(&self, path: &[usize]) -> Option<Dock> {
        [Dock::Left, Dock::Bottom, Dock::Right]
            .into_iter()
            .find(|d| path.starts_with(self.dock_path(*d)))
    }

    /// The dock whose own node is exactly `path` (a split handle's target).
    pub fn dock_at(&self, path: &[usize]) -> Option<Dock> {
        [Dock::Left, Dock::Bottom, Dock::Right]
            .into_iter()
            .find(|d| self.dock_path(*d) == path)
    }

    /// `dock.open`: makes `panel` the shown tab of its group, shows its dock (leaving focus
    /// mode, uncollapsing the bottom) and ends a maximise of another panel. `false` if no group
    /// holds it.
    pub fn open(&mut self, panel: &str) -> bool {
        if self.find(panel).is_none() && LATE_BOTTOM.contains(&panel) {
            // a layout saved before S12: the panel joins the group that holds the Console
            if let Some(p) = self.find("studio.console")
                && let Some(Node::Tabs { panels, .. }) = self.node_mut(&p)
            {
                panels.push(panel.to_string());
            }
        }
        if self.find(panel).is_none() && is_dynamic(panel) {
            // a tool joins the group of its home: the bottom dock's for logs and timelines, the
            // right dock's (next to Properties) for the rest
            let home = if tool_is_bottom(panel) {
                "studio.console"
            } else {
                PROPERTIES
            };
            if let Some(p) = self.find(home)
                && let Some(Node::Tabs { panels, .. }) = self.node_mut(&p)
            {
                panels.push(panel.to_string());
            }
        }
        let Some(path) = self.find(panel) else {
            return false;
        };
        if let Some(Node::Tabs { active, panels, .. }) = self.node_mut(&path)
            && let Some(i) = panels.iter().position(|p| p == panel)
        {
            *active = i;
        }
        if let Some(dock) = self.dock_of(&path) {
            self.focus = false;
            self.hidden.retain(|d| *d != dock);
            if dock == Dock::Bottom {
                self.bottom_collapsed = false;
            }
        }
        if self.maximised.as_deref().is_some_and(|m| m != panel) {
            self.maximised = None;
        }
        true
    }

    /// Closes a dynamic panel (a Prism tool, the Document): it leaves its group, the previous tab
    /// shows. `false` for any other panel or one that is not open.
    pub fn close(&mut self, panel: &str) -> bool {
        if !is_dynamic(panel) {
            return false;
        }
        let Some(path) = self.find(panel) else {
            return false;
        };
        if let Some(Node::Tabs { active, panels, .. }) = self.node_mut(&path)
            && let Some(i) = panels.iter().position(|p| p == panel)
        {
            panels.remove(i);
            if *active >= i {
                *active = active.saturating_sub(1);
            }
            if *active >= panels.len() {
                *active = 0;
            }
        }
        if self.maximised.as_deref() == Some(panel) {
            self.maximised = None;
        }
        true
    }

    /// The dynamic panels that are open, in tree order.
    pub fn open_tools(&self) -> Vec<String> {
        self.panels()
            .into_iter()
            .filter(|p| is_dynamic(p))
            .collect()
    }

    /// Moves the tab at `from` to `to` inside the group at `path`; the shown tab stays shown.
    pub fn reorder(&mut self, path: &[usize], from: usize, to: usize) -> bool {
        let Some(Node::Tabs { active, panels, .. }) = self.node_mut(path) else {
            return false;
        };
        if from >= panels.len() || to >= panels.len() || from == to {
            return false;
        }
        let shown = panels.get(*active).cloned();
        let p = panels.remove(from);
        panels.insert(to, p);
        if let Some(s) = shown
            && let Some(i) = panels.iter().position(|x| *x == s)
        {
            *active = i;
        }
        true
    }

    /// Brings a read layout into range: indices, sizes, the skeleton the docks rely on.
    pub fn sanitize(&mut self) {
        fn walk(n: &mut Node) {
            match n {
                Node::Split { children, .. } => children.iter_mut().for_each(|c| {
                    if let Size::Frac(f) = &mut c.size
                        && !(f.is_finite() && *f > 0.0)
                    {
                        *f = 1.0;
                    }
                    if let Size::Px(p) = &mut c.size
                        && !(p.is_finite() && *p > 0.0)
                    {
                        *p = 200.0;
                    }
                    walk(&mut c.node);
                }),
                Node::Tabs { active, panels, .. } => {
                    if *active >= panels.len() {
                        *active = 0;
                    }
                }
            }
        }
        walk(&mut self.root);
        // layouts of before I2: the zone is Properties now; tools open per project, not per user
        fn rename(n: &mut Node) {
            match n {
                Node::Split { children, .. } => {
                    children.iter_mut().for_each(|c| rename(&mut c.node))
                }
                Node::Tabs { active, panels, .. } => {
                    for p in panels.iter_mut() {
                        if p == ZONE {
                            *p = PROPERTIES.to_string();
                        }
                    }
                    panels.retain(|p| !is_dynamic(p));
                    if *active >= panels.len() {
                        *active = 0;
                    }
                }
            }
        }
        rename(&mut self.root);
        for d in [Dock::Left, Dock::Bottom, Dock::Right] {
            let at = self.dock_path(d);
            if let Some(Size::Px(p)) = self.size(at) {
                self.set_size(at, Size::Px(p));
            }
        }
        self.hidden.dedup();
        self.version = VERSION;
        // The docks need the skeleton: anything else is a layout this Studio cannot draw.
        if [Dock::Left, Dock::Right, Dock::Bottom]
            .iter()
            .any(|d| self.node(self.dock_path(*d)).is_none())
            || self.find(DOCS).as_deref() != Some(self.docs_path())
        {
            *self = Layout::default();
        }
    }

    /// Reads `dir/layout.ron`. A missing file is the default; one that does not parse is moved
    /// to `layout.ron.bad` and the default is used, with a notice.
    pub fn load(dir: &Path) -> (Layout, Option<String>) {
        let path = dir.join(LAYOUT_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Layout::default(), None),
            Err(e) => {
                return (
                    Layout::default(),
                    Some(format!(
                        "layout.ron could not be read ({e}); using the default layout"
                    )),
                );
            }
        };
        match ron::from_str::<Layout>(&text) {
            Ok(mut l) => {
                l.sanitize();
                (l, None)
            }
            Err(e) => {
                let bad: PathBuf = dir.join(format!("{LAYOUT_FILE}.bad"));
                let _ = fs::rename(&path, &bad);
                (
                    Layout::default(),
                    Some(format!(
                        "layout.ron did not parse ({e}); kept as layout.ron.bad, using the default layout"
                    )),
                )
            }
        }
    }

    /// Writes `dir/layout.ron` atomically.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        write_atomic(&dir.join(LAYOUT_FILE), text.as_bytes())
    }
}

/// The per-project half (`.prism/session.ron`): what is open, and which Hierarchy rows are folded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFile {
    /// Open documents (project-relative paths), in tab order.
    #[serde(default)]
    pub docs: Vec<String>,
    /// The active one.
    #[serde(default)]
    pub active: Option<String>,
    /// Hierarchy rows folded shut (entity ids).
    #[serde(default)]
    pub collapsed: Vec<String>,
    /// The Prism tools (and the Document panel) open in this project, in tab order (I2).
    #[serde(default)]
    pub tools: Vec<String>,
    /// The tool that was the shown tab of its group.
    #[serde(default)]
    pub tool_active: Option<String>,
}

impl SessionFile {
    /// `root/.prism/session.ron`.
    pub fn path(root: &Path) -> PathBuf {
        root.join(".prism").join("session.ron")
    }

    /// Reads it; anything wrong is an empty session.
    pub fn load(root: &Path) -> SessionFile {
        fs::read_to_string(Self::path(root))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes it atomically.
    pub fn save(&self, root: &Path) -> io::Result<()> {
        let path = Self::path(root);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        write_atomic(&path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bottom_dock_gives_way_on_a_short_window() {
        use super::*;
        // a tall window: the saved height
        assert_eq!(fit_bottom(985.0, 252.0), 252.0);
        // a short one: what the centre leaves, not under the floor
        assert_eq!(fit_bottom(480.0, 252.0), 180.0);
        assert_eq!(fit_bottom(400.0, 252.0), BOTTOM_FLOOR);
        // never more than saved
        assert_eq!(fit_bottom(2000.0, 100.0), 100.0);
    }
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("prism-dock-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn every_preset_has_the_skeleton_and_round_trips() {
        for name in PRESETS {
            let l = Layout::preset(name);
            assert_eq!(l.preset, name);
            assert_eq!(l.skeleton(), Skeleton::Wide, "{name}");
            for d in [Dock::Left, Dock::Bottom, Dock::Right] {
                assert!(l.node(l.dock_path(d)).is_some(), "{name}: {d:?}");
            }
            assert_eq!(l.find(DOCS).as_deref(), Some(l.docs_path()));
            let text = ron::ser::to_string_pretty(&l, ron::ser::PrettyConfig::default()).unwrap();
            assert_eq!(ron::from_str::<Layout>(&text).unwrap(), l, "{name}");
        }
    }

    #[test]
    fn the_default_has_assets_across_the_bottom() {
        let l = Layout::default();
        assert_eq!(l.find("studio.hierarchy"), Some(vec![0, 0]));
        assert_eq!(l.find(PROPERTIES), Some(vec![0, 2]));
        assert_eq!(l.find(DOCS), Some(vec![0, 1]));
        // Assets is the open tab of the bottom dock, with the Console and the rest beside it
        let at = l.find("studio.assets").unwrap();
        assert_eq!(at, vec![1]);
        assert_eq!(l.find("studio.console"), Some(at.clone()));
        let Some(Node::Tabs { active, panels, .. }) = l.node(&at) else {
            panic!()
        };
        assert_eq!((*active, panels[0].as_str()), (0, "studio.assets"));
        assert!(l.visible("studio.assets") && !l.visible("studio.console"));
        // the old default is a preset
        let old = Layout::preset("Assets left");
        assert_eq!(old.find("studio.assets"), Some(vec![0, 0, 1]));
    }

    /// A layout saved before UX1b has the bottom dock under the centre only. It is still read,
    /// drawn and addressed; nothing converts it.
    #[test]
    fn a_layout_with_the_old_skeleton_keeps_working() {
        let old = r#"(version: 2, preset: "Custom", root: Split(axis: Horizontal, children: [
            (size: Px(312.0), node: Tabs(panels: ["studio.hierarchy"])),
            (size: Fill, node: Split(axis: Vertical, children: [
                (size: Fill, node: Tabs(kind: Docs, panels: ["studio.docs"])),
                (size: Px(272.0), node: Tabs(panels: ["studio.assets", "studio.console"])),
            ])),
            (size: Px(372.0), node: Tabs(panels: ["studio.properties"])),
        ]))"#;
        let mut l: Layout = ron::from_str(old).unwrap();
        l.sanitize();
        assert_eq!(l.skeleton(), Skeleton::Side);
        assert_eq!(l.preset, "Custom");
        assert_eq!(l.dock_path(Dock::Bottom), &[1, 1]);
        assert_eq!(l.find("studio.assets"), Some(vec![1, 1]));
        assert_eq!(l.dock_of(&[1, 1]), Some(Dock::Bottom));
        assert_eq!(l.dock_at(&[2]), Some(Dock::Right));
        assert_eq!(l.size(l.dock_path(Dock::Left)), Some(Size::Px(312.0)));
        assert!(l.open("studio.console") && l.visible("studio.console"));
    }

    fn fit(w: f32, keep: Option<Dock>) -> Vec<(Dock, Fit)> {
        let mut v = fit_sides(w, &[(Dock::Left, 280.0), (Dock::Right, 372.0)], keep);
        v.sort_by_key(|(d, _)| *d == Dock::Right);
        v
    }

    #[test]
    fn side_docks_shrink_then_collapse_before_the_centre_is_under_480() {
        use Fit::*;
        let get = |v: &[(Dock, Fit)], d| v.iter().find(|(x, _)| *x == d).unwrap().1;
        // room: nothing changes
        let v = fit(1728.0, None);
        assert_eq!(
            (get(&v, Dock::Left), get(&v, Dock::Right)),
            (Normal, Normal)
        );
        // tighter: both shrink, the centre stays at 480 or more
        let v = fit(1100.0, None);
        let (Width(l), Width(r)) = (get(&v, Dock::Left), get(&v, Dock::Right)) else {
            panic!("{v:?}")
        };
        assert!(
            (200.0..280.0).contains(&l) && (280.0..372.0).contains(&r),
            "{l} {r}"
        );
        assert!(1100.0 - l - r - 2.0 * HANDLE_W >= CENTRE_MIN - 1.0);
        // half a screen: the left dock collapses, the right keeps its width
        let v = fit(864.0, None);
        assert_eq!(
            (get(&v, Dock::Left), get(&v, Dock::Right)),
            (Collapsed, Normal)
        );
        // the user asked for the left one: the right gives way instead
        let v = fit(864.0, Some(Dock::Left));
        assert_eq!(
            (get(&v, Dock::Left), get(&v, Dock::Right)),
            (Normal, Collapsed)
        );
        // a very narrow window: both are out of the way
        let v = fit(600.0, None);
        assert_eq!(
            (get(&v, Dock::Left), get(&v, Dock::Right)),
            (Collapsed, Collapsed)
        );
        // one dock only
        assert_eq!(
            fit_sides(800.0, &[(Dock::Right, 372.0)], None),
            vec![(Dock::Right, Fit::Width(316.0))]
        );
        assert_eq!(
            fit_sides(700.0, &[(Dock::Right, 372.0)], None),
            vec![(Dock::Right, Fit::Collapsed)]
        );
    }

    #[test]
    fn hide_show_focus_and_open() {
        let mut l = Layout::default();
        l.toggle(Dock::Left);
        assert!(!l.shows(Dock::Left) && l.shows(Dock::Right));
        l.toggle_focus();
        assert!(!l.shows(Dock::Right));
        l.toggle_focus();
        assert!(!l.shows(Dock::Left), "focus mode restores exactly");
        l.bottom_collapsed = true;
        assert!(l.open("studio.build"));
        assert!(l.shows(Dock::Bottom) && !l.bottom_collapsed);
        assert!(l.open("studio.hierarchy") && l.shows(Dock::Left));
        assert!(!l.open("nope.nothing"));
    }

    #[test]
    fn a_panel_is_visible_only_as_the_shown_tab_of_a_shown_dock() {
        let mut l = Layout::default();
        assert!(l.visible(PROPERTIES));
        assert!(!l.visible("nope.nothing"));
        l.toggle(Dock::Right);
        assert!(!l.visible(PROPERTIES), "a hidden dock shows nothing");
        l.toggle(Dock::Right);
        l.toggle_focus();
        assert!(
            !l.visible(PROPERTIES),
            "focus mode shows only the documents"
        );
        l.toggle_focus();
        // a second panel in the same group takes the shown tab, the first one is behind it
        assert!(l.open("studio.history"));
        assert!(l.visible("studio.history") && !l.visible(PROPERTIES));
    }

    #[test]
    fn tools_join_their_home_and_leave_on_close() {
        let mut l = Layout::default();
        assert_eq!(l.find(PROPERTIES), Some(vec![0, 2]));
        assert!(l.open("prism.Materials"));
        assert_eq!(
            l.find("prism.Materials"),
            Some(vec![0, 2]),
            "next to Properties"
        );
        assert!(l.open("prism.Graph"));
        assert_eq!(
            l.find("prism.Graph"),
            l.find("studio.console"),
            "a timeline goes to the bottom"
        );
        let mut open = l.open_tools();
        open.sort();
        assert_eq!(open, vec!["prism.Graph", "prism.Materials"]);
        assert!(l.close("prism.Materials") && l.find("prism.Materials").is_none());
        assert!(!l.close("studio.console"), "only tools close");
        // a layout file keeps no tools, and reads the zone as Properties
        let mut old = Layout::default();
        old.open("prism.Nodes");
        let text = ron::ser::to_string_pretty(&old, ron::ser::PrettyConfig::default())
            .unwrap()
            .replace("studio.properties", "studio.zone");
        let mut back: Layout = ron::from_str(&text).unwrap();
        back.sanitize();
        assert!(back.find(PROPERTIES).is_some() && back.open_tools().is_empty());
    }

    #[test]
    fn reorder_keeps_the_shown_tab() {
        let mut l = Layout::default();
        let p = l.find("studio.build").unwrap();
        l.open("studio.build");
        assert!(l.reorder(&p, 2, 4));
        let Some(Node::Tabs { active, panels, .. }) = l.node(&p) else {
            panic!()
        };
        assert_eq!(panels[4], "studio.build");
        assert_eq!(*active, 4);
        assert!(!l.reorder(&p, 9, 0));
    }

    #[test]
    fn sizes_are_clamped_and_a_bad_file_is_set_aside() {
        let mut l = Layout::default();
        let left = l.dock_path(Dock::Left);
        l.set_size(left, Size::Px(9999.0));
        assert_eq!(l.size(left), Some(Size::Px(560.0)));
        let d = tmp("bad");
        fs::write(d.join(LAYOUT_FILE), "this is not ron (").unwrap();
        let (l, notice) = Layout::load(&d);
        assert_eq!(l, Layout::default());
        assert!(notice.is_some() && d.join("layout.ron.bad").exists());
        l.save(&d).unwrap();
        let (again, notice) = Layout::load(&d);
        assert!(notice.is_none() && again == l);
        // a tree without the skeleton is a layout this Studio cannot draw
        fs::write(
            d.join(LAYOUT_FILE),
            "(root: Tabs(panels: [\"studio.docs\"]))",
        )
        .unwrap();
        assert_eq!(Layout::load(&d).0, Layout::default());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_session_file_round_trips_and_forgives() {
        let d = tmp("session");
        assert_eq!(SessionFile::load(&d), SessionFile::default());
        let s = SessionFile {
            docs: vec!["a.scene.ron".into(), "b.mat.ron".into()],
            active: Some("b.mat.ron".into()),
            collapsed: vec!["3".into()],
            tools: vec!["prism.Materials".into()],
            tool_active: Some("prism.Materials".into()),
        };
        s.save(&d).unwrap();
        assert_eq!(SessionFile::load(&d), s);
        fs::write(SessionFile::path(&d), "junk(").unwrap();
        assert_eq!(SessionFile::load(&d), SessionFile::default());
        let _ = fs::remove_dir_all(&d);
    }
}
