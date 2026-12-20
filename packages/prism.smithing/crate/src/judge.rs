//! The judge: what a forged bar is. `measure` reads the shape (length, width, weight, balance, edge, firmness), `Notes` grades it, and `quality` is the single number
//! the game keeps. A port of `mede` of `ferro.js`.
use crate::bar::{Bar, DENSITY, EyeSize, IRON_CARBON, M, N, STOCK_SLAG, lim};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    /// Edge along the blade (0 to 100).
    pub cutting: f64,
    /// Sharpness of the point.
    pub point: f64,
    /// How well it holds: tough, not too thin, not brittle, no cracks.
    pub strength: f64,
    /// Lightness in the hand.
    pub lightness: f64,
    /// Straight, clean, not burnt, no cracks.
    pub finish: f64,
}

/// What a forged piece is, from its shape alone: nobody picks it from a menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// A bar that is not anything yet.
    #[default]
    Bar,
    /// A long piece with an edge: a knife, a sword. It is held by a tang.
    Blade,
    /// A leaf of iron that tapers to a point, small enough for a long haft. Held by a tang.
    Spear,
    /// An open eye and an edge at the end: it is hung on a haft through the eye.
    Axe,
    /// An open eye and no edge: a hammer or a mace (the haft decides which).
    Hammer,
    /// Short, hard, with an edge across its end.
    Chisel,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Bar => "bar",
            Shape::Blade => "blade",
            Shape::Spear => "spear head",
            Shape::Axe => "axe head",
            Shape::Hammer => "hammer head",
            Shape::Chisel => "chisel",
        }
    }

    /// Is it hung on its haft through an eye (else by a tang)?
    pub fn eyed(self) -> bool {
        matches!(self, Shape::Axe | Shape::Hammer)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub shape: Shape,
    /// The open eye, if there is one.
    pub eye: Option<EyeSize>,
    /// Total turn of the axis, radians; a sickle shape is over 1.4.
    pub arc: f64,
    pub sickle: bool,
    pub length: f64,
    /// Weight in grams.
    pub weight: f64,
    /// Where the weight sits along the piece (cm from the handle end).
    pub balance: f64,
    pub widest: f64,
    /// Mean width and thickness of the blade (all but the first sixth, where the tang is), cm.
    pub mean_width: f64,
    pub mean_thick: f64,
    pub thinnest: f64,
    pub tip_width: f64,
    pub tip_sharp: f64,
    /// How sharp each side is over the length (0 to 1).
    pub edges: [f64; 2],
    pub firm: f64,
    pub brittle: f64,
    pub cracks: u32,
    /// Biggest distance of the axis from a straight line, cm.
    pub warp: f64,
    pub notes: Notes,
    pub quality: f64,
    /// Layers laid together (1 is a solid bar), how well they are welded (0 to 1) and how much slag is left in the metal (the stock iron has `STOCK_SLAG`).
    pub layers: u32,
    pub welded: f64,
    pub slag: f64,
    /// How often it was folded; what is hidden in it (a cold shut, trapped scale, a bubble: 0 sound, 1 all flaw), which does not show on the bar.
    pub folds: u32,
    pub hidden: f64,
    /// The carbon of the metal (plain iron is `IRON_CARBON`), the depth of its case (a case-hardened bar), and whether it is laminated (steel core between iron faces).
    pub carbon: f64,
    pub case_depth: f64,
    pub laminated: bool,
    /// The hottest the hardened metal was tempered at (degrees; 0 when it is not hardened): `temper_word` says the colour.
    pub temper: f64,
    /// The finish: polished (0 to 1), blued (0 to 1), and where the rune spot is engraved (cm from the end; negative: none).
    pub polish: f64,
    pub blue: f64,
    pub rune_at: f64,
}

/// The colour the oxide of tempering shows at a heat (degrees), in words: palest straw, straw, bronze, purple, blue, and grey when the temper is gone.
pub fn temper_word(heat: f64) -> &'static str {
    match heat {
        h if h <= 0.0 => "",
        h if h < 180.0 => "glass hard, not tempered",
        h if h < 215.0 => "pale straw",
        h if h < 250.0 => "straw",
        h if h < 280.0 => "bronze",
        h if h < 305.0 => "purple",
        h if h < 345.0 => "blue",
        _ => "grey, soft",
    }
}

