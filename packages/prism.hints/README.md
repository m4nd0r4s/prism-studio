# prism.hints

Teaches the keys of a game as the player meets things. A prompt shows once, the first time a system appears (a small card with the real keys), stays until the action is done or a few seconds pass, and is saved as learned in the profile. A small key card in a corner lists the few keys that matter now, and a help screen lists only the keys already met, grouped, with the rest as `???`.

The keys are never typed text: a game says where each key comes from (`input::bindings(Action::X)` of its input map), so a rebound key changes the prompt, the card and the help with it, and a gamepad shows the pad buttons.

A runtime package: a Rust host module `hintbook` holds the rows, what was met, the queue and the timers; `scripts/hints.gobo` saves it in the profile and draws it with the UI of the game.

## Use

Once, when the game starts, say which keys there are (a topic is what is taught together):

```gobo
use pkg::prism_hints::hints

hints::reload()                                  // reads what the profile met
hints::one("bag", "Bag", "open the bag", input::bindings(Action::Bag))        // a topic of one row: id, help group, text, keys
hints::row("bag_use", "bag_keys", "use the item", input::bindings(Action::BagUse))   // more rows of a topic
hints::one("camera", "Moving", "turn the camera", hints::join(input::bindings(Action::TurnLeft), input::bindings(Action::TurnRight)))
hints::alias("eat", "belt", input::bindings(Action::Belt1))    // a name for texts (`<eat>`), no line of its own
hints::manual("pickup")                          // its key does something else too: only `done` ends it
```

Where the game meets something for the first time, and every frame:

```gobo
hints::teach("bag")          // queued behind a prompt that is showing; once per profile
hints::teach_now("attack")   // before the ones that wait (a fight cannot wait)
hints::done("bag")           // the action was done: the prompt goes away, the topic counts as met
hints::tick(dt)              // every frame (a key of a waiting topic pressed early marks it met, with no prompt)
hints::draw_prompt(slot)     // the prompt in a slot of the UI
hints::draw_card(slot, ["move", "talk", "bag"])   // the keys that matter now, only the met ones, at most five
hints::draw_help(slot, "The keys you know")       // everything met, grouped; the rest `???`
```

A key can have another name, for a game that is not in English: `hints::rename("LMB", "Botão esquerdo")`. The binding `"say:Mouse"` is a cap with that text, for what is not a key.

Text of the game that names a key says `<bag>` and `hints::expand(text)` writes the key the map has now; `hints::key("bag")` and `hints::keys_of(bindings)` give the keys as text, `hints::first_key(bindings)` a short label for a slot (`LMB`, `1`). `hints::card_on()` and `hints::set_card(bool)` are the player's setting for the card (kept in the profile as `prefs.hints_card`), `hints::set_hold(seconds)` how long a prompt waits (9 by default), `hints::forget()` makes every prompt come again.

## Look

The package draws with classes of the game's style file (a game chooses the look): `hint_prompt`, `hint_row`, `hint_caps`, `hint_cap`, `hint_cap_text`, `hint_text`, `hint_card`, `hint_group`, `hint_dim`, `hint_help`, `hint_columns`, `hint_column`. The slots are the game's: a node for the prompt (centred near the top), one for the card (a corner) and one for the help screen.

## Pavio's use

`scripts/hero/teach.gobo` defines the rows and decides when each topic comes up; `scripts/screens/city.gobo` draws the slots and the settings switch.

## Tests

`cargo test --release -p prism_hints` from a project that uses it (the crate is not in the Studio workspace), with `UPDATE_GOBOI=1` to write `scripts/host.goboi` again after a change to the host module.
