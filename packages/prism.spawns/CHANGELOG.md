# Changelog

## Unreleased
- `spawns::adopt(e, rule, x, z)`: a creature made by hand (the debug panel, a test zoo) joins the director: it counts for its rule, has the zone and ring of the place it stands in, stays while the player is away and is replaced after the rule's delay when it falls (`spawns::died`). False when the rule is not loaded (then `spawns::label` still names it).
- `spawns::label(e, rule)`: counts a creature made by hand (a test zoo, the debug panel) as one of that rule, so `rule_of` names it and drops and quests tied to the rule work on it. The director does not know it, nothing is made again when it falls.
- Rings of difficulty: `rings` in the region map (a centre place and steps with `from` metres, `level_bonus`, `drop` and tier `weights`), a `tier` on a rule (read from `kit.appetite.cleverness` when empty) that decides how thick the creature stands in each ring, `spawns::ring_of`, `regions::ring`, `ring_count`, `ring_name`, `ring_level_bonus`, `ring_drop`, `centre_distance`, and the Gobo module `rings` (`level_bonus`, `drop_factor`, `outward`). Distance is in a straight line.

## 0.1.0
- First version: region map asset, spawn rules in the creature data, the director (zones, places, density, packs, conditions, avoid, respawn, minimum distance, max alive), Gobo modules `spawns` and `regions`.
