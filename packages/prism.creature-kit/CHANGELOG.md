# Changelog

## Unreleased
- Appetite: the `appetite` data section, `Appetite`, `Fed` and `Grew` (`scripts/appetite.gobo`): a creature that takes life grows level by level and crosses to a new tier after `max_level`.
- `stats.return_after` below 0: the creature never comes back by itself (a spawner takes the body away and makes a new one).

## 0.1.0
- First version: the `kit` section of a creature asset (stats, body, senses, roam, moves), the Gobo pieces `Creature`, `Mover`, `Pose`, `Senses`, `Afflictions`, the library `moves` and the dispatcher `brain::live`.
