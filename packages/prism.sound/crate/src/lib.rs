//! `prism.sound`: every sound of a game as data, and the way to play it.
//!
//! * **Data** (`data`): a `SoundBank` is one sound event (files with weights, a level and a pitch drawn at each play, layers, voice rules, parameters);
//!   `Mix`, `Space`, `Surface` and `ImpactRule` describe the mix, the kinds of place, the grounds and what a blow plays. They are files
//!   `data/sound/*.<kind>.data.ron` of the game, edited in the Studio's Data view.
//! * **The registry** (`SoundBanks`, `bank`): the draw (not the last ones again), the parameters, the layers (some after a delay), the loops.
//!   The engine under it is `bevy_gobo`'s `GoboAudio`, which keeps the voices (a limit for each bank and for the whole game) and the log.
//! * **`SoundContext`**: where the hero is (zone, ring, place, ground, wetness, danger, candle), set by the game and read by every director.
//! * **The Gobo module `sound`** is what scripts use; `Sounds` is the same from a Rust system.
//! * **Debug** (`debug`): `sound::debug` runs the steps a hands-free test uses (`play`, `impact`, `snapshot`, `expect`, `dump`, `capture`...).
use bevy::asset::{AssetLoader, LoadContext, LoadedFolder, io::Reader};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, GoboRuntime, MixState, OfflineAudio, Place};
use data::Mix;
use std::path::Path;

pub mod ambience;
pub mod audition;
pub mod api;
pub mod bank;
pub mod body;
pub mod context;
pub mod data;
pub mod debug;
pub mod impact;
pub mod live;
pub mod music;
pub mod render;
pub mod space;
pub mod steps;
pub mod voice;
pub mod subtitles;

pub use bank::{Play, Shot, SoundBanks, TapEvent};
pub use live::SoundLive;
pub use body::{BodySound, SoundBody};
pub use ambience::{AmbienceDirector, SoundEmitter};
pub use music::MusicDirector;
pub use context::SoundContext;
pub use space::{SoundVolume, SpaceField};
pub use steps::{Footfall, Gait, Outfit, StepKind, StepLog, Stepper};
pub use voice::{Belly, CallSound, VoiceLog, Voicer};
pub use subtitles::{Subtitle, Subtitles};
pub use data::*;
pub use impact::{Blow, Layered, SoundClass, blow_in_world};

/// What a file of `data/sound` holds.
#[derive(Asset, TypePath, Clone, Debug)]
pub enum SoundData {
    Bank(SoundBank),
    Mix(Mix),
    Space(Space),
    Surface(Surface),
    Footwear(Footwear),
    Impact(ImpactRule),
    Class(SoundClass),
    Ambience(Ambience),
    Music(Music),
    Score(Score),
}

/// The extensions of the ten kinds of sound data.
pub const EXTENSIONS: [&str; 10] = ["class.data.ron", "sound.data.ron", "mix.data.ron", "space.data.ron", "surface.data.ron", "footwear.data.ron", "impact.data.ron", "ambience.data.ron", "music.data.ron", "score.data.ron"];

/// Reads the text of a sound data file by its name.
pub fn read_file(name: &str, text: &str) -> Result<SoundData, String> {
    match () {
        _ if name.ends_with(".sound.data.ron") => data::read_bank(text).map(SoundData::Bank),
        _ if name.ends_with(".mix.data.ron") => data::read_mix(text).map(SoundData::Mix),
        _ if name.ends_with(".space.data.ron") => data::read_space(text).map(SoundData::Space),
        _ if name.ends_with(".surface.data.ron") => data::read_surface(text).map(SoundData::Surface),
        _ if name.ends_with(".footwear.data.ron") => data::read_footwear(text).map(SoundData::Footwear),
        _ if name.ends_with(".impact.data.ron") => data::read_impact(text).map(SoundData::Impact),
        _ if name.ends_with(".class.data.ron") => impact::read_class(text).map(SoundData::Class),
        _ if name.ends_with(".ambience.data.ron") => data::read_ambience(text).map(SoundData::Ambience),
        _ if name.ends_with(".music.data.ron") => data::read_music(text).map(SoundData::Music),
        _ if name.ends_with(".score.data.ron") => data::read_score(text).map(SoundData::Score),
        _ => Err(format!("`{name}` is not a sound data file")),
    }
}

#[derive(Default, TypePath)]
struct SoundLoader;

