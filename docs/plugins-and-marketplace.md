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
| Content | assets, prefabs, materials, UI, audio, Gobo libs | read-only root `pkg://<id>/...` | none |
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
  - Collider gizmos and tools come as the plugin's own editor extension, through the K2 API (three small generic additions made for it: `editor::overlay`, `editor::play_call`, `editor::file_exists`, and `[rust] category` in `package.toml` for the Add Component menu).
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
5. **K5:** first-party plugins as proofs of the API: Array/formation tool, Dungeon generator, Tilemap, a material pack.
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
same bytes). Installed assets mount as **read-only asset roots at `pkg://<id>/…`** (and
`pkg://<id>/scripts/…`); they show in Assets as `pkg://<id>` top-level folders with a cube badge,
the I6 reference pickers list them, a material or scene may reference them, and **Make local copy**
(Assets context menu) copies files into the project (references between the copied files follow) as
one undoable step. A linked package is read in place and **hot-reloads** (the watcher sees its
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
- `pkg://` is a Bevy asset source: a **game must register it** before `DefaultPlugins`
  (`prism_pkg_source::register_project(&mut app, project_dir)`; the Studio's Edit World does). A
  shipped game has no `~/.prism`: the export has to copy the packages (a follow-up).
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
- **Proof.** `prism.array-tool` (parity with the I9 tool, the built-in stays as the fallback),
  `prism.dungeon-gen` (BSP rooms and corridors from the prefabs of `prism.prototype-materials`
  1.1.0). Checks: `PRISM_STUDIO_CHECK_ONLY=k2` (56) and `tests/extensions.rs`.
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
- **Known limit.** A shader inside a package (`pkg://id/x.wesl`) cannot be a material's user
  module (Prism codegen rejects the path); `prism check` warns `packages/shader`.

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
