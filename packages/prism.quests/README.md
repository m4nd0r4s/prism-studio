# Quests

A quest is a data asset. It has a title and steps, and one quest runs at a time.

```ron
( version: 1, type: "Quest", values: (
    title: "The beast in the fields",
    steps: [
        ( text: "Talk to someone", hint: "Press E", goal: "talk", place: "someone", says: "A boar came down to the fields." ),
        ( text: "Strike the boar", goal: "strike", count: 3, place: "boar" ),
        ( text: "Defeat it", goal: "defeat", place: "boar", shortcut: true, reward: 5 ),
    ],
) )
```

`goal` and `place` are names the game chooses. A step ends when its `goal` was told `count` times. The goal of a `shortcut` step counts even before its turn and ends the steps before it.

```gobo
quests::begin("data/quests/hunt.data.ron", save::get_int("quest", 0))
if quests::tell("strike") { save::set_int("quest", quests::step()) }
quests::title()  quests::text()  quests::hint()     // for the screen
quests::place()                                     // where to go: the game turns it into a point
```

`says` and `reward` belong to the step going on: ask for them before `tell`.
