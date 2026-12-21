use bevy::math::Vec3;
use prism_smithing::bar::{Bar, N};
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
    sane("wheel", &tools::grind_wheel());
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
        let point = Vec3::new(hand.bar_x() + 6.0, layout::FACE_Y + 1.2, 0.0);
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

fn strike_at(hand: &mut Hand, forge: &mut Forge, events: &mut Vec<Event>, along: f32, z: f32) {
    let point = Vec3::new(hand.bar_x() + along, layout::FACE_Y + 1.2, z);
    hand.step(0.05, &Input { point, down: true, pressed: true, ..Input::default() }, forge, events);
    for _ in 0..12 {
        hand.step(0.05, &Input { point, down: true, ..Input::default() }, forge, events);
    }
    hand.step(0.05, &Input { point, released: true, ..Input::default() }, forge, events);
    for _ in 0..12 {
        hand.step(0.05, &Input { point, ..Input::default() }, forge, events);
    }
}

fn settle(hand: &mut Hand, forge: &mut Forge, events: &mut Vec<Event>) {
    for _ in 0..20 {
        hand.step(0.05, &Input::default(), forge, events);
    }
}

#[test]
fn rolling_the_bar_onto_its_edge_makes_the_same_hammer_narrow_and_thicken_it() {
    use std::f32::consts::FRAC_PI_2;
    let mut hand = Hand::start(0);
    let mut forge = fresh();
    heat(&mut hand, &mut forge);
    let mut events = Vec::new();
    hand.step(0.05, &Input { station: Some(Station::Anvil), ..Input::default() }, &mut forge, &mut events);
    assert!(!hand.rolled && hand.roll_angle() == 0.0);
    let mid = |f: &Forge| (f.bar.width_at(N / 2), f.bar.thick_at(N / 2));
    let (w0, h0) = mid(&forge);
    // flat: it spreads and thins
    for _ in 0..3 {
        forge.bar.t.fill(1100.0);
        strike_at(&mut hand, &mut forge, &mut events, 6.0, 0.0);
    }
    let (w1, h1) = mid(&forge);
    assert!(w1 > w0 && h1 < h0, "flat: {w0}x{h0} -> {w1}x{h1}");
    // roll it: the picture turns through the quarter turn, and no swing starts while it does
    hand.step(0.05, &Input { roll: 1, ..Input::default() }, &mut forge, &mut events);
    assert!(hand.rolled && hand.rolling());
    let half_way = hand.roll_angle();
    assert!(half_way < 0.0 && half_way > -FRAC_PI_2, "turning: {half_way}");
    settle(&mut hand, &mut forge, &mut events);
    assert!(!hand.rolling() && (hand.roll_angle() + FRAC_PI_2).abs() < 1e-4);
    // it stands on the anvil on its edge, on the places that touch it
    let poses = hand.poses(&forge);
    let laid = hand.laid_with(&forge.bar, hand.lay()).0;
    assert!((poses.bar.at.y - (layout::FACE_Y + laid.lift as f32)).abs() < 0.05, "{:?} lift {}", poses.bar.at, laid.lift);
    let lowest = (0..N).map(|i| laid.low[i]).fold(f64::MAX, f64::min);
    assert!(lowest.abs() < 0.05, "the lowest place is on the face: {lowest}");
    assert!(hand.hud(&forge).state.starts_with("ON EDGE"), "{}", hand.hud(&forge).state);
    // the same hammer on the same place now narrows it and thickens it
    for _ in 0..3 {
        forge.bar.t.fill(1100.0);
        strike_at(&mut hand, &mut forge, &mut events, 6.0, 0.0);
    }
    let (w2, h2) = mid(&forge);
    assert!(w2 < w1 && h2 > h1, "on edge: {w1}x{h1} -> {w2}x{h2}");
    // a blow beside the bar misses, as it does when the bar lies flat
    let before = forge.bar.hits;
    strike_at(&mut hand, &mut forge, &mut events, 6.0, 9.0);
    assert_eq!(forge.bar.hits, before, "a blow beside the bar landed on it");
    // and rolled back it is flat and spreads again
    hand.step(0.05, &Input { roll: -1, ..Input::default() }, &mut forge, &mut events);
    settle(&mut hand, &mut forge, &mut events);
    assert!(!hand.rolled && hand.roll_angle() == 0.0 && hand.hud(&forge).state.starts_with("FLAT"));
    for _ in 0..3 {
        forge.bar.t.fill(1100.0);
        strike_at(&mut hand, &mut forge, &mut events, 6.0, 0.0);
    }
    let (w3, h3) = mid(&forge);
    assert!(w3 > w2 && h3 < h2, "flat again: {w2}x{h2} -> {w3}x{h3}");
}

