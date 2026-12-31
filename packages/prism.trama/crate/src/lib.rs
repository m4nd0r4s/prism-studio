//! `prism.trama`: what happened, who knows it, and what they say of it. The people of a place are not told the truth by the world: they keep what they saw, what they heard from whom, and they say it.
//!
//! The package is generic: it knows people, facts and words, not blacksmiths or boars. A game gives it one JSON book (Pavio: `assets/data/trama.json`) and tells it what happened:
//!
//! * **A fact** has a kind, who did it (`actor`), what it was done to (`what`), how many, where, when, who saw it, what caused it and which trade it touches. The world keeps the fact as it was, always.
//! * **A belief** is one person's version of a fact: how many, who did it, a note about it, who they heard it from, how much they trust that, and how they came to know it (*saw*, *heard*, *told* by
//!   the one who brought the news, or *archive*: a keeper holds the truth and does not touch it).
//! * **Spreading** ([`Book::spread`]): people who are in one place, or within earshot, tell each other what they believe. When somebody tells, there is a chance (the book's `error`, 30% in Pavio)
//!   that the version changes, in one of three ways: the **number** (a boar becomes three), the **owner** (who held the gate becomes the guard) or the **note** (a slow oven becomes a dirty one).
//!   A bad deed never changes owner: the Trama may blow a thing up or soften it, it never names the wrong culprit. Every version has a way back to the truth ([`Book::thinks`] keeps it next to the belief).
//! * **Saying** ([`Book::says`]): the Trama picks *what* a person says, hand-written lines by kind and voice (dry, kind, sly) say *how*. No model is asked; nothing is made up.
//! * **Acting**: a belief heard from another trade moves the name of the player in the trade of the one who believes it ([`Book::take_effects`]); the game applies it.
//! * **The chronicler** ([`Book::chronicle`]) finds one story a day among the beliefs and sends a person to bring it to the player.
//! * **Signs** ([`Book::sign`]): the table a place shows of one number (the pressure of the wilds) by level.
//!
//! All state is in a [`Store`] (the game's save; a map in the tests). The crate moves nobody and asks nobody anything: the game says who is where.
use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use serde::Deserialize;

/// Who the world calls the player.
pub const HERO: &str = "hero";

/// The most facts kept (the oldest go first).
const KEEP: usize = 400;

// ---- the data of a game

/// What a belief of this kind does to the name of the player in the trade of the one who believes it.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Effect {
    /// Added to the name in that trade when it is heard from another trade (a bad deed is negative).
    #[serde(default)]
    pub name: i32,
}

/// A kind of fact: how it is told and what may go wrong in the telling.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Kind {
    /// A bad deed: the owner never changes in the telling (the Trama never names the wrong culprit).
    #[serde(default)]
    pub bad: bool,
    /// How much people want to tell it.
    #[serde(default = "one")]
    pub weight: f32,
    /// The number may grow.
    #[serde(default)]
    pub numbers: bool,
    /// Who may be given the credit of a good deed in the telling (not for a bad one).
    #[serde(default)]
    pub owners: Vec<String>,
    /// For a note, the notes it may turn into.
    #[serde(default)]
    pub notes: BTreeMap<String, Vec<String>>,
    /// The keepers hold the truth of this kind.
    #[serde(default)]
    pub archive: bool,
    /// Who is told when nobody saw it: they hear it exact when the news is brought to them (a kill in the wilds is brought to the guard).
    #[serde(default)]
    pub heralds: Vec<String>,
    #[serde(default)]
    pub effect: Effect,
    /// The words, by voice: two or three lines each. `{count}`, `{what}`, `{owner}`, `{note}`, `{place}`, `{day}`; no full stop at the end.
    #[serde(default)]
    pub lines: BTreeMap<String, Vec<String>>,
}

fn one() -> f32 {
    1.0
}

fn trusting() -> f32 {
    0.85
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Person {
    #[serde(default)]
    pub name: String,
    /// The voice they speak in (one of the book's `hearsay` voices).
    #[serde(default)]
    pub voice: String,
    /// The trade a belief of theirs moves the name of the player in (empty: none).
    #[serde(default)]
    pub trade: String,
    /// How much of what they hear they keep (0 to 1).
    #[serde(default = "trusting")]
    pub trust: f32,
    /// Holds the truth of the kinds that say so and tells nobody.
    #[serde(default)]
    pub keeper: bool,
}

/// A story the chronicler looks for: a person who believes enough facts of some kinds.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Pattern {
    pub id: String,
    pub kinds: Vec<String>,
    /// How many beliefs of those kinds a person must hold.
    #[serde(default = "min_one")]
    pub min: usize,
    /// Only beliefs heard from somebody (the person comes with what they were told).
    #[serde(default)]
    pub heard: bool,
    #[serde(default)]
    pub lines: BTreeMap<String, Vec<String>>,
}

fn min_one() -> usize {
    1
}

/// What a place shows at a level of one number (the pressure of the wilds): up to `below`.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Sign {
    pub id: String,
    pub below: f32,
    /// What the game does at this level (the game knows each tag).
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub lines: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
struct File {
    #[serde(default = "error_rate")]
    error: f32,
    #[serde(default = "twelve")]
    reach: f32,
    #[serde(default = "twenty")]
    earshot: f32,
    #[serde(default)]
    seed: u64,
    /// What is added to a line told second hand, by voice (the keys are the voices of the book).
    hearsay: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    numbers: Vec<String>,
    #[serde(default)]
    words: BTreeMap<String, Vec<String>>,
    kinds: BTreeMap<String, Kind>,
    #[serde(default)]
    people: BTreeMap<String, Person>,
    #[serde(default)]
    patterns: Vec<Pattern>,
    #[serde(default)]
    signs: Vec<Sign>,
}

fn error_rate() -> f32 {
    0.3
}
fn twelve() -> f32 {
    12.0
}
fn twenty() -> f32 {
    20.0
}

// ---- the save

/// Where the facts and the beliefs are kept: the game's save, or a map in a test.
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
        if value.is_empty() {
            self.0.remove(key);
        } else {
            self.0.insert(key.to_string(), value.to_string());
        }
    }
}

