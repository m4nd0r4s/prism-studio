# prism.smithing

A bar of metal worked by hand: the sim behind a forge, with no screen of its own.

- `bar`: `84 x 16` pieces of metal that keep their volume. Hammer faces (flat, cross-peen, straight-peen), blows on the edge, the punch, the horn, heat and cooling, quenching, tempering, the grinding stone. No dice: the same blows give the same piece.
- `judge`: `measure(&Bar)` gives length, weight, balance, edge, firmness, cracks, five notes and a quality from 0 to 1; `grade` names it (Crude, Plain, Fine, Masterwork).
- `wood`, `fit`, `repair`, `skill`: a haft carved by hand, the head mounted on it (eye or tang) and tried on a dummy, a worn piece mended at the fire, and the smith's level and body as help that never blocks.
- `draw`: the bar on a `prism_sheets::Sheet`, from above and from the side, coloured by heat, with the dotted outline of the piece to reach.
- `Forge` (resource) and the Gobo module `smith` (`length`, `weight`, `quality`, `grade`, `hottest`, `heat_word`).

A game shows a sheet, turns pointer and keys into `Forge::step`, `Bar::hit`/`hit_edge`/`punch`/`bend`/`quench`/`grind`, and asks `measure` at the end.
The numbers come from the vault spike `Oficina do ferreiro` (`ferro.js`); `crate/src/tests.rs` ports its checks.

Needs: `prism.sheets`.
