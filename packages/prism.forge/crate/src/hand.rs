//! The smith's hand: what the pointer and the keys do to the bar at each station, and where everything stands because of it. No screen in here: `Hand::step` takes an `Input`
//! (the pointer already found on the plane of the station, in centimetres of the stage), works the `Forge` of `prism.smithing` and says what happened as `Event`s;
//! `Hand::poses` says where the bar, the tongs, the hammer and the punch are, and `Hand::hud` the few words the screen shows.
use bevy::math::{Quat, Vec3};
use prism_smithing::Forge;
use prism_smithing::bar::{FACES, N};
use prism_smithing::judge::{self, Reading};

use crate::Station;
use crate::layout::*;

/// How a blow falls on the anvil.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Way {
    #[default]
    Flat,
    Edge,
    Horn,
    Punch,
}

impl Way {
    pub fn next(self) -> Way {
        match self {
            Way::Flat => Way::Edge,
            Way::Edge => Way::Horn,
            Way::Horn => Way::Punch,
            Way::Punch => Way::Flat,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Way::Flat => "flat",
            Way::Edge => "on the edge",
            Way::Horn => "on the horn",
            Way::Punch => "punch",
        }
    }
}

/// The plane the pointer is looked for on at a station.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plane {
    /// Level with the floor, at this height.
    Level(f32),
    /// Standing across the view, at this depth (the tub: the pointer says how deep).
    Upright(f32),
}

/// What the player's hand does this frame. `point` is on `Hand::plane()`, in stage centimetres.
#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    pub point: Vec3,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    /// The bellows key.
    pub bellows: bool,
    pub station: Option<Station>,
    pub face_step: i32,
    pub change_way: bool,
    pub enter: bool,
    pub leave: bool,
}

/// What happened, for the sound and the sparks: where (stage cm) and how strongly.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Struck { at: Vec3, force: f32, heat: f32, cracked: bool },
    Missed { at: Vec3 },
    Dipped { at: Vec3, heat: f32 },
    Grinding { at: Vec3, heat: f32 },
    Charged,
}

/// What a ring on the work says about the blow or the touch it marks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RingKind {
    /// A flat blow, on the edge, on the horn, with the punch: the way of the hammer.
    Flat,
    Edge,
    Horn,
    Punch,
    /// The grindstone: where the bar touches it.
    Contact,
    /// The tub: where the bar goes in.
    Dip,
    /// The fire: the stretch of the bar the coals cover (its charge is how hard the bellows blow).
    Fire,
}

/// The ring that shows where the hammer will land (or the bar touches the stone, or goes into the water): flat on the work at `at` (stage cm), `radius` cm wide.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    pub at: Vec3,
    pub radius: f32,
    pub kind: RingKind,
    /// How hard the swing is charged, 0 to 1 (0 outside the anvil).
    pub charge: f32,
    /// The blow (or the touch) would find the bar; a ring that would miss is drawn broken.
    pub on_bar: bool,
    /// The button is down on it (grinding, or a swing being charged).
    pub held: bool,
}

/// Where a thing stands: its place and how it is turned.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub at: Vec3,
    pub turn: Quat,
}

impl Pose {
    fn at(at: Vec3) -> Pose {
        Pose { at, turn: Quat::IDENTITY }
    }
}

/// Everything the screen needs to put the things where they are.
#[derive(Clone, Debug)]
pub struct Poses {
    pub bar: Pose,
    pub tongs: Pose,
    /// The hammer (its face is at the origin of its mesh) with the face it carries.
    pub hammer: Option<(Pose, usize)>,
    pub punch: Option<Pose>,
    /// Where the water will reach on the bar (cm from its base end).
    pub mark: Option<f64>,
    /// The chalk outline of the target, drawn on the anvil.
    pub chalk: Option<Pose>,
    /// The ring that tells where the pointer works: where the hammer will land, where the bar meets the stone, where it goes into the water.
    pub ring: Option<Ring>,
    pub wheel: f32,
    pub bellows: f32,
    pub ripple: f32,
    pub charge: f32,
    /// The part of the bar in the fire, cm from its base end.
    pub in_fire: Option<(f32, f32)>,
}

/// How near a measure of the piece is to the one asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    Short,
    Right,
    Over,
}

