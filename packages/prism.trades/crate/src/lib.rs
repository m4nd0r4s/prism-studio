//! `prism.trades`: how a character enters a trade and grows in it.
//!
//! * **The Faísca.** Every trade has a master. A player enters in one of two ways: asks the master (`enter(.., asked = true)`), or starts alone, and the master who watches
//!   notices (`event`: the game tells what the player did, the trade's table says which happening and how many make the master notice), comments on it and offers to teach.
//! * **Measured gestures.** A trade measures a gesture and says the result in words (`measure`). The master comments each distinct mistake once, until the player
//!   gets the gesture right.
//! * **Trade techniques.** A path of techniques for each trade, unlocked by the spark, the rank, an experience (`event`) or a direction. Active ones go to the key slots
//!   of the game (the game reads `take_learned`), passive ones are always on (`has`).
//!
//! The crate keeps the book (what the game's `trades.json` says), the master's voice and the feedback line (queues for the game's screen) and reads and writes its state
//! in the profile of `GoboSave` (`trade.<id>.*`). The Gobo module `trades` is what scripts use.
use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use serde::Deserialize;

// ---- the data of a game

/// The master of a trade and what they say.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Master {
    pub name: String,
    /// The key of the person in the game's world ("smith").
    #[serde(default)]
    pub key: String,
    pub place: String,
    /// The happening that makes the master notice, how many of it, and how the table says it.
    #[serde(default)]
    pub notice_event: String,
    #[serde(default = "one")]
    pub notice_count: i64,
    #[serde(default)]
    pub how: String,
    /// The master is already a person in the world (the others come with their trade).
    #[serde(default)]
    pub exists: bool,
    /// What the master says on noticing, before the comment on what was done.
    pub watch: String,
    /// The offer that ends the notice.
    pub offer: String,
    /// What the master says when asked to teach, and when taking the player in after noticing.
    pub ask: String,
    pub teach: String,
}

fn one() -> i64 {
    1
}
fn yes() -> bool {
    true
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Trade {
    pub id: String,
    pub name: String,
    pub master: Master,
}

/// A way a gesture can go wrong: what the screen says, and what the master says (once).
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Mistake {
    pub id: String,
    pub said: String,
    pub master: String,
}

/// A gesture the trade measures: what the screen says when it is right, and the way it can fail.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Gesture {
    pub trade: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub right: String,
    /// What the master says when the player gets it right after being commented.
    #[serde(default)]
    pub master_right: String,
    #[serde(default)]
    pub mistakes: Vec<Mistake>,
}

/// A technique of a trade. `kind`: "active" (a key slot) or "passive" (always on). `side`: "work" or "fight". `post`: "spark", "craft", "turn" or "mastery" (the four steps).
/// `unlock`: "spark", "rank:N", "event:name", "direction" or "secret:id" (taught by a hidden master: only `grant` opens it).
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Technique {
    pub id: String,
    pub trade: String,
    pub name: String,
    pub text: String,
    pub icon: String,
    pub kind: String,
    pub side: String,
    pub post: String,
    pub unlock: String,
    /// What the master says to hint at how to earn it (the notebook shows it as the master's word).
    #[serde(default)]
    pub hint: String,
    #[serde(default)]
    pub cost: i32,
    #[serde(default)]
    pub cost_kind: String,
    #[serde(default)]
    pub cooldown: i32,
    #[serde(default)]
    pub numbers: BTreeMap<String, f32>,
    /// It does something in the game (false: data only).
    #[serde(default = "yes")]
    pub live: bool,
    #[serde(default)]
    pub why: String,
}

impl Technique {
    pub fn is_active(&self) -> bool {
        self.kind == "active"
    }
}

#[derive(Deserialize, Default)]
struct BookFile {
    trades: Vec<Trade>,
    #[serde(default)]
    gestures: Vec<Gesture>,
    #[serde(default)]
    techniques: Vec<Technique>,
}

// ---- the saved state

