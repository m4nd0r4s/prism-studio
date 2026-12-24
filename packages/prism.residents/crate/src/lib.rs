//! `prism.residents`: the people who live in a place and what their day is.
//!
//! The package is generic: it knows people, named places and hours, not blacksmiths or a city. A game gives it one JSON book (Pavio: `assets/data/residents.json`) and reads from it
//! who should be where, when:
//!
//! * **Places** have an id, a spot (x, z), a heading and whether they are *indoors* (a house: whoever is there is out of sight and not met).
//! * **A resident** has an id, a name, a job, an age, the words they say (`lines`), a **post** (where they work, the place a game anchors things to), and a **day**: legs `from` an hour (0 to 24) at a
//!   place doing something, in order (wake, work, eat, sleep). The first leg starts at 0 and the day goes round. A leg at the place `gone` means not in the world; a leg that `leaves` ends with
//!   the resident gone once they have walked there (the peddler going out by the gate).
//! * **States**, kept in the game's save as `resident.<id>.state`: *normal* (the plan), *hurt* (the whole day at the resting place: the bed), *away* (not in the world: a family that vanished)
//!   and *passing* (a resident with `days`, such as every sixth day: in the world only those days, arriving at `enters` and leaving as the plan says; `call` makes today one of them).
//! * **Who is where** ([`Book::here`]), **who is near whom** ([`Book::near`]) and **who is together in one place at one hour** ([`Book::meetings`], [`Book::together`]): the plan's places, so a
//!   game's other systems (a rumour passing between two people at the tavern) can ask without waiting for bodies to walk.
//!
//! All state is in a [`Store`] (the game's save; a map in the tests). The crate moves nobody: the game's people walk to what [`Book::here`] says.
use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue};
use gobo::core::schema::Value;
use serde::Deserialize;

/// The place that means not in the world.
pub const GONE: &str = "gone";

// ---- the data of a game

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Place {
    pub id: String,
    /// What the place is called ("the forge").
    #[serde(default)]
    pub name: String,
    pub at: [f32; 2],
    #[serde(default)]
    pub heading: f32,
    /// A house: whoever is here is out of sight (and is not in a meeting).
    #[serde(default)]
    pub indoors: bool,
}

/// One leg of a day: from this hour, at this place, doing this.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Leg {
    pub from: f32,
    pub at: String,
    /// What they are doing, in words ("beating iron").
    #[serde(default)]
    pub doing: String,
    #[serde(default)]
    pub seated: bool,
    /// The resident leaves the world once they have walked to the place.
    #[serde(default)]
    pub leaves: bool,
}

/// The days a passing resident is in: `day % every == is`.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Days {
    pub every: i64,
    pub is: i64,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Resident {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub age: i32,
    /// Where they work: the place a game anchors its things to (the door board of a master, the yard). A place that is not indoors.
    pub post: String,
    /// Where a hurt resident rests (a place; the home when empty).
    #[serde(default)]
    pub rest: String,
    /// Where a passing resident comes into the world (a place).
    #[serde(default)]
    pub enters: String,
    #[serde(default)]
    pub days: Option<Days>,
    pub day: Vec<Leg>,
    #[serde(default)]
    pub lines: Vec<String>,
}

#[derive(Deserialize)]
struct File {
    places: Vec<Place>,
    residents: Vec<Resident>,
}

// ---- the save

/// Where the states are kept: the game's save, or a map in a test.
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

fn k_state(id: &str) -> String {
    format!("resident.{id}.state")
}
fn k_call(id: &str) -> String {
    format!("resident.{id}.call")
}

/// What a resident is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The plan of the day.
    Normal,
    /// The whole day at the resting place.
    Hurt,
    /// Not in the world.
    Away,
    /// A resident with `days`, in the world today.
    Passing,
}

impl Mode {
    pub fn word(self) -> &'static str {
        match self {
            Mode::Normal => "normal",
            Mode::Hurt => "hurt",
            Mode::Away => "away",
            Mode::Passing => "passing",
        }
    }
}

/// Where a resident is, and what they are doing, at one day and hour.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub mode: Mode,
    /// Which leg of the day (the number of legs for a hurt resident): it changes when the game must decide again.
    pub leg: usize,
    pub place: String,
    pub at: [f32; 2],
    pub heading: f32,
    pub doing: String,
    pub indoors: bool,
    pub seated: bool,
    pub leaves: bool,
}

/// Who is together in one place at one hour.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    pub place: String,
    pub ids: Vec<String>,
}

#[derive(Resource, Default, Clone, Debug)]
pub struct Book {
    pub places: Vec<Place>,
    pub residents: Vec<Resident>,
}

