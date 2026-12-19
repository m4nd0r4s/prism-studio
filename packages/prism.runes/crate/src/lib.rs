//! `prism.runes`: the language of drawn seals ("Magia das Horas"). A runtime package with no pictures and no fight:
//!
//! * `lang`: the data of a seal (`Seal`, its chain of `Link`s) and the rules (`heat`, `power`, `load`/`count`, `stability`, circles, saturation);
//! * `recognise`: strokes drawn on a pad in, a `Seal` out, with the quality of each part and what could not be read;
//! * `text`: a seal as one line of text (and `Scribed`: a seal kept with how well it was drawn), for saves and scripts;
//! * `read`: what a seal says in plain English; `misread`: what the world reads when a seal fails;
//! * the Gobo module `runes` (below) and `RunePad`, the resource that gathers the strokes of the pad.
//!
//! A game draws the pad (the strokes come from the pointer), asks `pad_read` for the seal, keeps the text it gives, and casts from
//! that text: `heat` is the cost, `stability` the chance, `misread` what happens when the chance fails, `saturation`/`level` what the
//! target gets. Everything a script gets is plain numbers and text.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

pub mod glyphs;
pub mod lang;
pub mod misread;
pub mod read;
pub mod recognise;
pub mod text;

pub use lang::{Context, Hand, Hour, Level, Mode, Seal};
pub use recognise::{PAD_HALF, Recognition, Stroke, WICK_RADIUS, chain_join, recognise, recognise_link};
pub use text::Scribed;

/// The strokes drawn on the pad so far, and what was last read from them.
#[derive(Resource, Default)]
pub struct RunePad {
    pub strokes: Vec<Stroke>,
    open: bool,
    pub last: Option<Recognition>,
}

