# Prism Studio

An editor and an opinionated workflow for [Bevy](https://bevyengine.org), built on [Prism](../prism) (materials, compute, VFX and the shader graph) and scripted in [Gobo](../gobo).

Code, data and graph are three views of the same thing; the project on disk is the truth; everything hot-reloads, diffs cleanly and is testable; and the editor stays alive when the game does not compile.

> Status: **design** (2026-12-06). No code yet.

- **Proposal:** [docs/studio-proposal.md](docs/studio-proposal.md): project, asset, instance, scene, prefab and variant, behaviours, the play model, the feature brainstorm, architecture and roadmap.
- **Mockups:** [docs/mockups/](docs/mockups/) (HTML with PNG screenshots).
- **Language:** [Gobo](../gobo/docs/language-proposal.md).
- **Roadmap:** in beads (`bd ready`, `bd list --type epic`).

During development the Studio depends on `../prism` and `../gobo` by path.

License: MIT OR Apache-2.0.
