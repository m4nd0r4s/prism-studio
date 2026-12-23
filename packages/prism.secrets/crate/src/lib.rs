//! `prism.secrets`: things a game hides, and how a player comes to know them.
//!
//! The package is generic: it knows secrets with a place, clues and three states, not tunnels or taverns. A game gives it one JSON book (`secrets`) and calls it:
//!
//! * **A secret** has an id, a name, a free `kind` word (the game decides what a `tunnel` or a `shop` is), a spot on the ground (`at`), a circle where a rumour says it may be (`rumour`, 40 m by default),
//!   how close one must stand to look at it (`reach`, 3 m) and for how long (`seconds`, 2), a line for the small thing one sees there (`sign`) and one for what looking shows (`found`).
//! * **Three states**: *unknown* (0), *rumour* (1: a faded mark that says "maybe here" in the circle, not on the spot) and *found* (2: the place is known, in colour). They are kept in the save as `secret.<id>`.
//! * **Clues** put an unknown secret in rumour: something **said** (`hear` matches a person's words against the clue's words), a small thing **seen** at a spot of the world (`see`), a **sheet** that
//!   lists a mark (`sheet`), a **craft** that knows it (`craft(trade, rank)`). A clue can need other secrets found first. A found secret may `reveal` others (puts them in rumour: the clue to the next).
//! * **Looking** (`look`): at the spot of a secret that is in rumour (not before: without a rumour one does not know to look) it is found. The marks of secrets that are not found are small and show only
//!   when `near` says so (a game draws them within a few metres, or twelve with a trade that reads the ground).
//!
//! All state is in a [`Store`] (the game's save; a map in the tests). The Gobo module `secrets` is what scripts use.
use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use serde::Deserialize;

pub const UNKNOWN: u8 = 0;
pub const RUMOUR: u8 = 1;
pub const FOUND: u8 = 2;

/// The ways a clue can come.
pub const HOWS: [&str; 4] = ["said", "seen", "sheet", "craft"];

fn three() -> f32 {
    3.0
}
fn forty() -> f32 {
    40.0
}
fn two() -> f32 {
    2.0
}

// ---- the data of a game

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Clue {
    /// `said`, `seen`, `sheet` or `craft`.
    pub how: String,
    /// `said`: the words that make it a rumour when they are in what is said (lower case, found inside the text). `sheet`: the marks a sheet must list (a place id).
    #[serde(default)]
    pub words: Vec<String>,
    /// `said`: the key of the person who says it, for the game to say it (a free word).
    #[serde(default)]
    pub who: String,
    /// `said`: the line as the person says it. `seen`: what one sees. `craft`: what the trade notices.
    #[serde(default)]
    pub text: String,
    /// `seen`: where the small thing is.
    #[serde(default)]
    pub at: Option<[f32; 2]>,
    /// `seen`: how close one stands to see it.
    #[serde(default = "three")]
    pub reach: f32,
    /// `craft`: the trade and the rank from which it knows.
    #[serde(default)]
    pub trade: String,
    #[serde(default)]
    pub rank: i64,
    /// `seen`: a free word the game reads to draw the small thing (`draught`, `worn`, `lamp`).
    #[serde(default)]
    pub art: String,
    /// A word the game checks before it lets the clue come (a plate read, a rank): the crate only keeps it.
    #[serde(default, rename = "when")]
    pub cond: String,
    /// Secrets that must be found before the clue counts.
    #[serde(default)]
    pub needs: Vec<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Secret {
    pub id: String,
    pub name: String,
    /// What it is for the game: `tunnel`, `shop`, `master`, `cache`...
    #[serde(default)]
    pub kind: String,
    /// Where it is (x, z).
    pub at: [f32; 2],
    /// Radius of the circle where a rumour says it is.
    #[serde(default = "forty")]
    pub rumour: f32,
    /// How close one stands to look at it, and for how long (seconds).
    #[serde(default = "three")]
    pub reach: f32,
    #[serde(default = "two")]
    pub seconds: f32,
    /// A free word the game reads to draw the small thing at the spot while it is a rumour, and what it draws once it is found.
    #[serde(default)]
    pub art: String,
    #[serde(default)]
    pub found_art: String,
    /// What the small thing there looks like (a draught of cold air), and what looking closely shows.
    #[serde(default)]
    pub sign: String,
    #[serde(default)]
    pub found: String,
    #[serde(default)]
    pub clues: Vec<Clue>,
    /// What a find puts in rumour: the clue to the next.
    #[serde(default)]
    pub reveals: Vec<String>,
    /// Secrets that must be found before any clue of this one counts.
    #[serde(default)]
    pub needs: Vec<String>,
    /// What the game wants to say about it (a free object: the other end of a tunnel, a master, a shop).
    #[serde(default)]
    pub data: serde_json::Value,
}

#[derive(Deserialize)]
struct File {
    secrets: Vec<Secret>,
}

// ---- the save

/// Where the state of the secrets is kept: the game's save, or a map in a test.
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

fn k_state(id: &str) -> String {
    format!("secret.{id}")
}
fn k_order(id: &str) -> String {
    format!("secret.{id}.n")
}
const K_COUNT: &str = "secret.count";

fn hash(text: &str) -> u32 {
    text.bytes().fold(2166136261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619))
}

