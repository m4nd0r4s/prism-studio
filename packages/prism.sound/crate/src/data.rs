//! The data of sound: a bank, the mix, a space, a surface and an impact rule. Each is a file `data/sound/<name>.<kind>.data.ron`
//! (`type: "SoundBank"`, `"Mix"`, `"Space"`, `"Surface"`, `"ImpactRule"`) that the Studio edits in its Data view: the types are
//! reflected and registered, so it knows their fields and ranges.
//!
//! ```ron
//! (
//!     version: 1,
//!     type: "SoundBank",
//!     values: (
//!         id: "hit.flesh",
//!         channel: Impacts,
//!         variations: [(file: "audio/hit_flesh_1.wav"), (file: "audio/hit_flesh_2.wav"), (file: "audio/hit_flesh_3.wav")],
//!         avoid_last: 1,
//!         volume: 0.4,
//!         volume_db: (-1.5, 1.5),
//!         pitch_st: (-1.0, 1.0),
//!         spatial: Some((min: 2.0, max: 40.0)),
//!         layers: [(name: "crack", variations: [(file: "audio/crack_1.wav")], chance: 0.3, delay: 0.02)],
//!         params: [(name: "force", target: Volume, curve: [(0.0, -4.0), (1.0, 3.0)])],
//!     ),
//! )
//! ```
use bevy::prelude::*;
use bevy_gobo::{Bus, Channel, Group};
use serde::Deserialize;

/// The channels of the engine a bank can play on (the table of `05 Sistemas/Som` § Motor).
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Default)]
pub enum SoundChannel {
    /// Effects with no place, in front of the hero (the legacy `audio::play`).
    Sfx,
    /// Blows: a tool on a target.
    #[default]
    Impacts,
    /// Feet, cloth, armour.
    Steps,
    /// Creature voices.
    Voices,
    /// The trades' work sounds and loops (forge fire, saw).
    Craft,
    /// Long ambience beds.
    Beds,
    /// Single sounds scattered round the listener.
    Spots,
    /// The hero's own sounds (the candle, the heartbeat, a technique).
    Hero,
    /// Music tracks and layers.
    Music,
    /// Short musical phrases over the music.
    Stingers,
    /// Interface sounds.
    Interface,
}

impl SoundChannel {
    pub fn channel(self) -> Channel {
        match self {
            SoundChannel::Sfx => Channel::Sfx,
            SoundChannel::Impacts => Channel::Impacts,
            SoundChannel::Steps => Channel::Steps,
            SoundChannel::Voices => Channel::Voices,
            SoundChannel::Craft => Channel::Craft,
            SoundChannel::Beds => Channel::Beds,
            SoundChannel::Spots => Channel::Spots,
            SoundChannel::Hero => Channel::Hero,
            SoundChannel::Music => Channel::Music,
            SoundChannel::Stingers => Channel::Stingers,
            SoundChannel::Interface => Channel::Interface,
        }
    }
}

/// The groups of channels (a volume and a low-pass filter each).
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Default)]
pub enum SoundGroup {
    #[default]
    World,
    Hero,
    Interface,
    Music,
}

impl SoundGroup {
    pub fn group(self) -> Group {
        match self {
            SoundGroup::World => Group::World,
            SoundGroup::Hero => Group::Hero,
            SoundGroup::Interface => Group::Interface,
            SoundGroup::Music => Group::Music,
        }
    }
}

/// From where the sounds of a channel are judged (the engine's `Vantage`): the hero's ears, or a point `Camera(pull)` metres from them towards the camera (third person: a
/// footfall at the feet is as far as that point is, not a hand's breadth from the ears). The game's camera is orthographic and far off, so the point is held at `pull`.
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[reflect(Default)]
pub enum SoundView {
    #[default]
    Ears,
    Camera(f32),
}

impl SoundView {
    pub fn vantage(self) -> bevy_gobo::Vantage {
        match self {
            SoundView::Ears => bevy_gobo::Vantage::Ears,
            SoundView::Camera(pull) => bevy_gobo::Vantage::Camera(pull),
        }
    }
}

/// The volume sliders of the game (the engine's `Bus`).
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Default)]
pub enum SoundBus {
    #[default]
    Master,
    Sfx,
    Music,
    Ambience,
    Voices,
    Interface,
}

impl SoundBus {
    pub fn bus(self) -> Bus {
        match self {
            SoundBus::Master => Bus::Master,
            SoundBus::Sfx => Bus::Sfx,
            SoundBus::Music => Bus::Music,
            SoundBus::Ambience => Bus::Ambience,
            SoundBus::Voices => Bus::Voices,
            SoundBus::Interface => Bus::Interface,
        }
    }
}

/// One of the files a bank can play, and how often (weights are relative).
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Variation {
    /// A sound file of the project (`audio/hit_flesh_1.wav`).
    pub file: String,
    pub weight: f32,
    /// Added to the level of the bank when this variation plays (dB).
    pub gain_db: f32,
    /// Only while a parameter is in a range: `(name, from, to)`, `to` not included (a hammer blow of force 0.3 plays the light variation).
    pub when: Option<(String, f32, f32)>,
}

impl Default for Variation {
    fn default() -> Self {
        Variation { file: String::new(), weight: 1.0, gain_db: 0.0, when: None }
    }
}

