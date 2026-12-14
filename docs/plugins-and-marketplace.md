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

## Interfaces and swappable backends (physics first)
Some capabilities are interfaces with several interchangeable backends. A package declares `provides = ["physics"]`. A project picks exactly one provider per interface, in Project Settings. The game code and the scenes only talk to the interface.

- **Interface package `prism.physics`.** It contains no physics engine. It defines:
  - **Common, reflected components:** `RigidBody` (dynamic, kinematic, static), `Collider` (shape, sensor), `PhysicsMaterial`, `Velocity`, `CollisionLayers`, `Joint*`, `CharacterController`. The Studio's Properties, Add Component → Physics and the collider gizmos use these, so scenes are backend-agnostic.
  - **The Gobo module contract `physics::`:**
    - raycast and shapecast;
    - overlap queries;
    - apply force and impulse;
    - set and get velocity;
    - collision started and ended events, and trigger events;
    - character controller `move_and_slide`;
    - gravity and time-step settings;
    - debug draw.
  - **A conformance test suite** that every backend must pass.
- **Backends:**
  - `prism.physics-rapier` first (bevy_rapier3d);
  - `prism.physics-avian` second.

  Each backend maps the common components to its own engine and implements the `physics::` host functions.
- **Switching** the backend in Project Settings rebuilds the game with the other crate. Scenes and scripts stay unchanged. Backend-specific extras sit under `physics::rapier::*` or `physics::avian::*`, and are flagged when used.
- **Open questions** to settle in the design session:
  - 2D vs 3D (separate interfaces, or one with a dimension flag);
  - determinism and fixed timestep;
  - how events reach Gobo (messages vs `@on(collision)` hooks);
  - collider authoring from meshes;
  - version skew between backends.

## Phases
1. **K1:** package format, local registry, content packs, Marketplace panel, lockfile.
2. **K2:** Gobo editor extensions: commands, panels, tools, asset kinds, permissions.
3. **K3:** runtime packages (Rust plus Gobo), the `prism_packages` crate, and interfaces with providers.
4. **K4:** the physics interface plus the Rapier backend, with a conformance suite and Volley collisions moved onto it. Avian comes after.
5. **K5:** first-party plugins as proofs of the API: Array/formation tool, Dungeon generator, Tilemap, a material pack.
6. **Later:**
   - out-of-process native extensions;
   - a remote marketplace with signing, publishers and ratings.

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
