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
    assert!(u > 12.0 && u < 45.0, "{u} s of work");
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
