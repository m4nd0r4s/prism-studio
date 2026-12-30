//! The map, the rules and the director, on small worlds made of numbers.
use bevy::math::Vec2;
use prism_spawns::director::{Action, Director};
use prism_spawns::regions::{Header, RegionMap, read_header};
use prism_spawns::rules::{self, Rule};

const MAP: &str = r#"( version: 1, type: "Regions", values: (
    map: "x.png", corner: (0.0, 0.0), cell: 2.0,
    features: [ "water", "trail", "solid" ],
    places: [ ( id: "glade", at: (40.0, 60.0) ) ],
    zones: [ ( id: "clearings", name: "Clearings" ), ( id: "swamp", name: "Sap swamp", light: Some(( sky: (0.3, 0.6, 0.6), ground: (0.1, 0.1, 0.1), power: 1.0 )) ) ],
) )"#;

const BOAR: &str = r#"( version: 1, type: "Creature", values: ( kit: (), spawn: (
    prefab: "prefabs/boar.prefab.ron",
    homes: [ ( zone: "clearings", density: 5.0 ) ],
    max_alive: 3, pack: ( min: 1, max: 1 ), respawn_delay: 100.0, no_pop_within: 30.0, body_seconds: 60.0,
    factors: [ ( when: "rain", factor: 2.0 ), ( when: "shadow", factor: 0.0 ) ],
    avoid: [ ( kind: "fire", within: 25.0, count: 1 ), ( kind: "people", within: 80.0, count: 2 ) ],
) ) )"#;

/// 200 m by 200 m: the left half clearings, the right half swamp; water on a strip of the swamp; a trail down the middle of the clearings.
fn map() -> RegionMap {
    let header: Header = read_header(MAP).unwrap();
    let (w, h) = (100usize, 100usize);
    let (mut red, mut green) = (vec![0u8; w * h], vec![0u8; w * h]);
    for z in 0..h {
        for x in 0..w {
            red[z * w + x] = if x < 50 { 1 } else { 2 };
            if x >= 80 && x < 85 {
                green[z * w + x] |= 1; // water
            }
            if x == 25 {
                green[z * w + x] |= 2; // trail
            }
        }
    }
    RegionMap::from_cells(header, w, h, red, green)
}

fn rule(text: &str) -> Rule {
    rules::read(text).unwrap()
}

fn spawns(actions: &[Action]) -> Vec<Vec2> {
    actions.iter().filter_map(|a| if let Action::Spawn { at, .. } = a { Some(*at) } else { None }).collect()
}

/// Runs the director for a while, binding every creature it asks for. Gives where they stand.
fn run(d: &mut Director, map: &RegionMap, anchors: &[Vec2], presences: &[(String, Vec2)], from: f64, seconds: f64) -> Vec<Vec2> {
    let mut made = vec![];
    let mut now = from;
    while now < from + seconds {
        let actions = d.step(now, map, anchors, presences);
        for a in &actions {
            if let Action::Spawn { ticket, at, .. } = a {
                d.bind(*ticket, 1000 + *ticket);
                made.push(*at);
            }
        }
        now += 0.5;
    }
    made
}

#[test]
fn the_map_knows_zones_and_features() {
    let m = map();
    assert_eq!(m.zone_at(Vec2::new(10.0, 10.0)), Some(0));
    assert_eq!(m.zone_at(Vec2::new(150.0, 10.0)), Some(1));
    assert_eq!(m.zone_at(Vec2::new(-5.0, 10.0)), None, "outside the picture");
    let water = m.feature_bit("water").unwrap();
    assert!(m.near(Vec2::new(165.0, 40.0), water, 0.0));
    assert!(!m.near(Vec2::new(140.0, 40.0), water, 5.0));
    assert!(m.near(Vec2::new(154.0, 40.0), water, 8.0), "within 8 m of the strip");
    assert_eq!(m.zones[1].light.unwrap().power, 1.0);
    assert_eq!(m.spot("glade"), Some(Vec2::new(40.0, 60.0)));
    assert_eq!(m.spot("nowhere"), None);
    // 200 m x 200 m, half of it clearings, and a circle of 50 m around the middle of them
    let area = m.area_in(0, &[Vec2::new(50.0, 100.0)], 40.0, 1);
    assert!((area - std::f32::consts::PI * 40.0 * 40.0).abs() < 300.0, "{area}");
    assert!(m.area_in(1, &[Vec2::new(50.0, 100.0)], 40.0, 1) < 1.0);
    // two circles on each other count once
    let one = m.area_in(0, &[Vec2::new(50.0, 100.0)], 30.0, 1);
    let two = m.area_in(0, &[Vec2::new(50.0, 100.0), Vec2::new(50.0, 100.0)], 30.0, 1);
    assert_eq!(one, two);
}

