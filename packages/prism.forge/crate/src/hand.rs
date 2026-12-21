//! The smith's hand: what the pointer and the keys do to the bar at each station, and where everything stands because of it. No screen in here: `Hand::step` takes an `Input`
//! (the pointer already found on the plane of the station, in centimetres of the stage), works the `Forge` of `prism.smithing` and says what happened as `Event`s;
//! `Hand::poses` says where the bar, the tongs, the hammer and the punch are, and `Hand::hud` the few words the screen shows.
use bevy::math::{Mat3, Quat, Vec2, Vec3};
use prism_smithing::Forge;
use prism_smithing::bar::{Bar, Blow, FACES, N, Under};
use prism_smithing::fit::{self, Outcome, Test};
use prism_smithing::judge::{self, Reading};
use prism_smithing::lay::{Laid, Lay, wrap};
use prism_smithing::skill::Skill;
use prism_smithing::wood::{K, Tool, Wood, stroke};

use std::f32::consts::{FRAC_PI_2, PI};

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
    /// The next tool for a hand that places the bar itself: the horn is not a way, it is where the bar lies.
    pub fn next_free(self) -> Way {
        match self {
            Way::Flat => Way::Edge,
            Way::Edge => Way::Punch,
            _ => Way::Flat,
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

/// Where a place of the anvil is on the bar: along it and across it (cm) and how far off it (cm, 0 on it).
#[derive(Clone, Copy, Debug)]
struct Spot {
    along: f64,
    across: f64,
    off: f64,
}

/// What is under a place of the anvil: its face (the bar is drawn on it), its horn (the bar is bent over it) or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Face,
    Horn,
    Air,
}

/// What the grindstone does at the stone: grind the edge, polish the surface with the soft wheel, or cut a spot for a rune with the graver.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StoneMode {
    #[default]
    Edge,
    Polish,
    Engrave,
}

impl StoneMode {
    pub fn next(self) -> StoneMode {
        match self {
            StoneMode::Edge => StoneMode::Polish,
            StoneMode::Polish => StoneMode::Engrave,
            StoneMode::Engrave => StoneMode::Edge,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            StoneMode::Edge => "grinding the edge",
            StoneMode::Polish => "polishing",
            StoneMode::Engrave => "engraving a rune spot",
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
    /// At the haft bench: turn the stick (steps of its sixteen sides).
    pub turn: i32,
    /// At the anvil: turn the bar over to the other side (the punch goes in from the other face).
    pub flip: bool,
    /// At the anvil: roll the bar a quarter turn about its length (+1 towards the edge that is up, -1 the other way): flat to on its edge and back.
    pub roll: i32,
    pub change_way: bool,
    pub enter: bool,
    pub leave: bool,
    /// Throw flux on the bar (at the fire or the anvil), and fold it over on itself (at the anvil).
    pub flux: bool,
    pub fold: bool,
    /// Held at the fire: the bar is held high over the coals, in the warm air (tempering). Pressed at the anvil (`tap`): strike the bar lightly where the pointer is and listen. Pressed at the tub: oil or water.
    pub high: bool,
    pub tap: bool,
    pub oil: bool,
    /// At the anvil: the next tool in the hand (hammer on the flat, on the edge, punch), turn the bar by steps (`rotate`, +1 turns its far end towards the smith) or by an amount (`spin`, radians), slide it
    /// along the anvil (`slide`, cm a second: x along the anvil, y towards the smith), and hold the bar to drag it (`grab`: the bar follows the pointer).
    pub next_tool: bool,
    pub rotate: i32,
    pub spin: f32,
    pub slide: Vec2,
    pub grab: bool,
    /// The test smith puts the bar square on the anvil with its base end here (x, cm).
    pub place: Option<f32>,
    /// At the anvil, a roll key held down (+1 rolls as the roll key does, -1 the other way): kept down, the piece goes on rolling about its length to any angle. `tilt_held`: the far end is
    /// raised (+1) or lowered (-1) while it is held. `level`: the far end comes back down.
    pub roll_held: i32,
    pub tilt_held: i32,
    pub level: bool,
}

/// What happened, for the sound and the sparks: where (stage cm) and how strongly.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Struck { at: Vec3, force: f32, heat: f32, cracked: bool },
    Missed { at: Vec3 },
    Dipped { at: Vec3, heat: f32 },
    Grinding { at: Vec3, heat: f32 },
    Charged,
    /// A stroke of the drawknife or the sandpaper on the stick (stage cm); `torn`: the grain tore.
    Carved { at: Vec3, tool: Tool, torn: bool },
    /// The saw went through the stick.
    Sawn { at: Vec3 },
    /// The head slid onto the haft, or the wedge was driven in.
    Mounted { at: Vec3 },
    Wedged { at: Vec3 },
    /// A blow of the finished piece on the dummy.
    Tried { at: Vec3, outcome: Outcome, deep: f32 },
    /// Flux thrown on the bar: how much of it was hot enough to take it.
    Fluxed { at: Vec3, took: f32 },
    /// The bar was folded over on itself.
    Folded { at: Vec3 },
    /// A blow pressed layers together: how much of the join this blow welded (a share of the bar).
    Welded { at: Vec3, share: f32 },
    /// The bar was tapped lightly and listened to: how sound it rang (0 dull to 1 clear) and how sure the ear is.
    Tapped { at: Vec3, ring: f32, sure: f32 },
    /// The bar was dipped in oil (with the heat it had).
    Oiled { at: Vec3, heat: f32 },
    /// The graver cut a spot for a rune.
    Engraved { at: Vec3 },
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
    /// How far a blow may land from the middle of the ring (cm): the hand's wobble at this charge, 0 where it does not count.
    pub scatter: f32,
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
    /// At the benches: the stick (its hand end at the origin, angle 0 up), the head on it (its pose and the scale the game draws it with), the tool in the hand, the wedge and the dummy.
    pub haft: Option<Pose>,
    pub head: Option<(Pose, Vec3)>,
    pub tool: Option<(Pose, Tool)>,
    pub wedge: Option<Pose>,
    pub dummy: Option<Pose>,
    /// The bar is laid by the hand at the anvil: it is drawn as it is (the curl lifts it where it bows, no end taken level) and the tongs follow the roll of the wrist.
    pub laid: bool,
    /// How the bar is turned about its length now (radians), for the tongs.
    pub roll: f32,
    /// How far the tongs' handles are turned back from the bar's roll (radians): the tongs mesh is drawn with it.
    pub tongs_roll: f32,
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
    /// How steady the hand is on the ring, 0 to 100 (it only helps: level, Strength and Dexterity).
    pub steady: f64,
    /// The heat under which the iron is cold for a blow, degrees (the smith's level lowers it a little).
    pub cold_line: f64,
    /// The coldest part of the bar, degrees.
    pub coldest: f64,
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
/// How long one blow of the finished piece on the dummy lasts.
pub const BLOW_SECS: f32 = 0.7;
const RECOVER_SECS: f32 = 0.25;
const PLUNGE_SECS: f32 = 1.7;
/// How long a blade can be and still be seen whole at the anvil and the stone (cm).
const LONG_BLADE: f32 = 54.0;
const HOVER_TURN: f32 = 0.25;
const M_MID: usize = prism_smithing::M / 2;
const RAISED_TURN: f32 = 1.85;
/// From the hammer's face to the hand that holds it, at rest on the work.
const GRIP: Vec3 = Vec3::new(0.0, 6.8, 43.0);
/// How far the hammer is turned about the upright (radians): the haft goes towards the player and to the right.
const HAMMER_YAW: f32 = 2.24;
/// The top of the horn where the bar lies on it, and where its tip ends.
pub const HORN_TOP: f32 = 76.0;
pub const HORN_END: f32 = ANVIL_X + 77.0;
/// How far one press of the key turns the bar (radians), how fast the arrows slide it (cm a second) and how long turning it over takes.
pub const ROTATE_STEP: f32 = 0.131;
pub const SLIDE_SPEED: f32 = 22.0;
pub const FLIP_SECS: f32 = 0.35;
/// How fast a held roll key turns the piece about its length and how fast a held tilt key raises its end (radians a second), how long a roll key is held before it goes on turning, and how far the far
/// end can be raised (a piece stands on its end near a quarter turn).
pub const ROLL_RATE: f32 = 1.9;
pub const TILT_RATE: f32 = 1.2;
pub const ROLL_HOLD: f32 = 0.28;
pub const PITCH_MAX: f32 = 1.5;
/// Where the bar's base end waits on the anvil: a little in from the left edge of the face.
pub const ANVIL_BASE: f32 = FACE_X.0 + 3.0;

/// The lowest point of the bar and its height over the anvil: the pose lifts the piece by it.
fn lift_of(laid: &Laid) -> f32 {
    laid.lift as f32
}

/// The steps of the mounting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Step {
    /// The head goes onto the haft.
    #[default]
    Slide,
    /// The wedge is driven in.
    Wedge,
    /// The piece is tried on the dummy.
    Test,
}

/// The hand at work.
#[derive(Clone, Debug)]
pub struct Hand {
    pub open: bool,
    pub station: Station,
    pub face: usize,
    pub way: Way,
    pub other_side: bool,
    /// The tub holds oil instead of water; what the stone does; the player has a graver (the enchanter's tool).
    pub oil: bool,
    pub stone_mode: StoneMode,
    pub graver: bool,
    /// A job that is not a piece (the case-hardening box, the crucible) writes its own line of state and keys here; the HUD shows them in place of the bar's.
    pub job_state: String,
    pub job_hint: String,
    pub confirm: bool,
    /// Set when the player has agreed to finish; the game makes the weapon.
    pub finish: bool,
    /// Set when the player goes to the haft bench or the mounting with no wood on it: the game lays the smith's billet there (or says why it cannot).
    pub wants_billet: bool,
    pub level: i32,
    pub strikes: u32,
    /// The hand of the smith: level, Strength, Dexterity. It only helps.
    pub skill: Skill,
    /// What the hammer in the bag adds to the blow (1 for the plain one).
    pub hammer_force: f64,
    /// What a chisel adds to the fineness of the cuts of the knife (0 without one).
    pub chisel: f64,
    /// The stick on the haft bench (and mounting), the tool in the hand, which side of it is up (of its sixteen) and the length it began with.
    pub wood: Option<Wood>,
    pub wood_start: f64,
    pub tool: Tool,
    pub side: usize,
    /// How the mounting goes: the step, how far the head has slid on (0 to 1, None before), the tests so far.
    pub step: Step,
    pub slide: Option<f32>,
    pub test: Test,
    pub gashes: Vec<f32>,
    /// The head flew off, and how long ago; the haft broke.
    pub head_off: Option<f32>,
    pub haft_broke: bool,
    /// A piece being mended: the volume of the bar when the work began.
    pub mending: Option<f64>,
    /// The head is the kind that takes a haft through an eye, or a tang, as the piece is read now.
    pub needs_haft: bool,
    /// The length the haft should have, cm (0: free).
    pub haft_goal: f64,
    last_cut: Option<f64>,
    blow_clock: Option<f32>,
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
    /// How the bar lies on the anvil: where its base end is (x along the anvil, z towards the smith, cm) and how it is turned about the upright (radians, positive swings its far end towards the
    /// smith). The goal is what the blows are worked from; what is drawn follows it (`bar_z`, `yaw`).
    pub anvil_x: f32,
    pub anvil_z: f32,
    pub yaw_goal: f32,
    bar_z: f32,
    fire_z: f32,
    yaw: f32,
    /// Where on the bar the pointer held it (cm from the base end) when it was grabbed, and the pointer's offset from its base end then.
    grab: Option<Vec2>,
    /// The bar lies mostly on an edge (rolled towards a quarter turn about its length): the hammer works the width as the height, and the thickness spreads. Flat is the other way. Worked out from `roll`.
    pub rolled: bool,
    /// How the bar is turned about its length (radians: 0 flat with its face up, -pi/2 on the edge that is the high side of its plan, pi flat the other way up: any angle between) and how far its far
    /// end is raised. What the blows work is these; what is drawn follows them (`roll_shown`, `pitch_shown`).
    pub roll: f32,
    pub pitch: f32,
    roll_shown: f32,
    pitch_shown: f32,
    roll_hold: f32,
    roll_free: bool,
    /// What the stone says about the work under it (the bevel, the edge, the warmth), for the HUD while grinding.
    pub grind_note: String,
    grind_say: f32,
}

impl Default for Hand {
    fn default() -> Self {
        Hand {
            open: false,
            station: Station::Fire,
            face: 0,
            way: Way::Flat,
            other_side: false,
            oil: false,
            stone_mode: StoneMode::Edge,
            graver: false,
            job_state: String::new(),
            job_hint: String::new(),
            confirm: false,
            finish: false,
            wants_billet: false,
            level: 0,
            strikes: 0,
            skill: Skill::default(),
            hammer_force: 1.0,
            chisel: 0.0,
            wood: None,
            wood_start: 0.0,
            tool: Tool::Knife,
            side: 0,
            step: Step::Slide,
            slide: None,
            test: Test::default(),
            gashes: Vec::new(),
            head_off: None,
            haft_broke: false,
            mending: None,
            needs_haft: false,
            haft_goal: 0.0,
            last_cut: None,
            blow_clock: None,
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
            anvil_x: ANVIL_BASE,
            anvil_z: 0.0,
            yaw_goal: 0.0,
            bar_z: 0.0,
            fire_z: (BED_Z.0 + BED_Z.1) / 2.0,
            yaw: 0.0,
            grab: None,
            rolled: false,
            roll: 0.0,
            pitch: 0.0,
            roll_shown: 0.0,
            pitch_shown: 0.0,
            roll_hold: 0.0,
            roll_free: false,
            grind_note: String::new(),
            grind_say: 0.0,
        }
    }
}

macro_rules! say {
    ($hand:expr, $text:expr) => {{
        $hand.said = $text.into();
        $hand.said_for = 4.0;
    }};
}

fn wrap32(a: f32) -> f32 {
    wrap(f64::from(a)) as f32
}

fn smooth_to(now: f32, goal: f32, rate: f32, dt: f32) -> f32 {
    now + (goal - now) * (1.0 - (-rate * dt).exp())
}

impl Hand {
    /// A hand at the start of a piece of work.
    pub fn start(level: i32) -> Hand {
        Hand::with_skill(Skill::new(f64::from(level), 1.0, 1.0))
    }

