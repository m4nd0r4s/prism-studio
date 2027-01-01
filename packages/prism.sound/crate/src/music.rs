//! The music director: one system that reads the [`SoundContext`] and the cues the game turns on and off, makes the tension, picks the state of the
//! [`Score`] that holds, and plays its piece as streamed stems that go in and out with the tension.
//!
//! * **Tension** (0 to 1) is the largest of: the foe that hunts the hero (`hunted`), the creatures about (`danger`, a third of its weight), the flame when it is low,
//!   and a stinger's jolt that dies away in a few seconds. It rises in a second or two and comes down slowly.
//! * **States** are the rows of the score, in order of importance. The first whose `when` holds plays (the one that plays holds on by its `stay`). A state may wait a
//!   `delay`, plays once or `plays` times round, and rests (`silence`) after it: that is what keeps exploring quiet most of the time.
//! * **Switching** is on the bar: the director asks the stems that play where they are (the sampler's playhead), takes the time to the next bar of the piece
//!   and starts the next piece then, crossfading with equal power over the `fade` of the state.
//! * **Stems** begin in the same frame and are the same length, so they stay together; a layer's gain follows the tension.
//! * **Stingers** are one-shot phrases over the music (a mix duck lowers it while they sound) that can also jolt the tension.
use crate::bank::SoundBanks;
use crate::context::SoundContext;
use crate::data::{Hold, Music, MusicState, Score};
use bevy::prelude::*;
use bevy_gobo::{AudioSample, GoboAudio, Sound};
use std::collections::{BTreeMap, HashMap};

/// The floor under which a stem is silent (the engine's loop floor is lower).
const SILENT: f32 = 0.0001;

/// One piece that plays: its stems (looping streams that began together) and how far its crossfade has come.
#[derive(Clone, Debug)]
struct Deck {
    state: String,
    piece: String,
    stems: Vec<DeckStem>,
    /// The clock (seconds) when its stems began.
    started: f32,
    length: f32,
    /// Where the crossfade is, 0 (not heard) to 1 (heard); it goes to `target` in `fade` seconds.
    level: f32,
    target: f32,
    fade: f32,
    /// When the piece stops by itself: after its last play, minus the baked tail.
    ends_at: Option<f32>,
    stopped: bool,
    amp: f32,
}

#[derive(Clone, Debug)]
struct DeckStem {
    id: String,
    loop_id: u64,
    /// The layer's gain now (0 to 1).
    gain: f32,
}

#[derive(Clone, Debug)]
struct Pending {
    state: String,
    due: f32,
}

#[derive(Clone, Debug)]
struct AskedStinger {
    name: String,
    piece: String,
    priority: i32,
    file: String,
    channel: crate::data::MusicChannel,
    volume: f32,
    length: f32,
}

/// What the director keeps.
#[derive(Resource)]
pub struct MusicDirector {
    pub enabled: bool,
    /// The score in use (empty: the first by id).
    pub active: String,
    pub clock: f32,
    pub tension: f32,
    /// A tension that a hand holds (the debug step).
    pub held_tension: Option<f32>,
    jolt: f32,
    jolt_at: f32,
    cues: BTreeMap<String, f32>,
    /// Cues that a hand holds (the debug step): what the game says of them is ignored until they are let go (`auto`).
    forced_cues: BTreeMap<String, bool>,
    /// The state that plays (empty: silence).
    pub state: String,
    state_since: f32,
    pending: Option<Pending>,
    decks: Vec<Deck>,
    rest: HashMap<String, f32>,
    stingers: HashMap<String, f32>,
    /// The stingers asked for since the last step (name, priority, file, channel, volume), and until when the one that sounds does.
    asked: Vec<AskedStinger>,
    busy_until: f32,
    busy_priority: i32,
    rng: u64,
    /// The last events, newest last.
    pub events: Vec<String>,
    pub switches: u32,
    pub stingers_played: u32,
    /// The last stinger played.
    pub last_stinger: String,
    /// The last switch that left a piece: its id and how far from a bar of it the cut was (seconds; near 0 when it went on the bar).
    pub last_cut: Option<(String, f32)>,
}

