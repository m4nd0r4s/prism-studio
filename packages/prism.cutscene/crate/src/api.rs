//! What scripts see: the module `cinema`, and the enums `Easing`, `Gait` and `CardKind`.
use crate::actors::{Order, bearing, gait_speed, wrap};
use crate::camera::View;
use crate::ease::Ease;
use crate::overlay::{CardKind, CardState, SubtitleState};
use crate::{Cast, Cinema, Cue};
use bevy::prelude::*;
use bevy_gobo::HostCtx;
use gobo::core::schema::Value;

/// The enums the module takes, as `.goboi` text.
pub fn types() -> String {
    "/// How a move starts and ends: `Soft` is the gentle default of a dolly.\n@module(\"cinema\") enum Easing { Linear, In, Out, InOut, Soft }\n\
     /// How fast a body goes: metres per second 1.4, 3, 4.6, 6.2 and 8.\n@module(\"cinema\") enum Gait { Stroll, Walk, Jog, Run, Sprint }\n\
     /// What a text card is for: a big title, a caption low on the left, a tag high on the left, a line to read.\n@module(\"cinema\") enum CardKind { Title, Caption, Tag, Quote }\n"
        .to_string()
}

fn v3(v: &Value) -> Vec3 {
    match v {
        Value::Vec(c) if c.len() >= 3 => Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32),
        _ => Vec3::ZERO,
    }
}

fn out(v: Vec3) -> Value {
    Value::Vec(vec![v.x as f64, v.y as f64, v.z as f64])
}

/// An enum argument of a `values` function arrives by its name (or its number).
fn variant_index(v: &Value, names: &[&str]) -> i64 {
    match v {
        Value::Enum { variant, .. } => names.iter().position(|n| n == variant).unwrap_or(0) as i64,
        Value::Int(i) => *i,
        _ => 0,
    }
}

fn ease_of(v: &Value) -> Ease {
    Ease::from_index(variant_index(v, &["Linear", "In", "Out", "InOut", "Soft"]))
}

fn gait_of(v: &Value) -> i64 {
    variant_index(v, &["Stroll", "Walk", "Jog", "Run", "Sprint"])
}

fn clip_of(v: &Value) -> usize {
    match v {
        Value::Enum { variant, .. } => prism_motion::library().clips.iter().position(|c| &c.script_name() == variant).unwrap_or(0),
        Value::Int(i) => *i as usize,
        _ => 0,
    }
}

fn points(v: &Value) -> Vec<Vec3> {
    match v {
        Value::List(items) => items.iter().map(v3).collect(),
        _ => vec![],
    }
}

/// A heading as the script says it: degrees, 0 faces +z, 90 faces +x. 999 means none.
fn heading(degrees: f64) -> Option<f32> {
    (degrees < 900.0).then(|| (degrees as f32).to_radians())
}

pub struct CinemaApi;

#[gobo::module(name = "cinema", ctx = HostCtx)]
impl CinemaApi {
    /// Starts a cutscene: the clock goes to 0 and the cards, the subtitle and the log of cues are cleared. A capture begins here.
    pub fn begin(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Cinema>().begin();
    }
    /// Ends it: the bars and the fade go, and a capture is written out and the game exits.
    pub fn end(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Cinema>().end();
    }
    /// Is a cutscene running?
    pub fn active(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Cinema>().active
    }
    /// Seconds since `begin` (the clock of the cutscene: fixed steps while capturing).
    pub fn time(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Cinema>().clock as f64
    }
    /// Is the cutscene being captured to frames?
    pub fn capturing(ctx: &mut HostCtx) -> bool {
        ctx.world().get_resource::<crate::CaptureSettings>().is_some()
    }

    // ---- camera

