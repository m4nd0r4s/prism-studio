//! Ingredients and pieces. Sizes are in points of the board (`CM` centimetres each).
pub const K: usize = 8;
/// The room, in degrees.
pub const AMB: f64 = 20.0;
/// Centimetres a point of the board stands for.
pub const CM: f64 = 0.09;

pub type Poly = Vec<[f64; 2]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Meat,
    Onion,
    Carrot,
    Potato,
    Mushroom,
    /// The dark, strong meat of the armoured beasts.
    DarkMeat,
    /// A thin leg of an insect: it cooks in a moment.
    Leg,
    Fish,
    /// The flesh of a fungus beast: it is cooked like meat and goes wrong if it is not done right.
    Fungus,
    Garlic,
    Turnip,
    Cabbage,
    Pumpkin,
    Fava,
    Egg,
    Fruit,
    Dough,
    /// A bone: it gives its savour to the pot and is never eaten.
    Bone,
}

impl Kind {
    pub const ALL: [Kind; 18] = [
        Kind::Meat,
        Kind::Onion,
        Kind::Carrot,
        Kind::Potato,
        Kind::Mushroom,
        Kind::DarkMeat,
        Kind::Leg,
        Kind::Fish,
        Kind::Fungus,
        Kind::Garlic,
        Kind::Turnip,
        Kind::Cabbage,
        Kind::Pumpkin,
        Kind::Fava,
        Kind::Egg,
        Kind::Fruit,
        Kind::Dough,
        Kind::Bone,
    ];
    /// Flesh: it is judged by the heat of its middle, not by how soft it has gone.
    pub fn flesh(self) -> bool {
        matches!(self, Kind::Meat | Kind::DarkMeat | Kind::Leg | Kind::Fish | Kind::Fungus)
    }
    /// How many degrees its middle needs more (or less) than red meat to be done.
    pub fn hotter(self) -> f64 {
        match self {
            Kind::Fish => -7.0,
            Kind::Leg => -2.0,
            Kind::DarkMeat => 4.0,
            Kind::Fungus => 2.0,
            _ => 0.0,
        }
    }
}

pub struct Ingredient {
    pub name: &'static str,
    pub colour: [u8; 3],
    /// Thickness on the board, in cm.
    pub height: f64,
    pub water: f64,
    pub sweet: f64,
    pub savour: f64,
    /// How much a mouthful fills.
    pub filling: f64,
    /// Width and height of a whole one, in points.
    pub width: f64,
    pub depth: f64,
    /// How readily it softens when hot (meat is tough, so 1.0).
    pub soft: f64,
}

