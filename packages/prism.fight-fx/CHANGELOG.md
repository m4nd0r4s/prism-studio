# Changelog

## Unreleased
- Recipes (`recipes.rs`): a look as data. `Recipes` (a resource the game fills with `load_json`), `Recipe { layers, shake, hit_stop }` and `Layer` (`burst`, `conjure`, `mark`, `line`, `wash` or `blink`, with `amount`, `radius`, `seconds`, `length`, `colour`, `size`, `picture`, `up`, `forward`); `Fx::play` from Rust and `effects::recipe`, `effects::recipe_on` and `effects::has_recipe` from Gobo. A recipe with a bad name or a layer that does two things is refused when it loads, with its name. Pavio plays the twenty looks of the Warrior's and the Occultist's techniques of levels 25 and 40 this way (`assets/data/fx_recipes.json`).

## 0.1.0
- First version, moved out of Pavio's `src/effects.rs` and `assets/vfx/fight.wesl`: the `effects` Gobo module (`burst`, `line`, `conjure`, `mark`, `mark_on`, `warn_circle`, `warn_lane`, `clear_warning`, `shake`, `blink`, `wash`, `hit_stop`) with the types `Burst` (49 kinds), `Shine` and `Side`; the fight particles and their shader; the drawings of light; the flash of light; blinks and washes; hit-stop. What the game gives is a resource (`FightSurfaces`, `FightView`, `Shake`), what it can read is `LongStop`.
