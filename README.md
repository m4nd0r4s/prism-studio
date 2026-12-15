# Prism Studio

An editor and an opinionated workflow for [Bevy](https://bevyengine.org), built on [Prism](../prism) (materials, compute, VFX and the shader graph) and scripted in [Gobo](../gobo).

Code, data and graph are three views of the same thing; the project on disk is the truth; everything hot-reloads, diffs cleanly and is testable; and the editor stays alive when the game does not compile.

> Status: **Studio 0.4** (local tag `studio-v0.4`, 2026-12-15): the editor is built; the remaining roadmap is in beads.

## What it does

- **Projects and assets**: a project on disk (`Prism.toml`, `assets/`, a catalog with stable GUIDs), an asset browser with kinds, thumbnails, Used by, rename and move that rewrite every reference, undo and a recovery view.
- **Scenes, prefabs, variants**: a Hierarchy and Details from Bevy's own registry, prefabs as their own asset type (`.prefab.ron`, Prefab mode, Make prefab from selection), variants, instances with per-field overrides, Apply.
- **Viewport**: a Bevy viewport with gizmos, picking and shading modes; Play with a live link to the game (profiler, world, console, hot reload).
- **Data, UI and input**: data assets with validation, a visual UI editor, input maps, a shader/material graph and VFX hosted from Prism.
- **Gobo scripting**: a code editor with completion, hover, diagnostics, a debugger and a test runner.
- **Packages**: a local Marketplace, editor extensions and runtime packages (tween extras, Rapier physics, material packs, a dungeon generator).
- **Templates, export, CLI**: templates and samples, Build and Export to a standalone folder, and `prism check` / `prism export` on the command line.

See [CHANGELOG.md](CHANGELOG.md) for what changed since 0.3.


- **Proposal:** [docs/studio-proposal.md](docs/studio-proposal.md): project, asset, instance, scene, prefab and variant, behaviours, the play model, the feature brainstorm, architecture and roadmap.
- **Mockups:** [docs/mockups/](docs/mockups/) (HTML with PNG screenshots).
- **Language:** [Gobo](../gobo/docs/language-proposal.md).
- **Roadmap:** in beads (`bd ready`, `bd list --type epic`).

During development the Studio depends on `../prism` and `../gobo` by path.

License: MIT OR Apache-2.0.
