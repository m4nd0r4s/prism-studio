//! The sound editor (S9): the **Sound** panel.
//!
//! The sound data are Studio data assets: each `*.sound.data.ron`, `.space`, `.surface`… opens in the Data view with typed controls (the reflected
//! types of `prism_sound` are registered in the Studio). This panel adds what a data view cannot:
//!
//! * **Library**: every sound file of the project by section (banks, spaces, ambience, grounds, impacts, voices as a matrix of the twelve calls,
//!   music, mix), with the `prism check` problems of each, and for the selected one: the waveform and spectrogram of its sound files with ▶, who
//!   uses it, what it names, and *Edit* (the Data view);
//! * **Audition**: a bank played through the game's own engine (`prism_sound` and `bevy_gobo` run inside the Studio): its numbers as sliders, a pad
//!   to drag the source round the listener, the walls, HRTF, a space's echo, a mix state, and what the draw made of each play;
//! * **Mixer**: the console, of this engine or of the running game (read over the link): buses, meters, loudness (LUFS), voices, ducks, the
//!   facts of the context, mute and solo;
//! * **Record**: what plays is recorded as the draw made it and rendered offline to a WAV under `.prism/recordings/`, with its picture.
//!
//! The engine's meters and the loudness analyser cost CPU, so they run only while the Mixer is on screen (`SoundLive.wanted`, and the game's the
//! same over the link).

mod view;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use prism_sound::audition::{self, Heard, ParamInfo};
use prism_sound::live::SoundLive;
use prism_studio_core::check::{CheckReport, Problem};
use prism_studio_core::play::PlayState;
use prism_studio_core::project::Project;
use prism_studio_core::sound::analysis;
use prism_studio_core::sound::{Entry, Kind, Library, Section};
use prism_studio_core::thumbs::Thumb;

use crate::commands::StudioCommand;
use crate::model::Studio;

pub use view::{build_page, plugin};

/// The Sound panel's id.
pub const PANEL: &str = "studio.sound";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Library,
    Audition,
    Mixer,
    Record,
}

/// Where the Mixer reads: this engine, or the running game over the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Studio,
    Game,
}

/// A slider of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    /// The n-th number the audition's bank reads.
    Param(usize),
    /// A bus of the mix.
    Bus(usize),
}

/// What the panel's controls do.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundCmd {
    Tab(Tab),
    Section(Section),
    /// A sound data file selected in the library (its project-relative path).
    Select(String),
    /// Open the selected file in its document (the Data view).
    Edit(String),
    /// Read the project's sound files and the `prism check` rules again.
    Refresh,
    /// A bank to audition: go to the Audition tab with it.
    Target(String),
    /// ▶ of a sound file (an asset path), as it is.
    File(String),
    Play,
    Stop,
    Walls(bool),
    Hrtf(bool),
    /// The space the listener stands in (`""`: the open).
    Space(String),
    /// A mix state.
    State(String),
    /// The source on the pad, in metres from the listener: x to the right, z forward (negative z is in front).
    Pad(f32, f32),
    Knob(Knob, f32),
    Source(Source),
    /// A verb of the console (`mute beds`, `duck fight`…), run in this engine or in the game.
    Verb(String),
    Record,
    StopRecord,
    /// Play what was recorded.
    PlayRecording,
}

/// A picture of a sound file and what it measures.
#[derive(Clone, Debug)]
pub struct Picture {
    pub image: Handle<Image>,
    pub rate: u32,
    pub channels: usize,
    pub seconds: f32,
    pub lufs: f32,
    pub peak_db: f32,
}

#[derive(Clone, Debug)]
pub enum Slot {
    Loading,
    Ready(Picture),
    Failed(String),
}

type Made = Vec<(String, Result<(Thumb, [f32; 5]), String>)>;

/// What a recording is.
#[derive(Clone, Debug)]
pub struct Recorded {
    /// Project-relative path of the WAV.
    pub file: String,
    pub seconds: f32,
}

#[derive(Default)]
pub struct Recording {
    pub on: bool,
    pub since: Option<Instant>,
    pub rendering: bool,
    pub last: Option<Recorded>,
    pub note: String,
}

type RenderDone = Arc<Mutex<Option<Result<(PathBuf, f32), String>>>>;

