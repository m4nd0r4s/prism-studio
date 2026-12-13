# Volley

A one-level fixed shooter, a proof of concept for the **Prism** (Bevy 0.20.1 materials and VFX) plus
**Gobo** (scripting) stack, **authored in Prism Studio**: the level, the prefabs, the materials, the tuning and
which script runs on which entity are files the Studio edits; the Rust only registers the game's components and
plugins.

![gameplay](docs/img/volley-5.png)

## Run

```sh
cargo run --release            # needs ../prism and ../gobo checked out next to this repo
```

| Key | Action |
|---|---|
| A / D or arrows | move |
| Space | fire (cooldown) |
| R | restart |

Goal: clear the 5x8 formation before it reaches the ground; you have 3 lives.

Environment switches: `VOLLEY_AUTOPLAY=1` (the ship plays itself), `VOLLEY_EXIT_AFTER=<secs>`,
`VOLLEY_SHOTS=3,6,9` (offscreen screenshots to `docs/img/volley-N.png`), `VOLLEY_LEVEL=demo/gallery.scene.ron`, `VOLLEY_DIFFICULTY=hard` (or a path such as `demo/practice.data.ron`) and `VOLLEY_WAVE=wave_2` (another scene, difficulty or wave from `assets/`), `VOLLEY_HEADLESS=1` (no window or GPU,
logs the state once a second: the quickest way to check a rule change). `RUST_LOG=gobo=debug` shows `log::debug`.

## Hot reload by hand

Run `VOLLEY_AUTOPLAY=1 cargo run --release`, then edit e.g. `base_speed()` in `scripts/formation.gobo` and save.
Within half a second the log prints `reloaded: ...` and the formation marches at the new speed. A script that does
not compile is rejected and the old one keeps running (the error is logged). Changing the *default* of an `export`
(`min_gap` in `director.gobo`) reaches the live instance that still holds the old default: the report says
`export defaults changed`.

## In Prism Studio (the way to work on Volley)

Volley is a Prism Studio project (`Prism.toml`, `assets/catalog.ron`; `prism check .` is clean) and its **main scene**
is `assets/levels/arena.scene.ron` (`project.startup_scene`). With `../prism-studio` checked out next to this repo:

```sh
cd ../prism-studio
cargo run --release -p prism_studio -- ../volley     # or: Open... in the hub, and pick this folder
```

1. **Open the project.** The main scene opens: the Hierarchy lists the camera, backdrop, **Ship**, **Director**, the
   formation and its 40 enemies; the **Assets** page lists the scenes, prefabs, materials, data and the Gobo scripts
   (`scripts/*.gobo`, the Script chip).
2. **Edit the scene.** Select the *Ship*: Details shows the `Pad` component and the **`Ship` behaviour** (the script,
   `ship.gobo:13`, one click opens it) with its exports (`speed`, `cooldown`, `grace`): change one and save. Select the
   *Director*: its `Director` behaviour has the enemy fire gaps. Move an enemy, change a row's gem or material, edit
   a wave or difficulty under `data/`. To put a script on an entity, drag the `.gobo` from Assets onto it, or use
   *Add component > Scripts*.
3. **Press Play (`Cmd+R`).** The Studio builds Volley (debug, `--features studio`) and plays it *inside* the Game tab
   (the game's own window is never shown) and links to it: the **Console** shows what it logs (click a line with a place
   to open the file), the profiler strip shows frame time, the Hierarchy and Properties become the running world, and
   saving a `.gobo` shows `scripts/formation.gobo reloaded in the game`. The Studio's **Debugger** attaches by itself
   (the game opens the Gobo debug port when `PRISM_STUDIO_GOBO_DEBUG` is set, see `studio_debug` in `src/logic.rs`): a
   breakpoint in `scripts/ship.gobo` stops the game, Continue resumes it. **Run Standalone** (`Alt+Cmd+R`, Build menu)
   builds release and runs it in its own window, as it ships, with no link and no debugger. **Stop** (`Cmd+R` again)
   ends the game.

What you author is what runs: at start the game spawns the scene and attaches to each entity the Gobo behaviours the
scene lists for it (from the entity or from its prefab; the same when a prefab is spawned later, as the round is on
`R`). There is no `add_behaviour` and no level in the Rust. The `studio` feature is the link only
(`prism_studio_link`, see `Cargo.toml` and `src/main.rs`): a normal `cargo run` does not have it, and the plugin does
nothing unless the Studio launched the game. `assets/demo/README.md` is the guided walk.

## The content is assets

