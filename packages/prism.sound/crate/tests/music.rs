//! The music's own rules, without the engine: the data reads and says what is wrong with it, a layer follows the tension, a switch finds the next bar, a state's conditions hold or
//! do not, and the tension is the largest of what makes it.
use prism_sound::data::{Hold, Music, MusicLayer, Score, read_music, read_score};
use prism_sound::{MusicDirector, SoundContext};
use std::collections::BTreeMap;

fn piece() -> Music {
    read_music(
        "(version: 1, type: \"Music\", values: (id: \"p\", stems: [(id: \"a\", file: \"audio/music/p_a.stem.ogg\"), (id: \"b\", file: \"audio/music/p_b.stem.ogg\")], length: 8.0, bars: [0.0, 2.0, 4.0, 6.0], loops: true, layers: [(stem: \"b\", from: 0.2, full: 0.4, until: 0.6, out_width: 0.1)]))",
    )
    .expect("the piece reads")
}

#[test]
fn a_piece_reads_and_is_checked() {
    let p = piece();
    assert!(p.problems().is_empty(), "{:?}", p.problems());
    assert_eq!(p.stems.len(), 2);
    assert!(p.layer("b").is_some() && p.layer("a").is_none(), "a stem with no layer is always heard");
    // what is wrong is said when the file is read (the first thing)
    let wrong = |text: &str| read_music(&format!("(version: 1, type: \"Music\", values: ({text}))")).unwrap_err();
    assert!(wrong("id: \"q\", stems: [(id: \"a\", file: \"x.stem.ogg\"), (id: \"a\", file: \"y.stem.ogg\")], length: 4.0").contains("twice"));
    assert!(wrong("id: \"q\", stems: [(id: \"a\", file: \"x.stem.ogg\")], length: 4.0, bars: [0.0, 3.0, 2.0]").contains("bars must grow"));
    assert!(wrong("id: \"q\", stems: [(id: \"a\", file: \"x.stem.ogg\")], length: 4.0, layers: [(stem: \"zz\")]").contains("`zz`"));
    assert!(wrong("id: \"q\", length: 4.0").contains("no stems"));
    assert!(read_music("(version: 1, type: \"Score\", values: (id: \"x\"))").is_err(), "a file of another type does not read as music");
}

#[test]
fn a_layer_comes_in_between_from_and_full_and_goes_out_after_until() {
    let l = MusicLayer { stem: "b".into(), from: 0.2, full: 0.4, until: 0.6, out_width: 0.1, ..Default::default() };
    for (t, want) in [(0.0, 0.0), (0.2, 0.0), (0.3, 0.5), (0.4, 1.0), (0.6, 1.0), (0.65, 0.5), (0.7, 0.0), (1.0, 0.0)] {
        assert!((l.gain(t) - want).abs() < 1.0e-4, "at {t}: {} not {want}", l.gain(t));
    }
    let always = MusicLayer::default();
    assert_eq!(always.gain(0.0), 1.0);
    assert_eq!(always.gain(1.0), 1.0, "no `until`: it never goes out");
    let step = MusicLayer { from: 0.5, full: 0.5, ..Default::default() };
    assert_eq!((step.gain(0.49), step.gain(0.5)), (0.0, 1.0));
}

#[test]
fn a_switch_waits_for_the_next_bar_and_the_end_counts_as_one() {
    let p = piece();
    assert!((p.to_next_bar(0.5) - 1.5).abs() < 1.0e-4);
    assert!((p.to_next_bar(2.0) - 2.0).abs() < 1.0e-4, "on a bar: the next one");
    assert!((p.to_next_bar(1.99) - 0.01).abs() < 1.0e-4 || (p.to_next_bar(1.99) - 2.01).abs() < 1.0e-3);
    assert!((p.to_next_bar(7.5) - 0.5).abs() < 1.0e-4, "the end of the piece is a bar");
    assert!((p.to_next_bar(8.5) - 1.5).abs() < 1.0e-4, "a playhead past the end wraps");
}

fn score() -> Score {
    read_score(
        "(version: 1, type: \"Score\", values: (id: \"s\", states: [(id: \"fight\", piece: \"p\", when: (hunted_above: Some(0.5)), stay: (hunted_above: Some(0.18)), next: \"after\"), (id: \"after\", piece: \"p\", only_next: true), (id: \"bench\", piece: \"p\", when: (cues: [\"craft\"])), (id: \"city\", piece: \"p\", when: (zones: [\"casca\", \"square\"], not_cues: [\"dead\"]))], stingers: [(id: \"burn\", piece: \"p\", jolt: 0.6)]))",
    )
    .expect("the score reads")
}