/// Where the state of a profile lives: `GoboSave` in the game, a map in a test.
pub trait Store {
    fn int(&self, key: &str) -> i64;
    fn set_int(&mut self, key: &str, value: i64);
    fn text(&self, key: &str) -> String;
    fn set_text(&mut self, key: &str, value: &str);
}

impl Store for GoboSave {
    fn int(&self, key: &str) -> i64 {
        self.get_int(key, 0)
    }
    fn set_int(&mut self, key: &str, value: i64) {
        self.set(key, SaveValue::Int(value));
    }
    fn text(&self, key: &str) -> String {
        self.get_string(key, "")
    }
    fn set_text(&mut self, key: &str, value: &str) {
        self.set(key, SaveValue::Str(value.to_string()));
    }
}

/// A store in memory.
#[derive(Default)]
pub struct MapStore(pub BTreeMap<String, String>);

impl Store for MapStore {
    fn int(&self, key: &str) -> i64 {
        self.0.get(key).and_then(|v| v.parse().ok()).unwrap_or(0)
    }
    fn set_int(&mut self, key: &str, value: i64) {
        self.0.insert(key.to_string(), value.to_string());
    }
    fn text(&self, key: &str) -> String {
        self.0.get(key).cloned().unwrap_or_default()
    }
    fn set_text(&mut self, key: &str, value: &str) {
        self.0.insert(key.to_string(), value.to_string());
    }
}

fn key(trade: &str, what: &str) -> String {
    format!("trade.{trade}.{what}")
}

// ---- what is on the screen

/// The master's voice: who and what, and the seconds left on screen.
#[derive(Clone, Debug, Default)]
pub struct Voice {
    pub who: String,
    pub line: String,
    pub left: f32,
}

/// The measured result of the last gesture.
#[derive(Clone, Debug, Default)]
pub struct Feedback {
    pub text: String,
    pub ok: bool,
    pub left: f32,
}

/// A gesture report from Rust code, applied by a system with the save at hand.
#[derive(Clone, Debug)]
pub struct Report {
    pub trade: String,
    pub gesture: String,
    pub mistake: String,
    pub said: String,
}

#[derive(Resource, Default)]
pub struct TradeBook {
    pub trades: Vec<Trade>,
    pub gestures: Vec<Gesture>,
    pub techniques: Vec<Technique>,
    reports: VecDeque<Report>,
    happenings: VecDeque<(String, String)>,
    queue: VecDeque<(String, String)>,
    pub voice: Voice,
    pub feedback: Feedback,
    learned: Vec<String>,
    news: VecDeque<String>,
}

/// How long a line of the master stays, by its length.
pub fn voice_seconds(line: &str) -> f32 {
    (3.0 + 0.055 * line.chars().count() as f32).clamp(3.5, 11.0)
}

impl TradeBook {
    pub fn load_json(&mut self, json: &str) -> Result<(), String> {
        let file: BookFile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.trades = file.trades;
        self.gestures = file.gestures;
        self.techniques = file.techniques;
        self.check()
    }

    /// The data hangs together: every gesture and technique belongs to a trade, ids are not repeated, an unlock says something the book understands.
    pub fn check(&self) -> Result<(), String> {
        let mut seen: Vec<&str> = vec![];
        for t in &self.techniques {
            if self.trade(&t.trade).is_none() {
                return Err(format!("technique {} is of no trade ({})", t.id, t.trade));
            }
            if seen.contains(&t.id.as_str()) {
                return Err(format!("technique {} twice", t.id));
            }
            seen.push(&t.id);
            if !matches!(t.kind.as_str(), "active" | "passive") || !matches!(t.side.as_str(), "work" | "fight") || !matches!(t.post.as_str(), "spark" | "craft" | "turn" | "mastery") {
                return Err(format!("technique {} has a kind, side or post the book does not know", t.id));
            }
            let ok = t.unlock == "spark" || t.unlock == "direction" || t.unlock.strip_prefix("rank:").is_some_and(|n| n.parse::<i64>().is_ok()) || t.unlock.strip_prefix("event:").is_some_and(|n| !n.is_empty()) || t.unlock.strip_prefix("secret:").is_some_and(|n| !n.is_empty());
            if !ok {
                return Err(format!("technique {} unlocks by '{}'", t.id, t.unlock));
            }
        }
        for g in &self.gestures {
            if self.trade(&g.trade).is_none() {
                return Err(format!("gesture {} is of no trade ({})", g.id, g.trade));
            }
        }
        Ok(())
    }

