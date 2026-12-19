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
    sane("coals", &tools::coals());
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


mod pieces {
    use super::*;
    use crate::auto::Plan;
    use prism_smithing::judge::{Shape, measure};
    use prism_smithing::wood::Wood;

    /// The test smith makes the piece, then (if asked) carves a haft, mounts and tries it. Gives the hand and the forge when it is done.
    fn make(bar: Bar, ghost_length: f64, plan: Plan, haft: bool) -> (Hand, Forge, Auto) {
        let mut forge = Forge::new(bar, Ghost { length: ghost_length, ..Ghost::default() });
        let mut hand = Hand::start(0);
        let mut auto = Auto::with(plan, haft);
        let mut events = Vec::new();
        let mut benches = false;
        for _ in 0..40_000 {
            let mut input = auto.act(&hand, &forge, 0.05);
            if hand.finish && haft && !benches {
                hand.finish = false;
                hand.confirm = false;
                hand.bring_wood(Wood::new(0, 50.0, 3.4, 3.4, 11));
                input.station = Some(Station::Haft);
                benches = true;
            } else if hand.finish {
                break;
            }
            hand.step(0.05, &input, &mut forge, &mut events);
            if std::env::var("PV_TRACE").is_ok() && events.len() % 1 == 0 { eprintln!("{} {:?} way={:?} t_mid={:.0} len={:.1} eye={:?}", auto.phase(), hand.station, hand.way, forge.bar.t[40], forge.bar.length(), forge.bar.eye.as_ref().map(|e| (e.open, e.a.is_some(), e.b.is_some()))); }
            if std::env::var("PV_CARVE").is_ok() && auto.phase() == "Carve" {
                if let Some(w) = hand.wood.as_ref() {
                    let f = hand.fit(&forge);
                    eprintln!("carve {} broken={} thin_end={:.2} depth={:?} text={:?} chips={}", auto.phase(), w.broken, w.thinnest(prism_smithing::wood::N - 3), f.as_ref().map(|f| (f.depth, f.seat, f.slack)), f.map(|f| f.text), w.chips);
                }
            }
            if !hand.open {
                break;
            }
            if auto.done() && !hand.confirm && !hand.finish {
                break;
            }
        }
        (hand, forge, auto)
    }

    #[test]
    fn the_test_smith_punches_an_eye_and_grinds_an_axe_bit() {
        let (_, forge, _) = make(Bar::new(9.0, 6.0, 2.6), 9.0, Plan::Eyed { edge: true }, false);
        let r = measure(&forge.bar);
        assert!(r.eye.is_some(), "no eye: {:?}", forge.bar.eye);
        assert_eq!(r.shape, Shape::Axe, "{:?} tip {} edges {:?}", r.shape, r.tip_sharp, r.edges);
    }

    #[test]
    fn the_pavio_axe_bar_ends_as_an_axe_with_a_haft_that_fits() {
        let (hand, forge, _) = make(Bar::new(11.0 * 0.82, 6.5 * 1.08, 2.6 * 1.1), 11.0, Plan::Eyed { edge: true }, true);
        let r = measure(&forge.bar);
        assert_eq!(r.shape, Shape::Axe, "{:?} tip {} edges {:?}", r.shape, r.tip_sharp, r.edges);
        let fit = hand.fit(&forge).expect("a haft");
        assert!(!hand.haft_broke, "haft broke {fit:?} eye {:?} bar {:.1} haft {:?}", forge.bar.eye_size(), forge.bar.length(), hand.wood.as_ref().map(|w| (w.length, w.mean_radius())));
        assert!(hand.slide.is_some(), "not mounted: {fit:?}");
    }

