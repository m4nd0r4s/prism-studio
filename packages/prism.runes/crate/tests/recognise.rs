//! The self-test of the recogniser: it reads the 19 reference seals (the examples and the objects of the vault page, each seal of a
//! chain alone, drawn by `desenho.js` and sampled by `exportar-moldes.js`). Clean strokes must read 19 of 19; with a light tremor of
//! the hand at least 85% of the readings are right (the JS reference gives about 90%).
use prism_runes::lang::*;
use prism_runes::recognise::{PartKind, Stroke, recognise};
use prism_runes::text;
use prism_runes::{RunePad, Scribed};
use serde_json::Value;

struct Fixture {
    name: String,
    seal: Seal,
    strokes: Vec<Stroke>,
}

fn fixtures() -> Vec<Fixture> {
    let v: Value = serde_json::from_str(include_str!("fixtures/seals.json")).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .map(|e| Fixture {
            name: e["name"].as_str().unwrap().to_string(),
            seal: text::parse(e["seal"].as_str().unwrap()).unwrap(),
            strokes: e["strokes"].as_array().unwrap().iter().map(|s| s.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]).collect()).collect(),
        })
        .collect()
}

/// A small generator so the tremor is the same on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The tremor of `poc.js` (`synth`): each stroke is moved a little, scaled a little, and wanders as it goes.
fn tremble(strokes: &[Stroke], jitter: f64, rng: &mut Rng) -> Vec<Stroke> {
    if jitter == 0.0 {
        return strokes.to_vec();
    }
    strokes
        .iter()
        .map(|s| {
            let dx = (rng.next() - 0.5) * jitter * 2.0;
            let dy = (rng.next() - 0.5) * jitter * 2.0;
            let k = 1.0 + (rng.next() - 0.5) * 0.08;
            let (cx, cy) = (f64::from(s[0][0]), f64::from(s[0][1]));
            let (mut wx, mut wy) = (0.0, 0.0);
            s.iter()
                .map(|p| {
                    wx += (rng.next() - 0.5) * jitter * 0.25;
                    wy += (rng.next() - 0.5) * jitter * 0.25;
                    wx *= 0.9;
                    wy *= 0.9;
                    [(cx + (f64::from(p[0]) - cx) * k + dx + wx) as f32, (cy + (f64::from(p[1]) - cy) * k + dy + wy) as f32]
                })
                .collect()
        })
        .collect()
}

/// What differs between the seal wanted and the seal read (the keys of the self-test of `poc.js`).
fn differences(want: &Seal, got: &Seal) -> Vec<String> {
    let (w, g) = (want.resolved(), got.resolved());
    let mut out = Vec::new();
    macro_rules! key {
        ($($f:ident),+) => { $( if w.$f != g.$f { out.push(format!("{} {:?}→{:?}", stringify!($f), w.$f, g.$f)); } )+ };
    }
    key!(hour, verb, grade, matter, form, size, wick, number, speed, rhythm, anchor, filter, spark);
    if w.path != g.path {
        out.push(format!("path {:?}→{:?}", w.path, g.path));
    }
    let sorted = |s: &Seal| {
        let mut f: Vec<_> = s.force.iter().map(|f| f.id()).collect();
        f.sort();
        f
    };
    if sorted(&w) != sorted(&g) {
        out.push(format!("force {:?}→{:?}", sorted(&w), sorted(&g)));
    }
    out
}

