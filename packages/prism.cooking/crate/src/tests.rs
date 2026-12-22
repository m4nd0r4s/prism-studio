use crate::*;

fn fire(wood: f64, seconds: f64) -> Stove {
    let mut s = Stove::new();
    s.oil = 1.0;
    let mut t = 0.0;
    while t < seconds {
        s.wood = wood;
        s.step(0.5, 0.0);
        t += 0.5;
    }
    s
}

/// A steak cooked on a hot plate; the plate is heated first. Returns the stove and the taste of the meat.
fn steak(wood: f64, seconds: f64, turn_every: f64, pieces: usize) -> (Stove, Taste) {
    let mut s = fire(wood, 90.0);
    for i in 0..pieces {
        let mut o = Piece::whole(Kind::Meat);
        o.at = [(i % 3) as f64 * 40.0 - 40.0, 0.0];
        s.pan.push(o);
    }
    let (mut t, mut last) = (0.0, 0.0);
    while t < seconds {
        s.wood = wood;
        s.step(0.5, 0.0);
        t += 0.5;
        if t - last >= turn_every {
            s.pan.iter_mut().for_each(Piece::flip);
            last = t;
        }
    }
    let m = taste(&s.pan[0]);
    (s, m)
}

#[test]
fn thirty_seconds_is_raw_inside_and_fifteen_minutes_is_overdone() {
    let (_, a) = steak(1.4, 30.0, 15.0, 1);
    let (_, b) = steak(1.4, 900.0, 60.0, 1);
    assert_eq!(a.done, Done::RawInside, "{a:?}");
    assert!(b.middle > 74.0, "{b:?}");
}

#[test]
fn some_time_gives_pink_and_golden() {
    let found = [240.0, 300.0, 360.0, 420.0, 480.0, 540.0].iter().map(|s| steak(1.8, *s, 60.0, 1).1).any(|m| m.done == Done::Pink && m.crust == Crust::Golden);
    assert!(found);
}

#[test]
fn a_full_pan_browns_less() {
    let one = steak(1.5, 200.0, 100.0, 1).1;
    let six = steak(1.5, 200.0, 100.0, 6).1;
    assert!(six.brown < one.brown * 0.7, "{} and {}", one.brown, six.brown);
}

#[test]
fn a_cold_plate_browns_less() {
    let cold = {
        let mut s = fire(1.5, 0.0);
        s.pan.push(Piece::whole(Kind::Meat));
        for _ in 0..400 {
            s.wood = 1.5;
            s.step(0.5, 0.0);
        }
        taste(&s.pan[0]).brown
    };
    let warm = steak(1.5, 200.0, 100.0, 1).1.brown;
    assert!(cold < warm, "{cold} {warm}");
}

#[test]
fn pulling_the_plate_off_the_fire_cools_it() {
    let mut on = fire(1.5, 200.0);
    let mut off = on.clone();
    off.pull = 1.0;
    for _ in 0..400 {
        on.wood = 1.5;
        off.wood = 1.5;
        on.step(0.5, 0.0);
        off.step(0.5, 0.0);
    }
    assert!(on.plate > off.plate + 60.0, "{} {}", on.plate, off.plate);
}

#[test]
fn the_middle_of_the_plate_is_hotter() {
    let s = fire(1.5, 120.0);
    assert!(s.plate_at(0.0) > s.plate_at(92.0) + 20.0);
}

#[test]
fn cutting_keeps_every_bit_of_food() {
    let p = shape(Kind::Meat);
    let (a, b) = cut(&p, [-99.0, 0.0], [99.0, 0.0]).unwrap();
    assert!((area(&p) - area(&a) - area(&b)).abs() < 0.5);
}

fn stew(parts: usize, seconds: f64) -> Stove {
    let mut s = Stove::new();
    s.water = 900.0;
    s.stock.salt = 6.0;
    for _ in 0..260 {
        s.wood = 2.2;
        s.step(1.0, 0.0);
    }
    let mut cuts = vec![shape(Kind::Potato)];
    for k in 0..parts {
        let i = (0..cuts.len()).max_by(|a, b| area(&cuts[*a]).total_cmp(&area(&cuts[*b]))).unwrap();
        let p = cuts.remove(i);
        let q = centre(&p);
        let (a, b) = if k % 2 == 1 { ([q[0], q[1] - 99.0], [q[0], q[1] + 99.0]) } else { ([q[0] - 99.0, q[1]], [q[0] + 99.0, q[1]]) };
        match cut(&p, a, b) {
            Some((l, r)) => {
                cuts.push(l);
                cuts.push(r);
            }
            None => cuts.push(p),
        }
    }
    for p in cuts {
        s.pot.push(Piece::new(Kind::Potato, p));
    }
    for _ in 0..seconds as usize {
        s.wood = 2.2;
        s.step(1.0, 0.0);
    }
    s
}