    pub fn trade(&self, id: &str) -> Option<&Trade> {
        self.trades.iter().find(|t| t.id == id)
    }

    pub fn technique(&self, id: &str) -> Option<&Technique> {
        self.techniques.iter().find(|t| t.id == id)
    }

    fn gesture(&self, trade: &str, id: &str) -> Option<&Gesture> {
        self.gestures.iter().find(|g| g.trade == trade && g.id == id)
    }

    pub fn techniques_of<'a>(&'a self, trade: &'a str) -> impl Iterator<Item = &'a Technique> {
        self.techniques.iter().filter(move |t| t.trade == trade)
    }

    // ---- state

    /// The master took the player in (asked, or after noticing and being talked to).
    pub fn entered(&self, s: &dyn Store, trade: &str) -> bool {
        s.int(&key(trade, "spark")) > 0
    }

    /// The master noticed the player and offered.
    pub fn noticed(&self, s: &dyn Store, trade: &str) -> bool {
        s.int(&key(trade, "noticed")) > 0
    }

    /// The master follows the work: they commented once, or took the player in.
    pub fn watching(&self, s: &dyn Store, trade: &str) -> bool {
        self.entered(s, trade) || self.noticed(s, trade)
    }

    pub fn rank(&self, s: &dyn Store, trade: &str) -> i64 {
        s.int(&key(trade, "rank"))
    }

    pub fn count_of(&self, s: &dyn Store, trade: &str, event: &str) -> i64 {
        s.int(&key(trade, &format!("n.{event}")))
    }

    pub fn is_known(&self, s: &dyn Store, id: &str) -> bool {
        self.technique(id).is_some_and(|t| s.text(&key(&t.trade, "known")).contains(&format!("|{id}|")))
    }

    /// A number of a technique the player knows (0 when they do not): how much less, how much slower, what a passive changes.
    pub fn passive(&self, s: &dyn Store, id: &str, number: &str) -> f32 {
        if !self.is_known(s, id) {
            return 0.0;
        }
        self.technique(id).and_then(|t| t.numbers.get(number).copied()).unwrap_or(0.0)
    }

    /// The techniques of a trade that the player knows, in the order the book lists them.
    pub fn known(&self, s: &dyn Store, trade: &str) -> Vec<String> {
        self.techniques_of(trade).filter(|t| self.is_known(s, &t.id)).map(|t| t.id.clone()).collect()
    }

    fn due(&self, s: &dyn Store, t: &Technique) -> bool {
        if !self.entered(s, &t.trade) {
            return false;
        }
        if t.unlock == "spark" {
            true
        } else if let Some(n) = t.unlock.strip_prefix("rank:") {
            self.rank(s, &t.trade) >= n.parse().unwrap_or(i64::MAX)
        } else if let Some(name) = t.unlock.strip_prefix("event:") {
            self.count_of(s, &t.trade, name) > 0
        } else {
            // a direction, or a hidden master's lesson (`secret:id`): there is no system to choose one yet, `grant` is the only way in
            false
        }
    }

    fn learn(&mut self, s: &mut dyn Store, id: &str, say: bool) -> bool {
        let Some(t) = self.technique(id).cloned() else { return false };
        if self.is_known(s, id) {
            return false;
        }
        let k = key(&t.trade, "known");
        let all = s.text(&k);
        s.set_text(&k, &format!("{}{}|", if all.is_empty() { "|" } else { &all }, id));
        self.learned.push(id.to_string());
        // a lesson of a hidden master (`secret:id`) is told by the game, in that master's words, not by the master of the trade
        if say && !t.unlock.starts_with("secret:") {
            let master = self.trade(&t.trade).map(|x| x.master.name.clone()).unwrap_or_default();
            self.news.push_back(format!("{master} teaches you {}.", t.name));
        }
        true
    }

