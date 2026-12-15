# Packs roadmap v2 (2026-12-15)

Packs should be **small and focused**: one pack does one job well. Two things hold them together:

- **Categories** organise the Marketplace. There is one category per pack.
- **Bundles** are template packs. They contain no code of their own, only dependencies plus optional starter content and settings. For example, `bundle.2d` installs sprites, light2d, tilemap2d, physics2d and camera2d.

The v1 brainstorm with detailed feature lists is kept in the scratchpad. Its feature lists still apply; they are now split across the packs below.

## Rules

- **One job per pack.** If the description needs "and", consider splitting it.
- **Explicit dependencies.** Shared building blocks are their own packs, such as `graph-runtime` and `noise`, and other packs depend on them with semver ranges.
- **Nothing hidden.** Components show in Properties, and Gobo APIs show in completion and hover.
- **Tuning in assets.** Values live in `.ron` files or graphs.
- **Shared graph editor** for anything with a flow.
- **No migrations.** When a format changes, convert our own projects.
- **Every pack ships the same set:** README, CHANGELOG, thumbnail, scripted check, one real use, and its **category and tags** in `package.toml`.

## Platform work needed first (Studio)

1. `category` and `tags` in `package.toml`, with Marketplace filters, a search and a category sidebar.
2. **Bundle packs**: `kind = "bundle"`, listing dependencies, optional starter content and a project-settings patch. Installing one installs everything; uninstalling offers to remove the parts.
3. Dependency resolver with version ranges, plus a lock file.
4. Batched host calls (1fs), declarative menus and settings pages (.166), viewport handles (.165), extension thumbnails (.164), and one namespaced Gobo interface per pack (gks).
5. Custom asset kinds from packs (extension, icon, panel, "New X").
6. Graph framework: a pack registers a node set and a compiler.
7. Play-time overlays from the running game over SLP.

---

## All packs

Each pack lists its scope and its dependencies.

### Foundation (shared building blocks)

| Pack | Scope | Depends on |
|---|---|---|
| `foundation.graph-runtime` | Runs logic graphs (FSM, BT, dialogue) at runtime, plus a debug feed into the Studio | — |
| `foundation.noise` | Value, gradient, fbm, voronoi and blue noise, on the CPU and as WESL | — |
| `foundation.random` | Seeded RNG streams, weighted tables, shuffle bags | — |
| `foundation.splines` | Spline component, editing handles, sampling and arc length | — |
| `foundation.pooling` | Entity pools for prefabs (bullets, VFX) | — |
| `foundation.events` | Typed game event bus between Gobo and Rust, with an event log panel | — |

### Camera & Control

| Pack | Scope | Depends on |
|---|---|---|
| `control.input-extras` | Gamepad glyph sets, last-device detection, rumble, rebinding API | — |
| `control.character-topdown` | Top-down and twin-stick controller | physics-rapier |
| `control.character-thirdperson` | Camera-relative third-person controller with jump and coyote time | physics-rapier |
| `control.character-firstperson` | Mouse look, crouch, head bob | physics-rapier |
| `control.character-platformer` | Jump buffer, variable jump, air control, ledge grab | physics-rapier |
| `control.vehicle` | Simple arcade car and hover vehicle | physics-rapier |
| `camera.rigs` | Follow, orbit, fixed, iso and first-person rigs, with damping and look-ahead | — |
| `camera.zones` | Trigger volumes that switch rig or framing with a blend; `cam::frame(bounds)` | camera.rigs |
| `camera.rails` | A camera on a spline | camera.rigs, foundation.splines |
| `camera.shake` | Trauma-based shake and impulses | — |
| `camera.split-screen` | Several viewports and cameras | — |

### UI

| Pack | Scope | Depends on |
|---|---|---|
| `ui.theme` | `.theme.ron` with colours, fonts, spacing and radii; restyles all UI | — |
| `ui.menus` | Main menu, pause, confirm, loading and credits screens | ui.theme |
| `ui.settings` | Settings screens that apply: video, audio, accessibility; persisted | ui.theme |
| `ui.rebinding` | Controls screen with conflict detection | ui.settings, control.input-extras |
| `ui.hud` | Bars, counters, timer, objective, crosshair, icon with count | ui.theme |
| `ui.toasts` | Notification queue | ui.theme |
| `ui.prompts` | Interaction and button prompts using the glyph set | control.input-extras |
| `ui.navigation` | Gamepad and keyboard focus navigation, focus ring | — |
| `ui.accessibility` | Text scale, colour-blind themes, reduce motion, subtitles | ui.theme |
| `ui.radial-menu` | Radial / weapon wheel | ui.theme |
| `ui.minimap` | Minimap and world markers | — |
| `ui.tooltips` | Tooltip system | ui.theme |

