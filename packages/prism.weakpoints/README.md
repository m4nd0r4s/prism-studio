# Weak points

Weak points, critical hits and knowing a creature, as data. A creature says where it is weak, when it opens, what its nature fears or resists, and what the player learns by hitting it; the game says what happened.

A **runtime** package (`crate/`, Rust) with a Gobo module `weakpoints` and a Gobo library `judge`. The data is the `anatomy` section of a creature asset (`type: "Creature"`, the same file `prism.harvest` reads its `carcass` from):

```ron
( version: 1, type: "Creature", values: ( anatomy: (
    species: "moss_boar", name: "Moss Boar", earned: 1.75,
    points: [ ( id: "head", name: "head", side: Front, opening: "head_low", at: (0.0, 0.9, 1.2) ) ],
    openings: [ ( id: "head_low", seconds: 1.0, after: "a charge ends" ) ],
    nature: [ ( kind: "fire", scale: 1.5, word: "weak" ), ( kind: "impact", scale: 0.75, word: "resists" ) ],
    facets: [ ( id: "body", name: "Body", steps: [ ( at: 10, reveals: "side", text: "Its weak points are at the front." ),
                                                  ( at: 100, reveals: "bigger", text: "Hits there hurt more.", crit: 2.0 ) ] ) ],
) ) )
```

* **Points** are on a `side` (`Front`, `Flank`, `Back`, `Any`, seen from the creature) and count only while their `opening` is on. `hidden` ones are secrets.
* A point can be **made** (`made_by: ( kind: "impact", hits: 3, within: 2.0 )`): it does not exist until that many blows of that kind land in a row on its side (`weakpoints::chain`, called by `judge::judge`); then its `opening` is on for the time the data says.
* **Openings** are started by the creature's own script, when its animation or its attack reaches the moment: `weakpoints::open(e, "head_low")`.
* **Nature** is a factor per kind of damage and a small word for the number.
* **Facets** grow with their own experience (`weakpoints::learn(e, "body")` on every critical hit). A step at `at` reveals a name (`reveals`) the game can ask with `knows`, gives a text for a toast, and may raise the earned critical hit (`crit`).

```gobo
use weakpoints
use pkg::prism_weakpoints::judge

weakpoints::attach(self.entity, "data/creatures/boar.data.ron")        // once
weakpoints::open(self.entity, "head_low")                              // the creature is open now
let verdict = judge::judge(self.entity, "fire", facing, to_attacker, luck, 1.5)   // verdict.crit, .scale, .point, .word
let step = weakpoints::learn(self.entity, "body")                      // text of a step just learned, or ""
weakpoints::dump_lore()  weakpoints::restore_lore(text)                // what the player knows, for a save
```

The game draws what it wants from `point_at`, `point_ready` and `knows` (a glow, an outline, a note in a book), and shows the numbers.
`cargo test` in the crate checks `scripts/host.goboi`; `UPDATE_GOBOI=1 cargo test` rewrites it.