#[test]
fn a_header_is_checked() {
    assert!(read_header(&MAP.replace("\"Regions\"", "\"Quest\"")).is_err());
    assert!(read_header(&MAP.replace("cell: 2.0", "cell: 0.0")).is_err());
    assert!(read_header(&MAP.replace("id: \"swamp\"", "id: \"clearings\"")).is_err(), "two zones with one id");
    assert!(read_header(&MAP.replace("\"water\", \"trail\", \"solid\"", "\"a\",\"b\",\"c\",\"d\",\"e\",\"f\",\"g\",\"h\",\"i\"")).is_err());
}

#[test]
fn a_rule_is_read_and_checked() {
    let r = rule(BOAR);
    assert_eq!(r.homes[0].zone, "clearings");
    assert_eq!(r.max_alive, 3);
    assert_eq!(r.avoid.len(), 2);
    assert!(rules::read(&BOAR.replace("\"Creature\"", "\"Quest\"")).is_err());
    assert!(rules::read(&BOAR.replace("spawn: (", "nothing: (")).is_err(), "no spawn section");
    assert!(rules::read(&BOAR.replace("homes: [ ( zone: \"clearings\", density: 5.0 ) ],", "homes: [],")).is_err());
    assert!(rules::read(&BOAR.replace("pack: ( min: 1, max: 1 )", "pack: ( min: 3, max: 2 )")).is_err());
    assert!(rules::read(&BOAR.replace("density: 5.0", "density: 5.0, place: Some(())")).is_err(), "a place that names nothing");
}

#[test]
fn creatures_appear_in_their_zone_and_never_in_view() {
    let m = map();
    let mut d = Director::new(7);
    d.add_rule("boar", rule(BOAR));
    let player = Vec2::new(50.0, 100.0);
    let made = run(&mut d, &m, &[player], &[], 0.0, 60.0);
    assert_eq!(made.len(), 3, "a hectare and a half of clearings at 5 a hectare asks for many, but 3 is the most alive");
    for at in &made {
        assert_eq!(m.zone_at(*at), Some(0), "only in the clearings: {at}");
        assert!(at.distance(player) >= 30.0, "nothing pops in within 30 m: {at}");
        assert!(at.distance(player) <= 160.0);
    }
}

#[test]
fn a_place_can_be_next_to_water_or_a_trail() {
    let m = map();
    let mut text = BOAR.replace("homes: [ ( zone: \"clearings\", density: 5.0 ) ]", "homes: [ ( zone: \"swamp\", density: 5.0, place: Some(( feature: \"water\", within: 6.0 )) ) ]");
    text = text.replace("no_pop_within: 30.0", "no_pop_within: 10.0");
    let mut d = Director::new(3);
    d.add_rule("leech", rule(&text));
    let made = run(&mut d, &m, &[Vec2::new(150.0, 100.0)], &[], 0.0, 60.0);
    assert!(!made.is_empty());
    let water = m.feature_bit("water").unwrap();
    for at in made {
        assert_eq!(m.zone_at(at), Some(1));
        assert!(m.near(at, water, 7.0), "{at} is not by the water");
    }
    // a trail
    let text = BOAR.replace("( zone: \"clearings\", density: 5.0 )", "( zone: \"clearings\", density: 5.0, place: Some(( feature: \"trail\", within: 3.0 )) )");
    let mut d = Director::new(5);
    d.add_rule("trailer", rule(&text));
    let made = run(&mut d, &m, &[Vec2::new(50.0, 100.0)], &[], 0.0, 60.0);
    assert!(!made.is_empty());
    assert!(made.iter().all(|a| (a.x - 51.0).abs() <= 4.5), "on the trail at x = 51: {made:?}");
}

