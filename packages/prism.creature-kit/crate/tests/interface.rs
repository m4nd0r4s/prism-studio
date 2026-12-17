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
    let kit = read(&BOAR.replace("values: ( kit: (", "values: ( kit: ( appetite: ( greed: 0.5, per_level: 4.0, eats_drops: true ),")).unwrap();
    assert_eq!(kit.appetite.greed, 0.5);
    assert_eq!(kit.appetite.max_level, 20, "the default");
    assert!(kit.appetite.eats_drops);
    let get = |path: &str| lookup(&kit.json, path).filter(|v| !v.is_null());
    assert_eq!(get("appetite.per_level").and_then(|v| v.as_f64()), Some(4.0));
    assert_eq!(read(BOAR).unwrap().appetite.greed, 0.0, "a creature without the section never grows");
}
