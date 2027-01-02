//! The rules of the bag, free of the engine: shaped items on a grid pack and on a hide laid out on the ground, strap slots,
//! the time it takes to reach each place, the weight that slows you down, the wear that breaks things, and the text a save keeps.
use std::collections::HashMap;

use bevy::prelude::Resource;

use prism_materials::{Cost, Factors, Props, Table, wear};

use crate::ItemDef;

/// The pack: columns and rows of its grid.
pub const PACK: (i32, i32) = (6, 4);
/// The hide laid open on the ground.
pub const HIDE: (i32, i32) = (6, 5);
/// How far from the hero something dropped may land, in metres (G reaches 3 m, see `pick_up_reach` in the city script).
pub const DROP_REACH: f32 = 2.4;

/// How far from the laid hide the hero can still reach into it, in metres.
pub const REACH: f32 = 4.5;

/// Seconds to draw a blade out of its sheath, on top of the time to reach the sheath.
pub const DRAW: f32 = 0.4;
/// The weight (kg) carried above which the load tires the body, and the weight at which it tires it fully (the same line `speed` follows).
pub const LOAD_FROM: f32 = 12.0;
pub const LOAD_TO: f32 = 34.0;
/// How much of the smell of a thing reaches the air by where it is: sealed in a pack it hardly does, on a hide or on the ground it does all the way.
pub const SMELL_FLOOR: f32 = 0.05;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Strap {
    Hands,
    Back,
    Belt,
    Hip,
}

impl Strap {
    pub const ALL: [Strap; 4] = [Strap::Hands, Strap::Back, Strap::Belt, Strap::Hip];

    /// How many slots the strap has in a row.
    pub fn capacity(self) -> i32 {
        match self {
            Strap::Hands => 2,
            Strap::Back => 2,
            Strap::Belt => 3,
            Strap::Hip => 1,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Strap::Hands => "hands",
            Strap::Back => "back",
            Strap::Belt => "belt",
            Strap::Hip => "hip",
        }
    }
    pub fn parse(text: &str) -> Option<Strap> {
        Strap::ALL.into_iter().find(|s| s.name() == text)
    }
    /// Seconds to take something from this strap.
    pub fn access(self) -> f32 {
        match self {
            Strap::Hands => 0.0,
            Strap::Back => 1.4,
            Strap::Belt => 0.7,
            Strap::Hip => 0.5,
        }
    }
    /// How many slots the item takes on this strap (0: it does not hang there).
    pub fn lug(self, def: &ItemDef) -> i32 {
        match self {
            Strap::Hands => i32::from(def.hands.max(1)),
            Strap::Back => i32::from(def.back),
            Strap::Belt => i32::from(def.belt),
            Strap::Hip => i32::from(def.hip),
        }
    }
}

/// What is worn on the body, one thing in each place (the straps hold what hangs).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Worn {
    Head,
    Chest,
    Arms,
    Legs,
    /// A belt: it gives the quick slots of the belt strap (one without it, up to three with it).
    Waist,
}

impl Worn {
    pub const ALL: [Worn; 5] = [Worn::Head, Worn::Chest, Worn::Arms, Worn::Legs, Worn::Waist];

    pub fn name(self) -> &'static str {
        match self {
            Worn::Head => "head",
            Worn::Chest => "chest",
            Worn::Arms => "arms",
            Worn::Legs => "legs",
            Worn::Waist => "waist",
        }
    }
    pub fn parse(text: &str) -> Option<Worn> {
        Worn::ALL.into_iter().find(|w| w.name() == text)
    }
    /// Seconds to take it off and have it in the hands.
    pub fn access(self) -> f32 {
        match self {
            Worn::Head => 0.8,
            Worn::Arms => 2.5,
            Worn::Chest => 4.0,
            Worn::Legs => 3.0,
            Worn::Waist => 1.2,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Pack(i32, i32),
    Hide(i32, i32),
    Strap(Strap, i32),
    Worn(Worn),
    Ground(f32, f32),
    /// Inside a sheath: the number of the sheath. The blade goes where the sheath goes.
    Sheathed(u32),
}

/// What makes a piece one of a kind: who made it, when and where, how well, of what (and where that came from), its own name, how much it can take, what is left in it, the seal cut in it and what happened to it.
/// A piece with this never stacks with another, unless all it has is a stamp (see `is_stamp`) and the other has the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub maker: String,
    /// The game date it was made on ("Day 12").
    pub when: String,
    /// Where it was made.
    pub place: String,
    /// How well: "Crude", "Plain", "Fine", "Masterwork"...
    pub grade: String,
    /// The tier of the piece, the grade of the creatures it stands with: 0 Copper (every piece starts there) up to 7 Platinum. A Grade ember raises it one step (`Inventory::raise`).
    pub tier: u8,
    /// A name the maker or the owner gave it.
    pub title: String,
    /// The seal engraved in it, for the enchanting to come (the Hours' Magic).
    pub seal: String,
    /// The places a sheet of paper (a map) lists, as `id` or `id@metres` joined with commas (prism.map-reader reads it).
    pub places: String,
    /// Each material and where it came from ("hide", "moss boar you hunted").
    pub materials: Vec<(String, String)>,
    /// What happened to it, oldest first.
    pub history: Vec<String>,
    /// Its own points of wear before it breaks (0: the kind's).
    pub durability: f32,
    /// Uses or portions left.
    pub charges: u32,
    /// What it is made of, part by part ("blade" is "iron", "grip" is "hide"): the ids of the materials. `materials` says where each came from.
    pub parts: Vec<(String, String)>,
    /// What was measured on it, in metres, kilograms and shares ("length" 0.9, "weight" 1.4): a weapon is read from these.
    pub measures: Vec<(String, f32)>,
    /// What is written on its pages, one entry per page: (a name, the text). A grimoire keeps its seals here; the item data says how many pages it has.
    pub pages: Vec<(String, String)>,
    /// How its integrity came to be: `base` (the points of its type) and the six factors `material`, `work`, `layers`, `fit`, `hand`, `tool`. Empty for what nobody made by the formula.
    pub factors: Vec<(String, f32)>,
}

/// Two pieces that are alike enough to share a pile: neither has anything of its own, or both carry the same stamp and nothing more.
fn same_stamp(a: &Option<Meta>, b: &Option<Meta>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.is_stamp() && x == y,
        _ => false,
    }
}

/// The tiers of a piece of gear, the eight grades of the creatures from the weakest. A piece starts in Copper; a Grade ember raises it one tier (vault: Técnicas que crescem).
pub const TIER_NAMES: [&str; 8] = ["Copper", "Iron", "Bronze", "Silver", "Gold", "Diamond", "Emerald", "Platinum"];
/// The colour of each tier (the glow of the creature of that grade).
pub const TIER_COLOURS: [&str; 8] = ["#ff7333", "#b3bfd1", "#d99940", "#e6edff", "#ffd133", "#8ce6ff", "#40e673", "#d9ccff"];
/// What one tier multiplies: the blow of a weapon, the share of a blow that armour keeps off (before the cap), and the points of wear a piece takes before it breaks. Provisional: the balance is for a bot and the owner.
pub const TIER_POWER: f32 = 1.6;
pub const TIER_DEFENSE: f32 = 1.3;
pub const TIER_DURABILITY: f32 = 1.5;
/// The rare item that raises a tier of a piece (or the grade of a technique in the notebook): it has to be carried, like the whetstone.
pub const EMBER: &str = "Grade ember";
/// How many seconds the raising takes at the bag (the ember is worked in).
pub const RAISE_SECONDS: f32 = 4.0;

pub fn tier_name(tier: u8) -> &'static str {
    TIER_NAMES[usize::from(tier).min(TIER_NAMES.len() - 1)]
}

pub fn tier_colour(tier: u8) -> &'static str {
    TIER_COLOURS[usize::from(tier).min(TIER_COLOURS.len() - 1)]
}

/// What a tier multiplies by `per` (a step of the table above): `per` to the power of the tier.
pub fn tier_mul(per: f32, tier: u8) -> f32 {
    per.powi(i32::from(tier))
}

impl Meta {
    /// Is this only a stamp: who gave it, when, where and how well, and nothing that tells one piece from another of the same stamp? Pieces with the same stamp stack
    /// (three loaves from the same baker on the same day are one pile that still says who made them).
    pub fn is_stamp(&self) -> bool {
        !self.maker.is_empty() && *self == Meta { maker: self.maker.clone(), when: self.when.clone(), place: self.place.clone(), grade: self.grade.clone(), ..Meta::default() }
    }

