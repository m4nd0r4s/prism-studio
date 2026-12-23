//! `prism.codex`: what a player has come to know, kept as a catalogue.
//!
//! The package is generic: it knows kinds of things, entries with four states and a price for being written down, not recipes or maps. A game gives it one JSON book (`codex`) and fills the
//! catalogue as the player meets things:
//!
//! * **A kind** has an id, a name (a chapter of the game's book), what a new entry of it pays when registered (`pay`, days of life) and whether the keeper registers it at all (`registers`:
//!   false for the pages one buys, which are kept by being bought).
//! * **An entry** (`kind`, `id`) has a title, an origin ("found in the far ruin"), facts (lines), a free `data` text the game reads, whether the thing is still **held** (a lost sheet stays on its
//!   page, greyed) and whether it was **bought** (a bought entry registers and pays nothing).
//! * **Four states**, never going down: *heard of* (0), *seen* (1), *had* (2), *registered* (3).
//! * **Registering** (`register`): everything *had* and not yet registered is written down, kind by kind in the order of the book, entry by entry in the order it was noted, and pays what its kind says,
//!   **whole entries only**, up to `daily_cap` days of life in one game day: an entry that does not fit in what is left of the day stays for tomorrow. Each thing pays once.
//!
//! All state is in a [`Store`] (the game's save; a map in the tests). The Gobo module `codex` is what scripts use. The crate does not move life: the game pays the days it is told.
use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use serde::Deserialize;

pub const HEARD: u8 = 0;
pub const SEEN: u8 = 1;
pub const HAD: u8 = 2;
pub const REGISTERED: u8 = 3;

fn yes() -> bool {
    true
}

// ---- the data of a game

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Kind {
    pub id: String,
    /// The chapter's name.
    pub name: String,
    /// Days of life a new entry of this kind pays when registered.
    #[serde(default)]
    pub pay: f32,
    /// False: the keeper never registers these (a bought page is kept by being bought).
    #[serde(default = "yes")]
    pub registers: bool,
}

/// A page the keeper sells: a thing the player does not know yet, written out. Bought, it becomes an entry of its kind with these facts, marked bought.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Page {
    pub id: String,
    /// The kind of the entry it becomes.
    pub kind: String,
    pub name: String,
    /// What the keeper asks, in days of life (the game takes them through its market).
    #[serde(default)]
    pub price: f32,
    #[serde(default)]
    pub facts: Vec<String>,
    /// A free text the game reads (a colour for the thumbnail of a region sheet).
    #[serde(default)]
    pub data: String,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    daily_cap: f32,
    kinds: Vec<Kind>,
    #[serde(default)]
    pages: Vec<Page>,
}

// ---- the save

/// Where the catalogue is kept: the game's save, or a map in a test.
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

fn k_entry(kind: &str, id: &str) -> String {
    format!("codex.e.{kind}.{id}")
}
fn k_index(kind: &str) -> String {
    format!("codex.i.{kind}")
}
const K_DAY: &str = "codex.paid.day";
const K_SUM: &str = "codex.paid.sum";

const FIELD: char = '\u{1f}';
const LINE: char = '\u{1e}';

/// An entry as the catalogue keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub state: u8,
    pub title: String,
    pub origin: String,
    pub facts: Vec<String>,
    pub data: String,
    pub held: bool,
    pub bought: bool,
}

impl Entry {
    fn pack(&self) -> String {
        let clean = |t: &str| t.replace([FIELD, LINE], " ");
        let facts: Vec<String> = self.facts.iter().map(|f| clean(f)).collect();
        [
            self.state.to_string(),
            clean(&self.title),
            clean(&self.origin),
            facts.join(&LINE.to_string()),
            clean(&self.data),
            u8::from(self.held).to_string(),
            u8::from(self.bought).to_string(),
        ]
        .join(&FIELD.to_string())
    }

    fn unpack(text: &str) -> Option<Entry> {
        if text.is_empty() {
            return None;
        }
        let p: Vec<&str> = text.split(FIELD).collect();
        let get = |i: usize| p.get(i).copied().unwrap_or("");
        Some(Entry {
            state: get(0).parse().unwrap_or(HEARD).min(REGISTERED),
            title: get(1).to_string(),
            origin: get(2).to_string(),
            facts: get(3).split(LINE).filter(|f| !f.is_empty()).map(str::to_string).collect(),
            data: get(4).to_string(),
            held: get(5) == "1",
            bought: get(6) == "1",
        })
    }
}

