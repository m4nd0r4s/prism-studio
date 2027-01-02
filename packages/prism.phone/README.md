# Phone

What a phone can do. Android now; iOS comes with the iOS export.

```gobo
use phone

fn on_button() { phone::tap("light") }                     // the button answers under the finger

// the player leaves a plant that will be ready in four hours
fn planted() {
    phone::ask_notifications()                             // Android asks the player, once there is a reason
    phone::notify_in("harvest", "Ready to pick", "The tomatoes are ripe.", 4.0 * 3600.0)
}

@on(enter(Screen::Garden))
fn back() { phone::cancel_all() }                          // the player is here: nothing to call for

@system(Update)
fn from_a_notification() {
    if phone::opened_by() == "harvest" { open_the_basket() }
}
```

| Function | What it does |
|---|---|
| `tap("light" \| "medium" \| "heavy")` | a short touch: a button, something lands, a hit |
| `vibrate(seconds, strength)` | longer, `strength` from 0 to 1 |
| `set_vibration(on)` | the switch of your settings screen |
| `notify_in(id, title, text, seconds)` | a notification later, with the game closed and after a restart of the phone; the same `id` replaces the one that waits |
| `cancel(id)`, `cancel_all()` | takes them back |
| `notifications()`, `ask_notifications()` | `"unasked"`, `"asking"`, `"allowed"`, `"refused"` |
| `opened_by()` | the notification that was tapped, said once. Ask every frame: the game may run already, and at a start Android says it a moment after the first picture |
| `share(text)`, `share_picture(text)` | the phone's own list of apps to send it with; the picture is the next frame |
| `keep_awake(on)` | the screen does not go dark |
| `open_link(url)` | `https://…` or `mailto:…` |
| `ask_review()` | the stars of the Play Store over the game |
| `is_phone()` | `false` on a computer |

**Good to know**

- Android shows its question about notifications twice at most. Ask when the player has a reason to say yes.
- The phone may show a notification some minutes late: it gathers them to save the battery. Do not build a clock on it.
- The small icon of a notification is the first letter of the game's name (Android paints it in one colour).
- `ask_review` does something only in an app that came from the Play Store, and not each time: do not put it behind a button.

**On a computer** links open and the picture is written to the temporary folder; the rest is a line in the log, and notifications are
allowed as soon as you ask.
