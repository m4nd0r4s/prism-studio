# Touch

Play with fingers. Sticks and buttons on the screen drive the **actions** of the game's input map, so a script that reads
`input::vec2(Action::Move)` works with keys, a pad and a finger, and does not change.

```gobo
use touch

@on(enter(Screen::Playing))
fn controls() {
    touch::stick("move", "left")                    // appears where the left thumb comes down
    touch::button("jump", "Jump", -90.0, -90.0)     // from the right and the bottom edge
}

@on(enter(Screen::Menu))
fn menu() {
    touch::clear()
}
```

- The names are those of the input map (`assets/input/game.input.ron`); one that is not there is an error.
- Nothing is drawn until the first touch, and a key hides the controls again: the same game is right on a computer.
- A finger on a button of the interface belongs to the interface. A finger on nothing else is the **mouse**: `Mouse("Left")` is pressed
  and `input::mouse_position()` is where it is. `touch::set_mouse(false)` ends that.
- The buttons stay clear of a camera hole by themselves. For your own interface: `touch::keep_clear(ui::spawn("ui/hud.ui.ron"))`
  gives the widget that much more padding; `touch::safe_left()` and the other three are the numbers, in the pixels of the interface.
- `touch::is_used()`: say "tap" where you would say "press R".
- To leave the app lets every control go.
- On the computer: a phone export runs in the emulator (`prism export --platform android --install`).