    /// Learns what is due now for a trade. The ids learned.
    pub fn unlock(&mut self, s: &mut dyn Store, trade: &str) -> Vec<String> {
        let due: Vec<String> = self.techniques_of(trade).filter(|t| !self.is_known(s, &t.id) && self.due(s, t)).map(|t| t.id.clone()).collect();
        due.into_iter().filter(|id| self.learn(s, id, true)).collect()
    }

    /// Gives a technique whatever it asks (a direction taken, a test).
    pub fn grant(&mut self, s: &mut dyn Store, id: &str) -> bool {
        self.learn(s, id, true)
    }

    /// The game raised the rank of the trade (it only goes up).
    pub fn set_rank(&mut self, s: &mut dyn Store, trade: &str, rank: i64) {
        if rank > self.rank(s, trade) {
            s.set_int(&key(trade, "rank"), rank);
        }
        self.unlock(s, trade);
    }

    // ---- the entrance

    /// Something the trade watches for happened. When it is what makes the master notice the player, the master does, and says so (true).
    pub fn event(&mut self, s: &mut dyn Store, trade: &str, name: &str) -> bool {
        let k = key(trade, &format!("n.{name}"));
        let n = s.int(&k) + 1;
        s.set_int(&k, n);
        let Some(master) = self.trade(trade).map(|t| t.master.clone()) else { return false };
        let mut noticed = false;
        if !self.watching(s, trade) && master.notice_event == name && n >= master.notice_count {
            s.set_int(&key(trade, "noticed"), 1);
            let last = s.text(&key(trade, "last"));
            let comment = self.comment_for(trade, &last);
            if !comment.is_empty() {
                s.set_int(&key(trade, &format!("m.{last}")), 1);
            }
            let line = [master.watch.as_str(), comment.as_str(), master.offer.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" ");
            self.say(&master.name, &line);
            noticed = true;
        }
        self.unlock(s, trade);
        noticed
    }

    fn comment_for(&self, trade: &str, mistake: &str) -> String {
        self.gestures.iter().filter(|g| g.trade == trade).flat_map(|g| &g.mistakes).find(|m| m.id == mistake).map(|m| m.master.clone()).unwrap_or_default()
    }

    /// The player is taken in: by asking the master, or by answering the offer. What the master says (empty when the player was in already).
    pub fn enter(&mut self, s: &mut dyn Store, trade: &str, asked: bool) -> String {
        if self.entered(s, trade) {
            return String::new();
        }
        let Some(master) = self.trade(trade).map(|t| t.master.clone()) else { return String::new() };
        s.set_int(&key(trade, "spark"), 1);
        s.set_int(&key(trade, "noticed"), 1);
        self.unlock(s, trade);
        if asked { master.ask } else { master.teach }
    }

    /// The player speaks to the master: the offer is answered, or it is asked for now. What the master says; empty when there is nothing new.
    pub fn talk(&mut self, s: &mut dyn Store, trade: &str) -> String {
        if self.entered(s, trade) {
            return String::new();
        }
        let asked = !self.noticed(s, trade);
        self.enter(s, trade, asked)
    }

    // ---- gestures

