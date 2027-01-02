//! [`Motion`]: what a body is doing. Three layers: what it does at rest (a looping clip), walking that follows the speed, and an action on top.
use crate::bone;
use crate::library::{Clip, Frame, Mark, clip, library};
use crate::rig::Rig;
use bevy::math::Affine3A;
use bevy::prelude::*;
use std::sync::{Arc, OnceLock};

/// Which part of the body an action moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Layer {
    #[default]
    Full,
    /// The trunk, the arms and the head. The legs go on walking, and join in when the body stands still; one that sits stays seated.
    UpperBody,
}

/// What was asked of a body, for a game that shows it to somebody else (see [`Motion::record`]).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asked {
    Play { clip: usize, upper: bool, rate: f32 },
    Hold { clip: usize, upper: bool, rate: f32 },
    Stop,
    Idle { clip: usize },
}

/// Seconds an old pose takes to become the new one.
const MELT: f32 = 0.28;
/// Seconds an action takes to take over, and to give the body back.
const ACTION_IN: f32 = 0.09;
const ACTION_OUT: f32 = 0.24;

fn smooth(k: f32) -> f32 {
    k * k * (3.0 - 2.0 * k)
}

/// The old pose on its way out.
#[derive(Default)]
struct Melt {
    from: Option<(Frame, f32)>,
    last: Option<Frame>,
}

impl Melt {
    fn start(&mut self) {
        self.from = self.last.take().map(|f| (f, 0.0));
    }

    fn apply(&mut self, mut frame: Frame, dt: f32, seconds: f32) -> Frame {
        if let Some((old, time)) = &mut self.from {
            *time += dt / seconds;
            if *time >= 1.0 {
                self.from = None;
            } else {
                frame = old.mix(&frame, smooth(*time));
            }
        }
        self.last = Some(frame.clone());
        frame
    }
}

#[derive(Default)]
struct Action {
    clip: usize,
    layer: Layer,
    /// 0 to 1 through the clip.
    phase: f32,
    rate: f32,
    /// Keeps the last pose until something else comes.
    hold: bool,
    ending: bool,
    weight: f32,
    melt: Melt,
}

/// What a body is doing. The `Transform` of the entity says where it is and which way it faces.
#[derive(Component)]
pub struct Motion {
    rig: Arc<Rig>,
    /// Metres per second over the ground: from about walking pace on, the legs follow it.
    pub speed: f32,
    /// The trunk leans when speeding up, when stopping and into the turns.
    pub leans: bool,
    /// Tells `StepLeft` and `StepRight` too.
    pub steps: bool,
    /// Where the face turns: yaw to its left, pitch down.
    pub face: Vec2,
    /// Who the face follows, instead of `face`.
    pub look_at: Option<Entity>,
    /// What the left and the right hand hold on to (its wrist goes there).
    pub reach: [Option<Entity>; 2],
    pub(crate) grip: [(Vec3, f32); 2],
    pub(crate) placed: Option<[Affine3A; bone::COUNT]>,
    idle: usize,
    idle_phase: f32,
    /// How much faster than recorded the idle clip plays.
    pub idle_rate: f32,
    /// Where in a clip it begins when it comes to rest (0 to 1): bodies with another phase do not breathe together.
    pub phase: f32,
    rounds: u32,
    melt: Melt,
    /// Where in the stride, in cycles.
    stride: f32,
    action: Option<Action>,
    turned: Vec2,
    lean: Vec2,
    last_speed: f32,
    last_heading: f32,
    /// Keeps what is asked of the body (an action, a stop, what it does at rest) for [`Motion::take_log`].
    pub record: bool,
    log: Vec<Asked>,
}

/// A gait, and where in it the left leg is furthest ahead, so that gaits of different lengths step together.
struct Gait {
    clip: usize,
    left_ahead: f32,
}

fn gaits() -> &'static [Gait; 3] {
    static GAITS: OnceLock<[Gait; 3]> = OnceLock::new();
    GAITS.get_or_init(|| {
        ["Walk_Loop", "Jog_Fwd_Loop", "Sprint_Loop"].map(|name| {
            let clip = clip(name);
            let ahead = |i: &i32| (library().sample(clip, *i as f32 / 60.0).turn[bone::LEG_L] * Vec3::NEG_Y).z;
            let best = (0..60).max_by(|a, b| ahead(a).total_cmp(&ahead(b))).unwrap_or(0);
            Gait { clip, left_ahead: best as f32 / 60.0 }
        })
    })
}

