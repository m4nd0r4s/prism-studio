# UI flow and Gobo modules (plan, 2026-12-13)

Goal: Volley at its full scope, written entirely in Gobo and the Studio. Rust keeps only types and plugin registration.

## 1. UI authored in the Studio
- **Format.** The asset is `.ui.ron`: a scene that contains only Bevy UI nodes (Node, Text, Image, Button, ...). It reuses prefabs, overrides, Properties and undo. Reusable widgets are UI prefabs.
- **Editor tab.**
  - Canvas: resolution and aspect presets, safe area, zoom.
  - Widget palette: Panel, Text, Button, Image, Slider, Toggle, ProgressBar, List, TextInput, ScrollView.
  - Flex and grid layout, with visual padding/margin handles and anchors.
  - Styles: a `.style.ron` asset holds tokens (colours, fonts, sizes) and classes.
  - State preview (hover, pressed, disabled) and sample data for bindings.
- **Rendering.** UI documents render to the tab's own camera target, never into the Studio window. This fixes the I2 problem of game UI drawing over the Studio.
- **Play.** The game's UI tree shows in the Hierarchy, and its widgets can be edited live.

## 2. UI from Gobo
- A declarative builder (`ui::*`). For example: `column(gap: 8) { text("Score: {score}"); button("Pause", on_click: pause) }`.
- `ui::spawn("ui/hud.ui.ron")` or `ui::spawn(hud())`. Both produce the same entities, and the two can be mixed (a slot that a script fills).

## 3. Linking UI to scripts
- **Controller.** The root of a `.ui.ron` carries a Gobo behaviour, the controller.
- **Typed refs.** Widget ids generate a typed interface: `@node("play") var play: Button`. The reference fails to compile if the id disappears.
- **Events.**
  - In the Studio: an `on_click` field that picks from the controller's methods.
  - In code: `on play.clicked { ... }`.
- **Bindings.** `"Score: {score}"` binds to a controller field and is validated by the LSP.
- **Hot reload.** A change to the UI or to its script reloads that UI only, keeping state.

## 4. Gobo modules
| Prio | Module | Scope |
|---|---|---|
| P0 | input | `.input.ron` actions; `pressed`, `axis`; mouse, gamepad, rebinding; Studio action editor |
| P0 | ui | builder, spawn, refs, events, bindings |
| P0 | scene | `load`, `change`, `instantiate(prefab, at)`, transitions |
| P0 | asset | typed refs (`Material`, `Prefab`, `Data<T>`), `load`, reading data assets |
| P0 | audio | `play` sfx, music, buses |
| P1 | state | game states mapped to Bevy States, `on enter`/`on exit` |
| P1 | camera | shake, follow, `screen_to_world` |
| P1 | save | prefs and progress, profiles |
| P1 | draw | debug gizmos |
| P2 | physics, i18n, net | later |

## 5. Session order (one agent at a time)
I3 (running) -> I4 code editor -> I6 reference fields -> G1 (gobo-3gk, input, state) -> G2 (scene, asset, audio, camera, save) -> G3+U1 (ui module plus `.ui.ron` runtime and controller) -> U2 visual UI editor -> U3 input-action editor -> V3 Volley at full scope (menu, difficulty, several levels, HUD built in the UI editor, input via actions, logic in Gobo) -> I5 asset previews.

## 6. As built: G3+U1 (2026-12-14)

The Gobo side (the `ui` module, the runtime, the controllers, the typed ids, bindings, styles) is described in `gobo/docs/guide/ui.md`; this is what the Studio and `prism_scene` have of it.

