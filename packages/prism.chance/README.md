# Chance

Luck that is fair, and luck that can be repeated.

```gobo
use chance

@on(enter(Screen::Title))
fn begin() {
    chance::table("chest", ["coins", "potion", "crown"], [80.0, 19.0, 1.0])
    chance::promise("chest", "crown", 60)                  // nobody opens sixty chests for nothing
    chance::bag("blocks", ["I", "O", "T", "S", "Z", "J", "L"])
}

fn open_chest() { give(chance::draw("chest")) }
fn next_block() -> string { chance::take("blocks") }       // all seven come before one comes twice

// the same level for everybody, today
fn daily() {
    chance::seed("level", chance::today())
    for i in 0..20 { place(chance::whole("level", 0, 9), chance::number("level", 1.0, 3.0)) }
}
```

| Function | |
|---|---|
| `table(id, names, weights)` | a table; the weights count beside each other and need not make 100 |
| `draw(id)` | a name from it |
| `promise(id, name, most)` | this one comes within `most` draws at the latest. How long it has waited is in the save, so it goes on after the game was closed |
| `bag(id, names)`, `take(id)` | everything once, in any order, before the bag is full again. What ended one round does not begin the next. Put a name in twice to have it twice |
| `number(id, from, to)`, `whole(id, from, to)` | a number; a whole number, with both ends |
| `happens(id, part)` | true in this part of the cases: `0.25` is one in four |
| `seed(id, text)` | what is drawn under this name from here on follows from the text |
| `today()` | the player's day, `"2027-01-02"` |
| `new_code()` | six signs, without those that look alike: the seed of a level a player can send to a friend |

**Each name has its own luck.** A level made with `"level"` is the same for everybody, however often the players have thrown `"die"` before.
Without a seed it is different each time.

**The same seed gives the same** on a computer, a phone and the web, and in every later version of this package. Capital and small letters are
one, so a code can be typed as it comes. Do not put a promise on a table that is part of a seeded level: what the player drew before would change it.

If players can pay for a draw, many countries and the stores ask you to show the chances: show the weights of your table, and the promise.
