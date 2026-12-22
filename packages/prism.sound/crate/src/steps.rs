//! The step director: every foot that comes down makes a sound that depends on the ground, what is on the feet, the clothes and the armour, the weight carried and
//! how fast the body goes. One system reads the marks of `prism.motion` (a foot comes down), the actions (a roll, a jump) and, for a body that has no legs of
//! recorded clips (a boar), the metres it has walked.
//!
//! * **The ground** is a [`Surface`] (data): its banks for a step, a run, a landing and a slide, and the wet ones. Where it is comes from the game: a place's `floor`
//!   (`Space`), or a feature of the painted map (`SoundBanks::ground`). The game puts the answer in [`SoundContext::surface`] for the hero and in
//!   [`Stepper::ground`] for everybody else.
//! * **The feet** are a [`Footwear`] (data) found by the `sole` of the [`Outfit`]: it makes a step harder or softer, duller, quieter, and can add a clink.
//! * **The rest of the outfit** is a layer of its own on every step: `gear.cloth`, `gear.plate`, `gear.mail`, `gear.bag`, `gear.belt` (banks), each at the level
//!   the game gives (0 to 1), louder at a run. The bag's level is the load over what the hero can carry.
//! * **A beast** (`StepKind::Beast`) steps from the bank `creature.<voice>.step` every `stride` metres, heavier with its `weight` (the game moves it up with the
//!   grade), and the ground's own step softly under it.
//! * **The noise number**: [`Stepper::noise`] is how loud the body is right now (0 silent, about 1 a boot on a hard ground at a walk, more at a run, in armour): it jumps at
//!   every footfall and falls in half a second. Nothing reads it yet (what a creature hears is for later); the debug panel and `sound::noise` show it.
//!
//! The banks read the numbers `pace`, `weight`, `hard`, `muffled`, `wet` (and `force` on a landing, `level` on a gear layer); their curves are in the bank.
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, Place};
use prism_motion::{Mark, Motion, MotionMark, library};
use std::collections::VecDeque;

use crate::context::SoundContext;
use crate::data::{Footwear, Surface};
use crate::{Play, SoundBanks};

/// The speed (m/s) from which a stride is a run: the `run` bank plays instead of the `step`.
pub const RUN_FROM: f32 = 4.6;
/// The speed (m/s) that counts as pace 1.
pub const TOP_SPEED: f32 = 6.5;
/// How far a step of somebody else is played (metres): beyond it nothing is asked of the engine.
pub const HEARD_FROM: f32 = 34.0;
/// How many steps of other bodies are played in one frame (a crowd does not eat the voices).
const OTHERS_PER_FRAME: usize = 4;
/// How long the noise number takes to fall by its e-fold, in seconds.
const NOISE_FALL: f32 = 0.4;

/// What kind of body steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepKind {
    /// Somebody with legs of recorded clips (a person of the crowd): its own ground and outfit.
    #[default]
    Person,
    /// The hero: the ground and the wet come from the [`SoundContext`].
    Hero,
    /// A beast: a footfall every `stride` metres.
    Beast,
}

/// What is worn and carried, as the step director hears it: levels from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outfit {
    /// What is on the feet: a `Footwear` id or the material of the item (`leather`); empty: bare.
    pub sole: String,
    /// How much the clothes rustle.
    pub cloth: f32,
    /// Plates, helm, a shield on the arm: they clank.
    pub plate: f32,
    /// A shirt of rings: it jingles.
    pub mail: f32,
    /// The load on the back over what can be carried: it creaks.
    pub bag: f32,
    /// What hangs from the belt: a click and a tinkle.
    pub belt: f32,
}

