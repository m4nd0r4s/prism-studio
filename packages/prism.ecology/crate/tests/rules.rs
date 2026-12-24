//! The rules of the wilds on their own: who eats whom, when, and what is never allowed (an empty wood).
use bevy::math::Vec2;
use prism_ecology::diet;
use prism_ecology::plant::Pool;
use prism_ecology::world::{Beast, Out, Patch, Spot, State, Walk};

const FILES: [(&str, &str); 6] = [
    (
        "moss_boar",
        r#"( version: 1, type: "Creature", values: ( diet: ( prey: ["honey_slug"], fears: ["fire"], range: 60.0, chase: 1.6, bite: 0.9, floor: 1 ) ) )"#,
    ),
    (
        "honey_slug",
        r#"( version: 1, type: "Creature", values: ( diet: ( grazes: ["fungoon"], fears: ["moss_boar"], floor: 2 ) ) )"#,
    ),
    (
        "fungoon",
        r#"( version: 1, type: "Creature", values: ( plant: ( life: 4.0, max: 6.0, regrow: 0.01, rain: 2.0, bite: 0.5 ) ) )"#,
    ),
    (
        "sap_leech",
        r#"( version: 1, type: "Creature", values: ( diet: ( drinks: ( below: 0.6, sip: 0.3, every: 30.0 ) ) ) )"#,
    ),
    (
        "ringed_armadillo",
        r#"( version: 1, type: "Creature", values: ( diet: ( patches: [ ( kind: "garden", when: "night", reach: 500.0, bite: 0.4, every: 100.0 ) ] ) ) )"#,
    ),
    (
        "glowcap_carcass",
        r#"( version: 1, type: "Creature", values: ( diet: ( carrion: true, range: 80.0 ) ) )"#,
    ),
];

fn world() -> State {
    let mut s = State::new();
    for (id, text) in FILES {
        s.add(id, diet::read(text).unwrap_or_else(|e| panic!("{id}: {e}")));
    }
    s
}

fn beast(idx: usize, species: &str, x: f32, z: f32) -> Beast {
    Beast { idx, key: 100 + idx as u64, species: species.into(), pos: Vec2::new(x, z), fed: 0.0, health: 1.0, free: true }
}

const FAR: [Vec2; 1] = [Vec2::new(0.0, 0.0)];

