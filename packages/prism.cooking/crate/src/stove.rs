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

/// A small fire of its own, the way the firebox is: logs burn down into a fire that comes and goes with the wood.
#[derive(Clone, Debug, Default)]
pub struct Fire {
    pub wood: f64,
    /// How alive it is, 0 to 1.
    pub fire: f64,
}

impl Fire {
    /// Adds a log. False when the box is full.
    pub fn add_wood(&mut self) -> bool {
        if self.wood > WOOD_MAX {
            return false;
        }
        self.wood += 0.5;
        true
    }
    pub fn step(&mut self, dt: f64, blow: f64) {
        let want = (self.wood * 0.4).min(1.0) * (1.0 + blow * 0.5);
        self.fire += (want - self.fire) * (dt / 18.0).min(1.0);
        self.wood = (self.wood - dt * self.fire * (0.0032 + blow * 0.004)).max(0.0);
    }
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
    /// How much of the pot's size the vessel has (ml), and how well it keeps its heat (1 is the plain iron pot, below 1 loses heat faster).
    pub pot_cap: f64,
    pub pot_keep: f64,
    /// The lid is on the pot: the heat stays in, the water stays in, and the foam of a hard boil has nowhere to go.
    pub lid: bool,
    /// The foam of a hard boil, 0 to 1: at 1 the pot boils over.
    pub froth: f64,
    /// How many times the pot boiled over, and the millilitres the last one threw out (the game sets it back to 0 once it has told it).
    pub boiled_over: u32,
    pub spilled: f64,
    /// What burnt food has left on the pan, 0 clean to 1 black: it spoils what is fried next and slows the heat. `scrub` takes it off.
    pub foul: f64,
    /// The coals under the grill and the spit.
    pub hearth: Fire,
    pub grill: Vec<Piece>,
    pub spit: Vec<Piece>,
    /// Somebody is turning the spit (the crank).
    pub cranking: bool,
    crank: f64,
    /// The clay oven: its own fire, the heat of the inside, and what bakes.
    pub oven_fire: Fire,
    pub oven_temp: f64,
    pub oven: Vec<Piece>,
    /// The smoker: a small fire, green chips on it, the heat and the density of the smoke inside, and what hangs in it.
    pub smoke_fire: Fire,
    pub chips: f64,
    pub smoke_temp: f64,
    pub smoke_density: f64,
    pub smoker: Vec<Piece>,
}

