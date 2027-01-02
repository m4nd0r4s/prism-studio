//! `prism.gestures`: what fingers say, and how the phone is tilted. The Gobo host module `gestures`:
//!
//! * `swipe()`, `tapped()`, `double_tapped()`, `held()`: once, on the frame it happens, and `at()` where;
//! * `is_down()`, `is_dragging()`, `drag()`: one finger that moves;
//! * `pinch()`, `twist()`: two fingers;
//! * `set_tilt(on)`, `tilt()`, `level()`: the phone itself.
//!
//! The mouse is a finger when no finger is there, its wheel a pinch, and the arrow keys tilt. A finger that
//! comes down on a button of the interface belongs to the interface.
use std::collections::BTreeMap;

use bevy::input::mouse::{MouseButton, MouseScrollUnit, MouseWheel};
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::prelude::*;
#[allow(deprecated)] // what the UI documents' buttons carry until Bevy drops it
use bevy::ui::DeprecatedInteraction;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::{AppLifecycle, PrimaryWindow};
use bevy_gobo::{GoboRuntime, HostCtx, InputActionSet};
use gobo::Value;

#[cfg(target_os = "android")]
mod device;

/// Pixels of the interface a finger may tremble and still be at rest.
const REST: f32 = 10.0;
/// A swipe is at least so long, and made in so many seconds.
const SWIPE: f32 = 45.0;
const QUICK: f64 = 0.35;
/// A finger that rests so many seconds holds.
const HOLD: f64 = 0.45;
/// The second tap of a double tap comes within so many seconds, and this near.
const TWICE: f64 = 0.3;
const NEAR: f32 = 40.0;
/// The mouse is the finger with this number.
const MOUSE: u64 = u64::MAX;
/// How far the phone is turned for a whole `1` of tilt: the sine of 30 degrees.
const FULL_TILT: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
struct Finger {
    from: Vec2,
    at: Vec2,
    since: f64,
    /// It went further than it may tremble.
    moved: bool,
    /// It said what it was (a swipe, a hold), or it was one of two: it is no tap when it goes.
    spent: bool,
}

/// What happened in this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Said {
    swipe: Option<Vec2>,
    tap: bool,
    twice: bool,
    held: bool,
    drag: Vec2,
    pinch: f32,
    twist: f32,
}

#[derive(Resource, Debug, Default)]
pub struct Gestures {
    now: f64,
    fingers: BTreeMap<u64, Finger>,
    said: Said,
    at: Vec2,
    last_tap: Option<(f64, Vec2)>,
    tilting: bool,
    /// Up in the directions of the screen, as the sensor feels it, and how the player holds the phone at rest.
    up: Vec3,
    rest: Option<Vec3>,
}

impl Gestures {
    fn begin(&mut self, now: f64) {
        self.now = now;
        self.said = Said { pinch: 1.0, ..default() };
    }

    fn down(&mut self, id: u64, at: Vec2) {
        self.fingers.insert(id, Finger { from: at, at, since: self.now, moved: false, spent: false });
        if self.fingers.len() > 1 {
            self.fingers.values_mut().for_each(|f| f.spent = true);
        }
    }

    fn go(&mut self, id: u64, at: Vec2) {
        let pair = self.pair();
        let now = self.now;
        let Some(f) = self.fingers.get_mut(&id) else { return };
        let (old, whole) = (f.at, at - f.from);
        f.at = at;
        let was_moving = f.moved;
        f.moved |= whole.length() > REST;
        let (first, rest, moved, spent, quick) = (f.from, whole, f.moved, f.spent, now - f.since <= QUICK);
        if let (Some((a, b)), Some((c, d))) = (pair, self.pair()) {
            let (was, new) = (b - a, d - c);
            if was.length() > 1.0 && new.length() > 1.0 {
                self.said.pinch *= new.length() / was.length();
                // on the screen y goes down: with the hands of a clock is positive
                self.said.twist += was.angle_to(new);
            }
            // both fingers together move the picture
            self.said.drag += (at - old) * 0.5;
            self.at = (c + d) * 0.5;
            return;
        }
        if !moved {
            return;
        }
        // the first step is not lost to the trembling
        self.said.drag += if was_moving { at - old } else { rest };
        self.at = at;
        if !spent && quick && rest.length() >= SWIPE {
            self.said.swipe = Some(rest);
            self.at = first;
            self.fingers.get_mut(&id).unwrap().spent = true;
        }
    }

