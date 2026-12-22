//! The Gobo module `sound`: what scripts call. A bank is named by its id (`hit.flesh`); where it is heard comes with the call: at a point,
//! on an entity (it follows), or nowhere (the hero's own sounds and the interface).
use crate::bank::Play;
use crate::{SoundContext, SoundBanks, play_in_world};
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, HostCtx, Place};
use gobo::core::schema::Value;

fn v3(v: &Value) -> Vec3 {
    match v {
        Value::Vec(c) if c.len() >= 3 => Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32),
        _ => Vec3::ZERO,
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        _ => String::new(),
    }
}

fn entity(v: &Value) -> Option<Entity> {
    match v {
        Value::Int(bits) => Some(Entity::from_bits(*bits as u64)),
        _ => None,
    }
}

fn number(v: &Value) -> f32 {
    match v {
        Value::Float(f) => *f as f32,
        Value::Int(i) => *i as f32,
        _ => 0.0,
    }
}

/// `{"force": 0.5}` as parameters.
fn params(v: &Value, mut play: Play) -> Play {
    if let Value::Map(pairs) = v {
        for (k, val) in pairs {
            if let Value::Str(name) = k {
                play = play.with(name, number(val));
            }
        }
    }
    play
}

fn run(ctx: &mut HostCtx, bank: &str, play: Play) -> i64 {
    play_in_world(ctx.world(), bank, &play) as i64
}

pub struct SoundApi;

