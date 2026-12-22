//! The voice of a creature: what it says as it goes about its day, by what it is doing (calm, hunting, fleeing), by what its belly says
//! (hungry, fed, digesting a tier) and by what happens to it (a warning before a blow, the blow, a feint, hurt, dying), and how high it has climbed
//! (an Iron one is deeper and fuller than a Copper one).
//!
//! A species is **data only**: its creature file says `sound: (voice: "boar", calls: (..))` and the game has the banks `creature.<voice>.<call>`:
//!
//! | call | when | kind |
//! |---|---|---|
//! | `idle` | calm and well, now and then (`calls.idle`) | timer |
//! | `hungry` | calm with an empty stomach (`calls.hungry`), instead of `idle` | timer |
//! | `fed` | calm with a full one (`calls.fed`), instead of `idle` | timer |
//! | `digest` | holding a tier's worth, it hides and digests: a **loop** heard from afar | loop |
//! | `alert` | it notices you (calm to hunting), or grumbles at being crowded | event |
//! | `hunt` | while it hunts you (`calls.hunt`) | timer |
//! | `warn` | the warning before a blow (the ring on the ground) | event |
//! | `attack` | the blow lands, or the charge starts | event |
//! | `feint` | a clever one shows a blow and does not land it | event |
//! | `flee` | it runs, scared | event and timer |
//! | `hurt` | a blow lands on it | event |
//! | `die` | it falls | event |
//!
//! and `creature.<voice>.mark.<name>` for the marks the **animation** sends (`melt_start`, `melt_end`, `paw`, `swell`...). A call whose bank is not there is silent
//! (a species need not have them all; `hurt` and `die` are the two a creature must have, and the rule `sound/creature-voice` of `prism check` says so).
//!
//! The numbers the banks read: `grade` (0 the lowest grade, 1 the highest), `level` (1 to 20 as 0 to 1), `life` (the health it has left, 0 to 1) and, for the calls
//! the game gives them, `power`. The zoo has a **cap**: only the [`CAP`] nearest creatures to the listener make the calls of a day (`idle`, `hungry`, `fed`, `digest`, `alert`,
//! `hunt`, `flee`, `feint`); `hurt`, `die`, `warn` and `attack` are what the hero did or must hear, and always sound.
use crate::bank::Play;
use crate::steps::StepGrade;
use crate::{BodySound, SoundBanks, SoundBody};
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, Place};
use std::collections::VecDeque;

/// How many creatures at most make the calls of a day (the nearest to the listener).
pub const CAP: usize = 4;
/// A creature further than this from the listener makes no call of a day (the banks carry 40 m).
pub const REACH: f32 = 45.0;
/// Every call a creature can make.
pub const CALLS: [&str; 12] = ["idle", "alert", "hunt", "attack", "hurt", "flee", "die", "hungry", "fed", "digest", "warn", "feint"];
/// The two a creature must have.
pub const REQUIRED: [&str; 2] = ["hurt", "die"];

/// What it is up to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    #[default]
    Calm,
    Hunt,
    Flee,
    Dead,
}

impl Mood {
    pub fn parse(text: &str) -> Option<Mood> {
        Some(match text.to_ascii_lowercase().as_str() {
            "calm" | "normal" => Mood::Calm,
            "hunt" | "angry" => Mood::Hunt,
            "flee" | "scared" => Mood::Flee,
            "dead" => Mood::Dead,
            _ => return None,
        })
    }
}

/// What its belly says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Belly {
    #[default]
    Normal,
    Hungry,
    Fed,
    Digest,
}

impl Belly {
    pub fn parse(text: &str) -> Option<Belly> {
        Some(match text.to_ascii_lowercase().as_str() {
            "normal" => Belly::Normal,
            "hungry" => Belly::Hungry,
            "fed" => Belly::Fed,
            "digest" | "digesting" => Belly::Digest,
            _ => return None,
        })
    }
}

/// How often a species makes its calls of a day: seconds between two, drawn between the numbers (0, 0: it never makes that one). The creature file says `calls: (idle: (9.0, 24.0))`
/// and what it leaves out is as below.
#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct CallSound {
    pub idle: (f32, f32),
    pub hungry: (f32, f32),
    pub fed: (f32, f32),
    pub hunt: (f32, f32),
    pub flee: (f32, f32),
}

