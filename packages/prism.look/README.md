# Look

Looking round with the mouse, for any 3D game. A runtime package: the Gobo module `look`.

```sh
prism pkg install prism.look --yes
```

```gobo
use look

fn start() { look::grab() }                       // hold the pointer and hide it
let d = look::delta()                             // pixels this frame; zero while the pointer is free
self.yaw -= d.x * 0.0022
look::set_fov(if aiming { 18.0 } else { 50.0 })   // degrees, vertical
look::release()                                   // a menu opens
```

| Function | |
|---|---|
| `grab()`, `release()` | hold the pointer in the window and hide it, or give it back |
| `held() -> bool` | whether it is held now |
| `delta() -> Vec2` | how far the mouse went this frame (x right, y down) |
| `window() -> Vec2` | the size of the window, in the pixels of `input::mouse_position` |
| `set_fov(degrees)`, `fov()` | the vertical field of view of the 3D cameras |

A window that loses the focus gives the pointer back at once; it is held again when the focus returns, with no
code in the game.