    /// A hand with this skill at the start of a piece of work.
    pub fn with_skill(skill: Skill) -> Hand {
        let mut hand = Hand { open: true, level: skill.level as i32, skill, ..Hand::default() };
        hand.say("Heat the bar first: it is cold.");
        hand
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.said = text.into();
        self.said_for = 4.0;
    }

    /// What the iron said last and how long it still stays on screen (4 s right after it was said: a repeated line starts over).
    pub fn last_said(&self) -> (&str, f64) {
        (&self.said, self.said_for)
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

    /// How much of the workshop the camera shows at this station (half of the height, cm): the mounting shows a long blade whole.
    pub fn zoom(&self, forge: &Forge) -> f32 {
        let base = zoom_cm(self.station);
        if matches!(self.station, Station::Fire | Station::Anvil | Station::Stone) {
            // a blade up to a good arm's length is seen whole; a longer one is seen a stretch at a time (the camera follows the blow), so that it is not a thread next to the anvil
            let seen = if self.station == Station::Fire { forge.bar.length() as f32 } else { (forge.bar.length() as f32).min(LONG_BLADE) };
            // a short piece is seen close, so that what the hammer and the stone do to it can be seen
            let close = match self.station {
                Station::Anvil => 15.0,
                Station::Stone => 12.0,
                _ => base,
            };
            return close.max((seen + 10.0) * 0.28);
        }
        if self.station == Station::Tub {
            // the bar hangs from the tongs over the water: the whole of it, the tongs and the tub are in view, the longer the bar the further the camera stands
            return base.max((forge.bar.length() as f32 + 40.0) * 0.44);
        }
        if self.station != Station::Mount {
            return base;
        }
        let (Some(wood), Some(fit)) = (self.wood.as_ref(), self.fit(forge)) else { return base };
        let beyond = if fit.eyed { 0.0 } else { (forge.bar.length() as f32 - fit.depth as f32).max(0.0) };
        base.max((wood.length as f32 + beyond + 2.0 * DUMMY_R + 6.0) * 0.34)
    }

    /// Where the camera looks at this station (a long bar on the anvil is followed to its middle).
    pub fn look(&self, forge: &Forge) -> Vec3 {
        let base = look_at(self.station);
        let length = forge.bar.length() as f32;
        if self.station == Station::Tub {
            return Vec3::new(base.x, WATER_Y + (length + 37.0) / 2.0 - 4.0, base.z);
        }
        if matches!(self.station, Station::Anvil | Station::Stone) {
            let start = if self.station == Station::Anvil { self.bar_x } else { self.bar_x };
            if length > LONG_BLADE {
                // the camera follows the pointer along the bar, and keeps the end it is working in view
                let half = self.zoom(forge) * 1.6;
                let x = self.aim.x.clamp(start + half - 14.0, start + length - half + 14.0);
                return Vec3::new(x, base.y, base.z);
            }
            if self.station == Station::Anvil {
                // the middle of the bar as it lies, turned or not
                let (mid, _) = self.to_stage(f64::from(length) / 2.0, 0.0);
                return Vec3::new(base.x.max(mid - 6.0), base.y, base.z);
            }
        }
        base
    }

    /// The plane the pointer is read on.
    pub fn plane(&self, forge: &Forge) -> Plane {
        match self.station {
            Station::Fire => Plane::Level(BAR_FIRE_Y + 1.0),
            Station::Anvil => Plane::Level(self.work_height(forge)),
            Station::Tub => Plane::Upright(0.0),
            Station::Stone => Plane::Level(ROLLER_Y + ROLLER_R + 1.0),
            Station::Haft => Plane::Level(BENCH_TOP + 5.5),
            Station::Mount => Plane::Level(BENCH_TOP + 4.0),
        }
    }

    /// How the bar is laid on the anvil as the hand has it now (what the blows are worked from), and as it is drawn.
    pub(crate) fn lay(&self) -> Lay {
        Lay { roll: f64::from(self.roll), pitch: f64::from(self.pitch) }
    }

    fn lay_shown(&self) -> Lay {
        Lay { roll: f64::from(self.roll_shown), pitch: f64::from(self.pitch_shown) }
    }

    /// How the bar lies on the anvil with this lay, and which of its slices are over the face (what hangs past the edge or over the horn rests on nothing).
    pub(crate) fn laid_with(&self, bar: &Bar, lay: Lay) -> (Laid, Vec<bool>) {
        bar.laid_where(lay, &|x, z| {
            let (px, pz) = self.to_stage(x, z);
            Self::region_at(px, pz) == Region::Face
        })
    }

    /// How high the bar's top is over the face while it lies the way the hand has it (a curled bar stands over the anvil by its curl, one on its edge by its width).
    fn work_height(&self, forge: &Forge) -> f32 {
        let bar = &forge.bar;
        match self.way {
            Way::Edge | Way::Punch => FACE_Y + (0..N).map(|i| bar.width_at(i)).fold(0.0, f64::max) as f32,
            Way::Horn => HORN_TOP + 1.0,
            _ => FACE_Y + self.laid_with(bar, self.lay()).0.top.iter().cloned().fold(0.0, f64::max) as f32,
        }
    }

    /// A place of the stage in the frame of the bar's plan (x along its base axis, z across it), cm.
    fn to_local(&self, point: Vec3) -> (f64, f64) {
        let (c, s) = (f64::from(self.yaw_goal.cos()), f64::from(self.yaw_goal.sin()));
        let (vx, vz) = (f64::from(point.x - self.anvil_x), f64::from(point.z - self.anvil_z));
        (vx * c + vz * s, -vx * s + vz * c)
    }

    /// A place of the bar's plan (x along, z across, cm) in the stage as the bar lies now.
    fn to_stage(&self, x: f64, z: f64) -> (f32, f32) {
        let (c, s) = (f64::from(self.yaw_goal.cos()), f64::from(self.yaw_goal.sin()));
        (self.anvil_x + (x * c - z * s) as f32, self.anvil_z + (x * s + z * c) as f32)
    }

    /// The bar is on its edge on the anvil: rolled towards it, or set that way for the edge tool or the punch.
    fn standing(&self) -> bool {
        self.rolled || matches!(self.way, Way::Edge | Way::Punch)
    }

    /// The angle the bar is drawn turned about its length now (radians): 0 flat, a quarter turn on its edge, any angle between, and on the way to the one the hand wants while it rolls.
    pub fn roll_angle(&self) -> f32 {
        self.roll_shown
    }

    /// How far the far end is drawn raised now (radians).
    pub fn pitch_angle(&self) -> f32 {
        self.pitch_shown
    }

    /// The bar is turning over or rolling now: the hammer waits for it to lie still.
    pub fn rolling(&self) -> bool {
        wrap(f64::from(self.roll - self.roll_shown)).abs() > 0.012 || (self.pitch - self.pitch_shown).abs() > 0.012
    }

    /// The pointer's place on the bar at the anvil: along it and across it (cm), and how far off the bar it is (0 on it).
    fn locate(&self, forge: &Forge, point: Vec3) -> Spot {
        let bar = &forge.bar;
        let length = bar.length();
        if self.way == Way::Horn {
            // the test smith's horn work: the bar is laid so that the spot is over the horn
            let along = f64::from(((point.x - FACE_X.0) / (FACE_X.1 - FACE_X.0)).clamp(0.0, 1.0)) * length;
            return Spot { along, across: f64::from(point.z), off: 0.0 };
        }
        let (lx, lz) = self.to_local(point);
        if matches!(self.way, Way::Edge | Way::Punch) {
            let slice = (bar.index(lx.clamp(0.0, length)) as usize).min(N - 1);
            let beyond = (-lx).max(lx - length).max(0.0);
            // on its edge the bar's footprint on the anvil is as wide as it is thick, on the side the pose puts it
            let h = bar.thick_at(slice);
            let centre = if self.other_side { h / 2.0 } else { -h / 2.0 };
            let off = ((lz - centre).abs() - h / 2.0).max(0.0);
            return Spot { along: lx, across: 0.0, off: off.hypot(beyond) };
        }
        let laid = self.laid_with(bar, self.lay()).0;
        if self.pitch.abs() > 1.25 {
            // standing on its end: the footprint is the section of the end it stands on
            let up_end = if self.pitch > 0.0 { 0 } else { N };
            let (cx, cz) = (laid.x[up_end], laid.z[up_end]);
            let off = (lx - cx).hypot(lz - cz) - bar.width_at(N / 2).max(bar.thick_at(N / 2)) / 2.0;
            return Spot { along: if self.pitch > 0.0 { length } else { 0.0 }, across: 0.0, off: off.max(0.0) };
        }
        // the slice whose footprint (what it covers on the anvil, as it lies) is nearest the pointer
        let (mut best, mut best_d, mut frac) = (0usize, f64::MAX, 0.5);
        for i in 0..N {
            let (x0, x1) = (laid.x[i].min(laid.x[i + 1]), laid.x[i].max(laid.x[i + 1]));
            let (z0, z1) = laid.side[i];
            let (dx, dz) = ((x0 - lx).max(lx - x1).max(0.0), (z0 - lz).max(lz - z1).max(0.0));
            let d = dx.hypot(dz);
            if d < best_d - 1e-9 {
                best = i;
                best_d = d;
                frac = if x1 - x0 > 1e-9 { ((lx - laid.x[i]) / (laid.x[i + 1] - laid.x[i])).clamp(0.0, 1.0) } else { 0.5 };
            }
        }
        let beyond = (laid.x[0] - lx).max(lx - laid.x[N]).max(0.0) * 0.0;
        let along = bar.at(best as f64 + frac);
        let (c, s) = (f64::from(self.roll).cos(), f64::from(self.roll).sin());
        let centre = (laid.z[best] + laid.z[best + 1]) / 2.0 + bar.thick_at(best) * s / 2.0;
        let across = if c.abs() > 0.3 { (lz - centre) / c } else { 0.0 };
        Spot { along, across, off: best_d.hypot(beyond) }
    }

    /// The bar held at the fire is over the bed of coals across it too (not held in front of it or behind it).
    fn over_bed(&self) -> bool {
        self.fire_z > BED_Z.0 - 4.0 && self.fire_z < BED_Z.1 + 4.0
    }

    /// What is under a place of the anvil.
    fn region_at(x: f32, z: f32) -> Region {
        if x >= FACE_X.0 && x <= FACE_X.1 && z.abs() <= FACE_HALF_WIDTH {
            return Region::Face;
        }
        // the horn is a cone from the face out to its tip
        let out = x - FACE_X.1;
        if out > 0.0 && out < HORN_END - FACE_X.1 && z.abs() <= 8.2 - out * (6.6 / 42.0) {
            return Region::Horn;
        }
        Region::Air
    }

    /// Where the bar's base end is at the anvil for this pointer (the test smith's horn work).
    fn anvil_base(&self, forge: &Forge, point: Vec3) -> f32 {
        HORN_X - self.locate(forge, point).along as f32
    }

    /// The bar on the anvil is placed by the hand: turned about the part under the pointer, slid along the anvil and across it, dragged with the pointer, turned over. On the horn (the test smith's way)
    /// it is laid where the blow is to fall. What is drawn follows what is meant.
    fn arrange(&mut self, dt: f32, input: &Input, forge: &mut Forge) {
        self.orient(dt, input);
        let length = forge.bar.length();
        if let Some(x) = input.place {
            self.anvil_x = x;
            self.anvil_z = 0.0;
            self.yaw_goal = 0.0;
        }
        if self.way == Way::Horn {
            self.anvil_x = self.anvil_base(forge, input.point);
            self.anvil_z = 0.0;
            self.yaw_goal = 0.0;
        } else if !self.charging && self.swing.is_none() {
            let spin = input.rotate as f32 * ROTATE_STEP + input.spin;
            if spin != 0.0 {
                // about the part of the bar under the pointer, or its middle when the pointer is not on it
                let (lx, _) = self.to_local(input.point);
                let s = if lx > -4.0 && lx < f64::from(length) + 4.0 { lx.clamp(0.0, f64::from(length)) } else { f64::from(length) / 2.0 };
                let i = (forge.bar.index(s) as usize).min(N - 1);
                let (ax, ay, _) = forge.bar.axis()[i];
                let (px, pz) = self.to_stage(ax, ay);
                self.yaw_goal += spin;
                let (c, sn) = (f64::from(self.yaw_goal.cos()), f64::from(self.yaw_goal.sin()));
                self.anvil_x = px - (ax * c - ay * sn) as f32;
                self.anvil_z = pz - (ax * sn + ay * c) as f32;
            }
            self.anvil_x += input.slide.x * dt * SLIDE_SPEED;
            self.anvil_z += input.slide.y * dt * SLIDE_SPEED;
            if input.grab {
                match self.grab {
                    None => self.grab = Some(Vec2::new(input.point.x - self.anvil_x, input.point.z - self.anvil_z)),
                    Some(g) => {
                        self.anvil_x = input.point.x - g.x;
                        self.anvil_z = input.point.z - g.y;
                    }
                }
            } else {
                self.grab = None;
            }
            // the bar stays within reach of the anvil: some of it over the face or the horn
            self.anvil_x = self.anvil_x.clamp(FACE_X.0 - length as f32 * 0.8, HORN_END);
            self.anvil_z = self.anvil_z.clamp(-26.0, 26.0);
        }
        self.bar_x = smooth_to(self.bar_x, self.anvil_x, 20.0, dt);
        self.bar_z = smooth_to(self.bar_z, self.anvil_z, 20.0, dt);
        self.yaw = smooth_to(self.yaw, self.yaw_goal, 16.0, dt);
    }

    /// The hand turns the piece about its length and tips it: a tap of a roll key turns it a quarter (flat to the edge that is up, on to the other face, and so round; the other key the other way),
    /// the key held goes on turning it to any angle, `flip` turns it a half turn, the tilt keys raise or lower its far end, `level` brings the far end down. What is drawn follows what is meant.
    fn orient(&mut self, dt: f32, input: &Input) {
        if self.way != Way::Flat {
            // the edge tool, the punch and the horn lay the bar their own way
            self.roll = 0.0;
            self.pitch = 0.0;
            self.roll_shown = 0.0;
            self.pitch_shown = 0.0;
            self.roll_hold = 0.0;
            self.rolled = false;
            return;
        }
        if !self.charging && self.swing.is_none() {
            let before = self.roll;
            if input.roll != 0 {
                self.quarter(input.roll);
            }
            if input.roll_held != 0 {
                self.roll_hold += dt;
                if self.roll_hold > ROLL_HOLD {
                    self.roll_free = true;
                    self.roll = wrap32(self.roll - input.roll_held as f32 * ROLL_RATE * dt);
                }
            } else {
                self.roll_hold = 0.0;
                self.roll_free = false;
            }
            if input.flip {
                self.roll = wrap32(self.roll + PI);
                let edge = self.roll.sin().abs() > 0.7;
                self.say(if edge { "Turned over: the other edge is up." } else { "Turned over: the other face is up. A bar curls away from the hammer, so turn it to calm it." });
            }
            if input.tilt_held != 0 {
                self.pitch = (self.pitch + input.tilt_held as f32 * TILT_RATE * dt).clamp(-PITCH_MAX, PITCH_MAX);
            }
            if input.level && self.pitch != 0.0 {
                self.pitch = 0.0;
                self.say("The far end is brought down: the bar lies along the anvil again.");
            }
            if self.roll != before {
                self.rolled = self.roll.sin().abs() > 0.7;
            }
        }
        let diff = wrap32(self.roll - self.roll_shown);
        self.roll_shown = if diff.abs() < 0.004 { self.roll } else { wrap32(self.roll_shown + diff * (1.0 - (-14.0 * dt).exp())) };
        self.pitch_shown = if (self.pitch - self.pitch_shown).abs() < 0.004 { self.pitch } else { smooth_to(self.pitch_shown, self.pitch, 14.0, dt) };
        self.rolled = self.roll.sin().abs() > 0.7;
    }

    /// A quarter turn of the bar about its length: forward turns the edge that is up away (flat to on its edge, on edge to the other face), back the other way. From an angle between, to the next quarter.
    fn quarter(&mut self, dir: i32) {
        let k = self.roll / FRAC_PI_2;
        let near = k.round();
        let n = match (dir > 0, (k - near).abs() < 0.03) {
            (true, true) => near - 1.0,
            (true, false) => k.floor(),
            (false, true) => near + 1.0,
            (false, false) => k.ceil(),
        };
        self.roll = wrap32(n * FRAC_PI_2);
        self.rolled = self.roll.sin().abs() > 0.7;
        self.say(if self.rolled {
            "On its edge: the same hammer now narrows the bar and thickens it where it falls (the width comes down, the thickness grows). Roll it flat to spread and thin it."
        } else if self.roll.cos() > 0.7 {
            "Lying flat: the hammer spreads the bar wider and draws it thinner where it falls. Roll it onto its edge to narrow and thicken it."
        } else {
            "Lying flat, the other face up: the hammer spreads it and draws it thinner; a bar curls away from the hammer, so this face calms the curl the first one made."
        });
    }

    /// The bar lies flat, face up, along the anvil.
    fn reset_lay(&mut self) {
        self.rolled = false;
        self.roll = 0.0;
        self.pitch = 0.0;
        self.roll_shown = 0.0;
        self.pitch_shown = 0.0;
        self.roll_hold = 0.0;
        self.roll_free = false;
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
                if matches!(station, Station::Haft | Station::Mount) && self.wood.is_none() {
                    self.wants_billet = true;
                }
                if station == Station::Anvil && self.way != Way::Horn {
                    // the bar comes out of the fire and is laid along the middle of the face, straight
                    let mid = (FACE_X.0 + FACE_X.1) / 2.0;
                    self.anvil_x = (mid - forge.bar.length() as f32 / 2.0).clamp(ANVIL_BASE, mid);
                    self.anvil_z = 0.0;
                    self.yaw_goal = 0.0;
                    self.yaw = 0.0;
                    self.bar_z = 0.0;
                }
                // the bar always comes to the anvil lying flat, and goes on lying flat anywhere else
                self.reset_lay();
                self.bar_x = match station {
                    Station::Fire => input.point.x,
                    Station::Anvil => self.anvil_x,
                    Station::Tub => TUB_X,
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
                    self.reset_lay();
                    // the test smith's way of working: the bar lies square on the anvil where it began
                    self.anvil_x = ANVIL_BASE;
                    self.anvil_z = 0.0;
                    self.yaw_goal = 0.0;
                }
                Station::Haft => self.tool = self.tool.next(),
                Station::Mount => {
                    if self.slide.is_some() {
                        self.step = if self.step == Step::Test { Step::Wedge } else { Step::Test };
                    }
                }
                _ => self.other_side = !self.other_side,
            }
        }
        if input.next_tool && self.station == Station::Anvil {
            self.way = self.way.next_free();
            self.other_side = false;
            self.reset_lay();
            self.say(match self.way {
                Way::Edge => "The bar stands on its edge: the hammer narrows it and thickens it. Strike on its thin side.",
                Way::Punch => "The punch: sink a dent from each side with the bar flat, then it opens into an eye.",
                _ => "The bar lies flat: the hammer draws it thinner and longer.",
            });
        }
        if input.flip && self.station == Station::Anvil && self.way != Way::Flat {
            self.other_side = !self.other_side;
        }
        if input.flip && self.station == Station::Stone {
            self.stone_mode = self.stone_mode.next();
            self.say(match self.stone_mode {
                StoneMode::Edge => "The stone grinds the edge.",
                StoneMode::Polish => "The soft wheel polishes the piece bright: no metal is taken. A hammer blow undoes it.",
                StoneMode::Engrave => {
                    if self.graver { "The graver cuts a small flat for a rune: hold it on the spot. It skates off hard steel." } else { "Engraving needs a graver (the enchanter's tool): you have none." }
                }
            });
        }
        if input.oil && self.station == Station::Tub {
            self.oil = !self.oil;
            self.say(if self.oil { "The tub holds oil: gentler on steel. Polished, at the heat of blue, it takes a blue skin that keeps the rust off." } else { "The tub holds water again." });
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

        // the fire: the part of the bar over the coals (the bar follows the pointer where it likes; it heats only over the bed)
        let fire = if self.station == Station::Fire {
            let x0 = (point.x - length as f32 / 2.0).clamp(FIRE_X - 110.0, FIRE_X + 80.0);
            self.bar_x = smooth_to(self.bar_x, x0, 16.0, dtf);
            self.fire_z = smooth_to(self.fire_z, point.z.clamp(-46.0, 40.0), 16.0, dtf);
            let (a, b) = (BED_X.0 - self.bar_x, BED_X.1 - self.bar_x);
            let (a, b) = (f64::from(a.max(0.0)), f64::from(b.min(length as f32)));
            (b - a > 0.5 && self.over_bed()).then_some((a, b))
        } else {
            None
        };
        let blowing = self.station == Station::Fire && (input.down || input.bellows);
        forge.bar.tolerance = self.skill.tolerance();
        let high = self.station == Station::Fire && input.high;
        if high && !forge.tempering {
            self.say("Held high over the coals: the iron takes a low heat. Watch it go straw, bronze, blue, and dip it to stop.");
        }
        forge.tempering = high;
        forge.step(dt, fire, blowing);
        if input.flux && matches!(self.station, Station::Fire | Station::Anvil) {
            let took = forge.bar.add_flux(0.0, length);
            let at = Vec3::new(self.bar_x + length as f32 / 2.0, if self.station == Station::Fire { BAR_FIRE_Y + 1.0 } else { FACE_Y + 2.0 }, 0.0);
            events.push(Event::Fluxed { at, took: took as f32 });
            self.say(if took < 0.05 {
                "The flux falls off: the iron is not hot enough yet. Heat it to at least a dull red."
            } else if took < 0.9 {
                "Flux only on the hot part: heat the whole bar, then throw it again."
            } else {
                "Fluxed: the borax runs over the iron and keeps the scale off. Weld it yellow-white, before it burns off."
            });
        }
        if input.fold && self.station == Station::Anvil {
            match forge.bar.fold() {
                Ok(()) => {
                    self.bar_x = ANVIL_BASE;
                    events.push(Event::Folded { at: Vec3::new(ANVIL_BASE + forge.bar.length() as f32 / 2.0, FACE_Y + 1.0, 0.0) });
                    let note = if forge.bar.folds > prism_smithing::bar::SWEET_FOLDS { " Past the sixth fold the carbon burns out: this one cost 5% of the iron and some of its hardness." } else { "" };
                    self.say(format!("Fold {}: {} layers lie together, not welded yet. Flux it, heat it yellow-white and strike it all along, lightly, from the middle out.{note}", forge.bar.folds, forge.bar.layers));
                }
                Err(why) => self.say(why),
            }
        }
        if input.tap && self.station == Station::Anvil {
            let along = self.locate(forge, input.point).along.clamp(0.0, f64::from(length));
            let at = Vec3::new(input.point.x, FACE_Y + 2.0, input.point.z);
            if forge.bar.hottest() > 450.0 {
                self.say("Too hot to hear the ring: let it cool, then tap it.");
            } else {
                let (ring, sure) = forge.bar.tap(along, self.skill.sense);
                events.push(Event::Tapped { at, ring: ring as f32, sure: sure as f32 });
                let words = if ring > 0.8 { "A clear ring." } else if ring > 0.55 { "A little dull there." } else { "A dull thud: it is not sound in there." };
                self.say(format!("{words}{}", if sure < 0.6 { " (You cannot be quite sure of your ear.)" } else { "" }));
            }
        }
        let shape = forge.reading().shape;
        self.needs_haft = shape.eyed() || matches!(shape, prism_smithing::judge::Shape::Spear | prism_smithing::judge::Shape::Blade);

        match self.station {
            Station::Anvil => self.anvil(dtf, input, forge, events),
            Station::Tub => self.tub(dtf, input, forge, events),
            Station::Stone => self.stone(dtf, input, forge, events),
            Station::Haft => self.haft(input, events),
            Station::Mount => self.mount(dtf, input, forge, events),
            Station::Fire => {}
        }
    }

