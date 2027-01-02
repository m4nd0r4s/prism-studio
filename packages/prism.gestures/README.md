# Gestures

What fingers say, for games that are played without buttons: a runner, cards, a map, a marble.

```gobo
use gestures
use camera

@system(Update)
fn play() {
    match gestures::swipe() {
        "up" => jump(),
        "down" => duck(),
        _ => {}
    }
    if gestures::double_tapped() { open(camera::screen_to_world(gestures::at())) }
}
```

| Function | |
|---|---|
| `swipe()` | `"left"`, `"right"`, `"up"`, `"down"` on the frame the finger has gone far enough: the game answers before it is lifted |
| `tapped()`, `double_tapped()`, `held()` | once, on the frame it happens |
| `at()` | where it was, in the pixels of the window |
| `is_down()`, `is_dragging()`, `drag()` | one finger that moves, and how far in this frame |
| `pinch()`, `twist()` | two fingers: multiply the zoom by the first, add the second to the angle |
| `set_tilt(true)`, `tilt()`, `level()` | how the phone is held, from -1 to 1, counted from how it was held when `set_tilt` or `level` was called |

**On the computer** the mouse is the finger, the wheel the pinch and the arrow keys the tilt. Twist needs a phone (or the emulator, with the
Command key held).

**With buttons:** a finger on a button of the interface belongs to the interface. The sticks of `prism.touch` take half of the
screen each and know nothing of this package: use one or the other in a scene.

A double tap is also a tap, because a tap does not wait to see whether another one comes. If a tap must not do anything then, use `held` instead.