impl Default for MusicDirector {
    fn default() -> Self {
        MusicDirector {
            enabled: true,
            active: String::new(),
            clock: 0.0,
            tension: 0.0,
            held_tension: None,
            jolt: 0.0,
            jolt_at: -1000.0,
            cues: BTreeMap::new(),
            forced_cues: BTreeMap::new(),
            state: String::new(),
            state_since: 0.0,
            pending: None,
            decks: Vec::new(),
            rest: HashMap::new(),
            stingers: HashMap::new(),
            asked: Vec::new(),
            busy_until: 0.0,
            busy_priority: 0,
            rng: 0x2545_F491_4F6C_DD1D,
            events: Vec::new(),
            switches: 0,
            stingers_played: 0,
            last_stinger: String::new(),
            last_cut: None,
        }
    }
}

fn amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Does the hold hold for these facts?
pub fn holds(h: &Hold, ctx: &SoundContext, tension: f32, cues: &BTreeMap<String, f32>) -> bool {
    (h.zones.is_empty() || h.zones.contains(&ctx.zone))
        && (h.places.is_empty() || h.places.contains(&ctx.place))
        && h.hunted_above.is_none_or(|v| ctx.hunted > v)
        && h.hunted_below.is_none_or(|v| ctx.hunted < v)
        && h.tension_above.is_none_or(|v| tension > v)
        && h.tension_below.is_none_or(|v| tension < v)
        && h.candle_below.is_none_or(|v| ctx.candle < v)
        && h.cues.iter().all(|c| cues.contains_key(c))
        && h.not_cues.iter().all(|c| !cues.contains_key(c))
}

impl MusicDirector {
    /// Turn a cue on or off.
    pub fn cue(&mut self, name: &str, on: bool) {
        self.cue_for(name, if on { f32::INFINITY } else { 0.0 });
    }

    /// Turn a cue on for `seconds` (infinite: until it is turned off; 0 or less: off). A cue that comes on lets the states that ask for it start even if they rest.
    pub fn cue_for(&mut self, name: &str, seconds: f32) {
        if self.forced_cues.contains_key(name) {
            return;
        }
        self.apply_cue(name, seconds);
    }

    /// A hand turns a cue on or off and holds it against the game (`None` lets it go).
    pub fn force_cue(&mut self, name: &str, on: Option<bool>) {
        match on {
            Some(on) => {
                self.forced_cues.remove(name);
                self.apply_cue(name, if on { f32::INFINITY } else { 0.0 });
                self.forced_cues.insert(name.to_string(), on);
            }
            None => {
                self.forced_cues.remove(name);
            }
        }
    }

    fn apply_cue(&mut self, name: &str, seconds: f32) {
        if seconds <= 0.0 {
            self.cues.remove(name);
        } else {
            if !self.cues.contains_key(name) {
                self.rest.clear();
            }
            self.cues.insert(name.to_string(), seconds);
        }
    }

    pub fn cue_on(&self, name: &str) -> bool {
        self.cues.contains_key(name)
    }

    /// The cues that are on.
    pub fn cues(&self) -> Vec<String> {
        self.cues.keys().cloned().collect()
    }

    /// The state and the piece that are heard (or are fading in) now.
    pub fn playing(&self) -> Option<(&str, &str)> {
        self.decks.iter().rev().find(|d| d.target > 0.0).map(|d| (d.state.as_str(), d.piece.as_str()))
    }

    /// The gain of each stem of the piece that plays now (what the layers make it), by stem id.
    pub fn stem_gains(&self) -> Vec<(String, f32)> {
        self.decks.iter().rev().find(|d| d.target > 0.0).map(|d| d.stems.iter().map(|s| (s.id.clone(), s.gain)).collect()).unwrap_or_default()
    }

