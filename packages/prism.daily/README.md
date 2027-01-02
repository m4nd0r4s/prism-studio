# Daily

A game that goes on while it is closed.

```gobo
use daily

@on(enter(Screen::Menu))
fn menu() {
    // a reward for each day; `collect` says which day in a row it is, from 1
    if daily::is_new_day() { give(daily::collect() * 10) }
    // what the mine dug in the meantime, for eight hours at most
    let gold = math::min(daily::away(), 8.0 * 3600.0) * 0.1
}

fn plant() { daily::start("carrots", 4.0 * 3600.0) }        // four hours, also with the game closed
fn harvest() {
    if daily::is_ready("carrots") { daily::forget("carrots"); give(5) }
}

// five lives, and one comes back every twenty minutes
fn play() {
    if daily::spend("lives", 5, 1200.0) { begin() } else { say("The next one in {daily::text(daily::next("lives", 5, 1200.0))}") }
}
```

| Function | |
|---|---|
| `is_new_day()`, `collect()` | is today's reward still there; take it. A new day begins at midnight where the player is |
| `streak()` | days in a row so far, 0 when a day was missed |
| `start(id, seconds)`, `left(id)`, `is_ready(id)`, `forget(id)` | a timer; one that was never started is not ready |
| `count(id, most, seconds)`, `spend(…)`, `next(…)` | something that fills up by itself, full at the start |
| `add(id, most, seconds, n)` | some of it as a present, also above `most` |
| `away()` | seconds since the game was last played, 0 at the very first start |
| `text(seconds)` | `"3:59:08"`, `"4:05"` |
| `pretend(hours)` | while you make the game: the clock is that much later, until the game is closed |

Tell the player with a notification that something is ready: `phone::notify_in("carrots", …, daily::left("carrots"))` (the package
`prism.phone`).

Everything is in the save (`daily.…`), one for each profile. The clock is the one of the phone. Somebody who sets it forward gets ahead
once, and then waits until the real time is there: it never runs back.