pub fn ingredient(kind: Kind) -> &'static Ingredient {
    match kind {
        Kind::Meat => &Ingredient { name: "Meat", colour: [0xc0, 0x48, 0x5a], height: 2.6, water: 0.74, sweet: 0.02, savour: 0.5, filling: 9.0, width: 118.0, depth: 74.0, soft: 1.0 },
        Kind::Onion => &Ingredient { name: "Onion", colour: [0xf0, 0xe4, 0xd0], height: 2.0, water: 0.88, sweet: 0.28, savour: 0.12, filling: 2.0, width: 78.0, depth: 66.0, soft: 1.0 },
        Kind::Carrot => &Ingredient { name: "Carrot", colour: [0xf0, 0x8a, 0x3c], height: 2.2, water: 0.87, sweet: 0.3, savour: 0.04, filling: 3.0, width: 128.0, depth: 34.0, soft: 0.72 },
        Kind::Potato => &Ingredient { name: "Potato", colour: [0xec, 0xd4, 0x88], height: 3.0, water: 0.78, sweet: 0.06, savour: 0.05, filling: 7.0, width: 92.0, depth: 66.0, soft: 0.6 },
        Kind::Mushroom => &Ingredient { name: "Mushroom", colour: [0xb8, 0x98, 0x78], height: 1.6, water: 0.9, sweet: 0.03, savour: 0.6, filling: 2.0, width: 62.0, depth: 56.0, soft: 1.2 },
        Kind::DarkMeat => &Ingredient { name: "Dark meat", colour: [0x7a, 0x30, 0x3a], height: 2.4, water: 0.7, sweet: 0.02, savour: 0.62, filling: 9.0, width: 112.0, depth: 70.0, soft: 0.9 },
        Kind::Leg => &Ingredient { name: "Moth leg", colour: [0xb8, 0xa0, 0x70], height: 1.2, water: 0.7, sweet: 0.05, savour: 0.4, filling: 3.0, width: 96.0, depth: 28.0, soft: 1.0 },
        Kind::Fish => &Ingredient { name: "Fish", colour: [0xc8, 0xb4, 0xa8], height: 2.2, water: 0.78, sweet: 0.02, savour: 0.45, filling: 7.0, width: 124.0, depth: 54.0, soft: 1.3 },
        Kind::Fungus => &Ingredient { name: "Fungus meat", colour: [0xa0, 0x92, 0x7a], height: 2.4, water: 0.82, sweet: 0.03, savour: 0.55, filling: 6.0, width: 100.0, depth: 62.0, soft: 1.1 },
        Kind::Garlic => &Ingredient { name: "Garlic", colour: [0xf0, 0xec, 0xe0], height: 1.6, water: 0.6, sweet: 0.05, savour: 0.35, filling: 0.5, width: 40.0, depth: 34.0, soft: 1.0 },
        Kind::Turnip => &Ingredient { name: "Turnip", colour: [0xe8, 0xe0, 0xd8], height: 3.0, water: 0.9, sweet: 0.12, savour: 0.05, filling: 5.0, width: 86.0, depth: 72.0, soft: 0.65 },
        Kind::Cabbage => &Ingredient { name: "Cabbage", colour: [0x9a, 0xc0, 0x70], height: 2.2, water: 0.92, sweet: 0.1, savour: 0.08, filling: 2.0, width: 100.0, depth: 84.0, soft: 1.1 },
        Kind::Pumpkin => &Ingredient { name: "Pumpkin", colour: [0xe8, 0x92, 0x30], height: 2.6, water: 0.9, sweet: 0.3, savour: 0.06, filling: 5.0, width: 96.0, depth: 70.0, soft: 0.8 },
        Kind::Fava => &Ingredient { name: "Fava beans", colour: [0x88, 0xa0, 0x58], height: 1.4, water: 0.7, sweet: 0.04, savour: 0.18, filling: 6.0, width: 64.0, depth: 40.0, soft: 0.5 },
        Kind::Egg => &Ingredient { name: "Egg", colour: [0xf0, 0xe8, 0xd0], height: 3.2, water: 0.75, sweet: 0.01, savour: 0.3, filling: 4.0, width: 44.0, depth: 34.0, soft: 1.0 },
        Kind::Fruit => &Ingredient { name: "Wild fruit", colour: [0xb0, 0x3c, 0x58], height: 2.0, water: 0.84, sweet: 0.4, savour: 0.03, filling: 2.0, width: 50.0, depth: 46.0, soft: 1.3 },
        Kind::Dough => &Ingredient { name: "Dough", colour: [0xe8, 0xd4, 0xa8], height: 2.6, water: 0.42, sweet: 0.03, savour: 0.02, filling: 11.0, width: 110.0, depth: 80.0, soft: 1.0 },
        Kind::Bone => &Ingredient { name: "Bone", colour: [0xe0, 0xd8, 0xc0], height: 1.6, water: 0.1, sweet: 0.0, savour: 1.15, filling: 0.0, width: 96.0, depth: 30.0, soft: 0.1 },
    }
}

/// A whole ingredient as an outline (a rounded rectangle for meat and carrot, an oval for the rest), centred on the origin.
pub fn shape(kind: Kind) -> Poly {
    let i = ingredient(kind);
    let n = 18;
    let e = match kind {
        Kind::Meat | Kind::DarkMeat | Kind::Pumpkin | Kind::Dough => 3.2,
        Kind::Carrot | Kind::Leg | Kind::Bone | Kind::Fava => 2.6,
        _ => 2.0,
    };
    (0..n)
        .map(|k| {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            let (c, s) = (a.cos(), a.sin());
            let q = (c.abs().powf(e) + s.abs().powf(e)).powf(-1.0 / e);
            let taper = if matches!(kind, Kind::Carrot | Kind::Fish) { 1.0 - 0.35 * c } else { 1.0 };
            [c * q * i.width / 2.0, s * q * i.depth / 2.0 * taper]
        })
        .collect()
}

pub fn area(p: &[[f64; 2]]) -> f64 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    (s / 2.0).abs()
}

pub fn centre(p: &[[f64; 2]]) -> [f64; 2] {
    let n = p.len() as f64;
    [p.iter().map(|q| q[0]).sum::<f64>() / n, p.iter().map(|q| q[1]).sum::<f64>() / n]
}

