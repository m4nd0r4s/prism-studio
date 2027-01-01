//! `prism.dialogue`: a runtime package. Conversations are text files (`.talk`): topics with conditions, lines, choices and facts.
//! The Gobo module `dialogue` runs one conversation at a time and keeps the facts, which are what the game saves. How it is drawn
//! is the game's.
use std::collections::{BTreeMap, VecDeque};

use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

/// What the game remembers, by name. A fact nobody set is 0.
pub type Facts = BTreeMap<String, i64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Same,
    Not,
    Less,
    More,
    AtMost,
    AtLeast,
}

/// `name`, `!name`, `name==3`, `name>=2` ...
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cond {
    fact: String,
    is: Is,
    value: i64,
}

impl Cond {
    fn holds(&self, facts: &Facts) -> bool {
        let have = facts.get(&self.fact).copied().unwrap_or(0);
        match self.is {
            Is::Same => have == self.value,
            Is::Not => have != self.value,
            Is::Less => have < self.value,
            Is::More => have > self.value,
            Is::AtMost => have <= self.value,
            Is::AtLeast => have >= self.value,
        }
    }
}

fn all(conds: &[Cond], facts: &Facts) -> bool {
    conds.iter().all(|c| c.holds(facts))
}

/// How much an action sets or adds: a number, or what another fact holds (`-price` takes it away).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Much {
    Number(i64),
    Fact { name: String, minus: bool },
}

impl Much {
    fn of(&self, facts: &Facts) -> i64 {
        match self {
            Self::Number(n) => *n,
            Self::Fact { name, minus } => facts.get(name).copied().unwrap_or(0) * if *minus { -1 } else { 1 },
        }
    }
}

/// Writes the facts into what is said: `{money}` is the number of that fact. Other braces stay as they are.
fn fill(text: &str, facts: &Facts) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        match after.split_once('}') {
            Some((name, tail)) if is_name(name) => {
                out.push_str(&facts.get(name).copied().unwrap_or(0).to_string());
                rest = tail;
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out + rest
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Do {
    Say { who: String, text: String },
    Choice { text: String, go: Option<String> },
    Set(String, Much),
    Add(String, Much),
    Tell(String),
    Go(String),
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    when: Vec<Cond>,
    act: Do,
}

/// One entry of a topic: the first one whose conditions hold is the one that is said.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    topic: String,
    when: Vec<Cond>,
    /// said only once: the fact that remembers it
    once: Option<String>,
    steps: Vec<Step>,
}

/// A `.talk` file.
#[derive(Asset, TypePath, Clone, Debug, Default)]
pub struct Book {
    entries: Vec<Entry>,
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "_.".contains(c))
}

fn cond(text: &str) -> Result<Cond, String> {
    let text = text.trim();
    for (sign, is) in [("==", Is::Same), ("!=", Is::Not), ("<=", Is::AtMost), (">=", Is::AtLeast), ("<", Is::Less), (">", Is::More)] {
        if let Some((fact, value)) = text.split_once(sign) {
            let fact = fact.trim();
            let value = value.trim().parse().map_err(|_| format!("`{}` is not a whole number", value.trim()))?;
            return if is_name(fact) { Ok(Cond { fact: fact.into(), is, value }) } else { Err(format!("`{fact}` is not the name of a fact")) };
        }
    }
    let (fact, is) = text.strip_prefix('!').map_or((text, Is::Not), |f| (f.trim(), Is::Same));
    if is_name(fact) { Ok(Cond { fact: fact.into(), is, value: 0 }) } else { Err(format!("`{text}` is not a condition")) }
}

fn conds(text: &str) -> Result<Vec<Cond>, String> {
    text.split(',').map(cond).collect()
}

/// Takes `[a, b>=2]` from the start of a line.
fn guard(line: &str) -> Result<(Vec<Cond>, &str), String> {
    let Some(rest) = line.strip_prefix('[') else { return Ok((Vec::new(), line)) };
    let (inside, rest) = rest.split_once(']').ok_or("a `[` that is never closed")?;
    Ok((conds(inside)?, rest.trim()))
}

