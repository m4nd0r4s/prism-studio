//! `prism.board`: the rules of puzzles on a grid. It draws nothing: the game shows the pieces. The Gobo host module `board`:
//!
//! * `new(id, width, height)`, `cell(id, x, y)`, `x(id, cell)`, `y(id, cell)`, `get`, `set`, `add`, `text`, `read`;
//! * three in a row: `fill`, `swap`, `lines`, `hint`, `shuffle`; groups: `group`; what a special piece takes: `row`, `column`, `around`;
//! * `remove`, `fall`, `refill`, and `from_x`, `from_y`: where a piece was before, for the animation;
//! * numbers that join: `slide`, `joined`, `can_slide`; blocks: `turn`, `fits`, `put`, `room_for`, `full_rows`, `full_columns`, `close_rows`.
//!
//! A cell is a whole number, `y * width + x`, with the first one at the bottom left. What is in it is a whole number too: a kind from 1 up,
//! 0 for nothing, [`WALL`] for a place that is not part of the board.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use chrono::Utc;

/// A place without a piece, where none falls through.
pub const WALL: i64 = -1;
/// The longest side.
const MOST: i64 = 64;
/// So many of a kind side by side are a line.
const LINE: i64 = 3;
/// How often a board is thrown until it is a good one.
const TRIES: usize = 200;

/// SplitMix64.
#[derive(Clone, Copy, Debug)]
struct Dice(u64);

impl Dice {
    fn of(text: &str) -> Self {
        Dice(text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)))
    }
    /// From 0 to `n - 1`.
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((u128::from(z ^ (z >> 31)) * n.max(1) as u128) >> 64) as usize
    }
    fn shuffle<T>(&mut self, all: &mut [T]) {
        for i in (1..all.len()).rev() {
            all.swap(i, self.below(i + 1));
        }
    }
}

#[derive(Clone, Debug)]
pub struct Board {
    w: i64,
    h: i64,
    cells: Vec<i64>,
    /// Where the piece of each cell was before the last `fall`, `slide` or `close_rows`.
    from: Vec<(i64, i64)>,
    joined: Vec<i64>,
    dice: Dice,
}

impl Board {
    fn new(w: i64, h: i64, dice: Dice) -> Result<Self, String> {
        if !(1..=MOST).contains(&w) || !(1..=MOST).contains(&h) {
            return Err(format!("a board has from 1 to {MOST} cells a side, not {w} by {h}"));
        }
        let mut b = Self { w, h, cells: vec![0; (w * h) as usize], from: Vec::new(), joined: Vec::new(), dice };
        b.stand();
        Ok(b)
    }

    /// Every piece was where it is.
    fn stand(&mut self) {
        self.from = (0..self.cells.len() as i64).map(|c| self.xy(c)).collect();
    }

    fn xy(&self, c: i64) -> (i64, i64) {
        (c.rem_euclid(self.w), c.div_euclid(self.w))
    }

