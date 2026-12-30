//! The rules of a siege, with no engine: a gate with points, a plan of waves, a schedule of when an attack comes and a raid that counts the seconds of its waves.
//! Time here is the town's: a day (the first is 1) and an hour (0 to 24). Nothing in this file knows what attacks or what defends.

/// How many come in each wave, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Waves in a raid, and the seconds between the start of one and the start of the next.
    pub waves: u32,
    pub gap: f32,
    /// A wave is `base + per_phase * phase + level / level_div` attackers, `phase` being how far gone the zone they come from is (0 calm, 3 the deepest).
    pub base: u32,
    pub per_phase: u32,
    pub level_div: u32,
    /// No more than this many alive at once: what does not fit waits.
    pub cap: u32,
    /// Below this level of the defender's hero, a wave is only `small` attackers.
    pub min_level: u32,
    pub small: u32,
}

impl Default for Plan {
    fn default() -> Self {
        Plan { waves: 3, gap: 60.0, base: 4, per_phase: 2, level_div: 3, cap: 10, min_level: 5, small: 4 }
    }
}

impl Plan {
    /// How many attackers a wave has, for the zone's phase and the hero's level.
    pub fn count(&self, phase: u32, level: u32) -> u32 {
        if level < self.min_level {
            return self.small;
        }
        (self.base + self.per_phase * phase + level / self.level_div.max(1)).max(1)
    }
}

/// What a gate looks like by its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateState {
    Whole,
    Scratched,
    Broken,
}

impl GateState {
    pub fn word(self) -> &'static str {
        match self {
            GateState::Whole => "whole",
            GateState::Scratched => "scratched",
            GateState::Broken => "broken",
        }
    }
}

/// A gate has points. Whoever is at it takes them away; it never goes under its `floor` (the town does not fall).
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub max: f32,
    pub points: f32,
    pub floor: f32,
}

impl Default for Gate {
    fn default() -> Self {
        Gate { max: 100.0, points: 100.0, floor: 1.0 }
    }
}

impl Gate {
    pub fn new(max: f32, floor: f32) -> Gate {
        Gate { max, points: max, floor: floor.clamp(0.0, max) }
    }

    /// Takes points off, never under the floor. Returns what was really taken.
    pub fn hurt(&mut self, amount: f32) -> f32 {
        let before = self.points;
        self.points = (self.points - amount.max(0.0)).max(self.floor);
        before - self.points
    }

    /// Gives points back, never over the max.
    pub fn mend(&mut self, amount: f32) {
        self.points = (self.points + amount.max(0.0)).min(self.max);
    }

    pub fn fraction(&self) -> f32 {
        self.points / self.max.max(0.001)
    }

    /// Whole above nine tenths, scratched down to six tenths, broken below.
    pub fn state(&self) -> GateState {
        let f = self.fraction();
        if f >= 0.9 {
            GateState::Whole
        } else if f >= 0.6 {
            GateState::Scratched
        } else {
            GateState::Broken
        }
    }
}

/// What the schedule says to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// The sign the evening before: claw marks, the doubled guard, a card at the tavern. `why` is `first` (the first night, always) or `cornered`.
    Sign { why: &'static str },
    /// The attack begins now.
    Attack { why: &'static str },
}

/// When the attacks come.
#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    /// The first attack is always on this night (the town's day number), at `hour`.
    pub first_night: u32,
    pub hour: f32,
    /// The sign is put up this hour of the day before.
    pub eve_from: f32,
    /// Later attacks need a zone this full for `held` hours, and at least `rest` days since the last one.
    pub cornered: f32,
    pub held: f32,
    pub rest: u32,
}

impl Default for Schedule {
    fn default() -> Self {
        Schedule { first_night: 3, hour: 21.0, eve_from: 6.0, cornered: 0.85, held: 24.0, rest: 3 }
    }
}

fn absolute(day: u32, hour: f32) -> f64 {
    (day.saturating_sub(1)) as f64 * 24.0 + hour as f64
}

/// What the town remembers about attacks: how many, when the last was, whether the sign for the next is up, since when a zone has been cornered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Watch {
    pub attacks: u32,
    pub last_day: u32,
    pub signed: bool,
    /// When the sign went up (absolute hours), to give the town its day.
    signed_at: f64,
    cornered_since: Option<f64>,
}

impl Watch {
    /// Looks at the clock and at how full the fullest zone is. The caller says `attack_began` (through [`Watch::began`]) when it acts on an `Attack`.
    pub fn observe(&mut self, s: &Schedule, day: u32, hour: f32, worst: f32) -> Option<Call> {
        let now = absolute(day, hour);
        if worst >= s.cornered {
            self.cornered_since.get_or_insert(now);
        } else {
            self.cornered_since = None;
        }
        if self.attacks == 0 {
            // the first one is sure: the sign from the morning before, the attack at its hour (or the first time the clock is seen past it)
            let at = absolute(s.first_night, s.hour);
            if now >= at {
                return Some(Call::Attack { why: "first" });
            }
            if !self.signed && now >= absolute(s.first_night.saturating_sub(1).max(1), s.eve_from) {
                self.signed = true;
                self.signed_at = now;
                return Some(Call::Sign { why: "first" });
            }
            return None;
        }
        if day < self.last_day + s.rest {
            return None;
        }
        let Some(since) = self.cornered_since else {
            self.signed = false;
            return None;
        };
        if !self.signed {
            // a zone held full for a night and a day: the town sees it, and the sign goes up
            if now - since >= s.held as f64 {
                self.signed = true;
                self.signed_at = now;
                return Some(Call::Sign { why: "cornered" });
            }
            return None;
        }
        // the attack comes at the first night hour that is a day after the sign
        let hour_of_day = hour;
        if now - self.signed_at >= 24.0 && hour_of_day >= s.hour {
            return Some(Call::Attack { why: "cornered" });
        }
        None
    }

    /// The attack started: it counts, the sign comes down and the zone has to be cornered again.
    pub fn began(&mut self, day: u32) {
        self.attacks += 1;
        self.last_day = day;
        self.signed = false;
        self.cornered_since = None;
    }

    /// Takes back what a save kept.
    pub fn restore(&mut self, attacks: u32, last_day: u32) {
        self.attacks = attacks;
        self.last_day = last_day;
    }
}

/// The seconds of a raid: when each wave is released and how many wait for room.
#[derive(Clone, Debug, PartialEq)]
pub struct Raid {
    pub plan: Plan,
    /// Seconds since it began.
    pub time: f32,
    /// Waves released so far.
    pub released: u32,
    /// Attackers that have to come but did not fit yet.
    pub pending: u32,
}

impl Raid {
    pub fn new(plan: Plan) -> Raid {
        Raid { plan, time: 0.0, released: 0, pending: 0 }
    }

    /// Advances the seconds. Returns the index (0, 1, 2) of a wave that is due now, at most one a call.
    pub fn tick(&mut self, dt: f32) -> Option<u32> {
        let first = self.released == 0 && self.time == 0.0;
        self.time += dt;
        if self.released < self.plan.waves && (first || self.time >= self.released as f32 * self.plan.gap) {
            let i = self.released;
            self.released += 1;
            return Some(i);
        }
        None
    }

    /// How many may come out now when `alive` are already there; they leave the pending line.
    pub fn take(&mut self, alive: u32) -> u32 {
        let room = self.plan.cap.saturating_sub(alive);
        let n = self.pending.min(room);
        self.pending -= n;
        n
    }

    /// Every wave out and nobody waiting.
    pub fn exhausted(&self) -> bool {
        self.released >= self.plan.waves && self.pending == 0
    }
}
