# Changelog

## Unreleased

- Footsteps (pavio-jogo-1yv.1.4): the `Stepper` component and the step director (`steps`): feet from the `prism.motion` marks, by distance for beasts, and from the start and end of a roll, a slide or a jump; by ground (`Surface` now has `step`, `run`, `drag`, `land`, `wet_*`, `feature`, `noise`; `Space` has a `floor`; `SoundBanks::ground`), by footwear (the new `Footwear` data kind), by what is worn and carried (banks `gear.*` with a `level`), with a noise number. The package now depends on `prism.motion`.
- The Gobo module `sound`: `noise`, `set_grade`, `land`. Debug steps `step`, `outfit`, `steps`, and a line of the hero's feet in the live panel text.
- `prism check`: `sound/surface-bank`, `sound/space-floor`, `sound/footwear-bank`.

## 0.1.0

- First version (pavio-jogo-1yv.1.2): sound banks, the mix, spaces, surfaces and impact rules as data (`data/sound/*.<kind>.data.ron`), the draw (weights, not the last ones again, random level and pitch, parameters, layers with delay and chance), the voice rules of each bank (enforced by the engine), loops, `SoundContext` (with facts a hand can hold), the `sound` Gobo module, `Sounds` for Rust systems, the creature `sound:` section, and the steps of a hands-free test with the live text, mute, solo, meters and dots for a debug panel.
- `prism check` reads the banks and the files they play (`sound/*`, in the Studio core).