/// A small thing that was seen, and what it did to its secret.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: String,
    /// What the small thing is.
    pub text: String,
    /// It was the first time (the secret was unknown).
    pub news: bool,
}

// ---- the book

#[derive(Resource, Default, Clone, Debug)]
pub struct Book {
    pub secrets: Vec<Secret>,
    /// What the last find put in rumour (the game tells the player).
    pub revealed: Vec<String>,
}

impl Book {
    /// Reads the book of a game.
    pub fn load(&mut self, json: &str) -> Result<(), String> {
        let file: File = serde_json::from_str(json).map_err(|e| format!("secrets.json: {e}"))?;
        self.secrets = file.secrets;
        self.revealed.clear();
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Secret> {
        self.secrets.iter().find(|s| s.id == id)
    }

    /// The book hangs together: ids are not repeated, clues say something the crate understands, every id that is named exists, a secret does not wait for itself, and
    /// every secret can be known by somebody (a clue it can come from, or a find that reveals it).
    pub fn check(&self) -> Result<(), String> {
        let mut seen: Vec<&str> = vec![];
        for s in &self.secrets {
            if s.id.is_empty() || seen.contains(&s.id.as_str()) {
                return Err(format!("secret '{}': the id is empty or repeated", s.id));
            }
            seen.push(&s.id);
            if s.name.is_empty() {
                return Err(format!("secret {}: no name", s.id));
            }
            if s.rumour < s.reach {
                return Err(format!("secret {}: the rumour circle ({}) is smaller than the reach ({})", s.id, s.rumour, s.reach));
            }
            for other in s.reveals.iter().chain(&s.needs) {
                if *other == s.id {
                    return Err(format!("secret {} names itself", s.id));
                }
                if self.get(other).is_none() {
                    return Err(format!("secret {}: names '{other}', which is not in the book", s.id));
                }
            }
            for c in &s.clues {
                if !HOWS.contains(&c.how.as_str()) {
                    return Err(format!("secret {}: a clue comes by '{}' (one of {})", s.id, c.how, HOWS.join(", ")));
                }
                match c.how.as_str() {
                    "said" if c.words.is_empty() => return Err(format!("secret {}: a said clue has no words", s.id)),
                    "sheet" if c.words.is_empty() => return Err(format!("secret {}: a sheet clue lists nothing", s.id)),
                    "seen" if c.at.is_none() => return Err(format!("secret {}: a seen clue has no place", s.id)),
                    "craft" if c.trade.is_empty() => return Err(format!("secret {}: a craft clue has no trade", s.id)),
                    _ => {}
                }
                for n in &c.needs {
                    if self.get(n).is_none() {
                        return Err(format!("secret {}: a clue needs '{n}', which is not in the book", s.id));
                    }
                }
            }
        }
        // who can be known: a fixpoint over what must be found first
        let mut reach: Vec<&str> = vec![];
        loop {
            let before = reach.len();
            for s in &self.secrets {
                if reach.contains(&s.id.as_str()) || !s.needs.iter().all(|n| reach.contains(&n.as_str())) {
                    continue;
                }
                let by_clue = s.clues.iter().any(|c| c.needs.iter().all(|n| reach.contains(&n.as_str())));
                let by_find = self.secrets.iter().any(|o| reach.contains(&o.id.as_str()) && o.reveals.contains(&s.id));
                if by_clue || by_find {
                    reach.push(&s.id);
                }
            }
            if reach.len() == before {
                break;
            }
        }
        if let Some(s) = self.secrets.iter().find(|s| !reach.contains(&s.id.as_str())) {
            return Err(format!("secret {} can never be known: no clue it can come from and no find reveals it", s.id));
        }
        Ok(())
    }

    // ---- state

    pub fn state(&self, s: &dyn Store, id: &str) -> u8 {
        match s.text(&k_state(id)).as_str() {
            "1" => RUMOUR,
            "2" => FOUND,
            _ => UNKNOWN,
        }
    }

    /// Sets a state (a test, or a game that knows better). A find is counted in the order it came.
    pub fn set_state(&self, s: &mut dyn Store, id: &str, state: u8) {
        if self.get(id).is_none() {
            return;
        }
        let before = self.state(&*s, id);
        let text = if state == UNKNOWN { String::new() } else { state.to_string() };
        s.set_text(&k_state(id), &text);
        if state == FOUND && before != FOUND {
            let n = s.text(K_COUNT).parse::<i64>().unwrap_or(0) + 1;
            s.set_text(K_COUNT, &n.to_string());
            s.set_text(&k_order(id), &n.to_string());
        } else if state != FOUND {
            s.set_text(&k_order(id), "");
        }
    }

    /// 1 for the first secret found, 2 for the next; 0 when it is not found.
    pub fn order(&self, s: &dyn Store, id: &str) -> i64 {
        s.text(&k_order(id)).parse().unwrap_or(0)
    }

    /// The ids of the secrets found, in the order they were found.
    pub fn found_order(&self, s: &dyn Store) -> Vec<String> {
        let mut found: Vec<(i64, String)> = self.secrets.iter().filter(|x| self.state(s, &x.id) == FOUND).map(|x| (self.order(s, &x.id), x.id.clone())).collect();
        found.sort();
        found.into_iter().map(|(_, id)| id).collect()
    }

    pub fn count_in(&self, s: &dyn Store, state: u8) -> usize {
        self.secrets.iter().filter(|x| self.state(s, &x.id) == state).count()
    }

    /// Can anything about it be known yet (what it needs is found)?
    pub fn open(&self, s: &dyn Store, sec: &Secret) -> bool {
        sec.needs.iter().all(|n| self.state(s, n) == FOUND)
    }

    fn clue_ok(&self, s: &dyn Store, c: &Clue) -> bool {
        c.needs.iter().all(|n| self.state(s, n) == FOUND)
    }

    /// An unknown secret becomes a rumour. True when it was news.
    pub fn rumour(&self, s: &mut dyn Store, id: &str) -> bool {
        if self.get(id).is_some() && self.state(&*s, id) == UNKNOWN {
            self.set_state(s, id, RUMOUR);
            return true;
        }
        false
    }

    // ---- the clues

    /// Somebody says something: every unknown secret that has a said clue with words in it is a rumour now. The ids that were news.
    pub fn hear(&self, s: &mut dyn Store, text: &str) -> Vec<String> {
        let words = text.to_lowercase();
        let mut news = vec![];
        for sec in &self.secrets {
            if self.state(&*s, &sec.id) != UNKNOWN || !self.open(&*s, sec) {
                continue;
            }
            let said = sec.clues.iter().any(|c| c.how == "said" && self.clue_ok(&*s, c) && c.words.iter().any(|w| words.contains(&w.to_lowercase())));
            if said {
                self.set_state(s, &sec.id, RUMOUR);
                news.push(sec.id.clone());
            }
        }
        news
    }

    /// A trade of this rank knows: the secrets with a craft clue for it that is not out of reach are rumours now.
    pub fn craft(&self, s: &mut dyn Store, trade: &str, rank: i64) -> Vec<String> {
        let mut news = vec![];
        for sec in &self.secrets {
            if self.state(&*s, &sec.id) != UNKNOWN || !self.open(&*s, sec) {
                continue;
            }
            if sec.clues.iter().any(|c| c.how == "craft" && c.trade == trade && rank >= c.rank && self.clue_ok(&*s, c)) {
                self.set_state(s, &sec.id, RUMOUR);
                news.push(sec.id.clone());
            }
        }
        news
    }

    /// A sheet lists these marks: a secret with a sheet clue that names one of them is a rumour now.
    pub fn sheet(&self, s: &mut dyn Store, listed: &[&str]) -> Vec<String> {
        let mut news = vec![];
        for sec in &self.secrets {
            if self.state(&*s, &sec.id) != UNKNOWN || !self.open(&*s, sec) {
                continue;
            }
            if sec.clues.iter().any(|c| c.how == "sheet" && self.clue_ok(&*s, c) && c.words.iter().any(|w| listed.contains(&w.as_str()))) {
                self.set_state(s, &sec.id, RUMOUR);
                news.push(sec.id.clone());
            }
        }
        news
    }

    /// The small thing seen at this spot (a seen clue within its reach): what it is, and the secret is a rumour now. Looking again says it again, with no news.
    pub fn see(&self, s: &mut dyn Store, x: f32, z: f32) -> Option<Seen> {
        for sec in &self.secrets {
            if self.state(&*s, &sec.id) == FOUND || !self.open(&*s, sec) {
                continue;
            }
            for c in sec.clues.iter().filter(|c| c.how == "seen" && self.clue_ok(&*s, c)) {
                let [cx, cz] = c.at.unwrap_or_default();
                if (cx - x).hypot(cz - z) <= c.reach {
                    let news = self.state(&*s, &sec.id) == UNKNOWN;
                    if news {
                        self.set_state(s, &sec.id, RUMOUR);
                    }
                    return Some(Seen { id: sec.id.clone(), text: c.text.clone(), news });
                }
            }
        }
        None
    }

    /// The same as `see`, changing nothing: what is there to be looked at (a game uses it to offer the key).
    pub fn sign_at(&self, s: &dyn Store, x: f32, z: f32) -> Option<Seen> {
        for sec in &self.secrets {
            if self.state(s, &sec.id) == FOUND || !self.open(s, sec) {
                continue;
            }
            for c in sec.clues.iter().filter(|c| c.how == "seen" && self.clue_ok(s, c)) {
                let [cx, cz] = c.at.unwrap_or_default();
                if (cx - x).hypot(cz - z) <= c.reach {
                    return Some(Seen { id: sec.id.clone(), text: c.text.clone(), news: self.state(s, &sec.id) == UNKNOWN });
                }
            }
        }
        None
    }

    /// The secret in rumour whose spot is within reach of this point (the nearest), or none.
    pub fn at_hand(&self, s: &dyn Store, x: f32, z: f32) -> Option<&Secret> {
        self.secrets
            .iter()
            .filter(|sec| self.state(s, &sec.id) == RUMOUR && (sec.at[0] - x).hypot(sec.at[1] - z) <= sec.reach)
            .min_by(|a, b| (a.at[0] - x).hypot(a.at[1] - z).total_cmp(&(b.at[0] - x).hypot(b.at[1] - z)))
    }

    /// Looks closely at the spot one stands on: a secret in rumour within reach is found, and what it reveals becomes a rumour (`self.revealed` says which). The id.
    pub fn look(&mut self, s: &mut dyn Store, x: f32, z: f32) -> Option<String> {
        let id = self.at_hand(&*s, x, z)?.id.clone();
        self.find(s, &id);
        Some(id)
    }

    /// Marks a secret found (looking, opening, or a game that finds it another way) and reveals the next ones. The ids put in rumour.
    pub fn find(&mut self, s: &mut dyn Store, id: &str) -> Vec<String> {
        self.revealed.clear();
        let Some(sec) = self.get(id).cloned() else { return vec![] };
        if self.state(&*s, id) == FOUND {
            return vec![];
        }
        self.set_state(s, id, FOUND);
        for next in &sec.reveals {
            if self.rumour(s, next) {
                self.revealed.push(next.clone());
            }
        }
        self.revealed.clone()
    }

    // ---- where

    /// Where a rumour puts the mark: somewhere in the circle, not on the spot. The same each time (a hash of the id).
    pub fn rumour_at(&self, id: &str) -> (f32, f32) {
        let Some(sec) = self.get(id) else { return (0.0, 0.0) };
        let h = hash(id);
        let angle = (h % 3600) as f32 / 3600.0 * std::f32::consts::TAU;
        let far = 0.3 + 0.35 * ((h / 3600) % 1000) as f32 / 1000.0;
        (sec.at[0] + angle.cos() * sec.rumour * far, sec.at[1] + angle.sin() * sec.rumour * far)
    }

    /// The secrets whose spot lies within `radius` metres of a point (any state).
    pub fn near(&self, x: f32, z: f32, radius: f32) -> Vec<&Secret> {
        self.secrets.iter().filter(|s| (s.at[0] - x).hypot(s.at[1] - z) <= radius).collect()
    }

    /// The seen clues, as (secret, clue index) for each, to draw their small things.
    pub fn signs(&self) -> Vec<(&Secret, usize)> {
        self.secrets.iter().flat_map(|s| s.clues.iter().enumerate().filter(|(_, c)| c.how == "seen").map(move |(i, _)| (s, i))).collect()
    }

    /// The clues of a secret in words, for the panel and the archive.
    pub fn clue_lines(&self, id: &str) -> Vec<String> {
        let Some(sec) = self.get(id) else { return vec![] };
        let mut out = vec![];
        for c in &sec.clues {
            let needs = if c.needs.is_empty() { String::new() } else { format!(" (after {})", c.needs.join(", ")) };
            let when = if c.cond.is_empty() { String::new() } else { format!(" [{}]", c.cond) };
            out.push(match c.how.as_str() {
                "said" => format!("said by {}: \"{}\"{when}{needs}", if c.who.is_empty() { "somebody" } else { &c.who }, c.words.join("\", \"")),
                "seen" => {
                    let [x, z] = c.at.unwrap_or_default();
                    format!("seen at {x:.0}, {z:.0}: {}{needs}", c.text)
                }
                "sheet" => format!("a sheet that lists {}{needs}", c.words.join(", ")),
                _ => format!("{} rank {} notices it{needs}", c.trade, c.rank),
            });
        }
        for other in self.secrets.iter().filter(|o| o.reveals.contains(&id.to_string())) {
            out.push(format!("finding {} points here", other.name));
        }
        out
    }

    /// Forgets everything the book keeps (a test).
    pub fn forget(&mut self, s: &mut dyn Store) {
        for sec in &self.secrets {
            s.set_text(&k_state(&sec.id), "");
            s.set_text(&k_order(&sec.id), "");
        }
        s.set_text(K_COUNT, "");
        self.revealed.clear();
    }

    /// `id=state` of every secret, for a test.
    pub fn list(&self, s: &dyn Store) -> String {
        self.secrets.iter().map(|x| format!("{}={}", x.id, self.state(s, &x.id))).collect::<Vec<_>>().join(" ")
    }
}

// ---- the Gobo module

/// A field of the game's data of a secret as text (see the Gobo `field`).
pub fn field_of(sec: &Secret, key: &str) -> String {
    let mut v = &sec.data;
    for part in key.split('.') {
        v = match part.parse::<usize>() {
            Ok(i) if v.is_array() => &v[i],
            _ => &v[part],
        };
    }
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(t) => t.clone(),
        serde_json::Value::Array(a) => a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

fn book<R>(ctx: &mut HostCtx, f: impl FnOnce(&mut Book, &mut GoboSave) -> R) -> R {
    let world = ctx.world();
    world.resource_scope(|world: &mut World, mut book: Mut<Book>| {
        let mut save = world.resource_mut::<GoboSave>();
        f(&mut book, &mut save)
    })
}

fn read<R>(ctx: &mut HostCtx, f: impl FnOnce(&Book, &GoboSave) -> R) -> R {
    let world = ctx.world();
    f(world.resource::<Book>(), world.resource::<GoboSave>())
}

fn get<R: Default>(ctx: &mut HostCtx, id: &str, f: impl FnOnce(&Secret) -> R) -> R {
    ctx.world().resource::<Book>().get(id).map(f).unwrap_or_default()
}

fn clue_of<R: Default>(ctx: &mut HostCtx, id: &str, i: i64, f: impl FnOnce(&Clue) -> R) -> R {
    let book = ctx.world().resource::<Book>();
    let Some(sec) = book.get(id) else { return R::default() };
    usize::try_from(i).ok().and_then(|i| sec.clues.get(i)).map(f).unwrap_or_default()
}

pub struct SecretsApi;

/// Secrets: a place, clues and three states. Said, seen, sheet and craft clues make a rumour; looking closely at the spot of a rumour finds it; a find reveals the next.
#[gobo::module(name = "secrets", ctx = HostCtx)]
impl SecretsApi {
    // ---- the book
    /// How many secrets the book has, and their ids.
    pub fn count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<Book>().secrets.len() as i64
    }
    pub fn ids(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<Book>().secrets.iter().map(|s| s.id.clone()).collect()
    }
    /// The ids of the secrets of a kind.
    pub fn ids_of(ctx: &mut HostCtx, kind: String) -> Vec<String> {
        ctx.world().resource::<Book>().secrets.iter().filter(|s| s.kind == kind).map(|s| s.id.clone()).collect()
    }
    pub fn name(ctx: &mut HostCtx, id: String) -> String {
        get(ctx, &id, |s| s.name.clone())
    }
    pub fn kind(ctx: &mut HostCtx, id: String) -> String {
        get(ctx, &id, |s| s.kind.clone())
    }
    /// Where the spot is.
    pub fn at_x(ctx: &mut HostCtx, id: String) -> f64 {
        get(ctx, &id, |s| f64::from(s.at[0]))
    }
    pub fn at_z(ctx: &mut HostCtx, id: String) -> f64 {
        get(ctx, &id, |s| f64::from(s.at[1]))
    }
    /// Where a rumour puts the mark (inside the circle, never on the spot), and the radius of the circle.
    pub fn rumour_x(ctx: &mut HostCtx, id: String) -> f64 {
        f64::from(ctx.world().resource::<Book>().rumour_at(&id).0)
    }
    pub fn rumour_z(ctx: &mut HostCtx, id: String) -> f64 {
        f64::from(ctx.world().resource::<Book>().rumour_at(&id).1)
    }
    pub fn rumour_radius(ctx: &mut HostCtx, id: String) -> f64 {
        get(ctx, &id, |s| f64::from(s.rumour))
    }
    /// How close one stands to look, and for how many seconds.
    pub fn reach(ctx: &mut HostCtx, id: String) -> f64 {
        get(ctx, &id, |s| f64::from(s.reach))
    }
    pub fn seconds(ctx: &mut HostCtx, id: String) -> f64 {
        get(ctx, &id, |s| f64::from(s.seconds))
    }
    /// What the small thing at the spot looks like, and what looking closely shows.
    pub fn sign(ctx: &mut HostCtx, id: String) -> String {
        get(ctx, &id, |s| s.sign.clone())
    }
    pub fn art(ctx: &mut HostCtx, id: String) -> String {
        get(ctx, &id, |s| s.art.clone())
    }
    pub fn found_art(ctx: &mut HostCtx, id: String) -> String {
        get(ctx, &id, |s| s.found_art.clone())
    }
    pub fn found_text(ctx: &mut HostCtx, id: String) -> String {
        get(ctx, &id, |s| s.found.clone())
    }
    /// A field of the game's own data of the secret (`to`, `master`...): text, a number as text, or a list joined with commas; a path with dots goes inside (`to.0` is the first of a list).
    pub fn field(ctx: &mut HostCtx, id: String, key: String) -> String {
        get(ctx, &id, |s| field_of(s, &key))
    }
    pub fn field_number(ctx: &mut HostCtx, id: String, key: String) -> f64 {
        get(ctx, &id, |s| field_of(s, &key).parse().unwrap_or(0.0))
    }
    /// The ids this one reveals when it is found.
    pub fn reveals(ctx: &mut HostCtx, id: String) -> Vec<String> {
        get(ctx, &id, |s| s.reveals.clone())
    }
    /// The clues of a secret: how many, and for each how it comes (`said`...), who says it, the line, the condition the game checks, and where a seen one is.
    pub fn clue_count(ctx: &mut HostCtx, id: String) -> i64 {
        get(ctx, &id, |s| s.clues.len() as i64)
    }
    pub fn clue_how(ctx: &mut HostCtx, id: String, i: i64) -> String {
        clue_of(ctx, &id, i, |c| c.how.clone())
    }
    pub fn clue_who(ctx: &mut HostCtx, id: String, i: i64) -> String {
        clue_of(ctx, &id, i, |c| c.who.clone())
    }
    pub fn clue_art(ctx: &mut HostCtx, id: String, i: i64) -> String {
        clue_of(ctx, &id, i, |c| c.art.clone())
    }
    pub fn clue_text(ctx: &mut HostCtx, id: String, i: i64) -> String {
        clue_of(ctx, &id, i, |c| c.text.clone())
    }
    pub fn clue_when(ctx: &mut HostCtx, id: String, i: i64) -> String {
        clue_of(ctx, &id, i, |c| c.cond.clone())
    }
    pub fn clue_x(ctx: &mut HostCtx, id: String, i: i64) -> f64 {
        clue_of(ctx, &id, i, |c| f64::from(c.at.unwrap_or_default()[0]))
    }
    pub fn clue_z(ctx: &mut HostCtx, id: String, i: i64) -> f64 {
        clue_of(ctx, &id, i, |c| f64::from(c.at.unwrap_or_default()[1]))
    }
    /// Can the clue come now (what it needs is found)?
    pub fn clue_open(ctx: &mut HostCtx, id: String, i: i64) -> bool {
        read(ctx, |b, s| {
            let Some(sec) = b.get(&id) else { return false };
            let Some(c) = usize::try_from(i).ok().and_then(|i| sec.clues.get(i)) else { return false };
            b.open(s, sec) && b.clue_ok(s, c)
        })
    }
    /// The clues of a secret in words.
    pub fn clue_lines(ctx: &mut HostCtx, id: String) -> Vec<String> {
        ctx.world().resource::<Book>().clue_lines(&id)
    }

    // ---- the state
    /// 0 unknown, 1 rumour, 2 found.
    pub fn state(ctx: &mut HostCtx, id: String) -> i64 {
        read(ctx, |b, s| i64::from(b.state(s, &id)))
    }
    /// Sets a state (a test).
    pub fn set_state(ctx: &mut HostCtx, id: String, state: i64) {
        book(ctx, |b, s| b.set_state(s, &id, state.clamp(0, 2) as u8));
    }
    /// 1 for the first secret found, 2 for the next; 0 when it is not found.
    pub fn order(ctx: &mut HostCtx, id: String) -> i64 {
        read(ctx, |b, s| b.order(s, &id))
    }
    pub fn found_count(ctx: &mut HostCtx) -> i64 {
        read(ctx, |b, s| b.count_in(s, FOUND) as i64)
    }
    pub fn rumour_count(ctx: &mut HostCtx) -> i64 {
        read(ctx, |b, s| b.count_in(s, RUMOUR) as i64)
    }
    /// Can anything about it be known yet (what it needs is found)?
    pub fn open(ctx: &mut HostCtx, id: String) -> bool {
        read(ctx, |b, s| b.get(&id).is_some_and(|sec| b.open(s, sec)))
    }

    // ---- the clues
    /// Somebody says something: the secrets with a said clue in it are rumours now. The ids that were news.
    pub fn hear(ctx: &mut HostCtx, text: String) -> Vec<String> {
        book(ctx, |b, s| b.hear(s, &text))
    }
    /// A trade of this rank knows what it knows. The ids that were news.
    pub fn craft(ctx: &mut HostCtx, trade: String, rank: i64) -> Vec<String> {
        book(ctx, |b, s| b.craft(s, &trade, rank))
    }
    /// A sheet lists these marks (ids joined with commas). The ids that were news.
    pub fn sheet(ctx: &mut HostCtx, listed: String) -> Vec<String> {
        book(ctx, |b, s| {
            let ids: Vec<&str> = listed.split(',').filter(|x| !x.is_empty()).collect();
            b.sheet(s, &ids)
        })
    }
    /// Looks at the small thing of a seen clue near this spot: `id|what one sees|1 when it was news`, or empty when there is none.
    pub fn see(ctx: &mut HostCtx, x: f64, z: f64) -> String {
        book(ctx, |b, s| b.see(s, x as f32, z as f32).map(|v| format!("{}|{}|{}", v.id, v.text, i32::from(v.news))).unwrap_or_default())
    }
    /// What `see` would show here, changing nothing: `id|what one sees|1 when it would be news`, or empty.
    pub fn sign_at(ctx: &mut HostCtx, x: f64, z: f64) -> String {
        read(ctx, |b, s| b.sign_at(s, x as f32, z as f32).map(|v| format!("{}|{}|{}", v.id, v.text, i32::from(v.news))).unwrap_or_default())
    }
    /// The id of the secret in rumour within reach of this spot, or empty.
    pub fn at_hand(ctx: &mut HostCtx, x: f64, z: f64) -> String {
        read(ctx, |b, s| b.at_hand(s, x as f32, z as f32).map(|v| v.id.clone()).unwrap_or_default())
    }
    /// Looks closely at the spot: a secret in rumour within reach is found (its id), or empty. `revealed` says what that put in rumour.
    pub fn look(ctx: &mut HostCtx, x: f64, z: f64) -> String {
        book(ctx, |b, s| b.look(s, x as f32, z as f32).unwrap_or_default())
    }
    /// Marks a secret found by another way (a chest opened, a door used) and reveals the next ones. The ids that were news.
    pub fn find(ctx: &mut HostCtx, id: String) -> Vec<String> {
        book(ctx, |b, s| b.find(s, &id))
    }
    /// What the last find put in rumour.
    pub fn revealed(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<Book>().revealed.clone()
    }
    /// The ids of the secrets whose spot is within this many metres (any state).
    pub fn near(ctx: &mut HostCtx, x: f64, z: f64, radius: f64) -> Vec<String> {
        ctx.world().resource::<Book>().near(x as f32, z as f32, radius as f32).into_iter().map(|s| s.id.clone()).collect()
    }
    /// A line for a test: `id=state` of every secret.
    pub fn list(ctx: &mut HostCtx) -> String {
        read(ctx, |b, s| b.list(s))
    }
    /// Forgets all the book keeps (a test).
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
            error!("prism.secrets: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(SecretsApi::module());
        app.init_resource::<Book>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `secrets` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.secrets (made by `cargo test` in crate/): the secrets module.\n{}", SecretsApi::module().goboi())
}