    /// How loud each deck is by the crossfade (equal power: the squares of two decks that cross add to one), by piece.
    pub fn deck_gains(&self) -> Vec<(String, f32)> {
        self.decks.iter().map(|d| (d.piece.clone(), (d.level * std::f32::consts::FRAC_PI_2).sin())).collect()
    }

    /// Where each stem of the piece that plays is in its file, by stem id (the sampler's playhead; they must agree: the stems began in one frame).
    pub fn stem_playheads(&self, audio: &GoboAudio) -> Vec<(String, f64)> {
        let Some(d) = self.decks.iter().rev().find(|d| d.target > 0.0) else { return Vec::new() };
        d.stems.iter().filter_map(|s| audio.loop_playhead(s.loop_id).map(|p| (s.id.clone(), p))).collect()
    }

    /// How many decks are sounding (a crossfade has two).
    pub fn deck_count(&self) -> usize {
        self.decks.len()
    }

    /// How many stems are streaming (loops of the engine that the director holds).
    pub fn stem_count(&self) -> usize {
        self.decks.iter().map(|d| d.stems.len()).sum()
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let bits = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        bits as f32 / (1u64 << 24) as f32
    }

    fn note(&mut self, audio: &mut GoboAudio, text: String) {
        audio.log_line(format!("{:.3} music {text}", self.clock));
        self.events.push(format!("{:.1}s {text}", self.clock));
        if self.events.len() > 24 {
            self.events.remove(0);
        }
    }

    /// The tension the facts ask for (before it is smoothed).
    pub fn wanted_tension(&self, score: &Score, ctx: &SoundContext) -> f32 {
        let t = &score.tension;
        let hunted = ctx.hunted * t.hunted;
        let danger = ctx.danger * t.danger;
        let candle = if t.candle_below > 0.0 && ctx.candle < t.candle_below { t.candle_edge + (t.candle_out - t.candle_edge) * (1.0 - ctx.candle / t.candle_below) } else { 0.0 };
        let jolt = if t.jolt_seconds > 0.0 { (self.jolt * (1.0 - (self.clock - self.jolt_at) / t.jolt_seconds)).max(0.0) } else { 0.0 };
        hunted.max(danger).max(candle).max(jolt).clamp(0.0, 1.0)
    }

    /// Which state should play: the first of the score that holds (the one that plays holds on by its `stay`), and what follows a state that stopped holding.
    fn pick(&self, score: &Score, ctx: &SoundContext) -> String {
        let now = self.clock;
        let current = score.states.iter().position(|s| s.id == self.state && self.decks.iter().any(|d| d.state == s.id && d.target > 0.0 && !d.stopped));
        let mut first = None;
        for (i, st) in score.states.iter().enumerate() {
            let is_current = current == Some(i);
            if st.only_next && !is_current {
                continue;
            }
            if !is_current && self.rest.get(&st.id).is_some_and(|t| *t > now) {
                continue;
            }
            let hold = if is_current && !st.stay.is_empty() { &st.stay } else { &st.when };
            let ok = st.only_next || holds(hold, ctx, self.tension, &self.cues);
            if ok {
                first = Some(i);
                break;
            }
        }
        let Some(c) = current else { return first.map(|i| score.states[i].id.clone()).unwrap_or_default() };
        match first {
            Some(f) if f == c => score.states[c].id.clone(),
            Some(f) if f < c => score.states[f].id.clone(),
            other => {
                // the current state stopped holding (or a later one holds): hold on for its minimum, else follow it with its `next`
                let st = &score.states[c];
                if now - self.state_since < st.hold {
                    return st.id.clone();
                }
                if !st.next.is_empty() && !self.rest.get(&st.next).is_some_and(|t| *t > now) {
                    return st.next.clone();
                }
                other.map(|i| score.states[i].id.clone()).unwrap_or_default()
            }
        }
    }

    fn deck_position(&self, audio: &GoboAudio, deck: &Deck) -> f32 {
        let raw = deck.stems.first().and_then(|s| audio.loop_playhead(s.loop_id)).map_or(self.clock - deck.started, |p| p as f32);
        if deck.length > 0.0 { raw.rem_euclid(deck.length) } else { raw }
    }

