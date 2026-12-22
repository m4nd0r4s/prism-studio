//! The live board of the sound: what the mixer console of the Studio shows, from this process or from a running game.
//!
//! `read` writes the state of the engine into a plain [`SoundLive`] (the mix state, the buses, the meter of every group and channel, the
//! loudness, the voices, the facts of the `SoundContext`, the ducks, the music, the subtitles). In a game launched by the Studio the resource is
//! also kept up to date (`publish`) while the Studio asks for it (`wanted`), and the Studio reads it with BRP's `world.get_resources`; the
//! console's buttons write `command` (`"<n> <verb> <argument>"`, the verbs of [`crate::debug::run`]) and the game answers in `reply`. The meters
//! and the loudness analyser cost CPU (the analyser costs more than forty voices), so they run **only while `wanted` is set**.
use crate::{SoundBanks, SoundContext, debug};
use bevy::prelude::*;
use bevy_gobo::{Bus, Channel, GoboAudio, Group};

/// A level or a count of a channel or a group.
#[derive(Reflect, Clone, Debug, Default, PartialEq)]
pub struct LiveMeter {
    pub name: String,
    /// Peak, dB, left and right (-120 for silence).
    pub left: f32,
    pub right: f32,
    pub voices: u32,
    pub muted: bool,
    pub solo: bool,
}

/// A bus: its slider.
#[derive(Reflect, Clone, Debug, Default, PartialEq)]
pub struct LiveBus {
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

/// A sounding voice.
#[derive(Reflect, Clone, Debug, Default, PartialEq)]
pub struct LiveVoice {
    pub id: u64,
    pub bank: String,
    pub channel: String,
    pub priority: i32,
    /// Metres from the listener; negative: no place.
    pub distance: f32,
    /// 0 to 1.
    pub audible: f32,
}

/// A name and what it says.
#[derive(Reflect, Clone, Debug, Default, PartialEq)]
pub struct Pair {
    pub key: String,
    pub value: String,
}

/// The state of the engine, for the console.
#[derive(Resource, Reflect, Clone, Debug, Default, PartialEq)]
#[reflect(Resource, Default)]
pub struct SoundLive {
    /// The Studio is looking: keep the meters and the loudness analyser on and publish.
    pub wanted: bool,
    /// Moves every time the board is written.
    pub seq: u64,
    pub state: String,
    pub momentary_lufs: f32,
    pub short_term_lufs: f32,
    pub true_peak_db: f32,
    pub voices_now: u32,
    pub voices_most: u32,
    pub stolen: u64,
    pub dropped: u64,
    pub limited: u64,
    pub hrtf: bool,
    pub buses: Vec<LiveBus>,
    pub groups: Vec<LiveMeter>,
    pub channels: Vec<LiveMeter>,
    pub voices: Vec<LiveVoice>,
    pub context: Vec<Pair>,
    pub ducks: Vec<Pair>,
    pub music: String,
    pub subtitles: Vec<String>,
    /// What the Studio asks: `"<n> <verb> <argument>"`.
    pub command: String,
    /// The number of the last command run, and what it said.
    pub done: u64,
    pub reply: String,
}

fn db(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-120.0, 24.0) } else { -120.0 }
}