    fn anvil(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        self.arrange(dt, input, forge);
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
        if input.down && input.pressed && !input.grab && self.grab.is_none() && !self.rolling() {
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
            let force = self.skill.blow(self.charge, self.hammer_force);
            let aim = self.scattered(input.point, self.charge);
            self.charge = 0.0;
            self.swing = Some(Swing { from: self.turn, elapsed: 0.0, aim, force });
        }
    }

    fn strike(&mut self, aim: Vec3, force: f64, forge: &mut Forge, events: &mut Vec<Event>) {
        let length = forge.bar.length();
        let spot = self.locate(forge, aim);
        let at = self.hit_point(forge, aim);
        let region = if self.way == Way::Horn { Region::Horn } else { Self::region_at(aim.x, aim.z) };
        let tol = if self.standing() { 1.8 } else { 2.0 };
        if spot.off > tol || spot.along < -1.5 || spot.along > length + 1.5 {
            self.say(if region == Region::Air { "The hammer falls in the air beside the bar." } else { "The hammer hits the anvil beside the bar." });
            events.push(Event::Missed { at });
            return;
        }
        let along = spot.along;
        let side = if matches!(self.way, Way::Edge | Way::Punch) {
            if self.other_side { -1.0 } else { 1.0 }
        } else if spot.across > 0.0 {
            1.0
        } else {
            -1.0
        };
        let cold_before = forge.bar.cold_hits;
        let welded_before = forge.bar.welded();
        let mut held = true;
        let gave = match (self.way, region) {
            // over the horn there is nothing flat under the bar: the blow bends it away from the hammer
            (Way::Horn, _) | (Way::Edge, Region::Horn) => forge.bar.bend(along, side, force),
            (Way::Flat, Region::Horn) => forge.bar.bend_laid(along, side, force, f64::from(self.roll)),
            (Way::Flat, _) => {
                let blow = Blow { s: along, y: spot.across, force, face: self.face, angle: f64::from(self.yaw_goal), under: Under::Anvil };
                if self.roll.sin().abs() > 0.5 {
                    // on its edge the same hammer squeezes the width and thickens the bar
                    let slice = forge.bar.index(along.clamp(0.0, f64::from(length))) as usize;
                    if forge.bar.edge_firm(slice.min(N - 1)) < 0.3 {
                        self.say("Too thin for its height to stand on its edge: it hardly gives, it only wants to bend. Roll it flat.");
                    }
                }
                let lay = self.lay();
                let did = forge.bar.hit_laid(blow, lay, &|x, z| {
                    let (px, pz) = self.to_stage(x, z);
                    Self::region_at(px, pz) == Region::Face
                });
                if !did.supported {
                    self.say("Nothing of the bar touches the anvil: it only rocks under the hammer.");
                    held = true;
                } else if !did.held && did.bent > 0.004 {
                    self.say("The bar does not touch the anvil there: the blow bends it towards the anvil and does not draw it. Strike the outside of a bend to straighten it.");
                    held = true;
                } else if !did.held && did.bent < -0.004 {
                    self.say("It hangs past what touches the anvil: the blow bends it down and does not draw it.");
                    held = true;
                } else {
                    held = did.held;
                }
                did.drawn
            }
            (Way::Edge, Region::Face) => forge.bar.hit_edge(along, side, force),
            (Way::Punch, Region::Face) => forge.bar.punch(along, side, force),
            (Way::Edge, Region::Air) => {
                self.say("Nothing under the bar there: it only rocks on its edge.");
                0.0
            }
            (Way::Punch, _) => {
                self.say("The punch needs the face of the anvil under the bar.");
                0.0
            }
        };
        if !held {
            self.say("It hangs over the edge of the anvil there: the blow bends it down and does not draw it.");
        }
        self.strikes += 1;
        let slice = forge.bar.index(along.clamp(0.0, length)) as usize;
        let heat = forge.bar.t[slice.min(N - 1)];
        let cracked = forge.bar.cold_hits > cold_before;
        if cracked {
            self.say(format!("Too cold ({heat:.0} degrees): the iron cracks instead of giving. Back to the fire."));
        } else if heat > 1290.0 {
            self.say("White hot: the iron is burning away. Pull it out.");
        } else if gave < 0.003 && held {
            self.say("The iron hardly gives there.");
        }
        events.push(Event::Struck { at, force: force as f32, heat: heat as f32, cracked });
        let welded = forge.bar.welded() - welded_before;
        if forge.bar.layers > 1 && welded > 0.002 {
            events.push(Event::Welded { at, share: welded as f32 });
            self.say(format!("The layers weld under the blow: {:.0}% of the join is sound.", forge.bar.welded() * 100.0));
        } else if forge.bar.layers > 1 && forge.bar.welded() < 0.97 && !cracked && matches!(self.way, Way::Flat) && !self.rolled {
            let t = forge.bar.t[slice.min(N - 1)];
            if prism_smithing::bar::Bar::welding_heat(t) > 0.3 && forge.bar.flux[slice.min(N - 1)] >= 0.3 && !forge.bar.ready(slice.min(N - 1)) {
                self.say("The slag has nowhere to go: start in the middle of the bar and work out to the ends, with light blows.");
            } else if t < 1130.0 {
                self.say("Too cool to weld: it has to be yellow-white. Back to the fire.");
            } else if t > 1290.0 {
                self.say("Burning: too hot to weld. Pull it out.");
            } else if forge.bar.flux[slice.min(N - 1)] < 0.3 {
                self.say("Scale is between the faces: the weld does not take without flux (key <forge_flux>).");
            }
        }
    }

