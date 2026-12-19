//! The language of the Hours: the data of a seal and the rules (heat, power, load, stability, circles).
//! A port of `lingua.js` of the vault (`_ferramentas/magia-horas`), number for number: the tests compare them with what that file
//! gives. A seal is a candle: a spark lights a wick, and while it burns the Hour written in the middle happens.

/// Declares an enum of ids with its text form (`id`, `parse`, `ALL`).
macro_rules! ids {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            /// The id used in seal text and in scripts.
            pub fn id(self) -> &'static str { match self { $($name::$variant => $text),+ } }
            pub fn parse(text: &str) -> Option<$name> { match text { $($text => Some($name::$variant),)+ _ => None } }
        }
    };
}

ids! {
    /// The twelve Hours, in dial order (the hour of the day is `hour_of_day`).
    Hour {
        Shadow = "shadow", Mire = "mire", Frost = "frost", Haste = "haste", Vigour = "vigour", Bond = "bond",
        Light = "light", Wind = "wind", Ember = "ember", Halt = "halt", Poison = "poison", Void = "void",
    }
}
ids! { Verb { Give = "give", Take = "take", Swap = "swap", Guard = "guard", See = "see" } }
ids! { Grade { Mild = "mild", Normal = "normal", Strong = "strong" } }
ids! { Matter { Tallow = "tallow", Salt = "salt", Ash = "ash", Bone = "bone", Sap = "sap", Blood = "blood", Iron = "iron", Smoke = "smoke", Water = "water" } }
ids! { Form { Point = "point", Line = "line", Fan = "fan", Ring = "ring", Disc = "disc", Sphere = "sphere", Wall = "wall", Mantle = "mantle", Figure = "figure" } }
ids! { Size { Small = "small", Normal = "normal", Wide = "wide", Vast = "vast" } }
ids! { Wick { Flash = "flash", Short = "short", Medium = "medium", Long = "long", Vigil = "vigil" } }
ids! { Number { One = "one", Two = "two", Three = "three", Split = "split", Leap = "leap" } }
ids! { Path { Still = "still", Straight = "straight", To = "to", Seek = "seek", Orbit = "orbit", Follow = "follow", Return = "return", Bounce = "bounce", Wander = "wander" } }
ids! { Speed { Slow = "slow", Normal = "normal", Fast = "fast" } }
ids! { Force { Spread = "spread", Focus = "focus", Spin = "spin", Raise = "raise", Settle = "settle" } }
ids! { Rhythm { Steady = "steady", Drops = "drops", Growing = "growing", Fading = "fading", Burst = "burst" } }
ids! { Anchor { Hand = "hand", Myself = "self", Gaze = "gaze", Ground = "ground", Nearest = "nearest", Marked = "marked", Named = "named", Object = "object" } }
ids! { Filter { All = "all", Enemies = "enemies", Allies = "allies", Living = "living", Dead = "dead", Things = "things", Others = "others" } }
ids! { Spark { Now = "now", Step = "step", Touch = "touch", Hurt = "hurt", Word = "word", Death = "death", Sight = "sight" } }
ids! { LinkKind { End = "end", Hit = "hit", Drop = "drop" } }
ids! {
    /// How the hand wrote it: cursive is quick (less stable), illuminated has art (more stable, slow).
    Mode { Formal = "formal", Cursive = "cursive", Illuminated = "illuminated" }
}

