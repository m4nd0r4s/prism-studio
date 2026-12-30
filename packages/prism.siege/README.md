# prism.siege

A night attack on a town gate, as rules. The package knows nothing of boars, guards or walls: who attacks, who defends and what a point of the gate looks like stay in the game.

## What it keeps
- **When** (`siege::schedule`, `siege::observe(day, hour, worst)`): the first attack is always on a night (the third, 21h) with a sign from the morning before; later ones come only when the fullest zone has been held above `cornered` for `held` hours, with the sign up a day before and the town resting `rest` days between. `observe` answers "", "sign" or "attack"; `begin(day)` starts the raid.
- **The waves** (`siege::plan`, `siege::count(phase, level)`, `siege::tick(dt)`, `siege::queue`, `siege::take(alive)`): `base + per_phase x phase + level / level_div` attackers, `waves` of them `gap` seconds apart, at most `cap` alive at once (the rest waits for room), `small` of them when the hero is under `min_level`.
- **The gate** (`siege::gate(max, floor)`, `gate_hurt`, `gate_mend`, `gate_state`): points that whoever is at the gate takes away; never under the floor. `gate_state` is "whole" (nine tenths and up), "scratched" (six tenths and up) or "broken".
- Events in `pkg::prism_siege::events`: `Bell`, `WaveCame`, `GateStruck`, `RaidOver`, for a game that wants to listen.

## Testing
`cargo test` in `crate/` covers the rules without an engine.