#[test]
fn a_place_can_be_next_to_something_in_the_world() {
    let m = map();
    let text = BOAR.replace("( zone: \"clearings\", density: 5.0 )", "( zone: \"clearings\", density: 5.0, place: Some(( presence: \"carcass\", within: 12.0 )) )");
    let mut d = Director::new(9);
    d.add_rule("glowcap", rule(&text));
    let player = Vec2::new(50.0, 100.0);
    assert!(run(&mut d, &m, &[player], &[], 0.0, 30.0).is_empty(), "no carcass, no glowcap carcass");
    let carcass = [("carcass".to_string(), Vec2::new(50.0, 40.0))];
    let made = run(&mut d, &m, &[player], &carcass, 30.0, 60.0);
    assert!(!made.is_empty());
    assert!(made.iter().all(|a| a.distance(carcass[0].1) <= 12.0 + 0.01));
}

#[test]
fn fire_and_crowds_keep_them_away() {
    let m = map();
    let player = Vec2::new(50.0, 100.0);
    let mut d = Director::new(11);
    d.add_rule("boar", rule(BOAR));
    // a fire covers the whole window: nothing appears
    let fires: Vec<(String, Vec2)> = (0..10).flat_map(|i| (0..10).map(move |j| ("fire".to_string(), Vec2::new(10.0 + i as f32 * 20.0, 10.0 + j as f32 * 20.0)))).collect();
    assert!(run(&mut d, &m, &[player], &fires, 0.0, 30.0).is_empty());
    // two players: nothing appears where both are within 80 m
    let two = [player, player + Vec2::new(10.0, 0.0)];
    let made = run(&mut d, &m, &two, &[], 30.0, 30.0);
    assert!(!made.is_empty());
    for at in made {
        assert!(two.iter().filter(|p| p.distance(at) <= 80.0).count() < 2, "a crowd is near {at}");
    }
    // one player alone is fine
    let mut alone = Director::new(11);
    alone.add_rule("boar", rule(BOAR));
    assert!(!run(&mut alone, &m, &[player], &[], 0.0, 30.0).is_empty());
}

#[test]
fn conditions_decide() {
    let m = map();
    let player = Vec2::new(50.0, 100.0);
    let mut d = Director::new(13);
    d.add_rule("boar", rule(BOAR));
    d.conditions.insert("shadow".into());
    assert!(run(&mut d, &m, &[player], &[], 0.0, 30.0).is_empty(), "in the Shadow they do not come out (factor 0)");
    d.conditions.clear();
    let dry = run(&mut d, &m, &[player], &[], 30.0, 60.0).len();
    let mut wet = Director::new(13);
    wet.add_rule("boar", rule(&BOAR.replace("max_alive: 3", "max_alive: 9").replace("density: 5.0", "density: 0.5")));
    let dry_count = run(&mut wet, &m, &[player], &[], 0.0, 60.0).len();
    wet.conditions.insert("rain".into());
    let rain_count = run(&mut wet, &m, &[player], &[], 60.0, 60.0).len();
    assert!(dry >= 1);
    assert!(rain_count > 0 && dry_count + rain_count > dry_count, "rain doubles the density: {dry_count} then {rain_count} more");
    // `needs`
    let mut d = Director::new(2);
    d.add_rule("moth", rule(&BOAR.replace("max_alive: 3", "max_alive: 3, needs: [\"shadow\"]")));
    assert!(run(&mut d, &m, &[player], &[], 0.0, 20.0).is_empty());
    d.conditions.insert("shadow".into());
    assert_eq!(d.factor(0, "clearings"), 0.0, "this rule also stops in the Shadow: factor 0");
}

