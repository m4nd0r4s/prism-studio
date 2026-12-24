# prism.residents

The people who live in a place and what their day is. Generic: it knows people, named places and hours, not blacksmiths or a city. The game gives it one JSON book (Pavio: `assets/data/residents.json`).

## The book

`Book::load` reads it; `Book::check` refuses a book that does not hang together (a repeated id, a place that is not in the book, a day that does not start at hour 0 or does not go forward, a post in a house, a passing resident with nowhere to come in, a leg that leaves from a house).

- **Places**: `id`, `name`, `at` (x, z), `heading`, `indoors` (a house: whoever is there is out of sight and not met).
- **A resident**: `id`, `name`, `job`, `age`, `lines` (what they say), `post` (where they work: the place a game anchors its things to, never indoors), `rest` (where a hurt one rests; the first house of the day when empty), `enters` and `days` for a passing one, and the **day**: legs `from` an hour (0 to 24) `at` a place `doing` something (`seated`, `leaves`). The day goes round. A leg at the place `gone` is not being in the world; a leg that `leaves` ends with the resident gone once they have walked to its place.

## States (kept in the game's save as `resident.<id>.state`)

*normal* (the plan), *hurt* (the whole day at the resting place), *away* (not in the world: a family that vanished) and *passing* (a resident with `days: {every, is}`: in the world on the days where `day % every == is`; `call(id, day)` makes a day one of them).

## Who is where, near and together

`here(store, id, day, hour)` says the place, the spot, the heading and what they are doing, or nothing when they are not in the world. `near` (within some metres by the plan), `together` (in the same place) and `meetings` (who is in one place at one hour, outdoors only, two or more) answer from the plan, so another system (a rumour told between two people at the tavern) need not wait for bodies to walk.

The crate moves nobody: the game's people walk to what `here` says (Pavio: `src/crowd.rs`, on `prism.walkmap`).

## Gobo module `residents`

The book (`ids`, `name`, `job`, `age`, `post`, `post_id`, `places`, `place_*`, `enters`, `line`, `line_count`), the states (`state`, `set_state`, `call`, `dismiss`), the plan (`present`, `place_of`, `doing_of`, `indoors_of`, `x_of`, `z_of`, `mode_of`, `day_lines`, `describe`) and who meets whom (`together`, `near`, `meetings`). See `scripts/host.goboi`.

## Studio

The **Moradores** panel lists the residents of the project, the day of each in words and, at an hour you choose, where everybody is, who is together and what a state does (hurt, away, call the peddler). `PRISM_STUDIO_CHECK_ONLY=residents` is its scripted check.

Tests: `cargo test -p prism_residents` (the rules, with a plain map for a save).
