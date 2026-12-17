//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_harvest::{Body, read};
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_harvest::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

const BOAR: &str = r#"( version: 1, type: "Creature", values: ( carcass: (
    stay: 120.0,
    states: [ ( id: "burnt", word: "Burnt", worth: 0.3 ), ( id: "torn", word: "Torn", worth: 0.5 ), ( id: "damaged", word: "Damaged", worth: 0.5 ), ( id: "lost", word: "Lost", worth: 0.0 ) ],
    parts: [
        ( id: "hide", item: "Boar hide", rules: [ ( tag: "killed:head", at_least: 1, state: "whole" ), ( tag: "fire", at_least: 1, state: "burnt" ), ( tag: "cut", at_least: 4, state: "torn" ) ] ),
        ( id: "tusk", item: "Boar tusk", rules: [ ( tag: "killed:head", at_least: 1, state: "lost" ) ] ),
    ],
) ) )"#;

fn dead(carcass: &prism_harvest::Carcass, hurt: &[(&str, u32)], last: &str) -> Body {
    let mut body = Body { carcass: Default::default(), tags: BTreeMap::new(), last_point: last.into(), states: vec![], taken: vec![] };
    for (tag, n) in hurt {
        body.tags.insert(tag.to_string(), *n);
    }
    body.settle(carcass);
    body
}

#[test]
fn a_carcass_is_read_and_checked() {
    assert_eq!(read(BOAR).unwrap().parts.len(), 2);
    assert!(read(&BOAR.replace("\"Creature\"", "\"Quest\"")).is_err());
    assert!(read(&BOAR.replace("state: \"torn\"", "state: \"mouldy\"")).is_err());
}

#[test]
fn how_it_died_decides_the_parts() {
    let c = read(BOAR).unwrap();
    assert_eq!(dead(&c, &[("fire", 1)], "").states, ["burnt", "whole"]);
    assert_eq!(dead(&c, &[("cut", 5)], "").states, ["torn", "whole"]);
    let head = dead(&c, &[("fire", 1), ("cut", 5)], "head");
    assert_eq!(head.states, ["whole", "lost"], "a death by the head leaves the hide whole and loses the tusk");
    assert!(head.taken[1] && !head.taken[0]);
}

#[test]
fn a_bad_cut_damages_the_part_and_a_part_is_taken_once() {
    let c = read(BOAR).unwrap();
    let mut body = dead(&c, &[], "");
    assert_eq!(body.cut(&c, 0, false), "Damaged Boar hide");
    assert_eq!(body.cut(&c, 0, true), "");
    assert_eq!(body.cut(&c, 1, true), "Boar tusk");
    let mut burnt = dead(&c, &[("fire", 1)], "");
    assert_eq!(burnt.cut(&c, 0, false), "Burnt Boar hide", "a part already worse than damaged does not get better");
}
