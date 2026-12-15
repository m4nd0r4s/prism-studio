# Changelog

Prism Studio, newest first. The milestones are local tags (`studio-v0.4`), nothing is published. 0.3 was
the *Script* milestone (S11 to S13: the code editor, the debugger and the test runner).

## Unreleased

### The default layout, the Assets toolbar and short windows (UX1b)

* **New default layout**: Hierarchy left, Scene/Game centre, Properties right, and **Assets across
  the whole bottom** as the open tab of the bottom dock (Console, Build output, Problems... are the
  tabs behind it). New projects, *Reset layout* and the Default preset give it; a project with a
  saved layout keeps it (no migration). The old default is the preset **Assets left** (the preset
  *Assets bottom* is gone: it is the default now).
* **Assets toolbar, one row**: `New ▾` (every New action, with the folder it writes to; Data asset
  opens the searchable type list), the path with undo/redo, search (the placeholder shortens to
  `Search` when the field is narrow), `Type ▾` (a menu with a check per type and the count; stays
  open to pick several, the button says which), Grid/List and the thumbnail slider (the number
  `92.000` is not drawn). At a side the bar folds to two rows: `New`, search, a filter icon and a
  `...` that holds Grid, List and the three thumbnail sizes.
* **Short windows**: the side docks shrink (Hierarchy to 200 px, Properties to 280), then fold away,
  before the centre goes under 480 px, and come back when there is room. This changes only what is
  drawn: `layout.ron` keeps the sizes and the open state. A top-bar toggle on a folded dock brings
  it back (the other side folds); its tooltip says why it was folded. The top bar's last controls
  are cut first, not the toggles.
* **Tab overflow** (`B7`): in every dock and in the document tabs, tabs that do not fit go into a
  `...` menu; the active tab is always shown; the document tabs are one row (they used to wrap).
  Panels clip their content.
* `B12`: the tour text `Help > Take the tour` (the font has no `▸`). The viewport's right-side menus
  (Show, View, Persp) end at their button's right edge. The snap magnet's poles are red and white.
* Fixed: a prefab card drawn while the browser was updating panicked (`resource Studio does not
  exist`); it showed in Volley as soon as a Type filter listed prefabs.
* New scenario `PRISM_STUDIO_CHECK_ONLY=layout2` (520 checks; 1728, 1100, 864 and 520 px).

### The viewport's controls (UX1a)

* **One bar, one row.** Top left: Select, Move, Rotate and Scale as icons (name and key in the
  tooltip), the tool of a package while it is relevant, World/Local, the snap magnet with a small
  menu for the three steps. Top right: **Lit** (shading) and **Show**. Under 600 px the right group
  is one **View** menu.
* **Axis gizmo** (top right, under the bar): a click on an axis looks from that side; under it
  Persp/Ortho (with the field of view and the fly speed) and Frame.
* **Show** replaces Overlays: Grid, Icons, Cameras, Lights, Stats; one section per package with its
  layers (Rapier: Colliders and Sensors; the tile map's tiles); Only selected; Hide all (`G`);
  Developer > Pixel inspector. Kept per project in `.prism/show.ron`. A hidden layer is not drawn at
  all (its `draw` is not called).
* **Extension API**: `editor::layer(id, title, draw, default_on)` replaces `editor::overlay`;
  `layer_visible`, `set_layer_visible`, `only_selected`, `tool_glyph`.
* **Pack tools**: the floating Array/Dungeon/Tile map buttons are gone. Array and Dungeon are in the
  Tools menu and the palette; the tile map's brush is in the bar while its panel is open. One tool
  at a time, `Esc` leaves it, and its preview goes with its panel, another tool or its own switch.
  The Dungeon panel's switches show their state (`B11`: the panel passed `value:`, the renderer read
  `on:`; it reads both now).
* **Hints**: the navigation hint shows while the camera buttons are held and for the first three
  uses; the "Edit World" chip is gone (the count of entities is a Stats switch).
* **Pixel card** (`B10`): Prism opened it on any click on no widget. The Studio keeps it shut unless
  Show > Developer > Pixel inspector is on (off at every start).
* New scenario `PRISM_STUDIO_CHECK_ONLY=vpbar` (101 checks).

## 0.4 (studio-v0.4, 2026-12-15)

### Prefabs are their own asset type (F2)

* **`.prefab.ron`** with exactly one root entity, distinct from `.scene.ron`. Own icon, own *Prefabs*
  section in Assets, `· Used by N` on every row. `prism check` reports a prefab with the wrong role
  (`prefab/role`) or the wrong number of roots (`prefab/roots`).