    /// A gesture was measured. `mistake` is empty when it was right. The words go to the feedback line; the master comments a mistake once, and praises the first
    /// right result after a comment. `said` empty: the book's words for it.
    pub fn measure(&mut self, s: &mut dyn Store, trade: &str, gesture: &str, mistake: &str, said: &str) {
        info!("FX trade gesture {trade}/{gesture} {}", if mistake.is_empty() { "right" } else { mistake });
        let g = self.gesture(trade, gesture).cloned();
        let m = g.as_ref().and_then(|g| g.mistakes.iter().find(|m| m.id == mistake)).cloned();
        let words = if !said.is_empty() {
            said.to_string()
        } else if let Some(m) = &m {
            m.said.clone()
        } else {
            g.as_ref().map(|g| g.right.clone()).unwrap_or_default()
        };
        if !words.is_empty() {
            self.feedback = Feedback { text: words, ok: mistake.is_empty(), left: 4.5 };
        }
        let Some(master) = self.trade(trade).map(|t| t.master.clone()) else { return };
        let mastered = key(trade, &format!("g.{gesture}"));
        if !mistake.is_empty() {
            s.set_text(&key(trade, "last"), mistake);
            if self.watching(s, trade) && s.int(&mastered) == 0 {
                let seen = key(trade, &format!("m.{mistake}"));
                if s.int(&seen) == 0 {
                    s.set_int(&seen, 1);
                    if let Some(m) = m.filter(|m| !m.master.is_empty()) {
                        self.say(&master.name, &m.master);
                    }
                }
            }
        } else if self.watching(s, trade) && s.int(&mastered) == 0 {
            let commented = g.as_ref().is_some_and(|g| g.mistakes.iter().any(|m| s.int(&key(trade, &format!("m.{}", m.id))) > 0));
            if commented {
                s.set_int(&mastered, 1);
                if let Some(line) = g.as_ref().map(|g| g.master_right.clone()).filter(|l| !l.is_empty()) {
                    self.say(&master.name, &line);
                }
            }
        }
    }

    /// A gesture reported from Rust, applied by the `apply_reports` system.
    pub fn report(&mut self, trade: &str, gesture: &str, mistake: &str, said: &str) {
        self.reports.push_back(Report { trade: trade.into(), gesture: gesture.into(), mistake: mistake.into(), said: said.into() });
    }

    /// Something the trade watches for happened, told from Rust code (applied by the `apply_reports` system).
    pub fn happened(&mut self, trade: &str, name: &str) {
        self.happenings.push_back((trade.into(), name.into()));
    }

    pub fn apply(&mut self, s: &mut dyn Store) {
        while let Some(r) = self.reports.pop_front() {
            self.measure(s, &r.trade, &r.gesture, &r.mistake, &r.said);
        }
        while let Some((trade, name)) = self.happenings.pop_front() {
            self.event(s, &trade, &name);
        }
    }

    // ---- the screen

