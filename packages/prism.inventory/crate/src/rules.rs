//! The rules of the bag, free of the engine: shaped items on a grid pack and on a hide laid out on the ground, strap slots,
//! the time it takes to reach each place, the weight that slows you down, the wear that breaks things, and the text a save keeps.
use std::collections::HashMap;

use bevy::prelude::Resource;

use crate::ItemDef;

/// The pack: columns and rows of its grid.
pub const PACK: (i32, i32) = (6, 4);
/// The hide laid open on the ground.
pub const HIDE: (i32, i32) = (6, 5);
/// How far from the laid hide the hero can still reach into it, in metres.
pub const REACH: f32 = 4.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Strap {
    Hands,
    Back,
    Belt,
    Hip,
}

impl Strap {
    pub const ALL: [Strap; 4] = [Strap::Hands, Strap::Back, Strap::Belt, Strap::Hip];

    /// How many slots the strap has in a row.
    pub fn capacity(self) -> i32 {
        match self {
            Strap::Hands => 2,
            Strap::Back => 2,
            Strap::Belt => 3,
            Strap::Hip => 1,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Strap::Hands => "hands",
            Strap::Back => "back",
            Strap::Belt => "belt",
            Strap::Hip => "hip",
        }
    }
    pub fn parse(text: &str) -> Option<Strap> {
        Strap::ALL.into_iter().find(|s| s.name() == text)
    }
    /// Seconds to take something from this strap.
    pub fn access(self) -> f32 {
        match self {
            Strap::Hands => 0.0,
            Strap::Back => 1.4,
            Strap::Belt => 0.7,
            Strap::Hip => 0.5,
        }
    }
    /// How many slots the item takes on this strap (0: it does not hang there).
    pub fn lug(self, def: &ItemDef) -> i32 {
        match self {
            Strap::Hands => i32::from(def.hands.max(1)),
            Strap::Back => i32::from(def.back),
            Strap::Belt => i32::from(def.belt),
            Strap::Hip => i32::from(def.hip),
        }
    }
}

/// What is worn on the body, one thing in each place (the straps hold what hangs).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Worn {
    Head,
    Chest,
    Arms,
    Legs,
}

impl Worn {
    pub const ALL: [Worn; 4] = [Worn::Head, Worn::Chest, Worn::Arms, Worn::Legs];

    pub fn name(self) -> &'static str {
        match self {
            Worn::Head => "head",
            Worn::Chest => "chest",
            Worn::Arms => "arms",
            Worn::Legs => "legs",
        }
    }
    pub fn parse(text: &str) -> Option<Worn> {
        Worn::ALL.into_iter().find(|w| w.name() == text)
    }
    /// Seconds to take it off and have it in the hands.
    pub fn access(self) -> f32 {
        match self {
            Worn::Head => 0.8,
            Worn::Arms => 2.5,
            Worn::Chest => 4.0,
            Worn::Legs => 3.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Pack(i32, i32),
    Hide(i32, i32),
    Strap(Strap, i32),
    Worn(Worn),
    Ground(f32, f32),
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub name: String,
    pub count: u32,
    pub rot: u8,
    pub place: Place,
    pub wear: f32,
}

/// Where `add` put what it was given.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Added {
    Stacked,
    Pack,
    Strap(Strap),
    Ground,
}

impl Added {
    pub fn word(self) -> &'static str {
        match self {
            Added::Stacked => "stacked",
            Added::Pack => "pack",
            Added::Strap(_) => "strap",
            Added::Ground => "ground",
        }
    }
}

/// The cells of a shape ("XX/X.") turned `rot` quarters, moved to the corner.
pub fn cells(shape: &str, rot: u8) -> Vec<(i32, i32)> {
    let mut c: Vec<(i32, i32)> = vec![];
    for (y, row) in shape.split('/').enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch == 'X' {
                c.push((x as i32, y as i32));
            }
        }
    }
    if c.is_empty() {
        c.push((0, 0));
    }
    for _ in 0..rot % 4 {
        c = c.iter().map(|&(x, y)| (-y, x)).collect();
    }
    let (mx, my) = (c.iter().map(|p| p.0).min().unwrap_or(0), c.iter().map(|p| p.1).min().unwrap_or(0));
    c.iter().map(|&(x, y)| (x - mx, y - my)).collect()
}

