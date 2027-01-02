//! `prism.creature-kit`: a runtime package. A creature is a few small Gobo pieces (`Creature`, `Body`, `Pose`, `Senses`,
//! `Afflictions`) and a data asset (`type: "Creature"`, section `kit`): its stats, how it moves, what it senses, how it roams
//! and, above all, its **moves**: an attack is a list of beats (wait, pose, cue, warning, strike) that the Gobo library
//! `moves` plays. The species script only says when to do what (`moves::run(e, "charge")`).
//! Scripts read the data with `creaturekit::number(e, "moves.charge.run.speed")`: a dotted path, where a list is entered by
//! the `id` of its element (`moves.charge`) or by its number (`moves.charge.windup.0`).
use bevy::asset::{AssetLoader, LoadContext, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use gobo::EntityId;
use serde::{Deserialize, Serialize};

/// What a move is, so the data can be checked. `Charge` runs along a lane (`run`); the others stand and strike.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Strike,
    Charge,
    Slam,
    Swipe,
    Bite,
    Call,
    /// Falls on the quarry and touches it (a thief): a `strike` with `drain`.
    Touch,
    /// Holds on to the quarry and drinks until something makes it let go (`latch`).
    Latch,
}

/// The shape of the warning on the ground.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    None,
    Lane,
    Circle,
    Cone,
}

/// A thing to draw or shake at a place near the creature. The game decides what each name looks like.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Cue {
    /// `dust`, `puff`, `slash`, `shake`, `flame`: see `core::CueKind`.
    pub name: String,
    /// Metres in front of the creature (negative: behind), and how high.
    pub ahead: f32,
    pub height: f32,
    /// 1 flies the way the creature faces, -1 the opposite way, 0 everywhere.
    pub fly: f32,
    pub scale: f32,
}

/// The warning on the ground that tells the player where the blow will land.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Warn {
    pub shape: Shape,
    /// For a lane: how long and wide it is. For a circle: the radius.
    pub length: f32,
    pub width: f32,
    pub radius: f32,
    /// Where it is centred, metres in front of the creature.
    pub ahead: f32,
    /// How long it takes to fill up.
    pub seconds: f32,
}

/// Where a part of the body goes. A channel left out stays as it is; `haste` is how fast the pose follows.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Posing {
    pub head_down: Option<f32>,
    pub head_side: Option<f32>,
    pub rear: Option<f32>,
    pub twist: Option<f32>,
    pub scrape: Option<f32>,
    pub wing: Option<f32>,
    pub swell: Option<f32>,
    pub haste: Option<f32>,
}

/// One moment of a move: it does its things, then waits.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Beat {
    /// Seconds to wait afterwards, at the pace the creature has now (slowed by afflictions).
    pub wait: f32,
    /// Turns to face the quarry, at this many radians per second (0 keeps the turning it has).
    pub face: bool,
    pub turning: f32,
    pub pose: Posing,
    pub cues: Vec<Cue>,
    /// Shows the move's `warn` now.
    pub warn: bool,
    /// The blow lands now: the `strike` of the move.
    pub strike: bool,
    /// Walks at this pace (metres per second, negative backs away) for the wait.
    pub speed: Option<f32>,
    /// A weak point opening (`anatomy.openings`) that starts now.
    pub opens: String,
    /// Flying: goes to this many metres above the ground, at `climb_speed` metres a second (0 keeps the speed it has).
    pub climb: Option<f32>,
    pub climb_speed: f32,
    /// Lays the move's `patch` now.
    pub patch: bool,
    /// Plays this beat that many times.
    pub repeat: u32,
}

impl Default for Beat {
    fn default() -> Self {
        Beat { wait: 0.0, face: false, turning: 0.0, pose: Posing::default(), cues: vec![], warn: false, strike: false, speed: None, opens: String::new(), climb: None, climb_speed: 0.0, patch: false, repeat: 1 }
    }
}

/// How a blow reaches the quarry: where it lands and what it does.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Strike {
    /// The blow reaches `reach` metres around a point this far in front of the creature.
    pub ahead: f32,
    pub reach: f32,
    /// Times the damage of `stats`.
    pub damage: f32,
    pub stamina: f32,
    /// Metres the quarry is thrown, along the way the creature faces, or away from the centre of the blow.
    pub push: f32,
    pub push_away: bool,
    pub knocks_down: bool,
    /// Seconds the quarry walks slowly afterwards.
    pub slow: f32,
    /// Days of life it drinks instead of hurting (a thief of life: the game decides what that costs).
    pub drain: f32,
    /// Something wrong with the quarry besides (or instead of, with `damage: 0`): `Slowed`, `Marked`, `Blinded` or `Frightened`, for how many seconds, how strong.
    pub ailment: String,
    pub ailment_for: f32,
    pub ailment_strength: f32,
}