    fn up(&mut self, id: u64, at: Vec2) {
        self.go(id, at);
        let Some(f) = self.fingers.remove(&id) else { return };
        if f.moved || f.spent {
            return;
        }
        self.at = at;
        self.said.tap = true;
        self.said.twice = self.last_tap.is_some_and(|(t, p)| self.now - t <= TWICE && p.distance(at) <= NEAR);
        // a third tap is the first of the next pair
        self.last_tap = (!self.said.twice).then_some((self.now, at));
    }

    fn end(&mut self) {
        let now = self.now;
        for f in self.fingers.values_mut() {
            if !f.moved && !f.spent && now - f.since >= HOLD {
                f.spent = true;
                self.said.held = true;
                self.at = f.at;
            }
        }
    }

    fn pair(&self) -> Option<(Vec2, Vec2)> {
        let mut f = self.fingers.values();
        Some((f.next()?.at, f.next()?.at))
    }

    /// `-1..1`: right is the right edge down, up is the upper edge down.
    fn tilt(&self) -> Vec2 {
        let Some(rest) = self.rest.filter(|_| self.tilting) else { return Vec2::ZERO };
        let up = self.up.normalize_or_zero();
        // how far it was turned about the two axes of the screen since it was level
        let turn = |a: f32, b: f32, c: f32, d: f32| (a * d - b * c).clamp(-1.0, 1.0);
        let side = rest.x - up.x;
        let forward = turn(up.y, up.z, rest.y, rest.z);
        (Vec2::new(side, -forward) / FULL_TILT).clamp(Vec2::NEG_ONE, Vec2::ONE)
    }
}

/// The word for a direction on the screen, where y goes down.
fn way(v: Vec2) -> &'static str {
    match (v.x.abs() > v.y.abs(), v.x > 0.0, v.y > 0.0) {
        (true, true, _) => "right",
        (true, false, _) => "left",
        (_, _, true) => "down",
        _ => "up",
    }
}

#[allow(clippy::too_many_arguments, deprecated)]
fn listen(
    mut g: ResMut<Gestures>,
    time: Res<Time<Real>>,
    mut touches: MessageReader<TouchInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut life: MessageReader<AppLifecycle>,
    windows: Query<&Window, With<PrimaryWindow>>,
    nodes: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<DeprecatedInteraction>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
) {
    let Ok(window) = windows.single() else { return };
    g.begin(time.elapsed_secs_f64());
    let free = |at: Vec2| !nodes.iter().any(|(n, t, v)| v.get() && n.contains_point(*t, at * window.scale_factor()));
    for e in touches.read() {
        match e.phase {
            TouchPhase::Started if free(e.position) => g.down(e.id, e.position),
            TouchPhase::Started => {}
            TouchPhase::Moved => g.go(e.id, e.position),
            TouchPhase::Ended => g.up(e.id, e.position),
            TouchPhase::Canceled => {
                g.fingers.remove(&e.id);
            }
        }
    }
    // nobody says that a finger left an app that is not there
    if life.read().any(|l| matches!(l, AppLifecycle::WillSuspend | AppLifecycle::Suspended)) {
        g.fingers.clear();
    }
    // (a finger that `prism.touch` makes a mouse moves no cursor)
    if let (Some(mouse), Some(at)) = (mouse, window.cursor_position()) {
        let held = g.fingers.contains_key(&MOUSE);
        if mouse.just_pressed(MouseButton::Left) && g.fingers.is_empty() && free(at) {
            g.down(MOUSE, at);
        } else if held && mouse.pressed(MouseButton::Left) {
            g.go(MOUSE, at);
        }
        if held && mouse.just_released(MouseButton::Left) {
            g.up(MOUSE, at);
        }
        for w in wheel.read() {
            let lines = if w.unit == MouseScrollUnit::Line { w.y } else { w.y / 40.0 };
            g.said.pinch *= 1.1_f32.powf(lines.clamp(-5.0, 5.0));
            g.at = at;
        }
    }
    g.end();

    if !g.tilting {
        return;
    }
    #[cfg(target_os = "android")]
    if let Some(up) = device::down() {
        g.up = up.into();
    }
    if let Some(keys) = keys.filter(|_| cfg!(not(target_os = "android"))) {
        let axis = |a, b| f32::from(u8::from(keys.pressed(a))) - f32::from(u8::from(keys.pressed(b)));
        let way = Vec2::new(axis(KeyCode::ArrowRight, KeyCode::ArrowLeft), axis(KeyCode::ArrowUp, KeyCode::ArrowDown)) * FULL_TILT;
        // a table that leans: gently, as a hand does it
        let want = Vec3::new(-way.x, -way.y, (1.0 - way.length_squared()).max(0.0).sqrt());
        let step = 1.0 - (-8.0 * time.delta_secs()).exp();
        let old = if g.up == Vec3::ZERO { Vec3::Z } else { g.up };
        g.up = old.lerp(want, step);
    }
    if g.rest.is_none() && g.up != Vec3::ZERO {
        g.rest = Some(g.up.normalize());
    }
}