impl Hour {
    /// The hour of the day of its region (Shadow 0, Mire 2, ..., Void 22).
    pub fn hour_of_day(self) -> i32 {
        self as i32 * 2
    }
    /// The same rune turned over: it cancels the state of the other.
    pub fn opposite(self) -> Hour {
        use Hour::*;
        match self {
            Shadow => Light,
            Mire => Wind,
            Frost => Ember,
            Haste => Halt,
            Vigour => Poison,
            Bond => Void,
            Light => Shadow,
            Wind => Mire,
            Ember => Frost,
            Halt => Haste,
            Poison => Vigour,
            Void => Bond,
        }
    }
    /// The next Hour round the dial (`step` 1) or the one before (`step` -1).
    pub fn neighbour(self, step: i32) -> Hour {
        let n = Hour::ALL.len() as i32;
        Hour::ALL[((self as i32 + step).rem_euclid(n)) as usize]
    }
    /// The region of the Dial that lives in this hour.
    pub fn region(self) -> &'static str {
        use Hour::*;
        match self {
            Shadow => "Velária",
            Mire => "Charco Mudo",
            Frost => "Última Estrela",
            Haste => "Orvalho",
            Vigour => "Anéis",
            Bond => "Salina",
            Light => "Zênite",
            Wind => "Sesta",
            Ember => "Fornalha",
            Halt => "Ponteiro",
            Poison => "Lusco",
            Void => "Maré Baixa",
        }
    }
    /// Damage per point of power (Vigour is negative: it heals).
    pub fn damage_weight(self) -> f64 {
        use Hour::*;
        match self {
            Shadow | Haste | Bond | Halt => 0.0,
            Mire => 0.8,
            Frost => 0.7,
            Vigour => -1.0,
            Light => 0.5,
            Wind | Void => 0.4,
            Ember => 1.0,
            Poison => 0.3,
        }
    }
    /// A strong state of this Hour takes control away (Dread, Rooted, Frozen, Blinded, Knocked down, Halted): they share one breath of immunity.
    pub fn takes_control(self) -> bool {
        use Hour::*;
        matches!(self, Shadow | Mire | Frost | Light | Wind | Halt)
    }
    pub fn name(self) -> &'static str {
        use Hour::*;
        match self {
            Shadow => "Shadow",
            Mire => "Mire",
            Frost => "Frost",
            Haste => "Haste",
            Vigour => "Vigour",
            Bond => "Bond",
            Light => "Light",
            Wind => "Wind",
            Ember => "Ember",
            Halt => "Halt",
            Poison => "Poison",
            Void => "Void",
        }
    }
    /// What it does to a creature that has gathered 10 (light) or 30 (strong) of its saturation.
    pub fn state(self, level: Level) -> &'static str {
        use Hour::*;
        let (light, strong) = match self {
            Shadow => ("Veiled: sees and is seen at half the distance", "Dread: flees for 2 s"),
            Mire => ("Bogged: 40% slower to move", "Rooted for 2.5 s"),
            Frost => ("Chilled: 30% slower", "Frozen for 1.5 s (a break does 50% more impact)"),
            Haste => ("Hastened: 25% faster, and its states run faster too", "Frenzy: 50% faster, states twice as fast"),
            Vigour => ("Regrowth: heals little by little", "Hale: extra maximum life for a while"),
            Bond => ("Marked: becomes the anchor \"the marked one\"", "Bound: held to a point, shares the damage with its pair"),
            Light => ("Dazzled: misses more", "Blinded for 2 s"),
            Wind => ("Pushed", "Knocked down for 1 s"),
            Ember => ("Burning: damage for 3 s", "Blaze: passes to whoever touches"),
            Halt => ("Slowed: 30% slower in everything, its states too", "Halted for 2 s: cannot act and takes nothing"),
            Poison => ("Poisoned: long damage", "Rotten: heals only half, the flesh spoils"),
            Void => ("Silenced: cannot cast or call", "Undone: loses all states and bonds"),
        };
        match level {
            Level::None => "",
            Level::Light => light,
            Level::Strong => strong,
        }
    }
}

/// How far an Hour has got on a creature.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    None,
    Light,
    Strong,
}

impl Level {
    pub fn id(self) -> &'static str {
        match self {
            Level::None => "none",
            Level::Light => "light",
            Level::Strong => "strong",
        }
    }
    pub fn parse(text: &str) -> Option<Level> {
        [Level::None, Level::Light, Level::Strong].into_iter().find(|l| l.id() == text)
    }
    /// Saturation 10 makes the light state, 30 the strong one.
    pub fn of(saturation: f64) -> Level {
        if saturation >= STRONG_AT {
            Level::Strong
        } else if saturation >= LIGHT_AT {
            Level::Light
        } else {
            Level::None
        }
    }
}