/// Width and height of a set of cells.
pub fn extent(c: &[(i32, i32)]) -> (i32, i32) {
    (c.iter().map(|p| p.0).max().unwrap_or(0) + 1, c.iter().map(|p| p.1).max().unwrap_or(0) + 1)
}

#[derive(Resource, Default)]
pub struct Inventory {
    /// The item definitions by name (filled by the plugin once the data assets are loaded).
    pub defs: HashMap<String, ItemDef>,
    pub ready: bool,
    pub pieces: Vec<Piece>,
    /// The hide lies open on the ground (its piece is on the ground at its place).
    pub laid: bool,
    /// Where the hero stands (metres, x and z): what does not fit is dropped around it, and the laid hide is reached from here.
    pub hero: (f32, f32),
    /// Changes every time the bag changes, so that the game redraws it.
    pub version: u32,
    saved: u32,
    /// A save has been read (or the bag emptied on purpose): from now on changes are worth writing.
    loaded: bool,
    drops: u32,
    pending: Option<String>,
}

impl Inventory {
    pub fn def(&self, name: &str) -> ItemDef {
        if let Some(d) = self.defs.get(name) {
            return d.clone();
        }
        if let Some((_, rest)) = name.split_once(' ')
            && let Some(d) = self.defs.get(rest)
        {
            let mut d = d.clone();
            d.name = name.to_string();
            return d;
        }
        let mut d = self.defs.get("material").cloned().unwrap_or_default();
        d.name = name.to_string();
        d
    }

    /// The bag changed since the last time this was asked (to write the save once, not every frame).
    pub fn take_changed(&mut self) -> bool {
        if !self.loaded {
            return false;
        }
        let changed = self.version != self.saved;
        self.saved = self.version;
        changed
    }

    pub fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    pub fn piece_cells(&self, idx: usize) -> Vec<(i32, i32)> {
        let p = &self.pieces[idx];
        cells(&self.def(&p.name).shape, p.rot)
    }

    pub fn hide_index(&self) -> Option<usize> {
        self.pieces.iter().position(|p| self.def(&p.name).kind == "hide")
    }

    /// Where the laid hide lies.
    pub fn hide_at(&self) -> Option<(f32, f32)> {
        if !self.laid {
            return None;
        }
        match self.pieces.get(self.hide_index()?)?.place {
            Place::Ground(x, z) => Some((x, z)),
            _ => None,
        }
    }

    pub fn hide_near(&self) -> bool {
        self.hide_at().is_some_and(|(x, z)| (x - self.hero.0).hypot(z - self.hero.1) <= REACH)
    }

    /// In the hands, on a strap, in the pack, or in a rolled hide that is itself carried.
    pub fn carried(&self, idx: usize) -> bool {
        match self.pieces[idx].place {
            Place::Pack(..) | Place::Strap(..) | Place::Worn(..) => true,
            Place::Ground(..) => false,
            Place::Hide(..) => self.hide_index().is_some_and(|h| !matches!(self.pieces[h].place, Place::Ground(..))),
        }
    }

    /// Carried, or lying on the hide laid within reach.
    pub fn reachable(&self, idx: usize) -> bool {
        match self.pieces[idx].place {
            Place::Hide(..) => self.carried(idx) || self.hide_near(),
            _ => self.carried(idx),
        }
    }

    pub fn kg(&self, idx: usize) -> f32 {
        let p = &self.pieces[idx];
        self.def(&p.name).weight * p.count as f32
    }

    pub fn carried_kg(&self) -> f32 {
        (0..self.pieces.len()).filter(|&i| self.carried(i)).map(|i| self.kg(i)).sum()
    }

    /// How fast the hero walks with this load: 1 up to 12 kg, then down to nothing at 34 kg.
    pub fn speed(&self) -> f32 {
        self.speed_felt(1.0)
    }

