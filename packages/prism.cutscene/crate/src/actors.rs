//! Actors: bodies that the timeline moves. An actor keeps a pose (where, which way, how fast) and a queue of orders (walk a route,
//! turn, wait, play a clip). A walk follows its route at the speed asked for, speeds up and stops softly, and the body faces the way
//! it goes, so the gait matches the movement (the speed is what the legs of `prism.motion` follow).
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use bevy::prelude::*;

/// Metres per second a body gains while it starts to walk.
const ACCEL: f32 = 7.0;
/// Metres per second it loses while it stops.
const DECEL: f32 = 6.0;
/// The most a body turns, in radians a second.
const TURN: f32 = 9.0;

/// Gaits, in metres per second (what the legs of `prism.motion` take as walk, jog and sprint).
pub const STROLL: f32 = 1.4;
pub const WALK: f32 = 3.0;
pub const JOG: f32 = 4.6;
pub const RUN: f32 = 6.2;
pub const SPRINT: f32 = 8.0;

pub fn gait_speed(index: i64) -> f32 {
    [STROLL, WALK, JOG, RUN, SPRINT].get(index.max(0) as usize).copied().unwrap_or(WALK)
}

pub fn wrap(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// The way (radians, 0 is +z) from one point to another along the ground.
pub fn bearing(from: Vec3, to: Vec3) -> f32 {
    (to.x - from.x).atan2(to.z - from.z)
}

/// What a body does next.
#[derive(Clone, Debug)]
pub enum Order {
    Walk { route: Vec<Vec3>, speed: f32, end_heading: Option<f32> },
    Turn { heading: f32 },
    Wait(f32),
    /// A clip once, for `seconds` (the length of the clip at the rate asked for).
    Play { clip: usize, rate: f32, upper: bool, seconds: f32 },
    /// What the body does when it stands (`None` gives the choice back to the game).
    Idle(Option<usize>),
}

/// A route on the ground with the length of each piece.
#[derive(Clone, Debug)]
struct Line {
    points: Vec<Vec3>,
    reach: Vec<f32>,
}

/// Cuts the corners of a route a little (twice), so a body turns through a corner instead of snapping round it. The ends stay.
fn rounded(points: Vec<Vec3>) -> Vec<Vec3> {
    let mut route = points;
    for _ in 0..2 {
        if route.len() < 3 {
            break;
        }
        let mut next = vec![route[0]];
        for i in 1..route.len() - 1 {
            let (a, b, c) = (route[i - 1], route[i], route[i + 1]);
            let (before, after) = (b.distance(a), b.distance(c));
            // very short pieces and straight lines stay as they are
            if before < 0.3 || after < 0.3 || (b - a).normalize_or_zero().dot((c - b).normalize_or_zero()) > 0.985 {
                next.push(b);
                continue;
            }
            next.push(b.lerp(a, (1.4 / before).min(0.4)));
            next.push(b.lerp(c, (1.4 / after).min(0.4)));
        }
        next.push(route[route.len() - 1]);
        route = next;
    }
    route
}

impl Line {
    fn new(points: Vec<Vec3>) -> Line {
        let points = rounded(points);
        let mut reach = vec![0.0];
        for w in points.windows(2) {
            let flat = Vec2::new(w[1].x - w[0].x, w[1].z - w[0].z).length();
            reach.push(reach.last().copied().unwrap_or(0.0) + flat);
        }
        Line { points, reach }
    }

    fn length(&self) -> f32 {
        self.reach.last().copied().unwrap_or(0.0)
    }

    fn at(&self, s: f32) -> Vec3 {
        let Some(first) = self.points.first() else { return Vec3::ZERO };
        if self.points.len() < 2 {
            return *first;
        }
        let i = self.reach.partition_point(|r| *r < s).clamp(1, self.points.len() - 1);
        let (a, b) = (self.reach[i - 1], self.reach[i]);
        let f = if b > a { ((s - a) / (b - a)).clamp(0.0, 1.0) } else { 1.0 };
        self.points[i - 1].lerp(self.points[i], f)
    }
}

#[derive(Clone, Debug)]
enum Doing {
    Walk { line: Line, s: f32, speed: f32, end_heading: Option<f32> },
    Turn { heading: f32 },
    Wait(f32),
    Play(f32),
}

#[derive(Clone, Debug, Default)]
pub struct Actor {
    pub pos: Vec3,
    /// Radians, 0 faces +z.
    pub heading: f32,
    /// Metres per second over the ground.
    pub speed: f32,
    /// The body in the world, when the game has one now (people near the camera have a body, the rest are numbers).
    pub entity: Option<Entity>,
    /// A clip to stand in (sitting, talking), or none to leave it to the game.
    pub idle: Option<usize>,
    /// A clip asked for and not yet played: (clip, rate, only the upper body).
    pub play: Option<(usize, f32, bool)>,
    orders: VecDeque<Order>,
    doing: Option<Doing>,
    /// The timeline moves this body now (walking or turning): the game takes its pose from here and not the other way round.
    pub driving: bool,
}

impl Actor {
    pub fn at(pos: Vec3, heading: f32) -> Actor {
        Actor { pos, heading, ..default() }
    }

    pub fn order(&mut self, order: Order) {
        self.orders.push_back(order);
    }

    pub fn busy(&self) -> bool {
        self.doing.is_some() || !self.orders.is_empty()
    }

    /// Drops everything and stands.
    pub fn stop(&mut self) {
        self.orders.clear();
        self.doing = None;
        self.driving = false;
    }

    fn begin(&mut self, order: Order) {
        self.doing = Some(match order {
            Order::Walk { mut route, speed, end_heading } => {
                route.insert(0, self.pos);
                Doing::Walk { line: Line::new(route), s: 0.0, speed, end_heading }
            }
            Order::Turn { heading } => Doing::Turn { heading },
            Order::Wait(seconds) => Doing::Wait(seconds),
            Order::Play { clip, rate, upper, seconds } => {
                self.play = Some((clip, rate, upper));
                Doing::Play(seconds)
            }
            Order::Idle(clip) => {
                self.idle = clip;
                return;
            }
        });
    }

    /// One step; `ground` gives the height of the ground at a point.
    pub fn tick(&mut self, dt: f32, ground: Option<&(dyn Fn(f32, f32) -> f32 + Send + Sync)>) {
        while self.doing.is_none() {
            let Some(next) = self.orders.pop_front() else { break };
            self.begin(next);
        }
        self.driving = matches!(self.doing, Some(Doing::Walk { .. } | Doing::Turn { .. }));
        let chained = matches!(self.orders.front(), Some(Order::Walk { .. }));
        let Some(doing) = self.doing.take() else {
            self.speed *= (-12.0 * dt).exp();
            if self.speed < 0.02 {
                self.speed = 0.0;
            }
            return;
        };
        match doing {
            Doing::Walk { line, mut s, speed, end_heading } => {
                let total = line.length();
                let remaining = (total - s).max(0.0);
                let gait = speed;
                let limit = if chained { gait } else { gait.min((2.0 * DECEL * remaining).sqrt().max(0.5)) };
                self.speed = if self.speed < limit { (self.speed + ACCEL * dt).min(limit) } else { (self.speed - DECEL * 2.0 * dt).max(limit) };
                s = (s + self.speed * dt).min(total);
                let at = line.at(s);
                let look = line.at((s + 0.7 + self.speed * 0.18).min(total));
                let (dx, dz) = (look.x - at.x, look.z - at.z);
                if dx.hypot(dz) > 0.05 {
                    self.turn_to(dz_dx(dx, dz), dt, 14.0);
                }
                self.pos = Vec3::new(at.x, ground.map_or(at.y, |g| g(at.x, at.z)), at.z);
                if s >= total - 1e-3 {
                    if !chained {
                        self.speed = 0.0;
                    }
                    if let Some(h) = end_heading {
                        self.orders.push_front(Order::Turn { heading: h });
                    }
                } else {
                    self.doing = Some(Doing::Walk { line, s, speed, end_heading });
                }
            }
            Doing::Turn { heading } => {
                self.speed *= (-10.0 * dt).exp();
                let left = wrap(heading - self.heading);
                if left.abs() < 0.03 {
                    self.heading = heading;
                } else {
                    self.turn_to(heading, dt, 10.0);
                    self.doing = Some(Doing::Turn { heading });
                }
            }
            Doing::Wait(left) => {
                self.speed *= (-12.0 * dt).exp();
                if left - dt > 0.0 {
                    self.doing = Some(Doing::Wait(left - dt));
                }
            }
            Doing::Play(left) => {
                self.speed *= (-12.0 * dt).exp();
                if left - dt > 0.0 {
                    self.doing = Some(Doing::Play(left - dt));
                }
            }
        }
    }

    fn turn_to(&mut self, target: f32, dt: f32, stiffness: f32) {
        let delta = wrap(target - self.heading);
        let step = delta * (1.0 - (-stiffness * dt).exp());
        self.heading = wrap(self.heading + step.clamp(-TURN * dt, TURN * dt));
    }
}

fn dz_dx(dx: f32, dz: f32) -> f32 {
    dx.atan2(dz)
}

type Ground = Arc<dyn Fn(f32, f32) -> f32 + Send + Sync>;
type Pathing = Arc<dyn Fn(Vec3, Vec3) -> Vec<Vec3> + Send + Sync>;

/// Everybody the timeline moves, by name, and what the game says about the ground.
#[derive(Resource)]
pub struct Cast {
    pub actors: HashMap<String, Actor>,
    /// The cast writes the `Transform` and the speed of the bodies it was given (true). A game that keeps the pose of its bodies in its
    /// own state (a player, a crowd) says false and copies the pose of the actors itself.
    pub write_bodies: bool,
    /// The height of the ground at a point; actors walk on it.
    pub ground: Option<Ground>,
    /// A route between two points that goes round what is in the way (the streets of a city).
    pub pathing: Option<Pathing>,
}

impl Default for Cast {
    fn default() -> Self {
        Cast { actors: HashMap::new(), write_bodies: true, ground: None, pathing: None }
    }
}

impl Cast {
    pub fn get(&self, name: &str) -> Option<&Actor> {
        self.actors.get(name)
    }

    pub fn tick(&mut self, dt: f32) {
        let ground = self.ground.clone();
        for actor in self.actors.values_mut() {
            actor.tick(dt, ground.as_deref());
        }
    }

    pub fn route(&self, from: Vec3, to: Vec3) -> Vec<Vec3> {
        match &self.pathing {
            Some(path) => {
                let mut route = path(from, to);
                if route.len() < 2 {
                    route = vec![from, to];
                }
                route
            }
            None => vec![from, to],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(actor: &mut Actor, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            actor.tick(1.0 / 60.0, None);
        }
    }

    #[test]
    fn a_walker_faces_the_way_it_goes_and_arrives() {
        let mut a = Actor::at(Vec3::ZERO, 0.0);
        a.order(Order::Walk { route: vec![Vec3::new(10.0, 0.0, 0.0)], speed: RUN, end_heading: None });
        run(&mut a, 0.5);
        assert!(a.speed > 2.0, "speeding up");
        assert!((wrap(a.heading - std::f32::consts::FRAC_PI_2)).abs() < 0.1, "faces +x, not sideways: {}", a.heading);
        run(&mut a, 4.0);
        assert!(!a.busy());
        assert!(a.pos.distance(Vec3::new(10.0, 0.0, 0.0)) < 0.01);
        assert_eq!(a.speed, 0.0);
    }

    #[test]
    fn it_runs_at_the_speed_it_was_asked_between_the_start_and_the_stop() {
        let mut a = Actor::at(Vec3::ZERO, 0.0);
        a.order(Order::Walk { route: vec![Vec3::new(0.0, 0.0, 40.0)], speed: RUN, end_heading: None });
        run(&mut a, 3.0);
        assert!((a.speed - RUN).abs() < 0.01, "{}", a.speed);
        assert!(a.driving);
    }

    #[test]
    fn a_corner_is_turned_with_the_body_never_sideways() {
        let mut a = Actor::at(Vec3::ZERO, 0.0);
        a.order(Order::Walk { route: vec![Vec3::new(0.0, 0.0, 8.0), Vec3::new(8.0, 0.0, 8.0)], speed: JOG, end_heading: None });
        let mut worst: f32 = 0.0;
        for _ in 0..600 {
            let before = a.pos;
            a.tick(1.0 / 60.0, None);
            let step = a.pos - before;
            if step.length() > 0.01 {
                // the body faces within a quarter turn of where it is going
                worst = worst.max(wrap(a.heading - bearing(before, a.pos)).abs());
            }
        }
        assert!(worst < 0.8, "the body never faces far from its way: {worst}");
        assert!(!a.busy());
    }

    #[test]
    fn two_walks_in_a_row_do_not_stop_in_between() {
        let mut a = Actor::at(Vec3::ZERO, 0.0);
        a.order(Order::Walk { route: vec![Vec3::new(0.0, 0.0, 6.0)], speed: WALK, end_heading: None });
        a.order(Order::Walk { route: vec![Vec3::new(0.0, 0.0, 12.0)], speed: WALK, end_heading: None });
        let mut slowest_in_the_middle: f32 = f32::MAX;
        for _ in 0..400 {
            a.tick(1.0 / 60.0, None);
            if a.pos.z > 2.0 && a.pos.z < 10.0 {
                slowest_in_the_middle = slowest_in_the_middle.min(a.speed);
            }
        }
        assert!(slowest_in_the_middle > 2.5, "{slowest_in_the_middle}");
    }

    #[test]
    fn it_ends_facing_where_it_was_told() {
        let mut a = Actor::at(Vec3::ZERO, 0.0);
        a.order(Order::Walk { route: vec![Vec3::new(5.0, 0.0, 0.0)], speed: WALK, end_heading: Some(std::f32::consts::PI) });
        run(&mut a, 8.0);
        assert!(!a.busy());
        assert!(wrap(a.heading - std::f32::consts::PI).abs() < 0.01);
    }

    #[test]
    fn a_wait_and_a_play_hold_the_queue_for_their_seconds() {
        let mut a = Actor::at(Vec3::ZERO, 0.0);
        a.order(Order::Play { clip: 3, rate: 1.0, upper: true, seconds: 1.0 });
        a.order(Order::Wait(0.5));
        run(&mut a, 0.9);
        assert!(a.busy());
        assert_eq!(a.play, Some((3, 1.0, true)));
        run(&mut a, 0.8);
        assert!(!a.busy());
    }
}
