# Creature kit

Creatures built from small pieces. A species is a few lines of Gobo (what it does when it fights, what it does when it is calm) and a data file (what it is: health, senses, moves). Everything a creature has in common lives here.

A **runtime** package (`crate/`, Rust, the `creaturekit` host module that reads the data; `scripts/`, Gobo). It uses `prism.weakpoints`: a move can open a weak point by name.

## The pieces

Components, added through `@behaviour(requires: [...])`:

| Piece | What it is |
|---|---|
| `Creature` | health, level, `Mood` (`Calm`, `Angry`, `Scared`, `Dead`, `Ally`), `hurt`, `fraction` |
| `Mover` | heading, speed, turning, walk/run: `steer` moves it, `place` puts it on the ground |
| `Pose` | the poses the body shows (`head_down`, `rear`, `twist`, `scrape`, `haste`...) for a puppet to read |
| `Senses` | territory, crowding, who the creature sees: `Quarry` (put it on whatever creatures hunt) |
| `Roam` | wandering around home, and giving up the chase |
| `Afflictions` | slowed, provoked, marked: `tempo_of` says how fast its moves go |
| `Hampered` | silenced (no `Call` move) and weakened (less damage), laid on a creature by the game when needed |

Scripts: `core` (the pieces, events, helpers), `systems` (steer, sense, place, suffer), `moves` (play a move from data, plus `close_in`, `circle_around`, `rest`, `graze`, `flee`, `fall`...), `brain` (the trait `Brain` and the loop that drives it).

## A species

```gobo
@behaviour(requires: [Transform, Creature, Mover, Pose, Senses, Roam, Afflictions])
struct MossBoar {}

impl Brain for MossBoar {
    coro fight(self) { ... moves::run(self.entity, "charge") ... }
    coro roam(self) { moves::graze(self.entity) }
}
impl MossBoar {
    @on(start) fn begin(var self) { creaturekit::attach(self.entity, "data/creatures/moss_boar.data.ron") }
    @on(run) coro live(var self) { brain::live(self, self.entity) }
}
```

`brain::live` switches on the mood: `fight` while `Angry`, `roam` while `Calm`; flees, falls and returns by itself.

## The data

The `kit` section of a creature asset (`type: "Creature"`):

* `stats`: `health`, `damage`, `level`, `rank` (the game reads it), `return_after` (seconds a fallen creature lies before it stands up at home; **negative: never**, for creatures that `prism.spawns` makes and removes), `return_unseen`, `burn_rate`.
* `body`, `senses`, `roam`: the numbers of the pieces.
* `reacts`: what kinds of damage do besides hurting (`fire`: `burn`, `flee`, `opens`, `withers`).
* `look`: what a body of a given grade looks like (a list, one entry per grade name, `from: "Gold"` and up: the entry stands for that grade until a later entry takes over): `scale` (a factor on the body) and `marks`, pieces put on a bone of the rig (`id`, `bone`, `shape` cone/ball/block, `at`, `tilt`, `size`, `colour`, `lit`). A mark with a `part` and a `point` is a piece that breaks off when a blow lands on that weak point. The kit only reads and checks this data; the game draws the marks (Pavio: the host module `beastlook` and `scripts/creatures/kit/look.gobo`).
* `moves`: each has an `id`, a `kind` (`Charge`, `Slam`, `Swipe`), a `warn` (`Lane`, `Circle`, `Cone` and its seconds), `windup` beats (wait, face, pose, cues, `opens` a weak point), `run` (for a charge), `strike` (`reach`, `ahead`, `damage` as a factor, `push`, `push_away`, `knocks_down`, `slow`, `stamina`), `after_hit`, `after_block`, `recover`. Play one with `moves::run(entity, "id")`.

The file is checked when it loads (`creaturekit::attach`); `cargo test` in `crate/` reads the samples.

## Growing from what it takes

`scripts/appetite.gobo`: the `Appetite` component, the event `Fed { days, notable }` (the game sends it to a creature: it took life from the quarry, from a kill, from a drop on the ground...) and `Grew { level, crossed }`. A creature whose data has an `appetite` section (`greed` above 0, `per_level`, `dearer`, `max_level`, `stronger`, `bigger`, `eats_drops`, `reach`) adds `days * greed` to its experience and goes up one level for each meal that fills the next level's cost; health and damage grow by `stronger`. After `max_level` it starts again at level 1 and `Grew.crossed` is true: what a tier is (a grade) is the game's. The kit never eats a drop itself: the game does (Pavio: `creatures/kit/rules.gobo`). A game can steer the crossing with `Appetite.rise` (set it every frame): below 0 the creature is held at the top of its tier until the game clears it (a feat the next tier asks), above 0 the crossing gains that many extra tiers (a skipped grade). Pavio's `creatures/kit/climb.gobo` does both, and sets health and damage from a grade table instead of `stronger`.

## What the game adds

* **Errands:** `moves::send(creature, kind, target, has_target, place, seconds, pace, bite, reach, tag)` sends a calm creature to a place or a creature (`Go`: walks there, stays a moment and says it `arrived`), after a creature (`Hunt`: closes in and bites, `Bitten { by, damage }` goes to the bitten one) or away from one (`Bolt`). The creature needs the `Errand` component (`@behaviour(requires: [..., Errand])`); `tag` is a number the sender chooses to say what it was for. `prism.ecology` uses them.

The kit says what happened; the game reacts to the events `Loaded`, `Cue`, `Warned`, `Blow`, `Bitten`, `Died`, `Returned` and to the `Watch` resource (who the creatures look for). Grades, what a death drops, how a warning is drawn, class effects and the like stay in the game (see Pavio: `scripts/creatures/rules.gobo`, `afflicted.gobo`, `risen.gobo`, `ground.gobo`). The ground: a system `after: [steer], before: [place]` can push the creature back (walls, slopes).

## Known limits

The `Cone` warning is drawn as a circle. Stun is `slow` for now.

## States

A creature that grows is in a state set from its stomach: Normal, Hungry (nearly empty), Fed (full, or holding a whole tier). `appetite.states` has a manner for each and, inside, substates with a trigger:

```ron
appetite: ( greed: 1.0, stomach: 8.0, digest: 0.012,
    states: (
        hungry: ( pace: 1.35, range: 1.5, style: "ravenous", subs: [ ( id: "starving", when: Starving, style: "frenzy" ) ] ),
        fed: ( pace: 0.7, style: "heavy", subs: [ ( id: "digesting", when: Crossing, behaviour: Withdraw ), ( id: "stuffed", when: Stuffed, style: "sluggish" ) ] ),
    ),
),
```

Numbers are factors on `body`, `roam` and `senses`; `style` is read by the species (`appetite::styled(entity, "heavy")`); `behaviour` is `Withdraw` (hide deep in its zone) or `Flee`. A creature that grows needs its own `hungry` or `fed`. The stomach and digestion grow with level and tier (`stomach_per_level`, `stomach_grade`, `digest_per_level`, `digest_grade`).