/// How a sound fades with distance: the full volume up to `min`, 6 dB less for each doubling (times `rolloff`), nothing beyond `max`.
#[derive(Reflect, Deserialize, Clone, Copy, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct SpatialRule {
    /// Metres of full volume.
    pub min: f32,
    /// Metres of silence: the sound is not played from further away.
    pub max: f32,
    pub rolloff: f32,
    /// Read by the spaces (S3): how much of the highs a far source loses, 0 to 1.
    pub muffle: f32,
    /// Read by the spaces (S3): the sound is held back by walls between its place and the listener's.
    pub occlusion: bool,
}

impl Default for SpatialRule {
    fn default() -> Self {
        SpatialRule { min: 2.0, max: 40.0, rolloff: 1.0, muffle: 0.5, occlusion: true }
    }
}

/// What the bank says of its own voices.
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct VoiceRule {
    /// The most of this bank sounding at once (0: no limit).
    pub max: u32,
    /// The least seconds between two starts (0: none).
    pub min_interval: f32,
    /// More stays when the 48 voices are busy (`None`: the channel's own).
    pub priority: Option<i32>,
    /// When `max` is reached: `Oldest` lets the oldest voice of the bank go, `Drop` does not play the new one.
    pub steal: Steal,
}

#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Default)]
pub enum Steal {
    #[default]
    Oldest,
    Drop,
}

/// A sound played together with the main one: the body behind the blow, the tail after it. Each has its own delay, gain and chance.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Layer {
    pub name: String,
    pub variations: Vec<Variation>,
    /// Seconds after the main sound.
    pub delay: f32,
    /// Added to the level of the main sound (dB).
    pub gain_db: f32,
    /// A ratio on the pitch of the main sound.
    pub pitch: f32,
    /// The chance, 0 to 1, that the layer plays at all.
    pub chance: f32,
    /// The layer plays only when this parameter is given and above 0.5 (`cracked`, `weak`); empty: always.
    pub needs: String,
}

impl Default for Layer {
    fn default() -> Self {
        Layer { name: String::new(), variations: Vec::new(), delay: 0.0, gain_db: 0.0, pitch: 1.0, chance: 1.0, needs: String::new() }
    }
}

/// What a parameter moves.
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Default)]
pub enum ParamTarget {
    /// The level, the curve gives dB.
    #[default]
    Volume,
    /// The pitch, the curve gives semitones.
    Pitch,
    /// The level of one layer (its index in `layers`), the curve gives dB; -80 is off.
    Layer(u32),
    /// A low-pass filter on the voice, the curve gives the cut-off in Hz (rain that falls harder is brighter).
    Filter,
}

/// A number the game gives with a sound (`force`, `heat`) and what it does: a curve of `(value, result)` points joined by lines and held at the ends.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct ParamRule {
    pub name: String,
    pub target: ParamTarget,
    pub curve: Vec<(f32, f32)>,
}

impl ParamRule {
    /// The result of the curve at `x`.
    pub fn at(&self, x: f32) -> f32 {
        let (Some(first), Some(last)) = (self.curve.first(), self.curve.last()) else { return 0.0 };
        if x <= first.0 {
            return first.1;
        }
        if x >= last.0 {
            return last.1;
        }
        for pair in self.curve.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            if x <= x1 {
                return if x1 > x0 { y0 + (y1 - y0) * (x - x0) / (x1 - x0) } else { y1 };
            }
        }
        last.1
    }
}

/// One sound event: the files it can play, how they are drawn, where it goes, how many may sound.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct SoundBank {
    /// The name scripts use (`fight.swing`, `impact.body.metal`).
    pub id: String,
    pub channel: SoundChannel,
    pub variations: Vec<Variation>,
    /// Do not repeat the last this many variations (while there are others to pick).
    pub avoid_last: u32,
    /// The chance, 0 to 1, that the bank plays at all (a cry that comes half the time).
    pub chance: f32,
    /// The level of the sound, 1 is the file as it is.
    pub volume: f32,
    /// A level drawn at each play, in dB, between the two numbers.
    pub volume_db: (f32, f32),
    /// The speed of the file, 1 is as recorded (lower is deeper and longer).
    pub pitch: f32,
    /// A pitch drawn at each play, in semitones, between the two numbers.
    pub pitch_st: (f32, f32),
    /// The distance rule, for a bank that is heard in the world (`None`: the engine's own).
    pub spatial: Option<SpatialRule>,
    pub voices: VoiceRule,
    /// The sounds that go with the main one.
    pub layers: Vec<Layer>,
    pub params: Vec<ParamRule>,
    /// A loop: it plays until it is stopped and starts at a drawn place in the file.
    pub looping: bool,
    /// What it says to a player who cannot hear it (the subtitles of the important sounds); empty: nothing.
    pub caption: Caption,
    /// What it is, for the person who edits it.
    pub note: String,
}

impl Default for SoundBank {
    fn default() -> Self {
        SoundBank {
            id: String::new(),
            channel: SoundChannel::Impacts,
            variations: Vec::new(),
            avoid_last: 1,
            chance: 1.0,
            volume: 1.0,
            volume_db: (0.0, 0.0),
            pitch: 1.0,
            pitch_st: (0.0, 0.0),
            spatial: None,
            voices: VoiceRule::default(),
            layers: Vec::new(),
            params: Vec::new(),
            looping: false,
            caption: Caption::default(),
            note: String::new(),
        }
    }
}

impl SoundBank {
    /// Every sound file the bank names, layers included.
    pub fn files(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.variations.iter().map(|v| v.file.as_str()).collect();
        for l in &self.layers {
            out.extend(l.variations.iter().map(|v| v.file.as_str()));
        }
        out
    }