/// A body that makes steps. The game adds it to the entity (the hero's body, a person of the crowd, a beast) and keeps `ground` and `outfit` up to date.
#[derive(Component, Clone, Debug)]
pub struct Stepper {
    pub kind: StepKind,
    /// The `Surface` it stands on (the hero's is the context's).
    pub ground: String,
    /// How wet the ground is under it, 0 to 1 (the hero's is the context's).
    pub wet: f32,
    pub outfit: Outfit,
    /// How heavy it is, 0 light to 1 heavy: a beast's grows with its grade.
    pub weight: f32,
    /// A beast: the weight it has at the lowest grade, and how much more it has at the highest (`set_grade` moves it between).
    pub base_weight: f32,
    pub grade_weight: f32,
    /// A beast: its banks are `creature.<voice>.step`.
    pub voice: String,
    /// A beast: metres between two footfalls.
    pub stride: f32,
    /// The speed (m/s) from which it runs.
    pub run_from: f32,
    /// Facts a hand holds (the debug panel, a test step): the game does not write them until they are let go.
    pub held: Vec<String>,
    /// How loud it is now (see the module).
    pub noise: f32,
    /// How many footfalls it made.
    pub steps: u32,
    foot: bool,
    walked: f32,
    at: Option<Vec3>,
    speed: f32,
    action: Option<usize>,
}

impl Stepper {
    pub fn new(kind: StepKind) -> Stepper {
        Stepper {
            kind,
            ground: String::new(),
            wet: 0.0,
            outfit: Outfit::default(),
            weight: 0.5,
            base_weight: 0.5,
            grade_weight: 0.0,
            voice: String::new(),
            stride: 0.0,
            run_from: if kind == StepKind::Beast { 3.5 } else { RUN_FROM },
            held: Vec::new(),
            noise: 0.0,
            steps: 0,
            foot: false,
            walked: 0.0,
            at: None,
            speed: 0.0,
            action: None,
        }
    }
    pub fn hero() -> Stepper {
        Stepper::new(StepKind::Hero)
    }
    pub fn person() -> Stepper {
        let mut s = Stepper::new(StepKind::Person);
        s.outfit = Outfit { sole: "leather".into(), cloth: 0.5, ..Outfit::default() };
        s
    }
    pub fn beast(voice: &str, stride: f32, weight: f32, grade_weight: f32) -> Stepper {
        let mut s = Stepper::new(StepKind::Beast);
        s.voice = voice.to_string();
        s.stride = stride;
        s.weight = weight.clamp(0.0, 1.0);
        s.base_weight = s.weight;
        s.grade_weight = grade_weight;
        s
    }

    /// How far up the grades a beast is, 0 the lowest to 1 the highest: it steps heavier.
    pub fn set_grade(&mut self, share: f32) {
        self.weight = (self.base_weight + self.grade_weight * share.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    }

    pub fn is_held(&self, key: &str) -> bool {
        self.held.iter().any(|k| k == key)
    }

    /// The names a hand can set.
    pub const KEYS: [&'static str; 9] = ["sole", "cloth", "plate", "mail", "bag", "belt", "weight", "ground", "wet"];

    /// Set one field from text (the debug step); `auto` lets a held one go.
    pub fn tell(&mut self, key: &str, value: &str) -> Result<(), String> {
        if !Stepper::KEYS.contains(&key) {
            return Err(format!("`{key}` is not one of {}", Stepper::KEYS.join(", ")));
        }
        if value == "auto" {
            self.held.retain(|k| k != key);
            return Ok(());
        }
        let number = |v: &str| v.trim().parse::<f32>().map(|n| n.clamp(0.0, 1.0)).map_err(|_| format!("`{v}` is not a number"));
        match key {
            "sole" => self.outfit.sole = value.to_string(),
            "cloth" => self.outfit.cloth = number(value)?,
            "plate" => self.outfit.plate = number(value)?,
            "mail" => self.outfit.mail = number(value)?,
            "bag" => self.outfit.bag = number(value)?,
            "belt" => self.outfit.belt = number(value)?,
            "weight" => self.weight = number(value)?,
            "ground" => self.ground = value.to_string(),
            _ => self.wet = number(value)?,
        }
        if !self.is_held(key) {
            self.held.push(key.to_string());
        }
        Ok(())
    }
}

/// How the foot meets the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Step,
    Run,
    /// Coming down from a jump, a roll that ends, a fall.
    Land,
    /// A slide or a roll over the ground.
    Drag,
}

impl Gait {
    pub fn name(self) -> &'static str {
        match self {
            Gait::Step => "step",
            Gait::Run => "run",
            Gait::Land => "land",
            Gait::Drag => "drag",
        }
    }
}