impl AssetLoader for SoundLoader {
    type Asset = SoundData;
    type Settings = ();
    type Error = std::io::Error;
    fn extensions(&self) -> &[&str] {
        &EXTENSIONS
    }
    async fn load(&self, reader: &mut dyn Reader, _: &(), ctx: &mut LoadContext<'_>) -> Result<SoundData, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let name = ctx.path().path().to_string_lossy().to_string();
        read_file(&name, &String::from_utf8_lossy(&bytes)).map_err(|e| std::io::Error::other(format!("{name}: {e}")))
    }
}

impl SoundBanks {
    /// Add what a file holds.
    pub fn add_data(&mut self, data: SoundData) {
        match data {
            SoundData::Bank(b) => self.add(b),
            SoundData::Mix(m) => {
                self.mix.states.extend(m.states);
                self.mix.ducks.extend(m.ducks);
                self.mix.sends.extend(m.sends);
                self.mix.trims.extend(m.trims);
                self.mix.views.extend(m.views);
                if m.near_db != 0.0 {
                    self.mix.near_db = m.near_db;
                }
                self.mix.bus_defaults.extend(m.bus_defaults);
                self.mix.defaults_version = self.mix.defaults_version.max(m.defaults_version);
                if m.targets != MixTargets::default() {
                    self.mix.targets = m.targets;
                }
            }
            SoundData::Space(s) => {
                self.spaces.insert(s.id.clone(), s);
            }
            SoundData::Surface(s) => {
                self.surfaces.insert(s.id.clone(), s);
            }
            SoundData::Footwear(f) => {
                self.footwear.insert(f.id.clone(), f);
            }
            SoundData::Impact(r) => self.impacts.push(r),
            SoundData::Class(c) => {
                self.classes.insert(c.id.clone(), c);
            }
            SoundData::Ambience(a) => {
                self.ambiences.insert(a.id.clone(), a);
            }
            SoundData::Music(m) => {
                self.music.insert(m.id.clone(), m);
            }
            SoundData::Score(c) => {
                self.scores.insert(c.id.clone(), c);
            }
        }
    }

    /// Reads every sound data file of a folder, subfolders included (for tools and tests that run without the asset server).
    pub fn read_dir(dir: &Path) -> Result<SoundBanks, String> {
        let mut banks = SoundBanks::default();
        let mut files = Vec::new();
        walk(dir, &mut files)?;
        files.sort();
        for path in files {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if EXTENSIONS.iter().any(|e| name.ends_with(e)) {
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                banks.add_data(read_file(name, &text).map_err(|e| format!("{}: {e}", path.display()))?);
            }
        }
        banks.impacts.sort_by(|a, b| (&a.tool, &a.target).cmp(&(&b.tool, &b.target)));
        Ok(banks)
    }
}

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// A mix state of the data as the engine's.
pub fn mix_state(def: &MixStateDef) -> MixState {
    let mut state = MixState::default();
    for (c, db) in &def.channels {
        state = state.with_channel(c.channel(), *db);
    }
    for (g, db) in &def.groups {
        state = state.with_group(g.group(), *db);
    }
    for (g, hz) in &def.cutoffs {
        state = state.with_cutoff(g.group(), *hz);
    }
    state.with_echo(def.echo_db)
}

/// Gives the engine the states of the data (they replace the engine's own of the same name).
pub fn define_states(audio: &mut GoboAudio, mix: &Mix) {
    for def in &mix.states {
        audio.define_state(&def.name, mix_state(def));
    }
}

/// Gives the engine the ducks of the data.
pub fn define_ducks(audio: &mut GoboAudio, mix: &Mix) {
    for rule in &mix.ducks {
        audio.define_duck(&rule.id, rule.spec());
    }
}

/// Gives the engine the echo sends of the data.
pub fn define_sends(audio: &mut GoboAudio, mix: &Mix) {
    for (c, db) in &mix.sends {
        audio.define_send(c.channel(), Some(*db));
    }
}

/// Gives the engine the fixed gains of the data.
pub fn define_trims(audio: &mut GoboAudio, mix: &Mix) {
    for (c, db) in &mix.trims {
        audio.define_trim(c.channel(), *db);
    }
}

/// Tells the engine from where each channel is judged.
pub fn define_views(audio: &mut GoboAudio, mix: &Mix) {
    for (c, view) in &mix.views {
        audio.define_vantage(c.channel(), view.vantage());
    }
}

/// Gives the engine the volumes a player starts with.
pub fn define_defaults(audio: &mut GoboAudio, mix: &Mix) {
    if !mix.bus_defaults.is_empty() {
        let volumes: Vec<(bevy_gobo::Bus, f32)> = mix.bus_defaults.iter().map(|(b, v)| (b.bus(), *v)).collect();
        audio.set_default_volumes(mix.defaults_version, &volumes);
    }
}

