//! `prism.market`: prices that come from somewhere and say so.
//!
//! The package is generic: it knows goods, towns, buyers and counters, not bread or swords. A game gives it three JSON books (`goods`, `towns`, `shops`) and calls it:
//!
//! * **Selling** (`quote_sell`, `sell`). A craft says what a thing is worth *clean* (a cook reads the dish, a scribe the places of a map). The market multiplies that by
//!   six things and writes each one: the **quality** of the piece, the **name** of its maker in the trade, the **saturation** of the buyer (each unit already bought takes 8%
//!   off the next, the buyer uses a quarter of what he holds each day), the **need** of the town (a table by weekday and the *facts* the game reports: rain, a harvest, a
//!   hunt), the **place** (every town has its own table) and the **purse** (a buyer spends only so much a day: when it is gone he says come back tomorrow). The
//!   **Market scale** buys any basic good at 40% up to a few days a day, and no price falls under it. A quote sale pays 5% to the town and burns 5%.
//! * **Buying** (`ask`, `take`). A counter has stock that comes back by day, a base price, and the same need and place; sold out is sold out.
//! * **Time** (`advance`): a new day empties the purses, lets the buyers eat what they hold, refills the counters and lets the old facts go.
//! * **What was seen** (`seen`): the last price the player saw at each counter and buyer, with the day: news is worth money.
//!
//! All state is in a [`Store`] (the game's save, in the keys `mkt.*`; a map in the tests). The Gobo module `market` is what scripts use.
use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use serde::Deserialize;

// ---- the numbers of the rules

/// The share of a sale that goes to the town, and the share that burns.
pub const TAX_TOWN: f32 = 0.05;
pub const TAX_BURN: f32 = 0.05;
/// Each unit a buyer has taken takes this much off the next one.
pub const SATURATION_STEP: f32 = 0.92;
/// No saturation goes under this.
pub const SATURATION_FLOOR: f32 = 0.35;
/// The share of what a buyer holds that he uses each day.
pub const EATEN_PER_DAY: f32 = 0.25;
/// What the need of a town may do to a price, all reasons together.
pub const NEED_LOW: f32 = 0.8;
pub const NEED_HIGH: f32 = 1.6;
/// What quality does to a price: from the crudest piece to the finest.
pub const QUALITY_LOW: f32 = 0.7;
pub const QUALITY_HIGH: f32 = 1.4;

/// The name of a maker in a trade, in words, with what it does to a price.
pub const MARKS: [(&str, f32); 4] = [("doubted", 0.85), ("new", 1.0), ("known", 1.12), ("sought", 1.25)];

pub fn mark_factor(word: &str) -> f32 {
    MARKS.iter().find(|(w, _)| *w == word).map_or(1.0, |(_, f)| *f)
}

/// What a quality from 0 to 1 does to a price.
pub fn quality_factor(quality: f32) -> f32 {
    QUALITY_LOW + (QUALITY_HIGH - QUALITY_LOW) * quality.clamp(0.0, 1.0)
}

/// How a quality from 0 to 1 is said.
pub fn quality_word(quality: f32) -> &'static str {
    match quality {
        q if q < 0.25 => "crude",
        q if q < 0.5 => "plain",
        q if q < 0.75 => "good",
        _ => "fine",
    }
}

// ---- the data of a game

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// What the Market scale buys: food, bars, planks, hides.
    Basic,
    #[default]
    Craft,
    /// A work done for the buyer: it does not saturate, it has a queue.
    Service,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Good {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub class: Class,
    /// The trade the maker belongs to (the name in it moves the price).
    #[serde(default)]
    pub trade: String,
    /// What one unit is worth clean, when the caller does not say.
    #[serde(default)]
    pub clean: f32,
    /// The names of the game's items that are this good (the scale reads the bag by them).
    #[serde(default)]
    pub items: Vec<String>,
}

/// A thing a town asks more of or less of when a fact of the game is on.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct FactRule {
    pub fact: String,
    /// The fact counts from this value up.
    #[serde(default = "one")]
    pub min: f32,
    /// What the need is multiplied by while the fact is on (1 when the rule moves with `per`).
    #[serde(default = "one")]
    pub factor: f32,
    /// A need that moves with the fact: each unit of it adds this much (0.1: three places make x1.3), up to `cap` units (0: no cap). `{n}` in `why` is the units counted.
    #[serde(default)]
    pub per: f32,
    #[serde(default)]
    pub cap: f32,
    /// The reason, as it is written to the player.
    pub why: String,
}

