# Editor extensions (K2)

An **editor extension** is a package of kind `editor-tool` whose Gobo scripts add to the Studio: commands, panels, viewport tools, asset kinds, generators and hooks. It runs in the Studio's process, in a Gobo VM of its own, and can only do what the `editor` module lets it do.

This is the authoring guide. The design (packages, registry, tiers) is in `docs/plugins-and-marketplace.md`.

## A tutorial: "Hello", in five minutes

```sh
prism pkg new --id me.hello --kind editor-tool hello
cd your-project
prism pkg link ../hello          # a linked dev package: read in place, hot-reloaded
```

`prism pkg new` writes:

```
hello/
  package.toml        id, version, kinds = ["editor-tool"], permissions = []
  README.md  CHANGELOG.md
  editor/main.gobo    the extension
  editor/host.goboi   the editor/ui API, so the language server can complete and hover
```

Open the project in the Studio. *Tools > Hello* and the *Hello* panel (palette: *Open panel: Hello*) are there. Edit `editor/main.gobo` and save: the extension reloads by itself (within half a second). A script with an error keeps running its last good version and the error is in **Problems** (owner `ext:me.hello`, with file and line).

`main.gobo`:

```gobo
use editor
use ui
use ui::Widget

fn activate() {                                   // runs once per load; registers everything
    editor::command("hello", "Hello", "hello")    // id, title (palette), the function to call
    editor::command_menu("hello", "Tools/Hello")
    editor::panel("hello", "Hello", "hello_panel")
}

fn hello() {                                      // one undo step
    let doc = editor::active_document()
    for id in editor::selection() { editor::rename(doc, id, "Hello") }
}

fn hello_panel() -> Widget {                      // built again when state or selection change
    let n = editor::state_int("clicks", 0)
    ui::column("gap: 8; padding: 12", [
        ui::text("Clicked {n} times", ""),
        ui::button("Click", "id: click; on_click: clicked"),
    ])
}

fn clicked() { editor::set_state_int("clicks", editor::state_int("clicks", 0) + 1) }
```

Select an entity, run *Hello* from the palette, press Cmd/Ctrl+Z: the rename is one undo step.

## The package

```toml
[package]
id = "prism.dungeon-gen"
version = "1.0.0"
kinds = ["editor-tool"]
depends = { "prism.prototype-materials" = "^1.1.0" }   # content it needs, if any
permissions = []                                       # "fs:outside-project", "net", "process"

[contents]
editor = "editor/"        # the scripts of the extension (not `scripts`: those are the game's)
assets = "assets/"        # optional: prefabs, materials the extension uses (copied into the project on install: `packages/<id with . and - as _>/...`)
```

The entry file is `editor/main.gobo`; it may `use` the other files of the folder. `fn activate()` runs when the extension loads and again after every reload. Registrations are only allowed inside it (`editor::command` from a command is an error that says so).

Publish for local use with `prism pkg publish DIR --local`; install with `prism pkg install <id>` or the Marketplace panel. An editor-tool shows up in *Marketplace > Installed* with an **Allow / Revoke** button for the permissions it declares and a **Turn off / Turn on** button. Both are saved per project (and per machine) in `.prism/extensions.toml`:

```toml
disabled = ["some.extension"]
[approved]
"prism.array-tool" = ["fs:outside-project"]
```

## Permissions

By default an extension reads and writes **the project's files only**. Anything else is declared in `package.toml` and approved on install (`prism pkg install <id> --allow net`, `--allow all`, or the Allow button). The details page of a package lists what it declares and what is approved in this project.

| Permission | Lets the extension |
|---|---|
| `fs:outside-project` | `editor::read_file` / `write_file` outside the project folder |
| `net` | `editor::http_get` (the Studio has no HTTP client yet: an approved call says so) |
| `process` | `editor::exec` |

An unapproved call fails with an error that names the permission and what to do ("it is declared but not approved: approve it in Marketplace > Installed > …"); a permission that is not even declared says to declare it. The error is a toast and a Problems entry; nothing else is affected.

## Budget and isolation

