//! A smith for the hands-free runs: heats the bar, draws it out with the cross-peen, grinds both sides, hardens it, tempers it and asks to finish.
use bevy::math::Vec3;
use prism_smithing::Forge;
use prism_smithing::wood::Tool;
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
    /// The bar (the case-hardening box, the crucible) is held over the coals at a red-orange or more; the test smith never lets go of it.
    Hold { heat: u32 },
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
    /// The weld that is going on is the one of a stack of two bars (it does not use up a fold).
    stack_weld: bool,
    /// For a bar longer than the bed: the place along it (cm) that is to be brought to heat next (an end that is to be drawn down).
    focus: Option<f64>,
    /// A long blade is hardened in two halves: 0 the tip half, 1 the half at the tang.
    half: u8,
    /// Seconds the bar is held out of the fire before the next half is tempered (the heated half must not stay in the fire while the bar slides).
    retreat: f64,
    /// When the stone side was last changed.
    flip_at: f64,
    /// Where the test smith is in carving and mounting.
    carved: u32,
    /// Strokes spent on the grip.
    gripped: u32,
    /// Strokes spent smoothing the grip.
    sanded: u32,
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
    /// Carve the part the hand holds down to a grip.
    Grip,
    Mount,
    /// Heat the bar all along and fold it over.
    FoldHeat,
    FoldDo,
    /// Throw the flux, heat it to welding and strike the layers together.
    WeldHeat,
    WeldHit,
    /// Keep the bar in the fire at the heat of the plan.
    Hold,
    Done,
}

impl Auto {
    /// The blade has spread wider than the chalk asks (the test smith narrows it with blows on the edge).
    fn wants_narrower(&self, forge: &Forge) -> bool {
        let half = forge.ghost.profile.iter().map(|p| p.1).fold(0.0, f64::max);
        half > 0.0 && forge.reading().mean_width > half * 2.0 * self.width_scale(forge)
    }

    /// The blade is narrower than the chalk asks.
    fn wants_wider(&self, forge: &Forge) -> bool {
        let half = forge.ghost.profile.iter().map(|p| p.1).fold(0.0, f64::max);
        half > 0.0 && forge.reading().mean_width < half * 2.0 * 0.885 * self.width_scale(forge)
    }
    /// A long blade is drawn a little narrower than its ghost: the stock has only so much metal, and a blade as wide as the ghost ends thinner than a blade should be.
    fn width_scale(&self, forge: &Forge) -> f64 {
        if forge.ghost.length > 60.0 { 0.95 } else { 1.05 }
    }

    pub fn on() -> Auto {
        Auto { on: true, ..Auto::default() }
    }

