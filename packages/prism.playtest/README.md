# prism.playtest

Plays a game from outside, turn by turn, with real keys and a real mouse. For playtests by a script, a CI job or an agent that looks at the picture before it decides.

- **Nothing is bypassed.** Keys, buttons, mouse and wheel are written as the messages the window writes, so they go through the input map of the game.
- **Time stands still between commands.** The clock moves in steps of 1/30 s, only while a command runs. There is no hurry to decide, and a run is repeatable.
- **It disturbs nobody.** The camera (3D or 2D) and the UI draw into an image of 1280 by 720, or the size of `PRISM_PLAYTEST_SIZE=1440x810`; the pointer of the desk stays free (with prism.look 0.1.1).
- A normal run is not touched: everything depends on `PRISM_PLAYTEST`.

## Use

Install it (`prism pkg install --path ... --yes`), build the game, and run it with a folder:

```sh
PRISM_PLAYTEST=/tmp/play ./my-game &
python3 packages/prism.playtest/tools/play.py /tmp/play "wait 3" "hold W 2" "look 300 0" "tap F" "shot now"
```

| Command | |
|---|---|
| `hold W+ShiftLeft 2.5` | keys down for so many seconds (names of the input map: `W`, `Space`, `ArrowUp`, `1`, `MouseLeft`...) |
| `tap F` | down for a tenth of a second |
| `look 300 -40 0.5` | the mouse goes 300 right and 40 up in half a second (0.3 when not said) |
| `steer W 120 0 2` | both at once |
| `wheel 1` | one notch |
| `click 640 360` | the pointer goes to that point of the picture and the left button is pressed there (menus); `point 640 360` only hovers |
| `wait 2` | nothing, for so long |
| `until stage Roped 30 W` | until the game notes `stage=Roped`, at most 30 s, with W down |
| `shot name` | `<dir>/name.png` |
| `quit` | ends the game |

Commands are lines added to `<dir>/in`; each answers with a line in `<dir>/out`: `ok 12 41.3s hold W 2 | stage=Search day=6`.

Every answer has `broken=<names>@<seconds>` after something got a place that is not a number: the mesh is gone, and a light there makes the whole picture black.

A script of the game says what a tester may know:

```gobo
use playtest
if playtest::on() { playtest::note("stage", "{r.stage}") }
```

## Limits

The mouse turns and clicks, but there is no pointer position yet: menus are tested with the keys. No gamepad yet.