    /// A cut: the camera is there at once. `yaw` 0 looks from +z towards -z, 90 from +x (degrees); `pitch` is the height of the eye over the ground in degrees; `zoom` is how much it takes in.
    #[gobo(values, sig = "(target: Vec3, yaw: float, pitch: float, zoom: float)")]
    pub fn camera_cut(ctx: &mut HostCtx, target: Value, yaw: f64, pitch: f64, zoom: f64) {
        let view = View { target: v3(&target), yaw: (yaw as f32).to_radians(), pitch: (pitch as f32).to_radians(), zoom: zoom as f32 };
        ctx.world().resource_mut::<Cinema>().rig.cut(view);
    }
    /// All of the view to a new one in `seconds`: a dolly, a turn, a crane and a push in together.
    #[gobo(values, sig = "(target: Vec3, yaw: float, pitch: float, zoom: float, seconds: float, ease: Easing)")]
    pub fn camera_go(ctx: &mut HostCtx, target: Value, yaw: f64, pitch: f64, zoom: f64, seconds: f64, ease: Value) {
        let view = View { target: v3(&target), yaw: (yaw as f32).to_radians(), pitch: (pitch as f32).to_radians(), zoom: zoom as f32 };
        ctx.world().resource_mut::<Cinema>().rig.go(view, seconds as f32, ease_of(&ease));
    }
    /// A dolly: the point the camera looks at slides to another.
    #[gobo(values, sig = "(target: Vec3, seconds: float, ease: Easing)")]
    pub fn camera_dolly(ctx: &mut HostCtx, target: Value, seconds: f64, ease: Value) {
        ctx.world().resource_mut::<Cinema>().rig.dolly(v3(&target), seconds as f32, ease_of(&ease));
    }
    /// An orbit: the camera turns about what it looks at by this many degrees (positive turns to the right).
    #[gobo(sig = "(degrees: float, seconds: float, ease: Easing)")]
    pub fn camera_orbit(ctx: &mut HostCtx, degrees: f64, seconds: f64, ease: i64) {
        ctx.world().resource_mut::<Cinema>().rig.orbit((degrees as f32).to_radians(), seconds as f32, Ease::from_index(ease));
    }
    /// A crane: the eye rises or falls (degrees over the ground) while the zoom changes.
    #[gobo(sig = "(pitch: float, zoom: float, seconds: float, ease: Easing)")]
    pub fn camera_crane(ctx: &mut HostCtx, pitch: f64, zoom: f64, seconds: f64, ease: i64) {
        let mut cinema = ctx.world().resource_mut::<Cinema>();
        let ease = Ease::from_index(ease);
        cinema.rig.pitch.goto((pitch as f32).to_radians(), seconds as f32, ease);
        cinema.rig.zoom.goto(zoom as f32, seconds as f32, ease);
    }
    /// The camera looks along a smooth curve through the points, at a steady pace.
    #[gobo(values, sig = "(points: [Vec3], seconds: float, ease: Easing)")]
    pub fn camera_track(ctx: &mut HostCtx, points_: Value, seconds: f64, ease: Value) {
        let list = points(&points_);
        ctx.world().resource_mut::<Cinema>().rig.track(&list, seconds as f32, ease_of(&ease));
    }
    /// The camera stays on an actor (plus an offset); `lag` is how quickly it catches up: 0 sticks to the actor, 4 trails a little.
    #[gobo(values, sig = "(actor: string, offset: Vec3, lag: float)")]
    pub fn camera_follow(ctx: &mut HostCtx, actor: String, offset: Value, lag: f64) {
        ctx.world().resource_mut::<Cinema>().rig.follow(&actor, v3(&offset), lag as f32);
    }
    /// The camera stops following.
    pub fn camera_free(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Cinema>().rig.free();
    }
    /// The screen shakes by this many metres, fading.
    pub fn camera_shake(ctx: &mut HostCtx, metres: f64) {
        ctx.world().resource_mut::<Cinema>().rig.shake(metres as f32);
    }
    /// Is a camera move still going?
    pub fn camera_busy(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Cinema>().rig.busy()
    }
    /// What the camera looks at now.
    #[gobo(values, sig = "() -> Vec3")]
    pub fn camera_target(ctx: &mut HostCtx) -> Value {
        out(ctx.world().resource::<Cinema>().view().target)
    }
    /// The turn of the camera now, in degrees.
    pub fn camera_yaw(ctx: &mut HostCtx) -> f64 {
        ctx.world().resource::<Cinema>().view().yaw.to_degrees() as f64
    }

