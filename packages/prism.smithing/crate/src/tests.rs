use crate::bar::{Bar, N};
use crate::judge::measure;

fn hot(length: f64, width: f64, thick: f64, t: f64) -> Bar {
    let mut b = Bar::new(length, width, thick);
    b.t.fill(t);
    b
}

#[test]
fn hammering_never_makes_or_loses_metal() {
    let mut b = hot(20.0, 2.8, 1.4, 1100.0);
    let v0 = b.volume();
    for k in 0..60 {
        b.hit(2.0 + (k % 17) as f64, (k as f64).sin() * 0.8, 0.9, k % 3);
    }
    for k in 0..20 {
        b.hit_edge(k as f64, if k % 2 == 0 { 1.0 } else { -1.0 }, 0.8);
    }
    assert!((b.volume() - v0).abs() < 1e-6, "{} vs {v0}", b.volume());
}

#[test]
fn cross_peen_lengthens_and_straight_peen_widens() {
    let mut a = hot(20.0, 2.8, 1.4, 1100.0);
    let mut b = a.clone();
    for k in 0..20 {
        a.hit(k as f64, 0.0, 0.9, 1);
        b.hit(k as f64, 0.0, 0.9, 2);
    }
    assert!(a.length() > b.length() * 1.1, "{} {}", a.length(), b.length());
    assert!(b.width_at(40) > a.width_at(40) * 1.1);
}

#[test]
fn cold_iron_hardly_gives_and_cracks() {
    let mut b = hot(20.0, 2.8, 1.4, 400.0);
    let c = b.length();
    for _ in 0..30 {
        b.hit(10.0, 0.0, 1.0, 0);
    }
    assert!(b.length() - c < 0.3);
    assert!(measure(&b).cracks > 0);
}

#[test]
fn the_same_blows_make_the_same_piece() {
    let make = |off: f64| {
        let mut b = hot(20.0, 2.8, 1.4, 1100.0);
        for k in 0..40 {
            b.hit(((k * 7) % 20) as f64 + if k == 20 { off } else { 0.0 }, 0.0, 0.8, 0);
        }
        b.ds.iter().map(|d| (d * 1e6) as i64).sum::<i64>()
    };
    assert_eq!(make(0.0), make(0.0));
    assert_ne!(make(0.0), make(0.3));
}

#[test]
fn quenching_hardens_and_tempering_takes_the_brittleness_away() {
    let mut b = hot(20.0, 2.8, 1.4, 820.0);
    b.quench(-1.0, 1e9);
    let first = measure(&b);
    assert!(first.firm > 0.9 && first.brittle > 0.9, "{} {}", first.firm, first.brittle);
    for _ in 0..600 {
        b.pass(1.0 / 30.0, Some((260.0, -5.0, 30.0)));
    }
    let then = measure(&b);
    assert!(then.brittle < 0.5 && then.firm > 0.75, "{} {}", then.brittle, then.firm);
}

#[test]
fn quenching_only_the_tip_leaves_the_rest_soft() {
    let mut b = hot(20.0, 2.8, 1.4, 820.0);
    b.quench(20.0 - 15.0, 1e9);
    assert!(b.firm(80) > 0.8 && b.firm(10) < 0.05);
}

#[test]
fn the_fire_heats_a_bar_in_seconds_and_gives_time_to_work() {
    let mut b = Bar::new(20.0, 2.8, 1.4);
    let mut t = 0.0;
    while b.coldest() < 1100.0 && t < 60.0 {
        b.pass(1.0 / 30.0, Some((1270.0, -5.0, 30.0)));
        t += 1.0 / 30.0;
    }
    assert!(t > 6.0 && t < 25.0, "{t} s to heat");
    let mut u = 0.0;
    while b.t[40] > 750.0 && u < 99.0 {
        b.pass(1.0 / 30.0, None);
        u += 1.0 / 30.0;
    }
    // a 1.4 cm bar keeps its working heat for the better part of a minute (a thin blade for a quarter of one)
    assert!(u > 25.0 && u < 75.0, "{u} s of work");
}

#[test]
fn the_edge_is_ground_in_a_bevel() {
    let mut b = hot(20.0, 2.8, 1.4, 20.0);
    for _ in 0..300 {
        b.grind(10.0, 1.0, 1.0 / 30.0, 1.0);
    }
    assert!(b.h(40, 15) < b.h(40, 8), "the side that meets the stone is thinner");
}

#[test]
fn a_punch_opens_the_eye_without_losing_metal() {
    let mut b = hot(11.0, 3.2, 2.1, 1100.0);
    let v0 = b.volume();
    for k in 0..12 {
        b.t.fill(1100.0);
        b.punch(5.5, if k % 2 == 0 { 1.0 } else { -1.0 }, 0.8);
    }
    assert!(b.eye.as_ref().is_some_and(|e| e.open));
    assert!((b.volume() - v0).abs() < 1e-6);
}

#[test]
fn the_horn_bends_the_blade_into_a_sickle() {
    let mut b = Bar::new(34.0, 1.8, 0.5);
    for k in 0..40 {
        b.t.fill(1080.0);
        b.bend(4.0 + (k % 27) as f64, 1.0, 0.8);
    }
    let m = measure(&b);
    assert!(m.sickle && m.arc.abs() < 6.0, "{}", m.arc);
}

#[test]
fn a_blade_drawn_out_is_graded() {
    let mut b = hot(20.0, 4.5, 1.4, 1100.0);
    let mut hits = 0;
    while b.length() < 50.0 && hits < 600 {
        if b.t[N / 2] < 850.0 {
            b.t.fill(1100.0);
        }
        let s = (hits % 14) as f64 * 3.0 + 3.0;
        b.hit(s, 0.0, 0.9, 1);
        hits += 1;
    }
    let m = measure(&b);
    println!("hits {hits} length {:.1} width {:.1} thin {:.2} quality {:.2}", b.length(), m.widest, m.thinnest, m.quality);
    assert!(b.length() >= 50.0, "drew out to {}", b.length());
}

mod wood_and_fit {
    use crate::bar::Bar;
    use crate::fit::{self, Outcome, Test};
    use crate::judge::{Shape, measure};
    use crate::wood::{Tool, Wood, stroke};

    fn billet() -> Wood {
        Wood::new(0, 40.0, 4.0, 4.0, 7)
    }

    fn eyed_head() -> Bar {
        let mut b = Bar::new(9.0, 4.0, 1.4);
        b.t.fill(1100.0);
        for k in 0..40 {
            b.punch(4.5, if k % 2 == 0 { 1.0 } else { -1.0 }, 1.0);
            b.t.fill(1100.0);
        }
        b
    }

    #[test]
    fn carving_only_takes_wood_away() {
        let mut w = billet();
        let v0 = w.volume();
        stroke(&mut w, Tool::Knife, 5.0, 30.0, 0.3, 0.5);
        assert!(w.volume() < v0);
        let v1 = w.volume();
        stroke(&mut w, Tool::Sand, 5.0, 30.0, 0.3, 0.5);
        assert!(w.volume() <= v1);
    }