/// Sounds as data: banks, 3D, loops, the mix.
#[gobo::module(name = "sound", ctx = HostCtx)]
impl SoundApi {
    /// Play a bank at a point of the world: it has a side and fades with distance.
    #[gobo(values, sig = "(bank: string, at: Vec3)")]
    pub fn play(ctx: &mut HostCtx, bank: Value, at: Value) {
        run(ctx, &text(&bank), Play::new().at(v3(&at)));
    }
    /// Play a bank on an entity: the sound follows it.
    #[gobo(values, sig = "(bank: string, e: Entity)")]
    pub fn play_on(ctx: &mut HostCtx, bank: Value, e: Value) {
        run(ctx, &text(&bank), Play::new().place(entity(&e).map_or(Place::None, Place::On)));
    }
    /// Play a bank with no place: the hero's own sound, heard in front at its volume.
    pub fn local(ctx: &mut HostCtx, bank: String) {
        run(ctx, &bank, Play::new());
    }
    /// Play a bank on the interface channel (no place).
    pub fn ui(ctx: &mut HostCtx, bank: String) {
        run(ctx, &bank, Play::new().channel(crate::SoundChannel::Interface));
    }
    /// Play a bank at a point with numbers it reads (`{"force": 0.8, "heat": 0.5}`): the bank's curves say what they do.
    #[gobo(values, sig = "(bank: string, at: Vec3, params: Map<string, float>)")]
    pub fn with(ctx: &mut HostCtx, bank: Value, at: Value, values: Value) {
        run(ctx, &text(&bank), params(&values, Play::new().at(v3(&at))));
    }
    /// The same on an entity.
    #[gobo(values, sig = "(bank: string, e: Entity, params: Map<string, float>)")]
    pub fn with_on(ctx: &mut HostCtx, bank: Value, e: Value, values: Value) {
        run(ctx, &text(&bank), params(&values, Play::new().place(entity(&e).map_or(Place::None, Place::On))));
    }
    /// The same with no place.
    #[gobo(values, sig = "(bank: string, params: Map<string, float>)")]
    pub fn with_local(ctx: &mut HostCtx, bank: Value, values: Value) {
        run(ctx, &text(&bank), params(&values, Play::new()));
    }
    /// A blow: the tool's class (`iron`, `wood`, `fist`), the target's (`flesh`, `hide`, `shell`...), how hard (0 to 1), where, and its mark (`plain`, `weak`, `crit`, `heavy`): the rules of the game pick the banks.
    #[gobo(values, sig = "(tool: string, target: string, force: float, at: Vec3, mark: string)")]
    pub fn impact(ctx: &mut HostCtx, tool: Value, target: Value, force: Value, at: Value, mark: Value) {
        impact_with(ctx, &text(&tool), &text(&target), number(&force), Place::At(v3(&at)), &text(&mark));
    }
    /// A blow on something that moves: the sound follows the entity.
    #[gobo(values, sig = "(tool: string, target: string, force: float, e: Entity, mark: string)")]
    pub fn impact_on(ctx: &mut HostCtx, tool: Value, target: Value, force: Value, e: Value, mark: Value) {
        impact_with(ctx, &text(&tool), &text(&target), number(&force), entity(&e).map_or(Place::None, Place::On), &text(&mark));
    }
    /// A blow with no place (the hero's own).
    pub fn impact_local(ctx: &mut HostCtx, tool: String, target: String, force: f64, mark: String) {
        impact_with(ctx, &tool, &target, force as f32, Place::None, &mark);
    }
    /// A blow with the numbers the classes read besides the eight properties (`{"edge": 1.0}` for a cutting edge, `{"soft": 0.8}` for hot metal, `{"drop": 1.0}` for a thing let fall);
    /// `mark` can also be `rub` (a tool dragged over the target) or empty.
    #[gobo(values, sig = "(tool: string, target: string, force: float, params: Map<string, float>, at: Vec3, mark: string)")]
    pub fn blow(ctx: &mut HostCtx, tool: Value, target: Value, force: Value, values: Value, at: Value, mark: Value) {
        blow_with(ctx, &text(&tool), &text(&target), number(&force), &values, Place::At(v3(&at)), &text(&mark));
    }
    /// The same on something that moves: the sound follows the entity.
    #[gobo(values, sig = "(tool: string, target: string, force: float, params: Map<string, float>, e: Entity, mark: string)")]
    pub fn blow_on(ctx: &mut HostCtx, tool: Value, target: Value, force: Value, values: Value, e: Value, mark: Value) {
        blow_with(ctx, &text(&tool), &text(&target), number(&force), &values, entity(&e).map_or(Place::None, Place::On), &text(&mark));
    }
    /// The same with no place (the hero's own, a bench in front of the hero).
    #[gobo(values, sig = "(tool: string, target: string, force: float, params: Map<string, float>, mark: string)")]
    pub fn blow_local(ctx: &mut HostCtx, tool: Value, target: Value, force: Value, values: Value, mark: Value) {
        blow_with(ctx, &text(&tool), &text(&target), number(&force), &values, Place::None, &text(&mark));
    }
    /// Start a looping bank at a point. Gives the loop id for `loop_set` and `stop`.
    #[gobo(values, sig = "(bank: string, at: Vec3) -> int")]
    pub fn loop_at(ctx: &mut HostCtx, bank: Value, at: Value) -> i64 {
        start(ctx, &text(&bank), Play::new().at(v3(&at)))
    }
    /// Start a looping bank on an entity: it follows.
    #[gobo(values, sig = "(bank: string, e: Entity) -> int")]
    pub fn loop_on(ctx: &mut HostCtx, bank: Value, e: Value) -> i64 {
        start(ctx, &text(&bank), Play::new().place(entity(&e).map_or(Place::None, Place::On)))
    }
    /// Start a looping bank with no place.
    pub fn loop_local(ctx: &mut HostCtx, bank: String) -> i64 {
        start(ctx, &bank, Play::new())
    }
    /// Give a loop the numbers its bank reads (`{"fire": 0.7}`).
    #[gobo(values, sig = "(id: int, params: Map<string, float>)")]
    pub fn loop_set(ctx: &mut HostCtx, id: Value, values: Value) {
        let Value::Int(id) = id else { return };
        let play = params(&values, Play::new());
        ctx.world().resource_scope::<SoundBanks, ()>(|world, mut banks| {
            let mut audio = world.resource_mut::<GoboAudio>();
            banks.set_loop(&mut audio, id as u64, &play);
        });
    }
    /// Fade a loop out over `fade` seconds and end it.
    pub fn stop(ctx: &mut HostCtx, id: i64, fade: f64) {
        ctx.world().resource_scope::<SoundBanks, ()>(|world, mut banks| {
            let mut audio = world.resource_mut::<GoboAudio>();
            banks.stop_loop(&mut audio, id as u64, fade as f32);
        });
    }
    /// Give a creature its sound data (the `sound` section of a creature file): what a blow on it feels like and its voice. Call it where the creature gets its other sections.
    pub fn attach(ctx: &mut HostCtx, e: gobo::EntityId, path: String) {
        let handle = ctx.world().resource::<AssetServer>().load::<crate::BodySound>(path);
        if let Ok(mut owner) = ctx.world().get_entity_mut(Entity::from_bits(e.0)) {
            owner.insert(crate::SoundBody(handle));
        }
    }
    /// The class of a creature's body as a target of blows (empty until its data has loaded, or when it has none).
    pub fn body_material(ctx: &mut HostCtx, e: gobo::EntityId) -> String {
        body_of(ctx.world(), e).map(|b| b.material).unwrap_or_default()
    }
    /// The voice of a creature: its banks are `creature.<voice>.*` (empty: it has none).
    pub fn body_voice(ctx: &mut HostCtx, e: gobo::EntityId) -> String {
        body_of(ctx.world(), e).map(|b| b.voice).unwrap_or_default()
    }
    /// How loud a body is right now, the number a creature could hear: 0 silent, about 1 a boot on hard ground at a walk, up to 2 for armour at a run. 0 when it makes no steps.
    pub fn noise(ctx: &mut HostCtx, e: gobo::EntityId) -> f64 {
        ctx.world().get::<crate::Stepper>(Entity::from_bits(e.0)).map_or(0.0, |s| f64::from(s.noise))
    }
    /// How far up the grades a beast is (0 the lowest, 1 the highest): the heavier it is, the harder it steps.
    pub fn set_grade(ctx: &mut HostCtx, e: gobo::EntityId, share: f64) {
        let entity = Entity::from_bits(e.0);
        let world = ctx.world();
        if let Some(mut s) = world.get_mut::<crate::Stepper>(entity) {
            s.set_grade(share as f32);
        }
        if let Ok(mut e) = world.get_entity_mut(entity) {
            e.insert(crate::steps::StepGrade(share as f32));
        }
    }
    /// A body comes down hard (a fall the game makes itself): `force` 0 to 1.
    pub fn land(ctx: &mut HostCtx, e: gobo::EntityId, force: f64) {
        crate::steps::step_in_world(ctx.world(), Entity::from_bits(e.0), crate::steps::Gait::Land, crate::steps::TOP_SPEED * force.clamp(0.0, 1.0) as f32);
    }
    /// A creature makes one of its calls (`idle`, `alert`, `hunt`, `attack`, `hurt`, `flee`, `die`, `hungry`, `fed`, `digest`, `warn`, `feint`): its bank `creature.<voice>.<call>` plays from it,
    /// with its grade, level and life as numbers. False when nothing sounded (no such bank, too soon after the last, the zoo's cap).
    pub fn voice(ctx: &mut HostCtx, e: gobo::EntityId, call: String) -> bool {
        crate::voice::call_in_world(ctx.world(), Entity::from_bits(e.0), &call, &[]) > 0
    }
    /// The same with numbers the bank reads (`{"power": 0.8}`).
    #[gobo(values, sig = "(e: Entity, call: string, params: Map<string, float>) -> bool")]
    pub fn voice_with(ctx: &mut HostCtx, e: Value, call: Value, values: Value) -> bool {
        let Some(entity) = entity(&e) else { return false };
        let mut extra = Vec::new();
        if let Value::Map(pairs) = &values {
            for (k, val) in pairs {
                if let Value::Str(name) = k {
                    extra.push((name.clone(), number(val)));
                }
            }
        }
        crate::voice::call_in_world(ctx.world(), entity, &text(&call), &extra) > 0
    }
    /// What a creature is doing: `calm`, `hunt`, `flee` or `dead`. Noticing the hero (calm to hunt) and the run (flee) have a call of their own; the calls of a day follow the mood.
    pub fn voice_mood(ctx: &mut HostCtx, e: gobo::EntityId, mood: String) {
        if let Some(m) = crate::voice::Mood::parse(&mood) {
            crate::voice::set_mood_in_world(ctx.world(), Entity::from_bits(e.0), m);
        }
    }
    /// What a creature's belly says: `normal`, `hungry`, `fed` or `digest` (holding a tier: a hum that carries).
    pub fn voice_belly(ctx: &mut HostCtx, e: gobo::EntityId, belly: String) {
        if let Some(b) = crate::voice::Belly::parse(&belly) {
            crate::voice::set_belly_in_world(ctx.world(), Entity::from_bits(e.0), b);
        }
    }
    /// The health a creature has left (0 to 1) and its level: the numbers its hurt and dying calls read.
    pub fn voice_life(ctx: &mut HostCtx, e: gobo::EntityId, life: f64, level: f64) {
        crate::voice::set_life_in_world(ctx.world(), Entity::from_bits(e.0), life as f32, level as f32);
    }
    /// A mark of the animation (`melt_start`, `melt_end`, `paw`, `swell`): the bank `creature.<voice>.mark.<name>` plays from the creature, if the species has it.
    pub fn mark(ctx: &mut HostCtx, e: gobo::EntityId, name: String) -> bool {
        crate::voice::mark_in_world(ctx.world(), Entity::from_bits(e.0), &name) > 0
    }
    /// The ids of every bank, in order (the debug panel lists them).
    pub fn bank_ids(ctx: &mut HostCtx) -> Vec<String> {
        ctx.world().resource::<SoundBanks>().banks.keys().cloned().collect()
    }
    /// Is there a bank with this id?
    pub fn has(ctx: &mut HostCtx, bank: String) -> bool {
        ctx.world().resource::<SoundBanks>().bank(&bank).is_some()
    }
    /// Move the mix to a named state over `fade` seconds (`normal`, `fight`, `notebook`, `craft`, `death`, `scene`, `pause`, or the game's own).
    pub fn snapshot(ctx: &mut HostCtx, name: String, fade: f64) -> bool {
        ctx.world().resource_mut::<GoboAudio>().set_state(&name, fade as f32)
    }
    /// The state the mix is in.
    pub fn snapshot_name(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<GoboAudio>().state_name().to_string()
    }
    /// Writes a line of the game's own to the sound log when it is on (`note mark Hit`): the tests read the moments of the game next to the sounds.
    pub fn note(ctx: &mut HostCtx, text: String) {
        let now = ctx.world().resource::<Time<Real>>().elapsed_secs();
        ctx.world().resource_mut::<GoboAudio>().log_line(format!("{now:.3} note {text}"));
    }
    /// Start a duck of the mix (`hero_hurt`, `stinger`...): its channels go down for a moment and come back. False when there is no such duck.
    pub fn duck(ctx: &mut HostCtx, name: String) -> bool {
        ctx.world().resource_mut::<GoboAudio>().duck(&name)
    }
    /// Turn the subtitles of the important sounds on or off (the game keeps the choice in the preferences).
    pub fn set_subtitles(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<crate::Subtitles>().set_on(on);
    }
    /// Are the subtitles on?
    pub fn subtitles_on(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<crate::Subtitles>().on
    }
    /// How many subtitle lines are written now (at most four).
    pub fn subtitle_count(ctx: &mut HostCtx) -> i64 {
        ctx.world().resource::<crate::Subtitles>().lines.len() as i64
    }
    /// The words of the line `i`, with the arrow of its side (`< Boar snorts`, `Heavy steps (far)`); empty when there is no such line.
    pub fn subtitle(ctx: &mut HostCtx, i: i64) -> String {
        ctx.world().resource::<crate::Subtitles>().lines.get(i.max(0) as usize).map(|l| l.line()).unwrap_or_default()
    }
    /// How visible the line `i` is, 1 down to 0 as it goes.
    pub fn subtitle_alpha(ctx: &mut HostCtx, i: i64) -> f64 {
        ctx.world().resource::<crate::Subtitles>().lines.get(i.max(0) as usize).map_or(0.0, |l| f64::from(l.alpha()))
    }
    /// Tell the sound a fact of where the hero is (a hand that holds it, the debug panel, wins): `zone`, `ring`, `space`, `surface`, `wet`, `danger`, `hunted`, `candle`, `raining`, `hour`. False when the name is not one.
    pub fn set_context(ctx: &mut HostCtx, key: String, value: String) -> bool {
        ctx.world().resource_mut::<SoundContext>().tell(&key, &value).is_ok()
    }
    /// A fact of the context as text.
    pub fn context(ctx: &mut HostCtx, key: String) -> String {
        ctx.world().resource::<SoundContext>().get(&key)
    }
    /// Turn a cue of the music on or off (the score's states ask for cues: `theme` on the title and the creator, `craft` at a bench, `master` after a rank, `dead` at the fall).
    pub fn music_cue(ctx: &mut HostCtx, name: String, on: bool) {
        ctx.world().resource_mut::<crate::MusicDirector>().cue(&name, on);
    }
    /// Turn a cue of the music on for `seconds` (it goes off by itself).
    pub fn music_cue_for(ctx: &mut HostCtx, name: String, seconds: f64) {
        ctx.world().resource_mut::<crate::MusicDirector>().cue_for(&name, seconds as f32);
    }
    /// Play a stinger of the score (`place`, `technique`, `delivered`, `rank`, `masterpiece`, `burn`, `die`) over the music. False when it is not there or it was just played.
    pub fn stinger(ctx: &mut HostCtx, name: String) -> bool {
        crate::music::stinger_in_world(ctx.world(), &name)
    }
    /// The state of the score that plays now (`explore`, `fight`, `theme`...), empty in silence.
    pub fn music_state(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<crate::MusicDirector>().state.clone()
    }
    /// The tension of the music, 0 calm to 1 the foe on you.
    pub fn music_tension(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<crate::MusicDirector>().tension)
    }
    /// A step of a hands-free test (`play`, `impact`, `snapshot`, `context`, `expect`, `dump`, `level`, `capture`): what it says. See `PV_DO` of the game.
    pub fn debug(ctx: &mut HostCtx, verb: String, arg: String) -> String {
        crate::debug::run(ctx.world(), &verb, &arg)
    }
}

