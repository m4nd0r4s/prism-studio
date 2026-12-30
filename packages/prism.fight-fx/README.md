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

## What the game gives

* `FightSurfaces.body`: a `DynamicSurfaceMaterial` with a float parameter `flash` and a vec4 `wash` (rgb and strength). A body (an entity with `DynamicMaterial3d`) that blinks or is washed wears a copy of it with that parameter up, and gets its own material back when it is over. Without it nothing blinks or washes.
* `FightSurfaces.ground`: the material of the ground, with `enemy_at` (vec4: place and heading), `enemy_shape` (vec3: reach, half width, how full it is) and the same for `mine_`. Without it the warnings are not drawn.
* `FightView.right`: where the camera's right is on the ground, each frame (the chevron of `Burst::Name` faces the screen).
* `Shake`: read it in your camera with `shake.take()` and shake by that many metres.
* `LongStop`: when the last long hit-stop (0.12 s or more) began, for hands-free shots.

The particle shader is installed with the package at `assets/packages/prism_fight_fx/vfx/fight.wesl`.

## Testing
`cargo test` in `crate/`: the interface (`scripts/host.goboi`, `UPDATE_GOBOI=1` to rewrite it), the order of the kinds and the amounts, the shapes of the atlas.