    /// The master says a line: it waits behind the one on screen.
    pub fn say(&mut self, who: &str, line: &str) {
        if line.is_empty() {
            return;
        }
        info!("FX trade voice {who}: {line}");
        if self.voice.left <= 0.0 {
            self.voice = Voice { who: who.into(), line: line.into(), left: voice_seconds(line) };
        } else {
            self.queue.push_back((who.into(), line.into()));
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.feedback.left = (self.feedback.left - dt).max(0.0);
        if self.feedback.left <= 0.0 {
            self.feedback.text.clear();
        }
        if self.voice.left > 0.0 {
            self.voice.left -= dt;
            if self.voice.left <= 0.0 {
                self.voice.line.clear();
            }
        }
        if self.voice.left <= 0.0
            && let Some((who, line)) = self.queue.pop_front()
        {
            self.voice = Voice { who, left: voice_seconds(&line), line };
        }
    }

    /// The techniques learned since the last call (the game puts them in the character).
    pub fn take_learned(&mut self) -> Vec<String> {
        std::mem::take(&mut self.learned)
    }

    pub fn next_news(&mut self) -> String {
        self.news.pop_front().unwrap_or_default()
    }

    /// What the master hints at for the first technique the player does not have yet (empty when there is none).
    pub fn next_hint(&self, s: &dyn Store, trade: &str) -> String {
        self.techniques_of(trade).filter(|t| !self.is_known(s, &t.id)).map(|t| t.hint.clone()).find(|h| !h.is_empty()).unwrap_or_default()
    }

    /// Forgets the whole state of a trade (a test).
    pub fn forget(&mut self, s: &mut dyn Store, trade: &str) {
        for what in ["known", "last"] {
            s.set_text(&key(trade, what), "");
        }
        for what in ["spark", "noticed", "rank"] {
            s.set_int(&key(trade, what), 0);
        }
        if let Some(t) = self.trade(trade) {
            s.set_int(&key(trade, &format!("n.{}", t.master.notice_event)), 0);
        }
        for g in self.gestures.iter().filter(|g| g.trade == trade) {
            s.set_int(&key(trade, &format!("g.{}", g.id)), 0);
            for m in &g.mistakes {
                s.set_int(&key(trade, &format!("m.{}", m.id)), 0);
            }
        }
        for t in self.techniques.iter().filter(|t| t.trade == trade) {
            if let Some(name) = t.unlock.strip_prefix("event:") {
                s.set_int(&key(trade, &format!("n.{name}")), 0);
            }
        }
        self.learned.clear();
    }
}

// ---- the Gobo module

fn book<R>(ctx: &mut HostCtx, f: impl FnOnce(&mut TradeBook, &mut GoboSave) -> R) -> R {
    let world = ctx.world();
    world.resource_scope(|world: &mut World, mut book: Mut<TradeBook>| {
        let mut save = world.resource_mut::<GoboSave>();
        f(&mut book, &mut save)
    })
}

fn read<R>(ctx: &mut HostCtx, f: impl FnOnce(&TradeBook) -> R) -> R {
    f(ctx.world().resource::<TradeBook>())
}

fn at<R: Default>(ctx: &mut HostCtx, i: i64, f: impl FnOnce(&TradeBook, usize) -> R) -> R {
    usize::try_from(i).map(|i| f(ctx.world().resource::<TradeBook>(), i)).unwrap_or_default()
}

pub struct TradesApi;

/// The trades of a game: masters, gestures and techniques.
#[gobo::module(name = "trades", ctx = HostCtx)]
impl TradesApi {
    // ---- the book
    /// How many trades the game has.
    pub fn count(ctx: &mut HostCtx) -> i64 {
        read(ctx, |b| b.trades.len() as i64)
    }
    pub fn id(ctx: &mut HostCtx, i: i64) -> String {
        at(ctx, i, |b, i| b.trades.get(i).map(|t| t.id.clone()).unwrap_or_default())
    }
    pub fn name(ctx: &mut HostCtx, trade: String) -> String {
        read(ctx, |b| b.trade(&trade).map(|t| t.name.clone()).unwrap_or_default())
    }
    pub fn master_name(ctx: &mut HostCtx, trade: String) -> String {
        read(ctx, |b| b.trade(&trade).map(|t| t.master.name.clone()).unwrap_or_default())
    }
    /// The key of the master among the people of the game ("smith"), empty when the master is not in the world yet.
    pub fn master_key(ctx: &mut HostCtx, trade: String) -> String {
        read(ctx, |b| b.trade(&trade).map(|t| t.master.key.clone()).unwrap_or_default())
    }
    /// The trade of a master by the key of the person (empty when the person is no master of the book).
    pub fn trade_of_master(ctx: &mut HostCtx, key: String) -> String {
        read(ctx, |b| b.trades.iter().find(|t| t.master.exists && !t.master.key.is_empty() && t.master.key == key).map(|t| t.id.clone()).unwrap_or_default())
    }
    pub fn master_place(ctx: &mut HostCtx, trade: String) -> String {
        read(ctx, |b| b.trade(&trade).map(|t| t.master.place.clone()).unwrap_or_default())
    }
    /// What makes the master notice the player, in words.
    pub fn master_how(ctx: &mut HostCtx, trade: String) -> String {
        read(ctx, |b| b.trade(&trade).map(|t| t.master.how.clone()).unwrap_or_default())
    }
    pub fn master_exists(ctx: &mut HostCtx, trade: String) -> bool {
        read(ctx, |b| b.trade(&trade).is_some_and(|t| t.master.exists))
    }

