//! The rules against the reference: the example table of the vault page ("Magia das Horas", Calor and Círculo per example) and
//! everything `lingua.js` gives for the examples and the objects (`fixtures/engine.json`, made by `exportar-moldes.js`).
use prism_runes::lang::*;
use prism_runes::misread::{Mistake, misread};
use prism_runes::text;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/engine.json")).unwrap()
}

fn seal(v: &Value) -> Seal {
    text::parse(v["seal"].as_str().unwrap()).unwrap()
}

fn int(v: &Value) -> i32 {
    v.as_i64().unwrap() as i32
}

fn near(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-9, "{what}: {a} is not {b}");
}

fn hand(circle: i32, calligraphy: f64, mode: Mode, art: f64, real: f64) -> Hand {
    Hand { circle: circle as u8, calligraphy, art, mode, real_matter: real, ..Default::default() }
}

/// Calor, Círculo and Firmeza (weak hand / scribe / master) of the nine examples of the vault page. The ninth has four seals.
#[test]
fn the_example_table_of_the_vault_page() {
    let heat_table = [8, 15, 27, 53, 87, 13, 73, 51, 193];
    let circle_table = [1, 1, 2, 4, 3, 2, 2, 3, 7];
    let stability_table = [[85, 95, 97], [81, 91, 97], [82, 92, 97], [83, 93, 97], [74, 84, 97], [70, 80, 96], [66, 76, 92], [75, 85, 97], [65, 75, 91]];
    let fixture = fixture();
    let examples = fixture["examples"].as_array().unwrap();
    for i in 0..9 {
        let e = &examples[i];
        let s = seal(e);
        let name = e["name"].as_str().unwrap();
        assert_eq!(heat(&s, &Context::default()), heat_table[i], "heat of {name}");
        assert_eq!(circle_needed(&s), circle_table[i], "circle of {name}");
        let real = if s.matter.is_some() { 1.0 } else { 0.0 };
        let steady = |h: Hand| stability(&s, &h, &Context::default()).value;
        let c = circle_table[i];
        assert_eq!(steady(hand(c, 0.2, Mode::Formal, 0.0, real)), stability_table[i][0], "weak hand, {name}");
        assert_eq!(steady(hand(c, 0.7, Mode::Formal, 0.0, real)), stability_table[i][1], "scribe, {name}");
        assert_eq!(steady(hand(c, 1.0, Mode::Illuminated, 1.0, real)), stability_table[i][2], "master, {name}");
    }
}

#[test]
fn the_ninth_example_burns_most_of_the_life() {
    let fixture = fixture();
    let s = seal(&fixture["examples"][8]);
    assert_eq!(heat(&s, &Context::default()), 193);
    assert_eq!(burn_percent(f64::from(heat(&s, &Context::default()))), 93.0);
    assert_eq!(count(&s).seals, 4);
    assert_eq!(armed_hold(&s, &Context::default()), 97);
}

#[test]
fn everything_matches_lingua_js_for_the_examples_and_the_objects() {
    let fixture = fixture();
    let all = fixture["examples"].as_array().unwrap();
    assert_eq!(all.len(), 15);
    for e in all {
        let name = e["name"].as_str().unwrap();
        let s = seal(e);
        let k = count(&s);
        assert_eq!(k.runes, int(&e["runes"]), "runes of {name}");
        assert_eq!(k.seals, int(&e["seals"]), "seals of {name}");
        assert_eq!(k.load, int(&e["load"]), "load of {name}");
        assert_eq!(circle_needed(&s), int(&e["circle"]), "circle of {name}");
        let circle = int(&e["circle"]);
        assert_eq!(Circle::of(circle).breath, int(&e["folego"]), "breath of {name}");
        assert_eq!(heat(&s, &Context::default()), int(&e["heat"]), "heat of {name}");
        assert_eq!(heat_of_seal(&s, &Context::default()), int(&e["heat_head"]), "heat of the first seal of {name}");
        let real = if s.matter.is_some() { 1.0 } else { 0.0 };
        let st = |h: Hand| stability(&s, &h, &Context::default());
        let want = &e["stability"];
        assert_eq!(st(hand(circle, 0.2, Mode::Formal, 0.0, real)).value, int(&want["novice"]), "novice {name}");
        assert_eq!(st(hand(circle, 0.7, Mode::Formal, 0.0, real)).value, int(&want["scribe"]), "scribe {name}");
        assert_eq!(st(hand(circle, 1.0, Mode::Illuminated, 1.0, real)).value, int(&want["master"]), "master {name}");
        assert_eq!(st(hand(circle, 0.7, Mode::Cursive, 0.0, real)).value, int(&want["scrawl"]), "scrawl {name}");
        assert_eq!(st(hand(circle, 0.7, Mode::Formal, 0.0, real)).legal, e["legal"].as_bool().unwrap(), "legal {name}");
        let p = power(&s, circle);
        let w = &e["power"];
        near(p.area, w["area"].as_f64().unwrap(), &format!("area of {name}"));
        near(p.power, w["p"].as_f64().unwrap(), &format!("power of {name}"));
        near(p.per_tick, w["per_tick"].as_f64().unwrap(), &format!("per tick of {name}"));
        near(p.per_target, w["per_target"].as_f64().unwrap(), &format!("per target of {name}"));
        near(p.targets, w["targets"].as_f64().unwrap(), &format!("targets of {name}"));
        near(p.total, w["total"].as_f64().unwrap(), &format!("total of {name}"));
        near(p.seconds, w["seconds"].as_f64().unwrap(), &format!("seconds of {name}"));
        assert_eq!(p.dps, w["dps"].as_f64(), "dps of {name}");
    }
}

