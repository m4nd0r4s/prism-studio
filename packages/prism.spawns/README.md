# prism.spawns

Keeps a world alive: creatures appear where their kind lives, in the amount that fits the place, never in view, and go away again when nobody is near.

## What you give it
1. **A region map**, a data asset (`type: "Regions"`): a picture beside a `.regions.ron`.
   - Red of the picture is the zone (`1` is the first entry of `zones`, `0` is none).
   - Green is the features, one bit each (`features`, at most 8: water, trail, ...).
   - `cell` is metres per pixel, `corner` the world position of the top left pixel, `places` are named points (`regions::spot_x("first_glade")`).
   - Zones carry a `name` and an optional `light` the game may blend in.
2. **Spawn rules**, the `spawn:` section of a creature `.data.ron`:
   - `prefab`, `homes: [(zone, place: Some((feature, presence, within)), density per hectare)]`
   - `max_alive`, `pack: (min, max)`, `factors: [(when, factor)]` (conditions such as `rain`, `shadow`)
   - `avoid: [(kind, within, count)]` (kinds are `Presence` kinds such as `fire`, `people`), `respawn_delay`, `no_pop_within` (minimum distance from every anchor), `body_seconds`.

A creature with `return_after: -1.0` (see `prism.creature-kit`) never walks home by itself: the spawner makes a new one.

## What the game does
- Put a `SpawnAnchor` on whoever the world is built around (the player). Put `Presence { kind }` on things that scare or attract (fire, people). Anchors count as `people`.
- In Gobo: `spawns::regions(path)`, `spawns::rules(path)`, `spawns::ready()`, `spawns::set_condition(name, on)`, `spawns::set_factor(zone, f)`, `spawns::summon(rule, x, z)` (a pinned one), `spawns::died(entity)`, `spawns::zone_of(entity)`, `spawns::alive(rule)`; `regions::zone(x, z)`, `regions::name`, `regions::near(x, z, feature, within)`.
- Import `pkg::prism_spawns::director` once: it makes what the director asks for, so the package never needs the game's spawning code.

The director keeps populations up inside a 160 m window around the anchors, removes creatures beyond 230 m, and removes bodies after `body_seconds` once nobody is within 25 m. It is plain Rust (`director.rs`) and tested without Bevy.

Game-specific rules (hunting calms a zone, grades) stay in the game and only call `set_factor`.

Log what it makes with `RUST_LOG=prism_spawns=debug`.
