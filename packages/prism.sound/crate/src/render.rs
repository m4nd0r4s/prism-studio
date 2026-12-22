//! Rendering without a device: a bank, or what was heard, through the real engine on the offline backend, into samples.
//!
//! The Studio's sound editor draws the wave and the spectrogram of **what plays** (the variation the draw picks, with the pitch, the level, the layers,
//! the place and the walls), not only of the file, and records what an audition played. A render is a little app of its own (the engine with no
//! window and no device, the clock stepped by hand), so it can run on a worker thread while the editor keeps drawing, and it gives the same samples
//! every time for the same job.
use crate::bank::{Play, SoundBanks, TapEvent};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_gobo::{AudioBackend, AudioSample, EchoSettings, GoboAudio, GoboAudioPlugin, OFFLINE_RATE, OfflineAudio, Sound, level_db};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How the engine is set up for a render: the mix state, the echo of a place, the headphones.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// A mix state of the data (`fight`, `notebook`), or none.
    pub state: Option<String>,
    /// The echo of the place the hearer is in.
    pub echo: Option<EchoSettings>,
    /// The head model for headphones.
    pub hrtf: bool,
}

/// What to render.
#[derive(Clone, Debug)]
pub enum Job {
    /// A bank asked for as `play` says. A loop is held for `hold` seconds and then let go.
    Bank { id: String, play: Play, hold: f32 },
    /// What an audition played, as the registry drew it.
    Events(Vec<TapEvent>),
}

/// The sound a render gave.
#[derive(Clone, Debug, Default)]
pub struct Rendered {
    /// Interleaved left and right.
    pub samples: Vec<f32>,
    pub rate: u32,
    pub seconds: f32,
    pub peak_db: f32,
    pub rms_db: f32,
    /// The files the render played, with the bank and the variation: the engine's own log lines.
    pub played: Vec<String>,
}

impl Rendered {
    /// Left and right as two lists.
    pub fn channels(&self) -> (Vec<f32>, Vec<f32>) {
        let l = self.samples.iter().step_by(2).copied().collect();
        let r = self.samples.iter().skip(1).step_by(2).copied().collect();
        (l, r)
    }
}

fn files_of(sounds: &mut dyn Iterator<Item = &Sound>) -> Vec<String> {
    let mut files: Vec<String> = sounds.map(|s| s.path.clone()).collect();
    files.sort();
    files.dedup();
    files
}

fn events_sounds(events: &[TapEvent]) -> Vec<Sound> {
    let mut out = Vec::new();
    for e in events {
        match e {
            TapEvent::Shots { shots, .. } => out.extend(shots.iter().map(|s| s.sound.clone())),
            TapEvent::LoopStart { sound, .. } => out.push(sound.clone()),
            TapEvent::LoopStop { .. } => {}
        }
    }
    out
}

fn rig(assets: &Path, files: &[String], banks: &SoundBanks, setup: &Setup, log: &Path) -> Result<App, String> {
    let mut app = App::new();
    app.insert_resource(AudioBackend::Offline);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
    app.add_plugins((MinimalPlugins, AssetPlugin { file_path: assets.to_string_lossy().into_owned(), ..default() }, bevy::transform::TransformPlugin, GoboAudioPlugin));
    app.finish();
    app.cleanup();
    {
        let mut audio = app.world_mut().resource_mut::<GoboAudio>();
        for f in files {
            audio.preload(f);
        }
        audio.log_to(log);
        crate::define_states(&mut audio, &banks.mix);
        crate::define_ducks(&mut audio, &banks.mix);
        audio.set_hrtf(setup.hrtf);
        if let Some(echo) = setup.echo {
            audio.set_echo(echo, 0.0);
        }
        if let Some(state) = &setup.state {
            audio.set_state(state, 0.0);
        }
    }
    for _ in 0..4000 {
        app.update();
        std::thread::sleep(Duration::from_millis(1));
        let loaded = app.world().resource::<Assets<AudioSample>>();
        if app.world().resource::<GoboAudio>().preloaded(loaded) >= files.len() {
            // the state and the echo moved by the clock: let them arrive
            for _ in 0..8 {
                app.update();
            }
            return Ok(app);
        }
    }
    Err(format!("the sounds did not load ({} files under {})", files.len(), assets.display()))
}

fn step(app: &mut App, banks: &mut SoundBanks, seconds: f32) {
    for _ in 0..((seconds / 0.016) as usize + 1) {
        app.update();
        let mut audio = app.world_mut().resource_mut::<GoboAudio>();
        banks.tick(&mut audio, 0.016);
    }
}