impl Default for CallSound {
    fn default() -> Self {
        CallSound { idle: (10.0, 26.0), hungry: (6.0, 15.0), fed: (22.0, 50.0), hunt: (3.5, 7.5), flee: (2.2, 4.0) }
    }
}

/// The voice of one creature: what it is doing and what its belly says (a script tells them, `sound::voice_mood` and `sound::voice_belly`), and the timers of its calls.
#[derive(Component, Clone, Debug)]
pub struct Voicer {
    pub mood: Mood,
    pub belly: Belly,
    /// The health it has left, 0 to 1 (a script tells it with each blow).
    pub life: f32,
    /// How near it is to the listener among the voices of the world (0 the nearest); `usize::MAX` when it is far or dead.
    pub rank: usize,
    /// How far it is from the listener, metres.
    pub distance: f32,
    idle_at: f32,
    hunt_at: f32,
    belly_at: f32,
    flee_at: f32,
    /// When each call was made last, to keep it from calling twice at once.
    last: Vec<(&'static str, f32)>,
    /// The loop of its digesting hum, while there is one.
    hum: Option<u64>,
    /// How many calls it has made.
    pub calls: u32,
}

impl Voicer {
    fn new(clock: f32, seed: f32) -> Voicer {
        Voicer {
            mood: Mood::Calm,
            belly: Belly::Normal,
            life: 1.0,
            rank: usize::MAX,
            distance: f32::MAX,
            idle_at: clock + 1.0 + seed * 9.0,
            hunt_at: 0.0,
            belly_at: clock + 1.0 + seed * 4.0,
            flee_at: 0.0,
            last: Vec::new(),
            hum: None,
            calls: 0,
        }
    }

    fn since(&self, call: &str, clock: f32) -> f32 {
        self.last.iter().find(|(c, _)| *c == call).map_or(f32::MAX, |(_, t)| clock - t)
    }