    /// Sets a field by name: maker, when, place, grade, tier, title, seal, durability, charges, material ("hide@moss boar you hunted"), part ("blade=iron"), measure ("length=0.9") and note (one more line of history).
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        match key {
            "maker" => self.maker = value.into(),
            "when" => self.when = value.into(),
            "place" => self.place = value.into(),
            "grade" => self.grade = value.into(),
            "tier" => self.tier = value.parse::<u8>().unwrap_or(0).min(TIER_NAMES.len() as u8 - 1),
            "title" => self.title = value.into(),
            "seal" => self.seal = value.into(),
            "places" => self.places = value.into(),
            "durability" => self.durability = value.parse().unwrap_or(0.0),
            "charges" => self.charges = value.parse().unwrap_or(0),
            "material" => {
                let (name, origin) = value.split_once('@').unwrap_or((value, ""));
                self.materials.push((name.trim().into(), origin.trim().into()));
            }
            "note" => self.history.push(value.into()),
            "factor" => {
                let Some((name, number)) = value.split_once('=') else { return false };
                let Ok(number) = number.trim().parse::<f32>() else { return false };
                self.factors.retain(|(n, _)| n != name.trim());
                self.factors.push((name.trim().into(), number));
            }
            "page" => {
                let Some((name, text)) = value.split_once('|') else { return false };
                match self.pages.iter().position(|(n, _)| n == name) {
                    Some(at) => self.pages[at].1 = text.into(),
                    None => self.pages.push((name.into(), text.into())),
                }
            }
            "part" => {
                let (part, material) = value.split_once('=').unwrap_or((value, ""));
                self.parts.retain(|(p, _)| p != part.trim());
                self.parts.push((part.trim().into(), material.trim().into()));
            }
            "measure" => {
                let Some((name, number)) = value.split_once('=') else { return false };
                let Ok(number) = number.trim().parse::<f32>() else { return false };
                self.measures.retain(|(n, _)| n != name.trim());
                self.measures.push((name.trim().into(), number));
            }
            _ => return false,
        }
        true
    }

    /// What was measured under this name, 0 when nothing was.
    pub fn measure(&self, name: &str) -> f32 {
        self.measures.iter().find(|(n, _)| n == name).map_or(0.0, |(_, v)| *v)
    }

    /// One factor of the durability formula (`base`, `material`, `work`, `layers`, `fit`, `hand`, `tool`), None when it was not recorded.
    pub fn factor(&self, name: &str) -> Option<f32> {
        self.factors.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    /// The factors as the formula holds them, when the piece has them.
    pub fn formula(&self) -> Option<Factors> {
        let mut f = Factors::new(self.factor("base")?);
        for (name, value) in &self.factors {
            f.set(name, *value);
        }
        Some(f)
    }

    /// Records the factors of the formula (the base and the six).
    pub fn set_formula(&mut self, f: &Factors) {
        self.factors.clear();
        self.factors.push(("base".into(), f.base));
        for (n, v) in f.named() {
            self.factors.push((n.into(), v));
        }
    }

    /// The material of a part, empty when the piece has no such part.
    pub fn part(&self, name: &str) -> &str {
        self.parts.iter().find(|(p, _)| p == name).map_or("", |(_, m)| m.as_str())
    }

    pub fn get(&self, key: &str) -> String {
        match key {
            "maker" => self.maker.clone(),
            "when" => self.when.clone(),
            "place" => self.place.clone(),
            "grade" => self.grade.clone(),
            "tier" => self.tier.to_string(),
            "title" => self.title.clone(),
            "seal" => self.seal.clone(),
            "places" => self.places.clone(),
            "durability" => format!("{}", self.durability),
            "charges" => self.charges.to_string(),
            "material" => self.materials.iter().map(|(n, o)| if o.is_empty() { n.clone() } else { format!("{n} ({o})") }).collect::<Vec<_>>().join(", "),
            "history" => self.history.join("; "),
            "factors" => self.factors.iter().map(|(n, v)| format!("{n}={v:.2}")).collect::<Vec<_>>().join(", "),
            "parts" => self.parts.iter().map(|(p, m)| format!("{p}={m}")).collect::<Vec<_>>().join(", "),
            "pages" => self.pages.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>().join(", "),
            other => match other.strip_prefix("measure:") {
                Some(name) => format!("{}", self.measure(name)),
                None => match other.strip_prefix("part:") {
                    Some(name) => self.part(name).to_string(),
                    None => match other.strip_prefix("factor:") {
                        Some(name) => self.factor(name).map(|v| format!("{v}")).unwrap_or_default(),
                        None => String::new(),
                    },
                },
            },
        }
    }

    /// As text for a save: `key=value` joined by `^`, with what would break the text written as `%XX`.
    pub fn encode(&self) -> String {
        let mut out: Vec<String> = vec![];
        for key in ["maker", "when", "place", "grade", "title", "seal", "places"] {
            let v = self.get(key);
            if !v.is_empty() {
                out.push(format!("{key}={}", escape(&v)));
            }
        }
        if self.tier > 0 {
            out.push(format!("tier={}", self.tier));
        }
        if self.durability > 0.0 {
            out.push(format!("durability={}", self.durability));
        }
        if self.charges > 0 {
            out.push(format!("charges={}", self.charges));
        }
        for (n, o) in &self.materials {
            out.push(format!("material={}", escape(&format!("{n}@{o}"))));
        }
        for (p, m) in &self.parts {
            out.push(format!("part={}", escape(&format!("{p}={m}"))));
        }
        for (n, v) in &self.measures {
            out.push(format!("measure={}", escape(&format!("{n}={v}"))));
        }
        for (n, v) in &self.factors {
            out.push(format!("factor={}", escape(&format!("{n}={v}"))));
        }
        for (n, t) in &self.pages {
            out.push(format!("page={}", escape(&format!("{n}|{t}"))));
        }
        for h in &self.history {
            out.push(format!("note={}", escape(h)));
        }
        out.join("^")
    }

    pub fn decode(text: &str) -> Meta {
        let mut meta = Meta::default();
        for pair in text.split('^').filter(|t| !t.is_empty()) {
            if let Some((k, v)) = pair.split_once('=') {
                meta.set(k, &unescape(v));
            }
        }
        meta
    }
}

/// A bar of ten cells for a share (0 to 1), as text.
pub fn text_bar(share: f32) -> String {
    let filled = (share.clamp(0.0, 1.0) * 10.0).round() as usize;
    format!("[{}{}]", "#".repeat(filled), ".".repeat(10 - filled))
}

/// A number with a decimal only when it has one (8 and 8.5).
fn trim(v: f32) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{}", v.round() as i32) } else { format!("{v:.1}") }
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, ';' | '|' | '^' | '=' | '%' | '@' | '\n') {
            out.push_str(&format!("%{:02X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let (mut out, mut chars) = (String::new(), text.chars());
    while let Some(c) = chars.next() {
        if c == '%' {
            let hex: String = chars.by_ref().take(2).collect();
            if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                out.push(ch);
                continue;
            }
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub name: String,
    pub count: u32,
    pub rot: u8,
    pub place: Place,
    /// How worn it is: 0 as new, 1 about to break (the integrity bar, as the share used).
    pub wear: f32,
    /// The edge of a blade or the finish of anything else: 1 keen or bright, 0 dull or pitted. Use, rust and the whetstone move it.
    pub edge: f32,
    /// A number of its own for this session, so that a script can name this one thing (0 until the piece is in a bag).
    pub uid: u32,
    /// Set for a made, named or charged piece: it is one of a kind and never stacks.
    pub meta: Option<Meta>,
    /// Worn out: it stays as it is, of no use, until someone repairs it.
    pub broken: bool,
    /// When people play together: 0 for a piece of this bag; else the number of the world's record a piece on the ground stands for. It is everybody's: it is never saved, and only the world's word takes it (`claims`).
    pub foreign: u32,
    /// Put on the ground by its owner and waiting to be offered to the world (read by the game that plays with others; alone nothing ever asks).
    pub offer: bool,
}

impl Piece {
    pub fn new(name: &str, place: Place) -> Piece {
        Piece { name: name.to_string(), count: 1, rot: 0, place, wear: 0.0, edge: 1.0, uid: 0, meta: None, broken: false, foreign: 0, offer: false }
    }
    /// What it is called: its own name if it has one.
    pub fn shown(&self) -> String {
        match &self.meta {
            Some(m) if !m.title.is_empty() => m.title.clone(),
            _ => self.name.clone(),
        }
    }
}

/// What the player can do with a piece (the menu of the right click).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Eat,
    Drink,
    Use,
    Read,
    Equip,
    Unequip,
    /// Hang it on the belt, in a quick slot.
    Belt,
    Drop,
    PickUp,
    /// Spread the carried hide open on the ground.
    Unroll,
    /// Roll the laid hide up again.
    Roll,
    Inspect,
    /// Put a blade into a free sheath.
    Sheathe,
    /// Put the edge back on the whetstone.
    Sharpen,
    /// Bring the finish of metal back on the whetstone.
    Polish,
    /// Work a Grade ember into the piece: it goes up one tier.
    Raise,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Eat => "Eat",
            Action::Drink => "Drink",
            Action::Use => "Use",
            Action::Read => "Read",
            Action::Equip => "Equip",
            Action::Unequip => "Unequip",
            Action::Belt => "Put on belt",
            Action::Drop => "Drop",
            Action::PickUp => "Pick up",
            Action::Unroll => "Unroll",
            Action::Roll => "Roll up",
            Action::Inspect => "Inspect",
            Action::Sheathe => "Sheathe",
            Action::Sharpen => "Sharpen",
            Action::Polish => "Polish",
            Action::Raise => "Raise grade",
        }
    }
    /// Does the script do it (it takes time and has an effect), instead of the bag moving the piece.
    pub fn is_use(self) -> bool {
        matches!(self, Action::Eat | Action::Drink | Action::Use | Action::Read)
    }
}

/// Where `add` put what it was given.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Added {
    Stacked,
    Pack,
    Strap(Strap),
    Ground,
}

impl Added {
    pub fn word(self) -> &'static str {
        match self {
            Added::Stacked => "stacked",
            Added::Pack => "pack",
            Added::Strap(_) => "strap",
            Added::Ground => "ground",
        }
    }
}

/// The cells of a shape ("XX/X.") turned `rot` quarters, moved to the corner.
pub fn cells(shape: &str, rot: u8) -> Vec<(i32, i32)> {
    let mut c: Vec<(i32, i32)> = vec![];
    for (y, row) in shape.split('/').enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch == 'X' {
                c.push((x as i32, y as i32));
            }
        }
    }
    if c.is_empty() {
        c.push((0, 0));
    }
    for _ in 0..rot % 4 {
        c = c.iter().map(|&(x, y)| (-y, x)).collect();
    }
    let (mx, my) = (c.iter().map(|p| p.0).min().unwrap_or(0), c.iter().map(|p| p.1).min().unwrap_or(0));
    c.iter().map(|&(x, y)| (x - mx, y - my)).collect()
}

/// Width and height of a set of cells.
pub fn extent(c: &[(i32, i32)]) -> (i32, i32) {
    (c.iter().map(|p| p.0).max().unwrap_or(0) + 1, c.iter().map(|p| p.1).max().unwrap_or(0) + 1)
}

/// The two bars of a piece: how much of its integrity is left out of its maximum, and its edge (a blade) or finish (anything else), 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bars {
    pub integrity: f32,
    pub max: f32,
    pub edge: f32,
    pub edged: bool,
}

/// What things made of these categories lose with time (the rest only wears by use and by wet). Paper does not age, but the wet ruins it.
const AGES: [&str; 4] = ["food", "body", "leather", "cloth"];
/// Minutes of play in a game day.
const DAY_MINUTES: f32 = 36.0;

#[derive(Resource, Default)]
pub struct Inventory {
    /// The item definitions by name (filled by the plugin once the data assets are loaded).
    pub defs: HashMap<String, ItemDef>,
    pub ready: bool,
    pub pieces: Vec<Piece>,
    /// The hide lies open on the ground (its piece is on the ground at its place).
    pub laid: bool,
    /// Where the hero stands (metres, x and z): what does not fit is dropped around it, and the laid hide is reached from here.
    pub hero: (f32, f32),
    /// Changes every time the bag changes, so that the game redraws it.
    pub version: u32,
    saved: u32,
    /// A save has been read (or the bag emptied on purpose): from now on changes are worth writing.
    loaded: bool,
    drops: u32,
    pending: Option<String>,
    next_uid: u32,
    /// Why the last pick-up failed (read once by the script that asked).
    pub why: String,
    /// Blows taken so far: which piece of armour takes the next one.
    blows: u32,
    /// The materials of the game (filled by the plugin from `prism.materials`): the corrosion of a piece, what it is made of.
    pub table: Table,
    /// How wet it is where the hero stands (0 to 1: rain, swamp). What lies in the open rusts by it.
    pub wet: f32,
    /// The records of the world the hero reached for (`pick_up` of a piece that is everybody's): the game that plays with others asks the world for each.
    pub claims: Vec<u32>,
}

impl Inventory {
    pub fn def(&self, name: &str) -> ItemDef {
        if let Some(d) = self.defs.get(name) {
            return d.clone();
        }
        if let Some((_, rest)) = name.split_once(' ')
            && let Some(d) = self.defs.get(rest)
        {
            let mut d = d.clone();
            d.name = name.to_string();
            return d;
        }
        let mut d = self.defs.get("material").cloned().unwrap_or_default();
        d.name = name.to_string();
        d
    }

    /// The bag changed since the last time this was asked (to write the save once, not every frame).
    pub fn take_changed(&mut self) -> bool {
        if !self.loaded {
            return false;
        }
        let changed = self.version != self.saved;
        self.saved = self.version;
        changed
    }