/// What registering did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registered {
    /// `(kind, id, title, days)` of each entry written down.
    pub done: Vec<(String, String, String, f32)>,
    /// The days of life to pay.
    pub paid: f32,
    /// How many entries were had and did not fit in what was left of the day.
    pub left: usize,
}

// ---- the book

#[derive(Resource, Default, Clone, Debug)]
pub struct Book {
    pub kinds: Vec<Kind>,
    pub daily_cap: f32,
    pub pages: Vec<Page>,
}

impl Book {
    /// Reads the book of a game.
    pub fn load(&mut self, json: &str) -> Result<(), String> {
        let file: File = serde_json::from_str(json).map_err(|e| format!("codex.json: {e}"))?;
        self.kinds = file.kinds;
        self.daily_cap = file.daily_cap;
        self.pages = file.pages;
        Ok(())
    }

    pub fn kind(&self, id: &str) -> Option<&Kind> {
        self.kinds.iter().find(|k| k.id == id)
    }

    /// The book hangs together: kinds are named and not repeated, no pay is negative, a kind that pays is registered, and the daily ceiling lets the dearest entry through (else it could never be paid).
    pub fn check(&self) -> Result<(), String> {
        if self.kinds.is_empty() {
            return Err("the book has no kinds".into());
        }
        if self.daily_cap < 0.0 {
            return Err("a negative daily ceiling".into());
        }
        let mut seen: Vec<&str> = vec![];
        for k in &self.kinds {
            if k.id.is_empty() || k.id.contains('.') || seen.contains(&k.id.as_str()) {
                return Err(format!("kind '{}': the id is empty, has a dot or is repeated", k.id));
            }
            seen.push(&k.id);
            if k.name.is_empty() {
                return Err(format!("kind {}: no name", k.id));
            }
            if k.pay < 0.0 {
                return Err(format!("kind {}: a negative pay", k.id));
            }
            if k.pay > 0.0 && !k.registers {
                return Err(format!("kind {}: pays but is never registered", k.id));
            }
            if k.pay > self.daily_cap {
                return Err(format!("kind {} pays {} for one entry, more than the whole day's ceiling ({}): it could never be paid", k.id, k.pay, self.daily_cap));
            }
        }
        let mut pages: Vec<&str> = vec![];
        for g in &self.pages {
            if g.id.is_empty() || g.id.contains(',') || pages.contains(&g.id.as_str()) {
                return Err(format!("page '{}': the id is empty, has a comma or is repeated", g.id));
            }
            pages.push(&g.id);
            if self.kind(&g.kind).is_none() {
                return Err(format!("page {}: its kind '{}' is not in the book", g.id, g.kind));
            }
            if g.name.is_empty() || g.price < 0.0 || g.facts.is_empty() {
                return Err(format!("page {}: it needs a name, no negative price and at least one fact", g.id));
            }
        }
        Ok(())
    }

    // ---- the pages a keeper sells

