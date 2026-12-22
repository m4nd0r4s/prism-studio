//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use prism_surveying::*;
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_surveying::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn bearings_run_clockwise_from_north_which_is_towards_minus_z() {
    assert!((bearing(0.0, -10.0) - 0.0).abs() < 1e-3);
    assert!((bearing(10.0, 0.0) - 90.0).abs() < 1e-3);
    assert!((bearing(0.0, 10.0) - 180.0).abs() < 1e-3);
    assert!((bearing(-10.0, 0.0) - 270.0).abs() < 1e-3);
    let (x, z) = direction(90.0);
    assert!((x - 1.0).abs() < 1e-5 && z.abs() < 1e-5);
}

#[test]
fn two_lines_meet_at_the_mark() {
    // a mark at (30, -40) seen from two stations
    let (tx, tz) = (30.0, -40.0);
    let (s1, s2) = ((0.0, 0.0), (50.0, 10.0));
    let a1 = bearing(tx - s1.0, tz - s1.1);
    let a2 = bearing(tx - s2.0, tz - s2.1);
    let (fx, fz) = fix(s1.0, s1.1, a1, s2.0, s2.1, a2).expect("they cross");
    assert!(error(fx, fz, tx, tz) < 0.01);
}

#[test]
fn parallel_lines_and_lines_that_meet_behind_cross_nothing() {
    assert!(fix(0.0, 0.0, 10.0, 20.0, 0.0, 10.2).is_none());
    // from (0, 0) east and from (10, 10) south: the lines meet at (10, 0), behind the second station
    assert!(fix(0.0, 0.0, 90.0, 10.0, 10.0, 180.0).is_none());
    assert!(fix(0.0, 0.0, 90.0, 10.0, 10.0, 0.0).is_some());
}

#[test]
fn a_degree_of_error_moves_the_mark_by_the_distance_over_fifty_seven() {
    let (tx, tz) = (0.0, -100.0);
    let (s1, s2) = ((-40.0, 0.0), (40.0, 0.0));
    let a1 = bearing(tx - s1.0, tz - s1.1) + 3.0;
    let a2 = bearing(tx - s2.0, tz - s2.1);
    let (fx, fz) = fix(s1.0, s1.1, a1, s2.0, s2.1, a2).unwrap();
    let e = error(fx, fz, tx, tz);
    assert!(e > 4.0 && e < 14.0, "{e}");
    assert!(matches!(precision_word(e), "close" | "rough"));
}

#[test]
fn a_needle_lies_only_near_iron_and_paces_are_long_uphill() {
    assert_eq!(needle_lie(200.0, 4), 0.0);
    assert!(needle_lie(10.0, 4).abs() > 10.0);
    assert!(needle_lie(10.0, 4).abs() > needle_lie(60.0, 4).abs());
    let flat = paced(100.0, 0.0, 0.0, 1);
    let steep = paced(100.0, 0.2, 0.0, 1);
    assert!(steep > flat && flat > 95.0);
    assert!((paced(100.0, 0.2, 0.9, 1) - 100.0).abs() < (steep - 100.0).abs());
    assert!(board_skew(1).abs() <= 18.0);
}