fn clean(text: &str) -> String {
    text.replace(['|', '\n', '\r'], " ")
}

/// What happened, as the world keeps it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Fact {
    pub id: u32,
    pub kind: String,
    pub actor: String,
    pub what: String,
    pub count: i32,
    pub place: String,
    pub day: i64,
    pub hour: f32,
    /// Who saw it.
    pub witnesses: Vec<String>,
    /// The cause, in words.
    pub cause: String,
    pub note: String,
    /// The trade it touches (the name of the player in it moves).
    pub trade: String,
}

/// What a game says happened.
#[derive(Clone, Debug, Default)]
pub struct NewFact {
    pub kind: String,
    pub actor: String,
    pub what: String,
    pub count: i32,
    pub place: String,
    pub day: i64,
    pub hour: f32,
    pub witnesses: Vec<String>,
    pub cause: String,
    pub note: String,
    pub trade: String,
}

/// One person's version of a fact.
#[derive(Clone, Debug, PartialEq)]
pub struct Belief {
    pub fact: u32,
    pub count: i32,
    pub actor: String,
    pub note: String,
    /// Who they heard it from (empty when they saw it).
    pub from: String,
    pub trust: f32,
    pub day: i64,
    /// `saw`, `heard`, `told` (brought by the news) or `archive`.
    pub how: String,
}

/// A version of a fact: what changes in the telling.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub count: i32,
    pub actor: String,
    pub note: String,
}

impl Belief {
    fn version(&self) -> Version {
        Version { count: self.count, actor: self.actor.clone(), note: self.note.clone() }
    }
    fn differs(&self, f: &Fact) -> bool {
        self.count != f.count || self.actor != f.actor || self.note != f.note
    }
}

fn fact_line(f: &Fact) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{:.2}|{}|{}|{}|{}",
        f.id,
        f.kind,
        f.actor,
        clean(&f.what),
        f.count,
        f.place,
        f.day,
        f.hour,
        f.witnesses.join(","),
        clean(&f.cause),
        clean(&f.note),
        clean(&f.trade)
    )
}

fn read_fact(line: &str) -> Option<Fact> {
    let p: Vec<&str> = line.split('|').collect();
    if p.len() < 12 {
        return None;
    }
    Some(Fact {
        id: p[0].parse().ok()?,
        kind: p[1].into(),
        actor: p[2].into(),
        what: p[3].into(),
        count: p[4].parse().ok()?,
        place: p[5].into(),
        day: p[6].parse().ok()?,
        hour: p[7].parse().ok()?,
        witnesses: p[8].split(',').filter(|w| !w.is_empty()).map(String::from).collect(),
        cause: p[9].into(),
        note: p[10].into(),
        trade: p[11].into(),
    })
}

fn belief_line(b: &Belief) -> String {
    format!("{}|{}|{}|{}|{}|{:.2}|{}|{}", b.fact, b.count, b.actor, clean(&b.note), b.from, b.trust, b.day, b.how)
}

fn read_belief(line: &str) -> Option<Belief> {
    let p: Vec<&str> = line.split('|').collect();
    if p.len() < 8 {
        return None;
    }
    Some(Belief { fact: p[0].parse().ok()?, count: p[1].parse().ok()?, actor: p[2].into(), note: p[3].into(), from: p[4].into(), trust: p[5].parse().ok()?, day: p[6].parse().ok()?, how: p[7].into() })
}

fn k_beliefs(person: &str) -> String {
    format!("trama.b.{person}")
}
fn k_said(person: &str) -> String {
    format!("trama.said.{person}")
}
const K_FACTS: &str = "trama.facts";
const K_N: &str = "trama.n";
const K_UNREPORTED: &str = "trama.unreported";
const K_EFFECTS: &str = "trama.effects";
const K_APPROACH: &str = "trama.approach";
const K_TOLD: &str = "trama.told";

/// A person who is in the world at the hour: where, and the spot.
#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    pub id: String,
    pub place: String,
    pub at: [f32; 2],
}

impl Presence {
    /// `id|place|x|z`, the line a game hands over.
    pub fn parse(line: &str) -> Option<Presence> {
        let p: Vec<&str> = line.split('|').collect();
        (p.len() >= 4).then(|| Presence { id: p[0].into(), place: p[1].into(), at: [p[2].parse().unwrap_or(0.0), p[3].parse().unwrap_or(0.0)] })
    }
}

/// A telling: who told whom what, and whether it changed on the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub from: String,
    pub to: String,
    pub fact: u32,
    pub kind: String,
    /// What changed (`count 1>3`, `owner hero>guard`, `note slow>dirty`), or empty.
    pub changed: String,
}

impl Told {
    pub fn line(&self) -> String {
        format!("{} told {} fact {} ({}){}", self.from, self.to, self.fact, self.kind, if self.changed.is_empty() { String::new() } else { format!(" and it changed: {}", self.changed) })
    }
}

/// What a person says.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub fact: u32,
    pub text: String,
    pub how: String,
    pub differs: bool,
}

/// What a person thinks of a deed of the player: their version, the real one, and whether they differ.
#[derive(Clone, Debug, PartialEq)]
pub struct Thought {
    pub fact: u32,
    pub kind: String,
    pub text: String,
    pub truth: String,
    pub differs: bool,
    pub how: String,
    pub from: String,
    pub trust: f32,
}

/// A story the chronicler found: who brings it, which pattern, which fact, and what they say.
#[derive(Clone, Debug, PartialEq)]
pub struct Approach {
    pub day: i64,
    pub person: String,
    pub pattern: String,
    pub fact: u32,
    pub text: String,
}

#[derive(Resource, Default, Clone, Debug)]
pub struct Book {
    pub error: f32,
    pub reach: f32,
    pub earshot: f32,
    pub seed: u64,
    pub hearsay: BTreeMap<String, Vec<String>>,
    pub numbers: Vec<String>,
    pub words: BTreeMap<String, Vec<String>>,
    pub kinds: BTreeMap<String, Kind>,
    pub people: BTreeMap<String, Person>,
    pub patterns: Vec<Pattern>,
    pub signs: Vec<Sign>,
}