#[test]
fn a_score_reads_and_says_what_is_wrong_with_it() {
    let s = score();
    assert!(s.problems().is_empty(), "{:?}", s.problems());
    assert!(s.state("fight").is_some() && s.stinger("burn").is_some());
    let wrong = |text: &str| read_score(&format!("(version: 1, type: \"Score\", values: (id: \"x\", {text}))")).unwrap_err();
    assert!(wrong("states: [(id: \"a\", piece: \"p\")]").contains("no `when`"));
    assert!(wrong("states: [(id: \"b\", piece: \"p\", when: (cues: [\"c\"]), next: \"nowhere\")]").contains("`nowhere`"));
    assert!(wrong("states: [(id: \"b\", piece: \"p\", when: (cues: [\"c\"]), silence: (5.0, 2.0))]").contains("less to more"));
}

#[test]
fn a_hold_needs_every_condition_it_names() {
    let s = score();
    let mut ctx = SoundContext::default();
    let cues: BTreeMap<String, f32> = BTreeMap::new();
    let fight = &s.state("fight").unwrap().when;
    assert!(!prism_sound::music::holds(fight, &ctx, 0.0, &cues));
    ctx.hunted = 0.6;
    assert!(prism_sound::music::holds(fight, &ctx, 0.0, &cues));
    let stay = &s.state("fight").unwrap().stay;
    ctx.hunted = 0.3;
    assert!(prism_sound::music::holds(stay, &ctx, 0.0, &cues) && !prism_sound::music::holds(fight, &ctx, 0.0, &cues), "it stays on a lower line than the one that brings it in");
    let city = &s.state("city").unwrap().when;
    ctx.zone = "casca".into();
    assert!(prism_sound::music::holds(city, &ctx, 0.0, &cues));
    let mut dead = cues.clone();
    dead.insert("dead".into(), f32::INFINITY);
    assert!(!prism_sound::music::holds(city, &ctx, 0.0, &dead), "a cue that is on and a state that wants it off");
    ctx.zone = "deep".into();
    assert!(!prism_sound::music::holds(city, &ctx, 0.0, &cues));
    let bench = &s.state("bench").unwrap().when;
    let mut craft = cues.clone();
    craft.insert("craft".into(), f32::INFINITY);
    assert!(!prism_sound::music::holds(bench, &ctx, 0.0, &cues) && prism_sound::music::holds(bench, &ctx, 0.0, &craft));
    assert!(Hold::default().is_empty() && !bench.is_empty());
}

#[test]
fn the_tension_is_the_largest_of_the_hunter_the_creatures_the_flame_and_a_jolt() {
    let s = score();
    let dir = MusicDirector::default();
    let mut ctx = SoundContext::default();
    assert_eq!(dir.wanted_tension(&s, &ctx), 0.0);
    ctx.danger = 1.0;
    assert!((dir.wanted_tension(&s, &ctx) - 0.35).abs() < 1.0e-4, "a calm creature at your feet is a third of the worst");
    ctx.hunted = 0.8;
    assert!((dir.wanted_tension(&s, &ctx) - 0.8).abs() < 1.0e-4, "a hunter is felt in full");
    ctx = SoundContext::default();
    ctx.candle = 0.2;
    assert_eq!(dir.wanted_tension(&s, &ctx), 0.0, "the flame makes tension only below its line");
    ctx.candle = 0.19;
    assert!(dir.wanted_tension(&s, &ctx) > 0.35, "{}", dir.wanted_tension(&s, &ctx));
    ctx.candle = 0.0;
    assert!((dir.wanted_tension(&s, &ctx) - 1.0).abs() < 1.0e-4, "a flame that is out is the worst");
}

#[test]
fn the_context_has_the_hunted_fact() {
    let mut ctx = SoundContext::default();
    assert!(SoundContext::KEYS.contains(&"hunted") && SoundContext::KEYS.len() == 13);
    ctx.set("hunted", "0.7").unwrap();
    assert_eq!(ctx.get("hunted"), "0.70");
    assert_eq!(ctx.number("hunted"), 0.7);
    ctx.set("hunted", "9").unwrap();
    assert_eq!(ctx.hunted, 1.0, "it is a share, from 0 to 1");
    ctx.force("hunted", "0.2").unwrap();
    ctx.tell("hunted", "0.9").unwrap();
    assert_eq!(ctx.hunted, 0.2, "a held fact is not changed by the game");
}

#[test]
fn a_cue_that_a_hand_holds_is_not_changed_by_the_game() {
    let mut dir = MusicDirector::default();
    dir.cue("craft", true);
    assert!(dir.cue_on("craft"));
    dir.cue("craft", false);
    assert!(!dir.cue_on("craft"));
    dir.force_cue("craft", Some(true));
    dir.cue("craft", false);
    assert!(dir.cue_on("craft"), "the game's word is ignored while the cue is held");
    dir.force_cue("craft", None);
    dir.cue("craft", false);
    assert!(!dir.cue_on("craft"), "let go: the game decides again");
    dir.cue_for("master", 2.0);
    assert!(dir.cue_on("master"));
}