/// One measure of the piece against the target, for the card on the screen.
#[derive(Clone, Debug)]
pub struct Measure {
    pub name: &'static str,
    pub now: f64,
    pub goal: f64,
    /// The measure has to come down to the goal (the thickness), not up to it.
    pub shrinks: bool,
}

impl Measure {
    /// How far along to the goal: 1 is there, 0 nowhere, more than 1 past it.
    pub fn progress(&self) -> f64 {
        if self.goal <= 0.0 {
            return 0.0;
        }
        let (now, goal) = (self.now.max(0.0), self.goal.max(1e-6));
        if self.shrinks { if now < 1e-6 { 0.0 } else { goal / now } } else { now / goal }
    }
    pub fn fit(&self) -> Fit {
        if self.goal <= 0.0 {
            return Fit::Right;
        }
        let p = self.progress();
        if p < 0.92 {
            Fit::Short
        } else if p <= 1.08 {
            Fit::Right
        } else {
            Fit::Over
        }
    }
    /// "9.2 / 22.0", the two numbers in cm.
    pub fn text(&self) -> String {
        if self.goal <= 0.0 {
            return format!("{:.1}", self.now);
        }
        if self.goal < 1.0 { format!("{:.2} / {:.2}", self.now, self.goal) } else { format!("{:.1} / {:.1}", self.now, self.goal) }
    }
}

/// What the screen shows: the station, the heat, the three measures with the grade, what the piece is, one line of what to do and what the iron said.
#[derive(Clone, Debug, Default)]
pub struct Hud {
    /// The station at work, 0 to 3 (fire, anvil, tub, stone).
    pub station: usize,
    pub heat: String,
    /// The hottest part, degrees.
    pub degrees: f64,
    pub grade: String,
    pub measures: Vec<Measure>,
    pub state: String,
    pub hint: String,
    pub said: String,
    pub confirm: String,
    pub confirm_detail: String,
}

#[derive(Clone, Copy, Debug)]
struct Swing {
    from: f32,
    elapsed: f32,
    aim: Vec3,
    force: f64,
}

#[derive(Clone, Copy, Debug)]
struct Plunge {
    elapsed: f32,
    depth: f32,
}

const SWING_SECS: f32 = 0.09;
const RECOVER_SECS: f32 = 0.25;
const PLUNGE_SECS: f32 = 1.7;
const HOVER_TURN: f32 = 0.25;
const RAISED_TURN: f32 = 1.85;
/// From the hammer's face to the hand that holds it, at rest on the work.
const GRIP: Vec3 = Vec3::new(0.0, 6.8, 43.0);
/// How far the hammer is turned about the upright (radians): the haft goes towards the player and to the right.
const HAMMER_YAW: f32 = 0.55;
/// The top of the horn where the bar lies on it.
pub const HORN_TOP: f32 = 76.0;
/// Where the bar's base end waits on the anvil: a little in from the left edge of the face.
pub const ANVIL_BASE: f32 = FACE_X.0 + 3.0;

/// The hand at work.
#[derive(Clone, Debug)]
pub struct Hand {
    pub open: bool,
    pub station: Station,
    pub face: usize,
    pub way: Way,
    pub other_side: bool,
    pub confirm: bool,
    /// Set when the player has agreed to finish; the game makes the weapon.
    pub finish: bool,
    pub level: i32,
    pub strikes: u32,
    said: String,
    said_for: f64,
    charge: f64,
    charging: bool,
    swing: Option<Swing>,
    plunge: Option<Plunge>,
    turn: f32,
    recover: f32,
    bar_x: f32,
    aim: Vec3,
    down: bool,
    wheel: f32,
    pump: f32,
    pub clock: f64,
}

impl Default for Hand {
    fn default() -> Self {
        Hand {
            open: false,
            station: Station::Fire,
            face: 0,
            way: Way::Flat,
            other_side: false,
            confirm: false,
            finish: false,
            level: 0,
            strikes: 0,
            said: String::new(),
            said_for: 0.0,
            charge: 0.0,
            charging: false,
            swing: None,
            plunge: None,
            turn: HOVER_TURN,
            recover: 0.0,
            bar_x: FIRE_X,
            aim: Vec3::ZERO,
            down: false,
            wheel: 0.0,
            pump: 0.0,
            clock: 0.0,
        }
    }
}

fn smooth_to(now: f32, goal: f32, rate: f32, dt: f32) -> f32 {
    now + (goal - now) * (1.0 - (-rate * dt).exp())
}

