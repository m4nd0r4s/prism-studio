# Templates, samples and the first run (S17)

The Welcome screen (the hub, while no project is open) has four parts: **Recent projects**, **New from a template**, **Samples** and **Learn**. A first run also shows a banner that offers the tour.

## Templates

`prism_studio_core::templates` (files under `crates/prism_studio_core/templates/<id>/`, embedded by `build.rs`). Each has a picture (`picture.png`, made by `scripts/seed_template_pictures.py`), a tagline and a description, and uses Gobo scripts and Studio assets only.

| id | what it is | packages |
| --- | --- | --- |
| `empty-3d` | a camera, a sun, a floor and a cube with one behaviour | none |
| `top-down-shooter` | a small slice in the style of Volley: player, shots, drones, a director, HUD, game over and restart | `prism.tween-extras` |
| `isometric-puzzle` | one room, a fixed isometric camera, click to select a crate, push it with the keys; blocked pushes are decided by a Rapier raycast | `prism.physics-rapier` |
| `ui-menu` | menu, settings, play and pause UI documents with controllers, over an orthographic backdrop | none |
| `2d-pixel` | `Camera2d` + `PixelCamera` (320 x 180), a sample sprite sheet (`hero.sheet.ron`: idle, walk) and a hero behaviour moved with the keys | `prism.sprites` |
| `phone-game` | a whole small game for a phone held upright: title, round, end and best score, English and Portuguese, sound, vibration; `[export]` is set to Android | `prism.touch`, `prism.phone`, `prism.languages`, `prism.screen` |

Create one from the Welcome screen (**Create…** asks for the folder, like New project), or with `prism new <dir> --template <id>` (`prism templates` lists them). Its `Cargo.toml` names the GitHub repositories of Prism, Gobo and the Studio at fixed commits (`prism_studio_core::engine`), so the project builds on any computer; the first build downloads them (about 400 MB). On a computer with checkouts of them (`PRISM_STUDIO_PRISM_PATH`, `PRISM_STUDIO_GOBO_PATH`, else the siblings `../prism` and `../gobo`) the Studio also writes `.cargo/config.toml`, which git ignores and which points Cargo at the checkouts; delete it to build as another computer does.

The tilemap package is not used by the isometric template (the room is built from entities with colliders); it stays an option for a later template.

Prefabs in the templates are `.prefab.ron` files (`top-down-shooter`: `scenes/prefabs/{player,drone,shot}.prefab.ron`; `isometric-puzzle`: `crate`, `pad`), so the Assets browser shows them in *Prefabs* from the first minute.

## Samples

Volley (when it is next to the Studio) and the six templates. **Open** makes a fresh copy in the Studio's config folder (`samples/<id>`, made again each time), opens it and says so in the title (`· sample`) and in a toast: nothing done there is kept. **Copy…** asks for a folder and opens an editable copy. A true read-only mode does not exist in the Studio yet (follow-up).

## The tour

Seven steps (`prism_studio_core::onboarding::TOUR`): top bar, Hierarchy, Assets, the workspace, Details, Console and Problems, the command palette. A frame is drawn round the panel of the step and the card sits on the other side of the window. It starts by itself on the first project opened (or on **Take the tour** at the hub, which opens the Empty 3D sample), **Skip the tour** or **Done** saves `onboarding.ron` in the config folder and it does not come again by itself. **Help ▸ Take the tour** (and the command it is in) starts it again; **Help ▸ Learn** lists the guides.

## Checks

* `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=welcome`: the screen's parts, the tour (7 steps, back, dismiss, remembered, Help re-opens), a template through the dialog, a sample opened and copied (91 checks).
* `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=templates`: each template is created through the Welcome screen, checked (`prism check` clean) and played (builds, starts, link answers, no error lines). Builds share `target/templates` (`PRISM_STUDIO_TEMPLATES_TARGET`); the first build of a game takes minutes and many GB. `PRISM_STUDIO_TEMPLATES=id,id` picks some.
* `PRISM_STUDIO_CHECK=1 PRISM_STUDIO_CHECK_ONLY=prefabs`: the prefab asset type on the fixture project: kinds, New Prefab, Make prefab from selection, Used by, a prefab dropped on the Scene view (an instance), a scene dropped (opens), Prefab mode (the pill and the neutral light, gone in a level)
