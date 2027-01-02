//! `prism.wallet`: the coins of a game and what they buy. The Gobo host module `wallet`:
//!
//! * `earn(coin, n)`, `has(coin)`, `pay(coin, n)`;
//! * `price(thing, coin, n)`, `steps(thing, most, times)`, `cost`, `can_buy`, `buy`, `give`, `owns`, `level`;
//! * `wear(place, thing)`, `worn(place)`; `short(n)`.
//!
//! What the player has is in the save; the prices are the game's and are said at each start.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};

#[derive(Clone, Debug, PartialEq)]
struct Price {
    coin: String,
    first: i64,
    most: i64,
    times: f64,
}

impl Price {
    /// What the step after `level` costs; `None` when it was the last.
    fn after(&self, level: i64) -> Option<i64> {
        // (a float that is too large ends at the largest whole number)
        (level < self.most).then(|| (self.first as f64 * self.times.powf(level as f64)).round() as i64)
    }
}

/// The prices of the game.
#[derive(Resource, Debug, Default)]
pub struct Wallet {
    prices: HashMap<String, Price>,
}

/// Where it is written what the player has. A trait, so that the rules can be tried without a game.
trait Book {
    fn number(&self, key: &str) -> i64;
    fn text(&self, key: &str) -> String;
    fn write(&mut self, key: &str, v: SaveValue);
}

impl Book for GoboSave {
    fn number(&self, key: &str) -> i64 {
        self.get_int(key, 0).max(0)
    }
    fn text(&self, key: &str) -> String {
        self.get_string(key, "")
    }
    fn write(&mut self, key: &str, v: SaveValue) {
        self.set(key, v);
    }
}

fn coin(name: &str) -> String {
    format!("wallet.coin.{name}")
}
fn thing(name: &str) -> String {
    format!("wallet.thing.{name}")
}
fn place(name: &str) -> String {
    format!("wallet.worn.{name}")
}

fn earn(book: &mut impl Book, name: &str, n: i64) -> Result<(), String> {
    if n < 0 {
        return Err(format!("wallet::earn: {n} is less than nothing; `wallet::pay` takes coins away"));
    }
    let all = book.number(&coin(name)).saturating_add(n);
    book.write(&coin(name), SaveValue::Int(all));
    Ok(())
}

fn pay(book: &mut impl Book, name: &str, n: i64) -> Result<bool, String> {
    if n < 0 {
        return Err(format!("wallet::pay: {n} is less than nothing; `wallet::earn` gives coins"));
    }
    let left = book.number(&coin(name)) - n;
    if left >= 0 && n > 0 {
        book.write(&coin(name), SaveValue::Int(left));
    }
    Ok(left >= 0)
}

fn wear(book: &mut impl Book, at: &str, what: &str) -> Result<(), String> {
    if !what.is_empty() && book.number(&thing(what)) == 0 {
        return Err(format!("wallet::wear: the player does not have `{what}`; ask `wallet::owns` first"));
    }
    book.write(&place(at), SaveValue::Str(what.into()));
    Ok(())
}

impl Wallet {
    fn price(&mut self, what: &str, coin: &str, n: i64) -> Result<(), String> {
        if n < 0 {
            return Err(format!("wallet::price: `{what}` cannot cost {n}"));
        }
        let (most, times) = self.prices.get(what).map_or((1, 1.0), |p| (p.most, p.times));
        self.prices.insert(what.into(), Price { coin: coin.into(), first: n, most, times });
        Ok(())
    }

    fn steps(&mut self, what: &str, most: i64, times: f64) -> Result<(), String> {
        let p = self.prices.get_mut(what).ok_or_else(|| format!("wallet::steps: say the price of `{what}` first: `wallet::price`"))?;
        if most < 1 || !times.is_finite() || times < 1.0 {
            return Err(format!("wallet::steps: `{what}` is bought 1 time at the least, and the next step costs 1.0 times as much or more"));
        }
        (p.most, p.times) = (most, times);
        Ok(())
    }

    fn of(&self, what: &str) -> Result<&Price, String> {
        self.prices.get(what).ok_or_else(|| format!("wallet: `{what}` has no price; say it at the start: `wallet::price`"))
    }

    /// The coin and how many of it, for the next step.
    fn cost(&self, book: &impl Book, what: &str) -> Result<Option<(String, i64)>, String> {
        let p = self.of(what)?;
        Ok(p.after(book.number(&thing(what))).map(|n| (p.coin.clone(), n)))
    }

