//! The Gobo side, end to end: a script in a headless app loads the `runes` module and `scripts/seals.gobo`, draws a reference seal on the pad
//! (`pad_load`, the strokes as text), reads it, and prices, steadies, misreads and describes it, as a game does when the player casts.
use bevy::prelude::*;
use bevy_gobo::testing::WorldTests;
use prism_runes::{PrismPackagePlugin, RunePad};
use serde_json::Value;

const TESTS: &str = r#"
@test coro fn the_pad_reads_the_spark_and_the_rules_price_it() {
    runes::pad_load("@SPARK@")
    assert(runes::pad_strokes() > 0, "the strokes are on the pad")
    let seal = runes::pad_read()
    assert(runes::hour(seal) == "ember", "the spark is Ember, the pad gave `{seal}`")
    assert(hour_of(seal) == Hour::Ember, "the enum is Ember")
    assert(runes::valid(seal), "a seal that was read is valid text")
    assert(runes::pad_warnings() == "", "nothing was left unread: {runes::pad_warnings()}")
    assert(runes::quality(seal) > 0.7, "clean strokes are drawn well")
    assert(runes::heat(seal, nowhere()) == 8, "the spark costs 8, not {runes::heat(seal, nowhere())}")
    assert(runes::circle_needed(seal) == 1, "a first Circle writes it")
    assert(runes::fits(seal, 1), "the spark fits the first Circle")
    assert(runes::load(seal) == 5 and runes::rune_count(seal) == 3 and runes::seal_count(seal) == 1, "load 5, 3 runes, 1 seal")
    let chance = stability_of(seal, 1, Mode::Formal, nowhere())
    assert(chance >= 90 and chance <= 97, "a good hand makes the spark steady: {chance}")
    assert(stability_of(seal, 1, Mode::Cursive, nowhere()) < chance, "cursive is less steady")
    assert(runes::read(seal) == "a point that gives Ember; flies straight; in a flash; born in the hand; acts on EVERYONE (you too).", "the reader: {runes::read(seal)}")
    assert(runes::pad_parts().contains("hour|ember|"), "the parts name the Hour: {runes::pad_parts()}")
    runes::pad_clear()
    assert(runes::pad_strokes() == 0, "the pad is clean")
}

@test coro fn a_failed_cast_is_read_as_a_likeness() {
    let seal = "quality=80;hour=ember;form=point;wick=short"
    let wrong = runes::misread(seal, 11)
    assert(wrong != seal, "a misread seal is not the seal")
    assert(runes::valid(wrong), "and it is still a seal: {wrong}")
    assert(runes::quality(wrong) == 0.8, "it keeps how well it was drawn")
    assert(runes::misread(seal, 11) == wrong, "the same seed, the same mistake")
    assert(runes::misread_what(seal, 11).contains("read as"), "it says what went wrong: {runes::misread_what(seal, 11)}")
    assert(runes::succeeds(90, 0.5) and not runes::succeeds(90, 0.95), "a roll under the stability succeeds")
}

@test coro fn saturation_gives_states_that_name_what_they_do() {
    let spark = "hour=ember"
    assert(runes::saturation(spark, 1) == 10.0, "a spark gathers 10")
    assert(level_of(runes::saturation(spark, 1)) == Level::Light, "10 is the light state")
    assert(level_of(30.0) == Level::Strong and level_of(9.0) == Level::None, "30 is strong, 9 is nothing")
    assert(state(Hour::Ember, Level::Light) == "Burning: damage for 3 s", "{state(Hour::Ember, Level::Light)}")
    assert(state(Hour::Ember, Level::None) == "", "no state, no text")
    assert(runes::damage(spark, 1) == 10.0, "Ember is worth 1 a point")
    assert(runes::damage("hour=vigour;form=mantle;wick=short;anchor=self", 1) == -15.0, "Vigour heals")
    assert(opposite(Hour::Ember) == Hour::Frost and opposite(Hour::Vigour) == Hour::Poison, "the turned rune")
    assert(runes::saturation_after(20.0, 0.0, 3.0) == 18.0, "it falls 2 s after the last touch")
    assert(runes::hours().split(",").len() == 12, "twelve Hours")
    assert(runes::cooled(50.0, 2.0) == 30.0 and runes::burn_percent(193.0) == 93.0, "Heat cools and burns")
}