#[test]
fn stability_follows_lingua_js_over_circles_hands_modes_and_places() {
    let fixture = fixture();
    let grid = fixture["stability_grid"].as_array().unwrap();
    assert_eq!(grid.len(), 4 * 3 * 3 * 3);
    for g in grid {
        let s = seal(g);
        let h = Hand {
            circle: int(&g["circle"]) as u8,
            calligraphy: g["calligraphy"].as_f64().unwrap(),
            art: g["art"].as_f64().unwrap(),
            mode: Mode::parse(g["mode"].as_str().unwrap()).unwrap(),
            real_matter: g["real"].as_f64().unwrap(),
            guessed: int(&g["guessed"]) as u32,
            unknown: int(&g["unknown"]) as u32,
            condition: g["condition"].as_f64(),
        };
        let ctx = Context { home_hour: g["home"].as_i64().map(|h| h as i32), ..Default::default() };
        assert_eq!(stability(&s, &h, &ctx).value, int(&g["stability"]), "{g}");
    }
}

#[test]
fn heat_follows_lingua_js_with_the_hour_of_the_place_ligatures_and_masters() {
    let fixture = fixture();
    for g in fixture["heat_context"].as_array().unwrap() {
        let ctx = Context { home_hour: g["home"].as_i64().map(|h| h as i32), ligature: g["ligature"].as_bool().unwrap(), master: g["master"].as_bool().unwrap() };
        assert_eq!(heat(&seal(g), &ctx), int(&g["heat"]), "{g}");
    }
}

#[test]
fn the_circles_of_the_vault_page() {
    let breath = [7, 10, 13, 16, 19, 22, 25];
    let runes = [6, 8, 10, 12, 14, 16, 18];
    let seals = [1, 1, 2, 2, 3, 3, 4];
    let candles = [1, 2, 2, 3, 3, 4, 4];
    let cap = [18.0, 24.0, 30.0, 36.0, 42.0, 48.0, 54.0];
    for i in 0..7 {
        let c = Circle::of(i as i32 + 1);
        assert_eq!((c.breath, c.runes, c.seals, c.candles, c.power_cap), (breath[i], runes[i], seals[i], candles[i], cap[i]), "circle {}", i + 1);
    }
}

#[test]
fn the_hour_of_the_place_makes_the_home_magic_cheaper_and_steadier() {
    let vigour = text::parse("hour=vigour;form=mantle;anchor=self;wick=short").unwrap();
    let poison = text::parse("hour=poison;form=mantle;anchor=self;wick=short").unwrap();
    let casca = Context { home_hour: Some(8), ..Default::default() };
    assert!(heat(&vigour, &casca) < heat(&vigour, &Context::default()));
    let h = hand(1, 0.7, Mode::Formal, 0.0, 0.0);
    assert!(stability(&vigour, &h, &casca).value > stability(&vigour, &h, &Context::default()).value);
    // the opposite hour is unstable: Poison is the hard one at home in Casca
    assert!(stability(&poison, &h, &casca).value < stability(&poison, &h, &Context::default()).value);
}

#[test]
fn a_heat_over_one_hundred_burns_life_and_cools_at_ten_a_second() {
    assert_eq!(burn_percent(100.0), 0.0);
    assert_eq!(burn_percent(193.0), 93.0);
    assert_eq!(cooled(50.0, 2.0), 30.0);
    assert_eq!(cooled(5.0, 2.0), 0.0);
}

#[test]
fn the_hours_are_six_pairs_and_a_turned_rune() {
    for &h in Hour::ALL {
        assert_eq!(h.opposite().opposite(), h);
        assert_eq!((h.hour_of_day() - h.opposite().hour_of_day()).abs(), 12, "{h:?}");
        assert_eq!(h.neighbour(1).neighbour(-1), h);
        assert_eq!((h.neighbour(1).hour_of_day() - h.hour_of_day()).rem_euclid(24), 2);
        assert_eq!(Hour::parse(h.id()), Some(h));
    }
    assert_eq!(Hour::Void.neighbour(1), Hour::Shadow);
    assert_eq!(Hour::Vigour.region(), "Anéis");
}

