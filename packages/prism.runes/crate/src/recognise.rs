//! The recogniser: strokes drawn on the pad in, a seal out, with how sure it is of each part and what it could not read.
//! A port of `analyse` of `poc.js` (vault, `_ferramentas/magia-horas`). It does not read the strokes one by one from left to right:
//! it finds the wick and the frame by their general shape, sorts the rest by zone (centre, top, bottom, right, left, foot, start of
//! the wick) and compares each group of strokes with the templates of the runes of that zone.
//!
//! The pad is 218.75 wide (`PAD_HALF` = 109.375 each way from the centre, y down). The wick is drawn on a circle of radius `WICK_RADIUS`
//! round the centre, starting at the top left; the frame stays inside it.
use crate::glyphs::{self, FootKind, Point, Template, best, glyphs};
use crate::lang::*;
use std::collections::BTreeSet;

/// One stroke: the points of the pen from touching the pad to lifting it, in pad units.
pub type Stroke = Vec<[f32; 2]>;

pub const PAD_HALF: f64 = 109.375;
pub const WICK_RADIUS: f64 = 84.0;
const PI: f64 = std::f64::consts::PI;

/// What part of the seal a group of strokes was read as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartKind {
    Wick,
    Rhythm,
    Form,
    Hour,
    Verb,
    Matter,
    Size,
    Path,
    Force,
    Anchor,
    Filter,
    Spark,
    Number,
    Delay,
    Knot,
}

impl PartKind {
    pub fn name(self) -> &'static str {
        match self {
            PartKind::Wick => "wick",
            PartKind::Rhythm => "rhythm",
            PartKind::Form => "form",
            PartKind::Hour => "hour",
            PartKind::Verb => "verb",
            PartKind::Matter => "matter",
            PartKind::Size => "size",
            PartKind::Path => "path",
            PartKind::Force => "force",
            PartKind::Anchor => "anchor",
            PartKind::Filter => "filter",
            PartKind::Spark => "spark",
            PartKind::Number => "number",
            PartKind::Delay => "delay",
            PartKind::Knot => "knot",
        }
    }
}

/// A part of the seal as it was read.
#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub kind: PartKind,
    /// What it was read as ("ember × 2", "give strong", "medium").
    pub label: String,
    /// 0 to 1: how well the strokes fit the rune.
    pub quality: f64,
    /// The strokes (their numbers in the list given) that make this part.
    pub strokes: Vec<usize>,
}

/// What was read.
#[derive(Clone, PartialEq, Debug)]
pub struct Recognition {
    /// `None` when there is no Hour or no frame to read.
    pub seal: Option<Seal>,
    pub parts: Vec<Part>,
    pub warnings: Vec<String>,
}

impl Recognition {
    /// How well the whole seal was drawn: the mean quality of its parts, 0 to 1 (the calligraphy of the stability rule).
    pub fn quality(&self) -> f64 {
        if self.parts.is_empty() { 0.0 } else { self.parts.iter().map(|p| p.quality).sum::<f64>() / self.parts.len() as f64 }
    }
}

struct Info {
    pts: Vec<Point>,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    w: f64,
    h: f64,
    diag: f64,
    x: f64,
    y: f64,
    len: f64,
    rm: f64,
    rsd: f64,
    sweep: f64,
    bins: usize,
    close: f64,
}

