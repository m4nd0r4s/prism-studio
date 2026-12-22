//! What the Studio's sound editor does with the engine: it loads the project's sound data (the text of the open documents wins over the disk),
//! plays a bank at a point round a listener that stands at the origin looking down -Z, and puts the listener in a space. All of it is plain
//! functions over the `World`, so that the tests run it headless.
use crate::{Play, SoundBanks, SpaceField, define_ducks, define_states, read_file};
use bevy::prelude::*;
use bevy_gobo::{EchoSettings, GoboAudio, ListenerRig, Place};

/// The entity the ears stand on in the editor.
#[derive(Component)]
pub struct EditorListener;

/// What `load` made of the files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Loaded {
    pub banks: usize,
    pub spaces: usize,
    /// `(file, what is wrong)` for the files that did not read.
    pub errors: Vec<(String, String)>,
}

/// Replaces the registry with the sound data in `files` (`(asset path, text)`), defines the mix states and ducks and tells the walls which spaces
/// there are. Nothing is loaded from disk until a bank is `prepare`d or played.
pub fn load(world: &mut World, files: &[(String, String)]) -> Loaded {
    let mut fresh = SoundBanks::default();
    let mut out = Loaded::default();
    for (name, text) in files {
        match read_file(name, text) {
            Ok(d) => fresh.add_data(d),
            Err(e) => out.errors.push((name.clone(), e)),
        }
    }
    fresh.impacts.sort_by(|a, b| (&a.tool, &a.target).cmp(&(&b.tool, &b.target)));
    out.banks = fresh.banks.len();
    out.spaces = fresh.spaces.len();
    if let Some(mut audio) = world.get_resource_mut::<GoboAudio>() {
        define_states(&mut audio, &fresh.mix);
        define_ducks(&mut audio, &fresh.mix);
    }
    if let Some(field) = world.get_resource::<SpaceField>() {
        field.set_spaces(fresh.spaces.values());
    }
    if let Some(mut old) = world.get_resource_mut::<SoundBanks>() {
        // the draw goes on from where it was, and a recording in progress goes on
        fresh.tap = old.tap.take();
        *old = fresh;
    } else {
        world.insert_resource(fresh);
    }
    ensure_listener(world);
    out
}

/// Loads the files of a bank before it is played (a decoded file is kept; the first play would wait for it).
pub fn prepare(world: &mut World, bank: &str) {
    let Some(b) = world.get_resource::<SoundBanks>().and_then(|k| k.bank(bank)) else { return };
    let files: Vec<String> = b.variations.iter().chain(b.layers.iter().flat_map(|l| l.variations.iter())).map(|v| v.file.clone()).collect();
    if let Some(mut audio) = world.get_resource_mut::<GoboAudio>() {
        for f in files {
            audio.preload(&f);
        }
    }
}

/// The ears stand on an entity at the origin, looking down -Z (the editor has cameras of its own that must not move them).
pub fn ensure_listener(world: &mut World) {
    let head = world.query_filtered::<Entity, With<EditorListener>>().iter(world).next().unwrap_or_else(|| world.spawn((EditorListener, Transform::default(), GlobalTransform::default())).id());
    if let Some(mut audio) = world.get_resource_mut::<GoboAudio>() {
        audio.set_listener(ListenerRig { head: Some(head), offset: Vec3::ZERO, facing: Some(head) });
    }
}

/// Puts the listener in a space (`""`: in the open): its echo and what its walls hold back.
pub fn listen_in(world: &mut World, space: &str) {
    let echo = world.get_resource::<SoundBanks>().and_then(|b| b.spaces.get(space)).map_or(EchoSettings::OPEN, |s| EchoSettings { room_size: s.echo.room_size, damping: s.echo.damping, width: s.echo.width, level_db: s.echo.level_db });
    if let Some(mut audio) = world.get_resource_mut::<GoboAudio>() {
        audio.set_echo(echo, 0.3);
    }
    if let Some(field) = world.get_resource::<SpaceField>() {
        field.set_listener(space);
    }
}

/// A number a bank reads (`force`, `wind`): the range its curves cover.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    pub from: f32,
    pub to: f32,
}

pub fn params_of(world: &World, bank: &str) -> Vec<ParamInfo> {
    let Some(b) = world.get_resource::<SoundBanks>().and_then(|k| k.bank(bank)) else { return Vec::new() };
    let mut out: Vec<ParamInfo> = Vec::new();
    for rule in &b.params {
        let (Some(first), Some(last)) = (rule.curve.first(), rule.curve.last()) else { continue };
        match out.iter_mut().find(|p| p.name == rule.name) {
            Some(p) => {
                p.from = p.from.min(first.0);
                p.to = p.to.max(last.0);
            }
            None => out.push(ParamInfo { name: rule.name.clone(), from: first.0, to: last.0 }),
        }
    }
    for v in b.variations.iter().chain(b.layers.iter().flat_map(|l| l.variations.iter())) {
        if let Some((name, from, to)) = &v.when {
            match out.iter_mut().find(|p| &p.name == name) {
                Some(p) => {
                    p.from = p.from.min(*from);
                    p.to = p.to.max(*to);
                }
                None => out.push(ParamInfo { name: name.clone(), from: *from, to: *to }),
            }
        }
    }
    for l in &b.layers {
        if !l.needs.is_empty() && !out.iter().any(|p| p.name == l.needs) {
            out.push(ParamInfo { name: l.needs.clone(), from: 0.0, to: 1.0 });
        }
    }
    out
}