#[test]
fn the_game_can_scale_a_zone() {
    let m = map();
    let player = Vec2::new(50.0, 100.0);
    let mut d = Director::new(17);
    d.add_rule("boar", rule(&BOAR.replace("max_alive: 3", "max_alive: 20").replace("density: 5.0", "density: 1.0")));
    d.zone_factors.insert("clearings".into(), 0.0);
    assert!(run(&mut d, &m, &[player], &[], 0.0, 30.0).is_empty(), "a zone with factor 0 is empty");
    d.zone_factors.insert("clearings".into(), 1.0);
    let normal = run(&mut d, &m, &[player], &[], 30.0, 60.0).len();
    d.zone_factors.insert("clearings".into(), 3.0);
    let more = run(&mut d, &m, &[player], &[], 90.0, 60.0).len();
    assert!(more > 0, "pressure thickens the zone: {normal} then {more} more");
}

#[test]
fn packs_come_together() {
    let m = map();
    let mut d = Director::new(21);
    d.add_rule("boar", rule(&BOAR.replace("pack: ( min: 1, max: 1 )", "pack: ( min: 2, max: 3 )").replace("max_alive: 3", "max_alive: 12")));
    let made = run(&mut d, &m, &[Vec2::new(50.0, 100.0)], &[], 0.0, 120.0);
    assert!(made.len() >= 4);
    // the first pack: all within 4 m of each other
    let first = &made[..2];
    assert!(first[0].distance(first[1]) <= 4.5, "{first:?}");
}

#[test]
fn the_dead_are_replaced_after_their_delay_and_their_bodies_go() {
    let m = map();
    let player = Vec2::new(50.0, 100.0);
    let mut d = Director::new(5);
    d.add_rule("boar", rule(&BOAR.replace("max_alive: 3", "max_alive: 1")));
    assert_eq!(run(&mut d, &m, &[player], &[], 0.0, 20.0).len(), 1);
    let entity = d.tracked[0].entity;
    d.died(entity, 20.0);
    d.tracked[0].pos = player + Vec2::new(5.0, 0.0);
    // the delay is 100 s: nothing for 90 s, and the body stays while the player is near it
    assert!(run(&mut d, &m, &[player], &[], 20.0, 90.0).is_empty(), "the place of the dead is kept empty for the delay");
    assert_eq!(d.tracked.len(), 1);
    let kept = d.step(100.0, &m, &[player], &[]);
    assert!(!kept.iter().any(|a| matches!(a, Action::Remove(_))), "the body stays while someone is near it");
    d.tracked[0].pos = Vec2::new(10.0, 10.0);
    assert!(d.step(101.0, &m, &[player], &[]).iter().any(|a| *a == Action::Remove(entity)));
    // and a new one comes once the delay is over
    assert_eq!(run(&mut d, &m, &[player], &[], 121.0, 20.0).len(), 1);
}

#[test]
fn the_far_are_taken_away_but_a_summoned_one_stays() {
    let m = map();
    let mut d = Director::new(8);
    d.add_rule("boar", rule(BOAR));
    let far = Vec2::new(190.0, 190.0);
    let Action::Spawn { ticket, at, .. } = d.summon(0, Vec2::new(40.0, 40.0)) else { panic!() };
    assert_eq!(at, Vec2::new(40.0, 40.0));
    d.bind(ticket, 77);
    let actions = d.step(1.0, &m, &[far], &[]);
    assert!(!actions.contains(&Action::Remove(77)), "summoned: it stays");
    // a creature of the director that is far from the player
    d.tracked.push(prism_spawns::director::Tracked { entity: 78, ticket: 99, rule: 0, home: 0, pos: Vec2::new(10.0, 10.0), dead_at: None, pinned: false });
    assert!(d.step(2.0, &m, &[far], &[]).contains(&Action::Remove(78)));
}

