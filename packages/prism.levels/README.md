# Levels

The levels of a game, how well the player did in each, and the page to choose one.

```gobo
use levels
use state

@on(enter(Screen::Title))
fn begin() {
    levels::set_count(40)
    levels::ask(11, 20)                                    // level 11 opens with 20 stars
    levels::ask(21, 45)
}

fn on_play() { start(levels::next()) }                     // goes on where the player is
fn on_levels() { levels::open_page() }

@system(Update)
fn picked() {
    let level = levels::chosen()
    if level > 0 { start(level) }
}

fn won(level: int, seconds: float, points: int) {
    let stars = if seconds < 30.0 { 3 } else if seconds < 60.0 { 2 } else { 1 }
    if levels::finish(level, stars, points) { celebrate() }   // better than before
}
```

| Function | |
|---|---|
| `set_count(n)`, `count()` | how many there are; they are counted from 1 |
| `finish(level, stars, points)` | the player came through: 0 to 3 stars and the points. The best of each is kept. `true` when something was better |
| `ask(level, stars)` | a gate: this level opens only with so many stars of all levels together |
| `stars(level)`, `points(level)` | the best so far |
| `is_open(level)`, `is_done(level)` | the first is open; each opens the next |
| `next()` | what to play now: the first open one that was not done, or else the first that lacks a star |
| `total()` | the stars of all levels together |
| `reset()` | forgets every result |
| `open_page()`, `close_page()`, `is_page()` | the page, at the level to play now |
| `chosen()` | the level picked on it, said once; `0` when there is none |
| `set_title(title, back)`, `set_colours(back, ink, stars)` | `"#101820"` and so on |

The results are in the save, in the profile that is used. The page works with a finger, the mouse, the keys (arrows, Enter, Escape) and a pad,
has as many levels beside each other as fit, and is pulled when they are more than the screen. The game behind it goes on: open it from a menu.

You have your own map of the levels? Leave the page out and ask `is_open` and `stars` for each place on it.

With `prism.languages` the words may be keys: `levels::set_title("@levels", "@back")`.
