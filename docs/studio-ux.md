# Prism Studio: the editor, panel by panel (UX flow spec, design pass 2)

**Status: design, 2026-12-12. Nothing in this file is built unless a "Today" line says so.** It supersedes the
"Editor layout (proposal)" section of [`studio.md`](studio.md) (phase 1, commit `dbad4dc`) where the two differ; the
differences are listed in §16. The pictures are in [`img/layout/`](img/layout/) and the interactive mockup is
[`mockups/editor_layout.html`](mockups/editor_layout.html) (one button per screen; `?s=<id>` shows one screen).

What this file is: for **every panel and every screen** of the editor, its purpose, layout, every state (empty,
loading, normal, selection, multi-selection, error, play mode), every action and how it is triggered (button,
context menu, drag and drop, shortcut, `⌘K`), confirmation and undo, and how it talks to the other panels. Each panel
section ends with **Gap vs today** (what the code does now, read from `crates/prism_studio` at `dbad4dc`, against what
is designed here) and **Prism asks**. The consolidated asks are §14, the session plan §15, the questions left for the
author §17.

Conventions. `⌘` is `Cmd` on macOS and `Ctrl` elsewhere; chords that exist today are the ones in
[`studio.md`](studio.md) "Commands" and "Pages". **Built** / **Partly** / **New** tag every capability in the gap
lists. "Document" is the S2 document manager's word: a file open in the Studio with its own dirty state and undo stack.
Sizes are agent-days as the proposal counts them: **S** 1.5, **M** 3, **L** 5.

---

## 1. The model in one page

Eleven rules. Every later section applies them; when two sections seem to disagree, these win.

1. **The Studio owns the whole window.** Window, dock tree, top bar, menus, status bar, palette, settings, toasts,
   persistence and the redraw loop are the Studio's. Prism supplies **panels** (Materials, Nodes, VFX, Compute,
   Textures, Buffers, Problems, the preview, the Details control set) as embeddable content and a few **services**
   (§2). Prism's own inspector keeps working as one more host of the same panels.
2. **Everything on screen is a panel in a dock tree.** A panel is a tool (Hierarchy, Assets, Details, Console, Build
   output, Problems, Profiler, History) or a document view (a scene's viewport, the Game view, a text editor, the Nodes
   canvas, a hosted Material). The tree is the Studio's, persisted, and rearrangeable (§3).
3. **The viewport is never covered by something you only need a column for.** Column-shaped editors (Material, Data,
   import settings) open in the right dock; canvas-shaped ones (Nodes, VFX timeline) open **beside** the viewport by
   splitting the centre; text opens in the centre group.
4. **One selection, one primary.** Hierarchy, viewport, Game view and Details share a selection. A multi-selection has
   one *primary* (the last clicked): Details shows the intersection, the gizmo sits at the centre, and "frame",
   "duplicate" and "delete" act on all.
5. **The document is the truth in edit mode; the running world is the truth in play mode.** Edit mode panels read and
   write documents (a scene's text, one line per edit, S4). Play mode rebinds Hierarchy, Details, the viewport and the
   Game view to the **running game** (§5). Panels that edit *assets* (Material, Data) stay bound to documents in both
   modes.
6. **Every edit is one undo step, named.** A drag, a typed value, a multi-edit across five entities, an Apply to
   prefab across two files: one step, with a label the Edit menu and the History panel show. Two stacks exist today
   (project, document); the design keeps them and shows both in History (§7.9).
7. **Nothing waits inside a frame.** Builds, imports, thumbnails, scans, dialogs, the link: all on workers, with a
   visible state (a skeleton, a spinner, a progress bar) and a way out (Cancel, Esc). A panel that is not on screen is
   not built and asks the game for nothing ("closed is free").
8. **Confirmation is for what cannot be undone or what loses someone else's work.** Delete with references asks
   (and lists who uses it); a rename never asks; closing a dirty document asks; Stop with live edits asks; everything
   else just happens and can be undone.
9. **Every action has a ⌘K command and, where it is frequent, a key.** The menus, the context menus, the toolbar
   buttons and the palette are four views of one command table (§4.3); a command that exists in one exists in all.
10. **Drag and drop is typed.** A drag carries a typed payload (assets, entities, a file from Finder). Targets
    advertise what they accept; valid targets light up, invalid ones dim and say why in a tooltip. `Esc` cancels.
11. **The editor survives its game.** A failed build, a crash, a hang, a lost link change a state chip and a few
    panels' sources, never the editor (principle S8 of the proposal).

---

## 2. Studio shell vs Prism panels

This section is the architecture the rest depends on. **Decision (the author, 2026-12-12): Prism does not own the
editor's layout, zones, top bar, drawer or loop. The Studio owns the shell. Prism registers panels and services.**

### 2.1 Why

Today the Studio is a guest in Prism's shell (§2.6 lists exactly where). That is why it feels unlike Unity, Godot or
Unreal: one right zone with a column of pages, a project bar that cannot span the window, a drawer with three fixed
tabs, a graph workspace that covers the left half, toasts placed by a Prism enum, an undo history named by a Prism
trait. Every layout wish (Hierarchy and Assets side by side, a bottom dock, a top bar, a dock tree) is blocked by the
shell, and every fix would mean teaching Prism's shell about the Studio. Reversing the dependency removes the
problem: Prism's panels are content, the Studio is the container.

### 2.2 What belongs to whom

| | Studio (owns) | Prism (offers) |
|---|---|---|
| Window and loop | `Window`, the UI camera, `WinitSettings`, the redraw policy ("the loop sleeps", `wake`), the root node | nothing: a panel never creates a camera, a root or a loop |
| Layout | the **dock tree** (splits, tab groups, drag to redock, maximise, hide, presets, persistence) | each panel's size hints (`min`, `preferred`, "wants width") |
| Chrome | top bar, menus, status bar, palette (`⌘K`), settings window, toasts, tab strips | the kit widgets that draw them (`prism_ui`: tabs, split, tree, menu, tooltip, toast card) |
| Panels | the Studio's own (Hierarchy, Assets, Details, Console, Build output, Problems list, Profiler, History, Scene view, Game view, Text/Script) | the **embeddable** ones: Materials, Nodes (graph), VFX, Particles, Compute, Buffers, Textures, Errors, preview, and the Details control set |
| Services | undo routing, problems list, toasts, command table, asset source, selection, project | the traits and models panels call (`UndoHost`, `ProblemSink`, `Notify`, `CommandSink`, preview, reload signals) |
| Standalone | nothing | `prism_inspector` stays as **one host** of the same panels, with its zone, tabs, drawer and palette, for games that embed the inspector without the Studio |

The line to hold: **a Prism panel never asks "where am I?"** It is given a container node and a size, draws inside
it, and reports what it wants through events. It does not know whether the host is a zone, a dock tab, a floating
window or a test harness.

### 2.3 The panel contract (what the Studio wants from Prism)

Shape, not final names. One crate, `prism_panels` (or a module of the kit crate), with **no dependency on any shell**.

```rust
/// What a panel is. Registered once, at plugin build, in `PanelRegistry` (a resource the host reads).
pub struct PanelSpec {
    pub id: PanelId,                    // "prism.materials": stable, saved in layouts, never a title
    pub title: Cow<'static, str>,
    pub icon: Icon,
    pub accent: Pillar,                 // the colour of its tab underline and focus ring
    pub size: SizeHint,                 // { min: Vec2, preferred: Vec2, wants_width: bool }  a canvas wants width, a form a column
    pub dock: DockHint,                 // Side | Bottom | Centre | Any: a hint; the host decides
    pub open_on: OpenOn,                // None | Asset(&[AssetKind]) | Entity | Document   what "Open in Materials" means
    pub multi: bool,                    // more than one instance at once (false for every panel in the first release)
    pub build: fn(&mut World, &PanelCtx),
    pub state: Option<StateCodec>,      // save and restore: versioned RON bytes (scroll, sub-tab, zoom, selection)
    pub commands: &'static [CommandSpec],
    pub needs: Needs,                   // services required: PREVIEW | EDIT_WORLD | ASSET_SOURCE | UNDO ...
}

/// What the host gives `build`: a container the panel fills, and who it is for.
pub struct PanelCtx {
    pub instance: PanelInstance,        // id + a counter; the key of messages and saved state
    pub root: Entity,                   // a host-made Bevy UI node (flex column, 100% x 100%): the panel's rect
    pub arg: Option<PanelArg>,          // Asset(path) | Document(DocId) | Entity(id)
}
```

**Messages**, as Bevy messages carrying the `PanelInstance` (the Studio already uses messages for `StudioCommand`):

| Host → panel (`PanelMsg`) | Meaning |
|---|---|
| `Show`, `Hide` | the container became visible or hidden (a tab switch, a collapsed dock). `Hide` frees the panel's UI entities after a grace period and keeps its model |
| `Resized(Vec2)` | the root's logical size changed; canvases re-fit, forms re-wrap |
| `Focus` | the panel got keyboard focus; it owns its keys until the host takes focus away |
| `Open(PanelArg)` | show this asset, document or entity (a second double-click on another material re-targets the open panel) |
| `Command(CommandId)` | run one of the panel's registered commands (from a menu, a key or `⌘K`) |
| `SaveState`, `Close` | serialise the state; flush any pending edit (the 150 ms quiet commit) and stop |

| Panel → host (`PanelEvent`) | Meaning |
|---|---|
| `Title(String)`, `Badge(Badge)`, `Dirty(bool)` | the tab's text, count or dot |
| `Wants(Wants)` | `Width(f32)`, `Maximise`, `Attention`: the host may honour it (a graph asks for width; the host splits the centre) |
| `OpenAsset(AssetRef)`, `Reveal(AssetRef)`, `OpenAt(file, line)` | "take me to that asset or line": the host routes it to Assets, the text editor, the right panel |
| `Status(StatusInfo)` | a one-line state for the host's status bar (`3 shader errors`) |
| `Toast(Toast)` | news; the host decides where and for how long |

**Services** are resources of traits the host inserts and panels call, so the host can adapt them:

| Service | Today in Prism | What the Studio needs |
|---|---|---|
| `UndoHost` | `HostHistory` + `UndoStack` (`prism_inspector_core::undo`), named by the shell | a panel records `(scope, label, undo, redo)` or asks the host to turn the edit into one more edit of a document; the host owns `⌘Z`, the History panel and the routing (S6's `DocHistory` is the first implementation) |
| `ProblemSink` | `ErrorLog` (push, clear, no removal, no severity) | `push(Problem { severity, source, owner, location })`, `clear_owner(owner)`; the host merges them with build diagnostics and asset problems in one Problems list |
| `Notify` | `shell::notify` + `ToastPlacement` | `toast(Toast)`; the host places it |
| `CommandSink` | the shell's `CommandRegistry` | a panel's `commands` appear in the host's palette and menus; enabled-ness is a predicate over the world |
| `ThemeProvider` | `PrismThemePlugin { persist: true }` writing `ui.ron` | the host owns the file; the plugin takes a path provider |
| `PreviewService` | one `MaterialPreview` | shared by every hosted material and graph; sized by the host's rect |
| `ReloadSignals` | none for Prism's types (bead `nq1.75`) | an event when a Prism asset (material, shader, graph, effect) reloaded in the game |

### 2.4 How the Studio hosts them

`prism_studio::dock` (new) keeps a `DockTree` (§3.2). Opening a panel is one call, `dock.open(panel_id, arg)`:

1. If an instance for that id and argument exists, **focus it** (a tab switch, un-hide its dock). A single-instance
   panel (`multi: false`) is always re-targeted, never duplicated.
2. Otherwise the host picks a tab group by the panel's `DockHint` and the placement rules (§3.5), spawns a container
   node (`root`), registers the instance, and **calls `build` when the tab first becomes visible**, so a panel that
   is never opened never builds.
3. Tab switches send `Hide` and `Show`. A hidden panel's systems must early-out (`run_if(panel_visible(id))`, a
   helper the contract ships); a panel hidden for more than a few seconds drops its UI entities and keeps its model.
4. Closing sends `SaveState` and `Close`, then despawns the container. The saved state is part of `layout.ron`,
   keyed by instance, so a closed and reopened Materials panel comes back on the same sub-tab.
5. Keys: the host owns **global chords** (`⌘S`, `⌘K`, `⌘B`, `⌘R`, dock toggles); the **focused panel** owns the rest
   (`Delete`, `F2`, `⌘D`, arrows, `/`). The Studio's own panels use the same rule, so there is one focus model.

The Studio's panels are `PanelSpec`s of the same shape, registered in the same `PanelRegistry` (the Studio adds
fields it needs, in its own wrapper). One list therefore feeds the Window menu, `⌘K`, the dock tree and the layout
file, whoever wrote the panel.

### 2.5 How standalone Prism keeps working

`prism_inspector` is split in three layers, in this order of dependency:

```
prism_ui        theme, fonts and icons, the kit (split, tabs, tree, virtual table, menu, tooltip, popover, colour
                picker, curve and gradient editors, node canvas, texture view), PrismThemePlugin   ~33k lines today
prism_panels    the contract of §2.3, the nine panels and the Details control set, over prism_inspector_core models
prism_inspector Prism's own simple shell: the right zone, group tabs, drawer, status bar, palette, settings,
                `F12`. A host like the Studio's, written against the same contract
```

The inspector's page registry becomes an adapter: a `Page` is a `PanelSpec` plus its group. Prism's existing tests
(`prism_inspector` has a large suite, all against the zone) keep running unchanged against the shell host; the
contract adds a **fake host** (a container and a message pump, no zone) so every panel has a test that runs without
any shell. That harness is also how the Studio tests a panel without a window.

Today's panels are **singletons**: `MaterialsPanel` is a `Resource`, the shell builds the one body, and `InspectorUi`
holds "the current page". The first release of the contract therefore declares every panel `multi: false` and only
moves where the container comes from; turning panel state into per-instance components (two Materials tabs for two
materials) is a later, separate change (P7).

### 2.6 What the Studio relies on in Prism's shell today (the migration inventory)

From `crates/prism_studio/src` at `dbad4dc` (each line is a real call site):

| # | Today | Where | Becomes |
|---|---|---|---|
| 1 | `InspectorPlugin` is added by the Studio, after `PrismPlugins.build().disable::<InspectorPlugin>()` | `lib.rs::app` | `PrismPanelsPlugin` (registry, services, models) + `StudioShellPlugin`; `InspectorPlugin` is not added |
| 2 | `ShellLayout.width`, `STATUS_H` position `StudioRoot` "left of the zone and above its status bar" | `lib.rs::layout_root` | the root is the window; the dock tree lays everything out |
| 3 | `ShellMetrics.zone_width` places the toasts; `ToastPlacement::InsideZone` | `toasts.rs`, `lib.rs` | the Studio's toast layer (bottom-left of the centre, §4.5); Prism's panels call `Notify` |
| 4 | `HostStatus` / `StatusItem` carry the play state (`studio.play`); the build status is in the project bar for lack of an item | `play_ui.rs::status`, `check/play.rs` | the Studio's status bar draws build, game, progress, selection, unsaved, problems itself |
| 5 | `register_group("studio")` and six `register_page`s (Assets, Hierarchy, Document, Build, Console, Live) | `pages.rs` | six Studio panels in docks; Live disappears (§5); Document becomes History |
| 6 | `register_host_history` / `HostHistory` (`DocHistory`): the shell's `⌘Z` and History tab take the active document's steps | `hosted_ui.rs` | the Studio's `⌘Z` routing and History panel; Prism panels call `UndoHost` |
| 7 | `InspectorUiCommand::Show(page)`, `InspectorUi.open`, `show_page` | `lib.rs`, `check.rs` | `dock.open(panel_id, arg)` |
| 8 | Materials, Nodes, VFX, Compute, Problems live **in the zone**; the graph workspace is "a root of its own left of the zone" (`panels/nodes/workspace.rs`) | `hosted.rs`, `hosted_ui.rs` | tabs in docks; the workspace becomes a panel that fills its rect |
| 9 | Prism's palette (`⌘K`), settings (`⌘,`: density, UI scale, theme, key map), `Ctrl+1..7` group keys, `PageStatus` badges | shell | the Studio's palette, settings window, panel-focus chords and tab badges |
| 10 | `ErrorLog` as the Problems page (S9 works around "push and clear only") | `data_model::sync_problems` | `ProblemSink`; the Studio's Problems list |
| 11 | the shell's `wake` (on-demand redraw) and `overlay` (Prism's game-viewport overlay and inset camera) | `prism_inspector::{wake,overlay}` | the Studio's own redraw policy (it has `prism_studio_core::wake`); `overlay` is Prism-shell only |
| 12 | kit widgets, theme tokens, `Icon` font | everywhere | unchanged, from `prism_ui` |

### 2.7 Migration path

Four stages. Each ends with a green scripted check and a usable Studio; none needs the next to be useful.

| Stage | What changes | Needs from Prism | Studio session |
|---|---|---|---|
| **0 (today)** | the Studio is a guest in the zone | | |
| **1 Studio docks around the zone** | the Studio owns the root, the dock tree, the left, centre and bottom docks, the top bar, the menus; **the shell's zone is one leaf of the tree** (the right dock) with Details and Prism's pages as today. Studio panels leave the zone | nothing | SH1 to SH3 (§15) |
| **2 Prism panels hosted** | Materials, Nodes, VFX, Compute, Textures, Buffers and Errors are tabs of Studio docks; the zone is gone; the Studio draws the status bar, toasts, palette and settings; `InspectorPlugin` is not added | P2 to P5 (§14) | SH4 |
| **3 Dock tree interactions** | drag a tab to redock, drop zones, presets as trees, save a layout | nothing | SH5 |
| **4 Prism as a pure guest** | multi-instance panels, floating windows, a second window | P7 | later |

Stage 1 has one technical risk, stated so it is checked first: the shell's zone is built as an absolutely positioned
row (`right: 0; top: 0; bottom: STATUS_H`). The Studio can reparent that row (`ShellEntities.row` is public) into the
right-dock leaf and override its `Node`; SH1's first task is to prove it. If the shell resists, the fallback is the
phase-1 compromise: the top bar spans what is left of the zone and the zone keeps the window's right edge until stage 2.
This replaces phase 1's "ask Prism for insets": the Studio does not ask Prism to make room, it removes the need.

### 2.8 Answers this changes

* **Open question 5 (top bar inset).** No Prism inset is asked for. In stage 1 the bar is as wide as the root allows
  (full width if the reparenting works, else left of the zone); from stage 2 it is full width by construction.
* **Open question 6 (dock tree).** Wanted, and **Studio-owned**: it is the Studio's `DockTree`, not Prism's U13. The
  persisted layout is a tree from SH1 (so nothing is rewritten later); drag-to-redock arrives in SH5. See §13.

---

## 3. The window: dock tree, defaults, hide and show