    fn cell(&self, x: i64, y: i64) -> Option<i64> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y)).then_some(y * self.w + x)
    }

    /// What is at a place; beside the board there is wall.
    fn at(&self, x: i64, y: i64) -> i64 {
        self.cell(x, y).map_or(WALL, |c| self.cells[c as usize])
    }

    fn get(&self, c: i64) -> i64 {
        usize::try_from(c).ok().and_then(|c| self.cells.get(c)).copied().unwrap_or(WALL)
    }

    fn set(&mut self, c: i64, kind: i64) -> Result<(), String> {
        let n = self.cells.len();
        if kind < WALL {
            return Err(format!("a kind is a number from 1 up, 0 for nothing or -1 for a wall, not {kind}"));
        }
        let slot = usize::try_from(c).ok().and_then(|c| self.cells.get_mut(c));
        *slot.ok_or_else(|| format!("there is no cell {c}: they go from 0 to {}", n - 1))? = kind;
        Ok(())
    }

    fn all(&self, is: impl Fn(i64, i64, i64) -> bool) -> Vec<i64> {
        (0..self.cells.len() as i64).filter(|&c| { let (x, y) = self.xy(c); is(x, y, self.cells[c as usize]) }).collect()
    }

    /// How many of the same kind stand side by side through a place, in the direction and against it.
    fn run(&self, x: i64, y: i64, (dx, dy): (i64, i64)) -> i64 {
        let kind = self.at(x, y);
        if kind <= 0 {
            return 0;
        }
        let reach = |s: i64| (1..).take_while(|i| self.at(x + dx * s * i, y + dy * s * i) == kind).count() as i64;
        1 + reach(1) + reach(-1)
    }

    fn in_line(&self, x: i64, y: i64, least: i64) -> bool {
        self.run(x, y, (1, 0)) >= least || self.run(x, y, (0, 1)) >= least
    }

    fn lines(&self, least: i64) -> Vec<i64> {
        self.all(|x, y, k| k > 0 && self.in_line(x, y, least.max(2)))
    }

    /// Would these two neighbours make a line in each other's place?
    fn makes_line(&mut self, a: i64, b: i64) -> bool {
        let ((ax, ay), (bx, by)) = (self.xy(a), self.xy(b));
        let (ka, kb) = (self.get(a), self.get(b));
        if (ax - bx).abs() + (ay - by).abs() != 1 || ka <= 0 || kb <= 0 || ka == kb {
            return false;
        }
        self.cells.swap(a as usize, b as usize);
        let yes = self.in_line(ax, ay, LINE) || self.in_line(bx, by, LINE);
        self.cells.swap(a as usize, b as usize);
        yes
    }

    fn swap(&mut self, a: i64, b: i64) -> bool {
        let yes = self.makes_line(a, b);
        if yes {
            self.cells.swap(a as usize, b as usize);
            self.stand();
            (self.from[a as usize], self.from[b as usize]) = (self.xy(b), self.xy(a));
        }
        yes
    }

    /// Two cells to swap, or nothing.
    fn hint(&mut self) -> Vec<i64> {
        for c in 0..self.cells.len() as i64 {
            let (x, y) = self.xy(c);
            for other in [self.cell(x + 1, y), self.cell(x, y + 1)].into_iter().flatten() {
                if self.makes_line(c, other) {
                    return vec![c, other];
                }
            }
        }
        Vec::new()
    }

    /// New pieces in every cell that is no wall: no line yet, and a swap that makes one.
    fn fill(&mut self, kinds: i64) -> Result<bool, String> {
        if !(3..=1000).contains(&kinds) {
            return Err(format!("from 3 to 1000 kinds can lie without a line, not {kinds}"));
        }
        for _ in 0..TRIES {
            self.cells.iter_mut().filter(|k| **k != WALL).for_each(|k| *k = 0);
            for c in self.all(|_, _, k| k == 0) {
                let (x, y) = self.xy(c);
                let fit: Vec<i64> = (1..=kinds)
                    .filter(|&k| !(self.at(x - 1, y) == k && self.at(x - 2, y) == k) && !(self.at(x, y - 1) == k && self.at(x, y - 2) == k))
                    .collect();
                self.cells[c as usize] = fit[self.dice.below(fit.len())];
            }
            if !self.hint().is_empty() {
                break;
            }
        }
        self.stand();
        Ok(!self.hint().is_empty())
    }

    /// The same pieces in other places: no line yet, and a swap that makes one. False when they cannot lie so; then nothing moves.
    fn shuffle(&mut self) -> bool {
        let (cells, before) = (self.all(|_, _, k| k > 0), self.cells.clone());
        for _ in 0..TRIES {
            let mut order = cells.clone();
            self.dice.shuffle(&mut order);
            for (to, from) in cells.iter().zip(&order) {
                self.cells[*to as usize] = before[*from as usize];
            }
            self.part_lines(&cells, &mut order);
            if self.lines(LINE).is_empty() && !self.hint().is_empty() {
                self.stand();
                for (to, from) in cells.iter().zip(&order) {
                    self.from[*to as usize] = self.xy(*from);
                }
                return true;
            }
        }
        self.cells = before;
        false
    }

    /// A piece that is in a line changes places with one where neither of them is in a line then.
    fn part_lines(&mut self, cells: &[i64], order: &mut [i64]) {
        for i in 0..cells.len() {
            let (x, y) = self.xy(cells[i]);
            if !self.in_line(x, y, LINE) {
                continue;
            }
            let start = self.dice.below(cells.len());
            for j in (0..cells.len()).map(|j| (start + j) % cells.len()) {
                let (a, b, (ox, oy)) = (cells[i] as usize, cells[j] as usize, self.xy(cells[j]));
                self.cells.swap(a, b);
                if !self.in_line(x, y, LINE) && !self.in_line(ox, oy, LINE) {
                    order.swap(i, j);
                    break;
                }
                self.cells.swap(a, b);
            }
        }
    }

    /// The pieces of the same kind that touch each other, from this one on.
    fn group(&self, c: i64) -> Vec<i64> {
        let kind = self.get(c);
        if kind <= 0 {
            return Vec::new();
        }
        let mut found = vec![c];
        let mut i = 0;
        while i < found.len() {
            let (x, y) = self.xy(found[i]);
            for n in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)].into_iter().filter_map(|(x, y)| self.cell(x, y)) {
                if self.get(n) == kind && !found.contains(&n) {
                    found.push(n);
                }
            }
            i += 1;
        }
        found.sort_unstable();
        found
    }

    /// How many pieces went.
    fn remove(&mut self, cells: &[i64]) -> i64 {
        let mut n = 0;
        for &c in cells {
            if self.get(c) > 0 {
                self.cells[c as usize] = 0;
                n += 1;
            }
        }
        n
    }

    /// Pieces fall as far as nothing is under them. The cells of those that fell.
    fn fall(&mut self) -> Vec<i64> {
        self.stand();
        let mut moved = Vec::new();
        for x in 0..self.w {
            let mut floor = 0;
            for y in 0..self.h {
                match self.at(x, y) {
                    WALL => floor = y + 1,
                    0 => {}
                    kind => {
                        if floor < y {
                            let to = floor * self.w + x;
                            self.cells[to as usize] = kind;
                            self.cells[(y * self.w + x) as usize] = 0;
                            self.from[to as usize] = (x, y);
                            moved.push(to);
                        }
                        floor += 1;
                    }
                }
            }
        }
        moved.sort_unstable();
        moved
    }

    /// New pieces from above, as far down as no wall is over them.
    fn refill(&mut self, kinds: i64) -> Result<Vec<i64>, String> {
        if kinds < 1 {
            return Err(format!("there is 1 kind at the least, not {kinds}"));
        }
        let mut new = Vec::new();
        for x in 0..self.w {
            let open = (0..self.h).rev().find(|&y| self.at(x, y) == WALL).map_or(0, |y| y + 1);
            let mut above = self.h;
            for y in open..self.h {
                if self.at(x, y) == 0 {
                    let c = y * self.w + x;
                    self.cells[c as usize] = 1 + self.dice.below(kinds as usize) as i64;
                    self.from[c as usize] = (x, above);
                    above += 1;
                    new.push(c);
                }
            }
        }
        new.sort_unstable();
        Ok(new)
    }

    /// Everything goes as far as it can; two equal ones that meet become one of the next kind, once in a move. Did anything move?
    fn slide(&mut self, dx: i64, dy: i64) -> Result<bool, String> {
        if dx.abs() + dy.abs() != 1 {
            return Err(format!("a slide goes (1, 0), (-1, 0), (0, 1) or (0, -1), not ({dx}, {dy})"));
        }
        let before = self.cells.clone();
        self.stand();
        self.joined.clear();
        let (lanes, long) = if dx != 0 { (self.h, self.w) } else { (self.w, self.h) };
        for lane in 0..lanes {
            // the cells of the lane, from the side everything goes to
            let way: Vec<usize> = (0..long)
                .map(|i| if dx + dy > 0 { long - 1 - i } else { i })
                .map(|i| if dx != 0 { lane * self.w + i } else { i * self.w + lane } as usize)
                .collect();
            let (mut to, mut fresh) = (0, None);
            for i in 0..way.len() {
                let kind = self.cells[way[i]];
                if kind == WALL {
                    (to, fresh) = (i + 1, None);
                    continue;
                }
                if kind == 0 {
                    continue;
                }
                self.cells[way[i]] = 0;
                let old = self.xy(way[i] as i64);
                if fresh == Some(kind) {
                    let c = way[to - 1];
                    self.cells[c] = kind + 1;
                    self.from[c] = old;
                    self.joined.push(c as i64);
                    fresh = None;
                } else {
                    self.cells[way[to]] = kind;
                    self.from[way[to]] = old;
                    (to, fresh) = (to + 1, Some(kind));
                }
            }
        }
        self.joined.sort_unstable();
        Ok(self.cells != before)
    }

    fn can_slide(&self) -> bool {
        [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| self.clone().slide(*dx, *dy) == Ok(true))
    }

    /// A piece in any empty cell: which one, or -1.
    fn add(&mut self, kind: i64) -> Result<i64, String> {
        let free = self.all(|_, _, k| k == 0);
        if free.is_empty() {
            return Ok(-1);
        }
        let c = free[self.dice.below(free.len())];
        self.set(c, kind)?;
        self.from[c as usize] = self.xy(c);
        Ok(c)
    }

    /// The cells of a block with its lower left corner at a place; `None` where it does not fit.
    fn under(&self, x: i64, y: i64, block: &[(i64, i64)]) -> Option<Vec<i64>> {
        block.iter().map(|(bx, by)| self.cell(x + bx, y + by).filter(|c| self.get(*c) == 0)).collect()
    }

    fn room_for(&self, block: &[(i64, i64)]) -> bool {
        (0..self.h).any(|y| (0..self.w).any(|x| self.under(x, y, block).is_some()))
    }

    /// The cells of the rows (or columns) without a gap. Walls do not count, but a row of walls alone is none.
    fn full(&self, rows: bool) -> Vec<i64> {
        let of = |x: i64, y: i64| if rows { y } else { x };
        let n = if rows { self.h } else { self.w };
        let full: Vec<bool> = (0..n)
            .map(|i| {
                let lane = self.all(|x, y, k| of(x, y) == i && k != WALL);
                !lane.is_empty() && lane.iter().all(|c| self.get(*c) > 0)
            })
            .collect();
        self.all(|x, y, k| k != WALL && full[of(x, y) as usize])
    }

    /// Rows with nothing in them go, and all above come down as they are. How many went, not counting those with nothing above.
    fn close_rows(&mut self) -> i64 {
        self.stand();
        let w = self.w as usize;
        let rows: Vec<Vec<i64>> = self.cells.chunks(w).map(<[i64]>::to_vec).collect();
        let keep: Vec<usize> = (0..rows.len()).filter(|y| rows[*y].iter().any(|k| *k != 0)).collect();
        self.cells.fill(0);
        for (to, &from) in keep.iter().enumerate() {
            self.cells[to * w..(to + 1) * w].copy_from_slice(&rows[from]);
            for x in 0..w {
                self.from[to * w + x] = (x as i64, from as i64);
            }
        }
        keep.last().map_or(0, |last| (last + 1 - keep.len()) as i64)
    }

    fn text(&self) -> String {
        let cells: Vec<String> = self.cells.iter().map(i64::to_string).collect();
        format!("{}x{}:{}", self.w, self.h, cells.join(","))
    }

    fn read(text: &str, dice: Dice) -> Option<Self> {
        let (size, cells) = text.split_once(':')?;
        let (w, h) = size.split_once('x')?;
        let mut b = Self::new(w.parse().ok()?, h.parse().ok()?, dice).ok()?;
        let cells: Vec<i64> = cells.split(',').map(|k| k.parse().ok().filter(|k| *k >= WALL)).collect::<Option<_>>()?;
        (cells.len() == b.cells.len()).then(|| b.cells = cells)?;
        Some(b)
    }
}

