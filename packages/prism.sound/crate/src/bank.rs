//! The registry of what a game declared (`SoundBanks`) and everything that happens between "play this bank" and the engine: the draw of a variation
//! (weighted, not the last ones again), the random level and pitch, the parameters, the layers (some after a delay), the rules of the voices, the loops.
use crate::data::*;
use crate::data::Mix;
use crate::context::SoundContext;
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, OPEN_HZ, Occlusion, Place, Sound, Spatial, VoiceLimit};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// How a bank is asked to play: where, how much louder or deeper than its own, and the numbers it reads.
#[derive(Clone, Debug)]
pub struct Play {
    pub place: Place,
    /// A factor on the bank's volume (1: as it is).
    pub volume: f32,
    /// A factor on the bank's pitch (1: as it is).
    pub pitch: f32,
    pub params: Vec<(String, f32)>,
    /// Another channel than the bank's (the interface, for a sound a script plays with `sound::ui`).
    pub channel: Option<SoundChannel>,
    /// What holds the sound back (a loss and a cut-off), put on it by hand (the ambience of outside heard from a house). `None`: as it is (a loop keeps what it had).
    pub occlusion: Option<Occlusion>,
    /// Whether the walls of the game hold this sound back by themselves (`None`: as the bank says). The ambience director turns it off for its spots, which it holds back itself.
    pub walls: Option<bool>,
    /// From where this sound is judged when it is not as its channel says in the mix (`Mix.views`): a bench places its blows for the ears and asks for `SoundView::Ears`.
    pub view: Option<SoundView>,
}

impl Default for Play {
    fn default() -> Self {
        Play { place: Place::None, volume: 1.0, pitch: 1.0, params: Vec::new(), channel: None, occlusion: None, walls: None, view: None }
    }
}

impl Play {
    pub fn new() -> Play {
        Play::default()
    }
    pub fn at(mut self, point: Vec3) -> Play {
        self.place = Place::At(point);
        self
    }
    pub fn on(mut self, entity: Entity) -> Play {
        self.place = Place::On(entity);
        self
    }
    pub fn place(mut self, place: Place) -> Play {
        self.place = place;
        self
    }
    pub fn volume(mut self, v: f32) -> Play {
        self.volume = v;
        self
    }
    pub fn pitch(mut self, p: f32) -> Play {
        self.pitch = p;
        self
    }
    pub fn channel(mut self, c: SoundChannel) -> Play {
        self.channel = Some(c);
        self
    }
    pub fn occlusion(mut self, o: Occlusion) -> Play {
        self.occlusion = Some(o);
        self
    }
    pub fn walls(mut self, on: bool) -> Play {
        self.walls = Some(on);
        self
    }
    pub fn view(mut self, view: SoundView) -> Play {
        self.view = Some(view);
        self
    }
    /// Give the bank a number it reads (`force`, `heat`).
    pub fn with(mut self, name: &str, value: f32) -> Play {
        self.params.retain(|(n, _)| n != name);
        self.params.push((name.to_string(), value));
        self
    }
}

/// One sound the draw made: what the engine plays, and after how long.
#[derive(Clone, Debug)]
pub struct Shot {
    pub sound: Sound,
    pub delay: f32,
}

/// Something the registry did, kept while a tap is on (the editor's recorder): the sounds as the draw made them, so that a recording plays back what was heard.
#[derive(Clone, Debug)]
pub enum TapEvent {
    /// A bank played: its sounds and the clock of the registry.
    Shots { at: f32, bank: String, shots: Vec<Shot> },
    /// A loop started under this id.
    LoopStart { at: f32, id: u64, sound: Sound },
    /// A loop was stopped.
    LoopStop { at: f32, id: u64, fade: f32 },
}

#[derive(Clone, Debug)]
struct LoopInfo {
    bank: String,
    base_volume: f32,
    base_pitch: f32,
    base_occlusion: Occlusion,
}

