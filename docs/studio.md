# Prism Studio: the window, the asset browser, the scene model, the viewport, Play, the link, Prism's panels hosted, instances and data assets (sessions S2 to S9)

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

### The `prism` command line on your PATH

The CLI (`prism new`, `check`, `pkg`, `export`, `templates`) is built with the workspace as `target/debug/prism`. To have it as a plain `prism` command, install it into Cargo's bin folder:

```sh
scripts/install-cli.sh                       # = cargo install --path crates/prism_cli --locked --force
cargo install --path crates/prism_cli --locked   # the same, by hand
```

`~/.cargo/bin` must be on your `PATH` (rustup normally does that). The script never edits your shell profile: when the folder is not on the `PATH` it says so and prints the line to add. Run it again after updating the repository to refresh the command.

| Variable | Effect |
|---|---|
| `PRISM_STUDIO_CONFIG_DIR` | where per-user state lives (default `~/.config/prism-studio`): `recents.ron`, and `ui.ron` (the shell's layout) |
| `PRISM_UI_PREFS` | the shell's layout file, if you want it elsewhere |
| `PRISM_STUDIO_PRISM_PATH` | a local `bevy_prism` checkout that **New…** writes into the new project's `Cargo.toml`, in place of its repository |
| `PRISM_STUDIO_CHECK=1` | the scripted check (below) |
| `PRISM_STUDIO_SHOTS=<dir>` | with the check: save the pictures of the report |
| `PRISM_STUDIO_STATS=1` | print start-up, idle-frame and memory numbers and exit |
| `PRISM_STUDIO_GAME` | with `cargo test -p prism_studio_core --test game -- --ignored`: the path of a game (Volley, Halflight: any project with the link) to open, play, watch and stop |
| `RUST_LOG` | passes through to the game Play launches (`RUST_LOG=debug` shows its debug events in the Console) |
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
| **Document** | `Ctrl+Shift+D` | real (S6): the active document's name, state, steps and the bridge's counters, Save, Undo, Redo, the shell's History tab; see "Hosted panels" below |
| **Build** | `Ctrl+Shift+B` | real: Build, Check, Cancel, the state, the command line, every diagnostic with `file:line:col` (click opens the file at that line in the Text view), the last output when Cargo fails without one |
| **Console** | `Ctrl+Shift+C` | real (S7): the game's output, filters, the profiler strip, see "Play and link" below |
| **Live** | `Ctrl+Shift+L` | real (S7): the running game's entities, read-only, see "Play and link" below |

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
| Play the game / Stop it | `Cmd+R` (one key: Play when nothing runs, Stop otherwise) |
| Restart the game | `Cmd+Shift+R` |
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

The generic view exercises the manager end to end; a scene has its own (S4), and a material, a graph and an effect are edited by Prism's panels (S6, "Hosted panels").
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
has ↶ ↷ buttons whose tooltips name the group (`Undo Rename moss.png to lichen.png`). S10 adds one
timeline over both (below).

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
- An entity with `of:` is an instance of another scene (resolved since S8: see "Instances, variants and
  Apply").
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

A rotation is `Euler(x, y, z)` (radians, `XYZ`; what the Studio writes) or, by hand, `EulerDeg(x, y, z)` (degrees, same order): the reader takes both, so a 45-degree mirror is `rotation: EulerDeg(0.0, 45.0, 0.0)`. Details shows and edits the three angles in degrees (bead `nq1.160`).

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

## Instances, variants and Apply (session S8)

Core in `prism_scene::{patch, resolve}` (pure Rust: the algebra and the chain walk, no Bevy, so it ships
in games), `prism_studio_core::{instance, matfields}` (the writes), page changes in `scene_model`,
`details_ui`, `scene_ui`. Scripted check: `check/instances.rs`. What differs from the proposal is in
"Deviations (S8)".

```
 prefab    prefabs/crystal_pedestal.prefab.ron      entities, expose: [...], sealed: [...]
   ▼
 variant   prefabs/crystal_pedestal_red.prefab.ron  base: <prefab>, overrides: { "$tint": ... }
   ▼
 instance  hall.scene.ron  entity `pedestal_a`     of: <variant>, at: (...), overrides: {...}, added: [...], removed: [...]
```

**The SDM stays format-independent.** `Instance { of, patch: Patch }`, `Scene { base, patch, expose,
sealed }`, `Address` and `Param` are SDM types; only `prism_scene::format` knows `at:`, `overrides:` and the
rest of the RON. `at:` is read as sets on `root:Transform.<field>`; a `.bsn` serializer would write the
same patch another way.

| Piece | What |
|---|---|
| `Address` | `crystal:CrystalLook.tint`, `door.hinge:Hinge.angle` (a nested prefab), `root:Transform.translation`, `crystal:Glow` (a whole component: replaces, or adds), `sparkles` (an entity), `$tint` (an exposed parameter). `is_within`/`same_place` match a component's short and full path |
| `resolve(scene, loader)` | the flat scene: each instance is expanded in place; **the instance entity is the root of its prefab**, the other entities are `pedestal_a.crystal`, `pedestal_a.crystal.lens` (the dotted id is also the address). A variant opened by itself resolves to its base's own ids with its patch on top |
| order inside a link | `added`, then `set`s in file order, then `removed` |
| `inspect(scene, id, loader)` | the same walk with the **layers** of every component kept: `source_of(layers, path)` is *Overridden* (the scene being edited sets it), *Inherited(file)* or *Default*; `below_top` is what a revert gives |
| problems (kept in the file, reported) | `Missing` (a prefab that is gone: the instance stays a leaf), `Cycle`, `Orphan` (the override's target is gone), `Sealed` (refused, with who sealed it), `CannotSet`, `BadAdd` |
| `would_cycle` | an instance of a scene that contains this one (through `of` or `base`) is refused when it is made |
| `SceneCache` + `CachedLoader` | scenes parsed once, keyed by the open document's revision (unsaved text counts) or the file's mtime and length; `fresh(stamps)` tells the Studio to resolve again |

### What the Studio does with it

- **Hierarchy and viewport** show the resolved scene: an instance row is accent-coloured with `● n`
  (its overrides) and `⚠` (problems), the rows inside it are dimmer; the spawner marks the instance root
  `SceneInstance`, so the viewport spawns the prefab's entities and a pick inside an instance selects
  `pedestal_a.crystal`. **Editing a prefab updates every instance at once**, saved or not
  (`SceneState` keeps the stamps of what it resolved and reads again when one moves).
- **Details** of an entity in an instance: *Instance of Crystal Pedestal (red) ← Crystal Pedestal*,
  the override count, problems, **Open prefab**, **Apply to prefab ▾**, **Revert all**, **Clean up N
  orphaned**; the prefab's **parameters** first; each field has a source (`Overridden`/`Inherited`/`Default`
  in the row's dot and bar) and its reset arrow is a **revert** (`unset`: setting exactly the
  inherited value also reverts); each component header has ↺ (revert the component) and ⤓ (Apply that
  component); a sealed field's row is locked ("sealed by …") and the write is refused.
- **Edits are overrides**: `SetField`, `AddComponent`, `RemoveComponent` (a tombstone, or a revert if only
  the instance added it), hide, delete (a tombstone), Create child (`added`) and a gizmo drag (the root's
  `Transform` goes to `at:`) are routed by `instance::target_of`; rename, reparent and duplicate of
  what is inside a prefab are refused with the reason.
- **Apply to prefab** (`instance::apply_to`): the chosen overrides (all, or one component's) leave the
  instance and are written into a link of the chain (the prefab, or a variant: a menu names them),
  as **one undoable group across two files** (`Documents::linked_group`): one undo step in each document
  with the same link id; Cmd+Z in either document takes both back, Cmd+Shift+Z puts both again; if the
  other document has later edits of its own the undo is **refused** (`undo_blocked`), never half done.
  A failed Apply changes neither file. A `$param` applied to the prefab is written on every field it binds;
  into a variant, on the variant's own `$param` line. The placement (`at`) is never applied.
- **Make unique** (§1.4.1): a material of an instance shows which fields are `instances:` (free,
  bolt, the draw still batches: an override of `Material.instance.<field>`) and which are `params:`
  ("needs its own material"). **Make unique** writes `<scene>.mats/<instance>.mat.ron`
  (`parent:` the original, nothing else) and the instance's `Material` override names it and keeps
  its per-instance values; **Edit material** then opens it in the Materials panel.
- **In the asset browser**: scenes have **New variant** (`base:` and an empty patch) and **Add to the
  scene** (an instance of it in the scene shown; a loop is refused).

### One line per override

An override is one line of the instance's `overrides: { }` (`"glow:PointLight.intensity": 9000.0,`), a
revert removes that line, an edit changes that line only. The first override of an instance also writes
the braces of its block (`overrides: {` … `},`: three lines, one of them the override); an entity that
is written on one line (`( id: .., of: .. )`) has that line rewritten. New fields go **above the last
field** of a multi-line entity (`RonDoc::set_entry_tidy`), so the line above does not change; removing
the last field of a one-line struct gives the text back byte for byte. A value inside a whole-component
override stays in that line. Comments stay.

### What it costs

Release, Apple M4 Pro, `cargo test -p prism_studio_core --test scene_budget --release -- --nocapture`
(2,000 instances of a 4-entity prefab, half of them of a variant: 8,000 entities, 423 KiB) and
`cargo test -p prism_scene --no-default-features --release resolves_fast -- --nocapture`:

| | |
|---|---|
| read the hall's text (SDM, before resolving) | 3.5 ms |
| **resolve** 2,000 instances (the prefab and variant parsed on the way) / again with the cache warm | **12.7 ms** / 13.3 ms |
| resolve 1,000 instances in memory (the algebra alone) | 8.5 ms |
| rows of the 8,000-entity tree | 1.9 ms |
| one override written (read the scene, splice, parse the 423 KiB text) | 148 ms (bead `.62`: the parse of the whole text) |
| **Apply to prefab** (two files, 2,000 instances open) / undo of the group | 61 ms / 8.5 ms |

Resolving is not the cost: the text parse of every edit still is (bead `.62`), and now it is the host
scene's, 423 KiB here.

## Prefabs as an asset type (F2)

A prefab is its own asset kind: **`.prefab.ron`**, the same RON as a scene underneath (`version`, `role`,
`entities`), but with **exactly one root entity** and `role: Prefab` (or `Variant` with a `base:`). A level is
a `.scene.ron`. The kind comes from the file name (`kinds::PREFAB`, `kinds::SCENE`), so a rename between the
two is a kind change and the Studio refuses it. There are no old-format shims: a project written before F2
was converted by renaming the files (the references in scenes, Gobo scripts and the catalog follow in the
same commit); `prism check` reports a `.prefab.ron` that says `role: Level` (`prefab/role`) or has more than
one root (`prefab/roots`).

| Where | What |
|---|---|
| Assets | its own section *Prefabs*, its own icon, the row's subtitle ends in `· Used by N` (the scenes, variants and scripts that name it) |
| New | the toolbar's **Prefab** button, *File > New > Prefab*, *Assets > New Prefab* (a one-root file in `prefabs/`). *More ▾* makes a VFX, a UI document or a Style sheet the same way (`browser::NewKind`, bead `nq1.57`) |
| Open | double-click: **Prefab mode**. The Edit World shows only the prefab, in a neutral environment (an editor-only sun, never saved or picked, and a plain lighter backdrop), with a pill at the top of the viewport. Nothing else is different: it is the same editing code |
| Drag | a prefab dropped on the Scene view or the Hierarchy is an **instance**; a scene dropped there **opens** |
| Make prefab from selection | the Hierarchy row menu and the entity ⋮ menu (bead `nq1.90`, `prefab::make_from_selection`): one selected entity becomes the root (its translation moves to the instance's `at`); several get a new root; they must share a parent. The scene gets an instance in place of the selection. Two undo steps (the new file, then the scene), like *Make unique* |
| Gobo | `scene::instantiate`, `asset::prefab` and `asset::preload` read `.prefab.ron` (`SceneLoader` already loaded any extension) |

Variants are prefabs too: *New variant* writes a `.prefab.ron` with `base:`.

### Unknown fields (bead `nq1.159`)

A component with a field its type does not have is dropped whole by a game's loader, with no light and no log
line (Bevy 0.20 renamed `shadows_enabled` to `shadow_maps_enabled`). The Studio's own spawner reports it
(the scene header's problem count and the entity's Details). `prism check` reads
`.prism/schema/game.json` (the BRP registry dump the Studio writes) and warns `scene/unknown-field` for every
scene and prefab, with the nearest names (`fields.rs`). The Studio's own adapters (`PrimitiveMesh`,
`ShapeMesh`) and a short type name that means two types are skipped.

## Data assets (session S9)

Core in `prism_scene::{data, validate, patch, schema}` (the format, the chain, the algebra and the
validation: pure Rust, no Bevy but `validate` and `schema::data_types`), `prism_studio_core::data` (the
writes, the cache, the problems), the page in `prism_studio::{data_model, data_ui}` and the asset
browser's menus. Scripted check: `check/data.rs`. What differs from the proposal is in "Deviations (S9)".

A data asset is a **sparse patch over a Rust type**: the numbers a designer tunes (a weapon, a loot
table, a wave) without touching Rust. `.data.ron`:

```ron
// The base weapon.
(
    version: 1,
    type: "WeaponStats",              // a type of the Studio's registry (short or full path)
    parent: "data/weapon_base.data.ron",   // optional: an asset path, like `of:` in a scene
    values: ( damage: 10.0, drop: ( chance: 0.1 ) ),   // only what this asset sets
)
```

`values:` is the same patch an instance's `overrides:` is (§1.4): each link of the `parent:` chain is a
`resolve::Layer`, the asset itself is the top one (`Src::Top`), and **`source_of` / `below_top` serve it
unchanged** (S8's algebra, one `Address` with an empty entity path: `:.damage`). A child may leave `type:
out` and inherits it from its ancestors; a child of another type is a problem, not a silent change.
Structs are merged field by field; anything else (a number, a list, a map, an enum) is replaced whole.

| Piece | What |
|---|---|
| `data::read(text)` / `DataAsset` | `version`, `type`, `parent`, `values` (an SDM `Value`), the keys it does not know (kept, reported) |
| `data::resolve(asset, path, loader)` | `Resolved`: the type, the chain (base-most first), the layers, the merged `value`, the problems (`NoType`, `ParentMissing`, `Cycle`, `TypeMismatch`, `UnknownField`) and the files it read |
| `DataLoader` | the seam: the Studio's `CachedDataLoader` reads an open document's text first (unsaved edits count), then the file; `FsDataLoader` is `prism check`'s; a game would put the asset server behind it |
| `validate::check(&Ty, &Value)` | what the schema says of one file's values: an unknown field, a value of the wrong shape, a variant that does not exist, a number outside its `#[reflect(@RangeInclusive::<f32>::new(0.0, 100.0))]` range (a warning) |
| `schema::data_types(registry)` | the types a data asset can be of: every registered struct with `ReflectDefault`, the game's own crates first, for the New menu |

### The view

A data asset opens in a **Data** view (the first of its three views: Data, Values, Text; a scene's
first is the Viewport). It shows: the type and the asset path; **Inherits from** the parent (Change…
opens a menu of the project's data assets of the same type, Remove, Open) and the chain; **New child**
and **Revert all (n)**; the problems, each with its line (a click shows it in the Text view); the **fields
in Details' own rows** (`details_ui::component_rows`, the same function that draws an entity's component:
numbers with their ranges, colours, enums with their payloads, handles, `Option`s, RON text for the rest)
fed with the chain's layers, so each row carries its **source**: *Overridden* (this file sets it),
*Inherited* (an ancestor does, the row says which in its tooltip) or *Default* (the type's); and **where
used**: *Children* (the data assets whose `parent:` is this one), *Used by* (anything else that names it:
a scene, a material, another data asset's value), *Uses*. Each is a link that opens the asset. Where used
comes from the dependency index the asset browser already has, so a child is a *user* of its parent
without a line of new code.

A type the registry does not know (the game defines it, and the Studio does not link the game: the schema
dump, beads `.67` and `.71`) is shown **by what its values are**: a number as a number field, text as
text, a switch for a boolean, RON text for the rest, with the same tags. It says so, and it is not a
problem. This is the honest limit of "schema from Rust reflection": the Studio sees the types of its own
registry (Bevy's, Prism's, whatever the app registers).

### One line per edit

Every control writes one line of the file and one undo step (`data::set_field`): setting a field the
asset does not set **adds** it (with the struct around it, `drop: ( chance: 0.5 )`), a drag is one step
(`gesture`), and **a reset arrow or setting exactly what the parent says removes the line** (`data::revert`;
a struct left empty goes with it, so the file stays sparse). **Revert all** is `values: ()` in one step.
Setting the parent is one line (and none when removed); a parent that would make a loop is refused before
anything is written. Comments stay. The view is not built again while a control is dragged (it would take
the control from under the pointer), only when the gesture ends, so the tags then change.

### Validation and Problems

`data::problems_of` gives, with a line each: `data/invalid` (the text does not read), `data/no-type`,
`data/parent-missing`, `data/cycle`, `data/type-mismatch`, `data/unknown-file-field`, `data/dangling-asset`
(a path in the values that does not exist) and what `validate::check` found against the registry's type
(`data/wrong-type`, `data/unknown-field`, `data/unknown-variant`, `data/out-of-range`). What an ancestor
does wrong is that file's problem, not the child's. `prism check` (no Studio) reports the structural ones
for every data asset; the schema ones need the types, which only the Studio has.

The Studio computes them for **every data asset of the project** whenever the library or an open data
document changes (`data_model::sync_problems`, keyed on the asset revision and the open documents'
revisions) and puts the **errors** into Prism's Problems page (`ErrorLog`, source *asset*, owner `data
<file>`, with the file and the line). Fixing the file takes the entry away on the next change.

### New data asset

The asset browser's New row has **Data**: it opens a searchable menu of the registry's types
(`data_types`, the game's first), then the name prompt (`NameAction::NewData`); the file starts as
`( version: 1, type: "WeaponStats", values: () )`, tracked in the catalog. A data asset's context menu
has **New child** (a file with a `parent:` and no values, of the same type); so does the view. This
closes bead `.57`.

### What it costs

Resolving a chain is a few hash lookups and a parse per ancestor (cached by the document's revision or the
file's stamp); the problems of a project's data assets are computed again on a change, which reads each
file once. Not measured at scale (no budget run for S9: bead below).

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

## Play and link (session S7)

Play builds the game with Cargo, starts it **as its own process** (its own window, its own process group)
and talks to it over SLP. The Studio never shares a world with the game: a game that panics, hangs or
loses its GPU device cannot take the editor down, and Stop is a kill.

```
Studio (one process)                                   the game (a second process, cargo build --features studio)
 BuildRunner ─ cargo build [--features studio] ─▶ exe
 Play ── spawn, PRISM_LINK_PORT/TOKEN/PARENT in the env ─────────▶ StudioLink (prism_studio_link)
   │  stdout, stderr (two threads) ◀────────────────────────────── println!, panics, Bevy's fmt logs
   │  prism.hello, then GET /watch (SSE) ◀──────────────────────── tracing layer, profiler, asset reloads
   │  prism.world.snapshot / .entity (only while Live is open) ───▶ answered on the game's main thread
   └─ world.*, registry.* (BRP) ──── through the token ──────────▶ BRP on a private port
```

| Crate | What |
|---|---|
| `prism_slp` | the protocol: the hub (rings of events), the loopback server with the token and SSE, the client. std and `serde_json` only (builds in a second; the test fixture game links it) |
| `prism_studio_link` | the Bevy plugin `StudioLink` and `log_layer`. Bevy only: **no `bevy_prism`**, so a game links it beside its own Prism checkout |
| `prism_studio_core::play`, `::console` | `Play` (the state machine, the threads, the hot-reload tracking) and `Console` (entries, filters, places). No UI |
| `prism_studio::play_ui` | the project bar's controls, the Console and Live pages, the profiler strip, the status item |

### Adding the link to a game

```toml
# Cargo.toml: off by default, so `cargo run` and a shipped build do not have it
[features]
studio = ["dep:prism_studio_link"]
[dependencies]
prism_studio_link = { path = "../prism-studio/crates/prism_studio_link", optional = true }
```

```rust
// DefaultPlugins.set(LogPlugin { custom_layer: prism_studio_link::log_layer, ..default() })   // structured logs
app.add_plugins(prism_studio_link::StudioLink::default().prism_version("0.9"));
```

Play adds `--features studio` when the project's `Cargo.toml` has a feature of that name. Without one the
game still runs and the Console shows its stdout and stderr, but there is no hello, profiler, Live world or
reload confirmation, and the Studio says so. **With no Studio**, the plugin does nothing at all: it only
acts when `PRISM_LINK_PORT` and `PRISM_LINK_TOKEN` are in the environment.

### Play, Stop, Restart, a crash

| | |
|---|---|
| **Play** (`Cmd+R`) | `Building` (the Build page has Cargo's output) → `Starting` (the process runs, hello pending) → `Running`. A failed build is `BuildFailed` with its error count and **nothing starts**. Play does not save: documents are saved with `Cmd+S` and the game reads the disk |
| **Stop** | cancels a build, or sends `SIGTERM` to the game's process group and `SIGKILL` after 2 s; the state is `Stopped`, never a crash |
| **Restart** (`Cmd+Shift+R`) | Stop, then Play again (a build of Rust that changed runs first) |
| **The game ends on its own** | exit 0 is `Stopped`; any other code or a signal is **`Crashed`**: an error toast, an error entry in the Console with the panic's message and a click to its place, the exit code or signal in the bar, the status bar and the tab badge. No editor state is lost |
| **The Studio goes away** | the game ends itself within 2 s (`PRISM_LINK_PARENT`: its parent is not the Studio any more) |
| **The link goes away** | a refused connection is "the game ended" and the process supervisor says how; a stream that goes quiet for 7 s is reconnected |

The state is in the project bar (a chip, and Play / Stop / Restart), in the shell's **status bar** (an item
through Prism's `HostStatus`; a click opens the Console) and as the tab badge.

### The protocol, as built (`slp/1`)

`POST /` is JSON-RPC 2.0, `GET /watch?topics=log,profile,asset` is server-sent events, and every request
carries the session token (`Authorization: Bearer …`): a wrong token is `401` and nothing is answered, on
BRP too. The server listens on `127.0.0.1` only.

| Method | |
|---|---|
| `prism.hello` | `{slp, game, pid, bevy, prism, project_path, capabilities, schema_hash, started_ms}`; answered by the server's own thread, so it answers while the game still loads |
| `prism.ping`, `prism.log.recent {n}` | liveness; the last events (also what is left of a crashed game's last words) |
| `prism.world.snapshot {limit}` | the entities (id, name, parent, component names), capped, with the total; resources and observers are left out |
| `prism.world.entity {id}` | one entity's components as the reflection serialises them (`value: null` for a component that is not reflected) |
| anything else | BRP (`world.query`, `registry.schema`, `rpc.discover`…), forwarded to the game's BRP server on a private port |

Events: `log` (level, target, message, the Rust file and line, the other fields: a Gobo log carries
`script=scripts/game.gobo:17`), `profile` (latest sample only: fps, mean, p95 and max frame ms over the last
120 frames, entity count; **made only while a Studio watches**) and `asset` (an `AssetEvent::Modified`:
`Image`, `Mesh`, `Shader`, and whatever the game adds with `app.studio_watch_asset::<A>()`). The hub keeps the
last 5,000 logs and 256 asset events, so a Studio that attaches late still gets what the game said first.

### The Console

```
[search ……………] [▶ Play | ■ Stop ↻ Restart] [Debug 0] [Info 31] [Warn 2] [Error 0] [Game] [Studio] [Pause] [Clear]
 142 fps   7.0 ms  p95 8.1  max 12.4    312 entities    ▁▂▁▁▃▁▁▂▁▁▁▁   (the profiler strip: 60 samples)
   +0.412 I  volley::logic  spawned 40 enemies                                       logic.rs:88
   +1.019 W  gobo  slow frame in on_hit                                              game.gobo:17
```

| What | How |
|---|---|
| **Lines** | the game's **structured events** (level, target, place), its **raw stdout and stderr** (`println!`, a panic's lines; stderr is a warning, a `panicked at` line is an error) and the **Studio's own notes** (started, linked, stopped, crashed, reloaded). When structured events arrive, a raw line in Bevy's log format is dropped (it is the same line) and the ones already shown are removed |
| **Filters** | a chip per level (Trace is off by default), **Game** and **Studio**, a search (every word must be in the target or the message, any case), **Pause** (the rows stop following; a filter change shows the newest again), **Clear** |
| **Click to source** | a line that names a project file (`src/logic.rs:12:5`, `script=game.gobo:17`, a structured event's file and line) is a row that opens the file at that line in the Text view. A path outside the project (`/rustc/…`) is not a link |
| **Time** | seconds into the run (`+12.345`) |
| **Size** | the last 20,000 lines are kept, the last 250 that pass the filter are drawn (rebuilt at most five times a second) |

### The Live page (the hierarchy mirror)

The game's entities as a tree from `ChildOf`, in entity order, with a fold per parent, and below it the
selected entity's **components' values** (read-only): vectors and small structs on one line, a component
that is not reflected says so. The game is asked for the world **only while the page is on screen** (once a
second; the selection twice a second), so a game with nobody looking pays nothing. At most 3,000 entities are
asked for and 500 rows drawn.

### Hot reload, confirmed

A file that changes under the project while the game runs is expected to be reloaded; the Studio says what
happened to it (a toast and a Console entry):

| | |
|---|---|
| `✓ assets/hot.txt reloaded in the game (112 ms after the save)` | the game's `asset` event for the path (the time is from the file's own modification time, so a slow watcher does not inflate it); for a script, Gobo's `reloaded:` log |
| `✗ the game rejected scripts/ship.gobo: …` | Gobo's `reload rejected` (the old script keeps running) |
| `… saved but the game has not reloaded it` | nothing came back in 6 s (is the game's file watcher on?) |
| `src/main.rs changed: restart the game` | Rust source: only Restart helps (said once per run) |

The game's watcher is often faster than the Studio's, so a confirmation may arrive before the save is
noticed: it is kept for 15 s and claimed when the save shows up. A reload nobody claims is reported after
1.5 s ("The game reloaded X").

### What Play costs

Apple M4 Pro, 48 GB, a **debug** build of the game (Volley: `opt-level = 1`, dependencies 2), the machine
under load from other agents, so each figure is good to a few tens of ms.

| | Fixture game (the scripted check) | Volley (Bevy, Prism, Gobo) |
|---|---|---|
| Play pressed to `prism.hello` answered, **warm** (nothing to compile, or the link crate) | **2.1 s** (build 1.9 s, spawn to hello 0.2 s) | **2.8 s** (Cargo's no-op build 0.4 s, spawn to hello 2.3 s: the game creating its window and loading its scripts; the server answers from its own thread as soon as the plugin is built) |
| after a change to `prism_studio_link` | | 9.8 s (a 5.9 s rebuild of Volley) |
| the very first build of Volley with `--features studio` | | 3 min 48 s (the whole of Bevy and Prism, once) |
| a game log event to the Console (game clock to receipt, same machine) | 3 ms mean | 5 to 18 ms mean, 9 to 30 ms worst (2 to 3 events measured per run: Volley says little) |
| a saved script to its confirmation | | the game reloaded it **394 ms after the write**; the Studio's watcher told us 1.1 s after the write |
| Stop to the process gone | | 530 ms (`SIGTERM` to the group) |

Not measured: the cost of the link in the game per frame (the proposal's budget is 0.2 ms with a profiler
subscription: the sampler is one pass over the archetypes and a sort of 120 numbers every 250 ms, and nothing
at all when no Studio watches), a game that logs thousands of lines a second, a world of 100,000 entities in
`prism.world.snapshot` (it is capped at 3,000 rows).

### Volley as a Studio project

`~/dev/.personal/volley` is a Prism Studio project (`Prism.toml`, `assets/catalog.ron` from `prism check --fix`, the
optional `prism_studio_link` dependency behind the `studio` feature). Since the *Volley 100% Studio* session its
**content is Studio assets** and the game loads them:

| What | Where | Format |
|---|---|---|
| the arena: camera, backdrop, ship, a `formation` group, 40 enemies | `assets/levels/arena.scene.ron` | scene (S4), instances with `at:` and one override each (`root:Enemy.col`) |
| the enemy, its five row variants (gem, colour, row), the ship, the bullet and its two variants | `assets/prefabs/*.scene.ron` | prefabs and variants (S8) |
| the look: the shard (unlit, emissive) and one variant per row, the ship and the shots; the backdrop | `assets/materials/*.mat.ron` | Prism dynamic materials (`shader:`, `parent:`), edited in the hosted Materials panel (S6) |
| speeds, march, fire gaps, lives, points, the field | `assets/data/{difficulty,waves}/*.data.ron`, `ship.data.ron`, `arena.data.ron` | data assets (S9): `hard` is a child of `normal`, `wave_2` of `wave_1` |
| what stays in code | the rules (`scripts/*.gobo`), the glue (`src/logic.rs`), the load (`src/level.rs`) | Rust and Gobo |

`src/level.rs` spawns the arena with **the Studio's own spawner** (`prism_scene::spawn`, the game links the crate), so
what the Studio's viewport shows is what the game spawns. It reads the data assets at start and again whenever one
changes (polled twice a second: save a `.data.ron` while Volley plays and the numbers change; the ship's own
numbers apply when it spawns). `VOLLEY_LEVEL`, `VOLLEY_DIFFICULTY` and `VOLLEY_WAVE` pick another scene, difficulty
or wave. The game plays as before (the same scores under autoplay, the same picture): `cargo run` in Volley, or Play
(Cmd+R) from the Studio:

```sh
cd ~/dev/.personal/prism-studio
cargo run --release -p prism_studio -- ~/dev/.personal/volley   # or Open… in the hub
# press Play (Cmd+R) in the project bar; Volley's window opens beside the Studio
```

What it shows for Volley: the Console has Bevy's start-up lines (`bevy_render`, `bevy_winit`…), Gobo's
`loaded the scripts under …`, Volley's own `data: normal / wave_1 (4 files)`, `level: …`, `formation: …`, and, for each
`log::*` call of a script, a line with the script's place (`[scripts/game.gobo:78]`, a click opens it); Live lists the
entities (the scene's entities carry their names: `Enemy 1.1`, `Ship`, `Formation`…); saving a `.gobo` file
prints `✓ scripts/<file>.gobo reloaded in the game (… ms)` and a toast. Volley's WESL assets do not hot
reload (no `file_watcher` feature in the game, and Prism's asset types are not reported yet, bead `nq1.75`).

The **demo** is `assets/demo/` in Volley, with its own walk (`assets/demo/README.md`): a scene (`gallery`) with a
group, instances with overrides, a variant (`boss`) and a material override; a material variant (`crystal.mat.ron`,
`parent:`); a data asset with a parent (`practice.data.ron`). `VOLLEY_LEVEL=demo/gallery.scene.ron cargo run` plays
the gallery as a round of seven.

Checked by `check/volley.rs` (the scripted check opens a copy of Volley's content: `prism check` is clean, the arena
resolves to 44 entities with 42 meshes and 42 materials spawned, 41 game components kept and counted, an
override is one line and one undo step, the practice asset inherits from `normal`, the crystal opens in the
Materials panel, the gallery is what it says, and the toolbars keep to their lines; skipped, with a note, when
no Volley is next to the Studio; `PRISM_STUDIO_VOLLEY` points elsewhere, `PRISM_STUDIO_CHECK_ONLY=volley` runs it
alone) and by six tests in Volley (`cargo test`). Pictures: `docs/img/volley/` (`viewport_arena.png` and `viewport_gallery.png`, the viewport's own read-back with the gem
look, the group's gizmo and the boss; `game_playing.png`, Volley itself).

The same run without a window, for the record: `PRISM_STUDIO_GAME=~/dev/.personal/volley cargo test -p
prism_studio_core --test game -- --ignored --nocapture` opens Volley as a `Session`, plays it, reads the
console, the profiler and the world, writes a probe script (and removes it), checks the confirmation and stops it.
It is not in the gate (it needs the sibling repositories and a window).

**The embedded game (S13).** The Game tab shows the running game's picture (a frame stream over POSIX shared
memory, Unix only) and forwards the keyboard and mouse while the tab holds the input (click captures, `Esc`
releases). The game needs the `studio` feature and a `prism_studio_link` with `frame.stream` and `input`; while
embedded (`PRISM_EMBED=1`) it has **no OS window at all** (I3b): the link plugin replaces winit's runner with a plain
loop, keeps the primary window entity as a virtual window the Studio resizes through the stream, renders to an
offscreen target and copies it into the ring from the render thread (no Dock icon, nothing off-screen, nothing to
close; there is no *Pop out*, Run Standalone is the way to a window).
`PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=embed cargo run -p prism_studio` plays the built Volley
(`target/debug/volley`, built with `--features studio`) inside the Studio and measures size, rate, delay and input
(through BRP `ButtonInput`); the full check runs it after the Volley part. Without Volley, or a binary, it is
skipped. `cargo run -p prism_studio_core --example embed_probe -- <exe> <cwd> [WxH] [secs] [png]` is the same
stream without the UI and prints fps, delay, input latency and the time to the first picture after a resize. The
picture is the game's own offscreen render, so a locked screen does not blacken it.

**Script analysis is off the main thread (I3b).** `prism_studio_core::worker` is a request/response channel to one
worker thread with versioning, coalescing and cancellation (commands are ordered and never dropped; the latest query
of a *slot* is the only one that counts; an answer made for an older state is dropped; `cancel` and a `Cancel` flag
for long queries). `script_service` puts `ScriptHost` behind it (`Refresh` for the analysis, `Definition`, `Hover`);
`scripts::sync` only sends the text of the open scripts, asks for an analysis 300 ms after the typing paused and
applies the answers that arrive and are still current. Hover, completion and references are more slots of the same
channel. `PRISM_STUDIO_ANALYSIS_DELAY_MS=500` (or `ScriptRuntime::set_delay`) makes every query slow on purpose; the
check types with it and asserts the keystroke frames stay under 30 ms.

### Hosted panels (session S6)

Opening a `.mat.ron` (with `shader:` or `graph:`), a `.pgraph` or a `.vfx.ron` from the asset
browser opens it in **Prism's own panel**: Materials, Nodes (the graph workspace) or VFX. Compute and
Problems are Prism's pages over the Edit World as they are. The **document is the truth**: the panel
edits the asset the Edit World loaded from the document's text, and the bridge
(`prism_studio::hosted`) keeps the two in step.

```
document text ─(overlay)─▶ AssetServer ─▶ the asset ─▶ Prism's panel
      ▲                                                    │ an edit (a drag, a typed number, a node moved)
      └─ replace_text: one undo step ◀─ DocStore ◀─ Prism's save-back, after 150 ms of quiet
```

| Piece | What it is |
|---|---|
| `project_assets` | The Edit World's **default asset source** (registered before `AssetPlugin`): `ProjectReader` serves the text of the open hosted documents (saved or not) and otherwise the file, under every mounted asset root, with directory listings (the `.pgraph` index scans through it). `DocStore` is Prism's `MatSaveStore`: save-back reads and writes the documents, never the disk |
| `hosted::sync` | Once a frame: loads a hosted document's asset, selects it in its panel when it becomes the active document, commits the panel's unsaved edit to the document when it has been quiet for `QUIET` (150 ms: a drag is **one** step), and loads the asset again when the document changed some other way (the Studio's undo and redo, an external change, the Values or Text view). A file saved or changed on disk that the Edit World loaded (a shader, a graph, a texture) is read again |
| Save | The document's: one atomic write by the document manager; a panel's own Save lands in the document. The file watcher's echo is not an external change (S3's rule) |
| Undo | The Studio's pages that edit a document (Hierarchy and the new **Document** page, `Ctrl+Shift+D`) name the shell's host history `studio.doc`: `Cmd+Z`, `Cmd+Shift+Z` and the History tab take the active document's steps, whatever made them. On Prism's own pages the keys stay Prism's (its per-object stacks); an undo there is one more edit of the text. Bead for Prism: a history for built-in pages |
| External change | The document manager's prompts and banner, unchanged: a clean document reloads and the panel follows, a dirty one asks (Keep mine, Take theirs as a step, Decide later) and the panel keeps the user's value meanwhile |
| The preview | One `MaterialPreview` for every hosted material and graph, shown by Prism's panels |
| Not hosted | A `.mat.ron` with `type:` names a Rust type the Studio does not have: the document view says so and keeps the Values and Text views |
| Hot reload | Saving a hosted document while the game plays is the same event as any save: the game's watcher reloads it and the Studio shows `✓ … reloaded in the game` (S7). The scripted check does this with the fixture game standing in for a Bevy game that reports the reload |

The strip above a hosted document says which panel edits it, whether the asset loaded (and why not)
and has *Show in Materials*. Toasts now sit **inside the zone's bottom right**
(`ToastPlacement::InsideZone`), no longer over the document area (bead `.52`).

## Undo, history and recovery (session S10)

One model, three views. Nothing new holds edits: every document keeps its `DocUndo`, the session its
`ProjectUndo`; S10 puts them on **one clock** and adds the safety net on disk.

**The timeline.** `undo::stamp()` is a process-wide counter: every document step and every project
group gets `(seq, at)` when it is recorded. `Session::timeline()` is those steps sorted by `seq`,
one entry per step, a cross-document group (Apply to prefab, Make unique, a rename that rewrites
referrers) merged into one entry. `Cmd+Z` still follows the focus (the focused document's stack; the
project stack with Assets focused). *Edit ▸ Undo (project)* takes the **newest applied** step of
any document or of the project stack; *Redo (project)* applies the step that was **undone most
recently** (every step remembers when it was undone), so it is always the reverse of the last undo.
A click on a History row (*jump*) walks one step at a time to just after that entry: undo while the
newest applied entry is after it, redo (oldest first) while an undone one is at or before it. It
stops, and says why, at the first step that cannot be done (a document with later edits of its own).

**Branches are truncated, and say so.** A new edit drops the undone steps of *its* stack, as
always, and the timeline gets a *3 steps dropped* row where it happened (a stack that is cleared
because its file was rewritten or changed on disk says the same). Undone steps of other
documents stay redoable. One branch, no tree: simple, and nothing is dropped silently. Limit: a
project operation that rewrites a *clean open referrer* reloads it and drops its stack (S3's rule);
the note makes it visible, keeping the stack across such a rewrite is a follow-up.

**Closed documents keep their stack** for the session (the last 64 closed clean documents). Reopening
restores it if the file is the text it was closed with; any other text drops it. Undoing a closed
document's step reopens it.

**The History panel** (`Window ▸ History`, `Ctrl+Shift+Y`, *Edit ▸ History*; a dock tab beside
Properties). *Project*: the rows newest first (name, files, a small diff summary like `+120 B −40 B ·
3 edits` or `3 files`, relative time), undone rows dimmed, the Undo/Redo (project) buttons.
*File*: the saved versions of one file (*Show history* in Assets and Properties opens it on that
file), a diff against the text now, *Restore* (an ordinary undoable edit). *Live edits*: the play
change set.

**`.prism/history`** (per project):

```
files/<key>/<unix-ms>-<save|base|discarded|replaced>.snap   raw text of the file
recovery/<key>.unsaved                                      "#prism-history v1 base=<fnv64> at=<ms>" + the unsaved text
```

`<key>` is the project-relative path with `%` → `%25` and `/` → `%2F`. A save writes a `save`
snapshot (the first save of a file also keeps the text it replaced as `base`); *Don't save* on close
writes `discarded`; a restore writes `replaced`. **Autosave** writes only `recovery/`: about every
30 s while a document is dirty (the timer starts with the first unsaved edit), never the file. A
save, a close, a clean shutdown, or undoing back to the saved text removes it. After a crash the
next *open* finds the files and shows **Restore unsaved changes**: a row per document with the size
of the change, the diff of the picked one, *Restore* (an undoable edit; the document is open and
unsaved) or *Discard* per document, *Restore all*, *Discard all*, *Decide later* (they stay). A file
that changed on disk since is marked. Limits (`history::Limits`): 40 snapshots per file, 30 days
(the newest 3 are exempt), 32 MB in all, oldest first, pruned when a project opens.

**The play change set.** Edits made to a running game (Properties) are `LiveEdit`s in the session;
the UI editor's live preview saves the UI document or style sheet to disk while a game runs, so
the first such save remembers the text before it. *Stop* and *Restart* open **Keep 3 live edits?**:
a ticked row per change (click to untick), *Keep selected*, *Discard all*, *Cancel*. Keep writes the
ticked component edits into the open scene as **one undo step** ("Keep live edits"); an unticked
document goes back to its text before the game wrote it (an undoable edit, saved again so the
game reloads it). The input editor has no live edits: its live view is read-only. *Live edits* in
the History lists the same set.

**The audit** (`crate::audit`). Every command enum has a table written as an exhaustive `match`
(no `_` arm), so a new command does not compile until it says how it is undone: `Doc` (a step of
its document), `Linked` (several documents, one group), `Project` (a file operation group),
`Delegates` (to another enum), or `Not(reason)` (view state, a running process, a lifecycle
command, a save, undo itself). The scripted check `history` classifies all of them, then runs a
sample of the mutating commands of the asset browser, the scene model and the input editor on a
fixture project: each must change something, give every file and document back with one project
undo, and do it again exactly with one redo. The audit found the *main scene* (a write of
`Prism.toml`) outside any stack; it is a project step now (and the manifest is read again after an
undo or redo).

## Editor layout (proposal)

**Status: phase 1 of the layout proposal (2026-12-12), superseded by [`studio-ux.md`](studio-ux.md) (design pass 2, the full
flow spec: every panel, the Studio-owned shell and dock tree, the editor-wide play mode, the sessions).** Nothing of this
is built. This section is kept as the record of phase 1; where it differs, `studio-ux.md` §16 lists what changed (view
modes moved into the viewport, no Live tab, the Studio owns the shell instead of asking Prism for insets, a Studio-owned
dock tree). The mockup is [`mockups/editor_layout.html`](mockups/editor_layout.html) and its pictures are in
[`img/layout/`](img/layout/); the phase-1 pictures that were here were replaced by pass 2's.

### The problem

The window S2 built is a **page-swapping central zone beside one right zone** (see "What is on screen"). Three
things follow from it, and they are what makes it feel unlike Unity, Godot or Unreal:

1. The **viewport is a view of a document** (S5: Viewport, Values, Text). Open a material and the scene is gone.
2. Everything else is one **column of pages** (Assets, Hierarchy, Console, Live, Build…): you cannot see the
   Hierarchy and the Assets, or the Console and the viewport, at once.
3. **Build and Play are mute.** Play shows "compiling"; Cargo's output is a page you have to go and open, and the
   status bar has no build item (the build status is in the project bar, `nq1.41`).

### The layout

```
┌ top bar: menus · project · branch ········ ▶ ■ ↻  [state chip] ········ Lit|Unlit|Wire · ▯ ▭ ▯ · Layout ▾ · ⌘K ┐
├ left dock ──────┬ centre ─────────────────────────────────────────────────┬ right dock ──────────┤
│ Hierarchy       │ document tabs: arena.scene.ron • | gallery | boss        │ Details | Material • │
│ ─────────────── │ ┌ viewport (always here for scenes) ───────────────────┐ │   | History         │
│ Assets          │ └──────────────────────────────────────────────────────┘ │ (the shell's zone)   │
│                 │ bottom dock: Console | Build output | Problems | Live    │                      │
├─────────────────┴──────────────────────────────────────────────────────────┴──────────────────────┤
│ status: ⟳ Compiling bevy_pbr 312/540 ▓▓▓░░ · game link · selection · unsaved · ✖ 0 ⚠ 3 · 🔔 ⚙         │
└────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Left dock**: Hierarchy over Assets (two panels, each with its own tab strip, so one can later be dragged).
  312 px by default; the asset grid becomes a list with small thumbnails at that width.
- **Centre**: document tabs, then the stage. A scene, prefab or variant **is** the viewport and each tab keeps its
  camera and selection (S5, unchanged). The bottom dock sits under the centre only (the side docks run full height).
- **Right dock**: Details of the selection (today's Details, taken out of the Hierarchy page). A material or a data
  asset opens as one more tab.
- **Bottom dock**: Console (S7), **Build output (new)**, Problems, Live (S7). Collapses to its 31 px tab bar.
- **Status bar**: build progress, game link, selection, unsaved count, error and warning counts.
- **Top bar**: menus, project, **Play / Stop / Restart centred** with a state chip, view modes, dock toggles, Layout
  menu (presets, reset), the palette.

### Where each editor opens

| Opens | In | Why |
|---|---|---|
| Scene, prefab, variant | centre tab = the viewport | it is the viewport; S4, S5 and S8 stay as they are |
| Material (`.mat.ron`) | right dock, tab *Material* | Prism's Materials panel is built for a 360 to 520 px column, and you tune a material **looking at the scene** |
| Data asset (`.data.ron`) | right dock, tab *Data* | a tree of values like Details |
| Shader graph, VFX | centre tab, **viewport pinned at its left** (shown) | a canvas needs width; **needs a Prism change** (below). Until then: the right dock with *Maximize* (the shell has it) |
| Script, text, a RON file in Text view | centre tab replacing the viewport | no scene to show; the first tab brings it back |

The rule is one sentence: *the viewport is never covered by something you only need a column for.* A document that
needs the width gets the centre, with the viewport pinned beside it (a toggle on the tab strip, on by default for
graphs and effects, off for text).

### What Prism's shell offers (read from the source, not changed)

Read in `ux/v0.8` (worktree `3534d03`), `crates/prism_inspector/src/{shell,widgets/kit,panels/nodes}`:

| Piece | What it is | Consequence for the layout |
|---|---|---|
| The zone | one absolute row anchored to the **right edge, from y = 0 to the status bar**: a split handle and the zone; width 360 to 960 (default 520), `maximized` fills the window (`ShellLayout`, `build.rs::build_tree`) | it is the **right dock**, and its **top is the window's top**: a Studio top bar cannot run over it |
| The zone's chrome | accent stripe 3, header 40 (breadcrumb, palette pill), group tabs 38, sub-tabs 36, then the page | 114 px of chrome above a page. The mockup's right dock has one 36 px strip: that needs a Prism option (below) |
| The drawer | at the bottom **of the zone**, a **closed enum** `DrawerTab { Problems, Code, History }` | not the bottom dock: the Studio builds its own and leaves the shell's closed (`drawer_open = false`) |
| The status bar | window-wide, 24 px: fixed items (view mode, selection, pixel, NaN, compile, unsaved, GPU, errors, frame ms, drawer toggle, bell, gear) and **`HostStatus`** in the middle: `id`, icon, text, tone (`Busy` shows a spinner), tooltip, click = `Page` / `Command` / `Message`, order | the build item and the game item fit today; **no progress bar** and no left or right placement; several fixed items are about Prism's game viewport and mean nothing here |
| `ShellLayout` / `UiPrefs` | `width`, `maximized`, `drawer_*`, `inset_viewport`, per-group `sub_tabs`; written to `ui.ron` (`PRISM_UI_PREFS`) only when a field differs | the right dock's width and tab are persisted by the shell already; the Studio does not copy them |
| Kit widgets | `SplitHandle` / `spawn_split_view` (`SplitChanged`, 4 px handle, double click resets, arrows resize), `TabBar`, virtual table, tree, `ContextMenu`, `Tooltip`, `ToastPlacement` | enough for fixed docks with splitters and tab strips |
| Free docking | the **dock tree is U13, "optional, only if still wanted", not built** (3 sessions, `docs/ux-overhaul-proposal.md` §3.1) | no dragging a tab to another dock in the first version |
| The graph workspace | "a root of its own, **left of the shell's zone**": it opens over the whole area left of the zone, with its own blackboard and drawer; Overlay mode keeps it over the scene | it would cover the left dock and the viewport; a centre tab needs it to take a host rectangle |

The Studio already owns what is left of the zone: `StudioRoot` fills the window left of it (`layout_root`: `right =
ShellLayout.width`, `bottom = STATUS_H`), and the toasts follow `ShellMetrics.zone_width`.

### How it maps (recommended)

**The Studio owns the left dock, the centre and the bottom dock; the shell's zone is the right dock.**

| Dock | Built by | From |
|---|---|---|
| Left | `prism_studio::dock` (new): `Dock` node + `SplitHandle`s + a panel with a tab strip | the **bodies** of the Hierarchy (S4) and Assets (S3) pages: the builders already take `(world, body)`; `assets_ui` needs a width-responsive layout (it was made for 520 px) |
| Centre | `dock` + today's `workspace.rs` | the document tabs, the viewport node (S5) or the document view (Values, Text, data, hosted strip) |
| Bottom | `dock` | Console and Live bodies (S7), Problems (the Studio's own list: build diagnostics, S9 asset problems, the shell's `ErrorLog`), **Build output (new)** |
| Right | the shell's zone, unchanged | the Studio group keeps **Details** and **Document**; Hierarchy, Assets, Build, Console and Live leave it. Prism's own pages (Materials, Nodes, VFX, Compute, Problems) stay as its groups |

The model is one resource, `DockLayout` (below), and the pages' shortcuts (`Ctrl+Shift+A/H/C/L/B`) **focus the
panel** instead of switching a page. `revs.pages` keeps driving rebuilds; a hidden panel is not built (the shell's
own rule, "closed means free").

**The top bar.** It can only span what is **left of the zone** today (the zone runs from y = 0), so the Studio's
bar sits over the left dock and the centre and the shell's 40 px header (breadcrumb, palette) is its right end:
visually one bar. Centring Play then centres it on the Studio part (1228 px of 1600): menus and the project chip
(about 560 px) plus the 270 px group fit with a little room at 1600 px; below about 1400 the menus fold into one
button and the project chip into its icon. The mockup shows the bar across the whole window, which needs the Prism
change **inset** below.

**Phase 2 order (proposed).** E1: `DockLayout`, the docks and splitters, persistence, toggles, Hierarchy and Assets
into the left dock, Details out of Hierarchy. E2: the bottom dock with Console, Live, Problems and **Build output**,
the status items, Play focusing the right tab. E3: the top bar (menus, centred Play, view modes) and the Layout
menu. E4: the centre stage rules (pin the viewport beside a document), after the Prism changes that it needs.
Each step keeps the scripted check green (it opens pages by id today) and adds layout checks (sizes, hide/show,
persistence round trip).

### What Prism would have to change (asks, none needed for E1 to E3)

1. **Insets.** `ShellInsets { top, bottom, left }` (a host reserves a strip): the zone starts below the Studio's
   bar and the status bar spans between insets. One change that gives the full-width top bar, and a rectangle
   for the next item.
2. **Graph workspace in a host rectangle** (`WorkspaceRect` or a root the host places) so it fits a centre tab
   beside the pinned viewport instead of covering everything left of the zone.
3. **Compact zone chrome**: hide the header and the group strip (the palette stays on `⌘K` and the top bar), so
   the right dock is a tab strip and a page.
4. **Host drawer tabs** (`DrawerTab` as an open set) *or* nothing: the Studio does not need it.
5. **Status items**: `StatusItem::progress(f32)` (a thin bar), and a profile that **hides Prism's viewport items**
   (view mode, pixel, NaN, GPU) in a host.
6. **Hide the zone** without closing the shell (`ShellLayout.zone_visible`): today only `open` (all of it) and
   `maximized` exist. A Studio-side `Display::None` on the zone row would work until it is rebuilt by a layout
   change; E1 starts by checking that, and falls back to width 0 if the shell insists.

### Persistence

Two files, because two things are saved:

| File | What | Where |
|---|---|---|
| **`layout.ron`** | the arrangement: which docks show, sizes, the active tab of each panel, the split of the left dock, the preset name | per user, next to `recents.ron` (`PRISM_STUDIO_CONFIG_DIR`) |
| `.prism/session.ron` | what is open: document tabs, the active one, each scene's camera (bead `prism-studio-9td`) | per project, like the shell's `.prism/ui.ron` idea |

```ron
// ~/.config/prism-studio/layout.ron
Layout(
    version: 1,
    preset: "Default",
    left:   Dock(open: true,  size: 312, split: 0.41, tabs: [["hierarchy"], ["assets"]]),
    bottom: Dock(open: true,  size: 272, tab: "console"),
    right:  Dock(open: true),             // width and tab are the shell's (ui.ron): not copied
    pin_viewport: Some(true),
)
```

The right dock's width, its active group and sub-tab stay in the shell's `ui.ron`, so there is one source of truth
for them. Writes are debounced (500 ms after the last drag), atomic, and only when a field changed (the shell's own
rule for its prefs). Reading is forgiving: unknown fields are ignored, a size is clamped to its limits, and a window
smaller than the docks' minimums collapses the bottom dock first, then the left. A project can bring a layout of
its own (`.prism/layout.ron` wins over the user's), for a team that wants everyone on the same arrangement; not
needed for the first version.

**Presets** (the Layout menu): *Default*, *Tall viewport* (bottom collapsed, left 260), *Assets* (left 480, Assets
taller), *Debug* (bottom 420 with Console and Live), and **Reset layout**. Saving your own preset is later.

### Hide and show

| | |
|---|---|
| Each dock | has a visible flag; **a hidden dock takes 0 px** (no rail), and showing it restores its last size and tab. The left dock's panels each fold to their header |
| Toggles | the three icons in the top bar, the Window menu, palette commands (*Toggle left / bottom / right dock*), and keys: proposed `Cmd+Alt+1`, `Cmd+Alt+2`, `Cmd+Alt+3` (left, bottom, right; `Cmd+B` is Build here, so VS Code's key is not used) |
| Bottom dock | collapses to its tab bar (the chevron, or a double click on the bar); a click on a tab opens it again; Play and a failed build open it on the right tab by rule |
| Maximise | `Shift+Space` over a panel (Unity's key) makes it fill the stage; again or `Esc` brings it back. The shell's zone already has *Maximize* |
| Focus mode | hide all three docks: the viewport and the status bar only |
| Cost | a hidden panel is **not spawned**; hiding is free, showing rebuilds the panel's body (the page-builder rule of S2) |

### Build progress

**What exists.** `prism_studio_core::build` runs `cargo build --message-format=json-diagnostic-rendered-ansi`
and already sends typed events: `Progress { completed, current }` (the number of `compiler-artifact` messages and
the crate Cargo says it is compiling), `Diagnostic` (with spans), `Output` (Cargo's stderr lines and the program's)
and `Finished`. `BuildState` keeps them. What is missing is a **total**, and a place to see any of it while Play
runs.

**The format.** The request mentioned `json-render-diagnostics`. That mode makes Cargo print the diagnostics itself
(human text on stderr) and leaves only other messages as JSON, so the Studio would lose the spans it uses for
errors, the count and click-to-source. **Keep `json-diagnostic-rendered-ansi`**: each diagnostic arrives as JSON
*and* carries its `rendered` text with ANSI colours, which is what Build output prints.

**The total.** Measured here (Cargo 1.99, stable):

| Way | Result |
|---|---|
| `cargo build --unit-graph` | **refused on stable** ("only available on the nightly channel") |
| `RUSTC_BOOTSTRAP=1 cargo build --unit-graph -Z unstable-options` | **works on stable**: for `prism_studio` **511 units** (422 packages, 39 build-script runs) in about **0.2 s** (offline, warm). Used **only for this query**, never for the real build |
| count against it | on a small build: 12 units in the graph = **9 `compiler-artifact` + 3 `build-script-executed`**: they match exactly. Every artifact carries `"fresh": true/false`, so a no-op build reaches 100 % at once |

So: **`done = compiler-artifact + build-script-executed`, `total = units in the unit graph`**, taken just before
the build starts (the same command line plus `--unit-graph`). The status reads `Compiling bevy_pbr 312/540`.

Fallbacks, in order (the bar is never wrong, it is only less precise): (1) the unit graph; (2) the **previous
build's total** for the same key (profile, features, `Cargo.lock` hash), kept in the Studio's per-project state
(`target/` is the user's, so it goes in `.prism/`); (3) no total: an animated bar and just the count (`312 done`).
`RUSTC_BOOTSTRAP` is a hack Cargo may one day close; that is why (2) and (3) exist and why the real build never
sets it.

**Time left.** Units are not equal (`bevy_pbr` is minutes, `itoa` is a blink), so a percentage by units is not a
time. Show **elapsed** always and **"about 50 s left"** only when a previous build of the same key exists, from
its duration scaled by the unit fraction, with a `~`. Without one, no estimate.

**Build output (the bottom tab).**

- One list for Cargo's two streams and the diagnostics, in order. A **diagnostic prints its `rendered` text**; the
  ANSI is parsed to styled spans (SGR 0, 1, 4, 30 to 37, 90 to 97; the 24-bit forms are ignored), in the shell's
  tokens so it follows the theme: Compiling green, warning yellow, error red, `-->` and line numbers blue.
- **Clickable `file:line:col`**: a diagnostic's primary span gives the place exactly (it is structured); in plain
  lines the `--> path:l:c` pattern is found by the same function the Console uses for "Click to source" (a
  project file opens in the Text view at the line; `/rustc/…` and registry paths are not links).
- The row model and the virtual drawing are **the Console's** (last 20,000 lines kept, the last 250 that pass the
  filter drawn, rebuilt at most five times a second): Build output is a second source for the same list, so it
  costs no new widget.
- Header: the progress (count, bar, percent, elapsed, left), filter *All / Warnings / Errors*, **Cancel** while it
  runs (`Cmd+.`), *Build*, *Clear*, *Copy all*. A scroll that is not at the end stops following (the Console's
  Pause rule).

**Status bar and the top bar chip.** One `HostStatus` item `studio.build` (tone `Busy` for the spinner while it
runs, `Ok` or `Error` after; text `Compiling bevy_pbr 312/540`, with `58%` until the shell can draw a bar);
**a click runs a command that shows Build output**, expanding the dock. The top bar's chip says the same short text.
The UI is refreshed at 10 Hz at most (artifacts arrive in bursts of tens). The Cargo side costs nothing: about 540
small JSON lines per full build.

**What Play does with the tab.** Play pressed: if the build takes longer than 1.5 s the bottom dock shows **Build
output**; when the game links, it goes back to what the user was on **unless they chose another tab meanwhile**
(a Play never steals a tab you clicked). A failed build opens Build output and Problems shows the count, and Play
becomes *Play last good build* (§4.5). The game's window opens beside the Studio, as today.

### Open questions (also in the mockup)

1. Hierarchy and Assets **split on the left** (shown) or Assets along the **bottom** like Unity's Project window
   (wider grid, but it takes the Console's place)?
2. **View modes in the top bar** (as asked, shown) or in the viewport's own toolbar (Unity, Godot)? They are the
   viewport's, so the second is where one looks for them.
3. Material and data in the **right dock** (shown, cheapest and what Prism's panels are built for) or always a
   centre tab?
4. Bottom dock under the **centre only** (shown) or the **full width** (Unreal)?
5. The full-width top bar needs a Prism **inset**; until then the bar ends at the shell's header. Wait for Prism,
   or ship the bar as it fits today?
6. Is a **dock tree** (drag a panel to another dock) wanted at all, or are fixed docks enough? It is Prism's U13,
   three sessions.

## Checks

`crates/prism_studio_core/tests/play.rs` (the fixture game as a real process: hello, logs, stop, crash, signal,
no link, hot reload, the Live questions, an orphan), `tests/play_session.rs` (real `cargo build`s: the feature,
restart, a failed build, a cancelled one, the session's tracking of saves), `prism_slp/tests/link.rs` (the
server and client over sockets: token, stream, BRP through the token), `prism_studio_link/tests/` (a real
headless Bevy app: hello, structured logs with file and line, a profiler sample, the world and an entity's
values, BRP behind the token; and that the plugin adds nothing without the environment). The scripted check
(below) plays the same fixture game from the window.

## Checks

```sh
scripts/gate.sh                                   # fmt, clippy -D warnings, every test
PRISM_STUDIO_CHECK=1 PRISM_STUDIO_SHOTS=docs/img/s9 target/release/prism-studio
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
closes a dirty document (asks; cancel; don't save); checks the ownership rule; closes the project. Since S8 it also runs the Studio 0.2 gate scenario (`check/instances.rs`, 363 checks in all): a pedestal prefab, a red variant, three instances with overrides, Apply to prefab, undo of the group from the other file, a clean diff on disk (the prefab by one line, the hall by the override that left), orphans, a sealed field, a prefab that cannot contain itself, a variant's own tab, a material's per-instance field and Make unique. Since S9 it also runs the data-asset scenario (`check/data.rs`, **423 checks** in all): a base weapon, a child and a loadout of a type the Studio does not know; source tags from the chain; an edit is one line and one undo step (a drag too), a revert takes the line away, Revert all; the parent's edit reaching the child; where-used; a loop refused; New data asset (the type picker) and New child; validation reaching Problems and leaving it when fixed; the saved diff is the line meant. (The hosted panels' step *mine comes back in the panel* (Cmd+Z after Take theirs) timed out in 3 runs while S9 was written, twice with the data-problems system inside the `Update` chain and once after it was moved to `PostUpdate`; with it in `PostUpdate` it then passed 4 of 5 runs and 4 of 4 with it removed. The S9 code touches neither the bridge nor undo, so this is taken as a pre-existing timing dependence, **not proven**: bead `.103`.)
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

## Deviations (S7)

Session S7 (bead `prism-studio-nq1.12`, with `.27`, 2026-12-12). New crates `prism_slp` and `prism_studio_link`,
`prism_studio_core::{play, console}`, `Session::{start_play, stop_play, restart_play}`, `prism_studio::play_ui`
(the project bar's controls, the Console and Live pages, the profiler strip, the status item), the scripted check in
`check/play.rs`, and a fixture game (`prism_studio_core/tests/support/fixture_game.rs`) that the core's tests and
the check both launch. Tests: 10 + 8 in `prism_slp`, 6 + 4 + 1 in the core's play tests, 6 for the console, 3 for
`Play`'s reload logic, 3 in `play_ui`, 2 for the plugin in a headless Bevy app; the scripted check is **274 checks**
(was 223), 51 of them new. How to use it is in "Play and link (session S7)".

### What differed from the plan

| Where | Plan | What S7 found or chose | Consequence |
|---|---|---|---|
| §2.3 the token | BRP provides it | It does not (S0). `prism_slp`'s server is the only listener on the port the Studio picked; BRP runs on **a private port** the plugin picks and the server forwards `world.*`, `registry.*`, `rpc.*` to it, **after** the token check. A wrong token is `401` on BRP too (tested) | Any BRP tool can attach, with the token in `Authorization: Bearer …` |
| §2.3 the control plane | JSON-RPC over loopback HTTP "(a Unix socket where available)"; a shared-memory data plane | Loopback HTTP and SSE only. No Unix socket, no data plane (no frames to carry yet) | S13 builds the data plane |
| §2.3 `prism.*` methods | twelve of them | `prism.hello`, `ping`, `log.recent`, `world.snapshot`, `world.entity`, and three event streams (`log`, `profile`, `asset`). `prism.log` is the `log` stream (the game never pushes: the Studio watches). **Not built**: `asset.reload`, `asset.patch`, `scene.apply`, `script.reload`, `script.eval`, `play.control`, `profile.subscribe` (the stream is on while a Studio watches), `frame.subscribe`, `pick`, `test.run` | Bead `nq1.70` |
| §4.1 `prism_studio_link` | the `StudioLink` plugin, a runtime crate | A Bevy plugin on **Bevy only** (and `prism_slp`): it must not depend on `bevy_prism`, because a game links it beside its own Prism checkout (Volley uses `../prism`, the Studio builds on a worktree: two copies would be two sets of types). So it cannot report Prism's own asset types; the game adds them with `app.studio_watch_asset::<A>()` | Bead `nq1.75` |
| §2.3 `prism.hello` | game to Studio | A Studio request (S0). It is answered by the **server thread**, not the game's main thread, so it answers while the game still loads: 195 ms after the spawn for the fixture, 2.3 s for Volley (the plugin is built when `App` is built, after the window and the scripts) | A game that hangs before building its plugins has no link, and the Studio says so after two minutes |
| the log stream | "structured log events with source" | A `tracing` layer the game passes as `LogPlugin::custom_layer = prism_studio_link::log_layer` (`LogPlugin` is the only place a layer can be added). Without it the game's output is still read from stdout and stderr and parsed (Bevy's default format), minus the file and line and a script's place. When both exist the raw copy of a Bevy line is dropped. Records that came through the `log` crate (wgpu, naga) carry `log.target`, `log.file` and `log.line` fields, which become the target and place | `RUST_LOG` of the Studio reaches the game: the level a game logs at is the game's |
| §3.4 "Play from here", "Play scene", "Play project" | `prism.play.control` | **Play** (the project), **Stop**, **Restart**. Nothing starts at a camera, an entity or a scene | Bead `nq1.70` |
| §2.2 the toolbar | a play toolbar docked in the Studio | Play, Stop and Restart are in the **project bar** (with a state chip) and at the top of the Console; `Cmd+R` and `Cmd+Shift+R`. The game is in its own window, as the MVP says | The embedded game view is S13 |
| §4.2 the hierarchy mirror | the Hierarchy page shows the running world | A separate **Live** page (`Ctrl+Shift+L`): a tree from `ChildOf` and the selected entity's values, read-only, asked for only while the page is on screen. The Hierarchy page is the scene document's. Resources and observers (entities in 0.20) are left out, and the profiler's entity count leaves them out too | Bead `nq1.73` |
| live values | read-only, then editable as a live patch | Read-only; reflection's own serialisation, one line per small struct. A component that is not reflected says so | Edits and Keep/Discard are the patch algebra (S8) |
| §1.9 the status bar | the build and play state in the status bar | **`HostStatus`** (Prism's U8t landed since S2): one item, `studio.play` (state and fps, tone by state, a click opens the Console). The build status is still in the project bar (bead `nq1.41` has the news) | |
| §2.8 "the game crashes or hangs" | the exit status, the last log lines, the backtrace | A crash is told from a stop (a Stop is `Stopped`, an exit with a code or a signal is `Crashed`): an error toast, an error entry with the panic's message and a click to its place, the exit code or the signal in the bar, the status bar and the tab badge. The last lines are the Console. `RUST_BACKTRACE=1` is set for the game, so the backtrace is in the console. **A hang is not detected** (a game that does not answer a frame is not told apart from a slow one) | |
| §2.3 "a dead Studio is a closed socket, not a hung frame" | | Also the other way: a game whose parent is not the Studio any more ends itself within 2 s (`PRISM_LINK_PARENT`, unix) | tested with a fake parent |
| hot-reload confirmation | the game reports the reload | `AssetEvent::Modified` of `Image`, `Mesh`, `Shader` and the types the game adds, and **Gobo's `reloaded:` log** (the scripts plugin polls the directory, no asset event exists). The game's watcher is often **faster than the Studio's**: a confirmation is kept 15 s and claimed when the save is noticed, and the latency is measured from the file's own modification time | The Studio's watcher did not watch the **Gobo scripts root** unless it was inside an asset root (Volley's is `scripts/`): it is watched now (`watch.rs`) |
| Play and unsaved documents | | Play does not save: the game reads the disk. A dirty document is not in the game | Bead `nq1.76` |
| `PRISM_DUMP_SCHEMA` | the Studio reads the dump | The hook is in `StudioLink` (writes BRP's `registry.schema` and exits; 8 to 25 ms in S0). The Studio calls it after every build with the link; beside the JSON the game writes its component types as Details reads them (`prism_scene::game_types`, kept in `.prism/schema/types.ron`): field order, docs, ranges, choices and defaults | Done (`nq1.67`) |
| the picture | window shots of the Console, Live and the crash | **Not seen.** The screen was locked: the three shots of the check (`play_console`, `play_live`, `play_crashed`) were black and were deleted. The pages' content is checked by the model and by what is on screen (text and rows), not by eye | Bead `nq1.79` |
| `scripts/gate.sh` | | formats and tests `prism_slp` too, and formats `prism_studio_link` (its tests build Bevy, so `--core` leaves it out) | |

### Sessions affected

- **S6** was done after S7 (see "Deviations (S6)"): its remote backend (`InspectorBackend::Remote`) would ride this link.
- **S8**: live patches (`prism.asset.patch`, `prism.scene.apply`), the Keep/Discard change set and Play from an entity need the protocol methods of `nq1.70`.
- **S13**: the data plane and the embedded game view reuse the port, the token and the supervisor of `Play`.
- **S14**: the build for export is Play's build without `--features studio`.
- **S16**: the profiler's remote views come over `profile` events; today only the frame time and the entity count.

### What remains

Beads under `prism-studio-nq1`: `.69` (Play settings in `Prism.toml`), `.70` (the other `prism.*` methods), `.71` (render-app BRP port, schema hash, the Studio reading the schema dump), `.72` (Console follow-ups), `.73` (Live page follow-ups), `.74` (profiler beyond frame time), `.75` (**Prism**: hot-reload signals for its asset types; Volley's WESL), `.76` (Play and unsaved documents), `.77` (Play off unix), `.78` (the loop wakes while a game plays), `.79` (the pictures). Not tested in S7: Windows and Linux, a game with thousands of log lines a second, a world of 100,000 entities, a Studio killed with `kill -9` while a game runs (the orphan watch is tested with a fake parent), a game that hangs.

## Deviations (S6)

Session S6 (bead `prism-studio-nq1.11`, 2026-12-12). New: `project_assets`, `hosted`, `hosted_ui`
(`prism_studio`), the Document page, `check/hosted.rs`. Tests: 5 unit tests for the project files,
2 for the bridge's paths; the scripted check is **308 checks** (was 274), 34 of them new (and the hosted panels' steps run
in isolation with `PRISM_STUDIO_CHECK_ONLY=hosted`; one more is inside the Play section). No picture of it
was seen: the screen was locked and the shots came out black (bead `.79` family, new bead below).

### What differed from the plan

| Where | Plan | What S6 found or chose | Consequence |
|---|---|---|---|
| §4.2 `InspectorBackend` | panels read and write through a backend | There is none in v0.8. The seams that exist are the **asset source** (what the panels load) and **`MatSaveStore`** (where save-back writes: materials, effects and graphs alike). Both are Studio-owned now, so the panels are hosted with no change in Prism | The remote backend is still S7 follow-up work (`nq1.70`) |
| "the panels edit the file" | file-first | The panels edit the **asset**, and the Studio commits what Prism's own save-back would write into the **document** after 150 ms of quiet. The text is Prism's (one line, comments kept), the step is the document's | A panel's *unsaved* mark clears at the commit; the dirty dot is the document's. *Reset to file value* is relative to the document's text, not the disk's |
| one undo | per-document undo through the host scope | Through the host scope on the Studio's own pages (Hierarchy, Document). Prism's pages cannot name a history (`Page::history` is for host pages), so there Prism's stack runs and each undo becomes one more edit of the document | Bead: a `set_history` on built-in pages (Prism) |
| one shared preview | the same preview everywhere | One `MaterialPreview` for all hosted documents, **in Prism's panels only**. A big preview in the document area would need a second `ViewportNode` on the same camera (they fight over its target size) | Bead |
| §6 S6 scope | Materials, VFX, graph, Compute, Problems | Materials (dynamic `.mat.ron`) and the graph workspace are **exercised**. VFX is wired (asset, a looping `VfxPlayer` marked `HostedPreview`, selection, save-back) but **not exercised**: an effect names Rust modules the game registers, and there is no fixture. Compute and Problems are Prism's pages over the Edit World; Problems shows a hosted material's shader errors. Nothing hosts them against the game | Beads |
| Rust-typed materials | all `.mat.ron` | Only `shader:` and `graph:` materials (data). `type:` needs the game's types | Bead (with `nq1.66`, `.67`) |
| unsaved text | every open document | Only **hosted** documents are in the overlay; a `.wesl` edited in the text view reaches the Edit World when it is saved (the Studio reads it again on save) | Bead |
| `.52` toasts | host-set anchor | `ToastPlacement::InsideZone`, set once | closed |
| `.75` hot reload for Prism types | | Not solved here (it is Prism's): the check's confirmation uses the fixture game, which watches `materials/glow.mat.ron` itself | stays open |
| a shader that reloads | the panel shows the new look | The asset server takes the old shader away for a moment: in a loaded world Prism logs one `prism_material_glow_main: shader could not be loaded` and the entry **stays in Problems** though the pipelines come back ready (the check waits for ready pipelines) | Prism bead: clear that entry when the pipeline compiles |
| the picture | window shots | **Not seen** (locked screen) | Bead |

### Sessions affected

- **S8**: patches over a hosted material are one more edit of its text; `prism.asset.patch` would feed the same asset the panel edits.
- **S10**: the document's history (labels from both origins) is what a recovery view shows.
- **S11, S12**: a Gobo `.gobo` document is a document like the others; the overlay is where an unsaved script would be served.

### What remains

Beads under `prism-studio-nq1`: a Prism `set_history` for built-in pages, the big preview, `type:` materials, VFX fixture and a preview off the viewport, the overlay for every open document, Compute and Problems against the game over SLP, and the S6 pictures. Not tested: a project with several asset roots (the reader supports them, unit-tested), a graph that fails to compile, a hosted effect, Windows and Linux.

## Deviations (S8)

### What differed from the plan

| Plan | What was built | Why / what remains |
|---|---|---|
| §1.4 "the instance is a placement of a prefab" | the instance entity **is** the prefab's root (the first entity without a parent); a prefab with several roots has the others under it. `at:` merges into the root's own `Transform` | one rule that keeps the dotted id = the address. A prefab's root transform is therefore the instance's default placement |
| §1.4 `unset` / "Revert" | removing the line; a control that is set to exactly the inherited value reverts instead of writing | a value inside a whole-component override (`crystal:Glint`) cannot be reverted alone: revert the component |
| §1.4 `sealed` as `@sealed` of a Gobo export | `sealed: [ "base:Mesh3d" ]` at the top of a scene (an entity, a component or a field; `$param` too); binds what is above that scene | the Gobo form is S11. The file takes an override of a sealed field if hand-written (it is text): the resolver ignores it and says who sealed it; the Studio's own writes refuse |
| §1.8 `role: Prefab` on a variant | a scene with `base:` is a variant whatever its `role` (the template writes `Variant`) | |
| §1.4 "added: parent 'root'" | the same, plus a dotted path to a nested entity; `added` entities may themselves be instances | |
| §1.4.1 the `#[instance]` detection | read from the `.mat.ron`'s `instances:` (dynamic and graph materials) through the `parent:` chain (`matfields`). A typed Rust material reports its fields as `params` | **Prism ask**, bead `.93`: the schema dump must say which fields are `#[instance]` |
| §1.4.1 Make unique "by default beside the scene" | `<scene>.mats/<instance>.mat.ron`; **Promote** (move to the materials folder with a name) is not built | Make unique is two undo steps: the file on the project stack, the override on the document's (bead `.91`) |
| §1.8 Apply "from the instance into the variant or the prefab" | the menus offer a **component** or **all** overrides, for any link of the chain; per field only through the core (`Scope::Field`) | bead `.88`. Apply to the prefab *behind* a nested instance is not offered (it writes into the nested instance's patch in the prefab file) |
| §1.8 "used by 14 instances in 3 scenes" and cycles rejected on save | cycles are found when resolving (the instance stays a leaf, a problem names the loop) and **refused when an instance is made**; a hand-written loop is not rejected on save; no "used by" count | bead `.89` |
| §1.8 orphans "one-click clean-up" | `Clean up N orphaned` on the instance's Details (one undo step) | |
| §3.3 prefab mode "in context" | **Open prefab** opens the prefab or variant as a tab (a variant opened by itself resolves and takes overrides in its own patch) | bead `.90` |
| viewport drop of a prefab | not built (browser menu **Add to the scene**) | bead `yiv` |
| S4: Hierarchy edits | rename, reparent and duplicate of what is inside an instance are refused with the reason; delete is a tombstone; Create child is `added` | bead `.92` |
| `Instance` in the SDM "keeps `of` and the number of overrides" | it holds the whole patch; `overrides()` is its length | |

**Numbers** are above ("What it costs"): resolving 2,000 instances (8,000 entities) is 13 ms; an override
write is the 148 ms parse of that text.

### Sessions affected

- **S9**: a data asset's `parent:` and an instance's `overrides:` are the same patch: `Address` with an
  empty entity path ("the asset itself") and `source_of` serve it.
- **S10**: the History of a scene shows the Apply group as one label in each file; `Documents::linked_group`
  and `undo_blocked` are the cross-document step; the project stack still has its own (bead `.60`).
- **S11**: a Gobo behaviour's exports are overridable by their RON text only until the type table is a
  schema (`Behaviour<Door>` is an unknown type to Details); `@sealed` maps to `sealed:`.
- **S13/S14**: `prism_scene::resolve` is what a game or a cook must run; Prism's runtime loader
  needs a `SceneLoader` over the asset server (bead `.94`).

### What Prism must change

1. Move `prism_scene` (with `patch` and `resolve`) into Prism and give it an `AssetServer`-backed `SceneLoader`
   that re-resolves when a prefab asset reloads (bead `.94`).
2. Reflect the typed material wrappers (bead `.66`) and mark `#[instance]` fields in the schema dump (bead `.93`).
3. Nothing in Prism's shell had to change for S8.

### What remains

Beads `.88` to `.96` under `prism-studio-nq1`: per-field Apply, "used by" and cycle rejection on save, make a
prefab from a selection and prefab-in-context, Make unique as one undo step, structure edits inside an
instance, Prism's `#[instance]` and runtime spawner, Gobo exports, the three-line first override. **Not
seen**: the window pictures of S8 (the screen was locked: they came out black and were dropped); the
viewport images `docs/img/s8/instances_hall_view.png` and `instances_applied_view.png` are real. The Details
panel, the Apply menu and the Hierarchy badges were exercised through commands and the model, **not by
a pointer** (bead `.64`-style gap), and not looked at.

## Deviations (S9)

Session S9 (bead `prism-studio-nq1.14`, 2026-12-12). New: `prism_scene::{data, validate}`,
`prism_studio_core::data`, `prism_studio::{data_model, data_ui}`, `check/data.rs`; changed:
`details_ui` (`component_rows` extracted, `DATA_ID`), `browser`/`assets_ui` (New data, New child).
Tests: 7 (`data`) + 4 (`validate`) + 1 (`data_types`) unit tests and the `Address` additions in `prism_scene`, 5 unit + 3 integration in the core, 3 in `prism_studio` (`data_model`: the view and its tags, an edit/drag/revert/loop through `Studio::run`, where-used and the project's problems); the scripted check is **423 checks**
(was 363), 60 of them new in `check/data.rs`; the window pictures are in `docs/img/s9/` (`data_child`, `data_base_where_used`, `data_problems_fixed`, `data_new_child`).

### What differed from the plan

| Where | Plan | What S9 built or found | Consequence |
|---|---|---|---|
| §6 S9 "the schema from reflection" | every type of the game | The schema is the **Studio's own registry**: Bevy's, Prism's and what the app registers. A game type is not in it (the Studio does not link the game), so an asset of such a type is shown by what its values are, with tags and edits, and **no validation** | Beads `.67`/`.71` (the schema dump) make the game's types first-class; then nothing else changes |
| S9 "Gobo `data` types and `validate`" | once L1 exists | Not built (Gobo is paused). `validate` here is the schema's (shape, variant, range); a hand-written `validate` is Gobo's | Bead `data-gobo` |
| §1.4 "a data asset's `parent:` is the same patch" | | Yes: `Address::asset_field` (`:.damage`), `source_of`, `below_top` unchanged | A root asset's own fields read *Overridden* (set here), not a fourth tag |
| range checks | errors | **Warnings** (the game loads the value); a negative number for an unsigned field is an error. Colours are validated loosely (any tuple or `Srgba(..)`) | |
| Problems | every problem | Only **errors** go to Prism's page: it shows every `ErrorLog` entry as an error, and has no call to remove an entry. The Studio keeps what is not its own, clears the log, and puts it back with its own (it can only `push` and `clear`). Warnings stay in the view | **Prism ask** below |
| type of an existing asset | change the type | not editable in the view (a child inherits it; a base says it in its text) | bead |
| Details "Promote / apply to parent" for data | | not built: a value moves to the parent by editing the parent (it is open one click away) | bead |
| the view of an *unsaved* parent | | the chain reads open documents' text, so an unsaved edit of the parent shows in the child at once; **Problems** reads the library's saved index for dangling paths (their line is the saved file's) | |
| validation per file | | each file's values are checked on their own (they are sparse: nothing is *missing*); a value the ancestor sets wrongly is the ancestor's problem | |
| `prism check` | | structural only (invalid, no type, missing parent, a loop, a type that differs, a path that does not exist) | the schema ones are the Studio's |
| where-used count | "used by 14" | lists, not counts, and only what the dependency index sees (a path written in a value) | |
| the pictures | | window shots are taken by the check; on a locked screen they come out black (`*_view.png` are not window shots) | |

### Sessions affected

- **S10**: the History of a data asset is its document's (each edit one labelled step: *Revert drop.chance*, *Revert all values*).
- **S11, S12**: a Gobo `data` type with a `validate` plugs into `validate::check` (a `Ty` and a closure); a
  Gobo-defined type needs the schema dump to be a `Ty` the view can draw.
- **S13/S14**: a game or a cook runs `prism_scene::data::resolve` with its own `DataLoader`; Prism's runtime
  loader (an `AssetServer`-backed one that re-resolves when an ancestor reloads) is the Prism ask below.

### What Prism must change

1. `ErrorLog`: a way to remove entries by source and owner (and a severity: a warning is shown as an error).
2. The same asks as S8: a schema dump with the game's types (`.67`, `.71`), an `AssetServer`-backed loader for
   `prism_scene::data` and `prism_scene::resolve`.

### What remains

Beads under `prism-studio-nq1`: the game's types (the schema dump), Gobo `data` and `validate`, a type
change in the view, apply-to-parent, severity and removal in Prism's Problems, a budget run with thousands of
data assets, an enum of data assets (`Handle<WeaponStats>` as a typed field in other assets and scenes). **Not
seen**: the window pictures are only as good as the screen was; the menus (type picker, parent picker) were
exercised through the model and their commands, **not by a pointer**.

## Deviations (Volley as a project)

Session *Volley 100% Studio* (2026-12-12): Volley's content moved into Studio formats (above) and the Studio was
fixed where Volley hit it. Tests added: `prism_scene` (a `Projection` that cannot be filled is an error, not a
panic; a gem and a quad; a shape mesh has no material; foreign components are reported apart; a group is
visible), `hosted` (a variant of a dynamic material is hosted), `toasts` (two); the scripted check gained
`check/volley.rs` (see the check count in the gate section).

### Bugs found by using it, and fixed

| Found | Where | Fix |
|---|---|---|
| a scene file whose enum variant carries a **partial struct** of a type without `Default` (an orthographic `Projection`) **panicked** inside Bevy's `apply` | `prism_scene::reflect::insert_component` | `try_apply`/`from_reflect`: it is a reported problem ("write all its fields"), never a panic; test |
| a **variant** of a dynamic material (`( parent: "materials/shard.mat.ron", params: (..) )`) was refused as "a Rust type the Studio does not have" and never opened in the Materials panel | `hosted::host_kind` | a `.mat.ron` with `parent:` and no `type:` is hosted; the message names the variant; test |
| the game's own components (`Enemy`, `Pad`) were **problems** ("unknown component") and Details showed *Kept as written* | `prism_scene::spawn`, `details_ui`, `scene_ui` | a type the registry does not know is **foreign**: kept in the file, counted in the Hierarchy's header ("41 game components"), shown in Details by the values it has (types inferred), never a problem |
| the viewport could not draw Volley's look: no gem, no quad | `prism_scene::spawn` | the `ShapeMesh` adapter (a mesh from `Gem(..)`, `Quad(..)`; the material is the scene's own `DynamicMaterial3d`) and the two shapes in `PrimitiveMesh`; tests |
| a group (an entity with no component) **warned (B0004) once per child**: it could not pass visibility down | `prism_scene::spawn` | every spawned entity has a `Visibility`; test |
| a **new project kept the last one's browser folder, search and selection** (found when Volley opened after the fixture project in the full check: it showed `data/` instead of the root) | `Browser::for_a_new_project`, called by `adopt` | resets them, keeps grid/list and the region counters; unit test and a check step |
| the **toasts** stacked three at once over Details (360 px wide, bottom-right of the zone) | `toasts.rs` (new) | routine news shares one key and replaces itself, the text is cut to a line, the host is 300 px at the bottom-left of the document area, away from Details; info and success are gone after 4 s; unit tests |
| the project bar clipped "Build" to "Bui" and a tab's name in the narrow zone | `workspace.rs` | the bar wraps in two groups (identity, controls); the controls never shrink; a tab shrinks, cuts its name in the middle with a tooltip, and the strip wraps; checked by layout |
| the viewport toolbar: snap steps on a loose line, Lit/Unlit/Wire with empty space, Frame on a second line | `viewport/ui.rs` | the snap toggle and its steps are one no-shrink group; the view bar is two nowrap groups; Grid and Frame are icon buttons with tooltips; checked by layout |

### What differed from the plan

| Where | Plan | What was built or found | Consequence |
|---|---|---|---|
| materials as assets | "Prism material assets editable in the hosted panels" | Yes (`.mat.ron` with `parent:`), but scenes name them with **`DynamicMaterial3d`**, not the S8 `Material` component (per-instance fields, *Make unique*): the spawner does not render that one | the S8 per-instance material path is not used by Volley; bead |
| Prism main vs `ux/v0.8` | one Prism | Volley links Prism **main**, where `DynamicMaterial3d` is **not `Reflect`** (it is on `ux/v0.8`, the Studio's base): the Studio spawns it natively, the game attaches it from the scene's text (`level.rs::spawn_scene` wraps the spawner) | Prism ask 1 |
| game types in the Studio | validated | **not validated**: `Enemy`, `Pad` and the data types (`Difficulty`, `Wave`, `ShipStats`, `ArenaLimits`) are not in the Studio's registry, so they edit by what the values are and are never checked (bead `.97`; the schema dump `.67`/`.71` is not built). Registering them in the Studio would only be a copy of the game's structs | typos in a game type's field name are caught by the game (a warning in its log), not by the Studio |
| the gem and the backdrop | Prism typed materials in code | a `ShapeMesh` component (a **game-side convention the Studio's spawner knows**: `Gem(sides, rx, ry, depth, phase)`, `Quad(w, h)`) and dynamic materials; the typed `Shard`/`Backdrop` of the old `look.rs` are gone | the look is the same (checked in the picture); a different mesh shape is a code change in `prism_scene::spawn` until the schema dump exists |
| bullets | prefabs | the bullets are **spawned by Gobo** (`spawn`), so the game dresses each new `Bullet` with the mesh and material of `bullet_player`/`bullet_enemy` (`level.rs::dress_bullets`); the prefab is the source of the look, not the thing spawned | a Gobo `spawn` of a prefab is a follow-up |
| restart (R) | the script respawned the formation | Gobo (paused, unchanged) sends a `RestartRound` message; Rust respawns the round from the scene. The ship is spawned once | the ship's data numbers apply when it spawns |
| data assets and hot reload | read by the game | read at start and **polled twice a second** (by mtime); Prism's asset types still do not hot reload (WESL) | save a `.data.ron` while Volley plays and the log says `data reloaded` |
| the Studio's viewport camera | frames the level | the scene's own camera is an entity (a gizmo in the viewport); the edit camera looks at the origin and the arena is one unit thick: press **F** to frame | |
| window pictures | the Studio with Volley open, Play live | the screen was **locked**: the window pictures come out black (the same note as S9). The committed pictures are the viewport's own read-back (`*_view.png`: the arena, the gallery with a gizmo) and Volley's own screenshot; the scripted check takes the window ones: `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=volley PRISM_STUDIO_SHOTS=<dir>` on an unlocked screen | bead |

### What Prism must change

1. `DynamicMaterial3d`: `#[derive(Reflect)] #[reflect(Component, Default)]` on Prism **main** too (it is on `ux/v0.8`), so a scene
   can carry it without a workaround in every game.
2. `OrthographicProjection` (Bevy): reflects `FromWorld`, not `Default`, so a scene must write the whole struct;
   not Prism's, noted for the Studio's docs.
3. The asks of S8 and S9 stand: the schema dump with the game's types, an `AssetServer`-backed loader for
   `prism_scene::{resolve, data}`, `ErrorLog` removal and severity, hot-reload signals for Prism's asset types.
4. A way for a scene to say **"the shape of this mesh"** (a mesh asset kind with parameters) instead of the game-side
   `ShapeMesh` convention.

### What remains

Beads under `prism-studio-nq1` (see `bd list`): the window pictures on an unlocked screen; the S8 `Material`
component in the spawner; the schema dump so that game types validate; a Gobo `spawn` of a prefab; the ship
respawn on data change; the Play check of Volley in the scripted check (it needs a four-minute first build of Volley
with `--features studio`, so it stays a manual step). **Not seen**: Play from the Studio after this session's
changes was checked by Volley's own headless and window runs and by the link's existing check on the fixture game,
not by a scripted Play of Volley.

## Deviations (I1, integration fixes found by hand-testing Volley)

Clicking Play on the real Volley showed six half-wired things. Each is now covered by the scripted check against
the real game: `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=i1` (or `=volley`, which runs it after the Volley
check; `PRISM_STUDIO_I1_REAL=1` plays Volley's own directory with a real build instead of a copy).

| # | What the user saw | Cause | Fix |
|---|---|---|---|
| 1 | the Game tab black while the game runs (140 fps) | on macOS a window with `visible = false` gets all-zero swap-chain screenshots; S13's check never looked at pixels (deviation 7 above: "pixels never machine verified") | the embedded game's window stays *visible* but is moved to (-30000, -30000) and put back on unsubscribe (`prism_studio_link/embed.rs::conceal`); `GameView.lit` (share of lit pixels of the newest picture) is what the check asserts (> 20 %; 85 % on Volley) |
| 2 | "Running world · volley 0 entities" over a full list; engine and plugin entities in the list; scene entities only "runtime" | the header only rebuilt on `revs.header`, which a world change never bumped; no filter; Volley never inserted `SpawnedScene`, so no row had an origin | the header counts the list and says how many are hidden; an Eye toggle in the header shows the internal entities (Screenshot, GPU bookkeeping, BRP systems, `material:…`, `prism_particles…`; hidden by default); unnamed entities are named by their last meaningful component; every row has an origin tag (`enemy_0_0 · arena`, `runtime`). **Volley commit `2433c21`** tags the level and round roots with `SpawnedScene` |
| 3 | Details empty for a running entity | a selected entity that is not in the world any more stayed on the loading skeleton; engine bookkeeping filled the first screen | Details says "gone from the running world"; Transform, Name and the game's components come before GlobalTransform/ChildOf/visibility caches; the check selects a row with a real pointer click and edits a field live |
| 4 | no Gobo scripts in Assets | Volley's `scripts/` is outside the asset root `assets/` (the Script kind, chip and icon existed) | `Project::asset_roots()` mounts a scripts root outside every asset root as an extra root that holds only that directory (`AssetRoot::only`): the browser, the catalog (`scripts/ship.gobo` entries in `assets/catalog.ron`), the watcher and Open treat the files as assets. **+ Script** (toolbar) writes a behaviour template into the scripts folder |
| 5 | scripts are not components | a running Gobo behaviour is a dynamic component `gobo::behaviour::ship::Ship` with no Rust type, shown as "not reflected"; no drop target for `.gobo` | Details names the behaviour after its script (`ship.gobo:13`, one click opens it at the line), live and in a scene; `⋮ → Remove component`, **Add component → Scripts** and a drop of a `.gobo` on a Hierarchy row or on Details attach/remove it in the scene; a drop on a row no longer also bubbles to the list |
| 6 | Console "Warn 1 / Error 1" after a normal Play | **not reproduced** (13 entries, all Info, with and without a real build) | every line on stderr was classified Warn: Cargo's progress, macOS notices (`objc[…]`) and any `eprintln!` count as warnings. Plain lines are now classified by their words (`error`, `panicked at` → Error; `warning`/`warn` → Warn; else Info). The check asserts a plain Play leaves no Warn or Error |

Picture (taken by the check on an unlocked screen, Volley playing: the Hierarchy with origins and the hidden count, Details of the running Ship with its `ship.gobo:13` chip, the Assets filter with Scripts): `docs/img/i1/play_hierarchy_details.png`.

### What remains

- **Volley does not attach scene behaviours.** The Studio authors `"ship::Ship": ()` into a scene (Add component,
  drop), but Volley attaches `Ship` and `Director` from Rust (`world.add_behaviour` in `level.rs`/`logic.rs`) and
  ignores the entry. Attaching every behaviour a scene names is a loader change in `bevy_gobo`/the game (a follow-up;
  the Studio side is done).
- A running behaviour's **values** are not read (the link reports no value for a dynamic component): Details names
  the script and says so; the exports are edited in the scene.
- The mounted scripts root adds catalog entries under `assets/catalog.ron` the first time a project is opened.
- The embedded game's picture is checked on an **unlocked** screen only; on a locked one every window picture is
  black and the check will fail "the Game tab shows a lit picture".

## Deviations (I2, the Studio feels like an editor)

Second hand-test of Volley. Everything is covered by the scripted check (`PRISM_STUDIO_CHECK_ONLY=i2`, `=volley`;
the Play scenarios need Volley's debug build with the link: `cargo build --features studio` in Volley, and it must
be the last build there: a plain `cargo test`/`cargo run` replaces the binary with one that has no link and the
embed/i2 scenarios then wait for a stream that never comes).

| # | Ask | What it is now |
|---|---|---|
| 1 | Add Component dialog | Studio-owned (`add_dialog.rs`): Prism's generic menu has `overflow: scroll_y` but no `ScrollArea`, so the wheel did nothing. Search on top, ↑↓/PgUp/PgDn/Enter/Cmd+Enter/Esc, categories (Transform & Core, Rendering, Physics, Game, Scripts, Prism, Engine; Engine is folded until searched), recents first, a one-line description per row, components already on the entity are skipped by the keys |
| 2 | One contextual Properties | the right dock's tab `studio.properties` shows the entity (components + Add Component), a material (its properties + "Open the Materials tool"), a `.gobo` (path, behaviour, hooks, requires, exports, Open), a data asset (fields), a prefab/scene (summary), or a hint. Every Prism page stays reachable: **Window > Prism** (grouped by category) and the palette "Open <tool>"; opening docks a tab next to Properties (Errors and Graph at the bottom), movable, closable, reopenable, kept per project in `.prism/studio/session.ron` (`tools`, `tool_active`) |
| 4 | Launch modes | **Play (debug)**: debug build with the link, embedded in the Game tab, debugger attached. **Run Standalone (release)**: release build without the link, own window, none of the Studio's variables (`PlayOptions.standalone`). Top-bar dropdown, Build menu, palette, shortcuts that do not collide (check) |
| 5 | Game view aspect | the game renders at the Game tab's size (debounced 250 ms; the last stage size is remembered while the tab is hidden), else letterboxed, never stretched. Fit menu: Fit, **1:1** (one game pixel per screen pixel), 800×600 … fixed sizes. The reported stretch was not reproducible; the check asserts that the picture's aspect equals the game's in every preset and that Fit follows a resize |
| 6 | Debugger | auto-attach with backoff (0.3 … 4 s, 25 s grace) and a status line ("Waiting for the game's debugger", "Attached to …", "Paused at ship.gobo:24"). Checked against the real Volley: a breakpoint in `scripts/ship.gobo` stops the running game, Continue resumes it |
| A | Components from code | Play: every live component of the selected entity has a row; those without reflection are read-only with "Not reflected: add #[derive(Reflect)] + register to edit". Edit: components implied by `#[require]` are listed in a collapsed "Implied by the components (N)" section, each "required by X". **The Edit World does not run the game's systems** (it does not link the game's code), so what a system adds at spawn is absent; Properties says so and points to Play. Game types are known from `.prism/schema/game.json`, which the Studio dumps after every build with the link (`PRISM_DUMP_SCHEMA`), so Add Component > Game lists them |

Check: the full run has 800+ checks; the zone-based older steps now open `studio.properties`/`studio.document`
instead of switching Prism's inspector page.

### What Prism must change

- `kit/menu.rs`: generic menus should get a `ScrollArea` (wheel scroll); the Studio's own dialog goes then.
- Pages hosted with `mount_panel` keep the shell's Cmd+Z scope tied to `ui.panel`; a panel-scoped history would
  let the Studio drop its focus rules in `undo_keys`.

### What remains

- The macOS Dock icon of the concealed embedded game window is not addressed.
- Burst particles and the camera shake maths stay in Rust (Volley README says why).

## Packages and the Marketplace (K1)

The design and what was built are in `docs/plugins-and-marketplace.md`. In the Studio:

| Where | What |
|---|---|
| `crates/prism_studio_core/src/pkg/` | `package` (format, validation), `semver`, `resolve`, `zip` (`.prismpkg`, stored entries), `registry` (`~/.prism`, `index.json`, cache), `lock` (`prism.lock`, mounts), `install` (plans, script links), `create` |
| `Project::asset_roots()` | the Gobo modules of a script library are the one package root left (`AssetRoot.package`, read-only, `pkg://<id>/scripts/…`); a package's *assets* are copied into `assets/packages/<id>/` (Package assets, `docs/plugins-and-marketplace.md`) and are ordinary project files; Scan, Library, Index, Links and Repair go through `AssetRoot::{file, rel_of}` |
| `Session::{pkg_plan, pkg_apply, make_local_copy}` | install/remove/update/link as one history step; the watcher and the library follow (`on_packages_changed`) |
| `market_ui.rs` | the Marketplace panel; `MarketCmd` (audited: install, update and remove are `Not(ASKS)`, their `Run` is the project step) |
| `assets_ui.rs`, `browser.rs` | the cube badge on a script library's rows (read-only, *Make local copy*); the **Packages** section (the folder `packages/`, collapsible, each package named by its id) |
| `crates/prism_pkg_source` | **removed (2026-12-15)**: no `pkg://` asset source; a game and the Edit World read package assets as project files |

Check: `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=k1` (76 checks: the panel, search and filters, details,
install with its progress line, Assets and the Packages section, the copies and their catalog origin, the reference pickers, a material using the
package, the project checking clean, undo and redo, update and its undo, remove, the lockfile
in another order, the invalid package and the code kind) and in the full run. The check owns its registry
(`PRISM_HOME` = a temporary directory, seeded with `packages/`) and never reads `~/.prism`. The scenarios that copy
Volley also copy `prism.lock`.

Not built: a remote registry, signing, deflate zips, Windows symlinks, vendoring `pkg://` content in an export,
code packages (K2, K3).
