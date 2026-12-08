# Prism Studio: the window (session S2)

The guide to what S2 built: the standalone window (`prism_studio`, binary `prism-studio`), the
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
| Assets | `Ctrl+Shift+A` | placeholder for S3, with a stopgap list of the project's text files (click to open) |
| Hierarchy | `Ctrl+Shift+H` | placeholder for S4 |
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
| Undo / Redo | `Cmd+Z` / `Cmd+Shift+Z`, **on the document** while a Studio page is open or the shell is closed; on a page of Prism's own they stay the shell's (that page's scope) |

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

## The world-ownership rule

**The Studio's own `World` is the Edit World.** The v0.8 panels read its `Assets` as they are. So
everything the **Studio itself** creates is the editor's, never the game's: it is made through
`EditorAssets` (the handle is marked as it is made) and the entities that carry it are spawned with
`EditorOwned`. Prism's Materials, Textures and Buffers pages, the palette's "go to" entries and the
VFX and Compute pages leave marked things out; marking changes nothing about how the asset works.
`prism_studio::ownership::OwnedAssets<A>` is a system parameter that adds and marks in one call; the
scripted check asserts that the Materials model lists a material of the world and not the one made
through it. (S5's pick proxies, gizmo meshes and viewport image must go through it.)

## Checks

```sh
scripts/gate.sh                                   # fmt, clippy -D warnings, every test
PRISM_STUDIO_CHECK=1 PRISM_STUDIO_SHOTS=docs/img/s2 target/release/prism-studio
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

Pictures: [`docs/img/s2/`](img/s2/) (`hub.png`, `shell_build_failed.png`, `shell_build_ok.png`,
`document_dirty.png`, `document_text_focus.png`, `external_prompt.png`).

![the hub](img/s2/hub.png)

![the Build page after a failing build](img/s2/shell_build_failed.png)

![a dirty document](img/s2/document_dirty.png)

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