/// Everything of the mix data the engine takes: the states, the ducks, the echo sends and the default volumes.
pub fn define_mix(audio: &mut GoboAudio, mix: &Mix) {
    define_states(audio, mix);
    define_ducks(audio, mix);
    define_sends(audio, mix);
    define_trims(audio, mix);
    define_views(audio, mix);
    define_defaults(audio, mix);
}

/// Where the data is and whether it was read.
#[derive(Resource)]
pub struct SoundFolder {
    pub path: String,
    handle: Option<Handle<LoadedFolder>>,
    pub ready: bool,
}

impl Default for SoundFolder {
    fn default() -> Self {
        SoundFolder { path: "data/sound".into(), handle: None, ready: false }
    }
}

fn start(server: Res<AssetServer>, mut folder: ResMut<SoundFolder>) {
    let path = folder.path.clone();
    folder.handle = Some(server.load_folder(path));
}

fn collect(server: Res<AssetServer>, mut folder: ResMut<SoundFolder>, files: Res<Assets<SoundData>>, mut banks: ResMut<SoundBanks>, mut audio: ResMut<GoboAudio>) {
    if !folder.ready
        && let Some(handle) = &folder.handle
        && server.is_loaded_with_dependencies(handle)
    {
        let seed = banks.random();
        let mut fresh = SoundBanks::default();
        fresh.seed((seed * 1.0e9) as u64);
        let mut list: Vec<&SoundData> = files.iter().map(|(_, d)| d).collect();
        list.sort_by_key(|d| match d {
            SoundData::Bank(b) => format!("b{}", b.id),
            SoundData::Impact(r) => format!("i{}{}", r.tool, r.target),
            SoundData::Class(c) => format!("c{}", c.id),
            SoundData::Mix(_) => "m".into(),
            SoundData::Space(s) => format!("s{}", s.id),
            SoundData::Surface(s) => format!("u{}", s.id),
            SoundData::Footwear(f) => format!("f{}", f.id),
            SoundData::Ambience(a) => format!("a{}", a.id),
            SoundData::Music(m) => format!("p{}", m.id),
            SoundData::Score(c) => format!("q{}", c.id),
        });
        for d in list {
            fresh.add_data(d.clone());
        }
        define_mix(&mut audio, &fresh.mix);
        info!(
            "prism.sound: {} banks, {} impact rules, {} mix states, {} ducks, {} spaces, {} surfaces, {} footwear, {} ambiences, {} music pieces, {} scores",
            fresh.banks.len(),
            fresh.impacts.len(),
            fresh.mix.states.len(),
            fresh.mix.ducks.len(),
            fresh.spaces.len(),
            fresh.surfaces.len(),
            fresh.footwear.len(),
            fresh.ambiences.len(),
            fresh.music.len(),
            fresh.scores.len()
        );
        // the stems are loaded (compressed: a few megabytes in all) before they are needed, so that the stems of a piece begin together
        for m in fresh.music.values() {
            for stem in &m.stems {
                audio.preload(&stem.file);
            }
        }
        *banks = fresh;
        folder.ready = true;
    }
}

fn tick(time: Res<Time<Real>>, mut banks: ResMut<SoundBanks>, mut audio: ResMut<GoboAudio>, mut capture: ResMut<debug::Capture>, offline: Option<ResMut<OfflineAudio>>) {
    banks.tick(&mut audio, time.delta_secs());
    capture.tick(time.elapsed_secs(), offline);
}

/// Sounds from a Rust system: the registry and the engine together.
#[derive(SystemParam)]
pub struct Sounds<'w> {
    pub audio: ResMut<'w, GoboAudio>,
    pub banks: ResMut<'w, SoundBanks>,
}