impl Hand {
    /// A hand at the start of a piece of work.
    pub fn start(level: i32) -> Hand {
        let mut hand = Hand { open: true, level, ..Hand::default() };
        hand.say("Heat the bar first: it is cold.");
        hand
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.said = text.into();
        self.said_for = 4.0;
    }

    pub fn charge(&self) -> f64 {
        if self.charging { self.charge } else { 0.0 }
    }

    pub fn charging(&self) -> bool {
        self.charging
    }

    /// The bar is out of the water again (or was never in it).
    pub fn plunge_done(&self) -> bool {
        self.plunge.is_none()
    }

    /// Where the bar's base end is now (x, stage cm).
    pub fn bar_x(&self) -> f32 {
        self.bar_x
    }

    /// The plane the pointer is read on.
    pub fn plane(&self, forge: &Forge) -> Plane {
        match self.station {
            Station::Fire => Plane::Level(BAR_FIRE_Y + 1.0),
            Station::Anvil => Plane::Level(self.work_height(forge)),
            Station::Tub => Plane::Upright(0.0),
            Station::Stone => Plane::Level(ROLLER_Y + ROLLER_R + 1.0),
        }
    }

    /// How high the bar's top is over the face while it lies the way the blow wants.
    fn work_height(&self, forge: &Forge) -> f32 {
        let bar = &forge.bar;
        match self.way {
            Way::Edge => FACE_Y + (0..N).map(|i| bar.width_at(i)).fold(0.0, f64::max) as f32,
            Way::Horn => HORN_TOP + 1.0,
            _ => FACE_Y + (0..N).map(|i| bar.thick_at(i)).fold(0.0, f64::max) as f32,
        }
    }

    /// The pointer's place along the bar and across it at the anvil (cm).
    fn spot(&self, forge: &Forge, point: Vec3) -> (f64, f64) {
        let bar = &forge.bar;
        let length = bar.length();
        if self.way == Way::Horn {
            let along = f64::from(((point.x - FACE_X.0) / (FACE_X.1 - FACE_X.0)).clamp(0.0, 1.0)) * length;
            return (along, f64::from(point.z));
        }
        let along = f64::from(point.x - ANVIL_BASE);
        let lateral = bar.axis()[(bar.index(along.clamp(0.0, length)) as usize).min(N - 1)].1;
        (along, f64::from(point.z) - lateral)
    }

    /// Where the bar's base end is at the anvil for this pointer.
    fn anvil_base(&self, forge: &Forge, point: Vec3) -> f32 {
        match self.way {
            Way::Horn => HORN_X - self.spot(forge, point).0 as f32,
            _ => ANVIL_BASE,
        }
    }

    /// One step of the work.
    pub fn step(&mut self, dt: f64, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        if !self.open {
            return;
        }
        self.clock += dt;
        self.said_for -= dt;
        let dtf = dt as f32;
        if let Some(station) = input.station {
            if station != self.station {
                self.station = station;
                self.bar_x = match station {
                    Station::Fire => input.point.x,
                    Station::Anvil => ANVIL_BASE,
                    _ => self.bar_x,
                };
            }
            self.confirm = false;
            self.charging = false;
            self.charge = 0.0;
            self.swing = None;
            self.plunge = None;
            self.turn = HOVER_TURN;
        }
        self.face = (self.face as i32 + input.face_step).rem_euclid(FACES.len() as i32) as usize;
        if input.change_way {
            match self.station {
                Station::Anvil => {
                    self.way = self.way.next();
                    self.other_side = false;
                }
                _ => self.other_side = !self.other_side,
            }
        }
        if input.leave {
            if self.confirm {
                self.confirm = false;
            } else {
                self.open = false;
                self.say("You put the iron down.");
            }
            return;
        }
        if input.enter {
            if self.confirm {
                self.finish = true;
            } else {
                self.confirm = true;
            }
        }

        let length = forge.bar.length();
        let point = input.point;
        self.aim = point;
        self.down = input.down;
        self.pump = (self.pump + dtf * (2.0 + 8.0 * forge.bellows as f32)).rem_euclid(std::f32::consts::TAU);

        // the fire: the part of the bar over the coals
        let fire = if self.station == Station::Fire {
            let x0 = (point.x - length as f32 / 2.0).clamp(FIRE_X - 70.0, FIRE_X + 50.0);
            self.bar_x = smooth_to(self.bar_x, x0, 16.0, dtf);
            let (a, b) = (BED_X.0 - self.bar_x, BED_X.1 - self.bar_x);
            let (a, b) = (f64::from(a.max(0.0)), f64::from(b.min(length as f32)));
            (b - a > 0.5).then_some((a, b))
        } else {
            None
        };
        let blowing = self.station == Station::Fire && (input.down || input.bellows);
        forge.step(dt, fire, blowing);

        match self.station {
            Station::Anvil => self.anvil(dtf, input, forge, events),
            Station::Tub => self.tub(dtf, input, forge, events),
            Station::Stone => self.stone(dtf, input, forge, events),
            Station::Fire => {}
        }
    }