    /// Where a blow aimed at `aim` lands in the stage: where the pointer is (the test smith's horn work lays the bar on the horn instead).
    fn hit_point(&self, forge: &Forge, aim: Vec3) -> Vec3 {
        match self.way {
            Way::Horn => Vec3::new(HORN_X, HORN_TOP + 0.5, aim.z),
            // the hammer comes down on the top of the bar where it is, not on the highest part of it
            Way::Flat => {
                let laid = self.laid_with(&forge.bar, self.lay_shown()).0;
                let slice = (forge.bar.index(self.locate(forge, aim).along.clamp(0.0, f64::from(forge.bar.length()))) as usize).min(N - 1);
                Vec3::new(aim.x, FACE_Y + laid.top[slice] as f32, aim.z)
            }
            _ => Vec3::new(aim.x, self.work_height(forge), aim.z),
        }
    }

    /// How deep the dip would go (cm of the bar under the water) for the pointer.
    fn depth(&self, forge: &Forge, point: Vec3) -> f32 {
        (WATER_Y + 14.0 - point.y).clamp(1.0, forge.bar.length() as f32)
    }

    fn tub(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        if let Some(mut plunge) = self.plunge {
            plunge.elapsed += dt;
            self.plunge = (plunge.elapsed < PLUNGE_SECS).then_some(plunge);
            return;
        }
        // the bar hangs from the tongs wherever the pointer is: it goes in only where the water is
        self.bar_x = smooth_to(self.bar_x, input.point.x.clamp(TUB_X - 70.0, TUB_X + 70.0), 18.0, dt);
        let over_water = (self.bar_x - TUB_X).abs() < TUB_RADIUS - 5.0;
        if input.pressed && !over_water {
            self.say("The bar is not over the water: move it over the tub.");
        } else if input.pressed {
            let depth = self.depth(forge, input.point);
            let length = forge.bar.length();
            let hottest = forge.bar.hottest();
            let (from, to) = if self.other_side { (-1.0, f64::from(depth)) } else { (length - f64::from(depth), 1e9) };
            forge.bar.quench_in(from, to, self.oil);
            self.plunge = Some(Plunge { elapsed: 0.0, depth });
            self.say(if hottest < 735.0 {
                "It was too cold to harden: only the iron cooled."
            } else if hottest > 1040.0 {
                "Dipped far too hot: it may have cracked and warped."
            } else {
                "Hardened. A brief touch of fire to a straw colour takes the brittleness out."
            });
            events.push(if self.oil { Event::Oiled { at: Vec3::new(self.bar_x, WATER_Y, 0.0), heat: hottest as f32 } } else { Event::Dipped { at: Vec3::new(self.bar_x, WATER_Y, 0.0), heat: hottest as f32 } });
        }
    }

