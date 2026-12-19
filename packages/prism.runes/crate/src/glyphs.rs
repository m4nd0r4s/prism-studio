//! The drawings of the runes (the templates) and the point-cloud matcher that compares strokes with them ($P recogniser, 32 points).
//! `data/glyphs.json` is made from the drawings of the vault by `vault/_ferramentas/magia-horas/exportar-moldes.js`: each template is
//! the strokes of a rune, sampled one unit apart in the units of the seal pad (the guide circle of the wick has radius 84).
use crate::lang::*;
use serde::Deserialize;
use std::sync::OnceLock;

pub const N: usize = 32;
pub type Point = [f64; 2];
pub type Cloud = [Point; N];

fn hypot(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Strokes as a cloud of 32 points: resampled, scaled to a unit box and centred on their centre of mass.
pub fn cloud_of(strokes: &[&[Point]]) -> Cloud {
    let mut dense: Vec<Point> = Vec::new();
    for s in strokes {
        if s.len() == 1 {
            dense.push(s[0]);
            continue;
        }
        for i in 1..s.len() {
            let (a, b) = (s[i - 1], s[i]);
            let n = ((hypot(a, b) / 0.5).round() as usize).max(1);
            for k in 0..n {
                let t = k as f64 / n as f64;
                dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        if let Some(last) = s.last() {
            dense.push(*last);
        }
    }
    if dense.is_empty() {
        dense.push([0.0, 0.0]);
    }
    let mut pts = [[0.0; 2]; N];
    for (i, p) in pts.iter_mut().enumerate() {
        *p = dense[((i * (dense.len() - 1)) as f64 / (N - 1) as f64).round() as usize];
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &pts {
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        y0 = y0.min(p[1]);
        y1 = y1.max(p[1]);
    }
    let scale = {
        let s = (x1 - x0).max(y1 - y0);
        if s == 0.0 { 1.0 } else { s }
    };
    let (mut cx, mut cy) = (0.0, 0.0);
    for p in pts.iter_mut() {
        p[0] = (p[0] - x0) / scale;
        p[1] = (p[1] - y0) / scale;
        cx += p[0];
        cy += p[1];
    }
    cx /= N as f64;
    cy /= N as f64;
    for p in pts.iter_mut() {
        p[0] -= cx;
        p[1] -= cy;
    }
    pts
}

fn cloud_distance(a: &Cloud, b: &Cloud, start: usize) -> f64 {
    let mut taken = [false; N];
    let mut sum = 0.0;
    let mut i = start;
    loop {
        let (mut best, mut at) = (f64::MAX, 0);
        for j in 0..N {
            if !taken[j] {
                let d = hypot(a[i], b[j]);
                if d < best {
                    best = d;
                    at = j;
                }
            }
        }
        taken[at] = true;
        sum += (1.0 - ((i + N - start) % N) as f64 / N as f64) * best;
        i = (i + 1) % N;
        if i == start {
            break;
        }
    }
    sum
}

/// What a rune is, apart from its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FootKind {
    Anchor,
    Filter,
}

/// A rune drawing as a point cloud.
#[derive(Clone, Debug)]
pub struct Template {
    pub id: String,
    pub grade: Option<Grade>,
    pub speed: Option<Speed>,
    pub kind: Option<FootKind>,
    pub cloud: Cloud,
    /// The drawing as it was made (for showing the rune again).
    pub strokes: Vec<Vec<Point>>,
}

/// The best template for some strokes: its distance (smaller is better), its quality 0 to 1, and which one it is.
#[derive(Clone, Copy, Debug)]
pub struct Hit<'a> {
    pub distance: f64,
    pub quality: f64,
    pub template: &'a Template,
}

/// Compares the strokes with every template and takes the nearest.
pub fn best<'a>(strokes: &[&[Point]], templates: &[&'a Template]) -> Hit<'a> {
    let cloud = cloud_of(strokes);
    let mut hit: Option<(f64, &'a Template)> = None;
    for t in templates {
        let mut d = f64::MAX;
        for start in (0..N).step_by(5) {
            d = d.min(cloud_distance(&cloud, &t.cloud, start)).min(cloud_distance(&t.cloud, &cloud, start));
        }
        if hit.is_none_or(|(best, _)| d < best) {
            hit = Some((d, t));
        }
    }
    let (distance, template) = hit.expect("a category has templates");
    Hit { distance, quality: (1.12 - distance / 3.2).clamp(0.0, 1.0), template }
}