impl Default for Stove {
    fn default() -> Self {
        Stove {
            wood: 0.0,
            fire: 0.0,
            plate: AMB,
            oil: 0.0,
            pull: 0.0,
            pan: Vec::new(),
            pot: Vec::new(),
            water: 0.0,
            pot_temp: AMB,
            stock: Flavour::default(),
            time: 0.0,
            smoke: false,
            damp: 0.0,
            steam: 0.0,
            burnt: false,
            pot_cap: 1200.0,
            pot_keep: 1.0,
            lid: false,
            froth: 0.0,
            boiled_over: 0,
            spilled: 0.0,
            foul: 0.0,
            hearth: Fire::default(),
            grill: Vec::new(),
            spit: Vec::new(),
            cranking: false,
            crank: 0.0,
            oven_fire: Fire::default(),
            oven_temp: AMB,
            oven: Vec::new(),
            smoke_fire: Fire::default(),
            chips: 0.0,
            smoke_temp: AMB,
            smoke_density: 0.0,
            smoker: Vec::new(),
        }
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
        if self.water > self.pot_cap - 100.0 {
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
            let grip = (if oil > 0.1 { 0.0052 } else { 0.003 }) * (1.0 - 0.35 * damp.min(1.0)) * (1.0 - 0.4 * self.foul);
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
            // the lid keeps the heat in (it warms faster and cools slower) and the water from leaving
            let (gain, keep, leave) = if self.lid { (1.2, 1.7, 0.25) } else { (1.0, 1.0, 1.0) };
            let e = self.fire * 1250.0 * dt / (self.water + 60.0) * 0.62 * gain - (self.pot_temp - AMB) * 0.0011 * dt / (self.pot_keep.max(0.2) * keep);
            self.pot_temp += e;
            if self.pot_temp > 100.0 {
                self.water = (self.water - ((self.pot_temp - 100.0) * self.water * 0.00022 + dt * 0.03) * leave).max(0.0);
                self.pot_temp = 100.0;
            }
            self.foam(dt);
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
        // what burns in the pan stays on it
        let charred = self.pan.iter().filter(|o| o.crust[0].max(o.crust[1]) > 2.6).count() as f64;
        self.foul = (self.foul + charred * dt * 0.004).min(1.0);
        self.step_more(dt, blow);
    }

    /// The foam of a hard boil rises with the fire and the starch of what is in the pot, five times faster under a lid, and settles when the pot is not boiling. At 1 the pot boils over.
    fn foam(&mut self, dt: f64) {
        if self.pot_temp >= 99.5 && self.fire > 0.3 {
            let starch = self.pot.iter().filter(|o| matches!(o.kind, crate::food::Kind::Potato | crate::food::Kind::Turnip | crate::food::Kind::Fava | crate::food::Kind::Pumpkin)).count() as f64;
            let rate = (self.fire - 0.3) * (0.003 + starch.min(5.0) * 0.0007) * if self.lid { 2.4 } else { 0.5 };
            self.froth = (self.froth + rate * dt).min(1.0);
        } else {
            self.froth = (self.froth - dt * 0.012).max(0.0);
        }
        if self.froth >= 1.0 {
            let out = (self.water * 0.16).clamp(70.0, 260.0).min(self.water);
            let kept = 1.0 - out / self.water.max(1.0);
            self.water -= out;
            self.stock = Flavour { salt: self.stock.salt * kept, sweet: self.stock.sweet * kept, savour: self.stock.savour * kept, bitter: self.stock.bitter * kept, sour: self.stock.sour * kept };
            self.spilled += out;
            self.boiled_over += 1;
            self.froth = 0.2;
            self.pot_temp = (self.pot_temp - 4.0).max(AMB);
            // what runs over smothers the fire
            self.wood = (self.wood - 0.45).max(0.0);
        }
    }

    /// The lid goes on or comes off. Lifting it lets the foam fall.
    pub fn put_lid(&mut self, on: bool) {
        if self.lid && !on {
            self.froth *= 0.45;
        }
        self.lid = on;
    }

    /// Skims the foam off the top of the pot with the ladle: how much there was.
    pub fn skim(&mut self) -> f64 {
        let was = self.froth;
        self.froth = 0.0;
        self.stock.bitter *= 0.9;
        was
    }

    /// Ladles `ml` of the broth out of the pot, with its share of the taste. None when the pot has not that much.
    pub fn ladle_out(&mut self, ml: f64) -> Option<(f64, Flavour)> {
        if self.water < ml + 40.0 {
            return None;
        }
        let f = ml / self.water;
        let part = Flavour { salt: self.stock.salt * f, sweet: self.stock.sweet * f, savour: self.stock.savour * f, bitter: self.stock.bitter * f, sour: self.stock.sour * f };
        let s = &mut self.stock;
        (s.salt, s.sweet, s.savour, s.bitter, s.sour) = (s.salt - part.salt, s.sweet - part.sweet, s.savour - part.savour, s.bitter - part.bitter, s.sour - part.sour);
        self.water -= ml;
        Some((ml, part))
    }

    /// Pours a ladle back (a little cooler than the pot). False when the pot would overflow.
    pub fn ladle_back(&mut self, ml: f64, part: Flavour) -> bool {
        if self.water + ml > self.pot_cap {
            return false;
        }
        let q = self.water;
        self.pot_temp = (self.pot_temp * q + (self.pot_temp - 25.0).max(AMB) * ml) / (q + ml);
        self.water += ml;
        let s = &mut self.stock;
        (s.salt, s.sweet, s.savour, s.bitter, s.sour) = (s.salt + part.salt, s.sweet + part.sweet, s.savour + part.savour, s.bitter + part.bitter, s.sour + part.sour);
        true
    }

    /// The sieve lifts every piece out of the pot at once: the water and the taste stay (the pieces come out drained). The foam goes with them.
    pub fn strain(&mut self) -> Vec<Piece> {
        self.froth *= 0.3;
        std::mem::take(&mut self.pot)
    }

    /// Scrubs the pan (`amount` 0 to 1 of the foulness).
    pub fn scrub(&mut self, amount: f64) {
        self.foul = (self.foul - amount).max(0.0);
    }

    /// The temperature of the bars of the grill: the coals under them.
    pub fn grill_temp(&self) -> f64 {
        AMB + self.hearth.fire * 210.0
    }

    /// The grill, the spit, the oven and the smoker.
    fn step_more(&mut self, dt: f64, blow: f64) {
        self.hearth.step(dt, blow);
        self.oven_fire.step(dt, 0.0);
        self.smoke_fire.step(dt, 0.0);
        // the grill: the bars burn the face that lies on them, the air over the coals warms the other a little
        let bars = self.grill_temp();
        let air = AMB + self.hearth.fire * 70.0;
        for o in &mut self.grill {
            let below = Face { temp: bars, grip: 0.0016, damp: 0.0 };
            let above = Face { temp: air, grip: 0.0004, damp: 0.0 };
            warm(o, dt, below, above, false);
        }
        // the spit: the face to the coals takes the fire; turning it spreads the heat
        if self.cranking {
            self.crank += dt;
            if self.crank >= 3.0 {
                self.crank = 0.0;
                for o in &mut self.spit {
                    o.flip();
                }
            }
        }
        for o in &mut self.spit {
            let toward = Face { temp: AMB + self.hearth.fire * 260.0, grip: 0.0013, damp: 0.0 };
            let away = Face { temp: AMB + self.hearth.fire * 45.0, grip: 0.0003, damp: 0.0 };
            warm(o, dt, toward, away, false);
        }
        // the oven: a clay dome that takes a long time to heat and keeps it
        let want = AMB + self.oven_fire.fire * 300.0;
        let mut taken = 0.0;
        // a pie: what is baked under a dough lid (anything but the dough, with dough in the oven) browns only a quarter as fast
        let lidded = self.oven.iter().any(|o| o.kind == crate::Kind::Dough);
        for o in &mut self.oven {
            let floor = Face { temp: self.oven_temp * 0.85 + AMB * 0.15, grip: 0.0016, damp: 0.0 };
            let air = Face { temp: self.oven_temp, grip: 0.0011, damp: 0.0 };
            let before = o.crust;
            taken += warm(o, dt, floor, air, false).heat;
            if lidded && o.kind != crate::Kind::Dough {
                for l in 0..o.crust.len() {
                    o.crust[l] = before[l] + (o.crust[l] - before[l]) * 0.25;
                }
            }
        }
        self.oven_temp += (want - self.oven_temp) * (dt * 0.012) - taken * 0.0016;
        self.oven_temp = self.oven_temp.clamp(AMB, 340.0);
        // the smoker: gentle heat and thick smoke; the chips burn away
        let fire = self.smoke_fire.fire;
        self.chips = (self.chips - dt * 0.0012 * (0.3 + fire)).max(0.0);
        let want_density = if fire > 0.03 { (self.chips * 0.6 + fire * 0.15).min(1.0) } else { 0.0 };
        self.smoke_density += (want_density - self.smoke_density) * (dt / 10.0).min(1.0);
        let want_temp = AMB + fire * 85.0 - self.chips * 9.0;
        self.smoke_temp += (want_temp.max(AMB) - self.smoke_temp) * (dt * 0.02).min(1.0);
        for o in &mut self.smoker {
            let face = Face { temp: self.smoke_temp, grip: 0.0006, damp: self.smoke_density * 0.5 };
            warm(o, dt, face, face, false);
            o.smoked = (o.smoked + dt * self.smoke_density * 0.0016 / (0.5 + o.thick * 0.5)).min(1.0);
            // smoke dries
            for w in &mut o.water {
                *w = (*w - dt * 0.000004 * (self.smoke_temp - AMB).max(0.0)).max(0.2);
            }
        }
    }

    /// How strong each taste of the stock is (salt 1 is just right).
    pub fn strength(&self) -> Flavour {
        let v = self.water.max(20.0);
        Flavour { salt: self.stock.salt / v * 60.0, sweet: self.stock.sweet / v * 26.0, savour: self.stock.savour / v * 26.0, bitter: self.stock.bitter / v * 30.0, sour: self.stock.sour / v * 60.0 }
    }
}