fn action(text: &str) -> Result<Do, String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let much = |w: &str| {
        if let Ok(n) = w.parse::<i64>() {
            return Ok(Much::Number(n));
        }
        let (name, minus) = w.strip_prefix('-').map_or((w, false), |n| (n, true));
        let good = is_name(name) && !name.starts_with(|c: char| c.is_ascii_digit());
        if good { Ok(Much::Fact { name: name.into(), minus }) } else { Err(format!("`{w}` is neither a whole number nor the name of a fact")) }
    };
    let name = |w: &str| if is_name(w) { Ok(w.to_string()) } else { Err(format!("`{w}` is not a name")) };
    Ok(match words[..] {
        ["set", f, v] => Do::Set(name(f)?, much(v)?),
        ["set", f] => Do::Set(name(f)?, Much::Number(1)),
        ["add", f, v] => Do::Add(name(f)?, much(v)?),
        ["add", f] => Do::Add(name(f)?, Much::Number(1)),
        ["tell", w] => Do::Tell(name(w)?),
        ["go", t] => Do::Go(name(t)?),
        ["end"] => Do::End,
        _ => return Err(format!("`- {text}`: it must be set, add, tell, go or end")),
    })
}

/// Reads the text of a `.talk` file. The error names the line.
pub fn read(text: &str) -> Result<Book, String> {
    let mut book = Book::default();
    let mut goes: Vec<(usize, String)> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let at = |e: String| format!("line {n}: {e}");
        let line = raw.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(head) = line.strip_prefix("==") {
            let (topic, rest) = head.split_once('|').map_or((head.trim(), ""), |(t, r)| (t.trim(), r.trim()));
            if !is_name(topic) {
                return Err(at(format!("`{topic}` is not the name of a topic")));
            }
            let parts: Vec<&str> = rest.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
            let when = parts.iter().filter(|p| **p != "once").map(|p| cond(p)).collect::<Result<_, _>>().map_err(at)?;
            // the name of what remembers it comes from its first words, so that lines can be moved about in the file
            let once = parts.contains(&"once").then(String::new);
            book.entries.push(Entry { topic: topic.into(), when, once, steps: Vec::new() });
            continue;
        }
        let Some(entry) = book.entries.last_mut() else { return Err(at("a line before the first `== topic`".into())) };
        let (mark, rest) = match line.chars().next() {
            Some(c @ ('*' | '-')) => (c, line[1..].trim()),
            _ => (' ', line),
        };
        let (when, rest) = guard(rest).map_err(at)?;
        let act = match mark {
            '*' => {
                let (text, go) = rest.rsplit_once("->").map_or((rest, None), |(t, g)| (t.trim(), Some(g.trim().to_string())));
                if text.is_empty() {
                    return Err(at("a choice without words".into()));
                }
                Do::Choice { text: text.into(), go }
            }
            '-' => action(rest).map_err(at)?,
            _ => {
                let (who, text) = rest.split_once(':').ok_or_else(|| at("a line is `Name: what is said`".into()))?;
                Do::Say { who: who.trim().into(), text: text.trim().into() }
            }
        };
        if let Do::Go(t) | Do::Choice { go: Some(t), .. } = &act {
            goes.push((n, t.clone()));
        }
        if let (Some(once), Do::Say { text, .. }) = (&mut entry.once, &act)
            && once.is_empty()
        {
            *once = format!("said.{:08x}", hash(&format!("{} {text}", entry.topic)));
        }
        entry.steps.push(Step { when, act });
    }
    if let Some(e) = book.entries.iter().find(|e| e.once.as_deref() == Some("")) {
        return Err(format!("topic `{}`: `once` needs a line that is said", e.topic));
    }
    match goes.iter().find(|(_, t)| !book.entries.iter().any(|e| e.topic == *t)) {
        Some((n, t)) => Err(format!("line {n}: there is no topic `{t}`")),
        None => Ok(book),
    }
}

/// FNV-1a: the same in every build, which `std`'s hasher does not promise.
fn hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

/// The conversation that goes on, and everything it left behind.
#[derive(Default, Debug)]
pub struct Talk {
    pub facts: Facts,
    /// the entry and the next step of it
    at: Option<(usize, usize)>,
    who: String,
    text: String,
    choices: Vec<(String, Option<String>)>,
    told: VecDeque<String>,
}

impl Talk {
    fn find(&self, book: &Book, topic: &str) -> Option<usize> {
        let new = |e: &Entry| e.once.as_ref().is_none_or(|f| !self.facts.contains_key(f));
        book.entries.iter().position(|e| e.topic == topic && all(&e.when, &self.facts) && new(e))
    }

