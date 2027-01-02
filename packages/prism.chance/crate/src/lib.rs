//! `prism.chance`: luck from scripts. The Gobo host module `chance`:
//!
//! * `table(id, names, weights)`, `draw(id)`, `promise(id, name, most)`: a loot table, and the rare thing in time;
//! * `bag(id, names)`, `take(id)`: everything once before anything twice;
//! * `seed(id, text)`, `number(id, from, to)`, `whole(id, from, to)`, `happens(id, part)`: numbers of their own for a level, a day;
//! * `today()`, `new_code()`: texts to make a seed of.
//!
//! The same seed gives the same numbers on every computer, phone and browser, and in every later version: [`Dice`] is not to change.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use chrono::Local;

/// SplitMix64. The numbers of a seed are shared between players: another generator would be another game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dice(u64);

impl Dice {
    /// From a text (FNV-1a).
    pub fn of(text: &str) -> Self {
        Dice(text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 to just under 1.
    fn part(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// From 0 to `n - 1`.
    fn below(&mut self, n: u64) -> u64 {
        ((u128::from(self.next()) * u128::from(n.max(1))) >> 64) as u64
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Table {
    names: Vec<String>,
    weights: Vec<f64>,
    /// The name that is promised, and after how many draws at the latest.
    promises: Vec<(String, u32)>,
}

impl Table {
    /// One of the names. `waited` tells for each promise how many draws went by without it.
    fn draw(&self, dice: &mut Dice, waited: &[u32]) -> usize {
        let due = self.promises.iter().zip(waited).find(|((_, most), w)| **w + 1 >= *most);
        if let Some(i) = due.and_then(|((name, _), _)| self.names.iter().position(|n| n == name)) {
            return i;
        }
        let mut at = dice.part() * self.weights.iter().sum::<f64>();
        for (i, w) in self.weights.iter().enumerate() {
            at -= w;
            if at < 0.0 {
                return i;
            }
        }
        // (a sum that was rounded up)
        self.weights.iter().rposition(|w| *w > 0.0).unwrap_or(0)
    }
}

#[derive(Clone, Debug)]
struct Bag {
    names: Vec<String>,
    left: Vec<usize>,
    last: Option<usize>,
}

impl Bag {
    fn take(&mut self, dice: &mut Dice) -> usize {
        if self.left.is_empty() {
            self.left = (0..self.names.len()).collect();
        }
        // the last of one round is not the first of the next
        let choices: Vec<usize> = (0..self.left.len()).filter(|i| self.left.len() == 1 || self.last != Some(self.left[*i])).collect();
        let one = self.left.remove(choices[dice.below(choices.len() as u64) as usize]);
        self.last = Some(one);
        one
    }
}

#[derive(Resource, Debug)]
pub struct Chance {
    tables: HashMap<String, Table>,
    bags: HashMap<String, Bag>,
    dice: HashMap<String, Dice>,
    /// What has no seed is different each time.
    start: u64,
}

impl Default for Chance {
    fn default() -> Self {
        Self { tables: HashMap::new(), bags: HashMap::new(), dice: HashMap::new(), start: Local::now().timestamp_micros() as u64 }
    }
}

impl Chance {
    fn dice(&mut self, id: &str) -> &mut Dice {
        let start = self.start;
        self.dice.entry(id.to_string()).or_insert_with(|| {
            let mut d = Dice(Dice::of(id).0 ^ start);
            d.next();
            d
        })
    }

    fn table(&mut self, id: &str, names: Vec<String>, weights: Vec<f64>) -> Result<(), String> {
        if names.is_empty() || names.len() != weights.len() {
            return Err(format!("chance::table: `{id}` has {} names and {} weights", names.len(), weights.len()));
        }
        if !weights.iter().all(|w| w.is_finite() && *w >= 0.0) || weights.iter().sum::<f64>() <= 0.0 {
            return Err(format!("chance::table: the weights of `{id}` are numbers from 0 up, and one is more than 0"));
        }
        let promises = self.tables.remove(id).map_or_else(Vec::new, |t| t.promises);
        let promises = promises.into_iter().filter(|(n, _)| names.contains(n)).collect();
        self.tables.insert(id.into(), Table { names, weights, promises });
        Ok(())
    }

    fn promise(&mut self, id: &str, name: &str, most: i64) -> Result<(), String> {
        let t = self.tables.get_mut(id).ok_or_else(|| format!("chance::promise: there is no table `{id}`"))?;
        if !t.names.iter().any(|n| n == name) {
            return Err(format!("chance::promise: the table `{id}` has no `{name}`"));
        }
        if most < 1 {
            return Err("chance::promise: the promise is kept within 1 draw at the least".into());
        }
        t.promises.retain(|(n, _)| n != name);
        t.promises.push((name.into(), most.min(i64::from(u32::MAX)) as u32));
        Ok(())
    }

    /// A name of the table. The promises are counted in `book`.
    fn draw(&mut self, id: &str, book: &mut impl Book) -> Result<String, String> {
        let t = self.tables.get(id).cloned().ok_or_else(|| format!("chance::draw: there is no table `{id}`"))?;
        let waited: Vec<u32> = t.promises.iter().map(|(n, _)| book.waited(&key(id, n))).collect();
        let name = t.names[t.draw(self.dice(id), &waited)].clone();
        for ((n, _), w) in t.promises.iter().zip(waited) {
            book.set(&key(id, n), if *n == name { 0 } else { w + 1 });
        }
        Ok(name)
    }

    fn bag(&mut self, id: &str, names: Vec<String>) -> Result<(), String> {
        if names.is_empty() {
            return Err(format!("chance::bag: `{id}` is empty"));
        }
        // the same bag again goes on where it was
        if self.bags.get(id).is_none_or(|b| b.names != names) {
            self.bags.insert(id.into(), Bag { names, left: Vec::new(), last: None });
        }
        Ok(())
    }

    fn take(&mut self, id: &str) -> Result<String, String> {
        let mut dice = *self.dice(id);
        let bag = self.bags.get_mut(id).ok_or_else(|| format!("chance::take: there is no bag `{id}`"))?;
        let one = bag.take(&mut dice);
        let name = bag.names[one].clone();
        self.dice.insert(id.into(), dice);
        Ok(name)
    }

    /// From here on the numbers of `id` are those of the text, which a player may have typed; a bag of that name is full again.
    fn seed(&mut self, id: &str, text: &str) {
        self.dice.insert(id.into(), Dice::of(&format!("{id}:{}", text.trim().to_uppercase())));
        if let Some(b) = self.bags.get_mut(id) {
            (b.left, b.last) = (Vec::new(), None);
        }
    }

    fn number(&mut self, id: &str, from: f64, to: f64) -> f64 {
        from + (to - from) * self.dice(id).part()
    }

    fn whole(&mut self, id: &str, from: i64, to: i64) -> i64 {
        let (from, to) = (from.min(to), from.max(to));
        let n = (to as i128 - from as i128 + 1).min(i128::from(u64::MAX)) as u64;
        (from as i128 + i128::from(self.dice(id).below(n))) as i64
    }

    /// Six signs without those that are taken for another (0 and O, 1 and I).
    fn code(&mut self) -> String {
        const SIGNS: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
        let dice = self.dice("chance.code");
        (0..6).map(|_| SIGNS[dice.below(SIGNS.len() as u64) as usize] as char).collect()
    }
}

fn key(id: &str, name: &str) -> String {
    format!("chance.{id}.{name}")
}

/// Where it is written how long a promise has waited.
trait Book {
    fn waited(&self, key: &str) -> u32;
    fn set(&mut self, key: &str, n: u32);
}

impl Book for GoboSave {
    fn waited(&self, key: &str) -> u32 {
        self.get_int(key, 0).clamp(0, i64::from(u32::MAX - 1)) as u32
    }
    fn set(&mut self, key: &str, n: u32) {
        if self.waited(key) != n {
            GoboSave::set(self, key, SaveValue::Int(i64::from(n)));
        }
    }
}

pub struct Api;

fn chance<'a>(ctx: &'a mut HostCtx) -> Mut<'a, Chance> {
    ctx.world().resource_mut::<Chance>()
}

#[gobo::module(name = "chance", ctx = HostCtx)]
impl Api {
    /// A table: a name for each thing, and how often it comes beside the others (80, 19, 1).
    pub fn table(ctx: &mut HostCtx, id: String, names: Vec<String>, weights: Vec<f64>) -> Result<(), String> {
        chance(ctx).table(&id, names, weights)
    }
    /// The thing `name` comes within `most` draws of the table at the latest. How long it has waited is in the save.
    pub fn promise(ctx: &mut HostCtx, id: String, name: String, most: i64) -> Result<(), String> {
        chance(ctx).promise(&id, &name, most)
    }
    /// One thing from a table.
    pub fn draw(ctx: &mut HostCtx, id: String) -> Result<String, String> {
        ctx.world().resource_scope(|world, mut save: Mut<GoboSave>| world.resource_mut::<Chance>().draw(&id, &mut *save))
    }
    /// A bag: `take` gives everything in it once, in any order, before it is filled again.
    pub fn bag(ctx: &mut HostCtx, id: String, names: Vec<String>) -> Result<(), String> {
        chance(ctx).bag(&id, names)
    }
    /// One thing out of a bag.
    pub fn take(ctx: &mut HostCtx, id: String) -> Result<String, String> {
        chance(ctx).take(&id)
    }
    /// From here on everything drawn under this name follows from the text: the same text gives the same, everywhere. Capital or small letters are one.
    pub fn seed(ctx: &mut HostCtx, id: String, text: String) {
        chance(ctx).seed(&id, &text);
    }
    /// A number from `from` to `to`.
    pub fn number(ctx: &mut HostCtx, id: String, from: f64, to: f64) -> f64 {
        chance(ctx).number(&id, from, to)
    }
    /// A whole number from `from` to `to`, both among them: a die is `whole("die", 1, 6)`.
    pub fn whole(ctx: &mut HostCtx, id: String, from: i64, to: i64) -> i64 {
        chance(ctx).whole(&id, from, to)
    }
    /// True in this part of the cases: 0.25 is one in four.
    pub fn happens(ctx: &mut HostCtx, id: String, part: f64) -> bool {
        chance(ctx).number(&id, 0.0, 1.0) < part
    }
    /// The day of the player's calendar, `"2027-01-02"`: the seed of a daily challenge.
    pub fn today(_ctx: &mut HostCtx) -> String {
        Local::now().format("%Y-%m-%d").to_string()
    }
    /// A new code of six signs, easy to read aloud: a seed a player can give to a friend.
    pub fn new_code(ctx: &mut HostCtx) -> String {
        chance(ctx).code()
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.chance: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Chance>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `chance` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.chance (made by `cargo test` in crate/): the chance module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Paper(HashMap<String, u32>);
    impl Book for Paper {
        fn waited(&self, key: &str) -> u32 {
            self.0.get(key).copied().unwrap_or(0)
        }
        fn set(&mut self, key: &str, n: u32) {
            self.0.insert(key.into(), n);
        }
    }

    fn names(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_seed_is_the_same_game_for_ever() {
        let mut c = Chance::default();
        c.seed("cave", "2027-01-02");
        // these numbers are in the hands of players: a change here breaks every code they gave away
        assert_eq!((0..8).map(|_| c.whole("cave", 1, 100)).collect::<Vec<_>>(), WRITTEN);
        let first = c.number("cave", 0.0, 1.0);
        c.seed("cave", "2027-01-02");
        for _ in 0..8 {
            c.whole("cave", 1, 100);
        }
        assert_eq!(c.number("cave", 0.0, 1.0), first);
        c.seed("cave", "ab3k9x");
        let code = c.whole("cave", 1, 1_000_000);
        c.seed("cave", " AB3K9X ");
        assert_eq!(c.whole("cave", 1, 1_000_000), code, "as a friend types it");
        c.seed("other", "2027-01-02");
        assert_ne!((0..8).map(|_| c.whole("other", 1, 100)).collect::<Vec<_>>(), WRITTEN, "two things of one day are not alike");
    }
    const WRITTEN: [i64; 8] = [84, 56, 44, 35, 97, 37, 1, 86];

    #[test]
    fn a_table_keeps_to_its_weights() {
        let (mut c, mut p) = (Chance::default(), Paper::default());
        c.seed("chest", "x");
        c.table("chest", names(&["coin", "gem", "never"]), vec![90.0, 10.0, 0.0]).unwrap();
        let drawn: Vec<String> = (0..20_000).map(|_| c.draw("chest", &mut p).unwrap()).collect();
        let gems = drawn.iter().filter(|n| *n == "gem").count();
        assert!((1_850..2_150).contains(&gems), "{gems}");
        assert!(!drawn.iter().any(|n| n == "never"));
    }

    #[test]
    fn a_promise_is_kept_and_remembered() {
        let (mut c, mut p) = (Chance::default(), Paper::default());
        let table = |c: &mut Chance| {
            c.table("chest", names(&["coin", "crown"]), vec![1.0, 0.0]).unwrap();
            c.promise("chest", "crown", 5).unwrap();
        };
        table(&mut c);
        let mut go = |c: &mut Chance, n: usize| (0..n).map(|_| c.draw("chest", &mut p).unwrap() == "crown").collect::<Vec<_>>();
        assert_eq!(go(&mut c, 6), [false, false, false, false, true, false]);
        // the game is closed and opened again
        let mut c = Chance::default();
        table(&mut c);
        table(&mut c);
        assert_eq!(go(&mut c, 4), [false, false, false, true]);
        assert!(c.promise("chest", "gem", 5).is_err());
    }

    #[test]
    fn a_bag_gives_everything_once_and_nothing_twice_in_a_row() {
        let mut c = Chance::default();
        let all = names(&["I", "O", "T", "S"]);
        c.bag("blocks", all.clone()).unwrap();
        let mut last = String::new();
        for _ in 0..200 {
            let mut round: Vec<String> = (0..4).map(|_| c.take("blocks").unwrap()).collect();
            assert_ne!(round[0], last);
            last = round[3].clone();
            round.sort();
            assert_eq!(round, names(&["I", "O", "S", "T"]));
            c.bag("blocks", all.clone()).unwrap();
        }
        c.bag("one", names(&["a"])).unwrap();
        assert_eq!((c.take("one").unwrap(), c.take("one").unwrap()), ("a".into(), "a".into()));
    }

    #[test]
    fn ends_and_mistakes() {
        let mut c = Chance::default();
        let die: Vec<i64> = (0..600).map(|_| c.whole("die", 6, 1)).collect();
        assert_eq!((die.iter().min(), die.iter().max()), (Some(&1), Some(&6)));
        assert_eq!(c.whole("die", 3, 3), 3);
        c.whole("die", i64::MIN, i64::MAX);
        assert!(c.table("t", names(&["a"]), vec![]).is_err());
        assert!(c.table("t", names(&["a"]), vec![0.0]).is_err());
        assert!(c.table("t", names(&["a", "b"]), vec![1.0, -1.0]).is_err());
        assert!(c.draw("t", &mut Paper::default()).is_err() && c.take("t").is_err() && c.bag("t", vec![]).is_err());
        let code = c.code();
        assert!(code.len() == 6 && !code.contains(['0', 'O', '1', 'I']) && code != c.code());
    }
}