/// Saturation needed for the light state of an Hour, and for the strong one.
pub const LIGHT_AT: f64 = 10.0;
pub const STRONG_AT: f64 = 30.0;
/// Saturation starts to fall this many seconds after the last touch, then by `DECAY_PER_SECOND`.
pub const DECAY_DELAY: f64 = 2.0;
pub const DECAY_PER_SECOND: f64 = 2.0;
/// After a strong state that takes control away, all of them are refused for this long.
pub const CONTROL_IMMUNITY: f64 = 6.0;

/// The saturation left after `dt` more seconds, `since_touch` seconds after the last touch.
pub fn saturation_after(saturation: f64, since_touch: f64, dt: f64) -> f64 {
    let falling = (since_touch + dt - DECAY_DELAY).max(0.0) - (since_touch - DECAY_DELAY).max(0.0);
    (saturation - falling * DECAY_PER_SECOND).max(0.0)
}

/// The same Hour on the same target again within 10 s gives half, then a quarter (`repeats`: how many came before).
pub fn callus(repeats: u32) -> f64 {
    match repeats {
        0 => 1.0,
        1 => 0.5,
        _ => 0.25,
    }
}

impl Verb {
    fn cost(self) -> f64 {
        match self {
            Verb::Give => 1.0,
            Verb::Take => 0.8,
            Verb::Swap => 1.15,
            Verb::Guard => 1.1,
            Verb::See => 0.5,
        }
    }
    fn weight(self) -> i32 {
        if self == Verb::Swap { 2 } else { 1 }
    }
}

impl Grade {
    fn base(self) -> f64 {
        match self {
            Grade::Mild => 6.0,
            Grade::Normal => 10.0,
            Grade::Strong => 17.0,
        }
    }
    fn cost(self) -> f64 {
        match self {
            Grade::Mild => 0.6,
            Grade::Normal => 1.0,
            Grade::Strong => 1.75,
        }
    }
    fn weight(self) -> i32 {
        i32::from(self == Grade::Strong)
    }
}

impl Matter {
    /// The Hours it likes.
    pub fn likes(self) -> &'static [Hour] {
        use Hour::*;
        match self {
            Matter::Tallow => &[Ember, Halt],
            Matter::Salt => &[Bond, Mire],
            Matter::Ash => &[Ember, Shadow],
            Matter::Bone => &[Bond, Shadow],
            Matter::Sap => &[Vigour, Poison],
            Matter::Blood => &[Bond, Vigour, Poison],
            Matter::Iron => &[Mire, Ember, Frost],
            Matter::Smoke => &[Shadow, Wind],
            Matter::Water => &[Frost, Haste],
        }
    }
    /// The Hours it fights with.
    pub fn fights(self) -> &'static [Hour] {
        use Hour::*;
        match self {
            Matter::Tallow => &[Frost],
            Matter::Salt => &[Vigour],
            Matter::Ash => &[Wind],
            Matter::Bone => &[Vigour],
            Matter::Sap => &[Ember],
            Matter::Blood => &[Void],
            Matter::Iron => &[Wind],
            Matter::Smoke => &[Mire],
            Matter::Water => &[Ember],
        }
    }
}

impl Form {
    fn area(self) -> f64 {
        match self {
            Form::Point | Form::Mantle | Form::Figure => 1.0,
            Form::Line | Form::Wall => 2.0,
            Form::Fan | Form::Ring => 2.5,
            Form::Disc => 3.0,
            Form::Sphere => 3.5,
        }
    }
    fn cost(self) -> f64 {
        match self {
            Form::Point => 8.0,
            Form::Line => 11.0,
            Form::Fan | Form::Ring | Form::Wall => 12.0,
            Form::Disc => 13.0,
            Form::Sphere => 14.0,
            Form::Mantle => 9.0,
            Form::Figure => 16.0,
        }
    }
    fn weight(self) -> i32 {
        if self == Form::Figure { 3 } else { 1 }
    }
}

impl Size {
    fn area(self) -> f64 {
        match self {
            Size::Small => 0.5,
            Size::Normal => 1.0,
            Size::Wide => 2.0,
            Size::Vast => 4.0,
        }
    }
    fn cost(self) -> f64 {
        match self {
            Size::Small => 0.9,
            Size::Normal => 1.0,
            Size::Wide => 1.3,
            Size::Vast => 1.7,
        }
    }
    fn weight(self) -> i32 {
        i32::from(self != Size::Normal)
    }
}

