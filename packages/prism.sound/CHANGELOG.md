# Changelog

## Unreleased

- Footsteps (pavio-jogo-1yv.1.4): the `Stepper` component and the step director (`steps`): feet from the `prism.motion` marks, by distance for beasts, and from the start and end of a roll, a slide or a jump; by ground (`Surface` now has `step`, `run`, `drag`, `land`, `wet_*`, `feature`, `noise`; `Space` has a `floor`; `SoundBanks::ground`), by footwear (the new `Footwear` data kind), by what is worn and carried (banks `gear.*` with a `level`), with a noise number. The package now depends on `prism.motion`.
- The Gobo module `sound`: `noise`, `set_grade`, `land`. Debug steps `step`, `outfit`, `steps`, and a line of the hero's feet in the live panel text.
- `prism check`: `sound/surface-bank`, `sound/space-floor`, `sound/footwear-bank`.
- Mix and settings (pavio-jogo-1yv.1.8): ducks as data (`Mix.ducks`: started by a bank that plays, by a script with `sound::duck`, or for as long as a channel plays), captions on banks (`caption: (text, seconds, range)`) and the `Subtitles` resource (sides, far, at most four lines, `sound::set_subtitles`, `subtitle_count`, `subtitle(i)`), ambience `own` (not held back by walls) and `candle_below` (the hero's flame), the buses of the engine (`Master`, `Sfx`, `Music`, `Ambience`, `Voices`, `Interface`) scaling their channels, and the debug steps `duck`, `bus`, `listen`, `subtitles` with the buses, ducks and subtitles in `dump` and the live panel.
- Creature voices (pavio-jogo-1yv.1.6): the `Voicer` component and the voice director (`voice`): twelve calls and the marks of the animation as banks `creature.<voice>.<call>`, by mood, belly, grade, level and life; the zoo cap (the four nearest speak); the digesting hum as a loop. `sound::voice`, `voice_with`, `voice_mood`, `voice_belly`, `voice_life`, `mark`; debug steps `voice` and `voices`; `sound: (calls: ..)` in the creature's sound data; `prism check`: `sound/creature-voice`.

## 0.1.0

- First version (pavio-jogo-1yv.1.2): sound banks, the mix, spaces, surfaces and impact rules as data (`data/sound/*.<kind>.data.ron`), the draw (weights, not the last ones again, random level and pitch, parameters, layers with delay and chance), the voice rules of each bank (enforced by the engine), loops, `SoundContext` (with facts a hand can hold), the `sound` Gobo module, `Sounds` for Rust systems, the creature `sound:` section, and the steps of a hands-free test with the live text, mute, solo, meters and dots for a debug panel.
- `prism check` reads the banks and the files they play (`sound/*`, in the Studio core).
