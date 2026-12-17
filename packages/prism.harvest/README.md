# Harvest

Opening a body. What a creature gives is data: the parts, where to cut each one on a body view, and what each part is like after a given kind of death. The game tells how the creature was hurt and lets the player cut; the package keeps the state of every part.

A **runtime** package (`crate/`, Rust) with a Gobo module `harvest`. The data is the `carcass` section of a creature asset (`type: "Creature"`, the same file `prism.weakpoints` reads its `anatomy` section from):

```ron
( version: 1, type: "Creature", values: ( carcass: (
    stay: 180.0,
    states: [ ( id: "burnt", word: "Burnt", worth: 0.3 ), ( id: "damaged", word: "Damaged", worth: 0.5 ), ( id: "lost", word: "Lost", worth: 0.0 ) ],
    parts: [
        ( id: "hide", item: "Moss Boar hide", spot: (0.5, 0.4), seconds: 1.3, sweet: 0.24,
          rules: [ ( tag: "killed:head", at_least: 1, state: "whole" ), ( tag: "fire", at_least: 1, state: "burnt" ) ] ),
    ],
) ) )
```

A rule counts a `tag`: `wound` tells a kind of damage ("fire", "cut", "impact"), `settle` adds `killed:<point>` for the weak point of the last blow. The first rule of a part that matches sets its state; none matching, the part is `whole`.

```gobo
use harvest

harvest::attach(self.entity, "data/creatures/boar.data.ron")   // once
harvest::wound(self.entity, "fire", "")                        // every blow: kind of damage, weak point hit ("" if none)
harvest::settle(self.entity)                                   // when it falls
// then, to open it:
for i in math::range(harvest::part_count(e)) { harvest::part_label(e, i)  harvest::part_x(e, i)  harvest::part_y(e, i) }
let got = harvest::cut(e, i, good)    // "Burnt Moss Boar hide"; a bad cut leaves the part Damaged (unless it was worse); "" for nothing
harvest::reset(e)                     // the creature came back
```

The game draws the body view, makes the player cut, and keeps what comes off (a bag, an inventory): the package only says what it is.
`cargo test` in the crate checks `scripts/host.goboi`; `UPDATE_GOBOI=1 cargo test` rewrites it.