    fn mark(&mut self, call: &'static str, clock: f32) {
        self.calls += 1;
        if let Some(entry) = self.last.iter_mut().find(|(c, _)| *c == call) {
            entry.1 = clock;
        } else {
            self.last.push((call, clock));
        }
    }
}

/// Seconds a creature waits before it makes the same call again (a blow can land twice in a breath; the voice must not stutter).
pub fn gap(call: &str) -> f32 {
    match call {
        "hurt" => 0.3,
        "attack" => 0.45,
        "warn" | "feint" => 0.6,
        "die" => 5.0,
        _ => 1.2,
    }
}

/// The calls the cap holds back (the ones of a day); the others always sound.
pub fn capped(call: &str) -> bool {
    !matches!(call, "hurt" | "die" | "warn" | "attack")
}

/// One call, for the log.
#[derive(Clone, Debug, PartialEq)]
pub struct CallRecord {
    pub at: f32,
    pub entity: Entity,
    pub voice: String,
    pub call: String,
    pub bank: String,
    /// 0: nothing sounded (no bank, the cap, a gap too short, the chance of the bank).
    pub played: u64,
    pub rank: usize,
    pub grade: f32,
    /// Why nothing sounded.
    pub why: &'static str,
}

/// What the voices did, for tests and the panel.
#[derive(Resource, Default, Debug)]
pub struct VoiceLog {
    pub clock: f32,
    pub records: VecDeque<CallRecord>,
    /// Calls the cap held back.
    pub held: u32,
    /// Calls made, by call name.
    pub counts: Vec<(String, u32)>,
    /// Marks of the animation played.
    pub marks: u32,
}

impl VoiceLog {
    fn note(&mut self, r: CallRecord) {
        if r.played > 0 {
            if let Some(c) = self.counts.iter_mut().find(|(n, _)| *n == r.call) {
                c.1 += 1;
            } else {
                self.counts.push((r.call.clone(), 1));
            }
        }
        if self.records.len() >= 64 {
            self.records.pop_front();
        }
        self.records.push_back(r);
    }
    /// How many times a call sounded.
    pub fn count(&self, call: &str) -> u32 {
        self.counts.iter().find(|(n, _)| n == call).map_or(0, |(_, n)| *n)
    }
}

/// The numbers a call hands its bank.
pub fn numbers(grade: f32, level: f32, life: f32) -> Vec<(&'static str, f32)> {
    vec![("grade", grade.clamp(0.0, 1.0)), ("level", (level / 20.0).clamp(0.0, 1.0)), ("life", life.clamp(0.0, 1.0))]
}

/// Which bank a call is, by the voice of the species.
pub fn bank_of(voice: &str, call: &str) -> String {
    format!("creature.{voice}.{call}")
}

/// What is missing from a voice (empty: it is as the rule wants): the banks `hurt` and `die`.
pub fn voice_problems(banks: &SoundBanks, voice: &str) -> Vec<String> {
    let mut out = Vec::new();
    for call in REQUIRED {
        if banks.bank(&bank_of(voice, call)).is_none() {
            out.push(format!("the voice `{voice}` has no bank `{}`", bank_of(voice, call)));
        }
    }
    out
}

fn draw(banks: &mut SoundBanks, range: (f32, f32)) -> f32 {
    range.0 + (range.1 - range.0).max(0.0) * banks.random()
}

#[allow(clippy::too_many_arguments)]
fn speak(
    banks: &mut SoundBanks,
    audio: &mut GoboAudio,
    log: &mut VoiceLog,
    entity: Entity,
    voice: &str,
    call: &'static str,
    who: &mut Voicer,
    grade: f32,
    level: f32,
    extra: &[(String, f32)],
) -> u64 {
    let bank = bank_of(voice, call);
    let mut record = CallRecord { at: log.clock, entity, voice: voice.to_string(), call: call.to_string(), bank: bank.clone(), played: 0, rank: who.rank, grade, why: "" };
    if banks.bank(&bank).is_none() {
        record.why = "no bank";
    } else if who.since(call, log.clock) < gap(call) {
        record.why = "too soon";
    } else if capped(call) && who.rank >= CAP {
        record.why = "cap";
        log.held += 1;
    } else {
        let mut play = Play::new().place(Place::On(entity));
        for (name, value) in numbers(grade, level, who.life) {
            play = play.with(name, value);
        }
        for (name, value) in extra {
            play = play.with(name, *value);
        }
        record.played = banks.play(audio, &bank, &play);
        if record.played == 0 {
            record.why = "the bank did not play";
        }
        who.mark(call, log.clock);
    }
    let played = record.played;
    log.note(record);
    played
}

/// Gives a creature whose sound data has a voice its [`Voicer`].
pub(crate) fn adopt(mut commands: Commands, bodies: Query<(Entity, &SoundBody), Without<Voicer>>, assets: Res<Assets<BodySound>>, mut banks: ResMut<SoundBanks>, log: Res<VoiceLog>) {
    for (entity, body) in &bodies {
        let Some(data) = assets.get(&body.0) else { continue };
        if !data.voice.is_empty() {
            commands.entity(entity).insert(Voicer::new(log.clock, banks.random()));
        }
    }
}

/// Which voices are nearest to the listener (4 times a second): only the first [`CAP`] make the calls of a day.
pub(crate) fn rank(time: Res<Time>, mut since: Local<f32>, audio: Res<GoboAudio>, mut voices: Query<(Entity, &mut Voicer, &GlobalTransform)>) {
    *since += time.delta_secs();
    if *since < 0.25 {
        return;
    }
    *since = 0.0;
    let listener = audio.listener_at();
    let mut order: Vec<(f32, Entity)> = Vec::new();
    for (entity, mut who, at) in &mut voices {
        who.distance = at.translation().distance(listener);
        if who.mood == Mood::Dead || who.distance > REACH {
            who.rank = usize::MAX;
        } else {
            order.push((who.distance, entity));
        }
    }
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (i, (_, entity)) in order.iter().enumerate() {
        if let Ok((_, mut who, _)) = voices.get_mut(*entity) {
            who.rank = i;
        }
    }
}

/// The calls of a day: by timers for who is among the nearest, and the digesting hum for who holds a tier.
#[allow(clippy::too_many_arguments)]
pub(crate) fn director(
    time: Res<Time>,
    assets: Res<Assets<BodySound>>,
    mut banks: ResMut<SoundBanks>,
    mut audio: ResMut<GoboAudio>,
    mut log: ResMut<VoiceLog>,
    mut voices: Query<(Entity, &SoundBody, &mut Voicer, Option<&StepGrade>)>,
    levels: Query<&Level>,
) {
    log.clock += time.delta_secs();
    let clock = log.clock;
    for (entity, body, mut who, grade) in &mut voices {
        let Some(data) = assets.get(&body.0) else { continue };
        let grade = grade.map_or(0.0, |g| g.0.clamp(0.0, 1.0));
        let level = levels.get(entity).map_or(1.0, |l| l.0);
        let near = who.rank < CAP;
        // the digesting hum: a loop on the body while it holds a tier, for the nearest
        let humming = who.belly == Belly::Digest && who.mood != Mood::Dead && near;
        match (humming, who.hum) {
            (true, None) => {
                let bank = bank_of(&data.voice, "digest");
                if banks.bank(&bank).is_some() {
                    let mut play = Play::new().place(Place::On(entity));
                    for (name, value) in numbers(grade, level, who.life) {
                        play = play.with(name, value);
                    }
                    let id = banks.start_loop(&mut audio, &bank, &play);
                    who.hum = Some(id);
                    log.note(CallRecord { at: clock, entity, voice: data.voice.clone(), call: "digest".into(), bank, played: id, rank: who.rank, grade, why: "loop" });
                }
            }
            (false, Some(id)) => {
                banks.stop_loop(&mut audio, id, 1.5);
                who.hum = None;
            }
            _ => {}
        }
        if who.mood == Mood::Dead || !near {
            continue;
        }
        match who.mood {
            Mood::Calm => match who.belly {
                Belly::Hungry | Belly::Fed => {
                    if clock >= who.belly_at {
                        let (call, range) = if who.belly == Belly::Hungry { ("hungry", data.calls.hungry) } else { ("fed", data.calls.fed) };
                        who.belly_at = clock + draw(&mut banks, range);
                        if range.1 > 0.0 {
                            speak(&mut banks, &mut audio, &mut log, entity, &data.voice, call, &mut who, grade, level, &[]);
                        }
                    }
                }
                Belly::Normal => {
                    if clock >= who.idle_at {
                        who.idle_at = clock + draw(&mut banks, data.calls.idle);
                        if data.calls.idle.1 > 0.0 {
                            speak(&mut banks, &mut audio, &mut log, entity, &data.voice, "idle", &mut who, grade, level, &[]);
                        }
                    }
                }
                Belly::Digest => {}
            },
            Mood::Hunt => {
                if clock >= who.hunt_at {
                    who.hunt_at = clock + draw(&mut banks, data.calls.hunt);
                    if data.calls.hunt.1 > 0.0 {
                        speak(&mut banks, &mut audio, &mut log, entity, &data.voice, "hunt", &mut who, grade, level, &[]);
                    }
                }
            }
            Mood::Flee => {
                if clock >= who.flee_at {
                    who.flee_at = clock + draw(&mut banks, data.calls.flee);
                    if data.calls.flee.1 > 0.0 {
                        speak(&mut banks, &mut audio, &mut log, entity, &data.voice, "flee", &mut who, grade, level, &[]);
                    }
                }
            }
            Mood::Dead => {}
        }
    }
}

/// The level of a creature, 1 to 20 (a script tells it).
#[derive(Component, Clone, Copy, Debug)]
pub struct Level(pub f32);

/// A creature calls, from code that has the whole world (a script's `sound::voice`, a debug step). Gives the voice number (0: nothing sounded).
pub fn call_in_world(world: &mut World, entity: Entity, call: &str, extra: &[(String, f32)]) -> u64 {
    let Some(call) = CALLS.iter().find(|c| **c == call).copied() else { return 0 };
    let Some(voice) = voice_of(world, entity) else { return 0 };
    let grade = world.get::<StepGrade>(entity).map_or(0.0, |g| g.0.clamp(0.0, 1.0));
    let level = world.get::<Level>(entity).map_or(1.0, |l| l.0);
    let Some(mut who) = world.get::<Voicer>(entity).cloned() else { return 0 };
    let played = world.resource_scope::<SoundBanks, u64>(|world, mut banks| {
        world.resource_scope::<VoiceLog, u64>(|world, mut log| {
            let mut audio = world.resource_mut::<GoboAudio>();
            speak(&mut banks, &mut audio, &mut log, entity, &voice, call, &mut who, grade, level, extra)
        })
    });
    if let Some(mut stored) = world.get_mut::<Voicer>(entity) {
        stored.last = who.last;
        stored.calls = who.calls;
    }
    played
}

/// A mark of the animation (`melt_start`, `paw`): plays `creature.<voice>.mark.<name>` if the species has it, from the creature. Gives the voice number (0: nothing).
pub fn mark_in_world(world: &mut World, entity: Entity, name: &str) -> u64 {
    let Some(voice) = voice_of(world, entity) else { return 0 };
    let Some(who) = world.get::<Voicer>(entity).cloned() else { return 0 };
    let grade = world.get::<StepGrade>(entity).map_or(0.0, |g| g.0.clamp(0.0, 1.0));
    let level = world.get::<Level>(entity).map_or(1.0, |l| l.0);
    let bank = format!("creature.{voice}.mark.{name}");
    world.resource_scope::<SoundBanks, u64>(|world, mut banks| {
        world.resource_scope::<VoiceLog, u64>(|world, mut log| {
            let mut audio = world.resource_mut::<GoboAudio>();
            let at = log.clock;
            let mut record = CallRecord { at, entity, voice: voice.clone(), call: format!("mark.{name}"), bank: bank.clone(), played: 0, rank: who.rank, grade, why: "" };
            if banks.bank(&bank).is_none() {
                // a species without that mark is not a problem: nothing to log
                return 0;
            } else if who.rank >= CAP && who.mood != Mood::Dead {
                record.why = "cap";
                log.held += 1;
            } else {
                let mut play = Play::new().place(Place::On(entity));
                for (n, v) in numbers(grade, level, who.life) {
                    play = play.with(n, v);
                }
                record.played = banks.play(&mut audio, &bank, &play);
                if record.played > 0 {
                    log.marks += 1;
                }
            }
            let played = record.played;
            log.note(record);
            played
        })
    })
}

/// What it is doing now. A change of mood has its own call: noticing the hero (calm to hunting), and the run (to fleeing); the timers start from there.
pub fn set_mood_in_world(world: &mut World, entity: Entity, mood: Mood) {
    let Some(before) = world.get::<Voicer>(entity).map(|v| v.mood) else { return };
    if before == mood {
        return;
    }
    let clock = world.resource::<VoiceLog>().clock;
    let call = match (before, mood) {
        (Mood::Calm, Mood::Hunt) => Some("alert"),
        (_, Mood::Flee) => Some("flee"),
        _ => None,
    };
    if let Some(mut who) = world.get_mut::<Voicer>(entity) {
        who.mood = mood;
        match mood {
            Mood::Hunt => who.hunt_at = clock + 1.6,
            Mood::Flee => who.flee_at = clock + 2.5,
            Mood::Calm => who.idle_at = who.idle_at.max(clock + 3.0),
            Mood::Dead => {}
        }
    }
    if let Some(call) = call {
        call_in_world(world, entity, call, &[]);
    }
}

/// What its belly says now. Getting hungry or full has a call of its own soon after; digesting starts the hum (the director does).
pub fn set_belly_in_world(world: &mut World, entity: Entity, belly: Belly) {
    let Some(before) = world.get::<Voicer>(entity).map(|v| v.belly) else { return };
    if before == belly {
        return;
    }
    let clock = world.resource::<VoiceLog>().clock;
    if let Some(mut who) = world.get_mut::<Voicer>(entity) {
        who.belly = belly;
        who.belly_at = clock + 0.8;
    }
}

fn voice_of(world: &World, entity: Entity) -> Option<String> {
    let body = world.get::<SoundBody>(entity)?;
    let data = world.resource::<Assets<BodySound>>().get(&body.0)?;
    (!data.voice.is_empty()).then(|| data.voice.clone())
}

/// A creature's health left, 0 to 1, and its level: told with a blow and when it grows.
pub fn set_life_in_world(world: &mut World, entity: Entity, life: f32, level: f32) {
    if let Some(mut who) = world.get_mut::<Voicer>(entity) {
        who.life = life.clamp(0.0, 1.0);
    }
    if let Ok(mut e) = world.get_entity_mut(entity) {
        e.insert(Level(level));
    }
}

/// What the voices are doing, in a few lines: who is near, what each is up to, the last calls. For the debug step `voices` and the dump.
pub fn report(world: &mut World) -> String {
    let mut out = String::new();
    let mut rows: Vec<(f32, String)> = Vec::new();
    let mut query = world.query::<(Entity, &SoundBody, &Voicer, Option<&StepGrade>)>();
    let assets = world.resource::<Assets<BodySound>>();
    for (entity, body, who, grade) in query.iter(world) {
        let voice = assets.get(&body.0).map_or("?", |d| d.voice.as_str());
        rows.push((
            who.distance,
            format!(
                "  {:?} `{voice}` rank {} {:.1} m  {:?}/{:?}  grade {:.2}  life {:.2}  calls {}{}\n",
                entity,
                if who.rank == usize::MAX { "-".to_string() } else { who.rank.to_string() },
                who.distance,
                who.mood,
                who.belly,
                grade.map_or(0.0, |g| g.0.clamp(0.0, 1.0)),
                who.life,
                who.calls,
                if who.hum.is_some() { "  humming" } else { "" }
            ),
        ));
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let log = world.resource::<VoiceLog>();
    out.push_str(&format!(
        "voices: {} creatures (cap {CAP}), {} calls held by the cap, {} marks; played {}\n",
        rows.len(),
        log.held,
        log.marks,
        if log.counts.is_empty() { "nothing".to_string() } else { log.counts.iter().map(|(n, c)| format!("{n} {c}")).collect::<Vec<_>>().join(", ") }
    ));
    for (_, row) in rows.iter().take(8) {
        out.push_str(row);
    }
    for r in log.records.iter().rev().take(8).collect::<Vec<_>>().into_iter().rev() {
        out.push_str(&format!(
            "  {:6.2}s {:?} {} grade {:.2} rank {} -> {}\n",
            r.at,
            r.entity,
            r.bank,
            r.grade,
            if r.rank == usize::MAX { "-".to_string() } else { r.rank.to_string() },
            if r.played > 0 { "played".to_string() } else { format!("silent ({})", r.why) }
        ));
    }
    out
}

/// The creature with a voice nearest to the listener (the one a debug step speaks of).
pub fn nearest(world: &mut World) -> Option<Entity> {
    let listener = world.get_resource::<GoboAudio>().map_or(Vec3::ZERO, |a| a.listener_at());
    let mut query = world.query::<(Entity, &Voicer, &GlobalTransform)>();
    query.iter(world).filter(|(_, v, _)| v.mood != Mood::Dead).map(|(e, _, at)| (at.translation().distance(listener), e)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, e)| e)
}

/// The debug step `voice` of the creature nearest to the listener: `<call>[:name=value...]` makes the call, `mood:<calm|hunt|flee|dead>` and `belly:<normal|hungry|fed|digest>` tell it,
/// `grade:<0..1>` sets its grade, `life:<0..1>` its health, `mark:<name>` plays a mark of the animation.
pub fn debug(world: &mut World, arg: &str) -> String {
    let parts: Vec<&str> = arg.split(':').collect();
    let Some(entity) = nearest(world) else { return "sound voice: no creature with a voice (is one in the world, with a `sound:` voice?)".into() };
    let value = parts.get(1).copied().unwrap_or("");
    match parts[0] {
        "mood" => match Mood::parse(value) {
            Some(m) => {
                set_mood_in_world(world, entity, m);
                format!("sound voice {entity:?} mood {m:?}")
            }
            None => "sound voice mood needs calm|hunt|flee|dead".into(),
        },
        "belly" => match Belly::parse(value) {
            Some(b) => {
                set_belly_in_world(world, entity, b);
                format!("sound voice {entity:?} belly {b:?}")
            }
            None => "sound voice belly needs normal|hungry|fed|digest".into(),
        },
        "grade" => {
            let share: f32 = value.parse().unwrap_or(0.0);
            if let Ok(mut e) = world.get_entity_mut(entity) {
                e.insert(StepGrade(share.clamp(0.0, 1.0)));
            }
            format!("sound voice {entity:?} grade {share:.2}")
        }
        "life" => {
            let life: f32 = value.parse().unwrap_or(1.0);
            let level = world.get::<Level>(entity).map_or(1.0, |l| l.0);
            set_life_in_world(world, entity, life, level);
            format!("sound voice {entity:?} life {life:.2}")
        }
        "mark" => {
            let played = mark_in_world(world, entity, value);
            format!("sound voice {entity:?} mark {value} -> voice {played}")
        }
        call => {
            let extra: Vec<(String, f32)> = parts.iter().skip(1).filter_map(|p| p.split_once('=')).filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?))).collect();
            let played = call_in_world(world, entity, call, &extra);
            format!("sound voice {entity:?} {call} -> voice {played}")
        }
    }
}