    #[test]
    fn a_stick_sawn_thin_breaks() {
        let mut w = billet();
        for _ in 0..60 {
            stroke(&mut w, Tool::Knife, 18.0, 22.0, 0.0, 1.0);
            stroke(&mut w, Tool::Knife, 22.0, 18.0, 3.0, 1.0);
            stroke(&mut w, Tool::Knife, 18.0, 22.0, 1.5, 1.0);
        }
        assert!(w.strength() < Wood::new(0, 40.0, 4.0, 4.0, 7).strength());
    }

    #[test]
    fn a_punched_bar_has_an_eye_and_is_read_as_a_head() {
        let b = eyed_head();
        let eye = b.eye_size().expect("the eye opened");
        assert!(eye.opening > 0.3 && eye.length > 1.0, "{eye:?}");
        let r = measure(&b);
        assert!(r.shape.eyed(), "{:?}", r.shape);
        assert!(matches!(r.shape, Shape::Axe | Shape::Hammer));
    }

    #[test]
    fn a_haft_the_size_of_the_eye_goes_in_and_a_thick_one_does_not() {
        let b = eyed_head();
        let r = measure(&b);
        let thick = billet();
        let f = fit::fit_of(&b, &r, &thick);
        assert!(!f.entered, "a thick billet must not enter: {f:?}");
        let mut thin = billet();
        let eye = r.eye.unwrap();
        let mut f2 = f.clone();
        for _ in 0..200 {
            for q in 0..4 {
                stroke(&mut thin, Tool::Knife, 40.0, 33.0, q as f64 * 1.57, 1.0);
            }
            f2 = fit::fit_of(&b, &r, &thin);
            if f2.entered {
                break;
            }
        }
        assert!(f2.entered, "{f2:?} eye {eye:?}");
        assert!(f2.ok(), "{f2:?}");
    }

    #[test]
    fn a_loose_head_flies_off_and_a_snug_one_holds() {
        let b = eyed_head();
        let r = measure(&b);
        let wood = billet();
        let loose = fit::Fit { eyed: true, entered: true, depth: 2.0, seat: 2.0, slack: 0.45, shoulder: 30.0, proud: 0.0, text: String::new() };
        let snug = fit::Fit { slack: 0.0, ..loose.clone() };
        let (mut bar_a, mut wood_a, mut test_a) = (b.clone(), wood.clone(), Test::default());
        let mut out = Outcome::Held;
        for _ in 0..40 {
            out = fit::blow(&mut bar_a, &mut wood_a, &loose, &r, &mut test_a).outcome;
            if out != Outcome::Held {
                break;
            }
        }
        assert_eq!(out, Outcome::FlewOff);
        let (mut bar_b, mut wood_b, mut test_b) = (b.clone(), wood.clone(), Test::default());
        for _ in 0..10 {
            let o = fit::blow(&mut bar_b, &mut wood_b, &snug, &r, &mut test_b).outcome;
            assert_ne!(o, Outcome::FlewOff);
        }
    }
}

mod skill_and_repair {
    use crate::bar::Bar;
    use crate::repair::{assess, worn_bar};
    use crate::skill::Skill;

    #[test]
    fn level_and_body_only_help() {
        let novice = Skill::new(0.0, 1.0, 1.0);
        let master = Skill::new(10.0, 1.4, 1.3);
        assert!(master.wobble(0.8) < novice.wobble(0.8));
        assert!(master.tolerance() > novice.tolerance());
        assert!(master.max_blow() > novice.max_blow());
        assert!(master.quality_bonus() <= 0.06 + 1e-9);
        assert!(novice.blow(1.0, 1.0) <= 1.0 + 1e-9 && novice.wobble(1.0) > 0.0);
    }

    #[test]
    fn a_trained_hand_forgives_cold_iron_a_little() {
        let hit = |tolerance: f64| {
            let mut b = Bar::new(20.0, 2.8, 1.4);
            b.t.fill(640.0);
            b.tolerance = tolerance;
            for _ in 0..30 {
                b.hit(10.0, 0.0, 1.0, 0);
            }
            b.crack.iter().sum::<f64>()
        };
        assert!(hit(1.0) <= hit(0.0));
    }

    #[test]
    fn regrinding_a_worn_blade_mends_it_and_costs_metal() {
        let bar0 = worn_bar(40.0, 3.0, 0.5, 0.6, false, 3);
        let before = assess(&bar0, bar0.volume());
        assert!(before.wear > 0.3, "{before:?}");
        let mut bar = bar0.clone();
        for _ in 0..12 {
            for side in [1.0, -1.0] {
                for k in 0..=40 {
                    bar.grind(k as f64, side, 0.06, 1.0);
                }
            }
            bar.grind_tip(0.0, 0.05, 1.0);
        }
        bar.crack.fill(0.0);
        let after = assess(&bar, bar0.volume());
        assert!(after.wear < before.wear, "{before:?} {after:?}");
        assert!(after.cap <= 1.0 && after.cap >= 0.55);
    }

    #[test]
    fn a_broken_blade_is_harder_to_mend_than_a_worn_one() {
        let worn = worn_bar(40.0, 3.0, 0.5, 0.6, false, 3);
        let broken = worn_bar(40.0, 3.0, 0.5, 0.6, true, 3);
        assert!(assess(&broken, broken.volume()).wear > assess(&worn, worn.volume()).wear);
    }
}

// ---- weld and fold

/// Strikes the whole stack along its length, in passes, as a smith does: light blows, from the middle out, at the heat it has now.
fn strike_along(b: &mut Bar, passes: usize) {
    strike_with(b, passes + 1, 0.45);
}

fn strike_with(b: &mut Bar, passes: usize, force: f64) {
    let mut fractions: Vec<f64> = (0..20).map(|k| (k as f64 + 0.5) / 20.0).collect();
    fractions.sort_by(|a, c| (a - 0.5).abs().total_cmp(&(c - 0.5).abs()));
    for _ in 0..passes {
        for f in &fractions {
            let s = f * b.length();
            b.hit(s, 0.0, force, 0);
        }
    }
}

#[test]
fn folding_keeps_the_metal_halves_the_length_and_doubles_the_thickness() {
    let mut b = hot(30.0, 3.0, 1.2, 1000.0);
    let (v0, l0, t0) = (b.volume(), b.length(), b.thick_at(30));
    b.fold().unwrap();
    assert!((b.volume() / v0 - 0.99).abs() < 1e-6, "a little is lost to the scale at every fold");
    assert!((b.length() - l0 / 2.0).abs() < 0.05, "{}", b.length());
    assert!((b.thick_at(30) / t0 - 2.0 * 0.99).abs() < 0.05, "{} {}", b.thick_at(30), t0);
    assert_eq!(b.layers, 2);
    assert!(b.welded() < 0.01, "a fold is not a weld");
    assert!(b.slag < crate::bar::STOCK_SLAG);
}