/// The panel's state (`Studio.sound`).
pub struct SoundView {
    pub tab: Tab,
    pub section: Section,
    /// The selected file (project-relative).
    pub selected: Option<String>,
    pub library: Library,
    pub problems: Vec<Problem>,
    problems_task: Arc<Mutex<Option<Vec<Problem>>>>,
    problems_running: bool,
    /// What the library was read from: changes when a sound document or the files change.
    sig: u64,
    scanned: bool,
    pub pictures: HashMap<String, Slot>,
    made: Arc<Mutex<Made>>,
    /// The bank on the Audition tab.
    pub target: Option<String>,
    pub params: Vec<(ParamInfo, f32)>,
    /// The source's place, metres: x right, z forward (negative z is in front of the listener).
    pub pad: Vec2,
    pub walls: bool,
    pub hrtf: bool,
    pub space: String,
    pub state: String,
    pub spaces: Vec<String>,
    pub states: Vec<String>,
    pub heard: Option<Heard>,
    /// What the draw made of the last play (one line per sound), or what the engine said.
    pub says: Vec<String>,
    pub source: Source,
    pub board: SoundLive,
    pub game_ready: bool,
    /// The engine was loaded with `n` banks, and `errors` files did not read.
    pub engine_banks: usize,
    pub engine_errors: Vec<(String, String)>,
    pub rec: Recording,
    render_done: RenderDone,
    pub queue: Vec<SoundCmd>,
    /// Moves when the page must be built again.
    pub rev: u64,
    /// Moves when the meters moved (the bars follow without a rebuild).
    pub meter_rev: u64,
    pub shown: bool,
    next_command: u64,
    board_at: Option<Instant>,
    game_rev: u64,
}

impl Default for SoundView {
    fn default() -> Self {
        Self {
            tab: Tab::Library,
            section: Section::Banks,
            selected: None,
            library: Library::default(),
            problems: Vec::new(),
            problems_task: Arc::default(),
            problems_running: false,
            sig: 0,
            scanned: false,
            pictures: HashMap::new(),
            made: Arc::default(),
            target: None,
            params: Vec::new(),
            pad: Vec2::new(3.0, -2.0),
            walls: true,
            hrtf: false,
            space: String::new(),
            state: String::new(),
            spaces: Vec::new(),
            states: Vec::new(),
            heard: None,
            says: Vec::new(),
            source: Source::Studio,
            board: SoundLive::default(),
            game_ready: false,
            engine_banks: 0,
            engine_errors: Vec::new(),
            rec: Recording::default(),
            render_done: Arc::default(),
            queue: Vec::new(),
            rev: 1,
            meter_rev: 0,
            shown: false,
            next_command: 1,
            board_at: None,
            game_rev: 0,
        }
    }
}

impl SoundView {
    pub fn selected_entry(&self) -> Option<&Entry> {
        let doc = self.selected.as_ref()?;
        self.library.entries.iter().find(|e| e.doc() == *doc)
    }

    /// The problems `prism check` finds in a file (by asset path).
    pub fn problems_of(&self, rel: &str) -> Vec<&Problem> {
        self.problems
            .iter()
            .filter(|p| p.file.as_deref() == Some(rel))
            .collect()
    }

    /// The params of the bank, the slider's number n and its value.
    pub fn param(&self, n: usize) -> Option<&(ParamInfo, f32)> {
        self.params.get(n)
    }

    /// The pad's source as a point of the world: the listener looks down -Z.
    pub fn point(&self) -> Vec3 {
        Vec3::new(self.pad.x, 0.0, self.pad.y)
    }
}

impl Studio {
    /// The Sound panel's commands: noted here, done in [`sync`] (they need the engine, which is in the world).
    pub fn run_sound(&mut self, c: &SoundCmd) {
        let v = &mut self.sound;
        match c {
            SoundCmd::Tab(t) => {
                v.tab = *t;
                v.rev += 1;
            }
            SoundCmd::Section(s) => {
                v.section = *s;
                v.rev += 1;
            }
            SoundCmd::Select(doc) => {
                v.selected = Some(doc.clone());
                v.rev += 1;
            }
            SoundCmd::Pad(x, z) => {
                v.pad = Vec2::new(*x, *z);
                v.queue.push(c.clone());
            }
            SoundCmd::Knob(k, value) => {
                if let Knob::Param(i) = k
                    && let Some(p) = v.params.get_mut(*i)
                {
                    p.1 = *value;
                }
                v.queue.push(c.clone());
            }
            SoundCmd::Source(s) => {
                v.source = *s;
                v.rev += 1;
            }
            _ => v.queue.push(c.clone()),
        }
    }
}