impl Info {
    fn new(s: &[Point]) -> Info {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        let (mut len, mut sweep) = (0.0, 0.0);
        let mut pa: Option<f64> = None;
        let mut radii = Vec::with_capacity(s.len());
        let mut bins = BTreeSet::new();
        for (i, p) in s.iter().enumerate() {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
            if i > 0 {
                len += (p[0] - s[i - 1][0]).hypot(p[1] - s[i - 1][1]);
            }
            let r = p[0].hypot(p[1]);
            radii.push(r);
            if r > 3.0 {
                let a = p[1].atan2(p[0]);
                bins.insert((((a + PI) / (PI / 6.0)).floor() as i64) % 12);
                if let Some(pa) = pa {
                    let mut d = a - pa;
                    while d > PI {
                        d -= 2.0 * PI;
                    }
                    while d < -PI {
                        d += 2.0 * PI;
                    }
                    sweep += d;
                }
                pa = Some(a);
            }
        }
        let rm = radii.iter().sum::<f64>() / radii.len() as f64;
        let rsd = (radii.iter().map(|r| (r - rm) * (r - rm)).sum::<f64>() / radii.len() as f64).sqrt();
        let (f, l) = (s[0], s[s.len() - 1]);
        Info {
            pts: s.to_vec(),
            x0,
            y0,
            x1,
            y1,
            w: x1 - x0,
            h: y1 - y0,
            diag: (x1 - x0).hypot(y1 - y0),
            x: (x0 + x1) / 2.0,
            y: (y0 + y1) / 2.0,
            len,
            rm,
            rsd,
            sweep,
            bins: bins.len(),
            close: (f[0] - l[0]).hypot(f[1] - l[1]),
        }
    }
    fn is_arc(&self) -> bool {
        self.rsd < 10.0 && self.sweep.abs() > 0.7 && self.len > 35.0
    }
}

struct Work {
    used: Vec<bool>,
    parts: Vec<Part>,
    original: Vec<usize>,
}

impl Work {
    fn part(&mut self, kind: PartKind, label: String, quality: f64, list: &[usize]) {
        for &i in list {
            self.used[i] = true;
        }
        self.parts.push(Part { kind, label, quality, strokes: list.iter().map(|&i| self.original[i]).collect() });
    }
}

#[derive(Default)]
struct Spec {
    hour: Option<Hour>,
    verb: Option<Verb>,
    grade: Option<Grade>,
    matter: Option<Matter>,
    form: Option<Form>,
    size: Option<Size>,
    wick: Option<Wick>,
    number: Option<Number>,
    path: Option<Path>,
    speed: Option<Speed>,
    force: Vec<Force>,
    rhythm: Option<Rhythm>,
    anchor: Option<Anchor>,
    filter: Option<Filter>,
    spark: Option<Spark>,
    delay: u8,
    knot: bool,
}

impl Spec {
    fn seal(&self) -> Option<Seal> {
        let mut s = Seal::new(self.hour?);
        s.verb = self.verb.unwrap_or(s.verb);
        s.grade = self.grade.unwrap_or(s.grade);
        s.matter = self.matter;
        s.form = self.form.unwrap_or(s.form);
        s.size = self.size.unwrap_or(s.size);
        s.wick = self.wick.unwrap_or(s.wick);
        s.number = self.number.unwrap_or(s.number);
        s.path = self.path;
        s.speed = self.speed.unwrap_or(s.speed);
        s.force = self.force.clone();
        s.rhythm = self.rhythm.unwrap_or(s.rhythm);
        s.anchor = self.anchor.unwrap_or(s.anchor);
        s.filter = self.filter.unwrap_or(s.filter);
        s.spark = self.spark.unwrap_or(s.spark);
        s.delay = self.delay;
        s.knot = self.knot;
        Some(s)
    }
}

fn refs(list: &[Template]) -> Vec<&Template> {
    list.iter().collect()
}

/// Reads strokes (in pad units) into a seal.
pub fn recognise(strokes: &[Stroke]) -> Recognition {
    let mut original = Vec::new();
    let mut infos = Vec::new();
    for (k, s) in strokes.iter().enumerate() {
        if s.is_empty() {
            continue;
        }
        let pts: Vec<Point> = s.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect();
        infos.push(Info::new(&pts));
        original.push(k);
    }
    analyse(&infos, original)
}

