//! Ducks, captions and subtitles without the sound engine's backend: what the data says is read and checked, a bank that plays starts its duck and writes its line, the line
//! follows the side and the distance, and the same words renew a line instead of piling up.
use bevy::prelude::*;
use bevy_gobo::{GoboAudio, Place};
use prism_sound::ambience::holds;
use prism_sound::data::{read_ambience, read_bank, read_mix, Mix, SoundBank};
use prism_sound::subtitles::{self, MAX_LINES};
use prism_sound::{define_ducks, Play, SoundBanks, SoundContext, Subtitles};

fn bank(text: &str) -> SoundBank {
    read_bank(&format!("(version: 1, type: \"SoundBank\", values: ({text}))")).unwrap()
}

fn mix(text: &str) -> Mix {
    read_mix(&format!("(version: 1, type: \"Mix\", values: ({text}))")).unwrap()
}

#[test]
fn a_duck_says_what_goes_down_and_when_and_a_bad_one_says_what_is_wrong() {
    let m = mix(r#"ducks: [(id: "hurt", channels: [(Beds, -8.0), (Music, -4.0)], attack: 0.04, hold: 0.6, release: 0.9), (id: "stinger", while_playing: Some(Stingers), channels: [(Music, -6.0)])]"#);
    assert_eq!(m.ducks.len(), 2);
    assert_eq!((m.ducks[0].attack, m.ducks[0].hold, m.ducks[0].release), (0.04, 0.6, 0.9));
    assert!(m.ducks[1].while_playing.is_some());
    assert!(m.ducks.iter().all(|d| d.problems().is_empty()));
    let bad = |text: &str| mix(text).ducks.iter().flat_map(|d| d.problems()).collect::<Vec<_>>().join(" | ");
    assert!(bad(r#"ducks: [(id: "x")]"#).contains("lowers nothing"));
    assert!(bad(r#"ducks: [(id: "x", channels: [(Music, 3.0)])]"#).contains("0 to 60"));
    assert!(bad(r#"ducks: [(id: "x", channels: [(Music, -3.0)], release: 0.0)]"#).contains("release"));
    // the bank list sees what a single duck cannot: a bank that does not exist, a name used twice
    let mut banks = SoundBanks::seeded(1);
    banks.mix = mix(r#"ducks: [(id: "x", on: "nothing.here", channels: [(Music, -3.0)]), (id: "x", channels: [(Music, -3.0)])]"#);
    let found = banks.problems(&|_| true).join(" | ");
    assert!(found.contains("no bank `nothing.here`") && found.contains("defined twice"), "{found}");
}

#[test]
fn a_caption_is_part_of_the_bank_and_is_checked() {
    let b = bank(r#"id: "creature.boar.hurt", variations: [(file: "audio/a.wav")], spatial: Some((min: 3.0, max: 40.0)), caption: (text: "Boar cries out", seconds: 2.5)"#);
    assert_eq!((b.caption.text.as_str(), b.caption.seconds, b.caption.range), ("Boar cries out", 2.5, 0.0));
    assert!(b.problems().is_empty());
    let silent = bank(r#"id: "x", variations: [(file: "audio/a.wav")]"#);
    assert!(silent.caption.text.is_empty(), "a bank without a caption writes no line");
    let zero = read_bank(r#"(version: 1, type: "SoundBank", values: (id: "x", variations: [(file: "audio/a.wav")], caption: (text: "Hm", seconds: 0.0)))"#);
    assert!(zero.unwrap_err().contains("caption"), "a line that stays no time is wrong");
}

#[test]
fn a_candle_condition_holds_while_the_flame_is_low_enough() {
    let a = read_ambience(r#"(version: 1, type: "Ambience", values: (id: "hero.low", when: (candle_below: Some(0.45)), beds: [(bank: "hero.heartbeat")], own: true))"#).unwrap();
    assert!(a.own);
    let mut ctx = SoundContext { candle: 0.8, ..Default::default() };
    assert!(!holds(&a.when, &ctx));
    ctx.candle = 0.3;
    assert!(holds(&a.when, &ctx));
}

fn app_with(banks: &[&str]) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let mut b = SoundBanks::seeded(5);
    for t in banks {
        b.add(bank(t));
    }
    b.mix = mix(r#"ducks: [(id: "confirm", on: "ui.confirm", channels: [(Music, -3.0)], hold: 0.2, release: 0.4)]"#);
    app.insert_resource(b);
    let mut audio = GoboAudio::default();
    define_ducks(&mut audio, &app.world().resource::<SoundBanks>().mix.clone());
    app.insert_resource(audio);
    let mut subs = Subtitles::default();
    subs.set_on(true);
    app.insert_resource(subs);
    app.add_systems(Update, subtitles::collect);
    app
}

fn play(app: &mut App, id: &str, at: Option<Vec3>) {
    app.world_mut().resource_scope(|world, mut banks: Mut<SoundBanks>| {
        let mut audio = world.resource_mut::<GoboAudio>();
        let p = match at {
            Some(p) => Play::new().at(p),
            None => Play::new(),
        };
        banks.play(&mut audio, id, &p);
    });
    app.update();
}

const BOAR: &str = r#"id: "boar.hurt", variations: [(file: "audio/a.wav")], spatial: Some((min: 3.0, max: 40.0)), caption: (text: "Boar cries out", seconds: 2.5)"#;
const FLAME: &str = r#"id: "life.flame_out", variations: [(file: "audio/b.wav")], caption: (text: "Your flame goes out", seconds: 5.0)"#;

#[test]
fn a_line_says_the_side_it_came_from_and_the_same_words_renew_it() {
    let mut app = app_with(&[BOAR, FLAME]);
    play(&mut app, "boar.hurt", Some(Vec3::new(-8.0, 0.0, 0.0)));
    play(&mut app, "boar.hurt", Some(Vec3::new(8.0, 0.0, 0.0)));
    let subs = app.world().resource::<Subtitles>();
    assert_eq!(subs.lines.len(), 1, "the same words are one line");
    assert_eq!(subs.lines[0].line(), "Boar cries out >", "the newer sound is the one the line follows");
    play(&mut app, "boar.hurt", Some(Vec3::new(-8.0, 0.0, 0.0)));
    assert_eq!(app.world().resource::<Subtitles>().lines[0].line(), "< Boar cries out");
    play(&mut app, "life.flame_out", None);
    let lines: Vec<String> = app.world().resource::<Subtitles>().lines.iter().map(|l| l.line()).collect();
    assert_eq!(lines, ["< Boar cries out", "Your flame goes out"], "a sound with no place has no side");
}

#[test]
fn a_far_sound_is_marked_and_what_is_out_of_earshot_writes_nothing() {
    let mut app = app_with(&[BOAR]);
    play(&mut app, "boar.hurt", Some(Vec3::new(0.0, 0.0, 25.0)));
    assert!(app.world().resource::<Subtitles>().lines[0].line().ends_with("(far)"));
    let mut app = app_with(&[BOAR]);
    play(&mut app, "boar.hurt", Some(Vec3::new(0.0, 0.0, 90.0)));
    assert!(app.world().resource::<Subtitles>().lines.is_empty(), "past the range of the caption nothing is written");
}

#[test]
fn at_most_four_lines_and_none_while_the_player_wants_none() {
    let ids: Vec<String> = (0..6).map(|i| format!(r#"id: "s{i}", variations: [(file: "audio/a.wav")], caption: (text: "Sound {i}")"#)).collect();
    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    let mut app = app_with(&refs);
    for i in 0..6 {
        play(&mut app, &format!("s{i}"), None);
    }
    let subs = app.world().resource::<Subtitles>();
    assert_eq!(subs.lines.len(), MAX_LINES);
    assert_eq!(subs.lines[0].text, "Sound 2", "the oldest goes first");
    app.world_mut().resource_mut::<Subtitles>().set_on(false);
    play(&mut app, "s5", None);
    assert!(app.world().resource::<Subtitles>().lines.is_empty());
    let _ = Place::None;
}

#[test]
fn a_bank_that_plays_starts_the_duck_that_waits_for_it() {
    let mut app = app_with(&[r#"id: "ui.confirm", variations: [(file: "audio/a.wav")]"#]);
    assert!(app.world().resource::<GoboAudio>().ducking().is_empty());
    play(&mut app, "ui.confirm", None);
    let audio = app.world().resource::<GoboAudio>();
    assert!(audio.ducking().iter().any(|(n, _)| n == "confirm"), "the duck was started by the bank");
}

#[test]
fn a_channel_can_be_heard_from_the_camera_side_and_the_data_gives_it_to_the_engine() {
    use bevy_gobo::{Channel, Vantage};
    let m = mix(r#"views: [(Steps, Camera(3.5))]"#);
    assert_eq!(m.views.len(), 1);
    let mut audio = GoboAudio::default();
    assert_eq!(audio.vantage(Channel::Steps), Vantage::Ears, "the ears are the default");
    prism_sound::define_views(&mut audio, &m);
    assert_eq!(audio.vantage(Channel::Steps), Vantage::Camera(3.5));
    assert_eq!(audio.vantage(Channel::Impacts), Vantage::Ears, "only the channels the data names");
    // the views of two mix files are both kept
    let mut banks = SoundBanks::seeded(1);
    banks.add_data(prism_sound::SoundData::Mix(m));
    banks.add_data(prism_sound::SoundData::Mix(mix(r#"views: [(Voices, Camera(2.0))]"#)));
    assert_eq!(banks.mix.views.len(), 2);
}

#[test]
fn a_blow_that_asks_for_the_ears_on_a_channel_heard_from_the_camera_loses_what_the_mix_says_and_a_view_travels_to_the_sound() {
    use prism_sound::data::SoundView;
    let mut banks = SoundBanks::seeded(1);
    banks.add(bank(r#"id: "t.blow", channel: Impacts, variations: [(file: "audio/a.wav")], spatial: Some((min: 2.0, max: 30.0))"#));
    banks.add(bank(r#"id: "t.step", channel: Steps, variations: [(file: "audio/a.wav")], spatial: Some((min: 2.0, max: 30.0))"#));
    banks.add_data(prism_sound::SoundData::Mix(mix(r#"views: [(Impacts, Camera(3.5))], near_db: -4.0"#)));
    assert_eq!(banks.mix.near_db, -4.0);
    let volume = |banks: &mut SoundBanks, id: &str, play: &Play| banks.plan(id, play).first().expect("it plays").sound.volume;
    let plain = volume(&mut banks, "t.blow", &Play::new());
    let near = volume(&mut banks, "t.blow", &Play::new().view(SoundView::Ears));
    assert!((near / plain - 10f32.powf(-4.0 / 20.0)).abs() < 1e-3, "a bench blow is lowered by near_db: {near} against {plain}");
    // the request reaches the engine's sound
    assert_eq!(banks.plan("t.blow", &Play::new().view(SoundView::Ears)).first().unwrap().sound.vantage, Some(bevy_gobo::Vantage::Ears));
    assert_eq!(banks.plan("t.blow", &Play::new()).first().unwrap().sound.vantage, None);
    // a channel the mix does not hear from the camera loses nothing for asking
    let steps = volume(&mut banks, "t.step", &Play::new());
    assert!((volume(&mut banks, "t.step", &Play::new().view(SoundView::Ears)) - steps).abs() < 1e-6);
}