impl Book {
    /// Reads a book (JSON). It is not checked: see [`Book::check`].
    pub fn load(&mut self, json: &str) -> Result<(), String> {
        let f: File = serde_json::from_str(json).map_err(|e| format!("the book of residents cannot be read: {e}"))?;
        self.places = f.places;
        self.residents = f.residents;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Resident> {
        self.residents.iter().find(|r| r.id == id)
    }

    pub fn place(&self, id: &str) -> Option<&Place> {
        self.places.iter().find(|p| p.id == id)
    }

    /// The id of a resident by what somebody types: the id, the name, or the first word of the name (`pedoa`), whatever the case. Empty when there is none.
    pub fn find(&self, text: &str) -> String {
        let t = text.trim().to_lowercase();
        let first = |n: &str| n.split_whitespace().next().unwrap_or("").to_lowercase();
        self.residents
            .iter()
            .find(|r| r.id.to_lowercase() == t)
            .or_else(|| self.residents.iter().find(|r| r.name.to_lowercase() == t || first(&r.name) == t))
            .map(|r| r.id.clone())
            .unwrap_or_default()
    }

    /// Refuses a book that does not hang together: a repeated id, a place that is not in the book, a day that does not start at 0 or does not go forward, a post indoors, a passing
    /// resident with nowhere to come in, a leg that leaves from a house.
    pub fn check(&self) -> Result<(), String> {
        let mut seen = std::collections::BTreeSet::new();
        for p in &self.places {
            if p.id == GONE || !seen.insert(p.id.clone()) {
                return Err(format!("the place '{}' is repeated (or is called '{GONE}')", p.id));
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for r in &self.residents {
            if !ids.insert(r.id.clone()) {
                return Err(format!("the resident '{}' is repeated", r.id));
            }
            let known = |name: &str, what: &str| self.place(name).map(|_| ()).ok_or_else(|| format!("{} {what} '{name}', which is not a place of the book", r.id));
            let post = self.place(&r.post).ok_or_else(|| format!("{} has the post '{}', which is not a place of the book", r.id, r.post))?;
            if post.indoors {
                return Err(format!("{} has their post in a house ('{}'): a game anchors things to the post", r.id, r.post));
            }
            if !r.rest.is_empty() {
                known(&r.rest, "rests in")?;
            }
            if let Some(d) = &r.days {
                if d.every < 1 || d.is < 0 || d.is >= d.every {
                    return Err(format!("{} has days that never come ({} of {})", r.id, d.is, d.every));
                }
                if r.enters.is_empty() {
                    return Err(format!("{} comes and goes but has nowhere to come in ('enters')", r.id));
                }
            }
            if !r.enters.is_empty() {
                known(&r.enters, "comes in at")?;
            }
            let Some(first) = r.day.first() else { return Err(format!("{} has no day", r.id)) };
            if first.from != 0.0 {
                return Err(format!("the day of {} must start at hour 0 (it starts at {})", r.id, first.from));
            }
            for pair in r.day.windows(2) {
                if pair[1].from <= pair[0].from {
                    return Err(format!("the day of {} does not go forward at hour {}", r.id, pair[1].from));
                }
            }
            for leg in &r.day {
                if !(0.0..24.0).contains(&leg.from) {
                    return Err(format!("{} has a leg at hour {}: the day is 0 to 24", r.id, leg.from));
                }
                if leg.at != GONE {
                    known(&leg.at, "goes to")?;
                }
                if leg.leaves && self.place(&leg.at).is_none_or(|p| p.indoors) {
                    return Err(format!("{} leaves from '{}': it must be a place outdoors", r.id, leg.at));
                }
            }
        }
        Ok(())
    }

    // ---- the states

    /// The state a game set: normal, hurt or away.
    pub fn state(&self, s: &dyn Store, id: &str) -> Mode {
        match s.text(&k_state(id)).as_str() {
            "hurt" => Mode::Hurt,
            "away" => Mode::Away,
            _ => Mode::Normal,
        }
    }

    /// Sets the state (`normal`, `hurt` or `away`); anything else is normal.
    pub fn set_state(&self, s: &mut dyn Store, id: &str, state: &str) {
        let word = if matches!(state, "hurt" | "away") { state } else { "" };
        s.set_text(&k_state(id), word);
    }

    /// Calls a passing resident for a day: they are in the world that day even when it is not one of theirs.
    pub fn call(&self, s: &mut dyn Store, id: &str, day: i64) {
        s.set_text(&k_call(id), &day.to_string());
    }

    /// Sends a called resident away again.
    pub fn dismiss(&self, s: &mut dyn Store, id: &str) {
        s.set_text(&k_call(id), "");
    }

    fn is_called(&self, s: &dyn Store, id: &str, day: i64) -> bool {
        s.text(&k_call(id)) == day.to_string()
    }

    // ---- who is where

    fn status_at(&self, mode: Mode, leg: usize, place: &str, doing: &str, seated: bool, leaves: bool) -> Option<Status> {
        let p = self.place(place)?;
        Some(Status { mode, leg, place: p.id.clone(), at: p.at, heading: p.heading, doing: doing.to_string(), indoors: p.indoors, seated, leaves })
    }

    /// Where a resident is at a day and an hour (0 to 24), or none when they are not in the world.
    pub fn here(&self, s: &dyn Store, id: &str, day: i64, hour: f32) -> Option<Status> {
        let r = self.get(id)?;
        match self.state(s, id) {
            Mode::Away => None,
            Mode::Hurt => {
                let home = self.rest_of(r)?;
                self.status_at(Mode::Hurt, r.day.len(), &home, "resting, hurt", false, false)
            }
            _ => {
                let mut mode = Mode::Normal;
                if let Some(d) = &r.days {
                    if day.rem_euclid(d.every) != d.is && !self.is_called(s, id, day) {
                        return None;
                    }
                    mode = Mode::Passing;
                }
                let hour = hour.rem_euclid(24.0);
                let at = r.day.iter().rposition(|l| l.from <= hour)?;
                let leg = &r.day[at];
                if leg.at == GONE {
                    return None;
                }
                self.status_at(mode, at, &leg.at, &leg.doing, leg.seated, leg.leaves)
            }
        }
    }

    /// The place a hurt resident rests at: `rest`, or the place of the first leg indoors, or the post.
    pub fn rest_of(&self, r: &Resident) -> Option<String> {
        if !r.rest.is_empty() {
            return Some(r.rest.clone());
        }
        r.day.iter().find(|l| self.place(&l.at).is_some_and(|p| p.indoors)).map(|l| l.at.clone()).or_else(|| Some(r.post.clone()))
    }

    /// Where the post of a resident is.
    pub fn post(&self, id: &str) -> Option<&Place> {
        self.get(id).and_then(|r| self.place(&r.post))
    }

    /// Where a passing resident comes into the world.
    pub fn entrance(&self, id: &str) -> Option<&Place> {
        self.get(id).and_then(|r| if r.enters.is_empty() { None } else { self.place(&r.enters) })
    }

    /// Everybody who is in the world at a day and an hour, with where.
    pub fn everyone(&self, s: &dyn Store, day: i64, hour: f32) -> Vec<(String, Status)> {
        self.residents.iter().filter_map(|r| self.here(s, &r.id, day, hour).map(|st| (r.id.clone(), st))).collect()
    }

    /// Those who are in the same place as a resident at that hour (the resident not counted). A resident who is not in the world is with nobody.
    pub fn together(&self, s: &dyn Store, id: &str, day: i64, hour: f32) -> Vec<String> {
        let Some(me) = self.here(s, id, day, hour) else { return vec![] };
        self.everyone(s, day, hour).into_iter().filter(|(o, st)| o != id && st.place == me.place).map(|(o, _)| o).collect()
    }

    /// Those who are within `radius` metres of a resident by the plan (the resident not counted).
    pub fn near(&self, s: &dyn Store, id: &str, day: i64, hour: f32, radius: f32) -> Vec<String> {
        let Some(me) = self.here(s, id, day, hour) else { return vec![] };
        self.everyone(s, day, hour).into_iter().filter(|(o, st)| o != id && (st.at[0] - me.at[0]).hypot(st.at[1] - me.at[1]) <= radius).map(|(o, _)| o).collect()
    }

    /// Who is together in one place at one hour, outdoors only (a house is private): two or more, a place at a time in the order of the book. Somebody who is on their way out does not count.
    pub fn meetings(&self, s: &dyn Store, day: i64, hour: f32) -> Vec<Meeting> {
        let now = self.everyone(s, day, hour);
        self.places
            .iter()
            .filter(|p| !p.indoors)
            .filter_map(|p| {
                let ids: Vec<String> = now.iter().filter(|(_, st)| st.place == p.id && !st.leaves).map(|(id, _)| id.clone()).collect();
                (ids.len() >= 2).then(|| Meeting { place: p.id.clone(), ids })
            })
            .collect()
    }

    /// The day of a resident in words, one leg a line.
    pub fn day_lines(&self, id: &str) -> Vec<String> {
        let Some(r) = self.get(id) else { return vec![] };
        r.day
            .iter()
            .map(|l| {
                let place = if l.at == GONE { "out of the world".to_string() } else { self.place(&l.at).map(|p| if p.name.is_empty() { p.id.clone() } else { p.name.clone() }).unwrap_or_default() };
                let doing = if l.doing.is_empty() { String::new() } else { format!(", {}", l.doing) };
                let leaves = if l.leaves { " (leaves)" } else { "" };
                format!("{:>4.1}h {place}{doing}{leaves}", l.from)
            })
            .collect()
    }

    /// A line for a test: where a resident is at a day and an hour.
    pub fn describe(&self, s: &dyn Store, id: &str, day: i64, hour: f32) -> String {
        match self.here(s, id, day, hour) {
            Some(st) => format!("{id} day={day} hour={hour:.1} place={} at={:.1},{:.1} doing={} mode={} indoors={}", st.place, st.at[0], st.at[1], st.doing, st.mode.word(), st.indoors),
            None => format!("{id} day={day} hour={hour:.1} place=- doing=out of the world mode={}", self.state(s, id).word()),
        }
    }

    // ---- talk

    pub fn line(&self, id: &str, n: usize) -> String {
        self.get(id).and_then(|r| r.lines.get(n)).cloned().unwrap_or_default()
    }

    /// Forgets all the book keeps (a test).
    pub fn forget(&self, s: &mut dyn Store) {
        for r in &self.residents {
            s.set_text(&k_state(&r.id), "");
            s.set_text(&k_call(&r.id), "");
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

fn resident<R: Default>(ctx: &mut HostCtx, id: &str, f: impl FnOnce(&Resident) -> R) -> R {
    ctx.world().resource::<Book>().get(id).map(f).unwrap_or_default()
}

fn place<R: Default>(ctx: &mut HostCtx, id: &str, f: impl FnOnce(&Place) -> R) -> R {
    ctx.world().resource::<Book>().place(id).map(f).unwrap_or_default()
}

fn status<R: Default>(ctx: &mut HostCtx, id: &str, day: i64, hour: f64, f: impl FnOnce(&Status) -> R) -> R {
    book(ctx, |b, s| b.here(s, id, day, hour as f32).map(|st| f(&st)).unwrap_or_default())
}

pub struct ResidentsApi;

/// The residents: who lives where, the plan of the day by hour, who is near and together, what they say.
#[gobo::module(name = "residents", ctx = HostCtx)]
impl ResidentsApi {
    // ---- the book
    /// The ids of the residents and how many.
    pub fn ids(ctx: &mut HostCtx) -> Vec<String> {
        read(ctx, |b| b.residents.iter().map(|r| r.id.clone()).collect())
    }
    pub fn count(ctx: &mut HostCtx) -> i64 {
        read(ctx, |b| b.residents.len() as i64)
    }
    /// The id of the resident a word names (the id, the name or its first word, whatever the case), or empty.
    pub fn find(ctx: &mut HostCtx, text: String) -> String {
        read(ctx, |b| b.find(&text))
    }
    pub fn name(ctx: &mut HostCtx, id: String) -> String {
        resident(ctx, &id, |r| r.name.clone())
    }
    pub fn job(ctx: &mut HostCtx, id: String) -> String {
        resident(ctx, &id, |r| r.job.clone())
    }
    pub fn age(ctx: &mut HostCtx, id: String) -> i64 {
        resident(ctx, &id, |r| i64::from(r.age))
    }
    /// The place where they work (a game anchors its things to it, not to where they stand now).
    pub fn post_id(ctx: &mut HostCtx, id: String) -> String {
        resident(ctx, &id, |r| r.post.clone())
    }
    #[gobo(values, sig = "(id: string) -> Vec3")]
    pub fn post(ctx: &mut HostCtx, id: Value) -> Value {
        let Value::Str(id) = id else { return Value::Vec(vec![0.0; 3]) };
        let at = read(ctx, |b| b.post(&id).map(|p| p.at).unwrap_or_default());
        Value::Vec(vec![f64::from(at[0]), 0.0, f64::from(at[1])])
    }
    /// Does the book have this resident?
    pub fn has(ctx: &mut HostCtx, id: String) -> bool {
        read(ctx, |b| b.get(&id).is_some())
    }
    /// The places of the book, their names, spots and whether they are houses.
    pub fn places(ctx: &mut HostCtx) -> Vec<String> {
        read(ctx, |b| b.places.iter().map(|p| p.id.clone()).collect())
    }
    pub fn place_name(ctx: &mut HostCtx, id: String) -> String {
        place(ctx, &id, |p| p.name.clone())
    }
    pub fn place_x(ctx: &mut HostCtx, id: String) -> f64 {
        place(ctx, &id, |p| f64::from(p.at[0]))
    }
    pub fn place_z(ctx: &mut HostCtx, id: String) -> f64 {
        place(ctx, &id, |p| f64::from(p.at[1]))
    }
    pub fn place_indoors(ctx: &mut HostCtx, id: String) -> bool {
        place(ctx, &id, |p| p.indoors)
    }
    /// Where a passing resident comes into the world, as a place id (empty when the resident does not come and go).
    pub fn enters(ctx: &mut HostCtx, id: String) -> String {
        resident(ctx, &id, |r| r.enters.clone())
    }

    // ---- talk
    pub fn line_count(ctx: &mut HostCtx, id: String) -> i64 {
        resident(ctx, &id, |r| r.lines.len() as i64)
    }
    /// What they say, the n-th line (empty past the last).
    pub fn line(ctx: &mut HostCtx, id: String, n: i64) -> String {
        read(ctx, |b| b.line(&id, n.max(0) as usize))
    }

    // ---- the states
    /// normal, hurt or away.
    pub fn state(ctx: &mut HostCtx, id: String) -> String {
        book(ctx, |b, s| b.state(s, &id).word().to_string())
    }
    pub fn set_state(ctx: &mut HostCtx, id: String, state: String) {
        book(ctx, |b, s| b.set_state(s, &id, &state));
    }
    /// Calls a passing resident for a day, and sends them away again.
    pub fn call(ctx: &mut HostCtx, id: String, day: i64) {
        book(ctx, |b, s| b.call(s, &id, day));
    }
    pub fn dismiss(ctx: &mut HostCtx, id: String) {
        book(ctx, |b, s| b.dismiss(s, &id));
    }

    // ---- who is where (the plan)
    /// Is the resident in the world at that day and hour?
    pub fn present(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> bool {
        book(ctx, |b, s| b.here(s, &id, day, hour as f32).is_some())
    }
    /// The place they are at (empty when not in the world), what they are doing there, and whether it is a house.
    pub fn place_of(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> String {
        status(ctx, &id, day, hour, |s| s.place.clone())
    }
    pub fn doing_of(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> String {
        status(ctx, &id, day, hour, |s| s.doing.clone())
    }
    pub fn indoors_of(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> bool {
        status(ctx, &id, day, hour, |s| s.indoors)
    }
    pub fn x_of(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> f64 {
        status(ctx, &id, day, hour, |s| f64::from(s.at[0]))
    }
    pub fn z_of(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> f64 {
        status(ctx, &id, day, hour, |s| f64::from(s.at[1]))
    }
    /// normal, hurt, away or passing.
    pub fn mode_of(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> String {
        book(ctx, |b, s| b.here(s, &id, day, hour as f32).map_or_else(|| b.state(s, &id).word().to_string(), |st| st.mode.word().to_string()))
    }
    /// Who is in the same place as they are at that hour, and who is within `radius` metres by the plan.
    pub fn together(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> Vec<String> {
        book(ctx, |b, s| b.together(s, &id, day, hour as f32))
    }
    pub fn near(ctx: &mut HostCtx, id: String, day: i64, hour: f64, radius: f64) -> Vec<String> {
        book(ctx, |b, s| b.near(s, &id, day, hour as f32, radius as f32))
    }
    /// Who is together at that hour, a line a place: `place:id,id` (a house is private; two or more).
    pub fn meetings(ctx: &mut HostCtx, day: i64, hour: f64) -> Vec<String> {
        book(ctx, |b, s| b.meetings(s, day, hour as f32).into_iter().map(|m| format!("{}:{}", m.place, m.ids.join(","))).collect())
    }
    /// The day of a resident in words, a line a leg.
    pub fn day_lines(ctx: &mut HostCtx, id: String) -> Vec<String> {
        read(ctx, |b| b.day_lines(&id))
    }
    /// A line for a test: where a resident is at a day and an hour.
    pub fn describe(ctx: &mut HostCtx, id: String, day: i64, hour: f64) -> String {
        book(ctx, |b, s| b.describe(s, &id, day, hour as f32))
    }
    /// Forgets the states and the calls (a test).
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
            error!("prism.residents: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(ResidentsApi::module());
        app.init_resource::<Book>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `residents` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.residents (made by `cargo test` in crate/): the residents module.\n{}", ResidentsApi::module().goboi())
}
