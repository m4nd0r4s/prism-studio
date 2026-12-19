//! The stove: firewood burns into fire, the fire heats the plate and the pot, and the plate heats what lies on it.
use crate::food::{AMB, Face, Piece, ingredient, warm};

/// What the water of the pot has taken from what boiled in it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flavour {
    pub salt: f64,
    pub sweet: f64,
    pub savour: f64,
    pub bitter: f64,
    pub sour: f64,
}

#[derive(Clone, Debug)]
pub struct Stove {
    /// Firewood in the firebox, in logs of half a unit each (at most about five).
    pub wood: f64,
    /// How alive the fire is, 0 to 1.
    pub fire: f64,
    /// The temperature of the hot plate (the pan), in degrees.
    pub plate: f64,
    pub oil: f64,
    /// 0 the plate sits on the fire, 1 it is pulled off to the side.
    pub pull: f64,
    pub pan: Vec<Piece>,
    pub pot: Vec<Piece>,
    /// Water in the pot, in ml, and its temperature.
    pub water: f64,
    pub pot_temp: f64,
    pub stock: Flavour,
    pub time: f64,
    pub smoke: bool,
    /// Steam over the plate (it keeps the crust from forming), 0 to 1.
    pub damp: f64,
    pub steam: f64,
    /// The pot ran dry with food in it.
    pub burnt: bool,
}

impl Default for Stove {
    fn default() -> Self {
        Stove { wood: 0.0, fire: 0.0, plate: AMB, oil: 0.0, pull: 0.0, pan: Vec::new(), pot: Vec::new(), water: 0.0, pot_temp: AMB, stock: Flavour::default(), time: 0.0, smoke: false, damp: 0.0, steam: 0.0, burnt: false }
    }
}

/// The most firewood the box takes.
pub const WOOD_MAX: f64 = 2.6;
/// The radius of the plate in points of the board: where the heat is felt most is the middle.
pub const PLATE_RADIUS: f64 = 92.0;

impl Stove {
    pub fn new() -> Stove {
        Stove::default()
    }

    /// Adds a log. False when the box is full.
    pub fn add_wood(&mut self) -> bool {
        if self.wood > WOOD_MAX {
            return false;
        }
        self.wood += 0.5;
        true
    }

    pub fn add_oil(&mut self) {
        self.oil = (self.oil + 0.5).min(1.0);
    }

    /// Pours water in the pot (300 ml). False when it is full.
    pub fn add_water(&mut self) -> bool {
        if self.water > 1100.0 {
            return false;
        }
        let q = self.water;
        self.pot_temp = (self.pot_temp * q + AMB * 300.0) / (q + 300.0);
        self.water += 300.0;
        true
    }

    /// Salts the pot (the water carries it) or the food in the pan.
    pub fn salt_pot(&mut self) -> bool {
        if self.water <= 0.0 {
            return false;
        }
        self.stock.salt += 2.0;
        true
    }
    pub fn salt_pan(&mut self) -> bool {
        for o in &mut self.pan {
            o.salt += 0.35;
        }
        !self.pan.is_empty()
    }

    /// Slides the plate towards (1) or away from (-1) the fire by a step.
    pub fn slide(&mut self, away: bool) {
        self.pull = (self.pull + if away { 0.25 } else { -0.25 }).clamp(0.0, 1.0);
    }

    /// The temperature the plate gives a piece lying `r` points from its middle.
    pub fn plate_at(&self, r: f64) -> f64 {
        AMB + (self.plate - AMB) * (1.06 - 0.42 * (r / PLATE_RADIUS).min(1.0).powi(2))
    }

    /// `dt` seconds pass. `blow`: someone is blowing on the fire (0 to 1).
    pub fn step(&mut self, dt: f64, blow: f64) {
        self.time += dt;
        let want = (self.wood * 0.4).min(1.0) * (1.0 + blow * 0.5);
        self.fire += (want - self.fire) * (dt / 18.0).min(1.0);
        self.wood = (self.wood - dt * self.fire * (0.0032 + blow * 0.004)).max(0.0);
        let mut taken = 0.0;
        let mut steam = 0.0;
        let (oil, damp) = (self.oil, self.damp);
        for i in 0..self.pan.len() {
            let r = self.pan[i].at[0].hypot(self.pan[i].at[1]);
            let grip = (if oil > 0.1 { 0.0052 } else { 0.003 }) * (1.0 - 0.35 * damp.min(1.0));
            let below = Face { temp: self.plate_at(r), grip, damp };
            let above = Face { temp: AMB + 20.0, grip: 0.00006 + damp * 0.0002, damp: 0.0 };
            let h = warm(&mut self.pan[i], dt, below, above, false);
            taken += h.heat;
            steam += h.steam;
        }
        self.steam = steam;
        self.damp = (self.damp + steam * 0.3 - dt * 0.055).clamp(0.0, 1.0);
        let gain = self.fire * 2.9 * dt * (1.0 - 0.8 * self.pull);
        let delta = gain - (self.plate - AMB) * 0.0098 * dt - taken * 0.0042 - steam * 5.0;
        self.plate = (self.plate + delta).clamp(AMB, 330.0);
        self.smoke = self.oil > 0.1 && self.plate > 235.0;
        if self.smoke {
            self.oil = (self.oil - dt * 0.004).max(0.0);
        }
        if self.water > 0.0 {
            let e = self.fire * 1250.0 * dt / (self.water + 60.0) * 0.62 - (self.pot_temp - AMB) * 0.0011 * dt;
            self.pot_temp += e;
            if self.pot_temp > 100.0 {
                self.water = (self.water - (self.pot_temp - 100.0) * self.water * 0.00022 - dt * 0.03).max(0.0);
                self.pot_temp = 100.0;
            }
            for i in 0..self.pot.len() {
                let face = Face { temp: self.pot_temp, grip: 0.0045, damp: 0.0 };
                let h = warm(&mut self.pot[i], dt, face, face, true);
                self.pot_temp -= h.heat * 0.2 / (self.water + 60.0);
                let ing = ingredient(self.pot[i].kind);
                let o = &mut self.pot[i];
                let s = dt * 0.00042 * ((self.pot_temp - 50.0) / 50.0).clamp(0.0, 1.0) * o.area / o.thick * o.inside;
                o.inside = (o.inside - s / o.area * 1.1).max(0.35);
                let crust = (o.crust[0] + o.crust[1]) / 2.0;
                self.stock.sweet += s * ing.sweet * (1.0 + crust.min(1.0));
                self.stock.savour += s * ing.savour * (1.0 + crust.min(1.2) * 1.3);
                self.stock.bitter += s * (crust - 1.5).max(0.0) * 0.4;
                o.salt += (self.stock.salt / (self.water + 1.0) * 14.0 - o.salt) * dt * 0.0016 / o.thick;
            }
            if self.water < 8.0 && !self.pot.is_empty() {
                self.burnt = true;
            }
        }
    }

    /// How strong each taste of the stock is (salt 1 is just right).
    pub fn strength(&self) -> Flavour {
        let v = self.water.max(20.0);
        Flavour { salt: self.stock.salt / v * 60.0, sweet: self.stock.sweet / v * 26.0, savour: self.stock.savour / v * 26.0, bitter: self.stock.bitter / v * 30.0, sour: self.stock.sour / v * 60.0 }
    }
}