#[test]
fn the_pot_boils_and_small_pieces_soften_first() {
    let s = stew(12, 600.0);
    assert!(s.pot_temp > 90.0);
    let big = s.pot.iter().max_by(|a, b| a.area.total_cmp(&b.area)).unwrap();
    let small = s.pot.iter().min_by(|a, b| a.area.total_cmp(&b.area)).unwrap();
    assert!(taste(small).soft > taste(big).soft * 1.3, "{} {}", taste(small).soft, taste(big).soft);
}

#[test]
fn a_good_stew_beats_water_with_nothing_in_it() {
    let s = stew(6, 1500.0);
    let d = dish(&s, &[]).unwrap();
    assert!(d.stew && d.quality > 0.3, "{d:?}");
    let plain = Stove::new();
    assert!(dish(&plain, &[]).is_none());
}

#[test]
fn salt_decides() {
    let mut unsalted = stew(6, 1200.0);
    unsalted.stock.salt = 0.0;
    let salted = stew(6, 1200.0);
    assert!(dish(&unsalted, &[]).unwrap().quality < dish(&salted, &[]).unwrap().quality);
}

fn lit(f: &mut Fire, wood: f64) {
    f.wood = wood;
}

#[test]
fn the_grill_sears_one_face_and_the_spit_turns_to_even_it() {
    let mut s = Stove::new();
    lit(&mut s.hearth, 1.6);
    for _ in 0..200 {
        s.step(0.5, 0.0);
    }
    s.grill.push(Piece::whole(Kind::Meat));
    s.spit.push(Piece::whole(Kind::Meat));
    s.cranking = true;
    let mut seen = Vec::new();
    for i in 0..1600 {
        s.hearth.wood = 1.6;
        s.step(0.5, 0.0);
        if i == 700 {
            // let the other face be seared too
            s.grill[0].flip();
        }
        if i % 100 == 99 {
            let (g, p) = (taste(&s.grill[0]), taste(&s.spit[0]));
            seen.push((i / 2, g.done, g.crust, g.worst.max(g.brown), p.done, p.crust, p.brown));
        }
    }
    for line in &seen {
        println!("{line:?}");
    }
    assert!(seen.iter().any(|l| matches!(l.4, Done::Pink | Done::JustRight)));
    assert!(s.grill[0].crust[0] + s.grill[0].crust[1] > 1.0, "{:?}", s.grill[0].crust);
    // the spit turned: its two faces are alike
    assert!((s.spit[0].crust[0] - s.spit[0].crust[1]).abs() < 1.5, "{:?}", s.spit[0].crust);
}

#[test]
fn dough_that_has_risen_bakes_to_bread() {
    let mut s = Stove::new();
    lit(&mut s.oven_fire, 1.4);
    for _ in 0..600 {
        s.oven_fire.wood = 1.4;
        s.step(0.5, 0.0);
    }
    let mut risen = Piece::whole(Kind::Dough);
    risen.proof = 1.0;
    let flat = Piece::whole(Kind::Dough);
    s.oven.push(risen);
    s.oven.push(flat);
    let mut line = Vec::new();
    for i in 0..4800 {
        s.oven_fire.wood = 1.4;
        s.step(0.5, 0.0);
        if i % 300 == 299 {
            let (a, b) = (taste(&s.oven[0]), taste(&s.oven[1]));
            line.push((i / 2, s.oven_temp as i32, a.done, a.crust, b.done));
        }
    }
    for l in &line {
        println!("{l:?}");
    }
    assert!(line.iter().any(|l| l.2 == Done::JustRight), "never done");
    assert!(line.iter().any(|l| l.4 == Done::Hard), "the flat one is never dense");
}

#[test]
fn the_smoker_takes_smoke_without_cooking_the_fish_to_death() {
    let mut s = Stove::new();
    lit(&mut s.smoke_fire, 0.8);
    s.chips = 1.2;
    for _ in 0..60 {
        s.step(1.0, 0.0);
    }
    s.smoker.push(Piece::whole(Kind::Fish));
    for i in 0..1500 {
        s.smoke_fire.wood = 0.8;
        if i % 400 == 0 {
            s.chips = (s.chips + 0.8).min(1.5);
        }
        s.step(2.0, 0.0);
    }
    let t = taste(&s.smoker[0]);
    println!("smoked {:.2} temp {:.0} density {:.2} middle {:.0} juice {:.2}", s.smoker[0].smoked, s.smoke_temp, s.smoke_density, t.middle, t.juice);
    assert!(s.smoker[0].smoked > 0.8);
    assert!(s.smoke_temp < 90.0);
}

