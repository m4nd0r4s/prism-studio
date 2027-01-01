# Plugins and local marketplace (plan, 2026-12-14)

Approved direction. It runs after S10 (undo), because every plugin edit must be undoable. S17 templates become a package kind.

## Package = the single unit
Plugins, asset packs, material packs, templates and script libraries are all *packages*: a folder or a `.prismpkg` with a `package.toml`.

```toml
[package]
id = "prism.dungeon-gen"
version = "0.3.0"
kinds = ["editor-tool", "runtime"]
requires = { studio = "^0.2", prism = "^0.8", gobo = "^0.5" }
depends = { "prism.noise" = "^1" }
provides = []            # interface ids, e.g. ["physics"]
permissions = []         # "fs:outside-project", "net", "process"

[contents]
assets = "assets/"
scripts = "scripts/"
rust = "crate/"
```

## Code tiers
| Tier | What | Runs | Risk |
|---|---|---|---|
| Content | assets, prefabs, materials, UI, audio | copied into the project on install: `assets/packages/<id>/...` (see "Package assets") | none |
| Gobo libraries | Gobo modules | `<scripts root>/pkg/<id>` link, read-only view at `pkg://<id>/scripts` | runs in the game |
| Editor extensions (Gobo) | tools, panels, importers, inspectors, generators | in-Studio Gobo VM, capability-gated | low |
| Runtime native (Rust) | Bevy plugins for the game | added to a generated `prism_packages` crate that the game depends on | compiled code; confirm on install |

Native *editor* extensions come later. They will run as an out-of-process extension host over a protocol (like StudioLink and LSP), never as dylibs.

## Studio extension API (Gobo `editor::`)
- Commands, menu items, shortcuts and command-palette entries.
- Panels built with the `ui` module.
- Viewport tools and gizmos, and actions on the selection.
- New asset kinds: importer, thumbnail, inspector, editor.
- Document edits only through the document manager, so they are always undoable.
- Generators: New → From template, and Generate….
- Hooks: on save, on Play, on build.

## Local registry and marketplace
- **Cache:** `~/.prism/packages/<id>/<ver>/`, content-hashed.
- **Index:** `~/.prism/registry/index.json`. The same format will later be served over HTTP, and the remote marketplace will use the same UI.
- **Per project:** `[packages]` in `Prism.toml`, plus `prism.lock` with exact versions and hashes.
- **Studio Marketplace panel:**
  - browse by kind and tag;
  - preview, versions, changelog;
  - install, update, remove;
  - shows the permissions a package asks for.
- **CLI:** `prism pkg new | pack | install --path | publish --local`, with linked dev packages that hot-reload.

## Physics: separate backend plugins (decision 2026-12-14)
Physics is **not** a locked common interface. Each backend is its own package with its own idiomatic Gobo API. The user installs the one they want and uses that API directly.

- **`prism.physics-rapier` (first).**
  - Wraps bevy_rapier.
  - Exposes `rapier::` in Gobo: bodies, colliders, queries, events, character controller, joints, and the full feature set.
  - Its components are reflected, so the Studio's Properties and Add Component work through the generic path.
  - Collider gizmos and tools come as the plugin's own editor extension, through the K2 API (three small generic additions made for it: `editor::layer`, `editor::play_call`, `editor::file_exists`, and `[rust] category` in `package.toml` for the Add Component menu).
- **`prism.physics-avian` (later).** The same idea, with its own `avian::` API.
- **The Studio stays generic.** Nothing in the Studio core is physics-specific; everything comes from the plugin.
- **Why:**
  - No lowest-common-denominator API that hides each engine's strengths.
  - No up-front lock-in.
  - Less maintenance.
- **Revisit rule of two.** Once both backends exist and real projects show common needs, design an optional thin facade (for example `physics::raycast` and collision events) from the two real APIs, rather than guessing it now. Still open: 2D vs 3D packages, and how events reach Gobo (messages vs `@on(collision)`).