- **`.ui.ron`** is a `.scene.ron` of Bevy UI nodes: the same format, resolver, prefabs and overrides (`prism_scene`), plus the components `UiWidget { kind, class, .. }` (and `UiSlider`, `UiToggle`, `UiProgress`, `UiTextInput`, `UiList`, `UiStates`), registered by `prism_scene::ui_components::register`. A document has one root, whose components may include a controller behaviour (`"hud::Hud": ()`); a `{field}` in a `Text` is a binding to the controller's field. The builder (`prism_scene::ui::Builder`) writes the same documents the Gobo functions `ui::column(..)` etc. do, so `ui::spawn(path)` and `ui::spawn(node)` make the same entities.
- **`.style.ron`** holds `tokens: { "name": value }` and `classes: { "name": ( props.. ) }` (a class may `extends` others and have `hover:`/`pressed:`/`disabled:` parts); a prop value `"$name"` reads a token and a widget names its classes with `class:`. A change of a class or a token restyles every widget that uses it (hot reload, Gobo side).
- **Kinds.** The Studio's kind registry has `Ui` (`.ui.ron`, references read like a scene's) and `Style` (`.style.ron`). They have names (UI document, Style sheet), an icon and a filter group in the Assets page, and open **as text, coloured as RON** (the visual editor is U2). `prism check` checks them like any scene.
- **Edit World.** A scene's UI roots (a `Node` directly under the scene root) are hidden when the scene is spawned in the Edit World, so a game's UI never draws over the Studio window; they stay in the Hierarchy and Properties. (U2 renders a document in its own tab and camera target.)
- **Play.** A UI document the game spawns lists in the live Hierarchy like any scene: the holder is named by the document (`ui/hud.ui.ron`), each widget by its name, with its id as the origin tag (`score · ui/hud.ui`); Details shows `UiWidget`, `Node`, `Text` and the rest by their values, live.
- **Checks.** `PRISM_STUDIO_CHECK_ONLY=volley`: the kinds, the text view, the hidden roots (`check/volley.rs`) and the Play tree of the HUD (`check/i1.rs`). The check sets `VOLLEY_NO_MENU=1`, so the Volley it plays starts at the round, not at its menu.
- **Not yet** (U2): the visual editor, canvas and palette, the state preview and sample data, the tab's own render target; id and method-name validation of a `.ui.ron` by the LSP (the runtime logs a warning for a missing controller method).

## 7. As built: U2, the visual UI editor (2026-12-14)

A `.ui.ron` opens in its own tab (view mode `Ui`); a `.style.ron` opens in the style editor (mode `Style`). **Text** on the tab bar is the text view. Code: `crates/prism_studio/src/ui_editor/` (`canvas`, `view`, `panel`, `style`, `model`) and `prism_studio_core::ui_edit` (no Bevy: every edit and every geometry rule, unit-tested).

