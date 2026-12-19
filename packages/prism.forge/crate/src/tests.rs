use bevy::math::Vec3;
use prism_smithing::bar::Bar;
use prism_smithing::draw::Ghost;
use prism_smithing::Forge;

use crate::auto::Auto;
use crate::hand::{Event, Hand, Input, Way};
use crate::{Station, layout, shape::Parts, tools, workpiece};

fn sane(name: &str, p: &Parts) {
    assert!(!p.index.is_empty(), "{name} has no triangles");
    assert_eq!(p.at.len(), p.normal.len(), "{name}");
    assert_eq!(p.at.len(), p.uv.len(), "{name}");
    assert_eq!(p.at.len(), p.colour.len(), "{name}");
    assert!(p.index.iter().all(|&i| (i as usize) < p.at.len()), "{name} has an index out of range");
    assert_eq!(p.index.len() % 3, 0, "{name}");
    assert!(p.at.iter().all(|v| v.iter().all(|c| c.is_finite())), "{name} has a vertex that is not finite");
}

#[test]
fn every_mesh_builds() {
    sane("room", &tools::room());
    sane("hearth", &tools::hearth());
    sane("coals", &tools::coals().parts);
    sane("flames", &tools::flame_cards());
    sane("aim", &tools::aim_quad());
    sane("bellows", &tools::bellows(0.5));
    sane("anvil", &tools::anvil());
    sane("tub", &tools::tub());
    sane("water", &tools::water(1.0, 0.5));
    sane("frame", &tools::grindstone_frame());
    sane("roller", &tools::roller());
    sane("tongs", &tools::tongs(1.5));
    for face in 0..3 {
        sane("hammer", &tools::hammer(face));
    }
    sane("punch", &tools::punch());
    sane("chalk", &tools::chalk(14.0, &[(0.0, 1.0), (0.2, 1.8), (0.7, 1.8), (1.0, 0.3)]));
    sane("lantern", &tools::lantern());
    let bar = Bar::new(12.0, 3.0, 1.2);
    sane("bar", &workpiece::mesh(&bar, Some(4.0)));
}

fn fresh() -> Forge {
    Forge::new(Bar::new(12.0, 3.0, 1.2), Ghost::default())
}

fn heat(hand: &mut Hand, forge: &mut Forge) {
    let mut events = Vec::new();
    for _ in 0..1200 {
        let input = Input { point: Vec3::new((layout::BED_X.0 + layout::BED_X.1) / 2.0, layout::BAR_FIRE_Y, 0.0), down: true, ..Input::default() };
        hand.step(0.05, &input, forge, &mut events);
        if forge.bar.coldest() > 1100.0 {
            break;
        }
    }
}

#[test]
fn the_fire_heats_the_bar() {
    let mut hand = Hand::start(0);
    let mut forge = fresh();
    heat(&mut hand, &mut forge);
    assert!(forge.bar.coldest() > 1000.0, "{}", forge.bar.coldest());
    assert!(hand.poses(&forge).in_fire.is_some());
}

#[test]
fn a_blow_on_hot_iron_lands_and_a_cold_one_does_not_go_unnoticed() {
    let mut hand = Hand::start(0);
    let mut forge = fresh();
    let mut events = Vec::new();
    hand.step(0.05, &Input { station: Some(Station::Anvil), ..Input::default() }, &mut forge, &mut events);
    assert_eq!(hand.station, Station::Anvil);
    let hit = |hand: &mut Hand, forge: &mut Forge, events: &mut Vec<Event>| {
        let point = Vec3::new(layout::FACE_X.0 + 3.0 + 6.0, layout::FACE_Y + 1.2, 0.0);
        hand.step(0.05, &Input { point, down: true, pressed: true, ..Input::default() }, forge, events);
        for _ in 0..12 {
            hand.step(0.05, &Input { point, down: true, ..Input::default() }, forge, events);
        }
        hand.step(0.05, &Input { point, released: true, ..Input::default() }, forge, events);
        for _ in 0..12 {
            hand.step(0.05, &Input { point, ..Input::default() }, forge, events);
        }
    };
    hit(&mut hand, &mut forge, &mut events);
    assert!(events.iter().any(|e| matches!(e, Event::Struck { cracked: true, .. })), "a cold blow cracks: {events:?}");
    let mut hand = Hand::start(0);
    let mut forge = fresh();
    heat(&mut hand, &mut forge);
    events.clear();
    hand.step(0.05, &Input { station: Some(Station::Anvil), ..Input::default() }, &mut forge, &mut events);
    let before = forge.bar.length();
    hit(&mut hand, &mut forge, &mut events);
    assert!(events.iter().any(|e| matches!(e, Event::Struck { cracked: false, .. })), "{events:?}");
    assert_ne!(forge.bar.length(), before);
    assert_eq!(hand.strikes, 1);
}

#[test]
fn the_poses_follow_the_station_and_the_way() {
    let mut hand = Hand::start(0);
    let forge = fresh();
    let mut f = forge;
    let mut events = Vec::new();
    for station in Station::ALL {
        hand.step(0.05, &Input { station: Some(station), ..Input::default() }, &mut f, &mut events);
        let poses = hand.poses(&f);
        assert!(poses.bar.at.is_finite(), "{station:?}");
        assert_eq!(poses.hammer.is_some(), station == Station::Anvil);
        assert_eq!(poses.mark.is_some(), station == Station::Tub);
    }
    hand.step(0.05, &Input { station: Some(Station::Anvil), change_way: true, ..Input::default() }, &mut f, &mut events);
    assert_eq!(hand.way, Way::Edge);
    assert!(hand.poses(&f).chalk.is_none());
}

#[test]
fn the_test_smith_finishes_a_piece() {
    let mut hand = Hand::start(0);
    let mut forge = Forge::new(Bar::new(14.0, 3.0, 1.4), Ghost { length: 16.0, profile: vec![(0.0, 1.0), (1.0, 0.4)], thick: 0.6 });
    let mut auto = Auto::on();
    let mut events = Vec::new();
    let mut previous = false;
    for _ in 0..40000 {
        let mut input = auto.act(&hand, &forge, 0.05);
        input.pressed = input.pressed && !previous;
        previous = input.down;
        hand.step(0.05, &input, &mut forge, &mut events);
        if hand.finish {
            break;
        }
    }
    assert!(hand.finish, "the test smith never finished: station {:?}, length {:.1}", hand.station, forge.bar.length());
    assert!(forge.bar.length() > 14.5, "{}", forge.bar.length());
}
