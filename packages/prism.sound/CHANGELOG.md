# Changelog

## 0.1.0

- First version (pavio-jogo-1yv.1.2): sound banks, the mix, spaces, surfaces and impact rules as data (`data/sound/*.<kind>.data.ron`), the draw (weights, not the last ones again, random level and pitch, parameters, layers with delay and chance), the voice rules of each bank (enforced by the engine), loops, `SoundContext` (with facts a hand can hold), the `sound` Gobo module, `Sounds` for Rust systems, the creature `sound:` section, and the steps of a hands-free test with the live text, mute, solo, meters and dots for a debug panel.
- `prism check` reads the banks and the files they play (`sound/*`, in the Studio core).