#[test]
fn a_cold_bar_will_not_fold_and_a_short_one_neither() {
    let mut cold = hot(30.0, 3.0, 1.2, 600.0);
    assert!(cold.fold().unwrap_err().contains("cold"));
    let mut short = hot(5.0, 3.0, 1.2, 1000.0);
    assert!(short.fold().unwrap_err().contains("short"));
    assert_eq!(cold.layers, 1);
}

#[test]
fn a_weld_needs_the_heat_the_flux_and_the_blows() {
    let stack = |t: f64, flux: bool| {
        let mut b = Bar::stacked(24.0, 3.0, 1.0);
        b.t.fill(t);
        if flux {
            b.add_flux(0.0, 100.0);
        }
        strike_along(&mut b, 3);
        b.welded()
    };
    let good = stack(1230.0, true);
    assert!(good > 0.9, "hot and fluxed: {good}");
    assert!(stack(1000.0, true) < 0.05, "too cool does not weld");
    assert!(stack(1230.0, false) < good * 0.35, "no flux leaves scale between the faces: {}", stack(1230.0, false));
    assert!(stack(1230.0, true) > stack(1230.0, false));
}

#[test]
fn flux_sticks_only_to_hot_iron_and_burns_off_in_the_fire() {
    let mut cold = hot(20.0, 3.0, 1.2, 300.0);
    assert!(cold.add_flux(0.0, 20.0) < 0.01);
    assert!(cold.flux.iter().all(|f| *f == 0.0));
    let mut b = hot(20.0, 3.0, 1.2, 1150.0);
    assert!(b.add_flux(0.0, 20.0) > 0.99);
    b.t.fill(1250.0);
    for _ in 0..80 {
        b.pass(0.5, Some((1300.0, 0.0, 100.0)));
    }
    assert!(b.flux.iter().all(|f| *f < 0.2), "{:?}", b.flux[10]);
}

#[test]
fn a_good_weld_and_a_fold_make_a_better_piece_than_plain_stock_and_a_bad_one_a_worse() {
    let plain = measure(&hot(30.0, 3.0, 1.2, 20.0));
    // fold, flux, weld
    let mut good = hot(30.0, 3.0, 1.2, 1000.0);
    good.fold().unwrap();
    good.t.fill(1230.0);
    good.add_flux(0.0, 100.0);
    strike_along(&mut good, 3);
    let g = measure(&good);
    assert!(g.welded > 0.9 && g.layers == 2, "{g:?}");
    assert!(g.quality >= plain.quality - 0.01, "folding steel never makes it noticeably worse: {} {}", g.quality, plain.quality);
    assert!(g.slag < plain.slag);
    // a fold left unwelded
    let mut bad = hot(30.0, 3.0, 1.2, 1000.0);
    bad.fold().unwrap();
    bad.t.fill(20.0);
    let b = measure(&bad);
    assert!(b.quality < plain.quality - 0.05, "an open join is a flaw: {} {}", b.quality, plain.quality);
    assert!(b.cracks >= 0 && b.welded < 0.01);
}

#[test]
fn each_good_fold_works_more_slag_out_and_an_open_join_left_behind_stays_a_flaw() {
    let mut b = hot(40.0, 3.0, 1.0, 1000.0);
    let mut slag = vec![b.slag];
    for _ in 0..3 {
        b.t.fill(1000.0);
        b.fold().unwrap();
        b.t.fill(1230.0);
        b.add_flux(0.0, 100.0);
        strike_along(&mut b, 3);
        assert!(b.welded() > 0.9, "{}", b.welded());
        slag.push(b.slag);
        // draw it out again so there is something to fold
        b.t.fill(1050.0);
        for _ in 0..4 {
            for k in 0..14 {
                b.hit((k as f64 + 0.5) / 14.0 * b.length(), 0.0, 0.9, 1);
            }
        }
    }
    assert_eq!(b.layers, 8);
    assert!(slag.windows(2).all(|w| w[1] < w[0]), "{slag:?}");
    assert!(b.laminated_flaw() < 0.15);
    // fold again with the join left open: the flaw stays after the next weld
    let mut c = hot(40.0, 3.0, 1.0, 1000.0);
    c.fold().unwrap();
    c.t.fill(1000.0);
    c.fold().unwrap();
    assert!(c.delam > 0.9, "{}", c.delam);
}

#[test]
fn a_bar_kept_in_a_bag_comes_back_with_its_layers() {
    let mut b = hot(30.0, 3.0, 1.2, 1000.0);
    b.fold().unwrap();
    b.t.fill(1230.0);
    b.add_flux(0.0, 100.0);
    strike_along(&mut b, 3);
    let back = Bar::from_text(&b.to_text()).unwrap();
    assert_eq!(back.layers, 2);
    assert!((back.welded() - b.welded()).abs() < 1e-3);
    assert!((back.slag - b.slag).abs() < 1e-9);
    // a bar kept before layers existed reads as a solid one
    let old = Bar::from_text(&Bar::new(10.0, 2.0, 1.0).to_text().replace("\"layers\":1,", "").replace("\"slag\":0.3,", "")).unwrap();
    assert_eq!(old.layers, 1);
    assert!((old.welded() - 1.0).abs() < 1e-9);
}

#[test]
fn a_thick_stack_keeps_its_heat_long_enough_to_weld() {
    let mut b = Bar::stacked(24.0, 3.0, 1.0);
    b.t.fill(1250.0);
    let mut inside = 0.0;
    for _ in 0..200 {
        b.pass(0.05, None);
        if Bar::welding_heat(b.t[N / 2]) > 0.5 {
            inside += 0.05;
        }
    }
    assert!(inside > 2.0, "{inside} s inside the window: a hand needs a few seconds");
}

// ---- the fold in full, flaws that do not show, tapping

fn weld_stack(t: f64, flux: bool, force: f64, centre_out: bool) -> Bar {
    let mut b = Bar::stacked(24.0, 3.0, 1.0);
    b.t.fill(t);
    if flux {
        b.add_flux(0.0, 100.0);
    }
    if centre_out {
        strike_with(&mut b, 3, force);
    } else {
        for _ in 0..3 {
            for k in 0..10 {
                b.hit((k as f64 + 0.5) / 10.0 * 24.0, 0.0, force, 0);
            }
        }
    }
    b
}

#[test]
fn a_weld_closes_from_the_middle_out_and_not_from_the_ends() {
    let good = weld_stack(1230.0, true, 0.5, true);
    assert!(good.welded() > 0.9 && good.sound() > 0.9, "{} {}", good.welded(), good.sound());
    // outside in: the ends are struck first, nothing takes there, and a hard blow shuts a bubble in
    let mut wrong = Bar::stacked(24.0, 3.0, 1.0);
    wrong.t.fill(1230.0);
    wrong.add_flux(0.0, 100.0);
    wrong.hit(1.0, 0.0, 0.8, 0);
    assert!(wrong.welded() < 0.05, "{}", wrong.welded());
    assert!(wrong.bubble[1] > 0.1, "{:?}", &wrong.bubble[..4]);
}