impl Book {
    /// Reads a book (JSON). It is not checked: see [`Book::check`].
    pub fn load(&mut self, json: &str) -> Result<(), String> {
        let f: File = serde_json::from_str(json).map_err(|e| format!("the book of the Trama cannot be read: {e}"))?;
        *self = Book {
            error: f.error,
            reach: f.reach,
            earshot: f.earshot,
            seed: f.seed,
            hearsay: f.hearsay,
            numbers: f.numbers,
            words: f.words,
            kinds: f.kinds,
            people: f.people,
            patterns: f.patterns,
            signs: f.signs,
        };
        Ok(())
    }

    /// Refuses a book that does not hang together: a voice with no hearsay, a kind or a pattern that cannot be said in every voice, a person with a voice that is not there, an owner or a herald
    /// nobody knows, a note that turns into nothing, signs that do not climb.
    pub fn check(&self) -> Result<(), String> {
        if !(0.0..=1.0).contains(&self.error) {
            return Err("the error rate is a number from 0 to 1".into());
        }
        if self.hearsay.is_empty() {
            return Err("the book has no voices (`hearsay`)".into());
        }
        for (v, l) in &self.hearsay {
            if l.is_empty() {
                return Err(format!("the voice '{v}' has nothing to add to a line told second hand"));
            }
        }
        for (id, k) in &self.kinds {
            for v in self.hearsay.keys() {
                match k.lines.get(v) {
                    Some(l) if l.len() >= 2 => {}
                    _ => return Err(format!("the kind '{id}' has fewer than 2 lines in the voice '{v}'")),
                }
            }
            for l in k.lines.values().flatten() {
                if l.trim_end().ends_with('.') {
                    return Err(format!("the kind '{id}': a line must not end with a full stop ('{l}'): the Trama adds it, or the hearsay"));
                }
            }
            for who in k.owners.iter().chain(k.heralds.iter()) {
                if who != HERO && !self.people.contains_key(who) && !self.words.contains_key(who) {
                    return Err(format!("the kind '{id}' names '{who}', who is neither a person nor a word of the book"));
                }
            }
            if k.bad && !k.owners.is_empty() {
                return Err(format!("the kind '{id}' is a bad deed and has owners to blame: the Trama never names the wrong culprit"));
            }
            // what may change in a telling must show in every line, or a version would differ and read the same
            for l in k.lines.values().flatten() {
                for (needed, tag) in [(k.numbers, "{count}"), (!k.notes.is_empty(), "{note}"), (!k.owners.is_empty(), "{owner}")] {
                    if needed && !l.contains(tag) {
                        return Err(format!("the kind '{id}': the line '{l}' has no {tag}, and that is what a telling may change"));
                    }
                }
            }
            for (n, to) in &k.notes {
                if to.is_empty() {
                    return Err(format!("the kind '{id}': the note '{n}' turns into nothing"));
                }
            }
        }
        for (id, p) in &self.people {
            if !p.voice.is_empty() && !self.hearsay.contains_key(&p.voice) {
                return Err(format!("{id} speaks in the voice '{}', which the book does not have", p.voice));
            }
        }
        for p in &self.patterns {
            for k in &p.kinds {
                if !self.kinds.contains_key(k) {
                    return Err(format!("the pattern '{}' looks for the kind '{k}', which is not in the book", p.id));
                }
            }
            for v in self.hearsay.keys() {
                if p.lines.get(v).is_none_or(|l| l.is_empty()) {
                    return Err(format!("the pattern '{}' has no line in the voice '{v}'", p.id));
                }
            }
        }
        for pair in self.signs.windows(2) {
            if pair[1].below <= pair[0].below {
                return Err(format!("the signs do not climb at '{}'", pair[1].id));
            }
        }
        Ok(())
    }

    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.get(id)
    }

    /// The id of a person by what somebody types: the id, the name, or the first word of the name (`pedoa`), whatever the case. Empty when there is none.
    pub fn find(&self, text: &str) -> String {
        let t = text.trim().to_lowercase();
        let first = |n: &str| n.split_whitespace().next().unwrap_or("").to_lowercase();
        self.people
            .iter()
            .find(|(id, _)| id.to_lowercase() == t)
            .or_else(|| self.people.iter().find(|(_, p)| p.name.to_lowercase() == t || first(&p.name) == t))
            .map(|(id, _)| id.clone())
            .unwrap_or_default()
    }

    fn voice_of(&self, id: &str) -> String {
        let v = self.people.get(id).map(|p| p.voice.clone()).unwrap_or_default();
        if self.hearsay.contains_key(&v) { v } else { self.hearsay.keys().next().cloned().unwrap_or_default() }
    }

    // ---- the dice: the same day, hour and people always roll the same

    fn roll(&self, parts: &[&str]) -> f32 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ self.seed;
        for p in parts {
            for b in p.bytes().chain(std::iter::once(0x1f)) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 32;
        ((h >> 11) as f64 / (1u64 << 53) as f64) as f32
    }

    // ---- reading and writing the save

    /// Every fact the world keeps, oldest first.
    pub fn facts(&self, s: &dyn Store) -> Vec<Fact> {
        s.text(K_FACTS).lines().filter_map(read_fact).collect()
    }

    pub fn fact(&self, s: &dyn Store, id: u32) -> Option<Fact> {
        self.facts(s).into_iter().find(|f| f.id == id)
    }

    /// What a person believes, in the order they came to believe it.
    pub fn beliefs(&self, s: &dyn Store, person: &str) -> Vec<Belief> {
        s.text(&k_beliefs(person)).lines().filter_map(read_belief).collect()
    }

    fn write_beliefs(&self, s: &mut dyn Store, person: &str, list: &[Belief]) {
        s.set_text(&k_beliefs(person), &list.iter().map(belief_line).collect::<Vec<_>>().join("\n"));
    }

    fn give(&self, s: &mut dyn Store, person: &str, b: Belief) {
        let mut list = self.beliefs(s, person);
        if list.iter().any(|x| x.fact == b.fact) {
            return;
        }
        list.push(b);
        self.write_beliefs(s, person, &list);
    }

    // ---- what happens

    /// The world records a fact. Whoever saw it believes it exact; the keepers hold it when the kind is kept. When nobody saw it and the kind has heralds, it waits to be brought to them
    /// ([`Book::report`]). Returns the id of the fact.
    pub fn record(&self, s: &mut dyn Store, f: NewFact) -> Result<u32, String> {
        let kind = self.kinds.get(&f.kind).ok_or_else(|| format!("the Trama has no kind of fact called '{}'", f.kind))?;
        let n = s.text(K_N).parse::<u32>().unwrap_or(0) + 1;
        s.set_text(K_N, &n.to_string());
        let mut witnesses = f.witnesses.clone();
        witnesses.retain(|w| w != &f.actor);
        witnesses.sort();
        witnesses.dedup();
        let fact = Fact { id: n, kind: f.kind.clone(), actor: f.actor.clone(), what: f.what.clone(), count: f.count.max(1), place: f.place.clone(), day: f.day, hour: f.hour, witnesses, cause: f.cause.clone(), note: f.note.clone(), trade: f.trade.clone() };
        let mut all = self.facts(s);
        all.push(fact.clone());
        if all.len() > KEEP {
            all.drain(..all.len() - KEEP);
        }
        s.set_text(K_FACTS, &all.iter().map(fact_line).collect::<Vec<_>>().join("\n"));
        for w in &fact.witnesses {
            self.give(s, w, Belief { fact: n, count: fact.count, actor: fact.actor.clone(), note: fact.note.clone(), from: String::new(), trust: 1.0, day: f.day, how: "saw".into() });
        }
        if kind.archive {
            for (id, p) in &self.people {
                if p.keeper {
                    self.give(s, id, Belief { fact: n, count: fact.count, actor: fact.actor.clone(), note: fact.note.clone(), from: String::new(), trust: 1.0, day: f.day, how: "archive".into() });
                }
            }
        }
        if fact.witnesses.is_empty() && !kind.heralds.is_empty() {
            let mut waiting: Vec<String> = s.text(K_UNREPORTED).split(',').filter(|x| !x.is_empty()).map(String::from).collect();
            waiting.push(n.to_string());
            s.set_text(K_UNREPORTED, &waiting.join(","));
        }
        Ok(n)
    }

    /// The news of what nobody saw is brought to the heralds of its kind who are in the world: they hear it exact. Returns who heard which fact.
    pub fn report(&self, s: &mut dyn Store, day: i64, present: &[String]) -> Vec<(u32, String)> {
        let waiting: Vec<u32> = s.text(K_UNREPORTED).split(',').filter_map(|x| x.parse().ok()).collect();
        let mut heard = vec![];
        let mut left = vec![];
        for id in waiting {
            let Some(f) = self.fact(s, id) else { continue };
            let Some(kind) = self.kinds.get(&f.kind) else { continue };
            let mut any = false;
            for h in kind.heralds.iter().filter(|h| present.contains(h)) {
                self.give(s, h, Belief { fact: id, count: f.count, actor: f.actor.clone(), note: f.note.clone(), from: String::new(), trust: 1.0, day, how: "told".into() });
                heard.push((id, h.clone()));
                any = true;
            }
            if !any {
                left.push(id.to_string());
            }
        }
        s.set_text(K_UNREPORTED, &left.join(","));
        heard
    }

    // ---- the telling

    fn score(&self, kind: &Kind, f: &Fact, b: &Belief, day: i64) -> f32 {
        let age = (day - f.day).max(0) as f32;
        kind.weight * b.trust / (1.0 + 0.5 * age)
    }

    /// The version a telling makes of a belief: with the chance of the book, the number, the owner or the note changes. The owner of a bad deed never does.
    fn mutate(&self, kind: &Kind, v: &Version, error: f32, roll: f32, pick: f32) -> Option<(Version, String)> {
        if roll >= error {
            return None;
        }
        let mut options: Vec<(Version, String)> = vec![];
        if kind.numbers {
            let c = v.count;
            let to = [c + 1, c + 2, c * 2];
            let c2 = to[(pick * 3.0) as usize % 3];
            options.push((Version { count: c2, ..v.clone() }, format!("count {c}>{c2}")));
        }
        if !kind.bad {
            let others: Vec<&String> = kind.owners.iter().filter(|o| **o != v.actor).collect();
            if !others.is_empty() {
                let o = others[(pick * others.len() as f32) as usize % others.len()];
                options.push((Version { actor: o.clone(), ..v.clone() }, format!("owner {}>{o}", v.actor)));
            }
        }
        if let Some(alts) = kind.notes.get(&v.note) {
            let n = &alts[(pick * alts.len() as f32) as usize % alts.len()];
            options.push((Version { note: n.clone(), ..v.clone() }, format!("note {}>{n}", v.note)));
        }
        if options.is_empty() {
            return None;
        }
        let i = ((pick * 7.0).fract() * options.len() as f32) as usize % options.len();
        Some(options.swap_remove(i))
    }

    /// One person tells another the thing they most want to tell that the other does not know. None when there is nothing to tell.
    pub fn tell(&self, s: &mut dyn Store, from: &str, to: &str, day: i64, hour: f32) -> Option<Told> {
        self.tell_with(s, from, to, day, hour, self.error)
    }

    /// The same, with an error rate of the caller's (a test makes it 0 or 1).
    pub fn tell_with(&self, s: &mut dyn Store, from: &str, to: &str, day: i64, hour: f32, error: f32) -> Option<Told> {
        if self.people.get(from).is_some_and(|p| p.keeper) {
            return None;
        }
        let known: Vec<u32> = self.beliefs(s, to).iter().map(|b| b.fact).collect();
        let facts = self.facts(s);
        let h = format!("{hour:.1}");
        let d = day.to_string();
        let (belief, fact, kind) = self
            .beliefs(s, from)
            .into_iter()
            .filter(|b| !known.contains(&b.fact))
            .filter_map(|b| {
                let f = facts.iter().find(|f| f.id == b.fact)?;
                let k = self.kinds.get(&f.kind)?;
                Some((b, f.clone(), k))
            })
            .max_by(|a, b| {
                let sa = self.score(a.2, &a.1, &a.0, day) + 0.001 * self.roll(&["pick", &d, &h, from, to, &a.1.id.to_string()]);
                let sb = self.score(b.2, &b.1, &b.0, day) + 0.001 * self.roll(&["pick", &d, &h, from, to, &b.1.id.to_string()]);
                sa.total_cmp(&sb)
            })?;
        let id = fact.id.to_string();
        let r = self.roll(&["err", &d, &h, from, to, &id]);
        let pick = self.roll(&["how", &d, &h, from, to, &id]);
        let (version, changed) = self.mutate(kind, &belief.version(), error, r, pick).unwrap_or((belief.version(), String::new()));
        let keeps = self.people.get(to).map_or(trusting(), |p| p.trust);
        let heard = Belief { fact: fact.id, count: version.count, actor: version.actor.clone(), note: version.note.clone(), from: from.to_string(), trust: (belief.trust * keeps).clamp(0.2, 1.0), day, how: "heard".into() };
        // a belief heard from another trade moves the name of the player there
        if kind.effect.name != 0 && fact.actor == HERO && version.actor == HERO {
            if let Some(trade) = self.people.get(to).map(|p| p.trade.clone()).filter(|t| !t.is_empty() && *t != fact.trade) {
                let mut q = s.text(K_EFFECTS);
                if !q.is_empty() {
                    q.push('\n');
                }
                q.push_str(&format!("name|{trade}|{}|{to}|{}", kind.effect.name, fact.id));
                s.set_text(K_EFFECTS, &q);
            }
        }
        self.give(s, to, heard);
        let n = s.text(K_TOLD).parse::<u32>().unwrap_or(0) + 1;
        s.set_text(K_TOLD, &n.to_string());
        Some(Told { from: from.to_string(), to: to.to_string(), fact: fact.id, kind: fact.kind.clone(), changed })
    }

    /// One hour of talk: everybody who has something to tell tells it to one person who is in their place or within earshot and does not know it yet.
    pub fn spread(&self, s: &mut dyn Store, day: i64, hour: f32, around: &[Presence]) -> Vec<Told> {
        self.spread_with(s, day, hour, around, self.error)
    }

    pub fn spread_with(&self, s: &mut dyn Store, day: i64, hour: f32, around: &[Presence], error: f32) -> Vec<Told> {
        let mut told = vec![];
        let d = day.to_string();
        let h = format!("{hour:.1}");
        for a in around {
            let mut near: Vec<&Presence> = around.iter().filter(|b| b.id != a.id && (b.place == a.place || (b.at[0] - a.at[0]).hypot(b.at[1] - a.at[1]) <= self.earshot)).collect();
            if near.is_empty() {
                continue;
            }
            near.sort_by(|x, y| x.id.cmp(&y.id));
            let start = (self.roll(&["to", &d, &h, &a.id]) * near.len() as f32) as usize % near.len();
            for k in 0..near.len() {
                let b = near[(start + k) % near.len()];
                if let Some(t) = self.tell_with(s, &a.id, &b.id, day, hour, error) {
                    told.push(t);
                    break;
                }
            }
        }
        told
    }

    // ---- saying

    fn name_of(&self, id: &str, plural: bool) -> String {
        match self.words.get(id) {
            Some(w) if plural && w.len() > 1 => w[1].clone(),
            Some(w) if !w.is_empty() => w[0].clone(),
            _ => self.people.get(id).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| id.replace('_', " ")),
        }
    }

    fn number(&self, n: i32) -> String {
        if n >= 1 { self.numbers.get((n - 1) as usize).cloned().unwrap_or_else(|| n.to_string()) } else { n.to_string() }
    }

    fn render(&self, template: &str, f: &Fact, v: &Version) -> String {
        template
            .replace("{count}", &self.number(v.count))
            .replace("{what}", &self.name_of(&f.what, v.count != 1))
            .replace("{owner}", &self.name_of(&v.actor, false))
            .replace("{note}", &v.note.replace('_', " "))
            .replace("{place}", &self.name_of(&f.place, false))
            .replace("{day}", &f.day.to_string())
    }

    /// The text with its suffix and a full stop (a line that ends with `!` or `?` keeps it).
    fn finish(text: &str, suffix: &str) -> String {
        let t = text.trim_end_matches(['.', ' ']);
        if suffix.is_empty() && t.ends_with(['!', '?']) { t.to_string() } else { format!("{t}{suffix}.") }
    }

    /// What a person says of a version of a fact, in their voice (second hand when they did not see it).
    pub fn phrase(&self, person: &str, f: &Fact, v: &Version, how: &str) -> String {
        let Some(kind) = self.kinds.get(&f.kind) else { return String::new() };
        let voice = self.voice_of(person);
        let Some(lines) = kind.lines.get(&voice).filter(|l| !l.is_empty()) else { return String::new() };
        let i = (self.roll(&["line", person, &f.id.to_string()]) * lines.len() as f32) as usize % lines.len();
        let body = self.render(&lines[i], f, v);
        let suffix = if how == "heard" {
            let h = self.hearsay.get(&voice).cloned().unwrap_or_default();
            if h.is_empty() { String::new() } else { h[(self.roll(&["hear", person, &f.id.to_string()]) * h.len() as f32) as usize % h.len()].clone() }
        } else {
            String::new()
        };
        Self::finish(&body, &suffix)
    }

    /// What a person thinks of each deed of the player they know of: their version, the true one, and whether they differ.
    pub fn thinks(&self, s: &dyn Store, person: &str) -> Vec<Thought> {
        let facts = self.facts(s);
        self.beliefs(s, person)
            .into_iter()
            .filter_map(|b| {
                let f = facts.iter().find(|f| f.id == b.fact && f.actor == HERO)?;
                let truth = Version { count: f.count, actor: f.actor.clone(), note: f.note.clone() };
                Some(Thought {
                    fact: f.id,
                    kind: f.kind.clone(),
                    text: self.phrase(person, f, &b.version(), &b.how),
                    truth: self.phrase(person, f, &truth, "saw"),
                    differs: b.differs(f),
                    how: b.how.clone(),
                    from: b.from.clone(),
                    trust: b.trust,
                })
            })
            .collect()
    }

    /// What a person thinks of the player, as a number: a good deed they believe counts one for, a bad one one against (a deed credited to somebody else counts for nothing).
    pub fn opinion(&self, s: &dyn Store, person: &str) -> i32 {
        let facts = self.facts(s);
        self.beliefs(s, person)
            .iter()
            .filter(|b| b.actor == HERO)
            .filter_map(|b| facts.iter().find(|f| f.id == b.fact && f.actor == HERO).and_then(|f| self.kinds.get(&f.kind)).map(|k| k.effect.name.signum()))
            .sum()
    }

    /// What a person says to the player of a deed of theirs: the one they most want to bring up that they did not say last time. None when they know nothing of them.
    pub fn says(&self, s: &mut dyn Store, person: &str, day: i64) -> Option<Said> {
        let facts = self.facts(s);
        let last = s.text(&k_said(person)).parse::<u32>().unwrap_or(0);
        let mut own: Vec<(Belief, Fact)> = self.beliefs(s, person).into_iter().filter_map(|b| facts.iter().find(|f| f.id == b.fact && f.actor == HERO).map(|f| (b.clone(), f.clone()))).collect();
        if own.is_empty() {
            return None;
        }
        own.sort_by(|a, b| {
            let (ka, kb) = (self.kinds.get(&a.1.kind), self.kinds.get(&b.1.kind));
            let sa = ka.map_or(0.0, |k| self.score(k, &a.1, &a.0, day)) - if a.1.id == last { 10.0 } else { 0.0 };
            let sb = kb.map_or(0.0, |k| self.score(k, &b.1, &b.0, day)) - if b.1.id == last { 10.0 } else { 0.0 };
            sb.total_cmp(&sa)
        });
        let (b, f) = own.remove(0);
        s.set_text(&k_said(person), &f.id.to_string());
        Some(Said { fact: f.id, text: self.phrase(person, &f, &b.version(), &b.how), how: b.how.clone(), differs: b.differs(&f) })
    }

    /// What the person ought to know: the true version of the fact they have wrong (the first they know when none), in their voice. Empty when they know of nothing.
    pub fn truth(&self, s: &dyn Store, person: &str) -> String {
        let t = self.thinks(s, person);
        t.iter().find(|t| t.differs).or_else(|| t.first()).map(|t| t.truth.clone()).unwrap_or_default()
    }

    /// The facts as the world keeps them, one line a fact (what the Archive can show).
    pub fn archive_lines(&self, s: &dyn Store) -> Vec<String> {
        self.facts(s)
            .iter()
            .map(|f| {
                let v = Version { count: f.count, actor: f.actor.clone(), note: f.note.clone() };
                let who = if f.witnesses.is_empty() { "nobody saw".to_string() } else { format!("seen by {}", f.witnesses.join(", ")) };
                format!("#{} day {}: {} ({}; because {})", f.id, f.day, self.phrase("", f, &v, "saw"), who, if f.cause.is_empty() { "-" } else { &f.cause })
            })
            .collect()
    }

    // ---- acting

    /// What the beliefs ask the game to do (`name|trade|by|person|fact`), once each.
    pub fn take_effects(&self, s: &mut dyn Store) -> Vec<String> {
        let q = s.text(K_EFFECTS);
        s.set_text(K_EFFECTS, "");
        q.lines().filter(|l| !l.is_empty()).map(String::from).collect()
    }

    // ---- the chronicler

    /// Looks for a story among the beliefs, at most one a day: a person who believes enough of the facts a pattern asks for comes to the player with what they know. None when there is none, or
    /// when today's is already chosen.
    pub fn chronicle(&self, s: &mut dyn Store, day: i64) -> Option<Approach> {
        if self.approach(s).is_some_and(|a| a.day == day) {
            return None;
        }
        let facts = self.facts(s);
        for p in &self.patterns {
            for (id, person) in &self.people {
                if person.keeper {
                    continue;
                }
                let held: Vec<(Belief, &Fact)> = self
                    .beliefs(s, id)
                    .into_iter()
                    .filter(|b| !p.heard || b.how == "heard")
                    .filter_map(|b| facts.iter().find(|f| f.id == b.fact && f.actor == HERO && p.kinds.contains(&f.kind)).map(|f| (b, f)))
                    .collect();
                if held.len() < p.min {
                    continue;
                }
                let (b, f) = &held[0];
                let voice = self.voice_of(id);
                let Some(lines) = p.lines.get(&voice) else { continue };
                let i = (self.roll(&["story", id, &p.id, &day.to_string()]) * lines.len() as f32) as usize % lines.len();
                let text = Self::finish(&self.render(&lines[i], f, &b.version()), "");
                let a = Approach { day, person: id.clone(), pattern: p.id.clone(), fact: f.id, text };
                s.set_text(K_APPROACH, &format!("{}|{}|{}|{}|{}", a.day, a.person, a.pattern, a.fact, clean(&a.text)));
                return Some(a);
            }
        }
        None
    }

    /// The story chosen last (until a new one replaces it); its text is empty once told.
    pub fn approach(&self, s: &dyn Store) -> Option<Approach> {
        let t = s.text(K_APPROACH);
        let p: Vec<&str> = t.splitn(5, '|').collect();
        (p.len() == 5).then(|| Approach { day: p[0].parse().unwrap_or(0), person: p[1].into(), pattern: p[2].into(), fact: p[3].parse().unwrap_or(0), text: p[4].into() })
    }

    /// The person told the player: the story is not told again.
    pub fn delivered(&self, s: &mut dyn Store) {
        if let Some(a) = self.approach(s) {
            s.set_text(K_APPROACH, &format!("{}|{}|{}|{}|", a.day, a.person, a.pattern, a.fact));
        }
    }

    // ---- signs

    /// What a place shows at a level of the number (the first sign whose `below` the level is under).
    pub fn sign(&self, level: f32) -> Option<&Sign> {
        self.signs.iter().find(|s| level < s.below).or(self.signs.last())
    }

    // ---- the whole

    /// How many tellings have been made.
    pub fn told_count(&self, s: &dyn Store) -> u32 {
        s.text(K_TOLD).parse().unwrap_or(0)
    }

    /// Forgets everything the Trama keeps (a test).
    pub fn forget(&self, s: &mut dyn Store) {
        for id in self.people.keys() {
            s.set_text(&k_beliefs(id), "");
            s.set_text(&k_said(id), "");
        }
        for k in [K_FACTS, K_N, K_UNREPORTED, K_EFFECTS, K_APPROACH, K_TOLD] {
            s.set_text(k, "");
        }
    }
}