## Phases
1. **K1:** package format, local registry, content packs, Marketplace panel, lockfile.
2. **K2:** Gobo editor extensions: commands, panels, tools, asset kinds, permissions.
3. **K3:** runtime packages (Rust plus Gobo) and the generated `prism_packages` crate (done; no provider interface, see `docs/runtime-packages.md`).
4. **K4:** the Rapier physics plugin (`rapier::` Gobo API, editor gizmos), with Volley collisions moved onto it. Avian comes later as its own plugin. **Done 2026-12-15**: `packages/prism.physics-rapier` (README: API, components, layers, "Choosing a physics backend"); Volley's hits are sensors and events, Halflight's beam solver casts with `rapier::raycast`. Events reach Gobo as `@on(event)` with an `EnterSensor`-style argument; the `@on(enter_sensor)` hook form needs a Gobo hook kind.
5. **K5:** first-party plugins as proofs of the API: Array/formation tool, Dungeon generator, Tilemap, a material pack. **Done 2026-12-15** (see "K5, as built").
6. **Later:**
   - out-of-process native extensions;
   - a remote marketplace with signing, publishers and ratings.

## K1, as built (2026-12-14)

Package foundation, content-only packages and the local marketplace. Code kinds (`editor-tool`,
`runtime`) parsed but were refused in K1 (K2 and K3 lifted that).

**Format.** A package is a folder or a `.prismpkg` with a `package.toml` (`id` as `publisher.name`,
`version`, `kinds`, `requires`, `depends`, `provides`, `permissions`, `[contents]`). Parsing lists
**every** problem at once and points at the line. One version per id (resolver in
`prism_studio_core::pkg::resolve`, a small semver with `^ ~ >= < =` and comma lists; conflicts name
both sides). Content hash = sha256 over the sorted files.

**Registry.** `~/.prism` (`$PRISM_HOME`): `packages/<id>/<ver>/` (the cache, read-only files, hash
verified on use) and `registry/index.json` (format 1: id → versions with the full metadata and an
`archive` path relative to `registry/`; a server would put a URL there).

**In a project.** `[packages]` in `Prism.toml` (`"id" = "^1.0.0"`, or `{ path = "../dir" }` for a
linked dev package) and `prism.lock` (version, hash; sorted, one layout: the same packages are the
same bytes). A package's **assets are copied into the project** (see "Package assets" below); only the Gobo
modules of a script library keep a read-only view at `pkg://<id>/scripts` (for browsing and *Make
local copy*; the game reads them through the `pkg::` link). A linked package is read in place and **hot-reloads** (the watcher sees its
files). Install, remove, update and link are *plans* (`pkg::install::plan`) applied as **one step
of the project history**: the History panel shows it, Cmd+Z takes it back.

**CLI.** `prism pkg new | pack | install [id[@req]] [--path DIR|FILE] [--link] [--dry-run] | remove |
update [id] | list [--available --search --kind --tag] | publish --local`. `install` with no
argument restores everything `prism.lock` pins. `prism check` reports `packages/*` problems
(lock missing or stale, not installed on this machine, hash mismatch, orphans, code kinds).

**Marketplace panel** (`studio.marketplace`, *Window ▸ Marketplace*, dockable): Browse (search, a
chip per kind and tag, cards with thumbnails), Installed (update badge, *Update all*, Remove), the
details page (thumbnail and gallery, versions, changelog of the shown version, dependencies,
provided interfaces, permissions) and Install / Update / Switch / Remove. The panel shows the line
`Installing …` for a few frames before it works (a local registry is instant; a remote one will not
be).

**Seeds** (`packages/`, published by `scripts/seed-packages.sh`): `prism.prototype-materials` (a
world-space grid shader and six variants), `prism.ui-kit-dark` (Volley's theme made general: a
style sheet and four widget prefabs), `prism.watercolour` (Halflight's surface and its three
variants; the three post shaders ship as source: a post pass is registered in Rust, a runtime
package, K3). Volley installs `prism.prototype-materials` and uses it in `demo/packages.scene.ron`.

**Deviations from the plan.**
- `.prismpkg` is a zip with **stored** entries only (no deflate: no new dependency, and the same
  folder packs to the same bytes). The reader says "repack with `prism pkg pack`" for deflate.
- Gobo finds modules by path under **one** script root, and cannot be changed, so a script
  library's `scripts/` is exposed by a generated, git-ignored **symlink**
  `<scripts root>/pkg/<id with . and - as _>` and a project writes `use pkg::t_lib::util`. Unix
  only for now.
- *(Superseded 2026-12-15: there is no `pkg://` asset source and no `prism_pkg_source` crate; see
  "Package assets".)*