impl Wick {
    /// Seconds it burns.
    pub fn seconds(self) -> f64 {
        match self {
            Wick::Flash => 0.0,
            Wick::Short => 3.0,
            Wick::Medium => 8.0,
            Wick::Long => 20.0,
            Wick::Vigil => 60.0,
        }
    }
    /// How much of the power a target gets over the whole time (a longer wick gives more, spread thinner).
    fn duration_factor(self) -> f64 {
        match self {
            Wick::Flash => 1.0,
            Wick::Short => 1.5,
            Wick::Medium => 2.2,
            Wick::Long => 3.0,
            Wick::Vigil => 4.0,
        }
    }
    fn cost(self) -> f64 {
        match self {
            Wick::Flash => 1.0,
            Wick::Short => 1.45,
            Wick::Medium => 2.1,
            Wick::Long => 2.9,
            Wick::Vigil => 4.0,
        }
    }
    fn weight(self) -> i32 {
        self as i32
    }
    /// One step shorter (-1) or longer (+1) on the wick scale (a misreading); `None` at the ends.
    pub fn step(self, by: i32) -> Option<Wick> {
        let i = self as i32 + by;
        (0..Wick::ALL.len() as i32).contains(&i).then(|| Wick::ALL[i as usize])
    }
}

impl Number {
    pub fn output(self) -> f64 {
        match self {
            Number::One => 1.0,
            Number::Two => 1.8,
            Number::Three => 2.5,
            Number::Split => 1.2,
            Number::Leap => 1.9,
        }
    }
    fn cost(self) -> f64 {
        match self {
            Number::One => 1.0,
            Number::Two => 1.85,
            Number::Three => 2.6,
            Number::Split => 1.3,
            Number::Leap => 1.9,
        }
    }
    fn weight(self) -> i32 {
        match self {
            Number::One => 0,
            Number::Two | Number::Split | Number::Leap => 2,
            Number::Three => 3,
        }
    }
}

impl Path {
    fn output(self) -> f64 {
        match self {
            Path::Still | Path::Straight => 1.0,
            Path::To => 1.1,
            Path::Seek => 1.25,
            Path::Orbit | Path::Follow => 1.1,
            Path::Return => 1.4,
            Path::Bounce => 1.45,
            Path::Wander => 0.85,
        }
    }
    fn cost(self) -> f64 {
        match self {
            Path::Still | Path::Straight => 1.0,
            Path::To => 1.1,
            Path::Seek => 1.3,
            Path::Orbit | Path::Follow => 1.15,
            Path::Return => 1.5,
            Path::Bounce => 1.6,
            Path::Wander => 0.9,
        }
    }
    fn weight(self) -> i32 {
        match self {
            Path::Still => 0,
            Path::Seek => 2,
            _ => 1,
        }
    }
}

impl Speed {
    fn cost(self) -> f64 {
        match self {
            Speed::Slow => 0.95,
            Speed::Normal => 1.0,
            Speed::Fast => 1.1,
        }
    }
    fn weight(self) -> i32 {
        i32::from(self != Speed::Normal)
    }
}

impl Force {
    fn cost(self) -> f64 {
        match self {
            Force::Spread | Force::Spin => 1.1,
            Force::Focus => 1.25,
            Force::Raise | Force::Settle => 1.05,
        }
    }
}

impl Rhythm {
    fn weight(self) -> i32 {
        i32::from(self != Rhythm::Steady)
    }
}

impl Anchor {
    fn cost(self) -> f64 {
        match self {
            Anchor::Hand | Anchor::Object | Anchor::Myself => 1.0,
            Anchor::Gaze | Anchor::Ground | Anchor::Marked => 1.1,
            Anchor::Nearest => 1.05,
            Anchor::Named => 1.2,
        }
    }
    fn weight(self) -> i32 {
        match self {
            Anchor::Hand => 0,
            Anchor::Named => 2,
            _ => 1,
        }
    }
}