/// The narrowest width of the outline: it rules how long the heat takes to reach the middle.
pub fn shortest(p: &[[f64; 2]]) -> f64 {
    (0..12)
        .map(|k| {
            let a = k as f64 * std::f64::consts::PI / 12.0;
            let (c, s) = (a.cos(), a.sin());
            let (lo, hi) = p.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| {
                let v = q[0] * c + q[1] * s;
                (lo.min(v), hi.max(v))
            });
            hi - lo
        })
        .fold(f64::MAX, f64::min)
}

/// Splits an outline along the line `a`-`b`. None when one side would be a crumb.
pub fn cut(p: &[[f64; 2]], a: [f64; 2], b: [f64; 2]) -> Option<(Poly, Poly)> {
    let (nx, ny) = (-(b[1] - a[1]), b[0] - a[0]);
    let side = |q: [f64; 2]| (q[0] - a[0]) * nx + (q[1] - a[1]) * ny;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for i in 0..p.len() {
        let (q, r) = (p[i], p[(i + 1) % p.len()]);
        let (u, v) = (side(q), side(r));
        if u >= 0.0 {
            left.push(q);
        }
        if u <= 0.0 {
            right.push(q);
        }
        if u * v < 0.0 {
            let t = u / (u - v);
            let m = [q[0] + (r[0] - q[0]) * t, q[1] + (r[1] - q[1]) * t];
            left.push(m);
            right.push(m);
        }
    }
    (left.len() > 2 && right.len() > 2 && area(&left) > 18.0 && area(&right) > 18.0).then_some((left, right))
}

/// A piece of food: an outline, and eight layers from the face that lies down (0) to the face that looks up (7).
#[derive(Clone, Debug)]
pub struct Piece {
    pub kind: Kind,
    pub outline: Poly,
    /// Thickness in cm and the area in cm².
    pub thick: f64,
    pub area: f64,
    pub temp: [f64; K],
    pub water: [f64; K],
    /// The hottest each layer has been.
    pub peak: [f64; K],
    pub soft: [f64; K],
    /// Crust (browning) of the lower and the upper face.
    pub crust: [f64; 2],
    pub dry: [f64; 2],
    pub salt: f64,
    /// How much of its savour is still inside (stock takes it out).
    pub inside: f64,
    /// Where it lies on the plate or in the pot, in points from the middle of the vessel.
    pub at: [f64; 2],
    /// Turning over: 1 down to 0 (for the picture only).
    pub turn: f64,
    /// How good the ingredient was when it came out of the bag, 0 to 1 (a lot of quality 5 is 1).
    pub quality: f64,
    /// Which ingredient of the game's list it came from (the game fills it; the package does not read it).
    pub source: u16,
    /// Dough only: how far it has risen, 0 to 1.
    pub proof: f64,
    /// How much smoke it has taken, 0 to 1.
    pub smoked: f64,
    /// Which vessels warmed it (the game sets the bits: pan 1, pot 2, grill 4, spit 8, oven 16, smoker 32).
    pub how: u8,
}

impl Piece {
    pub fn new(kind: Kind, outline: Poly) -> Piece {
        let i = ingredient(kind);
        let thick = 0.45f64.max(i.height.min(shortest(&outline) * CM));
        Piece {
            kind,
            area: area(&outline) * CM * CM,
            outline,
            thick,
            temp: [AMB; K],
            water: [i.water; K],
            peak: [AMB; K],
            soft: [0.0; K],
            crust: [0.0; 2],
            dry: [0.0; 2],
            salt: 0.0,
            inside: 1.0,
            at: [0.0; 2],
            turn: 0.0,
            quality: 0.6,
            source: 0,
            proof: 0.0,
            smoked: 0.0,
            how: 0,
        }
    }
    pub fn whole(kind: Kind) -> Piece {
        Piece::new(kind, shape(kind))
    }
    /// The piece turned over: the lower face is now the upper.
    pub fn flip(&mut self) {
        self.temp.reverse();
        self.water.reverse();
        self.peak.reverse();
        self.soft.reverse();
        self.crust.reverse();
        self.dry.reverse();
        self.turn = 1.0;
    }
    pub fn height(&self) -> f64 {
        ingredient(self.kind).height.min(self.thick)
    }
    /// Dough rises in the warm: `room` is the air round it in degrees (about 28 to 36 is best; hot kills the yeast, cold sleeps).
    pub fn rise(&mut self, dt: f64, room: f64) {
        if self.kind != Kind::Dough || self.proof >= 1.0 {
            return;
        }
        let best = (1.0 - (room - 32.0).abs() / 14.0).clamp(0.0, 1.0);
        self.proof = (self.proof + dt * 0.0045 * best).min(1.0);
    }
}