    /// Has this topic something to say now?
    pub fn can(&self, book: &Book, topic: &str) -> bool {
        self.find(book, topic).is_some()
    }

    fn enter(&mut self, book: &Book, topic: &str) -> bool {
        self.at = self.find(book, topic).map(|e| (e, 0));
        if let Some((e, _)) = self.at
            && let Some(f) = &book.entries[e].once
        {
            self.facts.insert(f.clone(), 1);
        }
        self.at.is_some()
    }

    /// Begins a topic. False when it has nothing to say.
    pub fn start(&mut self, book: &Book, topic: &str) -> bool {
        self.stop();
        self.enter(book, topic) && self.run(book)
    }

    pub fn stop(&mut self) {
        self.at = None;
        self.who.clear();
        self.text.clear();
        self.choices.clear();
    }

    pub fn active(&self) -> bool {
        !self.text.is_empty() || !self.choices.is_empty()
    }

    /// Goes on to the next line, and stops there (with the choices that follow it). False at the end.
    fn run(&mut self, book: &Book) -> bool {
        self.choices.clear();
        let mut said = false;
        // a file can go round in circles without saying a word: that ends too
        for _ in 0..1000 {
            let Some((e, s)) = self.at else { break };
            let Some(step) = book.entries.get(e).and_then(|e| e.steps.get(s)) else { break };
            let on = all(&step.when, &self.facts);
            let choice = matches!(step.act, Do::Choice { .. });
            // a line and its choices are shown together: anything else waits for the player
            if (said && !choice) || (!self.choices.is_empty() && !choice) {
                return true;
            }
            self.at = Some((e, s + 1));
            if !on {
                continue;
            }
            match &step.act {
                Do::Say { who, text } => {
                    self.who.clone_from(who);
                    self.text = fill(text, &self.facts);
                    said = true;
                }
                Do::Choice { text, go } => self.choices.push((fill(text, &self.facts), go.clone())),
                Do::Set(f, v) => {
                    let v = v.of(&self.facts);
                    self.facts.insert(f.clone(), v);
                }
                Do::Add(f, v) => {
                    let v = v.of(&self.facts);
                    *self.facts.entry(f.clone()).or_default() += v;
                }
                Do::Tell(w) => self.told.push_back(w.clone()),
                Do::Go(t) => {
                    if !self.enter(book, t) {
                        break;
                    }
                }
                Do::End => break,
            }
        }
        if said || !self.choices.is_empty() {
            // the last words stay on the screen until the player goes on
            return true;
        }
        self.stop();
        false
    }

    /// The player read the line. Nothing happens while there is something to choose. False when the conversation is over.
    pub fn next(&mut self, book: &Book) -> bool {
        if self.choices.is_empty() { self.run(book) } else { true }
    }

    /// The player chose (0 is the first). False when the conversation is over.
    pub fn choose(&mut self, book: &Book, i: usize) -> bool {
        let Some((_, go)) = self.choices.get(i).cloned() else { return self.active() };
        if let Some(t) = go
            && !self.enter(book, &t)
        {
            self.stop();
            return false;
        }
        self.run(book)
    }

    /// Every fact in one line, for the save file.
    pub fn saved(&self) -> String {
        self.facts.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";")
    }

    /// Takes what `saved` gave. What cannot be read is left out.
    pub fn restore(&mut self, text: &str) {
        self.stop();
        self.told.clear();
        self.facts = text.split(';').filter_map(|p| p.split_once('=')).filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?))).collect();
    }
}

#[derive(Default, TypePath)]
struct BookLoader;

impl AssetLoader for BookLoader {
    type Asset = Book;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Book, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let text = String::from_utf8(bytes).map_err(std::io::Error::other)?;
        read(&text).map_err(std::io::Error::other)
    }
    fn extensions(&self) -> &[&str] {
        &["talk"]
    }
}

#[derive(Resource, Default)]
struct Dialogue {
    book: Option<Handle<Book>>,
    talk: Talk,
}

fn ask<R: Default>(ctx: &mut HostCtx, f: impl FnOnce(&Book, &mut Talk) -> R) -> R {
    ctx.world().resource_scope(|world, mut d: Mut<Dialogue>| {
        let Dialogue { book, talk } = &mut *d;
        let book = book.as_ref().and_then(|b| world.resource::<Assets<Book>>().get(b));
        book.map(|b| f(b, talk)).unwrap_or_default()
    })
}

