//! The self-test of the recogniser: it reads the 19 reference seals (the examples and the objects of the vault page, each seal of a
//! chain alone, drawn by `desenho.js` and sampled by `exportar-moldes.js`). Clean strokes must read 19 of 19; with a light tremor of
//! the hand at least 85% of the readings are right (the JS reference gives about 90%).
use prism_runes::lang::*;
use prism_runes::recognise::{PartKind, Stroke, chain_join, recognise, recognise_link};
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

// ---- what the first reader did not read: orbit, split, leap, a fading wick, a delay, a knot, and the links of a chain

fn extras() -> Vec<Fixture> {
    let v: Value = serde_json::from_str(include_str!("fixtures/extras.json")).unwrap();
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

fn extra_differences(want: &Seal, got: &Seal) -> Vec<String> {
    let mut out = differences(want, got);
    if want.delay != got.delay {
        out.push(format!("delay {}→{}", want.delay, got.delay));
    }
    if want.knot != got.knot {
        out.push(format!("knot {}→{}", want.knot, got.knot));
    }
    if want.knot {
        out.retain(|d| !d.starts_with("wick")); // a knot burns all the way round: the wick written is not drawn
    }
    out
}

fn extras_test(jitter: f64, rounds: usize, seed: u64) -> (usize, usize, Vec<String>) {
    let mut rng = Rng(seed);
    let (mut ok, mut total, mut bad) = (0, 0, Vec::new());
    for _ in 0..rounds {
        for f in extras() {
            total += 1;
            let r = recognise(&tremble(&f.strokes, jitter, &mut rng));
            match &r.seal {
                None => bad.push(format!("{}: {}", f.name, r.warnings.first().cloned().unwrap_or_default())),
                Some(got) => {
                    let d = extra_differences(&f.seal, got);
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
fn clean_strokes_read_orbit_split_leap_fading_delay_and_knot() {
    let (ok, total, bad) = extras_test(0.0, 1, 1);
    assert_eq!((ok, total), (12, 12), "{bad:#?}");
}

#[test]
fn a_light_tremor_still_reads_most_of_the_new_marks() {
    let (ok, total, bad) = extras_test(1.5, 20, 0xBEE5);
    let rate = ok as f64 / total as f64;
    println!("light tremor, new marks: {ok}/{total} = {:.0}%\n{bad:#?}", rate * 100.0);
    assert!(rate >= 0.75, "{ok}/{total}: {bad:#?}");
}

#[test]
fn the_new_marks_are_parts_of_their_own() {
    let by_name = |n: &str| extras().into_iter().find(|f| f.name == n).unwrap();
    let kinds = |n: &str| recognise(&by_name(n).strokes).parts.iter().map(|p| (p.kind, p.label.clone())).collect::<Vec<_>>();
    assert!(kinds("split").contains(&(PartKind::Number, "split".to_string())));
    assert!(kinds("leap").contains(&(PartKind::Number, "leap".to_string())));
    assert!(kinds("delay two").contains(&(PartKind::Delay, "2".to_string())));
    assert!(kinds("delay one").contains(&(PartKind::Delay, "1".to_string())));
    assert!(kinds("knot").iter().any(|(k, _)| *k == PartKind::Knot));
    assert!(kinds("fading").contains(&(PartKind::Rhythm, "fading".to_string())));
    assert!(kinds("orbit").contains(&(PartKind::Path, "orbit".to_string())));
    // the 19 seals of the vault have none of them
    for f in fixtures() {
        let r = recognise(&f.strokes);
        assert!(r.parts.iter().all(|p| !matches!(p.kind, PartKind::Delay | PartKind::Knot)), "{}", f.name);
    }
}

fn link_strokes(id: &str) -> Vec<Stroke> {
    let glyphs = prism_runes::glyphs::glyphs();
    glyphs.strokes("link", id).unwrap().iter().map(|s| s.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()).collect()
}

#[test]
fn the_marks_between_the_seals_of_a_chain_are_read_even_with_a_tremor() {
    let mut rng = Rng(0x11AA);
    for (id, kind) in [("end", LinkKind::End), ("hit", LinkKind::Hit), ("drop", LinkKind::Drop)] {
        let clean = link_strokes(id);
        assert_eq!(recognise_link(&clean).map(|r| r.0), Some(kind), "{id} clean");
        let mut right = 0;
        for _ in 0..20 {
            if recognise_link(&tremble(&clean, 1.0, &mut rng)).map(|r| r.0) == Some(kind) {
                right += 1;
            }
        }
        assert!(right >= 17, "{id}: {right}/20 with a light tremor");
    }
    assert_eq!(recognise_link(&[]), None, "nothing drawn is no link");
}

#[test]
fn seals_are_chained_one_after_the_other() {
    let ember = text::parse("hour=ember;form=point;wick=short").unwrap();
    let mend = text::parse("hour=vigour;form=mantle;anchor=self;wick=short").unwrap();
    let frost = text::parse("hour=frost;form=sphere;wick=short").unwrap();
    let two = chain_join(&ember, LinkKind::End, mend);
    assert_eq!(two.links.len(), 1);
    assert_eq!(two.links[0].kind, LinkKind::End);
    let three = chain_join(&two, LinkKind::Hit, frost);
    assert_eq!(three.links.len(), 1, "the third hangs from the second, not from the first");
    assert_eq!(three.links[0].seal.links.len(), 1);
    assert_eq!(three.links[0].seal.links[0].kind, LinkKind::Hit);
    let written = text::write(&three);
    assert_eq!(text::parse(&written).unwrap(), three, "the chain survives its own text: {written}");
}

// ---- a real mouse: sparse samples (fast strokes), the whole-texel grid of the page, a wobble of the hand

/// What a mouse gives for strokes drawn at some speed: points every 2 to 7 units along the stroke, each rounded to a grid (the texel of the page is 1.25 pad units) with a wobble.
fn mouse(strokes: &[Stroke], wobble: f64, texel: f64, rng: &mut Rng) -> Vec<Stroke> {
    let texel = texel.max(0.01);
    strokes
        .iter()
        .map(|s| {
            let mut out: Stroke = Vec::new();
            let mut walked = 0.0;
            let mut next = 0.0;
            let (mut drift_x, mut drift_y) = (0.0, 0.0);
            for i in 0..s.len() {
                if i > 0 {
                    walked += f64::from(s[i][0] - s[i - 1][0]).hypot(f64::from(s[i][1] - s[i - 1][1]));
                }
                if i == 0 || i == s.len() - 1 || walked >= next {
                    drift_x = drift_x * 0.8 + (rng.next() - 0.5) * wobble;
                    drift_y = drift_y * 0.8 + (rng.next() - 0.5) * wobble;
                    let (x, y) = (f64::from(s[i][0]) + drift_x, f64::from(s[i][1]) + drift_y);
                    out.push([((x / texel).round() * texel) as f32, ((y / texel).round() * texel) as f32]);
                    next = walked + 2.0 + rng.next() * 5.0;
                }
            }
            out
        })
        .collect()
}

fn mouse_test(all: Vec<Fixture>, wobble: f64, texel: f64, rounds: usize, seed: u64) -> (usize, usize, Vec<String>) {
    let mut rng = Rng(seed);
    let (mut ok, mut total, mut bad) = (0, 0, Vec::new());
    for _ in 0..rounds {
        for f in &all {
            total += 1;
            let r = recognise(&mouse(&f.strokes, wobble, texel, &mut rng));
            match &r.seal {
                None => bad.push(format!("{}: {}", f.name, r.warnings.first().cloned().unwrap_or_default())),
                Some(got) => {
                    let d = extra_differences(&f.seal, got);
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
fn a_real_mouse_reads_the_nineteen_seals() {
    let (ok, total, bad) = mouse_test(fixtures(), 1.5, 1.25, 20, 0x0A11);
    let rate = ok as f64 / total as f64;
    println!("mouse, 19 seals: {ok}/{total} = {:.0}%\n{bad:#?}", rate * 100.0);
    assert!(rate >= 0.8, "{ok}/{total}: {bad:#?}");
}

#[test]
fn a_real_mouse_reads_the_new_marks() {
    let (ok, total, bad) = mouse_test(extras(), 1.5, 1.25, 20, 0x0B22);
    let rate = ok as f64 / total as f64;
    println!("mouse, new marks: {ok}/{total} = {:.0}%\n{bad:#?}", rate * 100.0);
    assert!(rate >= 0.7, "{ok}/{total}: {bad:#?}");
}

#[test]
fn the_grid_of_the_page_is_not_what_limits_the_mouse_but_the_wobble_of_the_hand() {
    // measured: rounding to whole pixels or not changes the rate by noise only; a bigger wobble is what costs the small marks (anchor, filter, matter, spark)
    let (whole, total, _) = mouse_test(fixtures(), 1.5, 1.25, 30, 0x0C33);
    let (fine, _, _) = mouse_test(fixtures(), 1.5, 0.05, 30, 0x0C33);
    let (steady, _, _) = mouse_test(fixtures(), 0.5, 1.25, 30, 0x0C33);
    println!("19 seals with a real mouse: whole pixels {whole}/{total}, between pixels {fine}/{total}, a steady hand {steady}/{total}");
    assert!(whole as f64 / total as f64 >= 0.78 && fine as f64 / total as f64 >= 0.78, "{whole} {fine} of {total}");
    assert!(steady >= whole, "a steadier hand reads better: {steady} vs {whole}");
}
