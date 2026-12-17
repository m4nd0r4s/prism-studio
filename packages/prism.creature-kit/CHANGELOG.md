# Changelog

## Unreleased
- Stomach: what a creature takes goes into a stomach (`stomach` days, per species) and is digested (`digest` days a second) into experience; a level costs `grade_cost` times more for each tier crossed. Hungry, full and digesting change how it moves and how soon it is angry (`Stomach`, `appetite::withdrawing`), and a creature holding enough to cross a tier goes to a `refuge` the game names (`moves::withdraw`).
- Appetite: the `appetite` data section, `Appetite`, `Fed` and `Grew` (`scripts/appetite.gobo`): a creature that takes life grows level by level and crosses to a new tier after `max_level`.
- `stats.return_after` below 0: the creature never comes back by itself (a spawner takes the body away and makes a new one).

## 0.1.0
- First version: the `kit` section of a creature asset (stats, body, senses, roam, moves), the Gobo pieces `Creature`, `Mover`, `Pose`, `Senses`, `Afflictions`, the library `moves` and the dispatcher `brain::live`.
