# Achievements

One file says what there is to earn, `assets/data/achievements.data.ron`:

```ron
(
    version: 1,
    type: "Achievements",
    values: (list: [
        (id: "first_fish", title: "First fish", text: "Catch one.", icon: "ui/fish.png"),
        (id: "hundred", title: "A full boat", text: "Catch a hundred fish.", count: 100),
        (id: "ghost", title: "The other shore", text: "Meet the ferryman.", secret: true),
    ]),
)
```

and scripts say what happened:

```gobo
use achievements

@on(enter(Screen::Title))
fn title() { achievements::open("data/achievements.data.ron") }

fn caught() {
    achievements::unlock("first_fish")
    achievements::add("hundred", 1)
}
```

The card comes by itself, once for each, one after the other. What was earned belongs to the player, not to a save
(`prefs.achievements.*`): a new game does not take it away.

| Function | What it does |
|---|---|
| `open(path)` | the list, once when the game starts |
| `add(id, n)` | counts |
| `reach(id, n)` | the best so far: a level, a score |
| `unlock(id)` | earned now |
| `is_earned(id)`, `progress(id)`, `goal(id)` | for a page: `37 / 100` |
| `all()`, `title(id)`, `text(id)`, `icon(id)` | the page itself; the text of a secret one is `?` until it is earned |
| `news()` | the one just earned, each once: a sound, or your own card with `set_card(false)` |
| `forget()` | nothing was earned |

With `prism.languages` a title may be a key: `title: "@ach.first"`.

Never change an `id` after the game is out. A `count` may change: what was earned stays.
