# Store

Sells things in a mobile game, through Google Play. Android now; iOS comes with the iOS export.

```gobo
use store

@on(enter(Screen::Menu))
fn menu() {
    store::sell("no_ads", "keep", "R$ 9,90")      // bought once, and the player's for ever
    store::sell("coins_100", "use", "R$ 4,90")    // used up, and bought again
    store::start()
}

// the button: only when `store::price("coins_100") != ""`, and with that price on it
fn on_buy() {
    let _ = store::buy("coins_100")
}

@system(Update)
fn purchases() {
    let id = store::paid()
    if id == "coins_100" {
        var g = res<mut Game>()
        g.coins += 100
        // save the game here, then say that it was given
        store::given(id)
    }
    let end = store::result()      // "bought", "pending", "cancelled", "failed": said once, for a message
}

fn show_ads() -> bool { not store::owns("no_ads") }
```

| Kind | For | Where it is |
|---|---|---|
| `"keep"` | no ads, a chapter, a character | `store::owns(id)`: also without a network, and on the player's next phone |
| `"use"` | coins, lives, hints | `store::paid()` until you call `store::given(id)` |

Look at `paid` **every frame, not only after `buy`**: a purchase may be paid days later in a shop, or the game may have been closed
before it gave the coins. Save the game *before* `given`: what is not `given` comes again, what is `given` does not.

When the money of a `"keep"` thing was given back, `owns` is false again. A settings screen usually has a button "restore purchases":
`store::restore()`.

## On the computer

A debug build has a stand-in: a sheet with *Buy*, *Pay later in a shop* and *Cancel*, and the price you gave to `sell`. It remembers
what was bought; `store::forget()` erases it. A release build for a computer has no store (`state` stays `"off"`, `price` is `""`).

## On Google Play

1. You need a [Play Console](https://play.google.com/console) account with a payments profile, and the game uploaded to a test track
   at least once (signed, as an `.aab`: see the export guide).
2. Make a one-time product for each thing, with **the same id** as in `sell`, give it a price and activate it.
3. Put your testers' Google accounts under *License testing*: they buy without paying.

Until then `state()` is `"none"` on a phone and no price is known. So do not show a button without a price.

There is no server behind this package: somebody who has changed their own phone can cheat. For a game for one player that is usually
fine; do not sell anything that has worth between players with it.