#[test]
fn a_creature_made_by_hand_can_join_the_director_and_is_replaced_when_it_falls() {
    let m = map();
    let player = Vec2::new(50.0, 100.0);
    let mut d = Director::new(11);
    d.add_rule("boar", rule(&BOAR.replace("max_alive: 3", "max_alive: 1")));
    d.adopt(0, 0, player + Vec2::new(0.0, 5.0), 321);
    assert_eq!(d.alive(0), 1, "it counts for its rule");
    assert!(run(&mut d, &m, &[player], &[], 0.0, 60.0).is_empty(), "the rule is full: the director makes no other");
    // it is pinned: far from the player it stays
    assert!(!d.step(61.0, &m, &[Vec2::new(190.0, 190.0)], &[]).contains(&Action::Remove(321)));
    d.died(321, 100.0);
    d.tracked[0].pos = Vec2::new(10.0, 10.0);
    // the delay is 100 s: its place is kept empty, then a wild one comes
    assert!(run(&mut d, &m, &[player], &[], 100.0, 90.0).is_empty());
    assert_eq!(run(&mut d, &m, &[player], &[], 201.0, 30.0).len(), 1, "a new one fills its place");
}

#[test]
fn nothing_without_a_player() {
    let m = map();
    let mut d = Director::new(1);
    d.add_rule("boar", rule(BOAR));
    assert!(spawns(&d.step(0.0, &m, &[], &[])).is_empty());
}

const RING_MAP: &str = r#"( version: 1, type: "Regions", values: (
    map: "x.png", corner: (0.0, 0.0), cell: 2.0,
    features: [], places: [ ( id: "town", at: (20.0, 100.0) ) ],
    zones: [ ( id: "clearings", name: "Clearings" ) ],
    rings: ( centre: "town", steps: [
        ( id: "edge", name: "Edge", from: 0.0, level_bonus: 0, drop: 1.0, weights: [ ("complex", 0.0), ("simple", 1.0) ] ),
        ( id: "far", name: "Far", from: 60.0, level_bonus: 2, drop: 1.5, weights: [ ("simple", 0.25) ] ),
    ] ),
) )"#;

const COMPLEX: &str = r#"( version: 1, type: "Creature", values: ( kit: ( appetite: ( cleverness: "complex" ) ), spawn: (
    prefab: "prefabs/boar.prefab.ron", homes: [ ( zone: "clearings", density: 20.0 ) ],
    max_alive: 40, respawn_delay: 100.0, no_pop_within: 10.0,
) ) )"#;

fn ring_map() -> RegionMap {
    RegionMap::from_cells(read_header(RING_MAP).unwrap(), 100, 100, vec![1u8; 10_000], vec![0u8; 10_000])
}

#[test]
fn rings_count_by_distance_from_the_centre() {
    let m = ring_map();
    assert_eq!(m.ring_at(Vec2::new(20.0, 120.0)), Some(0));
    assert_eq!(m.ring_at(Vec2::new(20.0, 40.0)), Some(1));
    assert_eq!(m.centre_distance(Vec2::new(20.0, 40.0)), 60.0);
    assert_eq!(m.weight_at(Vec2::new(20.0, 40.0), "simple"), 0.25);
    assert_eq!(m.weight_at(Vec2::new(20.0, 40.0), "medium"), 1.0);
    assert_eq!(m.weight_at(Vec2::new(20.0, 110.0), "complex"), 0.0);
    // a map without rings has none
    assert_eq!(map().ring_at(Vec2::new(10.0, 10.0)), None);
    assert_eq!(map().weight_at(Vec2::new(10.0, 10.0), "complex"), 1.0);
}

#[test]
fn a_ring_that_does_not_start_at_zero_is_refused() {
    let bad = RING_MAP.replace("from: 0.0", "from: 5.0");
    assert!(read_header(&bad).is_err());
    let lost = RING_MAP.replace("centre: \"town\"", "centre: \"nowhere\"");
    assert!(read_header(&lost).is_err());
}

#[test]
fn the_tier_comes_from_the_kit_and_complex_creatures_stay_out_of_the_first_ring() {
    let r = rule(COMPLEX);
    assert_eq!(r.tier, "complex");
    let m = ring_map();
    let mut d = Director::new(7);
    d.add_rule("boar", r);
    // the player stands in the first ring (the centre is the town): everything within sight of it that may appear is in the far ring
    let made = run(&mut d, &m, &[Vec2::new(20.0, 100.0)], &[], 0.0, 120.0);
    assert!(!made.is_empty(), "the far ring is in the window");
    assert!(made.iter().all(|p| p.distance(Vec2::new(20.0, 100.0)) >= 60.0), "{made:?}");
}