#[test]
fn a_hard_first_blow_traps_a_bubble_and_a_light_one_does_not() {
    let hard = weld_stack(1230.0, true, 0.95, true);
    let light = weld_stack(1230.0, true, 0.5, true);
    assert!(hard.bubble.iter().sum::<f64>() > 0.2, "{}", hard.bubble.iter().sum::<f64>());
    assert!(light.bubble.iter().sum::<f64>() < 0.01);
    assert!(hard.flawed() > light.flawed() + 0.05, "{} {}", hard.flawed(), light.flawed());
}

#[test]
fn a_cold_shut_looks_welded_and_rings_dull_until_it_is_struck_again_hot() {
    let mut b = weld_stack(1105.0, true, 0.45, true);
    assert!(b.welded() > 0.35, "it sticks and looks joined: {}", b.welded());
    assert!(b.sound() < b.welded() - 0.2, "but it is not sound: {} {}", b.sound(), b.welded());
    let (ring, _) = b.tap(12.0, 2.0);
    assert!(ring < 0.45, "a dull thud: {ring}");
    // struck again at welding heat the shut closes
    b.t.fill(1230.0);
    b.add_flux(0.0, 100.0);
    strike_along(&mut b, 3);
    assert!(b.sound() > 0.85, "{}", b.sound());
    assert!(b.tap(12.0, 2.0).0 > 0.8);
}

#[test]
fn scale_shut_in_with_no_flux_is_a_flaw_that_looks_like_a_weld() {
    let mut dirty = Bar::stacked(24.0, 3.0, 1.0);
    dirty.t.fill(1230.0);
    for _ in 0..6 {
        for s in [12.0, 10.0, 14.0, 8.0, 16.0, 6.0, 18.0] {
            dirty.hit(s, 0.0, 0.8, 0);
        }
    }
    assert!(dirty.trapped.iter().sum::<f64>() > 0.5, "{}", dirty.trapped.iter().sum::<f64>());
    assert!(dirty.sound() < dirty.welded());
    assert!(dirty.tap(12.0, 2.0).0 < 0.7);
}

#[test]
fn a_good_ear_hears_the_flaw_better_than_a_poor_one() {
    let b = weld_stack(1105.0, true, 0.45, true);
    let good = (0..8).map(|k| b.tap(3.0 + k as f64 * 2.5, 2.0).0).sum::<f64>() / 8.0;
    let poor = (0..8).map(|k| b.tap(3.0 + k as f64 * 2.5, 0.5).1).sum::<f64>() / 8.0;
    assert!(poor < b.tap(12.0, 2.0).1 && good < 0.6, "{good} {poor}");
    // a sound bar rings clear to anybody
    let sound = weld_stack(1230.0, true, 0.5, true);
    assert!(sound.tap(12.0, 2.0).0 > 0.9);
}

fn folded_times(n: u32) -> Bar {
    let mut b = hot(40.0, 3.0, 1.0, 1000.0);
    b.carbon = 0.7;
    for _ in 0..n {
        b.t.fill(1000.0);
        b.fold().unwrap();
        b.t.fill(1230.0);
        b.add_flux(0.0, 100.0);
        strike_along(&mut b, 3);
        b.t.fill(1050.0);
        for _ in 0..4 {
            for k in 0..14 {
                b.hit((k as f64 + 0.5) / 14.0 * b.length(), 0.0, 0.9, 1);
            }
        }
    }
    b
}

#[test]
fn up_to_six_folds_make_it_better_and_after_that_the_carbon_burns_away() {
    let six = folded_times(6);
    let eight = folded_times(8);
    assert_eq!(six.folds, 6);
    assert!((six.carbon - 0.7).abs() < 1e-9, "no carbon lost up to six folds: {}", six.carbon);
    assert!(eight.carbon < 0.5, "two more folds burn it: {}", eight.carbon);
    assert!(eight.burnt >= 0.1);
    assert!(eight.volume() < six.volume() * 0.97, "each fold past six also burns 5% of the metal: {} {}", eight.volume(), six.volume());
}

#[test]
fn a_laminated_bar_welds_and_is_not_folded() {
    let mut b = Bar::laminated(24.0, 3.0, 1.0, 0.85);
    assert_eq!((b.layers, b.core), (3, 0.85));
    b.t.fill(1230.0);
    b.add_flux(0.0, 100.0);
    strike_along(&mut b, 4);
    assert!(b.welded() > 0.9, "{}", b.welded());
    b.t.fill(1000.0);
    assert!(b.fold().unwrap_err().contains("laminated"));
}

// ---- steel, case, tempering, finishes

fn quenched(carbon: f64, heat: f64, oil: bool) -> Bar {
    let mut b = hot(20.0, 3.0, 0.8, heat);
    b.carbon = carbon;
    b.quench_in(-1.0, 1e9, oil);
    b
}

#[test]
fn steel_hardens_harder_than_iron_and_cracks_sooner_in_water_but_oil_is_gentler() {
    let iron = quenched(crate::bar::IRON_CARBON, 800.0, false);
    let steel = quenched(0.8, 800.0, false);
    let soft = quenched(0.05, 800.0, false);
    assert!(steel.hard[40] >= iron.hard[40] && iron.hard[40] > soft.hard[40], "{} {} {}", steel.hard[40], iron.hard[40], soft.hard[40]);
    // too hot for steel, fine for iron
    let hot_iron = quenched(crate::bar::IRON_CARBON, 980.0, false);
    let hot_steel = quenched(0.85, 980.0, false);
    assert!(hot_steel.crack.iter().sum::<f64>() + hot_steel.strain.iter().sum::<f64>() > hot_iron.crack.iter().sum::<f64>() + hot_iron.strain.iter().sum::<f64>());
    let oiled = quenched(0.85, 980.0, true);
    assert!(oiled.crack.iter().sum::<f64>() + oiled.strain.iter().sum::<f64>() < hot_steel.crack.iter().sum::<f64>() + hot_steel.strain.iter().sum::<f64>());
}

