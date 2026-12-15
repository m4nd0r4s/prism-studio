# Tween extras

A small **runtime package** (Rust and Gobo): the proof of K3, and a template to copy for your own.

| Part | What |
|---|---|
| `crate/` | the Rust crate `prism_tween_extras`: the reflected component `Bob`, a system that moves entities with it, an internal `Pop` effect, and the host module `tweenx` |
| `scripts/host.goboi` | the interface of `tweenx` and `Bob`, so the language server completes and hovers them (made by `cargo test` in `crate/`) |
| `scripts/juice.gobo` | a pure Gobo library: `use pkg::prism_tween_extras::juice` |

## In the Studio

`Bob` shows up in **Add Component** and Properties once the game is built with the package: give any entity `height`, `speed` (cycles per second) and `phase`, and it floats up and down in the game.

## In scripts

```gobo
use tweenx
use pkg::prism_tween_extras::juice

tweenx::bob(e, 0.25, 0.6)        // height in units, cycles per second
tweenx::pop(e, 0.0, 0.35)        // scale from 0 up to 1 over 0.35 s, with an overshoot
tweenx::stop_bob(e)
juice::float_in(e, 0.4, 0.2)     // pop, then bob
```

`Bob` adds a **delta** to the entity's y every frame (and takes the last one off first), so scripts that move the entity keep working.

## Regenerating `scripts/host.goboi`

`UPDATE_GOBOI=1 cargo test -p prism_tween_extras --test interface` (from a project that has the package linked, or with the crate in a workspace). Without the variable the test fails when the file is stale.
