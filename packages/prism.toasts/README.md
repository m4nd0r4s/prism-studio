# Toasts

A short message that comes, can be read and goes.

```gobo
use toasts

fn on_saved() { toasts::say("Saved") }
fn on_error() { toasts::warn("No network: the prices are not known") }
```

| Function | |
|---|---|
| `say(text)` | a message; a longer one stays longer |
| `warn(text)` | the same with a warm edge: something did not work |
| `set_place("top")` | `"bottom"` (where it starts) or `"top"` |
| `set_margin(pixels)` | how far from that edge, 32 at the start: `toasts::set_margin(32.0 + ads::banner_height())` |
| `clear()` | takes them all away: a film begins |

Three are shown at a time, the others wait. A message that is on the screen already is not shown twice, it only stays longer.
They take no clicks, and go on while the game is paused. With `prism.languages` the text may be a key: `toasts::say("@saved")`.