#[test]
fn rolling_forward_twice_turns_the_bar_over_and_four_times_brings_it_back() {
    use std::f32::consts::PI;
    let mut hand = Hand::start(0);
    let mut forge = fresh();
    let mut events = Vec::new();
    hand.step(0.05, &Input { station: Some(Station::Anvil), ..Input::default() }, &mut forge, &mut events);
    forge.bar.y0[10] -= 0.4;
    forge.bar.dy[10 * prism_smithing::bar::M] += 0.4;
    let shape = |f: &Forge| -> Vec<i64> { [&f.bar.ds, &f.bar.dy, &f.bar.v, &f.bar.y0].iter().flat_map(|l| l.iter().map(|x| (x * 1.0e4).round() as i64)).collect() };
    let start = shape(&forge);
    let roll = |hand: &mut Hand, forge: &mut Forge, events: &mut Vec<Event>, dir: i32| {
        hand.step(0.05, &Input { roll: dir, ..Input::default() }, forge, events);
        settle(hand, forge, events);
    };
    let turned = |hand: &Hand| hand.roll_angle().abs();
    // the bar itself is never rewritten by turning it: what changes is how it lies
    roll(&mut hand, &mut forge, &mut events, 1);
    assert!(hand.rolled);
    roll(&mut hand, &mut forge, &mut events, 1);
    assert!(!hand.rolled && (turned(&hand) - PI).abs() < 1e-3, "two quarters forward is upside down: {}", turned(&hand));
    assert_eq!(start, shape(&forge));
    roll(&mut hand, &mut forge, &mut events, 1);
    roll(&mut hand, &mut forge, &mut events, 1);
    assert!(!hand.rolled && turned(&hand) < 1e-3, "four quarters is where it began: {}", turned(&hand));
    // rolled the other way it comes onto the other edge, turned over, and back
    roll(&mut hand, &mut forge, &mut events, -1);
    assert!(hand.rolled && hand.roll_angle() > 0.0);
    roll(&mut hand, &mut forge, &mut events, -1);
    assert!(!hand.rolled && (turned(&hand) - PI).abs() < 1e-3);
    roll(&mut hand, &mut forge, &mut events, -1);
    roll(&mut hand, &mut forge, &mut events, -1);
    assert!(turned(&hand) < 1e-3);
    // forward and then back is where it began
    roll(&mut hand, &mut forge, &mut events, 1);
    roll(&mut hand, &mut forge, &mut events, -1);
    assert!(!hand.rolled && turned(&hand) < 1e-3);
    assert_eq!(start, shape(&forge));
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
    fn a_head_kept_in_the_bag_reads_the_same_when_it_is_taken_out_again() {
        let (_, forge, _) = make(Bar::new(11.0 * 0.82, 6.5 * 1.08, 2.6 * 1.1), 11.0, Plan::Eyed { edge: true }, false);
        let before = measure(&forge.bar);
        let mut kept = Bar::from_text(&forge.bar.to_text()).expect("the bar comes back");
        kept.t.fill(20.0);
        let after = measure(&kept);
        assert_eq!(after.shape, before.shape, "before {:?} after {:?}", before.edges, after.edges);
        assert!((after.edges[0] - before.edges[0]).abs() < 0.05 && (after.edges[1] - before.edges[1]).abs() < 0.05, "edges {:?} then {:?}", before.edges, after.edges);
        assert!((after.tip_sharp - before.tip_sharp).abs() < 0.05, "tip {:.2} then {:.2}", before.tip_sharp, after.tip_sharp);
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

    /// Runs a test smith with a bar until it asks to finish (the haft carved and mounted when `haft`). Gives the hand, the forge and how long it took (seconds of the game).
    fn run(bar: Bar, ghost_length: f64, mut auto: Auto, haft_wood: Option<Wood>) -> (Hand, Forge, Auto, f64) {
        let mut forge = Forge::new(bar, Ghost { length: ghost_length, ..Ghost::default() });
        let mut hand = Hand::start(0);
        let mut events = Vec::new();
        let (mut brought, mut clock) = (false, 0.0);
        let mut wood = haft_wood;
        for _ in 0..400_000 {
            let mut input = auto.act(&hand, &forge, 1.0 / 60.0);
            if hand.finish && wood.is_some() && !brought {
                hand.finish = false;
                hand.confirm = false;
                hand.bring_wood(wood.take().unwrap());
                input.station = Some(Station::Haft);
                brought = true;
            } else if hand.finish {
                break;
            }
            hand.step(1.0 / 60.0, &input, &mut forge, &mut events);
            clock += 1.0 / 60.0;
            if std::env::var("PV_TRACE").is_ok() && (clock * 60.0) as u64 % 120 == 0 {
                eprintln!("bar_x={:.1} coldest_slice={:?}", hand.bar_x(), (0..84usize).min_by(|&a, &b| forge.bar.t[a].total_cmp(&forge.bar.t[b])));
                eprintln!("{:6.1}s {} {:?} cold={:.0} mid={:.0} hot={:.0} flux={:.2} weld={:.2} layers={} len={:.1}", clock, auto.phase(), hand.station, forge.bar.coldest(), forge.bar.t[42], forge.bar.hottest(), forge.bar.flux.iter().sum::<f64>() / 84.0, forge.bar.welded(), forge.bar.layers, forge.bar.length());
            }
            if !hand.open || (auto.done() && !hand.confirm && !hand.finish) {
                break;
            }
        }
        (hand, forge, auto, clock)
    }

    #[test]
    fn the_test_smith_welds_a_stack_of_two_bars_into_one_piece() {
        let (_, forge, auto, took) = run(Bar::stacked(26.0, 3.2, 1.0), 0.0, Auto::with(Plan::Blade, false), None);
        let r = measure(&forge.bar);
        assert_eq!(r.layers, 2);
        assert!(r.welded > 0.93, "welded {:.2} phase {} after {took:.0} s", r.welded, auto.phase());
        assert!(forge.bar.length() > 25.0, "it is drawn out again: {:.1}", forge.bar.length());
    }

    #[test]
    fn the_test_smith_folds_a_bar_twice_and_welds_each_fold() {
        let (_, forge, auto, took) = run(Bar::new(30.0, 3.4, 1.6), 0.0, Auto::layered(Plan::Blade, false, 2), None);
        let r = measure(&forge.bar);
        assert_eq!(r.layers, 4, "phase {} after {took:.0} s", auto.phase());
        assert!(r.welded > 0.93 && forge.bar.laminated_flaw() < 0.15, "welded {:.2} flaw {:.2}", r.welded, forge.bar.laminated_flaw());
        assert!(r.slag < prism_smithing::bar::STOCK_SLAG * 0.5, "{}", r.slag);
        assert!(r.quality > 0.4, "{}", r.quality);
    }

    #[test]
    fn a_blade_is_held_by_its_tang_in_a_grip_carved_by_hand() {
        let (hand, forge, auto, _) = run(Bar::new(30.0, 4.0, 1.8), 0.0, Auto::with(Plan::Blade, true), Some(Wood::new(0, 16.0, 4.4, 4.4, 3)));
        let r = measure(&forge.bar);
        assert_eq!(r.shape, Shape::Blade, "{:?}", r.shape);
        let fit = hand.fit(&forge).expect("a grip");
        assert!(!fit.eyed && fit.entered, "{fit:?} phase {}", auto.phase());
        assert!(hand.slide.is_some() && !hand.haft_broke && hand.head_off.is_none(), "{fit:?}");
    }

    #[test]
    fn a_long_sword_with_a_tang_is_drawn_heated_stretch_by_stretch_and_gripped() {
        // the bar of a sword of 75 cm and its 6 cm tang, as the smithy draws it from the pattern
        let (bar, ghost) = (Bar::new(34.0, 3.44, 1.3), 81.0);
        let (hand, forge, auto, took) = run(bar, ghost, Auto::with(Plan::Blade, true), Some(Wood::new(0, 26.0, 4.4, 4.4, 5)));
        let r = measure(&forge.bar);
        assert_eq!(r.shape, Shape::Blade, "{:?} after {took:.0}s in {}", r.shape, auto.phase());
        assert!(r.length > 70.0, "{:.1} cm", r.length);
        let fit = hand.fit(&forge).unwrap_or_else(|| panic!("no grip: phase {} after {took:.0}s, open {} finish {} len {:.1} tang {:?}", auto.phase(), hand.open, hand.finish, r.length, prism_smithing::fit::tang_of(&forge.bar)));
        assert!(fit.entered && hand.slide.is_some(), "{fit:?} phase {}", auto.phase());
    }
}

#[cfg(test)]
mod master {
    use super::*;
    use crate::auto::{Auto, Plan};
    use prism_smithing::bar::{Bar, N};
    use prism_smithing::judge::measure;

    /// The chalk the game draws for the sword pattern (75 cm blade, 4.5 wide, 0.5 thick, point 0.6) with a 6 cm tang.
    fn sword_ghost() -> prism_smithing::Ghost {
        let (head, half, thick, tang, point) = (75.0_f64, 2.25_f64, 0.5_f64, 6.0_f64, 0.6_f64);
        let all = head + tang;
        let at = |cm: f64| cm / all;
        let tip = half * (1.0 - 0.9 * point);
        let tang_half = (half * 0.35).clamp(0.5, 0.9);
        prism_smithing::Ghost { length: all, profile: vec![(0.0, tang_half), (at(tang), tang_half), (at(tang) + 0.01, half * 0.55), (at(tang) + 0.12 * head / all, half), (at(tang) + 0.7 * head / all, half), (1.0, tip)], thick }
    }

    /// The test smith forges the master sword by hand: stock folded to four layers, drawn to 80 cm a stretch at a time, ground, quenched in halves, tempered, and given its grip.
    #[test]
    fn the_test_smith_forges_a_layered_sword_that_meets_the_masters_order() {
        let mut forge = Forge::new(Bar::new(34.0, 3.44, 1.3), sword_ghost());
        let mut hand = Hand::start(0);
        let mut auto = Auto::layered(Plan::Blade, true, 2);
        let mut events = Vec::new();
        let mut wood = Some(prism_smithing::wood::Wood::new(0, 26.0, 4.4, 4.4, 5));
        let mut clock = 0.0;
        for _ in 0..500_000 {
            let mut input = auto.act(&hand, &forge, 1.0 / 60.0);
            if hand.finish && wood.is_some() {
                hand.finish = false;
                hand.confirm = false;
                hand.bring_wood(wood.take().unwrap());
                input.station = Some(crate::Station::Haft);
            } else if hand.finish {
                break;
            }
            hand.step(1.0 / 60.0, &input, &mut forge, &mut events);
            events.clear();
            clock += 1.0 / 60.0;
            if !hand.open || (auto.done() && !hand.confirm && !hand.finish) {
                break;
            }
        }
        let r = measure(&forge.bar);
        assert!(auto.done() || hand.finish, "the sword was never finished: {} after {clock:.0} s", auto.phase());
        assert!((68.0..=82.0).contains(&r.length), "blade length {:.1}", r.length);
        assert!((3.7..=5.3).contains(&r.mean_width), "blade width {:.2}", r.mean_width);
        assert!(r.layers >= 4, "layers {}", r.layers);
        assert!(r.welded >= 0.75, "joins taken {:.2}", r.welded);
        assert!(forge.bar.burnt < 0.05, "the iron burnt: {:.2}", forge.bar.burnt);
        assert!(r.cracks == 0, "cracks {}", r.cracks);
        let finished = hand.finished(&forge).expect("the grip is carved");
        assert!(finished.quality >= 0.63, "a hand of {:.2} (blade {:.2}, grip {:.2}, fit {:.2})", finished.quality, r.quality, finished.grip, finished.fit);
    }
}

mod turning {
    use super::*;
    use prism_smithing::bar::N;
    use std::f32::consts::PI;

    fn long() -> Forge {
        Forge::new(Bar::new(24.0, 3.0, 0.8), Ghost::default())
    }

    fn on_anvil(forge: &mut Forge) -> (Hand, Vec<Event>) {
        let mut hand = Hand::start(0);
        let mut events = Vec::new();
        hand.step(0.05, &Input { station: Some(Station::Anvil), ..Input::default() }, forge, &mut events);
        (hand, events)
    }

    /// A bend of `degrees` in the middle of the bar, in the plan (`plan`) or in the curl, over four slices.
    fn vee(forge: &mut Forge, plan: bool, degrees: f64) {
        for i in N / 2 - 2..N / 2 + 2 {
            if plan {
                forge.bar.ang[i] = degrees.to_radians() / 4.0;
            } else {
                forge.bar.bow[i] = degrees.to_radians() / 4.0;
            }
        }
    }

    fn plan_turn(forge: &Forge) -> f64 {
        forge.bar.ang.iter().sum::<f64>().to_degrees()
    }

    fn curl_turn(forge: &Forge) -> f64 {
        forge.bar.bow.iter().sum::<f64>().to_degrees()
    }

    fn hit(hand: &mut Hand, forge: &mut Forge, events: &mut Vec<Event>, times: usize) {
        for _ in 0..times {
            forge.bar.t.fill(1100.0);
            let along = forge.bar.length() as f32 / 2.0;
            strike_at(hand, forge, events, along, 0.0);
        }
    }

    #[test]
    fn a_held_roll_turns_to_any_angle_and_flip_turns_it_over() {
        let mut forge = long();
        let (mut hand, mut events) = on_anvil(&mut forge);
        for _ in 0..12 {
            hand.step(0.05, &Input { roll_held: 1, ..Input::default() }, &mut forge, &mut events);
        }
        let angle = hand.roll_angle();
        let quarters = angle / std::f32::consts::FRAC_PI_2;
        assert!(angle < -0.3 && (quarters - quarters.round()).abs() > 0.05, "a free angle: {angle}");
        settle(&mut hand, &mut forge, &mut events);
        assert!(hand.hud(&forge).state.contains("TURNED"), "{}", hand.hud(&forge).state);
        let before = hand.roll_angle();
        hand.step(0.05, &Input { flip: true, ..Input::default() }, &mut forge, &mut events);
        settle(&mut hand, &mut forge, &mut events);
        let turned = (hand.roll_angle() - before).abs();
        assert!((turned - PI).abs() < 0.02 || (turned - PI).abs() > 2.0 * PI - 0.02 || (turned.abs() - PI).abs() < 0.02, "flip is half a turn: {turned}");
        // the tilt keys raise the far end and the level key puts it down
        for _ in 0..10 {
            hand.step(0.05, &Input { tilt_held: 1, ..Input::default() }, &mut forge, &mut events);
        }
        settle(&mut hand, &mut forge, &mut events);
        assert!(hand.hud(&forge).state.contains("TIPPED"), "{}", hand.hud(&forge).state);
        hand.step(0.05, &Input { level: true, ..Input::default() }, &mut forge, &mut events);
        settle(&mut hand, &mut forge, &mut events);
        assert!(!hand.hud(&forge).state.contains("TIPPED"), "{}", hand.hud(&forge).state);
    }

    #[test]
    fn a_v_in_the_plan_is_rolled_onto_its_edge_and_struck_straight() {
        let mut forge = long();
        let (mut hand, mut events) = on_anvil(&mut forge);
        vee(&mut forge, true, 30.0);
        let (volume, before) = (forge.bar.volume(), plan_turn(&forge));
        hand.step(0.05, &Input { roll: 1, ..Input::default() }, &mut forge, &mut events);
        settle(&mut hand, &mut forge, &mut events);
        assert!(hand.rolled);
        hit(&mut hand, &mut forge, &mut events, 40);
        let after = plan_turn(&forge);
        assert!(after.abs() < before.abs() * 0.5, "plan {before} -> {after}");
        assert!((forge.bar.volume() - volume).abs() < 1e-6, "metal {} {volume}", forge.bar.volume());
    }

    #[test]
    fn a_v_in_the_curl_lies_flat_as_a_bridge_and_is_struck_straight_and_not_drawn() {
        let mut forge = long();
        let (mut hand, mut events) = on_anvil(&mut forge);
        // the arch stands up: the ends rest on the anvil and the middle is in the air
        vee(&mut forge, false, 30.0);
        let (volume, before) = (forge.bar.volume(), curl_turn(&forge));
        let thick = forge.bar.thick_at(N / 2);
        let laid = hand.laid_with(&forge.bar, hand.lay()).0;
        assert!(laid.low[N / 2] > 0.5, "the middle is in the air: {}", laid.low[N / 2]);
        hit(&mut hand, &mut forge, &mut events, 2);
        assert!(forge.bar.thick_at(N / 2) > thick * 0.9, "drawn over the air: {} {thick}", forge.bar.thick_at(N / 2));
        hit(&mut hand, &mut forge, &mut events, 30);
        let after = curl_turn(&forge);
        assert!(after.abs() < before.abs() * 0.4, "curl {before} -> {after}");
        assert!((forge.bar.volume() - volume).abs() < 1e-6, "metal {} {volume}", forge.bar.volume());
    }

    #[test]
    fn turning_never_rewrites_the_bar_and_a_blow_on_a_piece_off_the_anvil_lands_on_nothing() {
        let mut forge = long();
        let (mut hand, mut events) = on_anvil(&mut forge);
        vee(&mut forge, true, 20.0);
        let kept = (forge.bar.ang.clone(), forge.bar.bow.clone(), forge.bar.dy.clone());
        for _ in 0..3 {
            hand.step(0.05, &Input { roll: 1, ..Input::default() }, &mut forge, &mut events);
            settle(&mut hand, &mut forge, &mut events);
        }
        hand.step(0.05, &Input { flip: true, ..Input::default() }, &mut forge, &mut events);
        settle(&mut hand, &mut forge, &mut events);
        assert_eq!(kept, (forge.bar.ang.clone(), forge.bar.bow.clone(), forge.bar.dy.clone()));
        // a blow far beside the anvil does nothing to it
        let hits = forge.bar.hits;
        strike_at(&mut hand, &mut forge, &mut events, 6.0, 9.0);
        assert_eq!(forge.bar.hits, hits);
    }
}