    // ---- the entrance
    pub fn entered(ctx: &mut HostCtx, trade: String) -> bool {
        book(ctx, |b, s| b.entered(s, &trade))
    }
    pub fn noticed(ctx: &mut HostCtx, trade: String) -> bool {
        book(ctx, |b, s| b.noticed(s, &trade))
    }
    pub fn watching(ctx: &mut HostCtx, trade: String) -> bool {
        book(ctx, |b, s| b.watching(s, &trade))
    }
    pub fn rank(ctx: &mut HostCtx, trade: String) -> i64 {
        book(ctx, |b, s| b.rank(s, &trade))
    }
    /// The game says the rank of the trade (it only goes up): what the rank asks for is learned.
    pub fn set_rank(ctx: &mut HostCtx, trade: String, rank: i64) {
        book(ctx, |b, s| b.set_rank(s, &trade, rank));
    }
    /// Something the trade watches for happened. True when it made the master notice the player.
    pub fn event(ctx: &mut HostCtx, trade: String, name: String) -> bool {
        book(ctx, |b, s| b.event(s, &trade, &name))
    }
    /// How many times it happened.
    pub fn count_of(ctx: &mut HostCtx, trade: String, name: String) -> i64 {
        book(ctx, |b, s| b.count_of(s, &trade, &name))
    }
    /// Takes the player in (`asked`: they went to the master). What the master says; empty when they were in already.
    pub fn enter(ctx: &mut HostCtx, trade: String, asked: bool) -> String {
        book(ctx, |b, s| b.enter(s, &trade, asked))
    }
    /// The player speaks to the master: the offer is answered or the trade is asked for. What the master says, empty when there is nothing new.
    pub fn talk(ctx: &mut HostCtx, trade: String) -> String {
        book(ctx, |b, s| b.talk(s, &trade))
    }

    // ---- gestures
    /// A gesture was measured: `mistake` is empty when it was right, `said` the words (empty: the book's). The feedback line shows it; the master comments a mistake once.
    pub fn measure(ctx: &mut HostCtx, trade: String, gesture: String, mistake: String, said: String) {
        book(ctx, |b, s| b.measure(s, &trade, &gesture, &mistake, &said));
    }
    /// The words of the last measured gesture, while they stay on screen.
    pub fn feedback(ctx: &mut HostCtx) -> String {
        read(ctx, |b| b.feedback.text.clone())
    }
    /// Was the last measured gesture right?
    pub fn feedback_ok(ctx: &mut HostCtx) -> bool {
        read(ctx, |b| b.feedback.ok)
    }
    pub fn feedback_left(ctx: &mut HostCtx) -> f64 {
        read(ctx, |b| f64::from(b.feedback.left))
    }

    // ---- the master's voice
    pub fn say(ctx: &mut HostCtx, who: String, line: String) {
        ctx.world().resource_mut::<TradeBook>().say(&who, &line);
    }
    pub fn voice_who(ctx: &mut HostCtx) -> String {
        read(ctx, |b| b.voice.who.clone())
    }
    pub fn voice_line(ctx: &mut HostCtx) -> String {
        read(ctx, |b| b.voice.line.clone())
    }
    /// Seconds left of the line on screen (0 when none).
    pub fn voice_left(ctx: &mut HostCtx) -> f64 {
        read(ctx, |b| f64::from(b.voice.left.max(0.0)))
    }
    /// A line for the toast: what was learned, said by the master. Empty when none waits.
    pub fn next_news(ctx: &mut HostCtx) -> String {
        ctx.world().resource_mut::<TradeBook>().next_news()
    }