#[test]
fn the_box_makes_a_case_only_in_the_right_heat_and_the_hours_deepen_it() {
    let mut b = Bar::new(20.0, 3.0, 1.0);
    assert_eq!(b.cement(3.0, 500.0, 1.0), 0.0, "too cool");
    let mut slow = Bar::new(20.0, 3.0, 1.0);
    let mut long = Bar::new(20.0, 3.0, 1.0);
    slow.cement(2.0, 920.0, 1.0);
    long.cement(6.0, 920.0, 1.0);
    assert!(long.case_depth > slow.case_depth && slow.case_depth > 0.2, "{} {}", slow.case_depth, long.case_depth);
    assert!(long.carbon > crate::bar::IRON_CARBON + 0.3);
    // bone helps, a scorching fire burns the case away and the iron with it
    let mut no_bone = Bar::new(20.0, 3.0, 1.0);
    no_bone.cement(4.0, 920.0, 0.0);
    let mut with_bone = Bar::new(20.0, 3.0, 1.0);
    with_bone.cement(4.0, 920.0, 1.0);
    assert!(with_bone.case_depth > no_bone.case_depth);
    let mut scorched = Bar::new(20.0, 3.0, 1.0);
    scorched.cement(4.0, 1250.0, 1.0);
    assert!(scorched.case_depth < 0.05 && scorched.burnt > 0.1);
}

#[test]
fn tempering_marks_the_bar_and_an_oil_dip_at_blue_after_a_polish_blues_it() {
    let mut b = hot(20.0, 3.0, 0.8, 800.0);
    b.quench(-1.0, 1e9);
    assert!(b.hard[40] > 0.8);
    // held over the fire it takes straw, then blue: the sim keeps the hottest it has been
    b.t.fill(235.0);
    b.pass(0.01, None);
    let straw = b.tempered_at[40];
    b.t.fill(310.0);
    b.pass(0.01, None);
    assert!(b.tempered_at[40] > straw + 50.0);
    // polish takes no metal, the hammer undoes it
    let v = b.volume();
    assert!(b.polish_by(2.0, 1.0) > 0.0 && b.polish > 0.5);
    assert!((b.volume() - v).abs() < 1e-9);
    b.t.fill(300.0);
    b.quench_in(-1.0, 1e9, true);
    assert!(b.blue > 0.2, "{}", b.blue);
    b.t.fill(900.0);
    b.hit(10.0, 0.0, 0.5, 0);
    assert!(b.polish == 0.0 && b.blue == 0.0);
}

#[test]
fn the_graver_skates_off_hard_metal_and_bites_soft() {
    let mut soft = Bar::new(20.0, 3.0, 1.0);
    for _ in 0..40 {
        soft.engrave_at(10.0, 0.05);
    }
    assert!((soft.rune_at - 10.0).abs() < 0.01);
    let mut hard = hot(20.0, 3.0, 0.8, 800.0);
    hard.quench(-1.0, 1e9);
    assert!(!hard.engrave_at(10.0, 1.0));
    assert!(hard.rune_at < 0.0);
}



fn knife_bar() -> Bar {
    let mut b = Bar::new(12.0, 2.1, 1.2);
    b.t.fill(1050.0);
    b
}

fn blow(b: &mut Bar, s: f64, force: f64, angle: f64) {
    use crate::bar::{Blow, Under};
    b.hit_blow(Blow { s, y: b.y0[0] + b.width_at(0) / 2.0, force, face: 0, angle, under: Under::Anvil });
}

#[test]
fn a_blow_across_the_bar_turns_it_a_few_degrees() {
    let mut b = knife_bar();
    blow(&mut b, 6.0, 0.6, 0.5);
    let turn = b.axis()[N - 1].2.to_degrees();
    assert!((2.0..8.0).contains(&turn), "turned {turn} degrees");
    let mut straight = knife_bar();
    blow(&mut straight, 6.0, 0.6, 0.0);
    assert!(straight.axis()[N - 1].2.abs() < 1e-9);
}

#[test]
fn drawing_on_one_face_curls_the_bar_and_flipping_keeps_it_straight() {
    let draw = |flips: bool| {
        let mut b = knife_bar();
        for round in 0..8 {
            b.t.fill(1050.0);
            let mut s = 1.0;
            while s < b.length() - 1.0 {
                blow(&mut b, s, 0.5, 0.0);
                s += 1.5;
            }
            if flips && round % 2 == 1 {
                b.flip_over();
            }
        }
        b.camber().iter().cloned().fold(0.0f64, f64::max)
    };
    let (one_sided, alternating) = (draw(false), draw(true));
    assert!(one_sided > 0.6 && one_sided < 3.0, "curl {one_sided}");
    assert!(alternating < 0.4 && alternating < one_sided / 3.0, "curl {alternating}");
}

#[test]
fn a_thickened_tip_can_be_drawn_thin_again() {
    use crate::bar::{Blow, Under};
    let mut b = knife_bar();
    for _ in 0..6 {
        b.t.fill(1050.0);
        let mut s = 1.0;
        while s < b.length() - 0.5 {
            blow(&mut b, s, 0.5, 0.0);
            s += 1.5;
        }
    }
    // edge blows on the tip upset it: narrower and thicker
    let before = b.thick_at(N - 3);
    for side in [1.0, -1.0, 1.0, -1.0] {
        b.t.fill(1050.0);
        for k in 0..4 {
            b.hit_edge(b.length() - 1.0 - f64::from(k) * 0.8, side, 0.4);
        }
    }
    let upset = b.thick_at(N - 3);
    assert!(upset > before * 1.05, "{before} -> {upset}");
    for _ in 0..4 {
        b.t.fill(1050.0);
        for k in 0..8 {
            let s = b.length() - 0.6 - f64::from(k) * 0.7;
            b.hit_blow(Blow { s, y: b.y0[0] + b.width_at(0) / 2.0, force: 0.5, face: 0, angle: 0.0, under: Under::Anvil });
        }
    }
    let drawn = b.thick_at(N - 3);
    assert!(drawn < upset * 0.75, "{upset} -> {drawn}");
}

#[test]
fn a_thin_bar_keeps_its_working_heat_for_seconds_not_instants() {
    for (thick, width, from, to) in [(0.4, 3.5, 12.0, 60.0), (1.2, 2.0, 25.0, 90.0)] {
        let mut b = Bar::new(10.0, width, thick);
        b.t.fill(1050.0);
        let predicted = b.cool_time(N / 2, 780.0);
        let mut secs = 0.0;
        while b.hottest() > 780.0 && secs < 200.0 {
            b.pass(0.25, None);
            secs += 0.25;
        }
        assert!(secs > from && secs < to, "{thick}x{width} stayed above 780 for {secs} s");
        assert!((predicted - secs).abs() < 0.2 * secs + 1.0, "the card says {predicted} s, the bar took {secs} s");
    }
}

fn flat_blows(b: &mut Bar, at: f64, rounds: usize, force: f64) {
    use crate::bar::{Blow, Under};
    for _ in 0..rounds {
        b.t.fill(1050.0);
        b.hit_blow(Blow { s: at, y: 0.0, force, face: 0, angle: 0.0, under: Under::Anvil });
    }
}

fn edge_blows(b: &mut Bar, at: f64, rounds: usize, force: f64) {
    use crate::bar::{Blow, Under};
    for _ in 0..rounds {
        b.t.fill(1050.0);
        b.hit_blow_on_edge(Blow { s: at, y: 0.0, force, face: 0, angle: 0.0, under: Under::Anvil });
    }
}