* **Prefab mode**: opening a prefab shows it alone in a neutral environment (an editor-only sun, a plain
  backdrop, a pill at the top of the viewport).
* **Drag and drop**: a prefab dropped on the Scene view or the Hierarchy is an instance; a scene dropped
  there opens.
* **New Prefab**, and **Make prefab from selection** (`nq1.90`) in the Hierarchy and the entity menu.
* **New from the browser** for every kind (`nq1.57`): Prefab, VFX, UI document, Style sheet, besides the
  ones that were there.
* Gobo: `scene::instantiate`, `asset::prefab` and `asset::preload` read `.prefab.ron`.
* Volley, Halflight, the templates and the first-party packages were converted by renaming the files
  (`prism.prototype-materials` 1.3.0, `prism.dungeon-gen` 1.3.0). There is no migration tool and no
  support for the old `.scene.ron` prefabs.

### Bugs and checks

* `nq1.159`: a component with a field its type does not have is a `scene/unknown-field` warning in
  `prism check`, with the nearest field names (it reads `.prism/schema/game.json`).
* `0mv`: the Rapier collider overlay draws the colliders an instance gets from its prefab, and works inside
  a prefab. Scripts can read a scene or prefab file no document has open.
* `gks`: the Gobo language server no longer reports a type or function defined twice when a package's
  `host.goboi` repeats what the game's generated `host.goboi` already declares (a Gobo change).
* A saved `.gobo` file in a scripts folder the Studio mounts as an asset root was classed as an asset, so
  Play never confirmed its hot reload ("saved but the game has not reloaded it"). It is a script now.
* The Studio's Play test of a real game (`tests/game.rs`, `PRISM_STUDIO_GAME`) waits for the profiler and
  the world, not for a Volley log line, and passes on Volley and Halflight (`nq1.24.15.11`).
* The Welcome screen did not scroll: its region grew to the height of its content, so in a window shorter
  than the page the part under the fold could not be reached. The region is the window's height now and the
  page scrolls (wheel, trackpad, scrollbar). The `welcome` check scrolls a 420 px window to its last link;
  the `export` check does the same on the Export panel, which already scrolled. (New Project is the
  operating system's dialog.)
* The viewport's fly (right button + WASD/QE) and tool keys (W/E/R, F) stopped working after a text field
  had the focus (the Hierarchy search, say): a press in the viewport now takes the focus from the field,
  which keeps what was typed. `PRISM_STUDIO_CHECK_ONLY=viewport` runs the scene model and viewport checks
  alone and covers it.
* The scripted check has a `prefabs` scenario, and the full run starts each scenario from the same project
  (`57d`); `i4` follows Volley's current `ship.gobo`.

### Release housekeeping

* README feature list, this changelog, the docs (`studio.md`, `templates.md`, `extensions.md`, `halflight.md`).

## Since 0.3, by session

* **S10 History and recovery**: project-wide undo and history, a recovery view, the audit that says what
  each command's undo does.
* **I4 Code editor**: syntax colours, completion and diagnostics for Gobo, RON and WESL, 5 ms per key.
* **I5 Previews and input contexts**: thumbnails and previews for more kinds; input contexts.
* **I6 Reference fields**: typed asset reference fields in Details (`refs.rs`), drag from Assets, Used by.
* **I7**: layout, an input tree, *Used by*, the graph editor.
* **U2 UI editor**: a visual editor for `.ui.ron` with its own render target, presets, zoom and pan.
* **U3 Input editor**: input maps and a new-map flow.
* **G2 and G4 (Gobo)**: scene, asset, audio, camera and save APIs; states (multi, data, substates,
  computed) used by Volley.
* **K1 Packages and the local Marketplace**: `pkg://` roots, a registry in `~/.prism`, `prism pkg`.
* **K2 Editor extensions**: an extension host scripted in Gobo (panels, tools, generators, commands).
* **K3 Runtime packages**: a package can carry a Rust crate and Gobo modules (`prism.tween-extras`).
* **K4 `prism.physics-rapier`**: Rapier components, a `rapier::` Gobo API, collision events and layers,
  and the collider overlay.
* **K5 First-party packages**: the array tool became a package, the dungeon generator 1.1, a material pack
  and a tile map.
* **S17 Templates, samples, Welcome and the tour**: four templates, samples, a first-run tour.
* **S14 Build and Export**: `prism export`, the Export panel, three projects exported standalone.
* **F1 Triage**: about 240 open beads in the Studio and 110 in Gobo were closed, merged or re-prioritised.
