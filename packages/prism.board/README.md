# Board

The rules of puzzles on a grid. It draws nothing: your game shows the pieces as it likes, and asks here what happens.

A **cell** is a whole number: `(0, 0)` is at the bottom left, `board::cell("b", x, y)` gives the number, `x` and `y` give the place back.
What is in it is a **kind**: from 1 up, 0 for nothing, -1 for a wall (a place that is not part of the board).

## Three in a row

```gobo
use board

@on(enter(Screen::Playing))
fn begin() {
    board::new("b", 7, 8)
    let _ = board::fill("b", 5)            // five kinds, no line yet, and always a move
}

fn player_swaps(a: int, b: int) {
    if not board::swap("b", a, b) { return }  // makes no line: it stays as it was
    loop {
        let line = board::lines("b", 3)
        if line.len() == 0 { break }
        board::remove("b", line)
        board::fall("b")
        board::refill("b", 5);
    }
    if board::hint("b").len() == 0 { board::shuffle("b"); }
}
```

To see it happen, do one step of the loop at a time. After `fall` and `refill` the piece in a cell came from `board::from_x("b", cell)`,
`board::from_y("b", cell)`; new ones come from above the board, one over the other. Begin the sprite there and let it go to its cell.

| Function | |
|---|---|
| `fill(id, kinds)` | pieces everywhere, without a line, with a move |
| `swap(id, a, b)` | two neighbours change places, if that makes a line |
| `lines(id, least)` | the cells in a line of so many or more |
| `hint(id)` | two cells to swap; empty when there is no move |
| `shuffle(id)` | the same pieces lie elsewhere, with a move |
| `row`, `column`, `around(id, cell, reach)` | what a special piece takes |
| `remove(id, cells)`, `fall(id)`, `refill(id, kinds)` | away, down, new |

## Groups that pop

`group(id, cell)` is all of one kind that touch, from the cell the player tapped on. Then `remove`, `fall`, `refill`.

## Numbers that slide and join

`slide(id, -1, 0)` moves everything to the left; two equal ones that meet become the next kind, and `joined(id)` says where. When it is true, `add(id, 1)`
puts a new piece in an empty cell. `can_slide(id)` is false when the game is over. Kind 1 can be shown as 2, kind 2 as 4, or as a kitten and a cat.

## Blocks

A block is drawn with text, the top row first: `["#..", "###"]`.

| Function | |
|---|---|
| `turn(block)` | a quarter to the right |
| `fits(id, cell, block)`, `put(id, cell, block, kind)` | with its lower left corner at the cell |
| `room_for(id, block)` | does it fit anywhere? The end of a game without falling |
| `full_rows(id)`, `full_columns(id)` | the cells to `remove` |
| `close_rows(id)` | empty rows go, and all above comes down as it is |

## The rest

`get`, `set`, `find(id, kind)`. `text(id)` and `read(id, text)` keep a board in the save: `save::set_string("board", board::text("b"))`.
`seed(id, text)` before `fill` gives everybody the same board: with `chance::today()` of `prism.chance` it is the puzzle of the day.
