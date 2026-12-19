# prism.runes

The language of drawn seals, the engine of Pavio's "Magia das Horas" (vault: `05 Sistemas/Magia das Horas`). No pictures and no fight here: the package reads strokes into a seal, prices it, says how steady it is, reads it in plain English, and says what the world makes of it when the writing fails. A game draws the pad, keeps the seal, and casts.

A seal is a candle: a spark lights a wick, and while it burns the Hour written in the middle happens. It is read from the centre out: the Hour (the rune of what the magic is), the verb above it, the matter below, the frame (its shape), the path to the right, the force to the left, the wick round it (how long), the spark where the wick starts, the foot (where it is born and whom it acts on).

## What is in it

| | |
|---|---|
| `lang` | `Seal` (every field, and its chain of `Link`s) and the rules: `heat` (the cost), `power`, `rune_count` / `load` / `count`, `stability`, `Circle::of`, `circle_needed`, saturation (`Level::of`, `saturation_after`, `callus`), `cooled` / `burn_percent` (Heat), `armed_hold`. A port of `lingua.js` of the vault, number for number |
| `recognise` | `recognise(&[Stroke]) -> Recognition`: the `Seal` (or none), the `Part`s (what each group of strokes was read as, with its quality and the numbers of its strokes) and the warnings in English. `Recognition::quality()` is the calligraphy of the stability rule |
| `glyphs` | The templates (`data/glyphs.json`, made from the drawings of the vault) and the point-cloud matcher |
| `text` | A seal as one line of text, and `Scribed`: a seal kept with how well it was drawn (`quality=87;hour=ember;...`) |
| `read` | `read(&Seal)` (what it says) and `effect(&Seal, circle)` |
| `misread` | `misread(&Seal, seed)`: the seal the world reads when the cast fails: Give for Take, the neighbouring or the opposite Hour, a wick one step shorter or longer. One seal of the chain, one rune |
| `RunePad` | A resource that gathers strokes point by point (`begin`, `point`, `end`, `undo`, `clear`) and reads them (`read`); `dump` / `load` keep a drawing as text |

## From the notebook to the key slot

1. **Draw.** The notebook (3D) turns the pointer into pad units (centre 0 0, y down, `pad_half()` = 109.375 to each side; the wick is drawn on the circle of `guide_radius()` = 84 round the centre, starting at the top left) and calls `runes::pad_begin()`, `runes::pad_point(x, y)` for each move, `runes::pad_end()`.
2. **Recognise.** `let seal = runes::pad_read()` gives the seal as text with its `quality=` (how well it was drawn, in percent), or `""` when there is nothing to read; then `runes::pad_warnings()` (what could not be read, a line each) and `runes::pad_parts()` (`kind|read as|percent|strokes`, to colour the strokes green, amber or red).
3. **Store.** The text is the whole seal: keep it in the grimoire and in the save (it has no newline). Drawing it again gives a better seal; `runes::with_quality(seal, q)` and `runes::quality(seal)`.
4. **Cast from a slot.** `runes::heat(seal, home_hour)` is the cost and `runes::fits(seal, circle)` says if the Circle can write it. `runes::stability(seal, circle, mode, home_hour)` is the chance (percent): roll with `runes::succeeds(chance, rand)`, and on failure cast `runes::misread(seal, seed)` instead (`misread_what` says what went wrong, for the toast). A seal with a spark is armed: it pays when armed and holds `runes::armed_hold(seal, home_hour)` of Heat until it fires. A new drawing in a fight (`mode` "cursive") is 12 less steady.
5. **Effect.** `runes::saturation(seal, circle)` is what one target gathers of the Hour over the whole wick, `runes::level(sat)` the state it makes ("none", "light" from 10, "strong" from 30), `runes::hour_state(hour, level)` its words, `runes::damage(seal, circle)` the damage (negative heals), `runes::duration`, `runes::targets`, `runes::area`. The game keeps the saturation per creature and uses `saturation_after`, `callus` and `control_immunity` for the laws of the page. `runes::cooled(heat, dt)` and `runes::burn_percent(heat)` are the Heat of the caster.

