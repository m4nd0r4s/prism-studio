//! The ambience director: one system that reads the [`SoundContext`] (zone, ring, place, rain, hour, danger) and keeps the sound of the world going.
//!
//! * **Place:** the space the ears are in is the enclosed `space` the game tells (a forge, the mine) or else the open space of the zone. When it changes the echo
//!   moves to the new place's over 0.6 s, and the walls of the [`SpaceField`] are told where the ears are.
//! * **Beds:** every `Ambience` whose condition holds keeps its beds looping, faded in and out, at the level of its ring; the ambience of the outside (one with no `places`)
//!   is held back by the walls of an enclosed place and lets in only what `ambience_in` says.
//! * **Spots:** single sounds (a bird, a drop) drawn round the listener, at a pace and a number that depend on the ring: the further out, the fewer birds.
//! * **Emitters:** [`SoundEmitter`] entities (the forge's fire, a fountain, a tavern door) loop in the world while the hero is near enough to hear them, on the hours they are on.
//! * **Rain:** `rain` is `raining` eased in and out, so that it starts as a patter and not as a switch.
use crate::bank::{Play, SoundBanks};
use crate::context::SoundContext;
use crate::data::{Ambience, Condition};
use crate::space::{SoundVolume, SpaceField};
use bevy::prelude::*;
use bevy_gobo::{EchoSettings, GoboAudio, Occlusion};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// A sound that comes from a fixed spot of the world (the entity's place) and plays in a loop while the hero is within earshot of it.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SoundEmitter {
    /// A looping bank.
    pub bank: String,
    /// The hours it is on (`None`: always).
    pub hours: Option<(f32, f32)>,
    pub gain_db: f32,
}

impl SoundEmitter {
    pub fn new(bank: &str) -> SoundEmitter {
        SoundEmitter { bank: bank.to_string(), hours: None, gain_db: 0.0 }
    }
    pub fn hours(mut self, from: f32, to: f32) -> SoundEmitter {
        self.hours = Some((from, to));
        self
    }
}

/// How high the ears are above the ground (the spots take the ground from it).
const EARS_HEIGHT: f32 = 1.6;
/// The most emitters heard at once.
const MAX_EMITTERS: usize = 4;
/// Seconds a rain takes to come up and to go away.
const RAIN_UP: f32 = 8.0;
const RAIN_DOWN: f32 = 14.0;

fn amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Is the hour in the span (a span that goes past midnight is from the first number to 24 and from 0 to the second)?
pub fn hour_in(hour: f32, (from, to): (f32, f32)) -> bool {
    if from <= to { hour >= from && hour < to } else { hour >= from || hour < to }
}

/// Does the condition hold for the context?
pub fn holds(c: &Condition, ctx: &SoundContext) -> bool {
    (c.zones.is_empty() || c.zones.contains(&ctx.zone))
        && (c.rings.is_empty() || c.rings.contains(&ctx.ring))
        && (c.places.is_empty() || c.places.contains(&ctx.place))
        && c.raining.is_none_or(|r| r == (ctx.rain > 0.05))
        && c.hours.is_none_or(|h| hour_in(ctx.hour, h))
        && c.danger_below.is_none_or(|d| ctx.danger <= d)
        && c.candle_below.is_none_or(|c0| ctx.candle < c0)
}

/// The share of the ring: the number at the ring's place, the last one for the rings beyond, 1 when there is none or the hero is outside the rings.
fn by_ring(list: &[f32], ring: i32) -> f32 {
    if list.is_empty() || ring < 0 {
        return 1.0;
    }
    list[(ring as usize).min(list.len() - 1)]
}

#[derive(Debug)]
struct Run {
    loop_id: u64,
    bank: String,
    level: f32,
    wanted: bool,
    gain_db: f32,
    ring_db: Vec<f32>,
    drive: Vec<(String, String)>,
    danger_db: f32,
    outside: bool,
    fade_in: f32,
    fade_out: f32,
    /// An emitter: the engine asks the walls for it, the director does not hold it back.
    emitter: bool,
    /// The level the loop was last given, in dB, with what the walls take off (for the report).
    heard_db: f32,
}