    fn stone(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        let length = forge.bar.length();
        let base = STONE_X - length as f32 / 2.0;
        self.bar_x = base;
        let along = f64::from(input.point.x - base);
        let slice = (forge.bar.index(along.clamp(0.0, length)) as usize).min(N - 1);
        // where across the bar the wheel touches: the pointer goes where it likes, and the wheel meets the bar only where it is over it
        let y = f64::from(input.point.z) - forge.bar.axis()[slice].1;
        let (lo, hi) = (forge.bar.y0[slice], forge.bar.y0[slice] + forge.bar.width_at(slice));
        let over = along > -1.5 && along < length + 1.5 && y > lo - 1.2 && y < hi + 1.2;
        let held = input.down && over;
        self.wheel += dt * if held { 9.0 } else { 1.2 };
        let at = Vec3::new(input.point.x, ROLLER_Y + ROLLER_R, input.point.z);
        if input.down && !over && self.grind_say <= 0.0 {
            self.grind_say = 1.5;
            self.say("The wheel is not on the bar: bring the ring over it.");
        }
        self.grind_say -= dt;
        if held && self.stone_mode == StoneMode::Polish {
            forge.bar.polish_by(f64::from(dt), 1.0);
            events.push(Event::Grinding { at, heat: 20.0 });
        } else if held && self.stone_mode == StoneMode::Engrave {
            if !self.graver {
                self.say("You have no graver: the enchanter's tool cuts the spot for a rune.");
            } else if forge.bar.engrave_at(along.clamp(0.0, length), f64::from(dt)) {
                if forge.bar.rune_at >= 0.0 && (forge.bar.rune_at - along).abs() < 0.01 {
                    events.push(Event::Engraved { at });
                    self.say("A small flat is cut for a rune: the spot where it will be set.");
                }
            } else {
                self.say("The graver skates off: this steel is too hard. Temper it to blue, or cut the spot before it is hardened.");
            }
        } else if held {
            let tip = along > length - 1.2;
            // pointing at an edge of the bar grinds that edge; pointing at its middle grinds the side the bar is turned to
            let mid = (lo + hi) / 2.0;
            let zone = (forge.bar.width_at(slice) * 0.45).min(1.1) + 0.5;
            let side = if (y - mid).abs() > forge.bar.width_at(slice) / 2.0 - zone {
                if y > mid { 1.0 } else { -1.0 }
            } else if self.other_side {
                -1.0
            } else {
                1.0
            };
            if tip {
                forge.bar.grind_tip(y, f64::from(dt), 1.0);
            } else {
                forge.bar.grind(along, side, f64::from(dt), 1.0);
            }
            let heat = forge.bar.t[slice];
            events.push(Event::Grinding { at, heat: heat as f32 });
            if self.grind_say <= 0.0 {
                self.grind_say = 0.5;
                let sharp = if tip { forge.bar.tip_sharp() } else { forge.bar.edge_sharp(slice, side) };
                let (bevel, thin) = if tip { (forge.bar.width_at(slice.min(N - 1)).min(1.3), forge.bar.h(N - 1, M_MID)) } else { forge.bar.bevel(slice, side) };
                let warm = if forge.bar.hard[slice] > 0.3 && heat > 300.0 {
                    "  The iron runs hot: the temper is going. Let it cool."
                } else if heat > 450.0 {
                    "  Glowing: grind less, it overheats."
                } else {
                    ""
                };
                self.say(format!("{}: bevel {:.1} cm wide, {:.2} cm at the edge, {:.0}% sharp here.{warm}", if tip { "Tip" } else if side > 0.0 { "Far edge" } else { "Near edge" }, bevel, thin, sharp * 100.0));
            }
        }
    }

    /// How far a blow may land from the aim at this charge (cm): a steadier hand and a nimbler one wander less.
    pub fn scatter(&self, charge: f64) -> f32 {
        (self.skill.wobble(charge) * 1.4) as f32
    }

    /// The aim a blow really takes: the pointer moved by the wobble of the hand, the same way every time for the same blow.
    fn scattered(&self, point: Vec3, charge: f64) -> Vec3 {
        let n = self.strikes as f32 * 12.9898 + 1.7;
        let (a, r) = ((n.sin() * 43758.547).fract().abs() * std::f32::consts::TAU, ((n * 1.3).sin() * 24634.635).fract().abs());
        let s = self.scatter(charge) * r;
        point + Vec3::new(a.cos() * s, 0.0, a.sin() * s)
    }

    /// A blow of the piece on the dummy is still going on.
    pub fn blow_busy(&self) -> bool {
        self.blow_clock.is_some()
    }

    /// How the stick fits the head that was forged (None when there is no stick).
    pub fn fit(&self, forge: &Forge) -> Option<fit::Fit> {
        let wood = self.wood.as_ref()?;
        Some(fit::fit_of(&forge.bar, &forge.reading(), wood))
    }

