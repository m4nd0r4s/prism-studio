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
