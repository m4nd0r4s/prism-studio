# prism.ecology

The food chain of a living world: who eats whom, who runs from whom, and what a plant is worth after it has been eaten. It works while nobody looks (far from the player, in a few numbers) and for real when somebody does (the creatures walk, bite and run).

Needs `prism.creature-kit` (the creatures, their stomach) and `prism.spawns` (where they are made and who is alive).

## What you give it
**A diet**, the `diet:` section of a creature's `.data.ron` (next to `spawn` and `kit`; the id of the species is the name of the file):
- `grazes: ["fungoon"]` plants it eats (best first), `prey: ["honey_slug"]` the species it hunts, `fears: ["moss_boar", "fire"]` (species or kinds of `Presence`), `scare` metres.
- `drinks: (below: 0.6, sip: 0.4, every: 30.0, hurt: 0.5)` a leech: drinks from whoever has less than that share of health left.
- `patches: [(kind: "garden", when: "night", reach: 90.0, bite: 0.3, every: 240.0)]` something of the game it eats (the game offers patches of that kind).
- `carrion: true` eats what other beasts leave of a kill. `steals: true` only takes life from the player: the ecology leaves it alone.
- `range`, `hunts_below` (only with a stomach emptier than this share), `kill_every` (seconds between two kills), `meal` (the share of the prey's life that goes into the stomach), `settle` (seconds seen before it first eats).
- `chase` and `bite` (shares of its walk and of its damage): a species that has them hunts for real near the player.
- `floor: 2`: the fewest of the species the wood keeps. When a kill takes one, one is born out of sight (`spawns::summon`).

**A plant**, the `plant:` section of a creature that is a plant too: `(life: 3.0, max: 3.0, regrow: 0.0004, rain: 3.0, bite: 0.6)`: days of life it holds, the most care can raise it to, days it grows back per second (more in the rain), what one graze takes. Garden crops use the same `Pool` (see `Pool` in Rust): the harvest grade is the life it holds against `max`.

## What the game does
- `ecology::diets("data/creatures/x.data.ron")` for each species; `ecology::set_condition("night", on)`; `ecology::patch(id, kind, x, z, life)` and `ecology::clear_patches(kind)` for what the game offers to eat.
- Answer three events (`pkg::prism_ecology::eating`): `Eaten { by, meal }` (the prey falls, far from the player), `Bitten` (a kit event: a bite hurts), `Devoured { prey, meal }` (to the hunter: put the life into its stomach, leave the rest with `ecology::remains`, `ecology::killed`), and `Raided { patch, days }` (take the life from the game's patch).
- The package knows nothing of life or drops: the game says what a meal is worth.
- Testing: `ecology::warp(90.0)` makes the ecology's clock run fast (a day in 24 s), `ecology::report()` says what happened, `ecology::set_near(metres)` moves the line between "far" (resolved in numbers) and "near" (played).

## How it works
Every second the creatures are offered (`ecology::offer`: stomach, health, free) and the rules (`world.rs`, plain Rust, tested without Bevy) answer: eat, hunt, graze, sip, patch, carrion, go, bolt, born. Far from every player a hunter that caught its prey eats it (at most one kill per `kill_every`); near, it is sent after it with the kit's `Errand` and bites for real. A species never goes under its `floor`.