/// Everything the game declared as sound data, and the state of the draw.
#[derive(Resource, Debug, Clone)]
pub struct SoundBanks {
    pub banks: BTreeMap<String, SoundBank>,
    pub impacts: Vec<ImpactRule>,
    /// The sound classes of the matters (`impact`).
    pub classes: BTreeMap<String, crate::impact::SoundClass>,
    pub mix: Mix,
    pub spaces: BTreeMap<String, Space>,
    pub surfaces: BTreeMap<String, Surface>,
    pub footwear: BTreeMap<String, Footwear>,
    pub ambiences: BTreeMap<String, Ambience>,
    /// The pieces of music (stems, bars, layers) and the scores that say when each plays.
    pub music: BTreeMap<String, Music>,
    pub scores: BTreeMap<String, Score>,
    recent: HashMap<String, VecDeque<usize>>,
    /// Layers waiting for their delay: (when on the clock, sound).
    pending: Vec<(f32, Sound)>,
    clock: f32,
    loops: HashMap<u64, LoopInfo>,
    rng: u64,
    /// How many times each bank was asked for (the debug dump shows it).
    pub plays: BTreeMap<String, u32>,
    /// Banks asked for that are not there (warned once each).
    missing: Vec<String>,
    /// The captions of the sounds played since the subtitles last looked.
    pub captions: Vec<CaptionEvent>,
    /// While `Some`, what plays is also written here (the recorder of the Studio's sound editor).
    pub tap: Option<Vec<TapEvent>>,
}

/// A sound with a caption that was played: where, and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionEvent {
    pub bank: String,
    pub text: String,
    pub place: Place,
    pub seconds: f32,
    /// Metres (0: no limit).
    pub range: f32,
}

impl Default for SoundBanks {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9, |d| d.as_nanos() as u64) | 1;
        SoundBanks {
            banks: BTreeMap::new(),
            impacts: Vec::new(),
            classes: BTreeMap::new(),
            mix: Mix::default(),
            spaces: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            footwear: BTreeMap::new(),
            ambiences: BTreeMap::new(),
            music: BTreeMap::new(),
            scores: BTreeMap::new(),
            recent: HashMap::new(),
            pending: Vec::new(),
            clock: 0.0,
            loops: HashMap::new(),
            rng: seed,
            plays: BTreeMap::new(),
            missing: Vec::new(),
            captions: Vec::new(),
            tap: None,
        }
    }
}

fn amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn ratio(semitones: f32) -> f32 {
    2f32.powf(semitones / 12.0)
}

impl SoundBanks {
    /// The draw gives the same sounds for the same seed (the tests use it).
    pub fn seeded(seed: u64) -> SoundBanks {
        SoundBanks { rng: seed | 1, ..SoundBanks::default() }
    }

    pub fn seed(&mut self, seed: u64) {
        self.rng = seed | 1;
    }