    fn anvil(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        let base = self.anvil_base(forge, input.point);
        self.bar_x = smooth_to(self.bar_x, base, 20.0, dt);
        if let Some(mut swing) = self.swing {
            swing.elapsed += dt;
            let k = (swing.elapsed / SWING_SECS).min(1.0);
            self.turn = swing.from * (1.0 - k * k);
            if k >= 1.0 {
                self.turn = 0.0;
                self.swing = None;
                self.recover = RECOVER_SECS;
                self.strike(swing.aim, swing.force, forge, events);
            } else {
                self.swing = Some(swing);
            }
            return;
        }
        if self.recover > 0.0 {
            self.recover -= dt;
            let k = 1.0 - (self.recover / RECOVER_SECS).clamp(0.0, 1.0);
            self.turn = HOVER_TURN * k;
            return;
        }
        if input.down && input.pressed {
            self.charging = true;
            self.charge = 0.25;
            events.push(Event::Charged);
        }
        if self.charging && input.down {
            self.charge = (self.charge + f64::from(dt) * 0.9).min(1.0);
        }
        let lift = if self.charging { ((self.charge - 0.25) / 0.75) as f32 } else { 0.0 };
        self.turn = HOVER_TURN + (RAISED_TURN - HOVER_TURN) * lift.sqrt();
        if self.charging && input.released {
            self.charging = false;
            let force = (self.charge * (1.0 + 0.04 * f64::from(self.level))).min(1.0);
            self.charge = 0.0;
            self.swing = Some(Swing { from: self.turn, elapsed: 0.0, aim: input.point, force });
        }
    }

    fn strike(&mut self, aim: Vec3, force: f64, forge: &mut Forge, events: &mut Vec<Event>) {
        let length = forge.bar.length();
        let (along, across) = self.spot(forge, aim);
        let at = self.hit_point(forge, aim);
        if along < -3.0 || along > length + 3.0 {
            self.say("The hammer hits the anvil beside the bar.");
            events.push(Event::Missed { at });
            return;
        }
        let side = if self.way == Way::Edge {
            if self.other_side { -1.0 } else { 1.0 }
        } else if across > 0.0 {
            1.0
        } else {
            -1.0
        };
        let cold_before = forge.bar.cold_hits;
        let gave = match self.way {
            Way::Flat => forge.bar.hit(along, across, force, self.face),
            Way::Edge => forge.bar.hit_edge(along, side, force),
            Way::Horn => forge.bar.bend(along, side, force),
            Way::Punch => forge.bar.punch(along, side, force),
        };
        self.strikes += 1;
        let slice = forge.bar.index(along.clamp(0.0, length)) as usize;
        let heat = forge.bar.t[slice.min(N - 1)];
        let cracked = forge.bar.cold_hits > cold_before;
        if cracked {
            self.say(format!("Too cold ({heat:.0} degrees): the iron cracks instead of giving. Back to the fire."));
        } else if heat > 1290.0 {
            self.say("White hot: the iron is burning away. Pull it out.");
        } else if gave < 0.003 {
            self.say("The iron hardly gives there.");
        }
        events.push(Event::Struck { at, force: force as f32, heat: heat as f32, cracked });
    }

    /// Where a blow aimed at `aim` lands in the stage.
    fn hit_point(&self, forge: &Forge, aim: Vec3) -> Vec3 {
        match self.way {
            Way::Horn => Vec3::new(HORN_X, HORN_TOP + 0.5, aim.z),
            Way::Edge => Vec3::new(aim.x, self.work_height(forge), 0.0),
            _ => Vec3::new(aim.x, self.work_height(forge), aim.z),
        }
    }