/// What one footfall plays: the banks with how they are asked, and how loud the body was.
#[derive(Clone, Debug)]
pub struct Footfall {
    pub gait: Gait,
    pub ground: String,
    pub foot: bool,
    pub banks: Vec<(String, Play)>,
    pub noise: f32,
}

fn amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn ratio(semitones: f32) -> f32 {
    2f32.powf(semitones / 12.0)
}

/// The numbers a ground's banks read for this body.
fn numbers(who: &Stepper, footwear: Option<&Footwear>, speed: f32, wet: f32) -> Vec<(&'static str, f32)> {
    let o = &who.outfit;
    let weight = (who.weight + 0.2 * o.bag + 0.12 * (o.plate + o.mail)).clamp(0.0, 1.0);
    vec![
        ("pace", (speed / TOP_SPEED).clamp(0.0, 1.0)),
        ("weight", weight),
        ("hard", footwear.map_or(0.3, |f| f.hard)),
        ("muffled", footwear.map_or(0.0, |f| f.muffle)),
        ("wet", wet.clamp(0.0, 1.0)),
    ]
}

fn with_all(mut play: Play, numbers: &[(&'static str, f32)]) -> Play {
    for (n, v) in numbers {
        play = play.with(n, *v);
    }
    play
}

/// What a footfall of `who` at `at` plays, and how loud it is. Nothing when there is no ground to step on (no `default` surface either).
/// `speed` is how fast the body goes (m/s). Pure: the caller plays it.
pub fn footfall(banks: &SoundBanks, ctx: &SoundContext, who: &Stepper, gait: Gait, speed: f32, at: Vec3) -> Option<Footfall> {
    let (ground, wet) = match who.kind {
        StepKind::Hero => (if who.is_held("ground") || ctx.surface.is_empty() { who.ground.as_str() } else { ctx.surface.as_str() }, if who.is_held("wet") { who.wet } else { ctx.wet }),
        _ => (who.ground.as_str(), who.wet),
    };
    let surface: &Surface = banks.surfaces.get(ground).or_else(|| banks.surfaces.get("default"))?;
    let footwear = banks.footwear_of(&who.outfit.sole).or_else(|| banks.footwear_of("bare"));
    let is_wet = wet > 0.35;
    let pick = |dry: &str, wet_one: &str| -> String {
        let id = if is_wet && !wet_one.is_empty() { wet_one } else { dry };
        if id.is_empty() { surface.step.clone() } else { id.to_string() }
    };
    let bank = match gait {
        Gait::Step => pick(&surface.step, &surface.wet_step),
        Gait::Run => pick(&surface.run, &surface.wet_run),
        Gait::Land => pick(&surface.land, &surface.wet_land),
        Gait::Drag => pick(&surface.drag, ""),
    };
    let o = &who.outfit;
    let pace = (speed / TOP_SPEED).clamp(0.0, 1.0);
    let place = Place::At(at);
    let nums = numbers(who, footwear, speed, wet);
    let quiet = footwear.map_or(0.0, |f| f.quiet);
    let kind_gain = match who.kind {
        StepKind::Hero => 1.0,
        StepKind::Person => 0.8,
        StepKind::Beast => 0.5,
    };
    let mut out: Vec<(String, Play)> = Vec::new();
    let force = (0.4 + 0.6 * pace).clamp(0.0, 1.0);
    match who.kind {
        StepKind::Beast => {
            // the creature's own step, and the ground softly under it, deeper the heavier the beast
            let own = format!("creature.{}.step", who.voice);
            if banks.bank(&own).is_some() {
                out.push((own, with_all(Play::new().place(place), &nums).with("force", force)));
            }
            out.push((bank, with_all(Play::new().place(place).volume(0.45 * amp(-3.0 * (1.0 - who.weight))).pitch(ratio(-3.0 * who.weight)), &nums).with("force", force)));
        }
        _ => {
            let gain = amp(footwear.map_or(0.0, |f| f.gain_db) - 14.0 * quiet) * kind_gain;
            out.push((bank, with_all(Play::new().place(place).volume(gain), &nums).with("force", force)));
            if let Some(clink) = footwear.map(|f| f.clink.as_str()).filter(|c| !c.is_empty()) {
                out.push((clink.to_string(), with_all(Play::new().place(place).volume(kind_gain), &nums).with("level", 1.0)));
            }
            // what is worn and carried: louder at a run, in a roll or a landing
            let more = match gait {
                Gait::Step => 0.55 + 0.45 * pace,
                Gait::Run => 1.0,
                Gait::Land | Gait::Drag => 1.25,
            };
            for (name, level) in [("gear.cloth", o.cloth), ("gear.plate", o.plate), ("gear.mail", o.mail), ("gear.bag", o.bag), ("gear.belt", o.belt)] {
                let level = (level * more).clamp(0.0, 1.0);
                if level > 0.04 && banks.bank(name).is_some() {
                    out.push((name.to_string(), with_all(Play::new().place(place).volume(kind_gain), &nums).with("level", level)));
                }
            }
        }
    }
    // how loud the body is: the ground, the pace, what is on the feet, the metal, the load and the wet
    let metal = 1.0 + 0.6 * o.plate + 0.35 * o.mail + 0.2 * o.bag + 0.1 * o.cloth;
    let heavy = 0.85 + 0.3 * who.weight;
    let kind = match gait {
        Gait::Land => 1.5,
        Gait::Drag => 0.8,
        _ => 1.0,
    };
    let hard = 0.9 + 0.2 * footwear.map_or(0.3, |f| f.hard);
    let noise = (surface.noise * (0.35 + 0.65 * pace) * (1.0 - quiet) * hard * metal * heavy * kind * (1.0 + 0.2 * wet)).clamp(0.0, 2.0);
    Some(Footfall { gait, ground: surface.id.clone(), foot: who.foot, banks: out, noise })
}

/// What was played, kept for the debug panel and the tests (the last 64).
#[derive(Clone, Debug)]
pub struct StepRecord {
    pub at: f32,
    pub who: Entity,
    pub kind: StepKind,
    pub gait: Gait,
    pub ground: String,
    pub foot: bool,
    pub banks: Vec<String>,
    pub noise: f32,
    /// Played, or too far to be asked of the engine.
    pub heard: bool,
}

#[derive(Resource, Default)]
pub struct StepLog {
    pub records: VecDeque<StepRecord>,
    /// How many footfalls of each kind were played since the start (hero, person, beast).
    pub counts: [u32; 3],
    clock: f32,
}

impl StepLog {
    fn push(&mut self, r: StepRecord) {
        let slot = match r.kind {
            StepKind::Hero => 0,
            StepKind::Person => 1,
            StepKind::Beast => 2,
        };
        if r.heard {
            self.counts[slot] += 1;
        }
        self.records.push_back(r);
        while self.records.len() > 64 {
            self.records.pop_front();
        }
    }

    /// The last footfalls of one body, newest last.
    pub fn of(&self, who: Entity) -> Vec<&StepRecord> {
        self.records.iter().filter(|r| r.who == who).collect()
    }
}

/// Asks the engine for a footfall of one body (the common end of every way a foot comes down) and records it.
#[allow(clippy::too_many_arguments)]
pub fn step_now(banks: &mut SoundBanks, audio: &mut GoboAudio, ctx: &SoundContext, log: &mut StepLog, entity: Entity, who: &mut Stepper, gait: Gait, speed: f32, at: Vec3, allow: bool) {
    who.foot = !who.foot;
    let Some(fall) = footfall(banks, ctx, who, gait, speed, at) else { return };
    who.noise = who.noise.max(fall.noise);
    who.steps += 1;
    let near = who.kind == StepKind::Hero || audio.listener_at().distance(at) <= HEARD_FROM;
    let heard = allow && near;
    let mut names = Vec::new();
    for (id, play) in &fall.banks {
        names.push(id.clone());
        if heard {
            banks.play(audio, id, play);
        }
    }
    log.push(StepRecord { at: log.clock, who: entity, kind: who.kind, gait, ground: fall.ground, foot: fall.foot, banks: names, noise: fall.noise, heard });
}

/// A body that steps walks on legs of recorded clips: ask the motion for the marks of its feet.
pub(crate) fn tune(mut bodies: Query<&mut Motion, With<Stepper>>) {
    for mut motion in &mut bodies {
        if !motion.steps {
            motion.steps = true;
        }
    }
}

/// What kind of footfall an action of the motion is: when it begins, and when it ends. A roll scrapes and comes up on a step; a jump leaves with a push and comes down hard.
pub fn action_gaits(name: &str) -> (Option<Gait>, Option<Gait>) {
    let n = name.to_ascii_lowercase().replace('_', "");
    match () {
        _ if n.starts_with("roll") => (Some(Gait::Drag), Some(Gait::Land)),
        _ if n.starts_with("slideexit") => (Some(Gait::Land), None),
        _ if n.starts_with("slide") => (Some(Gait::Drag), None),
        _ if n.starts_with("jumpstart") => (Some(Gait::Run), None),
        _ if n.starts_with("jumpland") => (Some(Gait::Land), None),
        _ => (None, None),
    }
}

/// Reads what the motion says of the feet (a foot comes down, an action begins or ends) and plays it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn footfalls(
    time: Res<Time<Real>>,
    mut marks: MessageReader<MotionMark>,
    mut bodies: Query<(Entity, &mut Stepper, &GlobalTransform, Option<&Motion>)>,
    ctx: Res<SoundContext>,
    mut banks: ResMut<SoundBanks>,
    mut audio: ResMut<GoboAudio>,
    mut log: ResMut<StepLog>,
) {
    log.clock += time.delta_secs();
    let mut others = 0;
    for m in marks.read() {
        if !matches!(m.mark, Mark::StepLeft | Mark::StepRight) {
            continue;
        }
        let Ok((entity, mut who, at, motion)) = bodies.get_mut(m.entity) else { continue };
        if who.kind == StepKind::Beast {
            continue;
        }
        // a figure of a crowd walks as an idle clip, with no speed in its motion: its own pace is how fast it goes
        let speed = if who.kind == StepKind::Person { who.speed } else { motion.map_or(0.0, |m| m.speed) };
        // `step_now` turns the foot over: start from the other one
        who.foot = m.mark == Mark::StepLeft;
        let gait = if speed >= who.run_from { Gait::Run } else { Gait::Step };
        let is_hero = who.kind == StepKind::Hero;
        if !is_hero {
            others += 1;
        }
        step_now(&mut banks, &mut audio, &ctx, &mut log, entity, &mut who, gait, speed, at.translation(), is_hero || others <= OTHERS_PER_FRAME);
    }
    // actions: a roll, a jump, a slide
    for (entity, mut who, at, motion) in &mut bodies {
        let Some(motion) = motion else { continue };
        let now = motion.action().map(|a| a.0);
        if now == who.action {
            continue;
        }
        let before = who.action;
        who.action = now;
        let name = |c: usize| library().clips[c].name.clone();
        if let Some(c) = before
            && let (_, Some(gait)) = action_gaits(&name(c))
        {
            step_now(&mut banks, &mut audio, &ctx, &mut log, entity, &mut who, gait, 3.0, at.translation(), true);
        }
        if let Some(c) = now
            && let (Some(gait), _) = action_gaits(&name(c))
        {
            let speed = if gait == Gait::Run { TOP_SPEED } else { motion.speed.max(3.0) };
            step_now(&mut banks, &mut audio, &ctx, &mut log, entity, &mut who, gait, speed, at.translation(), true);
        }
    }
}

/// How fast a person of the crowd goes, from where it was: its motion has no speed (it walks as an idle clip), but the steps need one.
pub(crate) fn pace(time: Res<Time>, mut bodies: Query<(&mut Stepper, &GlobalTransform)>) {
    let dt = time.delta_secs().max(1e-4);
    for (mut who, at) in &mut bodies {
        if who.kind != StepKind::Person {
            continue;
        }
        let here = at.translation();
        let Some(before) = who.at.replace(here) else { continue };
        let moved = Vec2::new(here.x - before.x, here.z - before.z).length();
        who.speed = if moved > 4.0 { 0.0 } else { who.speed + (moved / dt - who.speed) * (1.0 - (-8.0 * dt).exp()) };
    }
}

/// A beast has no marks: a footfall comes every `stride` metres it goes.
pub(crate) fn beasts(
    time: Res<Time>,
    mut bodies: Query<(Entity, &mut Stepper, &GlobalTransform)>,
    ctx: Res<SoundContext>,
    mut banks: ResMut<SoundBanks>,
    mut audio: ResMut<GoboAudio>,
    mut log: ResMut<StepLog>,
) {
    let dt = time.delta_secs().max(1e-4);
    let mut others = 0;
    for (entity, mut who, at) in &mut bodies {
        if who.kind != StepKind::Beast {
            continue;
        }
        let here = at.translation();
        let Some(before) = who.at.replace(here) else { continue };
        let moved = Vec2::new(here.x - before.x, here.z - before.z).length();
        if moved > 4.0 || who.stride <= 0.0 {
            who.walked = 0.0;
            continue;
        }
        who.speed += (moved / dt - who.speed) * (1.0 - (-8.0 * dt).exp());
        who.walked += moved;
        let mut guard = 0;
        while who.walked >= who.stride && guard < 2 {
            who.walked -= who.stride;
            guard += 1;
            let speed = who.speed;
            let gait = if speed >= who.run_from { Gait::Run } else { Gait::Step };
            others += 1;
            step_now(&mut banks, &mut audio, &ctx, &mut log, entity, &mut who, gait, speed * (TOP_SPEED / 9.0), here, others <= OTHERS_PER_FRAME);
        }
    }
}

/// The noise number falls when nobody steps.
pub(crate) fn decay(time: Res<Time>, mut bodies: Query<&mut Stepper>) {
    let k = (-time.delta_secs() / NOISE_FALL).exp();
    for mut who in &mut bodies {
        if who.noise > 0.001 {
            who.noise *= k;
        } else if who.noise != 0.0 {
            who.noise = 0.0;
        }
    }
}

/// A footfall of one body asked from code that has the whole world (a script's `sound::land`, a debug step). False when the entity has no [`Stepper`].
pub fn step_in_world(world: &mut World, entity: Entity, gait: Gait, speed: f32) -> bool {
    let Some(at) = world.get::<GlobalTransform>(entity).map(|t| t.translation()) else { return false };
    let Some(mut who) = world.get::<Stepper>(entity).cloned() else { return false };
    let ctx = world.resource::<SoundContext>().clone();
    world.resource_scope::<SoundBanks, ()>(|world, mut banks| {
        world.resource_scope::<StepLog, ()>(|world, mut log| {
            let mut audio = world.resource_mut::<GoboAudio>();
            step_now(&mut banks, &mut audio, &ctx, &mut log, entity, &mut who, gait, speed, at, true);
        });
    });
    if let Some(mut stored) = world.get_mut::<Stepper>(entity) {
        stored.noise = who.noise;
        stored.steps = who.steps;
        stored.foot = who.foot;
    }
    true
}

/// The hero's stepper, if there is one.
pub fn hero_of(world: &mut World) -> Option<Entity> {
    world.query::<(Entity, &Stepper)>().iter(world).find(|(_, s)| s.kind == StepKind::Hero).map(|(e, _)| e)
}

/// A creature whose sound data says it steps gets its [`Stepper`] once the data is read.
pub(crate) fn adopt(mut commands: Commands, bodies: Query<(Entity, &crate::SoundBody, Option<&StepGrade>), Without<Stepper>>, assets: Res<Assets<crate::BodySound>>) {
    for (entity, body, grade) in &bodies {
        let Some(data) = assets.get(&body.0) else { continue };
        if data.step.stride > 0.0 && !data.voice.is_empty() {
            let mut stepper = Stepper::beast(&data.voice, data.step.stride, data.step.weight, data.step.grade_weight);
            if let Some(g) = grade {
                stepper.set_grade(g.0);
            }
            commands.entity(entity).insert(stepper);
        }
    }
}

/// How far up the grades a beast is (0 to 1), told by a script before or after the body is adopted; the stepper takes it when it is there.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct StepGrade(pub f32);

/// One line for the live panel: the hero's ground, outfit and how loud he is now.
pub fn hero_line(world: &World) -> String {
    let ctx = world.resource::<SoundContext>();
    let Some(mut query) = world.try_query::<&Stepper>() else { return String::new() };
    let Some(s) = query.iter(world).find(|s| s.kind == StepKind::Hero) else { return "steps    no hero body".into() };
    let o = &s.outfit;
    let ground = if s.is_held("ground") || ctx.surface.is_empty() { &s.ground } else { &ctx.surface };
    format!(
        "steps    on {}{}  sole {}  cloth {:.2} plate {:.2} mail {:.2} bag {:.2} belt {:.2}  noise {:.2}",
        if ground.is_empty() { "-" } else { ground },
        if ctx.wet > 0.35 { " (wet)" } else { "" },
        if o.sole.is_empty() { "bare" } else { &o.sole },
        o.cloth,
        o.plate,
        o.mail,
        o.bag,
        o.belt,
        s.noise
    )
}

/// What the steps are doing, in a few lines: the hero (ground, outfit, noise), the counts and the last footfalls. For the debug step `steps` and the dump.
pub fn report(world: &mut World) -> String {
    let ctx = world.resource::<SoundContext>().clone();
    let mut out = String::new();
    let hero = hero_of(world);
    if let Some(e) = hero
        && let Some(s) = world.get::<Stepper>(e)
    {
        let o = &s.outfit;
        let held = if s.held.is_empty() { String::new() } else { format!(" held {}", s.held.join(",")) };
        out.push_str(&format!(
            "steps: hero on `{}` wet {:.2} sole `{}` cloth {:.2} plate {:.2} mail {:.2} bag {:.2} belt {:.2} weight {:.2} noise {:.2} steps {}{held}\n",
            if s.is_held("ground") || ctx.surface.is_empty() { &s.ground } else { &ctx.surface },
            if s.is_held("wet") { s.wet } else { ctx.wet },
            o.sole, o.cloth, o.plate, o.mail, o.bag, o.belt, s.weight, s.noise, s.steps
        ));
    } else {
        out.push_str("steps: no hero stepper\n");
    }
    let mut bodies = [0usize; 3];
    for who in world.query::<&Stepper>().iter(world) {
        bodies[who.kind as usize] += 1;
    }
    out.push_str(&format!("  bodies: hero {} people {} beasts {}\n", bodies[1], bodies[0], bodies[2]));
    let log = world.resource::<StepLog>();
    out.push_str(&format!("  played: hero {} people {} beasts {}\n", log.counts[0], log.counts[1], log.counts[2]));
    for r in log.records.iter().rev().take(8).collect::<Vec<_>>().into_iter().rev() {
        out.push_str(&format!(
            "  {:6.2}s {:?} {} on {} {} noise {:.2}{} -> {}\n",
            r.at,
            r.kind,
            r.gait.name(),
            r.ground,
            if r.foot { "R" } else { "L" },
            r.noise,
            if r.heard { "" } else { " (not heard)" },
            r.banks.join(" ")
        ));
    }
    out
}