/// What is sounding from an audition.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Heard {
    pub bank: String,
    /// The loop id of a looping bank (0: a one-shot).
    pub loop_id: u64,
    pub voice: u64,
    /// What the draw made of the ask, one line per sound.
    pub lines: Vec<String>,
}

fn play_of(point: Option<Vec3>, params: &[(String, f32)], walls: Option<bool>) -> Play {
    let mut p = Play::new();
    if let Some(at) = point {
        p.place = Place::At(at);
    }
    p.params = params.to_vec();
    p.walls = walls;
    p
}

fn describe(shots: &[crate::Shot]) -> Vec<String> {
    shots
        .iter()
        .map(|s| {
            let file = s.sound.path.rsplit('/').next().unwrap_or(&s.sound.path);
            let db = 20.0 * s.sound.volume.max(1e-4).log10();
            let delay = if s.delay > 0.0 { format!(" · after {:.2} s", s.delay) } else { String::new() };
            format!("{file} · {db:+.1} dB · pitch {:.2}{delay}", s.sound.pitch)
        })
        .collect()
}

/// What the draw would play for this ask, without playing it (the same draw the next play makes when nothing else plays in between).
pub fn plan(world: &World, bank: &str, point: Option<Vec3>, params: &[(String, f32)]) -> Vec<String> {
    let Some(banks) = world.get_resource::<SoundBanks>() else { return Vec::new() };
    let mut copy = banks.clone();
    copy.tap = None;
    describe(&copy.plan(bank, &play_of(point, params, None)))
}

/// Plays a bank (a loop starts and keeps going until `stop`).
pub fn start(world: &mut World, bank: &str, point: Option<Vec3>, params: &[(String, f32)], walls: bool) -> Heard {
    let play = play_of(point, params, Some(walls));
    let lines = plan(world, bank, point, params);
    let looping = world.get_resource::<SoundBanks>().and_then(|b| b.bank(bank)).is_some_and(|b| b.looping);
    let mut heard = Heard { bank: bank.to_string(), lines, ..default() };
    world.resource_scope::<SoundBanks, ()>(|world, mut banks| {
        let mut audio = world.resource_mut::<GoboAudio>();
        if looping {
            heard.loop_id = banks.start_loop(&mut audio, bank, &play);
        } else {
            heard.voice = banks.play(&mut audio, bank, &play);
        }
    });
    heard
}

/// A loop follows the source and the numbers.
pub fn update(world: &mut World, heard: &Heard, point: Option<Vec3>, params: &[(String, f32)]) {
    if heard.loop_id == 0 {
        return;
    }
    let play = play_of(point, params, None);
    world.resource_scope::<SoundBanks, ()>(|world, mut banks| {
        let mut audio = world.resource_mut::<GoboAudio>();
        banks.set_loop(&mut audio, heard.loop_id, &play);
        if let Some(p) = point {
            banks.move_loop(&mut audio, heard.loop_id, p);
        }
    });
}

pub fn stop(world: &mut World, heard: &Heard) {
    if heard.loop_id == 0 {
        return;
    }
    world.resource_scope::<SoundBanks, ()>(|world, mut banks| {
        let mut audio = world.resource_mut::<GoboAudio>();
        banks.stop_loop(&mut audio, heard.loop_id, 0.25);
    });
}

/// A file played as it is (no bank): the ▶ of a waveform.
pub fn play_file(world: &mut World, file: &str) -> u64 {
    let Some(mut audio) = world.get_resource_mut::<GoboAudio>() else { return 0 };
    audio.play_sound(bevy_gobo::Sound::new(file).on(bevy_gobo::Channel::Interface))
}

/// Starts or stops the recording of what the registry plays (`Record` tab): the events are kept in order.
pub fn record(world: &mut World, on: bool) -> Option<Vec<crate::TapEvent>> {
    let mut banks = world.get_resource_mut::<SoundBanks>()?;
    if on {
        banks.tap = Some(Vec::new());
        None
    } else {
        banks.tap.take()
    }
}

/// The names of the spaces and of the mix states, for the pickers.
pub fn names(world: &World) -> (Vec<String>, Vec<String>) {
    let Some(b) = world.get_resource::<SoundBanks>() else { return (Vec::new(), Vec::new()) };
    (b.spaces.keys().cloned().collect(), b.mix.states.iter().map(|s| s.name.clone()).collect())
}