fn signature(studio: &Studio) -> u64 {
    use std::hash::{Hash, Hasher};
    let Some(s) = studio.session() else { return 0 };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.project().root().hash(&mut h);
    for d in s.docs().iter() {
        if Kind::of_path(d.rel()).is_some() {
            (d.rel(), d.revision()).hash(&mut h);
        }
    }
    h.finish()
}

fn overlay_of(studio: &Studio) -> BTreeMap<String, String> {
    let Some(s) = studio.session() else {
        return BTreeMap::new();
    };
    s.docs()
        .iter()
        .filter(|d| Kind::of_path(d.rel()).is_some())
        .map(|d| (d.rel().to_string(), d.text().to_string()))
        .collect()
}

fn image_of(images: &mut Assets<Image>, t: &Thumb) -> Handle<Image> {
    images.add(Image::new(
        Extent3d {
            width: t.width,
            height: t.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        (*t.rgba).clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

pub const PICTURE_W: u32 = 420;
pub const PICTURE_H: u32 = 96;

fn spawn_picture(view: &mut SoundView, key: String, path: PathBuf) {
    view.pictures.insert(key.clone(), Slot::Loading);
    let made = view.made.clone();
    std::thread::spawn(move || {
        let result = analysis::decode(&path).map(|d| {
            let l = analysis::loudness(&d);
            (
                analysis::picture(&d, PICTURE_W, PICTURE_H),
                [
                    d.rate as f32,
                    d.channels.len() as f32,
                    d.seconds(),
                    l.lufs,
                    l.peak_db,
                ],
            )
        });
        made.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((key, result));
    });
}

pub(crate) fn parse_board(v: &serde_json::Value) -> SoundLive {
    let f =
        |x: &serde_json::Value, k: &str| x.get(k).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
    let s = |x: &serde_json::Value, k: &str| {
        x.get(k).and_then(|n| n.as_str()).unwrap_or("").to_string()
    };
    let b = |x: &serde_json::Value, k: &str| x.get(k).and_then(|n| n.as_bool()).unwrap_or(false);
    let u = |x: &serde_json::Value, k: &str| x.get(k).and_then(|n| n.as_u64()).unwrap_or(0);
    let list = |k: &str| {
        v.get(k)
            .and_then(|a| a.as_array())
            .cloned()
            .unwrap_or_default()
    };
    let meter = |x: &serde_json::Value| prism_sound::live::LiveMeter {
        name: s(x, "name"),
        left: f(x, "left"),
        right: f(x, "right"),
        voices: u(x, "voices") as u32,
        muted: b(x, "muted"),
        solo: b(x, "solo"),
    };
    let pair = |x: &serde_json::Value| prism_sound::live::Pair {
        key: s(x, "key"),
        value: s(x, "value"),
    };
    SoundLive {
        wanted: b(v, "wanted"),
        seq: u(v, "seq"),
        state: s(v, "state"),
        momentary_lufs: f(v, "momentary_lufs"),
        short_term_lufs: f(v, "short_term_lufs"),
        true_peak_db: f(v, "true_peak_db"),
        voices_now: u(v, "voices_now") as u32,
        voices_most: u(v, "voices_most") as u32,
        stolen: u(v, "stolen"),
        dropped: u(v, "dropped"),
        limited: u(v, "limited"),
        hrtf: b(v, "hrtf"),
        buses: list("buses")
            .iter()
            .map(|x| prism_sound::live::LiveBus {
                name: s(x, "name"),
                volume: f(x, "volume"),
                muted: b(x, "muted"),
            })
            .collect(),
        groups: list("groups").iter().map(meter).collect(),
        channels: list("channels").iter().map(meter).collect(),
        voices: list("voices")
            .iter()
            .map(|x| prism_sound::live::LiveVoice {
                id: u(x, "id"),
                bank: s(x, "bank"),
                channel: s(x, "channel"),
                priority: f(x, "priority") as i32,
                distance: f(x, "distance"),
                audible: f(x, "audible"),
            })
            .collect(),
        context: list("context").iter().map(pair).collect(),
        ducks: list("ducks").iter().map(pair).collect(),
        music: s(v, "music"),
        subtitles: list("subtitles")
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        command: String::new(),
        done: u(v, "done"),
        reply: s(v, "reply"),
    }
}

/// Runs every frame: does what the panel was asked, reads the engine and the game while the panel is on screen, and keeps the meters off when it is not.
pub fn sync(world: &mut World) {
    let shown = world
        .get_resource::<crate::dock::DockState>()
        .is_some_and(|d| d.shown(PANEL));
    let was_shown = world.resource::<Studio>().sound.shown;
    if shown != was_shown {
        world
            .resource_mut::<Studio>()
            .bypass_change_detection()
            .sound
            .shown = shown;
        if !shown {
            set_wanted(world, false, false);
        }
    }
    let queued = !world.resource::<Studio>().sound.queue.is_empty();
    if !shown && !queued {
        return;
    }
    if world.get_resource::<prism_sound::SoundBanks>().is_none() {
        return;
    }
    let mut rev = false;
    // 1. the library and the engine's banks
    let sig = signature(world.resource::<Studio>());
    {
        let v = &world.resource::<Studio>().sound;
        if world.resource::<Studio>().session().is_some() && (!v.scanned || v.sig != sig) {
            rescan(world, sig);
            rev = true;
        }
    }
    // 2. what was asked
    let queue = std::mem::take(
        &mut world
            .resource_mut::<Studio>()
            .bypass_change_detection()
            .sound
            .queue,
    );
    for c in queue {
        // a pad drag or a slider is painted in place: the page is not rebuilt under the pointer
        let in_place = matches!(c, SoundCmd::Pad(..) | SoundCmd::Knob(..));
        run(world, c);
        rev |= !in_place;
    }
    // 3. pictures, problems and the recording
    rev |= collect(world);
    want_pictures(world);
    // 4. the mixer
    rev |= boards(world, shown);
    if rev {
        world
            .resource_mut::<Studio>()
            .bypass_change_detection()
            .sound
            .rev += 1;
    }
}

fn set_wanted(world: &mut World, local: bool, game: bool) {
    if let Some(mut live) = world.get_resource_mut::<SoundLive>()
        && live.wanted != local
    {
        live.wanted = local;
    }
    if let Some(s) = world.resource::<Studio>().session() {
        s.play().set_sound_wanted(game);
    }
}

fn rescan(world: &mut World, sig: u64) {
    let (library, overlay_root) = {
        let studio = world.resource::<Studio>();
        let Some(session) = studio.session() else {
            return;
        };
        (
            Library::of_project(session.project(), &overlay_of(studio)),
            session.project().root().to_path_buf(),
        )
    };
    let loaded = audition::load(world, &library.texts);
    let (spaces, states) = audition::names(world);
    let task = {
        let mut studio = world.resource_mut::<Studio>();
        let v = &mut studio.bypass_change_detection().sound;
        v.library = library;
        v.sig = sig;
        v.scanned = true;
        v.engine_banks = loaded.banks;
        v.engine_errors = loaded.errors;
        v.spaces = spaces;
        v.states = states;
        if v.selected
            .as_ref()
            .is_some_and(|d| !v.library.entries.iter().any(|e| e.doc() == *d))
        {
            v.selected = None;
        }
        if v.target
            .as_ref()
            .is_some_and(|t| v.library.bank(t).is_none())
        {
            v.target = None;
            v.params.clear();
        }
        let start = !v.problems_running;
        v.problems_running = true;
        start.then(|| v.problems_task.clone())
    };
    if let Some(slot) = task {
        std::thread::spawn(move || {
            let mut report = CheckReport::default();
            if let Ok(project) = Project::open(&overlay_root) {
                prism_studio_core::check_sound::check_sound(&project, &mut report);
            }
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(report.problems);
        });
    }
}

/// Takes what the worker threads finished: pictures, the problems of the check, a rendered recording.
fn collect(world: &mut World) -> bool {
    let mut changed = false;
    let (made, problems, rendered) = {
        let v = &world.resource::<Studio>().sound;
        (
            std::mem::take(&mut *v.made.lock().unwrap_or_else(|e| e.into_inner())),
            v.problems_task
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
            v.render_done
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        )
    };
    for (key, result) in made {
        let slot = match result {
            Ok((thumb, info)) => {
                let image = image_of(&mut world.resource_mut::<Assets<Image>>(), &thumb);
                Slot::Ready(Picture {
                    image,
                    rate: info[0] as u32,
                    channels: info[1] as usize,
                    seconds: info[2],
                    lufs: info[3],
                    peak_db: info[4],
                })
            }
            Err(e) => Slot::Failed(e),
        };
        world
            .resource_mut::<Studio>()
            .bypass_change_detection()
            .sound
            .pictures
            .insert(key, slot);
        changed = true;
    }
    let mut studio = world.resource_mut::<Studio>();
    let v = &mut studio.bypass_change_detection().sound;
    if let Some(p) = problems {
        v.problems = p
            .into_iter()
            .filter(|p| p.code.starts_with("sound/"))
            .collect();
        v.problems_running = false;
        changed = true;
    }
    if let Some(r) = rendered {
        v.rec.rendering = false;
        match r {
            Ok((path, seconds)) => {
                let file = path.to_string_lossy().into_owned();
                v.rec.note = format!("{seconds:.1} s recorded");
                v.rec.last = Some(Recorded { file, seconds });
            }
            Err(e) => v.rec.note = format!("the render failed: {e}"),
        }
        changed = true;
    }
    changed
}

/// Asks for the pictures of what is on screen: the selected file's sounds and the last recording.
fn want_pictures(world: &mut World) {
    let wanted: Vec<(String, PathBuf)> = {
        let studio = world.resource::<Studio>();
        let v = &studio.sound;
        let Some(session) = studio.session() else {
            return;
        };
        let mut files: Vec<String> = v
            .selected_entry()
            .map(|e| e.files.clone())
            .unwrap_or_default();
        if v.tab == Tab::Audition
            && let Some(b) = v.target.as_ref().and_then(|t| v.library.bank(t))
        {
            files.extend(b.files.clone());
        }
        let mut out: Vec<(String, PathBuf)> = Vec::new();
        for f in files {
            if v.pictures.contains_key(&f) || out.iter().any(|(k, _)| *k == f) {
                continue;
            }
            if let Some(p) = session.project().resolve_asset(&f) {
                out.push((f, p));
            }
        }
        if let Some(r) = &v.rec.last
            && !v.pictures.contains_key(&r.file)
        {
            out.push((r.file.clone(), PathBuf::from(&r.file)));
        }
        out
    };
    for (key, path) in wanted {
        spawn_picture(
            &mut world
                .resource_mut::<Studio>()
                .bypass_change_detection()
                .sound,
            key,
            path,
        );
    }
}

fn parameters_of(world: &World, bank: &str) -> Vec<(ParamInfo, f32)> {
    audition::params_of(world, bank)
        .into_iter()
        .map(|p| {
            let mid = (p.from + p.to) * 0.5;
            (p, mid)
        })
        .collect()
}

fn param_values(v: &SoundView) -> Vec<(String, f32)> {
    v.params.iter().map(|(p, x)| (p.name.clone(), *x)).collect()
}

fn game_verb(world: &mut World, verb: &str) {
    let n = {
        let mut studio = world.resource_mut::<Studio>();
        let v = &mut studio.bypass_change_detection().sound;
        let n = v.next_command;
        v.next_command += 1;
        n
    };
    if let Some(s) = world.resource::<Studio>().session() {
        s.play().send_sound_command(format!("{n} {verb}"));
    }
}

fn local_verb(world: &mut World, verb: &str) -> String {
    let (name, arg) = verb.split_once(' ').unwrap_or((verb, ""));
    prism_sound::live::command(world, &format!("{name} {arg}"))
}

fn run(world: &mut World, c: SoundCmd) {
    match c {
        SoundCmd::Refresh => {
            let mut studio = world.resource_mut::<Studio>();
            let v = &mut studio.bypass_change_detection().sound;
            v.scanned = false;
            v.pictures.clear();
        }
        SoundCmd::Edit(doc) => {
            world.write_message(StudioCommand::OpenDocument {
                rel: doc,
                line: None,
            });
        }
        SoundCmd::Target(id) => {
            audition::prepare(world, &id);
            let params = parameters_of(world, &id);
            let mut studio = world.resource_mut::<Studio>();
            let v = &mut studio.bypass_change_detection().sound;
            v.target = Some(id);
            v.params = params;
            v.heard = None;
            v.says.clear();
            v.tab = Tab::Audition;
        }
        SoundCmd::File(path) => {
            let voice = audition::play_file(world, &path);
            let mut studio = world.resource_mut::<Studio>();
            studio.bypass_change_detection().sound.says = vec![format!("{path} → voice {voice}")];
        }
        SoundCmd::Play => {
            let (Some(bank), point, params, walls) = ({
                let v = &world.resource::<Studio>().sound;
                (v.target.clone(), Some(v.point()), param_values(v), v.walls)
            }) else {
                return;
            };
            // a loop that sounds is stopped by the next Play
            let before = world
                .resource_mut::<Studio>()
                .bypass_change_detection()
                .sound
                .heard
                .take();
            if let Some(h) = before {
                audition::stop(world, &h);
            }
            let heard = audition::start(world, &bank, point, &params, walls);
            let mut studio = world.resource_mut::<Studio>();
            let v = &mut studio.bypass_change_detection().sound;
            v.says = heard.lines.clone();
            v.heard = Some(heard);
        }
        SoundCmd::Stop => {
            let h = world
                .resource_mut::<Studio>()
                .bypass_change_detection()
                .sound
                .heard
                .take();
            if let Some(h) = h {
                audition::stop(world, &h);
            }
        }
        SoundCmd::Walls(on) => {
            world
                .resource_mut::<Studio>()
                .bypass_change_detection()
                .sound
                .walls = on
        }
        SoundCmd::Hrtf(on) => {
            let said = local_verb(
                world,
                &format!("listen hrtf:{}", if on { "on" } else { "off" }),
            );
            let mut studio = world.resource_mut::<Studio>();
            let v = &mut studio.bypass_change_detection().sound;
            v.hrtf = on;
            v.says = vec![said];
        }
        SoundCmd::Space(space) => {
            audition::listen_in(world, &space);
            world
                .resource_mut::<Studio>()
                .bypass_change_detection()
                .sound
                .space = space;
        }
        SoundCmd::State(state) => {
            let said = local_verb(world, &format!("snapshot {state}"));
            let mut studio = world.resource_mut::<Studio>();
            let v = &mut studio.bypass_change_detection().sound;
            v.state = state;
            v.says = vec![said];
        }
        SoundCmd::Pad(..) | SoundCmd::Knob(Knob::Param(_), _) => {
            let (heard, point, params) = {
                let v = &world.resource::<Studio>().sound;
                (v.heard.clone(), Some(v.point()), param_values(v))
            };
            if let Some(h) = heard {
                audition::update(world, &h, point, &params);
            }
        }
        SoundCmd::Knob(Knob::Bus(i), value) => {
            let (source, name) = {
                let v = &world.resource::<Studio>().sound;
                (v.source, v.board.buses.get(i).map(|b| b.name.clone()))
            };
            if let Some(name) = name {
                let verb = format!("bus {name}:{value:.2}");
                match source {
                    Source::Studio => {
                        local_verb(world, &verb);
                    }
                    Source::Game => game_verb(world, &verb),
                }
            }
        }
        SoundCmd::Verb(verb) => {
            let source = world.resource::<Studio>().sound.source;
            match source {
                Source::Studio => {
                    let said = local_verb(world, &verb);
                    world
                        .resource_mut::<Studio>()
                        .bypass_change_detection()
                        .sound
                        .says = vec![said];
                }
                Source::Game => game_verb(world, &verb),
            }
        }
        SoundCmd::Record => {
            audition::record(world, true);
            let mut studio = world.resource_mut::<Studio>();
            let v = &mut studio.bypass_change_detection().sound;
            v.rec.on = true;
            v.rec.since = Some(Instant::now());
            v.rec.note = "recording what plays…".into();
        }
        SoundCmd::StopRecord => finish_recording(world),
        SoundCmd::PlayRecording => {
            let file = world
                .resource::<Studio>()
                .sound
                .rec
                .last
                .as_ref()
                .map(|r| r.file.clone());
            if let Some(f) = file {
                // the take lives under `.prism/`, outside the asset roots the engine reads: the system's player plays it
                let played = if cfg!(target_os = "macos") {
                    std::process::Command::new("afplay").arg(&f).spawn().is_ok()
                } else {
                    false
                };
                let said = if played {
                    format!("playing {f}")
                } else {
                    format!("no system player here: open {f}")
                };
                world
                    .resource_mut::<Studio>()
                    .bypass_change_detection()
                    .sound
                    .says = vec![said];
            }
        }
        // the rest only moves the page (handled in `run_sound`)
        SoundCmd::Tab(_) | SoundCmd::Section(_) | SoundCmd::Select(_) | SoundCmd::Source(_) => {}
    }
}

fn finish_recording(world: &mut World) {
    let events = audition::record(world, false).unwrap_or_default();
    let (banks, assets, out, done, seconds) = {
        let studio = world.resource::<Studio>();
        let v = &studio.sound;
        let Some(session) = studio.session() else {
            return;
        };
        let root = session.project().root().to_path_buf();
        let assets = session
            .project()
            .primary_root()
            .map(|r| r.path)
            .unwrap_or_else(|| root.join("assets"));
        let n = std::fs::read_dir(root.join(".prism/recordings"))
            .map(|d| d.count())
            .unwrap_or(0)
            + 1;
        let out = root.join(format!(".prism/recordings/take-{n:02}.wav"));
        (
            world.resource::<prism_sound::SoundBanks>().clone(),
            assets,
            out,
            v.render_done.clone(),
            v.rec.since.map_or(0.0, |t| t.elapsed().as_secs_f32()),
        )
    };
    let mut studio = world.resource_mut::<Studio>();
    let v = &mut studio.bypass_change_detection().sound;
    v.rec.on = false;
    v.rec.since = None;
    if events.is_empty() {
        v.rec.note = "nothing played while recording".into();
        return;
    }
    v.rec.rendering = true;
    v.rec.note = format!("rendering {seconds:.1} s…");
    std::thread::spawn(move || {
        let result = prism_sound::render::render(
            &assets,
            &banks,
            &prism_sound::render::Setup::default(),
            &prism_sound::render::Job::Events(events),
        )
        .and_then(|r| {
            if let Some(dir) = out.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&out, analysis::wav_bytes(&r.samples, 2, r.rate))
                .map_err(|e| e.to_string())?;
            Ok((out.clone(), r.seconds))
        });
        *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
    });
}

/// The boards: this engine's while the Mixer is on screen on the Studio source, the game's while it is on the Game source.
fn boards(world: &mut World, shown: bool) -> bool {
    let (mixer, source) = {
        let v = &world.resource::<Studio>().sound;
        (shown && v.tab == Tab::Mixer, v.source)
    };
    let game_ready = world
        .resource::<Studio>()
        .session()
        .is_some_and(|s| matches!(s.play().state(), PlayState::Running { linked: true }));
    let mut changed = false;
    {
        let mut studio = world.resource_mut::<Studio>();
        let v = &mut studio.bypass_change_detection().sound;
        if v.game_ready != game_ready {
            v.game_ready = game_ready;
            changed = true;
        }
    }
    let local = mixer && source == Source::Studio;
    let game = mixer && source == Source::Game && game_ready;
    set_wanted(world, local, game);
    let due = world
        .resource::<Studio>()
        .sound
        .board_at
        .is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
    if !due {
        return changed;
    }
    let board = if local {
        world
            .get_resource::<SoundLive>()
            .filter(|l| l.seq > 0)
            .cloned()
    } else if game {
        let studio = world.resource::<Studio>();
        studio
            .session()
            .and_then(|s| s.play().sound_live())
            .map(parse_board)
    } else {
        None
    };
    let mut studio = world.resource_mut::<Studio>();
    let v = &mut studio.bypass_change_detection().sound;
    v.board_at = Some(Instant::now());
    if let Some(b) = board
        && (b.seq != v.board.seq || b.done != v.board.done || v.game_rev == 0)
    {
        v.game_rev = 1;
        let layout_changed = b.buses.len() != v.board.buses.len()
            || b.ducks
                .iter()
                .map(|d| &d.key)
                .ne(v.board.ducks.iter().map(|d| &d.key))
            || b.context != v.board.context
            || b.state != v.board.state
            || b.channels.len() != v.board.channels.len()
            || b.hrtf != v.board.hrtf
            || b.reply != v.board.reply;
        v.board = b;
        v.meter_rev += 1;
        if layout_changed {
            changed = true;
        }
    }
    changed
}
