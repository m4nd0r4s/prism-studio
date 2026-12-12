# Prism Studio: the window, the asset browser, the scene model and the viewport (sessions S2 to S5)

The guide to what S2 built (and, from "The asset browser", S3, and from "The scene model", S4): the standalone window (`prism_studio`, binary `prism-studio`), the
document manager and the generic lossless RON document (`prism_doc`). The design is in
[`studio-proposal.md`](studio-proposal.md) §2.4 (undo), §2.8 (what goes wrong), §3.1 (hub), §4.1
(crates) and §4.2 (the v0.8 shell); what differs from it is in "Deviations (S2)" at the end of that
file. The project and the core are in [`project.md`](project.md).

## Running it

```sh
cd ~/dev/.personal/prism-studio
cargo run --release -p prism_studio                  # the hub
cargo run --release -p prism_studio -- ~/dev/halflight   # open a project at start
```

| Variable | Effect |
|---|---|
| `PRISM_STUDIO_CONFIG_DIR` | where per-user state lives (default `~/.config/prism-studio`): `recents.ron`, and `ui.ron` (the shell's layout) |
| `PRISM_UI_PREFS` | the shell's layout file, if you want it elsewhere |
| `PRISM_STUDIO_PRISM_PATH` | a local `bevy_prism` checkout that **New…** writes into the new project's `Cargo.toml` (it is not published yet) |
| `PRISM_STUDIO_CHECK=1` | the scripted check (below) |
| `PRISM_STUDIO_SHOTS=<dir>` | with the check: save the pictures of the report |
| `PRISM_STUDIO_STATS=1` | print start-up, idle-frame and memory numbers and exit |
| `PRISM_STUDIO_BUDGET=1` | generate a project of 5,000 assets (`PRISM_STUDIO_BUDGET_ASSETS` changes it) and measure open, page, search and scroll, then exit |

## What is on screen

```
no project:  the hub: recent projects (per user), Open…, New…
a project:   ┌ project bar: name · path ········ Build: ok in 3.2 s · Build ┬ the v0.8 shell ─────┐
             ├ tabs: rock.mat.ron •  | main.rs                              │ Materials … Problems │
             ├ toolbar: Undo Redo · Values | Text ········ Save             │ Studio ▸ Assets      │
             │ the active document                                           │         Hierarchy    │
             │                                                               │         Build        │
             └───────────────────────────────────────────────────────────────┴ Console ─ status ───┘
```

The window is the v0.8 shell as chrome: its right zone, tabs, header breadcrumb, palette, status bar
and settings are Prism's, unchanged. The Studio's own UI is left of the zone and follows the zone's
width.

**The shell is added by the Studio**, not by `PrismPlugins`: `app()` builds
`PrismPlugins.build().disable::<InspectorPlugin>()` and then adds `InspectorPlugin` itself (the
opt-out pattern of `docs/guide/inspector.md` in Prism), so the Studio decides when the shell
exists. It is closed at the hub and opens with a project.

### Pages

The Studio registers its own pages through the page registry, the same calls Prism's pages use:

```rust
app.register_group(GroupSpec::new("studio", "Studio", Icon::Cube).pillar(Pillar::Tools))
    .register_page(
        Page::new("studio.build", "Build", Group::new("studio"))
            .icon(Icon::Bolt)
            .shortcut("Ctrl+Shift+B")
            .keywords("cargo,compile,errors,diagnostics")
            .body(|world, body| build_page(world, body)),
    );
```

| Page | Key | State |
|---|---|---|
| **Assets** | `Ctrl+Shift+A` | real (S3): the asset browser, see "The asset browser" below |
| **Hierarchy** | `Ctrl+Shift+H` | real (S4): the open scene's entities as a virtual tree, and Details of the selection below it, see "The scene model" below |
| **Build** | `Ctrl+Shift+B` | real: Build, Check, Cancel, the state, the command line, every diagnostic with `file:line:col` (click opens the file at that line in the Text view), the last output when Cargo fails without one |
| Console | `Ctrl+Shift+C` | placeholder for S7 |

The group is the seventh tab (`Ctrl+7`). Its badge is the number of build errors (a dot while a
build runs); the Build breadcrumb shows `ok in 3.2 s`, `2 errors`, `cancelled`. A page's body is
built when the page is shown and again whenever the Studio's `revs.pages` counter moves (a build
event, a file that appeared); leaving the page frees it.

The shell has **no host item for its status bar**, so the build status lives in the project bar
(and the tab badge), not in the status bar. See "Deviations (S2)".

### Commands

Every command is in the palette (`Cmd+K`) and is one `StudioCommand` message:

| Command | Key (`Cmd` on macOS, `Ctrl` elsewhere) |
|---|---|
| Open project… | `Cmd+O` |
| New project… | `Cmd+Shift+N` (the native dialog asks for a name and a place) |
| Close project | |
| Save / Save all | `Cmd+S` / `Cmd+Alt+S` |
| Close document | `Cmd+W` |
| Build project / Check project / Cancel build | `Cmd+B` / `Cmd+Shift+B` / `Cmd+.` |
| Settings | `Cmd+,` (the shell's own settings: density, UI scale, zone width, theme, key map) |
| Open file: *path* | one entry per project file, from the palette |
| Undo / Redo | `Cmd+Z` / `Cmd+Shift+Z`, **on the document** while a Studio page other than Assets is open or the shell is closed, **on the project stack** on the Assets page; on a page of Prism's own they stay the shell's (that page's scope) |

There are no Studio-only settings in S2: the shell's are reused as they are.

## Documents

`prism_studio_core::document` (no UI, no Bevy). A document is one open file keyed by its
project-relative path: RON files are a lossless `prism_doc::RonDoc`, everything else is plain text.

| Situation | Behaviour |
|---|---|
| edit | one undo step per gesture (a drag, a typing session); one line of the file changes; the tab and the window title show `•` |
| undo back to the saved text | the document is clean again (dirty means "text differs from disk") |
| save | atomic write; a file that is not dirty is not touched; save all saves every dirty document |
| close with unsaved changes | asks: Save, Don't save, Cancel |
| quit / close the project with unsaved documents | asks once for all of them |
| file changed on disk, document **clean** | reloads silently, the undo steps are dropped |
| ... and the new text does not parse (half-written save) | keeps its text, says so; a later good write clears it |
| file changed, document **dirty** | prompt: **Keep mine** (the next save overwrites), **Take theirs** (an undo step, so mine can come back), **Decide later** (flagged, cannot be saved until decided). Never a silent overwrite |
| saving when the disk changed and the watcher has not said so yet | refuses and turns it into the same prompt |
| file **deleted** | the document is orphaned (`(deleted)`), keeps its text; Save writes it again |
| file renamed | the document follows it |

Undo is per document (§2.4): `DocUndo`, steps of text edits (`prism_doc::Edit`: `at`, `old`, `new`),
100 steps, gesture coalescing, a reload drops them. The v0.8 `UndoStack` was not reused: it is a
Bevy resource of closures over the `World` keyed by a closed `UndoScope` of inspector objects (see
`undo.rs`); its rules are kept so the History views read the same.

### The generic view

There is no per-kind editor until S3 to S6; the generic one exercises the manager end to end.
A RON file is a tree of fields (**Values**): numbers are the kit's `NumberField` (scrub, type,
reset), `true`/`false` a switch, strings a text field, containers collapse; anything else shows its
text. **Text** shows the file with line numbers (read-only for RON). A plain-text file is a text
field (read-only above 24 KB). `.mat.ron` round-trips through it: reading is byte-identical and a
slider drag changes one line and keeps the comments.

## `prism_doc`

A generic, path-addressed, lossless RON document (promoted from spike (e)); pure Rust.

```rust
let mut doc = RonDoc::parse("// a rock\n(\n    params: ( moss: 0.5 ), // wet\n)\n")?;
let moss: Path = "params/moss".parse()?;          // `@id` for a list item by id, `#3` by index
let edit = doc.set(&moss, "0.9")?;                 // one line changes; the comment stays
doc.apply_edit(&edit.invert())?;                   // undo
doc.set_entry(&"params".parse()?, "uv_scale", "2.0")?;   // add a field: a new line, sibling indent
```

`get`, `get_as`, `entries` (a tree view), `set`, `set_value`, `set_entry`, `push_item`,
`insert_item`, `remove`, `replace_all`, `apply_edit`. Every edit re-parses and is refused if the
text would break; every edit returns the `Edit` that undo is made of. Map keys with escapes,
non-string keys, a comment between a key and its value, `#![enable(..)]`, nested block comments,
named tuples and CRLF are handled and tested. A comment *above* an entry stays when it is removed;
a tuple's length is part of its type, so only `set` edits it.

## Nothing waits inside a system (the hub freeze)

Open… and New… on the hub once **froze the window**: the command system called `rfd`'s blocking
dialog; Bevy ran that system on a worker thread, and on macOS `rfd` does a `dispatch_sync` to the main
thread, which was parked in the same schedule run waiting for that system (a deadlock; `sample` shows
`MultiThreadedExecutor::run` on the main thread and `rfd … run_on_main` → `dispatch_sync_f_slow` on
the worker). Now (`prism_studio::dialogs`):

- the dialog runs on the IO task pool (`rfd::AsyncFileDialog`, a sheet on the window) and answers
  through a channel that `Studio::poll` reads every frame;
- the open or the scaffold of a project runs on a thread too (`Studio::opening`); the hub says
  *Waiting for the file dialog…* / *Opening demo…* and turns Open… and New… off meanwhile;
- `DialogBackend` is the seam: tests and the scripted check use a fake that answers after a delay.

Tests: `crates/prism_studio/tests/hub_flow.rs` drives the real `poll` and `apply_commands` systems
on a real multithreaded schedule with a dialog that stays open (a system that waits for it hangs the
frame and a watchdog fails the test: checked by putting the wait back); the scripted check does
Open… and New… through the seam and has a watchdog that fails the run if the loop stops for 20 s.
Picture: [`img/fix_hub/hub_waiting.png`](img/fix_hub/hub_waiting.png).

## The world-ownership rule

**The Studio's own `World` is the Edit World.** The v0.8 panels read its `Assets` as they are. So
everything the **Studio itself** creates is the editor's, never the game's: it is made through
`EditorAssets` (the handle is marked as it is made) and the entities that carry it are spawned with
`EditorOwned`. Prism's Materials, Textures and Buffers pages, the palette's "go to" entries and the
VFX and Compute pages leave marked things out; marking changes nothing about how the asset works.
`prism_studio::ownership::OwnedAssets<A>` is a system parameter that adds and marks in one call; the
scripted check asserts that the Materials model lists a material of the world and not the one made
through it. (S5's pick proxies, gizmo meshes and viewport image must go through it.)

## The asset browser (session S3)

The `Studio ▸ Assets` page (`Ctrl+Shift+A`) is the project's asset browser. Core in
`prism_studio_core` (`library`, `ops`, `import`, `thumbs`, the session), model in
`prism_studio::browser`, page in `prism_studio::assets_ui`. What differs from the proposal is in
"Deviations (S3)".

```
┌ search ……………………………………………………… [grid | list] ┐   the page is in the shell's zone; the regions
│ All 5  Materials 3  Textures 2  (chips)          │   below rebuild on their own counters, so typing in
│ assets › textures        + Folder  + Material ↶ ↷ │   the search field never rebuilds the field
├ tree ───────┬ content: a virtual grid or list ───┤
│ ▾ assets    │ ▢ ui   ▣ moss.png                  │
│   materials │                                    │
│ ▸ textures  │                                    │
├─────────────┴────────────────────────────────────┤
│ details of the selection: Import settings · Uses · Used by
└───────────────────────────────────────────────────┘
```

| What | How |
|---|---|
| **Library** | `Library` (scan, dependency index, catalog, folders) is loaded by `Session::open` **on a background thread** (the window never waits; the page shows skeleton rows and "Scanning the assets…"). It is kept in memory and refreshed after every change; a refresh reports *what actually differed*. |
| **Views** | A folder shows its folders first and its assets; **grid** (thumbnail, name, kind) or **list** (picture, name, `folder · kind · size`). A folder tree on the left (the chevron opens it, a click goes there). Both lists are **virtual** (below). |
| **Search** | The command palette's matcher, `prism_inspector_core::fuzzy`: the file name is the title, the path the keywords, the kind's name the category, so `tex rock` finds `textures/ui/rock_icon.png`. With a search text or a kind chip on, the content is a **flat result** of every asset under the current folder that matches, best first. |
| **Kind chips** | `All` and one chip per kind in the project, with counts; several on is a union; they combine with the search. |
| **Select** | Click; `Cmd`/`Ctrl` adds or removes; `Shift` takes a range. The details show the selection. |
| **Open** | Double click, `Enter`, or Open: a text asset opens as a document through the S2 manager; a folder is entered. Textures, models and audio have no document: their details (import settings, uses, used by) are the editor. |
| **Create** | `+ Folder` and `+ Material` (a `.mat.ron` from a template, tracked in the catalog) in the current folder, through a name prompt (`Enter` creates, `Esc` cancels, a bad name stays in the prompt with the reason). |
| **Rename** | `F2`, the details or the context menu. The prompt offers the **stem** and keeps the extension (`.mat.ron`), so a rename cannot change what an asset is. |
| **Move** | Drag one or several onto a folder (the tree, a folder cell, a breadcrumb segment). |
| **Delete** | `Delete`/`Backspace`, the details or the menu. Something nobody uses goes at once; something that is used asks first and **lists who uses it** (file and lines). Deleted files go to `.prism/trash` and Undo brings them back. |
| **Dependency view** | The details list **Uses** and **Used by** for the selection (file, line, a dimmed `missing` for a dangling reference); a click selects that asset and goes to its folder. |
| **Import settings** | For a texture: **sRGB** and the **sampler** (Default, Nearest, Linear) of its Bevy `.meta`. |
| **Context menu** | Open, Rename, Delete, Show in Finder (the kit's `ContextMenu` on the cell). |

### Rename and move (bead `prism-studio-nq1.40`)

A rename or a move is **one group on the project stack** (`prism_studio_core::ops`). It is planned
as file-level changes, in this order:

1. the folders that do not exist yet (`MakeDir`);
2. the renames (`Rename`): a file, its Bevy `.meta` beside it, or **a whole folder as one rename**;
3. **every referrer rewritten** (`Write`): the index has the byte span of each reference, so the
   path is spliced in place and **each reference is one line of the file**, comments and layout
   untouched; a referrer that moves too is written at its new place;
4. `catalog.ron`: the moved entries get their new path and **keep their GUID**, an untracked asset
   is tracked now, a referrer's hash is refreshed if it was fresh.

A group runs **all or nothing**: each change checks its precondition just before it is applied (a
`Write` needs the file to still hold what it was planned on, a `Rename` needs the target free), and a
failure inverts what was done. **Undo** runs the inverses in reverse order with the same rule and
redo runs the group again. If someone edited a rewritten file in the meantime the undo is refused with
that file's name, nothing is half undone, and the group is dropped from the stack. Nothing is ever
overwritten: a target that exists is an error.

| Open documents | |
|---|---|
| a document of a file that moved | follows it (a folder rename takes its documents along), still dirty if it was |
| a **clean** document of a file whose references were rewritten | reloads (its undo steps are dropped, as for any change from disk) |
| a **dirty** document of a file the operation would rewrite or delete | the operation is refused and the prompt offers **Save and continue** |
| a clean document of a deleted file | is closed |

The scripted check does this on screen: it renames a texture that two materials use, with one of
them open, and asserts that the material's file differs by **exactly one line**, the second
referrer, the catalog line, the open document, then undoes the whole group with `Cmd+Z`.

### Moves and the watcher

The Studio's own writes come back from the file watcher a debounce later. They are **not reported as
external changes**: `Library::refresh` compares the disk with what the library holds, an operation has
already put its result there, so the echo finds nothing different, and `Session::poll` raises no
event. Documents follow by the same rule (`Documents::follow` has already set their text). A real
change from outside (an editor, `git`, Finder) differs and is reported as `SessionEvent::AssetsChanged`.
Both directions are tests (`crates/prism_studio_core/tests/assets.rs`) and checks in the scripted
check (no prompt, no document with an external change after the whole session).

### Undo: two stacks

The document keeps its own stack (`DocUndo`, S2). The **project stack** (`ProjectUndo`, 100 groups)
holds the group of every operation above and of every import setting. `Cmd+Z` / `Cmd+Shift+Z` act on
the project stack while the Assets page is open and on the active document everywhere else; the page
has ↶ ↷ buttons whose tooltips name the group (`Undo Rename moss.png to lichen.png`). Bead
`prism-studio-nq1.60` tracks one key for both.

### Virtual lists and thumbnails

The content and the tree are scroll areas with a **spacer** as tall as every row would be and a **fixed
pool of cells** (the rows in view plus two). Cell *i* shows the rows whose index is *i* modulo the
pool size, so scrolling moves cells and refills their text, never creates one: the node count
depends on the window, not on the project (320 UI entities for the whole page with 5,000 assets).

A texture's cell shows its **thumbnail**: made by two worker threads, downscaled (never enlarged) to
128 px, cached in `.prism/cache/thumbs/<content hash>-128-v1.png`, then turned into a Bevy image
made through `EditorAssets` (the editor's, not the game's). The key is the **content hash**, so a
rename or a move finds the same thumbnail and an edit makes a new one; changing `thumbs::VERSION`
invalidates them all. Work that scrolled out of view is dropped and the newest request is served
first. Anything else, a texture still waiting, and one that cannot be decoded (`.ktx2`, `.hdr`, `.exr`
have no preview yet) show the kind's icon, with the reason in the tooltip.

### Import settings

`prism_studio_core::import` reads and edits the `.meta` beside a texture **through `prism_doc`**, so
an edit changes one line and keeps the comments. A texture without a `.meta` shows the loader's
defaults and the first edit creates the file from the loader's own defaults. The template and the
sampler presets are checked against the real `ImageLoaderSettings` and `ImageSampler`
(`crates/prism_studio/tests/meta_matches_bevy.rs`). Every edit is a group on the project stack.

### Palette and keys

`F2` rename, `Delete` delete, `Enter` open (on the page, with no text field focused); in a prompt
`Enter` accepts and `Esc` cancels; `/` focuses the search field. `Cmd+Z` as above.

## The scene model (session S4)

Core in `prism_scene` (the data model, the file format, the reflection bridge, the schema reader and
the spawner) and `prism_studio_core::scene` (the operations); page in `prism_studio::scene_ui` and
`details_ui`, state and commands in `scene_model`. What differs from the proposal is in "Deviations
(S4)".

```
.scene.ron text ──read──▶ SDM: Scene { entities: [SceneEntity { id, name, parent, locked, components }] }
     ▲ (the lossless document, the truth)        │                │
     └── scene operations: a few splices ◀───────┘                └──spawn──▶ entities under a scene root
         of the text, one undo step each                             (despawned and spawned again on a change)
```

**The document is the truth.** The Studio edits the lossless text of the `.scene.ron` (`prism_doc`, so
one edit is one line and the comments stay) and *reads* the scene from it; the SDM has no setters and
the world is never read back. A text that does not read as a scene keeps the last good scene on screen
and says why (a half-typed edit never empties the Hierarchy).

### The file

```ron
// assets/hall.scene.ron
(
    version: 1,
    role: Level,                       // Level | Prefab | Variant
    name: "Hall of Prisms",
    entities: [
        ( id: "room", name: "Room", components: { "Transform": ( translation: (4.0, 0.0, -2.0), rotation: Euler(0.0, 1.57, 0.0) ) } ),
        ( id: "lamp", name: "Lamp", parent: "room", locked: true,
          components: { "PointLight": ( intensity: 1234.0 ), "Visibility": Hidden } ),
    ],
)
```

- The hierarchy is a **flat list with `parent: "<id>"`**; the order of the list is the order among
  siblings. A reparent is one line (`Place::Keep`) or that line plus moving the entity's text
  (`Place::Last`, `Place::Before`).
- A component's key is its type path, short (`PointLight`) when unambiguous; its value is **sparse**,
  only what differs from the type's `Default`. The value syntax is Bevy's reflection RON, with a vector
  as a tuple (`(4.0, 0.0, -2.0)`) and a rotation as `Euler(x, y, z)` (radians, XYZ).
- `id` is a slug of the name made once and never changed (renaming changes `name`), unique in the scene
  (`_2`, `_3`, a duplicate from a merge is reported). `locked: true` is an editor flag. Hidden is the
  `Visibility` component.
- An entity with `of:` is an instance of another scene: it is read, shown (with a link icon) and kept as
  written; resolving it, overrides and Apply are S8.
- A scene file that does not read gives the position (`3:6: expected ...`) or says what is not a scene.

### The operations (`prism_studio_core::scene`)

Each is a function on a `Document`, so each works in a unit test with no window, and each is **one undo
step** (`Document::group`: all the splices or none, and one `Cmd+Z`).

| Operation | What changes in the file |
|---|---|
| `create_entity` | one entity appended to `entities` (with its components); a unique id |
| `rename` | the `name` line |
| `reparent(id, parent, Keep \| Last \| Before(x))` | the `parent` line (+ the entity's text moved); a cycle is refused |
| `delete(ids)` | the entities and everything under them, **removed with one parse** (`RonDoc::remove_many`) |
| `duplicate` | the subtree copied after the original with new ids, parents remapped |
| `set_hidden`, `set_locked` | the `Visibility` component, the `locked` line |
| `add_component`, `remove_component` | one entry of `components` |
| `set_field(id, type, path, value)` | one value; a field the file does not mention is **added** (with any struct around it that is missing); a drag is one step even when its first tick adds the field |

### The Hierarchy page

```
┌ search ………………………………………… [+ Create ▾] [⧉] [🗑] ┐   regions rebuild on their own counters
│ hall  Level · 5 entities  ⚠ 1 problem               │
├ rows: a virtual tree ───────────────────────────────┤   a fixed pool of cells: the node count
│ ▾ ◇ Room                                    👁  🔓  │   depends on the window, not on the scene
│     ◆ Lamp                                  👁  🔓  │
├ Details of the selection ───────────────────────────┤
│ [ Lamp ]  id: lamp                                   │
│ ▾ PointLight  color …  intensity …  range …       ✕  │
│ [+ Add component]                                    │
└──────────────────────────────────────────────────────┘
```

| What | How |
|---|---|
| **Which scene** | the active document if it is a scene, else the last one shown while it is open (opening a material does not empty the page). With none, the page lists the project's scenes. `+ Scene` in the asset browser makes one. |
| **Select** | click; `Cmd`/`Ctrl` adds or removes; `Shift` takes a range; the last is the primary (Details shows it). |
| **Open or close** | the chevron. A search shows a flat list of the matches (name, id or a component's type). |
| **Create** | `+ Create`: empty, cube, sphere, sun, lamp, camera, at the root; *Create child* in the context menu. The new entity is selected. |
| **Reparent** | drag a row onto another (it becomes its last child) or onto the empty area (a root), with the selection if the dragged row is selected. |
| **Rename** | the name field of Details; `F2` and a double click jump to it. Typing is one undo step. |
| **Hide, lock** | the eye and the lock of the row. |
| **Duplicate, delete** | `Cmd+D`, `Delete`, the buttons, the context menu. |
| **Undo** | `Cmd+Z` and `Cmd+Shift+Z` on the document, as on every Studio page but Assets; the toolbar's label names the step. |

### Details: from the registry's own schema (bead `prism-studio-nq1.29`)

`prism_scene::schema` reads the process's `TypeRegistry` itself, not `registry.schema`'s JSON: a
struct's fields in **declaration order**, each with its **doc comment** (Bevy's `reflect_documentation`
is on, so Bevy's own types have them) and its **range** (a `#[reflect(@RangeInclusive::<f32>::new(0.0,
1.0))]` attribute), a `Handle<T>` as an **asset path**, `Vec2/3/4`, `Quat`, `Color`, `Option`, enums with
their payloads, lists, maps. A field the file does not set shows the type's default (tag *Default*), one
it sets is tagged *From file*; the reset arrow writes the default.

| Type | Control |
|---|---|
| number | the kit's `NumberField` (scrub, type an expression, reset), with the range as its fill |
| `bool`, `Option<T>` | a switch (an option's switch makes `Some(default)` or `None`; the inner value is a control below) |
| `Vec2/3/4` | a vector field; a `Quat` three angles in degrees |
| `Color` | the colour field (`Srgba((red: …, green: …, blue: …, alpha: …))` in the file) |
| enum | segmented control (up to 4) or a dropdown; the fields of the chosen variant below it |
| `String`, `Handle<T>` | a text field (a handle: its asset path) |
| anything else | its RON text, parsed when it is valid |

Every control writes to the document (`SceneCmd::SetField`) and keeps showing what was typed: Details is
not built again after an edit of its own, only after something else changed the document (an undo,
another selection, a reload). **Add component** lists every component of the registry that has a
`Default` (plus the adapters), searchable, grouped by crate; **remove** is the ✕ of the section. A
component the registry does not know is kept as written and shown as text.

### Spawning, and what is not `Reflect`

`prism_scene::spawn` makes the entities under one scene root in the Studio's own world (the Edit World
of spike (b)): each gets a `Name`, a `SceneEntityId` (the id: a pick in the viewport maps back to the
document) and a `Transform`; each component is the type's `Default` with the file's fields applied over
it and inserted through `ReflectComponent`. When the document changes the entities under the root are
despawned and spawned again (2,000 entities with 4,000 components: **5.5 ms**). A component that does
not fit its type is **reported and skipped** (the header says "1 problem", the entity's Details says
which) and the rest of the scene spawns. A scene's cameras are made inactive (they would draw into
the Studio's window). `Handle` fields load through the asset server by path.

Prism's `VfxPlayer` and `ParticleEmitter` are `Reflect` now (they were not in S0), so they are in the Add
menu with the schema. What is still not reflectable (the typed material wrappers) goes through an
**adapter** (`prism_scene::spawn::Adapter`: a name, a hand-written schema, a function that inserts the
real components). The one built in is `PrimitiveMesh` (a shape and a colour), which is also what the
cube and sphere of the Create menu use; bead `prism-studio-nq1.66` is the Prism side.

### What a scene costs

Release build, Apple M4 Pro, `cargo test -p prism_studio_core --test scene_budget --release --
--nocapture` (2,000 entities in a tree, two components each, 318 KiB) and `cargo test -p prism_scene
--release two_thousand -- --nocapture`:

| | |
|---|---|
| read the scene from the text (the SDM, after every edit) | 5 ms |
| the rows of the whole tree / a search | 0.3 ms / 0.7 ms |
| one field edit (read, splice, parse) | 61 ms |
| a rename / a reparent | 60 ms / 106 ms |
| delete a subtree of 975 entities | 127 ms (was **50 s** with a parse per entity) |
| undo of that delete | 8 ms (was 5.4 s) |
| spawn the scene into the world | 5.5 ms |

An edit costs a parse of the whole document, so a drag in a 2,000-entity scene runs at about 16 ticks a
second; a scene of a few hundred entities is a few ms (bead `prism-studio-nq1.62`). The two things that
made it pathological are fixed in `prism_doc`: an item is found by its `id` without parsing it, and a
step of many edits is applied (undone, redone) with one parse.

## The viewport (session S5)

`prism_studio::viewport`. A scene opens in its **Viewport** (the first of three views of a scene document:
Viewport, Values, Text); any other document has no viewport. What differs from the proposal is in
"Deviations (S5)".

```
Studio world = the Edit World          layer 0  the scene (the game's layer: nothing of the editor is on it)
                                       layer 1  grid, outline hulls (depth tested by the edit camera)
 edit camera (layers 0+1) ─┐           layer 2  pick proxies (only the pick camera sees them)
 overlay camera (layer 3) ─┴─▶ image   layer 3  gizmo handles, light and camera icons (always on top)
 pick camera (layer 2, off)  ─▶ 5×5 image, on for the frame after a click
```

| | |
|---|---|
| **Camera** | right mouse looks around (`WASD` fly while it is down, `Q`/`E` down and up, `Shift` faster, scroll changes the speed); middle mouse pans; `Alt` + left mouse orbits; scroll zooms **toward the cursor**; `F` frames the selection (the whole scene with none), `Shift+F` the whole scene; perspective or orthographic. A scene shown for the first time is framed. |
| **Pick** | a click is an ID-buffer pick: every unlocked entity has a proxy child on layer 2 with its own unlit colour (its place in the table, 24 bits); the pick camera renders **only the 5×5 pixels around the click** (a `SubCameraView`) and the next frame reads them back with one `Screenshot` (25 pixels). The centre pixel wins, else the nearest of the 24. A locked entity has no proxy (the click goes through it), a hidden one hides its proxy. `Ctrl`/`Shift` adds to the selection, the sky deselects. |
| **Selection** | the Studio's: `studio.scene.selection`, the list the Hierarchy and Details use. A click here sends `SceneCmd::Select`; a click in the Hierarchy is drawn here (outline, gizmo) the same frame. |
| **Outline** | a selected mesh gets a child on layer 1 with a hull material (`hull.wesl`: front faces culled, vertices pushed 4 px out along the normal on screen). The primary selection is brighter. Lights, cameras and empties have icons that turn orange when selected. |
| **Gizmos** | `Q` select, `W` move, `E` rotate, `R` scale. Move: three arrows and three plane squares. Rotate: three rings (the far half is faint and cannot be grabbed). Scale: three cubes and the centre (uniform). World or Local axes (Local follows the primary selection). A selection moves, turns and scales about its **centre**; a child of a selected entity follows its parent and is not moved twice. A parent's transform is taken into account (a world move of a child of a rotated, scaled parent lands where the mouse says). Handles keep one size on screen at any DPI. |
| **Snapping** | the *Snap* button turns it on; **`Ctrl` flips it for the drag in progress**. Steps are number fields in the toolbar (move in metres, turn in degrees, scale as a factor; defaults 0.5, 15, 0.1). In world space a move snaps to the world grid itself, in local space the amount snaps. |
| **One undo step** | during a drag the entities' `Transform`s move directly (a live preview that costs nothing, the document is **not** touched); the release writes `SceneCmd::SetTransforms`: every entity of the selection, one step named *Move Cube A* or *Rotate 3 entities*, one line changed per entity, comments kept. `Esc` puts the preview back and writes nothing. |
| **Grid** | two levels (×10) that fade into each other with the camera's distance, fading with the distance from the focus, plus the world axes; drawn depth tested so objects hide it. |
| **View modes** | *Lit* (the scene's lights; an ambient light only when it has none), *Unlit* (the scene's lights off, even ambient), *Wire* (Bevy's wireframe over the shading). Switching back from Unlit spawns the scene again so the lights are as the document says. |
| **Scene tabs** | the document tabs are the scene tabs; each scene keeps **its own camera and its own selection** while another is shown, and gets them back. Only the shown scene is in the world (it is spawned again on a tab switch, 5.5 ms per 2,000 entities). |

**Everything the viewport makes is the editor's:** images, meshes, materials, cameras, proxies and hulls
are made through `EditorAssets` / `EditorOwned` and none is on layer 0 (checked by the scripted check).
The viewport renders only while a surface is on screen and a scene is shown; the Studio's loop is on
demand, so an idle viewport draws no frame (a pick, a drag, a fly or a camera key keeps it running).

Tests: the camera, the gizmos (hit, drag, snap, apply under a parent), the settings, the pick read-back
and the pointer mapping are plain-Rust unit tests; the pick pass, the outline, the drags and the tabs
are in the scripted check (below).

### What the viewport costs

Release build, Apple M4 Pro (a display at 2×: the image is 1840 × 1440 pixels), a scene of 2,000 boxes
and a sun (every box has its own mesh and material), `PRISM_STUDIO_VIEWPORT_BUDGET=1
target/release/prism-studio`:

| | |
|---|---|
| frame time, camera still / orbiting | mean **16.7 ms**, p95 17.8 / 18.0, max 19.1 (the display's 60 Hz presentation: the proposal's 16.6 ms budget for the viewport holds at 2,000 entities; 10,000 is not measured) |
| frame time while a gizmo drag runs (the preview only) | mean 11.2 ms, p95 11.8 |
| **click to select** (click to the pick answered) | median **44 ms**, mean 48, max 89 (three to five frames) |
| a drag of a box, release to the document written / the scene spawned again | 146 ms / 191 ms (the parse of the whole text, bead `.62`; paid once, on release) |

## Checks

```sh
scripts/gate.sh                                   # fmt, clippy -D warnings, every test
PRISM_STUDIO_CHECK=1 PRISM_STUDIO_SHOTS=docs/img/s5 target/release/prism-studio
PRISM_STUDIO_VIEWPORT_BUDGET=1 target/release/prism-studio   # 2,000 entities: frame time, click to select, drag
PRISM_STUDIO_BUDGET=1 target/release/prism-studio   # 5,000 assets: open, page, search, scroll
```

The scripted check (`prism_studio::check`) is the real binary driven by real key messages and the
palette's input, in a throwaway directory (fixture project, recents, layout file and Cargo's
`target/` included). It: starts at the hub with two recents; opens a fixture crate; opens every
Studio page by the palette and by its shortcut; builds the crate with a type error, finds
`src/main.rs:2` on the Build page and opens it from there; fixes it in its document, saves with the
key, builds again; drags a `.mat.ron` value, undoes, redoes, saves (one line of the file changes,
the comment stays); changes the file from outside (clean: reloads; dirty: asks, keep mine);
closes a dirty document (asks; cancel; don't save); checks the ownership rule; closes the project.
It exits 0 and prints `PRISM_STUDIO_CHECK: PASS`, or prints what failed and exits 1.

The check also covers the asset browser (S3, 129 checks in all): the Assets page after the
background load; the grid with a real thumbnail made by a worker and cached under
`.prism/cache/thumbs`; the list; a fuzzy search and the kind chips; a new folder and a new material
(name prompt, `Enter`, a bad name refused); a rename of a texture that two materials use, with one open
(`F2`): the other file differs by **one line**, the catalog line follows, the open document follows,
and no "changed on disk" prompt appears after the watcher's echo; `Cmd+Z` on the page takes the
whole group back, `Cmd+Shift+Z` does it again; delete of a used texture asks and lists who uses it
(Cancel, then Delete anyway, then undo); an unused asset goes without asking; the dependency view and
a link; sRGB off writes Bevy's `.meta` and undo removes it; the drop on a folder is a move;
double-click's `Open` opens a document; and the toolbar's undo label, the path's tooltip and its
middle cut (S2 polish).

The check also covers the scene model (S4, 163 checks in all, 34 of them new): the hub's **Open… and New…
through the dialog seam** (the fake answers after 1.5 s; the hub says what it waits for, the buttons are
off, the frames keep coming, the project opens or is created) with a watchdog that fails the run if the
loop stops for 20 s; `+ Scene` in the browser (an empty level named after the file, tracked in the
catalog); a scene built with commands (a room, a cube, a lamp, a sun, a camera), the entities **spawned
into the world** (5, the camera inactive) and the lamp's Details from the registry's schema (the fields in
declaration order); a field edit is one line and the spawned light follows; hide, lock, a reparent by a
drop, a component added and one removed; **every operation undone** one step at a time back to the empty
scene (12 steps) and the world follows; redo with the key; a delete takes the subtree and one `Cmd+Z` brings
it back; Save writes a scene the format reads back with the template's comment kept.

The check also covers the viewport (S5, 223 checks in all, 60 of them new): a scene opens in its viewport;
every proxy and outline is `EditorOwned` and off the game layer; the pick table; **clicks** (the nearest
box wins over the one behind it, the sky deselects, a locked box is not picked, `Ctrl` adds, the Hierarchy
and the viewport share one selection); the outline is **in the picture** (read back from the image); the
**translate gizmo** (the preview moves along one axis, the document does not change during the drag, one
release is one line and one undo step named after the entity, one `Cmd+Z` takes it back byte for byte);
`Ctrl` snaps to the grid and the step is configurable; `Esc` cancels and writes nothing; two entities move
in one step with the child of one untouched; **rotate** and **scale** (centre) write their lines and undo;
the Local frame; orbit, pan, fly, zoom and frame; Unlit, Wire and back to Lit (and the entity table
following the respawn); **two scenes in tabs** keep their cameras and selections. The viewport's own
image is saved as `docs/img/s5/*_view.png` (the window shots need the screen to be on).

Pictures of S4: [`docs/img/s4/`](img/s4/) (`hierarchy_details.png`, `hierarchy_tree.png`,
`hierarchy_final.png`); of the hub fix: [`docs/img/fix_hub/`](img/fix_hub/).

![the Hierarchy and the Details of a lamp](img/s4/hierarchy_details.png)

![a hidden and locked cube, its components](img/s4/hierarchy_tree.png)

Pictures of S3: [`docs/img/s3/`](img/s3/) (`grid.png`, `list_search.png`, `delete_prompt.png`,
`dependency_view.png`, `import_settings.png`, and `s2_polish_toolbar_and_path.png` for the S2 fixes).

![the grid with a thumbnail](img/s3/grid.png)

![the list with a search](img/s3/list_search.png)

![the used-by delete prompt](img/s3/delete_prompt.png)

![the dependency view](img/s3/dependency_view.png)

![import settings](img/s3/import_settings.png)


Pictures: [`docs/img/s2/`](img/s2/) (`hub.png`, `shell_build_failed.png`, `shell_build_ok.png`,
`document_dirty.png`, `document_text_focus.png`, `external_prompt.png`).

![the hub](img/s2/hub.png)

![the Build page after a failing build](img/s2/shell_build_failed.png)

![a dirty document](img/s2/document_dirty.png)

Pictures of S5: [`docs/img/s5/`](img/s5/) (`viewport_*_view.png`: the viewport's image as the cameras draw it).

![a box selected with the move gizmo](img/s5/viewport_translate_view.png)

![the rotate gizmo on the ball](img/s5/viewport_rotate_view.png)

![wireframe over the shading](img/s5/viewport_wire_view.png)

![unlit](img/s5/viewport_unlit_view.png)

## Budgets (§4.6), measured

Release build, Apple M4 Pro, 4 runs each, `PRISM_STUDIO_STATS=1` (the window is clamped to 1728 px
wide on this machine, so numbers are for that size). Start-up is from the first line of `main`.

| Budget (§4.6) | Target | Measured |
|---|---|---|
| Start to the window (first frame) | | 170 to 210 ms |
| Start to the hub | under 2 s | 224 to 266 ms (frame 3) |
| Start to the shell with a project (Assets page built) | | 258 to 292 ms (frame 4) |
| Idle frames in 5 s, hub, nothing changing | 0 | **1** in 4 of 4 runs (S0: 8) |
| Idle frames in 5 s, project open with the shell, after the "Project opened" toast is gone (6 s settle) | 0 | **1 to 2** in 3 of 4 runs; **402** in the 4th (see below) |
| Resident memory, hub / project | under 1.5 GB | 282 to 293 MiB / 296 to 316 MiB (354 in the burst run) |

The one or two frames are the shell's last skeleton frame and the 5 s reactive timer of
`WinitSettings::desktop_app()`. **Not at target**: in 1 of 4 project runs (and 1 of 4 hub runs in an
earlier series: 169 frames) the loop ran continuously for the window (350, 402 frames, about 80 a
second) with nothing the Studio does asking for it. The cause is not found (the Studio requests no
redraw; candidates are the shell's toast or hover animation, or window focus events on a fresh
launch); bead `prism-studio-nq1.51`. The default idle behaviour is the 1-2 frames above.

### The asset browser with 5,000 assets (S3)

A generated project of 5,000 assets in 250 folders (40% textures with real PNGs, 30% materials, and
effects, scripts and data referencing them; 4,999 references). Release build, Apple M4 Pro, 3 runs,
`PRISM_STUDIO_BUDGET=1 target/release/prism-studio` (the window is the display's 120 Hz).

| Budget (§4.6) | Target | Measured |
|---|---|---|
| Open a project of 5,000 assets to a usable browser (cold, no persisted index) | under 3 s | **162 ms** from the open command to the library ready (the scan and index take 114 to 118 ms on a background thread; `Session::open` returns in about 50 ms) |
| Show the Assets page | | **9 to 10 ms** from the command to the first filled cell |
| Entities of the UI | per panel | **320** for the whole page, for 5,000 assets (a pool of 12 to 18 cells in view) |
| A search keystroke (rows rebuilt, fuzzy over 5,000 names and paths) | | **2.1 to 2.3 ms** for `g` (5,000 rows), about **1.1 ms** for `g12 tex 4` |
| Scroll through all 5,000 rows (grid and list, 600 frames each) | no stutter | frame **8.3 ms** average, 8.8 to 8.9 p95, 9.5 to 16.1 max (display-bound); the page's own system **0.054 to 0.064 ms** average, 0.08 to 0.097 p95, 0.19 max |
| Thumbnails while all 2,000 textures scroll past | off the main thread | about 1,080 decoded (the rest scrolled away and were dropped), no frame over 16.1 ms |
| Memory with the project open and scrolled | under 1.5 GB | **336 to 352 MiB** |

The core alone (`cargo test -p prism_studio_core --test budget -- --nocapture`, debug build):
cold scan and index 140 ms, a refresh that finds nothing 29 ms (what each watcher batch with an asset
change costs), a refresh after one edit 29 ms, listing a folder 0.005 ms, "used by" 0.001 ms. The
test asserts the 3 s budget. Not measured: a project of 100,000 entries (the lists are virtual, the
library is not), Windows and Linux, a persisted warm index (bead `prism-studio-nq1.34`).

## Deviations (S5)

Session S5 (bead `prism-studio-nq1.10`, with `.26` and `.68`, 2026-12-12). The viewport: `prism_studio::viewport` (camera, gizmo, pick, ui, model, the runtime in `mod.rs`), `SceneCmd::SetTransforms` and `scene::set_transforms` for a drag's commit, the scripted check in `check/viewport.rs`. How to use it is in "The viewport (session S5)". Tests: 30 unit tests in the viewport (camera 8, gizmo 14, settings 3, pick 3, grid and pointer 2), 1 in `scene_model` (tabs and the viewport mode), 1 in `prism_studio_core` (a many-entity commit is one step); the scripted check is 223 checks (was 163).

### What differed from the plan

| Where | Plan | What S5 found or chose | Consequence |
|---|---|---|---|
| §4.3 / S0(b) pick pass | one shared pick material with the id in `MeshTag`, one-texel readback (bead `.26`) | The **readback is 25 pixels, not one** (a `SubCameraView` makes the pick camera render only the 5 × 5 around the click into a 5 × 5 image; the centre wins, else the nearest, so a thin object is not missed). The **shared `MeshTag` material was written and did not draw** on this machine (a custom WESL fragment shader; the pass stayed empty for minutes and no error was logged) while the same pass with **one unlit `StandardMaterial` per proxy** works; the cause is not found. The pick uses the per-proxy materials (one asset per unlocked entity, made through `EditorAssets`) | Bead `prism-studio-b0s` (the shared material). The outline hull *does* use a custom WESL shader with `MeshTag` and works, so the machinery is not the problem |
| §4.3 pick | the pass is on demand | It is, with two details found by running it: a **sky sphere** is always drawn by the pick camera (tag 0), so a pass that ran leaves alpha 255 and a pass that did **not** run (its pipeline is still compiling: a cold start takes long) reads as all zeros and **asks again** instead of answering "sky"; and the pick camera stays on until the readback arrives, as spike (b) did (turning it off in the frame the copy is requested gave an empty image) | The first click after a cold start can take as long as the shaders do |
| §3.4 view modes | Lit, Unlit, Wireframe, Normals, Base colour, Roughness, Overdraw, Pipelines, NaN | **Lit, Unlit and Wire**. Unlit is the scene's lights switched off (and an even ambient light), not unlit materials; Wire is Bevy's `WireframePlugin` over the shading. The others are Prism's debug views (`F5`..`F7`), which are not hosted | Bead `prism-studio-aea` |
| §3.4 view and picking | click and marquee, view cube, collider and bounds overlays, camera bookmarks | **Click only** (no marquee); no view cube, bounds or collider overlays, no bookmarks; icons for lights, cameras and empties (a sphere proxy picks them) | Bead `prism-studio-aea` |
| §3.4 gizmos | translate, rotate, scale; local and world; snapping (grid, angle, surface, vertex); pivot modes | All three gizmos, both spaces, **grid/step snapping with `Ctrl` as a modifier and configurable steps** (not surface or vertex snapping); one pivot mode, the selection's **centre** (a selection turns and scales about it). Scale in world space scales each entity's own axes (as Unity does) | Bead `prism-studio-aea` |
| §1.4 / §2.4 a drag | "applied to the Edit World directly, nothing written until the drag ends" | As the proposal says, and one more detail: the **release writes every moved entity in one `Document::group`** (`scene::set_transforms`; `Document::group` is now generic over its error so scene operations can run inside it). Details does not show the live value during a drag (it is built again from the document on release) | Bead `prism-studio-sk2` |
| the Studio's loop | draws on demand | The viewport asks for frames only while something happens (a pick in flight, a drag, a camera drag or fly key, a resize). **Particles and animated materials do not advance while the loop sleeps**: a "realtime" switch is not built | Bead `prism-studio-juo` |
| §3.5 drop assets in the viewport | typed drop targets | **Not done** (the browser's drag state is not read by the viewport) | Bead `prism-studio-yiv` |
| S4 `own_edit` / `spawned_at` | the world is spawned again when the revision moves | A respawn of the *same* revision (leaving Unlit) kept the viewport's tables stale; there is now `SceneState::spawn_gen`, and the pick table, the outline and the shading key on it | |
| `Studio.view.mode` | Values or Text | a third mode, **Viewport**, set when a scene is opened or activated; other documents fall back to Values | |

### Sessions affected

- **S6**: the shared preview and rendered thumbnails (bead `.53`) can render through the same edit camera rig; panels hosted in the shell see the viewport's cameras, images and materials marked `EditorOwned`.
- **S7**: play-in-viewport and the embedded game view reuse the surface node and the image (`Studio.viewport.image`).
- **S8**: instances (`of:`) have a proxy and an icon like any entity; picking an instance selects the instance, entering it is S8.
- **S10**: a gizmo drag is one history step named *Move/Rotate/Scale …*.

### What remains

Beads under `prism-studio-nq1`: `prism-studio-b0s` (the shared `MeshTag` pick material), `prism-studio-aea` (view modes beyond three, marquee, view cube, bounds and collider overlays, surface and vertex snapping, pivot modes, bookmarks), `prism-studio-sk2` (Details shows live values during a drag), `prism-studio-juo` (realtime redraw for particles and animations), `prism-studio-yiv` (drop assets into the viewport), `prism-studio-9td` (viewport settings per project, and the camera of each scene saved in `.prism/ui.ron`). Not tested in S5: a real pointer (the check writes the messages the observers write; the window-to-image mapping is a unit test), a window shot of the toolbar after its wrap fix (the screen was locked during the last runs; the viewport's own image is checked and saved), 10,000 entities, Windows and Linux, a scene with a game's own materials.