fn analyse(infos: &[Info], original: Vec<usize>) -> Recognition {
    let g = glyphs();
    let n = infos.len();
    let mut w = Work { used: vec![false; n], parts: Vec::new(), original };
    let mut warnings: Vec<String> = Vec::new();
    let mut spec = Spec::default();
    let all = || 0..n;

    // the wick
    let mut arcs: Vec<usize> = all().filter(|&i| !w.used[i] && infos[i].rm > 70.0 && infos[i].rm < 99.0 && infos[i].is_arc()).collect();
    arcs.sort_by(|&a, &b| infos[b].sweep.abs().partial_cmp(&infos[a].sweep.abs()).unwrap_or(std::cmp::Ordering::Equal));
    let spark_angle = -PI * 3.0 / 4.0 - 0.02;
    let spark_centre = [spark_angle.cos() * (WICK_RADIUS + 13.0), spark_angle.sin() * (WICK_RADIUS + 13.0)];
    let spark: Vec<usize> = all()
        .filter(|&i| {
            let f = &infos[i];
            f.x.hypot(f.y) > 90.0 && (f.x - spark_centre[0]).hypot(f.y - spark_centre[1]) < 17.0 && !f.is_arc()
        })
        .collect();
    for &i in &spark {
        w.used[i] = true;
    }
    // a delay: dots on the wick circle before the wick itself starts (clockwise from the spark: the arc starts later)
    let offset_of = |x: f64, y: f64| -> f64 {
        let mut a = y.atan2(x) - spark_angle;
        while a < 0.0 {
            a += 2.0 * PI;
        }
        while a >= 2.0 * PI {
            a -= 2.0 * PI;
        }
        a
    };
    let arc_starts_at = arcs.first().map(|&a| {
        let arc = &infos[a];
        let start = if arc.sweep > 0.0 { arc.pts[0] } else { arc.pts[arc.pts.len() - 1] };
        offset_of(start[0], start[1])
    });
    {
        let limit = arc_starts_at.map_or(1.1, |o| (o - 0.03).min(1.1));
        let dots: Vec<usize> = all().filter(|&i| !w.used[i] && infos[i].diag < 8.5 && infos[i].rm > 78.0 && infos[i].rm < 101.0 && offset_of(infos[i].x, infos[i].y) < limit).collect();
        if dots.len() >= 3 {
            let delay = if dots.len() >= 7 { 2 } else { 1 };
            spec.delay = delay;
            w.part(PartKind::Delay, format!("{delay}"), 0.9, &dots);
        }
    }
    if let Some(&a) = arcs.first() {
        let arc = &infos[a];
        let turn = arc.sweep.abs() / (2.0 * PI);
        let wick = if turn < 0.375 {
            Wick::Short
        } else if turn < 0.625 {
            Wick::Medium
        } else if turn < 0.86 {
            Wick::Long
        } else {
            Wick::Vigil
        };
        spec.wick = Some(wick);
        let (start, end) = if arc.sweep > 0.0 { (arc.pts[0], arc.pts[arc.pts.len() - 1]) } else { (arc.pts[arc.pts.len() - 1], arc.pts[0]) };
        let mut off = ((start[1].atan2(start[0])) + PI * 3.0 / 4.0).abs();
        if off > PI {
            off = 2.0 * PI - off;
        }
        let q = (1.05 - arc.rsd / 9.0 - (off - 0.15).max(0.0) * 0.5 - (arc.rm - WICK_RADIUS).abs() / 40.0).clamp(0.2, 1.0).min(1.0);
        w.part(PartKind::Wick, wick.id().to_string(), q, &[a]);
        if let Some(&second) = arcs.get(1) {
            spec.rhythm = Some(Rhythm::Growing);
            w.part(PartKind::Rhythm, "growing".into(), 0.9, &[second]);
        }
        let near: Vec<usize> = all().filter(|&i| !w.used[i] && (infos[i].x - end[0]).hypot(infos[i].y - end[1]) < 14.0 && infos[i].diag < 24.0).collect();
        if near.len() >= 3 {
            spec.rhythm = Some(Rhythm::Burst);
            w.part(PartKind::Rhythm, "burst".into(), 0.9, &near);
        } else if turn >= 0.86 && near.len() == 1 && infos[near[0]].diag > 5.0 && infos[near[0]].len > 1.8 * infos[near[0]].diag {
            // a wick that goes all the way round and ends in a loop instead of a flame is a knot
            spec.knot = true;
            spec.wick = None;
            w.parts.retain(|p| p.kind != PartKind::Wick);
            w.part(PartKind::Knot, "knot".into(), 0.9, &near);
            w.part(PartKind::Wick, "knot".into(), q, &[a]);
        } else if (1..=2).contains(&near.len()) && near.iter().all(|&i| infos[i].diag < 12.5) {
            // a small flame is a wick that fades
            spec.rhythm = Some(Rhythm::Fading);
            w.part(PartKind::Rhythm, "fading".into(), 0.9, &near);
        } else {
            for &i in &near {
                w.used[i] = true;
            }
        }
        let drops: Vec<usize> = all().filter(|&i| !w.used[i] && infos[i].diag < 8.5 && infos[i].rm > 78.0 && infos[i].rm < 101.0).collect();
        if drops.len() >= 2 {
            spec.rhythm = Some(Rhythm::Drops);
            w.part(PartKind::Rhythm, "drops".into(), 0.9, &drops);
        }
    }
    // the loose flame of a flash
    for i in all() {
        let f = &infos[i];
        if !w.used[i] && f.diag < 16.0 && f.rm > 70.0 && f.rm < 90.0 && f.bins <= 2 && (f.y.atan2(f.x) + PI * 3.0 / 4.0).abs() < 0.5 {
            w.used[i] = true;
        }
    }

    // the frame
    let mut frame_candidates: Vec<usize> = all().filter(|&i| !w.used[i] && infos[i].bins >= 8 && infos[i].diag >= 38.0 && infos[i].rm < 72.0).collect();
    if frame_candidates.is_empty() {
        frame_candidates = all().filter(|&i| !w.used[i] && infos[i].diag >= 38.0 && infos[i].rm < 72.0).collect();
    }
    frame_candidates.sort_by(|&a, &b| infos[b].diag.partial_cmp(&infos[a].diag).unwrap_or(std::cmp::Ordering::Equal));
    let Some(&f0) = frame_candidates.first() else {
        return Recognition { seal: None, parts: w.parts, warnings: vec!["The frame is missing: draw the big shape around the centre.".into()] };
    };
    let big = &infos[f0];
    let (rx, mut ry) = (big.w / 2.0, big.h / 2.0);
    let mut frame: Vec<usize> = frame_candidates.iter().copied().filter(|&i| i == f0 || (infos[i].diag >= 0.72 * big.diag && infos[i].bins >= 8)).collect();
    for i in all() {
        if w.used[i] || frame.contains(&i) {
            continue;
        }
        let s = &infos[i];
        let inside = s.x0 > big.x0 - 6.0 && s.x1 < big.x1 + 6.0 && s.y0 > big.y0 - 6.0 && s.y1 < big.y1 + 6.0;
        if inside && s.y.abs() > 0.45 * ry && s.len >= 0.9 * rx.min(46.0) && s.w > s.h * 1.6 {
            frame.push(i); // the chord of a disc, the arc of a mantle
        } else if inside && s.y.abs() < 5.0 && s.h < 8.0 && s.w >= 1.5 * rx {
            frame.push(i); // the line of a wall
        } else if s.y < big.y0 + 3.0 && s.x.abs() < 12.0 && s.diag < 30.0 && s.diag > 6.0 && s.close < 0.6 * s.diag && s.len > 2.2 * s.diag {
            frame.push(i); // the head of a figure
        }
    }
    let strokes_of = |list: &[usize]| -> Vec<&[Point]> { list.iter().map(|&i| infos[i].pts.as_slice()).collect() };
    let frame_hit = best(&strokes_of(&frame), &refs(&g.form));
    let mut form = Form::parse(&frame_hit.template.id).expect("form templates have form ids");
    if matches!(form, Form::Sphere | Form::Ring | Form::Point) {
        if frame.iter().filter(|&&i| infos[i].bins >= 8).count() >= 2 {
            let open = frame.iter().all(|&i| infos[i].sweep.abs() < 2.0 * PI * 0.955 && infos[i].close > 10.0);
            form = if open { Form::Ring } else { Form::Sphere };
        } else {
            form = Form::Point;
        }
    }
    if form == Form::Point && frame.len() == 1 && rx > 42.0 {
        warnings.push("A single circle is a point. For a sphere, draw two circles.".into());
    }
    spec.form = Some(form);
    w.part(PartKind::Form, form.id().into(), frame_hit.quality, &frame);
    if form == Form::Fan {
        ry = rx;
    }

    // the number marks inside the frame: a diagonal across it splits the wick, a small wave leaps
    let mut mark: Option<(Number, usize)> = None;
    for i in all() {
        if w.used[i] || frame.contains(&i) {
            continue;
        }
        let s = &infos[i];
        let inside = s.x0 > big.x0 - 3.0 && s.x1 < big.x1 + 3.0 && s.y0 > big.y0 - 3.0 && s.y1 < big.y1 + 3.0;
        if !inside || mark.is_some() {
            continue;
        }
        if s.w > 0.55 * rx && s.h > 0.55 * ry && s.diag > 0.8 * rx && s.len < 1.15 * s.diag && s.x.abs() < 0.25 * rx && s.y.abs() < 0.25 * ry {
            mark = Some((Number::Split, i));
        } else if s.w > 12.0 && s.w < 34.0 && s.h < 12.0 && s.len > 1.15 * s.w && s.x > 0.3 * rx && s.y < -0.12 * ry {
            mark = Some((Number::Leap, i));
        }
    }
    if let Some((number, i)) = mark {
        spec.number = Some(number);
        let label = if number == Number::Split { "split" } else { "leap" };
        w.part(PartKind::Number, label.into(), 0.9, &[i]);
    }

    // the zones
    let (mut z_verb, mut z_hour, mut z_matter, mut z_size, mut z_path, mut z_force, mut z_foot) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    let fan = form == Form::Fan;
    let wide = rx > 1.3 * ry || fan;
    for i in all() {
        if w.used[i] {
            continue;
        }
        let s = &infos[i];
        let t = s.y / ry;
        let inside_frame = s.x0 > -rx - 3.0 && s.x1 < rx + 3.0 && s.y0 > -ry - 3.0 - if fan { 10.0 } else { 0.0 } && s.y1 < ry + 3.0;
        if s.x.abs() < 16.0 && s.y > -ry - 13.0 && s.y < -ry + 4.5 {
            z_size.push(i);
        } else if inside_frame && (s.x / rx) * (s.x / rx) + t * t < 1.05 {
            if wide {
                if s.x < -0.3 * rx {
                    z_verb.push(i)
                } else if s.x > 0.3 * rx {
                    z_matter.push(i)
                } else {
                    z_hour.push(i)
                }
            } else if t < -0.42 {
                z_verb.push(i)
            } else if t > if fan { 0.35 } else { 0.5 } {
                z_matter.push(i)
            } else {
                z_hour.push(i)
            }
        } else if s.x > rx * 0.8 && s.y.abs() < 18f64.max(0.5 * ry) {
            z_path.push(i);
        } else if s.x < -rx * 0.8 && s.y.abs() < 42.0 {
            z_force.push(i);
        } else if s.y > ry * 0.9 && s.x.abs() < 48.0 {
            z_foot.push(i);
        }
    }

    // the Hour, and how many times it is written
    if !z_hour.is_empty() {
        let hit = best(&strokes_of(&z_hour), &refs(&g.hour));
        let mut chosen = (hit.template.id.clone(), hit.distance, hit.quality, 1usize);
        let centres: [&[[f64; 2]]; 2] = [&[[-11.0, 2.0], [11.0, 2.0]], &[[-12.0, 7.0], [12.0, 7.0], [0.0, -8.0]]];
        for centres in centres {
            let mut groups: Vec<Vec<usize>> = vec![vec![]; centres.len()];
            for &i in &z_hour {
                let mut nearest = (0, f64::MAX);
                for (k, c) in centres.iter().enumerate() {
                    let d = (infos[i].x - c[0]).hypot(infos[i].y - c[1]);
                    if d < nearest.1 {
                        nearest = (k, d);
                    }
                }
                groups[nearest.0].push(i);
            }
            if groups.iter().any(|g| g.is_empty()) {
                continue;
            }
            let hits: Vec<_> = groups.iter().map(|grp| best(&strokes_of(grp), &refs(&g.hour))).collect();
            if !hits.iter().all(|h| h.template.id == hits[0].template.id) {
                continue;
            }
            let d = hits.iter().map(|h| h.distance).sum::<f64>() / hits.len() as f64;
            let q = hits.iter().map(|h| h.quality).sum::<f64>() / hits.len() as f64;
            let count = centres.len();
            if d + 0.35 * (count as f64 - 1.0) < chosen.1 + 0.35 * (chosen.3 as f64 - 1.0) {
                chosen = (hits[0].template.id.clone(), d, q, count);
            }
        }
        let hour = Hour::parse(&chosen.0).expect("hour templates have hour ids");
        spec.hour = Some(hour);
        if chosen.3 > 1 && spec.number.is_none() {
            spec.number = Some(if chosen.3 == 2 { Number::Two } else { Number::Three });
        }
        let label = format!("{}{}", hour.name().to_lowercase(), if chosen.3 > 1 { format!(" × {}", chosen.3) } else { String::new() });
        w.part(PartKind::Hour, label, chosen.2, &z_hour);
    }

    // the verb and its grade (a line under it is mild, two of it side by side are strong)
    if !z_verb.is_empty() {
        let mut underline = None;
        if z_verb.len() > 1 {
            let mut low = z_verb[0];
            for &i in &z_verb {
                if infos[i].y > infos[low].y {
                    low = i;
                }
            }
            let others_bottom = z_verb.iter().filter(|&&i| i != low).map(|&i| infos[i].y1).fold(f64::MIN, f64::max);
            if infos[low].w > 3.0 * infos[low].h && infos[low].w > 5.0 && infos[low].y0 > others_bottom - 1.0 {
                underline = Some(low);
            }
        }
        let templates: Vec<&Template> = g.verb.iter().filter(|t| t.grade != Some(Grade::Mild)).collect();
        let body: Vec<usize> = z_verb.iter().copied().filter(|&i| Some(i) != underline).collect();
        let hit = best(&strokes_of(&body), &templates);
        let mut grade = hit.template.grade.unwrap_or(Grade::Normal);
        if underline.is_some() {
            grade = if grade == Grade::Strong { Grade::Strong } else { Grade::Mild };
        }
        let verb = Verb::parse(&hit.template.id).expect("verb templates have verb ids");
        spec.verb = Some(verb);
        if grade != Grade::Normal {
            spec.grade = Some(grade);
        }
        let label = format!("{}{}", verb.id(), if grade != Grade::Normal { format!(" {}", grade.id()) } else { String::new() });
        w.part(PartKind::Verb, label, hit.quality, &z_verb);
    }
    if !z_matter.is_empty() {
        let hit = best(&strokes_of(&z_matter), &refs(&g.matter));
        spec.matter = Matter::parse(&hit.template.id);
        w.part(PartKind::Matter, hit.template.id.clone(), hit.quality, &z_matter);
    }
    if !z_size.is_empty() {
        let hit = best(&strokes_of(&z_size), &refs(&g.size));
        spec.size = Size::parse(&hit.template.id);
        w.part(PartKind::Size, hit.template.id.clone(), hit.quality, &z_size);
    }
    if !z_path.is_empty() {
        let hit = best(&strokes_of(&z_path), &refs(&g.path));
        spec.path = Path::parse(&hit.template.id);
        let speed = hit.template.speed.unwrap_or(Speed::Normal);
        if speed != Speed::Normal {
            spec.speed = Some(speed);
        }
        let label = format!("{}{}", hit.template.id, if speed != Speed::Normal { format!(" {}", speed.id()) } else { String::new() });
        w.part(PartKind::Path, label, hit.quality, &z_path);
    }
    if !z_force.is_empty() {
        z_force.sort_by(|&a, &b| infos[a].y.partial_cmp(&infos[b].y).unwrap_or(std::cmp::Ordering::Equal));
        let mut groups: Vec<(Vec<usize>, f64)> = Vec::new();
        for &i in &z_force {
            match groups.last_mut() {
                Some(c) if infos[i].y0 < c.1 + 5.0 => {
                    c.0.push(i);
                    c.1 = c.1.max(infos[i].y1);
                }
                _ => groups.push((vec![i], infos[i].y1)),
            }
        }
        for (list, _) in groups {
            let hit = best(&strokes_of(&list), &refs(&g.force));
            let force = Force::parse(&hit.template.id).expect("force templates have force ids");
            if !spec.force.contains(&force) {
                spec.force.push(force);
            }
            w.part(PartKind::Force, force.id().into(), hit.quality, &list);
        }
    }
    if !z_foot.is_empty() {
        let mut feet: Vec<usize> = Vec::new();
        for &i in &z_foot {
            let s = &infos[i];
            if s.w < 6.0 && s.h > 5.0 && s.x.abs() < 6.0 && s.y0 < ry + 9.0 {
                w.used[i] = true; // the stem that joins the frame to the foot
            } else {
                feet.push(i);
            }
        }
        feet.sort_by(|&a, &b| infos[a].x0.partial_cmp(&infos[b].x0).unwrap_or(std::cmp::Ordering::Equal));
        let mut groups: Vec<(Vec<usize>, f64)> = Vec::new();
        for &i in &feet {
            match groups.last_mut() {
                Some(c) if infos[i].x0 < c.1 + 3.5 => {
                    c.0.push(i);
                    c.1 = c.1.max(infos[i].x1);
                }
                _ => groups.push((vec![i], infos[i].x1)),
            }
        }
        for (list, _) in groups.into_iter().take(2) {
            let hit = best(&strokes_of(&list), &refs(&g.foot));
            if hit.template.kind == Some(FootKind::Anchor) {
                spec.anchor = Anchor::parse(&hit.template.id);
                w.part(PartKind::Anchor, hit.template.id.clone(), hit.quality, &list);
            } else {
                spec.filter = Filter::parse(&hit.template.id);
                w.part(PartKind::Filter, hit.template.id.clone(), hit.quality, &list);
            }
        }
    }
    if !spark.is_empty() {
        let hit = best(&strokes_of(&spark), &refs(&g.spark));
        spec.spark = Spark::parse(&hit.template.id);
        w.part(PartKind::Spark, hit.template.id.clone(), hit.quality, &spark);
    }

    if spec.hour.is_none() {
        warnings.push("The Hour is missing: draw the rune in the centre of the frame.".into());
    }
    for p in &w.parts {
        if p.quality < 0.35 {
            warnings.push(format!("I could not read the {} well (it looks like \"{}\").", p.kind.name(), p.label));
        }
    }
    Recognition { seal: spec.seal(), parts: w.parts, warnings }
}