    /// What is wrong with the bank, in words (empty: it is sound).
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let id = &self.id;
        if id.is_empty() {
            p.push("a bank needs an id".to_string());
        }
        let list = |vars: &[Variation], what: &str, p: &mut Vec<String>| {
            if vars.iter().any(|v| v.file.is_empty()) {
                p.push(format!("`{id}`: {what} has a variation with no file"));
            }
            if vars.iter().any(|v| !v.weight.is_finite() || v.weight < 0.0) || (!vars.is_empty() && vars.iter().map(|v| v.weight).sum::<f32>() <= 0.0) {
                p.push(format!("`{id}`: {what} has weights that are negative or add up to nothing"));
            }
        };
        if self.variations.is_empty() && self.layers.is_empty() {
            p.push(format!("`{id}` plays nothing: no variations and no layers"));
        }
        list(&self.variations, "the bank", &mut p);
        for l in &self.layers {
            if l.variations.is_empty() {
                p.push(format!("`{id}`: layer `{}` has no variations", l.name));
            }
            list(&l.variations, &format!("layer `{}`", l.name), &mut p);
            if !(0.0..=1.0).contains(&l.chance) {
                p.push(format!("`{id}`: layer `{}` has a chance outside 0 to 1", l.name));
            }
            if l.delay < 0.0 || !l.delay.is_finite() {
                p.push(format!("`{id}`: layer `{}` has a negative delay", l.name));
            }
        }
        if !(0.0..=1.0).contains(&self.chance) {
            p.push(format!("`{id}`: the chance is outside 0 to 1"));
        }
        if !self.caption.text.is_empty() && (!self.caption.seconds.is_finite() || self.caption.seconds <= 0.0 || self.caption.range < 0.0) {
            p.push(format!("`{id}`: the caption must stay for more than 0 seconds, and its range cannot be negative"));
        }
        if !self.volume.is_finite() || self.volume < 0.0 {
            p.push(format!("`{id}`: the volume is negative"));
        }
        if self.pitch <= 0.0 || !self.pitch.is_finite() {
            p.push(format!("`{id}`: the pitch must be above 0"));
        }
        if self.volume_db.0 > self.volume_db.1 || self.pitch_st.0 > self.pitch_st.1 {
            p.push(format!("`{id}`: a random range goes from high to low"));
        }
        if let Some(s) = self.spatial
            && (s.min <= 0.0 || s.max <= s.min)
        {
            p.push(format!("`{id}`: the distances must be 0 < min < max"));
        }
        for rule in &self.params {
            if rule.curve.is_empty() || rule.curve.windows(2).any(|w| w[0].0 > w[1].0) {
                p.push(format!("`{id}`: parameter `{}` needs a curve whose values rise", rule.name));
            }
            if let ParamTarget::Layer(i) = rule.target
                && i as usize >= self.layers.len()
            {
                p.push(format!("`{id}`: parameter `{}` points at layer {i}, which is not there", rule.name));
            }
        }
        p
    }
}

/// The subtitle of a sound: the words, how long they stay, and how near the sound must be to be written at all.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Caption {
    /// What the line says (`Boar snorts`, `Heavy steps`). Empty: this sound is not captioned.
    pub text: String,
    /// Seconds the line stays.
    pub seconds: f32,
    /// Metres; further than this the sound is not written (0: the bank's own far distance, or without limit).
    pub range: f32,
}

impl Default for Caption {
    fn default() -> Self {
        Caption { text: String::new(), seconds: 3.0, range: 0.0 }
    }
}

/// A mix state: gains for channels and groups (dB), cut-offs for groups (Hz) and the echo return, as the engine's `MixState`.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct MixStateDef {
    pub name: String,
    pub channels: Vec<(SoundChannel, f32)>,
    /// A shift of every channel of the group, after the channels' own.
    pub groups: Vec<(SoundGroup, f32)>,
    pub cutoffs: Vec<(SoundGroup, f32)>,
    pub echo_db: f32,
}

/// A rule that lowers some channels for a moment (the engine's `DuckSpec`): a heavy blow on the hero takes the world down, a stinger takes the music down.
/// What starts it is a bank that plays (`on`), a channel that has a voice (`while_playing`), or a script (`sound::duck("<id>")`).
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct DuckRule {
    /// The name scripts and the debug panel use.
    pub id: String,
    /// The bank whose sound starts it (empty: only a script does).
    pub on: String,
    /// It stays down for as long as a voice plays on this channel (the stinger over the music).
    pub while_playing: Option<SoundChannel>,
    /// What goes down and by how much (dB, below 0).
    pub channels: Vec<(SoundChannel, f32)>,
    /// Seconds to go down, to stay down, and to come back.
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
    pub note: String,
}

impl Default for DuckRule {
    fn default() -> Self {
        DuckRule { id: String::new(), on: String::new(), while_playing: None, channels: Vec::new(), attack: 0.05, hold: 0.5, release: 0.6, note: String::new() }
    }
}