impl Filter {
    fn cost(self) -> f64 {
        match self {
            Filter::All => 1.0,
            Filter::Enemies | Filter::Allies => 1.15,
            Filter::Living | Filter::Dead | Filter::Things => 1.1,
            Filter::Others => 1.05,
        }
    }
    fn weight(self) -> i32 {
        i32::from(self != Filter::All)
    }
}

impl Spark {
    fn cost(self) -> f64 {
        if self == Spark::Now { 1.0 } else { 1.2 }
    }
    fn weight(self) -> i32 {
        if self == Spark::Now { 0 } else { 2 }
    }
}

impl LinkKind {
    fn weight(self) -> i32 {
        match self {
            LinkKind::End | LinkKind::Hit => 2,
            LinkKind::Drop => 3,
        }
    }
    /// How many times the linked seal is paid for (and burns): "at the end" and "on hit" once, "each drop" once per pulse.
    fn firings(self, wick: Wick) -> f64 {
        match self {
            LinkKind::End | LinkKind::Hit => 1.0,
            LinkKind::Drop => match wick {
                Wick::Short => 3.0,
                Wick::Medium => 5.0,
                Wick::Long => 8.0,
                Wick::Vigil => 12.0,
                Wick::Flash => 1.0,
            },
        }
    }
}

/// A seal linked to another: the wick of the first one lights the next.
#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub kind: LinkKind,
    pub seal: Seal,
}

/// One seal (and the seals linked to it): everything a drawing says.
#[derive(Clone, PartialEq, Debug)]
pub struct Seal {
    pub hour: Hour,
    pub verb: Verb,
    pub grade: Grade,
    pub matter: Option<Matter>,
    pub form: Form,
    pub size: Size,
    pub wick: Wick,
    pub number: Number,
    /// `None`: the usual path of the form (a mantle follows, a disc, wall and ring stay still, the rest fly straight).
    pub path: Option<Path>,
    pub speed: Speed,
    pub force: Vec<Force>,
    pub rhythm: Rhythm,
    pub anchor: Anchor,
    pub filter: Filter,
    pub spark: Spark,
    /// A stretch of the wick left unlit: 0 none, 1 short, 2 long.
    pub delay: u8,
    /// A knot: lit until broken.
    pub knot: bool,
    pub links: Vec<Link>,
}

impl Seal {
    pub fn new(hour: Hour) -> Seal {
        Seal {
            hour,
            verb: Verb::Give,
            grade: Grade::Normal,
            matter: None,
            form: Form::Point,
            size: Size::Normal,
            wick: Wick::Flash,
            number: Number::One,
            path: None,
            speed: Speed::Normal,
            force: vec![],
            rhythm: Rhythm::Steady,
            anchor: Anchor::Hand,
            filter: Filter::All,
            spark: Spark::Now,
            delay: 0,
            knot: false,
            links: vec![],
        }
    }
    /// The path a seal has when none was drawn.
    pub fn default_path(&self) -> Path {
        match self.form {
            Form::Mantle => Path::Follow,
            Form::Disc | Form::Wall | Form::Ring => Path::Still,
            _ => Path::Straight,
        }
    }
    pub fn path(&self) -> Path {
        self.path.unwrap_or_else(|| self.default_path())
    }
    /// This seal with every default written in (the links are left alone).
    pub fn resolved(&self) -> Seal {
        let mut s = self.clone();
        s.path = Some(self.path());
        s
    }
    /// The seal and the seals chained after it, in drawing order.
    pub fn chain(&self) -> Vec<&Seal> {
        let mut out = vec![self];
        for l in &self.links {
            out.extend(l.seal.chain());
        }
        out
    }
    /// The n-th seal of the chain (0 is this one), to change.
    pub fn nth_mut(&mut self, n: usize) -> Option<&mut Seal> {
        fn walk<'a>(seal: &'a mut Seal, n: &mut usize) -> Option<&'a mut Seal> {
            if *n == 0 {
                return Some(seal);
            }
            *n -= 1;
            for l in &mut seal.links {
                if let Some(found) = walk(&mut l.seal, n) {
                    return Some(found);
                }
            }
            None
        }
        let mut n = n;
        walk(self, &mut n)
    }
}