impl Default for Strike {
    fn default() -> Self {
        Strike { ahead: 0.0, reach: 1.5, damage: 1.0, stamina: 0.0, push: 0.0, push_away: false, knocks_down: false, slow: 0.0, drain: 0.0, ailment: String::new(), ailment_for: 0.0, ailment_strength: 0.0 }
    }
}

/// A charge: the creature cannot turn, and runs in a straight line until it hits something or the lane ends.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Run {
    pub speed: f32,
    pub length: f32,
    /// The body that hits: a point this far in front of the creature, and how wide.
    pub chest: f32,
    pub reach: f32,
    /// A cue played every `dust_every` seconds along the way.
    pub dust: Cue,
    pub dust_every: f32,
    /// Opening that starts when the run is over.
    pub opens: String,
}

impl Default for Run {
    fn default() -> Self {
        Run { speed: 0.0, length: 0.0, chest: 0.7, reach: 1.25, dust: Cue::default(), dust_every: 0.08, opens: String::new() }
    }
}

/// Something that stays on the ground and does something to whoever stands in it (see `patches.gobo`): a sticky trail, a cloud of spores.
/// `prefab` is what it looks like; `radius` should match it.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Patch {
    pub prefab: String,
    pub radius: f32,
    /// How long it lies there.
    pub seconds: f32,
    /// Metres in front of the creature it is laid.
    pub ahead: f32,
    /// What it does to the quarry that stands in it: `Slowed`, `Marked`, `Blinded` or `Frightened` (empty: nothing), how strong, for how many seconds, after how many seconds inside.
    pub ailment: String,
    pub strength: f32,
    pub effect: f32,
    pub delay: f32,
    /// Seconds it burns when fire touches it (0: it does not burn).
    pub flammable: f32,
}

/// A creature that holds on: what it does to the quarry every so often, and where it holds.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Hold {
    /// The quarry has to be this close for it to hold on.
    pub reach: f32,
    /// Seconds between drinks, and days drunk at each.
    pub every: f32,
    pub days: f32,
    /// Metres from the quarry on the ground, and how high.
    pub around: f32,
    pub height: f32,
}

/// A patch left behind while walking, every `every` metres.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Trail {
    pub every: f32,
    pub patch: Patch,
}

/// A creature that holds on to the quarry: the opening that is on while it does.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Latching {
    pub opening: String,
}

