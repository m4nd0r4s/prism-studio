# Changelog

## 0.1.0
- First version, moved out of Pavio's `src/effects.rs` and `assets/vfx/fight.wesl`: the `effects` Gobo module (`burst`, `line`, `conjure`, `mark`, `mark_on`, `warn_circle`, `warn_lane`, `clear_warning`, `shake`, `blink`, `wash`, `hit_stop`) with the types `Burst` (49 kinds), `Shine` and `Side`; the fight particles and their shader; the drawings of light; the flash of light; blinks and washes; hit-stop. What the game gives is a resource (`FightSurfaces`, `FightView`, `Shake`), what it can read is `LongStop`.
