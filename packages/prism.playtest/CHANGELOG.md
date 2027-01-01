# Changelog

## 0.3.0

- 2D games: a `Camera2d` draws into the picture too (only `Camera3d` did, so a shot of a 2D game was empty).
- `PRISM_PLAYTEST_SIZE=1440x810`: another size of the picture, for pixel art that wants a whole multiple.
- `broken=Lantern@12.3s` in every answer, and a warning in the log, after the first place that is not a number: a light there blackens the whole picture, and nothing said why.

## 0.2.0

- `point x y` and `click x y`: the mouse on the interface. Bevy reads the pointer only for cameras that draw to a window, so a menu could not be clicked from outside.

## 0.1.0

- First version: `hold`, `tap`, `look`, `steer`, `wheel`, `wait`, `until`, `shot`, `quit`; the clock that stands between commands; `playtest::on` and `playtest::note`.
