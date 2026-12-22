//! Impacts by matter without the game's data: a few made-up matters and classes show how the eight properties become the numbers of the banks.
use prism_materials::{Matter, Props, Table};
use prism_sound::data::*;
use prism_sound::{SoundClass, SoundData};
use prism_sound::impact::{read_class, ring_score};
use prism_sound::{Blow, SoundBanks};

fn matter(id: &str, category: &str, hardness: f32, elasticity: f32, purity: f32) -> Matter {
    Matter { id: id.into(), name: id.into(), category: category.into(), props: Props { density: 5.0, hardness, toughness: 5.0, elasticity, window: 5.0, corrosion: 0.0, affinity: 5.0, purity }, ..Default::default() }
}

fn bank(id: &str) -> SoundBank {
    read_bank(&format!("(version: 1, type: \"SoundBank\", values: (id: \"{id}\", variations: [(file: \"audio/a.wav\")]))")).unwrap()
}

fn class(text: &str) -> SoundClass {
    read_class(&format!("(version: 1, type: \"SoundClass\", values: ({text}))")).unwrap()
}

fn world() -> (SoundBanks, Table) {
    let mut banks = SoundBanks::seeded(3);
    for id in ["s.metal", "b.metal", "r.metal", "b.wood", "m.crit"] {
        banks.add(bank(id));
    }
    banks.add_data(SoundData::Class(class(r#"id: "metal", matters: ["steel", "lead"], strike: "s.metal", body: "b.metal", ring: "r.metal", ring_from: 0.2, marks: [("crit", "m.crit")], typical: "steel""#)));
    banks.add_data(SoundData::Class(class(r#"id: "wood", matters: ["oak"], body: "b.wood", marks: [("crit", "m.crit")], typical: "oak""#)));
    let table = Table::from_matters([matter("steel", "metal", 8.0, 8.0, 9.0), matter("lead", "metal", 1.0, 1.0, 5.0), matter("oak", "wood", 3.0, 2.0, 5.0)]);
    (banks, table)
}

#[test]
fn a_class_needs_a_voice_and_a_matter_in_two_classes_is_a_problem() {
    assert!(read_class(r#"(version: 1, type: "SoundClass", values: (id: "mute"))"#).unwrap_err().contains("neither"));
    let (mut banks, _) = world();
    assert!(banks.class_problems().is_empty());
    banks.add_data(SoundData::Class(class(r#"id: "heavy", matters: ["steel"], body: "b.missing""#)));
    let problems = banks.class_problems().join("\n");
    assert!(problems.contains("b.missing") && problems.contains("`steel` is in the classes"), "{problems}");
}

#[test]
fn the_properties_become_the_numbers_of_the_banks() {
    let (banks, table) = world();
    let plan = banks.plan_blow(&table, &Blow::new("steel", "oak", 0.6));
    let roles: Vec<_> = plan.iter().map(|l| l.role).collect();
    assert_eq!(roles[..2], ["strike", "body"]);
    let get = |role: &str, name: &str| plan.iter().find(|l| l.role == role).and_then(|l| l.params.iter().find(|(n, _)| n == name)).map(|(_, v)| *v);
    assert_eq!(get("strike", "force"), Some(0.6));
    assert!(get("strike", "hard").unwrap() > get("body", "hard").unwrap(), "the hard side gives the higher number");
    assert_eq!(get("strike", "against"), Some(0.3), "the strike goes against the hardness of oak");
    assert_eq!(get("body", "edge"), Some(0.0));
    // the caller's number wins
    let cut = banks.plan_blow(&table, &Blow::new("steel", "oak", 0.6).with("edge", 1.0).with("hard", 0.1));
    let cut_get = |name: &str| cut[0].params.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
    assert_eq!((cut_get("edge"), cut_get("hard")), (Some(1.0), Some(0.1)));
}

#[test]
fn what_rings_is_hard_elastic_pure_and_cold_and_not_damped() {
    let (banks, table) = world();
    let ring = |tool: &str, target: &str, soft: f32| banks.plan_blow(&table, &Blow::new(tool, target, 0.7).with("soft", soft)).iter().any(|l| l.role == "ring");
    assert!(ring("steel", "steel", 0.0));
    assert!(!ring("steel", "steel", 0.95), "hot");
    assert!(!ring("lead", "lead", 0.0), "soft and dead");
    let (p, q) = (table.props("steel"), table.props("lead"));
    assert!(ring_score(&p, 0.0) > ring_score(&q, 0.0));
    assert!(ring_score(&p, 1.0) == 0.0);
    // a touch does not ring
    assert!(!banks.plan_blow(&table, &Blow::new("steel", "steel", 0.05)).iter().any(|l| l.role == "ring"));
}

#[test]
fn marks_add_their_bank_and_a_blow_nobody_knows_plays_nothing() {
    let (banks, table) = world();
    let crit = banks.plan_blow(&table, &Blow::new("steel", "oak", 0.6).mark("crit"));
    assert!(crit.iter().any(|l| l.bank == "m.crit"));
    assert!(!banks.plan_blow(&table, &Blow::new("steel", "oak", 0.6)).iter().any(|l| l.bank == "m.crit"));
    assert!(banks.plan_blow(&table, &Blow::new("ghost", "dream", 0.6)).is_empty());
    // a class named as itself stands for its typical matter
    assert!(!banks.plan_blow(&table, &Blow::new("metal", "wood", 0.6)).is_empty());
}