impl DuckRule {
    /// The engine's duck.
    pub fn spec(&self) -> bevy_gobo::DuckSpec {
        let mut spec = bevy_gobo::DuckSpec::new(self.attack, self.hold, self.release);
        for (c, db) in &self.channels {
            spec = spec.lower(c.channel(), *db);
        }
        if let Some(c) = self.while_playing {
            spec = spec.while_playing(c.channel());
        }
        spec
    }
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let id = &self.id;
        if id.is_empty() {
            p.push("a duck needs an id".to_string());
        }
        if self.channels.is_empty() {
            p.push(format!("duck `{id}` lowers nothing: no channels"));
        }
        if self.channels.iter().any(|(_, db)| *db >= 0.0 || *db < -60.0) {
            p.push(format!("duck `{id}`: a duck goes down by 0 to 60 dB"));
        }
        if self.attack < 0.0 || self.hold < 0.0 || self.release <= 0.0 || ![self.attack, self.hold, self.release].iter().all(|v| v.is_finite()) {
            p.push(format!("duck `{id}`: the times must be positive (release above 0)"));
        }
        p
    }
}

/// The mix of a game: its named states and what ducks what.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Mix {
    pub states: Vec<MixStateDef>,
    pub ducks: Vec<DuckRule>,
    /// How much of each world channel goes to the echo of the place (dB; below -80 is none). A close sound is sent little: the echo colours the place and does not make a room of it.
    pub sends: Vec<(SoundChannel, f32)>,
    /// A fixed gain for each channel (dB) on top of every state and duck: the balance of the game (effects up, music down), so that no state repeats it.
    pub trims: Vec<(SoundChannel, f32)>,
    /// From where each channel with a place is judged (the default is the ears). The steps are heard from the camera.
    pub views: Vec<(SoundChannel, SoundView)>,
    /// What a sound that asks for the ears (`Play::view(SoundView::Ears)`: a bench places its blows for the ears) loses on a channel the mix hears from the camera (dB, negative): the trim of that channel was set
    /// for the far point, and a bench blow is not that far.
    pub near_db: f32,
    /// The volume of each bus a new player starts with (the sliders show these), and the version of the choice: a player saved at the old default (full) under an older
    /// version takes the new default, one who moved a slider keeps theirs.
    pub bus_defaults: Vec<(SoundBus, f32)>,
    pub defaults_version: u32,
    /// What the mix is measured against (`tests/sound_room.rs`).
    pub targets: MixTargets,
}

/// The loudness targets of the mix, in LUFS (BS.1770, integrated over a scene of about 18 s) at the default volumes, and how far a measure may be from them.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct MixTargets {
    /// The fight scene: blows, steps and the swing.
    pub fight_sfx_lufs: f32,
    pub fight_music_lufs: f32,
    pub fight_ambience_lufs: f32,
    pub fight_voices_lufs: f32,
    /// The walk scene: steps and a bird, the bed, the music when it plays.
    pub walk_ambience_lufs: f32,
    pub walk_music_lufs: f32,
    /// How far a measure may be from its target (LU).
    pub tolerance_lu: f32,
    /// The music is at least this far under the effects (LU), in a fight and in a walk.
    pub music_below_sfx_lu: f32,
    /// The steps (alone) are at least this far under the blows (alone), heard where the game hears them (LU).
    pub steps_under_blows_lu: f32,
}

impl Default for MixTargets {
    fn default() -> Self {
        MixTargets {
            fight_sfx_lufs: -27.0,
            fight_music_lufs: -30.0,
            fight_ambience_lufs: -36.0,
            fight_voices_lufs: -30.0,
            walk_ambience_lufs: -31.0,
            walk_music_lufs: -30.0,
            tolerance_lu: 2.5,
            music_below_sfx_lu: 4.0,
            steps_under_blows_lu: 6.0,
        }
    }
}

/// The echo of a kind of place.
#[derive(Reflect, Deserialize, Clone, Copy, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Echo {
    /// 0 a small room, 1 a cave.
    pub room_size: f32,
    /// 0 dark, 1 bright.
    pub damping: f32,
    pub width: f32,
    pub level_db: f32,
}

impl Default for Echo {
    fn default() -> Self {
        Echo { room_size: 0.1, damping: 0.8, width: 1.0, level_db: -80.0 }
    }
}

/// A kind of place: its echo, how what comes from outside is held back, how much of the outside ambience gets in.
/// The place of the hero is the space of the building or the tunnel it stands in, or else the open space of the zone it walks in.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Space {
    pub id: String,
    pub echo: Echo,
    /// Walls and a roof: what is outside loses `outside_db` and the highs above `outside_cutoff_hz`, and what is in here is held back from outside the same way.
    pub enclosed: bool,
    /// What comes from another space loses this much (dB).
    pub outside_db: f32,
    /// ... and its highs above this many Hz.
    pub outside_cutoff_hz: f32,
    /// How much of the ambience of outside comes in, 0 to 1.
    pub ambience_in: f32,
    /// The most the echo may add to a sound of this place, as dB under the dry sound (measured by `tests/sound_room.rs`): open places are nearly dry, a small room is short.
    pub wet_max_db: f32,
    /// The map zones (`clearings`, `swamp`, `city`...) whose open air is this space.
    pub zones: Vec<String>,
    /// The kinds of building (`smithy`, `tavern`; `home` for the plain houses) whose inside is this space.
    pub buildings: Vec<String>,
    /// The ground under the feet in this place (a `Surface` id): what the steps sound like there, unless the painted map says otherwise (water, mud, a trail).
    pub floor: String,
    pub note: String,
}

impl Default for Space {
    fn default() -> Self {
        Space {
            id: String::new(),
            echo: Echo::default(),
            enclosed: false,
            outside_db: 0.0,
            outside_cutoff_hz: 20_000.0,
            ambience_in: 1.0,
            wet_max_db: -34.0,
            zones: Vec::new(),
            buildings: Vec::new(),
            floor: String::new(),
            note: String::new(),
        }
    }
}