pub struct Api;

fn said<'a>(ctx: &'a mut HostCtx) -> &'a Gestures {
    ctx.world().resource::<Gestures>()
}

fn vec2(v: Vec2) -> Value {
    Value::Vec(vec![f64::from(v.x), f64::from(v.y)])
}

#[gobo::module(name = "gestures", ctx = HostCtx)]
impl Api {
    /// A quick move of one finger: `"left"`, `"right"`, `"up"` or `"down"` on the frame it is long enough (the finger is still down); `""` else. `at` is where it began.
    pub fn swipe(ctx: &mut HostCtx) -> String {
        said(ctx).said.swipe.map_or("", way).to_string()
    }
    /// A finger came and went in one place.
    pub fn tapped(ctx: &mut HostCtx) -> bool {
        said(ctx).said.tap
    }
    /// The second of two quick taps in one place. (The first was `tapped` already, and so is this one.)
    pub fn double_tapped(ctx: &mut HostCtx) -> bool {
        said(ctx).said.twice
    }
    /// A finger has rested in one place for about half a second. Once; it is no tap when it goes.
    pub fn held(ctx: &mut HostCtx) -> bool {
        said(ctx).said.held
    }
    /// Where the last of them was, in the pixels of the window: for `camera::screen_to_world`. Between the fingers for a pinch.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn at(ctx: &mut HostCtx) -> Value {
        vec2(said(ctx).at)
    }
    /// Is a finger on the screen (and not on a button)?
    pub fn is_down(ctx: &mut HostCtx) -> bool {
        !said(ctx).fingers.is_empty()
    }
    /// Does a finger move over the screen?
    pub fn is_dragging(ctx: &mut HostCtx) -> bool {
        said(ctx).fingers.values().any(|f| f.moved)
    }
    /// How far it moved in this frame, in the pixels of the window, y down. Two fingers together count too: a map moves while it is zoomed.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn drag(ctx: &mut HostCtx) -> Value {
        vec2(said(ctx).said.drag)
    }
    /// How much two fingers went apart in this frame: 1 is not at all, 1.1 a tenth further. Multiply your zoom by it. On the computer it is the wheel.
    pub fn pinch(ctx: &mut HostCtx) -> f64 {
        f64::from(said(ctx).said.pinch)
    }
    /// How far two fingers turned about each other in this frame, in radians; positive with the hands of a clock.
    pub fn twist(ctx: &mut HostCtx) -> f64 {
        f64::from(said(ctx).said.twist)
    }
    /// Listens to how the phone is held. It costs battery: off when the game does not need it. `false`: this phone cannot tell.
    pub fn set_tilt(ctx: &mut HostCtx, on: bool) -> bool {
        let mut g = ctx.world().resource_mut::<Gestures>();
        g.tilting = on;
        g.rest = None;
        g.up = Vec3::ZERO;
        #[cfg(target_os = "android")]
        return device::listen(on);
        #[cfg(not(target_os = "android"))]
        true
    }
    /// How the phone is tilted from how it was held at the start, from -1 to 1 (30 degrees): `x` to the right, `y` away from the player. On the computer the arrow keys.
    #[gobo(values, sig = "() -> Vec2")]
    pub fn tilt(ctx: &mut HostCtx) -> Value {
        vec2(said(ctx).tilt())
    }
    /// The way the phone is held now is level: when a round begins, or for a button "centre".
    pub fn level(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Gestures>().rest = None;
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.gestures: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Gestures>().add_message::<TouchInput>().add_message::<MouseWheel>().add_message::<AppLifecycle>();
        app.add_systems(PreUpdate, listen.after(bevy::input::InputSystems).after(InputActionSet));
    }
}