    // ---- techniques
    pub fn technique_count(ctx: &mut HostCtx, trade: String) -> i64 {
        read(ctx, |b| b.techniques_of(&trade).count() as i64)
    }
    pub fn technique_id(ctx: &mut HostCtx, trade: String, i: i64) -> String {
        at(ctx, i, |b, i| b.techniques_of(&trade).nth(i).map(|t| t.id.clone()).unwrap_or_default())
    }
    pub fn technique_name(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| t.name.clone()).unwrap_or_default())
    }
    pub fn technique_text(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| t.text.clone()).unwrap_or_default())
    }
    pub fn technique_icon(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| format!("ui/ico/{}.png", t.icon)).unwrap_or_default())
    }
    /// "active" or "passive".
    pub fn technique_kind(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| t.kind.clone()).unwrap_or_default())
    }
    /// "work" or "fight".
    pub fn technique_side(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| t.side.clone()).unwrap_or_default())
    }
    /// "spark", "craft", "turn" or "mastery".
    pub fn technique_post(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| t.post.clone()).unwrap_or_default())
    }
    /// A number of the technique, from the data.
    pub fn technique_number(ctx: &mut HostCtx, id: String, name: String) -> f64 {
        read(ctx, |b| b.technique(&id).and_then(|t| t.numbers.get(&name).copied()).map_or(0.0, f64::from))
    }
    pub fn technique_live(ctx: &mut HostCtx, id: String) -> bool {
        read(ctx, |b| b.technique(&id).is_some_and(|t| t.live))
    }
    /// Why a technique does nothing yet (empty when it does).
    pub fn technique_why(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.technique(&id).map(|t| t.why.clone()).unwrap_or_default())
    }
    /// "25 breath", "free", "always on".
    pub fn technique_price(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| {
            b.technique(&id)
                .map(|t| match (t.kind.as_str(), t.cost, t.cost_kind.as_str()) {
                    ("passive", _, _) => "always on".to_string(),
                    (_, 0, _) => "free".to_string(),
                    (_, n, "breath") => format!("{n} breath"),
                    (_, n, _) => format!("{} {n}", t.cost_kind),
                })
                .unwrap_or_default()
        })
    }
    pub fn technique_wait(ctx: &mut HostCtx, id: String) -> i64 {
        read(ctx, |b| b.technique(&id).map_or(0, |t| i64::from(t.cooldown)))
    }
    /// Does the player know it? (A passive is known the same way: the game asks it where the passive does its work.)
    pub fn known(ctx: &mut HostCtx, id: String) -> bool {
        book(ctx, |b, s| b.is_known(s, &id))
    }
    /// A number of a technique, but only when the player knows it (0 when not): what a passive changes where it works.
    pub fn passive(ctx: &mut HostCtx, id: String, number: String) -> f64 {
        book(ctx, |b, s| f64::from(b.passive(s, &id, &number)))
    }
    /// How many techniques of the trade the player knows, and the id of each in the order the book lists them.
    pub fn known_count(ctx: &mut HostCtx, trade: String) -> i64 {
        book(ctx, |b, s| b.known(s, &trade).len() as i64)
    }
    pub fn known_id(ctx: &mut HostCtx, trade: String, i: i64) -> String {
        book(ctx, |b, s| usize::try_from(i).ok().and_then(|i| b.known(s, &trade).get(i).cloned()).unwrap_or_default())
    }
    /// What the master says about the next technique to earn.
    pub fn next_hint(ctx: &mut HostCtx, trade: String) -> String {
        book(ctx, |b, s| b.next_hint(s, &trade))
    }
    /// Gives the technique whatever it asks (a direction, a test).
    pub fn grant(ctx: &mut HostCtx, id: String) -> bool {
        book(ctx, |b, s| b.grant(s, &id))
    }
    /// Forgets the state of a trade (a test).
    pub fn forget(ctx: &mut HostCtx, trade: String) {
        book(ctx, |b, s| b.forget(s, &trade));
    }
}

fn apply_reports(mut book: ResMut<TradeBook>, mut save: ResMut<GoboSave>) {
    if !book.reports.is_empty() || !book.happenings.is_empty() {
        book.apply(&mut *save);
    }
}

fn tick(time: Res<Time>, mut book: ResMut<TradeBook>) {
    book.tick(time.delta_secs());
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.trades: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(TradesApi::module());
        app.init_resource::<TradeBook>().add_systems(Update, (apply_reports.run_if(resource_exists::<GoboSave>), tick));
    }
}

/// The text of `scripts/host.goboi`: the interface of `trades` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.trades (made by `cargo test` in crate/): the trades module.\n{}", TradesApi::module().goboi())
}
