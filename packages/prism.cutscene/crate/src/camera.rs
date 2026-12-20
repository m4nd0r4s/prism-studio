//! The camera rig: where the shot looks (`target`), from which side (`yaw`), how high (`pitch`) and how close (`zoom`).
//! Each of them moves on its own with an easing, so a dolly, an orbit and a crane can run together. The game turns the
//! [`View`] into its own camera.
use bevy::prelude::*;

use crate::ease::Ease;

/// What the camera shows now. Angles in radians; `zoom` is how much the camera takes in (the game says what that is: half
/// the height in view for an orthographic camera, the distance for a perspective one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub target: Vec3,
    /// 0 looks from +z towards -z, a quarter turn looks from +x.
    pub yaw: f32,
    /// Above the ground: 0 level, a quarter turn straight down.
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        View { target: Vec3::ZERO, yaw: 0.0, pitch: 47f32.to_radians(), zoom: 9.0 }
    }
}

#[derive(Clone, Debug)]
struct Go {
    from: f32,
    to: f32,
    time: f32,
    seconds: f32,
    ease: Ease,
}

/// A number that moves to a goal with an easing, and can be sent somewhere else at any moment.
#[derive(Clone, Debug, Default)]
pub struct Chan {
    pub value: f32,
    go: Option<Go>,
}

impl Chan {
    pub fn at(value: f32) -> Chan {
        Chan { value, go: None }
    }

    pub fn goto(&mut self, to: f32, seconds: f32, ease: Ease) {
        if seconds <= 0.0 {
            self.value = to;
            self.go = None;
        } else {
            self.go = Some(Go { from: self.value, to, time: 0.0, seconds, ease });
        }
    }

    pub fn tick(&mut self, dt: f32) {
        let Some(go) = &mut self.go else { return };
        go.time += dt;
        let k = (go.time / go.seconds).min(1.0);
        self.value = go.from + (go.to - go.from) * go.ease.at(k);
        if k >= 1.0 {
            self.value = go.to;
            self.go = None;
        }
    }

    pub fn busy(&self) -> bool {
        self.go.is_some()
    }

    pub fn goal(&self) -> f32 {
        self.go.as_ref().map_or(self.value, |g| g.to)
    }
}

/// A curve through points, walked at a steady pace: Catmull-Rom, cut into short straight pieces with their lengths.
#[derive(Clone, Debug)]
pub struct Curve {
    samples: Vec<Vec3>,
    reach: Vec<f32>,
}

impl Curve {
    pub fn through(points: &[Vec3]) -> Curve {
        let n = points.len();
        let mut samples = vec![];
        if n < 2 {
            samples.extend(points.iter().copied());
        }
        for i in 0..n.saturating_sub(1) {
            let p = |k: i64| points[(k.clamp(0, n as i64 - 1)) as usize];
            let (p0, p1, p2, p3) = (p(i as i64 - 1), p(i as i64), p(i as i64 + 1), p(i as i64 + 2));
            for s in 0..16 {
                let t = s as f32 / 16.0;
                let (t2, t3) = (t * t, t * t * t);
                samples.push(0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3));
            }
        }
        if let Some(last) = points.last() {
            samples.push(*last);
        }
        let mut reach = vec![0.0];
        for w in samples.windows(2) {
            reach.push(reach.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
        }
        Curve { samples, reach }
    }

    pub fn length(&self) -> f32 {
        self.reach.last().copied().unwrap_or(0.0)
    }

    /// The point `k` (0 to 1) of the way along the curve.
    pub fn at(&self, k: f32) -> Vec3 {
        let Some(first) = self.samples.first() else { return Vec3::ZERO };
        let total = self.length();
        if total <= 1e-6 {
            return *first;
        }
        let want = k.clamp(0.0, 1.0) * total;
        let i = self.reach.partition_point(|r| *r < want).clamp(1, self.samples.len() - 1);
        let (a, b) = (self.reach[i - 1], self.reach[i]);
        let f = if b > a { (want - a) / (b - a) } else { 0.0 };
        self.samples[i - 1].lerp(self.samples[i], f)
    }
}

#[derive(Clone, Debug)]
enum Aim {
    Hold,
    Move { from: Vec3, to: Vec3, time: f32, seconds: f32, ease: Ease },
    Path { curve: Curve, time: f32, seconds: f32, ease: Ease },
    Follow { actor: String, offset: Vec3, lag: f32 },
}

/// The camera of a shot.
#[derive(Clone, Debug)]
pub struct Rig {
    pub yaw: Chan,
    pub pitch: Chan,
    pub zoom: Chan,
    target: Vec3,
    aim: Aim,
    /// Metres the screen should shake, asked since the game last took it.
    kick: f32,
}

impl Default for Rig {
    fn default() -> Self {
        Rig::from(View::default())
    }
}

impl From<View> for Rig {
    fn from(v: View) -> Rig {
        Rig { yaw: Chan::at(v.yaw), pitch: Chan::at(v.pitch), zoom: Chan::at(v.zoom), target: v.target, aim: Aim::Hold, kick: 0.0 }
    }
}

impl Rig {
    pub fn view(&self) -> View {
        View { target: self.target, yaw: self.yaw.value, pitch: self.pitch.value, zoom: self.zoom.value }
    }

    /// A cut: the whole view at once, whatever was moving stops.
    pub fn cut(&mut self, v: View) {
        *self = Rig::from(v);
    }

    /// Everything towards a new view in `seconds` (a dolly with a turn, a crane and a push in at once). A `seconds` of 0 is a cut.
    pub fn go(&mut self, v: View, seconds: f32, ease: Ease) {
        self.yaw.goto(v.yaw, seconds, ease);
        self.pitch.goto(v.pitch, seconds, ease);
        self.zoom.goto(v.zoom, seconds, ease);
        self.dolly(v.target, seconds, ease);
    }