    /// How deep the dip would go (cm of the bar under the water) for the pointer.
    fn depth(&self, forge: &Forge, point: Vec3) -> f32 {
        (WATER_Y + 14.0 - point.y).clamp(1.0, forge.bar.length() as f32)
    }

    fn tub(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        self.bar_x = TUB_X;
        if let Some(mut plunge) = self.plunge {
            plunge.elapsed += dt;
            self.plunge = (plunge.elapsed < PLUNGE_SECS).then_some(plunge);
            return;
        }
        if input.pressed {
            let depth = self.depth(forge, input.point);
            let length = forge.bar.length();
            let hottest = forge.bar.hottest();
            let (from, to) = if self.other_side { (-1.0, f64::from(depth)) } else { (length - f64::from(depth), 1e9) };
            forge.bar.quench(from, to);
            self.plunge = Some(Plunge { elapsed: 0.0, depth });
            self.say(if hottest < 735.0 {
                "It was too cold to harden: only the iron cooled."
            } else if hottest > 1040.0 {
                "Dipped far too hot: it may have cracked and warped."
            } else {
                "Hardened. A brief touch of fire to a straw colour takes the brittleness out."
            });
            events.push(Event::Dipped { at: Vec3::new(TUB_X, WATER_Y, 0.0), heat: hottest as f32 });
        }
    }

    fn stone(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        let length = forge.bar.length();
        let base = STONE_X - length as f32 / 2.0;
        self.bar_x = base;
        let along = f64::from(input.point.x - base);
        let held = input.down && along > -4.0 && along < length + 3.0;
        self.wheel += dt * if held { 9.0 } else { 1.2 };
        if held {
            let side = if self.other_side { -1.0 } else { 1.0 };
            if along > length - 1.2 {
                forge.bar.grind_tip(f64::from(input.point.z), f64::from(dt), 1.0);
            } else {
                forge.bar.grind(along, side, f64::from(dt), 1.0);
            }
            let slice = forge.bar.index(along.clamp(0.0, length)) as usize;
            events.push(Event::Grinding { at: Vec3::new(input.point.x, ROLLER_Y + ROLLER_R, 0.0), heat: forge.bar.t[slice.min(N - 1)] as f32 });
        }
    }