impl Sounds<'_> {
    /// Play a bank (the voice number of its main sound, 0 when nothing played).
    pub fn play(&mut self, id: &str, play: &Play) -> u64 {
        self.banks.play(&mut self.audio, id, play)
    }
    /// Play a bank at a point of the world.
    pub fn at(&mut self, id: &str, point: Vec3) -> u64 {
        self.banks.play(&mut self.audio, id, &Play::new().at(point))
    }
    /// Play a bank with no place (the hero's own, the interface).
    pub fn local(&mut self, id: &str) -> u64 {
        self.banks.play(&mut self.audio, id, &Play::new())
    }
    pub fn start_loop(&mut self, id: &str, play: &Play) -> u64 {
        self.banks.start_loop(&mut self.audio, id, play)
    }
    pub fn set_loop(&mut self, loop_id: u64, play: &Play) {
        self.banks.set_loop(&mut self.audio, loop_id, play);
    }
    pub fn stop_loop(&mut self, loop_id: u64, fade: f32) {
        self.banks.stop_loop(&mut self.audio, loop_id, fade);
    }
    pub fn place(&mut self, id: &str, place: Place) -> u64 {
        self.banks.play(&mut self.audio, id, &Play::new().place(place))
    }
}

/// Play a bank from code that has the whole world (an exclusive host function).
pub fn play_in_world(world: &mut World, id: &str, play: &Play) -> u64 {
    world.resource_scope::<SoundBanks, u64>(|world, mut banks| {
        let mut audio = world.resource_mut::<GoboAudio>();
        banks.play(&mut audio, id, play)
    })
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

/// Registers the types of the sound data (the Studio's Data view and its checks read their fields from the registry).
pub fn register_types(app: &mut App) {
    app.register_type::<SoundBank>()
        .register_type::<Mix>()
        .register_type::<MixTargets>()
        .register_type::<SoundBus>()
        .register_type::<Space>()
        .register_type::<Surface>()
        .register_type::<Footwear>()
        .register_type::<ImpactRule>()
        .register_type::<SoundClass>()
        .register_type::<Ambience>()
        .register_type::<Music>()
        .register_type::<Score>()
        .register_type::<SoundLive>();
}

/// The sound for a tool, not a game: the Studio's sound editor adds this. The engine (`GOBO_AUDIO` names the backend), the registry the editor
/// fills from the project's data, the context and the debug steps, no directors (no hero walks there), the types for the Data view.
#[derive(Default)]
pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy_gobo::GoboAudioPlugin);
        register_types(app);
        app.init_resource::<SoundBanks>()
            .init_resource::<SoundContext>()
            .init_resource::<debug::Capture>()
            .init_resource::<debug::SoundDebug>()
            .init_resource::<SpaceField>()
            .init_resource::<AmbienceDirector>()
            .init_resource::<MusicDirector>()
            .init_resource::<StepLog>()
            .init_resource::<voice::VoiceLog>()
            .init_resource::<Subtitles>()
            .init_resource::<SoundLive>()
            .add_systems(Update, (editor_tick, live::publish).chain());
    }
}

fn editor_tick(time: Res<Time<Real>>, mut banks: ResMut<SoundBanks>, mut audio: ResMut<GoboAudio>, mut capture: ResMut<debug::Capture>, offline: Option<ResMut<OfflineAudio>>) {
    banks.tick(&mut audio, time.delta_secs());
    capture.tick(time.elapsed_secs(), offline);
}

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.sound: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(api::SoundApi::module());
        register_types(app);
        app.init_asset::<SoundData>()
            .init_asset_loader::<SoundLoader>()
            .init_asset::<BodySound>()
            .init_asset_loader::<body::BodyLoader>()
            .init_resource::<SoundBanks>()
            .init_resource::<SoundContext>()
            .init_resource::<SoundFolder>()
            .init_resource::<debug::Capture>()
            .init_resource::<debug::SoundDebug>()
            .add_systems(Startup, start)
            .init_resource::<SpaceField>()
            .init_resource::<AmbienceDirector>()
            .init_resource::<MusicDirector>()
            .init_resource::<StepLog>()
            .init_resource::<voice::VoiceLog>()
            .init_resource::<Subtitles>()
            .init_resource::<SoundLive>()
            .add_systems(Update, live::publish.after(tick))
            .add_systems(Update, (collect, ambience::direct, music::direct, steps::adopt, steps::tune, steps::pace, steps::footfalls, steps::beasts, steps::decay, voice::adopt, voice::rank, voice::director, subtitles::collect, tick).chain());
    }
}

/// The text of `scripts/host.goboi`: the interface of `sound` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.sound (made by `cargo test` in crate/): the sound module.\n{}", api::SoundApi::module().goboi())
}

/// A blow from code that has the whole world: by the classes of the matters of the tool and the target (`impact`), or the rule of the pair when there is one.
/// Gives the voice number of the first bank played (0: nothing).
pub fn impact_in_world(world: &mut World, tool: &str, target: &str, force: f32, place: Place, mark: &str) -> u64 {
    blow_in_world(world, &Blow::new(tool, target, force).mark(mark), place)
}