/// The board as the engine says it now. The command fields stay empty.
pub fn read(world: &World) -> SoundLive {
    let mut live = SoundLive::default();
    let Some(audio) = world.get_resource::<GoboAudio>() else { return live };
    let m = &audio.meters;
    live.state = audio.state_name().to_string();
    live.momentary_lufs = db(m.momentary_lufs);
    live.short_term_lufs = db(m.short_term_lufs);
    live.true_peak_db = db(m.true_peak_db);
    live.voices_now = audio.voices.len() as u32;
    live.voices_most = audio.stats.peak_voices as u32;
    live.stolen = audio.stats.stolen;
    live.dropped = audio.stats.dropped;
    live.limited = audio.stats.limited;
    live.hrtf = audio.listening().hrtf;
    live.buses = Bus::ALL.iter().map(|b| LiveBus { name: b.name().to_string(), volume: audio.volume(*b), muted: audio.is_muted(*b) }).collect();
    live.groups = Group::ALL
        .iter()
        .map(|g| {
            let [l, r] = m.group_peak_db[*g as usize];
            LiveMeter { name: g.name().to_string(), left: db(l), right: db(r), ..default() }
        })
        .collect();
    live.channels = Channel::ALL
        .iter()
        .map(|c| {
            let [l, r] = m.channel_peak_db[c.index()];
            LiveMeter {
                name: c.name().to_string(),
                left: db(l),
                right: db(r),
                voices: audio.voices.iter().filter(|v| v.channel == *c).count() as u32,
                muted: audio.channel_muted[c.index()],
                solo: audio.channel_solo == Some(*c),
            }
        })
        .collect();
    let banks = world.get_resource::<SoundBanks>();
    live.voices = audio
        .voices
        .iter()
        .rev()
        .take(24)
        .map(|v| {
            let rule = v.bank.as_deref().and_then(|b| banks.and_then(|k| k.bank(b.split('/').next().unwrap_or(b)))).and_then(|b| b.spatial.as_ref());
            LiveVoice {
                id: v.id,
                bank: v.bank.clone().unwrap_or_else(|| v.path.clone()),
                channel: v.channel.name().to_string(),
                priority: v.priority,
                distance: v.distance.unwrap_or(-1.0),
                audible: v.distance.map_or(1.0, |d| debug::audibility(d, rule)),
            }
        })
        .collect();
    if let Some(ctx) = world.get_resource::<SoundContext>() {
        live.context = SoundContext::KEYS.iter().map(|k| Pair { key: (*k).to_string(), value: format!("{}{}", ctx.get(k), if ctx.is_forced(k) { "*" } else { "" }) }).collect();
    }
    // every duck the project defines, with how far down it is now ("-" when it is not down)
    let down = audio.ducking();
    live.ducks = banks
        .map(|k| k.mix.ducks.iter().map(|d| d.id.clone()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .chain(down.iter().map(|(n, _)| n.clone()))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|n| Pair { value: down.iter().find(|(d, _)| *d == n).map_or("-".to_string(), |(_, l)| format!("{l:.2}")), key: n })
        .collect();
    if let Some(dir) = world.get_resource::<crate::MusicDirector>() {
        live.music = format!("{} {:.2}", if dir.state.is_empty() { "-" } else { &dir.state }, dir.tension);
    }
    if let Some(subs) = world.get_resource::<crate::Subtitles>() {
        live.subtitles = subs.lines.iter().map(|l| l.line()).collect();
    }
    live
}

/// Runs a console command (`"<verb> <argument>"`, or just the verb) and says what it did.
pub fn command(world: &mut World, text: &str) -> String {
    let text = text.trim();
    let (verb, arg) = text.split_once(' ').unwrap_or((text, ""));
    debug::run(world, verb, arg.trim())
}

/// In a game: keeps the resource up to date while the Studio looks, and runs what it asks.
pub fn publish(world: &mut World) {
    let Some(mut live) = world.remove_resource::<SoundLive>() else { return };
    let now = world.get_resource::<Time<Real>>().map_or(0.0, |t| t.elapsed_secs());
    let was_on = world.get_resource::<GoboAudio>().is_some_and(|a| a.loudness_is_on());
    if let Some(mut audio) = world.get_resource_mut::<GoboAudio>() {
        if live.wanted != was_on {
            audio.set_channel_meters(live.wanted);
            audio.set_loudness(live.wanted);
        }
    }
    // the Studio's command, once
    let n: u64 = live.command.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    if n != 0 && n != live.done {
        let said = match live.command.split_once(' ') {
            Some((_, rest)) => {
                world.insert_resource(live.clone());
                let said = command(world, rest);
                live = world.remove_resource::<SoundLive>().unwrap_or(live);
                said
            }
            None => String::new(),
        };
        live.done = n;
        live.reply = said;
    }
    let due = world.get_resource::<LastPublish>().is_none_or(|l| now - l.0 >= 0.1 || now < l.0);
    if live.wanted && due {
        let mut fresh = read(world);
        fresh.wanted = true;
        fresh.seq = live.seq + 1;
        fresh.command = live.command.clone();
        fresh.done = live.done;
        fresh.reply = live.reply.clone();
        live = fresh;
        world.insert_resource(LastPublish(now));
    }
    world.insert_resource(live);
}

#[derive(Resource)]
struct LastPublish(f32);