@test coro fn casca_is_the_home_of_vigour() {
    let mend = "hour=vigour;form=mantle;anchor=self;wick=short"
    assert(runes::heat(mend, casca()) < runes::heat(mend, nowhere()), "the Hour of the place is cheaper")
    assert(stability_of(mend, 1, Mode::Formal, casca()) > stability_of(mend, 1, Mode::Formal, nowhere()), "and steadier")
    let venom = "hour=poison;form=mantle;anchor=self;wick=short"
    assert(stability_of(venom, 1, Mode::Formal, casca()) < stability_of(venom, 1, Mode::Formal, nowhere()), "its opposite is the hard one")
    assert(runes::heat(mend, -1) == 15, "Mão que sara costs 15")
}

@test coro fn chains_numbers_and_sparks_are_read_for_the_game() {
    let chain = "quality=90;hour=ember;form=point;wick=short;>end(hour=vigour;form=mantle;anchor=self;wick=short);>hit(hour=frost;form=sphere;wick=short)"
    assert(runes::link_count(chain) == 2, "two seals follow: {runes::link_count(chain)}")
    assert(runes::link_kind(chain, 0) == "end" and runes::link_kind(chain, 1) == "hit", "the kinds of the links")
    assert(runes::hour(runes::link_seal(chain, 1)) == "frost", "the linked seal keeps its own Hour: {runes::link_seal(chain, 1)}")
    assert(runes::link_count(runes::link_seal(chain, 0)) == 0, "a link of its own has no chain here")
    assert(runes::link_kind(chain, 5) == "" and runes::link_seal(chain, 5) == "", "past the last link, nothing")
    assert(runes::candles("hour=ember;number=two") == 2 and runes::candles("hour=ember;number=three") == 3, "two and three light that many candles")
    assert(runes::candles("hour=ember;number=split") == 1 and runes::candles("hour=ember;number=leap") == 1, "split and leap light one")
    assert(runes::candles("hour=ember") == 1 and runes::number_output("hour=ember") == 1.0, "one is one")
    assert(runes::number_output("hour=ember;number=two") > 1.0 and runes::number_output("hour=ember;number=three") > runes::number_output("hour=ember;number=two"), "more candles give more in all")
    assert(runes::valid("quality=80;hour=ember;path=orbit;spark=death;delay=2;knot=1;number=split"), "the runes of the milestone read as a seal")
}

@test coro fn bad_text_does_not_stop_the_game() {
    assert(not runes::valid("nonsense"), "not a seal")
    assert(runes::heat("nonsense", -1) == 0 and runes::read("nonsense") == "", "neutral answers for bad text")
}
"#;

fn spark_strokes() -> String {
    let v: Value = serde_json::from_str(include_str!("fixtures/seals.json")).unwrap();
    let mut pad = RunePad::default();
    for s in v[0]["strokes"].as_array().unwrap() {
        pad.strokes.push(s.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]).collect());
    }
    pad.dump()
}

fn suite() -> WorldTests {
    let script = format!("use editor::@test\n{}\n{}", include_str!("../../scripts/seals.gobo"), TESTS.replace("@SPARK@", &spark_strokes()));
    WorldTests::new(&script).register(|app| {
        app.add_plugins(PrismPackagePlugin);
    })
}

#[test]
fn a_script_draws_reads_prices_and_misreads_a_seal() {
    let results = suite().run(None).expect("the script loads");
    assert_eq!(results.len(), 6, "{results:#?}");
    for r in &results {
        assert!(r.passed, "{}: {:?} at {:?}", r.name, r.message, r.location);
    }
}