- `requires.gobo` is not checked; `requires.studio` and `requires.prism` are.

## K2, as built (2026-12-14)

Editor extensions: packages of kind `editor-tool` (the authoring guide is `docs/extensions.md`).
`editor-tool` is no longer refused (`runtime` came with K3).

- **Host.** `prism_studio_core::ext`: one Gobo VM per enabled extension (`gobo-host`, a path
  dependency on the sibling `gobo` repo), `activate` registers, callbacks run by name
  (`main::fn`), budget of 60 M instructions and 400 ms per call (8 s for a generator), errors
  isolated per extension and shown in Problems (`ext:<id>`), edits applied as one batch and rolled
  back on failure. Linked and installed packages alike are polled for edits (0.5 s) and hot-reloaded;
  a broken edit keeps the last good version.
- **API.** Gobo host modules `editor` and `ui` (`prism pkg api` prints the interface with docs; the
  scaffold ships it as `editor/host.goboi`). Studio side: `ext_ui.rs` (Tools menu, palette,
  shortcuts, panels as dock tabs `ext.<id>.<panel>`, generator form, toolbar buttons, asset kinds
  through `Session::set_extension_kinds`, hooks), `viewport/ext_draw.rs` (gizmos and the preview
  layer), `StudioCommand::Ext` (undo audit: delegates to the document manager).