    /// Where things are.
    pub fn poses(&self, forge: &Forge) -> Poses {
        use std::f32::consts::{FRAC_PI_2, PI};
        let bar = &forge.bar;
        let length = bar.length() as f32;
        let widest = (0..N).map(|i| bar.width_at(i)).fold(0.0, f64::max) as f32;
        let thickest = (0..N).map(|i| bar.thick_at(i)).fold(0.0, f64::max) as f32;
        let (mut mark, mut chalk, mut punch, mut hammer, mut ripple) = (None, None, None, None, 0.0);
        let mut flip_tongs = false;
        let bar_pose = match self.station {
            Station::Fire => Pose::at(Vec3::new(self.bar_x, BAR_FIRE_Y, (BED_Z.0 + BED_Z.1) / 2.0)),
            Station::Anvil => match self.way {
                Way::Edge => {
                    let turn = Quat::from_rotation_x(if self.other_side { FRAC_PI_2 } else { -FRAC_PI_2 });
                    Pose { at: Vec3::new(self.bar_x, FACE_Y + widest / 2.0, 0.0), turn }
                }
                Way::Horn => Pose::at(Vec3::new(self.bar_x, HORN_TOP, 0.0)),
                _ => Pose::at(Vec3::new(self.bar_x, FACE_Y, 0.0)),
            },
            Station::Tub => {
                let depth = self.depth(forge, self.aim);
                let (sink, dipped) = match self.plunge {
                    Some(p) => {
                        let k = (p.elapsed / PLUNGE_SECS).clamp(0.0, 1.0);
                        ripple = 1.0 - k;
                        (p.depth * (k * PI).sin().powf(0.6), p.depth)
                    }
                    None => (0.0, depth),
                };
                // the end that goes in hangs a little over the water, and sinks `sink` cm when it is dipped
                let hover = 12.0;
                let end_y = if self.plunge.is_some() { WATER_Y - sink } else { WATER_Y + hover };
                mark = Some(f64::from(if self.other_side { dipped } else { length - dipped }));
                flip_tongs = self.other_side;
                if self.other_side {
                    Pose { at: Vec3::new(TUB_X, end_y, 0.0), turn: Quat::from_rotation_z(FRAC_PI_2) }
                } else {
                    Pose { at: Vec3::new(TUB_X, end_y + length, 0.0), turn: Quat::from_rotation_z(-FRAC_PI_2) }
                }
            }
            Station::Stone => {
                let turn = if self.other_side { Quat::from_rotation_x(PI) } else { Quat::IDENTITY };
                let lift = if self.other_side { thickest } else { 0.0 };
                Pose { at: Vec3::new(self.bar_x, ROLLER_Y + ROLLER_R + lift, 0.0), turn }
            }
        };
        if self.station == Station::Anvil {
            let aim = self.swing.map_or(self.aim, |s| s.aim);
            let at = self.hit_point(forge, aim);
            let mut face = self.face;
            let mut tip = at;
            if self.way == Way::Punch {
                punch = Some(Pose::at(at + Vec3::new(0.0, 0.3, 0.0)));
                tip = at + Vec3::new(0.0, 28.0, 0.0);
                face = 0;
            }
            // the hand holds it a little to the right: the haft comes in at an angle, so it is not a stick pointing at the eye
            let yaw = Quat::from_rotation_y(HAMMER_YAW);
            let swing = Quat::from_rotation_x(self.turn);
            let turn = yaw * swing;
            hammer = Some((Pose { at: tip + yaw * (GRIP + swing * (-GRIP)), turn }, face));
            if forge.ghost.length > 0.0 && matches!(self.way, Way::Flat | Way::Punch) {
                chalk = Some(Pose::at(Vec3::new(ANVIL_BASE, FACE_Y + 0.12, 0.0)));
            }
        }
        let tongs = if flip_tongs {
            Pose { at: bar_pose.at + bar_pose.turn * Vec3::new(length, 0.0, 0.0), turn: bar_pose.turn * Quat::from_rotation_y(PI) }
        } else {
            bar_pose
        };
        let in_fire = (self.station == Station::Fire)
            .then(|| ((BED_X.0 - self.bar_x).max(0.0), (BED_X.1 - self.bar_x).min(length)))
            .filter(|(a, b)| b - a > 0.5);
        Poses {
            bar: bar_pose,
            tongs,
            hammer,
            punch,
            mark,
            chalk,
            ring: self.ring(forge),
            wheel: self.wheel,
            bellows: 0.5 + 0.5 * self.pump.sin() * forge.bellows as f32,
            ripple,
            charge: self.charge() as f32,
            in_fire,
        }
    }

    /// The ring that says where the pointer works at this station.
    fn ring(&self, forge: &Forge) -> Option<Ring> {
        let length = forge.bar.length();
        match self.station {
            Station::Anvil => {
                let aim = self.swing.map_or(self.aim, |s| s.aim);
                let (along, _) = self.spot(forge, aim);
                let lift = if self.charging { ((self.charge - 0.25) / 0.75) as f32 } else { 0.0 };
                let (kind, radius) = match self.way {
                    Way::Flat => (RingKind::Flat, 2.3 + 2.6 * lift),
                    Way::Edge => (RingKind::Edge, 2.0 + 2.2 * lift),
                    Way::Horn => (RingKind::Horn, 2.6 + 2.4 * lift),
                    Way::Punch => (RingKind::Punch, 1.5 + 1.4 * lift),
                };
                Some(Ring { at: self.hit_point(forge, aim) + Vec3::new(0.0, 0.3, 0.0), radius, kind, charge: lift, on_bar: along >= -3.0 && along <= length + 3.0, held: self.charging })
            }
            Station::Stone => {
                let base = STONE_X - length as f32 / 2.0;
                let along = f64::from(self.aim.x - base);
                let on_bar = along > -4.0 && along < length + 3.0;
                let thickest = (0..N).map(|i| forge.bar.thick_at(i)).fold(0.0, f64::max) as f32;
                let x = self.aim.x.clamp(base - 4.0, base + length as f32 + 3.0);
                Some(Ring { at: Vec3::new(x, ROLLER_Y + ROLLER_R + thickest + 1.4, 0.0), radius: 3.0, kind: RingKind::Contact, charge: 0.0, on_bar, held: self.down && on_bar })
            }
            Station::Tub => Some(Ring { at: Vec3::new(TUB_X, WATER_Y + 0.3, 0.0), radius: 3.6, kind: RingKind::Dip, charge: 0.0, on_bar: self.plunge.is_none(), held: self.plunge.is_some() }),
            Station::Fire => {
                // the stretch of the bar over the coals; with the bar out of the bed, a broken ring where its end would go in
                let covered = ((BED_X.0 - self.bar_x).max(0.0), (BED_X.1 - self.bar_x).min(length as f32));
                let on_bar = covered.1 - covered.0 > 0.5;
                let (from, to) = if on_bar { covered } else { (0.0, length as f32) };
                let x = self.bar_x + (from + to) / 2.0;
                let radius = ((to - from) / 2.0 + 2.4).clamp(4.5, 13.0);
                Some(Ring { at: Vec3::new(x, BAR_FIRE_Y - 0.9, (BED_Z.0 + BED_Z.1) / 2.0), radius, kind: RingKind::Fire, charge: forge.bellows as f32, on_bar, held: forge.bellows > 0.2 })
            }
        }
    }

