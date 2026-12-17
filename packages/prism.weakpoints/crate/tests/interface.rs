//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use bevy::prelude::Vec3;
use prism_weakpoints::{Lore, Side, read};
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_weakpoints::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

const BOAR: &str = r#"( version: 1, type: "Creature", values: ( anatomy: (
    species: "boar", name: "Boar", earned: 1.75,
    points: [ ( id: "head", name: "head", side: Front, opening: "low" ), ( id: "knot", name: "knot", side: Back, opening: "dry", hidden: true ) ],
    openings: [ ( id: "low", seconds: 1.0 ), ( id: "dry", seconds: 4.0 ) ],
    nature: [ ( kind: "fire", scale: 1.5, word: "weak" ), ( kind: "impact", scale: 0.75, word: "resists" ) ],
    facets: [ ( id: "body", steps: [ ( at: 2, reveals: "side", text: "front" ), ( at: 3, reveals: "bigger", text: "more", crit: 2.0 ) ] ) ],
) ) )"#;

#[test]
fn a_creature_is_read_and_checked() {
    let boar = read(BOAR).unwrap();
    assert_eq!(boar.points.len(), 2);
    assert!(read(&BOAR.replace("\"Creature\"", "\"Quest\"")).is_err());
    assert!(read(&BOAR.replace("opening: \"dry\"", "opening: \"wet\"")).is_err());
}

#[test]
fn sides_look_from_the_creature() {
    let ahead = Vec3::Z;
    assert!(Side::Front.allows(ahead, Vec3::new(0.0, 0.0, 3.0)));
    assert!(!Side::Front.allows(ahead, Vec3::new(3.0, 0.0, -1.0)));
    assert!(Side::Back.allows(ahead, Vec3::new(0.0, 0.0, -2.0)));
    assert!(Side::Flank.allows(ahead, Vec3::new(2.0, 0.0, 0.2)));
    assert!(Side::Any.allows(ahead, Vec3::X));
}

#[test]
fn experience_reveals_steps_and_a_bigger_crit() {
    let boar = read(BOAR).unwrap();
    let mut lore = Lore::default();
    assert!(lore.learn(&boar, "body").is_none());
    assert_eq!(lore.learn(&boar, "body").unwrap().text, "front");
    assert!(lore.knows(&boar, "side") && !lore.knows(&boar, "bigger"));
    assert_eq!(lore.crit_scale(&boar), 1.75);
    lore.learn(&boar, "body");
    assert_eq!(lore.crit_scale(&boar), 2.0);
    let mut again = Lore::default();
    again.restore(&lore.dump());
    assert_eq!(again.count("boar", "body"), 3);
    assert!(lore.page(&boar).contains("body 2/2"));
}

#[test]
fn blows_in_a_row_make_a_point() {
    let mut chain = (String::new(), 0, 0.0);
    assert!(!prism_weakpoints::strike_chain(&mut chain, "impact", 3, 2.0));
    assert!(!prism_weakpoints::strike_chain(&mut chain, "impact", 3, 2.0));
    assert!(prism_weakpoints::strike_chain(&mut chain, "impact", 3, 2.0));
    // starts over after it opened, and a slow third blow does not count
    assert!(!prism_weakpoints::strike_chain(&mut chain, "impact", 3, 2.0));
    chain.2 = 0.0;
    assert!(!prism_weakpoints::strike_chain(&mut chain, "impact", 3, 2.0));
    assert_eq!(chain.1, 1);
}

#[test]
fn the_notebook_shows_only_what_was_explored() {
    let mut boar = read(BOAR).unwrap();
    boar.facets.push(prism_weakpoints::Facet {
        id: "habit".into(),
        name: "Habit".into(),
        steps: vec![prism_weakpoints::Step { at: 3, reveals: "temper".into(), text: "It grumbles first.".into(), crit: 0.0 }],
    });
    let mut lore = Lore::default();
    let page = lore.page(&boar);
    assert!(page.contains("Habit ???  0/3"), "{page}");
    assert!(!page.contains("It grumbles first."), "{page}");
    for _ in 0..3 {
        lore.learn(&boar, "habit");
    }
    let page = lore.page(&boar);
    assert!(page.contains("Habit 1/1") && page.contains("It grumbles first."), "{page}");
    assert!(lore.knows(&boar, "temper"));
}
