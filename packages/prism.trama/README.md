# prism.trama

What a town knows, who told it, and how it gets told wrong. A deed becomes a **fact** (who, what, where, when, who saw it, why). The people who saw it believe it exactly. Everybody else only hears it, from somebody, and a telling errs now and then. The game reads what each person believes and acts on it: a name moves, a price moves, somebody has something to say.

Needs nothing from other packages. The game reports the deeds and the people's positions; the package keeps the facts, spreads them and answers.

## What you give it
One JSON book (`trama.json` in the game):
- `error` (the share of tellings that err), `reach` (metres a deed is seen from), `earshot` (metres people hear each other), `seed`.
- `people`: id, name, voice (`dry`, `kind`, `sly`), trade (the trade whose name a belief moves), `keeper` for the one who keeps the truth.
- `kinds` (the deeds): `heralds` (who gets the news when the player brings it home), `owners` (who really did it, when it is not the player), `bad`, `archive` (the keeper writes it down), `effect` (a name moves by one, up or down), `numbers`/`notes`/`owners` (what may change in a telling) and the lines, two or more per voice, with `{count}`, `{note}`, `{owner}`.
- `hearsay`: how each voice says "they say".
- `patterns`: what the chronicler looks for. `signs`: what the town shows at each level of pressure, one line per tag.

`Book::check` refuses a book that cannot be spoken (a line with a missing `{count}`, a trailing `.`, a bad deed that names an owner).

## The rules (plain Rust, tested without Bevy)
- A telling errs about `error` of the time in one of three ways: **number**, **owner** or **note**. A bad deed never changes owner: the town never names the wrong culprit.
- Whoever saw a deed has it exact. A second telling can mend a wrong one: there is always a way to the truth (the keeper's Archive).
- People tell each other when they stand in the same place or within `earshot`; one telling per pair per fact; the same day rolls the same dice.
- `says` picks what a person most wants to bring up and never the same twice in a row.
- The chronicler finds at most one story a day.
- Signs follow a number (the pressure of the wilds): calm, uneasy, cornered, each with its tags.

## What the game does
- Gobo module `trama`: `record(spec, count, day, hour, witnesses)` (`spec`: `kind|actor|what|place|cause|note|trade`), `report`, `spread`, `thinks`, `truth_lines`, `differs_lines`, `says`, `opinion`, `take_effects`, `chronicle`, `sign`, `sign_lines`, `archive_lines`, `forget`, and the test helpers (`set_error`, `tell`, `find`).
- Insert `Book` (`Book::load(json)`) as a resource; the facts live in the save (`GoboSave`).
- Save keys: `trama.facts`, `trama.n`, `trama.b.<person>`, `trama.unreported`, `trama.effects`, `trama.approach`, `trama.said.<person>`, `trama.told`.
- Resources and components stay plain data; a Gobo call passes at most four strings or lists, so a fact travels as one spec string.

## Tests
`cargo test -p prism_trama` (16 tests, including that `scripts/host.goboi` is current: `UPDATE_GOBOI=1` regenerates it).
