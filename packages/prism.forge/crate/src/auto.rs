//! A smith for the hands-free runs: heats the bar, draws it out with the cross-peen, grinds both sides, hardens it, tempers it and asks to finish.
use bevy::math::Vec3;
use prism_smithing::Forge;
use prism_smithing::bar::N;

use crate::Station;
use crate::hand::{ANVIL_BASE, Hand, Input, Plane};
use crate::layout::*;

#[derive(Default, Clone, Debug)]
pub struct Auto {
    pub on: bool,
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
    Done,
}

impl Auto {
    pub fn on() -> Auto {
        Auto { on: true, ..Auto::default() }
    }

    /// What the test smith does this frame. The pointer is given on the plane of the station the hand is at.
    pub fn act(&mut self, hand: &Hand, forge: &Forge, dt: f64) -> Input {
        self.clock += dt;
        let length = forge.bar.length();
        let target = forge.ghost.length;
        let middle = forge.bar.t[N / 2];
        let coldest = forge.bar.coldest();
        let mut input = Input::default();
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
        let at_anvil = |cm: f64| Vec3::new(ANVIL_BASE + cm as f32, level(hand.plane(forge)), 0.0);
        match self.phase {
            Phase::Heat | Phase::Reheat => {
                if go(&mut input, Station::Fire) {
                    input.point = Vec3::new((BED_X.0 + BED_X.1) / 2.0, BAR_FIRE_Y, 0.0);
                    input.down = true;
                    if coldest > 1080.0 {
                        self.phase = if self.phase == Phase::Heat { Phase::Draw } else { Phase::Draw };
                        self.strike = 0;
                    }
                }
            }
            Phase::Draw => {
                if go(&mut input, Station::Anvil) {
                    if length >= target * 0.99 {
                        self.phase = Phase::Grind;
                        self.clock = 0.0;
                        self.strike = 0;
                    } else if middle < 880.0 {
                        self.phase = Phase::Reheat;
                    } else {
                        if hand.face != 1 {
                            input.face_step = 1;
                        }
                        let spot = (f64::from(self.strike % 14) + 0.5) / 14.0 * length;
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
                    let k = (((self.clock % 3.0) / 3.0) as f32).clamp(0.05, 0.95);
                    input.point = Vec3::new(base + k * length as f32, ROLLER_Y + ROLLER_R + 1.0, 0.0);
                    input.down = true;
                    if self.clock > 9.0 && self.strike == 0 {
                        input.change_way = true;
                        self.strike = 1;
                    }
                    if self.clock > 18.0 {
                        self.phase = Phase::Harden;
                    }
                }
            }
            Phase::Harden => {
                if go(&mut input, Station::Fire) {
                    input.point = Vec3::new((BED_X.0 + BED_X.1) / 2.0, BAR_FIRE_Y, 0.0);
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
                self.phase = Phase::Done;
            }
            Phase::Done => {}
        }
        input
    }
}