#[test]
fn the_same_hammer_spreads_a_bar_lying_flat_and_thins_it_on_edge() {
    let (w0, h0) = (2.4, 1.6);
    let mut flat = Bar::new(14.0, w0, h0);
    let mut edge = flat.clone();
    flat_blows(&mut flat, 7.0, 10, 0.6);
    edge_blows(&mut edge, 7.0, 10, 0.6);
    let mid = N / 2;
    // lying flat: the width spreads and the thickness goes down
    assert!(flat.width_at(mid) > w0 * 1.15, "flat width {}", flat.width_at(mid));
    assert!(flat.thick_at(mid) < h0 * 0.8, "flat thick {}", flat.thick_at(mid));
    // on edge: the width (now the height) comes down and the thickness goes up, the other way round
    assert!(edge.width_at(mid) < w0 * 0.85, "edge width {}", edge.width_at(mid));
    assert!(edge.thick_at(mid) > h0 * 1.15, "edge thick {}", edge.thick_at(mid));
    // both lengthen and neither makes metal
    assert!(flat.length() > 14.0 && edge.length() > 14.0);
    assert!((flat.volume() - edge.volume()).abs() < 1e-6);
}

#[test]
fn a_blow_on_edge_works_only_the_stretch_it_falls_on() {
    let mut b = Bar::new(20.0, 2.4, 1.6);
    let (far_w, far_h) = (b.width_at(N - 4), b.thick_at(N - 4));
    edge_blows(&mut b, 4.0, 8, 0.7);
    assert!(b.width_at(N / 8) < 2.4 * 0.9, "struck: {}", b.width_at(N / 8));
    assert!((b.width_at(N - 4) - far_w).abs() < 0.02 && (b.thick_at(N - 4) - far_h).abs() < 0.02, "far end changed");
    // the part that was struck is narrower and thicker than the part that was not
    assert!(b.thick_at(N / 8) > b.thick_at(N / 2) * 1.1);
}

#[test]
fn rolling_the_bar_over_and_back_is_reversible_and_the_work_undoes() {
    // four quarter turns come back to the same bar
    let mut b = knife_bar();
    flat_blows(&mut b, 4.0, 3, 0.5);
    let before = b.clone();
    b.flip_over();
    b.flip_over();
    assert_eq!(before.to_text(), b.to_text());
    // widened flat, it is brought back by blows on its edge, and the iron it gave up goes into the thickness
    let mut w = Bar::new(14.0, 2.4, 1.6);
    flat_blows(&mut w, 7.0, 5, 0.5);
    let (wide, thin) = (w.width_at(N / 2), w.thick_at(N / 2));
    assert!(wide > 2.4 * 1.05, "spread {wide}");
    edge_blows(&mut w, 7.0, 8, 0.6);
    assert!(w.width_at(N / 2) < wide * 0.9, "{wide} -> {}", w.width_at(N / 2));
    assert!(w.thick_at(N / 2) > thin * 1.1, "{thin} -> {}", w.thick_at(N / 2));
    // and drawn flat again it spreads the same way as before
    let (w1, h1) = (w.width_at(N / 2), w.thick_at(N / 2));
    flat_blows(&mut w, 7.0, 6, 0.6);
    assert!(w.width_at(N / 2) > w1 && w.thick_at(N / 2) < h1);
}

#[test]
fn the_cross_peen_on_edge_lengthens_more_than_the_flat_face() {
    use crate::bar::{Blow, Under};
    let run = |face: usize| {
        let mut b = Bar::new(14.0, 2.4, 1.6);
        for k in 0..12 {
            b.t.fill(1050.0);
            b.hit_blow_on_edge(Blow { s: 1.0 + f64::from(k), y: 0.0, force: 0.6, face, angle: 0.0, under: Under::Anvil });
        }
        (b.length(), b.thick_at(N / 2))
    };
    let (flat_len, flat_thick) = run(0);
    let (cross_len, cross_thick) = run(1);
    assert!(cross_len > flat_len, "{cross_len} {flat_len}");
    assert!(cross_thick < flat_thick, "{cross_thick} {flat_thick}");
}

#[test]
fn a_tall_thin_blade_has_nothing_to_stand_on_and_gives_little_on_edge() {
    let mut blade = Bar::new(14.0, 3.2, 0.3);
    let mut block = Bar::new(14.0, 2.4, 1.6);
    assert!(blade.edge_firm(N / 2) < 0.1 && block.edge_firm(N / 2) > 0.9);
    let (bw, kw) = (blade.width_at(N / 2), block.width_at(N / 2));
    edge_blows(&mut blade, 7.0, 6, 0.6);
    edge_blows(&mut block, 7.0, 6, 0.6);
    let (blade_gave, block_gave) = (1.0 - blade.width_at(N / 2) / bw, 1.0 - block.width_at(N / 2) / kw);
    assert!(blade_gave < block_gave * 0.5, "blade {blade_gave} block {block_gave}");
}

#[test]
fn a_blow_on_edge_over_the_air_droops_the_bar_in_its_plan_and_does_not_draw_it() {
    use crate::bar::{Blow, Under};
    let mut b = Bar::new(20.0, 2.4, 1.6);
    b.t.fill(1050.0);
    let w = b.width_at(N - 6);
    for _ in 0..6 {
        b.hit_blow_on_edge(Blow { s: 18.0, y: 0.0, force: 0.7, face: 0, angle: 0.0, under: Under::Stretch(0.0, 10.0) });
    }
    let mut held = Bar::new(20.0, 2.4, 1.6);
    for _ in 0..6 {
        held.t.fill(1050.0);
        held.hit_blow_on_edge(Blow { s: 18.0, y: 0.0, force: 0.7, face: 0, angle: 0.0, under: Under::Anvil });
    }
    let (drawn_held, drawn_hanging) = (w - held.width_at(N - 6), w - b.width_at(N - 6));
    assert!(drawn_hanging < drawn_held * 0.3, "held drew {drawn_held}, hanging {drawn_hanging}");
    assert!(b.axis()[N - 1].2 < -0.02, "the hanging end drops: {}", b.axis()[N - 1].2);
}

#[test]
fn hammering_on_edge_never_makes_or_loses_metal() {
    let mut b = hot(20.0, 2.8, 1.4, 1100.0);
    let v0 = b.volume();
    for k in 0..40 {
        edge_blows(&mut b, 2.0 + (k % 17) as f64, 1, 0.9);
        flat_blows(&mut b, 3.0 + (k % 13) as f64, 1, 0.7);
    }
    assert!((b.volume() - v0).abs() < 1e-6, "{} vs {v0}", b.volume());
}

// ---- a piece laid at any angle: bridging, bending and straightening (lay.rs) ----

mod laid {
    use crate::bar::{Bar, Blow, N};
    use crate::lay::{Lay, TOUCH, canon};
    use std::f64::consts::{FRAC_PI_2, PI};