    // ---- actors

    /// Names an actor and puts it somewhere facing a way (degrees). The game gives it a body (the hero, a resident).
    #[gobo(values, sig = "(name: string, at: Vec3, heading: float)")]
    pub fn cast(ctx: &mut HostCtx, name: String, at: Value, heading: f64) {
        let actor = crate::Actor::at(v3(&at), (heading as f32).to_radians());
        ctx.world().resource_mut::<Cast>().actors.insert(name, actor);
    }
    /// The actor goes back to the game.
    pub fn dismiss(ctx: &mut HostCtx, name: String) {
        ctx.world().resource_mut::<Cast>().actors.remove(&name);
    }
    pub fn has(ctx: &mut HostCtx, name: String) -> bool {
        ctx.world().resource::<Cast>().actors.contains_key(&name)
    }
    /// Where an actor is now.
    #[gobo(values, sig = "(name: string) -> Vec3")]
    pub fn pos(ctx: &mut HostCtx, name: String) -> Value {
        out(ctx.world().resource::<Cast>().get(&name).map_or(Vec3::ZERO, |a| a.pos))
    }
    /// Which way an actor faces, in degrees.
    pub fn heading(ctx: &mut HostCtx, name: String) -> f64 {
        ctx.world().resource::<Cast>().get(&name).map_or(0.0, |a| a.heading.to_degrees() as f64)
    }
    /// How fast an actor goes, in metres per second.
    pub fn speed(ctx: &mut HostCtx, name: String) -> f64 {
        ctx.world().resource::<Cast>().get(&name).map_or(0.0, |a| a.speed as f64)
    }
    /// The way from one point to another in degrees (0 faces +z).
    #[gobo(values, sig = "(from: Vec3, to: Vec3) -> float")]
    pub fn bearing(_ctx: &mut HostCtx, from: Value, to: Value) -> Value {
        Value::Float(bearing(v3(&from), v3(&to)).to_degrees() as f64)
    }
    /// A route between two points that goes round what is in the way (the streets of a city), or the straight line.
    #[gobo(values, sig = "(from: Vec3, to: Vec3) -> [Vec3]")]
    pub fn route(ctx: &mut HostCtx, from: Value, to: Value) -> Value {
        let route = ctx.world().resource::<Cast>().route(v3(&from), v3(&to));
        Value::List(route.into_iter().map(out).collect())
    }
    /// The actor walks through the points at a gait, facing the way it goes; it ends facing `end_heading` degrees (999 for as it is).
    /// It starts when what it was told before is done.
    #[gobo(values, sig = "(name: string, route: [Vec3], gait: Gait, end_heading: float)")]
    pub fn walk(ctx: &mut HostCtx, name: String, route: Value, gait: Value, end_heading: f64) {
        let order = Order::Walk { route: points(&route), speed: gait_speed(gait_of(&gait)), end_heading: heading(end_heading) };
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(order);
        }
    }
    /// The same at a speed of your own, in metres per second.
    #[gobo(values, sig = "(name: string, route: [Vec3], speed: float, end_heading: float)")]
    pub fn walk_at(ctx: &mut HostCtx, name: String, route: Value, speed: f64, end_heading: f64) {
        let order = Order::Walk { route: points(&route), speed: speed as f32, end_heading: heading(end_heading) };
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(order);
        }
    }
    /// The actor turns on the spot to face a heading in degrees.
    pub fn turn(ctx: &mut HostCtx, name: String, degrees: f64) {
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(Order::Turn { heading: wrap((degrees as f32).to_radians()) });
        }
    }
    /// The actor stands for this many seconds before it does the next thing.
    pub fn pause(ctx: &mut HostCtx, name: String, seconds: f64) {
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(Order::Wait(seconds as f32));
        }
    }
    /// The actor plays a clip once (`rate` 1 is as recorded; `upper` keeps the legs to the walk). It is busy for as long as the clip lasts.
    #[gobo(values, sig = "(name: string, clip: Clip, rate: float, upper: bool)")]
    pub fn play(ctx: &mut HostCtx, name: String, clip: Value, rate: f64, upper: bool) {
        let clip = clip_of(&clip) as i64;
        let length = prism_motion::library().clips.get(clip as usize).map_or(0.5, |c| c.length);
        let rate = (rate as f32).max(0.05);
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(Order::Play { clip: clip as usize, rate, upper, seconds: length / rate });
        }
    }
    /// What the actor does when it stands (sitting, talking) until `idle_free`.
    #[gobo(values, sig = "(name: string, clip: Clip)")]
    pub fn idle(ctx: &mut HostCtx, name: String, clip: Value) {
        let clip = clip_of(&clip) as i64;
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(Order::Idle(Some(clip as usize)));
        }
    }
    pub fn idle_free(ctx: &mut HostCtx, name: String) {
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.order(Order::Idle(None));
        }
    }
    /// Has the actor something left to do from what it was told?
    pub fn busy(ctx: &mut HostCtx, name: String) -> bool {
        ctx.world().resource::<Cast>().get(&name).is_some_and(|a| a.busy())
    }
    /// Forgets what the actor was told.
    pub fn stop(ctx: &mut HostCtx, name: String) {
        if let Some(a) = ctx.world().resource_mut::<Cast>().actors.get_mut(&name) {
            a.stop();
        }
    }

    // ---- overlay

    /// The letterbox bars close to this height, in percent of the screen height each (12 makes a wide film frame), in `seconds`.
    pub fn letterbox(ctx: &mut HostCtx, percent: f64, seconds: f64) {
        ctx.world().resource_mut::<Cinema>().letterbox.goto(percent as f32, seconds as f32, Ease::InOut);
    }
    /// The screen fades to a colour (0 to 1 each) by `alpha` (1 covers it) in `seconds`.
    pub fn fade(ctx: &mut HostCtx, red: f64, green: f64, blue: f64, alpha: f64, seconds: f64) {
        let mut cinema = ctx.world().resource_mut::<Cinema>();
        cinema.fade_color = [red as f32, green as f32, blue as f32];
        cinema.fade.goto(alpha as f32, seconds as f32, Ease::InOut);
    }
    pub fn fade_busy(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Cinema>().fade.busy()
    }
    /// Shows a text card for `seconds` (it fades in and out). `sub` is the smaller line under it.
    #[gobo(values, sig = "(kind: CardKind, text: string, sub: string, seconds: float)")]
    pub fn card(ctx: &mut HostCtx, kind: Value, text: String, sub: String, seconds: f64) {
        let mut cinema = ctx.world().resource_mut::<Cinema>();
        let id = cinema.next_card;
        cinema.next_card += 1;
        cinema.cards.push(CardState { id, kind: CardKind::from_index(variant_index(&kind, &["Title", "Caption", "Tag", "Quote"])), text, sub, age: 0.0, seconds: seconds as f32 });
    }
    pub fn card_busy(ctx: &mut HostCtx) -> bool {
        !ctx.world().resource::<Cinema>().cards.is_empty()
    }
    /// A subtitle at the bottom: who speaks (may be empty) and what they say.
    pub fn subtitle(ctx: &mut HostCtx, speaker: String, text: String, seconds: f64) {
        ctx.world().resource_mut::<Cinema>().subtitle = Some(SubtitleState { speaker, text, age: 0.0, seconds: seconds as f32 });
    }
    pub fn subtitle_busy(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Cinema>().subtitle.is_some()
    }

    // ---- cues

    /// Writes a sound or music cue in the log of the timeline. A capture takes its soundtrack from this log. `kind` is "sound", "music" or "stop".
    pub fn cue(ctx: &mut HostCtx, kind: String, name: String, volume: f64, pitch: f64) {
        let mut cinema = ctx.world().resource_mut::<Cinema>();
        let time = cinema.clock;
        cinema.cues.push(Cue { time, kind, name, volume: volume as f32, pitch: pitch as f32 });
    }
}