    /// A test smith with a plan; `haft`: it goes on to carve, mount and try the piece.
    pub fn with(plan: Plan, haft: bool) -> Auto {
        let phase = match plan {
            Plan::Mount => Phase::Carve,
            Plan::Hold { .. } => Phase::Hold,
            _ => Phase::default(),
        };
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
        let hot_over = |cm: f64, t: f64| [-3.0, 0.0, 3.0].iter().all(|d| forge.bar.t[forge.bar.index((cm + d).clamp(0.0, length)) as usize] > t);
        let hot_at = |cm: f64| hot_over(cm, 880.0);
        // what is worth drawing: the thickest part of the blade first, so it is thinned evenly (the tang end is left out, it stays thick)
        let worth = {
            let thickest = (0..N).filter(|&i| forge.bar.at(i as f64 + 0.5) > 8.0).map(|i| local_thick(&forge.bar, i)).fold(0.0, f64::max);
            (0.75 * thickest).clamp(0.34, 1.3)
        };
        // a long blade is drawn where it is hot and still thick: a stretch struck thin would be a weak place in the blade
        let thick_enough = |cm: f64| local_thick(&forge.bar, forge.bar.index(cm.clamp(0.0, length)) as usize) > worth;
        let spots = || (0..14u32).map(|k| (self.strike + k) % 14).map(|k| (f64::from(k) + 0.5) / 14.0 * length);
        let thick_of = |cm: f64| local_thick(&forge.bar, forge.bar.index(cm.clamp(0.0, length)) as usize);
        let hot_spot = spots()
            .filter(|&cm| hot_at(cm) && thick_enough(cm))
            .max_by(|&a, &b| thick_of(a).total_cmp(&thick_of(b)))
            .or_else(|| spots().filter(|&cm| hot_at(cm) && thick_of(cm) > 0.2).max_by(|&a, &b| thick_of(a).total_cmp(&thick_of(b))));
        // the blow goes on the middle of the bar where it is (a long bar that is bent would be driven further out of true by blows beside its middle)
        let at_anvil = |cm: f64| Vec3::new(ANVIL_BASE + cm as f32, level(hand.plane(forge)), {
            let i = (forge.bar.index(cm.clamp(0.0, length)) as usize).min(N - 1);
            // the blow lands on the middle of the section; a bend that has crept in there is struck back: the blow lands a little to the outside of the bend, which turns the section the other way
            let bend: f64 = forge.bar.ang[i.saturating_sub(2)..(i + 3).min(N)].iter().sum();
            // and a section with more metal on one side than the other is struck on the heavy side, which thins it: left so, the dip would bend the blade
            let (mut a, mut b) = (0.0, 0.0);
            for j in 0..prism_smithing::M {
                if j < prism_smithing::M / 2 { a += forge.bar.v[i * prism_smithing::M + j]; } else { b += forge.bar.v[i * prism_smithing::M + j]; }
            }
            let heavy = if a + b > 0.0 { (b - a) / (a + b) } else { 0.0 };
            let back = if hand.way == Way::Flat { (bend * 90.0 + heavy * 10.0).clamp(-1.5, 1.5) } else { 0.0 };
            (forge.bar.axis()[i].1 + forge.bar.y0[i] + forge.bar.width_at(i) / 2.0 + back) as f32
        });
        match self.phase {
            Phase::Hold => {
                if go(&mut input, Station::Fire) {
                    let heat = match self.plan {
                        Plan::Hold { heat } => f64::from(heat),
                        _ => 900.0,
                    };
                    input.point = Vec3::new((BED_X.0 + BED_X.1) / 2.0, BAR_FIRE_Y, 0.0);
                    let mean = forge.bar.t.iter().sum::<f64>() / N as f64;
                    input.down = mean < heat;
                    // a pot throws its charcoal cover on once it is hot
                    if mean > heat - 150.0 && forge.bar.flux.iter().sum::<f64>() / (N as f64) < 0.5 {
                        input.flux = true;
                    }
                }
            }
            Phase::Heat | Phase::Reheat => {
                if self.phase == Phase::Heat && forge.bar.layers > 1 && forge.bar.welded() < 0.9 {
                    // a stack of two bars laid together: weld it first
                    self.phase = Phase::WeldHeat;
                    self.stack_weld = true;
                    self.strike = 0;
                } else if self.phase == Phase::Heat && self.folds > 0 {
                    self.phase = Phase::FoldHeat;
                } else if go(&mut input, Station::Fire) {
                    input.point = fire_point(&forge.bar, &mut self.fire_slice, if long_bar { self.focus } else { None }, worth);
                    // the bellows are let go before the iron burns (above 1290): a smith watches the colour
                    input.down = forge.bar.hottest() < 1190.0;
                    // a bar longer than the bed cannot be heated all along at once: a stretch of it is brought to forging heat and drawn, then the next
                    let ready = match (long_bar, self.focus) {
                        (true, Some(cm)) => forge.bar.t[forge.bar.index(cm.clamp(0.0, length)) as usize] >= 1010.0 && forge.bar.t[forge.bar.index((cm - 5.0).clamp(0.0, length)) as usize] >= 960.0 && forge.bar.t[forge.bar.index((cm + 5.0).clamp(0.0, length)) as usize] >= 960.0,
                        // there is a thick enough stretch hot enough to be drawn, with some heat to spare
                        (true, None) => spots().any(|cm| hot_over(cm, 960.0) && thick_enough(cm)),
                        _ => coldest > 1080.0,
                    };
                    if ready {
                        self.phase = Phase::Draw;
                        self.strike = 0;
                        self.focus = None;
                    }
                }
            }
            Phase::FoldHeat => {
                if go(&mut input, Station::Fire) {
                    input.point = fire_point(&forge.bar, &mut self.fire_slice, None, worth);
                    input.down = forge.bar.hottest() < 1190.0;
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
                    let open: Vec<usize> = (0..N).filter(|&i| forge.bar.weld[i] < 0.93).collect();
                    let fluxed = open.iter().map(|&i| forge.bar.flux[i]).sum::<f64>() / open.len().max(1) as f64;
                    let weakest = (0..N).filter(|&i| forge.bar.weld[i] < 0.93).map(|i| forge.bar.t[i]).fold(f64::MAX, f64::min);
                    if coldest > 800.0 && fluxed < 0.85 {
                        input.flux = true;
                    }
                    input.down = hottest < 1262.0 && weakest < 1225.0;
                    if weakest >= 1195.0 && fluxed > 0.8 {
                        self.phase = Phase::WeldHit;
                        self.clock = 0.0;
                        self.strike = 0;
                    }
                }
            }
            Phase::WeldHit => {
                if go(&mut input, Station::Anvil) {
                    // the join closes from the middle out: the next light blow goes to the open part nearest the middle that is hot enough to weld and has a welded neighbour towards the middle
                    let mid = forge.bar.length() / 2.0;
                    let centre = |i: usize| forge.bar.ds[..i].iter().sum::<f64>() + forge.bar.ds[i] / 2.0;
                    let spot = (0..N)
                        .filter(|&i| forge.bar.weld[i] < 0.93 && Bar::welding_heat(forge.bar.t[i]) > 0.25 && forge.bar.ready(i))
                        .min_by(|&a, &b| (centre(a) - mid).abs().total_cmp(&(centre(b) - mid).abs()));
                    if forge.bar.welded() >= 0.96 {
                        if !self.stack_weld {
                            self.folds = self.folds.saturating_sub(1);
                        }
                        self.stack_weld = false;
                        self.phase = Phase::Draw;
                        self.strike = 0;
                        self.clock = 0.0;
                    } else if spot.is_none() || self.clock > 14.0 || forge.bar.flux[spot.unwrap_or(0)] < 0.72 {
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
                    // while folds are to come the bar is drawn back only to the length it began with, then folded again
                    let goal = if self.folds > 0 { self.start_length.min(target) } else { target };
                    // a long blade is as good a few centimetres short: the tang is drawn out of the end afterwards
                    let near = if long_bar { 0.97 } else { 0.99 };
                    if length >= goal * near && self.folds > 0 {
                        self.phase = Phase::FoldHeat;
                        self.strike = 0;
                    } else if length >= target * near || (self.plan == Plan::Repair) {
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
                    } else if self.wants_narrower(forge) && hand.way != Way::Edge {
                        // the bar has spread wider than the chalk: it is struck on its edge, which narrows it and thickens it
                        input.change_way = true;
                    } else if !self.wants_narrower(forge) && hand.way != Way::Flat {
                        input.change_way = true;
                    } else {
                        // the cross-peen draws the bar longer; where the blade is narrower than the chalk the straight peen spreads it
                        let want_face = if self.wants_wider(forge) { 2 } else { 1 };
                        if hand.way == Way::Flat && hand.face != want_face {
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
                    let grind_for = match self.plan {
                        Plan::Eyed { edge: true } => 26.0,
                        Plan::Eyed { .. } | Plan::Chisel => 8.0,
                        Plan::Repair => 24.0,
                        Plan::Spear => 30.0,
                        _ => 6.0 * pass * if long_bar { 2.0 } else { 1.0 },
                    };
                    if long_bar && !matches!(self.plan, Plan::Eyed { .. } | Plan::Chisel) {
                        // a long blade is ground on the side that has the more metal left, so the two sides come out even (a blade ground unevenly bends in the dip)
                        if self.clock - self.flip_at > 1.5 || self.clock < self.flip_at {
                            let mut heavy = 0.0;
                            // the stone goes to the side that has the more metal left over the stretch it is on
                            let along = f64::from(k) * length;
                            for i in (0..N).filter(|&i| (forge.bar.at(i as f64 + 0.5) - along).abs() < 7.0) {
                                for j in 0..prism_smithing::M {
                                    let v = forge.bar.v[i * prism_smithing::M + j];
                                    heavy += if j < prism_smithing::M / 2 { -v } else { v };
                                }
                            }
                            // and a little of the whole bar's imbalance, so a stretch that is even does not leave the bar lopsided
                            let side_sum = |top: bool| (0..N).map(|i| (0..prism_smithing::M).filter(|&j| (j < prism_smithing::M / 2) == top).map(|j| forge.bar.v[i * prism_smithing::M + j]).sum::<f64>()).sum::<f64>();
                            heavy += 2.0 * (side_sum(false) - side_sum(true));
                            // first both edges are brought up; after that the stone goes to the side with more metal left
                            let mean_edge = |side: f64| (0..N).map(|i| forge.bar.edge_sharp(i, side) * forge.bar.ds[i]).sum::<f64>() / length;
                            let (a, c) = (mean_edge(1.0), mean_edge(-1.0));
                            let want_other = if a.min(c) < 0.3 && (a - c).abs() > 0.06 && heavy.abs() < 0.5 { c < a } else { heavy < 0.0 };
                            if hand.other_side != want_other {
                                input.change_way = true;
                                self.flip_at = self.clock;
                            }
                        }
                    } else if self.clock > 3.0 * pass && self.strike == 0 && !matches!(self.plan, Plan::Eyed { .. } | Plan::Chisel) {
                        input.change_way = true;
                        self.strike = 1;
                    }
                    if self.clock > grind_for {
                        self.phase = if self.plan == Plan::Repair { Phase::Confirm } else { Phase::Harden };
                    }
                }
            }
            Phase::Harden => {
                if go(&mut input, Station::Fire) {
                    if long_bar {
                        // a blade longer than the bed is hardened a half at a time: the half is heated to hardening red, all along, and dipped
                        // the base half is heated a little past the middle and dipped that far, so the seam between the halves is quenched whole
                        let (from, to) = if self.half == 0 { (0.5 * length, length) } else { (0.0, 0.6 * length) };
                        input.point = fire_point(&forge.bar, &mut self.fire_slice, Some((from + to) / 2.0), worth);
                        input.down = forge.bar.hottest() < 900.0;
                        let all_hot = (0..N).filter(|&i| {
                            let c = forge.bar.at(i as f64 + 0.5);
                            c >= from && c <= to
                        }).all(|i| forge.bar.t[i] > 795.0);
                        if all_hot {
                            self.phase = Phase::Dip;
                            self.holding = false;
                        }
                    } else {
                        input.point = fire_point(&forge.bar, &mut self.fire_slice, None, worth);
                        // hardening heat is a red-orange (about 800): the bellows are let go before the iron goes past it
                        input.down = forge.bar.hottest() < 900.0;
                        if coldest > 790.0 {
                            self.phase = Phase::Dip;
                            self.holding = false;
                        }
                    }
                }
            }
            Phase::Dip => {
                if go(&mut input, Station::Tub) {
                    if !self.holding {
                        if long_bar {
                            // the half that is dipped: the tip half goes in tip first; the half at the tang is turned and goes in base first
                            let depth = if self.half == 0 { 0.5 * length } else { 0.6 * length };
                            if (self.half == 1) != hand.other_side {
                                input.change_way = true;
                                return input;
                            }
                            input.point = Vec3::new(TUB_X, WATER_Y + 14.0 - depth as f32, 0.0);
                        } else {
                            input.point = Vec3::new(TUB_X, WATER_Y - length as f32, 0.0);
                        }
                        input.pressed = true;
                        input.down = true;
                        self.holding = true;
                    } else if hand.plunge_done() {
                        if long_bar && self.half == 0 {
                            self.half = 1;
                            self.phase = Phase::Harden;
                        } else {
                            self.half = 0;
                            self.clock = 0.0;
                            self.phase = Phase::Temper;
                        }
                    }
                }
            }
            Phase::Temper => {
                if self.retreat > 0.0 {
                    // a long bar cannot be drawn out of the fire at the fire: it is taken to the anvil, away from the coals, for a moment
                    if go(&mut input, Station::Anvil) {
                        self.retreat -= dt;
                    }
                } else if go(&mut input, Station::Fire) {
                    if long_bar {
                        // a long blade is tempered a half at a time: held in the fire only till the half is straw to purple (about 250), far short of the heat that would take the hardness out
                        // the halves overlap for hardening; for tempering they split at the middle, so the hot seam of the other half does not count
                        let (from, to) = if self.half == 0 { (0.5 * length, length) } else { (0.0, 0.5 * length) };
                        let in_half = |i: usize| {
                            let c = forge.bar.at(i as f64 + 0.5);
                            c >= from && c <= to
                        };
                        let coldest_in = (0..N).filter(|&i| in_half(i)).map(|i| forge.bar.t[i]).fold(f64::MAX, f64::min);
                        let hottest_in = (0..N).filter(|&i| in_half(i)).map(|i| forge.bar.t[i]).fold(0.0, f64::max);
                        // the fire is held under the coldest stretch of the half, so the heat comes up evenly along it
                        let coldest_at = (0..N).filter(|&i| in_half(i)).min_by(|&a, &b| forge.bar.t[a].total_cmp(&forge.bar.t[b])).map_or((from + to) / 2.0, |i| forge.bar.at(i as f64 + 0.5));
                        input.point = fire_point(&forge.bar, &mut self.fire_slice, Some(coldest_at), worth);
                        // a hot spot left over from the dip only stops the bellows; the half is done when its coldest stretch is straw (or after a long time)
                        input.down = hottest_in < 240.0;
                        if coldest_in >= 225.0 || (hottest_in >= 300.0 && coldest_in >= 170.0) || self.clock > 25.0 {
                            self.clock = 0.0;
                            if self.half == 0 {
                                self.half = 1;
                                self.retreat = 0.7;
                            } else {
                                self.half = 0;
                                self.phase = Phase::Cool;
                                self.clock = 0.0;
                            }
                        }
                    } else {
                        input.point = Vec3::new((BED_X.0 + BED_X.1) / 2.0, BAR_FIRE_Y, 0.0);
                        input.down = forge.bar.hottest() < 250.0;
                        if forge.bar.hottest() >= 250.0 {
                            self.phase = Phase::Cool;
                            self.clock = 0.0;
                        }
                    }
                }
            }
            Phase::Cool => {
                input.point = Vec3::new(FIRE_X - 200.0, BAR_FIRE_Y, 0.0);
                // a bar longer than the bed is still over the coals however far it is slid: it is taken to the anvil
                let away = !long_bar || go(&mut input, Station::Anvil);
                if !away {
                    self.clock = 0.0;
                }
                if away && self.clock > 3.0 {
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
                    if wide || self.strike > 160 {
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
                    } else if long_bar && forge.bar.t[forge.bar.index((if !pointed { length * 0.9 } else { length * 0.08 }).clamp(0.0, length)) as usize] < 900.0 {
                        // a long blade: only the end that is worked is heated
                        self.focus = Some(if !pointed { length * 0.9 } else { length * 0.08 });
                        self.phase = Phase::Heat;
                    } else if !long_bar && (middle < 900.0 || forge.bar.t[N - 8] < 880.0 || forge.bar.t[8] < 880.0) {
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
                        self.phase = if matches!(self.plan, Plan::Blade) && wood.length > 20.0 && !wood.broken { Phase::Grip } else { Phase::Mount };
                        self.pointer = 17.0;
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
            Phase::Grip => {
                // the part the hand holds is thinned to about the girth of a hand with the drawknife, then rubbed smooth with the sandpaper, turning the stick between strokes
                if go(&mut input, Station::Haft) {
                    let Some(wood) = hand.wood.as_ref() else { return input };
                    let grip = wood.grip();
                    let thinning = grip.girth > 11.6 && self.gripped < 260;
                    let smoothing = !thinning && grip.ridge > 0.006 && self.sanded < 400;
                    let wanted = if smoothing { Tool::Sand } else { Tool::Knife };
                    if wood.broken || (!thinning && !smoothing && hand.tool == Tool::Knife) {
                        self.phase = Phase::Mount;
                        self.tries = 0;
                        self.clock = 0.0;
                    } else if hand.tool != wanted {
                        input.change_way = true;
                    } else {
                        let base = haft_base(wood.length as f32);
                        self.pointer -= dt * 14.0;
                        if self.pointer < -0.5 {
                            self.pointer = 17.0;
                            input.turn = if smoothing { 1 } else { 2 };
                            if smoothing { self.sanded += 1 } else { self.gripped += 1 }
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
        // at the anvil the bar is slid along so that the spot struck is over the face, as a smith moves a long blade a stretch at a time
        if hand.station == Station::Anvil && hand.way != Way::Horn {
            let cm = input.point.x - ANVIL_BASE;
            let shift = (cm - (FACE_X.1 - ANVIL_BASE - 6.0)).max(0.0);
            input.place = Some(ANVIL_BASE - shift);
            input.point.x -= shift;
        }
        input
    }
}

/// Where the test smith holds a bar in the fire: its middle over the coals, or (a bar longer than the bed) its coldest part, so that a long blade is heated a stretch at a time.
/// The thickness of a stretch of the bar about a slice (a few centimetres): one thin slice does not make a thin stretch.
fn local_thick(bar: &Bar, i: usize) -> f64 {
    let (lo, hi) = (i.saturating_sub(3), (i + 3).min(N - 1));
    (lo..=hi).map(|k| bar.thick_at(k)).sum::<f64>() / (hi - lo + 1) as f64
}

fn fire_point(bar: &Bar, holding: &mut usize, focus: Option<f64>, worth: f64) -> Vec3 {
    let mid = (BED_X.0 + BED_X.1) / 2.0;
    let length = bar.length();
    if length <= f64::from(BED_X.1 - BED_X.0) - 4.0 {
        return Vec3::new(mid, BAR_FIRE_Y, 0.0);
    }
    if let Some(cm) = focus {
        return Vec3::new(mid + (length / 2.0 - cm) as f32, BAR_FIRE_Y, 0.0);
    }
    // it stays on a cold stretch till that is hot, then goes to the coldest one
    if *holding >= N || bar.t[*holding] > 1130.0 || local_thick(bar, *holding) < worth * 0.8 {
        // the next stretch to heat is the coldest of those that are still thick enough to be drawn (the thin ones are done)
        let thick: Vec<usize> = (0..N).filter(|&i| local_thick(bar, i) >= worth && bar.at(i as f64 + 0.5) > 8.0).collect();
        let pool = if thick.is_empty() { (0..N).collect() } else { thick };
        *holding = pool.into_iter().min_by(|&a, &b| bar.t[a].total_cmp(&bar.t[b])).unwrap_or(N / 2);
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