Every function that takes a seal reads it from text and gives a neutral answer (0, "", false) with a warning in the log when the text is not a seal; `runes::valid(seal)` asks.

## The seal text

```
quality=87;hour=ember;grade=strong;matter=ash;form=sphere;size=wide;path=to;speed=slow;force=spread+settle;wick=medium;rhythm=drops;anchor=nearest;filter=enemies;spark=hurt;>end(hour=vigour;form=mantle;anchor=self)
```

`key=value` items split by `;`; the keys come in a fixed order and a default is left out. `force` joins its runes with `+`; a linked seal is `>end(...)`, `>hit(...)` or `>drop(...)` (at the end, on the first hit, at each pulse of the wick). `hour` is required. `path` is only written when it was drawn (a mantle follows, a disc, ring and wall stay still, the rest fly straight).

Ids: hours `shadow mire frost haste vigour bond light wind ember halt poison void`; verbs `give take swap guard see`; grades `mild normal strong`; matter `tallow salt ash bone sap blood iron smoke water`; forms `point line fan ring disc sphere wall mantle figure`; sizes `small normal wide vast`; wicks `flash short medium long vigil`; numbers `one two three split leap`; paths `still straight to seek orbit follow return bounce wander`; speeds `slow normal fast`; forces `spread focus spin raise settle`; rhythms `steady drops growing fading burst`; anchors `hand self gaze ground nearest marked named object`; filters `all enemies allies living dead things others`; sparks `now step touch hurt word death sight`.

## What the recogniser reads, and what it does not

It reads the Hour (and how many times it is written), the verb and its grade, the matter, the size, the frame, the path (still, straight, to, seek, orbit, follow, return, bounce, wander) and its speed, the forces, the anchor and the filter, the wick and its rhythm (steady, drops, growing, **fading**, burst), the spark, the number marks (**split** is a diagonal across the frame, **leap** a small wave in it), the **delay** (a stretch of dots before the wick starts: up to 6 is short, 7 or more long) and the **knot** (a wick all the way round that ends in a loop instead of a flame). A chain of seals is drawn one seal on each pad; `recognise_link` reads the mark drawn between two pads (two bars: the end of the wick lights the next, a cross: a hit does, a droplet: each drop does) and `chain_join` (`runes::chain_join` in Gobo, `runes::pad_link` for the pad) hangs the next seal at the end of the chain. The text format and the rules handle chains of any length.

Reference: the 19 seals of the vault page (the examples and the objects, each seal of a chain alone) read 19 of 19 when drawn clean, and 93% with a light tremor of the hand (the tests use a fixed tremor, 20 rounds). About half still read with a strong tremor.

## Keeping the drawings and the reader in step

`data/glyphs.json` and the fixtures of `crate/tests/fixtures/` are generated, not written: run

```
node vault/_ferramentas/magia-horas/exportar-moldes.js     # in the pavio repo
```

after any change to a rune drawing (`desenho.js`) or to the rules of `lingua.js`, then `cargo test -p prism_runes`. The tests compare the Rust rules with what `lingua.js` gives for the examples and the objects, and the recogniser with the strokes the drawings make.

## Use

Add `"prism.runes"` to `[packages]`, add the plugin from the package crate (`PrismPackagesPlugin`), and `use runes` in a script. `scripts/seals.gobo` has the Hours, the levels and the modes as enums over the module: `use pkg::prism_runes::seals`. `scripts/host.goboi` is made by the interface test (`UPDATE_GOBOI=1 cargo test -p prism_runes --test interface`).

Tests: `cargo test -p prism_runes` in the game (the engine against the vault page and `lingua.js`, the 19-seal self-test, the text format, the interface, and a Gobo script that draws, reads, prices and misreads a seal in a headless app).