    /// The target slides to another point (a dolly).
    pub fn dolly(&mut self, to: Vec3, seconds: f32, ease: Ease) {
        if seconds <= 0.0 {
            self.target = to;
            self.aim = Aim::Hold;
        } else {
            self.aim = Aim::Move { from: self.target, to, time: 0.0, seconds, ease };
        }
    }

    /// The target walks along a smooth curve through `points`, starting from where it is.
    pub fn track(&mut self, points: &[Vec3], seconds: f32, ease: Ease) {
        let mut all = vec![self.target];
        all.extend_from_slice(points);
        self.aim = Aim::Path { curve: Curve::through(&all), time: 0.0, seconds: seconds.max(0.01), ease };
    }

    /// The camera stays on an actor (plus `offset`); `lag` is how quickly it catches up (0 sticks to it, 4 trails a little).
    pub fn follow(&mut self, actor: &str, offset: Vec3, lag: f32) {
        self.aim = Aim::Follow { actor: actor.into(), offset, lag };
    }

    pub fn free(&mut self) {
        if matches!(self.aim, Aim::Follow { .. }) {
            self.aim = Aim::Hold;
        }
    }

    /// The camera turns about what it looks at by `radians` (an orbit).
    pub fn orbit(&mut self, radians: f32, seconds: f32, ease: Ease) {
        let to = self.yaw.goal() + radians;
        self.yaw.goto(to, seconds, ease);
    }

    pub fn shake(&mut self, metres: f32) {
        self.kick = self.kick.max(metres);
    }

    pub fn take_shake(&mut self) -> f32 {
        std::mem::take(&mut self.kick)
    }

    pub fn busy(&self) -> bool {
        self.yaw.busy() || self.pitch.busy() || self.zoom.busy() || matches!(self.aim, Aim::Move { .. } | Aim::Path { .. })
    }

    pub fn following(&self) -> Option<&str> {
        match &self.aim {
            Aim::Follow { actor, .. } => Some(actor),
            _ => None,
        }
    }

    /// One step. `where_is` says where an actor stands.
    pub fn tick(&mut self, dt: f32, where_is: impl Fn(&str) -> Option<Vec3>) {
        self.yaw.tick(dt);
        self.pitch.tick(dt);
        self.zoom.tick(dt);
        match &mut self.aim {
            Aim::Hold => {}
            Aim::Move { from, to, time, seconds, ease } => {
                *time += dt;
                let k = (*time / *seconds).min(1.0);
                self.target = from.lerp(*to, ease.at(k));
                if k >= 1.0 {
                    self.target = *to;
                    self.aim = Aim::Hold;
                }
            }
            Aim::Path { curve, time, seconds, ease } => {
                *time += dt;
                let k = (*time / *seconds).min(1.0);
                self.target = curve.at(ease.at(k));
                if k >= 1.0 {
                    self.aim = Aim::Hold;
                }
            }
            Aim::Follow { actor, offset, lag } => {
                if let Some(at) = where_is(actor) {
                    let want = at + *offset;
                    let catch = if *lag <= 0.0 { 1.0 } else { 1.0 - (-*lag * dt).exp() };
                    self.target = self.target.lerp(want, catch);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nobody(_: &str) -> Option<Vec3> {
        None
    }

    #[test]
    fn a_dolly_ends_exactly_on_its_goal_and_not_before() {
        let mut rig = Rig::default();
        rig.dolly(Vec3::new(10.0, 0.0, 0.0), 2.0, Ease::Soft);
        for _ in 0..59 {
            rig.tick(1.0 / 30.0, nobody);
        }
        assert!(rig.busy());
        assert!(rig.view().target.x < 10.0);
        for _ in 0..2 {
            rig.tick(1.0 / 30.0, nobody);
        }
        assert!(!rig.busy());
        assert_eq!(rig.view().target, Vec3::new(10.0, 0.0, 0.0));
    }

    #[test]
    fn an_orbit_adds_to_the_turn_even_when_asked_twice() {
        let mut rig = Rig::default();
        rig.orbit(1.0, 1.0, Ease::Linear);
        rig.orbit(1.0, 1.0, Ease::Linear);
        for _ in 0..40 {
            rig.tick(0.05, nobody);
        }
        assert!((rig.view().yaw - 2.0).abs() < 1e-4, "both quarter turns are made: {}", rig.view().yaw);
    }

    #[test]
    fn a_track_goes_through_its_points_at_a_steady_pace() {
        let mut rig = Rig::from(View { target: Vec3::ZERO, ..View::default() });
        rig.track(&[Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 10.0)], 4.0, Ease::Linear);
        rig.tick(2.0, nobody);
        let half = rig.view().target;
        assert!((half.x - 10.0).abs() < 0.8 && half.z.abs() < 0.8, "half way is the corner: {half}");
        rig.tick(2.0, nobody);
        assert_eq!(rig.view().target, Vec3::new(10.0, 0.0, 10.0));
    }

    #[test]
    fn following_catches_up_and_a_cut_stops_everything() {
        let mut rig = Rig::default();
        rig.follow("hero", Vec3::Y, 0.0);
        rig.tick(0.1, |_| Some(Vec3::new(5.0, 0.0, 5.0)));
        assert_eq!(rig.view().target, Vec3::new(5.0, 1.0, 5.0));
        rig.orbit(3.0, 5.0, Ease::Linear);
        rig.cut(View::default());
        assert!(!rig.busy() && rig.following().is_none());
    }
}