    /// Seconds until the next bar of the piece that is sounding (None: nothing sounds).
    fn wait_for_bar(&self, audio: &GoboAudio, pieces: &BTreeMap<String, Music>) -> Option<f32> {
        let deck = self.decks.iter().rev().find(|d| d.target > 0.0)?;
        let piece = pieces.get(&deck.piece)?;
        Some(piece.to_next_bar(self.deck_position(audio, deck)))
    }

    fn begin_deck(&mut self, audio: &mut GoboAudio, tension: f32, state: &MusicState, piece: &Music, fade: f32) {
        let mut stems = Vec::new();
        let channel = piece.channel.channel();
        let base = amp(piece.db + state.db);
        for stem in &piece.stems {
            let gain = piece.layer(&stem.id).map_or(1.0, |l| l.gain(tension) * amp(l.db));
            let sound = Sound::new(&stem.file).on(channel).volume(SILENT);
            let loop_id = audio.loop_sound(sound);
            stems.push(DeckStem { id: stem.id.clone(), loop_id, gain });
        }
        let plays = if piece.loops { state.plays } else { 1 };
        let ends_at = (plays > 0 && piece.length > 0.0).then_some(self.clock + piece.length * plays as f32 - 0.12);
        let level = if fade <= 0.0 { 1.0 } else { 0.0 };
        self.decks.push(Deck { state: state.id.clone(), piece: piece.id.clone(), stems, started: self.clock, length: piece.length, level, target: 1.0, fade, ends_at, stopped: false, amp: base });
    }

    fn fade_out_current(&mut self, fade: f32) {
        for d in &mut self.decks {
            if d.target > 0.0 {
                d.target = 0.0;
                d.fade = fade;
            }
        }
    }

    /// Ask for a stinger of the score: it sounds at the next step (false: it is not there, or it was just played).
    pub fn stinger(&mut self, banks: &SoundBanks, name: &str) -> bool {
        let Some(score) = self.score_of(banks) else { return false };
        let Some(def) = score.stinger(name) else { return false };
        let Some(piece) = banks.music.get(&def.piece) else { return false };
        let Some(stem) = piece.stems.first() else { return false };
        if self.stingers.get(name).is_some_and(|t| self.clock - *t < def.cooldown) {
            return false;
        }
        self.stingers.insert(name.to_string(), self.clock);
        // the jolt is felt at once; the phrase is chosen at the next step among what was asked in this frame
        if def.jolt > 0.0 {
            self.jolt = self.jolt.max(def.jolt);
            self.jolt_at = self.clock;
        }
        self.asked.push(AskedStinger {
            name: name.to_string(),
            piece: piece.id.clone(),
            priority: def.priority,
            file: stem.file.clone(),
            channel: piece.channel,
            volume: amp(piece.db + def.db),
            length: piece.length,
        });
        true
    }

    /// Of the stingers asked for since the last step the highest plays (the others are dropped), unless a phrase that sounds is as high or higher.
    fn sound_stingers(&mut self, audio: &mut GoboAudio) {
        let mut asked = std::mem::take(&mut self.asked);
        if asked.is_empty() {
            return;
        }
        asked.sort_by_key(|a| std::cmp::Reverse(a.priority));
        let top = asked.remove(0);
        let busy = self.clock < self.busy_until;
        if busy && top.priority <= self.busy_priority {
            self.note(audio, format!("stinger {} dropped (another sounds)", top.name));
            return;
        }
        let sound = Sound::new(&top.file).on(top.channel.channel()).volume(top.volume);
        audio.play_sound(sound);
        self.busy_until = self.clock + top.length * 0.8;
        self.busy_priority = top.priority;
        self.stingers_played += 1;
        self.last_stinger = top.name.clone();
        let dropped: Vec<String> = asked.iter().map(|a| a.name.clone()).collect();
        let extra = if dropped.is_empty() { String::new() } else { format!(" (dropped: {})", dropped.join(", ")) };
        self.note(audio, format!("stinger {} piece={}{extra}", top.name, top.piece));
    }