/// How fast meat in water softens, per degree above 76 and per second.
const STEW_SOFT: f64 = 3.4e-4;

/// What touches a face of a piece: its temperature, how well it passes the heat and how damp the air is there.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub temp: f64,
    pub grip: f64,
    pub damp: f64,
}

/// What went into the piece in a step: heat (to take off the plate) and the steam that left.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heat {
    pub heat: f64,
    pub steam: f64,
}

/// A slice of time: heat goes in through the faces and through the layers, water leaves, the crust is born. `wet`: the piece is in the water.
pub fn warm(o: &mut Piece, dt: f64, bottom: Face, top: Face, wet: bool) -> Heat {
    let n = ((dt / 0.4).ceil() as usize).max(1);
    let d = dt / n as f64;
    let dz = o.thick / K as f64;
    let r = (1.45e-3 * d / (dz * dz)).min(0.45);
    let ing = ingredient(o.kind);
    let meat = o.kind.flesh();
    let (mut heat, mut steam) = (0.0, 0.0);
    for _ in 0..n {
        for (i, f) in [(0, bottom), (K - 1, top)] {
            let q = f.grip * (f.temp - o.temp[i]) * d;
            o.temp[i] += q / dz;
            heat += q;
        }
        let c = o.temp;
        for i in 1..K - 1 {
            o.temp[i] += r * (c[i - 1] - 2.0 * c[i] + c[i + 1]);
        }
        o.temp[0] += r * (c[1] - c[0]);
        o.temp[K - 1] += r * (c[K - 2] - c[K - 1]);
        for i in 0..K {
            if !wet {
                let ceiling = if o.water[i] > 0.22 { 100.0 } else { 100.0 + (1.0 - o.water[i] / 0.22) * 150.0 };
                if o.temp[i] > ceiling {
                    let e = o.temp[i] - ceiling;
                    let w = o.water[i].min(e * 0.011);
                    o.water[i] -= w;
                    steam += w;
                    o.temp[i] -= w / 0.011;
                }
            } else if o.temp[i] > 100.0 {
                o.temp[i] = 100.0;
            }
            if o.temp[i] > o.peak[i] {
                o.peak[i] = o.temp[i];
            }
            if o.temp[i] > 66.0 && meat {
                o.water[i] = (o.water[i] - (o.temp[i] - 66.0) * d * 4.5e-6 * if wet { 0.5 } else { 1.0 }).max(0.3);
            }
            if o.temp[i] > 78.0 {
                // meat in a pot gives up its toughness faster than meat in the air: in water a stew goes from raw through just right to falling apart in the quarter of an hour a cook gives it
                o.soft[i] += d * (o.temp[i] - 76.0) * if meat && wet { STEW_SOFT } else if meat { 7e-5 } else { 1.7e-4 } / ing.soft * 1.15;
            }
        }
        if !wet {
            for i in 0..K - 1 {
                let e = (o.water[i + 1] - o.water[i]) * 0.0012 * d / dz;
                o.water[i] += e;
                o.water[i + 1] -= e;
            }
            for (i, l, f) in [(0, 0, bottom), (K - 1, 1, top)] {
                let good = f.grip > 0.001;
                let damp = f.damp;
                let dry = o.dry[l] + if good { d * (f.temp - 108.0).max(0.0) * 0.00034 * (1.0 - damp).powi(2) - d * damp * 0.02 } else { -d * 0.002 };
                o.dry[l] = dry.clamp(0.0, 1.0);
                let tc = o.temp[i] + (f.temp - o.temp[i]) * 0.62 * o.dry[l];
                if good && tc > 112.0 {
                    o.crust[l] += d * ((tc - 150.0) / 24.0).exp() * 0.0088 * if matches!(o.kind, Kind::Onion | Kind::Carrot | Kind::Pumpkin | Kind::Fruit | Kind::Turnip) { 1.35 } else if o.kind == Kind::Dough { 0.2 } else { 1.0 };
                }
            }
        }
    }
    Heat { heat: heat * o.area, steam: steam * o.area * dz }
}