```
┌ top bar (full width, Studio): ≡ menus · project · branch ····· ▶ ⏸ ■ ↻ [chip] ····· ▯ ▭ ▯ · Layout ▾ · ⌘K ┐
│ 2 px play line (only while the game runs, §5)                                                            │
├ left dock ────────┬ centre ─────────────────────────────────────────────────┬ right dock ───────────────┤
│ Hierarchy         │ tab strip: ▣ Game ● | arena.scene.ron • | gallery | boss │ Details | Material • | History
│ ───────────────── │ ┌ Scene view / Game view / a document ───────────────┐ │                           │
│ Assets            │ └─────────────────────────────────────────────────────┘ │                           │
│                   │ bottom dock: Console | Build output | Problems | Profiler│                           │
├───────────────────┴──────────────────────────────────────────────────────────┴───────────────────────────┤
│ status: ⟳ Compiling bevy_pbr 312/540 ▓▓▓░░ ~50 s · game link · fps ····· selection · 1 unsaved ▾ · ✖ 0 ⚠ 3 · 🔔 ⚙ │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Pictures: [`01_idle.png`](img/layout/01_idle.png) is the default window. The widths below are for a 1600 × 1000 window.

### 3.1 The five regions

| Region | Default content | Default size | Notes |
|---|---|---|---|
| **Top bar** | menus, project, branch, Play group and state chip, dock toggles, Layout, `⌘K` pill | 42 px | no view modes (they are the viewport's, §9) |
| **Left dock** | Hierarchy over Assets, each its own tab group | 312 px; 41 / 59 split | min 220, max 560 |
| **Centre** | one Docs tab group: the pinned **Game** tab, then document tabs; Scene view is a scene document's content | fills | the bottom dock sits under the centre only |
| **Bottom dock** | Console, Build output, Problems, Profiler | 272 px | collapses to its 31 px tab bar |
| **Right dock** | Details, then hosted tabs (Material, Data), History | 372 px | min 300, max 720 |
| **Status bar** | build, game, progress, selection, unsaved, problems, bell, gear | 24 px | window-wide |

### 3.2 The dock tree

The layout is a tree, the same shape for the default and for anything a user makes.

```ron
// ~/.config/prism-studio/layout.ron
Layout(
    version: 2,
    preset: "Default",
    root: Split(axis: Horizontal, children: [
        (size: Px(312), node: Split(axis: Vertical, children: [
            (size: Frac(0.41), node: Tabs(active: 0, panels: ["studio.hierarchy"])),
            (size: Frac(0.59), node: Tabs(active: 0, panels: ["studio.assets"])),
        ])),
        (size: Fill, node: Split(axis: Vertical, children: [
            (size: Fill,   node: Tabs(kind: Docs, active: 1, panels: ["studio.game", "doc:levels/arena.scene.ron", "doc:levels/gallery.scene.ron"])),
            (size: Px(272), node: Tabs(active: 0, panels: ["studio.console", "studio.build", "studio.problems", "studio.profiler"])),
        ])),
        (size: Px(372), node: Tabs(active: 0, panels: ["studio.details", "prism.materials", "studio.history"])),
    ]),
    hidden: [],                    // ids of docks the user hid: "left", "bottom", "right"
    maximised: None,               // a panel id while Shift+Space is on
    state: { "studio.assets": (mode: List, folder: "assets/materials") },   // each panel's StateCodec blob
)
```

Two node kinds: **`Split { axis, children }`** (resizable by the kit's `SplitHandle`: 4 px, double click resets, arrow
keys resize) and **`Tabs { kind, active, panels }`**. A `Docs` group holds document tabs (a scene, a text file, a graph);
a tool group holds panels. The tree is what *Layout ▾*, the presets, drag-to-redock and the layout file all operate on.
Unknown panel ids (a panel a newer or older Studio had) are kept in the file and not drawn. Sizes are clamped to each
panel's `min`; a window smaller than the minimums collapses the bottom dock first, then the left.

### 3.3 Hide, show, maximise, focus

| | |
|---|---|
| Each dock | a visible flag; **a hidden dock takes 0 px, no rail**; showing it restores its size and tabs; the left dock's panels also fold to their header |
| Toggles | three icons in the top bar, *Window ▸ Left / Bottom / Right dock*, `⌘K` ("Toggle left dock"), keys `⌥⌘1`, `⌥⌘2`, `⌥⌘3` |
| Bottom dock | collapses to its tab bar (chevron, or a double click on the bar); a click on a tab reopens it; Play, a failed build and a breakpoint open it on the right tab (§10.6) |
| Maximise | `Shift+Space` over a panel makes it fill the whole window under the top bar; again or `Esc` restores. Works for any panel (a 4K Console, a full-window Assets) |
| Focus mode | `⌥⌘0` hides the three docks: the stage and the status bar only; again restores exactly |
| Cost | a hidden panel is not spawned; hiding is free, showing rebuilds the panel's body (the page-builder rule of S2) |

### 3.4 Presets

*Layout ▾* (and *Window ▸ Layout*): **Default** (UX1b: Hierarchy left, Scene/Game centre, Properties right and Assets across the whole bottom as the open tab of the bottom dock; [`ux1b_default_1728.png`](img/ux1b/ux1b_default_1728.png)), **Tall viewport** (bottom collapsed, left 260), **Assets left**
(the old default: Hierarchy and Assets split on the left, Console at the bottom),
**Debug** (bottom 420: Console, Debugger, REPL, Tests, Profiler), **Focus**, then *Save layout as…*
(SH5), **Reset layout**. A preset is a `DockTree`; applying one is one undoable step ("Layout: Assets left").
[`20_layout-menu.png`](img/layout/20_layout-menu.png).

### 3.5 Where things open (the placement rule)

When something opens, the host picks a group in this order: an existing instance (focus it); else the panel's `DockHint`
and the rule below; else the active Docs group.

| Opens | Goes to | Why |
|---|---|---|
| Scene, prefab, variant | the active Docs group (a tab; its content is the Scene view) | it *is* the viewport; S4, S5, S8 unchanged |
| Material (`.mat.ron`) | right dock, tab *Material* | Prism's Materials panel is a column; you tune it **looking at the scene** |
| Data asset (`.data.ron`) | right dock, tab *Data* | a tree of rows like Details |
| Texture / audio / model details | right dock, Details (asset Details, §7.10) | import settings are a form |
| Shader graph, VFX, compute graph | the Docs group **beside** the one holding the Scene view: if the centre is one group it **splits right**; if it already has two groups it goes into the one without the Scene view | a canvas needs width and you want the effect on the scene |
| Script, text, RON in Text view | the active Docs group, replacing what you see (the scene tab stays one click away) | no scene to show; editing code wants width |
| Game view | the pinned `Game` tab of the first Docs group | one per project |

"Beside the viewport" is a **rule over the dock tree**, not a mode: the user can drag the graph anywhere afterwards and
the layout remembers. Phase 1's "pin viewport" toggle is this rule plus a split. [`15_graph-split.png`](img/layout/15_graph-split.png).

Constraint inherited from S5: **one Scene view renders at a time** (one edit camera, one image; the shown scene is the one
in the world). Two scene tabs visible in two groups: the focused one renders, the other shows *Click to activate*.
Multi-viewport (quad view) is a later bead (`aea`).

### 3.6 Persistence

| File | What | Where |
|---|---|---|
| `layout.ron` | the dock tree, the preset name, hidden docks, each panel's state blob, window size and position | per user, next to `recents.ron` (`PRISM_STUDIO_CONFIG_DIR`) |
| `.prism/session.ron` | what is open in this project: document tabs and order, the active one, each scene's camera and selection (bead `9td`), expanded Hierarchy nodes, the Assets folder and filters, the last Details sub-tab | per project |
| `.prism/layout.ron` | optional: a layout the team shares; wins over the user's | per project, later |

Writes are debounced (500 ms after the last change), atomic, and only when a field differs. Reading is forgiving: unknown
fields ignored, sizes clamped, a corrupt file moved to `layout.ron.bad` and the default used (with a toast saying so).
The right dock's width is no longer the shell's `ui.ron`: after stage 2 it is a node of the tree like every other.

### 3.7 Gap vs today (window)

| Capability | Today | Designed |
|---|---|---|
| Layout | **SH1 built**: dock tree (`prism_studio::dock`), left (Hierarchy over Assets), centre (project bar, tabs, viewport) over the bottom dock (Console, Build output, Problems and Profiler stubs), the shell's zone as the right dock (Details, Document, Prism's pages; the Live page left in PM1); thin top bar with the dock toggles and *Layout ▾* → **SH2: the full-width 42 px top bar** (project chip, branch, centred Play group, state chip, toggles, Layout, `⌘K` pill; the project bar left the centre) and the native macOS menu bar | in-window menus for Windows and Linux, Prism panels in docks (SH4); **SH3 built**: the Game tab (card), the viewport toolbar overlay with `Camera ▾` / `Lit ▾` / `Overlays ▾` |
| Resize, hide, maximise | **SH1 built**: every splitter, hide/show (`⌥⌘1/2/3`), focus mode (`⌥⌘0`), bottom collapse, `Shift+Space` maximise, tab reorder by drag | redock by drag (SH5) |
| Persistence | **SH1 built**: `layout.ron` (tree, preset, hidden, sizes; bad file → `.bad`) and `.prism/session.ron` (open documents, active, folded rows); camera per scene still not saved (`9td`) | per-project layout, window size |
| Presets | **SH1 built** (UX1b: the default is Assets at the bottom): Default, Assets left, Tall viewport, Debug, Focus, Reset | *Save layout as…* (SH5) |

**SH1 Deviations.** (1) The right dock is the shell's zone, **reparented and working** (`ShellEntities.row` into the right slot, `Node` overridden, `GlobalZIndex` removed; the fallback was not needed). Its tree leaf is the single panel `studio.zone`, not Details/Material/History tabs; Details, Document and Live are pages inside it. The zone's own splitter stays the right dock's splitter; its Maximize is disabled; width min is the shell's 360 (spec 300). (2) Problems and Profiler are stub panels (empty states) until SH4/SH2. (3) Hidden docks are `Display::None`, not unspawned. (4) The top bar is a thin Studio bar (toggles, Layout menu); the project bar stays in the centre until SH2. (5) `Shift+Space` maximises the last-pressed panel; window size/position and Live-tab removal are not in SH1. (6) Page keys `Ctrl+Shift+A/H/B/C/E/F` are focus keys; the Studio's own `Show(page)` effects become `dock.show` (no focus move); a raw shell `Show(<Studio panel>)` message is not intercepted. (8) ⌘Z: the shell takes it while the zone shows a Prism page or Details/Document; with Assets focused the project stack is asked too. (7) Toasts still use Prism's placement.

**SH2 Deviations.** (1) **Menus are the native macOS bar** (`muda`, `prism_studio::menu`; one tree of commands, `menu::tree`); no in-window `File Edit…` row, no `≡` fold below 1100 px, no `Alt+letter`: Windows and Linux have no menus until a bar draws the same tree. Only chords the Studio's key map already owns and `⌥⌘0-3` are accelerators of the bar (AppKit gives a matched key to the menu, never to the window), so `⌘C/⌘V/⌘A`, `⌫`, `F`, `H` stay with the panels and Edit shows Undo, Redo, Duplicate, Delete, Deselect without keys. Scene, Assets and Edit carry only the commands that exist (Create presets, Frame, new Scene/Material/Folder); Revert File, History…, Select Children/Parent, prefab entries, Clean…, Run Tests, Help, the Keyboard Shortcuts sheet and *Undo <step>* titles are not built. The tree is not generated from `StudioCommand` metadata (no `enabled(world)` reason strings, no context): the table is `menu::tree` + `menu::enabled`, and the palette keeps Prism's registry. (2) **Play saves first, always** (user decision): `Save all` before Play and Restart, no *Save before Play* setting (Ask / Never) and no `1 unsaved · not in the game` chip. (3) **Pause / Step are real**, for `StudioLink` games only: `prism.play.control { action: pause | resume | step }` (new method in `prism_studio_link`, capability `play.control`, virtual time pause; Step unpauses for exactly one frame). Paused is a flag of `Play`, not a `PlayState`; no time scale, no hang detection, no Console line per pause beyond one note. (4) **Build total** from `cargo build --unit-graph -Z unstable-options` with `RUSTC_BOOTSTRAP=1` as a quick side query (thread, never the build), else the previous total for the same key kept in `.prism/build_totals.json` (key = command, profile, package, bin, features, `Cargo.lock` hash); `done = compiler-artifact + build-script-executed`; time left only with a previous build (`expected × (1 − fraction)`). (5) **Build output** is a list of Cargo's lines and diagnostics in order (`BuildState::log`), ANSI to styled spans (`prism_studio_core::ansi`), a block per diagnostic (fold chevron, `file:line:col` link only for files of the project, first error selected on failure), filter All / Warnings / Errors, Cancel, `F8` / `⇧F8`. Not built: virtual list (older `Compiling` lines collapse into `… N earlier crates`, the list is rebuilt at most every 150 ms), scroll-to-selection, *Clear*, *Copy all*, *Wrap*, `⌘↑/⌘↓`, **return to the previous tab when the game links**, "unless you clicked another tab". (6) **Status bar**: two Prism `HostStatus` items, `studio.build` (`Compiling bevy_pbr 312/540 · 58% · ~50 s left`, `Build ok · 3.2 s`, `Build failed · 2 errors`, `Build cancelled`, a click opens Build output) and `studio.play` (the chip's text); **no 150 px bar** (the item has no progress part: Prism ask below) and none of the Selection, Unsaved menu, Problems, Bell cells. (7) **Chip**: `Ready`, `Building n/N`, `Build failed · n errors`, `Build cancelled`, `Starting…`, `Running · 142 fps`, `Running · no link`, `Paused · frame 4,812`, `Stopping…`, `Stopped`, `Crashed · …`; no clock time on `Stopped`, no `Restart needed`, no 3 s reload flash; the bar's tint and its 2 px line follow the state (green, amber, red); an animated spinner is a static glyph. (8) *Play last good build* sits behind a `▾` that appears when the build failed and a good one exists (`.prism/last_good_build.json`; the executable the last successful Play build made, with its age); also in Build and the palette. (9) The branch chip reads `.git/HEAD` (no dirty count); the project chip menu lists recents, Open…, New…, Close. (10) A failed build tells itself once (error toast with *Show*, Build output opens, first error selected); a build over 1.5 s opens Build output. **Prism asks:** `StatusItem` with a progress fraction (a thin bar part) and a minimum width, so the build item can draw §4.4's 150 px bar; the Studio keeps the text meanwhile.

**SH3 Deviations.** (1) **Toolbar**: one overlay at the top left of the stage (tools, World/Local, Snap with its steps, `Camera ▾`, `Lit ▾`, `Overlays ▾`, Frame); the old bar above the view and the top-right view bar are gone. The three menus are Prism menus on ghost buttons (`VpMenu`, a leading chevron instead of the `▾` glyph). `Camera ▾` has Perspective / Orthographic, four FOV presets (35, 50, 70, 90) and four fly speeds (2, 6, 12, 24 m/s), not a free FOV / near / far / speed field; no *Align view to selection*, *Look through*, bookmarks, `⌘5`. `Lit ▾` is Lit / Unlit / Wire (no debug views, bead `aea`). `Overlays ▾` has Grid and Stats only (no axes, icons, outline switch, bounds, colliders); Stats puts the entity count in the bottom-left chip, no fps or draw calls. FOV and speed are view-wide settings (not per scene tab, not saved). Bottom-left chip: `Edit World · Lit`; the primary's position while moving is not built. (2) **New entities spawn at the camera focus** (user decision): a root entity made by Create gets a `Transform` at the edit camera's focus (rounded to 1 cm, none when it is within 1 cm of the origin); a child keeps the parent-local origin; the Studio mirrors the focus each frame without marking itself changed. (3) **Game tab** is pinned at the left of the tab strip (`▣` is a play glyph), never closable, with a green dot while a game process runs; one state flag (`view.game`), not a document: opening or activating a document leaves it. Its view is the **card** only (title and line per `PlayState`, Play / Stop / Restart, fps when linked); no *Focus window* button (nothing focuses the game's window), no toolbar (resolution, scale, Stats, Mute, Pause/Step), no *Focus the Game tab when the game links* or *Maximise on Play*. (4) **Input capture** is a state, not a forwarding: while a game runs, a click on the Game view sets `game_capture` (accent frame, chip *Input captured · Esc releases*) and `Esc` clears it; nothing reaches the game until S13, there is no *Select* mode, and the flag clears when the process ends. (5) **Stage banner**: while a game process runs the Scene view says *Edit scene · the game runs separately* (bottom centre, not centred exactly); no *Source ▾*. The parse-error banner is the document banner of S4. (6) **Not built** of the SH3 entry: the scene tab actions (right-click menu, middle-click close), **Scene Details** with nothing selected, *canvas opens beside the Scene view* (split of the centre; SH5's docking is its base), the Split / Maximise / `+` at the strip's end. **Prism asks:** none.

**Post-PM1 additions** (from the hand test). (a) **Assets dock layout**: the details of the selection are now a 300 px column to the right of the grid (hidden while nothing is selected), so the tree and the grid fill the dock's height; the two-line hint became the tooltip of the breadcrumb. (b) **Main scene**: *not a new key*: `project.startup_scene` (already in the manifest, read by `prism check`) is the main scene; `prism new` and the Studio's New project write `scenes/levels/main.scene.ron` and name it (`NewProject::with_main_scene`; the library default stays empty so core tests keep an empty project). **Opening**: the last session's tabs (`.prism/session.ron`) win; with none, the main scene opens. *Set as main scene*: Scene menu (the open scene) and the scene asset's context menu; it writes one line of `Prism.toml` at once, **not undoable**, and refuses a file that is not a scene. Assets marks it with a star and `main scene` in the row's sub line. `prism check` already failed on a missing one and now also on a file that is not a scene. Not built: *Clear main scene*, a Game-tab "play the main scene" separate from the open scene, the badge in the tree. **Volley (not touched)**: set `project.startup_scene` in its `Prism.toml` (follow-up).

**PM1 Deviations.** (1) **Protocol**: `prism.world.watch { cursor, limit }` and `prism.world.entity.watch { id, components, known }` are **poll-with-diff RPCs, not SSE topics** (`prism_slp::watch`: `WorldMirror` on the game, `apply_world` / `apply_entity` on the Studio; unit-tested without Bevy). The game remembers the rows it answered last: the cursor of that answer gets `spawn` / `update` / `despawn`, any other cursor the full list. Entity answers list every component (name, path, hash) and carry a value only for an open section whose hash moved. Capability `world.watch`; a game without it (an older `StudioLink`) is polled with `prism.world.snapshot` / `prism.world.entity` as in S7. World: every 100 ms while the Hierarchy is on screen and bound; entity: 10 Hz (`Play::set_rate_hz`, 2 / 5 / 10 / 30; **no settings entry yet**), both asked **half as often while the game's mean frame time is over 33 ms**; the game side does not measure its own 0.2 ms budget. `prism.world.snapshot` stays for older Studios. (2) **Origin**: each row carries `origin { scene, id }` (the `SceneEntityId` and the nearest ancestor's `SpawnedScene.rel`); the link finds the two components **by short type name through the type registry**, so `prism_scene`'s `SceneEntityId` and `SpawnedScene` now derive `Reflect` and `spawn_scene` registers them. **A game built against another Prism checkout whose scene spawn does not reflect them shows every entity as `runtime`** (Volley: ask below). (3) **Binding**: `Studio::bound()` = a game is linked and `Source` is the running world; `play_ui::sync_bound` runs first each frame (mode change, what to ask the game for, the running tree, Details' revision). Hierarchy: while bound the tree is the running world in the same virtual list (a cell shows `LiveEntry`); header = green pill `● Running world · <game>`, entity count, `Source ▾` (*Running world* / *Scene document · name*); the document source shows the amber pill *Editing the scene while the game runs*. Runtime rows say `runtime` and carry a bolt icon. Not built: the row flash and the despawn fade, search and filter, multi-select, *Frame*, *Select in scene*, *Copy path*, hide, children-on-expand for very large worlds (the snapshot is capped at 3,000); no `Source ▾` on the Scene view. Create, Delete, Duplicate, Rename, Reparent, Instantiate and Add / Remove component are **refused with a toast** while bound (the toolbar buttons stay visible and say why when pressed); the menu keys and rename do nothing. (4) **Selection** is one: clicking a running row selects it in Play and, through its `origin.id`, the same entity in the scene document (the Edit World outlines it); a runtime entity clears the document selection; the other way (a click in the viewport) selects the running counterpart; on Play the scene's primary maps over once the first rows arrive; on Stop the running selection is dropped and the document selection is what is left (so a `Runtime` entity maps back to nothing). (5) **Details**: the running entity is drawn by the document's own sections and controls (`details_ui::live_view`; the game's JSON becomes a document `Value` through the component's schema, or by its shape when the Studio lacks the type: `live_value`); the pink `LIVE` pill and the origin line (`scene entity ship · arena.scene.ron` or `runtime`) replace the id. Editable live: numbers, switches, strings, vectors, rotations (written as the field's reflected JSON through BRP `world.mutate_components`); **variants, options, colours, asset paths and raw text show their value and answer *Not editable live yet*** (a toast; the control is drawn again with the game's value). A control being used (a drag, a focused field) is **not rebuilt**; the values are drawn again when it is let go. The name is read-only; no *Add component* and no remove in play; no source tags, so no pink *edited live* dot or per-field ↺ (the change-set strip has one ↺ per edit); closed sections keep their last values. (6) **Change set** (volatile): `Play::live_changes()` holds `(entity, name, origin, component, field, start, current)` per first-edited field; the strip under the sections reads `Change set · n live edits` with **Keep all** / **Discard** and a row per edit; the status item says `● PLAY · Running · 60 fps · 2 live edits`. **Keep** replays each keepable edit as the document's own `SetField` (the scene must be open and the component must be in its file; *not one undo group*, one step per edit); the others are lost and the toast says how many. *Discard* writes every start value back. **Stop and Restart with live edits open the sheet** (*Keep n live edits?*: one line per edit, `Keep` / `Discard all` / `Cancel`; edits that cannot be kept are dimmed); `Discard all` toasts *n live edits discarded*, as the interim rule says; no per-edit checkboxes, no *Remember my choice*, no Review. After a crash the change set stays in `Play` but the toast offering *Keep* is not built. (7) **Signs of play mode**: the top bar's tint and line (SH2), the Hierarchy's green pill, Details' pink `LIVE`, the status item's `● PLAY`, the Game tab's dot (SH3); the *Play mode tint* setting is not built. (8) **Removed**: the Live page, `Ctrl+Shift+L`, `StudioCommand::ShowLive`, `PRegion::Live`, `PlayView::live`; the Studio's page registry is Details and Document. **Prism asks:** none; for Volley (not touched): rebuild against a `prism_studio_link` with `world.watch`, and a `prism_scene` whose spawn reflects `SceneEntityId` / `SpawnedScene` (else rows are `runtime`). **Follow-ups:** Scene-view `Source ▾`; the 400 ms flash and the *changed meanwhile* dot; the per-field *edited live* tag and per-field Keep; live variant, option and colour edits; a one-undo-group Keep; the change set after a crash; search / filter / Frame / hide in the running world; the game-side sampling budget; a settings entry for the rate.

**S13 Deviations.** (1) **Frame stream, not IOSurface** (the S0(d) verdict): the Studio creates a POSIX shared-memory ring (`prism_slp::frames`: 3 slots, a seqlock per slot, BGRA on macOS, RGBA elsewhere), the game opens it by name and the Studio unlinks the name after the subscribe. Unix only: on Windows the Game tab stays the card. The GPU half is bead `prism-studio-nq1.28`. (2) **Protocol**: `prism.frame.subscribe { name?, width, height, scale?, fps?, hide? }` (the reply carries `visible`), `prism.frame.unsubscribe`, `prism.input { seq, events[] }`; hello capabilities `frame.stream` and `input`. The game side lives in `prism_studio_link` (`embed.rs`): a `Screenshot::primary_window()` per frame (at most 3 in flight, at `fps`), swizzled and nearest-scaled into the ring; the window's scale factor is overridden so its logical size is the preset; `hide` sets it invisible, `AutoNoVsync` while hidden, and an App Nap guard on macOS. `PRISM_EMBED=1` hides the window from the first frame. **Volley was not changed**: it needs a rebuild with the `studio` feature against this link only. (3) **Input** becomes Bevy messages (`KeyboardInput`, `MouseButtonInput`, `CursorMoved`, `MouseMotion`, `MouseWheel`, `CursorLeft`) applied in `First`; key and button names are parsed through reflection; Esc releases: the Studio sends `ReleaseAll` + `Leave`, so no key stays held. Gamepad, touch and IME are not forwarded; a cursor-grab request of the game is not honoured. (4) **Toolbar** (top left of the picture): `Fit` and five presets (1280×720, 1920×1080, 2560×1440, 1024×768, 800×600), *Pop out*, the stats text (fps, picture delay), the input chip. Fit follows the view's size after 250 ms and scales with contain. **Not built**: *Select* mode, Pause / Step / time scale / Mute (no `prism.play.control`), a `1×` / fit scale control, *Free aspect*, the last frame dimmed on Stop (the card comes back), Stats beyond fps and delay, *Maximise on Play*. (5) **Pop out**: the game's window is shown again and the tab is the card with *Bring back*; the stream is off meanwhile. A failed or refused subscribe leaves the window hidden until Pop out (the card says *Failed* with the reason). (6) **Measured** (Volley, debug build, a heavily loaded Mac, screen locked): the Studio check reads about 50 pictures/s at 1496×1048 (Fit), a mean 35 ms from the game's request to the Studio, and an input latency of median 40 ms / p95 60 ms (a key to the picture that shows it, 16 batches); `embed_probe` at 1280×720: about 60 fps and 8 ms delay with a visible window, about 44 fps and 17 to 21 ms hidden. In the **full** check the Studio itself draws only 10 to 15 frames a second (debug build, every earlier scenario's panels alive, a busy machine), so it reads 13 pictures/s of the 61 the game makes, with 26.6 ms delay and an input latency of median 90 ms / p95 117 ms; the check asserts the game's rate (read plus missed) and a floor on the read rate. The hidden window runs slower than the visible one (no fix found: pacing systems made it worse). (7) **Not verified by a machine**: the pixels. While the screen is locked a window capture is black, so the check measures size, rate, latency and input (through BRP `ButtonInput`), not the picture's content; run `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=embed` on an unlocked screen and look at the Game tab by hand. **Prism asks:** none. **Follow-ups:** the IOSurface path (`nq1.28`), Select mode and `play.control`, the hidden-window frame rate, gamepad and cursor grab, the last frame dimmed on Stop, a Windows ring (named file mapping).

**I3b Deviations.** (1) **The embedded game has no OS window** (supersedes S13 (2), (5), (6) and (7) where they differ). `StudioLink` replaces winit's runner with a plain paced loop when `PRISM_EMBED=1`, so winit never creates a window and macOS registers the process as `BackgroundOnly` (no Dock icon, nothing to close or to lose off-screen); the game is still its own process, so a crash cannot take the Studio down. The `PrimaryWindow` entity stays as a **virtual window** without a raw handle: the stream's subscribe sets its physical size and scale factor (`set_physical_resolution`, `set_scale_factor_override`), `WindowCreated`/`WindowResized`/`WindowScaleFactorChanged` are written for it (camera projection and UI layout only recompute on those), and the cursor position the Studio forwards lands in `Window::physical_cursor_position`, so picking and UI hover work. The cameras keep their `Window` target; in the render world an `ExtractedWindow` is made for it whose swap chain texture is an offscreen `Bgra8UnormSrgb` image recreated at the tab's size. (2) **Readback on the render thread**: Bevy's `Readback` added two frames (about 30 ms); instead a system in `RenderSystems::Cleanup` copies the texture into a pooled buffer, `map_async`s it, a small thread waits on that submission and writes the ring row by row (padded rows, no second copy). Rows stay BGRA. Unsubscribe only stops the stream; a subscribe is refused (`-32011`) if the game was not started embedded. (3) **No Pop out**: the toolbar button, `GameCmd::PopOut`, the card button and `view.game_popout` are gone. (4) **Measured** (Volley debug build, `embed_probe` 1280×720, 8 s, Apple M4 Pro, other processes running; before = the S13 hidden window): 47.5 to 45 pictures/s before, 44 after (the game renders about 47/s; the rest are skipped when the ring is busy); picture delay **15.6 ms mean (p95 25) before, 4.1 to 4.5 ms (p95 5 to 6) after**; input latency median 28.7 / p95 44 ms before, 17 to 20 / 43 ms after; first picture 450 ms before, 370 ms after (warm; a cold start is 3 to 4 s); a resize reaches the game and comes back as a picture of the new size in 14 to 43 ms before and after (the same). (5) **Verified by a machine, pixels included**: `embed` asserts that the game process has no window in `CGWindowListCopyWindowInfo`, that `lsappinfo` says `BackgroundOnly`, that the Game tab shows lit frames, that 800×600 and 1280×720 reach the game's `Window` (read over BRP), that the Fit picture has the tab's size and aspect, that the pointer reaches `Window::physical_cursor_position` (at scale 2) and that no process is left after Stop. Killing the Studio (or the probe) with `kill -9` leaves no game: it watches `PRISM_PARENT`. A locked screen no longer blackens the pictures (they are the game's own render, not a window capture); the Studio's own window pictures still do. (6) **The I3 reload leftover**: the hot reload of `ship.gobo` showed no reload row because the check edits a *copy* of Volley's content in a temp directory while Volley's `GoboScriptsPlugin::new(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts")).watch()` watches the scripts directory of the checkout it was *built* in (a compile-time absolute path), so the game never sees the save. It is a test-fixture limit, not a Studio fault: the reload rows come from the game's `reloaded:` log lines (`play.rs::script_reload_log`) and the step now says why when none appears. A Volley that resolves its scripts relative to the project (or the project path passed by the link) would close it. (7) **The editor showed the previous character** (hand test): the typed edit is applied by Bevy in `PostUpdate`, after the layout, while the glyph layer (the field's own text is transparent) is drawn from the document in `Update`, so in a window that waits for input the frame that handled a key drew the state *before* it and no further frame came. `apply_text_edits` now also runs in `Update` just before the layers (the one in `PostUpdate` finds nothing to do), `script_ui::notes_to_doc` hands the field's text to the document in the same frame, and the check asserts after each of 100 keys that field, document and glyphs agree (they did not before). (8) **Script analysis off the main thread**: see `docs/studio.md`, *Script analysis is off the main thread*. With the analysis made 500 ms slow and running after every key, 120 keystroke frames take p50 4.5 / p95 4.9 / max 5.0 ms (the budget is 30), the analysis is busy in 119 of them, the answer made for text typed over since is dropped (a stale answer), and the answer for the final text is applied when it arrives. The main schedule is what the check times; the frame is presented right after it. (9) **The Debugger body did not scroll**: its sections replaced the scroll area's `Node` with a plain column; they now only add the padding to it. A bar that wraps in a narrow panel (413 px of a 482 px panel) took the body's whole height, so it is capped at 40 % and scrolls; the check puts 60 breakpoints in, asserts the body is taller than the panel and scrolls it with the wheel. **Prism asks:** none. **Follow-ups:** a Windows ring and offscreen path (untested), a Volley scripts path relative to the project, gamepad and cursor grab in the virtual window, a wake-up from the analysis thread instead of a redraw request while a query is pending, hover and completion in the editor (the channel is ready), a real present-time measurement of a keystroke on a window (the check times the main schedule).

**D1 Deviations.** (1) **Enabled** is the `Disabled` component in the file (`"Disabled": ()`), verified against Bevy 0.20: the spawner puts `bevy::ecs::entity_disabling::Disabled` on the entity **and every descendant** (Bevy does not inherit it), so a disabled entity is not rendered, not picked and not outlined in the Edit World; the Disabled component is hidden from the section list and the Add picker. The row's name and icon dim (descendants do not). One undo step, *Disable Lamp*; inside an instance it is an override (or a tombstone to enable). Not built: the tri-state for a mixed selection. (2) **Undo groups nest**: a `Document::group` inside a group joins it (one step), and `Document::gesture_scope` gives every edit of a batch one gesture key, so a drag over three entities is one step; a batch ends its gesture on its last edit. (3) **Multi-edit**: selection of entities of one scene; Details shows the components every one has, in the primary's order; a field is *mixed* when any other entity's value (or default) differs from the primary's: the control gets an em-dash overlay that lets the pointer through (so it still scrubs and types) and the row tooltip lists the values (`1200 · 1500 · 1234`); **typing** sets all, **scrubbing** applies the same change to each (an entity that equalled the primary just takes the new value; a vector's untouched axes keep each entity's own). The overlay goes when Details is rebuilt (a typed edit rebuilds it, a drag does not). Not built: the name field *Mixed*, a tri-state Enabled, the *on 2 of 3* badge with *Add to all*, the ring source dot, `Esc` mid-scrub. Instance fields edit as overrides on each, without the seals check. (4) **Component menu** `⋮` (a Prism menu, not a context menu: no right-click on the header): Reset (writes the type's whole default: not the sparse `()` of the spec), Revert to prefab, Copy component, Paste component values (refused with a toast when the clipboard holds another type), Remove component (all selected). **Not built**: Apply in the menu (the section's ⤓ stays), Move up / down / to top and drag reorder, Collapse / Expand all, Open docs, Edit script, Paste as new component on the section (it is the entity menu's *Paste component*), the required-component guard. The ✕ stays. (5) **Clipboard**: the system clipboard through Bevy's `Clipboard` with a process mirror (`ClipMirror`); text is `prism:component <Type>` and the value as RON. The scripted check keeps off the system clipboard. Not built: `prism:value`, `prism:scene-fragment`, Copy entity, Paste in the Hierarchy. (6) **Entity menu** has Duplicate, Delete, Paste component and Copy id only. (7) **Add picker** is still the kit's searchable menu, not a popover with a category column and a description pane: each row is the type with the first line of its doc (so the search finds both), the category in the shortcut column; the entity's own components are listed dimmed; recents (six, newest first) are kept for the session only, not in `session.ron`; no favourites, no *requires* handling, no `⌘⏎` keep-open. The category is a table over the module path (the spec's `@Category` attribute is not read). **Game types** are what the open scene keeps as written (a registered-nowhere type) and what a dump in `.prism/schema/*.json` lists (BRP `registry.schema`: components of a crate that is not `bevy_*` or `prism_*`); **nothing runs the game with `PRISM_DUMP_SCHEMA` yet**, so the dump has to be put there by hand (beads `.67`, `.71`). A game type is added as `()`, kept as written. Choosing adds to every selected entity that lacks it, one step. (8) **Asset field**: a text field with `⌕` (a searchable menu of the project's assets whose kind fits the handle's type, from the library; `None` first), `×`, and a drop target: a drag from Assets (one asset whose kind fits) lights it and writes the path; a pick or drop is one undo step. The kind table: `Image` → Texture, `Mesh` / `Scene` → Model, `AudioSource` → Audio, materials → Material, `Shader` → Shader. The registry rarely has a `Handle<T>` field, so a **string that ends in an asset extension** (`.png`, `.glb`, `.ogg`, `.mat.ron`, `.wesl`, `.scene.ron`, `.data.ron`) is drawn as an asset field too (that is how a game's own `icon: "textures/ship.png"` gets one). Not built: the thumbnail, the file name instead of the path, reveal on click and open on `⌘`-click, entity references, lists, maps, the colour popover, a drag from a Hierarchy or the viewport. Clearing an inferred field makes it a plain text field again. (9) **Asset Details**: `Browser::focus` says Assets made the last selection (an entity selection, a deselect or a scene switch clears it); Details then draws the Assets strip's body (the strip stays in the Assets panel) plus a *Details* section by kind. Not built: the big preview, the zoom and checker, the waveform, the turntable, material variants, *Make variant*, *Add to scene*, a several-assets summary, a kind chip, the GUID, *Find references*. (10) **Not built from the D1 entry**: the colour popover (needs P1's popover), lists and maps, entity references, drag reorder of sections, the History tab, Scene Details with nothing selected, source tags for multi-selection. **Checks:** `PRISM_STUDIO_CHECK_ONLY=details` runs the 67 of `check/d1.rs` alone; the full check is **604 checks, 0 failed**; the gate (fmt, clippy, tests) passes (4 m 30 s cold, 1 m 22 s warm). **Prism asks:** the kit's number field has no *mixed* state (the dash is an overlay in the Studio) and no popover (still P1). **Follow-ups:** the items of (3), (4), (7), (8), (10); a `PRISM_DUMP_SCHEMA` run after a build that fills `.prism/schema/`; recents in `session.ron`; thumbnails in the asset field.

**H1 Deviations.** (1) **Create menu**: *Empty*, *3D Object ▸* (Cube, Sphere, Capsule, Cylinder, Plane, Cone, Torus, Gem, Quad: `PrimitiveMesh` shapes; Cone and Torus are new shapes of the scene spawner), *Light ▸* (Directional, Point, Spot, Ambient), *Camera ▸* (3D, 2D) and *Prefab instance… ▸* (every `Scene` asset of the project but the one shown, read from the library **scan**, so a file just written is there). Header menu: a new root entity or instance is placed at the camera's focus (not when the focus is within a centimetre of the origin); a row's *Create child ▸* has the groups but **not** the prefab list (a row is filled on every scroll and the list would be a scan each time). Not built: *Effects ▸*, recents, thumbnails, a searchable prefab list. (2) **Inline rename**: a text field replaces the name in the row (`EditableText`, one line); `⏎` accepts, `Esc` cancels, **losing the focus accepts** (the spec said nothing); text equal to the name writes nothing. `F2`, double click, the menu, *Create* and *Duplicate* (one copy) start it; Details no longer takes the focus. The field belongs to a pooled cell: scrolling it out of view leaves the focus on a hidden cell until the next fill. Renaming inside an instance is refused by the command (toast), not in the field. (3) **Filter tokens** (§6.7): `is:instance|hidden|locked|disabled`, `has:Type` (a substring of the component type), `problem:`, `override:`, with free words as before; a half-typed token is ignored. Not built: the funnel popover, the type picker, `/` and `⌘F` to focus. (4) **Instance row menu**: Open prefab, **Select prefab asset** (Assets reveals it), **Make unique** (when the entity has a material component), **Unpack prefab**, Apply, Revert. **Unpack** (`prism_studio_core::scene::unpack`) writes the *resolved flat* entities in the instance's place with their dotted ids (`ped.crystal`), overrides baked, `of:` removed, **nested instances unpacked too** (the flat scene has no nested instance: *Unpack completely* is the only form), a clash gets a number; one undo step, no confirm sheet. (5) **Typed drag and drop** (`prism_studio::drag`): `DragPayload` is `Entities` or `Assets(path, kind)`; the panels keep their raw drag (`scene.drag`, `browser.drag`) and `Studio::payload()` types it by the library's kind; `plan(payload, target)` is a pure function with a unit test. Targets: a **row** (child), the **empty area** (root), the **Scene view** (ground-plane point under the cursor, `y = 0`, the focus when the ray misses; rounded to 0.01), a Details **asset field**. Rules: *Scene* → an instance (a loop is refused by the instantiate check), *Model* → an entity with `SceneRoot("<path>#Scene0")`, *Texture* → a `Sprite` entity (root, viewport) or the row's `Sprite.image`, *Material* → `DynamicMaterial3d("<path>")` on the row's mesh entities (the whole selection when the row is selected; add and set are two commands, so two undo steps when both apply), anything else → a toast *Cannot drop here* with the reason. Entities reparent (rows, root); the Scene view and fields refuse them; while the game runs (`bound`) every drop is refused with the PM1 reason. A row lights only when it would accept. **Not built**: a drop *between* rows (`Place::Before` exists), the `⌥` variants, the drop ghost in the viewport, the script payload, a material dropped on a mesh in the viewport (needs a pick), entity-reference fields, Finder files, Hierarchy → Assets (Prefab from selection, bead `.91`), a count on the drag ghost. The **Model** drop writes the component but was **not run against a real glTF** (the check reads the file, not the picture). (6) **Assets strip removed**: the Assets panel is the tree, the grid and its header; Details draws the selected asset (D1). The scripted asset steps show the Details page first. (7) **Runtime marking** is PM1's (bolt icon and `runtime` text in the row, structure refused while bound); the new commands (`CreateFrom`, `Unpack`) count as structure. Not built from the H1 entry: copy, cut, paste, group and ungroup (the fragment clipboard and the `group` operation), paint across the eye and lock columns, `⌥`-isolate, marquee, camera bookmarks, *Prefab from selection*, the scene row's breadcrumb. **Checks:** `PRISM_STUDIO_CHECK_ONLY=hierarchy` runs the 67 of `check/h1.rs` alone; the full check and the gate: see below. **Prism asks:** none. **Follow-ups:** the items above, beginning with copy/paste/group, between-row drops and the funnel popover.

**S11 Deviations.** (1) **Gobo as a dependency**: `prism_studio_core::script::ScriptHost` wraps `gobo-lsp`'s in-process `Workspace` (path deps on `gobo-syntax`, `gobo-core`, `gobo-lsp`; the Gobo repo is untouched). It is `!Send`, so `scripts::ScriptRuntime` is a non-send resource; the Studio's open `.gobo` documents are fed by revision, other files are polled by fingerprint every 500 ms. (2) **Script editor** (`script_ui`): a `.gobo` opens in the centre tab in the new `ViewMode::Script` (toolbar *Script / Text*), replacing the viewport (§11.2). It is the shell's multi-line text field with **transparent glyphs** and, on top of it, a pointer-transparent read-only `Text` with one coloured `TextSpan` per token, a gutter (numbers and a mark per diagnostic line), an underline per diagnostic and a status line with a row per diagnostic (click = `ScriptGoto`: caret, focus and scroll). The field is never rebuilt (focus and caret stay); the layers are rebuilt only when the analysis matches the document revision. The check compares every glyph's position in the two layers (within 1 physical pixel). **Not built**: completion, hover tooltips (core `hover` exists), rename, a code action, multi-cursor, bracket matching, folding, a minimap, find/replace. Underline width assumes a 0.6 em advance. Highlight is off above `HIGHLIGHT_LIMIT` bytes. `F12` and *Edit script* go to a definition. (3) **Problems** shows script **errors** only, owner `script <file>`, with file, line and column; warnings stay in the editor. (4) **The type table is Details and Add Component**: a behaviour appears under *Scripts* in the Add picker with its doc (`Requires X (missing: Y)` when it needs a component the entity lacks) and Details draws its `export` fields (`@range` as the field's range, enums as dropdowns, `@hidden` hidden). The scene stores them as a component keyed by the stable name (`"ship::Ship": (speed: 12.0)`), **sparse**: Add writes an empty struct and only edited fields are written; *Reset* writes the default. The section menu has *Edit script*. **Colour, Quat, Entity reference, Curve and Gradient exports are shown as RON text** (Gobo's scene grammar for them differs from the Studio controls); Vec2/3/4 are vector controls. A behaviour is still counted in the Hierarchy's "game components" chip. (5) **`@was` migration** (`script::migrate_scene`): a command (palette *Migrate scenes to renamed script fields (@was)*, `studio.scripts.migrate`) rewrites field keys and enum variants named by `@was` in every scene (`pending_migrations` counts them), as **one undo step** ("Migrate scripts (@was)") on the dirty document; nothing is saved behind the user's back. Not followed: lists and maps; `.data.ron` assets are not migrated; there is no type-level `@was` in Gobo. `use a::b` references are not rewritten when a script moves (the S3 gap stays). (6) **Hot reload** is S7's: saving a `.gobo` is `ChangeClass::Script`, the running game reloads it and Play confirms from `bevy_gobo::scripts` logs (`a_gobo_reload_log_confirms_the_saved_scripts`); no new hook was needed and S11 adds no check against a real running game. (7) **Scripts outside the asset root** (Volley's `scripts/`, manifest `scripts.root`) are not in Assets; they open through *Open file*, *Edit script* and Problems, and analyse error-free (core test on Volley's scripts). **Checks:** `PRISM_STUDIO_CHECK_ONLY=script` runs the 71 of `check/s11.rs` alone; the full check is 701, 0 failed; the gate (fmt, clippy, tests) passes in about 70 s warm. **Gobo asks:** (a) Colour, Quat and Entity in the scene grammar compatible with the Studio controls, or a schema hint; (b) a project-level type table with declaration spans, so the Studio need not re-walk files; (c) diagnostics and the table for documents that are not open; (d) type-level `@was`; (e) a public token classification (`classify` is private, `encode` is used); (f) typed hover and completion instead of JSON; (g) an `@was` migration helper for `data` assets. **Follow-ups:** completion and hover in the editor, warnings in Problems, scripts outside the asset root in Assets, `.data.ron` migration, the S12 debugger on the same gutter.
**S12 Deviations.** (1) **Debugger = a DAP client in the core** (`prism_studio_core::debug`, path dep on `gobo-dap` for the fixture only; the Gobo repo is untouched): TCP, `Content-Length` frames (`gobo_lsp::server`), a plain model (`Debugger`) folded from the adapter's messages once a frame: state (disconnected, running, stopped), threads (one per coroutine task), the stack of the stopped thread, scopes with variables, watches, the adapter's `output` events, REPL lines. **Breakpoints belong to the Studio**, keyed by absolute path, kept between sessions and sent on connect; the adapter moves a breakpoint to the next line with code and that line replaces the requested one. (2) **The game must opt in**: nothing opens the port by itself. Play sets `PRISM_STUDIO_GOBO_DEBUG=127.0.0.1:4711` for the game; a game that reads it and adds `GoboDebugPlugin::new(addr)` is attached automatically (one try every 1.5 s while Play runs, *Attach* / *Detach* in the tab). **Volley does not read it** (read-only here), so the real game was **not** debugged: the checks run a real Gobo VM with coroutine tasks and `gobo-dap` on a real TCP port in a thread (`debug::fixture`), the same code `bevy_gobo` runs. (3) **Tabs** (bottom dock, in the Debug preset and appended to a saved layout that lacks them): **Debugger** (Attach/Detach, Continue `F5`, Step over `F10`, Step in `F11`, Step out `⇧F11`, Pause; status line `Paused at brain.gobo:6 (breakpoint)`; Threads, Call stack, Locals/Self/Components scopes, Watch with an input, Breakpoints with *not verified*, Reloads), **REPL** (one line, `↵` evaluates in the selected frame when stopped, in the game's project scope while it runs, under the adapter's fuel; **newest first**, the adapter's output events with a link to their line) and **Tests**. A stop shows the Debugger tab (without taking the focus) and opens the script at the line; the gutter has the stopped band and a red dot per breakpoint (a click target on every line up to 4000). (4) **Not built**: the step controls in the top bar's Play group and *Paused at game.gobo:17* on the Game view (the controls live in the Debugger tab and on the keys), the VM picker (only the running game: the Edit World has no script VM, so the REPL says *not attached* without a game), a conditional breakpoint / log point / hit count editor (the adapter has them), exception breakpoints, expanding a struct or list variable (values are the adapter's text), a watch on hover, a breakpoint on a line of a file outside the project folder (a toast says so), auto-scroll of the REPL, *pause on error*. (5) **Reload report**: `reload::parse` reads the line `bevy_gobo` logs (`reloaded: reloaded · 5 instances · … · 2 tasks restarted · 4.1 ms`, or `reload rejected, the old scripts keep running:` and the first error); `ReloadNote.report` carries it. The toast says what changed (`5 instances · 2 tasks restarted · 1 fields migrated`) or `… · the old code keeps running`; the Console gets a second line; the Debugger's *Reloads* lists the last eight with ✓ / ✗. A reload line this parser does not know is kept in `extra`, not lost. The report has counts, not the names of the fields (the typed `ReloadReport` stays in the game: a Gobo ask). (6) **Tests** (`testrun`): `gobo_core::testing::run_project_tests` on a worker thread over the script root, each test in a fresh VM, results streamed; a row is a link to the failing line (the file is `location_file`, or the module the test is named after); *Run again*, a filter field (`↵`), a rerun per row. **`gobo test` has no host interface**, so a file that names a game's types (`bevy::Transform`) does not compile in the runner: such a file is left out, its errors are listed (clickable) and the summary says `N files did not compile`; the tests of the others run. Tests of behaviours that need the game's world (`@test coro` with `get<C>()`) belong to the host and are not run. Goldens approval (S15) is not here. (7) **`extension` host**: not built (first in the cut order). **Checks:** `PRISM_STUDIO_CHECK_ONLY=script` runs 97 (the 71 of `check/s11.rs` and the 26 of `check/s12.rs`); the full check is **727, 0 failed**; unit tests: debugger against the fixture (breakpoint in a coroutine, stack, locals, watch, REPL, step, continue, a breakpoint that moves), reload parser, test runner, layout. The gate (fmt, clippy, tests) passes in 1 m 45 s warm. **Gobo asks:** (a) `run_project_tests` taking the project's `.goboi` (and a host stub), so scripts that use game types can be tested; (b) the typed `ReloadReport` (names of migrated fields, aborted tasks) over the SLP or as a structured log field, not Display text; (c) `GoboDebugPlugin` opened by an environment variable (`PRISM_STUDIO_GOBO_DEBUG`) in `bevy_gobo` itself, so a game need not add it; (d) variables with children (`variablesReference` of structs and lists is flat text today). **Follow-ups:** Volley adopting the debug plugin and a real-game check, the Play group's step controls and the paused banner, breakpoint conditions in the gutter menu, expandable variables, the `extension` host, tests that need the game's world.

**Prism asks:** none for stage 1; the contract of §2.3 for stage 2.

---

## 4. Top bar, menus, `⌘K`, status bar, toasts

### 4.1 The top bar

Spans the **full window** (Studio-owned). 42 px, left to right:

| Group | Contents | Behaviour |
|---|---|---|
| Identity | app glyph, menus `File Edit Scene Assets Build Window Help` | menus open on click, then on hover across; `Alt+letter` opens (Windows and Linux); on macOS a native menu bar can replace them later (open question §17) |
| Project | project chip (`volley`, tooltip = the full path), branch chip with a dirty count (`main · 3`) when the project is a git repository | the chip opens *Switch project* (recent projects, Open…, New…, Close) |
| **Play group** (centred on the window) | `▶ Play`, `⏸ Pause`, `■ Stop`, `↻ Restart`, then the **state chip** | the group is centred on the window, not on the free space; below 1100 px the menus fold into one `≡` button and the project chip into its icon |
| Right | three dock toggles, `Layout ▾`, the `⌘K` pill | toggles show the dock's state; `Layout ▾` is §3.4; the pill opens the palette |

**Play group, per state** (`PlayState` of `prism_studio_core::play`; chip text is what the chip says):

| State | Play | Pause | Stop | Restart | Chip |
|---|---|---|---|---|---|
| Idle / Stopped | ▶ enabled (`⌘R`) | disabled | disabled | disabled | `Ready` (after a run: `Stopped · 14:02`) |
| Building | spinner, disabled | disabled | **`■ Cancel`** (`⌘.`) | disabled | `Building 312/540` (§5.8) |
| BuildFailed | ▶ enabled, with `▾` (*Play last good build*) | disabled | disabled | disabled | red `Build failed · 2 errors` / `Build cancelled` |
| Starting | disabled | disabled | `■` enabled | disabled | `Starting…` (the process runs, hello pending) |
| Running, linked | active (green) | ⏸ enabled (S13: needs `prism.play.control`) | enabled | enabled | `Running · 142 fps` |
| Running, not linked | active | disabled | enabled | enabled | `Running · no link` (tooltip: add `StudioLink`, §5.9) |
| Paused | ⏸ active (amber) | ⏯ resume | enabled | enabled | amber `Paused · frame 4,812`, with a **Step ⏭** button beside Pause |
| Stopping | disabled | disabled | spinner | disabled | `Stopping…` |
| Crashed | enabled | disabled | disabled | **highlighted** | red `Crashed · panic` (signal or exit code in the tooltip) |

Rules. `⌘R` is one key: Play when nothing runs, Stop otherwise (as today). A click on the chip opens what explains it: Build
output while building or failed, Console at the crash line, the Console otherwise. The chip animates (spinner, pulse)
only while a state is in flight. A hot reload flashes the chip for 3 s (`↻ shard.mat.ron · 112 ms`); a Rust source
change while the game runs turns it amber (`Restart needed · src/logic.rs`) and highlights Restart.

**Play does not save by default.** Today the game reads the disk and a dirty document is not in the game (bead `.76`).
Designed: a setting *Save before Play* with `Save all` (default), `Ask`, `Never`. With `Never` the chip carries
`1 unsaved · not in the game`. This is the one new default that changes behaviour; it is a question for the author (§17).

### 4.2 The menus

One tree; every entry is a command (§4.3) with its key. Entries marked † arrive with a later session.

**File**: New Project… `⇧⌘N` · Open Project… `⌘O` · Open Recent ▸ · Close Project · — · New ▸ (Scene, Prefab, Material, Material graph, Visual effect, Data asset ▸, Script †, Text file, Folder) · Open File… `⌘P` · — · Save `⌘S` · Save All `⌥⌘S` · Revert File · Close Tab `⌘W` · — · Import Assets… `⌘I` · Reveal Project in Finder · — · Settings… `⌘,` · Quit `⌘Q`.

**Edit**: Undo `⌘Z` (the label of the step: *Undo Move Ship*) · Redo `⇧⌘Z` · History… (focuses the History tab) · — · Cut `⌘X` · Copy `⌘C` · Paste `⌘V` · Paste as Child `⇧⌘V` · Duplicate `⌘D` · Delete `⌫` · Rename `F2` · — · Select All `⌘A` · Deselect `Esc` · Select Children · Select Parent `⌘↑` · Invert Selection · — · Find in Hierarchy `⌘F` (focuses its search) · Find in Assets `⇧⌘F`.

**Scene**: Create ▸ (Empty · 3D Object ▸ · Light ▸ · Camera ▸ · Effects ▸ · Prefab instance…) · Group `⌘G` · Ungroup `⇧⌘G` · — · Make Prefab from Selection… · Open Prefab · Select Prefab Asset · Apply All Overrides ▸ · Revert All Overrides · Unpack Prefab… · — · Frame Selected `F` · Frame All `⇧F` · Look Through Camera · — · Hide / Show `H` · Lock / Unlock `⌥L` · Isolate `⇧H` · — · Scene Settings…. In play mode the structure entries are disabled with the reason (§5.3). [`19_menus.png`](img/layout/19_menus.png).

**Assets**: Create ▸ (same as New) · Open `⏎` · Reveal in Finder · Reimport · Find References · Show Unused · Delete… · — · Refresh · Thumbnails ▸ (Size, Clear cache).

**Build**: Build `⌘B` · Check `⇧⌘B` · Cancel `⌘.` · — · Play `⌘R` · Stop `⌘R` · Restart `⇧⌘R` · Pause `⇧⌘P` · Step `⌥⌘P` · — · Play last good build · Clean… · — · Run Tests † · Build for Export… †.

**Window**: Left Dock `⌥⌘1` · Bottom Dock `⌥⌘2` · Right Dock `⌥⌘3` · Focus Mode `⌥⌘0` · Maximise Panel `⇧Space` · — · Layout ▸ (the presets) · — · panels, each with its focus key: Hierarchy `⌃⇧H`, Assets `⌃⇧A`, Details `⌃⇧I`, Console `⌃⇧C`, Build Output `⌃⇧B`, Problems `⌃⇧E`, Profiler `⌃⇧F`, History `⌃⇧D`, Game `⌃⇧G`, Scene `⌃⇧S`.

**Help**: Documentation · Keyboard Shortcuts `⌘/` (a searchable sheet generated from the command table) · Show Log Folder · Report an Issue · About.

### 4.3 One command table, and the palette

Menus, context menus, toolbar buttons, keys and `⌘K` are **views of one table** of `StudioCommand`s plus the commands
panels register (§2.3 `CommandSink`). A row: `id`, title, optional key, icon, category, an `enabled(world)` predicate with
a reason string, and a *context* (global, or only when a panel has focus: `Delete` means Hierarchy's delete when Hierarchy
is focused and Assets' delete when Assets is). The same table feeds the Keyboard Shortcuts sheet and a future key-map
editor.

The palette (`⌘K`) is the Studio's own overlay (it uses `prism_inspector_core::fuzzy`, the matcher the Assets search
uses). **Modes by prefix**, with chips under the input to teach them:

| Prefix | Searches | Result action |
|---|---|---|
| (none) | commands, then recent assets | run, open |
| `>` | commands only | run |
| `@` | entities of the active scene (or of the running world in play mode): name, id, component types | select, `⌥⏎` frame |
| `#` | assets of the project (the same as `⌘P`) | open, `⌥⏎` reveal in Assets |
| `+` | components: *Add component to the selection* | add |
| `:` | a line in the focused text document | go |
| `?` | help: shortcuts and docs | open |

Results are **context-aware**: with Lamp A selected, the top command results include *Duplicate Lamp A*, *Add component
to Lamp A…*, *Open prefab* (if it is an instance). Each row shows its key, a category tag and, for assets, the folder. A
section header per source (`Commands`, `Entities`, `Assets`). `↑↓` moves, `⏎` runs, `⇧⏎` runs and keeps the palette open
(add three components in a row), `Esc` closes. Recent picks float first. [`18_palette.png`](img/layout/18_palette.png).

### 4.4 The status bar

24 px, window-wide, drawn by the Studio. Left to right; each item has a tooltip and a click:

| Item | Shows | Click |
|---|---|---|
| Build | `⟳ Compiling bevy_pbr 312/540`, a 150 px thin bar, `~50 s left`; after: `✓ Build ok · 3.2 s`, `✖ Build failed · 2 errors`, `Build cancelled` | opens Build output |
| Game | `● Game running · linked`, `○ Game not running`, `● PLAY` (green, left edge) while bound, `Paused`, `Crashed · panic` | focuses the Game view while running, the Console at the crash otherwise |
| fps | `142 fps` while linked | opens Profiler |
| *(space)* | | |
| Selection | `Ship · instance · arena.scene.ron`; with several `3 entities`; in play `Ship · live` | focuses Details |
| Unsaved | `1 unsaved ▾` | a menu of the dirty documents (click one to activate), *Save all* |
| Problems | `✖ 2  ⚠ 3` | opens Problems |
| Bell, gear | notifications history, settings | |

The build item is new; today the build status is in the project bar for lack of a status item (`nq1.41`). Items update at
10 Hz at most. In play mode the left cell turns green; paused, amber; crashed, red.

### 4.5 Toasts, banners, sheets

| Kind | Use | Rules |
|---|---|---|
| **Toast** | routine news: saved, imported, reloaded, build failed | bottom-left of the **centre** (away from Details); at most three; routine ones share a key and replace each other; info and success vanish after 4 s, errors stay until dismissed or acted on; each may have one action (`Show`, `Undo`, `Keep`) |
| **Banner** | a state of a panel or document: *file changed on disk*, *the last good scene is shown*, *no Studio link* | inside the panel, under its header; persistent while true; the S2 prompts stay banners |
| **Sheet** | a decision: close a dirty document, delete something used, Stop with live edits, unpack a prefab | modal over the window with a dimmed backdrop, `⏎` = the default, `Esc` = Cancel; every sheet lists what will happen; **Don't ask again** only on the reversible ones |

[`12_stop-keep.png`](img/layout/12_stop-keep.png) is the Stop sheet.

### 4.6 Gap vs today (top bar, menus, palette, status, toasts)

| Capability | Today | Designed |
|---|---|---|
| Top bar | **SH2 built**: the full-width bar, centred Play group, state chip, project and branch chips, toggles, Layout, `⌘K` pill | width folding below 1100 px, branch dirty count, hot-reload flash **Partly** |
| Menus | **SH2 built (macOS native bar)**: File, Edit, Scene, Assets, Build, Window over `menu::tree`, enabled states and Play/Pause titles follow the game | in-window menus (Windows, Linux), Help, the entries that wait for later sessions **Partly** |
| Pause / Step / time scale | **SH2 built**: Pause, Resume, Step over `prism.play.control` for `StudioLink` games | time scale, hang detection **New** |
| Palette | Prism's: commands and *Open file: path* | modes, context, entities, components **New** (the Studio's own) |
| Status bar | **SH2**: Prism's bar with a `studio.build` item (progress text, result, click opens Build output) and the `studio.play` item | the Studio's own bar, the 150 px bar, Selection, Unsaved, Problems cells **New** |
| Toasts | `toasts.rs`: one key per routine news, 300 px, bottom-left of the document area, shell-placed | same behaviour, Studio layer **Partly** |
| Sheets | `Prompt` and `Answer` (close, delete, move, save and continue) | extended (Stop with live edits, unpack) **Partly** |
| Keys sheet | none | generated from the table **New** |

**Prism asks:** none (the Studio draws all of it). `fuzzy` must stay public in `prism_inspector_core`.

---

## 5. Play mode and the Play flow

**Decision (the author, 2026-12-12): there is no separate Live panel. When the game starts, the whole editor enters play
mode**, as in Unity, Godot and Unreal. The Hierarchy shows the running game's world, Details shows the selected
entity's components with live values, the viewport can show the game world, and the Game view shows the game. The
S7 Live page and its hierarchy mirror are folded into the main Hierarchy and Details.

### 5.1 The states

`PlayState` (built, `prism_studio_core::play`) and what each region does. **Bound** means *reads the running world*.

| State | Top bar | Hierarchy | Details | Scene view | Game view | Bottom dock | Status |
|---|---|---|---|---|---|---|---|
| **Idle** (never ran, or cleared) | `Ready` | scene document | document values | Edit World, the scene | card *Game is not running · ▶ Play* + last build result | Console shows the last session (dimmed) | `○ Game not running` |
| **Building** | `Building 312/540`, Stop = Cancel | scene document (unchanged) | unchanged | unchanged (you can keep editing) | card *Building…* with the progress | **Build output** opens if the build passes 1.5 s, unless you picked another tab | progress bar |
| **BuildFailed** | red chip, *Play last good build* in `▾` | unchanged | unchanged | unchanged | card *Build failed* | **Build output** opens on the first error, Problems badge | `✖ Build failed · 2 errors` |
| **Starting** | `Starting…` | scene document + shimmer on the header: *Connecting…* | unchanged | unchanged | card *Starting…* | Console follows | `● Starting` |
| **Running, linked** | green line, `Running · 142 fps` | **bound**: the running world | **bound**: live values | source = *Running world* (S13b) or Edit World with a banner (before) | the game | Console follows, Profiler live, Clear-on-Play ran | `● PLAY` |
| **Running, not linked** | `Running · no link` | scene document + banner *No Studio link in this build* | document values | Edit World | card *Running in its own window* (before S13) or the game (no link, no frames: a card) | Console shows stdout and stderr only | `● Game running` |
| **Paused** | amber line, `Paused` | bound, frozen; row flashes stop | bound, frozen, still editable | frozen | frozen frame | Profiler stops | `Paused` |
| **Stopping** | `Stopping…` | stays bound until the process is gone | | | | | |
| **Stopped** | `Stopped · 14:02`; if live edits existed, the Keep sheet came first (§5.6) | **rebinds to the document**, selection mapped back | document values | Edit World | card *Game stopped* + the last frame dimmed (S13) | Console keeps the session; Profiler shows the last run | `○` |
| **Crashed** | red `Crashed · panic`, Restart highlighted | rebinds to the document | document | Edit World | card *Game ended (exit 101)* + Restart | Console selects the panic line; detail pane opens | red |
| **Link lost** (7 s of silence, process alive) | amber `Link lost · reconnecting`, then Crashed or Stopped by the process | frozen, dimmed, banner *Reconnecting…* | frozen | | | | amber |

### 5.2 The signal that you are in play mode

Unity tints the whole editor; here only what is **bound to the running world** carries the sign, so you can tell what is
live from what is a document at a glance. [`07_play-live.png`](img/layout/07_play-live.png).

* the top bar takes a faint green tint and a **2 px green line** runs under it for the width of the window; paused it is
  amber, crashed red;
* the Hierarchy header becomes a green pill `● Running world · volley`;
* the Details header gets a pink `LIVE` pill; a field edited live has a pink dot (§5.4);
* the status bar's left cell is `● PLAY`;
* the Game tab shows a green dot.

Not tinted: Assets, the Material and Data tabs (they edit documents), Console, Problems. A setting *Play mode tint*
(colour or off) exists as in Unity; the default is green / amber / red by state.

### 5.3 Hierarchy: scene and running world

One tree. In edit mode its source is the scene document; in play mode the running world. There is no toggle; a small
**`Source ▾`** menu in the header lets you pick `Running world` (default while bound) or `Scene document · arena.scene.ron`
(the header turns amber: *Editing the scene while the game runs*; edits are saved to the file and reach the game only if
it reloads scenes; [`24_play-source.png`](img/layout/24_play-source.png)). That is the escape hatch for authoring while
playing, which Unity cannot offer because its play copy is the scene.

**Mapping.** Every running entity has an **origin**, reported by the link:

| Origin | Meaning | Looks like | In Details |
|---|---|---|---|
| `Scene(path, id)` | spawned by `prism_scene::spawn` from a scene document (Volley does); an instance child is `pedestal_a.crystal` | normal row, the same icons as edit mode | live values; each edit **can be kept** into that scene |
| `Runtime` | spawned by Rust or Gobo, no document counterpart (`Bullet 12`) | *italic* with a `runtime` badge | live values; edits **cannot be kept** (the row says so) |

**Updates.** Spawns and despawns appear and disappear as they happen: the Studio asks for an initial snapshot (capped at
3,000, the tree is virtual) and then a **diff stream** (`spawn`, `despawn`, `rename`, `reparent`), batched to 10 Hz. A new
row flashes for 400 ms; a despawned one fades. A very large world (100,000) shows the first levels and loads children on
expand. The tree is asked for **only while the Hierarchy is on screen** (the S7 rule).

**Actions in the running world.** Select, multi-select, expand, search and filter, *Frame*, *Select in scene* (jump to the
mapped entity of the scene document, opening it if needed), *Copy path*, hide (a live `Visibility` edit). Create, delete,
reparent, rename, group, paste are **disabled** with the tooltip *Stop the game to change the scene's structure*; live
structure edits are a later bead (they would be runtime-only anyway).

**Selection sync.** One selection (rule 4). When Play starts, the selection is **mapped**: a selected scene entity stays
selected as its running counterpart; when the game stops it is mapped back; a `Runtime` entity maps back to nothing.
Selecting in the Scene view (a click through the editor camera), in the Game view (Select mode, below) or in the Hierarchy
selects the same entity everywhere; the Game view draws the outline (a game-side overlay, §5.9).

### 5.4 Details in play mode: live values, live edits, the change set

Details is bound to the selected running entity. [`07_play-live.png`](img/layout/07_play-live.png).

* **Reads.** The Studio subscribes to the selected entity's components, **only the sections that are expanded** and only
  while Details is on screen: `prism.world.entity.watch { id, components, hz }`, default 10 Hz (a setting: 2, 5, 10, 30),
  changed values only (the game hashes the serialised value). A value that changed flashes its field for 300 ms. A field
  that is being edited (focused, dragged) is not overwritten; a small dot says *the game changed it meanwhile*.
  Budget: the sampler runs on the game's main thread within the 0.2 ms the proposal allows, and backs off (halves the
  rate) if the game's frame time grows.
* **Writes.** Every control writes through BRP (`world.mutate_components`, behind the token, built into the link). The
  edit applies at the game's next frame. The field gets the **LIVE-edit** source tag (pink dot, `edited live`) and a ↺
  that writes the start value back. Source tags in play: *default*, *from file*, *inherited*, *overridden* describe the
  **document** and still show for `Scene` origins; *edited live* is added on top.
* **The change set.** Every live edit is recorded as `(entity address, component, field path, start value, current value,
  keepable)` in the Studio (S10). A strip at the bottom of Details says `Change set · 2 live edits   Keep all · Review ·
  Discard`; the same count is in the status bar (`2 live edits`) and in History's *Live edits* tab. `Keep all` writes
  each keepable edit into its scene as the same operations a normal edit would (`SetField`, an override inside an
  instance, one undo group *Keep live edits*) and leaves the game running; `Discard` writes the start values back to
  the game. Per field: right-click → *Keep this edit now* / *Revert*.
* **At Stop** (S10): with a non-empty change set a sheet asks (§5.6). Until S10 ships, Stop discards and the toast says
  so (*2 live edits discarded*); nothing is lost silently.
* **Assets while playing.** The Material and Data tabs edit documents, not the running world. A change marks the
  document dirty; `⌘S` writes it and the game's watcher reloads it (the S7 *reloaded in the game* toast). A later
  `prism.asset.patch` applies it without saving (S10's *instant path*), and those edits join the change set as
  *document edits since Play*.

### 5.5 Viewport and Game view while playing

Two views of the running game, and the Edit World stays reachable:

| View | What it is | Works from |
|---|---|---|
| **Game view** (`▣ Game` tab) | the game's own picture, embedded: a shared surface (IOSurface on macOS) or a frame stream | S13 |
| **Scene view, Source = Running world** | an **editor camera inside the game**: the game renders a second camera into a second surface, controlled by the Studio's navigation (fly, orbit, pan, `F`), with selection outlines and gizmos drawn by `StudioLink`'s overlay; a click picks through `prism.pick`; a gizmo drag is a live `Transform` edit | S13b |
| **Scene view, Source = Edit scene** | the document in the Edit World, as in edit mode; while the game runs a banner says *Edit scene · the game runs separately*, and a selected running entity that maps to a scene entity is outlined here too | always |

The Scene view's toolbar has a `Source ▾` only while the game is bound; the default is *Running world* once S13b ships and
*Edit scene* before. **Game view toolbar** (top-left overlay): resolution and aspect (`Free aspect ▾`, `1280×720 ▾`),
scale (`1×`, fit), `Stats` (fps, frame ms, entities), `Mute`, Pause and Step (greyed until `play.control`), time scale,
and the **input mode** chip. Input mode follows Godot: *Play* (the default: a click captures input for the game,
`Esc` releases it, the chip says so) and *Select* (a click picks the entity under the cursor and selects it in the
Hierarchy; the game gets no input). Input forwarding is S13's own work item. [`08_game-tab.png`](img/layout/08_game-tab.png).

Before S13 the Game tab shows a **card**: *Running in its own window · Focus window · Stop*, the fps and entity count, and
the game's window opens beside the Studio as today. The tab exists from SH3 so the relation Scene / Game is fixed now and
S13 only fills it.

### 5.6 Stop, crash, hot reload, link loss, hang

| Event | What the editor does |
|---|---|
| **Stop** (`⌘R`, `■`) | `SIGTERM` to the group, `SIGKILL` after 2 s (built). If the change set is non-empty: **sheet** *Keep 2 live edits?* with a row per edit (`Ship · Ship.speed 7.5 → 9.0`), a checkbox each, `Keep selected (2)` (default), `Discard all`, `Cancel` (keeps playing), and *Remember my choice* (a setting: Ask / Keep / Discard). A `Runtime`-origin edit is greyed *cannot be kept*. Kept edits are one undo group. Then the process ends and **the editor rebinds** (150 ms cross-fade of the header pill and line), selection mapped back. [`12_stop-keep.png`](img/layout/12_stop-keep.png) |
| **Crash** | the same rebinding at once, state `Crashed`; an error toast with *Show*, the Console selects the panic line and opens its **detail pane** (message, `file:line:col` as a link, the backtrace, *Open file ⌘⏎*), the Game view shows *Game ended (exit 101)* and Restart. The change set is **kept in the Studio**: the toast offers *Keep 2 live edits* (the values are the Studio's, not the dead game's). [`11_crashed.png`](img/layout/11_crashed.png) |
| **Hot reload** | S7's confirmation, unchanged (toast + Console + chip flash). In the Hierarchy, entities the reload respawned diff in and out; a live edit on an entity that was respawned is marked **reverted by reload** (struck through in the change set) |
| **Rust changed** | chip amber *Restart needed · src/logic.rs*, Restart highlighted, said once per run (built); the game keeps running the old code |
| **Link lost** | 7 s of silence while the process lives: the bound panels freeze and dim with a banner *Reconnecting…*; the stream reconnects (built); after 60 s the state is decided by the process (still alive: `Running · no link`) |
| **Hang** | not detected today (no frame heartbeat). Designed: the link answers `ping` from its own thread, a `frame` counter in `prism.hello`/the profile stream stops advancing for 5 s while pings answer → chip amber *Not responding* + *Force stop* in the chip's menu. Needs the heartbeat in the profile event (`nq1.70`) |
| **Studio closes while playing** | the game ends itself within 2 s (built) |

### 5.7 Pause, step, time scale

`⏸` (`⇧⌘P`) pauses the game's virtual time through `prism.play.control` (`pause`, `resume`, `step`, `time_scale`); the
process keeps rendering and the link keeps answering, so Details stays live (a paused world's values do not change, and an
edit still applies and shows). `Step` (`⌥⌘P`) advances one fixed frame. Time scale lives on the Game toolbar (0.1× to 4×,
`Reset`). The amber tint says *paused*; a Console line records each pause and step.

### 5.8 Building, failing, and playing the last good build

[`09_building.png`](img/layout/09_building.png) and [`10_build-failed.png`](img/layout/10_build-failed.png).

* **Building.** Play → state `Building`. The chip says `Building 312/540` (units of Cargo's graph, §10.2), the status bar
  shows the same with a thin bar and `~50 s left`, Stop becomes **Cancel**. If the build takes longer than 1.5 s the bottom
  dock shows **Build output**; when the game links it goes back to the tab you were on, **unless you clicked another tab
  meanwhile** (a Play never steals a tab you chose). You keep editing: the scene, assets and panels are all live.
* **Failed.** The chip goes red (`Build failed · 2 errors`); Build output opens with the **first error selected** and its
  `file:line:col` a link; Problems shows the count; an error toast with `Show`. Nothing starts. `Play` stays enabled and its
  `▾` offers **Play last good build** (the previous successful executable for the same profile and features, shown with its
  age; absent if there is none). A **cancelled** build says `Build cancelled` in grey, not an error.
* **Warnings** do not stop anything; the chip says `Build ok · 3 warnings` and Problems has them.

### 5.9 What the protocol and the game side must grow (none of it is Prism's panel work)

S7 built `slp/1`: `hello`, `ping`, `log.recent`, `world.snapshot`, `world.entity`, three event streams and BRP behind the
token. Editor-wide play mode needs (all additive, bead `nq1.70` and new ones):

| Method or event | For | Notes |
|---|---|---|
| `prism.world.watch` (SSE: `spawn`, `despawn`, `rename`, `reparent`) | Hierarchy diff | initial `snapshot`, then diffs; replaces the 1 Hz poll |
| `prism.world.entity.watch { id, components, hz }` | Details live | changed-only; only expanded sections |
| origin component on every entity | `Scene(path, id)` or `Runtime` | `prism_scene::spawn` writes `SceneEntityId` and a scene-path marker; the link reports it in `world.snapshot` |
| BRP `world.mutate_components` | live edits | exists through the token |
| `prism.play.control` | pause, resume, step, time scale | `nq1.70` |
| `prism.pick`, `prism.select.highlight` | Select mode, outlines in the Game view | a game-side overlay in `StudioLink` |
| `prism.frame.subscribe` + an editor camera + input forwarding | Game view and Running-world Scene view | S13 and S13b |
| `ping` with a `frame` counter | hang detection | in `prism.hello` and the profile event |
| `prism.asset.patch` | assets without saving | S10 |

### 5.10 Gap vs today (play)

| Capability | Today | Designed |
|---|---|---|
| Play, Stop, Restart, states, crash vs stop, orphan watch | **Built** (S7) | unchanged; chip and chrome around it **New** |
| Live page (S7): a tree from `ChildOf`, read-only values, polled | **Removed (PM1)**: folded into Hierarchy and Details; polling became `prism.world.watch` / `prism.world.entity.watch` (diffs and changed values only) | the 400 ms flash of new rows, the fade of despawned ones, the *changed meanwhile* dot, children-on-expand for 100,000 entities **New** |
| Hierarchy page | **PM1 built**: the same tree; the source is the running world while a game is linked, `Source ▾` picks the scene document (amber header); runtime entities are marked | `Source ▾` on the Scene view, *Select in scene*, *Copy path*, search and filter in the running world **New** |
| Details | **PM1 built**: bound to the selected running entity with live values (only the open sections are asked for), live edits for numbers, switches, strings, vectors and rotations, the pink `LIVE` pill, the change-set strip | live edits of variants, options, colours, asset paths; the per-field *edited live* tag and per-field Keep **New** |
| Viewport during Play | **SH3 built**: the banner *Edit scene · the game runs separately*; **PM1**: the running entity's scene counterpart is the selection, so the Edit World outlines it | Source menu on the Scene view, Running-world view S13b **New** |
| Game view | none | tab, card (SH3), **embedded picture built (S13**: a frame stream over shared memory, resolution presets, input forwarding, pop out); Select mode, Pause / Step / time scale / Mute, scale and the dimmed last frame **New** |
| Console, hot-reload toasts, profiler strip | **Built** | the strip moves to the Profiler tab **Partly** |
| Change set, Keep / Discard | **PM1 built, volatile**: the change set lives in `Play`; Stop with live edits opens the Keep / Discard sheet; *Keep* writes the keepable edits into the open scene; the status item counts them | History's *Live edits* tab, the Review list, per-edit checkboxes, *Remember my choice*, the change set kept after a crash, `.prism/history` (S10) **New** |
| Pause, Step, time scale, hang detection | none | needs `play.control` and the heartbeat **New** |
| Save before Play | **SH2 built**: Play and Restart save the dirty documents first (no setting) | the setting (Ask / Never) **Partly** |

**Prism asks:** none for the panels. Protocol and game-side asks: §5.9 (Studio repository: `prism_slp`, `prism_studio_link`).

---

## 6. Hierarchy

**Purpose.** The scene as a tree: find an entity, select it, arrange it, create and delete, see what is a prefab instance and
what is overridden. In play mode the same panel shows the running world (§5.3). **Home:** left dock, top. Single instance.

### 6.1 Layout

```
┌ ▾ Hierarchy        [● Running world ▾]  ········  [+]  [⋮] ┐   header: title, Source ▾ (play only), Create, panel menu
│ ⌕ Filter entities…                      ⌄ funnel   /        │   search + filter popover
│ ◇ arena.scene.ron · Level · 44 entities   ⚠ 1               │   scene row: the root; a click selects the scene (Details = Scene)
├ rows: a virtual tree ───────────────────────────────────────┤
│ ▾ ▢ Formation                                       👁 🔓  │
│   ▾ ◈ Enemy 1.1  ● 1                                 👁 🔓  │   ◈ instance (blue), ● override count, dimmer children
│       ◆ gem                                          👁 🔓  │
│ ◆ Ship ◈ instance                                    👁 🔓  │
│ ◉ Camera                                              👁 🔓  │
└─────────────────────────────────────────────────────────────┘
```

The scene row is the **root** of the tree and the place the document's state lives: name, role (`Level`, `Prefab`,
`Variant`), entity count, the problem count (`⚠ 1`, click lists them in Problems), a dirty dot. While you are inside a
prefab or variant opened as a tab, a breadcrumb replaces it: `arena ▸ boss (variant)`.

### 6.2 A row

Indent and chevron; **icon by what the entity is** (mesh ◆, light ☀, camera ◉, group ▢, instance ◈, empty ◇; the first
component that decides it); the **name**; right-aligned badges and the two toggles.

| Badge | Meaning |
|---|---|
| `● 3` amber | the instance has 3 overrides (S8) |
| `⚠` | a problem (an orphaned override, a component that did not fit its type, a missing prefab) |
| blue name / `◈` | the entity **is** a prefab or variant instance |
| dimmer, no toggles | an entity **inside** an instance: structure is locked, its fields are overrides |
| `runtime` italic | play mode only (§5.3) |
| 👁 / 🔓 | visibility (`Visibility::Hidden`) and lock (an editor flag that removes the pick proxy); both toggle on a click, a **drag down the column paints** the state on every row crossed, `⌥`-click isolates (hides everything else), a hidden parent dims its children |

Hover shows the row's tooltip: `Ship · id ship · instance of prefabs/ship.prefab.ron · 2 overrides`. Selection: a 2 px
accent bar and a tinted row; the primary is brighter.

### 6.3 States

| State | What shows |
|---|---|
| No project scene open | empty state: *No scene open.* a list of the project's scenes (click to open) and `+ New scene` |
| **Loading** | a skeleton of six rows while the document parses (S4 reads in 5 ms for 2,000 entities; this is for the first open of a huge scene) |
| Empty scene | *Empty scene.* `Create ▾` and *or drop a prefab here*; [`22_empty.png`](img/layout/22_empty.png) |
| Normal | the tree |
| Selection / multi | tinted rows; the header shows `3 selected` while a multi-selection is made |
| Search active | a flat list of matches (name, id, component type) with the path dimmed, `Esc` clears; the tree state is kept underneath |
| **Error** | the scene text does not parse: a banner under the header, *The last good scene is shown · 3:6 expected …* (S4's rule); a component that did not fit: `⚠` on the row and the reason in Details |
| Prefab missing | the instance row stays as a leaf, red `⚠`, tooltip *prefabs/crystal.prefab.ron is missing* |
| **Play** | the running world (§5.3): green header pill, `runtime` entities, structure actions disabled |
| Link lost / reconnecting | frozen, dimmed, banner |

### 6.4 Actions

Every row of the table is a command (§4.3). *Where* lists every way to trigger it; **Undo** says what one `⌘Z` takes back.

| Action | Where | Confirm | Undo |
|---|---|---|---|
| Select | click · `Cmd`-click add or remove · `Shift`-click range · `↑↓` move · `←→` fold · `⌘A` all · `Esc` none · click empty space clears · click in the viewport | | n/a (selection is not undoable) |
| Select children / parent | `⌘↓` / `⌘↑`, context menu, Edit menu | | |
| Open / close | chevron, `←→`, `⌥`-click chevron toggles the whole subtree | | |
| **Rename** | `F2`, double-click the name, context menu: the row's name becomes an **inline text field** (today it jumps to Details); `⏎` accepts, `Esc` cancels; renaming an entity inside an instance is refused with the reason | | one step *Rename Lamp* |
| **Create** | header `+`, Scene ▸ Create, context menu *Create child*, `⌘K` (§6.5) | | one step *Create Cube* |
| **Duplicate** | `⌘D`, context menu, Edit menu: the subtree after the original, new ids, the copy selected and in rename | | one step |
| **Delete** | `⌫`, context menu: the entities and everything under them; no confirm unless **an instance is referenced** or a subtree has more than 50 entities | sheet lists the count | one step (S4: 8 ms to undo 975 entities) |
| **Copy / Cut / Paste** | `⌘C`, `⌘X`, `⌘V`, `⇧⌘V` paste as child | | one step; the clipboard is the selected subtrees as RON text (`prism:scene-fragment`), so it pastes into another scene tab, another project, or a text editor |
| **Group** | `⌘G` wraps the selection in a new empty parent placed at their centre and named `Group`; `⇧⌘G` ungroups (children go to the parent, order kept) | | one step; needs a `group` operation in `prism_studio_core::scene` (**New**) |
| **Reparent** | drag a row onto another row (last child), **between** rows (an insertion line: sibling at that place), onto the empty area (root); with the selection if the dragged row is selected; `⌥`-drag copies | a cycle is refused with a tooltip | one step (S4) |
| **Reorder** | drag between rows; `⌥↑` / `⌥↓` moves one place | | one step |
| Hide / show, lock / unlock | the eye, the lock, `H`, `⌥L`, menus; a column drag paints | | one step *Hide 3 entities* |
| Isolate | `⇧H`, `⌥`-click the eye: hides everything else (a view-only state, not written to the file) | | toggled off by the same key |
| Frame | `F`, double-click a row | | |
| Enable / disable | Details' *Enabled* toggle (§7.1); the row dims | | |
| Make a prefab from selection | Scene menu, context menu: a name prompt, a new `.scene.ron` in the Assets folder you last used; the selection is **replaced by an instance** of it | | one project-stack group |
| Instance: Open prefab, Select prefab asset, Apply, Revert, Unpack, Make unique | §6.8 | Unpack asks | S8's groups |
| Drop assets | §6.9 | | one step |

### 6.5 The Create menu

One menu, three doors (header `+`, Scene ▸ Create, a row's *Create child ▸*) and `⌘K`. **Placement:** from the header or the
menu: at the **root**, positioned at the edit camera's focus point on the ground plane (or the origin with no camera);
from a row's *Create child*: under that row at local `(0,0,0)`. The new entity is selected and its name is in
**inline rename**. One undo step.

```
Empty
3D Object ▸  Cube · Sphere · Capsule · Cylinder · Plane · Cone · Torus · Gem · Quad      (PrimitiveMesh / ShapeMesh)
Light ▸      Directional (sun) · Point · Spot · Ambient
Camera ▸     Camera 3D · Camera 2D
Effects ▸    Particle emitter · VFX player
Prefab instance…   a searchable list of the project's prefabs and variants with thumbnails; recent first
```

Today the menu has six presets (Empty, Cube, Sphere, Sun, Lamp, Camera); the shapes and lights beyond them are
`PrimitiveMesh` and `ShapeMesh` presets, the same `Preset` enum. Game-specific presets come from the project later
(a `presets/` folder of small scenes). *Prefab instance…* is today's Assets *Add to the scene*.

### 6.6 Multi-selection

Rows tinted, the primary brighter; Details shows the **intersection** (§7.7); the gizmo sits at the selection's centre
(S5); `F` frames all; the context menu shows what applies to all (Rename is disabled: *Rename needs one entity*; Group,
Duplicate, Delete, Copy, Hide, Lock work). Dragging any selected row moves the whole selection.

### 6.7 Search and filter

The field filters as you type with the matcher of the palette, over the **name, the id and the type names of the
components**. Tokens narrow it: `is:instance`, `is:hidden`, `is:locked`, `has:PointLight`, `problem:`, `override:`
(instances with overrides). The funnel opens toggles for the same (*Overrides only*, *Problems only*, *Hidden / locked*)
and a **component-type picker**. `/` focuses the field, `⌘F` too. A search shows a flat result list; clearing it
restores the tree with its fold state. Search is per scene tab.

### 6.8 Prefab instances

An instance row is a **single entity** that is the root of its prefab (S8); the entities inside are dotted ids. Display:
blue name and `◈`, `● n` for overrides, `⚠` for problems, children dimmer and locked.

Context menu on an instance (`03_hier-menu.png`): *Open prefab* (a tab), *Select prefab asset* (reveals it in Assets),
**Apply all overrides to ▸** (the prefab or any variant in the chain, S8), **Revert all overrides**, *Clean up N orphaned*
(when there are some), **Unpack prefab…**, **Make unique** (a material, S8).

**Unpack** (**New**): replaces the instance by plain entities, its resolved content written into the scene, the dotted
ids prefixed by the instance's id (`pedestal_a.crystal`), overrides baked, `of:` removed. A sheet explains *It will no
longer follow Crystal Pedestal (red)*; **Unpack completely** also unpacks nested instances. One undo step. It needs an
`unpack` operation over `prism_scene::resolve` (the flat scene is already there).

Variants: *New variant* and *Add to scene* are Assets' (§8) and Hierarchy's *Prefab instance…*. Opening a variant shows
`arena ▸ boss (variant)` in the scene row and the breadcrumb; its overrides edit the variant's own patch (S8).

### 6.9 Drag and drop

Payloads the Hierarchy produces: **entities** (the selection). Payloads it accepts:

| Drag | Over a row | Between rows | Empty area | Result |
|---|---|---|---|---|
| entities | last child (arrow `→`) | sibling at the line | root | reparent / reorder (S4); `⌥` copies; an entity inside an instance cannot be dragged out (cursor *not allowed*, tooltip) |
| **prefab / variant / scene** (from Assets) | child of that row | sibling at the line | root | an instance (`of:`) there; a loop is refused |
| **model** (glTF) | child | sibling | root | an entity with the model's scene |
| **material** | sets the *Material* of that row's entity (a mesh entity) | not accepted | | one step *Set Material on Enemy 1.1*; `⌥` applies to the whole selection |
| **texture** | a `Sprite` entity: sets its image; any other entity: not accepted | not accepted | creates a `Sprite` entity | one step |
| **script** (S11) | adds the behaviour to that entity | | | |
| files from **Finder** | not accepted (drop on Assets to import) | | | tooltip *Drop files on the Assets panel to import them* |

A target that cannot accept the payload dims and shows the reason on hover; the row under the cursor gets a 2 px accent
outline (accept) or none (not accepted); the drag ghost shows a count. `Esc` cancels. [`17_drag-assets.png`](img/layout/17_drag-assets.png).

### 6.10 Talks to the other panels

Selection → **Details** (primary) and the viewport (outline, gizmo). Select in the viewport → the row is revealed and
scrolled into view. *Open prefab* → a centre tab. *Select prefab asset* → Assets selects and scrolls to it. A problem's
`⚠` → Problems filtered to that entity. Creating or deleting writes the scene document (S4) and every panel follows the
document revision. In play mode the Hierarchy and the Game view are one selection.

### 6.11 Gap vs today (Hierarchy)

| Capability | Today | Designed |
|---|---|---|
| Tree, virtual rows, chevrons, search (name, id, type), multi-select (click, `Cmd`, `Shift`) | **Built** (S4) | |
| Instance rows: accent colour, `● n`, `⚠`, dimmer children; **Open prefab**, Apply, Revert all, Clean up | **Built** (S8) | |
| Create: Empty, 3D Object ▸ (nine shapes), Light ▸ (four), Camera ▸ (3D, 2D), Prefab instance… ▸ (the project's scenes); *Create child*; a new root entity at the camera's focus | **H1 built** (the prefab list is in the header menu only) | Effects ▸ (particle emitter, VFX player), recents, thumbnails, a searchable prefab list |
| Rename | **H1 built**: `F2`, double-click, the menu, a new entity and a duplicate turn the row's name into a text field (`⏎` accepts, `Esc` cancels, leaving it accepts) | refusing a rename inside an instance with the reason in the field **Partly** |
| Hide, lock; reparent by drag onto a row or the empty area; duplicate, delete; `Cmd+D`, `Delete` | **Built** (S4; H1 keeps them) | between-rows insertion, paint across toggles, `⌥`-isolate **New** |
| Copy, cut, paste (as RON), paste as child; group, ungroup | none | **New** (needs `group` op and the fragment clipboard) |
| Unpack prefab; Select prefab asset; make a prefab from selection | **H1 built**: Unpack (one undo step), Select prefab asset, Make unique in the instance row's menu | make a prefab from selection (bead `.91`), *Unpack completely* with its sheet **New** |
| Filters, tokens, component-type picker | **H1 built**: tokens `is:instance` `is:hidden` `is:locked` `is:disabled` `has:Type` `problem:` `override:` with the name text | the funnel popover and the component-type picker **New** |
| Drops from Assets (prefab, model, material, texture) | **H1 built**: one `DragPayload`; a row, the empty area and the Scene view take prefabs, models, textures and (a row) materials; Details asset fields take one asset; each refusal says why | between rows, script drops, the drag ghost's count, the insertion line **New** |
| Scene row with role, counts, problems; breadcrumb inside a variant | a header line: name, role, entity count, problems | **Partly** |
| Source in play mode, runtime entities, diff stream | **PM1 built** (the Live page is removed); create, delete, rename, reparent, group, paste are refused while the running world is the source (toast) | search, filter, multi-select, *Frame*, hide as a live `Visibility` edit in the running world **New** |
| Persisted fold state per scene | not saved | `session.ron` **New** |

**Prism asks:** none (the tree uses the kit's virtual tree and `ContextMenu`; both exist).

---

## 7. Details (the inspector)

**Purpose.** Show and edit **what is selected**: an entity's components, an asset's import settings or summary, a scene's
settings, or nothing. It follows the selection of whichever panel last made one (Hierarchy, viewport, Assets).
**Home:** right dock, first tab. In play mode it is bound to the running entity (§5.4).

### 7.1 Layout: the entity header

```
┌ ◆ [ Ship                         ]  ☑ Enabled        ⋮ ┐   icon · name field · enabled toggle · entity menu
│   id ship · arena.scene.ron              ◈ instance     │   id · where it lives · badge (instance / variant / runtime)
│   [Open prefab] [Apply ▾] [Revert all (2)]              │   instance row only (S8)
├ ▾ Transform                                 ⋮ ↺ ─────── ┤   sections
│     Position  ▮ 0.00  ▮ −4.20  ▮ 0.00                  │
│     Rotation  ▮ 0.0°  ▮ 0.0°  ▮ 0.0°                    │
│     Scale     🔗 ▮ 1.00  ▮ 1.00  ▮ 1.00                  │
├ ▾ Ship  (game type)                         ⋮ ↺ ─────── ┤
│   ● speed  ▮ 7.50   ● lives 3   drop_table [▣ drops ⌕] │
├ + Add component ─────────────────────────────────────── ┤
└──────────────────────────────────────────────────────────┘
```

* **Name** is a text field (edits write one `name:` line, one step per typing session). **Enabled** is the entity's
  *active* flag: unchecked puts the `Disabled` marker on the entity and its subtree (Bevy's entity disabling; the spawner
  applies it down the subtree), so systems and rendering skip it; the row dims.
  It is distinct from the eye (`Visibility::Hidden`, rendering only). Verified against Bevy 0.20 in D1 before build;
  fallback: a `locked`-style editor flag plus `Visibility::Hidden`.
* **Badge**: `instance` (blue), `variant`, `runtime` (play), `prefab root` when the open scene is a prefab.
* **Instance buttons** (S8, built): *Open prefab*, *Apply to prefab ▾* (the chain), *Revert all (n)*, *Clean up N
  orphaned* when there are orphans.
* **Entity menu `⋮`**: Copy entity, Paste component values… (§7.8), Duplicate, Delete, Frame, Copy path, Select in Hierarchy,
  Reveal prefab asset.
* **Sticky header:** the header and the section's own header stay pinned while their content scrolls.

### 7.2 What Details shows, by selection

| Selection | Details shows |
|---|---|
| **Nothing** (an open scene) | **Scene Details**: name, role (`Level`/`Prefab`/`Variant`), entity count, the problems list, and the **scene settings** (ambient light, background colour, fog, the `settings:` block when the format has it), *Open in Text view*. [`22_empty.png`](img/layout/22_empty.png) |
| One entity | the header and sections of §7.1 |
| One instance root | + instance header, parameters (`$tint`, S8) first, per-field source tags |
| An entity **inside** an instance | the same, every edit is an override (S8); structure actions say why they are refused |
| **Several entities** | the **intersection** with mixed values (§7.7); [`06_multi.png`](img/layout/06_multi.png) |
| **An asset** (Assets selection) | **asset Details** (§7.10); the right dock tab keeps the name *Details* |
| A scene or prefab *file* in Assets | its summary (§7.10); the Hierarchy is unaffected |
| A text, script or RON file | the file's summary, *Open* |
| **Several assets** | a summary (count, kinds, total size) and the actions that apply to all (Delete, Move, Reveal) |
| Loading | skeleton rows (a first open of a big scene, a texture decoding) |
| **Error** | a component whose text does not fit its type: *Kept as written* with the error and the text field to repair it (S4); a missing prefab; an unknown type: *Kept as written · the game's type* shown by its values (S4, S9) |
| **Play mode** | §5.4 |

### 7.3 A component section

Header: chevron (collapse; `⌥`-click collapses all others, the state is per entity-and-type and saved in `session.ron`),
icon, type name (short, with the crate in the tooltip), a **count of overridden fields** in an instance, the `⋮` menu, and
for an overridden component `↺`. A **drag handle** appears on hover at the left: **drag to reorder** (the order in the
file's `components` map; purely cosmetic, `Transform` always first). The doc comment of the type is the tooltip.

**`⋮` menu** (also right-click on the header):

| Command | Effect | Undo |
|---|---|---|
| **Reset** | every field of the component back to the type's `Default` (removes the sparse fields) | one step *Reset Ship* |
| **Revert to prefab** (instance only) | removes the instance's overrides of this component (S8 `Revert`) | one step |
| Apply to prefab ▸ (instance only) | S8's *Apply* for this component, into the prefab or a variant | one group across two files |
| **Copy component** / **Paste component values** / **Paste as new component** | §7.8 | one step |
| **Move up / Move down / To top** | the same as the drag | one step |
| **Remove component** | one entry of `components`; in an instance a tombstone (S8); `Transform` cannot be removed | one step; no confirm |
| Collapse / Expand all | view only | |
| Open the type's docs | the doc comment, and the source file if it is the game's | |
| Edit script | for a `Behaviour` (S11) | |

A **required** component (Bevy `#[require]`) shows *Required by Mesh3d* and cannot be removed while that one exists; the
sheet *Remove Mesh3d and the components it requires?* appears when removing the requirer would leave orphans.

### 7.4 Add Component

The `+ Add component` button at the end of the list (and `⌘K` `+`, `⌃⇧I` then `A`, the Scene menu) opens a **picker
popover** anchored under the button. [`02_add-component.png`](img/layout/02_add-component.png).

```
┌ ⌕ light                                   ┐
│ Recent  ▸ PointLight  Mesh3d              │   categories on the left, results in the middle, a description pane on the right
│ Rendering│ ☀ PointLight        Lighting   │   ┌ PointLight ─────────────────────┐
│ Lighting │ ☀ DirectionalLight  Lighting   │   │ A light that emits in all dirs  │
│ Physics  │ ☀ SpotLight         Lighting   │   │ color · intensity · range · …   │
│ Audio    │ ⌂ AmbientLight                 │   │ Requires: Transform             │
│ UI       │                                │   └─────────────────────────────────┘
│ Game (volley)│ Enemy · Pad · Ship         │
│ Scripts  │ Gobo behaviours arrive with S11 │   ↑↓ move · ⏎ add · ⌘⏎ add and keep open · esc
└───────────────────────────────────────────┘
```

* **Source of the list:** every registered component with a `Default` plus the adapters (today, S4), **grouped by category**
  (a `#[reflect(@Category("Lighting"))]` attribute when present, else the crate's module path mapped by a table the
  Studio keeps: `bevy_pbr::light` → Lighting, `bevy_render::camera` → Rendering…), then **Game** for the project's own
  types, then **Scripts** (Gobo behaviours, S11). Today it is grouped by crate and sorted by name.
* **Game types.** The project's own components appear in **Game (volley)** only when the Studio knows them: through the
  **schema dump** (`PRISM_DUMP_SCHEMA`, beads `.67` and `.71`, not consumed yet). Until then only Bevy's and Prism's
  types are listed and the picker says *Game types appear after the first build with the Studio link*.
* **Search** is the palette matcher over the type name, the category and the doc line; the matched letters are
  underlined. Recent and favourites (a star) float to the top.
* **Behaviour.** `⏎` adds the highlighted type with its default value and closes; `⌘⏎` adds and keeps the popover open
  (add three in a row); the new section opens expanded and scrolled into view. A component the entity already has is
  shown but disabled (*Already on this entity*), unless the type allows several. A type whose `#[require]`s are missing
  adds them too and says so in the toast (*Added PointLight, Transform*). Multi-selection: adds to **all selected**;
  entities that already have it are skipped (*added to 2 of 3*).
* **Undo:** one step *Add PointLight to Ship* (or *to 3 entities*).

### 7.5 Field widgets

Built from the registry's own schema (S4); every row is: label (doc comment as tooltip), the control, the **source dot**,
the reset arrow. The table is the target; *Today* marks what exists.

| Type | Widget | Today |
|---|---|---|
| `bool` | switch; indeterminate for mixed | switch |
| integers, floats | **scrub field**: drag to change, click to type, **expressions** (`2*pi`, `+5`), `↑↓` step, `⇧` ×10, `⌥` ×0.1; a `#[reflect(@RangeInclusive)]` draws the fill and clamps; units in the field (`m`, `°`, `s`, `%`) from an attribute | scrub, expression, range fill (kit `NumberField`) |
| `String` | single-line text; a long one (doc-marked or over 80 chars) a multi-line box with Enter = newline, `⌘⏎` commit | single-line |
| `Vec2/3/4` | one row, per-axis fields with **axis colour bars** (X red, Y green, Z blue), per-axis reset on hover, a **link toggle** for uniform scale, copy/paste of the whole vector | vector field |
| `Quat` | three Euler angles in degrees (display only: stored as a quaternion or `Euler(..)`), *Reset rotation* | three angles |
| `Color` | a swatch; click opens the **colour popover**: a 2D saturation-value square, a hue strip, an alpha strip, hex, `R G B A` fields, a switch *sRGB / linear*, an **intensity** field for HDR, recent colours; the **eyedropper** picks from the viewport (later) | the kit colour field, no popover yet in Details |
| enum | segmented control up to four variants, else a dropdown with a search; the payload's fields below it | built |
| `Option<T>` | a switch (`Some(default)` / `None`) and the inner control below | built |
| **`Handle<T>` / asset path** | the **asset field**: a thumbnail, the file name, `⌕` (picker), `×` (clear), a click on the name reveals it in Assets, `⌘`-click opens it; **accepts a drag from Assets** whose kind fits `T` (the field lights up, others dim); the picker is a popover of the project's assets of that kind with thumbnails, search and `None` | **built (I6)**: thumbnail (textures) or kind icon, name, type, `⌕`, `×`, click reveals, double click opens, drop lights or is refused |
| **Entity reference** | the entity's name with its icon, `⌖` to pick in the Hierarchy or the viewport (the next click selects the target), accepts a drag from the Hierarchy; stored as the scene id | **built (I6)**, written as `Ref("id")`; no `⌖` pick in the viewport |
| lists (`Vec<T>`) | a header `Waypoints · 4` with `+`; rows with a **drag handle**, the element's control, `×`; `⌥`-click `+` duplicates the last; collapsed past 8 items with *Show all*; copy and paste of the whole list | RON text |
| maps | key and value rows, `+` adds a key (a prompt for the key, unique), `×` removes; keys sorted as in the file | RON text |
| structs, tuples | a collapsible group with its fields | nested rows |
| `Duration`, `Range`, `Rect`, layers (`RenderLayers`, masks) | seconds field with unit; two fields; four fields; a **checkbox grid** of named layers | RON text |
| curves, gradients | the kit's curve and gradient editors in a popover | not wired in Details |
| unknown / foreign type | its RON text, or **by what the values are** (a number as a number field, text as text, a switch for a boolean: S9), never a problem | built (S4, S9) |

**I9 Ping, speed, gamepad, chords, UI editor, array tool, input editor polish** (checks `refclick`, `embedfps`, `s13`, `input` 174, `ui` 173, `i5`, `array` 72). (1) **Ping** (`ping.rs`): a click on a reference field pulses the target (Hierarchy row, Assets row, the field's own value) without touching the selection; this replaces the I6 note that a reference field does not ping. (2) **Embedded Play speed**: two causes, a `thread::sleep` overshoot in the game's frame loop (about 2.7 ms on macOS: 52 fps instead of 60) and a frame stream fixed at 60 on a 120 Hz display. The fix is an absolute-deadline runner with a short adaptive spin, the stream at the display's rate and a world-poll back-off. Volley level 1, Apple M4 Pro, 120 Hz: standalone debug and release both 120 fps (p50 8.3 / p95 8.7 ms); embedded debug 52.5 fps before (p50 19.4 ms), 120 fps after; embedded release 120 fps; picture delay 12 to 15 ms, input latency median 18 to 25 ms. Play has an *Optimized (release) build* option and the Game toolbar shows the game's fps. `embedfps` asserts embedded / standalone >= 95 % (measured 100 %). (3) **Gamepad** reaches the embedded game as `RawGamepad*` messages (connection, buttons, axes) and the Studio's own Play backend; the check connects a pad and drives a binding. Not forwarded: rumble, touch. (4) **Chords and one-direction rebind**: `.input.ron` bindings can be a chord (`Chord([Shift], Key(KeyA))`) and a composite names its four directions, each rebindable alone (Gobo `input::slot`, Volley's settings screen has Move left / right rows). Not built: `Cmd` chords (Listen does not capture the Command key). (5) **`.ui.ron` thumbnails** were empty because an `ImageRenderTarget` with a `scale_factor` other than 1 renders nothing for a `Camera2d` UI; the thumbnail camera now renders at scale 1. (6) **UI editor** (`nq1.130`): a grid is `columns` / `rows` as Bevy RON (`(repetition: Count(n), tracks: [...])`, Px / Fr / Auto / MinMax) with a track editor; the anchor pad (nine places and Stretch) writes the absolute offsets or, for a child of a flex parent, the cross axis alignment and, on the main axis, pixel offsets (Taffy centres an absolute child only on the cross axis, so a *Center* on a flex parent is a pixel value, not responsive on that axis); multi-select (click, shift, marquee) edits many widgets in one undo step; Align and Distribute refuse laid-out (non-absolute) widgets. Not built: `repeat(auto-fill)` tracks. (7) **Array tool** (`prism_studio_core::array`, `array_tool.rs`, `viewport/array_preview.rs`): the selected entity or prefab instance copied as a **Grid** (rows, columns, spacing X / Y), a **Circle** or **Arc** (copies, radius, start, sweep) or along a **Path** (the points are clicks in the viewport, offsets from the entity), in the XY or the XZ plane, from the viewport toolbar, Edit and the Hierarchy row menu. The entity is the first cell; the others are siblings right after it with names `Enemy 2.3` and ids `enemy_1_2` (0-based like the numbered field; *First col / First row* go on from an earlier block), an instance keeps its `of:` and overrides, and an optional **Number** writes the column, row or index into `Component.field` of each copy (an override for an instance). The preview is gizmo markers (cyan rings, the entity in orange, the line the copies follow) and the panel's count line follows the numbers without rebuilding the panel. One undo step, the copies selected after. **Proof:** the `array` check strips Volley's Pincer to four seed enemies, builds it again with four 1 x 10 arrays, deletes the lane and armours the inner columns, and asserts the same prefabs, places, columns, scales, hit points, ids and names as the original (committed in Volley as `c974636`; its text differs only in how overrides are laid out). Not built: arrays of a multi-selection (the primary is used), rotation along the path, a drag handle in the viewport for the spacing. (8) **Input editor polish** (`input_editor/form.rs`): a header card (name, Kind, Context, New context), binding *cards* (device badge, key caps, chord caps and modifier chips, composite slots with removable keys, conflict warning, drag to reorder), an inline *Add binding* panel (big Listen area, search, Keyboard / Mouse / Gamepad buttons / Gamepad axes / Composite in aligned grids), a Response card (dead zone slider + number, Invert) only for Axis and Vec2, a live panel that draws a pill for a button, a bar centred at 0 for an axis and a ring with a dot for a Vec2 and lights the firing card. **Root cause of the old overlap**: wrapped flex rows and children with the default `flex_shrink: 1` in scroll columns collapse to one line height (and `flex_basis: 0` on a control in a column-direction row collapses its height). Layouts: Wide (>= 900 px), Medium (>= 600), Narrow, from the tab's own width (`InputLayout`); the live panel sits beside the form when wide and under it otherwise; `studio.input.width_cap` is a check hook that caps the host's width. The add panel is inline, not a floating popover, because the form scrolls. The kit's enum is segmented up to four options, so Context is segmented when the map has few contexts. The check asserts no two text boxes overlap and none leaves its tab at 1200, 700 and 420 px, with the add panel open and closed. Not built: a real pointer drag for reorder is checked through its command and the drop outline, not a mouse gesture.

**I7 Layout, input tree, Used by, graphs** (check `PRISM_STUDIO_CHECK_ONLY=i7`, 114 checks): see `ui-and-gobo-modules.md` section 9. The document region shrinks under the docks and every editor scrolls; the input editor's actions are a tree of contexts; a script's Properties say what uses it (and the honest "safe to delete" verdict); `.pgraph` is a document with a node-graph tab.

**I8 One graph editor, material preview, Profiler, Console** (check `PRISM_STUDIO_CHECK_ONLY=i8`, 67 checks): the `.pgraph` tab embeds Prism's own `NodeCanvas` (minimap, marquee, groups, notes, tidy, wire styling all Prism's) driven by the hosted session; edits reach the document after 150 ms as one undo step, Cmd+Z/Shift+Cmd+Z/Cmd+S are taken by the tab and go through the document manager. A docked `MaterialPreview` (sphere/cube/plane/torus, light, background, orbit; pin a node to see its value) sits beside it. The Prism Nodes *page* shows the same session; Prism's overlay canvas is not embeddable, so the Studio does not open it. The Console is a virtual list (follows only at the bottom, "↓ N new messages", folds, copy, place links); all perf UI lives in the Profiler tab with opt-in analyses (`prism_profiler`, over the link for the game). Off removes the mark schedules from `Main`'s order (one failed lookup each, not strictly zero).

**I6 Reference fields** (`prism_studio::refs`, check `PRISM_STUDIO_CHECK_ONLY=i6`, 76 checks). One widget for `Handle<T>`, an asset-looking string, a Gobo `Asset<Kind>` export and `Entity` (Bevy's or a Gobo export). (1) **Display**: picture (a texture's thumbnail from the Assets cache, else the kind's icon), name, type; a target that is not in the library or the scene is red and says *missing*. (2) **Picker**: the kit's searchable menu (arrows, Home/End, Enter, Esc): `None` and every asset whose library kind fits (`refs::kind_fits`: `Image`/`Texture`, `Prefab`/`SceneFile`, `Material`/`DynamicSurfaceMaterial`, `Data`, `Vfx`, `Script`, …; an unknown type takes anything) or every entity of the scene (the running game's, while it plays). (3) **Click** reveals (`AssetCmd::Reveal`, or selects the entity in the Hierarchy); **double click** opens an asset; a missing target does nothing. (4) **Drop**: from Assets or the Hierarchy; a fit lights the field, anything else turns it red with *not allowed: why* and is refused with a *Cannot drop here* toast. (5) **Writes** go through the same edit as typing: one undo step, live in Play (an asset as a JSON string, a running entity as its bits). An entity is stored as `Ref("id")` (Gobo's scene grammar) or as the bare id when the field already used one. (6) **Stray quote fixed**: a newtype component (`DynamicMaterial3d(Handle<..>)`, written as the bare string) is drawn as the control of what it wraps, not as its RON text; so is a kept-as-written component whose value is an asset path. (7) Gobo `Entity` exports are now `Ty::Entity` (were RON text). **Not built**: `⌖` pick in the viewport, a ping highlight (a click selects, which changes what Details shows), lists and maps of references, live entity fields have not been run against a running game. **Volley**: `Formation.flagship: Entity` and `Ship.shot: Asset<Prefab>` are set in the scenes; `level.rs` registers the scene's ids with Gobo (`set_scene_ids`) so a `Ref` resolves in the game. **Real clicks (bug fix, check `PRISM_STUDIO_CHECK_ONLY=refclick`, 40 checks)**: `⌕`, `×`, the component `⋮` and *Apply to prefab* were `ui::clickable_row`s with a throwaway `Deselect` command and no `Activate` of their own; a real click sent `Deselect` (Properties emptied) and never reached the button's observer, while the checks above passed because they trigger `Activate` on the button directly. They are `ui::action_row`s now (`ActionRow`: hover, `Activate` on click and on Enter/Space, the click stops there); the new check drives the window's cursor and button messages on Volley's Director (`waves`), asserts the selection stays, the picker opens, the value clears and undoes, and that no `Clickable` anywhere sends `Deselect`. A click on the name still reveals the target and so moves Properties to it (no ping).

**I5 Asset previews and thumbnails** (`prism_studio_core::{previews, thumbs}`, `prism_studio::previews`, check `PRISM_STUDIO_CHECK_ONLY=i5`, 59 checks). (1) **Plan**: `previews::plan(library, path)` says how an asset is previewed (`How`) and under which **key**: sha256 of the preview version, the kind, the file's content hash and the hashes of everything it depends on (a prefab's key follows its material, its shader and its textures; a `.ui.ron`'s follows the style sheets), 24 hex digits. A shader is drawn on a material that uses it, else it has an icon. (2) **Kinds**: texture (the image), material (a lit sphere, the real Prism shader), prefab and scene (auto-framed 3D render, UI roots hidden), glTF (its first scene), `.ui.ron` (the UI on a 2D camera at 1280x720), audio (waveform of a WAV: PCM 8/16/24/32 and float; ogg, mp3 and flac get the icon and say why), data asset (type and up to three key fields, lists first), script (first seven lines as a mono card), `.input.ron` (action and context counts). Pictures are PNG, cards are JSON, both in **`.prism/thumbs/<key>`** (ignored by git: `.prism/` is in the project's `.gitignore` lines and has its own `*`); the directory is trimmed to 6000 files on a thread. (3) **Generation**: texture, waveform and cards on the two workers; the GPU kinds (material, scene, glTF, UI) by `prism_studio::previews`: a queue, **3 stages** (render layers 8-10, each with its own camera, light and target) at a **3 ms per frame budget**, a request for a redraw while busy, a picture that comes out empty drawn again up to 3 times and then not kept. A cache hit does not draw. What scrolls out of the grid is dropped from the queue. A placeholder (the kind's icon) shows until the picture arrives. (4) **Assets**: tiles use the thumbnails; a **size slider** in the grid toolbar (48 to 176 px, default 92). (5) **Properties**: a 240 px **large preview** of the selected asset (288 px render on its own layer, drag orbits, wheel zooms; a texture, waveform or card shows the thumbnail bigger). (6) **I6 fields** and **picker rows** show the thumbnails (the picker is Prism's kit menu: its rows get an `ImageNode` in place of the icon, up to 80 rows).

Numbers (this machine, Apple M4 Pro, debug build): the 10 kinds of the check, 6 of them drawn on the GPU, were all ready in about 0.5 s from the first request; 36 materials queued at once cost the renderer **0.15 ms per frame on average, 1.1 ms at most** (budget 3 ms); a second look at the same files drew nothing (all from `.prism/thumbs`); changing a material made its prefab's key change and drew it again, and only what depends on the material. **Not verified / not built**: (a) the screen was **locked** while this was built: the window itself renders black, so no screenshot counts. The offscreen 3D renders (material, prefab, scene, glTF) came out right when looked at, but the **UI thumbnail came out empty** (the nodes lay out at 192x108 and target the camera; nothing is drawn, with or without a background): it is not known whether that is the locked screen or a bug, so it is **unverified** and the tile shows the icon (follow-up bead). (b) ogg/mp3/flac waveforms (a decoder). (c) The 2D-only scene (sprites) has no auto-framing. (d) Big scenes are resolved on the main thread while a stage starts. (e) The picker is not virtualised (80 rows). (f) Card thumbnails are text widgets, not rasterised.

Every control keeps showing what was typed and is **not rebuilt after an edit of its own** (S4's rule). A value that fails
to parse keeps the old one, turns the border red and says why in a tooltip; the document is never written with it.

### 7.6 Source tags

A coloured dot at the left of each row and a thin bar on the section edge when anything in it is not default:

| Tag | Colour | Meaning |
|---|---|---|
| *Default* | grey | the type's `Default`; nothing in the file |
| *From file* | blue | the scene or data file sets it (not in an instance) |
| *Inherited* | purple | an ancestor in the chain (prefab, variant, data parent) sets it; the tooltip names which |
| *Overridden* | amber | this scene's instance (or this variant, this data asset) sets it; `↺` reverts one step down |
| *Edited live* | pink | a live edit while the game runs (§5.4) |
| *Sealed* | lock | `sealed:` by an ancestor; the row is read-only with *sealed by …* |

A reset arrow on a field is **revert one level** (S8's `unset`): an overridden field goes back to the inherited value, a
file value to the default; **setting exactly the inherited value also reverts**. The legend is one click away (`ⓘ` in the
header).

### 7.7 Multi-edit and mixed values

[`06_multi.png`](img/layout/06_multi.png). Select several entities; Details shows the **intersection of their components by
type**, in the order of the primary.

* The header reads `3 entities · 3 PointLights`; the **name** is disabled and says *Mixed*; *Enabled* is a tri-state.
* A component present on **some** of the selection shows a badge `on 2 of 3` and an **Add to all** button; its fields edit
  the entities that have it.
* A field whose value is the same on all shows it normally. A field that **differs** shows an italic `—` in a dashed
  field; the tooltip lists the values (`1200 · 1500 · 1234`); the source dot is a ring *Mixed*.
* **Typing** a value sets it on **all** (absolute). **Scrubbing** a mixed field applies the **delta** to each (so you can
  nudge three lights' intensity by +100 and keep their differences); scrubbing an equal field is the same as typing.
  `Esc` mid-scrub restores all.
* Add component adds to all (skips those that have it); Remove removes from all that have it; Reset resets all.
* **One undo step** for the whole edit, labelled *Set intensity on 3 entities*. A multi-edit that touches an instance's
  field becomes an override on each instance.
* Selecting entities of **different scenes** is not possible (a selection belongs to one scene tab).

### 7.8 Copy, paste, and the clipboard

The clipboard is the **system clipboard**, as RON text with a one-line tag, so it also pastes into a text editor or a chat.

| Copy | Paste | Tag |
|---|---|---|
| a **field** (`⌘C` on a focused field, or its context menu) | **Paste value** on a field of the same type (or a convertible one: `f32` → `f64`, `Vec3` → `Vec3`) | `prism:value` |
| a **component** (section `⋮`) | **Paste component values** onto the same type, **Paste as new component** onto an entity | `prism:component Type` |
| **entities** (Hierarchy `⌘C`) | **Paste** in the Hierarchy: new ids, parents remapped, selected | `prism:scene-fragment` |
| a whole **Details selection** | `⋮` ▸ *Paste component values…*: a list of the components in the clipboard with checkboxes | |

Pasting a value of the wrong type is refused in the field's tooltip, never written.

### 7.9 Undo, and the History panel

Every control is one `SceneCmd::SetField` (one line, one step); a drag is one step (`gesture`). The names are the menu's
(*Undo Set intensity on 3 entities*). **History** is a tab of the right dock (replacing the shell's History tab and the
S6 Document page): the active document's steps, newest first, each with its label, time and **which file** (an Apply
group shows once per file with the same link id); clicking a step is *undo to here* (`prism_studio_core::undo` has the
groups); the project stack (moves, renames, imports) is a second list under a divider; *Live edits* (S10) is a third.
`⌘Z` follows the focus: the focused document's stack, or the project stack when Assets is focused (today's rule; bead
`.60` would make it one key).

### 7.10 Asset Details

Selecting an asset in Assets (one click) switches Details to **asset Details**; double-click or `⏎` **opens** it (§8.6).
[`13_asset-details.png`](img/layout/13_asset-details.png).

Common header: a **preview** (a thumbnail, bigger), the name (rename inline), a **kind chip**, the project path (click
copies), size, GUID (copy), and the buttons *Open ⏎*, *Reveal in Finder*, *Find references*.

| Kind | Body | Editable here |
|---|---|---|
| **Texture** | the preview with zoom and a checker background; **Import settings**: `sRGB`, `Sampler` (Default, Nearest, Linear), `Generate mipmaps`, `Max size`, `Wrap`, `Reimport`; **Uses** and **Used by** with `file:line` | the settings (written to the `.meta`, one group on the project stack, as today) |
| **Material** | the preview sphere, the parameters as a **read-only** list, `Open in Material editor ⏎`, variants, *Make variant* | no: opening it hosts the Materials panel (a tab) |
| **Data asset** | type, parent chain, the problems, the resolved fields read-only, `Open`, `New child` | no: opens the Data tab |
| **Scene / prefab / variant** | entity count, the chain (`base:`), exposed parameters, **Used by N instances in M scenes**, `Open`, `New variant`, `Add to scene` | no |
| **Graph, VFX** | the preview, the exposed properties, `Open` | no |
| **Audio** | a waveform, a play button, duration, rate, channels; import settings (stream or decompress) later | later |
| **Model (glTF)** | a turntable preview, mesh and material counts, `Add to scene`; import settings (scale, up axis) later | later |
| **Script, text, RON, shader** | the first lines, `Open ⏎` | no |
| **Folder** | counts by kind, total size | no |
| Several | §7.2 | |

Why a summary and not an editor for materials: opening a material goes through the document manager (dirty state, undo, the
150 ms commit); a selection that silently opened documents would make every click a document. The preview and the one-click
`Open` keep it light. A material that is **already open** in the right dock is shown by its tab: selecting it focuses it.

### 7.11 Talks to the other panels

Hierarchy and viewport selection drive it; Assets selection drives asset Details; the asset field's *reveal* drives Assets;
*Open prefab* and *Open in Material editor* drive the dock (§3.5); a problem's link opens Details on the entity; History
reads the document stack; the Game view's Select mode drives it in play mode.

### 7.12 Gap vs today (Details)

| Capability | Today | Designed |
|---|---|---|
| Entity header: name field, id | **Built** (S4); **D1 built**: *Enabled* switch (Bevy's `Disabled` on the entity and its subtree; the row dims), the badge (*instance* / *in an instance*), the `⋮` entity menu (Duplicate, Delete, Paste component, Copy id) | `runtime` / `variant` / `prefab root` badges, Copy entity, Frame, Copy path, Select in Hierarchy, Reveal prefab, the sticky header |
| Instance header: *Instance of X ← Y*, override count, problems, **Open prefab**, **Apply to prefab ▾**, **Revert all**, **Clean up N** | **Built** (S8) | |
| Sections: collapse, ✕ remove, ↺ revert component, ⤓ apply component | **Built**; **D1 built**: the `⋮` menu (Reset, Revert to prefab, Copy component, Paste component values, Remove component; `Transform` cannot be removed) | Apply in the menu, Move up / down / to top and the drag reorder, Collapse / Expand all, docs, Edit script, the required-component guard **New** |
| Fields: number (range, expression, scrub), switch, `Option`, vector, `Quat` angles, colour, enum, text, handle as text | **Built**; **D1 built**: the **asset field** (path, `⌕` picker of the project's assets of that kind with `None`, `×`, a drop from Assets that fits the type; a string that names an asset in a game's own type becomes one too) | thumbnail and reveal / open in the asset field, colour popover, entity field, lists and maps, link toggle, units **Partly** |
| Source tags and per-field revert | **Built** (S8) | live-edit tag **New** |
| **Add component**: searchable, grouped by **crate** | **Built**; **D1 built**: a category table (Lighting, Rendering, Transform, Audio, UI, Physics, Prism, **Game (crate)**…), the first doc line in each row (the search finds it), the entity's own components dimmed, **recents** on top (this session), adds to **all selected** in one step, game types from the scene's kept-as-written types and `.prism/schema/*.json` | description pane, requires, `⌘⏎` keep-open, favourites, Gobo (S11) **Partly** |
| **Multi-selection**: only the primary is shown (`selected: st.selection.len()`) | **D1 built**: the intersection of components by type, a dash over a field that differs (tooltip lists the values), a typed value sets all, a scrub applies the delta, one undo step *Set intensity on 3 entities*; Enabled, Add, Remove, Reset and Paste go to all | the name *Mixed*, a tri-state Enabled, *on 2 of 3* with *Add to all*, the ring dot, `Esc` mid-scrub **New** |
| Copy / paste values and components | **D1 built**: Copy component and Paste component values (the system clipboard as `prism:component Type` and RON, a mirror in the process), Paste as new component from the entity menu | copy / paste of one field, of entities, the checklist paste **New** |
| Remove a component | **Built** (✕); **D1**: from the `⋮` menu, on all selected | required guard **New** |
| Scene Details with nothing selected | none | **New** |
| Asset Details | the **Assets page's details strip**: import settings for textures, *Uses* and *Used by* | **D1 built**: Details shows the asset when Assets made the last selection (the strip's body, plus a *Details* section: size; a material's shader and parameters; a scene's role, entities, instances and base; the first lines of a script, data or shader file); the strip stays in the Assets panel too. Preview with zoom, audio waveform, model turntable, import settings of audio and models, several assets' summary **New** |
| Live values while playing | the **Live page**: read-only, one line per small struct | bound Details with edit, tags, change set **New** |
| History | the shell's History tab and the Document page | a History tab in the right dock **Partly** |

**Prism asks:** a kit **popover** (anchored, dismiss, focus trap) if the kit's menu is not enough for the colour popover
and the asset picker (**S**, in P1); the colour picker (`widgets/color_picker.rs`), curve and gradient editors already
exist in the kit.

---

## 8. Assets

**Purpose.** The project's files as the user thinks of them: find, preview, create, import, rename and move without
breaking references, delete knowing who uses it, and **drag things into the scene**. **Home:** left dock, bottom (or the
bottom dock's first tab in the *Assets bottom* preset, §13 Q1). Single instance. The core (library, ops, import, thumbs)
is S3 and is not redesigned; this section is the panel around it.

### 8.1 Layout and the two form factors

The body is **width-responsive** (it was written for 520 px):

| Width | Layout |
|---|---|
| **< 420 px** (the left dock) | one column: header, search, chips, breadcrumbs, a **list** with 26 px thumbnails, name, kind and size at the right. The folder tree is a **popover** from the *Folders* button (or `⌘\`); grid is available, three cells wide |
| **420 to 700** | a tree column (180 px) beside the list or grid |
| **> 700** (the bottom dock, a maximised panel) | tree, then a **grid** of larger thumbnails; there is no details strip any more, asset Details is the right dock's (§7.10) |

```
┌ ▾ Assets   [≡ list | ▦ grid]  [📁 Folders]  ···  [+]  [⋮] ┐
│ ⌕ Search assets…                  [Everywhere ▾]  /          │   scope: This folder | Everywhere
│ [All 84] [Scenes 3] [Materials 12] [Graphs 2] [Data 9] …    │   kind chips with counts; several = union
│ assets › materials                                    ⬆     │   breadcrumbs: every segment is a drop target
├──────────────────────────────────────────────────────────────┤
│ ▣ shard.mat.ron       material            2 KB              │   virtual list or grid, a fixed pool of cells (S3)
│ ▣ shard_red.mat.ron   material (variant)  1 KB              │
└──────────────────────────────────────────────────────────────┘
```

Header controls: view (list, grid), *Folders*, a **thumbnail size** slider in grid mode, sort (*Name, Kind, Modified, Size*,
ascending or not), `+` (create), `⋮` (Refresh, Show unused, Show hidden, Thumbnails ▸). Chips are kinds, plus the **filters**:
*Dirty* (open with unsaved edits), *Problems*, *Unused*, *Modified in git* (when a repository).

### 8.2 States

| State | What shows |
|---|---|
| No project | the hub, not this panel |
| **Scanning** (first open) | skeleton rows and *Scanning the assets…* (S3 loads on a worker); a count ticks |
| Empty folder | *No assets in this folder.* `+ Create` and *Drop files here to import them* |
| Empty search | *Nothing matches "moss"* with *Search everywhere* and *Clear* |
| Normal | list or grid |
| Selection | tinted cells; Details shows asset Details |
| Multi-selection | tinted; actions on all (move, delete, reveal) |
| **Drop from Finder** | the panel gets a dashed accent overlay *Drop to import into assets/textures · 3 files*; a folder row under the cursor is the target; [`05_assets-import.png`](img/layout/05_assets-import.png) |
| Thumbnail pending / failed | the kind's icon, the reason in the tooltip (S3) |
| Error | *Could not read the project folder*, *Retry* |
| **Play** | unchanged; a changed asset shows `↻ reloaded` for a moment on its cell |

### 8.3 Actions

| Action | Where | Confirm | Undo |
|---|---|---|---|
| Select | click, `Cmd`, `Shift`, `↑↓←→` in the grid, `⌘A` | | n/a |
| **Open** | double-click, `⏎`, context menu, `⌘K` `#`: §8.6 | | |
| **Quick Look** | `Space`: a floating large preview (texture zoomable, material sphere, audio plays); `Space` or `Esc` closes | | |
| **Create** | `+`, Assets ▸ Create, empty-area context menu, File ▸ New, `⌘K` ("New material"): §8.4 | name prompt inline | one project-stack group |
| **Import** | drag files from Finder onto the panel or a folder, File ▸ Import Assets… `⌘I`: §8.5 | conflicts | one group, `Undo Import 3 files` |
| **Rename** | `F2`, context menu, the details: the cell's name becomes an inline field with the **stem** selected (the extension is kept, `.mat.ron`) | no | one group; **every referrer is rewritten, one line each** (S3 nq1.40) |
| **Move** | drag onto a folder (tree, cell, breadcrumb segment); `⌘X` / `⌘V` in the list | no | one group; all or nothing |
| **Duplicate** | `⌘D`: `moss_2.png` next to it (a new GUID) | no | one group |
| **Delete** | `⌫`, menu: unused goes at once to `.prism/trash`; **used** asks and **lists who uses it** (file and lines) | sheet | one group (S3) |
| Reveal in Finder | menu, `⌥⌘R` | | |
| Copy path / Copy GUID | menu | | |
| **Find references** | menu: selects the *Used by* list in Details and filters the browser to the referrers | | |
| **Show unused** | the *Unused* chip: assets nothing in the project points at (a note: *code can still load them by path*) | | |
| Reimport | menu: reads the `.meta` again, regenerates the thumbnail | | |
| New variant / New child / Add to the scene | on scenes and data (S8, S9) | | |
| Make a prefab from selection | `+`, enabled when Hierarchy has a selection | | |
| Drag out | to the viewport, Hierarchy, Details fields (§8.7) | | |
| Refresh | the menu or `⌥⌘F5` (the watcher already does it) | | |

### 8.4 The Create menu

`+` in the header, the empty-area context menu, Assets ▸ Create and File ▸ New: one list. It creates in the **current
folder**; the new file is selected and its name is an **inline rename** (a unique default name: `New Material`); `Esc`
during that rename **cancels the creation** (today's prompt rule), `⏎` creates. [`04_assets-create.png`](img/layout/04_assets-create.png).

```
Folder
Scene                              a level (role: Level), empty
Prefab                             an empty prefab scene
Prefab from selection              enabled with entities selected: replaces them by an instance
Variant of selection               enabled with a prefab selected in Assets
──────────
Material                           a dynamic `.mat.ron` from a template (Unlit, Lit, Emissive, Dissolve …)
Material graph                     a `.pgraph`
Visual effect                      a `.vfx.ron`
Data asset ▸                       the registry's types, the game's first (S9); then the name prompt
──────────
Script (Gobo)           S11        a `.gobo` from a template (behaviour, data type, extension)
Text file
──────────
Import files…  ⌘I
```

### 8.5 Import

Drag files from **Finder** onto the panel (the OS drop events reach Bevy as `FileDragAndDrop`). The drop target is the folder
under the cursor (a tree node, a folder cell, a breadcrumb segment) or the current folder. **Copy** is the default (the
originals stay); `⌥` moves. A name that exists opens a **conflict sheet**: *Replace*, *Keep both* (`moss_2.png`), *Skip*,
with *Apply to all*. A folder drop imports its tree. Kinds Bevy loads (png, jpg, ktx2, hdr, exr, glTF/glb, wav, ogg, mp3, ttf,
otf, shaders) are tracked in the catalog with a new GUID; anything else is imported as a plain file (kind *Other*) with a
toast saying so. The import is one group; the toast has **Undo**. Textures get a thumbnail as they arrive; heavy imports
(KTX2 compression, later) show progress in the status bar and can be cancelled. **Import settings** are the `.meta`'s and
live in asset Details (§7.10).

### 8.6 Double-click, by kind

| Kind | Opens | Where |
|---|---|---|
| Folder | enters it | |
| Scene, prefab, variant | a scene tab = the Scene view | Docs group (§3.5) |
| Material `.mat.ron` | the Materials panel on it | right dock, tab *Material* |
| Data `.data.ron` | the Data view | right dock, tab *Data* |
| Graph `.pgraph`, VFX | the Nodes or VFX canvas, **beside** the Scene view | Docs group split |
| Script, text, RON, shader, `.rs` | the text editor (Values or Text for RON) at line 1 | Docs group |
| Texture | asset Details with the preview large; `Space` for Quick Look; a **Texture viewer** tab (zoom, channels, mip, background) is later | right dock |
| Audio | plays in Details (toggle) | right dock |
| Model | asset Details with the turntable; *Add to scene* | right dock |
| Anything else | *Open with the system's app* | |

A second double-click on something already open **focuses its tab**.

### 8.7 Drag out

Payload: **assets** (paths, kinds). `Esc` cancels. Targets advertise what they accept:

| Target | Accepts | Result |
|---|---|---|
| a **folder** (tree, cell, breadcrumb) | any | move, rewriting referrers |
| **Scene view** | prefab, variant, scene, model, texture, material | prefab / variant / scene: an instance at the **drop point** (a ray to the first surface, else the ground plane; snapped when snap is on), one step. Model: an entity with its scene. Texture: a `Sprite` quad. **Material onto a mesh entity under the cursor**: that entity is outlined while hovering and gets the material (`⌥` = the whole selection); onto empty space: ignored |
| **Hierarchy** row, between rows, empty area | prefab, variant, scene, model, material (onto a row) | §6.9 |
| **Details** field of kind `T` | assets of kind `T` | set the handle; valid fields glow, others dim |
| **Details** body (not a field) | material onto an entity | sets its Material component; script: adds the behaviour (S11) |
| a **text editor** | any | inserts the asset path as text |

[`17_drag-assets.png`](img/layout/17_drag-assets.png). The drag state is the Studio's `DragPayload` resource (one for all
panels), not a per-panel state: the browser's drag state is today private to Assets (bead `yiv`).

### 8.8 Thumbnails and dependencies

Textures: decoded on two workers, 128 px, cached by content hash (S3, built). **Materials, graphs, effects, scenes and
models** get **rendered thumbnails** (bead `.53`): the Edit World renders a sphere (material), the scene's framed view
(scene, prefab), a turntable frame (model) through the preview rig into a small image, cached by content hash plus the
hash of what it uses; the icon shows until it is ready; nothing blocks. A thumbnail is regenerated when a dependency
changes. **Dependencies:** the *Uses* and *Used by* lists (built); a **graph view** of the selection's neighbourhood
(two levels, cycles and missing references in red) is later, as an *Assets ▸ Dependencies* tab.

### 8.9 Gap vs today (Assets)

| Capability | Today | Designed |
|---|---|---|
| Library, scan on a worker, tree, list and grid, virtual, kind chips with counts, fuzzy search, **flat results**, select (click, `Cmd`, `Shift`) | **Built** (S3, 520 px) | width-responsive, folder popover, scope toggle, sort, thumbnail size **Partly** |
| Create: `+ Folder`, `+ Material`, `+ Scene`, **Variant**, **Data** (type menu), **Data child**; name prompt | **Built** | the full menu, inline name, Prefab from selection, Material graph, VFX, Script, Text **Partly** |
| Rename (`F2`, stem kept), move (drag onto folder / tree / breadcrumb), delete with *Used by* list, trash and undo, two stacks | **Built** | duplicate, cut/paste, find references **New** |
| Open (double-click, `Enter`): text as a document, folder entered; textures and audio no document | **Built** | per-kind placement (§8.6), Quick Look **Partly** |
| Import settings (sRGB, sampler) | **Built**, in Details (the strip is gone, H1) | more settings **Partly** |
| Import from Finder | none | **New** |
| Drag out to viewport, Hierarchy, Details fields | **H1 built** (see §6.9 and the H1 Deviations) | a ghost in the viewport, `⌥` as child, the script payload **Partly** |
| Thumbnails: textures | **Built** | rendered thumbnails for materials, scenes, models **New** (bead `.53`) |
| Filters: unused, dirty, problems, modified; sort | none | **New** |
| Dependencies | *Uses* and *Used by* lists | graph tab later |
| Details strip inside the page | **Removed in H1**; Details shows the asset | |

**Prism asks:** none. (The kit's virtual table and tree, `ContextMenu` and drag events are used as they are.)

---

## 9. Viewport: Scene view, Game view, tabs

### 9.1 The stage

The centre is a **Docs tab group**. Its tabs:

* a pinned **`▣ Game`** tab at the left (never closable; a green dot while the game runs). One per project.
* **document tabs**: `arena.scene.ron •` (dirty dot), `gallery.scene.ron`, `boss (variant)`, then text and canvas documents.
  A scene tab's content is the **Scene view**; each scene keeps **its own camera and selection** (S5; saved in
  `session.ron`, bead `9td`).
* the strip's right end: *Split* (right, down), *Maximise*, `+` (new scene, open file).

Tab actions: click, middle-click or `⌘W` closes (a dirty document asks: Save, Don't save, Cancel), drag to reorder, drag out to
another group (SH5), right-click: *Close, Close others, Close to the right, Reveal in Assets, Copy path, Split right, Move to
other group, Pin*. `⌘⌥←/→` or `⌃Tab` cycle. A tab for a deleted file shows `(deleted)` (S2).

### 9.2 Scene view toolbar

An overlay at the top-left of the view (so the view keeps the full area):

```
[ ▸ select ⌖ move ⟳ rotate ⤢ scale ] [ World ▾ ] [ ⌗ Snap 0.5 ▾ ] [ Camera ▾ ] [ 💡 Lit ▾ ] [ Overlays ▾ ] [ ⤢ Frame ]
```

| Control | Does | Today |
|---|---|---|
| Tools `Q` `W` `E` `R` | select, move, rotate, scale; one active | built |
| `World ▾` | World or Local axes (Local follows the primary) | built |
| `⌗ Snap` | toggle (`Ctrl` flips for the drag in progress); the popover has the steps (move 0.5 m, rotate 15°, scale 0.1) | built (steps in the bar) |
| **`Camera ▾`** | Perspective / Orthographic (`⌘`+`5`), **FOV**, near/far, **speed**, *Align view to selection*, **Look through** the selected camera, **Bookmarks** (save `⇧1..9`, recall `1..9` while the view has focus) | projection toggle built; the rest **New** |
| **`Lit ▾`** (view mode) | Lit, Unlit, Wire, then Prism's debug views (Normals, Base colour, Roughness, Overdraw, Pipelines, NaN) as they are hosted (bead `aea`) | Lit / Unlit / Wire built, in the bar |
| **`Overlays ▾`** | Grid, axes, light and camera icons, selection outline, bounds, colliders, **Stats** (entities, fps, draw calls) | grid toggle built |
| Frame `F` / `⇧F` | selection / whole scene | built |

**The view modes live here, not in the top bar**: they belong to the view (S5 keeps one mode per scene tab) and Unity,
Godot and Unreal all put them in the viewport. Bottom-left chips: `Edit World · Lit`, the entity count; bottom-right: the
primary's position while moving. The view cube (top-right) is later. In **play mode** a `Source ▾` joins the toolbar (§5.5).

### 9.3 Camera and navigation (built, S5, unchanged)

Right mouse looks (`WASD` fly, `Q` `E` down and up, `Shift` faster, scroll sets the speed); middle mouse pans; `⌥` + left orbits;
scroll zooms toward the cursor; `F` frames; a scene shown for the first time is framed. Added: **trackpad gestures**
(two-finger pan, pinch zoom, `⌥` two-finger orbit), arrow keys nudge the selection by the snap step (`⇧` ×10), `Home`
frames all, bookmarks as above.

### 9.4 Selection

Click picks (ID-buffer, S5: 44 ms median); `Ctrl`/`Shift` adds; the sky deselects; locked entities are click-through.
**Marquee** (bead `aea`): drag on empty space draws a box and selects what is **inside** (`⌥` = touching), `Shift` adds,
`Ctrl` toggles. **Pick through**: `⌥`-click cycles through what is under the cursor (nearest first). Double-click an entity
frames it. A click on an instance selects the instance; `Enter` or double-click on its prefab glyph **enters** it (opens
the prefab tab). Selected meshes get the outline hull (S5).

### 9.5 Drop to place

Assets dragged here place things (§8.7). The drop shows a **ghost** at the hit point, snapped when snap is on; `Esc`
cancels; one undo step *Place Crystal Pedestal*. A prefab dropped with `⌥` held is placed as a child of the entity under the
cursor.

### 9.6 The Game view and the Scene / Game relation

The Game tab is the project's window onto the running game (§5.5). Relation, in one table:

| | Scene view | Game view |
|---|---|---|
| What it renders | the **Edit World** (the document) with the editor camera, grid, gizmos, outlines | the **running game** with the game's own camera |
| Needs the game | never | always |
| Editing | selection, gizmos, drops, all of Details | Select mode picks; **live edits** only through Details and the Running-world Scene view |
| While the game runs | still the document (banner), or Source = Running world (S13b) | the game |
| Both visible | **Split right**: the Game tab dragged beside a Scene tab (SH5); or the *Maximise on Play* setting off. Place objects in the scene while watching them react in the game | |

*Play on Play* options (Settings ▸ Play): *Focus the Game tab when the game links* (default on, unless you switched tab
meanwhile), *Maximise Game view on Play* (off), *Clear Console on Play* (on), *Save before Play* (§4.1).

### 9.7 States

| State | |
|---|---|
| **Loading** | the grid and a spinner while shaders compile (a cold start takes long, S5) |
| Empty scene | the grid and a hint card (*Drag a prefab or model here · or Create ▸ Cube*); [`22_empty.png`](img/layout/22_empty.png) |
| A scene that does not parse | the last good scene and a banner (S4) |
| No scene open (a Text tab is active) | the text; the scene tab is one click away |
| The pick pass compiling | the first click after a cold start can take as long as the shaders do (S5), with a spinner on the cursor |
| Locked screen / no surface | the viewport does not render and draws no frame (the loop sleeps) |

### 9.8 Gap vs today (viewport)

| Capability | Today | Designed |
|---|---|---|
| Camera, picking, outline, gizmos (move, rotate, scale; World/Local; snapping with `Ctrl`; steps), grid, Lit/Unlit/Wire, frame, scene tabs with own camera and selection, one undo step per drag | **Built** (S5) | |
| Toolbar: a bar above the view (tools, space, snap and steps, projection, shading, grid, frame) | **Built** (two nowrap groups) | **SH3 built**: an overlay on the view with `Camera ▾` (projection, FOV, speed), `Lit ▾`, `Overlays ▾` (grid, stats); look-through, bookmarks, the other overlays **New** |
| Marquee, pick-through, view cube, bounds and collider overlays, camera bookmarks, surface and vertex snapping, pivot modes, debug view modes | none (bead `aea`) | **New** |
| Drop assets to place | none (bead `yiv`) | **New** |
| Details shows live values during a drag | no (bead `sk2`) | **New** |
| Particles and animated materials advance | no (the loop sleeps; bead `juo`) | a *Realtime* toggle **New** |
| Camera per scene saved | no (bead `9td`) | `session.ron` **New** |
| Game tab (card, input capture) | **Built** (SH3, S13: the picture, input is forwarded) | Select mode, the toolbar's Pause / Step / time scale / Mute, IOSurface (`prism-studio-nq1.28`) **New** |
| Source menu, Running-world view | none | S13, S13b **New** |
| Tab strip: dirty dot, close, reorder | **Built** (document tabs, in the project bar's tab row) | pinned Game **Built** (SH3); split, drag between groups (SH5) **Partly** |

**Prism asks:** none for the Scene view (it is the Studio's own Edit World). The preview rig for rendered thumbnails is the
S6 `MaterialPreview` (a Prism service, §2.3 `PreviewService`).

---

## 10. The bottom dock

Tabs: **Console · Build output · Problems · Profiler**. Single instance each. Under the centre only. Collapses to its tab
bar. Each tab can be **maximised** (`Shift+Space`) and **moved to another group** (SH5). There is **no Live tab** (§5): the
running world is the Hierarchy and Details.

### 10.1 Common behaviour

A tab shows a badge (counts) or a state glyph (spinner while a build runs, a dot while linked); a click on a tab of a
collapsed dock expands it. Every list is **virtual** and **rebuilt at most five times a second**; lines are selectable
(`⌘C` copies the selection, `⌘A` all), searchable and **click to source**: a line that names a project file
(`src/logic.rs:12:5`, `script=game.gobo:17`, a diagnostic's primary span) opens the file at that line in the Text view
(built); `⌘`-click opens it in the external editor; a path outside the project (`/rustc/…`) is not a link.

### 10.2 Build output

[`09_building.png`](img/layout/09_building.png), [`10_build-failed.png`](img/layout/10_build-failed.png). One list for
Cargo's two streams and the diagnostics, in order.

* **Header**: progress (count, bar, percent, elapsed, `~50 s left`), a filter *All / Warnings / Errors*, **Cancel** while it
  runs (`⌘.`), *Build*, *Clear*, *Copy all*, *Wrap*.
* **The total.** `done = compiler-artifact + build-script-executed`, `total = units in the unit graph` taken just before the
  build (`cargo build --unit-graph` with `RUSTC_BOOTSTRAP=1`, used **only for that query**, 0.2 s for 511 units). Fallbacks
  in order: the previous build's total for the same key (profile, features, `Cargo.lock` hash, kept in `.prism/`), then an
  animated bar with just the count. `Compiling bevy_pbr 312/540`. **Time left** only when a previous build of the same key
  exists, as `~50 s` (units are not equal). Keep `--message-format=json-diagnostic-rendered-ansi`: each diagnostic arrives
  as JSON and carries its `rendered` text. (Measured in the phase-1 pass; see `studio.md` "Build progress".)
* **Rendering.** A diagnostic prints its `rendered` text; ANSI becomes styled spans in the theme's tokens (Compiling green,
  warning yellow, error red, `-->` and line numbers blue); **a diagnostic row is a block** (the code frame) you can fold; the
  primary `file:line:col` is a link.
* **Navigation**: `F8` / `⇧F8` next and previous diagnostic (jumps to the source), `⌘↑` / `⌘↓` in the list.
* **States**: idle (*No build yet* and a *Build* button), running, ok (`✓ Build ok · 3.2 s`), warnings, **failed**
  (the first error selected, the list scrolled to it), cancelled.

### 10.3 Console

The game's **structured events** (level, target, place), its **raw stdout and stderr** (stderr = warning, `panicked at` =
error) and the **Studio's own notes**. Built (S7): chips per level, *Game* and *Studio*, search, Pause, Clear, the last 20,000
kept, click to source. Designed additions:

| Feature | Behaviour |
|---|---|
| **Collapse duplicates** | an identical consecutive message becomes one row with `×7`; a toggle in the toolbar; the first and last time on hover |
| **Detail pane** | select a row: a split under the list shows the full message, the fields (target, thread), the place as a link, and the **backtrace** of an error; `⌘⏎` opens the file |
| **Filters** | a target menu (`bevy_render`, `volley::logic`, `gobo`) with checkboxes and *Hide this target*, a level menu with a minimum level, *regex* in the search (`/…/`), `⌘F` focuses it |
| **Sessions** | a `Session ▾` menu: *Current*, *Previous (14:02)*: the Console keeps the last session after Stop so you can read a crash |
| **Clear on Play** | on by default (a setting) |
| **Timestamps** | `+12.345` since start (built), or wall clock |
| **Copy** | selection, or all that passes the filter, as text |
| **Error pause** | later: pause the game on the first error (needs `play.control`) |
| **Input line** | S12: a REPL line at the bottom bound to a VM (Edit World or the running game) |

States: *Nothing yet. Play to see the game's output.* (empty); the last session dimmed *game not running · showing the last
session* (built text); live (follows the end; a scroll up pauses, as Pause); *no link* (stdout and stderr only, with a
banner).

### 10.4 Problems

The **Studio's own list**, one place for everything wrong: build diagnostics (errors and warnings, with spans), **asset
and data problems** (S9: `data/out-of-range`, `data/parent-missing`…), **scene problems** (orphaned overrides, missing
prefabs, components that did not fit), shader and pipeline errors from Prism's panels (`ProblemSink`), Gobo diagnostics
(S11), and live link warnings. Grouped by file or by severity (a toggle); filters *Errors, Warnings, Assets, Scenes, Build,
Shaders*; a search. **Each row's click goes to the place**: a Rust span opens the Text view at the line, a data problem opens
the Data tab at the field, a scene problem selects the entity, a shader error opens the Material tab. Where a fix is
known the row has a button: *Revert to range*, *Clean up orphans*, *Remove parent*. Counts feed the tab badge and the
status bar. Warnings are shown (today only errors reach Prism's page; severity is the ask).

### 10.5 Profiler

Replaces the phase-1 Live tab. The **profiler strip** of S7 (fps, mean, p95 and max frame ms over 120 frames, entities, a
60-sample sparkline, asked only while a Studio watches) grows into a tab: a frame-time graph (last 10 s), fps, p95, entity
count, draw calls and **GPU jobs** when `PrismTimings` is available (S16), script fuel per behaviour (S12/S16), a *Pause
sampling* button. In edit mode it shows the last run (dimmed) or *Not running*. Flame views and frame capture are S16.

### 10.6 Which tab is open

| Event | Tab |
|---|---|
| Play, build taking over 1.5 s | **Build output** (the previous tab is remembered) |
| Game links | back to the remembered tab **unless you chose another meanwhile** |
| Build failed | Build output, first error selected; Problems badge |
| Game crashes | Console, the panic line selected, detail pane open |
| Breakpoint hit (S12) | Debugger (a contextual tab that appears) |
| A hot-reload failure (`✗ the game rejected …`) | nothing opens; a toast with *Show* |
| Never | a tab you clicked is never changed by an event |

### 10.7 Slots for later

| Tab | Session | Appears |
|---|---|---|
| **Debugger** (call stack with suspended tasks, locals, watch, breakpoints list, step controls) | S12 | on a debug session, closable; the script editor shows the current line |
| **REPL** | S12 | the Console's input line, with a VM picker |
| **Tests** (the checks and `@test` runner, goldens approve) | S12 / S15 | a tab; results link to the source |
| **Output** for tools (LSP log) | S11 | a channel of the Console (`Studio` source) |

The strip scrolls and shows an overflow menu when tabs do not fit.

### 10.8 Gap vs today (bottom dock)

| Capability | Today | Designed |
|---|---|---|
| Console: events, raw output, Studio notes, level chips, Game / Studio, search, Pause, Clear, click to source, 20,000 kept, profiler strip | **Built** (S7), a **page in the zone** | a bottom tab; duplicates, detail pane, sessions, target filter **New** |
| Build: Build, Check, Cancel, command line, every diagnostic with `file:line:col`, last output | **SH2 built**: a bottom tab with progress, rendered ANSI, folding, filter, `F8`, clickable `file:line:col` | virtual list, Clear / Copy / Wrap, scroll to selection **Partly** |
| Build progress and a total | **SH2 built**: total from the unit graph, else the previous total (`.prism/build_totals.json`), count, percent, time left | the status bar's thin bar (Prism ask) **Partly** |
| Problems | **Prism's page** over `ErrorLog` (errors only) | the Studio's list with severity, grouping, fixes **New** |
| Live | **Built** (S7), a page | **removed** (folded into Hierarchy and Details) |
| Profiler | the strip at the top of the Console | a tab **Partly** |
| Collapse, maximise, move | the drawer is Prism's, three fixed tabs | **New** |
| Debugger, REPL, Tests tabs; breakpoints in the script gutter; reload report | **S12 built**: bottom tabs (DAP client to a game that opts in, a REPL line, `@test` runner with links), gutter dots and stopped band, the report in the toast and the Debugger's *Reloads* | the Play group's step controls, the VM picker, expandable variables, goldens approval (S15) |

**Prism asks:** `ProblemSink` with severity and removal by owner (§14); nothing else.

---

## 11. Prism-hosted editors and the script editor

### 11.1 Hosted editors (S6) in the new layout

Materials, Nodes, VFX, Compute, Textures, Buffers, Errors are **Prism panels** (§2) hosted as tabs. What the author sees:

| Editor | Document | Opens in | Beside the Scene view? | Notes |
|---|---|---|---|---|
| Materials | `.mat.ron` (`shader:` or `graph:`) | right dock tab *Material •* | the viewport stays | dirty dot on the tab; the strip says which document and whether the asset loaded (S6) |
| Nodes (shader graph) | `.pgraph` | Docs group **split right** of the Scene view | yes | the workspace's blackboard and drawer are inside the panel; *Overlay* mode over the scene exists only in the standalone host |
| VFX | `.vfx.ron` | the same | yes | the timeline wants width |
| Data (Studio's own view) | `.data.ron` | right dock tab *Data* | | rows reuse Details' |
| Compute, Buffers, Textures | no document: tools over the Edit World or the running game | the right dock, or the bottom dock when the user moves them | | Textures is also the *Texture viewer* of §8.6 |
| Text (RON in Text view, `.wesl`, `.rs`) | the document | Docs group | | |

**Hosted document lifecycle (S6, unchanged):** the document is the truth; the panel edits the asset and the bridge
commits after 150 ms of quiet as one undo step; an external change reloads a clean document and prompts on a dirty one.
**What the new host adds:** a hosted panel's `Dirty` and `Title` events become the tab's dot and text; `OpenAsset` events
(a material's *texture* link) route through the dock; closing the tab flushes the commit first.

### 11.2 The script editor (S11) and the debugger (S12)

| Piece | Placement |
|---|---|
| **Script editor** (a `.gobo` document: highlighting, completion, diagnostics, hover, go to definition) | a **Docs group tab**, replacing the stage; the Scene tab stays one click away; *Split right* puts the Scene view beside it |
| **Exports preview** ("what Details will show for this behaviour", regenerated as you type) | the right dock's Details while the script tab is active (Script Details), as in `mockups/script_editor.html` |
| **Behaviour section** on an entity | a section in Details like any component, generated from the type table, with *Edit script* (opens the tab at the declaration) and a read-only *runtime state* fold in play mode |
| **Add behaviour** | the Add Component picker's *Scripts* category (§7.4) |
| **Diagnostics** | gutter marks, squiggles, the Problems list |
| **Debugger** | breakpoints in the gutter (click), a **Debugger** bottom tab (call stack with suspended coroutines, locals, watch, breakpoints), step controls in the top bar's Play group (Step in / over / out replace Step while paused at a breakpoint); on a hit the script tab comes to the front and the Game view shows the frozen frame with *Paused at game.gobo:17* |
| **REPL** | the Console's input line (§10.3) |
| **Hot reload** | the status bar and a toast: `✓ scripts/ship.gobo reloaded in the game (394 ms)` (built, S7); the reload **report** (tasks restarted, fields migrated) in the toast's detail (S12) |

### 11.3 Gap vs today

Hosted: Materials and the graph workspace **exercised**, VFX wired and not exercised, Compute and Problems are Prism pages
(S6); all **live in the zone**, and the workspace covers the left half. Script editor (S11), debugger, REPL, test runner and reload report (S12) are built (see the S11 and S12 Deviations); the debugger is verified against a Gobo VM thread, not yet against a game that opts in.

**Prism asks:** the panel contract (§2.3), the Nodes workspace in a rect (P4), and the VFX fixture (S6 leftover).

### 11.4 The code editor (I4)

The script editor is a real code editor for Gobo and WESL (`crates/prism_studio/src/code`: `keys`, `render`, `popups`;
the text model, `prism_studio_core::editor`, is pure and tested without a window). It replaces the field-and-overlay
editor of S11: a focusable view that draws only the visible rows (one `Text` with a colour run per token, rectangle
layers for selection, current line, find hits, bracket pair, squiggles and carets), a gutter (numbers, breakpoints,
the stopped line, diagnostic marks, fold chevrons), scrollbars, a breadcrumb, a find bar and the diagnostics list. The
state of a document (carets, scroll, folds, find, outline) lives in the `Editors` resource by path, so a tab comes back
as it was left. Edits go to the document (`type_text` for typing, `replace_text` for one-step commands); undo and redo
are the document's. A change the editor did not make (undo, reload) moves the carets across the difference.

**All language work is on the worker** (`ScriptService`): completion, signature, hover, definition, references,
rename, outline, quick fixes and the WESL report are queries on their own slots; the main thread draws the last answer
and drops one for text that moved on. The text reaches the worker *before* a query that follows an edit (`push_text`).
The project search reads the files on its own thread. **Budget:** a keystroke's frame is 5.4 ms p50 / 6.5 ms p95 with
the completion list open and every analysis made 500 ms slow (`check/i4.rs`; the bar is 16 ms).

| Keys | |
|---|---|
| `Ctrl+Space`, typing, `.`, `::`, `@` | completion (identifiers, members, module paths, keywords, Studio snippets; fuzzy; doc preview; `Tab`/`Enter` accept, `Esc` closes) |
| `Cmd+Shift+Space` · `(` `,` | signature help |
| hover (pause) | the signature and docs, or the diagnostic under the pointer |
| `F12` · `Cmd+click` · `Shift+F12` · `F2` | go to definition (opens the other file) · references (a list) · rename (all files) |
| `Cmd+.` | quick fixes and refactors at the caret |
| `Cmd+Shift+O` · `Cmd+P` · `Ctrl+G` · `Cmd+Shift+F` | outline · open any project file · go to line[:col] · search the project |
| `Cmd+F` · `Cmd+Opt+F` · `F3` / `Cmd+G` | find (regex, case, whole word) · replace · next/previous |
| `Cmd+/` · `Cmd+]` `Cmd+[` · `Alt+Up/Down` · `Shift+Alt+Up/Down` · `Cmd+Shift+K` | comment · indent / outdent · move lines · duplicate lines · delete lines |
| `Cmd+D` · `Cmd+Shift+L` · `Opt+click` | next occurrence · all occurrences · add a caret |
| `Cmd+Opt+[` `]` · gutter chevrons | fold / unfold |
| auto | closing brackets and quotes (typing over them), indent after `{`, bracket pair highlight |

**WESL/WGSL:** highlighting by role (Prism's `import` syntax, builtins, `shard::params`), the outline, completion
(keywords, builtin types and functions, imported modules' functions, the material's `params`), toggle comment, and
diagnostics through `wesl`/`naga` **on save** (mapped to the line). **Deviations / not built:** `wgsl-analyzer` is not
on this machine's PATH: the editor detects it and says in the status line which support is on, but there is no LSP
bridge (nothing to test it against); there is no hover, definition or references for WESL (Gobo's service does not
serve shaders; Studio-side lexical versions are a follow-up); no minimap, no split view of one file, no sticky scroll,
no column (box) selection, no snippets with tab stops (a snippet places the caret, not a chain of stops); semantic
colours need an analysis (a lexical pass colours the text while it is typing, and the colours of the last analysis are
shifted over the edit). Copy and paste use the system clipboard (checked, the user's clipboard is put back).

**Every text file (the same theme table).** The editor opens each text the Studio shows and picks the highlighter by
extension: `.gobo` and `.wesl`/`.wgsl` (language service), `.ron` (every `*.ron`: scenes, materials, data, graphs, UI,
styles, input, `catalog.ron`, `layout.ron`), `.toml` (`Prism.toml`, `Cargo.toml`), `.json` (`.prism/schema/*.json`) and
`.md`. They are lexed in `prism_studio_core::text_lang` (a lexical pass, no worker needed) into the same
`TokenClass` set; `highlight::color` is still the only table (added: `Link`, `Heading`, `Emphasis`, `Code`). RON: struct
and enum names, field keys, strings, numbers, `true`/`false`, `Some`/`None`, tuples and comments each have a colour;
a string that is an asset path (`"prefabs/ship.prefab.ron"`) is a **Link** and Cmd+click (or F12) opens that file
(resolved against the assets folder, the project root and the file's folder); a quoted key that is a type path
(`"ship::Ship"`) is a **Type**. A file above 256 KB gets no whole-text pass: its visible rows are lexed on the fly
(Volley's schema is 1.1 MB). A check per file type asserts that no word falls back to the plain colour.

---

## 12. Keyboard shortcuts

`⌘` is `Cmd` (macOS) or `Ctrl`; `⌃` is the Control key on macOS. **Built** = exists today (`studio.md` "Commands", "Pages", S3 to S5);
everything else is designed. A key that applies "in a panel" works when that panel has focus and **no text field is
focused**. The table is generated from the command table (§4.3) in the *Keyboard Shortcuts* sheet (`⌘/`).

| Scope | Key | Command | |
|---|---|---|---|
| Global | `⌘K` | Palette | built (shell) |
| | `⌘P` | Quick open asset (`#` mode) | |
| | `⌘O` / `⇧⌘N` | Open / New project | built |
| | `⌘S` / `⌥⌘S` / `⌘W` | Save / Save all / Close tab | built |
| | `⌘Z` / `⇧⌘Z` | Undo / Redo (document, or project stack when Assets has focus) | built |
| | `⌘,` | Settings | built |
| | `⌘/` | Keyboard Shortcuts | |
| | `⌘I` | Import assets | |
| Build and Play | `⌘B` / `⇧⌘B` / `⌘.` | Build / Check / Cancel | built |
| | `⌘R` | Play, or Stop when something runs | built |
| | `⇧⌘R` | Restart | built |
| | `⇧⌘P` / `⌥⌘P` | Pause / Step | |
| | `F8` / `⇧F8` | next / previous diagnostic | |
| Layout | `⌥⌘1` `⌥⌘2` `⌥⌘3` | left / bottom / right dock | |
| | `⌥⌘0` | Focus mode | |
| | `⇧Space` | Maximise the panel under the pointer | |
| Focus a panel | `⌃⇧H` `⌃⇧A` `⌃⇧I` | Hierarchy / Assets / Details | `H`, `A` built |
| | `⌃⇧C` `⌃⇧B` `⌃⇧E` `⌃⇧F` | Console / Build output / Problems / Profiler | `C`, `B` built |
| | `⌃⇧D` `⌃⇧G` `⌃⇧S` | History / Game / Scene | `D` built; `⌃⇧L` (Live) is retired |
| Hierarchy | `F2` `⌘D` `⌫` | rename / duplicate / delete | built |
| | `⌘C` `⌘X` `⌘V` `⇧⌘V` | copy / cut / paste / paste as child | |
| | `⌘G` / `⇧⌘G` | group / ungroup | |
| | `⌘A` `Esc` `⌘↑` `⌘↓` | select all / none / parent / children | |
| | `H` `⌥L` `⇧H` | hide / lock / isolate | |
| | `←` `→` `↑` `↓`, `⌥`-click chevron | fold, move, whole subtree | |
| | `/` or `⌘F` | focus the filter | `/` built |
| Details | `⌘C` `⌘V` on a field | copy / paste value | |
| | `⏎` / `Esc` | commit / cancel an edit | built |
| | `↑` `↓` in a number | step; `⇧` ×10, `⌥` ×0.1 | |
| Assets | `F2` `⌫` `⏎` | rename / delete / open | built |
| | `Space` | Quick Look | |
| | `⌘D` `⌘X` `⌘V` | duplicate / cut / paste | |
| | `⌥⌘R` | reveal in Finder | |
| | `/` | focus the search | built |
| Viewport | `Q` `W` `E` `R` | select / move / rotate / scale | built |
| | `F` / `⇧F` | frame selection / all | built |
| | right mouse + `WASD` `Q` `E` | fly | built |
| | `⌥` + left, middle, scroll | orbit, pan, zoom | built |
| | `1`..`9` / `⇧1`..`9` | recall / save a camera bookmark (the view has focus) | |
| | `Ctrl` while dragging | flip snapping | built |
| | `Esc` while dragging | cancel the gizmo drag | built |
| Bottom dock | `⌘F` | focus the filter | |
| | `⌘⏎` | open the selected line's file | |
| Dock | `⌘⌥←` `⌘⌥→` / `⌃Tab` | previous / next tab of the group | |

Rules that avoid conflicts: the Prism shell's `Ctrl+1..7` group keys disappear with the shell (stage 2); bookmarks use plain
digits so they do not collide with them; `H` for hide is a plain key (macOS keeps `⌘H` for hide-application); `Space` and
`⇧Space` act only outside text fields. A user key map (a `keys.ron`, the command table's ids) is a later session.

---

## 13. The six open questions of phase 1, answered

Under the model of §1 and §2: the Studio owns the shell and the dock tree.

| # | Question | Recommendation | Why |
|---|---|---|---|
| **1** | Hierarchy and Assets **split on the left**, or Assets along the **bottom**? | **Split on the left by default; the bottom is a preset** (*Assets bottom*, and anything a user drags once SH5 lands). Assets has two form factors (§8.1) so it works in both | At 312 px the left dock gives Assets a usable list, keeps the Console visible while you work, and matches Godot's FileSystem. Unity's bottom Project gives a wider grid but takes the Console's place and the assets you drag then travel far from the Hierarchy. With a dock tree this stops being a decision: it is a default and a preset |
| **2** | View modes in the **top bar** or the **viewport's toolbar**? | **The viewport toolbar** (`Lit ▾`, `Overlays ▾`, `Camera ▾`) | They are the view's: S5 keeps one mode per scene tab, the Game view has none, and Unity, Godot and Unreal all put them there. The top bar keeps what is global (project, Play, docks, `⌘K`), and a narrow window loses nothing |
| **3** | Material and data in the **right dock** or always a **centre tab**? | **Right dock** for column-shaped editors (Material, Data, asset Details); **centre, beside the Scene view** for canvas-shaped ones (Nodes, VFX). Anything can be dragged elsewhere once SH5 lands | Prism's Materials panel is built for a 360 to 520 px column and you tune a material **looking at the scene**; a canvas needs width. A hosted editor's tab carries its own dirty dot, so nothing is lost by not being in the centre strip |
| **4** | Bottom dock under the **centre only** or the **full width**? | **Under the centre only** | Hierarchy, Assets and Details keep their full height (you read them while selecting; the Console is read while looking at the viewport). A long Console line is solved by *Maximise* (`⇧Space`), not by width. The full-width variant is a one-node change in the tree (a preset), so it is not foreclosed |
| **5** | Full-width top bar needs a Prism **inset**: wait, or ship as it fits? | **Neither: no Prism inset.** The Studio owns the root, so the bar is full width by construction | Stage 1 reparents the shell's zone row into the right dock (or, if the shell resists, ships the bar left of the zone for one stage); from stage 2 the zone is gone. The earlier ask 1 (insets) and asks 3 to 6 (compact chrome, drawer tabs, status progress item, hide the zone) are all withdrawn (§14) |
| **6** | Is a **dock tree** wanted, or are fixed docks enough? | **Wanted, and Studio-owned**, in two steps: the persisted layout is a **tree from SH1** with presets, and drag-to-redock lands in **SH5**. Floating windows and a second monitor are later (P7/stage 4) | It stops being Prism's three-session U13 and becomes a Studio component that hosts Studio and Prism panels alike; it removes special cases (`pin viewport`, `Assets bottom`, `full-width bottom`) because each is a tree. Cost: about 3 agent-days for redocking on top of the tree. Fixed docks alone would need each of those as a feature |

---

## 14. What Prism has to change (concrete asks, sized)

Everything the Studio needs from Prism, as sessions that can be scheduled in the Prism repository. **None is needed for
stage 1** (SH1 to SH3 run on today's Prism). Sizes: **S** 1.5, **M** 3, **L** 5 agent-days.

| ID | Ask | Content | Size | Needed by | Replaces |
|---|---|---|---|---|---|
| **P0** | Spike: host one panel without the shell | Build the Materials panel into a container node the Studio makes, with `ShellEntities` absent; list what breaks (`InspectorUi.panel`, `PageSkeleton`, singleton resources, toasts, status, `HostHistory`); verdict GO / GO with changes | **S** | before P2 | |
| **P1** | `prism_ui`: extract the kit | Move `theme`, `fonts`, `widgets` (kit, node canvas, controls, colour picker, curve and gradient editors, texture view, virtual table, tree) into their own crate or feature, with `prism_inspector` re-exporting so nothing breaks; remove every `crate::shell` reference from the widgets (toast card as a widget, placement by the host); add an anchored **popover** (dismiss, focus trap) for the colour popover and asset picker | **M** | stage 2, and D1 | |
| **P2** | The panel contract | `PanelSpec`, `PanelRegistry`, `PanelCtx`, `PanelMsg`, `PanelEvent`, `StateCodec`, `CommandSpec`; the services `UndoHost` (`HostHistory` generalised), `ProblemSink` (**severity and remove-by-owner**, replacing `ErrorLog`'s push and clear), `Notify`, `CommandSink`, `ThemeProvider` (a path for the prefs), `PreviewService`; the **fake host** and a harness every panel test can use; `panel_visible` run condition | **L** | stage 2 | asks 4, 5 of phase 1 |
| **P3** | Port the form panels | Materials, Textures, Buffers, Errors, Compute, Particles, VFX to the contract as **singletons** with a host-made container: read their rect, drop the `InspectorUi` "current page" assumption, publish title, badge and dirty through events, register commands; one test per panel against the fake host | **L** | stage 2 | |
| **P4** | The Nodes workspace in a rect | `panels/nodes/workspace.rs` (a root "left of the zone") becomes a panel filling its container; blackboard, drawer and the canvas split inside it; *Overlay* mode and the *peek* key stay for the standalone host only; the minimap and previews size from the rect | **M** | stage 2 | ask 2 of phase 1 |
| **P5** | Prism's shell as a host | `prism_inspector`'s zone, tabs, drawer, status bar, palette, settings and `F12` reimplemented on the contract (the page registry becomes an adapter); its existing suite passes unchanged; the standalone inspector is the second host | **M** | stage 2 (guards the standalone) | |
| **P6** | Small service asks | hot-reload signals for Prism's asset types (`nq1.75`: material, shader, graph, effect), `DynamicMaterial3d: Reflect` on Prism **main**, `#[instance]` marked in the schema dump (`.93`), `prism_inspector_core::fuzzy` stays public, a typed `ErrorLog` removal if P2 is late | **S** | D1, S10 | S8, S9, Volley asks |
| **P7** | Multi-instance panels | per-instance panel state as components instead of resources (two Materials tabs, two graphs), floating windows | **M** | stage 4, optional | |

**Totals:** P0 to P6 = **22 agent-days** (P0 1.5, P1 3, P2 5, P3 5, P4 3, P5 3, P6 1.5); with P7, 25.

**Withdrawn from phase 1** (no longer needed because the Studio owns the shell): `ShellInsets`, compact zone chrome, host drawer
tabs, `StatusItem::progress` and the viewport-items profile, `ShellLayout.zone_visible`, and Prism's U13 dock tree.

**What stays Prism's** (and is not an ask): the panels' models in `prism_inspector_core`, the kit, the nine panels, the
standalone inspector.

**Studio-repository asks** (not Prism's): `prism_slp` and `prism_studio_link` additions of §5.9; the game-side origin component
in `prism_scene::spawn`; the schema dump consumer (beads `.67`, `.71`) which D1's *Game types* depends on.

---

## 15. Implementation plan

One Studio agent at a time (the author's rule); Prism sessions are in the Prism repository (§14) and are listed so they can be
scheduled; the author decides whether any runs beside a Studio session (§17 question 1). Each Studio session keeps the
scripted check green (it opens pages by id today and must open panels by `dock.open` from SH1), adds layout and
behaviour checks, and ends with the pictures taken on an unlocked screen (the S6 to S9 notes on locked screens).

### 15.1 Sessions

| ID | Content | Depends on | Size |
|---|---|---|---|
| **SH1 Shell frame** | `prism_studio::dock`: `DockTree` model and `layout.ron` (a tree from the start), splitters, tab strips (reorder inside a group), hide, show, maximise, focus mode, presets; the Studio root owns the window; Hierarchy and Assets (responsive body) in the left dock, Details out of the Hierarchy page into the right dock, Console, Build output, Problems and Profiler in the bottom dock (Live removed from the bottom; the Live page stays until PM1); the shell's zone reparented into the right dock (first task; fallback in §2.7); `dock.open` replaces `show_page`; page keys become focus keys; `session.ron` for tabs and fold state | | **L** |
| **SH2 Top bar, menus, Play chrome, Build output** | the full-width top bar with the menu tree of §4.2 over one command table, the Play group and state chip with every state of §4.1, *Save before Play*, build **total** by the unit graph and the status text (`HostStatus` item until stage 2), Build output with rendered ANSI, folding and F8, the failure flow and *Play last good build*, toasts and sheets of §4.5, the Console additions of §10.3 | SH1 | **L** |
| **SH3 Stage** | the pinned **Game** tab with its card, the scene tab actions, the viewport toolbar as an overlay with `Camera ▾`, `Lit ▾`, `Overlays ▾`, **Scene Details** with nothing selected, the rule *canvas opens beside the Scene view* (split of the centre), the stage banners | SH1 | **M** |
| **PM1 Play mode** | editor-wide binding: the **Hierarchy source** (running world, diff stream), Details bound to the running entity with live values and live edits, selection mapping on Play and Stop, the tint and the pills, the `Source ▾` menu, protocol and game side of §5.9 (`world.watch`, `entity.watch`, origin), the **change set data** (volatile until S10: Stop discards and says so), the Live page removed | SH1, SH3 | **L** |
| **S13 Embedded game view** (**built**, see its Deviations; left: Select mode, `play.control`, IOSurface) | shared surface or frame stream, input forwarding, the Game toolbar, Select mode, `play.control` (Pause, Step, time scale), Pause and Step buttons | PM1, S0(d) | **L** |
| **S13b Running-world Scene view** | an editor camera inside the game, rendered into a second surface; Source = Running world; gizmos as live `Transform` edits; `prism.pick` | S13 | **M** |
| **D1 Details II** (**built in part**, see its Deviations) | everything of §7 not built: Enabled, the component menu, reorder, copy and paste with the clipboard, multi-edit with mixed values, the **Add Component** picker with categories and recents, the colour popover, the asset field with picker and drop, entity references, lists and maps, asset Details per kind, the History tab | SH1; P1 popover helps; the schema dump for game types | **L** |
| **H1 Hierarchy II and typed drag and drop** (**built in part**, see its Deviations) | inline rename, copy, cut, paste, group, ungroup, Unpack, Prefab from selection, the full Create menu, filters and tokens, paint toggles, isolate; the shared `DragPayload`; drops from Assets into Hierarchy, Scene view and Details; marquee; camera bookmarks | SH1, SH3 | **L** |
| **A1 Assets II** | responsive layout, the full Create menu, **import from Finder** with conflicts, filters (unused, dirty, problems), sort, thumbnail size, Quick Look, duplicate, cut and paste, find references, rendered thumbnails (`.53`) | SH1 | **L** |
| **S11 Script integration I** (proposal) | the `.gobo` kind, the script editor tab, the exports in Details, *Scripts* in the picker | D1 | **M** |
| **S12 Script integration II** (proposal) | the reload report, Debugger and REPL tabs, the test runner | S11 | **L** |
| **S10 Undo, history, recovery** (proposal) | the History panel's three lists, `.prism/history`, **Keep / Discard** UI over PM1's change set, the Stop sheet, `prism.asset.patch` | PM1, S8 | **M** |
| **SH4 Retire the zone** | stage 2: Prism panels hosted as tabs, the Studio's own status bar, palette, settings, toasts and History routing; `InspectorPlugin` not added; the Nodes workspace in the centre; remove `layout_root`, `HostStatus`, `HostHistory`, `ToastPlacement` uses | SH1, **P1 to P5** | **M** |
| **SH5 Dock interactions** | drag a tab to redock with drop zones, tab context menu (*Move to…*), *Save layout as…*, per-project layout, the Game tab beside a Scene tab | SH1 (SH4 for Prism panels) | **M** |

Sizes in agent-days: SH1 5, SH2 5, SH3 3, PM1 5, D1 5, H1 5, A1 5, SH4 3, SH5 3 = **39** new; plus S13 5, S13b 3, S11 3, S12 5,
S10 3 already planned = **19**.

### 15.2 Recommended order

The author's order is *layout → S13 → S11 → S12 → S10*, one at a time. "Layout" is SH1 to SH3 and PM1 (the pieces a layout
needs, and the play-mode binding S13 builds on). The rest of the editor feel (D1, H1, A1) is slotted where it unblocks the
sessions after it; if the author prefers the strict order, D1 H1 A1 simply move to the end.

```
Studio:   SH1 ─ SH2 ─ SH3 ─ PM1 ─ S13 ─ D1 ─ H1 ─ S11 ─ S12 ─ S10 ─ A1 ─ SH4 ─ SH5 ─ S13b
Prism:    P0 (any time, small) ─ P1 ─ P2 ─ P3 ─ P4 ─ P5 ─ P6      (finished before SH4; P6 before D1/S10 if possible)
```

Why: SH1 to SH3 need nothing from Prism and give the layout at once; PM1 makes play mode editor-wide before S13 fills the
Game tab; D1 before S11 because S11 adds sections and categories to Details; H1 before S11 so Volley's and Halflight's
content work (placing, grouping, dropping) is comfortable while Gobo lands; S10 after S12 as stated (until then Stop with live
edits **discards and says so**); A1 and SH5 are polish that can float; SH4 waits for P1 to P5.

### 15.3 What each milestone gives the author

| After | You can |
|---|---|
| SH1 to SH3 | see the Hierarchy, Assets, Details, Console and viewport at once, hide and resize docks, use the menus, press Play and watch the build, open a graph beside the scene |
| PM1 | press Play and see the running world in the Hierarchy, watch and edit values live |
| S13 | play inside the Studio |
| D1, H1, A1 | author comfortably: multi-edit, copy and paste, drag assets in, import from Finder |
| SH4, SH5 | rearrange any panel; Prism's panels are tabs; the standalone inspector still works |

### 15.4 Checks each session adds

Layout round trip (write `layout.ron`, read it, compare the tree); a window smaller than the minimums; hide and show; every
menu entry resolves to a command; every Play state of §4.1 drives the top bar, the status item and the bound panels
(through the fixture game, as S7's check does); drag and drop payload tests (plain Rust); the scripted check opens panels
through `dock.open` and takes the window pictures of §13 on an unlocked screen.

---

## 16. What changed from phase 1 (`studio.md` "Editor layout (proposal)")

| Phase 1 | Pass 2 | Why |
|---|---|---|
| The shell's zone is the right dock for good; Studio panels leave it | The zone is a **temporary leaf** (stage 1); the right dock is Studio-owned from stage 2 | the author's decision: the Studio owns the shell |
| Asks to Prism: insets, compact chrome, drawer tabs, progress item, zone hide, workspace rect | withdrawn but the workspace rect; new asks P0 to P7 (§14) | the dependency is reversed |
| Fixed docks; dock tree is Prism's optional U13 | **Studio-owned dock tree**, tree layout from SH1, redock in SH5 | question 6 |
| View modes in the top bar | in the viewport toolbar | question 2 |
| Bottom dock: Console, Build output, Problems, **Live** | Console, Build output, Problems, **Profiler**; Live removed | the editor-wide play mode: Hierarchy and Details are bound to the running world |
| Top bar ended at the shell's header unless Prism added an inset | full width by construction | question 5 |
| "Pin viewport" toggle | a split of the centre by the placement rule | the dock tree |
| Game in its own window until S13 | the **Game tab** exists from SH3 (a card) so the Scene / Game relation is fixed | the author asked for it now |
| Play did not say what each panel shows | §5.1 table, tint and pills, Keep / Discard | the author's play-mode decision |

---

## 17. Questions left for the author

1. **Sessions and Prism.** May the Prism sessions P0 to P6 (§14) run beside Studio sessions (they are in another repository), or
   strictly one at a time? You deferred U11 and U12; these are different work. Recommendation: P0 now (1.5 days, it decides P2),
   P1 to P6 in parallel with SH2 onwards, finished before SH4.
2. **Order of D1, H1, A1.** Where do they go: before S11 (recommended for D1 and H1) or after S10?
3. **Save before Play.** Default `Save all` (Godot's behaviour; the game reads the disk), `Ask`, or today's `Never` (§4.1)?
4. **Stop with live edits.** Default *Ask* (the sheet), *Keep*, or *Discard* (Unity's silent behaviour)?
5. **Hierarchy binds to the running world on Play**, with the document one menu away (`Source ▾`, §5.3). Is "the editor
   edits the running game by default" what you want, or should the Hierarchy stay on the document and the running world be
   opt-in?
6. **Entity *Enabled*** is the Bevy `Disabled` marker applied to the subtree (§7.1), distinct from the eye. Acceptable, or do
   you want enable and visibility to be one thing?
7. **Menus.** In-window menus as mocked, or the native macOS menu bar (the shell stays in-window elsewhere)?
8. **Game view input.** Capture on click and release with `Esc` (Godot, Unity), or always forward while the pointer is over it?
9. **Play last good build** runs the previous successful executable; is that safe enough for you (a stale binary against
   newer assets), or leave it out?
10. **Pause and Step** need the game to answer `prism.play.control`: a game that links `StudioLink` gets it for free, one
    that does not gets a disabled button. Fine?
11. **Floating windows and a second monitor** (the Console on another screen): wanted soon (then SH5 grows) or later (P7)?
12. **Create placement:** new entities at the edit camera's focus point on the ground (proposed) or at the origin?