fn body_of(world: &World, e: gobo::EntityId) -> Option<crate::BodySound> {
    let body = world.get::<crate::SoundBody>(Entity::from_bits(e.0))?;
    world.resource::<Assets<crate::BodySound>>().get(&body.0).cloned()
}

fn start(ctx: &mut HostCtx, bank: &str, play: Play) -> i64 {
    ctx.world().resource_scope::<SoundBanks, i64>(|world, mut banks| {
        let mut audio = world.resource_mut::<GoboAudio>();
        banks.start_loop(&mut audio, bank, &play) as i64
    })
}

fn blow_with(ctx: &mut HostCtx, tool: &str, target: &str, force: f32, extra: &Value, place: Place, mark: &str) {
    let mut blow = crate::Blow::new(tool, target, force).mark(if mark == "plain" { "" } else { mark });
    if let Value::Map(pairs) = extra {
        for (k, val) in pairs {
            if let Value::Str(name) = k {
                blow = blow.with(name, number(val));
            }
        }
    }
    crate::blow_in_world(ctx.world(), &blow, place);
}

/// A blow: the rule of the pair gives the bank of the body, and a bank for each mark that is on.
pub fn impact_with(ctx: &mut HostCtx, tool: &str, target: &str, force: f32, place: Place, mark: &str) -> i64 {
    crate::impact_in_world(ctx.world(), tool, target, force, place, mark) as i64
}