    #[test]
    fn the_test_smith_carves_a_haft_from_any_billet() {
        let mut broke = Vec::new();
        let dt: f64 = std::env::var("PV_DT").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0 / 60.0);
        for seed in [3u32, 7, 11, 19, 23, 41, 77, 1234, 99991, 2654435761] {
            let mut forge = Forge::new(Bar::new(11.0 * 0.82, 6.5 * 1.08, 2.6 * 1.1), Ghost { length: 11.0, ..Ghost::default() });
            let mut hand = Hand::start(0);
            let mut auto = Auto::with(Plan::Eyed { edge: true }, true);
            let mut events = Vec::new();
            let mut brought = false;
            for _ in 0..((3000.0 / dt) as usize) {
                let mut input = auto.act(&hand, &forge, dt);
                if hand.finish && !brought {
                    hand.finish = false;
                    hand.confirm = false;
                    hand.bring_wood(Wood::new(0, 50.0, 3.4, 3.4, seed));
                    input.station = Some(Station::Haft);
                    brought = true;
                } else if hand.finish {
                    break;
                }
                hand.step(dt, &input, &mut forge, &mut events);
                if auto.done() && !hand.confirm && !hand.finish {
                    break;
                }
            }
            if hand.haft_broke || hand.wood.as_ref().is_none_or(|w| w.broken) || hand.slide.is_none() {
                broke.push((seed, hand.haft_broke, hand.wood.as_ref().map(|w| (w.broken, w.chips)), hand.slide.is_some(), auto.phase(), hand.fit(&forge).map(|f| f.text)));
            }
        }
        assert!(broke.is_empty(), "failed with seeds {broke:?}");
    }

    #[test]
    fn the_pavio_spear_bar_is_drawn_to_a_point_and_a_tang_and_mounted() {
        let mut forge = Forge::new(Bar::new(24.0 * 0.58, 4.6 * 1.04, 1.0), Ghost { length: 24.0, ..Ghost::default() });
        let mut hand = Hand::start(0);
        let mut auto = Auto::with(Plan::Spear, true);
        let mut events = Vec::new();
        let mut brought = false;
        let dt: f64 = std::env::var("PV_DT").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0 / 60.0);
        for _ in 0..200_000 {
            let mut input = auto.act(&hand, &forge, dt);
            if hand.finish && !brought {
                hand.finish = false;
                hand.confirm = false;
                hand.bring_wood(Wood::new(0, 70.0, 3.4, 3.4, 5));
                input.station = Some(Station::Haft);
                brought = true;
            } else if hand.finish {
                break;
            }
            hand.step(dt, &input, &mut forge, &mut events);
            if auto.done() && !hand.confirm && !hand.finish {
                break;
            }
        }
        let r = measure(&forge.bar);
        assert_eq!(r.shape, Shape::Spear, "{:?}", r.shape);
        let fit = hand.fit(&forge).expect("a haft");
        assert!(fit.entered, "{fit:?} phase {}", auto.phase());
        assert!(hand.slide.is_some() && !hand.haft_broke, "{fit:?}");
    }

    #[test]
    fn a_blunt_eyed_head_is_a_hammer() {
        let (_, forge, _) = make(Bar::new(8.0, 5.0, 2.6), 8.0, Plan::Eyed { edge: false }, false);
        let r = measure(&forge.bar);
        assert!(r.eye.is_some());
        assert_eq!(r.shape, Shape::Hammer, "{:?} tip {}", r.shape, r.tip_sharp);
    }

    #[test]
    fn an_axe_head_gets_its_haft_carved_to_the_eye_and_is_mounted_and_tried() {
        let (hand, forge, _) = make(Bar::new(9.0, 6.0, 2.6), 9.0, Plan::Eyed { edge: true }, true);
        let fit = hand.fit(&forge).expect("a haft");
        assert!(fit.entered, "{fit:?}");
        assert!(hand.slide.is_some(), "not mounted");
        assert!(hand.test.blows >= 1, "not tried: {:?}", hand.test);
    }

    #[test]
    fn a_spear_head_is_drawn_long_and_gets_a_tang_fit() {
        let (_, forge, _) = make(Bar::new(14.0, 4.8, 1.0), 24.0, Plan::Spear, false);
        let r = measure(&forge.bar);
        assert_eq!(r.shape, Shape::Spear, "{:?} len {} width {} tipw {} edges {:?}", r.shape, r.length, r.mean_width, r.tip_width, r.edges);
    }

    #[test]
    fn a_chisel_is_a_short_hard_bar_with_a_ground_tip() {
        let (_, forge, _) = make(Bar::new(10.0, 1.8, 1.4), 16.0, Plan::Chisel, false);
        let r = measure(&forge.bar);
        assert_eq!(r.shape, Shape::Chisel, "{:?} len {} width {} firm {} tip {} edges {:?}", r.shape, r.length, r.mean_width, r.firm, r.tip_sharp, r.edges);
    }

    #[test]
    fn a_worn_blade_is_mended_by_the_test_smith() {
        let bar = prism_smithing::repair::worn_bar(30.0, 3.0, 0.5, 0.7, false, 5);
        let volume = bar.volume();
        let before = prism_smithing::repair::assess(&bar, volume);
        let (_, forge, _) = make(bar, 30.0, Plan::Repair, false);
        let after = prism_smithing::repair::assess(&forge.bar, volume);
        assert!(after.wear < before.wear, "{before:?} {after:?}");
    }

    #[test]
    fn a_broken_blade_is_mended_by_the_test_smith() {
        let bar = prism_smithing::repair::worn_bar(30.0, 3.0, 0.5, 1.0, true, 5);
        let volume = bar.volume();
        let before = prism_smithing::repair::assess(&bar, volume);
        let (_, forge, _) = make(bar, 30.0, Plan::Repair, false);
        let after = prism_smithing::repair::assess(&forge.bar, volume);
        assert!(after.wear < 0.7 && after.wear < before.wear, "{before:?} {after:?}");
    }
}
