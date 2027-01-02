# Screen

The picture settings a player looks for, for any 3D game.

```gobo
use screen

@on(start)
fn start(self) {
    screen::set_full(save::get_bool("prefs.full", true))
    screen::set_sharp(save::get_float("prefs.sharp", 1.0))
    screen::set_shadows(save::get_int("prefs.shadows", 2048))
    screen::set_sync(save::get_bool("prefs.sync", true))
}
```

- `set_sharp(0.7)`: the 3D cameras draw 70 % of the width and of the height of the window (half of the pixels), and the picture is
  enlarged. The interface is drawn over it at the full size. At 1 the cameras draw to the window again.
- `set_limit(2.0)`: no more than two million pixels, whatever the window has. A full screen of a laptop has seven million; a heavy
  post-process that runs well in a window does not there. It works together with `set_sharp` (the smaller of the two).
- `set_auto(60.0)`: for a game that runs on phones and computers you do not know. When the pictures come late the 3D cameras draw less (down
  to half of the width and height), and after a while more again; a try that fails waits longer before the next. When fewer pixels do not help,
  because the time goes into scripts or physics, it leaves the picture as it was. 0 turns it off. `pixels()` tells what is drawn now.
- `set_full` is borderless: the desktop keeps its resolution, and another window comes over it at once.
- `set_shadows` is the side of the shadow map of the sun, in texels (512 to 8192).
- A camera that already draws into an image (a film of `prism.cutscene`, a run of `prism.playtest`) is left alone.
- `rate()` is pictures a second over the last second or so.
- `is_front()`: the window has the focus. A hidden window is slowed down by the system, so do not judge by its `rate`.
- The settings are not saved: a script keeps them where the game keeps its preferences.