/// When an ambience is on: every condition that is given has to hold.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Condition {
    /// Any of these map zones (empty: any).
    pub zones: Vec<String>,
    /// Any of these difficulty rings, 0 for the first (empty: any, even outside the rings).
    pub rings: Vec<i32>,
    /// Any of these spaces the hero stands in (empty: any; it is an ambience of the outside, which a closed space holds back).
    pub places: Vec<String>,
    /// It rains (`Some(true)`), it does not (`Some(false)`).
    pub raining: Option<bool>,
    /// The hours of the world, from and to (to the next day when `from` is above `to`).
    pub hours: Option<(f32, f32)>,
    /// Only while the danger is at most this (the quiet that comes before a fight).
    pub danger_below: Option<f32>,
    /// Only while what is left of the hero's candle is below this (the flame that falters, the heart that is heard).
    pub candle_below: Option<f32>,
}

/// A long loop of an ambience.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Bed {
    /// A looping bank.
    pub bank: String,
    pub gain_db: f32,
    /// Added to the level by difficulty ring (index 0 is the first ring); the last holds for the rings beyond.
    pub ring_db: Vec<f32>,
    /// `(parameter of the bank, fact of the context)`: the bank reads `rain`, `danger`, `wet`, `depth`... as its own parameters.
    pub drive: Vec<(String, String)>,
    /// What it loses at full danger (dB, 0 or less): the world gives room to the fight.
    pub danger_db: f32,
}

impl Default for Bed {
    fn default() -> Self {
        Bed { bank: String::new(), gain_db: 0.0, ring_db: Vec::new(), drive: Vec::new(), danger_db: 0.0 }
    }
}

/// A sound that happens now and then round the listener (a bird, a creaking tree, a drop).
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Spot {
    pub bank: String,
    /// Seconds between two, drawn between the two numbers.
    pub every: (f32, f32),
    /// How far from the listener, in metres.
    pub distance: (f32, f32),
    /// How high above the ground, in metres.
    pub height: (f32, f32),
    pub chance: f32,
    pub gain_db: f32,
    /// How many of them happen in each ring, as a share of the zone's own (index 0 is the first ring; 0 is none): the silence that warns.
    pub ring_scale: Vec<f32>,
    /// It does not happen while the danger is above this (birds that fall silent when something comes): 1 or more is never.
    pub silent_above: f32,
}

impl Default for Spot {
    fn default() -> Self {
        Spot { bank: String::new(), every: (8.0, 20.0), distance: (6.0, 25.0), height: (0.0, 0.0), chance: 1.0, gain_db: 0.0, ring_scale: Vec::new(), silent_above: 1.0 }
    }
}

/// What a zone, a weather or an hour sounds like: long beds and single sounds scattered round the listener. All the ambiences whose condition holds sound together.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Ambience {
    pub id: String,
    pub when: Condition,
    pub beds: Vec<Bed>,
    pub spots: Vec<Spot>,
    /// Seconds to fade a bed in, and out when the condition stops holding.
    pub fade_in: f32,
    pub fade_out: f32,
    /// The hero's own sound (the flame of the candle, the heart): the walls of a place never hold it back.
    pub own: bool,
    pub note: String,
}

impl Ambience {
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let id = &self.id;
        if id.is_empty() {
            p.push("an ambience needs an id".to_string());
        }
        if self.beds.is_empty() && self.spots.is_empty() {
            p.push(format!("`{id}` sounds of nothing: no beds and no spots"));
        }
        for b in &self.beds {
            if b.bank.is_empty() {
                p.push(format!("`{id}`: a bed has no bank"));
            }
        }
        for s in &self.spots {
            if s.bank.is_empty() {
                p.push(format!("`{id}`: a spot has no bank"));
            }
            if s.every.0 <= 0.0 || s.every.0 > s.every.1 {
                p.push(format!("`{id}`: the time between spots of `{}` must be 0 < from <= to", s.bank));
            }
            if s.distance.0 < 0.0 || s.distance.0 > s.distance.1 {
                p.push(format!("`{id}`: the distance of `{}` goes from far to near", s.bank));
            }
            if !(0.0..=1.0).contains(&s.chance) {
                p.push(format!("`{id}`: the chance of `{}` is outside 0 to 1", s.bank));
            }
        }
        p
    }
}

/// A kind of ground: the banks of a step, a run, a landing and a drag (a slide, a roll), the wet versions, and the matter it is. The step director reads it.
///
/// A bank of a ground reads the numbers `pace` (how fast, 0 to 1), `weight` (how heavy the body and what it carries, 0 to 1), `hard` (the sole, 0 soft to 1 hard)
/// and `muffled` (0 to 1): the curves are in the bank, so that each ground decides how its steps change with them.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Surface {
    pub id: String,
    /// The material of `prism.materials` this ground is (stone, oak, clay, sand, compost).
    pub matter: String,
    /// The bank of a step at walking pace.
    pub step: String,
    /// The bank of a step at a run (empty: `step`).
    pub run: String,
    /// The bank of a slide or a roll over it.
    pub drag: String,
    /// The bank of a landing (a jump, a roll that ends, a fall).
    pub land: String,
    /// The banks used instead of the others when the ground is wet (empty: the dry ones).
    pub wet_step: String,
    pub wet_run: String,
    pub wet_land: String,
    /// The feature of the painted map that makes the ground this one (`water`, `mud`, `trail`), whatever the place says. Empty: only a place's `floor` names it.
    pub feature: String,
    /// How far a step on it carries, 0 almost nothing (moss) to 1 as much as can be (gravel, a plank floor): the number the game reads as noise.
    pub noise: f32,
    pub note: String,
}

