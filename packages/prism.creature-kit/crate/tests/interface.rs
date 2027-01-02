//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_creature_kit::{Kind, Shape, lookup, read};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_creature_kit::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

const BOAR: &str = r#"( version: 1, type: "Creature", values: ( kit: (
    stats: ( health: 140.0, damage: 14.0, level: 4, rank: "Copper" ),
    senses: ( territory: 32.0 ),
    moves: [
        ( id: "charge", kind: Charge, warn: ( shape: Lane, length: 13.0, width: 1.9, seconds: 1.0 ),
          windup: [ ( face: true, turning: 4.0, wait: 0.4 ), ( warn: true, pose: ( head_down: Some(0.6) ), wait: 0.15 ) ],
          run: ( speed: 9.0, length: 12.0 ), strike: ( damage: 1.4, knocks_down: true ) ),
        ( id: "stomp", kind: Slam, warn: ( shape: Circle, radius: 3.0, seconds: 1.0 ),
          windup: [ ( warn: true, wait: 0.9 ), ( strike: true, wait: 1.3 ) ] ),
    ],
) ) )"#;

#[test]
fn a_creature_is_read_and_checked() {
    let kit = read(BOAR).unwrap();
    assert_eq!(kit.stats.health, 140.0);
    assert_eq!(kit.stats.rank, "Copper");
    assert_eq!(kit.moves[0].kind, Kind::Charge);
    assert_eq!(kit.moves[0].warn.shape, Shape::Lane);
    assert!(read(&BOAR.replace("\"Creature\"", "\"Quest\"")).is_err());
    assert!(read(&BOAR.replace("speed: 9.0, length: 12.0", "speed: 0.0")).is_err(), "a charge that does not run");
    assert!(read(&BOAR.replace("strike: true", "strike: false")).is_err(), "a slam that never strikes");
    assert!(read(&BOAR.replace("id: \"stomp\"", "id: \"charge\"")).is_err(), "two moves with one id");
    assert!(read(&BOAR.replace("shape: Circle", "shape: None")).is_err(), "a warning with no shape");
}

#[test]
fn scripts_read_by_path() {
    let kit = read(BOAR).unwrap();
    let get = |path: &str| lookup(&kit.json, path).filter(|v| !v.is_null());
    assert_eq!(get("stats.health").and_then(|v| v.as_f64()), Some(140.0));
    assert_eq!(get("moves.charge.run.speed").and_then(|v| v.as_f64()), Some(9.0));
    assert_eq!(get("moves.stomp.windup.1.strike").and_then(|v| v.as_bool()), Some(true));
    assert!((get("moves.charge.windup.1.pose.head_down").and_then(|v| v.as_f64()).unwrap() - 0.6).abs() < 1e-6);
    assert!(get("moves.charge.windup.0.pose.head_down").is_none(), "a channel that is not set");
    assert_eq!(get("moves.charge.kind").and_then(|v| v.as_str()), Some("Charge"));
    assert_eq!(get("moves.charge.windup").and_then(|v| v.as_array()).map(|a| a.len()), Some(2));
    assert!(get("moves.bite").is_none());
}

#[test]
fn appetite_is_data() {
    let kit = read(&BOAR.replace("values: ( kit: (", "values: ( kit: ( appetite: ( greed: 0.5, per_level: 4.0, eats_drops: true, states: ( fed: ( pace: 0.7 ) ) ),")).unwrap();
    assert_eq!(kit.appetite.greed, 0.5);
    assert_eq!(kit.appetite.max_level, 20, "the default");
    assert!(kit.appetite.eats_drops);
    let get = |path: &str| lookup(&kit.json, path).filter(|v| !v.is_null());
    assert_eq!(get("appetite.per_level").and_then(|v| v.as_f64()), Some(4.0));
    assert_eq!(read(BOAR).unwrap().appetite.greed, 0.0, "a creature without the section never grows");
}

const STATES: &str = "appetite: ( greed: 1.0, states: ( hungry: ( pace: 1.4, style: \"ravenous\", subs: [ ( id: \"starving\", when: Starving, pace: 1.2 ) ] ), fed: ( behaviour: Flee, subs: [ ( id: \"digesting\", when: Crossing, behaviour: Withdraw ) ] ) ) ),";

#[test]
fn states_are_data_with_substates() {
    let kit = read(&BOAR.replace("values: ( kit: (", &format!("values: ( kit: ( {STATES}"))).unwrap();
    let get = |path: &str| lookup(&kit.json, path).filter(|v| !v.is_null());
    assert!((get("appetite.states.hungry.pace").and_then(|v| v.as_f64()).unwrap() - 1.4).abs() < 1e-5);
    assert_eq!(get("appetite.states.hungry.temper").and_then(|v| v.as_f64()), Some(1.0), "what the data does not say changes nothing");
    assert_eq!(get("appetite.states.hungry.subs.starving.when").and_then(|v| v.as_str()), Some("Starving"));
    assert_eq!(get("appetite.states.fed.subs.digesting.behaviour").and_then(|v| v.as_str()), Some("Withdraw"));
    assert_eq!(get("appetite.states.fed.behaviour").and_then(|v| v.as_str()), Some("Flee"));
    assert_eq!(get("appetite.states.normal.pace").and_then(|v| v.as_f64()), Some(1.0));
}