/// The context that gives discounts: the hour of the place, a ligature, a master's hand.
#[derive(Clone, Copy, Default, Debug)]
pub struct Context {
    /// The hour of the day of the region the caster is in (Casca is 8).
    pub home_hour: Option<i32>,
    pub ligature: bool,
    pub master: bool,
}

/// What the hand brings to a seal.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    pub circle: u8,
    /// How well the strokes were drawn, 0 to 1 (from the recogniser).
    pub calligraphy: f64,
    /// The skill of art, 0 to 1 (only the illuminated mode uses it).
    pub art: f64,
    pub mode: Mode,
    /// 0 to 1: how much of the real matter was at hand (a bonus of up to 4).
    pub real_matter: f64,
    /// Runes only guessed (-8 each) and unknown (-20 each).
    pub guessed: u32,
    pub unknown: u32,
    /// The condition of a scroll or object, 0 to 100 (`None`: as new).
    pub condition: Option<f64>,
}

impl Default for Hand {
    fn default() -> Hand {
        Hand { circle: 1, calligraphy: 0.7, art: 0.0, mode: Mode::Formal, real_matter: 0.0, guessed: 0, unknown: 0, condition: None }
    }
}

/// What a Circle of the mage lets them hold.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Circle {
    pub level: i32,
    /// Breath: the load a seal can carry.
    pub breath: i32,
    pub runes: i32,
    pub seals: i32,
    /// Candles lit at once.
    pub candles: i32,
    /// The cap of power.
    pub power_cap: f64,
}

impl Circle {
    pub fn of(level: i32) -> Circle {
        Circle {
            level,
            breath: 4 + 3 * level,
            runes: 4 + 2 * level,
            seals: if level >= 7 {
                4
            } else if level >= 5 {
                3
            } else if level >= 3 {
                2
            } else {
                1
            },
            candles: 1 + level / 2,
            power_cap: f64::from(12 + 6 * level),
        }
    }
}

/// JavaScript's `Math.round` (halves go up).
pub fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// JavaScript's `+x.toFixed(digits)`.
fn fixed(x: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    round(x * k) / k
}

fn affinity(seal: &Seal, ctx: &Context) -> (i32, i32) {
    let (mut likes, mut fights) = (0, 0);
    if let Some(matter) = seal.matter {
        if matter.likes().contains(&seal.hour) {
            likes += 1;
        }
        if matter.fights().contains(&seal.hour) {
            fights += 1;
        }
        if matter == Matter::Smoke && seal.form == Form::Wall {
            fights += 1;
        }
        if matter == Matter::Iron && seal.path() == Path::Seek {
            fights += 1;
        }
    }
    if seal.force.contains(&Force::Spread) && seal.force.contains(&Force::Focus) {
        fights += 1;
    }
    if let Some(home) = ctx.home_hour {
        let h = seal.hour.hour_of_day();
        let d = (h - home + 24).rem_euclid(24).min((home - h + 24).rem_euclid(24));
        if d == 0 {
            likes += 1;
        }
        if d == 12 {
            fights += 1;
        }
    }
    (likes, fights)
}

/// How many runes a seal has (not counting the linked ones).
pub fn rune_count(seal: &Seal) -> i32 {
    let s = seal.resolved();
    let mut n = 3;
    n += i32::from(s.grade != Grade::Normal) + i32::from(s.matter.is_some()) + i32::from(s.size != Size::Normal);
    n += i32::from(s.wick != Wick::Flash) + i32::from(s.number != Number::One);
    n += i32::from(!matches!(s.path(), Path::Straight | Path::Still)) + i32::from(s.speed != Speed::Normal);
    n += s.force.len() as i32 + i32::from(s.rhythm != Rhythm::Steady) + i32::from(s.anchor != Anchor::Hand);
    n += i32::from(s.filter != Filter::All) + i32::from(s.spark != Spark::Now) + i32::from(s.delay != 0) + i32::from(s.knot);
    n
}