    /// What the whole piece comes to with this haft: its quality, and how much of its durability it keeps.
    pub fn finished(&self, forge: &Forge) -> Option<fit::Finished> {
        let wood = self.wood.as_ref()?;
        let reading = forge.reading();
        let fit = fit::fit_of(&forge.bar, &reading, wood);
        Some(fit::finish((reading.quality + self.skill.quality_bonus()).min(1.0), wood, &fit, &self.test))
    }

    /// The haft the player is to carve: a billet of wood put on the bench.
    pub fn bring_wood(&mut self, wood: Wood) {
        self.wood_start = wood.length;
        self.wood = Some(wood);
        self.side = 0;
        self.step = Step::Slide;
        self.slide = None;
        self.test = Test::default();
        self.gashes.clear();
        self.head_off = None;
        self.haft_broke = false;
        self.last_cut = None;
    }

    fn haft(&mut self, input: &Input, events: &mut Vec<Event>) {
        let fine = (0.5 * self.skill.fine + self.chisel).clamp(0.2, 1.0);
        if input.turn != 0 {
            self.side = (self.side as i32 + input.turn).rem_euclid(K as i32) as usize;
            self.last_cut = None;
        }
        let tool = self.tool;
        let t = self.side as f64 / K as f64 * std::f64::consts::TAU;
        let Some(wood) = self.wood.as_mut() else {
            if input.pressed {
                self.said = "There is no wood on the bench.".into();
                self.said_for = 4.0;
            }
            return;
        };
        let base = haft_base(wood.length as f32);
        let x = f64::from(input.point.x - base);
        let on = x >= -1.0 && x <= wood.length + 1.0 && input.point.z.abs() < 4.0;
        let at = Vec3::new(input.point.x.clamp(base, base + wood.length as f32), BENCH_TOP + 4.0, 0.0);
        if wood.broken {
            if input.pressed {
                self.said = "The stick snapped while you cut it: take a new billet.".into();
                self.said_for = 4.0;
            }
            return;
        }
        if tool == Tool::Saw {
            if input.pressed && on {
                let off = wood.saw(x);
                if off > 0.0 {
                    events.push(Event::Sawn { at });
                    let said = format!("Sawn off {off:.0} cm. The stick is now {:.0} cm.", wood.length);
                    say!(self, said);
                } else {
                    say!(self, "Too near an end, or the stick would be left too short.");
                }
            }
            self.last_cut = None;
            return;
        }
        if input.down && on {
            if let Some(from) = self.last_cut {
                if (x - from).abs() > 0.05 {
                    let cut = stroke(wood, tool, from, x, t, fine);
                    events.push(Event::Carved { at, tool, torn: cut.torn > 0.05 });
                    if cut.torn > 0.05 {
                        say!(self, "The grain tears: cut the other way, with the grain.");
                    }
                    if wood.broken {
                        say!(self, "It snapped: you cut it too thin there. Take a new billet.");
                    }
                }
            }
            self.last_cut = Some(x);
        } else {
            self.last_cut = None;
        }
    }

    fn mount(&mut self, dt: f32, input: &Input, forge: &mut Forge, events: &mut Vec<Event>) {
        if let Some(s) = self.slide.as_mut() {
            *s = (*s + dt * 3.0).min(1.0);
        }
        if let Some(c) = self.blow_clock.as_mut() {
            *c += dt;
            if *c > BLOW_SECS {
                self.blow_clock = None;
            }
        }
        if let Some(c) = self.head_off.as_mut() {
            *c += dt;
        }
        let Some(fit) = self.fit(forge) else {
            if input.pressed {
                self.say("Carve a haft first: key 5.");
            }
            return;
        };
        let reading = forge.reading();
        let at = Vec3::new(MOUNT_X, BENCH_TOP + 6.0, 0.0);
        if !input.pressed {
            return;
        }
        match self.step {
            Step::Slide => {
                if self.slide.is_some() {
                    self.step = Step::Wedge;
                } else if fit.entered {
                    self.slide = Some(0.0);
                    self.step = Step::Wedge;
                    self.say(format!("{} Now drive the wedge in.", fit.text));
                    events.push(Event::Mounted { at });
                } else {
                    self.say(fit.text.clone());
                }
            }
            Step::Wedge => {
                self.test.wedge = (self.test.wedge + 0.34).min(1.0);
                events.push(Event::Wedged { at });
                self.say(if self.test.wedge >= 0.99 { "The wedge is home. R: try it on the dummy." } else { "Drive it in a little more." });
            }
            Step::Test => {
                if self.head_off.is_some() || self.blow_clock.is_some() {
                    return;
                }
                let Some(wood) = self.wood.as_mut() else { return };
                let mut bar = forge.bar.clone();
                let blow = fit::blow(&mut bar, wood, &fit, &reading, &mut self.test);
                if blow.outcome == Outcome::Held {
                    forge.bar = bar;
                    self.gashes.push(blow.depth as f32);
                }
                self.blow_clock = Some(0.0);
                match blow.outcome {
                    Outcome::FlewOff => self.head_off = Some(0.0),
                    Outcome::HaftBroke => self.haft_broke = true,
                    Outcome::Held => {}
                }
                let said = if blow.note.is_empty() { format!("It held. The blow went {:.1} cm into the post.", blow.depth) } else { blow.note.to_string() };
                self.say(said);
                events.push(Event::Tried { at, outcome: blow.outcome, deep: blow.depth as f32 });
            }
        }
    }