    /// The save (or the first bag) has been read: what is in the bag is what the player has.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    pub fn piece_cells(&self, idx: usize) -> Vec<(i32, i32)> {
        let p = &self.pieces[idx];
        cells(&self.def(&p.name).shape, p.rot)
    }

    pub fn hide_index(&self) -> Option<usize> {
        self.pieces.iter().position(|p| self.def(&p.name).kind == "hide")
    }

    /// Where the laid hide lies.
    pub fn hide_at(&self) -> Option<(f32, f32)> {
        if !self.laid {
            return None;
        }
        match self.pieces.get(self.hide_index()?)?.place {
            Place::Ground(x, z) => Some((x, z)),
            _ => None,
        }
    }

    pub fn hide_near(&self) -> bool {
        self.hide_at().is_some_and(|(x, z)| (x - self.hero.0).hypot(z - self.hero.1) <= REACH)
    }

    /// In the hands, on a strap, in the pack, or in a rolled hide that is itself carried.
    pub fn carried(&self, idx: usize) -> bool {
        match self.pieces[idx].place {
            Place::Pack(..) | Place::Strap(..) | Place::Worn(..) => true,
            Place::Ground(..) => false,
            Place::Hide(..) => self.hide_index().is_some_and(|h| !matches!(self.pieces[h].place, Place::Ground(..))),
            Place::Sheathed(u) => self.find(u).is_some_and(|s| s != idx && self.carried(s)),
        }
    }

    /// Carried, or lying on the hide laid within reach.
    pub fn reachable(&self, idx: usize) -> bool {
        match self.pieces[idx].place {
            Place::Hide(..) => self.carried(idx) || self.hide_near(),
            Place::Sheathed(u) => self.find(u).is_some_and(|s| s != idx && self.reachable(s)),
            _ => self.carried(idx),
        }
    }

    pub fn kg(&self, idx: usize) -> f32 {
        let p = &self.pieces[idx];
        // a made piece weighs what was measured on it
        let made = p.meta.as_ref().map_or(0.0, |m| m.measure("weight"));
        if made > 0.0 { made } else { self.def(&p.name).weight * p.count as f32 }
    }

    pub fn carried_kg(&self) -> f32 {
        (0..self.pieces.len()).filter(|&i| self.carried(i)).map(|i| self.kg(i)).sum()
    }

    /// How fast the hero walks with this load: 1 up to 12 kg, then down to nothing at 34 kg.
    pub fn speed(&self) -> f32 {
        self.speed_felt(1.0)
    }

    /// The same, for a back that feels the load `felt` times (a strong one is below 1: 20 kg weighs as 16 on a back that feels 0.8).
    pub fn speed_felt(&self, felt: f32) -> f32 {
        let kg = self.carried_kg() * felt;
        let line = |a: f32, b: f32, from: f32, to: f32| from + (to - from) * ((kg - a) / (b - a)).clamp(0.0, 1.0);
        match kg {
            k if k <= 12.0 => 1.0,
            k if k <= 22.0 => line(12.0, 22.0, 1.0, 0.6),
            k if k <= 34.0 => line(22.0, 34.0, 0.6, 0.15),
            _ => 0.0,
        }
    }

    /// How tired the weight makes the body: 0 up to 12 kg, 1 at 34 kg (the line `speed` follows), for a back that feels the load `felt` times.
    pub fn load_share(&self, felt: f32) -> f32 {
        ((self.carried_kg() * felt - LOAD_FROM) / (LOAD_TO - LOAD_FROM)).clamp(0.0, 1.0)
    }

    /// How much a piece smells, before the place it lies in: what is flagged `smell` (food, a cooked dish, a heart) and any raw part of a body that is going off. It grows as it spoils.
    pub fn smell_of(&self, idx: usize) -> f32 {
        let p = &self.pieces[idx];
        if p.broken && p.wear >= 1.0 {
            return 0.0;
        }
        let def = self.def(&p.name);
        let flagged = def.flags.iter().any(|f| f == "smell");
        let raw = self.table.get(&self.matter_of(idx)).is_some_and(|m| m.category == "body") && p.wear > 0.25;
        if !(flagged || raw) {
            return 0.0;
        }
        (0.5 + 0.9 * p.wear.clamp(0.0, 1.0)) * (p.count as f32).sqrt()
    }

    /// How much of its smell gets out where it lies: little from the pack, most from the open hide and the ground.
    fn leak(place: Place) -> f32 {
        match place {
            Place::Pack(..) => 0.35,
            Place::Strap(Strap::Hands, _) => 1.0,
            Place::Strap(..) => 0.8,
            Place::Worn(_) | Place::Sheathed(_) => 0.0,
            Place::Hide(..) | Place::Ground(..) => 1.0,
        }
    }

    /// The things that smell: where each source is (the hero for all that is carried, the hide for what lies on it, a spot of the ground) and how strongly.
    pub fn scents(&self) -> Vec<((f32, f32), f32)> {
        let (mut hero, mut hide) = (0.0, 0.0);
        let mut out = vec![];
        for i in 0..self.pieces.len() {
            let smell = self.smell_of(i) * Self::leak(self.pieces[i].place);
            if smell <= SMELL_FLOOR {
                continue;
            }
            match self.pieces[i].place {
                Place::Ground(x, z) => out.push(((x, z), smell)),
                Place::Hide(..) if !self.carried(i) => hide += smell,
                _ if self.carried(i) => hero += smell,
                _ => {}
            }
        }
        if hero > SMELL_FLOOR {
            out.push((self.hero, hero));
        }
        if let (Some(at), true) = (self.hide_at(), hide > SMELL_FLOOR) {
            out.push((at, hide));
        }
        out
    }

    /// How far a smell of this strength carries, in metres.
    pub fn smell_reach(strength: f32) -> f32 {
        strength.min(3.0) * 40.0
    }

    /// The smell nearest to a point that reaches it (within `reach` metres at most): where it comes from and how strong.
    pub fn scent_near(&self, at: (f32, f32), reach: f32) -> Option<((f32, f32), f32)> {
        self.scents()
            .into_iter()
            .map(|(src, k)| (src, k, (src.0 - at.0).hypot(src.1 - at.1)))
            .filter(|&(_, k, d)| d <= reach && d <= Self::smell_reach(k))
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(src, k, _)| (src, k))
    }

    /// Something that came for the smell goes through the laid hide when nobody stands by it: it eats what smells, a piece at a time. The name of what was lost.
    pub fn rummage(&mut self, at: (f32, f32), reach: f32) -> Option<String> {
        let hide = self.hide_at()?;
        if self.hide_near() || (hide.0 - at.0).hypot(hide.1 - at.1) > reach {
            return None;
        }
        let idx = (0..self.pieces.len()).filter(|&i| matches!(self.pieces[i].place, Place::Hide(..)) && self.smell_of(i) > 0.0).max_by(|&a, &b| self.smell_of(a).total_cmp(&self.smell_of(b)))?;
        let name = self.pieces[idx].shown();
        self.take_one(idx);
        Some(name)
    }

    /// Seconds to take this piece into the hands from where it is.
    pub fn access(&self, idx: usize) -> f32 {
        match self.pieces[idx].place {
            Place::Strap(s, _) => s.access(),
            Place::Worn(w) => w.access(),
            Place::Ground(..) => 0.6,
            Place::Hide(..) => 0.8,
            Place::Pack(..) => 2.2 + 0.1 * self.pieces.iter().filter(|p| matches!(p.place, Place::Pack(..))).count() as f32,
            // the sheath is reached first, then the blade is drawn
            Place::Sheathed(u) => self.find(u).filter(|&s| s != idx).map_or(2.2, |s| self.access(s)) + DRAW,
        }
    }

    fn grid_ok(&self, idx: usize, x: i32, y: i32, rot: u8, size: (i32, i32), hide: bool) -> Result<(), String> {
        let mine = cells(&self.def(&self.pieces[idx].name).shape, rot);
        if mine.iter().any(|&(cx, cy)| x + cx < 0 || y + cy < 0 || x + cx >= size.0 || y + cy >= size.1) {
            return Err("It does not fit there".into());
        }
        for (i, other) in self.pieces.iter().enumerate() {
            let at = match other.place {
                Place::Pack(ox, oy) if !hide => (ox, oy),
                Place::Hide(ox, oy) if hide => (ox, oy),
                _ => continue,
            };
            if i == idx {
                continue;
            }
            let theirs = cells(&self.def(&other.name).shape, other.rot);
            if theirs.iter().any(|&(tx, ty)| mine.iter().any(|&(cx, cy)| at.0 + tx == x + cx && at.1 + ty == y + cy)) {
                return Err("Something is in the way".into());
            }
        }
        Ok(())
    }

    /// Whether the piece can go there turned `rot` quarters, or why not.
    pub fn can_place(&self, idx: usize, place: Place, rot: u8) -> Result<(), String> {
        let def = self.def(&self.pieces[idx].name);
        let flag = |f: &str| def.flags.iter().any(|x| x == f);
        let c = cells(&def.shape, rot);
        if self.pieces[idx].place == Place::Worn(Worn::Waist) && place != Place::Worn(Worn::Waist) && self.pieces.iter().any(|o| matches!(o.place, Place::Strap(Strap::Belt, at) if at >= 1)) {
            return Err("Empty the other slots of the belt first".into());
        }
        match place {
            Place::Ground(..) => {
                if def.kind == "hide" && self.laid { Err("Roll the hide up first".into()) } else { Ok(()) }
            }
            Place::Pack(x, y) => {
                if def.kind == "hide" && self.laid {
                    return Err("Roll the hide up first".into());
                }
                if flag("bare") {
                    return Err("A bare blade would cut the pack".into());
                }
                self.grid_ok(idx, x, y, rot, PACK, false)
            }
            Place::Hide(x, y) => {
                if !self.laid {
                    return Err("The hide is rolled up".into());
                }
                if def.kind == "hide" {
                    return Err("A hide cannot hold a hide".into());
                }
                if flag("cuts") {
                    return Err("It would cut the hide".into());
                }
                if flag("fragile") {
                    return Err("It would break on the hide".into());
                }
                let (w, h) = extent(&c);
                if w.max(h) > 3 {
                    return Err("Too long for the hide to wrap".into());
                }
                if flag("hard") && c.len() > 4 {
                    return Err("Too hard and bulky to wrap".into());
                }
                self.grid_ok(idx, x, y, rot, HIDE, true)
            }
            Place::Worn(w) => {
                if def.wear != w.name() {
                    return Err(if def.wear.is_empty() { "It is not worn".into() } else { format!("It is worn on the {}", def.wear) });
                }
                if self.pieces.iter().enumerate().any(|(i, o)| i != idx && o.place == Place::Worn(w)) {
                    return Err(format!("Something is worn on the {} already", w.name()));
                }
                Ok(())
            }
            Place::Sheathed(u) => {
                let Some(sheath) = self.find(u).filter(|&s| s != idx) else { return Err("There is no sheath there".into()) };
                let holds = self.def(&self.pieces[sheath].name).holds;
                if holds <= 0.0 {
                    return Err("That does not hold a blade".into());
                }
                if !self.sheathable(idx) {
                    return Err("Only a blade goes in a sheath".into());
                }
                if self.length_of(idx) > holds {
                    return Err("The blade is too long for that sheath".into());
                }
                if self.pieces.iter().enumerate().any(|(i, o)| i != idx && o.place == Place::Sheathed(u)) {
                    return Err("The sheath is full".into());
                }
                Ok(())
            }
            Place::Strap(s, at) => {
                if def.kind == "hide" && self.laid {
                    return Err("Roll the hide up first".into());
                }
                if s == Strap::Hands && def.holds > 0.0 {
                    return Err("A sheath hangs; it is the blade in it that goes into the hands".into());
                }
                let need = s.lug(&def);
                if need == 0 {
                    return Err(format!("It does not hang from the {} strap", s.name()));
                }
                if at < 0 || at + need > self.capacity(s) {
                    return Err("The strap has no room there".into());
                }
                for (i, other) in self.pieces.iter().enumerate() {
                    if let Place::Strap(os, oat) = other.place
                        && os == s
                        && i != idx
                    {
                        let n = s.lug(&self.def(&other.name));
                        if oat < at + need && at < oat + n {
                            return Err("The strap is taken there".into());
                        }
                    }
                }
                Ok(())
            }
        }
    }

    /// How long a piece is, in metres: what was measured on it, or its longest side on the grid.
    pub fn length_of(&self, idx: usize) -> f32 {
        let p = &self.pieces[idx];
        let measured = p.meta.as_ref().map_or(0.0, |m| m.measure("length"));
        if measured > 0.0 {
            return measured;
        }
        let (w, h) = extent(&self.piece_cells(idx));
        w.max(h) as f32 * 0.2
    }

    /// A weapon with an edge (`cuts`) that is mostly blade: an axe or a hammer is mostly haft and does not go in a sheath.
    pub fn sheathable(&self, idx: usize) -> bool {
        let def = self.def(&self.pieces[idx].name);
        if !def.has("weapon") || !def.flags.iter().any(|f| f == "cuts") {
            return false;
        }
        let Some(m) = &self.pieces[idx].meta else { return true };
        let (length, head) = (m.measure("length"), m.measure("head"));
        length <= 0.0 || head <= 0.0 || head / length >= 0.5
    }

    /// The sheath this piece is in.
    pub fn sheath_of(&self, idx: usize) -> Option<usize> {
        match self.pieces[idx].place {
            Place::Sheathed(u) => self.find(u).filter(|&s| s != idx),
            _ => None,
        }
    }

    /// The blade that is in this sheath.
    pub fn holding(&self, sheath: usize) -> Option<usize> {
        let uid = self.pieces[sheath].uid;
        if uid == 0 {
            return None;
        }
        (0..self.pieces.len()).find(|&i| i != sheath && self.pieces[i].place == Place::Sheathed(uid))
    }

    /// The carried sheath with room for this blade that fits it closest (the shortest one it goes in).
    pub fn free_sheath_for(&self, idx: usize) -> Option<usize> {
        if !self.sheathable(idx) || matches!(self.pieces[idx].place, Place::Sheathed(_)) {
            return None;
        }
        (0..self.pieces.len())
            .filter(|&s| s != idx && self.def(&self.pieces[s].name).holds > 0.0 && self.carried(s) && !matches!(self.pieces[s].place, Place::Sheathed(_)))
            .filter(|&s| self.can_place(idx, Place::Sheathed(self.pieces[s].uid), 0).is_ok())
            .min_by(|&a, &b| self.def(&self.pieces[a].name).holds.total_cmp(&self.def(&self.pieces[b].name).holds))
    }

    /// Puts a blade into the closest free sheath it fits.
    pub fn sheathe(&mut self, idx: usize) -> Result<Place, String> {
        let Some(s) = self.free_sheath_for(idx) else {
            return Err(if self.sheathable(idx) { "You carry no free sheath for it".into() } else { "Only a blade goes in a sheath".into() });
        };
        let place = Place::Sheathed(self.pieces[s].uid);
        let rot = self.pieces[idx].rot;
        self.put(idx, place, rot);
        Ok(place)
    }

    /// What was in a sheath that is gone goes to the ground at the hero's feet.
    fn release_orphans(&mut self) {
        let mut moved = false;
        for i in 0..self.pieces.len() {
            if let Place::Sheathed(u) = self.pieces[i].place
                && self.find(u).is_none_or(|s| s == i || self.def(&self.pieces[s].name).holds <= 0.0)
            {
                let (x, z) = self.next_drop();
                self.pieces[i].place = Place::Ground(x, z);
                moved = true;
            }
        }
        if moved {
            self.touch();
        }
    }

    /// Puts the piece there (already checked).
    pub fn put(&mut self, idx: usize, place: Place, rot: u8) {
        let p = &mut self.pieces[idx];
        p.place = place;
        p.rot = rot;
        self.touch();
    }

    /// Whether `from` can be folded into `to`: the same name and room for one more.
    pub fn can_stack(&self, from: usize, to: usize) -> bool {
        let (a, b) = (&self.pieces[from], &self.pieces[to]);
        from != to && a.name == b.name && same_stamp(&a.meta, &b.meta) && !a.broken && !b.broken && b.count < self.def(&b.name).stack
    }

    /// Folds one piece into another of the same name.
    pub fn stack_into(&mut self, from: usize, to: usize) {
        let n = self.pieces[from].count;
        let room = self.def(&self.pieces[to].name).stack.saturating_sub(self.pieces[to].count);
        let moved = n.min(room);
        self.pieces[to].count += moved;
        if moved == n {
            self.pieces.remove(from);
        } else {
            self.pieces[from].count -= moved;
        }
        self.touch();
    }

    fn next_drop(&mut self) -> (f32, f32) {
        let n = self.drops;
        self.drops += 1;
        let a = n as f32 * 2.4;
        let r = 1.1 + 0.3 * (n % 3) as f32;
        (self.hero.0 + a.cos() * r, self.hero.1 + a.sin() * r)
    }

    fn mint(&mut self) -> u32 {
        self.next_uid += 1;
        self.next_uid
    }

    /// Puts the piece (already in the list) in the pack, else on a strap: where it went, or nowhere.
    fn stow(&mut self, idx: usize) -> Option<Added> {
        if self.sheathe(idx).is_ok() {
            return Some(Added::Strap(Strap::Belt));
        }
        for rot in 0..4 {
            for y in 0..PACK.1 {
                for x in 0..PACK.0 {
                    if self.can_place(idx, Place::Pack(x, y), rot).is_ok() {
                        self.put(idx, Place::Pack(x, y), rot);
                        return Some(Added::Pack);
                    }
                }
            }
        }
        for s in [Strap::Belt, Strap::Hip, Strap::Back] {
            for at in 0..self.capacity(s) {
                if self.can_place(idx, Place::Strap(s, at), 0).is_ok() {
                    self.put(idx, Place::Strap(s, at), 0);
                    return Some(Added::Strap(s));
                }
            }
        }
        None
    }

    /// One more of this item: stacked on one carried, or into the pack, or on a strap, or dropped on the ground round the hero.
    /// An item with charges (a scroll, a skin of water) is one of a kind from the start and does not stack.
    pub fn add(&mut self, name: &str) -> Added {
        self.add_piece(name, None).0
    }

    /// A piece of its own (never stacked): the added place and its number. `meta` is what makes it so.
    pub fn add_unique(&mut self, name: &str, meta: Meta) -> (Added, u32) {
        self.add_piece(name, Some(meta))
    }

    fn add_piece(&mut self, name: &str, meta: Option<Meta>) -> (Added, u32) {
        if !self.ready {
            self.wait_for_data(&format!("{name}=1"));
            return (Added::Pack, 0);
        }
        let def = self.def(name);
        self.touch();
        let meta = match meta {
            Some(m) => Some(m),
            None if def.charges > 0 => Some(Meta { charges: def.charges, ..Meta::default() }),
            None => None,
        };
        if meta.as_ref().is_none_or(Meta::is_stamp) {
            for i in 0..self.pieces.len() {
                if self.pieces[i].name == name && same_stamp(&self.pieces[i].meta, &meta) && !self.pieces[i].broken && self.pieces[i].count < def.stack && self.carried(i) {
                    self.pieces[i].count += 1;
                    return (Added::Stacked, self.pieces[i].uid);
                }
            }
        }
        let uid = self.mint();
        let mut piece = Piece::new(name, Place::Ground(0.0, 0.0));
        piece.uid = uid;
        piece.meta = meta.map(|mut m| {
            if m.charges == 0 {
                m.charges = def.charges;
            }
            m
        });
        self.pieces.push(piece);
        let idx = self.pieces.len() - 1;
        if let Some(added) = self.stow(idx) {
            return (added, uid);
        }
        let (x, z) = self.next_drop();
        self.put(idx, Place::Ground(x, z), 0);
        // what did not fit lies at the hero's feet for everybody when people play together
        self.offer(uid);
        (Added::Ground, uid)
    }

    /// The index of the piece with this number.
    pub fn find(&self, uid: u32) -> Option<usize> {
        if uid == 0 { None } else { self.pieces.iter().position(|p| p.uid == uid) }
    }

    /// How many quick slots the belt strap has: one without a belt, with a belt what its item gives (1 to 3).
    pub fn belt_slots(&self) -> i32 {
        self.pieces.iter().find(|p| p.place == Place::Worn(Worn::Waist)).map_or(1, |p| i32::from(self.def(&p.name).belt_slots.clamp(1, 3)))
    }

    /// How many slots a strap has now.
    pub fn capacity(&self, strap: Strap) -> i32 {
        if strap == Strap::Belt { self.belt_slots() } else { strap.capacity() }
    }

    /// The piece in a quick slot of the belt (a piece that takes two slots is in both).
    pub fn belt_piece(&self, slot: i32) -> Option<usize> {
        (0..self.pieces.len()).find(|&i| matches!(self.pieces[i].place, Place::Strap(Strap::Belt, at) if slot >= at && slot < at + Strap::Belt.lug(&self.def(&self.pieces[i].name)).max(1)))
    }

    /// What can be done with this piece from where it is.
    pub fn actions(&self, idx: usize) -> Vec<Action> {
        let p = &self.pieces[idx];
        let def = self.def(&p.name);
        let mut out = vec![];
        let on_ground = matches!(p.place, Place::Ground(..));
        if def.kind == "hide" {
            out.push(if self.laid { Action::Roll } else { Action::Unroll });
            if !self.laid {
                out.push(if on_ground { Action::PickUp } else { Action::Drop });
            }
        } else if on_ground {
            out.push(Action::PickUp);
        } else if self.reachable(idx) {
            let worn = matches!(p.place, Place::Worn(_));
            let in_hands = matches!(p.place, Place::Strap(Strap::Hands, _));
            if !p.broken {
                if def.has("edible") {
                    out.push(if def.has("drink") { Action::Drink } else { Action::Eat });
                }
                if def.has("book") || def.has("scroll") {
                    out.push(Action::Read);
                }
                if def.has("tool") || def.kind == "salt" {
                    out.push(Action::Use);
                }
            }
            if let Some(whet) = self.whet_action(idx)
                && self.whetstone().is_some()
            {
                out.push(whet);
            }
            if let Some(raise) = self.raise_action(idx) {
                out.push(raise);
            }
            let wearable = Worn::parse(&def.wear).is_some();
            let wieldable = def.has("weapon") || def.has("offhand");
            if worn || in_hands {
                out.push(Action::Unequip);
            } else if !p.broken && (wearable || wieldable || (def.holds > 0.0 && self.holding(idx).is_some())) {
                out.push(Action::Equip);
            }
            if !matches!(p.place, Place::Strap(Strap::Belt, _)) && Strap::Belt.lug(&def) > 0 && !worn {
                out.push(Action::Belt);
            }
            if self.free_sheath_for(idx).is_some() {
                out.push(Action::Sheathe);
            }
            if !worn && !in_hands || !wearable {
                out.push(Action::Drop);
            }
            if worn || in_hands {
                out.push(Action::Drop);
            }
        }
        out.push(Action::Inspect);
        out.dedup();
        out
    }

    /// Puts it on (armour, clothing, a belt) or into the hands (a weapon). Something already on that place goes into the pack. Where it went, or why not.
    pub fn equip(&mut self, idx: usize) -> Result<Place, String> {
        let def = self.def(&self.pieces[idx].name);
        // a sheath that holds a blade: the blade is what is drawn
        if def.holds > 0.0
            && let Some(blade) = self.holding(idx)
        {
            return self.equip(blade);
        }
        if self.pieces[idx].broken {
            return Err("It is broken".into());
        }
        let rot = self.pieces[idx].rot;
        if let Some(w) = Worn::parse(&def.wear) {
            let place = Place::Worn(w);
            if let Some(other) = (0..self.pieces.len()).find(|&i| i != idx && self.pieces[i].place == place) {
                // the one that is there goes away first (onto the belt if it hangs there, else into the pack)
                self.unequip(other)?;
            }
            self.can_place(idx, place, rot)?;
            self.put(idx, place, rot);
            return Ok(place);
        }
        if def.has("offhand") {
            // a grimoire, a lamp held up: the second hand. What is there goes away first; a weapon in the first hand stays.
            let place = Place::Strap(Strap::Hands, 1);
            if let Some(other) = (0..self.pieces.len()).find(|&i| i != idx && self.pieces[i].place == place) {
                self.unequip(other)?;
            }
            for at in [1, 0] {
                let place = Place::Strap(Strap::Hands, at);
                if self.can_place(idx, place, rot).is_ok() {
                    self.put(idx, place, rot);
                    return Ok(place);
                }
            }
            return Err("The hands have no room for it".into());
        }
        if def.has("weapon") {
            // what the hands hold goes away first (onto the belt or into the pack), then the new weapon is drawn: the thing held in the second hand stays, unless the weapon takes both
            for attempt in 0..2 {
                for at in 0..Strap::Hands.capacity() {
                    let place = Place::Strap(Strap::Hands, at);
                    if self.can_place(idx, place, rot).is_ok() {
                        self.put(idx, place, rot);
                        return Ok(place);
                    }
                }
                if attempt == 1 {
                    break;
                }
                let both = def.hands >= 2;
                let held: Vec<usize> = (0..self.pieces.len()).filter(|&i| i != idx && matches!(self.pieces[i].place, Place::Strap(Strap::Hands, _)) && (both || !self.def(&self.pieces[i].name).has("offhand"))).collect();
                if held.is_empty() {
                    break;
                }
                for other in held {
                    self.unequip(other)?;
                }
            }
            return Err("The hands have no room for it".into());
        }
        Err("It cannot be equipped".into())
    }

    /// Takes it off or puts it away: onto the belt if it hangs there (a weapon), else into the pack, else on a strap.
    pub fn unequip(&mut self, idx: usize) -> Result<Place, String> {
        let def = self.def(&self.pieces[idx].name);
        if matches!(self.pieces[idx].place, Place::Strap(Strap::Hands, _)) && self.sheathe(idx).is_ok() {
            return Ok(self.pieces[idx].place);
        }
        if Strap::Belt.lug(&def) > 0 && self.to_belt(idx).is_ok() {
            return Ok(self.pieces[idx].place);
        }
        if self.pieces[idx].place == Place::Worn(Worn::Waist) {
            self.can_place(idx, Place::Pack(0, 0), 0).or_else(|why| if why.starts_with("Empty") { Err(why) } else { Ok(()) })?;
        }
        let from = self.pieces[idx].place;
        // not onto the place it is leaving
        match self.stow(idx) {
            Some(_) => Ok(self.pieces[idx].place),
            None => {
                self.pieces[idx].place = from;
                Err("The pack and the straps are full".into())
            }
        }
    }

    /// Hangs it from the first free slot of the belt where it fits.
    pub fn to_belt(&mut self, idx: usize) -> Result<Place, String> {
        self.to_strap(idx, Strap::Belt)
    }

    /// Hangs it from the first free place of a strap where it fits (the belt, the hip, the back, the hands).
    pub fn to_strap(&mut self, idx: usize, strap: Strap) -> Result<Place, String> {
        let rot = self.pieces[idx].rot;
        let mut why = format!("The {} has no room for it", strap.name());
        for at in 0..self.capacity(strap) {
            let place = Place::Strap(strap, at);
            match self.can_place(idx, place, rot) {
                Ok(()) => {
                    self.put(idx, place, rot);
                    return Ok(place);
                }
                Err(w) if w.starts_with("It does not") => return Err(w),
                Err(w) => why = w,
            }
        }
        Err(why)
    }

    /// Picks a piece up from the ground into the pack or a strap (or onto a pile of the same).
    pub fn pick_up(&mut self, idx: usize) -> Result<Added, String> {
        if !matches!(self.pieces[idx].place, Place::Ground(..)) {
            return Err("It is not on the ground".into());
        }
        if self.pieces[idx].foreign != 0 {
            // everybody's: only the world's word gives it, and who reaches first gets it
            let record = self.pieces[idx].foreign;
            if !self.claims.contains(&record) {
                self.claims.push(record);
            }
            return Err("You reach for it".into());
        }
        if let Some(to) = (0..self.pieces.len()).find(|&t| self.can_stack(idx, t) && self.carried(t)) {
            self.stack_into(idx, to);
            return Ok(Added::Stacked);
        }
        let from = self.pieces[idx].place;
        match self.stow(idx) {
            Some(added) => Ok(added),
            None => {
                self.pieces[idx].place = from;
                Err("Your bag is full".into())
            }
        }
    }

    /// The nearest piece on the ground within `reach` metres of the hero.
    pub fn ground_near(&self, reach: f32) -> Option<usize> {
        (0..self.pieces.len())
            .filter_map(|i| match self.pieces[i].place {
                Place::Ground(x, z) => Some((i, (x - self.hero.0).hypot(z - self.hero.1))),
                _ => None,
            })
            .filter(|&(_, d)| d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// A point on the ground pulled in to within `DROP_REACH` of the hero, so what is dropped there can be picked up again without walking.
    pub fn within_reach(&self, at: (f32, f32)) -> (f32, f32) {
        let (dx, dz) = (at.0 - self.hero.0, at.1 - self.hero.1);
        let d = dx.hypot(dz);
        if d <= DROP_REACH {
            return at;
        }
        (self.hero.0 + dx / d * DROP_REACH, self.hero.1 + dz / d * DROP_REACH)
    }

    /// Drops a carried piece on the ground at a point (or round the hero when it is not given).
    pub fn drop_piece(&mut self, idx: usize, at: Option<(f32, f32)>) {
        let (x, z) = match at {
            Some(p) => self.within_reach(p),
            None => self.next_drop(),
        };
        let rot = self.pieces[idx].rot;
        self.put(idx, Place::Ground(x, z), rot);
        let uid = self.pieces[idx].uid;
        self.offer(uid);
    }

    /// Puts a thing of the world on the ground at a point (a drop of a creature, a reward left on the floor).
    pub fn lay(&mut self, name: &str, meta: Option<Meta>, at: (f32, f32)) -> u32 {
        if !self.ready {
            self.wait_for_data(&format!("{name}=1"));
            return 0;
        }
        let uid = self.mint();
        let mut piece = Piece::new(name, Place::Ground(at.0, at.1));
        piece.uid = uid;
        piece.meta = meta;
        self.pieces.push(piece);
        self.touch();
        uid
    }

    /// The share of a blow the worn armour keeps off (0 to 0.75).
    pub fn defense(&self) -> f32 {
        self.pieces.iter().filter(|p| matches!(p.place, Place::Worn(_)) && !p.broken).map(|p| self.def(&p.name).defense * tier_mul(TIER_DEFENSE, p.meta.as_ref().map_or(0, |m| m.tier))).sum::<f32>().clamp(0.0, 0.75)
    }

    /// Points of wear a piece can take before it breaks, and what is left of them. None when it does not wear by points.
    pub fn condition(&self, idx: usize) -> Option<(f32, f32)> {
        let p = &self.pieces[idx];
        let max = self.base_points(idx) * tier_mul(TIER_DURABILITY, self.tier_of(idx));
        if max > 0.0 { Some((((1.0 - p.wear.clamp(0.0, 1.0)) * max).ceil(), max)) } else { None }
    }

    /// The points of wear a piece has of its own (a made piece) or of its kind, before its tier counts.
    fn base_points(&self, idx: usize) -> f32 {
        let p = &self.pieces[idx];
        let own = p.meta.as_ref().map_or(0.0, |m| m.durability);
        if own > 0.0 { own } else { self.def(&p.name).durability }
    }

    /// The tier of a piece, 0 Copper to 7 Platinum.
    pub fn tier_of(&self, idx: usize) -> u8 {
        self.pieces[idx].meta.as_ref().map_or(0, |m| m.tier)
    }

    /// Whether this kind of piece has numbers a tier can lift: a weapon, a shield, armour, clothing that keeps off a blow, a tool.
    pub fn can_tier(&self, idx: usize) -> bool {
        let def = self.def(&self.pieces[idx].name);
        def.has("weapon") || def.has("offhand") || def.has("armour") || def.has("tool") || def.defense > 0.0
    }

    /// The Grade ember the hero carries (reachable, not broken): its index.
    pub fn ember(&self) -> Option<usize> {
        (0..self.pieces.len()).find(|&i| self.pieces[i].name == EMBER && !self.pieces[i].broken && self.carried(i))
    }

    /// Why a piece cannot have its tier raised now, empty when it can (the ember has to be carried).
    pub fn why_not_raise(&self, idx: usize) -> String {
        let p = &self.pieces[idx];
        if p.name == EMBER || !self.can_tier(idx) {
            return "Nothing in it takes a higher grade".into();
        }
        if p.count > 1 {
            return "Take one out of the pile first".into();
        }
        if usize::from(self.tier_of(idx)) + 1 >= TIER_NAMES.len() {
            return "It is Platinum, the highest grade".into();
        }
        if p.broken {
            return "Mend it first: a broken piece cannot take the ember".into();
        }
        if self.ember().is_none() {
            return format!("It needs a {EMBER} in the pack");
        }
        String::new()
    }

    /// What the ember can do for this piece from the bag: Raise when it can, None otherwise (nothing is offered without an ember in reach).
    pub fn raise_action(&self, idx: usize) -> Option<Action> {
        (self.why_not_raise(idx).is_empty() && self.reachable(idx)).then_some(Action::Raise)
    }

    /// Works a Grade ember into the piece: the ember is used up and the piece goes up one tier (its numbers grow by the tier table). The new tier, or why not.
    pub fn raise(&mut self, idx: usize) -> Result<u8, String> {
        let why = self.why_not_raise(idx);
        if !why.is_empty() {
            return Err(why);
        }
        let uid = self.pieces[idx].uid;
        let ember = self.ember().ok_or_else(|| format!("It needs a {EMBER} in the pack"))?;
        self.consume(ember);
        let idx = self.find(uid).ok_or("It was lost")?;
        let meta = self.pieces[idx].meta.get_or_insert_with(Meta::default);
        meta.tier += 1;
        let tier = meta.tier;
        meta.history.push(format!("Raised to {} grade", tier_name(tier)));
        self.touch();
        Ok(tier)
    }

    /// The id of the material that counts most for a piece: its head or blade if it was made with one, else the material of its item. Empty when the table does not know it.
    pub fn matter_of(&self, idx: usize) -> String {
        let p = &self.pieces[idx];
        if let Some(m) = &p.meta {
            for part in ["head", "blade"] {
                if !m.part(part).is_empty() {
                    return m.part(part).to_string();
                }
            }
        }
        let def = self.def(&p.name);
        self.table.id_of(&def.material).unwrap_or_default().to_string()
    }

    /// The eight properties of the material of a piece (all zero when unknown).
    pub fn props_of(&self, idx: usize) -> Props {
        self.table.props(&self.matter_of(idx))
    }

    /// A piece with the flag `cuts` has an edge; anything else that wears has a finish.
    pub fn edged(&self, idx: usize) -> bool {
        self.def(&self.pieces[idx].name).flags.iter().any(|f| f == "cuts")
    }

    /// The two bars of a piece, None for what has none (food, a hide, a scroll: it is used up or it spoils instead).
    pub fn bars(&self, idx: usize) -> Option<Bars> {
        let def = self.def(&self.pieces[idx].name);
        if !def.breaks() {
            return None;
        }
        let (now, max) = self.condition(idx)?;
        Some(Bars { integrity: now, max, edge: self.pieces[idx].edge.clamp(0.0, 1.0), edged: self.edged(idx) })
    }

    /// Takes a cost off the two bars of a piece: points of integrity and a share of the edge. True when it broke just now.
    pub fn wear_by(&mut self, idx: usize, cost: Cost) -> bool {
        self.pieces[idx].edge = (self.pieces[idx].edge - cost.edge).clamp(0.0, 1.0);
        self.wear_piece(idx, cost.integrity)
    }

    /// Wears a piece by points (or by the kind's wear per use when it has no points). True when it broke just now.
    pub fn wear_piece(&mut self, idx: usize, points: f32) -> bool {
        if self.pieces[idx].broken {
            return false;
        }
        let def = self.def(&self.pieces[idx].name);
        let by = match self.condition(idx) {
            Some((_, max)) => points / max,
            None => def.wear_use.max(0.0) * points,
        };
        self.pieces[idx].wear += by;
        self.touch();
        if self.pieces[idx].wear >= 1.0 && def.breaks() {
            self.pieces[idx].wear = 1.0;
            self.pieces[idx].broken = true;
            return true;
        }
        false
    }

    /// What is left of the edge of the weapon in the hands (1 when none is held).
    pub fn wield_edge(&self) -> f32 {
        (0..self.pieces.len()).find(|&i| matches!(self.pieces[i].place, Place::Strap(Strap::Hands, _)) && self.def(&self.pieces[i].name).has("weapon")).map_or(1.0, |i| self.pieces[i].edge)
    }

    /// The word a piece gives its edge ("keen", "dull"...) or its finish ("bright", "rough"...).
    pub fn edge_word(&self, idx: usize) -> &'static str {
        wear::edge_word(self.pieces[idx].edge, self.edged(idx))
    }

    /// What a piece can be put to a whetstone for: Sharpen for an edge that is not keen, Polish for the finish of metal or glass, None when it needs nothing or cannot.
    pub fn whet_action(&self, idx: usize) -> Option<Action> {
        let p = &self.pieces[idx];
        if p.broken || p.edge > 0.97 || !self.def(&p.name).breaks() {
            return None;
        }
        if self.edged(idx) {
            return Some(Action::Sharpen);
        }
        matches!(self.table.get(&self.matter_of(idx)).map(|m| m.category.as_str()), Some("metal" | "crystal")).then_some(Action::Polish)
    }

    /// The whetstone the hero carries (reachable, not broken): its index.
    pub fn whetstone(&self) -> Option<usize> {
        (0..self.pieces.len()).find(|&i| self.pieces[i].name == "Whetstone" && !self.pieces[i].broken && self.carried(i))
    }

    /// Puts the edge (or the finish) back to keen. The stone takes a little metal: the most the piece can take falls by `GRIND_LOSS`. Why not, when it is refused.
    pub fn whet(&mut self, idx: usize) -> Result<(), &'static str> {
        if self.whet_action(idx).is_none() {
            return Err("It needs nothing of the stone");
        }
        self.condition(idx).ok_or("It does not wear")?;
        // the points are kept without the tier, which counts again when they are read
        let max = self.base_points(idx);
        let kept = (max * (1.0 - wear::GRIND_LOSS)).max(1.0);
        let left = 1.0 - self.pieces[idx].wear;
        let meta = self.pieces[idx].meta.get_or_insert_with(Meta::default);
        meta.durability = kept;
        self.pieces[idx].wear = (1.0 - left * max / kept).clamp(0.0, 1.0);
        self.pieces[idx].edge = 1.0;
        self.touch();
        Ok(())
    }

    /// A smith or a mending gave the edge back whole (the repairs call this).
    pub fn regrind(&mut self, idx: usize) {
        self.pieces[idx].edge = 1.0;
        self.touch();
    }

    /// The piece with pages held in the hands (a grimoire): its index.
    pub fn held_book(&self) -> Option<usize> {
        (0..self.pieces.len()).find(|&i| matches!(self.pieces[i].place, Place::Strap(Strap::Hands, _)) && !self.pieces[i].broken && self.def(&self.pieces[i].name).pages > 0)
    }

    /// Writes a page (a new one, or the one of that name again). Where it went: its number, or why not ("no room", "no pages").
    pub fn write_page(&mut self, idx: usize, name: &str, text: &str) -> Result<usize, &'static str> {
        let room = usize::from(self.def(&self.pieces[idx].name).pages);
        if room == 0 {
            return Err("no pages");
        }
        let meta = self.pieces[idx].meta.get_or_insert_with(Meta::default);
        let placed = if let Some(at) = meta.pages.iter().position(|(n, _)| n == name) {
            meta.pages[at].1 = text.into();
            Ok(at)
        } else if meta.pages.len() >= room {
            Err("no room")
        } else {
            meta.pages.push((name.into(), text.into()));
            Ok(meta.pages.len() - 1)
        };
        self.touch();
        placed
    }

    /// Tears a page out: its name and text.
    pub fn tear_page(&mut self, idx: usize, at: usize) -> Option<(String, String)> {
        let meta = self.pieces[idx].meta.as_mut()?;
        if at >= meta.pages.len() {
            return None;
        }
        let page = meta.pages.remove(at);
        self.touch();
        Some(page)
    }

    /// The weapon in the hands (broken or not): its index.
    pub fn wielded(&self) -> Option<usize> {
        (0..self.pieces.len()).find(|&i| matches!(self.pieces[i].place, Place::Strap(Strap::Hands, _)) && self.def(&self.pieces[i].name).has("weapon"))
    }

    /// A broken weapon is what the hands hold: it still hangs there, but it only bruises.
    pub fn wield_broken(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p.place, Place::Strap(Strap::Hands, _)) && p.broken && self.def(&p.name).has("weapon"))
    }

    /// A blow landed with the weapon in the hands: it wears. The name of the weapon if it broke.
    pub fn wield_hit(&mut self, points: f32) -> Option<String> {
        self.wield_wear(Cost { integrity: points, edge: 0.0 })
    }

    /// The weapon in the hands pays a cost (a blow that landed, a blow it stopped). The name of the weapon if it broke.
    pub fn wield_wear(&mut self, cost: Cost) -> Option<String> {
        let idx = self.wield_index()?;
        let name = self.pieces[idx].shown();
        self.wear_by(idx, cost).then_some(name)
    }

    fn wield_index(&self) -> Option<usize> {
        (0..self.pieces.len()).find(|&i| matches!(self.pieces[i].place, Place::Strap(Strap::Hands, _)) && !self.pieces[i].broken && self.def(&self.pieces[i].name).has("weapon"))
    }

    /// The properties of the head of the weapon in the hands (None when none is held).
    pub fn wield_props(&self) -> Option<Props> {
        self.wield_index().map(|i| self.props_of(i))
    }

    /// Whether the weapon in the hands cuts or pierces (it has an edge) rather than crushes: a made piece says it by its measures.
    pub fn wield_edged(&self) -> bool {
        self.wield_index().is_some_and(|i| match self.pieces[i].meta.as_ref().filter(|m| !m.measures.is_empty()) {
            Some(m) => self.edged(i) && (m.measure("edge") > 0.0 || m.measure("point") > 0.5),
            None => self.edged(i),
        })
    }


    /// The hero took a blow of this much: one piece of the armour that was worn takes it (the chest more than the rest) and wears. The name of the piece if it broke.
    pub fn armour_hit(&mut self, blow: f32) -> Option<String> {
        let worn: Vec<usize> = (0..self.pieces.len()).filter(|&i| matches!(self.pieces[i].place, Place::Worn(w) if w != Worn::Waist) && !self.pieces[i].broken && self.def(&self.pieces[i].name).defense > 0.0).collect();
        if worn.is_empty() {
            return None;
        }
        let weight = |i: usize| if self.pieces[i].place == Place::Worn(Worn::Chest) { 3 } else { 1 };
        let total: u32 = worn.iter().map(|&i| weight(i)).sum();
        self.blows = self.blows.wrapping_add(1);
        let mut pick = self.blows.wrapping_mul(2654435761) % total;
        let mut chosen = worn[0];
        for &i in &worn {
            if pick < weight(i) {
                chosen = i;
                break;
            }
            pick -= weight(i);
        }
        let name = self.pieces[chosen].shown();
        self.wear_by(chosen, wear::worn(blow)).then_some(name)
    }

    /// One use of the piece: a portion if it has charges (it goes with the last one), else the piece itself. True when it is gone.
    pub fn consume(&mut self, idx: usize) -> bool {
        if let Some(m) = self.pieces[idx].meta.as_mut()
            && m.charges > 1
        {
            m.charges -= 1;
            self.touch();
            return false;
        }
        self.take_one(idx)
    }

    /// The card of a piece that is not in this bag (a trade token, `Bread|3|0|-|0.000` or `Salt=2`): the piece is laid down for a moment, read, and taken away.
    pub fn inspect_token(&mut self, token: &str) -> Vec<String> {
        let mut piece = match parse_piece(&token.replacen("|-|", "|P-1,-1|", 1)) {
            Some(p) => p,
            None => match token.rsplit_once('=') {
                Some((name, n)) => Piece { name: name.to_string(), count: n.parse().unwrap_or(1), rot: 0, place: Place::Pack(-1, -1), wear: 0.0, edge: 1.0, uid: 0, meta: None, broken: false, foreign: 0, offer: false },
                None => return vec![],
            },
        };
        if matches!(piece.place, Place::Sheathed(_)) {
            piece.place = Place::Pack(-1, -1);
        }
        self.pieces.push(piece);
        let idx = self.pieces.len() - 1;
        let card = self.inspect(idx);
        self.pieces.pop();
        card
    }

    /// What there is to read about a piece: its names, who made it and how, what it is made of, how worn it is, what is left, the seal, its history.
    pub fn inspect(&self, idx: usize) -> Vec<String> {
        let p = &self.pieces[idx];
        let def = self.def(&p.name);
        let mut out = vec![];
        let meta = p.meta.clone().unwrap_or_default();
        out.push(if meta.title.is_empty() { p.name.clone() } else { format!("\"{}\" ({})", meta.title, p.name) });
        let mut line = String::new();
        if meta.tier > 0 {
            line.push_str(&format!("{} grade, ", tier_name(meta.tier)));
        }
        if !meta.grade.is_empty() {
            line.push_str(&format!("{} ", meta.grade));
        }
        line.push_str(&def.kind);
        if !def.material.is_empty() && meta.materials.is_empty() {
            line.push_str(&format!(", {}", def.material));
        }
        out.push(line);
        if let Some(s) = self.sheath_of(idx) {
            out.push(format!("In its sheath ({}): {:.1} s to draw", self.pieces[s].shown(), self.access(idx)));
        }
        if def.holds > 0.0 {
            out.push(match self.holding(idx) {
                Some(b) => format!("Holds {} (takes blades up to {:.0} cm)", self.pieces[b].shown(), def.holds * 100.0),
                None => format!("Empty: takes a blade up to {:.0} cm", def.holds * 100.0),
            });
        }
        if !meta.maker.is_empty() || !meta.when.is_empty() || !meta.place.is_empty() {
            let mut made = "Made".to_string();
            if !meta.maker.is_empty() {
                made.push_str(&format!(" by {}", meta.maker));
            }
            if !meta.when.is_empty() {
                made.push_str(&format!(", {}", meta.when));
            }
            if !meta.place.is_empty() {
                made.push_str(&format!(" in {}", meta.place));
            }
            out.push(made);
        }
        for (n, o) in &meta.materials {
            out.push(if o.is_empty() { format!("Of {n}") } else { format!("Of {n}: {o}") });
        }
        if let Some(bars) = self.bars(idx) {
            if p.broken {
                out.push("Broken: it wants repair".into());
            }
            out.push(format!("Integrity {} {:.0}/{:.0}", text_bar(bars.integrity / bars.max), bars.integrity, bars.max));
            out.push(format!("{} {} {:.0}% ({})", if bars.edged { "Edge" } else { "Finish" }, text_bar(bars.edge), bars.edge * 100.0, self.edge_word(idx)));
        } else if p.broken {
            out.push("Broken: it wants repair".into());
        } else if p.wear > 0.08 {
            out.push(format!("Worn {}%", (p.wear * 100.0) as i32));
        }
        if let Some(f) = meta.formula() {
            let n = |name: &str| f.get(name).unwrap_or(1.0);
            out.push(format!("material x{:.2}  work x{:.2}  layers x{:.2}", n("material"), n("work"), n("layers")));
            out.push(format!("fit x{:.2}  hand x{:.2}  tool x{:.2}", n("fit"), n("hand"), n("tool")));
            if let Some(v) = f.verdict() {
                out.push(v);
            }
        }
        if let Some(m) = self.table.get(&self.matter_of(idx)) {
            out.push(format!("{}: hardness {}, toughness {}, corrosion {}", m.name, trim(m.props.hardness), trim(m.props.toughness), trim(m.props.corrosion)));
        }
        let engraved = meta.seal.contains('|');
        if !engraved && (def.charges > 0 || meta.charges > 0) {
            out.push(format!("Left: {} of {}", meta.charges, def.charges.max(meta.charges)));
        }
        if def.defense > 0.0 {
            out.push(format!("Keeps off {}% of a blow", (def.defense * tier_mul(TIER_DEFENSE, meta.tier) * 100.0).round() as i32));
        }
        if meta.tier > 0 {
            let mut said = vec![];
            if def.has("weapon") || def.has("offhand") {
                said.push(format!("blows x{:.2}", tier_mul(TIER_POWER, meta.tier)));
            }
            if def.defense > 0.0 {
                said.push(format!("keeps off x{:.2}", tier_mul(TIER_DEFENSE, meta.tier)));
            }
            said.push(format!("lasts x{:.2}", tier_mul(TIER_DURABILITY, meta.tier)));
            out.push(format!("{} grade: {}", tier_name(meta.tier), said.join(", ")));
        }
        if def.belt_slots > 0 {
            out.push(format!("{} quick slots on the belt", def.belt_slots.clamp(1, 3)));
        }
        if !meta.parts.is_empty() {
            out.push(meta.parts.iter().map(|(p, m)| format!("{p}: {m}")).collect::<Vec<_>>().join(", "));
        }
        let metres: Vec<String> = meta.measures.iter().filter(|(n, _)| ["length", "head", "width"].contains(&n.as_str())).map(|(n, v)| format!("{n} {:.0} cm", v * 100.0)).collect();
        if !metres.is_empty() {
            out.push(metres.join(", "));
        }
        if engraved {
            // an engraved seal is kept as "what it says|how much light it holds|the seal"; the light left is the charges
            let mut bits = meta.seal.splitn(3, '|');
            let says = bits.next().unwrap_or_default();
            let holds = bits.next().unwrap_or_default();
            out.push(format!("Engraved: {says}"));
            out.push(format!("Stored light {} of {holds}", meta.charges));
        } else if !meta.seal.is_empty() {
            out.push(format!("Seal cut in it: {}", meta.seal));
        }
        out.push(format!("{:.1} kg", self.kg(idx)));
        if !def.text.is_empty() {
            out.push(def.text.clone());
        }
        let skip = meta.history.len().saturating_sub(3);
        for h in &meta.history[skip..] {
            out.push(format!("- {h}"));
        }
        out
    }

    /// The names of what is on a place of the body: "head", "chest", "arms" or "legs" (worn), or a strap ("hands", "back", "belt", "hip"), with commas; empty when nothing is there.
    pub fn on(&self, place: &str) -> String {
        let names: Vec<&str> = self
            .pieces
            .iter()
            .filter(|p| match p.place {
                Place::Worn(w) => w.name() == place,
                Place::Strap(s, _) => s.name() == place,
                _ => false,
            })
            .map(|p| p.name.as_str())
            .collect();
        names.join(", ")
    }

    /// The number of the first piece on a place (worn or on a strap), 0 when there is none.
    pub fn uid_on(&self, place: &str) -> i64 {
        self.pieces
            .iter()
            .find(|p| match p.place {
                Place::Worn(w) => w.name() == place,
                Place::Strap(s, _) => s.name() == place,
                _ => false,
            })
            .map_or(0, |p| i64::from(p.uid))
    }

    /// Uses one up, from what can be reached: true if there was one.
    pub fn take(&mut self, name: &str) -> bool {
        let Some(i) = (0..self.pieces.len()).find(|&i| self.pieces[i].name == name && !self.pieces[i].broken && self.reachable(i)) else { return false };
        self.consume(i);
        true
    }

    /// One of the piece is used up; true when the piece went with it.
    pub fn take_one(&mut self, idx: usize) -> bool {
        self.pieces[idx].count -= 1;
        self.touch();
        if self.pieces[idx].count == 0 {
            self.pieces.remove(idx);
            return true;
        }
        false
    }

    pub fn count(&self, name: &str) -> u32 {
        (0..self.pieces.len()).filter(|&i| self.pieces[i].name == name && !self.pieces[i].broken && self.reachable(i)).map(|i| self.pieces[i].count).sum()
    }

    /// The seconds to take one of these into the hands, from the nearest place that has it (-1: none).
    pub fn access_of(&self, name: &str) -> f32 {
        (0..self.pieces.len()).filter(|&i| self.pieces[i].name == name && !self.pieces[i].broken && self.reachable(i)).map(|i| self.access(i)).fold(-1.0, |a, b| if a < 0.0 || b < a { b } else { a })
    }

    /// How worn the most worn reachable piece of this name is: 0 as new, 1 about to break. -1 when there is none.
    pub fn wear_of(&self, name: &str) -> f32 {
        (0..self.pieces.len()).filter(|&i| self.pieces[i].name == name && self.reachable(i)).map(|i| self.pieces[i].wear).fold(-1.0, f32::max)
    }

    /// Wears one of these by a use.
    pub fn wear_use(&mut self, name: &str) -> bool {
        let Some(i) = (0..self.pieces.len()).find(|&i| self.pieces[i].name == name && self.reachable(i)) else { return false };
        let rate = self.def(name).wear_use;
        self.pieces[i].wear += rate;
        self.touch();
        true
    }

    /// Spreads the pieces of a hide that wore out on the ground round it.
    fn spill(&mut self, at: (f32, f32)) {
        let mut n = 0;
        for p in &mut self.pieces {
            if matches!(p.place, Place::Hide(..)) {
                let a = n as f32 * 1.7;
                p.place = Place::Ground(at.0 + a.cos() * 0.8, at.1 + a.sin() * 0.8);
                n += 1;
            }
        }
        self.laid = false;
    }

    /// How open a piece lies to the weather: on the ground most, in the pack least.
    fn exposure(place: Place) -> f32 {
        match place {
            Place::Ground(..) => 1.5,
            Place::Pack(..) => 0.4,
            Place::Strap(Strap::Hands, _) | Place::Worn(_) | Place::Hide(..) => 1.0,
            Place::Strap(..) => 0.7,
            // a blade in its sheath is kept from the damp
            Place::Sheathed(..) => 0.3,
        }
    }

    /// Time passes. What is organic ages by its corrosion (faster on the ground and the hide, and in the wet: it rots). What lies in the wet rusts: its edge or finish goes by its corrosion,
    /// and when that is gone and the corrosion is high the rust eats the integrity. The names of what broke.
    pub fn tick(&mut self, dt: f32) -> Vec<String> {
        let mut broke = vec![];
        let minutes = dt / 60.0;
        let mut i = 0;
        while i < self.pieces.len() {
            if self.pieces[i].broken {
                i += 1;
                continue;
            }
            let def = self.def(&self.pieces[i].name);
            let place = self.pieces[i].place;
            let (corrosion, category) = self.table.get(&self.matter_of(i)).map_or((0.0, String::new()), |m| (m.props.corrosion, m.category.clone()));
            // oil bluing (a measure of the piece, 0 to 1) halves the rust a blade takes
            let blued = self.pieces[i].meta.as_ref().map_or(0.0, |m| m.measure("blued")).clamp(0.0, 1.0);
            // a polished face keeps less scale and fewer pits for the rust to start in
            let polished = self.pieces[i].meta.as_ref().map_or(0.0, |m| m.measure("polish")).clamp(0.0, 1.0);
            let corrosion = if category == "metal" { corrosion * (1.0 - 0.5 * blued - 0.2 * polished) } else { corrosion };
            let place_age = match place {
                Place::Ground(..) => 2.0,
                Place::Hide(..) => 1.4,
                _ => 1.0,
            };
            if AGES.contains(&category.as_str()) {
                // a piece that says how many days it keeps (a dish: salted, smoked or fresh) goes by that, in game days of 36 minutes; the rest by its matter
                let keeps = self.pieces[i].meta.as_ref().map_or(0.0, |m| m.measure("keeps"));
                let rate = if keeps > 0.0 { 1.0 / (keeps * DAY_MINUTES) } else { wear::spoil(corrosion) };
                self.pieces[i].wear += rate * place_age * (1.0 + self.wet) * minutes;
            }
            if category == "paper" && self.wet > 0.0 {
                self.pieces[i].wear += wear::spoil(corrosion) * 4.0 * self.wet * Self::exposure(place) * minutes;
            }
            if def.breaks() && self.wet > 0.0 {
                let exposure = Self::exposure(place);
                let rusted = wear::rust(corrosion, self.wet, exposure, minutes);
                self.pieces[i].edge = (self.pieces[i].edge - rusted).max(0.0);
                if self.pieces[i].edge <= 0.0 {
                    self.pieces[i].wear += wear::rot(corrosion, self.wet, exposure, minutes);
                }
            }
            if self.pieces[i].wear >= 1.0 && def.breaks() {
                self.pieces[i].wear = 1.0;
                self.pieces[i].broken = true;
                broke.push(self.pieces[i].shown());
            } else if self.pieces[i].wear >= 1.0 {
                broke.push(self.pieces[i].name.clone());
                if def.kind == "hide" {
                    let at = if let Place::Ground(x, z) = self.pieces[i].place { (x, z) } else { self.hero };
                    self.spill(at);
                }
                self.pieces[i].wear = 0.0;
                if self.take_one(i) {
                    continue;
                }
            }
            i += 1;
        }
        broke
    }

    /// Lays the hide out at a place on the ground: seconds it takes.
    pub fn lay_hide(&mut self, at: (f32, f32)) -> Result<f32, String> {
        let Some(h) = self.hide_index() else { return Err("You carry no hide".into()) };
        if self.laid {
            return Err("The hide is already open".into());
        }
        let time = self.lay_time();
        self.pieces[h].place = Place::Ground(at.0, at.1);
        self.laid = true;
        self.touch();
        Ok(time)
    }

    fn on_hide(&self) -> f32 {
        self.pieces.iter().filter(|p| matches!(p.place, Place::Hide(..))).count() as f32
    }

    /// Seconds to unroll the hide, and to roll it up with what lies on it.
    pub fn lay_time(&self) -> f32 {
        1.5 + 0.35 * self.on_hide().clamp(1.0, 6.0)
    }

    pub fn roll_time(&self) -> f32 {
        2.0 + 0.4 * self.on_hide()
    }

    /// Rolls the laid hide up, what lies on it inside: seconds it takes.
    pub fn roll_hide(&mut self) -> Result<f32, String> {
        if !self.laid {
            return Err("The hide is not open".into());
        }
        if !self.hide_near() {
            return Err("The hide is too far to roll up".into());
        }
        let time = self.roll_time();
        self.laid = false;
        self.touch();
        Ok(time)
    }

    /// The bag as text for a save. What is everybody's on the ground (`foreign`) is not the bag's and is not written.
    pub fn dump(&self) -> String {
        let mut out: Vec<String> = vec![];
        if self.laid {
            out.push("@laid".into());
        }
        let kept: Vec<usize> = (0..self.pieces.len()).filter(|&i| self.pieces[i].foreign == 0).collect();
        let saved_at = |uid: u32| self.find(uid).and_then(|i| kept.iter().position(|k| *k == i)).unwrap_or(9999);
        for &i in &kept {
            out.push(self.piece_text(&self.pieces[i], &saved_at));
        }
        out.join(";")
    }

    fn piece_text(&self, p: &Piece, saved_at: &dyn Fn(u32) -> usize) -> String {
        let place = match p.place {
            Place::Sheathed(u) => format!("I{}", saved_at(u)),
            Place::Pack(x, y) => format!("P{x},{y}"),
            Place::Hide(x, y) => format!("H{x},{y}"),
            Place::Strap(s, at) => format!("S{}:{at}", s.name()),
            Place::Worn(w) => format!("W{}", w.name()),
            Place::Ground(x, z) => format!("G{x:.2},{z:.2}"),
        };
        let meta = p.meta.as_ref().map(Meta::encode).unwrap_or_default();
        format!("{}|{}|{}|{}|{:.3}|{}|{}|{:.3}", p.name, p.count, p.rot, place, p.wear, meta, u8::from(p.broken), p.edge)
    }

    // ---- people who play together: the ground is one for everybody

    /// What the hero put down that may be offered to the world: the number of each piece and its text.
    pub fn offers(&self) -> Vec<(u32, String)> {
        self.pieces.iter().filter(|p| p.offer && p.foreign == 0 && matches!(p.place, Place::Ground(..))).map(|p| (p.uid, self.piece_text(p, &|_| 9999))).collect()
    }

    /// Marks a piece on the ground as one to offer to the world (alone nobody asks for offers).
    pub fn offer(&mut self, uid: u32) {
        if let Some(i) = self.find(uid)
            && matches!(self.pieces[i].place, Place::Ground(..))
            && self.pieces[i].foreign == 0
            && self.def(&self.pieces[i].name).kind != "hide"
        {
            self.pieces[i].offer = true;
        }
    }

    /// The world did not take the offer (or nobody could ask): the piece stays the hero's own, where it lies.
    pub fn keep_own(&mut self, uid: u32) {
        if let Some(i) = self.find(uid) {
            self.pieces[i].offer = false;
        }
    }

    /// The world took the piece the hero offered: it is on the world's ground now and leaves this bag.
    pub fn given_to_the_world(&mut self, uid: u32) {
        if let Some(i) = self.find(uid) {
            self.pieces.remove(i);
            self.touch();
        }
    }

    /// A piece of the world's ground drawn here as a piece lying on it: its number, 0 when the text is not a piece on the ground.
    pub fn lay_foreign(&mut self, token: &str, record: u32) -> u32 {
        let Some(mut piece) = parse_piece(token).filter(|p| matches!(p.place, Place::Ground(..))) else { return 0 };
        if !self.ready {
            return 0;
        }
        piece.uid = self.mint();
        piece.foreign = record;
        let uid = piece.uid;
        self.pieces.push(piece);
        self.touch();
        uid
    }

    /// The numbers of the records of the world's ground drawn in this bag, each with the number of its piece.
    pub fn foreign_pieces(&self) -> Vec<(u32, u32, (f32, f32))> {
        self.pieces.iter().filter(|p| p.foreign != 0).filter_map(|p| if let Place::Ground(x, z) = p.place { Some((p.foreign, p.uid, (x, z))) } else { None }).collect()
    }

    /// Stops drawing the piece of a record.
    pub fn drop_foreign(&mut self, record: u32) {
        let before = self.pieces.len();
        self.pieces.retain(|p| p.foreign != record);
        if self.pieces.len() != before {
            self.touch();
        }
    }

    /// The world gave the hero a piece it took off its ground (the text as the world keeps it): it goes into the pack as if picked up, or lies at the hero's feet as their own.
    pub fn receive(&mut self, token: &str) -> Option<Added> {
        let mut piece = parse_piece(token)?;
        piece.foreign = 0;
        piece.offer = false;
        piece.uid = self.mint();
        piece.place = Place::Ground(0.0, 0.0);
        self.pieces.push(piece);
        let idx = self.pieces.len() - 1;
        self.touch();
        if let Some(to) = (0..idx).find(|&t| self.pieces[t].foreign == 0 && self.can_stack(idx, t) && self.carried(t)) {
            self.stack_into(idx, to);
            return Some(Added::Stacked);
        }
        if let Some(added) = self.stow(idx) {
            return Some(added);
        }
        let (x, z) = self.next_drop();
        self.put(idx, Place::Ground(x, z), 0);
        Some(Added::Ground)
    }

    /// Reads a save. Before the item data is loaded the text waits (`settle`).
    pub fn restore(&mut self, text: &str) {
        if !self.ready {
            self.pending = Some(text.to_string());
            return;
        }
        self.pending = None;
        self.pieces.clear();
        self.laid = false;
        self.give_list_or_pieces(text);
        self.loaded = true;
        self.touch();
    }

    /// Takes the text that waited for the data.
    pub fn settle(&mut self) {
        if self.ready
            && let Some(text) = self.pending.take()
        {
            self.restore(&text);
        }
        if self.ready {
            self.release_orphans();
        }
    }

    fn give_list_or_pieces(&mut self, text: &str) {
        // where each saved piece landed in the list (a sheathed one names its sheath by its place in the saved list)
        let mut saved: Vec<usize> = vec![];
        for token in text.split(';').filter(|t| !t.is_empty()) {
            if token == "@laid" {
                self.laid = true;
            } else if let Some(mut piece) = parse_piece(token) {
                piece.uid = self.mint();
                self.pieces.push(piece);
                saved.push(self.pieces.len() - 1);
            } else if let Some((name, n)) = token.rsplit_once('=')
                && let Ok(n) = n.parse::<u32>()
            {
                for _ in 0..n {
                    self.add(name);
                }
            }
        }
        // what came from another person's hand (a trade) has no place yet: it is put away, or lies at the feet
        for &i in &saved {
            if self.pieces[i].place == Place::Pack(-1, -1) && self.stow(i).is_none() {
                self.pieces[i].place = Place::Ground(self.hero.0, self.hero.1);
            }
        }
        for &i in &saved {
            if let Place::Sheathed(k) = self.pieces[i].place {
                let uid = saved.get(k as usize).map(|&s| self.pieces[s].uid).filter(|&u| u != self.pieces[i].uid);
                self.pieces[i].place = match uid {
                    Some(u) => Place::Sheathed(u),
                    None => Place::Ground(self.hero.0, self.hero.1),
                };
            }
        }
    }

    fn wait_for_data(&mut self, text: &str) {
        self.pending = Some(match self.pending.take() {
            Some(before) => format!("{before};{text}"),
            None => text.to_string(),
        });
    }

    /// Gives a list "Name=n;Name=n" (the way tests and the first bag are written).
    pub fn give_list(&mut self, text: &str) {
        if !self.ready {
            self.wait_for_data(text);
            return;
        }
        self.give_list_or_pieces(text);
    }

    pub fn clear(&mut self) {
        self.pieces.clear();
        self.laid = false;
        self.pending = None;
        self.loaded = true;
        self.touch();
    }
}