    fn can_buy(&self, book: &impl Book, what: &str) -> Result<bool, String> {
        Ok(self.cost(book, what)?.is_some_and(|(c, n)| book.number(&coin(&c)) >= n))
    }

    fn buy(&self, book: &mut impl Book, what: &str) -> Result<bool, String> {
        let Some((c, n)) = self.cost(book, what)? else { return Ok(false) };
        let paid = pay(book, &c, n)?;
        if paid {
            self.give(book, what);
        }
        Ok(paid)
    }

    /// One step more, up to the last. What has no price is had once.
    fn give(&self, book: &mut impl Book, what: &str) {
        let (level, most) = (book.number(&thing(what)), self.prices.get(what).map_or(1, |p| p.most));
        if level < most {
            book.write(&thing(what), SaveValue::Int(level + 1));
        }
    }
}

/// `1.2K`: cut, not rounded, so that nobody reads more than there is.
fn short(n: i64) -> String {
    let size = n.unsigned_abs();
    let sign = if n < 0 { "-" } else { "" };
    let steps = [(1_000_000_000_000_000_000, "Qi"), (1_000_000_000_000_000, "Qa"), (1_000_000_000_000, "T"), (1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    let Some((one, name)) = steps.into_iter().find(|(one, _)| size >= *one) else { return n.to_string() };
    let tenths = size / (one / 10);
    match (tenths / 10, tenths % 10) {
        (whole, tenth) if whole < 100 && tenth > 0 => format!("{sign}{whole}.{tenth}{name}"),
        (whole, _) => format!("{sign}{whole}{name}"),
    }
}

pub struct Api;

fn with<T>(ctx: &mut HostCtx, f: impl FnOnce(&mut Wallet, &mut GoboSave) -> T) -> T {
    ctx.world().resource_scope(|world, mut save: Mut<GoboSave>| f(&mut world.resource_mut::<Wallet>(), &mut save))
}

#[gobo::module(name = "wallet", ctx = HostCtx)]
impl Api {
    /// The player gets coins of this name.
    pub fn earn(ctx: &mut HostCtx, coin: String, n: i64) -> Result<(), String> {
        with(ctx, |_, save| earn(save, &coin, n))
    }
    /// How many the player has.
    pub fn has(ctx: &mut HostCtx, coin: String) -> i64 {
        with(ctx, |_, save| save.number(&self::coin(&coin)))
    }
    /// Takes coins. False when there are not enough: then none is taken.
    pub fn pay(ctx: &mut HostCtx, coin: String, n: i64) -> Result<bool, String> {
        with(ctx, |_, save| pay(save, &coin, n))
    }
    /// What a thing costs. Said at each start.
    pub fn price(ctx: &mut HostCtx, thing: String, coin: String, n: i64) -> Result<(), String> {
        with(ctx, |w, _| w.price(&thing, &coin, n))
    }
    /// The thing can be bought `most` times, and each time costs `times` as much as the one before.
    pub fn steps(ctx: &mut HostCtx, thing: String, most: i64, times: f64) -> Result<(), String> {
        with(ctx, |w, _| w.steps(&thing, most, times))
    }
    /// What the thing, or its next step, costs; 0 when there is nothing more to buy.
    pub fn cost(ctx: &mut HostCtx, thing: String) -> Result<i64, String> {
        with(ctx, |w, save| Ok(w.cost(save, &thing)?.map_or(0, |(_, n)| n)))
    }
    /// Is there something to buy, and enough to pay it?
    pub fn can_buy(ctx: &mut HostCtx, thing: String) -> Result<bool, String> {
        with(ctx, |w, save| w.can_buy(save, &thing))
    }
    /// Pays and gives the thing. False when there is not enough, or nothing more to buy.
    pub fn buy(ctx: &mut HostCtx, thing: String) -> Result<bool, String> {
        with(ctx, |w, save| w.buy(save, &thing))
    }
    /// Gives the thing, or its next step, without paying.
    pub fn give(ctx: &mut HostCtx, thing: String) {
        with(ctx, |w, save| w.give(save, &thing));
    }
    /// Does the player have it?
    pub fn owns(ctx: &mut HostCtx, thing: String) -> bool {
        with(ctx, |_, save| save.number(&self::thing(&thing)) > 0)
    }
    /// How many steps of it the player has.
    pub fn level(ctx: &mut HostCtx, thing: String) -> i64 {
        with(ctx, |_, save| save.number(&self::thing(&thing)))
    }
    /// The player has this on now, in this place (`"head"`); `""` takes it off.
    pub fn wear(ctx: &mut HostCtx, place: String, thing: String) -> Result<(), String> {
        with(ctx, |_, save| wear(save, &place, &thing))
    }
    /// What is on in this place, `""` for nothing.
    pub fn worn(ctx: &mut HostCtx, place: String) -> String {
        with(ctx, |_, save| save.text(&self::place(&place)))
    }
    /// A large number in a few signs: `1.2K`, `34.5M`.
    pub fn short(_ctx: &mut HostCtx, n: i64) -> String {
        short(n)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.wallet: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Wallet>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `wallet` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.wallet (made by `cargo test` in crate/): the wallet module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Paper(HashMap<String, SaveValue>);
    impl Book for Paper {
        fn number(&self, key: &str) -> i64 {
            match self.0.get(key) { Some(SaveValue::Int(n)) => *n, _ => 0 }
        }
        fn text(&self, key: &str) -> String {
            match self.0.get(key) { Some(SaveValue::Str(s)) => s.clone(), _ => String::new() }
        }
        fn write(&mut self, key: &str, v: SaveValue) {
            self.0.insert(key.into(), v);
        }
    }

    #[test]
    fn coins_come_and_go() {
        let mut p = Paper::default();
        earn(&mut p, "coins", 30).unwrap();
        assert_eq!((pay(&mut p, "coins", 31), p.number("wallet.coin.coins")), (Ok(false), 30), "nothing is taken");
        assert_eq!((pay(&mut p, "coins", 30), pay(&mut p, "coins", 0), pay(&mut p, "gems", 1)), (Ok(true), Ok(true), Ok(false)));
        assert!(earn(&mut p, "coins", -5).is_err() && pay(&mut p, "coins", -5).is_err(), "no coins from a minus");
        earn(&mut p, "coins", i64::MAX).unwrap();
        earn(&mut p, "coins", 1).unwrap();
        assert_eq!(p.number("wallet.coin.coins"), i64::MAX);
    }

    #[test]
    fn a_hat_is_bought_once() {
        let (mut w, mut p) = (Wallet::default(), Paper::default());
        w.price("hat", "coins", 250).unwrap();
        earn(&mut p, "coins", 600).unwrap();
        assert!(wear(&mut p, "head", "hat").is_err());
        assert_eq!((w.can_buy(&p, "hat"), w.buy(&mut p, "hat"), w.buy(&mut p, "hat")), (Ok(true), Ok(true), Ok(false)));
        assert_eq!((p.number(&coin("coins")), w.cost(&p, "hat"), w.can_buy(&p, "hat")), (350, Ok(None), Ok(false)));
        wear(&mut p, "head", "hat").unwrap();
        assert_eq!(p.text(&place("head")), "hat");
        wear(&mut p, "head", "").unwrap();
        assert_eq!(p.text(&place("head")), "");
        assert!(w.buy(&mut p, "scarf").is_err() && w.price("x", "coins", -1).is_err() && w.steps("x", 2, 2.0).is_err());
        w.give(&mut p, "scarf");
        w.give(&mut p, "scarf");
        assert_eq!(p.number(&thing("scarf")), 1);
    }

    #[test]
    fn steps_cost_more_and_more() {
        let (mut w, mut p) = (Wallet::default(), Paper::default());
        w.price("boots", "coins", 100).unwrap();
        w.steps("boots", 5, 1.5).unwrap();
        w.price("boots", "coins", 100).unwrap();
        earn(&mut p, "coins", 1319).unwrap();
        let costs: Vec<i64> = (0..5).map(|_| { let n = w.cost(&p, "boots").unwrap().unwrap().1; assert!(w.buy(&mut p, "boots").unwrap()); n }).collect();
        assert_eq!((costs, p.number(&coin("coins"))), (vec![100, 150, 225, 338, 506], 0));
        assert!(!w.buy(&mut p, "boots").unwrap() && w.steps("boots", 0, 1.5).is_err() && w.steps("boots", 5, 0.5).is_err());
        w.steps("boots", 100_000, 2.0).unwrap();
        p.write(&thing("boots"), SaveValue::Int(90_000));
        assert_eq!(w.cost(&p, "boots").unwrap().unwrap().1, i64::MAX, "no turn to a minus");
    }

    #[test]
    fn short_never_says_more() {
        let all = [0, 950, 999, 1000, 1250, 1999, 34_567, 999_999, 1_000_000, 123_456_789, i64::MAX, -1500];
        let want = ["0", "950", "999", "1K", "1.2K", "1.9K", "34.5K", "999K", "1M", "123M", "9.2Qi", "-1.5K"];
        assert_eq!(all.map(short), want);
        assert_eq!(short(i64::MIN), "-9.2Qi");
    }
}
