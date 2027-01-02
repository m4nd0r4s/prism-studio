//! How much of the window the 3D cameras draw so that the pictures come in time: less when they are late, more
//! again after a while. Each try that fails makes the next one wait longer, so the picture does not go back and forth.

/// The parts of the width and of the height it goes through.
const LEVELS: [f32; 6] = [1.0, 0.85, 0.75, 0.65, 0.55, 0.5];
/// Seconds that are judged together, and seconds after a change that are not (the new picture is being made).
const LOOK: f32 = 1.0;
const SETTLE: f32 = 0.5;
/// Seconds of good pictures before a sharper one is tried; at most so many after failures.
const PATIENCE: f32 = 10.0;
const MOST: f32 = 300.0;
/// Seconds it is left alone when fewer pixels do not help: the time goes elsewhere.
const IDLE: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Auto {
    /// Pictures a second that are wanted (0: off).
    pub want: f32,
    level: usize,
    time: f32,
    frames: u32,
    settle: f32,
    /// Seconds until a sharper picture is tried, and how long that wait is now.
    wait: f32,
    patience: f32,
    /// The rate before the last step down, until it is known whether that helped.
    before: Option<f32>,
    /// The last change was a try to be sharper.
    trying: bool,
}

impl Default for Auto {
    fn default() -> Self {
        Self { want: 0.0, level: 0, time: 0.0, frames: 0, settle: 0.0, wait: PATIENCE, patience: PATIENCE, before: None, trying: false }
    }
}

impl Auto {
    pub fn new(want: f32) -> Self {
        Self { want, ..Self::default() }
    }

    pub fn part(&self) -> f32 {
        if self.want > 0.0 { LEVELS[self.level] } else { 1.0 }
    }

    fn go(&mut self, level: usize) {
        self.level = level;
        self.settle = SETTLE;
        self.wait = self.patience;
    }

    /// One picture, `dt` seconds after the last one. `front`: a hidden window is slowed down by the system.
    pub fn frame(&mut self, dt: f32, front: bool) {
        // a quarter of a second is a level that loads, not a picture that is hard to draw
        if self.want <= 0.0 || !front || dt > 0.25 {
            (self.time, self.frames) = (0.0, 0);
            return;
        }
        if self.settle > 0.0 {
            self.settle -= dt;
            return;
        }
        self.time += dt;
        self.frames += 1;
        if self.time < LOOK {
            return;
        }
        let (rate, time) = (self.frames as f32 / self.time, self.time);
        (self.time, self.frames) = (0.0, 0);
        let late = rate < self.want * 0.92;
        let before = self.before.take();
        if late && before.is_some_and(|b| rate < b * 1.04) {
            self.go(self.level - 1);
            self.settle = IDLE;
        } else if late && self.level + 1 < LEVELS.len() {
            if self.trying {
                self.patience = (self.patience * 2.0).min(MOST);
            }
            self.trying = false;
            self.before = Some(rate);
            self.go(self.level + 1);
        } else if !late {
            self.trying = false;
            self.wait -= time;
            if self.wait <= 0.0 && self.level > 0 {
                self.go(self.level - 1);
                self.trying = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone that needs `fixed` seconds, and `pixels` more for a whole picture, on a screen of 60 a second.
    fn run(a: &mut Auto, seconds: f32, fixed: f32, pixels: f32) -> usize {
        let (mut t, mut changes) = (0.0, 0);
        while t < seconds {
            let was = a.part();
            let dt = (fixed + pixels * was * was).max(1.0 / 60.0);
            a.frame(dt, true);
            changes += usize::from(a.part() != was);
            t += dt;
        }
        changes
    }

    #[test]
    fn a_slow_phone_gets_fewer_pixels_and_then_peace() {
        let mut a = Auto::new(60.0);
        run(&mut a, 20.0, 0.002, 0.030);
        assert_eq!(a.part(), 0.65, "0.002 + 0.030 * 0.65² is in time");
        run(&mut a, 600.0, 0.002, 0.030);
        let changes = run(&mut a, 600.0, 0.002, 0.030);
        assert!(changes <= 6, "{changes} changes in ten minutes");
    }

    #[test]
    fn a_fast_computer_keeps_every_pixel_and_a_lighter_scene_gets_them_back() {
        let mut a = Auto::new(60.0);
        assert_eq!(run(&mut a, 60.0, 0.002, 0.008), 0);
        run(&mut a, 20.0, 0.002, 0.030);
        assert!(a.part() < 1.0);
        run(&mut a, 120.0, 0.002, 0.008);
        assert_eq!(a.part(), 1.0);
    }

    #[test]
    fn a_slow_script_does_not_cost_the_picture() {
        let mut a = Auto::new(60.0);
        run(&mut a, 30.0, 0.030, 0.001);
        assert_eq!(a.part(), 1.0);
    }

    #[test]
    fn a_hidden_window_and_a_loading_level_say_nothing() {
        let mut a = Auto::new(60.0);
        for _ in 0..200 {
            a.frame(0.1, false);
            a.frame(0.9, true);
        }
        assert_eq!(a.part(), 1.0);
    }
}