#[test]
fn a_creature_that_grows_needs_a_hungry_or_a_fed_of_its_own() {
    let with = |appetite: &str| read(&BOAR.replace("values: ( kit: (", &format!("values: ( kit: ( {appetite}")));
    assert!(with("appetite: ( greed: 1.0 ),").is_err());
    assert!(with("appetite: ( greed: 1.0, states: ( normal: ( pace: 2.0 ) ) ),").is_err(), "Normal alone is not a state of hunger");
    assert!(with("appetite: ( greed: 0.0 ),").is_ok(), "a creature that never grows has no states to give");
    assert!(with("appetite: ( greed: 1.0, states: ( hungry: ( pace: 1.4 ) ) ),").is_ok());
    assert!(with("appetite: ( greed: 1.0, states: ( hungry: ( subs: [ ( pace: 2.0 ) ] ) ) ),").is_err(), "a substate has a name");
    assert!(with("appetite: ( greed: 1.0, states: ( hungry: ( pace: 1.4, subs: [ ( id: \"a\" ), ( id: \"a\" ) ] ) ) ),").is_err(), "two substates with one name");
    assert!(with("appetite: ( greed: 1.0, states: ( fed: ( pace: 0.7, subs: [ ( id: \"a\", subs: [ ( id: \"b\" ) ] ) ] ) ) ),").is_err(), "no substates of substates");
}

#[test]
fn stomach_and_digestion_grow_with_level_and_grade_as_data() {
    let kit = read(&BOAR.replace("values: ( kit: (", "values: ( kit: ( appetite: ( greed: 1.0, stomach: 8.0, stomach_per_level: 0.2, stomach_grade: 2.0, states: ( fed: ( pace: 0.7 ) ) ),")).unwrap();
    assert_eq!(kit.appetite.stomach_per_level, 0.2);
    assert_eq!(kit.appetite.stomach_grade, 2.0);
    assert!(kit.appetite.digest_grade > 1.0, "digestion grows with the grade by default");
}

#[test]
fn cleverness_asks_for_what_its_level_promises() {
    let with = |appetite: &str| read(&BOAR.replace("values: ( kit: (", &format!("values: ( kit: ( {appetite}")));
    let hungry = "hungry: ( style: \"a\", subs: [ ( id: \"x\" ) ] )";
    let fed = "fed: ( style: \"b\", subs: [ ( id: \"y\" ) ] )";
    assert!(with(&format!("appetite: ( greed: 1.0, cleverness: \"simple\", states: ( {hungry} ) ),")).is_ok());
    assert!(with(&format!("appetite: ( greed: 1.0, cleverness: \"simple\", states: ( {hungry}, {fed} ) ),")).is_err(), "simple has one state of its own, not two");
    assert!(with(&format!("appetite: ( greed: 1.0, cleverness: \"medium\", states: ( {hungry} ) ),")).is_err(), "medium has both");
    assert!(with(&format!("appetite: ( greed: 1.0, cleverness: \"medium\", states: ( {hungry}, {fed} ) ),")).is_ok());
    assert!(with(&format!("appetite: ( greed: 1.0, cleverness: \"complex\", states: ( {hungry}, {fed} ) ),")).is_err(), "complex has a clever step");
    let kit = with(&format!("appetite: ( greed: 1.0, cleverness: \"complex\", clever_from: \"Iron\", life_factor: 1.5, clever_life_factor: 1.3, states: ( {hungry}, {fed} ) ),")).unwrap();
    assert_eq!((kit.appetite.clever_from.as_str(), kit.appetite.life_factor, kit.appetite.clever_life_factor), ("Iron", 1.5, 1.3));
    assert!(with("appetite: ( greed: 1.0, cleverness: \"clever\", states: ( hungry: ( pace: 1.4 ) ) ),").is_err());
}

#[test]
fn a_look_is_checked() {
    let with = |look: &str| read(&BOAR.replace("values: ( kit: (", &format!("values: ( kit: ( look: [ {look} ],")));
    let mark = |extra: &str| format!("( from: \"Gold\", scale: 1.8, marks: [ ( id: \"a\", bone: \"Head\", shape: \"cone\", at: (0.0, 0.0, 0.0), tilt: (0.0, 0.0, 0.0), size: (0.1, 0.1, 0.1), colour: (1.0, 1.0, 1.0) {extra} ) ] )");
    assert!(with(&mark("")).is_ok());
    assert!(with(&mark(", part: \"tusk\", point: \"head\"")).is_ok());
    assert!(with(&mark(", part: \"tusk\"")).is_err(), "a part and its point go together");
    assert!(with(&mark("").replace("cone", "pyramid")).is_err(), "unknown shape");
    assert!(with(&mark("").replace("Gold", "Shiny")).is_err(), "unknown grade");
    assert!(with(&format!("{}, {}", mark(""), mark(""))).is_err(), "one entry per grade");
}

#[test]
fn a_creature_remembers_who_hurt_it() {
    use bevy::prelude::Entity;
    let (first, second) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
    let mut grudges = prism_creature_kit::Grudges::default();
    assert_eq!(grudges.share(first), 0.0);
    grudges.blame(first, 30.0, 0.0);
    grudges.blame(second, 10.0, 12.0);
    grudges.blame(second, f64::NAN, 12.0);
    assert_eq!((grudges.share(first), grudges.share(second)), (0.75, 0.25), "the parts add up to the whole life");
    assert!((grudges.heat(first, 12.0) - 7.5).abs() < 1e-9, "two halvings in 12 seconds");
    assert!(grudges.heat(second, 12.0) > grudges.heat(first, 12.0), "the last one to hurt it is hotter");
}