/// What the director has going, for the debug dump and the tests.
#[derive(Resource, Default)]
pub struct AmbienceDirector {
    runs: BTreeMap<String, Run>,
    spots: HashMap<String, f32>,
    echo_for: Option<String>,
    spaces_seen: usize,
    since_volumes: f32,
    volumes_seen: usize,
    occluder_given: bool,
    /// How many spots played, by bank (the tests read it).
    pub spot_plays: BTreeMap<String, u32>,
}

impl AmbienceDirector {
    /// One line for each bed or emitter that sounds: what, the loop, how far it has faded in and its level.
    pub fn report(&self) -> Vec<String> {
        self.runs
            .iter()
            .map(|(k, r)| format!("{k} bank={} loop={} level={:.2} heard={:.1}dB{}", r.bank, r.loop_id, r.level, r.heard_db, if r.wanted { "" } else { " (fading out)" }))
            .collect()
    }

    /// The beds that are on now (`ambience/index`), not counting those fading out.
    pub fn beds_on(&self) -> Vec<String> {
        self.runs.iter().filter(|(_, r)| r.wanted && !r.emitter).map(|(k, _)| k.clone()).collect()
    }

    pub fn emitters_on(&self) -> usize {
        self.runs.values().filter(|r| r.wanted && r.emitter).count()
    }

    /// The level (0 to 1) a bed has faded to, if it is going.
    pub fn level_of(&self, key: &str) -> Option<f32> {
        self.runs.get(key).map(|r| r.level)
    }
}

fn echo_of(banks: &SoundBanks, place: &str) -> EchoSettings {
    banks.spaces.get(place).map_or(EchoSettings::OPEN, |s| EchoSettings { room_size: s.echo.room_size, damping: s.echo.damping, width: s.echo.width, level_db: s.echo.level_db })
}

