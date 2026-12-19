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