/// The text of `scripts/host.goboi`: the interface of `gestures` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.gestures (made by `cargo test` in crate/): the gestures module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Vec2 = Vec2::new(100.0, 100.0);

    /// One frame at `now`.
    fn frame(g: &mut Gestures, now: f64, what: impl FnOnce(&mut Gestures)) -> Said {
        g.begin(now);
        what(g);
        g.end();
        g.said
    }

    #[test]
    fn a_swipe_is_said_once_and_while_the_finger_is_down() {
        let mut g = Gestures::default();
        frame(&mut g, 0.0, |g| g.down(1, A));
        assert_eq!(frame(&mut g, 0.05, |g| g.go(1, A + Vec2::new(30.0, 4.0))).swipe, None);
        let s = frame(&mut g, 0.1, |g| g.go(1, A + Vec2::new(60.0, 4.0)));
        assert_eq!((s.swipe.map(way), g.at), (Some("right"), A));
        assert_eq!(frame(&mut g, 0.15, |g| g.go(1, A + Vec2::new(160.0, 4.0))).swipe, None);
        let s = frame(&mut g, 0.2, |g| g.up(1, A + Vec2::new(160.0, 4.0)));
        assert!(s.swipe.is_none() && !s.tap);
        // a slow one is a drag
        frame(&mut g, 1.0, |g| g.down(1, A));
        let s = frame(&mut g, 2.0, |g| g.go(1, A + Vec2::new(0.0, -80.0)));
        assert_eq!((s.swipe, s.drag), (None, Vec2::new(0.0, -80.0)));
        assert_eq!([Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].map(way), ["right", "left", "down", "up"]);
    }

    #[test]
    fn one_tap_two_taps_and_a_hold() {
        let mut g = Gestures::default();
        let mut tap = |t: f64| {
            frame(&mut g, t, |g| g.down(1, A));
            let s = frame(&mut g, t + 0.05, |g| g.up(1, A + 2.0));
            (s.tap, s.twice)
        };
        assert_eq!([tap(0.0), tap(0.2), tap(0.4), tap(2.0)], [(true, false), (true, true), (true, false), (true, false)]);
        frame(&mut g, 5.0, |g| g.down(1, A));
        assert!(!frame(&mut g, 5.3, |_| {}).held);
        assert!(frame(&mut g, 5.5, |_| {}).held);
        assert!(!frame(&mut g, 5.6, |_| {}).held, "once");
        assert!(!frame(&mut g, 5.7, |g| g.up(1, A)).tap);
    }

    #[test]
    fn a_tap_between_two_frames_counts() {
        let mut g = Gestures::default();
        let s = frame(&mut g, 0.0, |g| {
            g.down(1, A);
            g.up(1, A);
        });
        assert!(s.tap);
    }

    #[test]
    fn two_fingers_zoom_and_turn_and_are_no_tap() {
        let mut g = Gestures::default();
        frame(&mut g, 0.0, |g| {
            g.down(1, A);
            g.down(2, A + Vec2::new(100.0, 0.0));
        });
        let s = frame(&mut g, 0.1, |g| {
            g.go(1, A - Vec2::new(50.0, 0.0));
            g.go(2, A + Vec2::new(150.0, 0.0));
        });
        assert!((s.pinch - 2.0).abs() < 1.0e-4 && s.twist.abs() < 1.0e-4 && s.drag == Vec2::ZERO, "{s:?}");
        let s = frame(&mut g, 0.2, |g| g.go(2, A + Vec2::new(-50.0, 200.0)));
        assert!((s.twist - std::f32::consts::FRAC_PI_2).abs() < 1.0e-4, "{s:?}");
        assert!(!frame(&mut g, 0.3, |g| g.up(1, A)).tap && !frame(&mut g, 0.3, |g| g.up(2, A)).tap);
        assert_eq!(frame(&mut g, 0.4, |_| {}).pinch, 1.0);
    }

    #[test]
    fn the_tilt_counts_from_how_it_was_held() {
        // held upright but leaning back, as one plays
        let held = Vec3::new(0.0, 0.7, 0.7).normalize();
        let mut g = Gestures { tilting: true, rest: Some(held), up: held * 9.8, ..default() };
        assert!(g.tilt().length() < 1.0e-4);
        // the right edge goes down: the sensor feels up towards the left
        g.up = Vec3::new(-0.3, 0.68, 0.67);
        assert!((g.tilt().x - 0.6).abs() < 0.02 && g.tilt().y.abs() < 0.05, "{:?}", g.tilt());
        // the upper edge goes away from the player: the screen turns to the sky
        g.up = Vec3::new(0.0, 0.5, 0.86);
        assert!(g.tilt().y > 0.3 && g.tilt().x.abs() < 1.0e-4, "{:?}", g.tilt());
        g.up = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(g.tilt().x, -1.0);
    }
}