    /// The same, for a back that feels the load `felt` times (a strong one is below 1: 20 kg weighs as 16 on a back that feels 0.8).
    pub fn speed_felt(&self, felt: f32) -> f32 {
        let kg = self.carried_kg() * felt;
        let line = |a: f32, b: f32, from: f32, to: f32| from + (to - from) * ((kg - a) / (b - a)).clamp(0.0, 1.0);
        match kg {
            k if k <= 12.0 => 1.0,
            k if k <= 22.0 => line(12.0, 22.0, 1.0, 0.6),
            k if k <= 34.0 => line(22.0, 34.0, 0.6, 0.15),
            _ => 0.0,
        }
    }

    /// Seconds to take this piece into the hands from where it is.
    pub fn access(&self, idx: usize) -> f32 {
        match self.pieces[idx].place {
            Place::Strap(s, _) => s.access(),
            Place::Worn(w) => w.access(),
            Place::Ground(..) => 0.6,
            Place::Hide(..) => 0.8,
            Place::Pack(..) => 2.2 + 0.1 * self.pieces.iter().filter(|p| matches!(p.place, Place::Pack(..))).count() as f32,
        }
    }

    fn grid_ok(&self, idx: usize, x: i32, y: i32, rot: u8, size: (i32, i32), hide: bool) -> Result<(), String> {
        let mine = cells(&self.def(&self.pieces[idx].name).shape, rot);
        if mine.iter().any(|&(cx, cy)| x + cx < 0 || y + cy < 0 || x + cx >= size.0 || y + cy >= size.1) {
            return Err("It does not fit there".into());
        }
        for (i, other) in self.pieces.iter().enumerate() {
            let at = match other.place {
                Place::Pack(ox, oy) if !hide => (ox, oy),
                Place::Hide(ox, oy) if hide => (ox, oy),
                _ => continue,
            };
            if i == idx {
                continue;
            }
            let theirs = cells(&self.def(&other.name).shape, other.rot);
            if theirs.iter().any(|&(tx, ty)| mine.iter().any(|&(cx, cy)| at.0 + tx == x + cx && at.1 + ty == y + cy)) {
                return Err("Something is in the way".into());
            }
        }
        Ok(())
    }