### Rendering: post effects

| Pack | Scope | Depends on |
|---|---|---|
| `post.core` | Post graph node library, the `.post.ron` stack, post volumes, live preview | foundation.noise |
| `post.painterly` | Watercolour and painterly look (from Halflight) | post.core |
| `post.toon` | Cel bands and outline from depth and normals | post.core |
| `post.retro` | Pixelate, dithering, palette limit, CRT | post.core |
| `post.grading` | LUT grading with `.cube` import, curves, vignette, grain | post.core |
| `post.atmosphere` | Height and distance fog, screen-space god rays | post.core |
| `post.camera` | Depth of field, camera motion blur, sharpen | post.core |

### Materials

| Pack | Scope | Depends on |
|---|---|---|
| `mat.toon` | Toon ramp, rim and specular bands | — |
| `mat.triplanar` | World-space triplanar for blockouts and terrain | — |
| `mat.water` | Depth colour, foam, refraction, waves | foundation.noise |
| `mat.foliage` | Wind sway and global wind zones | foundation.noise |
| `mat.fx` | Dissolve, hologram, force field, emissive pulse | foundation.noise |
| `mat.glass` | Glass and ice | — |
| `mat.prototype` | Prototype grid and blockout colours | — |
| `mat.library-pbr` | About 40 ready PBR materials (stone, wood, metal…) | — |
| `mat.texture-import` | Texture sets (ORM/PBR) to materials automatically | — |

### VFX

| Pack | Scope | Depends on |
|---|---|---|
| `vfx.particles` | GPU particle system asset (emitters, curves, forces, collision, sub-emitters), editor preview | foundation.noise |
| `vfx.trails` | Trails and ribbons | — |
| `vfx.decals` | Projected decals with fade | — |
| `vfx.presets-combat` | Muzzle flash, impact, explosion, sparks, shockwave, blood | vfx.particles |
| `vfx.presets-magic` | Magic burst, heal, portal, pickup sparkle, electricity | vfx.particles |
| `vfx.presets-nature` | Fire, smoke, dust, leaves, fireflies, embers, splash | vfx.particles |
| `vfx.weather` | Rain, snow and wind, with a weather controller | vfx.particles, mat.foliage |

### Audio

| Pack | Scope | Depends on |
|---|---|---|
| `audio.mixer` | Buses, snapshots, ducking, mixer panel with meters | — |
| `audio.sfx` | SFX event asset: random clips, variance, cooldown, max voices | audio.mixer |
| `audio.music` | Layered and adaptive music, bar and beat transitions, stingers | audio.mixer |
| `audio.ambience` | Ambience zones with loops and random one-shots | audio.mixer |
| `audio.spatial` | 3D emitters, attenuation, occlusion | audio.mixer |
| `audio.procedural` | Synth beeps, sfxr-style generator | — |

### Gameplay