#[test]
fn a_file_without_a_diet_is_refused() {
    assert!(diet::read(r#"( version: 1, type: "Creature", values: ( ) )"#).is_err());
    assert!(diet::read(r#"( version: 1, type: "Prefab", values: ( diet: () ) )"#).is_err());
    assert!(diet::read(r#"( version: 1, type: "Creature", values: ( diet: ( meal: 1.5 ) ) )"#).is_err());
    assert!(diet::read(r#"( version: 1, type: "Creature", values: ( plant: ( life: 0.0, regrow: 0.1, bite: 0.2 ) ) )"#).is_err());
}

#[test]
fn nothing_happens_the_moment_they_appear() {
    let mut s = world();
    let beasts = [beast(0, "moss_boar", 100.0, 0.0), beast(1, "honey_slug", 110.0, 0.0), beast(2, "honey_slug", 115.0, 5.0)];
    let out = s.resolve(1.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.iter().all(|o| !matches!(o, Out::Eat { .. })), "{out:?}");
}

#[test]
fn a_hungry_boar_far_from_the_hero_eats_the_nearest_slug_once_each_ninety_seconds() {
    let mut s = world();
    let beasts = [beast(0, "moss_boar", 100.0, 0.0), beast(1, "honey_slug", 130.0, 0.0), beast(2, "honey_slug", 110.0, 5.0), beast(3, "honey_slug", 120.0, 5.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    let out = s.resolve(30.0, &beasts, &FAR, &[], &[], 25.0);
    let eats: Vec<_> = out.iter().filter(|o| matches!(o, Out::Eat { .. })).collect();
    assert_eq!(eats, vec![&Out::Eat { who: 0, prey: 2, meal: 0.5 }], "the nearest slug, half its life: {out:?}");
    // no second kill inside the ninety seconds (the dead slug is not offered again)
    let rest = [beasts[0].clone(), beasts[1].clone(), beasts[3].clone()];
    let out = s.resolve(60.0, &rest, &FAR, &[], &[], 25.0);
    assert!(!out.iter().any(|o| matches!(o, Out::Eat { .. })), "{out:?}");
    let out = s.resolve(125.0, &rest, &FAR, &[], &[], 25.0);
    assert!(out.iter().any(|o| matches!(o, Out::Eat { .. })), "{out:?}");
}

#[test]
fn a_full_boar_does_not_hunt() {
    let mut s = world();
    let mut boar = beast(0, "moss_boar", 100.0, 0.0);
    boar.fed = 0.8;
    let beasts = [boar, beast(1, "honey_slug", 110.0, 0.0), beast(2, "honey_slug", 112.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(s.resolve(200.0, &beasts, &FAR, &[], &[], 25.0).iter().all(|o| !matches!(o, Out::Eat { .. })));
}

#[test]
fn the_wood_is_never_left_without_slugs() {
    let mut s = world();
    let mut beasts = vec![beast(0, "moss_boar", 100.0, 0.0), beast(1, "honey_slug", 110.0, 0.0), beast(2, "honey_slug", 112.0, 3.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    let out = s.resolve(30.0, &beasts, &FAR, &[], &[], 25.0);
    // the kill and the birth that makes it good come in the same pass
    assert!(out.iter().any(|o| matches!(o, Out::Eat { .. })));
    assert!(out.contains(&Out::Born { species: "honey_slug".into() }), "{out:?}");
    // the dead one is gone, the born one is there: two again
    beasts.remove(1);
    beasts.push(beast(3, "honey_slug", 180.0, 0.0));
    let out = s.resolve(31.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(!out.iter().any(|o| matches!(o, Out::Born { .. })), "{out:?}");
    assert!(s.stats.least["honey_slug"] >= 2, "{:?}", s.stats);
}

#[test]
fn the_hero_clearing_a_species_out_gets_it_back_after_a_while() {
    let mut s = world();
    let out = s.resolve(50.0, &[beast(0, "honey_slug", 100.0, 0.0)], &FAR, &[], &[], 25.0);
    assert_eq!(out.iter().filter(|o| matches!(o, Out::Born { species } if species == "honey_slug")).count(), 1);
    // not again at once
    let out = s.resolve(52.0, &[beast(0, "honey_slug", 100.0, 0.0)], &FAR, &[], &[], 25.0);
    assert!(!out.iter().any(|o| matches!(o, Out::Born { species } if species == "honey_slug")), "{out:?}");
    let out = s.resolve(70.0, &[beast(0, "honey_slug", 100.0, 0.0)], &FAR, &[], &[], 25.0);
    assert!(out.iter().any(|o| matches!(o, Out::Born { species } if species == "honey_slug")));
}

#[test]
fn near_the_hero_it_is_a_real_hunt_not_a_meal() {
    let mut s = world();
    let beasts = [beast(0, "moss_boar", 10.0, 0.0), beast(1, "honey_slug", 16.0, 0.0), beast(2, "honey_slug", 30.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    let out = s.resolve(30.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.contains(&Out::Hunt { who: 0, prey: 1 }), "{out:?}");
    assert!(!out.iter().any(|o| matches!(o, Out::Eat { .. })));
    // it does not order the same hunt again while that one runs
    assert!(!s.resolve(32.0, &beasts, &FAR, &[], &[], 25.0).iter().any(|o| matches!(o, Out::Hunt { .. })));
    // the hunt ended in a kill: the clock for the next one starts
    s.killed(100, 40.0);
    assert!(!s.resolve(80.0, &beasts, &FAR, &[], &[], 25.0).iter().any(|o| matches!(o, Out::Hunt { .. })));
}

#[test]
fn a_species_that_cannot_bite_for_real_does_nothing_in_front_of_the_hero() {
    let mut s = world();
    let beasts = [beast(0, "sap_leech", 10.0, 0.0), beast(1, "moss_boar", 100.0, 0.0), beast(2, "honey_slug", 105.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    // the leech has no prey; and a boar with no `chase` would not hunt near a hero
    let mut t = world();
    let mut data = diet::read(FILES[0].1).unwrap();
    data.diet.as_mut().unwrap().chase = 0.0;
    t.add("moss_boar", data);
    let b = [beast(0, "moss_boar", 10.0, 0.0), beast(1, "honey_slug", 14.0, 0.0), beast(2, "honey_slug", 16.0, 0.0)];
    t.resolve(0.0, &b, &FAR, &[], &[], 25.0);
    assert!(t.resolve(40.0, &b, &FAR, &[], &[], 25.0).iter().all(|o| !matches!(o, Out::Hunt { .. } | Out::Eat { .. })));
}

#[test]
fn a_slug_grazes_the_fungoon_and_it_grows_back() {
    let mut s = world();
    let mut slug = beast(0, "honey_slug", 100.0, 0.0);
    slug.fed = 0.1;
    let beasts = [slug, beast(1, "fungoon", 110.0, 0.0), beast(2, "honey_slug", 300.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    assert_eq!(s.plants[&101].life, 4.0);
    let out = s.resolve(30.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.contains(&Out::Graze { who: 0, plant: 1, days: 0.5 }), "{out:?}");
    assert_eq!(s.plants[&101].life, 3.5);
    // a fungoon that holds almost nothing is left alone
    s.plants.get_mut(&101).unwrap().life = 0.1;
    let out = s.resolve(60.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(!out.iter().any(|o| matches!(o, Out::Graze { .. })), "{out:?}");
    // it grows back with time, faster in the rain
    s.grow(100.0, false, &|_| Some("fungoon".to_string()));
    assert!((s.plants[&101].life - 1.1).abs() < 1e-3);
    s.grow(100.0, true, &|_| Some("fungoon".to_string()));
    assert!((s.plants[&101].life - 3.1).abs() < 1e-3);
    s.grow(1000.0, true, &|_| Some("fungoon".to_string()));
    assert_eq!(s.plants[&101].life, 4.0, "never above what it can hold");
}

#[test]
fn the_slug_bolts_from_the_boar_only_where_somebody_can_see() {
    let mut s = world();
    let beasts = [beast(0, "honey_slug", 12.0, 0.0), beast(1, "moss_boar", 18.0, 0.0)];
    let out = s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.contains(&Out::Bolt { who: 0, from: Vec2::new(18.0, 0.0) }), "{out:?}");
    // the same pair, two hundred metres off: nobody sees, nothing is told
    let mut t = world();
    let far = [beast(0, "honey_slug", 212.0, 0.0), beast(1, "moss_boar", 218.0, 0.0)];
    assert!(!t.resolve(0.0, &far, &FAR, &[], &[], 25.0).iter().any(|o| matches!(o, Out::Bolt { .. })));
}

#[test]
fn the_boar_runs_from_fire_and_hunts_nothing_beside_it() {
    let mut s = world();
    let fire = [Spot { kind: "fire".into(), pos: Vec2::new(8.0, 0.0) }];
    let beasts = [beast(0, "moss_boar", 12.0, 0.0), beast(1, "honey_slug", 20.0, 0.0), beast(2, "honey_slug", 22.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &fire, &[], 25.0);
    let out = s.resolve(40.0, &beasts, &FAR, &fire, &[], 25.0);
    assert!(out.iter().any(|o| matches!(o, Out::Bolt { who: 0, .. })), "{out:?}");
    assert!(!out.iter().any(|o| matches!(o, Out::Hunt { .. } | Out::Eat { .. })), "{out:?}");
}

#[test]
fn a_leech_drinks_only_from_the_hurt() {
    let mut s = world();
    let mut hurt = beast(1, "honey_slug", 105.0, 0.0);
    hurt.health = 0.4;
    let beasts = [beast(0, "sap_leech", 100.0, 0.0), hurt, beast(2, "honey_slug", 103.0, 0.0), beast(3, "honey_slug", 120.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    let out = s.resolve(30.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.contains(&Out::Sip { who: 0, prey: 1, days: 0.3 }), "{out:?}");
    assert!(s.resolve(40.0, &beasts, &FAR, &[], &[], 25.0).iter().all(|o| !matches!(o, Out::Sip { .. })), "one sip each thirty seconds");
    let well = [beast(0, "sap_leech", 100.0, 0.0), beast(2, "honey_slug", 103.0, 0.0), beast(3, "honey_slug", 105.0, 0.0)];
    let mut t = world();
    t.resolve(0.0, &well, &FAR, &[], &[], 25.0);
    assert!(t.resolve(60.0, &well, &FAR, &[], &[], 25.0).iter().all(|o| !matches!(o, Out::Sip { .. })));
}

#[test]
fn the_armadillo_eats_the_garden_at_night_when_nobody_is_there() {
    let mut s = world();
    let beasts = [beast(0, "ringed_armadillo", 100.0, 0.0)];
    let beds = [Patch { id: "bed1".into(), kind: "garden".into(), pos: Vec2::new(300.0, 0.0), life: 1.0 }, Patch { id: "bed2".into(), kind: "garden".into(), pos: Vec2::new(900.0, 0.0), life: 1.0 }];
    s.resolve(0.0, &beasts, &FAR, &[], &beds, 25.0);
    // by day it stays away
    assert!(s.resolve(50.0, &beasts, &FAR, &[], &beds, 25.0).iter().all(|o| !matches!(o, Out::Patch { .. })));
    s.conditions.insert("night".into());
    let out = s.resolve(60.0, &beasts, &FAR, &[], &beds, 25.0);
    assert_eq!(out.iter().filter(|o| matches!(o, Out::Patch { patch, days, .. } if patch == "bed1" && (*days - 0.4).abs() < 1e-6)).count(), 1, "the near bed, 0.4 days: {out:?}");
    // not again at once
    assert!(s.resolve(80.0, &beasts, &FAR, &[], &beds, 25.0).iter().all(|o| !matches!(o, Out::Patch { .. })));
    // a hero standing in the garden keeps it away
    let mut t = world();
    t.conditions.insert("night".into());
    t.resolve(0.0, &beasts, &[Vec2::new(300.0, 0.0)], &[], &beds, 25.0);
    assert!(t.resolve(60.0, &beasts, &[Vec2::new(300.0, 0.0)], &[], &beds, 25.0).iter().all(|o| !matches!(o, Out::Patch { .. })));
}

#[test]
fn the_glowcap_eats_what_a_kill_left() {
    let mut s = world();
    let beasts = [beast(0, "glowcap_carcass", 100.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    s.remains_add(Vec2::new(130.0, 0.0), 0.6, 10.0);
    let out = s.resolve(40.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.iter().any(|o| matches!(o, Out::Carrion { who: 0, days } if (*days - 0.6).abs() < 1e-6)), "{out:?}");
    assert!(s.remains.is_empty());
    // a remains rots
    s.remains_add(Vec2::new(130.0, 0.0), 0.6, 100.0);
    s.resolve(500.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(s.remains.is_empty());
}

#[test]
fn near_the_hero_the_meal_is_taken_when_the_walk_ends() {
    let mut s = world();
    let mut slug = beast(0, "honey_slug", 10.0, 0.0);
    slug.fed = 0.0;
    let beasts = [slug, beast(1, "fungoon", 14.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    let out = s.resolve(30.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(out.iter().any(|o| matches!(o, Out::Go { who: 0, what: Walk::Graze, target: Some(1), .. })), "{out:?}");
    assert_eq!(s.plants[&101].life, 4.0, "nothing is taken until it arrives");
    let days = s.arrived(Walk::Graze, 100, "honey_slug", Some(101), "fungoon", Vec2::ZERO, 31.0);
    assert_eq!(days, 0.5);
    assert_eq!(s.plants[&101].life, 3.5);
}

#[test]
fn a_moth_that_only_steals_is_left_alone() {
    let mut s = world();
    s.add("leaf_moth", diet::read(r#"( version: 1, type: "Creature", values: ( diet: ( steals: true, prey: ["honey_slug"] ) ) )"#).unwrap());
    let beasts = [beast(0, "leaf_moth", 100.0, 0.0), beast(1, "honey_slug", 102.0, 0.0), beast(2, "honey_slug", 104.0, 0.0)];
    s.resolve(0.0, &beasts, &FAR, &[], &[], 25.0);
    assert!(s.resolve(300.0, &beasts, &FAR, &[], &[], 25.0).iter().all(|o| !matches!(o, Out::Eat { .. })));
}

#[test]
fn a_pool_is_eaten_grows_and_is_tended() {
    let mut p = Pool::new(2.0, 4.0);
    assert_eq!((p.life, p.cap, p.share(), p.grade()), (2.0, 2.0, 1.0, 0.5));
    assert_eq!(p.bite(0.5), 0.5);
    assert_eq!(p.share(), 0.75);
    assert_eq!(p.bite(10.0), 1.5, "it gives only what it holds");
    assert_eq!(p.life, 0.0);
    assert_eq!(p.regrow(0.7), 0.7);
    assert_eq!(p.regrow(10.0), 1.3, "never above its cap");
    // care raises the cap, and then it can hold more
    assert_eq!(p.tend(1.0), 1.0);
    assert_eq!(p.cap, 3.0);
    assert_eq!(p.regrow(5.0), 1.0);
    assert_eq!(p.grade(), 0.75);
    assert_eq!(p.tend(9.0), 1.0, "up to its best and no further");
    assert!(!Pool::default().is_set());
    assert_eq!(Pool::default().share(), 1.0);
}