fn turn_between(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Motion {
    pub fn new(rig: Arc<Rig>) -> Motion {
        Motion {
            rig,
            speed: 0.0,
            leans: false,
            steps: false,
            face: Vec2::ZERO,
            look_at: None,
            reach: [None; 2],
            grip: [(Vec3::ZERO, 0.0); 2],
            placed: None,
            idle: clip("Idle_Loop"),
            idle_phase: 0.0,
            idle_rate: 1.0,
            phase: 0.0,
            rounds: 0,
            melt: Melt::default(),
            stride: 0.0,
            action: None,
            turned: Vec2::ZERO,
            lean: Vec2::ZERO,
            last_speed: 0.0,
            last_heading: 0.0,
            record: false,
            log: Vec::new(),
        }
    }

    pub fn rig(&self) -> &Arc<Rig> {
        &self.rig
    }

    /// Where a point `offset` from a joint is now and how its bone has turned since the rest, in the space of the body.
    pub fn bone(&self, bone: usize, offset: Vec3) -> Option<(Vec3, Quat)> {
        let skin = self.placed.as_ref()?.get(bone)?;
        Some((skin.transform_point3(self.rig.rest(bone) + offset), Quat::from_mat3a(&skin.matrix3)))
    }

    /// The same movement on another body.
    pub fn set_rig(&mut self, rig: Arc<Rig>) {
        self.rig = rig;
    }

    /// What the body does when it neither walks nor acts. Starts at `phase`, unless it is this clip already.
    pub fn set_idle(&mut self, clip: usize, phase: f32) {
        if self.idle != clip || self.is_new() {
            if self.record {
                self.log.push(Asked::Idle { clip });
            }
            self.idle = clip;
            self.idle_phase = phase;
            self.rounds = 0;
            self.melt.start();
        }
    }

    /// Has it never moved yet?
    pub fn is_new(&self) -> bool {
        self.melt.last.is_none()
    }

    pub fn idle(&self) -> &'static Clip {
        &library().clips[self.idle]
    }

    /// Is the idle clip one with an end, and still in its first round?
    pub fn idle_unfinished(&self) -> bool {
        !self.idle().looped && self.rounds == 0 && self.idle_phase > 0.02
    }

    /// An action on top of everything else, once (a looped clip goes on until [`Motion::stop`]).
    pub fn play(&mut self, clip: usize, layer: Layer, rate: f32) {
        if self.record {
            self.log.push(Asked::Play { clip, upper: layer == Layer::UpperBody, rate });
        }
        self.begin(clip, layer, rate);
    }

    /// What was asked since the last call, oldest first (nothing unless [`Motion::record`] is on).
    pub fn take_log(&mut self) -> Vec<Asked> {
        std::mem::take(&mut self.log)
    }

    fn begin(&mut self, clip: usize, layer: Layer, rate: f32) {
        let mut next = Action { clip, layer, rate, ..default() };
        if let Some(mut old) = self.action.take() {
            old.melt.start();
            next.weight = old.weight;
            next.melt = old.melt;
        }
        self.action = Some(next);
    }

    /// The same, but the last pose stays: a fall, a block.
    pub fn hold(&mut self, clip: usize, layer: Layer, rate: f32) {
        if self.record {
            self.log.push(Asked::Hold { clip, upper: layer == Layer::UpperBody, rate });
        }
        self.begin(clip, layer, rate);
        if let Some(action) = &mut self.action {
            action.hold = true;
        }
    }

    pub fn stop(&mut self) {
        if self.record {
            self.log.push(Asked::Stop);
        }
        if let Some(action) = &mut self.action {
            action.ending = true;
        }
    }

    /// The action going on, and where in it (0 to 1).
    pub fn action(&self) -> Option<(usize, f32)> {
        self.action.as_ref().filter(|a| !a.ending).map(|a| (a.clip, a.phase))
    }

    /// Metres per second at which the feet of a clip do not slide, for a body of this scale.
    pub fn natural_speed(&self, clip: usize, scale: f32) -> f32 {
        self.rig.natural_speed(&library().clips[clip]) * scale
    }

    /// Goes on by `dt` seconds and gives the pose. `told` hears the marks that went by.
    pub fn step(&mut self, dt: f32, heading: f32, scale: f32, mut told: impl FnMut(usize, Mark)) -> Frame {
        let dt = dt.max(1e-4);
        let frame = self.at_rest(dt, &mut told);
        let (mut frame, moving) = self.walking(frame, dt, scale, &mut told);
        if self.leans {
            self.lean_into(&mut frame, dt, heading);
        }
        let mut frame = self.acting(frame, dt, moving, &mut told);
        self.turned += (self.face - self.turned) * (1.0 - (-6.0 * dt).exp());
        if self.turned.length_squared() > 1e-5 {
            frame.look(self.turned.x, self.turned.y);
        }
        frame
    }

    fn at_rest(&mut self, dt: f32, told: &mut impl FnMut(usize, Mark)) -> Frame {
        let clip = self.idle();
        let before = self.idle_phase;
        self.idle_phase += dt * self.idle_rate / clip.length;
        // a gait played as the idle clip (a figure that a crowd walks without a speed) also puts its feet down
        if self.steps {
            tell(self.idle, before, self.idle_phase, &mut |c, m| {
                if matches!(m, Mark::StepLeft | Mark::StepRight) {
                    told(c, m);
                }
            });
        }
        if self.idle_phase >= 1.0 {
            self.idle_phase = self.idle_phase.fract();
            self.rounds += 1;
            // the end of a clip that is no loop melts into its beginning
            if !clip.looped {
                self.melt.start();
            }
        }
        self.melt.apply(library().sample(self.idle, self.idle_phase), dt, MELT)
    }

    /// Between the two gaits the speed falls in, all on the same foot. Also how much of the body is walking.
    fn walking(&mut self, frame: Frame, dt: f32, scale: f32, told: &mut impl FnMut(usize, Mark)) -> (Frame, f32) {
        let gaits = gaits();
        let natural = [0, 1, 2].map(|i| self.natural_speed(gaits[i].clip, scale));
        let moving = (self.speed / (natural[0] * 0.7)).clamp(0.0, 1.0);
        if moving <= 0.001 {
            return (frame, 0.0);
        }
        let between = |low: f32, high: f32| ((self.speed - low) / (high - low)).clamp(0.0, 1.0);
        let (slow, k) = if self.speed < natural[1] { (0, between(natural[0], natural[1])) } else { (1, between(natural[1], natural[2] * 1.25)) };
        let length = |i: usize| natural[i] * library().clips[gaits[i].clip].length;
        let cycle = length(slow) + (length(slow + 1) - length(slow)) * k;
        // past the fastest gait the strides get longer, not only quicker
        let quick = (self.speed / natural[2]).max(1.0);
        let before = self.stride;
        self.stride += self.speed * dt / (cycle * quick.sqrt());
        if self.steps && moving > 0.5 {
            let gait = &gaits[if k < 0.5 { slow } else { slow + 1 }];
            tell(gait.clip, before + gait.left_ahead, self.stride + gait.left_ahead, told);
        }
        let at = |i: usize| library().sample(gaits[i].clip, self.stride + gaits[i].left_ahead);
        (frame.mix(&at(slow).mix(&at(slow + 1), k), moving), moving)
    }

    fn lean_into(&mut self, frame: &mut Frame, dt: f32, heading: f32) {
        let turn = turn_between(self.last_heading, heading);
        let want = Vec2::new(
            ((self.speed - self.last_speed) / dt * 0.016).clamp(-0.16, 0.2),
            (-turn / dt * self.speed * 0.008).clamp(-0.24, 0.24),
        );
        (self.last_speed, self.last_heading) = (self.speed, heading);
        self.lean += (want - self.lean) * (1.0 - (-9.0 * dt).exp());
        frame.lean(Quat::from_rotation_x(self.lean.x) * Quat::from_rotation_z(self.lean.y));
    }

    fn acting(&mut self, frame: Frame, dt: f32, moving: f32, told: &mut impl FnMut(usize, Mark)) -> Frame {
        let Some(action) = &mut self.action else { return frame };
        let clip = &library().clips[action.clip];
        let before = action.phase;
        action.phase += dt * action.rate / clip.length;
        if !action.ending {
            let last = if clip.looped { action.phase } else { action.phase.min(1.0) };
            tell(action.clip, before, last, told);
        }
        if !clip.looped {
            // the way out starts before the end, so that the body never stands frozen
            let left = (1.0 - action.phase) * clip.length / action.rate.max(0.01);
            if !action.hold && !action.ending && left < ACTION_OUT * 0.5 {
                action.ending = true;
                told(action.clip, Mark::End);
            }
            action.phase = action.phase.min(1.0);
        }
        action.weight = if action.ending { action.weight - dt / ACTION_OUT } else { (action.weight + dt / ACTION_IN).min(1.0) };
        if action.weight <= 0.0 {
            self.action = None;
            return frame;
        }
        let pose = action.melt.apply(library().sample(action.clip, action.phase), dt, ACTION_IN * 1.5);
        let weight = smooth(action.weight);
        let legs = match action.layer {
            Layer::Full => weight,
            // who sits or kneels stays down
            Layer::UpperBody => weight * (1.0 - moving) * (1.0 - ((-frame.hips.y - 0.2) / 0.2).clamp(0.0, 1.0)),
        };
        frame.mix_by(&pose, |b| match b {
            bone::HIPS => legs,
            bone::SPINE => (legs + weight) * 0.5,
            _ if bone::is_leg(b) => legs,
            _ => weight,
        })
    }
}

/// The marks of a clip between two moments of it.
fn tell(number: usize, from: f32, to: f32, told: &mut impl FnMut(usize, Mark)) {
    for (mark, at) in &library().clips[number].marks {
        // the next time this mark comes after `from`
        let next = from.floor() + at + if from.fract() > *at { 1.0 } else { 0.0 };
        if next >= from && next < to {
            told(number, *mark);
        }
    }
}

/// Where a face at `heading` has to turn to see what is at `to` from it, or nowhere when that is behind.
pub fn face_towards(heading: f32, to: Vec2) -> Vec2 {
    let yaw = turn_between(heading, to.x.atan2(to.y));
    if yaw.abs() > 1.9 { Vec2::ZERO } else { Vec2::new(yaw.clamp(-1.1, 1.1), 0.0) }
}
