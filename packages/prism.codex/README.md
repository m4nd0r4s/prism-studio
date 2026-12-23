# prism.codex

What a player has come to know, as a catalogue. Generic: it knows kinds of things with entries, states and a price for being written down, not recipes or maps. The game gives it one JSON book and fills the catalogue as the player meets things.

## The book

`Book::load` reads one JSON (Pavio: `assets/data/codex.json`): `daily_cap` (the most days of life the keeper pays in one game day) and `kinds`: an `id`, a `name` (the chapter), `pay` (days of life for each new entry of the kind) and `registers` (false: the keeper only keeps these, they are never written down for pay: pages that are bought). `Book::check` refuses a book that does not hang together.

## Entries and states

An entry (`kind`, `id`) has a title, an origin ("found in the far ruin"), facts (lines), a free text the game reads (`extra`, `data` in the JSON and the crate; `data` is a keyword in Gobo) (a sheet's places, to draw a thumbnail), whether the thing is still **held** (a lost sheet stays on the page, greyed) and whether it was **bought** (a bought page pays nothing when registered). Four states, never going down: *heard of* (0), *seen* (1), *had* (2), *registered* (3). `note(kind, id, title, origin, state)` makes or raises one. They live in the game's save under `codex.*`.

## Registering

`register(today)` writes down every entry that is *had* and not yet registered, kind by kind in the order of the book and entry by entry in the order they were noted, and pays what the book says, **whole entries only**: an entry that does not fit in what is left of the day's ceiling stays for tomorrow (`left_today`). Each thing pays once; a bought entry registers and pays nothing. The crate does not move life: the game pays the days it is told.

## Gobo module `codex`

`kinds`, `ids`, `count`, `title`, `state`, `origin`, `facts`, `extra`, `held`, `bought`, `note`, `fact_add`, `set_facts`, `set_extra`, `hold`, `set_bought`, `pending`, `pending_pay`, `left_today`, `register`, `registered`, `unregistered`, `forget`. See `scripts/host.goboi`.

Tests: `cargo test -p prism_codex`. Studio: `PRISM_STUDIO_CHECK_ONLY=codex` (the rules on the fixture project).