impl Default for Surface {
    fn default() -> Self {
        Surface {
            id: String::new(),
            matter: String::new(),
            step: String::new(),
            run: String::new(),
            drag: String::new(),
            land: String::new(),
            wet_step: String::new(),
            wet_run: String::new(),
            wet_land: String::new(),
            feature: String::new(),
            noise: 1.0,
            note: String::new(),
        }
    }
}

impl Surface {
    /// The banks of this ground a bank list has to hold.
    pub fn banks(&self) -> impl Iterator<Item = &str> {
        [&self.step, &self.run, &self.drag, &self.land, &self.wet_step, &self.wet_run, &self.wet_land].into_iter().map(String::as_str).filter(|b| !b.is_empty())
    }
}

/// What is on the feet. The `sole` the game tells the step director is the id (or the `matter`) of one of these; it changes every step of the hero or the person.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Footwear {
    pub id: String,
    /// The material of the item that is this footwear (`leather`, `oak`, `iron`, `felt`, `reed`); empty: the id.
    pub matter: String,
    /// 0 a soft sole, 1 a hard one: the ground's banks read it as `hard` (a hard sole is brighter and a little higher).
    pub hard: f32,
    /// How much louder (or softer) every step is, in dB.
    pub gain_db: f32,
    /// How much of the highs the sole takes away, 0 to 1 (felt, rush, bare skin): the banks read it as `muffled`.
    pub muffle: f32,
    /// How quiet the step is, 0 as any other to 1 almost nothing: it lowers the level and the noise number.
    pub quiet: f32,
    /// A bank played on top of every step (iron nails on stone). Empty: none.
    pub clink: String,
    pub note: String,
}

impl Default for Footwear {
    fn default() -> Self {
        Footwear { id: String::new(), matter: String::new(), hard: 0.5, gain_db: 0.0, muffle: 0.0, quiet: 0.0, clink: String::new(), note: String::new() }
    }
}

impl Footwear {
    /// The item material this footwear answers to.
    pub fn matter(&self) -> &str {
        if self.matter.is_empty() { &self.id } else { &self.matter }
    }
}

/// Which banks play for a tool on a target: the body of the blow, and the marks that add a layer (`weak`, `crit`, `heavy`, `wrong`).
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct ImpactRule {
    /// The class of the tool (`iron`, `wood`, `fist`) or `any`.
    pub tool: String,
    /// The class of the target (`flesh`, `hide`, `shell`, `wood`...).
    pub target: String,
    /// The bank of the blow.
    pub bank: String,
    /// `(mark, bank)`: a bank that plays on top when the blow has that mark.
    pub marks: Vec<(String, String)>,
    pub note: String,
}

// ---- music ------------------------------------------------------------------------------------------------------------------------

/// The channel a piece of music plays on.
#[derive(Reflect, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Default)]
pub enum MusicChannel {
    /// The music of the game (priority 8).
    #[default]
    Music,
    /// A short phrase over the music, which it ducks (priority 10).
    Stingers,
    /// The hero's own: the mix states of a fall do not hold it back.
    Hero,
}

impl MusicChannel {
    pub fn channel(self) -> Channel {
        match self {
            MusicChannel::Music => Channel::Music,
            MusicChannel::Stingers => Channel::Stingers,
            MusicChannel::Hero => Channel::Hero,
        }
    }
}

/// One layer of a piece: a file of the same length and tempo as the others, which is streamed (`.stem.ogg`).
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Stem {
    pub id: String,
    /// An OGG of the assets (`audio/music/<piece>_<stem>.stem.ogg`).
    pub file: String,
}

/// When a stem is heard, by the tension (0 to 1): silent below `from`, all the way in at `full`, until `until`, where it goes out again.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct MusicLayer {
    pub stem: String,
    pub from: f32,
    pub full: f32,
    pub until: f32,
    /// Where it goes out, how wide the going out is (tension units).
    pub out_width: f32,
    pub db: f32,
    /// Seconds a change of this layer takes.
    pub fade: f32,
}

impl Default for MusicLayer {
    fn default() -> Self {
        MusicLayer { stem: String::new(), from: 0.0, full: 0.0, until: 9.0, out_width: 0.12, db: 0.0, fade: 2.5 }
    }
}

impl MusicLayer {
    /// How much of the stem is heard (0 to 1) at this tension.
    pub fn gain(&self, tension: f32) -> f32 {
        let up = if self.full <= self.from { f32::from(u8::from(tension >= self.from)) } else { ((tension - self.from) / (self.full - self.from)).clamp(0.0, 1.0) };
        let down = if self.until >= 9.0 { 1.0 } else { ((self.until + self.out_width - tension) / self.out_width.max(0.001)).clamp(0.0, 1.0) };
        up * down
    }
}

/// A piece of music (or a stinger): its layers, its bars and what it does when it ends. The files are baked by `vault/_ferramentas/som/musica.js`
/// from the bard's generator, or written by a composer who gives layers of one length.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Music {
    pub id: String,
    pub stems: Vec<Stem>,
    /// Seconds of every stem.
    pub length: f32,
    /// The start of each bar, in seconds from the start: a change of piece waits for the next one.
    pub bars: Vec<f32>,
    /// It goes round when it ends (a loop); else it plays once.
    pub loops: bool,
    /// The layers by tension; a stem that no layer names is always heard.
    pub layers: Vec<MusicLayer>,
    pub channel: MusicChannel,
    /// Level of the whole piece, dB.
    pub db: f32,
    pub note: String,
}

