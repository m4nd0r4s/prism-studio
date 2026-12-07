# Prism Studio, session S0: the seven spikes

> Session S0 (bead `prism-studio-nq1.5`), 2026-12-07. Code in [`spikes/`](../spikes/) (a Cargo workspace; every spike is a small binary that answers one question). Method: build the smallest thing that can fail, measure it, say what is unknown. The proposal is [`studio-proposal.md`](studio-proposal.md); the changes this session makes to it are in its last section, **Deviations (S0)**.

## Verdicts

| Spike | Question | Verdict | One line |
|---|---|---|---|
| (a) | The v0.8 shell as a standalone app, no game | **GO with changes** | It runs with no game, maximised or as a right zone beside our own UI (340 MiB, 0.3 ms of UI per frame); but its pages are a closed enum of six and its panels read the `Assets` of the world they live in. |
| (b) | The Edit World, rendering to an image, ID-buffer picking, a gizmo | **GO with changes** | All three work. The Edit World is **not a `SubApp`** (a SubApp cannot host a renderer): it is the Studio's own `World` on render layers (recommended) or a second whole `App` (proven, costly). |
| (c) | BRP attach and `registry.schema` for user types, offline | **GO with changes** | Online and offline schemas agree (49 of 50 user types byte-identical, the 50th differs only by a field that offline has more of). Prism's own components are not `Reflect`, so they are absent. |
| (d) | Process launch, `prism.hello`, embedded view options on macOS | **GO with changes** | Spawn to hello in 56 ms (310 ms for a windowed Prism game). A frame stream costs nothing measurable at 1080p; an `IOSurface` shares across processes, but only its CPU half is built. |
| (e) | A lossless `.scene.ron` document reusing `ron_doc` | **GO with changes** | The technique holds (7 tests, a 3,500-edit random walk: one edit, one line, comments kept). `ron_doc` itself is `.mat.ron`-only; the generic version is new code (about 350 lines here). |
| (f) | BSN on 0.20.1: loader, lossless writer, patch reader | **NO-GO to adopt now** | There is none of the three. `.scene.ron` stays (proposal D6 holds). |
| (g) | A Prism material and a VFX render the same in the Edit World as in a game | **GO** (two conditions) | Material region: 0 differing pixels. VFX: same noise as game against game (at most 3/255), **if** the scene is on render layer 0 (Prism's particles ignore `RenderLayers`) and the camera components are mirrored. |

## Setup and honesty notes

- **Machine**: Apple M4 Pro, 48 GB, macOS 15.7, Metal. Release builds. **Other agents were building on the machine** (load average 8 to 28 while measuring), so every millisecond below is good to about 3 ms; each is a "this order of magnitude", not a benchmark. Where a difference is within noise, the text says so.
- **Bevy 0.20.1**, Prism at the **`ux/v0.8` worktree** (`ux-v0.8-f911e74d80b4b5f5`, commit `c1178e8`, which has the shell U3, Details U4, undo U5 and the graph canvas U6). **The path dependency on that worktree is temporary**: when v0.8 merges to Prism's `main`, change the four `path = ...` lines of the root `Cargo.toml` to `../prism`. `Cargo.lock` was started from Prism's, so versions match.
- **Window sizes**: on this machine winit clamps the window to 1728 by 1914 physical pixels whatever the requested size, so window screenshots have empty space and every number that needs an exact size renders to an `Image` instead.
- Private target dir: `prism-studio/target` (git-ignored). Everything was built `--release`; no debug build exists.
- Environment variables of the spikes: `STUDIO_EXIT_AFTER=<frames>` (every windowed spike exits by itself), `STUDIO_SHOT=<png>` (a screenshot of the window a few frames before the end).

## How to run the visual ones by hand

```sh
cd ~/dev/.personal/prism-studio
cargo build --release -p spike_a_shell -p spike_b_editworld -p spike_g_fidelity

# (a) the shell with no game. Maximised:
./target/release/spike_a_shell
#     as the right zone beside "the viewport goes here":
STUDIO_MODE=zone ./target/release/spike_a_shell

# (b) the Edit World: click a cube to select it (an ID-buffer pick), drag a coloured arrow of the
#     gizmo to move it. With the v0.8 shell beside the viewport:
STUDIO_B_SCRIPT=0 STUDIO_B_SHELL=1 ./target/release/spike_b_editworld
#     the scripted check (prints SPIKE_B lines and exits): ./target/release/spike_b_editworld
#     stress: STUDIO_B_ENTITIES=10000 ; the frame-stream cost: STUDIO_B_STREAM=1 STUDIO_B_SIZE=1920x1080
#     (b2, the second-App variant: ./target/release/spike_b2_subapp)

# (g) the fidelity check (about 2 minutes: it launches five short runs and compares the pictures):
STUDIO_G_KEEP=/tmp/g ./target/release/spike_g_fidelity --mode compare
#     one run by eye: ./target/release/spike_g_fidelity --mode edit --out /tmp/edit.png
```

The non-visual ones: `cargo run --release -p spike_cd_link` (needs `spike_game_stub` built), `cargo test --release -p spike_e_lossless`, `cargo run --release -p spike_e_lossless` (prints the diffs), `cargo run --release -p spike_f_bsn`, `cargo run --release -p spike_d_iosurface`.

---

## (a) The shell as a standalone app

**Question.** Does Prism's v0.8 shell (header, six grouped tabs, drawer, status bar, palette) run as the window chrome of an application that has no game, and can our own panels sit beside it?

**Built.** [`spikes/a_shell`](../spikes/a_shell/src/main.rs): `DefaultPlugins` + `PrismPlugins` (with the `inspector` feature, so the shell is included), one `Camera2d` with `IsDefaultUiCamera`, and `InspectorUiCommand::Open(true)` at startup. `STUDIO_MODE=zone` leaves the zone at its width and puts a plain UI node where the viewport will go.

**Evidence.**

| | |
|---|---|
| Maximised: the shell fills the window | [`a_shell_maximized.png`](img/spikes/a_shell_maximized.png) |
| Studio layout: our node on the left, the shell as the right zone | [`a_shell_zone.png`](img/spikes/a_shell_zone.png) |
| Process start to window | about 150 ms (log timestamps) |
| Memory | 340 MiB resident, 200 frames, nothing loaded |
| Cost of the shell | the status bar reports "UI 0.3 to 0.4 ms" per frame, with the Materials page open |
| Idle (reactive winit, `WinitSettings::desktop_app()`, nothing moving) | 8 frames in 5 s, all of them start-up and the 5 s timer: **0 steady-state frames**, also with the shell open |

![the shell as a zone](img/spikes/a_shell_zone.png)

What the spike found about the v0.8 code, all of it from reading and from running:

1. **The pages are a closed set.** `shell::Group` is an enum of six (`Materials`, `Textures`, `Compute`, `Nodes`, `Vfx`, `Problems`) and `ShellLayout::sub_tabs` is `[Panel; 6]`. The Studio needs Hierarchy, Assets, Console, Build, Test, History and its own documents as pages of the same shell. There is no registration point: that is a change in Prism.
2. **Panels read the world they live in.** The Materials page lists every `Assets<StandardMaterial>` of the app (with no scene it already shows 2; with the Edit World of spike b it shows 10, because the pick proxies' materials are in the list). There is **no `InspectorBackend`**: the proposal (§4.2) assumes one that `Local(&mut World)` or `Remote(SlpClient)` implements, but v0.8 has `InspectorModel`/`InspectorState` resources refreshed by scanning the world. The remote backend of S7 and any "editor-owned assets are hidden" rule are new work.
3. **`PrismPlugins` includes `InspectorPlugin`** when the `inspector` feature is on (`F12` toggles it). A host that wants to own when the shell opens has to live with that or add the plugins one by one.
4. **The zone is an overlay with a known width** (`ShellLayout::width`, 360 to 960). A host composes around it by sizing its own nodes from that resource; the "inset the viewport" setting needs a separate UI camera (Prism bead `prism-az1.49`) and the Studio does not need it.
5. Prefs go to `.prism/ui.ron` relative to the working directory (`PRISM_UI_PREFS` overrides): the Studio must set it per project.

**Verdict: GO with changes.** The window, the tabs, the drawer, the status bar and the palette run on their own. Changes: a page registry (item 1), a decision on who owns the world the panels read (item 2, see (b)), opt-out of the bundled plugin (item 3).

**Consequences.** S2: the shell stays; the Studio's own pages register into it, which needs the Prism change first (list below, item 3). S2 also has to decide the `InspectorBackend` question before S6 hosts the panels. S6: panels that scan `Assets` see editor-owned assets; they need an exclusion rule.

---

## (b) The Edit World

**Question.** Can the Edit World be a sub-app of the Studio that renders to an image, with an ID-buffer pick and a gizmo?

**Built.** Two variants.

[`spikes/b_editworld`](../spikes/b_editworld/src/main.rs), the **same world on render layers**:

- Layers: 1 is the scene, 2 the pick proxies, 3 the overlay. An edit camera (layer 1) and an overlay camera (layer 3, `clear_color: None`) draw into one `Rgba8UnormSrgb` image; a pick camera (layer 2) draws into an `Rgba8Unorm` image. The overlay and pick cameras are children of the edit camera, so they cannot drift.
- The viewport panel is a UI node with an `ImageNode`; observers on `PointerPress`, `PointerDrag` and `PointerRelease` turn pointer positions into image pixels and feed a message the test script also writes.
- **ID-buffer pick**: every pickable has a child with the same mesh on layer 2 and an unlit `StandardMaterial` whose linear colour is the entity's id (24 bits). A click arms the pick camera for one frame, then reads the image back with `Screenshot::image` and decodes the texel.
- **Gizmo**: Bevy's `Gizmos` in a `GizmoConfigGroup` whose `render_layers` is the overlay layer, drawing three arrows at the selection. The interaction is plain math (screen distance to the arrow's segment, closest point between the cursor ray and the axis), so the script drives it with the same messages a pointer would.

[`spikes/b2_subapp`](../spikes/b2_subapp/src/main.rs), the **Edit World as a second whole `App`** inside the Studio process: its own world, schedules, asset server and its own `RenderApp`, built on the Studio's `RenderDevice` (`RenderCreation::Manual`), advanced by one exclusive system of the Studio (`edit.app.update()`), its picture handed to the Studio's render world by publishing the `GpuImage` of the target and inserting it under the id of a placeholder image that the UI node shows.

**Evidence.**

- The script (`SPIKE_B` lines): a click on `cube_b` with `cube_c` behind it on the same ray picks **`cube_b`** (the nearest); a click on the sky picks nothing; dragging the X arrow 90 px moves the cube by **+0.98 m on X and exactly 0 on Y and Z**.
- Pictures: [`b_viewport_gizmo_shell.png`](img/spikes/b_viewport_gizmo_shell.png) (the viewport with a gizmo on the selection, the v0.8 shell as the right zone) and [`b2_second_app.png`](img/spikes/b2_second_app.png) (a spinning cube drawn by the second App, shown in the Studio's window).

![viewport, gizmo and shell](img/spikes/b_viewport_gizmo_shell.png)

| Measurement (1024 by 640 target, noisy machine) | Result |
|---|---|
| Pick, pass always on: click to decoded id | 24 to 26 ms, 2 frames |
| Pick, pass on demand (the pick camera is active for one frame per click) | 4 frames (60 to 110 ms on the loaded machine; the pass is armed one frame after the click and read one frame later, it can be 2) |
| Frame time, 10,000 extra pickables (each with a proxy: 20,000 draws, 10,000 materials), pick pass always on / off | 14.4 ms / 11.5 ms: the pass costs about +3 ms (+25 %) at 10k |
| 30,000 extra pickables, always on / off | 39.8 ms / 34.9 ms |
| Pick pass on demand | **0 cost between clicks** (the camera is inactive), so the 10k budget (under 16.6 ms) holds |
| Idle | 0 steady-state frames with reactive winit (see (a)) |
| b2: `update()` of the second App, trivial scene | mean 1.92 ms, max 3.39 ms per frame, including its render world |

What went wrong on the way, because it is the real content of the verdict:

1. **A `SubApp` cannot be the Edit World.** `SubApp::update` runs only its own default schedule: it does not update sub-apps nested in it, and every Bevy render plugin registers on the hard-coded label `RenderApp`. The only way to get a second renderer is a second complete `App`, which is what b2 does.
2. **The second App works, with conditions.** (i) The Studio's `RenderInstance` is read after `finish()` and **before** `cleanup()`, because pipelined rendering moves the `RenderApp` to its own thread in `cleanup()`. (ii) **Pipelined rendering must be off in both apps**: with it on in the Studio, the two renderers interleave `push_error_scope`/`pop_error_scope` on the shared wgpu device and wgpu panics ("error scopes must be popped in reverse order"). (iii) Each app has its own pipeline cache (shaders compile twice), its own asset server (assets load twice) and its own `Assets<…>`, so **the v0.8 panels of the main world would not see the Edit World's assets**. (iv) The picture crosses the apps through the `GpuImage` (a wgpu texture handle): about 60 lines, no copy.
3. **Cameras that draw into one target must agree on `Msaa`.** An edit camera with the default 4x MSAA and an overlay camera with `Msaa::Off` produced a blank image. The overlay copies the scene camera's setting; the pick camera has its own target and is `Msaa::Off`.
4. `Screenshot::image` of an `Rgba8Unorm` image cannot be written with `save_to_disk` ("conversion into dynamic image not supported"); the ID texture is read from `ScreenshotCaptured` directly.
5. The pick proxy materials show up in the Materials page of the shell (see (a)).

**Verdict: GO with changes.** All three requirements are met. The change to the proposal: the Edit World is **the Studio's own `World` with the scene on the default render layer and editor-only things (pick proxies, gizmos, grid, icons) on layers above it**, not a sub-app. That keeps one asset server and one `Assets<…>` for the panels (one hot-reload path, no double compile) and costs nothing in the MVP, where the Edit World runs no user systems. The second-App variant is kept as an option (bead `prism-studio-nq1.33`) for Project Studio or if isolation ever matters.

**Consequences.**
- **S5** is the same-world design of `b_editworld` with the rules above: scene on layer 0, editor entities on layers 1 to 3, overlay and scene cameras share `Msaa`, pick camera on demand. The pick pass of the spike (one `StandardMaterial` per entity, a full-frame readback) is the floor: S5 should use one shared pick material with the id in `MeshTag` (Bevy 0.20 has it) or a Prism per-instance value, arm the camera in the click frame and read one texel (bead `prism-studio-nq1.26`).
- **S2/S6**: editor-owned assets need a way to stay out of the Materials list (a marker component or a flag on the asset).
- **S4**: a scene document spawns into the Studio world as entities under a scene root (despawn and respawn on tab switch; the document is the truth, not the world).

---

## (c) BRP attach and `registry.schema`, offline

**Question.** Can the Studio attach to a game over BRP, and get the schema of the game's own types without the game running?

**Built.** [`spikes/game_stub`](../spikes/game_stub/src/lib.rs) is a stand-in for a user's game: a Bevy app with user types (a struct with ranges worth having, an enum with struct and tuple variants, a struct with a `Vec`, an `Option`, a tuple and a `HashMap`, a component holding a `Handle<Mesh>` and an `Option<Entity>`, a generic component in two instantiations, a component that is not reflected at all, one that is reflected but never registered), `RemotePlugin` + `RemoteHttpPlugin` on `127.0.0.1:$PRISM_LINK_PORT`, and a custom `prism.hello` method. It has a hook, `PRISM_DUMP_SCHEMA=<file>`: finish the plugins (no window is created, that is the runner's job), write what `registry.schema` would answer, exit. [`spikes/cd_link`](../spikes/cd_link/src/main.rs) is the Studio side: a dependency-free JSON-RPC client over a `TcpStream` that runs the dump, launches the game, and talks to it.

**Evidence** (`SPIKE_C` lines).

| | |
|---|---|
| Offline dump | 1,186 types with `MinimalPlugins` (1,256 with `DefaultPlugins` + `PrismPlugins`); 8 to 25 ms for the dump itself, 0.2 to 2.5 s for the whole process (dyld and disk cache dominate); 883 KiB pretty-printed |
| `rpc.discover` | 24 methods, 1.4 to 18 ms |
| Online `registry.schema` | 20 to 48 ms with `with_crates: ["spike_game_stub"]` (50 types: the 7 user types, their `Handle`, `Option`, `Vec`, `HashMap` instantiations and generics); 36 to 75 ms for everything (1,186 types, 613 KB) |
| Offline against online, user crate | **49 of 50 identical**; the 50th (`Tagged<String>`) differs in `componentInfo` (storage, mutability), which the running game has not registered because it never spawned one; offline registers every reflected component before dumping, so the offline schema has **more**, never less |
| `world.query`, `get_components`, `mutate_components` (`Health.current = 10`), `spawn_entity` with an enum value (`{"Enemy": {"radius": 2.5}}`) | all work; entity ids are 64-bit numbers |
| A component that is not reflected (`NotReflected`) | listed by `world.list_components`, but `get_components` answers error `-23402 Unknown component type`, and the schema has no entry: the **opaque row** case of §4.5 is detectable |
| A component that is reflected but never `register_type`d (`Forgotten`) | **present in the registry and readable**: Bevy 0.20 registers reflected types automatically |
| Prism's own components (`VfxPlayer`, `ParticleEmitter`, the typed material wrappers) | **absent**: not one `prism_*` type is in the registry of an app with `PrismPlugins` (only `Handle<prism_…::Vfx>` and `MeshMaterial3d<…>` wrappers). None of them derives `Reflect` |

The schema's quality, read from the output: an enum's variants carry their shape (`Struct`, `Tuple`, unit), nested types are `$ref`s by full type path, `Option` and `Vec` are generics by path. But **no field docs, no ranges or units, and the field order is lost** (`properties` comes out sorted, with or without `serde_json`'s `preserve_order`: `lid, loot, opens` for a struct declared `loot, lid, opens`; `required` keeps declaration order only for the non-optional fields). `Handle<Mesh>` serialises as a `{"Uuid": …}` enum, not as an asset path, so the scene format's paths need the Studio's own handle codec, keyed by the schema's `AssetHandle` marker.

Other facts about BRP 0.20.1 that the design needs: methods registered with `RemotePlugin::with_method_main` (the plain `with_method` is private) can be instant or watching (SSE); a **second server for the render app** exists (`with_method_render`, port 15703); the HTTP side answers `transfer-encoding: chunked` and keeps the connection alive; **there is no authentication** (`with_headers` only adds response headers), so the per-session token of §2.3 is ours to build; in 0.20 resources are entities.

**Verdict: GO with changes.** Attach, edit and offline schema all work, and offline equals online. Changes: the schema tool is a hook in the game binary (the `studio` feature's `StudioLink` handles `PRISM_DUMP_SCHEMA`), not "a tiny binary built from your crate": the game's own `main` knows which plugins register which types, and a second binary would have to duplicate that list. The schema needs a reader of our own (see the consequences) and Prism's components need `Reflect`.

**Consequences.**
- **S4** (schema-driven Details): the Studio reads the `TypeRegistry` through its own code in the dump hook rather than through `registry.schema`'s JSON, to keep field order, add docs and ranges, and encode asset handles (bead `prism-studio-nq1.29`). Turning on `serde_json`'s `preserve_order` was tried and does not help: the order is lost in `JsonSchemaBevyType` before it is serialised.
- **S4/S5**: `VfxPlayer`, `ParticleEmitter` and the material components cannot be added from a schema until Prism makes them `Reflect` (Prism-side list, item 2); a scene of this session's era would need a Studio adapter for them.
- **S7**: `StudioLink` must add the token, `prism.hello`, the dump hook, and serve both BRP ports (bead `prism-studio-nq1.27`).

---

## (d) Process launch, `prism.hello`, the embedded view

**Question.** How fast can the Studio start the game and know it is up, and what is the best way to show the game inside a Studio tab on macOS: an `IOSurface` or a frame stream?

**Built.** `spike_cd_link` spawns `spike_game_stub` with `PRISM_LINK_PORT` (a port the Studio picked) and polls `prism.hello` until it answers; it then kills the game and times the next request. [`spikes/d_iosurface`](../spikes/d_iosurface/src/main.rs): raw FFI to `IOSurface` and `CoreFoundation`, no crates; the parent creates a 1920 by 1080 BGRA surface, a child process looks it up by id, writes a counter and a pixel, and the parent reads them back. `b_editworld` with `STUDIO_B_STREAM=1` reads the colour image back **every frame** with a ring of three in-flight readbacks, a copy of each frame included: what a game process would do to feed a shared-memory ring.

**Evidence.**

| | |
|---|---|
| Spawn to answered `prism.hello`, windowless stub | **56 ms** |
| The same, windowed game with `DefaultPlugins` and `PrismPlugins` (release) | **310 ms** |
| Request to a killed game | fails in **3.3 ms**, `Connection refused`: a closed socket, never a hang |
| `IOSurface` shared across processes | **works**, with `kIOSurfaceIsGlobal` (a surface without it: `IOSurfaceLookup` returns null in the other process). The child saw the parent's bytes, and the parent saw the child's writes (counter `0x2a`, pixel `10 20 30 ff`). Spawn, lookup and write: 7 to 8 ms |
| `memcpy` of one 1080p BGRA frame out of the surface | 0.11 ms |
| Frame stream, 1920 by 1080 (8.3 MB a frame), three readbacks in flight | 600 frames delivered in about 700 (about 85 %); 1,500 frames took 20.0 and 22.7 s without the stream and 22.1 and 22.0 s with it: **no measurable difference** (within the noise of the machine) |
| Frame stream, 1024 by 640 | 600 frames in about 700 |

The `IOSurface` global id is **deprecated** by Apple and works here, unsandboxed, on the same user. The supported path is `IOSurfaceCreateMachPort` and a bootstrap or XPC channel. The GPU half is **not built**: a `MTLTexture` from the `IOSurface` in each process (`newTextureWithDescriptor:iosurface:plane:`, through `objc2-metal`, which is already in the registry), imported with wgpu 30's `wgpu::hal::metal::Device::texture_from_raw` and `Device::create_texture_from_hal`, and Bevy 0.20's `ManualTextureViews` / `RenderTarget::TextureView` on the game side. All three entry points exist (checked in the sources). What is unknown: synchronisation between the two processes' GPU work (a shared frame counter or an `MTLSharedEvent`; without one the Studio can show a torn frame) and whether wgpu's Metal backend accepts the surface's pixel format as a render attachment.

**Verdict: GO with changes.** Launch and handshake are fast and robust. **Changes**: (1) `prism.hello` is a **Studio request** to the game, not a message the game sends (BRP's server is in the game; §2.3's "game to Studio" is wrong); the game's pushes (logs, profiler) are watching methods over SSE. (2) The embedded view should be built **frame stream first** (S13, no GPU interop, portable, measured at no cost), with the `IOSurface` path as the macOS optimisation behind the same panel; the proposal had it the other way round.

**Consequences.** **S7**: the Studio picks the port and passes it and a token in the environment, polls `prism.hello`, treats a refused connection as "the game ended" and shows the exit status. **S13**: frame stream first; the `IOSurface` GPU half is a one-day sub-spike at its start (bead `prism-studio-nq1.28`).

---

## (e) A lossless document for `.scene.ron`

**Question.** Can Prism's `ron_doc` keep a scene file's comments, order and layout, with one edit changing one line?

**Built.** [`spikes/e_lossless`](../spikes/e_lossless/src/lib.rs) (about 350 lines) and its [fixture](../spikes/e_lossless/fixtures/hall.scene.ron), which is the proposal's own `hall.scene.ron` plus comments of every kind. First a reading of `ron_doc`: it **cannot be reused as is**. Its parser is `MatDoc`, which knows the root keys of a `.mat.ron` and one level of sections (`params`, `textures`, …) through a `Section` enum; fed the scene it answers `unknown key 'version'; keys: type, parent, shader, …`. On a `.mat.ron` it works as designed (one line changed). What `ron_doc` proved is the **technique**, and the spike generalises it: let `ron` itself parse the text and give back each value as a `RawValue` slice borrowed from the input (so the spans are exact, for the whole RON grammar), then splice only the slice that changes and re-parse the result; if the new text does not parse, nothing changes. The public API is path-addressed: a path is a list of steps (a struct field, a map key, a list item by the `id` of its struct or by index), with `set`, `set_entry` (replace or add a line), `push_item` and `remove`, using `ron_doc`'s layout rules (the sibling's indentation, comma handling, the whole line removed with its trailing comment).

**Evidence.** `cargo test --release -p spike_e_lossless`: 7 tests pass. `cargo run --release -p spike_e_lossless` prints the diffs:

| Edit | Diff |
|---|---|
| open, change nothing, write | byte identical (1,575 bytes) |
| a slider drag (`crystal:Pulse.period` 1.4 to 2.0) | −1 +1, the trailing comment untouched |
| an override added to an inline map | −1 +1 (the line of the map) |
| an override added to a multi-line map | **+1** (a new line with the sibling's indentation) |
| revert an override | **−1** (the line and its comment) |
| add an entity | +1 |
| delete an entity (five lines of it) | −5, nothing else |
| change a tuple in `settings` | −1 +1 |
| comments after all of the above | all four kinds kept (`//` at the top, a comment before an entity, a `/* … */` block, a trailing one) |
| an edit that would not parse | rejected, text unchanged |
| a random walk of 3,000 `set`s (each changes at most one line, never changes the number of comments) and 500 inserts and removes on a map | the document parses after every step |

**Verdict: GO with changes.** One edit is one line, comments and order survive, and failure is safe. Change: `ron_doc` is mat-only, so the S2 document layer is a generalisation of it (promoted to a `prism_doc` crate, as the proposal already allowed), not a reuse. Known gaps of the spike, all of them tests to write, none a doubt about the approach: map keys with escapes or non-string keys (`ron` cannot borrow them), CRLF files, a comment between a key and its value, and `ron` features outside the Prism subset (`#![enable(…)]` extensions).

**Consequences.** **S1/S2**: the document layer is `prism_doc` (bead `prism-studio-nq1.25`): move this code, add the gaps as tests, and give each `AssetKind` a round-trip golden. **S8**: patches map straight onto `set_entry` and `remove` on `overrides`, one line each, as §1.4 promises.

---

## (f) BSN on Bevy 0.20.1

**Question.** Is there a `.bsn` loader, a lossless writer, and a way to read a scene's patches?

**Built.** A read of `bevy_scene 0.20.1` and `bevy_scene_macros 0.20.1` in `~/.cargo/registry`, and [`spikes/f_bsn`](../spikes/f_bsn/src/main.rs), which exercises what is public.

**Evidence.**

| Question | Answer |
|---|---|
| A `.bsn` loader | **None.** The crate's own docs say "the `.bsn` file format is not yet released" (`spawn.rs`, many places; `lib.rs`: "in the future, `.bsn` asset files"). `AssetServer::load("scenes/level.bsn")` ends in `MissingAssetLoader`. There is no `AssetLoader` for scenes anywhere in `bevy_scene`, `bevy_asset` or `bevy_internal` |
| A parser or a writer | The BSN grammar lives in `bevy_scene_macros`, a `proc-macro = true` crate: it **cannot be used as a library**, and it parses Rust tokens, not text. There is no printer |
| Reading a scene | `Scene` is an opaque trait (`resolve` into a `ResolvedScene`); patches are `FnOnce` closures (`TemplatePatch`) |
| What a resolved scene exposes | `ResolvedScene`'s fields are private. Its `Debug` prints the `TypeId`s of its templates and nothing else (`template_types: [TypeId(0x7f55…), …]`). `get_direct_erased_template(TypeId)` returns a `&dyn ErasedTemplate` (`Any + Send + Sync`) that can be downcast **to a type you already know** (it gave `Health { current: 80.0, max: 0.0 }`), but `ErasedTemplate` is not `Reflect` and cannot be enumerated or serialised |
| Which fields a patch set | **Lost.** `Health { current: 80.0 }` is merged into the template at resolve time: the result is `max: 0.0`, indistinguishable from `max: 0.0` written out. §1.4's source tags (`file`, `inherited`, `default`) cannot be computed from a BSN scene |
| Other | In 0.20 the entity-list syntax with parentheses is deprecated (`--` separates entities) and `Name` is stored `Hashed` |

**Verdict: NO-GO to adopt BSN now**, which is what the proposal assumed. The three upstream asks of §5.3 (a loader, a lossless parse and print, an inspectable patch API) are all still open, and the last is worse than "inspect": the patch information is destroyed at resolve.

**Consequences.** Nothing changes: `.scene.ron` with the SDM stays (decision D6); the SDM must keep its own record of which fields an entity sets (it does: that is the whole `overrides` map). Re-run `spikes/f_bsn` and the source read at every Bevy release (bead `prism-studio-nq1.32`).

---

## (g) Fidelity: a material and a VFX, Edit World against game

**Question.** Does a Prism material and a VFX render the same in the Edit World as in a game?

**Built.** [`spikes/g_fidelity`](../spikes/g_fidelity/src/main.rs). One scene: the graph material `moss_stone_mat.mat.ron` (a `.pgraph` with a texture) on a sphere, a floor, a shadowed directional light, and the `inspector_demo.vfx.ron` effect (two emitters of the `curve_sparks` module, a light track). Rendered:

- **as a game**: one camera drawing into a 960 by 600 image, default layers;
- **as the Edit World**: the same entities on a render layer, the camera drawing into an image shown by a UI node, an overlay camera (layer 3) and an **active** pick camera (layer 2) in the same world, **and the v0.8 shell open** beside it.

Both with fixed 1/60 s steps, synchronous pipeline compilation, the effect spawned only after every asset has loaded and seeded (`with_seed(7)`), the capture 120 frames after the spawn. `--mode compare` runs each in a fresh process and compares with Prism's own golden machinery (`prism_test::golden::ImageDiff`).

**Evidence** (`SPIKE_G` lines; pictures [`g_game.png`](img/spikes/g_game.png), [`g_edit_layer0.png`](img/spikes/g_edit_layer0.png), [`g_edit_layer1.png`](img/spikes/g_edit_layer1.png)).

| Comparison | Differing pixels (any) | Over 8/255 | Max |
|---|---|---|---|
| game against game (the noise floor) | 6,000 to 7,000 | **0** | 2 to 3 |
| game against Edit World, **scene on layer 0** | 6,429 | **0** | 2 to 3 |
| game against Edit World, **material region only** (x < 560, no particles) | **0** | 0 | 0 |
| game against Edit World, scene on **layer 1** | 31,597 | **29,923 (5.2 %)** | 212 |
| game against Edit World, camera with `Msaa::Off` | 32,938 | 30,989 (5.4 %) | 212 |
| the pick camera (layer 2) with the effect playing: non-black pixels | 0 | | |

| game | Edit World, layer 0 | Edit World, layer 1 |
|---|---|---|
| ![game](img/spikes/g_game.png) | ![edit 0](img/spikes/g_edit_layer0.png) | ![edit 1](img/spikes/g_edit_layer1.png) |

What it says:

1. **The material is exact**: 0 of 336,000 pixels differ in the material's region, in a window with the shell open and two more cameras in the world.
2. **The VFX is as exact as the VFX is**: run against run of the *same* setup differs by up to 3/255 on a few thousand pixels (the particle pipeline is not bit-deterministic, probably the order of its atomics), and the Edit World differs from the game by exactly that and no more.
3. **Prism's particles ignore `RenderLayers`.** With the `VfxPlayer` and everything else on layer 1 the sparks **disappear** (the third picture; the light track still works, so the floor still glows): the entities that draw the particles are Prism's own and carry the default layer. Putting the whole scene on the default layer 0 makes the picture identical, and the editor-only layers (2 pick, 3 overlay) stay clean (0 non-black pixels in the pick image while the effect plays). Hence the S5 rule: **scene on layer 0**.
4. **The camera must be the game's camera.** `Msaa::Off` against the default 4x differs on 5 % of the pixels. The Edit World camera is built from the scene's camera entity (`Camera3d`, `Msaa`, `Tonemapping`, `Bloom`, …), not from a fixed editor camera.

**Verdict: GO**, on the two conditions (layer 0, mirrored camera). The Studio's tolerance in the manifest (`max_level: 1`, §1.2) is too tight for any scene with a Prism VFX: it needs to be per check, 3 for those.

**Consequences.** **S5**: the layer rule and the camera mirroring are part of the Edit World, and a standing check renders a scene both ways (bead `prism-studio-nq1.31`, it is this spike turned into a test). **S15**: goldens carry their own tolerance. Not covered: compute graphs, post-processing stacks, 2D, HDR/bloom cameras, a window surface instead of an image (a different texture format, same sRGB values), more than one VFX instance.

---

## Prism-side issues found

For the author to file in the Prism repository when convenient (S0 does not create beads there; they are tracked together in `prism-studio-nq1.30`).

1. **Particle draws ignore `RenderLayers`** (`prism_particles`/`prism_vfx`): the entities that draw an emitter's particles must take the layers of the `VfxPlayer` or `ParticleEmitter` that owns them. Without it an editor cannot keep a scene off its pick or overlay cameras, and a game cannot use layers for split-screen or minimaps with Prism effects. Spike (g).
2. **Prism's components are not `Reflect`**: `VfxPlayer`, `ParticleEmitter`, the typed material wrappers and the instance components appear in no type registry, so the schema-driven Studio cannot add, show or save them. Each needs `#[derive(Reflect)]` and `#[reflect(Component)]` (some hold `Handle`s and closures: a reflected mirror may be easier). Spike (c).
3. **The shell's pages are a closed enum** (`shell::Group`, six, and `[Panel; 6]` in `ShellLayout`): a host cannot add pages. A page registry (title, icon, builder, sub-pages) is the smallest change. Spike (a).
4. **No `InspectorBackend`, and no way to exclude editor-owned assets** from the Materials, Textures and Compute lists. The proposal's §4.2 assumes the first; the second is what the Edit World's own materials need. Spikes (a), (b).
5. **`PrismPlugins` bundles `InspectorPlugin`** (and its `F12`) under the `inspector` feature, so a host cannot decide when the shell exists. Spike (a).
6. **Golden tolerance for VFX**: the particle pipeline is not bit-deterministic across runs (at most 3/255 on a few thousand pixels in a 960 by 600 scene); a golden of an effect needs `max_level` of at least 3. Not a bug, a fact the goldens policy has to know. Spike (g).

## Follow-up beads (parent `prism-studio-nq1`)

| Bead | What |
|---|---|
| `prism-studio-nq1.25` | `prism_doc`: promote the generic lossless document, with the gaps of (e) as tests |
| `prism-studio-nq1.26` | Edit World pick pass: `MeshTag`, on-demand arming, one-texel readback |
| `prism-studio-nq1.27` | `StudioLink`: token, `prism.hello`, SSE logs, schema hook, ports |
| `prism-studio-nq1.28` | Embedded game view: the GPU half of the `IOSurface` path (first day of S13) |
| `prism-studio-nq1.29` | Schema extras for Details: docs, ranges, order, the asset-handle codec |
| `prism-studio-nq1.30` | The Prism-side issues above, to file in Prism |
| `prism-studio-nq1.31` | A standing fidelity check (spike g as a test) |
| `prism-studio-nq1.32` | Re-check BSN at Bevy 0.21 (P4) |
| `prism-studio-nq1.33` | The Edit World as a second `App`: revisit at S18 or for Project Studio (P4) |

The seven spike beads are `prism-studio-nq1.5.1` to `.7`, closed.