/// The places of a block that is drawn with text, the top row first: `["#..", "###"]`. `.` and a space are not part of it.
fn block(rows: &[String]) -> Result<Vec<(i64, i64)>, String> {
    let mut out = Vec::new();
    for (y, row) in rows.iter().rev().enumerate() {
        out.extend(row.chars().enumerate().filter(|(_, c)| !matches!(c, '.' | ' ')).map(|(x, _)| (x as i64, y as i64)));
    }
    if out.is_empty() { Err("the block is empty: draw it with `#`, like [\"#..\", \"###\"]".into()) } else { Ok(out) }
}

/// A quarter turn to the right.
fn turn(rows: &[String]) -> Vec<String> {
    let rows: Vec<Vec<char>> = rows.iter().map(|r| r.chars().collect()).collect();
    let w = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..w).map(|x| rows.iter().rev().map(|r| r.get(x).copied().unwrap_or('.')).collect()).collect()
}

#[derive(Resource, Debug, Default)]
pub struct Boards {
    all: HashMap<String, Board>,
}

pub struct Api;

/// Different each time. (The clock: `RandomState` is always the same in a browser.)
fn dice(id: &str) -> Dice {
    Dice(Dice::of(id).0 ^ Utc::now().timestamp_micros() as u64)
}

fn on<T>(ctx: &mut HostCtx, id: &str, f: impl FnOnce(&mut Board) -> T) -> Result<T, String> {
    let mut boards = ctx.world().resource_mut::<Boards>();
    boards.all.get_mut(id).map(f).ok_or_else(|| format!("board: there is no board `{id}`; make it with `board::new`"))
}