    pub fn page(&self, id: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.id == id)
    }

    /// The pages not bought yet and not already had in another way (an entry of the same id that is had or registered).
    pub fn for_sale(&self, s: &dyn Store) -> Vec<&Page> {
        self.pages.iter().filter(|p| self.state(s, &p.kind, &p.id).is_none_or(|st| st < HAD)).collect()
    }

    /// The page is bought (the game took the days): it becomes an entry, had and marked bought, with the page's facts. False when it is not in the book or is not for sale.
    pub fn take_page(&self, s: &mut dyn Store, id: &str) -> bool {
        let Some(page) = self.page(id).cloned() else { return false };
        if self.state(&*s, &page.kind, &page.id).is_some_and(|st| st >= HAD) {
            return false;
        }
        self.note(s, &page.kind, &page.id, &page.name, "bought at the Archive", HAD);
        self.set_facts(s, &page.kind, &page.id, &page.facts.join("\n"));
        self.set_data(s, &page.kind, &page.id, &page.data);
        self.set_bought(s, &page.kind, &page.id, true);
        true
    }

    // ---- the entries

    pub fn ids(&self, s: &dyn Store, kind: &str) -> Vec<String> {
        s.text(&k_index(kind)).split(',').filter(|i| !i.is_empty()).map(str::to_string).collect()
    }

    pub fn get(&self, s: &dyn Store, kind: &str, id: &str) -> Option<Entry> {
        Entry::unpack(&s.text(&k_entry(kind, id)))
    }

    fn put(&self, s: &mut dyn Store, kind: &str, id: &str, e: &Entry) {
        let key = k_entry(kind, id);
        if s.text(&key).is_empty() {
            let mut ids = self.ids(&*s, kind);
            ids.push(id.to_string());
            s.set_text(&k_index(kind), &ids.join(","));
        }
        s.set_text(&key, &e.pack());
    }

    /// Makes an entry or raises its state (never lowers it). The first origin and the first title stay unless they were empty. True when the entry is new or its state went up.
    pub fn note(&self, s: &mut dyn Store, kind: &str, id: &str, title: &str, origin: &str, state: u8) -> bool {
        if self.kind(kind).is_none() || id.is_empty() || id.contains(',') {
            return false;
        }
        let state = state.min(REGISTERED);
        match self.get(&*s, kind, id) {
            None => {
                let e = Entry { state, title: title.to_string(), origin: origin.to_string(), held: state >= HAD, ..Default::default() };
                self.put(s, kind, id, &e);
                true
            }
            Some(mut e) => {
                let mut raised = false;
                let mut filled = false;
                if state > e.state {
                    e.state = state;
                    raised = true;
                    if state >= HAD {
                        e.held = true;
                    }
                }
                if e.title.is_empty() && !title.is_empty() {
                    e.title = title.to_string();
                    filled = true;
                }
                if e.origin.is_empty() && !origin.is_empty() {
                    e.origin = origin.to_string();
                    filled = true;
                }
                if raised || filled {
                    self.put(s, kind, id, &e);
                }
                raised
            }
        }
    }

    fn edit(&self, s: &mut dyn Store, kind: &str, id: &str, f: impl FnOnce(&mut Entry)) -> bool {
        let Some(mut e) = self.get(&*s, kind, id) else { return false };
        let before = e.clone();
        f(&mut e);
        if e != before {
            self.put(s, kind, id, &e);
        }
        true
    }

    pub fn set_title(&self, s: &mut dyn Store, kind: &str, id: &str, title: &str) -> bool {
        self.edit(s, kind, id, |e| e.title = title.to_string())
    }
    /// Replaces the origin (a better one is known now).
    pub fn set_origin(&self, s: &mut dyn Store, kind: &str, id: &str, origin: &str) -> bool {
        self.edit(s, kind, id, |e| e.origin = origin.to_string())
    }
    /// Adds a fact line once.
    pub fn fact_add(&self, s: &mut dyn Store, kind: &str, id: &str, text: &str) -> bool {
        self.edit(s, kind, id, |e| {
            if !text.is_empty() && !e.facts.iter().any(|f| f == text) {
                e.facts.push(text.to_string());
            }
        })
    }
    /// Replaces the facts (lines separated by a newline).
    pub fn set_facts(&self, s: &mut dyn Store, kind: &str, id: &str, lines: &str) -> bool {
        self.edit(s, kind, id, |e| e.facts = lines.split('\n').filter(|l| !l.is_empty()).map(str::to_string).collect())
    }
    pub fn set_data(&self, s: &mut dyn Store, kind: &str, id: &str, data: &str) -> bool {
        self.edit(s, kind, id, |e| e.data = data.to_string())
    }
    /// The thing is in hand or it was lost (a lost one stays on its page).
    pub fn hold(&self, s: &mut dyn Store, kind: &str, id: &str, held: bool) -> bool {
        self.edit(s, kind, id, |e| e.held = held)
    }
    /// The page was bought: it pays nothing when registered.
    pub fn set_bought(&self, s: &mut dyn Store, kind: &str, id: &str, bought: bool) -> bool {
        self.edit(s, kind, id, |e| e.bought = bought)
    }

    pub fn state(&self, s: &dyn Store, kind: &str, id: &str) -> Option<u8> {
        self.get(s, kind, id).map(|e| e.state)
    }
    pub fn count(&self, s: &dyn Store, kind: &str) -> usize {
        self.ids(s, kind).len()
    }
    pub fn count_state(&self, s: &dyn Store, kind: &str, state: u8) -> usize {
        self.ids(s, kind).iter().filter(|i| self.state(s, kind, i) == Some(state)).count()
    }

    // ---- registering

    /// What a new entry would pay: nothing when it was bought, else what its kind says.
    pub fn pay_of(&self, s: &dyn Store, kind: &str, id: &str) -> f32 {
        let Some(k) = self.kind(kind) else { return 0.0 };
        match self.get(s, kind, id) {
            Some(e) if !e.bought => k.pay,
            _ => 0.0,
        }
    }

    /// The entries that were had and are not registered yet, in the order they would be: `(kind, id)`.
    pub fn pending(&self, s: &dyn Store) -> Vec<(String, String)> {
        let mut out = vec![];
        for k in self.kinds.iter().filter(|k| k.registers) {
            for id in self.ids(s, &k.id) {
                if self.state(s, &k.id, &id) == Some(HAD) {
                    out.push((k.id.clone(), id));
                }
            }
        }
        out
    }

    /// What the pending entries would pay if there were no ceiling.
    pub fn pending_pay(&self, s: &dyn Store) -> f32 {
        self.pending(s).iter().map(|(k, i)| self.pay_of(s, k, i)).sum::<f32>() + 0.0
    }

    fn paid_on(&self, s: &dyn Store, today: i64) -> f32 {
        if s.text(K_DAY).parse::<i64>().ok() == Some(today) { s.text(K_SUM).parse::<f32>().unwrap_or(0.0) } else { 0.0 }
    }

    /// Days of the ceiling that are left on this game day.
    pub fn left_today(&self, s: &dyn Store, today: i64) -> f32 {
        (self.daily_cap - self.paid_on(s, today)).max(0.0)
    }

    /// Writes down what is new, entry by entry, paying whole entries up to what is left of the day. The game pays `paid` days.
    pub fn register(&self, s: &mut dyn Store, today: i64) -> Registered {
        let mut out = Registered::default();
        let mut left = self.left_today(&*s, today);
        for (kind, id) in self.pending(&*s) {
            let pay = self.pay_of(&*s, &kind, &id);
            if pay > left + 0.0001 {
                out.left += 1;
                continue;
            }
            left -= pay;
            out.paid += pay;
            let title = self.get(&*s, &kind, &id).map(|e| e.title).unwrap_or_default();
            self.edit(s, &kind, &id, |e| e.state = REGISTERED);
            out.done.push((kind, id, title, pay));
        }
        if out.paid > 0.0 {
            let before = self.paid_on(&*s, today);
            s.set_text(K_DAY, &today.to_string());
            s.set_text(K_SUM, &format!("{:.3}", before + out.paid));
        }
        out
    }

    /// Of these ids (joined with commas) the ones not registered yet in the kind (the entries that do not exist count as not registered).
    pub fn unregistered(&self, s: &dyn Store, kind: &str, ids: &str) -> Vec<String> {
        ids.split(',').filter(|i| !i.is_empty() && self.state(s, kind, i) != Some(REGISTERED)).map(str::to_string).collect()
    }

    /// Forgets everything the catalogue keeps (a test).
    pub fn forget(&self, s: &mut dyn Store) {
        for k in &self.kinds {
            for id in self.ids(&*s, &k.id) {
                s.set_text(&k_entry(&k.id, &id), "");
            }
            s.set_text(&k_index(&k.id), "");
        }
        s.set_text(K_DAY, "");
        s.set_text(K_SUM, "");
    }
}