    fn score_of<'a>(&self, banks: &'a SoundBanks) -> Option<&'a Score> {
        if self.active.is_empty() { banks.scores.values().next() } else { banks.scores.get(&self.active) }
    }

    /// One step of the director (the system calls it each frame with the real time that passed).
    pub fn step(&mut self, dt: f32, audio: &mut GoboAudio, banks: &SoundBanks, ctx: &SoundContext, loaded: &Assets<AudioSample>) {
        self.clock += dt;
        self.cues.retain(|_, t| {
            if t.is_finite() {
                *t -= dt;
            }
            *t > 0.0
        });
        self.sound_stingers(audio);
        let Some(score) = self.score_of(banks).cloned() else { return };
        // the tension: up in `rise` seconds, down in `fall`
        let want = self.held_tension.unwrap_or_else(|| self.wanted_tension(&score, ctx));
        let slope = if want > self.tension { 1.0 / score.tension.rise.max(0.05) } else { 1.0 / score.tension.fall.max(0.05) };
        let step = slope * dt;
        self.tension = if self.held_tension.is_some() {
            want
        } else if want > self.tension {
            (self.tension + step).min(want)
        } else {
            (self.tension - step).max(want)
        };
        if !self.enabled {
            self.fade_out_current(1.0);
            self.finish_decks(dt, audio, banks);
            return;
        }
        // the piece that ran out
        let mut spent = None;
        for d in &mut self.decks {
            if let Some(t) = d.ends_at
                && self.clock >= t
                && !d.stopped
            {
                d.stopped = true;
                d.target = 0.0;
                d.fade = 0.1;
                if d.state == self.state {
                    spent = Some(d.state.clone());
                }
            }
        }
        if let Some(id) = spent
            && let Some(st) = score.state(&id)
        {
            let quiet = st.silence.0 + (st.silence.1 - st.silence.0) * self.random();
            self.rest.insert(id.clone(), self.clock + quiet);
            // a one-shot state consumes the cues that called it
            for c in &st.when.cues {
                self.cues.remove(c);
            }
            self.note(audio, format!("done state={id} rest={quiet:.0}s"));
            self.state = String::new();
            self.state_since = self.clock;
            self.pending = None;
        }
        // which state, and when it goes in
        let desired = self.pick(&score, ctx);
        if desired != self.state {
            match &self.pending {
                Some(p) if p.state == desired => {}
                _ => {
                    let target = score.state(&desired);
                    let wait = match target {
                        Some(st) if st.on_bar => self.wait_for_bar(audio, &banks.music).map_or(0.0, |w| if w > st.max_wait { 0.0 } else { w }),
                        _ => 0.0,
                    };
                    let delay = target.map_or(0.0, |s| s.delay);
                    // leaving to silence is at once
                    let due = if desired.is_empty() { self.clock } else { self.clock + delay.max(wait) };
                    self.pending = Some(Pending { state: desired.clone(), due });
                }
            }
        } else {
            self.pending = None;
        }
        if let Some(p) = self.pending.clone()
            && self.clock >= p.due
        {
            // the stems of a piece begin in one frame: they wait until all are loaded
            let ready = score.state(&p.state).and_then(|s| banks.music.get(&s.piece)).is_none_or(|m| m.stems.iter().all(|s| audio.is_loaded(&s.file, loaded)));
            if ready {
                self.pending = None;
                self.switch_to(audio, banks, &score, ctx, &p.state);
            }
        }
        self.finish_decks(dt, audio, banks);
    }

    fn switch_to(&mut self, audio: &mut GoboAudio, banks: &SoundBanks, score: &Score, ctx: &SoundContext, id: &str) {
        let target = score.state(id);
        let fade = target.map_or_else(|| score.state(&self.state).map_or(2.0, |s| s.fade), |s| s.fade);
        // a state that waited for its moment may not hold any more (what called it for may have eased: the looser `stay` is what it needs to go in)
        if let Some(st) = target
            && !st.only_next
            && !holds(if st.stay.is_empty() { &st.when } else { &st.stay }, ctx, self.tension, &self.cues)
        {
            return;
        }
        if let Some(deck) = self.decks.iter().rev().find(|d| d.target > 0.0)
            && let Some(piece) = banks.music.get(&deck.piece)
            && piece.bars.len() > 1
        {
            let at = self.deck_position(audio, deck);
            let to_next = piece.to_next_bar(at);
            let since = piece.bars.iter().rev().find(|b| **b <= at + 0.001).map_or(f32::MAX, |b| at - b);
            self.last_cut = Some((piece.id.clone(), to_next.min(since)));
        }
        let from = std::mem::replace(&mut self.state, id.to_string());
        self.state_since = self.clock;
        self.fade_out_current(fade);
        self.switches += 1;
        match target {
            Some(st) if !st.piece.is_empty() => match banks.music.get(&st.piece) {
                Some(piece) => {
                    self.begin_deck(audio, self.tension, st, piece, fade);
                    let tension = self.tension;
                    let id_piece = piece.id.clone();
                    self.note(audio, format!("state {} -> {id} piece={id_piece} fade={fade:.1} tension={tension:.2}", dash(&from)));
                }
                None => self.note(audio, format!("state {id}: the piece `{}` is not there", st.piece)),
            },
            _ => self.note(audio, format!("state {} -> {} (silence) fade={fade:.1}", dash(&from), dash(id))),
        }
    }

    /// The crossfades and the layers go on, and what is out of sight stops.
    fn finish_decks(&mut self, dt: f32, audio: &mut GoboAudio, banks: &SoundBanks) {
        let tension = self.tension;
        let mut gone = Vec::new();
        for (i, d) in self.decks.iter_mut().enumerate() {
            if d.level != d.target {
                let step = if d.fade <= 0.0 { 1.0 } else { dt / d.fade };
                d.level = if d.level < d.target { (d.level + step).min(d.target) } else { (d.level - step).max(d.target) };
            }
            let deck_gain = (d.level * std::f32::consts::FRAC_PI_2).sin();
            let piece = banks.music.get(&d.piece);
            for s in &mut d.stems {
                let (want, rate) = match piece.and_then(|p| p.layer(&s.id)) {
                    Some(l) => (l.gain(tension) * amp(l.db), l.fade),
                    None => (1.0, 1.0),
                };
                let step = if rate <= 0.0 { 1.0 } else { dt / rate };
                s.gain = if s.gain < want { (s.gain + step).min(want) } else { (s.gain - step).max(want) };
                audio.set_loop(s.loop_id, (deck_gain * s.gain * d.amp).max(SILENT), 1.0);
            }
            if d.level <= 0.0 && d.target <= 0.0 {
                gone.push(i);
            }
        }
        for i in gone.into_iter().rev() {
            let d = self.decks.remove(i);
            for s in d.stems {
                audio.stop_loop(s.loop_id, 0.0);
            }
        }
    }

    /// A few lines for the debug dump.
    pub fn report(&self, banks: &SoundBanks) -> String {
        let score = self.score_of(banks).map_or("-", |s| s.id.as_str());
        let mut out = format!(
            "music: score={score} state={} tension={:.2}{} cues=[{}] decks={} stems={} switches={} stingers={}",
            dash(&self.state),
            self.tension,
            if self.held_tension.is_some() { " (held)" } else { "" },
            self.cues().join(","),
            self.decks.len(),
            self.stem_count(),
            self.switches,
            self.stingers_played
        );
        if let Some(p) = &self.pending {
            out += &format!(" pending={}@{:.1}s", dash(&p.state), (p.due - self.clock).max(0.0));
        }
        for d in &self.decks {
            let gains: Vec<String> = d.stems.iter().map(|s| format!("{}={:.2}", s.id, s.gain)).collect();
            out += &format!("\n  deck {} ({}) level={:.2}->{:.0} [{}]", d.piece, d.state, d.level, d.target, gains.join(" "));
        }
        let mut rest: Vec<String> = self.rest.iter().filter(|(_, t)| **t > self.clock).map(|(s, t)| format!("{s}:{:.0}s", t - self.clock)).collect();
        rest.sort();
        if !rest.is_empty() {
            out += &format!("\n  resting: {}", rest.join(" "));
        }
        if let Some(e) = self.events.last() {
            out += &format!("\n  last: {e}");
        }
        out
    }
}

