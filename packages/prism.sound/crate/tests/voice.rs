//! The voices of the creatures without an engine: the rules of the calls (gaps, the cap), the numbers a call hands its bank, the mood and belly words, the banks a voice must have.
use prism_sound::data::*;
use prism_sound::voice::{bank_of, capped, gap, numbers, voice_problems, Belly, CallSound, Mood, CALLS, CAP, REACH};
use prism_sound::{SoundBanks, VoiceLog};

fn bank(id: &str) -> SoundBank {
    read_bank(&format!("(version: 1, type: \"SoundBank\", values: (id: \"{id}\", variations: [(file: \"audio/x.wav\")]))")).unwrap()
}

#[test]
fn the_twelve_calls_and_what_the_cap_holds_back() {
    assert_eq!(CALLS.len(), 12);
    for call in ["idle", "alert", "hunt", "attack", "hurt", "flee", "die", "hungry", "fed", "digest", "warn", "feint"] {
        assert!(CALLS.contains(&call), "{call}");
        assert_eq!(bank_of("boar", call), format!("creature.boar.{call}"));
    }
    // a day of calls is held back for the far ones; a blow, a death, a warning and an attack always sound
    for call in ["hurt", "die", "warn", "attack"] {
        assert!(!capped(call), "{call}");
    }
    for call in ["idle", "alert", "hunt", "flee", "hungry", "fed", "digest", "feint"] {
        assert!(capped(call), "{call}");
    }
    assert_eq!(CAP, 4);
    const { assert!(REACH > 30.0) };
}

#[test]
fn a_creature_does_not_stutter_and_a_death_is_said_once() {
    assert!(gap("hurt") < gap("idle"), "a second blow in a breath is another cry");
    assert!(gap("hurt") >= 0.3);
    assert!(gap("die") >= 5.0, "a death is said once");
    assert!(gap("warn") > 0.0 && gap("attack") > 0.0);
}

#[test]
fn a_call_hands_its_bank_three_clamped_numbers() {
    let n = numbers(1.7, 10.0, -0.3);
    assert_eq!(n, vec![("grade", 1.0), ("level", 0.5), ("life", 0.0)]);
    let n = numbers(0.25, 40.0, 0.6);
    assert_eq!(n, vec![("grade", 0.25), ("level", 1.0), ("life", 0.6)]);
}

#[test]
fn the_words_scripts_use_for_mood_and_belly() {
    assert_eq!(Mood::parse("hunt"), Some(Mood::Hunt));
    assert_eq!(Mood::parse("flee"), Some(Mood::Flee));
    assert_eq!(Mood::parse("calm"), Some(Mood::Calm));
    assert_eq!(Mood::parse("dead"), Some(Mood::Dead));
    assert_eq!(Mood::parse("sulking"), None);
    assert_eq!(Belly::parse("digest"), Some(Belly::Digest));
    assert_eq!(Belly::parse("hungry"), Some(Belly::Hungry));
    assert_eq!(Belly::parse("fed"), Some(Belly::Fed));
    assert_eq!(Belly::parse("normal"), Some(Belly::Normal));
    assert_eq!(Belly::parse("full"), None);
}

#[test]
fn a_species_leaves_its_timers_out_and_gets_the_defaults() {
    let calls: CallSound = ron::from_str("(idle: (9.0, 24.0))").unwrap();
    assert_eq!(calls.idle, (9.0, 24.0));
    assert_eq!(calls.hunt, CallSound::default().hunt);
    let none: CallSound = ron::from_str("()").unwrap();
    assert_eq!(none, CallSound::default());
    let (lo, hi) = none.idle;
    assert!(0.0 < lo && lo < hi);
}

#[test]
fn a_voice_needs_only_data_a_cry_and_a_death() {
    let mut banks = SoundBanks::seeded(1);
    assert_eq!(voice_problems(&banks, "newcomer").len(), 2);
    banks.add(bank("creature.newcomer.hurt"));
    assert_eq!(voice_problems(&banks, "newcomer"), vec!["the voice `newcomer` has no bank `creature.newcomer.die`".to_string()]);
    banks.add(bank("creature.newcomer.die"));
    assert!(voice_problems(&banks, "newcomer").is_empty(), "the rest of the calls are optional: a species without `hungry` is just silent there");
}

#[test]
fn the_log_counts_what_sounded() {
    let log = VoiceLog::default();
    assert_eq!(log.count("hurt"), 0);
}