    /// A number from 0 up to but not including 1.
    pub fn random(&mut self) -> f32 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let bits = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        bits as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, range: (f32, f32)) -> f32 {
        if range.0 == range.1 { range.0 } else { range.0 + (range.1 - range.0) * self.random() }
    }

    pub fn add(&mut self, bank: SoundBank) {
        self.banks.insert(bank.id.clone(), bank);
    }

    pub fn bank(&self, id: &str) -> Option<&SoundBank> {
        self.banks.get(id)
    }

    /// The ground under the feet: a feature of the painted map that has a surface of its own (the first of `features` that has one wins, so the caller puts the most
    /// telling first: water, mud, a trail), else the `floor` of the place. `None` when nothing names one.
    pub fn ground(&self, place: &str, features: &[&str]) -> Option<&Surface> {
        for f in features {
            if let Some(s) = self.surfaces.values().find(|s| !s.feature.is_empty() && s.feature == *f) {
                return Some(s);
            }
        }
        self.spaces.get(place).and_then(|sp| self.surfaces.get(&sp.floor))
    }

    /// What is on the feet, by its id or by the material of the item (`leather`); nothing when it is not described.
    pub fn footwear_of(&self, sole: &str) -> Option<&Footwear> {
        self.footwear.get(sole).or_else(|| self.footwear.values().find(|f| f.matter() == sole))
    }

    /// The rule for a tool on a target: the exact pair, else the target for any tool.
    pub fn impact_rule(&self, tool: &str, target: &str) -> Option<&ImpactRule> {
        self.impacts.iter().find(|r| r.tool == tool && r.target == target).or_else(|| self.impacts.iter().find(|r| r.tool == "any" && r.target == target))
    }

    /// Draw one variation of a list, not one of the `avoid` last (when there are others); `key` is where the last ones are remembered.
    fn draw(&mut self, key: &str, vars: &[Variation], avoid: usize, params: &[(String, f32)]) -> Option<usize> {
        if vars.is_empty() {
            return None;
        }
        // the variations a parameter allows (all of them when none does)
        let allowed = |v: &Variation| match &v.when {
            None => true,
            Some((name, from, to)) => params.iter().find(|(n, _)| n == name).is_some_and(|(_, x)| x >= from && x < to),
        };
        let any_allowed = vars.iter().any(allowed);
        let ok = |i: usize| !any_allowed || allowed(&vars[i]);
        let avoid = avoid.min(vars.iter().enumerate().filter(|(i, _)| ok(*i)).count().saturating_sub(1));
        let recent: Vec<usize> = self.recent.get(key).map(|r| r.iter().copied().collect()).unwrap_or_default();
        let blocked = |i: usize| !ok(i) || recent.iter().rev().take(avoid).any(|&r| r == i);
        let total: f32 = vars.iter().enumerate().filter(|(i, _)| !blocked(*i)).map(|(_, v)| v.weight.max(0.0)).sum();
        let mut pick = self.random() * total;
        let mut chosen = None;
        for (i, v) in vars.iter().enumerate() {
            if blocked(i) {
                continue;
            }
            chosen = Some(i);
            pick -= v.weight.max(0.0);
            if pick < 0.0 {
                break;
            }
        }
        let i = chosen?;
        let r = self.recent.entry(key.to_string()).or_default();
        r.push_back(i);
        while r.len() > 8 {
            r.pop_front();
        }
        Some(i)
    }

    /// What a bank plays for this ask: the main sound and the layers that were drawn in. Nothing when the bank is not there.
    pub fn plan(&mut self, id: &str, play: &Play) -> Vec<Shot> {
        let Some(bank) = self.banks.get(id).cloned() else {
            if !self.missing.iter().any(|m| m == id) {
                self.missing.push(id.to_string());
                warn!("sound: there is no bank `{id}`");
            }
            return Vec::new();
        };
        if bank.chance < 1.0 && self.random() >= bank.chance {
            return Vec::new();
        }
        *self.plays.entry(id.to_string()).or_default() += 1;
        let param = |name: &str| play.params.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
        let (mut db, mut st) = (self.between(bank.volume_db), self.between(bank.pitch_st));
        let mut cutoff = OPEN_HZ;
        let mut layer_db = vec![0.0f32; bank.layers.len()];
        for rule in &bank.params {
            let Some(x) = param(&rule.name) else { continue };
            let y = rule.at(x);
            match rule.target {
                ParamTarget::Volume => db += y,
                ParamTarget::Pitch => st += y,
                ParamTarget::Layer(i) => {
                    if let Some(slot) = layer_db.get_mut(i as usize) {
                        *slot += y;
                    }
                }
                ParamTarget::Filter => cutoff = cutoff.min(y.max(20.0)),
            }
        }
        // a sound that asks for the ears on a channel the mix hears from the camera: the channel's trim was set for the far point, so it comes down by `near_db`
        let kind = play.channel.unwrap_or(bank.channel);
        let near = if play.view == Some(SoundView::Ears) && self.mix.views.iter().any(|(c, v)| *c == kind && matches!(v, SoundView::Camera(_))) { amp(self.mix.near_db) } else { 1.0 };
        let volume = bank.volume * play.volume * amp(db) * near;
        let pitch = bank.pitch * play.pitch * ratio(st);
        let channel = play.channel.unwrap_or(bank.channel).channel();
        let limit = (bank.voices.max > 0 || bank.voices.min_interval > 0.0)
            .then_some(VoiceLimit { max: bank.voices.max as usize, min_interval: bank.voices.min_interval, steal_oldest: bank.voices.steal == Steal::Oldest });
        let build = |file: &str, v: f32, p: f32, name: &str, detail: &str, limit: Option<VoiceLimit>| {
            let mut s = Sound::new(file).volume(v).pitch(p).on(channel);
            s.place = play.place;
            if let Some(v) = play.view {
                s = s.heard_from(v.vantage());
            }
            if let Some(sp) = bank.spatial {
                s = s.spatial(Spatial { min: sp.min, max: sp.max, rolloff: sp.rolloff, muffle: sp.muffle }).occludable(play.walls.unwrap_or(sp.occlusion));
            }
            s = s.cutoff(cutoff);
            if let Some(o) = play.occlusion {
                s = s.occlusion(o);
            }
            if let Some(prio) = bank.voices.priority {
                s = s.priority(prio);
            }
            if bank.looping {
                s = s.random_start();
            }
            s.from_bank(name, detail, limit)
        };
        let mut shots = Vec::new();
        if let Some(i) = self.draw(id, &bank.variations, bank.avoid_last as usize, &play.params) {
            let v = &bank.variations[i];
            shots.push(Shot { sound: build(&v.file, volume * amp(v.gain_db), pitch, id, &(i + 1).to_string(), limit), delay: 0.0 });
        }
        for (n, layer) in bank.layers.iter().enumerate() {
            if !layer.needs.is_empty() && param(&layer.needs).unwrap_or(0.0) <= 0.5 {
                continue;
            }
            if layer.chance < 1.0 && self.random() >= layer.chance {
                continue;
            }
            let key = format!("{id}/{}", layer.name);
            let Some(i) = self.draw(&key, &layer.variations, bank.avoid_last as usize, &play.params) else { continue };
            let level = volume * amp(layer.gain_db + layer_db[n] + layer.variations[i].gain_db);
            if level < 0.0005 {
                continue;
            }
            let name = if layer.name.is_empty() { format!("{id}/{n}") } else { key };
            shots.push(Shot { sound: build(&layer.variations[i].file, level, pitch * layer.pitch, &name, &(i + 1).to_string(), None), delay: layer.delay });
        }
        shots
    }

    /// Play a bank through the engine. Gives the voice number of the main sound (0: nothing played).
    pub fn play(&mut self, audio: &mut GoboAudio, id: &str, play: &Play) -> u64 {
        let mut first = 0;
        let shots = self.plan(id, play);
        if !shots.is_empty() {
            self.announce(audio, id, play);
            if let Some(tap) = &mut self.tap {
                tap.push(TapEvent::Shots { at: self.clock, bank: id.to_string(), shots: shots.clone() });
            }
        }
        for shot in shots {
            if shot.delay > 0.0 {
                self.pending.push((self.clock + shot.delay, shot.sound));
            } else {
                let voice = audio.play_sound(shot.sound);
                if first == 0 {
                    first = voice;
                }
            }
        }
        first
    }

    /// What happens besides the sound: the ducks that start with the bank, and its caption for the subtitles.
    fn announce(&mut self, audio: &mut GoboAudio, id: &str, play: &Play) {
        for rule in &self.mix.ducks {
            if rule.on == id {
                audio.duck(&rule.id);
            }
        }
        if let Some(bank) = self.banks.get(id)
            && !bank.caption.text.is_empty()
        {
            let range = if bank.caption.range > 0.0 { bank.caption.range } else { bank.spatial.map_or(0.0, |s| s.max * 0.75) };
            if self.captions.len() < 64 {
                self.captions.push(CaptionEvent { bank: id.to_string(), text: bank.caption.text.clone(), place: play.place, seconds: bank.caption.seconds, range });
            }
        }
    }

    /// Start a looping bank (its volume and pitch are the bank's times `play`'s). Gives the loop id (0: nothing).
    pub fn start_loop(&mut self, audio: &mut GoboAudio, id: &str, play: &Play) -> u64 {
        let Some(shot) = self.plan(id, play).into_iter().next() else { return 0 };
        let info = LoopInfo { bank: id.to_string(), base_volume: shot.sound.volume, base_pitch: shot.sound.pitch, base_occlusion: shot.sound.occlusion };
        if let Some(tap) = &mut self.tap {
            tap.push(TapEvent::LoopStart { at: self.clock, id: 0, sound: shot.sound.clone() });
        }
        let loop_id = audio.loop_sound(shot.sound);
        if let Some(TapEvent::LoopStart { id, .. }) = self.tap.as_mut().and_then(|t| t.last_mut()) {
            *id = loop_id;
        }
        self.loops.insert(loop_id, info);
        loop_id
    }

    /// Change a loop: the numbers the bank reads move its level and pitch (`volume` and `pitch` are factors on those of the start).
    pub fn set_loop(&mut self, audio: &mut GoboAudio, loop_id: u64, play: &Play) {
        let Some(info) = self.loops.get(&loop_id).cloned() else { return };
        let Some(bank) = self.banks.get(&info.bank) else { return };
        let (mut db, mut st, mut cutoff) = (0.0, 0.0, OPEN_HZ);
        for rule in &bank.params {
            let Some((_, x)) = play.params.iter().find(|(n, _)| *n == rule.name) else { continue };
            match rule.target {
                ParamTarget::Volume => db += rule.at(*x),
                ParamTarget::Pitch => st += rule.at(*x),
                ParamTarget::Layer(_) => {}
                ParamTarget::Filter => cutoff = cutoff.min(rule.at(*x).max(20.0)),
            }
        }
        audio.set_loop(loop_id, info.base_volume * play.volume * amp(db), info.base_pitch * play.pitch * ratio(st));
        audio.set_loop_shape(loop_id, play.occlusion.unwrap_or(info.base_occlusion), cutoff);
    }

    /// Move a loop that has a place.
    pub fn move_loop(&mut self, audio: &mut GoboAudio, loop_id: u64, point: Vec3) {
        audio.set_loop_at(loop_id, point);
    }

    /// Fade a loop out and forget it.
    pub fn stop_loop(&mut self, audio: &mut GoboAudio, loop_id: u64, fade: f32) {
        self.loops.remove(&loop_id);
        if let Some(tap) = &mut self.tap {
            tap.push(TapEvent::LoopStop { at: self.clock, id: loop_id, fade });
        }
        audio.stop_loop(loop_id, fade);
    }

    /// Time passes: the layers whose delay is over go to the engine.
    pub fn tick(&mut self, audio: &mut GoboAudio, dt: f32) {
        self.clock += dt;
        self.loops.retain(|id, _| audio.is_looping(*id));
        if self.pending.is_empty() {
            return;
        }
        let now = self.clock;
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending).into_iter().partition(|(at, _)| *at <= now);
        self.pending = wait;
        for (_, sound) in due {
            audio.play_sound(sound);
        }
    }

    /// The registry's own clock, seconds (what `tick` has added up).
    pub fn clock(&self) -> f32 {
        self.clock
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// The banks' problems and the files that are not in `has_file` (for `prism check` and the tests); empty when all is well.
    pub fn problems(&self, has_file: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut out = Vec::new();
        for bank in self.banks.values() {
            out.extend(bank.problems());
            for f in bank.files() {
                if !f.is_empty() && !has_file(f) {
                    out.push(format!("`{}`: the file `{f}` is not in the project", bank.id));
                }
            }
        }
        for rule in &self.impacts {
            for b in std::iter::once(&rule.bank).chain(rule.marks.iter().map(|(_, b)| b)) {
                if !self.banks.contains_key(b) {
                    out.push(format!("impact {} on {}: there is no bank `{b}`", rule.tool, rule.target));
                }
            }
        }
        for s in self.surfaces.values() {
            for b in s.banks() {
                if !self.banks.contains_key(b) {
                    out.push(format!("surface `{}`: there is no bank `{b}`", s.id));
                }
            }
            if s.step.is_empty() {
                out.push(format!("surface `{}` has no step bank", s.id));
            }
        }
        for f in self.footwear.values() {
            if !f.clink.is_empty() && !self.banks.contains_key(&f.clink) {
                out.push(format!("footwear `{}`: there is no bank `{}` for its clink", f.id, f.clink));
            }
        }
        for sp in self.spaces.values() {
            if !sp.floor.is_empty() && !self.surfaces.contains_key(&sp.floor) {
                out.push(format!("space `{}`: its floor `{}` is no surface", sp.id, sp.floor));
            }
        }
        let mut seen_ducks: Vec<&str> = Vec::new();
        for d in &self.mix.ducks {
            out.extend(d.problems());
            if !d.on.is_empty() && !self.banks.contains_key(&d.on) {
                out.push(format!("duck `{}`: there is no bank `{}` to start it", d.id, d.on));
            }
            if seen_ducks.contains(&d.id.as_str()) {
                out.push(format!("the duck `{}` is defined twice", d.id));
            }
            seen_ducks.push(&d.id);
        }
        for bank in self.banks.values() {
            if !bank.caption.text.is_empty() && (bank.caption.seconds <= 0.0 || bank.caption.range < 0.0) {
                out.push(format!("`{}`: the caption stays for seconds above 0 and its range cannot be negative", bank.id));
            }
        }
        for a in self.ambiences.values() {
            out.extend(a.problems());
            for place in &a.when.places {
                if !self.spaces.contains_key(place) {
                    out.push(format!("ambience `{}`: the place `{place}` is no space", a.id));
                }
            }
            for bed in &a.beds {
                match self.banks.get(&bed.bank) {
                    None => out.push(format!("ambience `{}`: there is no bank `{}` for its bed", a.id, bed.bank)),
                    Some(b) if !b.looping => out.push(format!("ambience `{}`: the bed `{}` is not a loop (`looping: true`)", a.id, bed.bank)),
                    Some(b) => {
                        for (param, fact) in &bed.drive {
                            if !b.params.iter().any(|p| p.name == *param) {
                                out.push(format!("ambience `{}`: the bed `{}` has no parameter `{param}` to drive", a.id, bed.bank));
                            }
                            if !SoundContext::KEYS.contains(&fact.as_str()) {
                                out.push(format!("ambience `{}`: `{fact}` is no fact of the context", a.id));
                            }
                        }
                    }
                }
            }
            for spot in &a.spots {
                match self.banks.get(&spot.bank) {
                    None => out.push(format!("ambience `{}`: there is no bank `{}` for its spot", a.id, spot.bank)),
                    Some(b) if b.looping => out.push(format!("ambience `{}`: the spot `{}` is a loop (a spot is a single sound)", a.id, spot.bank)),
                    Some(_) => {}
                }
            }
        }
        let mut claimed: BTreeMap<(&str, &str), &str> = BTreeMap::new();
        for s in self.spaces.values() {
            for z in &s.zones {
                if let Some(other) = claimed.insert(("zone", z), &s.id) {
                    out.push(format!("the zone `{z}` is in two spaces: `{other}` and `{}`", s.id));
                }
            }
            for b in &s.buildings {
                if let Some(other) = claimed.insert(("building", b), &s.id) {
                    out.push(format!("the building `{b}` is in two spaces: `{other}` and `{}`", s.id));
                }
            }
        }
        out
    }
}