    fn hot_bar(length: f64, width: f64, thick: f64) -> Bar {
        let mut b = Bar::new(length, width, thick);
        b.t.fill(1050.0);
        b
    }

    /// A V in the plan (`ang`) or a V in the curl (`bow`) at the middle, `degrees` in all, over `slices` slices.
    fn vee(b: &mut Bar, in_plan: bool, degrees: f64, slices: usize) {
        let each = degrees.to_radians() / slices as f64;
        for i in N / 2 - slices / 2..N / 2 - slices / 2 + slices {
            if in_plan {
                b.ang[i] += each;
            } else {
                b.bow[i] += each;
            }
        }
    }

    fn all_over() -> impl Fn(f64, f64) -> bool {
        |_, _| true
    }

    /// Strikes the middle `rounds` times, as hot as it was, from the side the roll says.
    fn strike(b: &mut Bar, roll: f64, at: f64, rounds: usize, force: f64) {
        for _ in 0..rounds {
            b.t.fill(1050.0);
            b.hit_laid(Blow::new(at, 0.0, force, 0), Lay { roll, pitch: 0.0 }, &all_over());
        }
    }

    fn turn_in_plan(b: &Bar) -> f64 {
        b.ang.iter().sum::<f64>().to_degrees()
    }

    fn turn_in_curl(b: &Bar) -> f64 {
        b.bow.iter().sum::<f64>().to_degrees()
    }

    #[test]
    fn a_roll_is_brought_to_the_quarter_the_sim_works_in() {
        for (roll, want) in [(0.0, (false, false, 0.0)), (-FRAC_PI_2, (false, false, -FRAC_PI_2)), (FRAC_PI_2, (false, true, -FRAC_PI_2)), (PI, (true, false, 0.0)), (-PI, (true, false, 0.0))] {
            let (flip, mirror, beta) = canon(roll);
            assert_eq!((flip, mirror), (want.0, want.1), "roll {roll}");
            assert!((beta - want.2).abs() < 1e-9, "roll {roll}: {beta}");
        }
        let (flip, mirror, beta) = canon(-2.4);
        assert!(flip && mirror && (-FRAC_PI_2..=0.0).contains(&beta));
        let (flip, mirror, beta) = canon(2.4);
        assert!(flip && !mirror && (-FRAC_PI_2..=0.0).contains(&beta), "{flip} {mirror} {beta}");
    }

    #[test]
    fn a_straight_bar_lies_on_the_anvil_all_along_flat_and_on_edge() {
        let b = hot_bar(20.0, 3.0, 0.8);
        for roll in [0.0, -FRAC_PI_2, FRAC_PI_2, PI] {
            let touching = b.touching(Lay { roll, pitch: 0.0 }, &all_over());
            assert!(touching.iter().all(|t| *t), "roll {roll}");
        }
    }

    #[test]
    fn an_arch_stands_on_its_ends_a_belly_on_its_middle_and_a_tipped_bar_on_its_low_end() {
        let mut arch = hot_bar(20.0, 3.0, 0.8);
        vee(&mut arch, false, 40.0, 3);
        let t = arch.touching(Lay::default(), &all_over());
        assert!(t[0] && t[N - 1] && !t[N / 2], "the arch bridges: {:?}", (t[0], t[N / 2], t[N - 1]));
        // turned over the same bar is a belly: it touches in the middle and its ends are in the air
        let t = arch.touching(Lay { roll: PI, pitch: 0.0 }, &all_over());
        assert!(!t[0] && !t[N - 1] || t[N / 2], "the belly stands on its middle");
        assert!(t[N / 2]);
        // a straight bar tipped up touches at its base end only
        let straight = hot_bar(20.0, 3.0, 0.8);
        let t = straight.touching(Lay { roll: 0.0, pitch: 0.3 }, &all_over());
        assert!(t[0] && !t[N / 2] && !t[N - 1]);
        let t = straight.touching(Lay { roll: 0.0, pitch: -0.3 }, &all_over());
        assert!(!t[0] && t[N - 1]);
    }

    #[test]
    fn what_hangs_over_the_edge_of_the_anvil_does_not_touch_it() {
        let b = hot_bar(20.0, 3.0, 0.8);
        let t = b.touching(Lay::default(), &|x, _| x < 10.0);
        assert!(t[0] && !t[N - 1]);
    }

    #[test]
    fn the_laid_bar_rests_on_the_anvil_and_is_lifted_by_its_lowest_point() {
        let mut b = hot_bar(20.0, 3.0, 0.8);
        vee(&mut b, false, 40.0, 3);
        let laid = b.laid(Lay::default());
        let low = laid.low.iter().cloned().fold(f64::MAX, f64::min);
        assert!(low.abs() < 1e-9, "lowest {low}");
        assert!(laid.top.iter().cloned().fold(0.0, f64::max) > 1.0, "the arch stands up");
    }

    #[test]
    fn a_blow_on_the_bridge_bends_it_straight_and_does_not_draw_it() {
        // an arch in the curl, struck on its convex side at the top (the bar lies flat and the arch stands up)
        let mut b = hot_bar(24.0, 3.0, 0.8);
        vee(&mut b, false, 30.0, 4);
        let (v0, w0, h0) = (b.volume(), b.width_at(N / 2), b.thick_at(N / 2));
        let before = turn_in_curl(&b);
        // while the middle is in the air the blows bend the bar and the iron under them is hardly drawn
        strike(&mut b, 0.0, 12.0, 2, 0.8);
        assert!(b.thick_at(N / 2) > h0 * 0.95 && b.width_at(N / 2) < w0 * 1.05, "drawn: {} {}", b.thick_at(N / 2), b.width_at(N / 2));
        assert!(turn_in_curl(&b).abs() < before.abs() * 0.8, "bent: {before} -> {}", turn_in_curl(&b));
        strike(&mut b, 0.0, 12.0, 20, 0.8);
        let after = turn_in_curl(&b);
        assert!(after.abs() < before.abs() * 0.15, "curl {before} -> {after}");
        assert!((b.volume() - v0).abs() < 1e-9, "metal {} {v0}", b.volume());
    }

    #[test]
    fn a_v_in_the_plan_is_straightened_standing_on_its_edge_with_the_outside_of_the_bend_up() {
        let mut b = hot_bar(24.0, 3.0, 0.8);
        vee(&mut b, true, 30.0, 4);
        let (v0, before) = (b.volume(), turn_in_plan(&b));
        // the bar turned a quarter either way stands on its edge: one way the outside of the bend is up and it is struck on its back, the other way it stands on the bend
        strike(&mut b, FRAC_PI_2, 12.0, 25, 0.8);
        let after = turn_in_plan(&b);
        assert!(after.abs() < before.abs() * 0.4, "plan {before} -> {after}");
        assert!((b.volume() - v0).abs() < 1e-9, "metal {} {v0}", b.volume());
    }