impl FactRule {
    /// The factor of the rule for the value of its fact, and the reason with `{n}` filled in.
    pub fn applied(&self, value: f32) -> (f32, String) {
        if self.per <= 0.0 {
            return (self.factor, self.why.clone());
        }
        let n = if self.cap > 0.0 { value.min(self.cap) } else { value };
        (self.factor * (1.0 + self.per * n), self.why.replace("{n}", &format!("{}", n.round() as i64)))
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Need {
    pub good: String,
    /// A table by day of the week (the day counts from 0): the market day, the day the guards are paid.
    #[serde(default)]
    pub days: Vec<f32>,
    #[serde(default)]
    pub day_why: String,
    #[serde(default)]
    pub facts: Vec<FactRule>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Town {
    pub id: String,
    pub name: String,
    /// What a good is worth here against another town (1 when absent).
    #[serde(default)]
    pub place: BTreeMap<String, f32>,
    #[serde(default)]
    pub place_why: BTreeMap<String, String>,
    #[serde(default)]
    pub need: Vec<Need>,
}

/// What a buyer takes.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Want {
    pub good: String,
    /// What this buyer pays for it against the clean value.
    #[serde(default = "one")]
    pub pay: f32,
    /// A tip or a fee is not a sale: no tax.
    #[serde(default = "yes")]
    pub taxed: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Buyer {
    pub id: String,
    pub name: String,
    pub town: String,
    /// The place of the game where they are.
    #[serde(default)]
    pub place: String,
    /// Days of life they spend a day.
    pub purse: f32,
    #[serde(default)]
    pub wants: Vec<Want>,
    /// The Market scale: takes every basic good, at `pay` of its value.
    #[serde(default)]
    pub any_basic: bool,
    #[serde(default = "one")]
    pub pay: f32,
    /// A buyer the town does not see (a hidden stall): the town takes no share of what he pays, the flame still burns its own.
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Stock {
    pub good: String,
    /// Days of life a unit costs.
    pub price: f32,
    /// Units on the shelf at most (0: no limit).
    #[serde(default)]
    pub cap: i64,
    /// Units that come back each day (the cap when absent).
    #[serde(default)]
    pub restock: i64,
    /// What the counter says when it is out.
    #[serde(default)]
    pub out: String,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Counter {
    pub id: String,
    pub name: String,
    pub town: String,
    #[serde(default)]
    pub place: String,
    pub goods: Vec<Stock>,
}

fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct GoodsFile {
    goods: Vec<Good>,
}
#[derive(Deserialize)]
struct TownsFile {
    towns: Vec<Town>,
}
#[derive(Deserialize)]
struct ShopsFile {
    #[serde(default)]
    buyers: Vec<Buyer>,
    #[serde(default)]
    counters: Vec<Counter>,
}

// ---- where the state lives

/// Where the state of the market is kept: the game's save, or a map in a test.
pub trait Store {
    fn text(&self, key: &str) -> String;
    fn set_text(&mut self, key: &str, value: &str);
}

impl Store for GoboSave {
    fn text(&self, key: &str) -> String {
        self.get_string(key, "")
    }
    fn set_text(&mut self, key: &str, value: &str) {
        self.set(key, SaveValue::Str(value.to_string()));
    }
}

/// A store in memory.
#[derive(Default, Clone, Debug)]
pub struct MapStore(pub BTreeMap<String, String>);

impl Store for MapStore {
    fn text(&self, key: &str) -> String {
        self.0.get(key).cloned().unwrap_or_default()
    }
    fn set_text(&mut self, key: &str, value: &str) {
        self.0.insert(key.to_string(), value.to_string());
    }
}

fn getf(s: &dyn Store, key: &str) -> f32 {
    s.text(key).parse().unwrap_or(0.0)
}
fn setf(s: &mut dyn Store, key: &str, value: f32) {
    s.set_text(key, &format!("{value:.4}"));
}
fn addf(s: &mut dyn Store, key: &str, delta: f32) {
    let now = getf(s, key);
    setf(s, key, now + delta);
}
fn k_sat(buyer: &str, good: &str) -> String {
    format!("mkt.sat.{buyer}.{good}")
}
fn k_spent(buyer: &str) -> String {
    format!("mkt.spent.{buyer}")
}
fn k_stock(counter: &str, good: &str) -> String {
    format!("mkt.stock.{counter}.{good}")
}
fn k_shut(who: &str) -> String {
    format!("mkt.shut.{who}")
}
fn k_hold(counter: &str, good: &str) -> String {
    format!("mkt.hold.{counter}.{good}")
}
fn k_fact(name: &str) -> String {
    format!("mkt.fact.{name}")
}
fn k_mark(trade: &str) -> String {
    format!("mkt.mark.{trade}")
}
fn k_age(town: &str) -> String {
    format!("mkt.age.{town}")
}
fn k_seen(who: &str, good: &str) -> String {
    format!("mkt.seen.{who}.{good}")
}

// ---- a quote, with its reasons

/// One thing that moved a price, and how it is said.
#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    pub factor: f32,
    pub text: String,
}

impl Reason {
    pub fn line(&self) -> String {
        format!("{} x{:.2}", self.text, self.factor)
    }
}

/// What a price is and why. `refusal` is empty when the trade can be done.
#[derive(Clone, Debug, Default)]
pub struct Quote {
    /// The one who buys or sells, and the good, by name.
    pub who: String,
    pub good: String,
    /// The clean value the craft said.
    pub base: f32,
    /// What the buyer pays before the tax (selling), or what the counter asks for all the units (buying).
    pub price: f32,
    /// What the seller keeps (selling).
    pub net: f32,
    pub town_tax: f32,
    pub burned: f32,
    /// The purse left today after this sale (selling), or the units left on the shelf (buying; -1 without a limit).
    pub left: f32,
    pub reasons: Vec<Reason>,
    pub refusal: String,
    /// A sale (a buyer's quote) and not a purchase (a counter's).
    pub sale: bool,
}

impl Quote {
    /// What to tell the player about the trade, whichever it was.
    pub fn say(&self) -> String {
        if self.sale { self.say_sell() } else { self.say_buy() }
    }
    pub fn ok(&self) -> bool {
        self.refusal.is_empty()
    }
    /// Each reason on a line.
    pub fn lines(&self) -> Vec<String> {
        self.reasons.iter().map(Reason::line).collect()
    }
    /// The reasons in one breath: "a good piece x1.12 · Bram has already taken 3 today x0.78".
    pub fn why(&self) -> String {
        self.lines().join(" · ")
    }
    /// What to tell the player about a sale.
    pub fn say_sell(&self) -> String {
        if !self.ok() {
            return self.refusal.clone();
        }
        let tax = if self.town_tax + self.burned > 0.0 { format!(", {:.1}d of tax taken", self.town_tax + self.burned) } else { String::new() };
        let why = if self.reasons.is_empty() { String::new() } else { format!(" Why: {}.", self.why()) };
        format!("{} pays {:.1}d for {} (worth {:.1}d clean{tax}).{why}", self.who, self.net, self.good, self.base)
    }
    /// What to tell the player about a purchase.
    pub fn say_buy(&self) -> String {
        if !self.ok() {
            return self.refusal.clone();
        }
        let why = if self.reasons.is_empty() { String::new() } else { format!(" Why: {}.", self.why()) };
        format!("{} asks {:.1}d for {}.{why}", self.who, self.price, self.good)
    }
}

/// The last price the player saw, at a counter or with a buyer.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub who: String,
    pub good: String,
    /// "sells" at a counter, "buys" with a buyer.
    pub kind: &'static str,
    pub price: f32,
    pub day: i64,
}

// ---- the book

#[derive(Resource, Default, Clone, Debug)]
pub struct Market {
    pub goods: Vec<Good>,
    pub towns: Vec<Town>,
    pub buyers: Vec<Buyer>,
    pub counters: Vec<Counter>,
    /// The town the player is in.
    pub town: String,
    /// What the last quote said (for the scripts).
    pub last: Quote,
}

impl Market {
    pub fn load(&mut self, goods: &str, towns: &str, shops: &str) -> Result<(), String> {
        let g: GoodsFile = serde_json::from_str(goods).map_err(|e| format!("goods: {e}"))?;
        let t: TownsFile = serde_json::from_str(towns).map_err(|e| format!("towns: {e}"))?;
        let s: ShopsFile = serde_json::from_str(shops).map_err(|e| format!("shops: {e}"))?;
        (self.goods, self.towns, self.buyers, self.counters) = (g.goods, t.towns, s.buyers, s.counters);
        if self.town.is_empty() {
            self.town = self.towns.first().map(|t| t.id.clone()).unwrap_or_default();
        }
        self.check()
    }

    /// The data hangs together: ids are not repeated and everything named exists.
    pub fn check(&self) -> Result<(), String> {
        fn dup<'a>(ids: impl Iterator<Item = &'a str>, what: &str) -> Result<(), String> {
            let mut seen: Vec<&str> = vec![];
            for id in ids {
                if seen.contains(&id) {
                    return Err(format!("{what} {id} twice"));
                }
                seen.push(id);
            }
            Ok(())
        }
        dup(self.goods.iter().map(|g| g.id.as_str()), "good")?;
        dup(self.towns.iter().map(|t| t.id.as_str()), "town")?;
        dup(self.buyers.iter().map(|b| b.id.as_str()), "buyer")?;
        dup(self.counters.iter().map(|c| c.id.as_str()), "counter")?;
        for t in &self.towns {
            for n in &t.need {
                self.good(&n.good).ok_or_else(|| format!("town {} needs {}, which is no good", t.id, n.good))?;
                for f in &n.facts {
                    if f.factor <= 0.0 || f.per < 0.0 || f.why.is_empty() {
                        return Err(format!("town {}: the fact {} for {} needs a factor over 0 and a reason", t.id, f.fact, n.good));
                    }
                }
            }
            for g in t.place.keys() {
                self.good(g).ok_or_else(|| format!("town {}: the place table names {g}, which is no good", t.id))?;
            }
        }
        for b in &self.buyers {
            self.town_of(&b.town).ok_or_else(|| format!("buyer {} is of no town ({})", b.id, b.town))?;
            if b.purse < 0.0 {
                return Err(format!("buyer {} has a negative purse", b.id));
            }
            for w in &b.wants {
                self.good(&w.good).ok_or_else(|| format!("buyer {} wants {}, which is no good", b.id, w.good))?;
            }
        }
        for c in &self.counters {
            self.town_of(&c.town).ok_or_else(|| format!("counter {} is of no town ({})", c.id, c.town))?;
            for st in &c.goods {
                self.good(&st.good).ok_or_else(|| format!("counter {} sells {}, which is no good", c.id, st.good))?;
            }
        }
        Ok(())
    }

    pub fn good(&self, id: &str) -> Option<&Good> {
        self.goods.iter().find(|g| g.id == id)
    }
    /// What a name of the game means in the town the player is in. The first town of the book is the game's own, and its counters and buyers have the names the scripts use (`scale`,
    /// `bakery`); any other town keeps its own under `<town>_<name>` (its own stock, purse and prices), and a name it has no such thing for is the first town's.
    pub fn local(&self, id: &str) -> String {
        if self.town.is_empty() || self.towns.first().is_some_and(|t| t.id == self.town) {
            return id.to_string();
        }
        let scoped = format!("{}_{id}", self.town);
        if self.counters.iter().any(|c| c.id == scoped) || self.buyers.iter().any(|b| b.id == scoped) { scoped } else { id.to_string() }
    }

    pub fn town_of(&self, id: &str) -> Option<&Town> {
        self.towns.iter().find(|t| t.id == id)
    }
    pub fn buyer(&self, id: &str) -> Option<&Buyer> {
        self.buyers.iter().find(|b| b.id == id)
    }
    pub fn counter(&self, id: &str) -> Option<&Counter> {
        self.counters.iter().find(|c| c.id == id)
    }
    /// The good that an item of the game is, by the item's name.
    pub fn good_of_item(&self, item: &str) -> Option<&Good> {
        self.goods.iter().find(|g| g.items.iter().any(|i| i == item))
    }
    /// The Market scale of a town.
    pub fn scale(&self, town: &str) -> Option<&Buyer> {
        self.buyers.iter().find(|b| b.any_basic && b.town == town)
    }

    // ---- time and facts

    /// The day the market is at (0 before it was told).
    pub fn today(s: &dyn Store) -> i64 {
        s.text("mkt.day").parse().unwrap_or(0)
    }

    /// Takes the market to this day: the purses are empty again, the buyers have eaten a quarter of what they held for each day that went by, the counters have
    /// what came back, and the facts that ended are gone. Returns how many days went by. The first call only says which day it is.
    pub fn advance(&self, s: &mut dyn Store, to: i64) -> i64 {
        if s.text("mkt.day").is_empty() {
            s.set_text("mkt.day", &to.to_string());
            return 0;
        }
        let from = Self::today(s);
        if to <= from {
            return 0;
        }
        let passed = to - from;
        let kept = (1.0 - EATEN_PER_DAY).powi(passed.min(60) as i32);
        for b in &self.buyers {
            setf(s, &k_spent(&b.id), 0.0);
            for w in &b.wants {
                let key = k_sat(&b.id, &w.good);
                let held = getf(s, &key);
                if held > 0.0 {
                    setf(s, &key, held * kept);
                }
            }
        }
        for c in &self.counters {
            for st in &c.goods {
                if st.cap == 0 {
                    continue;
                }
                let key = k_stock(&c.id, &st.good);
                let have = self.stock_raw(s, st, &key);
                let back = if st.restock == 0 { st.cap } else { st.restock };
                let now = (have + back * passed).min(st.cap);
                s.set_text(&key, &now.to_string());
            }
        }
        s.set_text("mkt.day", &to.to_string());
        passed
    }

    /// Sets a fact of the game for this many days (today counts as the first): `rain` 1, `harvest` 3. The value is what the town's rules compare with their `min`.
    pub fn fact_set(s: &mut dyn Store, name: &str, value: f32, days: i64) {
        let until = Self::today(s) + days.max(1);
        s.set_text(&k_fact(name), &format!("{value:.3}|{until}"));
    }
    /// Adds to a fact (the animals hunted) and keeps it for this many days from now.
    pub fn fact_add(s: &mut dyn Store, name: &str, more: f32, days: i64) {
        let now = Self::fact_value(s, name);
        Self::fact_set(s, name, now + more, days);
    }
    pub fn fact_clear(s: &mut dyn Store, name: &str) {
        s.set_text(&k_fact(name), "");
    }
    /// The value of a fact today, 0 when it is not on.
    pub fn fact_value(s: &dyn Store, name: &str) -> f32 {
        let raw = s.text(&k_fact(name));
        let Some((value, until)) = raw.split_once('|') else { return 0.0 };
        if until.parse::<i64>().unwrap_or(0) > Self::today(s) { value.parse().unwrap_or(0.0) } else { 0.0 }
    }

    /// The name of a maker in a trade, in a word of [`MARKS`].
    pub fn set_mark(s: &mut dyn Store, trade: &str, word: &str) {
        s.set_text(&k_mark(trade), word);
    }
    pub fn mark(s: &dyn Store, trade: &str) -> String {
        let word = s.text(&k_mark(trade));
        if MARKS.iter().any(|(w, _)| *w == word) { word } else { "new".to_string() }
    }

    /// How many days old the news of a town is (a peddler brings what a town paid when he left it): its table of the week is read that many days back and no fact
    /// of the game counts. 0 for a town one stands in.
    pub fn set_news_age(s: &mut dyn Store, town: &str, days: i64) {
        s.set_text(&k_age(town), &days.max(0).to_string());
    }
    pub fn news_age(s: &dyn Store, town: &str) -> i64 {
        s.text(&k_age(town)).parse().unwrap_or(0)
    }

    // ---- the factors

    /// The need of a town for a good today, with the reasons (each fact that is on, the table of the day), kept inside what a town may ask.
    fn need(&self, s: &dyn Store, town: &str, good: &str, reasons: &mut Vec<Reason>) -> f32 {
        let Some(t) = self.town_of(town) else { return 1.0 };
        let age = Self::news_age(s, town);
        let day = Self::today(s) - age;
        let mut total = 1.0;
        let mut found: Vec<Reason> = vec![];
        if age > 0 && t.need.iter().any(|n| n.good == good) {
            found.push(Reason { factor: 1.0, text: format!("what {} paid {age} days ago: it may have moved since", t.name) });
        }
        for n in t.need.iter().filter(|n| n.good == good) {
            if !n.days.is_empty() {
                let f = n.days[(day.rem_euclid(n.days.len() as i64)) as usize];
                if (f - 1.0).abs() > 0.005 {
                    total *= f;
                    found.push(Reason { factor: f, text: if n.day_why.is_empty() { "the day of the week".into() } else { n.day_why.clone() } });
                }
            }
            for rule in n.facts.iter().filter(|_| age == 0) {
                let value = Self::fact_value(s, &rule.fact);
                if value >= rule.min.max(f32::MIN_POSITIVE) {
                    let (factor, why) = rule.applied(value);
                    total *= factor;
                    found.push(Reason { factor, text: why });
                }
            }
        }
        let clamped = total.clamp(NEED_LOW, NEED_HIGH);
        reasons.extend(found);
        if (clamped - total).abs() > 0.001 {
            reasons.push(Reason { factor: clamped / total, text: format!("a town never asks more than x{NEED_HIGH} or less than x{NEED_LOW}") });
        }
        clamped
    }

    /// What a town asks for a good today and why: a game that makes orders from the need reads it here (1 when nothing moves it).
    pub fn need_for(&self, s: &dyn Store, town: &str, good: &str) -> (f32, Vec<Reason>) {
        let mut reasons = vec![];
        let f = self.need(s, town, good, &mut reasons);
        (f, reasons)
    }

    /// What a good is worth in this town against another.
    fn place(&self, town: &str, good: &str, reasons: &mut Vec<Reason>) -> f32 {
        let Some(t) = self.town_of(town) else { return 1.0 };
        let f = t.place.get(good).copied().unwrap_or(1.0);
        if (f - 1.0).abs() > 0.005 {
            reasons.push(Reason { factor: f, text: t.place_why.get(good).cloned().unwrap_or_else(|| format!("what {} is worth in {}", self.good(good).map_or(good, |g| g.name.as_str()), t.name)) });
        }
        f
    }

    /// The units a buyer holds of a good, after what he ate.
    pub fn held(&self, s: &dyn Store, buyer: &str, good: &str) -> f32 {
        getf(s, &k_sat(buyer, good))
    }
    pub fn purse_left(&self, s: &dyn Store, buyer: &str) -> f32 {
        self.buyer(buyer).map_or(0.0, |b| (b.purse - getf(s, &k_spent(buyer))).max(0.0))
    }

    // ---- selling

    /// What a buyer would pay for one unit of a good that a craft reads as worth `clean` days, of a piece of this `quality` (0 to 1; below 0 says the craft
    /// has no quality to tell and the price keeps its own). Nothing changes.
    pub fn quote_sell(&self, s: &dyn Store, buyer: &str, good: &str, clean: f32, quality: f32) -> Quote {
        let mut q = Quote { sale: true, ..Quote::default() };
        let (Some(b), Some(g)) = (self.buyer(buyer), self.good(good)) else {
            q.refusal = "Nobody here buys that.".into();
            return q;
        };
        q.who = b.name.clone();
        q.good = g.name.clone();
        if let Some(why) = Self::shut_reason(s, buyer) {
            q.refusal = why;
            return q;
        }
        let want = b.wants.iter().find(|w| w.good == g.id);
        let scale = b.any_basic && g.class == Class::Basic;
        if want.is_none() && !scale {
            q.refusal = format!("{} does not buy {}.", b.name, g.name.to_lowercase());
            return q;
        }
        let (pay, taxed) = if scale { (b.pay, true) } else { want.map_or((1.0, true), |w| (w.pay * b.pay, w.taxed)) };
        let base = if clean > 0.0 { clean } else { g.clean };
        q.base = base;
        let mut price = base * pay;
        if (pay - 1.0).abs() > 0.005 {
            q.reasons.push(Reason { factor: pay, text: if scale { "the scale pays a share of the clean value".into() } else { format!("{} pays {}% of what it is worth", b.name, (pay * 100.0).round()) } });
        }
        if quality >= 0.0 {
            let f = quality_factor(quality);
            price *= f;
            q.reasons.push(Reason { factor: f, text: format!("a {} piece", quality_word(quality)) });
        }
        if !g.trade.is_empty() && !scale {
            let word = Self::mark(s, &g.trade);
            let f = mark_factor(&word);
            if (f - 1.0).abs() > 0.005 {
                price *= f;
                q.reasons.push(Reason { factor: f, text: format!("your name in the trade is {word}") });
            }
        }
        price *= self.place(&b.town, &g.id, &mut q.reasons);
        price *= self.need(s, &b.town, &g.id, &mut q.reasons);
        if g.class != Class::Service && !scale {
            let held = self.held(s, &b.id, &g.id);
            let f = SATURATION_STEP.powf(held).max(SATURATION_FLOOR);
            if f < 0.98 {
                price *= f;
                q.reasons.push(Reason { factor: f, text: format!("{} has already taken {} today", b.name, held.round().max(1.0)) });
            }
        }
        // no price falls under the scale: the scale of the town takes a basic good for a share of its clean value
        if g.class == Class::Basic && !scale
            && let Some(sc) = self.scale(&b.town)
        {
            let floor = base * sc.pay * if quality >= 0.0 { quality_factor(quality) } else { 1.0 };
            if floor > price {
                q.reasons.push(Reason { factor: floor / price.max(0.0001), text: format!("the Market scale pays {}% of the clean value: no price goes under it", (sc.pay * 100.0).round()) });
                price = floor;
            }
        }
        q.price = price;
        let left = self.purse_left(s, &b.id);
        if left <= 0.0 {
            q.refusal = format!("{} has spent {:.0}d today. Come back tomorrow.", b.name, b.purse);
            return q;
        }
        if price > left + 0.0001 {
            q.left = left;
            q.refusal = format!("{} has only {left:.1}d left to spend today and this is worth {price:.1}d. Come back tomorrow.", b.name);
            return q;
        }
        if taxed {
            q.town_tax = if b.hidden { 0.0 } else { price * TAX_TOWN };
            q.burned = price * TAX_BURN;
        }
        q.net = price - q.town_tax - q.burned;
        q.left = left - price;
        q
    }

    /// Does the sale: the purse is spent, the buyer holds one unit more, the town and the flame get their share, the price is seen. The quote says what the seller gets.
    pub fn sell(&self, s: &mut dyn Store, buyer: &str, good: &str, clean: f32, quality: f32) -> Quote {
        let q = self.quote_sell(&*s, buyer, good, clean, quality);
        self.note(s, buyer, good, q.price);
        if !q.ok() {
            return q;
        }
        let Some(b) = self.buyer(buyer) else { return q };
        addf(s, &k_spent(buyer), q.price);
        if self.good(good).is_some_and(|g| g.class != Class::Service) && !b.any_basic {
            addf(s, &k_sat(buyer, good), 1.0);
        }
        let town_key = format!("mkt.pot.{}", b.town);
        addf(s, &town_key, q.town_tax);
        addf(s, "mkt.burned", q.burned);
        addf(s, "mkt.paid_out", q.net);
        q
    }

    // ---- buying

    /// What a counter asks for `units` of a good (a craft may say what one unit is worth today with `clean`, as a smith does for a repair; 0 takes the counter's own price).
    /// Nothing changes.
    pub fn ask(&self, s: &dyn Store, counter: &str, good: &str, clean: f32, units: f32) -> Quote {
        let mut q = Quote::default();
        let (Some(c), Some(g)) = (self.counter(counter), self.good(good)) else {
            q.refusal = "Nobody here sells that.".into();
            return q;
        };
        q.who = c.name.clone();
        q.good = g.name.clone();
        if let Some(why) = Self::shut_reason(s, counter) {
            q.refusal = why;
            return q;
        }
        let Some(st) = c.goods.iter().find(|x| x.good == g.id) else {
            q.refusal = format!("{} does not sell {}.", c.name, g.name.to_lowercase());
            return q;
        };
        let base = if clean > 0.0 { clean } else { st.price };
        q.base = base;
        let mut unit = base;
        unit *= self.place(&c.town, &g.id, &mut q.reasons);
        unit *= self.need(s, &c.town, &g.id, &mut q.reasons);
        q.price = unit * units.max(0.0);
        q.left = -1.0;
        if st.cap > 0 {
            let have = self.stock_free(s, st, &c.id);
            q.left = have as f32;
            if (have as f32) < units.ceil() {
                q.refusal = if st.out.is_empty() { format!("{} is out of {} for today. Come back tomorrow.", c.name, g.name.to_lowercase()) } else { st.out.clone() };
            }
        }
        q
    }

    fn stock_raw(&self, s: &dyn Store, st: &Stock, key: &str) -> i64 {
        let raw = s.text(key);
        if raw.is_empty() { st.cap } else { raw.parse().unwrap_or(0) }
    }

    /// Units on the shelf now (-1 where there is no limit or no such good).
    pub fn stock(&self, s: &dyn Store, counter: &str, good: &str) -> i64 {
        let Some(st) = self.counter(counter).and_then(|c| c.goods.iter().find(|x| x.good == good)) else { return -1 };
        if st.cap == 0 { -1 } else { self.stock_free(s, st, counter) }
    }

    /// What is on the shelf and not held back (the units a game reserved: the beds the hurt are lying in).
    fn stock_free(&self, s: &dyn Store, st: &Stock, counter: &str) -> i64 {
        (self.stock_raw(s, st, &k_stock(counter, &st.good)) - Self::held_back(s, counter, &st.good)).max(0)
    }

    /// Holds back `units` of a good at a counter for this many days (today counts as the first): they are not for sale and the shelf does not fill them, whatever the restock. A second call replaces the first.
    pub fn hold_back(s: &mut dyn Store, counter: &str, good: &str, units: i64, days: i64) {
        let until = Self::today(s) + days.max(1);
        s.set_text(&k_hold(counter, good), &format!("{}|{until}", units.max(0)));
    }

    /// The units held back now (0 once the days are over).
    pub fn held_back(s: &dyn Store, counter: &str, good: &str) -> i64 {
        let raw = s.text(&k_hold(counter, good));
        match raw.split_once('|') {
            Some((units, until)) if Self::today(s) < until.parse().unwrap_or(0) => units.parse().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn release(s: &mut dyn Store, counter: &str, good: &str) {
        s.set_text(&k_hold(counter, good), "");
    }

    /// Shuts a buyer or a counter for this many days (today counts as the first), with the reason it gives: nobody sells to it or buys from it. A second call replaces the first.
    pub fn shut(s: &mut dyn Store, who: &str, days: i64, reason: &str) {
        let until = Self::today(s) + days.max(1);
        s.set_text(&k_shut(who), &format!("{until}|{}", reason.replace('|', " ")));
    }

    /// Opens it again.
    pub fn reopen(s: &mut dyn Store, who: &str) {
        s.set_text(&k_shut(who), "");
    }

    /// Why a buyer or a counter is shut today, or none when it is open.
    pub fn shut_reason(s: &dyn Store, who: &str) -> Option<String> {
        let raw = s.text(&k_shut(who));
        let (until, why) = raw.split_once('|')?;
        (Self::today(s) < until.parse().unwrap_or(0)).then(|| why.to_string())
    }

    /// The units are bought and paid (the game took the days): the shelf has less, the price is seen.
    pub fn take(&self, s: &mut dyn Store, counter: &str, good: &str, units: f32, paid: f32) {
        self.note(s, counter, good, paid / units.max(1.0));
        let Some(st) = self.counter(counter).and_then(|c| c.goods.iter().find(|x| x.good == good)) else { return };
        if st.cap > 0 {
            let have = self.stock_raw(s, st, &k_stock(counter, good));
            s.set_text(&k_stock(counter, good), &(have - units.ceil() as i64).max(0).to_string());
        }
        addf(s, "mkt.paid_in", paid);
    }

    /// The units come back to the shelf (the bag was full).
    pub fn give_back(&self, s: &mut dyn Store, counter: &str, good: &str, units: f32, paid: f32) {
        let Some(st) = self.counter(counter).and_then(|c| c.goods.iter().find(|x| x.good == good)) else { return };
        if st.cap > 0 {
            let have = self.stock_raw(s, st, &k_stock(counter, good));
            s.set_text(&k_stock(counter, good), &(have + units.ceil() as i64).min(st.cap).to_string());
        }
        let now = getf(s, "mkt.paid_in");
        setf(s, "mkt.paid_in", (now - paid).max(0.0));
    }

    // ---- what was seen

    /// Remembers the price of a good at a counter or with a buyer, and the day.
    pub fn note(&self, s: &mut dyn Store, who: &str, good: &str, price: f32) {
        if price > 0.0 {
            s.set_text(&k_seen(who, good), &format!("{price:.3}|{}", Self::today(s)));
        }
    }

    /// Every price the player has seen: counters first, then buyers, in the book's order.
    pub fn seen(&self, s: &dyn Store) -> Vec<Seen> {
        let mut out = vec![];
        let mut add = |who: &str, name: &str, good: &str, kind: &'static str| {
            let raw = s.text(&k_seen(who, good));
            if let Some((price, day)) = raw.split_once('|') {
                out.push(Seen { who: name.to_string(), good: self.good(good).map_or(good, |g| g.name.as_str()).to_string(), kind, price: price.parse().unwrap_or(0.0), day: day.parse().unwrap_or(0) });
            }
        };
        for c in &self.counters {
            for st in &c.goods {
                add(&c.id, &c.name, &st.good, "sells");
            }
        }
        for b in &self.buyers {
            if b.any_basic {
                for g in self.goods.iter().filter(|g| g.class == Class::Basic) {
                    add(&b.id, &b.name, &g.id, "buys");
                }
            } else {
                for w in &b.wants {
                    add(&b.id, &b.name, &w.good, "buys");
                }
            }
        }
        out
    }

    // ---- the town's and the flame's share, and what a game asks for its books

    pub fn town_pot(s: &dyn Store, town: &str) -> f32 {
        getf(s, &format!("mkt.pot.{town}"))
    }
    pub fn burned(s: &dyn Store) -> f32 {
        getf(s, "mkt.burned")
    }
    /// Days of life the market has paid out to sellers and taken from buyers, since the beginning (the economy test reads them).
    pub fn paid_out(s: &dyn Store) -> f32 {
        getf(s, "mkt.paid_out")
    }
    pub fn paid_in(s: &dyn Store) -> f32 {
        getf(s, "mkt.paid_in")
    }
    /// Days of life agreed for work, a fee or a tip: no quote, no tax. The market only keeps the count.
    pub fn agreed(s: &mut dyn Store, days: f32) -> f32 {
        addf(s, "mkt.agreed", days);
        days
    }
    pub fn agreed_total(s: &dyn Store) -> f32 {
        getf(s, "mkt.agreed")
    }
    /// Forgets every number the market keeps (a test).
    pub fn forget(&self, s: &mut dyn Store) {
        for key in ["mkt.day", "mkt.burned", "mkt.paid_out", "mkt.paid_in", "mkt.agreed"] {
            s.set_text(key, "");
        }
        for t in &self.towns {
            s.set_text(&format!("mkt.pot.{}", t.id), "");
        }
        for b in &self.buyers {
            s.set_text(&k_spent(&b.id), "");
            for w in &b.wants {
                s.set_text(&k_sat(&b.id, &w.good), "");
            }
            for g in &self.goods {
                s.set_text(&k_seen(&b.id, &g.id), "");
            }
        }
        for c in &self.counters {
            for st in &c.goods {
                s.set_text(&k_stock(&c.id, &st.good), "");
                s.set_text(&k_seen(&c.id, &st.good), "");
            }
        }
    }
}

// ---- the Gobo module

fn book<R>(ctx: &mut HostCtx, f: impl FnOnce(&mut Market, &mut GoboSave) -> R) -> R {
    let world = ctx.world();
    world.resource_scope(|world: &mut World, mut market: Mut<Market>| {
        let mut save = world.resource_mut::<GoboSave>();
        f(&mut market, &mut save)
    })
}

fn read<R>(ctx: &mut HostCtx, f: impl FnOnce(&Market, &GoboSave) -> R) -> R {
    let world = ctx.world();
    f(world.resource::<Market>(), world.resource::<GoboSave>())
}

/// The name of a counter or buyer as it is in the town the player is in.
fn local(ctx: &mut HostCtx, id: String) -> String {
    ctx.world().resource::<Market>().local(&id)
}

pub struct MarketApi;

/// Prices with their reasons: quotes, sales, counters, facts of the game, and what the player has seen.
#[gobo::module(name = "market", ctx = HostCtx)]
impl MarketApi {
    // ---- the book
    /// The id of the town the player is in.
    pub fn town(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Market>().town.clone()
    }
    pub fn set_town(ctx: &mut HostCtx, town: String) {
        ctx.world().resource_mut::<Market>().town = town;
    }
    /// The name of a good, empty when the book does not have it.
    pub fn good_name(ctx: &mut HostCtx, good: String) -> String {
        ctx.world().resource::<Market>().good(&good).map(|g| g.name.clone()).unwrap_or_default()
    }
    /// "basic", "craft" or "service".
    pub fn good_class(ctx: &mut HostCtx, good: String) -> String {
        ctx.world().resource::<Market>().good(&good).map(|g| format!("{:?}", g.class).to_lowercase()).unwrap_or_default()
    }
    /// What one unit of the good is worth clean when the game does not say.
    pub fn good_clean(ctx: &mut HostCtx, good: String) -> f64 {
        ctx.world().resource::<Market>().good(&good).map_or(0.0, |g| f64::from(g.clean))
    }
    /// The good an item of the game is, by the item's name (empty when it is none).
    pub fn good_of(ctx: &mut HostCtx, item: String) -> String {
        ctx.world().resource::<Market>().good_of_item(&item).map(|g| g.id.clone()).unwrap_or_default()
    }
    /// The names of the items of the game that are this good.
    pub fn good_items(ctx: &mut HostCtx, good: String) -> Vec<String> {
        ctx.world().resource::<Market>().good(&good).map(|g| g.items.clone()).unwrap_or_default()
    }
    /// The goods the Market scale takes: the ids.
    pub fn basic_goods(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<Market>().goods.iter().filter(|g| g.class == Class::Basic).map(|g| g.id.clone()).collect()
    }
    pub fn buyer_name(ctx: &mut HostCtx, buyer: String) -> String {
        let buyer = local(ctx, buyer);
        ctx.world().resource::<Market>().buyer(&buyer).map(|b| b.name.clone()).unwrap_or_default()
    }
    pub fn counter_name(ctx: &mut HostCtx, counter: String) -> String {
        let counter = local(ctx, counter);
        ctx.world().resource::<Market>().counter(&counter).map(|c| c.name.clone()).unwrap_or_default()
    }
    /// The buyers and the counters of a place of the game.
    pub fn buyers_at(ctx: &mut HostCtx, place: String) -> Vec<String> {
        ctx.world().resource::<Market>().buyers.iter().filter(|b| b.place == place).map(|b| b.id.clone()).collect()
    }
    pub fn counters_at(ctx: &mut HostCtx, place: String) -> Vec<String> {
        ctx.world().resource::<Market>().counters.iter().filter(|c| c.place == place).map(|c| c.id.clone()).collect()
    }
    /// Does the buyer take the good (the scale takes every basic one)?
    pub fn wants(ctx: &mut HostCtx, buyer: String, good: String) -> bool {
        let buyer = local(ctx, buyer);
        let m = ctx.world().resource::<Market>();
        match (m.buyer(&buyer), m.good(&good)) {
            (Some(b), Some(g)) => b.wants.iter().any(|w| w.good == good) || (b.any_basic && g.class == Class::Basic),
            _ => false,
        }
    }
    /// Does the counter sell the good?
    pub fn sells(ctx: &mut HostCtx, counter: String, good: String) -> bool {
        let counter = local(ctx, counter);
        ctx.world().resource::<Market>().counter(&counter).is_some_and(|c| c.goods.iter().any(|s| s.good == good))
    }

    // ---- time and facts
    /// The day the market is at.
    pub fn today(ctx: &mut HostCtx) -> i64 {
        read(ctx, |_, s| Market::today(s))
    }
    /// Takes the market to this day (the game says it when the day changes). How many days went by.
    pub fn day(ctx: &mut HostCtx, day: i64) -> i64 {
        book(ctx, |m, s| m.advance(s, day))
    }
    /// A fact of the game is on: `market::fact("rain", 1.0, 1)`, for this many days from today.
    pub fn fact(ctx: &mut HostCtx, name: String, value: f64, days: i64) {
        book(ctx, |_, s| Market::fact_set(s, &name, value as f32, days));
    }
    /// A fact that counts up (the animals hunted), kept for this many days from now.
    pub fn fact_add(ctx: &mut HostCtx, name: String, more: f64, days: i64) {
        book(ctx, |_, s| Market::fact_add(s, &name, more as f32, days));
    }
    pub fn fact_clear(ctx: &mut HostCtx, name: String) {
        book(ctx, |_, s| Market::fact_clear(s, &name));
    }
    pub fn fact_value(ctx: &mut HostCtx, name: String) -> f64 {
        read(ctx, |_, s| f64::from(Market::fact_value(s, &name)))
    }
    /// The name of the player in a trade: "doubted", "new", "known" or "sought".
    pub fn set_mark(ctx: &mut HostCtx, trade: String, word: String) {
        book(ctx, |_, s| Market::set_mark(s, &trade, &word));
    }
    pub fn mark(ctx: &mut HostCtx, trade: String) -> String {
        read(ctx, |_, s| Market::mark(s, &trade))
    }
    /// How old the news of a town is, in days (0 when one stands in it): the peddler's prices are the ones he saw when he left.
    pub fn news_age(ctx: &mut HostCtx, town: String) -> i64 {
        read(ctx, |_, s| Market::news_age(s, &town))
    }
    pub fn set_news_age(ctx: &mut HostCtx, town: String, days: i64) {
        book(ctx, |_, s| Market::set_news_age(s, &town, days));
    }

    // ---- holds and closings
    /// Holds back units of a good at a counter for this many days, today the first (the hurt lie in the tavern's beds): they are not for sale and the restock does not fill them.
    pub fn hold_back(ctx: &mut HostCtx, counter: String, good: String, units: i64, days: i64) {
        let counter = local(ctx, counter);
        book(ctx, |_, s| Market::hold_back(s, &counter, &good, units, days));
    }
    /// The units held back now.
    pub fn held_back(ctx: &mut HostCtx, counter: String, good: String) -> i64 {
        let counter = local(ctx, counter);
        read(ctx, |_, s| Market::held_back(s, &counter, &good))
    }
    pub fn release(ctx: &mut HostCtx, counter: String, good: String) {
        let counter = local(ctx, counter);
        book(ctx, |_, s| Market::release(s, &counter, &good));
    }
    /// Shuts a buyer or a counter for this many days, today the first, with the reason it gives (`why_not`): it neither buys nor sells until `reopen` or the days are over.
    pub fn shut(ctx: &mut HostCtx, who: String, days: i64, reason: String) {
        let who = local(ctx, who);
        book(ctx, |_, s| Market::shut(s, &who, days, &reason));
    }
    pub fn reopen(ctx: &mut HostCtx, who: String) {
        let who = local(ctx, who);
        book(ctx, |_, s| Market::reopen(s, &who));
    }
    /// Why the buyer or counter is shut today (empty when it is open).
    pub fn shut_reason(ctx: &mut HostCtx, who: String) -> String {
        let who = local(ctx, who);
        read(ctx, |_, s| Market::shut_reason(s, &who).unwrap_or_default())
    }

    // ---- selling
    /// What the buyer would pay (before the tax) for a unit worth `clean` days with this quality (0 to 1; -1 when the craft has none). 0 when he will not. Nothing changes.
    pub fn quote(ctx: &mut HostCtx, buyer: String, good: String, clean: f64, quality: f64) -> f64 {
        let buyer = local(ctx, buyer);
        book(ctx, |m, s| {
            let q = m.quote_sell(s, &buyer, &good, clean as f32, quality as f32);
            let price = if q.ok() { q.price } else { 0.0 };
            m.last = q;
            f64::from(price)
        })
    }
    /// Sells one unit: the days the seller keeps (after the tax), 0 when the buyer will not (`why_not` says why). The game puts the days in the life.
    pub fn sell(ctx: &mut HostCtx, buyer: String, good: String, clean: f64, quality: f64) -> f64 {
        let buyer = local(ctx, buyer);
        book(ctx, |m, s| {
            let q = m.sell(s, &buyer, &good, clean as f32, quality as f32);
            let net = if q.ok() { q.net } else { 0.0 };
            m.last = q;
            f64::from(net)
        })
    }

    // ---- buying
    /// What the counter asks for one unit; -1 when it will not (out of stock, does not sell it). A `clean` over 0 is the day's price a craft names.
    pub fn ask(ctx: &mut HostCtx, counter: String, good: String, clean: f64) -> f64 {
        let counter = local(ctx, counter);
        Self::ask_lot(ctx, counter, good, clean, 1.0)
    }
    /// The same for a number of units (kilos, loaves).
    pub fn ask_lot(ctx: &mut HostCtx, counter: String, good: String, clean: f64, units: f64) -> f64 {
        let counter = local(ctx, counter);
        book(ctx, |m, s| {
            let q = m.ask(s, &counter, &good, clean as f32, units as f32);
            m.note(s, &counter, &good, q.price / (units as f32).max(1.0));
            let price = if q.ok() { f64::from(q.price) } else { -1.0 };
            m.last = q;
            price
        })
    }
    /// The units were bought and paid: the shelf has less.
    pub fn take(ctx: &mut HostCtx, counter: String, good: String, units: f64) -> bool {
        let counter = local(ctx, counter);
        book(ctx, |m, s| {
            let paid = m.last.price;
            m.take(s, &counter, &good, units as f32, paid);
            true
        })
    }
    /// The units come back (the bag was full).
    pub fn give_back(ctx: &mut HostCtx, counter: String, good: String, units: f64) {
        let counter = local(ctx, counter);
        book(ctx, |m, s| {
            let paid = m.last.price;
            m.give_back(s, &counter, &good, units as f32, paid);
        });
    }
    /// Units on the shelf; -1 without a limit.
    pub fn stock(ctx: &mut HostCtx, counter: String, good: String) -> i64 {
        let counter = local(ctx, counter);
        read(ctx, |m, s| m.stock(s, &counter, &good))
    }
    /// Days of life that the buyer still spends today.
    pub fn purse_left(ctx: &mut HostCtx, buyer: String) -> f64 {
        let buyer = local(ctx, buyer);
        read(ctx, |m, s| f64::from(m.purse_left(s, &buyer)))
    }
    /// Days agreed for work, a fee or a tip: no quote and no tax; the market keeps the count. The days.
    pub fn agreed(ctx: &mut HostCtx, days: f64) -> f64 {
        book(ctx, |_, s| f64::from(Market::agreed(s, days as f32)))
    }

    // ---- what the last quote said
    /// The sentence for the player, whether the last quote was a sale or a purchase: who pays or asks what, and why (or why not).
    pub fn says(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Market>().last.say()
    }
    pub fn says_sell(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Market>().last.say_sell()
    }
    pub fn says_buy(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Market>().last.say_buy()
    }
    /// Why the last quote was refused; empty when it was not.
    pub fn why_not(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Market>().last.refusal.clone()
    }
    /// The reasons of the last quote, each on a line: "a good piece x1.12".
    pub fn reasons(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<Market>().last.lines()
    }
    /// The reasons in one breath.
    pub fn reasons_text(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Market>().last.why()
    }

    // ---- what the player has seen (the notebook's page of prices)
    pub fn seen_count(ctx: &mut HostCtx) -> i64 {
        read(ctx, |m, s| m.seen(s).len() as i64)
    }
    /// The one who sells or buys.
    pub fn seen_who(ctx: &mut HostCtx, i: i64) -> String {
        read(ctx, |m, s| usize::try_from(i).ok().and_then(|i| m.seen(s).get(i).map(|x| x.who.clone())).unwrap_or_default())
    }
    pub fn seen_good(ctx: &mut HostCtx, i: i64) -> String {
        read(ctx, |m, s| usize::try_from(i).ok().and_then(|i| m.seen(s).get(i).map(|x| x.good.clone())).unwrap_or_default())
    }
    /// "sells" or "buys".
    pub fn seen_kind(ctx: &mut HostCtx, i: i64) -> String {
        read(ctx, |m, s| usize::try_from(i).ok().and_then(|i| m.seen(s).get(i).map(|x| x.kind.to_string())).unwrap_or_default())
    }
    pub fn seen_price(ctx: &mut HostCtx, i: i64) -> f64 {
        read(ctx, |m, s| usize::try_from(i).ok().and_then(|i| m.seen(s).get(i).map(|x| f64::from(x.price))).unwrap_or_default())
    }
    pub fn seen_day(ctx: &mut HostCtx, i: i64) -> i64 {
        read(ctx, |m, s| usize::try_from(i).ok().and_then(|i| m.seen(s).get(i).map(|x| x.day)).unwrap_or_default())
    }

    // ---- the books of the whole market (the tests read them)
    /// Days of life the town has been given in tax, and the flame has burned.
    pub fn town_pot(ctx: &mut HostCtx) -> f64 {
        read(ctx, |m, s| f64::from(Market::town_pot(s, &m.town)))
    }
    pub fn burned(ctx: &mut HostCtx) -> f64 {
        read(ctx, |_, s| f64::from(Market::burned(s)))
    }
    pub fn paid_out(ctx: &mut HostCtx) -> f64 {
        read(ctx, |_, s| f64::from(Market::paid_out(s)))
    }
    pub fn paid_in(ctx: &mut HostCtx) -> f64 {
        read(ctx, |_, s| f64::from(Market::paid_in(s)))
    }
    /// A line that tells what a buyer holds and has left today (a test).
    pub fn state_of(ctx: &mut HostCtx, buyer: String) -> String {
        let buyer = local(ctx, buyer);
        read(ctx, |m, s| {
            let Some(b) = m.buyer(&buyer) else { return String::new() };
            let held: Vec<String> = b.wants.iter().map(|w| format!("{}={:.2}", w.good, m.held(s, &b.id, &w.good))).collect();
            format!("{} purse_left={:.2}/{:.2} held: {}", b.name, m.purse_left(s, &b.id), b.purse, held.join(" "))
        })
    }
    /// Forgets all the market keeps (a test).
    pub fn forget(ctx: &mut HostCtx) {
        book(ctx, |m, s| m.forget(s));
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.market: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(MarketApi::module());
        app.init_resource::<Market>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `market` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.market (made by `cargo test` in crate/): the market module.\n{}", MarketApi::module().goboi())
}