    /// The few words the screen shows.
    pub fn hud(&self, forge: &Forge) -> Hud {
        let reading = forge.reading();
        let heat = forge.bar.hottest();
        let word = Forge::heat_word(heat);
        let ghost = &forge.ghost;
        let goal_width = ghost.profile.get(1).map_or(0.0, |p| p.1) * 2.0;
        let mut hud = Hud {
            station: Station::ALL.iter().position(|s| *s == self.station).unwrap_or(0),
            heat: format!("{}{}  {:.0}\u{b0}", word[..1].to_uppercase(), &word[1..], heat),
            degrees: heat,
            grade: format!("{} {:.0}", judge::grade(reading.quality), reading.quality * 100.0),
            measures: vec![
                Measure { name: "Length", now: reading.length, goal: ghost.length, shrinks: false },
                Measure { name: "Width", now: reading.mean_width, goal: goal_width, shrinks: false },
                Measure { name: "Thickness", now: reading.mean_thick, goal: ghost.thick, shrinks: true },
            ],
            state: self.state_words(&reading),
            hint: self.hint(),
            ..Hud::default()
        };
        if self.said_for > 0.0 {
            hud.said = self.said.clone();
        }
        if self.confirm {
            hud.confirm = format!("Finish it as it is?  {} ({:.0})  {:.2} kg", judge::grade(reading.quality), reading.quality * 100.0, reading.weight / 1000.0);
            hud.confirm_detail = if reading.edges[0] + reading.edges[1] < 0.5 {
                "No edge: without one it is a blunt club.   Enter yes   Esc go on".to_string()
            } else {
                "Enter yes   Esc go on".to_string()
            };
        }
        hud
    }

    fn state_words(&self, reading: &Reading) -> String {
        let edge = if reading.edges[0] + reading.edges[1] < 0.3 { "no edge yet".to_string() } else { format!("edge {:.0}%", (reading.edges[0] + reading.edges[1]).min(1.0) * 100.0) };
        let tip = if reading.tip_width < 0.9 { "pointed" } else { "blunt tip" };
        let temper = if reading.firm > 0.5 && reading.brittle > 0.5 {
            "hard and brittle: temper it"
        } else if reading.firm > 0.5 {
            "hardened and tempered"
        } else {
            "soft iron"
        };
        let cracks = if reading.cracks > 0 { format!("  \u{b7}  cracks {}", reading.cracks) } else { String::new() };
        format!("{edge}  \u{b7}  {tip}  \u{b7}  {temper}{cracks}")
    }

    fn tool_words(&self) -> String {
        format!("{} face, {}", FACES[self.face].name, self.way.name())
    }

    /// One line of what to do here.
    fn hint(&self) -> String {
        match self.station {
            Station::Fire => "Move the bar over the coals  \u{b7}  hold the button or Space: bellows  \u{b7}  yellow forges, white burns".to_string(),
            Station::Anvil => format!("{}  \u{b7}  hold to swing, let go to strike  \u{b7}  Q E face  \u{b7}  R way", capitalise(&self.tool_words())),
            Station::Tub => "Move to set the depth  \u{b7}  click to dip  \u{b7}  R the other end  \u{b7}  only red-hot steel hardens".to_string(),
            Station::Stone => "Hold over the bar to grind  \u{b7}  R turns the bar  \u{b7}  near the end it grinds the tip".to_string(),
        }
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().collect::<String>() + chars.as_str())
}
