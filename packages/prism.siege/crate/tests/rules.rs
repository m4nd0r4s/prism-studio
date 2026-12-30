use prism_siege::rules::*;

#[test]
fn a_wave_grows_with_the_zone_and_the_level() {
    let p = Plan::default();
    assert_eq!(p.count(1, 10), 4 + 2 + 3);
    assert_eq!(p.count(3, 30), 4 + 6 + 10);
    assert_eq!(p.count(0, 5), 4 + 1);
}

#[test]
fn a_hero_below_level_five_meets_four() {
    let p = Plan::default();
    for phase in 0..4 {
        assert_eq!(p.count(phase, 4), 4);
        assert_eq!(p.count(phase, 1), 4);
    }
}

#[test]
fn the_gate_never_falls_to_zero() {
    let mut g = Gate::new(100.0, 5.0);
    assert_eq!(g.state(), GateState::Whole);
    assert_eq!(g.hurt(30.0), 30.0);
    assert_eq!(g.state(), GateState::Scratched);
    let taken = g.hurt(1000.0);
    assert_eq!(g.points, 5.0);
    assert_eq!(taken, 65.0);
    assert_eq!(g.state(), GateState::Broken);
    assert_eq!(g.hurt(10.0), 0.0);
    g.mend(20.0);
    assert_eq!(g.points, 25.0);
    g.mend(1000.0);
    assert_eq!(g.points, 100.0);
}

#[test]
fn the_first_attack_is_sure_and_has_a_sign_the_day_before() {
    let s = Schedule::default();
    let mut w = Watch::default();
    assert_eq!(w.observe(&s, 1, 8.0, 0.1), None);
    assert_eq!(w.observe(&s, 2, 5.0, 0.1), None);
    assert_eq!(w.observe(&s, 2, 6.0, 0.1), Some(Call::Sign { why: "first" }));
    assert_eq!(w.observe(&s, 2, 18.0, 0.1), None, "the sign goes up once");
    assert_eq!(w.observe(&s, 3, 20.9, 0.1), None);
    assert_eq!(w.observe(&s, 3, 21.0, 0.1), Some(Call::Attack { why: "first" }));
    w.began(3);
    assert_eq!(w.attacks, 1);
    assert_eq!(w.observe(&s, 3, 22.0, 0.1), None);
}

#[test]
fn a_sleeper_who_skips_the_hour_still_has_the_attack() {
    let s = Schedule::default();
    let mut w = Watch::default();
    // the clock jumps from the third evening to the fourth morning (a night in a bed)
    assert_eq!(w.observe(&s, 4, 5.0, 0.1), Some(Call::Attack { why: "first" }));
}

#[test]
fn later_attacks_need_a_zone_cornered_for_a_night_and_a_day() {
    let s = Schedule::default();
    let mut w = Watch::default();
    w.began(3);
    // the zone is full from day 5, 8h
    assert_eq!(w.observe(&s, 5, 8.0, 0.9), None);
    assert_eq!(w.observe(&s, 6, 7.0, 0.9), None);
    assert_eq!(w.observe(&s, 6, 8.0, 0.9), Some(Call::Sign { why: "cornered" }));
    assert_eq!(w.observe(&s, 6, 21.0, 0.9), None, "the attack waits a day after the sign");
    assert_eq!(w.observe(&s, 7, 20.0, 0.9), None);
    assert_eq!(w.observe(&s, 7, 21.0, 0.9), Some(Call::Attack { why: "cornered" }));
}

#[test]
fn a_zone_that_cools_resets_the_wait() {
    let s = Schedule::default();
    let mut w = Watch::default();
    w.began(3);
    assert_eq!(w.observe(&s, 5, 8.0, 0.9), None);
    assert_eq!(w.observe(&s, 5, 20.0, 0.5), None);
    assert_eq!(w.observe(&s, 6, 9.0, 0.9), None);
    assert_eq!(w.observe(&s, 7, 8.0, 0.9), None, "a day has not gone since it filled again");
    assert_eq!(w.observe(&s, 7, 9.0, 0.9), Some(Call::Sign { why: "cornered" }));
}

#[test]
fn the_town_rests_between_attacks() {
    let s = Schedule::default();
    let mut w = Watch::default();
    w.began(3);
    assert_eq!(w.observe(&s, 4, 8.0, 1.0), None);
    assert_eq!(w.observe(&s, 5, 9.0, 1.0), None);
    // held full since the morning of day 4: by day 6 the rest is over and the sign goes up
    assert_eq!(w.observe(&s, 6, 8.0, 1.0), Some(Call::Sign { why: "cornered" }));
}

#[test]
fn the_waves_come_at_their_seconds() {
    let mut r = Raid::new(Plan::default());
    assert_eq!(r.tick(0.5), Some(0), "the first wave is at once");
    assert_eq!(r.tick(10.0), None);
    assert_eq!(r.tick(49.6), Some(1));
    assert_eq!(r.tick(59.0), None);
    assert_eq!(r.tick(1.5), Some(2));
    assert_eq!(r.tick(1000.0), None);
    assert_eq!(r.released, 3);
}

#[test]
fn no_more_than_the_cap_alive() {
    let mut r = Raid::new(Plan::default());
    r.pending = 14;
    assert_eq!(r.take(0), 10);
    assert_eq!(r.take(10), 0);
    assert_eq!(r.take(7), 3);
    assert_eq!(r.pending, 1);
    assert!(!r.exhausted());
    r.released = 3;
    assert!(!r.exhausted());
    assert_eq!(r.take(0), 1);
    assert!(r.exhausted());
}