- **Canvas.** A `Camera2d` renders to an `Image` of the tab's own (`RenderTarget::Image`), never the Studio window. A stage node carries `UiTargetCamera`; the document is spawned under it by `spawn_scene` after `ui_edit::styled` applied the sheets, so the canvas draws what the game draws. The Edit World's copy of the document stays hidden. Boxes come back from `ComputedNode`/`UiGlobalTransform` (`ui.laid`) and drive every overlay (hover and selection outlines, eight handles, margin and padding bands with grips, the safe area, the drop indicator). Overlays are persistent entities moved each frame, so a drag survives the rebuild that a document change causes. Presets 1920x1080, 1280x720, 4:3, mobile portrait (390x844), 800x600 and custom; zoom (wheel, about the cursor), pan (middle button, or Space and drag), fit; backdrop game, checker or light.
- **Selection.** Click, hover outline, handles; the canvas and the Hierarchy share one selection. Press and drag on a widget reorders it among its siblings; near the border of a container the drop is beside it, inside it is in it.
- **Palette.** Panel, Text, Button, Image, Slider, Toggle, ProgressBar, List, TextInput, ScrollView, and the project's UI prefabs (`role: Prefab`). Drop on the canvas (a drop indicator shows the parent and the sibling it goes before) or on a Hierarchy row (`drag.rs`: `DragPayload::Widget`; a UI asset dropped on a row is an instance); a drop on a leaf (a Text) goes after it. "Add" with a click goes under the selection.
- **Layout.** One list of props (`ui_edit::PROPS`) drives the side panel, the canvas handles and the style editor: display, direction/wrap/justify/align as icon buttons, gap, columns, width/height/min/max with a mode (auto, px, %, fr), position, padding, margin, colours, font. Handle drags write `width`/`height` (`Resize`) or an edge (`Edge`) and are one undo step each (`gesture_scope`, a drag is never a `group`).
- **Where a value comes from.** Each row says `local` or `.class`; a local value has a reset button that takes only that value away (the class shows again). Classes are added from a picker and removed from the widget; hover, pressed and disabled have their own colours. The style editor edits tokens (colour and number fields, add, remove), classes (add, remove) and the props of a class, line by line (a class edit changes a line, never reformats the sheet).
- **Controller and events.** The root's behaviour is a menu of the project's behaviours; `on_click`/`on_change` are menus of the controller's methods (read from its script with `gobo_syntax`); a method that is not there is an error line with a "Create method" button, which adds a stub to the `impl` and opens the script at it.
- **Preview.** Hover, pressed and disabled states of the selected widget, and sample data (`score=1200` shows `{score}` as 1200; an unbound name shows as `?name`). Neither is written to the file.
- **Live preview.** While a game is linked each edit, and each undo or redo, is saved (`Live` on the tool bar, on by default) and the game hot-reloads the file, keeping the controller's state. A drag saves once, when it ends. While the Hierarchy's Source is the running game, edits are refused with the way out (the widgets are the game's); with Source on the document they go through.
- **Files.** Edits are line-surgical: open, edit, undo and save leaves the file byte for byte; an edit changes the lines it names. Cmd+S saves the document the editor is on (editing a sheet from the editor does not change the active document).
- **Volley.** `hud.ui.ron`, `menu.ui.ron` and `pause.ui.ron` were polished with the editor's own commands (`check/ui.rs::on_volley`; `PRISM_STUDIO_UI_OUT=<dir>` writes the results): HUD text 26 to 28 and the corner offsets, equal-width centred buttons (`button` class `min_width`, `justify`, `align`), a margin under the menu and pause titles, a bigger gap in the veil.
- **Checks.** `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=ui` (145 checks): own render target, presets, zoom, pan, backdrops, safe area, selection and handles, bands, resize/padding drags as one step, the palette, drops (canvas, Hierarchy, prefab), reorder, layout controls, origin and reset, classes, token repaint, preview states, sample data, Cmd+S, undo and redo, the write-through, the style editor, and on a copy of Volley the round trip of the three documents, the controller, the method dropdown, a missing method, Create method, and the polish. `volleydocs` is the Volley scenario without its Play steps.
- **Not done / not verified.** The write-through is tested with `pretend_linked`, not against a running game: Play needs a screen that is not locked (the stream and Play steps hang on a locked screen, so the I1/I2 Play scenarios and the G3 leftovers in them could not run). Grid tracks are a `columns` count only; there is no anchor widget (absolute `position` with left/top/right/bottom, edited as props); no multi-select; the LSP does not validate method names of a `.ui.ron` (the editor does, against the script's text).

## 8. As built: U3, the input editor (2026-12-14)

A `.input.ron` opens in its own tab (view mode `Input`; **Text** on the tab bar is the text view). Code: `crates/prism_studio/src/input_editor/` (`model`, `view`) and `prism_studio_core::input_map` (no Bevy: the reader, every text edit, conflicts, the script rename, the local evaluation; unit-tested).

- **Actions.** Add (name and Button / Axis / Vec2), rename, delete, change kind; a search box over names, kinds and bindings (rows are hidden, the list is not rebuilt, so the field keeps focus). Names are letters, digits, `_`, and must not collide as `Action::Variant`.
- **Rename and delete follow the scripts.** A rename rewrites `Action::Old` to `Action::New` in every script (word-bounded) as **one linked undo step** across the map and the scripts; Cmd+S saves the map and those scripts together. A script that cannot be changed (read-only) is listed in a warning with its lines (click opens it). Deleting an action that scripts use shows the usages and needs a second click. Strings (`"fire"` in `input::rebind`) are not searched.
- **Bindings.** Per action: Listen (next key, mouse button, gamepad button or pushed stick; Esc cancels), a key-name field, chips for mouse, gamepad buttons and axes, sticks, and the composites (WASD for a vec2, two keys for an axis) whose four or two slots take keys (each slot has its own Listen). A binding the kind cannot take is refused. Dead zone and invert apply to Axis and Vec2. Two actions on one input (`W` and `KeyW` are one key) are marked in the list and on the binding rows.
- **Format additions (Gobo, `gobo-f63`).** `deadzone: Some(0.2)` and `invert: true` per action. **Modifiers (Shift+key) are not in the format**, so the editor has none.
- **Live test.** In Play the panel shows the game's values (`bevy_gobo::input::InputLive`, a reflected resource read with BRP `world.get_resources` about 20 times a second while the tab shows); otherwise a local preview of the Studio's own keyboard, mouse and gamepad through the same rules as the game. The title says which.
- **Saving.** Edits are text splices (`replace_text`): open, save leaves the file byte for byte; an edit changes only the value it names. Undo, redo and Cmd+S are the document's. A running game watches the file and takes changed bindings, kinds, dead zones and `invert` on save; added, removed or renamed actions need a restart, and the tab says "restart Play to apply" (also for a game built before the hot reload).
- **Contexts (I5).** An action may name a `context: "menu"` (any word of letters, digits, `_`, `-`; empty is none). The editor has a Context row (text field, Set, chips of the contexts in use) and a `[ctx]` tag in the list; **a key bound twice is a conflict only inside one context**. `bevy_gobo` reads and keeps the field and all actions stay live (enabling contexts at run time is not built). Volley has `game` (move, fire, restart, pause) and `menu` (accept = Enter, Space, South; back = Esc, Backspace, Select; ui_up, ui_down), so Space fires in the game and confirms in a menu.
- **Assets.** `InputMap` has its own name (Input map), icon (keyboard) and a "+ Input map" action (in `input/`).
- **Checks.** `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=input` (100 checks): the new-map flow, open/save round trip, search, add/rename/delete/undo/redo, every binding kind, Listen (key, mouse, gamepad, slot, Esc), conflicts, dead zone and invert, the local live panel, the rename into Volley's scripts (undo, Save, read-only script, delete warning), and Volley's real edit (`PRISM_STUDIO_INPUT_OUT=<dir>`).
- **Not done / not verified.** The live values from a running game were not run end to end (Play needs an unlocked screen; the link parser is unit-tested); the pixels (the screen was locked); a gamepad backend in the Studio (no gilrs: Listen and the preview of a real pad do nothing until it is added; the check feeds raw gamepad events); modifiers; strings in scripts are not renamed.

## 9. As built: I7, layout, input tree, "Used by", graphs (2026-12-14)

- **Layout.** The document region shrinks when a dock opens or resizes (`flex_basis 0`); the bar above it is at most half the height; every editor's scroll column is a `ScrollArea` (the wheel works). `PRISM_STUDIO_CHECK_ONLY=i7` opens each editor kind with the bottom dock open in a small window and wheels every scroll area to its end.
- **Input tree.** The action list is a tree of contexts (collapsible; kind and binding count per row; drag an action to a context; add and rename a context; "(none)" for actions without one). `input_map::{rename_context, groups}`.
- **Used by.** `prism_studio_core::links` reads script to input map (`Action::X`), script to `.ui.ron` (`@node`), scene to script (behaviours), scene to data (reference fields) and script to asset paths. A script's Properties list its attachments (scene and entity; a click opens the scene and selects the entity), the entities running it in Play, and its users. "Nothing uses it: safe to delete" shows only when `links::index_gaps` is empty; otherwise it warns what is not scanned.
- **Graphs.** A `.pgraph` (a `prism_nodes` shader graph) is a document with its own tab (view mode `Graph`; Text is the text view). Core: `prism_studio_core::graph_edit` (boxes, pins, wires over `prism_nodes`; type-checked `connect` with the cycle check and `Accepts::conv`; add, move, delete, set constant; every edit is one text splice, so undo, redo and Cmd+S are the document's). UI: `crates/prism_studio/src/graph_editor/` (`model`, `view`): pan (drag the background), zoom (wheel, about the pointer), Fit, box drag, wire drag from a pin (a drop on the other kind connects; a refusal says why), a click on a wired input cuts it, a searchable add-node menu (toolbar or right click; Enter or click adds), Delete, Properties of the selected node (number fields), a live sphere preview and the graph's problems in a side column. "+ Graph" creates a Surface graph with its output node; its thumbnail is a card (node and wire counts).
- **Reused from Prism:** `prism_nodes` (parse and write, `edit::*` ports and type rules, search, `type_check`), `node_canvas::geom` (zoom about a point, snap, wire tangent), `widgets::flow_wire` (the wire material), the theme tokens, the kit buttons, and the S6 hosted path for the live preview (the document's text is loaded as `DynamicSurfaceMaterial`). **Re-implemented:** the canvas itself (box and pin widgets, gestures, menu), because Prism's `spawn_node_canvas` is driven by its `GraphEditor` model and `NodesPanelCommand`, not by a text document; "Show in Nodes" still opens Prism's own editor on the same document. Not built: minimap, marquee, groups and comments, folds, tidy, the `@node` WESL library in the palette (intrinsics only).
- **Volley.** `demo/pulse.pgraph` (Time, Mul 2, Sin, Mul 0.4 into `emissive`) was authored through the editor by the `i7` check.

## 10. As built: readable text (2026-12-20)

- `UiWidget` has two more flags, both settable in a `.ui.ron`, a style class or `ui::text(.., "diegetic: true")`: `readable_on_shift` (default `true`: Shift over the text shows it in the game's readable font) and `diegetic` (default `false`: the text is the world's own writing, a letter, a sign, a page; the swap never touches it, and children inherit it). The runtime lives in `bevy_gobo_ui::readable` (Gobo repo, guide `ui.md`, "Readable text"); `prism_scene` only carries the flags (`ui.rs` PROPS/`emit`, `ui_components.rs`).