fn self_test(jitter: f64, rounds: usize, seed: u64) -> (usize, usize, Vec<String>) {
    let mut rng = Rng(seed);
    let (mut ok, mut total, mut bad) = (0, 0, Vec::new());
    for _ in 0..rounds {
        for f in fixtures() {
            total += 1;
            let r = recognise(&tremble(&f.strokes, jitter, &mut rng));
            match &r.seal {
                None => bad.push(format!("{}: {}", f.name, r.warnings.first().cloned().unwrap_or_default())),
                Some(got) => {
                    let d = differences(&f.seal, got);
                    if d.is_empty() {
                        ok += 1;
                    } else {
                        bad.push(format!("{}: {}", f.name, d.join(", ")));
                    }
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    (ok, total, bad)
}

#[test]
fn there_are_nineteen_reference_seals() {
    assert_eq!(fixtures().len(), 19);
}

#[test]
fn clean_strokes_read_nineteen_of_nineteen() {
    let (ok, total, bad) = self_test(0.0, 1, 1);
    assert_eq!((ok, total), (19, 19), "{bad:#?}");
}

#[test]
fn a_light_tremor_reads_at_least_eighty_five_percent() {
    let (ok, total, bad) = self_test(1.5, 20, 0x5EED);
    let rate = ok as f64 / total as f64;
    println!("light tremor: {ok}/{total} = {:.0}%\n{bad:#?}", rate * 100.0);
    assert!(rate >= 0.85, "{ok}/{total}: {bad:#?}");
}

#[test]
fn a_strong_tremor_still_reads_most_of_the_seals() {
    let (ok, total, bad) = self_test(3.0, 10, 0xFACE);
    let rate = ok as f64 / total as f64;
    println!("strong tremor: {ok}/{total} = {:.0}%\n{bad:#?}", rate * 100.0);
    assert!(rate >= 0.5, "{ok}/{total}");
}

#[test]
fn every_part_has_a_quality_and_clean_strokes_are_drawn_well() {
    for f in fixtures() {
        let r = recognise(&f.strokes);
        assert!(r.warnings.is_empty(), "{}: {:?}", f.name, r.warnings);
        assert!(r.parts.iter().any(|p| p.kind == PartKind::Hour && p.label.starts_with(f.seal.hour.name().to_lowercase().as_str())), "{}", f.name);
        assert!(r.parts.iter().all(|p| (0.0..=1.0).contains(&p.quality)), "{}", f.name);
        assert!(r.quality() > 0.7, "{}: {}", f.name, r.quality());
        // every part names the strokes it is made of, and no stroke is in two parts
        let mut used: Vec<usize> = r.parts.iter().flat_map(|p| p.strokes.clone()).collect();
        used.sort();
        let before = used.len();
        used.dedup();
        assert_eq!(before, used.len(), "{}: a stroke belongs to two parts", f.name);
        assert!(used.iter().all(|&i| i < f.strokes.len()));
    }
}

#[test]
fn a_tremor_lowers_the_quality_of_the_drawing() {
    let f = &fixtures()[3];
    let clean = recognise(&f.strokes).quality();
    let mut rng = Rng(7);
    let shaky = recognise(&tremble(&f.strokes, 3.0, &mut rng)).quality();
    assert!(shaky < clean, "{shaky} should be lower than {clean}");
}

#[test]
fn nothing_drawn_says_the_frame_is_missing() {
    let r = recognise(&[]);
    assert!(r.seal.is_none());
    assert_eq!(r.warnings, vec!["The frame is missing: draw the big shape around the centre."]);
    let dot = recognise(&[vec![[0.0, 0.0]]]);
    assert!(dot.seal.is_none());
}

#[test]
fn a_frame_without_an_hour_says_the_hour_is_missing() {
    let f = fixtures().remove(0); // the spark: a point of Ember
    // keep only the strokes that are not the Hour (the part that holds it)
    let r = recognise(&f.strokes);
    let hour_strokes = &r.parts.iter().find(|p| p.kind == PartKind::Hour).unwrap().strokes;
    let rest: Vec<Stroke> = f.strokes.iter().enumerate().filter(|(i, _)| !hour_strokes.contains(i)).map(|(_, s)| s.clone()).collect();
    let r = recognise(&rest);
    assert!(r.seal.is_none());
    assert!(r.warnings.iter().any(|w| w.starts_with("The Hour is missing")), "{:?}", r.warnings);
}

#[test]
fn a_single_circle_is_a_point_with_a_warning_when_it_is_big() {
    let circle: Vec<[f32; 2]> = (0..=60).map(|i| {
        let a = i as f32 / 60.0 * std::f32::consts::TAU;
        [a.cos() * 46.0, a.sin() * 46.0]
    }).collect();
    let r = recognise(&[circle]);
    assert!(r.seal.is_none(), "no Hour in it");
    assert!(r.parts.iter().any(|p| p.kind == PartKind::Form && p.label == "point"));
    assert!(r.warnings.iter().any(|w| w.contains("single circle")), "{:?}", r.warnings);
}

#[test]
fn the_pad_gathers_strokes_point_by_point_and_reads_them() {
    let mut pad = RunePad::default();
    let f = &fixtures()[1]; // Mão que sara
    for stroke in &f.strokes {
        pad.begin();
        for p in stroke {
            pad.point(p[0], p[1]);
        }
        pad.end();
    }
    assert_eq!(pad.strokes.len(), f.strokes.len());
    let r = pad.read().clone();
    let got = r.seal.clone().expect("a seal");
    assert!(differences(&f.seal, &got).is_empty(), "{:?}", differences(&f.seal, &got));
    // the keeping of a drawing: strokes as text and back give the same reading
    let text = pad.dump();
    let mut again = RunePad::default();
    again.load(&text);
    assert_eq!(again.strokes.len(), pad.strokes.len());
    let second = again.read().seal.clone().expect("a seal");
    assert_eq!(second, got);
    // the seal kept with its quality is what a slot casts from
    let kept = Scribed { seal: got, quality: Some(r.quality()) }.to_text();
    assert!(kept.starts_with("quality="), "{kept}");
    assert_eq!(Scribed::parse(&kept).unwrap().seal.hour, Hour::Vigour);
    // undo and clear
    pad.undo();
    assert_eq!(pad.strokes.len(), f.strokes.len() - 1);
    pad.clear();
    assert!(pad.strokes.is_empty());
}

#[test]
fn points_closer_than_a_hair_are_dropped() {
    let mut pad = RunePad::default();
    pad.begin();
    pad.point(0.0, 0.0);
    pad.point(0.1, 0.1);
    pad.point(5.0, 0.0);
    pad.end();
    assert_eq!(pad.strokes[0].len(), 2);
    // a stroke that was begun and never given a point is not kept
    pad.begin();
    pad.end();
    assert_eq!(pad.strokes.len(), 1);
}
