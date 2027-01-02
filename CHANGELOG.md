# Changelog

Prism Studio, newest first. 0.1.0-beta.1 is the first version that is published. The milestones
before it (0.3 *Script*, 0.4) were local tags (`studio-v0.4`): their numbers are not versions of the app.

## Not released yet

### Games for a phone

* **The Export panel makes phone games**: a platform (computer, Android, web), how the phone is held, what is missing
  on this computer to build for it, and *Install on phone* when it is done. `Prism.toml` keeps it (`[export] platform`).
* **A third smaller**: the library of an Android export is built for size, and the code that runs every frame for speed
  (`[export.android] small = false` takes the game's own profile).
* **Template *Phone game***: a whole small game for one finger, held upright, in two languages, and a guide
  from there to the store: [docs/phone-game.md](docs/phone-game.md).
* **The save of a game on a phone and on the web is kept**: it was only in memory there, and gone with the app. On the web it is in the
  browser's `localStorage`. Export the game again to get it.
* **`prism check` reads the style sheets**: a prop or a value that does nothing is a warning with its line, before the game runs.
* **Buttons of the interface answer a finger**: Gobo did not take the press of a finger that had left the screen for a click.
* **Accents**: the font of a game that names none has only the letters of English. New projects come with Fira Sans, and the token `font` of
  the style sheet is now the font of every text, also of what packages write.
* `prism check` and the export know the actions of an input map and the widgets of a UI document before the game ran with them;
  they called scripts that use a new one wrong.
* A package can bring `<provider>`s to the Android app (`[android] providers`).

### New packages

* **`prism.phone`**: vibration, notifications (also with the game closed), share a text or a picture, the store's stars, links,
  keep the screen on.
* **`prism.languages`**: the texts of a game in several languages, with plurals; the interface changes while it is on the screen.
* **`prism.store`**: things to buy, through Google Play: kept or used up, nothing paid for is lost, a stand-in shop on the computer.
* **`prism.gestures`**: swipe, tap, double tap, hold, drag, pinch, twist and tilt.
* **`prism.options`**: a settings page from a few lines; volumes and full screen apply by themselves.
* **`prism.daily`**: a reward for each day, timers and lives that go on while the game is closed.
* **`prism.achievements`**: a list in one file, counted, remembered and announced with a card.
* **`prism.toasts`**: short messages over the game.
* **`prism.levels`**: numbered levels with stars, gates and the page to choose one.
* **`prism.chance`**: loot tables with a promise, bags, and seeds for a daily challenge or a code to share.
* **`prism.board`**: the rules of puzzles on a grid: three in a row, groups that pop, numbers that join, blocks that must fit.
* **`prism.wallet`**: coins, prices, upgrades, and what the player has on.
* `prism.screen` 0.2: `set_auto(60.0)` draws fewer pixels on a slow phone; the interface no longer keeps the size of a
  smaller picture after the whole one is back. `prism.touch` 0.1.1: `keep_clear(node)` keeps a menu away
  from the camera hole. `prism.ads` 0.1.1: `pretend_europe()` shows the consent form in the emulator.

## 0.1.0-beta.1

### Games for a phone

* **Android**: `prism export --platform android` makes an APK (and the store's AAB with your key),
  `--install` starts it on the connected phone or emulator. [docs/export.md](docs/export.md).
* **`prism.touch`**: sticks and buttons on the screen that drive the game's input actions, and the part of the
  screen a camera hole takes. The scripts do not change.
* **`prism.ads`**: rewarded, full-screen and banner ads (Google AdMob), with the consent form, test ads until you
  put your own ids in, and a stand-in on the computer.
* A package can bring Java classes, libraries and permissions to the Android app (`[android]` in its `package.toml`).
* A game writes its save when the player leaves the app.
* **`prism check` and the export compile the Gobo scripts**: a game with an error in one was exported, and stood still.

### An app to download

* **`Prism Studio.app`** (`scripts/bundle.sh`, `release.yml`): the Studio, the `prism` command, the packages of
  the Marketplace and the guides. It works away from this repository: it finds Cargo when opened from the
  Finder and fills the Marketplace on the first start. [docs/install.md](docs/install.md).
* **New projects build on any computer**: `Cargo.toml` names Prism, Gobo and the Studio at fixed commits.
* **Packages that build on another package compile from the Marketplace** (`prism.sound`, `prism.cutscene`,
  `prism.forge`, `prism.smithing`, `prism.inventory`, `prism.ecology`, `prism.notebook`): they named the other
  crate by its place in this repository, which is not there in `~/.prism`.
* **The sun of the 3D templates shines**: the scenes named a field Bevy 0.20 does not have, so the light was
  left out, without a word. A game now writes an error for each component of a scene it cannot make.
* **Typing in a long session stays fast**: a hidden Marketplace was built again on every key.

### The Game tab's preview, the Problems panel and the stale Play checks (UX1c)

* **The Game tab, when no game runs, shows the open scene through its own camera** (projection,
  FOV, HDR, bloom and tone mapping as the Edit World draws them), with a small **Preview** label so
  it is never taken for the running game. It follows edits to the scene and to the camera live and
  has the running game's resolution menu and aspect handling. With several cameras the main one
  (the lowest `order`) draws and a camera menu picks another or goes back to *Always the main
  camera*. With no camera the tab says so and **Add camera** adds one (one Undo takes it away); with
  no scene open it offers the project's main scene. No grid, gizmo or icon is in it, and it costs
  nothing while the Game tab is not on screen (the scene cameras are off and no frame is drawn).
  Play takes the tab over and Stop gives the preview back. `game_preview.rs`; scenario
  `gamepreview` (86 checks, with a pixel read-back and a real Play/Stop).
* **Problems (`B3`) is one real panel** in the bottom dock (`Ctrl+Shift+E`, *Window > Problems*,
  the status bar). It lists the errors and warnings of the **build** (Cargo, `file:line`), the Gobo
  **scripts**, the open **scene** (a broken reference, a bad parent, a component that did not
  spawn), the **data assets** and **extensions**, the **shaders** (the editor's compile, and
  Prism's pipeline errors), **graphs**, jobs, GPU errors and assets that did not load. Each row has a
  severity icon, the message, its source and `file:line`; rows are grouped by file (a chip turns it
  into a flat list). A click opens the file at the line (the script at the column) or selects the
  entity, and opens the row's card: the whole diagnostic, *Open*, *External editor*, the graph's
  fix, *Select node* / *Open graph*, *Restore* for a quarantined material, *Copy*. Filters: severity
  chips (with counts), a source menu, a text field. A problem that is fixed leaves the list by
  itself; an empty list says so. The tab and the status bar show the count (red with an error,
  amber with only warnings); the status counter opens the panel. `problems_ui.rs`; scenario
  `problems` (88 checks, real pointer).
* **The old Errors tab and the Problems stub are gone.** Prism's *Errors* page is no longer a tool
  you can open (Window > Prism, the palette); anything that asked for it (a toast's *Open*, the
  palette's *Show Problems*) opens the Problems panel and selects the row. Prism's own counter in
  the status bar (it counts only its own log) is hidden; the Studio's takes its place. *Clear*
  empties Prism's error log, as it did.
* **Stale checks fixed** (`57d`, `0fu`): `s13` and `i1` expected Volley to boot into its round, but
  the K3 scenario cleared `VOLLEY_NO_MENU` for the rest of the full run; both set it themselves now.
  `i1` waits 90 s (not 900) for a copy's game to stream and ends the wait at once if the game
  crashed or did not build. The Game tab check in `stage` expects the preview, not the old card.
  Other steps that UX1b left stale in the full run follow the new layout: the asset browser's
  kind filter is driven by its command (the chips are in the Type menu), `play` reads the live
  Hierarchy row on a window wide enough for the left dock, `i2` no longer expects `prism.Errors`;
  two flaky steps wait for their condition (the undo in the document check, the refused drop's
  toast, after dismissing the error toasts earlier scenarios leave).
* New scenario `review1c` takes the pictures of the screen review; findings are in
  `docs/ux-review-2026-12.md`.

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
