# prism.fight-fx

What a fight looks like, as one Gobo module (`effects`) and a Rust resource (`Fx`). The package knows nothing of a game: where it needs something of yours it asks for it as a resource.

```gobo
use effects
use effects::{Burst, Shine}

effects::burst(Burst::Spark, at, Vec3::zero(), 1.0)             // particles at a point; `towards` is where they fly, `amount` 1 is the usual size
effects::line(Burst::Drops, from, to, 1.0)                      // a row of bursts, one every half metre
effects::conjure(Burst::Mote, at, Vec3::zero(), colour, 1.5, 0, 1.0) // the tinted kinds: Mote Bolt Rim Swirl Scatter Gather
effects::mark(Shine::Ring, at, 2.0, 1.2, colour)                // a drawing of light: Ring Wave Sigil Dome Pillar Rays
effects::mark_on(Shine::Dome, body, 0.9, 1.3, colour)           // the same, following a body at its feet
effects::warn_circle(Side::Enemy, at, 3.0, 1.0)                 // a shape on the ground that fills up (warn_lane, clear_warning)
effects::blink(body, 0.12)                                      // a white blink on a body
effects::wash(body, colour, 0.4)                                // a colour on a body, pulsing: ask again to keep it
effects::shake(0.05)                                            // shakes the screen by about that many metres
effects::hit_stop(0.06)                                         // the game almost stops for that long (real seconds)
```

The kinds of `Burst` are in `crate/src/lib.rs` (`NAMES`, `COUNTS`) in the order of `assets/vfx/fight.wesl`; add one at the end of `NAMES`, `COUNTS`, the enum in `TYPES` and the shader.

From Rust: `ResMut<Fx>`, then `fx.burst_named("Spark", at, towards, amount, small)` or `fx.burst(kind, ...)`. `small` draws for a small scene (the forge's stage): a tenth of the size, slower.

## Recipes: a look as data

A technique's look can be a line of data and not a line of code. The game gives a JSON file to `Recipes::load_json` (in a plugin's `build`: `app.world_mut().init_resource::<Recipes>()` then `resource_mut::<Recipes>().load_json(include_str!("recipes.json"))`; a bad layer is refused with the recipe it is in) and a script plays a recipe by name:

```gobo
effects::recipe("earthsplitter", at, towards, 1.0, 0.0)             // at a place; `towards` is a direction (or a point, for a `line`); the size is multiplied by `scale`
effects::recipe_on("silence", body, at, Vec3::zero(), 1.2, 6.0)     // on a body: its marks follow it, its washes and blinks wear it; `seconds` is how long a layer that asks for `"length": true` lasts
if effects::has_recipe("earthsplitter") { ... }
```

```json
{ "recipes": { "earthsplitter": { "layers": [
    { "burst": "Dust", "up": 0.1, "amount": 1.6 },
    { "mark": "Ring", "radius": 3.0, "seconds": 0.5, "colour": [0.8, 0.6, 0.3] },
    { "mark": "Sigil", "radius": 2.0, "length": true, "colour": [0.6, 0.5, 0.3] } ],
  "shake": 0.2, "hit_stop": 0.06 } } }
```

A layer does one thing: `burst` (a kind of `Burst`), `conjure` (a tinted kind with `colour`, `size`, `picture`), `mark` (a `Shine`), `line` (a row of bursts to the point `towards`), `wash` or `blink` (on a body). `up` lifts it, `forward` moves it along `towards`. From Rust: `fx.play(&recipes, &mut shake, id, at, towards, body, scale, seconds)`. Pavio's recipes are `assets/data/fx_recipes.json`.

## What the game gives

* `FightSurfaces.body`: a `DynamicSurfaceMaterial` with a float parameter `flash` and a vec4 `wash` (rgb and strength). A body (an entity with `DynamicMaterial3d`) that blinks or is washed wears a copy of it with that parameter up, and gets its own material back when it is over. Without it nothing blinks or washes.
* `FightSurfaces.ground`: the material of the ground, with `enemy_at` (vec4: place and heading), `enemy_shape` (vec3: reach, half width, how full it is) and the same for `mine_`. Without it the warnings are not drawn.
* `FightView.right`: where the camera's right is on the ground, each frame (the chevron of `Burst::Name` faces the screen).
* `Shake`: read it in your camera with `shake.take()` and shake by that many metres.
* `LongStop`: when the last long hit-stop (0.12 s or more) began, for hands-free shots.

The particle shader is installed with the package at `assets/packages/prism_fight_fx/vfx/fight.wesl`.

## Testing
`cargo test` in `crate/`: the recipes (a recipe plays its layers scaled; a bad one is refused with its place), the interface (`scripts/host.goboi`, `UPDATE_GOBOI=1` to rewrite it), the order of the kinds and the amounts, the shapes of the atlas.