#[test]
fn saturation_makes_the_states_and_falls_after_two_seconds() {
    assert_eq!(Level::of(9.9), Level::None);
    assert_eq!(Level::of(10.0), Level::Light);
    assert_eq!(Level::of(29.9), Level::Light);
    assert_eq!(Level::of(30.0), Level::Strong);
    assert_eq!(saturation_after(20.0, 0.0, 2.0), 20.0);
    assert_eq!(saturation_after(20.0, 0.0, 3.0), 18.0);
    assert_eq!(saturation_after(20.0, 5.0, 1.0), 18.0);
    assert_eq!(saturation_after(1.0, 5.0, 10.0), 0.0);
    assert_eq!((callus(0), callus(1), callus(2), callus(9)), (1.0, 0.5, 0.25, 0.25));
    assert!(Hour::Halt.takes_control() && !Hour::Ember.takes_control());
    assert!(Hour::Vigour.state(Level::Light).starts_with("Regrowth"));
}

#[test]
fn a_spark_that_burns_hotter_than_one_hundred_is_not_free() {
    // the laws that closed the loopholes of the page ("Tentei quebrar")
    let nine = seal(&fixture()["examples"][8]);
    assert!(heat(&nine, &Context::default()) > 100);
    let drops = text::parse("hour=bond;form=sphere;wick=long;rhythm=drops;>drop(hour=ember;number=three;path=seek)").unwrap();
    // paid for each pulse: 8 firings of the linked seal
    let linked = heat(&drops.links[0].seal, &Context::default());
    assert_eq!(heat(&drops, &Context::default()), (f64::from(heat_of_seal(&drops, &Context::default())) + 8.0 * f64::from(linked) * 1.1).round() as i32);
    let held = text::parse("hour=ember;spark=step").unwrap();
    assert_eq!(armed_hold(&held, &Context::default()) * 2, heat(&held, &Context::default()));
}

#[test]
fn a_failed_cast_reads_a_likeness_that_has_a_logic() {
    let fagulha = text::parse("hour=ember;form=point;wick=short").unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..200u64 {
        let m = misread(&fagulha, seed);
        assert_eq!(m, misread(&fagulha, seed), "the same seed, the same mistake");
        assert_ne!(m.seal, fagulha, "seed {seed}");
        seen.insert(m.mistake.id());
        let s = &m.seal;
        // only one thing changed, and the form and anchor are untouched
        assert_eq!((s.form, s.anchor, s.filter), (fagulha.form, fagulha.anchor, fagulha.filter));
        match m.mistake {
            Mistake::MirrorVerb => assert_eq!((s.verb, s.hour, s.wick), (Verb::Take, Hour::Ember, Wick::Short)),
            Mistake::HourBefore => assert_eq!(s.hour, Hour::Wind),
            Mistake::HourAfter => assert_eq!(s.hour, Hour::Halt),
            Mistake::HourOpposite => assert_eq!(s.hour, Hour::Frost),
            Mistake::ShorterWick => assert_eq!(s.wick, Wick::Flash),
            Mistake::LongerWick => assert_eq!(s.wick, Wick::Medium),
        }
    }
    assert_eq!(seen.len(), 6, "every kind of mistake happens: {seen:?}");
}

#[test]
fn a_flash_cannot_burn_shorter_and_a_hour_is_always_misread_as_another() {
    let flash = text::parse("hour=poison;verb=guard").unwrap();
    for seed in 0..100 {
        let m = misread(&flash, seed);
        assert_ne!(m.mistake, Mistake::ShorterWick);
        assert_ne!(m.mistake, Mistake::MirrorVerb, "only Give and Take are mirrors");
        assert!(m.what.contains("read as"), "{}", m.what);
    }
}

#[test]
fn a_chain_is_misread_in_one_of_its_seals() {
    let nine = seal(&fixture()["examples"][8]);
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..100u64 {
        let m = misread(&nine, seed);
        seen.insert(m.at);
        let alone = |s: &Seal| Seal { links: vec![], ..s.clone() };
        let (a, b) = (nine.chain(), m.seal.chain());
        let changed: Vec<usize> = (0..a.len()).filter(|&i| alone(a[i]) != alone(b[i])).collect();
        assert_eq!(changed, vec![m.at], "seed {seed}");
    }
    assert_eq!(seen.len(), 4);
}

#[test]
fn the_reader_speaks_plain_english() {
    let fixture = fixture();
    let read = |i: usize| prism_runes::read::read(&seal(&fixture["examples"][i]));
    assert_eq!(read(0), "a point that gives Ember; flies straight; in a flash; born in the hand; acts on EVERYONE (you too).");
    assert_eq!(
        read(2),
        "[lights when someone steps on it] a disc on the ground of water that gives Mire; stays still; lasts 3 s; born on the ground; acts on everyone but you."
    );
    assert!(read(7).contains("⟶ AT THE END: a mantle clinging to the body that gives Haste"));
    assert!(read(8).contains("Three × a point of ash that gives Ember (strong); hunts its target fast"));
    assert_eq!(prism_runes::read::effect(&seal(&fixture["examples"][1]), 1), "light — Regrowth: heals little by little; heals 15.0 per target; 3 s");
}