Volley has no level or number in its Rust: the arena, the look and the tuning are files the Studio edits, and
`src/level.rs` loads them with the Studio's own spawner (`prism_scene`, from `../prism-studio`):

- `assets/levels/arena.scene.ron`: camera, backdrop, ship, the director and the 40 enemies (instances of the row variants);
- `assets/prefabs/`: `enemy` and its five row variants, `ship` (with its `Ship` behaviour and its numbers), `bullet` and the two shot variants;
- `assets/materials/*.mat.ron`: the shard (a Prism dynamic material) and a variant per row, the ship, the shots, the backdrop;
- `assets/data/`: `difficulty/{normal,hard}`, `waves/{wave_1,wave_2}`, `ship` (the bullet speed), `arena` (a `parent:` chain each where it helps).
  The game reads them at start and again when one changes (save one while it plays). The wave times the difficulty
  is the `Director`'s default fire gaps; a gap the scene's `Director` entry sets wins over the data.
- `scripts/*.gobo`: the behaviours and rules, a module per file (listed in the Studio's Assets).

`assets/demo/` is the walk through every Studio feature (`assets/demo/README.md`). `cargo test` checks the content
(the arena resolves, the data resolves, every asset a file names exists).

## In VS Code

Open this folder with the Gobo extension. After one run `scripts/host.goboi` exists (the game writes it: `Transform`,
`Pad`, `Enemy`, `Bullet`, the messages `Burst` and `Shake`), and the editor knows every type across the five files:
`gobo check scripts` reports no errors. Each file starts with the `use` lines of what it needs (`use math`, `use
rand`, `use log`, `use bullets::fire_player`); the quick fix on an unknown name adds them.

## Where the logic lives

- `scripts/*.gobo` (Gobo, one module per file, `scripts/gobo.toml` marks the root): `game.gobo` state (`Game`),
  rules, win/lose, restart; `formation.gobo` spawns and marches the enemies; `ship.gobo` the player's behaviour;
  `bullets.gobo` firing (spawn), flight, collisions (despawn), scoring; `director.gobo` starts a round and the enemy
  fire coroutine.
- `src/logic.rs`: the Rust components and messages the scripts share (`Pad`, `Enemy`, `Bullet`, `Burst`, `Shake`,
  reflect-registered so the Studio shows them), `GoboScriptsPlugin` (load, watch, write the interface), input and autoplay.
- `src/level.rs`: loads the scene and the data assets (above), attaches the scene's behaviours, restarts a round, dresses the bullets.
- `src/look.rs`: the camera's bloom and tonemapping, the burst effect
  (`assets/vfx/volley_burst.wesl`, played from `Burst` messages), UI, camera shake (from `Shake` messages); the gems and the backdrop are the scene's, with `assets/materials/*.wesl`.
- `src/tools.rs`: the environment switches. See `docs/findings.md` for what the stack taught us.

## What stays in Rust, and why

Everything a designer would author is an asset or a scene component (the formation is the `Formation` behaviour on an
entity of `arena.scene.ron`; the camera's HDR, bloom, tone mapping and clear colour, and the HUD's layout, fonts and
colours are components of scene entities, with `GameCamera`, `ScoreText`, `LivesText` and `BannerText` as reflected
markers the Rust finds them by). What is left in `src/` is code on purpose:

| Rust | Why it is not an asset |
|---|---|
| `Pad`, `Enemy`, `Bullet` and the HUD/camera markers (`logic.rs`, `look.rs`) | Component *types* are code. All are `Reflect` and registered, so Properties and Add Component > Game list them (the Studio reads them from `.prism/schema/game.json`, written after every build). |
| `Burst`, `Shake`, `RestartRound` messages | Message types are the contract between scripts and Rust. |
| Key bindings and the autoplay driver (`logic.rs`) | Input mapping is the player's, and autoplay is a test tool (`VOLLEY_AUTOPLAY`), not game content. |
| The burst particle module, emitter and material (`look.rs`, `assets/vfx/volley_burst.wesl`) | Prism's particle modules and emitters are defined in code; the shader is an asset. |
| Screen shake maths (`apply_shake`) | A small decay-and-noise filter on the scene's camera; scripts decide *how much* (`Shake { amount }`). The offsets are the camera's own transform, not a number in a script. |
| Window title and 1280x720 start size (`main.rs`) | The window is created before any asset loads. |
| `level.rs` | The loader that spawns the scene with the Studio's own spawner, attaches the scene's behaviours and applies the data assets: plumbing, no content. |
| `lift_ui_roots` (`look.rs`) | Bevy lays out only UI roots; the scene spawns under the level's root, so the HUD is lifted out of it. |