impl Default for Music {
    fn default() -> Self {
        Music { id: String::new(), stems: Vec::new(), length: 0.0, bars: Vec::new(), loops: false, layers: Vec::new(), channel: MusicChannel::Music, db: 0.0, note: String::new() }
    }
}

impl Music {
    /// The layer of a stem, if it has one.
    pub fn layer(&self, stem: &str) -> Option<&MusicLayer> {
        self.layers.iter().find(|l| l.stem == stem)
    }

    /// Seconds from `at` (a place in the piece) to the next bar; the end of the piece counts as a bar.
    pub fn to_next_bar(&self, at: f32) -> f32 {
        let at = if self.length > 0.0 { at.rem_euclid(self.length) } else { at };
        match self.bars.iter().find(|b| **b > at + 0.02) {
            Some(b) => b - at,
            None => (self.length - at).max(0.0),
        }
    }

    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let id = &self.id;
        if id.is_empty() {
            p.push("a piece of music needs an id".to_string());
        }
        if self.stems.is_empty() {
            p.push(format!("`{id}` has no stems"));
        }
        if self.length <= 0.0 {
            p.push(format!("`{id}` has no length"));
        }
        if self.bars.windows(2).any(|w| w[0] >= w[1]) || self.bars.iter().any(|b| *b < 0.0 || *b >= self.length.max(0.001)) {
            p.push(format!("`{id}`: the bars must grow and stay inside the length"));
        }
        for (i, s) in self.stems.iter().enumerate() {
            if s.id.is_empty() || s.file.is_empty() {
                p.push(format!("`{id}`: a stem needs an id and a file"));
            }
            if self.stems[..i].iter().any(|o| o.id == s.id) {
                p.push(format!("`{id}`: the stem `{}` is twice", s.id));
            }
        }
        for l in &self.layers {
            if !self.stems.iter().any(|s| s.id == l.stem) {
                p.push(format!("`{id}`: the layer names the stem `{}`, which is not there", l.stem));
            }
            if l.fade < 0.0 || l.from < 0.0 || l.full < l.from {
                p.push(format!("`{id}`: the layer of `{}` goes from low to high tension and has no negative fade", l.stem));
            }
        }
        p
    }
}

/// When a state of the score holds: every condition given has to hold.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Hold {
    /// Any of these zones of the map (empty: any).
    pub zones: Vec<String>,
    /// Any of these places (the `place` of the context: an enclosed space or the open space of the zone).
    pub places: Vec<String>,
    /// Hunted, 0 to 1: how near the nearest foe that is after the hero is.
    pub hunted_above: Option<f32>,
    pub hunted_below: Option<f32>,
    /// The tension, 0 to 1 (§ `Tension`).
    pub tension_above: Option<f32>,
    pub tension_below: Option<f32>,
    pub candle_below: Option<f32>,
    /// Cues that are on (the game turns them on and off: `sound::music_cue`).
    pub cues: Vec<String>,
    /// Cues that are off.
    pub not_cues: Vec<String>,
}

impl Hold {
    /// Does it say nothing?
    pub fn is_empty(&self) -> bool {
        *self == Hold::default()
    }
}

/// What makes the tension (0 calm to 1 the worst): the hunter near, the creatures about, the flame that is low, a stinger's jolt.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Tension {
    /// Times the `hunted` fact.
    pub hunted: f32,
    /// Times the `danger` fact (any creature about, awake or not).
    pub danger: f32,
    /// Below this much candle (0 to 1) the flame makes tension: `candle_edge` at the line, `candle_out` at zero.
    pub candle_below: f32,
    pub candle_edge: f32,
    pub candle_out: f32,
    /// Seconds to go up and to come down.
    pub rise: f32,
    pub fall: f32,
    /// Seconds a stinger's jolt takes to die away.
    pub jolt_seconds: f32,
}

impl Default for Tension {
    fn default() -> Self {
        Tension { hunted: 1.0, danger: 0.35, candle_below: 0.2, candle_edge: 0.35, candle_out: 1.0, rise: 1.5, fall: 8.0, jolt_seconds: 6.0 }
    }
}

/// One state of the score: which piece plays when its `when` holds. The first state of the list that holds wins; the one that plays stays while its `stay` holds
/// (the `when`, when `stay` says nothing) unless one before it holds.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct MusicState {
    pub id: String,
    /// The piece (`Music`); empty: silence.
    pub piece: String,
    pub when: Hold,
    pub stay: Hold,
    /// Only another state's `next` brings it in.
    pub only_next: bool,
    /// Seconds of the crossfade into this state, and whether it begins on the next bar of what plays.
    pub fade: f32,
    pub on_bar: bool,
    /// The most it waits for the bar before it goes anyway.
    pub max_wait: f32,
    /// Seconds before it starts after it was called for (and it does not start if it no longer holds).
    pub delay: f32,
    /// Seconds it stays at least once it plays.
    pub hold: f32,
    /// How many times a looping piece goes round before the state is over (0: until it stops holding).
    pub plays: u32,
    /// The quiet after the piece is done (from, to; drawn): the state can not come back before it, any other can.
    pub silence: (f32, f32),
    /// The state that follows when this one stops holding (a fight is followed by its after).
    pub next: String,
    pub db: f32,
    pub note: String,
}