fn talk<'a>(ctx: &'a mut HostCtx) -> Mut<'a, Dialogue> {
    ctx.world().resource_mut::<Dialogue>()
}

/// The `dialogue` module: what scripts can call.
pub struct DialogueApi;
#[gobo::module(name = "dialogue", ctx = HostCtx)]
impl DialogueApi {
    /// Loads a `.talk` file, by its path under the asset root. The facts stay.
    pub fn open(ctx: &mut HostCtx, path: String) {
        let book = ctx.world().resource::<AssetServer>().load(path);
        talk(ctx).book = Some(book);
    }
    /// Is the file there? Until then no topic has anything to say.
    pub fn ready(ctx: &mut HostCtx) -> bool {
        ask(ctx, |_, _| true)
    }
    /// Has this topic something to say now?
    pub fn can(ctx: &mut HostCtx, topic: String) -> bool {
        ask(ctx, |b, t| t.can(b, &topic))
    }
    /// Begins the first entry of the topic whose conditions hold. False when there is none.
    pub fn start(ctx: &mut HostCtx, topic: String) -> bool {
        ask(ctx, |b, t| t.start(b, &topic))
    }
    /// Is a line on, or something to choose?
    pub fn active(ctx: &mut HostCtx) -> bool {
        talk(ctx).talk.active()
    }
    /// Who speaks.
    pub fn who(ctx: &mut HostCtx) -> String {
        talk(ctx).talk.who.clone()
    }
    /// What is said.
    pub fn text(ctx: &mut HostCtx) -> String {
        talk(ctx).talk.text.clone()
    }
    /// What the player can answer; empty when there is nothing to choose.
    pub fn choices(ctx: &mut HostCtx) -> Vec<String> {
        talk(ctx).talk.choices.iter().map(|(t, _)| t.clone()).collect()
    }
    /// Goes on to the next line. It waits while there is something to choose. False when it is over.
    pub fn next(ctx: &mut HostCtx) -> bool {
        ask(ctx, |b, t| t.next(b))
    }
    /// Takes an answer: 0 is the first. False when it is over.
    pub fn choose(ctx: &mut HostCtx, i: i64) -> bool {
        ask(ctx, |b, t| t.choose(b, usize::try_from(i).unwrap_or(usize::MAX)))
    }
    /// Ends the conversation where it is (the player walked away).
    pub fn stop(ctx: &mut HostCtx) {
        talk(ctx).talk.stop();
    }
    /// The next word a conversation told the game (`- tell word`), once each; "" when there is none.
    pub fn told(ctx: &mut HostCtx) -> String {
        talk(ctx).talk.told.pop_front().unwrap_or_default()
    }
    /// A fact: 0 when nobody set it.
    pub fn fact(ctx: &mut HostCtx, name: String) -> i64 {
        talk(ctx).talk.facts.get(&name).copied().unwrap_or(0)
    }
    /// Sets a fact, for the conditions of the file and for the save.
    pub fn set_fact(ctx: &mut HostCtx, name: String, value: i64) {
        talk(ctx).talk.facts.insert(name, value);
    }
    /// Every fact in one string, to save.
    pub fn saved(ctx: &mut HostCtx) -> String {
        talk(ctx).talk.saved()
    }
    /// Takes back what `saved` gave; "" forgets everything.
    pub fn restore(ctx: &mut HostCtx, saved: String) {
        talk(ctx).talk.restore(&saved);
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.dialogue: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(DialogueApi::module());
        app.init_asset::<Book>().init_asset_loader::<BookLoader>().init_resource::<Dialogue>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `dialogue` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.dialogue (made by `cargo test` in crate/): the dialogue module.\n{}", DialogueApi::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_are_written_into_the_words_and_added_to_each_other() {
        let book = read("== shop\n: You owe {debt}, {not a fact}.\n- add money cargo\n- add money -debt\n- set cargo 0\nShop: You have {money}.\n* Pay {debt}.\n").unwrap();
        let mut t = Talk::default();
        t.restore("debt=5;money=10;cargo=7");
        assert!(t.start(&book, "shop"));
        assert_eq!(t.text, "You owe 5, {not a fact}.");
        assert!(t.next(&book));
        assert_eq!((t.text.as_str(), t.choices[0].0.as_str()), ("You have 12.", "Pay 5."));
        assert_eq!(t.facts["cargo"], 0);
        assert!(read("== a\n- add money 5x\n: x").is_err());
    }
}