/// What keeps a creature moving (a motor): when it is broken the creature falls apart after `falls_in` seconds.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Motor {
    /// The weak point (`anatomy.points`) that is the motor.
    pub point: String,
    pub falls_in: f32,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Move {
    pub id: String,
    pub kind: Kind,
    pub warn: Warn,
    pub strike: Strike,
    pub latch: Hold,
    pub patch: Patch,
    pub run: Run,
    /// Before the blow (and, for a charge, before the run).
    pub windup: Vec<Beat>,
    /// After the blow, or for a charge after the run when nothing was hit and nothing was in the way.
    pub recover: Vec<Beat>,
    /// A charge that threw the quarry, and one that ran into something.
    pub after_hit: Vec<Beat>,
    pub after_block: Vec<Beat>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Stats {
    pub health: f32,
    pub damage: f32,
    pub level: i32,
    /// A word the game understands (a grade, a tier). The kit keeps it for the game.
    pub rank: String,
    /// Seconds a fallen creature is gone before it comes back, and how far the quarry must be so nobody sees it appear.
    pub return_after: f32,
    pub return_unseen: f32,
    /// Health lost each second while burning.
    pub burn_rate: f32,
    /// Seconds a fallen body takes to melt into a puddle where it stands (0: it falls on its back). The pose channel `melt` goes to 1 at once; the rig eases it.
    pub melt: f32,
}

impl Default for Stats {
    fn default() -> Self {
        Stats { health: 100.0, damage: 10.0, level: 1, rank: String::new(), return_after: 180.0, return_unseen: 40.0, burn_rate: 4.0, melt: 0.0 }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Body {
    /// Radians per second.
    pub turning: f32,
    /// Metres per second of walking towards the quarry, and of running away; the turning while it closes in.
    pub walk: f32,
    pub run_away: f32,
    pub chase_turning: f32,
    /// How wide the body is, in metres (0: the game's default).
    pub radius: f32,
}

impl Default for Body {
    fn default() -> Self {
        Body { turning: 2.0, walk: 2.6, run_away: 6.5, chase_turning: 2.6, radius: 0.0 }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Senses {
    /// Beyond this from home it loses interest.
    pub territory: f32,
    /// A calm creature stands someone nearer than `crowd_range` for `crowd_time` seconds, and then gets angry.
    pub crowd_range: f32,
    pub crowd_time: f32,
}

impl Default for Senses {
    fn default() -> Self {
        Senses { territory: 30.0, crowd_range: 3.4, crowd_time: 1.4 }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Roam {
    /// Picks a place this far from home, walks there (`walk` metres per second), and stays `stay_min` to `stay_max` seconds.
    pub near: f32,
    pub far: f32,
    pub walk: f32,
    pub stay_min: f32,
    pub stay_max: f32,
    /// How low the head hangs while it stays, and how long it walks before it gives up reaching the place.
    pub head_down: f32,
    pub give_up: f32,
}

impl Default for Roam {
    fn default() -> Self {
        Roam { near: 1.0, far: 7.0, walk: 0.9, stay_min: 2.0, stay_max: 6.0, head_down: 0.65, give_up: 7.0 }
    }
}

/// What a kind of damage does to the creature's behaviour (what its nature says is in `anatomy`): it burns, it runs, something opens.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct React {
    /// The kind of damage (`fire`).
    pub id: String,
    /// Seconds it burns afterwards.
    pub burn: f32,
    /// It runs from the quarry.
    pub flee: bool,
    /// A weak point opening that starts, and whether the body shows it (`withered`).
    pub opens: String,
    pub withers: bool,
    /// A patch laid where the creature stands (spores of a fungus that is cut).
    pub patch: Option<Patch>,
}

/// What a creature does with the life it takes (the game says what is taken; see `scripts/appetite.gobo`). Without it (`greed` 0) a creature never grows.
/// What it eats goes into a stomach of limited size and is digested at a steady pace; only the digested life becomes experience.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct Appetite {
    /// How much of the life it digests becomes experience: 1 is normal, 0.5 half, 0 it never grows.
    pub greed: f32,
    /// Days of life the stomach holds: what does not fit is lost to it.
    pub stomach: f32,
    /// Days of life digested each second.
    pub digest: f32,
    /// The share of the stomach it is born with.
    pub start: f32,
    /// Days of life to digest to go up from level 1, and how much dearer each next level is (0.25: a quarter more per level).
    pub per_level: f32,
    pub dearer: f32,
    /// How many times dearer every level is for each tier crossed (a grade): 2.5 makes each grade cost two and a half times more.
    pub grade_cost: f32,
    /// The level after which it crosses to the next tier of its rank (the game decides what a tier is). The level starts again at 1.
    pub max_level: i32,
    /// The share of health and damage each level adds.
    pub stronger: f32,
    /// The share of its body each level adds.
    pub bigger: f32,
    /// It eats the drops of life it finds on the ground (the game does the eating), within `reach` metres.
    pub eats_drops: bool,
    pub reach: f32,
    /// The stomach grows with the level (`stomach_per_level`: the share of `stomach` each level adds) and is `stomach_grade` times bigger for each tier crossed.
    /// Digestion does the same (`digest_per_level`, `digest_grade`), so a high creature, whose levels cost more, can still climb.
    pub stomach_per_level: f32,
    pub stomach_grade: f32,
    pub digest_per_level: f32,
    pub digest_grade: f32,
    /// Below this share of the stomach it is hungry (`starving_below`: very hungry); from `full_at` on it is fed (`stuffed_at`: it can hold no more).
    pub hungry_below: f32,
    pub starving_below: f32,
    pub full_at: f32,
    pub stuffed_at: f32,
    /// A life drop that has lain this many seconds on the ground draws it from `lure_range` metres (only for a creature that `eats_drops`).
    pub lure_after: f32,
    pub lure_range: f32,
    /// How clever the species is: "simple" (Normal and one state of its own), "medium" (Normal, Hungry and Fed, each with its way of fighting) or "complex"
    /// (all three, with substates, and a second step from the grade `clever_from` up). Empty: not checked. The game reads it for what the creature drops (`life_factor`).
    pub cleverness: String,
    /// The grade (a name the game uses: "Iron") from which a complex species is cleverer (`appetite::clever`); empty: never.
    pub clever_from: String,
    /// How many times the life it drops: the cleverer the species, the more.
    pub life_factor: f32,
    /// And how many times more again once a complex one has reached `clever_from`.
    pub clever_life_factor: f32,
    /// How it behaves in each state (and the substates inside). `normal` is its usual self; `protecting_children` and `in_band` are declared for later.
    /// A creature that grows needs its own `hungry` or `fed`.
    pub states: States,
}

/// The parent states of a creature and what each does to it.
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct States {
    pub normal: Manner,
    pub hungry: Manner,
    pub fed: Manner,
    pub protecting_children: Manner,
    pub in_band: Manner,
}

/// What a trigger of a substate looks at.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trigger {
    /// No trigger: the manner of the state itself (or a substate that only the game picks).
    #[default]
    Always,
    /// The stomach is nearly empty (below `starving_below`).
    Starving,
    /// The stomach is nearly full (from `stuffed_at`).
    Stuffed,
    /// It holds enough to cross to the next tier (a grade).
    Crossing,
    /// It has lost more than half of its health.
    Wounded,
}

/// What a creature does while it is in a state or a substate.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Behaviour {
    /// What the species does.
    #[default]
    Usual,
    /// It goes to the deepest part of its zone and stays there, digesting (when calm).
    Withdraw,
    /// It runs from the quarry instead of fighting.
    Flee,
}

/// The way of a state or of a substate. Numbers multiply what the data has in `body`, `roam` and `senses` (1 changes nothing).
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Manner {
    /// Substates only: its name, and when it is on (the first one that holds wins).
    pub id: String,
    pub when: Trigger,
    /// Walking pace.
    pub pace: f32,
    /// How many times later it gets angry at who crowds it.
    pub temper: f32,
    /// How far it roams from home.
    pub range: f32,
    /// How far from home it chases before it gives up.
    pub chase: f32,
    /// How long it stays still when it roams.
    pub stay: f32,
    /// How far it takes a drop from the ground.
    pub reach: f32,
    /// How long a latching creature (a leech) holds on: 1 until it is shaken off; less, it lets go after that share of the `every` of its latch.
    pub grip: f32,
    /// The way it fights, for the species to read (`appetite::style`); empty: as always.
    pub style: String,
    pub behaviour: Behaviour,
    /// The substates (only in a parent state).
    pub subs: Vec<Manner>,
}

impl Default for Manner {
    fn default() -> Self {
        Manner { id: String::new(), when: Trigger::Always, pace: 1.0, temper: 1.0, range: 1.0, chase: 1.0, stay: 1.0, reach: 1.0, grip: 1.0, style: String::new(), behaviour: Behaviour::Usual, subs: Vec::new() }
    }
}

impl Default for Appetite {
    fn default() -> Self {
        Appetite {
            greed: 0.0,
            stomach: 6.0,
            digest: 0.01,
            start: 0.3,
            per_level: 3.0,
            dearer: 0.25,
            grade_cost: 2.5,
            max_level: 20,
            stronger: 0.04,
            bigger: 0.012,
            eats_drops: false,
            reach: 2.5,
            stomach_per_level: 0.12,
            stomach_grade: 2.2,
            digest_per_level: 0.2,
            digest_grade: 2.2,
            hungry_below: 0.1,
            starving_below: 0.02,
            full_at: 0.6,
            stuffed_at: 0.9,
            lure_after: 20.0,
            lure_range: 40.0,
            cleverness: String::new(),
            clever_from: String::new(),
            life_factor: 1.0,
            clever_life_factor: 1.0,
            states: States::default(),
        }
    }
}

/// How a grade shows on the body, from the grade `from` up (until a look of a higher grade takes over): the body grows by `scale`, and the `marks` are put on its bones (the game draws them).
/// A mark with a `part` is a piece of the body that can break: it goes when a blow lands on the weak point `point`.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Look {
    /// The grade it starts at ("Gold").
    pub from: String,
    /// How much bigger the whole body is (1.6 to 2 for Gold).
    pub scale: f32,
    pub marks: Vec<LookMark>,
}

/// A piece added to a body: a `shape` ("cone", "ball", "block") on the bone named `bone` of the prefab, `at` (in the bone's space), turned by `tilt` (radians about x, y, z) and stretched to `size`;
/// `lit` makes it glow by itself.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct LookMark {
    pub id: String,
    pub bone: String,
    pub shape: String,
    pub at: [f32; 3],
    pub tilt: [f32; 3],
    pub size: [f32; 3],
    pub colour: [f32; 3],
    pub lit: bool,
    /// The name of the piece of the body this is, when it can break ("tusk"), and the id of the weak point of the `anatomy` that breaks it ("head").
    pub part: String,
    pub point: String,
}

impl Default for LookMark {
    fn default() -> Self {
        LookMark { id: String::new(), bone: "Body".into(), shape: "cone".into(), at: [0.0; 3], tilt: [0.0; 3], size: [0.1; 3], colour: [1.0; 3], lit: false, part: String::new(), point: String::new() }
    }
}

/// The grades of a game's table, first to last (a `Look` starts at one of them).
const GRADES: [&str; 8] = ["Copper", "Iron", "Bronze", "Silver", "Gold", "Diamond", "Emerald", "Platinum"];

fn check_looks(looks: &[Look]) -> Result<(), String> {
    for (i, look) in looks.iter().enumerate() {
        if !GRADES.contains(&look.from.as_str()) {
            return Err(format!("look {i}: `from` is `{}`, not one of {}", look.from, GRADES.join(", ")));
        }
        if looks.iter().take(i).any(|other| other.from == look.from) {
            return Err(format!("two looks start at `{}`", look.from));
        }
        if look.scale <= 0.0 {
            return Err(format!("the look from `{}` needs a `scale` above 0 (1 is the size it has)", look.from));
        }
        for (k, m) in look.marks.iter().enumerate() {
            if m.id.is_empty() || m.bone.is_empty() {
                return Err(format!("mark {k} of the look from `{}` needs an `id` and a `bone`", look.from));
            }
            if look.marks.iter().take(k).any(|other| other.id == m.id) {
                return Err(format!("two marks of the look from `{}` are called `{}`", look.from, m.id));
            }
            if !matches!(m.shape.as_str(), "cone" | "ball" | "block") {
                return Err(format!("mark `{}`: `shape` is cone, ball or block, not `{}`", m.id, m.shape));
            }
            if m.part.is_empty() != m.point.is_empty() {
                return Err(format!("mark `{}`: `part` and `point` go together (a piece that breaks names the weak point that breaks it)", m.id));
            }
        }
    }
    Ok(())
}

/// The `kit` section of a creature asset.
#[derive(Asset, TypePath, Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Kit {
    /// How its grades show on the body (see `Look`), from the lowest `from` to the highest.
    pub look: Vec<Look>,
    pub stats: Stats,
    pub body: Body,
    pub senses: Senses,
    pub roam: Roam,
    pub reacts: Vec<React>,
    pub moves: Vec<Move>,
    pub appetite: Appetite,
    pub trail: Option<Trail>,
    pub latch: Option<Latching>,
    pub motor: Option<Motor>,
    /// The patch a melting body (`stats.melt`) leaves where it stood: the game lays it with `patches::lay(creature, "puddle", at)` when the body has melted.
    pub puddle: Option<Patch>,
    /// The same data as `serde_json`, which scripts read by path. Made when the file is read.
    #[serde(skip)]
    pub json: serde_json::Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Values {
    kit: Kit,
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: Values,
}

fn check_beats(id: &str, phase: &str, beats: &[Beat]) -> Result<(), String> {
    for beat in beats {
        if beat.repeat == 0 {
            return Err(format!("move `{id}`: a beat of `{phase}` repeats 0 times"));
        }
        if beat.wait < 0.0 {
            return Err(format!("move `{id}`: a beat of `{phase}` waits a negative time"));
        }
    }
    Ok(())
}

/// Reads the text of a `.data.ron` of type `Creature`: its `kit` section.
pub fn read(text: &str) -> Result<Kit, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.r#type != "Creature" {
        return Err(format!("its type is `{}`, not `Creature`", file.r#type));
    }
    let mut kit = file.values.kit;
    for (i, m) in kit.moves.iter().enumerate() {
        if m.id.is_empty() {
            return Err(format!("move {i} has no `id`"));
        }
        if kit.moves.iter().take(i).any(|other| other.id == m.id) {
            return Err(format!("two moves are called `{}`", m.id));
        }
        if m.kind == Kind::Charge && (m.run.speed <= 0.0 || m.run.length <= 0.0) {
            return Err(format!("the charge `{}` needs a `run` with a `speed` and a `length`", m.id));
        }
        if m.kind != Kind::Charge && m.run.speed != 0.0 {
            return Err(format!("`{}` has a `run` but is not a Charge", m.id));
        }
        if !matches!(m.kind, Kind::Charge | Kind::Latch | Kind::Call) && !m.windup.iter().chain(&m.recover).any(|b| b.strike) {
            return Err(format!("`{}` never strikes: one beat needs `strike: true`", m.id));
        }
        if m.warn.shape == Shape::None && m.windup.iter().any(|b| b.warn) {
            return Err(format!("`{}` has a beat that shows a warning, but its `warn` has no shape", m.id));
        }
        for (phase, beats) in [("windup", &m.windup), ("recover", &m.recover), ("after_hit", &m.after_hit), ("after_block", &m.after_block)] {
            check_beats(&m.id, phase, beats)?;
        }
    }
    check_states(&kit.appetite)?;
    check_looks(&kit.look)?;
    kit.json = serde_json::to_value(&kit).map_err(|e| e.to_string())?;
    Ok(kit)
}

/// A creature that grows has a way of its own when it is hungry or when it is fed (its Normal is the species itself); a substate has a name.
fn check_states(a: &Appetite) -> Result<(), String> {
    if a.greed > 0.0 && a.states.hungry == Manner::default() && a.states.fed == Manner::default() {
        return Err("`appetite.states` needs a `hungry` or a `fed` of its own (a creature that grows behaves differently when it is hungry or fed)".into());
    }
    check_cleverness(a)?;
    for (name, parent) in [("normal", &a.states.normal), ("hungry", &a.states.hungry), ("fed", &a.states.fed), ("protecting_children", &a.states.protecting_children), ("in_band", &a.states.in_band)] {
        for (i, sub) in parent.subs.iter().enumerate() {
            if sub.id.is_empty() {
                return Err(format!("substate {i} of `{name}` has no `id`"));
            }
            if parent.subs.iter().take(i).any(|other| other.id == sub.id) {
                return Err(format!("two substates of `{name}` are called `{}`", sub.id));
            }
            if !sub.subs.is_empty() {
                return Err(format!("`{}` is a substate: it cannot have substates", sub.id));
            }
        }
    }
    Ok(())
}

/// What each level of cleverness asks of the data (vault: Monstros e grades, "Quão esperto é cada bicho").
fn check_cleverness(a: &Appetite) -> Result<(), String> {
    let own = |m: &Manner| !m.style.is_empty() || m.behaviour != Behaviour::Usual;
    let (hungry, fed) = (own(&a.states.hungry), own(&a.states.fed));
    match a.cleverness.as_str() {
        "" => Ok(()),
        "simple" if hungry != fed => Ok(()),
        "simple" => Err("a simple creature has Normal and ONE state of its own with a `style` (hungry or fed, not both)".into()),
        "medium" if hungry && fed => Ok(()),
        "medium" => Err("a medium creature needs a `style` (or a behaviour) in both `hungry` and `fed`".into()),
        "complex" if hungry && fed && !a.states.hungry.subs.is_empty() && !a.states.fed.subs.is_empty() && !a.clever_from.is_empty() => Ok(()),
        "complex" => Err("a complex creature needs `hungry` and `fed` with a `style` and substates each, and a `clever_from` grade".into()),
        other => Err(format!("`cleverness` is simple, medium or complex, not `{other}`")),
    }
}

#[derive(Default, TypePath)]
struct KitLoader;

impl AssetLoader for KitLoader {
    type Asset = Kit;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Kit, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// On a creature: its kit data.
#[derive(Component, Debug)]
pub struct KitData {
    pub handle: Handle<Kit>,
    pub path: String,
}

/// Looks a dotted path up in the data. A list is entered by the `id` of an element or by its number.
pub fn lookup<'a>(json: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut at = json;
    for step in path.split('.').filter(|s| !s.is_empty()) {
        at = match at {
            serde_json::Value::Object(map) => map.get(step)?,
            serde_json::Value::Array(items) => match step.parse::<usize>() {
                Ok(i) => items.get(i)?,
                Err(_) => items.iter().find(|item| item.get("id").and_then(|v| v.as_str()) == Some(step))?,
            },
            _ => return None,
        };
    }
    Some(at)
}

fn kit_of(world: &World, e: EntityId) -> Option<&Kit> {
    let data = world.get::<KitData>(Entity::from_bits(e.0))?;
    world.resource::<Assets<Kit>>().get(&data.handle)
}

fn found<'a>(world: &'a World, e: EntityId, path: &str) -> Option<&'a serde_json::Value> {
    lookup(&kit_of(world, e)?.json, path).filter(|v| !v.is_null())
}