// ---- the Gobo module

fn book<R>(ctx: &mut HostCtx, f: impl FnOnce(&Book, &mut GoboSave) -> R) -> R {
    let world = ctx.world();
    world.resource_scope(|world: &mut World, book: Mut<Book>| {
        let mut save = world.resource_mut::<GoboSave>();
        f(&book, &mut save)
    })
}

fn read<R>(ctx: &mut HostCtx, f: impl FnOnce(&Book, &GoboSave) -> R) -> R {
    let world = ctx.world();
    f(world.resource::<Book>(), world.resource::<GoboSave>())
}

fn entry<R: Default>(ctx: &mut HostCtx, kind: &str, id: &str, f: impl FnOnce(Entry) -> R) -> R {
    read(ctx, |b, s| b.get(s, kind, id)).map(f).unwrap_or_default()
}

pub struct CodexApi;

/// Codex: what a player has come to know, by kind, with four states, and a keeper who registers what is new for days of life up to a ceiling per day.
#[gobo::module(name = "codex", ctx = HostCtx)]
impl CodexApi {
    /// The ids of the kinds of the book, in order; the name of a kind (the chapter); what a new entry of it pays.
    pub fn kinds(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<Book>().kinds.iter().map(|k| k.id.clone()).collect()
    }
    pub fn kind_name(ctx: &mut HostCtx, kind: String) -> String {
        ctx.world().resource::<Book>().kind(&kind).map(|k| k.name.clone()).unwrap_or_default()
    }
    pub fn kind_pay(ctx: &mut HostCtx, kind: String) -> f64 {
        ctx.world().resource::<Book>().kind(&kind).map_or(0.0, |k| f64::from(k.pay))
    }
    /// The most days of life the keeper pays in one game day.
    pub fn daily_cap(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<Book>().daily_cap)
    }

    /// The ids of the entries of a kind in the order they were noted, and how many.
    pub fn ids(ctx: &mut HostCtx, kind: String) -> Vec<String> {
        read(ctx, |b, s| b.ids(s, &kind))
    }
    pub fn count(ctx: &mut HostCtx, kind: String) -> i64 {
        read(ctx, |b, s| b.count(s, &kind) as i64)
    }
    /// How many entries of a kind are in a state (0 heard of, 1 seen, 2 had, 3 registered).
    pub fn count_state(ctx: &mut HostCtx, kind: String, state: i64) -> i64 {
        read(ctx, |b, s| b.count_state(s, &kind, state.clamp(0, 3) as u8) as i64)
    }
    /// The state of an entry, -1 when there is none.
    pub fn state(ctx: &mut HostCtx, kind: String, id: String) -> i64 {
        read(ctx, |b, s| b.state(s, &kind, &id).map_or(-1, i64::from))
    }
    pub fn title(ctx: &mut HostCtx, kind: String, id: String) -> String {
        entry(ctx, &kind, &id, |e| e.title)
    }
    pub fn origin(ctx: &mut HostCtx, kind: String, id: String) -> String {
        entry(ctx, &kind, &id, |e| e.origin)
    }
    pub fn facts(ctx: &mut HostCtx, kind: String, id: String) -> Vec<String> {
        entry(ctx, &kind, &id, |e| e.facts)
    }
    pub fn extra(ctx: &mut HostCtx, kind: String, id: String) -> String {
        entry(ctx, &kind, &id, |e| e.data)
    }
    /// Is the thing still in hand? Was the page bought?
    pub fn held(ctx: &mut HostCtx, kind: String, id: String) -> bool {
        entry(ctx, &kind, &id, |e| e.held)
    }
    pub fn bought(ctx: &mut HostCtx, kind: String, id: String) -> bool {
        entry(ctx, &kind, &id, |e| e.bought)
    }

    /// Makes an entry or raises its state (0 heard of, 1 seen, 2 had, 3 registered). True when it was new or went up.
    pub fn note(ctx: &mut HostCtx, kind: String, id: String, title: String, origin: String, state: i64) -> bool {
        book(ctx, |b, s| b.note(s, &kind, &id, &title, &origin, state.clamp(0, 3) as u8))
    }
    pub fn set_title(ctx: &mut HostCtx, kind: String, id: String, title: String) -> bool {
        book(ctx, |b, s| b.set_title(s, &kind, &id, &title))
    }
    /// Replaces the origin of an entry.
    pub fn set_origin(ctx: &mut HostCtx, kind: String, id: String, origin: String) -> bool {
        book(ctx, |b, s| b.set_origin(s, &kind, &id, &origin))
    }
    /// Adds a line to the facts of an entry (once); replaces all the facts (lines split by a newline); sets the free data text.
    pub fn fact_add(ctx: &mut HostCtx, kind: String, id: String, text: String) -> bool {
        book(ctx, |b, s| b.fact_add(s, &kind, &id, &text))
    }
    pub fn set_facts(ctx: &mut HostCtx, kind: String, id: String, lines: String) -> bool {
        book(ctx, |b, s| b.set_facts(s, &kind, &id, &lines))
    }
    pub fn set_extra(ctx: &mut HostCtx, kind: String, id: String, extra: String) -> bool {
        book(ctx, |b, s| b.set_data(s, &kind, &id, &extra))
    }
    /// The thing is in hand (true) or was lost (false); the page was bought.
    pub fn hold(ctx: &mut HostCtx, kind: String, id: String, held: bool) -> bool {
        book(ctx, |b, s| b.hold(s, &kind, &id, held))
    }
    pub fn set_bought(ctx: &mut HostCtx, kind: String, id: String, bought: bool) -> bool {
        book(ctx, |b, s| b.set_bought(s, &kind, &id, bought))
    }

    /// How many entries wait to be registered, what they would pay with no ceiling, and what the ceiling leaves of this game day.
    pub fn pending(ctx: &mut HostCtx) -> i64 {
        read(ctx, |b, s| b.pending(s).len() as i64)
    }
    pub fn pending_pay(ctx: &mut HostCtx) -> f64 {
        read(ctx, |b, s| f64::from(b.pending_pay(s)))
    }
    pub fn left_today(ctx: &mut HostCtx, today: i64) -> f64 {
        read(ctx, |b, s| f64::from(b.left_today(s, today)))
    }
    /// The entries waiting, as `kind|id` in the order they would be written down.
    pub fn pending_list(ctx: &mut HostCtx) -> Vec<String> {
        read(ctx, |b, s| b.pending(s).into_iter().map(|(k, i)| format!("{k}|{i}")).collect())
    }
    /// What an entry would pay when registered (0 for a bought one).
    pub fn pay_of(ctx: &mut HostCtx, kind: String, id: String) -> f64 {
        read(ctx, |b, s| f64::from(b.pay_of(s, &kind, &id)))
    }
    /// Writes down what is new up to what the day's ceiling leaves, whole entries only. `paid|left|kind:id:title:days;...`: the days of life to pay, how many did not fit, and what was written.
    pub fn register(ctx: &mut HostCtx, today: i64) -> String {
        book(ctx, |b, s| {
            let r = b.register(s, today);
            let done: Vec<String> = r.done.iter().map(|(k, i, t, d)| format!("{k}:{i}:{t}:{d}")).collect();
            format!("{:.3}|{}|{}", r.paid, r.left, done.join(";"))
        })
    }
    /// How many entries of a kind are registered.
    pub fn registered(ctx: &mut HostCtx, kind: String) -> i64 {
        read(ctx, |b, s| b.count_state(s, &kind, REGISTERED) as i64)
    }
    /// Of these ids (joined with commas) the ones the kind has not registered yet.
    pub fn unregistered(ctx: &mut HostCtx, kind: String, ids: String) -> Vec<String> {
        read(ctx, |b, s| b.unregistered(s, &kind, &ids))
    }
    /// The pages the keeper sells: all the ids of the book, and those not bought yet; each one's kind, name, price in days of life, facts and free data.
    pub fn pages(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<Book>().pages.iter().map(|p| p.id.clone()).collect()
    }
    pub fn for_sale(ctx: &mut HostCtx) -> Vec<String> {
        read(ctx, |b, s| b.for_sale(s).into_iter().map(|p| p.id.clone()).collect())
    }
    pub fn page_kind(ctx: &mut HostCtx, id: String) -> String {
        ctx.world().resource::<Book>().page(&id).map(|p| p.kind.clone()).unwrap_or_default()
    }
    pub fn page_name(ctx: &mut HostCtx, id: String) -> String {
        ctx.world().resource::<Book>().page(&id).map(|p| p.name.clone()).unwrap_or_default()
    }
    pub fn page_price(ctx: &mut HostCtx, id: String) -> f64 {
        ctx.world().resource::<Book>().page(&id).map_or(0.0, |p| f64::from(p.price))
    }
    pub fn page_facts(ctx: &mut HostCtx, id: String) -> Vec<String> {
        ctx.world().resource::<Book>().page(&id).map(|p| p.facts.clone()).unwrap_or_default()
    }
    pub fn page_data(ctx: &mut HostCtx, id: String) -> String {
        ctx.world().resource::<Book>().page(&id).map(|p| p.data.clone()).unwrap_or_default()
    }
    /// The page is bought: it becomes an entry, had, marked bought and with its facts. False when it was not for sale.
    pub fn take_page(ctx: &mut HostCtx, id: String) -> bool {
        book(ctx, |b, s| b.take_page(s, &id))
    }
    /// Forgets all the catalogue keeps (a test).
    pub fn forget(ctx: &mut HostCtx) {
        book(ctx, |b, s| b.forget(s));
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.codex: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(CodexApi::module());
        app.init_resource::<Book>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `codex` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.codex (made by `cargo test` in crate/): the codex module.\n{}", CodexApi::module().goboi())
}