/// The load (weight) of one seal.
pub fn load(seal: &Seal) -> i32 {
    let s = seal.resolved();
    let mut w = 2 + s.verb.weight() + s.grade.weight() + i32::from(s.matter.is_some()) + s.form.weight() + s.size.weight() + s.wick.weight();
    w += s.number.weight() + s.path().weight() + s.speed.weight() + s.force.len() as i32 + s.rhythm.weight() + s.anchor.weight();
    w += s.filter.weight() + s.spark.weight() + i32::from(s.delay != 0) + if s.knot { 2 } else { 0 };
    if s.matter == Some(Matter::Bone) && s.form == Form::Figure {
        w -= 1;
    }
    w
}

/// The area of a seal, in units of a point.
pub fn area(seal: &Seal) -> f64 {
    let mut a = seal.form.area() * seal.size.area();
    if seal.force.contains(&Force::Spread) {
        a *= 1.8;
    }
    if seal.force.contains(&Force::Focus) {
        a *= 0.45;
    }
    a.max(0.4)
}

/// The Heat of one seal alone (the cost of casting it), never less than 5.
pub fn heat_of_seal(seal: &Seal, ctx: &Context) -> i32 {
    let s = seal.resolved();
    let (likes, _) = affinity(&s, ctx);
    let mut c = s.form.cost() * s.grade.cost() * s.size.cost() * s.wick.cost() * s.number.cost() * s.path().cost() * s.speed.cost();
    c *= s.verb.cost() * s.filter.cost() * s.anchor.cost() * s.spark.cost();
    for f in &s.force {
        c *= f.cost();
    }
    if s.knot {
        c *= (4.4 / s.wick.cost()).max(1.0);
    }
    if s.matter.is_some() {
        c *= 1.05;
    }
    if s.rhythm != Rhythm::Steady {
        c *= 1.05;
    }
    if s.delay != 0 {
        c *= 1.05;
    }
    let discount = (0.1 * f64::from(likes) + if ctx.ligature { 0.05 } else { 0.0 } + if ctx.master { 0.05 } else { 0.0 }).min(0.35);
    round(c * (1.0 - discount)).max(5.0) as i32
}

/// The Heat of a seal with its chain: each linked seal is paid for as many times as it fires, with a tenth on top.
pub fn heat(seal: &Seal, ctx: &Context) -> i32 {
    let mut h = f64::from(heat_of_seal(seal, ctx));
    let wick = seal.resolved().wick;
    for l in &seal.links {
        h += l.kind.firings(wick) * f64::from(heat(&l.seal, ctx)) * 1.1;
    }
    round(h) as i32
}

/// What a chain weighs: runes of the biggest seal, the heaviest load, the links, the number of seals.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Count {
    pub seals: i32,
    pub runes: i32,
    pub heaviest: i32,
    pub links: i32,
    pub sum: i32,
    /// The load of the chain: the heaviest seal, the weight of each link, a tenth of the others.
    pub load: i32,
}

pub fn count(seal: &Seal) -> Count {
    let mut seals = 1;
    let mut runes = rune_count(seal);
    let mut heaviest = load(seal);
    let mut links = 0;
    let mut sum = heaviest;
    for l in &seal.links {
        let k = count(&l.seal);
        seals += k.seals;
        heaviest = heaviest.max(k.heaviest);
        sum += k.sum;
        links += k.links + l.kind.weight() + 1;
        runes = runes.max(k.runes);
    }
    Count { seals, runes, heaviest, links, sum, load: round(f64::from(heaviest + links) + 0.1 * f64::from(sum - heaviest)) as i32 }
}

/// The lowest Circle that can hold a seal (the rune count, the seals of the chain and a load within 2 of the breath).
pub fn circle_needed(seal: &Seal) -> i32 {
    let k = count(seal);
    let mut c = 1;
    while c < 7 && !(k.runes <= Circle::of(c).runes && k.seals <= Circle::of(c).seals && k.load <= Circle::of(c).breath + 2) {
        c += 1;
    }
    c
}

/// How sure the writing is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stability {
    /// 5 to 97, in percent: the chance the world reads the seal right.
    pub value: i32,
    pub load: i32,
    pub breath: i32,
    pub runes: i32,
    pub seals: i32,
    /// The seal fits the Circle (runes and seals of the chain).
    pub legal: bool,
}