    /// Where things are.
    pub fn poses(&self, forge: &Forge) -> Poses {
        let bar = &forge.bar;
        let length = bar.length() as f32;
        let widest = (0..N).map(|i| bar.width_at(i)).fold(0.0, f64::max) as f32;
        let thickest = (0..N).map(|i| bar.thick_at(i)).fold(0.0, f64::max) as f32;
        let (mut mark, mut chalk, mut punch, mut hammer, mut ripple) = (None, None, None, None, 0.0);
        let mut flip_tongs = false;
        let bar_pose = match self.station {
            Station::Fire => Pose::at(Vec3::new(self.bar_x, BAR_FIRE_Y, self.fire_z)),
            Station::Anvil => {
                let yaw = Quat::from_rotation_y(-self.yaw);
                match self.way {
                    Way::Edge | Way::Punch => {
                        let turn = yaw * Quat::from_rotation_x(if self.other_side { FRAC_PI_2 } else { -FRAC_PI_2 });
                        Pose { at: Vec3::new(self.bar_x, FACE_Y + widest / 2.0, self.bar_z), turn }
                    }
                    Way::Horn => Pose { at: Vec3::new(self.bar_x, HORN_TOP, 0.0), turn: Quat::IDENTITY },
                    _ => {
                        // turned any way about its length and tipped: the bar rests on its low places (a bent piece is a bridge), and lifts a little while it turns
                        let laid = self.laid_with(bar, self.lay_shown()).0;
                        let moving = (wrap32(self.roll - self.roll_shown).abs() + (self.pitch - self.pitch_shown).abs()).min(2.0);
                        let arc = 1.2 * moving;
                        Pose { at: Vec3::new(self.bar_x, FACE_Y + lift_of(&laid) + arc, self.bar_z), turn: yaw * Quat::from_rotation_z(laid.tilt as f32) * Quat::from_rotation_x(self.roll_shown) }
                    }
                }
            }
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
                    Pose { at: Vec3::new(self.bar_x, end_y, 0.0), turn: Quat::from_rotation_z(FRAC_PI_2) }
                } else {
                    Pose { at: Vec3::new(self.bar_x, end_y + length, 0.0), turn: Quat::from_rotation_z(-FRAC_PI_2) }
                }
            }
            Station::Stone => {
                let turn = if self.other_side { Quat::from_rotation_x(PI) } else { Quat::IDENTITY };
                let lift = if self.other_side { thickest } else { 0.0 };
                Pose { at: Vec3::new(self.bar_x, ROLLER_Y + ROLLER_R + lift, 0.0), turn }
            }
            // at the benches the head is drawn by its own pose; the bar of the anvil rests where it was
            Station::Haft | Station::Mount => Pose::at(Vec3::new(ANVIL_BASE, FACE_Y, 0.0)),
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
            if forge.ghost.length > 0.0 && matches!(self.way, Way::Flat | Way::Punch) && !self.rolled {
                chalk = Some(Pose::at(Vec3::new(ANVIL_BASE, FACE_Y + 0.12, 0.0)));
            }
        }
        let tongs = if flip_tongs {
            Pose { at: bar_pose.at + bar_pose.turn * Vec3::new(length, 0.0, 0.0), turn: bar_pose.turn * Quat::from_rotation_y(PI) }
        } else {
            bar_pose
        };
        let in_fire = (self.station == Station::Fire && self.over_bed())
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
            haft: None,
            head: None,
            tool: None,
            wedge: None,
            dummy: None,
            laid: self.station == Station::Anvil && self.way == Way::Flat,
            roll: self.roll_shown,
            tongs_roll: if self.station == Station::Anvil && self.way == Way::Flat { self.roll_shown } else { 0.0 },
        }
        .at_benches(self, forge)
    }

    /// The ring that says where the pointer works at this station.
    fn ring(&self, forge: &Forge) -> Option<Ring> {
        let length = forge.bar.length();
        match self.station {
            Station::Anvil => {
                // the ring is the pointer: it goes wherever the pointer goes; what it says is what a blow there would do
                let aim = self.swing.map_or(self.aim, |s| s.aim);
                let spot = self.locate(forge, aim);
                let lift = if self.charging { ((self.charge - 0.25) / 0.75) as f32 } else { 0.0 };
                let region = if self.way == Way::Horn { Region::Horn } else { Self::region_at(aim.x, aim.z) };
                let tol = if self.standing() { 1.8 } else { 2.0 };
                let on_bar = spot.off <= tol && spot.along >= -1.5 && spot.along <= f64::from(length) + 1.5;
                let (kind, radius) = match (self.way, region) {
                    (Way::Punch, _) => (RingKind::Punch, 1.5 + 1.4 * lift),
                    (Way::Edge, Region::Horn) | (Way::Flat, Region::Horn) | (Way::Horn, _) => (RingKind::Horn, 2.6 + 2.4 * lift),
                    (Way::Edge, _) => (RingKind::Edge, 2.0 + 2.2 * lift),
                    (Way::Flat, _) if self.rolled => (RingKind::Edge, 2.0 + 2.2 * lift),
                    _ => (RingKind::Flat, 2.3 + 2.6 * lift),
                };
                Some(Ring { at: self.hit_point(forge, aim) + Vec3::new(0.0, 0.3, 0.0), radius, kind, charge: lift, on_bar, held: self.charging, scatter: self.scatter(self.charge) })
            }
            Station::Stone => {
                // the ring goes where the pointer goes; it is solid where the wheel would meet the bar
                let base = STONE_X - length as f32 / 2.0;
                let along = f64::from(self.aim.x - base);
                let slice = (forge.bar.index(along.clamp(0.0, length)) as usize).min(N - 1);
                let y = f64::from(self.aim.z) - forge.bar.axis()[slice].1;
                let (lo, hi) = (forge.bar.y0[slice], forge.bar.y0[slice] + forge.bar.width_at(slice));
                let on_bar = along > -1.5 && along < length + 1.5 && y > lo - 1.2 && y < hi + 1.2;
                let thickest = (0..N).map(|i| forge.bar.thick_at(i)).fold(0.0, f64::max) as f32;
                Some(Ring { at: Vec3::new(self.aim.x, ROLLER_Y + ROLLER_R + thickest + 1.4, self.aim.z), radius: 3.0, kind: RingKind::Contact, charge: 0.0, on_bar, held: self.down && on_bar, scatter: 0.0 })
            }
            Station::Tub => {
                let over = (self.bar_x - TUB_X).abs() < TUB_RADIUS - 5.0;
                Some(Ring { at: Vec3::new(self.bar_x, WATER_Y + 0.3, 0.0), radius: 3.6, kind: RingKind::Dip, charge: 0.0, on_bar: self.plunge.is_none() && over, held: self.plunge.is_some(), scatter: 0.0 })
            }
            Station::Haft => {
                let wood = self.wood.as_ref()?;
                let base = haft_base(wood.length as f32);
                let on_bar = self.aim.x >= base - 1.0 && self.aim.x <= base + wood.length as f32 + 1.0 && self.aim.z.abs() < 4.0;
                Some(Ring { at: Vec3::new(self.aim.x, BENCH_TOP + 7.5, self.aim.z), radius: 2.6, kind: RingKind::Contact, charge: 0.0, on_bar, held: self.down && on_bar, scatter: 0.0 })
            }
            Station::Mount => None,
            Station::Fire => {
                // the stretch of the bar over the coals; with the bar out of the bed, a broken ring where its end would go in
                let covered = ((BED_X.0 - self.bar_x).max(0.0), (BED_X.1 - self.bar_x).min(length as f32));
                let on_bar = covered.1 - covered.0 > 0.5 && self.over_bed();
                let (from, to) = if on_bar { covered } else { (0.0, length as f32) };
                let x = self.bar_x + (from + to) / 2.0;
                let radius = ((to - from) / 2.0 + 2.4).clamp(4.5, 13.0);
                Some(Ring { at: Vec3::new(x, BAR_FIRE_Y - 0.9, self.fire_z), radius, kind: RingKind::Fire, charge: forge.bellows as f32, on_bar, held: forge.bellows > 0.2, scatter: 0.0 })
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
            heat: format!("{}{}  {:.0}\u{b0}{}", word[..1].to_uppercase(), &word[1..], heat, ""),
            degrees: heat,
            grade: format!("{} {:.0}", judge::grade(reading.quality), reading.quality * 100.0),
            measures: vec![
                Measure { name: "Length", now: reading.length, goal: ghost.length, shrinks: false },
                Measure { name: "Width", now: reading.mean_width, goal: goal_width, shrinks: false },
                Measure { name: "Thickness", now: reading.mean_thick, goal: ghost.thick, shrinks: true },
            ],
            state: self.state_words(&reading),
            hint: self.hint(),
            steady: self.skill.steadiness() * 100.0,
            cold_line: 780.0 - 45.0 * self.skill.tolerance(),
            coldest: forge.bar.coldest(),
            ..Hud::default()
        };
        let work = self.work_words(forge);
        if !work.is_empty() {
            hud.state = format!("{work}  \u{b7}  {}", hud.state);
        }
        if self.station == Station::Anvil && self.mending.is_none() {
            hud.state = format!("{}  \u{b7}  {}", self.pose_words(), hud.state);
        }
        if matches!(self.station, Station::Fire | Station::Anvil) && self.mending.is_none() && forge.bar.length() > 8.0 {
            let bar = &forge.bar;
            let (tip, body) = (bar.thick_at(N - 3), reading.mean_thick.max(0.05));
            if tip > 1.5 * body && tip > 0.3 {
                hud.state.push_str(&format!("  \u{b7}  tip is thick ({tip:.1} cm): hot, lay it flat and draw it out"));
            }
            let curl = bar.camber();
            let rise = curl.iter().cloned().fold(0.0f64, f64::max);
            if rise > 0.3 {
                hud.state.push_str(&format!("  \u{b7}  curled {rise:.1} cm: flip it and strike the other face"));
            }
        }
        if let Some(volume) = self.mending {
            let mend = prism_smithing::repair::assess(&forge.bar, volume);
            let mean_worn = forge.bar.worn.iter().sum::<f64>() / N as f64;
            hud.grade = format!("Wear {:.0}%", mend.wear * 100.0);
            hud.measures = vec![
                Measure { name: "Edge worn", now: mean_worn * 100.0, goal: 5.0, shrinks: true },
                Measure { name: "Nicks", now: f64::from(mend.nicks), goal: 0.0, shrinks: true },
                Measure { name: "Length", now: reading.length, goal: 0.0, shrinks: false },
            ];
            hud.state = mend.text.clone();
            if self.confirm {
                hud.confirm = format!("Finish mending?  wear left {:.0}%  keeps {:.0}% of its durability", mend.wear * 100.0, mend.cap * 100.0);
                hud.confirm_detail = "<forge_accept> yes   <forge_leave> go on".into();
            }
        }
        if matches!(self.station, Station::Haft | Station::Mount) {
            let fit = self.fit(forge);
            let wood = self.wood.as_ref();
            hud.grade = wood.map_or("No wood".into(), |w| format!("{} {:.0} cm", prism_smithing::wood::SPECIES[w.species].name, w.length));
            hud.measures = vec![
                Measure { name: "Haft cm", now: wood.map_or(0.0, |w| w.length), goal: self.haft_goal, shrinks: false },
                Measure { name: "Grip", now: wood.map_or(0.0, |w| w.grip().grade), goal: 0.0, shrinks: false },
                Measure { name: "Fit", now: fit.as_ref().map_or(0.0, |f| f.note() * 100.0), goal: 0.0, shrinks: false },
            ];
            hud.state = fit.as_ref().map_or("No billet on the bench yet: the smith lays one here once the piece has the shape of a blade or a head".into(), |f| f.text.clone());
            if let Some(f) = self.finished(forge).filter(|_| self.confirm) {
                hud.confirm = format!("Finish the piece?  {} ({:.0})", judge::grade(f.quality), f.quality * 100.0);
                hud.confirm_detail = if self.slide.is_none() && self.needs_haft { "Not mounted yet: the head will not be on the haft.   <forge_accept> yes   <forge_leave> go on".to_string() } else { "<forge_accept> yes   <forge_leave> go on".to_string() };
            }
        }
        if self.said_for > 0.0 {
            hud.said = self.said.clone();
        }
        if !self.job_state.is_empty() {
            hud.state = self.job_state.clone();
            hud.hint = self.job_hint.clone();
            hud.grade = String::new();
            hud.measures.clear();
            return hud;
        }
        if self.confirm {
            hud.confirm = format!("Finish it as it is?  {} ({:.0})  {:.2} kg", judge::grade(reading.quality), reading.quality * 100.0, reading.weight / 1000.0);
            hud.confirm_detail = if reading.layers > 1 && reading.welded < 0.9 {
                format!("The {} layers are only {:.0}% welded: the piece will have a flaw.   <forge_accept> yes   <forge_leave> go on", reading.layers, reading.welded * 100.0)
            } else if reading.edges[0] + reading.edges[1] < 0.5 {
                "No edge: without one it is a blunt club.   <forge_accept> yes   <forge_leave> go on".to_string()
            } else {
                "<forge_accept> yes   <forge_leave> go on".to_string()
            };
        }
        hud
    }

    /// How long the hottest part still takes a blow (it cools by the same law the bar does), or that it is cold.
    fn work_words(&self, forge: &Forge) -> String {
        if forge.bar.hottest() < 200.0 || !matches!(self.station, Station::Fire | Station::Anvil) {
            return String::new();
        }
        let cold = 780.0 - 45.0 * self.skill.tolerance();
        let bar = &forge.bar;
        let hot = (0..N).max_by(|a, b| bar.t[*a].total_cmp(&bar.t[*b])).unwrap_or(0);
        if bar.t[hot] < cold {
            return "too cold to work: reheat".into();
        }
        let secs = bar.cool_time(hot, cold);
        // the thin parts (the tip) go first: how long the thinnest hot slice lasts
        let first = (0..N).filter(|i| bar.t[*i] >= cold && bar.thick_at(*i) > 0.0).map(|i| bar.cool_time(i, cold)).fold(secs, f64::min);
        if first + 1.5 < secs {
            format!("works ~{secs:.0} s (the thin parts ~{first:.0} s)")
        } else {
            format!("works ~{secs:.0} s")
        }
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
        let layers = if reading.layers > 1 { format!("  \u{b7}  {} layers, {:.0}% welded", reading.layers, reading.welded * 100.0) } else { String::new() };
        let folds = if reading.folds > 0 { format!("  \u{b7}  {} folds", reading.folds) } else { String::new() };
        let steel = if reading.laminated {
            "  \u{b7}  steel core between iron faces".to_string()
        } else if reading.case_depth > 0.05 {
            format!("  \u{b7}  case steel, {:.0}% deep", reading.case_depth * 100.0)
        } else if reading.carbon > prism_smithing::bar::IRON_CARBON + 0.1 {
            "  \u{b7}  steel".to_string()
        } else {
            String::new()
        };
        let colour = if reading.temper > 0.0 { format!("  \u{b7}  temper: {}", prism_smithing::judge::temper_word(reading.temper)) } else { String::new() };
        let finish = {
            let mut f = String::new();
            if reading.polish > 0.3 {
                f.push_str("  \u{b7}  polished");
            }
            if reading.blue > 0.3 {
                f.push_str("  \u{b7}  blued");
            }
            if reading.rune_at >= 0.0 {
                f.push_str("  \u{b7}  rune spot");
            }
            f
        };
        format!("{edge}  \u{b7}  {tip}  \u{b7}  {temper}{colour}{steel}{cracks}{layers}{folds}{finish}")
    }

    fn tool_words(&self) -> String {
        let how = if self.rolled && self.way == Way::Flat { "bar on its edge" } else { self.way.name() };
        format!("{} face, {}", FACES[self.face].name, how)
    }

    /// The pitch of the camera now (degrees): a little more from above while the bar stands on its edge, so that its plan (a bend in it) and its top edge are both seen.
    pub fn view_pitch(&self) -> f32 {
        let base = crate::layout::pitch(self.station);
        if self.station == Station::Anvil && self.way == Way::Flat { base + 12.0 * self.roll_shown.sin().abs() + 10.0 * self.pitch_shown.abs().min(1.0) } else { base }
    }

    /// How the bar lies at the anvil, for the card: what the same blow does to it.
    fn pose_words(&self) -> String {
        let tipped = if self.pitch.abs() > 0.05 { format!(" \u{b7} TIPPED {:.0}\u{b0}", self.pitch.to_degrees()) } else { String::new() };
        let degrees = wrap32(self.roll).abs().to_degrees();
        let base = match self.way {
            Way::Flat if self.roll.sin().abs() > 0.9 => "ON EDGE: blows narrow and thicken".to_string(),
            Way::Flat if self.roll.cos() < -0.9 => "FLAT, OTHER FACE UP: blows spread and thin".to_string(),
            Way::Flat if self.roll.cos() > 0.9 => "FLAT: blows spread and thin".to_string(),
            Way::Flat => format!("TURNED {degrees:.0}\u{b0}: blows both narrow and spread"),
            Way::Edge => "ON EDGE (edge tool)".to_string(),
            Way::Punch => "FLAT (punch)".to_string(),
            Way::Horn => "ON THE HORN".to_string(),
        };
        format!("{base}{tipped}")
    }

    /// One line of what to do here.
    fn hint(&self) -> String {
        match self.station {
            Station::Fire => "Move the bar over the coals  \u{b7}  hold the button or <forge_bellows>: bellows  \u{b7}  <forge_flux> flux (hot iron)  \u{b7}  hold <forge_high> to temper (the bar held high, low heat)  \u{b7}  yellow forges, white burns".to_string(),
            Station::Anvil => format!("{}  \u{b7}  hold to swing, let go to strike where the ring is  \u{b7}  <forge_spin_back> <forge_spin_on> or the wheel turn the piece, the arrows slide it, hold <forge_grab> to drag it  \u{b7}  <forge_flip> turn over  \u{b7}  <forge_roll> roll onto its edge and back, held: any angle (<forge_roll_back> the other way)  \u{b7}  <forge_tilt_up> <forge_tilt_down> tip it up or down (<forge_level> level)  \u{b7}  <forge_way> tool  \u{b7}  <forge_turn_back> <forge_turn_on> face  \u{b7}  <forge_fold> fold  \u{b7}  <forge_tap> tap", capitalise(&self.tool_words())),
            Station::Tub => format!("Move to set the depth  \u{b7}  click to dip  \u{b7}  <forge_way> the other end  \u{b7}  <forge_oil> water or oil (now {})  \u{b7}  only red-hot steel hardens", if self.oil { "oil" } else { "water" }),
            Station::Stone => format!("Hold over the bar: {}  \u{b7}  <forge_flip> edge, polish, graver  \u{b7}  <forge_way> turns the bar  \u{b7}  near the end it grinds the tip", self.stone_mode.name()),
            Station::Haft if self.wood.is_none() => "No billet yet  \u{b7}  draw the piece into a blade (or a head with an eye) at the anvil, then come back here and the smith lays a billet of wood on the bench".to_string(),
            Station::Haft => match self.tool {
                Tool::Knife => "Drawknife: hold and drag along the stick, with the grain  \u{b7}  <forge_turn_back> <forge_turn_on> turn the stick  \u{b7}  <forge_way> sandpaper, saw".to_string(),
                Tool::Sand => "Sandpaper: hold and rub to smooth ridges  \u{b7}  <forge_turn_back> <forge_turn_on> turn the stick  \u{b7}  <forge_way> saw, drawknife".to_string(),
                Tool::Saw => "Saw: click where to cut the stick off  \u{b7}  <forge_turn_back> <forge_turn_on> turn  \u{b7}  <forge_way> drawknife, sandpaper".to_string(),
            },
            Station::Mount => match (self.step, self.slide) {
                _ if self.wood.is_none() => "No haft yet: carve one at key <forge_haft>".to_string(),
                (_, None) => "Click to slide the head onto the haft  \u{b7}  the haft must go into the eye".to_string(),
                (Step::Test, _) => "Click to strike the dummy with the piece  \u{b7}  <forge_way> back to the wedge  \u{b7}  <forge_accept> finishes".to_string(),
                _ => "Click to drive the wedge in  \u{b7}  <forge_way> try it on the dummy  \u{b7}  <forge_accept> finishes".to_string(),
            },
        }
    }
}