fn dash(s: &str) -> &str {
    if s.is_empty() { "-" } else { s }
}

/// The system: the director steps with the real time.
pub fn direct(time: Res<Time<Real>>, banks: Res<SoundBanks>, ctx: Res<SoundContext>, mut director: ResMut<MusicDirector>, mut audio: ResMut<GoboAudio>, loaded: Res<Assets<AudioSample>>) {
    if banks.scores.is_empty() {
        return;
    }
    director.step(time.delta_secs(), &mut audio, &banks, &ctx, &loaded);
}

/// Play a stinger from code that has the whole world.
pub fn stinger_in_world(world: &mut World, name: &str) -> bool {
    world.resource_scope::<MusicDirector, bool>(|world, mut director| {
        let banks = world.resource::<SoundBanks>();
        director.stinger(banks, name)
    })
}

/// A step of a hands-free test about the music (`sound_music`).
pub fn debug(world: &mut World, arg: &str) -> String {
    let parts: Vec<&str> = arg.split(':').collect();
    match parts[0] {
        "now" | "" => {
            let banks = world.resource::<SoundBanks>();
            world.resource::<MusicDirector>().report(banks)
        }
        "cue" => {
            let Some(name) = parts.get(1) else { return "sound music cue needs a name: cue:<name>[:on|off|seconds]".into() };
            let mut director = world.resource_mut::<MusicDirector>();
            match parts.get(2).copied().unwrap_or("on") {
                "on" => director.force_cue(name, Some(true)),
                "off" => director.force_cue(name, Some(false)),
                "auto" => director.force_cue(name, None),
                secs => match secs.parse::<f32>() {
                    Ok(s) => director.cue_for(name, s),
                    Err(_) => return format!("sound music cue: `{secs}` is not on, off or seconds"),
                },
            }
            format!("sound music cue {name} -> [{}] (held by hand: on/off; `auto` lets it go)", director.cues().join(","))
        }
        "stinger" => {
            let Some(name) = parts.get(1) else { return "sound music stinger needs a name".into() };
            let played = stinger_in_world(world, name);
            format!("sound music stinger {name} -> {}", if played { "played" } else { "not played (unknown, or its cooldown)" })
        }
        "tension" => {
            let mut director = world.resource_mut::<MusicDirector>();
            match parts.get(1).copied().unwrap_or("auto") {
                "auto" => {
                    director.held_tension = None;
                    "sound music tension auto".into()
                }
                x => match x.parse::<f32>() {
                    Ok(v) => {
                        director.held_tension = Some(v.clamp(0.0, 1.0));
                        format!("sound music tension held at {v:.2}")
                    }
                    Err(_) => format!("sound music tension: `{x}` is not a number or auto"),
                },
            }
        }
        "enable" | "disable" => {
            world.resource_mut::<MusicDirector>().enabled = parts[0] == "enable";
            format!("sound music {}", parts[0])
        }
        "score" => {
            let Some(id) = parts.get(1) else { return "sound music score needs an id".into() };
            world.resource_mut::<MusicDirector>().active = id.to_string();
            format!("sound music score {id}")
        }
        "expect" => {
            let want = parts.get(1).copied().unwrap_or("");
            let director = world.resource::<MusicDirector>();
            let have = director.state.clone();
            if have == want {
                format!("sound music expect state {} : ok", dash(want))
            } else {
                let line = format!("sound music expect state {} : FAIL (it is {})", dash(want), dash(&have));
                error!("{line}");
                std::process::exit(3);
            }
        }
        other => format!("sound music: no `{other}` (now|cue|stinger|tension|enable|disable|score|expect)"),
    }
}
