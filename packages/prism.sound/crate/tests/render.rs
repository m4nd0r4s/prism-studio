//! The offline render of a bank and of a recording (the Studio's sound editor draws and records with it), and the live board.
use bevy::prelude::*;
use prism_sound::render::{Job, Setup, render};
use prism_sound::{Play, SoundBanks, TapEvent, live};
use std::path::PathBuf;

/// A mono 16-bit WAV of a decaying sine.
fn tone(path: &std::path::Path, hz: f32, seconds: f32) {
    let rate = 32_000u32;
    let n = (rate as f32 * seconds) as usize;
    let mut data = Vec::new();
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let v = (t * hz * std::f32::consts::TAU).sin() * (-t * 6.0).exp() * 0.6;
        data.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    std::fs::write(path, out).unwrap();
}

fn fixture(name: &str) -> (PathBuf, SoundBanks) {
    let root = std::env::temp_dir().join(format!("prism-sound-render-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("audio")).unwrap();
    tone(&root.join("audio/low.wav"), 220.0, 0.5);
    tone(&root.join("audio/high.wav"), 1760.0, 0.5);
    let mut banks = SoundBanks::seeded(3);
    banks.add(
        prism_sound::data::read_bank(
            r#"(version: 1, type: "SoundBank", values: (id: "t.hit", channel: Impacts, variations: [(file: "audio/low.wav")], layers: [(name: "ring", variations: [(file: "audio/high.wav")], delay: 0.1, gain_db: -6.0)], spatial: Some((min: 2.0, max: 40.0))))"#,
        )
        .unwrap(),
    );
    (root, banks)
}

#[test]
fn a_bank_renders_to_samples_that_are_the_same_every_time() {
    let (root, banks) = fixture("bank");
    let job = Job::Bank { id: "t.hit".into(), play: Play::new(), hold: 1.0 };
    let a = render(&root, &banks, &Setup::default(), &job).unwrap();
    let b = render(&root, &banks, &Setup::default(), &job).unwrap();
    assert!(a.seconds > 0.5, "the sound and its delayed layer are in it ({} s)", a.seconds);
    assert!(a.peak_db > -30.0 && a.peak_db < 0.0, "peak {}", a.peak_db);
    assert_eq!(a.samples, b.samples, "the same job gives the same samples");
    assert!(a.played.len() >= 2, "the main sound and the layer were logged: {:?}", a.played);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_source_to_the_left_is_louder_in_the_left_ear_and_distance_makes_it_quieter() {
    let (root, banks) = fixture("pan");
    let at = |p: Vec3| render(&root, &banks, &Setup::default(), &Job::Bank { id: "t.hit".into(), play: Play::new().at(p), hold: 1.0 }).unwrap();
    let left = at(Vec3::new(-6.0, 0.0, 0.0));
    let (l, r) = left.channels();
    let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak(&l) > peak(&r) * 2.0, "left {} right {}", peak(&l), peak(&r));
    let near = at(Vec3::new(0.0, 0.0, -3.0));
    let far = at(Vec3::new(0.0, 0.0, -24.0));
    assert!(near.peak_db - far.peak_db > 6.0, "near {} far {}", near.peak_db, far.peak_db);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_recording_plays_back_what_was_drawn() {
    let (root, mut banks) = fixture("rec");
    banks.tap = Some(Vec::new());
    // what an audition does: the draw, written down as it goes to the engine
    let shots = banks.plan("t.hit", &Play::new());
    banks.tap.as_mut().unwrap().push(TapEvent::Shots { at: 0.0, bank: "t.hit".into(), shots: shots.clone() });
    banks.tap.as_mut().unwrap().push(TapEvent::Shots { at: 0.5, bank: "t.hit".into(), shots });
    let events = banks.tap.take().unwrap();
    let r = render(&root, &banks, &Setup::default(), &Job::Events(events)).unwrap();
    assert!(r.seconds > 0.9, "two plays half a second apart ({} s)", r.seconds);
    let (l, _) = r.channels();
    let half = l.len() / 2;
    let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak(&l[..half]) > 0.01 && peak(&l[half..]) > 0.01, "both plays are heard");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_board_says_the_state_of_the_engine_and_runs_the_consoles_commands() {
    let mut app = App::new();
    app.insert_resource(bevy_gobo::AudioBackend::Off);
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), prism_sound::EditorPlugin));
    app.finish();
    app.cleanup();
    app.update();
    let board = live::read(app.world());
    assert_eq!(board.channels.len(), 11);
    assert_eq!(board.buses.len(), 6);
    assert_eq!(board.groups.len(), 4);
    assert_eq!(board.state, "normal");
    let said = live::command(app.world_mut(), "bus music:0.5");
    assert!(said.contains("music = 0.50"), "{said}");
    let said = live::command(app.world_mut(), "snapshot fight");
    assert!(said.contains("ok"), "{said}");
    let said = live::command(app.world_mut(), "mute beds");
    assert!(said.contains("muted"), "{said}");
    let board = live::read(app.world());
    assert_eq!(board.buses.iter().find(|b| b.name == "Music").map(|b| b.volume), Some(0.5));
    assert!(board.channels.iter().any(|c| c.name == "Beds" && c.muted));
    // the Studio asks through the resource, the game answers once
    app.world_mut().resource_mut::<prism_sound::SoundLive>().wanted = true;
    app.world_mut().resource_mut::<prism_sound::SoundLive>().command = "7 bus sfx:0.25".into();
    app.update();
    app.update();
    let live = app.world().resource::<prism_sound::SoundLive>();
    assert_eq!(live.done, 7);
    assert!(live.reply.contains("sfx = 0.25"), "{}", live.reply);
    assert!(live.seq > 0, "the board was published");
    assert!(app.world().resource::<bevy_gobo::GoboAudio>().loudness_is_on(), "wanted turns the analyser on");
}

