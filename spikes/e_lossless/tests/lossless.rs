use spike_e_lossless::{RonDoc, Seg, diff_lines};

const SRC: &str = include_str!("../fixtures/hall.scene.ron");

fn comments(s: &str) -> usize {
    s.matches("//").count() + s.matches("/*").count()
}

#[test]
fn round_trip_is_byte_identical() {
    assert_eq!(RonDoc::parse(SRC).unwrap().text(), SRC);
}

#[test]
fn one_edit_one_line() {
    let mut d = RonDoc::parse(SRC).unwrap();
    d.set(&[Seg::k("entities"), Seg::id("door_hall"), Seg::k("overrides"), Seg::k("leaf:Door.open_angle")], "95.0").unwrap();
    assert_eq!(diff_lines(SRC, d.text()), (1, 1));
    assert_eq!(comments(SRC), comments(d.text()));
    ron::from_str::<ron::Value>(d.text()).unwrap();
}

#[test]
fn inserts_keep_the_layout() {
    let mut d = RonDoc::parse(SRC).unwrap();
    d.set_entry(&[Seg::k("entities"), Seg::id("pedestal_a"), Seg::k("overrides")], "crystal:Pulse.phase", "0.25").unwrap();
    assert_eq!(diff_lines(SRC, d.text()), (0, 1), "one added line");
    assert!(d.text().contains("\n              \"crystal:Pulse.phase\": 0.25,"), "indent of the sibling");
}

#[test]
fn removing_an_override_removes_its_line_and_its_comment() {
    let mut d = RonDoc::parse(SRC).unwrap();
    d.remove(&[Seg::k("entities"), Seg::id("pedestal_a"), Seg::k("overrides"), Seg::k("crystal:Material.instance.wetness")]).unwrap();
    assert_eq!(diff_lines(SRC, d.text()), (1, 0));
}

#[test]
fn a_breaking_edit_changes_nothing() {
    let mut d = RonDoc::parse(SRC).unwrap();
    let before = d.text().to_string();
    assert!(d.set(&[Seg::k("name")], "\"unterminated").is_err());
    assert_eq!(d.text(), before);
}

#[test]
fn missing_paths_are_errors() {
    let mut d = RonDoc::parse(SRC).unwrap();
    assert!(d.set(&[Seg::k("entities"), Seg::id("nope"), Seg::k("name")], "\"x\"").is_err());
}

/// A deterministic pseudo-random walk of edits: after each one the document parses, the number of
/// comments never changes on a `set`, and a `set` of an existing value changes at most one line.
#[test]
fn random_walk() {
    let mut seed = 0x9e3779b97f4a7c15u64;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut d = RonDoc::parse(SRC).unwrap();
    let targets: Vec<(Vec<Seg>, &str)> = vec![
        (vec![Seg::k("name")], "\"Hall\""),
        (vec![Seg::k("settings"), Seg::k("ambient")], "Rgba(0.1, 0.1, 0.1, 1.0)"),
        (vec![Seg::k("entities"), Seg::id("sun"), Seg::k("components"), Seg::k("DirectionalLight"), Seg::k("illuminance")], "5000.0"),
        (vec![Seg::k("entities"), Seg::id("door_hall"), Seg::k("at")], "( translation: (1.0, 2.0, 3.0) )"),
        (vec![Seg::k("entities"), Seg::id("pedestal_a"), Seg::k("overrides"), Seg::k("$pulse_period")], "9.9"),
        (vec![Seg::k("entities"), Seg::id("pedestal_a"), Seg::k("removed")], "[ \"sparkles\", \"label\" ]"),
    ];
    for i in 0..3000 {
        let (p, v) = &targets[rnd(targets.len())];
        let before = d.text().to_string();
        let value = if rnd(2) == 0 { v.to_string() } else { format!("{v}") };
        d.set(p, &value).unwrap();
        let (rm, add) = diff_lines(&before, d.text());
        assert!(rm <= 1 && add <= 1, "step {i}: {rm}/{add}");
        assert_eq!(comments(&before), comments(d.text()));
        ron::from_str::<ron::Value>(d.text()).unwrap();
    }
    // Insert and remove churn on the override map.
    for i in 0..500 {
        let key = format!("churn_{}", i % 7);
        let m = [Seg::k("entities"), Seg::id("door_hall"), Seg::k("overrides")];
        if rnd(2) == 0 {
            d.set_entry(&m, &key, &format!("{i}.0")).unwrap();
        } else {
            let mut p = m.to_vec();
            p.push(Seg::Key(key));
            let _ = d.remove(&p);
        }
        ron::from_str::<ron::Value>(d.text()).unwrap();
    }
    assert!(d.text().contains("/* the door keeps its own look */"));
}