/// What a creature remembers of each one who hurt it.
#[derive(Component, Debug, Default)]
pub struct Grudges {
    pub list: Vec<Grudge>,
}

#[derive(Debug, Clone)]
pub struct Grudge {
    pub who: Entity,
    /// All the health this one took from it.
    pub total: f64,
    /// The same, fading: half of it is gone every `FADES_IN` seconds since `at`.
    recent: f64,
    at: f64,
}

/// Seconds in which the heat of a blow halves.
const FADES_IN: f64 = 6.0;

impl Grudge {
    fn heat(&self, now: f64) -> f64 {
        self.recent * 0.5f64.powf((now - self.at).max(0.0) / FADES_IN)
    }
}

impl Grudges {
    pub fn blame(&mut self, who: Entity, amount: f64, now: f64) {
        if amount <= 0.0 || !amount.is_finite() {
            return;
        }
        match self.list.iter_mut().find(|g| g.who == who) {
            Some(g) => {
                (g.recent, g.at) = (g.heat(now) + amount, now);
                g.total += amount;
            }
            None => self.list.push(Grudge { who, total: amount, recent: amount, at: now }),
        }
    }
    pub fn heat(&self, who: Entity, now: f64) -> f64 {
        self.list.iter().find(|g| g.who == who).map_or(0.0, |g| g.heat(now))
    }
    /// The part of the harm that one did, 0 to 1. The parts of everybody add up to 1.
    pub fn share(&self, who: Entity) -> f64 {
        let all: f64 = self.list.iter().map(|g| g.total).sum();
        let own = self.list.iter().find(|g| g.who == who).map_or(0.0, |g| g.total);
        if all > 0.0 { own / all } else { 0.0 }
    }
}

