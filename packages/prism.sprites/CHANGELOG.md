# Changelog

## Unreleased

- `sprite::tint` also colours a plain `Sprite` (no `Flipbook`): a building, a prop, a pulsing portal.
- `lib::white_flash`: a white hit flash (`sprite::flash` with components above 1 burns the sprite out to white).
- Fix: no panic when a scene change despawns a `Parallax` or `Flipbook` entity before the frame's commands apply
  (`try_insert`).

## 0.1.0

- First version.