| Pack | Scope | Depends on |
|---|---|---|
| `game.health` | Health, damage types, i-frames, death and respawn, knockback, hit-stop | — |
| `game.stats` | Stats with additive and multiplicative modifiers over time | — |
| `game.abilities` | Abilities with cooldown, cost, charges, cast time | game.stats |
| `game.items` | Item definitions as data assets | — |
| `game.inventory` | Slots, stacks, weight, pickups | game.items |
| `game.loot` | Weighted loot tables | game.items, foundation.random |
| `game.crafting` | Recipes | game.inventory |
| `game.equipment` | Equipment slots with visual attachment | game.inventory |
| `game.interaction` | Interactables: range, focus, hold to interact | — |
| `game.projectiles` | Pooled projectiles (from Volley) | foundation.pooling |
| `game.spawners` | Spawn points and wave assets (generalises Volley's director) | foundation.pooling |
| `game.level-logic` | Triggers, counters, timers, toggles, logic gates; level design without code | — |
| `game.checkpoints` | Checkpoints and respawn | save.core |
| `game.factions` | Teams and relationships | — |

### AI

| Pack | Scope | Depends on |
|---|---|---|
| `ai.navmesh` | Navmesh baked in the editor, areas, off-mesh links, runtime tiles | physics-rapier |
| `ai.pathfinding` | A* and smoothing on the navmesh | ai.navmesh |
| `ai.grid-pathfinding` | A* on grids and tilemaps (2D or 3D) | — |
| `ai.steering` | Seek, arrive, flee, wander, avoidance, formations | — |
| `ai.fsm` | State machine graph | foundation.graph-runtime |
| `ai.behaviour-tree` | Behaviour tree graph, blackboard, built-in tasks | foundation.graph-runtime |
| `ai.perception` | Sight cone, hearing, memory | physics-rapier |
| `ai.utility` | Utility AI | — |
| `ai.flowfield` | Crowds driven by flow fields | — |

### Narrative & Localisation

| Pack | Scope | Depends on |
|---|---|---|
| `story.dialogue` | Dialogue graph with runner, typewriter, choices, history | foundation.graph-runtime, ui.theme |
| `story.flags` | Global flags and variables saved with the game | save.core |
| `story.quests` | Quests and objectives, journal, HUD tracker | story.flags |
| `story.barks` | Ambient chatter | story.dialogue |
| `l10n.core` | String tables, plurals, keyed text, locale fonts, runtime switch | — |
| `l10n.tools` | CSV and XLIFF import and export, missing-key report, pseudo-locale | l10n.core |

### World & procedural generation (3D)

| Pack | Scope | Depends on |
|---|---|---|
| `world.terrain` | Heightmap terrain, sculpt brushes, splat painting, collider | — |
| `world.terrain-generation` | Procedural heightmaps (noise, erosion, biomes) | world.terrain, foundation.noise |
| `world.scatter` | Scatter and foliage painting with GPU instancing | — |
| `world.spline-tools` | Mesh along spline, spawn along spline (roads, fences, rivers) | foundation.splines |
| `world.placement` | Snap, surface placement, drop to ground, align and distribute | — |
| `world.modular-kit` | Kit palette panel for modular asset kits | — |
| `world.tilemap3d` | 3D tile grid, auto-tiling, mesh tiles (the current tilemap) | — |
| `proc.dungeon` | Dungeon generator (the current dungeon-gen) | foundation.random |
| `proc.wfc` | Wave Function Collapse in 2D and 3D, with rules learned from samples | foundation.random |
| `proc.lsystem` | L-systems for trees and plants | — |
| `proc.city` | Rule-based buildings and blocks | foundation.random |

### Animation & Cinematics

| Pack | Scope | Depends on |
|---|---|---|
| `anim.state-machine` | Animation graph, blend spaces, layers, masks, root motion | foundation.graph-runtime |
| `anim.tween` | Tweens on any reflected field (replaces tween-extras) | — |
| `anim.ik` | Look-at, two-bone IK, feet on ground | — |
| `anim.spring-bones` | Spring bones for tails, hair and cloth flaps | — |
| `anim.events` | Events on clips (footsteps into SFX and VFX) | — |
| `cine.timeline` | Timeline with tracks, editor panel, actor bindings | — |
| `cine.capture` | Render to a PNG sequence or MP4 | — |

### 2D

| Pack | Scope | Depends on |
|---|---|---|
| `2d.sprites` | Sprites, atlases and slicing (import Aseprite/TexturePacker), 9-slice, flipbook animation, sorting layers, flip, outline and flash shaders, pixel-snap | — |
| `2d.camera` | 2D camera, pixel-perfect mode, follow, bounds, parallax layers | — |
| `2d.lights` | 2D lights, normal-mapped sprites, shadows | 2d.sprites |
| `2d.tilemap` | 2D tilemap, auto-tiling, layers, collision shapes from tiles | 2d.sprites |
| `2d.physics` | 2D physics (rapier2d), the 2D variant of physics-rapier | — |
| `2d.worlds` | Rooms and levels in a big world (LDtk-style), world map, transitions | 2d.tilemap |
| `2d.skeletal` | Bones and mesh deformation for 2D | 2d.sprites |
| `2d.particles` | 2D particle presets | vfx.particles |
| `2d.character-platformer` | 2D platformer controller | 2d.physics |
| `2d.character-topdown` | 2D top-down controller | 2d.physics |

### Physics

| Pack | Scope | Depends on |
|---|---|---|
| `physics-rapier` | Exists today (K4) | — |
| `physics.ragdoll` | Ragdolls built from skeletons | physics-rapier |
| `physics.destruction` | Fracture prefabs | physics-rapier |
| `physics-avian` | **Later**, as decided | — |

### Save & Services

| Pack | Scope | Depends on |
|---|---|---|
| `save.core` | Save slots, autosave, metadata, versioning, `Saveable` | — |
| `save.profiles` | Profiles and settings persistence | save.core |
| `services.achievements` | Local achievements and stats, with a backend trait | — |
| `services.steam` | Steamworks backend | services.achievements |
| `services.photo-mode` | Free camera with UI hidden | — |
| `services.crash-report` | Local crash log bundle | — |

### Dev Tools

| Pack | Scope | Depends on |
|---|---|---|
| `dev.console` | In-game console with Gobo and `@command` | — |
| `dev.cheats` | God mode, noclip, timescale, teleport, spawn | dev.console |
| `dev.perf-overlay` | FPS, frame graph, entity count, script fuel, GPU timings | — |
| `dev.debug-draw` | `debug::line/sphere/text` from Gobo, also in builds | — |
| `dev.replay` | Deterministic replay from inputs and seed | foundation.random |
| `dev.bug-report` | Screenshot, log and save bundled into a report | — |

### Editor tools (extensions only, nothing ships in the game)

| Pack | Scope |
|---|---|
| `tool.array` | Exists (array tool) |
| `tool.align` | Align, distribute, mirror |
| `tool.batch-rename` | Batch rename and replace across entities and assets |
| `tool.measure` | Ruler and grid measuring |
| `tool.blender-link` | Live link with Blender over the MCP socket: send selection, re-import on save |

---

## Bundles (template packs)

| Bundle | Installs |
|---|---|
| `bundle.2d` | 2d.sprites, 2d.camera, 2d.lights, 2d.tilemap, 2d.physics |
| `bundle.2d-platformer` | bundle.2d, 2d.character-platformer, 2d.worlds, camera.shake, game.health, game.checkpoints |
| `bundle.topdown-shooter` | control.character-topdown, camera.rigs, camera.shake, game.health, game.projectiles, game.spawners, vfx.presets-combat, audio.sfx |
| `bundle.third-person-action` | control.character-thirdperson, camera.rigs, camera.zones, anim.state-machine, anim.ik, game.health, game.abilities, ai.behaviour-tree, ai.navmesh, ai.pathfinding |
| `bundle.fps` | control.character-firstperson, camera.shake, game.health, game.projectiles, ui.hud, vfx.decals |
| `bundle.puzzle-iso` | camera.rigs, camera.zones, game.interaction, game.level-logic, game.checkpoints, post.painterly (Halflight-style) |
| `bundle.rpg` | game.stats, game.inventory, game.items, game.loot, game.equipment, story.dialogue, story.quests, save.core |
| `bundle.roguelike` | proc.dungeon or proc.wfc, foundation.random, game.loot, game.health, ai.grid-pathfinding |
| `bundle.open-world` | world.terrain, world.terrain-generation, world.scatter, mat.foliage, vfx.weather, post.atmosphere |
| `bundle.game-shell` | ui.menus, ui.settings, ui.rebinding, ui.navigation, ui.accessibility, save.core, save.profiles, audio.mixer (every game needs this) |
| `bundle.dev` | dev.console, dev.cheats, dev.perf-overlay, dev.debug-draw, dev.bug-report |
| `bundle.retro` | post.retro, audio.procedural, 2d.sprites, 2d.camera |

The **New Project templates** (S17) should become bundles plus a small starter scene.

---

## Order

| Wave | Content |
|---|---|
| 0 | Platform work: categories, bundles, resolver, graph framework, overlays |
| A | foundation.*, `bundle.game-shell` (all the ui.* packs inside it), `bundle.dev`, camera.*, control.input-extras, control.character-topdown and control.character-thirdperson |
| B | post.*, mat.*, vfx.particles with its presets and trails/decals |
| C | audio.*, game.*, save.* |
| D | 2d.* and `bundle.2d` / `bundle.2d-platformer` |
| E | ai.*, anim.* |
| F | world.*, proc.* (dungeon, wfc, terrain-generation, lsystem) |
| G | story.*, l10n.*, cine.*, services.* |
| Later | physics-avian, physics.destruction, proc.city, ai.flowfield, net |

That makes about 135 packs and 12 bundles. A session can deliver 3 to 6 small packs from the same category.