    /// Whether the piece can go there turned `rot` quarters, or why not.
    pub fn can_place(&self, idx: usize, place: Place, rot: u8) -> Result<(), String> {
        let def = self.def(&self.pieces[idx].name);
        let flag = |f: &str| def.flags.iter().any(|x| x == f);
        let c = cells(&def.shape, rot);
        match place {
            Place::Ground(..) => {
                if def.kind == "hide" && self.laid { Err("Roll the hide up first".into()) } else { Ok(()) }
            }
            Place::Pack(x, y) => {
                if def.kind == "hide" && self.laid {
                    return Err("Roll the hide up first".into());
                }
                if flag("bare") {
                    return Err("A bare blade would cut the pack".into());
                }
                self.grid_ok(idx, x, y, rot, PACK, false)
            }
            Place::Hide(x, y) => {
                if !self.laid {
                    return Err("The hide is rolled up".into());
                }
                if def.kind == "hide" {
                    return Err("A hide cannot hold a hide".into());
                }
                if flag("cuts") {
                    return Err("It would cut the hide".into());
                }
                if flag("fragile") {
                    return Err("It would break on the hide".into());
                }
                let (w, h) = extent(&c);
                if w.max(h) > 3 {
                    return Err("Too long for the hide to wrap".into());
                }
                if flag("hard") && c.len() > 4 {
                    return Err("Too hard and bulky to wrap".into());
                }
                self.grid_ok(idx, x, y, rot, HIDE, true)
            }
            Place::Worn(w) => {
                if def.wear != w.name() {
                    return Err(if def.wear.is_empty() { "It is not worn".into() } else { format!("It is worn on the {}", def.wear) });
                }
                if self.pieces.iter().enumerate().any(|(i, o)| i != idx && o.place == Place::Worn(w)) {
                    return Err(format!("Something is worn on the {} already", w.name()));
                }
                Ok(())
            }
            Place::Strap(s, at) => {
                if def.kind == "hide" && self.laid {
                    return Err("Roll the hide up first".into());
                }
                let need = s.lug(&def);
                if need == 0 {
                    return Err(format!("It does not hang from the {} strap", s.name()));
                }
                if at < 0 || at + need > s.capacity() {
                    return Err("The strap has no room there".into());
                }
                for (i, other) in self.pieces.iter().enumerate() {
                    if let Place::Strap(os, oat) = other.place
                        && os == s
                        && i != idx
                    {
                        let n = s.lug(&self.def(&other.name));
                        if oat < at + need && at < oat + n {
                            return Err("The strap is taken there".into());
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// Puts the piece there (already checked).
    pub fn put(&mut self, idx: usize, place: Place, rot: u8) {
        let p = &mut self.pieces[idx];
        p.place = place;
        p.rot = rot;
        self.touch();
    }

    /// Whether `from` can be folded into `to`: the same name and room for one more.
    pub fn can_stack(&self, from: usize, to: usize) -> bool {
        from != to && self.pieces[from].name == self.pieces[to].name && self.pieces[to].count < self.def(&self.pieces[to].name).stack
    }

    /// Folds one piece into another of the same name.
    pub fn stack_into(&mut self, from: usize, to: usize) {
        let n = self.pieces[from].count;
        let room = self.def(&self.pieces[to].name).stack.saturating_sub(self.pieces[to].count);
        let moved = n.min(room);
        self.pieces[to].count += moved;
        if moved == n {
            self.pieces.remove(from);
        } else {
            self.pieces[from].count -= moved;
        }
        self.touch();
    }

    fn next_drop(&mut self) -> (f32, f32) {
        let n = self.drops;
        self.drops += 1;
        let a = n as f32 * 2.4;
        let r = 1.1 + 0.3 * (n % 3) as f32;
        (self.hero.0 + a.cos() * r, self.hero.1 + a.sin() * r)
    }

    /// One more of this item: stacked on one carried, or into the pack, or on a strap, or dropped on the ground round the hero.
    pub fn add(&mut self, name: &str) -> Added {
        if !self.ready {
            self.wait_for_data(&format!("{name}=1"));
            return Added::Pack;
        }
        let def = self.def(name);
        self.touch();
        for i in 0..self.pieces.len() {
            if self.pieces[i].name == name && self.pieces[i].count < def.stack && self.carried(i) {
                self.pieces[i].count += 1;
                return Added::Stacked;
            }
        }
        self.pieces.push(Piece { name: name.to_string(), count: 1, rot: 0, place: Place::Ground(0.0, 0.0), wear: 0.0 });
        let idx = self.pieces.len() - 1;
        for rot in 0..4 {
            for y in 0..PACK.1 {
                for x in 0..PACK.0 {
                    if self.can_place(idx, Place::Pack(x, y), rot).is_ok() {
                        self.put(idx, Place::Pack(x, y), rot);
                        return Added::Pack;
                    }
                }
            }
        }
        for s in [Strap::Belt, Strap::Hip, Strap::Back] {
            for at in 0..s.capacity() {
                if self.can_place(idx, Place::Strap(s, at), 0).is_ok() {
                    self.put(idx, Place::Strap(s, at), 0);
                    return Added::Strap(s);
                }
            }
        }
        let (x, z) = self.next_drop();
        self.put(idx, Place::Ground(x, z), 0);
        Added::Ground
    }

    /// The names of what is on a place of the body: "head", "chest", "arms" or "legs" (worn), or a strap ("hands", "back", "belt", "hip"), with commas; empty when nothing is there.
    pub fn on(&self, place: &str) -> String {
        let names: Vec<&str> = self
            .pieces
            .iter()
            .filter(|p| match p.place {
                Place::Worn(w) => w.name() == place,
                Place::Strap(s, _) => s.name() == place,
                _ => false,
            })
            .map(|p| p.name.as_str())
            .collect();
        names.join(", ")
    }

    /// Uses one up, from what can be reached: true if there was one.
    pub fn take(&mut self, name: &str) -> bool {
        let Some(i) = (0..self.pieces.len()).find(|&i| self.pieces[i].name == name && self.reachable(i)) else { return false };
        self.take_one(i);
        true
    }

    /// One of the piece is used up; true when the piece went with it.
    pub fn take_one(&mut self, idx: usize) -> bool {
        self.pieces[idx].count -= 1;
        self.touch();
        if self.pieces[idx].count == 0 {
            self.pieces.remove(idx);
            return true;
        }
        false
    }

    pub fn count(&self, name: &str) -> u32 {
        (0..self.pieces.len()).filter(|&i| self.pieces[i].name == name && self.reachable(i)).map(|i| self.pieces[i].count).sum()
    }

    /// The seconds to take one of these into the hands, from the nearest place that has it (-1: none).
    pub fn access_of(&self, name: &str) -> f32 {
        (0..self.pieces.len()).filter(|&i| self.pieces[i].name == name && self.reachable(i)).map(|i| self.access(i)).fold(-1.0, |a, b| if a < 0.0 || b < a { b } else { a })
    }

    /// How worn the most worn reachable piece of this name is: 0 as new, 1 about to break. -1 when there is none.
    pub fn wear_of(&self, name: &str) -> f32 {
        (0..self.pieces.len()).filter(|&i| self.pieces[i].name == name && self.reachable(i)).map(|i| self.pieces[i].wear).fold(-1.0, f32::max)
    }

    /// Wears one of these by a use.
    pub fn wear_use(&mut self, name: &str) -> bool {
        let Some(i) = (0..self.pieces.len()).find(|&i| self.pieces[i].name == name && self.reachable(i)) else { return false };
        let rate = self.def(name).wear_use;
        self.pieces[i].wear += rate;
        self.touch();
        true
    }

    /// Spreads the pieces of a hide that wore out on the ground round it.
    fn spill(&mut self, at: (f32, f32)) {
        let mut n = 0;
        for p in &mut self.pieces {
            if matches!(p.place, Place::Hide(..)) {
                let a = n as f32 * 1.7;
                p.place = Place::Ground(at.0 + a.cos() * 0.8, at.1 + a.sin() * 0.8);
                n += 1;
            }
        }
        self.laid = false;
    }

    /// Time passes: things wear out, faster on the ground. The names of what broke.
    pub fn tick(&mut self, dt: f32) -> Vec<String> {
        let mut broke = vec![];
        let mut i = 0;
        while i < self.pieces.len() {
            let def = self.def(&self.pieces[i].name);
            let weather = match self.pieces[i].place {
                Place::Ground(..) => 2.0,
                Place::Hide(..) => 1.4,
                _ => 1.0,
            };
            self.pieces[i].wear += def.wear_minute / 60.0 * weather * dt;
            if self.pieces[i].wear >= 1.0 {
                broke.push(self.pieces[i].name.clone());
                if def.kind == "hide" {
                    let at = if let Place::Ground(x, z) = self.pieces[i].place { (x, z) } else { self.hero };
                    self.spill(at);
                }
                self.pieces[i].wear = 0.0;
                if self.take_one(i) {
                    continue;
                }
            }
            i += 1;
        }
        broke
    }

    /// Lays the hide out at a place on the ground: seconds it takes.
    pub fn lay_hide(&mut self, at: (f32, f32)) -> Result<f32, String> {
        let Some(h) = self.hide_index() else { return Err("You carry no hide".into()) };
        if self.laid {
            return Err("The hide is already open".into());
        }
        let time = self.lay_time();
        self.pieces[h].place = Place::Ground(at.0, at.1);
        self.laid = true;
        self.touch();
        Ok(time)
    }

    fn on_hide(&self) -> f32 {
        self.pieces.iter().filter(|p| matches!(p.place, Place::Hide(..))).count() as f32
    }

    /// Seconds to unroll the hide, and to roll it up with what lies on it.
    pub fn lay_time(&self) -> f32 {
        1.5 + 0.35 * self.on_hide().clamp(1.0, 6.0)
    }

    pub fn roll_time(&self) -> f32 {
        2.0 + 0.4 * self.on_hide()
    }

    /// Rolls the laid hide up, what lies on it inside: seconds it takes.
    pub fn roll_hide(&mut self) -> Result<f32, String> {
        if !self.laid {
            return Err("The hide is not open".into());
        }
        if !self.hide_near() {
            return Err("The hide is too far to roll up".into());
        }
        let time = self.roll_time();
        self.laid = false;
        self.touch();
        Ok(time)
    }

    /// The bag as text for a save.
    pub fn dump(&self) -> String {
        let mut out: Vec<String> = vec![];
        if self.laid {
            out.push("@laid".into());
        }
        for p in &self.pieces {
            let place = match p.place {
                Place::Pack(x, y) => format!("P{x},{y}"),
                Place::Hide(x, y) => format!("H{x},{y}"),
                Place::Strap(s, at) => format!("S{}:{at}", s.name()),
                Place::Worn(w) => format!("W{}", w.name()),
                Place::Ground(x, z) => format!("G{x:.2},{z:.2}"),
            };
            out.push(format!("{}|{}|{}|{}|{:.3}", p.name, p.count, p.rot, place, p.wear));
        }
        out.join(";")
    }

    /// Reads a save. Before the item data is loaded the text waits (`settle`).
    pub fn restore(&mut self, text: &str) {
        if !self.ready {
            self.pending = Some(text.to_string());
            return;
        }
        self.pending = None;
        self.pieces.clear();
        self.laid = false;
        self.give_list_or_pieces(text);
        self.loaded = true;
        self.touch();
    }

    /// Takes the text that waited for the data.
    pub fn settle(&mut self) {
        if self.ready
            && let Some(text) = self.pending.take()
        {
            self.restore(&text);
        }
    }

    fn give_list_or_pieces(&mut self, text: &str) {
        for token in text.split(';').filter(|t| !t.is_empty()) {
            if token == "@laid" {
                self.laid = true;
            } else if let Some(piece) = parse_piece(token) {
                self.pieces.push(piece);
            } else if let Some((name, n)) = token.rsplit_once('=')
                && let Ok(n) = n.parse::<u32>()
            {
                for _ in 0..n {
                    self.add(name);
                }
            }
        }
    }

    fn wait_for_data(&mut self, text: &str) {
        self.pending = Some(match self.pending.take() {
            Some(before) => format!("{before};{text}"),
            None => text.to_string(),
        });
    }

    /// Gives a list "Name=n;Name=n" (the way tests and the first bag are written).
    pub fn give_list(&mut self, text: &str) {
        if !self.ready {
            self.wait_for_data(text);
            return;
        }
        self.give_list_or_pieces(text);
    }

    pub fn clear(&mut self) {
        self.pieces.clear();
        self.laid = false;
        self.pending = None;
        self.loaded = true;
        self.touch();
    }
}

fn parse_piece(token: &str) -> Option<Piece> {
    let mut f = token.split('|');
    let name = f.next()?.to_string();
    let count = f.next()?.parse().ok()?;
    let rot = f.next()?.parse().ok()?;
    let place = f.next()?;
    let wear = f.next()?.parse().ok()?;
    let pair = |t: &str| -> Option<(i32, i32)> {
        let (a, b) = t.split_once(',')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    let place = match place.chars().next()? {
        'P' => {
            let (x, y) = pair(&place[1..])?;
            Place::Pack(x, y)
        }
        'H' => {
            let (x, y) = pair(&place[1..])?;
            Place::Hide(x, y)
        }
        'S' => {
            let (s, at) = place[1..].split_once(':')?;
            Place::Strap(Strap::parse(s)?, at.parse().ok()?)
        }
        'W' => Place::Worn(Worn::parse(&place[1..])?),
        'G' => {
            let (x, z) = place[1..].split_once(',')?;
            Place::Ground(x.parse().ok()?, z.parse().ok()?)
        }
        _ => return None,
    };
    Some(Piece { name, count, rot, place, wear })
}