fn said<T>(r: Result<Result<T, String>, String>) -> Result<T, String> {
    r?.map_err(|e| format!("board: {e}"))
}

#[gobo::module(name = "board", ctx = HostCtx)]
impl Api {
    /// An empty board. One of the same name is gone.
    pub fn new(ctx: &mut HostCtx, id: String, width: i64, height: i64) -> Result<(), String> {
        let b = Board::new(width, height, dice(&id)).map_err(|e| format!("board: {e}"))?;
        ctx.world().resource_mut::<Boards>().all.insert(id, b);
        Ok(())
    }
    /// The pieces that come from here on follow from the text: the same text, the same game.
    pub fn seed(ctx: &mut HostCtx, id: String, text: String) -> Result<(), String> {
        on(ctx, &id, |b| b.dice = Dice::of(&text))
    }
    /// The cell at a place, `(0, 0)` at the bottom left; -1 beside the board.
    pub fn cell(ctx: &mut HostCtx, id: String, x: i64, y: i64) -> Result<i64, String> {
        on(ctx, &id, |b| b.cell(x, y).unwrap_or(-1))
    }
    /// The column of a cell.
    pub fn x(ctx: &mut HostCtx, id: String, cell: i64) -> Result<i64, String> {
        on(ctx, &id, |b| b.xy(cell).0)
    }
    /// The row of a cell, from below.
    pub fn y(ctx: &mut HostCtx, id: String, cell: i64) -> Result<i64, String> {
        on(ctx, &id, |b| b.xy(cell).1)
    }
    /// The column where the piece of this cell was before the last move.
    pub fn from_x(ctx: &mut HostCtx, id: String, cell: i64) -> Result<i64, String> {
        on(ctx, &id, |b| usize::try_from(cell).ok().and_then(|c| b.from.get(c)).map_or(-1, |p| p.0))
    }
    /// The row where the piece of this cell was before the last move; a new one comes from above the board.
    pub fn from_y(ctx: &mut HostCtx, id: String, cell: i64) -> Result<i64, String> {
        on(ctx, &id, |b| usize::try_from(cell).ok().and_then(|c| b.from.get(c)).map_or(-1, |p| p.1))
    }
    /// What is in a cell: a kind from 1 up, 0 for nothing, -1 for a wall or beside the board.
    pub fn get(ctx: &mut HostCtx, id: String, cell: i64) -> Result<i64, String> {
        on(ctx, &id, |b| b.get(cell))
    }
    /// Puts a kind in a cell: 0 empties it, -1 makes it a wall.
    pub fn set(ctx: &mut HostCtx, id: String, cell: i64, kind: i64) -> Result<(), String> {
        said(on(ctx, &id, |b| b.set(cell, kind)))
    }
    /// A piece in any empty cell: which cell, or -1 when the board is full.
    pub fn add(ctx: &mut HostCtx, id: String, kind: i64) -> Result<i64, String> {
        said(on(ctx, &id, |b| b.add(kind)))
    }
    /// All cells with this in them; 0 finds the empty ones.
    pub fn find(ctx: &mut HostCtx, id: String, kind: i64) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| b.all(|_, _, k| k == kind))
    }
    /// Pieces of `kinds` kinds (3 at the least) everywhere, without a line of three, and with a move that makes one. False when the board is too small for a move.
    pub fn fill(ctx: &mut HostCtx, id: String, kinds: i64) -> Result<bool, String> {
        said(on(ctx, &id, |b| b.fill(kinds)))
    }
    /// Two neighbours change places if that makes a line of three; else nothing happens, and it is false.
    pub fn swap(ctx: &mut HostCtx, id: String, a: i64, b: i64) -> Result<bool, String> {
        on(ctx, &id, |board| board.swap(a, b))
    }
    /// The cells in a line of `least` or more of one kind, across or upright.
    pub fn lines(ctx: &mut HostCtx, id: String, least: i64) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| b.lines(least))
    }
    /// Two cells whose swap makes a line; empty when there is no move left.
    pub fn hint(ctx: &mut HostCtx, id: String) -> Result<Vec<i64>, String> {
        on(ctx, &id, Board::hint)
    }
    /// The same pieces in other places, with a move again. False when these pieces have none.
    pub fn shuffle(ctx: &mut HostCtx, id: String) -> Result<bool, String> {
        on(ctx, &id, Board::shuffle)
    }
    /// The pieces of one kind that touch, from this cell on, itself among them.
    pub fn group(ctx: &mut HostCtx, id: String, cell: i64) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| b.group(cell))
    }
    /// The cells of the row of this cell, without walls.
    pub fn row(ctx: &mut HostCtx, id: String, cell: i64) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| { let at = b.xy(cell).1; b.all(|_, y, k| y == at && k != WALL) })
    }
    /// The cells of the column of this cell, without walls.
    pub fn column(ctx: &mut HostCtx, id: String, cell: i64) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| { let at = b.xy(cell).0; b.all(|x, _, k| x == at && k != WALL) })
    }
    /// The cells at most `reach` away to each side, corners too: what a bomb takes.
    pub fn around(ctx: &mut HostCtx, id: String, cell: i64, reach: i64) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| { let (cx, cy) = b.xy(cell); b.all(|x, y, k| k != WALL && (x - cx).abs() <= reach && (y - cy).abs() <= reach) })
    }
    /// Empties cells: how many pieces went.
    pub fn remove(ctx: &mut HostCtx, id: String, cells: Vec<i64>) -> Result<i64, String> {
        on(ctx, &id, |b| b.remove(&cells))
    }
    /// Pieces fall where nothing is under them: the cells where those that fell are now.
    pub fn fall(ctx: &mut HostCtx, id: String) -> Result<Vec<i64>, String> {
        on(ctx, &id, Board::fall)
    }
    /// New pieces of `kinds` kinds from above, after `fall`: their cells.
    pub fn refill(ctx: &mut HostCtx, id: String, kinds: i64) -> Result<Vec<i64>, String> {
        said(on(ctx, &id, |b| b.refill(kinds)))
    }
    /// Everything slides one way, `(-1, 0)` is left; two equal ones that meet become one of the next kind. True when something moved.
    pub fn slide(ctx: &mut HostCtx, id: String, dx: i64, dy: i64) -> Result<bool, String> {
        said(on(ctx, &id, |b| b.slide(dx, dy)))
    }
    /// The cells where the last slide made one of two.
    pub fn joined(ctx: &mut HostCtx, id: String) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| b.joined.clone())
    }
    /// Is there a slide that moves something?
    pub fn can_slide(ctx: &mut HostCtx, id: String) -> Result<bool, String> {
        on(ctx, &id, |b| b.can_slide())
    }
    /// A block, turned to the right. It is drawn with text, the top row first: `["#..", "###"]`.
    pub fn turn(_ctx: &mut HostCtx, block: Vec<String>) -> Vec<String> {
        turn(&block)
    }
    /// Is there room for the block with its lower left corner at this cell?
    pub fn fits(ctx: &mut HostCtx, id: String, cell: i64, shape: Vec<String>) -> Result<bool, String> {
        said(on(ctx, &id, |b| Ok(cell >= 0 && { let (x, y) = b.xy(cell); b.under(x, y, &block(&shape)?).is_some() })))
    }
    /// Puts a block down, with its lower left corner at this cell. False where it does not fit: then nothing changes.
    pub fn put(ctx: &mut HostCtx, id: String, cell: i64, shape: Vec<String>, kind: i64) -> Result<bool, String> {
        said(on(ctx, &id, |b| {
            let (x, y) = b.xy(cell);
            let Some(cells) = b.under(x, y, &block(&shape)?).filter(|_| cell >= 0) else { return Ok(false) };
            cells.into_iter().try_for_each(|c| b.set(c, kind)).map(|()| true)
        }))
    }
    /// Is there room for the block anywhere, as it is turned now?
    pub fn room_for(ctx: &mut HostCtx, id: String, shape: Vec<String>) -> Result<bool, String> {
        said(on(ctx, &id, |b| Ok(b.room_for(&block(&shape)?))))
    }
    /// The cells of the rows without a gap.
    pub fn full_rows(ctx: &mut HostCtx, id: String) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| b.full(true))
    }
    /// The cells of the columns without a gap.
    pub fn full_columns(ctx: &mut HostCtx, id: String) -> Result<Vec<i64>, String> {
        on(ctx, &id, |b| b.full(false))
    }
    /// Empty rows go and everything above comes down as it is, for blocks that fall: how many went.
    pub fn close_rows(ctx: &mut HostCtx, id: String) -> Result<i64, String> {
        on(ctx, &id, Board::close_rows)
    }
    /// The board as a text, for `save::set_string`.
    pub fn text(ctx: &mut HostCtx, id: String) -> Result<String, String> {
        on(ctx, &id, |b| b.text())
    }
    /// The board from a text of `text`. False when it is none, and the board stays as it was.
    pub fn read(ctx: &mut HostCtx, id: String, text: String) -> bool {
        let mut boards = ctx.world().resource_mut::<Boards>();
        let Some(b) = Board::read(&text, dice(&id)) else { return false };
        boards.all.insert(id, b);
        true
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.board: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Boards>();
    }
}
/// The text of `scripts/host.goboi`: the interface of `board` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.board (made by `cargo test` in crate/): the board module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board as it is seen, the top row first.
    fn board(rows: &[&str]) -> Board {
        let mut b = Board::new(rows[0].len() as i64, rows.len() as i64, Dice::of("test")).unwrap();
        let kinds = rows.iter().rev().flat_map(|r| r.chars());
        b.cells = kinds.map(|c| match c { '#' => WALL, '.' => 0, c => i64::from(c.to_digit(10).unwrap()) }).collect();
        b
    }
    fn seen(b: &Board) -> Vec<String> {
        let sign = |k: &i64| match *k { WALL => '#', 0 => '.', k => char::from_digit(k as u32, 10).unwrap() };
        b.cells.chunks(b.w as usize).rev().map(|r| r.iter().map(sign).collect()).collect()
    }
    fn rows(r: &[&str]) -> Vec<String> {
        r.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_new_board_has_no_line_and_a_move() {
        for seed in 0..60 {
            let mut b = Board::new(7, 8, Dice::of(&seed.to_string())).unwrap();
            b.set(10, WALL).unwrap();
            assert!(b.fill(3 + seed % 4).unwrap());
            assert!(b.lines(3).is_empty() && !b.cells.contains(&0) && b.get(10) == WALL);
            let (hint, kinds) = (b.hint(), sorted(&b));
            assert!(b.clone().swap(hint[0], hint[1]));
            let before = b.clone();
            assert!(b.shuffle(), "{seed}");
            assert!((0..56).all(|c| b.cells[c] == before.at(b.from[c].0, b.from[c].1)), "from where each came");
            assert!(b.lines(3).is_empty() && !b.hint().is_empty());
            assert_eq!(sorted(&b), kinds, "the same pieces");
        }
        assert!(Board::new(2, 2, Dice(1)).unwrap().fill(4) == Ok(false));
        assert!(Board::new(4, 4, Dice(1)).unwrap().fill(2).is_err() && Board::new(0, 4, Dice(1)).is_err());
    }
    fn sorted(b: &Board) -> Vec<i64> {
        let mut all = b.cells.clone();
        all.sort_unstable();
        all
    }

    #[test]
    fn a_swap_needs_a_line() {
        let mut b = board(&["1231", "2312", "1121"]);
        assert!(!b.swap(0, 1) && !b.swap(0, 2) && !b.swap(0, -4) && !b.swap(3, 4), "alike, far, beside the board, the next row");
        assert!(!b.swap(0, 4) && seen(&b) == rows(&["1231", "2312", "1121"]), "no line: {:?}", seen(&b));
        assert!(b.swap(2, 6), "{:?}", seen(&b));
        assert_eq!((seen(&b), b.lines(3)), (rows(&["1231", "2322", "1111"]), vec![0, 1, 2, 3]));
        assert_eq!((b.from[2], b.from[6]), ((2, 1), (2, 0)));
        assert_eq!(b.lines(5), Vec::<i64>::new());
        // an L is one find, each cell once
        assert_eq!(board(&["1.2", "1.3", "111"]).lines(3), [0, 1, 2, 3, 6]);
    }

    #[test]
    fn what_falls_and_what_comes() {
        let mut b = board(&["1#2", "..3", "4#.", "..."]);
        assert_eq!(b.fall(), [0, 2, 3, 5], "{:?}", seen(&b));
        assert_eq!(seen(&b), rows(&[".#.", "...", "1#2", "4.3"]));
        assert_eq!((b.from[3], b.from[5], b.from[0]), ((0, 3), (2, 3), (0, 1)));
        assert_eq!(b.refill(4).unwrap(), [6, 8, 9, 11], "under a wall nothing comes");
        assert_eq!((b.from[6], b.from[9]), ((0, 4), (0, 5)), "from above, one over the other");
        assert!(b.fall().is_empty());
    }

    #[test]
    fn groups_and_what_goes() {
        let mut b = board(&["1121", "2212", "1122"]);
        assert_eq!(b.group(2), [2, 3, 7]);
        assert_eq!(b.group(4), [4, 5]);
        assert_eq!((b.remove(&[2, 3, 7, 7, 99, -1]), b.group(2).len()), (3, 0));
    }

    #[test]
    fn a_slide_joins_each_once() {
        let mut b = board(&["1111", ".1.1", "2112", "1#1."]);
        assert!(b.slide(-1, 0).unwrap());
        assert_eq!(seen(&b), rows(&["22..", "2...", "222.", "1#1."]));
        assert_eq!(b.joined, [5, 8, 12, 13]);
        assert_eq!((b.from[5], b.from[13]), ((2, 1), (3, 3)));
        assert!(b.slide(1, 1).is_err());
        let mut full = board(&["12", "21"]);
        assert!(!full.can_slide() && !full.slide(0, -1).unwrap() && full.add(1) == Ok(-1));
        let mut up = board(&["..", "1.", "1."]);
        assert!(up.can_slide() && up.slide(0, 1).unwrap() && up.add(3).unwrap() != 4);
        assert_eq!(up.get(4), 2);
    }

    #[test]
    fn blocks() {
        let l = rows(&["#..", "###"]);
        assert_eq!(turn(&l), ["##", "#.", "#."]);
        assert_eq!((0..4).fold(l.clone(), |b, _| turn(&b)), l);
        let b = board(&["....", "1..1", "11.1"]);
        let (flat, hook) = (block(&l).unwrap(), block(&rows(&["##", ".#"])).unwrap());
        assert!(b.under(1, 0, &flat).is_none() && b.under(2, 1, &flat).is_none());
        assert_eq!(b.under(1, 0, &hook), Some(vec![2, 5, 6]));
        assert!(b.room_for(&hook) && !b.room_for(&flat) && block(&rows(&["..", ""])).is_err());
    }

    #[test]
    fn full_rows_go_and_the_rest_comes_down_whole() {
        let mut b = board(&["2...", "1111", "#.2.", "3#33"]);
        assert_eq!((b.full(true), b.full(false)), (vec![0, 2, 3, 8, 9, 10, 11], vec![0, 8, 12]));
        b.remove(&b.full(true));
        assert_eq!(b.close_rows(), 1, "a row with a wall stays: {:?}", seen(&b));
        assert_eq!(seen(&b), rows(&["....", "2...", "#.2.", ".#.."]));
        assert_eq!(b.from[8], (0, 3));
        assert_eq!(board(&["1#", "1."]).full(false), [0, 2]);
    }

    #[test]
    fn a_text_and_back() {
        let b = board(&["1#", ".2"]);
        assert_eq!(b.text(), "2x2:0,2,1,-1");
        assert_eq!(Board::read(&b.text(), Dice(1)).unwrap().cells, b.cells);
        for bad in ["", "2x2:1,2,3", "2x2:1,2,3,-7", "0x0:", "99999999999x9:1", "2x2"] {
            assert!(Board::read(bad, Dice(1)).is_none(), "{bad}");
        }
    }
}