/// Renders `job` with the banks of `data` (a copy: the registry's draw is the render's own), reading the sounds under `assets`.
pub fn render(assets: &Path, data: &SoundBanks, setup: &Setup, job: &Job) -> Result<Rendered, String> {
    let mut banks = data.clone();
    banks.tap = None;
    banks.seed(7);
    let log: PathBuf = std::env::temp_dir().join(format!("prism-sound-render-{}-{:?}.log", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_file(&log);
    let out = match job {
        Job::Bank { id, play, hold } => {
            let bank = banks.bank(id).ok_or_else(|| format!("there is no bank `{id}`"))?.clone();
            let mut files: Vec<String> = bank.variations.iter().map(|v| v.file.clone()).collect();
            files.extend(bank.layers.iter().flat_map(|l| l.variations.iter().map(|v| v.file.clone())));
            files.sort();
            files.dedup();
            let mut app = rig(assets, &files, &banks, setup, &log)?;
            app.world_mut().resource_mut::<OfflineAudio>().start_capture();
            let voice = {
                let world = app.world_mut();
                let mut audio = world.resource_mut::<GoboAudio>();
                if bank.looping { banks.start_loop(&mut audio, id, play) } else { banks.play(&mut audio, id, play) }
            };
            if voice == 0 {
                return Err(format!("`{id}` played nothing (its chance, or a rule of its voices)"));
            }
            if bank.looping {
                step(&mut app, &mut banks, *hold);
                {
                    let mut audio = app.world_mut().resource_mut::<GoboAudio>();
                    banks.stop_loop(&mut audio, voice, 0.05);
                }
                step(&mut app, &mut banks, 0.3);
            } else {
                step(&mut app, &mut banks, 0.4);
                let mut guard = 0;
                while (app.world().resource::<GoboAudio>().stats.voices > 0 || banks.pending() > 0) && guard < 300 {
                    step(&mut app, &mut banks, 0.1);
                    guard += 1;
                }
            }
            finish(&mut app)
        }
        Job::Events(events) => {
            let sounds = events_sounds(events);
            let files = files_of(&mut sounds.iter());
            let mut app = rig(assets, &files, &banks, setup, &log)?;
            app.world_mut().resource_mut::<OfflineAudio>().start_capture();
            let last = events.iter().map(|e| match e {
                TapEvent::Shots { at, shots, .. } => at + shots.iter().map(|s| s.delay).fold(0.0, f32::max),
                TapEvent::LoopStart { at, .. } | TapEvent::LoopStop { at, .. } => *at,
            }).fold(0.0, f32::max);
            let first = events.iter().map(|e| match e {
                TapEvent::Shots { at, .. } | TapEvent::LoopStart { at, .. } | TapEvent::LoopStop { at, .. } => *at,
            }).fold(f32::MAX, f32::min);
            let first = if first == f32::MAX { 0.0 } else { first };
            let mut t = first;
            let mut next = 0;
            let mut later: Vec<(f32, Sound)> = Vec::new();
            let mut loops: std::collections::HashMap<u64, u64> = Default::default();
            let mut quiet = 0.0;
            while t <= last + 0.3 || quiet < 0.4 && t < last + 30.0 {
                while next < events.len() && event_at(&events[next]) <= t {
                    let mut audio = app.world_mut().resource_mut::<GoboAudio>();
                    match &events[next] {
                        TapEvent::Shots { shots, .. } => {
                            for s in shots {
                                if s.delay > 0.0 {
                                    later.push((t + s.delay, s.sound.clone()));
                                } else {
                                    audio.play_sound(s.sound.clone());
                                }
                            }
                        }
                        TapEvent::LoopStart { id, sound, .. } => {
                            loops.insert(*id, audio.loop_sound(sound.clone()));
                        }
                        TapEvent::LoopStop { id, fade, .. } => {
                            if let Some(own) = loops.remove(id) {
                                audio.stop_loop(own, *fade);
                            }
                        }
                    }
                    next += 1;
                }
                let due: Vec<Sound> = {
                    let (now, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut later).into_iter().partition(|(at, _)| *at <= t);
                    later = wait;
                    now.into_iter().map(|(_, s)| s).collect()
                };
                {
                    let mut audio = app.world_mut().resource_mut::<GoboAudio>();
                    for s in due {
                        audio.play_sound(s);
                    }
                }
                app.update();
                t += 0.016;
                quiet = if app.world().resource::<GoboAudio>().stats.voices == 0 && later.is_empty() { quiet + 0.016 } else { 0.0 };
            }
            {
                let mut audio = app.world_mut().resource_mut::<GoboAudio>();
                for (_, own) in loops.drain() {
                    audio.stop_loop(own, 0.05);
                }
            }
            for _ in 0..30 {
                app.update();
            }
            finish(&mut app)
        }
    };
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    let mut rendered = out;
    rendered.played = text.lines().filter(|l| l.contains(" play ") || l.contains("path=")).map(str::to_string).collect();
    Ok(rendered)
}

fn event_at(e: &TapEvent) -> f32 {
    match e {
        TapEvent::Shots { at, .. } | TapEvent::LoopStart { at, .. } | TapEvent::LoopStop { at, .. } => *at,
    }
}

fn finish(app: &mut App) -> Rendered {
    let samples = app.world_mut().resource_mut::<OfflineAudio>().take_capture();
    let (peak_db, rms_db) = level_db(&samples);
    let seconds = samples.len() as f32 / 2.0 / OFFLINE_RATE as f32;
    Rendered { samples, rate: OFFLINE_RATE, seconds, peak_db, rms_db, played: Vec::new() }
}
