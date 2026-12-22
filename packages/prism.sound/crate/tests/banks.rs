//! The rules of the package that need no engine: reading the data, the draw, the parameters, the layers, the lookups and the checks.
use bevy::prelude::*;
use prism_sound::data::*;
use prism_sound::{Play, SoundBanks, SoundContext};

fn bank(text: &str) -> SoundBank {
    read_bank(&format!("(version: 1, type: \"SoundBank\", values: ({text}))")).unwrap()
}

fn banks_with(list: &[&str]) -> SoundBanks {
    let mut b = SoundBanks::seeded(7);
    for t in list {
        b.add(bank(t));
    }
    b
}

#[test]
fn a_bank_is_read_from_its_data_file_and_a_bad_one_says_what_is_wrong() {
    let b = bank(r#"id: "hit.flesh", channel: Impacts, variations: [(file: "audio/a.wav"), (file: "audio/b.wav", weight: 2.0)], volume: 0.4, volume_db: (-1.5, 1.5), pitch_st: (-1.0, 1.0), spatial: Some((min: 2.0, max: 40.0)), voices: (max: 4, steal: Oldest), params: [(name: "force", target: Volume, curve: [(0.0, -4.0), (1.0, 3.0)])]"#);
    assert_eq!(b.id, "hit.flesh");
    assert_eq!(b.variations.len(), 2);
    assert_eq!(b.variations[1].weight, 2.0);
    assert_eq!(b.spatial.unwrap().max, 40.0);
    assert_eq!(b.voices.max, 4);
    assert!(b.problems().is_empty());
    let bad = |t: &str| read_bank(&format!("(version: 1, type: \"SoundBank\", values: ({t}))")).unwrap_err();
    assert!(bad(r#"variations: [(file: "a.wav")]"#).contains("needs an id"));
    assert!(bad(r#"id: "x""#).contains("plays nothing"));
    assert!(bad(r#"id: "x", variations: [(file: "a.wav", weight: -1.0)]"#).contains("weights"));
    assert!(bad(r#"id: "x", variations: [(file: "")]"#).contains("no file"));
    assert!(bad(r#"id: "x", variations: [(file: "a.wav")], pitch_st: (1.0, -1.0)"#).contains("high to low"));
    assert!(bad(r#"id: "x", variations: [(file: "a.wav")], params: [(name: "f", target: Layer(2), curve: [(0.0, 0.0)])]"#).contains("layer 2"));
    assert!(bad(r#"id: "x", variations: [(file: "a.wav")], params: [(name: "f", curve: [(1.0, 0.0), (0.0, 0.0)])]"#).contains("curve"));
    assert!(bad(r#"id: "x", variations: [(file: "a.wav")], chance: 2.0"#).contains("chance"));
    assert!(read_bank("(version: 1, type: \"Matter\", values: ())").unwrap_err().contains("not `SoundBank`"));
}

#[test]
fn the_other_data_types_are_read_too() {
    let mix = read_mix(r#"(version: 1, type: "Mix", values: (states: [(name: "fight", channels: [(Beds, -6.0)], groups: [(World, -2.0)], cutoffs: [(Music, 900.0)], echo_db: -3.0)], ducks: [(id: "x", on: "ui.confirm", channels: [(Music, -3.0)], attack: 0.03, hold: 0.25, release: 0.5)]))"#).unwrap();
    assert_eq!((mix.ducks[0].on.as_str(), mix.ducks[0].channels[0].1), ("ui.confirm", -3.0));
    assert_eq!(mix.states[0].name, "fight");
    let state = prism_sound::mix_state(&mix.states[0]);
    assert_eq!(state.channel_db[bevy_gobo::Channel::Beds.index()], -8.0, "its own gain, then the group shift");
    assert_eq!(state.channel_db[bevy_gobo::Channel::Impacts.index()], -2.0, "a group's shift goes on every channel of the group");
    assert_eq!(state.cutoff_hz[bevy_gobo::Group::Music as usize], 900.0);
    let space = read_space(r#"(version: 1, type: "Space", values: (id: "forge", echo: (room_size: 0.3, level_db: -18.0), outside_db: -9.0, outside_cutoff_hz: 1500.0, ambience_in: 0.3))"#).unwrap();
    assert_eq!((space.id.as_str(), space.outside_db, space.echo.room_size), ("forge", -9.0, 0.3));
    let surface = read_surface(r#"(version: 1, type: "Surface", values: (id: "stone", matter: "stone", step: "step.stone", wet_step: "step.stone_wet"))"#).unwrap();
    assert_eq!((surface.matter.as_str(), surface.wet_step.as_str()), ("stone", "step.stone_wet"));
    let rule = read_impact(r#"(version: 1, type: "ImpactRule", values: (tool: "iron", target: "flesh", bank: "hit.flesh", marks: [("weak", "fight.weak_point")]))"#).unwrap();
    assert_eq!(rule.marks[0].1, "fight.weak_point");
    assert!(read_space(r#"(version: 1, type: "Space", values: ())"#).is_err());
    assert!(read_impact(r#"(version: 1, type: "ImpactRule", values: (tool: "iron"))"#).is_err());
}

#[test]
fn a_curve_goes_straight_between_its_points_and_holds_at_the_ends() {
    let r = ParamRule { name: "force".into(), target: ParamTarget::Volume, curve: vec![(0.0, -4.0), (0.5, 0.0), (1.0, 6.0)] };
    assert_eq!(r.at(-1.0), -4.0);
    assert_eq!(r.at(0.25), -2.0);
    assert_eq!(r.at(0.75), 3.0);
    assert_eq!(r.at(9.0), 6.0);
}

#[test]
fn the_draw_follows_the_weights_and_never_repeats_the_last_when_told_not_to() {
    let mut b = banks_with(&[r#"id: "w", variations: [(file: "a.wav", weight: 1.0), (file: "b.wav", weight: 3.0)], avoid_last: 0"#, r#"id: "n", variations: [(file: "a.wav"), (file: "b.wav"), (file: "c.wav")], avoid_last: 1"#, r#"id: "one", variations: [(file: "a.wav")], avoid_last: 3"#]);
    let mut count = [0u32; 2];
    for _ in 0..4000 {
        let shot = &b.plan("w", &Play::new())[0];
        count[(shot.sound.path == "audio/b.wav".replace("audio/", "") || shot.sound.path == "b.wav") as usize] += 1;
    }
    let share = count[1] as f32 / 4000.0;
    assert!((0.70..0.80).contains(&share), "b is drawn 3 times in 4: {share}");
    let mut last = String::new();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..300 {
        let shot = &b.plan("n", &Play::new())[0];
        assert_ne!(shot.sound.path, last, "the last one is not drawn again");
        last = shot.sound.path.clone();
        seen.insert(last.clone());
    }
    assert_eq!(seen.len(), 3, "all three come");
    // one variation can only repeat
    assert_eq!(b.plan("one", &Play::new())[0].sound.path, "a.wav");
    assert_eq!(b.plan("one", &Play::new())[0].sound.path, "a.wav");
}

#[test]
fn level_and_pitch_are_drawn_inside_their_ranges_and_do_vary() {
    let mut b = banks_with(&[r#"id: "r", variations: [(file: "a.wav")], volume: 0.5, volume_db: (-2.0, 2.0), pitch: 1.0, pitch_st: (-1.0, 1.0)"#]);
    let (mut vols, mut pitches) = (vec![], vec![]);
    for _ in 0..500 {
        let s = &b.plan("r", &Play::new())[0].sound;
        vols.push(s.volume);
        pitches.push(s.pitch);
    }
    let amp = |db: f32| 10f32.powf(db / 20.0);
    assert!(vols.iter().all(|v| (0.5 * amp(-2.0) - 1e-4..=0.5 * amp(2.0) + 1e-4).contains(v)), "level stays in range");
    assert!(pitches.iter().all(|p| (2f32.powf(-1.0 / 12.0) - 1e-4..=2f32.powf(1.0 / 12.0) + 1e-4).contains(p)), "pitch stays in range");
    let spread = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
    assert!(spread(&vols) > 0.1 && spread(&pitches) > 0.08, "it varies: {} {}", spread(&vols), spread(&pitches));
    // the ask scales the bank
    let s = &b.plan("r", &Play::new().volume(0.5).pitch(2.0))[0].sound;
    assert!(s.volume < 0.5 * amp(2.0) * 0.5 + 1e-3 && s.pitch > 1.8, "the ask's factors apply: {} {}", s.volume, s.pitch);
}

#[test]
fn parameters_move_the_level_the_pitch_and_a_layer_and_pick_a_variation() {
    let mut b = banks_with(&[r#"id: "p", variations: [(file: "soft.wav", when: Some(("force", -1.0, 0.5))), (file: "hard.wav", when: Some(("force", 0.5, 9.0)))], volume: 1.0,
        layers: [(name: "body", variations: [(file: "body.wav")], gain_db: -80.0)],
        params: [(name: "force", target: Volume, curve: [(0.0, -6.0), (1.0, 6.0)]), (name: "force", target: Pitch, curve: [(0.0, 0.0), (1.0, -12.0)]), (name: "force", target: Layer(0), curve: [(0.0, 0.0), (1.0, 80.0)])]"#]);
    let soft = b.plan("p", &Play::new().with("force", 0.0));
    assert_eq!(soft[0].sound.path, "soft.wav");
    assert!((soft[0].sound.volume - 0.5012).abs() < 1e-3, "-6 dB: {}", soft[0].sound.volume);
    assert_eq!(soft.len(), 1, "the body layer is off at -80 dB");
    let hard = b.plan("p", &Play::new().with("force", 1.0));
    assert_eq!(hard[0].sound.path, "hard.wav");
    assert!((hard[0].sound.volume - 1.9953).abs() < 1e-3, "+6 dB: {}", hard[0].sound.volume);
    assert!((hard[0].sound.pitch - 0.5).abs() < 1e-3, "an octave down: {}", hard[0].sound.pitch);
    assert_eq!(hard.len(), 2, "the body layer comes in at full force");
    assert_eq!(hard[1].sound.path, "body.wav");
    assert_eq!(hard[1].sound.bank.as_deref(), Some("p/body"));
    // no parameter given: nothing moves, and any variation may come
    let plain = b.plan("p", &Play::new());
    assert!((plain[0].sound.volume - 1.0).abs() < 1e-4 && plain.len() == 1);
}

#[test]
fn layers_have_a_delay_a_chance_and_wait_for_a_parameter() {
    let mut b = banks_with(&[r#"id: "l", variations: [(file: "main.wav")], layers: [
        (name: "tail", variations: [(file: "tail.wav")], delay: 0.25, gain_db: -6.0, pitch: 0.5),
        (name: "maybe", variations: [(file: "maybe.wav")], chance: 0.3),
        (name: "crack", variations: [(file: "crack.wav")], needs: "cracked")]"#]);
    let shots = b.plan("l", &Play::new());
    let tail = shots.iter().find(|s| s.sound.path == "tail.wav").unwrap();
    assert_eq!(tail.delay, 0.25);
    assert!((tail.sound.volume - 0.5012).abs() < 1e-3 && (tail.sound.pitch - 0.5).abs() < 1e-4);
    assert!(shots.iter().all(|s| s.sound.path != "crack.wav"), "the crack waits for `cracked`");
    let cracked = b.plan("l", &Play::new().with("cracked", 1.0));
    assert!(cracked.iter().any(|s| s.sound.path == "crack.wav"));
    let mut maybe = 0;
    for _ in 0..1000 {
        maybe += b.plan("l", &Play::new()).iter().filter(|s| s.sound.path == "maybe.wav").count();
    }
    assert!((230..370).contains(&maybe), "a layer of chance 0.3 comes about 3 times in 10: {maybe}");
}

#[test]
fn a_bank_with_a_chance_plays_only_that_often_and_a_missing_bank_plays_nothing() {
    let mut b = banks_with(&[r#"id: "c", variations: [(file: "a.wav")], chance: 0.5"#]);
    let n = (0..1000).filter(|_| !b.plan("c", &Play::new()).is_empty()).count();
    assert!((430..570).contains(&n), "{n}");
    assert!(b.plan("nothing", &Play::new()).is_empty());
    assert_eq!(b.plays["c"] as usize, n, "only what played is counted");
}

#[test]
fn a_bank_says_where_how_far_and_how_many_voices() {
    let mut b = banks_with(&[r#"id: "v", channel: Voices, variations: [(file: "a.wav")], spatial: Some((min: 3.0, max: 40.0, rolloff: 1.5)), voices: (max: 2, min_interval: 0.2, priority: Some(7), steal: Drop), looping: true"#]);
    let s = &b.plan("v", &Play::new().at(Vec3::new(1.0, 0.0, 2.0)))[0].sound;
    assert_eq!(s.channel, bevy_gobo::Channel::Voices);
    assert_eq!(s.place, bevy_gobo::Place::At(Vec3::new(1.0, 0.0, 2.0)));
    assert_eq!((s.spatial.min, s.spatial.max, s.spatial.rolloff), (3.0, 40.0, 1.5));
    assert_eq!(s.priority, Some(7));
    let limit = s.limit.unwrap();
    assert_eq!((limit.max, limit.min_interval, limit.steal_oldest), (2, 0.2, false));
    assert!(s.random_start, "a loop starts anywhere");
    assert_eq!(s.bank.as_deref(), Some("v"));
    // another channel on ask (`sound::ui`)
    let ui = &b.plan("v", &Play::new().channel(SoundChannel::Interface))[0].sound;
    assert_eq!(ui.channel, bevy_gobo::Channel::Interface);
}

#[test]
fn the_same_seed_gives_the_same_sounds() {
    let text = r#"id: "d", variations: [(file: "a.wav"), (file: "b.wav"), (file: "c.wav")], volume_db: (-3.0, 3.0), pitch_st: (-2.0, 2.0)"#;
    let run = |seed| {
        let mut b = SoundBanks::seeded(seed);
        b.add(bank(text));
        (0..20).map(|_| { let s = b.plan("d", &Play::new()).remove(0).sound; (s.path, s.volume.to_bits(), s.pitch.to_bits()) }).collect::<Vec<_>>()
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3), run(4));
}

#[test]
fn a_blow_finds_its_rule_by_the_pair_and_then_by_the_target_alone() {
    let mut b = SoundBanks::default();
    b.add_data(prism_sound::SoundData::Impact(read_impact(r#"(version: 1, type: "ImpactRule", values: (tool: "any", target: "flesh", bank: "hit.flesh"))"#).unwrap()));
    b.add_data(prism_sound::SoundData::Impact(read_impact(r#"(version: 1, type: "ImpactRule", values: (tool: "iron", target: "flesh", bank: "hit.iron_flesh"))"#).unwrap()));
    assert_eq!(b.impact_rule("iron", "flesh").unwrap().bank, "hit.iron_flesh");
    assert_eq!(b.impact_rule("wood", "flesh").unwrap().bank, "hit.flesh");
    assert!(b.impact_rule("wood", "stone").is_none());
}

#[test]
fn the_check_finds_missing_files_and_banks_that_are_named_but_not_there() {
    let mut b = banks_with(&[r#"id: "a", variations: [(file: "audio/here.wav")], layers: [(name: "x", variations: [(file: "audio/gone.wav")])]"#]);
    b.add_data(prism_sound::SoundData::Impact(read_impact(r#"(version: 1, type: "ImpactRule", values: (tool: "any", target: "t", bank: "a", marks: [("weak", "nope")]))"#).unwrap()));
    b.add_data(prism_sound::SoundData::Surface(read_surface(r#"(version: 1, type: "Surface", values: (id: "s", step: "a", run: "ghost"))"#).unwrap()));
    let problems = b.problems(&|f| f == "audio/here.wav");
    assert!(problems.iter().any(|p| p.contains("audio/gone.wav")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("no bank `nope`")), "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("no bank `ghost`")), "{problems:?}");
    assert_eq!(problems.len(), 3);
}

#[test]
fn the_context_is_set_by_name_and_says_when_the_name_or_the_value_is_wrong() {
    let mut c = SoundContext::default();
    assert!(!c.inside());
    c.set("space", "forge").unwrap();
    c.set("danger", "1.7").unwrap();
    c.set("raining", "true").unwrap();
    c.set("hour", "26").unwrap();
    assert!(c.inside() && c.danger == 1.0 && c.raining && (c.hour - 2.0).abs() < 1e-4);
    assert!(c.set("danger", "much").unwrap_err().contains("not a number"));
    assert!(c.set("mood", "x").unwrap_err().contains("no `mood`"));
    assert_eq!(c.get("space"), "forge");
    for k in SoundContext::KEYS {
        assert!(!c.get(k).is_empty() || k == "zone" || k == "surface" || k == "place", "{k}");
    }
}

#[test]
fn creature_sound_data_is_the_sound_section_of_its_file() {
    let body = prism_sound::body::read(r#"(version: 1, type: "Creature", values: (kit: (), sound: (material: "hide", voice: "boar")))"#).unwrap();
    assert_eq!((body.material.as_str(), body.voice.as_str()), ("hide", "boar"));
    let none = prism_sound::body::read(r#"(version: 1, type: "Creature", values: ())"#).unwrap();
    assert_eq!(none, prism_sound::BodySound::default());
}

#[test]
fn a_fact_held_by_hand_is_not_changed_by_what_the_game_tells_until_it_is_let_go() {
    use prism_sound::SoundContext;
    let mut ctx = SoundContext::default();
    ctx.tell("danger", "0.2").unwrap();
    assert_eq!(ctx.get("danger"), "0.20");
    ctx.force("danger", "0.9").unwrap();
    assert!(ctx.is_forced("danger"));
    ctx.tell("danger", "0.0").unwrap();
    assert_eq!(ctx.get("danger"), "0.90", "the game's word does not change a held fact");
    ctx.tell("candle", "0.4").unwrap();
    assert_eq!(ctx.get("candle"), "0.40", "other facts follow the game");
    ctx.force("danger", "auto").unwrap();
    assert!(!ctx.is_forced("danger"));
    ctx.tell("danger", "0.1").unwrap();
    assert_eq!(ctx.get("danger"), "0.10");
    assert!(ctx.force("weather", "x").is_err());
    assert!(ctx.force("danger", "lots").is_err());
}
