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
* `moves`: each has an `id`, a `kind` (`Charge`, `Slam`, `Swipe`), a `warn` (`Lane`, `Circle`, `Cone` and its seconds), `windup` beats (wait, face, pose, cues, `opens` a weak point), `run` (for a charge), `strike` (`reach`, `ahead`, `damage` as a factor, `push`, `push_away`, `knocks_down`, `slow`, `stamina`), `after_hit`, `after_block`, `recover`. Play one with `moves::run(entity, "id")`.

The file is checked when it loads (`creaturekit::attach`); `cargo test` in `crate/` reads the samples.

## What the game adds

The kit says what happened; the game reacts to the events `Loaded`, `Cue`, `Warned`, `Blow`, `Died`, `Returned` and to the `Watch` resource (who the creatures look for). Grades, what a death drops, how a warning is drawn, class effects and the like stay in the game (see Pavio: `scripts/creatures/rules.gobo`, `afflicted.gobo`, `risen.gobo`, `ground.gobo`). The ground: a system `after: [steer], before: [place]` can push the creature back (walls, slopes).

## Known limits

The `Cone` warning is drawn as a circle. Stun is `slow` for now.