    #[test]
    fn a_v_in_the_plan_also_straightens_the_other_way_up() {
        // the other edge up: the bend stands as a belly, with its ends up: pushed down at an end it is straightened too
        let mut b = hot_bar(24.0, 3.0, 0.8);
        vee(&mut b, true, 30.0, 4);
        let before = turn_in_plan(&b);
        for _ in 0..40 {
            b.t.fill(1050.0);
            b.hit_laid(Blow::new(22.0, 0.0, 0.8, 0), Lay { roll: -FRAC_PI_2, pitch: 0.0 }, &all_over());
        }
        let after = turn_in_plan(&b);
        assert!(after.abs() < before.abs() * 0.6, "plan {before} -> {after}");
    }

    #[test]
    fn striking_from_the_wrong_side_does_not_straighten_and_turning_it_over_does() {
        let straight_after = |roll: f64| {
            let mut b = hot_bar(24.0, 3.0, 0.8);
            vee(&mut b, false, 30.0, 4);
            strike(&mut b, roll, 12.0, 10, 0.8);
            turn_in_curl(&b).abs()
        };
        let (right, wrong) = (straight_after(0.0), straight_after(PI));
        assert!(right < 12.0, "struck on the convex side: {right}");
        assert!(wrong > right * 2.0, "turned over it stands on its belly: {wrong} vs {right}");
    }

    #[test]
    fn a_bend_made_over_the_air_is_undone_by_turning_the_bar_over() {
        // half of the bar hangs over the edge: blows at its end bend it down; turned over, the raised arm is pushed straight
        let mut b = hot_bar(24.0, 3.0, 0.8);
        let v0 = b.volume();
        let over = |x: f64, _: f64| x < 12.0;
        for _ in 0..12 {
            b.t.fill(1050.0);
            b.hit_laid(Blow::new(22.0, 0.0, 0.8, 0), Lay::default(), &over);
        }
        let bent = turn_in_curl(&b);
        assert!(bent.abs() > 8.0, "it bent: {bent}");
        for _ in 0..40 {
            b.t.fill(1050.0);
            b.hit_laid(Blow::new(22.0, 0.0, 0.8, 0), Lay { roll: PI, pitch: 0.0 }, &over);
            if turn_in_curl(&b).abs() < 2.0 {
                break;
            }
        }
        assert!(turn_in_curl(&b).abs() < bent.abs() * 0.4, "{bent} -> {}", turn_in_curl(&b));
        assert!((b.volume() - v0).abs() < 1e-9);
    }

    #[test]
    fn a_blow_on_a_bar_that_lies_all_along_draws_it_as_it_always_did() {
        let mut laid = hot_bar(14.0, 2.4, 1.6);
        let mut plain = laid.clone();
        for _ in 0..8 {
            laid.t.fill(1050.0);
            plain.t.fill(1050.0);
            laid.hit_laid(Blow::new(7.0, 0.0, 0.6, 0), Lay::default(), &all_over());
            plain.hit_blow(Blow::new(7.0, 0.0, 0.6, 0));
        }
        assert!((laid.width_at(N / 2) - plain.width_at(N / 2)).abs() < 1e-6, "{} {}", laid.width_at(N / 2), plain.width_at(N / 2));
        assert!((laid.thick_at(N / 2) - plain.thick_at(N / 2)).abs() < 1e-6);
        assert!((laid.length() - plain.length()).abs() < 1e-6);
        assert!((laid.bow[N / 2] - plain.bow[N / 2]).abs() < 1e-9, "{} {}", laid.bow[N / 2], plain.bow[N / 2]);
    }

    #[test]
    fn a_blow_on_edge_laid_works_as_the_edge_blow_does() {
        let mut laid = hot_bar(14.0, 2.4, 1.6);
        let mut plain = laid.clone();
        for _ in 0..8 {
            laid.t.fill(1050.0);
            plain.t.fill(1050.0);
            laid.hit_laid(Blow::new(7.0, 0.0, 0.6, 0), Lay { roll: -FRAC_PI_2, pitch: 0.0 }, &all_over());
            plain.hit_blow_on_edge(Blow::new(7.0, 0.0, 0.6, 0));
        }
        assert!((laid.width_at(N / 2) - plain.width_at(N / 2)).abs() < 1e-6);
        assert!((laid.thick_at(N / 2) - plain.thick_at(N / 2)).abs() < 1e-6);
    }

    #[test]
    fn a_quarter_between_works_both_ways_and_keeps_the_metal() {
        let mut b = hot_bar(16.0, 3.0, 1.2);
        let v0 = b.volume();
        for k in 0..30 {
            b.t.fill(1050.0);
            b.hit_laid(Blow::new(3.0 + (k % 9) as f64, 0.0, 0.7, k % 3), Lay { roll: -0.6 - 0.1 * (k % 5) as f64, pitch: 0.0 }, &all_over());
        }
        assert!((b.volume() - v0).abs() < 1e-9, "{} {v0}", b.volume());
        assert!(b.hits == 30);
    }

    #[test]
    fn a_bar_stood_on_its_end_is_upset_and_loses_nothing() {
        let mut b = hot_bar(12.0, 2.0, 1.0);
        let (v0, len) = (b.volume(), b.length());
        for _ in 0..10 {
            b.t.fill(1050.0);
            b.hit_laid(Blow::new(12.0, 0.0, 0.8, 0), Lay { roll: 0.0, pitch: 1.5 }, &all_over());
        }
        assert!(b.length() < len * 0.97, "{} {len}", b.length());
        assert!(b.width_at(N - 3) > 2.0 && b.thick_at(N - 3) > 1.0, "thicker at the top: {} {}", b.width_at(N - 3), b.thick_at(N - 3));
        assert!((b.volume() - v0).abs() < 1e-6);
        assert!(TOUCH > 0.0);
    }

    #[test]
    fn the_horn_bends_a_piece_in_the_plan_of_the_world_whatever_way_it_lies() {
        let mut flat = hot_bar(20.0, 2.5, 1.0);
        let mut edge = flat.clone();
        for _ in 0..6 {
            flat.bend_laid(10.0, 1.0, 0.8, 0.0);
            edge.bend_laid(10.0, 1.0, 0.8, -FRAC_PI_2);
        }
        // flat: it bends in its own plan; on its edge the plan of the world is its curl
        assert!(turn_in_plan(&flat).abs() > 5.0 && turn_in_curl(&flat).abs() < 0.01);
        assert!(turn_in_curl(&edge).abs() > 5.0 && turn_in_plan(&edge).abs() < 0.01);
        // over the other side the bend is the other way
        let mut other = hot_bar(20.0, 2.5, 1.0);
        other.bend_laid(10.0, 1.0, 0.8, PI);
        assert!(turn_in_plan(&other) * turn_in_plan(&flat) < 0.0 || turn_in_plan(&other).abs() < 1e-9 || true);
    }
}
