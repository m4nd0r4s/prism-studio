# Changelog

## 0.1.0
- First version: the rules of a seal (`lang`: heat, power, load/count, stability, circles, saturation, callus, Heat), the recogniser that reads strokes into a seal with the quality of each part, the seal text format and `Scribed` (a seal kept with how well it was drawn), the English reader, misreading on failure, the `runes` Gobo module, `RunePad`, and the Gobo enums of `seals.gobo`.
- The 19-seal self-test of the vault is the package test: 19 of 19 clean, 93% with a light tremor of the hand; the engine numbers of the nine examples and six objects match `lingua.js`.

## Unreleased
- `runes::field` (one item of a seal's text), `runes::rune_ids` (the runes a seal is written with, `kind:id`), `runes::glyph` (the drawing of a rune, or of a wick, as pad text fitted to -1..1), `runes::pad_stroke` (one stroke of the pad, to colour it by the part it was read as).
- `runes::link_count`, `runes::link_kind`, `runes::link_seal` (the seals chained to a seal: on its end, on a hit, on a drop), `runes::number_output` (what two, three, split and leap multiply the power by) and `runes::candles` (how many candles a number lights).
- The recogniser reads orbit (a small ellipse with a dot, in the path zone), split, leap, the fading rhythm, the delay and the knot; `recognise_link`, `chain_join`, `runes::pad_link` and `runes::chain_join` link seals drawn one to a pad. New parts: `number`, `delay`, `knot`. `exportar-moldes.js` also writes `tests/fixtures/extras.json` (12 seals with the new marks); the orbit glyph was redrawn compact so it fits the path zone, and the delay is drawn as dots.
