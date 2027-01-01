# prism.game-feel

Game feel for any game, as a runtime package: **hitstop**, **floating numbers** and **puffs**. It pairs with what Gobo
and `prism.sprites` already have: `camera::shake` (the screen shake) and `sprite::flash` (a hit flash; components above 1
burn the sprite out to white, `lib::white_flash`).

## In scripts

```gobo
use feel
use pkg::prism_game_feel::effects

feel::hitstop(0.06, 0.05)                    // game time at 5% for 60 ms of real time (the longer stop wins)
feel::set_font("fonts/m5x7.ttf", 16.0)       // once: the numbers' font and size in world units
feel::number(x, y, z, "12", 1.0, 0.9, 0.7)   // a number jumps up from a world point and fades (with a 1-pixel shadow)
feel::set_number_motion(0.8, 40.0)           // its life (s) and how fast it rises
feel::puff(x, y, z, 0.9, 0.2, 0.1, 12, 40.0, 2.0)   // 12 squares, up to 40 units/s, 2 units wide

effects::damage_at(e, 12, 16.0)              // the number over an entity
effects::puff_at(e, 0.9, 0.2, 0.1, 10)       // a puff where it stands
effects::hit_stop()                          // 60 ms; effects::big_stop() 120 ms
```

* The hitstop slows Bevy's `Time<Virtual>` and runs on real time, so it always ends; `time::pause()` is separate.
* Numbers and puffs move with game time (they freeze with a pause) and belong to no scene; they go by themselves.

## Tests

`cargo test -p prism_game_feel` from a project that has the package (`UPDATE_GOBOI=1` writes `scripts/host.goboi`).
