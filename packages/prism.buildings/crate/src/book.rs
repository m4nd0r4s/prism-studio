//! What a game writes: the book of shells and kits (`assets/data/buildings.json`).
use std::collections::BTreeMap;

use serde::Deserialize;

use crate::expr::{Num, Scope};

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Box,
    Cylinder,
    Cone,
    Pyramid,
    Dome,
    Ball,
    /// A gable: a triangle (width by height) pulled out along the depth.
    Prism,
    /// A flat round plate (a cylinder; give it a small height).
    Disc,
}

/// How a piece is lit: `plain` takes the light of the day, `glow` shines by itself (a fire, a lamp), `mist` is light seen through a dither (steam).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    #[default]
    Plain,
    Glow,
    Mist,
}

/// When a piece, a puff of smoke or a lamp is there.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum When {
    #[default]
    Always,
    Day,
    Night,
    /// The morning hours of the book (bakers at work).
    Morning,
    /// The working hours of the book (smiths at work).
    Working,
}

fn zero3() -> [f32; 3] {
    [0.0; 3]
}

/// One solid of a kit. Its `at` is the middle of the solid; `y` is metres over the ground the building stands on (`roof(x, z)` is the roof's height). The front (the door) is on `+z`.
#[derive(Deserialize, Clone, Debug)]
pub struct Piece {
    #[serde(default)]
    pub shape: Shape,
    pub at: [Num; 3],
    pub size: [Num; 3],
    /// Degrees about x, y, z.
    #[serde(default = "zero3")]
    pub rot: [f32; 3],
    /// A hex colour (`c8583a`), a name of the book's `colours`, or a token of the shell (`$roof`, `$stone`) or of the kit (`$accent`).
    pub colour: String,
    #[serde(default)]
    pub look: Look,
    /// How many sides a round shape has (8 when missing).
    #[serde(default)]
    pub sides: u32,
    #[serde(default)]
    pub when: When,
    /// The same piece on the other side of the door (x -> -x).
    #[serde(default)]
    pub mirror: bool,
}

/// A symbol drawn in a grid of characters (`.` is empty); each character of `key` is a colour.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Symbol {
    pub grid: Vec<String>,
    pub key: BTreeMap<String, String>,
}

/// The big sign of a trade: a board in the trade's accent with its symbol, which turns to face the camera.
#[derive(Deserialize, Clone, Debug)]
pub struct Sign {
    pub symbol: String,
    pub at: [Num; 3],
    /// Metres across.
    pub size: Num,
    /// The colour of the board (the kit's accent when missing).
    #[serde(default)]
    pub board: String,
}

/// A source of smoke or steam: puffs that rise, swell and thin out.
#[derive(Deserialize, Clone, Debug)]
pub struct Smoke {
    pub at: [Num; 3],
    pub colour: String,
    #[serde(default)]
    pub look: Look,
    /// Puffs a second.
    pub rate: f32,
    /// Metres a second.
    pub rise: f32,
    /// Metres across when it is at its fullest.
    pub size: f32,
    /// Seconds a puff lives.
    pub life: f32,
    #[serde(default)]
    pub when: When,
}

/// A lamp (a point light) with a flicker.
#[derive(Deserialize, Clone, Debug)]
pub struct Lamp {
    pub at: [Num; 3],
    pub colour: String,
    pub power: f32,
    pub range: f32,
    #[serde(default)]
    pub when: When,
    #[serde(default)]
    pub flicker: f32,
}

/// The identity of a trade.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Kit {
    #[serde(default)]
    pub name: String,
    /// Takes the pieces, sign, smoke and lamps of this kit first and adds its own.
    #[serde(default)]
    pub extends: String,
    /// The one colour of the trade (a hex or a name of the book); `$accent` in the kit.
    #[serde(default)]
    pub accent: String,
    /// Shell pieces on this building too (plain houses have none).
    #[serde(default = "yes")]
    pub shell: bool,
    #[serde(default)]
    pub pieces: Vec<Piece>,
    #[serde(default)]
    pub sign: Option<Sign>,
    #[serde(default)]
    pub smoke: Vec<Smoke>,
    #[serde(default)]
    pub lamps: Vec<Lamp>,
}

fn yes() -> bool {
    true
}