/// The place of the ears: the enclosed `space` the game tells, else the open space of the zone (empty when no space claims it).
pub fn place_of(banks: &SoundBanks, ctx: &SoundContext) -> String {
    if !ctx.space.is_empty() {
        return ctx.space.clone();
    }
    banks.spaces.values().find(|s| s.zones.iter().any(|z| *z == ctx.zone)).map(|s| s.id.clone()).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
pub fn direct(
    time: Res<Time<Real>>,
    mut dir: ResMut<AmbienceDirector>,
    mut ctx: ResMut<SoundContext>,
    mut banks: ResMut<SoundBanks>,
    mut audio: ResMut<GoboAudio>,
    field: Res<SpaceField>,
    volumes: Query<(&SoundVolume, &GlobalTransform)>,
    emitters: Query<(Entity, &SoundEmitter, &GlobalTransform)>,
) {
    let dt = time.delta_secs().min(0.25);
    if !dir.occluder_given {
        dir.occluder_given = true;
        audio.set_occluder(Arc::new(field.clone()));
    }
    // the walls: the spaces when they arrive, the boxes of the world now and then
    if dir.spaces_seen != banks.spaces.len() {
        dir.spaces_seen = banks.spaces.len();
        field.set_spaces(banks.spaces.values());
        dir.echo_for = None;
    }
    dir.since_volumes += dt;
    let count = volumes.iter().count();
    if count != dir.volumes_seen || dir.since_volumes > 1.0 {
        dir.since_volumes = 0.0;
        dir.volumes_seen = count;
        field.set_volumes(volumes.iter());
    }
    // the rain comes up and goes away slowly (a hand that holds `rain` is let alone)
    if !ctx.is_forced("rain") {
        let goal = f32::from(u8::from(ctx.raining));
        let next = if goal > ctx.rain { (ctx.rain + dt / RAIN_UP).min(goal) } else { (ctx.rain - dt / RAIN_DOWN).max(goal) };
        if next != ctx.rain {
            ctx.rain = next;
        }
    }
    // the place of the ears and the echo of it
    let place = place_of(&banks, &ctx);
    if ctx.place != place {
        ctx.place = place.clone();
    }
    if dir.echo_for.as_deref() != Some(place.as_str()) {
        dir.echo_for = Some(place.clone());
        audio.set_echo(echo_of(&banks, &place), 0.6);
        let closed = banks.spaces.get(&place).is_some_and(|s| s.enclosed);
        field.set_listener(if closed { &place } else { "" });
    }
    let here = banks.spaces.get(&place).filter(|s| s.enclosed).cloned();
    let listener = audio.listener_at();

    // which beds are on now
    let ambiences: Vec<Ambience> = banks.ambiences.values().filter(|a| holds(&a.when, &ctx)).cloned().collect();
    let mut wanted: Vec<String> = Vec::new();
    for a in &ambiences {
        for (i, bed) in a.beds.iter().enumerate() {
            let key = format!("{}/{i}", a.id);
            wanted.push(key.clone());
            if !dir.runs.contains_key(&key) {
                let loop_id = banks.start_loop(&mut audio, &bed.bank, &Play::new());
                if loop_id == 0 {
                    continue;
                }
                // it starts silent and comes up
                banks.set_loop(&mut audio, loop_id, &Play::new().volume(0.0));
                dir.runs.insert(
                    key.clone(),
                    Run {
                        loop_id,
                        bank: bed.bank.clone(),
                        level: 0.0,
                        wanted: true,
                        gain_db: bed.gain_db,
                        ring_db: bed.ring_db.clone(),
                        drive: bed.drive.clone(),
                        danger_db: bed.danger_db,
                        outside: a.when.places.is_empty() && !a.own,
                        fade_in: a.fade_in.max(0.05),
                        fade_out: a.fade_out.max(0.05),
                        emitter: false,
                        heard_db: -80.0,
                    },
                );
            }
            if let Some(r) = dir.runs.get_mut(&key) {
                r.gain_db = bed.gain_db;
                r.fade_in = a.fade_in.max(0.05);
                r.fade_out = a.fade_out.max(0.05);
            }
        }
    }
    // emitters near enough to be heard, on the hours they are on, the nearest few
    let mut near: Vec<(f32, Entity, SoundEmitter, Vec3)> = Vec::new();
    for (e, em, at) in &emitters {
        let Some(bank) = banks.bank(&em.bank) else { continue };
        if em.hours.is_some_and(|h| !hour_in(ctx.hour, h)) {
            continue;
        }
        let reach = bank.spatial.map_or(40.0, |s| s.max) + 6.0;
        let d = at.translation().distance(listener);
        if d <= reach {
            near.push((d, e, em.clone(), at.translation()));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(MAX_EMITTERS);
    for (_, e, em, at) in &near {
        let key = format!("emitter/{}/{}", e.index(), em.bank);
        wanted.push(key.clone());
        if !dir.runs.contains_key(&key) {
            let loop_id = banks.start_loop(&mut audio, &em.bank, &Play::new().at(*at));
            if loop_id == 0 {
                continue;
            }
            banks.set_loop(&mut audio, loop_id, &Play::new().volume(0.0));
            dir.runs.insert(
                key.clone(),
                Run {
                    loop_id,
                    bank: em.bank.clone(),
                    level: 0.0,
                    wanted: true,
                    gain_db: em.gain_db,
                    ring_db: Vec::new(),
                    drive: Vec::new(),
                    danger_db: 0.0,
                    outside: false,
                    fade_in: 1.5,
                    fade_out: 1.5,
                    emitter: true,
                    heard_db: -80.0,
                },
            );
        }
        if let Some(r) = dir.runs.get_mut(&key) {
            r.gain_db = em.gain_db;
        }
    }
    // move every loop to its level
    let keys: Vec<String> = dir.runs.keys().cloned().collect();
    for key in keys {
        let want = wanted.contains(&key);
        let Some(r) = dir.runs.get_mut(&key) else { continue };
        r.wanted = want;
        if !audio.is_looping(r.loop_id) {
            dir.runs.remove(&key);
            continue;
        }
        let goal = f32::from(u8::from(want));
        let fade = if want { r.fade_in } else { r.fade_out };
        r.level = if goal > r.level { (r.level + dt / fade).min(goal) } else { (r.level - dt / fade).max(goal) };
        if r.level <= 0.0 && !want {
            let id = r.loop_id;
            banks.stop_loop(&mut audio, id, 0.05);
            dir.runs.remove(&key);
            continue;
        }
        let ring_db = if r.ring_db.is_empty() { 0.0 } else { r.ring_db[(ctx.ring.max(0) as usize).min(r.ring_db.len() - 1)] };
        let (occlusion, share) = match (&here, r.outside) {
            (Some(s), true) => (Occlusion::new(s.outside_db, s.outside_cutoff_hz), s.ambience_in),
            _ => (Occlusion::NONE, 1.0),
        };
        let level = r.level * amp(r.gain_db + ring_db + r.danger_db * ctx.danger) * share;
        let mut play = Play::new().volume(level);
        if !r.emitter {
            play = play.occlusion(occlusion);
        }
        for (param, fact) in &r.drive {
            play = play.with(param, ctx.number(fact));
        }
        r.heard_db = 20.0 * level.max(1e-4).log10() + if r.emitter { 0.0 } else { occlusion.db };
        let id = r.loop_id;
        banks.set_loop(&mut audio, id, &play);
    }

    // the spots: each ambience that is on throws its sounds round the listener
    for a in &ambiences {
        for (i, spot) in a.spots.iter().enumerate() {
            let key = format!("{}#{i}", a.id);
            let scale = by_ring(&spot.ring_scale, ctx.ring);
            if scale <= 0.0 || ctx.danger > spot.silent_above {
                dir.spots.remove(&key);
                continue;
            }
            let left = match dir.spots.get(&key) {
                Some(t) => *t,
                None => (spot.every.0 + (spot.every.1 - spot.every.0) * banks.random()) * 0.5,
            };
            let left = left - dt * scale;
            if left > 0.0 {
                dir.spots.insert(key, left);
                continue;
            }
            let next = spot.every.0 + (spot.every.1 - spot.every.0) * banks.random();
            dir.spots.insert(key, next);
            if banks.random() >= spot.chance {
                continue;
            }
            let angle = banks.random() * std::f32::consts::TAU;
            let distance = spot.distance.0 + (spot.distance.1 - spot.distance.0) * banks.random();
            let height = spot.height.0 + (spot.height.1 - spot.height.0) * banks.random();
            let at = Vec3::new(listener.x + angle.cos() * distance, listener.y - EARS_HEIGHT + height, listener.z + angle.sin() * distance);
            let (occlusion, share) = match (&here, a.when.places.is_empty() && !a.own) {
                (Some(s), true) => (Occlusion::new(s.outside_db, s.outside_cutoff_hz), s.ambience_in),
                _ => (Occlusion::NONE, 1.0),
            };
            if share <= 0.001 {
                continue;
            }
            let mut play = Play::new().at(at).volume(amp(spot.gain_db) * share).occlusion(occlusion).walls(false);
            if let Some(bank) = banks.bank(&spot.bank) {
                for rule in &bank.params {
                    play = play.with(&rule.name, ctx.number(&rule.name));
                }
            }
            if banks.play(&mut audio, &spot.bank, &play) != 0 {
                *dir.spot_plays.entry(spot.bank.clone()).or_default() += 1;
            }
        }
    }
    // a spot of an ambience that is off forgets its clock
    let live: Vec<String> = ambiences.iter().flat_map(|a| (0..a.spots.len()).map(move |i| format!("{}#{i}", a.id))).collect();
    dir.spots.retain(|k, _| live.contains(k));
}
