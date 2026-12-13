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