/// The templates of each part of a seal.
pub struct Glyphs {
    pub hour: Vec<Template>,
    pub verb: Vec<Template>,
    pub matter: Vec<Template>,
    pub size: Vec<Template>,
    pub form: Vec<Template>,
    pub path: Vec<Template>,
    pub force: Vec<Template>,
    pub foot: Vec<Template>,
    pub spark: Vec<Template>,
    pub link: Vec<Template>,
}

#[derive(Deserialize)]
struct RawTemplate {
    k: String,
    #[serde(default)]
    grade: Option<String>,
    #[serde(default)]
    speed: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    strokes: Vec<Vec<Point>>,
}

#[derive(Deserialize)]
struct RawGlyphs {
    hour: Vec<RawTemplate>,
    verb: Vec<RawTemplate>,
    matter: Vec<RawTemplate>,
    size: Vec<RawTemplate>,
    form: Vec<RawTemplate>,
    path: Vec<RawTemplate>,
    force: Vec<RawTemplate>,
    foot: Vec<RawTemplate>,
    spark: Vec<RawTemplate>,
    link: Vec<RawTemplate>,
}

#[derive(Deserialize)]
struct File {
    glyphs: RawGlyphs,
}

fn templates(raw: Vec<RawTemplate>) -> Vec<Template> {
    raw.into_iter()
        .map(|t| {
            let cloud = {
                let strokes: Vec<&[Point]> = t.strokes.iter().map(|s| s.as_slice()).collect();
                cloud_of(&strokes)
            };
            Template {
                cloud,
                grade: t.grade.as_deref().and_then(Grade::parse),
                speed: t.speed.as_deref().and_then(Speed::parse),
                kind: t.kind.as_deref().map(|k| if k == "anchor" { FootKind::Anchor } else { FootKind::Filter }),
                id: t.k,
                strokes: t.strokes,
            }
        })
        .collect()
}

/// The templates, read once from `data/glyphs.json`.
pub fn glyphs() -> &'static Glyphs {
    static GLYPHS: OnceLock<Glyphs> = OnceLock::new();
    GLYPHS.get_or_init(|| {
        let file: File = serde_json::from_str(include_str!("../data/glyphs.json")).expect("data/glyphs.json is made by exportar-moldes.js");
        let g = file.glyphs;
        Glyphs {
            hour: templates(g.hour),
            verb: templates(g.verb),
            matter: templates(g.matter),
            size: templates(g.size),
            form: templates(g.form),
            path: templates(g.path),
            force: templates(g.force),
            foot: templates(g.foot),
            spark: templates(g.spark),
            link: templates(g.link),
        }
    })
}

impl Glyphs {
    /// The drawing of a rune of a kind ("hour", "verb", "matter", "size", "form", "path", "force", "foot", "spark", "link").
    pub fn strokes(&self, kind: &str, id: &str) -> Option<&[Vec<Point>]> {
        let list = match kind {
            "hour" => &self.hour,
            "verb" => &self.verb,
            "matter" => &self.matter,
            "size" => &self.size,
            "form" => &self.form,
            "path" => &self.path,
            "force" => &self.force,
            "foot" | "anchor" | "filter" => &self.foot,
            "spark" => &self.spark,
            "link" => &self.link,
            _ => return None,
        };
        list.iter().find(|t| t.id == id).map(|t| t.strokes.as_slice())
    }
}