// ---- the Gobo module

fn book<R>(ctx: &mut HostCtx, f: impl FnOnce(&Book, &mut GoboSave) -> R) -> R {
    let world = ctx.world();
    world.resource_scope(|world: &mut World, b: Mut<Book>| {
        let mut save = world.resource_mut::<GoboSave>();
        f(&b, &mut save)
    })
}

fn read<R>(ctx: &mut HostCtx, f: impl FnOnce(&Book) -> R) -> R {
    f(ctx.world().resource::<Book>())
}

/// The error rate a test sets (the book's own when none).
#[derive(Resource, Default)]
struct Dice {
    error: Option<f32>,
}

fn dice(ctx: &mut HostCtx) -> Option<f32> {
    ctx.world().get_resource::<Dice>().and_then(|d| d.error)
}

fn presences(lines: &[String]) -> Vec<Presence> {
    lines.iter().filter_map(|l| Presence::parse(l)).collect()
}

pub struct TramaApi;

/// The Trama: facts with a cause, what each person believes of them, how it spreads and changes, what they say of it, what it does to a name.
#[gobo::module(name = "trama", ctx = HostCtx)]
impl TramaApi {
    // ---- the book
    /// The people of the book.
    pub fn people(ctx: &mut HostCtx) -> Vec<String> {
        read(ctx, |b| b.people.keys().cloned().collect())
    }
    /// How far a witness sees, and how far talk carries, in metres.
    pub fn reach(ctx: &mut HostCtx) -> f64 {
        read(ctx, |b| f64::from(b.reach))
    }
    pub fn earshot(ctx: &mut HostCtx) -> f64 {
        read(ctx, |b| f64::from(b.earshot))
    }
    /// The chance a telling changes the version (the book's, or a test's).
    pub fn error_rate(ctx: &mut HostCtx) -> f64 {
        let t = dice(ctx);
        read(ctx, |b| f64::from(t.unwrap_or(b.error)))
    }
    /// A test makes the telling always wrong (1) or never (0); a number below 0 gives the book's own back.
    pub fn set_error(ctx: &mut HostCtx, rate: f64) {
        ctx.world().init_resource::<Dice>();
        ctx.world().resource_mut::<Dice>().error = (rate >= 0.0).then_some(rate as f32);
    }
    /// The id of the person a word names (the id, the name or its first word), or empty.
    pub fn find(ctx: &mut HostCtx, text: String) -> String {
        read(ctx, |b| b.find(&text))
    }
    pub fn name(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.person(&id).map(|p| p.name.clone()).unwrap_or_default())
    }
    /// The trade whose name a belief of theirs moves (empty: none).
    pub fn trade_of(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.person(&id).map(|p| p.trade.clone()).unwrap_or_default())
    }
    pub fn voice_of(ctx: &mut HostCtx, id: String) -> String {
        read(ctx, |b| b.voice_of(&id))
    }
    /// What the book calls a thing of the game (a species: `moss_boar` is "boar", "boars" in the plural): the word of `words`, or the id with spaces.
    pub fn word(ctx: &mut HostCtx, id: String, plural: bool) -> String {
        read(ctx, |b| b.name_of(&id, plural))
    }

    // ---- what happens
    /// A fact. `spec` is `kind|actor|what|place|cause|note|trade`: the kind, who did it (`hero` or a person), what it was done to, where (a place of the game), the cause in words, a note about it and the
    /// trade it touches (a field may be empty). Then how many, the day and hour, and who saw it. Returns its id (0 when the kind is not in the book).
    pub fn record(ctx: &mut HostCtx, spec: String, count: i64, day: i64, hour: f64, witnesses: Vec<String>) -> i64 {
        let p: Vec<&str> = spec.split('|').collect();
        let part = |i: usize| p.get(i).copied().unwrap_or("").to_string();
        let f = NewFact { kind: part(0), actor: part(1), what: part(2), count: count as i32, place: part(3), day, hour: hour as f32, witnesses, cause: part(4), note: part(5), trade: part(6) };
        book(ctx, |b, s| match b.record(s, f) {
            Ok(id) => i64::from(id),
            Err(e) => {
                error!("trama: {e}");
                0
            }
        })
    }
    /// The news of what nobody saw reaches the heralds who are in the world (`present`): a line a telling, `fact:person`.
    pub fn report(ctx: &mut HostCtx, day: i64, present: Vec<String>) -> Vec<String> {
        book(ctx, |b, s| b.report(s, day, &present).into_iter().map(|(f, p)| format!("{f}:{p}")).collect())
    }
    /// One hour of talk. `around` has a line a person in the world, outdoors: `id|place|x|z`. Returns a line a telling.
    pub fn spread(ctx: &mut HostCtx, day: i64, hour: f64, around: Vec<String>) -> Vec<String> {
        let t = dice(ctx);
        book(ctx, |b, s| b.spread_with(s, day, hour as f32, &presences(&around), t.unwrap_or(b.error)).iter().map(Told::line).collect())
    }
    /// One person tells another (a test).
    pub fn tell(ctx: &mut HostCtx, from: String, to: String, day: i64, hour: f64) -> String {
        let t = dice(ctx);
        book(ctx, |b, s| b.tell_with(s, &from, &to, day, hour as f32, t.unwrap_or(b.error)).map_or_else(|| "nothing to tell".to_string(), |t| t.line()))
    }

    // ---- what is believed and said
    pub fn fact_count(ctx: &mut HostCtx) -> i64 {
        book(ctx, |b, s| b.facts(s).len() as i64)
    }
    /// How many tellings were made since the beginning.
    pub fn told_count(ctx: &mut HostCtx) -> i64 {
        book(ctx, |b, s| i64::from(b.told_count(s)))
    }
    /// How many facts a person believes.
    pub fn belief_count(ctx: &mut HostCtx, person: String) -> i64 {
        book(ctx, |b, s| b.beliefs(s, &person).len() as i64)
    }
    /// A person's beliefs, a line each: `#fact kind: count, owner, note (how, trust)`, with DIFFERS when the version is not the true one.
    pub fn belief_lines(ctx: &mut HostCtx, person: String) -> Vec<String> {
        book(ctx, |b, s| {
            let facts = b.facts(s);
            b.beliefs(s, &person)
                .iter()
                .filter_map(|x| {
                    let f = facts.iter().find(|f| f.id == x.fact)?;
                    let from = if x.from.is_empty() { String::new() } else { format!(" from {}", x.from) };
                    Some(format!("#{} {}: count {} by {} note '{}' ({}{from}, trust {:.2}){}", f.id, f.kind, x.count, x.actor, x.note, x.how, x.trust, if x.differs(f) { " DIFFERS" } else { "" }))
                })
                .collect()
        })
    }
    /// What they think of what the player did, a line each (`thinks`), the true version of each (`truth_lines`) and whether it differs (`differs_lines`: `1` or `0`).
    pub fn thinks(ctx: &mut HostCtx, person: String) -> Vec<String> {
        book(ctx, |b, s| b.thinks(s, &person).into_iter().map(|t| t.text).collect())
    }
    pub fn truth_lines(ctx: &mut HostCtx, person: String) -> Vec<String> {
        book(ctx, |b, s| b.thinks(s, &person).into_iter().map(|t| t.truth).collect())
    }
    pub fn differs_lines(ctx: &mut HostCtx, person: String) -> Vec<String> {
        book(ctx, |b, s| b.thinks(s, &person).into_iter().map(|t| if t.differs { "1".to_string() } else { "0".to_string() }).collect())
    }
    /// What a person thinks of the player as a number: good deeds they believe against bad ones.
    pub fn opinion(ctx: &mut HostCtx, person: String) -> i64 {
        book(ctx, |b, s| i64::from(b.opinion(s, &person)))
    }
    /// What the person says to the player of what they know (empty when nothing); they do not say the same twice in a row.
    pub fn says(ctx: &mut HostCtx, person: String, day: i64) -> String {
        book(ctx, |b, s| b.says(s, &person, day).map(|x| x.text).unwrap_or_default())
    }
    /// Does the person believe something that is not the truth?
    pub fn is_wrong(ctx: &mut HostCtx, person: String) -> bool {
        book(ctx, |b, s| b.thinks(s, &person).iter().any(|t| t.differs))
    }
    /// The true version of what a person believes (the one they have wrong when there is one), in their voice.
    pub fn truth(ctx: &mut HostCtx, person: String) -> String {
        book(ctx, |b, s| b.truth(s, &person))
    }
    /// The facts as the world keeps them, a line each.
    pub fn archive_lines(ctx: &mut HostCtx) -> Vec<String> {
        book(ctx, |b, s| b.archive_lines(s))
    }

    // ---- acting
    /// What the beliefs ask the game to do, once each: `name|trade|by|person|fact`.
    pub fn take_effects(ctx: &mut HostCtx) -> Vec<String> {
        book(ctx, |b, s| b.take_effects(s))
    }

    // ---- the chronicler
    /// Looks for the story of the day (at most one a day): the line `person|pattern|text`, or empty.
    pub fn chronicle(ctx: &mut HostCtx, day: i64) -> String {
        book(ctx, |b, s| b.chronicle(s, day).map(|a| format!("{}|{}|{}", a.person, a.pattern, a.text)).unwrap_or_default())
    }
    /// The story chosen and not yet told: who brings it, which pattern, and what they say (empty when none).
    pub fn approach_person(ctx: &mut HostCtx) -> String {
        book(ctx, |b, s| b.approach(s).filter(|a| !a.text.is_empty()).map(|a| a.person).unwrap_or_default())
    }
    pub fn approach_text(ctx: &mut HostCtx) -> String {
        book(ctx, |b, s| b.approach(s).map(|a| a.text).unwrap_or_default())
    }
    pub fn approach_pattern(ctx: &mut HostCtx) -> String {
        book(ctx, |b, s| b.approach(s).filter(|a| !a.text.is_empty()).map(|a| a.pattern).unwrap_or_default())
    }
    /// The person has told the story.
    pub fn approach_done(ctx: &mut HostCtx) {
        book(ctx, |b, s| b.delivered(s));
    }

    // ---- signs
    /// The sign a place shows at the level of a number: its id, what the game does (`tags`), and its lines.
    pub fn sign(ctx: &mut HostCtx, level: f64) -> String {
        read(ctx, |b| b.sign(level as f32).map(|s| s.id.clone()).unwrap_or_default())
    }
    pub fn sign_tags(ctx: &mut HostCtx, level: f64) -> Vec<String> {
        read(ctx, |b| b.sign(level as f32).map(|s| s.tags.clone()).unwrap_or_default())
    }
    pub fn sign_lines(ctx: &mut HostCtx, level: f64) -> Vec<String> {
        read(ctx, |b| b.sign(level as f32).map(|s| s.lines.clone()).unwrap_or_default())
    }

    /// Forgets all the Trama keeps (a test).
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
            error!("prism.trama: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(TramaApi::module());
        app.init_resource::<Book>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `trama` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.trama (made by `cargo test` in crate/): the trama module.\n{}", TramaApi::module().goboi())
}
