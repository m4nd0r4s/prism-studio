# prism.secrets

Things a game hides, and how a player comes to know them. Generic: it knows secrets with a place, clues and three states, not tunnels or taverns. The game gives it one JSON book and says what a `kind` is.

## The book

`Book::load` reads one JSON (Pavio: `assets/data/secrets.json`); `Book::check` refuses a book that does not hang together (a repeated id, a name that is not in the book, a clue the crate does not know, a rumour circle smaller than the reach, a secret that nobody can ever come to know).

A secret has: an `id`, a `name`, a free `kind` word, the spot `at` (x, z), the circle of a `rumour` (40 m), the `reach` to look at it (3 m) and the `seconds` it takes (2), the free words `art` / `found_art` the game reads to draw the small thing, `sign` (what one sees there) and `found` (what looking shows), its `clues`, what it `reveals`, what it `needs` found first, and `data`, a free object for the game (the far end of a tunnel, the master, the price).

## Three states

*Unknown* (0), *rumour* (1: a faded mark that says "maybe here", somewhere in the circle and never on the spot) and *found* (2: the place is known). They live in the game's save as `secret.<id>`, and the order of the finds as `secret.<id>.n`.

## Clues

A clue puts an unknown secret in rumour: `said` (`hear(text)` matches the words), `seen` (`see(x, z)`: a small thing at a spot, within its reach), `sheet` (a sheet lists the mark: `sheet(listed)`), `craft` (`craft(trade, rank)`). A clue can wait for other secrets (`needs`), and carries a free `when` word the game checks (a plate read, the dark). **Looking closely** (`look(x, z)`) at the spot of a rumour finds it; without a rumour there is nothing to look at. A find `reveals` the next ones: each find gives the clue to the next.

## Gobo module `secrets`

Reading the book (`ids`, `ids_of`, `name`, `kind`, `at_x`, `at_z`, `rumour_x`, `rumour_z`, `field`, `clue_*`, `clue_lines`), the states (`state`, `set_state`, `order`, `open`, `found_count`, `rumour_count`), the clues (`hear`, `craft`, `sheet`, `see`, `sign_at`) and looking (`at_hand`, `look`, `find`, `revealed`, `near`). See `scripts/host.goboi`.

The game draws the small things, takes the player there and decides what a find gives: Pavio's `scripts/world/hidden.gobo` and `src/veil.rs`.

## Studio

The **Segredos** panel lists the secrets of the project, their clues in words, what each find points to and the order a player can know them in, and lets a designer play it through on a sandbox save (*Try* a clue, *Look*, *Find*). `PRISM_STUDIO_CHECK_ONLY=secrets` is its scripted check.

Tests: `cargo test -p prism_secrets` (the rules, with a plain map for a save).