/// The paths of every patch the data describes, in the order of the data: two copies of the same data agree on the numbers.
pub fn patch_paths(kit: &Kit) -> Vec<String> {
    let mut paths = vec!["trail.patch".to_string(), "puddle".to_string()];
    paths.extend(kit.moves.iter().map(|m| format!("moves.{}.patch", m.id)));
    paths.extend(kit.reacts.iter().map(|r| format!("reacts.{}.patch", r.id)));
    paths
}

fn now(world: &World) -> f64 {
    world.get_resource::<Time>().map_or(0.0, |t| t.elapsed_secs_f64())
}

/// The `creaturekit` module: what scripts can call.
pub struct Api;
#[gobo::module(name = "creaturekit", ctx = HostCtx)]
impl Api {
    /// Gives a creature its kit data (a `.data.ron` of type `Creature` with a `kit` section).
    pub fn attach(ctx: &mut HostCtx, e: EntityId, path: String) {
        let handle = ctx.world().resource::<AssetServer>().load::<Kit>(path.clone());
        if let Ok(mut owner) = ctx.world().get_entity_mut(Entity::from_bits(e.0)) {
            owner.insert(KitData { handle, path });
        }
    }
    /// The path the creature's data was attached from (for the other packages that read the same file), empty before `attach`.
    pub fn path(ctx: &mut HostCtx, e: EntityId) -> String {
        ctx.world().get::<KitData>(Entity::from_bits(e.0)).map(|d| d.path.clone()).unwrap_or_default()
    }
    /// Has the data loaded?
    pub fn ready(ctx: &mut HostCtx, e: EntityId) -> bool {
        kit_of(ctx.world(), e).is_some()
    }
    /// A number of the data by dotted path (`stats.health`, `moves.charge.run.speed`); 0 when it is not there.
    pub fn number(ctx: &mut HostCtx, e: EntityId, path: String) -> f64 {
        found(ctx.world(), e, &path).and_then(|v| v.as_f64()).unwrap_or(0.0)
    }
    /// A word of the data (`stats.rank`, `moves.charge.kind`); empty when it is not there.
    pub fn text(ctx: &mut HostCtx, e: EntityId, path: String) -> String {
        found(ctx.world(), e, &path).and_then(|v| v.as_str()).map(str::to_string).unwrap_or_default()
    }
    /// A yes or no of the data.
    pub fn flag(ctx: &mut HostCtx, e: EntityId, path: String) -> bool {
        found(ctx.world(), e, &path).and_then(|v| v.as_bool()).unwrap_or(false)
    }
    /// Is there anything at this path (a channel of a pose that is set, a move)?
    pub fn has(ctx: &mut HostCtx, e: EntityId, path: String) -> bool {
        found(ctx.world(), e, &path).is_some()
    }
    /// The place of an element in a list of the data by its `id` (-1: there is none): an event carries the number of a move, the paths take it as they take the id.
    pub fn index(ctx: &mut HostCtx, e: EntityId, list: String, id: String) -> i64 {
        let items = found(ctx.world(), e, &list).and_then(|v| v.as_array());
        items.and_then(|a| a.iter().position(|item| item.get("id").and_then(|v| v.as_str()) == Some(&id))).map_or(-1, |i| i as i64)
    }
    /// The number of a patch of the data by its path (-1: the data has none there), and the path back from the number: both sides of a game over a network read the same data.
    pub fn patch_index(ctx: &mut HostCtx, e: EntityId, path: String) -> i64 {
        kit_of(ctx.world(), e).and_then(|kit| patch_paths(kit).iter().position(|p| *p == path)).map_or(-1, |i| i as i64)
    }
    pub fn patch_path(ctx: &mut HostCtx, e: EntityId, index: i64) -> String {
        kit_of(ctx.world(), e).and_then(|kit| patch_paths(kit).get(usize::try_from(index).ok()?).cloned()).unwrap_or_default()
    }