* Every call gets **60 million Gobo instructions and 400 ms** (a generator run: 8 s). A runaway loop is stopped, the error says which function, and the extension keeps running.
* A failing command **leaves nothing behind**: its edits are applied in one batch and rolled back on error.
* One extension's failure never touches another's (a VM each). An extension that does not compile shows its errors in Problems and registers nothing; after an edit that breaks a loaded extension the last good version stays active.

## Undo

Every command, button, generator run and hook is **one undo step** whatever it did. Extensions have no way around the document manager: scene edits go through `spawn`, `set_field`, `delete` … which are the operations Properties and Hierarchy use, so Edit > Undo, the History panel and the project timeline all see them. A generator that writes new files is one **project** step (*Undo project* takes the files away).

## The API

`prism pkg api` prints it as a `.goboi` interface with the documentation of every function (the scaffold ships it as `editor/host.goboi`, which is what the language server reads).

**Registration** (only inside `activate`)

| | |
|---|---|
| `command(id, title, handler)` | palette entry; `handler` is the name of a function of `main` |
| `command_shortcut(id, "cmd+shift+k")` · `command_menu(id, "Tools/Name")` · `command_toolbar(id, glyph)` | key, menu bar, toolbar button |
| `panel(id, title, build)` | a dockable tab; `build` is `fn build() -> Widget` |
| `tool(id, title, pointer, draw)` | a viewport mode: `fn pointer(e: Pointer)`, `fn draw()` |
| `asset_kind(id, ".foo.ron", title)` | files that end with it are of this kind |
| `kind_thumbnail(kind, f)` · `kind_inspector(kind, f)` · `kind_open_as(kind, panel)` | `fn f(path: string) -> Widget` for the card and for Properties; opening the file opens the panel with the path in the state `asset` |
| `generator(id, title, run)` + `generator_int/float/bool/text/choice(...)` | a "Generate: title" palette entry and a form; `run` reads `param_*` |
| `on_save(f)` · `on_play_start(f)` · `on_play_stop(f)` | hooks: `fn f(path: string)` / `fn f()` |