impl Default for MusicState {
    fn default() -> Self {
        MusicState {
            id: String::new(),
            piece: String::new(),
            when: Hold::default(),
            stay: Hold::default(),
            only_next: false,
            fade: 3.0,
            on_bar: true,
            max_wait: 4.0,
            delay: 0.0,
            hold: 0.0,
            plays: 0,
            silence: (0.0, 0.0),
            next: String::new(),
            db: 0.0,
            note: String::new(),
        }
    }
}

/// A stinger: a short phrase over the music (it ducks it, § mix) that also jolts the tension.
#[derive(Reflect, Deserialize, Clone, Debug, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Stinger {
    /// What the game calls it (`sound::stinger("place")`).
    pub id: String,
    /// The piece (`Music`, one stem, no loop).
    pub piece: String,
    /// Tension added for `Tension.jolt_seconds`.
    pub jolt: f32,
    /// Seconds before the same stinger can play again.
    pub cooldown: f32,
    /// When several are asked for in one frame (an order delivered that makes a masterpiece and a rank), the highest plays and the others are dropped; while one sounds,
    /// only a higher one plays over it.
    pub priority: i32,
    pub db: f32,
}

impl Default for Stinger {
    fn default() -> Self {
        Stinger { id: String::new(), piece: String::new(), jolt: 0.0, cooldown: 6.0, priority: 0, db: 0.0 }
    }
}

/// What the music of a region does: how tension is made, the states and the stingers.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct Score {
    pub id: String,
    pub tension: Tension,
    pub states: Vec<MusicState>,
    pub stingers: Vec<Stinger>,
    pub note: String,
}

impl Score {
    pub fn state(&self, id: &str) -> Option<&MusicState> {
        self.states.iter().find(|s| s.id == id)
    }

    pub fn stinger(&self, id: &str) -> Option<&Stinger> {
        self.stingers.iter().find(|s| s.id == id)
    }

    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        let id = &self.id;
        if id.is_empty() {
            p.push("a score needs an id".to_string());
        }
        for (i, s) in self.states.iter().enumerate() {
            if s.id.is_empty() {
                p.push(format!("`{id}`: a state needs an id"));
            }
            if self.states[..i].iter().any(|o| o.id == s.id) {
                p.push(format!("`{id}`: the state `{}` is twice", s.id));
            }
            if !s.next.is_empty() && self.state(&s.next).is_none() {
                p.push(format!("`{id}`: the state `{}` goes on to `{}`, which is not there", s.id, s.next));
            }
            if s.silence.0 < 0.0 || s.silence.0 > s.silence.1 {
                p.push(format!("`{id}`: the silence of `{}` goes from less to more", s.id));
            }
            if s.when.is_empty() && !s.only_next {
                p.push(format!("`{id}`: the state `{}` has no `when` and is not `only_next`: it would always hold", s.id));
            }
        }
        p
    }
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File<T> {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: T,
}

/// Reads the text of a `.data.ron` of the type `kind`.
pub fn read<T: for<'de> Deserialize<'de>>(text: &str, kind: &str) -> Result<T, String> {
    let file: File<T> = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != kind {
        return Err(format!("its type is `{}`, not `{kind}`", file.r#type));
    }
    Ok(file.values)
}

pub fn read_bank(text: &str) -> Result<SoundBank, String> {
    let bank: SoundBank = read(text, "SoundBank")?;
    match bank.problems().first() {
        Some(p) => Err(p.clone()),
        None => Ok(bank),
    }
}

pub fn read_mix(text: &str) -> Result<Mix, String> {
    read(text, "Mix")
}

pub fn read_space(text: &str) -> Result<Space, String> {
    let space: Space = read(text, "Space")?;
    if space.id.is_empty() { Err("a space needs an id".into()) } else { Ok(space) }
}

pub fn read_ambience(text: &str) -> Result<Ambience, String> {
    let a: Ambience = read(text, "Ambience")?;
    match a.problems().first() {
        Some(p) => Err(p.clone()),
        None => Ok(a),
    }
}

pub fn read_music(text: &str) -> Result<Music, String> {
    let m: Music = read(text, "Music")?;
    match m.problems().first() {
        Some(p) => Err(p.clone()),
        None => Ok(m),
    }
}

pub fn read_score(text: &str) -> Result<Score, String> {
    let s: Score = read(text, "Score")?;
    match s.problems().first() {
        Some(p) => Err(p.clone()),
        None => Ok(s),
    }
}

pub fn read_surface(text: &str) -> Result<Surface, String> {
    let surface: Surface = read(text, "Surface")?;
    if surface.id.is_empty() { Err("a surface needs an id".into()) } else { Ok(surface) }
}

pub fn read_footwear(text: &str) -> Result<Footwear, String> {
    let f: Footwear = read(text, "Footwear")?;
    if f.id.is_empty() {
        Err("a footwear needs an id".into())
    } else if !(0.0..=1.0).contains(&f.quiet) || !(0.0..=1.0).contains(&f.muffle) || !(0.0..=1.0).contains(&f.hard) {
        Err(format!("`{}`: hard, muffle and quiet go from 0 to 1", f.id))
    } else {
        Ok(f)
    }
}

pub fn read_impact(text: &str) -> Result<ImpactRule, String> {
    let rule: ImpactRule = read(text, "ImpactRule")?;
    if rule.target.is_empty() || rule.bank.is_empty() { Err("an impact rule needs a target and a bank".into()) } else { Ok(rule) }
}
