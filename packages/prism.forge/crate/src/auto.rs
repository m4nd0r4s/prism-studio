//! A smith for the hands-free runs: heats the bar, draws it out with the cross-peen, grinds both sides, hardens it, tempers it and asks to finish.
use bevy::math::Vec3;
use prism_smithing::Forge;
use prism_smithing::bar::{Bar, N};

use crate::Station;
use crate::hand::{ANVIL_BASE, Hand, Input, Plane, Way};
use crate::layout::*;

/// What the test smith is making.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Plan {
    /// A blade: drawn out, ground along both edges, hardened and tempered.
    #[default]
    Blade,
    /// A head with an eye (axe, mace, hammer): the eye is punched, the bit ground when it should cut.
    Eyed { edge: bool },
    /// A spear head: drawn long and ground to a point.
    Spear,
    /// A chisel: drawn out, the tip ground, hardened.
    Chisel,
    /// A worn blade mended: the nicks hammered shut hot, the edge reground.
    Repair,
    /// A finished head that is only given its haft: the test smith goes straight to the haft bench.
    Mount,
}

#[derive(Default, Clone, Debug)]
pub struct Auto {
    pub on: bool,
    pub plan: Plan,
    /// After the confirmation at the anvil: carve the haft, mount it and try it.
    pub haft: bool,
    /// The slice of a long bar that is being held over the coals.
    fire_slice: usize,
    /// How many times the test smith folds and welds the bar before it works the piece (a stack of two bars that is not welded yet is welded first, whatever this is).
    pub folds: u32,
    /// The length the bar had when the work began: it is drawn out to it again after a fold.
    start_length: f64,
    /// Where the test smith is in carving and mounting.
    carved: u32,
    pointer: f64,
    tries: u32,
    phase: Phase,
    clock: f64,
    strike: u32,
    holding: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Phase {
    #[default]
    Heat,
    Draw,
    Reheat,
    Grind,
    Harden,
    Dip,
    Temper,
    Cool,
    Confirm,
    Eye,
    Point,
    Fix,
    Carve,
    Mount,
    /// Heat the bar all along and fold it over.
    FoldHeat,
    FoldDo,
    /// Throw the flux, heat it to welding and strike the layers together.
    WeldHeat,
    WeldHit,
    Done,
}

impl Auto {
    pub fn on() -> Auto {
        Auto { on: true, ..Auto::default() }
    }

    /// A test smith with a plan; `haft`: it goes on to carve, mount and try the piece.
    pub fn with(plan: Plan, haft: bool) -> Auto {
        let phase = if plan == Plan::Mount { Phase::Carve } else { Phase::default() };
        Auto { on: true, plan, haft, phase, ..Auto::default() }
    }

    /// A test smith that folds the bar `folds` times (welding each time) before it makes its piece.
    pub fn layered(plan: Plan, haft: bool, folds: u32) -> Auto {
        Auto { folds, ..Auto::with(plan, haft) }
    }

    /// Where the test smith is, for the logs of a run.
    pub fn phase(&self) -> String {
        format!("{:?}", self.phase)
    }

    /// Where the test smith is, down to the try of the mounting it is at (for the shots of a run).
    pub fn stage(&self) -> String {
        if self.phase == Phase::Mount { format!("Mount{}", self.tries) } else { self.phase() }
    }

    /// The test smith's work is done.
    pub fn done(&self) -> bool {
        self.phase == Phase::Done
    }