fn parse_piece(token: &str) -> Option<Piece> {
    let mut f = token.split('|');
    let name = f.next()?.to_string();
    let count = f.next()?.parse().ok()?;
    let rot = f.next()?.parse().ok()?;
    let place = f.next()?;
    let wear = f.next()?.parse().ok()?;
    let pair = |t: &str| -> Option<(i32, i32)> {
        let (a, b) = t.split_once(',')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    let place = match place.chars().next()? {
        'P' => {
            let (x, y) = pair(&place[1..])?;
            Place::Pack(x, y)
        }
        'H' => {
            let (x, y) = pair(&place[1..])?;
            Place::Hide(x, y)
        }
        'S' => {
            let (s, at) = place[1..].split_once(':')?;
            Place::Strap(Strap::parse(s)?, at.parse().ok()?)
        }
        'W' => Place::Worn(Worn::parse(&place[1..])?),
        // the number of the sheath in the saved list for now, the number of the piece after the whole list is read
        'I' => Place::Sheathed(place[1..].parse().ok()?),
        'G' => {
            let (x, z) = place[1..].split_once(',')?;
            Place::Ground(x.parse().ok()?, z.parse().ok()?)
        }
        _ => return None,
    };
    let meta = f.next().filter(|m| !m.is_empty()).map(Meta::decode);
    let broken = f.next() == Some("1");
    let edge = f.next().and_then(|e| e.parse().ok()).unwrap_or(1.0);
    Some(Piece { name, count, rot, place, wear, edge, uid: 0, meta, broken, foreign: 0, offer: false })
}
