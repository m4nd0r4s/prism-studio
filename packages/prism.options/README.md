# Options

The settings page every game needs. Say once what is on it:

```gobo
use options

@on(enter(Screen::Menu))
fn menu() {
    options::set_title("Settings", "Back")
    options::slider("volume", "Sound", 0.8)            // these two apply by themselves
    options::slider("music", "Music", 0.6)
    options::toggle("full", "Full screen", false)      // and this one; a phone does not show it
    options::toggle("buzz", "Vibration", true)
    options::choice("level", "Difficulty", ["Calm", "Normal", "Hard"], 1)
    options::button("erase", "Erase everything")
}

fn on_settings() { options::open() }       // the game stands still behind it until the player closes it

@system(Update)
fn listen() {
    match options::changed() {             // each one once
        "buzz" => phone::set_vibration(options::is_on("buzz")),
        "erase" => erase(),
        _ => {}
    }
}
```

| Function | |
|---|---|
| `slider(id, label, start)` | from 0 to 1 in steps of a tenth: `value(id)` |
| `toggle(id, label, start)` | on or off: `is_on(id)` |
| `choice(id, label, names, start)` | one of a few: `chosen(id)`, counted from 0 |
| `button(id, label)` | says its id in `changed()` |
| `open()`, `close()`, `is_open()` | |
| `changed()` | the id of a row the player touched, `""` when there is none |
| `set_value(id, v)` | from a script (a switch is 0 or 1, a choice its number) |
| `set_colours(back, ink, accent)` | `"#101820"` and so on |

**What applies by itself:** the sliders `volume`, `sfx`, `music`, `ambience`, `voices` and `interface` are the volumes of these buses, and the
toggle `full` is the full screen. Everything is remembered as a preference (`prefs.options.…`), the same for every save, and applies again
at the next start as soon as the row is there.

**Ads:** a banner (`prism.ads`) is over the page too. Hide it while the page is open: `ads::hide_banner()` before `open()`.

**With** a finger, the mouse, the keys (arrows, Enter, Escape) and a pad. On a small screen the page scrolls.

With `prism.languages` the labels may be keys: `options::slider("music", "@options.music", 0.6)`.