/// What the temper does to the piece, in words: straw is hard and brittle, blue is tough and springy.
pub fn temper_note(heat: f64) -> &'static str {
    match heat {
        h if h <= 0.0 => "",
        h if h < 180.0 => "left glass hard: it will chip",
        h if h < 250.0 => "tempered to straw: a hard edge that can chip",
        h if h < 305.0 => "tempered to bronze: a hard edge that holds",
        h if h < 345.0 => "tempered to blue: tough and springy",
        _ => "tempered right out: it is soft again",
    }
}

pub fn measure(b: &Bar) -> Reading {
    let axis = b.axis();
    let length = b.length();
    let mass = b.volume() * DENSITY;
    let (x1, y1) = (axis[N - 1].0 - axis[0].0, axis[N - 1].1 - axis[0].1);
    let chord = x1.hypot(y1).max(1e-9);
    let arc: f64 = b.ang.iter().sum();
    let sickle = arc.abs() > 1.4;
    let (mut ax, mut ay, mut aa) = (0.0, 0.0, 0.0);
    let mut path = Vec::with_capacity(N);
    for i in 0..N {
        aa += b.ang[i] - arc * b.ds[i] / length;
        ax += aa.cos() * b.ds[i];
        ay += aa.sin() * b.ds[i];
        path.push((ax, ay));
    }
    let crooked = path.iter().fold(0.0f64, |m, &(x, y)| m.max((y - ay / ax * x).abs()));
    let (mut moment, mut widest, mut thinnest) = (0.0, 0.0f64, 9.0f64);
    let (mut width_sum, mut thick_sum, mut blade) = (0.0, 0.0, 0.0);
    let (mut a, mut c, mut firm, mut brittle, mut cracks, mut warp, mut x) = (0.0, 0.0, 0.0, 0.0, 0u32, 0.0f64, 0.0);
    for i in 0..N {
        let v: f64 = b.v[i * M..(i + 1) * M].iter().sum();
        let cx = x + b.ds[i] / 2.0;
        x += b.ds[i];
        moment += v * DENSITY * cx;
        let w = b.ds[i] / length;
        widest = widest.max(b.width_at(i));
        if cx > length / 6.0 {
            width_sum += b.width_at(i) * b.ds[i];
            thick_sum += b.thick_at(i) * b.ds[i];
            blade += b.ds[i];
        }
        if cx < length * 0.85 {
            thinnest = thinnest.min(b.thick_at(i));
        }
        a += b.edge_sharp(i, 1.0) * w;
        c += b.edge_sharp(i, -1.0) * w;
        firm += b.firm(i) * w;
        brittle += b.brittle(i) * w;
        if b.crack[i] > 0.0 {
            cracks += 1;
        }
        warp = warp.max(((axis[i].0 - axis[0].0) * y1 - (axis[i].1 - axis[0].1) * x1).abs() / chord);
    }
    if sickle {
        warp = crooked * 0.6;
    }
    let (mut temper_sum, mut temper_weight) = (0.0, 0.0);
    for i in 0..N {
        if b.hard[i] > 0.3 {
            temper_sum += b.tempered_at[i] * b.hard[i];
            temper_weight += b.hard[i];
        }
    }
    let temper = if temper_weight > 0.0 { temper_sum / temper_weight } else { 0.0 };
    let tip_width = b.width_at(N - 1);
    let tip = 1.0 - lim((tip_width - 0.35) / 1.6, 0.0, 1.0);
    let best = a.max(c);
    // steel holds an edge better than iron; a laminated bar has its steel in the core, which is what the ground edge shows
    let laminated = b.core > 0.0 && b.layers >= 3;
    let edge_gain = if laminated { lim(b.core - IRON_CARBON, 0.0, 0.6) } else { lim(b.carbon - IRON_CARBON, -0.3, 0.6) };
    // a hard case on a tough core is not brittle through; the iron faces of a laminated bar are tough
    let brittle_eff = brittle * (1.0 - 0.5 * b.case_depth) * if laminated { 0.4 } else { 1.0 };
    let tough = 1.0 + 0.12 * b.case_depth + if laminated { 0.22 } else { 0.0 };
    // joins left open between the layers count as cracks, and the slag worked out by folding makes the metal cut and hold better than the plain stock
    let flaw = b.laminated_flaw();
    let tri = f64::from(cracks) + if flaw > 0.1 { 3.0 * flaw } else { 0.0 };
    let clean = lim(STOCK_SLAG - b.slag, -0.2, 0.3);
    let notes = Notes {
        cutting: 100.0 * lim(best * (0.35 + 0.65 * firm) * (1.0 - 0.15 * tri.min(3.0)) * (1.0 + 0.35 * clean) * (1.0 + 0.45 * edge_gain + 0.06 * b.polish), 0.0, 1.0),
        point: 100.0 * tip * (0.6 + 0.4 * firm),
        strength: 100.0 * lim((1.0 - 0.75 * brittle_eff) * lim(thinnest / 0.28, 0.0, 1.0) * (1.0 - 0.22 * tri.min(4.0)) * (0.45 + 0.55 * firm) * (1.0 + 0.45 * clean) * (1.0 - 0.6 * flaw) * tough, 0.0, 1.0),
        lightness: 100.0 * lim(1.0 - (mass_moment(b) / 1e6 - 0.05) / 1.6, 0.0, 1.0),
        finish: 100.0 * lim(1.0 - warp / length * 9.0 - 0.12 * tri.min(5.0) - (b.burnt * 0.5).min(0.3) + 0.06 * b.polish, 0.0, 1.0),
    };
    let quality = (notes.cutting * 0.3 + notes.strength * 0.3 + notes.finish * 0.25 + notes.point * 0.05 + notes.lightness * 0.1) / 100.0;
    let mean_width = width_sum / blade.max(1e-9);
    let eye = b.eye_size();
    let tip_sharp = b.tip_sharp();
    let shape = if eye.is_some() {
        if tip_sharp >= 0.4 { Shape::Axe } else { Shape::Hammer }
    } else if length <= 24.0 && mean_width <= 2.6 && firm >= 0.45 && tip_sharp >= 0.5 && a + c < 0.5 {
        Shape::Chisel
    } else if length >= 12.0 && tip_width < 0.9 && a + c >= 0.8 && length <= 32.0 && mean_width >= 2.8 {
        Shape::Spear
    } else if length >= 12.0 {
        Shape::Blade
    } else {
        Shape::Bar
    };
    Reading {
        shape,
        eye,
        arc,
        sickle,
        length,
        weight: mass,
        balance: moment / mass.max(1e-9),
        widest,
        mean_width,
        mean_thick: thick_sum / blade.max(1e-9),
        thinnest,
        tip_width,
        tip_sharp,
        edges: [a, c],
        firm,
        brittle: brittle_eff,
        cracks,
        warp,
        notes,
        quality: quality.clamp(0.0, 1.0),
        layers: b.layers,
        welded: b.welded(),
        slag: b.slag,
        folds: b.folds,
        hidden: b.flawed(),
        carbon: b.carbon,
        case_depth: b.case_depth,
        laminated,
        temper,
        polish: b.polish,
        blue: b.blue,
        rune_at: b.rune_at,
    }
}

fn mass_moment(b: &Bar) -> f64 {
    let mut x = 0.0;
    let mut sum = 0.0;
    for i in 0..N {
        let v: f64 = b.v[i * M..(i + 1) * M].iter().sum();
        let cx = x + b.ds[i] / 2.0;
        x += b.ds[i];
        sum += v * DENSITY * (cx + 8.0) * (cx + 8.0);
    }
    sum
}

/// The name of the grade a quality (0 to 1) earns.
pub fn grade(quality: f64) -> &'static str {
    if quality < 0.35 {
        "Crude"
    } else if quality < 0.62 {
        "Plain"
    } else if quality < 0.82 {
        "Fine"
    } else {
        "Masterwork"
    }
}