/// How the head stands on the haft (stage cm): an eyed head hangs with its edge down and the haft through its eye, so that its near face is where the wood stops it; a head with a tang
/// lies along the stick with its tang over the end of it. `offset` is how far to the right it still is (sliding on), 0 when it sits.
fn head_on_haft(forge: &Forge, reading: &Reading, fit: &fit::Fit, wood_length: f32, base: f32, axis_y: f32, offset: f32) -> Pose {
    let bar = &forge.bar;
    if let (true, Some(eye)) = (fit.eyed, reading.eye) {
        let i = (bar.index(eye.at) as usize).min(N - 1);
        let (x_e, lateral) = (bar.axis()[i].0 as f32, bar.axis()[i].1);
        let (h, w) = (bar.thick_at(i) as f32, bar.width_at(i) as f32);
        let zc = (lateral + bar.y0[i] + f64::from(w) / 2.0) as f32;
        let turn = Quat::from_mat3(&Mat3::from_cols(Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.0, 0.0)));
        let z_low = zc - w / 2.0;
        Pose { at: Vec3::new(base + fit.shoulder as f32 + offset - z_low, axis_y + x_e, h / 2.0), turn }
    } else {
        let h = bar.thick_at(0) as f32;
        let lateral = (bar.axis()[0].1 + bar.y0[0] + bar.width_at(0) / 2.0) as f32;
        Pose { at: Vec3::new(base + wood_length - fit.depth as f32 + offset, axis_y - h / 2.0, -lateral), turn: Quat::IDENTITY }
    }
}

impl Poses {
    /// The things of the haft bench and of the mounting.
    fn at_benches(mut self, hand: &Hand, forge: &Forge) -> Poses {
        if !matches!(hand.station, Station::Haft | Station::Mount) {
            return self;
        }
        let Some(wood) = hand.wood.as_ref() else { return self };
        let length = wood.length as f32;
        let reading = forge.reading();
        let fit = fit::fit_of(&forge.bar, &reading, wood);
        let mount = hand.station == Station::Mount;
        // a piece held by a tang has its blade out beyond the end of the stick
        let beyond = if fit.eyed { 0.0 } else { (forge.bar.length() as f32 - fit.depth as f32).max(0.0) };
        let base = if mount { mount_base_with(length, beyond) } else { haft_base(length) };
        let axis_y = BENCH_TOP + 3.4;
        let t = hand.side as f32 / K as f32 * std::f32::consts::TAU;
        let pivot = Vec3::new(base, axis_y, 0.0);
        // the swing of the whole piece about the hand end
        let blow = hand.blow_clock.map(|c| c / BLOW_SECS);
        // a long piece is not swung as high (it would leave the picture)
        let ease = (60.0 / (length + beyond)).clamp(0.35, 1.0);
        let raised = 0.95f32 * ease;
        let top = 1.35f32 * ease;
        let phi = if hand.step == Step::Test && mount {
            match blow {
                Some(k) if k < 0.3 => raised + (top - raised) * (k / 0.3),
                Some(k) if k < 0.42 => top * (1.0 - (k - 0.3) / 0.12),
                Some(k) => 0.0 + raised * ((k - 0.42) / 0.58),
                None => raised,
            }
        } else {
            0.0
        };
        let q = Quat::from_rotation_z(phi);
        let swung = |pose: Pose| Pose { at: pivot + q * (pose.at - pivot), turn: q * pose.turn };
        let stick = Pose { at: pivot, turn: if mount { Quat::IDENTITY } else { Quat::from_rotation_x(-t) } };
        self.haft = Some(swung(stick));
        if fit.eyed || fit.entered || !mount {
            let offset = match (mount, hand.slide) {
                (true, None) => 16.0,
                (true, Some(s)) => 16.0 * (1.0 - s),
                _ => 0.0,
            };
            let mut head = head_on_haft(forge, &reading, &fit, length, base, axis_y, offset);
            head = swung(head);
            if let Some(tf) = hand.head_off {
                let tf = tf.min(1.6);
                head.at += Vec3::new(34.0 * tf, (26.0 * tf - 58.0 * tf * tf).max(-(axis_y - 8.0)), 8.0 * tf);
                head.turn = Quat::from_rotation_z(-5.0 * tf) * head.turn;
            }
            self.head = Some((head, Vec3::ONE));
        }
        if mount && hand.slide.is_some() && hand.head_off.is_none() {
            let x = base + length - 0.7;
            let drive = hand.test.wedge as f32;
            self.wedge = Some(swung(Pose { at: Vec3::new(x, axis_y + 1.0 + 3.6 * (1.0 - drive) + 0.3, 0.0), turn: Quat::IDENTITY }));
        }
        if mount {
            let reach = (length + beyond).max(fit.shoulder as f32 + fit.seat as f32);
            self.dummy = Some(Pose { at: Vec3::new(base + reach + DUMMY_R + 2.0, 0.0, 0.0), turn: Quat::IDENTITY });
        } else if hand.wood.as_ref().is_some_and(|w| !w.broken) {
            let x = (hand.aim.x - base).clamp(0.0, length);
            let r = wood.radius(f64::from(x), f64::from(t)) as f32;
            let up = Quat::IDENTITY;
            let (lift, turn) = match hand.tool {
                Tool::Saw => (r + 0.2, up),
                _ => (r + 0.1, up),
            };
            self.tool = Some((Pose { at: Vec3::new(base + x, axis_y + lift, 0.0), turn }, hand.tool));
        }
        self
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().collect::<String>() + chars.as_str())
}
