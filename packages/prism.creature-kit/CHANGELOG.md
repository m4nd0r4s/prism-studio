# Changelog

## Unreleased
- States: a creature that grows is in a state, Normal, Hungry or Fed (`CreatureState`; ProtectingChildren and InBand are declared, nothing sets them yet), set from the stomach. The `appetite.states` data gives each state, and the substates inside it (`subs`, each with a `when`: `Starving`, `Stuffed`, `Crossing`, `Wounded`), a manner: `pace`, `temper`, `range`, `chase`, `stay`, `reach` (factors), a `style` the species reads (`appetite::style`, `appetite::styled`) and a `behaviour` (`Withdraw`: hide deep in the zone and digest; `Flee`: run instead of fighting). A creature that grows needs its own `hungry` or `fed` (checked when the data loads). Holding a whole tier is a substate of Fed that withdraws unless the data says otherwise. The old `Stomach` enum and `hungry_pace`, `full_pace`... are gone.
- The stomach and digestion grow with the level and the tier (`stomach_per_level`, `stomach_grade`, `digest_per_level`, `digest_grade`), so a high creature can still climb. A meal that does not fit is only taken in part: `Appetite.left` is what stays over (the game leaves it on the ground).
- A creature that eats drops walks to a drop of life that has lain `lure_after` seconds within `lure_range` metres (the game sets `Appetite.lure`; `moves::go_to`).
- Stomach: what a creature takes goes into a stomach (`stomach` days, per species) and is digested (`digest` days a second) into experience; a level costs `grade_cost` times more for each tier crossed. Hungry, full and digesting change how it moves and how soon it is angry (`Stomach`, `appetite::withdrawing`), and a creature holding enough to cross a tier goes to a `refuge` the game names (`moves::withdraw`).
- Appetite: the `appetite` data section, `Appetite`, `Fed` and `Grew` (`scripts/appetite.gobo`): a creature that takes life grows level by level and crosses to a new tier after `max_level`.
- `stats.return_after` below 0: the creature never comes back by itself (a spawner takes the body away and makes a new one).

## 0.1.0
- First version: the `kit` section of a creature asset (stats, body, senses, roam, moves), the Gobo pieces `Creature`, `Mover`, `Pose`, `Senses`, `Afflictions`, the library `moves` and the dispatcher `brain::live`.
