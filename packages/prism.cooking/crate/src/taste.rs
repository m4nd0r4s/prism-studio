//! What a mouth finds in a piece, and what a whole plate or pot of stew is worth.
use crate::food::{Kind, Piece, K, ingredient};
use crate::stove::Stove;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    RawInside,
    Rare,
    Pink,
    JustRight,
    FallingApart,
    Overdone,
    Hard,
    Firm,
    Tender,
    Mushy,
}

impl Done {
    pub fn word(self) -> &'static str {
        match self {
            Done::RawInside => "raw inside",
            Done::Rare => "rare",
            Done::Pink => "pink",
            Done::JustRight => "just right",
            Done::FallingApart => "falling apart",
            Done::Overdone => "overdone",
            Done::Hard => "hard",
            Done::Firm => "firm",
            Done::Tender => "tender",
            Done::Mushy => "mushy",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crust {
    Pale,
    Browned,
    Golden,
    Burnt,
}

impl Crust {
    pub fn word(self) -> &'static str {
        match self {
            Crust::Pale => "pale",
            Crust::Browned => "browned",
            Crust::Golden => "golden",
            Crust::Burnt => "burnt",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Taste {
    /// The temperature the middle reached.
    pub middle: f64,
    pub done: Done,
    pub crust: Crust,
    /// Mean browning and the browning of the worse face.
    pub brown: f64,
    pub worst: f64,
    pub soft: f64,
    /// How much of its water is left, against the ingredient fresh (1 juicy, 0 dry).
    pub juice: f64,
    /// 0 to 1.
    pub mark: f64,
    pub filling: f64,
    /// How much smoke it has taken.
    pub smoke: f64,
    /// Raised dough that went into the heat before it had risen (a dense, heavy loaf).
    pub dense: bool,
}

pub fn taste(o: &Piece) -> Taste {
    let mean = |a: &[f64; K]| a.iter().sum::<f64>() / K as f64;
    let middle = (o.peak[3] + o.peak[4]) / 2.0;
    let brown = (o.crust[0] + o.crust[1]) / 2.0;
    let soft = mean(&o.soft);
    let ing = ingredient(o.kind);
    let juice = mean(&o.water) / ing.water;
    let worst = o.crust[0].max(o.crust[1]);
    let off = o.kind.hotter();
    let dense = o.kind == Kind::Dough && o.proof < 0.5;
    let (done, mut mark): (Done, f64) = if o.kind == Kind::Bone {
        (Done::Firm, 1.0)
    } else if o.kind == Kind::Egg {
        if middle < 62.0 {
            (Done::RawInside, 0.2)
        } else if middle < 70.0 {
            (Done::Rare, 0.8)
        } else if middle < 88.0 {
            (Done::JustRight, 1.0)
        } else {
            (Done::Overdone, 0.5)
        }
    } else if o.kind == Kind::Dough {
        if middle < 86.0 {
            (Done::RawInside, 0.15)
        } else if dense {
            (Done::Hard, 0.5)
        } else if o.crust[1] > 2.2 || o.crust[0] > 2.2 {
            (Done::Overdone, 0.4)
        } else {
            (Done::JustRight, 1.0)
        }
    } else if o.kind.flesh() {
        if middle < 48.0 + off {
            (Done::RawInside, 0.15)
        } else if middle < 57.0 + off {
            (Done::Rare, 0.8)
        } else if middle < 65.0 + off {
            (Done::Pink, 1.0)
        } else if middle < 74.0 + off {
            (Done::JustRight, 0.75)
        } else if soft > 0.75 {
            (Done::FallingApart, 0.95)
        } else {
            (Done::Overdone, 0.4)
        }
    } else if soft < 0.25 {
        (Done::Hard, 0.2)
    } else if soft < 0.5 {
        (Done::Firm, 0.75)
    } else if soft < 2.6 {
        (Done::Tender, 1.0)
    } else {
        (Done::Mushy, 0.6)
    };
    let crust = if worst > 2.6 {
        Crust::Burnt
    } else if brown > 0.75 {
        Crust::Golden
    } else if brown > 0.25 {
        Crust::Browned
    } else {
        Crust::Pale
    };
    if worst > 2.6 {
        mark *= 0.35;
    }
    // food that is smoked well is kept by the smoke even when the heat was gentle
    if o.smoked > 0.5 && o.kind.flesh() && matches!(done, Done::RawInside | Done::Rare) {
        mark = mark.max(0.5 + o.smoked * 0.4);
    }
    let filling = ing.filling * o.area * o.height() * 0.012 * if middle < 48.0 && o.kind.flesh() { 0.5 } else { 1.0 };
    Taste { middle, done, crust, brown, worst, soft, juice, mark, filling, smoke: o.smoked, dense }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Spoiled,
    Poor,
    Fair,
    Good,
    Excellent,
}

impl Grade {
    pub fn of(quality: f64) -> Grade {
        match quality {
            q if q < 0.2 => Grade::Spoiled,
            q if q < 0.45 => Grade::Poor,
            q if q < 0.7 => Grade::Fair,
            q if q < 0.88 => Grade::Good,
            _ => Grade::Excellent,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Grade::Spoiled => "Spoiled",
            Grade::Poor => "Poor",
            Grade::Fair => "Fair",
            Grade::Good => "Good",
            Grade::Excellent => "Excellent",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Dish {
    /// 0 to 1.
    pub quality: f64,
    pub grade: Grade,
    pub stew: bool,
    pub salt: f64,
    pub notes: Vec<String>,
    /// How many days it keeps, in a pack.
    pub keeps: i64,
    /// How much it fills (the sum of the mouthfuls).
    pub filling: f64,
    pub pieces: usize,
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (n, s) = v.fold((0usize, 0.0), |(n, s), x| (n + 1, s + x));
    if n == 0 { 0.0 } else { s / n as f64 }
}

/// What the plate (and the pot, if it is a stew) is worth. `plate` are the pieces on the plate; with a pot that has food in it it is a stew and the stock counts.
pub fn dish(stove: &Stove, plate: &[Piece]) -> Option<Dish> {
    let stew = !stove.pot.is_empty();
    let all: Vec<&Piece> = if stew { plate.iter().chain(stove.pot.iter()).collect() } else { plate.iter().collect() };
    let all: Vec<&Piece> = all.into_iter().filter(|o| o.kind != Kind::Bone).collect();
    if all.is_empty() {
        return None;
    }
    let tastes: Vec<Taste> = all.iter().map(|o| taste(o)).collect();
    let strength = stove.strength();
    let salt = if stew { strength.salt } else { mean(all.iter().map(|o| o.salt)) };
    let juice = mean(tastes.iter().map(|t| t.juice));
    let salt_factor = if salt < 0.15 {
        0.65
    } else if salt < 0.35 {
        0.85
    } else if salt < 1.3 {
        1.0
    } else {
        0.45
    };
    let stock_factor = if stew { (0.6 + strength.savour).clamp(0.6, 1.15) - strength.bitter.min(0.5) } else { 1.0 };
    let quality = (mean(tastes.iter().map(|t| t.mark)) * salt_factor * stock_factor).clamp(0.0, 1.0);
    let mut notes = Vec::new();
    let mut seen: Vec<(Kind, Done, Crust, usize)> = Vec::new();
    for (o, t) in all.iter().zip(&tastes) {
        match seen.iter_mut().find(|s| s.0 == o.kind && s.1 == t.done && s.2 == t.crust) {
            Some(s) => s.3 += 1,
            None => seen.push((o.kind, t.done, t.crust, 1)),
        }
    }
    for (kind, done, crust, n) in seen.iter().take(5) {
        let count = if *n > 1 { format!(" ({n})") } else { String::new() };
        notes.push(if stew { format!("{}{count}: {}", ingredient(*kind).name, done.word()) } else { format!("{}{count}: {}, {}", ingredient(*kind).name, done.word(), crust.word()) });
    }
    notes.push(if salt < 0.35 { "It lacks salt.".to_string() } else if salt < 1.3 { "The salt is right.".to_string() } else { "Too salty.".to_string() });
    if stew && strength.savour > 0.26 {
        notes.push("The broth has depth: browned meat and time show.".to_string());
    }
    if stew && stove.burnt {
        notes.push("The pot ran dry and caught.".to_string());
    }
    let keeps = if stew { 1 } else { (1.5 + (0.85 - juice).max(0.0) * 36.0 + salt.min(1.4) * 2.4).round().clamp(1.0, 60.0) as i64 };
    let filling = tastes.iter().map(|t| t.filling).sum::<f64>() * if stew { 1.25 } else { 1.0 };
    Some(Dish { quality, grade: Grade::of(quality), stew, salt, notes, keeps, filling, pieces: all.len() })
}