#[test]
fn the_audition_loads_plays_and_records() {
    use prism_sound::audition;
    let dir = std::env::temp_dir().join(format!("prism-audition-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("audio")).unwrap();
    tone(&dir.join("audio/t.wav"), 440.0, 0.3);
    let mut app = App::new();
    app.insert_resource(bevy_gobo::AudioBackend::Offline);
    app.add_plugins((MinimalPlugins, AssetPlugin { file_path: dir.to_string_lossy().into_owned(), ..default() }, bevy::transform::TransformPlugin, prism_sound::EditorPlugin));
    app.finish();
    app.cleanup();
    let files = vec![
        ("a.sound.data.ron".to_string(), "(version: 1, type: \"SoundBank\", parent: None, values: (id: \"t.tone\", channel: Impacts, variations: [(file: \"audio/t.wav\")], params: [(name: \"force\", target: Volume, curve: [(0.0, -12.0), (1.0, 0.0)])]))".to_string()),
        ("b.sound.data.ron".to_string(), "not ron".to_string()),
    ];
    let loaded = audition::load(app.world_mut(), &files);
    assert_eq!((loaded.banks, loaded.errors.len()), (1, 1));
    let params = audition::params_of(app.world(), "t.tone");
    assert_eq!(params.len(), 1);
    assert_eq!((params[0].from, params[0].to), (0.0, 1.0));
    audition::record(app.world_mut(), true);
    let lines = audition::plan(app.world(), "t.tone", Some(Vec3::new(3.0, 0.0, -2.0)), &[("force".into(), 0.5)]);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("t.wav") && lines[0].contains("-6.0 dB"), "{lines:?}");
    for _ in 0..200 {
        app.update();
    }
    let heard = audition::start(app.world_mut(), "t.tone", Some(Vec3::new(3.0, 0.0, -2.0)), &[("force".into(), 0.5)], true);
    assert_eq!(heard.lines.len(), 1);
    audition::stop(app.world_mut(), &heard);
    let events = audition::record(app.world_mut(), false).unwrap();
    assert_eq!(events.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