/// The look of a place: its colours and the pieces every special building of it gets.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Shell {
    #[serde(default)]
    pub name: String,
    /// cold, dry, wet, forest... for whoever reads the book.
    #[serde(default)]
    pub climate: String,
    /// `roof`, `wall`, `stone`, `wood`, `trim`... (hex or names of the book); a kit writes `$stone` and gets the stone of its place.
    pub tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub pieces: Vec<Piece>,
    #[serde(default)]
    pub lamps: Vec<Lamp>,
}

/// A place that is a trade's but has no house in the city (an open yard): the game stands a building of this kind there and it is dressed like any other.
#[derive(Deserialize, Clone, Debug)]
pub struct Site {
    pub kind: String,
    /// x and z in the city, in metres.
    pub at: [f32; 2],
    /// Turn about the vertical, in degrees.
    #[serde(default)]
    pub turn: f32,
    pub width: f32,
    pub depth: f32,
    pub height: f32,
}

/// The hours that `when` talks about.
#[derive(Deserialize, Clone, Debug)]
pub struct Hours {
    pub morning: [f32; 2],
    pub working: [f32; 2],
}

impl Default for Hours {
    fn default() -> Self {
        Hours { morning: [5.0, 11.0], working: [7.0, 19.0] }
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Book {
    #[serde(default)]
    pub colours: BTreeMap<String, String>,
    #[serde(default)]
    pub hours: Hours,
    pub shells: BTreeMap<String, Shell>,
    /// Region id of the world -> shell id.
    #[serde(default)]
    pub regions: BTreeMap<String, String>,
    pub default_shell: String,
    #[serde(default)]
    pub symbols: BTreeMap<String, Symbol>,
    pub kits: BTreeMap<String, Kit>,
    #[serde(default)]
    pub sites: Vec<Site>,
}

/// The measures of a building and the roof over it, which the numbers of a kit are written against.
pub struct Plan<'a> {
    pub w: f32,
    pub d: f32,
    pub h: f32,
    pub top: f32,
    pub roof: &'a dyn Fn(f32, f32) -> f32,
}

impl Scope for Plan<'_> {
    fn var(&self, name: &str) -> Option<f32> {
        match name {
            "w" => Some(self.w),
            "d" => Some(self.d),
            "h" => Some(self.h),
            "top" => Some(self.top),
            _ => None,
        }
    }
    fn roof(&self, x: f32, z: f32) -> f32 {
        (self.roof)(x, z)
    }
}

impl Book {
    pub fn from_json(text: &str) -> Result<Book, String> {
        let book: Book = serde_json::from_str(text).map_err(|e| format!("buildings: {e}"))?;
        book.check()?;
        Ok(book)
    }

    /// The shell a region wears (the default one when the region is not named).
    pub fn shell_of(&self, region: &str) -> &str {
        self.regions.get(region).map_or(self.default_shell.as_str(), String::as_str)
    }

    /// A kit with what it extends put in front of it.
    pub fn kit(&self, kind: &str) -> Option<Kit> {
        self.kit_at(kind, 0)
    }

    fn kit_at(&self, kind: &str, depth: u32) -> Option<Kit> {
        let mut kit = self.kits.get(kind)?.clone();
        if !kit.extends.is_empty() && depth < 4 {
            let parent = self.kit_at(&kit.extends.clone(), depth + 1)?;
            let mut pieces = parent.pieces;
            pieces.append(&mut kit.pieces);
            kit.pieces = pieces;
            let mut smoke = parent.smoke;
            smoke.append(&mut kit.smoke);
            kit.smoke = smoke;
            let mut lamps = parent.lamps;
            lamps.append(&mut kit.lamps);
            kit.lamps = lamps;
            if kit.sign.is_none() {
                kit.sign = parent.sign;
            }
            if kit.accent.is_empty() {
                kit.accent = parent.accent;
            }
        }
        Some(kit)
    }

    /// The colour a text names, as sRGB bytes: a hex, a name of the book, `$token` of the shell or `$accent` of the kit.
    pub fn colour(&self, text: &str, shell: &Shell, accent: &str) -> Option<[u8; 3]> {
        self.colour_at(text, shell, accent, 0)
    }