    // ---- who did it

    /// Who set off the event being handled (the creature itself when nobody did: a system, a test).
    pub fn cause(ctx: &mut HostCtx, e: EntityId) -> EntityId {
        ctx.cause().map_or(e, |who| EntityId(who.to_bits()))
    }
    /// Did the event being handled come from another process (the real creature, of which this one is the puppet)?
    pub fn received(ctx: &mut HostCtx) -> bool {
        ctx.received()
    }
    /// The creature remembers that `who` took `amount` of its health.
    pub fn blame(ctx: &mut HostCtx, e: EntityId, who: EntityId, amount: f64) {
        let now = now(ctx.world());
        let Ok(mut creature) = ctx.world().get_entity_mut(Entity::from_bits(e.0)) else { return };
        creature.entry::<Grudges>().or_default().get_mut().blame(Entity::from_bits(who.0), amount, now);
    }
    /// How much health this one took from it lately (half of it is forgotten every 6 seconds).
    pub fn grudge(ctx: &mut HostCtx, e: EntityId, who: EntityId) -> f64 {
        let now = now(ctx.world());
        ctx.world().get::<Grudges>(Entity::from_bits(e.0)).map_or(0.0, |g| g.heat(Entity::from_bits(who.0), now))
    }
    /// The part of all the harm done to it that this one did, 0 to 1 (0 when nobody is to blame).
    pub fn share(ctx: &mut HostCtx, e: EntityId, who: EntityId) -> f64 {
        ctx.world().get::<Grudges>(Entity::from_bits(e.0)).map_or(0.0, |g| g.share(Entity::from_bits(who.0)))
    }
    /// It forgets who hurt it (it came back to life).
    pub fn forget(ctx: &mut HostCtx, e: EntityId) {
        if let Ok(mut creature) = ctx.world().get_entity_mut(Entity::from_bits(e.0)) {
            creature.remove::<Grudges>();
        }
    }
    /// How many elements a list has (`moves`, `moves.charge.windup`).
    pub fn count(ctx: &mut HostCtx, e: EntityId, path: String) -> i64 {
        found(ctx.world(), e, &path).and_then(|v| v.as_array()).map_or(0, |a| a.len() as i64)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.creature-kit: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(Api::module());
        app.init_asset::<Kit>().init_asset_loader::<KitLoader>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `creaturekit` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.creature-kit (made by `cargo test` in crate/): the creaturekit module.\n{}", Api::module().goboi())
}