pub fn stability(seal: &Seal, hand: &Hand, ctx: &Context) -> Stability {
    let k = count(seal);
    let c = Circle::of(i32::from(hand.circle));
    let (mut likes, mut fights) = (0, 0);
    for s in seal.chain() {
        let (a, f) = affinity(&s.resolved(), ctx);
        likes += a;
        fights += f;
    }
    let load = f64::from(k.load);
    let mut e = 100.0 - 2.0 * (load - 0.5 * f64::from(c.breath)).max(0.0) - 6.0 * (load - f64::from(c.breath)).max(0.0) + (-16.0 + 20.0 * hand.calligraphy);
    match hand.mode {
        Mode::Cursive => e -= 12.0,
        Mode::Illuminated => e += 4.0 + 6.0 * hand.art,
        Mode::Formal => {}
    }
    e += (4.0 * hand.real_matter).min(4.0) + (3.0 * f64::from(likes)).min(6.0) - 10.0 * f64::from(fights);
    e -= 8.0 * f64::from(hand.guessed) + 20.0 * f64::from(hand.unknown);
    e -= (100.0 - hand.condition.unwrap_or(100.0)) * 0.3;
    Stability {
        value: round(e.clamp(5.0, 97.0)) as i32,
        load: k.load,
        breath: c.breath,
        runes: k.runes,
        seals: k.seals,
        legal: k.runes <= c.runes && k.seals <= c.seals,
    }
}

/// What a seal does, for a Circle: power per target, time, area.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Power {
    pub area: f64,
    /// Power per target per application.
    pub power: f64,
    pub per_tick: f64,
    /// What one target gets over the whole wick: the saturation it gathers.
    pub per_target: f64,
    pub targets: f64,
    pub total: f64,
    pub seconds: f64,
    pub dps: Option<f64>,
}

pub fn power(seal: &Seal, circle: i32) -> Power {
    let s = seal.resolved();
    let area = area(&s);
    let cap = Circle::of(if circle == 0 { 7 } else { circle }).power_cap;
    let named = if s.anchor == Anchor::Named { 1.25 } else { 1.0 };
    let focus = if s.force.contains(&Force::Focus) { 1.3 } else { 1.0 };
    let p = (s.grade.base() * named * focus / area.max(1.0).sqrt()).min(cap);
    let (d, t) = (s.wick.duration_factor(), s.wick.seconds());
    let ticks = if t > 0.0 { t / 0.5 } else { 1.0 };
    let per_target = (p * d).min(3.0 * cap);
    let targets = area.max(1.0).powf(0.6);
    let total = per_target * targets * s.number.output() * s.path().output();
    Power {
        area,
        power: fixed(p, 1),
        per_tick: fixed(p * d / ticks, 2),
        per_target: fixed(per_target, 1),
        targets: fixed(targets, 2),
        total: fixed(total, 1),
        seconds: t,
        dps: (t > 0.0).then(|| fixed(p * d / t, 2)),
    }
}

/// Heat is 0 to 100 and cools by 10 a second; each point above 100 burns 1% of the maximum life, and Vigour does not mend it.
pub const HEAT_LIMIT: f64 = 100.0;
pub const COOL_PER_SECOND: f64 = 10.0;

pub fn cooled(heat: f64, dt: f64) -> f64 {
    (heat - COOL_PER_SECOND * dt).max(0.0)
}

/// Percent of the maximum life a heat burns (above 100).
pub fn burn_percent(heat: f64) -> f64 {
    (heat - HEAT_LIMIT).max(0.0)
}

/// The Heat an armed seal (with a spark) keeps held until it fires: half of its cost.
pub fn armed_hold(seal: &Seal, ctx: &Context) -> i32 {
    round(f64::from(heat(seal, ctx)) / 2.0) as i32
}

/// True if the world reads the seal right: `roll` is 0 to 1 and `stability` a percent.
pub fn succeeds(stability: i32, roll: f64) -> bool {
    roll * 100.0 < f64::from(stability)
}