impl RunePad {
    pub fn begin(&mut self) {
        self.end();
        self.strokes.push(Vec::new());
        self.open = true;
        self.last = None;
    }
    /// Adds a point to the stroke being drawn (a point nearer than 0.6 to the last one is dropped), starting a stroke if none is open.
    pub fn point(&mut self, x: f32, y: f32) {
        if !self.open {
            self.begin();
        }
        let stroke = self.strokes.last_mut().expect("a stroke is open");
        if stroke.last().is_none_or(|p| (p[0] - x).hypot(p[1] - y) > 0.6) {
            stroke.push([x, y]);
        }
        self.last = None;
    }
    pub fn end(&mut self) {
        self.open = false;
        if self.strokes.last().is_some_and(|s| s.is_empty()) {
            self.strokes.pop();
        }
    }
    pub fn clear(&mut self) {
        *self = RunePad::default();
    }
    pub fn undo(&mut self) {
        self.end();
        self.strokes.pop();
        self.last = None;
    }
    /// Reads the strokes (and keeps the reading).
    pub fn read(&mut self) -> &Recognition {
        self.end();
        self.last.insert(recognise(&self.strokes))
    }
    /// The strokes as text: points `x,y` split by a space, strokes by `;`.
    pub fn dump(&self) -> String {
        self.strokes.iter().map(|s| s.iter().map(|p| format!("{:.1},{:.1}", p[0], p[1])).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(";")
    }
    pub fn load(&mut self, text: &str) {
        self.clear();
        for stroke in text.split(';').filter(|s| !s.trim().is_empty()) {
            let points: Vec<[f32; 2]> = stroke
                .split_whitespace()
                .filter_map(|p| {
                    let (x, y) = p.split_once(',')?;
                    Some([x.parse().ok()?, y.parse().ok()?])
                })
                .collect();
            if !points.is_empty() {
                self.strokes.push(points);
            }
        }
    }
}

/// The seal of a script's text, or a warning and `None`.
fn scribed(text: &str) -> Option<Scribed> {
    match Scribed::parse(text) {
        Ok(s) => Some(s),
        Err(e) => {
            warn!("prism.runes: not a seal: {e} (`{text}`)");
            None
        }
    }
}

/// The `key=value` items of the seal itself (before any chain), without the quality.
pub fn head_items(seal: &str) -> Vec<(&str, &str)> {
    let head = seal.split('>').next().unwrap_or("");
    head.split(';').filter_map(|item| item.split_once('=')).filter(|(k, _)| *k != "quality").collect()
}

/// The runes a seal is written with, as `kind:id` (its Hour, verb and frame always, then what else is written).
pub fn rune_ids_of(seal: &str) -> Vec<String> {
    let items = head_items(seal);
    let value = |key: &str| items.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
    let mut out = vec![];
    let Some(hour) = value("hour") else { return out };
    out.push(format!("hour:{hour}"));
    out.push(format!("verb:{}", value("verb").unwrap_or("give")));
    out.push(format!("form:{}", value("form").unwrap_or("point")));
    for key in ["matter", "size", "wick", "number", "path", "rhythm", "anchor", "filter", "spark"] {
        if let Some(v) = value(key) {
            out.push(format!("{key}:{v}"));
        }
    }
    if let Some(forces) = value("force") {
        out.extend(forces.split('+').map(|f| format!("force:{f}")));
    }
    out
}

/// The drawing of a rune as pad text, fitted to the box -1 to 1.
pub fn glyph_text(kind: &str, id: &str) -> String {
    if kind == "wick" {
        let quarters = match id {
            "short" => 1.0,
            "medium" => 2.0,
            "long" => 3.0,
            "vigil" => 3.98,
            _ => return String::new(),
        };
        let start = -135.0f32.to_radians();
        let points: Vec<String> = (0..=24).map(|i| {
            let a = start + quarters * std::f32::consts::FRAC_PI_2 * i as f32 / 24.0;
            format!("{:.2},{:.2}", a.cos() * 0.9, a.sin() * 0.9)
        }).collect();
        return points.join(" ");
    }
    let Some(strokes) = glyphs::glyphs().strokes(kind, id) else { return String::new() };
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in strokes.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let half = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 2.0).max(0.001);
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    strokes.iter().map(|s| s.iter().map(|p| format!("{:.2},{:.2}", (p[0] - mid[0]) / half, (p[1] - mid[1]) / half)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(";")
}

fn context(home_hour: i64) -> Context {
    Context { home_hour: (home_hour >= 0).then_some(home_hour as i32), ..Default::default() }
}

fn hour_of(id: &str) -> Option<Hour> {
    Hour::parse(id)
}

fn circle_of(circle: i64) -> i32 {
    circle.clamp(1, 7) as i32
}

pub struct RunesApi;

fn with_pad<T>(ctx: &mut HostCtx, f: impl FnOnce(&mut RunePad) -> T) -> T {
    f(&mut ctx.world().resource_mut::<RunePad>())
}

/// Drawn seals: the pad that gathers strokes, the reader, and the rules a cast needs.
#[gobo::module(name = "runes", ctx = HostCtx)]
impl RunesApi {
    // ---- the pad
    /// A pen touches the pad: a new stroke begins.
    pub fn pad_begin(ctx: &mut HostCtx) {
        with_pad(ctx, |p| p.begin());
    }
    /// The pen moves to a point of the pad, in pad units (centre 0 0, y down, `pad_half` to each side).
    pub fn pad_point(ctx: &mut HostCtx, x: f64, y: f64) {
        with_pad(ctx, |p| p.point(x as f32, y as f32));
    }
    /// The pen lifts: the stroke is done.
    pub fn pad_end(ctx: &mut HostCtx) {
        with_pad(ctx, |p| p.end());
    }
    pub fn pad_undo(ctx: &mut HostCtx) {
        with_pad(ctx, |p| p.undo());
    }
    pub fn pad_clear(ctx: &mut HostCtx) {
        with_pad(ctx, |p| p.clear());
    }
    /// How many strokes are on the pad.
    pub fn pad_strokes(ctx: &mut HostCtx) -> i64 {
        with_pad(ctx, |p| p.strokes.len() as i64)
    }
    /// Half the width of the pad in pad units (109.375), and the radius of the guide circle the wick is drawn on (84).
    pub fn pad_half(_ctx: &mut HostCtx) -> f64 {
        PAD_HALF
    }
    pub fn guide_radius(_ctx: &mut HostCtx) -> f64 {
        WICK_RADIUS
    }
    /// Reads the strokes: the seal as text with its `quality=` (how well it was drawn), or "" when there is no seal to read. Ask
    /// `pad_warnings` and `pad_parts` after it.
    pub fn pad_read(ctx: &mut HostCtx) -> String {
        with_pad(ctx, |p| {
            let r = p.read();
            match &r.seal {
                Some(seal) => Scribed { seal: seal.clone(), quality: Some(r.quality()) }.to_text(),
                None => String::new(),
            }
        })
    }
    /// Reads the pad as the mark between two seals of a chain: `end` (two bars), `hit` (a cross) or `drop` (a droplet), "" when it is none of them.
    pub fn pad_link(ctx: &mut HostCtx) -> String {
        with_pad(ctx, |p| {
            p.end();
            recognise_link(&p.strokes).map_or(String::new(), |(kind, _)| kind.id().to_string())
        })
    }
    /// The seal `next` chained to the end of the chain of `first` by a mark (`end`, `hit` or `drop`): the text of the whole chain, "" when something is not a seal.
    pub fn chain_join(_ctx: &mut HostCtx, first: String, kind: String, next: String) -> String {
        let (Some(a), Some(b), Some(kind)) = (scribed(&first), scribed(&next), lang::LinkKind::parse(&kind)) else { return String::new() };
        let quality = match (a.quality, b.quality) {
            (Some(x), Some(y)) => Some((x + y) / 2.0),
            (x, y) => x.or(y),
        };
        Scribed { seal: recognise::chain_join(&a.seal, kind, b.seal), quality }.to_text()
    }
    /// How well the last reading was drawn, 0 to 1.
    pub fn pad_quality(ctx: &mut HostCtx) -> f64 {
        with_pad(ctx, |p| p.last.as_ref().map_or(0.0, |r| r.quality()))
    }
    /// What the last reading could not read, a line each ("The frame is missing: ...").
    pub fn pad_warnings(ctx: &mut HostCtx) -> String {
        with_pad(ctx, |p| p.last.as_ref().map_or(String::new(), |r| r.warnings.join("\n")))
    }
    /// The parts of the last reading, a line each: `kind|what it was read as|percent|strokes` (the strokes are numbers from 0, split by commas).
    pub fn pad_parts(ctx: &mut HostCtx) -> String {
        with_pad(ctx, |p| {
            p.last
                .as_ref()
                .map(|r| {
                    r.parts
                        .iter()
                        .map(|part| {
                            let strokes = part.strokes.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",");
                            format!("{}|{}|{}|{}", part.kind.name(), part.label, (part.quality * 100.0).round() as i32, strokes)
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default()
        })
    }
    /// The strokes of the pad as text, and the way back (to replay a drawing).
    pub fn pad_dump(ctx: &mut HostCtx) -> String {
        with_pad(ctx, |p| p.dump())
    }
    pub fn pad_load(ctx: &mut HostCtx, text: String) {
        with_pad(ctx, |p| p.load(&text));
    }
    /// One stroke of the pad as text (points `x,y` split by spaces), empty when there is no such stroke: to draw each stroke in the colour of the part it was read as.
    pub fn pad_stroke(ctx: &mut HostCtx, index: i64) -> String {
        with_pad(ctx, |p| {
            usize::try_from(index).ok().and_then(|i| p.strokes.get(i)).map(|s| s.iter().map(|q| format!("{:.1},{:.1}", q[0], q[1])).collect::<Vec<_>>().join(" ")).unwrap_or_default()
        })
    }

    // ---- a seal as text
    /// The text is a seal that can be read.
    pub fn valid(_ctx: &mut HostCtx, seal: String) -> bool {
        Scribed::parse(&seal).is_ok()
    }
    /// The value of one item of the text of the seal ("form" gives "sphere"), empty when it is not written (a default). Only the seal itself, not its chain.
    pub fn field(_ctx: &mut HostCtx, seal: String, key: String) -> String {
        head_items(&seal).into_iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()).unwrap_or_default()
    }
    /// How many seals are chained after this one (its direct links), what kind each is (`end`, `hit` or `drop`) and the text of each (a linked seal keeps its own chain).
    pub fn link_count(_ctx: &mut HostCtx, seal: String) -> i64 {
        scribed(&seal).map_or(0, |s| s.seal.links.len() as i64)
    }
    pub fn link_kind(_ctx: &mut HostCtx, seal: String, index: i64) -> String {
        scribed(&seal).and_then(|s| s.seal.links.get(index.max(0) as usize).map(|l| l.kind.id().to_string())).unwrap_or_default()
    }
    pub fn link_seal(_ctx: &mut HostCtx, seal: String, index: i64) -> String {
        scribed(&seal).and_then(|s| s.seal.links.get(index.max(0) as usize).map(|l| text::write(&l.seal))).unwrap_or_default()
    }
    /// What the number rune multiplies the power by in all (two 1.8, three 2.5, split 1.2, leap 1.9, one 1), and how many candles it lights (two 2, three 3, else 1).
    pub fn number_output(_ctx: &mut HostCtx, seal: String) -> f64 {
        scribed(&seal).map_or(1.0, |s| s.seal.number.output())
    }
    pub fn candles(_ctx: &mut HostCtx, seal: String) -> i64 {
        scribed(&seal).map_or(1, |s| match s.seal.number {
            lang::Number::Two => 2,
            lang::Number::Three => 3,
            _ => 1,
        })
    }
    /// The runes the seal is written with, as `kind:id` split by commas: its Hour, its verb and its frame always (the plain verb and the point are runes too),
    /// then what else is written (matter, size, wick, number, path, forces, rhythm, anchor, filter, spark).
    pub fn rune_ids(_ctx: &mut HostCtx, seal: String) -> String {
        rune_ids_of(&seal).join(",")
    }
    /// The drawing of a rune as pad text (strokes split by `;`, points `x,y` by spaces), fitted to the box -1 to 1: `kind` is hour, verb, matter, size, form, path, force, foot or wick.
    /// A wick (short, medium, long, vigil) is the arc of the circle that is turned: a quarter, a half, three quarters, the whole.
    pub fn glyph(_ctx: &mut HostCtx, kind: String, id: String) -> String {
        glyph_text(&kind, &id)
    }
    /// The seal written in its fixed form, quality kept.
    pub fn canonical(_ctx: &mut HostCtx, seal: String) -> String {
        scribed(&seal).map_or(String::new(), |s| s.to_text())
    }
    /// How well the seal was drawn, 0 to 1 (0.7 when it was written and not drawn), and the seal with another quality.
    pub fn quality(_ctx: &mut HostCtx, seal: String) -> f64 {
        scribed(&seal).map_or(0.0, |s| s.quality_or_default())
    }
    pub fn with_quality(_ctx: &mut HostCtx, seal: String, quality: f64) -> String {
        scribed(&seal).map_or(String::new(), |mut s| {
            s.quality = Some(quality.clamp(0.0, 1.0));
            s.to_text()
        })
    }
    /// What the seal says, in plain English.
    pub fn read(_ctx: &mut HostCtx, seal: String) -> String {
        scribed(&seal).map_or(String::new(), |s| read::read(&s.seal))
    }
    /// What the seal does for a Circle: the state, the damage or healing, the time.
    pub fn describe(_ctx: &mut HostCtx, seal: String, circle: i64) -> String {
        scribed(&seal).map_or(String::new(), |s| read::effect(&s.seal, circle_of(circle)))
    }
    /// The Hour of the seal ("ember", "vigour", ...).
    pub fn hour(_ctx: &mut HostCtx, seal: String) -> String {
        scribed(&seal).map_or(String::new(), |s| s.seal.hour.id().to_string())
    }

    // ---- cost, load, stability
    /// The Heat a cast costs (the whole chain), with the discount of the hour of the place (`home_hour` -1: no place; Casca is 8).
    pub fn heat(_ctx: &mut HostCtx, seal: String, home_hour: i64) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(lang::heat(&s.seal, &context(home_hour))))
    }
    /// The Heat an armed seal (one with a spark) holds until it fires: half its cost.
    pub fn armed_hold(_ctx: &mut HostCtx, seal: String, home_hour: i64) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(lang::armed_hold(&s.seal, &context(home_hour))))
    }
    /// The load of the seal (chain included), the runes of its biggest seal, and how many seals it has.
    pub fn load(_ctx: &mut HostCtx, seal: String) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(lang::count(&s.seal).load))
    }
    pub fn rune_count(_ctx: &mut HostCtx, seal: String) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(lang::count(&s.seal).runes))
    }
    pub fn seal_count(_ctx: &mut HostCtx, seal: String) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(lang::count(&s.seal).seals))
    }
    /// The lowest Circle (1 to 7) that can write the seal, and whether it fits a Circle (its runes and seals; the load only lowers the stability).
    pub fn circle_needed(_ctx: &mut HostCtx, seal: String) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(lang::circle_needed(&s.seal)))
    }
    pub fn fits(_ctx: &mut HostCtx, seal: String, circle: i64) -> bool {
        scribed(&seal).is_some_and(|s| {
            let k = lang::count(&s.seal);
            let c = lang::Circle::of(circle_of(circle));
            k.runes <= c.runes && k.seals <= c.seals
        })
    }
    /// The stability (5 to 97, a percent): the chance the world reads the seal right. The calligraphy is the quality of the seal;
    /// `mode` is "formal", "cursive" or "illuminated"; `home_hour` -1: no place.
    pub fn stability(_ctx: &mut HostCtx, seal: String, circle: i64, mode: String, home_hour: i64) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(stability_of(&s, circle, &mode, home_hour, 0.0, 0.0, 0, 0, -1.0)))
    }
    /// The same with the rest of what the hand brings: the art (0 to 1), the real matter at hand (0 to 1), the runes only guessed and unknown,
    /// and the condition of the scroll or object (0 to 100; -1: as new).
    #[allow(clippy::too_many_arguments)]
    pub fn stability_with(_ctx: &mut HostCtx, seal: String, circle: i64, mode: String, home_hour: i64, art: f64, real_matter: f64, guessed: i64, unknown: i64, condition: f64) -> i64 {
        scribed(&seal).map_or(0, |s| i64::from(stability_of(&s, circle, &mode, home_hour, art, real_matter, guessed, unknown, condition)))
    }
    /// True if the world reads the seal right: `roll` is 0 to 1 (a random number) and `stability` the percent.
    pub fn succeeds(_ctx: &mut HostCtx, stability: i64, roll: f64) -> bool {
        lang::succeeds(stability as i32, roll)
    }
    /// The seal the world reads when the writing fails (the same seed gives the same mistake), and what went wrong ("Ember read as Frost").
    pub fn misread(_ctx: &mut HostCtx, seal: String, seed: i64) -> String {
        scribed(&seal).map_or(String::new(), |s| Scribed { seal: misread::misread(&s.seal, seed as u64).seal, quality: s.quality }.to_text())
    }
    pub fn misread_what(_ctx: &mut HostCtx, seal: String, seed: i64) -> String {
        scribed(&seal).map_or(String::new(), |s| misread::misread(&s.seal, seed as u64).what)
    }

    // ---- what a cast does to a target
    /// The saturation of its Hour that one target gathers from the seal over the whole wick (10 makes the light state, 30 the strong one).
    pub fn saturation(_ctx: &mut HostCtx, seal: String, circle: i64) -> f64 {
        scribed(&seal).map_or(0.0, |s| lang::power(&s.seal, circle_of(circle)).per_target)
    }
    /// Damage to one target over the whole wick (negative: it heals).
    pub fn damage(_ctx: &mut HostCtx, seal: String, circle: i64) -> f64 {
        scribed(&seal).map_or(0.0, |s| lang::power(&s.seal, circle_of(circle)).per_target * s.seal.hour.damage_weight())
    }
    /// The power of one application per target, how many targets are reached, the seconds the wick burns (0: a flash) and the area.
    pub fn power(_ctx: &mut HostCtx, seal: String, circle: i64) -> f64 {
        scribed(&seal).map_or(0.0, |s| lang::power(&s.seal, circle_of(circle)).power)
    }
    pub fn targets(_ctx: &mut HostCtx, seal: String) -> f64 {
        scribed(&seal).map_or(0.0, |s| lang::power(&s.seal, 7).targets)
    }
    pub fn duration(_ctx: &mut HostCtx, seal: String) -> f64 {
        scribed(&seal).map_or(0.0, |s| s.seal.wick.seconds())
    }
    pub fn area(_ctx: &mut HostCtx, seal: String) -> f64 {
        scribed(&seal).map_or(0.0, |s| lang::area(&s.seal.resolved()))
    }
    /// Which state a saturation gives: "none", "light" (from 10) or "strong" (from 30).
    pub fn level(_ctx: &mut HostCtx, saturation: f64) -> String {
        Level::of(saturation).id().to_string()
    }
    pub fn light_at(_ctx: &mut HostCtx) -> f64 {
        lang::LIGHT_AT
    }
    pub fn strong_at(_ctx: &mut HostCtx) -> f64 {
        lang::STRONG_AT
    }
    /// The saturation left after `dt` more seconds, `since_touch` seconds after the last touch (it only falls 2 s after, then by 2 a second).
    pub fn saturation_after(_ctx: &mut HostCtx, saturation: f64, since_touch: f64, dt: f64) -> f64 {
        lang::saturation_after(saturation, since_touch, dt)
    }
    /// What the same Hour on the same target again within 10 s gives: 1, then 0.5, then 0.25 (`repeats`: how many came before).
    pub fn callus(_ctx: &mut HostCtx, repeats: i64) -> f64 {
        lang::callus(repeats.max(0) as u32)
    }
    /// Seconds of immunity to every state that takes control away, after one of them (6).
    pub fn control_immunity(_ctx: &mut HostCtx) -> f64 {
        lang::CONTROL_IMMUNITY
    }

    // ---- the Hours
    /// "Ember" for "ember".
    pub fn hour_name(_ctx: &mut HostCtx, hour: String) -> String {
        hour_of(&hour).map_or(String::new(), |h| h.name().to_string())
    }
    /// The same rune turned over: it cancels the state of the other ("frost" for "ember").
    pub fn hour_opposite(_ctx: &mut HostCtx, hour: String) -> String {
        hour_of(&hour).map_or(String::new(), |h| h.opposite().id().to_string())
    }
    /// The hour of the day of its region (0, 2, ..., 22; -1 if it is no Hour).
    pub fn hour_of_day(_ctx: &mut HostCtx, hour: String) -> i64 {
        hour_of(&hour).map_or(-1, |h| i64::from(h.hour_of_day()))
    }
    /// What the Hour does to a creature at a level ("light" or "strong"): "Burning: damage for 3 s".
    pub fn hour_state(_ctx: &mut HostCtx, hour: String, level: String) -> String {
        match (hour_of(&hour), Level::parse(&level)) {
            (Some(h), Some(l)) => h.state(l).to_string(),
            _ => String::new(),
        }
    }
    /// Damage per point of power: Ember 1, Mire 0.8, Frost 0.7, ... Vigour -1 (it heals).
    pub fn hour_damage(_ctx: &mut HostCtx, hour: String) -> f64 {
        hour_of(&hour).map_or(0.0, |h| h.damage_weight())
    }
    /// A strong state of this Hour takes control away (they share one immunity).
    pub fn hour_takes_control(_ctx: &mut HostCtx, hour: String) -> bool {
        hour_of(&hour).is_some_and(|h| h.takes_control())
    }
    /// The twelve Hours in dial order, split by commas.
    pub fn hours(_ctx: &mut HostCtx) -> String {
        Hour::ALL.iter().map(|h| h.id()).collect::<Vec<_>>().join(",")
    }

    // ---- Heat
    /// Heat after `dt` seconds of cooling (10 a second).
    pub fn cooled(_ctx: &mut HostCtx, heat: f64, dt: f64) -> f64 {
        lang::cooled(heat, dt)
    }
    /// The percent of the maximum life that a Heat burns (each point above 100 is 1%; Vigour does not mend it).
    pub fn burn_percent(_ctx: &mut HostCtx, heat: f64) -> f64 {
        lang::burn_percent(heat)
    }
}

#[allow(clippy::too_many_arguments)]
fn stability_of(s: &Scribed, circle: i64, mode: &str, home_hour: i64, art: f64, real_matter: f64, guessed: i64, unknown: i64, condition: f64) -> i32 {
    let hand = Hand {
        circle: circle_of(circle) as u8,
        calligraphy: s.quality_or_default(),
        art,
        mode: Mode::parse(mode).unwrap_or(Mode::Formal),
        real_matter,
        guessed: guessed.max(0) as u32,
        unknown: unknown.max(0) as u32,
        condition: (condition >= 0.0).then_some(condition),
    };
    lang::stability(&s.seal, &hand, &context(home_hour)).value
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.runes: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(RunesApi::module());
        app.init_resource::<RunePad>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `runes` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.runes (made by `cargo test` in crate/): the runes module.\n{}", RunesApi::module().goboi())
}