**Studio**: `open_panel`, `close_panel`, `activate_tool`, `deactivate_tool`, `toast`, `selection`, `select`.
**State** (kept while the Studio runs, per extension): `state_int/float/bool/text(key, default)` and `set_state_*`. Setting state redraws the panels and the tool.
**Documents**: `active_document`, `documents`, `open_document`, `files(suffix)`, `asset_root`, `entities`, `entity`, `children`, `components`, `field`, `field_float`.
**Edits** (undoable): `spawn`, `instantiate`, `duplicate`, `rename`, `set_field(doc, id, "Component.field", value)`, `set_position`, `reparent`, `delete`, `add_component`, `create_asset`.
**Scenes in memory** (for generators): `new_scene`, `scene_entity`, `scene_instance`, `scene_component`, `scene_write(h, "levels/x.scene.ron", open)` (a prefab is written to `prefabs/x.prefab.ron`; `scene_role(h, "prefab")`). `entities`, `entity`, `components`, `field` and `field_float` also read a scene or prefab file that no document has open (read only), so a script can look into the prefab an instance names (`EntityInfo.prefab`): `prism.physics-rapier` draws an instance's colliders that way.
**Viewport**: `layer(id, title, draw, default_on)` (a named layer of gizmos drawn all the time, not only while a tool is active; redrawn when a document, the selection or the extension's state changes; it is a line of the viewport's **Show** menu, under a section with the package's name, and while it is hidden `draw` is not called at all; the choice is kept per project in `.prism/show.ron`), `layer_visible(id)` and `set_layer_visible(id, on)` (read and switch a layer of this package), `only_selected()` (the Show menu's *Only selected*: draw only what is selected), `tool_glyph(id, glyph)` (a tool that paints in the viewport gets a button in the viewport's bar, only while its panel is on screen or the tool is active; glyphs: `pointer`, `brush`, `grid`, `cube`, `layers`, `move`, `focus`; a tool with no glyph, like Array and Dungeon, stays in the Tools menu and the palette), `gizmo_line/circle/box/handle` (drawn over the viewport), `preview_box/line` (the dimmer preview layer). A `Pointer` has `kind` (`press`, `move`, `drag`, `release`), `button`, `at` (the world position on the ground plane), `hit`, `handle`, `shift`, `ctrl`, `alt`.
**Files and the rest**: `file_exists`, `play_call(method, params)` (changes the running game through Bevy's remote protocol: `world.mutate_resources`, `world.insert_resources` or `world.mutate_components`; nothing happens without a game), `read_file`, `write_file`, `http_get` (`net`), `exec` (`process`).

**`ui`** builds panels: `panel`, `column`, `row`, `scroll`, `text`, `image`, `button`, `slider`, `toggle`, `progress`, `list`, `text_input`. Props are `key: value; key: value`: `id`, `gap`, `padding`, `width`, `height`, `grow`, `color`, `background`, `font_size`, `label`, `min`, `max`, `step`, `precision`, `value`, `selected`, `enabled`, `on_click`, `on_change`. A handler is the name of a function of `main`; a slider, list, toggle or text input passes its new value (`fn set_rows(v: float)`, `fn set_mode(i: float)`, `fn set_name(s: string)`). Typing in a field does not rebuild the panel under the cursor.

## Gobo gotchas met while writing the proof extensions

* Every file needs its own `use editor`, `use ui`, `use ui::Widget`, `use math`, `use math::Vec3` for what it uses.
* A call that **returns a value must not be the last statement of a block** (bind it: `let _id = editor::spawn(...)`).
* Operators are `and`, `or`, `not` (no `&&`, `||`, `!`).
* **A call takes at most 4 heap arguments** (strings, lists, structs). A function with more (a helper with five strings) fails to load with "bytecode verification failed … RcArg"; pass a struct or split the work (the array tool's `apply` was split for this).
* A string interpolation `"{x}"` cannot hold a string literal; bind it to a local first.
* There is no `const` (use a function).

## The proof extensions

Both ship in the local registry (`scripts/seed-packages.sh`):

* **`prism.array-tool`** is the array tool (it was built in until K5): Grid, Circle, Arc and Path layouts, names, ids and numbering, a panel with sliders, lists, Cancel and Apply, a viewport tool that adds path points and draws the live preview (*Tools > Array…*, Cmd+Alt+A). Its layouts produce **byte-identical scene text** to the removed built-in tool and make one undo step (`prism_studio_core/tests/extensions.rs`, against the reference maths kept in `tests/support/array_oracle.rs`). **K5 removed the built-in Array tool** (*Edit > Array…*, the viewport button, the Hierarchy row-menu entry); install the package to get it back. Check: `PRISM_STUDIO_CHECK_ONLY=k5`.
* **`prism.dungeon-gen`** (1.1.0; 1.3.0 writes a prefab output as `prefabs/<name>.prefab.ron`) adds *Generate: Dungeon* (palette) and a panel: seed, size, splits, minimum room, pillars, a look (Stone, Moss, Sand, Ember, Ice), tile merging, output as a scene or a prefab and a live preview; a BSP of rooms and corridors written as one project step. 1.2.0 added a sixth look, *Prototype grid*, with the package's own shader materials (`assets/packages/prism_dungeon_gen/materials/`, copied into the project on install); the other five looks are `PrimitiveMesh` with a colour. It needs no other package. Deterministic for a seed (`tests/extensions.rs`).

## Checks

* `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=k2`: installs an editor-tool from a temporary registry and drives it (56 checks): registrations and menu, a command and its one undo/redo step, the on-save hook, panel and button, viewport tool and gizmos, generator form and project step, asset kind and its Properties inspector, permission denial and approval, a runaway loop stopped by the budget, Allow / Turn off in the Marketplace, hot reload of a linked package and a broken edit.
* `cargo test -p prism_studio_core --test extensions`: the host without a window, including the array parity, the dungeon, and the `prism pkg new` template.

## Not built yet

* `http_get` has no client behind it (the gate works).
* The extension's own folder is not mounted as project assets, so the Studio's script editor does not open it (Problems entries name the file); the language server works through `editor/host.goboi` in an external editor.
* The Assets grid shows the kind's generic card; the extension's thumbnail is shown in Properties with its inspector.
* `ui::image` draws the path as text.
* The click of a tool is the point on the ground plane; picking against entities (`hit`) is for later.
* A declarative `[menu]` / `[shortcut]` section in `package.toml` (registration is code).
* Native (Rust) editor extensions (out of process, later).