/// Reads the mark drawn between two seals of a chain: two bars (the end of the wick lights the next), a cross (a hit lights it) or a droplet
/// (each drop does). `None` when nothing was drawn or it looks like none of them. The seals themselves are read one on each pad, see `chain`.
pub fn recognise_link(strokes: &[Stroke]) -> Option<(LinkKind, f64)> {
    let clouds: Vec<Vec<Point>> = strokes.iter().filter(|s| !s.is_empty()).map(|s| s.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect()).collect();
    if clouds.is_empty() {
        return None;
    }
    let refs: Vec<&[Point]> = clouds.iter().map(|c| c.as_slice()).collect();
    let g = glyphs();
    let hit = best(&refs, &g.link.iter().collect::<Vec<_>>());
    if hit.quality < 0.3 {
        return None;
    }
    LinkKind::parse(&hit.template.id).map(|kind| (kind, hit.quality))
}

/// The seal `next` chained to the end of the chain of `first` (the last seal it lights): `A >end(B)` joined with a hit and `C` gives `A >end(B >hit(C))`.
pub fn chain_join(first: &Seal, kind: LinkKind, next: Seal) -> Seal {
    fn last(seal: &mut Seal) -> &mut Seal {
        if seal.links.is_empty() { seal } else { last(&mut seal.links.last_mut().expect("it has a link").seal) }
    }
    let mut joined = first.clone();
    last(&mut joined).links.push(Link { kind, seal: next });
    joined
}

/// The templates, for a game that draws the runes itself (the guide of the pad).
pub fn template_count() -> usize {
    let g = glyphs::glyphs();
    g.hour.len() + g.verb.len() + g.matter.len() + g.size.len() + g.form.len() + g.path.len() + g.force.len() + g.foot.len() + g.spark.len() + g.link.len()
}
