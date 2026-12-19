//! A seal as one line of text, to keep in a save and to pass through scripts.
//!
//! `hour=ember;form=sphere;size=wide;force=spread;wick=medium;>end(hour=vigour;form=mantle;anchor=self)`
//!
//! `key=value` items split by `;`, the keys in a fixed order, a default left out. `force` joins its runes with `+`. A linked seal is
//! `>kind(seal)` (`end`, `hit`, `drop`). A drawn seal that is kept (a *scribed* seal) starts with `quality=87` (percent): how well it was drawn.
use crate::lang::*;

/// A seal kept in the grimoire: the seal and how well the hand drew it.
#[derive(Clone, PartialEq, Debug)]
pub struct Scribed {
    pub seal: Seal,
    /// 0 to 1; `None` for a seal written without a drawing.
    pub quality: Option<f64>,
}

/// The quality taken for a seal that has none written.
pub const DEFAULT_QUALITY: f64 = 0.7;

impl Scribed {
    pub fn quality_or_default(&self) -> f64 {
        self.quality.unwrap_or(DEFAULT_QUALITY)
    }
    pub fn to_text(&self) -> String {
        match self.quality {
            Some(q) => format!("quality={};{}", (q.clamp(0.0, 1.0) * 100.0).round() as i32, write(&self.seal)),
            None => write(&self.seal),
        }
    }
    pub fn parse(text: &str) -> Result<Scribed, String> {
        let mut items = split_items(text.trim())?;
        let quality = match items.iter().position(|i| i.trim().starts_with("quality=")) {
            Some(at) => {
                let value = items.remove(at).trim();
                let percent: f64 = value["quality=".len()..].trim().parse().map_err(|_| format!("quality is not a number: `{value}`"))?;
                Some((percent / 100.0).clamp(0.0, 1.0))
            }
            None => None,
        };
        Ok(Scribed { seal: seal_from_items(&items)?, quality })
    }
}

/// Splits at `;` outside the parentheses of a link.
fn split_items(text: &str) -> Result<Vec<&str>, String> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return Err("a `)` without its `(`".into());
                }
            }
            ';' if depth == 0 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("a `(` without its `)`".into());
    }
    out.push(&text[start..]);
    out.retain(|s| !s.trim().is_empty());
    Ok(out)
}

fn seal_from_items(items: &[&str]) -> Result<Seal, String> {
    let mut hour = None;
    let mut rest: Vec<(&str, &str)> = Vec::new();
    let mut links = Vec::new();
    for item in items {
        let item = item.trim();
        if let Some(link) = item.strip_prefix('>') {
            let open = link.find('(').ok_or_else(|| format!("a link needs `(`: `{item}`"))?;
            let kind = LinkKind::parse(&link[..open]).ok_or_else(|| format!("unknown link `{}`", &link[..open]))?;
            let inner = link[open + 1..].strip_suffix(')').ok_or_else(|| format!("a link needs its `)`: `{item}`"))?;
            links.push(Link { kind, seal: seal_from_items(&split_items(inner)?)? });
        } else {
            let (key, value) = item.split_once('=').ok_or_else(|| format!("expected key=value, found `{item}`"))?;
            if key == "hour" {
                hour = Some(Hour::parse(value).ok_or_else(|| format!("unknown hour `{value}`"))?);
            } else {
                rest.push((key, value));
            }
        }
    }
    let mut s = Seal::new(hour.ok_or("a seal needs its hour (hour=ember)")?);
    for (key, value) in rest {
        macro_rules! set {
            ($field:ident, $ty:ident) => {
                s.$field = $ty::parse(value).ok_or_else(|| format!("unknown {key} `{value}`"))?
            };
        }
        match key {
            "verb" => set!(verb, Verb),
            "grade" => set!(grade, Grade),
            "matter" => s.matter = Some(Matter::parse(value).ok_or_else(|| format!("unknown matter `{value}`"))?),
            "form" => set!(form, Form),
            "size" => set!(size, Size),
            "wick" => set!(wick, Wick),
            "number" => set!(number, Number),
            "path" => s.path = Some(Path::parse(value).ok_or_else(|| format!("unknown path `{value}`"))?),
            "speed" => set!(speed, Speed),
            "force" => {
                s.force = value.split('+').filter(|f| !f.is_empty()).map(|f| Force::parse(f).ok_or_else(|| format!("unknown force `{f}`"))).collect::<Result<_, _>>()?;
            }
            "rhythm" => set!(rhythm, Rhythm),
            "anchor" => set!(anchor, Anchor),
            "filter" => set!(filter, Filter),
            "spark" => set!(spark, Spark),
            "delay" => s.delay = value.parse().map_err(|_| format!("delay is not a number: `{value}`"))?,
            "knot" => s.knot = value == "1" || value == "true",
            _ => return Err(format!("unknown key `{key}`")),
        }
    }
    s.links = links;
    Ok(s)
}

/// The text of a seal (without a quality).
pub fn write(seal: &Seal) -> String {
    let mut o = vec![format!("hour={}", seal.hour.id())];
    if seal.verb != Verb::Give {
        o.push(format!("verb={}", seal.verb.id()));
    }
    if seal.grade != Grade::Normal {
        o.push(format!("grade={}", seal.grade.id()));
    }
    if let Some(m) = seal.matter {
        o.push(format!("matter={}", m.id()));
    }
    if seal.form != Form::Point {
        o.push(format!("form={}", seal.form.id()));
    }
    if seal.size != Size::Normal {
        o.push(format!("size={}", seal.size.id()));
    }
    if seal.wick != Wick::Flash {
        o.push(format!("wick={}", seal.wick.id()));
    }
    if seal.number != Number::One {
        o.push(format!("number={}", seal.number.id()));
    }
    if let Some(p) = seal.path {
        o.push(format!("path={}", p.id()));
    }
    if seal.speed != Speed::Normal {
        o.push(format!("speed={}", seal.speed.id()));
    }
    if !seal.force.is_empty() {
        o.push(format!("force={}", seal.force.iter().map(|f| f.id()).collect::<Vec<_>>().join("+")));
    }
    if seal.rhythm != Rhythm::Steady {
        o.push(format!("rhythm={}", seal.rhythm.id()));
    }
    if seal.anchor != Anchor::Hand {
        o.push(format!("anchor={}", seal.anchor.id()));
    }
    if seal.filter != Filter::All {
        o.push(format!("filter={}", seal.filter.id()));
    }
    if seal.spark != Spark::Now {
        o.push(format!("spark={}", seal.spark.id()));
    }
    if seal.delay != 0 {
        o.push(format!("delay={}", seal.delay));
    }
    if seal.knot {
        o.push("knot=1".into());
    }
    for l in &seal.links {
        o.push(format!(">{}({})", l.kind.id(), write(&l.seal)));
    }
    o.join(";")
}

/// Reads a seal from text (a `quality=` item is accepted and ignored).
pub fn parse(text: &str) -> Result<Seal, String> {
    Scribed::parse(text).map(|s| s.seal)
}