    fn colour_at(&self, text: &str, shell: &Shell, accent: &str, depth: u32) -> Option<[u8; 3]> {
        if depth > 4 {
            return None;
        }
        let text = text.trim();
        if let Some(token) = text.strip_prefix('$') {
            let next = if token == "accent" { accent } else { shell.tokens.get(token)? };
            return self.colour_at(next, shell, accent, depth + 1);
        }
        let hex = text.trim_start_matches('#');
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let n = u32::from_str_radix(hex, 16).ok()?;
            return Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
        }
        self.colours.get(text).and_then(|c| self.colour_at(c, shell, accent, depth + 1))
    }

    /// Everything that can be told wrong without a building: names that do not exist, expressions that do not parse, colours that are not colours.
    pub fn check(&self) -> Result<(), String> {
        let mut errors = Vec::new();
        if !self.shells.contains_key(&self.default_shell) {
            errors.push(format!("default_shell `{}` is not a shell", self.default_shell));
        }
        for (region, shell) in &self.regions {
            if !self.shells.contains_key(shell) {
                errors.push(format!("region `{region}` wears the shell `{shell}`, which does not exist"));
            }
        }
        let roof = |_: f32, _: f32| 3.0;
        let plan = Plan { w: 9.0, d: 9.0, h: 8.0, top: 8.0, roof: &roof };
        for (kind, raw) in &self.kits {
            if !raw.extends.is_empty() && !self.kits.contains_key(&raw.extends) {
                errors.push(format!("kit `{kind}` extends `{}`, which does not exist", raw.extends));
                continue;
            }
            let Some(kit) = self.kit(kind) else { continue };
            let no_symbol_or_bad = |s: &Sign| !self.symbols.contains_key(&s.symbol);
            if let Some(s) = &kit.sign {
                if no_symbol_or_bad(s) {
                    errors.push(format!("kit `{kind}`: the sign wants the symbol `{}`, which does not exist", s.symbol));
                }
                for n in s.at.iter().chain([&s.size]) {
                    if let Err(e) = n.eval(&plan) {
                        errors.push(format!("kit `{kind}` sign: {e}"));
                    }
                }
            }
            for (shell_id, shell) in &self.shells {
                let mut colours: Vec<&str> = kit.pieces.iter().map(|p| p.colour.as_str()).collect();
                colours.extend(kit.smoke.iter().map(|s| s.colour.as_str()));
                colours.extend(kit.lamps.iter().map(|l| l.colour.as_str()));
                if let Some(s) = &kit.sign
                    && !s.board.is_empty()
                {
                    colours.push(s.board.as_str());
                }
                for c in colours {
                    if self.colour(c, shell, &kit.accent).is_none() {
                        errors.push(format!("kit `{kind}` in shell `{shell_id}`: `{c}` is not a colour"));
                    }
                }
            }
            for p in &kit.pieces {
                for n in p.at.iter().chain(p.size.iter()) {
                    if let Err(e) = n.eval(&plan) {
                        errors.push(format!("kit `{kind}`: {e}"));
                    }
                }
            }
            for s in &kit.smoke {
                for n in &s.at {
                    if let Err(e) = n.eval(&plan) {
                        errors.push(format!("kit `{kind}` smoke: {e}"));
                    }
                }
            }
            for l in &kit.lamps {
                for n in &l.at {
                    if let Err(e) = n.eval(&plan) {
                        errors.push(format!("kit `{kind}` lamp: {e}"));
                    }
                }
            }
        }
        for site in &self.sites {
            if !self.kits.contains_key(&site.kind) {
                errors.push(format!("a site wants the kit `{}`, which does not exist", site.kind));
            }
        }
        for (id, shell) in &self.shells {
            for p in &shell.pieces {
                for n in p.at.iter().chain(p.size.iter()) {
                    if let Err(e) = n.eval(&plan) {
                        errors.push(format!("shell `{id}`: {e}"));
                    }
                }
                if self.colour(&p.colour, shell, "").is_none() {
                    errors.push(format!("shell `{id}`: `{}` is not a colour", p.colour));
                }
            }
        }
        for (id, sym) in &self.symbols {
            for row in &sym.grid {
                for ch in row.chars().filter(|c| *c != '.') {
                    if !sym.key.contains_key(&ch.to_string()) {
                        errors.push(format!("symbol `{id}`: `{ch}` has no colour in its key"));
                    }
                }
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(format!("buildings.json: {}", errors.join("; "))) }
    }
}