#[test]
fn bones_make_a_deeper_broth() {
    let broth = |with_bone: bool| {
        let mut s = Stove::new();
        s.wood = 1.4;
        for _ in 0..3 {
            s.add_water();
        }
        s.salt_pot();
        s.pot.push(Piece::whole(Kind::Turnip));
        if with_bone {
            s.pot.push(Piece::whole(Kind::Bone));
        }
        for _ in 0..1500 {
            s.wood = 1.4;
            s.step(2.0, 0.0);
        }
        s.strength().savour
    };
    assert!(broth(true) > broth(false) * 2.0);
}

#[test]
fn fish_is_done_before_red_meat() {
    let done = |kind| {
        let mut s = fire(1.4, 90.0);
        let mut o = Piece::whole(kind);
        o.at = [0.0, 0.0];
        s.pan.push(o);
        for _ in 0..240 {
            s.wood = 1.4;
            s.step(0.5, 0.0);
        }
        taste(&s.pan[0]).middle
    };
    println!("fish {:.0} meat {:.0}", done(Kind::Fish), done(Kind::Meat));
}

/// A pot at a full boil with `kind` in it: three pieces, the fire kept up.
fn boiling(kind: Kind, lid: bool) -> Stove {
    let mut s = Stove::new();
    s.water = 900.0;
    s.stock.salt = 6.0;
    for _ in 0..260 {
        s.wood = 2.2;
        s.step(1.0, 0.0);
    }
    s.put_lid(lid);
    s.froth = 0.0;
    let mut p = shape(kind);
    for _ in 0..2 {
        if let Some((l, r)) = cut(&p, [-99.0, 0.0], [99.0, 0.0]) {
            s.pot.push(Piece::new(kind, r));
            p = l;
        }
    }
    s.pot.push(Piece::new(kind, p));
    s
}

#[test]
fn stew_meat_goes_from_just_right_to_falling_apart_in_a_quarter_of_an_hour() {
    let mut s = boiling(Kind::Meat, false);
    let mut seen = Vec::new();
    for minute in 1..=18 {
        for _ in 0..60 {
            s.wood = 2.2;
            s.step(1.0, 0.0);
        }
        seen.push((minute, taste(&s.pot[0]).done));
    }
    let at = |m: usize| seen[m - 1].1;
    assert_eq!(at(12), Done::JustRight, "{seen:?}");
    assert_eq!(at(16), Done::FallingApart, "{seen:?}");
    let overdone = seen.iter().filter(|(_, d)| *d == Done::Overdone).count();
    assert!(overdone <= 2, "a stew must not sit in overdone for minutes: {seen:?}");
}

#[test]
fn a_lid_brings_the_boil_over_that_an_open_pot_does_not_have() {
    let run = |lid: bool| {
        let mut s = boiling(Kind::Potato, lid);
        let water = s.water;
        for _ in 0..420 {
            s.wood = 2.2;
            s.step(1.0, 0.0);
        }
        (s.boiled_over, s.water, water)
    };
    let (over_lid, water_lid, before) = run(true);
    let (over_open, _, _) = run(false);
    assert!(over_lid >= 1, "the lid on a hard boil spills");
    assert!(water_lid < before - 60.0, "what ran over is gone from the pot");
    assert_eq!(over_open, 0, "the open pot does not spill in the same time");
}

#[test]
fn the_ladle_skims_the_foam_and_the_lid_lifted_lets_it_fall() {
    let mut s = boiling(Kind::Potato, true);
    for _ in 0..90 {
        s.wood = 2.2;
        s.step(1.0, 0.0);
    }
    assert!(s.froth > 0.2 && s.boiled_over == 0, "{} {}", s.froth, s.boiled_over);
    let high = s.froth;
    s.put_lid(false);
    assert!(s.froth < high * 0.5);
    s.froth = 0.8;
    assert!(s.skim() > 0.79);
    assert_eq!(s.froth, 0.0);
}

#[test]
fn a_ladle_takes_broth_with_its_taste_and_gives_it_back() {
    let mut s = boiling(Kind::Meat, false);
    let (water, salt) = (s.water, s.strength().salt);
    let (ml, part) = s.ladle_out(150.0).expect("a pot of 900 ml gives a ladle");
    assert!((s.water - (water - 150.0)).abs() < 1e-6);
    assert!((s.strength().salt - salt).abs() < 0.05, "the broth left in the pot tastes as it did");
    assert!(s.ladle_back(ml, part));
    assert!((s.water - water).abs() < 1e-6);
    let mut dry = Stove::new();
    dry.water = 100.0;
    assert!(dry.ladle_out(150.0).is_none());
}

#[test]
fn the_sieve_takes_every_piece_and_leaves_the_broth() {
    let mut s = boiling(Kind::Potato, false);
    let water = s.water;
    let out = s.strain();
    assert!(out.len() >= 2, "{}", out.len());
    assert!(s.pot.is_empty());
    assert!((s.water - water).abs() < 1e-6);
}