    /// What the test smith does this frame. The pointer is given on the plane of the station the hand is at.
    pub fn act(&mut self, hand: &Hand, forge: &Forge, dt: f64) -> Input {
        self.clock += dt;
        let length = forge.bar.length();
        let target = forge.ghost.length;
        let middle = forge.bar.t[N / 2];
        let coldest = forge.bar.coldest();
        let mut input = Input::default();
        if self.start_length <= 0.0 {
            self.start_length = length;
        }
        let target = if self.start_length > 0.0 && (self.folds > 0 || forge.bar.layers > 1) && target <= 0.0 { self.start_length } else { target };
        let level = |plane: Plane| match plane {
            Plane::Level(y) => y,
            Plane::Upright(_) => 0.0,
        };
        let go = |input: &mut Input, station: Station| {
            if hand.station != station {
                input.station = Some(station);
                input.point = Vec3::new(BED_X.0 + (BED_X.1 - BED_X.0) / 2.0, BAR_FIRE_Y, 0.0);
                return false;
            }
            true
        };
        // the next of 14 places along the bar (from the last struck) that is hot enough to be drawn
        let long_bar = length > f64::from(BED_X.1 - BED_X.0) - 4.0;
        let hot_spot = (0..14u32).map(|k| (self.strike + k) % 14).map(|k| (f64::from(k) + 0.5) / 14.0 * length).find(|&cm| [-3.0, 0.0, 3.0].iter().all(|d| forge.bar.t[forge.bar.index((cm + d).clamp(0.0, length)) as usize] > 880.0));
        let at_anvil = |cm: f64| Vec3::new(ANVIL_BASE + cm as f32, level(hand.plane(forge)), 0.0);
        match self.phase {
            Phase::Heat | Phase::Reheat => {
                if self.phase == Phase::Heat && forge.bar.layers > 1 && forge.bar.welded() < 0.9 {
                    // a stack of two bars laid together: weld it first
                    self.phase = Phase::WeldHeat;
                    self.strike = 0;
                } else if self.phase == Phase::Heat && self.folds > 0 {
                    self.phase = Phase::FoldHeat;
                } else if go(&mut input, Station::Fire) {
                    input.point = fire_point(&forge.bar, &mut self.fire_slice);
                    input.down = true;
                    // a bar longer than the bed cannot be heated all along at once: its ends only need to be forging orange
                    let wanted = if length > f64::from(BED_X.1 - BED_X.0) - 4.0 { 960.0 } else { 1080.0 };
                    if coldest > wanted {
                        self.phase = if self.phase == Phase::Heat { Phase::Draw } else { Phase::Draw };
                        self.strike = 0;
                    }
                }
            }
            Phase::FoldHeat => {
                if go(&mut input, Station::Fire) {
                    input.point = fire_point(&forge.bar, &mut self.fire_slice);
                    input.down = true;
                    if coldest > 1060.0 {
                        self.phase = Phase::FoldDo;
                        self.clock = 0.0;
                    }
                }
            }
            Phase::FoldDo => {
                if go(&mut input, Station::Anvil) {
                    if coldest < 830.0 {
                        self.phase = Phase::FoldHeat;
                    } else {
                        input.fold = true;
                        self.phase = Phase::WeldHeat;
                        self.clock = 0.0;
                        self.strike = 0;
                    }
                }
            }
            Phase::WeldHeat => {
                // flux the hot iron, then bring the parts that are not welded to a yellow-white (blow while they are under, rest when they are there)
                if go(&mut input, Station::Fire) {
                    input.point = Vec3::new((BED_X.0 + BED_X.1) / 2.0, BAR_FIRE_Y, 0.0);
                    let hottest = forge.bar.hottest();
                    let fluxed = forge.bar.flux.iter().sum::<f64>() / N as f64;
                    let weakest = (0..N).filter(|&i| forge.bar.weld[i] < 0.93).map(|i| forge.bar.t[i]).fold(f64::MAX, f64::min);
                    if coldest > 800.0 && fluxed < 0.5 {
                        input.flux = true;
                    }
                    input.down = hottest < 1262.0 && weakest < 1225.0;
                    if weakest >= 1195.0 && fluxed > 0.5 {
                        self.phase = Phase::WeldHit;
                        self.clock = 0.0;
                        self.strike = 0;
                    }
                }
            }
            Phase::WeldHit => {
                if go(&mut input, Station::Anvil) {
                    // the next blow goes where the join is weakest among the parts that are hot enough to weld
                    let spot = (0..N).filter(|&i| forge.bar.weld[i] < 0.93 && Bar::welding_heat(forge.bar.t[i]) > 0.25).min_by(|&a, &b| forge.bar.weld[a].total_cmp(&forge.bar.weld[b]));
                    if forge.bar.welded() >= 0.96 {
                        self.folds = self.folds.saturating_sub(1);
                        self.phase = Phase::Draw;
                        self.strike = 0;
                        self.clock = 0.0;
                    } else if spot.is_none() || self.clock > 14.0 {
                        self.phase = Phase::WeldHeat;
                        self.strike = 0;
                        self.clock = 0.0;
                    } else if let Some(i) = spot {
                        if hand.way != Way::Flat {
                            input.change_way = true;
                        } else if hand.face != 0 {
                            input.face_step = 1;
                        }
                        input.point = at_anvil(forge.bar.at(i as f64 + 0.5));
                        if hand.charging() {
                            input.released = true;
                            self.strike += 1;
                        } else {
                            input.down = true;
                            input.pressed = true;
                        }
                    }
                }
            }
            Phase::Draw => {
                if go(&mut input, Station::Anvil) {
                    if length >= target * 0.99 && self.folds > 0 {
                        self.phase = Phase::FoldHeat;
                        self.strike = 0;
                    } else if length >= target * 0.99 || (self.plan == Plan::Repair) {
                        self.phase = match self.plan {
                            Plan::Eyed { .. } => Phase::Eye,
                            Plan::Spear => Phase::Point,
                            Plan::Repair => Phase::Fix,
                            // a blade that is going to be held by a tang has the tang drawn down first
                            Plan::Blade if self.haft => Phase::Point,
                            _ => Phase::Grind,
                        };
                        self.clock = 0.0;
                        self.strike = 0;
                    } else if middle < 880.0 && !long_bar || long_bar && hot_spot.is_none() {
                        self.phase = Phase::Reheat;
                    } else {
                        if hand.face != 1 {
                            input.face_step = 1;
                        }
                        // a long bar is struck only where it is hot, the next hot spot along it
                        let spot = match hot_spot {
                            Some(s) if long_bar => s,
                            _ => (f64::from(self.strike % 14) + 0.5) / 14.0 * length,
                        };
                        input.point = at_anvil(spot);
                        if hand.charging() {
                            input.released = true;
                            self.strike += 1;
                        } else {
                            input.down = true;
                            input.pressed = true;
                        }
                    }
                }
            }
            Phase::Grind => {
                if go(&mut input, Station::Stone) {
                    let base = STONE_X - length as f32 / 2.0;
                    // the bar passes along the stone at the same pace whatever its length: a long blade takes longer to go over
                    let pass = (length / 12.0).max(3.0);
                    let k = (((self.clock % pass) / pass) as f32).clamp(0.05, 0.95);
                    input.point = Vec3::new(base + k * length as f32, ROLLER_Y + ROLLER_R + 1.0, 0.0);
                    if matches!(self.plan, Plan::Eyed { .. } | Plan::Chisel) {
                        // the bit and the tip of a chisel are ground at the end of the bar
                        input.point = Vec3::new(base + length as f32 - 0.5, ROLLER_Y + ROLLER_R + 1.0, 0.0);
                    }
                    input.down = true;
                    if self.clock > 3.0 * pass && self.strike == 0 && !matches!(self.plan, Plan::Eyed { .. } | Plan::Chisel) {
                        input.change_way = true;
                        self.strike = 1;
                    }
                    let grind_for = match self.plan {
                        Plan::Eyed { edge: true } => 26.0,
                        Plan::Eyed { .. } | Plan::Chisel => 8.0,
                        Plan::Repair => 24.0,
                        Plan::Spear => 30.0,
                        _ => 6.0 * pass,
                    };
                    if self.clock > grind_for {
                        self.phase = if self.plan == Plan::Repair { Phase::Confirm } else { Phase::Harden };
                    }
                }
            }
            Phase::Harden => {
                if go(&mut input, Station::Fire) {
                    input.point = fire_point(&forge.bar, &mut self.fire_slice);
                    input.down = true;
                    if coldest > 790.0 {
                        self.phase = Phase::Dip;
                        self.holding = false;
                    }
                }
            }
            Phase::Dip => {
                if go(&mut input, Station::Tub) {
                    if !self.holding {
                        input.point = Vec3::new(TUB_X, WATER_Y - length as f32, 0.0);
                        input.pressed = true;
                        input.down = true;
                        self.holding = true;
                    } else if hand.plunge_done() {
                        self.phase = Phase::Temper;
                    }
                }
            }
            Phase::Temper => {
                if go(&mut input, Station::Fire) {
                    input.point = Vec3::new((BED_X.0 + BED_X.1) / 2.0, BAR_FIRE_Y, 0.0);
                    input.down = forge.bar.hottest() < 215.0;
                    if forge.bar.hottest() >= 215.0 {
                        self.phase = Phase::Cool;
                        self.clock = 0.0;
                    }
                }
            }
            Phase::Cool => {
                input.point = Vec3::new(FIRE_X - 200.0, BAR_FIRE_Y, 0.0);
                if self.clock > 3.0 {
                    input.enter = true;
                    self.phase = Phase::Confirm;
                }
            }
            Phase::Confirm => {
                input.enter = true;
                self.phase = if self.haft { Phase::Carve } else { Phase::Done };
                self.clock = 0.0;
            }
            Phase::Eye => {
                // punch an eye from both faces, then widen it, hot
                if go(&mut input, Station::Anvil) {
                    let eye = forge.bar.eye_size();
                    let wide = eye.is_some_and(|e| e.length >= 3.0 && e.opening >= 2.2);
                    if wide || self.strike > 60 {
                        self.phase = if matches!(self.plan, Plan::Eyed { edge: true }) { Phase::Grind } else { Phase::Harden };
                        self.clock = 0.0;
                        self.strike = 0;
                    } else if middle < 960.0 {
                        self.phase = Phase::Heat;
                    } else if hand.way != Way::Punch {
                        input.change_way = true;
                    } else {
                        input.point = at_anvil(length * 0.42);
                        if hand.charging() {
                            input.released = true;
                            self.strike += 1;
                            if self.strike % 3 == 0 {
                                input.flip = true;
                            }
                        } else {
                            input.down = true;
                            input.pressed = true;
                        }
                    }
                }
            }
            Phase::Point => {
                // taper the end on its edge, from both sides, to a point
                if go(&mut input, Station::Anvil) {
                    let pointed = self.plan == Plan::Blade || forge.reading().tip_width < 0.85;
                    // the base is drawn down to a tang that goes into the end of a haft
                    let tanged = prism_smithing::fit::tang_of(&forge.bar).0 * 2.0 <= 2.6;
                    if (pointed && tanged) || self.strike >= 70 {
                        self.phase = Phase::Grind;
                        self.clock = 0.0;
                        self.strike = 0;
                    } else if middle < 900.0 || forge.bar.t[N - 8] < 880.0 || forge.bar.t[8] < 880.0 {
                        self.phase = Phase::Heat;
                    } else if hand.way != Way::Edge {
                        input.change_way = true;
                    } else {
                        let spot = if !pointed { length * (0.84 + 0.14 * f64::from(self.strike % 5) / 5.0) } else { length * (0.03 + 0.1 * f64::from(self.strike % 5) / 5.0) };
                        input.point = at_anvil(spot);
                        if hand.charging() {
                            input.released = true;
                            self.strike += 1;
                            if self.strike % 2 == 0 {
                                input.flip = true;
                            }
                        } else {
                            input.down = true;
                            input.pressed = true;
                        }
                    }
                }
            }
            Phase::Fix => {
                // hammer the nicks shut while the iron is hot, then regrind
                if go(&mut input, Station::Anvil) {
                    let nick = forge.bar.crack.iter().position(|c| *c > 0.05);
                    match nick {
                        None => {
                            self.phase = Phase::Grind;
                            self.clock = 0.0;
                            self.strike = 0;
                        }
                        Some(i) if middle < 1010.0 || forge.bar.coldest() < 700.0 => {
                            let _ = i;
                            self.phase = Phase::Reheat;
                        }
                        Some(i) => {
                            input.point = at_anvil(forge.bar.at(i as f64 + 0.5));
                            if hand.way != Way::Flat {
                                input.change_way = true;
                            } else if hand.charging() {
                                input.released = true;
                                self.strike += 1;
                            } else {
                                input.down = true;
                                input.pressed = true;
                            }
                        }
                    }
                }
            }
            Phase::Carve => {
                // thin the end of the stick to the eye with the drawknife, turning it between strokes
                if go(&mut input, Station::Haft) {
                    let Some(wood) = hand.wood.as_ref() else { return input };
                    let fit = hand.fit(forge);
                    let entered = fit.as_ref().is_some_and(|f| f.entered);
                    if entered || wood.broken || self.carved > 520 {
                        self.phase = Phase::Mount;
                        self.tries = 0;
                        self.clock = 0.0;
                    } else {
                        let base = haft_base(wood.length as f32);
                        // a stroke is the pointer going from the end of the stick towards the hand, held down; then a turn
                        self.pointer -= dt * 14.0;
                        if self.pointer < wood.length - 10.0 {
                            self.pointer = wood.length + 0.5;
                            input.turn = 2;
                            self.carved += 1;
                            input.down = false;
                        } else {
                            input.down = true;
                        }
                        input.point = Vec3::new(base + self.pointer as f32, BENCH_TOP + 5.5, 0.0);
                    }
                }
            }
            Phase::Mount => {
                // slide the head on, drive the wedge three times, try the piece three times, then ask to finish
                if go(&mut input, Station::Mount) {
                    let ready = self.clock > 0.6 && !hand.blow_busy();
                    if ready {
                        self.clock = 0.0;
                        self.tries += 1;
                        match self.tries {
                            1..=4 => {
                                input.pressed = true;
                                input.down = true;
                            }
                            5 => input.change_way = true,
                            6..=8 => {
                                input.pressed = true;
                                input.down = true;
                            }
                            9 => input.enter = true,
                            _ => {
                                input.enter = true;
                                self.phase = Phase::Done;
                            }
                        }
                        if hand.head_off.is_some() || hand.haft_broke {
                            self.tries = self.tries.max(9);
                        }
                    }
                }
            }
            Phase::Done => {
                if self.plan == Plan::Repair && hand.confirm {
                    input.enter = true;
                }
            }
        }
        input
    }
}

/// Where the test smith holds a bar in the fire: its middle over the coals, or (a bar longer than the bed) its coldest part, so that a long blade is heated a stretch at a time.
fn fire_point(bar: &Bar, holding: &mut usize) -> Vec3 {
    let mid = (BED_X.0 + BED_X.1) / 2.0;
    let length = bar.length();
    if length <= f64::from(BED_X.1 - BED_X.0) - 4.0 {
        return Vec3::new(mid, BAR_FIRE_Y, 0.0);
    }
    // it stays on a cold stretch till that is hot, then goes to the coldest one
    if bar.t[*holding] > 1130.0 || *holding >= N {
        *holding = (0..N).min_by(|&a, &b| bar.t[a].total_cmp(&bar.t[b])).unwrap_or(N / 2);
    }
    let at = bar.at(*holding as f64 + 0.5);
    Vec3::new(mid + (length / 2.0 - at) as f32, BAR_FIRE_Y, 0.0)
}

/// The test smith beats a bar into the piece of its plan with no screen at all (for the debug command that puts a forged head in the bag, and for tests): the bar as it ends.
pub fn headless(bar: prism_smithing::Bar, goal_length: f64, plan: Plan) -> prism_smithing::Bar {
    headless_with(bar, goal_length, plan, false, 0)
}

/// The same, with the tang drawn down for a blade that will be hilted (`haft`) and the bar folded `folds` times before the piece is made.
pub fn headless_with(bar: prism_smithing::Bar, goal_length: f64, plan: Plan, haft: bool, folds: u32) -> prism_smithing::Bar {
    let mut forge = Forge::new(bar, prism_smithing::Ghost { length: goal_length, ..Default::default() });
    let mut hand = Hand::start(0);
    let mut auto = Auto::layered(plan, haft, folds);
    let mut events = Vec::new();
    for _ in 0..60_000 {
        let input = auto.act(&hand, &forge, 0.05);
        if hand.finish || !hand.open || (auto.done() && !hand.confirm) {
            break;
        }
        hand.step(0.05, &input, &mut forge, &mut events);
    }
    forge.bar
}