- **Permissions.** Declared in `package.toml`, approved per project and machine in
  `.prism/extensions.toml` (CLI `prism pkg install --allow`, the Marketplace's Installed tab).
  Without approval the call fails naming the permission. `net` is gated but has no client yet.
- **Proof.** `prism.array-tool` (parity with the I9 tool; **K5 removed the built-in**),
  `prism.dungeon-gen` (BSP rooms and corridors; since K5 plain coloured blocks). Checks: `PRISM_STUDIO_CHECK_ONLY=k2` (56) and `tests/extensions.rs`.
- **Not built:** see the end of `docs/extensions.md`.

## K3, as built (2026-12-15)

Runtime packages: Rust Bevy plugins plus Gobo modules that run in the game. The authoring and
user guide is `docs/runtime-packages.md`.

- **Generated crate.** `.prism/gen/prism_packages` (git-ignored: it holds absolute cache paths),
  one path dependency per runtime package into `~/.prism`, one `PrismPackagesPlugin`. The game
  depends on it once and adds the plugin once; `prism new` does both.
- **Lifecycle.** Install, remove and update regenerate it inside the same `PkgPlan` (one History
  step) and ask for a rebuild; the schema dump is refreshed so components reach Add Component.
  The lockfile hash covers the Rust sources (not `target/`).
- **Install UX.** Compiled code needs a confirmation (Studio card, CLI `--yes`) listing the
  crate's dependencies. `requires` is checked against the project's Studio, Prism, Bevy and Gobo
  versions with the versions in the message. Build errors name the package.
- **Proof.** `prism.tween-extras` (reflected `Bob`, Gobo module `tweenx`, `juice.gobo`), installed
  in Volley. Check: `PRISM_STUDIO_CHECK_ONLY=k3` (56).
- **Known limit (gone).** A shader inside a package (`pkg://id/x.wesl`) could not be a material's
  user module; since 2026-12-15 package assets are project files, so it can ("Package assets").

## K5, as built (2026-12-15)

Four first-party packages, polished, all in the local registry (`scripts/seed-packages.sh`), each with a
description, README, `CHANGELOG.md` section for its version and a card picture (`thumbnail`, drawn by
`scripts/seed_images.py`; there is no separate icon field, the thumbnail is the card's face).
`prism_studio_core/tests/first_party.rs` asserts that for every package in `packages/`.

- **`prism.array-tool` 1.1.0, and the built-in Array tool is gone.** The extension has parity (the same
  scene text as the removed code, proved by `tests/extensions.rs` against the reference maths, now
  `tests/support/array_oracle.rs`): the defaults of the old tool, a panel titled with the entity, **Cancel**
  and **Apply**, a Path "Click to add / Done" toggle with a first point, guides over the viewport and error
  toasts. **Migration note:** *Edit > Array…*, the viewport toolbar button and the Hierarchy row-menu
  entry are gone from the Studio; install the package (`prism pkg install prism.array-tool`) and use
  *Tools > Array…* (**Cmd+Alt+A**). Projects that never used it lose nothing; the scenes it made are plain
  scenes. Not carried over: the Hierarchy row-menu entry (extensions have no row-menu API yet).
- **`prism.dungeon-gen` 1.1.0.** A panel (seed with Next / Random, size, splits, smallest room, pillars,
  *merge tiles into strips*, five **looks**: Stone, Moss, Sand, Ember, Ice), a live preview, one undo step,
  output as a **scene** (`levels/`) or a **prefab** (`prefabs/`, role Prefab); an existing name gets `_2`,
  never overwritten. Needs no other package. New core API for it: `editor::scene_role(scene, "level"|"prefab")`.
  **(1.1.0; since 1.2.0 the *Prototype grid* look is back with its own copied shader materials, see "Package assets")** the blocks are `PrimitiveMesh`
  with a `color`, which is a plain lit StandardMaterial (no shader, no material file), so the dungeon
  opens and draws in the Studio, in Play and in a built game. The old output used the prefabs of
  `prism.prototype-materials`, whose grid shader the pipeline cannot load from a package (still true:
  that package is untouched, its hash is pinned by Volley). *(It came back in 1.2.0, see "Package assets".)*
- **`prism.material-pack` 1.0.0** (content only): twelve materials with thumbnails (gold, copper, steel,
  chrome, plastic_red, rubber, ceramic, neon_cyan on `pack_pbr`; slate, sandstone, concrete, wood on a
  procedural world-space grain, `pack_stone`). **Workaround:** a package cannot ship a shader that a
  material can name (x42, and Prism has no built-in surface shader that a `.mat.ron` can select), so
  the package uses the new manifest key **`[contents] project = "project/"`**: its files are copied into
  the project's primary asset root on install, where the shader path is the project's own. Rules (tests
  in `tests/packages.rs`): one project-history step for install, update and removal (Undo project takes it
  all back); a file you edited is kept on update and removal with a note; a file that already exists is not
  replaced; a file you deleted does not come back; empty folders the package made are pruned; the files
  are **tracked in the catalog** (so `prism check` has no "not in the catalog" warning) and leave it on
  removal, in the Studio and in the CLI. A package may have `project` instead of `assets`
  (kinds `asset-pack`, `material-pack`, `ui-kit`).
  *(Since 1.1.0 the pack uses plain `[contents] assets`: its files are `assets/packages/prism_material_pack/materials/`.)*
- **`prism.tilemap` 1.0.0** (runtime + editor tool). Runtime crate `prism_tilemap`: `TileMap { palette, cell,
  chunk }`, `TileLayer { cells }` (text `"x,z,tile;..."`, children of the map, the layer's height is its
  Transform), the asset `*.tilepalette.ron` (one box tile a line: size, offset, colour, metallic,
  roughness, emissive) and a system that builds **one merged mesh per chunk and tile kind** and rebuilds
  only the layer that changed (tests in the throwaway workspace: cells, mesh counts, a headless app).
  Editor part: panel and viewport tool (Paint, Erase, Rect, Fill, Alt erases, layers), the tiles over the
  viewport as gizmo boxes, *Add tile map* / *Add layer* commands, the *Tile palette* asset kind with card
  and inspector, a *New tile palette* generator (Dungeon, Garden, Blocks). A stroke is accumulated in the
  extension state and written on release as one `set_field`: **one undo step per stroke**. Limits are in
  the package README (the Studio viewport shows gizmos, the meshes are drawn in Play; painting is on the
  ground plane; no Gobo API; no glTF tiles or auto-tiling; the overlay stops at 3 000 boxes).
  Halflight's iso rooms may use it later (a tile is a box today; the next step is mesh tiles).
- **Checks.** `PRISM_STUDIO_CHECK_ONLY=k5` (68): per package install, use, undo, **update** (the array
  tool published as 1.1.1 and updated from the Marketplace) and uninstall leaving the project clean; the
  material pack's twelve thumbnails render (no blank render); the tile map's install asks before native
  code. `tests/extensions.rs` covers the array parity, the dungeon and the tile map tool without a window.
  k1, k2, k3, k4, `volleydocs` and `history` were re-run (see the session report).
- **Follow-ups (beads):** `volley` lock pins the 1.0.0 array-tool and dungeon-gen (needs
  `prism pkg update`, Volley is out of scope here); a *Prototype grid* look for the dungeon once x42 is
  fixed; a row-menu API for extensions; tile maps: mesh tiles, auto-tiling, painting at the layer's height, a Gobo
  API; the array preview under a rotated parent; the material pack's update flow when the files were moved.

## Package assets (Studio owns them, 2026-12-15)

**Decision.** Prism only ever sees normal project paths. A package's assets are **vendored**: the
Studio copies them into the project and `pkg://` is gone for assets (the Prism ask `x42`, "load a
shader from `pkg://`", is *won't do: Studio vendors assets*). The generalised K5 `[contents] project`
mechanism applies to **every** package with `[contents] assets`.

- **Where.** `<primary asset root>/packages/<id>/…`, with `.` and `-` of the id written `_`
  (`prism.dungeon-gen` is `assets/packages/prism_dungeon_gen/`). The folder name is made of
  identifiers because a shader's asset path is its WESL module path
  (`package::packages::prism_dungeon_gen::materials::dungeon_grid`). Two ids that give one folder
  are refused. The files inside keep the package's own layout (`assets/materials/x.mat.ron` is
  `packages/<id>/materials/x.mat.ron`).
- **How the files name each other.** By their project paths: a package author writes
  `packages/prism_watercolour/materials/watercolour.wesl`, never `pkg://`. (`prism check` warns
  `packages/pkg-scheme` on a package that still writes it, and `packages/not-copied` when a
  package is installed but its files are not in the project: `prism pkg update <id>` copies them.)
- **The catalog.** Each copy is an entry of `assets/catalog.ron` with an **origin**:
  `origin: ( package: "prism.dungeon-gen", version: "1.2.0", source: "<hash as copied>" )`. The
  `source` hash is the file as the package wrote it, so a file whose hash is another was **edited**.
  The Assets browser shows the folder as a collapsible **Packages** section, each package named by
  its id.
- **Install** copies the files (an existing file the project has with other bytes is kept, with a
  note). **Update** brings an unedited file to the new version, keeps an edited one (a note), does
  not bring back one the person deleted, and adds what is new. **Uninstall** removes the files the
  person did not change, keeps an edited one (it is theirs now: its origin leaves the catalog) and
  prunes the folders that go empty. Each of install, update and uninstall is **one undo step** of
  the project history (the files, the catalog and `Prism.toml` / `prism.lock` together).
- **`[contents] project`** (K5) is still there for a package that needs files at exact project
  paths; `assets` is the normal key. Material packs, UI kits and asset packs use `assets`.
- **Linked dev packages** are copied on link; while the Studio is open a change in the package's folder
  reaches the copy by itself (so the game reloads it), and `prism pkg update <id>` (the Marketplace's
  Update) does the same. An edited copy is kept and a file you deleted is not brought back:
  `.prism/linked/<package>.json` (local) says what the package had at the last copy. Undo of the link
  takes the live copies back too.
- **What `pkg://` is left for.** Editor-extension code, which never ships in the game
  (`pkg://<id>/editor/…` in an extension's errors and its own file reads), and the read-only
  Assets view of a script library's Gobo modules (`pkg://<id>/scripts/…`). A game never reads a
  `pkg://` path, so a built game needs no registry: the assets are already in its `assets/`.
- **Check:** `PRISM_STUDIO_CHECK_ONLY=pkgassets` (install, the catalog origin, the Packages section,
  update keeping an edit and not restoring a deletion, undo, uninstall leaving the project clean),
  `tests/packages.rs` and `k1`, `k5`, `k2fixvolley`.

## Plugin ideas
- **Procedural:** dungeon (BSP), WFC tilemaps, noise terrain, scatter painter, array/formation tool, splines.
- **Gameplay:**
  - physics (Rapier, then Avian);
  - navmesh and A*;
  - dialogue graph;
  - inventory and quests;
  - behaviour trees and state machines;
  - camera rigs;
  - input prompts;
  - i18n;
  - achievements.
- **Editor:** tilemap and sprite slicer, timeline, playtest record and replay, capture/GIF, Git panel, perf lint.
- **Content:**
  - material packs: PBR, toon, sci-fi, prototype;
  - VFX, UI kits, CC0 SFX;
  - project templates: shmup, platformer, top-down, third-person.
